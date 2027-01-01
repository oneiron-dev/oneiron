//! What a stop somebody asked for wants of a running job next.
//!
//! Values in, values out. The serving loop and the base host's own tick read the same rule, so neither ends a job to
//! which the other still leaves the time for its checkpoint. That a stop only ever gets stronger is held by the order
//! of [`StopKind`]: the strongest kind asked for is in force.

use crate::forms::{CancelRow, ScopeTold, StopKind, WorkloadPin};
use crate::{pin, words};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;

/// What is due of a job whose stop was asked for and whose unit nobody has seen empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Due {
    /// Tell the workload to write a checkpoint.
    Checkpoint,
    /// The workload has the time to write it: nothing is due yet.
    Wait,
    /// Put this stop to the whole unit, and again until the unit is seen empty.
    Stop(StopKind),
}

/// The cancel row a request leaves, or `None` when it changes nothing: a repeat, and a graceful request after a force.
pub fn asked(
    standing: Option<&CancelRow>,
    why: Name,
    kind: StopKind,
    now: Moment,
) -> Option<CancelRow> {
    match standing {
        Some(row) if kind <= row.kind => None,
        Some(row) => Some(CancelRow {
            kind,
            ..row.clone()
        }),
        None => Some(CancelRow {
            why,
            at: now,
            kind,
            checkpoint_asked_at: None,
            checkpoint: None,
            sent: None,
            ended_by: None,
        }),
    }
}

/// `row` with what the scope told: the latest complete checkpoint that is newer than the request, and the strongest
/// stop the scope put to the unit, whoever asked it of the scope.
pub fn heard(row: CancelRow, told: Option<&ScopeTold>) -> CancelRow {
    let Some(told) = told else { return row };
    let newer = told.checkpoint.filter(|seen| seen.at > row.at);
    CancelRow {
        checkpoint: newer
            .into_iter()
            .chain(row.checkpoint)
            .max_by_key(|seen| seen.at),
        sent: row.sent.max(told.stop),
        ..row
    }
}

/// What is due now. A force is a stop at once. So is a graceful stop of a job that is not resumable (or whose pin
/// cannot be read here), and one that was put to the unit already. A resumable job is told to write a checkpoint first;
/// its stop follows a complete checkpoint newer than the request or the end of its own grace, whichever is first.
pub fn due(row: &CancelRow, pin: Option<&WorkloadPin>, now: Moment) -> Due {
    let resumable = pin.filter(|pin| pin.resumable);
    match (row.kind, resumable, row.checkpoint_asked_at) {
        (StopKind::Force, ..) => Due::Stop(StopKind::Force),
        (kind, None, _) => Due::Stop(kind),
        (kind, ..) if row.sent.is_some() || row.checkpoint.is_some() => Due::Stop(kind),
        (_, Some(_), None) => Due::Checkpoint,
        (kind, Some(pin), Some(told)) if grace_passed(pin, told, now) => Due::Stop(kind),
        _ => Due::Wait,
    }
}

/// What is due of a job that could not be told to write its checkpoint: it is told again, until its grace has passed
/// since the request.
pub fn due_untold(row: &CancelRow, pin: Option<&WorkloadPin>, now: Moment) -> Due {
    match pin {
        Some(pin) if !grace_passed(pin, row.at, now) => Due::Wait,
        _ => Due::Stop(row.kind),
    }
}

/// A job whose scope form this pack does not read has no grace here: its stop follows at the next look.
fn grace_passed(pin: &WorkloadPin, since: Moment, now: Moment) -> bool {
    now.0.saturating_sub(since.0) >= pin::grace_ms(pin).unwrap_or(0)
}

/// The kind of the stop that ended a job whose end has the cause `cause`: the scope's own word when it tells of stops,
/// else the strongest stop it took. A job that ended as stopped with neither (it never ran, or its scope read the
/// request itself) was ended by the kind asked for. `None`: it ended by itself.
pub fn ended_by(row: &CancelRow, told: Option<&ScopeTold>, cause: &Name) -> Option<StopKind> {
    told.map_or(row.sent, |told| told.stop)
        .or((*cause == words::STOPPED).then_some(row.kind))
}
