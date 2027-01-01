//! Server-side WebP/AVIF derivative pipeline and content-addressed binary media cache
//! (`hosts/home/src/media_cache.rs`).
//!
//! Architecture:
//! - Pure-Rust, zero-C-FFI container sniffer (PNG, WebP VP8/VP8L/VP8X, AVIF ISOBMFF `ftyp`/`ispe`,
//!   JPEG SOF, GIF), PNG decoder (`flate2` ZlibDecoder with strict decompression-bomb bounds),
//!   premultiplied-alpha area/bilinear thumbnail downscaler, and RFC 9649 lossless WebP (`VP8L`)
//!   encoder (Subtract-Green transform + 16K-slot LZ77 + Package-Merge length-limited canonical
//!   Huffman).
//! - Pluggable [`MediaTranscoder`] trait so hosts can register additional lossy WebP / AVIF
//!   encoders without changing HTTP routing, caching, or Gate authorization invariants.
//! - Content-addressed two-tier LRU cache (bounded RAM + atomic temp-file-rename disk store under
//!   `<keys>/media-cache` with mode `0o700`/`0o600`) with panic-safe single-flight deduplication
//!   so concurrent swarm requests for a cold derivative transcode exactly once.
//! - SECURITY INVARIANT: [`MediaCache`] implements [`MediaResolver`] and is invoked ONLY AFTER
//!   `host_mcp::http::media` has verified fresh Bearer authentication, enrolled seat binding, and
//!   live Gate read visibility for the requested BLAKE3 content hash.

use flate2::read::ZlibDecoder;
use host_mcp::http::{
    DEFAULT_MEDIA_CACHE_VERSION, MediaError, MediaFormat, MediaRequest, MediaResolver,
    MediaVariant, ResolvedMedia, canonical_etag_parts_versioned,
};
use pack_artifacts::forms::MediaFormat as SpecFormat;
use pack_artifacts::media::{
    BUILTIN_MAX_DECODE_DIM, BUILTIN_MAX_DECODE_PIXELS, BUILTIN_MAX_SOURCE_BYTES,
    builtin_can_produce_mime, builtin_can_resize_mime, probe_image_header,
};
use std::collections::BTreeMap;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};

/// Default in-memory LRU derivative budget (64 MiB).
pub const DEFAULT_MAX_MEM_BYTES: usize = 64 * 1024 * 1024;
/// Default on-disk content-addressed derivative cache budget (512 MiB).
pub const DEFAULT_MAX_DISK_BYTES: u64 = 512 * 1024 * 1024;
/// Default source artifact byte cap eligible for in-process decoding/transcoding (32 MiB).
pub const DEFAULT_MAX_SOURCE_BYTES: usize = BUILTIN_MAX_SOURCE_BYTES as usize;
/// Maximum decoded pixel dimension along either axis (bounds memory against image bombs).
pub const DEFAULT_MAX_DECODE_DIM: u32 = BUILTIN_MAX_DECODE_DIM;

static CACHE_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Configuration for [`MediaCache`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaCacheConfig {
    pub cache_dir: PathBuf,
    pub max_mem_bytes: usize,
    pub max_disk_bytes: u64,
    pub max_source_bytes: usize,
    pub max_decode_dim: u32,
}

impl MediaCacheConfig {
    pub fn in_dir(cache_dir: PathBuf) -> Self {
        Self {
            cache_dir,
            max_mem_bytes: DEFAULT_MAX_MEM_BYTES,
            max_disk_bytes: DEFAULT_MAX_DISK_BYTES,
            max_source_bytes: DEFAULT_MAX_SOURCE_BYTES,
            max_decode_dim: DEFAULT_MAX_DECODE_DIM,
        }
    }
}

/// Atomic observability counters for [`MediaCache`].
#[derive(Default)]
pub struct MediaCacheStats {
    pub mem_hits: AtomicU64,
    pub disk_hits: AtomicU64,
    pub misses: AtomicU64,
    pub singleflight_waits: AtomicU64,
    pub transcodes_webp: AtomicU64,
    pub transcodes_avif: AtomicU64,
    pub passthroughs: AtomicU64,
    pub evictions_mem: AtomicU64,
    pub evictions_disk: AtomicU64,
    pub bytes_served: AtomicU64,
}

#[cfg(test)]
/// Point-in-time snapshot of [`MediaCacheStats`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaCacheSnapshot {
    pub mem_hits: u64,
    pub disk_hits: u64,
    pub misses: u64,
    pub singleflight_waits: u64,
    pub transcodes_webp: u64,
    pub transcodes_avif: u64,
    pub passthroughs: u64,
    pub evictions_mem: u64,
    pub evictions_disk: u64,
    pub bytes_served: u64,
}

#[cfg(test)]
impl MediaCacheStats {
    pub fn snapshot(&self) -> MediaCacheSnapshot {
        MediaCacheSnapshot {
            mem_hits: self.mem_hits.load(Ordering::Relaxed),
            disk_hits: self.disk_hits.load(Ordering::Relaxed),
            misses: self.misses.load(Ordering::Relaxed),
            singleflight_waits: self.singleflight_waits.load(Ordering::Relaxed),
            transcodes_webp: self.transcodes_webp.load(Ordering::Relaxed),
            transcodes_avif: self.transcodes_avif.load(Ordering::Relaxed),
            passthroughs: self.passthroughs.load(Ordering::Relaxed),
            evictions_mem: self.evictions_mem.load(Ordering::Relaxed),
            evictions_disk: self.evictions_disk.load(Ordering::Relaxed),
            bytes_served: self.bytes_served.load(Ordering::Relaxed),
        }
    }
}

/// Decoded RGBA8 pixel buffer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Probed container metadata for a source image.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageMeta {
    pub mime: Option<&'static str>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// Output of [`MediaTranscoder::transcode`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranscodedImage {
    pub bytes: Vec<u8>,
    pub content_type: String,
    pub format: MediaFormat,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub transcoded: bool,
}

/// Pluggable image transcoder seam (pure-Rust VP8L default + optional AVIF/lossy encoder hooks).
pub trait MediaTranscoder: Send + Sync {
    /// Change when the same source and parameters can produce different bytes.
    fn cache_version(&self) -> u32 {
        DEFAULT_MEDIA_CACHE_VERSION
    }

    /// Whether this transcoder can produce `target` from `source_mime` (either via encoding or
    /// zero-loss container passthrough).
    fn can_produce(&self, source_mime: &str, target: MediaFormat) -> bool;

    /// Whether this transcoder can decode and downscale `source_mime` into `target`.
    fn can_resize(&self, source_mime: &str, target: MediaFormat) -> bool;

    /// Produce derivative bytes for `target` from verified `source` bytes.
    fn transcode(
        &self,
        source: &[u8],
        req: &MediaRequest,
        target: MediaFormat,
        max_decode_dim: u32,
    ) -> Result<TranscodedImage, MediaError>;
}

/// Default zero-C-FFI pure-Rust transcoder:
/// - Decodes PNG (color types 0/2/3/4/6, 1/2/4/8/16-bit, all 5 filters, `PLTE`+`tRNS`), downscales
///   with premultiplied-alpha area/bilinear filtering, and encodes RFC 9649 WebP lossless (`VP8L`).
/// - Performs zero-loss passthrough for native WebP and AVIF assets, and original passthrough for
///   JPEG/GIF/non-image binaries until a host plugs in an additional codec.
#[derive(Clone, Copy, Debug, Default)]
pub struct BuiltInPureRustTranscoder;

fn spec_format(target: MediaFormat) -> SpecFormat {
    match target {
        MediaFormat::Webp => SpecFormat::Webp,
        MediaFormat::Avif => SpecFormat::Avif,
        MediaFormat::Original => SpecFormat::Original,
    }
}

impl MediaTranscoder for BuiltInPureRustTranscoder {
    fn can_produce(&self, source_mime: &str, target: MediaFormat) -> bool {
        builtin_can_produce_mime(source_mime, spec_format(target))
    }

    fn can_resize(&self, source_mime: &str, target: MediaFormat) -> bool {
        builtin_can_resize_mime(source_mime, spec_format(target))
    }

    fn transcode(
        &self,
        source: &[u8],
        req: &MediaRequest,
        target: MediaFormat,
        max_decode_dim: u32,
    ) -> Result<TranscodedImage, MediaError> {
        let probe = probe_image_header(source);
        match target {
            MediaFormat::Webp
                if source.starts_with(b"\x89PNG\r\n\x1a\n") || probe.mime == Some("image/png") =>
            {
                let decoded =
                    decode_png(source, max_decode_dim)?.ok_or(MediaError::UnsupportedFormat)?;
                let scaled = if req.max_width.is_none() && req.max_height.is_none() {
                    decoded
                } else {
                    downscale_rgba(&decoded, req.max_width, req.max_height)
                };
                Ok(TranscodedImage {
                    bytes: encode_webp_vp8l(&scaled)?,
                    content_type: "image/webp".into(),
                    format: target,
                    width: Some(scaled.width),
                    height: Some(scaled.height),
                    transcoded: true,
                })
            }
            MediaFormat::Webp if probe.mime != Some("image/webp") => Err(MediaError::InvalidMedia(
                "source bytes are neither PNG nor WebP".into(),
            )),
            MediaFormat::Avif if probe.mime != Some("image/avif") => {
                Err(MediaError::InvalidMedia("source bytes are not AVIF".into()))
            }
            _ => Ok(TranscodedImage {
                bytes: source.to_vec(),
                content_type: target.mime_type("application/octet-stream").into(),
                format: target,
                width: probe.width,
                height: probe.height,
                transcoded: false,
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct CacheKey {
    blob_hash: [u8; 32],
    variant: MediaVariant,
    format: MediaFormat,
    max_width: u32,
    max_height: u32,
    quality: u8,
    cache_version: u32,
}

impl CacheKey {
    fn original(blob_hash: [u8; 32]) -> Self {
        Self {
            blob_hash,
            variant: MediaVariant::Full,
            format: MediaFormat::Original,
            max_width: 0,
            max_height: 0,
            quality: 0,
            cache_version: 0,
        }
    }

    fn full_size(mut self) -> Self {
        self.variant = MediaVariant::Full;
        self.max_width = 0;
        self.max_height = 0;
        self
    }

    fn width_bound(&self) -> Option<u32> {
        (self.max_width > 0).then_some(self.max_width)
    }

    fn height_bound(&self) -> Option<u32> {
        (self.max_height > 0).then_some(self.max_height)
    }

    fn blob_hex(&self) -> String {
        encode_lower_hex(&self.blob_hash)
    }

    fn etag(&self) -> String {
        let hex = self.blob_hex();
        canonical_etag_parts_versioned(
            &hex,
            self.variant,
            self.format,
            self.width_bound(),
            self.height_bound(),
            self.quality,
            self.cache_version,
        )
    }

    fn disk_path(&self, root: &Path) -> PathBuf {
        let hex = self.blob_hex();
        let prefix = &hex[..2];
        if self.format == MediaFormat::Original {
            return root
                .join("original")
                .join(prefix)
                .join(format!("{hex}.full.original.bin"));
        }
        let version = self.cache_version;
        let name = format!(
            "{hex}.{}.{}.w{}.h{}.q{}.v{version}.{}",
            self.variant.as_str(),
            self.format.as_str(),
            self.max_width,
            self.max_height,
            self.quality,
            self.format.extension(),
        );
        root.join(format!("v{version}")).join(prefix).join(name)
    }
}

#[derive(Clone)]
struct CachedDerivative {
    bytes: Vec<u8>,
    content_type: String,
    etag: String,
    format: MediaFormat,
    width: Option<u32>,
    height: Option<u32>,
}

struct MemEntry {
    value: Arc<CachedDerivative>,
    byte_len: usize,
    last_used: u64,
}

struct MemLru {
    entries: BTreeMap<CacheKey, MemEntry>,
    total_bytes: usize,
    max_bytes: usize,
}

impl MemLru {
    fn new(max_bytes: usize) -> Self {
        Self {
            entries: BTreeMap::new(),
            total_bytes: 0,
            max_bytes,
        }
    }

    fn get(&mut self, key: &CacheKey, tick: u64) -> Option<Arc<CachedDerivative>> {
        let entry = self.entries.get_mut(key)?;
        entry.last_used = tick;
        Some(Arc::clone(&entry.value))
    }

    fn insert(
        &mut self,
        key: CacheKey,
        value: Arc<CachedDerivative>,
        tick: u64,
        evictions: &AtomicU64,
    ) {
        let byte_len = value.bytes.len();
        // Avoid letting one huge full-resolution object evict the entire thumbnail working set.
        if self.max_bytes == 0 || byte_len > self.max_bytes / 2 {
            return;
        }
        if let Some(prev) = self.entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.byte_len);
        }
        while self.total_bytes.saturating_add(byte_len) > self.max_bytes {
            let victim = self
                .entries
                .iter()
                .min_by_key(|(_, e)| e.last_used)
                .map(|(k, _)| k.clone());
            let Some(victim_key) = victim else {
                break;
            };
            if let Some(removed) = self.entries.remove(&victim_key) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.byte_len);
                evictions.fetch_add(1, Ordering::Relaxed);
            }
        }
        self.total_bytes = self.total_bytes.saturating_add(byte_len);
        self.entries.insert(
            key,
            MemEntry {
                value,
                byte_len,
                last_used: tick,
            },
        );
    }
}

struct DiskEntry {
    path: PathBuf,
    byte_len: u64,
    last_used: u64,
}

struct DiskIndex {
    entries: BTreeMap<PathBuf, DiskEntry>,
    total_bytes: u64,
    max_bytes: u64,
    scanned: bool,
}

impl DiskIndex {
    fn new(max_bytes: u64) -> Self {
        Self {
            entries: BTreeMap::new(),
            total_bytes: 0,
            max_bytes,
            scanned: false,
        }
    }

