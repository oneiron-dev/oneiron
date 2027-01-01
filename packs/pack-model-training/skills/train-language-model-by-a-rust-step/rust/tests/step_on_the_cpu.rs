//! CPU and artifact oracles for the shipped recipe. GPU agreement runs separately in `proof/on_a_card.sh`.

use std::path::{Path, PathBuf};

use leaf_cuda::{Arch, Module};
use rust_step::kernels::{Direction, FORWARD_ROWS, Kernel, Remade};
use rust_step::on_cpu::Memory;
use rust_step::plan::{Layout, Moment, Moments, Plan, Sizes};
use rust_step::planted::{self, Stream};
use rust_step::reference::{self, Taken};
use rust_step::settings::Settings;
use rust_step::{data, profile, result, run};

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

fn close(what: &str, stored: &[f32], plain: &[f64], tolerance: f64) {
    assert_eq!(stored.len(), plain.len(), "{what}");
    for (at, (stored, plain)) in stored.iter().zip(plain).enumerate() {
        assert!(
            (f64::from(*stored) - plain).abs() <= tolerance,
            "{what}, element {at}: {stored} against {plain}"
        );
    }
}

fn running(way: Direction) -> Vec<Kernel> {
    Kernel::ALL
        .into_iter()
        .filter(|kernel| kernel.directions().contains(&way))
        .collect()
}

