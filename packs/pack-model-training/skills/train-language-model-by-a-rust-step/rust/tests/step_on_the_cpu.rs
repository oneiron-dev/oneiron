//! The CPU side of the recipe: what holds with no card and no network. The plain CPU reference of every kernel
//! against a plain formula (the forward kernels) and against finite differences (the backward ones), the step as a
//! list of small kernels, the kept built kernels, the reference step on the tiny settings, and the result's form.
//! The kernels themselves against these references, on a card, are `proof/on_a_card.sh`.

use std::path::{Path, PathBuf};

use leaf_cuda::{Arch, Module};
use rust_step::kernels::{Direction, FORWARD_ROWS, Kernel, Remade};
use rust_step::on_cpu::Memory;
use rust_step::plan::{Layout, Moments, Plan, Sizes};
use rust_step::planted::{self, Stream};
use rust_step::reference::{self, Taken};
use rust_step::settings::Settings;
use rust_step::{data, profile, result, run};

/// The recipe's folder, and the tree's root.
fn recipe() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn tree() -> PathBuf {
    recipe().join("../../../..")
}

fn tiny() -> Settings {
    let text =
        std::fs::read_to_string(recipe().join("settings/tiny.json")).expect("the tiny settings");
    Settings::read(&text).expect("the tiny settings read")
}

const MOMENTS: Moments = Moments {
    beta_one: 0.9,
    beta_two: 0.95,
    epsilon: 1e-8,
};

/// Holds what a reference stored against a plain formula's numbers.
fn close(what: &str, stored: &[f32], plain: &[f64], tolerance: f64) {
    assert_eq!(stored.len(), plain.len(), "{what}");
    for (at, (stored, plain)) in stored.iter().zip(plain).enumerate() {
        assert!(
            (f64::from(*stored) - plain).abs() <= tolerance,
            "{what}, element {at}: {stored} against {plain}"
        );
    }
}

/// The kernels that run that way.
fn running(way: Direction) -> Vec<Kernel> {
    Kernel::ALL
        .into_iter()
        .filter(|kernel| kernel.directions().contains(&way))
        .collect()
}

