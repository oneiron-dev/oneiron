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
//!   [`read_outside_of_act`] is the same with the act's hold and the rows it read, for a PAID read (need WEB-N2):
//!   sent once for its act, whose row ([`PaidRead`]) hands an act run again the first answer.
//! - [`work`]`(gate, times)`: once per tick; [`work_report`] gives the same with what waits, what
//!   is not available here, what the fence stopped, and the count of sends and look-ups.
//! - [`route_settled`]`(gate, ask, times)`: `tick` calls it FIRST for every `checkin.settled`
//!   marker. `Some(..)`: the ask was the Gate's own ask about an unknown send and is settled here
//!   ([`settle_unknown`]; the marker is cleared in that commit). `None`: not an intent's ask; hand
//!   it to `call::resume_held` / `call::drop_held`.
//! - [`settle_unknown`]`(gate, intent, decision, times)`: the owner's proved decision.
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

pub mod broker;
pub mod duplex;
mod paid;
pub mod plain_read;
mod read;
pub(crate) mod renewal;
pub mod rows;
mod step;
#[cfg(test)]
mod tests;

pub use core_checkin::ask::UnknownSendSettlement;
pub use paid::{FirstAnswer, PaidRead, paid_read_of};
pub use rows::{
    AskRef, Bound, Carried, CarriedRow, IntentKey, IntentOutcome, IntentRow, IntentState, LoginUse, ReadLeft, RequestFrame, WireRequest, reads_left_of,
};

use crate::Gate;
use crate::host::named;
use crate::kinds::WORK_INTENT_OPEN;
use crate::life::{ActMove, ActState, GATE_LIFE};
use crate::types::{ActHeader, CallId, HeldId, Origin, Receipt, Times};
use core_checkin::{AskId, AskState, TABLE_ASK};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_pack_api::outside::named::Endpoint;
use core_rows::store::{Batch, Expected, View};
use plain_read::PlainRead;
use rows::{intent_draft, request_digest};

pub(crate) use broker::{clean_request, declared, declared_by};
#[cfg(feature = "opened_for_its_tests")]
#[doc(hidden)]
pub use read::read_outside;
#[cfg(all(test, not(feature = "opened_for_its_tests")))]
pub(crate) use read::read_outside;
pub(crate) use paid::{
    may_have_paid, paid_read_admit, paid_read_landed, paid_read_pricing, scrub_paid_read_answer,
};
pub(crate) use read::{OfItsAct, read_outside_of_act};
pub(crate) use step::named::PrepareError;
pub(crate) use rows::settle_proposal_hold;
pub(crate) use step::{end_unconfirmed, proved_unsent, this_machine, verified_limits};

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
    /// The operation declares a look-up (`PortOperation::look_up`); `None`: a request a step of the Gate's own made.
    pub look_up: Option<bool>,
    /// The operation is declared never sent a second time (`Declaration::never_sent_again`, need BROWSER-N6).
    pub never_sent_again: bool,
    /// The deadline the caller stated for an awaited send (`PortCall::until`, need MW-16).
    pub until: Option<core_rows::scope::Moment>,
}

impl OutsideRequest {
    /// A request of no declared operation, bound to no envelope.
    pub fn new(port: Name, request: Vec<u8>) -> OutsideRequest {
        OutsideRequest { port, request, operation: None, safe_to_repeat: None, bound: None, look_up: None, never_sent_again: false, until: None }
    }
}


