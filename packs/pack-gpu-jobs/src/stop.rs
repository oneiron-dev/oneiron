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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{CheckpointSeen, NETWORK_NONE, Request};
    use crate::pin::{UNIT_SCOPE_FORM, WireUnitSpec};
    use core_pack_api::ContentHash;
    use core_pack_api::rows::store::BlobHash;
    use proptest::prelude::*;

    const GRACE_MS: u64 = 500;

    fn pinned(resumable: bool, grace_ms: u64) -> WorkloadPin {
        let spec = WireUnitSpec {
            entry: "run".into(),
            pin: ContentHash([7; 32]),
            inputs: Vec::new(),
            tasks: 1,
            grace_ms,
        };
        WorkloadPin {
            spec: postcard::to_allocvec(&spec).unwrap(),
            scope_form: UNIT_SCOPE_FORM,
            args: Vec::new(),
            request: Request::default(),
            network: NETWORK_NONE,
            require: Vec::new(),
            outputs: Vec::new(),
            retry_safe: true,
            resumable,
        }
    }

    fn row(kind: StopKind, at: u64) -> CancelRow {
        asked(None, words::STOPPED, kind, Moment(at)).expect("a first request writes a row")
    }

    fn told(stop: Option<StopKind>, checkpoint_at: Option<u64>) -> ScopeTold {
        ScopeTold {
            stop,
            checkpoint: checkpoint_at.map(|at| CheckpointSeen {
                digest: BlobHash::of(&at.to_be_bytes()),
                at: Moment(at),
            }),
        }
    }

    fn kinds() -> impl Strategy<Value = StopKind> {
        prop_oneof![Just(StopKind::Graceful), Just(StopKind::Force)]
    }

    /// A job this pack reads no grace of is told too, and its stop follows at the next look.
    #[test]
    fn a_job_of_another_scope_form_is_told_and_then_stopped() {
        let pin = WorkloadPin {
            scope_form: Name::new("a.form"),
            ..pinned(true, GRACE_MS)
        };
        let mut row = row(StopKind::Graceful, 1_000);
        assert_eq!(due(&row, Some(&pin), Moment(1_000)), Due::Checkpoint);
        row.checkpoint_asked_at = Some(Moment(1_000));
        let next = due(&row, Some(&pin), Moment(1_001));
        assert_eq!(next, Due::Stop(StopKind::Graceful));
    }

    /// The scope's word stands over what was sent: a job that ended by itself is not said to be stopped.
    #[test]
    fn the_scope_says_which_stop_ended_the_job() {
        let sent = CancelRow {
            sent: Some(StopKind::Force),
            ..row(StopKind::Force, 1)
        };
        let of = |told: Option<ScopeTold>, cause| ended_by(&sent, told.as_ref(), &cause);
        let graceful = told(Some(StopKind::Graceful), None);
        assert_eq!(of(Some(graceful), words::EXITED), Some(StopKind::Graceful));
        assert_eq!(of(Some(told(None, None)), words::EXITED), None);
        assert_eq!(of(None, words::EXITED), Some(StopKind::Force));
        let unsent = row(StopKind::Force, 1);
        assert_eq!(ended_by(&unsent, None, &words::EXITED), None);
        assert_eq!(
            ended_by(&unsent, None, &words::STOPPED),
            Some(StopKind::Force)
        );
    }

    proptest! {
        /// Requests in any order leave the strongest kind asked for, the first moment and the first reason; a request
        /// that is not stronger than all before it writes nothing.
        #[test]
        fn the_strongest_request_is_in_force(asks in prop::collection::vec(kinds(), 1..12)) {
            let mut standing: Option<CancelRow> = None;
            for (n, kind) in asks.iter().enumerate() {
                let before = standing.as_ref().map(|row| row.kind);
                let next = asked(standing.as_ref(), words::STOPPED, *kind, Moment(n as u64));
                prop_assert_eq!(next.is_some(), Some(*kind) > before);
                standing = next.or(standing);
                let now = standing.as_ref().expect("a first request writes a row");
                prop_assert_eq!(Some(now.kind), asks[..=n].iter().max().copied());
                prop_assert_eq!(now.at, Moment(0));
            }
        }

        /// A force never asks for a checkpoint and never waits. A graceful stop asks for one only of a resumable job,
        /// waits no longer than the job's grace, and stops at once on a checkpoint newer than the request.
        #[test]
        fn a_stop_waits_for_a_checkpoint_only_when_it_may(
            kind in kinds(),
            resumable in any::<bool>(),
            grace_ms in 0..2_000u64,
            checkpoint_asked_after in prop::option::of(0..2_000u64),
            checkpoint_at in prop::option::of(0..4_000u64),
            stop in prop::option::of(kinds()),
            later in 0..6_000u64,
        ) {
            let at = 1_000;
            let pin = pinned(resumable, grace_ms);
            let asked_at = checkpoint_asked_after.map(|after| Moment(at + after));
            let row = CancelRow { checkpoint_asked_at: asked_at, ..row(kind, at) };
            let row = heard(row, Some(&told(stop, checkpoint_at)));
            let now = Moment(at + later);
            let is = due(&row, Some(&pin), now);
            let newer = checkpoint_at.is_some_and(|done| done > at);
            prop_assert_eq!(row.checkpoint.is_some(), newer);
            let straight = kind == StopKind::Force || !resumable || newer || stop.is_some();
            let expected = match asked_at {
                _ if straight => Due::Stop(kind),
                None => Due::Checkpoint,
                Some(told) if now.0 >= told.0 + grace_ms => Due::Stop(kind),
                Some(_) => Due::Wait,
            };
            prop_assert_eq!(is, expected);
            // What is stopped stays stopped: no later moment and no later word of the scope takes it back.
            if let Due::Stop(_) = is {
                let after = heard(row, Some(&told(None, None)));
                prop_assert_eq!(due(&after, Some(&pin), Moment(now.0 + later)), is);
            }
        }

        /// The latest checkpoint newer than the request stands, in whatever order the scope tells of them.
        #[test]
        fn the_latest_checkpoint_after_the_request_is_kept(
            seen in prop::collection::vec(prop::option::of(0..100u64), 0..12),
        ) {
            let mut row = row(StopKind::Graceful, 50);
            for at in &seen {
                row = heard(row, Some(&told(None, *at)));
            }
            let latest = seen.iter().flatten().copied().filter(|at| *at > 50).max();
            prop_assert_eq!(row.checkpoint.map(|seen| seen.at.0), latest);
        }
    }
}
