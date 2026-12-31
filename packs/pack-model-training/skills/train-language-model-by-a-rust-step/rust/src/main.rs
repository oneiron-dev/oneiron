//! Train row 3's small language model by a Rust step on a card.
//!
//!     rust-step PINS DATA SETTINGS CHECKPOINTS OUT [options]
//!
//! PINS, DATA, SETTINGS, CHECKPOINTS and OUT are row 3's (`train-language-model/scripts/train.py`): the list of pins
//! of the training part and its folder, a settings file, the folder of this run's checkpoints, the folder of the
//! result (`model.safetensors`, `vocabulary.json`, `config.json` in row 3's form, and `report.json`). Options:
//!
//!     --kernels DIR    the kept built kernels (default: components/cuda-kernels/built, from the worktree root)
//!     --card INDEX     the card (default 0)
//!     --reference      run the step on its CPU reference, with no card: for proofs only, never a time to compare
//!     --steps N        that many steps instead of the settings' (a proof's few steps)
//!     --start DIR      start from DIR/model.safetensors (row 3's form) instead of from nothing
//!     --batches FILE   the window starts of every step's batch (u32, low byte first), instead of this recipe's order
//!     --loss-after     after the last step, the loss of the next batch with nothing updated
//!     --remade NAMES   remade forms of kernels (`kernels::Remade`, commas between) in their kernels' places: the
//!                      candidates of the card proof, which the step does not launch unless they are named
//!
//! Three more forms, all on a card, for the card proof:
//!
//!     rust-step parity DIR [--remade NAMES] <kernel>:<forward|backward>=<tolerance>...
//!                                                each kept kernel against its CPU reference; with --remade, each
//!                                                form named, alone, against the reference of its kernel
//!     rust-step refused-load                     a planted broken module, and the driver's log
//!     rust-step profile PINS DATA SETTINGS DIR STEPS [NAMES]
//!                                                each kernel's share of the step's time (NAMES: remade forms)
//!
//! Exit 0: done (parity: every parity held). 1: a fault, in one line (parity: a parity failed). 2: a card proof
//! could not run to its end.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use leaf_cuda::{Arch, Card, Module, Refusal};
use rust_step::kernels::{Direction, Kernel, Remade};
use rust_step::on_card::{self, BLOCK, Modules, OnCard};
use rust_step::on_cpu::Memory;
use rust_step::plan::{Moments, Plan, Sizes};
use rust_step::run::{self, Fault, Stepper};
use rust_step::settings::Settings;
use rust_step::{data, planted, profile, reference, result};
use serde_json::{Value, json};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (outcome, cannot) = match args.first().map(String::as_str) {
        Some("parity") => (parity(&args[1..]), 2),
        Some("refused-load") => (refused_load(), 2),
        Some("profile") => (profiled(&args[1..]), 2),
        _ => (train(&args).map(|()| true), 1),
    };
    match outcome {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(why) => {
            eprintln!("rust-step: {why}");
            ExitCode::from(cannot)
        }
    }
}

/// What a training run was asked.
struct Asked {
    pins: PathBuf,
    data: PathBuf,
    settings: PathBuf,
    checkpoints: PathBuf,
    out: PathBuf,
    kernels: PathBuf,
    card: u32,
    reference: bool,
    steps: Option<usize>,
    start: Option<PathBuf>,
    batches: Option<PathBuf>,
    loss_after: bool,
    remade: Vec<Remade>,
}

