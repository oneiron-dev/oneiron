//! The serving side: the loop that writes this machine's offer, takes the placements that name it, watches,
//! collects and ends; and the launch and the stop of one attempt through the scope the machine's Setting names.
//! The serving machine's own answer is the one that counts: a launch whose order no longer fits ends at zero
//! seconds, and nothing starts.

use super::cards::{Cards, Holder};
use super::orders::output_key;
use super::place_exit;
use super::{Call, answer, encode, not_answered, numbered, parted, refuse};
use crate::fleet::disk::Book;
use crate::fleet::window::{self, Terms};
use crate::forms::{
    AttemptPhase, AttemptRef, AttemptRow, CancelRow, DrainClearRow, End, KeepFree, OfferRow,
    OpenRow, OrderOutcome, OrderRow, OrderState, OrderStateRow, OutputStored, PassReport,
    PlacementRow, RanOn, ScopeFacts, ScopeKey, ScopeLaunch, ScopeLookedUp, ScopeOutput,
    ScopeOutputAsk, ScopeSignal, ScopeState, ScopeStop, ScopeTold, Signal, StopKind, WorkloadPin,
    WorkloadRow,
};
use crate::{blocker, fit, keys, kinds, ports, step, stop, words, write_off};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, BlobHash, Expected, RowKey};
use core_pack_api::{Answer, PortAnswer, PortCall};
use std::collections::{BTreeMap, BTreeSet};

/// The most bytes of one stretch of an output: the core's bound on one staging. An output of any length comes home
/// in stretches of this length, each asked of the scope and staged by itself, so one stretch at a time is in
/// working memory. It is no policy, and the pack bounds no output's whole length.
pub(super) const OUTPUT_STRETCH_BYTES: u64 = 64 * 1024 * 1024;

/// This machine's offer as it stands now: what its scope measures, with its own Settings as read here.
pub(super) fn offer_now(call: &Call, facts: ScopeFacts) -> OfferRow {
    let names = |key: &Name| {
        call.setting(key)
            .and_then(Value::as_list)
            .unwrap_or_default()
            .iter()
            .filter_map(|value| value.as_name().cloned())
            .collect()
    };
    let texts = |key: &Name| {
        call.setting(key)
            .and_then(Value::as_list)
            .unwrap_or_default()
            .iter()
            .filter_map(|value| value.as_text().map(str::to_string))
            .collect()
    };
    let name = |key: &Name, default: &'static str| {
        call.setting(key)
            .and_then(Value::as_name)
            .cloned()
            .unwrap_or(Name::new(default))
    };
    let free = |part: &str| {
        call.setting(&keys::MACHINE_KEEP_FREE)
            .and_then(Value::as_map)
            .and_then(|map| map.get(part))
            .and_then(Value::as_int)
            .unwrap_or(0)
            .max(0) as u64
    };
    let before = call.offer(facts.machine);
    OfferRow {
        execution: name(&keys::MACHINE_EXECUTION, "off"),
        network: names(&keys::MACHINE_NETWORK),
        roles: texts(&keys::MACHINE_WORK_ROLES),
        accepts: name(&keys::MACHINE_ACCEPTS, "any"),
        keep_free: KeepFree {
            threads: free("threads").try_into().unwrap_or(u32::MAX),
            memory_mib: free("memory_mib"),
        },
        // The Owner's clear is a row of its own (`gpu.drain_clear`): the offer has one writer, this loop.
        drain_cleared_at: call
            .view
            .get(&RowKey::by_id(kinds::DRAIN_CLEAR, facts.machine))
            .and_then(|row| row.read_in_form::<DrainClearRow>().ok())
            .map(|clear| clear.at),
        rented: super::renting::claim::box_here(call, facts.machine)
            .or(before.and_then(|offer| offer.rented)),
        seen_at: call.cx.at,
        facts,
    }
}

/// The attempt row of a state the scope answered, or `None` when the state leaves the row as it is.
fn settled(attempt: &AttemptRow, state: &ScopeState, now: Moment, window_ms: u64) -> AttemptRow {
    let (phase, end, cutoff_at) = match state {
        // A stop the scope took is not taken back by a look-up that still says running: the attempt stays stopping.
        ScopeState::Running { .. } if attempt.phase == AttemptPhase::Stopping => {
            (AttemptPhase::Stopping, None, attempt.cutoff_at)
        }
        ScopeState::Running { cutoff_at } => (AttemptPhase::Running, None, *cutoff_at),
        ScopeState::Stopping => (AttemptPhase::Stopping, None, attempt.cutoff_at),
        ScopeState::Ended { end, .. } => {
            (AttemptPhase::Ended, Some(end.clone()), attempt.cutoff_at)
        }
        // A launch that was asked and whose answer is not known: "not known" once is no proof that nothing started.
        // The attempt stays asked and is looked up again through its start window. After it, as for a running
        // attempt the scope does not know or cannot tell of, it is unconfirmed: never launched again by itself,
        // whatever its pin says of a retry, and looked up at every pass until the scope can tell.
        // This machine's own word on a key whose launch it never asked: it does not hold the key, so nothing started.
        // Old: the close `StartWindowPassed` came only after the node's own status "absent" on a dispatch its journal
        // never took (`gpu_execution_node/issuer/connector/sends.rs`, `status_absent`).
        ScopeState::NotKnown if attempt.launch_not_asked => (
            AttemptPhase::Ended,
            Some(ended_at_zero(words::START_WINDOW_PASSED)),
            attempt.cutoff_at,
        ),
        ScopeState::NotKnown
            if attempt.phase == AttemptPhase::Asked
                && !fit::window_passed(attempt.started_at, now, window_ms) =>
        {
            (AttemptPhase::Asked, None, attempt.cutoff_at)
        }
        ScopeState::NotKnown | ScopeState::CannotTell => {
            (AttemptPhase::Unconfirmed, None, attempt.cutoff_at)
        }
    };
    let unconfirmed_since =
        (phase == AttemptPhase::Unconfirmed).then(|| attempt.unconfirmed_since.unwrap_or(now));
    // The scope answered: the look-up errs no more, and a key it holds was launched, whoever wrote the row.
    AttemptRow {
        phase,
        end,
        cutoff_at,
        unconfirmed_since,
        launch_not_asked: attempt.launch_not_asked && phase == AttemptPhase::Unconfirmed,
        lookup_erred_since: None,
        ..attempt.clone()
    }
}

/// The reasons inside a launch that clear by trying again: the attempt never started. Any other reason is a pin
/// or a machine that changed, and is the attempt's cause as it is.
/// A closed lane is the Owner's switch, as execution is: the order waits until it opens again.
const RETRYABLE_LAUNCH_REASONS: [Name; 2] = [words::DEVICE_BUSY, words::LANE_CLOSED];