// The job and the socket can outlive the borrow of the Gate. Only this process-local
// handle crosses that boundary; it is never serialized into a wire request.
mod egress {
    use super::*;
    use crate::{TakeoverMode, VaultAuthority, VaultFence};
    use core_rows::scope::Moment;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, Weak};
    use std::time::{Duration, Instant};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct SendBinding {
        pub vault: core_vault::VaultId,
        pub term: u64,
        pub executor: Id,
        pub executor_epoch: u64,
        pub sender_epoch: u64,
        pub slot: Id,
        pub attempt: u32,
        pub request: Id,
        pub expires: Moment,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum EgressEvidence {
        Witnessed(VaultFence),
        /// No partition proof. Quarantine an unresolved tail until contract
        /// lookup or explicit settlement; this is not exactly-once delivery.
        LocalUnproved {
            from: Moment,
            until: Moment,
        },
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ReservationEnd {
        ProvedBeforeSend,
        StartedUnknown,
        Definitive,
    }

    type Hook = Box<dyn FnOnce() + Send>;
    type Settlement = Box<dyn FnOnce(ReservationEnd) + Send>;

    /// A host can stop a worker, never grant permission. Registration racing
    /// cancellation either joins the drain or runs immediately on the caller.
    #[derive(Clone)]
    pub struct Cancellation(Arc<Mutex<Option<Vec<Hook>>>>);

    impl Cancellation {
        pub fn open() -> Self {
            Self(Arc::new(Mutex::new(Some(Vec::new()))))
        }

        pub fn stopped(&self) -> bool {
            self.0.lock().unwrap().is_none()
        }

        pub fn register(&self, hook: impl FnOnce() + Send + 'static) {
            let mut hooks = self.0.lock().unwrap();
            if let Some(live) = hooks.as_mut() {
                live.push(Box::new(hook));
            } else {
                drop(hooks);
                hook();
            }
        }

        pub fn stop(&self) {
            let hooks = self.0.lock().unwrap().take();
            for hook in hooks.into_iter().flatten() {
                hook();
            }
        }
    }

    struct AuthorityWatch {
        home: Option<core_machine::MachineId>,
        store: Mutex<Option<core_store::Store>>,
        revisions: Vec<(RowKey, Option<Id>)>,
        snapshot_expires: Option<Moment>,
        snapshot_deadline: Option<Instant>,
        witness_until: Option<Moment>,
        witness_deadline: Option<Instant>,
        cancel: Cancellation,
        grants: Mutex<Vec<Weak<Grant>>>,
    }

    impl AuthorityWatch {
        fn attach(&self, grant: &Arc<Grant>) {
            let mut grants = self.grants.lock().unwrap();
            grants.retain(|w| {
                w.upgrade()
                    .is_some_and(|g| !g.finished.load(Ordering::Acquire))
            });
            grants.push(Arc::downgrade(grant));
            drop(grants);
            if self.cancel.stopped() {
                SendPermit(Arc::clone(grant)).revoke();
            }
        }

        fn revoke(&self) {
            self.cancel.stop();
            // A worker may keep the watch alive, but not the Store's writer lock.
            let _ = self.store.lock().unwrap_or_else(|e| e.into_inner()).take();
            let grants = std::mem::take(&mut *self.grants.lock().unwrap());
            for grant in grants.into_iter().filter_map(|w| w.upgrade()) {
                if !grant.finished.load(Ordering::Acquire) {
                    SendPermit(grant).revoke();
                }
            }
        }

        fn valid(&self) -> bool {
            if self.cancel.stopped() {
                return false;
            }
            let now = Instant::now();
            if self.snapshot_deadline.is_some_and(|d| now >= d)
                || self.witness_deadline.is_some_and(|d| now >= d)
            {
                self.revoke();
                return false;
            }
            // Also check the live Store, including between a Setting commit and
            // the host-call notification. Never rely on the admission snapshot.
            let view = {
                let store = self.store.lock().unwrap_or_else(|e| e.into_inner());
                let Some(store) = store.as_ref() else {
                    return false;
                };
                store.snapshot()
            };
            if self
                .revisions
                .iter()
                .any(|(k, v)| view.get(k).map(|r| r.version()) != *v)
            {
                self.revoke();
                return false;
            }
            !self.cancel.stopped()
        }

        fn recheck(&self, gate: &Gate, at: Option<Moment>) -> bool {
            if self.home != gate.folded.machine.effective_home()
                || gate
                    .home_authority
                    .invalidated
                    .is_some_and(|reason| reason != crate::AuthorityInvalidation::Open)
                || gate
                    .authority_snapshot()
                    .is_some_and(|s| s.state == crate::HomeLinkState::Away)
                || at.is_some_and(|at| {
                    self.snapshot_expires.is_some_and(|end| at >= end)
                        || self.witness_until.is_some_and(|end| at >= end)
                })
                || !self.valid()
            {
                self.revoke();
                return false;
            }
            true
        }
    }

    /// Process-local handle tracking real Gate authority (independent of any one
    /// call's deadline or clean end). Used by pooled sockets to stay open across
    /// idle periods and warm reuse while still closing immediately on real revocation.
    #[derive(Clone)]
    pub struct AuthorityGuard(Arc<AuthorityWatch>);

    impl AuthorityGuard {
        pub fn valid(&self) -> bool {
            self.0.valid()
        }

        pub fn cancellation(&self) -> Cancellation {
            self.0.cancel.clone()
        }

        pub fn same(&self, other: &Self) -> bool {
            Arc::ptr_eq(&self.0, &other.0)
        }
    }

    struct WriteWindow {
        expires: Moment,
        deadline: Instant,
    }

    struct Grant {
        authority: Arc<AuthorityWatch>,
        binding: SendBinding,
        evidence: EgressEvidence,
        witness: Option<Arc<dyn VaultAuthority + Send + Sync>>,
        call_expires: Option<Moment>,
        call_deadline: Option<Instant>,
        write_window: Mutex<WriteWindow>,
        cancel: Cancellation,
        finished: AtomicBool,
        captured: AtomicBool,
        settlement: Mutex<Vec<Settlement>>,
    }

    impl Drop for Grant {
        fn drop(&mut self) {
            for hook in self.settlement.get_mut().unwrap().drain(..) {
                hook(ReservationEnd::StartedUnknown);
            }
        }
    }

    #[derive(Clone)]
    pub struct SendPermit(Arc<Grant>);

    // Dynamic extent of a synchronous port invocation, including forwarding
    // adapters. Deferred ports capture a clone explicitly BEFORE enqueueing.
    thread_local! {
        static CURRENT: std::cell::RefCell<Option<SendPermit>> = const {
            std::cell::RefCell::new(None)
        };
    }

    impl SendPermit {
        /// A port that defers any work must capture the grant before returning.
        /// Remember even a short-lived capture: a worker that already finished
        /// is still subject to the same check when its callback arrives.
        pub fn current() -> Option<Self> {
            let grant = CURRENT.with_borrow(Clone::clone)?;
            grant.0.captured.store(true, Ordering::Relaxed);
            Some(grant)
        }

        pub(super) fn captured(&self) -> bool {
            self.0.captured.load(Ordering::Relaxed)
        }

        pub(super) fn check_current(port: &dyn OutsidePort) -> Result<(), Refusal> {
            let grant = CURRENT.with_borrow(Clone::clone);
            grant.map_or(Ok(()), |p| p.check_port(port))
        }

        pub fn binding(&self) -> SendBinding {
            self.0.binding
        }

        pub(super) fn check_port(&self, port: &dyn OutsidePort) -> Result<(), Refusal> {
            if !self.valid() || (self.0.witness.is_some() && !port.serialized_egress()) {
                return Err(stale_epoch());
            }
            Ok(())
        }

        pub fn evidence(&self) -> EgressEvidence {
            self.0.evidence
        }

        pub fn cancellation(&self) -> Cancellation {
            self.0.cancel.clone()
        }

        /// Real Gate authority cancellation: fires on term/home change, invalidation,
        /// live Store revision change, witness cut/expiry, or `Gate` drop — never on
        /// one call ending cleanly or hitting its own deadline.
        pub fn authority_cancellation(&self) -> Cancellation {
            self.0.authority.cancel.clone()
        }

        /// True while real Gate authority still stands (independent of per-call
        /// deadline, clean call end, or initial `policy.lease_ms` / `tr.lease_end()`).
        pub fn authority_valid(&self) -> bool {
            self.0.authority.valid()
        }

        /// Handle to the shared authority watch backing this permit.
        pub fn authority(&self) -> AuthorityGuard {
            AuthorityGuard(Arc::clone(&self.0.authority))
        }

        /// True while an already-dispatched call's authority and call deadline still
        /// stand (does not cut in-flight response reading on `policy.lease_ms`).
        pub fn in_flight_valid(&self) -> bool {
            if !self.authority_valid() || self.0.cancel.stopped() {
                return false;
            }
            if self.0.call_deadline.is_some_and(|d| Instant::now() >= d) {
                self.cancel_call();
                return false;
            }
            true
        }

        pub(super) fn call_expired(&self, at: Option<Moment>) -> bool {
            self.0.call_deadline.is_some_and(|d| Instant::now() >= d)
                || at.is_some_and(|at| self.0.call_expires.is_some_and(|end| at >= end))
        }

        /// Reserve at dispatch. Only ProvedBeforeSend allows unconditional return.
        pub fn on_result(&self, hook: impl FnOnce(ReservationEnd) + Send + 'static) {
            self.0.settlement.lock().unwrap().push(Box::new(hook));
        }

        pub(super) fn finish(&self, end: ReservationEnd) {
            self.0.finished.store(true, Ordering::Release);
            if let Some(hooks) = self.0.cancel.0.lock().unwrap().as_mut() {
                hooks.clear();
            }
            let hooks = std::mem::take(&mut *self.0.settlement.lock().unwrap());
            for hook in hooks {
                hook(end);
            }
        }

        fn revoke(&self) {
            self.0.cancel.stop();
            self.finish(ReservationEnd::StartedUnknown);
        }

        fn cancel_call(&self) {
            self.0.cancel.stop();
        }

        /// Refreshes the outbound write lease window while authority stands, never
        /// extending past `snapshot.expires_at`, `proof.until`, or this call's deadline.
        pub(super) fn refresh_write_window(&self, gate: &Gate, at: Option<Moment>) {
            if self.0.finished.load(Ordering::Acquire)
                || !self.0.authority.recheck(gate, at)
                || self.0.cancel.stopped()
            {
                return;
            }
            if self.call_expired(at) {
                self.cancel_call();
                return;
            }
            let now = Instant::now();
            let policy = crate::switch::policy(gate);
            let mut ms = policy.lease_ms;
            if let Some(dl) = self.0.call_deadline {
                let left = dl.saturating_duration_since(now).as_millis();
                ms = ms.min(u64::try_from(left).unwrap_or(u64::MAX));
            }
            if let Some(dl) = self.0.authority.snapshot_deadline {
                let left = dl.saturating_duration_since(now).as_millis();
                ms = ms.min(u64::try_from(left).unwrap_or(u64::MAX));
            }
            if let Some(dl) = self.0.authority.witness_deadline {
                let left = dl.saturating_duration_since(now).as_millis();
                ms = ms.min(u64::try_from(left).unwrap_or(u64::MAX));
            }
            if let Some(at) = at {
                if let Some(end) = self.0.call_expires {
                    ms = ms.min(end.0.saturating_sub(at.0));
                }
                if let Some(end) = self.0.authority.snapshot_expires {
                    ms = ms.min(end.0.saturating_sub(at.0));
                }
                if let Some(end) = self.0.authority.witness_until {
                    ms = ms.min(end.0.saturating_sub(at.0));
                }
            }
            if ms == 0 {
                return;
            }
            let mut win = self.0.write_window.lock().unwrap();
            if let Some(at) = at {
                let next_expires = Moment(at.0.saturating_add(ms));
                if next_expires > win.expires {
                    win.expires = next_expires;
                }
            }
            if let Some(next_deadline) = now.checked_add(Duration::from_millis(ms))
                && next_deadline > win.deadline
            {
                win.deadline = next_deadline;
            }
        }

        /// True while new outbound bytes may be emitted under this permit: enforces
        /// real authority, per-call cancellation/deadline, and the write lease window.
        pub fn write_valid(&self) -> bool {
            if !self.in_flight_valid() {
                return false;
            }
            Instant::now() < self.0.write_window.lock().unwrap().deadline
        }

        pub fn valid(&self) -> bool {
            self.write_valid()
        }

        pub fn dispatch<T>(&self, f: impl FnOnce() -> T) -> Result<T, Refusal> {
            struct Restore(Option<SendPermit>);
            impl Drop for Restore {
                fn drop(&mut self) {
                    CURRENT.set(self.0.take());
                }
            }
            if !self.valid() {
                return Err(stale_epoch());
            }
            let _restore = Restore(CURRENT.replace(Some(self.clone())));
            Ok(f())
        }

        /// The closure is the transport operation, not a preflight or enqueue.
        /// A witnessed cut serializes with it even if the caller was descheduled
        /// after valid(). Local revocation also shuts down the registered socket.
        pub fn present<T>(&self, write: impl FnOnce() -> T) -> Option<T> {
            if !self.write_valid() {
                return None;
            }
            let EgressEvidence::Witnessed(lease) = self.evidence() else {
                return Some(write());
            };
            let mut write = Some(write);
            let mut invoked = false;
            let mut result = None;
            self.0
                .witness
                .as_ref()?
                .present(&lease, &self.binding(), &mut || {
                    invoked = true;
                    if let Some(write) = write.take()
                        && self.write_valid()
                    {
                        result = Some(write());
                    }
                });
            if result.is_none() {
                if !invoked || !self.authority_valid() {
                    self.0.authority.revoke();
                } else {
                    self.cancel_call();
                }
            }
            result
        }
    }

    #[derive(Default)]
    pub(crate) struct SendFence {
        authorities: Mutex<Vec<Weak<AuthorityWatch>>>,
        live: Mutex<Vec<Weak<Grant>>>,
        pub(super) beside: std::collections::BTreeMap<Id, super::step::PendingSend>,
    }

    impl Drop for SendFence {
        fn drop(&mut self) {
            self.revoke();
        }
    }

    impl SendFence {
        fn active_authorities(&self) -> Vec<Arc<AuthorityWatch>> {
            let mut list = self.authorities.lock().unwrap();
            list.retain(|a| a.strong_count() > 0);
            list.iter().filter_map(Weak::upgrade).collect()
        }

        fn active(&self) -> Vec<SendPermit> {
            let mut live = self.live.lock().unwrap();
            live.retain(|p| {
                p.upgrade()
                    .is_some_and(|g| !g.finished.load(Ordering::Acquire))
            });
            live.iter()
                .filter_map(Weak::upgrade)
                .filter(|g| !g.finished.load(Ordering::Acquire))
                .map(SendPermit)
                .collect()
        }

        pub(crate) fn revoke(&self) {
            for auth in self.active_authorities() {
                auth.revoke();
            }
            for permit in self.active() {
                permit.revoke();
            }
        }

        pub(crate) fn recheck(&self, gate: &Gate, at: Option<Moment>) {
            for auth in self.active_authorities() {
                auth.recheck(gate, at);
            }
            for p in self.active() {
                if !p.authority_valid() {
                    p.revoke();
                } else if p.call_expired(at) {
                    p.cancel_call();
                } else {
                    p.refresh_write_window(gate, at);
                }
            }
        }
    }

    impl Gate {
        #[allow(clippy::too_many_arguments)]
        pub(crate) fn send_permit(
            &self,
            slot: Id,
            attempt: u32,
            request: Id,
            sender_epoch: u64,
            times: Times,
            within_ms: Option<u64>,
            running: Option<&core_run::TryRow>,
        ) -> Result<SendPermit, Refusal> {
            use core_setting::{SettingPlace, pin_value_row_key, value_row_key};
            if self
                .home_authority
                .invalidated
                .is_some_and(|reason| reason != crate::AuthorityInvalidation::Open)
                || self
                    .authority_snapshot()
                    .is_some_and(|s| s.state == crate::HomeLinkState::Away)
            {
                return Err(stale_epoch());
            }
            let snapshot = self.authority_snapshot();
            let at = times.authority;
            let lease = self.home_authority.egress;
            let policy = crate::switch::policy(self);
            let mut ms = policy.lease_ms.min(within_ms.unwrap_or(u64::MAX));
            if let Some(tr) = running {
                let end = tr.lease_end().ok_or_else(stale_epoch)?;
                ms = ms.min(end.0.saturating_sub(times.recording.0));
            }
            let snapshot_expires = snapshot.and_then(|s| s.expires_at);
            if let Some(end) = snapshot_expires {
                ms = ms.min(end.0.saturating_sub(at.0));
            }
            let witness_until = lease.map(|l| l.until);
            if let Some(proof) = lease {
                if at < proof.from || snapshot.is_some_and(|s| s.home_term != proof.term) {
                    return Err(stale_epoch());
                }
                ms = ms.min(proof.until.0.saturating_sub(at.0));
            } else if policy.takeover_mode == TakeoverMode::StrictWitness
                || self.home_authority.witness.is_some()
            {
                return Err(Refusal::new(
                    crate::switch::words::UNPROVED,
                    "no current serialized egress lease",
                ));
            }
            let expires = Moment(at.0.saturating_add(ms));
            if at >= expires {
                return Err(stale_epoch());
            }
            let now = Instant::now();
            let write_deadline = now
                .checked_add(Duration::from_millis(ms))
                .ok_or_else(stale_epoch)?;
            let call_expires = within_ms.map(|w| Moment(at.0.saturating_add(w)));
            let call_deadline = within_ms.and_then(|w| now.checked_add(Duration::from_millis(w)));
            let snapshot_deadline = snapshot_expires
                .and_then(|end| now.checked_add(Duration::from_millis(end.0.saturating_sub(at.0))));
            let witness_deadline = witness_until
                .and_then(|end| now.checked_add(Duration::from_millis(end.0.saturating_sub(at.0))));
            let binding = SendBinding {
                vault: self
                    .folded
                    .vault
                    .vault()
                    .unwrap_or(core_vault::VaultId(self.copy.storage)),
                term: lease.map_or_else(|| snapshot.map_or(0, |s| s.home_term), |l| l.term),
                executor: self.machine,
                executor_epoch: running.map_or_else(
                    || snapshot.map_or(0, |s| s.executor_epoch),
                    |t| t.reference().fence,
                ),
                sender_epoch,
                slot,
                attempt,
                request,
                expires,
            };
            let mut keys = vec![
                value_row_key(&ACCOUNT_SENDERS, &SettingPlace::Vault),
                pin_value_row_key(&ACCOUNT_SENDERS, &SettingPlace::Vault),
            ];
            for place in [SettingPlace::Vault, SettingPlace::Machine(self.machine)] {
                keys.push(value_row_key(&crate::tables::keys::TAKEOVER_MODE, &place));
                keys.push(pin_value_row_key(&crate::tables::keys::TAKEOVER_MODE, &place));
            }
            let view = self.store.snapshot();
            let revisions: Vec<(RowKey, Option<Id>)> = keys
                .into_iter()
                .map(|k| {
                    let version = view.get(&k).map(|r| r.version());
                    (k, version)
                })
                .collect();
            let home = self.folded.machine.effective_home();
            let reused = {
                let mut authorities = self.send_fence.authorities.lock().unwrap();
                authorities.retain(|a| a.strong_count() > 0);
                authorities
                    .iter()
                    .rev()
                    .filter_map(Weak::upgrade)
                    .find(|w| {
                        !w.cancel.stopped()
                            && w.home == home
                            && w.revisions == revisions
                            && w.snapshot_expires == snapshot_expires
                            && w.witness_until == witness_until
                    })
            };
            let authority = match reused {
                Some(w) if w.valid() => w,
                _ => {
                    let w = Arc::new(AuthorityWatch {
                        home,
                        store: Mutex::new(Some(self.store.clone())),
                        revisions,
                        snapshot_expires,
                        snapshot_deadline,
                        witness_until,
                        witness_deadline,
                        cancel: Cancellation::open(),
                        grants: Mutex::default(),
                    });
                    let mut authorities = self.send_fence.authorities.lock().unwrap();
                    authorities.retain(|a| a.strong_count() > 0);
                    authorities.push(Arc::downgrade(&w));
                    w
                }
            };
            let grant = Arc::new(Grant {
                authority: Arc::clone(&authority),
                binding,
                evidence: lease.map_or(
                    EgressEvidence::LocalUnproved {
                        from: at,
                        until: expires,
                    },
                    EgressEvidence::Witnessed,
                ),
                witness: self.home_authority.witness.clone(),
                call_expires,
                call_deadline,
                write_window: Mutex::new(WriteWindow {
                    expires,
                    deadline: write_deadline,
                }),
                cancel: Cancellation::open(),
                finished: AtomicBool::new(false),
                captured: AtomicBool::new(false),
                settlement: Mutex::default(),
            });
            authority.attach(&grant);
            let mut live = self.send_fence.live.lock().unwrap();
            live.retain(|p| {
                p.upgrade()
                    .is_some_and(|g| !g.finished.load(Ordering::Acquire))
            });
            live.push(Arc::downgrade(&grant));
            Ok(SendPermit(grant))
        }
    }
}

pub(crate) use egress::SendFence;
pub use egress::{
    AuthorityGuard, Cancellation, EgressEvidence, ReservationEnd, SendBinding, SendPermit,
};

/// What a send through a port ended in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendOutcome {
    Sent { answer: Vec<u8> },
    Failed { why: String },
    /// It cannot be told whether the far side took it.
    Unknown,
}

