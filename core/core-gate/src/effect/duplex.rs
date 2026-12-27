//! Broker-held duplex exchange behind an awaited named send (`core_pack_api::outside::duplex`).
//!
//! `SessionBook` owns the run scope, socket generation, lane reservation, cursor handoff, and
//! retirement; the host (`OutsidePort::connect` / `OutsidePort::close_duplex`) owns the actual
//! network connection keyed by `SessionBook` generation.
//!
//! Every authority, route, Grant, `<pack>.servers` binding, `SocketTerms`, login admission, and
//! deadline invariant is checked at admission (`plan_of`), before launch (`launch`), on every
//! warm-socket reuse, before every inbound response and codec step (`pump`), and on any admitted
//! pre-create HTTP fallback (`fallback_to_http`). Policy, authority, binding, and revocation
//! failures NEVER detour to HTTP.

use crate::call::session::{self, Terms, Ticket};
use crate::effect::broker::{self, Leaving};
use crate::effect::rows::{
    IntentKey, IntentOutcome, IntentRow, IntentState, Pending, Released, marker_of, read_intent,
};
use crate::effect::step::named::{Attempt, access, awaited_remaining_ms, issue, quote_for};
use crate::effect::step::{TryAt, land, put_intent, record, refused_before_send};
use crate::effect::{EffectReport, OutsidePort, words};
use crate::host::named::End as NamedEnd;
use crate::live::{self, DuplexPreview};
use crate::types::{CallId, HeldId, Receipt, ReceiptEnd, Times};
use crate::verbs::VerbBody;
use crate::{Gate, budget, call, meter};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_pack_api::outside::duplex::{
    self, CleanEvent, Fallback, Frame, MAX_CURSOR_BYTES, MAX_MESSAGES_PER_STEP, MAX_STATE_BYTES,
    Message, Outcome, StepInput, StepOutput, StepStatus,
};
use core_pack_api::outside::named::{Finished, Reported, Transport};
use core_pack_api::outside::socket::SocketTerms;
use core_rows::form;
use core_rows::store::{Batch, RowKey, View};
use core_secret::broker::PlacedRequest;
use core_secret::custody::CustodyReceipt;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[cfg(test)]
mod tests;

/// Purpose for binding revisions passed to `SessionBook::reserve`.
const PURPOSE_BINDING_REVISION: Purpose = Purpose::new("gate.duplex_binding_revision");
/// Purpose for the immutable logical request digest persisted on `DuplexPlan`.
const PURPOSE_LOGICAL_REQUEST: Purpose = Purpose::new("gate.duplex_logical_request");

/// One event polled non-blockingly from a host-owned [`DuplexConnection`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DuplexEvent {
    /// The socket is open and ready for this call (either freshly upgraded or reusing an existing
    /// warm pooled socket of the same `SessionBook` generation).
    Open { reused: bool },
    /// One complete inbound message received from the far side (raw; the broker strips credentials
    /// before delivering to the pack's `session_step`).
    Message(Message),
    /// This call handle ended. No further events arrive after `End`.
    End(DuplexEnd),
}

/// How a host-owned duplex handle ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DuplexEnd {
    /// The far side closed the WebSocket cleanly between messages (RFC 6455 Close).
    Closed,
    /// Failed before any logical message of this call was written (DNS, TCP, TLS, 101 upgrade,
    /// host does not support duplex, or pooled warm socket already dead before send).
    BeforeCreate { why: String },
    /// Failed after a logical message of this call may have been written.
    CutAfterSend { why: String },
    /// This call handle was cancelled or aborted.
    Cancelled,
}

/// One per-call handle onto a host-owned duplex connection (pooled on the host by `SessionBook`
/// socket generation). All methods must return promptly without blocking the Gate tick.
pub trait DuplexConnection: Send {
    /// Drain all events arrived since the last poll, in order, without blocking.
    fn poll(&mut self) -> Vec<DuplexEvent>;
    /// Enqueue one outbound message for this call without blocking.
    fn send(&mut self, message: Message) -> Result<(), Refusal>;
    /// Detach cleanly after a terminal outcome, leaving the underlying warm socket open in the
    /// host pool until retired or closed by `OutsidePort::close_duplex`.
    fn finish(&mut self);
    /// Abort this call immediately without blocking.
    fn abort(&mut self);
}

impl std::fmt::Debug for dyn DuplexConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("duplex::DuplexConnection")
    }
}

/// Immutable duplex admission plan persisted on `Attempt` before any effect leaves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct DuplexPlan {
    /// Immutable digest of the admitted logical `duplex::Frame` bytes.
    pub request_digest: Id,
    /// Immutable binding revision passed to `SessionBook::reserve`.
    pub binding_revision: Id,
    /// The endpoint's declared HTTP transport (for admitted pre-create fallback verification).
    pub transport: Transport,
    /// Immutable `SocketTerms` admitted from `Endpoint::socket`.
    pub terms: SocketTerms,
    /// Allowed fallback variant on pre-create transport unavailability only.
    pub fallback: Fallback,
    /// Admitted codec identifier within the sending pack.
    pub codec: Name,
    /// Optional predecessor call id for `SessionBook` lane continuity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predecessor: Option<Id>,
    /// Admitted endpoint digest (`Endpoint::digest`).
    pub endpoint_digest: Id,
    /// Admitted step ceiling.
    pub max_steps: u16,
    /// Admitted per-message byte ceiling.
    pub max_message_bytes: u32,
}

/// Durable classification of how a duplex awaited send ended, stored on `Attempt` so
/// `CoreCalls::duplex_outcome` yields the exact typed 5-variant `duplex::Outcome` across reruns
/// and restarts while consuming the one handed answer from `WaitingAct::handed`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum DuplexEndRecord {
    /// Clean terminal (over duplex or via admitted pre-create HTTP fallback).
    Terminal { via_fallback: bool },
    /// Pre-create unavailability before any logical message left.
    Unavailable { word: Name },
    /// Connection or exchange failed after a logical message may have been sent.
    CutAfterSend { word: Name },
    /// Cancelled per call (outer abort, deadline expired, or explicit cancel).
    Cancelled { word: Name },
    /// Unknown outcome (crash recovery after launch, secret withhold, etc.).
    Unknown,
}

/// Verified duplex request before launch or on recheck.
pub(crate) struct CheckedDuplex {
    pub named: broker::named::Checked,
    pub frame: Frame,
    pub terms: SocketTerms,
    pub binding_revision: Id,
}

/// Live in-memory state of one active broker-held duplex awaited send.
pub(crate) struct PendingDuplex {
    permit: super::SendPermit,
    pub plan: DuplexPlan,
    pub frame: Frame,
    pub ticket: Ticket,
    pub conn: Box<dyn DuplexConnection>,
    pub placed: Option<PlacedRequest>,
    pub used: Option<CustodyReceipt>,
    pub preview: Option<DuplexPreview>,
    pub boot: Id,
    pub sources: Vec<(RowKey, Id)>,
    pub opened: bool,
    pub sent_any: bool,
    pub step_count: u16,
    pub codec_state: Vec<u8>,
    pub prior_clean: Vec<u8>,
    pub closed_cleanly: bool,
}

impl Drop for PendingDuplex {
    fn drop(&mut self) {
        if !self.closed_cleanly {
            self.conn.abort();
            if let Some(preview) = &self.preview {
                preview.discard();
            }
        }
        wipe(&mut self.codec_state);
        wipe(&mut self.prior_clean);
    }
}

fn wipe(bytes: &mut [u8]) {
    bytes.fill(0);
    std::hint::black_box(bytes);
}

