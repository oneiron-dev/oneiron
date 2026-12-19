//! The placing loop: one pass over the open orders. An open order holds no device and no money; attempt n + 1 is
//! not placed while attempt n is open; an attempt whose end is not known is not placed again.

mod choice;

use super::{Call, answer, numbered, part, parted, refuse};
use crate::after::{AfterPick, RetryPolicy, after_rule};
use crate::decider::{SlotPolicy, ask_for, decided};
use crate::forms::{
    AttemptPhase, AttemptRow, Blocker, BoxDownRow, BoxRow, BoxState, CancelRow, Decision, End,
    OfferRow, OpenRow, OrderRow, OrderState, OrderStateRow, PassReport, PlacementRow, RentState,
    SlotAnswer, Wait, WorkloadRow,
};
use crate::{blocker, fit, keys, kinds, ports, purposes, rank, words};
use core_pack_api::Answer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Expected, RowKey};
use std::collections::{BTreeMap, BTreeSet};

/// The key one attempt is known by at a scope and at a provider. A retry is a new attempt under a new key.
pub(super) fn attempt_key(order: Id, n: u16) -> Id {
    Id::of(purposes::ATTEMPT_KEY, &[order.as_bytes(), &n.to_be_bytes()])
}

// Only a placement with no attempt by the end of its start window can
// take the unasked-launch cancellation path, never a serving lookup.
fn expired_placement(
    placement: &PlacementRow,
    n: u16,
    now: Moment,
    window_ms: u64,
) -> Option<AttemptRow> {
    fit::window_passed(placement.at, now, window_ms).then_some(AttemptRow {
        phase: AttemptPhase::Unconfirmed,
        key: placement.key,
        machine: placement.machine,
        try_number: u32::from(n),
        cutoff_at: None,
        started_at: now,
        end: None,
        unconfirmed_since: Some(now),
        launch_not_asked: true,
        lookup_erred_since: None,
        output_owed_since: None,
    })
}

struct Waiting {
    id: Id,
    order: OrderRow,
    state: OrderStateRow,
    next: u16,
    started_before: bool,
}

/// True when an ended attempt is a proved zero-use measured admission veto taken before
/// any launch was asked of the scope. Such a refusal is not a workload failure and does
/// not consume the finite after-retry count or strand `retry_safe = false`.
fn is_measured_presend_veto(attempt: &AttemptRow, end: &End) -> bool {
    attempt.phase == AttemptPhase::Ended
        && attempt.launch_not_asked
        && end.occupied_ms == 0
        && end.exit.is_none()
        && end.checkpoint.is_none()
        && crate::fleet::admission::is_admission_word(&end.cause)
}

fn apply_after_pick(pick: AfterPick, end: &End, state: &mut OrderStateRow) -> Option<OrderState> {
    match pick {
        AfterPick::Done => Some(OrderState::Done),
        AfterPick::GiveUp => Some(OrderState::GivenUp {
            why: end.cause.clone(),
        }),
        AfterPick::RetryNow => None,
        AfterPick::RetryAt(at) => {
            state.retry_not_before = Some(at);
            None
        }
    }
}

fn settle_ended_attempt(
    call: &Call,
    order: &OrderRow,
    attempt: &AttemptRow,
    end: &End,
    state: &mut OrderStateRow,
    retry: &RetryPolicy,
    now: Moment,
) -> Option<OrderState> {
    if is_measured_presend_veto(attempt, end) {
        return None;
    }
    let pinned = call.row::<WorkloadRow>(&RowKey::by_id(kinds::WORKLOAD, order.workload))?;
    let (pick, _) = after_rule(order, &pinned.pin, end, &state.tries_by_cause, retry, now);
    *state
        .tries_by_cause
        .entry(end.cause.as_str().to_string())
        .or_default() += 1;
    apply_after_pick(pick, end, state)
}

