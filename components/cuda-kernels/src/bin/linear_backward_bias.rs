//! `linear_backward_bias`: the gradient on the bias of a product, `out[o] = sum over r of gradient[r][o]`.
//!
//! The sum is taken in the order of the rows, in fp32. The launch: one thread an output, which goes down the rows.
//! Parameters as PTX declares them (a slice is a start and a length): gradient, out, outputs.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/linear_backward_bias.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::linear_backward_bias` of the recipe `train-language-model-by-a-rust-step`.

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
    pub fn linear_backward_bias(gradient: &[f32], mut out: DisjointSlice<f32>, outputs: u32) {
        let output = this_thread();
        let outputs = outputs as usize;
        if outputs == 0 || output >= outputs || output >= out.len() {
            return;
        }
        let rows = gradient.len() / outputs;
        let mut sum = 0.0f32;
        let mut row = 0;
        while row < rows {
            sum += at(gradient, row * outputs + output);
            row += 1;
        }
        // SAFETY: `output` is below the length, and thread `output` alone stores it.
        unsafe {
            *out.get_unchecked_mut(output) = sum;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