/// What a port says of a look-up.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LookUp {
    /// The port's own question was answered "it is there": the answer that stands as the send's.
    Sent { answer: Vec<u8> },
    NotThere,
    /// An operation-specific, definitive negative for this transport id. Unlike
    /// NotThere (which can be an HTTP 404), this rules out later acceptance.
    VerifiedNotThere {
        operation: Name,
        sender_epoch: u64,
        late_arrival_excluded: bool,
    },
    CannotTell,
    /// The far side's answer to the look-up's own request ([`WireRequest::is_look_up`]), whatever its status, in
    /// the pack contract's form (`core_pack_api::FarAnswer`, encoded). The port does not read it: the body of the
    /// pack that sent does (`core_pack_api::CompiledBody::read_look_up`).
    Answered { answer: Vec<u8> },
}

/// A port through which an effect leaves. A host or a pack fills it. Every send carries the
/// act's id, so that the far side can tell a repeat (an idempotent effect) and answer a look-up.
/// The request is a [`WireRequest`] (encoded): the broker has placed a secret in its header when
/// the request named one. A port answers `Sent` whenever the far side answered, whatever the
/// status, with the answer in the pack contract's form (`core_pack_api::FarAnswer`, encoded);
/// `Failed` when the request surely did not leave; `Unknown` when it left and no answer came.
/// What a status means is read here, not by the port: for an effect outside by `step.rs`
/// (`far_sides_word`), and for a read outside by the body that asked.
///
/// The port's duty for the destination: it sends to the host the wire request names (`WireRequest::destination`)
/// and nowhere else. A request that was not in the pack contract's form travels with an EMPTY destination and its
/// raw bytes as the payload, and was held to no declared request of its pack: a port reads no destination out of
/// that payload, and answers `Failed` for it.
pub trait OutsidePort {
    /// True only for adapters that carry SendPermit::current() to the final
    /// transport and use present() there. Legacy ports remain local-only.
    fn serialized_egress(&self) -> bool {
        false
    }

