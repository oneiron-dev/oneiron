//! Training receives program files, settings, training rows, base files and
//! served build outputs. Evaluation receives only its pinned program, the
//! held-out part and the result files. Neither sees the other's data.

use super::transfer::{read_parts, result_file_at};
use super::{
    TrainBody, base, build, decode, done, judging, nested_at, on_disk_beside, recipe, refuse,
};
use crate::buildcache as cache;
use crate::forms::buildcache::{LookupArgs, LookupOutput, OutputRead, ReapiDigest};
use crate::forms::skills::SKILL_FILE;
use crate::forms::{
    Base, FilePin, InputsAsk, InputsSeen, PinnedPlan, RunRow, SET_BYTES, SetSide, StepMade,
};
use crate::words;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{RecordBody, RecordId, record_key};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, InnerCall};

/// Where the bytes of an input are.
enum Kept {
    /// In hand: a file of the program, read with its whole version, or the settings, which lie in the run's row.
    Here(Vec<u8>),
    /// Blobs in file order, with a possibly shorter final part.
    Under(RowKey, Vec<BlobHash>),
    /// An output of the result the build cache served for a step, at the run's place: the step's key and the result.
    Served(Place, ReapiDigest, Id),
}

type Input = (FilePin, Kept);

fn here(name: &str, bytes: Vec<u8>) -> Input {
    let pin = FilePin {
        name: name.into(),
        bytes: bytes.len() as u64,
        hash: BlobHash::of(&bytes),
    };
    (pin, Kept::Here(bytes))
}

/// Set records are ordered by side. Their live Memory rows supply the
/// length, and the run supplies the hash pinned when the set was cut.
pub(super) fn part_file(
    view: &dyn View,
    core: &dyn CoreCalls,
    body: &RunRow,
    side: SetSide,
    name: &str,
) -> Result<(FilePin, RowKey), Refusal> {
    let (index, hash, missing) = match side {
        SetSide::Training => (
            0,
            body.training.hash,
            "the run's training part was erased or discarded, or is sealed from this act: prepare the run again",
        ),
        SetSide::HeldOut => (
            1,
            body.held_out.hash,
            "the run's held-out part was never cut, or was erased or discarded, or is sealed from this act",
        ),
    };
    let key = body.sets.get(index).map(|id| record_key(RecordId(*id)));
    let record = |key: &RowKey| core.memory().read_row(view, key)?.read::<RecordBody>();
    let (Some(record), Some(key)) = (key.as_ref().and_then(record), key) else {
        return refuse(words::PART_GONE, missing);
    };
    let Some(bytes) = record
        .fields
        .get(SET_BYTES)
        .and_then(|len| len.parse().ok())
    else {
        return refuse(
            words::WRONG_STATE,
            "the run was prepared before a part told its length: prepare it again",
        );
    };
    Ok((
        FilePin {
            name: name.into(),
            bytes,
            hash,
        },
        key,
    ))
}

/// What the run's evaluation is shown beside the program's files, as `train.evaluate` pinned it, each kept as it was
/// pinned, and the evaluation's spec.
fn shown_to_the_evaluation(
    view: &dyn View,
    core: &dyn CoreCalls,
    body: &RunRow,
    run: Id,
) -> Result<(Id, Vec<Input>), Refusal> {
    let Some(evaluation) = judging::evaluation_beside(view, run) else {
        return refuse(
            words::WRONG_STATE,
            "the run's evaluation is not pinned: train.evaluate pins it",
        );
    };
    let mut inputs = Vec::new();
    for pin in &evaluation.pinned.shown {
        if let Some((file, key, parts)) = result_file_at(view, run, &pin.name)
            && file == *pin
        {
            inputs.push((file, Kept::Under(key, parts)));
            continue;
        }
        let (part, key) = part_file(view, core, body, SetSide::HeldOut, &pin.name)?;
        if part != *pin {
            return refuse(
                words::PART_GONE,
                "what the evaluation was shown is no longer kept as it pinned it",
            );
        }
        inputs.push((part, Kept::Under(key, vec![pin.hash])));
    }
    Ok((evaluation.spec, inputs))
}

/// What the run's folder holds beside the program's files.
fn beside_the_program(
    view: &dyn View,
    core: &dyn CoreCalls,
    body: &RunRow,
    pinned: &PinnedPlan,
) -> Result<Vec<Input>, Refusal> {
    let plan = &pinned.plan;
    let (pin, key) = part_file(view, core, body, SetSide::Training, &plan.layout.rows)?;
    let rows = (pin, Kept::Under(key, vec![body.training.hash]));
    let mut inputs = vec![rows, here(&plan.layout.settings, plan.settings.clone())];
    if let Base::Content(checkpoint) = &plan.base {
        for file in &checkpoint.files {
            let Some((key, parts)) = base::parts_of(view, &checkpoint.model, file) else {
                return refuse(
                    words::BASE_NOT_KEPT,
                    "a file of the run's base is no longer kept under its pin",
                );
            };
            let name = plan.layout.of_base(&file.name);
            let pin = FilePin {
                name,
                ..file.clone()
            };
            inputs.push((pin, Kept::Under(key, parts)));
        }
    }
    Ok(inputs)
}

