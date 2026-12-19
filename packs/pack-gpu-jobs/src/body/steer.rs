//! `gpu.order.steer`: a caller's disposition of one of its own waiting home orders. One side row beside the order
//! (`gpu.order_steer`) holds it: the order is set aside and returned under its same id, or takes a level within its
//! company's share. The order's own row stays as it was placed; a steer places nothing, holds no capacity and calls
//! no port or device.

use super::{Call, answer, numbered, orders::order_id_by_key, part, refuse};
use crate::forms::{
    AttemptPhase, Blocker, CancelRow, OpenRow, OrderRow, OrderState, OrderStateRow, SteerAction,
    SteerArgs, SteerLevel, SteerOutcome, SteerRow, Wait,
};
use crate::{blocker, kinds, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Expected, RowKey};

/// The level every order starts at, unheld.
fn initial(at: Moment) -> SteerRow {
    SteerRow {
        held: false,
        level: SteerLevel::default(),
        reason: String::new(),
        at,
    }
}

pub(super) fn level_word(level: SteerLevel) -> Name {
    match level {
        SteerLevel::Critical => words::ORDER_STEER_CRITICAL,
        SteerLevel::High => words::ORDER_STEER_HIGH,
        SteerLevel::Middle => words::ORDER_STEER_MIDDLE,
        SteerLevel::Low => words::ORDER_STEER_LOW,
    }
}

/// The words a disposition adds to an order's blockers; never a word of fit, of a wait or of a refusal.
pub(super) fn is_steer_word(word: &Name) -> bool {
    [
        words::ORDER_HELD,
        words::ORDER_STEER_CRITICAL,
        words::ORDER_STEER_HIGH,
        words::ORDER_STEER_MIDDLE,
        words::ORDER_STEER_LOW,
    ]
    .contains(word)
}

/// The blockers that say a disposition: `gpu.order_held` while the order is set aside, then its level's word.
pub(super) fn blockers_for(row: &SteerRow) -> Vec<Blocker> {
    let mut blocked = Vec::new();
    if row.held {
        blocked.push(blocker::because(words::ORDER_HELD, None));
    }
    blocked.push(blocker::because(level_word(row.level), None));
    blocked
}

/// `blocked` with the words of an older disposition taken out and those of `row` after the others.
pub(super) fn with_blockers(mut blocked: Vec<Blocker>, row: &SteerRow) -> Vec<Blocker> {
    blocked.retain(|b| !is_steer_word(&b.word));
    blocked.extend(blockers_for(row));
    blocked
}

/// A waiting order's state with `row`'s disposition laid over its blockers; any other state as it is.
pub(super) fn seen_state(mut state: OrderStateRow, row: &SteerRow) -> OrderStateRow {
    if let OrderState::Open { blocked, .. } = &mut state.state {
        *blocked = with_blockers(std::mem::take(blocked), row);
    }
    state
}

/// A placement claims the order from the moment it is written, before any machine writes its attempt. Only a
/// confirmed end for every placement, with no uncertainty remaining, leaves the order waiting (a retry) again.
fn claimed(call: &Call, id: Id) -> bool {
    let attempts = call.attempts(id);
    let placements = call.placements(id);
    attempts.len() != placements.len()
        || attempts.iter().zip(placements).any(|((n, a), (m, _))| {
            *n != m
                || a.phase != AttemptPhase::Ended
                || a.end.is_none()
                || a.unconfirmed_since.is_some()
                || a.lookup_erred_since.is_some()
                || a.launch_not_asked
        })
}

fn waits_on_attempt(state: &OrderState) -> bool {
    super::placing::waits_unconfirmed(state)
        || matches!(
            state,
            OrderState::Open { blocked, .. }
                if blocked.iter().any(|b| b.word == words::ATTEMPT_OPEN)
        )
}

