//! The framing on the replica protocol's streams. Every unidirectional stream begins with its lane's byte.
//!
//! - Interactive (one long-lived stream a direction a connection, in order): blocks of `codec (1 byte) | stored
//!   length (u32 BE) | plain length (u32 BE) | stored bytes`; the plain bytes are frames of `length (u32 BE) |
//!   bytes`. A block of at least [`COMPRESS_FROM`] plain bytes is stored compressed with zstd (OF-604) unless a
//!   fast signature or compressibility probe shows it will not shrink. The codec byte's [`MORE`] bit says that the
//!   next block belongs to the same batch: the frames of one send are split into blocks of at most [`BLOCK_BUDGET`]
//!   plain bytes (a larger frame has a block of its own) and handed on together.
//! - Bulk (one stream a frame): `length (u64 BE) | bytes`, stored as they are (artifacts and media are mostly
//!   compressed already). A stream ends with its frame.

use std::io::Read;

/// The byte that begins an interactive stream.
pub(crate) const LANE_INTERACTIVE: u8 = 1;
/// The byte that begins a bulk stream.
pub(crate) const LANE_BULK: u8 = 2;
const CODEC_PLAIN: u8 = 0;
const CODEC_ZSTD: u8 = 1;
/// The bit of the codec byte that says the batch goes on in the next block.
pub(crate) const MORE: u8 = 0x80;
/// The plain bytes one block holds at most, unless one frame alone is larger.
pub(crate) const BLOCK_BUDGET: usize = 8 << 20;
/// The smallest block that is compressed.
pub(crate) const COMPRESS_FROM: usize = 256;
const ZSTD_LEVEL: i32 = 3;
/// Cap zstd decompression window at 8 MiB (2^23): covers level 3 (windowLog 21) through level 19 while blocking
/// 128 MiB window-log memory DoS frames.
const MAX_ZSTD_WINDOW_LOG: u32 = 23;
/// Above this plain size, probe two 2 KiB windows first so incompressible blobs skip full-block zstd CPU cost.
const SAMPLE_FROM: usize = 16 << 10;
const SAMPLE_HALF: usize = 2048;
const SAMPLE_BYTES: usize = SAMPLE_HALF * 2;
/// Maximum scratch capacity retained on an idle connection after a large spike.
pub(crate) const SCRATCH_RETAIN_MAX: usize = 256 << 10;
/// Largest block handled via the single-shot reusable-buffer fast path; larger or high-ratio blocks stream
/// incrementally so a forged header can never trigger an upfront multi-megabyte allocation.
const FAST_DECOMPRESS_LIMIT: usize = 8 << 20;
const MAX_FAST_RATIO: usize = 64;
/// Maximum frames in one block (prevents empty-frame `Vec<u8>` metadata amplification).
pub(crate) const MAX_FRAMES_PER_BLOCK: usize = 65_536;
/// Maximum frames accumulated in one multi-block batch.
pub(crate) const MAX_FRAMES_PER_BATCH: usize = 262_144;
pub(crate) const BLOCK_HEADER: usize = 9;

/// One encoded interactive block ready for zero-copy QUIC chunk transmission.
pub(crate) enum EncodedBlock {
    /// Header is stamped in-place at `0..BLOCK_HEADER`; write as a single zero-copy chunk.
    Plain(Vec<u8>),
    /// 9-byte header + compressed payload; write vectored via `write_all_chunks` without copying payload.
    Compressed([u8; BLOCK_HEADER], Vec<u8>),
}

/// The frames of one send in parts of at most `budget` plain bytes and [`MAX_FRAMES_PER_BLOCK`] frames each
/// (a frame larger than `budget` stands alone in its part).
pub(crate) fn split_batch(frames: &[Vec<u8>], budget: usize) -> Vec<&[Vec<u8>]> {
    if frames.is_empty() {
        return vec![frames];
    }
    let mut parts = Vec::new();
    let (mut start, mut size) = (0, 0usize);
    for (index, frame) in frames.iter().enumerate() {
        let cost = frame.len().saturating_add(4);
        if index > start
            && (size.saturating_add(cost) > budget || index - start >= MAX_FRAMES_PER_BLOCK)
        {
            parts.push(&frames[start..index]);
            (start, size) = (index, 0);
        }
        size = size.saturating_add(cost);
    }
    parts.push(&frames[start..]);
    parts
}

fn make_header(codec: u8, more: bool, stored: usize, plain: usize) -> [u8; BLOCK_HEADER] {
    let mut header = [0u8; BLOCK_HEADER];
    header[0] = if more { codec | MORE } else { codec };
    header[1..5].copy_from_slice(
        &u32::try_from(stored)
            .expect("a block is under 4 GiB")
            .to_be_bytes(),
    );
    header[5..9].copy_from_slice(
        &u32::try_from(plain)
            .expect("a block is under 4 GiB")
            .to_be_bytes(),
    );
    header
}

