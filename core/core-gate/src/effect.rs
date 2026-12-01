//! G7-effect: an effect that leaves the Store (step 2, 4.4 item 2 and seam 5; step 3, 1.17 the
//! rows from "bind and journal" to "send again; or ask"; GA-5, GA-9): a send, a charge, a key
//! handed out. It cannot be in the commit. Three steps: a commit that binds the answer and
//! journals the intent; the effect; a commit with the outcome, the receipt and the spent answer.
//!
//! SEAM (keep the names and signatures): [`OutsideRequest`], [`SendOutcome`], [`LookUp`],
//! [`OutsidePort`], [`journal`], [`work`].
//!
//! For the builders of `call` and `tick` (all `pub(crate)`):
//! - [`journal`]`(view, header, requests, hold, times)`: "bind and journal", joined into the act's
//!   own commit (end `IntentWritten`): one row of `gate.intent` per request, keyed by the act's id
//!   and the request's number, with the marker `gate.intent_open` each; for an act resumed from a
//!   held act (`Origin::HeldResume`) the settled answer is bound to it in the same batch (`call`
//!   does not bind it again). [`journal_with`] is the same with [`JournalFacts`]: what the request
//!   carries out (the route and the rows the view served), which the seam's header does not carry.
//!   Whether a request is safe to send again and the envelope it is bound to come with each request.
//! - [`read_outside`]`(gate, header, carried, port, operation, number, request, times)`: a read
//!   outside, sent inside the act; that it leaves is committed first ([`ReadLeft`]).
//! - [`work`]`(gate, times)`: once per tick; [`work_report`] gives the same with what waits, what
//!   is not available here, what the fence stopped, and the count of sends and look-ups.
//! - [`route_settled`]`(gate, ask, times)`: `tick` calls it FIRST for every `checkin.settled`
//!   marker. `Some(..)`: the ask was the Gate's own ask about an unknown send and is settled here
//!   ([`settle_unknown`]; the marker is cleared in that commit). `None`: not an intent's ask; hand
//!   it to `call::resume_held` / `call::drop_held`.
//! - [`settle_unknown`]`(gate, intent, send_again, times)`: the owner's answer, "send again" or
//!   "leave it".
//! - [`outcomes_of`]`(view, call)`: the outcomes of an act's requests, for a host.
//! - [`hold_move_for_act`]`(gate, view, call)`: for `receive` on a line's issuer, the hold's move
//!   once an arrived act's intents all have outcomes (this machine settles only as the issuer).
//! - The tries of the Run work kind `gate.send` ([`rows::KIND_SEND_WORK`]) are this module's:
//!   `tick` must not claim or start them; Run's `lease_over` on them is harmless.
//!
//! The lower notions' own moves do the work: Run (`enqueue`, `claim`, `start`, `fence_check`,
//! `end`, `confirm`, `after_restart`, `lease_over`, `next_try`, `take_again`, `write_off`), Line
//! (`settle`, `give_back`, `on_unknown_outcome`), Check-in (`bind`, `spend`, `open`), Secret
//! (`admit_use`, `place`, `strip_answer`, `mask_known_values`), Scope (`Route::check_all`).

// The entries that call this module (`call`, `tick`) are built by other builders in this wave.
#![cfg_attr(not(test), allow(dead_code))]

mod broker;
mod read;
pub(crate) mod renewal;
pub mod rows;
mod step;
#[cfg(test)]
mod tests;

pub use rows::{
    AskRef, Bound, Carried, CarriedRow, IntentKey, IntentOutcome, IntentRow, IntentState, LoginUse, ReadLeft, RequestFrame, WireRequest, reads_left_of,
};

use crate::Gate;
use crate::kinds::WORK_INTENT_OPEN;
use crate::life::{ActMove, ActState, GATE_LIFE};
use crate::types::{ActHeader, CallId, HeldId, Origin, Receipt, Times};
use core_checkin::{AskId, AskState, TABLE_ASK};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::store::{Batch, Expected, View};
use rows::{intent_draft, request_digest};

