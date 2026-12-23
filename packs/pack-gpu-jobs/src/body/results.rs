//! Terminal result observation, publication, scoped lead read, carrier delivery,
//! and durable home reconciliation for bound GPU job orders.

use super::orders::{self, Binding};
use super::{Call, answer, encode, numbered, part, refuse};
use crate::forms::{
    AttemptPhase, AttemptRow, CancelRow, ChargeRef, Cost, Delivery, End, EndEvidence, Finish,
    OrderRef, OrderRow, OrderState, OutputStored, PlacementRow, Report, ResultRecord, ResultSeen,
    ReturnPath, ScopeOutput, WorkloadRow,
};
use crate::{kinds, purposes, verbs, words};
use core_pack_api::base::fingerprint::{FileHasher, Id, Purpose, file_hash};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::conversation::{ConversationId, TABLE_TURN, TurnBody, TurnId, turn_key};
use core_pack_api::rows::form;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, BlobHash, ByteRange, Expected, RowKey};
use core_pack_api::{ActInput, Answer, InnerCall};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const HOME_IDENTITY: Name = Name::new("gate.internal.home_identity");
pub(crate) const METER_SETTLEMENT: Name = Name::new("gate.internal.meter_settlement");
const NAMED_CALL: Name = Name::new("gate.internal.named_call");
const TALK_PACK: Name = Name::new("talk");
const TALK_JOB_END: Name = Name::new("talk.turn.job_end");
const PURPOSE_TALK_CONVERSATION: Purpose = Purpose::new("talk.conversation");
const VERDICT_MAX_BYTES: usize = 256;

#[derive(Deserialize)]
pub(crate) struct SettledMeasure {
    pub(crate) evidence: Id,
    pub(crate) start: Moment,
    pub(crate) empty: Moment,
    pub(crate) charged: u64,
    pub(crate) receipt: Id,
    cash: Option<u64>,
}

#[derive(Deserialize)]
pub(crate) struct MeterSettlement {
    line: Id,
    generation: u64,
    hold: Id,
    take: u32,
    effect: Id,
    unit: String,
    compute_seconds: bool,
    quantum_ms: u64,
    units: u64,
    pub(crate) settled: Option<SettledMeasure>,
}

#[derive(Serialize)]
enum WireAddressed {
    Person(Id),
}

#[derive(Serialize)]
struct WirePartArgs {
    text: String,
    quote: Option<()>,
}

