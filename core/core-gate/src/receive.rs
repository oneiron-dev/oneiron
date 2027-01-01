//! G7-receive: `Gate::receive` (step 2, 4.4 `receive` and its table of what an arriving unit
//! makes this machine do; 4.5 "A machine that joins later"; seam 8, seam 11; step 3, 1.13; the
//! second design, C.4 and D.7): Replica (form and signature of what arrives; what this machine may
//! carry) -> for a signed act, the fold step -> the Store, with markers. It does not pass `call`:
//! "the rules for content are not run again on it". And the other direction: what this machine
//! sends a peer ([`Gate::units_for`]).
//!
//! SEAM (keep the names and signatures): [`ReceiveReport`], [`Gate::receive`],
//! [`Gate::units_for`].
//!
//! For hosts and tests (`pub`): [`exchange`] (one round both ways through a `MemoryPort`),
//! [`exchange_until_quiet`] and its answer [`Exchanged`]; [`Gate::say_follows`] (this machine's
//! own word of what it follows, Replica's `replica.follows`).
//!
//! For the builders of `open`, `call` and `tick` (`pub(crate)`):
//! - [`fold_and_commit`]: signed acts with a batch of the caller's in ONE commit, through the
//!   commit door (`commit::commit_acts_at`: the door folds `CommitPlan::acts` as one run, so a
//!   chain made in one commit counts whole), each act's outcome given back;
//! - [`handed::carriage_of`]: what a machine may carry by its Grants;
//! - [`retry_held_now`]: the acts held aside whose wait has landed, folded in waves until none moves.
//!
//! How the units of one `receive` share commits (CHOICE, said in NOTES-G7-RECEIVE.md):
//! - a run of signed acts is ONE commit (`fold_run` chains them), then one more commit per wave of
//!   acts held aside that can now count (the second design, C.4 step 11);
//! - a run of other units shares ONE commit: each is judged by Replica on the raw snapshot with the
//!   units before it laid over it (`pending::RowRun`), and the run is committed early only when a
//!   unit would carry a row onto a key an earlier unit's batch writes (the door applies the arriving
//!   ops of a plan before its stamped batch, so that order would be wrong), and after a catalogue row
//!   (the tables are built again before the rest is judged);
//! - a unit that changes nothing on this machine is "known" and makes no commit and no receipt
//!   (the second design, C.4 step 9: "identical rows and acts alone make deltas of zero").
//!
//! Every commit has a receipt with the end `Received` whose actor is the sending machine.
//!
//! On a copy that joins (J3): the first act that arrives is checked against the pin this copy
//! answered (Vault's `check_first_act`), and the act that pairs it against its own answer
//! (Machine's `check_own_pairing`); a view of the fold (`grant.grant`) that arrives in a rooted
//! vault changes nothing (this machine's fold writes its own, VA-9); an intent with its outcome
//! that reaches the line's issuer moves the act's hold (`effect::hold_move_for_act`).

pub(crate) mod handed;
pub use send::{Handing, Outgoing, OutgoingCursor, OutgoingView, Pass};
mod model_ids;
mod pending;
pub(crate) mod send;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_round3;
#[cfg(test)]
mod tests_erased_person;

use crate::fold::{self, FoldOutcome};
use crate::types::{ActHeader, CallId, CommitDone, CommitPlan, Origin, Receipt, ReceiptEnd, Times};
use crate::Gate;
use core_base::fingerprint::{Id, Purpose};
use core_decls::grant::Holder;
use core_machine::MachineId;
use core_rows::memory::{WriteContext, Writer, WriterClass};
use core_memory::index;
use core_base::register::{Name, Refusal};
use core_replica::{BytesBound, BytesHere, Gathered, Gathering, MemoryPort, Outcome, Port, Step, Taken, Then, Unit};
use core_rows::store::{Batch, BlobHash, Draft, Expected, Marker, Op, View, Want};
use crate::tables::keys;
use core_vault::SignedAct;
use core_vault::log::{self, TABLE_ACT};
use handed::HandedValues;
use pending::RowRun;
use std::collections::BTreeSet;

/// The verb a receipt of an arrival names: no verb of any pack was called.
pub const VERB_RECEIVE: Name = Name::new("gate.receive");

/// The purpose of the id of one `receive` (the call id its receipts name).
pub const PURPOSE_RECEIVE: Purpose = Purpose::new("gate.receive");

/// The purposes this module makes ids under (for the check that no purpose is declared twice).
pub fn purposes() -> Vec<Purpose> {
    vec![PURPOSE_RECEIVE, pending::PURPOSE_PENDING]
}

/// The words a refusal of this module can end in: none of its own. An arrival is refused with
/// Replica's, Vault's, Machine's or the fold's word.
pub fn words() -> Vec<Name> {
    Vec::new()
}

/// How many waves of held acts one `receive` folds before it leaves the rest to `tick`.
const HELD_WAVES: usize = 64;
/// How many of Memory's confirmations one arrival folds in (one machine per commit).
const CONFIRMATIONS_AT_ONCE: usize = 64;

/// What one `receive` did.
#[derive(Clone, Debug, Default)]
pub struct ReceiveReport {
    /// Units taken in (stored, folded, or held aside).
    pub taken: usize,
    /// Units that changed nothing because this machine had them already.
    pub known: usize,
    /// Units refused, each with its word.
    pub refused: Vec<Refusal>,
    pub receipts: Vec<Receipt>,
    /// Rows that wait for their large bytes (need G3): this receive had no way to ask the sending machine
    /// ([`Gate::receive_asking`]). Nothing of such a row is written, and it is neither taken nor known.
    pub waiting: usize,
}

/// The way from a receiving machine to the machine that sent it units, for the large bytes a row names: one
/// encoded ask out, the encoded piece back. A host fills it with the exchange it already has with that machine,
/// whose Gate answers through [`Gate::piece_for`]. It carries bytes only: every piece is checked here.
pub type AskSender<'a> = &'a mut dyn FnMut(&[u8]) -> Result<Vec<u8>, Refusal>;

use crate::switch::{AuthorityInvalidation, AuthoritySnapshot, HomeLinkState};
use core_rows::scope::Moment;
use core_rows::store::RowKey;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReconnectPhase {
    Fenced,
    Sync,
    Reconcile,
    Fence,
    Lookup,
    Ready,
}

/// The host attests the peer and compare cut on this authenticated link.
/// Neither a copy row nor a transport connection to some other peer is contact.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconnectExchange {
    pub peer: MachineId,
    pub home_term: u64,
    pub cut: Id,
    pub exchange_id: Id,
    pub authenticated_at: Moment,
    pub expires_at: Option<Moment>,
}