pub(crate) use read::read_outside;
pub(crate) use step::this_machine;

/// One effect outside a body asks for, through an operation of a declared port whose reach is an effect outside
/// (`core_pack_api::CoreCalls::call_port`). The Gate does not send it then: it is journalled with the act's commit
/// and sent afterwards under the act's id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutsideRequest {
    pub port: Name,
    pub request: Vec<u8>,
    /// The operation of the port; `None`: a request a step of the Gate's own made.
    pub operation: Option<Name>,
    /// The operation is declared safe to send again (GA-5); `None`: read from the tables in force at the first move.
    pub safe_to_repeat: Option<bool>,
    /// The envelope a send to people was admitted with.
    pub bound: Option<core_pack_api::BoundEnvelope>,
}

impl OutsideRequest {
    /// A request of no declared operation, bound to no envelope.
    pub fn new(port: Name, request: Vec<u8>) -> OutsideRequest {
        OutsideRequest { port, request, operation: None, safe_to_repeat: None, bound: None }
    }
}

/// What a send through a port ended in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendOutcome {
    Sent { answer: Vec<u8> },
    Failed { why: String },
    /// It cannot be told whether the far side took it.
    Unknown,
}

/// What the far side says of an act's id when it is looked up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LookUp {
    Sent { answer: Vec<u8> },
    NotThere,
    CannotTell,
}

/// A port through which an effect leaves. A host or a pack fills it. Every send carries the
/// act's id, so that the far side can tell a repeat (an idempotent effect) and answer a look-up.
/// The request is a [`WireRequest`] (encoded): the broker has placed a secret in its header when
/// the request named one. A port answers `Sent` whenever the far side answered, whatever the
/// status, with the answer in the pack contract's form (`core_pack_api::FarAnswer`, encoded);
/// `Failed` when the request surely did not leave; `Unknown` when it left and no answer came.
/// What a status means is read here, not by the port: for an effect outside by `step.rs`
/// (`far_sides_word`), and for a read outside by the body that asked.
pub trait OutsidePort {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome;
    /// What became of the request sent under `act`. `request` is the [`WireRequest`] (encoded) of that request,
    /// built again as for its send, the login placed: a port keeps nothing in memory between a send and its
    /// look-up, so a look-up works after the machine was stopped and the vault opened again.
    fn look_up(&self, act: Id, request: &[u8]) -> LookUp;
}

/// The words this module adds to the Gate's (`crate::words` joins them at the merge). The first
/// four are also the causes a send's try ends with (Run's `EndHow::Failed`).
pub mod words {
    use core_base::register::Name;
    /// The far side said the request failed: it did not happen.
    pub const SEND_FAILED: Name = Name::new("gate.send_failed");
    /// A look-up by the request's id says the far side does not have it.
    pub const SEND_NOT_THERE: Name = Name::new("gate.send_not_there");
    /// The send ended and nobody can tell whether the far side took it.
    pub const SEND_OUTCOME_UNKNOWN: Name = Name::new("gate.send_outcome_unknown");
    /// The owner, asked about an unknown send, said "leave it".
    pub const SEND_NOT_CONFIRMED: Name = Name::new("gate.send_not_confirmed");
    /// `journal` was handed no request.
    pub const NO_REQUESTS: Name = Name::new("gate.no_outside_requests");
    /// More requests in one act than a request's number can count.
    pub const TOO_MANY_REQUESTS: Name = Name::new("gate.too_many_outside_requests");
    pub const NO_SUCH_INTENT: Name = Name::new("gate.no_such_intent");
    pub const INTENT_UNREADABLE: Name = Name::new("gate.intent_unreadable");
    /// The answer was given for an intent that waits for no ask.
    pub const NOT_WAITING_FOR_AN_ASK: Name = Name::new("gate.intent_not_waiting");
    pub const ASK_NOT_SETTLED: Name = Name::new("gate.intent_ask_not_settled");
    /// "Send again" for an ask that holds no go, or "leave it" for one that does.
    pub const ASK_SETTLED_OTHERWISE: Name = Name::new("gate.intent_ask_settled_otherwise");
    /// The envelope a send to people was admitted with is not the one that would leave now: it is not sent.
    pub const ENVELOPE_CHANGED: Name = Name::new("gate.envelope_changed");
    /// A body called a port operation its verb did not list in its declaration (`VerbDecl::ports`).
    pub const OPERATION_NOT_DECLARED: Name = Name::new("gate.port_operation_not_declared");
    /// A read outside ended and nobody can tell what the far side answered.
    pub const READ_OUTCOME_UNKNOWN: Name = Name::new("gate.read_outcome_unknown");
    /// The request names a secret this machine keeps no custody record of.
    pub const SECRET_RECORD_MISSING: Name = Name::new("gate.secret_record_missing");
    /// The send's work was cancelled or is done.
    pub const WORK_OVER: Name = Name::new("gate.send_work_over");
    /// The send's try is in a state no send starts from (parked, stopping).
    pub const TRY_NOT_SENDABLE: Name = Name::new("gate.send_try_not_sendable");
    /// A login that renews itself got no new value from its issuer: the request did not go on.
    pub const RENEWAL_FAILED: Name = Name::new("gate.renewal_failed");

