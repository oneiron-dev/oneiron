//! `embed_backward_places`: the gradient on the place table through the embedding.
//!
//! `out[t]` is the sum of `gradient[r]` over the rows `r` at place `t` of their window (`r mod context == t`),
//! taken in the order of the rows. The launch: one thread an element of the table's gradient. Parameters as PTX
//! declares them (a slice is a start and a length): gradient, out, width, context.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/embed_backward_places.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::embed_backward_places` of the recipe `train-language-model-by-a-rust-step`.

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
    pub fn embed_backward_places(
        gradient: &[f32],
        mut out: DisjointSlice<f32>,
        width: u32,
        context: u32,
    ) {
        let element = this_thread();
        let (width, context) = (width as usize, context as usize);
        if width == 0 || context == 0 || element >= out.len() {
            return;
        }
        let (place, column) = (element / width, element % width);
        let rows = gradient.len() / width;
        let mut sum = 0.0f32;
        let mut row = place;
        while row < rows {
            sum += at(gradient, row * width + column);
            row += context;
        }
        // SAFETY: `element` is below the length, and thread `element` alone stores it.
        unsafe {
            *out.get_unchecked_mut(element) = sum;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
