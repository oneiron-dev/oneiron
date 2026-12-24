//! `adamw_step`: one AdamW step on every parameter of the model, in place.
//!
//! The parameter shrinks (`shrink = 1 - rate * decay`), the two moments move toward the gradient and its square,
//! and the parameter steps by `stride * first / (sqrt(second) / root + epsilon)`, with
//! `stride = rate / (1 - beta_one^step)` and `root = sqrt(1 - beta_two^step)`: the three numbers that follow from
//! the rate and the step's count are the host's to compute, and are handed in. All the model's parameters lie in
//! one buffer, and so do their gradients and each moment: the optimizer is ONE launch a step. The launch: one
//! thread a parameter. Parameters as PTX declares them (a slice is a start and a length): parameters, gradients,
//! first, second, shrink, beta_one, beta_two, stride, root, epsilon.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/adamw_step.rust.sm_89.ptx`. Its plain CPU reference is `reference::adamw_step` of the
//! recipe `train-language-model-by-a-rust-step`.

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

#[cuda_module]
mod kernels {
    use super::*;

    #[kernel]
    pub fn adamw_step(
        mut parameters: DisjointSlice<f32>,
        gradients: &[f32],
        mut first: DisjointSlice<f32>,
        mut second: DisjointSlice<f32>,
        shrink: f32,
        beta_one: f32,
        beta_two: f32,
        stride: f32,
        root: f32,
        epsilon: f32,
    ) {
        let element = this_thread();
        if element >= parameters.len() || element >= first.len() || element >= second.len() {
            return;
        }
        let gradient = at(gradients, element);
        // SAFETY: `element` is below the three lengths, and thread `element` alone reads and stores element
        // `element` of each of the three.
        unsafe {
            let first = first.get_unchecked_mut(element);
            let second = second.get_unchecked_mut(element);
            let parameter = parameters.get_unchecked_mut(element);
            *first += (gradient - *first) * (1.0 - beta_one);
            *second = *second * beta_two + gradient * gradient * (1.0 - beta_two);
            *parameter =
                *parameter * shrink - stride * *first / (sqrt_rn_f32(*second) / root + epsilon);
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
