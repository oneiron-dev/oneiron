//! `take_windows`: the tokens each place of a batch reads, and the token that follows each.
//!
//! `tokens` is the training part, `starts[b]` the token window `b` starts at. Place `p` of the batch (window
//! `p / context`, place `p mod context` of it) reads `tokens[start + place]`; what follows it is the next token.
//! The launch: one thread a place. Parameters as PTX declares them (a slice is a start and a length): tokens,
//! starts, read, following, context.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/take_windows.rust.sm_89.ptx`. Its plain CPU reference is `reference::take_windows` of the
//! recipe `train-language-model-by-a-rust-step`.

use cuda_device::{cuda_module, device, kernel, thread, DisjointSlice};

/// This thread's number in the launch: blocks along x.
#[device]
fn this_thread() -> usize {
    thread::blockIdx_x() as usize * thread::blockDim_x() as usize + thread::threadIdx_x() as usize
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
    pub fn take_windows(
        tokens: &[u32],
        starts: &[u32],
        mut read: DisjointSlice<u32>,
        mut following: DisjointSlice<u32>,
        context: u32,
    ) {
        let place = this_thread();
        let context = context as usize;
        if context == 0 || place >= read.len() || place >= following.len() {
            return;
        }
        let from = word(starts, place / context) as usize + place % context;
        // SAFETY: `place` is below both lengths, and thread `place` alone stores element `place` of each.
        unsafe {
            *read.get_unchecked_mut(place) = word(tokens, from);
            *following.get_unchecked_mut(place) = word(tokens, from + 1);
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
