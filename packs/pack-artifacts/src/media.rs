//! Pure deterministic image header probing and derivative descriptor generation for
//! `pack-artifacts`.
//!
//! Reads only leading container bytes (up to [`MEDIA_PROBE_MAX_BYTES`]) with zero disk, network,
//! thread, clock, or RNG access. Used by `artifacts.read` when `encoding = "media_ref"` so callers
//! receive a compact, content-addressed [`ArtifactMediaRef`] instead of raw pixel byte arrays
//! serialized into JSON.

use core_pack_api::rows::store::{BlobHash, RowKey};
use forms_artifacts::{
    ArtifactMediaRef, MediaDerivativeSpec, MediaFormat, MediaVariant, artifact_media_etag,
    artifact_media_path,
};

/// Upper bound of leading blob bytes read to probe container dimensions and alpha/animation flags.
pub const MEDIA_PROBE_MAX_BYTES: u64 = 65_536;

/// Default source and decode limits shared with the built-in media cache.
pub const BUILTIN_MAX_SOURCE_BYTES: u64 = 32 * 1024 * 1024;
pub const BUILTIN_MAX_DECODE_DIM: u32 = 8_192;
pub const BUILTIN_MAX_DECODE_PIXELS: u64 = 33_554_432;

/// What the built-in codecs can do with the probed container, independent of its label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltInContainer {
    DecodablePng,
    PassthroughPng,
    Webp,
    Avif,
    Other,
}

/// Metadata probed from the leading bytes of a binary artifact.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaProbe {
    pub mime: Option<&'static str>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub has_alpha: Option<bool>,
    pub animated: bool,
    pub interlaced: bool,
}

/// Probe container magic, pixel dimensions, alpha presence, and animation flag from leading bytes.
/// Never allocates and never panics on malformed or truncated inputs.
pub fn probe_image_header(bytes: &[u8]) -> MediaProbe {
    if let Some(probe) = probe_png(bytes) {
        return probe;
    }
    if let Some(probe) = probe_webp(bytes) {
        return probe;
    }
    if let Some(probe) = probe_gif(bytes) {
        return probe;
    }
    if let Some(probe) = probe_jpeg(bytes) {
        return probe;
    }
    if let Some(probe) = probe_avif(bytes) {
        return probe;
    }
    MediaProbe::default()
}

fn base_mime(mime: &str) -> &str {
    mime.split(';').next().unwrap_or(mime).trim()
}

/// Whether `mime` names a raster image format.
pub fn is_raster_image_mime(mime: &str) -> bool {
    let base = base_mime(mime);
    base.eq_ignore_ascii_case("image/png")
        || base.eq_ignore_ascii_case("image/jpeg")
        || base.eq_ignore_ascii_case("image/jpg")
        || base.eq_ignore_ascii_case("image/webp")
        || base.eq_ignore_ascii_case("image/avif")
        || base.eq_ignore_ascii_case("image/gif")
        || base.eq_ignore_ascii_case("image/bmp")
}

fn builtin_mime(mime: &str) -> Option<&'static str> {
    let mime = base_mime(mime);
    ["image/png", "image/webp", "image/avif"]
        .into_iter()
        .find(|candidate| mime.eq_ignore_ascii_case(candidate))
}

/// MIME labels constrain negotiation, but never establish the source container.
pub fn builtin_can_produce_mime(source_mime: &str, target: MediaFormat) -> bool {
    match target {
        MediaFormat::Original => true,
        MediaFormat::Webp => matches!(builtin_mime(source_mime), Some("image/png" | "image/webp")),
        MediaFormat::Avif => builtin_mime(source_mime) == Some("image/avif"),
    }
}

pub fn builtin_can_resize_mime(source_mime: &str, target: MediaFormat) -> bool {
    target == MediaFormat::Webp && builtin_mime(source_mime) == Some("image/png")
}

