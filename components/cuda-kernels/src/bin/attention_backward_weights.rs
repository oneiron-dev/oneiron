//! `attention_backward_weights`: the gradient on the weights the mix read,
//! `out[b][h][t][s] = gradient[b][t][h share] . value[b][s][h share]` for `s <= t`, and 0 for `s > t`.
//!
//! `gradient` is the gradient on what each place saw, `qkv` holds each row's query, key and value. The launch: one
//! thread an element of `out`. Parameters as PTX declares them (a slice is a start and a length): gradient, qkv,
//! out, heads, context, width.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/attention_backward_weights.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::attention_backward_weights` of the recipe `train-language-model-by-a-rust-step`.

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
    pub fn attention_backward_weights(
        gradient: &[f32],
        qkv: &[f32],
        mut out: DisjointSlice<f32>,
        heads: u32,
        context: u32,
        width: u32,
    ) {
        let element = this_thread();
        let (heads, context, width) = (heads as usize, context as usize, width as usize);
        if heads == 0 || context == 0 || element >= out.len() {
            return;
        }
        let share = width / heads;
        let (line, seen) = (element / context, element % context);
        let (window, head, place) = (
            line / (heads * context),
            line / context % heads,
            line % context,
        );
        let mut dot = 0.0f32;
        if seen <= place {
            let above = (window * context + place) * width + head * share;
            let value = (window * context + seen) * 3 * width + 2 * width + head * share;
            let mut column = 0;
            while column < share {
                dot += at(gradient, above + column) * at(qkv, value + column);
                column += 1;
            }
        }
        // SAFETY: `element` is below the length, and thread `element` alone stores it.
        unsafe {
            *out.get_unchecked_mut(element) = dot;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
