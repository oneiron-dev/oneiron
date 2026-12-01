//! `correction.capture` and `correction.void`. REWRITE of the old `delta/store.rs`, `delta/mod.rs` and `tables.rs`:
//! one record per settlement, keyed by the settlement; refs and counts, never text; the measure from the two ends
//! (nothing of either end is copied when work is settled: FIX 7819, FIX 9799).

use super::{CorrectionBody, Stored, done, read_record, record_id, record_key, records_here, void_key, write_context};
use core_pack_api::base::fingerprint::Id;
use std::collections::BTreeSet;
use crate::forms::{CaptureArgs, Captured, Measured, NAME_BYTES, RecordRow, Settled, TEXT_BYTES, VersionRef, VoidArgs, Voided};
use crate::measure::measure_texts;
use crate::{keys, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::store::{Draft, Expected, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, InnerCall};
use serde::{Deserialize, Serialize};

// NAMES[document-editing]: the read of a document at a version, by the form its brief gives (section 2: `documents.read`,
// "live; at a version"). Reading an EARLIER version is need G28 of the core.
pub const DOCUMENTS_READ: Name = Name::new("documents.read");

/// NAMES[document-editing]: the arguments of `documents.read` at a version.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentAt {
    pub row: RowKey,
    pub version: u64,
}

/// NAMES[document-editing]: what `documents.read` answers at a version: the text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentText {
    pub text: String,
}

/// What reading one end gave.
pub(crate) enum EndRead {
    Text(String),
    Held(Answer),
    /// The read was refused, with the word it ended in (a version not shown, a power not held).
    NotReadable(Name),
}

/// Reads one end through `documents.read`, as the caller may read it.
pub(crate) fn read_end(cx: &ActContext, core: &dyn CoreCalls, end: &VersionRef) -> Result<EndRead, Refusal> {
    let args = postcard::to_allocvec(&DocumentAt { row: end.row.clone(), version: end.version }).expect("plain data");
    // At this act's own place: a place taken from the input would be a wish of the caller.
    let frame = ActInput { place: Some(cx.place), args, ..ActInput::default() };
    match core.call_verb(&DOCUMENTS_READ, &postcard::to_allocvec(&frame).expect("plain data")) {
        InnerCall::Done(bytes) if bytes.len() > TEXT_BYTES + 16 => {
            Err(Refusal::new(words::OVER_BOUND, format!("a version of {} bytes; the measure reads at most {TEXT_BYTES}", bytes.len())))
        }
        InnerCall::Done(bytes) => postcard::from_bytes::<DocumentText>(&bytes)
            .map(|d| EndRead::Text(d.text))
            .map_err(|_| Refusal::new(words::END_NOT_READABLE, "the version's answer does not read as a text")),
        InnerCall::Held(held) => Ok(EndRead::Held(Answer::waiting_on(held))),
        InnerCall::DoneNotAtHand(_) => Err(Refusal::new(words::END_NOT_READABLE, "the read of the version is not at hand")),
        InnerCall::Refused(inner) => Ok(EndRead::NotReadable(inner.word)),
    }
}

/// The checks of a capture's input before anything is read: bounds, and ends that fit the settlement.
pub fn check_capture(args: &CaptureArgs) -> Result<(), Refusal> {
    for (what, text) in [("model pin", &args.drafted_by.model_pin), ("type of task", &args.drafted_by.task_type), ("class of act", &args.act_class)] {
        if text.len() > NAME_BYTES {
            return Err(Refusal::new(words::OVER_BOUND, format!("the {what} has {} bytes; the form holds {NAME_BYTES}", text.len())));
        }
    }
    match (args.settled, &args.final_version) {
        (Settled::Changed, Some(_)) | (Settled::Untouched | Settled::Rejected, None) => Ok(()),
        (Settled::Changed, None) => Err(Refusal::new(words::ENDS_DO_NOT_FIT, "changed work names its final version")),
        (_, Some(_)) => Err(Refusal::new(words::ENDS_DO_NOT_FIT, "only changed work has a final version")),
    }
}

/// The rows a record is written from: the settlement and each end, once each.
pub fn sources_of(record: &RecordRow) -> Vec<RowKey> {
    let mut sources = vec![record.settlement.clone(), record.proposed.row.clone()];
    if let Some(end) = &record.final_version {
        sources.push(end.row.clone());
    }
    sources.sort();
    sources.dedup();
    sources
}

