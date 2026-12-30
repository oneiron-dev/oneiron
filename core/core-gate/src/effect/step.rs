//! One open intent within one tick (step 3, 1.17, the rows from "intent written" to "send again;
//! or ask"), and the owner's answer about an unknown send.
//!
//! The moves of one intent, each a commit of its own, each passing `GATE_LIFE` first:
//! - the work and its first try (Run's `enqueue`), the claim (`claim`), the start (`start`: its
//!   "started" journal entry lands before the send; the Grants are looked up again in that
//!   commit, GA-2);
//! - the fence check (`fence_check`, RN-13) on the newest copy, then the send, with no lock and
//!   outside any commit;
//! - the outcome: ONE commit with the intent closed, the try ended, the receipt, the marker
//!   cleared; with the act's last intent also the hold settled or given back and the bound answer
//!   spent (GA-1, GA-9, LN-3);
//! - an unknown outcome: looked up by its id first; found: recorded; not there: back to "intent
//!   written" only on a bound, final miss; cannot tell: retry an idempotent send (across
//!   restarts only on a sole local Home), else one ask to the owner.
//!
//! At most one send of one intent in one tick.

pub(super) mod named;
pub(crate) use named::verified_limits;

use super::UnknownSendSettlement;
use super::broker;
use super::rows::{
    AskRef, IntentKey, IntentOutcome, IntentRow, IntentState, KIND_SEND_WORK, PURPOSE_ASKED_EFFECT,
    PURPOSE_SENDER, intent_draft, marker_of, read_intent,
};
use super::{Beside, EffectReport, LookUp, OutsidePort, SendOutcome, words};
use crate::Gate;
use crate::commit;
use crate::life::{ActMove as M, ActState as S, GATE_LIFE};
use crate::types::{ActHeader, CallId, CommitPlan, Origin, Receipt, ReceiptEnd, Times};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::{
    Act, AskPlan, AskRow, AskState, Asker, Mode, ProofKind, ProofWanted, Silence, classes,
};
use core_grant::Reach;
use core_line::{HoldId, NotHappened, ThisMachine};
use core_machine::MachineId;
use core_people::{PersonId, PersonKind};
use core_rows::store::{Batch, Draft, Expected, Marker, RowKey, View};
use core_run::{
    Asker as TryAsker, EndHow, ExecutorState, Here as RunHere, Holder as RunHolder, Started, TryId,
    TryRef, TryState, WorkOutcome,
};
use std::collections::BTreeSet;
use std::sync::Arc;

/// The lease the tests hand Run when they make a send's work by hand (the default in force).
#[cfg(test)]
pub(super) const SEND_LEASE_MS: u64 = crate::tables::TRY_LEASE_DEFAULT_MS as u64;
/// A bound on the moves of one intent in one tick (each move is a commit).
const MOVES_PER_INTENT: usize = 12;
const RETRY_PROOF_PREFIX: &[u8] = b"effect/retry_proof/";

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
enum RetryBasis {
    NotThere,
    IdempotentInBoot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct RetryProof {
    basis: RetryBasis,
    tries: u32,
    latest_try: Option<TryId>,
    boot: Id,
    generation: u64,
}

type Port = Arc<dyn OutsidePort + Send + Sync>;

pub(super) enum PendingSend {
    Worker(super::SendPermit),
    // The port confirmed that the request left synchronously. Nothing owns
    // a grant now; only a receipt for this exact open try can be collected.
    Receipt(super::SendBinding, Port),
}

impl PendingSend {
    fn from_dispatch(permit: super::SendPermit, port: &Port, row: &IntentRow) -> Self {
        if !permit.captured()
            && !port.serialized_egress()
            && super::RequestFrame::read(&row.request).is_none_or(|f| f.login.is_none())
            && port.beside(row.key.sent_under()) != Beside::No
        {
            Self::Receipt(permit.binding(), port.clone())
        } else {
            Self::Worker(permit)
        }
    }

    fn invalid(&self, port: &Port) -> bool {
        match self {
            Self::Worker(permit) => !permit.authority_valid() || permit.cancellation().stopped(),
            Self::Receipt(binding, source) => {
                !Arc::ptr_eq(source, port) || port.beside(binding.slot) == Beside::No
            }
        }
    }
}

pub(super) enum Next {
    Again,
    Stop,
}

/// How the try of the current send stands, for the commit that ends it.
#[derive(Clone, Copy, Debug)]
pub(super) enum TryAt {
    /// Running under this process: its holder ends it (Run's `end`).
    Running { at: TryRef, holder: RunHolder },
    /// Its holder cannot be asked (an earlier boot): a check closes it (Run's `confirm`).
    Unconfirmed(TryId),
    /// No open try.
    None,
}

// ---------------------------------------------------------------------------------------------
// Values handed down
// ---------------------------------------------------------------------------------------------

fn now(gate: &Gate, times: Times) -> Times {
    gate.ports.clock.as_ref().map_or(times, |c| c.now())
}

fn run_here(gate: &Gate, times: Times) -> RunHere {
    RunHere {
        machine: MachineId(gate.machine),
        copy: gate.copy,
        now: times.recording,
    }
}

fn checkin_here(gate: &Gate, times: Times) -> core_checkin::Here {
    core_checkin::Here {
        machine: gate.machine,
        copy: gate.copy.storage,
        now: times.recording,
    }
}

pub(crate) fn this_machine(gate: &Gate) -> ThisMachine<'_> {
    ThisMachine {
        machine: MachineId(gate.machine),
        machines: &gate.folded.machine,
    }
}

/// The worker of this machine and this process that holds the tries of sends.
fn sender(gate: &Gate) -> RunHolder {
    RunHolder::worker(
        MachineId(gate.machine),
        Id::of(PURPOSE_SENDER, &[b"gate.effect"]),
        gate.boot,
    )
}

fn declared_idempotent(gate: &Gate, verb: &Name) -> bool {
    gate.tables.safe_to_repeat(verb)
}

/// The pack that owns `verb` and the entry it names in `on_outcome`, as the table of verbs in force
/// says now. `None`: the verb hears no outcome, or its pack is not in the table (off, removed).
fn told_now(gate: &Gate, verb: &Name) -> Option<super::rows::ToldTo> {
    let row = gate.verbs.get(verb)?;
    Some(super::rows::ToldTo {
        pack: row.owner.clone(),
        entry: row.entry.decl.on_outcome.clone()?,
    })
}

fn answer_kept(gate: &Gate, verb: &Name) -> bool {
    !gate
        .tables
        .verbs
        .get(verb)
        .is_some_and(|e| e.decl.answer_not_kept)
}

fn idempotent(gate: &Gate, row: &IntentRow) -> bool {
    row.idempotent_outside
        .unwrap_or_else(|| declared_idempotent(gate, &row.verb))
}

// Across boots, the repeat contract suffices only when no peer could have taken over.
fn can_repeat_after_restart(gate: &Gate, row: &IntentRow) -> bool {
    idempotent(gate, row) && crate::open::sole_local_copy(gate)
}

fn header_of(row: &IntentRow) -> ActHeader {
    ActHeader {
        call: row.key.call,
        verb: row.verb.clone(),
        actor: row.actor,
        for_whom: row.for_whom,
        place: row.place,
        under: row.under.clone(),
        origin: match row.outer {
            Some(outer) => Origin::Nested {
                outer,
                chain: Vec::new(),
                fills: None,
                in_fill: 0,
                audience: Vec::new(),
                bound: Vec::new(),
                read: Vec::new(),
                carried: None,
                ordinal: 0,
            },
            None => Origin::Host,
        },
        proved: None,
    }
}

fn retry_proof_key(key: &IntentKey) -> RowKey {
    let mut bytes = Vec::with_capacity(RETRY_PROOF_PREFIX.len() + 35);
    bytes.extend_from_slice(RETRY_PROOF_PREFIX);
    bytes.extend_from_slice(&key.bytes());
    RowKey::new(crate::kinds::TABLE_LOCAL, bytes)
}

fn read_retry_proof(
    gate: &Gate,
    view: &dyn View,
    row: &IntentRow,
    work: &core_run::WorkRow,
) -> Option<RetryBasis> {
    let proof: RetryProof = view.get(&retry_proof_key(&row.key))?.read()?;
    (proof.tries == row.tries
        && proof.latest_try == work.latest().map(|t| t.id)
        && proof.boot == gate.boot
        && proof.generation == gate.reconnect_state().generation)
        .then_some(proof.basis)
}

fn put_retry_proof(gate: &Gate, view: &dyn View, row: &IntentRow, basis: RetryBasis) -> Batch {
    let latest_try = core_run::read_work(view, row.work).and_then(|w| w.latest().map(|t| t.id));
    let key = retry_proof_key(&row.key);
    let expected = view
        .get(&key)
        .map_or(Expected::Absent, |r| Expected::Version(r.version()));
    let proof = RetryProof {
        basis,
        tries: row.tries,
        latest_try,
        boot: gate.boot,
        generation: gate.reconnect_state().generation,
    };
    Batch::new().expect(key.clone(), expected).put(Draft::of(
        key,
        crate::kinds::KIND_LOCAL,
        crate::open::vault_place(),
        &proof,
    ))
}

fn clear_retry_proof(view: &dyn View, key: &IntentKey) -> Batch {
    let proof_key = retry_proof_key(key);
    match view.get(&proof_key) {
        Some(existing) => Batch::new()
            .expect(proof_key.clone(), Expected::Version(existing.version()))
            .delete(proof_key),
        None => Batch::new(),
    }
}

fn current_boot_idempotent_retry(
    gate: &Gate,
    view: &dyn View,
    row: &IntentRow,
    work: &core_run::WorkRow,
    retry_proof: Option<RetryBasis>,
) -> bool {
    retry_proof == Some(RetryBasis::IdempotentInBoot)
        && idempotent(gate, row)
        && work
            .latest()
            .and_then(|t| core_run::read_try(view, t.id))
            .is_some_and(|t| {
                t.holder()
                    .is_some_and(|h| h.boot == gate.boot && h.machine == MachineId(gate.machine))
            })
}

/// The intent written again, expecting the row exactly as the newest moment holds it.
pub(super) fn put_intent(gate: &Gate, row: &IntentRow) -> Result<Batch, Refusal> {
    let key = row.key.row_key();
    let stored = gate
        .store
        .snapshot()
        .get(&key)
        .ok_or_else(|| Refusal::new(words::NO_SUCH_INTENT, "the intent is not stored"))?;
    Ok(Batch::new()
        .expect(key, Expected::Version(stored.version()))
        .put(intent_draft(row)))
}

/// One commit of the act's effect. `keep`: the request digest of the act's kept call, and the
/// answer to keep for a repeat (GA-3), for the commit that records the act's last outcome.
#[allow(clippy::too_many_arguments)]
pub(super) fn land(
    gate: &mut Gate,
    row: &IntentRow,
    end: ReceiptEnd,
    word: Option<Name>,
    batch: Batch,
    clear: Vec<Marker>,
    keep: Option<(Id, Option<Vec<u8>>)>,
    times: Times,
) -> Result<Receipt, Refusal> {
    let (request, keep_answer) = match keep {
        Some((request, answer)) => (Some(request), answer),
        None => (None, None),
    };
    let output_digest = keep_answer
        .as_deref()
        .map(commit::run_measure::output_digest);
    let snap = gate.store.snapshot();
    let served = row
        .read
        .iter()
        .map(|(k, v)| (k.clone(), *v, snap.get(k).map_or(row.place, |r| r.place)))
        .collect();
    drop(snap);
    let ctx = commit::run_measure::CallContext {
        request_digest: request.unwrap_or(row.request_digest),
        output_digest,
        is_read: false,
        is_plain_read: false,
        is_money_hold: false,
        is_wait_call: false,
        has_prior_stage: true,
        producer: row
            .sent_by
            .as_ref()
            .map(|pin| commit::run_measure::ProducerWitness {
                pack: pin.name.clone(),
                version: pin.version,
                pin_hash: pin.hash,
                verb: row.verb.clone(),
            }),
        agent_id: None,
        work_of_try: Some(row.work),
        served,
        inner_read: Vec::new(),
        outer_read: Vec::new(),
        run_facts: Vec::new(),
        held_id: None,
        ask_id: row
            .ask
            .map(|a| a.ask)
            .or_else(|| row.answer_bound.map(|a| a.ask)),
        outcome_of_call: None,
    };
    let plan = CommitPlan {
        header: header_of(row),
        end,
        word,
        batch,
        arrived: Vec::new(),
        acts: Vec::new(),
        clear,
        keep_answer,
    };
    let done =
        commit::commit_measured_at(gate, plan, times, request, commit::Said::default(), ctx)?;
    Ok(done.receipt)
}