// P01's in-memory invalidation has no wire representation. Keep its encoding
// private to this copy rather than changing the public authority types.
#[derive(Serialize, Deserialize)]
#[serde(remote = "AuthorityInvalidation")]
enum StoredInvalidation {
    Open,
    Gap,
    Wake,
    Handover,
    ConflictingProof,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReconnectBlockReason {
    RestartFenced,
    StaleExchange,
    NotCaughtUp {
        detail: String,
    },
    UnreconciledDebt {
        detail: String,
    },
    GenerationRotated {
        expected: u64,
        current: u64,
    },
    AuthorityInvalidated(
        #[serde(with = "StoredInvalidation")] crate::switch::AuthorityInvalidation,
    ),
    OfflineExternalHold,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconnectState {
    pub generation: u64,
    pub phase: ReconnectPhase,
    pub peer: Option<MachineId>,
    pub home_term: Option<u64>,
    pub cut: Option<Id>,
    pub last_exchange_id: Option<Id>,
    pub reason: Option<ReconnectBlockReason>,
    pub reclaimed_after_restart: bool,
}

#[derive(Clone, Debug)]
pub struct ReplayStepReport {
    pub generation: u64,
    pub phase: ReconnectPhase,
    pub receive: ReceiveReport,
    pub replayed_cut: Id,
    pub already_applied: bool,
    pub reclaimed_tries: usize,
    pub external_release_held: bool,
    pub reason: Option<ReconnectBlockReason>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Progress {
    state: ReconnectState,
    authenticated_at: Option<Moment>,
    offline: bool,
    expires_at: Option<Moment>,
}

/// An exchange receipt is local and immutable once applied. Keeping it by id
/// also rejects reuse after intervening exchanges, without rescanning history.
#[derive(Serialize, Deserialize)]
struct ExchangeReceipt {
    exchange: ReconnectExchange,
    applied: bool,
}

fn progress_key() -> RowKey {
    RowKey::new(crate::kinds::TABLE_LOCAL, b"reconnect")
}

const EXCHANGE_PREFIX: &[u8] = b"reconnect/";

fn exchange_key(id: Id) -> RowKey {
    RowKey::new(
        crate::kinds::TABLE_LOCAL,
        [EXCHANGE_PREFIX, &id.to_stored()].concat(),
    )
}

pub(crate) struct ReconnectBarrier {
    progress: Progress,
    opened_at: Moment,
    observed: Times,
    native_home: bool,
    // Permission is never serialized. A replacement snapshot cannot inherit it.
    binding: Option<AuthoritySnapshot>,
}

impl ReconnectBarrier {
    pub(crate) fn new() -> Self {
        Self {
            progress: Progress {
                state: ReconnectState {
                    generation: 1,
                    phase: ReconnectPhase::Fenced,
                    peer: None,
                    home_term: None,
                    cut: None,
                    last_exchange_id: None,
                    reason: Some(ReconnectBlockReason::RestartFenced),
                    reclaimed_after_restart: false,
                },
                authenticated_at: None,
                offline: false,
                expires_at: None,
            },
            opened_at: Moment(0),
            observed: Times {
                recording: Moment(0),
                authority: Moment(0),
            },
            binding: None,
            native_home: true,
        }
    }
}

fn debt(why: impl Into<String>) -> ReconnectBlockReason {
    ReconnectBlockReason::UnreconciledDebt { detail: why.into() }
}

fn unreadable_progress() -> Refusal {
    Refusal::new(
        crate::switch::words::UNPROVED,
        "unreadable reconnect record",
    )
}

fn put_local(view: &dyn View, batch: Batch, key: RowKey, value: &impl Serialize) -> Batch {
    let expected = view
        .get(&key)
        .map_or(Expected::Absent, |r| Expected::Version(r.version()));
    batch.expect(key.clone(), expected).put(Draft::of(
        key,
        crate::kinds::KIND_LOCAL,
        crate::open::vault_place(),
        value,
    ))
}

impl Gate {
    pub fn reconnect_state(&self) -> ReconnectState {
        self.reconnect.progress.state.clone()
    }

    /// Load the fence and report whether this copy has any saved reconnect history.
    pub(crate) fn open_reconnect(&mut self, times: Times, empty: bool) -> Result<bool, Refusal> {
        self.reconnect.opened_at = times.authority;
        self.reconnect.observed = times;
        // Even Home in force must not reclaim through the first tick on restart.
        self.reconnect.native_home = empty;
        if empty {
            return Ok(false);
        }
        let view = self.store.snapshot();
        let Some(row) = view.get(&progress_key()) else {
            let receipts = view.scan(&crate::kinds::TABLE_LOCAL, EXCHANGE_PREFIX);
            return Ok(!receipts.is_empty());
        };
        let mut progress: Progress = row.read().ok_or_else(unreadable_progress)?;
        progress.state.reclaimed_after_restart = false;
        self.reconnect.progress = progress;
        let why = self
            .reconnect_state()
            .reason
            .unwrap_or(ReconnectBlockReason::RestartFenced);
        self.rewind(why)?;
        Ok(true)
    }

    /// Local readiness is for this boot only. It is not evidence of peer contact.
    pub(crate) fn finish_local_restart(&mut self) {
        self.reconnect.native_home = true;
        let state = &mut self.reconnect.progress.state;
        state.phase = ReconnectPhase::Ready;
        state.reason = None;
        state.reclaimed_after_restart = true;
    }

    fn persist_reconnect(&mut self, receipt: Option<ExchangeReceipt>) -> Result<(), Refusal> {
        let view = self.store.snapshot();
        let mut batch = put_local(
            &view,
            Batch::new(),
            progress_key(),
            &self.reconnect.progress,
        );
        if let Some(receipt) = receipt {
            batch = put_local(
                &view,
                batch,
                exchange_key(receipt.exchange.exchange_id),
                &receipt,
            );
        }
        let call = CallId::of(&[
            b"reconnect",
            &self.boot.to_stored(),
            &view.seq().to_le_bytes(),
        ]);
        let plan = crate::open::plan_of(
            call,
            VERB_RECEIVE,
            Holder::machine(self.machine),
            Origin::Host,
            ReceiptEnd::Applied,
            batch,
        );
        let times = self.reconnect.observed;
        if let Err(r) = crate::commit::commit_at(self, plan, times) {
            self.reconnect.binding = None;
            self.reconnect.progress.state.phase = ReconnectPhase::Fenced;
            self.reconnect.progress.state.reason = Some(debt(r.why.clone()));
            self.invalidate_authority_snapshot(AuthorityInvalidation::Gap);
            return Err(r);
        }
        Ok(())
    }

    fn rewind(&mut self, reason: ReconnectBlockReason) -> Result<(), Refusal> {
        use ReconnectBlockReason::*;
        let invalidation = match reason {
            RestartFenced => AuthorityInvalidation::Open,
            AuthorityInvalidated(why) => why,
            StaleExchange | UnreconciledDebt { .. } => AuthorityInvalidation::ConflictingProof,
            _ => AuthorityInvalidation::Gap,
        };
        self.invalidate_authority_snapshot(invalidation);
        self.reconnect.native_home = false;
        self.reconnect.binding = None;
        let state = &mut self.reconnect.progress.state;
        state.phase = ReconnectPhase::Fenced;
        state.reason = Some(reason);
        state.generation = state
            .generation
            .checked_add(1)
            .ok_or_else(unreadable_progress)?;
        self.persist_reconnect(None)
    }

    pub fn rotate_reconnect_fence(&mut self, reason: ReconnectBlockReason) -> u64 {
        if let Some(clock) = &self.ports.clock {
            self.reconnect.observed = clock.now();
        }
        if let Err(r) = self.rewind(reason) {
            // Even a failed write cannot leave the old in-memory grant usable.
            self.reconnect.progress.state.reason = Some(debt(r.why));
        }
        self.reconnect.progress.state.generation
    }

    fn check_generation(&self, expected: u64) -> Result<(), ReconnectBlockReason> {
        let current = self.reconnect.progress.state.generation;
        if expected != current {
            return Err(ReconnectBlockReason::GenerationRotated { expected, current });
        }
        Ok(())
    }
}

impl Gate {
    pub(crate) fn reconnected(&self) -> bool {
        self.reconnect.progress.state.phase == ReconnectPhase::Ready
    }

    /// Shared by all four claim paths and checked again at the wire. Local
    /// calls (including pure model candidates under Grant) need no Run claim.
    pub(crate) fn may_act_now(
        &mut self,
        times: Times,
        running: Option<core_run::TryRef>,
    ) -> Result<(), Refusal> {
        use core_run::Home;
        let blocked = || Refusal::new(core_run::words::HOME_MACHINE_ONLY, "reconnect fence held");
        let view = self.store.snapshot();
        let home = crate::tick::due::run_home(self, &view);
        let mut delegated_until = None;
        if self.reconnect.native_home {
            if self.authority_snapshot().is_some() {
                self.recheck_authority(times.authority);
            }
            if self
                .home_authority
                .invalidated
                .is_some_and(|why| why != AuthorityInvalidation::Open)
                || self
                    .authority_snapshot()
                    .is_some_and(|s| s.state == HomeLinkState::Away)
            {
                return Err(blocked());
            }
        } else {
            if self.reconnect.progress.state.phase != ReconnectPhase::Ready
                || self.reconnect.progress.offline
            {
                return Err(blocked());
            }
            self.reconnect.observed = times;
            let status = self.recheck_authority(times.authority);
            let invalid = status.snapshot != self.reconnect.binding
                || status.snapshot.is_none()
                || self
                    .reconnect
                    .progress
                    .expires_at
                    .is_some_and(|at| at <= times.authority);
            if invalid {
                let reason = status
                    .invalidated_reason
                    .unwrap_or(AuthorityInvalidation::Gap);
                self.rewind(ReconnectBlockReason::AuthorityInvalidated(reason))?;
                return Err(blocked());
            }
            if let Some(why) = status.lease_conflict {
                self.rewind(debt(why))?;
                return Err(blocked());
            }
            if home == Home::NotThisMachine
                && let Some(s) = status.snapshot
                && s.state == HomeLinkState::Handed
                && s.executor_epoch != 0
                && s.account_epoch != 0
            {
                delegated_until = s.expires_at;
            }
        }
        core_run::may_act_here(
            &view,
            &crate::open::run_here(self, times),
            home,
            delegated_until,
            times.authority,
            running,
        )
    }
}

impl Gate {
    fn exchange_stands(
        &self,
        e: ReconnectExchange,
        now: Moment,
    ) -> Result<(), ReconnectBlockReason> {
        use ReconnectBlockReason::StaleExchange;
        let me = MachineId(self.machine);
        let machines = &self.folded.machine;
        let home = machines.effective_home().ok_or(StaleExchange)?;
        let view = self.store.snapshot();
        if !self.copy.joined
            || e.peer == me
            || !machines.is_in(&me)
            || !machines.is_in(&e.peer)
            || (home != e.peer && !crate::tick::due::home_in_force(self, &view))
            || e.authenticated_at < self.reconnect.opened_at
            || e.authenticated_at > now
            || e.expires_at.is_some_and(|end| end <= now)
            || self
                .reconnect
                .progress
                .state
                .home_term
                .is_some_and(|term| term > e.home_term)
            || self
                .authority_snapshot()
                .is_some_and(|s| s.home_term > e.home_term)
        {
            return Err(StaleExchange);
        }
        if let Some(head) = core_replica::copies::rows::HandOverTermEvidence::current(&view)
            .map_err(|_| StaleExchange)?
            && (head.term != e.home_term || head.successor != home || head.cut != e.cut)
        {
            return Err(StaleExchange);
        }
        Ok(())
    }

    fn compared(&self, e: ReconnectExchange, now: Moment) -> Result<(), ReconnectBlockReason> {
        use ReconnectBlockReason::NotCaughtUp;
        let view = self.store.snapshot();
        core_replica::behind::caught_up(&view, e.peer)
            .map_err(|r| NotCaughtUp { detail: r.why })?;
        let copy = core_replica::behind::peer_copy(&view, e.peer);
        if copy.peer != e.peer
            || copy
                .compared_at
                .is_none_or(|at| at < e.authenticated_at || at > now)
        {
            return Err(NotCaughtUp {
                detail: "no compare on this authenticated link".into(),
            });
        }
        Ok(())
    }

    fn reconcile_cut(&mut self, times: Times) -> Result<(), ReconnectBlockReason> {
        if let Some(r) = crate::tick::recheck_grants(self, times).into_iter().next() {
            return Err(debt(r.why));
        }
        let view = self.store.snapshot();
        if !log::held_all(&view).is_empty() {
            return Err(debt("authority acts still held aside"));
        }
        for work in [
            core_memory::words::WORK_ERASE_CARRY,
            core_memory::words::WORK_ERASE_SWEEP,
            crate::kinds::WORK_REDACTION_SWEEP,
        ] {
            if !view.markers(&work).is_empty() {
                return Err(debt(format!("outstanding {work}")));
            }
        }
        use core_setting::{SlotRead, SlotStanding};
        let settings = &self.folded.setting;
        for slot in settings.slots() {
            if let Some((_, standing)) = settings.read(slot, &self.tables.keys, &SlotRead::NoRow)
                && !matches!(standing, SlotStanding::Settled | SlotStanding::Empty)
            {
                return Err(debt(format!("{} is {standing:?}", slot.key)));
            }
        }
        crate::tick::lease_ms(self).map_err(|r| debt(r.why))?;
        Ok(())
    }

    fn bind_contact(
        &mut self,
        e: ReconnectExchange,
        now: Moment,
    ) -> Result<(), ReconnectBlockReason> {
        use ReconnectBlockReason::StaleExchange;
        // An authenticated exchange is contact, not a grant of an executor or
        // account epoch. Only the host's unexpired Handed proof delegates work.
        let status = self.recheck_authority(now);
        if now.0.saturating_sub(e.authenticated_at.0) >= status.away_gap_ms {
            return Err(StaleExchange);
        }
        let handed = status
            .snapshot
            .filter(|s| s.home_term == e.home_term && s.state == HomeLinkState::Handed);
        if handed.is_none() {
            let contact_generation = self
                .home_authority
                .generation
                .unwrap_or(0)
                .checked_add(1)
                .ok_or(StaleExchange)?;
            self.set_authority_snapshot(AuthoritySnapshot {
                home_term: e.home_term,
                contact_generation,
                state: HomeLinkState::Linked,
                executor_epoch: 0,
                account_epoch: 0,
                expires_at: e.expires_at,
            });
            self.home_authority.contact_at = Some(e.authenticated_at);
        }
        let checked = self.recheck_authority(now);
        self.reconnect.binding = checked.snapshot;
        if let Some(reason) = checked.invalidated_reason {
            return Err(ReconnectBlockReason::AuthorityInvalidated(reason));
        }
        Ok(())
    }

    fn lookup_exposure(&self) -> Result<bool, ReconnectBlockReason> {
        use crate::effect::{IntentKey, IntentState, rows::read_intent};
        let view = self.store.snapshot();
        let mut held = core_run::open_tries(&view).iter().any(|tr| {
            tr.state() == core_run::TryState::Unconfirmed
                || (tr.started()
                    && core_run::read_work(&view, tr.work())
                        .is_some_and(|w| w.kind().name == crate::effect::rows::KIND_SEND_WORK))
        });
        for marker in view.markers(&crate::kinds::WORK_INTENT_OPEN) {
            let key =
                IntentKey::from_bytes(&marker.key).ok_or_else(|| debt("invalid open intent"))?;
            let row = read_intent(&view, &key)
                .map_err(|r| debt(r.why))?
                .ok_or_else(|| debt("missing open intent"))?;
            if row.under.iter().any(|id| {
                self.folded
                    .grant
                    .end_of(&core_grant::GrantId(*id))
                    .is_some()
            }) {
                return Err(debt("an open intent's grant ended"));
            }
            if row.tries == 0 {
                crate::switch::dispatches(self, &view, row.hold, self.reconnect.observed.authority)
                    .map_err(|r| debt(r.why))?;
                match crate::meter::release(&view, &row).map_err(|r| debt(r.why))? {
                    crate::meter::Release::Go => {}
                    crate::meter::Release::Wait => return Err(debt("unsettled paying act")),
                    crate::meter::Release::Refuse(r) => return Err(debt(r.why)),
                }
            }
            if let Some(bound) = row.bound {
                bound
                    .still_holds_for(&view, &row.request, &key.call, row.bound_call.as_ref())
                    .map_err(|r| debt(r.why))?;
            }
            if row
                .read
                .iter()
                .any(|(key, version)| !crate::call::read_stands(&view, key, version))
            {
                return Err(debt("an intent read a removed or changed row"));
            }
            // A prior send is for GA-5 lookup, not a new claim. Its hold stays
            // on its own lane and need not prevent recovery of unrelated work.
            held |= row.state == IntentState::Unknown || row.tries > 0;
        }
        Ok(held)
    }
}

impl Gate {
    fn begin_reconnect(&mut self, e: ReconnectExchange, offline: bool) -> Result<(), Refusal> {
        self.reconnect.native_home = false;
        self.reconnect.binding = None;
        let progress = &mut self.reconnect.progress;
        progress.offline |= offline;
        progress.authenticated_at = Some(e.authenticated_at);
        progress.expires_at = e.expires_at;
        let state = &mut progress.state;
        state.phase = ReconnectPhase::Sync;
        state.peer = Some(e.peer);
        state.home_term = Some(e.home_term);
        state.cut = Some(e.cut);
        state.last_exchange_id = Some(e.exchange_id);
        state.reason = None;
        self.persist_reconnect(Some(ExchangeReceipt {
            exchange: e,
            applied: false,
        }))
    }

    // The caller holds the Gate writer through every phase. Store each boundary
    // before doing the next phase's work; a reboot keeps evidence, not Ready.
    fn advance_reconnect(&mut self, expected: u64, e: ReconnectExchange) -> Result<(), Refusal> {
        use ReconnectPhase::*;
        let times = self.reconnect.observed;
        let phase = self.reconnect.progress.state.phase;
        let step = self.check_generation(expected).and_then(|()| {
            self.exchange_stands(e, times.authority)?;
            match phase {
                Sync => self.compared(e, times.authority).map(|_| Reconcile),
                Reconcile => self.reconcile_cut(times).map(|_| Fence),
                Fence => self.bind_contact(e, times.authority).map(|_| Lookup),
                Lookup => {
                    let held = self.lookup_exposure()?;
                    self.compared(e, times.authority)?;
                    self.check_generation(expected)?;
                    if held {
                        self.reconnect.progress.state.reason =
                            Some(debt("unresolved wire exposure"));
                    }
                    if self.reconnect.progress.offline {
                        self.reconnect.progress.state.reason =
                            Some(ReconnectBlockReason::OfflineExternalHold);
                    }
                    Ok(Ready)
                }
                Fenced | Ready => Err(ReconnectBlockReason::StaleExchange),
            }
        });
        let next = match step {
            Ok(next) => next,
            Err(reason @ ReconnectBlockReason::GenerationRotated { .. }) => {
                self.reconnect.progress.state.reason = Some(reason);
                return self.persist_reconnect(None);
            }
            Err(reason) => return self.rewind(reason),
        };
        self.reconnect.progress.state.phase = next;
        let receipt = (phase == Sync).then_some(ExchangeReceipt {
            exchange: e,
            applied: true,
        });
        self.persist_reconnect(receipt)
    }

    pub fn reconnect_and_replay(
        &mut self,
        exchange: ReconnectExchange,
        units: Vec<Vec<u8>>,
        times: Times,
        mut ask: Option<AskSender<'_>>,
        at_home_phone_journal: bool,
    ) -> Result<ReplayStepReport, Refusal> {
        use ReconnectBlockReason::StaleExchange;
        use ReconnectPhase::{Fenced, Ready};
        self.serves()?;
        self.reconnect.observed = times;
        let generation = self.reconnect.progress.state.generation;
        let view = self.store.snapshot();
        let e = exchange;
        let mut receive = ReceiveReport::default();
        let mut already_applied = false;
        let mut reclaimed_tries = 0;
        if let Some(row) = view.get(&exchange_key(e.exchange_id)) {
            let receipt: ExchangeReceipt = row.read().ok_or_else(unreadable_progress)?;
            if receipt.applied && receipt.exchange == e {
                already_applied = true;
            } else {
                self.rewind(StaleExchange)?;
            }
        } else if self.exchange_stands(e, times.authority).is_err()
            || self
                .reconnect
                .progress
                .authenticated_at
                .is_some_and(|at| e.authenticated_at <= at)
            || (at_home_phone_journal && !crate::tick::due::home_in_force(self, &view))
        {
            self.rewind(StaleExchange)?;
        } else {
            self.begin_reconnect(e, at_home_phone_journal)?;
            let before = self.seq();
            let count = units.len();
            receive = self.receive_and_publish(e.peer, units, times, &mut ask);
            self.note_came_in(before);
            if before != self.seq() {
                self.notify_observing_ports(times);
            }
            already_applied = count > 0 && receive.known == count;
            if let Some(r) = receive.refused.first() {
                self.rewind(debt(r.why.clone()))?;
            } else if receive.waiting != 0 {
                self.rewind(debt("missing replay bytes"))?;
            } else {
                while !matches!(self.reconnect.progress.state.phase, Fenced | Ready) {
                    self.advance_reconnect(generation, e)?;
                }
            }
        }
        let eligible =
            self.reconnect.progress.state.phase == Ready && self.may_act_now(times, None).is_ok();
        if eligible && !self.reconnect.progress.state.reclaimed_after_restart {
            reclaimed_tries = match crate::open::after_restart(self, times) {
                Ok(count) => count,
                Err(r) => {
                    self.rewind(debt(r.why.clone()))?;
                    return Err(r);
                }
            };
            self.reconnect.progress.state.reclaimed_after_restart = true;
            self.persist_reconnect(None)?;
        }
        let state = self.reconnect_state();
        Ok(ReplayStepReport {
            generation: state.generation,
            phase: state.phase,
            receive,
            replayed_cut: e.cut,
            already_applied,
            reclaimed_tries,
            external_release_held: !eligible || state.reason.is_some(),
            reason: state.reason,
        })
    }
}

#[cfg(test)]
mod reconnect_tests {
    use super::tests::{fixture, id, me, t};
    use super::*;
    use crate::core_body::part_b::machine;
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::{CallAnswer, CallReq, tick};
    use core_grant::Reach;
    use core_run::{TryState, WorkId};
    use core_secret::Keystore;
    use tempfile::TempDir;

    fn on_disk(dir: &TempDir, start: Start, ms: u64) -> Gate {
        OpenArgs::new(
            StoreAt::Folder(dir.path().join("data")),
            Keystore::open(&dir.path().join("keys")).unwrap(),
            t(ms),
        )
        .start(start)
        .first_person("Owner")
        .open()
        .unwrap()
    }

    fn leaf(dir: &TempDir, ms: u64) -> Gate {
        on_disk(dir, Start::Joining, ms)
    }

    fn call(
        g: &mut Gate,
        signer: Option<&Gate>,
        verb: Name,
        input: &impl Serialize,
        ms: u64,
    ) -> CallAnswer {
        let args = postcard::to_allocvec(input).unwrap();
        let call = CallId::of(&[&args, &ms.to_le_bytes()]);
        let presented = signer
            .unwrap_or(g)
            .present_signing_key(call, t(ms))
            .unwrap();
        g.call(
            CallReq {
                call,
                verb,
                presented,
                input: core_pack_api::ActInput {
                    args,
                    ..Default::default()
                }
                .encode(),
                for_whom: None,
                place: log::log_place(),
            },
            t(ms),
        )
    }

    fn paired(dir: &TempDir) -> (Gate, Gate) {
        let home = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), t(1))
            .start(Start::OwnersKey)
            .first_person("Owner")
            .open()
            .unwrap();
        pair_leaf(home, dir)
    }

    fn pair_leaf(mut home: Gate, dir: &TempDir) -> (Gate, Gate) {
        let mut b = leaf(dir, 2);
        let args = machine::ShowLinkArgs {
            reach: Reach::Vault,
            answer: None,
            temporary: None,
        };
        let CallAnswer::Done { output, .. } = call(&mut home, None, machine::SHOW_LINK, &args, 3)
        else {
            panic!("pairing offer");
        };
        let answer = b
            .answer_pairing(&postcard::from_bytes(&output).unwrap(), t(4))
            .unwrap();
        assert!(matches!(
            call(&mut home, None, machine::REDEEM, &answer, 5),
            CallAnswer::Done { .. }
        ));
        exchange(&mut home, &mut b, t(6));
        assert_eq!(b.folded.machine.effective_home(), Some(me(&home)));
        (home, b)
    }

    fn land(g: &mut Gate, batch: Batch, ms: u64) {
        let commit = tick::CoreCommit::new(g, tick::VERB_TICK, &ms.to_le_bytes()).batch(batch);
        tick::land(g, commit, t(ms)).unwrap();
    }

    fn proof(peer: MachineId, ms: u64) -> ReconnectExchange {
        ReconnectExchange {
            peer,
            home_term: 1,
            cut: id("compare"),
            exchange_id: id(&format!("contact {ms}")),
            authenticated_at: Moment(ms),
            expires_at: Some(Moment(ms + 100)),
        }
    }

    fn compare(g: &mut Gate, e: ReconnectExchange) {
        use core_replica::behind::{StoredBehind, move_copy, peer_copy};
        use core_replica::{BehindMove, BehindState};
        let view = g.store.snapshot();
        let by = match peer_copy(&view, e.peer).state {
            StoredBehind::NotFilled => BehindMove::Fill,
            StoredBehind::CaughtUp => BehindMove::Change,
            other => panic!("{other:?}"),
        };
        let batch = move_copy(&view, e.peer, by, BehindState::Behind, None).unwrap();
        land(g, batch, e.authenticated_at.0);
        let batch = core_replica::exchanged(
            &g.store.snapshot(),
            e.peer,
            e.cut,
            e.cut,
            e.authenticated_at,
        )
        .unwrap();
        land(g, batch, e.authenticated_at.0);
    }

    fn hand_lane(g: &mut Gate, e: ReconnectExchange) {
        g.set_authority_snapshot(AuthoritySnapshot {
            home_term: e.home_term,
            contact_generation: e.authenticated_at.0,
            state: HomeLinkState::Handed,
            executor_epoch: 2,
            account_epoch: 3,
            expires_at: e.expires_at,
        });
    }

    fn abandoned(g: &mut Gate, started: bool) -> core_run::TryId {
        let act = if started { id("wire") } else { id("unstarted") };
        let here = crate::open::run_here(g, t(10));
        let new = core_run::NewWork {
            work: WorkId(act),
            kind: core_run::WorkKind::new(crate::effect::rows::KIND_SEND_WORK),
            place: log::log_place(),
            paid: false,
            named: [me(g)].into_iter().collect(),
            root: None,
            started_under: core_run::StartedUnder { act, grant: None },
            parent: None,
        };
        let holder = tick::due::worker(g);
        let (tr, batch) = core_run::enqueue(&g.store.snapshot(), &here, new, 60).unwrap();
        land(g, batch, 10);
        let batch = if started {
            core_run::claim_and_start(&g.store.snapshot(), &here, tr, holder, 60, true, None)
        } else {
            core_run::claim(&g.store.snapshot(), &here, tr, holder, 60, None)
        };
        land(g, batch.unwrap(), 10);
        tr
    }

    fn interrupted_pack_work(g: &mut Gate) -> core_run::TryId {
        let here = crate::open::run_here(g, t(12));
        let new = core_run::NewPackWork {
            pack: &Name::new("notes"),
            kind: &Name::new("notes.index"),
            may_be_taken_again: true,
            tried_again_on: &[],
            key: b"index",
            bytes: &[],
            place: log::log_place(),
            started_under: core_run::StartedUnder {
                act: id("index"),
                grant: None,
            },
            asker: None,
            started_by: None,
        };
        let work = core_run::pack_work_id(new.pack, new.kind, new.key);
        let batch = core_run::enqueue_pack_work(&g.store.snapshot(), &here, new, 60).unwrap();
        land(g, batch, 12);
        let view = g.store.snapshot();
        let tr = core_run::open_try_of(&view, work).unwrap().id();
        let holder = tick::due::worker(g);
        let batch = core_run::claim_and_start(&view, &here, tr, holder, 60, true, None).unwrap();
        land(g, batch, 12);
        tr
    }

    #[test]
    fn sole_home_restart_reclaims_pack_work_but_not_a_started_send() {
        for start in [Start::NoRootYet, Start::OwnersKey] {
            let dir = tempfile::tempdir().unwrap();
            let mut g = on_disk(&dir, start, 1);
            let wire = abandoned(&mut g, true);
            let pack = interrupted_pack_work(&mut g);
            drop(g);
            let mut g = on_disk(&dir, Start::NoRootYet, 20);
            let state = g.reconnect_state();
            assert_eq!(state.phase, ReconnectPhase::Ready);
            assert!(state.reclaimed_after_restart);
            assert!(state.peer.is_none() && state.reason.is_none());
            assert!(state.last_exchange_id.is_none() && g.authority_snapshot().is_none());
            assert!(g.may_act_now(t(20), None).is_ok());
            let view = g.store.snapshot();
            let ready = core_run::ready(&view);
            assert_eq!(ready.len(), 1);
            let next = core_run::read_try(&view, ready[0]).unwrap();
            assert_eq!(next.goes_on_from(), Some(pack));
            assert_eq!(
                core_run::read_try(&view, wire).unwrap().state(),
                TryState::Unconfirmed
            );
        }
    }

    #[test]
    fn a_paired_home_cannot_reclaim_on_open_or_first_tick() {
        let dir = tempfile::tempdir().unwrap();
        let peer_dir = tempfile::tempdir().unwrap();
        let home = on_disk(&dir, Start::OwnersKey, 1);
        let (mut g, b) = pair_leaf(home, &peer_dir);
        let pack = interrupted_pack_work(&mut g);
        let running = core_run::read_try(&g.store.snapshot(), pack).unwrap();
        drop(g);
        let mut g = on_disk(&dir, Start::NoRootYet, 100);
        let state = g.reconnect_state();
        assert_eq!(state.phase, ReconnectPhase::Fenced);
        assert!(!state.reclaimed_after_restart);
        g.tick(t(101), tick::TickBudget::default());
        let view = g.store.snapshot();
        assert_eq!(core_run::read_try(&view, pack).unwrap(), running);
        assert!(core_run::ready(&view).is_empty());

        let e = proof(me(&b), 102);
        compare(&mut g, e);
        let result = g
            .reconnect_and_replay(e, vec![], t(102), None, false)
            .unwrap();
        assert_eq!(result.phase, ReconnectPhase::Ready, "{result:?}");
        assert_eq!(result.reclaimed_tries, 1);
        let view = g.store.snapshot();
        let ready = core_run::ready(&view);
        assert_eq!(ready.len(), 1);
        let next = core_run::read_try(&view, ready[0]).unwrap();
        assert_eq!(next.goes_on_from(), Some(pack));
    }

    #[test]
    fn a_saved_fence_or_peer_prevents_local_recovery_even_without_a_root() {
        for (start, saved_fence) in [
            (Start::NoRootYet, true),
            (Start::NoRootYet, false),
            (Start::OwnersKey, true),
            (Start::OwnersKey, false),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let mut g = on_disk(&dir, start, 1);
            let pack = interrupted_pack_work(&mut g);
            if saved_fence {
                g.rotate_reconnect_fence(ReconnectBlockReason::RestartFenced);
            } else {
                compare(&mut g, proof(MachineId(id("peer")), 15));
            }
            drop(g);
            let g = on_disk(&dir, Start::NoRootYet, 20);
            assert_eq!(g.reconnect_state().phase, ReconnectPhase::Fenced);
            let tr = core_run::read_try(&g.store.snapshot(), pack).unwrap();
            assert_eq!(tr.state(), TryState::Running);
        }
    }

    #[test]
    fn partition_and_two_reopens_need_a_new_compare_and_an_explicit_lane() {
        let dir = tempfile::tempdir().unwrap();
        let (home, mut b) = paired(&dir);
        let tr = abandoned(&mut b, false);
        let original = core_run::read_try(&b.store.snapshot(), tr).unwrap();
        let old = proof(me(&home), 20);
        compare(&mut b, old);
        for ms in [100_000, 200_000] {
            drop(b);
            b = leaf(&dir, ms);
            assert_eq!(b.reconnect_state().phase, ReconnectPhase::Fenced);
            b.tick(t(ms), tick::TickBudget::default());
            let view = b.store.snapshot();
            assert_eq!(core_run::read_try(&view, tr).unwrap(), original);
            assert!(core_run::renewals(&view, tr).is_empty());
            assert!(core_run::ready(&view).is_empty());
            assert!(b.may_act_now(t(ms), None).is_err());
        }
        let attempt = proof(me(&home), 200_001);
        let blocked = b
            .reconnect_and_replay(attempt, vec![], t(200_001), None, false)
            .unwrap();
        assert!(matches!(
            blocked.reason,
            Some(ReconnectBlockReason::NotCaughtUp { .. })
        ));
        let e = proof(me(&home), 200_002);
        compare(&mut b, e);
        hand_lane(&mut b, e);
        let ready = b
            .reconnect_and_replay(e, vec![], t(200_002), None, false)
            .unwrap();
        assert_eq!(
            (ready.phase, ready.reclaimed_tries),
            (ReconnectPhase::Ready, 1)
        );
        let seq = b.seq();
        let again = b
            .reconnect_and_replay(e, vec![], t(200_003), None, false)
            .unwrap();
        assert!(again.already_applied);
        assert_eq!((again.reclaimed_tries, b.seq()), (0, seq));
        assert!(b.may_act_now(t(200_102), None).is_err());
        assert_eq!(b.reconnect_state().phase, ReconnectPhase::Fenced);
        drop(b);
        let mut b = leaf(&dir, 200_103);
        let replay = b
            .reconnect_and_replay(e, vec![], t(200_103), None, false)
            .unwrap();
        assert!(replay.already_applied && replay.external_release_held);
        assert_eq!(b.reconnect_state().cut, Some(e.cut));
        assert!(!b.reconnect_state().reclaimed_after_restart);
    }

    #[test]
    fn each_crash_boundary_and_rotation_at_lookup_preserve_the_same_ready_and_held_work() {
        use ReconnectPhase::*;
        for stop in [
            None,
            Some(Sync),
            Some(Reconcile),
            Some(Fence),
            Some(Lookup),
            Some(Ready),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let (home, mut b) = paired(&dir);
            let abandoned = [abandoned(&mut b, false), abandoned(&mut b, true)];
            drop(b);
            let mut b = leaf(&dir, 100);
            if let Some(stop) = stop {
                let e = proof(me(&home), 110);
                compare(&mut b, e);
                hand_lane(&mut b, e);
                let generation = b.reconnect_state().generation;
                b.reconnect.observed = t(110);
                b.begin_reconnect(e, false).unwrap();
                while b.reconnect_state().phase != stop {
                    b.advance_reconnect(generation, e).unwrap();
                    assert_ne!(b.reconnect_state().phase, Fenced);
                }
                if stop == Lookup {
                    let current = b.rotate_reconnect_fence(ReconnectBlockReason::RestartFenced);
                    b.advance_reconnect(generation, e).unwrap();
                    assert_eq!(
                        b.reconnect_state().reason,
                        Some(ReconnectBlockReason::GenerationRotated {
                            expected: generation,
                            current,
                        })
                    );
                    assert!(b.authority_snapshot().is_none());
                }
                drop(b);
                b = leaf(&dir, 120);
                assert_eq!(b.reconnect_state().phase, Fenced);
                assert_eq!(b.reconnect_state().last_exchange_id, Some(e.exchange_id));
                assert!(b.reconnect_state().generation > generation);
                assert!(core_run::ready(&b.store.snapshot()).is_empty());
            }
            let e = proof(me(&home), 130);
            compare(&mut b, e);
            hand_lane(&mut b, e);
            let result = b
                .reconnect_and_replay(e, vec![], t(130), None, false)
                .unwrap();
            assert_eq!(result.phase, Ready, "{result:?}");
            assert!(result.external_release_held);
            let view = b.store.snapshot();
            let ready = core_run::ready(&view);
            assert_eq!(ready.len(), 1);
            assert_eq!(
                core_run::read_try(&view, ready[0]).unwrap().goes_on_from(),
                Some(abandoned[0])
            );
            let here = crate::open::run_here(&b, t(131));
            let worker = tick::due::worker(&b);
            let batch = core_run::claim(&view, &here, ready[0], worker, 10, None).unwrap();
            land(&mut b, batch, 131);
            assert!(core_run::ready(&b.store.snapshot()).is_empty());
            assert_eq!(
                core_run::read_try(&view, abandoned[1]).unwrap().state(),
                TryState::Unconfirmed
            );
        }
    }

    #[test]
    fn phone_replay_at_home_applies_units_once_but_never_releases_the_wire() {
        let mut f = fixture(true, Reach::Vault);
        exchange(&mut f.a, &mut f.b, t(50));
        let note = super::tests::put_note(&mut f.b, &f.o, "draft", "me", "offline", 60);
        let units = f.b.units_for(me(&f.a), t(61));
        let e = proof(me(&f.b), 62);
        compare(&mut f.a, e);
        let phone =
            f.a.reconnect_and_replay(e, units.clone(), t(62), None, true)
                .unwrap();
        assert_eq!(
            phone.reason,
            Some(ReconnectBlockReason::OfflineExternalHold),
            "{phone:?}"
        );
        assert!(phone.external_release_held && f.a.store.snapshot().get(&note).is_some());
        let seq = f.a.seq();
        let again =
            f.a.reconnect_and_replay(e, units, t(63), None, true)
                .unwrap();
        assert!(again.already_applied && again.external_release_held);
        assert_eq!(f.a.seq(), seq);
        assert!(f.a.may_act_now(t(63), None).is_err());
        let lower = ReconnectExchange {
            home_term: 0,
            ..proof(me(&f.b), 64)
        };
        let stale =
            f.a.reconnect_and_replay(lower, vec![], t(64), None, false)
                .unwrap();
        assert_eq!(stale.reason, Some(ReconnectBlockReason::StaleExchange));
        let reused = ReconnectExchange {
            cut: id("other cut"),
            ..e
        };
        let stale =
            f.a.reconnect_and_replay(reused, vec![], t(65), None, false)
                .unwrap();
        assert_eq!(stale.reason, Some(ReconnectBlockReason::StaleExchange));
    }

    #[test]
    fn only_an_authorized_gap_change_can_shorten_contact_and_conflicting_leases_hold_the_cut() {
        use core_decls::setting::{SettingPlace, SlotValue, Value};
        let mut f = fixture(true, Reach::Vault);
        let place = SettingPlace::Machine(f.a.machine);
        let slot = SlotValue {
            key: keys::AWAY_GAP_MS,
            place,
            value: Value::Int(17),
        };
        let set = crate::core_body::part_a::setting::SET;
        assert_eq!(f.a.recheck_authority(Moment(50)).away_gap_ms, 300_000);
        let other = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), t(51))
            .start(Start::OwnersKey)
            .first_person("Other")
            .open()
            .unwrap();
        assert!(matches!(
            call(&mut f.a, Some(&other), set.clone(), &slot, 52),
            CallAnswer::Refused { .. }
        ));
        assert_eq!(f.a.recheck_authority(Moment(53)).away_gap_ms, 300_000);
        assert!(matches!(
            call(&mut f.a, None, set.clone(), &slot, 54),
            CallAnswer::Done { .. }
        ));
        assert_eq!(f.a.recheck_authority(Moment(55)).away_gap_ms, 17);
        let e = proof(me(&f.b), 60);
        compare(&mut f.a, e);
        let stale =
            f.a.reconnect_and_replay(e, vec![], t(77), None, false)
                .unwrap();
        assert_eq!(stale.reason, Some(ReconnectBlockReason::StaleExchange));
        for (at, key) in [(80, keys::TRY_LEASE_MS), (81, core_run::KEY_LEASE_MS)] {
            let slot = SlotValue {
                key,
                place,
                value: Value::Int(60_000 + at as i64),
            };
            assert!(matches!(
                call(&mut f.a, None, set.clone(), &slot, at),
                CallAnswer::Done { .. }
            ));
        }
        let e = proof(me(&f.b), 90);
        compare(&mut f.a, e);
        let held =
            f.a.reconnect_and_replay(e, vec![], t(90), None, false)
                .unwrap();
        assert!(matches!(
            held.reason,
            Some(ReconnectBlockReason::UnreconciledDebt { .. })
        ));
        assert_eq!(held.phase, ReconnectPhase::Fenced);
        let draft = super::tests::put_note(&mut f.a, &f.o, "local", "me", "draft", 91);
        assert!(f.a.store.snapshot().get(&draft).is_some());
    }
}

