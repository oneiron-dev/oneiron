// PORTED FROM crates/oneiron/src/blob_artifact/esign/signature_image.rs @ fc850abbb26
//! An uploaded signature's image becomes evidence only as a canonical PNG: decoded whole under a bound, refused when
//! it shows nothing, and written again, so no byte of the upload but its pixels reaches the record. Binding it to
//! its recipient is a row, and the spine's.
use crate::request_forms::{Checked, Refused};
use std::io::Cursor;

/// The largest upload read: a ceiling in code on bytes a caller chose (NEW in the port; the old bound was a row
/// of host limits that asked and served). It keeps the process alive and is no policy.
pub const SIGNATURE_IMAGE_BYTES_AT_MOST: usize = 16 * 1024 * 1024;
/// The most the decoder may hold while it decodes: the one ceiling on the image's size (NEW in the port; the old
/// code measured the raster against a host's lease). No side has a bound of its own.
pub const SIGNATURE_DECODE_BYTES_AT_MOST: u64 = 256 * 1024 * 1024;

/// The canonical PNG of an uploaded PNG or JPEG signature, in the old order: not empty, a known format, PNG or JPEG
/// only, decoded under the bound, at least one visible pixel, written again as PNG.
pub fn canonical_signature_png(bytes: &[u8]) -> Checked<Vec<u8>> {
    if bytes.is_empty() || bytes.len() > SIGNATURE_IMAGE_BYTES_AT_MOST {
        return Err(Refused("signature image size"));
    }
    let format = image::guess_format(bytes).map_err(|_| Refused("signature image format"))?;
    if !matches!(format, image::ImageFormat::Png | image::ImageFormat::Jpeg) {
        return Err(Refused("signature image format"));
    }
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(SIGNATURE_DECODE_BYTES_AT_MOST);
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let decoded = reader
        .decode()
        .map_err(|_| Refused("signature image decode"))?;
    if !decoded.to_rgba8().pixels().any(|p| p.0[3] != 0) {
        return Err(Refused("signature image has no visible pixels"));
    }
    let mut canonical = Cursor::new(Vec::new());
    decoded
        .write_to(&mut canonical, image::ImageFormat::Png)
        .map_err(|_| Refused("signature image encode"))?;
    Ok(canonical.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32, alpha: u8) -> Vec<u8> {
        let pixels = image::RgbaImage::from_pixel(width, height, image::Rgba([0, 0, 0, alpha]));
        let mut out = Cursor::new(Vec::new());
        pixels.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn an_upload_becomes_a_canonical_png_only_when_it_shows_something() {
        let mut upload = png(4, 2, 255);
        upload.extend_from_slice(b"trailing bytes after the image");
        let canonical = canonical_signature_png(&upload).unwrap();
        assert!(
            !canonical.windows(8).any(|w| w == b"trailing"),
            "only the pixels are written again"
        );
        assert_eq!(image::load_from_memory(&canonical).unwrap().width(), 4);
        assert_eq!(
            canonical_signature_png(&png(4, 2, 0)),
            Err(Refused("signature image has no visible pixels"))
        );
        assert_eq!(
            canonical_signature_png(&[]),
            Err(Refused("signature image size"))
        );
        assert_eq!(
            canonical_signature_png(b"GIF89a....."),
            Err(Refused("signature image format"))
        );
        // No bound on a side of its own (the old code had none): a long, thin image is taken while the decoder's
        // memory, the one ceiling that keeps the process alive, is not passed.
        let wide = canonical_signature_png(&png(9_000, 2, 255)).unwrap();
        assert_eq!(image::load_from_memory(&wide).unwrap().width(), 9_000);
    }
}