#[test]
fn each_kernels_cpu_reference_forward_matches_a_plain_formula_on_planted_inputs() {
    let mut held = Vec::new();

    // take_windows: token i is 100 + i, two windows of 4 that start at 3 and at 21.
    let tokens: Vec<u32> = (0..40).map(|token| 100 + token).collect();
    let (mut read, mut following) = (vec![0; 8], vec![0; 8]);
    reference::take_windows(&tokens, &[3, 21], &mut read, &mut following, 4);
    assert_eq!(read, [103, 104, 105, 106, 121, 122, 123, 124]);
    assert_eq!(following, [104, 105, 106, 107, 122, 123, 124, 125]);
    held.push(Kernel::TakeWindows);

    // embed_forward: entry v of the token table is 10 v + c, place t of the place table is (t + 1) / 2 + c / 8.
    let (width, context) = (3, 2);
    let table: Vec<f32> = (0..5 * width)
        .map(|at| (at / width * 10 + at % width) as f32)
        .collect();
    let places: Vec<f32> = (0..context * width)
        .map(|at| (at / width + 1) as f32 * 0.5 + (at % width) as f32 * 0.125)
        .collect();
    let read = [4u32, 0, 2, 2];
    let mut out = vec![0.0; 4 * width];
    reference::embed_forward(&read, &table, &places, &mut out, width, context);
    let plain: Vec<f64> = (0..4 * width)
        .map(|at| {
            let (row, column) = (at / width, at % width);
            f64::from(read[row]) * 10.0
                + column as f64
                + (row % context + 1) as f64 * 0.5
                + column as f64 * 0.125
        })
        .collect();
    close("embed_forward", &out, &plain, 0.0);
    held.push(Kernel::EmbedForward);

    // dropout_forward: an element is kept when its number of the key is under `keep`, and is then scaled by
    // 1 / keep; about `keep` of them are kept; the mask follows from the key alone; keeping all changes nothing.
    let input = Stream::new(1).floats(4096, -1.0, 1.0);
    let (key, keep) = (reference::dropout_key(58, 7, 2), 0.75f32);
    let (mut mask, mut out) = (vec![f32::NAN; 4096], vec![f32::NAN; 4096]);
    reference::dropout_forward(&input, &mut mask, &mut out, key, keep);
    for (at, ((input, mask), out)) in input.iter().zip(&mask).zip(&out).enumerate() {
        let kept = reference::uniform(key, at as u32) < keep;
        assert_eq!(
            *mask,
            if kept { 1.0 / keep } else { 0.0 },
            "the mask's element {at}"
        );
        assert_eq!(*out, input * mask, "the output's element {at}");
    }
    let kept = mask.iter().filter(|mask| **mask != 0.0).count() as f64 / 4096.0;
    assert!(
        (kept - 0.75).abs() < 0.03,
        "{kept} of the elements were kept, not about 0.75"
    );
    let (mut again, mut other) = (vec![0.0; 4096], vec![0.0; 4096]);
    reference::dropout_forward(&input, &mut again, &mut out, key, keep);
    reference::dropout_forward(
        &input,
        &mut other,
        &mut out,
        reference::dropout_key(58, 8, 2),
        keep,
    );
    assert_eq!(mask, again, "the same key gives the same mask");
    assert_ne!(mask, other, "another step gives another mask");
    assert_ne!(
        reference::dropout_key(58, 7, 2),
        reference::dropout_key(58, 7, 3)
    );
    assert_ne!(
        reference::dropout_key(58, 7, 2),
        reference::dropout_key(59, 7, 2)
    );
    reference::dropout_forward(&input, &mut mask, &mut out, key, 1.0);
    assert!(mask.iter().all(|mask| *mask == 1.0) && out == input);
    held.push(Kernel::DropoutForward);

    // add.
    let (left, right) = (
        Stream::new(2).floats(9, -1.0, 1.0),
        Stream::new(3).floats(9, -1.0, 1.0),
    );
    let mut out = vec![0.0; 9];
    reference::add(&left, &right, &mut out);
    let plain: Vec<f64> = left
        .iter()
        .zip(&right)
        .map(|(left, right)| f64::from(*left) + f64::from(*right))
        .collect();
    close("add", &out, &plain, 1e-7);
    held.push(Kernel::Add);

    // layer_norm_forward: the row 1..5 has mean 3 and variance 2.
    let width = 5;
    let input = [1.0f32, 2.0, 3.0, 4.0, 5.0, -2.0, 0.0, 0.0, 0.0, 2.0];
    let (gain, bias) = (
        [1.0f32, 0.5, 2.0, -1.0, 0.25],
        [0.0f32, 1.0, -1.0, 0.5, 2.0],
    );
    let (mut out, mut normed, mut spread) = (vec![0.0; 10], vec![0.0; 10], vec![0.0; 2]);
    reference::layer_norm_forward(
        &input,
        &gain,
        &bias,
        &mut out,
        &mut normed,
        &mut spread,
        width,
    );
    let (mut plain_out, mut plain_normed, mut plain_spread) = (Vec::new(), Vec::new(), Vec::new());
    for (mean, variance, row) in [(3.0f64, 2.0f64, &input[..5]), (0.0, 1.6, &input[5..])] {
        let by = 1.0 / (variance + 1e-5).sqrt();
        plain_spread.push(by);
        for (column, value) in row.iter().enumerate() {
            plain_normed.push((f64::from(*value) - mean) * by);
            plain_out.push(
                (f64::from(*value) - mean) * by * f64::from(gain[column]) + f64::from(bias[column]),
            );
        }
    }
    close("layer_norm_forward", &out, &plain_out, 1e-6);
    close("layer_norm_forward's normed", &normed, &plain_normed, 1e-6);
    close("layer_norm_forward's spread", &spread, &plain_spread, 1e-6);
    held.push(Kernel::LayerNormForward);

    // linear_forward: a weight of three rows of two, with its bias and with none.
    let (input, weight) = ([1.0f32, 1.0, 2.0, -1.0], [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0]);
    let mut out = vec![0.0; 6];
    reference::linear_forward(&input, &weight, &[0.5, -0.5, 0.0], &mut out, 2, 3);
    assert_eq!(out, [3.5, 6.5, 11.0, 0.5, 1.5, 4.0]);
    reference::linear_forward(&input, &weight, &[], &mut out, 2, 3);
    assert_eq!(out, [3.0, 7.0, 11.0, 0.0, 2.0, 4.0]);
    held.push(Kernel::LinearForward);

    // attention_forward_weights: two windows of three places, two heads of two values. In head 0 the query of place
    // t is (a sqrt(2), 0) and the key of place s is (ln(s + 1), 0): the score is a ln(s + 1), so the weight of s is
    // (s + 1)^a over the sum of (u + 1)^a for u <= t. In head 1 every key is zero: each place up to t weighs the same.
    let (heads, context, width) = (2, 3, 4);
    let powers = [[1.0f64, 2.0, 0.5], [-1.0, 0.0, 3.0]];
    let mut qkv = Stream::new(4).floats(2 * context * 3 * width, -1.0, 1.0);
    for (row, parts) in qkv.chunks_exact_mut(3 * width).enumerate() {
        let (window, place) = (row / context, row % context);
        parts[..2].copy_from_slice(&[(powers[window][place] * 2f64.sqrt()) as f32, 0.0]);
        parts[width..2 * width].copy_from_slice(&[((place + 1) as f32).ln(), 0.0, 0.0, 0.0]);
    }
    let mut weights = vec![f32::NAN; 2 * heads * context * context];
    reference::attention_forward_weights(&qkv, &mut weights, heads, context, width);
    let mut plain = Vec::new();
    for window in 0..2 {
        for head in 0..heads {
            for place in 0..context {
                let power = if head == 0 {
                    powers[window][place]
                } else {
                    0.0
                };
                let sum: f64 = (0..=place)
                    .map(|seen| ((seen + 1) as f64).powf(power))
                    .sum();
                plain.extend((0..context).map(|seen| {
                    if seen <= place {
                        ((seen + 1) as f64).powf(power) / sum
                    } else {
                        0.0
                    }
                }));
            }
        }
    }
    close("attention_forward_weights", &weights, &plain, 1e-6);
    held.push(Kernel::AttentionForwardWeights);

    // attention_forward_mix: every index written out. The weights beyond a place's own are planted too, and are
    // not read.
    let weights = Stream::new(5).floats(2 * heads * context * context, 0.0, 1.0);
    let mut out = vec![f32::NAN; 2 * context * width];
    reference::attention_forward_mix(&weights, &qkv, &mut out, heads, context, width);
    let share = width / heads;
    let mut plain = vec![0.0f64; out.len()];
    for window in 0..2 {
        for place in 0..context {
            for head in 0..heads {
                for column in 0..share {
                    for seen in 0..=place {
                        let weight =
                            weights[((window * heads + head) * context + place) * context + seen];
                        let value = qkv[(window * context + seen) * 3 * width
                            + 2 * width
                            + head * share
                            + column];
                        plain[(window * context + place) * width + head * share + column] +=
                            f64::from(weight) * f64::from(value);
                    }
                }
            }
        }
    }
    close("attention_forward_mix", &out, &plain, 1e-6);
    held.push(Kernel::AttentionForwardMix);

    // gelu_forward: x P(X <= x), by its values.
    let input = [-3.0f32, -1.0, -0.5, 0.0, 0.5, 1.0, 2.0, 3.0];
    let plain = [
        -0.00404969409489031,
        -0.15865525393145707,
        -0.15426876936299344,
        0.0,
        0.34573123063700656,
        0.8413447460685429,
        1.9544997361036416,
        2.99595030590511,
    ];
    let mut out = vec![0.0; 8];
    reference::gelu_forward(&input, &mut out);
    close("gelu_forward", &out, &plain, 1e-6);
    held.push(Kernel::GeluForward);

    // softmax_cross_entropy, its loss: the score of entry v is a ln(v + 1), so the loss of a row that should name
    // entry t is ln(sum of (u + 1)^a) - a ln(t + 1): ln(28 / 4), ln(7), ln(140).
    let vocabulary = 7;
    let scores: Vec<f32> = [1.0f32, 0.0, 2.0]
        .iter()
        .flat_map(|power| (0..vocabulary).map(move |entry| power * ((entry + 1) as f32).ln()))
        .collect();
    let (mut loss, mut gradient) = (vec![0.0; 3], vec![0.0; 3 * vocabulary]);
    reference::softmax_cross_entropy(&scores, &[3, 6, 0], &mut loss, &mut gradient, vocabulary);
    close(
        "softmax_cross_entropy",
        &loss,
        &[7f64.ln(), 7f64.ln(), 140f64.ln()],
        1e-5,
    );
    held.push(Kernel::SoftmaxCrossEntropy);

    // adamw_step: the step written out, on a parameter with no moments yet and on one with moments. The first
    // step of a parameter moves it by the rate against its gradient's sign, after it shrank.
    let (rate, beta_one, beta_two, decay, epsilon) = (0.1f64, 0.9f64, 0.95f64, 0.01f64, 1e-8f64);
    let [shrink, stride, root] = reference::adamw_numbers(rate, beta_one, beta_two, decay, 1);
    close(
        "adamw_numbers",
        &[shrink, stride, root],
        &[0.999, 1.0, 0.05f64.sqrt()],
        1e-7,
    );
    let later = reference::adamw_numbers(rate, beta_one, beta_two, decay, 2);
    close(
        "adamw_numbers",
        &later,
        &[0.999, 0.1 / (1.0 - 0.81), (1.0 - 0.9025f64).sqrt()],
        1e-6,
    );
    let (mut parameters, gradients) = ([1.0f32, -2.0], [0.5f32, -0.25]);
    let (mut first, mut second) = ([0.0f32, 0.1], [0.0f32, 0.04]);
    let mut plain = [Vec::new(), Vec::new(), Vec::new()];
    for at in 0..2 {
        let gradient = f64::from(gradients[at]);
        let moved = f64::from(first[at]) + (gradient - f64::from(first[at])) * (1.0 - beta_one);
        let squared = f64::from(second[at]) * beta_two + gradient * gradient * (1.0 - beta_two);
        plain[0].push(
            f64::from(parameters[at]) * 0.999
                - 1.0 * moved / (squared.sqrt() / 0.05f64.sqrt() + epsilon),
        );
        plain[1].push(moved);
        plain[2].push(squared);
    }
    reference::adamw_step(
        &mut parameters,
        &gradients,
        &mut first,
        &mut second,
        shrink,
        beta_one as f32,
        beta_two as f32,
        stride,
        root,
        epsilon as f32,
    );
    close("adamw_step", &parameters, &plain[0], 1e-6);
    close("adamw_step's first moment", &first, &plain[1], 1e-7);
    close("adamw_step's second moment", &second, &plain[2], 1e-7);
    assert!((parameters[0] - 0.899).abs() < 1e-6, "{}", parameters[0]);
    held.push(Kernel::AdamwStep);

    assert_eq!(
        held,
        running(Direction::Forward),
        "every forward kernel was held to its formula"
    );
}

