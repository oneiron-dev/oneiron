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

/// Metadata probed from the leading bytes of a binary artifact.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MediaProbe {
    pub mime: Option<&'static str>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub has_alpha: Option<bool>,
    pub animated: bool,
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

/// Whether `mime` names a raster image format eligible for WebP/AVIF derivative variants.
pub fn is_raster_image_mime(mime: &str) -> bool {
    let base = mime.split(';').next().unwrap_or(mime).trim();
    base.eq_ignore_ascii_case("image/png")
        || base.eq_ignore_ascii_case("image/jpeg")
        || base.eq_ignore_ascii_case("image/jpg")
        || base.eq_ignore_ascii_case("image/webp")
        || base.eq_ignore_ascii_case("image/avif")
        || base.eq_ignore_ascii_case("image/gif")
        || base.eq_ignore_ascii_case("image/bmp")
}

/// Standard derivative specs advertised in [`ArtifactMediaRef`] for a given MIME and dimensions.
pub fn default_derivatives(
    mime: &str,
    width: Option<u32>,
    height: Option<u32>,
) -> Vec<MediaDerivativeSpec> {
    if !is_raster_image_mime(mime) {
        return vec![MediaDerivativeSpec::original()];
    }
    let max_dim = match (width, height) {
        (Some(w), Some(h)) => Some(w.max(h)),
        (Some(w), None) => Some(w),
        (None, Some(h)) => Some(h),
        (None, None) => None,
    };
    let mut specs = Vec::with_capacity(7);
    if max_dim.is_none_or(|d| d > MediaVariant::Thumb.default_max_width().unwrap_or(320)) {
        specs.push(MediaDerivativeSpec::for_variant(
            MediaVariant::Thumb,
            MediaFormat::Webp,
        ));
        specs.push(MediaDerivativeSpec::for_variant(
            MediaVariant::Thumb,
            MediaFormat::Avif,
        ));
    }
    if max_dim.is_none_or(|d| d > MediaVariant::Preview.default_max_width().unwrap_or(1280)) {
        specs.push(MediaDerivativeSpec::for_variant(
            MediaVariant::Preview,
            MediaFormat::Webp,
        ));
        specs.push(MediaDerivativeSpec::for_variant(
            MediaVariant::Preview,
            MediaFormat::Avif,
        ));
    }
    specs.push(MediaDerivativeSpec::for_variant(
        MediaVariant::Full,
        MediaFormat::Webp,
    ));
    specs.push(MediaDerivativeSpec::for_variant(
        MediaVariant::Full,
        MediaFormat::Avif,
    ));
    specs.push(MediaDerivativeSpec::original());
    specs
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
    let derivatives = default_derivatives(&mime, probe.width, probe.height);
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
    if bytes.len() < 26 || &bytes[..8] != SIG || bytes.get(12..16) != Some(b"IHDR".as_slice()) {
        return None;
    }
    let width = read_be_u32(bytes, 16)?;
    let height = read_be_u32(bytes, 20)?;
    if width == 0 || height == 0 {
        return None;
    }
    let color_type = *bytes.get(25)?;
    let has_alpha = Some(matches!(color_type, 4 | 6));
    Some(MediaProbe {
        mime: Some("image/png"),
        width: Some(width),
        height: Some(height),
        has_alpha,
        animated: false,
    })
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
        assert!(
            mref.derivatives
                .iter()
                .any(|d| d.variant == MediaVariant::Thumb && d.format == MediaFormat::Webp)
        );
        assert!(
            mref.derivatives
                .iter()
                .any(|d| d.variant == MediaVariant::Preview && d.format == MediaFormat::Avif)
        );
    }
}
