//! `linear_backward_weight`, BY LANES: the gradient on the weight of a product,
//! `out[o][k] = sum over r of gradient[r][o] * input[r][k]`, with the rows shared out over the 32 lanes of a warp.
//!
//! A warp takes a tile of 4 outputs by 4 inputs. Lane `l` of the warp takes the rows `l, l + 32, l + 64, ...`: it
//! reads the 4 gradients and the 4 inputs of a row once and adds their 16 products to 16 sums it keeps in
//! registers. Then the 32 lanes' sums of each element are added through the warp (`shfl.sync`: lanes 16 apart,
//! then 8, 4, 2, 1) and lane 0 stores the 16 elements.
//!
//! THE SECOND FORM of this kernel, kept by its triple on a card (card run 63e of 25 Dec, the house's RTX 4090 held
//! alone: a gain of 8.94 % of the step). The first form gave each element of the weight to one thread, which went
//! down all the rows: 1024 steps one after the other for each of a few thousand threads, on a card that holds
//! some two hundred thousand (52.84 us a launch then, 31.76 now). Here a lane goes through 1/32 of the rows, and
//! a row's 8 values are read for 16 products where the first form read 2 for each product.
//!
//! A THIRD FORM WAS PUT BACK (card run 63s of 25 Dec, the same card held alone): a block of 128 threads took a
//! tile of 8 outputs by 16 inputs, an element a thread, from copies of 64 rows at a time in its shared memory,
//! and added in the order of the rows. With it in this form's place the step took 10.31 % more time (ratio
//! 1.103). It is not kept in the tree (it is in the row's history, commit 3e76e33f38).
//!
//! THE ORDER OF THE SUM IS NOT THE INDEX'S, as the first form's and the reference's is (an order-class change):
//! each lane adds its rows in their order, then the lanes' sums are added pairwise. It is the same at every
//! launch: no atomic and no shared memory, one thread stores an element. Tile edges: an output or an input beyond
//! the weight's is read as zero and not stored.
//!
//! The launch: one warp a tile, in blocks of whole warps: `32 * ceil(outputs / 4) * ceil(inputs / 4)` threads.
//! Parameters as PTX declares them (a slice is a start and a length): gradient, input, out, inputs, outputs.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/linear_backward_weight.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::linear_backward_weight` of the recipe `train-language-model-by-a-rust-step`.

use cuda_device::{cuda_module, device, kernel, thread, warp, DisjointSlice};

/// The lanes of a warp.
const LANES: usize = 32;
/// The edge of a tile: 4 outputs by 4 inputs a warp. The host's list counts the same tiles (`WEIGHT_TILE`).
const TILE: usize = 4;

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
    pub fn linear_backward_weight(
        gradient: &[f32],
        input: &[f32],
        mut out: DisjointSlice<f32>,
        inputs: u32,
        outputs: u32,
    ) {
        let thread = this_thread();
        let (tile, lane) = (thread / LANES, thread % LANES);
        let (inputs, outputs) = (inputs as usize, outputs as usize);
        // Whole warps alone: a block that is no multiple of 32 threads would split a tile's lanes.
        if thread::blockDim_x() as usize % LANES != 0 || inputs == 0 || outputs == 0 {
            return;
        }
        let across = (inputs + TILE - 1) / TILE;
        let (output, k) = (tile / across * TILE, tile % across * TILE);
        // The same for every lane of the warp: `tile` is.
        if output >= outputs {
            return;
        }
        let high = if outputs - output < TILE {
            outputs - output
        } else {
            TILE
        };
        let wide = if inputs - k < TILE { inputs - k } else { TILE };
        let rows = gradient.len() / outputs;
        let (mut s00, mut s01, mut s02, mut s03) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let (mut s10, mut s11, mut s12, mut s13) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let (mut s20, mut s21, mut s22, mut s23) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let (mut s30, mut s31, mut s32, mut s33) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut row = lane;
        while row < rows {
            let (g, x) = (row * outputs + output, row * inputs + k);
            let g0 = within(gradient, g, 0, high);
            let g1 = within(gradient, g, 1, high);
            let g2 = within(gradient, g, 2, high);
            let g3 = within(gradient, g, 3, high);
            let x0 = within(input, x, 0, wide);
            let x1 = within(input, x, 1, wide);
            let x2 = within(input, x, 2, wide);
            let x3 = within(input, x, 3, wide);
            s00 += g0 * x0;
            s01 += g0 * x1;
            s02 += g0 * x2;
            s03 += g0 * x3;
            s10 += g1 * x0;
            s11 += g1 * x1;
            s12 += g1 * x2;
            s13 += g1 * x3;
            s20 += g2 * x0;
            s21 += g2 * x1;
            s22 += g2 * x2;
            s23 += g2 * x3;
            s30 += g3 * x0;
            s31 += g3 * x1;
            s32 += g3 * x2;
            s33 += g3 * x3;
            row += LANES;
        }
        // Every lane of the warp is here: none left above but with its whole warp.
        s00 = over_the_warp(s00);
        s01 = over_the_warp(s01);
        s02 = over_the_warp(s02);
        s03 = over_the_warp(s03);
        s10 = over_the_warp(s10);
        s11 = over_the_warp(s11);
        s12 = over_the_warp(s12);
        s13 = over_the_warp(s13);
        s20 = over_the_warp(s20);
        s21 = over_the_warp(s21);
        s22 = over_the_warp(s22);
        s23 = over_the_warp(s23);
        s30 = over_the_warp(s30);
        s31 = over_the_warp(s31);
        s32 = over_the_warp(s32);
        s33 = over_the_warp(s33);
        if lane != 0 {
            return;
        }
        // Stores element (`output + $down`, `k + $along`) of the weight when the tile reaches it.
        macro_rules! keep {
            ($down:expr, $along:expr, $sum:expr) => {
                let element = (output + $down) * inputs + k + $along;
                if $down < high && $along < wide && element < out.len() {
                    // SAFETY: `element` is below the length. It lies in this tile alone (tiles do not overlap),
                    // and of the tile's warp lane 0 alone stores.
                    unsafe {
                        *out.get_unchecked_mut(element) = $sum;
                    }
                }
            };
        }
        keep!(0, 0, s00);
        keep!(0, 1, s01);
        keep!(0, 2, s02);
        keep!(0, 3, s03);
        keep!(1, 0, s10);
        keep!(1, 1, s11);
        keep!(1, 2, s12);
        keep!(1, 3, s13);
        keep!(2, 0, s20);
        keep!(2, 1, s21);
        keep!(2, 2, s22);
        keep!(2, 3, s23);
        keep!(3, 0, s30);
        keep!(3, 1, s31);
        keep!(3, 2, s32);
        keep!(3, 3, s33);
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
