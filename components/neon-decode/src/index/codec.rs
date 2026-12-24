// SPDX-License-Identifier: Apache-2.0
//! The text codecs of Section 9 this build reads, and the opening of one stored page.

use super::format::{CODEC_LZ4, CODEC_PLAIN, PACKED_PAGE_RAW, PAGE_SIZE};

/// The `text_codec` values whose packed segments this build reads, ascending: the worker's
/// `capabilities.index.packed_text_codecs` (wire v3.4). 0 and 1 always; 2 with the feature `index-zstd`.
pub fn supported_codecs() -> &'static [u32] {
    #[cfg(all(feature = "index-zstd", target_os = "linux"))]
    {
        &[CODEC_PLAIN, CODEC_LZ4, super::format::CODEC_ZSTD]
    }
    #[cfg(not(all(feature = "index-zstd", target_os = "linux")))]
    {
        &[CODEC_PLAIN, CODEC_LZ4]
    }
}

pub fn is_supported(codec: u32) -> bool {
    supported_codecs().contains(&codec)
}

/// Opens the stored bytes of one live page into `out`: verbatim for `ONIX_PPAGE_RAW` or codec 0 (then the
/// stored length is 16384), else through the codec, which must give exactly 16384 bytes.
pub(crate) fn unpack_page(codec: u32, page_flags: u32, stored: &[u8], out: &mut [u8; PAGE_SIZE])
    -> Result<(), &'static str> {
    if page_flags & PACKED_PAGE_RAW != 0 || codec == CODEC_PLAIN {
        if stored.len() != PAGE_SIZE {
            return Err("a raw or plain page is not 16384 bytes");
        }
        out.copy_from_slice(stored);
        return Ok(());
    }
    match codec {
        CODEC_LZ4 => super::lz4::decompress_block_exact(stored, out),
        #[cfg(all(feature = "index-zstd", target_os = "linux"))]
        super::format::CODEC_ZSTD => super::zstd::decompress_frame_exact(stored, out),
        _ => Err("text codec not read by this build"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codecs_of_this_build() {
        #[cfg(all(feature = "index-zstd", target_os = "linux"))]
        assert_eq!(supported_codecs(), &[0, 1, 2]);
        #[cfg(not(all(feature = "index-zstd", target_os = "linux")))]
        assert_eq!(supported_codecs(), &[0, 1]);
        assert!(!is_supported(3));
    }

    #[test]
    fn raw_and_plain_pages_are_copied() {
        let stored = vec![0x41u8; PAGE_SIZE];
        let mut out = Box::new([0u8; PAGE_SIZE]);
        unpack_page(CODEC_LZ4, PACKED_PAGE_RAW, &stored, &mut out).unwrap();
        assert_eq!(&out[..], &stored[..]);
        unpack_page(CODEC_PLAIN, 0, &stored, &mut out).unwrap();
        assert!(unpack_page(CODEC_PLAIN, 0, &stored[1..], &mut out).is_err());
        assert!(unpack_page(9, 0, &stored[..10], &mut out).is_err());
    }
}