fn close_try(view: &dyn View, here: &RunHere, at: TryAt, how: EndHow) -> Result<Batch, Refusal> {
    match at {
        TryAt::Running { at, holder } => core_run::end(view, here, at, &holder, how),
        TryAt::Unconfirmed(id) => core_run::confirm(view, here, id, how),
        TryAt::None => Ok(Batch::new()),
    }
}

/// The try of the intent's work that is open now, as the commit that ends it must name it.
fn current_try(gate: &Gate, view: &dyn View, row: &IntentRow) -> TryAt {
    let Some(work) = core_run::read_work(view, row.work) else {
        return TryAt::None;
    };
    let Some(open) = work.open_try() else {
        return TryAt::None;
    };
    let Some(tr) = core_run::read_try(view, open) else {
        return TryAt::None;
    };
    match (tr.state(), tr.holder()) {
        (TryState::Unconfirmed, _) => TryAt::Unconfirmed(open),
        (TryState::Running, Some(holder))
            if holder.boot == gate.boot && holder.machine == MachineId(gate.machine) =>
        {
            TryAt::Running {
                at: tr.reference(),
                holder,
            }
        }
        _ => TryAt::None,
    }
}

// ---------------------------------------------------------------------------------------------
// One intent in one tick
// ---------------------------------------------------------------------------------------------

fn is_sender_refusal(refusal: &Refusal) -> bool {
    refusal.word == words::SENDER_EPOCH_STALE || refusal.word == words::NOT_THE_ACCOUNT_SENDER
}

/// Deletes an intent's `OBLIGATION` slot ONLY when `row.tries == 0` (no try ever left) and the
/// stored slot still belongs to this act's call, so a new account sender can reserve it cleanly.
fn free_unsent_slot(view: &dyn View, row: &IntentRow) -> Batch {
    if row.tries > 0 {
        return Batch::new();
    }
    let Some(res) = row.reservation else {
        return Batch::new();
    };
    let key = super::rows::slot_key(res.obligation.id);
    let Some(stored) = view.get(&key) else {
        return Batch::new();
    };
    if super::rows::reservation_call(&stored) != Some(row.key.call) {
        return Batch::new();
    }
    Batch::new()
        .expect(key.clone(), Expected::Version(stored.version()))
        .delete(key)
}

/// Closes an unsent (`tries == 0`) intent after a sender authority refusal: clears any parked
/// `not_here` state, deletes its unsent `OBLIGATION` slot, releases a named metered `Intended`
/// lease if present, and otherwise closes via `refused_before_send` so its hold is returned.
fn refuse_unsent_on_sender_handoff(
    gate: &mut Gate,
    view: &dyn View,
    mut row: IntentRow,
    refusal: Refusal,
    times: Times,
    report: &mut EffectReport,
) -> Result<(), Refusal> {
    row.not_here_reported = false;
    row.not_here_since = None;
    let free = free_unsent_slot(view, &row);
    let meter = gate.read_metered(row.key.sent_under(), times)?;
    let lease = meter
        .as_ref()
        .filter(|m| {
            m.stage == crate::meter::Stage::Intended
                && row.hold == Some(m.admission.lease.hold)
                && crate::meter::named::exists(view, m.admission.lease.effect)
        })
        .map(|m| m.admission.lease.clone());
    if let Some(lease) = lease {
        let end = crate::host::named::End::BeforeBytes {
            why: refusal.word.to_string(),
        };
        crate::meter::named::finish_with(
            gate,
            &lease,
            &end,
            &core_pack_api::outside::named::Reported::default(),
            free,
            times,
        )?;
        report.refused.push(refusal);
    } else {
        refused_before_send(gate, row, TryAt::None, free, refusal, times, report)?;
    }
    Ok(())
}

pub(super) fn step(
    gate: &mut Gate,
    key: IntentKey,
    times: Times,
    report: &mut EffectReport,
) -> Result<(), Refusal> {
    let mut sent_now = false;
    for _ in 0..MOVES_PER_INTENT {
        let t = now(gate, times);
        if gate.may_act_now(t, None).is_err() {
            report.fenced.push(key);
            return Ok(());
        }
        let view = gate.store.snapshot();
        let mut row = read_intent(&view, &key)?
            .ok_or_else(|| Refusal::new(words::NO_SUCH_INTENT, "an open marker names no intent"))?;
        if row.key != key {
            return Err(Refusal::new(words::MANIFEST_MISMATCH, "wrong transport id"));
        }
        if row.state == IntentState::Unknown && row.ask.is_some() {
            report.waiting.push(key);
            return Ok(());
        }
        if row.not_here_reported && gate.ports.outside.contains_key(&row.port) {
            if row.state == IntentState::IntentWritten
                && row.tries == 0
                && core_run::read_work(&view, row.work).is_none()
            {
                if row.reservation.is_some() {
                    super::rows::check_dispatch(&view, &row)?;
                }
                if let Err(refusal) = super::check_sender(gate, &view, &row) {
                    if is_sender_refusal(&refusal) {
                        return refuse_unsent_on_sender_handoff(
                            gate, &view, row, refusal, t, report,
                        );
                    }
                    return Err(refusal);
                }
            }
            let parked = row.not_here_since.unwrap_or(row.written);
            let age = t.recording.0.saturating_sub(parked.0);
            // A reissued original only asks for a receipt, never another send.
            if row.reissued.is_none() && age > super::max_parked_age(gate, &view) {
                return stale_review(gate, row, age, t, report);
            }
            row.not_here_reported = false;
            row.not_here_since = None;
        }
        if row.state == IntentState::IntentWritten && row.reservation.is_some() {
            super::rows::check_dispatch(&view, &row)?;
        }
        if row.state != IntentState::Closed {
            let is_duplex = core_pack_api::outside::duplex::Frame::has_tag(&row.request);
            let is_named =
                !is_duplex && core_pack_api::outside::named::Frame::read(&row.request).is_ok();
            if is_duplex || is_named {
                if row.state == IntentState::IntentWritten {
                    if let Err(refusal) = super::check_sender(gate, &view, &row) {
                        if is_sender_refusal(&refusal) {
                            return refuse_unsent_on_sender_handoff(
                                gate, &view, row, refusal, t, report,
                            );
                        }
                        return Err(refusal);
                    }
                    if let Err(refusal) =
                        crate::switch::dispatches(gate, &view, row.hold, t.authority)
                    {
                        kept_back(&row, refusal, report);
                        return Ok(());
                    }
                }
                if is_duplex {
                    return super::duplex::launch(gate, row, t, report);
                }
                return named::launch(gate, row, t, report);
            }
        }
        let next = match row.state {
            IntentState::IntentWritten => match written(gate, row, t, &mut sent_now, report) {
                // GA-2 and RN-10: every commit before the send looks the act's Grants up again; a
                // Grant taken back since the call ends the intent before anything is sent.
                Err(refusal) if refusal.word == crate::words::POWER_ENDED => {
                    return power_ended(gate, key, refusal, t, report);
                }
                other => other?,
            },
            IntentState::Unknown => unknown(gate, row, t, report)?,
            // "Sent" and "failed" are never stored, and a closed intent's marker left with its outcome.
            IntentState::Sent | IntentState::Failed | IntentState::Closed => Next::Stop,
        };
        if let Next::Stop = next {
            return Ok(());
        }
    }
    Ok(())
}

/// The Gate's verdict for Run's claim of a send's try: none of the Grants the act ran under is held
/// as ended by this machine's fold (the commit door's rule for GA-2; a Grant the fold does not
/// know is the judgement's to have found).
fn grants_stand(gate: &Gate, under: &[Id]) -> bool {
    let part = &gate.folded.grant;
    under
        .iter()
        .map(|id| core_grant::GrantId(*id))
        .all(|grant| {
            let state = part
                .grant(&grant)
                .map(|(_, s)| s)
                .or_else(|| part.own_data_grant(&grant).map(|(_, s)| s));
            state != Some(core_grant::GrantState::Ended)
        })
}

/// The act's power ended before its send started: the open try is closed as Run says (a ready
/// try cancelled, a claimed one revoked at its start) and the intent is refused before the send.
fn power_ended(
    gate: &mut Gate,
    key: IntentKey,
    refusal: Refusal,
    times: Times,
    report: &mut EffectReport,
) -> Result<(), Refusal> {
    let view = gate.store.snapshot();
    let here = run_here(gate, times);
    let row = read_intent(&view, &key)?
        .ok_or_else(|| Refusal::new(words::NO_SUCH_INTENT, "no intent under this key"))?;
    let open = core_run::open_try_of(&view, row.work);
    let batch = match open {
        Some(tr) if tr.state() == TryState::Ready => core_run::cancel(&view, &here, row.work)?,
        Some(tr) if tr.state() == TryState::Claimed => match tr.holder() {
            Some(holder) => {
                match core_run::start(&view, &here, tr.reference(), &holder, false, None)? {
                    Started::Revoked(batch) => batch,
                    Started::Running(_) => Batch::new(),
                }
            }
            None => Batch::new(),
        },
        _ => Batch::new(),
    };
    refused_before_send(gate, row, TryAt::None, batch, refusal, times, report).map(|_| ())
}

/// The intent of a line whose book is switched stays as it is written: nothing leaves and nothing is given back,
/// until its book is opened here with the work adopted, or it is drained by proof.
fn kept_back(row: &IntentRow, refusal: Refusal, report: &mut EffectReport) -> Next {
    report.fenced.push(row.key);
    report.refused.push(refusal);
    Next::Stop
}

