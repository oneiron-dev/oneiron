//! `attention_forward_weights`, BY LANES: the attention weights of every head, a line of weights shared out over
//! the 32 lanes of a warp.
//!
//! Place `t` of a window looks at the places `s <= t` of the same window. `qkv` holds, for each row, the query, the
//! key and the value, `width` values each, a head's share (`width / heads` values) side by side. `out[b][h][t][s]`
//! is the softmax over `s <= t` of `query[t] . key[s] / sqrt(width / heads)`, and 0 for `s > t`.
//!
//! A warp takes a line (one window, head and place) and lane `l` its places `s = l, l + 32, l + 64, ...`: it takes
//! their scores (each a sum in the order of the index, in fp32), the 32 lanes find the line's largest score
//! through the warp (`shfl.sync`), each lane takes its exponents below it (`ex2.approx`), the lanes add their sums
//! of exponents through the warp, and each lane stores its shares.
//!
//! THE SECOND FORM of this kernel, kept by its triple on a card (card run 63e of 25 Dec, the house's RTX 4090 held
//! alone: a gain of 12.84 % of the step). The first form gave a line to one thread, which took the line's scores
//! one after the other, up to `context` products of `width / heads` values each, then went over the line twice
//! more: some 2,700 steps in a row for 2,048 threads (132.61 us a launch then, the slowest launch of the step;
//! 12.65 now). Here a lane's steps in a row are those of `context / 32` scores.
//!
//! THE ORDER OF ONE SUM IS NOT THE INDEX'S, as the first form's and the reference's is (an order-class change):
//! the sum of a line's exponents is each lane's own in the order of `s`, then the lanes' sums added pairwise
//! (lanes 16 apart, then 8, 4, 2, 1). The scores and the largest score are the first form's bits. It is the same
//! at every launch: no atomic and no shared memory, and each element of a line is read and stored by one thread.
//!
//! The launch: one warp a line, in blocks of whole warps: `32 * batch * heads * context` threads. Parameters as
//! PTX declares them (a slice is a start and a length): qkv, out, heads, context, width.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/attention_forward_weights.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::attention_forward_weights` of the recipe `train-language-model-by-a-rust-step`.

use core::f32::consts::LOG2_E;

use cuda_device::float::{ex2_approx_f32, sqrt_rn_f32};
use cuda_device::{cuda_module, device, kernel, thread, warp, DisjointSlice};

/// The lanes of a warp. The host's list counts a warp a line (`LANES`).
const LANES: usize = 32;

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

/// The sum of the warp's 32 values of `value`, the same bits in every lane: lanes 16 apart are added, then 8, 4, 2
/// and 1. Every lane of the warp must reach it.
#[device]
fn sum_over_the_warp(mut value: f32) -> f32 {
    value += warp::shuffle_xor_f32(value, 16);
    value += warp::shuffle_xor_f32(value, 8);
    value += warp::shuffle_xor_f32(value, 4);
    value += warp::shuffle_xor_f32(value, 2);
    value += warp::shuffle_xor_f32(value, 1);
    value
}

/// The largest of the warp's 32 values of `value`, in every lane. Every lane of the warp must reach it.
#[device]
fn largest_of_the_warp(mut value: f32) -> f32 {
    value = value.max(warp::shuffle_xor_f32(value, 16));
    value = value.max(warp::shuffle_xor_f32(value, 8));
    value = value.max(warp::shuffle_xor_f32(value, 4));
    value = value.max(warp::shuffle_xor_f32(value, 2));
    value = value.max(warp::shuffle_xor_f32(value, 1));
    value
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
        let thread = this_thread();
        let (line, lane) = (thread / LANES, thread % LANES);
        let (heads, context, width) = (heads as usize, context as usize, width as usize);
        // Whole warps alone: a block that is no multiple of 32 threads would split a line's lanes.
        if thread::blockDim_x() as usize % LANES != 0 || heads == 0 || context == 0 {
            return;
        }
        let first = line * context;
        // The same for every lane of the warp: `line` is.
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
        let mut seen = lane;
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
            // SAFETY: the line's last element is below the length (held above). Of the elements of line `line`,
            // those at `lane`, `lane + 32`, ... are read and stored by this thread alone: `line` is its warp's
            // alone and `lane` its own.
            unsafe {
                *out.get_unchecked_mut(first + seen) = score;
            }
            seen += LANES;
        }
        // Every lane of the warp is here: none left above but with its whole warp. A lane with no place of its own
        // up to `place` holds the least number, which is no line's largest score.
        let top = largest_of_the_warp(top);
        let mut sum = 0.0f32;
        seen = lane;
        while seen <= place {
            // SAFETY: as above.
            unsafe {
                let weight = out.get_unchecked_mut(first + seen);
                *weight = ex2_approx_f32((*weight - top) * LOG2_E);
                sum += *weight;
            }
            seen += LANES;
        }
        let sum = sum_over_the_warp(sum);
        seen = lane;
        while seen < context {
            // SAFETY: as above.
            unsafe {
                let weight = out.get_unchecked_mut(first + seen);
                *weight = if seen <= place { *weight / sum } else { 0.0 };
            }
            seen += LANES;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
