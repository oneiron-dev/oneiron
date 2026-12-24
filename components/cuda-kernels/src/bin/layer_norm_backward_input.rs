//! `layer_norm_backward_input`: the gradient on LayerNorm's input.
//!
//! With `g = gradient * gain`, `out = spread * (g - mean(g) - normed * mean(g * normed))`, the means over the row's
//! `width` values; `normed` and `spread` are what the forward pass stored. The launch: one thread a row, which
//! stores the row's `width` values. Parameters as PTX declares them (a slice is a start and a length): gradient,
//! normed, spread, gain, out, width.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/layer_norm_backward_input.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::layer_norm_backward_input` of the recipe `train-language-model-by-a-rust-step`.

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
    pub fn layer_norm_backward_input(
        gradient: &[f32],
        normed: &[f32],
        spread: &[f32],
        gain: &[f32],
        mut out: DisjointSlice<f32>,
        width: u32,
    ) {
        let row = this_thread();
        let width = width as usize;
        let first = row * width;
        if width == 0 || first + width > out.len() {
            return;
        }
        let mut sum = 0.0f32;
        let mut along = 0.0f32;
        let mut column = 0;
        while column < width {
            let scaled = at(gradient, first + column) * at(gain, column);
            sum += scaled;
            along += scaled * at(normed, first + column);
            column += 1;
        }
        let mean = sum / width as f32;
        let along = along / width as f32;
        let by = at(spread, row);
        column = 0;
        while column < width {
            let scaled = at(gradient, first + column) * at(gain, column);
            // SAFETY: the row's last element is below the length (held above), and the elements of row `row` are
            // stored by thread `row` alone.
            unsafe {
                *out.get_unchecked_mut(first + column) =
                    by * (scaled - mean - at(normed, first + column) * along);
            }
            column += 1;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