/// "Intent written": make, claim and start a try of the work, then send.
fn written(
    gate: &mut Gate,
    mut row: IntentRow,
    times: Times,
    sent_now: &mut bool,
    report: &mut EffectReport,
) -> Result<Next, Refusal> {
    let view = gate.store.snapshot();
    if core_run::read_work(&view, row.work).is_none()
        && row.tries == 0
        && let Err(refusal) = super::check_sender(gate, &view, &row)
    {
        if is_sender_refusal(&refusal) {
            refuse_unsent_on_sender_handoff(gate, &view, row, refusal, times, report)?;
            return Ok(Next::Stop);
        }
        return Err(refusal);
    }
    let Some(port) = gate.ports.outside.get(&row.port).cloned() else {
        return not_here(gate, row, times, report);
    };
    // The claim of the act that pays is in the store before its request leaves, on every way to a first send.
    match crate::meter::release(&view, &row)? {
        crate::meter::Release::Go => {}
        crate::meter::Release::Wait => {
            report.waiting.push(row.key);
            return Ok(Next::Stop);
        }
        crate::meter::Release::Refuse(refusal) => {
            let at = current_try(gate, &view, &row);
            return refused_before_send(gate, row, at, Batch::new(), refusal, times, report);
        }
    }
    let here = run_here(gate, times);
    // A line whose one book is switched sends nothing on a hold it already has. What was sent is still asked about
    // and its answer taken: the guard stands where a request would leave, never before a look-up or a lapse.
    let muted = crate::switch::dispatches(gate, &view, row.hold, times.authority).err();

    let Some(work) = core_run::read_work(&view, row.work) else {
        if let Some(refusal) = muted {
            return Ok(kept_back(&row, refusal, report));
        }
        if row.tries > 0 {
            // A travelling intent can arrive ahead of its work. No local
            // try is not proof that the remote send never started.
            return wait_for_proof(gate, row, times, report);
        }
        // The first move: the checks that need no try, then the work and its first try.
        if let Err(refusal) = broker::preflight(gate, &view, &broker::Leaving::of(&row)) {
            let extra = egress_decision_batch(
                gate,
                &view,
                &row,
                crate::meter::EgressOutcome::Denied,
                Some(refusal.word.clone()),
                times,
            )?;
            return refused_before_send(gate, row, TryAt::None, extra, refusal, times, report);
        }
        if row.idempotent_outside.is_none() {
            row.idempotent_outside = Some(declared_idempotent(gate, &row.verb));
        }
        // Card T12: who hears the outcome is frozen at the bind (`JournalFacts::told`); an intent a step of the Gate's
        // own journalled is frozen here, before any send.
        // A pack's port call froze its answer at the bind, also "no entry hears it" (its request names its operation).
        if row.told.is_none() && row.operation.is_none() {
            row.told = told_now(gate, &row.verb);
        }
        // The work, its first try claimed and "started", and the intent, in one commit (Run's
        // `enqueue_and_start`, g7-15); the commit door's look-up of the Grants is the GA-2 check.
        let hold = row.hold.and_then(|h| core_line::read_hold(&view, &h));
        let (open, batch) = core_run::enqueue_and_start(
            &view,
            &here,
            new_work(gate, &row),
            sender(gate),
            crate::tick::lease_ms(gate)?,
            true,
            hold.as_ref(),
        )?;
        drop(view);
        row.tries += 1;
        row.last_try_verified_not_there = false;
        let batch = batch.and(put_intent(gate, &row)?);
        match land(
            gate,
            &row,
            ReceiptEnd::IntentWritten,
            None,
            batch,
            Vec::new(),
            None,
            times,
        ) {
            Ok(receipt) => report.receipts.push(receipt),
            Err(refusal) if refusal.word == crate::words::POWER_ENDED => {
                // Nothing landed: no work, no try; the intent is refused before any send.
                row.tries -= 1;
                return refused_before_send(
                    gate,
                    row,
                    TryAt::None,
                    Batch::new(),
                    refusal,
                    times,
                    report,
                );
            }
            Err(refusal) => return Err(refusal),
        }
        return send_on_started(gate, row, open, port, times, sent_now, report, false);
    };

    // RN-13 and step 3, 1.14: only the executor's machine makes and runs tries of the work.
    if work.executor().is_none_or(|e| e.machine != here.machine) {
        report.fenced.push(row.key);
        return Ok(Next::Stop);
    }

    let Some(open) = work.open_try() else {
        if row.tries > 0 && is_metered(gate, &row) {
            return wait_for_proof(gate, row, times, report);
        }
        if let Some(refusal) = muted {
            return Ok(kept_back(&row, refusal, report));
        }
        if let Some(outcome @ (WorkOutcome::Cancelled | WorkOutcome::Done)) = work.outcome() {
            report.refused.push(Refusal::new(
                words::WORK_OVER,
                format!("the send's work ended as {outcome:?}; nothing is sent"),
            ));
            return Ok(Next::Stop);
        }
        let missed = core_run::ClosedAs::Ended(EndHow::Failed {
            cause: words::SEND_NOT_THERE,
        });
        let retry_proof = read_retry_proof(gate, &view, &row, &work);
        let latest_not_there = row.last_try_verified_not_there
            || work.latest().and_then(|t| t.closed_as.as_ref()) == Some(&missed)
            || retry_proof == Some(RetryBasis::NotThere);
        if gate.reconnected()
            && row.tries > 0
            && row.again_by.is_none()
            && !latest_not_there
            && !current_boot_idempotent_retry(gate, &view, &row, &work, retry_proof)
            && !can_repeat_after_restart(gate, &row)
        {
            GATE_LIFE.go(S::IntentWritten, M::CrashAfterIntent, S::Unknown)?;
            row.state = IntentState::Unknown;
            row.last_try_verified_not_there = false;
            return look_up(gate, row, TryAt::None, port, times, report, false);
        }
        if let Err(refusal) = super::check_sender(gate, &view, &row) {
            if is_sender_refusal(&refusal) {
                if row.tries == 0 {
                    let free = free_unsent_slot(&view, &row);
                    return refused_before_send(
                        gate,
                        row,
                        TryAt::None,
                        free,
                        refusal,
                        times,
                        report,
                    );
                }
                if latest_not_there {
                    return refused_before_send(
                        gate,
                        row,
                        TryAt::None,
                        Batch::new(),
                        refusal,
                        times,
                        report,
                    );
                }
                return refused_after_a_send(gate, row, Batch::new(), refusal, times, report);
            }
            return Err(refusal);
        }
        // The last try is closed and the intent is "intent written": a look-up said it is not
        // there, or the verb is idempotent, or the owner said "send again". A send may go again.
        if *sent_now {
            return Ok(Next::Stop);
        }
        if let Err(refusal) = broker::preflight(gate, &view, &broker::Leaving::of(&row)) {
            // A try before this one was sent, and only a look-up's "not there" says that nothing arrived.
            if row.tries > 0 && !latest_not_there {
                return refused_after_a_send(gate, row, Batch::new(), refusal, times, report);
            }
            return refused_before_send(
                gate,
                row,
                TryAt::None,
                Batch::new(),
                refusal,
                times,
                report,
            );
        }
        if row.ask.is_none() && core_run::executor_state(&work, here.now) == ExecutorState::Free {
            // The executor's own lease ran out while the intent waited (an ask): take it again
            // under the next fence number first.
            let (_, batch) =
                core_run::take_again(&view, &here, row.work, crate::tick::lease_ms(gate)?)?;
            report.receipts.push(land(
                gate,
                &row,
                ReceiptEnd::IntentWritten,
                None,
                batch,
                Vec::new(),
                None,
                times,
            )?);
            return Ok(Next::Again);
        }
        // TRIAL[gate-g7-1]: Run makes a next try of a kind that may not be taken again only for a person (RN-5); the Gate's own "may be sent" (not there; idempotent) names the act's starter.
        let (_, batch) = if let (Some(owner), Some(asked)) = (row.again_by, row.ask) {
            let (ask, _) = core_checkin::read_ask(&view, asked.ask)?;
            if ask.state != core_checkin::AskState::Spent
                || ask.act.held_act != row.key.id()
                || ask.act.effect != asked_effect(&row)
                || !ask
                    .settlement
                    .as_ref()
                    .is_some_and(|s| s.by.contains(&PersonId(owner)))
            {
                return Err(Refusal::new(
                    words::ASK_SETTLED_OTHERWISE,
                    "no matching spent go",
                ));
            }
            let basis = core_run::AfterUnknown::PersonAnswered {
                ask: asked.ask.0,
                owner,
            };
            core_run::next_try_after_unknown(
                &view,
                &here,
                row.work,
                basis,
                crate::tick::lease_ms(gate)?,
            )?
        } else {
            let asker = row.again_by.unwrap_or(row.actor.id);
            core_run::next_try(&view, &here, row.work, TryAsker::Person(asker))?
        };
        row.again_by = None;
        row.ask = None;
        let batch = batch
            .and(clear_retry_proof(&view, &row.key))
            .and(put_intent(gate, &row)?);
        report.receipts.push(land(
            gate,
            &row,
            ReceiptEnd::IntentWritten,
            None,
            batch,
            Vec::new(),
            None,
            times,
        )?);
        return Ok(Next::Again);
    };

    let tr = core_run::read_try(&view, open).ok_or_else(|| {
        Refusal::new(
            core_run::words::NO_SUCH_TRY,
            "the work's open try is not here",
        )
    })?;
    let ours = tr
        .holder()
        .is_some_and(|h| h.boot == gate.boot && h.machine == here.machine);
    match tr.state() {
        TryState::Ready => {
            if let Err(refusal) = super::check_sender(gate, &view, &row) {
                if is_sender_refusal(&refusal) {
                    let cancel = core_run::cancel(&view, &here, row.work)?;
                    if row.tries == 0 {
                        let extra = cancel.and(free_unsent_slot(&view, &row));
                        return refused_before_send(
                            gate,
                            row,
                            TryAt::None,
                            extra,
                            refusal,
                            times,
                            report,
                        );
                    }
                    if row.last_try_verified_not_there {
                        return refused_before_send(
                            gate,
                            row,
                            TryAt::None,
                            cancel,
                            refusal,
                            times,
                            report,
                        );
                    }
                    return refused_after_a_send(gate, row, cancel, refusal, times, report);
                }
                return Err(refusal);
            }
            if *sent_now {
                return Ok(Next::Stop);
            }
            if let Some(refusal) = muted {
                return Ok(kept_back(&row, refusal, report));
            }
            let hold = row.hold.and_then(|h| core_line::read_hold(&view, &h));
            // Run's claim under the Gate's verdict "the Grant stands" (RN-10: looked up live). A
            // claim Run refuses for a Grant that is gone leaves the try ready and ends the intent
            // as a power that ended does (`power_ended`), before anything is sent.
            let stands = grants_stand(gate, &row.under);
            let batch = core_run::claim_under_grant(
                &view,
                &here,
                open,
                sender(gate),
                crate::tick::lease_ms(gate)?,
                stands,
                hold.as_ref(),
            )
            .map_err(|r| {
                if r.word == core_run::words::GRANT_GONE {
                    Refusal::new(crate::words::POWER_ENDED, r.why)
                } else {
                    r
                }
            })?;
            report.receipts.push(land(
                gate,
                &row,
                ReceiptEnd::IntentWritten,
                None,
                batch,
                Vec::new(),
                None,
                times,
            )?);
            Ok(Next::Again)
        }
        TryState::Claimed if ours => {
            if let Err(refusal) = super::check_sender(gate, &view, &row) {
                if is_sender_refusal(&refusal) {
                    let hold = row.hold.and_then(|h| core_line::read_hold(&view, &h));
                    let revoke = match tr.holder() {
                        Some(holder) => match core_run::start(
                            &view,
                            &here,
                            tr.reference(),
                            &holder,
                            false,
                            hold.as_ref(),
                        )? {
                            Started::Revoked(batch) => batch,
                            Started::Running(_) => Batch::new(),
                        },
                        None => Batch::new(),
                    };
                    if row.tries == 0 {
                        let extra = revoke.and(free_unsent_slot(&view, &row));
                        return refused_before_send(
                            gate,
                            row,
                            TryAt::None,
                            extra,
                            refusal,
                            times,
                            report,
                        );
                    }
                    if row.last_try_verified_not_there {
                        return refused_before_send(
                            gate,
                            row,
                            TryAt::None,
                            revoke,
                            refusal,
                            times,
                            report,
                        );
                    }
                    return refused_after_a_send(gate, row, revoke, refusal, times, report);
                }
                return Err(refusal);
            }
            match muted {
                Some(refusal) => Ok(kept_back(&row, refusal, report)),
                None => start_and_send(gate, row, open, port, times, sent_now, report),
            }
        }
        TryState::Claimed | TryState::Running if !ours => {
            // An earlier process held it (RN-9): Run's lapse; a try that started with no end is
            // unconfirmed; one that never started has an unstarted replacement.
            let (_, batch) = core_run::recover_after_restart(&view, &here, gate.boot)
                .into_iter()
                .find(|(id, _)| *id == open)
                .map(|(_, r)| r)
                .unwrap_or_else(|| {
                    Err(Refusal::new(
                        core_run::words::NO_SUCH_TRY,
                        "the try of an earlier boot was not found",
                    ))
                })?;
            report.receipts.push(land(
                gate,
                &row,
                ReceiptEnd::IntentWritten,
                None,
                batch,
                Vec::new(),
                None,
                times,
            )?);
            Ok(Next::Again)
        }
        TryState::Running
            if gate
                .send_fence
                .beside
                .get(&row.key.sent_under())
                .is_some_and(|p| p.invalid(&port)) =>
        {
            send_on_started(gate, row, open, port, times, sent_now, report, true)
        }
        // This process's send that its port runs beside the loop: while the far side has not answered the try is
        // live whatever its lease says and nothing is sent again; its answer is taken as the answer of that send.
        TryState::Running if port.beside(row.key.sent_under()) == Beside::Open => {
            report.waiting.push(row.key);
            Ok(Next::Stop)
        }
        TryState::Running if port.beside(row.key.sent_under()) == Beside::Answered => {
            send_on_started(gate, row, open, port, times, sent_now, report, true)
        }
        TryState::Running => {
            // This process's send whose outcome was not recorded (its outcome commit was refused).
            // A live try is left alone; once its lease is over Run marks it unconfirmed.
            if tr.lease_end().is_some_and(|end| end <= here.now) {
                let (_, batch) = core_run::lease_over(&view, &here, open)?;
                report.receipts.push(land(
                    gate,
                    &row,
                    ReceiptEnd::IntentWritten,
                    None,
                    batch,
                    Vec::new(),
                    None,
                    times,
                )?);
                Ok(Next::Again)
            } else {
                report.waiting.push(row.key);
                Ok(Next::Stop)
            }
        }
        TryState::Unconfirmed => {
            // "Intent written, found with no outcome and no live try (a crash after the intent)":
            // nothing is written; it cannot be told from a send that left.
            GATE_LIFE.go(S::IntentWritten, M::CrashAfterIntent, S::Unknown)?;
            row.state = IntentState::Unknown;
            row.last_try_verified_not_there = false;
            look_up(
                gate,
                row,
                TryAt::Unconfirmed(open),
                port,
                times,
                report,
                false,
            )
        }
        other => {
            report.refused.push(Refusal::new(
                words::TRY_NOT_SENDABLE,
                format!("the send's try is {other:?}; nothing is sent"),
            ));
            Ok(Next::Stop)
        }
    }
}