// In key order within the settings part of a full pass. The ordinary travel checks still
// apply: in particular a local view of a signed setting never travels in place of its act.
const SETTING_TABLES: &[Name] = &[
    core_setting::TABLE_ACCEPTED,
    core_setting::TABLE_DEFAULT,
    core_setting::TABLE_FIT,
    core_setting::TABLE_MARK,
    core_setting::TABLE_SHAPE,
    core_setting::TABLE_VALUE,
];

fn tier(unit: &Unit) -> u8 {
    match unit {
        Unit::Act(_) => 0,
        Unit::Catalogue(_) => 1,
        Unit::Row(c) if SETTING_TABLES.contains(&c.key.table) => 1,
        u if model_ids::carries_a_number(u) => 3,
        _ => 2,
    }
}

// The whole-list entries already have acts in ancestry order and catalogue rows first.
// Move only the settings and short numbers, retaining the sender's exact encoded bytes.
fn order_whole_pass(units: &mut [Vec<u8>]) {
    units.sort_by_cached_key(|bytes| core_replica::decode(bytes).map_or(2, |u| tier(&u)));
}

impl Gate {
    /// Takes in encoded units that arrived from another machine of the vault. A row that names large bytes this
    /// machine lacks waits ([`ReceiveReport::waiting`]): this entry has no way to ask for them.
    pub fn receive(&mut self, from: MachineId, units: Vec<Vec<u8>>, times: Times) -> ReceiveReport {
        let before = self.seq();
        let report = self.receive_and_publish(from, units, times, &mut None);
        self.note_came_in(before);
        if self.seq() != before {
            self.notify_observing_ports(times);
        }
        report
    }

