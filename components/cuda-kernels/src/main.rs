//! The plain fused cross-entropy FORWARD, the Rust form.
//!
//! One product `H @ E^T` (hidden states by the transpose of the output embedding) on the tensor cores, the
//! log-sum-exp taken as it goes (no logit is kept beyond the tile it was made in), the loss per row. The inputs are
//! bf16, the accumulation is fp32.
//!
//! The launch: one warp a block (32 threads), one block for every 16 rows. A block takes its 16 rows of `hidden`
//! against 8 vocabulary entries at a time (the kernel's BLOCK), 16 values of the width at a step: one
//! `mma.sync m16n8k16` each step, whose 16 by 8 accumulator is the tile of logits. Each lane keeps, for its two
//! rows, the running top and the sum of exponents below it over the logits it holds, and the target's logit when
//! it is the lane that holds it; at the end the four lanes that share a row fold what they kept, and one of them
//! writes the row's loss. Rows, width and vocabulary need not be multiples of 16, 16 and 8: what lies beyond an
//! edge is read as zero and its logits are left out.
//!
//! The parameters as PTX declares them (a slice is a start and a length): hidden, its length, embedding, its
//! length, targets, its length, loss, its length (the number of rows), width, vocab. `hidden` is rows by width and
//! `embedding` is vocab by width, both row by row, in bf16 bits; `targets[r]` is the entry row `r` should have
//! named. `hand/fused_cross_entropy.hand.sm_89.ptx` is the same kernel written by hand.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX
//! it writes is kept as `built/fused_cross_entropy.rust.sm_89.ptx`; `leaves/leaf-cuda` loads and launches it.

use core::f32::consts::{LN_2, LOG2_E};

use cuda_device::DisjointSlice;

use cuda_device::convert::pack_bf16_pair;
use cuda_device::float::{ex2_approx_f32, lg2_approx_f32};
use cuda_device::wmma::mma_m16n8k16_f32_bf16;
use cuda_device::{cuda_module, device, kernel, thread, warp};

/// The rows one block takes, the width one step takes, the vocabulary entries one tile takes (the BLOCK).
const ROWS: usize = 16;
const STEP: usize = 16;
const BLOCK: usize = 8;

/// The top of a row no logit was taken into yet: below every logit, and finite, so that two such rows fold to one.
const NO_TOP: f32 = f32::MIN;

/// What a lane keeps of one row: the largest logit so far, the sum of `exp(logit - top)` over the logits so far,
/// and the target's logit (zero in the lanes that do not hold it).
#[derive(Clone, Copy)]
struct Kept {
    top: f32,
    sum: f32,
    aim: f32,
}

#[device]
fn exp(x: f32) -> f32 {
    ex2_approx_f32(x * LOG2_E)
}

/// The bf16 at (row, column) of a matrix kept row by row, or zero beyond its rows, its columns or its length.
#[device]
fn bits(matrix: &[u16], row: usize, rows: usize, column: usize, columns: usize) -> u16 {
    if row < rows && column < columns {
        match matrix.get(row * columns + column) {
            Some(bits) => *bits,
            None => 0,
        }
    } else {
        0
    }
}

/// Two neighbours of a row as the tensor cores take them: the lower column in the lower half.
#[device]
fn pair(matrix: &[u16], row: usize, rows: usize, column: usize, columns: usize) -> u32 {
    pack_bf16_pair(
        bits(matrix, row, rows, column, columns),
        bits(matrix, row, rows, column + 1, columns),
    )
}

/// Takes one logit of vocabulary entry `entry` into what is kept of a row; an entry beyond the vocabulary is left
/// out.
#[device]
fn take(kept: Kept, logit: f32, entry: usize, vocab: usize, target: u32) -> Kept {
    if entry >= vocab {
        return kept;
    }
    let top = kept.top.max(logit);
    Kept {
        top,
        sum: kept.sum * exp(kept.top - top) + exp(logit - top),
        aim: if entry as u32 == target {
            logit
        } else {
            kept.aim
        },
    }
}