/// `gpu.loop.place`: reads the open orders, the offers and the attempts; writes each order's state and its next
/// placement. One pass ends before the next begins: the job fires again only after this act.
pub(super) fn pass(call: &Call) -> Result<Answer, Refusal> {
    let now = call.cx.at;
    let (mut report, mut batch) = (PassReport::default(), Batch::new());
    let retry = RetryPolicy::of_setting(call.setting(&keys::RETRY).unwrap_or(&Value::Absent));
    let mut offers = call.offers();
    let window_ms = call.window_ms();
    // The open attempts, counted by workload (the rank rule) and by each cap their order counts against.
    let (mut running, mut capped): (BTreeMap<Id, u32>, BTreeMap<String, u32>) =
        (BTreeMap::new(), BTreeMap::new());
    let mut count = |order: &OrderRow| {
        *running.entry(order.workload).or_default() += 1;
        order
            .limits
            .caps
            .iter()
            .for_each(|cap| *capped.entry(cap.clone()).or_default() += 1);
    };
    let mut waiting = Vec::new();
    for (key, _) in call.rows::<OpenRow>(&kinds::OPEN, &[]) {
        let Some((id, _)) = parted(&key) else {
            continue;
        };
        let (Some(order), Some(mut state)) = (
            call.row::<OrderRow>(&RowKey::by_id(kinds::ORDER, id)),
            call.state(id),
        ) else {
            continue;
        };
        let last_placement = call.placements(id).pop();
        let last = last_placement.as_ref().map(|(n, _)| *n);
        let attempts = call.attempts(id);
        let started_before = attempts.iter().any(|(_, a)| {
            !a.end
                .as_ref()
                .is_some_and(|e| is_measured_presend_veto(a, e))
        });
        let cancelled = call
            .row::<CancelRow>(&part(kinds::CANCEL, id, &[]))
            .is_some();
        if let Some((n, placement)) = last_placement {
            match attempts
                .into_iter()
                .find(|(m, _)| *m == n)
                .map(|(_, attempt)| attempt)
            {
                // A cancel is the way out of an attempt no machine's launch stands behind: it ends as stopped and
                // the order closes, so nothing is placed again; a key that runs under it after all is one no open
                // order knows, and its machine's next pass stops it.
                Some(attempt)
                    if attempt.phase == AttemptPhase::Unconfirmed
                        && attempt.launch_not_asked
                        && cancelled =>
                {
                    let end = End {
                        cause: words::STOPPED,
                        occupied_ms: 0,
                        exit: None,
                        checkpoint: None,
                    };
                    let ended = AttemptRow {
                        phase: AttemptPhase::Ended,
                        end: Some(end),
                        ..attempt
                    };
                    batch = call.put_as_read(
                        batch,
                        call.draft_beside(
                            &RowKey::by_id(kinds::ORDER, id),
                            numbered(kinds::ATTEMPT, id, n),
                            &ended,
                        )?,
                    );
                    close(
                        call,
                        &mut batch,
                        &mut report,
                        id,
                        OrderStateRow {
                            state: OrderState::Cancelled,
                            ..state
                        },
                    )?;
                    continue;
                }
                // An unconfirmed end: the order waits for it, and no attempt is placed again.
                Some(attempt) if attempt.phase == AttemptPhase::Unconfirmed => {
                    let blocked = vec![Blocker {
                        word: words::ATTEMPT_UNCONFIRMED,
                        machine: Some(attempt.machine),
                        key: Some(keys::WRITE_OFF_WAIT_MS),
                        clears_at: None,
                    }];
                    write_state(
                        call,
                        &mut batch,
                        id,
                        OrderStateRow {
                            state: OrderState::Open {
                                blocked,
                                earliest: None,
                            },
                            ..state
                        },
                    )?;
                    report.waiting += 1;
                    continue;
                }
                Some(attempt) => match attempt.end.clone() {
                    // Attempt n ended: the after rule says what follows, once. A cancelled order has nothing to follow.
                    // (An attempt that was unconfirmed and whose end the scope told after all is attempt n as well.)
                    Some(end)
                        if (state.state == (OrderState::Placed { n })
                            || waits_unconfirmed(&state.state))
                            && !cancelled =>
                    {
                        if let Some(closed) = settle_ended_attempt(
                            call, &order, &attempt, &end, &mut state, &retry, now,
                        ) {
                            close(
                                call,
                                &mut batch,
                                &mut report,
                                id,
                                OrderStateRow {
                                    state: closed,
                                    ..state
                                },
                            )?;
                            continue;
                        }
                    }
                    Some(_) => {}
                    // Attempt n is open: attempt n + 1 is not placed. An attempt the scope can tell of again is
                    // unconfirmed no more: its order is placed, as before.
                    None => {
                        if waits_unconfirmed(&state.state) {
                            write_state(
                                call,
                                &mut batch,
                                id,
                                OrderStateRow {
                                    state: OrderState::Placed { n },
                                    ..state
                                },
                            )?;
                        }
                        // An open attempt on a machine whose offer is old: its machine does not look it up, so the
                        // placing side writes it unconfirmed. The Owner can then write it off; the machine, back,
                        // takes the state its scope tells. The row is expected as this pass read it: an end the
                        // serving pass wrote meanwhile is never written over with no end.
                        if offers
                            .iter()
                            .find(|(machine, _)| *machine == attempt.machine)
                            .is_none_or(|(_, offer)| {
                                fit::window_passed(offer.seen_at, now, window_ms)
                            })
                        {
                            let row = AttemptRow {
                                phase: AttemptPhase::Unconfirmed,
                                unconfirmed_since: Some(now),
                                ..attempt
                            };
                            batch = call.put_as_read(
                                batch,
                                call.draft_beside(
                                    &RowKey::by_id(kinds::ORDER, id),
                                    numbered(kinds::ATTEMPT, id, n),
                                    &row,
                                )?,
                            );
                        }
                        count(&order);
                        continue;
                    }
                },
                // Placed and not yet taken by its machine: the attempt is open. After the start window the placing
                // side writes it UNCONFIRMED, only while no machine wrote one: it has no word of the machine, which
                // may have launched the key and not yet brought its row. "Never started" is the serving machine's
                // word alone; until then the order waits, and a cancel or the Owner's write-off is its way out.
                None => {
                    if let Some(row) = expired_placement(&placement, n, now, window_ms) {
                        let attempt_key = numbered(kinds::ATTEMPT, id, n);
                        batch = batch.expect(attempt_key.clone(), Expected::Absent).put(
                            call.draft_beside(&RowKey::by_id(kinds::ORDER, id), attempt_key, &row)?,
                        );
                    }
                    count(&order);
                    continue;
                }
            }
        }
        // A cancel that waited for its attempt's end: the end is in, and the order closes as cancelled.
        if cancelled {
            close(
                call,
                &mut batch,
                &mut report,
                id,
                OrderStateRow {
                    state: OrderState::Cancelled,
                    ..state
                },
            )?;
            continue;
        }
        waiting.push(Waiting {
            id,
            order,
            state,
            next: last.map_or(1, |n| n + 1),
            started_before,
        });
    }
    let ranked = rank::rank(
        &waiting.iter().map(|w| (w.id, &w.order)).collect::<Vec<_>>(),
        &running,
    );
    let caps = call
        .setting(&keys::CAPS)
        .and_then(Value::as_map)
        .cloned()
        .unwrap_or_default();
    let options = (
        call.setting_int(&keys::RANK_OPTIONS_MAX, 8) as usize,
        call.setting_int(&keys::PLACE_OPTIONS_MAX, 6) as usize,
    );
    let mut expected_evidence: BTreeSet<Id> = BTreeSet::new();
    let by_id: BTreeMap<Id, &Waiting> = waiting.iter().map(|w| (w.id, w)).collect();
    for (position, id) in ranked.iter().enumerate() {
        let Some(Waiting {
            id,
            order,
            state,
            next,
            started_before,
        }) = by_id.get(id).copied()
        else {
            continue;
        };
        let (id, n) = (*id, *next);
        // Its `Until` time passed before an attempt was made: it is given up, whether it could run or not.
        if !started_before && matches!(order.wait, Wait::Until(until) if until <= now) {
            close(
                call,
                &mut batch,
                &mut report,
                id,
                OrderStateRow {
                    state: OrderState::GivenUp {
                        why: words::WAIT_OVER,
                    },
                    ..state.clone()
                },
            )?;
            continue;
        }
        let mut blocked = Vec::new();
        if let Some(at) = state.retry_not_before.filter(|at| *at > now) {
            blocked.push(Blocker {
                word: words::RETRY_NOT_BEFORE,
                machine: None,
                key: Some(keys::RETRY),
                clears_at: Some(at),
            });
        }
        if order
            .after
            .is_some_and(|before| call.state(before).map(|s| s.state) != Some(OrderState::Done))
        {
            blocked.push(Blocker {
                word: words::AFTER_ORDER,
                machine: None,
                key: None,
                clears_at: None,
            });
        }
        // A cap the order counts against is full: `gpu.caps` holds, by the cap's name, how many attempts may be open.
        for cap in &order.limits.caps {
            if caps
                .get(cap)
                .and_then(Value::as_int)
                .is_some_and(|most| i64::from(capped.get(cap).copied().unwrap_or(0)) >= most)
            {
                blocked.push(Blocker {
                    word: words::CAP_FULL,
                    machine: None,
                    key: Some(keys::CAPS),
                    clears_at: None,
                });
            }
        }
        if blocked.is_empty() {
            let Some(pinned) =
                call.row::<WorkloadRow>(&RowKey::by_id(kinds::WORKLOAD, order.workload))
            else {
                continue;
            };
            let per_machine: Vec<Vec<Blocker>> = offers
                .iter()
                .map(|(machine, offer)| {
                    super::place_exit::blockers(call, id, order, &pinned, *machine, offer, false)
                })
                .collect::<Result<_, _>>()?;
            let candidates: Vec<(Id, &OfferRow)> = offers
                .iter()
                .zip(&per_machine)
                .filter(|(_, reasons)| reasons.is_empty())
                .map(|((machine, offer), _)| (*machine, offer))
                .collect();
            let default_only = order.limits.machines.len() == 1;
            if let Some(chosen) =
                choice::choose(call, id, order, &candidates, options.1, default_only)
            {
                let Some((_, offer)) = offers
                    .iter_mut()
                    .find(|(machine, _)| *machine == chosen.machine)
                else {
                    continue;
                };
                let devices = fit::devices_for(&order.request, offer, &order.limits.devices)
                    .unwrap_or_default();
                let key = attempt_key(chosen.order, n);
                fit::hold(
                    offer,
                    &order.request,
                    &devices,
                    key,
                    order.cutoff_ms.map(|ms| Moment(now.0.saturating_add(ms))),
                );
                let row = PlacementRow {
                    machine: chosen.machine,
                    devices,
                    box_id: None,
                    hold: None,
                    key,
                    ranked: rank::rank_decision(&ranked, position, options.0),
                    placed: chosen.placed,
                    at: now,
                };
                // The start's own check: the order is still open as this pass read it, attempt n is its next one,
                // and the winning machine's offer/sample/policy evidence still stands at the read versions.
                if expected_evidence.insert(chosen.machine) {
                    batch = crate::fleet::expect_slot_evidence(call, batch, chosen.machine);
                }
                batch = batch
                    .expect(part(kinds::OPEN, id, &[]), Expected::Present)
                    .expect(numbered(kinds::PLACEMENT, id, n), Expected::Absent);
                batch = batch.put(call.draft_beside(
                    &RowKey::by_id(kinds::ORDER, id),
                    numbered(kinds::PLACEMENT, id, n),
                    &row,
                )?);
                write_state(
                    call,
                    &mut batch,
                    id,
                    OrderStateRow {
                        state: OrderState::Placed { n },
                        retry_not_before: None,
                        ..state.clone()
                    },
                )?;
                report.placed.push((id, n, chosen.machine));
                *running.entry(order.workload).or_default() += 1;
                order
                    .limits
                    .caps
                    .iter()
                    .for_each(|cap| *capped.entry(cap.clone()).or_default() += 1);
                continue;
            }
            // No machine fits now. An order that no offered machine can ever run, or that does not wait, is given
            // up. With no offer at all the order waits: a machine's offer is made again at its next pass.
            if (!per_machine.is_empty() && blocker::never_by_waiting(&per_machine))
                || order.wait == Wait::No
            {
                let why = per_machine
                    .iter()
                    .flatten()
                    .next()
                    .map_or(words::NO_MACHINE, |reason| reason.word.clone());
                close(
                    call,
                    &mut batch,
                    &mut report,
                    id,
                    OrderStateRow {
                        state: OrderState::GivenUp { why },
                        ..state.clone()
                    },
                )?;
                continue;
            }
            blocked = per_machine.into_iter().flatten().collect();
            // A machine the order is limited to that offers nothing is not read as idle: it is not ready.
            blocked.extend(
                order
                    .limits
                    .machines
                    .iter()
                    .filter(|machine| offers.iter().all(|(offered, _)| offered != *machine))
                    .map(|machine| Blocker {
                        word: words::MACHINE_NOT_READY,
                        machine: Some(*machine),
                        key: None,
                        clears_at: None,
                    }),
            );
            if blocked.is_empty() {
                blocked.push(Blocker {
                    word: words::NO_MACHINE,
                    machine: None,
                    key: Some(keys::SCOPE_FILLED_BY),
                    clears_at: None,
                });
            }
        }
        let earliest = blocker::earliest(&blocked);
        write_state(
            call,
            &mut batch,
            id,
            OrderStateRow {
                state: OrderState::Open { blocked, earliest },
                ..state.clone()
            },
        )?;
        report.waiting += 1;
    }
    boxes_looked_up(call, &mut batch, now)?;
    Ok(Answer {
        batch,
        ..answer(&report)
    })
}