/// Only an open home order that waits for placement is steered: none with a claim or an attempt outstanding, a stop
/// (a cancel) asked, an end not confirmed, or a wait that is over.
fn steerable(call: &Call, id: Id) -> Result<u16, Refusal> {
    let none = || {
        refuse(
            words::NO_ORDER_UNDER_KEY,
            "no order stands under this caller's key here",
        )
    };
    let order_key = RowKey::by_id(kinds::ORDER, id);
    let stored = call
        .view
        .get(&order_key)
        .filter(|row| row.place == call.cx.place)
        .ok_or_else(none)?;
    let order: OrderRow = stored.read_in_form().map_err(|_| none())?;
    if order.rent_from.is_some() {
        let why = "an order that may rent a box is no home job: it is not steered";
        return Err(refuse(words::ORDER_NOT_LOCAL, why));
    }
    let state = call.state(id).ok_or_else(none)?.state;
    let open = call.row::<OpenRow>(&part(kinds::OPEN, id, &[])).is_some();
    if !open || !matches!(state, OrderState::Open { .. } | OrderState::Placed { .. }) {
        return Err(refuse(words::ORDER_CLOSED, "the order is closed already"));
    }
    // A cancel stands only while an attempt runs, and is final. The serving side may have written an end that the
    // placing side has not read yet: still claimed.
    let stop = part(kinds::CANCEL, id, &[]);
    if call.row::<CancelRow>(&stop).is_some()
        || !matches!(state, OrderState::Open { .. })
        || waits_on_attempt(&state)
        || claimed(call, id)
    {
        let why = "the order is placed, runs, is stopping or waits for an attempt's end";
        return Err(refuse(words::ORDER_CLAIMED, why));
    }
    // Its `Until` passed before an attempt was made: the next pass gives it up, whatever its disposition.
    let next = call.placements(id).last().map_or(1, |(n, _)| n + 1);
    if next == 1 && matches!(order.wait, Wait::Until(until) if until <= call.cx.at) {
        return Err(refuse(
            words::WAIT_OVER,
            "the order's wait is over: it is given up, not set aside",
        ));
    }
    Ok(next)
}

/// The side row after `action`. Priority and withdraw act on an unheld order only, release on a held one; the
/// reason of a withdraw is kept while the order is held.
fn changed(before: Option<SteerRow>, action: SteerAction, at: Moment) -> Result<SteerRow, Refusal> {
    let held = before.as_ref().is_some_and(|row| row.held);
    match (held, action) {
        (false, SteerAction::Release(_)) => Err(refuse(
            words::ORDER_NOT_HELD,
            "the order is not held: there is nothing to release",
        )),
        // Released under its same id, at the level the release names; nothing of the order changes.
        (false, SteerAction::Priority(level)) | (true, SteerAction::Release(level)) => {
            Ok(SteerRow {
                level,
                ..initial(at)
            })
        }
        (true, _) => Err(refuse(
            words::ORDER_HELD,
            "the order is held: release it first",
        )),
        (false, SteerAction::Withdraw(reason)) => {
            if reason.trim().is_empty() {
                return Err(refuse(
                    words::INPUT_UNREADABLE,
                    "a withdraw names its reason",
                ));
            }
            let level = before.map(|row| row.level).unwrap_or_default();
            Ok(SteerRow {
                held: true,
                level,
                reason,
                at,
            })
        }
    }
}

/// `gpu.order.steer`: the order is found by the place of the call, the one the act is for and the caller's key, as
/// `gpu.order.place` made its id; never by a person or an order the caller names, so no one steers another's order.
pub(super) fn steer(call: &Call) -> Result<Answer, Refusal> {
    let Ok((SteerArgs { key, action }, [])) = postcard::take_from_bytes(&call.input.args) else {
        let why = "the arguments do not read as a caller's key and one action";
        return Err(refuse(words::INPUT_UNREADABLE, why));
    };
    let order = order_id_by_key(call, &key)?;
    let next = steerable(call, order)?;
    let key = part(kinds::STEER, order, &[]);
    let row = changed(call.row(&key), action, call.cx.at)?;
    // Both writes compare revisions. This one expects the order, its open marker, its state and the absence of any
    // cancel, next placement or attempt as it read them, and the placing pass expects this side row as it read it:
    // a steer and a pass made from the same read never both land, and a stale batch lands nothing.
    let batch = Batch::new()
        .expect(part(kinds::CANCEL, order, &[]), Expected::Absent)
        .expect(numbered(kinds::PLACEMENT, order, next), Expected::Absent)
        .expect(numbered(kinds::ATTEMPT, order, next), Expected::Absent);
    let batch = call.expect_as_read(batch, RowKey::by_id(kinds::ORDER, order));
    let batch = call.expect_as_read(batch, part(kinds::OPEN, order, &[]));
    let batch = call.expect_as_read(batch, part(kinds::ORDER_STATE, order, &[]));
    let batch = call.put_as_read(batch, call.draft(key, &row)?);
    let outcome = SteerOutcome {
        order,
        held: row.held,
        level: row.level,
    };
    Ok(Answer {
        batch,
        ..answer(&outcome)
    })
}
