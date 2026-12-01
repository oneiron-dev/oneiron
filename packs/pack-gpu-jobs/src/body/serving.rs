//! The serving side: the loop that writes this machine's offer, takes the placements that name it, watches,
//! collects and ends; and the launch and the stop of one attempt through the scope the machine's Setting names.
//! The serving machine's own answer is the one that counts: a launch whose order no longer fits ends at zero
//! seconds, and nothing starts.

use super::orders::output_key;
use super::{Call, answer, encode, not_answered, numbered, parted, refuse};
use crate::forms::{AttemptOutcome, AttemptPhase, AttemptRef, AttemptRow, CancelRow, End, KeepFree, OfferRow, OrderRow, OutputRow, PassReport, PlacementRow, ScopeFacts, ScopeKey, ScopeLaunch, ScopeOutput, ScopeOutputAsk, ScopeState, WorkloadRow};
use crate::{blocker, fit, keys, kinds, ports, scope_bounds, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, BlobHash, RowKey};
use core_pack_api::{ActInput, Answer, InnerCall, PortAnswer, PortCall};

/// The most bytes of one output brought home in one act. It keeps the process alive; it is no policy.
const OUTPUT_BYTES_CEILING: u64 = 256 * 1024 * 1024;

fn no_scope() -> Refusal {
    refuse(words::NO_SCOPE, format!("no pack fills the scope of this machine: the Setting {} names it", keys::SCOPE_FILLED_BY))
}

/// This machine's offer as it stands now: what its scope measures, with its own Settings as read here.
fn offer_now(call: &Call, facts: ScopeFacts) -> OfferRow {
    let names = |key: &Name| call.setting(key).and_then(Value::as_list).unwrap_or_default().iter().filter_map(|value| value.as_name().cloned()).collect();
    let texts = |key: &Name| call.setting(key).and_then(Value::as_list).unwrap_or_default().iter().filter_map(|value| value.as_text().map(str::to_string)).collect();
    let name = |key: &Name, default: &'static str| call.setting(key).and_then(Value::as_name).cloned().unwrap_or(Name::new(default));
    let free = |part: &str| call.setting(&keys::MACHINE_KEEP_FREE).and_then(Value::as_map).and_then(|map| map.get(part)).and_then(Value::as_int).unwrap_or(0).max(0) as u64;
    let before: Option<OfferRow> = call.row(&RowKey::by_id(kinds::OFFER, facts.machine));
    OfferRow {
        execution: name(&keys::MACHINE_EXECUTION, "off"),
        network: names(&keys::MACHINE_NETWORK),
        roles: texts(&keys::MACHINE_WORK_ROLES),
        accepts: name(&keys::MACHINE_ACCEPTS, "any"),
        keep_free: KeepFree { threads: free("threads") as u32, memory_mib: free("memory_mib") },
        drain_cleared_at: before.as_ref().and_then(|offer| offer.drain_cleared_at),
        rented: before.and_then(|offer| offer.rented),
        seen_at: call.cx.at,
        facts,
    }
}

/// The attempt row of a state the scope answered, or `None` when the state leaves the row as it is.
fn settled(attempt: &AttemptRow, state: &ScopeState) -> AttemptRow {
    let (phase, end, cutoff_at) = match state {
        ScopeState::Running { cutoff_at } => (AttemptPhase::Running, None, *cutoff_at),
        ScopeState::Stopping => (AttemptPhase::Stopping, None, attempt.cutoff_at),
        ScopeState::Ended { end, .. } => (AttemptPhase::Ended, Some(end.clone()), attempt.cutoff_at),
        // A launch that was asked and that the scope never saw did not start. A running attempt the scope does not
        // know, or cannot tell of, is unconfirmed: it is not launched again.
        ScopeState::NotKnown if attempt.phase == AttemptPhase::Asked => (AttemptPhase::Ended, Some(ended_at_zero(words::NEVER_STARTED)), attempt.cutoff_at),
        ScopeState::NotKnown | ScopeState::CannotTell => (AttemptPhase::Unconfirmed, None, attempt.cutoff_at),
    };
    AttemptRow { phase, end, cutoff_at, ..attempt.clone() }
}

fn ended_at_zero(cause: Name) -> End {
    End { cause, occupied_ms: 0, exit: None, checkpoint: None }
}