/// The core's words for a held fill it dropped because the row it was bound to changed, and for one the Owner
/// refused. Neither is a scope's word: neither says anything of what the machine can run.
/// The contract a pack builds against exports neither word, so they stand here as text, and the doors of
/// `tests/gpu_jobs/held_launch.rs` are the guard: a rename in the core turns both red (a dropped launch would read
/// as a scope's refusal again), and nothing else would say so.
const ENVELOPE_CHANGED: &str = "gate.envelope_changed";
const ASK_DENIED: &str = "gate.ask_denied";
const METER_NO_ROOM: &str = "gate.meter_no_room";
const METER_UNAVAILABLE: &str = "gate.meter_unavailable";

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) enum MeterSuspension {
    NoRoom { machine: Id },
    Unavailable { machine: Id },
}

pub(super) fn meter_suspension_key(order: Id, n: u16) -> RowKey {
    let mut rest = Vec::with_capacity(8);
    rest.extend_from_slice(&n.to_be_bytes());
    rest.extend_from_slice(b"/meter");
    super::part(kinds::ORDER_STATE, order, &rest)
}

fn scope_port_call(
    call: &Call,
    operation: Name,
    filler: &Name,
    order_key: &RowKey,
    bound: bool,
) -> PortCall {
    if bound {
        call.port_beside(ports::SCOPE, operation, filler, order_key)
    } else {
        PortCall::new(ports::SCOPE, operation).filled_by(filler.clone())
    }
}

fn refused_launch(reason: &Name) -> Name {
    if RETRYABLE_LAUNCH_REASONS.contains(reason) {
        words::NEVER_STARTED
    } else {
        reason.clone()
    }
}

fn ended_at_zero(cause: Name) -> End {
    End {
        cause,
        occupied_ms: 0,
        exit: None,
        checkpoint: None,
    }
}

fn already_taken(offer: &OfferRow, key: Id) -> bool {
    offer.facts.running.iter().any(|run| run.key == key) || offer.facts.ended.contains(&key)
}

// An immediate end with output has to go through the same collection pass as
// an end learned later. Never commit that end ahead of the bytes it promises.
fn launch_result(call: &Call, attempt: AttemptRow, state: ScopeState) -> AttemptRow {
    if matches!(&state, ScopeState::Ended { outputs, .. } if !outputs.is_empty()) {
        return AttemptRow {
            phase: AttemptPhase::Asked,
            launch_not_asked: false,
            unconfirmed_since: None,
            output_owed_since: Some(call.cx.at),
            ..attempt
        };
    }
    settled(&attempt, &state, call.cx.at, call.window_ms())
}

#[allow(clippy::too_many_arguments)]
fn start_blocker(
    call: &Call,
    book: &Book,
    id: Id,
    order: &OrderRow,
    terms: Option<&Terms>,
    pinned: &WorkloadRow,
    placement: &PlacementRow,
    offer: &OfferRow,
    cards: &Cards,
    meter_suspended: bool,
) -> Result<Option<Name>, Refusal> {
    let warm = crate::fleet::cache::Warm::of(call);
    let offer = &*warm.meets(call, id, order, offer);
    let shared = cards.met(id, &order.request, offer);
    let offer = shared.as_ref().unwrap_or(offer);
    let cancel = super::part(kinds::CANCEL, id, &[]);
    if call.row::<CancelRow>(&cancel).is_some() {
        Ok(Some(words::STOPPED))
    } else if !meter_suspended && fit::window_passed(placement.at, call.cx.at, call.window_ms()) {
        Ok(Some(words::START_WINDOW_PASSED))
    } else if offer.execution.as_str() != fit::EXECUTION_ON {
        Ok(Some(words::EXECUTION_OFF))
    } else if place_exit::pin_place(call, order.workload, pinned).is_none() {
        Ok(Some(words::WORKLOAD_SHAPE))
    } else {
        let (machine, key) = (placement.machine, Some(placement.key));
        let blocked =
            place_exit::blockers(call, book, id, order, terms, pinned, machine, offer, key)?;
        if let Some(reason) = blocked.first() {
            return Ok(Some(refused_launch(&reason.word)));
        }
        // Another device might fit, but the launch will name exactly the placed ones.
        let chosen = fit::devices_for(&order.request, offer, &placement.devices);
        Ok((chosen.as_ref() != Some(&placement.devices)).then_some(words::NEVER_STARTED))
    }
}

fn placement_status(
    call: &Call,
    id: Id,
    n: u16,
    filler: &Name,
    key: Id,
    bound: bool,
) -> ScopeState {
    let order_key = RowKey::by_id(kinds::ORDER, id);
    let port = scope_port_call(call, ports::SCOPE_LOOK_UP, filler, &order_key, bound);
    call.ask(
        &port,
        &ScopeKey { key },
        Some(&numbered(kinds::PLACEMENT, id, n)),
    )
    .unwrap_or(ScopeState::CannotTell)
}

// Only on this machine's scope answering "not known": that word alone frees the attempt's disk at once.
fn declined_end(attempt: AttemptRow, cause: Name) -> AttemptRow {
    AttemptRow {
        phase: AttemptPhase::Ended,
        end: Some(ended_at_zero(cause)),
        unconfirmed_since: None,
        lookup_erred_since: None,
        launch_not_asked: true,
        scope_not_known: true,
        ..attempt
    }
}

// A quiet scope may already have taken this key. Keep the actual blocker beside
// the order, numbered like the attempt, until a lookup resolves the decline.
fn declined(
    call: &Call,
    batch: &mut Batch,
    id: Id,
    n: u16,
    filler: &Name,
    cause: Name,
    attempt: AttemptRow,
    bound: bool,
) -> Result<AttemptRow, Refusal> {
    let status = placement_status(call, id, n, filler, attempt.key, bound);
    match status {
        ScopeState::NotKnown => return Ok(declined_end(attempt, cause)),
        ScopeState::CannotTell => {
            let key = numbered(kinds::ORDER_STATE, id, n);
            let draft = call.draft_beside(&RowKey::by_id(kinds::ORDER, id), key, &cause)?;
            *batch = call.put_as_read(std::mem::take(batch), draft);
        }
        _ => {}
    }
    Ok(launch_result(call, attempt, status))
}

// A positive answer supersedes the decline for good, even if the scope loses
// the key later. Only an absent key may end at zero with the saved cause.
fn lookup_result(
    call: &Call,
    batch: &mut Batch,
    id: Id,
    n: u16,
    attempt: &AttemptRow,
    state: &ScopeState,
) -> AttemptRow {
    let key = numbered(kinds::ORDER_STATE, id, n);
    if attempt.phase == AttemptPhase::Unconfirmed
        && *state != ScopeState::CannotTell
        && let Some(cause) = call.row::<Name>(&key)
    {
        *batch = std::mem::take(batch).delete(key);
        if *state == ScopeState::NotKnown {
            return declined_end(attempt.clone(), cause);
        }
    }
    settled(attempt, state, call.cx.at, call.window_ms())
}

