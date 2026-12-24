//! `embed_forward`: `out[r] = tokens[read[r]] + places[r mod context]`, the row a place starts from.
//!
//! `tokens` is the token table (vocabulary rows of `width`), `places` the place table (`context` rows of `width`),
//! `read[r]` the token row `r` reads. The launch: one thread an element of `out`. Parameters as PTX declares them
//! (a slice is a start and a length): read, tokens, places, out, width, context.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/embed_forward.rust.sm_89.ptx`. Its plain CPU reference is `reference::embed_forward` of the
//! recipe `train-language-model-by-a-rust-step`.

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

/// The word at `index`, or zero beyond the slice.
#[device]
fn word(words: &[u32], index: usize) -> u32 {
    match words.get(index) {
        Some(word) => *word,
        None => 0,
    }
}

#[cuda_module]
mod kernels {
    use super::*;

    #[kernel]
    pub fn embed_forward(
        read: &[u32],
        tokens: &[f32],
        places: &[f32],
        mut out: DisjointSlice<f32>,
        width: u32,
        context: u32,
    ) {
        let element = this_thread();
        let (width, context) = (width as usize, context as usize);
        if width == 0 || context == 0 || element >= out.len() {
            return;
        }
        let (row, column) = (element / width, element % width);
        let token = at(tokens, word(read, row) as usize * width + column);
        let place = at(places, (row % context) * width + column);
        // SAFETY: `element` is below the length, and thread `element` alone stores it.
        unsafe {
            *out.get_unchecked_mut(element) = token + place;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
