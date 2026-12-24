//! `dropout_forward`: dropout with a seeded mask that the kernel makes.
//!
//! Element `i` is kept when the number in [0, 1) that `key` gives it is below `keep`, and is then scaled by
//! `1 / keep`; the others become zero. The number is 24 bits of a 32-bit mixer over `i` and `key`, so the mask
//! follows from the key alone: the host makes the key from the run's seed, the step and the mask's place in the
//! step, and no random state lives on the card. `mask` (0 or `1 / keep`) is stored for the way back, which is the
//! kernel `multiply`. The launch: one thread an element. Parameters as PTX declares them (a slice is a start and
//! a length): input, mask, out, key, keep.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/dropout_forward.rust.sm_89.ptx`. Its plain CPU reference is `reference::dropout_forward` of
//! the recipe `train-language-model-by-a-rust-step`.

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

/// One round of a 32-bit mixer (every step is a bijection of the 32 bits).
#[device]
fn mix(word: u32) -> u32 {
    let word = (word ^ (word >> 16)).wrapping_mul(0x7feb_352d);
    let word = (word ^ (word >> 15)).wrapping_mul(0x846c_a68b);
    word ^ (word >> 16)
}

/// The number in [0, 1) that a key gives element `index`: 24 bits, so that fp32 holds it exactly.
#[device]
fn uniform(key: u32, index: u32) -> f32 {
    (mix(mix(index ^ key).wrapping_add(key)) >> 8) as f32 * (1.0 / 16_777_216.0)
}

#[cuda_module]
mod kernels {
    use super::*;

    #[kernel]
    pub fn dropout_forward(
        input: &[f32],
        mut mask: DisjointSlice<f32>,
        mut out: DisjointSlice<f32>,
        key: u32,
        keep: f32,
    ) {
        let element = this_thread();
        if element >= mask.len() || element >= out.len() {
            return;
        }
        let kept = if uniform(key, element as u32) < keep {
            1.0 / keep
        } else {
            0.0
        };
        // SAFETY: `element` is below both lengths, and thread `element` alone stores element `element` of each.
        unsafe {
            *mask.get_unchecked_mut(element) = kept;
            *out.get_unchecked_mut(element) = at(input, element) * kept;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