/// `correction.capture`: the one record of a settlement. While a record of the settlement stands (not voided) a
/// capture writes nothing and answers that record; after a void, the settlement takes a new record.
pub(crate) fn capture(body: &CorrectionBody, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: CaptureArgs) -> Result<Answer, Refusal> {
    check_capture(&args)?;
    let memory = core.memory();
    let all = records_here(cx, view)?;
    let voided: BTreeSet<Id> = all.iter().filter_map(|s| s.record.voids).collect();
    let standing = all.iter().map(|s| (record_id(&s.record), s)).find(|(id, s)| s.record.voids.is_none() && s.record.settlement == args.settlement && !voided.contains(id));
    if let Some((record, stored)) = standing {
        return Ok(done(&Captured { record, settled: stored.record.settled, written: false }));
    }
    let mut row = RecordRow {
        settlement: args.settlement,
        settled: args.settled,
        proposed: args.proposed,
        final_version: args.final_version,
        measured: None,
        drafted_by: args.drafted_by,
        act_class: args.act_class,
        voids: None,
    };
    let record = record_id(&row);
    let key = record_key(record);
    if read_record(cx, view, &key).is_some() {
        // The same ends, captured again after their void: the voided record stays, nothing is written.
        return Ok(done(&Captured { record, settled: row.settled, written: false }));
    }
    if let Some(end) = &row.final_version {
        match measure(body, cx, core, &row.proposed, end)? {
            Ok(measured) => row.measured = Some(measured),
            Err(held) => return Ok(held),
        }
    }
    let batch = put(body, cx, view, memory, key, &row)?;
    Ok(Answer { batch, ..done(&Captured { record, settled: row.settled, written: true }) })
}

/// Measures changed work from its two ends (the text lane; the recorded edits and the field diff wait for
/// `document-editing`'s forms). `Err(answer)`: an end's read is held.
fn measure(body: &CorrectionBody, cx: &ActContext, core: &dyn CoreCalls, proposed: &VersionRef, end: &VersionRef) -> Result<Result<Measured, Answer>, Refusal> {
    let mut texts = Vec::with_capacity(2);
    for at in [proposed, end] {
        match read_end(cx, core, at)? {
            EndRead::Text(text) => texts.push(text),
            EndRead::Held(answer) => return Ok(Err(answer)),
            EndRead::NotReadable(word) => return Err(Refusal::new(words::END_NOT_READABLE, format!("a version cannot be read by this act ({word})"))),
        }
    }
    let (before, after) = (&texts[0], &texts[1]);
    let moved = body.setting(cx, &keys::MEASURE_MOVED).and_then(|v| v.as_int()).unwrap_or(crate::declaration::MOVED_PER_MILLE);
    let moved = u32::try_from(moved.clamp(0, 1000)).unwrap_or(0);
    Ok(Ok(measure_texts(before, after, moved)))
}

/// The row and its lineage in one batch, expected absent: two captures never write two records.
fn put(body: &CorrectionBody, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, key: RowKey, row: &RecordRow) -> Result<core_pack_api::rows::store::Batch, Refusal> {
    let draft = Draft::in_form(key.clone(), body.record_kind().name.clone(), cx.place, row)
        .map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "the record does not encode"))?;
    let batch = memory.put_table_row(view, body.record_kind(), &write_context(cx), draft, &sources_of(row))?;
    Ok(batch.expect(key, Expected::Absent))
}

/// `correction.void`: a later record that voids one; the first stays. Its sources are the first's.
pub(crate) fn void(body: &CorrectionBody, cx: &ActContext, view: &dyn View, memory: &dyn MemoryCalls, args: VoidArgs) -> Result<Answer, Refusal> {
    let Some(Stored { record: first, .. }) = read_record(cx, view, &record_key(args.record)) else {
        return Err(super::no_such_record());
    };
    let key = void_key(args.record);
    if read_record(cx, view, &key).is_some() {
        return Ok(done(&Voided { record: args.record, written: false }));
    }
    let row = RecordRow { voids: Some(args.record), measured: None, ..first };
    let batch = put(body, cx, view, memory, key, &row)?;
    Ok(Answer { batch, ..done(&Voided { record: args.record, written: true }) })
}
