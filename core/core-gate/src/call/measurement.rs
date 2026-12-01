//! The act's measurement row (the design's chapter 9, "The measurement row"; card T13): what was
//! observed of one act and is no part of what replays. Built here: the notes the hooks of an act
//! added, each with its hook and how long the hook took, and the keys of the rows the act's view
//! served (a note is free text, so the row names what the act read). The row is written in the
//! act's own commit, beside its receipt, on the applied path and on a refusal's; it stays on the
//! machine that measured. The served keys are also what a repeat of the call proves again before
//! the act's kept answer is given (SC17), so an act that keeps an answer and was served a row
//! writes the row too. Any other act none of whose hooks added a note writes no row.

use super::Flight;
use crate::kinds::{KIND_MEASUREMENT, TABLE_MEASUREMENT};
use crate::types::{CallId, ServedRow};
use core_base::register::Name;
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, RowKey, View};
use core_rows::time::{Measured, NotMeasured};
use serde::{Deserialize, Serialize};

/// One note a hook added to an act.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookNote {
    pub hook: Name,
    pub note: String,
    /// How long the hook took.
    pub took: Measured,
}

impl HookNote {
    // TRIAL[join-hook-duration]: a length of time is read from one steady clock by the host that ran the step and handed in as a value (`core_rows::time`); the host's `Clock` port gives moments only, so a hook's run is recorded as not measured here.
    pub(super) fn of(hook: &Name, note: String) -> HookNote {
        HookNote { hook: hook.clone(), note, took: Measured::NotMeasured(NotMeasured::NotSupportedHere) }
    }
}

/// A row of `gate.measurement`, keyed by the act's call.
// TRIAL[join-T11-note-erased]: an erase of a row this measurement names removes the note (cards T11 and T21); the erase's sweep does not read this table yet.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measurement {
    pub call: CallId,
    pub verb: Name,
    pub hooks: Vec<HookNote>,
    /// The rows the act's view served, by key. The rows it changed are named by its receipt.
    pub served: Vec<RowKey>,
}

pub fn measurement_key(call: &CallId) -> RowKey {
    RowKey::by_id(TABLE_MEASUREMENT, call.0)
}

/// The measurement row of the act `call`, when it wrote one.
pub fn read_measurement(view: &dyn View, call: &CallId) -> Option<Measurement> {
    view.get(&measurement_key(call))?.read()
}

/// The row for the commit that ends `f`: nothing when no hook added a note and no kept answer
/// (`keeps`) was made with a row of the view.
/// `inside`: the keys the act's INNER acts read (a verb its body called, the filler of a port it called), recorded
/// with its own: a kept answer made from an inner act's answer is given again only while those rows are there too.
pub(super) fn row(f: &Flight, place: Place, notes: &[HookNote], served: &[ServedRow], inside: &[RowKey], keeps: bool) -> Batch {
    if notes.is_empty() && !(keeps && !(served.is_empty() && inside.is_empty())) {
        return Batch::new();
    }
    let body = Measurement {
        call: f.call,
        verb: f.row.entry.decl.name.clone(),
        hooks: notes.to_vec(),
        served: served.iter().map(|s| s.key.clone()).chain(inside.iter().cloned()).collect(),
    };
    Batch::new().put(Draft::of(measurement_key(&f.call), KIND_MEASUREMENT, place, &body))
}
