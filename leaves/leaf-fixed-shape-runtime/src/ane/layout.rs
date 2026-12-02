//! Portable ANE IOSurface tensor layout validation and strided host<->surface copies.
//!
//! The Neural Engine stores port tensors in 4D `(Batches, Channels, Height, Width)` order
//! with explicit byte strides (`BatchStride`, `PlaneStride`, `RowStride`, where rows are
//! typically padded to 64-byte boundaries). Element `(b, c, h, w)` lives at byte offset:
//!
//! `b * batch_stride + c * plane_stride + h * row_stride + w * elem_bytes`.

use crate::error::{Error, ErrorCode};
use crate::types::DType;

/// Validated byte layout of one ANE port's IOSurface.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SurfaceLayout {
    pub dtype: DType,
    pub batches: usize,
    pub channels: usize,
    pub height: usize,
    pub width: usize,
    pub batch_stride: usize,
    pub plane_stride: usize,
    pub row_stride: usize,
    pub total_bytes: usize,
}

impl SurfaceLayout {
    /// Validates raw dimensions and strides reported in `NetworkStatusList` (`LiveInputList` /
    /// `LiveOutputList`). Rejects `depth != 1`, `interleave != 1`, zero dimensions, overflow,
    /// overlapping strides, or strides that exceed `total_bytes = batch_stride * batches`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_ane_fields(
        symbol: &str,
        dtype: DType,
        batches: usize,
        channels: usize,
        height: usize,
        width: usize,
        depth: usize,
        interleave: usize,
        batch_stride: usize,
        plane_stride: usize,
        row_stride: usize,
    ) -> Result<Self, Error> {
        if depth != 1 {
            return Err(Error::new(
                ErrorCode::UnsupportedLayout,
                format!("port {symbol:?} has Depth={depth} (only Depth=1 is supported)"),
            ));
        }
        if interleave != 1 {
            return Err(Error::new(
                ErrorCode::UnsupportedLayout,
                format!(
                    "port {symbol:?} has Interleave={interleave} (only Interleave=1 is supported)"
                ),
            ));
        }
        if batches == 0 || channels == 0 || height == 0 || width == 0 {
            return Err(Error::new(
                ErrorCode::UnsupportedLayout,
                format!(
                    "port {symbol:?} has zero dimension ({batches}, {channels}, {height}, {width})"
                ),
            ));
        }

        let elem_bytes = dtype.byte_size();
        let row_bytes = width.checked_mul(elem_bytes).ok_or_else(|| {
            Error::new(
                ErrorCode::UnsupportedLayout,
                format!("port {symbol:?} row byte size overflows"),
            )
        })?;
        if row_stride < row_bytes {
            return Err(Error::new(
                ErrorCode::UnsupportedLayout,
                format!("port {symbol:?} RowStride ({row_stride}) < row bytes ({row_bytes})"),
            ));
        }

        let last_row_offset = (height - 1).checked_mul(row_stride).ok_or_else(|| {
            Error::new(
                ErrorCode::UnsupportedLayout,
                format!("port {symbol:?} height * RowStride overflows"),
            )
        })?;
        let plane_span = last_row_offset.checked_add(row_bytes).ok_or_else(|| {
            Error::new(
                ErrorCode::UnsupportedLayout,
                format!("port {symbol:?} plane span overflows"),
            )
        })?;
        if channels > 1 && plane_stride < plane_span {
            return Err(Error::new(
                ErrorCode::UnsupportedLayout,
                format!(
                    "port {symbol:?} PlaneStride ({plane_stride}) < plane span ({plane_span})"
                ),
            ));
        }

        let last_plane_offset = (channels - 1).checked_mul(plane_stride).ok_or_else(|| {
            Error::new(
                ErrorCode::UnsupportedLayout,
                format!("port {symbol:?} channels * PlaneStride overflows"),
            )
        })?;
        let batch_span = last_plane_offset.checked_add(plane_span).ok_or_else(|| {
            Error::new(
                ErrorCode::UnsupportedLayout,
                format!("port {symbol:?} batch span overflows"),
            )
        })?;
        if batch_stride < batch_span {
            return Err(Error::new(
                ErrorCode::UnsupportedLayout,
                format!(
                    "port {symbol:?} BatchStride ({batch_stride}) < batch span ({batch_span})"
                ),
            ));
        }

        let total_bytes = batch_stride.checked_mul(batches).ok_or_else(|| {
            Error::new(
                ErrorCode::UnsupportedLayout,
                format!("port {symbol:?} BatchStride * Batches overflows"),
            )
        })?;
        if total_bytes == 0 {
            return Err(Error::new(
                ErrorCode::UnsupportedLayout,
                format!("port {symbol:?} has zero allocation size"),
            ));
        }

        // Verify element count and dense byte size do not overflow.
        let dense_elems = batches
            .checked_mul(channels)
            .and_then(|n| n.checked_mul(height))
            .and_then(|n| n.checked_mul(width))
            .ok_or_else(|| {
                Error::new(
                    ErrorCode::UnsupportedLayout,
                    format!("port {symbol:?} element count overflows"),
                )
            })?;
        dense_elems.checked_mul(elem_bytes).ok_or_else(|| {
            Error::new(
                ErrorCode::UnsupportedLayout,
                format!("port {symbol:?} dense byte size overflows"),
            )
        })?;

        Ok(Self {
            dtype,
            batches,
            channels,
            height,
            width,
            batch_stride,
            plane_stride,
            row_stride,
            total_bytes,
        })
    }

    /// Number of logical elements (`batches * channels * height * width`).
    pub const fn element_count(&self) -> usize {
        self.batches * self.channels * self.height * self.width
    }

    /// Bytes in one unpadded row (`width * dtype.byte_size()`).
    pub const fn row_bytes(&self) -> usize {
        self.width * self.dtype.byte_size()
    }

    /// Total dense unpadded byte length (`element_count() * dtype.byte_size()`).
    pub const fn dense_bytes(&self) -> usize {
        self.element_count() * self.dtype.byte_size()
    }

    /// Whether the surface memory is strictly contiguous (row-major with no padding gaps between
    /// accessed rows, planes, or batches).
    pub const fn is_dense(&self) -> bool {
        let row = self.row_bytes();
        let plane = row * self.height;
        let batch = plane * self.channels;
        (self.height == 1 || self.row_stride == row)
            && (self.channels == 1 || self.plane_stride == plane)
            && (self.batches == 1 || self.batch_stride == batch)
    }

    /// Checks whether this 4D ANE layout is axis-order compatible with a logical MIL tensor shape
    /// (same total element count and identical sequence of non-unit dimensions).
    pub fn matches_logical_shape(&self, logical_shape: &[usize]) -> bool {
        let mut prod: usize = 1;
        for &d in logical_shape {
            if d == 0 {
                return false;
            }
            let Some(next) = prod.checked_mul(d) else {
                return false;
            };
            prod = next;
        }
        if prod != self.element_count() {
            return false;
        }
        let ane_dims = [self.batches, self.channels, self.height, self.width];
        let ane_non_unit = ane_dims.into_iter().filter(|&d| d != 1);
        let logical_non_unit = logical_shape.iter().copied().filter(|&d| d != 1);
        ane_non_unit.eq(logical_non_unit)
    }

    /// Copies dense row-major host bytes into a strided surface buffer.
    pub fn write_dense_to_surface(
        &self,
        dense_src: &[u8],
        surface_dst: &mut [u8],
    ) -> Result<(), Error> {
        let expected_dense = self.dense_bytes();
        if dense_src.len() != expected_dense {
            return Err(Error::new(
                ErrorCode::InvalidInput,
                format!(
                    "dense input byte length {} does not match expected {expected_dense}",
                    dense_src.len()
                ),
            ));
        }
        if surface_dst.len() < self.total_bytes {
            return Err(Error::new(
                ErrorCode::SurfaceAllocation,
                format!(
                    "input surface buffer {} bytes is smaller than required {} bytes",
                    surface_dst.len(),
                    self.total_bytes
                ),
            ));
        }
        if self.is_dense() {
            surface_dst[..expected_dense].copy_from_slice(dense_src);
            return Ok(());
        }

        let row = self.row_bytes();
        let mut src_off = 0usize;
        for b in 0..self.batches {
            let b_off = b * self.batch_stride;
            for c in 0..self.channels {
                let c_off = b_off + c * self.plane_stride;
                for h in 0..self.height {
                    let dst_off = c_off + h * self.row_stride;
                    surface_dst[dst_off..dst_off + row]
                        .copy_from_slice(&dense_src[src_off..src_off + row]);
                    src_off += row;
                }
            }
        }
        Ok(())
    }

    /// Copies a strided surface buffer into a dense row-major host byte buffer.
    pub fn read_surface_to_dense(
        &self,
        surface_src: &[u8],
        dense_dst: &mut [u8],
    ) -> Result<(), Error> {
        let expected_dense = self.dense_bytes();
        if dense_dst.len() != expected_dense {
            return Err(Error::new(
                ErrorCode::InvalidOutput,
                format!(
                    "dense output byte length {} does not match expected {expected_dense}",
                    dense_dst.len()
                ),
            ));
        }
        if surface_src.len() < self.total_bytes {
            return Err(Error::new(
                ErrorCode::SurfaceAllocation,
                format!(
                    "output surface buffer {} bytes is smaller than required {} bytes",
                    surface_src.len(),
                    self.total_bytes
                ),
            ));
        }
        if self.is_dense() {
            dense_dst.copy_from_slice(&surface_src[..expected_dense]);
            return Ok(());
        }

        let row = self.row_bytes();
        let mut dst_off = 0usize;
        for b in 0..self.batches {
            let b_off = b * self.batch_stride;
            for c in 0..self.channels {
                let c_off = b_off + c * self.plane_stride;
                for h in 0..self.height {
                    let src_off = c_off + h * self.row_stride;
                    dense_dst[dst_off..dst_off + row]
                        .copy_from_slice(&surface_src[src_off..src_off + row]);
                    dst_off += row;
                }
            }
        }
        Ok(())
    }

    /// Widens dense `i32` host elements to `f32` and writes them into a strided `Float32`
    /// surface buffer (used for MIL `int32` inputs promoted to `fp32` for the ANE compiler).
    pub fn write_i32_as_f32_to_surface(
        &self,
        src_i32: &[i32],
        surface_dst: &mut [u8],
    ) -> Result<(), Error> {
        if self.dtype != DType::F32 {
            return Err(Error::new(
                ErrorCode::UnsupportedLayout,
                format!(
                    "promoted int32 input requires Float32 surface, got {}",
                    self.dtype
                ),
            ));
        }
        let expected_elems = self.element_count();
        if src_i32.len() != expected_elems {
            return Err(Error::new(
                ErrorCode::InvalidInput,
                format!(
                    "promoted int32 input length {} does not match expected {expected_elems}",
                    src_i32.len()
                ),
            ));
        }
        if surface_dst.len() < self.total_bytes {
            return Err(Error::new(
                ErrorCode::SurfaceAllocation,
                format!(
                    "input surface buffer {} bytes is smaller than required {} bytes",
                    surface_dst.len(),
                    self.total_bytes
                ),
            ));
        }

        let mut src_idx = 0usize;
        for b in 0..self.batches {
            let b_off = b * self.batch_stride;
            for c in 0..self.channels {
                let c_off = b_off + c * self.plane_stride;
                for h in 0..self.height {
                    let row_off = c_off + h * self.row_stride;
                    for w in 0..self.width {
                        let value = src_i32[src_idx] as f32;
                        let dst_off = row_off + w * 4;
                        surface_dst[dst_off..dst_off + 4].copy_from_slice(&value.to_ne_bytes());
                        src_idx += 1;
                    }
                }
            }
        }
        Ok(())
    }
}