// TRIAL[gate-g7-15]: mended for a first send by Run's `enqueue_and_start` (one commit before the send, one after); a ready next try still costs a claim and a start.
fn new_work(gate: &Gate, row: &IntentRow) -> core_run::NewWork {
    // A fill's sender works under the paying act (or try), not a new bill for the fill.
    let view = gate.store.snapshot();
    let act = row
        .hold
        .filter(|h| crate::meter::metered_hold(&view, h))
        .and_then(|h| core_line::read_hold(&view, &h))
        .map_or(row.key.call.0, |h| h.held_for);
    core_run::NewWork {
        work: row.work,
        // The page's default, "Effect-tasks keep manual takeover": Run never makes a next try of a
        // send by itself; every next send is the Gate's decision under GA-5.
        kind: core_run::WorkKind::new(KIND_SEND_WORK),
        place: row.place,
        paid: row.hold.is_some(),
        named: [MachineId(gate.machine)].into_iter().collect(),
        root: None,
        started_under: core_run::StartedUnder {
            act,
            grant: row.under.first().copied(),
        },
        parent: None,
    }
}

/// The start (its own commit: "started" before the work exists), the fence check, the send.
fn start_and_send(
    gate: &mut Gate,
    mut row: IntentRow,
    open: TryId,
    port: Port,
    times: Times,
    sent_now: &mut bool,
    report: &mut EffectReport,
) -> Result<Next, Refusal> {
    let view = gate.store.snapshot();
    let here = run_here(gate, times);
    let tr = core_run::read_try(&view, open)
        .ok_or_else(|| Refusal::new(core_run::words::NO_SUCH_TRY, "the claimed try is not here"))?;
    let holder = tr.holder().ok_or_else(|| {
        Refusal::new(
            core_run::words::NOT_THE_HOLDER,
            "a claimed try names no holder",
        )
    })?;
    let hold = row.hold.and_then(|h| core_line::read_hold(&view, &h));
    let batch = match core_run::start(&view, &here, tr.reference(), &holder, true, hold.as_ref())? {
        Started::Running(batch) => batch,
        Started::Revoked(batch) => {
            let refusal = Refusal::new(
                core_run::words::GRANT_GONE,
                "the Grant the act ran under is gone",
            );
            return refused_before_send(gate, row, TryAt::None, batch, refusal, times, report);
        }
    };
    let was_verified_not_there = row.last_try_verified_not_there;
    row.tries += 1;
    row.last_try_verified_not_there = false;
    let batch = batch.and(put_intent(gate, &row)?);
    match land(
        gate,
        &row,
        ReceiptEnd::IntentWritten,
        None,
        batch,
        Vec::new(),
        None,
        times,
    ) {
        Ok(receipt) => report.receipts.push(receipt),
        Err(refusal) if refusal.word == crate::words::POWER_ENDED => {
            // GA-2 and RN-10 at the start: the Grant was taken back since the call. The try is
            // closed as revoked and nothing is sent.
            row.tries -= 1;
            row.last_try_verified_not_there = was_verified_not_there;
            let view = gate.store.snapshot();
            let Started::Revoked(batch) =
                core_run::start(&view, &here, tr.reference(), &holder, false, hold.as_ref())?
            else {
                return Err(refusal);
            };
            return refused_before_send(gate, row, TryAt::None, batch, refusal, times, report);
        }
        Err(refusal) => return Err(refusal),
    }

    send_on_started(gate, row, open, port, times, sent_now, report, false)
}

/// The send of a try that is "started" here: the fence check, the send through the broker, its
/// outcome recorded. A port that runs the send beside the loop says "it left" (`OutsidePort::send_beside`): the
/// try stays running, and this is called again with `left` once the port says the answer is here. Then nothing
/// leaves: the checks before a send are not made again, and the answer is recorded as the send's.
#[allow(clippy::too_many_arguments)]
fn send_on_started(
    gate: &mut Gate,
    row: IntentRow,
    open: TryId,
    port: Port,
    times: Times,
    sent_now: &mut bool,
    report: &mut EffectReport,
    left: bool,
) -> Result<Next, Refusal> {
    // RN-13: right before the send, on this machine's newest copy of the rows and its clock.
    // CHOICE[C50]: one machine executes the work; the fence of the try is checked before every effect outside the vault.
    let times = now(gate, times);
    let view = gate.store.snapshot();
    let tr = core_run::read_try(&view, open)
        .ok_or_else(|| Refusal::new(core_run::words::NO_SUCH_TRY, "the started try is not here"))?;
    let holder = tr.holder().ok_or_else(|| {
        Refusal::new(
            core_run::words::NOT_THE_HOLDER,
            "a started try names no holder",
        )
    })?;
    let mut row = row;
    if !left && let Err(refusal) = gate.may_act_now(times, Some(tr.reference())) {
        report.fenced.push(row.key);
        report.refused.push(refusal);
        return Ok(Next::Stop);
    }
    let at = TryAt::Running {
        at: tr.reference(),
        holder,
    };
    if !left && let Err(refusal) = super::check_sender(gate, &view, &row) {
        if is_sender_refusal(&refusal) {
            return refused_before_send(gate, row, at, Batch::new(), refusal, times, report);
        }
        return Err(refusal);
    }
    // The envelope a send to people was admitted with is compared again here, right before the request leaves:
    // a send whose outgoing row another act wrote since, or whose account differs, is not sent under the earlier approval. Its intent ends
    // failed with the word of its own, and that outcome is told to the pack like every final outcome.
    if !left
        && let Some(Err(refusal)) = row.bound.as_ref().map(|bound| {
            bound.still_holds_for(&view, &row.request, &row.key.call, row.bound_call.as_ref())
        })
    {
        return refused_before_send(gate, row, at, Batch::new(), refusal, times, report);
    }
    // The design's rule "an erase leaves nothing" (chapter 3, 1.5): a request made from a row erased or redacted
    // since it was served does not leave, whatever family carries the intent; it ends as the erase's sweep ends it.
    if !left
        && row
            .read
            .iter()
            .any(|(key, served)| !crate::call::read_stands(&view, key, served))
    {
        let refusal = Refusal::new(
            words::ENVELOPE_CHANGED,
            "a row the request was made from was erased or redacted since it was served; nothing is sent",
        );
        return refused_before_send(gate, row, at, Batch::new(), refusal, times, report);
    }
    // MW-1: an awaited send has one wait, from the commit that journalled it (`gate.awaited_send_wait_ms`): none
    // starts at or past its end, and the port is handed the time left to give a request in flight up at it.
    // Need MW-16: a send whose caller stated a later deadline (`PortCall::until`) is waited for to that deadline,
    // so the Setting's wait does not give up a pass that is still inside the deadline it was told with.
    if !left
        && let Err((refusal, decision)) =
            crate::meter::before_send_checked(gate, &view, &row, times)
    {
        let extra = match decision {
            Some(dec) => {
                let read = gate.read_state(times);
                crate::meter::decision::record_batch(gate, &read, dec)?
            }
            None => egress_decision_batch(
                gate,
                &view,
                &row,
                crate::meter::EgressOutcome::Denied,
                Some(refusal.word.clone()),
                times,
            )?,
        };
        return refused_before_send(gate, row, at, extra, refusal, times, report);
    }
    let awaited = awaited_since(&view, &row.key);
    let mut within_ms = None;
    if let Some(since) = awaited {
        let end = since.saturating_add(crate::tables::awaited_send_wait_ms(
            &view,
            &gate.tables.keys,
        ));
        let end = row.until.map_or(end, |until| end.max(until.0));
        let now = times.authority.0.max(times.recording.0);
        if now >= end && !left {
            let refusal = Refusal::new(
                words::SEND_PAST_DEADLINE,
                "the awaited send's wait ran out before it left; nothing is sent",
            );
            return refused_before_send(gate, row, at, Batch::new(), refusal, times, report);
        }
        within_ms = Some(end.saturating_sub(now));
    }
    *sent_now = true;
    report.sends += usize::from(!left);
    if port.observes_vault() {
        port.observe_vault(&gate.read_state(times));
    }
    let leaving = broker::Leaving {
        within_ms,
        leaves_at: (!left).then_some(times.authority),
        ..broker::Leaving::of(&row)
    };
    // Never mint again to collect a deferred answer, even after a term change.
    let slot = leaving.sent_under;
    let pending = if left {
        gate.send_fence
            .beside
            .remove(&slot)
            .ok_or_else(super::stale_epoch)
    } else {
        broker::intent_permit(gate, &row, times, within_ms, Some(&tr)).map(PendingSend::Worker)
    };
    let sent = pending.and_then(|pending| {
        let permit = match pending {
            PendingSend::Worker(p) => p,
            PendingSend::Receipt(binding, source) => {
                if !Arc::ptr_eq(&source, &port)
                    || binding.slot != slot
                    || binding.attempt != row.tries
                    || binding.executor_epoch != tr.reference().fence
                    || binding.request != row.request_digest
                {
                    return Err(super::stale_epoch());
                }
                return broker::take_receipt(gate, &view, &leaving, port.as_ref()).map(Some);
            }
        };
        if left {
            permit.refresh_write_window(gate, Some(times.authority));
        }
        let sent = permit.dispatch(|| broker::send_beside(gate, &view, &leaving, port.as_ref()))?;
        if !permit.in_flight_valid() {
            return Err(super::stale_epoch());
        }
        match &sent {
            Ok(None) => {
                let pending = PendingSend::from_dispatch(permit, &port, &row);
                gate.send_fence.beside.insert(slot, pending);
            }
            Ok(Some(s)) => broker::result(&permit, Ok(s)),
            Err(r) if !left => broker::result(&permit, Err(r)),
            Err(_) => permit.finish(super::ReservationEnd::StartedUnknown),
        }
        sent
    });
    // A login the issuer ended at this send's renewal is ended in custody now, before anything else is tried.
    if let Err(refusal) = super::renewal::settle(gate, times) {
        report.refused.push(refusal);
    }
    let sent = match sent {
        Ok(Some(sent)) => sent,
        // The port runs the send beside the loop: it left, the try stays running, and its answer is taken at a later tick.
        Ok(None) => {
            report.waiting.push(row.key);
            return Ok(Next::Stop);
        }
        // The request left at an earlier tick and its answer cannot be taken now: nobody can tell.
        Err(refusal) if left || refusal.word == words::SENDER_EPOCH_STALE => {
            report.refused.push(refusal);
            GATE_LIFE.go(S::IntentWritten, M::Send, S::Unknown)?;
            row.state = IntentState::Unknown;
            row.last_try_verified_not_there = false;
            return look_up(gate, row, at, port, times, report, true);
        }
        Err(refusal) => {
            let extra = egress_decision_batch(
                gate,
                &view,
                &row,
                crate::meter::EgressOutcome::Denied,
                Some(refusal.word.clone()),
                times,
            )?;
            return refused_before_send(gate, row, at, extra, refusal, times, report);
        }
    };
    row.used = sent.used.or(row.used);
    let was_withheld = sent.withheld.is_some();
    // An answer Secret withheld: the effect is recorded by the far side's status alone, and the refusal is told.
    report.refused.extend(sent.withheld);
    // MW-1: the far side's whole answer, of any status, is the outcome of an awaited send: its asker reads it.
    let outcome = if awaited.is_some()
        && matches!(&sent.outcome, SendOutcome::Sent { answer } if core_pack_api::FarAnswer::read(answer).is_some())
    {
        sent.outcome
    } else {
        far_sides_word(sent.outcome)
    };
    match outcome {
        SendOutcome::Sent { answer } => {
            GATE_LIFE.go(S::IntentWritten, M::Send, S::Sent)?;
            GATE_LIFE.go(S::Sent, M::RecordOutcome, S::Closed)?;
            let is_err = was_withheld
                || core_pack_api::FarAnswer::read(&answer).is_some_and(|far| far.status >= 400);
            let dec_outcome = if is_err {
                crate::meter::EgressOutcome::Error
            } else {
                crate::meter::EgressOutcome::Admitted
            };
            let dec_word = is_err.then_some(words::SEND_FAILED);
            let extra = egress_decision_batch(gate, &view, &row, dec_outcome, dec_word, times)?;
            let sent_out = IntentOutcome::Sent { answer };
            let receipt = record(gate, row, at, sent_out, extra, Vec::new(), times, report)?;
            report.receipts.push(receipt);
            Ok(Next::Stop)
        }
        SendOutcome::Failed { why } => {
            GATE_LIFE.go(S::IntentWritten, M::Send, S::Failed)?;
            GATE_LIFE.go(S::Failed, M::RecordOutcome, S::Closed)?;
            let extra = egress_decision_batch(
                gate,
                &view,
                &row,
                crate::meter::EgressOutcome::Error,
                Some(words::SEND_FAILED),
                times,
            )?;
            let outcome = IntentOutcome::Failed {
                word: words::SEND_FAILED,
                why,
                before_send: false,
            };
            let receipt = record(gate, row, at, outcome, extra, Vec::new(), times, report)?;
            report.receipts.push(receipt);
            Ok(Next::Stop)
        }
        SendOutcome::Unknown => {
            GATE_LIFE.go(S::IntentWritten, M::Send, S::Unknown)?;
            row.state = IntentState::Unknown;
            row.last_try_verified_not_there = false;
            look_up(gate, row, at, port, times, report, false)
        }
    }
}

