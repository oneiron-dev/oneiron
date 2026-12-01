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
pub(crate) use write::{Standing, check_capture, ends_fit, prove_settlement, standing};

use crate::declaration::declaration;
use crate::forms::RecordRow;
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{KindDecl, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The purpose of a record's id: made from the key of the settlement's row alone, so two machines that capture the
/// same settlement write the same row, whatever ends they name; a record written after a void adds the id of the
/// voided record (a row, never a count or an order of arrival).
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
        if name == &verbs::CAPTURE {
            write::capture(self, cx, view, core, self.args(name, cx, input)?)
        } else if name == &verbs::VOID {
            write::void(self, cx, view, core.memory(), self.args(name, cx, input)?)
        } else if name == &verbs::READ {
            read::one(cx, view, self.args(name, cx, input)?)
        } else if name == &verbs::LIST {
            read::list(self, cx, view, self.args(name, cx, input)?)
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

/// The one word for a settlement that is not there: no row, a row this act is not shown, a row that is no settlement.
pub(crate) fn no_such_settlement() -> Refusal {
    Refusal::new(words::NO_SUCH_SETTLEMENT, "no settlement is shown at that key at this place")
}

pub(crate) fn no_such_record() -> Refusal {
    Refusal::new(words::NO_SUCH_RECORD, "no record with that id is shown at this place")
}

/// The id of a settlement's first record: the settlement's key alone.
pub fn record_id(settlement: &RowKey) -> Id {
    Id::of(PURPOSE_RECORD, &[settlement.table.as_str().as_bytes(), &settlement.key])
}

/// The id of the record a settlement takes after its record `voided` was voided: the settlement and that record.
pub fn record_id_after(settlement: &RowKey, voided: Id) -> Id {
    Id::of(PURPOSE_RECORD, &[settlement.table.as_str().as_bytes(), &settlement.key, &voided.to_stored()])
}

/// The id of a stored record, from its own row.
pub fn id_of(record: &RecordRow) -> Id {
    match record.after_void {
        None => record_id(&record.settlement),
        Some(voided) => record_id_after(&record.settlement, voided),
    }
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

/// One stored record read back, with its key.
pub(crate) struct Stored {
    pub key: RowKey,
    pub record: RecordRow,
}

/// A record by its key as this act's view gives it (the Gate narrowed it by the kind's reader rule), cut to the
/// call's place; a row out of reach is not there.
pub(crate) fn read_record(place: &Place, view: &dyn View, key: &RowKey) -> Option<Stored> {
    let row = view.get(key)?;
    if row.kind != kinds::RECORD || !row.place.is_inside(place) {
        return None;
    }
    let record = decode_row(&row)?;
    Some(Stored { key: key.clone(), record })
}

fn decode_row(row: &Row) -> Option<RecordRow> {
    row.read_in_form::<RecordRow>().ok()
}

/// Walks the records the view gives inside the call's place (originals and voids) in key order from `from`, one
/// page of rows at a time, until `each` answers false or the table ends. It holds one page; nothing bounds the walk
/// but the table.
pub(crate) fn walk(place: &Place, view: &dyn View, from: &[u8], mut each: impl FnMut(Stored) -> bool) {
    let mut from = from.to_vec();
    loop {
        let rows = view.scan_range(&kinds::TABLE_RECORD, &from, None, crate::forms::PAGE_ROWS);
        let Some((last, _)) = rows.last() else { return };
        // The smallest key after the page's last one.
        from = last.iter().copied().chain([0]).collect();
        for (key, row) in rows {
            if row.kind != kinds::RECORD || !row.place.is_inside(place) {
                continue;
            }
            let Some(record) = decode_row(&row) else { continue };
            if !each(Stored { key: RowKey::new(kinds::TABLE_RECORD, key), record }) {
                return;
            }
        }
    }
}

/// Whether a later record voids the record with this id, as the view gives it.
pub(crate) fn is_voided(place: &Place, view: &dyn View, record: Id) -> bool {
    read_record(place, view, &void_key(record)).is_some()
}