#[test]
fn each_kernels_cpu_reference_forward_matches_a_plain_formula_on_planted_inputs() {
    let mut held = Vec::new();

    let tokens: Vec<u32> = (0..40).map(|token| 100 + token).collect();
    let (mut read, mut following) = (vec![0; 8], vec![0; 8]);
    reference::take_windows(&tokens, &[3, 21], &mut read, &mut following, 4);
    assert_eq!(read, [103, 104, 105, 106, 121, 122, 123, 124]);
    assert_eq!(following, [104, 105, 106, 107, 122, 123, 124, 125]);
    held.push(Kernel::TakeWindows);

    let (width, context) = (3, 2);
    let table = [
        0.0, 1.0, 2.0, 10.0, 11.0, 12.0, 20.0, 21.0, 22.0, 30.0, 31.0, 32.0, 40.0, 41.0, 42.0,
    ];
    let places = [0.5, 0.625, 0.75, 1.0, 1.125, 1.25];
    let mut out = [f32::NAN; 12];
    reference::embed_forward(&[4, 0, 2, 2], &table, &places, &mut out, width, context);
    assert_eq!(
        out,
        [
            40.5, 41.625, 42.75, 1.0, 2.125, 3.25, 20.5, 21.625, 22.75, 21.0, 22.125, 23.25
        ]
    );
    held.push(Kernel::EmbedForward);

    let input = planted(1, 4096);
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
    let mut again = vec![0.0; mask.len()];
    reference::dropout_forward(&input, &mut again, &mut out, key, keep);
    assert_eq!(mask, again, "the same key gives the same mask");
    for other in [
        reference::dropout_key(58, 8, 2),
        reference::dropout_key(58, 7, 3),
        reference::dropout_key(59, 7, 2),
    ] {
        assert_ne!(key, other);
        reference::dropout_forward(&input, &mut again, &mut out, other, keep);
        assert_ne!(mask, again, "seed, step and layer must all affect dropout");
    }
    reference::dropout_forward(&input, &mut mask, &mut out, key, 1.0);
    assert!(mask.iter().all(|mask| *mask == 1.0) && out == input);
    held.push(Kernel::DropoutForward);

    let (left, right) = (planted(2, 9), planted(3, 9));
    let mut out = vec![0.0; 9];
    reference::add(&left, &right, &mut out);
    let plain: Vec<f64> = left
        .iter()
        .zip(&right)
        .map(|(left, right)| f64::from(*left) + f64::from(*right))
        .collect();
    close("add", &out, &plain, 1e-7);
    held.push(Kernel::Add);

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
    let normal = [1.0 / (2.0_f64 + 1e-5).sqrt(), 1.0 / (1.6_f64 + 1e-5).sqrt()];
    close("layer_norm_forward spread", &spread, &normal, 1e-6);
    for (at, value) in input.into_iter().enumerate() {
        let column = at % width;
        let mean = if at < width { 3.0 } else { 0.0 };
        let x = (f64::from(value) - mean) * normal[at / width];
        let y = x * f64::from(gain[column]) + f64::from(bias[column]);
        assert!((f64::from(normed[at]) - x).abs() <= 1e-6, "normed {at}");
        assert!((f64::from(out[at]) - y).abs() <= 1e-6, "scaled {at}");
    }
    held.push(Kernel::LayerNormForward);

    let (input, weight) = ([1.0f32, 1.0, 2.0, -1.0], [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0]);
    let mut out = vec![0.0; 6];
    reference::linear_forward(&input, &weight, &[0.5, -0.5, 0.0], &mut out, 2, 3);
    assert_eq!(out, [3.5, 6.5, 11.0, 0.5, 1.5, 4.0]);
    reference::linear_forward(&input, &weight, &[], &mut out, 2, 3);
    assert_eq!(out, [3.0, 7.0, 11.0, 0.0, 2.0, 4.0]);
    held.push(Kernel::LinearForward);

    // The first head has scores a ln(s + 1). All scores in the second head are zero.
    let (heads, context, width) = (HEADS, CONTEXT, WIDTH);
    let powers = [1.0f64, 2.0, 0.5, -1.0, 0.0, 3.0];
    let mut qkv = planted(4, 2 * context * 3 * width);
    for (row, parts) in qkv.chunks_exact_mut(3 * width).enumerate() {
        let place = row % context;
        parts[..2].copy_from_slice(&[(powers[row] * 2f64.sqrt()) as f32, 0.0]);
        parts[width..2 * width].copy_from_slice(&[((place + 1) as f32).ln(), 0.0, 0.0, 0.0]);
    }
    let mut weights = vec![f32::NAN; 2 * heads * context * context];
    reference::attention_forward_weights(&qkv, &mut weights, heads, context, width);
    let mut plain = Vec::new();
    for window in powers.chunks_exact(context) {
        for head in 0..heads {
            for (place, &power) in window.iter().enumerate() {
                let power = if head == 0 { power } else { 0.0 };
                let weight = |index: usize| (index as f64).powf(power);
                let sum: f64 = (1..=place + 1).map(weight).sum();
                plain.extend((1..=place + 1).map(|index| weight(index) / sum));
                plain.resize(plain.len() + context - place - 1, 0.0);
            }
        }
    }
    close("attention_forward_weights", &weights, &plain, 1e-6);
    held.push(Kernel::AttentionForwardWeights);

    // Give future positions nonzero weights. Causal mixing must still skip them.
    let weights = Stream::new(5).floats(2 * heads * context * context, 0.0, 1.0);
    let mut out = vec![f32::NAN; 2 * context * width];
    reference::attention_forward_mix(&weights, &qkv, &mut out, heads, context, width);
    let mut plain = Vec::new();
    for (w, rows) in qkv.chunks_exact(context * 3 * width).enumerate() {
        for place in 0..context {
            for channel in 0..width {
                let head = channel / (width / heads);
                let start = ((w * heads + head) * context + place) * context;
                let values = rows
                    .chunks_exact(3 * width)
                    .map(|row| row[2 * width + channel]);
                let active = weights[start..=start + place].iter();
                plain.push(
                    active
                        .zip(values)
                        .map(|(&weight, value)| f64::from(weight) * f64::from(value))
                        .sum(),
                );
            }
        }
    }
    close("attention_forward_mix", &out, &plain, 1e-6);
    held.push(Kernel::AttentionForwardMix);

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

    // One fresh parameter, one with accumulated moments.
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
    // m = 0.9 m₀ + 0.1 g and v = 0.95 v₀ + 0.05 g².
    let moved = [0.05, 0.065];
    let squared = [0.0125_f64, 0.041125];
    let expected = [0, 1].map(|i| {
        f64::from(parameters[i]) * 0.999 - moved[i] / ((squared[i] / 0.05).sqrt() + epsilon)
    });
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
    close("adamw_step", &parameters, &expected, 1e-6);
    close("adamw_step's first moment", &first, &moved, 1e-7);
    close("adamw_step's second moment", &second, &squared, 1e-7);
    assert!((parameters[0] - 0.899).abs() < 1e-6, "{}", parameters[0]);
    held.push(Kernel::AdamwStep);

    assert_eq!(
        held,
        running(Direction::Forward),
        "every forward kernel was held to its formula"
    );
}