/// How far a finite difference steps, and how far a gradient may lie from the finite difference.
///
/// THE TOLERANCE, with its reason: 2e-3, absolute, on each element of a gradient. The slope is taken as
/// `(L(x + h) - L(x - h)) / 2h` with h = 1/64, where L is a planted weighted sum of what the forward reference
/// stores, summed in fp64. Two things move it from the true slope. (1) The step: `h^2 / 6` times the third
/// derivative, 4e-5 times a number that the planted cases keep under 10 (inputs within [-1, 1], and no row whose
/// variance is near nothing): under 4e-4. (2) The references' fp32 rounding: each stored number is within 6e-8 of
/// itself relatively, the cases store at most some hundred numbers of size 1 or less, so L moves by about 1e-5 at
/// most, and the slope by that over 2h: 3e-4. Together under 1e-3; 2e-3 is twice that. The planted gradients are of
/// the size 0.1 to 1, so a gradient that lacks a term, has a wrong sign or mixes two indices is far outside it.
const STEP: f32 = 1.0 / 64.0;
const TOLERANCE: f64 = 2e-3;

/// A planted weighted sum of what a forward reference stored: the scalar whose slope a gradient is.
fn weighed(weights: &[f32], stored: &[f32]) -> f64 {
    weights
        .iter()
        .zip(stored)
        .map(|(weight, stored)| f64::from(*weight) * f64::from(*stored))
        .sum()
}

/// The finite-difference check of one gradient: every element of `gradient` against the slope of `scalar` along the
/// same element of `point`. The words say which element failed and by how much.
fn check(
    what: &str,
    point: &[f32],
    gradient: &[f32],
    mut scalar: impl FnMut(&[f32]) -> f64,
) -> Result<(), String> {
    assert_eq!(
        point.len(),
        gradient.len(),
        "{what}: a gradient of another length than its point"
    );
    let mut moved = point.to_vec();
    for at in 0..point.len() {
        let (above, below) = (point[at] + STEP, point[at] - STEP);
        moved[at] = above;
        let high = scalar(&moved);
        moved[at] = below;
        let low = scalar(&moved);
        moved[at] = point[at];
        let slope = (high - low) / f64::from(above - below);
        let apart = (slope - f64::from(gradient[at])).abs();
        // A difference that is no number is a failure: it is not within the tolerance.
        if !(apart <= TOLERANCE) {
            return Err(format!(
                "{what}, element {at}: the gradient {} lies {apart:.3e} from the finite difference {slope}",
                gradient[at]
            ));
        }
    }
    Ok(())
}

/// The sizes of the planted attention: two windows of three places, two heads of two values.
const HEADS: usize = 2;
const CONTEXT: usize = 3;
const WIDTH: usize = 4;

/// What every place sees, from `qkv` alone: the weights, then the mix.
fn attention(qkv: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let rows = qkv.len() / (3 * WIDTH);
    let mut weights = vec![0.0; rows * HEADS * CONTEXT];
    reference::attention_forward_weights(qkv, &mut weights, HEADS, CONTEXT, WIDTH);
    let mut seen = vec![0.0; rows * WIDTH];
    reference::attention_forward_mix(&weights, qkv, &mut seen, HEADS, CONTEXT, WIDTH);
    (weights, seen)
}

/// The gradient on `qkv` of a weighted sum of what every place sees: the three backward kernels of the attention,
/// one after the other.
fn attention_back(upstream: &[f32], qkv: &[f32]) -> Vec<f32> {
    let (weights, _) = attention(qkv);
    let mut on_weights = vec![0.0; weights.len()];
    reference::attention_backward_weights(upstream, qkv, &mut on_weights, HEADS, CONTEXT, WIDTH);
    let mut on_scores = vec![0.0; weights.len()];
    reference::attention_backward_softmax(&on_weights, &weights, &mut on_scores, CONTEXT);
    let mut on_qkv = vec![0.0; qkv.len()];
    reference::attention_backward_qkv(
        &on_scores,
        &weights,
        upstream,
        qkv,
        &mut on_qkv,
        HEADS,
        CONTEXT,
        WIDTH,
    );
    on_qkv
}

/// A small model for the whole step: sizes that are multiples of nothing, with dropout.
fn small() -> Sizes {
    Sizes {
        vocabulary: 11,
        context: 5,
        layers: 2,
        heads: 2,
        width: 8,
        dropout: 0.25,
        batch: 2,
    }
}