    fn ensure_scanned(&mut self, root: &Path, clock: &AtomicU64) {
        if self.scanned {
            return;
        }
        self.scanned = true;
        self.scan_dir(root, 0, clock);
    }

    // Include legacy <prefix>/ files for eviction only, and <namespace>/<prefix>/ files.
    fn scan_dir(&mut self, dir: &Path, depth: u8, clock: &AtomicU64) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if entry.file_name().as_encoded_bytes().starts_with(b".") {
                continue;
            }
            // DirEntry::metadata does not follow symlinks.
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() && depth < 2 {
                self.scan_dir(&entry.path(), depth + 1, clock);
            } else if meta.is_file() && depth > 0 {
                let path = entry.path();
                let byte_len = meta.len();
                self.total_bytes = self.total_bytes.saturating_add(byte_len);
                self.entries.insert(
                    path.clone(),
                    DiskEntry {
                        path,
                        byte_len,
                        last_used: clock.fetch_add(1, Ordering::Relaxed),
                    },
                );
            }
        }
    }

    fn touch(&mut self, path: &Path, byte_len: u64, tick: u64, evictions: &AtomicU64) {
        if let Some(existing) = self.entries.get_mut(path) {
            self.total_bytes = self
                .total_bytes
                .saturating_sub(existing.byte_len)
                .saturating_add(byte_len);
            existing.byte_len = byte_len;
            existing.last_used = tick;
        } else {
            self.total_bytes = self.total_bytes.saturating_add(byte_len);
            self.entries.insert(
                path.to_path_buf(),
                DiskEntry {
                    path: path.to_path_buf(),
                    byte_len,
                    last_used: tick,
                },
            );
        }
        while self.total_bytes > self.max_bytes && self.entries.len() > 1 {
            let victim = self
                .entries
                .iter()
                .filter(|(p, _)| p.as_path() != path)
                .min_by_key(|(_, e)| e.last_used)
                .map(|(p, _)| p.clone());
            let Some(victim_path) = victim else {
                break;
            };
            if let Some(removed) = self.entries.remove(&victim_path) {
                self.total_bytes = self.total_bytes.saturating_sub(removed.byte_len);
                let _ = fs::remove_file(&removed.path);
                evictions.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

/// A conversion refusal and its verified source travel together. Only the
/// caller can decide whether the original is an acceptable representation.
#[derive(Clone)]
enum FlightOutcome {
    Ready(Arc<CachedDerivative>),
    FallbackOriginal {
        original: Arc<CachedDerivative>,
        reason: MediaError,
    },
}

struct FlightSlot {
    result: Mutex<Option<Result<FlightOutcome, MediaError>>>,
    cvar: Condvar,
}

impl FlightSlot {
    fn new() -> Self {
        Self {
            result: Mutex::new(None),
            cvar: Condvar::new(),
        }
    }

    fn wait(&self) -> Result<FlightOutcome, MediaError> {
        let mut guard = self.result.lock().unwrap_or_else(PoisonError::into_inner);
        while guard.is_none() {
            guard = self
                .cvar
                .wait(guard)
                .unwrap_or_else(PoisonError::into_inner);
        }
        guard
            .as_ref()
            .cloned()
            .unwrap_or_else(|| Err(MediaError::Io("single-flight leader dropped".into())))
    }

    fn complete(&self, outcome: Result<FlightOutcome, MediaError>) {
        let mut guard = self.result.lock().unwrap_or_else(PoisonError::into_inner);
        *guard = Some(outcome);
        self.cvar.notify_all();
    }
}

/// Panic-safe RAII guard ensuring a single-flight entry is always removed and waiters woken.
struct FlightGuard<'a> {
    map: &'a Mutex<BTreeMap<CacheKey, Arc<FlightSlot>>>,
    key: Option<CacheKey>,
    slot: Arc<FlightSlot>,
}

impl<'a> FlightGuard<'a> {
    fn finish(mut self, outcome: Result<FlightOutcome, MediaError>) {
        if let Some(key) = self.key.take() {
            let mut map = self.map.lock().unwrap_or_else(PoisonError::into_inner);
            map.remove(&key);
        }
        self.slot.complete(outcome);
    }
}

impl Drop for FlightGuard<'_> {
    fn drop(&mut self) {
        if let Some(key) = self.key.take() {
            let mut map = self.map.lock().unwrap_or_else(PoisonError::into_inner);
            map.remove(&key);
            self.slot.complete(Err(MediaError::Io(
                "single-flight media transcode aborted".into(),
            )));
        }
    }
}

/// Thread-safe content-addressed server-side media derivative cache with single-flight
/// deduplication, bounded RAM LRU, and atomic disk persistence.
pub struct MediaCache {
    config: MediaCacheConfig,
    transcoder: Arc<dyn MediaTranscoder>,
    mem: Mutex<MemLru>,
    disk: Mutex<DiskIndex>,
    in_flight: Mutex<BTreeMap<CacheKey, Arc<FlightSlot>>>,
    clock: AtomicU64,
    stats: MediaCacheStats,
}

impl MediaCache {
    pub fn new(config: MediaCacheConfig) -> Self {
        Self::with_transcoder(config, Arc::new(BuiltInPureRustTranscoder))
    }

    pub fn in_keys_dir(keys_dir: &Path) -> Self {
        Self::new(MediaCacheConfig::in_dir(keys_dir.join("media-cache")))
    }

    pub fn with_transcoder(config: MediaCacheConfig, transcoder: Arc<dyn MediaTranscoder>) -> Self {
        let mem = Mutex::new(MemLru::new(config.max_mem_bytes));
        let disk = Mutex::new(DiskIndex::new(config.max_disk_bytes));
        Self {
            config,
            transcoder,
            mem,
            disk,
            in_flight: Mutex::new(BTreeMap::new()),
            clock: AtomicU64::new(1),
            stats: MediaCacheStats::default(),
        }
    }

    #[cfg(test)]
    pub fn stats(&self) -> MediaCacheSnapshot {
        self.stats.snapshot()
    }

    fn effective_format(&self, req: &MediaRequest) -> Result<MediaFormat, MediaError> {
        if req.explicit_format {
            return if self.transcoder.can_produce(&req.source_mime, req.format) {
                Ok(req.format)
            } else {
                Err(MediaError::UnsupportedFormat)
            };
        }
        let candidates = [
            (req.format, true),
            (MediaFormat::Webp, req.accept_webp),
            (MediaFormat::Original, req.accept_original),
        ];
        for (candidate, allowed) in candidates {
            if allowed && self.transcoder.can_produce(&req.source_mime, candidate) {
                return Ok(candidate);
            }
        }
        Err(MediaError::UnsupportedFormat)
    }

    fn cache_key_for(&self, req: &MediaRequest, eff_format: MediaFormat) -> CacheKey {
        if eff_format == MediaFormat::Original {
            return CacheKey::original(req.blob_hash);
        }
        let key = CacheKey {
            blob_hash: req.blob_hash,
            variant: req.variant,
            format: eff_format,
            max_width: req.max_width.unwrap_or(0),
            max_height: req.max_height.unwrap_or(0),
            quality: req.quality,
            cache_version: self.transcoder.cache_version(),
        };
        if self.transcoder.can_resize(&req.source_mime, eff_format) {
            key
        } else {
            key.full_size()
        }
    }

    fn read_disk_hit(&self, key: &CacheKey) -> Option<Arc<CachedDerivative>> {
        let path = key.disk_path(&self.config.cache_dir);
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file()
            || meta.len() > self.config.max_disk_bytes
            || self.config.max_disk_bytes == 0
        {
            return None;
        }
        let bytes = fs::read(&path).ok()?;
        let probed = sniff_image_meta(&bytes);
        let valid = match key.format {
            MediaFormat::Original => ct_eq_32(blake3::hash(&bytes).as_bytes(), &key.blob_hash),
            MediaFormat::Webp => probed.mime == Some("image/webp"),
            MediaFormat::Avif => probed.mime == Some("image/avif"),
        };
        if !valid {
            let _ = fs::remove_file(&path);
            return None;
        }
        let tick = {
            let mut disk = self.disk.lock().unwrap_or_else(PoisonError::into_inner);
            disk.ensure_scanned(&self.config.cache_dir, &self.clock);
            let tick = self.clock.fetch_add(1, Ordering::Relaxed);
            disk.touch(&path, bytes.len() as u64, tick, &self.stats.evictions_disk);
            tick
        };
        let entry = Arc::new(CachedDerivative {
            content_type: key.format.mime_type("application/octet-stream").into(),
            etag: key.etag(),
            format: key.format,
            width: probed.width,
            height: probed.height,
            bytes,
        });
        {
            let mut mem = self.mem.lock().unwrap_or_else(PoisonError::into_inner);
            mem.insert(
                key.clone(),
                Arc::clone(&entry),
                tick,
                &self.stats.evictions_mem,
            );
        }
        Some(entry)
    }

    fn write_disk_atomic(&self, key: &CacheKey, bytes: &[u8]) {
        if self.config.max_disk_bytes == 0 || bytes.len() as u64 > self.config.max_disk_bytes {
            return;
        }
        let final_path = key.disk_path(&self.config.cache_dir);
        let Some(subdir) = final_path.parent() else {
            return;
        };
        let _ = DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.config.cache_dir);
        let _ = DirBuilder::new().recursive(true).mode(0o700).create(subdir);

        let seq = CACHE_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = subdir.join(format!(".tmp.{}.{seq}", std::process::id()));
        let write_ok = (|| -> io::Result<()> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&tmp)?;
            file.write_all(bytes)?;
            file.flush()?;
            drop(file);
            fs::rename(&tmp, &final_path)?;
            Ok(())
        })();
        if write_ok.is_err() {
            let _ = fs::remove_file(&tmp);
            return;
        }
        let mut disk = self.disk.lock().unwrap_or_else(PoisonError::into_inner);
        disk.ensure_scanned(&self.config.cache_dir, &self.clock);
        let tick = self.clock.fetch_add(1, Ordering::Relaxed);
        disk.touch(
            &final_path,
            bytes.len() as u64,
            tick,
            &self.stats.evictions_disk,
        );
    }

    fn mem_hit(&self, key: &CacheKey) -> Option<Arc<CachedDerivative>> {
        let mut mem = self.mem.lock().unwrap_or_else(PoisonError::into_inner);
        let hit = mem.get(key, self.clock.fetch_add(1, Ordering::Relaxed))?;
        self.stats.mem_hits.fetch_add(1, Ordering::Relaxed);
        Some(hit)
    }

    fn store(&self, mut key: CacheKey, image: TranscodedImage) -> Arc<CachedDerivative> {
        let counter = match (image.transcoded, image.format) {
            (true, MediaFormat::Webp) => &self.stats.transcodes_webp,
            (true, MediaFormat::Avif) => &self.stats.transcodes_avif,
            _ => &self.stats.passthroughs,
        };
        counter.fetch_add(1, Ordering::Relaxed);

        // Key both tiers by the bytes actually produced, never the requested fallback target.
        if image.format == MediaFormat::Original {
            key = CacheKey::original(key.blob_hash);
        } else {
            key.format = image.format;
            if !image.transcoded {
                key = key.full_size();
            }
        }
        self.write_disk_atomic(&key, &image.bytes);
        let entry = Arc::new(CachedDerivative {
            bytes: image.bytes,
            content_type: image.content_type,
            etag: key.etag(),
            format: image.format,
            width: image.width,
            height: image.height,
        });
        let tick = self.clock.fetch_add(1, Ordering::Relaxed);
        let mut mem = self.mem.lock().unwrap_or_else(PoisonError::into_inner);
        mem.insert(key, Arc::clone(&entry), tick, &self.stats.evictions_mem);
        entry
    }

    fn fill_flight(
        &self,
        req: &MediaRequest,
        key: CacheKey,
        fetch_source: &mut dyn FnMut() -> Result<Vec<u8>, MediaError>,
    ) -> Result<FlightOutcome, MediaError> {
        let source = fetch_source()?;
        if source.len() > self.config.max_source_bytes {
            return Err(MediaError::SourceTooLarge(source.len() as u64));
        }
        if !ct_eq_32(blake3::hash(&source).as_bytes(), &req.blob_hash) {
            return Err(MediaError::NotFound);
        }

        // A label may rule out resizing even when the verified bytes turn out to be PNG.
        let target = key.format;
        let effective = MediaRequest {
            format: target,
            variant: key.variant,
            max_width: key.width_bound(),
            max_height: key.height_bound(),
            quality: key.quality,
            ..req.clone()
        };
        match self
            .transcoder
            .transcode(&source, &effective, target, self.config.max_decode_dim)
        {
            Ok(image) => Ok(FlightOutcome::Ready(self.store(key, image))),
            Err(
                reason @ (MediaError::UnsupportedFormat
                | MediaError::InvalidMedia(_)
                | MediaError::SourceTooLarge(_)),
            ) if target != MediaFormat::Original => {
                let meta = sniff_image_meta(&source);
                let image = TranscodedImage {
                    bytes: source,
                    content_type: "application/octet-stream".into(),
                    format: MediaFormat::Original,
                    width: meta.width,
                    height: meta.height,
                    transcoded: false,
                };
                Ok(FlightOutcome::FallbackOriginal {
                    original: self.store(key, image),
                    reason,
                })
            }
            Err(err) => Err(err),
        }
    }

    fn resolve_flight(
        &self,
        req: &MediaRequest,
        outcome: FlightOutcome,
        cache_hit: bool,
    ) -> Result<ResolvedMedia, MediaError> {
        let entry = match outcome {
            FlightOutcome::Ready(entry) => entry,
            FlightOutcome::FallbackOriginal { original, reason } => {
                if req.explicit_format || !req.accept_original {
                    return Err(reason);
                }
                original
            }
        };
        self.to_resolved(req, &entry, cache_hit)
    }

    fn to_resolved(
        &self,
        req: &MediaRequest,
        entry: &CachedDerivative,
        cache_hit: bool,
    ) -> Result<ResolvedMedia, MediaError> {
        // The flight shares bytes, not the leader's Accept policy or artifact metadata.
        if (req.explicit_format && entry.format != req.format)
            || (entry.format == MediaFormat::Original && !req.accept_original)
        {
            return Err(MediaError::UnsupportedFormat);
        }
        self.stats
            .bytes_served
            .fetch_add(entry.bytes.len() as u64, Ordering::Relaxed);
        Ok(ResolvedMedia {
            bytes: entry.bytes.clone(),
            content_type: if entry.format == MediaFormat::Original {
                req.source_mime.clone()
            } else {
                entry.content_type.clone()
            },
            etag: entry.etag.clone(),
            format: entry.format,
            cache_hit,
            width: entry.width,
            height: entry.height,
        })
    }
}