impl Asked {
    fn read(args: &[String]) -> Result<Asked, Fault> {
        let usage = "usage: rust-step PINS DATA SETTINGS CHECKPOINTS OUT [--kernels DIR] [--card INDEX] \
                     [--reference] [--steps N] [--start DIR] [--batches FILE] [--loss-after] \
                     [--remade NAMES]";
        let mut places = Vec::new();
        let mut asked = Asked {
            pins: PathBuf::new(),
            data: PathBuf::new(),
            settings: PathBuf::new(),
            checkpoints: PathBuf::new(),
            out: PathBuf::new(),
            kernels: PathBuf::from("components/cuda-kernels/built"),
            card: 0,
            reference: false,
            steps: None,
            start: None,
            batches: None,
            loss_after: false,
            remade: Vec::new(),
        };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let mut value = || args.next().ok_or(usage);
            match arg.as_str() {
                "--kernels" => asked.kernels = PathBuf::from(value()?),
                "--card" => asked.card = value()?.parse()?,
                "--reference" => asked.reference = true,
                "--steps" => asked.steps = Some(value()?.parse()?),
                "--start" => asked.start = Some(PathBuf::from(value()?)),
                "--batches" => asked.batches = Some(PathBuf::from(value()?)),
                "--loss-after" => asked.loss_after = true,
                "--remade" => asked.remade = Remade::stack(value()?)?,
                option if option.starts_with("--") => return Err(usage.into()),
                place => places.push(PathBuf::from(place)),
            }
        }
        let [pins, data, settings, checkpoints, out] =
            <[PathBuf; 5]>::try_from(places).map_err(|_| usage)?;
        if asked.reference && !asked.remade.is_empty() {
            return Err(
                "a remade form is a kernel on a card, and --reference launches none: name one or the other"
                    .into(),
            );
        }
        Ok(Asked {
            pins,
            data,
            settings,
            checkpoints,
            out,
            ..asked
        })
    }
}

/// What a run of steps leaves.
struct Ran {
    seconds: f64,
    loss: f64,
    after: Option<f64>,
    parameters: Vec<f32>,
}

fn read(path: &Path) -> Result<Vec<u8>, Fault> {
    Ok(std::fs::read(path).map_err(|why| format!("{}: {why}", path.display()))?)
}

fn train(args: &[String]) -> Result<(), Fault> {
    let asked = Asked::read(args)?;
    let (settings_bytes, pins_bytes) = (read(&asked.settings)?, read(&asked.pins)?);
    let mut settings = Settings::read(&String::from_utf8_lossy(&settings_bytes))
        .map_err(|why| format!("{}: {why}", asked.settings.display()))?;
    // --steps stops at a prefix. The learning-rate curve still belongs to the
    // settings file, so even a stop after warmup keeps the same first steps.
    let last = asked.steps.filter(|n| *n > 0).unwrap_or(settings.steps);
    settings.used["steps"] = json!(last);
    let mut run = data::sha256_hex(&[settings_bytes, pins_bytes].concat());

    // Before the timed span: the data, the batches of every step, the list of the step, the starting weights.
    let files = data::read_files(&asked.pins, &asked.data)?;
    let (parts, vocabulary) = data::tokens_of(settings.tokenizer, &files)?;
    let (tokens, starts) = data::windows(&parts, settings.context);
    let batches = last + usize::from(asked.loss_after);
    let chosen = match &asked.batches {
        Some(path) => {
            let bytes = read(path)?;
            run.push_str(&format!(":batches:{}", data::sha256_hex(&bytes)));
            data::given_batches(&bytes, settings.batch, settings.context, tokens.len())
                .map_err(|why| format!("{}: {why}", path.display()))?
        }
        None => data::batches(&starts, settings.batch, settings.seed, 0, batches)?,
    };
    if chosen.len() < batches * settings.batch {
        return Err(
            format!("the batches handed in are fewer than the {batches} this run reads").into(),
        );
    }
    let sizes = settings.sizes(vocabulary);
    let plan = Plan::of(&sizes, settings.moments(), tokens.len(), chosen.len()).with(&asked.remade);
    let start = match &asked.start {
        Some(folder) => {
            let path = folder.join("model.safetensors");
            let bytes = read(&path)?;
            run.push_str(&format!(":start:{}", data::sha256_hex(&bytes)));
            Some(
                result::read_weights(&plan.layout, &bytes)
                    .map_err(|why| format!("{}: {why}", path.display()))?,
            )
        }
        None => None,
    };
    let checkpoint = result::latest(&asked.checkpoints, &run, plan.layout.elements, last)?;
    let from_step = checkpoint.as_ref().map_or(0, |state| state.step);
    // No kernel of the step takes shared memory; a remade form may hold a tile in it, and the line then names it.
    let shared = asked.remade.iter().find(|form| form.shared_memory());
    println!(
        "launches a step {} ({} kernels, none a whole layer, in blocks of {BLOCK} threads with {})",
        plan.launches.len(),
        plan.kernels().len(),
        shared.map_or_else(
            || String::from("no shared memory"),
            |form| format!("a tile in shared memory for {} alone", form.name())
        )
    );

    let mut loads = Vec::new();
    let (device, ran) = if asked.reference {
        let mut memory = Memory::of(&plan);
        let ran = steps(
            &mut memory,
            &plan,
            &settings,
            &asked,
            &run,
            start,
            checkpoint,
            last,
            &tokens,
            &chosen,
        )?;
        (String::from("the cpu reference"), ran)
    } else {
        let card = Card::open(asked.card)?;
        let modules = Modules::load(&card, &asked.kernels, &asked.remade)?;
        loads = said_loads(&modules);
        let mut on = OnCard::new(&card, &modules, &plan)?;
        let ran = steps(
            &mut on, &plan, &settings, &asked, &run, start, checkpoint, last, &tokens, &chosen,
        )?;
        (format!("a card {}", card.arch()), ran)
    };

    // The result, in row 3's form.
    let counts = data::counts(&parts, vocabulary);
    let vocabulary_file = result::vocabulary(settings.tokenizer, &counts);
    let config = result::config(&settings, vocabulary);
    let written = [
        (
            "model.safetensors",
            result::weights(&plan.layout, &ran.parameters),
        ),
        (
            "vocabulary.json",
            result::json_text(&vocabulary_file).into_bytes(),
        ),
        ("config.json", result::json_text(&config).into_bytes()),
    ];
    let mut pins = Vec::new();
    for (name, bytes) in &written {
        result::write_whole(&asked.out.join(name), bytes)?;
        pins.push(result::pin_of(name, bytes));
    }
    let completed = last - from_step;
    let seen = completed * settings.batch * settings.context;
    let report = json!({
        "program": concat!("rust-step ", env!("CARGO_PKG_VERSION")),
        "device": device,
        "settings": settings.used,
        "parameters": plan.layout.elements,
        "from_step": from_step,
        "training_loss": ran.loss,
        "loss_after": ran.after,
        "launches_a_step": plan.launches.len(),
        "remade": asked.remade.iter().map(|form| form.name()).collect::<Vec<_>>(),
        "modules": loads,
        // The loop's own timer: from before its first step to after its last, the checkpoints' writing in it.
        "timer": {
            "seconds": ran.seconds,
            "steps": completed,
            "tokens": seen,
            "tokens_a_second": seen as f64 / ran.seconds,
        },
        "files": pins,
    });
    result::write_whole(
        &asked.out.join("report.json"),
        result::json_text(&report).as_bytes(),
    )?;
    println!(
        "steps {from_step} to {last}, {:.2} s, {:.0} tokens a second, training loss {:.4}, rust step on {device}",
        ran.seconds,
        seen as f64 / ran.seconds,
        ran.loss
    );
    if let Some(after) = ran.after {
        println!("loss after {last} steps {after:.6}");
    }
    Ok(())
}