fn has_compressed_magic(slice: &[u8]) -> bool {
    let check = |s: &[u8]| -> bool {
        s.starts_with(b"\x89PNG\r\n\x1a\n")
            || s.starts_with(b"\xff\xd8\xff")
            || (s.len() >= 12 && &s[..4] == b"RIFF" && &s[8..12] == b"WEBP")
            || s.starts_with(b"\x28\xb5\x2f\xfd")
            || s.starts_with(b"\x1f\x8b")
            || s.starts_with(b"PK\x03\x04")
            || (s.len() >= 8 && &s[4..8] == b"ftyp")
    };
    check(slice) || (slice.len() > 1 && check(&slice[1..]))
}

fn sample_incompressible(
    compressor: &mut zstd::bulk::Compressor<'static>,
    sample_out: &mut [u8],
    frames: &[Vec<u8>],
    plain: &[u8],
) -> bool {
    if frames.len() == 1 && frames[0].len() >= 1024 && has_compressed_magic(&frames[0]) {
        return true;
    }
    if plain.len() < SAMPLE_FROM {
        return false;
    }
    let mut sample = [0u8; SAMPLE_BYTES];
    let q1 = plain.len() / 4;
    let q3 = (plain.len() * 3) / 4 - SAMPLE_HALF;
    sample[..SAMPLE_HALF].copy_from_slice(&plain[q1..q1 + SAMPLE_HALF]);
    sample[SAMPLE_HALF..].copy_from_slice(&plain[q3..q3 + SAMPLE_HALF]);
    match compressor.compress_to_buffer(&sample, sample_out) {
        Ok(written) => written >= (SAMPLE_BYTES * 19) / 20,
        Err(_) => true,
    }
}

/// Reusable interactive-stream block encoder: keeps one `ZSTD_CCtx` and scratch buffers for the lifetime of the
/// connection, stamps plain headers in-place (zero-copy), and skips full zstd on incompressible payloads.
pub(crate) struct BlockEncoder {
    compressor: zstd::bulk::Compressor<'static>,
    plain_scratch: Vec<u8>,
    sample_out: Vec<u8>,
}

impl BlockEncoder {
    pub(crate) fn new() -> BlockEncoder {
        BlockEncoder {
            compressor: zstd::bulk::Compressor::new(ZSTD_LEVEL)
                .expect("zstd compressor initializes"),
            plain_scratch: Vec::new(),
            sample_out: vec![0u8; SAMPLE_BYTES],
        }
    }

    /// Encodes one block of interactive frames and returns `(block, plain_len, stored_len)`.
    pub(crate) fn encode(
        &mut self,
        frames: &[Vec<u8>],
        more: bool,
    ) -> (EncodedBlock, usize, usize) {
        let plain_len: usize = frames.iter().map(|f| f.len() + 4).sum();
        self.plain_scratch.clear();
        self.plain_scratch.reserve(BLOCK_HEADER + plain_len);
        self.plain_scratch.extend_from_slice(&[0u8; BLOCK_HEADER]);
        for frame in frames {
            self.plain_scratch.extend_from_slice(
                &u32::try_from(frame.len())
                    .expect("a frame is under 4 GiB")
                    .to_be_bytes(),
            );
            self.plain_scratch.extend_from_slice(frame);
        }

        if plain_len >= COMPRESS_FROM {
            let plain = &self.plain_scratch[BLOCK_HEADER..];
            if !sample_incompressible(
                &mut self.compressor,
                &mut self.sample_out[..],
                frames,
                plain,
            ) {
                // Only allocate enough for a strictly smaller result (`plain_len - 1`); if zstd needs more,
                // it errors out and we immediately ship the in-place plain buffer with zero extra copies.
                let mut out = Vec::with_capacity(plain_len - 1);
                if let Ok(written) = self.compressor.compress_to_buffer(plain, &mut out)
                    && written > 0
                    && written < plain_len
                {
                    out.truncate(written);
                    let header = make_header(CODEC_ZSTD, more, written, plain_len);
                    self.plain_scratch.clear();
                    if self.plain_scratch.capacity() > SCRATCH_RETAIN_MAX {
                        self.plain_scratch.shrink_to(SCRATCH_RETAIN_MAX);
                    }
                    return (EncodedBlock::Compressed(header, out), plain_len, written);
                }
            }
        }

        let header = make_header(CODEC_PLAIN, more, plain_len, plain_len);
        self.plain_scratch[..BLOCK_HEADER].copy_from_slice(&header);
        let buf = std::mem::take(&mut self.plain_scratch);
        (EncodedBlock::Plain(buf), plain_len, plain_len)
    }
}