impl MediaResolver for MediaCache {
    fn peek_etag(&self, req: &MediaRequest) -> Option<String> {
        let eff_format = self.effective_format(req).ok()?;
        let key = self.cache_key_for(req, eff_format);
        Some(key.etag())
    }

    fn resolve(
        &self,
        req: &MediaRequest,
        fetch_source: &mut dyn FnMut() -> Result<Vec<u8>, MediaError>,
    ) -> Result<ResolvedMedia, MediaError> {
        let eff_format = self.effective_format(req)?;
        let key = self.cache_key_for(req, eff_format);
        if let Some(hit) = self.mem_hit(&key) {
            return self.to_resolved(req, &hit, true);
        }

        // Single-flight deduplication across concurrent swarm threads.
        let (slot, is_leader) = {
            let mut map = self
                .in_flight
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(existing) = map.get(&key) {
                (Arc::clone(existing), false)
            } else {
                let fresh = Arc::new(FlightSlot::new());
                map.insert(key.clone(), Arc::clone(&fresh));
                (fresh, true)
            }
        };

        if !is_leader {
            self.stats
                .singleflight_waits
                .fetch_add(1, Ordering::Relaxed);
            return self.resolve_flight(req, slot.wait()?, true);
        }

        let guard = FlightGuard {
            map: &self.in_flight,
            key: Some(key.clone()),
            slot,
        };
        // Only the leader reads disk. The preceding flight may have filled either tier
        // between this caller's memory miss and taking the in-flight lock.
        let hit = self.mem_hit(&key).or_else(|| {
            let hit = self.read_disk_hit(&key)?;
            self.stats.disk_hits.fetch_add(1, Ordering::Relaxed);
            Some(hit)
        });
        let cache_hit = hit.is_some();
        let outcome = if let Some(hit) = hit {
            Ok(FlightOutcome::Ready(hit))
        } else {
            self.stats.misses.fetch_add(1, Ordering::Relaxed);
            self.fill_flight(req, key, fetch_source)
        };
        guard.finish(outcome.clone());
        self.resolve_flight(req, outcome?, cache_hit)
    }
}

fn ct_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn encode_lower_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Use the same container probe as the artifact's advertised derivatives.
pub fn sniff_image_meta(bytes: &[u8]) -> ImageMeta {
    let probe = probe_image_header(bytes);
    ImageMeta {
        mime: probe.mime,
        width: probe.width,
        height: probe.height,
    }
}

// ------------------------------------------------------------------------------------------------
// Pure-Rust PNG decoder (non-interlaced, color types 0/2/3/4/6, 1/2/4/8/16-bit, PLTE + tRNS)
// ------------------------------------------------------------------------------------------------

/// Decode a static, non-interlaced PNG into RGBA8 pixels. Returns `Ok(None)` for APNG and
/// Adam7-interlaced PNGs; returns `Err` for malformed or bomb PNGs.
pub fn decode_png(data: &[u8], max_dim: u32) -> Result<Option<RgbaImage>, MediaError> {
    if data.len() < 33 || &data[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(MediaError::InvalidMedia("invalid PNG signature".into()));
    }
    let mut pos = 8usize;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut bit_depth = 0u8;
    let mut color_type = 0u8;
    let mut saw_ihdr = false;
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut trns: Option<Vec<u8>> = None;
    let mut idat = Vec::new();

    while pos + 12 <= data.len() {
        let len =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let ty = &data[pos + 4..pos + 8];
        let payload_start = pos + 8;
        let Some(payload_end) = payload_start.checked_add(len) else {
            return Err(MediaError::InvalidMedia("PNG chunk length overflow".into()));
        };
        let Some(next_pos) = payload_end.checked_add(4) else {
            return Err(MediaError::InvalidMedia("PNG chunk CRC overflow".into()));
        };
        if next_pos > data.len() {
            return Err(MediaError::InvalidMedia("truncated PNG chunk".into()));
        }
        let payload = &data[payload_start..payload_end];
        if ty == b"IHDR" {
            if len != 13 || saw_ihdr {
                return Err(MediaError::InvalidMedia("invalid PNG IHDR".into()));
            }
            width = u32::from_be_bytes([payload[0], payload[1], payload[2], payload[3]]);
            height = u32::from_be_bytes([payload[4], payload[5], payload[6], payload[7]]);
            bit_depth = payload[8];
            color_type = payload[9];
            let compression = payload[10];
            let filter_method = payload[11];
            let interlace = payload[12];
            if width == 0 || height == 0 || compression != 0 || filter_method != 0 {
                return Err(MediaError::InvalidMedia("unsupported PNG header".into()));
            }
            if width > max_dim
                || height > max_dim
                || u64::from(width) * u64::from(height) > BUILTIN_MAX_DECODE_PIXELS
            {
                return Err(MediaError::SourceTooLarge(
                    (width as u64)
                        .saturating_mul(height as u64)
                        .saturating_mul(4),
                ));
            }
            if interlace != 0 {
                return Ok(None);
            }
            saw_ihdr = true;
        } else if matches!(ty, b"acTL" | b"fcTL" | b"fdAT") {
            return Ok(None);
        } else if ty == b"PLTE" {
            if !len.is_multiple_of(3) || len > 256 * 3 {
                return Err(MediaError::InvalidMedia("invalid PNG PLTE".into()));
            }
            palette = payload
                .chunks_exact(3)
                .map(|c| [c[0], c[1], c[2]])
                .collect();
        } else if ty == b"tRNS" {
            trns = Some(payload.to_vec());
        } else if ty == b"IDAT" {
            idat.extend_from_slice(payload);
        } else if ty == b"IEND" {
            break;
        }
        pos = next_pos;
    }

    if !saw_ihdr || idat.is_empty() {
        return Err(MediaError::InvalidMedia("missing PNG IHDR or IDAT".into()));
    }

    let channels: usize = match (color_type, bit_depth) {
        (0, 1 | 2 | 4 | 8 | 16) => 1,
        (2, 8 | 16) => 3,
        (3, 1 | 2 | 4 | 8) => 1,
        (4, 8 | 16) => 2,
        (6, 8 | 16) => 4,
        _ => {
            return Err(MediaError::InvalidMedia(
                "unsupported PNG color type or bit depth".into(),
            ));
        }
    };
    if color_type == 3 && palette.is_empty() {
        return Err(MediaError::InvalidMedia("indexed PNG missing PLTE".into()));
    }

    let bits_per_pixel = channels * (bit_depth as usize);
    let row_bytes = (width as usize * bits_per_pixel).div_ceil(8);
    let bpp = bits_per_pixel.div_ceil(8).max(1);
    let expected_raw = (height as usize)
        .checked_mul(row_bytes + 1)
        .ok_or_else(|| MediaError::InvalidMedia("PNG scanline size overflow".into()))?;

    let mut raw = Vec::with_capacity(expected_raw.min(16 * 1024 * 1024));
    let mut decoder = ZlibDecoder::new(idat.as_slice()).take((expected_raw as u64) + 1);
    decoder
        .read_to_end(&mut raw)
        .map_err(|e| MediaError::InvalidMedia(format!("PNG zlib inflate failed: {e}")))?;
    if raw.len() != expected_raw {
        return Err(MediaError::InvalidMedia(
            "PNG inflated scanline byte count mismatch".into(),
        ));
    }

    let mut prev_row = vec![0u8; row_bytes];
    let mut cur_row = vec![0u8; row_bytes];
    let mut rgba = Vec::with_capacity((width as usize) * (height as usize) * 4);

    for y in 0..height as usize {
        let base = y * (row_bytes + 1);
        let filter = raw[base];
        let src = &raw[base + 1..base + 1 + row_bytes];
        unfilter_scanline(filter, src, &prev_row, &mut cur_row, bpp)?;
        expand_png_row(
            &cur_row,
            width as usize,
            color_type,
            bit_depth,
            &palette,
            trns.as_deref(),
            &mut rgba,
        )?;
        prev_row.copy_from_slice(&cur_row);
    }

    Ok(Some(RgbaImage {
        width,
        height,
        pixels: rgba,
    }))
}

fn unfilter_scanline(
    filter: u8,
    src: &[u8],
    prev: &[u8],
    dst: &mut [u8],
    bpp: usize,
) -> Result<(), MediaError> {
    match filter {
        0 => dst.copy_from_slice(src),
        1 => {
            for i in 0..src.len() {
                let left = if i >= bpp { dst[i - bpp] } else { 0 };
                dst[i] = src[i].wrapping_add(left);
            }
        }
        2 => {
            for i in 0..src.len() {
                dst[i] = src[i].wrapping_add(prev[i]);
            }
        }
        3 => {
            for i in 0..src.len() {
                let left = if i >= bpp { u16::from(dst[i - bpp]) } else { 0 };
                let up = u16::from(prev[i]);
                dst[i] = src[i].wrapping_add(((left + up) >> 1) as u8);
            }
        }
        4 => {
            for i in 0..src.len() {
                let a = if i >= bpp { dst[i - bpp] } else { 0 };
                let b = prev[i];
                let c = if i >= bpp { prev[i - bpp] } else { 0 };
                dst[i] = src[i].wrapping_add(paeth_predictor(a, b, c));
            }
        }
        _ => {
            return Err(MediaError::InvalidMedia(
                "unknown PNG scanline filter".into(),
            ));
        }
    }
    Ok(())
}