/// The outputs of each build step the cache served the run's start, under their declared paths in the run's folder.
fn served(view: &dyn View, place: Place, run: Id) -> Vec<Input> {
    let steps = build::beside(view, run).map(|build| build.steps);
    let served = steps
        .into_iter()
        .flatten()
        .filter_map(|step| match step.made {
            StepMade::Served { result, outputs } => Some((step.key, result, outputs)),
            StepMade::Built => None,
        });
    let files = served.flat_map(|(key, result, outputs)| {
        let kept = move |pin: FilePin| (pin, Kept::Served(place, key, result));
        outputs.into_iter().map(kept)
    });
    files.collect()
}

/// A stretch of a served output, read with `buildcache.lookup` as the run's starter reads it. The result has to be the
/// one the start pinned: one the cache no longer serves hands out nothing.
fn served_stretch(
    core: &dyn CoreCalls,
    (place, key, result): (Place, ReapiDigest, Id),
    path: &str,
    ByteRange { from, len }: ByteRange,
) -> Result<Vec<u8>, Refusal> {
    if len == 0 {
        return Ok(Vec::new());
    }
    let read = Some(OutputRead {
        path: path.to_string(),
        from,
        len,
    });
    let ask = LookupArgs {
        key,
        run_tree: None,
        read,
        log: None,
    };
    let not_served = || {
        refuse(
            words::BUILD_NOT_SERVED,
            "the build cache no longer serves the result the run's start pinned for a step: start the run again",
        )
    };
    let found = match nested_at(core, &cache::LOOKUP, Some(place), &ask) {
        InnerCall::Done(bytes) => decode::<LookupOutput>(&bytes, "buildcache.lookup's answer")?,
        InnerCall::Refused(refusal) => return Err(refusal),
        _ => return not_served(),
    };
    if let LookupOutput::Hit(seen) = found
        && seen.result == result
        && let Some(bytes) = seen.bytes
        && bytes.len() as u64 == len
    {
        Ok(bytes)
    } else {
        not_served()
    }
}

/// One stretch of an input. As for a row's large bytes, one that ends past the end is refused.
fn stretch(
    view: &dyn View,
    core: &dyn CoreCalls,
    (pin, kept): &Input,
    ByteRange { from, len }: ByteRange,
) -> Result<Vec<u8>, Refusal> {
    let Some(end) = from.checked_add(len).filter(|end| *end <= pin.bytes) else {
        let why = format!("the stretch ends past the input's {} bytes", pin.bytes);
        return refuse(words::INPUT_UNREADABLE, why);
    };
    match kept {
        Kept::Here(bytes) => Ok(bytes[from as usize..end as usize].to_vec()),
        Kept::Under(key, parts) => read_parts(view, core, key, parts, ByteRange { from, len }),
        Kept::Served(place, key, result) => {
            let range = ByteRange { from, len };
            served_stretch(core, (*place, *key, *result), &pin.name, range)
        }
    }
}

impl TrainBody {
    /// With no input named, the manifest and no bytes; with one, its pin and the stretch asked for. As with a run's
    /// result ([`Self::result_file`]), it is for the starter and the Owner, at the run's own place alone.
    pub(super) fn inputs(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        ask: InputsAsk,
    ) -> Result<Answer, Refusal> {
        let body = self.run_for_files(cx, view, core, ask.run)?;
        let (Some(pinned), Some(spec)) = (recipe::plan_of(&body), body.spec) else {
            return refuse(
                words::WRONG_STATE,
                "the run pinned no plan: only one started by a skill's version hands out its inputs",
            );
        };
        let (spec, mut inputs) = if ask.evaluation {
            shown_to_the_evaluation(view, core, &body, ask.run)?
        } else {
            let mut inputs = beside_the_program(view, core, &body, pinned)?;
            inputs.extend(served(view, cx.place, ask.run));
            (spec, inputs)
        };
        let is_asked = |(pin, _): &Input| ask.input.as_ref() == Some(&pin.name);
        // The program is read with its whole version, so it is read only when no other input is the one asked for.
        if !inputs.iter().any(is_asked) {
            let selected = match recipe::selected(core, &body)? {
                Ok(selected) => selected,
                Err(wait) => return Ok(wait),
            };
            let program = selected.into_iter().flat_map(|program| {
                let files = program.files.into_iter();
                let text = here(SKILL_FILE, program.text.into_bytes());
                [text]
                    .into_iter()
                    .chain(files.map(|file| here(&file.path, file.bytes)))
            });
            inputs = program.chain(inputs).collect();
        }
        let (manifest, bytes) = match &ask.input {
            None => (inputs.into_iter().map(|(pin, _)| pin).collect(), Vec::new()),
            Some(_) => {
                let Some(input) = inputs.into_iter().find(is_asked) else {
                    return refuse(
                        words::INPUT_UNREADABLE,
                        "the run pinned no input of that name",
                    );
                };
                let bytes = stretch(view, core, &input, ask.range)?;
                (vec![input.0], bytes)
            }
        };
        // The files on the machine's disk are not in the manifest: the machine shows them from where they stand.
        let on_disk = (ask.input.is_none() && !ask.evaluation)
            .then(|| on_disk_beside(view, ask.run))
            .flatten();
        let seen = InputsSeen {
            spec,
            manifest,
            bytes,
            data: on_disk.and_then(|on_disk| on_disk.data),
        };
        done(&seen, Batch::new())
    }
}