    pub fn words() -> Vec<Name> {
        vec![
            SEND_FAILED,
            SEND_NOT_THERE,
            SEND_OUTCOME_UNKNOWN,
            SEND_NOT_CONFIRMED,
            NO_REQUESTS,
            TOO_MANY_REQUESTS,
            NO_SUCH_INTENT,
            INTENT_UNREADABLE,
            NOT_WAITING_FOR_AN_ASK,
            ASK_NOT_SETTLED,
            ASK_SETTLED_OTHERWISE,
            ENVELOPE_CHANGED,
            OPERATION_NOT_DECLARED,
            READ_OUTCOME_UNKNOWN,
            SECRET_RECORD_MISSING,
            WORK_OVER,
            TRY_NOT_SENDABLE,
            RENEWAL_FAILED,
        ]
    }
}

/// The words of this module, for `tables::gate_word_lists` (see `NOTES-J1.md`).
pub(crate) fn words() -> Vec<Name> {
    words::words()
}

/// The purposes this module makes ids under (for the check that no purpose is declared twice).
pub fn purposes() -> Vec<core_base::fingerprint::Purpose> {
    vec![
        rows::PURPOSE_INTENT,
        rows::PURPOSE_SENT_UNDER,
        rows::PURPOSE_INTENT_REQUEST,
        rows::PURPOSE_ASKED_EFFECT,
        rows::PURPOSE_SENDER,
        rows::PURPOSE_READ_SENT_UNDER,
    ]
}

/// What `call` knows of an act's outside requests that the seam's header does not carry.
#[derive(Clone, Debug, Default)]
pub(crate) struct JournalFacts {
    /// The route the act was judged on and the rows its view served (step 2, seam 4).
    pub carried: Option<Carried>,
    /// The pack that sends and the entry its verb names in `on_outcome` (card T12): who hears the outcome is frozen
    /// at the bind. `None`: the verb names no entry, or a step of the Gate's own journals (then the table of verbs
    /// in force at the first move says it, before any send).
    pub told: Option<rows::ToldTo>,
}

/// "Bind and journal": the rows of the intents of one act (the act's id, each request, the id of
/// its hold), to be joined into the act's commit; with the marker `gate.intent_open` for `tick`.
pub(crate) fn journal(
    view: &dyn View,
    header: &ActHeader,
    requests: &[OutsideRequest],
    hold: Option<core_line::HoldId>,
    times: Times,
) -> Result<Batch, Refusal> {
    journal_with(view, header, requests, hold, &JournalFacts::default(), times)
}

