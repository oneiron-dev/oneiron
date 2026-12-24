//! `train.inputs`: what a run is trained from, handed out file by file. The manifest names every file of the run's
//! folder with its length and its hash, as the start pinned it: the program's own files (`SKILL.md` among them), the
//! training part, the settings, and the base's files under the base's folder. The bytes of one are read a stretch at
//! a time from where the vault keeps them. The held-out part is no input, and nothing here names it.

use super::transfer::across;
use super::{PART_BYTES, TrainBody, base, done, on_disk_beside, recipe, refuse};
use crate::forms::skills::SKILL_FILE;
use crate::forms::{Base, FilePin, InputsAsk, InputsSeen, PinnedPlan, RunRow, SET_BYTES};
use crate::words;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{RecordBody, RecordId, record_key};
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};

/// Where the bytes of an input are.
enum Kept {
    /// In hand: a file of the program, read with its whole version, or the settings, which lie in the run's row.
    Here(Vec<u8>),
    /// Large bytes this row uses, in parts of [`PART_BYTES`], the last one shorter.
    Under(RowKey, Vec<BlobHash>),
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

/// The training part: the one blob of its record, which also tells its length.
fn training(
    view: &dyn View,
    core: &dyn CoreCalls,
    body: &RunRow,
    name: &str,
) -> Result<Input, Refusal> {
    let key = body.sets.first().map(|id| record_key(RecordId(*id)));
    let record = |key: &RowKey| core.memory().read_row(view, key)?.read::<RecordBody>();
    let (Some(record), Some(key)) = (key.as_ref().and_then(record), key) else {
        return refuse(
            words::PART_GONE,
            "the run's training part was erased or discarded, or is sealed from this act: prepare the run again",
        );
    };
    let length = record.fields.get(SET_BYTES);
    let Some(bytes) = length.and_then(|bytes| bytes.parse().ok()) else {
        return refuse(
            words::WRONG_STATE,
            "the run was prepared before a part told its length: prepare it again",
        );
    };
    let hash = body.training.hash;
    let name = name.into();
    let pin = FilePin { name, bytes, hash };
    Ok((pin, Kept::Under(key, vec![hash])))
}

/// What the run's folder holds beside the program's files.
fn beside_the_program(
    view: &dyn View,
    core: &dyn CoreCalls,
    body: &RunRow,
    pinned: &PinnedPlan,
) -> Result<Vec<Input>, Refusal> {
    let plan = &pinned.plan;
    let rows = training(view, core, body, &plan.layout.rows)?;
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
        Kept::Under(key, parts) => {
            let read = |part: &BlobHash, range| core.read_blob(view, key, part, range);
            across(parts, PART_BYTES as u64, from, len, read)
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
        let (row, body) = self.run_row(cx, view, core, ask.run)?;
        if row.place != cx.place {
            return Err(Self::no_run());
        }
        let (Some(pinned), Some(spec)) = (recipe::plan_of(&body), body.spec) else {
            return refuse(
                words::WRONG_STATE,
                "the run pinned no plan: only one started by a skill's version hands out its inputs",
            );
        };
        let mut inputs = beside_the_program(view, core, &body, pinned)?;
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
        let on_disk = ask
            .input
            .is_none()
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