/// MW-1: when an act is kept waiting on the intent `key` as its awaited send, the moment the commit that journalled
/// it landed (the waiting row's stamp), in ms.
fn awaited_since(view: &dyn View, key: &IntentKey) -> Option<u64> {
    view.get(&crate::call::waiting_key(&key.awaited()))
        .map(|row| row.stamp.when.0)
}

// CHOICE[far-answer-status]: for an effect, the far side's status says whether it took the request; the port only carries the answer.
/// What the far side said of an effect, when its answer is in the contract's form (`core_pack_api::FarAnswer`): a
/// status of the 2xx class is "taken"; one of the 4xx class is "it did not happen"; with any other nobody can tell,
/// so the send is looked up and never sent again blindly (GA-5). Bytes that are not that form are no success either:
/// the request left and nobody can read what the far side said, so it is unknown.
/// A read outside is not read this way: its body gets the answer whatever the status.
fn far_sides_word(outcome: SendOutcome) -> SendOutcome {
    let SendOutcome::Sent { answer } = outcome else {
        return outcome;
    };
    match core_pack_api::FarAnswer::read(&answer).map(|far| far.status) {
        Some(200..=299) => SendOutcome::Sent { answer },
        // An answer that is not the contract's form says nothing the Gate can read: it is no success. The request
        // left, so it is not failed either: unknown.
        None => SendOutcome::Unknown,
        Some(404) => SendOutcome::Unknown,
        Some(status @ 400..=499) => SendOutcome::Failed {
            why: format!("the far side answered with status {status}"),
        },
        Some(_) => SendOutcome::Unknown,
    }
}

/// "Unknown" as stored: an ask about it is open, or a look-up is still owed.
fn unknown(
    gate: &mut Gate,
    row: IntentRow,
    times: Times,
    report: &mut EffectReport,
) -> Result<Next, Refusal> {
    let Some(port) = gate.ports.outside.get(&row.port).cloned() else {
        return not_here(gate, row, times, report);
    };
    let view = gate.store.snapshot();
    let at = current_try(gate, &view, &row);
    look_up(gate, row, at, port, times, report, false)
}

fn verified_negative(row: &IntentRow, found: &LookUp, epoch: u64) -> bool {
    !row.never_sent_again
        && row.look_up == Some(true)
        && matches!(
            found,
            LookUp::VerifiedNotThere { operation, sender_epoch, late_arrival_excluded: true }
                if row.operation.as_ref() == Some(operation) && *sender_epoch == epoch
        )
}

fn lookup_verdict(
    gate: &mut Gate,
    row: &mut IntentRow,
    port: Port,
    times: Times,
    report: &mut EffectReport,
) -> LookUp {
    // Card T12: an operation declares whether the far side can be asked what became of a request, and the intent
    // froze that word at the bind. One that declares no look-up is not asked: nobody can tell. A request of the
    // Gate's own names no operation and is looked up as before.
    if row.look_up == Some(false) {
        LookUp::CannotTell
    } else {
        report.look_ups += 1;
        // The port is handed the look-up's own request when the pack shaped one, else the send's wire request again,
        // the login placed. A look-up the route or the login refuses now cannot be made: nobody can tell.
        let view = gate.store.snapshot();
        // A handoff forbids another send by the old sender, not asking for
        // proof. Bind the lookup to the current epoch. Negative evidence and
        // retries still require check_sender against the original reservation.
        let account = super::rows::account_of(row);
        let looked = super::account_sender(&view, account).and_then(|sender| {
            let permit = gate.send_permit(
                row.key.sent_under(),
                row.tries,
                row.request_digest,
                sender.epoch,
                times,
                None,
                None,
            )?;
            let res = permit.dispatch(|| {
                broker::look_up(gate, &view, &broker::Leaving::of(row), port.as_ref())
            });
            match res {
                Ok(Ok(looked)) => {
                    permit.finish(super::ReservationEnd::Definitive);
                    Ok(looked)
                }
                Ok(Err(r)) => {
                    permit.finish(super::ReservationEnd::ProvedBeforeSend);
                    Err(r)
                }
                Err(r) => {
                    permit.finish(super::ReservationEnd::ProvedBeforeSend);
                    Err(r)
                }
            }
        });
        // What the look-up's own renewal learned (a login the issuer ended, a value it replaced) is settled as
        // after a send: else it waits in memory for the next send, or is lost at a close.
        if let Err(refusal) = super::renewal::settle(gate, times) {
            report.refused.push(refusal);
        }
        match looked {
            Ok(looked) => {
                row.used = looked.used.or(row.used.take());
                report.refused.extend(looked.withheld);
                match looked.found {
                    // As for a send: bytes that are not the contract's form say nothing the Gate can read.
                    LookUp::Sent { answer }
                        if core_pack_api::FarAnswer::read(&answer).is_none() =>
                    {
                        LookUp::CannotTell
                    }
                    LookUp::Answered { answer } | LookUp::Sent { answer }
                        if core_pack_api::FarAnswer::read(&answer)
                            .is_some_and(|a| a.status == 404) =>
                    {
                        LookUp::NotThere
                    }
                    LookUp::Answered { answer } => read_by_the_sender(gate, &row, &answer),
                    found => found,
                }
            }
            Err(refusal) => {
                report.refused.push(refusal);
                LookUp::CannotTell
            }
        }
    }
}

