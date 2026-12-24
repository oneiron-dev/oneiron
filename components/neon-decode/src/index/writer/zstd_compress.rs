// SPDX-License-Identifier: Apache-2.0
//! `text_codec` 2 for the writer: one standard zstd frame a page through the system libzstd
//! (`ZSTD_compressCCtx`, the call Section 9 names), only under the feature `index-zstd`. No crate is added.

use super::super::api::IndexError;
use std::ffi::{c_int, c_uint, c_void};
use std::ptr::NonNull;

#[link(name = "zstd")]
extern "C" {
    fn ZSTD_createCCtx() -> *mut c_void;
    fn ZSTD_freeCCtx(cctx: *mut c_void) -> usize;
    fn ZSTD_compressCCtx(cctx: *mut c_void, dst: *mut c_void, dst_capacity: usize, src: *const c_void,
                         src_size: usize, compression_level: c_int) -> usize;
    fn ZSTD_compressBound(src_size: usize) -> usize;
    fn ZSTD_isError(code: usize) -> c_uint;
}

/// One compression context, reused for every page of a part (the C packer does the same).
pub(crate) struct ZstdCompressor {
    context: NonNull<c_void>,
}

impl ZstdCompressor {
    pub(crate) fn new() -> Result<Self, IndexError> {
        // SAFETY: ZSTD_createCCtx takes no argument and returns an owned context or NULL.
        let context = unsafe { ZSTD_createCCtx() };
        NonNull::new(context)
            .map(|context| Self { context })
            .ok_or_else(|| IndexError::Invalid("ZSTD_createCCtx failed".into()))
    }

    /// One zstd frame of `input` at `level` into `out` (cleared first).
    pub(crate) fn compress(&mut self, input: &[u8], level: i32, out: &mut Vec<u8>) -> Result<(), IndexError> {
        // SAFETY: ZSTD_compressBound is a pure function of its argument.
        let bound = unsafe { ZSTD_compressBound(input.len()) };
        out.clear();
        out.resize(bound, 0);
        // SAFETY: `context` is a live context owned by `self` (`&mut self`: no other use at the same time);
        // `out` holds `bound` writable bytes and `input` `input.len()` readable bytes for the whole call.
        let written = unsafe {
            ZSTD_compressCCtx(self.context.as_ptr(), out.as_mut_ptr().cast(), bound, input.as_ptr().cast(),
                              input.len(), level)
        };
        // SAFETY: ZSTD_isError is a pure function of its argument.
        if unsafe { ZSTD_isError(written) } != 0 {
            return Err(IndexError::Invalid(format!("ZSTD_compressCCtx failed with code {written}")));
        }
        out.truncate(written);
        Ok(())
    }
}

impl Drop for ZstdCompressor {
    fn drop(&mut self) {
        // SAFETY: `context` came from ZSTD_createCCtx, is freed once, here, and is not used after.
        unsafe {
            ZSTD_freeCCtx(self.context.as_ptr());
        }
    }
}