pub fn builtin_container(
    probe: MediaProbe,
    byte_len: u64,
    max_source_bytes: u64,
    max_decode_dim: u32,
) -> BuiltInContainer {
    if byte_len > max_source_bytes {
        return BuiltInContainer::Other;
    }
    match probe.mime {
        Some("image/png") => {
            let pixels = u64::from(probe.width.unwrap_or(0)) * u64::from(probe.height.unwrap_or(0));
            if probe.animated
                || probe.interlaced
                || probe.width.max(probe.height) > Some(max_decode_dim)
                || pixels > BUILTIN_MAX_DECODE_PIXELS
            {
                BuiltInContainer::PassthroughPng
            } else {
                BuiltInContainer::DecodablePng
            }
        }
        Some("image/webp") => BuiltInContainer::Webp,
        Some("image/avif") => BuiltInContainer::Avif,
        _ => BuiltInContainer::Other,
    }
}

/// Advertise only the intersection of negotiable and physically supported outputs.
pub fn builtin_derivatives_for_probe(
    mime: &str,
    probe: MediaProbe,
    byte_len: u64,
) -> Vec<MediaDerivativeSpec> {
    let container = builtin_container(
        probe,
        byte_len,
        BUILTIN_MAX_SOURCE_BYTES,
        BUILTIN_MAX_DECODE_DIM,
    );
    let mut specs = Vec::new();
    if matches!(
        container,
        BuiltInContainer::DecodablePng | BuiltInContainer::Webp
    ) && builtin_can_produce_mime(mime, MediaFormat::Webp)
    {
        if container == BuiltInContainer::DecodablePng
            && builtin_can_resize_mime(mime, MediaFormat::Webp)
        {
            let max_dim = probe.width.max(probe.height);
            for variant in [MediaVariant::Thumb, MediaVariant::Preview] {
                if max_dim.is_none() || max_dim > variant.default_max_width() {
                    specs.push(MediaDerivativeSpec::for_variant(variant, MediaFormat::Webp));
                }
            }
        }
        specs.push(MediaDerivativeSpec::for_variant(
            MediaVariant::Full,
            MediaFormat::Webp,
        ));
    } else if container == BuiltInContainer::Avif
        && builtin_can_produce_mime(mime, MediaFormat::Avif)
    {
        specs.push(MediaDerivativeSpec::for_variant(
            MediaVariant::Full,
            MediaFormat::Avif,
        ));
    }
    specs.push(MediaDerivativeSpec::original());
    specs
}

/// Defaults for a known, static container when only MIME and dimensions are available.
pub fn default_derivatives(
    mime: &str,
    width: Option<u32>,
    height: Option<u32>,
) -> Vec<MediaDerivativeSpec> {
    let probe = MediaProbe {
        mime: builtin_mime(mime),
        width,
        height,
        ..MediaProbe::default()
    };
    builtin_derivatives_for_probe(mime, probe, 0)
}

/// Construct a lightweight [`ArtifactMediaRef`] for one Gate-visible artifact version.
pub fn build_media_ref(
    artifact: RowKey,
    version: u64,
    blob_hash: BlobHash,
    name: String,
    media_type: String,
    byte_len: u64,
    header_bytes: &[u8],
) -> ArtifactMediaRef {
    let probe = probe_image_header(header_bytes);
    let mime = if media_type.eq_ignore_ascii_case("application/octet-stream") {
        probe.mime.map(str::to_owned).unwrap_or(media_type)
    } else {
        media_type
    };
    let etag = artifact_media_etag(&blob_hash, None);
    let media_path = artifact_media_path(&artifact, version, &blob_hash);
    let derivatives = builtin_derivatives_for_probe(&mime, probe, byte_len);
    ArtifactMediaRef {
        artifact,
        version,
        blob_hash,
        name,
        mime,
        width: probe.width,
        height: probe.height,
        byte_len,
        etag,
        media_path,
        derivatives,
    }
}

fn read_be_u16(bytes: &[u8], at: usize) -> Option<u16> {
    let slice: [u8; 2] = bytes.get(at..at + 2)?.try_into().ok()?;
    Some(u16::from_be_bytes(slice))
}

fn read_be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let slice: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
    Some(u32::from_be_bytes(slice))
}

fn read_le_u16(bytes: &[u8], at: usize) -> Option<u16> {
    let slice: [u8; 2] = bytes.get(at..at + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(slice))
}

fn read_le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let slice: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(slice))
}

