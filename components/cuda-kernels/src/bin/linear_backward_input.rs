//! `linear_backward_input`: the gradient on what a product with a weight read,
//! `out[r][k] = sum over o of gradient[r][o] * weight[o][k]`.
//!
//! The sum is taken in the order of `o`, in fp32. The launch: one thread an element of `out`. Parameters as PTX
//! declares them (a slice is a start and a length): gradient, weight, out, inputs, outputs.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/linear_backward_input.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::linear_backward_input` of the recipe `train-language-model-by-a-rust-step`.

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
    pub fn linear_backward_input(
        gradient: &[f32],
        weight: &[f32],
        mut out: DisjointSlice<f32>,
        inputs: u32,
        outputs: u32,
    ) {
        let element = this_thread();
        let (inputs, outputs) = (inputs as usize, outputs as usize);
        if inputs == 0 || element >= out.len() {
            return;
        }
        let (row, k) = (element / inputs, element % inputs);
        let mut sum = 0.0f32;
        let mut output = 0;
        while output < outputs {
            sum += at(gradient, row * outputs + output) * at(weight, output * inputs + k);
            output += 1;
        }
        // SAFETY: `element` is below the length, and thread `element` alone stores it.
        unsafe {
            *out.get_unchecked_mut(element) = sum;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
