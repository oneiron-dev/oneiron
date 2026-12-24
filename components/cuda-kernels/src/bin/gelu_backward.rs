//! `gelu_backward`: the gradient through GELU, `out = gradient * (P(X <= x) + x * density(x))` for a standard
//! normal `X`.
//!
//! The share below `x` is taken as `gelu_forward` takes it (Abramowitz and Stegun's 7.1.26 and one `ex2.approx`);
//! the density is `exp(-x^2 / 2) / sqrt(2 pi)`, from the same exponent. The launch: one thread an element.
//! Parameters as PTX declares them (a slice is a start and a length): gradient, input, out.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/gelu_backward.rust.sm_89.ptx`. Its plain CPU reference is `reference::gelu_backward` of the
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

/// `1 / sqrt(2 pi)`.
const DENSITY_AT_ZERO: f32 = 0.398_942_3;

/// The slope of GELU at `x`: the share of a standard normal below `x`, and `x` times its density there.
#[device]
fn slope(x: f32) -> f32 {
    let size = if x < 0.0 { -x } else { x };
    let t = 1.0 / (1.0 + 0.327_591_1 * (size * FRAC_1_SQRT_2));
    let series = ((((1.061_405_4 * t - 1.453_152_1) * t + 1.421_413_8) * t - 0.284_496_74) * t
        + 0.254_829_6)
        * t;
    let bell = ex2_approx_f32(-0.5 * x * x * LOG2_E);
    let tail = 0.5 * series * bell;
    let below = if x < 0.0 { tail } else { 1.0 - tail };
    below + x * (bell * DENSITY_AT_ZERO)
}

#[cuda_module]
mod kernels {
    use super::*;

    #[kernel]
    pub fn gelu_backward(gradient: &[f32], input: &[f32], mut out: DisjointSlice<f32>) {
        let element = this_thread();
        if element >= out.len() {
            return;
        }
        // SAFETY: `element` is below the length, and thread `element` alone stores it.
        unsafe {
            *out.get_unchecked_mut(element) = at(gradient, element) * slope(at(input, element));
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
