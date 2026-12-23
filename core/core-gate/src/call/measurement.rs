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
    pub(crate) fn of(hook: &Name, note: String) -> HookNote {
        HookNote {
            hook: hook.clone(),
            note,
            took: Measured::NotMeasured(NotMeasured::NotSupportedHere),
        }
    }

    /// Need SKILL-N4: a note is a pack's free text kept on a stored row. One that holds a value of a pattern of
    /// Secret's scan other than `allowed` is kept as a line that names the pattern, never a byte of it; a hook's
    /// note refuses nothing (PK21), so the act goes on.
    pub(crate) fn scanned(&self, allowed: Option<&Name>) -> HookNote {
        let kept = |pattern: Name| {
            format!(
                "the note held a value of the pattern {pattern} and is not kept; the Setting {} lets one pattern through",
                core_secret::scan::KEY_SCAN_ALLOWS_PATTERN
            )
        };
        HookNote {
            note: core_secret::scan::first_pattern_in(self.note.as_bytes(), allowed)
                .map_or_else(|| self.note.clone(), kept),
            ..self.clone()
        }
    }
}

/// A row of `gate.measurement`, keyed by the act's call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Measurement {
    pub call: CallId,
    pub verb: Name,
    pub hooks: Vec<HookNote>,
    /// The rows the act's view served, by key, and the rows its inner acts and the acts further out read (need
    /// MR18-1). The rows it changed are named by its receipt.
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
/// `allowed`: the one pattern of Secret's scan the Owner lets through ([`HookNote::scanned`]).
/// The packs' need MR18-1: the rows an act FURTHER OUT read, which reach this act through its request
/// (`Origin::Nested::read`), are named too, so a kept answer made from them leaves with their erase.
pub(super) fn row(
    f: &Flight,
    place: Place,
    notes: &[HookNote],
    allowed: Option<&Name>,
    served: &[ServedRow],
    inside: &[RowKey],
    keeps: bool,
) -> Batch {
    let above: &[(RowKey, core_base::fingerprint::Id)] = match &f.origin {
        crate::types::Origin::Nested { read, .. } => read,
        _ => &[],
    };
    if notes.is_empty() && !(keeps && !(served.is_empty() && inside.is_empty() && above.is_empty()))
    {
        return Batch::new();
    }
    let body = Measurement {
        call: f.call,
        verb: f.row.entry.decl.name.clone(),
        hooks: notes.iter().map(|note| note.scanned(allowed)).collect(),
        served: served
            .iter()
            .map(|s| s.key.clone())
            .chain(inside.iter().cloned())
            .chain(above.iter().map(|(key, _)| key.clone()))
            .collect(),
    };
    Batch::new().put(Draft::of(
        measurement_key(&f.call),
        KIND_MEASUREMENT,
        place,
        &body,
    ))
}

/// For an erase's sweep (the audit's H14; cards T11 and T21): what the Gate kept of every act that READ one of the
/// erased rows leaves the store. A measurement row names the rows its act's view served and the rows the acts
/// inside it read; each one that names an erased row is deleted (a hook's note is free text, made from what the
/// hook was handed), and the answer kept for a repeat of that act leaves its row of `gate.call`. That row stays,
/// with the request's digest: a repeat starts no second act and is answered "done, the answer is not kept". No
/// list of acts is kept by hand: the erased keys find them. It reads every measurement row, once for an erase.
pub(crate) fn drop_kept_of_rows_read(view: &dyn View, erased: &[RowKey]) -> Batch {
    use crate::commit::KeptCall;
    use core_rows::store::Expected;
    let mut batch = Batch::new();
    for (_, row) in view.scan(&TABLE_MEASUREMENT, &[]) {
        let Some(measured) = row
            .read::<Measurement>()
            .filter(|measured| measured.served.iter().any(|served| erased.contains(served)))
        else {
            continue;
        };
        let at = measurement_key(&measured.call);
        batch = batch
            .expect(at.clone(), Expected::Version(row.version()))
            .delete(at);
        let call_at = RowKey::by_id(crate::kinds::TABLE_CALL, measured.call.0);
        let Some(stored) = view.get(&call_at) else {
            continue;
        };
        if let Some(mut kept) = stored
            .read::<KeptCall>()
            .filter(|kept| kept.answer.is_some())
        {
            kept.answer = None;
            batch = batch
                .expect(call_at.clone(), Expected::Version(stored.version()))
                .put(Draft::of(
                    call_at,
                    crate::kinds::KIND_CALL,
                    stored.place,
                    &kept,
                ));
        }
    }
    batch
}