fn probe_png(bytes: &[u8]) -> Option<MediaProbe> {
    const SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 29
        || &bytes[..8] != SIG
        || read_be_u32(bytes, 8)? != 13
        || &bytes[12..16] != b"IHDR"
    {
        return None;
    }
    let width = read_be_u32(bytes, 16)?;
    let height = read_be_u32(bytes, 20)?;
    if width == 0 || height == 0 || bytes[26] != 0 || bytes[27] != 0 {
        return None;
    }
    let color_type = bytes[25];
    if !matches!(
        (color_type, bytes[24]),
        (0, 1 | 2 | 4 | 8 | 16) | (2 | 4 | 6, 8 | 16) | (3, 1 | 2 | 4 | 8)
    ) {
        return None;
    }
    Some(MediaProbe {
        mime: Some("image/png"),
        width: Some(width),
        height: Some(height),
        has_alpha: Some(matches!(color_type, 4 | 6)),
        animated: png_is_animated(bytes.get(33..).unwrap_or_default()),
        interlaced: bytes[28] != 0,
    })
}

/// Walk chunk headers after IHDR. A probe can end anywhere, even inside a chunk.
fn png_is_animated(mut chunks: &[u8]) -> bool {
    while chunks.len() >= 8 {
        match &chunks[4..8] {
            b"acTL" | b"fcTL" | b"fdAT" => return true,
            b"IEND" => break,
            _ => {}
        }
        let Some(len) = read_be_u32(chunks, 0) else {
            break;
        };
        let Some(rest) = chunks.get((len as usize).saturating_add(12)..) else {
            break;
        };
        chunks = rest;
    }
    false
}

fn probe_webp(bytes: &[u8]) -> Option<MediaProbe> {
    if bytes.len() < 16 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return None;
    }
    let chunk = bytes.get(12..16)?;
    if chunk == b"VP8L" {
        if bytes.len() < 25 || bytes[20] != 0x2f {
            return Some(MediaProbe {
                mime: Some("image/webp"),
                ..MediaProbe::default()
            });
        }
        let bits = read_le_u32(bytes, 21)?;
        let width = (bits & 0x3fff) + 1;
        let height = ((bits >> 14) & 0x3fff) + 1;
        let has_alpha = ((bits >> 28) & 1) != 0;
        return Some(MediaProbe {
            mime: Some("image/webp"),
            width: Some(width),
            height: Some(height),
            has_alpha: Some(has_alpha),
            animated: false,
            interlaced: false,
        });
    }
    if chunk == b"VP8 " {
        if bytes.len() < 30 || bytes.get(23..26) != Some([0x9d, 0x01, 0x2a].as_slice()) {
            return Some(MediaProbe {
                mime: Some("image/webp"),
                ..MediaProbe::default()
            });
        }
        let raw_w = read_le_u16(bytes, 26)? & 0x3fff;
        let raw_h = read_le_u16(bytes, 28)? & 0x3fff;
        return Some(MediaProbe {
            mime: Some("image/webp"),
            width: (raw_w > 0).then_some(u32::from(raw_w)),
            height: (raw_h > 0).then_some(u32::from(raw_h)),
            has_alpha: Some(false),
            animated: false,
            interlaced: false,
        });
    }
    if chunk == b"VP8X" {
        if bytes.len() < 30 {
            return Some(MediaProbe {
                mime: Some("image/webp"),
                ..MediaProbe::default()
            });
        }
        let flags = bytes[20];
        let has_alpha = (flags & 0x10) != 0;
        let animated = (flags & 0x02) != 0;
        let w =
            (u32::from(bytes[24]) | (u32::from(bytes[25]) << 8) | (u32::from(bytes[26]) << 16)) + 1;
        let h =
            (u32::from(bytes[27]) | (u32::from(bytes[28]) << 8) | (u32::from(bytes[29]) << 16)) + 1;
        return Some(MediaProbe {
            mime: Some("image/webp"),
            width: Some(w),
            height: Some(h),
            has_alpha: Some(has_alpha),
            animated,
            interlaced: false,
        });
    }
    Some(MediaProbe {
        mime: Some("image/webp"),
        ..MediaProbe::default()
    })
}

