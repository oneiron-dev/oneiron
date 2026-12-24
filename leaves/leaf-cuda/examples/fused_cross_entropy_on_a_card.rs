//! The program of `components/cuda-kernels/proof/on_a_card.sh`: on a machine with a card, loads each kept form of
//! the fused cross-entropy kernel, launches it on three shapes, compares each with the CPU reference and times it.
//! Before each form's launch on each shape the loss buffer is filled with NaN (`leaf_cuda::parity`): a row the form
//! leaves alone reads NaN and its parity fails, whatever the form before it stored there.
//!
//! Arguments: the tolerance (the script states it, with its reason, before any run), then one `<form>=<path of a
//! PTX file>` for each form. It prints, for each form and shape, one line
//! `parity <form> <shape> max_abs_diff <x> tolerance <t> ok|FAILED`, then one line
//! `time <form> <shape> median <m> us spread <p10>-<p90> us`. It judges no time.
//! Exit 0: every parity held. 1: a parity failed. 2: it could not run to its end (no card, no driver, a refusal).

use std::error::Error;
use std::process::ExitCode;
use std::time::Instant;

use leaf_cuda::{
    Arch, Arg, Buffer, Card, Function, Module, Refusal, Shape, Stream, parity, reference,
};

/// The kernel's name in both forms.
const ENTRY: &str = "fused_cross_entropy";
/// What one block of the kernel takes: one warp, 16 rows.
const THREADS: u32 = 32;
const ROWS_A_BLOCK: usize = 16;
/// The three shapes: rows, width, vocabulary. The second has a vocabulary that is no multiple of the kernel's
/// block of 8 entries (and rows that are no multiple of 16), and a small one, so that an entry wrongly left out or
/// taken in at its edge moves a loss far beyond the tolerance; the third is the widest the tolerance is stated for.
const SHAPES: [(usize, usize, usize); 3] = [(16, 64, 64), (40, 128, 43), (256, 256, 8192)];
/// The planted inputs lie in [-AMPLITUDE, AMPLITUDE]: the script's tolerance is stated for this bound.
const AMPLITUDE: f32 = 0.25;
const WARM_LAUNCHES: usize = 20;
const TIMED_LAUNCHES: usize = 200;

/// One shape on the card, with what the CPU reference says of it.
struct Case {
    label: String,
    inputs: Inputs,
    loss: Buffer<f32>,
    expected: Vec<f32>,
}

/// What a launch reads of one shape: its sizes and its planted inputs on the card.
struct Inputs {
    width: u32,
    vocab: u32,
    blocks: u32,
    hidden: Buffer<u16>,
    embedding: Buffer<u16>,
    targets: Buffer<u32>,
}

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(why) => {
            eprintln!("on a card: cannot run to the end: {why}");
            ExitCode::from(2)
        }
    }
}