/// A block's header: its codec, whether the batch goes on, its stored and plain lengths; `None` when a length is
/// zero, over `largest_block`, inconsistent with the codec, or the codec is unknown.
pub(crate) fn read_header(
    header: &[u8; BLOCK_HEADER],
    largest_block: usize,
) -> Option<(u8, bool, usize, usize)> {
    let (codec, more) = (header[0] & !MORE, header[0] & MORE != 0);
    let stored = u32::from_be_bytes(header[1..5].try_into().ok()?) as usize;
    let plain = u32::from_be_bytes(header[5..9].try_into().ok()?) as usize;
    if plain == 0
        || stored > largest_block
        || plain > largest_block
        || !(codec == CODEC_PLAIN || codec == CODEC_ZSTD)
    {
        return None;
    }
    if codec == CODEC_PLAIN && stored != plain {
        return None;
    }
    if codec == CODEC_ZSTD && (stored == 0 || stored >= plain) {
        return None;
    }
    Some((codec, more, stored, plain))
}

fn parse_frames(bytes: &[u8], largest_frame: usize) -> Option<Vec<Vec<u8>>> {
    let mut frames = Vec::new();
    let mut rest = bytes;
    while !rest.is_empty() {
        if frames.len() >= MAX_FRAMES_PER_BLOCK {
            return None;
        }
        let (len, after) = rest.split_at_checked(4)?;
        let len = u32::from_be_bytes(len.try_into().ok()?) as usize;
        if len > largest_frame {
            return None;
        }
        let (frame, after) = after.split_at_checked(len)?;
        frames.push(frame.to_vec());
        rest = after;
    }
    Some(frames)
}

/// Reusable interactive-stream block decoder: keeps one `ZSTD_DCtx` with a bounded window log and guards against
/// decompression bombs, forged frame sizes, concatenated frames, and empty-frame amplification.
pub(crate) struct BlockDecoder {
    decompressor: zstd::bulk::Decompressor<'static>,
    plain_scratch: Vec<u8>,
}

impl BlockDecoder {
    pub(crate) fn new() -> BlockDecoder {
        let mut decompressor =
            zstd::bulk::Decompressor::new().expect("zstd decompressor initializes");
        let _ = decompressor.window_log_max(MAX_ZSTD_WINDOW_LOG);
        BlockDecoder {
            decompressor,
            plain_scratch: Vec::new(),
        }
    }