/// Every box that is neither gone nor lost: one that may be let go (the one rule of `gpu.box.let_go`) is let go
/// with ONE request at its provider, through the port as the rent went; any other is looked up, and a box that is
/// letting go and that its provider still has is asked again (after the wait of `gpu.rent.down_again_after_ms`, or
/// at once on the word `gpu.rent_delete_failed`; while the mark of a held request stands, neither). Of a look-up: a box that was asked for and is up is written up with its resource; a box the provider took away, or has
/// none of under the key, is lost. What the provider cannot tell changes nothing: the box stays as it is and is
/// asked again at the next pass. A let-go whose fill is held for an ask (a provider's entry that asks) does not
/// stop the pass, which places the orders of the whole vault: the box is written letting go, the held request is
/// kept by this act that ends done, and the look-up of a later pass reads what became of the box; the loop asks
/// again only as said above, each time under the same rule of asking. The act that is told "held" writes the mark's
/// row beside the box (`gpu.box_down`) and never the box's own row, which the held request is bound to.
fn boxes_looked_up(call: &Call, batch: &mut Batch, now: Moment) -> Result<(), Refusal> {
    for (key, row) in call.rows::<BoxRow>(&kinds::BOX, &[]) {
        let Some(box_id) = Id::from_stored(&key) else {
            continue;
        };
        // A lost box is looked at once more only when the Owner wrote it off for a word that then came as "sent":
        // its let-go is owed.
        if row.state == BoxState::Gone
            || (row.state == BoxState::Lost && !(row.let_go_owed && row.up_told == Some(true)))
        {
            continue;
        }
        let row_key = RowKey::by_id(kinds::BOX, box_id);
        let owed = row.let_go_owed
            || (row.state != BoxState::LettingGo && super::renting::may_be_let_go(call, &row));
        // Every call of the port for a box names the place where the box's row stands, as the request to take it
        // down does: its provider keeps the account and its own row of the box there.
        let look_up = |batch, row| super::place_exit::look_up(call, batch, box_id, row);
        let after = match (row.up_told, row.state) {
            // A create told "not confirmed" may have made a box: its provider is asked what it shows under the key,
            // with the word left out, so that it answers on what it shows and never "gone" by silence. A box it shows
            // is up and its create was sent: the next pass sends an owed let-go. Any other answer tells nothing, and
            // the box stays for the Owner's write-off after the wait.
            (None, BoxState::CreateNotKnown) => match look_up(batch, &row)? {
                Some(RentState::Up {
                    resource, machine, ..
                }) => BoxRow {
                    state: BoxState::Up,
                    resource: Some(resource),
                    machine,
                    up_told: Some(true),
                    let_go_owed: owed,
                    ..row.clone()
                },
                _ => BoxRow {
                    let_go_owed: owed,
                    ..row.clone()
                },
            },
            // The word on the create has not come: no request to take the box down is sent, since "gone" or "not there"
            // before the create left is no proof, and the create could leave afterwards. A positive Up answer from the
            // provider proves the box exists and reads its observer and term.
            // The create was never sent: no box was made, there is nothing to take down, and the box is gone.
            (Some(false), _) => BoxRow {
                state: BoxState::Gone,
                let_go_owed: false,
                ..row.clone()
            },
            (
                None,
                BoxState::Asked
                | BoxState::UpNotTold
                | BoxState::Stopped
                | BoxState::LettingGo
                | BoxState::Gone
                | BoxState::Lost,
            ) => super::place_exit::pending_box(call, batch, box_id, &row, owed, now)?,
            (Some(true), _) | (None, BoxState::Up) => {
                // The word came late (or the create itself answered Up): the box is confirmed at its provider.
                let row = BoxRow {
                    up_told: Some(true),
                    state: if matches!(row.state, BoxState::UpNotTold | BoxState::CreateNotKnown) {
                        BoxState::Asked
                    } else {
                        row.state
                    },
                    ..row.clone()
                };
                // A request of the box that is held for an ask is marked beside it (`gpu.box_down`): the box is then
                // read as letting go, and its own row is left as it stands, since the held request is bound to it.
                let held: Option<BoxDownRow> = call.row(&super::renting::down_key(box_id));
                let state = if held.is_some() {
                    BoxState::LettingGo
                } else {
                    row.state
                };
                // The mark STANDS for the wait of the Setting, counted from its `at`, and no longer, whatever became
                // of the held request (the Owner said no, never answered, or said yes and the request did not take
                // with no word from the provider): a mark never stands for good.
                let wait_ms = call.setting_int(
                    &keys::RENT_DOWN_AGAIN_AFTER_MS,
                    crate::declaration::defaults::RENT_DOWN_AGAIN_AFTER_MS,
                );
                let marked = held.is_some_and(|mark| now.0 < mark.at.0.saturating_add(wait_ms));
                let down = |batch: &mut Batch, row: &BoxRow| -> Result<Option<BoxRow>, Refusal> {
                    match super::place_exit::try_down(call, batch, box_id, row, now)? {
                        super::place_exit::DownStep::Sent(sent) => Ok(Some(sent)),
                        _ => Ok(None),
                    }
                };
                let taken = if owed && state != BoxState::LettingGo {
                    match super::place_exit::try_down(call, batch, box_id, &row, now)? {
                        super::place_exit::DownStep::Sent(sent) => Some(sent),
                        super::place_exit::DownStep::Held => continue,
                        super::place_exit::DownStep::Unavailable => None,
                    }
                } else {
                    None
                };
                if let Some(sent) = taken {
                    sent
                } else {
                    let Some(told) = look_up(batch, &row)? else {
                        continue;
                    };
                    // A box that is letting go and that its provider still has is asked to go AGAIN: at once on the
                    // provider's word that its last delete failed; after the wait of the Setting, counted from the
                    // last request, when it shows the box up or stopped with its disk kept (a delete may still run
                    // inside that wait). Each request is counted on the row and goes as the first went. No count of
                    // requests settles the box: only the provider's "gone" does.
                    // ONE standing ask for a box: while a mark stands NOTHING is sent, on the word as well (the held
                    // request may have left on the Owner's yes and failed: it waits for the mark's end like any
                    // other). Past the mark's wait ONE new request is sent; held again, its mark replaces the old
                    // one in the same batch, so the loop asks once in each wait and a box never bills on unasked.
                    let letting_go = state == BoxState::LettingGo;
                    let waited = row
                        .down_at
                        .is_none_or(|at| now.0 >= at.0.saturating_add(wait_ms));
                    // Some providers identify the observer only on a later Up. Never touch the
                    // box row while a held take-down mark stands; look_up keeps it beside the term.
                    let row = with_observer(row, &told, held.is_some());
                    match told {
                        RentState::Up { .. } if matches!(state, BoxState::Asked | BoxState::Up) => {
                            BoxRow {
                                state: BoxState::Up,
                                ..row
                            }
                        }
                        RentState::Gone { .. } => BoxRow {
                            state: BoxState::Gone,
                            ..row
                        },
                        RentState::Refused { word }
                            if letting_go && word == words::RENT_DELETE_FAILED && marked =>
                        {
                            continue;
                        }
                        RentState::Up { .. } | RentState::TakenAway
                            if letting_go && held.is_some() && (marked || !waited) =>
                        {
                            continue;
                        }
                        RentState::Up { .. } | RentState::TakenAway if letting_go && !waited => row,
                        RentState::Refused { word }
                            if letting_go && word == words::RENT_DELETE_FAILED =>
                        {
                            match down(batch, &row)? {
                                Some(sent) => sent,
                                None => continue,
                            }
                        }
                        RentState::Up { .. } | RentState::TakenAway if letting_go => {
                            match down(batch, &row)? {
                                Some(sent) => sent,
                                None => continue,
                            }
                        }
                        // "Not there" once is no proof for a box whose request's outcome is not known: the request may
                        // land later and bill to its end. Such a box is asked again until the end it was asked with
                        // has passed.
                        RentState::NotThere if state == BoxState::Asked && now < row.ends_at => row,
                        RentState::TakenAway | RentState::NotThere | RentState::Refused { .. } => {
                            BoxRow {
                                state: BoxState::Lost,
                                ..row
                            }
                        }
                        _ if held.is_some() => continue,
                        _ => row,
                    }
                }
            }
        };
        if after == row {
            continue;
        }
        // A written box takes the mark of its held request away: that request leaves no more.
        *batch = super::renting::down_mark_gone(
            call,
            call.put_as_read(
                std::mem::take(batch),
                call.draft_beside(&row_key, row_key.clone(), &after)?,
            ),
            box_id,
        );
    }
    Ok(())
}