#[test]
fn each_kernels_cpu_reference_backward_matches_finite_differences_within_its_stated_tolerance() {
    let mut held = Vec::new();
    let planted = |seed: u64, count: usize| Stream::new(seed).floats(count, -1.0, 1.0);
    let hold = |checked: Result<(), String>| checked.unwrap_or_else(|why| panic!("{why}"));

    // The two embeddings: six rows of three read the entries 4 0 2 2 4 1 of a table of five, at two places.
    let (width, context, read) = (3, 2, [4u32, 0, 2, 2, 4, 1]);
    let (table, places, upstream) = (
        planted(10, 5 * width),
        planted(11, context * width),
        planted(12, 6 * width),
    );
    let embedded = |table: &[f32], places: &[f32]| {
        let mut out = vec![0.0; 6 * width];
        reference::embed_forward(&read, table, places, &mut out, width, context);
        weighed(&upstream, &out)
    };
    let mut on_table = vec![0.0; table.len()];
    reference::embed_backward_tokens(&upstream, &read, &mut on_table, width);
    hold(check("embed_backward_tokens", &table, &on_table, |table| {
        embedded(table, &places)
    }));
    held.push(Kernel::EmbedBackwardTokens);
    let mut on_places = vec![0.0; places.len()];
    reference::embed_backward_places(&upstream, &mut on_places, width, context);
    hold(check(
        "embed_backward_places",
        &places,
        &on_places,
        |places| embedded(&table, places),
    ));
    held.push(Kernel::EmbedBackwardPlaces);

    // multiply is the way back through a dropout: the gradient times the mask the forward stored.
    let (input, upstream, key) = (
        planted(13, 24),
        planted(14, 24),
        reference::dropout_key(58, 1, 0),
    );
    let (mut mask, mut out) = (vec![0.0; 24], vec![0.0; 24]);
    reference::dropout_forward(&input, &mut mask, &mut out, key, 0.75);
    let mut on_input = vec![0.0; 24];
    reference::multiply(&upstream, &mask, &mut on_input);
    hold(check("multiply", &input, &on_input, |input| {
        let (mut mask, mut out) = (vec![0.0; 24], vec![0.0; 24]);
        reference::dropout_forward(input, &mut mask, &mut out, key, 0.75);
        weighed(&upstream, &out)
    }));
    held.push(Kernel::Multiply);

    // LayerNorm: three rows of six.
    let width = 6;
    let (input, gain, bias, upstream) = (
        planted(15, 3 * width),
        planted(16, width),
        planted(17, width),
        planted(18, 3 * width),
    );
    let normed = |input: &[f32], gain: &[f32], bias: &[f32]| {
        let (mut out, mut normed, mut spread) =
            (vec![0.0; 3 * width], vec![0.0; 3 * width], vec![0.0; 3]);
        reference::layer_norm_forward(input, gain, bias, &mut out, &mut normed, &mut spread, width);
        (weighed(&upstream, &out), normed, spread)
    };
    let (_, stored, spread) = normed(&input, &gain, &bias);
    let mut on_input = vec![0.0; input.len()];
    reference::layer_norm_backward_input(&upstream, &stored, &spread, &gain, &mut on_input, width);
    hold(check(
        "layer_norm_backward_input",
        &input,
        &on_input,
        |input| normed(input, &gain, &bias).0,
    ));
    held.push(Kernel::LayerNormBackwardInput);
    let (mut on_gain, mut on_bias) = (vec![0.0; width], vec![0.0; width]);
    reference::layer_norm_backward_parameters(
        &upstream,
        &stored,
        &mut on_gain,
        &mut on_bias,
        width,
    );
    hold(check(
        "layer_norm_backward_parameters, the gain",
        &gain,
        &on_gain,
        |gain| normed(&input, gain, &bias).0,
    ));
    hold(check(
        "layer_norm_backward_parameters, the bias",
        &bias,
        &on_bias,
        |bias| normed(&input, &gain, bias).0,
    ));
    held.push(Kernel::LayerNormBackwardParameters);

    // A product with a weight: three rows of four in, five out.
    let (inputs, outputs) = (4, 5);
    let (input, weight, bias, upstream) = (
        planted(19, 3 * inputs),
        planted(20, outputs * inputs),
        planted(21, outputs),
        planted(22, 3 * outputs),
    );
    let product = |input: &[f32], weight: &[f32], bias: &[f32]| {
        let mut out = vec![0.0; 3 * outputs];
        reference::linear_forward(input, weight, bias, &mut out, inputs, outputs);
        weighed(&upstream, &out)
    };
    let mut on_input = vec![0.0; input.len()];
    reference::linear_backward_input(&upstream, &weight, &mut on_input, inputs, outputs);
    hold(check("linear_backward_input", &input, &on_input, |input| {
        product(input, &weight, &bias)
    }));
    held.push(Kernel::LinearBackwardInput);
    let mut on_weight = vec![0.0; weight.len()];
    reference::linear_backward_weight(&upstream, &input, &mut on_weight, inputs, outputs);
    hold(check(
        "linear_backward_weight",
        &weight,
        &on_weight,
        |weight| product(&input, weight, &bias),
    ));
    held.push(Kernel::LinearBackwardWeight);
    let mut on_bias = vec![0.0; outputs];
    reference::linear_backward_bias(&upstream, &mut on_bias, outputs);
    hold(check("linear_backward_bias", &bias, &on_bias, |bias| {
        product(&input, &weight, bias)
    }));
    held.push(Kernel::LinearBackwardBias);

    // The attention. First the mix alone, on weights that are planted: the gradient on a weight beyond its place's
    // own is zero, and so is its finite difference. Then all of it, on qkv: the gradient on the weights, through
    // the softmax, and on the queries, the keys and the values.
    let rows = 2 * CONTEXT;
    let (qkv, upstream) = (planted(23, rows * 3 * WIDTH), planted(24, rows * WIDTH));
    let weights = Stream::new(25).floats(rows * HEADS * CONTEXT, 0.0, 1.0);
    let mut on_weights = vec![0.0; weights.len()];
    reference::attention_backward_weights(&upstream, &qkv, &mut on_weights, HEADS, CONTEXT, WIDTH);
    hold(check(
        "attention_backward_weights",
        &weights,
        &on_weights,
        |weights| {
            let mut seen = vec![0.0; rows * WIDTH];
            reference::attention_forward_mix(weights, &qkv, &mut seen, HEADS, CONTEXT, WIDTH);
            weighed(&upstream, &seen)
        },
    ));
    held.push(Kernel::AttentionBackwardWeights);
    hold(check(
        "attention_backward_softmax and attention_backward_qkv",
        &qkv,
        &attention_back(&upstream, &qkv),
        |qkv| weighed(&upstream, &attention(qkv).1),
    ));
    held.push(Kernel::AttentionBackwardSoftmax);
    held.push(Kernel::AttentionBackwardQkv);

    // GELU.
    let (input, upstream) = (Stream::new(26).floats(16, -2.0, 2.0), planted(27, 16));
    let mut on_input = vec![0.0; 16];
    reference::gelu_backward(&upstream, &input, &mut on_input);
    hold(check("gelu_backward", &input, &on_input, |input| {
        let mut out = vec![0.0; 16];
        reference::gelu_forward(input, &mut out);
        weighed(&upstream, &out)
    }));
    held.push(Kernel::GeluBackward);

    // The loss's own way back: the gradient it stores is that of the MEAN loss of its rows on the scores.
    let (vocabulary, following) = (7, [3u32, 6, 0]);
    let scores = planted(28, 3 * vocabulary);
    let mean_loss = |scores: &[f32]| {
        let (mut loss, mut gradient) = (vec![0.0; 3], vec![0.0; 3 * vocabulary]);
        reference::softmax_cross_entropy(scores, &following, &mut loss, &mut gradient, vocabulary);
        (
            loss.iter().map(|row| f64::from(*row)).sum::<f64>() / 3.0,
            gradient,
        )
    };
    hold(check(
        "softmax_cross_entropy",
        &scores,
        &mean_loss(&scores).1,
        |scores| mean_loss(scores).0,
    ));
    held.push(Kernel::SoftmaxCrossEntropy);

    held.sort();
    assert_eq!(
        held,
        running(Direction::Backward),
        "every backward kernel was held to finite differences"
    );

    // And the kernels as the step's list wires them: the gradient the list's backward launches store, against
    // finite differences of the loss the list's forward launches make, on three elements of every tensor of a small
    // model. Every parameter is planted in [-0.5, 0.5], so that no gradient is next to nothing; the dropout masks
    // follow from the moment alone, so they stand still while a parameter moves.
    let sizes = small();
    let plan = Plan::of(&sizes, MOMENTS, 40, sizes.batch);
    let moment = plan.moment(0, 58, 3, reference::adamw_numbers(3e-3, 0.9, 0.95, 0.01, 4));
    let mut memory = Memory::of(&plan);
    memory.words[plan.tokens] = Stream::new(29).words(40, sizes.vocabulary);
    memory.words[plan.starts] = vec![0, 31];
    let parameters = Stream::new(30).floats(plan.layout.elements, -0.5, 0.5);
    let loss_at = |memory: &mut Memory, parameters: &[f32]| {
        memory.floats[plan.parameters].copy_from_slice(parameters);
        run::forward(memory, &plan, &moment).expect("the forward launches run");
        run::loss(memory, &plan).expect("the loss is read")
    };
    loss_at(&mut memory, &parameters);
    let mut backward = memory.clone();
    for launch in &plan.launches[plan.forward..plan.launches.len() - 1] {
        backward
            .run(launch, &moment)
            .expect("a backward launch runs");
    }
    for tensor in &plan.layout.tensors {
        for at in [
            tensor.first,
            tensor.first + tensor.len() / 2,
            tensor.first + tensor.len() - 1,
        ] {
            let stored = backward.floats[plan.gradients][at];
            let along = |moved: &[f32]| {
                let mut parameters = parameters.clone();
                parameters[at] = moved[0];
                loss_at(&mut memory, &parameters)
            };
            hold(check(
                &format!("the step's gradient on {}", tensor.name),
                &parameters[at..=at],
                &[stored],
                along,
            ));
        }
    }
}