/// Says how long each module took to load, and hands the same back for the report.
fn said_loads(modules: &Modules) -> Vec<Value> {
    let mut whole = 0.0;
    let mut loads = Vec::new();
    for load in &modules.loads {
        let form = if load.text { "ptx" } else { "cubin" };
        let remade = load.remade.map(Remade::name);
        println!(
            "load {} {form} {:.1} ms{}",
            load.kernel.name(),
            load.seconds * 1e3,
            remade.map_or_else(String::new, |name| format!(", remade: {name}"))
        );
        whole += load.seconds;
        loads.push(json!({
            "kernel": load.kernel.name(),
            "form": form,
            "load_seconds": load.seconds,
            "remade": remade,
        }));
    }
    println!(
        "loaded {} modules in {:.1} ms, before the timed span",
        modules.loads.len(),
        whole * 1e3
    );
    loads
}

/// The run's steps on whatever takes the list. The timed span is the loop alone: from before its first step to
/// after its last, with the card done and the checkpoints written.
#[allow(clippy::too_many_arguments)]
fn steps(
    on: &mut impl Stepper,
    plan: &Plan,
    settings: &Settings,
    asked: &Asked,
    run: &str,
    start: Option<Vec<f32>>,
    checkpoint: Option<result::Checkpoint>,
    last: usize,
    tokens: &[u32],
    chosen: &[u32],
) -> Result<Ran, Fault> {
    let (start_step, mut loss) = if let Some(state) = checkpoint {
        on.write_floats(plan.parameters, &state.parameters)?;
        on.write_floats(plan.first, &state.first)?;
        on.write_floats(plan.second, &state.second)?;
        (state.step, state.loss)
    } else {
        let parameters = start.unwrap_or_else(|| plan.layout.starting(settings.seed));
        on.write_floats(plan.parameters, &parameters)?;
        (0, f64::NAN)
    };
    on.write_words(plan.tokens, tokens)?;
    on.write_words(plan.starts, chosen)?;
    on.wait()?;
    let moment =
        |step: usize| plan.moment(step, settings.seed, step as u64, settings.numbers(step));

    let started = Instant::now();
    for step in start_step..last {
        run::step(on, plan, &moment(step))?;
        if (step + 1) % settings.every == 0 || step + 1 == last {
            loss = run::loss(on, plan)?;
            let state = [
                on.read_floats(plan.parameters)?,
                on.read_floats(plan.first)?,
                on.read_floats(plan.second)?,
            ];
            result::write_checkpoint(
                &asked.checkpoints,
                run,
                step + 1,
                loss,
                [&state[0], &state[1], &state[2]],
                settings.keep,
            )?;
        }
    }
    on.wait()?;
    let seconds = started.elapsed().as_secs_f64();

    let after = if asked.loss_after {
        run::forward(on, plan, &moment(last))?;
        Some(run::loss(on, plan)?)
    } else {
        None
    };
    Ok(Ran {
        seconds,
        loss,
        after,
        parameters: on.read_floats(plan.parameters)?,
    })
}

