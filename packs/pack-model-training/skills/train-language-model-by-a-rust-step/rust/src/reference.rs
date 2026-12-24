//! The plain CPU reference of every kernel of the step: the same numbers, computed the obvious way in fp32, one
//! function a kernel, each under its kernel's name. They are the oracle of the kernels kept in
//! `components/cuda-kernels` (the card proof compares each kept form with them) and what `--reference` runs the
//! step on. They are for proofs only and are never timed.
//!
//! Matrices lie row by row. `rows` is batch x context places, `width` the model's width; a weight is
//! `outputs` rows of `inputs` values, as `model.safetensors` holds it.

use crate::kernels::Kernel;

/// What LayerNorm adds to a row's variance before the root, as the oracle's library does.
pub const NORM_EPSILON: f32 = 1e-5;

/// One round of a 32-bit mixer (every step is a bijection of the 32 bits).
pub fn mix(word: u32) -> u32 {
    let word = (word ^ (word >> 16)).wrapping_mul(0x7feb_352d);
    let word = (word ^ (word >> 15)).wrapping_mul(0x846c_a68b);
    word ^ (word >> 16)
}

/// The key of one dropout mask: it follows from the run's seed, the step and the mask's place in the step alone.
pub fn dropout_key(seed: u64, step: u64, site: u32) -> u32 {
    let seed = mix(seed as u32 ^ mix((seed >> 32) as u32));
    let step = mix(seed.wrapping_add(step as u32) ^ mix((step >> 32) as u32));
    mix(step.wrapping_add(site))
}