/// "Unknown, and the effect is a send: look it up", then "cannot tell: send again; or ask".
fn look_up(
    gate: &mut Gate,
    mut row: IntentRow,
    at: TryAt,
    port: Port,
    times: Times,
    report: &mut EffectReport,
    quarantined: bool,
) -> Result<Next, Refusal> {
    if let Some(hold) = &row.hold {
        // Line's row "held, the outcome is not known: (nothing)": the hold stays (LN-5).
        let view = gate.store.snapshot();
        if let Err(refusal) = core_line::on_unknown_outcome(&view, hold) {
            report.refused.push(refusal);
        }
    }
    let found = lookup_verdict(gate, &mut row, port, times, report);
    if row.reissued.is_some() && !matches!(found, LookUp::Sent { .. }) {
        report.waiting.push(row.key);
        return Ok(Next::Stop);
    }
    if !matches!(found, LookUp::Sent { .. }) && is_metered(gate, &row) {
        return wait_for_proof(gate, row, times, report);
    }
    match found {
        LookUp::Sent { answer } => {
            GATE_LIFE.go(S::Unknown, M::LookUp, S::Sent)?;
            GATE_LIFE.go(S::Sent, M::RecordOutcome, S::Closed)?;
            let receipt = record(
                gate,
                row,
                at,
                IntentOutcome::Sent { answer },
                Batch::new(),
                Vec::new(),
                times,
                report,
            )?;
            report.receipts.push(receipt);
            Ok(Next::Stop)
        }
        ref negative
            if super::check_sender(gate, &gate.store.snapshot(), &row)
                .ok()
                .is_some_and(|epoch| verified_negative(&row, negative, epoch)) =>
        {
            GATE_LIFE.go(S::Unknown, M::LookUp, S::IntentWritten)?;
            let view = gate.store.snapshot();
            let batch = close_try(
                &view,
                &run_here(gate, times),
                at,
                EndHow::Failed {
                    cause: words::SEND_NOT_THERE,
                },
            )?;
            let proof = if matches!(at, TryAt::None) {
                put_retry_proof(gate, &view, &row, RetryBasis::NotThere)
            } else {
                clear_retry_proof(&view, &row.key)
            };
            row.state = IntentState::IntentWritten;
            row.last_try_verified_not_there = true;
            let batch = batch.and(proof).and(put_intent(gate, &row)?);
            report.receipts.push(land(
                gate,
                &row,
                ReceiptEnd::IntentWritten,
                Some(words::SEND_NOT_THERE),
                batch,
                Vec::new(),
                None,
                times,
            )?);
            Ok(Next::Again)
        }
        // An answer nobody read (it was read above, by the sender's body) says nothing.
        LookUp::CannotTell
        | LookUp::NotThere
        | LookUp::VerifiedNotThere { .. }
        | LookUp::Answered { .. } => {
            GATE_LIFE.go(S::Unknown, M::LookUp, S::Unknown)?;
            let view = gate.store.snapshot();
            let here = run_here(gate, times);
            // Need BROWSER-N6: an operation declared never sent again is offered to nobody for a second send. The
            // intent closes NOT CONFIRMED now (its hold stays held, LN-5; its pack is told so), a running try ends
            // as for an unknown send, and an unconfirmed one stays so: nothing leaves again.
            if row.never_sent_again {
                GATE_LIFE.go(S::Unknown, M::RecordOutcome, S::Closed)?;
                let close = match at {
                    TryAt::Running { .. } => close_try(
                        &view,
                        &here,
                        at,
                        EndHow::Failed {
                            cause: words::SEND_OUTCOME_UNKNOWN,
                        },
                    )?,
                    _ => Batch::new(),
                };
                let receipt = record(
                    gate,
                    row,
                    TryAt::None,
                    IntentOutcome::NotConfirmed,
                    close,
                    Vec::new(),
                    times,
                    report,
                )?;
                report.receipts.push(receipt);
                return Ok(Next::Stop);
            }
            // CHOICE[C75]: the pack declares which of its acts may be sent again without repeating their effect.
            let missing_work = row.tries > 0 && core_run::read_work(&view, row.work).is_none();
            let can_repeat = if gate.reconnected() && !matches!(at, TryAt::Running { .. }) {
                can_repeat_after_restart(gate, &row)
            } else {
                idempotent(gate, &row)
            };
            if !quarantined
                && !missing_work
                && can_repeat
                && super::check_sender(gate, &view, &row).is_ok()
            {
                // "A verb declared idempotent is sent again", under the same id.
                GATE_LIFE.go(S::Unknown, M::SendAgainOrAsk, S::IntentWritten)?;
                // TRIAL[gate-g7-2]: RN-4 blocks a next try after an unconfirmed one until a receipt or an Owner's write-off; GA-5 sends an idempotent verb again, so the look-up's "cannot tell" closes the try as Run's "check".
                let batch = close_try(
                    &view,
                    &here,
                    at,
                    EndHow::Failed {
                        cause: words::SEND_OUTCOME_UNKNOWN,
                    },
                )?;
                let proof = if matches!(at, TryAt::Running { .. }) {
                    put_retry_proof(gate, &view, &row, RetryBasis::IdempotentInBoot)
                } else {
                    clear_retry_proof(&view, &row.key)
                };
                row.state = IntentState::IntentWritten;
                row.last_try_verified_not_there = false;
                let batch = batch.and(proof).and(put_intent(gate, &row)?);
                report.receipts.push(land(
                    gate,
                    &row,
                    ReceiptEnd::IntentWritten,
                    Some(words::SEND_OUTCOME_UNKNOWN),
                    batch,
                    Vec::new(),
                    None,
                    times,
                )?);
                return Ok(Next::Again);
            }
            // The Gate opens one Check-in to the Owner for this unknown send.
            // TRIAL[gate-g7-6]: GATE_LIFE has no row for "the ask is open, the intent waits"; the open rides on the row "look it up: cannot tell", whose end is "unknown".
            let (ask, batch) = open_ask(gate, &view, &row, times)?;
            // A try of this process ends now, its outcome unknown; an unconfirmed one stays so (RN-4).
            // TRIAL[gate-g7-16]: Run's `WorkOutcome` has no "unknown"; the try ends as failed with the cause `gate.send_outcome_unknown`, and that row travels.
            let close = match at {
                TryAt::Running { .. } => close_try(
                    &view,
                    &here,
                    at,
                    EndHow::Failed {
                        cause: words::SEND_OUTCOME_UNKNOWN,
                    },
                )?,
                _ => Batch::new(),
            };
            row.state = IntentState::Unknown;
            row.last_try_verified_not_there = false;
            row.ask = Some(ask);
            let batch = batch
                .and(close)
                .and(clear_retry_proof(&view, &row.key))
                .and(put_intent(gate, &row)?);
            report.receipts.push(land(
                gate,
                &row,
                ReceiptEnd::Held,
                Some(words::SEND_OUTCOME_UNKNOWN),
                batch,
                Vec::new(),
                None,
                times,
            )?);
            Ok(Next::Stop)
        }
    }
}

/// What the far side's answer to a look-up's own request says, read by the body of the pack that sent: the body
/// of the pin frozen on the intent (`sent_by`), in its pure entry `read_look_up`. A body runs only where its pack
/// runs (PK-4, as for a hook): with the pack switched off, removed or not active on this machine, with no body of
/// that pin here, or with bytes that are not the contract's form, nobody can tell. The same holds for a port that
/// says `Answered` of a request that carries no look-up frame: the pack shaped no question, so it reads no answer.
fn read_by_the_sender(gate: &Gate, row: &IntentRow, answer: &[u8]) -> LookUp {
    let shaped = core_pack_api::RequestFrame::read(&row.request)
        .is_some_and(|frame| frame.look_up.is_some());
    let body = row
        .sent_by
        .as_ref()
        .filter(|pin| shaped && gate.verbs.runs_here(&pin.name))
        .and_then(|pin| gate.bodies.iter().find(|body| body.pin() == *pin));
    let (Some(body), Some(operation), Some(far)) =
        (body, &row.operation, core_pack_api::FarAnswer::read(answer))
    else {
        return LookUp::CannotTell;
    };
    match body.read_look_up(operation, &far) {
        core_pack_api::LookUpVerdict::Taken(stands) => LookUp::Sent {
            answer: stands.encode(),
        },
        core_pack_api::LookUpVerdict::NotThere => LookUp::NotThere,
        core_pack_api::LookUpVerdict::CannotTell => LookUp::CannotTell,
    }
}

fn asked_effect(row: &IntentRow) -> Id {
    if row.ask_round == 0 {
        Id::of(
            PURPOSE_ASKED_EFFECT,
            &[&row.request_digest.to_stored(), &row.tries.to_be_bytes()],
        )
    } else {
        Id::of(
            PURPOSE_ASKED_EFFECT,
            &[
                &row.request_digest.to_stored(),
                &row.tries.to_be_bytes(),
                &row.ask_round.to_be_bytes(),
            ],
        )
    }
}

/// The ask about one unknown send: to the Owners, by hand, no wait that runs out, held on silence.
fn open_ask(
    gate: &Gate,
    view: &dyn View,
    row: &IntentRow,
    times: Times,
) -> Result<(AskRef, Batch), Refusal> {
    let effect = asked_effect(row);
    let act = Act {
        held_act: row.key.id(),
        effect,
        class: classes::OUTBOUND_SEND,
        reaches: BTreeSet::new(),
        undo: core_checkin::Undo::OneWayOnceSent,
        reach: Reach::At(row.place),
        place: row.place,
        reads_only: false,
        own_data: None,
        owner_own: None,
        statutory_request: false,
    };
    let originating = row
        .actor
        .person_id()
        .filter(|id| gate.folded.people.is_in(&PersonId(*id)))
        .or_else(|| {
            row.for_whom
                .person_id()
                .filter(|id| gate.folded.people.is_in(&PersonId(*id)))
        })
        .or_else(|| row.actor.person_id())
        .or_else(|| row.for_whom.person_id())
        .or(row.again_by)
        .map(|id| {
            let person = PersonId(id);
            let kind = gate
                .folded
                .people
                .kind(&person)
                .unwrap_or(PersonKind::Agent);
            (person, kind)
        });
    let owners: Vec<PersonId> = gate.folded.owners().to_vec();
    let (person, kind, to, ladder) =
        crate::budget::owner_or_ladder_ask(originating, gate.machine, owners);
    let pack = (row.actor.kind == core_decls::grant::HolderKind::Pack).then_some(row.actor.id);
    let plan = AskPlan {
        to,
        proof: ProofWanted {
            answer: Some([ProofKind::ConfirmByHand].into_iter().collect()),
            quorum: None,
            window_ms: None,
        },
        silence: Silence::Hold,
        mode: Mode::AlwaysAsk,
        bypassed_by: Vec::new(),
    };
    let asker = Asker {
        person,
        kind,
        lineage: BTreeSet::new(),
        run: Some(row.work.0),
        fork: None,
        pack,
        slot: None,
        longer_wait_ms: None,
        cutoff: None,
    };
    // TRIAL[gate-g7-19]: no wait runs out on the Owners' rung, so an ask nobody answers keeps the intent unknown, its hold held and its marker read at every tick, for ever.
    let (ask, batch) = core_checkin::open(
        view,
        &plan,
        &act,
        &asker,
        ladder,
        &checkin_here(gate, times),
    )?;
    Ok((
        AskRef {
            ask: ask.id,
            act: act.held_act,
            effect,
        },
        batch,
    ))
}

fn stale_review(
    gate: &mut Gate,
    mut row: IntentRow,
    age: u64,
    times: Times,
    report: &mut EffectReport,
) -> Result<(), Refusal> {
    let view = gate.store.snapshot();
    if row.state == IntentState::IntentWritten {
        GATE_LIFE.go(S::IntentWritten, M::CrashAfterIntent, S::Unknown)?;
    }
    let (ask, batch) = open_ask(gate, &view, &row, times)?;
    row.state = IntentState::Unknown;
    row.last_try_verified_not_there = false;
    row.ask = Some(ask);
    report.refused.push(Refusal::new(
        words::STALE_NOT_HERE_REVIEW,
        format!(
            "{} returned after {age} ms; review request {}",
            row.port, row.key.number
        ),
    ));
    let batch = batch.and(put_intent(gate, &row)?);
    report.receipts.push(land(
        gate,
        &row,
        ReceiptEnd::Held,
        Some(words::STALE_NOT_HERE_REVIEW),
        batch,
        Vec::new(),
        None,
        times,
    )?);
    Ok(())
}

/// The port is not filled on this machine: the intent is left as it is, reported once.
fn not_here(
    gate: &mut Gate,
    mut row: IntentRow,
    times: Times,
    report: &mut EffectReport,
) -> Result<Next, Refusal> {
    report.not_here.push(row.key);
    if row.not_here_reported {
        return Ok(Next::Stop);
    }
    row.not_here_reported = true;
    row.not_here_since = Some(times.recording);
    let batch = put_intent(gate, &row)?;
    report.receipts.push(land(
        gate,
        &row,
        ReceiptEnd::IntentWritten,
        Some(crate::words::NOT_AVAILABLE_HERE),
        batch,
        Vec::new(),
        None,
        times,
    )?);
    Ok(Next::Stop)
}

/// Refused before it was sent (the route, the secret, the Grant at the start): nothing left.
pub(super) fn refused_before_send(
    gate: &mut Gate,
    row: IntentRow,
    at: TryAt,
    extra: Batch,
    refusal: Refusal,
    times: Times,
    report: &mut EffectReport,
) -> Result<Next, Refusal> {
    GATE_LIFE.go(S::IntentWritten, M::Send, S::Failed)?;
    GATE_LIFE.go(S::Failed, M::RecordOutcome, S::Closed)?;
    let outcome = IntentOutcome::Failed {
        word: refusal.word.clone(),
        why: refusal.why.clone(),
        before_send: true,
    };
    report.refused.push(refusal);
    let receipt = record(gate, row, at, outcome, extra, Vec::new(), times, report)?;
    report.receipts.push(receipt);
    Ok(Next::Stop)
}