    /// [`Gate::receive`], with the way to ask the sending machine for the large bytes its rows name (need G3 on a
    /// second machine): a row lands with its bytes in one commit or not at all. Every piece is asked by the row
    /// and the hash, bounded by this machine's two Settings for large bytes, and kept only when the whole is the
    /// bytes the hash names; a unit over the bound is refused before a byte is asked.
    pub fn receive_asking(&mut self, from: MachineId, units: Vec<Vec<u8>>, times: Times, ask: AskSender<'_>) -> ReceiveReport {
        let before = self.seq();
        let report = self.receive_and_publish(from, units, times, &mut Some(ask));
        self.note_came_in(before);
        if self.seq() != before {
            self.notify_observing_ports(times);
        }
        report
    }

    /// This machine's answer to one encoded ask of `peer` for a piece of the large bytes of a row
    /// ([`AskSender`]). The ask is judged again every time on what this machine's sender gives that machine now:
    /// a machine that is not sent the row is served no byte of it, and a hash alone opens nothing. The host proves
    /// `peer` as it proves the machine it sends units to; nothing here does.
    /// VA-4: a vault that is deleted, gone or erased serves nothing.
    pub fn piece_for(&self, peer: MachineId, ask: &[u8], times: Times) -> Result<Vec<u8>, Refusal> {
        self.hands_out()?;
        send::piece_for(self, peer, ask, times)
    }

    /// What a hand-over to another machine checks first: the vault serves, and the commits of plain reads that wait
    /// for the disk are written (row read-receipts-reach-disk-as-one-group), so nothing leaves the machine after a
    /// commit a crash could take back. A write of them that fails sends nothing.
    fn hands_out(&self) -> Result<(), Refusal> {
        self.serves()?;
        self.store.drain_waiting()
    }

    fn receive_and_publish(
        &mut self,
        from: MachineId,
        units: Vec<Vec<u8>>,
        times: Times,
        ask: &mut Option<AskSender<'_>>,
    ) -> ReceiveReport {
        self.publish_after(|gate| gate.receive_through(from, units, times, ask))
    }

    fn receive_through(
        &mut self,
        from: MachineId,
        units: Vec<Vec<u8>>,
        times: Times,
        ask: &mut Option<AskSender<'_>>,
    ) -> ReceiveReport {
        let mut report = ReceiveReport::default();
        // VA-4: a vault that is deleted, gone or erased takes nothing in.
        if let Err(refusal) = self.serves() {
            report.refused.push(refusal);
            return report;
        }
        // A temporary machine past its end has no standing Grant: nothing of it is taken (acts,
        // catalogue or rows), whether or not it gave itself up.
        if self.folded.rooted
            && from != MachineId(self.machine)
            && self.folded.machine.temporary_use(&from).is_some()
            && handed::carriage_of(&self.folded.grant, from, times.authority).is_nothing()
        {
            if !units.is_empty() {
                let refusal = if !self.folded.machine.is_in(&from) {
                    Refusal::new(
                        core_replica::words::SENDER_REMOVED,
                        format!("the temporary machine {from} is no longer in the vault"),
                    )
                } else {
                    Refusal::new(
                        core_replica::words::SENDER_MAY_NOT_CARRY,
                        format!("the temporary machine {from}'s Grant has ended; nothing of it is taken"),
                    )
                };
                report.refused.resize(units.len(), refusal);
            }
            return report;
        }
        let cx = Receiving { from, call: receive_call(from, times), times };
        let home_before = self.folded.machine.effective_home();
        let mut decoded = Vec::with_capacity(units.len());
        for bytes in &units {
            match core_replica::decode(bytes) {
                Ok(unit) => decoded.push(as_act(unit)),
                // An unknown form is refused with Replica's word (`replica.unit_format`).
                Err(refusal) => report.refused.push(refusal),
            }
        }
        // Keep ancestry and the sender's order within each tier. Large-byte bounds read
        // the committed Store, not the overlay of the pending run.
        decoded.sort_by_key(tier);
        let after_settings = decoded.partition_point(|u| tier(u) <= 1);
        let mut run: Option<RowRun> = None;
        let mut i = 0;
        while i < decoded.len() {
            if matches!(decoded[i], Unit::Act(_)) {
                flush(self, &mut run, &cx, &mut report, ask);
                let n = decoded[i..].iter().take_while(|u| matches!(u, Unit::Act(_))).count();
                let acts: Vec<SignedAct> = decoded[i..i + n]
                    .iter()
                    .filter_map(|u| match u {
                        Unit::Act(a) => Some(a.clone()),
                        _ => None,
                    })
                    .collect();
                take_acts(self, &cx, &acts, &mut report);
                // GA-10b: a copy that joins has joined once the vault's log is in.
                if !self.copy.joined {
                    self.copy = crate::open::copy_state_here(&self.store.snapshot());
                    // A copy that has joined may seal to a public key again: its parked seals are owed their next run.
                    self.parked_seals_owed |= self.copy.joined;
                }
                i += n;
            } else {
                if i == after_settings {
                    flush(self, &mut run, &cx, &mut report, ask);
                }
                take_unit(self, &cx, &mut run, &decoded[i], &mut report, ask);
                i += 1;
            }
        }
        flush(self, &mut run, &cx, &mut report, ask);
        // SKILL-N3: the role table the Gate judges by is read again from the rows as they now stand. A fold step
        // reads it, but a row taken in without one (the default a copy that joined gets) left the one read before:
        // a member held no power of a pack's role preset there until the next open.
        if report.taken > 0 {
            let snap = self.store.snapshot();
            let folded = std::sync::Arc::make_mut(&mut self.folded);
            folded.refresh_role_table(&snap, &self.tables.keys);
            folded.refresh_active_catalogue(&snap, &self.tables);
        }
        // A pick of the home that arrived and makes this machine the home makes the jobs wanted
        // once in the vault due here (step 3, 1.12: "arm | The Gate, in the commit that makes the
        // job due"; TRIAL[gate-jb-7]).
        self.refresh_read_handle();
        let home_now = self.folded.machine.effective_home();
        if home_now != home_before && home_now == Some(MachineId(self.machine)) {
            match crate::open::arm_jobs_here(self, times) {
                Ok(receipt) => report.receipts.extend(receipt),
                Err(refusal) => report.refused.push(refusal),
            }
        }
        report
    }

