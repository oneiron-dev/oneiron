//! `layer_norm_forward`: LayerNorm of each row.
//!
//! `normed = (x - mean) * spread` with `spread = 1 / sqrt(variance + 1e-5)` (the variance over the row's `width`
//! values, divided by `width`), and `out = normed * gain + bias`. `normed` and `spread` are stored for the way
//! back. The launch: one thread a row, which stores the row's `width` values of `out` and of `normed` and its one
//! `spread`. Parameters as PTX declares them (a slice is a start and a length): input, gain, bias, out, normed,
//! spread, width.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/layer_norm_forward.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::layer_norm_forward` of the recipe `train-language-model-by-a-rust-step`.

use cuda_device::float::sqrt_rn_f32;
use cuda_device::{cuda_module, device, kernel, thread, DisjointSlice};

/// This thread's number in the launch: blocks along x.
#[device]
fn this_thread() -> usize {
    thread::blockIdx_x() as usize * thread::blockDim_x() as usize + thread::threadIdx_x() as usize
}

/// The value at `index`, or zero beyond the slice.
#[device]
fn at(values: &[f32], index: usize) -> f32 {
    match values.get(index) {
        Some(value) => *value,
        None => 0.0,
    }
}

/// What LayerNorm adds to a row's variance before the root.
const NORM_EPSILON: f32 = 1e-5;

#[cuda_module]
mod kernels {
    use super::*;

    #[kernel]
    pub fn layer_norm_forward(
        input: &[f32],
        gain: &[f32],
        bias: &[f32],
        mut out: DisjointSlice<f32>,
        mut normed: DisjointSlice<f32>,
        mut spread: DisjointSlice<f32>,
        width: u32,
    ) {
        let row = this_thread();
        let width = width as usize;
        let first = row * width;
        if width == 0
            || row >= spread.len()
            || first + width > out.len()
            || first + width > normed.len()
        {
            return;
        }
        let mut sum = 0.0f32;
        let mut column = 0;
        while column < width {
            sum += at(input, first + column);
            column += 1;
        }
        let mean = sum / width as f32;
        let mut squares = 0.0f32;
        column = 0;
        while column < width {
            let apart = at(input, first + column) - mean;
            squares += apart * apart;
            column += 1;
        }
        let by = 1.0 / sqrt_rn_f32(squares / width as f32 + NORM_EPSILON);
        // SAFETY: `row` is below the length, and thread `row` alone stores element `row`.
        unsafe {
            *spread.get_unchecked_mut(row) = by;
        }
        column = 0;
        while column < width {
            let centred = (at(input, first + column) - mean) * by;
            // SAFETY: the row's last element is below both lengths (held above), and the elements of row `row`
            // are stored by thread `row` alone.
            unsafe {
                *normed.get_unchecked_mut(first + column) = centred;
                *out.get_unchecked_mut(first + column) =
                    centred * at(gain, column) + at(bias, column);
            }
            column += 1;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