/// The two models the card proof plants: the tiny settings' sizes, and sizes that are multiples of nothing (not of
/// a block's threads, not of each other), so that a kernel wrong at an edge shows.
fn proof_sizes() -> [(&'static str, Sizes); 2] {
    let tiny = Sizes {
        vocabulary: 256,
        context: 64,
        layers: 1,
        heads: 2,
        width: 64,
        dropout: 0.1,
        batch: 16,
    };
    let odd = Sizes {
        vocabulary: 43,
        context: 5,
        layers: 1,
        heads: 3,
        width: 12,
        dropout: 0.25,
        batch: 3,
    };
    [("tiny", tiny), ("odd", odd)]
}

/// Each kept kernel against its CPU reference on planted inputs, on a card. Whether every parity held. With
/// `--remade`, the forms named stand in their kernels' places and are launched as the step would launch them, and
/// only their kernels are held: a remade form against the reference of the kernel it takes the place of.
fn parity(args: &[String]) -> Result<bool, Fault> {
    let usage =
        "usage: rust-step parity DIR [--remade NAMES] <kernel>:<forward|backward>=<tolerance>...";
    let (folder, mut stated) = args.split_first().ok_or(usage)?;
    let mut remade = Vec::new();
    if let [option, names, rest @ ..] = stated
        && option == "--remade"
    {
        (remade, stated) = (Remade::stack(names)?, rest);
    }
    let mut tolerances = Vec::new();
    for one in stated {
        let (name, text) = one.split_once('=').ok_or(usage)?;
        let (kernel, way) = name.split_once(':').ok_or(usage)?;
        let kernel =
            Kernel::named(kernel).ok_or_else(|| format!("{kernel} is no kernel of the step"))?;
        let direction = match way {
            "forward" => Direction::Forward,
            "backward" => Direction::Backward,
            _ => return Err(usage.into()),
        };
        tolerances.push((kernel, direction, text, text.parse::<f32>()?));
    }

    let card = Card::open(0)?;
    let stream = card.stream()?;
    let modules = Modules::load(&card, Path::new(folder), &remade)?;
    said_loads(&modules);
    let functions = modules.functions()?;
    let moments = Moments {
        beta_one: 0.9,
        beta_two: 0.95,
        epsilon: 1e-8,
    };
    let mut all_held = true;
    for (tag, sizes) in proof_sizes() {
        let plan = Plan::of(&sizes, moments, 8 * sizes.context + 3, sizes.batch).with(&remade);
        let moment = plan.moment(0, 58, 3, reference::adamw_numbers(3e-3, 0.9, 0.95, 0.01, 4));
        for case in planted::cases(&plan, &moment, tag) {
            if !remade.is_empty() && !remade.iter().any(|form| form.kernel() == case.kernel) {
                continue;
            }
            let stated = |direction: Direction| {
                tolerances
                    .iter()
                    .find(|(kernel, way, _, _)| (*kernel, *way) == (case.kernel, direction))
                    .ok_or_else(|| {
                        Fault::from(format!(
                            "no tolerance was stated for {}:{}",
                            case.kernel.name(),
                            direction.word()
                        ))
                    })
            };
            let function = &functions[case.kernel as usize];
            for found in on_card::judge(&card, &stream, function, &case, |way| Ok(stated(way)?.3))?
            {
                all_held &= found.held;
                println!(
                    "parity {} {} {} max_abs_diff {:.3e} tolerance {} {}",
                    found.kernel.name(),
                    found.direction.word(),
                    found.shape,
                    found.worst,
                    stated(found.direction)?.2,
                    if found.held { "ok" } else { "FAILED" }
                );
            }
        }
    }
    Ok(all_held)
}

/// Loads a planted broken module on the card and prints what the driver said of it. It holds when the load is
/// refused with the driver's own error log.
fn refused_load() -> Result<bool, Fault> {
    let broken: &[u8] = b".version 7.8\n.target sm_89\n.address_size 64\n\n\
        .visible .entry planted_broken()\n{\n\tthis is no instruction;\n}\n";
    let card = Card::open(0)?;
    match card.load(&Module::new(broken, Arch::SM_89)?) {
        Err(refused @ Refusal::Load { .. }) => {
            let logged = matches!(&refused, Refusal::Load { log, .. } if !log.is_empty());
            println!("refused load: {refused}");
            Ok(logged)
        }
        Err(other) => Err(other.into()),
        Ok(_) => {
            println!("refused load: the driver TOOK a planted broken module");
            Ok(false)
        }
    }
}

/// The profile of the step on a card, for the settings and the kept kernels (DIR) it is handed: three spans of
/// STEPS steps (`profile::measure`) from the weights and on the batches a run of the settings starts with. It
/// prints one line for each kernel the step launches, the largest share first, then the two lines of the step, and
/// writes nothing. It judges nothing: it holds when it ran to its end. NAMES puts remade forms in their kernels'
/// places: a line is then the form's, under its kernel's name.
fn profiled(args: &[String]) -> Result<bool, Fault> {
    let usage = "usage: rust-step profile PINS DATA SETTINGS DIR STEPS [NAMES]";
    let (args, remade) = match args {
        [args @ .., names] if args.len() == 5 => (args, Remade::stack(names)?),
        _ => (args, Vec::new()),
    };
    let [pins, folder, settings, kernels, steps] = args else {
        return Err(usage.into());
    };
    let steps = steps.parse().ok().filter(|steps: &usize| *steps > 0);
    let steps = steps.ok_or(usage)?;
    let settings = Settings::read(&String::from_utf8_lossy(&read(Path::new(settings))?))
        .map_err(|why| format!("{settings}: {why}"))?;
    let files = data::read_files(Path::new(pins), Path::new(folder))?;
    let (parts, vocabulary) = data::tokens_of(settings.tokenizer, &files)?;
    let (tokens, starts) = data::windows(&parts, settings.context);
    let batches = profile::SPANS * steps;
    let chosen = data::batches(&starts, settings.batch, settings.seed, 0, batches)?;
    let sizes = settings.sizes(vocabulary);
    let plan = Plan::of(&sizes, settings.moments(), tokens.len(), chosen.len()).with(&remade);

    let card = Card::open(0)?;
    let modules = Modules::load(&card, Path::new(kernels), &remade)?;
    for form in &remade {
        println!(
            "profile remade: {} stands for {}",
            form.name(),
            form.kernel().name()
        );
    }
    let mut on = OnCard::new(&card, &modules, &plan)?;
    on.write_floats(plan.parameters, &plan.layout.starting(settings.seed))?;
    on.write_words(plan.tokens, &tokens)?;
    on.write_words(plan.starts, &chosen)?;
    let moment =
        |step: usize| plan.moment(step, settings.seed, step as u64, settings.numbers(step));
    let measured = profile::measure(&mut on, &plan, moment, steps)?;
    for line in profile::lines(&plan, &measured.launches, measured.steps) {
        println!("{}", line.said());
    }
    for line in measured.said(&plan) {
        println!("{line}");
    }
    Ok(true)
}