fn paeth_predictor(a: u8, b: u8, c: u8) -> u8 {
    let ia = i32::from(a);
    let ib = i32::from(b);
    let ic = i32::from(c);
    let p = ia + ib - ic;
    let pa = (p - ia).abs();
    let pb = (p - ib).abs();
    let pc = (p - ic).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn expand_png_row(
    row: &[u8],
    width: usize,
    color_type: u8,
    bit_depth: u8,
    palette: &[[u8; 3]],
    trns: Option<&[u8]>,
    out: &mut Vec<u8>,
) -> Result<(), MediaError> {
    match (color_type, bit_depth) {
        (6, 8) => out.extend_from_slice(&row[..width * 4]),
        (6, 16) => {
            for px in row[..width * 8].chunks_exact(8) {
                out.extend_from_slice(&[px[0], px[2], px[4], px[6]]);
            }
        }
        (2, 8) => {
            let key = trns.filter(|t| t.len() >= 6).map(|t| [t[1], t[3], t[5]]);
            for px in row[..width * 3].chunks_exact(3) {
                let a = if key == Some([px[0], px[1], px[2]]) {
                    0
                } else {
                    255
                };
                out.extend_from_slice(&[px[0], px[1], px[2], a]);
            }
        }
        (2, 16) => {
            let key = trns
                .filter(|t| t.len() >= 6)
                .map(|t| [t[0], t[1], t[2], t[3], t[4], t[5]]);
            for px in row[..width * 6].chunks_exact(6) {
                let a = if key == Some([px[0], px[1], px[2], px[3], px[4], px[5]]) {
                    0
                } else {
                    255
                };
                out.extend_from_slice(&[px[0], px[2], px[4], a]);
            }
        }
        (4, 8) => {
            for px in row[..width * 2].chunks_exact(2) {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
        }
        (4, 16) => {
            for px in row[..width * 4].chunks_exact(4) {
                out.extend_from_slice(&[px[0], px[0], px[0], px[2]]);
            }
        }
        (0, 8) => {
            let key = trns.filter(|t| t.len() >= 2).map(|t| t[1]);
            for &g in &row[..width] {
                let a = if key == Some(g) { 0 } else { 255 };
                out.extend_from_slice(&[g, g, g, a]);
            }
        }
        (0, 16) => {
            let key = trns.filter(|t| t.len() >= 2).map(|t| [t[0], t[1]]);
            for px in row[..width * 2].chunks_exact(2) {
                let a = if key == Some([px[0], px[1]]) { 0 } else { 255 };
                out.extend_from_slice(&[px[0], px[0], px[0], a]);
            }
        }
        (0, 1 | 2 | 4) => {
            let max_val = (1u8 << bit_depth) - 1;
            let key = trns.filter(|t| t.len() >= 2).map(|t| t[1] & max_val);
            for x in 0..width {
                let sample = read_sub_byte(row, x, bit_depth);
                let scaled = ((u16::from(sample) * 255) / u16::from(max_val)) as u8;
                let a = if key == Some(sample) { 0 } else { 255 };
                out.extend_from_slice(&[scaled, scaled, scaled, a]);
            }
        }
        (3, 1 | 2 | 4 | 8) => {
            for x in 0..width {
                let idx = if bit_depth == 8 {
                    row[x] as usize
                } else {
                    read_sub_byte(row, x, bit_depth) as usize
                };
                let rgb = *palette.get(idx).ok_or_else(|| {
                    MediaError::InvalidMedia("PNG palette index out of bounds".into())
                })?;
                let a = trns.and_then(|t| t.get(idx).copied()).unwrap_or(255);
                out.extend_from_slice(&[rgb[0], rgb[1], rgb[2], a]);
            }
        }
        _ => {
            return Err(MediaError::InvalidMedia(
                "unsupported PNG pixel expansion".into(),
            ));
        }
    }
    Ok(())
}

fn read_sub_byte(row: &[u8], x: usize, bit_depth: u8) -> u8 {
    let per_byte = 8 / (bit_depth as usize);
    let byte = row[x / per_byte];
    let shift = 8 - (bit_depth as usize) * ((x % per_byte) + 1);
    (byte >> shift) & ((1u8 << bit_depth) - 1)
}

// ------------------------------------------------------------------------------------------------
// Pure-Rust premultiplied-alpha area/bilinear downscaler (aspect-preserving, never upscales)
// ------------------------------------------------------------------------------------------------

pub fn fit_dimensions(
    src_w: u32,
    src_h: u32,
    max_w: Option<u32>,
    max_h: Option<u32>,
) -> (u32, u32) {
    let cap_w = max_w.unwrap_or(src_w).max(1);
    let cap_h = max_h.unwrap_or(src_h).max(1);
    if src_w <= cap_w && src_h <= cap_h {
        return (src_w, src_h);
    }
    let sx = (cap_w as f64) / (src_w as f64);
    let sy = (cap_h as f64) / (src_h as f64);
    let scale = sx.min(sy).min(1.0);
    let dst_w = ((src_w as f64) * scale).round().clamp(1.0, cap_w as f64) as u32;
    let dst_h = ((src_h as f64) * scale).round().clamp(1.0, cap_h as f64) as u32;
    (dst_w.min(src_w), dst_h.min(src_h))
}

pub fn downscale_rgba(img: &RgbaImage, max_w: Option<u32>, max_h: Option<u32>) -> RgbaImage {
    let (dst_w, dst_h) = fit_dimensions(img.width, img.height, max_w, max_h);
    if dst_w == img.width && dst_h == img.height {
        return img.clone();
    }
    let sw = img.width as usize;
    let sh = img.height as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    let mut out = vec![0u8; dw * dh * 4];

    if sw >= dw * 2 || sh >= dh * 2 {
        // Premultiplied area box filter (eliminates aliasing & dark halos on transparent edges).
        let scale_x = (sw as f64) / (dw as f64);
        let scale_y = (sh as f64) / (dh as f64);
        for dy in 0..dh {
            let y0 = (dy as f64) * scale_y;
            let y1 = ((dy + 1) as f64) * scale_y;
            let iy0 = (y0.floor() as usize).min(sh - 1);
            let iy1 = (y1.ceil() as usize).min(sh);
            for dx in 0..dw {
                let x0 = (dx as f64) * scale_x;
                let x1 = ((dx + 1) as f64) * scale_x;
                let ix0 = (x0.floor() as usize).min(sw - 1);
                let ix1 = (x1.ceil() as usize).min(sw);
                let mut sum_r = 0.0f64;
                let mut sum_g = 0.0f64;
                let mut sum_b = 0.0f64;
                let mut sum_a = 0.0f64;
                let mut sum_w = 0.0f64;
                for sy_i in iy0..iy1 {
                    let wy = ((sy_i + 1) as f64).min(y1) - (sy_i as f64).max(y0);
                    if wy <= 0.0 {
                        continue;
                    }
                    for sx_i in ix0..ix1 {
                        let wx = ((sx_i + 1) as f64).min(x1) - (sx_i as f64).max(x0);
                        if wx <= 0.0 {
                            continue;
                        }
                        let w = wx * wy;
                        let off = (sy_i * sw + sx_i) * 4;
                        let a = f64::from(img.pixels[off + 3]) / 255.0;
                        sum_r += f64::from(img.pixels[off]) * a * w;
                        sum_g += f64::from(img.pixels[off + 1]) * a * w;
                        sum_b += f64::from(img.pixels[off + 2]) * a * w;
                        sum_a += a * w;
                        sum_w += w;
                    }
                }
                let out_off = (dy * dw + dx) * 4;
                if sum_w > 0.0 && sum_a > 0.0 {
                    out[out_off] = (sum_r / sum_a).round().clamp(0.0, 255.0) as u8;
                    out[out_off + 1] = (sum_g / sum_a).round().clamp(0.0, 255.0) as u8;
                    out[out_off + 2] = (sum_b / sum_a).round().clamp(0.0, 255.0) as u8;
                    out[out_off + 3] = ((sum_a / sum_w) * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    } else {
        // Premultiplied bilinear filter for modest downscaling (< 2x).
        for dy in 0..dh {
            let fy =
                ((dy as f64 + 0.5) * (sh as f64) / (dh as f64) - 0.5).clamp(0.0, (sh - 1) as f64);
            let y0 = fy.floor() as usize;
            let y1 = (y0 + 1).min(sh - 1);
            let wy = fy - (y0 as f64);
            for dx in 0..dw {
                let fx = ((dx as f64 + 0.5) * (sw as f64) / (dw as f64) - 0.5)
                    .clamp(0.0, (sw - 1) as f64);
                let x0 = fx.floor() as usize;
                let x1 = (x0 + 1).min(sw - 1);
                let wx = fx - (x0 as f64);
                let samples = [
                    ((y0 * sw + x0) * 4, (1.0 - wx) * (1.0 - wy)),
                    ((y0 * sw + x1) * 4, wx * (1.0 - wy)),
                    ((y1 * sw + x0) * 4, (1.0 - wx) * wy),
                    ((y1 * sw + x1) * 4, wx * wy),
                ];
                let mut sum_r = 0.0f64;
                let mut sum_g = 0.0f64;
                let mut sum_b = 0.0f64;
                let mut sum_a = 0.0f64;
                for (off, w) in samples {
                    let a = f64::from(img.pixels[off + 3]) / 255.0;
                    sum_r += f64::from(img.pixels[off]) * a * w;
                    sum_g += f64::from(img.pixels[off + 1]) * a * w;
                    sum_b += f64::from(img.pixels[off + 2]) * a * w;
                    sum_a += a * w;
                }
                let out_off = (dy * dw + dx) * 4;
                if sum_a > 0.0 {
                    out[out_off] = (sum_r / sum_a).round().clamp(0.0, 255.0) as u8;
                    out[out_off + 1] = (sum_g / sum_a).round().clamp(0.0, 255.0) as u8;
                    out[out_off + 2] = (sum_b / sum_a).round().clamp(0.0, 255.0) as u8;
                    out[out_off + 3] = (sum_a * 255.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }

    RgbaImage {
        width: dst_w,
        height: dst_h,
        pixels: out,
    }
}

// ------------------------------------------------------------------------------------------------
// Spec-compliant RFC 9649 WebP Lossless (VP8L) Encoder (Pure Rust, zero unsafe, zero C-FFI)
// ------------------------------------------------------------------------------------------------

const CODE_LENGTH_ORDER: [usize; 19] = [
    17, 18, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16,
];

struct BitWriter {
    buf: Vec<u8>,
    acc: u64,
    bits: u32,
}

impl BitWriter {
    fn with_capacity(cap: usize) -> Self {
        Self {
            buf: Vec::with_capacity(cap),
            acc: 0,
            bits: 0,
        }
    }

    #[inline]
    fn write_bits(&mut self, val: u32, nbits: u32) {
        if nbits == 0 {
            return;
        }
        let mask = if nbits >= 32 {
            u64::from(u32::MAX)
        } else {
            (1u64 << nbits) - 1
        };
        self.acc |= (u64::from(val) & mask) << self.bits;
        self.bits += nbits;
        while self.bits >= 8 {
            self.buf.push((self.acc & 0xff) as u8);
            self.acc >>= 8;
            self.bits -= 8;
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 {
            self.buf.push((self.acc & 0xff) as u8);
        }
        self.buf
    }
}

#[inline]
fn bit_reverse(mut code: u32, nbits: u8) -> u32 {
    let mut rev = 0u32;
    for _ in 0..nbits {
        rev = (rev << 1) | (code & 1);
        code >>= 1;
    }
    rev
}

#[derive(Clone, Copy)]
enum Coin {
    Leaf(u16),
    Pair(u32, u32),
}

/// Optimal length-limited canonical Huffman lengths via Package-Merge (guarantees exact Kraft
/// equality `sum(2^(max_bits - len)) == 2^max_bits` and `1 <= len <= max_bits` for `n >= 2`).
fn package_merge_lengths(freqs: &[u32], max_bits: u8) -> Vec<u8> {
    let mut active: Vec<(u64, u16)> = freqs
        .iter()
        .enumerate()
        .filter(|&(_, &f)| f > 0)
        .map(|(s, &f)| (u64::from(f), s as u16))
        .collect();
    let mut lengths = vec![0u8; freqs.len()];
    let n = active.len();
    if n == 0 {
        return lengths;
    }
    if n == 1 {
        lengths[active[0].1 as usize] = 1;
        return lengths;
    }
    active.sort_unstable();

    let mut arena: Vec<Coin> = Vec::with_capacity(n * (max_bits as usize) * 2);
    let mut base: Vec<(u64, u32)> = Vec::with_capacity(n);
    for (f, sym) in active {
        let idx = arena.len() as u32;
        arena.push(Coin::Leaf(sym));
        base.push((f, idx));
    }

    let mut prev: Vec<(u64, u32)> = Vec::new();
    for _ in 0..max_bits {
        let mut cur = Vec::with_capacity(base.len() + prev.len() / 2);
        cur.extend_from_slice(&base);
        let mut j = 0usize;
        while j + 1 < prev.len() {
            let (w1, i1) = prev[j];
            let (w2, i2) = prev[j + 1];
            let idx = arena.len() as u32;
            arena.push(Coin::Pair(i1, i2));
            cur.push((w1.saturating_add(w2), idx));
            j += 2;
        }
        cur.sort_by_key(|&(w, _)| w);
        prev = cur;
    }

    let take = (2 * n - 2).min(prev.len());
    let mut stack: Vec<u32> = prev[..take].iter().map(|&(_, idx)| idx).collect();
    while let Some(idx) = stack.pop() {
        match arena[idx as usize] {
            Coin::Leaf(sym) => lengths[sym as usize] += 1,
            Coin::Pair(l, r) => {
                stack.push(l);
                stack.push(r);
            }
        }
    }
    lengths
}

fn canonical_codes(lengths: &[u8]) -> Vec<u32> {
    let max_len = lengths.iter().copied().max().unwrap_or(0) as usize;
    let mut bl_count = vec![0u32; max_len + 1];
    for &l in lengths {
        if l > 0 {
            bl_count[l as usize] += 1;
        }
    }
    let mut next_code = vec![0u32; max_len + 1];
    let mut code = 0u32;
    for bits in 1..=max_len {
        code = (code + bl_count[bits - 1]) << 1;
        next_code[bits] = code;
    }
    let mut codes = vec![0u32; lengths.len()];
    for (sym, &l) in lengths.iter().enumerate() {
        if l > 0 {
            let c = next_code[l as usize];
            next_code[l as usize] += 1;
            codes[sym] = bit_reverse(c, l);
        }
    }
    codes
}

fn write_prefix_code(
    bw: &mut BitWriter,
    freqs: &[u32],
    alphabet_size: usize,
) -> (Vec<u32>, Vec<u8>) {
    let used: Vec<usize> = freqs[..alphabet_size]
        .iter()
        .enumerate()
        .filter(|&(_, &f)| f > 0)
        .map(|(s, _)| s)
        .collect();

    if used.is_empty() {
        // Simple 1-symbol code for symbol 0 (0 bits per occurrence).
        bw.write_bits(1, 1);
        bw.write_bits(0, 1);
        bw.write_bits(0, 1);
        bw.write_bits(0, 1);
        return (vec![0; alphabet_size], vec![0; alphabet_size]);
    }
    if used.len() == 1 && used[0] <= 255 {
        let s0 = used[0] as u32;
        bw.write_bits(1, 1);
        bw.write_bits(0, 1);
        if s0 <= 1 {
            bw.write_bits(0, 1);
            bw.write_bits(s0, 1);
        } else {
            bw.write_bits(1, 1);
            bw.write_bits(s0, 8);
        }
        return (vec![0; alphabet_size], vec![0; alphabet_size]);
    }
    if used.len() == 2 && used[0] <= 255 && used[1] <= 255 {
        let s0 = used[0] as u32;
        let s1 = used[1] as u32;
        bw.write_bits(1, 1);
        bw.write_bits(1, 1);
        if s0 <= 1 {
            bw.write_bits(0, 1);
            bw.write_bits(s0, 1);
        } else {
            bw.write_bits(1, 1);
            bw.write_bits(s0, 8);
        }
        bw.write_bits(s1, 8);
        let mut codes = vec![0u32; alphabet_size];
        let mut lengths = vec![0u8; alphabet_size];
        codes[used[0]] = 0;
        lengths[used[0]] = 1;
        codes[used[1]] = 1;
        lengths[used[1]] = 1;
        return (codes, lengths);
    }

    // Normal canonical Huffman code: always ensure >= 2 active symbols for strict Kraft = 1.0.
    let mut adj_freqs = freqs[..alphabet_size].to_vec();
    if used.len() == 1 {
        adj_freqs[usize::from(used[0] == 0)] = 1;
    }
    let lengths = package_merge_lengths(&adj_freqs, 15);
    let codes = canonical_codes(&lengths);

    // RLE-encode `lengths` using RFC 9649 code-length symbols 0..=18.
    let mut tokens: Vec<(usize, u32, u32)> = Vec::with_capacity(alphabet_size);
    let mut i = 0usize;
    while i < alphabet_size {
        let l = lengths[i];
        if l == 0 {
            let mut run = 1usize;
            while i + run < alphabet_size && lengths[i + run] == 0 {
                run += 1;
            }
            let mut rem = run;
            while rem >= 11 {
                let take = rem.min(138);
                tokens.push((18, 7, (take - 11) as u32));
                rem -= take;
            }
            while rem >= 3 {
                let take = rem.min(10);
                tokens.push((17, 3, (take - 3) as u32));
                rem -= take;
            }
            while rem > 0 {
                tokens.push((0, 0, 0));
                rem -= 1;
            }
            i += run;
        } else {
            tokens.push((l as usize, 0, 0));
            i += 1;
            let mut run = 0usize;
            while i + run < alphabet_size && lengths[i + run] == l {
                run += 1;
            }
            let mut rem = run;
            while rem >= 3 {
                let take = rem.min(6);
                tokens.push((16, 2, (take - 3) as u32));
                rem -= take;
            }
            while rem > 0 {
                tokens.push((l as usize, 0, 0));
                rem -= 1;
            }
            i += run;
        }
    }

    let mut cl_freqs = [0u32; 19];
    for &(sym, _, _) in &tokens {
        cl_freqs[sym] += 1;
    }
    let cl_used: Vec<usize> = cl_freqs
        .iter()
        .enumerate()
        .filter(|&(_, &f)| f > 0)
        .map(|(s, _)| s)
        .collect();
    if cl_used.len() == 1 {
        cl_freqs[usize::from(cl_used[0] == 0)] = 1;
    }
    let cl_lengths = package_merge_lengths(&cl_freqs, 7);
    let cl_codes = canonical_codes(&cl_lengths);

    let mut num_cl = 4usize;
    for idx in (4..19).rev() {
        if cl_lengths[CODE_LENGTH_ORDER[idx]] != 0 {
            num_cl = idx + 1;
            break;
        }
    }

    bw.write_bits(0, 1); // Normal code
    bw.write_bits((num_cl - 4) as u32, 4);
    for &sym in &CODE_LENGTH_ORDER[..num_cl] {
        bw.write_bits(u32::from(cl_lengths[sym]), 3);
    }
    bw.write_bits(0, 1); // use_max_symbol = 0
    for &(sym, eb, ev) in &tokens {
        bw.write_bits(cl_codes[sym], u32::from(cl_lengths[sym]));
        if eb > 0 {
            bw.write_bits(ev, eb);
        }
    }

    (codes, lengths)
}

#[inline]
fn prefix_encode_value(v: u32) -> (usize, u32, u32) {
    if v <= 4 {
        return ((v - 1) as usize, 0, 0);
    }
    let x = v - 1;
    let msb = 31 - x.leading_zeros();
    let eb = msb - 1;
    let bit = (x >> eb) & 1;
    let code = (2 * msb + bit) as usize;
    let offset = (2 + bit) << eb;
    (code, eb, x - offset)
}

enum Vp8lOp {
    Literal([u8; 4]),
    Copy { length: u32, dist_code: u32 },
}

/// Encode an [`RgbaImage`] into a spec-compliant RFC 9649 RIFF `WEBP` `VP8L` lossless bitstream.
pub fn encode_webp_vp8l(img: &RgbaImage) -> Result<Vec<u8>, MediaError> {
    if img.width == 0 || img.height == 0 || img.width > 16_384 || img.height > 16_384 {
        return Err(MediaError::InvalidMedia(
            "image dimensions out of VP8L 1..=16384 range".into(),
        ));
    }
    let total_px = (img.width as usize)
        .checked_mul(img.height as usize)
        .ok_or_else(|| MediaError::InvalidMedia("pixel count overflow".into()))?;
    if img.pixels.len() != total_px * 4 {
        return Err(MediaError::InvalidMedia(
            "RGBA buffer length mismatch".into(),
        ));
    }

    let width = img.width as usize;
    let mut alpha_used = false;
    let mut transformed: Vec<[u8; 4]> = Vec::with_capacity(total_px);
    for px in img.pixels.chunks_exact(4) {
        let (r, g, b, a) = (px[0], px[1], px[2], px[3]);
        if a != 255 {
            alpha_used = true;
        }
        // Forward Subtract-Green transform (RFC 9649 §3.3).
        transformed.push([r.wrapping_sub(g), g, b.wrapping_sub(g), a]);
    }

    // Fast 16K-slot LZ77 backward-reference pass.
    let mut ops: Vec<Vp8lOp> = Vec::with_capacity(total_px / 2 + 16);
    let mut hash_table = vec![u32::MAX; 16_384];
    let pixel_hash = |p: [u8; 4]| -> usize {
        let v = (p[0] as usize).wrapping_mul(31)
            ^ (p[1] as usize).wrapping_mul(131)
            ^ (p[2] as usize).wrapping_mul(997)
            ^ (p[3] as usize).wrapping_mul(4099);
        v & 0x3fff
    };

    let mut i = 0usize;
    while i < total_px {
        let cur = transformed[i];
        let mut best_len = 0usize;
        let mut best_dist_code = 0u32;

        // Check left pixel (dist=1 -> 2D code 2), above pixel (dist=width -> 2D code 1),
        // and open-addressed hash table match (1D dist -> d + 120).
        let mut candidates = [(0usize, 0u32); 3];
        let mut num_cand = 0usize;
        if i >= 1 {
            candidates[num_cand] = (1, 2);
            num_cand += 1;
        }
        if width > 1 && i >= width {
            candidates[num_cand] = (width, 1);
            num_cand += 1;
        }
        let h_idx = pixel_hash(cur);
        let prev = hash_table[h_idx];
        if prev != u32::MAX {
            let d = i - (prev as usize);
            if (2..=1_048_456).contains(&d) && d != width {
                candidates[num_cand] = (d, (d as u32) + 120);
                num_cand += 1;
            }
        }

        let max_match = 4096.min(total_px - i);
        for &(d, dc) in &candidates[..num_cand] {
            if transformed[i - d] == cur {
                let mut ml = 1usize;
                while ml < max_match && transformed[i - d + ml] == transformed[i + ml] {
                    ml += 1;
                }
                if ml >= 3 && ml > best_len {
                    best_len = ml;
                    best_dist_code = dc;
                }
            }
        }

        if best_len >= 3 {
            ops.push(Vp8lOp::Copy {
                length: best_len as u32,
                dist_code: best_dist_code,
            });
            for k in 0..best_len {
                hash_table[pixel_hash(transformed[i + k])] = (i + k) as u32;
            }
            i += best_len;
        } else {
            ops.push(Vp8lOp::Literal(cur));
            hash_table[h_idx] = i as u32;
            i += 1;
        }
    }

    let mut g_freq = [0u32; 280];
    let mut r_freq = [0u32; 256];
    let mut b_freq = [0u32; 256];
    let mut a_freq = [0u32; 256];
    let mut d_freq = [0u32; 40];
    for op in &ops {
        match *op {
            Vp8lOp::Literal([r, g, b, a]) => {
                g_freq[g as usize] += 1;
                r_freq[r as usize] += 1;
                b_freq[b as usize] += 1;
                a_freq[a as usize] += 1;
            }
            Vp8lOp::Copy { length, dist_code } => {
                let (lc, _, _) = prefix_encode_value(length);
                let (dc_sym, _, _) = prefix_encode_value(dist_code);
                g_freq[256 + lc] += 1;
                d_freq[dc_sym] += 1;
            }
        }
    }

    let mut bw = BitWriter::with_capacity(total_px + 256);
    // Transform list: SubtractGreen (present=1, type=2), end of transforms (0).
    bw.write_bits(1, 1);
    bw.write_bits(2, 2);
    bw.write_bits(0, 1);
    // color_cache_used = 0, use_meta_prefix = 0.
    bw.write_bits(0, 1);
    bw.write_bits(0, 1);

    let (g_c, g_l) = write_prefix_code(&mut bw, &g_freq, 280);
    let (r_c, r_l) = write_prefix_code(&mut bw, &r_freq, 256);
    let (b_c, b_l) = write_prefix_code(&mut bw, &b_freq, 256);
    let (a_c, a_l) = write_prefix_code(&mut bw, &a_freq, 256);
    let (d_c, d_l) = write_prefix_code(&mut bw, &d_freq, 40);

    for op in &ops {
        match *op {
            Vp8lOp::Literal([r, g, b, a]) => {
                bw.write_bits(g_c[g as usize], u32::from(g_l[g as usize]));
                bw.write_bits(r_c[r as usize], u32::from(r_l[r as usize]));
                bw.write_bits(b_c[b as usize], u32::from(b_l[b as usize]));
                bw.write_bits(a_c[a as usize], u32::from(a_l[a as usize]));
            }
            Vp8lOp::Copy { length, dist_code } => {
                let (lc, leb, lev) = prefix_encode_value(length);
                let (dc_sym, deb, dev) = prefix_encode_value(dist_code);
                bw.write_bits(g_c[256 + lc], u32::from(g_l[256 + lc]));
                bw.write_bits(lev, leb);
                bw.write_bits(d_c[dc_sym], u32::from(d_l[dc_sym]));
                bw.write_bits(dev, deb);
            }
        }
    }

    let bitstream = bw.finish();
    let payload_len = 5usize
        .checked_add(bitstream.len())
        .ok_or_else(|| MediaError::InvalidMedia("VP8L payload overflow".into()))?;
    let pad = payload_len & 1;
    let riff_size = u32::try_from(4 + 8 + payload_len + pad)
        .map_err(|_| MediaError::InvalidMedia("RIFF size exceeds u32".into()))?;
    let chunk_size = u32::try_from(payload_len)
        .map_err(|_| MediaError::InvalidMedia("VP8L chunk exceeds u32".into()))?;

    let mut out = Vec::with_capacity(20 + payload_len + pad);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(b"VP8L");
    out.extend_from_slice(&chunk_size.to_le_bytes());
    out.push(0x2f);
    let header_word: u32 = ((img.width - 1) & 0x3fff)
        | (((img.height - 1) & 0x3fff) << 14)
        | (u32::from(alpha_used) << 28);
    out.extend_from_slice(&header_word.to_le_bytes());
    out.extend_from_slice(&bitstream);
    if pad == 1 {
        out.push(0);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::Compression;
    use flate2::write::ZlibEncoder;
    use std::sync::atomic::AtomicUsize;
    use std::thread;
    use std::time::Duration;

    fn make_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::from(&b"\x89PNG\r\n\x1a\n"[..]);
        let mut ihdr = Vec::with_capacity(13);
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        push_png_chunk(&mut out, b"IHDR", &ihdr);

        let mut scanlines = Vec::with_capacity((height as usize) * ((width as usize) * 4 + 1));
        for y in 0..height as usize {
            scanlines.push(0);
            let start = y * (width as usize) * 4;
            scanlines.extend_from_slice(&rgba[start..start + (width as usize) * 4]);
        }
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(&scanlines).unwrap();
        let compressed = enc.finish().unwrap();
        push_png_chunk(&mut out, b"IDAT", &compressed);
        push_png_chunk(&mut out, b"IEND", &[]);
        out
    }

    fn push_png_chunk(out: &mut Vec<u8>, ty: &[u8; 4], payload: &[u8]) {
        out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        out.extend_from_slice(ty);
        out.extend_from_slice(payload);
        let crc = crc32_ieee(ty, payload);
        out.extend_from_slice(&crc.to_be_bytes());
    }

    fn crc32_ieee(ty: &[u8; 4], payload: &[u8]) -> u32 {
        let mut crc = 0xffff_ffffu32;
        for &b in ty.iter().chain(payload.iter()) {
            crc ^= u32::from(b);
            for _ in 0..8 {
                crc = if (crc & 1) != 0 {
                    (crc >> 1) ^ 0xedb8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }

    // Independent RFC 9649 VP8L decoder to verify encoded bitstreams bit-for-bit.
    struct BitReader<'a> {
        data: &'a [u8],
        pos: usize,
        acc: u64,
        bits: u32,
    }

    impl<'a> BitReader<'a> {
        fn new(data: &'a [u8]) -> Self {
            Self {
                data,
                pos: 0,
                acc: 0,
                bits: 0,
            }
        }

        fn read_bits(&mut self, n: u32) -> u32 {
            while self.bits < n {
                let b = if self.pos < self.data.len() {
                    let v = self.data[self.pos];
                    self.pos += 1;
                    v
                } else {
                    0
                };
                self.acc |= u64::from(b) << self.bits;
                self.bits += 8;
            }
            let mask = if n >= 32 {
                u64::from(u32::MAX)
            } else {
                (1u64 << n) - 1
            };
            let out = (self.acc & mask) as u32;
            self.acc >>= n;
            self.bits -= n;
            out
        }
    }

    struct HuffDecoder {
        single: Option<usize>,
        max_len: u8,
        table: BTreeMap<(u8, u32), usize>,
    }

    impl HuffDecoder {
        fn from_lengths(lengths: &[u8]) -> Self {
            let max_len = lengths.iter().copied().max().unwrap_or(0);
            if max_len == 0 {
                return Self {
                    single: Some(0),
                    max_len: 0,
                    table: BTreeMap::new(),
                };
            }
            let codes = canonical_codes(lengths);
            let mut table = BTreeMap::new();
            for (sym, &l) in lengths.iter().enumerate() {
                if l > 0 {
                    table.insert((l, codes[sym]), sym);
                }
            }
            Self {
                single: None,
                max_len,
                table,
            }
        }

        fn decode(&self, br: &mut BitReader<'_>) -> usize {
            if let Some(s) = self.single {
                return s;
            }
            let mut bits = 0u32;
            for l in 1..=self.max_len {
                bits |= br.read_bits(1) << (l - 1);
                if let Some(&sym) = self.table.get(&(l, bits)) {
                    return sym;
                }
            }
            panic!("invalid VP8L Huffman code");
        }
    }

    fn read_prefix_tree(br: &mut BitReader<'_>, alphabet_size: usize) -> HuffDecoder {
        if br.read_bits(1) == 1 {
            let num = br.read_bits(1) + 1;
            let is_8 = br.read_bits(1);
            let s0 = br.read_bits(if is_8 == 1 { 8 } else { 1 }) as usize;
            if num == 1 {
                return HuffDecoder {
                    single: Some(s0),
                    max_len: 0,
                    table: BTreeMap::new(),
                };
            }
            let s1 = br.read_bits(8) as usize;
            let mut table = BTreeMap::new();
            table.insert((1, 0), s0);
            table.insert((1, 1), s1);
            return HuffDecoder {
                single: None,
                max_len: 1,
                table,
            };
        }
        let num_cl = (br.read_bits(4) + 4) as usize;
        let mut cl_lengths = [0u8; 19];
        for &sym in &CODE_LENGTH_ORDER[..num_cl] {
            cl_lengths[sym] = br.read_bits(3) as u8;
        }
        let cl_tree = HuffDecoder::from_lengths(&cl_lengths);
        assert_eq!(br.read_bits(1), 0);
        let mut lengths = vec![0u8; alphabet_size];
        let mut prev = 8u8;
        let mut i = 0usize;
        while i < alphabet_size {
            let sym = cl_tree.decode(br);
            match sym {
                0..=15 => {
                    lengths[i] = sym as u8;
                    if sym != 0 {
                        prev = sym as u8;
                    }
                    i += 1;
                }
                16 => {
                    let rep = (br.read_bits(2) + 3) as usize;
                    for _ in 0..rep {
                        lengths[i] = prev;
                        i += 1;
                    }
                }
                17 => {
                    let rep = (br.read_bits(3) + 3) as usize;
                    i += rep;
                }
                18 => {
                    let rep = (br.read_bits(7) + 11) as usize;
                    i += rep;
                }
                _ => panic!("bad code-length symbol"),
            }
        }
        HuffDecoder::from_lengths(&lengths)
    }

    fn decode_prefix_val(br: &mut BitReader<'_>, code: usize) -> usize {
        if code < 4 {
            return code + 1;
        }
        let eb = (code - 2) >> 1;
        let offset = (2 + (code & 1)) << eb;
        offset + (br.read_bits(eb as u32) as usize) + 1
    }

    fn decode_vp8l(webp: &[u8]) -> RgbaImage {
        assert_eq!(&webp[..4], b"RIFF");
        assert_eq!(&webp[8..12], b"WEBP");
        assert_eq!(&webp[12..16], b"VP8L");
        let riff_size = u32::from_le_bytes([webp[4], webp[5], webp[6], webp[7]]) as usize;
        assert_eq!(riff_size + 8, webp.len());
        let chunk_size = u32::from_le_bytes([webp[16], webp[17], webp[18], webp[19]]) as usize;
        let payload = &webp[20..20 + chunk_size];
        assert_eq!(payload[0], 0x2f);
        let hw = u32::from_le_bytes([payload[1], payload[2], payload[3], payload[4]]);
        let w = (hw & 0x3fff) + 1;
        let h = ((hw >> 14) & 0x3fff) + 1;
        assert_eq!((hw >> 29) & 7, 0);
        let mut br = BitReader::new(&payload[5..]);
        let mut sub_green = false;
        while br.read_bits(1) == 1 {
            assert_eq!(br.read_bits(2), 2);
            sub_green = true;
        }
        assert_eq!(br.read_bits(1), 0);
        assert_eq!(br.read_bits(1), 0);
        let g_tree = read_prefix_tree(&mut br, 280);
        let r_tree = read_prefix_tree(&mut br, 256);
        let b_tree = read_prefix_tree(&mut br, 256);
        let a_tree = read_prefix_tree(&mut br, 256);
        let d_tree = read_prefix_tree(&mut br, 40);
        let total = (w as usize) * (h as usize);
        let mut px: Vec<[u8; 4]> = Vec::with_capacity(total);
        while px.len() < total {
            let sym = g_tree.decode(&mut br);
            if sym < 256 {
                let r = r_tree.decode(&mut br) as u8;
                let b = b_tree.decode(&mut br) as u8;
                let a = a_tree.decode(&mut br) as u8;
                px.push([r, sym as u8, b, a]);
            } else {
                let length = decode_prefix_val(&mut br, sym - 256);
                let dc_sym = d_tree.decode(&mut br);
                let dc = decode_prefix_val(&mut br, dc_sym);
                let dist = match dc {
                    1 => w as usize,
                    2 => 1usize,
                    n if n > 120 => n - 120,
                    other => panic!("unexpected 2D distance code {other}"),
                };
                for _ in 0..length {
                    let copied = px[px.len() - dist];
                    px.push(copied);
                }
            }
        }
        let mut out = Vec::with_capacity(total * 4);
        for [mut r, g, mut b, a] in px {
            if sub_green {
                r = r.wrapping_add(g);
                b = b.wrapping_add(g);
            }
            out.extend_from_slice(&[r, g, b, a]);
        }
        RgbaImage {
            width: w,
            height: h,
            pixels: out,
        }
    }

    fn media_request_for(
        bytes: &[u8],
        mime: &str,
        variant: MediaVariant,
        format: MediaFormat,
    ) -> MediaRequest {
        let hash = *blake3::hash(bytes).as_bytes();
        MediaRequest {
            blob_hash: hash,
            blob_hash_hex: encode_lower_hex(&hash),
            source_mime: mime.to_string(),
            variant,
            format,
            explicit_format: false,
            max_width: variant.default_max_width(),
            max_height: variant.default_max_height(),
            quality: variant.default_quality(),
            accept_webp: true,
            accept_avif: true,
            accept_original: true,
        }
    }

    fn png_header(width: u32, height: u32, interlace: u8) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = width.to_be_bytes().to_vec();
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, interlace]);
        push_png_chunk(&mut png, b"IHDR", &ihdr);
        png
    }

    fn interlaced_png() -> Vec<u8> {
        // One pixel occupies just the first Adam7 pass.
        let mut png = png_header(1, 1, 1);
        png.extend_from_slice(&make_png(1, 1, &[255; 4])[33..]);
        png
    }

    fn animated_png() -> Vec<u8> {
        let mut png = png_header(1, 1, 0);
        push_png_chunk(&mut png, b"acTL", &[0, 0, 0, 2, 0, 0, 0, 0]);
        for seq in [0u32, 1] {
            let mut frame = [0; 26];
            frame[..4].copy_from_slice(&seq.to_be_bytes());
            frame[7] = 1;
            frame[11] = 1;
            frame[21] = 10;
            push_png_chunk(&mut png, b"fcTL", &frame);
            let still = make_png(1, 1, &[seq as u8 * 255, 0, 0, 255]);
            let compressed = &still[41..still.len() - 16];
            if seq == 0 {
                push_png_chunk(&mut png, b"IDAT", compressed);
            } else {
                let mut data = 2u32.to_be_bytes().to_vec();
                data.extend_from_slice(compressed);
                push_png_chunk(&mut png, b"fdAT", &data);
            }
        }
        push_png_chunk(&mut png, b"IEND", &[]);
        png
    }

    fn grayscale_jpeg() -> Vec<u8> {
        // Baseline 1x1 JPEG: unit quantizers and one zero block (DC zero, AC end-of-block).
        let mut jpeg = vec![0xff, 0xd8, 0xff, 0xdb, 0, 67, 0];
        jpeg.extend_from_slice(&[1; 64]);
        jpeg.extend_from_slice(&[0xff, 0xc0, 0, 11, 8, 0, 1, 0, 1, 1, 1, 0x11, 0]);
        jpeg.extend_from_slice(&[0xff, 0xc4, 0, 38]);
        for table in [0, 0x10] {
            jpeg.extend_from_slice(&[table, 1]);
            jpeg.extend_from_slice(&[0; 16]);
        }
        jpeg.extend_from_slice(&[0xff, 0xda, 0, 8, 1, 1, 0, 0, 63, 0, 0x3f, 0xff, 0xd9]);
        jpeg
    }

    fn check_png_fallback(bytes: &[u8]) -> MediaError {
        check_fallback(bytes, "image/png", MediaFormat::Webp)
    }

    fn check_fallback(bytes: &[u8], mime: &str, target: MediaFormat) -> MediaError {
        let machine = proofs_host::Machine::new();
        let cache = MediaCache::in_keys_dir(&machine.keys());
        let mut req = media_request_for(bytes, mime, MediaVariant::Full, target);
        let mut fetch = || Ok(bytes.to_vec());
        let result = cache.resolve(&req, &mut fetch).unwrap();
        assert_eq!(result.format, MediaFormat::Original);
        assert_eq!(result.bytes, bytes);
        assert_eq!(result.content_type, req.source_mime);
        assert_eq!(
            result.etag,
            format!("\"blake3:{}:full:original\"", req.blob_hash_hex)
        );

        req.explicit_format = true;
        let reason = cache.resolve(&req, &mut fetch).unwrap_err();
        req.explicit_format = false;
        req.accept_original = false;
        assert_eq!(cache.resolve(&req, &mut fetch).unwrap_err(), reason);

        let restarted = MediaCache::in_keys_dir(&machine.keys());
        req.format = MediaFormat::Original;
        req.explicit_format = true;
        req.accept_original = true;
        let disk = restarted
            .resolve(&req, &mut || panic!("original not cached"))
            .unwrap();
        assert_eq!(disk.bytes, bytes);
        assert!(disk.cache_hit);
        reason
    }

    #[test]
    fn oversized_png_falls_back_only_in_auto_for_both_decode_limits() {
        for (width, height) in [(1280, 9000), (8192, 4097)] {
            // The IHDR alone must stop decoding, before any IDAT is needed.
            let png = png_header(width, height, 0);
            assert!(matches!(
                check_png_fallback(&png),
                MediaError::SourceTooLarge(_)
            ));
        }
    }

    #[test]
    fn mislabeled_png_preserves_jpeg_bytes_or_reports_invalid_media() {
        assert!(matches!(
            check_png_fallback(&grayscale_jpeg()),
            MediaError::InvalidMedia(_)
        ));
    }

    #[test]
    fn apng_is_never_flattened_to_the_default_frame() {
        let apng = animated_png();
        assert_eq!(decode_png(&apng, DEFAULT_MAX_DECODE_DIM), Ok(None));
        assert_eq!(check_png_fallback(&apng), MediaError::UnsupportedFormat);
    }

    #[test]
    fn png_fallback_requires_a_verified_in_budget_source() {
        let machine = proofs_host::Machine::new();
        let mut config = MediaCacheConfig::in_dir(machine.keys().join("media-cache"));
        config.max_source_bytes = 1;
        let cache = MediaCache::new(config);
        let req = media_request_for(b"xx", "image/png", MediaVariant::Full, MediaFormat::Webp);
        for error in [
            MediaError::AccessDenied,
            MediaError::NotFound,
            MediaError::Io("read failed".into()),
            MediaError::SourceTooLarge(2),
        ] {
            assert_eq!(cache.resolve(&req, &mut || Err(error.clone())), Err(error));
        }
        assert_eq!(
            cache.resolve(&req, &mut || Ok(b"xx".to_vec())),
            Err(MediaError::SourceTooLarge(2))
        );
        assert_eq!(
            cache.resolve(&req, &mut || Ok(vec![0])),
            Err(MediaError::NotFound)
        );
    }

    #[test]
    fn interlaced_png_singleflight_keeps_each_callers_format_policy() {
        let png = interlaced_png();
        for explicit_leads in [true, false] {
            let machine = proofs_host::Machine::new();
            let cache = MediaCache::in_keys_dir(&machine.keys());
            let mut lead =
                media_request_for(&png, "image/png", MediaVariant::Full, MediaFormat::Webp);
            let mut wait = lead.clone();
            lead.explicit_format = explicit_leads;
            wait.explicit_format = !explicit_leads;

            let (started, fetching) = std::sync::mpsc::channel();
            let (leader, waiter) = thread::scope(|scope| {
                let leader = scope.spawn(|| {
                    cache.resolve(&lead, &mut || {
                        started.send(()).unwrap();
                        while cache.stats().singleflight_waits == 0 {
                            thread::yield_now();
                        }
                        Ok(png.clone())
                    })
                });
                fetching.recv().unwrap();
                let waiter = cache.resolve(&wait, &mut || panic!("waiter fetched source"));
                (leader.join().unwrap(), waiter)
            });
            let (explicit, auto) = if explicit_leads {
                (leader, waiter)
            } else {
                (waiter, leader)
            };
            assert_eq!(explicit, Err(MediaError::UnsupportedFormat));
            let original = auto.unwrap();
            assert_eq!(original.format, MediaFormat::Original);
            assert_eq!(original.bytes, png);
            assert_eq!(original.cache_hit, explicit_leads);
            assert_eq!(cache.stats().singleflight_waits, 1);
        }
    }

    #[test]
    fn mislabeled_webp_and_avif_fall_back_only_when_original_is_acceptable() {
        for png in [interlaced_png(), animated_png()] {
            assert_eq!(
                check_fallback(&png, "image/webp", MediaFormat::Webp),
                MediaError::UnsupportedFormat
            );
        }
        assert_eq!(
            check_fallback(&png_header(1280, 9000, 0), "image/webp", MediaFormat::Webp),
            MediaError::SourceTooLarge(1280 * 9000 * 4)
        );
        for bytes in [grayscale_jpeg(), b"<html></html>".to_vec()] {
            assert_eq!(
                check_fallback(&bytes, "image/webp", MediaFormat::Webp),
                MediaError::InvalidMedia("source bytes are neither PNG nor WebP".into())
            );
            assert_eq!(
                check_fallback(&bytes, "image/avif", MediaFormat::Avif),
                MediaError::InvalidMedia("source bytes are not AVIF".into())
            );
        }
    }

    #[test]
    fn png_labeled_webp_cannot_fill_a_full_size_slot_with_a_thumbnail() {
        let machine = proofs_host::Machine::new();
        let cache = MediaCache::in_keys_dir(&machine.keys());
        let png = make_png(640, 1, &[255; 640 * 4]);
        let thumb = media_request_for(&png, "image/webp", MediaVariant::Thumb, MediaFormat::Webp);
        let result = cache.resolve(&thumb, &mut || Ok(png.clone())).unwrap();
        assert_eq!(result.etag, cache.peek_etag(&thumb).unwrap());
        assert_eq!(decode_vp8l(&result.bytes).width, 640);
        let mut full = media_request_for(&png, "image/png", MediaVariant::Full, MediaFormat::Webp);
        full.quality = thumb.quality;
        let shared = cache
            .resolve(&full, &mut || panic!("full slot missed"))
            .unwrap();
        assert_eq!(shared.width, Some(640));
        assert_eq!(shared.bytes, result.bytes);
    }

    #[test]
    fn native_webp_labeled_png_is_cached_only_as_full_size() {
        let machine = proofs_host::Machine::new();
        let cache = MediaCache::in_keys_dir(&machine.keys());
        let webp = encode_webp_vp8l(&RgbaImage {
            width: 640,
            height: 1,
            pixels: vec![255; 640 * 4],
        })
        .unwrap();
        let thumb = media_request_for(&webp, "image/png", MediaVariant::Thumb, MediaFormat::Webp);
        let result = cache.resolve(&thumb, &mut || Ok(webp.clone())).unwrap();
        assert_eq!(result.bytes, webp);
        let mut full =
            media_request_for(&webp, "image/webp", MediaVariant::Full, MediaFormat::Webp);
        full.quality = thumb.quality;
        assert_eq!(result.etag, cache.peek_etag(&full).unwrap());
        let hit = cache
            .resolve(&full, &mut || panic!("passthrough not cached"))
            .unwrap();
        assert_eq!(hit.bytes, webp);
        assert_eq!(hit.width, Some(640));
        assert_eq!(cache.stats().transcodes_webp, 0);
    }

    #[test]
    fn cross_label_singleflight_shares_the_refusal_not_the_callers_policy() {
        use std::sync::mpsc;

        for (bytes, reason) in [
            (interlaced_png(), MediaError::UnsupportedFormat),
            (animated_png(), MediaError::UnsupportedFormat),
            (
                png_header(1280, 9000, 0),
                MediaError::SourceTooLarge(1280 * 9000 * 4),
            ),
            (
                grayscale_jpeg(),
                MediaError::InvalidMedia("source bytes are neither PNG nor WebP".into()),
            ),
        ] {
            let auto =
                media_request_for(&bytes, "image/png", MediaVariant::Full, MediaFormat::Webp);
            let explicit = MediaRequest {
                source_mime: "image/webp".into(),
                explicit_format: true,
                ..auto.clone()
            };
            for explicit_leads in [true, false] {
                let machine = proofs_host::Machine::new();
                let cache = &MediaCache::in_keys_dir(&machine.keys());
                let (lead, wait) = if explicit_leads {
                    (&explicit, &auto)
                } else {
                    (&auto, &explicit)
                };
                let (started, fetching) = mpsc::channel();
                let (release, resume) = mpsc::channel();
                let source = &bytes;
                let (leader, waiter) = thread::scope(|scope| {
                    let leader = scope.spawn(move || {
                        cache.resolve(lead, &mut || {
                            started.send(()).unwrap();
                            resume.recv().unwrap();
                            Ok(source.clone())
                        })
                    });
                    fetching.recv().unwrap();
                    let waiter =
                        scope.spawn(|| cache.resolve(wait, &mut || panic!("second fetch")));
                    while cache.stats().singleflight_waits == 0 && !waiter.is_finished() {
                        thread::yield_now();
                    }
                    release.send(()).unwrap();
                    (leader.join().unwrap(), waiter.join().unwrap())
                });
                let (refused, accepted) = if explicit_leads {
                    (leader, waiter)
                } else {
                    (waiter, leader)
                };
                assert_eq!(cache.stats().singleflight_waits, 1);
                assert_eq!(refused, Err(reason.clone()));
                let original = accepted.unwrap();
                assert_eq!(original.format, MediaFormat::Original);
                assert_eq!(original.bytes, bytes);
                assert_eq!(original.content_type, "image/png");
                assert_eq!(
                    original.etag,
                    format!("\"blake3:{}:full:original\"", auto.blob_hash_hex)
                );
            }
        }
    }

    #[test]
    fn legacy_flattened_apng_is_evicted_but_never_served_or_revalidated() {
        let machine = proofs_host::Machine::new();
        let root = machine.keys().join("media-cache");
        let apng = animated_png();
        let mut req = media_request_for(&apng, "image/png", MediaVariant::Full, MediaFormat::Webp);
        let hex = &req.blob_hash_hex;
        let prefix = &hex[..2];
        let flattened = encode_webp_vp8l(&RgbaImage {
            width: 1,
            height: 1,
            pixels: vec![0, 0, 0, 255],
        })
        .unwrap();
        let legacy = root
            .join(prefix)
            .join(format!("{hex}.full.webp.w0.h0.q90.webp"));
        fs::create_dir_all(root.join(prefix)).unwrap();
        fs::write(&legacy, &flattened).unwrap();

        let mut config = MediaCacheConfig::in_dir(root.clone());
        config.max_disk_bytes = (apng.len() + flattened.len()) as u64;
        let cache = MediaCache::new(config.clone());
        let peek = cache.peek_etag(&req).unwrap();
        assert_eq!(peek, format!("\"blake3:{hex}:full:webp:w0:h0:q90:v2\""));
        assert_ne!(peek, format!("\"blake3:{hex}:full:webp:w0:h0:q90\""));
        let original = cache.resolve(&req, &mut || Ok(apng.clone())).unwrap();
        assert_eq!(original.format, MediaFormat::Original);
        assert_eq!(original.bytes, apng);
        req.explicit_format = true;
        assert_eq!(
            cache.resolve(&req, &mut || Ok(apng.clone())),
            Err(MediaError::UnsupportedFormat)
        );
        let original_path = root
            .join("original")
            .join(prefix)
            .join(format!("{hex}.full.original.bin"));
        assert!(legacy.exists() && original_path.exists());

        // A current derivative fits alongside the original only if the legacy file is evicted.
        let native = media_request_for(
            &flattened,
            "image/webp",
            MediaVariant::Full,
            MediaFormat::Webp,
        );
        cache
            .resolve(&native, &mut || Ok(flattened.clone()))
            .unwrap();
        let hash = &native.blob_hash_hex;
        let current = root
            .join("v2")
            .join(&hash[..2])
            .join(format!("{hash}.full.webp.w0.h0.q90.v2.webp"));
        assert!(current.exists() && original_path.exists());
        assert!(!legacy.exists());
        assert_eq!(cache.stats().evictions_disk, 1);

        // On restart both namespaces must count. Touching the original makes v2 the victim.
        config.max_disk_bytes = apng.len() as u64;
        let restarted = MediaCache::new(config);
        let thumb = media_request_for(
            &apng,
            "image/png",
            MediaVariant::Thumb,
            MediaFormat::Original,
        );
        let hit = restarted
            .resolve(&thumb, &mut || panic!("original not shared"))
            .unwrap();
        assert_eq!(hit.bytes, apng);
        assert_eq!(hit.etag, original.etag);
        assert!(original_path.exists());
        assert!(!current.exists());
        assert_eq!(restarted.stats().evictions_disk, 1);
    }

    #[test]
    fn every_advertised_derivative_resolves_with_its_explicit_parameters() {
        use core_pack_api::base::fingerprint::Id;
        use core_pack_api::rows::store::BlobHash;
        use pack_artifacts::forms::MediaFormat as SpecFormat;
        use pack_artifacts::media::build_media_ref;

        let machine = proofs_host::Machine::new();
        let cache = MediaCache::in_keys_dir(&machine.keys());
        let image = RgbaImage {
            width: 1281,
            height: 1,
            pixels: vec![255; 1281 * 4],
        };
        let valid_png = make_png(image.width, image.height, &image.pixels);
        let valid_webp = encode_webp_vp8l(&image).unwrap();
        let cases = [
            ("image/png", valid_png.clone()),
            ("image/png", animated_png()),
            ("image/png", interlaced_png()),
            ("image/png", png_header(1280, 9000, 0)),
            ("image/png", grayscale_jpeg()),
            ("image/webp", valid_webp.clone()),
            ("image/webp", animated_png()),
            ("image/webp", interlaced_png()),
            ("image/webp", png_header(1280, 9000, 0)),
            ("image/webp", valid_png.clone()),
            ("image/webp", grayscale_jpeg()),
            ("image/avif", grayscale_jpeg()),
            ("image/png", valid_webp),
            ("image/jpeg", valid_png),
            ("image/avif", b"\0\0\0\x14ftypavif\0\0\0\0mif1".to_vec()),
            ("image/jpeg", grayscale_jpeg()),
        ];
        for (mime, bytes) in cases {
            let mref = build_media_ref(
                pack_artifacts::file_key(Id::default()),
                1,
                BlobHash::of(&bytes),
                "photo".into(),
                mime.into(),
                bytes.len() as u64,
                &bytes,
            );
            assert!(!mref.derivatives.is_empty());
            for spec in &mref.derivatives {
                let format = match spec.format {
                    SpecFormat::Webp => MediaFormat::Webp,
                    SpecFormat::Avif => MediaFormat::Avif,
                    SpecFormat::Original => MediaFormat::Original,
                };
                let variant = MediaVariant::parse(spec.variant.as_str()).unwrap();
                let mut req = media_request_for(&bytes, &mref.mime, variant, format);
                req.explicit_format = true;
                req.max_width = spec.max_width;
                req.max_height = spec.max_height;
                req.quality = spec.effective_quality();
                let resolved = cache
                    .resolve(&req, &mut || Ok(bytes.clone()))
                    .unwrap_or_else(|e| panic!("{mime} {}: {e:?}", spec.query_params()));
                assert_eq!(resolved.format, format);
                assert_eq!(resolved.etag, spec.etag(&mref.blob_hash));
                assert_eq!(
                    cache.peek_etag(&req).as_deref(),
                    Some(resolved.etag.as_str())
                );
                if format == MediaFormat::Original {
                    assert_eq!(
                        resolved.etag,
                        format!("\"blake3:{}:full:original\"", req.blob_hash_hex)
                    );
                } else {
                    assert!(resolved.etag.ends_with(":v2\""));
                }
            }
        }
    }

    #[test]
    fn png_to_webp_vp8l_roundtrips_bit_for_bit_and_downscales_cleanly() {
        let mut rgba = Vec::with_capacity(64 * 48 * 4);
        for y in 0..48u32 {
            for x in 0..64u32 {
                if y < 12 {
                    rgba.extend_from_slice(&[18, 34, 56, 255]);
                } else {
                    rgba.extend_from_slice(&[
                        ((x * 4) & 0xff) as u8,
                        ((y * 5) & 0xff) as u8,
                        ((x ^ y) * 3) as u8,
                        if (x + y) % 3 == 0 { 180 } else { 255 },
                    ]);
                }
            }
        }
        let png = make_png(64, 48, &rgba);
        let decoded = decode_png(&png, DEFAULT_MAX_DECODE_DIM).unwrap().unwrap();
        assert_eq!((decoded.width, decoded.height), (64, 48));
        assert_eq!(decoded.pixels, rgba);

        // Full-res lossless WebP VP8L round-trip
        let full_webp = encode_webp_vp8l(&decoded).unwrap();
        let roundtrip = decode_vp8l(&full_webp);
        assert_eq!(roundtrip, decoded);

        // Downscaled thumbnail preserves aspect ratio (64x48 -> 32x24)
        let scaled = downscale_rgba(&decoded, Some(32), Some(32));
        assert_eq!((scaled.width, scaled.height), (32, 24));
        let thumb_webp = encode_webp_vp8l(&scaled).unwrap();
        let thumb_dec = decode_vp8l(&thumb_webp);
        assert_eq!(thumb_dec, scaled);
        assert!(thumb_webp.len() < full_webp.len());
    }

    #[test]
    fn media_cache_persists_to_disk_and_deduplicates_concurrent_singleflight() {
        let machine = proofs_host::Machine::new();
        let rgba: Vec<u8> = (0..32 * 32)
            .flat_map(|i| [(i & 0xff) as u8, ((i >> 2) & 0xff) as u8, 90, 255])
            .collect();
        let png = make_png(32, 32, &rgba);
        let req = media_request_for(&png, "image/png", MediaVariant::Thumb, MediaFormat::Webp);

        let cache = Arc::new(MediaCache::in_keys_dir(&machine.keys()));
        let fetch_count = Arc::new(AtomicUsize::new(0));

        // 8 concurrent threads request the exact same cold WebP derivative: fetch runs ONCE.
        let mut handles = Vec::new();
        for _ in 0..8 {
            let cache = Arc::clone(&cache);
            let req = req.clone();
            let png = png.clone();
            let fetch_count = Arc::clone(&fetch_count);
            handles.push(thread::spawn(move || {
                cache
                    .resolve(&req, &mut || {
                        fetch_count.fetch_add(1, Ordering::SeqCst);
                        thread::sleep(Duration::from_millis(25));
                        Ok(png.clone())
                    })
                    .unwrap()
            }));
        }
        let first_etag = cache.peek_etag(&req).unwrap();
        let mut results = Vec::new();
        for h in handles {
            results.push(h.join().unwrap());
        }
        assert_eq!(fetch_count.load(Ordering::SeqCst), 1);
        for res in &results {
            assert_eq!(res.content_type, "image/webp");
            assert_eq!(res.etag, first_etag);
            assert_eq!(&res.bytes[..4], b"RIFF");
            assert_eq!(&res.bytes[8..12], b"WEBP");
        }
        let stats = cache.stats();
        assert_eq!(stats.misses, 1);
        assert_eq!(stats.transcodes_webp, 1);
        assert!(stats.singleflight_waits >= 1 || stats.mem_hits >= 1);

        // Fresh MediaCache over the same directory gets an immediate disk cache hit (0 source fetches).
        let restarted = MediaCache::in_keys_dir(&machine.keys());
        let disk_hit = restarted
            .resolve(&req, &mut || panic!("disk hit must not re-fetch source"))
            .unwrap();
        assert!(disk_hit.cache_hit);
        assert_eq!(disk_hit.bytes, results[0].bytes);
        assert_eq!(restarted.stats().disk_hits, 1);
    }

    #[test]
    fn shared_bytes_keep_each_artifacts_mime_and_reject_a_wrong_source() {
        let machine = proofs_host::Machine::new();
        let cache = MediaCache::in_keys_dir(&machine.keys());
        let mut req = media_request_for(
            b"text",
            "text/plain",
            MediaVariant::Full,
            MediaFormat::Original,
        );
        assert_eq!(
            cache.resolve(&req, &mut || Ok(b"wrong".to_vec())),
            Err(MediaError::NotFound)
        );
        let first = cache.resolve(&req, &mut || Ok(b"text".to_vec())).unwrap();
        assert_eq!(first.content_type, "text/plain");
        req.source_mime = "application/octet-stream".into();
        let next = cache
            .resolve(&req, &mut || panic!("already cached"))
            .unwrap();
        assert_eq!(next.content_type, req.source_mime);
        assert_eq!(next.bytes, first.bytes);
        assert!(next.cache_hit);
    }

    #[test]
    fn media_cache_evicts_the_least_recently_used_bytes_at_each_tier() {
        let machine = proofs_host::Machine::new();
        let mut config = MediaCacheConfig::in_dir(machine.keys().join("media-cache"));
        config.max_mem_bytes = 2;
        config.max_disk_bytes = 3;
        let cache = MediaCache::new(config);
        let load = |byte: u8| {
            let req = media_request_for(
                &[byte],
                "application/octet-stream",
                MediaVariant::Full,
                MediaFormat::Original,
            );
            cache
                .resolve(&req, &mut || Ok(vec![byte]))
                .unwrap()
                .cache_hit
        };
        assert!(!load(1));
        assert!(!load(2));
        assert!(load(1));
        assert!(!load(3));
        // RAM kept 1 over 2; a disk hit on 2 makes it newer than 1 on disk.
        assert!(load(1));
        assert!(load(2));
        assert_eq!(cache.stats().disk_hits, 1);
        assert!(!load(4));
        assert_eq!(cache.stats().evictions_disk, 1);
        assert!(!load(1));
    }

    #[test]
    fn avif_passthrough_and_auto_fallback_agree_with_peek_etag() {
        let machine = proofs_host::Machine::new();
        let cache = MediaCache::in_keys_dir(&machine.keys());

        // Minimal AVIF container bytes
        let mut avif = Vec::new();
        avif.extend_from_slice(&20u32.to_be_bytes());
        avif.extend_from_slice(b"ftypavif");
        avif.extend_from_slice(&0u32.to_be_bytes());
        avif.extend_from_slice(b"mif1");
        let req = media_request_for(&avif, "image/avif", MediaVariant::Full, MediaFormat::Avif);
        let peek = cache.peek_etag(&req).unwrap();
        let res = cache.resolve(&req, &mut || Ok(avif.clone())).unwrap();
        assert_eq!(res.content_type, "image/avif");
        assert_eq!(res.etag, peek);
        assert_eq!(res.bytes, avif);

        // Explicit AVIF for PNG with built-in transcoder refuses cleanly (406), never lies.
        let png = make_png(4, 4, &[255; 64]);
        let mut explicit_avif =
            media_request_for(&png, "image/png", MediaVariant::Thumb, MediaFormat::Avif);
        explicit_avif.explicit_format = true;
        assert_eq!(
            cache.resolve(&explicit_avif, &mut || Ok(png.clone())),
            Err(MediaError::UnsupportedFormat)
        );

        // Auto negotiation preferring AVIF gracefully falls back to WebP and peek_etag agrees!
        let auto_avif =
            media_request_for(&png, "image/png", MediaVariant::Thumb, MediaFormat::Avif);
        let auto_peek = cache.peek_etag(&auto_avif).unwrap();
        let auto_res = cache.resolve(&auto_avif, &mut || Ok(png.clone())).unwrap();
        assert_eq!(auto_res.format, MediaFormat::Webp);
        assert_eq!(auto_res.content_type, "image/webp");
        assert_eq!(auto_res.etag, auto_peek);
    }
}