/// Central differences of the fp64 weighted sum of fp32 results. On these inputs the
/// cubic term contributes < 4e-4 (h² / 6 times a third derivative below 10).
/// Rounding contributes roughly 1e-5 / (2h) ≈ 3e-4. The 2e-3 limit leaves room
/// for both errors while rejecting even one displaced attention gradient.
const STEP: f32 = 1.0 / 64.0;
const TOLERANCE: f64 = 2e-3;

fn weighed(weights: &[f32], stored: &[f32]) -> f64 {
    assert_eq!(weights.len(), stored.len());
    weights
        .iter()
        .zip(stored)
        .map(|(weight, stored)| f64::from(*weight) * f64::from(*stored))
        .sum()
}

fn check(
    what: &str,
    point: &[f32],
    gradient: &[f32],
    mut scalar: impl FnMut(&[f32]) -> f64,
) -> Result<(), String> {
    assert_eq!(point.len(), gradient.len(), "{what}");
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
        if !apart.is_finite() || apart > TOLERANCE {
            return Err(format!(
                "{what}, element {at}: the gradient {} lies {apart:.3e} from the finite difference {slope}",
                gradient[at]
            ));
        }
    }
    Ok(())
}

const HEADS: usize = 2;
const CONTEXT: usize = 3;
const WIDTH: usize = 4;

fn attention(qkv: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let rows = qkv.len() / (3 * WIDTH);
    let mut weights = vec![0.0; rows * HEADS * CONTEXT];
    reference::attention_forward_weights(qkv, &mut weights, HEADS, CONTEXT, WIDTH);
    let mut seen = vec![0.0; rows * WIDTH];
    reference::attention_forward_mix(&weights, qkv, &mut seen, HEADS, CONTEXT, WIDTH);
    (weights, seen)
}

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

fn small_step() -> (Plan, Moment) {
    let sizes = Sizes {
        vocabulary: 11,
        context: 5,
        layers: 2,
        heads: 2,
        width: 8,
        dropout: 0.25,
        batch: 2,
    };
    let plan = Plan::of(&sizes, MOMENTS, 40, sizes.batch);
    let moment = plan.moment(0, 58, 3, reference::adamw_numbers(3e-3, 0.9, 0.95, 0.01, 4));
    (plan, moment)
}

fn planted(seed: u64, count: usize) -> Vec<f32> {
    Stream::new(seed).floats(count, -1.0, 1.0)
}

fn gelu_loss(input: &[f32], upstream: &[f32]) -> f64 {
    let mut out = vec![0.0; input.len()];
    reference::gelu_forward(input, &mut out);
    weighed(upstream, &out)
}