    /// The encoded units this machine would send `peer` now: only what the peer's Grant and
    /// residence level admit, never what was erased (RP-4, RP-6).
    /// VA-4: a vault that is deleted, gone or erased sends nothing.
    pub fn units_for(&self, peer: MachineId, times: Times) -> Vec<Vec<u8>> {
        if self.hands_out().is_err() {
            return Vec::new();
        }
        let mut units = send::units_for(self, peer, times);
        order_whole_pass(&mut units);
        units
    }

    /// The encoded units this machine sends `peer` now when it holds what this machine handed it up to `base` (the
    /// commit it applied, and the mark of its wants then): only the rows the Store's feed names since that commit
    /// (Replica's `units_for_rows`), with the same judgement as [`Gate::units_for`]. The whole vault is passed over
    /// ([`Gate::units_for`]) only for a peer with no base (new to this open), when its wants changed, when the feed
    /// no longer keeps what follows the base, and for a peer behind an erase; [`Pass`] says which.
    pub fn units_since(&self, peer: MachineId, times: Times, base: Option<(u64, Id)>) -> Handing {
        self.units_owed(peer, times, base, None)
    }

    /// [`Gate::units_since`] for a peer owed more than what changed since `base`: `owes` names why (a hand-over
    /// left rows out because their large bytes could not be read here, or the peer said it refused units of one),
    /// and then the whole vault is passed over. The mark of the peer's wants carries the kinds whose rows stay on
    /// this machine: a kind that starts to travel (a pack's accepted upgrade) is a change of the mark, and the whole
    /// vault is passed over once. [`Handing::left_out`] says what this hand-over leaves owed.
    pub fn units_owed(&self, peer: MachineId, times: Times, base: Option<(u64, Id)>, owes: Option<&'static str>) -> Handing {
        if self.serves().is_err() {
            return Handing::nothing("the vault serves nothing");
        }
        if self.store.drain_waiting().is_err() {
            return Handing::nothing("the commits of plain reads that wait could not be written");
        }
        let mut handing = send::units_since(self, peer, times, base, owes);
        order_whole_pass(&mut handing.units);
        handing
    }

    /// The commit up to which the Store's feed is no longer kept.
    pub fn feed_pruned_through(&self) -> u64 {
        self.store.feed_pruned_through()
    }

    /// The turns whose key begins with `prefix` (a room's) that came in from another machine after commit `after`,
    /// each once, in the order they came in, with the commit now; `None` when this open does not hold every turn that
    /// came in after `after` (a host that started since, or a list that let them go): then the reader reads the room
    /// back once (row m3-late-carried-answer-is-recalled). A read of keys the caller's own reads then judge.
    pub fn turns_came_in(&self, prefix: &[u8], after: u64) -> Option<(u64, Vec<core_rows::store::RowKey>)> {
        let commit = self.seq();
        if after < self.came_in_from || after > commit {
            return None;
        }
        let mut keys: Vec<core_rows::store::RowKey> = Vec::new();
        for (_, key) in self.came_in.iter().filter(|(seq, key)| *seq > after && key.key.starts_with(prefix)) {
            if !keys.contains(key) {
                keys.push(key.clone());
            }
        }
        Some((commit, keys))
    }

    /// Notes the turn rows the commits after `before` took in from another machine ([`Gate::turns_came_in`]).
    fn note_came_in(&mut self, before: u64) {
        for entry in self.store.feed_since(before) {
            if !entry.deleted && entry.key.table == core_rows::conversation::TABLE_TURN {
                self.came_in.push_back((entry.seq, entry.key));
            }
        }
        self.cut_came_in();
    }

    fn cut_came_in(&mut self) {
        while self.came_in.len() > crate::CAME_IN_MOST {
            if let Some((seq, _)) = self.came_in.pop_front() {
                self.came_in_from = self.came_in_from.max(seq);
            }
        }
    }

    /// The turn rows noted as come in ([`Gate::turns_came_in`]) by a commit after `after`, each with that commit, in
    /// the order they came in; with the commit after which the list holds every turn that came in. What a host keeps
    /// beside the Store as a derived file, to give back at its next open ([`Gate::take_back_came_in`]).
    pub fn came_in_after(&self, after: u64) -> (u64, Vec<(u64, core_rows::store::RowKey)>) {
        (self.came_in_from, self.came_in.iter().filter(|(seq, _)| *seq > after).cloned().collect())
    }

    /// Takes back at open what a host kept of the turns that came in before (row
    /// m3-carried-answer-recalled-after-restart): `kept`, the turn rows (each with the commit that took it in) that
    /// came in after commit `from`, written through commit `through`. The commits after `through` up to this open's
    /// (a receive the file missed, a stop between its commit and its line, and this machine's own writes) are read
    /// from the Store's feed: every turn row among them is noted, a superset the reader's own reads judge. Taken only
    /// when it fits this Store (`from` <= `through` <= its commit) and its feed still keeps what follows `through`;
    /// else nothing is taken and the reader reads the room back once, as after any open. At most [`crate::CAME_IN_MOST`].
    /// Only before anything came in at this open.
    pub fn take_back_came_in(&mut self, from: u64, through: u64, kept: Vec<(u64, core_rows::store::RowKey)>) -> bool {
        let commit = self.seq();
        if !self.came_in.is_empty() || from > through || through > commit || self.store.feed_pruned_through() > through {
            return false;
        }
        let mut list: Vec<(u64, core_rows::store::RowKey)> = kept.into_iter().filter(|(seq, key)| *seq > from && *seq <= through && key.table == core_rows::conversation::TABLE_TURN).collect();
        list.sort_by_key(|(seq, _)| *seq);
        for entry in self.store.feed_since(through) {
            if !entry.deleted && entry.key.table == core_rows::conversation::TABLE_TURN {
                list.push((entry.seq, entry.key));
            }
        }
        self.came_in = list.into();
        self.came_in_from = from;
        self.cut_came_in();
        true
    }

    /// Keeps the Store's feed after `commit` for `peer` (the commit it applied last), from the tick's next prune on,
    /// while this word is newer than the feed's retention; `None` lets it go.
    pub fn hold_feed_for(&mut self, peer: MachineId, commit: Option<u64>, now: core_rows::scope::Moment) {
        match commit {
            Some(commit) => self.feed_held.insert(peer, (commit, now)),
            None => self.feed_held.remove(&peer),
        };
    }

    /// This machine says what it follows (`replica.say_follows`, Replica's row `replica.follows`):
    /// the verb's own body, run here for this machine as its actor, committed through the door
    /// with a receipt of the verb. Every sender reads the row inside the machine's Grant and its
    /// level (RP-6).
    // TRIAL[gate-j7b-1]: through `call` a machine's own write is held for an ask: Check-in's role table names people's roles only (no cell for a machine), so a machine's call is never "never ask"; the Gate runs the verb's body for the machine itself, as `open` and `tick` write the machine's own upkeep.
    pub fn say_follows(&mut self, args: crate::core_body::part_b::replica::SayFollowsArgs, times: Times) -> Result<Receipt, Refusal> {
        // VA-4: a vault that is deleted, gone or erased writes nothing.
        self.serves()?;
        let view = self.store.snapshot();
        let this = MachineId(self.machine);
        let carries = core_replica::Carriage::of_at(&self.folded.grant, this, times.authority);
        let follows = core_replica::Follows {
            machine: this,
            worlds: args.worlds,
            places: args.places,
            since: args.since,
            opened: args.opened,
            at: times.recording,
        };
        let batch = core_replica::say_follows(&view, this, &carries, &follows)?;
        let call = CallId(Id::of(PURPOSE_RECEIVE, &[b"say_follows", &self.machine.to_stored(), &self.seq().to_le_bytes()]));
        let verb = crate::core_body::part_b::replica::SAY_FOLLOWS;
        let plan = crate::open::plan_of(call, verb, Holder::machine(self.machine), Origin::Host, ReceiptEnd::Applied, batch);
        Ok(crate::commit::commit_at(self, plan, times)?.receipt)
    }

    /// Adds `opened` to this machine's `replica.follows` row (`core_replica::say_opened`) so that
    /// future sync automatically delivers updates for every opened item/room. No-op (zero commit)
    /// when every key in `opened` is already recorded.
    pub fn record_opened(&mut self, opened: &[core_rows::store::RowKey], times: Times) -> Result<bool, Refusal> {
        self.serves()?;
        let view = self.store.snapshot();
        let this = MachineId(self.machine);
        let existing = core_replica::follows_of(&view, this);
        let new_keys: Vec<core_rows::store::RowKey> = opened
            .iter()
            .filter(|k| existing.as_ref().is_none_or(|f| !f.opened.contains(*k)))
            .cloned()
            .collect();
        if new_keys.is_empty() {
            return Ok(false);
        }
        let carries = core_replica::Carriage::of_at(&self.folded.grant, this, times.authority);
        let batch = core_replica::say_opened(&view, this, &carries, &new_keys, times.recording)?;
        let call = CallId(Id::of(
            PURPOSE_RECEIVE,
            &[b"say_opened", &self.machine.to_stored(), &self.seq().to_le_bytes()],
        ));
        let verb = crate::core_body::part_b::replica::SAY_FOLLOWS;
        let plan = crate::open::plan_of(
            call,
            verb,
            Holder::machine(self.machine),
            Origin::Host,
            ReceiptEnd::Applied,
            batch,
        );
        let _ = crate::commit::commit_at(self, plan, times)?;
        Ok(true)
    }

    /// True when this copy has joined, is NOT the vault's home machine, and its residence level
    /// in force is below `Level::FullCopy` (e.g. default `Level::Shallow`).
    pub fn is_shallow_copy(&self, times: Times) -> bool {
        if !self.copy.joined || !self.folded.rooted {
            return false;
        }
        let this = MachineId(self.machine);
        if self.folded.machine.effective_home() == Some(this) {
            return false;
        }
        let snapshot = self.store.snapshot();
        self.is_shallow_copy_on(&snapshot, times)
    }

    pub(crate) fn is_shallow_copy_on(&self, snapshot: &core_store::Snapshot, times: Times) -> bool {
        Self::shallow_at(self.copy, &self.folded, self.machine, &self.tables, snapshot, times)
    }

    pub(crate) fn shallow_at(
        copy: core_rows::replica::CopyState,
        folded: &crate::folded::Folded,
        machine: core_base::Id,
        tables: &core_pack::Tables,
        snapshot: &core_store::Snapshot,
        times: Times,
    ) -> bool {
        if !copy.joined || !folded.rooted {
            return false;
        }
        let this = MachineId(machine);
        if folded.machine.effective_home() == Some(this) {
            return false;
        }
        let level = handed::level_in_force(
            snapshot,
            tables,
            &folded.grant,
            this,
            times.authority,
        );
        level != core_replica::Level::FullCopy
    }

    /// The preferred peer machine to fetch content or forward searches to (the home machine when
    /// standing and distinct from this machine; otherwise another standing machine in the vault).
    pub fn fetch_peer(&self) -> Option<MachineId> {
        let this = MachineId(self.machine);
        if let Some(home) = self.folded.machine.effective_home()
            && home != this
            && self.folded.machine.is_in(&home)
        {
            return Some(home);
        }
        self.folded
            .machine
            .everyone_in()
            .into_iter()
            .find(|m| *m != this)
    }
}

// ---------------------------------------------------------------------------------------------
// One receive
// ---------------------------------------------------------------------------------------------

/// What every commit of one `receive` shares.
pub(crate) struct Receiving {
    pub(crate) from: MachineId,
    pub(crate) call: CallId,
    pub(crate) times: Times,
}

/// The call a receive is: the sending machine and the moment handed in. No commit number is in it (card T21): a
/// receipt's id is made from its call, and a row's stamp carries that id. Two receives from one machine at one
/// moment are one call, and their receipts are told apart as a call's second receipt is (`commit/receipt.rs`).
fn receive_call(from: MachineId, times: Times) -> CallId {
    CallId(Id::of(PURPOSE_RECEIVE, &[&from.0.to_stored(), &times.recording.0.to_le_bytes()]))
}

/// A signed act sent as a plain row of the log takes the path of a signed act (Replica does the
/// same inside its `receive`, but the fold step must carry it, not a row commit).
fn as_act(unit: Unit) -> Unit {
    match unit {
        Unit::Row(c) if c.key.table == TABLE_ACT => match log::read_act(&c.row) {
            Some(act) => Unit::Act(act),
            None => Unit::Row(c),
        },
        other => other,
    }
}

fn header(cx: &Receiving) -> ActHeader {
    let sender = Holder::machine(cx.from.0);
    ActHeader {
        call: cx.call,
        verb: VERB_RECEIVE,
        actor: sender,
        for_whom: sender,
        // TRIAL[gate-g7r-1]: an arrival has no place of its own and Scope has no place for the whole vault; the receipt sits at the log's place (vault-7).
        place: log::log_place(),
        under: Vec::new(),
        // TRIAL[gate-g7r-2]: the fixed `Origin` has no variant for an arrival from a peer; `Host` stands in (it only decides `Receipt::outer`).
        origin: Origin::Host,
        proved: None,
    }
}

fn plan(header: ActHeader, end: ReceiptEnd, batch: Batch, arrived: Vec<Op>, clear: Vec<Marker>) -> CommitPlan {
    CommitPlan { header, end, word: None, batch, arrived, acts: Vec::new(), clear, keep_answer: None }
}

// ---------------------------------------------------------------------------------------------
// Signed acts: the fold step, in one commit per run
// ---------------------------------------------------------------------------------------------

/// Folds `acts` in the order given (each on the state the ones before it leave) with `batch`
/// after their rows, applies the whole as ONE commit with `header` and `end` through the commit
/// door, clears `clear`, and gives back every act's outcome. The door moves the live folded state.
/// An act made here that does not count refuses the whole commit; one that arrived (`end` is
/// `Received`) lands with its verdict.
pub(crate) fn fold_and_commit(
    gate: &mut Gate,
    header: ActHeader,
    end: ReceiptEnd,
    acts: &[SignedAct],
    batch: Batch,
    clear: Vec<Marker>,
    times: Times,
) -> Result<(CommitDone, Vec<FoldOutcome>), Refusal> {
    let mut p = plan(header, end, batch, Vec::new(), clear);
    p.acts = acts.to_vec();
    crate::commit::commit_acts_at(gate, p, times)
}

