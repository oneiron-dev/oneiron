//! `layer_norm_backward_parameters`, BY LANES: the gradients on LayerNorm's gain and bias, with the rows shared
//! out over the 32 lanes of a warp.
//!
//! Over the rows: `gain_out[c]` is the sum of `gradient[r][c] * normed[r][c]` and `bias_out[c]` the sum of
//! `gradient[r][c]`.
//!
//! A warp takes 4 columns side by side. Lane `l` takes the rows `l, l + 32, l + 64, ...` and adds each row's 4
//! gradients, and their 4 products, to 8 sums it keeps in registers. Then the 32 lanes' sums of each are added
//! through the warp (`shfl.sync`: lanes 16 apart, then 8, 4, 2, 1) and lane 0 stores the 4 columns of both. Every
//! value is read once.
//!
//! THE SECOND FORM of this kernel, kept by its triple on a card (card run 63e of 25 Dec, the house's RTX 4090 held
//! alone: a gain of 8.38 % of the step). The first form gave each column to one thread, which went down all the
//! rows: 1024 steps one after the other for 80 threads (40.60 us a launch then, 11.87 now).
//!
//! THE ORDER OF THE SUMS IS NOT THE INDEX'S, as the first form's and the reference's is (an order-class change):
//! each lane adds its rows in their order, then the lanes' sums are added pairwise. It is the same at every
//! launch: no atomic and no shared memory, one thread stores a column. A column beyond the width is read as zero
//! and not stored.
//!
//! The launch: one warp for each 4 columns, in blocks of whole warps: `32 * ceil(width / 4)` threads.
//! Parameters as PTX declares them (a slice is a start and a length): gradient, normed, gain_out, bias_out, width.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/layer_norm_backward_parameters.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::layer_norm_backward_parameters` of the recipe `train-language-model-by-a-rust-step`.

use cuda_device::{cuda_module, device, kernel, thread, warp, DisjointSlice};

/// The lanes of a warp.
const LANES: usize = 32;
/// The columns of a warp. The host's list counts the same tiles (`NORM_TILE`).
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
    pub fn layer_norm_backward_parameters(
        gradient: &[f32],
        normed: &[f32],
        mut gain_out: DisjointSlice<f32>,
        mut bias_out: DisjointSlice<f32>,
        width: u32,
    ) {
        let thread = this_thread();
        let (tile, lane) = (thread / LANES, thread % LANES);
        let width = width as usize;
        let column = tile * TILE;
        // Whole warps alone: a block that is no multiple of 32 threads would split a tile's lanes. And the same
        // for every lane of the warp: `tile` is.
        if thread::blockDim_x() as usize % LANES != 0 || width == 0 || column >= width {
            return;
        }
        let wide = if width - column < TILE {
            width - column
        } else {
            TILE
        };
        let rows = gradient.len() / width;
        let (mut g0, mut g1, mut g2, mut g3) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let (mut b0, mut b1, mut b2, mut b3) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut row = lane;
        while row < rows {
            let first = row * width + column;
            let here0 = within(gradient, first, 0, wide);
            let here1 = within(gradient, first, 1, wide);
            let here2 = within(gradient, first, 2, wide);
            let here3 = within(gradient, first, 3, wide);
            g0 += here0 * within(normed, first, 0, wide);
            g1 += here1 * within(normed, first, 1, wide);
            g2 += here2 * within(normed, first, 2, wide);
            g3 += here3 * within(normed, first, 3, wide);
            b0 += here0;
            b1 += here1;
            b2 += here2;
            b3 += here3;
            row += LANES;
        }
        // Every lane of the warp is here: none left above but with its whole warp.
        g0 = over_the_warp(g0);
        g1 = over_the_warp(g1);
        g2 = over_the_warp(g2);
        g3 = over_the_warp(g3);
        b0 = over_the_warp(b0);
        b1 = over_the_warp(b1);
        b2 = over_the_warp(b2);
        b3 = over_the_warp(b3);
        if lane != 0 {
            return;
        }
        // Stores column `column + $along` of both gradients when the tile reaches it.
        macro_rules! keep {
            ($along:expr, $on_gain:expr, $on_bias:expr) => {
                let element = column + $along;
                if $along < wide && element < gain_out.len() && element < bias_out.len() {
                    // SAFETY: the element is below both lengths. It lies in this tile alone (tiles do not
                    // overlap), and of the tile's warp lane 0 alone stores.
                    unsafe {
                        *gain_out.get_unchecked_mut(element) = $on_gain;
                        *bias_out.get_unchecked_mut(element) = $on_bias;
                    }
                }
            };
        }
        keep!(0, g0, b0);
        keep!(1, g1, b1);
        keep!(2, g2, b2);
        keep!(3, g3, b3);
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