/// Refused at a later try, when a try before it was sent and nobody could tell how it ended (the verb is sent
/// again by its declaration, or the Owner said "send again"): the refusal is reported, and the intent is closed as
/// NOT CONFIRMED, never as "nothing left". Its hold stays held (LN-5), and its pack is told "not confirmed".
fn refused_after_a_send(
    gate: &mut Gate,
    row: IntentRow,
    extra: Batch,
    refusal: Refusal,
    times: Times,
    report: &mut EffectReport,
) -> Result<Next, Refusal> {
    report.refused.push(refusal);
    let receipt = record(
        gate,
        row,
        TryAt::None,
        IntentOutcome::NotConfirmed,
        extra,
        Vec::new(),
        times,
        report,
    )?;
    report.receipts.push(receipt);
    Ok(Next::Stop)
}

// ---------------------------------------------------------------------------------------------
// "Record the outcome"
// ---------------------------------------------------------------------------------------------

/// ONE commit: the outcome on the intent, the try ended, the receipt (`OutcomeRecorded`), the
/// marker cleared (GA-1). With the act's last open intent also: the hold settled or given back
/// (LN-3; Line allows it in this very commit when this machine is the line's issuer), the bound
/// answer spent (GA-9), the act's kept call with its answer (GA-3).
#[allow(clippy::too_many_arguments)]
pub(super) fn record(
    gate: &mut Gate,
    mut row: IntentRow,
    at: TryAt,
    outcome: IntentOutcome,
    extra: Batch,
    extra_clear: Vec<Marker>,
    times: Times,
    report: &mut EffectReport,
) -> Result<Receipt, Refusal> {
    let view = gate.store.snapshot();
    let here = run_here(gate, times);
    let how = match &outcome {
        IntentOutcome::Sent { .. } => Some(EndHow::Done),
        IntentOutcome::Failed { word, .. } => Some(EndHow::Failed {
            cause: word.clone(),
        }),
        IntentOutcome::NotConfirmed => None,
    };
    let mut batch = extra;
    let proof_is_named = broker::named::is_named_or_duplex(&row.request);
    let proof = if proof_is_named {
        batch = batch.and(named::release_call(&view, &row)?);
        named::handover(gate, &view, row.key, &mut batch)?
    } else {
        None
    };
    if let Some(how) = how {
        batch = batch.and(close_try(&view, &here, at, how)?);
    }
    let word = match &outcome {
        IntentOutcome::Sent { .. } => None,
        IntentOutcome::Failed { word, .. } => Some(word.clone()),
        IntentOutcome::NotConfirmed => Some(words::SEND_NOT_CONFIRMED),
    };
    row.state = IntentState::Closed;
    row.last_try_verified_not_there = false;
    // Card T12: the outcome and the mark that owes it to the sending pack land in this ONE commit,
    // when the verb named an entry that hears it. The record never waits for the pack. Every final
    // outcome is owed: sent, failed, not confirmed (`core_pack_api::OutcomeTold`). The mark is work
    // in Run (`run.outcome_owed`): one executor, behind the fence; its three ends are the tick's.
    // An intent of the Gate's own that never reached the first move (refused before any send) froze nothing: the
    // table in force now says who hears it. A pack's port call froze its answer at the bind (its request names its
    // operation): a verb that named no entry then gets none from a later declaration.
    if row.told.is_none() && row.operation.is_none() {
        row.told = told_now(gate, &row.verb);
    }
    // Card T12, "How the answer comes back": the request and the answer stay on the intent until the outcome's mark
    // has ended; with no mark (no entry hears it, or Run refused the owed work) that is this commit.
    let mut mark_open = false;
    if row.told.is_some() {
        let owed = core_run::OwedOutcome {
            request_key: &row.key.bytes(),
            place: row.place,
            named: BTreeSet::new(),
            // TRIAL[join-T12-pack-grant]: Run's record of the owed work names no Grant: the entry is an act of the pack's own and `call` judges the pack's own Grant as it runs, so a Grant taken back refuses the telling there; the tick's recheck of open tries does not end an owed outcome.
            started_under: core_run::StartedUnder {
                act: row.key.call.0,
                grant: None,
            },
        };
        // The record of an outcome never waits (GA-1), also not for its own mark: where Run
        // refuses the owed work the outcome is recorded without it, and the report says why.
        match crate::tick::lease_ms(gate)
            .and_then(|lease_ms| core_run::owe_outcome(&view, &here, owed, lease_ms))
        {
            Ok((_, owing)) => {
                batch = batch.and(owing);
                mark_open = true;
            }
            Err(refusal) => report.refused.push(refusal),
        }
    }
    // MW-1 run 2: an act kept waiting on this, its awaited send, is owed its next run in this same commit, and is
    // handed the far side's answer (or the word the send ended with) there, before the intent drops its content.
    let (handed_over, awaited) =
        crate::call::send_decided(&view, &row.key, &outcome, &row.read, proof, Batch::new());
    batch = batch.and(handed_over);
    row.outcome = Some(outcome);
    if (proof_is_named && !answer_kept(gate, &row.verb))
        || (!mark_open && !super::keeps_what_was_sent(gate))
    {
        row = row.without_content();
    }
    batch = batch
        .and(clear_retry_proof(&view, &row.key))
        .and(put_intent(gate, &row)?);
    let mut clear = extra_clear;
    clear.extend(marker_of(&view, &row.key));

    let act = match super::rows::verified_act(&view, &row.key.call) {
        Ok(act) => act,
        Err(r) => {
            // Record what happened even on a partial replica. No money or
            // bound answer moves on the evidence of a prefix.
            report.refused.push(r);
            Vec::new()
        }
    };
    let last = act.get(usize::from(row.key.number)).is_some_and(|prior| {
        prior.key == row.key
            && prior.request_digest == row.request_digest
            && prior.hold == row.hold
            && prior.reservation == row.reservation
    }) && act
        .iter()
        .all(|o| o.key == row.key || (o.state == IntentState::Closed && o.outcome.is_some()));
    let mut keep = None;
    if last {
        let outcomes: Vec<(u16, IntentOutcome)> = act
            .iter()
            .map(|o| if o.key == row.key { &row } else { o })
            .filter_map(|o| o.outcome.clone().map(|out| (o.key.number, out)))
            .collect();
        if let Some(hold) = &row.hold {
            let paid_charge = act
                .iter()
                .map(|o| if o.key == row.key { &row } else { o })
                .find_map(|o| o.paid_charge);
            let moved = if crate::meter::metered_hold(&view, hold) {
                crate::meter::auto_close(gate, &view, &row.key.call, hold, &outcomes, times)
            } else {
                hold_move(gate, &view, &row.key.call, hold, &outcomes, paid_charge)
            };
            match moved {
                // Line settled the hold or gave it back: the hold is over, so every try that
                // carries it leaves Run's index of tries done with a hold in this same commit
                // (Run's `settled_in`: the entry this batch's close would write is not written).
                // A hold left held (an outcome not confirmed) keeps its entries for the late settlement.
                Ok(b) if !b.is_empty() => batch = core_run::settled_in(&view, *hold, batch.and(b)),
                Ok(_) => {}
                // Not the line's issuer, or the issuer is gone: the hold stays held here; the
                // issuer settles it when the intent's row reaches it (step 3, 1.11).
                Err(refusal) => report.refused.push(refusal),
            }
        }
        if let Some(bound) = &row.answer_bound {
            match core_checkin::spend(
                &view,
                bound.ask,
                bound.act,
                bound.effect,
                &checkin_here(gate, times),
            ) {
                Ok(b) => batch = batch.and(b),
                Err(refusal) => report.refused.push(refusal),
            }
        }
        // An act that waits on its awaited send keeps its call held: its next run ends it, with its own answer.
        if let Some(kept) = commit::find_call(&view, &row.key.call).filter(|_| !awaited)
            && matches!(kept.end, ReceiptEnd::IntentWritten | ReceiptEnd::Held)
        {
            // An INNER act (a verb a body called, the entry of a port's filler) keeps its body's own output: the body
            // that called it runs again after a hold or a refusal and must be handed the same bytes as the first
            // time. Its outcomes are on the intent's rows and are told at its pack's entry. A caller's own act gets
            // the outcomes as its answer for a repeat.
            let answer = match row.outer {
                Some(_) => kept.answer.clone(),
                None => answer_kept(gate, &row.verb).then(|| {
                    postcard::to_allocvec(&outcomes).expect("outcomes encode: plain data")
                }),
            };
            keep = Some((kept.request, answer));
        }
    }
    land(
        gate,
        &row,
        ReceiptEnd::OutcomeRecorded,
        word,
        batch,
        clear,
        keep,
        times,
    )
}

/// The act's one hold once every intent of the act has an outcome: any request sent settles it
/// (no cost reported pays the whole hold, never zero); one left not confirmed keeps it held
/// (LN-5); all failed give it back (LN-3: once). A paid read the act made went on the same hold (need WEB-N2): it is
/// a request sent, unless the far side said that it did not happen.
// CHOICE[C43]: only the line's issuer writes the hold; on another machine the move is refused here and the issuer makes it when the intent arrives.
pub(super) fn hold_move(
    gate: &Gate,
    view: &dyn View,
    call: &CallId,
    hold: &HoldId,
    outcomes: &[(u16, IntentOutcome)],
    paid_charge: Option<u64>,
) -> Result<Batch, Refusal> {
    if crate::meter::metered_hold(view, hold) {
        return Ok(Batch::new());
    }
    let here = this_machine(gate);
    if outcomes
        .iter()
        .any(|(_, o)| matches!(o, IntentOutcome::Sent { .. }))
    {
        return core_line::settle(view, &here, hold, None);
    }
    if outcomes
        .iter()
        .any(|(_, o)| matches!(o, IntentOutcome::NotConfirmed))
    {
        // TRIAL[gate-g7-18]: the owner's "leave it" closes the send, not the money: Line's write-off needs the pack's bound, which no declaration carries, so the hold stays held.
        core_line::on_unknown_outcome(view, hold)?;
        return Ok(Batch::new());
    }
    if super::may_have_paid(view, call) {
        return core_line::settle(view, &here, hold, paid_charge);
    }
    let before = outcomes.iter().all(|(_, o)| {
        matches!(
            o,
            IntentOutcome::Failed {
                before_send: true,
                ..
            }
        )
    });
    let why = if before {
        NotHappened::RefusedBeforeSent
    } else {
        NotHappened::SurelyNotSent
    };
    core_line::give_back(view, &here, hold, why)
}

// ---------------------------------------------------------------------------------------------
// The answer about an unknown send
// ---------------------------------------------------------------------------------------------

/// True when the ask's settlement is a go the Gate may spend.
pub(super) fn holds_go(ask: &AskRow) -> bool {
    match ask.state {
        AskState::Answered => ask.settlement.as_ref().is_some_and(|s| s.reply.is_go()),
        AskState::WindowPassed | AskState::GoneAhead | AskState::Bound => true,
        _ => false,
    }
}

fn decision_for(ask: &AskRow) -> UnknownSendSettlement {
    use UnknownSendSettlement::*;
    if holds_go(ask) {
        ask.unknown_send.unwrap_or(VerifiedRetry)
    } else {
        LeaveUnresolved
    }
}

fn reissue_refusal() -> Refusal {
    Refusal::new(
        words::REISSUE_REQUIRES_NEW_OBLIGATION,
        "acknowledge the risk and name a fresh obligation with its own hold",
    )
}

