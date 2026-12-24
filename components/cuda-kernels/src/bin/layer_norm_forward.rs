//! `layer_norm_forward`, BY LANES: LayerNorm of each row, a row shared out over the 32 lanes of a warp.
//!
//! `normed = (x - mean) * spread` with `spread = 1 / sqrt(variance + 1e-5)` (the variance over the row's `width`
//! values, divided by `width`), and `out = normed * gain + bias`. `normed` and `spread` are stored for the way
//! back.
//!
//! A warp takes a row and lane `l` its columns `l, l + 32, l + 64, ...`: the lanes read side by side, add their
//! sums through the warp (`shfl.sync`) for the mean, again for the squares, and each lane stores its own columns.
//!
//! THE SECOND FORM of this kernel, kept by its triple on a card (card run 63e of 25 Dec, the house's RTX 4090 held
//! alone: a gain of 7.69 % of the step). The first form gave a row to one thread, which went over the row's
//! `width` values three times, one after the other: 240 steps in a row for 1,024 threads (25.76 us a launch then,
//! 3.86 now). Here a lane's steps in a row are those of `width / 32` columns, three times.
//!
//! THE ORDER OF TWO SUMS IS NOT THE INDEX'S, as the first form's and the reference's is (an order-class change):
//! the row's sum and the sum of its squares are each lane's own in the order of the columns, then the lanes' sums
//! added pairwise (lanes 16 apart, then 8, 4, 2, 1). It is the same at every launch: no atomic and no shared
//! memory, and each element is stored by one thread.
//!
//! The launch: one warp a row, in blocks of whole warps: `32 * rows` threads. Parameters as PTX declares them (a
//! slice is a start and a length): input, gain, bias, out, normed, spread, width.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/layer_norm_forward.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::layer_norm_forward` of the recipe `train-language-model-by-a-rust-step`.

use cuda_device::float::sqrt_rn_f32;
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

/// What LayerNorm adds to a row's variance before the root.
const NORM_EPSILON: f32 = 1e-5;

#[cuda_module]
mod kernels {
    use super::*;

    #[kernel]
    pub fn layer_norm_forward(
        input: &[f32],
        gain: &[f32],
        bias: &[f32],
        mut out: DisjointSlice<f32>,
        mut normed: DisjointSlice<f32>,
        mut spread: DisjointSlice<f32>,
        width: u32,
    ) {
        let thread = this_thread();
        let (row, lane) = (thread / LANES, thread % LANES);
        let width = width as usize;
        let first = row * width;
        // Whole warps alone: a block that is no multiple of 32 threads would split a row's lanes. And the same for
        // every lane of the warp: `row` is.
        if thread::blockDim_x() as usize % LANES != 0
            || width == 0
            || row >= spread.len()
            || first + width > out.len()
            || first + width > normed.len()
        {
            return;
        }
        let mut sum = 0.0f32;
        let mut column = lane;
        while column < width {
            sum += at(input, first + column);
            column += LANES;
        }
        // Every lane of the warp is here: none left above but with its whole warp.
        let mean = over_the_warp(sum) / width as f32;
        let mut squares = 0.0f32;
        column = lane;
        while column < width {
            let apart = at(input, first + column) - mean;
            squares += apart * apart;
            column += LANES;
        }
        let by = 1.0 / sqrt_rn_f32(over_the_warp(squares) / width as f32 + NORM_EPSILON);
        if lane == 0 {
            // SAFETY: `row` is below the length, and of row `row`'s warp lane 0 alone stores element `row`.
            unsafe {
                *spread.get_unchecked_mut(row) = by;
            }
        }
        column = lane;
        while column < width {
            let centred = (at(input, first + column) - mean) * by;
            // SAFETY: the row's last element is below both lengths (held above). Of the elements of row `row`,
            // those at `lane`, `lane + 32`, ... are stored by this thread alone: `row` is its warp's alone and
            // `lane` its own.
            unsafe {
                *normed.get_unchecked_mut(first + column) = centred;
                *out.get_unchecked_mut(first + column) =
                    centred * at(gain, column) + at(bias, column);
            }
            column += LANES;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
