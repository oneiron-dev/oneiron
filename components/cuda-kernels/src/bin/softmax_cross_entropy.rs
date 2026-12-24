//! `softmax_cross_entropy`: the loss of each row, and the gradient of the mean loss on the scores.
//!
//! `loss[r] = ln(sum over v of exp(scores[r][v])) - scores[r][following[r]]`, taken as the row's largest score
//! plus the logarithm of the sum of the exponents below it (`ex2.approx`, `lg2.approx`). The gradient is that of
//! the MEAN of the rows' losses: `(softmax(scores[r])[v] - (1 when v is following[r])) / rows`, `rows` being the
//! length of `loss`. The launch: one thread a row, which stores the row's loss and the `vocabulary` values of its
//! gradient. Parameters as PTX declares them (a slice is a start and a length): scores, following, loss, gradient,
//! vocabulary.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/softmax_cross_entropy.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::softmax_cross_entropy` of the recipe `train-language-model-by-a-rust-step`.

use core::f32::consts::{LN_2, LOG2_E};

use cuda_device::float::{ex2_approx_f32, lg2_approx_f32};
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

#[device]
fn exp(x: f32) -> f32 {
    ex2_approx_f32(x * LOG2_E)
}

#[cuda_module]
mod kernels {
    use super::*;

    #[kernel]
    pub fn softmax_cross_entropy(
        scores: &[f32],
        following: &[u32],
        mut loss: DisjointSlice<f32>,
        mut gradient: DisjointSlice<f32>,
        vocabulary: u32,
    ) {
        let row = this_thread();
        let vocabulary = vocabulary as usize;
        let first = row * vocabulary;
        if row >= loss.len() || first + vocabulary > gradient.len() {
            return;
        }
        let rows = loss.len() as f32;
        // A row beyond `following` aims at an entry no vocabulary has.
        let aim = match following.get(row) {
            Some(aim) => *aim as usize,
            None => usize::MAX,
        };
        let mut top = f32::MIN;
        let mut entry = 0;
        while entry < vocabulary {
            top = top.max(at(scores, first + entry));
            entry += 1;
        }
        let mut sum = 0.0f32;
        entry = 0;
        while entry < vocabulary {
            sum += exp(at(scores, first + entry) - top);
            entry += 1;
        }
        // SAFETY: `row` is below the length, and thread `row` alone stores element `row`.
        unsafe {
            *loss.get_unchecked_mut(row) =
                top + lg2_approx_f32(sum) * LN_2 - at(scores, first + aim);
        }
        entry = 0;
        while entry < vocabulary {
            let hit = if entry == aim { 1.0 } else { 0.0 };
            // SAFETY: the row's last element is below the length (held above), and the elements of row `row` are
            // stored by thread `row` alone.
            unsafe {
                *gradient.get_unchecked_mut(first + entry) =
                    (exp(at(scores, first + entry) - top) / sum - hit) / rows;
            }
            entry += 1;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