/// `gpu.attempt.launch`: one attempt, through the scope of the machine its placement names. One key starts at
/// most once: an attempt that has a row is answered as it stands.
pub(super) fn launch(call: &Call) -> Result<Answer, Refusal> {
    let AttemptRef { order: id, n } = call.args()?;
    let missing = || refuse(words::NO_SUCH_ATTEMPT, "no attempt of this number is placed here");
    let placement: PlacementRow = call.row(&numbered(kinds::PLACEMENT, id, n)).ok_or_else(missing)?;
    let key = numbered(kinds::ATTEMPT, id, n);
    if let Some(attempt) = call.row::<AttemptRow>(&key) {
        return Ok(answer(&AttemptOutcome { phase: attempt.phase }));
    }
    let order_key = RowKey::by_id(kinds::ORDER, id);
    let order: OrderRow = call.row(&order_key).ok_or_else(missing)?;
    let pinned: WorkloadRow = call.row(&RowKey::by_id(kinds::WORKLOAD, order.workload)).ok_or_else(missing)?;
    let filler = call.filler(&keys::SCOPE_FILLED_BY).ok_or_else(no_scope)?;
    let facts: ScopeFacts = match call.ask_port(ports::SCOPE, ports::SCOPE_DESCRIBE, &filler, &()) {
        Ok(facts) => facts,
        Err(other) => return not_answered(other),
    };
    if facts.machine != placement.machine {
        return Err(refuse(words::NOT_THIS_MACHINE, "the placement names another machine"));
    }
    let offer = offer_now(call, facts);
    if offer.execution != Name::new("on") {
        return Err(refuse(words::EXECUTION_OFF, format!("this machine runs no work: its Setting {} is `{}`, not `on`", keys::MACHINE_EXECUTION, offer.execution)));
    }
    let attempt = AttemptRow { phase: AttemptPhase::Asked, key: placement.key, machine: placement.machine, try_number: u32::from(n), cutoff_at: order.cutoff_ms.map(|ms| Moment(call.cx.at.0.saturating_add(ms))), started_at: call.cx.at, end: None };
    let cancelled = call.row::<CancelRow>(&super::part(kinds::CANCEL, id, &[])).is_some();
    let blocked = fit::fit(&order, &pinned.pin, placement.machine, &offer, call.cx.at);
    let attempt = if cancelled {
        AttemptRow { phase: AttemptPhase::Ended, end: Some(ended_at_zero(words::STOPPED)), ..attempt }
    } else if let Some(reason) = blocked.first() {
        // The order no longer fits here: an attempt of zero seconds, never a wrong start.
        AttemptRow { phase: AttemptPhase::Ended, end: Some(ended_at_zero(reason.word.clone())), ..attempt }
    } else {
        let ask = ScopeLaunch {
            key: placement.key,
            scope_form: pinned.pin.scope_form.clone(),
            spec: pinned.pin.spec.clone(),
            args: pinned.pin.args.clone(),
            request: order.request.clone(),
            devices: placement.devices.clone(),
            cutoff_at: attempt.cutoff_at,
            require: scope_bounds::required_of(&pinned.pin),
            network: pinned.pin.network.clone(),
            outputs: pinned.pin.outputs.clone(),
        };
        match call.ask_port::<_, ScopeState>(ports::SCOPE, ports::SCOPE_LAUNCH, &filler, &ask) {
            Ok(state) => settled(&attempt, &state),
            Err(PortAnswer::Held(held)) => return Ok(Answer::waiting_on(held)),
            // The launch was done before and its answer is not at hand: the loop's look-up settles it.
            Err(PortAnswer::DoneNotAtHand(_)) => attempt,
            Err(PortAnswer::Refused(refusal)) => AttemptRow { phase: AttemptPhase::Ended, end: Some(ended_at_zero(blocker::of_scope_refusal(&refusal.word))), ..attempt },
            Err(other) => return not_answered(other),
        }
    };
    let batch = Batch::new().put(call.draft_beside(&order_key, key, &attempt)?);
    Ok(Answer { batch, ..answer(&AttemptOutcome { phase: attempt.phase }) })
}

/// `gpu.attempt.stop`: the scope is asked to stop the attempt's key; the attempt's row takes the scope's answer.
pub(super) fn stop(call: &Call) -> Result<Answer, Refusal> {
    let AttemptRef { order: id, n } = call.args()?;
    let key = numbered(kinds::ATTEMPT, id, n);
    let attempt: AttemptRow = call.row(&key).ok_or_else(|| refuse(words::NO_SUCH_ATTEMPT, "no attempt of this number runs here"))?;
    if attempt.end.is_some() {
        return Ok(answer(&AttemptOutcome { phase: attempt.phase }));
    }
    let filler = call.filler(&keys::SCOPE_FILLED_BY).ok_or_else(no_scope)?;
    let after = match call.ask_port::<_, ScopeState>(ports::SCOPE, ports::SCOPE_STOP, &filler, &ScopeKey { key: attempt.key }) {
        Ok(state) => settled(&attempt, &state),
        Err(PortAnswer::DoneNotAtHand(_)) => AttemptRow { phase: AttemptPhase::Stopping, ..attempt },
        Err(other) => return not_answered(other),
    };
    let batch = Batch::new().put(call.draft_beside(&RowKey::by_id(kinds::ORDER, id), key, &after)?);
    Ok(Answer { batch, ..answer(&AttemptOutcome { phase: after.phase }) })
}

