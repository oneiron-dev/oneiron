//! Portable ANE IOSurface tensor layout validation and strided host<->surface copies.
//!
//! The Neural Engine stores port tensors in 4D `(Batches, Channels, Height, Width)` order
//! with explicit byte strides (`BatchStride`, `PlaneStride`, `RowStride`, where rows are
//! typically padded to 64-byte boundaries). Element `(b, c, h, w)` lives at byte offset:
//!
//! `b * batch_stride + c * plane_stride + h * row_stride + w * elem_bytes`.

mod extent;

use std::ops::Range;

use extent::{Overflow, occupied_span};

use crate::error::{Error, ErrorCode};
use crate::types::{DType, Port};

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

        let overflow = |what: &str| {
            Error::new(
                ErrorCode::UnsupportedLayout,
                format!("port {symbol:?} {what} overflows"),
            )
        };
        let elem_bytes = dtype.byte_size();
        let row_bytes = width
            .checked_mul(elem_bytes)
            .ok_or_else(|| overflow("row byte size"))?;
        if row_stride < row_bytes {
            return Err(Error::new(
                ErrorCode::UnsupportedLayout,
                format!("port {symbol:?} RowStride ({row_stride}) < row bytes ({row_bytes})"),
            ));
        }

        let plane_span = occupied_span(height - 1, row_stride, row_bytes).map_err(|error| {
            overflow(match error {
                Overflow::Offset => "height * RowStride",
                Overflow::End => "plane span",
            })
        })?;
        if channels > 1 && plane_stride < plane_span {
            return Err(Error::new(
                ErrorCode::UnsupportedLayout,
                format!("port {symbol:?} PlaneStride ({plane_stride}) < plane span ({plane_span})"),
            ));
        }

        let batch_span =
            occupied_span(channels - 1, plane_stride, plane_span).map_err(|error| {
                overflow(match error {
                    Overflow::Offset => "channels * PlaneStride",
                    Overflow::End => "batch span",
                })
            })?;
        if batch_stride < batch_span {
            return Err(Error::new(
                ErrorCode::UnsupportedLayout,
                format!("port {symbol:?} BatchStride ({batch_stride}) < batch span ({batch_span})"),
            ));
        }

        let total_bytes = batch_stride
            .checked_mul(batches)
            .ok_or_else(|| overflow("BatchStride * Batches"))?;
        if total_bytes == 0 {
            return Err(Error::new(
                ErrorCode::UnsupportedLayout,
                format!("port {symbol:?} has zero allocation size"),
            ));
        }

        let dense_elems = batches
            .checked_mul(channels)
            .and_then(|n| n.checked_mul(height))
            .and_then(|n| n.checked_mul(width))
            .ok_or_else(|| overflow("element count"))?;
        dense_elems
            .checked_mul(elem_bytes)
            .ok_or_else(|| overflow("dense byte size"))?;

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

    /// Each block pairs a contiguous range of host bytes with the corresponding
    /// range on the IOSurface. Padding belongs to the surface and stays untouched.
    fn transfer(
        &self,
        port: Port,
        host_len: usize,
        surface_len: usize,
        mut copy: impl FnMut(Range<usize>, Range<usize>),
    ) -> Result<(), Error> {
        let kind = port.label();
        let size = self.dense_bytes();
        if host_len != size {
            return Err(Error::new(
                port.invalid(),
                format!("dense {kind} byte length {host_len} does not match expected {size}"),
            ));
        }
        if surface_len < self.total_bytes {
            return Err(Error::new(
                ErrorCode::SurfaceAllocation,
                format!(
                    "{kind} surface buffer {surface_len} bytes is smaller than required {} bytes",
                    self.total_bytes
                ),
            ));
        }
        if self.is_dense() {
            copy(0..size, 0..size);
            return Ok(());
        }

        let row = self.row_bytes();
        let mut host = 0;
        for b in 0..self.batches {
            for c in 0..self.channels {
                let plane = b * self.batch_stride + c * self.plane_stride;
                for h in 0..self.height {
                    let surface = plane + h * self.row_stride;
                    copy(host..host + row, surface..surface + row);
                    host += row;
                }
            }
        }
        Ok(())
    }

    /// Copies dense row-major host bytes into a strided surface buffer.
    pub fn write_dense_to_surface(
        &self,
        dense_src: &[u8],
        surface_dst: &mut [u8],
    ) -> Result<(), Error> {
        self.transfer(
            Port::Input,
            dense_src.len(),
            surface_dst.len(),
            |host, device| {
                surface_dst[device].copy_from_slice(&dense_src[host]);
            },
        )
    }

    /// Copies a strided surface buffer into a dense row-major host byte buffer.
    pub fn read_surface_to_dense(
        &self,
        surface_src: &[u8],
        dense_dst: &mut [u8],
    ) -> Result<(), Error> {
        self.transfer(
            Port::Output,
            dense_dst.len(),
            surface_src.len(),
            |host, device| {
                dense_dst[host].copy_from_slice(&surface_src[device]);
            },
        )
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
        let mut values = src_i32.iter();
        self.transfer(
            Port::Input,
            size_of_val(src_i32),
            surface_dst.len(),
            |_, device| {
                for (bytes, &value) in surface_dst[device]
                    .chunks_exact_mut(size_of::<f32>())
                    .zip(&mut values)
                {
                    bytes.copy_from_slice(&(value as f32).to_ne_bytes());
                }
            },
        )
    }
}
