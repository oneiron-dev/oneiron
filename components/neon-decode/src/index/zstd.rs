// SPDX-License-Identifier: Apache-2.0
//! `ONIX_CODEC_ZSTD` (2, Section 9 of the packed-text page) through `ZSTD_decompress` of the system libzstd
//! (`-lzstd`): a page is what that call takes, one zstd frame or several concatenated, with skippable frames
//! skipped, as the C reference reader's `ZSTD_decompressDCtx` takes it; the page's XXH64 then binds the bytes.
//! Compiled only with the feature `index-zstd`; no crate is added.

use std::os::raw::{c_uint, c_void};

#[link(name = "zstd")]
extern "C" {
    fn ZSTD_decompress(dst: *mut c_void, dst_capacity: usize, src: *const c_void, compressed_size: usize) -> usize;
    fn ZSTD_isError(code: usize) -> c_uint;
}

/// Decodes `src` (one zstd frame, or several concatenated, skippable frames skipped: what `ZSTD_decompress`
/// takes) into all of `out`. Input that does not decode, or decodes to any other length than `out.len()`, is
/// refused.
pub fn decompress_frame_exact(src: &[u8], out: &mut [u8]) -> Result<(), &'static str> {
    if src.is_empty() {
        return Err("empty zstd frame");
    }
    // SAFETY: both buffers are live for the call with the lengths passed; libzstd writes at most
    // `out.len()` bytes into `out` and reads at most `src.len()` bytes of `src`.
    let written = unsafe { ZSTD_decompress(out.as_mut_ptr().cast(), out.len(), src.as_ptr().cast(), src.len()) };
    // SAFETY: ZSTD_isError only inspects the integer.
    if unsafe { ZSTD_isError(written) } != 0 {
        return Err("zstd frame does not decode into its page");
    }
    if written != out.len() {
        return Err("zstd frame decodes to fewer bytes than its page");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::raw::c_int;

    extern "C" {
        fn ZSTD_compress(dst: *mut c_void, cap: usize, src: *const c_void, len: usize, level: c_int) -> usize;
    }

    fn compress(src: &[u8]) -> Vec<u8> {
        let mut out = vec![0u8; src.len() + 1024];
        // SAFETY: buffers live for the call with the lengths passed.
        let n = unsafe { ZSTD_compress(out.as_mut_ptr().cast(), out.len(), src.as_ptr().cast(), src.len(), 1) };
        // SAFETY: ZSTD_isError only inspects the integer.
        assert_eq!(unsafe { ZSTD_isError(n) }, 0);
        out.truncate(n);
        out
    }

    #[test]
    fn decodes_exactly_one_page_and_refuses_the_rest() {
        let page: Vec<u8> = (0..16384u32).map(|i| b"zstd page text, "[(i % 16) as usize]).collect();
        let frame = compress(&page);
        let mut out = vec![0u8; 16384];
        decompress_frame_exact(&frame, &mut out).unwrap();
        assert_eq!(out, page);
        let mut short = vec![0u8; 16383];
        assert!(decompress_frame_exact(&frame, &mut short).is_err());
        let mut long = vec![0u8; 16385];
        assert_eq!(decompress_frame_exact(&frame, &mut long), Err("zstd frame decodes to fewer bytes than its page"));
        assert!(decompress_frame_exact(&frame[..frame.len() - 1], &mut out).is_err());
        assert!(decompress_frame_exact(&[], &mut out).is_err());
        let mut garbage = frame.clone();
        garbage[0] ^= 0xFF;
        assert!(decompress_frame_exact(&garbage, &mut out).is_err());
    }

    /// What `ZSTD_decompress` takes besides one frame: two concatenated frames of 8192 bytes each, and a
    /// skippable frame (magic 0x184D2A50, 4 bytes of content) before a frame.
    #[test]
    fn concatenated_and_skippable_frames_decode_as_zstd_decompress_takes_them() {
        let page: Vec<u8> = (0..16384u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut out = vec![0u8; 16384];
        let mut two = compress(&page[..8192]);
        two.extend(compress(&page[8192..]));
        decompress_frame_exact(&two, &mut out).unwrap();
        assert_eq!(out, page);
        let mut skipped = vec![0x50, 0x2A, 0x4D, 0x18, 4, 0, 0, 0, b'J', b'U', b'N', b'K'];
        skipped.extend(compress(&page));
        out.fill(0);
        decompress_frame_exact(&skipped, &mut out).unwrap();
        assert_eq!(out, page);
    }
}