#[derive(Serialize)]
struct WireTurnPlacing {
    room: Id,
    thread: Option<Id>,
    head: Option<Id>,
    answers: Option<Id>,
    addressed: Vec<WireAddressed>,
    once_for: Option<()>,
    continues: Option<Id>,
    regenerates: Option<Id>,
    started_session: Option<Id>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum WireTalkEnd {
    Complete,
    Incomplete,
}

#[derive(Serialize)]
struct WirePostArgs {
    placing: WireTurnPlacing,
    parts: Vec<WirePartArgs>,
    end: WireTalkEnd,
    level: Option<u8>,
}

#[derive(Serialize)]
struct WireBoundJobEnd {
    post: WirePostArgs,
    order: Id,
    request: Id,
    result: Id,
    report: Id,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum WireTurnMark {
    JobEnd,
    Carried,
}

#[derive(Serialize, Deserialize)]
struct WireTurnKept {
    room: Id,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    addressed_to: Vec<Id>,
    end: WireTalkEnd,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mark: Option<WireTurnMark>,
}

pub(super) fn verb(call: &Call, name: &Name) -> Result<Answer, Refusal> {
    match name {
        n if n == &verbs::RESULT_OBSERVE => observe(call),
        n if n == &verbs::RESULT_FINISH => finish(call),
        n if n == &verbs::RESULT_READ => read(call),
        n if n == &verbs::RESULT_DELIVERY => delivery(call),
        n if n == &verbs::RESULT_RECONCILE => reconcile(call),
        _ => Err(refuse(words::NO_SUCH_ENTRY, "no such GPU result verb")),
    }
}

pub(super) fn result_key(order: Id) -> RowKey {
    part(kinds::RESULT, order, &[])
}

pub(super) fn report_key(order: Id) -> RowKey {
    part(kinds::REPORT, order, &[])
}

pub(super) fn unread_key(order: Id) -> RowKey {
    part(kinds::RESULT_UNREAD, order, &[])
}

pub(crate) fn call_gate<T: Serialize, O: serde::de::DeserializeOwned>(
    call: &Call,
    verb: &Name,
    args: &T,
) -> Result<O, Refusal> {
    let frame = ActInput {
        args: encode(args),
        ..Default::default()
    }
    .encode();
    match call.core.call_verb(verb, &frame) {
        InnerCall::Done(bytes) => postcard::from_bytes(&bytes)
            .map_err(|_| refuse(words::RESULT_INVALID, "gate query reply did not decode")),
        InnerCall::Refused(r) => Err(r),
        _ => Err(refuse(words::RESULT_DENIED, "gate query was not answered")),
    }
}

/// The vault and the machine this call runs on, as the Gate states them.
pub(crate) fn home_identity(call: &Call) -> Result<(Option<Id>, Id), Refusal> {
    call_gate(call, &HOME_IDENTITY, &())
        .map_err(|_| refuse(words::RESULT_DENIED, "local home identity is unavailable"))
}

pub(super) fn require_issuer(call: &Call) -> Result<(Option<Id>, Id), Refusal> {
    let (vault, machine) = home_identity(call)?;
    let expected = Holder::machine(machine);
    if call.core.called_by_a_body() || call.cx.actor != expected || call.cx.for_whom != expected {
        return Err(refuse(
            words::RESULT_DENIED,
            "only the local issuer machine may directly write results or cost observations",
        ));
    }
    Ok((vault, machine))
}

fn load_bound(call: &Call, order: Id, bad_word: Name) -> Result<(OrderRow, Binding), Refusal> {
    let row = orders::order(call, order)?;
    let bound: Binding = call
        .row(&orders::binding_key(order))
        .ok_or_else(|| refuse(bad_word.clone(), "order has no accepted return binding"))?;
    if !bound.placed
        || bound.ticket.target.place != call.cx.place
        || orders::ticket_order(&bound.ticket) != order
    {
        return Err(refuse(bad_word, "order return binding does not stand here"));
    }
    Ok((row, bound))
}

fn valid_verdict_shape(verdict: &str) -> bool {
    !verdict.trim().is_empty()
        && verdict.len() <= VERDICT_MAX_BYTES
        && !verdict.contains('\n')
        && !verdict.contains('\r')
        && !verdict.bytes().any(|b| b == 0)
}

fn validate_evidence_outputs(
    call: &Call,
    order: Id,
    n: u16,
    outputs: &[ScopeOutput],
) -> Result<(), Refusal> {
    let mut names = BTreeSet::new();
    for out in outputs {
        if out.name.is_empty() || !names.insert(&out.name) {
            return Err(refuse(
                words::RESULT_INVALID,
                "end evidence contains an empty or duplicate output name",
            ));
        }
        if let Some(stored) = call.row::<OutputStored>(&orders::output_key(order, n, &out.name))
            && stored.refused.is_none()
            && (stored.hash != out.hash || stored.bytes != out.bytes)
        {
            return Err(refuse(
                words::RESULT_INVALID,
                "end evidence output disagrees with returned output metadata",
            ));
        }
    }
    Ok(())
}

fn verify_attempt_matches_evidence(
    call: &Call,
    ev: &EndEvidence,
    bound: &Binding,
    placement: &PlacementRow,
    attempt: &AttemptRow,
) -> Result<(), Refusal> {
    let invalid = |why: &str| refuse(words::RESULT_INVALID, why);
    let start_ok = if ev.charge.is_some() {
        ev.start >= attempt.started_at && attempt.cutoff_at.is_none_or(|c| ev.start <= c)
    } else {
        ev.start == attempt.started_at
    };
    if ev.key != placement.key
        || ev.machine != placement.machine
        || ev.devices != placement.devices
        || ev.key != attempt.key
        || ev.machine != attempt.machine
        || !start_ok
    {
        return Err(invalid(
            "end evidence does not match persisted placement or attempt",
        ));
    }
    if ev.empty.0.checked_sub(ev.start.0) != Some(ev.end.occupied_ms) {
        return Err(invalid(
            "occupied_ms does not match measured start-to-empty interval",
        ));
    }
    if ev.evidence.as_bytes() == &[0u8; 32] {
        return Err(invalid("end evidence id must be non-zero"));
    }
    if ev.evaluated_model != bound.ticket.model {
        return Err(invalid("evaluated_model does not match bound ticket model"));
    }
    if ev
        .worker_model
        .as_deref()
        .is_some_and(|m| m.trim().is_empty())
    {
        return Err(invalid("worker_model cannot be blank"));
    }
    match attempt.phase {
        AttemptPhase::Ended => {
            if attempt.end.as_ref() != Some(&ev.end) {
                return Err(invalid(
                    "end evidence disagrees with authoritative host attempt end",
                ));
            }
        }
        AttemptPhase::Running | AttemptPhase::Stopping => {
            if attempt.launch_not_asked
                || attempt.end.is_some()
                || !words::ALL.contains(&ev.end.cause)
            {
                return Err(invalid("attempt state does not admit this end observation"));
            }
        }
        AttemptPhase::Asked
            if !attempt.launch_not_asked
                && attempt.output_owed_since.is_some()
                && attempt.end.is_none()
                && words::ALL.contains(&ev.end.cause) => {}
        AttemptPhase::Asked | AttemptPhase::Unconfirmed => {
            return Err(invalid("attempt has no confirmed start or end"));
        }
    }
    validate_evidence_outputs(call, ev.attempt.order, ev.attempt.n, &ev.outputs)
}

fn verify_meter_charge(call: &Call, ev: &EndEvidence) -> Result<u64, Refusal> {
    let expected_seconds = ev.end.occupied_ms.div_ceil(1_000);
    let settled: Option<MeterSettlement> =
        call_gate(call, &METER_SETTLEMENT, &ev.key).map_err(|_| {
            refuse(
                words::RESULT_DENIED,
                "unable to verify issuer meter settlement",
            )
        })?;
    match settled {
        None => {
            if ev.charge.is_some() {
                return Err(refuse(
                    words::RESULT_INVALID,
                    "unmetered placement cannot carry an issuer charge reference",
                ));
            }
            Ok(expected_seconds)
        }
        Some(m) => verify_metered_fields(&m, ev, expected_seconds),
    }
}

fn verify_metered_fields(
    m: &MeterSettlement,
    ev: &EndEvidence,
    expected_seconds: u64,
) -> Result<u64, Refusal> {
    let Some(charge) = &ev.charge else {
        return Err(refuse(
            words::RESULT_INVALID,
            "metered placement requires an issuer charge reference",
        ));
    };
    let Some(settled) = &m.settled else {
        return Err(refuse(
            words::RESULT_INVALID,
            "metered lease has not been settled at the issuer",
        ));
    };
    if settled.evidence != ev.evidence || settled.start != ev.start || settled.empty != ev.empty {
        return Err(refuse(
            words::RESULT_CONFLICT,
            "end evidence conflicts with issuer meter settlement",
        ));
    }
    let charge_ok = m.compute_seconds
        && m.quantum_ms == 1_000
        && m.units == 1
        && settled.cash.is_none()
        && charge_matches(charge, m, settled, ev.key)
        && settled.charged == expected_seconds;
    if !charge_ok {
        return Err(refuse(
            words::RESULT_INVALID,
            "charge reference does not match verified issuer settlement",
        ));
    }
    Ok(settled.charged)
}

fn charge_matches(c: &ChargeRef, m: &MeterSettlement, s: &SettledMeasure, effect: Id) -> bool {
    c.line == m.line
        && c.generation == m.generation
        && c.hold == m.hold
        && c.take == m.take
        && c.effect == m.effect
        && c.effect == effect
        && c.receipt == s.receipt
        && c.unit == m.unit
}

fn observe(call: &Call) -> Result<Answer, Refusal> {
    let ev: EndEvidence = orders::exact(&call.input.args)?;
    require_issuer(call)?;
    let (order_row, bound) = load_bound(call, ev.attempt.order, words::RESULT_INVALID)?;
    let cost_key = numbered(kinds::COST, ev.attempt.order, ev.attempt.n);
    if let Some(prior) = call.row::<Cost>(&cost_key) {
        return if prior.observed == ev {
            Ok(answer(&prior))
        } else {
            Err(refuse(
                words::RESULT_CONFLICT,
                "conflicting end evidence for an already observed attempt",
            ))
        };
    }
    if call
        .row::<ResultRecord>(&result_key(ev.attempt.order))
        .is_some()
    {
        return Err(refuse(
            words::RESULT_CONFLICT,
            "terminal result is already published for this order",
        ));
    }
    let workload = orders::workload(call, order_row.workload)
        .map_err(|_| refuse(words::RESULT_INVALID, "pinned workload missing"))?;
    if order_row.workload != bound.ticket.order.workload || workload.pin.outputs.is_empty() {
        return Err(refuse(
            words::RESULT_INVALID,
            "order workload does not match bound ticket",
        ));
    }
    let placement: PlacementRow = call
        .row(&numbered(kinds::PLACEMENT, ev.attempt.order, ev.attempt.n))
        .ok_or_else(|| refuse(words::RESULT_INVALID, "no persisted placement for attempt"))?;
    let attempt: AttemptRow = call
        .row(&numbered(kinds::ATTEMPT, ev.attempt.order, ev.attempt.n))
        .ok_or_else(|| refuse(words::RESULT_INVALID, "no persisted attempt row"))?;
    verify_attempt_matches_evidence(call, &ev, &bound, &placement, &attempt)?;
    if call
        .numbered_rows::<Cost>(&kinds::COST, ev.attempt.order)
        .into_iter()
        .any(|(n, c)| n != ev.attempt.n && c.observed.evidence == ev.evidence)
    {
        return Err(refuse(
            words::RESULT_CONFLICT,
            "evidence id already recorded for another attempt of this order",
        ));
    }
    let seconds = verify_meter_charge(call, &ev)?;
    let cost = Cost {
        observed: ev,
        seconds,
        cash: 0,
    };
    let batch = Batch::new()
        .expect(cost_key.clone(), Expected::Absent)
        .expect(result_key(cost.observed.attempt.order), Expected::Absent)
        .put(call.draft(cost_key, &cost)?);
    Ok(Answer {
        batch,
        ..answer(&cost)
    })
}

fn read_output_bytes(call: &Call, key: &RowKey, stored: &OutputStored) -> Result<Vec<u8>, Refusal> {
    let invalid = || {
        refuse(
            words::RESULT_INVALID,
            "stored output bytes are unreadable or corrupt",
        )
    };
    let bytes = if stored.stretches.is_empty() {
        call.core
            .read_blob(
                call.view,
                key,
                &stored.hash,
                ByteRange {
                    from: 0,
                    len: stored.bytes,
                },
            )
            .map_err(|_| invalid())?
    } else {
        orders::read_across(call, key, &stored.stretches, 0, stored.bytes).map_err(|_| invalid())?
    };
    if bytes.len() as u64 != stored.bytes || BlobHash(file_hash(&bytes)) != stored.hash {
        return Err(invalid());
    }
    Ok(bytes)
}

fn verify_output_blob(call: &Call, key: &RowKey, stored: &OutputStored) -> Result<(), Refusal> {
    let invalid = || {
        refuse(
            words::RESULT_INVALID,
            "stored output bytes fail integrity check",
        )
    };
    if stored.refused.is_some() || !stored.declared {
        return Err(invalid());
    }
    let mut hasher = FileHasher::new();
    let mut read = 0u64;
    let stretch = super::serving::OUTPUT_STRETCH_BYTES;
    if stored.bytes == 0 {
        let bytes = read_output_bytes(call, key, stored)?;
        if !bytes.is_empty() {
            return Err(invalid());
        }
        return Ok(());
    }
    while read < stored.bytes {
        let len = (stored.bytes - read).min(stretch);
        let chunk = if stored.stretches.is_empty() {
            call.core
                .read_blob(call.view, key, &stored.hash, ByteRange { from: read, len })
                .map_err(|_| invalid())?
        } else {
            orders::read_across(call, key, &stored.stretches, read, len).map_err(|_| invalid())?
        };
        if chunk.len() as u64 != len {
            return Err(invalid());
        }
        hasher.update(&chunk);
        read += len;
    }
    if BlobHash(hasher.finish()) != stored.hash {
        return Err(invalid());
    }
    Ok(())
}

fn outputs_of_attempt(call: &Call, order: Id, n: u16) -> BTreeMap<String, (RowKey, OutputStored)> {
    let mut prefix = numbered(kinds::OUTPUT, order, n).key;
    prefix.push(b'/');
    call.rows::<OutputStored>(&kinds::OUTPUT, &prefix)
        .into_iter()
        .filter_map(|(key, stored)| {
            let name = String::from_utf8(key.strip_prefix(prefix.as_slice())?.to_vec()).ok()?;
            Some((name, (RowKey::new(kinds::OUTPUT, key), stored)))
        })
        .collect()
}

fn verify_attempt_outputs(
    call: &Call,
    order: Id,
    last_n: u16,
    workload: &WorkloadRow,
    last_cost: &Cost,
) -> Result<BTreeMap<String, (RowKey, OutputStored)>, Refusal> {
    let stored_map = outputs_of_attempt(call, order, last_n);
    for (name, (key, stored)) in &stored_map {
        if !workload.pin.outputs.contains(name) {
            return Err(refuse(words::RESULT_INVALID, "undeclared output stored"));
        }
        verify_output_blob(call, key, stored)?;
    }
    let declared_expected: Vec<&ScopeOutput> = last_cost
        .observed
        .outputs
        .iter()
        .filter(|o| workload.pin.outputs.contains(&o.name))
        .collect();
    for expected in &declared_expected {
        let Some((_, stored)) = stored_map.get(&expected.name) else {
            return Err(refuse(
                words::RESULT_PENDING,
                "declared output has not finished returning",
            ));
        };
        if stored.hash != expected.hash || stored.bytes != expected.bytes {
            return Err(refuse(
                words::RESULT_INVALID,
                "returned output hash or length disagrees with end evidence",
            ));
        }
    }
    if !declared_expected.is_empty() && stored_map.len() != declared_expected.len() {
        return Err(refuse(
            words::RESULT_INVALID,
            "returned outputs do not match end evidence set",
        ));
    }
    Ok(stored_map)
}

fn verify_all_costs(
    placements: &[(u16, PlacementRow)],
    attempts: &[(u16, AttemptRow)],
    costs: &[(u16, Cost)],
) -> Result<(), Refusal> {
    let invalid = |why: &str| refuse(words::RESULT_INVALID, why);
    if costs.len() != attempts.len() {
        return Err(invalid(
            "every attempt must have one observed cost before finish",
        ));
    }
    let place_map: BTreeMap<u16, &PlacementRow> = placements.iter().map(|(n, p)| (*n, p)).collect();
    for ((an, att), (cn, cost)) in attempts.iter().zip(costs.iter()) {
        let Some(pl) = place_map.get(an) else {
            return Err(invalid("attempt lacks a matching placement row"));
        };
        let Some(att_end) = &att.end else {
            return Err(invalid("attempt has no authoritative end"));
        };
        let start_ok = if cost.observed.charge.is_some() {
            cost.observed.start >= att.started_at
                && att.cutoff_at.is_none_or(|c| cost.observed.start <= c)
        } else {
            cost.observed.start == att.started_at
        };
        if an != cn
            || att.phase != AttemptPhase::Ended
            || cost.observed.key != pl.key
            || cost.observed.machine != pl.machine
            || cost.observed.devices != pl.devices
            || !start_ok
            || cost.observed.end != *att_end
        {
            return Err(invalid(
                "observed cost disagrees with persisted attempt evidence",
            ));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn verify_verdict_for_terminal(
    call: &Call,
    state: &OrderState,
    end: &End,
    verdict: &str,
    bound: &Binding,
    last_cost: &Cost,
    stored_map: &BTreeMap<String, (RowKey, OutputStored)>,
    order: Id,
) -> Result<(), Refusal> {
    let invalid = |why: &str| refuse(words::RESULT_INVALID, why);
    match state {
        OrderState::Done => {
            if end.exit != Some(0) || end.cause != words::EXITED {
                return Err(invalid("done order requires zero exit code"));
            }
            let Some((key, stored)) = stored_map.get(&bound.ticket.verdict_file) else {
                return Err(invalid("missing mandatory verdict output at exit 0"));
            };
            let bytes = read_output_bytes(call, key, stored)?;
            let text = std::str::from_utf8(&bytes)
                .map_err(|_| invalid("verdict output is not valid UTF-8"))?;
            let line = text.strip_suffix('\n').unwrap_or(text);
            if !valid_verdict_shape(line) || line != verdict {
                return Err(invalid("verdict does not match returned verdict output"));
            }
            if super::detached::is_plan_v1(&bound.ticket.rule) {
                let Some((prod_key, prod_stored)) = stored_map.get(&bound.ticket.deliverable) else {
                    return Err(invalid("missing deliverable output for detached worker"));
                };
                let Some((comp_key, comp_stored)) = stored_map.get(super::detached::COMPLETE_FILE)
                else {
                    return Err(invalid("missing COMPLETE marker for detached worker"));
                };
                if prod_stored.bytes > super::detached::PRODUCT_MAX_BYTES as u64
                    || comp_stored.bytes > super::detached::COMPLETE_MAX_BYTES as u64
                {
                    return Err(invalid("detached worker output exceeds size bound"));
                }
                let prod_bytes = read_output_bytes(call, prod_key, prod_stored)?;
                let comp_bytes = read_output_bytes(call, comp_key, comp_stored)?;
                let Some(reported_model) = super::detached::verify_worker_output_bytes(
                    &bound.ticket,
                    &prod_bytes,
                    &bytes,
                    &comp_bytes,
                ) else {
                    return Err(invalid("detached worker output manifest or marker failed validation"));
                };
                if last_cost.observed.worker_model.as_deref() != Some(reported_model.as_str()) {
                    return Err(invalid("worker_model must match independently confirmed COMPLETE marker"));
                }
            }
            Ok(())
        }
        OrderState::GivenUp { .. } => {
            if (end.exit == Some(0) && end.cause == words::EXITED) || verdict != end.cause.as_str()
            {
                return Err(invalid(
                    "failed order verdict must match its terminal end cause",
                ));
            }
            Ok(())
        }
        OrderState::Cancelled => {
            if call
                .row::<CancelRow>(&part(kinds::CANCEL, order, &[]))
                .is_none()
            {
                return Err(invalid("cancelled order lacks cancellation record"));
            }
            if verdict != end.cause.as_str() && verdict != words::CANCELLED.as_str() {
                return Err(invalid(
                    "stopped child verdict must be its end cause or gpu.cancelled",
                ));
            }
            Ok(())
        }
        OrderState::Open { .. } | OrderState::Placed { .. } => {
            Err(invalid("order is not in a terminal state"))
        }
    }
}

fn verify_cancel_before_placement(
    call: &Call,
    order: Id,
    state: &OrderState,
    verdict: &str,
    placements: &[(u16, PlacementRow)],
    attempts: &[(u16, AttemptRow)],
    costs: &[(u16, Cost)],
) -> Result<(), Refusal> {
    let invalid = |why: &str| refuse(words::RESULT_INVALID, why);
    if *state != OrderState::Cancelled
        || !placements.is_empty()
        || !attempts.is_empty()
        || !costs.is_empty()
        || !orders::outputs_of(call, order).is_empty()
        || call
            .row::<CancelRow>(&part(kinds::CANCEL, order, &[]))
            .is_none()
    {
        return Err(invalid(
            "last=None is valid only for cancellation before placement with no attempts or outputs",
        ));
    }
    if verdict != words::CANCELLED.as_str() && verdict != "cancelled" {
        return Err(invalid(
            "cancel-before-placement verdict must be gpu.cancelled or cancelled",
        ));
    }
    Ok(())
}

fn encode_bound_job_end(
    target: &ReturnPath,
    order: Id,
    handle: Id,
    report: Id,
    verdict: &str,
) -> Vec<u8> {
    let text = format!(
        "answer to request {} (job): {}\n{}",
        target.request.to_hex(),
        handle.to_hex(),
        verdict
    );
    let post = WirePostArgs {
        placing: WireTurnPlacing {
            room: target.room,
            thread: None,
            head: None,
            answers: None,
            addressed: vec![WireAddressed::Person(target.lead)],
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: vec![WirePartArgs { text, quote: None }],
        end: WireTalkEnd::Complete,
        level: None,
    };
    encode(&WireBoundJobEnd {
        post,
        order,
        request: target.request,
        result: handle,
        report,
    })
}

fn finish(call: &Call) -> Result<Answer, Refusal> {
    let req: Finish = orders::exact(&call.input.args)?;
    let (vault_opt, _) = require_issuer(call)?;
    let (order_row, bound) = load_bound(call, req.order, words::RESULT_INVALID)?;
    if let Some(prior) = call.row::<ResultRecord>(&result_key(req.order)) {
        let prior_last = prior.costs.last().map(|c| c.observed.attempt.n);
        return if prior.verdict == req.verdict && prior_last == req.last {
            Ok(answer(&prior))
        } else {
            Err(refuse(
                words::RESULT_CONFLICT,
                "terminal result is already published with another verdict or attempt",
            ))
        };
    }
    if !valid_verdict_shape(&req.verdict) {
        return Err(refuse(
            words::RESULT_INVALID,
            "verdict must be one nonempty line of at most 256 UTF-8 bytes",
        ));
    }
    let vault = vault_opt.ok_or_else(|| {
        refuse(
            words::RESULT_INVALID,
            "vault identity is not available for report naming",
        )
    })?;
    let state_row = call
        .state(req.order)
        .ok_or_else(|| refuse(words::NO_SUCH_ORDER, "no order state stands here"))?;
    let placements = call.placements(req.order);
    let attempts = call.attempts(req.order);
    let costs_numbered: Vec<(u16, Cost)> = call.numbered_rows(&kinds::COST, req.order);
    let workload = orders::workload(call, order_row.workload)
        .map_err(|_| refuse(words::RESULT_INVALID, "pinned workload missing"))?;
    match req.last {
        None => verify_cancel_before_placement(
            call,
            req.order,
            &state_row.state,
            &req.verdict,
            &placements,
            &attempts,
            &costs_numbered,
        )?,
        Some(last_n) => verify_terminal_attempt(
            call,
            &req,
            last_n,
            &state_row.state,
            &bound,
            &workload,
            &placements,
            &attempts,
            &costs_numbered,
        )?,
    }
    let handle = Id::of(
        purposes::RESULT,
        &[&vault.to_stored(), &req.order.to_stored()],
    );
    let report_id = Id::of(
        purposes::REPORT,
        &[&vault.to_stored(), &req.order.to_stored()],
    );
    let target = bound.ticket.target.clone();
    let costs: Vec<Cost> = costs_numbered.into_iter().map(|(_, c)| c).collect();
    let outputs = orders::outputs_of(call, req.order);
    let record = ResultRecord {
        handle,
        order: req.order,
        target: target.clone(),
        state: state_row.state,
        verdict: req.verdict.clone(),
        costs,
        outputs,
        report: report_id,
    };
    let report = Report {
        id: report_id,
        order: req.order,
        call: format!("job-end/{}/{}", vault.to_hex(), req.order.to_hex()),
        args: encode_bound_job_end(&target, req.order, handle, report_id, &req.verdict),
        status: Delivery::Due,
    };
    let batch = Batch::new()
        .expect(result_key(req.order), Expected::Absent)
        .expect(report_key(req.order), Expected::Absent)
        .expect(unread_key(req.order), Expected::Absent)
        .put(call.draft(result_key(req.order), &record)?)
        .put(call.draft(report_key(req.order), &report)?)
        .put(call.draft(unread_key(req.order), &true)?);
    Ok(Answer {
        batch,
        ..answer(&record)
    })
}

#[allow(clippy::too_many_arguments)]
fn verify_terminal_attempt(
    call: &Call,
    req: &Finish,
    last_n: u16,
    state: &OrderState,
    bound: &Binding,
    workload: &WorkloadRow,
    placements: &[(u16, PlacementRow)],
    attempts: &[(u16, AttemptRow)],
    costs_numbered: &[(u16, Cost)],
) -> Result<(), Refusal> {
    if placements.last().map(|(n, _)| *n) != Some(last_n) {
        return Err(refuse(
            words::RESULT_INVALID,
            "last does not name the final placement of the order",
        ));
    }
    let Some((_, attempt)) = attempts.iter().find(|(n, _)| *n == last_n) else {
        return Err(refuse(
            words::RESULT_INVALID,
            "no persisted attempt exists for last",
        ));
    };
    let last_cost = costs_numbered
        .iter()
        .find(|(n, _)| *n == last_n)
        .map(|(_, c)| c);
    if attempt.end.is_none() && (attempt.output_owed_since.is_some() || last_cost.is_some()) {
        return Err(refuse(
            words::RESULT_PENDING,
            "attempt output return has not completed",
        ));
    }
    if !matches!(
        state,
        OrderState::Done | OrderState::GivenUp { .. } | OrderState::Cancelled
    ) {
        return Err(refuse(
            words::RESULT_INVALID,
            "order is not in a terminal state",
        ));
    }
    let Some(end) = &attempt.end else {
        return Err(refuse(
            words::RESULT_INVALID,
            "terminal attempt has no authoritative end",
        ));
    };
    let Some(last_cost) = last_cost else {
        return Err(refuse(
            words::RESULT_INVALID,
            "terminal attempt has no observed cost",
        ));
    };
    verify_all_costs(placements, attempts, costs_numbered)?;
    let stored_map = verify_attempt_outputs(call, req.order, last_n, workload, last_cost)?;
    verify_verdict_for_terminal(
        call,
        state,
        end,
        &req.verdict,
        bound,
        last_cost,
        &stored_map,
        req.order,
    )
}

fn read(call: &Call) -> Result<Answer, Refusal> {
    let OrderRef { order } = orders::exact(&call.input.args)?;
    let (_, bound) = load_bound(call, order, words::RESULT_DENIED)?;
    let caller = orders::person(call).map_err(|_| {
        refuse(
            words::RESULT_DENIED,
            "only the proved lead may read this result",
        )
    })?;
    if caller != bound.ticket.target.lead
        || call.cx.for_whom != Holder::person(caller)
        || !super::reports::legacy_bound_lead_allowed(call, order, &bound, caller, false)
    {
        return Err(refuse(
            words::RESULT_DENIED,
            "only the bound lead may read this order result",
        ));
    }
    let seen = orders::order_seen(call, order)?;
    let costs: Vec<Cost> = call
        .numbered_rows::<Cost>(&kinds::COST, order)
        .into_iter()
        .map(|(_, c)| c)
        .collect();
    let result: Option<ResultRecord> = call.row(&result_key(order));
    let report: Option<Report> = call.row(&report_key(order));
    let unread = if result.is_some() {
        call.row::<bool>(&unread_key(order)).unwrap_or(true)
    } else {
        false
    };
    Ok(answer(&ResultSeen {
        order: seen,
        costs,
        result,
        report,
        unread,
    }))
}

fn delivery(call: &Call) -> Result<Answer, Refusal> {
    let OrderRef { order } = orders::exact(&call.input.args)?;
    let (_, bound) = load_bound(call, order, words::RESULT_DENIED)?;
    let caller = orders::person(call).map_err(|_| {
        refuse(
            words::RESULT_DENIED,
            "only the bound carrier may read delivery state",
        )
    })?;
    let nested_ok =
        !call.core.called_by_a_body() || call.core.calling_pack().as_ref() == Some(&TALK_PACK);
    if !nested_ok
        || caller != bound.ticket.target.carrier
        || call.cx.for_whom != Holder::person(caller)
    {
        return Err(refuse(
            words::RESULT_DENIED,
            "only the bound carrier (or Talk under that authority) may read this delivery report",
        ));
    }
    let report: Option<Report> = call.row(&report_key(order));
    Ok(answer(&report))
}

fn verified_marked_turn(target: &ReturnPath, rows: &[(Vec<u8>, Vec<u8>)]) -> Option<Id> {
    let conversation = ConversationId(Id::of(
        PURPOSE_TALK_CONVERSATION,
        &[target.room.to_stored().as_slice()],
    ));
    for (key_bytes, body_bytes) in rows {
        let turn_id = key_bytes
            .len()
            .checked_sub(33)
            .and_then(|at| Id::from_stored(&key_bytes[at..]))?;
        if turn_key(conversation, TurnId(turn_id)).key != *key_bytes {
            continue;
        }
        let Ok(body) = form::decode::<TurnBody>(body_bytes) else {
            continue;
        };
        let Ok(kept) = form::decode::<WireTurnKept>(&body.kept) else {
            continue;
        };
        if body.conversation == conversation
            && body.author == target.carrier
            && body.thread.is_none()
            && kept.room == target.room
            && kept.addressed_to == [target.lead]
            && kept.end == WireTalkEnd::Complete
            && kept.mark == Some(WireTurnMark::JobEnd)
        {
            return Some(turn_id);
        }
    }
    None
}

fn reconcile(call: &Call) -> Result<Answer, Refusal> {
    let OrderRef { order } = orders::exact(&call.input.args)?;
    let (_, bound) = load_bound(call, order, words::RESULT_DENIED)?;
    let caller = orders::person(call).map_err(|_| {
        refuse(
            words::RESULT_DENIED,
            "only the bound carrier may reconcile delivery",
        )
    })?;
    if call.core.called_by_a_body()
        || caller != bound.ticket.target.carrier
        || call.cx.for_whom != Holder::person(caller)
    {
        return Err(refuse(
            words::RESULT_DENIED,
            "only the bound carrier may directly reconcile this delivery",
        ));
    }
    let key = report_key(order);
    let mut report: Report = call.row(&key).ok_or_else(|| {
        refuse(
            words::RESULT_PENDING,
            "result report has not been published yet",
        )
    })?;
    if matches!(report.status, Delivery::Applied { .. }) {
        return Ok(answer(&report.status));
    }
    let target = &bound.ticket.target;
    let input_frame = ActInput {
        place: Some(target.place),
        args: report.args.clone(),
        ..Default::default()
    }
    .encode();
    let conversation = ConversationId(Id::of(
        PURPOSE_TALK_CONVERSATION,
        &[target.room.to_stored().as_slice()],
    ));
    let prefix = conversation.0.to_stored().to_vec();
    let (status, receipt, rows): (u8, Option<Id>, Vec<(Vec<u8>, Vec<u8>)>) = call_gate(
        call,
        &NAMED_CALL,
        &(
            report.call.clone(),
            TALK_JOB_END,
            Holder::person(target.carrier),
            target.place,
            input_frame,
            TABLE_TURN,
            prefix,
        ),
    )
    .map_err(|_| {
        refuse(
            words::RESULT_DENIED,
            "unable to verify home delivery evidence",
        )
    })?;
    let next = match (status, receipt) {
        (3, Some(receipt)) => match verified_marked_turn(target, &rows) {
            Some(turn) => Delivery::Applied { receipt, turn },
            None => Delivery::Unknown,
        },
        _ => Delivery::Unknown,
    };
    if next == report.status {
        return Ok(answer(&next));
    }
    report.status = next.clone();
    let batch = call.put_as_read(Batch::new(), call.draft(key, &report)?);
    Ok(Answer {
        batch,
        ..answer(&next)
    })
}