    /// Decodes one block's stored bytes; `None` when they do not decode to exactly `plain` bytes of whole frames
    /// within `largest_frame` and [`MAX_FRAMES_PER_BLOCK`].
    pub(crate) fn decode(
        &mut self,
        codec: u8,
        stored: &[u8],
        plain: usize,
        largest_frame: usize,
    ) -> Option<Vec<Vec<u8>>> {
        if plain == 0 {
            return None;
        }
        match codec {
            CODEC_PLAIN => {
                if stored.len() != plain {
                    return None;
                }
                parse_frames(stored, largest_frame)
            }
            CODEC_ZSTD => {
                if stored.is_empty() || stored.len() >= plain {
                    return None;
                }
                let bound = zstd::bulk::Decompressor::upper_bound(stored);
                if let Some(frame_size) = bound
                    && frame_size != plain
                {
                    return None;
                }
                let fast_path = bound == Some(plain)
                    && plain <= FAST_DECOMPRESS_LIMIT
                    && plain <= stored.len().saturating_mul(MAX_FAST_RATIO);
                if fast_path {
                    if self.plain_scratch.len() < plain {
                        self.plain_scratch.resize(plain, 0);
                    }
                    // Passing an exact-length slice guarantees libzstd cannot write past `plain` even on
                    // concatenated frames; `written == plain` confirms exact length match.
                    let written = self
                        .decompressor
                        .decompress_to_buffer(stored, &mut self.plain_scratch[..plain])
                        .ok()?;
                    if written != plain {
                        return None;
                    }
                    let frames = parse_frames(&self.plain_scratch[..plain], largest_frame);
                    if self.plain_scratch.capacity() > SCRATCH_RETAIN_MAX {
                        self.plain_scratch.truncate(SCRATCH_RETAIN_MAX);
                        self.plain_scratch.shrink_to_fit();
                    }
                    frames
                } else {
                    // Streaming bounded decompression: grows lazily from <= 64 KiB and aborts the instant output
                    // would exceed `plain`, defeating both forged headers and high-ratio decompression bombs.
                    let mut dec = zstd::stream::read::Decoder::with_buffer(stored)
                        .ok()?
                        .single_frame();
                    dec.window_log_max(MAX_ZSTD_WINDOW_LOG).ok()?;
                    let mut out = Vec::with_capacity(plain.min(64 << 10));
                    {
                        let mut limited = (&mut dec).take(plain.saturating_add(1) as u64);
                        limited.read_to_end(&mut out).ok()?;
                    }
                    if out.len() != plain || !dec.finish().is_empty() {
                        return None;
                    }
                    parse_frames(&out, largest_frame)
                }
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(frames: &[Vec<u8>], more: bool) -> (Vec<u8>, usize) {
        let mut enc = BlockEncoder::new();
        let (encoded, plain, _) = enc.encode(frames, more);
        let bytes = match encoded {
            EncodedBlock::Plain(buf) => buf,
            EncodedBlock::Compressed(header, stored) => [&header[..], &stored[..]].concat(),
        };
        (bytes, plain)
    }

    #[test]
    fn encoder_and_decoder_are_send() {
        fn assert_send<T: Send>() {}
        assert_send::<BlockEncoder>();
        assert_send::<BlockDecoder>();
    }

    #[test]
    fn the_header_sizes_bound_every_frame_and_the_block_round_trips() {
        let mut state: u64 = 0x9e3779b97f4a7c15;
        let random = (0..64 << 10)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state >> 24) as u8
            })
            .collect();
        let mut dec = BlockDecoder::new();
        for (frames, codec) in [
            (vec![b"room".to_vec()], CODEC_PLAIN),
            (vec![vec![1; 100]], CODEC_PLAIN),
            (vec![random], CODEC_PLAIN),
            (
                vec![b"note".to_vec(), Vec::new(), vec![7; 4000]],
                CODEC_ZSTD,
            ),
        ] {
            let max = frames.iter().map(Vec::len).max().unwrap();
            for more in [false, true] {
                let (bytes, plain) = block(&frames, more);
                let (header, stored) = bytes.split_first_chunk::<BLOCK_HEADER>().unwrap();
                assert_eq!(header[0], codec | if more { MORE } else { 0 });
                assert_eq!(
                    read_header(header, 1 << 20),
                    Some((codec, more, stored.len(), plain))
                );
                assert!(read_header(header, 3).is_none());
                if codec == CODEC_ZSTD {
                    assert!(stored.len() < plain);
                } else {
                    assert_eq!(stored.len(), plain);
                }
                assert_eq!(dec.decode(codec, stored, plain, max).unwrap(), frames);
                assert!(dec.decode(codec, stored, plain, max - 1).is_none());
                assert!(
                    dec.decode(codec, &stored[..stored.len() - 1], plain, max)
                        .is_none()
                );
            }
        }
    }

    #[test]
    fn a_batch_is_split_at_the_budget_at_frame_boundaries_and_a_large_frame_stands_alone() {
        let frames = vec![vec![1u8; 10], vec![2u8; 10], vec![3u8; 100], vec![4u8; 5]];
        let parts = split_batch(&frames, 30);
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            vec![2, 1, 1]
        );
        assert_eq!(parts.concat(), frames, "every frame, in order");
        assert_eq!(split_batch(&[], 30).len(), 1);
    }

    #[test]
    fn empty_excessive_or_inconsistent_sizes_are_rejected() {
        let mut dec = BlockDecoder::new();
        for header in [
            make_header(CODEC_PLAIN, true, 0, 0),
            make_header(CODEC_ZSTD, false, 100, 100),
        ] {
            assert!(read_header(&header, 1 << 20).is_none());
        }
        let too_many = vec![0; (MAX_FRAMES_PER_BLOCK + 1) * 4];
        assert!(
            dec.decode(CODEC_PLAIN, &too_many, too_many.len(), 1 << 20)
                .is_none()
        );
        let (encoded, len) = block(&[vec![7; 1024]], false);
        let concat = encoded[BLOCK_HEADER..].repeat(2);
        let named = zstd::bulk::compress(&vec![0; 2 << 20], 3).unwrap();
        let unnamed = zstd::stream::encode_all(&vec![0; 64 << 10][..], 3).unwrap();
        assert!(zstd::bulk::Decompressor::upper_bound(&unnamed).is_none());
        let mut truncated = vec![0x28, 0xb5, 0x2f, 0xfd, 0xc0, 0x00];
        truncated.extend_from_slice(&(512u64 << 20).to_le_bytes());
        truncated.extend_from_slice(&[0xde, 0xad, 0xbe, 0xef]);
        for (stored, plain, limit) in [
            (&named, 1024, 1 << 20),
            (&unnamed, 1024, 1 << 20),
            (&truncated, 512 << 20, 512 << 20),
            (&concat, len, 1 << 20),
            (&concat, len * 2, 1 << 20),
        ] {
            assert!(dec.decode(CODEC_ZSTD, stored, plain, limit).is_none());
        }
    }
}