#[test]
fn a_planted_wrong_gradient_fails_the_check() {
    // GELU's gradient with its second term left out: the share below x alone.
    let (input, upstream) = (
        Stream::new(26).floats(16, -2.0, 2.0),
        Stream::new(27).floats(16, -1.0, 1.0),
    );
    let scalar = |input: &[f32]| {
        let mut out = vec![0.0; 16];
        reference::gelu_forward(input, &mut out);
        weighed(&upstream, &out)
    };
    let mut right = vec![0.0; 16];
    reference::gelu_backward(&upstream, &input, &mut right);
    assert_eq!(check("gelu_backward", &input, &right, scalar), Ok(()));
    let half: Vec<f32> = input
        .iter()
        .zip(&upstream)
        .map(|(input, upstream)| {
            upstream * reference::erf(f64::from(*input) / 2f64.sqrt()).mul_add(0.5, 0.5) as f32
        })
        .collect();
    let failed = check(
        "gelu_backward without its density term",
        &input,
        &half,
        scalar,
    )
    .expect_err("a wrong gradient");
    assert!(failed.contains("from the finite difference"), "{failed}");

    // The attention's gradient with ONE element planted wrong, by five times the tolerance.
    let (qkv, upstream) = (
        Stream::new(23).floats(6 * 3 * WIDTH, -1.0, 1.0),
        Stream::new(24).floats(6 * WIDTH, -1.0, 1.0),
    );
    let scalar = |qkv: &[f32]| weighed(&upstream, &attention(qkv).1);
    let mut gradient = attention_back(&upstream, &qkv);
    assert_eq!(check("the attention", &qkv, &gradient, scalar), Ok(()));
    gradient[41] += 5.0 * TOLERANCE as f32;
    let failed = check("the attention", &qkv, &gradient, scalar).expect_err("a wrong element");
    assert!(failed.starts_with("the attention, element 41:"), "{failed}");

    // A gradient that is no number fails too.
    gradient[41] = f32::NAN;
    assert!(check("the attention", &qkv, &gradient, scalar).is_err());
}

/// The list of the step for the tiny settings on a training part of that many tokens, one batch of starts a step.
fn tiny_plan(settings: &Settings) -> Plan {
    Plan::of(
        &settings.sizes(256),
        settings.moments(),
        10_000,
        settings.steps * settings.batch,
    )
}

#[test]
fn the_step_is_a_list_of_small_kernels_none_a_whole_layer_and_its_launches_are_counted() {
    let settings = tiny();
    let plan = tiny_plan(&settings);

    // The launches are counted: with dropout, 15 around the blocks and 39 a block; the forward pass and the loss
    // are 6 and 14 a block of them. The program prints the list's length.
    assert_eq!((settings.layers, settings.dropout), (2, 0.1));
    assert_eq!((plan.launches.len(), plan.forward), (93, 34));
    assert!(include_str!("../src/main.rs").contains("\"launches a step {}"));
    for layers in 0..4 {
        let mut sizes = settings.sizes(256);
        sizes.layers = layers;
        assert_eq!(
            Plan::of(&sizes, MOMENTS, 10_000, 16).launches.len(),
            15 + 39 * layers
        );
        // Without dropout no mask is made and none is multiplied back: 13 and 33.
        sizes.dropout = 0.0;
        let dry = Plan::of(&sizes, MOMENTS, 10_000, 16);
        assert_eq!(dry.launches.len(), 13 + 33 * layers);
        assert!(
            !dry.kernels().contains(&Kernel::DropoutForward)
                && !dry.kernels().contains(&Kernel::Multiply)
        );
    }

    // Every kernel of the kernel table is launched by the step, and the step launches no other.
    let mut launched = plan.kernels();
    launched.sort();
    assert_eq!(launched, Kernel::ALL);

    // None is a whole layer. A layer holds six parts with parameters (two LayerNorms, four products with a
    // weight); a launch reads the parameters of at most ONE of a layer's parts, or stores the gradients of at most
    // one. (The embedding, which is no layer, adds a row of each of its two tables.) Only the optimizer takes the
    // whole flat buffer, and it is one launch for the whole model.
    let part_of = |first: usize| {
        let tensor = plan
            .layout
            .tensors
            .iter()
            .find(|tensor| tensor.first == first)
            .expect("a tensor starts there");
        tensor
            .name
            .rsplit_once('.')
            .expect("a part and its tensor")
            .0
            .to_owned()
    };
    for launch in &plan.launches {
        let mut parts = Vec::new();
        for argument in &launch.arguments {
            use rust_step::plan::Argument::{Floats, FloatsOut, FloatsUpdated};
            match *argument {
                Floats(span) | FloatsOut(span) | FloatsUpdated(span)
                    if [plan.parameters, plan.gradients].contains(&span.buffer)
                        && span.len < plan.layout.elements =>
                {
                    parts.push(part_of(span.first));
                }
                _ => {}
            }
        }
        parts.retain(|part| part.starts_with("blocks."));
        parts.sort();
        parts.dedup();
        assert!(
            parts.len() <= 1,
            "{} works on the parts {parts:?}",
            launch.kernel.name()
        );
    }
    let whole: Vec<Kernel> = plan
        .launches
        .iter()
        .filter(|launch| launch.arguments.iter().any(|argument| {
            matches!(argument, rust_step::plan::Argument::FloatsUpdated(span) if span.len == plan.layout.elements)
        }))
        .map(|launch| launch.kernel)
        .collect();
    assert_eq!(whole, [Kernel::AdamwStep]);

    // Each kernel's reference stores every element of what it stores: planted cases of every launch of a small
    // list, their outputs poisoned, come back with no poison left. The card proof poisons the same way.
    let sizes = small();
    let small_plan = Plan::of(&sizes, MOMENTS, 40, sizes.batch);
    let moment = small_plan.moment(0, 58, 3, reference::adamw_numbers(3e-3, 0.9, 0.95, 0.01, 4));
    let cases = planted::cases(&small_plan, &moment, "small");
    let mut planted_kernels: Vec<Kernel> = cases.iter().map(|case| case.kernel).collect();
    planted_kernels.sort();
    planted_kernels.dedup();
    assert_eq!(planted_kernels, Kernel::ALL);
    for case in cases {
        let mut arguments = case.arguments.clone();
        reference::launch(case.kernel, &mut arguments)
            .expect("the case's arguments are its kernel's");
        for stored in &arguments {
            let whole = match stored {
                Taken::Floats(values) => values.iter().all(|value| value.is_finite()),
                Taken::Words(values) => values.iter().all(|value| *value != u32::MAX),
                _ => true,
            };
            assert!(
                whole,
                "{} left an element of {} alone",
                case.kernel.name(),
                case.shape
            );
        }
    }
}