fn request_digest(bytes: &[u8]) -> Id {
    Id::of(PURPOSE_LOGICAL_REQUEST, &[bytes])
}

/// Computes the opaque `SessionBook` binding revision pinning every authority-bearing property
/// of the admitted duplex request.
fn compute_binding_revision(
    checked: &broker::named::Checked,
    frame: &Frame,
    terms: SocketTerms,
    intent: &IntentRow,
    placed: Option<&(PlacedRequest, CustodyReceipt)>,
) -> Result<Id, Refusal> {
    let login = frame
        .named
        .request
        .login
        .as_ref()
        .map(|l| (l.login, l.account, l.destination.clone()));
    let custody = placed.map(|(p, receipt)| {
        let version = match receipt {
            CustodyReceipt::Used { version, .. } => Some(*version),
            _ => None,
        };
        (p.secret_header().0, version)
    });
    let route = intent.carried.as_ref().map(|c| c.route.clone());
    let mut under = intent.under.clone();
    under.sort_unstable();
    let stored = form::encode(&(
        &checked.pack,
        &checked.verb,
        &intent.port,
        &intent.sent_by,
        &frame.named.key,
        &frame.named.name,
        checked.endpoint.digest,
        terms,
        &frame.named.request.host,
        &frame.named.request.path,
        login,
        custody,
        &frame.session.codec,
        frame.session.max_message_bytes,
        route,
        &under,
    ))
    .map_err(|_| budget::unavailable())?;
    Ok(form::pin_of_stored(PURPOSE_BINDING_REVISION, &stored))
}

/// Verifies a duplex request against Grants, pack ownership, route, clean_request, `<pack>.servers`
/// entry in force, `Endpoint::socket` (`SocketTerms`), declared POST row, Secret login admission,
/// and installed body pin.
pub(crate) fn check_duplex(
    gate: &Gate,
    view: &dyn View,
    intent: &IntentRow,
) -> Result<(CheckedDuplex, Option<(PlacedRequest, CustodyReceipt)>), Refusal> {
    let frame = Frame::read(&intent.request)?;
    let (named, placed) =
        broker::named::verify_named_frame(gate, view, intent, frame.named.clone())?;
    let terms = named.endpoint.socket.ok_or_else(|| {
        Refusal::new(
            words::REQUEST_NOT_DECLARED,
            "the named endpoint offers no socket terms for a duplex session",
        )
    })?;
    let binding_revision =
        compute_binding_revision(&named, &frame, terms, intent, placed.as_ref())?;
    // Verify the installed pack body for this verb is present and matches intent.sent_by when set.
    let body_present = gate.verbs.get(&intent.verb).is_some_and(|v| {
        matches!(&v.body, VerbBody::Pack(body) if intent.sent_by.as_ref().is_none_or(|pin| *pin == body.pin()))
    });
    if !body_present {
        return Err(Refusal::new(
            words::REQUEST_NOT_DECLARED,
            "no matching installed pack body stands for this duplex session",
        ));
    }
    let checked = CheckedDuplex {
        named,
        frame,
        terms,
        binding_revision,
    };
    Ok((checked, placed))
}

/// Builds the immutable [`DuplexPlan`] during `prepare_named` before any effect or I/O.
#[inline(never)]
pub(crate) fn plan_of(
    gate: &Gate,
    view: &dyn View,
    intent: &IntentRow,
) -> Result<(CheckedDuplex, DuplexPlan), Refusal> {
    let (checked, _wiped) = check_duplex(gate, view, intent)?;
    let plan = DuplexPlan {
        request_digest: request_digest(&intent.request),
        binding_revision: checked.binding_revision,
        transport: checked.named.endpoint.transport,
        terms: checked.terms,
        fallback: checked.frame.session.fallback,
        codec: checked.frame.session.codec.clone(),
        predecessor: checked.frame.session.predecessor,
        endpoint_digest: checked.named.endpoint.digest,
        max_steps: checked.frame.session.max_steps,
        max_message_bytes: checked.frame.session.max_message_bytes,
    };
    Ok((checked, plan))
}

/// Re-verifies a duplex request against its persisted immutable [`DuplexPlan`].
fn recheck_duplex(
    gate: &Gate,
    view: &dyn View,
    intent: &IntentRow,
    plan: &DuplexPlan,
) -> Result<(CheckedDuplex, Option<(PlacedRequest, CustodyReceipt)>), Refusal> {
    if request_digest(&intent.request) != plan.request_digest {
        return Err(Refusal::new(
            words::REQUEST_NOT_DECLARED,
            "the logical duplex request changed after admission",
        ));
    }
    let (checked, placed) = check_duplex(gate, view, intent)?;
    let matches_plan = checked.binding_revision == plan.binding_revision
        && checked.named.endpoint.digest == plan.endpoint_digest
        && checked.terms == plan.terms
        && checked.named.endpoint.transport == plan.transport
        && checked.frame.session.fallback == plan.fallback
        && checked.frame.session.codec == plan.codec
        && checked.frame.session.predecessor == plan.predecessor
        && checked.frame.session.max_steps == plan.max_steps
        && checked.frame.session.max_message_bytes == plan.max_message_bytes;
    if !matches_plan {
        return Err(Refusal::new(
            words::REQUEST_NOT_DECLARED,
            "the duplex endpoint, socket terms, or binding changed after admission",
        ));
    }
    Ok((checked, placed))
}

fn terms_of(socket: SocketTerms) -> Terms {
    Terms {
        rotate: u64::from(socket.rotate_ms),
        lifetime: u64::from(socket.lifetime_ms),
        capacity: u16::try_from(socket.max_active).unwrap_or(u16::MAX),
        correlated: socket.stream_lanes,
    }
}

/// Sweeps `SessionBook` retired generations (optionally advancing the book clock to `now_ms`)
/// and closes every retired generation on all host outside ports.
pub(crate) fn sweep_sockets(gate: &mut Gate, now_ms: Option<u64>) {
    let retired = match now_ms {
        Some(now) => session::advance_and_sweep(gate, now),
        None => session::sweep(gate),
    };
    close_generations(gate, &retired);
}

/// Closes currently retired generations on host ports without draining `SessionBook`'s retired
/// list (preserving `SessionBook::sweep` visibility for callers that sweep explicitly).
pub(crate) fn close_retired_on_ports(gate: &Gate) {
    close_generations(gate, session::pending_retired(gate));
}

fn close_generations(gate: &Gate, generations: &[u64]) {
    if generations.is_empty() {
        return;
    }
    let ports: Vec<Arc<dyn OutsidePort + Send + Sync>> =
        gate.ports.outside.values().cloned().collect();
    for &generation in generations {
        for port in &ports {
            port.close_duplex(generation);
        }
    }
}

fn retire_and_close_generation(gate: &mut Gate, generation: u64) {
    let retired = session::retire_generation(gate, generation);
    close_generations(gate, &retired);
    // Always notify ports for `generation` even if it was already removed from SessionBook.
    close_generations(gate, &[generation]);
}

/// Closes all live duplex exchanges and all pooled host sockets on Gate shutdown (`Drop`).
pub(crate) fn shutdown_all(gate: &mut Gate) {
    let live = std::mem::take(&mut gate.sessions.duplex);
    for (_, mut pending) in live {
        pending.conn.abort();
        if let Some(preview) = &pending.preview {
            preview.discard();
        }
        pending.closed_cleanly = true;
    }
    let retired = session::retire_all(gate);
    close_generations(gate, &retired);
}