    fn send(&self, act: Id, request: &[u8]) -> SendOutcome;
    /// What became of the request sent under `act`. A port keeps nothing in memory between a send and its look-up,
    /// so a look-up works after the machine was stopped and the vault opened again. `request` is a [`WireRequest`]
    /// (encoded), the login placed, and it is one of two, told apart by [`WireRequest::is_look_up`]:
    /// - true: the look-up's OWN request, shaped by the pack that sent (`core_pack_api::RequestFrame::look_up`).
    ///   The port performs it as one request, like a send, and answers [`LookUp::Answered`] with whatever the far
    ///   side said, or [`LookUp::CannotTell`] when no whole answer came back. It decides nothing.
    /// - false: the SEND's request, built again as for its send (the request carried no look-up). The port asks
    ///   the far side its own question by the act's id and answers `Sent`, `NotThere` or `CannotTell`.
    fn look_up(&self, act: Id, request: &[u8]) -> LookUp;

    /// Ask the named contract for its terminal receipt, by stable identity only.
    /// Never replay a create or pass a named credential down a legacy HTTP route.
    /// None (including a contract with no lookup) leaves the attempt quarantined.
    fn look_up_named(
        &self,
        _slot: Id,
        _digest: Id,
    ) -> Option<core_pack_api::outside::named::Finished> {
        None
    }