#[test]
fn the_profile_gives_each_kernel_its_launches_a_step_and_its_share_of_the_steps_time() {
    // The step of the larger file (proof/larger-settings.json): the tiny settings with width 80 and 3 layers. With
    // its dropout it is 132 launches of 23 kernels; with none, as its oracle pair runs, 112 of 21.
    let mut sizes = tiny().sizes(256);
    (sizes.width, sizes.layers) = (80, 3);
    let plan = Plan::of(&sizes, MOMENTS, 10_000, 16);
    assert_eq!((plan.launches.len(), plan.kernels().len()), (132, 23));

    // Planted times, summed over four steps: 4 ms for every launch but the last, the optimizer's, which takes as
    // long as the 131 others together.
    let mut taken = vec![4.0; plan.launches.len()];
    taken[131] = 4.0 * 131.0;
    let lines = profile::lines(&plan, &taken, 4);

    // One line for each kernel the step launches; their launches are the step's and their shares the whole step.
    let mut kernels: Vec<Kernel> = lines.iter().map(|line| line.kernel).collect();
    kernels.sort();
    assert_eq!(kernels, Kernel::ALL);
    assert_eq!(lines.iter().map(|line| line.launches).sum::<usize>(), 132);
    assert!((lines.iter().map(|line| line.share).sum::<f64>() - 1.0).abs() < 1e-12);
    // The largest share first: the optimizer's one launch is half the step. Then the kernels of 13 launches (a
    // product with a weight is four a layer and the scores), in the order of their first launch.
    let of = |line: &profile::Line| (line.kernel, line.launches, line.milliseconds, line.share);
    assert_eq!(of(&lines[0]), (Kernel::AdamwStep, 1, 131.0, 0.5));
    assert_eq!(
        of(&lines[1]),
        (Kernel::LinearForward, 13, 13.0, 13.0 / 262.0)
    );
    assert_eq!(
        lines[1].said(),
        "profile linear_forward launches a step 13 share of the step's time 4.96 % (13.0000 ms a step, 1000.00 us \
         a launch)"
    );
    assert!(lines.windows(2).all(|pair| pair[0].share >= pair[1].share));

    // Where the model drops nothing, the two kernels of the dropout have no line.
    sizes.dropout = 0.0;
    let dry = Plan::of(&sizes, MOMENTS, 10_000, 16);
    let lines = profile::lines(&dry, &vec![1.0; dry.launches.len()], 1);
    assert_eq!(
        (
            lines.len(),
            lines.iter().map(|line| line.launches).sum::<usize>()
        ),
        (21, 112)
    );
}

#[test]
fn every_kernel_of_the_step_is_kept_built_for_sm_89_and_its_entry_is_named_in_the_step() {
    let built = tree().join("components/cuda-kernels/built");
    let plan = tiny_plan(&tiny());
    for kernel in plan.kernels() {
        let path = built.join(kernel.kept_file());
        let bytes = std::fs::read(&path).unwrap_or_else(|why| panic!("{}: {why}", path.display()));
        // `Module::new` refuses text whose `.target` line names another arch than the one handed in.
        let module = Module::new(&bytes, Arch::SM_89)
            .unwrap_or_else(|why| panic!("{}: {why}", path.display()));
        assert!(module.is_text(), "{} is kept as text", path.display());
        let entries = module.entries();
        assert_eq!(
            entries.len(),
            1,
            "{} holds one kernel: {entries:?}",
            path.display()
        );
        assert_eq!(entries[0].name, kernel.name());
        // The entry declares the parameters the step hands it: two words a slice, one a number.
        assert_eq!(
            entries[0].parameters,
            kernel.declared(),
            "{}",
            path.display()
        );
    }
    // And every kept form of the step's naming is a kernel of the step: none is kept that the step does not launch.
    for entry in std::fs::read_dir(&built).expect("the kept built forms") {
        let name = entry
            .expect("a kept form")
            .file_name()
            .to_string_lossy()
            .into_owned();
        if let Some(stem) = name
            .strip_suffix(".rust.sm_89.ptx")
            .filter(|stem| *stem != "fused_cross_entropy")
        {
            assert!(
                Kernel::named(stem).is_some(),
                "{name} is kept and is no kernel of the step"
            );
        }
    }
}

#[test]
fn the_cpu_reference_step_lowers_the_loss_on_the_tiny_settings() {
    const STEPS: usize = 4;
    let settings = tiny();
    // Row 3's training part, by row 3's pins.
    let row_three = recipe().join("../train-language-model/data");
    let files = data::read_files(
        &row_three.join("training.pins.json"),
        &row_three.join("training"),
    )
    .expect("row 3's training part, as its pins name it");
    let (parts, vocabulary) =
        data::tokens_of(settings.tokenizer, &files).expect("bytes are tokens");
    let (tokens, starts) = data::windows(&parts, settings.context);
    let chosen =
        data::batches(&starts, settings.batch, settings.seed, 0, STEPS + 1).expect("five batches");
    let plan = Plan::of(
        &settings.sizes(vocabulary),
        settings.moments(),
        tokens.len(),
        chosen.len(),
    );
    let mut memory = Memory::of(&plan);
    memory.floats[plan.parameters] = plan.layout.starting(settings.seed);
    memory.words[plan.tokens] = tokens;
    memory.words[plan.starts] = chosen;
    let moment =
        |step: usize| plan.moment(step, settings.seed, step as u64, settings.numbers(step));

    let mut losses = Vec::new();
    for step in 0..STEPS {
        run::step(&mut memory, &plan, &moment(step)).expect("a step on the reference");
        losses.push(run::loss(&mut memory, &plan).expect("the step's loss"));
    }
    run::forward(&mut memory, &plan, &moment(STEPS)).expect("a forward pass on the reference");
    losses.push(run::loss(&mut memory, &plan).expect("the loss after the steps"));

    // A model that starts from nothing names every byte alike: its loss is about ln(256) = 5.545.
    assert!(
        (losses[0] - 256f64.ln()).abs() < 0.2,
        "the first loss is {}",
        losses[0]
    );
    assert!(losses.iter().all(|loss| loss.is_finite()), "{losses:?}");
    // Four steps of the warmup's small rates, each on a batch of its own, and the loss of the next batch is lower.
    assert!(
        losses[STEPS] < losses[0] - 0.05,
        "the losses were {losses:?}"
    );
    assert!(
        memory.floats[plan.parameters]
            .iter()
            .all(|parameter| parameter.is_finite())
    );
}