/// Whether every parity held.
fn run() -> Result<bool, Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let tolerance_text = args
        .next()
        .ok_or("usage: <tolerance> <form>=<ptx file>...")?;
    let tolerance: f32 = tolerance_text.parse()?;
    let mut forms = Vec::new();
    for arg in args {
        let (form, path) = arg
            .split_once('=')
            .ok_or("a form is given as <form>=<ptx file>")?;
        let module = Module::new(&std::fs::read(path)?, Arch::SM_89)?;
        forms.push((form.to_owned(), module));
    }
    if forms.is_empty() {
        return Err("no form was given".into());
    }

    let card = Card::open(0)?;
    let stream = card.stream()?;
    let mut cases = Vec::new();
    for (rows, width, vocab) in SHAPES {
        cases.push(case(&card, rows, width, vocab)?);
    }
    let mut loaded = Vec::new();
    for (form, module) in &forms {
        loaded.push((form.as_str(), card.load(module)?));
    }

    let mut all_held = true;
    for (form, module) in &loaded {
        let function = module.function(ENTRY)?;
        for case in &mut cases {
            // The loss buffer is filled with NaN before this form's launch: a row the form does not store reads NaN
            // and fails, not the loss the form before it stored.
            let judged =
                parity::launch_on_nan(&mut case.loss, &case.expected, tolerance, |loss| {
                    launch(&function, &stream, &case.inputs, loss)
                })?;
            all_held &= judged.held();
            println!(
                "parity {form} {} max_abs_diff {:.3e} tolerance {tolerance_text} {}",
                case.label,
                judged.worst(),
                judged.verdict()
            );
        }
    }

    for (form, module) in &loaded {
        let function = module.function(ENTRY)?;
        for case in &cases {
            for _ in 0..WARM_LAUNCHES {
                launch(&function, &stream, &case.inputs, &case.loss)?;
            }
            let mut micros = Vec::with_capacity(TIMED_LAUNCHES);
            for _ in 0..TIMED_LAUNCHES {
                let start = Instant::now();
                launch(&function, &stream, &case.inputs, &case.loss)?;
                micros.push(start.elapsed().as_secs_f64() * 1e6);
            }
            micros.sort_by(f64::total_cmp);
            let at = |tenths: usize| micros[(TIMED_LAUNCHES - 1) * tenths / 10];
            println!(
                "time {form} {} median {:.1} us spread {:.1}-{:.1} us",
                case.label,
                at(5),
                at(1),
                at(9)
            );
        }
    }
    Ok(all_held)
}

/// Plants one shape: bf16 inputs on the card, and the reference's loss of the very same bf16 values.
fn case(card: &Card, rows: usize, width: usize, vocab: usize) -> Result<Case, Refusal> {
    let hidden = planted(rows * width, 1 + rows as u64);
    let embedding = planted(vocab * width, 2 + vocab as u64);
    let targets: Vec<u32> = (0..rows)
        .map(|row| ((row * 7919 + 13) % vocab) as u32)
        .collect();
    let widened = |bits: &[u16]| {
        bits.iter()
            .map(|b| reference::from_bf16(*b))
            .collect::<Vec<f32>>()
    };
    let expected = reference::fused_cross_entropy(
        &widened(&hidden),
        &widened(&embedding),
        &targets,
        width,
        vocab,
    )?;
    Ok(Case {
        label: format!("rows{rows}_width{width}_vocab{vocab}"),
        inputs: Inputs {
            width: width as u32,
            vocab: vocab as u32,
            blocks: rows.div_ceil(ROWS_A_BLOCK) as u32,
            hidden: card.buffer_of(&hidden)?,
            embedding: card.buffer_of(&embedding)?,
            targets: card.buffer_of(&targets)?,
        },
        loss: card.buffer(rows)?,
        expected,
    })
}

/// `count` values in [-AMPLITUDE, AMPLITUDE], rounded to bf16, the same on every run.
fn planted(count: usize, seed: u64) -> Vec<u16> {
    let mut state = seed;
    let mut next = || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let unit = (state >> 40) as f32 / (1u64 << 24) as f32;
        reference::to_bf16((unit * 2.0 - 1.0) * AMPLITUDE)
    };
    (0..count).map(|_| next()).collect()
}

/// One launch of the kernel on one shape, storing its losses in `loss`, waited for.
fn launch(
    function: &Function<'_>,
    stream: &Stream,
    inputs: &Inputs,
    loss: &Buffer<f32>,
) -> Result<(), Refusal> {
    let [hidden, hidden_len] = inputs.hidden.slice();
    let [embedding, embedding_len] = inputs.embedding.slice();
    let [targets, targets_len] = inputs.targets.slice();
    let [loss, loss_len] = loss.slice();
    let args = [
        hidden,
        hidden_len,
        embedding,
        embedding_len,
        targets,
        targets_len,
        loss,
        loss_len,
        Arg::u32(inputs.width),
        Arg::u32(inputs.vocab),
    ];
    let shape = Shape {
        grid: [inputs.blocks, 1, 1],
        block: [THREADS, 1, 1],
        shared_bytes: 0,
    };
    function.launch(stream, shape, &args)?;
    stream.wait()
}
