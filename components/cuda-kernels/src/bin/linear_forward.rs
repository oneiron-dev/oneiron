//! `linear_forward`: a product with a weight, `out[r][o] = sum over k of input[r][k] * weight[o][k] + bias[o]`.
//!
//! `weight` is `outputs` rows of `inputs` values, as `model.safetensors` holds it. An empty `bias` adds nothing:
//! that is the model's last product, whose weight is the token table. The sum is taken in the order of `k`, in
//! fp32. The launch: one thread an element of `out`. Parameters as PTX declares them (a slice is a start and a
//! length): input, weight, bias, out, inputs, outputs.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/linear_forward.rust.sm_89.ptx`. Its plain CPU reference is `reference::linear_forward` of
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

#[cuda_module]
mod kernels {
    use super::*;

    #[kernel]
    pub fn linear_forward(
        input: &[f32],
        weight: &[f32],
        bias: &[f32],
        mut out: DisjointSlice<f32>,
        inputs: u32,
        outputs: u32,
    ) {
        let element = this_thread();
        let (inputs, outputs) = (inputs as usize, outputs as usize);
        if outputs == 0 || element >= out.len() {
            return;
        }
        let (row, output) = (element / outputs, element % outputs);
        let mut sum = 0.0f32;
        let mut k = 0;
        while k < inputs {
            sum += at(input, row * inputs + k) * at(weight, output * inputs + k);
            k += 1;
        }
        // SAFETY: `element` is below the length, and thread `element` alone stores it.
        unsafe {
            *out.get_unchecked_mut(element) = sum + at(bias, output);
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