/// [`journal`], with what the header does not carry.
pub(crate) fn journal_with(
    view: &dyn View,
    header: &ActHeader,
    requests: &[OutsideRequest],
    hold: Option<core_line::HoldId>,
    facts: &JournalFacts,
    times: Times,
) -> Result<Batch, Refusal> {
    GATE_LIFE.go(ActState::Go, ActMove::BindAndJournal, ActState::IntentWritten)?;
    if requests.is_empty() {
        return Err(Refusal::new(words::NO_REQUESTS, "an effect that leaves the Store names at least one request"));
    }
    let count = u16::try_from(requests.len())
        .map_err(|_| Refusal::new(words::TOO_MANY_REQUESTS, "one act makes at most 65,535 outside requests"))?;
    // GA-9: the settled answer of a held act is bound to this one act in this commit.
    // CHOICE[C29]: the answer is bound to its act before the effect leaves the Store, spent after it; never restarted by itself after a crash.
    let (bound, mut batch) = match &header.origin {
        Origin::HeldResume(held) => bind_held_answer(view, *held, times)?,
        _ => (None, Batch::new()),
    };
    let outer = match &header.origin {
        Origin::Nested { outer, .. } => Some(*outer),
        _ => None,
    };
    for (number, request) in (0..count).zip(requests) {
        let key = IntentKey { call: header.call, number };
        let row = IntentRow {
            key,
            verb: header.verb.clone(),
            actor: header.actor,
            for_whom: header.for_whom,
            place: header.place,
            under: header.under.clone(),
            outer,
            port: request.port.clone(),
            request: request.request.clone(),
            request_digest: request_digest(&request.port, &request.request),
            // CHOICE[C37]: one hold per act (LN-6), written before the act's commit; every request of the act carries it.
            hold,
            idempotent_outside: request.safe_to_repeat,
            answer_bound: bound,
            carried: facts.carried.clone(),
            state: IntentState::IntentWritten,
            work: key.work(),
            tries: 0,
            ask: None,
            again_by: None,
            used: None,
            outcome: None,
            not_here_reported: false,
            written: times.recording,
            told: facts.told.clone(),
            operation: request.operation.clone(),
            bound: request.bound.as_ref().map(Bound::of),
        };
        // The envelope a send to people is admitted with is the one this commit sees: the outgoing row at the
        // revision the envelope names, expected again by the commit itself.
        if let Some(bound) = &row.bound {
            bound.admitted(view, &row.request)?;
            batch = batch.expect(bound.row.clone(), Expected::Version(bound.revision));
        }
        batch = batch.expect(key.row_key(), Expected::Absent).put(intent_draft(&row)).owe(WORK_INTENT_OPEN, key.bytes());
    }
    Ok(batch)
}

/// The go of the held act's ask, bound to the act (Check-in's `bind`, expecting the ask as read).
/// An ask already bound to it is taken as it is.
// TRIAL[gate-g7-9]: `journal` is handed no machine, so Check-in's "decided here" (CK-11) is checked against the ask's own deciding machine; `call` runs on the machine that holds the held act.
fn bind_held_answer(view: &dyn View, held: HeldId, times: Times) -> Result<(Option<AskRef>, Batch), Refusal> {
    for (_, stored) in view.scan(&TABLE_ASK, &[]) {
        let Some(ask) = stored.read::<core_checkin::AskRow>() else { continue };
        if ask.act.held_act != held.0 {
            continue;
        }
        let bound = AskRef { ask: ask.id, act: ask.act.held_act, effect: ask.act.effect };
        if ask.state == AskState::Bound {
            return Ok((Some(bound), Batch::new()));
        }
        if step::holds_go(&ask) {
            let here = core_checkin::Here { machine: ask.decides_on, copy: ask.decides_on, now: times.recording };
            let batch = core_checkin::bind(view, ask.id, ask.act.held_act, ask.act.effect, &here)?;
            return Ok((Some(bound), batch));
        }
    }
    Ok((None, Batch::new()))
}

/// What one pass of [`work`] did.
#[derive(Clone, Debug, Default)]
pub(crate) struct EffectReport {
    /// The receipts of every commit it made.
    pub receipts: Vec<Receipt>,
    pub refused: Vec<Refusal>,
    /// Intents whose port is not filled on this machine (each committed once with the word
    /// `gate.not_available_here`).
    pub not_here: Vec<IntentKey>,
    /// Intents whose work another machine executes now, or whose fence fell (RN-13).
    pub fenced: Vec<IntentKey>,
    /// Intents that wait: for an ask, or for a live try of this process.
    pub waiting: Vec<IntentKey>,
    pub sends: usize,
    pub look_ups: usize,
}

