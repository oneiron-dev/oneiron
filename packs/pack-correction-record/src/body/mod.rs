//! The compiled body of the correction pack. Every entry is called by the Gate after it judged the call; a body
//! answers output bytes and a batch, and judges no permission.
//!
//! - [`write`]: `capture` and `void` (REWRITE of the old `delta/store.rs` and `tables.rs`: one declared kind replaces
//!   the side-ledger, its receipt attachment and its projection pass).
//! - [`read`]: `read`, `list`, `tally` (PORT of the old `routing/` reader with `prior.rs`), `streak` (PORT of
//!   `graduation/posterior.rs`) and `pairs` (PORT of `reservoir.rs` and `reservoir/eligibility.rs`).

mod read;
mod write;

pub(crate) use write::DOCUMENTS_READ;
#[cfg(test)]
pub(crate) use write::check_capture;

use crate::declaration::declaration;
use crate::forms::RecordRow;
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The purpose of a record's id: made from the settlement's row and the refs of its ends (no content), so two
/// machines that capture the same settlement write the same row, and a capture after a void of a wrong pair of refs
/// writes a new record.
pub const PURPOSE_RECORD: Purpose = Purpose::new("correction.record");

/// The key part of the record that voids a record: `<record id>/void`.
const VOID_PART: &[u8] = b"/void";

/// The compiled body; it holds its own declaration.
#[derive(Clone, Debug)]
pub struct CorrectionBody {
    declaration: Declaration,
    pin: Pin,
}

impl CorrectionBody {
    pub fn new() -> CorrectionBody {
        let declaration = declaration();
        let pin = declaration.pin();
        CorrectionBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    fn record_kind(&self) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| k.name == kinds::RECORD).expect("the declaration holds correction.record")
    }

    /// The arguments of a verb, read strictly: a byte past the form refuses the call (a size handed in is one).
    fn args<T: DeserializeOwned>(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let verb = self.declaration.verbs.iter().find(|v| &v.name == name).ok_or_else(|| no_such_entry(name))?;
        let frame = read_input(verb, &cx.place, input)?;
        strict_decode(&frame.args)
    }

    /// A whole-number Setting from the values in force; a key not handed in reads as its default.
    fn setting(&self, cx: &ActContext, key: &Name) -> Option<core_pack_api::decls::setting::Value> {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key)?;
        Some(cx.settings.get(key).cloned().unwrap_or_else(|| decl.default.clone()))
    }
}

impl Default for CorrectionBody {
    fn default() -> CorrectionBody {
        CorrectionBody::new()
    }
}

impl CompiledBody for CorrectionBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let memory = core.memory();
        if name == &verbs::CAPTURE {
            write::capture(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::VOID {
            write::void(self, cx, view, memory, self.args(name, cx, input)?)
        } else if name == &verbs::READ {
            read::one(cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::LIST {
            read::list(cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::TALLY {
            read::tally(self, cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::STREAK {
            read::streak(cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::PAIRS {
            read::pairs(self, cx, view, core, self.args(name, cx, input)?)
        } else {
            Err(no_such_entry(name))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

/// Decodes a form and refuses any byte past it.
pub(crate) fn strict_decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Refusal> {
    match postcard::take_from_bytes::<T>(bytes) {
        Ok((value, [])) => Ok(value),
        Ok((_, rest)) => Err(Refusal::new(words::INPUT_UNREADABLE, format!("{} bytes past the form; a caller hands in no size", rest.len()))),
        Err(_) => Err(Refusal::new(words::INPUT_UNREADABLE, "the arguments do not decode as the verb's form")),
    }
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("the pack's forms are plain data")
}

pub(crate) fn done<T: Serialize>(value: &T) -> Answer {
    Answer { output: encode(value), ..Answer::default() }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the correction pack has no entry {name}"))
}

pub(crate) fn no_such_record() -> Refusal {
    Refusal::new(words::NO_SUCH_RECORD, "no record with that id is shown at this place")
}

/// The id of a record: its settlement and the refs of its ends.
pub fn record_id(record: &RecordRow) -> Id {
    let ends = postcard::to_allocvec(&(&record.proposed, &record.final_version)).expect("plain data");
    Id::of(PURPOSE_RECORD, &[record.settlement.table.as_str().as_bytes(), &record.settlement.key, &ends])
}

pub fn record_key(record: Id) -> RowKey {
    RowKey::by_id(kinds::TABLE_RECORD, record)
}

pub fn void_key(record: Id) -> RowKey {
    let mut key = record.to_stored().to_vec();
    key.extend_from_slice(VOID_PART);
    RowKey::new(kinds::TABLE_RECORD, key)
}

/// The writer of a record: the proved caller, by its kind.
pub(crate) fn write_context(cx: &ActContext) -> WriteContext {
    let class = match cx.actor.kind {
        HolderKind::Person => WriterClass::Human,
        HolderKind::Machine => WriterClass::Machine,
        HolderKind::Pack => WriterClass::Agent,
    };
    WriteContext { writer: Writer { id: cx.actor.id, class }, at: cx.at }
}

/// One stored record read back, with its row.
pub(crate) struct Stored {
    pub key: RowKey,
    pub row: Row,
    pub record: RecordRow,
}

/// A record by its key as this act's view gives it (the Gate narrowed it by the kind's reader rule), cut to the
/// call's place; a row out of reach is not there.
pub(crate) fn read_record(cx: &ActContext, view: &dyn View, key: &RowKey) -> Option<Stored> {
    let row = view.get(key)?;
    if row.kind != kinds::RECORD || !row.place.is_inside(&cx.place) {
        return None;
    }
    let record = decode_row(&row)?;
    Some(Stored { key: key.clone(), row, record })
}

fn decode_row(row: &Row) -> Option<RecordRow> {
    row.read_in_form::<RecordRow>().ok()
}

/// Every record the view gives inside the call's place (originals and voids); past the ceiling the read is refused.
pub(crate) fn records_here(cx: &ActContext, view: &dyn View) -> Result<Vec<Stored>, Refusal> {
    use crate::forms::READ_BOUND;
    let rows = view.scan_range(&kinds::TABLE_RECORD, b"", None, READ_BOUND + 1);
    if rows.len() > READ_BOUND {
        return Err(Refusal::new(words::OVER_BOUND, format!("more than {READ_BOUND} records: the read's ceiling")));
    }
    Ok(rows
        .into_iter()
        .filter(|(_, row)| row.kind == kinds::RECORD && row.place.is_inside(&cx.place))
        .filter_map(|(key, row)| decode_row(&row).map(|record| Stored { key: RowKey::new(kinds::TABLE_RECORD, key), row, record }))
        .collect())
}
