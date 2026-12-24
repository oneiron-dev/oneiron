//! `linear_backward_bias`, BY LANES: the gradient on the bias of a product,
//! `out[o] = sum over r of gradient[r][o]`, with the rows shared out over the 32 lanes of a warp.
//!
//! A warp takes 8 outputs side by side, 32 bytes of each row. Lane `l` takes the rows `l, l + 32, l + 64, ...`
//! and adds each row's 8 values to 8 sums it keeps in registers. Then the 32 lanes' sums of each output are added
//! through the warp (`shfl.sync`: lanes 16 apart, then 8, 4, 2, 1) and lane 0 stores the 8 outputs. Every value is
//! read once.
//!
//! THE SECOND FORM of this kernel, kept by its triple on a card (card run 63e of 25 Dec, the house's RTX 4090 held
//! alone: a gain of 4.39 % of the step). The first form gave each output to one thread, which went down all the
//! rows: 1024 steps one after the other for 80 to 320 threads (22.16 us a launch then, 13.85 now).
//!
//! THE ORDER OF THE SUM IS NOT THE INDEX'S, as the first form's and the reference's is (an order-class change):
//! each lane adds its rows in their order, then the lanes' sums are added pairwise. It is the same at every
//! launch: no atomic and no shared memory, one thread stores an output. An output beyond the bias's is read as
//! zero and not stored.
//!
//! The launch: one warp for each 8 outputs, in blocks of whole warps: `32 * ceil(outputs / 8)` threads.
//! Parameters as PTX declares them (a slice is a start and a length): gradient, out, outputs.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/linear_backward_bias.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::linear_backward_bias` of the recipe `train-language-model-by-a-rust-step`.

use cuda_device::{cuda_module, device, kernel, thread, warp, DisjointSlice};

/// The lanes of a warp.
const LANES: usize = 32;
/// The outputs of a warp. The host's list counts the same tiles (`BIAS_TILE`).
const TILE: usize = 8;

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

/// The value at `first + offset` when the tile is `wide` or more there, or zero.
#[device]
fn within(values: &[f32], first: usize, offset: usize, wide: usize) -> f32 {
    if offset < wide {
        at(values, first + offset)
    } else {
        0.0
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
    pub fn linear_backward_bias(gradient: &[f32], mut out: DisjointSlice<f32>, outputs: u32) {
        let thread = this_thread();
        let (tile, lane) = (thread / LANES, thread % LANES);
        let outputs = outputs as usize;
        let output = tile * TILE;
        // Whole warps alone: a block that is no multiple of 32 threads would split a tile's lanes. And the same
        // for every lane of the warp: `tile` is.
        if thread::blockDim_x() as usize % LANES != 0 || outputs == 0 || output >= outputs {
            return;
        }
        let wide = if outputs - output < TILE {
            outputs - output
        } else {
            TILE
        };
        let rows = gradient.len() / outputs;
        let (mut s0, mut s1, mut s2, mut s3) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let (mut s4, mut s5, mut s6, mut s7) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut row = lane;
        while row < rows {
            let first = row * outputs + output;
            s0 += within(gradient, first, 0, wide);
            s1 += within(gradient, first, 1, wide);
            s2 += within(gradient, first, 2, wide);
            s3 += within(gradient, first, 3, wide);
            s4 += within(gradient, first, 4, wide);
            s5 += within(gradient, first, 5, wide);
            s6 += within(gradient, first, 6, wide);
            s7 += within(gradient, first, 7, wide);
            row += LANES;
        }
        // Every lane of the warp is here: none left above but with its whole warp.
        s0 = over_the_warp(s0);
        s1 = over_the_warp(s1);
        s2 = over_the_warp(s2);
        s3 = over_the_warp(s3);
        s4 = over_the_warp(s4);
        s5 = over_the_warp(s5);
        s6 = over_the_warp(s6);
        s7 = over_the_warp(s7);
        if lane != 0 {
            return;
        }
        // Stores output `output + $along` when the tile reaches it.
        macro_rules! keep {
            ($along:expr, $sum:expr) => {
                if $along < wide && output + $along < out.len() {
                    // SAFETY: the element is below the length. It lies in this tile alone (tiles do not overlap),
                    // and of the tile's warp lane 0 alone stores.
                    unsafe {
                        *out.get_unchecked_mut(output + $along) = $sum;
                    }
                }
            };
        }
        keep!(0, s0);
        keep!(1, s1);
        keep!(2, s2);
        keep!(3, s3);
        keep!(4, s4);
        keep!(5, s5);
        keep!(6, s6);
        keep!(7, s7);
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