/// The work `tick` does on open intents: claim a try, check the fence, send, record the
/// outcome; look up an unknown one; send again only what is declared idempotent; else ask once.
pub(crate) fn work(gate: &mut Gate, times: Times) -> Vec<Receipt> {
    work_report(gate, times).receipts
}

/// [`work`], with all it found.
pub(crate) fn work_report(gate: &mut Gate, times: Times) -> EffectReport {
    let mut report = EffectReport::default();
    // GA-10 (step 2, seam 11): on a copy that has not joined no send leaves, and no look-up.
    if !gate.copy.joined {
        report.refused.push(Refusal::new(crate::words::COPY_NOT_JOINED, "this copy has not joined a live machine; nothing is sent"));
        return report;
    }
    for marker in gate.store.markers(&WORK_INTENT_OPEN) {
        let Some(key) = IntentKey::from_bytes(&marker.key) else {
            report.refused.push(Refusal::new(words::INTENT_UNREADABLE, "a marker of an open intent names no intent"));
            continue;
        };
        if let Err(refusal) = step::step(gate, key, times, &mut report) {
            report.refused.push(refusal);
        }
    }
    report
}

/// The owner's answer about an unknown send: `send_again` (the ask holds a go: it is spent, an
/// unconfirmed try is written off by that owner, the intent is "intent written" and the next
/// `work` sends it under the same id) or not (closed as not confirmed; the hold stays held).
/// `tick` reaches it through [`route_settled`].
pub(crate) fn settle_unknown(gate: &mut Gate, intent: IntentKey, send_again: bool, times: Times) -> Result<Receipt, Refusal> {
    step::settle_unknown(gate, intent, send_again, times)
}

/// For `tick`, per `checkin.settled` marker: `Some` when the ask is the Gate's own about an unknown
/// send (it is settled here, its marker cleared; an ask that still waits is refused and its marker
/// left), `None` when it is another ask (a held act's: `call::resume_held` or `call::drop_held`).
pub(crate) fn route_settled(gate: &mut Gate, ask: AskId, times: Times) -> Option<Result<Receipt, Refusal>> {
    let view = gate.store.snapshot();
    let intent = step::intent_of_ask(&view, &ask)?;
    Some(match step::settled_go(&view, &ask) {
        Ok(Some(go)) => settle_unknown(gate, intent, go, times),
        Ok(None) => Err(Refusal::new(words::ASK_NOT_SETTLED, "the ask about this send still waits")),
        Err(refusal) => Err(refusal),
    })
}

/// For `receive` on a line's issuer (step 3, 1.11: "else when the outcome's row arrives"): once
/// every intent of an act that arrived has an outcome, the move of the act's one hold (settle,
/// give back, or nothing while one is not confirmed). `None`: no hold, or an intent still open.
pub(crate) fn hold_move_for_act(gate: &Gate, view: &dyn View, call: &CallId) -> Result<Option<Batch>, Refusal> {
    let act = rows::intents_of_act(view, call)?;
    let Some(hold) = act.first().and_then(|r| r.hold) else { return Ok(None) };
    let outcomes: Option<Vec<(u16, IntentOutcome)>> = act.iter().map(|r| r.outcome.clone().map(|o| (r.key.number, o))).collect();
    match outcomes {
        Some(outcomes) => step::hold_move(gate, view, &hold, &outcomes).map(Some),
        None => Ok(None),
    }
}

/// The outcomes of an act's outside requests, by number (`None`: not known yet). For a host; a
/// pack's body cannot read them (see the notes, gate-g7-14).
pub fn outcomes_of(view: &dyn View, call: &CallId) -> Result<Vec<(u16, Option<IntentOutcome>)>, Refusal> {
    Ok(rows::intents_of_act(view, call)?.into_iter().map(|r| (r.key.number, r.outcome)).collect())
}