#[test]
fn each_kernels_cpu_reference_backward_matches_finite_differences_within_its_stated_tolerance()
-> Result<(), String> {
    let mut held = Vec::new();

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
    check("embed_backward_tokens", &table, &on_table, |table| {
        embedded(table, &places)
    })?;
    held.push(Kernel::EmbedBackwardTokens);
    let mut on_places = vec![0.0; places.len()];
    reference::embed_backward_places(&upstream, &mut on_places, width, context);
    check("embed_backward_places", &places, &on_places, |places| {
        embedded(&table, places)
    })?;
    held.push(Kernel::EmbedBackwardPlaces);

    let (input, upstream, key) = (
        planted(13, 24),
        planted(14, 24),
        reference::dropout_key(58, 1, 0),
    );
    let dropout = |input: &[f32]| {
        let (mut mask, mut out) = (vec![0.0; 24], vec![0.0; 24]);
        reference::dropout_forward(input, &mut mask, &mut out, key, 0.75);
        (mask, weighed(&upstream, &out))
    };
    let (mask, _) = dropout(&input);
    let mut on_input = vec![0.0; 24];
    reference::multiply(&upstream, &mask, &mut on_input);
    check("multiply", &input, &on_input, |input| dropout(input).1)?;
    held.push(Kernel::Multiply);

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
    check("layer_norm_backward_input", &input, &on_input, |input| {
        normed(input, &gain, &bias).0
    })?;
    held.push(Kernel::LayerNormBackwardInput);
    let (mut on_gain, mut on_bias) = (vec![0.0; width], vec![0.0; width]);
    reference::layer_norm_backward_parameters(
        &upstream,
        &stored,
        &mut on_gain,
        &mut on_bias,
        width,
    );
    check(
        "layer_norm_backward_parameters, the gain",
        &gain,
        &on_gain,
        |gain| normed(&input, gain, &bias).0,
    )?;
    check(
        "layer_norm_backward_parameters, the bias",
        &bias,
        &on_bias,
        |bias| normed(&input, &gain, bias).0,
    )?;
    held.push(Kernel::LayerNormBackwardParameters);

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
    check("linear_backward_input", &input, &on_input, |input| {
        product(input, &weight, &bias)
    })?;
    held.push(Kernel::LinearBackwardInput);
    let mut on_weight = vec![0.0; weight.len()];
    reference::linear_backward_weight(&upstream, &input, &mut on_weight, inputs, outputs);
    check("linear_backward_weight", &weight, &on_weight, |weight| {
        product(&input, weight, &bias)
    })?;
    held.push(Kernel::LinearBackwardWeight);
    let mut on_bias = vec![0.0; outputs];
    reference::linear_backward_bias(&upstream, &mut on_bias, outputs);
    check("linear_backward_bias", &bias, &on_bias, |bias| {
        product(&input, &weight, bias)
    })?;
    held.push(Kernel::LinearBackwardBias);

    // Check the mix independently, then differentiate through the complete attention.
    let rows = 2 * CONTEXT;
    let (qkv, upstream) = (planted(23, rows * 3 * WIDTH), planted(24, rows * WIDTH));
    let weights = Stream::new(25).floats(rows * HEADS * CONTEXT, 0.0, 1.0);
    let mut on_weights = vec![0.0; weights.len()];
    reference::attention_backward_weights(&upstream, &qkv, &mut on_weights, HEADS, CONTEXT, WIDTH);
    check(
        "attention_backward_weights",
        &weights,
        &on_weights,
        |weights| {
            let mut seen = vec![0.0; rows * WIDTH];
            reference::attention_forward_mix(weights, &qkv, &mut seen, HEADS, CONTEXT, WIDTH);
            weighed(&upstream, &seen)
        },
    )?;
    held.push(Kernel::AttentionBackwardWeights);
    check(
        "attention_backward_softmax and attention_backward_qkv",
        &qkv,
        &attention_back(&upstream, &qkv),
        |qkv| weighed(&upstream, &attention(qkv).1),
    )?;
    held.push(Kernel::AttentionBackwardSoftmax);
    held.push(Kernel::AttentionBackwardQkv);

    let (input, upstream) = (Stream::new(26).floats(16, -2.0, 2.0), planted(27, 16));
    let mut on_input = vec![0.0; 16];
    reference::gelu_backward(&upstream, &input, &mut on_input);
    check("gelu_backward", &input, &on_input, |input| {
        gelu_loss(input, &upstream)
    })?;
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
    check(
        "softmax_cross_entropy",
        &scores,
        &mean_loss(&scores).1,
        |scores| mean_loss(scores).0,
    )?;
    held.push(Kernel::SoftmaxCrossEntropy);

    held.sort();
    assert_eq!(
        held,
        running(Direction::Backward),
        "every backward kernel was held to finite differences"
    );

    // Holding the moment fixed keeps the dropout masks unchanged across perturbations.
    let (plan, moment) = small_step();
    let mut memory = Memory::of(&plan);
    memory.words[plan.tokens] = Stream::new(29).words(40, plan.sizes.vocabulary);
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
            check(
                &format!("the step's gradient on {}", tensor.name),
                &parameters[at..=at],
                &[stored],
                along,
            )?;
        }
    }
    Ok(())
}

