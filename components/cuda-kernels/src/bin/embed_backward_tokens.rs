//! `embed_backward_tokens`: the gradient on the token table through the embedding.
//!
//! `out[v]` is the sum of `gradient[r]` over the rows `r` that read entry `v` (`read[r] == v`), taken in the order
//! of the rows; an entry no row read gets zero. The launch: one thread an element of the table's gradient, which
//! looks at every row (no two threads store one element, so nothing is added across threads). Parameters as PTX
//! declares them (a slice is a start and a length): gradient, read, out, width.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/embed_backward_tokens.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::embed_backward_tokens` of the recipe `train-language-model-by-a-rust-step`.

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
    pub fn embed_backward_tokens(
        gradient: &[f32],
        read: &[u32],
        mut out: DisjointSlice<f32>,
        width: u32,
    ) {
        let element = this_thread();
        let width = width as usize;
        if width == 0 || element >= out.len() {
            return;
        }
        let (entry, column) = (element / width, element % width);
        let mut sum = 0.0f32;
        let mut row = 0;
        while row < read.len() {
            let token = match read.get(row) {
                Some(token) => *token as usize,
                None => usize::MAX,
            };
            if token == entry {
                sum += at(gradient, row * width + column);
            }
            row += 1;
        }
        // SAFETY: `element` is below the length, and thread `element` alone stores it.
        unsafe {
            *out.get_unchecked_mut(element) = sum;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