/// A reissue has its own transport, obligation and hold. The original can
/// still receive a positive result but can never take another try.
fn reissue(
    gate: &Gate,
    view: &dyn View,
    original: &mut IntentRow,
    new_obligation: Id,
    times: Times,
) -> Result<Batch, Refusal> {
    use super::rows::{reserve, slot_key};
    let mut reservation = original.reservation.ok_or_else(reissue_refusal)?;
    if original.never_sent_again
        || original.reissued.is_some()
        || new_obligation == reservation.obligation.id
        || new_obligation == original.key.call.0
        || view.get(&slot_key(new_obligation)).is_some()
        || is_metered(gate, original)
    {
        return Err(reissue_refusal());
    }
    super::rows::verified_act(view, &original.key.call)?;
    let bound_call = original.bound_call.unwrap_or(original.key.call);
    if let Some(bound) = &original.bound {
        bound.still_holds_for(
            view,
            &original.request,
            &original.key.call,
            original.bound_call.as_ref(),
        )?;
    }
    let call = CallId::of(&[b"risky reissue", &new_obligation.to_stored()]);
    let key = IntentKey { call, number: 0 };
    let (hold, batch) = match original.hold {
        Some(old) => {
            let (hold, batch) = core_line::reserve_reissue(
                view,
                &this_machine(gate),
                &gate.tables.keys,
                &old,
                call.0,
            )?;
            (Some(hold), batch)
        }
        None => (None, Batch::new()),
    };
    reservation.obligation.id = new_obligation;
    let row = IntentRow {
        key,
        work: key.work(),
        state: IntentState::IntentWritten,
        reservation: Some(reservation),
        hold,
        answer_bound: None,
        ask: None,
        again_by: None,
        tries: 0,
        used: None,
        paid_charge: None,
        not_here_reported: false,
        not_here_since: None,
        written: times.recording,
        bound_call: Some(bound_call),
        ask_round: 0,
        last_try_verified_not_there: false,
        ..original.clone()
    };
    let batch = batch
        .expect(key.row_key(), Expected::Absent)
        .put(intent_draft(&row))
        .owe(crate::kinds::WORK_INTENT_OPEN, key.bytes());
    let batch = reserve(view, &[row], batch)?;
    original.reissued = Some(new_obligation);
    original.ask = None;
    Ok(batch)
}

fn recover_refused_ask(
    gate: &mut Gate,
    mut row: IntentRow,
    settled: Vec<Marker>,
    refusal: Refusal,
    times: Times,
) -> Result<Receipt, Refusal> {
    if row.state == IntentState::Unknown && row.ask.is_some() {
        row.ask = None;
        row.ask_round = row.ask_round.saturating_add(1);
        if let Ok(batch) = put_intent(gate, &row) {
            let _ = land(
                gate,
                &row,
                ReceiptEnd::Held,
                Some(refusal.word.clone()),
                batch,
                settled,
                None,
                times,
            );
        }
    }
    Err(refusal)
}

pub(super) fn settle_unknown(
    gate: &mut Gate,
    key: IntentKey,
    decision: UnknownSendSettlement,
    times: Times,
) -> Result<Receipt, Refusal> {
    use UnknownSendSettlement::*;
    let times = now(gate, times);
    let view = gate.store.snapshot();
    let mut row = read_intent(&view, &key)?
        .ok_or_else(|| Refusal::new(words::NO_SUCH_INTENT, "no intent under this key"))?;
    let asked = row.ask.ok_or_else(|| {
        Refusal::new(words::NOT_WAITING_FOR_AN_ASK, "the intent waits for no ask")
    })?;
    let (ask, _) = core_checkin::read_ask(&view, asked.ask)?;
    if ask.state.is_waiting() {
        return Err(Refusal::new(words::ASK_NOT_SETTLED, "the ask still waits"));
    }
    if row.state == IntentState::Closed
        && ask.state == AskState::Spent
        && matches!(decision, ConfirmedArrived { .. })
        && ask.unknown_send == Some(decision)
        && matches!(row.outcome, Some(IntentOutcome::Sent { .. }))
        && let Some(stored) = view.get(&key.row_key())
        && let Some(receipt) =
            commit::read_receipt(&view, &crate::types::ReceiptId(stored.stamp.basis))
    {
        return Ok(receipt);
    }
    if row.state != IntentState::Unknown
        || row.reissued.is_some()
        || decision_for(&ask) != decision
        || holds_go(&ask) == matches!(decision, LeaveUnresolved)
        || asked.act != key.id()
        || asked.effect != asked_effect(&row)
    {
        return Err(Refusal::new(
            words::ASK_SETTLED_OTHERWISE,
            "the decision does not match",
        ));
    }
    let by = ask.settlement.as_ref().and_then(|s| s.by.first()).copied();
    let settled = view
        .markers(&core_checkin::WORK_SETTLED)
        .into_iter()
        .filter(|m| m.key == asked.ask.0.to_stored())
        .collect();
    let here = run_here(gate, times);
    let at = current_try(gate, &view, &row);
    let mut report = EffectReport::default();
    if decision == LeaveUnresolved {
        GATE_LIFE.go(S::Unknown, M::RecordOutcome, S::Closed)?;
        let extra = match (at, by) {
            (TryAt::Unconfirmed(id), Some(owner)) => {
                core_run::write_off(&view, &here, id, owner.0)?
            }
            _ => Batch::new(),
        };
        row.ask = None;
        return record(
            gate,
            row,
            TryAt::None,
            IntentOutcome::NotConfirmed,
            extra,
            settled,
            times,
            &mut report,
        );
    }
    let Some(owner) = by.filter(|p| gate.folded.owners().contains(p)) else {
        return recover_refused_ask(
            gate,
            row,
            settled,
            Refusal::new(
                words::ARRIVAL_ATTESTATION_UNAUTHORIZED,
                "a live Owner must decide",
            ),
            times,
        );
    };
    let mut batch = core_checkin::spend(
        &view,
        asked.ask,
        asked.act,
        asked.effect,
        &checkin_here(gate, times),
    )?;
    if let ConfirmedArrived { attestation } = decision {
        if attestation != owner {
            return recover_refused_ask(
                gate,
                row,
                settled,
                Refusal::new(
                    words::ARRIVAL_ATTESTATION_UNAUTHORIZED,
                    "the signer did not attest",
                ),
                times,
            );
        }
        GATE_LIFE.go(S::Unknown, M::RecordOutcome, S::Closed)?;
        // An arrival is proved, but the far side supplied no response body.
        let arrived = IntentOutcome::Sent { answer: Vec::new() };
        return record(gate, row, at, arrived, batch, settled, times, &mut report);
    }
    let epoch = match super::check_sender(gate, &view, &row) {
        Ok(epoch) => epoch,
        Err(refusal) => return recover_refused_ask(gate, row, settled, refusal, times),
    };
    // RN-4 ends a try, not a Line exposure. This batch only lands if the
    // retry proof or the separate reservation below also succeeds.
    if let TryAt::Unconfirmed(id) = at {
        batch = batch.and(core_run::write_off(&view, &here, id, owner.0)?);
    }
    if let RiskyReissue {
        acknowledged,
        new_obligation,
    } = decision
    {
        if !acknowledged {
            return recover_refused_ask(gate, row, settled, reissue_refusal(), times);
        }
        match reissue(gate, &view, &mut row, new_obligation, times) {
            Ok(reissued) => batch = batch.and(reissued),
            Err(refusal) => return recover_refused_ask(gate, row, settled, refusal, times),
        }
    } else {
        // A first send parked before enqueue has positive local evidence that
        // it never left. A recovered send instead needs a current port proof.
        let never_started = row.not_here_reported
            && row.tries == 0
            && core_run::read_work(&view, row.work).is_none();
        let mut verified_not_there = false;
        if !never_started && row.idempotent_outside != Some(true) {
            let port = gate.ports.outside.get(&row.port).cloned();
            let proof = port.map(|p| lookup_verdict(gate, &mut row, p, times, &mut report));
            if !proof
                .as_ref()
                .is_some_and(|p| verified_negative(&row, p, epoch))
            {
                return recover_refused_ask(
                    gate,
                    row,
                    settled,
                    Refusal::new(
                        words::SEND_OUTCOME_UNKNOWN,
                        "no verified negative or safe repeat contract",
                    ),
                    times,
                );
            }
            verified_not_there = true;
        }
        GATE_LIFE.go(S::Unknown, M::SendAgainOrAsk, S::IntentWritten)?;
        row.state = IntentState::IntentWritten;
        row.not_here_reported = false;
        row.not_here_since = None;
        row.last_try_verified_not_there = verified_not_there;
        if never_started {
            row.ask = None;
        } else {
            row.again_by = Some(owner.0);
        }
    }
    let batch = batch
        .and(clear_retry_proof(&view, &row.key))
        .and(put_intent(gate, &row)?);
    land(
        gate,
        &row,
        ReceiptEnd::IntentWritten,
        None,
        batch,
        settled,
        None,
        times,
    )
}

/// The intent an ask is about, when it is one of the Gate's asks about an unknown send.
pub(super) fn intent_of_ask(view: &dyn View, ask: &core_checkin::AskId) -> Option<IntentKey> {
    view.scan(&crate::kinds::TABLE_INTENT, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<IntentRow>().ok())
        .find(|row| row.state == IntentState::Unknown && row.ask.is_some_and(|a| a.ask == *ask))
        .map(|row| row.key)
}

pub(super) fn settled_decision(
    view: &dyn View,
    ask: &core_checkin::AskId,
) -> Result<Option<UnknownSendSettlement>, Refusal> {
    let (row, _) = core_checkin::read_ask(view, *ask)?;
    Ok((!row.state.is_waiting()).then(|| decision_for(&row)))
}

fn egress_decision_batch(
    gate: &mut Gate,
    view: &dyn View,
    row: &IntentRow,
    outcome: crate::meter::EgressOutcome,
    word: Option<Name>,
    times: Times,
) -> Result<Batch, Refusal> {
    if !crate::meter::is_egress_guarded(gate, view, row) {
        return Ok(Batch::new());
    }
    let read = gate.read_state(times);
    let decision =
        crate::meter::decision_for_intent(gate, &read.snapshot, row, outcome, word, times);
    crate::meter::decision::record_batch(gate, &read, decision)
}

fn is_metered(gate: &Gate, row: &IntentRow) -> bool {
    row.hold
        .is_some_and(|h| crate::meter::metered_hold(&gate.store.snapshot(), &h))
}

// A lookup miss cannot prove that the first send did not reach the biller.
fn wait_for_proof(
    gate: &mut Gate,
    mut row: IntentRow,
    times: Times,
    report: &mut EffectReport,
) -> Result<Next, Refusal> {
    let view = gate.store.snapshot();
    if read_intent(&view, &row.key)?.is_some_and(|old| old.state != IntentState::Unknown) {
        row.state = IntentState::Unknown;
        row.last_try_verified_not_there = false;
        let batch = put_intent(gate, &row)?;
        let receipt = land(
            gate,
            &row,
            ReceiptEnd::Held,
            Some(words::SEND_OUTCOME_UNKNOWN),
            batch,
            Vec::new(),
            None,
            times,
        )?;
        report.receipts.push(receipt);
    }
    report.waiting.push(row.key);
    Ok(Next::Stop)
}

// A trusted terminal bill closes the exposure, but cannot supply a missing port reply.
pub(crate) fn end_unconfirmed(
    gate: &mut Gate,
    row: IntentRow,
    batch: Batch,
    times: Times,
) -> Result<Receipt, Refusal> {
    let outcome = IntentOutcome::NotConfirmed;
    let mut report = EffectReport::default();
    record(
        gate,
        row,
        TryAt::None,
        outcome,
        batch,
        Vec::new(),
        times,
        &mut report,
    )
}

pub(crate) fn proved_unsent(
    gate: &mut Gate,
    row: IntentRow,
    batch: Batch,
    times: Times,
) -> Result<Receipt, Refusal> {
    let at = current_try(gate, &gate.store.snapshot(), &row);
    let outcome = IntentOutcome::Failed {
        word: words::SEND_NOT_THERE,
        why: "issuer proved non-send".into(),
        before_send: true,
    };
    record(
        gate,
        row,
        at,
        outcome,
        batch,
        Vec::new(),
        times,
        &mut EffectReport::default(),
    )
}
