//! `linear_forward`, BY ROWS: a product with a weight,
//! `out[r][o] = sum over k of input[r][k] * weight[o][k] + bias[o]`, eight rows to a thread.
//!
//! `weight` is `outputs` rows of `inputs` values, as `model.safetensors` holds it. An empty `bias` adds nothing:
//! that is the model's last product, whose weight is the token table.
//!
//! A thread takes ONE output for EIGHT rows: it reads a value of the weight once and multiplies it into eight
//! sums, one for each of its rows, whose values of the input it reads beside it (the same eight for every lane of
//! the warp). A warp then reads 32 values of the weight and 8 of the input for 256 products.
//!
//! THE SECOND FORM of this kernel, kept by its triple on a card (card run 63s of 25 Dec, the house's RTX 4090 held
//! alone: a gain of 18.10 % of the step). The first form gave each element of `out` to one thread. The 32 lanes of
//! a warp were 32 outputs of one row, so what a warp read of the weight at each `k` were 32 values `inputs` apart
//! for 32 products, and of the input one value for all its lanes (45.81 us a launch then, 21.11 now).
//! TWO OTHER FORMS WERE PUT BACK before it (card run 63e of 25 Dec): the first form's sum with its bounds asked
//! once a thread and four products a turn (ratio 1.001), and the same sum written by hand in PTX, eight products a
//! turn (1.002). They changed the kernel's instructions and not what a warp reads. Neither is kept in the tree
//! (they are in the row's history, commit 03f13fe03b). That the time lay in the reads is a reading of those
//! verdicts and of this form's gain, not a measure of the card's cache.
//!
//! THE SUM IS THE FIRST FORM'S: each element's own, taken in the order of `k`, in fp32, each product fused into
//! the sum. The same bits are stored: in card run 63s its turn of the triple left its parent's weights, byte for
//! byte. No atomic and no shared memory; one thread stores an element.
//! EDGES: a thread whose eight rows do not all end inside `out`, `input` and `weight` takes the first form's loop
//! for each of its rows that `out` holds, which reads zero beyond a slice: nothing is read beyond a slice either
//! way, and nothing beyond `out` is stored.
//!
//! The launch: one thread for each output of each eight rows: `ceil(rows / 8) * outputs` threads, `rows` the
//! rows of `out`. Parameters as PTX declares them (a slice is a start and a length): input, weight, bias, out,
//! inputs, outputs.
//!
//! Build: `build.sh` (the setting `ONEIRON_CUDA_RUST_HOME` names its toolchain; never the tree's cargo). The PTX it
//! writes is kept as `built/linear_forward.rust.sm_89.ptx`. Its plain CPU reference is `reference::linear_forward` of
//! the recipe `train-language-model-by-a-rust-step`.

use cuda_device::{cuda_module, device, kernel, thread, DisjointSlice};

/// The rows a thread takes. The host's list counts the same tiles (`FORWARD_ROWS`).
const ROWS: usize = 8;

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
        let thread = this_thread();
        let (inputs, outputs) = (inputs as usize, outputs as usize);
        if outputs == 0 {
            return;
        }
        let (tile, output) = (thread / outputs, thread % outputs);
        // The thread's rows are `first .. first + ROWS`, and its elements `first * outputs + output` and each
        // `outputs` further.
        let first = tile * ROWS;
        if first * outputs + output >= out.len() {
            return;
        }
        let (from, with) = (first * inputs, output * inputs);
        let added = at(bias, output);
        if (first + ROWS) * outputs <= out.len()
            && from + ROWS * inputs <= input.len()
            && with + inputs <= weight.len()
        {
            let (mut s0, mut s1, mut s2, mut s3) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            let (mut s4, mut s5, mut s6, mut s7) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            let mut k = 0;
            // SAFETY: the `ROWS` rows of `inputs` values from `from` end inside `input` and the `inputs` values
            // from `with` inside `weight` (held on the lines above), and `k` stays under `inputs`.
            unsafe {
                while k < inputs {
                    let w = *weight.get_unchecked(with + k);
                    s0 += *input.get_unchecked(from + k) * w;
                    s1 += *input.get_unchecked(from + inputs + k) * w;
                    s2 += *input.get_unchecked(from + 2 * inputs + k) * w;
                    s3 += *input.get_unchecked(from + 3 * inputs + k) * w;
                    s4 += *input.get_unchecked(from + 4 * inputs + k) * w;
                    s5 += *input.get_unchecked(from + 5 * inputs + k) * w;
                    s6 += *input.get_unchecked(from + 6 * inputs + k) * w;
                    s7 += *input.get_unchecked(from + 7 * inputs + k) * w;
                    k += 1;
                }
            }
            let element = first * outputs + output;
            // SAFETY: the thread's `ROWS` rows end inside `out` (held above) and `output` is under `outputs`, so
            // each element is below the length; it is this thread's alone (its row and its output).
            unsafe {
                *out.get_unchecked_mut(element) = s0 + added;
                *out.get_unchecked_mut(element + outputs) = s1 + added;
                *out.get_unchecked_mut(element + 2 * outputs) = s2 + added;
                *out.get_unchecked_mut(element + 3 * outputs) = s3 + added;
                *out.get_unchecked_mut(element + 4 * outputs) = s4 + added;
                *out.get_unchecked_mut(element + 5 * outputs) = s5 + added;
                *out.get_unchecked_mut(element + 6 * outputs) = s6 + added;
                *out.get_unchecked_mut(element + 7 * outputs) = s7 + added;
            }
        } else {
            // An edge: the first form's loop for each of the thread's rows that `out` holds.
            let mut down = 0;
            while down < ROWS {
                let row = first + down;
                let element = row * outputs + output;
                if element < out.len() {
                    let mut sum = 0.0f32;
                    let mut k = 0;
                    while k < inputs {
                        sum += at(input, row * inputs + k) * at(weight, with + k);
                        k += 1;
                    }
                    // SAFETY: `element` is below the length, and this thread alone stores it (its row and its
                    // output).
                    unsafe {
                        *out.get_unchecked_mut(element) = sum + added;
                    }
                }
                down += 1;
            }
        }
    }
}

/// Device code only: the tree's host is `leaves/leaf-cuda`, which loads the kept PTX.
fn main() {}
