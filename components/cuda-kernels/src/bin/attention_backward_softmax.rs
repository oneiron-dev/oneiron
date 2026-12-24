//! `attention_backward_softmax`: the gradient through the softmax of each line of attention weights,
//! `out = weights * (gradient - weights . gradient)`.
//!
//! `weights` are the weights the softmax gave (zero beyond a place's own), `gradient` the gradient on them. The
//! launch: one thread a line (one window, head and place), which stores the line's `context` values. Parameters as
//! PTX declares them (a slice is a start and a length): gradient, weights, out, context.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/attention_backward_softmax.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::attention_backward_softmax` of the recipe `train-language-model-by-a-rust-step`.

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
    pub fn attention_backward_softmax(
        gradient: &[f32],
        weights: &[f32],
        mut out: DisjointSlice<f32>,
        context: u32,
    ) {
        let line = this_thread();
        let context = context as usize;
        let first = line * context;
        if context == 0 || first + context > out.len() {
            return;
        }
        let mut dot = 0.0f32;
        let mut seen = 0;
        while seen < context {
            dot += at(weights, first + seen) * at(gradient, first + seen);
            seen += 1;
        }
        seen = 0;
        while seen < context {
            // SAFETY: the line's last element is below the length (held above), and the elements of line `line`
            // are stored by thread `line` alone.
            unsafe {
                *out.get_unchecked_mut(first + seen) =
                    at(weights, first + seen) * (at(gradient, first + seen) - dot);
            }
            seen += 1;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