/// What a copy that joins checks of the log that arrives, against the challenge-bound pin it
/// answered (`open::LocalRow::pairing`; Machine's notes, "For the lead"): the first act against the
/// pin's vault, roots and quorum (Vault's `check_first_act`), and the act that pairs THIS machine
/// against its own answer (Machine's `check_own_pairing`). Nothing to check on any other copy.
struct JoiningChecks {
    offer: Option<core_machine::pairing::ChallengeBoundPin>,
    key: Option<core_secret::PublicKey>,
}

impl JoiningChecks {
    fn of(gate: &Gate, view: &dyn View) -> JoiningChecks {
        let offer = crate::open::read_local(view).and_then(|l| l.pairing);
        let key = gate.signing_key.and_then(|k| gate.keystore.public(&k));
        JoiningChecks { offer, key }
    }

    fn check(&self, act: &SignedAct) -> Result<(), Refusal> {
        let Some(offer) = &self.offer else { return Ok(()) };
        if act.body.kind == core_vault::part::KIND_FIRST_ACT {
            return core_vault::checkpoint::check_first_act(act, &offer.pin);
        }
        if act.body.kind == core_machine::acts::KIND_PAIRED
            && let (Some(key), Some(paired)) = (&self.key, core_machine::acts::Paired::from_bytes(&act.body.payload))
            && paired.key == *key
        {
            return core_machine::pairing::check_own_pairing(offer, key, act);
        }
        Ok(())
    }
}

/// A run of signed acts. Replica's `receive` is their first check (VA-12 and the frame, on the
/// store as it is; an act whose parent is in the same run is only "waiting" there); the fold step
/// then carries each act, its append included, so Replica's own append batch is not joined (it is
/// the fold step's step a, and joining both would write it twice).
fn take_acts(gate: &mut Gate, cx: &Receiving, acts: &[SignedAct], report: &mut ReceiveReport) {
    let snapshot = gate.store.snapshot();
    let values = HandedValues::of(gate, &snapshot, cx.from, cx.times);
    let joining = JoiningChecks::of(gate, &snapshot);
    let mut to_fold: Vec<SignedAct> = Vec::new();
    let mut seen: BTreeSet<core_vault::ActId> = BTreeSet::new();
    for act in acts {
        if !seen.insert(act.id()) {
            report.known += 1;
            continue;
        }
        if let Err(refusal) = joining.check(act) {
            report.refused.push(refusal);
            continue;
        }
        match core_replica::receive(&snapshot, &Unit::Act(act.clone()), &values.handed(false)) {
            Err(refusal) => report.refused.push(refusal),
            Ok(t) if t.outcome == Outcome::Unchanged => report.known += 1,
            // Still waiting for what it waited for: nothing new to write (C.4 step 9).
            Ok(t) if t.outcome == Outcome::Waiting && log::held(&snapshot, &act.id()).is_some() => report.known += 1,
            Ok(_) => to_fold.push(act.clone()),
        }
    }
    if !to_fold.is_empty() {
        match fold_and_commit(gate, header(cx), ReceiptEnd::Received, &to_fold, Batch::new(), Vec::new(), cx.times) {
            Ok((done, outcomes)) => {
                report.receipts.push(done.receipt);
                for o in outcomes {
                    if o == FoldOutcome::Known {
                        report.known += 1;
                    } else {
                        report.taken += 1;
                    }
                }
            }
            // One act's frame refuses the whole run: each is folded alone, so the others land.
            Err(_) => {
                for act in &to_fold {
                    match fold_and_commit(gate, header(cx), ReceiptEnd::Received, std::slice::from_ref(act), Batch::new(), Vec::new(), cx.times) {
                        Ok((done, outcomes)) => {
                            report.receipts.push(done.receipt);
                            if outcomes.contains(&FoldOutcome::Known) {
                                report.known += 1;
                            } else {
                                report.taken += 1;
                            }
                        }
                        Err(refusal) => report.refused.push(refusal),
                    }
                }
            }
        }
    }
    retry_held_now(gate, cx, report);
}

