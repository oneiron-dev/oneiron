//! `attention_forward_weights`: the attention weights of every head.
//!
//! Place `t` of a window looks at the places `s <= t` of the same window. `qkv` holds, for each row, the query, the
//! key and the value, `width` values each, a head's share (`width / heads` values) side by side. `out[b][h][t][s]`
//! is the softmax over `s <= t` of `query[t] . key[s] / sqrt(width / heads)`, and 0 for `s > t`. The launch: one
//! thread a line of weights (one window, head and place), which stores the line's `context` values: first the
//! scores, then their exponents below the largest (`ex2.approx`), then the shares. Parameters as PTX declares them
//! (a slice is a start and a length): qkv, out, heads, context, width.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/attention_forward_weights.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::attention_forward_weights` of the recipe `train-language-model-by-a-rust-step`.

use core::f32::consts::LOG2_E;

use cuda_device::float::{ex2_approx_f32, sqrt_rn_f32};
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
    pub fn attention_forward_weights(
        qkv: &[f32],
        mut out: DisjointSlice<f32>,
        heads: u32,
        context: u32,
        width: u32,
    ) {
        let line = this_thread();
        let (heads, context, width) = (heads as usize, context as usize, width as usize);
        if heads == 0 || context == 0 {
            return;
        }
        let first = line * context;
        if first + context > out.len() {
            return;
        }
        let share = width / heads;
        let scale = 1.0 / sqrt_rn_f32(share as f32);
        let (window, head, place) = (
            line / (heads * context),
            line / context % heads,
            line % context,
        );
        let query = (window * context + place) * 3 * width + head * share;
        let mut top = f32::MIN;
        let mut seen = 0;
        while seen <= place {
            let key = (window * context + seen) * 3 * width + width + head * share;
            let mut dot = 0.0f32;
            let mut column = 0;
            while column < share {
                dot += at(qkv, query + column) * at(qkv, key + column);
                column += 1;
            }
            let score = dot * scale;
            top = top.max(score);
            // SAFETY: the line's last element is below the length (held above), and the elements of line `line`
            // are read and stored by thread `line` alone.
            unsafe {
                *out.get_unchecked_mut(first + seen) = score;
            }
            seen += 1;
        }
        let mut sum = 0.0f32;
        seen = 0;
        while seen <= place {
            // SAFETY: as above.
            unsafe {
                let weight = out.get_unchecked_mut(first + seen);
                *weight = ex2_approx_f32((*weight - top) * LOG2_E);
                sum += *weight;
            }
            seen += 1;
        }
        seen = 0;
        while seen < context {
            // SAFETY: as above.
            unsafe {
                let weight = out.get_unchecked_mut(first + seen);
                *weight = if seen <= place { *weight / sum } else { 0.0 };
            }
            seen += 1;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