/// Aborts any live duplex exchange associated with a dropped `WaitingAct`.
pub(crate) fn abort_for_wait(gate: &mut Gate, inner: HeldId) {
    let found = gate
        .sessions
        .duplex
        .keys()
        .copied()
        .find(|key| key.awaited() == inner);
    if let Some(key) = found
        && let Some(mut pending) = gate.sessions.duplex.remove(&key)
    {
        let generation = pending.ticket.socket;
        let correlated = pending.plan.terms.correlated();
        pending.conn.abort();
        if let Some(preview) = &pending.preview {
            preview.discard();
        }
        pending.closed_cleanly = true;
        if correlated {
            session::release_aborted_lane(gate, &pending.ticket);
            sweep_sockets(gate, None);
        } else {
            retire_and_close_generation(gate, generation);
        }
    }
}

trait TermsExt {
    fn correlated(&self) -> bool;
}

impl TermsExt for SocketTerms {
    fn correlated(&self) -> bool {
        self.stream_lanes
    }
}

/// Launches one admitted duplex awaited send from `effect::work`.
#[inline(never)]
pub(crate) fn launch(
    gate: &mut Gate,
    row: IntentRow,
    times: Times,
    report: &mut EffectReport,
) -> Result<(), Refusal> {
    let key = row.key;
    let effect = key.sent_under();
    let view = gate.store.snapshot();
    let attempt = Attempt::get(&view, effect)?;
    let plan = attempt
        .duplex
        .as_deref()
        .cloned()
        .ok_or_else(meter::conflict)?;
    let meter_reading = gate.read_metered(effect, times)?;
    if row.tries != 0
        || row.state != IntentState::IntentWritten
        || meter_reading
            .as_ref()
            .is_some_and(|m| m.stage != meter::Stage::Intended)
    {
        return Err(meter::conflict());
    }
    let lease = meter_reading.as_ref().map(|m| &m.admission.lease);
    if (attempt.amount != 0) != lease.is_some() || lease.map(|l| l.hold) != row.hold {
        return Err(meter::conflict());
    }

    // Check access (Grants, waiting row, read rows, bound envelope, deadline) BEFORE I/O.
    if let Err(r) = access(gate, &row, times) {
        sweep_sockets(gate, Some(times.authority.0));
        let end_rec = if r.word == words::SEND_PAST_DEADLINE {
            DuplexEndRecord::Cancelled {
                word: r.word.clone(),
            }
        } else {
            DuplexEndRecord::Unavailable {
                word: r.word.clone(),
            }
        };
        return finish_before_launch(gate, row, lease, end_rec, false, r, times, report);
    }

    // Re-check exact destination, SocketTerms, route, Grants, login admission, and immutable plan
    // BEFORE I/O (including on a warm socket). No HTTP detour on any failure here!
    let read = gate.read_state(times);
    let (checked, _wiped) = match recheck_duplex(gate, &read.snapshot, &row, &plan) {
        Ok(ok) => ok,
        Err(r) => {
            // If a binding/login/route changed, retire warm sockets of this scope.
            if let Some((wait, _)) = call::read_waiting(&read.snapshot, &row.key.awaited())
                && let Some(scope) = session::scope_of_waiting(gate, &wait)
            {
                let retired = session::retire_scope(gate, &scope);
                close_generations(gate, &retired);
                sweep_sockets(gate, Some(times.authority.0));
            }
            let end_rec = DuplexEndRecord::Unavailable {
                word: r.word.clone(),
            };
            return finish_before_launch(gate, row, lease, end_rec, false, r, times, report);
        }
    };

    let port = match gate.ports.outside.get(&row.port).cloned() {
        Some(port) => port,
        None => {
            let r = budget::unavailable();
            let end_rec = DuplexEndRecord::Unavailable {
                word: r.word.clone(),
            };
            return finish_before_launch(gate, row, lease, end_rec, false, r, times, report);
        }
    };

    // Re-authorize with the trusted issuer & fence the meter BEFORE any I/O.
    // Policy denials NEVER detour to HTTP and mark `denied` so rerun opens policy_hold / stops walk.
    let mut authorize = || -> Result<(), Refusal> {
        let quote = quote_for(port.as_ref(), &read, &row, &checked.named)?;
        let (_, _, fresh) = issue(gate, &read, &row, &checked.named, &quote)?;
        if quote != attempt.quote || fresh.amount != attempt.amount {
            return Err(budget::unavailable());
        }
        if let Some(lease) = lease {
            meter::named::fence(gate, lease, times)?;
        }
        Ok(())
    };
    if let Err(r) = authorize() {
        let end_rec = DuplexEndRecord::Unavailable {
            word: r.word.clone(),
        };
        return finish_before_launch(gate, row, lease, end_rec, true, r, times, report);
    }

    // Uncovered sends consume their single launch durably before calling the port.
    if lease.is_none() {
        let mut started = row.clone();
        started.tries = 1;
        let batch = put_intent(gate, &started)?;
        let clear = marker_of(&read.snapshot, &row.key).into_iter().collect();
        report.receipts.push(land(
            gate,
            &row,
            ReceiptEnd::IntentWritten,
            None,
            batch,
            clear,
            None,
            times,
        )?);
    }
    if port.observes_vault() {
        port.observe_vault(&gate.read_state(times));
    }

    // Reserve a run lane in SessionBook from the waiting act's scope.
    let snap = gate.store.snapshot();
    let scope = call::read_waiting(&snap, &row.key.awaited())
        .and_then(|(wait, _)| session::scope_of_waiting(gate, &wait));
    let Some(scope) = scope else {
        let r = Refusal::new(
            duplex::words::CANCELLED,
            "the run owning this duplex session is no longer active",
        );
        let end_rec = DuplexEndRecord::Cancelled {
            word: r.word.clone(),
        };
        let receipt = finish_duplex(gate, row, end_rec, None, false, times)?;
        report.receipts.push(receipt);
        return Ok(());
    };

    let Some(ticket) = session::reserve(
        gate,
        &scope,
        plan.binding_revision,
        row.key.sent_under(),
        times.authority.0,
        terms_of(plan.terms),
        plan.predecessor,
    ) else {
        let r = Refusal::new(
            duplex::words::UNAVAILABLE,
            "no duplex session lane could be reserved for this run",
        );
        let end_rec = DuplexEndRecord::Unavailable {
            word: r.word.clone(),
        };
        let receipt = finish_duplex(gate, row, end_rec, None, false, times)?;
        report.receipts.push(receipt);
        return Ok(());
    };
    // Close any sockets retired by SessionBook during reserve (e.g. rotated/expired/superseded).
    sweep_sockets(gate, Some(times.authority.0));

    // Re-check and place the login right before calling OutsidePort::connect.
    let snap = gate.store.snapshot();
    let (checked_again, placed) = match recheck_duplex(gate, &snap, &row, &plan) {
        Ok(ok) => ok,
        Err(r) => {
            retire_and_close_generation(gate, ticket.socket);
            let end_rec = DuplexEndRecord::Unavailable {
                word: r.word.clone(),
            };
            let receipt = finish_duplex(gate, row, end_rec, None, false, times)?;
            report.receipts.push(receipt);
            return Ok(());
        }
    };
    let (placed, used) = placed.unzip();
    let mut leaving = Leaving::of(&row);
    leaving.within_ms = awaited_remaining_ms(gate, &snap, &row, times);
    let endpoint = checked_again.named.endpoint.clone();
    let req_frame = checked_again.frame.named.request.clone();
    let max_bytes = plan.max_message_bytes as usize;
    let permit = match broker::intent_permit(gate, &row, times, leaving.within_ms, None) {
        Ok(permit) => permit,
        Err(r) => {
            retire_and_close_generation(gate, ticket.socket);
            let end = DuplexEndRecord::Unavailable {
                word: r.word.clone(),
            };
            return finish_before_launch(gate, row, lease, end, true, r, times, report);
        }
    };
    let connect_result =
        broker::named::wire_for_connect(&leaving, req_frame, placed.as_ref(), |wire| {
            permit.check_port(port.as_ref())?;
            permit.dispatch(|| {
                port.connect(
                    &endpoint,
                    ticket.socket,
                    leaving.sent_under,
                    max_bytes,
                    wire,
                )
            })?
        });

    match connect_result {
        Ok(conn) => {
            report.sends += 1;
            let mut sources = row.read.clone();
            if let Some(bound) = &row.bound {
                sources.push((bound.row.clone(), bound.revision));
            }
            let preview = DuplexPreview::take(gate, key);
            let codec_state = checked_again.frame.session.state.clone();
            gate.sessions.duplex.insert(
                key,
                PendingDuplex {
                    permit,
                    plan,
                    frame: checked_again.frame,
                    ticket,
                    conn,
                    placed,
                    used,
                    preview: Some(preview),
                    boot: gate.boot,
                    sources,
                    opened: false,
                    sent_any: false,
                    step_count: 0,
                    codec_state,
                    prior_clean: Vec::new(),
                    closed_cleanly: false,
                },
            );
            report.waiting.push(key);
            Ok(())
        }
        Err(refusal) => {
            if plan.terms.correlated() && refusal.word != crate::words::NOT_AVAILABLE_HERE {
                session::release_aborted_lane(gate, &ticket);
                sweep_sockets(gate, Some(times.authority.0));
            } else {
                retire_and_close_generation(gate, ticket.socket);
            }
            // Unmodified host (`gate.not_available_here`) is pre-create transport unavailability.
            if refusal.word == crate::words::NOT_AVAILABLE_HERE && plan.fallback == Fallback::Http {
                return fallback_to_http(
                    gate,
                    &permit,
                    row,
                    &checked_again.frame,
                    &plan,
                    None,
                    times,
                    Some(report),
                )
                .map(|_| ());
            }
            permit.finish(super::ReservationEnd::ProvedBeforeSend);
            let end_rec = DuplexEndRecord::Unavailable {
                word: refusal.word.clone(),
            };
            report.refused.push(refusal);
            let receipt = finish_duplex(gate, row, end_rec, None, false, times)?;
            report.receipts.push(receipt);
            Ok(())
        }
    }
}

