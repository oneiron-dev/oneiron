//! A start's build steps on their way through its one order ([`BuildStep`]). Before the order is placed, each step is
//! keyed and looked up at the build cache, at the run's place (`buildcache.key`, `buildcache.lookup`): a step the cache
//! serves is pinned with its outputs, which lie in the run's folder as every pinned file does, and the unit does not
//! run it; any other runs in the order's unit, before the program, in the plan's order. Once the order's outputs can be
//! read, each step that ran there and ended with 0 is stored (`buildcache.store`), and one that failed never is. These
//! are the cache's own verbs, as a program calls them itself: no power is added.

use super::{PART_BYTES, beside_run, decode, nested, nested_at, refuse};
use crate::forms::buildcache::{
    Fence, InputValue, KeyOutput, LookupArgs, LookupOutput, NamedInput, OutputFile, ReapiDigest,
    Step, StoreArgs,
};
use crate::forms::{
    BuildSeen, BuildStep, FilePin, PinnedStep, STEPS_FOLDER, StepMade, StepRan, TOOL,
    TRAINER_SCOPE, gpu, skills, step_exit, step_log,
};
use crate::{buildcache as cache, gpu as gpu_names, kinds, pure, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{BlobHash, Draft, View};
use core_pack_api::{Answer, CoreCalls, InnerCall};
use serde::Serialize;
use std::collections::BTreeSet;

/// The most build steps one start names, and the most words of a step's command and the most bytes they take together,
/// as for a plan's command.
const STEPS_MAX: usize = 16;
const ARGV_MAX: usize = 48;
const ARGV_BYTES_MAX: usize = 2_048;
/// The most pairs of a step's environment and of its platform, the most outputs it declares, and the most files of the
/// program it names as its inputs.
const PAIRS_MAX: usize = 64;
const OUTPUTS_MAX: usize = 64;
const INPUTS_MAX: usize = 1_024;
/// The most bytes of what one step made, its log among them, that a take hands to the cache: each file is staged whole
/// there, in one staging call of at most [`PART_BYTES`].
const STORED_BYTES_MAX: u64 = 256 << 20;
/// The longest file of how a step ended that a take reads: an exit in decimal, and a line end.
const EXIT_BYTES_MAX: u64 = 32;
/// Where a run keeps the build steps its start pinned, beside its own row.
const BUILD: &[u8] = b"build";

/// The build steps a run's start pinned, and what became of each that ran; `None` when it pinned none.
pub(super) fn beside(view: &dyn View, run: Id) -> Option<BuildSeen> {
    let row = view.get(&beside_run(run, BUILD))?;
    row.read_in_form().ok()
}

/// The row of a run's build steps, at the run's place.
pub(super) fn row(run: Id, place: Place, seen: &BuildSeen) -> Draft {
    Draft::in_form(beside_run(run, BUILD), kinds::BUILD, place, seen)
        .expect("a run's build steps encode")
}

/// A word of a step: printable ASCII and no space. The run's rows are in a table no erase reaches, so nobody's
/// sentence goes into them.
fn is_word(text: &str) -> bool {
    !text.is_empty() && is_value(text)
}

/// A value of a pair: a word, or nothing.
fn is_value(text: &str) -> bool {
    text.bytes().all(|byte| byte.is_ascii_graphic())
}

/// The name of a variable of a step's environment.
fn is_variable(name: &str) -> bool {
    let mut bytes = name.bytes();
    let first = bytes.next();
    first.is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// `name` lies in the folder `folder`.
fn under(name: &str, folder: &str) -> bool {
    name.strip_prefix(folder)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// Two names of the run's folder that cannot both stand there: the same, or one a folder of the other.
fn clash(one: &str, other: &str) -> bool {
    one == other || under(one, other) || under(other, one)
}

/// The rules of a start's build steps that need no look at the vault, over the program's files and the names the plan
/// puts into the run's folder beside them (`taken`). No refusal repeats the caller's text: it is kept.
pub(super) fn well_formed(
    steps: &[BuildStep],
    files: &[skills::FilePart],
    taken: &[&String],
) -> Result<(), String> {
    if steps.is_empty() {
        return Ok(());
    }
    if steps.len() > STEPS_MAX {
        return Err(format!("a start names at most {STEPS_MAX} build steps"));
    }
    let mut named: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
    named.extend(taken.iter().map(|name| name.as_str()));
    named.push(skills::SKILL_FILE);
    if named.iter().any(|name| clash(name, STEPS_FOLDER)) {
        return Err(format!(
            "the folder `{STEPS_FOLDER}` of the run's folder is the build steps' own: no file of the program or of the run is in it"
        ));
    }
    for BuildStep { step, .. } in steps {
        command_well_formed(&step.argv)?;
        pairs_well_formed(step)?;
        inputs_well_formed(&step.inputs, files)?;
        let outputs = &step.declared_outputs;
        if outputs.is_empty() || outputs.len() > OUTPUTS_MAX {
            return Err(format!("a build step declares 1 to {OUTPUTS_MAX} outputs"));
        }
        for output in outputs {
            let plain = pure::file_name_plain(output)
                && pure::pin_shaped(output, pure::FILE_NAME_BYTES_MAX)
                && !output.contains('@');
            if !plain || clash(output, STEPS_FOLDER) || named.iter().any(|name| clash(name, output))
            {
                return Err(format!(
                    "each output of a build step has a plain relative name of its own in the run's folder, of letters, digits and `._-/`: not a file of the program, of the run or of another step, and not in `{STEPS_FOLDER}`"
                ));
            }
            named.push(output);
        }
    }
    Ok(())
}

/// A step's command: words, as a plan's are. The unit hands the step its environment before the command, so its first
/// word names no pair and no option.
fn command_well_formed(argv: &[String]) -> Result<(), String> {
    let bytes: usize = argv.iter().map(String::len).sum();
    let words = (1..=ARGV_MAX).contains(&argv.len()) && argv.iter().all(|word| is_word(word));
    let first = argv
        .first()
        .is_some_and(|word| !word.contains('=') && !word.starts_with('-'));
    if !words || !first || bytes > ARGV_BYTES_MAX {
        return Err(format!(
            "a build step's command is 1 to {ARGV_MAX} words of printable ASCII, at most {ARGV_BYTES_MAX} bytes in all, its first word with no `=` and not beginning with `-`"
        ));
    }
    Ok(())
}

/// A step's environment and platform: pairs of words. A platform's pair whose name begins with [`TOOL`] names a tool
/// the step needs, by its name after that and its version as the pair's value.
fn pairs_well_formed(step: &Step) -> Result<(), String> {
    let env = |(name, value): &(String, String)| is_variable(name) && is_value(value);
    if step.env.len() > PAIRS_MAX || !step.env.iter().all(env) {
        return Err(format!(
            "a build step's environment is at most {PAIRS_MAX} pairs, each a name of letters, digits and `_` and a value of printable ASCII"
        ));
    }
    if step.platform.len() > PAIRS_MAX || !step.platform.iter().all(platform_pair) {
        return Err(format!(
            "a build step's platform is at most {PAIRS_MAX} pairs of a word and a value of printable ASCII; one that names a tool, `{TOOL}<tool>`, has its version as its value"
        ));
    }
    Ok(())
}

/// One pair of a platform: a tool's has a tool's name after [`TOOL`], and its version.
fn platform_pair((name, value): &(String, String)) -> bool {
    let tool = match name.strip_prefix(TOOL) {
        Some(tool) => !tool.is_empty() && is_word(value),
        None => true,
    };
    is_word(name) && is_value(value) && tool
}

/// A step's inputs: files of the program, each once, by its path and the digest of its bytes (as the build cache keys
/// bytes: their SHA-256 and their length).
fn inputs_well_formed(inputs: &[NamedInput], files: &[skills::FilePart]) -> Result<(), String> {
    let of_the_program = |input: &NamedInput| {
        let file = files.iter().find(|file| file.path == input.name);
        file.is_some_and(|file| input.value == InputValue::Digest(ReapiDigest::of(&file.bytes)))
    };
    let names: BTreeSet<&String> = inputs.iter().map(|input| &input.name).collect();
    if inputs.len() > INPUTS_MAX
        || names.len() != inputs.len()
        || !inputs.iter().all(of_the_program)
    {
        return Err(format!(
            "each input of a build step is a file of the program, named once by its path with the digest of its bytes, at most {INPUTS_MAX} of them"
        ));
    }
    Ok(())
}

/// What a nested call of the build cache at `place` answers: its bytes, a wait on a held act, or its refusal as it is.
fn answered<T: Serialize>(
    core: &dyn CoreCalls,
    verb: &Name,
    place: Place,
    args: &T,
) -> Result<Result<Vec<u8>, Answer>, Refusal> {
    match nested_at(core, verb, Some(place), args) {
        InnerCall::Done(bytes) => Ok(Ok(bytes)),
        InnerCall::Held(held) => Ok(Err(Answer::waiting_on(held))),
        InnerCall::Refused(refusal) => Err(refusal),
        InnerCall::DoneNotAtHand(why) => {
            refuse(words::BUILD_NOT_SERVED, format!("{verb}: {why:?}"))
        }
    }
}

/// Each step keyed and looked up at the build cache at the run's `place`, in the plan's order. SERVED, with the result's
/// outputs, when the cache holds a result for it that ended with 0 and made exactly the outputs it declares, and it is
/// not to be built again; BUILT otherwise (no result, results that differ, or one that failed). `Ok(Err(answer))`: a
/// call waits on a held act.
pub(super) fn keyed(
    core: &dyn CoreCalls,
    place: Place,
    steps: Vec<BuildStep>,
) -> Result<Result<Vec<PinnedStep>, Answer>, Refusal> {
    let mut pinned = Vec::with_capacity(steps.len());
    for BuildStep { step, build_again } in steps {
        let key = match answered(core, &cache::KEY, place, &step)? {
            Ok(bytes) => decode::<KeyOutput>(&bytes, "buildcache.key's answer")?.key,
            Err(wait) => return Ok(Err(wait)),
        };
        let made = if build_again {
            StepMade::Built
        } else {
            let ask = LookupArgs {
                key,
                run_tree: None,
                read: None,
                log: None,
            };
            match answered(core, &cache::LOOKUP, place, &ask)? {
                Ok(bytes) => served(&step, decode(&bytes, "buildcache.lookup's answer")?),
                Err(wait) => return Ok(Err(wait)),
            }
        };
        pinned.push(PinnedStep { step, key, made });
    }
    Ok(Ok(pinned))
}

/// How the cache's answer of a lookup makes a step.
fn served(step: &Step, found: LookupOutput) -> StepMade {
    let LookupOutput::Hit(seen) = found else {
        return StepMade::Built;
    };
    let declared: BTreeSet<&String> = step.declared_outputs.iter().collect();
    let made: BTreeSet<&String> = seen.outputs.iter().map(|output| &output.path).collect();
    if seen.exit_code != 0 || made != declared || made.len() != seen.outputs.len() {
        return StepMade::Built;
    }
    let outputs = seen.outputs.iter().map(|output| FilePin {
        name: output.path.clone(),
        bytes: output.size_bytes,
        hash: output.blob,
    });
    StepMade::Served {
        result: seen.result,
        outputs: outputs.collect(),
    }
}

/// What the order's unit leaves of the build steps that run in it, by name, beside the program's outputs: each output a
/// step declares, what it printed and how it ended.
pub(super) fn outputs(build: &[PinnedStep]) -> Vec<String> {
    let built = build.iter().enumerate().filter(|(_, step)| step.built());
    let left = built.flat_map(|(at, step)| {
        let named = step.step.declared_outputs.iter().cloned();
        named.chain([step_log(at + 1), step_exit(at + 1)])
    });
    left.collect()
}

/// How a take's store of one step went.
enum Stored {
    Yes,
    /// Not stored, and why: the cache's word, or the take's own when what came home is not what the step declared.
    No(Name),
}

/// What became of each step that ran in the unit of attempt `n` of the run's order, read from that attempt's outputs:
/// how it ended, where its log is read, and, for one that ended with 0 and left each output it declares, its store at
/// the run's `place`. A step that failed is never stored; one with no word of how it ended did not run. `Err(answer)`:
/// a store waits on a held act.
pub(super) fn taken(
    core: &dyn CoreCalls,
    seen: &gpu::OrderSeen,
    n: u16,
    (run, place): (Id, Place),
    steps: &[PinnedStep],
) -> Result<Result<Vec<StepRan>, Answer>, Refusal> {
    let Some(attempt) = seen.attempts.iter().find(|(of, _)| *of == n) else {
        return Ok(Ok(Vec::new()));
    };
    let attempt = attempt.1.key;
    let home = |name: &str| {
        let output = seen
            .outputs
            .iter()
            .find(|(of, named, _)| *of == n && named == name);
        let output = output.filter(|(_, _, output)| output.refused.is_none());
        output.map(|(_, name, output)| FilePin {
            name: name.clone(),
            bytes: output.bytes,
            hash: output.hash,
        })
    };
    let mut ran = Vec::new();
    for (at, pinned) in steps.iter().enumerate().filter(|(_, step)| step.built()) {
        let log = home(step_log(at + 1).as_str());
        let exit = match home(step_exit(at + 1).as_str()) {
            Some(pin) if pin.bytes <= EXIT_BYTES_MAX => {
                let bytes = read_whole(core, seen.order, n, &pin)?;
                bytes.as_deref().and_then(exit_of)
            }
            _ => None,
        };
        let mut told = StepRan {
            step: (at + 1) as u32,
            attempt: n,
            exit,
            log: log.as_ref().map(|pin| pin.name.clone()),
            stored: false,
            refused: None,
        };
        if exit == Some(0) {
            let made = (seen.order, n, attempt);
            match store(core, made, (run, place), pinned, log.as_ref(), &home)? {
                Ok(Stored::Yes) => told.stored = true,
                Ok(Stored::No(word)) => told.refused = Some(word),
                Err(wait) => return Ok(Err(wait)),
            }
        }
        ran.push(told);
    }
    Ok(Ok(ran))
}

/// How a step ended, as the unit wrote it.
fn exit_of(bytes: &[u8]) -> Option<i32> {
    let text = std::str::from_utf8(bytes).ok()?;
    text.strip_suffix('\n').unwrap_or(text).parse().ok()
}

/// Stores what one step that ended with 0 made in attempt `n` (the attempt's key is the run the cache names), with what
/// it printed: each output it declares has to have come home, and be read whole as its pin.
fn store(
    core: &dyn CoreCalls,
    (order, n, attempt): (Id, u16, Id),
    (run, place): (Id, Place),
    pinned: &PinnedStep,
    log: Option<&FilePin>,
    home: &impl Fn(&str) -> Option<FilePin>,
) -> Result<Result<Stored, Answer>, Refusal> {
    let outputs: Option<Vec<FilePin>> = pinned
        .step
        .declared_outputs
        .iter()
        .map(|name| home(name.as_str()))
        .collect();
    let Some(outputs) = outputs else {
        return Ok(Ok(Stored::No(words::CUSTODY_FAILED)));
    };
    let pins = outputs.iter().chain(log);
    let sum: u64 = pins.clone().map(|pin| pin.bytes).sum();
    if sum > STORED_BYTES_MAX || pins.clone().any(|pin| pin.bytes > PART_BYTES as u64) {
        return Ok(Ok(Stored::No(words::TOO_LARGE)));
    }
    let mut files = Vec::with_capacity(outputs.len());
    for pin in &outputs {
        let Some(bytes) = read_whole(core, order, n, pin)? else {
            return Ok(Ok(Stored::No(words::CUSTODY_FAILED)));
        };
        let path = pin.name.clone();
        files.push(OutputFile { path, bytes });
    }
    let log = match log {
        Some(pin) => match read_whole(core, order, n, pin)? {
            Some(bytes) => bytes,
            None => return Ok(Ok(Stored::No(words::CUSTODY_FAILED))),
        },
        None => Vec::new(),
    };
    let args = StoreArgs {
        step: pinned.step.clone(),
        outputs: files,
        exit_code: 0,
        log,
        run: attempt,
        run_tree: run,
        fence: Fence {
            name: TRAINER_SCOPE.as_str().to_string(),
            proved: false,
        },
    };
    match nested_at(core, &cache::STORE, Some(place), &args) {
        InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(Ok(Stored::Yes)),
        InnerCall::Held(held) => Ok(Err(Answer::waiting_on(held))),
        InnerCall::Refused(refusal) => Ok(Ok(Stored::No(refusal.word))),
    }
}

/// The bytes of one output of attempt `n`, read whole with `gpu.output.read`; `None` when they are not those of its pin.
fn read_whole(
    core: &dyn CoreCalls,
    order: Id,
    n: u16,
    pin: &FilePin,
) -> Result<Option<Vec<u8>>, Refusal> {
    let mut bytes = Vec::new();
    let mut from = 0;
    while from < pin.bytes {
        let len = (PART_BYTES as u64).min(pin.bytes - from);
        let name = Some(pin.name.clone());
        let ask = gpu::OutputAsk {
            order,
            n,
            name,
            from,
            len,
        };
        let verb = &gpu_names::OUTPUT_READ;
        let seen: gpu::OutputsSeen = match nested(core, verb, &ask) {
            InnerCall::Done(seen) => decode(&seen, "gpu.output.read's answer")?,
            InnerCall::Refused(refusal) => return Err(refusal),
            other => return refuse(words::ORDER_REFUSED, format!("{verb}: {other:?}")),
        };
        if seen.bytes.len() as u64 != len {
            return Ok(None);
        }
        bytes.extend(seen.bytes);
        from += len;
    }
    Ok((BlobHash::of(&bytes) == pin.hash).then_some(bytes))
}
