//! `gelu_forward`: GELU, `out = x * P(X <= x)` for a standard normal `X`.
//!
//! The box's toolchain holds no device maths library, so the share below `x` is taken from the error function by
//! Abramowitz and Stegun's formula 7.1.26 (within 1.5e-7 of it) and one `ex2.approx`:
//! `P(X <= x) = 1 - tail / 2` for `x >= 0` and `tail / 2` below, with
//! `tail = (a1 t + a2 t^2 + a3 t^3 + a4 t^4 + a5 t^5) exp(-x^2 / 2)` and `t = 1 / (1 + p |x| / sqrt(2))`.
//! The launch: one thread an element. Parameters as PTX declares them (a slice is a start and a length): input,
//! out.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/gelu_forward.rust.sm_89.ptx`. Its plain CPU reference is `reference::gelu_forward` of the
//! recipe `train-language-model-by-a-rust-step`.

use core::f32::consts::{FRAC_1_SQRT_2, LOG2_E};

use cuda_device::float::ex2_approx_f32;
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

/// The share of a standard normal below `x`.
#[device]
fn below(x: f32) -> f32 {
    let size = if x < 0.0 { -x } else { x };
    let t = 1.0 / (1.0 + 0.327_591_1 * (size * FRAC_1_SQRT_2));
    let series = ((((1.061_405_4 * t - 1.453_152_1) * t + 1.421_413_8) * t - 0.284_496_74) * t
        + 0.254_829_6)
        * t;
    let tail = 0.5 * series * ex2_approx_f32(-0.5 * x * x * LOG2_E);
    if x < 0.0 {
        tail
    } else {
        1.0 - tail
    }
}

#[cuda_module]
mod kernels {
    use super::*;

    #[kernel]
    pub fn gelu_forward(input: &[f32], mut out: DisjointSlice<f32>) {
        let element = this_thread();
        if element >= out.len() {
            return;
        }
        let x = at(input, element);
        // SAFETY: `element` is below the length, and thread `element` alone stores it.
        unsafe {
            *out.get_unchecked_mut(element) = x * below(x);
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