/// The number in [0, 1) that a key gives element `index`: 24 bits, so that fp32 holds it exactly.
pub fn uniform(key: u32, index: u32) -> f32 {
    (mix(mix(index ^ key).wrapping_add(key)) >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// The error function, by its series `2/sqrt(pi) * exp(-x^2) * sum of 2^n x^(2n+1) / (1*3*..*(2n+1))`: every term
/// has one sign, so nothing cancels. Beyond 6 it is 1 to the last bit of fp64.
pub fn erf(x: f64) -> f64 {
    if x.abs() >= 6.0 {
        return x.signum();
    }
    let (mut term, mut sum, mut n) = (x, x, 0.0f64);
    while term.abs() > sum.abs() * 1e-17 {
        n += 1.0;
        term *= 2.0 * x * x / (2.0 * n + 1.0);
        sum += term;
    }
    2.0 / std::f64::consts::PI.sqrt() * (-x * x).exp() * sum
}

/// The share of a standard normal below `x`, and its density at `x`.
fn normal(x: f32) -> (f32, f32) {
    let x = f64::from(x);
    let below = 0.5 * (1.0 + erf(x / std::f64::consts::SQRT_2));
    let density = (-0.5 * x * x).exp() / (2.0 * std::f64::consts::PI).sqrt();
    (below as f32, density as f32)
}

/// The tokens each place of the batch reads and the token that follows it: window `b` starts at `starts[b]`.
pub fn take_windows(
    tokens: &[u32],
    starts: &[u32],
    read: &mut [u32],
    following: &mut [u32],
    context: usize,
) {
    for (place, (read, following)) in read.iter_mut().zip(following.iter_mut()).enumerate() {
        let from = starts[place / context] as usize + place % context;
        *read = tokens[from];
        *following = tokens[from + 1];
    }
}

/// `out[r] = tokens[read[r]] + places[r mod context]`.
pub fn embed_forward(
    read: &[u32],
    tokens: &[f32],
    places: &[f32],
    out: &mut [f32],
    width: usize,
    context: usize,
) {
    for (row, out) in out.chunks_exact_mut(width).enumerate() {
        let token = &tokens[read[row] as usize * width..][..width];
        let place = &places[(row % context) * width..][..width];
        for ((out, token), place) in out.iter_mut().zip(token).zip(place) {
            *out = token + place;
        }
    }
}

/// The gradient on the token table through the embedding: each row's gradient added to the entry the row read.
pub fn embed_backward_tokens(gradient: &[f32], read: &[u32], out: &mut [f32], width: usize) {
    out.fill(0.0);
    for (gradient, token) in gradient.chunks_exact(width).zip(read) {
        let entry = &mut out[*token as usize * width..][..width];
        for (entry, gradient) in entry.iter_mut().zip(gradient) {
            *entry += gradient;
        }
    }
}

/// The gradient on the place table: each row's gradient added to its place.
pub fn embed_backward_places(gradient: &[f32], out: &mut [f32], width: usize, context: usize) {
    out.fill(0.0);
    for (row, gradient) in gradient.chunks_exact(width).enumerate() {
        let entry = &mut out[(row % context) * width..][..width];
        for (entry, gradient) in entry.iter_mut().zip(gradient) {
            *entry += gradient;
        }
    }
}

/// Dropout with a seeded mask: element `i` is kept when `uniform(key, i) < keep` and is then scaled by `1 / keep`.
/// The mask is stored for the way back.
pub fn dropout_forward(input: &[f32], mask: &mut [f32], out: &mut [f32], key: u32, keep: f32) {
    for (index, ((input, mask), out)) in input.iter().zip(mask).zip(out).enumerate() {
        *mask = if uniform(key, index as u32) < keep {
            1.0 / keep
        } else {
            0.0
        };
        *out = input * *mask;
    }
}

pub fn multiply(left: &[f32], right: &[f32], out: &mut [f32]) {
    for ((left, right), out) in left.iter().zip(right).zip(out) {
        *out = left * right;
    }
}

pub fn add(left: &[f32], right: &[f32], out: &mut [f32]) {
    for ((left, right), out) in left.iter().zip(right).zip(out) {
        *out = left + right;
    }
}

/// LayerNorm of each row: `normed = (x - mean) * spread`, `spread = 1 / sqrt(variance + NORM_EPSILON)`,
/// `out = normed * gain + bias`. `normed` and `spread` are stored for the way back.
pub fn layer_norm_forward(
    input: &[f32],
    gain: &[f32],
    bias: &[f32],
    out: &mut [f32],
    normed: &mut [f32],
    spread: &mut [f32],
    width: usize,
) {
    for (row, input) in input.chunks_exact(width).enumerate() {
        let mut sum = 0.0f32;
        for value in input {
            sum += value;
        }
        let mean = sum / width as f32;
        let mut squares = 0.0f32;
        for value in input {
            squares += (value - mean) * (value - mean);
        }
        let by = 1.0 / (squares / width as f32 + NORM_EPSILON).sqrt();
        spread[row] = by;
        for (column, value) in input.iter().enumerate() {
            let centred = (value - mean) * by;
            normed[row * width + column] = centred;
            out[row * width + column] = centred * gain[column] + bias[column];
        }
    }
}

/// The gradient on LayerNorm's input: with `g = gradient * gain`,
/// `out = spread * (g - mean(g) - normed * mean(g * normed))`.
pub fn layer_norm_backward_input(
    gradient: &[f32],
    normed: &[f32],
    spread: &[f32],
    gain: &[f32],
    out: &mut [f32],
    width: usize,
) {
    for (row, out) in out.chunks_exact_mut(width).enumerate() {
        let gradient = &gradient[row * width..][..width];
        let normed = &normed[row * width..][..width];
        let (mut sum, mut along) = (0.0f32, 0.0f32);
        for column in 0..width {
            let scaled = gradient[column] * gain[column];
            sum += scaled;
            along += scaled * normed[column];
        }
        let (mean, along) = (sum / width as f32, along / width as f32);
        for column in 0..width {
            let scaled = gradient[column] * gain[column];
            out[column] = spread[row] * (scaled - mean - normed[column] * along);
        }
    }
}

/// The gradients on LayerNorm's gain and bias: over the rows, the sums of `gradient * normed` and of `gradient`.
pub fn layer_norm_backward_parameters(
    gradient: &[f32],
    normed: &[f32],
    gain_out: &mut [f32],
    bias_out: &mut [f32],
    width: usize,
) {
    gain_out.fill(0.0);
    bias_out.fill(0.0);
    for (gradient, normed) in gradient.chunks_exact(width).zip(normed.chunks_exact(width)) {
        for column in 0..width {
            gain_out[column] += gradient[column] * normed[column];
            bias_out[column] += gradient[column];
        }
    }
}

/// `out[r][o] = sum over k of input[r][k] * weight[o][k] + bias[o]`. An empty `bias` adds nothing.
pub fn linear_forward(
    input: &[f32],
    weight: &[f32],
    bias: &[f32],
    out: &mut [f32],
    inputs: usize,
    outputs: usize,
) {
    for (out, input) in out
        .chunks_exact_mut(outputs)
        .zip(input.chunks_exact(inputs))
    {
        for (output, out) in out.iter_mut().enumerate() {
            let mut sum = 0.0f32;
            for (value, weight) in input.iter().zip(&weight[output * inputs..][..inputs]) {
                sum += value * weight;
            }
            *out = sum + bias.get(output).copied().unwrap_or(0.0);
        }
    }
}

/// `out[r][k] = sum over o of gradient[r][o] * weight[o][k]`.
pub fn linear_backward_input(
    gradient: &[f32],
    weight: &[f32],
    out: &mut [f32],
    inputs: usize,
    outputs: usize,
) {
    out.fill(0.0);
    for (out, gradient) in out
        .chunks_exact_mut(inputs)
        .zip(gradient.chunks_exact(outputs))
    {
        for (gradient, weight) in gradient.iter().zip(weight.chunks_exact(inputs)) {
            for (out, weight) in out.iter_mut().zip(weight) {
                *out += gradient * weight;
            }
        }
    }
}

/// `out[o][k] = sum over r of gradient[r][o] * input[r][k]`.
pub fn linear_backward_weight(
    gradient: &[f32],
    input: &[f32],
    out: &mut [f32],
    inputs: usize,
    outputs: usize,
) {
    out.fill(0.0);
    for (gradient, input) in gradient
        .chunks_exact(outputs)
        .zip(input.chunks_exact(inputs))
    {
        for (gradient, out) in gradient.iter().zip(out.chunks_exact_mut(inputs)) {
            for (out, input) in out.iter_mut().zip(input) {
                *out += gradient * input;
            }
        }
    }
}

/// `out[o] = sum over r of gradient[r][o]`.
pub fn linear_backward_bias(gradient: &[f32], out: &mut [f32], outputs: usize) {
    out.fill(0.0);
    for gradient in gradient.chunks_exact(outputs) {
        for (out, gradient) in out.iter_mut().zip(gradient) {
            *out += gradient;
        }
    }
}

/// The attention weights of every head: place `t` of a window looks at the places `s <= t` of the same window.
/// `qkv` holds, for each row, the query, the key and the value, `width` values each, a head's share side by side.
/// `out[b][h][t][s]` is the softmax over `s <= t` of `query[t] . key[s] / sqrt(width / heads)`, and 0 for `s > t`.
pub fn attention_forward_weights(
    qkv: &[f32],
    out: &mut [f32],
    heads: usize,
    context: usize,
    width: usize,
) {
    let share = width / heads;
    let scale = 1.0 / (share as f32).sqrt();
    for (line, out) in out.chunks_exact_mut(context).enumerate() {
        let (window, head, place) = (
            line / (heads * context),
            line / context % heads,
            line % context,
        );
        let query = &qkv[(window * context + place) * 3 * width + head * share..][..share];
        let mut top = f32::MIN;
        for (seen, out) in out.iter_mut().enumerate().take(place + 1) {
            let key = &qkv[(window * context + seen) * 3 * width + width + head * share..][..share];
            let mut dot = 0.0f32;
            for (query, key) in query.iter().zip(key) {
                dot += query * key;
            }
            *out = dot * scale;
            top = top.max(*out);
        }
        let mut sum = 0.0f32;
        for out in out.iter_mut().take(place + 1) {
            *out = (*out - top).exp();
            sum += *out;
        }
        for (seen, out) in out.iter_mut().enumerate() {
            *out = if seen <= place { *out / sum } else { 0.0 };
        }
    }
}

/// What each place sees: `out[b][t][h share] = sum over s <= t of weights[b][h][t][s] * value[b][s][h share]`.
pub fn attention_forward_mix(
    weights: &[f32],
    qkv: &[f32],
    out: &mut [f32],
    heads: usize,
    context: usize,
    width: usize,
) {
    let share = width / heads;
    for (row, out) in out.chunks_exact_mut(width).enumerate() {
        let (window, place) = (row / context, row % context);
        for (column, out) in out.iter_mut().enumerate() {
            let line = ((window * heads + column / share) * context + place) * context;
            let mut sum = 0.0f32;
            for seen in 0..=place {
                sum += weights[line + seen]
                    * qkv[(window * context + seen) * 3 * width + 2 * width + column];
            }
            *out = sum;
        }
    }
}

/// The gradient on the weights the mix read: `out[b][h][t][s] = gradient[b][t][h share] . value[b][s][h share]` for
/// `s <= t`, and 0 for `s > t`.
pub fn attention_backward_weights(
    gradient: &[f32],
    qkv: &[f32],
    out: &mut [f32],
    heads: usize,
    context: usize,
    width: usize,
) {
    let share = width / heads;
    for (line, out) in out.chunks_exact_mut(context).enumerate() {
        let (window, head, place) = (
            line / (heads * context),
            line / context % heads,
            line % context,
        );
        let gradient = &gradient[(window * context + place) * width + head * share..][..share];
        for (seen, out) in out.iter_mut().enumerate() {
            let value =
                &qkv[(window * context + seen) * 3 * width + 2 * width + head * share..][..share];
            let mut dot = 0.0f32;
            if seen <= place {
                for (gradient, value) in gradient.iter().zip(value) {
                    dot += gradient * value;
                }
            }
            *out = dot;
        }
    }
}

/// The gradient through the softmax of one line of weights: `out = weights * (gradient - weights . gradient)`.
pub fn attention_backward_softmax(
    gradient: &[f32],
    weights: &[f32],
    out: &mut [f32],
    context: usize,
) {
    for ((out, gradient), weights) in out
        .chunks_exact_mut(context)
        .zip(gradient.chunks_exact(context))
        .zip(weights.chunks_exact(context))
    {
        let mut dot = 0.0f32;
        for (weight, gradient) in weights.iter().zip(gradient) {
            dot += weight * gradient;
        }
        for ((out, weight), gradient) in out.iter_mut().zip(weights).zip(gradient) {
            *out = weight * (gradient - dot);
        }
    }
}

/// The gradient on `qkv`. `scores_gradient` is the gradient on the scores before the softmax, `weights` the
/// weights the mix read, `gradient` the gradient on what each place saw. With `scale = 1 / sqrt(width / heads)`:
/// - on the query of place `t`: `scale * sum over s <= t of scores_gradient[b][h][t][s] * key[b][s]`;
/// - on the key of place `s`: `scale * sum over t >= s of scores_gradient[b][h][t][s] * query[b][t]`;
/// - on the value of place `s`: `sum over t >= s of weights[b][h][t][s] * gradient[b][t]`.
#[allow(clippy::too_many_arguments)]
pub fn attention_backward_qkv(
    scores_gradient: &[f32],
    weights: &[f32],
    gradient: &[f32],
    qkv: &[f32],
    out: &mut [f32],
    heads: usize,
    context: usize,
    width: usize,
) {
    let share = width / heads;
    let scale = 1.0 / (share as f32).sqrt();
    for (row, out) in out.chunks_exact_mut(3 * width).enumerate() {
        let (window, place) = (row / context, row % context);
        for (column, out) in out.iter_mut().enumerate() {
            let (part, column) = (column / width, column % width);
            let lines = (window * heads + column / share) * context;
            let mut sum = 0.0f32;
            match part {
                0 => {
                    for seen in 0..=place {
                        sum += scores_gradient[(lines + place) * context + seen]
                            * qkv[(window * context + seen) * 3 * width + width + column];
                    }
                    sum *= scale;
                }
                1 => {
                    for later in place..context {
                        sum += scores_gradient[(lines + later) * context + place]
                            * qkv[(window * context + later) * 3 * width + column];
                    }
                    sum *= scale;
                }
                _ => {
                    for later in place..context {
                        sum += weights[(lines + later) * context + place]
                            * gradient[(window * context + later) * width + column];
                    }
                }
            }
            *out = sum;
        }
    }
}

/// GELU: `x * P(X <= x)` for a standard normal `X`.
pub fn gelu_forward(input: &[f32], out: &mut [f32]) {
    for (input, out) in input.iter().zip(out) {
        *out = input * normal(*input).0;
    }
}

/// The gradient through GELU: `gradient * (P(X <= x) + x * density(x))`.
pub fn gelu_backward(gradient: &[f32], input: &[f32], out: &mut [f32]) {
    for ((gradient, input), out) in gradient.iter().zip(input).zip(out) {
        let (below, density) = normal(*input);
        *out = gradient * (below + input * density);
    }
}

/// The loss of each row, `ln(sum over v of exp(scores[r][v])) - scores[r][following[r]]`, and the gradient of the
/// MEAN of those losses on the scores: `(softmax(scores[r])[v] - (1 when v is following[r])) / rows`.
pub fn softmax_cross_entropy(
    scores: &[f32],
    following: &[u32],
    loss: &mut [f32],
    gradient: &mut [f32],
    vocabulary: usize,
) {
    let rows = loss.len() as f32;
    for (row, (scores, gradient)) in scores
        .chunks_exact(vocabulary)
        .zip(gradient.chunks_exact_mut(vocabulary))
        .enumerate()
    {
        let aim = following[row] as usize;
        let mut top = f32::MIN;
        for score in scores {
            top = top.max(*score);
        }
        let mut sum = 0.0f32;
        for score in scores {
            sum += (score - top).exp();
        }
        loss[row] = top + sum.ln() - scores[aim];
        for (entry, (score, gradient)) in scores.iter().zip(gradient.iter_mut()).enumerate() {
            let hit = if entry == aim { 1.0 } else { 0.0 };
            *gradient = ((score - top).exp() / sum - hit) / rows;
        }
    }
}

/// The three numbers of one AdamW step that follow from the rate and the step's count alone (`step` counts from
/// 1): what a parameter shrinks by (`1 - rate * decay`), the stride (`rate / (1 - beta_one^step)`) and the root
/// (`sqrt(1 - beta_two^step)`). The host computes them; the kernel is handed them.
pub fn adamw_numbers(rate: f64, beta_one: f64, beta_two: f64, decay: f64, step: u64) -> [f32; 3] {
    let count = step.min(i32::MAX as u64) as i32;
    [
        (1.0 - rate * decay) as f32,
        (rate / (1.0 - beta_one.powi(count))) as f32,
        (1.0 - beta_two.powi(count)).sqrt() as f32,
    ]
}

/// One AdamW step on every parameter, as the oracle's library takes it: the parameter shrinks, the two moments
/// move toward the gradient and its square, and the parameter steps by
/// `stride * first / (sqrt(second) / root + epsilon)`.
#[allow(clippy::too_many_arguments)]
pub fn adamw_step(
    parameters: &mut [f32],
    gradients: &[f32],
    first: &mut [f32],
    second: &mut [f32],
    shrink: f32,
    beta_one: f32,
    beta_two: f32,
    stride: f32,
    root: f32,
    epsilon: f32,
) {
    for (((parameter, gradient), first), second) in
        parameters.iter_mut().zip(gradients).zip(first).zip(second)
    {
        *first += (gradient - *first) * (1.0 - beta_one);
        *second = *second * beta_two + gradient * gradient * (1.0 - beta_two);
        *parameter = *parameter * shrink - stride * *first / (second.sqrt() / root + epsilon);
    }
}

/// One argument of a launch on the host: a copy of the slice it names, or a number.
#[derive(Debug, Clone, PartialEq)]
pub enum Taken {
    Floats(Vec<f32>),
    Words(Vec<u32>),
    U32(u32),
    F32(f32),
}

/// Runs one kernel's reference on the arguments of a launch, in the order of the kernel's parameters. What the
/// kernel stores is stored into the arguments. Arguments that are not the kernel's are refused.
pub fn launch(kernel: Kernel, arguments: &mut [Taken]) -> Result<(), String> {
    use Taken::{F32, Floats, U32, Words};
    let size = |number: &u32| *number as usize;
    match (kernel, arguments) {
        (
            Kernel::TakeWindows,
            [
                Words(tokens),
                Words(starts),
                Words(read),
                Words(following),
                U32(context),
            ],
        ) => {
            take_windows(tokens, starts, read, following, size(context));
        }
        (
            Kernel::EmbedForward,
            [
                Words(read),
                Floats(tokens),
                Floats(places),
                Floats(out),
                U32(width),
                U32(context),
            ],
        ) => embed_forward(read, tokens, places, out, size(width), size(context)),
        (Kernel::EmbedBackwardTokens, [Floats(gradient), Words(read), Floats(out), U32(width)]) => {
            embed_backward_tokens(gradient, read, out, size(width));
        }
        (
            Kernel::EmbedBackwardPlaces,
            [Floats(gradient), Floats(out), U32(width), U32(context)],
        ) => {
            embed_backward_places(gradient, out, size(width), size(context));
        }
        (
            Kernel::DropoutForward,
            [
                Floats(input),
                Floats(mask),
                Floats(out),
                U32(key),
                F32(keep),
            ],
        ) => {
            dropout_forward(input, mask, out, *key, *keep);
        }
        (Kernel::Multiply, [Floats(left), Floats(right), Floats(out)]) => {
            multiply(left, right, out)
        }
        (Kernel::Add, [Floats(left), Floats(right), Floats(out)]) => add(left, right, out),
        (
            Kernel::LayerNormForward,
            [
                Floats(input),
                Floats(gain),
                Floats(bias),
                Floats(out),
                Floats(normed),
                Floats(spread),
                U32(width),
            ],
        ) => layer_norm_forward(input, gain, bias, out, normed, spread, size(width)),
        (
            Kernel::LayerNormBackwardInput,
            [
                Floats(gradient),
                Floats(normed),
                Floats(spread),
                Floats(gain),
                Floats(out),
                U32(width),
            ],
        ) => layer_norm_backward_input(gradient, normed, spread, gain, out, size(width)),
        (
            Kernel::LayerNormBackwardParameters,
            [
                Floats(gradient),
                Floats(normed),
                Floats(gain_out),
                Floats(bias_out),
                U32(width),
            ],
        ) => layer_norm_backward_parameters(gradient, normed, gain_out, bias_out, size(width)),
        (
            Kernel::LinearForward,
            [
                Floats(input),
                Floats(weight),
                Floats(bias),
                Floats(out),
                U32(inputs),
                U32(outputs),
            ],
        ) => linear_forward(input, weight, bias, out, size(inputs), size(outputs)),
        (
            Kernel::LinearBackwardInput,
            [
                Floats(gradient),
                Floats(weight),
                Floats(out),
                U32(inputs),
                U32(outputs),
            ],
        ) => linear_backward_input(gradient, weight, out, size(inputs), size(outputs)),
        (
            Kernel::LinearBackwardWeight,
            [
                Floats(gradient),
                Floats(input),
                Floats(out),
                U32(inputs),
                U32(outputs),
            ],
        ) => linear_backward_weight(gradient, input, out, size(inputs), size(outputs)),
        (Kernel::LinearBackwardBias, [Floats(gradient), Floats(out), U32(outputs)]) => {
            linear_backward_bias(gradient, out, size(outputs));
        }
        (
            Kernel::AttentionForwardWeights,
            [
                Floats(qkv),
                Floats(out),
                U32(heads),
                U32(context),
                U32(width),
            ],
        ) => attention_forward_weights(qkv, out, size(heads), size(context), size(width)),
        (
            Kernel::AttentionForwardMix,
            [
                Floats(weights),
                Floats(qkv),
                Floats(out),
                U32(heads),
                U32(context),
                U32(width),
            ],
        ) => attention_forward_mix(weights, qkv, out, size(heads), size(context), size(width)),
        (
            Kernel::AttentionBackwardWeights,
            [
                Floats(gradient),
                Floats(qkv),
                Floats(out),
                U32(heads),
                U32(context),
                U32(width),
            ],
        ) => {
            attention_backward_weights(gradient, qkv, out, size(heads), size(context), size(width))
        }
        (
            Kernel::AttentionBackwardSoftmax,
            [Floats(gradient), Floats(weights), Floats(out), U32(context)],
        ) => attention_backward_softmax(gradient, weights, out, size(context)),
        (
            Kernel::AttentionBackwardQkv,
            [
                Floats(scores_gradient),
                Floats(weights),
                Floats(gradient),
                Floats(qkv),
                Floats(out),
                U32(heads),
                U32(context),
                U32(width),
            ],
        ) => attention_backward_qkv(
            scores_gradient,
            weights,
            gradient,
            qkv,
            out,
            size(heads),
            size(context),
            size(width),
        ),
        (Kernel::GeluForward, [Floats(input), Floats(out)]) => gelu_forward(input, out),
        (Kernel::GeluBackward, [Floats(gradient), Floats(input), Floats(out)]) => {
            gelu_backward(gradient, input, out);
        }
        (
            Kernel::SoftmaxCrossEntropy,
            [
                Floats(scores),
                Words(following),
                Floats(loss),
                Floats(gradient),
                U32(vocabulary),
            ],
        ) => softmax_cross_entropy(scores, following, loss, gradient, size(vocabulary)),
        (
            Kernel::AdamwStep,
            [
                Floats(parameters),
                Floats(gradients),
                Floats(first),
                Floats(second),
                F32(shrink),
                F32(beta_one),
                F32(beta_two),
                F32(stride),
                F32(root),
                F32(epsilon),
            ],
        ) => adamw_step(
            parameters, gradients, first, second, *shrink, *beta_one, *beta_two, *stride, *root,
            *epsilon,
        ),
        (kernel, _) => return Err(format!("the arguments are not those of {}", kernel.name())),
    }
    Ok(())
}