/// Folds what this lane keeps of a row with what the lane `mask` away keeps of it.
#[device]
fn fold(kept: Kept, mask: u32) -> Kept {
    let other = Kept {
        top: warp::shuffle_xor_f32(kept.top, mask),
        sum: warp::shuffle_xor_f32(kept.sum, mask),
        aim: warp::shuffle_xor_f32(kept.aim, mask),
    };
    let top = kept.top.max(other.top);
    Kept {
        top,
        sum: kept.sum * exp(kept.top - top) + other.sum * exp(other.top - top),
        aim: kept.aim + other.aim,
    }
}

/// The row's target, or an entry no vocabulary has when the row is beyond the targets.
#[device]
fn target_of(targets: &[u32], row: usize) -> u32 {
    match targets.get(row) {
        Some(target) => *target,
        None => u32::MAX,
    }
}

#[cuda_module]
mod kernels {
    use super::*;

    #[kernel]
    pub fn fused_cross_entropy(
        hidden: &[u16],
        embedding: &[u16],
        targets: &[u32],
        mut loss: DisjointSlice<f32>,
        width: u32,
        vocab: u32,
    ) {
        let rows = loss.len();
        let width = width as usize;
        let vocab = vocab as usize;

        // A block is one warp. In the tensor cores' tile, lane `group * 4 + quad` holds of A the rows `group` and
        // `group + 8`, of B the column `group`, and of the accumulator the rows `group` and `group + 8` in the
        // columns `quad * 2` and `quad * 2 + 1`.
        let lane = warp::lane_id() as usize;
        let group = lane / 4;
        let quad = lane % 4;
        let upper_row = thread::blockIdx_x() as usize * ROWS + group;
        let lower_row = upper_row + 8;
        let upper_target = target_of(targets, upper_row);
        let lower_target = target_of(targets, lower_row);

        let mut upper = Kept {
            top: NO_TOP,
            sum: 0.0,
            aim: 0.0,
        };
        let mut lower = upper;
        let mut first = 0;
        while first < vocab {
            let entry = first + group;
            let mut tile = [0.0f32; 4];
            let mut step = 0;
            while step < width {
                let column = step + quad * 2;
                let a = [
                    pair(hidden, upper_row, rows, column, width),
                    pair(hidden, lower_row, rows, column, width),
                    pair(hidden, upper_row, rows, column + 8, width),
                    pair(hidden, lower_row, rows, column + 8, width),
                ];
                let b = [
                    pair(embedding, entry, vocab, column, width),
                    pair(embedding, entry, vocab, column + 8, width),
                ];
                // SAFETY: every lane of the warp comes here the same number of times (the two loops count on
                // `vocab` and `width` alone), and `a`, `b` and `tile` are this lane's fragments in the layout the
                // call documents: A[m][k] = hidden[row m][step + k], B[k][n] = embedding[first + n][step + k].
                tile = unsafe { mma_m16n8k16_f32_bf16(tile, a, b) };
                step += STEP;
            }
            let held = first + quad * 2;
            upper = take(upper, tile[0], held, vocab, upper_target);
            upper = take(upper, tile[1], held + 1, vocab, upper_target);
            lower = take(lower, tile[2], held, vocab, lower_target);
            lower = take(lower, tile[3], held + 1, vocab, lower_target);
            first += BLOCK;
        }

        // The four lanes of a group hold a row's logits between them.
        upper = fold(fold(upper, 1), 2);
        lower = fold(fold(lower, 1), 2);
        if quad == 0 {
            if upper_row < rows {
                // SAFETY: the row is below the length, and no other lane of any block writes it: a block's rows
                // are its own, and within a block only the lane with `quad == 0` of the row's group writes.
                unsafe {
                    *loss.get_unchecked_mut(upper_row) =
                        upper.top + lg2_approx_f32(upper.sum) * LN_2 - upper.aim;
                }
            }
            if lower_row < rows {
                // SAFETY: as above, for the group's other row.
                unsafe {
                    *loss.get_unchecked_mut(lower_row) =
                        lower.top + lg2_approx_f32(lower.sum) * LN_2 - lower.aim;
                }
            }
        }
    }
}

/// The host side of this crate is nothing: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {
    println!("cuda-kernels: device code only; build with `build.sh` (ONEIRON_CUDA_RUST_HOME)");
}