/// Closes a pre-launch failure before any I/O. If `is_policy_denial`, sets `gate.sessions.denied`
/// so `handover` persists `attempt.denied` for policy hold (no HTTP detour).
#[allow(clippy::too_many_arguments)]
fn finish_before_launch(
    gate: &mut Gate,
    row: IntentRow,
    lease: Option<&meter::Lease>,
    end_rec: DuplexEndRecord,
    is_policy_denial: bool,
    refusal: Refusal,
    times: Times,
    report: &mut EffectReport,
) -> Result<(), Refusal> {
    gate.sessions.duplex_end = Some((row.key, end_rec));
    if is_policy_denial {
        gate.sessions.denied = Some((row.key, refusal.word.clone()));
    }
    let res = if let Some(lease) = lease {
        let end = NamedEnd::BeforeBytes {
            why: refusal.word.to_string(),
        };
        let r = meter::named::finish(gate, lease, &end, &Reported::default(), times);
        report.refused.push(refusal);
        r
    } else {
        refused_before_send(gate, row, TryAt::None, Batch::new(), refusal, times, report)
            .map(|_| ())
    };
    gate.sessions.denied = None;
    gate.sessions.duplex_end = None;
    res
}

/// Falls back ONCE to the admitted HTTP transport of the SAME endpoint and request under the SAME
/// intent and meter lease — ONLY on non-policy pre-create transport unavailability when
/// `plan.fallback == Fallback::Http`. Re-checks exact destination, binding, route, Grants, and
/// login admission right before starting HTTP.
#[allow(clippy::too_many_arguments)]
fn fallback_to_http(
    gate: &mut Gate,
    permit: &super::SendPermit,
    row: IntentRow,
    frame: &Frame,
    plan: &DuplexPlan,
    preview: Option<DuplexPreview>,
    times: Times,
    mut report: Option<&mut EffectReport>,
) -> Result<Option<Receipt>, Refusal> {
    let key = row.key;
    if let Some(preview) = preview {
        preview.restore(gate, key);
    }
    if let Err(r) = access(gate, &row, times) {
        permit.finish(super::ReservationEnd::ProvedBeforeSend);
        live::drop_live_inbox(gate, key);
        let end_rec = if r.word == words::SEND_PAST_DEADLINE {
            DuplexEndRecord::Cancelled { word: r.word }
        } else {
            DuplexEndRecord::Unavailable { word: r.word }
        };
        return finish_duplex(gate, row, end_rec, None, false, times).map(Some);
    }
    let snap = gate.store.snapshot();
    let checked = match recheck_duplex(gate, &snap, &row, plan) {
        Ok((checked, _)) => checked,
        Err(r) => {
            permit.finish(super::ReservationEnd::ProvedBeforeSend);
            live::drop_live_inbox(gate, key);
            let end_rec = DuplexEndRecord::Unavailable { word: r.word };
            return finish_duplex(gate, row, end_rec, None, false, times).map(Some);
        }
    };
    let Some(port) = gate.ports.outside.get(&row.port).cloned() else {
        permit.finish(super::ReservationEnd::ProvedBeforeSend);
        live::drop_live_inbox(gate, key);
        let end_rec = DuplexEndRecord::Unavailable {
            word: budget::unavailable().word,
        };
        return finish_duplex(gate, row, end_rec, None, false, times).map(Some);
    };
    permit.refresh_write_window(gate, Some(times.authority));
    let started = match permit
        .dispatch(|| {
            broker::named::start_checked_frame(
                gate,
                &gate.store.snapshot(),
                &row,
                frame.named.clone(),
                &checked.named,
                port.as_ref(),
            )
        })
        .and_then(|job| job)
    {
        Ok(started) => started,
        Err(r) => {
            permit.finish(super::ReservationEnd::ProvedBeforeSend);
            live::drop_live_inbox(gate, key);
            let end_rec = DuplexEndRecord::Unavailable { word: r.word };
            return finish_duplex(gate, row, end_rec, None, false, times).map(Some);
        }
    };
    let released = Released::default();
    match live::start(gate, key, &frame.named, Box::new(released.clone()), None) {
        Ok(stream) => {
            gate.sessions.named.insert(
                key,
                Pending {
                    started,
                    released,
                    stream,
                },
            );
            if let Some(rep) = report.as_deref_mut() {
                rep.sends += 1;
                rep.waiting.push(key);
            }
            Ok(None)
        }
        Err(r) => {
            permit.finish(super::ReservationEnd::StartedUnknown);
            if let Some(rep) = report.as_deref_mut() {
                rep.refused.push(r);
            }
            finish_duplex(gate, row, DuplexEndRecord::Unknown, None, true, times).map(Some)
        }
    }
}