    /// [`OutsidePort::send`] for an effect's own send, by a port that may run it beside its caller's loop: `None`
    /// says the request left and its answer comes later. The caller then sends nothing again: while
    /// [`OutsidePort::beside`] says `Open` it waits, and once it says `Answered` the same call under the same `act`
    /// gives the answer, once. A port that runs nothing beside the loop answers as `send` does.
    fn send_beside(&self, act: Id, request: &[u8]) -> Option<SendOutcome> {
        Some(self.send(act, request))
    }
    /// How the send this port runs beside the loop under `act` stands in this process.
    fn beside(&self, _act: Id) -> Beside {
        Beside::No
    }
    /// Starts ONE named send (`core_pack_api::outside::named`): `wire_bytes` to `endpoint`, under
    /// `sent_under`, and answers at once with its live job ([`named::Job`]), drained without
    /// waiting: the head, the entity's chunks in order, then the end, which tells a send that
    /// failed before its first byte left from one whose outcome nobody can tell. The default is
    /// CLOSED: a port that does not fill it starts nothing, sends nothing through
    /// [`OutsidePort::send`] in its place, and refuses with `gate.not_available_here`.
    fn start_named(
        &self,
        endpoint: &Endpoint,
        sent_under: Id,
        wire_bytes: &[u8],
    ) -> Result<Box<dyn named::Job>, Refusal> {
        let _ = (endpoint, sent_under, wire_bytes);
        let why = "this port starts no named send";
        Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, why))
    }
    /// Connects or attaches one awaited duplex call onto a host-owned connection keyed by
    /// `SessionBook`'s socket `generation`, to the exact admitted `endpoint`, under `sent_under`.
    /// `wire_bytes` carries the checked [`WireRequest`] (including any placed login header, wiped
    /// after use). Never blocks the tick. Default is CLOSED (`gate.not_available_here`): unmodified
    /// hosts support no duplex connection.
    fn connect(
        &self,
        endpoint: &Endpoint,
        generation: u64,
        sent_under: Id,
        max_message_bytes: usize,
        wire_bytes: &[u8],
    ) -> Result<Box<dyn duplex::DuplexConnection>, Refusal> {
        let _ = (endpoint, generation, sent_under, max_message_bytes, wire_bytes);
        let why = "this port supports no duplex connection";
        Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, why))
    }
    /// Closes and drops the host-owned pooled duplex socket for `generation` (called on
    /// `SessionBook` retirement/sweep and Gate shutdown). Default is a no-op.
    fn close_duplex(&self, _generation: u64) {}
    /// Need G26: sends ONE plain read of any host ([`PlainRead`]), even at a provider's URL
    /// for a declared plain read. `request` is its [`WireRequest`], with no login placed. The port sends it to
    /// [`PlainRead::host`] and nowhere else, follows no redirect, and asks
    /// [`PlainRead::outside_the_floor`] of the addresses that host leads to before it connects to
    /// one. `Err`: the refusal, and nothing left. The default is CLOSED: a port that does not fill
    /// it refuses with `gate.not_available_here`, and sends nothing, through [`OutsidePort::send`]
    /// neither.
    fn send_plain_read(
        &self,
        act: Id,
        request: &[u8],
        read: &PlainRead,
    ) -> Result<SendOutcome, Refusal> {
        let _ = (act, request, read);
        let why = "this port sends no plain read of any host";
        Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, why))
    }
    /// Called once when the Gate finishes opening a vault, before returning the opened `Gate`.
    fn on_open(&self, _read: &crate::types::ReadState) -> Result<(), Refusal> {
        Ok(())
    }
    /// True when this host-owned port asks the Gate to pass fresh read snapshots on open, ticks,
    /// commits and before sends without exposing `Gate` internals.
    fn observes_vault(&self) -> bool {
        false
    }
    /// Called with a fresh read snapshot whenever vault state is observed by the Gate.
    fn observe_vault(&self, _read: &crate::types::ReadState) {}
    /// Called at the start of a Gate tick with a fresh read snapshot.
    fn on_tick(&self, _read: &crate::types::ReadState) {}
    /// Called at the start and end of a Gate tick so a local port can settle or return metered holds.
    fn reconcile_tick(&self, _gate: &mut crate::Gate) {}
    /// True while this port tracks live local work requiring prompt tick wakeups.
    fn has_live_work(&self) -> bool {
        false
    }
    /// True when this host-owned port requires issuer metering on `operation`.
    fn meters_operation(&self, _operation: Option<&Name>) -> bool {
        false
    }
    /// Builds the host's metering [`crate::meter::Quote`] for a metered operation from the Gate's
    /// read state. The Gate binds `quote.person` to the proved beneficiary and validates all
    /// limits, Grants and Line authority itself.
    #[allow(clippy::too_many_arguments)]
    fn meter_quote(
        &self,
        _read: &crate::types::ReadState,
        _call: CallId,
        _person: Id,
        _place: core_rows::scope::Place,
        _operation: Option<&Name>,
        _request: &[u8],
        _now: core_rows::scope::Moment,
    ) -> Result<crate::meter::Quote, Refusal> {
        Err(Refusal::new(
            crate::words::NOT_AVAILABLE_HERE,
            "this port provides no metering quote",
        ))
    }
}

/// How a send that a port runs beside its caller's loop stands ([`OutsidePort::send_beside`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Beside {
    /// This port runs no send beside the loop under that act.
    No,
    /// The request left and the far side has not answered yet.
    Open,
    /// The answer is here, and `send_beside` under the same act gives it.
    Answered,
}