#[test]
fn rust_step_resumes_from_checkpoint_matching_continuous_run() {
    use serde_json::{Value, json};
    use std::fs;
    use std::process::Command;

    let root = std::env::temp_dir().join(format!("rust-step-resume-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let data = recipe().join("../train-language-model/data");
    let settings = root.join("settings.json");
    let mut spec = tiny().used;
    spec["model"]["width"] = json!(12);
    spec["model"]["context"] = json!(8);
    spec["schedule"]["warmup"] = json!(1);
    spec["steps"] = json!(7);
    spec["checkpoints"]["every"] = json!(2);
    fs::write(&settings, spec.to_string()).unwrap();
    let run = |folder: &str, steps: &str| {
        Command::new(env!("CARGO_BIN_EXE_rust-step"))
            .arg(data.join("training.pins.json"))
            .arg(data.join("training"))
            .arg(&settings)
            .arg(root.join(folder))
            .arg(root.join(folder).join("out"))
            .args(["--reference", "--loss-after", "--steps", steps])
            .output()
            .unwrap()
    };
    let train = |folder, steps| {
        let out = run(folder, steps);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let dir = root.join(folder).join("out");
        let report = fs::read(dir.join("report.json")).unwrap();
        let weights = fs::read(dir.join("model.safetensors")).unwrap();
        (serde_json::from_slice::<Value>(&report).unwrap(), weights)
    };
    let (whole, expected) = train("whole", "7");
    let (prefix, _) = train("split", "4");
    assert_eq!(prefix["timer"]["steps"], 4);
    let (resumed, actual) = train("split", "7");
    assert_eq!(resumed["from_step"], 4);
    assert_eq!(resumed["timer"]["steps"], 3);
    assert_eq!(resumed["settings"]["steps"], 7);
    assert_eq!(resumed["training_loss"], whole["training_loss"]);
    assert_eq!(resumed["loss_after"], whole["loss_after"]);
    assert!(
        actual == expected,
        "the final weights must be bit-for-bit equal"
    );
    let (finished, unchanged) = train("split", "7");
    assert_eq!(finished["from_step"], 7);
    assert_eq!(finished["timer"]["steps"], 0);
    assert!(unchanged == expected);

    // Neither a different run nor a corrupt latest checkpoint may silently
    // roll back to the earlier intact one.
    spec["seed"] = json!(59);
    fs::write(&settings, spec.to_string()).unwrap();
    assert!(!run("split", "7").status.success());
    spec["seed"] = json!(tiny().seed);
    fs::write(&settings, spec.to_string()).unwrap();
    let latest = root.join("split/step-00000007.checkpoint");
    let mut broken = fs::read(&latest).unwrap();
    broken[0] ^= 1;
    fs::write(latest, broken).unwrap();
    assert!(!run("split", "7").status.success());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn the_result_is_written_in_row_threes_form() {
    let settings = tiny();
    let sizes = settings.sizes(256);
    let layout = Layout::of(&sizes);
    let parameters = Stream::new(31).floats(layout.elements, -1.0, 1.0);
    // The tiny model has as many parameters as row 3's recipe says of it.
    assert_eq!(layout.elements, 120_576);

    // model.safetensors: eight bytes of the header's length, the header (JSON with no space in it, padded with
    // spaces to a multiple of eight), then every tensor F32 in the order of the names.
    let bytes = result::weights(&layout, &parameters);
    let length = u64::from_le_bytes(bytes[..8].try_into().expect("eight bytes")) as usize;
    assert_eq!(length % 8, 0);
    let header = std::str::from_utf8(&bytes[8..8 + length]).expect("the header is text");
    assert!(!header.trim_end_matches(' ').contains(' '), "{header}");
    let named: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(header).expect("the header is JSON");

    // The names and shapes of row 3's model (its `scripts/model.py`), written out here from that file.
    let (width, wide) = (sizes.width, 4 * sizes.width);
    let mut expected = vec![
        (String::from("tokens.weight"), vec![256, width]),
        (String::from("places.weight"), vec![sizes.context, width]),
        (String::from("norm.weight"), vec![width]),
        (String::from("norm.bias"), vec![width]),
    ];
    for block in 0..sizes.layers {
        for (part, weight) in [
            ("attention_norm", vec![width]),
            ("attention", vec![3 * width, width]),
            ("attention_out", vec![width, width]),
            ("network_norm", vec![width]),
            ("network", vec![wide, width]),
            ("network_out", vec![width, wide]),
        ] {
            expected.push((format!("blocks.{block}.{part}.bias"), vec![weight[0]]));
            expected.push((format!("blocks.{block}.{part}.weight"), weight));
        }
    }
    expected.sort();
    let mut end = 0;
    let mut order = Vec::new();
    for (name, shape) in &expected {
        let entry = &named[name.as_str()];
        let elements: usize = shape.iter().product();
        assert_eq!(entry["dtype"], "F32", "{name}");
        assert_eq!(entry["shape"], serde_json::json!(shape), "{name}");
        assert_eq!(
            entry["data_offsets"],
            serde_json::json!([end, end + 4 * elements]),
            "{name}"
        );
        end += 4 * elements;
        order.push(
            header
                .find(&format!("\"{name}\":"))
                .expect("the name is in the header"),
        );
    }
    assert_eq!(
        named.len(),
        expected.len(),
        "the header names the model's tensors and no other"
    );
    assert!(
        order.is_sorted(),
        "the header names the tensors in the order of their names"
    );
    assert_eq!(bytes.len(), 8 + length + end);

    // What was written is read back, tensor by tensor under its name; a file of another model is refused.
    assert_eq!(
        result::read_weights(&layout, &bytes),
        Ok(parameters.clone())
    );
    let tokens = layout.tensor("tokens.weight").expect("the token table");
    let stored = result::tensors_of(&bytes).expect("the file's tensors");
    let (_, shape, values) = stored
        .iter()
        .find(|(name, _, _)| name == "tokens.weight")
        .expect("the token table");
    assert_eq!(
        (shape, &values[..]),
        (
            &tokens.shape,
            &parameters[tokens.first..tokens.first + tokens.len()]
        )
    );
    let mut other = sizes.clone();
    other.width = 32;
    assert!(result::read_weights(&Layout::of(&other), &bytes).is_err());

    // config.json and vocabulary.json, as row 3 writes them: the names in order, `, ` and `: ` between.
    assert_eq!(
        result::json_text(&result::config(&settings, 256)),
        "{\"context\": 64, \"dropout\": 0.1, \"heads\": 2, \"layers\": 2, \"predicts_next_token\": true, \
         \"vocabulary\": 256, \"width\": 64}\n"
    );
    assert_eq!(
        result::json_text(&result::vocabulary(settings.tokenizer, &[3, 0, 1])),
        "{\"counts\": [3, 0, 1], \"merges\": []}\n"
    );
}

/// The threads of each launch of that kernel in the list, in the list's order.
fn threads_of(plan: &Plan, kernel: Kernel) -> Vec<usize> {
    let launches = plan.launches.iter();
    launches
        .filter(|launch| launch.kernel == kernel)
        .map(|launch| launch.threads)
        .collect()
}

/// The step of the larger file (proof/larger-settings.json): 1024 rows, width 80, 3 layers, 2 heads, a vocabulary
/// of 256.
fn larger_plan() -> Plan {
    let mut sizes = tiny().sizes(256);
    (sizes.width, sizes.layers) = (80, 3);
    Plan::of(&sizes, MOMENTS, 10_000, 16)
}

#[test]
fn a_kernel_that_sums_by_lanes_is_launched_a_warp_for_each_tile_row_or_line_it_stores() {
    // The kernels whose kept form adds its lanes' sums through the warp are the six that were kept so on a card,
    // and no other: the list below launches these in whole warps, and a form launched the other way stores nothing
    // it should.
    let built = tree().join("components/cuda-kernels/built");
    let by_lanes: Vec<Kernel> = Kernel::ALL
        .into_iter()
        .filter(|kernel| {
            let path = built.join(kernel.kept_file());
            std::fs::read_to_string(&path)
                .unwrap_or_else(|why| panic!("{}: {why}", path.display()))
                .contains("shfl.sync")
        })
        .collect();
    assert_eq!(
        by_lanes,
        [
            Kernel::LayerNormForward,
            Kernel::LayerNormBackwardInput,
            Kernel::LayerNormBackwardParameters,
            Kernel::LinearBackwardWeight,
            Kernel::LinearBackwardBias,
            Kernel::AttentionForwardWeights,
        ]
    );

    let plan = larger_plan();
    // A warp a row of each of the 7 LayerNorms, both ways, and a warp for each 4 columns of the width.
    assert_eq!(
        threads_of(&plan, Kernel::LayerNormForward),
        vec![32 * 1024; 7]
    );
    assert_eq!(
        threads_of(&plan, Kernel::LayerNormBackwardInput),
        vec![32 * 1024; 7]
    );
    assert_eq!(
        threads_of(&plan, Kernel::LayerNormBackwardParameters),
        vec![32 * 20; 7]
    );
    // A warp a line of weights: 16 windows, 2 heads, 64 places.
    assert_eq!(
        threads_of(&plan, Kernel::AttentionForwardWeights),
        vec![32 * 2048; 3]
    );
    // A warp for each tile of 4 outputs by 4 inputs. The first launch is the scores' (256 entries by the width),
    // then, on the way back through a block: 80 by 320, 320 by 80, 80 by 80, 240 by 80.
    assert_eq!(
        threads_of(&plan, Kernel::LinearBackwardWeight)[..5],
        [
            32 * 64 * 20,
            32 * 20 * 80,
            32 * 80 * 20,
            32 * 20 * 20,
            32 * 60 * 20
        ]
    );
    // A warp for each 8 outputs: 80, 320, 80 and 240 outputs on the way back through a block.
    assert_eq!(
        threads_of(&plan, Kernel::LinearBackwardBias)[..4],
        [32 * 10, 32 * 40, 32 * 10, 32 * 30]
    );
    // The seventh kept form is launched as its first form was, one thread an element: the scores' 1024 rows by
    // the width.
    assert_eq!(threads_of(&plan, Kernel::LinearBackwardInput)[0], 1024 * 80);

    // A tile at an edge is a tile: the sizes of the card proof's `odd` model, multiples of nothing (15 rows, width
    // 12, 43 entries, 3 heads over 5 places).
    let mut odd = tiny().sizes(43);
    (odd.context, odd.layers, odd.heads, odd.width, odd.batch) = (5, 1, 3, 12, 3);
    let plan = Plan::of(&odd, MOMENTS, 43, 3);
    assert_eq!(
        threads_of(&plan, Kernel::LinearBackwardWeight)[0],
        32 * 11 * 3
    );
    assert_eq!(
        threads_of(&plan, Kernel::LinearBackwardBias),
        [32 * 2, 32 * 6, 32 * 2, 32 * 5]
    );
    assert_eq!(
        threads_of(&plan, Kernel::LayerNormBackwardParameters),
        vec![32 * 3; 3]
    );
    assert_eq!(
        threads_of(&plan, Kernel::AttentionForwardWeights),
        [32 * 45]
    );
    assert_eq!(
        threads_of(&plan, Kernel::LayerNormForward),
        vec![32 * 15; 3]
    );
}

#[test]
fn the_product_with_a_weight_is_launched_a_thread_for_each_output_of_each_eight_rows() {
    // The kept form of `linear_forward` (kept by its triple in card run 63s) multiplies a value of the weight into
    // the sums of eight rows: eight fused products in its turn, and one more in the loop a thread takes at an
    // edge. The list below launches that form; the first form launched so would store an eighth of its elements.
    let path = tree()
        .join("components/cuda-kernels/built")
        .join(Kernel::LinearForward.kept_file());
    let text =
        std::fs::read_to_string(&path).unwrap_or_else(|why| panic!("{}: {why}", path.display()));
    assert_eq!(
        text.matches("fma.rn.f32").count(),
        FORWARD_ROWS + 1,
        "{}",
        path.display()
    );

    // A thread for each output of each 8 rows of the larger file's 1024. Through a block the products have 240, 80,
    // 320 and 80 outputs; the last launch is the scores', 256.
    let plan = larger_plan();
    let threads = threads_of(&plan, Kernel::LinearForward);
    assert_eq!(threads.len(), 13);
    assert_eq!(threads[..4], [128 * 240, 128 * 80, 128 * 320, 128 * 80]);
    assert_eq!(threads[12], 128 * 256);

    // Rows that are no multiple of 8 end in a tile of their own: the card proof's `odd` model (15 rows, width 12,
    // 43 entries) has 2 tiles of rows, and its products 36, 12, 48 and 12 outputs, then the scores' 43.
    let mut odd = tiny().sizes(43);
    (odd.context, odd.layers, odd.heads, odd.width, odd.batch) = (5, 1, 3, 12, 3);
    let plan = Plan::of(&odd, MOMENTS, 43, 3);
    assert_eq!(
        threads_of(&plan, Kernel::LinearForward),
        [2 * 36, 2 * 12, 2 * 48, 2 * 12, 2 * 43]
    );
}

#[test]
fn each_remade_form_is_kept_for_sm_89_under_its_kernels_entry_and_parameters() {
    let built = tree().join("components/cuda-kernels/built");
    for form in Remade::ALL {
        let path = built.join(form.kept_file());
        let bytes = std::fs::read(&path).unwrap_or_else(|why| panic!("{}: {why}", path.display()));
        let module = Module::new(&bytes, Arch::SM_89)
            .unwrap_or_else(|why| panic!("{}: {why}", path.display()));
        assert!(module.is_text(), "{} is kept as text", path.display());
        // One kernel, under the name and with the parameters of the kernel whose place the form takes: the step
        // finds it and hands it its arguments as it does that kernel.
        let entries = module.entries();
        assert_eq!(
            entries.len(),
            1,
            "{} holds one kernel: {entries:?}",
            path.display()
        );
        assert_eq!(entries[0].name, form.kernel().name(), "{}", path.display());
        assert_eq!(
            entries[0].parameters,
            form.kernel().declared(),
            "{}",
            path.display()
        );
        // A form is no kernel of the step, and no kernel's name lies in its own: its kept file is not taken for
        // the kept file of a kernel by a name that starts or holds the other.
        assert_eq!(Kernel::named(form.name()), None);
        for kernel in Kernel::ALL {
            assert!(
                !form.name().contains(kernel.name()),
                "{} holds the name of {}",
                form.name(),
                kernel.name()
            );
        }
        assert_eq!(Remade::named(form.name()), Some(form));
        // The form that says it holds a tile in shared memory declares one in its module, and no other does: the
        // launch asks for none, and the program's first line names such a form.
        let text = String::from_utf8_lossy(&bytes);
        assert_eq!(
            text.contains(".shared "),
            form.shared_memory(),
            "{}",
            path.display()
        );
    }
    // And no module is kept as a candidate's that no run can name: a form that was kept is its kernel's file now,
    // and one that was put back left the tree. No candidate stands after card run 63s, so none is kept.
    for entry in std::fs::read_dir(&built).expect("the kept built forms") {
        let name = entry
            .expect("a kept form")
            .file_name()
            .to_string_lossy()
            .into_owned();
        if let Some(stem) = name.strip_suffix(".candidate.sm_89.ptx") {
            assert!(
                Remade::named(stem).is_some(),
                "{name} is kept and is no remade form of the list"
            );
        }
    }
}

#[test]
fn a_remade_form_changes_the_threads_of_its_kernels_launches_and_nothing_else_of_the_list() {
    let standing = larger_plan();
    assert_eq!(standing.clone().with(&[]), standing);
    for form in Remade::ALL {
        let remade = standing.clone().with(&[form]);
        assert_eq!(remade.launches.len(), standing.launches.len());
        for (new, old) in remade.launches.iter().zip(&standing.launches) {
            assert_eq!((new.kernel, &new.arguments), (old.kernel, &old.arguments));
            assert!(old.kernel == form.kernel() || new.threads == old.threads);
        }
        assert_eq!(
            (&remade.floats, &remade.words, remade.forward),
            (&standing.floats, &standing.words, standing.forward)
        );
    }

    // The forms a run names: none. A name that is no candidate's is refused: a kernel's own, and the names of the
    // two forms of card run 63s, of which one is its kernel now and the other left the tree.
    assert_eq!(Remade::stack(""), Ok(Vec::new()));
    for name in [
        "linear_forward",
        "forward_product_by_rows",
        "weight_gradient_by_shared_tiles",
    ] {
        let refused = Remade::stack(name).expect_err("no candidate of that name stands");
        assert!(
            refused.starts_with(&format!("{name} is no remade form of a kernel")),
            "{refused}"
        );
    }
    let all = standing.clone().with(&Remade::ALL);
    for form in Remade::ALL {
        assert_eq!(
            threads_of(&all, form.kernel()),
            threads_of(&standing.clone().with(&[form]), form.kernel())
        );
    }
}
