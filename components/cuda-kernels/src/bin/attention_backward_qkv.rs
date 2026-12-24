//! `attention_backward_qkv`: the gradient on each row's query, key and value.
//!
//! `scores_gradient` is the gradient on the scores before the softmax, `weights` the weights the mix read,
//! `gradient` the gradient on what each place saw. With `scale = 1 / sqrt(width / heads)`:
//! - on the query of place `t`: `scale * sum over s <= t of scores_gradient[b][h][t][s] * key[b][s]`;
//! - on the key of place `s`: `scale * sum over t >= s of scores_gradient[b][h][t][s] * query[b][t]`;
//! - on the value of place `s`: `sum over t >= s of weights[b][h][t][s] * gradient[b][t]`.
//! Each sum is taken in the order of its places, in fp32. The launch: one thread an element of `out` (a row holds
//! `3 * width`: query, key, value). Parameters as PTX declares them (a slice is a start and a length):
//! scores_gradient, weights, gradient, qkv, out, heads, context, width.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/attention_backward_qkv.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::attention_backward_qkv` of the recipe `train-language-model-by-a-rust-step`.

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
    pub fn attention_backward_qkv(
        scores_gradient: &[f32],
        weights: &[f32],
        gradient: &[f32],
        qkv: &[f32],
        mut out: DisjointSlice<f32>,
        heads: u32,
        context: u32,
        width: u32,
    ) {
        let element = this_thread();
        let (heads, context, width) = (heads as usize, context as usize, width as usize);
        if heads == 0 || context == 0 || width < heads || element >= out.len() {
            return;
        }
        let share = width / heads;
        let scale = 1.0 / sqrt_rn_f32(share as f32);
        let (row, within) = (element / (3 * width), element % (3 * width));
        let (part, column) = (within / width, within % width);
        let (window, place) = (row / context, row % context);
        let lines = (window * heads + column / share) * context;
        let mut sum = 0.0f32;
        if part == 0 {
            let mut seen = 0;
            while seen <= place {
                sum += at(scores_gradient, (lines + place) * context + seen)
                    * at(qkv, (window * context + seen) * 3 * width + width + column);
                seen += 1;
            }
            sum *= scale;
        } else if part == 1 {
            let mut later = place;
            while later < context {
                sum += at(scores_gradient, (lines + later) * context + place)
                    * at(qkv, (window * context + later) * 3 * width + column);
                later += 1;
            }
            sum *= scale;
        } else {
            let mut later = place;
            while later < context {
                sum += at(weights, (lines + later) * context + place)
                    * at(gradient, (window * context + later) * width + column);
                later += 1;
            }
        }
        // SAFETY: `element` is below the length, and thread `element` alone stores it.
        unsafe {
            *out.get_unchecked_mut(element) = sum;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