#[test]
fn a_planted_wrong_gradient_fails_the_check() {
    // GELU's gradient with its second term left out: the share below x alone.
    let (input, upstream) = (Stream::new(26).floats(16, -2.0, 2.0), planted(27, 16));
    let scalar = |input: &[f32]| gelu_loss(input, &upstream);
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
    let (qkv, upstream) = (planted(23, 6 * 3 * WIDTH), planted(24, 6 * WIDTH));
    let scalar = |qkv: &[f32]| weighed(&upstream, &attention(qkv).1);
    let mut gradient = attention_back(&upstream, &qkv);
    assert_eq!(check("the attention", &qkv, &gradient, scalar), Ok(()));
    gradient[41] += 5.0 * TOLERANCE as f32;
    let failed = check("the attention", &qkv, &gradient, scalar).expect_err("a wrong element");
    assert!(failed.starts_with("the attention, element 41:"), "{failed}");

    gradient[41] = f32::NAN;
    assert!(check("the attention", &qkv, &gradient, scalar).is_err());
}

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

    // Dropout adds two launches around the blocks and six per block.
    assert_eq!((settings.layers, settings.dropout), (2, 0.1));
    assert_eq!((plan.launches.len(), plan.forward), (93, 34));
    for layers in 0..4 {
        let mut sizes = settings.sizes(256);
        sizes.layers = layers;
        assert_eq!(
            Plan::of(&sizes, MOMENTS, 10_000, 16).launches.len(),
            15 + 39 * layers
        );
        sizes.dropout = 0.0;
        let dry = Plan::of(&sizes, MOMENTS, 10_000, 16);
        assert_eq!(dry.launches.len(), 13 + 33 * layers);
        assert!(
            !dry.kernels().contains(&Kernel::DropoutForward)
                && !dry.kernels().contains(&Kernel::Multiply)
        );
    }

    let mut launched = plan.kernels();
    launched.sort();
    assert_eq!(launched, Kernel::ALL);

    use rust_step::plan::Argument::{Floats, FloatsOut, FloatsUpdated};
    use std::collections::{BTreeMap, BTreeSet};
    // Only the optimizer spans the model. Other launches touch at most one part of one block.
    let parts: BTreeMap<_, _> = plan
        .layout
        .tensors
        .iter()
        .map(|t| (t.first, t.name.rsplit_once('.').unwrap().0))
        .collect();
    let mut whole = Vec::new();
    for launch in &plan.launches {
        let mut touched = BTreeSet::new();
        let mut updates_model = false;
        for &argument in &launch.arguments {
            let (Floats(span) | FloatsOut(span) | FloatsUpdated(span)) = argument else {
                continue;
            };
            if span.len == plan.layout.elements && matches!(argument, FloatsUpdated(_)) {
                updates_model = true;
            }
            if ![plan.parameters, plan.gradients].contains(&span.buffer) {
                continue;
            }
            if span.len == plan.layout.elements {
                assert_eq!(launch.kernel, Kernel::AdamwStep);
            } else {
                let part = parts[&span.first];
                if part.starts_with("blocks.") {
                    touched.insert(part);
                }
            }
        }
        if updates_model {
            whole.push(launch.kernel);
        }
        assert!(
            touched.len() <= 1,
            "{:?} touches {touched:?}",
            launch.kernel
        );
    }
    assert_eq!(whole, [Kernel::AdamwStep]);

    // As in the card proof, output buffers start poisoned to catch partial writes.
    let (small_plan, moment) = small_step();
    let cases = planted::cases(&small_plan, &moment, "small");
    let mut planted_kernels: Vec<Kernel> = cases.iter().map(|case| case.kernel).collect();
    planted_kernels.sort();
    planted_kernels.dedup();
    assert_eq!(planted_kernels, Kernel::ALL);
    for case in cases {
        let mut arguments = case.arguments;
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
    let plan = larger_plan();
    assert_eq!((plan.launches.len(), plan.kernels().len()), (132, 23));

    // Across four steps the optimizer alone takes as long as all other launches together.
    let mut taken = vec![4.0; plan.launches.len()];
    taken[131] = 4.0 * 131.0;
    let lines = profile::lines(&plan, &taken, 4);

    let mut kernels: Vec<Kernel> = lines.iter().map(|line| line.kernel).collect();
    kernels.sort();
    assert_eq!(kernels, Kernel::ALL);
    assert_eq!(lines.iter().map(|line| line.launches).sum::<usize>(), 132);
    assert!((lines.iter().map(|line| line.share).sum::<f64>() - 1.0).abs() < 1e-12);
    // Ties are ordered by first launch.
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

    let sizes = Sizes {
        dropout: 0.0,
        ..plan.sizes
    };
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
fn the_cpu_reference_step_lowers_the_loss_on_the_tiny_settings() {
    const STEPS: usize = 4;
    let settings = tiny();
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

    let mut losses = [0.; STEPS + 1];
    for (step, loss) in losses.iter_mut().enumerate() {
        if step == STEPS {
            run::forward(&mut memory, &plan, &moment(step)).unwrap();
        } else {
            run::step(&mut memory, &plan, &moment(step)).unwrap();
        }
        *loss = run::loss(&mut memory, &plan).unwrap();
    }

    // A model that starts from nothing names every byte alike: its loss is about ln(256) = 5.545.
    assert!(
        (losses[0] - 256f64.ln()).abs() < 0.2,
        "the first loss is {}",
        losses[0]
    );
    assert!(losses.iter().all(|loss| loss.is_finite()), "{losses:?}");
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
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert!(
            stdout.starts_with("launches a step 93 (23 kernels,"),
            "{stdout}"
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
    let parameters = planted(31, layout.elements);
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
    let mut remaining = header;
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
        (_, remaining) = remaining
            .split_once(&format!("\"{name}\":"))
            .unwrap_or_else(|| panic!("{name} missing or out of order"));
    }
    assert_eq!(
        named.len(),
        expected.len(),
        "the header names the model's tensors and no other"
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

fn threads_of(plan: &Plan, kernel: Kernel) -> Vec<usize> {
    plan.launches
        .iter()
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

fn built() -> PathBuf {
    tree().join("components/cuda-kernels/built")
}

fn ptx(name: &str) -> String {
    std::fs::read_to_string(built().join(name)).unwrap_or_else(|why| panic!("{name}: {why}"))
}

#[track_caller]
fn check_module(name: String, kernel: Kernel) -> String {
    let text = ptx(&name);
    let module =
        Module::new(text.as_bytes(), Arch::SM_89).unwrap_or_else(|why| panic!("{name}: {why}"));
    assert!(module.is_text(), "{name}");
    let entries = module.entries();
    let [entry] = entries.as_slice() else {
        panic!("{name}: expected one entry, found {entries:?}");
    };
    assert_eq!(entry.name, kernel.name(), "{name}");
    assert_eq!(entry.parameters, kernel.declared(), "{name}");
    text
}

fn check_kept(suffix: &str, known: impl Fn(&str) -> bool) {
    for entry in std::fs::read_dir(built()).unwrap() {
        let name = entry.unwrap().file_name();
        if let Some(stem) = name.to_string_lossy().strip_suffix(suffix) {
            assert!(known(stem), "unrecognized module {name:?}");
        }
    }
}

#[test]
fn every_kernel_of_the_step_is_kept_built_for_sm_89_and_its_entry_is_named_in_the_step() {
    for kernel in tiny_plan(&tiny()).kernels() {
        check_module(kernel.kept_file(), kernel);
    }
    check_kept(".rust.sm_89.ptx", |name| {
        name == "fused_cross_entropy" || Kernel::named(name).is_some()
    });
}

#[test]
fn each_remade_form_is_kept_for_sm_89_under_its_kernels_entry_and_parameters() {
    for form in Remade::ALL {
        let text = check_module(form.kept_file(), form.kernel());
        let name = form.name();
        assert_eq!(Kernel::named(name), None);
        assert!(
            Kernel::ALL.iter().all(|k| !name.contains(k.name())),
            "{name}"
        );
        assert_eq!(Remade::named(name), Some(form));
        assert_eq!(text.contains(".shared "), form.shared_memory(), "{name}");
    }
    check_kept(".candidate.sm_89.ptx", |name| Remade::named(name).is_some());
}

fn odd_plan() -> Plan {
    let mut sizes = tiny().sizes(43);
    (
        sizes.context,
        sizes.layers,
        sizes.heads,
        sizes.width,
        sizes.batch,
    ) = (5, 1, 3, 12, 3);
    Plan::of(&sizes, MOMENTS, 43, 3)
}

#[test]
fn a_kernel_that_sums_by_lanes_is_launched_a_warp_for_each_tile_row_or_line_it_stores() {
    use Kernel::*;
    let lanes: Vec<_> = Kernel::ALL
        .into_iter()
        .filter(|k| ptx(&k.kept_file()).contains("shfl.sync"))
        .collect();
    assert_eq!(
        lanes,
        [
            LayerNormForward,
            LayerNormBackwardInput,
            LayerNormBackwardParameters,
            LinearBackwardWeight,
            LinearBackwardBias,
            AttentionForwardWeights,
        ]
    );

    let large = larger_plan();
    let odd = odd_plan();
    for (plan, kernel, count, warps) in [
        (&large, LayerNormForward, 7, 1024),
        (&large, LayerNormBackwardInput, 7, 1024),
        (&large, LayerNormBackwardParameters, 7, 20),
        (&large, AttentionForwardWeights, 3, 2048),
        (&odd, LayerNormBackwardParameters, 3, 3),
        (&odd, AttentionForwardWeights, 1, 45),
        (&odd, LayerNormForward, 3, 15),
    ] {
        assert_eq!(
            threads_of(plan, kernel),
            vec![32 * warps; count],
            "{kernel:?}"
        );
    }
    let warps = |n: usize| 32 * n;
    let weight = [64 * 20, 20 * 80, 80 * 20, 20 * 20, 60 * 20];
    assert_eq!(
        threads_of(&large, LinearBackwardWeight)[..5],
        weight.map(warps)
    );
    assert_eq!(
        threads_of(&large, LinearBackwardBias)[..4],
        [10, 40, 10, 30].map(warps)
    );
    assert_eq!(threads_of(&large, LinearBackwardInput)[0], 1024 * 80);
    assert_eq!(threads_of(&odd, LinearBackwardWeight)[0], 32 * 11 * 3);
    assert_eq!(
        threads_of(&odd, LinearBackwardBias),
        [2, 6, 2, 5].map(warps)
    );
}

#[test]
fn the_product_with_a_weight_is_launched_a_thread_for_each_output_of_each_eight_rows() {
    let kernel = Kernel::LinearForward;
    // The first eight products cover a full tile. The last handles an edge.
    let text = ptx(&kernel.kept_file());
    assert_eq!(text.matches("fma.rn.f32").count(), FORWARD_ROWS + 1);
    let large = threads_of(&larger_plan(), kernel);
    assert_eq!(large.len(), 13);
    assert_eq!(
        large[..4],
        [240, 80, 320, 80].map(|outputs: usize| 128 * outputs)
    );
    assert_eq!(large[12], 128 * 256);
    assert_eq!(
        threads_of(&odd_plan(), kernel),
        [36, 12, 48, 12, 43].map(|outputs: usize| 2 * outputs)
    );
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