/// The works of the sends a port runs beside the loop now, open or answered: their tries are live whatever their
/// lease says, and [`work`] takes their answers. The tick's sweep of lapsed claims leaves them alone.
pub(crate) fn beside_now(gate: &Gate) -> std::collections::BTreeSet<core_run::WorkId> {
    let view = gate.store.snapshot();
    let open = gate.store.markers(&WORK_INTENT_OPEN).into_iter().filter_map(|marker| IntentKey::from_bytes(&marker.key));
    open.filter_map(|key| rows::read_intent(&view, &key).ok().flatten())
        .filter(|row| gate.ports.outside.get(&row.port).is_some_and(|port| port.beside(row.key.sent_under()) != Beside::No))
        .map(|row| row.work)
        .collect()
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
    /// The envelope a send was bound to names other addresses than the act was judged for.
    pub const ENVELOPE_RECIPIENTS_DIFFER: Name = Name::new("gate.envelope_recipients_differ");
    /// A verb that reads recipients asked for an effect outside bound to no envelope.
    pub const ENVELOPE_MISSING: Name = Name::new("gate.envelope_missing");
    /// A request through an operation declared a read outside is not one the pack's table of request classes sorts as a read.
    pub const READ_NOT_A_READ: Name = Name::new("gate.read_outside_not_a_read");
    /// G26: a plain read of any host goes to a destination the floor of its row holds, or to one that floor cannot
    /// judge: nothing was sent and nobody was connected to.
    pub const DESTINATION_REFUSED: Name = Name::new("gate.destination_refused");
    /// A pack's request that names no kept login is one no row of the pack's own table of request classes covers.
    pub const REQUEST_NOT_DECLARED: Name = Name::new("gate.request_not_declared");
    /// A request a body handed in carries a login of its own: the header a login is placed in, or a value the keystore knows.
    pub const REQUEST_CARRIES_LOGIN: Name = Name::new("gate.request_carries_a_login");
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
    /// MW-1: an awaited send whose wait ran out (`gate.awaited_send_wait_ms`) before it left: nothing is sent.
    pub const SEND_PAST_DEADLINE: Name = Name::new("gate.send_past_deadline");

    pub const OBLIGATION_CONFLICT: Name =
        Name::new("gate.obligation_conflict");
    pub const SENDER_EPOCH_STALE: Name =
        Name::new("gate.sender_epoch_stale");
    pub const NOT_THE_ACCOUNT_SENDER: Name =
        Name::new("gate.not_the_account_sender");
    pub const STALE_NOT_HERE_REVIEW: Name =
        Name::new("gate.stale_not_here_review");
    pub const ARRIVAL_ATTESTATION_UNAUTHORIZED: Name =
        Name::new("gate.arrival_attestation_unauthorized");
    pub const REISSUE_REQUIRES_NEW_OBLIGATION: Name =
        Name::new("gate.reissue_requires_new_obligation");
    pub const MANIFEST_INCOMPLETE: Name =
        Name::new("gate.manifest_incomplete");
    pub const MANIFEST_MISMATCH: Name =
        Name::new("gate.manifest_mismatch");

    pub fn words() -> Vec<Name> {
        vec![
            OBLIGATION_CONFLICT,
            SENDER_EPOCH_STALE,
            NOT_THE_ACCOUNT_SENDER,
            STALE_NOT_HERE_REVIEW,
            ARRIVAL_ATTESTATION_UNAUTHORIZED,
            REISSUE_REQUIRES_NEW_OBLIGATION,
            MANIFEST_INCOMPLETE,
            MANIFEST_MISMATCH,
            SEND_FAILED,
            SEND_NOT_THERE,
            SEND_OUTCOME_UNKNOWN,
            SEND_NOT_CONFIRMED,
            SEND_PAST_DEADLINE,
            NO_REQUESTS,
            TOO_MANY_REQUESTS,
            NO_SUCH_INTENT,
            INTENT_UNREADABLE,
            NOT_WAITING_FOR_AN_ASK,
            ASK_NOT_SETTLED,
            ASK_SETTLED_OTHERWISE,
            ENVELOPE_CHANGED,
            ENVELOPE_RECIPIENTS_DIFFER,
            ENVELOPE_MISSING,
            READ_NOT_A_READ,
            DESTINATION_REFUSED,
            REQUEST_NOT_DECLARED,
            REQUEST_CARRIES_LOGIN,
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
        rows::PURPOSE_OBLIGATION,
        rows::PURPOSE_SENT_UNDER,
        rows::PURPOSE_INTENT_REQUEST,
        rows::PURPOSE_ASKED_EFFECT,
        rows::PURPOSE_SENDER,
        rows::PURPOSE_READ_SENT_UNDER,
    ]
}

opened! {
/// What `call` knows of an act's outside requests that the seam's header does not carry.
#[derive(Clone, Debug, Default)]
pub struct JournalFacts {
    /// The route the act was judged on and the rows its view served (step 2, seam 4).
    pub carried: Option<Carried>,
    /// The pack that sends and the entry its verb names in `on_outcome` (card T12): who hears the outcome is frozen
    /// at the bind. `None`: the verb names no entry, or a step of the Gate's own journals (then the table of verbs
    /// in force at the first move says it, before any send).
    pub told: Option<rows::ToldTo>,
    /// The addresses the act was judged for (`core_pack_api::ActInput::recipients`, every role): a bound envelope
    /// names exactly these. `None`: a step of the Gate's own journals, which was judged for no frame.
    pub judged_for: Option<Vec<core_pack_api::Recipient>>,
    /// The verb reads recipients (`VerbDecl::reads_recipients`): its act sends to people, so every effect outside
    /// it asks for is bound to an envelope.
    pub reads_recipients: bool,
    /// The pack that sends (the owner of the verb): its pin in force is recorded on the intent.
    pub pack: Option<Name>,
    /// The pack whose act called a verb of the core's own that sends (`secret.use` nested): its rows sort the
    /// request at the call and again at each send (the core audit's H6).
    pub called_by: Option<Name>,
    /// The rows the act's requests may have been made from, at the version each was served
    /// ([`rows::IntentRow::read`]). Empty: a step of the Gate's own, which read no row for a person.
    pub read: Vec<(core_rows::store::RowKey, core_base::fingerprint::Id)>,
    /// Same-unit cost stated by the act's paid read (need G21), for settling the hold when every
    /// journalled effect of the act fails without sending.
    pub paid_charge: Option<u64>,
}
}


use crate::tables::keys::{ACCOUNT_SENDERS, EFFECT_NOT_HERE_MAX_AGE_MS};
use core_decls::setting::Value;
use core_rows::store::{Draft, RowKey};
use rows::AccountSender;

pub(super) struct LocalSender {
    pub(super) machine: Option<Id>,
    pub(super) home: bool,
}

impl LocalSender {
    fn accepts(&self, sender: AccountSender) -> bool {
        match sender.machine {
            Some(machine) => self.machine == Some(machine),
            None => self.home,
        }
    }
}

/// Journal has a Store view, not a caller-supplied machine. Use the same local
/// identity as open. The first copy is Home until a folded Home pick replaces it.
fn local_sender(view: &dyn View) -> LocalSender {
    let copy = crate::open::read_local(view);
    let machine = copy
        .as_ref()
        .and_then(|c| c.machine)
        .or_else(|| {
            crate::open::read_machine_key(view).map(|k| core_machine::MachineId::of_key(&k).0)
        })
        .or_else(|| copy.as_ref().map(|c| c.storage));
    let pick = view
        .scan(&core_machine::rows::TABLE_MACHINE, &[])
        .into_iter()
        .filter_map(|(_, row)| core_machine::rows::MachineRow::from_row(&row).ok())
        .find(|m| m.home_pick);
    let home = match pick {
        Some(picked) => Some(picked.record.id.0) == machine,
        None => copy.is_none_or(|c| c.made_with != crate::open::MadeWith::Joining),
    };
    LocalSender { machine, home }
}

fn stale_epoch() -> Refusal {
    Refusal::new(
        words::SENDER_EPOCH_STALE,
        "expected this sender epoch or its successor",
    )
}

fn not_sender() -> Refusal {
    Refusal::new(
        words::NOT_THE_ACCOUNT_SENDER,
        "this machine cannot send for the account",
    )
}

fn sender_descriptor(value: &Value) -> Result<AccountSender, Refusal> {
    let desc = value.as_map().ok_or_else(not_sender)?;
    let machine = desc
        .get("machine")
        .and_then(Value::as_text)
        .and_then(core_base::hex::decode::<33>)
        .and_then(|bytes| Id::from_stored(&bytes))
        .ok_or_else(not_sender)?;
    let epoch = desc
        .get("epoch")
        .and_then(Value::as_int)
        .and_then(|epoch| u64::try_from(epoch).ok())
        .ok_or_else(stale_epoch)?;
    Ok(AccountSender {
        machine: Some(machine),
        epoch,
    })
}

/// Checked on the Setting write and again on signed replay. Removing an
/// entry cannot roll the epoch back to one; hand back to Home explicitly.
pub(crate) fn sender_rule() -> core_setting::SuppliedRule {
    core_setting::SuppliedRule {
        no_wider: |a, b| a == b,
        check_signed: None,
        check: |before, after, _| {
            let mut prior = std::collections::BTreeMap::new();
            for value in before {
                for (account, desc) in value.as_map().ok_or_else(not_sender)? {
                    let old = sender_descriptor(desc)?;
                    let entry = prior.entry(account).or_insert(old);
                    if old.epoch > entry.epoch {
                        *entry = old;
                    }
                }
            }
            if let Some(value) = after {
                for (account, desc) in value.as_map().ok_or_else(not_sender)? {
                    if core_base::hex::decode::<33>(account)
                        .and_then(|b| Id::from_stored(&b))
                        .is_none()
                    {
                        return Err(not_sender());
                    }
                    let next = sender_descriptor(desc)?;
                    let old = prior.remove(account);
                    if Some(next) != old && next.epoch != old.map_or(1, |s| s.epoch) + 1 {
                        return Err(stale_epoch());
                    }
                }
            }
            if !prior.is_empty() {
                return Err(stale_epoch());
            }
            Ok(())
        },
    }
}

/// The Setting door checks the Owner or a Grant naming the risky key. Its
/// value maps full account hex to {machine: full machine hex, epoch: integer}.
/// Only a settled value may advance the durable high-water mark.
fn account_sender(view: &dyn View, account: Id) -> Result<AccountSender, Refusal> {
    use core_decls::setting::SlotStanding;
    use core_setting::{KeyTable, ReadAt, Source};
    static KEYS: std::sync::OnceLock<KeyTable> = std::sync::OnceLock::new();
    let keys = KEYS.get_or_init(|| {
        KeyTable::build_with(
            [(core_pack::CORE, crate::tables::account_senders_key())],
            [(core_pack::CORE, ACCOUNT_SENDERS, sender_rule())],
        )
        .expect("the Gate's sender declaration is valid")
    });
    let policy = core_setting::value_in_force(view, keys, &ACCOUNT_SENDERS, &ReadAt::vault())?;
    if matches!(
        policy.standing,
        SlotStanding::Conflict | SlotStanding::Unreadable
    ) || matches!(policy.source, Source::Unreadable(_) | Source::Conflict)
    {
        return Err(not_sender());
    }
    let map = policy.value.as_map().ok_or_else(not_sender)?;
    let initial = AccountSender {
        machine: None,
        epoch: 1,
    };
    let next = match map.get(&account.to_hex()) {
        None => initial,
        Some(value) => sender_descriptor(value)?,
    };
    let prior = match view.get(&RowKey::by_id(crate::kinds::ACCOUNT_SENDER, account)) {
        Some(stored) => stored.read::<AccountSender>().ok_or_else(stale_epoch)?,
        None => initial,
    };
    if next != prior && next.epoch <= prior.epoch {
        return Err(stale_epoch());
    }
    Ok(next)
}

fn reserve_senders(
    view: &dyn View,
    accounts: std::collections::BTreeMap<Id, AccountSender>,
    mut batch: Batch,
) -> Result<Batch, Refusal> {
    let policy = core_setting::value_row_key(&ACCOUNT_SENDERS, &core_setting::SettingPlace::Vault);
    let seen = |key: &RowKey| {
        view.get(key)
            .map_or(Expected::Absent, |r| Expected::Version(r.version()))
    };
    batch = batch.expect(policy.clone(), seen(&policy));
    for (account, sender) in accounts {
        let key = RowKey::by_id(crate::kinds::ACCOUNT_SENDER, account);
        batch = batch.expect(key.clone(), seen(&key));
        if view.get(&key).and_then(|r| r.read::<AccountSender>()) != Some(sender) {
            batch = batch.put(Draft::of(
                key,
                crate::kinds::ACCOUNT_SENDER,
                crate::open::vault_place(),
                &sender,
            ));
        }
    }
    Ok(batch)
}

fn check_sender(gate: &Gate, view: &dyn View, row: &IntentRow) -> Result<u64, Refusal> {
    // Legacy intents predate any handoff, so they can only name epoch one.
    let (account, sender) = match row.reservation {
        Some(r) => (r.account, r.sender),
        None => (
            rows::account_of(row),
            AccountSender {
                machine: None,
                epoch: 1,
            },
        ),
    };
    gate.send_fence.recheck(gate, None);
    if account_sender(view, account)? != sender {
        return Err(stale_epoch());
    }
    let machines = &gate.folded.machine;
    let active = sender
        .machine
        .map(core_machine::MachineId)
        .or_else(|| machines.effective_home());
    if active != Some(core_machine::MachineId(gate.machine))
        || sender.machine.is_some() && !machines.is_in(&core_machine::MachineId(gate.machine))
    {
        return Err(not_sender());
    }
    Ok(sender.epoch)
}

fn max_parked_age(gate: &Gate, view: &dyn View) -> u64 {
    let at = core_setting::ReadAt {
        machine: Some(gate.machine),
        ..core_setting::ReadAt::vault()
    };
    use core_setting::{SlotStanding, Source};
    core_setting::value_in_force(view, &gate.tables.keys, &EFFECT_NOT_HERE_MAX_AGE_MS, &at)
        .ok()
        .filter(|age| {
            !matches!(
                age.source,
                Source::Unreadable(_) | Source::Conflict | Source::DefaultLost
            ) && !matches!(
                age.standing,
                SlotStanding::Unreadable | SlotStanding::Conflict
            )
        })
        .and_then(|age| age.value.as_int())
        .and_then(|ms| u64::try_from(ms).ok())
        .unwrap_or(1)
        .max(1)
}

/// At admission: the recipients of a bound envelope are the addresses the act was judged for, every role, Bcc
/// included. An envelope that names an address the frame does not, or leaves one out, is not admitted. The refusal
/// counts and names no address: it is written on a receipt.
fn recipients_as_judged(envelope: &core_pack_api::BoundEnvelope, judged_for: &[core_pack_api::Recipient]) -> Result<(), Refusal> {
    use std::collections::BTreeSet;
    let bound: BTreeSet<&core_pack_api::Recipient> = envelope.recipients.iter().collect();
    let judged: BTreeSet<&core_pack_api::Recipient> = judged_for.iter().collect();
    if bound == judged {
        return Ok(());
    }
    let (added, left_out) = (bound.difference(&judged).count(), judged.difference(&bound).count());
    Err(Refusal::new(
        words::ENVELOPE_RECIPIENTS_DIFFER,
        format!("the envelope names {added} address(es) the act was not judged for and leaves out {left_out} it was judged for (an address under another role is another address); name the same addresses in the act's frame and in the envelope"),
    ))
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
    // Card T12: the intent records which content of the sending pack was in force when it was bound.
    let sent_by = facts.pack.as_ref().and_then(|pack| core_pack::catalogue::read_row(view, pack).ok().flatten()).and_then(|(_, row)| row.pin_in_force());
    let mut act = Vec::with_capacity(requests.len());
    for (number, request) in (0..count).zip(requests) {
        let key = IntentKey { call: header.call, number };
        let mut row = IntentRow {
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
            // Need BROWSER-N6: never-sent-again wins over safe_to_repeat, frozen once, so the step and the resend
            // after a renewed login read one word.
            idempotent_outside: if request.never_sent_again { Some(false) } else { request.safe_to_repeat },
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
            called_by: facts.called_by.clone(),
            operation: request.operation.clone(),
            bound: request.bound.as_ref().map(Bound::of),
            look_up: request.look_up,
            sent_by: sent_by.clone(),
            never_sent_again: request.never_sent_again,
            read: facts.read.clone(),
            until: request.until,
            paid_charge: facts.paid_charge,
            reservation: None,
            not_here_since: None,
            reissued: None,
            bound_call: None,
            ask_round: 0,
            last_try_verified_not_there: false,
        };
        // The envelope a send to people is admitted with is the one this commit sees: the outgoing row at the
        // revision the envelope names, expected again by the commit itself.
        // A send to people needs its envelope: without one nothing ties what leaves to what was approved.
        if facts.reads_recipients && request.bound.is_none() {
            return Err(Refusal::new(words::ENVELOPE_MISSING, format!("{} reads recipients, and its effect outside through {} is bound to no envelope; hand `call_port` the envelope the send was approved with", header.verb, request.port)));
        }
        if let (Some(envelope), Some(judged_for)) = (&request.bound, &facts.judged_for) {
            recipients_as_judged(envelope, judged_for)?;
        }
        if let Some(bound) = &row.bound {
            bound.admitted(view, &row.request)?;
            batch = batch.expect(bound.row.clone(), Expected::Version(bound.revision));
        }
        row.reservation = Some(rows::Reservation::for_request(view, header, &row)?);
        batch = batch.expect(key.row_key(), Expected::Absent).put(intent_draft(&row)).owe(WORK_INTENT_OPEN, key.bytes());
        act.push(row);
    }
    rows::reserve(view, &act, batch)
}

pub(crate) fn is_proposal_batch(batch: &Batch) -> bool {
    batch.wants.iter().any(|w| {
        matches!(w, core_rows::store::Want::Put(draft) if draft.kind == crate::kinds::PROPOSAL)
    })
}

pub(crate) fn batch_touches_hold(batch: &Batch, hold: &core_line::HoldId) -> bool {
    let key = core_line::hold_key(hold);
    batch.wants.iter().any(|w| match w {
        core_rows::store::Want::Put(draft) => draft.key == key,
        core_rows::store::Want::Delete(k) => *k == key,
        core_rows::store::Want::Owe { .. } => false,
    })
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

/// Apply the Check-in decision, never treating a bare go as proof of non-delivery.
pub(crate) fn settle_unknown(
    gate: &mut Gate,
    intent: IntentKey,
    decision: UnknownSendSettlement,
    times: Times,
) -> Result<Receipt, Refusal> {
    step::settle_unknown(gate, intent, decision, times)
}

/// For `tick`, per `checkin.settled` marker: `Some` when the ask is the Gate's own about an unknown
/// send (it is settled here, its marker cleared; an ask that still waits is refused and its marker
/// left), `None` when it is another ask (a held act's: `call::resume_held` or `call::drop_held`).
pub(crate) fn route_settled(gate: &mut Gate, ask: AskId, times: Times) -> Option<Result<Receipt, Refusal>> {
    let view = gate.store.snapshot();
    let intent = step::intent_of_ask(&view, &ask)?;
    Some(match step::settled_decision(&view, &ask) {
        Ok(Some(decision)) => settle_unknown(gate, intent, decision, times),
        Ok(None) => Err(Refusal::new(words::ASK_NOT_SETTLED, "the ask about this send still waits")),
        Err(refusal) => Err(refusal),
    })
}

/// For `receive` on a line's issuer (step 3, 1.11: "else when the outcome's row arrives"): once
/// every intent of an act that arrived has an outcome, the move of the act's one hold (settle,
/// give back, or nothing while one is not confirmed). `None`: no hold, or an intent still open.
pub(crate) fn hold_move_for_act(gate: &Gate, view: &dyn View, call: &CallId) -> Result<Option<Batch>, Refusal> {
    let act = match rows::verified_act(view, call) {
        Err(r) if r.word == words::MANIFEST_INCOMPLETE => return Ok(None),
        other => other?,
    };
    if act.iter().any(|r| r.state != IntentState::Closed) {
        return Ok(None);
    }
    let Some(hold) = act.first().and_then(|r| r.hold) else { return Ok(None) };
    let outcomes: Option<Vec<(u16, IntentOutcome)>> = act.iter().map(|r| r.outcome.clone().map(|o| (r.key.number, o))).collect();
    let paid_charge = act.iter().find_map(|r| r.paid_charge);
    match outcomes {
        Some(outcomes) => step::hold_move(gate, view, call, &hold, &outcomes, paid_charge).map(Some),
        None => Ok(None),
    }
}

// ---------------------------------------------------------------------------------------------
// What an intent keeps (card T12, "How the answer comes back"; card T21, "keep what was sent")
// ---------------------------------------------------------------------------------------------

/// The Setting "keep what was sent" in force in this vault. Off when the tables declare no such key, when no value
/// was set and when the value does not read.
pub(crate) fn keeps_what_was_sent(gate: &Gate) -> bool {
    crate::tables::value_at_vault(&gate.store.snapshot(), &gate.tables.keys, &crate::tables::keys::KEEP_WHAT_WAS_SENT).and_then(|v| v.as_bool()) == Some(true)
}

/// For the commit that ends an outcome's mark (the pack's entry landed, the pack was removed, a holder let it go):
/// the request and the answer leave the intent and the act's kept answer, unless "keep what was sent" is on.
pub(crate) fn mark_ended(gate: &Gate, view: &dyn View, request_key: &[u8]) -> Batch {
    match IntentKey::from_bytes(request_key) {
        Some(key) if !keeps_what_was_sent(gate) => drop_kept(view, &[key]),
        _ => Batch::new(),
    }
}

/// For an erase's sweep: the request and the answer of every intent bound to the erased row, or made from it
/// ([`IntentRow::read`]), leave the store, whatever "keep what was sent" says and whether or not the outcome's mark
/// has ended. An intent not sent yet is not sent after it: its outgoing row is gone, or a row it read does not
/// stand, which is a changed envelope. So does the first answer of a paid read made from it, kept for an act that has
/// not landed ([`PaidRead::read`]).
pub(crate) fn drop_kept_of_row(view: &dyn View, erased: &core_rows::store::RowKey) -> Batch {
    drop_kept_of_rows(view, std::slice::from_ref(erased))
}

/// Match the whole reach in one pass: one intent or answer may name several erased rows.
pub(crate) fn drop_kept_of_rows(view: &dyn View, erased: &[core_rows::store::RowKey]) -> Batch {
    let bound: Vec<IntentKey> = view
        .scan(&crate::kinds::TABLE_INTENT, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read_in_form::<IntentRow>().ok())
        .filter(|intent| {
            intent.bound.as_ref().is_some_and(|b| erased.contains(&b.row))
                || intent.read.iter().any(|(read, _)| erased.contains(read))
        })
        .map(|intent| intent.key)
        .collect();
    drop_kept(view, &bound).and(paid::drop_answers_made_from(view, erased))
}

/// The batch that leaves of each named intent what proves its send ([`IntentRow::without_content`]) and cuts the
/// same requests' answers out of their acts' kept answers (`gate.call`). A row that holds no content is not written.
fn drop_kept(view: &dyn View, keys: &[IntentKey]) -> Batch {
    use core_rows::store::{Draft, RowKey};
    let mut batch = Batch::new();
    let mut acts: std::collections::BTreeMap<CallId, Vec<u16>> = std::collections::BTreeMap::new();
    for key in keys {
        acts.entry(key.call).or_default().push(key.number);
        let Some(stored) = view.get(&key.row_key()) else { continue };
        let Some(intent) = stored.read_in_form::<IntentRow>().ok().filter(IntentRow::holds_content) else { continue };
        batch = batch.expect(key.row_key(), Expected::Version(stored.version())).put(intent_draft(&intent.without_content()));
    }
    for (call, numbers) in acts {
        let at = RowKey::by_id(crate::kinds::TABLE_CALL, call.0);
        let Some(stored) = view.get(&at) else { continue };
        let Some(mut kept) = stored.read::<crate::commit::KeptCall>() else { continue };
        let Some(outcomes) = kept.answer.as_deref().and_then(|a| postcard::from_bytes::<Vec<(u16, IntentOutcome)>>(a).ok()) else { continue };
        let cut: Vec<(u16, IntentOutcome)> = outcomes.iter().cloned().map(|(n, o)| if numbers.contains(&n) { (n, rows::outcome_without_content(o)) } else { (n, o) }).collect();
        if cut != outcomes {
            kept.answer = Some(postcard::to_allocvec(&cut).expect("outcomes encode: plain data"));
            batch = batch.expect(at.clone(), Expected::Version(stored.version())).put(Draft::of(at, crate::kinds::KIND_CALL, stored.place, &kept));
        }
    }
    batch
}

/// The outcomes of an act's outside requests, by number (`None`: not known yet). For a host; a
/// pack's body cannot read them (see the notes, gate-g7-14).
pub fn outcomes_of(view: &dyn View, call: &CallId) -> Result<Vec<(u16, Option<IntentOutcome>)>, Refusal> {
    Ok(rows::intents_of_act(view, call)?.into_iter().map(|r| (r.key.number, r.outcome)).collect())
}