/// Pumps all live broker-held duplex awaited sends without blocking the tick.
pub(crate) fn pump(gate: &mut Gate, times: Times) -> Vec<Result<Receipt, Refusal>> {
    let mut receipts = Vec::new();
    sweep_sockets(gate, Some(times.authority.0));

    for (key, mut pending) in std::mem::take(&mut gate.sessions.duplex) {
        let mut row = match read_intent(&gate.store.snapshot(), &key) {
            Ok(Some(row)) if row.state != IntentState::Closed => row,
            Ok(_) => {
                pending.permit.finish(super::ReservationEnd::StartedUnknown);
                abort_pending(gate, &mut pending);
                continue;
            }
            Err(r) => {
                pending.permit.finish(super::ReservationEnd::StartedUnknown);
                abort_pending(gate, &mut pending);
                receipts.push(Err(r));
                continue;
            }
        };

        // Check boot, source row marks, access, binding/login recheck, and SessionBook liveness.
        if let Err(stop) = check_live_authority(gate, &row, &pending, times) {
            let sent_any = pending.sent_any;
            let opened = pending.opened;
            let socket_action = authority_stop_socket_action(&stop);
            apply_socket_abort(gate, &mut pending, socket_action);
            if sent_any || opened {
                row.used = pending.used.take();
            }
            pending
                .permit
                .finish(if !sent_any && !matches!(stop, DuplexEndRecord::Unknown) {
                    super::ReservationEnd::ProvedBeforeSend
                } else {
                    super::ReservationEnd::StartedUnknown
                });
            receipts.push(finish_duplex(gate, row, stop, None, sent_any, times));
            continue;
        }

        let events = pending.conn.poll();
        let mut outcome: Option<PumpOutcome> = None;

        for event in events {
            // Recheck authority BEFORE every single response/event!
            if let Err(stop) = check_live_authority(gate, &row, &pending, times) {
                let socket = authority_stop_socket_action(&stop);
                outcome = Some(PumpOutcome::Finish {
                    end_rec: stop,
                    finished: None,
                    sent_any: pending.sent_any,
                    socket,
                    cursor: None,
                });
                break;
            }

            match event {
                DuplexEvent::Open { reused } => {
                    if pending.opened {
                        outcome = Some(PumpOutcome::Finish {
                            end_rec: DuplexEndRecord::Unknown,
                            finished: None,
                            sent_any: pending.sent_any,
                            socket: SocketAction::RetireSocket,
                            cursor: None,
                        });
                        break;
                    }
                    pending.opened = true;
                    let cursor = pending.ticket.cursor.take();
                    if let Some(done) = step_codec(
                        gate,
                        &row,
                        &mut pending,
                        CleanEvent::Opened { reused, cursor },
                        times,
                    ) {
                        outcome = Some(done);
                        break;
                    }
                }
                DuplexEvent::Message(raw_msg) => {
                    if !pending.opened {
                        outcome = Some(PumpOutcome::Finish {
                            end_rec: DuplexEndRecord::Unknown,
                            finished: None,
                            sent_any: pending.sent_any,
                            socket: SocketAction::RetireSocket,
                            cursor: None,
                        });
                        break;
                    }
                    let Some(cleaned) = clean_inbound_message(gate, &mut pending, raw_msg) else {
                        // Secret withheld (single-message or cross-message secret split).
                        outcome = Some(PumpOutcome::Finish {
                            end_rec: DuplexEndRecord::Unknown,
                            finished: None,
                            sent_any: true,
                            socket: SocketAction::RetireSocket,
                            cursor: None,
                        });
                        break;
                    };
                    if let Some(done) = step_codec(
                        gate,
                        &row,
                        &mut pending,
                        CleanEvent::Message(cleaned),
                        times,
                    ) {
                        outcome = Some(done);
                        break;
                    }
                }
                DuplexEvent::End(end) => {
                    outcome = Some(handle_connection_end(gate, &row, &mut pending, end, times));
                    break;
                }
            }
        }

        match outcome {
            None => {
                // Still open and waiting for more messages.
                gate.sessions.duplex.insert(key, pending);
            }
            Some(PumpOutcome::FallbackHttp) => {
                let frame = pending.frame.clone();
                let plan = pending.plan.clone();
                let preview = pending.preview.take();
                if let Some(preview) = &preview {
                    preview.discard();
                }
                let generation = pending.ticket.socket;
                pending.conn.abort();
                pending.closed_cleanly = true;
                retire_and_close_generation(gate, generation);
                match fallback_to_http(
                    gate,
                    &pending.permit,
                    row,
                    &frame,
                    &plan,
                    preview,
                    times,
                    None,
                ) {
                    Ok(Some(receipt)) => receipts.push(Ok(receipt)),
                    Ok(None) => {}
                    Err(r) => receipts.push(Err(r)),
                }
            }
            Some(PumpOutcome::Finish {
                end_rec,
                finished,
                sent_any,
                socket,
                cursor,
            }) => {
                match socket {
                    SocketAction::Keep => {
                        pending.conn.finish();
                        pending.closed_cleanly = true;
                        let ticket = pending.ticket.clone();
                        session::finish(gate, &ticket, cursor);
                        sweep_sockets(gate, Some(times.authority.0));
                    }
                    SocketAction::ReleaseLane | SocketAction::RetireSocket => {
                        apply_socket_abort(gate, &mut pending, socket);
                    }
                }
                if finished.is_some() || sent_any || pending.opened {
                    row.used = pending.used.take();
                }
                use super::ReservationEnd;
                pending.permit.finish(if finished.is_some() {
                    ReservationEnd::Definitive
                } else if !sent_any && !matches!(end_rec, DuplexEndRecord::Unknown) {
                    ReservationEnd::ProvedBeforeSend
                } else {
                    ReservationEnd::StartedUnknown
                });
                receipts.push(finish_duplex(gate, row, end_rec, finished, sent_any, times));
            }
        }
    }

    receipts
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SocketAction {
    Keep,
    ReleaseLane,
    RetireSocket,
}

enum PumpOutcome {
    FallbackHttp,
    Finish {
        end_rec: DuplexEndRecord,
        finished: Option<Finished>,
        sent_any: bool,
        socket: SocketAction,
        cursor: Option<Vec<u8>>,
    },
}

fn authority_stop_socket_action(stop: &DuplexEndRecord) -> SocketAction {
    match stop {
        DuplexEndRecord::Cancelled { word } if *word == words::SEND_PAST_DEADLINE => {
            SocketAction::ReleaseLane
        }
        _ => SocketAction::RetireSocket,
    }
}

fn apply_socket_abort(gate: &mut Gate, pending: &mut PendingDuplex, action: SocketAction) {
    match action {
        SocketAction::ReleaseLane => abort_pending(gate, pending),
        SocketAction::RetireSocket | SocketAction::Keep => retire_pending(gate, pending),
    }
}

fn abort_pending(gate: &mut Gate, pending: &mut PendingDuplex) {
    let generation = pending.ticket.socket;
    let correlated = pending.plan.terms.correlated();
    pending.conn.abort();
    if let Some(preview) = &pending.preview {
        preview.discard();
    }
    pending.closed_cleanly = true;
    if correlated {
        session::release_aborted_lane(gate, &pending.ticket);
        sweep_sockets(gate, None);
    } else {
        retire_and_close_generation(gate, generation);
    }
}

fn retire_pending(gate: &mut Gate, pending: &mut PendingDuplex) {
    let generation = pending.ticket.socket;
    pending.conn.abort();
    if let Some(preview) = &pending.preview {
        preview.discard();
    }
    pending.closed_cleanly = true;
    retire_and_close_generation(gate, generation);
}

/// Checks every live authority invariant before processing an event or writing a message.
fn check_live_authority(
    gate: &Gate,
    row: &IntentRow,
    pending: &PendingDuplex,
    times: Times,
) -> Result<(), DuplexEndRecord> {
    let view = gate.store.snapshot();
    if !pending.permit.authority_valid() {
        return Err(DuplexEndRecord::Unknown);
    }
    if gate.boot != pending.boot
        || pending
            .sources
            .iter()
            .any(|(k, rev)| !call::read_stands(&view, k, rev))
    {
        return Err(if pending.sent_any {
            DuplexEndRecord::Unknown
        } else {
            DuplexEndRecord::Unavailable {
                word: call::nested::bound_row_changed().word,
            }
        });
    }
    if let Err(r) = access(gate, row, times) {
        if r.word == words::SEND_PAST_DEADLINE {
            return Err(DuplexEndRecord::Cancelled { word: r.word });
        }
        return Err(if pending.sent_any {
            DuplexEndRecord::Unknown
        } else {
            DuplexEndRecord::Unavailable { word: r.word }
        });
    }
    if let Err(r) = recheck_duplex(gate, &view, row, &pending.plan) {
        return Err(if pending.sent_any {
            DuplexEndRecord::Unknown
        } else {
            DuplexEndRecord::Unavailable { word: r.word }
        });
    }
    if !session::holds_generation(gate, pending.ticket.socket) {
        return Err(if pending.sent_any {
            DuplexEndRecord::CutAfterSend {
                word: duplex::words::CUT_AFTER_SEND,
            }
        } else {
            DuplexEndRecord::Cancelled {
                word: duplex::words::CANCELLED,
            }
        });
    }
    if pending.permit.call_expired(Some(times.authority)) {
        return Err(DuplexEndRecord::Cancelled {
            word: words::SEND_PAST_DEADLINE,
        });
    }
    if pending.permit.cancellation().stopped() {
        return Err(DuplexEndRecord::Unknown);
    }
    Ok(())
}

/// Strips placed and keystore credentials from a single inbound message AND checks cross-message
/// boundaries against prior cleaned bytes. Returns `None` if Secret withholds or a secret was
/// split across message boundaries.
fn clean_inbound_message(
    gate: &Gate,
    pending: &mut PendingDuplex,
    raw: Message,
) -> Option<Message> {
    let was_text = matches!(&raw, Message::Text(_));
    let cleaned_bytes = broker::released(gate, pending.placed.as_ref(), raw.as_bytes()).ok()?;
    let cleaned_msg = if was_text {
        Message::Text(String::from_utf8(cleaned_bytes.clone()).ok()?)
    } else {
        Message::Binary(cleaned_bytes.clone())
    };
    // Cross-message boundary check: ensure concatenating prior cleaned bytes with this message
    // does not assemble any placed or keystore-known secret across the frame boundary.
    let mut joined = Vec::with_capacity(pending.prior_clean.len() + cleaned_bytes.len());
    joined.extend_from_slice(&pending.prior_clean);
    joined.extend_from_slice(&cleaned_bytes);
    let check = broker::released(gate, pending.placed.as_ref(), &joined).ok();
    let boundary_clean = check.as_deref() == Some(joined.as_slice());
    wipe(&mut joined);
    if !boundary_clean {
        return None;
    }
    extend_wiping(&mut pending.prior_clean, &cleaned_bytes);
    Some(cleaned_msg)
}

fn extend_wiping(buf: &mut Vec<u8>, chunk: &[u8]) {
    if buf.len() + chunk.len() > buf.capacity() {
        let mut next = Vec::with_capacity((buf.len() + chunk.len()).max(buf.capacity() * 2));
        next.extend_from_slice(buf);
        wipe(buf);
        *buf = next;
    }
    buf.extend_from_slice(chunk);
}

fn is_clean_bytes(gate: &Gate, placed: Option<&PlacedRequest>, bytes: &[u8]) -> bool {
    broker::released(gate, placed, bytes).is_ok_and(|out| out == bytes)
}

fn handle_connection_end(
    gate: &Gate,
    row: &IntentRow,
    pending: &mut PendingDuplex,
    end: DuplexEnd,
    times: Times,
) -> PumpOutcome {
    match end {
        DuplexEnd::BeforeCreate { .. } if !pending.sent_any => {
            if pending.plan.fallback == Fallback::Http {
                PumpOutcome::FallbackHttp
            } else {
                PumpOutcome::Finish {
                    end_rec: DuplexEndRecord::Unavailable {
                        word: duplex::words::UNAVAILABLE,
                    },
                    finished: None,
                    sent_any: false,
                    socket: SocketAction::RetireSocket,
                    cursor: None,
                }
            }
        }
        DuplexEnd::BeforeCreate { .. } | DuplexEnd::CutAfterSend { .. } => PumpOutcome::Finish {
            end_rec: DuplexEndRecord::CutAfterSend {
                word: duplex::words::CUT_AFTER_SEND,
            },
            finished: None,
            sent_any: true,
            socket: SocketAction::RetireSocket,
            cursor: None,
        },
        DuplexEnd::Cancelled => PumpOutcome::Finish {
            end_rec: DuplexEndRecord::Cancelled {
                word: duplex::words::CANCELLED,
            },
            finished: None,
            sent_any: pending.sent_any,
            socket: SocketAction::ReleaseLane,
            cursor: None,
        },
        DuplexEnd::Closed => {
            if !pending.opened && !pending.sent_any {
                if pending.plan.fallback == Fallback::Http {
                    return PumpOutcome::FallbackHttp;
                }
                return PumpOutcome::Finish {
                    end_rec: DuplexEndRecord::Unavailable {
                        word: duplex::words::UNAVAILABLE,
                    },
                    finished: None,
                    sent_any: false,
                    socket: SocketAction::RetireSocket,
                    cursor: None,
                };
            }
            match step_codec(gate, row, pending, CleanEvent::Closed, times) {
                Some(PumpOutcome::Finish {
                    end_rec: DuplexEndRecord::Terminal { via_fallback },
                    finished,
                    sent_any,
                    ..
                }) => PumpOutcome::Finish {
                    end_rec: DuplexEndRecord::Terminal { via_fallback },
                    finished,
                    sent_any,
                    socket: SocketAction::RetireSocket,
                    cursor: None,
                },
                Some(PumpOutcome::Finish {
                    end_rec: DuplexEndRecord::Unknown,
                    ..
                }) => PumpOutcome::Finish {
                    end_rec: DuplexEndRecord::Unknown,
                    finished: None,
                    sent_any: true,
                    socket: SocketAction::RetireSocket,
                    cursor: None,
                },
                Some(PumpOutcome::Finish {
                    end_rec: DuplexEndRecord::Cancelled { word },
                    sent_any,
                    ..
                }) => PumpOutcome::Finish {
                    end_rec: DuplexEndRecord::Cancelled { word },
                    finished: None,
                    sent_any,
                    socket: SocketAction::RetireSocket,
                    cursor: None,
                },
                _ => PumpOutcome::Finish {
                    end_rec: if pending.sent_any {
                        DuplexEndRecord::CutAfterSend {
                            word: duplex::words::CUT_AFTER_SEND,
                        }
                    } else {
                        DuplexEndRecord::Unavailable {
                            word: duplex::words::UNAVAILABLE,
                        }
                    },
                    finished: None,
                    sent_any: pending.sent_any,
                    socket: SocketAction::RetireSocket,
                    cursor: None,
                },
            }
        }
    }
}

/// Runs one pure `CompiledBody::session_step` transition, validates all bounds and secret
/// release rules, publishes cleaned progress, writes ordered outbound messages, and returns
/// `Some(PumpOutcome)` when the exchange ends.
fn step_codec(
    gate: &Gate,
    row: &IntentRow,
    pending: &mut PendingDuplex,
    event: CleanEvent,
    times: Times,
) -> Option<PumpOutcome> {
    let is_closed = matches!(event, CleanEvent::Closed);
    if pending.step_count >= pending.plan.max_steps {
        return Some(step_failure(pending.sent_any, duplex::words::STEP));
    }
    let Some(VerbBody::Pack(body)) = gate.verbs.get(&row.verb).map(|v| &v.body) else {
        return Some(step_failure(pending.sent_any, duplex::words::UNKNOWN));
    };
    if row.sent_by.as_ref() != Some(&body.pin()) {
        return Some(step_failure(pending.sent_any, duplex::words::UNKNOWN));
    }

    let input = StepInput {
        frame: &pending.frame,
        step: pending.step_count,
        state: &pending.codec_state,
        event,
    };
    let output: StepOutput = match body.session_step(input) {
        Ok(out) => out,
        Err(refusal) => return Some(step_failure(pending.sent_any, refusal.word)),
    };

    // Validate bounds and pure contract invariants.
    let max_msg = pending.plan.max_message_bytes as usize;
    let valid_bounds = output.send.len() <= MAX_MESSAGES_PER_STEP
        && output.state.len() <= MAX_STATE_BYTES
        && output.send.iter().all(|m| m.len() <= max_msg)
        && (!is_closed
            || (output.send.is_empty() && matches!(output.status, StepStatus::Terminal(_))));
    if !valid_bounds {
        return Some(step_failure(pending.sent_any, duplex::words::STEP));
    }
    if !output
        .send
        .iter()
        .all(|m| is_clean_bytes(gate, pending.placed.as_ref(), m.as_bytes()))
    {
        return Some(PumpOutcome::Finish {
            end_rec: DuplexEndRecord::Unknown,
            finished: None,
            sent_any: true,
            socket: SocketAction::RetireSocket,
            cursor: None,
        });
    }

    // Validate Terminal answer, combined preview cleanliness, and cursor BEFORE flushing preview
    // events or writing any outbound messages.
    if let StepStatus::Terminal(terminal) = &output.status {
        if !is_clean_bytes(gate, pending.placed.as_ref(), &terminal.finished.answer) {
            return Some(PumpOutcome::Finish {
                end_rec: DuplexEndRecord::Unknown,
                finished: None,
                sent_any: true,
                socket: SocketAction::RetireSocket,
                cursor: None,
            });
        }
        if let Some(preview) = &pending.preview
            && preview
                .check_final_with_pieces(
                    gate,
                    pending.placed.as_ref(),
                    &output.progress,
                    &terminal.finished.answer,
                )
                .is_err()
        {
            return Some(PumpOutcome::Finish {
                end_rec: DuplexEndRecord::Unknown,
                finished: None,
                sent_any: true,
                socket: SocketAction::RetireSocket,
                cursor: None,
            });
        }
        if let Some(cursor) = &terminal.cursor
            && (cursor.len() > MAX_CURSOR_BYTES
                || !is_clean_bytes(gate, pending.placed.as_ref(), cursor))
        {
            return Some(PumpOutcome::Finish {
                end_rec: DuplexEndRecord::Unknown,
                finished: None,
                sent_any: true,
                socket: SocketAction::RetireSocket,
                cursor: None,
            });
        }
    }

    // Recheck authority after the codec callback and before publishing progress or writing I/O.
    if let Err(stop) = check_live_authority(gate, row, pending, times) {
        let socket = authority_stop_socket_action(&stop);
        return Some(PumpOutcome::Finish {
            end_rec: stop,
            finished: None,
            sent_any: pending.sent_any,
            socket,
            cursor: None,
        });
    }

    let is_terminal = matches!(output.status, StepStatus::Terminal(_));
    if let Some(mut preview) = pending.preview.take() {
        let allowed = || check_live_authority(gate, row, pending, times).is_ok();
        let published = preview.publish(
            gate,
            pending.placed.as_ref(),
            &allowed,
            output.progress,
            is_terminal,
        );
        pending.preview = Some(preview);
        if published.is_err() {
            return Some(PumpOutcome::Finish {
                end_rec: DuplexEndRecord::Unknown,
                finished: None,
                sent_any: true,
                socket: SocketAction::RetireSocket,
                cursor: None,
            });
        }
    }

    // Write ordered outbound messages on the admitted duplex lane.
    for msg in output.send {
        if let Err(stop) = check_live_authority(gate, row, pending, times) {
            let socket = authority_stop_socket_action(&stop);
            return Some(PumpOutcome::Finish {
                end_rec: stop,
                finished: None,
                sent_any: pending.sent_any,
                socket,
                cursor: None,
            });
        }
        pending
            .permit
            .refresh_write_window(gate, Some(times.authority));
        let queued = pending.permit.dispatch(|| pending.conn.send(msg));
        if let Err(refusal) = queued.and_then(|r| r) {
            return Some(send_failure(pending, refusal));
        }
        pending.sent_any = true;
    }

    pending.step_count = pending.step_count.saturating_add(1);
    wipe(&mut pending.codec_state);
    pending.codec_state = output.state;

    match output.status {
        StepStatus::Continue => None,
        StepStatus::Terminal(terminal) => Some(PumpOutcome::Finish {
            end_rec: DuplexEndRecord::Terminal {
                via_fallback: false,
            },
            finished: Some(terminal.finished),
            sent_any: pending.sent_any,
            socket: if is_closed {
                SocketAction::RetireSocket
            } else {
                SocketAction::Keep
            },
            cursor: if is_closed { None } else { terminal.cursor },
        }),
    }
}

fn send_failure(pending: &PendingDuplex, refusal: Refusal) -> PumpOutcome {
    if refusal.word == duplex::words::CANCELLED {
        return PumpOutcome::Finish {
            end_rec: DuplexEndRecord::Cancelled {
                word: duplex::words::CANCELLED,
            },
            finished: None,
            sent_any: pending.sent_any,
            socket: SocketAction::ReleaseLane,
            cursor: None,
        };
    }
    if !pending.sent_any {
        if pending.plan.fallback == Fallback::Http {
            return PumpOutcome::FallbackHttp;
        }
        let word = if refusal.word == duplex::words::CUT_AFTER_SEND {
            duplex::words::UNAVAILABLE
        } else {
            refusal.word
        };
        return PumpOutcome::Finish {
            end_rec: DuplexEndRecord::Unavailable { word },
            finished: None,
            sent_any: false,
            socket: SocketAction::RetireSocket,
            cursor: None,
        };
    }
    PumpOutcome::Finish {
        end_rec: DuplexEndRecord::CutAfterSend {
            word: duplex::words::CUT_AFTER_SEND,
        },
        finished: None,
        sent_any: true,
        socket: SocketAction::RetireSocket,
        cursor: None,
    }
}

fn step_failure(sent_any: bool, word: Name) -> PumpOutcome {
    let end_rec = if sent_any {
        DuplexEndRecord::CutAfterSend { word }
    } else {
        DuplexEndRecord::Unavailable { word }
    };
    PumpOutcome::Finish {
        end_rec,
        finished: None,
        sent_any,
        socket: SocketAction::ReleaseLane,
        cursor: None,
    }
}

/// Cancels ONE specific awaited duplex call (by its own `CallId` or its outer waiting `CallId`)
/// without disturbing any sibling call.
pub(crate) fn cancel_duplex(
    gate: &mut Gate,
    call: CallId,
    times: Times,
) -> Result<Option<Receipt>, Refusal> {
    let snap = gate.store.snapshot();
    let direct_key = IntentKey { call, number: 0 };
    let key = if gate.sessions.duplex.contains_key(&direct_key)
        || read_intent(&snap, &direct_key)?
            .is_some_and(|r| r.state != IntentState::Closed && Frame::has_tag(&r.request))
    {
        direct_key
    } else if let Some(awaited) = live::awaited_key(&snap, call) {
        awaited
    } else {
        return Ok(None);
    };

    if let Some(mut pending) = gate.sessions.duplex.remove(&key) {
        let sent_any = pending.sent_any;
        let opened = pending.opened;
        pending.permit.finish(if sent_any {
            super::ReservationEnd::StartedUnknown
        } else {
            super::ReservationEnd::ProvedBeforeSend
        });
        abort_pending(gate, &mut pending);
        let Some(mut row) = read_intent(&gate.store.snapshot(), &key)? else {
            return Ok(None);
        };
        if row.state == IntentState::Closed {
            return Ok(None);
        }
        if sent_any || opened {
            row.used = pending.used.take();
        }
        let end_rec = DuplexEndRecord::Cancelled {
            word: duplex::words::CANCELLED,
        };
        return finish_duplex(gate, row, end_rec, None, sent_any, times).map(Some);
    }

    // Verify this is an open duplex intent BEFORE touching `gate.sessions.named`, so calling
    // `cancel_duplex` for a non-duplex awaited HTTP send never removes or orphans it.
    let Some(mut row) = read_intent(&snap, &key)? else {
        return Ok(None);
    };
    if row.state == IntentState::Closed || !Frame::has_tag(&row.request) {
        return Ok(None);
    }
    let effect = key.sent_under();
    let attempt = Attempt::get(&snap, effect)?;
    if attempt.duplex.is_none() {
        return Ok(None);
    }

    // If this duplex call already fell back to HTTP, cancel that live HTTP fallback job too.
    if let Some(mut fallback) = gate.sessions.named.remove(&key) {
        if let Some(permit) = &fallback.started.permit {
            permit.finish(super::ReservationEnd::StartedUnknown);
        }
        row.used = fallback.started.used.take();
        drop(fallback);
        let end_rec = DuplexEndRecord::Cancelled {
            word: duplex::words::CANCELLED,
        };
        return finish_duplex(gate, row, end_rec, None, true, times).map(Some);
    }

    // Not launched yet (or already fenced): cancel durably!
    let end_rec = DuplexEndRecord::Cancelled {
        word: duplex::words::CANCELLED,
    };
    let sent_any = row.tries > 0
        || gate
            .read_metered(effect, times)?
            .is_some_and(|m| m.stage != meter::Stage::Intended);
    finish_duplex(gate, row, end_rec, None, sent_any, times).map(Some)
}

/// Commits the final durable outcome of a duplex awaited send (settling or returning Line holds,
/// persisting `Attempt::duplex_end`, and waking the waiting act with its one-shot handed answer).
pub(crate) fn finish_duplex(
    gate: &mut Gate,
    mut row: IntentRow,
    end_rec: DuplexEndRecord,
    finished: Option<Finished>,
    sent_any: bool,
    times: Times,
) -> Result<Receipt, Refusal> {
    let effect = row.key.sent_under();
    let mut attempt = Attempt::get(&gate.store.snapshot(), effect)?;
    let (meter_end, intent_outcome) = match (&end_rec, finished) {
        (DuplexEndRecord::Terminal { .. }, Some(done)) => {
            attempt.reported = done.reported;
            (
                NamedEnd::Answered,
                IntentOutcome::Sent {
                    answer: done.answer,
                },
            )
        }
        (DuplexEndRecord::Unavailable { word }, _) => (
            NamedEnd::BeforeBytes {
                why: word.to_string(),
            },
            IntentOutcome::Failed {
                word: word.clone(),
                why: "the duplex session ended before sending".into(),
                before_send: true,
            },
        ),
        (DuplexEndRecord::Cancelled { word }, _) if !sent_any => (
            NamedEnd::BeforeBytes {
                why: word.to_string(),
            },
            IntentOutcome::Failed {
                word: word.clone(),
                why: "the duplex session was cancelled before sending".into(),
                before_send: true,
            },
        ),
        (
            DuplexEndRecord::Cancelled { .. }
            | DuplexEndRecord::CutAfterSend { .. }
            | DuplexEndRecord::Unknown,
            _,
        ) => (NamedEnd::Unknown, IntentOutcome::NotConfirmed),
        (DuplexEndRecord::Terminal { .. }, None) => {
            (NamedEnd::Unknown, IntentOutcome::NotConfirmed)
        }
    };

    if let Some(m) = gate.read_metered(effect, times)?
        && m.stage != meter::Stage::Settled
    {
        if matches!(meter_end, NamedEnd::BeforeBytes { .. }) {
            gate.sessions.duplex_end = Some((row.key, end_rec));
            let res = meter::named::finish(
                gate,
                &m.admission.lease,
                &meter_end,
                &Reported::default(),
                times,
            );
            gate.sessions.duplex_end = None;
            res?;
            let reading = gate
                .read_metered(effect, times)?
                .ok_or_else(meter::conflict)?;
            return reading.receipts.last().cloned().ok_or_else(meter::conflict);
        }
        meter::named::finish(
            gate,
            &m.admission.lease,
            &meter_end,
            &attempt.reported,
            times,
        )?;
    }

    row.tries = 1;
    if row.hold.is_some() {
        attempt.reported = Reported::default();
    }
    attempt.proof = None;
    attempt.duplex_end = Some(end_rec);
    let batch = attempt.write(&gate.store.snapshot())?;
    record(
        gate,
        row,
        TryAt::None,
        intent_outcome,
        batch,
        Vec::new(),
        times,
        &mut EffectReport::default(),
    )
}

/// Maps persisted `Attempt::duplex_end` + `IntentRow::outcome` + handed answer into the typed
/// 5-variant `duplex::Outcome` for `CoreCalls::duplex_outcome`.
#[inline(never)]
pub(crate) fn answer_of(gate: &Gate, key: IntentKey, answer: Option<&[u8]>) -> Option<Outcome> {
    let view = gate.store.snapshot();
    let row = read_intent(&view, &key).ok()??;
    let attempt = Attempt::get(&view, key.sent_under()).ok()?;
    attempt.duplex.as_ref()?;
    match attempt.duplex_end {
        Some(DuplexEndRecord::Terminal { .. }) => {
            if !matches!(row.outcome, Some(IntentOutcome::Sent { .. })) {
                return None;
            }
            let reported = if row.hold.is_some() {
                let (_, intent, facts) = meter::named::read(gate, key.sent_under()).ok()??;
                (intent == key).then_some(facts.reported)?
            } else {
                attempt.reported
            };
            Some(Outcome::Terminal(Finished {
                answer: answer?.to_vec(),
                reported,
            }))
        }
        Some(DuplexEndRecord::Unavailable { word }) => Some(Outcome::Unavailable { word }),
        Some(DuplexEndRecord::CutAfterSend { word }) => Some(Outcome::CutAfterSend { word }),
        Some(DuplexEndRecord::Cancelled { word }) => Some(Outcome::Cancelled { word }),
        Some(DuplexEndRecord::Unknown) => Some(Outcome::Unknown),
        None => match row.outcome? {
            IntentOutcome::Sent { .. } => None,
            IntentOutcome::Failed {
                word,
                before_send: true,
                ..
            } => Some(Outcome::Unavailable { word }),
            IntentOutcome::Failed {
                word,
                before_send: false,
                ..
            } => Some(Outcome::CutAfterSend { word }),
            IntentOutcome::NotConfirmed => Some(Outcome::Unknown),
        },
    }
}