/// `gpu.loop.serve`: this machine's offer, then every placement that names it: launch what has no attempt, look up
/// what runs, stop what was cancelled, bring home the outputs of what ended. With no scope named it does nothing.
pub(super) fn pass(call: &Call) -> Result<Answer, Refusal> {
    let Some(filler) = call.filler(&keys::SCOPE_FILLED_BY) else { return Ok(answer(&PassReport::default())) };
    let facts: ScopeFacts = match call.ask_port(ports::SCOPE, ports::SCOPE_DESCRIBE, &filler, &()) {
        Ok(facts) => facts,
        Err(other) => return not_answered(other),
    };
    let machine = facts.machine;
    let offer = offer_now(call, facts);
    let mut report = PassReport::default();
    let mut batch = Batch::new().put(call.draft(RowKey::by_id(kinds::OFFER, machine), &offer)?);
    let mut known = Vec::new();
    for (key, placement) in call.rows::<PlacementRow>(&kinds::PLACEMENT, &[]) {
        let Some((id, n)) = parted(&key).and_then(|(id, n)| Some((id, u16::from_be_bytes(n.try_into().ok()?)))) else { continue };
        if placement.machine != machine {
            continue;
        }
        known.push(placement.key);
        let attempt_key = numbered(kinds::ATTEMPT, id, n);
        let input = ActInput { args: encode(&AttemptRef { order: id, n }), ..ActInput::default() }.encode();
        let Some(attempt) = call.row::<AttemptRow>(&attempt_key) else {
            match call.core.call_verb(&verbs::ATTEMPT_LAUNCH, &input) {
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                InnerCall::Refused(_) => {}
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => report.launched.push((id, n)),
            }
            continue;
        };
        if attempt.end.is_some() || attempt.phase == AttemptPhase::Unconfirmed {
            continue;
        }
        let state: ScopeState = match call.ask_port(ports::SCOPE, ports::SCOPE_LOOK_UP, &filler, &ScopeKey { key: attempt.key }) {
            Ok(state) => state,
            Err(PortAnswer::Held(held)) => return Ok(Answer::waiting_on(held)),
            Err(_) => ScopeState::CannotTell,
        };
        let cancelled = call.row::<CancelRow>(&super::part(kinds::CANCEL, id, &[])).is_some();
        if cancelled && matches!(state, ScopeState::Running { .. }) && attempt.phase != AttemptPhase::Stopping {
            match call.core.call_verb(&verbs::ATTEMPT_STOP, &input) {
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                InnerCall::Refused(_) => {}
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => report.stopped.push((id, n)),
            }
            continue;
        }
        let after = settled(&attempt, &state);
        if after == attempt {
            continue;
        }
        let order_key = RowKey::by_id(kinds::ORDER, id);
        if let ScopeState::Ended { outputs, .. } = &state {
            let declared = call.row::<OrderRow>(&order_key).and_then(|order| call.row::<WorkloadRow>(&RowKey::by_id(kinds::WORKLOAD, order.workload))).map(|row| row.pin.outputs).unwrap_or_default();
            for output in outputs.iter().filter(|output| declared.contains(&output.name)) {
                if let Some(hash) = brought_home(call, &filler, attempt.key, output)? {
                    let row_key = output_key(id, n, &output.name);
                    batch = batch.put(call.draft_beside(&order_key, row_key.clone(), &OutputRow { hash, bytes: output.bytes, declared: true })?).use_blob(row_key, hash);
                }
            }
            report.ended.push((id, n));
        }
        batch = batch.put(call.draft_beside(&order_key, attempt_key, &after)?);
    }
    // A key this machine runs that no placement knows is stopped.
    for running in offer.facts.running.iter().filter(|running| !known.contains(&running.key)) {
        let _ = call.core.call_port(&PortCall::new(ports::SCOPE, ports::SCOPE_STOP).filled_by(filler.clone()), &encode(&ScopeKey { key: running.key }), None);
    }
    Ok(Answer { batch, ..answer(&report) })
}

/// One output's bytes, staged, when their length and their hash are what the scope stated; `None` otherwise: an
/// output that does not match is not written.
fn brought_home(call: &Call, filler: &Name, key: Id, output: &ScopeOutput) -> Result<Option<BlobHash>, Refusal> {
    if output.bytes > OUTPUT_BYTES_CEILING {
        return Ok(None);
    }
    let ask = ScopeOutputAsk { key, name: output.name.clone(), from: 0, len: output.bytes };
    let Ok(bytes) = call.core.call_port(&PortCall::new(ports::SCOPE, ports::SCOPE_OUTPUT).filled_by(filler.clone()), &encode(&ask), None).answered() else { return Ok(None) };
    if bytes.len() as u64 != output.bytes || BlobHash::of(&bytes) != output.hash {
        return Ok(None);
    }
    call.core.stage_blob(&bytes).map(Some)
}
