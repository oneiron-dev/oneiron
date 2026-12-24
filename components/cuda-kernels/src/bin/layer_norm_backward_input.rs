//! `layer_norm_backward_input`, BY LANES: the gradient on LayerNorm's input, a row shared out over the 32 lanes of
//! a warp.
//!
//! With `g = gradient * gain`, `out = spread * (g - mean(g) - normed * mean(g * normed))`, the means over the row's
//! `width` values; `normed` and `spread` are what the forward pass stored.
//!
//! A warp takes a row and lane `l` its columns `l, l + 32, l + 64, ...`: the lanes read side by side, add their
//! two sums through the warp (`shfl.sync`), and each lane stores its own columns.
//!
//! THE SECOND FORM of this kernel, kept by its triple on a card (card run 63e of 25 Dec, the house's RTX 4090 held
//! alone: a gain of 6.55 % of the step). The first form gave a row to one thread, which went over the row's
//! `width` values twice, one after the other: 160 steps in a row for 1,024 threads (20.75 us a launch then, 3.46
//! now). Here a lane's steps in a row are those of `width / 32` columns, twice.
//!
//! THE ORDER OF THE TWO SUMS IS NOT THE INDEX'S, as the first form's and the reference's is (an order-class
//! change): each is a lane's own in the order of the columns, then the lanes' sums added pairwise (lanes 16
//! apart, then 8, 4, 2, 1). It is the same at every launch: no atomic and no shared memory, and each element is
//! stored by one thread.
//!
//! The launch: one warp a row, in blocks of whole warps: `32 * rows` threads. Parameters as PTX declares them (a
//! slice is a start and a length): gradient, normed, spread, gain, out, width.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/layer_norm_backward_input.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::layer_norm_backward_input` of the recipe `train-language-model-by-a-rust-step`.

use cuda_device::{cuda_module, device, kernel, thread, warp, DisjointSlice};

/// The lanes of a warp. The host's list counts a warp a row (`LANES`).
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
fn over_the_warp(mut value: f32) -> f32 {
    value += warp::shuffle_xor_f32(value, 16);
    value += warp::shuffle_xor_f32(value, 8);
    value += warp::shuffle_xor_f32(value, 4);
    value += warp::shuffle_xor_f32(value, 2);
    value += warp::shuffle_xor_f32(value, 1);
    value
}

#[cuda_module]
mod kernels {
    use super::*;

    #[kernel]
    pub fn layer_norm_backward_input(
        gradient: &[f32],
        normed: &[f32],
        spread: &[f32],
        gain: &[f32],
        mut out: DisjointSlice<f32>,
        width: u32,
    ) {
        let thread = this_thread();
        let (row, lane) = (thread / LANES, thread % LANES);
        let width = width as usize;
        let first = row * width;
        // Whole warps alone: a block that is no multiple of 32 threads would split a row's lanes. And the same for
        // every lane of the warp: `row` is.
        if thread::blockDim_x() as usize % LANES != 0 || width == 0 || first + width > out.len() {
            return;
        }
        let mut sum = 0.0f32;
        let mut along = 0.0f32;
        let mut column = lane;
        while column < width {
            let scaled = at(gradient, first + column) * at(gain, column);
            sum += scaled;
            along += scaled * at(normed, first + column);
            column += LANES;
        }
        // Every lane of the warp is here: none left above but with its whole warp.
        let mean = over_the_warp(sum) / width as f32;
        let along = over_the_warp(along) / width as f32;
        let by = at(spread, row);
        column = lane;
        while column < width {
            let scaled = at(gradient, first + column) * at(gain, column);
            // SAFETY: the row's last element is below the length (held above). Of the elements of row `row`,
            // those at `lane`, `lane + 32`, ... are stored by this thread alone: `row` is its warp's alone and
            // `lane` its own.
            unsafe {
                *out.get_unchecked_mut(first + column) =
                    by * (scaled - mean - at(normed, first + column) * along);
            }
            column += LANES;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
