//! `linear_backward_input`, ITS BOUNDS CHECKED ONCE: the gradient on what a product with a weight read,
//! `out[r][k] = sum over o of gradient[r][o] * weight[o][k]`.
//!
//! The sum is taken in the order of `o`, in fp32, each product fused into the sum. A thread asks ONCE, before its
//! sum, whether its row of the gradient and its column of the weight end inside their slices. When they do, the
//! sum reads them with no further question, four products a turn. When they do not, the thread takes a loop that
//! asks of every value and reads zero beyond a slice: nothing is read beyond a slice either way.
//!
//! THE SECOND FORM of this kernel, kept by its triple on a card (card run 63e of 25 Dec, the house's RTX 4090 held
//! alone: a gain of 2.92 % of the step). The first form asked of every value it read, some fifteen instructions
//! for one product where three do the work, in a launch that keeps the whole card at work (16.99 us a launch
//! then, 12.16 now). It stores the first form's bits.
//!
//! The launch: one thread an element of `out`. Parameters as PTX declares them (a slice is a start and a length):
//! gradient, weight, out, inputs, outputs.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/linear_backward_input.rust.sm_89.ptx`. Its plain CPU reference is
//! `reference::linear_backward_input` of the recipe `train-language-model-by-a-rust-step`.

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
    pub fn linear_backward_input(
        gradient: &[f32],
        weight: &[f32],
        mut out: DisjointSlice<f32>,
        inputs: u32,
        outputs: u32,
    ) {
        let element = this_thread();
        let (inputs, outputs) = (inputs as usize, outputs as usize);
        if inputs == 0 || element >= out.len() {
            return;
        }
        let (row, k) = (element / inputs, element % inputs);
        let from = row * outputs;
        let mut sum = 0.0f32;
        let mut output = 0;
        if from + outputs <= gradient.len() && outputs * inputs <= weight.len() {
            // SAFETY: the `outputs` values from `from` end inside `gradient`, and the weight's `outputs` rows of
            // `inputs` values end inside `weight` (held on the line above); `output` stays under `outputs` and
            // `k` is under `inputs`.
            unsafe {
                while output + 4 <= outputs {
                    sum += *gradient.get_unchecked(from + output)
                        * *weight.get_unchecked(output * inputs + k);
                    sum += *gradient.get_unchecked(from + output + 1)
                        * *weight.get_unchecked((output + 1) * inputs + k);
                    sum += *gradient.get_unchecked(from + output + 2)
                        * *weight.get_unchecked((output + 2) * inputs + k);
                    sum += *gradient.get_unchecked(from + output + 3)
                        * *weight.get_unchecked((output + 3) * inputs + k);
                    output += 4;
                }
                while output < outputs {
                    sum += *gradient.get_unchecked(from + output)
                        * *weight.get_unchecked(output * inputs + k);
                    output += 1;
                }
            }
        } else {
            while output < outputs {
                sum += at(gradient, from + output) * at(weight, output * inputs + k);
                output += 1;
            }
        }
        // SAFETY: `element` is below the length, and thread `element` alone stores it.
        unsafe {
            *out.get_unchecked_mut(element) = sum;
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
