//! `layer_norm_backward_parameters`: the gradients on LayerNorm's gain and bias.
//!
//! Over the rows, in their order: `gain_out[c]` is the sum of `gradient[r][c] * normed[r][c]` and `bias_out[c]` the
//! sum of `gradient[r][c]`. The launch: one thread a column, which goes down the rows. Parameters as PTX declares
//! them (a slice is a start and a length): gradient, normed, gain_out, bias_out, width.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/layer_norm_backward_parameters.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::layer_norm_backward_parameters` of the recipe `train-language-model-by-a-rust-step`.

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
    pub fn layer_norm_backward_parameters(
        gradient: &[f32],
        normed: &[f32],
        mut gain_out: DisjointSlice<f32>,
        mut bias_out: DisjointSlice<f32>,
        width: u32,
    ) {
        let column = this_thread();
        let width = width as usize;
        if width == 0 || column >= width || column >= gain_out.len() || column >= bias_out.len() {
            return;
        }
        let rows = gradient.len() / width;
        let mut on_gain = 0.0f32;
        let mut on_bias = 0.0f32;
        let mut row = 0;
        while row < rows {
            let here = at(gradient, row * width + column);
            on_gain += here * at(normed, row * width + column);
            on_bias += here;
            row += 1;
        }
        // SAFETY: `column` is below both lengths, and thread `column` alone stores element `column` of each.
        unsafe {
            *gain_out.get_unchecked_mut(column) = on_gain;
            *bias_out.get_unchecked_mut(column) = on_bias;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