/// The launch of one placed attempt on the machine of `offer`: the attempt's row as the scope's answer leaves it,
/// or the answer that waits on a held act of the scope's filler. Nothing starts on a machine the placement does
/// not name, or whose own Setting does not say `on`: there the attempt ends at zero seconds.
fn clear_suspension(call: &Call, batch: &mut Batch, susp_key: &RowKey) {
    if call.view.get(susp_key).is_some() {
        *batch = call
            .expect_as_read(std::mem::take(batch), susp_key.clone())
            .delete(susp_key.clone());
    }
}

fn record_suspension(
    call: &Call,
    batch: &mut Batch,
    order_key: &RowKey,
    susp_key: &RowKey,
    current: Option<MeterSuspension>,
    want: MeterSuspension,
) -> Result<(), Refusal> {
    if current != Some(want) {
        let draft = call.draft_beside(order_key, susp_key.clone(), &want)?;
        *batch = call.put_as_read(std::mem::take(batch), draft);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn launched(
    call: &Call,
    book: &Book,
    id: Id,
    n: u16,
    placement: &PlacementRow,
    filler: &Name,
    offer: &mut OfferRow,
    cards: &mut Cards,
    report: &mut PassReport,
    batch: &mut Batch,
) -> Result<Result<Option<AttemptRow>, Answer>, Refusal> {
    let missing = || {
        refuse(
            words::NO_SUCH_ATTEMPT,
            "no attempt of this number is placed here",
        )
    };
    let order_key = RowKey::by_id(kinds::ORDER, id);
    let order: OrderRow = call.row(&order_key).ok_or_else(missing)?;
    let pinned: WorkloadRow = call
        .row(&RowKey::by_id(kinds::WORKLOAD, order.workload))
        .ok_or_else(missing)?;
    if offer.facts.machine != placement.machine {
        return Err(refuse(
            words::NOT_THIS_MACHINE,
            "the placement names another machine",
        ));
    }
    let binding = super::orders::order_binding(call, id);
    let is_bound = binding.is_some();
    let susp_key = meter_suspension_key(id, n);
    let current_susp: Option<MeterSuspension> = call.row(&susp_key);
    let terms = Terms::of(call, id);
    let attempt = AttemptRow {
        phase: AttemptPhase::Asked,
        key: placement.key,
        machine: placement.machine,
        try_number: u32::from(n),
        cutoff_at: window::cutoff_at(terms.as_ref(), &order, call.cx.at),
        started_at: call.cx.at,
        end: None,
        unconfirmed_since: None,
        launch_not_asked: false,
        lookup_erred_since: None,
        output_owed_since: None,
        scope_not_known: false,
    };
    // A key already taken by the scope owes status, never another start.
    if already_taken(offer, placement.key) {
        clear_suspension(call, batch, &susp_key);
        let status = placement_status(call, id, n, filler, attempt.key, is_bound);
        return Ok(Ok(Some(launch_result(call, attempt, status))));
    }
    let attempt = if let Some(cause) = start_blocker(
        call,
        book,
        id,
        &order,
        terms.as_ref(),
        &pinned,
        placement,
        offer,
        cards,
        current_susp.is_some(),
    )? {
        clear_suspension(call, batch, &susp_key);
        declined(call, batch, id, n, filler, cause, attempt, is_bound)?
    } else {
        let ask = ScopeLaunch {
            key: placement.key,
            scope_form: pinned.pin.scope_form.clone(),
            spec: pinned.pin.spec.clone(),
            args: pinned.pin.args.clone(),
            request: order.request.clone(),
            devices: placement.devices.clone(),
            cutoff_at: attempt.cutoff_at,
            require: book.launch_bounds(&pinned.pin, placement.key),
            network: pinned.pin.network.clone(),
            outputs: pinned.pin.outputs.clone(),
        };
        let asked = if let Some(bound) = &binding {
            let ticket_key =
                super::orders::ticket_key_at(bound.ticket.target.place, bound.ticket.ticket);
            let port = call.port_beside(ports::SCOPE, ports::SCOPE_LAUNCH, filler, &ticket_key);
            call.ask::<_, ScopeState>(&port, &ask, Some(&ticket_key))
        } else {
            // Preserve the legacy workload-only envelope for unbound orders.
            call.ask_port::<_, ScopeState>(
                ports::SCOPE,
                ports::SCOPE_LAUNCH,
                filler,
                &ask,
                Some(&RowKey::by_id(kinds::WORKLOAD, order.workload)),
            )
        };
        match asked {
            Ok(state) => {
                clear_suspension(call, batch, &susp_key);
                report.launched.push((id, n));
                launch_result(call, attempt, state)
            }
            Err(PortAnswer::Held(held)) => return Ok(Err(Answer::waiting_on(held))),
            // The launch was done before and its answer is not at hand: the loop's look-up settles it.
            Err(PortAnswer::DoneNotAtHand(_)) => {
                clear_suspension(call, batch, &susp_key);
                attempt
            }
            Err(PortAnswer::Refused(refusal)) if refusal.word.as_str() == METER_NO_ROOM => {
                record_suspension(
                    call,
                    batch,
                    &order_key,
                    &susp_key,
                    current_susp,
                    MeterSuspension::NoRoom {
                        machine: placement.machine,
                    },
                )?;
                return Ok(Ok(None));
            }
            Err(PortAnswer::Refused(refusal)) if refusal.word.as_str() == METER_UNAVAILABLE => {
                record_suspension(
                    call,
                    batch,
                    &order_key,
                    &susp_key,
                    current_susp,
                    MeterSuspension::Unavailable {
                        machine: placement.machine,
                    },
                )?;
                return Ok(Ok(None));
            }
            Err(PortAnswer::Refused(refusal)) if refusal.word.as_str() == ENVELOPE_CHANGED => {
                return Err(refusal);
            }
            Err(PortAnswer::Refused(refusal)) if refusal.word.as_str() == ASK_DENIED => {
                clear_suspension(call, batch, &susp_key);
                AttemptRow {
                    phase: AttemptPhase::Ended,
                    end: Some(ended_at_zero(words::STOPPED)),
                    ..attempt
                }
            }
            Err(PortAnswer::Refused(refusal)) => {
                clear_suspension(call, batch, &susp_key);
                AttemptRow {
                    phase: AttemptPhase::Ended,
                    end: Some(ended_at_zero(refused_launch(&blocker::of_scope_refusal(
                        &refusal.word,
                    )))),
                    ..attempt
                }
            }
            Err(other) => return not_answered(other).map(Err),
        }
    };
    // Several placing passes may have seen the same free capacity. Reserve it
    // for starts in this pass too, without rewriting the scope's measurements.
    if attempt.end.is_none() {
        fit::hold(
            offer,
            &book.borne_by_scalar(attempt.key, &order.request),
            &placement.devices,
            attempt.key,
            attempt.cutoff_at,
        );
        let by = Holder {
            until: attempt.cutoff_at,
            ..Holder::placed(id, &order, placement)
        };
        cards.take(placement.machine, &placement.devices, &order.request, &by);
    }
    Ok(Ok(Some(attempt)))
}

/// The stop of one attempt at the scope: the attempt's row as the scope's answer leaves it.
/// The key of the request is read from the attempt's row at `attempt_key`: the call is bound to that row.
/// A graceful stop names no kind, so it has the bytes a scope read before there were two.
fn stopped(
    call: &Call,
    order_key: &RowKey,
    attempt_key: &RowKey,
    attempt: &AttemptRow,
    kind: StopKind,
    filler: &Name,
    bound: bool,
) -> Result<Result<AttemptRow, Answer>, Refusal> {
    let port = scope_port_call(call, ports::SCOPE_STOP, filler, order_key, bound);
    let request = ScopeStop {
        key: attempt.key,
        kind: Some(kind).filter(|kind| *kind != StopKind::Graceful),
    };
    Ok(
        match call.ask::<_, ScopeState>(&port, &request, Some(attempt_key)) {
            // An end the stop answers is not written here: the pass that looks the key up next brings its outputs home
            // and writes the end with them, so the scope is never told to forget a payload that is not home.
            Ok(ScopeState::Ended { .. }) | Err(PortAnswer::DoneNotAtHand(_)) => Ok(AttemptRow {
                phase: AttemptPhase::Stopping,
                ..attempt.clone()
            }),
            Ok(state) => Ok(settled(attempt, &state, call.cx.at, call.window_ms())),
            Err(other) => Err(not_answered(other)?),
        },
    )
}

/// Sends one signal to an attempt's workload, and says whether it is on its way. One held for an ask is: it leaves on
/// the Owner's yes.
fn signalled(call: &Call, port: &PortCall, key: Id, signal: Signal, attempt_key: &RowKey) -> bool {
    let request = encode(&ScopeSignal { key, signal });
    !matches!(
        call.call_of(port, &request, Some(attempt_key)),
        PortAnswer::Refused(_)
    )
}

/// The pin of the workload an order runs, when this act is shown it.
fn pinned(call: &Call, order_key: &RowKey) -> Option<WorkloadPin> {
    let order: OrderRow = call.row(order_key)?;
    let row: WorkloadRow = call.row(&RowKey::by_id(kinds::WORKLOAD, order.workload))?;
    Some(row.pin)
}

/// One step of a stop somebody asked for: what is due of it now. A resumable workload that runs is told here to write
/// its checkpoint, once; `cancel` then holds the moment.
fn stop_step(
    call: &Call,
    cancel: &mut CancelRow,
    attempt: &AttemptRow,
    running: bool,
    signal_port: &PortCall,
    order_key: &RowKey,
    attempt_key: &RowKey,
) -> stop::Due {
    let (now, started) = (call.cx.at, attempt.started_at);
    let pin = pinned(call, order_key);
    let due = stop::due(cancel, pin.as_ref(), now);
    if due != stop::Due::Checkpoint || !running {
        return due;
    }
    let percent = attempt.cutoff_at.map_or(0, |cutoff| {
        step::percent_used(started, cutoff.0.saturating_sub(started.0), now)
    });
    let signal = Signal::Checkpoint(percent);
    if !signalled(call, signal_port, attempt.key, signal, attempt_key) {
        return stop::due_untold(cancel, pin.as_ref(), now);
    }
    cancel.checkpoint_asked_at = Some(now);
    due
}

/// `batch` with the order's cancel row put as `cancel` holds it, when it stands otherwise. When `attempt` has an end the
/// row says which stop ended the job; `told` is the scope's own word on it.
pub(super) fn record_stop(
    call: &Call,
    batch: Batch,
    order: Id,
    cancel: Option<CancelRow>,
    told: Option<&ScopeTold>,
    attempt: &AttemptRow,
) -> Result<Batch, Refusal> {
    let Some(mut cancel) = cancel else {
        return Ok(batch);
    };
    if let Some(end) = &attempt.end {
        cancel.ended_by = stop::ended_by(&cancel, told, &end.cause);
    }
    let key = super::part(kinds::CANCEL, order, &[]);
    if call.row::<CancelRow>(&key).as_ref() == Some(&cancel) {
        return Ok(batch);
    }
    let draft = call.draft_beside(&RowKey::by_id(kinds::ORDER, order), key, &cancel)?;
    Ok(call.put_as_read(batch, draft))
}

/// `batch` with what the attempt `n` ran on beside its order, once its scope told it. The scope read it when it started
/// the unit: what was told first stands.
fn record_ran_on(
    call: &Call,
    batch: Batch,
    order: Id,
    n: u16,
    told: Option<RanOn>,
) -> Result<Batch, Refusal> {
    let key = numbered(kinds::RAN_ON, order, n);
    let Some(told) = told.filter(|_| call.row::<RanOn>(&key).is_none()) else {
        return Ok(batch);
    };
    let draft = call.draft_beside(&RowKey::by_id(kinds::ORDER, order), key, &told)?;
    Ok(call.put_as_read(batch, draft))
}

/// `batch` with what the host of the attempt `n` said beside its order, once its scope told it: why the host failed to
/// make or start the unit, which never ran. What was told first stands.
fn record_said(
    call: &Call,
    batch: Batch,
    order: Id,
    n: u16,
    said: Option<String>,
) -> Result<Batch, Refusal> {
    let key = numbered(kinds::SAID, order, n);
    let Some(said) = said.filter(|_| call.row::<String>(&key).is_none()) else {
        return Ok(batch);
    };
    let draft = call.draft_beside(&RowKey::by_id(kinds::ORDER, order), key, &said)?;
    Ok(call.put_as_read(batch, draft))
}

/// `batch` with what the attempt `n`, which runs on a rented box, has written so far, as its machine states it in this
/// pass. The box may go at any moment, and what is home by then is kept. An output that stands here as it is stated is
/// not fetched again; one that did not answer, or that changed under the fetch, is left to the next pass.
fn brought_so_far(
    call: &Call,
    mut batch: Batch,
    (filler, bound): (&Name, bool),
    (id, n): (Id, u16),
    key: Id,
    so_far: &[ScopeOutput],
) -> Result<Batch, Refusal> {
    let order_key = RowKey::by_id(kinds::ORDER, id);
    let attempt_key = numbered(kinds::ATTEMPT, id, n);
    let declared = pinned(call, &order_key).map(|pin| pin.outputs);
    let declared = declared.unwrap_or_default();
    for output in so_far.iter().filter(|out| declared.contains(&out.name)) {
        let row_key = output_key(id, n, &output.name);
        let as_stated = |kept: OutputStored| {
            !kept.is_so_far() || (kept.hash, kept.bytes) == (output.hash, output.bytes)
        };
        if call.row(&row_key).is_some_and(as_stated) {
            continue;
        }
        let Fetched::Home(parts, _) = brought_home(
            call,
            filler,
            &order_key,
            &attempt_key,
            key,
            output,
            OUTPUT_STRETCH_BYTES,
            bound,
        )?
        else {
            continue;
        };
        batch = without_so_far(call, batch, &row_key);
        for hash in parts.iter().collect::<BTreeSet<_>>() {
            batch = batch.use_blob(row_key.clone(), *hash);
        }
        let row = OutputStored {
            hash: output.hash,
            bytes: output.bytes,
            declared: true,
            refused: Some(words::ATTEMPT_OPEN),
            stretches: if parts.len() > 1 { parts } else { Vec::new() },
        };
        batch = batch.put(call.draft_beside(&order_key, row_key, &row)?);
    }
    Ok(batch)
}

/// `batch` without the row of what an output held so far, and so without its bytes: a row written over another keeps
/// the large bytes of both.
fn without_so_far(call: &Call, batch: Batch, row_key: &RowKey) -> Batch {
    let batch = call.expect_as_read(batch, row_key.clone());
    match call.view.get(row_key) {
        Some(_) => batch.delete(row_key.clone()),
        None => batch,
    }
}

/// `gpu.attempt.write_off`: the Owner closes an attempt whose end cannot be confirmed, or one that ended at its scope
/// and whose output is still owed, after the wait of the Setting. The same write ends the attempt and closes its
/// order, so the order starts nothing more on its own; the key is never sent again. A scope that can still tell what
/// became of an unconfirmed key refuses the write-off.
pub(super) fn write_off(call: &Call) -> Result<Answer, Refusal> {
    let AttemptRef { order: id, n } = call.args()?;
    let key = numbered(kinds::ATTEMPT, id, n);
    let attempt: AttemptRow = call.row(&key).ok_or_else(|| {
        refuse(
            words::NO_SUCH_ATTEMPT,
            "no attempt of this number is placed here",
        )
    })?;
    let wait_ms = call.write_off_wait_ms();
    let owed_since = attempt.output_owed_since.filter(|_| attempt.end.is_none());
    match write_off::may_write_off(
        attempt.phase,
        attempt.unconfirmed_since.unwrap_or(attempt.started_at),
        owed_since,
        wait_ms,
        call.cx.at,
    ) {
        Ok(()) => {}
        Err(Some(from)) => {
            return Err(refuse(
                words::WRITE_OFF_TOO_EARLY,
                format!(
                    "the attempt may be written off from the moment {}: the wait is the Setting {}",
                    from.0,
                    keys::WRITE_OFF_WAIT_MS
                ),
            ));
        }
        Err(None) => {
            return Err(refuse(
                words::ATTEMPT_OPEN,
                "only an attempt whose end cannot be confirmed, or whose output is owed, is written off",
            ));
        }
    }
    let told = call.filler(&keys::SCOPE_FILLED_BY).and_then(|filler| {
        call.ask_port::<_, ScopeState>(
            ports::SCOPE,
            ports::SCOPE_LOOK_UP,
            &filler,
            &ScopeKey { key: attempt.key },
            Some(&key),
        )
        .ok()
    });
    let mut end = ended_at_zero(words::WRITTEN_OFF);
    match told {
        // An output owed past the wait: the scope told the end, and what it measured stays in the attempt's end.
        Some(ScopeState::Ended { end: told, .. }) if owed_since.is_some() => {
            end = End {
                cause: words::WRITTEN_OFF,
                ..told
            }
        }
        _ if owed_since.is_some() => {}
        Some(ScopeState::Running { .. } | ScopeState::Stopping | ScopeState::Ended { .. }) => {
            return Err(refuse(
                words::ATTEMPT_OPEN,
                "the machine's scope can tell what became of the attempt: the serving loop looks it up again at its next pass and takes the state the scope answers",
            ));
        }
        _ => {}
    }
    let state = call
        .state(id)
        .ok_or_else(|| refuse(words::NO_SUCH_ORDER, "no order of this id is placed here"))?;
    let closed = if call
        .row::<CancelRow>(&super::part(kinds::CANCEL, id, &[]))
        .is_some()
    {
        OrderState::Cancelled
    } else {
        OrderState::GivenUp {
            why: words::WRITTEN_OFF,
        }
    };
    let after = AttemptRow {
        phase: AttemptPhase::Ended,
        end: Some(end),
        ..attempt
    };
    let order_key = RowKey::by_id(kinds::ORDER, id);
    // Both rows are expected as this call read them: an end or a close a loop wrote meanwhile is not written over.
    let batch = call.put_as_read(Batch::new(), call.draft_beside(&order_key, key, &after)?);
    let batch = call
        .put_as_read(
            batch,
            call.draft_beside(
                &order_key,
                super::part(kinds::ORDER_STATE, id, &[]),
                &OrderStateRow {
                    state: closed.clone(),
                    ..state
                },
            )?,
        )
        .delete(super::part(kinds::OPEN, id, &[]));
    Ok(Answer {
        batch,
        ..answer(&OrderOutcome {
            order: id,
            state: closed,
        })
    })
}

/// `gpu.loop.serve`: this machine's offer, then every placement that names it: launch what has no attempt, look up
/// what runs, stop what was cancelled, bring home the outputs of what ended. With no scope named it does nothing.
pub(super) fn pass(call: &Call) -> Result<Answer, Refusal> {
    let Some(filler) = call.filler(&keys::SCOPE_FILLED_BY) else {
        return Ok(answer(&PassReport::default()));
    };
    let facts: ScopeFacts =
        match call.ask_port(ports::SCOPE, ports::SCOPE_DESCRIBE, &filler, &(), None) {
            Ok(facts) => facts,
            Err(other) => return not_answered(other),
        };
    let machine = facts.machine;
    // The moment of this machine's pass before this one: what became due since is signalled now.
    let last_pass = call.offer(machine).map(|offer| offer.seen_at);
    let offer = offer_now(call, facts);
    let mut report = PassReport::default();
    // A scheduled pass must not move a place's offer to the vault level. A later
    // pass at that place would no longer be able to refresh it or its acknowledgement.
    let key = RowKey::by_id(kinds::OFFER, machine);
    let offer_draft = call.draft_beside(&key, key.clone(), &offer)?;
    let policy_draft = crate::fleet::policy_draft(call, &key, machine, &offer, &offer_draft.body)?;
    let batch = Batch::new().put(offer_draft).put(policy_draft);
    let mut batch = place_exit::acknowledge(call, machine, &filler, batch)?;
    let mut available = offer.clone();
    // Who has this machine's cards, read when the first launch of the pass is due.
    let mut cards: Option<Cards> = None;
    let book = Book::read(call);
    // The keys of the attempts that have an end, each with the key of the attempt's row it was read from: a stop or
    // a forget of such a key is bound to that row.
    let (mut known, mut settled_keys) = (BTreeSet::new(), BTreeMap::new());
    // The open orders only, by their index `gpu.open`, and of each its last placement: an order that closed owes
    // this machine nothing more, and attempt n + 1 is placed only after attempt n ended.
    for (key, _) in call.rows::<OpenRow>(&kinds::OPEN, &[]) {
        let Some((id, _)) = parted(&key) else {
            continue;
        };
        let Some((n, placement)) = call.placements(id).pop() else {
            continue;
        };
        if placement.machine != machine {
            continue;
        }
        known.insert(placement.key);
        let attempt_key = numbered(kinds::ATTEMPT, id, n);
        let order_key = RowKey::by_id(kinds::ORDER, id);
        let Some(attempt) = call.row::<AttemptRow>(&attempt_key) else {
            // A placement with no attempt: launch it. A refusal (its order or its workload is not shown to this act)
            // starts nothing and writes nothing.
            let cards = cards.get_or_insert_with(|| Cards::of_machine(call, &offer));
            match crate::fleet::with_serving_machine(machine, || {
                launched(
                    call,
                    &book,
                    id,
                    n,
                    &placement,
                    &filler,
                    &mut available,
                    cards,
                    &mut report,
                    &mut batch,
                )
            }) {
                Ok(Ok(Some(attempt))) => {
                    let cancel = call.row(&super::part(kinds::CANCEL, id, &[]));
                    batch = record_stop(call, batch, id, cancel, None, &attempt)?;
                    batch = batch
                        .expect(attempt_key.clone(), Expected::Absent)
                        .put(call.draft_beside(&order_key, attempt_key, &attempt)?);
                }
                Ok(Ok(None)) => {}
                Ok(Err(waits)) => return Ok(waits),
                Err(_) => {}
            }
            continue;
        };
        if attempt.end.is_some() {
            settled_keys.insert(attempt.key, attempt_key);
            continue;
        }
        // Every attempt with no end is looked up at every pass, an unconfirmed one too: the scope may tell again.
        // A look-up that errs says nothing of the workload, and is asked again next pass. Once it has erred for
        // longer than the window the attempt is unconfirmed, so that the Owner can write it off.
        let is_bound = super::orders::order_binding(call, id).is_some();
        let look_up_port = scope_port_call(call, ports::SCOPE_LOOK_UP, &filler, &order_key, is_bound);
        let ScopeLookedUp {
            state,
            told,
            ran_on,
            so_far,
            said,
        } = match call.ask(
            &look_up_port,
            &ScopeKey { key: attempt.key },
            Some(&attempt_key),
        ) {
            Ok(seen) => seen,
            Err(PortAnswer::Held(held)) => return Ok(Answer::waiting_on(held)),
            Err(_) => {
                let since = attempt.lookup_erred_since.unwrap_or(call.cx.at);
                let mut after = AttemptRow {
                    lookup_erred_since: Some(since),
                    ..attempt.clone()
                };
                if attempt.phase != AttemptPhase::Unconfirmed
                    && fit::window_passed(since, call.cx.at, call.window_ms())
                {
                    after = AttemptRow {
                        phase: AttemptPhase::Unconfirmed,
                        unconfirmed_since: Some(call.cx.at),
                        ..after
                    };
                }
                if after != attempt {
                    batch = call
                        .put_as_read(batch, call.draft_beside(&order_key, attempt_key, &after)?);
                }
                continue;
            }
        };
        let running = matches!(state, ScopeState::Running { .. });
        let signal_port = scope_port_call(call, ports::SCOPE_SIGNAL, &filler, &order_key, is_bound);
        let mut cancel = call
            .row::<CancelRow>(&super::part(kinds::CANCEL, id, &[]))
            .map(|row| stop::heard(row, told.as_ref()));
        let cancelled = cancel.is_some();
        let due = cancel.as_mut().map(|row| {
            stop_step(
                call,
                row,
                &attempt,
                running,
                &signal_port,
                &order_key,
                &attempt_key,
            )
        });
        // A running attempt with a cutoff: the checkpoint signals and the warning that became due since the last
        // pass, each once in order; at its maximum it is stopped. A signal is safe to repeat.
        let mut at_its_maximum = false;
        if let (ScopeState::Running { .. }, Some(cutoff)) = (&state, attempt.cutoff_at) {
            for at_step in step::due(
                attempt.started_at,
                cutoff.0.saturating_sub(attempt.started_at.0),
                last_pass.unwrap_or(attempt.started_at),
                call.cx.at,
            ) {
                let signal = match at_step {
                    step::Due::Checkpoint(percent) => Signal::Checkpoint(percent),
                    step::Due::Warning => Signal::Warning,
                    step::Due::Stop => {
                        at_its_maximum = true;
                        continue;
                    }
                };
                // A stop that is due is put to the unit with no signal before it, and a stop that had the workload told
                // to write a checkpoint in this pass does not have it told twice.
                let instead = match due {
                    Some(stop::Due::Stop(_)) => true,
                    Some(stop::Due::Checkpoint) => matches!(signal, Signal::Checkpoint(_)),
                    _ => false,
                };
                if !instead {
                    signalled(call, &signal_port, attempt.key, signal, &attempt_key);
                }
            }
        }
        let mut after = lookup_result(call, &mut batch, id, n, &attempt, &state);
        let gone = matches!(state, ScopeState::Ended { .. } | ScopeState::NotKnown);
        // A stop is safe to repeat, and is counted once. A graceful one is asked at every pass while the scope says
        // running; a force at every pass until the scope says ended, also over a graceful stop under way.
        let ask = match due {
            Some(stop::Due::Stop(StopKind::Force)) if !gone => Some(StopKind::Force),
            Some(stop::Due::Stop(kind)) if running => Some(kind),
            _ if running && at_its_maximum => Some(StopKind::Graceful),
            _ => None,
        };
        if let Some(kind) = ask {
            match stopped(
                call,
                &order_key,
                &attempt_key,
                &after,
                kind,
                &filler,
                is_bound,
            ) {
                Ok(Ok(taken)) => {
                    let first = cancel.as_ref().is_none_or(|row| row.sent.is_none());
                    if first && attempt.phase != AttemptPhase::Stopping {
                        report.stopped.push((id, n));
                    }
                    if let Some(row) = &mut cancel {
                        row.sent = row.sent.max(Some(kind));
                    }
                    // A force is asked again of a unit this pass saw stopping: what it saw stands over an answer that
                    // cannot tell.
                    if running || taken.phase == AttemptPhase::Stopping {
                        after = taken;
                    }
                }
                Ok(Err(waits)) => return Ok(waits),
                // A stop the scope refuses leaves this attempt as it is; the pass goes on to the next placement.
                Err(_) if running => after = attempt.clone(),
                Err(_) => {}
            }
        }
        batch = record_stop(call, batch, id, cancel, told.as_ref(), &after)?;
        batch = record_ran_on(call, batch, id, n, ran_on)?;
        batch = record_said(call, batch, id, n, said)?;
        if let Some(so_far) = so_far.filter(|_| placement.box_id.is_some() && after.end.is_none()) {
            let from = (&filler, is_bound);
            batch = brought_so_far(call, batch, from, (id, n), attempt.key, &so_far)?;
        }
        if after == attempt {
            continue;
        }
        if let ScopeState::Ended { outputs, .. } = &state {
            let bound_ticket = super::orders::order_binding(call, id).map(|b| b.ticket);
            let check_detached = bound_ticket
                .as_ref()
                .is_some_and(|t| super::detached::is_plan_v1(&t.rule))
                && !cancelled
                && after
                    .end
                    .as_ref()
                    .is_some_and(|e| e.cause == words::EXITED && e.exit == Some(0));
            let batch_before_outputs = batch.clone();
            let mut fetched_bytes: BTreeMap<String, Vec<u8>> = BTreeMap::new();
            let mut any_output_refused = false;
            let declared = pinned(call, &order_key)
                .map(|pin| pin.outputs)
                .unwrap_or_default();
            let mut owed = false;
            for output in outputs
                .iter()
                .filter(|output| declared.contains(&output.name))
            {
                let row_key = output_key(id, n, &output.name);
                // An output an earlier pass wrote is settled: it is home, or its bytes were proved wrong. What it held
                // while the attempt ran is not.
                let existing: Option<OutputStored> = call.row(&row_key);
                let has_so_far = existing.as_ref().is_some_and(OutputStored::is_so_far);
                if let Some(existing) = existing.filter(|_| !has_so_far) {
                    if existing.refused.is_some() {
                        any_output_refused = true;
                    } else if check_detached
                        && existing.bytes <= super::detached::PRODUCT_MAX_BYTES as u64
                    {
                        let existing_bytes = if existing.stretches.is_empty() {
                            call.core.read_blob(
                                call.view,
                                &row_key,
                                &existing.hash,
                                core_pack_api::rows::store::ByteRange {
                                    from: 0,
                                    len: existing.bytes,
                                },
                            )
                        } else {
                            super::orders::read_across(
                                call,
                                &row_key,
                                &existing.stretches,
                                0,
                                existing.bytes,
                            )
                        };
                        if let Ok(bytes) = existing_bytes {
                            fetched_bytes.insert(output.name.clone(), bytes);
                        } else {
                            any_output_refused = true;
                        }
                    }
                    continue;
                }
                // Only bytes of another length or hash than the scope stated are refused for good. A fetch that did
                // not answer writes nothing: the output is owed, and the next pass asks again.
                let mut stretches = Vec::new();
                let refused = match brought_home(
                    call,
                    &filler,
                    &order_key,
                    &attempt_key,
                    attempt.key,
                    output,
                    OUTPUT_STRETCH_BYTES,
                    is_bound,
                )? {
                    Fetched::Home(parts, small_bytes) => {
                        // The row uses every part once (two parts of the same bytes are one staged file).
                        for hash in parts.iter().collect::<BTreeSet<_>>() {
                            batch = batch.use_blob(row_key.clone(), *hash);
                        }
                        if let Some(bytes) = small_bytes {
                            fetched_bytes.insert(output.name.clone(), bytes);
                        }
                        stretches = if parts.len() > 1 { parts } else { Vec::new() };
                        None
                    }
                    Fetched::Mismatch => {
                        any_output_refused = true;
                        Some(words::OUTPUT_MISMATCH)
                    }
                    Fetched::Gone => {
                        any_output_refused = true;
                        Some(words::OUTPUT_GONE)
                    }
                    Fetched::Owed => {
                        owed = true;
                        continue;
                    }
                };
                // What was read home while it ran is kept where the end's bytes never come.
                if has_so_far && refused.is_some() {
                    continue;
                }
                batch = without_so_far(call, batch, &row_key);
                batch = batch.put(call.draft_beside(
                    &order_key,
                    row_key,
                    &OutputStored {
                        hash: output.hash,
                        bytes: output.bytes,
                        declared: true,
                        refused,
                        stretches,
                    },
                )?);
            }
            // While an output is owed the attempt has no end: its key stays out of the settled ones, so the scope is
            // not told to forget the payload, and the order does not close on bytes that are not home. The row keeps
            // the moment since which it is owed: past the wait the Owner may write the attempt off. A recorded
            // cancel does not wait for bytes nobody wants any more: the end is written though an output is owed.
            // Old: the order closed on the node's signed receipt; what landed was a record apart from the job
            // (`gpu_execution_node/issuer/returns.rs`), so an output never held an order open.
            if owed && !cancelled {
                if attempt.output_owed_since.is_none() {
                    batch = call.put_as_read(
                        batch,
                        call.draft_beside(
                            &order_key,
                            attempt_key,
                            &AttemptRow {
                                launch_not_asked: false,
                                output_owed_since: Some(call.cx.at),
                                ..attempt.clone()
                            },
                        )?,
                    );
                }
                continue;
            }
            if check_detached
                && let Some(ticket) = &bound_ticket
            {
                let verified = !any_output_refused
                    && fetched_bytes
                        .get(&ticket.deliverable)
                        .zip(fetched_bytes.get(super::detached::VERDICT_FILE))
                        .zip(fetched_bytes.get(super::detached::COMPLETE_FILE))
                        .is_some_and(|((prod, verd), comp)| {
                            super::detached::verify_worker_output_bytes(ticket, prod, verd, comp)
                                .is_some()
                        });
                if !verified {
                    batch = batch_before_outputs;
                    if let Some(end) = after.end.as_mut() {
                        end.cause = words::OUTPUT_MISMATCH;
                    }
                }
            }
            report.ended.push((id, n));
        }
        // Every write of an attempt's row in this pass expects the row as the pass read it: the placing loop and the
        // Owner's write-off write the same row, and a pass that read an old one is refused whole.
        batch = call.put_as_read(batch, call.draft_beside(&order_key, attempt_key, &after)?);
    }
    // A key this machine runs that no placement knows is stopped. Only the pack's own act reads every placement: a
    // call of this verb by hand is shown the placements of its place alone, and stops and cleans nothing it does
    // not know.
    let known_or_by_hand = |key: &Id| known.contains(key) || !call.own;
    // So is a key that still runs though its attempt has an end in the vault (a placement the placing side took
    // back while this machine was away): nothing runs under an attempt that ended.
    // A key no placement knows is the scope's own word (its answer to `describe` in this pass): no row's content goes
    // into that request, and it is bound to none.
    for running in offer.facts.running.iter().filter(|running| {
        !known_or_by_hand(&running.key) || settled_keys.contains_key(&running.key)
    }) {
        let bound_row = settled_keys.get(&running.key);
        let port = match bound_row {
            Some(row_key) => call.port_beside(ports::SCOPE, ports::SCOPE_STOP, &filler, row_key),
            None => PortCall::new(ports::SCOPE, ports::SCOPE_STOP).filled_by(filler.clone()),
        };
        let _ = call.call_of(&port, &encode(&ScopeKey { key: running.key }), bound_row);
    }
    // An ended key whose end and outputs an earlier pass committed owes nothing more: the scope may clean its
    // payload. So may it for an ended key that no placement knows.
    for key in offer
        .facts
        .ended
        .iter()
        .filter(|key| settled_keys.contains_key(key) || !known_or_by_hand(key))
    {
        let bound_row = settled_keys.get(key);
        let port = match bound_row {
            Some(row_key) => call.port_beside(ports::SCOPE, ports::SCOPE_FORGET, &filler, row_key),
            None => PortCall::new(ports::SCOPE, ports::SCOPE_FORGET).filled_by(filler.clone()),
        };
        let _ = call.call_of(&port, &encode(&ScopeKey { key: *key }), bound_row);
    }
    // What this machine's sampler measured goes beside its attempts, apart from their rows: no end is read for it.
    let batch = crate::fleet::measured::join_sampled(call, batch, machine)?;
    Ok(Answer {
        batch,
        ..answer(&report)
    })
}

/// What one fetch of an output gave.
enum Fetched {
    /// The bytes are staged, in one part or more: their length and their hash are what the scope stated.
    /// Carries the raw bytes inline when the output fits within the detached product bound.
    Home(Vec<BlobHash>, Option<Vec<u8>>),
    /// The scope answered bytes of another length or hash: proved wrong, and final.
    Mismatch,
    /// The scope refused the fetch with `gpu.output_gone`: its payload is gone for good, and final.
    Gone,
    /// The fetch did not answer (held, refused, done with no answer at hand, failed in passing): nothing is proved,
    /// and nothing is written.
    Owed,
}

/// One output's bytes, staged in stretches of at most `stretch_bytes`, when their length and the hash of the whole
/// are what the scope stated. A staging the core refuses (a full disk: `store.staging_not_written`) is handed on as
/// it is: the pass ends refused, what earlier passes brought home stands, and nothing of this output is kept.
/// Each fetch names the attempt's key, read from the attempt's row at `attempt_key`: it is bound to that row.
#[allow(clippy::too_many_arguments)]
fn brought_home(
    call: &Call,
    filler: &Name,
    order_key: &RowKey,
    attempt_key: &RowKey,
    key: Id,
    output: &ScopeOutput,
    stretch_bytes: u64,
    bound: bool,
) -> Result<Fetched, Refusal> {
    let port = scope_port_call(call, ports::SCOPE_OUTPUT, filler, order_key, bound);
    let (mut whole, mut parts, mut from) = (
        core_pack_api::base::fingerprint::FileHasher::new(),
        Vec::new(),
        0u64,
    );
    let mut small_bytes = (output.bytes <= super::detached::PRODUCT_MAX_BYTES as u64)
        .then(|| Vec::with_capacity(output.bytes as usize));
    // An output of no bytes is one stretch of none.
    loop {
        let len = (output.bytes - from).min(stretch_bytes);
        let bytes = match call.call_of(
            &port,
            &encode(&ScopeOutputAsk {
                key,
                name: output.name.clone(),
                from,
                len,
            }),
            Some(attempt_key),
        ) {
            PortAnswer::Answered(bytes) => bytes,
            PortAnswer::Refused(refusal) if refusal.word == words::OUTPUT_GONE => {
                return Ok(Fetched::Gone);
            }
            _ => return Ok(Fetched::Owed),
        };
        if bytes.len() as u64 != len {
            return Ok(Fetched::Mismatch);
        }
        whole.update(&bytes);
        if let Some(buf) = small_bytes.as_mut() {
            buf.extend_from_slice(&bytes);
        }
        parts.push(call.core.stage_blob(&bytes)?);
        from += len;
        if from >= output.bytes {
            break;
        }
    }
    Ok(if BlobHash(whole.finish()) == output.hash {
        Fetched::Home(parts, small_bytes)
    } else {
        Fetched::Mismatch
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;

    fn asked_at(started_at: u64) -> AttemptRow {
        let id = Id::of(Purpose::new("gpu.test_attempt"), &[b"one"]);
        AttemptRow {
            phase: AttemptPhase::Asked,
            key: id,
            machine: id,
            try_number: 1,
            cutoff_at: None,
            started_at: Moment(started_at),
            end: None,
            unconfirmed_since: None,
            launch_not_asked: false,
            lookup_erred_since: None,
            output_owed_since: None,
            scope_not_known: false,
        }
    }

    /// "Never started" is the serving machine's own word, and only on a key whose launch it never asked: the old
    /// close `StartWindowPassed` after the node's status "absent" on a dispatch its journal never took. A key the
    /// scope holds after all was launched: the attempt runs, and is no longer one whose launch was not asked.
    #[test]
    fn an_attempt_whose_launch_was_never_asked_ends_never_started_only_on_the_scopes_word_that_it_does_not_hold_the_key()
     {
        let row = AttemptRow {
            phase: AttemptPhase::Unconfirmed,
            unconfirmed_since: Some(Moment(70_000)),
            launch_not_asked: true,
            ..asked_at(70_000)
        };
        let absent = settled(&row, &ScopeState::NotKnown, Moment(100_000), 60_000);
        assert_eq!(
            (
                absent.phase,
                absent.end.map(|end| (end.cause, end.occupied_ms))
            ),
            (AttemptPhase::Ended, Some((words::START_WINDOW_PASSED, 0)))
        );
        assert_eq!(
            settled(&row, &ScopeState::CannotTell, Moment(100_000), 60_000),
            row,
            "a scope that cannot tell proves nothing"
        );
        let held = settled(
            &row,
            &ScopeState::Running { cutoff_at: None },
            Moment(100_000),
            60_000,
        );
        assert_eq!(
            (held.phase, held.launch_not_asked, held.unconfirmed_since),
            (AttemptPhase::Running, false, None),
            "the scope holds the key: it was launched"
        );
        let asked = AttemptRow {
            phase: AttemptPhase::Unconfirmed,
            unconfirmed_since: Some(Moment(70_000)),
            ..asked_at(1_000)
        };
        assert_eq!(
            settled(&asked, &ScopeState::NotKnown, Moment(100_000), 60_000).phase,
            AttemptPhase::Unconfirmed,
            "a launch that was asked is never read as never started"
        );
    }
}