fn with_observer(row: BoxRow, told: &RentState, held: bool) -> BoxRow {
    match told {
        RentState::Up {
            resource, machine, ..
        } if !held => BoxRow {
            resource: row.resource.or_else(|| Some(resource.clone())),
            machine: row.machine.or(*machine),
            ..row
        },
        _ => row,
    }
}

/// The order waits for an attempt whose end was not confirmed.
fn waits_unconfirmed(state: &OrderState) -> bool {
    matches!(state, OrderState::Open { blocked, .. } if blocked.iter().any(|reason| reason.word == words::ATTEMPT_UNCONFIRMED))
}

/// The decision of a slot: the default rule's, unless a decider is named and picks one of the rule's options.
pub(super) fn decide(call: &Call, slot: Name, rule: Decision) -> Decision {
    let policy = SlotPolicy::of_settings(&call.cx.settings);
    let (Some(filler), Some(ask)) = (policy.filled_by.clone(), ask_for(slot, &rule, &[], &policy))
    else {
        return rule;
    };
    let reply: Option<SlotAnswer> = call
        .ask_port(ports::DECIDE, ports::DECIDE_CHOOSE, &filler, &ask, None)
        .ok();
    decided(&ask, rule, reply.as_ref(), &filler)
}

/// Writes an order's state where the order lies, when it changed, expected as this pass read it: a cancel or a
/// write-off that closed the order meanwhile is not written over.
fn write_state(
    call: &Call,
    batch: &mut Batch,
    id: Id,
    state: OrderStateRow,
) -> Result<(), Refusal> {
    if call.state(id).as_ref() != Some(&state) {
        *batch = call.put_as_read(
            std::mem::take(batch),
            call.draft_beside(
                &RowKey::by_id(kinds::ORDER, id),
                part(kinds::ORDER_STATE, id, &[]),
                &state,
            )?,
        );
    }
    Ok(())
}

/// Closes an order: its last state, and it is open no more.
fn close(
    call: &Call,
    batch: &mut Batch,
    report: &mut PassReport,
    id: Id,
    state: OrderStateRow,
) -> Result<(), Refusal> {
    if matches!(
        state.state,
        OrderState::Open { .. } | OrderState::Placed { .. }
    ) {
        return Err(refuse(
            words::ORDER_CLOSED,
            "an order is closed only with a closed state",
        ));
    }
    write_state(call, batch, id, state)?;
    *batch = std::mem::take(batch).delete(part(kinds::OPEN, id, &[]));
    report.closed.push(id);
    Ok(())
}