/// The acts held aside whose wait has landed (Vault's marker `vault.retry_held`), folded in
/// waves, one commit each, the markers cleared in it, until no marker is left (the second design,
/// C.4 step 11). An act that counts here was already counted as taken when it was held.
// CHOICE[C57]: waiting rows are checked again when what they need arrives: in the same receive, not only at `tick`.
pub(crate) fn retry_held_now(gate: &mut Gate, cx: &Receiving, report: &mut ReceiveReport) {
    for _ in 0..HELD_WAVES {
        let markers = gate.store.snapshot().markers(&log::WORK_RETRY_HELD);
        if markers.is_empty() {
            return;
        }
        let read = gate.read_state(cx.times);
        let steps = match gate.with_mldsa87(|| fold::retry_held(&read)) {
            Ok(steps) => steps,
            Err(refusal) => {
                report.refused.push(refusal);
                return;
            }
        };
        let next = steps.last().map(|s| s.next.clone());
        let batch = steps.into_iter().fold(Batch::new(), |b, s| b.and(s.batch));
        match crate::commit::commit_at(gate, plan(header(cx), ReceiptEnd::Received, batch, Vec::new(), markers), cx.times) {
            Ok(done) => {
                if let Some(mut next) = next {
                    next.store_seq = done.committed.seq;
                    let before = std::mem::replace(&mut gate.folded, std::sync::Arc::new(next));
                    gate.end_organs_of_ended_grants(&before);
                    gate.refresh_read_handle();
                }
                report.receipts.push(done.receipt);
            }
            Err(refusal) => {
                report.refused.push(refusal);
                return;
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Every other unit: Replica's answer, laid over the run, one commit per run
// ---------------------------------------------------------------------------------------------

fn take_unit(gate: &mut Gate, cx: &Receiving, run: &mut Option<RowRun>, unit: &Unit, report: &mut ReceiveReport, ask: &mut Option<AskSender<'_>>) {
    // A view of the fold in a rooted vault: this machine's own fold writes it (TRIAL[gate-j3-6]).
    if gate.folded.rooted && send::is_view_of_the_fold(unit) {
        report.known += 1;
        return;
    }
    // A roster is made here from counted acts: no row of one is taken, whatever unit carries it.
    if send::carries_a_roster_row(unit) {
        report.refused.push(Refusal::new(core_replica::words::LOCAL_AUTHORITY, "a roster is made here from counted acts, never taken from a row that arrives"));
        return;
    }
    // At most twice: a unit that would carry a row onto a key an earlier unit's batch writes
    // commits the run first and is judged again on the store as it then is.
    for _ in 0..2 {
        let r = run.get_or_insert_with(|| RowRun::start(gate, cx));
        // A short number that is not of the one machine that gives them, or that stands here already.
        if !model_ids::counts(gate, r, &r.judged, unit, cx.from) {
            report.known += 1;
            return;
        }
        let (taken, staged) = match judge(gate, r, unit, cx, ask) {
            Ok(Some(judged)) => judged,
            // The row waits for its bytes: nothing of it is written, and it is never counted as known.
            Ok(None) => {
                report.waiting += 1;
                return;
            }
            Err(refusal) => {
                report.refused.push(refusal);
                return;
            }
        };
        if changes_nothing(r, &taken) {
            unstage_each(gate, &staged);
            report.known += 1;
            return;
        }
        if r.conflicts(&taken) {
            unstage_each(gate, &staged);
            flush(gate, run, cx, report, ask);
            continue;
        }
        // The parts were staged as each was whole (`judge`); the run holds those a step binds and gives them back
        // after its commit (`flush`), landed or not. A part no step binds is given back now.
        let (bound, unbound): (Vec<BlobHash>, Vec<BlobHash>) =
            staged.into_iter().partition(|g| taken.carried.iter().any(|op| matches!(op, Op::UseBlobFor { hash, .. } if hash == g)));
        unstage_each(gate, &unbound);
        r.staged.extend(bound);
        let rebuild = taken.then.contains(&Then::RebuildTables);
        lay_with_index(r, unit, taken);
        // CK23 where the erase of a person ARRIVES: Check-in's rows of that person here (asks, mode rows, the sudo
        // row that stays on this machine, erase entries) go in the same commit, as on the machine that ran the body.
        if let Some(person) = erased_person(gate, unit) {
            let gone = core_checkin::erase_person(&*r, person);
            r.lay(Vec::new(), gone);
        }
        // And the erased person leaves every holders list held here in that commit (the row only named holders read),
        // also where People's fold here does not know them yet: a list names a person by id, and an entity's erase
        // whose id no list names costs one scan of the lists.
        if let Some(id) = erased_entity(unit) {
            let gone = core_memory::holders_without(&*r, id);
            r.lay(Vec::new(), gone);
            if let Ok(scrub) = crate::kinds::opening::erase(&*r, core_people::PersonId(id)) {
                r.lay(Vec::new(), scrub);
            }
        }
        report.taken += 1;
        if rebuild {
            // The tables are built again before the next unit is judged (step 2, 4.5 step 5).
            flush(gate, run, cx, report, ask);
        }
        return;
    }
}

/// The person whose row an arriving erase mark erases (a mark unit, or Memory's mark row carried as a row): a row of
/// Memory's entities keyed by an id People's fold knows as a person. Check-in's erase of a person is idempotent, so
/// the machine that ran the body loses nothing.
fn erased_person(gate: &Gate, unit: &Unit) -> Option<core_people::PersonId> {
    let person = core_people::PersonId(erased_entity(unit)?);
    gate.folded.people.kind(&person).is_some().then_some(person)
}

/// The id of the row of Memory's entities an arriving erase mark erases (a mark unit, or Memory's mark row carried as
/// a row), whatever People's fold here knows of it.
fn erased_entity(unit: &Unit) -> Option<Id> {
    let mark = match unit {
        Unit::EraseMark(mark) => mark.clone(),
        Unit::Row(c) if c.key.table == core_memory::shapes::TABLE_MARK && matches!(c.row.read::<core_memory::Mark>(), Some(core_memory::Mark::Erased { .. })) => {
            core_replica::MarkUnit::new(c.key.clone(), c.row.clone())
        }
        _ => return None,
    };
    let key = mark.marked().filter(|key| key.table == core_rows::memory::TABLE_ENTITY)?;
    Id::from_stored(&key.key)
}

/// Replica's answer for one unit on the run's view, with the two things the Gate adds: a
/// `run.work` row is settled by Run's rule, not merged by Replica's (run-9); and a row that names
/// large bytes this machine lacks takes them from the sending machine first (`core_replica::bytes`,
/// the exchange in order), so that it lands with them or not at all. Gives the answer and the hashes
/// of the parts staged for it; none when the row waits for its bytes (this receive has no way to ask).
/// Each part is staged in the Store (sealed on the disk) the moment it is whole and dropped from working memory,
/// so a row holds at most one part in memory, never all; when there is no answer the parts are taken back here.
fn judge(gate: &mut Gate, r: &RowRun, unit: &Unit, cx: &Receiving, ask: &mut Option<AskSender<'_>>) -> Result<Option<(Taken, Vec<BlobHash>)>, Refusal> {
    let mut staged = Vec::new();
    let judged = judge_staging(gate, r, unit, cx, ask, &mut staged);
    match judged {
        Ok(Some(taken)) => Ok(Some((taken, staged))),
        other => {
            unstage_each(gate, &staged);
            other.map(|_| None)
        }
    }
}

/// Gives back one hold for each staging in `staged`: a part the run still holds for a row it lays keeps its own hold.
fn unstage_each(gate: &mut Gate, staged: &[BlobHash]) {
    staged.iter().for_each(|hash| crate::commit::unstage_blob(gate, hash));
}

fn judge_staging(gate: &mut Gate, r: &RowRun, unit: &Unit, cx: &Receiving, ask: &mut Option<AskSender<'_>>, staged: &mut Vec<BlobHash>) -> Result<Option<Taken>, Refusal> {
    let sweep_owed = core_replica::receive::sweep_owed_for(unit, |w, k| r.owes(w, k));
    let h = r.handed.handed(sweep_owed);
    let (key, used, names, used_beside) = match unit {
        Unit::Row(c) => {
            let mut used_beside = std::collections::BTreeMap::new();
            let may_have_beside = c.merge == core_replica::MergeRule::BothStand
                || !c.beside_uses.is_empty()
                || c.with
                    .iter()
                    .any(|(k, _)| core_replica::versions_beside::is_versions_beside_table(&k.table))
                || r.get(&core_replica::versions_beside::seen_key(&c.key)).is_some();
            if may_have_beside {
                for (k, _) in &c.with {
                    if k.table == core_replica::TABLE_VERSION_BESIDE {
                        used_beside.entry(k.clone()).or_insert_with(|| r.used_here(k));
                    }
                }
                for (vb_key, _, _) in core_replica::versions_beside::read_beside(r, &c.key) {
                    used_beside.entry(vb_key.clone()).or_insert_with(|| r.used_here(&vb_key));
                }
            }
            (
                Some(&c.key),
                r.used_here(&c.key),
                !c.uses.is_empty() || !c.beside_uses.is_empty(),
                used_beside,
            )
        }
        Unit::DeleteMark(m) if !m.with.is_empty() || !m.beside_uses.is_empty() => {
            let marked = m.marked();
            let used = marked.as_ref().map(|k| r.used_here(k)).unwrap_or_default();
            let mut used_beside = std::collections::BTreeMap::new();
            for (k, _) in &m.with {
                if k.table == core_replica::TABLE_VERSION_BESIDE {
                    used_beside.entry(k.clone()).or_insert_with(|| r.used_here(k));
                }
            }
            if let Some(target) = &marked {
                for (vb_key, _, _) in core_replica::versions_beside::read_beside(r, target) {
                    used_beside.entry(vb_key.clone()).or_insert_with(|| r.used_here(&vb_key));
                }
            }
            (Some(&m.key), used, !m.beside_uses.is_empty(), used_beside)
        }
        _ => (None, Vec::new(), false, std::collections::BTreeMap::new()),
    };
    // The two bounds are read only for a unit that names bytes: no other unit gathers any. A row's sum is bounded
    // only when a Setting bounds an act's sum, so a row an act bound here lands on every machine of the vault.
    let (one_key, act_key) = (keys::LARGE_BYTES_ONE_MAX, keys::LARGE_BYTES_ACT_MAX);
    let (one_max, act_max) = match names {
        true => (
            crate::tick::bound_in_force(gate, &one_key)?.unwrap_or(u64::MAX),
            crate::tick::bound_in_force(gate, &act_key)?.unwrap_or(u64::MAX),
        ),
        false => (0, 0),
    };
    let (one, act) = (BytesBound { max_bytes: one_max, setting: &one_key }, BytesBound { max_bytes: act_max, setting: &act_key });
    let here = |gathered: &[Gathered]| {
        core_replica::receive_with_all_bytes(
            r,
            unit,
            &h,
            &BytesHere { used: &used, gathered },
            &used_beside,
            act,
        )
    };
    let mut gathered = Vec::new();
    let mut received = here(&gathered)?;
    if !received.lacking.is_empty() {
        let (Some(ask), Some(key)) = (ask.as_mut(), key) else { return Ok(None) };
        for lacks in std::mem::take(&mut received.lacking) {
            let mut step = Gathering::begin(key, lacks, one)?;
            let (whole, bytes) = loop {
                match step {
                    Step::Whole(whole, bytes) => break (whole, bytes),
                    Step::More(more) => {
                        let piece = ask(&core_replica::encode_ask(&more.next_ask(one)))?;
                        step = more.take(core_replica::decode_piece(&piece)?, one)?;
                    }
                }
            };
            staged.push(crate::commit::stage_blob(gate, &bytes)?);
            gathered.push(whole);
        }
        received = here(&gathered)?;
        if !received.lacking.is_empty() {
            return Ok(None);
        }
    }
    let taken = settle_work(r, unit, received.taken, cx)?;
    let taken = settle_catalogue(gate, r, unit, taken)?;
    Ok(Some(model_ids::landing(r, unit, taken)))
}

/// RN-12: "the higher fence number, then the row's own merge". Run's `settle` gives the row both
/// machines end with; the Gate writes it in the place of Replica's merge.
// CHOICE[C50]: on sync the higher take-over number wins and ties merge normally (Run's `settle`).
fn settle_work(view: &dyn View, unit: &Unit, mut taken: Taken, cx: &Receiving) -> Result<Taken, Refusal> {
    let Unit::Row(c) = unit else { return Ok(taken) };
    if c.key.table != core_run::TABLE_WORK || !matches!(taken.outcome, Outcome::Applied | Outcome::Unchanged) {
        return Ok(taken);
    }
    let Some(local) = view.get(&c.key) else { return Ok(taken) };
    let settled = core_run::settle(&local, &c.row, cx.times.authority)?;
    let body = core_run::work_body(&settled);
    if body == local.body && body == c.row.body {
        // The same work on both machines: Replica's merge (the later stamp) picks one stamp.
        return Ok(taken);
    }
    taken.carried.retain(|op| !matches!(op, Op::Put { key, .. } | Op::UseBlobFor { key, .. } | Op::DropBlobFor { key, .. } if *key == c.key));
    taken.batch.expects.retain(|e| e.key != c.key);
    let expect = Expected::Version(local.version());
    if body == local.body {
        // What is here already stands.
    } else if body == c.row.body {
        taken.carried.push(Op::Put { key: c.key.clone(), row: c.row.clone() });
        taken.batch = std::mem::take(&mut taken.batch).expect(c.key.clone(), expect);
    } else {
        // Neither row is the settled one (a count of tries or an outcome taken from both): this
        // machine writes it; the other machine writes the same body, and the later stamp then
        // decides between the two equal bodies.
        let readers = core_rows::readers::Readers::meet_fields(local.readers.as_ref(), c.row.readers.as_ref());
        let draft = Draft::new(c.key.clone(), local.kind.clone(), c.row.place, body).with_readers(readers);
        taken.batch = std::mem::take(&mut taken.batch).expect(c.key.clone(), expect).put(draft);
    }
    taken.outcome = if taken.is_empty() { Outcome::Unchanged } else { Outcome::Applied };
    Ok(taken)
}

/// Settles an arriving PK-7-proved `Unit::Catalogue` against this machine's local catalogue row in
/// a rooted vault: when the local row holds a non-widening auto-land over a saved Owner-proved base
/// row, compares the arriving row against that base so newer Owner-accepted pins converge without
/// split-pin and peer state/upgrade mutations apply onto the local auto-landed pin without
/// regressing it.
fn settle_catalogue(
    gate: &Gate,
    view: &dyn View,
    unit: &Unit,
    mut taken: Taken,
) -> Result<Taken, Refusal> {
    if !gate.folded.rooted || !matches!(taken.outcome, Outcome::Applied | Outcome::Unchanged) {
        return Ok(taken);
    }

    // Whenever an arriving delete removes `pack.catalogue/<pack>`, delete any local
    // `proved_catalogue/<pack>` in the same commit so a later re-install never meets a stale base.
    let deleted_packs: Vec<Name> = taken
        .carried
        .iter()
        .filter_map(|op| match op {
            Op::Delete { key } if key.table == core_pack::TABLE_CATALOGUE => Some(key),
            _ => None,
        })
        .chain(taken.batch.wants.iter().filter_map(|w| match w {
            Want::Delete(key) if key.table == core_pack::TABLE_CATALOGUE => Some(key),
            _ => None,
        }))
        .filter_map(|key| {
            std::str::from_utf8(&key.key)
                .ok()
                .and_then(|s| Name::parse(s).ok())
        })
        .collect();
    for pack in deleted_packs {
        let proved_key = crate::open::proved_catalogue_key(&pack);
        let already = taken.batch.wants.iter().any(|w| match w {
            Want::Put(d) => d.key == proved_key,
            Want::Delete(k) => *k == proved_key,
            Want::Owe { .. } => false,
        });
        if !already && let Some(saved_entry) = view.get(&proved_key) {
            taken.batch = std::mem::take(&mut taken.batch)
                .expect(proved_key.clone(), Expected::Version(saved_entry.version()))
                .delete(proved_key);
            taken.outcome = Outcome::Applied;
        }
    }

    let Unit::Catalogue(c) = unit else {
        return Ok(taken);
    };
    let Some(local_row) = view.get(&c.key) else {
        // Freshly installed / re-installed pack: clear any stale `proved_catalogue/<pack>` left
        // behind from an earlier forgotten install.
        if taken.outcome == Outcome::Applied
            && let Some(arriving) = core_pack::read_body(&c.row.body)
        {
            let proved_key = crate::open::proved_catalogue_key(arriving.name());
            if let Some(saved_entry) = view.get(&proved_key) {
                taken.batch = std::mem::take(&mut taken.batch)
                    .expect(proved_key.clone(), Expected::Version(saved_entry.version()))
                    .delete(proved_key);
            }
        }
        return Ok(taken);
    };
    let Some(local) = core_pack::read_body(&local_row.body) else {
        return Ok(taken);
    };
    let Some(arriving) = core_pack::read_body(&c.row.body) else {
        return Ok(taken);
    };
    let pack = local.name().clone();
    if arriving.name() != &pack {
        return Ok(taken);
    }
    let pins = gate.folded.pins.get(&pack);
    let proved_key = crate::open::proved_catalogue_key(&pack);
    let clear_key = |taken: &mut Taken| {
        taken.carried.retain(|op| {
            !matches!(
                op,
                Op::Put { key, .. }
                    | Op::Delete { key }
                    | Op::UseBlobFor { key, .. }
                    | Op::DropBlobFor { key, .. }
                    if *key == c.key
            )
        });
        taken
            .batch
            .expects
            .retain(|e| e.key != c.key && e.key != proved_key);
        taken.batch.wants.retain(|w| match w {
            Want::Put(d) => d.key != c.key && d.key != proved_key,
            Want::Delete(k) => *k != c.key && *k != proved_key,
            Want::Owe { .. } => true,
        });
        taken.then.retain(|t| *t != Then::RebuildTables);
    };
    let delete_proved = |taken: &mut Taken| {
        if let Some(saved_entry) = view.get(&proved_key) {
            taken.batch = std::mem::take(&mut taken.batch)
                .expect(proved_key.clone(), Expected::Version(saved_entry.version()))
                .delete(proved_key.clone());
        }
    };
    let keep_local = |taken: &mut Taken| {
        clear_key(taken);
        taken.outcome = Outcome::Unchanged;
    };
    let take_merged = |taken: &mut Taken, row: core_rows::store::Row| {
        clear_key(taken);
        taken.carried.push(Op::Put {
            key: c.key.clone(),
            row,
        });
        taken.batch = std::mem::take(&mut taken.batch)
            .expect(c.key.clone(), Expected::Version(local_row.version()));
        delete_proved(taken);
        taken.outcome = Outcome::Applied;
        taken.then.push(Then::RebuildTables);
    };
    let take_arriving = |taken: &mut Taken| {
        take_merged(taken, c.row.clone());
    };

    if pins.is_none_or(|pins| core_pack::proved_by_installs(&c.key, &local_row, pins)) {
        if local.apart.is_none()
            && arriving.apart.is_none()
            && local.choice.pin == arriving.choice.pin
            && local.choice.saw == arriving.choice.saw
        {
            if taken.outcome == Outcome::Applied {
                delete_proved(&mut taken);
            }
            return Ok(taken);
        }
        match core_pack::merge_catalogue_rows(&local_row, &c.row) {
            Some(core_pack::CatalogueMerge::KeepLocal) => keep_local(&mut taken),
            Some(core_pack::CatalogueMerge::TakeArriving) => take_arriving(&mut taken),
            Some(core_pack::CatalogueMerge::Merged(merged)) => take_merged(&mut taken, merged),
            None => {
                if taken.outcome == Outcome::Applied {
                    delete_proved(&mut taken);
                }
            }
        }
        return Ok(taken);
    }
    let pins = pins.expect("handled above");

    let Some(saved_entry) = view.get(&proved_key) else {
        take_arriving(&mut taken);
        return Ok(taken);
    };
    let Some(saved_row) = crate::open::decode_proved_catalogue(&saved_entry) else {
        take_arriving(&mut taken);
        return Ok(taken);
    };
    if !core_pack::is_non_widening_over_proved(&c.key, &local_row, &saved_row, pins) {
        take_arriving(&mut taken);
        return Ok(taken);
    }
    let Some(saved_body) = core_pack::read_body(&saved_row.body) else {
        take_arriving(&mut taken);
        return Ok(taken);
    };

    let apply_same_pin_winner = |taken: &mut Taken, winner: core_rows::store::Row| {
        let Some(winner_body) = core_pack::read_body(&winner.body) else {
            take_arriving(taken);
            return;
        };
        let Some(merged_local) = core_pack::apply_proved_to_auto_landed(
            &local,
            local_row.stamp,
            &winner_body,
            &saved_body,
        ) else {
            take_arriving(taken);
            return;
        };
        clear_key(taken);
        let mut batch = std::mem::take(&mut taken.batch)
            .expect(c.key.clone(), Expected::Version(local_row.version()))
            .put(Draft::of(
                c.key.clone(),
                core_pack::KIND_CATALOGUE,
                winner.place,
                &merged_local,
            ))
            .expect(proved_key.clone(), Expected::Version(saved_entry.version()))
            .put(crate::open::proved_catalogue_draft(&pack, &winner));
        if merged_local.state == core_pack::PackState::Active
            && local.state != core_pack::PackState::Active
            && !core_pack::pins_owed_a_test_run(&merged_local).is_empty()
        {
            batch = batch.owe(core_pack::WORK_TEST_RUN, pack.as_str().as_bytes());
        }
        taken.batch = batch;
        taken.outcome = Outcome::Applied;
        taken.then.push(Then::RebuildTables);
    };

    if saved_body.apart.is_some()
        || arriving.apart.is_some()
        || saved_body.choice.pin != arriving.choice.pin
        || saved_body.choice.saw != arriving.choice.saw
    {
        match core_pack::merge_catalogue_rows(&saved_row, &c.row) {
            Some(core_pack::CatalogueMerge::KeepLocal) => keep_local(&mut taken),
            Some(core_pack::CatalogueMerge::TakeArriving) => {
                if arriving.apart.is_none() && arriving.choice.pin == saved_body.choice.pin {
                    apply_same_pin_winner(&mut taken, c.row.clone());
                } else {
                    take_arriving(&mut taken);
                }
            }
            Some(core_pack::CatalogueMerge::Merged(merged)) => {
                if core_pack::read_body(&merged.body)
                    .is_some_and(|b| b.apart.is_none() && b.choice.pin == saved_body.choice.pin)
                {
                    apply_same_pin_winner(&mut taken, merged);
                } else {
                    take_merged(&mut taken, merged);
                }
            }
            None => take_arriving(&mut taken),
        }
        return Ok(taken);
    }

    match core_replica::merge_rows(
        core_replica::MergeRule::LaterStamp,
        &c.key,
        &saved_row,
        &c.row,
    )? {
        core_replica::Merged::Keep | core_replica::Merged::SetAside { .. } => {
            keep_local(&mut taken);
        }
        core_replica::Merged::Take(winner) => apply_same_pin_winner(&mut taken, winner),
    }
    Ok(taken)
}

/// True when the unit's answer changes nothing this machine holds: every row it puts is there
/// already with the same content, every row it deletes is gone, it owes no work. Such a unit is
/// "known" and needs no commit (a unit set aside again, a mark merged into an equal mark).
fn changes_nothing(view: &dyn View, taken: &Taken) -> bool {
    let carried_same = taken.carried.iter().all(|op| match op {
        Op::Put { key, row } => view.get(key).as_ref() == Some(row),
        Op::Delete { key } => view.get(key).is_none(),
        _ => false,
    });
    let batch_same = taken.batch.wants.iter().all(|w| match w {
        Want::Put(d) => view.get(&d.key).is_some_and(|r| r.kind == d.kind && r.place == d.place && r.body == d.body && r.readers == d.readers),
        Want::Delete(key) => view.get(key).is_none(),
        Want::Owe { .. } => false,
    });
    carried_same && batch_same
}

/// Use the directory held before the unit lands. A primary that lands
/// unchanged owes no work; a partition never owes a marker of its own.
fn vector_upkeep(view: &dyn View, carried: &[Op], batch: &Batch) -> Batch {
    let landed = carried.iter().filter_map(|op| match op {
        Op::Put { key, row } => Some((key, &row.body)),
        _ => None,
    });
    let put = batch.wants.iter().filter_map(|want| match want {
        Want::Put(draft) => Some((&draft.key, &draft.body)),
        _ => None,
    });
    let mut upkeep = Batch::new();
    let mut migration = Batch::new();
    let mut partitions = BTreeSet::new();
    for (key, body) in landed.chain(put).filter(|(key, _)| key.table == index::TABLE_VECTOR) {
        if key.key.first() == Some(&index::VECTOR_PARTITION_TAG) {
            // Replica may already have copied the other legacy rows into
            // the batch. Migrate at most once, never over a landed copy.
            if partitions.is_empty() {
                migration = index::vector_arrived_body(view, &key.key, Some(body));
            }
            partitions.insert(key);
        } else if view.get(key).is_none_or(|held| held.body != *body) {
            upkeep = upkeep.and(index::vector_arrived_body(view, &key.key, Some(body)));
        }
    }
    migration.wants.retain(|want| {
        !matches!(want, Want::Put(draft) if partitions.contains(&draft.key))
    });
    migration.and(upkeep)
}

/// Lays one unit's answer over the run. Since Replica's second pass an arriving row's index
/// entries are in its own batch, made on the view it was handed: the run's, so the rows of one
/// partition that arrive together chain their shared counts in one commit (ME-8; tested:
/// `two_rows_of_one_partition_that_arrive_in_one_receive_leave_the_writers_shared_counts`). A
/// marker `replica.index_arrival` that a unit still owes is done at once here the same way.
// TRIAL[gate-g7r-3]: Memory's `index_arrived` keeps one Upkeep per row; several arriving rows are chained over the run's view rather than given one Upkeep for the whole batch.
fn lay_with_index(r: &mut RowRun, unit: &Unit, taken: Taken) {
    let Taken { carried, batch, then, .. } = taken;
    // Read on the run's view before the landing: the vector this machine holds is the one that leaves.
    let vectors = vector_upkeep(&*r, &carried, &batch);
    let mut owed = Vec::new();
    let wants = batch
        .wants
        .into_iter()
        .filter(|w| match w {
            Want::Owe { work, key } if *work == core_replica::WORK_INDEX_ARRIVAL => {
                if let Some(k) = index::decode_row_key(key) {
                    owed.push(k);
                }
                false
            }
            _ => true,
        })
        .collect();
    r.lay(carried, Batch { expects: batch.expects, wants, uses: batch.uses });
    r.lay(Vec::new(), vectors);
    let tables = r.handed.tables.clone();
    for key in owed {
        let entries = core_memory::index_arrived(&*r, &key, &tables.kinds);
        r.lay(Vec::new(), entries);
    }
    r.thens.extend(then);
    r.units.push(unit.clone());
}

/// Commits the run, if it holds any unit, and does what its units' answers say comes after.
fn flush(gate: &mut Gate, run: &mut Option<RowRun>, cx: &Receiving, report: &mut ReceiveReport, ask: &mut Option<AskSender<'_>>) {
    let Some(r) = run.take() else { return };
    if r.units.is_empty() {
        return;
    }
    let RowRun { carried, batch, thens, units, staged, .. } = r;
    match crate::commit::commit_at(gate, plan(header(cx), ReceiptEnd::Received, batch, carried, Vec::new()), cx.times) {
        Ok(done) => {
            // The commit bound the run's parts; the run's holds end with it.
            unstage_each(gate, &staged);
            report.receipts.push(done.receipt);
            after_commit(gate, cx, thens, report);
            move_holds_of_arrived_intents(gate, cx, &units, report);
            fold_arrived_projects(gate, cx, &units, report);
        }
        // The run is refused whole (GA-6): each unit is taken again alone, so one that cannot
        // land does not keep the others out.
        Err(refusal) => {
            // The bytes staged for the run are taken back; a unit taken again alone gathers its own again.
            unstage_each(gate, &staged);
            report.taken = report.taken.saturating_sub(units.len());
            if units.len() == 1 {
                report.refused.push(refusal);
                return;
            }
            for unit in &units {
                let mut alone = None;
                take_unit(gate, cx, &mut alone, unit, report, ask);
                flush(gate, &mut alone, cx, report, ask);
            }
        }
    }
}

/// What Replica's answers ask after the commit (`Then`).
fn after_commit(gate: &mut Gate, cx: &Receiving, thens: Vec<Then>, report: &mut ReceiveReport) {
    let mut rebuilt = false;
    let mut confirmed = BTreeSet::new();
    for then in thens {
        match then {
            Then::RebuildTables if !rebuilt => {
                rebuilt = true;
                match crate::open::rebuild_tables(gate, cx.times) {
                    Ok(()) => {}
                    // In this wave `open` is a stub: the row is kept and the tables wait for it.
                    Err(r) if r.word == crate::words::NOT_BUILT => {}
                    Err(r) => report.refused.push(r),
                }
            }
            Then::RebuildTables => {}
            // TRIAL[gate-g7r-4]: no row of Memory's has keys of its own in Secret, and Secret's only retire is private (`Keystore::retire`); "the keys of what was erased retired" has no carrier.
            Then::RetireKeys(_) => {}
            Then::ConfirmErase { asked, .. } => {
                if confirmed.insert(asked.clone()) {
                    fold_confirmations(gate, cx, &asked, report);
                }
            }
            // Acts never reach a row run (`as_act`); a `Fold` here would be an act Replica found
            // inside a row of another table, which the frame has not seen: it waits for its own unit.
            Then::Fold(_) => {}
        }
    }
}

/// An intent with its outcome that reaches the line's issuer (step 3, 1.11: "else when the
/// outcome's row arrives"): once every intent of the act has an outcome, the act's one hold is
/// settled or given back (`effect::hold_move_for_act`), in a commit of its own. A machine that is
/// not the line's issuer moves nothing (Line's `line.not_the_issuer`, not a refusal of the unit).
fn move_holds_of_arrived_intents(gate: &mut Gate, cx: &Receiving, units: &[Unit], report: &mut ReceiveReport) {
    // The last arrival may be the seal or one of its slots, not an outcome.
    let calls: BTreeSet<CallId> = units
        .iter()
        .filter_map(|u| match u {
            Unit::Row(c) if c.key.table == crate::kinds::TABLE_INTENT => {
                crate::effect::rows::IntentKey::from_bytes(&c.key.key).map(|k| k.call)
            }
            Unit::Row(c) if c.key.table == crate::kinds::MANIFEST
                || c.key.table == crate::kinds::OBLIGATION => {
                crate::effect::rows::reservation_call(&gate.store.snapshot().get(&c.key)?)
            }
            _ => None,
        })
        .collect();
    for call in calls {
        let snapshot = gate.store.snapshot();
        match crate::effect::hold_move_for_act(gate, &snapshot, &call) {
            Ok(Some(batch)) if !batch.is_empty() => {
                match crate::commit::commit_at(gate, plan(header(cx), ReceiptEnd::Received, batch, Vec::new(), Vec::new()), cx.times) {
                    Ok(done) => report.receipts.push(done.receipt),
                    Err(refusal) => report.refused.push(refusal),
                }
            }
            Ok(_) => {}
            Err(r) if r.word == core_line::words::NOT_THE_ISSUER => {}
            Err(r) => report.refused.push(r),
        }
    }
}

/// A project's revision or the root's marker arrived: Project's state in force stays on one machine,
/// so this machine folds its own in a commit of its own (need LANE-N4), every project whose row is
/// not what a fold gives now, parents first (`core_project::moves::fold_unfolded`).
fn fold_arrived_projects(gate: &mut Gate, cx: &Receiving, units: &[Unit], report: &mut ReceiveReport) {
    let project_row = |u: &Unit| matches!(u, Unit::Row(c) if c.key.table == core_project::TABLE_REVISION || c.key.table == core_project::TABLE_ROOT);
    if !units.iter().any(project_row) {
        return;
    }
    let batch = core_project::moves::fold_unfolded(&gate.store.snapshot(), &fold::project_handed(&gate.folded));
    if batch.is_empty() {
        return;
    }
    match crate::commit::commit_at(gate, plan(header(cx), ReceiptEnd::Received, batch, Vec::new(), Vec::new()), cx.times) {
        Ok(done) => report.receipts.push(done.receipt),
        Err(refusal) => return report.refused.push(refusal),
    }
    // GRANT-ROW: an act judged before its project stood here (a Grant at a project's place, given before this
    // machine held the place) is judged again on the projects now in force: the log is folded again, its verdicts
    // and the views of the fold (Grant's rows) written in a commit of their own.
    let step = match gate.with_mldsa87(|| fold::refold(&gate.read_state(cx.times), 0)) {
        Ok(step) => step,
        Err(refusal) => return report.refused.push(refusal),
    };
    let mut next = step.next;
    if step.batch.is_empty() {
        next.store_seq = gate.folded.store_seq;
        let before = std::mem::replace(&mut gate.folded, std::sync::Arc::new(next));
        gate.end_organs_of_ended_grants(&before);
        return;
    }
    match crate::commit::commit_at(gate, plan(header(cx), ReceiptEnd::Received, step.batch, Vec::new(), Vec::new()), cx.times) {
        Ok(done) => {
            next.store_seq = done.committed.seq;
            let before = std::mem::replace(&mut gate.folded, std::sync::Arc::new(next));
            gate.end_organs_of_ended_grants(&before);
            report.receipts.push(done.receipt);
        }
        Err(refusal) => report.refused.push(refusal),
    }
}

/// A machine confirmed the erase of the bytes it held: Memory's case takes the confirmations,
/// one machine per commit, until none is left or Memory refuses (before this machine's sweep the
/// confirmation waits in Replica's rows; `tick` folds it after the sweep).
fn fold_confirmations(gate: &mut Gate, cx: &Receiving, asked: &core_rows::store::RowKey, report: &mut ReceiveReport) {
    // TRIAL[gate-g7r-5]: Memory's `WriterClass` has no class for a machine of the vault; the sending machine writes as `Outside`.
    let wcx = WriteContext { writer: Writer { id: cx.from.0, class: WriterClass::Outside }, at: cx.times.recording };
    for _ in 0..CONFIRMATIONS_AT_ONCE {
        let snapshot = gate.store.snapshot();
        let Ok(Some(batch)) = core_replica::next_memory_confirmation(&snapshot, &wcx, asked) else { return };
        match crate::commit::commit_at(gate, plan(header(cx), ReceiptEnd::Received, batch, Vec::new(), Vec::new()), cx.times) {
            Ok(done) => report.receipts.push(done.receipt),
            Err(refusal) => {
                report.refused.push(refusal);
                return;
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// For hosts and tests: one round both ways
// ---------------------------------------------------------------------------------------------

/// One round of exchange between two Gates of one process, both ways, through a `MemoryPort`
/// (the driver in memory of `core_replica::path`): each side's units for the other are taken
/// first, then each side receives. Gives (what `a` received, what `b` received).
// CHOICE[C39]: the port and one working driver are core; the round goes through the driver in memory.
pub fn exchange(a: &mut Gate, b: &mut Gate, times: Times) -> (ReceiveReport, ReceiveReport) {
    let (ma, mb) = (MachineId(a.machine), MachineId(b.machine));
    let mut port = MemoryPort::new();
    let to_b = a.units_for(mb, times);
    let to_a = b.units_for(ma, times);
    // A port made here has no machine cut: a send cannot be refused; if one were, nothing of it arrives.
    let sent_b = port.send(ma, mb, to_b).is_ok();
    let sent_a = port.send(mb, ma, to_a).is_ok();
    let at_b: Vec<Vec<u8>> = if sent_b { port.take(mb).into_iter().map(|(_, u)| u).collect() } else { Vec::new() };
    let at_a: Vec<Vec<u8>> = if sent_a { port.take(ma).into_iter().map(|(_, u)| u).collect() } else { Vec::new() };
    // Each side asks the other for the large bytes its rows name, as a host's exchange carries the ask.
    let rb = b.receive_asking(ma, at_b, times, &mut |ask| a.piece_for(mb, ask, times));
    let ra = a.receive_asking(mb, at_a, times, &mut |ask| b.piece_for(ma, ask, times));
    (ra, rb)
}

/// The answer of [`exchange_until_quiet`].
#[derive(Clone, Debug)]
pub struct Exchanged {
    /// The rounds made.
    pub rounds: usize,
    /// True when the last round took nothing in on either side.
    pub quiet: bool,
    /// What each round received: (at `a`, at `b`).
    pub reports: Vec<(ReceiveReport, ReceiveReport)>,
}

/// Rounds of [`exchange`] until a round takes nothing in on either side, at most `most_rounds`.
/// There is no cursor per peer yet (Replica's "Left to build"), so every round sends the whole
/// state each side may send, and "quiet" is read from what was taken in.
pub fn exchange_until_quiet(a: &mut Gate, b: &mut Gate, times: Times, most_rounds: usize) -> Exchanged {
    let mut reports = Vec::new();
    for round in 1..=most_rounds {
        let (ra, rb) = exchange(a, b, times);
        let quiet = ra.taken == 0 && rb.taken == 0;
        reports.push((ra, rb));
        if quiet {
            return Exchanged { rounds: round, quiet: true, reports };
        }
    }
    Exchanged { rounds: most_rounds, quiet: false, reports }
}