fn probe_gif(bytes: &[u8]) -> Option<MediaProbe> {
    if bytes.len() < 10 || (&bytes[..6] != b"GIF87a" && &bytes[..6] != b"GIF89a") {
        return None;
    }
    let width = u32::from(read_le_u16(bytes, 6)?);
    let height = u32::from(read_le_u16(bytes, 8)?);
    Some(MediaProbe {
        mime: Some("image/gif"),
        width: (width > 0).then_some(width),
        height: (height > 0).then_some(height),
        has_alpha: Some(true),
        animated: false,
        interlaced: false,
    })
}

fn probe_jpeg(bytes: &[u8]) -> Option<MediaProbe> {
    if bytes.len() < 4 || bytes[0] != 0xff || bytes[1] != 0xd8 {
        return None;
    }
    let mut pos = 2usize;
    while pos + 1 < bytes.len() {
        while pos < bytes.len() && bytes[pos] != 0xff {
            pos += 1;
        }
        while pos < bytes.len() && bytes[pos] == 0xff {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let marker = bytes[pos];
        pos += 1;
        if marker == 0xd9 || marker == 0xda {
            break;
        }
        if matches!(marker, 0x01 | 0xd0..=0xd8) {
            continue;
        }
        let Some(seg_len) = read_be_u16(bytes, pos).map(usize::from) else {
            break;
        };
        if seg_len < 2 || pos + seg_len > bytes.len() {
            break;
        }
        let is_sof = matches!(
            marker,
            0xc0 | 0xc1
                | 0xc2
                | 0xc3
                | 0xc5
                | 0xc6
                | 0xc7
                | 0xc9
                | 0xca
                | 0xcb
                | 0xcd
                | 0xce
                | 0xcf
        );
        if is_sof && seg_len >= 7 {
            let height = u32::from(read_be_u16(bytes, pos + 3)?);
            let width = u32::from(read_be_u16(bytes, pos + 5)?);
            return Some(MediaProbe {
                mime: Some("image/jpeg"),
                width: (width > 0).then_some(width),
                height: (height > 0).then_some(height),
                has_alpha: Some(false),
                animated: false,
                interlaced: false,
            });
        }
        pos += seg_len;
    }
    Some(MediaProbe {
        mime: Some("image/jpeg"),
        width: None,
        height: None,
        has_alpha: Some(false),
        animated: false,
        interlaced: false,
    })
}

fn probe_avif(bytes: &[u8]) -> Option<MediaProbe> {
    if bytes.len() < 16 || bytes.get(4..8) != Some(b"ftyp".as_slice()) {
        return None;
    }
    let ftyp_size = read_be_u32(bytes, 0)? as usize;
    if ftyp_size < 16 || ftyp_size > bytes.len() {
        return None;
    }
    let major = bytes.get(8..12)?;
    let mut is_avif = major == b"avif" || major == b"avis";
    let mut animated = major == b"avis";
    let mut off = 16usize;
    while off + 4 <= ftyp_size {
        let brand = &bytes[off..off + 4];
        if brand == b"avif" {
            is_avif = true;
        } else if brand == b"avis" {
            is_avif = true;
            animated = true;
        }
        off += 4;
    }
    if !is_avif {
        return None;
    }
    let (width, height) = find_ispe_dims(bytes, ftyp_size, bytes.len(), 0).unwrap_or((None, None));
    Some(MediaProbe {
        mime: Some("image/avif"),
        width,
        height,
        has_alpha: None,
        animated,
        interlaced: false,
    })
}

fn find_ispe_dims(
    bytes: &[u8],
    mut pos: usize,
    end: usize,
    depth: u8,
) -> Option<(Option<u32>, Option<u32>)> {
    if depth > 6 {
        return None;
    }
    while pos + 8 <= end {
        let raw_size = read_be_u32(bytes, pos)? as usize;
        let box_type = bytes.get(pos + 4..pos + 8)?;
        let (header_len, box_end) = if raw_size == 0 {
            (8usize, end)
        } else if raw_size == 1 {
            if pos + 16 > end {
                break;
            }
            let hi = read_be_u32(bytes, pos + 8)? as u64;
            let lo = read_be_u32(bytes, pos + 12)? as u64;
            let size64 = (hi << 32) | lo;
            let size = usize::try_from(size64).ok()?;
            if size < 16 {
                break;
            }
            (16usize, pos.saturating_add(size).min(end))
        } else {
            if raw_size < 8 {
                break;
            }
            (8usize, pos.saturating_add(raw_size).min(end))
        };
        let body_start = pos + header_len;
        if box_type == b"ispe" && body_start + 12 <= box_end {
            let width = read_be_u32(bytes, body_start + 4)?;
            let height = read_be_u32(bytes, body_start + 8)?;
            if width > 0 && height > 0 {
                return Some((Some(width), Some(height)));
            }
        } else if box_type == b"meta" && body_start + 4 <= box_end {
            if let Some(found) = find_ispe_dims(bytes, body_start + 4, box_end, depth + 1) {
                return Some(found);
            }
        } else if (box_type == b"iprp" || box_type == b"ipco") && body_start < box_end {
            if let Some(found) = find_ispe_dims(bytes, body_start, box_end, depth + 1) {
                return Some(found);
            }
        }
        if box_end <= pos {
            break;
        }
        pos = box_end;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::rows::memory::TABLE_ENTITY;

    fn png_ref(header: &[u8], len: u64) -> ArtifactMediaRef {
        build_media_ref(
            RowKey::by_id(TABLE_ENTITY, Id::default()),
            1,
            BlobHash::of(header),
            "photo.png".into(),
            "image/png".into(),
            len,
            header,
        )
    }

    const PNG_HEADER: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\
          \0\0\x05\0\0\0\0\x01\x08\x06\0\0\0\0\0\0\0";

    #[test]
    fn apng_probe_walks_chunks_and_preserves_ihdr_on_a_short_prefix() {
        let mut prefix = PNG_HEADER.to_vec();
        prefix.extend_from_slice(b"\0\0\0\x04tEXTacTL\0\0\0\0");
        let truncated = b"\xff\xff\xff\xffIDAT";
        for tag in [b"acTL", b"fcTL", b"fdAT"] {
            let mut bytes = prefix.clone();
            bytes.extend_from_slice(&8u32.to_be_bytes());
            bytes.extend_from_slice(tag);
            bytes.extend_from_slice(&[0; 12]);
            bytes.extend_from_slice(truncated);
            let probe = probe_image_header(&bytes);
            assert_eq!(probe.mime, Some("image/png"));
            assert!(probe.animated);
            assert_eq!(
                png_ref(&bytes, 100_000).derivatives,
                [MediaDerivativeSpec::original()]
            );
        }
        let mut still = prefix.clone();
        still.extend_from_slice(truncated);
        let probe = probe_image_header(&still);
        assert_eq!(probe.width, Some(1280));
        assert!(!probe.animated);
        prefix.extend_from_slice(b"\0\0\0\0IEND\0\0\0\0\0\0\0\x08acTL");
        assert!(!probe_image_header(&prefix).animated);
    }

    #[test]
    fn png_derivatives_exclude_interlace_bad_labels_and_decode_limits() {
        let original = [MediaDerivativeSpec::original()];
        let mut interlaced = PNG_HEADER.to_vec();
        interlaced[28] = 1;
        let mut tall = PNG_HEADER.to_vec();
        tall[20..24].copy_from_slice(&9000u32.to_be_bytes());
        let mut bad_depth = PNG_HEADER.to_vec();
        bad_depth[24] = 1; // RGBA requires 8 or 16 bits per channel.
        for header in [
            bad_depth.as_slice(),
            interlaced.as_slice(),
            tall.as_slice(),
            b"\xff\xd8\xff\xd9",
            b"corrupt",
        ] {
            assert_eq!(png_ref(header, 1000).derivatives, original);
        }
        assert_eq!(
            png_ref(PNG_HEADER, 32 * 1024 * 1024 + 1).derivatives,
            original
        );
        assert_eq!(
            default_derivatives("image/png", Some(8192), Some(4097)),
            original
        );
        let full = MediaDerivativeSpec::for_variant(MediaVariant::Full, MediaFormat::Webp);
        assert_eq!(
            png_ref(PNG_HEADER, 32 * 1024 * 1024).derivatives,
            [
                MediaDerivativeSpec::for_variant(MediaVariant::Thumb, MediaFormat::Webp),
                full.clone(),
                MediaDerivativeSpec::original(),
            ]
        );
        assert_eq!(
            default_derivatives("image/png", Some(320), Some(240)),
            [full, MediaDerivativeSpec::original()]
        );
    }

    #[test]
    fn non_png_derivatives_offer_only_native_passthrough_and_original() {
        for (mime, format) in [
            ("image/webp", MediaFormat::Webp),
            ("image/avif", MediaFormat::Avif),
        ] {
            assert_eq!(
                default_derivatives(mime, Some(1920), Some(1080)),
                [
                    MediaDerivativeSpec::for_variant(MediaVariant::Full, format),
                    MediaDerivativeSpec::original(),
                ]
            );
        }
        for mime in [
            "image/jpeg",
            "image/jpg",
            "image/gif",
            "image/bmp",
            "text/plain",
        ] {
            assert_eq!(
                default_derivatives(mime, None, None),
                [MediaDerivativeSpec::original()]
            );
        }
    }

    #[test]
    fn labels_cannot_advertise_a_refused_container() {
        let mut interlaced = PNG_HEADER.to_vec();
        interlaced[28] = 1;
        let animated = [PNG_HEADER, b"\0\0\0\x08acTL"].concat();
        let mut oversized = PNG_HEADER.to_vec();
        oversized[20..24].copy_from_slice(&9000u32.to_be_bytes());
        let jpeg = b"\xff\xd8\xff\xd9";
        for (mime, bytes) in [
            ("image/webp", interlaced.as_slice()),
            ("image/webp", &animated),
            ("image/webp", &oversized),
            ("image/webp", jpeg),
            ("image/webp", b"<html>"),
            ("image/webp", b"garbage"),
            ("image/avif", jpeg),
            ("image/avif", PNG_HEADER),
            ("image/jpeg", PNG_HEADER),
        ] {
            let media = build_media_ref(
                RowKey::by_id(TABLE_ENTITY, Id::default()),
                1,
                BlobHash::of(bytes),
                "photo".into(),
                mime.into(),
                bytes.len() as u64,
                bytes,
            );
            assert_eq!(
                media.derivatives,
                [MediaDerivativeSpec::original()],
                "{mime}"
            );
        }
    }

    #[test]
    fn swapped_png_and_webp_labels_allow_full_webp_but_not_resize() {
        let webp = b"RIFF\x12\0\0\0WEBPVP8L\x05\0\0\0\x2f\xff\x04\0\0\0";
        for (mime, bytes) in [("image/png", webp.as_slice()), ("image/webp", PNG_HEADER)] {
            let probe = probe_image_header(bytes);
            assert_eq!(
                builtin_derivatives_for_probe(mime, probe, bytes.len() as u64),
                [
                    MediaDerivativeSpec::for_variant(MediaVariant::Full, MediaFormat::Webp),
                    MediaDerivativeSpec::original(),
                ]
            );
            assert_eq!(
                builtin_derivatives_for_probe(mime, probe, BUILTIN_MAX_SOURCE_BYTES + 1),
                [MediaDerivativeSpec::original()]
            );
        }
    }

    #[test]
    fn probes_png_webp_gif_jpeg_and_avif_headers() {
        // Minimal PNG header (1920x1080 RGBA)
        let mut png = Vec::new();
        png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        png.extend_from_slice(&13u32.to_be_bytes());
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&1920u32.to_be_bytes());
        png.extend_from_slice(&1080u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        let p = probe_image_header(&png);
        assert_eq!(p.mime, Some("image/png"));
        assert_eq!((p.width, p.height), (Some(1920), Some(1080)));
        assert_eq!(p.has_alpha, Some(true));

        // Minimal WebP VP8L header (640x480 with alpha)
        let mut webp = Vec::new();
        webp.extend_from_slice(b"RIFF");
        webp.extend_from_slice(&20u32.to_le_bytes());
        webp.extend_from_slice(b"WEBPVP8L");
        webp.extend_from_slice(&8u32.to_le_bytes());
        webp.push(0x2f);
        let hw: u32 = (640 - 1) | ((480 - 1) << 14) | (1 << 28);
        webp.extend_from_slice(&hw.to_le_bytes());
        let w = probe_image_header(&webp);
        assert_eq!(w.mime, Some("image/webp"));
        assert_eq!(
            (w.width, w.height, w.has_alpha),
            (Some(640), Some(480), Some(true))
        );

        // Minimal GIF89a header (320x240)
        let mut gif = Vec::from(&b"GIF89a"[..]);
        gif.extend_from_slice(&320u16.to_le_bytes());
        gif.extend_from_slice(&240u16.to_le_bytes());
        let g = probe_image_header(&gif);
        assert_eq!(g.mime, Some("image/gif"));
        assert_eq!((g.width, g.height), (Some(320), Some(240)));

        // Minimal JPEG SOF0 header (800x600)
        let jpeg = [
            0xff, 0xd8, 0xff, 0xc0, 0x00, 0x0b, 0x08, 0x02, 0x58, 0x03, 0x20, 0x03, 0x01, 0x11,
            0x00,
        ];
        let j = probe_image_header(&jpeg);
        assert_eq!(j.mime, Some("image/jpeg"));
        assert_eq!((j.width, j.height), (Some(800), Some(600)));

        // Minimal AVIF ftyp + meta/iprp/ipco/ispe (1024x768)
        let mut ispe = Vec::new();
        ispe.extend_from_slice(&20u32.to_be_bytes());
        ispe.extend_from_slice(b"ispe");
        ispe.extend_from_slice(&0u32.to_be_bytes());
        ispe.extend_from_slice(&1024u32.to_be_bytes());
        ispe.extend_from_slice(&768u32.to_be_bytes());
        let mut ipco = Vec::new();
        ipco.extend_from_slice(&((8 + ispe.len()) as u32).to_be_bytes());
        ipco.extend_from_slice(b"ipco");
        ipco.extend_from_slice(&ispe);
        let mut iprp = Vec::new();
        iprp.extend_from_slice(&((8 + ipco.len()) as u32).to_be_bytes());
        iprp.extend_from_slice(b"iprp");
        iprp.extend_from_slice(&ipco);
        let mut meta = Vec::new();
        meta.extend_from_slice(&((12 + iprp.len()) as u32).to_be_bytes());
        meta.extend_from_slice(b"meta");
        meta.extend_from_slice(&0u32.to_be_bytes());
        meta.extend_from_slice(&iprp);
        let mut avif = Vec::new();
        avif.extend_from_slice(&20u32.to_be_bytes());
        avif.extend_from_slice(b"ftypavif");
        avif.extend_from_slice(&0u32.to_be_bytes());
        avif.extend_from_slice(b"mif1");
        avif.extend_from_slice(&meta);
        let a = probe_image_header(&avif);
        assert_eq!(a.mime, Some("image/avif"));
        assert_eq!(
            (a.width, a.height, a.animated),
            (Some(1024), Some(768), false)
        );

        // Media ref path + ETag + derivatives
        let id = Id::of(Purpose::new("artifacts.tests"), &[b"photo"]);
        let key = RowKey::by_id(TABLE_ENTITY, id);
        let hash = BlobHash::of(&png);
        let mref = build_media_ref(
            key.clone(),
            2,
            hash,
            "photo.png".into(),
            "image/png".into(),
            2_400_000,
            &png,
        );
        assert_eq!(mref.width, Some(1920));
        assert_eq!(mref.height, Some(1080));
        assert!(mref.media_path.starts_with("/media/v1/artifacts/"));
        assert!(mref.media_path.contains("&version=2"));
        assert_eq!(
            mref.etag,
            format!("\"blake3:{}:full:original\"", hash.to_hex())
        );
        assert_eq!(
            mref.derivatives,
            [
                MediaDerivativeSpec::for_variant(MediaVariant::Thumb, MediaFormat::Webp),
                MediaDerivativeSpec::for_variant(MediaVariant::Preview, MediaFormat::Webp),
                MediaDerivativeSpec::for_variant(MediaVariant::Full, MediaFormat::Webp),
                MediaDerivativeSpec::original(),
            ]
        );
    }
}
