//! `attention_forward_mix`: what each place sees,
//! `out[b][t][h share] = sum over s <= t of weights[b][h][t][s] * value[b][s][h share]`.
//!
//! `weights` are the attention weights (after their dropout, when the model drops any), `qkv` holds each row's
//! query, key and value. The sum is taken in the order of `s`, in fp32. The launch: one thread an element of
//! `out`. Parameters as PTX declares them (a slice is a start and a length): weights, qkv, out, heads, context,
//! width.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/attention_forward_mix.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::attention_forward_mix` of the recipe `train-language-model-by-a-rust-step`.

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
    pub fn attention_forward_mix(
        weights: &[f32],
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
        let (row, column) = (element / width, element % width);
        let (window, place) = (row / context, row % context);
        let line = ((window * heads + column / share) * context + place) * context;
        let mut sum = 0.0f32;
        let mut seen = 0;
        while seen <= place {
            sum += at(weights, line + seen)
                * at(
                    qkv,
                    (window * context + seen) * 3 * width + 2 * width + column,
                );
            seen += 1;
        }
        // SAFETY: `element` is below the length, and thread `element` alone stores it.
        unsafe {
            *out.get_unchecked_mut(element) = sum;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
