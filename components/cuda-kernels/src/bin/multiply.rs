//! `multiply`: `out[i] = left[i] * right[i]`: the way back through a dropout (the gradient times the mask the forward
//! pass stored).
//!
//! The launch: one thread an element. Parameters as PTX declares them (a slice is a start and a length): left,
//! right, out.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/multiply.rust.sm_89.ptx`. Its plain CPU reference is `reference::multiply` of the recipe
//! `train-language-model-by-a-rust-step`.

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
    pub fn multiply(left: &[f32], right: &[f32], mut out: DisjointSlice<f32>) {
        let element = this_thread();
        if element >= out.len() {
            return;
        }
        // SAFETY: `element` is below the length, and thread `element` alone stores it.
        unsafe {
            *out.get_unchecked_mut(element) = at(left, element) * at(right, element);
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
