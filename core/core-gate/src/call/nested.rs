//! What a pack's body may ask of the core while it runs (`core_pack_api::CoreCalls`; DESIGN.md 4.3
//! item 11; step 2, 4.4, the third of the six things below the tables).
//!
//! `call_verb` enters `run` again with `Origin::Nested { outer, chain }`: the inner act is judged
//! under the stricter of every Grant on the way (the first caller, who it is for, and every pack
//! on the way), commits BY ITSELF and leaves its own receipt, which names the outer act.
//!
//! Interior mutability, not a queue: `CoreCalls` takes `&self`, and the body wants the inner act's
//! answer back as bytes while it runs, so the inner act must run then. The Gate is lent to the
//! body's `CoreCalls` as a `RefCell<&mut Gate>` for the length of the body; nothing else holds it
//! (the body's view is a snapshot of its own). A queue could not answer the body.
//!
//! The inner act's id is made from the outer act's id, the digest of the outer act's request (GA-3) and the
//! number of the call inside the body, so when the outer act is called again with the same request (after a
//! stale refusal), each inner call finds its first answer and has no second effect; the same outer id called
//! with another request (a hearing firing whose stretch grew) starts its inner acts anew.
//!
//! `call_port` answers by the reach of the operation called (card T12): an effect outside is not
//! sent, it is collected as an [`OutsideRequest`] which the act's commit journals as its intent
//! (step 2, 4.4 item 2; `effect::journal`); a read outside is sent while the body runs
//! (`effect::read_outside`), after the short commit that records that it leaves.
//!
//! Apart from host-filled operations and the runner, an inside operation is filled by the
//! ONE pack the call names (need G1): the Gate runs
//! that pack's entry for the operation (`VerbDecl::fills`) through the same `run_nested`, so it is judged, held,
//! committed, receipted and found again on a repeat as every inner act is. What differs from `call_verb` is who
//! the act is judged under ([`GateCalls::fill`]) and that only this path reaches the entry (`callers_admit`).

use super::run_nested;
use crate::Gate;
use crate::effect::{Carried, OutsideRequest};
use crate::judge::FirstProof;
use crate::types::{ActHeader, CallAnswer, CallId, CallReq, HeldId, Origin, Times};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_gate_read::carry;
use core_pack_api::{
    ActInput, BoundEnvelope, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall, Reach, RequestKey,
};
use core_rows::scope::Place;
use core_rows::store::{Batch, BlobHash, ByteRange, Expected, RowKey, View};
use core_scope::audience::Shown;
use core_scope::route::Route;
use std::cell::{Cell, RefCell};

mod board_seed;
mod fork_context;
mod home_reads;
mod model_reads;
pub(crate) mod opening;
pub(crate) mod runner;
mod seat;
mod view_read;

#[cfg(feature = "opened_for_its_tests")]
/// The most calls inside calls that run at one moment: a body's call of a verb, or of a port's filler.
// TRIAL[gate-g6-13]: the design sets no bound on calls inside calls; without one, two packs that call each other, or a filler that calls the port it fills, recurse until the stack ends. Built: a bound of eight calls inside calls, counted by the Gate where they start (`run_nested`); the holders on the way do not count them, since a pack that is on the way twice is one holder.
#[doc(hidden)]
pub const MAX_NESTED: u8 = 8;
#[cfg(not(feature = "opened_for_its_tests"))]
/// The most calls inside calls that run at one moment: a body's call of a verb, or of a port's filler.
// TRIAL[gate-g6-13]: the design sets no bound on calls inside calls; without one, two packs that call each other, or a filler that calls the port it fills, recurse until the stack ends. Built: a bound of eight calls inside calls, counted by the Gate where they start (`run_nested`); the holders on the way do not count them, since a pack that is on the way twice is one holder.
pub(crate) const MAX_NESTED: u8 = 8;

/// The parts one body staged, by hash (need G3). Their bytes are not here: each part is in the Store's staging on
/// this machine, sealed, from its staging on, until its act's commit binds it or the act ends (`super::go_on`).
pub(crate) type Staged = std::collections::BTreeMap<BlobHash, StagedPart>;

/// One part a body staged: what Secret's scan found in it while its bytes were in hand.
#[derive(Clone, Debug)]
pub(crate) struct StagedPart {
    /// The first pattern of Secret's scan in the part, and the first other than that one: with them the scan's
    /// answer for any one allowed pattern is known without the bytes ([`StagedPart::pattern_other_than`]).
    found: (Option<Name>, Option<Name>),
}

impl StagedPart {
    /// Scans `bytes` as a put's body is scanned (`first_pattern_in_stored`), for every allowed pattern at once.
    fn scanned(bytes: &[u8]) -> StagedPart {
        let first = core_secret::scan::first_pattern_in_stored(bytes, None);
        let next = first
            .as_ref()
            .and_then(|first| core_secret::scan::first_pattern_in_stored(bytes, Some(first)));
        StagedPart {
            found: (first, next),
        }
    }

    /// The first pattern in the part other than `allowed`: what `first_pattern_in_stored(bytes, allowed)` answers.
    pub(crate) fn pattern_other_than(&self, allowed: Option<&Name>) -> Option<Name> {
        match &self.found.0 {
            Some(first) if Some(first) == allowed => self.found.1.clone(),
            first => first.clone(),
        }
    }
}

/// What the port calls of one body are judged and recorded with.
pub(crate) struct PortFacts<'g> {
    /// The act the body runs for, as its commits name it.
    pub act: ActHeader,
    pub clock_enrolled: bool,
    /// The port operations the verb declared (`VerbDecl::ports`).
    pub declared: Vec<PortCall>,
    /// The route the act was judged on, when its verb's declared operations leave the vault.
    pub route: Option<Route>,
    /// The rows the body's view served so far.
    pub shown: Box<dyn Fn() -> Vec<Shown> + 'g>,
    /// The same rows by key, each with the version served: what an act this body starts may have been made from
    /// (`Origin::Nested::read`).
    pub read: Box<dyn Fn() -> Vec<(RowKey, core_base::fingerprint::Id)> + 'g>,
    /// Whether the act's OWN narrowed view, the one the Gate made for it, gives the row at a key (need G3: a read
    /// of large bytes is judged by this, never by a view the body hands in). Asking serves the row: it then counts
    /// among what the act was shown.
    pub gives: Box<dyn Fn(&RowKey) -> bool + 'g>,
    /// The act went with no ask as a pack's own work under its standing Grant (a firing of its job, the hearing
    /// of an outcome, or a fill inside one): a fill it starts is judged by the same rule, on the filler's entry.
    pub own_work: bool,
    /// Who a fill started by this body asks again, and for what (`types::OnTheWay`).
    pub on_the_way: crate::types::OnTheWay,
    /// The act's audience and what it carried from further out, as ids: an inner act it starts keeps them (`Origin::Nested::audience`).
    pub audience: Vec<core_pack_api::Audience>,
    /// The door to Memory over the act's own view (`core_gate_read::memory_door`).
    pub memory: crate::memory_door::ActMemory<'g>,
    /// The Owners who are in, by the state the act was read and judged on (`Folded::owners`), read when the body
    /// asks (`CoreCalls::owners`; the packs' needs CRIT-OWNER and HEALTH-OWNER-ID).
    pub owners: Box<dyn Fn() -> Vec<core_base::fingerprint::Id> + 'g>,
    /// The Owner's yes this act ran under, or was covered by: an act its body starts may go under it (ruling R1).
    pub cover: Option<super::held::Cover>,
    /// The act's own hold on a line, committed before its body runs: a paid read of the body goes on it (need WEB-N2).
    pub hold: Option<core_line::HoldId>,
    /// Pricing Setting snapshot in force when the body runs, persisted on a paid read so crash/retry
    /// recovery prices the original purchase identically even if Settings change before retry.
    pub pricing: Option<(Name, core_decls::setting::Value)>,
}

/// Whether the sending pack, or the pack that offers the port, lists this operation in `Declaration::never_sent_again`
/// (need BROWSER-N6), read from the build's declarations: the intent freezes it at the bind.
pub(super) fn never_sent_again(gate: &Gate, sender: &Name, call: &PortCall) -> bool {
    let offerer = gate.tables.ports.owner_of(&call.port);
    let marked = (call.port.clone(), call.operation.clone());
    gate.compiled
        .iter()
        .filter(|d| d.name == *sender || Some(&d.name) == offerer)
        .any(|d| d.never_sent_again.contains(&marked))
}

/// A program call takes its holders and the reduced grade together. A normal chain (including
/// a fill or forward) keeps the existing proof rules.
enum InnerCaller {
    Chain(Vec<Holder>),
    Program(Vec<Holder>),
}

impl InnerCaller {
    fn with_proof(self, first: FirstProof) -> (Vec<Holder>, FirstProof) {
        match self {
            Self::Chain(chain) => (chain, first),
            Self::Program(holders) => (
                holders,
                FirstProof {
                    owner_grade: false,
                    sign_in_alone: first.sign_in_alone,
                },
            ),
        }
    }
}

impl From<Vec<Holder>> for InnerCaller {
    fn from(chain: Vec<Holder>) -> Self {
        Self::Chain(chain)
    }
}

/// One-shot Gate-verified durable `gate.waiting` binding for a resumed held inner act.
pub(crate) struct WaitingInner {
    pub(crate) act: core_base::fingerprint::Id,
    pub(crate) actor: Holder,
    pub(crate) for_whom: Holder,
    pub(crate) place: Place,
    pub(crate) verb: Name,
    pub(crate) args: Vec<u8>,
    pub(crate) outer_verb: Name,
    pub(crate) row_key: RowKey,
    pub(crate) row_version: core_base::fingerprint::Id,
    pub(crate) outer_view: Option<crate::view::NarrowedView>,
}

/// The Gate's `CoreCalls` for one run of one pack's body.
pub(crate) struct GateCalls<'g> {
    gate: RefCell<&'g mut Gate>,
    outer: CallId,
    /// The digest of the outer act's request as it was called (`Flight::request`): the inner acts' ids take it.
    outer_request: core_base::fingerprint::Id,
    chain: Vec<Holder>,
    /// The unextended judgement, available only to a marked verb with a caller.
    caller_program: Option<&'g [Holder]>,
    /// What the first caller's proof of the outer act hands on (`judge::ProvedActor::carries`).
    of_first: FirstProof,
    for_whom: Option<Holder>,
    place: Place,
    times: Times,
    /// The number of the next verb called from this body.
    next: Cell<u32>,
    /// The number of the next fill of each port operation called from this body ([`GateCalls::fill_slot`]).
    fill_slots: RefCell<std::collections::BTreeMap<PortCall, u32>>,
    named_taken: Cell<bool>,
    walk_stopped: Cell<bool>,
    outside: RefCell<Vec<OutsideRequest>>,
    /// The held inner act this outer act waited on, when it was dropped: the same call is refused with its word.
    dropped: Option<(HeldId, Refusal)>,
    /// The held inner act this outer act waited on, when it ran and its verb keeps no answer: its answer, handed to
    /// the same call of this run alone (`waiting::WaitingAct::handed`).
    handed: Option<(HeldId, super::waiting::Handed)>,
    /// The pack whose body calls.
    pack: Name,
    /// The catalogue rows the port calls of this body were admitted on, each at the version read.
    bound: RefCell<std::collections::BTreeMap<RowKey, core_base::fingerprint::Id>>,
    header: PortFacts<'g>,
    /// None means the body did not opt in. A matched empty header is still a precondition.
    exact_grants: Cell<Option<Result<super::ExactGrants, Refusal>>>,
    /// The number of the next read outside of this body.
    reads: Cell<u16>,
    /// The refusal the act is stopped with, whatever its body does with it: the first call of a port operation the
    /// verb did not declare, or a request that carries a login (asked by this body or by a verb it called).
    stopped: RefCell<Option<Refusal>>,
    /// What the inner acts of this body read, each handed up with the bytes of its answer (`super::InnerRead`).
    read_inside: RefCell<Vec<super::InnerRead>>,
    /// The parts this body staged so far.
    staged: RefCell<Staged>,
    /// The bytes of those parts in all, kept as each is staged (the packs' need TRAIN-N3).
    staged_sum: Cell<u64>,
    /// True once this body read large bytes, or an inner act of it did: the act then keeps no answer.
    read_bytes: Cell<bool>,
    /// True once this body was handed the answer of the act's paid read (need WEB-N2): the act then keeps its own.
    paid_read: Cell<bool>,
    /// Needs HEALTH-RANDOM and ESIGN-LINK: the seed of this act's random bytes (`Flight::random_seed`) and the
    /// number of the next draw.
    random: ([u8; 32], Cell<u32>),
    /// Need RANK-N2: the steady clock's reading when the body was handed its act; `None` without a steady clock.
    started: Option<u64>,
    /// Need TASKS-CALLER-PACK: the pack whose body called this act (`FromOuter::by_pack`).
    calling: Option<Name>,
    /// Need CRIT-RUN-ACTOR: the run this act belongs to (`Flight::run_of_act`).
    run: Option<core_pack_api::ActRun>,
    /// Need N4: the work whose open try this act is a step of (`Flight::work_of_try`).
    work_of_try: Option<core_run::WorkId>,
    /// Need N4: what the acts this body starts are handed when this act is a step of no try (`made_with::handed_on`).
    made_with: Option<core_rows::act::MadeWith>,
    /// Need G34: true once a forward of this body was answered: until the answer's way back is built (run 3), the
    /// act then writes no row, enqueues no work and answers nothing (`read_a_carried_answer`).
    carried_answer: Cell<bool>,
    /// True once a verified `dispatch.seat.run` fill performed its one blind submission in this step.
    blind_submitted: Cell<bool>,
    /// Call-bound per-run Owner-access decision and usage tracker for this body.
    owner_access: super::owner_access::Tracker,
    /// One-shot durable `gate.waiting` proof for a resumed held inner act of the same pack.
    waiting_inner: RefCell<Option<WaitingInner>>,
    /// The waiting outer act's live narrowed view, unlocked only after `take_waiting_outer_verb`.
    waiting_outer_view: RefCell<Option<crate::view::NarrowedView>>,
    /// Row gate-run-session-lanes: the run this act belongs to (`session::run_of`), handed to the
    /// acts its body starts (`FromOuter::scope`).
    scope: Option<super::session::RunScope>,
    /// Active run-cut reference carried from Gate-only context to nested calls, fills, and runner.
    pub(super) run_cut: Option<super::run_cut::RunCutRef>,
    /// Frozen narrowed-run / run-proposal binding propagated in-memory to nested calls of a single
    /// resumed approval (never granted to a fresh `forward`).
    pub(super) frozen_run_bound: Option<super::run_proposal::RunBoundMeta>,
    /// Active plain carry work id (for `agent_run` on plain Run carry sessions).
    plain_carry_work: Option<core_run::WorkId>,
    /// Gate-proved active agent run exposed by `CoreCalls::agent_run`.
    agent_run: Option<core_pack_api::body::AgentRun>,
    /// Trusted Gate-only provenance when this outer act is a direct sole-Owner caller program.
    outer_program_owner: Option<opening::OuterProgramOwner>,
    /// Marks the live execution span of a pack body for forwarded run-cut provenance.
    _cut_body_scope: super::run_cut::PackBodyScope,
}

impl<'g> GateCalls<'g> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        gate: &'g mut Gate,
        pack: Name,
        outer: CallId,
        outer_request: core_base::fingerprint::Id,
        holders: &'g [Holder],
        runs_caller_program: bool,
        of_first: FirstProof,
        for_whom: Option<Holder>,
        place: Place,
        times: Times,
        dropped: Option<(HeldId, Refusal)>,
        handed: Option<(HeldId, super::waiting::Handed)>,
        header: PortFacts<'g>,
    ) -> GateCalls<'g> {
        let started = gate.ports.steady_micros();
        let this_pack = crate::judge::pack_holder(&pack);
        let caller_program = (runs_caller_program && !holders.is_empty() && holders != [this_pack])
            .then_some(holders);
        // Ordinary calls also meet this pack's Grant. Never remove a holder already on the way.
        let mut chain = holders.to_vec();
        if !chain.contains(&this_pack) {
            chain.push(this_pack);
        }
        GateCalls {
            gate: RefCell::new(gate),
            outer,
            outer_request,
            chain,
            caller_program,
            of_first,
            for_whom,
            place,
            times,
            next: Cell::new(0),
            fill_slots: RefCell::new(Default::default()),
            named_taken: Cell::new(false),
            walk_stopped: Cell::new(false),
            outside: RefCell::new(Vec::new()),
            dropped,
            handed,
            pack,
            bound: RefCell::new(Default::default()),
            header,
            exact_grants: Cell::new(None),
            reads: Cell::new(0),
            stopped: RefCell::new(None),
            read_inside: RefCell::new(Vec::new()),
            staged: RefCell::new(Staged::new()),
            staged_sum: Cell::new(0),
            read_bytes: Cell::new(false),
            paid_read: Cell::new(false),
            random: ([0; 32], Cell::new(0)),
            started,
            calling: None,
            run: None,
            work_of_try: None,
            made_with: None,
            carried_answer: Cell::new(false),
            blind_submitted: Cell::new(false),
            owner_access: super::owner_access::Tracker::new(core_decls::grant::OwnerAccess::Closed),
            waiting_inner: RefCell::new(None),
            waiting_outer_view: RefCell::new(None),
            scope: None,
            run_cut: None,
            frozen_run_bound: None,
            plain_carry_work: None,
            agent_run: None,
            outer_program_owner: None,
            _cut_body_scope: super::run_cut::PackBodyScope::enter(outer),
        }
    }

    /// Need N4: the work whose open try the act is a step of; the acts its body starts are steps of the same try.
    pub(crate) fn in_try_of(
        self,
        work_of_try: Option<core_run::WorkId>,
        made_with: Option<core_rows::act::MadeWith>,
    ) -> GateCalls<'g> {
        GateCalls {
            work_of_try,
            made_with,
            ..self
        }
    }
    /// The act's own: the seed of its random bytes, the pack whose body called it and the run it belongs to.
    pub(crate) fn of_act(
        self,
        random: [u8; 32],
        calling: Option<Name>,
        run: Option<core_pack_api::ActRun>,
    ) -> GateCalls<'g> {
        GateCalls {
            random: (random, Cell::new(0)),
            calling,
            run,
            ..self
        }
    }
    /// Trusted sole-Owner caller-program provenance for `InnerCaller::Program` opening holds.
    pub(crate) fn with_outer_program_owner(
        self,
        outer_program_owner: Option<opening::OuterProgramOwner>,
    ) -> GateCalls<'g> {
        GateCalls {
            outer_program_owner,
            ..self
        }
    }
    /// Row gate-run-session-lanes: the run the act belongs to, which the acts its body starts share.
    pub(crate) fn in_run(self, scope: Option<super::session::RunScope>) -> GateCalls<'g> {
        GateCalls { scope, ..self }
    }
    /// Carries Gate-only run-cut reference and proved agent-run identity into this body's `CoreCalls`.
    pub(crate) fn with_run_cut(
        self,
        run_cut: Option<super::run_cut::RunCutRef>,
        plain_carry_work: Option<core_run::WorkId>,
        agent_run: Option<core_pack_api::body::AgentRun>,
    ) -> GateCalls<'g> {
        GateCalls {
            run_cut,
            plain_carry_work,
            agent_run,
            ..self
        }
    }

    /// Carries the verified frozen run-cut binding into nested calls of one resumed approval.
    pub(crate) fn with_frozen_run_bound(
        self,
        frozen_run_bound: Option<super::run_proposal::RunBoundMeta>,
    ) -> GateCalls<'g> {
        GateCalls {
            frozen_run_bound,
            ..self
        }
    }

    /// Binds this run's Owner-access decision to the call-bound tracker.
    pub(crate) fn with_owner_access(
        self,
        decision: core_decls::grant::OwnerAccess,
    ) -> GateCalls<'g> {
        GateCalls {
            owner_access: super::owner_access::Tracker::new(decision),
            ..self
        }
    }

    /// Binds the durable `gate.waiting` proof for a resumed held inner act of the same pack.
    pub(crate) fn with_waiting_inner(self, waiting: Option<WaitingInner>) -> GateCalls<'g> {
        GateCalls {
            waiting_inner: RefCell::new(waiting),
            ..self
        }
    }

    /// The opening (`Direct`, `Named`, or `SettingOpen`) actually used by this body run, if any.
    pub(crate) fn owner_access_used(&self) -> Option<core_decls::grant::OwnerAccess> {
        self.owner_access.used()
    }

    /// The requests that leave the vault, collected while the body ran, and what binds them: the
    /// catalogue row of every pack that took part in a port call, expected at the version its route
    /// was judged open on. The act's commit joins it, so a removal, a switch-off or a new pin that
    /// lands before the intent is journalled refuses the write whole (PK6, PK7).
    /// `Err`: the body called a port operation its verb did not declare, or a request carried a login; the act is
    /// stopped with that word.
    /// The last value: the large bytes the body staged (need G3).
    /// The value after it: true when the body, or an inner act of it, read large bytes.
    /// True when the body used its act's seed: it drew random bytes, or called a verb or a port, whose acts take
    /// their seeds from it (c-gate-16b's MED 13: only then does a refusal keep the seed).
    /// Need G34: a forward of this body was answered (see `carried_answer`).
    pub(crate) fn read_a_carried_answer(&self) -> bool {
        self.carried_answer.get()
    }

    /// Need G34, until the answer's way back is built (run 3): once a forward of this body was answered, the body
    /// forwards nothing more, calls no verb, no port and stages nothing, so no later act carries the answer on.
    fn no_carried_answer_held(&self) -> Result<(), Refusal> {
        match self.carried_answer.get() || self.blind_submitted.get() {
            true => Err(Refusal::new(
                carry::words::CARRY_ANSWER_NOT_KEPT,
                "a step that was handed a forward's answer forwards nothing more, calls no verb or port and stages nothing: the bridge keeps nothing of a carried answer",
            )),
            false => Ok(()),
        }
    }

    /// Need WEB-N2: this body was handed the answer of the act's paid read (`paid_read`).
    pub(crate) fn made_a_paid_read(&self) -> bool {
        self.paid_read.get()
    }

    pub(crate) fn used_the_seed(&self) -> bool {
        self.random.1.get() > 0 || self.next.get() > 0 || !self.fill_slots.borrow().is_empty()
    }

    pub(super) fn take_exact_grants(&self) -> Result<Option<super::ExactGrants>, Refusal> {
        self.exact_grants.take().transpose()
    }

    pub(crate) fn finish(
        self,
    ) -> Result<
        (
            Vec<OutsideRequest>,
            Batch,
            Vec<super::InnerRead>,
            Staged,
            bool,
        ),
        Refusal,
    > {
        let is_seat_fill = self.is_dispatch_seat_fill_call();
        if let Some(refusal) = self.stopped.into_inner() {
            if is_seat_fill {
                super::run_cut::spawn::clear_flight(self.outer);
            }
            return Err(refusal);
        }
        if self.blind_submitted.get() || (is_seat_fill && self.run_cut.is_some()) {
            super::run_cut::spawn::mark_blind_submitted(self.outer);
        } else if is_seat_fill {
            super::run_cut::spawn::clear_flight(self.outer);
        }
        let bound = self
            .bound
            .into_inner()
            .into_iter()
            .fold(Batch::new(), |batch, (key, version)| {
                batch.expect(key, Expected::Version(version))
            });
        Ok((
            self.outside.into_inner(),
            bound,
            self.read_inside.into_inner(),
            self.staged.into_inner(),
            self.read_bytes.get(),
        ))
    }

    /// PK6, PK7: a route through a port is open only while every pack that takes part (the pack
    /// that calls, the pack that declares the port and, for an operation inside, the pack named as
    /// its filler) is active on the catalogue as it is NOW, with exactly the pin the tables of this
    /// call were built from (`core_pack::route_open`). A pack that is not in the tables is refused
    /// with what the catalogue says of it: not installed, switched off, removed.
    fn route_through(
        &self,
        gate: &Gate,
        port: &Name,
        filler: Option<&Name>,
    ) -> Result<(), Refusal> {
        self.bound
            .borrow_mut()
            .extend(route_open_now(gate, &self.pack, port, filler)?);
        Ok(())
    }

    /// The refusal of an inner act, as this body is told it: now, or when this act runs again after the inner act it
    /// waited on ended. An inner act stopped for a guess at a kept value (`port_call`) would tell this body what
    /// that stop keeps from the inner one, so this act is stopped with the word too, and so is every body on the way.
    fn inner_refused(&self, refusal: Refusal) -> InnerCall {
        if refusal.word == crate::effect::words::REQUEST_CARRIES_LOGIN {
            self.stopped
                .borrow_mut()
                .get_or_insert_with(|| refusal.clone());
        }
        InnerCall::Refused(refusal)
    }

    /// Need G34: a refusal of a forwarded act once its body began is masked to the Gate's single
    /// generic target-refusal word and marks `carried_answer = true`. Only a cut refusal proven to
    /// originate from the Gate itself (never a refusal returned by a target pack body) is exempted,
    /// and even then the bridge is handed the Gate's generic `run_narrowed()` refusal.
    fn forwarded_body_refused(&self, refusal: Refusal, gate_cut_refused: bool) -> InnerCall {
        if gate_cut_refused && refusal.word == carry::words::RUN_NARROWED {
            return self.inner_refused(super::run_cut::generic_run_narrowed());
        }
        self.carried_answer.set(true);
        let handed = Refusal::new(
            carry::words::CARRY_TARGET_REFUSED,
            carry::TARGET_REFUSED_WHY,
        );
        if refusal.word == crate::effect::words::REQUEST_CARRIES_LOGIN {
            self.stopped
                .borrow_mut()
                .get_or_insert_with(|| handed.clone());
        }
        InnerCall::Refused(handed)
    }

    /// What the ids of this body's inner calls are made from: the outer act and its request's digest, so a run of
    /// the outer act with the request it was first called with finds its inner acts and one with another request
    /// (an id is not bound to a request until its act is kept: a hearing firing keeps its id while its stretch grows)
    /// starts new ones; for a try of a pack's work (ruling R3, the packs' need DISP-N4) the WORK and the inner
    /// request, so the next try of the same work finds, for the same request, the held or done act its earlier try
    /// made (one ask, one send), and another request is a new act.
    fn slot_base(&self, request: &[u8]) -> Vec<u8> {
        match &self.header.act.origin {
            Origin::Work { work, .. } => [
                crate::tick::pack_work::CALL_PREFIX,
                &work.to_stored()[..],
                request,
            ]
            .concat(),
            _ => [self.outer.0.to_stored(), self.outer_request.to_stored()].concat(),
        }
    }

    fn inner_call(&self, verb: &Name, input: &[u8]) -> CallId {
        let call = self.next_inner_call(verb, input);
        self.next.set(self.next.get().saturating_add(1));
        call
    }

    /// The id the next inner call of `verb` with `input` takes ([`Self::inner_call`]), taking no number.
    fn next_inner_call(&self, verb: &Name, input: &[u8]) -> CallId {
        CallId::of(&[
            &self.slot_base(input)[..],
            &self.next.get().to_le_bytes()[..],
            verb.as_str().as_bytes(),
        ])
    }

    /// Needs BOOK-N3 and MR-12: the outcome of the inner act the next `call_verb` of `verb` with `input` would find
    /// (`CoreCalls::inner_outcome`), read from the act's kept call; it starts nothing and takes no number. An answer
    /// made from served rows is handed only where `call_verb` hands it on a run again: the inner act this act waited on.
    fn inner_outcome_read(&self, verb: &Name, input: &[u8]) -> Result<Option<InnerCall>, Refusal> {
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        let (input, _) = self.placed(verb, input)?;
        let call = self.next_inner_call(verb, &input);
        let held = crate::judge::held_of(call);
        if let Some((dropped, refusal)) = &self.dropped
            && *dropped == held
        {
            return Ok(Some(self.inner_refused(refusal.clone())));
        }
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        let now = gate.store.snapshot();
        let Some(kept) = crate::commit::find_call(&now, &call) else {
            return Ok(None);
        };
        use crate::types::ReceiptEnd;
        match kept.end {
            ReceiptEnd::Held => return Ok(Some(InnerCall::Held(HeldAct(held.0)))),
            ReceiptEnd::Refused | ReceiptEnd::Dropped => {
                let word = crate::commit::read_receipt(&now, &kept.receipt)
                    .and_then(|receipt| receipt.word)
                    .unwrap_or(super::words::KEPT_RECEIPT_MISSING);
                return Ok(Some(InnerCall::Refused(Refusal::new(
                    word,
                    format!("the inner act of {verb} this act started ended refused"),
                ))));
            }
            _ => {}
        }
        // The answer handed over at the resume is given only where the kept call keeps none, as `call_verb` and
        // `fill_outcome` give it: a kept answer is judged by today's rule below.
        Ok(Some(match (&self.handed, kept.answer) {
            (Some((handed_held, handed)), None) if *handed_held == held => {
                let read = handed.inner_read();
                self.read_bytes
                    .set(self.read_bytes.get() || read.read_bytes);
                self.read_inside.borrow_mut().push(read);
                InnerCall::Done(handed.answer.clone())
            }
            (_, None) => InnerCall::DoneNotAtHand(core_pack_api::AnswerNotAtHand::NotKept),
            (_, Some(answer))
                if self.run_cut.is_none() && self.reads_no_row_of_its_own(&gate, &now, &call) =>
            {
                InnerCall::Done(answer)
            }
            (_, Some(_)) => InnerCall::DoneNotAtHand(core_pack_api::AnswerNotAtHand::Withheld),
        }))
    }

    /// True when the measurement row of the done inner act `call` names no row of its own: none, or only rows this
    /// act (further out) was served and that stand (`held::read_stands`), which its request carried (need MR18-1
    /// names them on the row for the erase's sweep). Its kept answer is then given as one made from its input.
    fn reads_no_row_of_its_own(
        &self,
        gate: &Gate,
        now: &dyn core_rows::store::View,
        call: &CallId,
    ) -> bool {
        let above = self.read_so_far(gate);
        super::read_measurement(now, call).is_none_or(|m| {
            m.served.iter().all(|key| {
                above
                    .iter()
                    .any(|(row, at)| row == key && super::held::read_stands(now, row, at))
            })
        })
    }

    /// The stable slot of a fill: the outer act, the port operation, and the number of this body's call of that
    /// operation (taken by every call of it, also one refused before a filler ran). Neither the filler named nor an earlier call of a verb moves it, so when the outer act runs again
    /// the same fill finds its first act; the slot is bound to that act's filler and request by the digest of its
    /// call (GA-3), and another binding is refused ([`super::words::FILL_CHANGED`]).
    fn fill_slot(&self, line: &PortCall, request: &[u8]) -> CallId {
        let mut slots = self.fill_slots.borrow_mut();
        let n = slots.entry(line.clone()).or_insert(0);
        let call = self.fill_slot_at(line, request, *n);
        *n = n.saturating_add(1);
        call
    }

    /// The slot of the `n`-th call of the operation `line` in this body, taken by no one ([`Self::fill_slot`] takes it).
    fn fill_slot_at(&self, line: &PortCall, request: &[u8], n: u32) -> CallId {
        if let Some(cut_ref) = self.run_cut
            && let Some(slot) = self.dispatch_fill_slot(line, request, n, cut_ref)
        {
            return slot;
        }
        CallId::of(&[
            &self.slot_base(request)[..],
            b"fill",
            line.port.as_str().as_bytes(),
            line.operation.as_str().as_bytes(),
            &n.to_le_bytes()[..],
        ])
    }

    /// Need MR-8 of the fan-out ([`CoreCalls::fill_outcome`]): what stands at the slot the NEXT call of the operation
    /// takes, read as [`Self::inner_act`] answers a fill that ran before; nothing is run, numbered, bound or asked.
    // CHOICE[MR-9]: a kept answer made from served rows is judged with the fill's view made from an empty frame (the view of a fill is judged at the calling act's place, not from its request); an entry whose place is read from its input is told withheld.
    fn fill_outcome_read(&self, call: &PortCall) -> Result<Option<PortAnswer>, Refusal> {
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        // A try of a pack's work names each fill by its request as well (`slot_base`): without it no slot is known.
        if matches!(self.header.act.origin, Origin::Work { .. }) {
            return Err(Refusal::new(
                crate::words::NOT_AVAILABLE_HERE,
                "a try of a pack's work finds each fill by its request too: the fill it started is found by `call_port` with that request",
            ));
        }
        let line = call.line();
        let slot = self.fill_slot_at(
            &line,
            &[],
            self.fill_slots.borrow().get(&line).copied().unwrap_or(0),
        );
        let held = crate::judge::held_of(slot);
        if let Some((dropped, refusal)) = &self.dropped
            && *dropped == held
        {
            let key = crate::effect::IntentKey { call: slot, number: 0 };
            if self.gate.try_borrow().is_ok_and(|g| {
                g.attempt_stops_walk(key)
                    || super::held::is_policy_stopped(&g.store.snapshot(), &held)
            }) {
                self.walk_stopped.set(true);
            }
            let InnerCall::Refused(refusal) = self.inner_refused(refusal.clone()) else {
                return Ok(None);
            };
            return Err(refusal);
        }
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        let now = gate.store.snapshot();
        let Some(kept) = crate::commit::find_call(&now, &slot) else {
            if let Some(ended) = super::held::read_named_refusal(&now, &slot) {
                let key = crate::effect::IntentKey { call: slot, number: 0 };
                if gate.attempt_stops_walk(key)
                    || super::held::is_policy_stopped(&now, &held)
                {
                    self.walk_stopped.set(true);
                }
                return Err(Refusal::new(ended.word, ended.why));
            }
            return Ok(None);
        };
        let receipt = crate::commit::read_receipt(&now, &kept.receipt).ok_or_else(|| {
            Refusal::new(
                super::words::KEPT_RECEIPT_MISSING,
                "the first answer's receipt is not on this machine",
            )
        })?;
        // The entry that ran is a verb of the pack that filled; a verb's name is under its pack's.
        if !call
            .filler
            .as_ref()
            .is_some_and(|filler| receipt.verb.is_under(filler))
        {
            return Err(Refusal::new(
                super::words::FILL_CHANGED,
                format!(
                    "this call of the operation {} of the port {} was filled before, in this same act, by another pack than the call names; the fill is bound to the first",
                    call.operation, call.port
                ),
            ));
        }
        // As on a run again of `call_port`: the route through the filler must still be open (PK6, PK7), and this act is
        // bound to it from here, since it is handed the fill's outcome. A slot where no fill stands binds nothing.
        self.route_through(&gate, &call.port, call.filler.as_ref())?;
        let key = crate::effect::IntentKey { call: slot, number: 0 };
        if kept.end == crate::types::ReceiptEnd::Held
            || (kept.end == crate::types::ReceiptEnd::IntentWritten && gate.has_named_attempt(key))
        {
            return Ok(Some(PortAnswer::Held(HeldAct(held.0))));
        }
        if gate.attempt_stops_walk(key)
            || super::held::is_policy_stopped(&now, &held)
        {
            self.walk_stopped.set(true);
        }
        let (answer, read) = match (&self.handed, kept.answer) {
            (Some((handed_held, handed)), None) if *handed_held == held => {
                (handed.answer.clone(), handed.inner_read())
            }
            (_, None) => {
                return Ok(Some(PortAnswer::DoneNotAtHand(
                    core_pack_api::AnswerNotAtHand::NotKept,
                )));
            }
            // A fill that was served no row is answered as `call_port` answers it.
            (_, Some(answer))
                if self.run_cut.is_none() && self.reads_no_row_of_its_own(&gate, &now, &slot) =>
            {
                (
                    answer,
                    super::InnerRead {
                        served: Vec::new(),
                        sources: core_scope::reader::Sources::Proved(Vec::new()),
                        read_bytes: false,
                        floor: None,
                    },
                )
            }
            // Need MR-9: one made from served rows is judged as `call_port` judges it on a run again (the caller judged
            // again, every row given by today's view, every source proved), for the fill's OWN request: a request the
            // body would make otherwise now is not asked for.
            (_, Some(_)) => match self.kept_fill(&gate, call, slot) {
                Ok(kept) => kept,
                Err(why) => return Ok(Some(PortAnswer::DoneNotAtHand(why))),
            },
        };
        if gate.attempt_stops_walk(key) {
            self.walk_stopped.set(true);
        }
        // What the answer was made from goes to this act's bind and kept answer, as for a fill run in this run.
        self.read_bytes
            .set(self.read_bytes.get() || read.read_bytes);
        self.read_inside.borrow_mut().push(read);
        Ok(Some(PortAnswer::Answered(answer)))
    }

    /// The origin of an act this body starts: a call of `verb`, or the fill of the operation `fills` names (need G1).
    fn nested_origin(
        &self,
        gate: &Gate,
        verb: &Name,
        chain: Vec<Holder>,
        fills: Option<PortCall>,
        bound: Option<(RowKey, core_base::fingerprint::Id)>,
    ) -> Result<Origin, Refusal> {
        // The logical depth of a fill: it travels in the origin, also of a held fill, so a chain of fills that is held
        // at each hop (one go, one more fill) ends at the same bound as one stack of calls.
        // How deep the calling act stands: its own depth when it is a fill, else what it carries as a verb called
        // from inside one. A fill made here is one deeper; a verb called here carries the calling act's depth on.
        let in_fill = match &self.header.act.origin {
            Origin::Nested {
                fills: Some(outer), ..
            } => outer.depth,
            Origin::Nested { in_fill, .. } => *in_fill,
            _ => 0,
        };
        let depth = in_fill.saturating_add(1);
        if fills.is_some() && depth > MAX_NESTED {
            return Err(Refusal::new(
                super::words::NESTED_TOO_DEEP,
                format!("a fill by {verb} would be more than {MAX_NESTED} fills inside fills"),
            ));
        }
        let fills = fills.map(|line| crate::types::Fill {
            line,
            by_pack: self.pack.clone(),
            by_verb: self.header.act.verb.clone(),
            depth,
            on_the_way: self.header.on_the_way.clone(),
        });
        let above = match &self.header.act.origin {
            Origin::Nested { bound, .. } => bound.clone(),
            _ => Vec::new(),
        };
        let bound = above.into_iter().chain(bound).collect();
        let read = self.read_so_far(gate);
        // Need G34: the forward mark travels down to every act under a forward (DESIGN-READING line 1).
        let carried = match &self.header.act.origin {
            Origin::Nested { carried, .. } => carried.clone(),
            _ => None,
        };
        Ok(Origin::Nested {
            outer: self.outer,
            chain,
            in_fill: if fills.is_some() { 0 } else { in_fill },
            fills,
            audience: self.header.audience.clone(),
            bound,
            read,
            carried,
        })
    }

    /// Need MR-9 of the fan-out: the kept answer of the fill at `slot`, judged for the request it was started with
    /// (`call::kept_fill_now`), with the filler's entry, chain, place and audience a call of the port makes now.
    fn kept_fill(
        &self,
        gate: &Gate,
        call: &PortCall,
        slot: CallId,
    ) -> Result<(Vec<u8>, super::InnerRead), core_pack_api::AnswerNotAtHand> {
        let withheld = core_pack_api::AnswerNotAtHand::Withheld;
        let (filler, entry) = self.filler_entry(gate, call).map_err(|_| withheld)?;
        let at = call
            .at
            .map(|place| self.place_named(gate, place))
            .transpose()
            .map_err(|_| withheld)?;
        let mut chain = self.chain.clone();
        if !chain.contains(&filler) {
            chain.push(filler);
        }
        let origin = self
            .nested_origin(gate, &entry, chain, Some(call.line()), None)
            .map_err(|_| withheld)?;
        let req = CallReq {
            call: slot,
            verb: entry,
            input: ActInput::default().encode(),
            presented: core_people::Presented::OneMachine,
            for_whom: self.for_whom,
            place: at.unwrap_or(self.place),
        };
        let from_outer = super::FromOuter {
            run_cut: self.run_cut,
            frozen_run_bound: self.frozen_run_bound.clone(),
            plain_carry_work: self.plain_carry_work,
            ..Default::default()
        };
        super::kept_fill_now_with(gate, req, origin, self.of_first, from_outer, self.times)
    }

    /// The rows the request of an act this body starts NOW may have been made from (`Origin::Nested::read`; the
    /// packs' need TAG-N8): the rows this act carries itself, the rows its view served so far, and the rows the
    /// acts inside it that are done had read, each once, in the order of the keys. A row an inner act read is
    /// taken at the version that stands now: this body was handed that act's answer within this same run.
    fn read_so_far(&self, gate: &Gate) -> Vec<(RowKey, core_base::fingerprint::Id)> {
        let above = match &self.header.act.origin {
            Origin::Nested { read, .. } => read.clone(),
            _ => Vec::new(),
        };
        let now = gate.store.snapshot();
        let inside = self.read_inside.borrow();
        let inside = inside
            .iter()
            .flat_map(|inner| inner.served.iter())
            .filter_map(|key| Some((key.clone(), now.get(key)?.version())));
        // The version an act further out was served, and the one this act's own view served, stand over a later one.
        let mut rows: std::collections::BTreeMap<RowKey, core_base::fingerprint::Id> =
            inside.collect();
        rows.extend((self.header.read)());
        rows.extend(above);
        rows.into_iter().collect()
    }

    /// One inner act of this body: a verb it called (`fills` is `None`), or the entry of the filler of a port
    /// operation it called, with the slot that call took. `caller` sets the holders and proof.
    /// `bound`: the row a fill is bound to, at the version this act's own view gave ([`Self::bound_row`]). The inner
    /// act carries it after every row THIS act is bound to, whether it is a fill or a verb this body called.
    /// `at`: the place the body named for it ([`Self::place_named`]); none: this act's own place.
    #[allow(clippy::too_many_arguments)]
    fn inner_act(
        &self,
        verb: &Name,
        input: Vec<u8>,
        caller: impl Into<InnerCaller>,
        fills: Option<(PortCall, CallId)>,
        bound: Option<(RowKey, core_base::fingerprint::Id)>,
        at: Option<Place>,
        forward: Option<(crate::types::CarriedBy, CallId)>,
    ) -> InnerCall {
        if let Some(refusal) = view_read::refuses(self, verb) {
            return InnerCall::Refused(refusal);
        }
        let caller = caller.into();
        let is_program = matches!(&caller, InnerCaller::Program(_));
        let (chain, of_first) = caller.with_proof(self.of_first);
        let (fills, slot) = fills.unzip();
        let (forward, forward_call) = forward.unzip();
        let forwarded = forward.is_some();
        let req = CallReq {
            call: slot
                .or(forward_call)
                .unwrap_or_else(|| self.inner_call(verb, &input)),
            verb: verb.clone(),
            input,
            // Not read: a nested call is proved by the outer act's holders (`judge::prove_actor`).
            presented: core_people::Presented::OneMachine,
            for_whom: self.for_whom,
            place: at.unwrap_or(self.place),
        };
        let inner_held = crate::judge::held_of(req.call);
        if let Some((held, refusal)) = &self.dropped
            && inner_held == *held
        {
            // The same inner act, decided: no second act is started (the seam's `InnerCall::Held`).
            let key = crate::effect::IntentKey { call: req.call, number: 0 };
            if self.gate.try_borrow().is_ok_and(|g| {
                g.attempt_stops_walk(key)
                    || super::held::is_policy_stopped(&g.store.snapshot(), &inner_held)
            }) {
                self.walk_stopped.set(true);
            }
            return self.inner_refused(refusal.clone());
        }
        let Ok(mut gate) = self.gate.try_borrow_mut() else {
            return InnerCall::Refused(Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            ));
        };
        let body_began = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let from_outer = super::FromOuter {
            inside_own_work: self.header.own_work && fills.is_some(),
            cover: self.header.cover.clone(),
            by_pack: Some(self.pack.clone()),
            random: Some(self.random.0),
            run: self.run.clone(),
            work_of_try: self.work_of_try,
            made_with: self.made_with.clone(),
            body_began: body_began.clone(),
            ..Default::default()
        };
        let program_opening = if is_program && !forwarded {
            self.outer_program_owner
                .map(opening::OuterProgramOwner::to_program_opening)
        } else {
            None
        };
        let from_outer = super::FromOuter {
            scope: self.scope,
            run_cut: self.run_cut,
            frozen_run_bound: (!forwarded)
                .then(|| self.frozen_run_bound.clone())
                .flatten(),
            plain_carry_work: self.plain_carry_work,
            program_opening,
            ..from_outer
        };
        // The logical depth of a fill: it travels in the origin, also of a held fill, so a chain of fills that is held
        // at each hop (one go, one more fill) ends at the same bound as one stack of calls.
        // How deep the calling act stands: its own depth when it is a fill, else what it carries as a verb called
        // from inside one. A fill made here is one deeper; a verb called here carries the calling act's depth on.
        let capture_dispatch = (self.pack == super::run_cut::spawn::DISPATCH_PACK
            && self.header.act.verb == super::run_cut::spawn::DISPATCH_SPAWN)
            .then(|| (req.input.clone(), req.place, chain.clone()));
        let origin = match (
            self.nested_origin(&gate, verb, chain, fills, bound),
            forward,
        ) {
            (
                Ok(Origin::Nested {
                    outer,
                    chain,
                    fills,
                    in_fill,
                    audience,
                    bound,
                    read,
                    ..
                }),
                Some(carried),
            ) => Origin::Nested {
                outer,
                chain,
                fills,
                in_fill,
                audience,
                bound,
                read,
                carried: Some(carried),
            },
            (Ok(origin), _) => origin,
            (Err(refusal), _) => return InnerCall::Refused(refusal),
        };
        let cut_scope = super::run_cut::ForwardCutScope::enter_if(forwarded, req.call);
        let key = crate::effect::IntentKey { call: req.call, number: 0 };
        let ran = run_nested(&mut gate, req, origin, of_first, from_outer, self.times);
        if slot.is_some() {
            let stop = match &ran.0 {
                CallAnswer::Held { receipt, .. } => {
                    receipt.word.is_some()
                        || gate.has_named_attempt(key)
                        || super::held::is_policy_held_or_stopped(&gate.store.snapshot(), &inner_held)
                }
                _ => {
                    gate.attempt_stops_walk(key)
                        || super::held::is_policy_stopped(&gate.store.snapshot(), &inner_held)
                }
            };
            if stop { self.walk_stopped.set(true); }
        }
        let gate_cut_refused = cut_scope.into_gate_cut_refused();
        // Needs BOOK-N2 and EXP-N1: the inner act committed, so this act's view reads the store as that commit left it
        // and the body is shown the rows its own inner act just wrote, through the same narrowing.
        if matches!(ran.0, CallAnswer::Done { .. }) {
            self.header
                .memory
                .act_view()
                .see_own_inner_commit(gate.store.snapshot());
        }
        match ran {
            // The inner act this act waited on ran, and its verb keeps no answer: the answer written for this one
            // hand-over is given to this same call, in this run alone.
            // What it was made from goes to this act's bind, kept answer and later calls, as for an inner act of this run.
            (CallAnswer::Done { .. }, Some(core_pack_api::AnswerNotAtHand::NotKept), _)
                if self
                    .handed
                    .as_ref()
                    .is_some_and(|(held, _)| *held == inner_held) =>
            {
                let Some((_, handed)) = &self.handed else {
                    return InnerCall::DoneNotAtHand(core_pack_api::AnswerNotAtHand::NotKept);
                };
                let read = handed.inner_read();
                self.read_bytes
                    .set(self.read_bytes.get() || read.read_bytes);
                self.read_inside.borrow_mut().push(read);
                InnerCall::Done(handed.answer.clone())
            }
            (CallAnswer::Done { .. }, Some(why), _) => InnerCall::DoneNotAtHand(why),
            (CallAnswer::Done { output, .. }, None, read) => {
                if let (Some((cap_input, cap_place, cap_chain)), Some(inner_read)) =
                    (capture_dispatch, read.as_ref())
                {
                    self.capture_dispatch_read(
                        &gate, verb, &cap_input, cap_place, &cap_chain, &output, inner_read,
                    );
                }
                // The bytes go to the body; what they were made from goes to the outer act's bind and kept answer.
                self.read_bytes.set(
                    self.read_bytes.get() || read.as_ref().is_some_and(|inner| inner.read_bytes),
                );
                self.read_inside.borrow_mut().extend(read);
                InnerCall::Done(output)
            }
            // The body is told which act waits; the Gate keeps the outer act waiting on it (`waiting::keep`) and gives this same inner act when the body runs again.
            (CallAnswer::Held { held, .. }, ..) => {
                // Noted for the end of this act: should it end without waiting, this inner act ends with it.
                gate.told_held.insert(self.outer);
                InnerCall::Held(HeldAct(held.0))
            }
            // The door of a fill's own slot turned the call (it left no receipt): the slot is bound to another
            // filler or request. The same word that comes up from the entry's own body is handed on as it is.
            // Need G34: a forward its TARGET refused once its body began is a carried answer too. The target's word
            // stands on the caller's receipt; the step is handed the Gate's one word and text and holds a carried
            // answer from then on. A stop for a guess at a kept value stops this act with that same refusal, so no
            // word or text of the target's is kept as the stop either. A refusal of the Gate's before the body began
            // goes on below as it came.
            (CallAnswer::Refused { refusal, .. }, ..)
                if forwarded && body_began.load(std::sync::atomic::Ordering::Relaxed) =>
            {
                self.forwarded_body_refused(refusal, gate_cut_refused)
            }
            (
                CallAnswer::Refused {
                    refusal,
                    receipt: None,
                },
                ..,
            ) if slot.is_some() && refusal.word == crate::words::CALL_ID_REUSED => {
                InnerCall::Refused(Refusal::new(super::words::FILL_CHANGED, refusal.why))
            }
            (CallAnswer::Refused { refusal, .. }, ..) => {
                if let Some((input, ..)) = capture_dispatch {
                    self.capture_unsaved_choice(&gate, verb, input, &refusal);
                }
                self.inner_refused(refusal)
            }
        }
    }

    /// The packs' needs C-9 and TASK-FILL-PLACE: the place a body named for an inner act of its own. Only a pack's
    /// OWN act may name one (no person started the chain), and only a place inside the place it was judged at. The
    /// firing of a job at the vault's level (so every entry that hears) names a place where a row its view served
    /// stands: the commit door's own rule for such a job's writes, and the heard row's place. The inner act is then
    /// judged AT that place like every act: each holder's Grant must reach it.
    fn place_named(&self, gate: &Gate, place: Place) -> Result<Place, Refusal> {
        let whole_vault = matches!(&self.header.act.origin, Origin::Job { job, .. } if gate.tables.jobs.get(job).is_some_and(|d| d.place == core_decls::schedule::JobPlace::Vault));
        let own = self
            .chain
            .first()
            .is_some_and(|first| first.kind == core_decls::grant::HolderKind::Pack);
        let inside = || {
            if whole_vault {
                (self.header.shown)()
                    .iter()
                    .any(|row| place.is_inside(&row.place))
            } else {
                place.is_inside(&self.place)
            }
        };
        match place == self.place || (own && inside()) {
            true => Ok(place),
            false => Err(Refusal::new(
                crate::core_body::part_a::words::OUTSIDE_THE_PLACE,
                "the call names a place outside the place its calling act was judged at (for a job at the vault's level: a place where it read no row), or a person started that act: only a pack's own act names a place, inside its own",
            )),
        }
    }

    /// The input of a verb this body calls, and the place its frame named when the verb acts at the call's place
    /// and this is a pack's own act ([`Self::place_named`]). Every other frame goes on as it came.
    fn placed(&self, verb: &Name, input: &[u8]) -> Result<(Vec<u8>, Option<Place>), Refusal> {
        let own = self
            .chain
            .first()
            .is_some_and(|first| first.kind == core_decls::grant::HolderKind::Pack);
        let Some(mut frame) = postcard::from_bytes::<ActInput>(input)
            .ok()
            .filter(|frame| own && frame.place.is_some())
        else {
            return Ok((input.to_vec(), None));
        };
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        if !gate
            .tables
            .verbs
            .get(verb)
            .is_some_and(|v| v.decl.place == core_pack_api::PlaceFrom::Call)
        {
            return Ok((input.to_vec(), None));
        }
        let at = frame
            .place
            .take()
            .map(|place| self.place_named(&gate, place))
            .transpose()?;
        Ok((frame.encode(), at))
    }

    /// Need G1: the ONE pack this call names as the filler of an operation inside, as a holder, and the name of
    /// its entry for the operation. Refused, with a word that says what is missing, when the call names no filler
    /// (the core keeps no default), when the named pack is not installed, is switched off or was removed, and
    /// when no verb of it says it fills this operation; no other filler is looked for.
    fn filler_entry(&self, gate: &Gate, call: &PortCall) -> Result<(Holder, Name), Refusal> {
        let Some(filler) = &call.filler else {
            return Err(Refusal::new(
                super::words::PORT_NAMES_NO_FILLER,
                format!(
                    "the operation {} of the port {} answers inside the vault's machines and the call names no filler: the core keeps no default, the caller reads the filler's name from a row or a Setting of its own (`PortCall::filled_by`)",
                    call.operation, call.port
                ),
            ));
        };
        self.route_through(gate, &call.port, Some(filler))?;
        let line = call.line();
        gate.tables.verbs_of(filler).find(|v| v.decl.fills.as_ref() == Some(&line)).map(|v| (crate::judge::pack_holder(filler), v.decl.name.clone())).ok_or_else(|| {
            Refusal::new(super::words::NOT_A_FILLER, format!("the pack {filler} does not fill the operation {} of the port {}: no verb of it declares `fills: {} {}`", call.operation, call.port, call.port, call.operation))
        })
    }

    // CHOICE[G1-grant]: the first caller and every pack on the way STAY holders of the fill, each with its limits (the design's A16), and the filler is added. The entry's power is asked of the filler pack's own Grant alone (`judge::judge_fill_power`): what lets the others reach it is the port line (the caller's verb lists the operation, the entry fills it, the port's pack and the filler are in force), a leave for this ONE entry. It opens nothing else: the holders the calling act was judged under are asked again, at every judgement of the fill, for the power they called under (`types::OnTheWay`); the sights of every holder narrow the entry's view; and each onward call of its body, a verb or another port, is judged under all of them.
    /// Runs the filler's entry as an inner act of this one. The entry is handed the request as the arguments of a
    /// frame made here: no place, audience, payer, amount or recipient of the caller's reaches it.
    fn fill(
        &self,
        call: &PortCall,
        slot: CallId,
        filler: Holder,
        entry: &Name,
        request: &[u8],
        bound: Option<(RowKey, core_base::fingerprint::Id)>,
        at: Option<Place>,
    ) -> PortAnswer {
        let mut chain = self.chain.clone();
        if !chain.contains(&filler) {
            chain.push(filler);
        }
        let input = ActInput {
            args: request.to_vec(),
            ..ActInput::default()
        }
        .encode();
        match self.inner_act(
            entry,
            input,
            chain,
            Some((call.line(), slot)),
            bound,
            at,
            None,
        ) {
            InnerCall::Done(output) => PortAnswer::Answered(output),
            InnerCall::Held(held) => PortAnswer::Held(held),
            InnerCall::DoneNotAtHand(why) => PortAnswer::DoneNotAtHand(why),
            InnerCall::Refused(refusal) if refusal.word == super::words::FILL_CHANGED => {
                let why = format!(
                    "this call of the operation {} of the port {} was filled before, in this same act, by another pack or with another request; the fill is bound to the first and is not done again under another",
                    call.operation, call.port
                );
                PortAnswer::Refused(Refusal::new(super::words::FILL_CHANGED, why))
            }
            InnerCall::Refused(refusal) => PortAnswer::Refused(refusal),
        }
    }

    /// The reader of a Setting for this act at `place`: the chain of parents of the place's project, the person the
    /// act is for and this machine, as the values handed with the act are read (`judge::settings_in_force`).
    /// A project the vault does not hold has no chain (an empty one): `core_setting::value_at_place` then checks the
    /// key first and refuses the place in the word it gives a project beyond the judged place, so a body cannot tell
    /// a project that is nowhere from one outside its place, whatever key it asks with.
    fn setting_reader(
        &self,
        place: &Place,
    ) -> Result<(&crate::view::NarrowedView, core_setting::ReadAt), Refusal> {
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        let machine = self
            .gate
            .try_borrow()
            .map_err(|_| {
                Refusal::new(
                    super::words::NESTED_TOO_DEEP,
                    "the Gate is already lent to a call of this body",
                )
            })?
            .machine;
        let view = self.header.memory.act_view();
        let chain = match place.project {
            core_rows::scope::Axis::One(project) => {
                core_project::parent_chain(&view.whole(), core_project::ProjectId(project))
                    .unwrap_or_default()
            }
            core_rows::scope::Axis::Whole => core_scope::ParentChain::alone(*place),
        };
        let person = self
            .for_whom
            .or(self.chain.first().copied())
            .and_then(|h| h.person_id());
        Ok((
            view,
            core_setting::ReadAt {
                chain,
                person,
                machine: Some(machine),
                item: None,
                row: None,
            },
        ))
    }

    fn check_room_member(
        &self,
        room: core_base::fingerprint::Id,
        person: core_base::fingerprint::Id,
    ) -> Option<bool> {
        use core_rows::conversation::PORT_CONVERSATION_KEEPER;

        if self.stopped.borrow().is_some() {
            return Some(false);
        }
        let gate = self.gate.try_borrow().ok()?;
        let keeper = gate
            .tables
            .keeper_of(&PORT_CONVERSATION_KEEPER)
            .is_some_and(|pin| pin.name == self.pack);
        if !keeper || !gate.folded.people.is_in(&core_people::PersonId(person)) {
            return Some(false);
        }
        let whole = self.header.memory.act_view().whole();
        let row = whole.get(&RowKey::by_id(core_scope::TABLE_ROOM, room))?;
        let roster = core_scope::room::RoomRoster::from_bytes(&row.body).ok()?;
        let same_place = *roster.place() == self.place;
        Some(same_place && roster.state_of(&person) == core_scope::room::RoomState::In)
    }

    fn check_person_own_power(
        &self,
        person: core_base::fingerprint::Id,
        power: &Name,
    ) -> Option<bool> {
        if self.stopped.borrow().is_some() {
            return Some(false);
        }
        let gate = self.gate.try_borrow().ok()?;
        let own = gate
            .compiled
            .iter()
            .any(|d| d.name == self.pack && d.verbs.iter().any(|v| v.power == *power));
        let pid = core_people::PersonId(person);
        if !own || !gate.folded.people.is_in(&pid) {
            return Some(false);
        }
        let whole = self.header.memory.act_view().whole();
        let chain = match self.place.project {
            core_rows::scope::Axis::One(p) => {
                core_project::parent_chain(&whole, core_project::ProjectId(p)).unwrap_or_default()
            }
            core_rows::scope::Axis::Whole => core_scope::ParentChain::alone(self.place),
        };
        let at = core_setting::ReadAt {
            chain: chain.clone(),
            person: None,
            machine: None,
            item: None,
            row: None,
        };
        let role_val = core_setting::value_in_force(
            &whole,
            &gate.tables.keys,
            &core_grant::KEY_ROLE_TABLE,
            &at,
        )
        .ok()?
        .value;
        let role_table = core_grant::with_presets(role_val, gate.verbs.role_presets());
        let allowed = core_grant::judge(
            &Holder::person(pid),
            power,
            &core_grant::Reach::At(self.place),
            &gate.folded.grant,
            &role_table,
            &gate.folded.people,
            &chain,
            self.times.authority,
        )
        .into_result()
        .ok()?;
        Some(grants_unpaused(
            &gate,
            &whole,
            &at,
            &allowed,
            self.times.recording,
        ))
    }

    fn check_live_agent(&self, agent: core_base::fingerprint::Id) -> Option<bool> {
        if self.stopped.borrow().is_some() {
            return Some(false);
        }
        if self.pack.as_str() != "agentdef" || self.header.act.verb.as_str() != "agentdef.bind" {
            return Some(false);
        }
        let gate = self.gate.try_borrow().ok()?;
        let pid = core_people::PersonId(agent);
        Some(
            gate.folded.people.is_in(&pid)
                && gate.folded.people.kind(&pid) == Some(core_people::PersonKind::Agent),
        )
    }
}

fn grants_unpaused(
    gate: &Gate,
    whole: &dyn View,
    at: &core_setting::ReadAt,
    allowed: &core_grant::Allowed,
    recording: core_rows::scope::Moment,
) -> bool {
    let pause_key = core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    let pause_after = gate
        .tables
        .keys
        .get(&pause_key)
        .and_then(|_| core_setting::value_in_force(whole, &gate.tables.keys, &pause_key, at).ok())
        .and_then(|f| f.value.as_int())
        .map_or(
            core_decls::setting::Value::Absent,
            core_decls::setting::Value::Int,
        );
    allowed
        .under
        .iter()
        .filter_map(|u| u.basis.grant())
        .all(|id| {
            let Some((grant, _)) = gate.folded.grant.grant(&id) else {
                return true;
            };
            let last = core_grant::access::last_use_of(whole, &id);
            core_grant::access::paused(grant, last, &pause_after, &gate.folded.people, recording)
                .is_ok()
        })
}

/// PK6, PK7 for one port call: the pack that calls, the pack that declares the port and, for an operation inside,
/// the pack named as its filler are each active on the catalogue as it is NOW, with the pin the tables were built
/// from. The answer: the catalogue row of each, at the version read.
fn route_open_now(
    gate: &Gate,
    caller: &Name,
    port: &Name,
    filler: Option<&Name>,
) -> Result<Vec<(RowKey, core_base::fingerprint::Id)>, Refusal> {
    let now = gate.store.snapshot();
    let declares = gate.tables.ports.declared(port).map(|d| d.owner.clone());
    let mut rows = Vec::new();
    for pack in [Some(caller.clone()), declares, filler.cloned()]
        .into_iter()
        .flatten()
        .filter(|p| *p != core_pack::CORE)
    {
        let read = core_pack::read_row(&now, &pack)?;
        let Some(pin) = gate.tables.pins.iter().find(|p| p.name == pack) else {
            let state = read
                .as_ref()
                .map_or("not installed in this vault".to_string(), |(_, row)| {
                    format!("{:?}", row.state)
                });
            return Err(Refusal::new(
                core_pack::words::ROUTE_HALTED,
                format!(
                    "the pack {pack} is {state}: the tables of this call were built from no pin of it"
                ),
            ));
        };
        core_pack::route_open(read.as_ref().map(|(_, row)| row), pin)?;
        if let Some((row, _)) = read {
            rows.push((core_pack::catalogue::row_key(&pack), row.version()));
        }
    }
    Ok(rows)
}

/// The door of a fresh port call, passed again by a fill that was held or that waited (need G1): the caller's
/// verb is still in the table and still lists the operation, the port is still declared, and the calling pack, the
/// port's pack and the `filler` are in force. An act that is no fill passes that part. That the entry still fills
/// the operation is the check of who may call it (`callers_admit`).
/// The packs' need CHAN-R5, for a fill and for every act started under one: it passes only while each row it is
/// bound to stands as it was admitted. The packs' need TAG-N8, for every act a body started: and only while no row
/// its request may have been made from was erased, or redacted since.
pub(crate) fn port_door_again(
    gate: &Gate,
    read: &crate::types::ReadState,
    origin: &Origin,
    filler: &Name,
) -> Result<(), Refusal> {
    if let Origin::Nested {
        bound,
        read: made_from,
        ..
    } = origin
        && !(bound
            .iter()
            .all(|(row, revision)| super::held::stands_at(&read.snapshot, row, revision))
            && made_from
                .iter()
                .all(|(row, revision)| super::held::read_stands(&read.snapshot, row, revision)))
    {
        return Err(bound_row_changed());
    }
    let Origin::Nested {
        fills: Some(fill), ..
    } = origin
    else {
        return Ok(());
    };
    let listed = read
        .verbs
        .get(&fill.by_verb)
        .is_some_and(|v| v.owner == fill.by_pack && v.entry.decl.ports.contains(&fill.line));
    if !listed || gate.tables.ports.get(&fill.line.port).is_none() {
        let why = format!(
            "the verb {} of {} no longer lists the operation {} of the port {}, or the port is no longer declared: the held fill does not resume",
            fill.by_verb, fill.by_pack, fill.line.operation, fill.line.port
        );
        return Err(Refusal::new(
            crate::effect::words::OPERATION_NOT_DECLARED,
            why,
        ));
    }
    route_open_now(gate, &fill.by_pack, &fill.line.port, Some(filler)).map(|_| ())
}

/// The refusal of an act whose bound row is gone or changed: the word of a send whose envelope changed.
pub(crate) fn bound_row_changed() -> Refusal {
    Refusal::new(
        crate::effect::words::ENVELOPE_CHANGED,
        "the act was bound to a row that is gone or was changed since, or its request was made by a body that had read a row which was erased or redacted since: it is not done under the request made from that row",
    )
}

/// One proof for Talk's visible control and the Owner view used for relay mail.
pub(super) fn current_control(
    view: &dyn core_rows::store::WholeView,
    place: Place,
    key: &RowKey,
    enrolled: bool,
    owners: &[core_base::fingerprint::Id],
) -> bool {
    let Some(row) = view.get(key) else {
        return false;
    };
    row.place == place
        && wake_pause_tag(&row) == Some(true)
        && last_wake_pause(view, place, key, enrolled).is_some()
        && super::inward::control(view, key, &row, owners).is_some()
}

// The public tag order omits archived rows, and its tie-break by id cannot prove a
// decision. Require the candidate to be strictly last both by stamp and by durable
// local commit, including entries hidden from the reader. Never export either order.
fn last_wake_pause(
    view: &dyn core_rows::store::WholeView,
    place: Place,
    key: &RowKey,
    enrolled: bool,
) -> Option<()> {
    use core_memory::Body;
    use core_memory::index::{IndexedRow, TABLE_ORDER, facet_of_tag, order_prefix};

    let current = view.get(key)?;
    let commit = view.written_at(key)?;
    let earlier = |other: &RowKey, when| {
        when < current.stamp.when && view.written_at(other).is_some_and(|n| n < commit)
    };
    let mut found = false;
    let prefix = order_prefix(&place, false, &facet_of_tag("wake-pause"));
    for (_, entry) in view.scan(&TABLE_ORDER, &prefix) {
        let other = entry.body::<IndexedRow>()?;
        if other.row == *key {
            found = true;
        } else if other.place == place && !earlier(&other.row, other.written) {
            return None;
        }
    }
    found.then_some(())?;
    check_archived_pauses(view, place, &earlier)?;
    if enrolled {
        check_removed_pauses(view, place, &earlier)?;
    }
    Some(())
}

fn check_archived_pauses(
    view: &dyn View,
    place: Place,
    earlier: &dyn Fn(&RowKey, core_rows::scope::Moment) -> bool,
) -> Option<()> {
    use core_memory::shapes::TABLE_ARCHIVED;
    for (bytes, archive) in view.scan(&TABLE_ARCHIVED, &[]) {
        if archive.place != place {
            continue;
        }
        let other = core_memory::row_of_archive_key(&RowKey::new(TABLE_ARCHIVED, bytes))?;
        if other.table != core_rows::memory::TABLE_ENTITY {
            continue;
        }
        let row = view.get(&other)?;
        if wake_pause_tag(&row)? && !earlier(&other, row.stamp.when) {
            return None;
        }
    }
    Some(())
}

// A tombstone keeps the world and kind but loses the tags. A newer removal
// that could be a decision requires a fresh Owner decision in that world.
fn check_removed_pauses(
    view: &dyn View,
    place: Place,
    earlier: &dyn Fn(&RowKey, core_rows::scope::Moment) -> bool,
) -> Option<()> {
    use core_memory::Body;
    use core_memory::shapes::TABLE_MARK;
    for (bytes, mark) in view.scan(&TABLE_MARK, &[]) {
        let key = RowKey::new(TABLE_MARK, bytes);
        if mark.place.world != place.world || earlier(&key, mark.stamp.when) {
            continue;
        }
        let other = core_memory::row_of_mark_key(&key)?;
        if other.table == core_rows::memory::TABLE_ENTITY
            && mark
                .body::<core_memory::Mark>()?
                .kept_kind()
                .is_none_or(note_kind)
        {
            return None;
        }
    }
    Some(())
}

fn note_kind(kind: &Name) -> bool {
    matches!(kind.as_str(), "notes.note" | "notes.private_note")
}

fn wake_pause_tag(row: &core_rows::store::Row) -> Option<bool> {
    use core_memory::Body;
    if !note_kind(&row.kind) {
        return Some(false);
    }
    let body = row.body::<core_rows::memory::EntityBody>()?;
    Some(
        body.fields
            .get("tags")
            .is_some_and(|s| s.lines().any(|t| t == "wake-pause")),
    )
}

impl CoreCalls for GateCalls<'_> {
    fn expect_grants(&self, expected: &[Id]) -> Result<(), Refusal> {
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        let checked = super::ExactGrants::at_entry(expected, &self.header.act.under);
        if let Err(refusal) = &checked {
            // Stop the act even if the pack ignores the error or tries again.
            self.stopped.replace(Some(refusal.clone()));
        }
        let result = checked.as_ref().map(|_| ()).map_err(Clone::clone);
        self.exact_grants.set(Some(checked));
        result
    }

    // CHOICE[T14]: a pack's body reaches Memory's rules through the contract; the Gate hands it Memory's own moves over the act's own view.
    fn memory(&self) -> &dyn core_rows::memory::MemoryCalls {
        &self.header.memory
    }
    fn supersede_own_claim(
        &self,
        _view: &dyn View,
        kind: &core_rows::store::KindDecl,
        cx: &core_rows::memory::WriteContext,
        old: &RowKey,
        new: core_rows::memory::NewClaim,
    ) -> Result<(core_rows::memory::ClaimId, Batch), Refusal> {
        self.header.memory.supersede_own_claim(kind, cx, old, new)
    }
    /// Need TASK-DEL: the field comes from the CALLING pack's own `Declaration::parent_fields` for the row's kind; a
    /// kind it does not name there is deleted as `delete_own_kind` deletes it, and the pick is not read.
    fn delete_own_kind_picked(
        &self,
        view: &dyn View,
        cx: &core_rows::memory::WriteContext,
        key: &RowKey,
        pick: Option<core_pack_api::ChildPick>,
    ) -> Result<Batch, Refusal> {
        let kind = self
            .header
            .memory
            .act_view()
            .whole()
            .get(key)
            .map(|row| row.kind);
        let field = {
            let gate = self.gate.try_borrow().map_err(|_| {
                Refusal::new(
                    super::words::NESTED_TOO_DEEP,
                    "the Gate is already lent to a call of this body",
                )
            })?;
            gate.compiled
                .iter()
                .filter(|d| d.name == self.pack)
                .flat_map(|d| d.parent_fields.iter())
                .find(|(named, _)| Some(named) == kind.as_ref())
                .map(|(_, field)| field.clone())
        };
        match field {
            Some(field) => self
                .header
                .memory
                .delete_own_kind_picked(cx, key, &field, pick),
            None => {
                core_rows::memory::MemoryCalls::delete_own_kind(&self.header.memory, view, cx, key)
            }
        }
    }
    /// Need TASK-ABOUT-READ: Memory's bind over the act's own view (`ActMemory::bind_goes_with`).
    fn bind_goes_with(
        &self,
        _view: &dyn View,
        entity: &RowKey,
        rows: &[RowKey],
    ) -> Result<Batch, Refusal> {
        self.header.memory.bind_goes_with(entity, rows)
    }

    // Need G4: Run's own word for failed work of the CALLING pack that an enqueue would not ask again here.
    fn work_not_asked_again(&self, kind: &Name, key: &[u8]) -> Option<Name> {
        let gate = self.gate.try_borrow().ok()?;
        let here = core_run::Here {
            machine: core_machine::MachineId(gate.machine),
            copy: gate.copy,
            now: self.times.authority,
        };
        core_run::pack_work_not_asked_again(
            &gate.store.snapshot(),
            &here,
            core_run::pack_work_id(&self.pack, kind, key),
        )
    }
    // Need G80: the calling pack's own key at a row of its own kind, read through the act's own view and snapshot.
    fn setting_at_row(
        &self,
        key: &Name,
        kind: &Name,
        row: &RowKey,
        person: Option<core_base::fingerprint::Id>,
    ) -> Result<core_decls::setting::Value, Refusal> {
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        let machine = self
            .gate
            .try_borrow()
            .map_err(|_| {
                Refusal::new(
                    super::words::NESTED_TOO_DEEP,
                    "the Gate is already lent to a call of this body",
                )
            })?
            .machine;
        // A person's own value at a row is read by that person or for them: the fit of the core's own verb, asked
        // with the act's first caller and the one the act is for.
        let fits = |row: &core_setting::RowPlace, slot: &core_setting::SettingPlace| {
            let actor = self.chain.first().map(|h| h.id);
            let act = actor.map(|actor| core_setting::ActAt {
                place: &self.place,
                actor,
                for_whom: self.for_whom.map_or(actor, |h| h.id),
                machine,
                row: Some(row),
            });
            match act.is_some_and(|act| core_setting::slot_fits(&act, slot)) {
                true => Ok(()),
                false => Err(Refusal::new(
                    crate::core_body::part_a::words::OUTSIDE_THE_PLACE,
                    "a person's own value at a row is read by that person, or by an act made for them, at the row's own place",
                )),
            }
        };
        crate::judge::setting_at_row(
            self.header.memory.act_view(),
            machine,
            &self.pack,
            key,
            kind,
            row,
            person,
            &fits,
        )
    }

    // The packs' needs CRIT-OWNER and HEALTH-OWNER-ID: Grant's own answer on the state this act was judged on.
    fn owners(&self) -> Result<Vec<core_base::fingerprint::Id>, Refusal> {
        Ok((self.header.owners)())
    }

    fn wake_pause_current(&self, note: core_base::fingerprint::Id) -> bool {
        if !matches!(self.pack.as_str(), "talk" | "tools") {
            return false;
        }
        let view = self.header.memory.act_view();
        let key = RowKey::by_id(core_rows::memory::TABLE_ENTITY, note);
        view.get(&key).is_some()
            && current_control(
                &view.whole(),
                self.place,
                &key,
                self.header.clock_enrolled,
                &(self.header.owners)(),
            )
    }

    fn named_outcome(&self) -> Option<core_pack_api::outside::named::Outcome> {
        let key = crate::effect::IntentKey { call: self.outer, number: 0 };
        let held = key.awaited();
        let answer = self.handed.as_ref().filter(|(id, _)| *id == held);
        if self.named_taken.get() || (answer.is_none() && !self.dropped.as_ref().is_some_and(|(id, _)| *id == held)) {
            return None;
        }
        let gate = self.gate.try_borrow().ok()?;
        let outcome = gate.named_answer(key, answer.map(|(_, h)| h.answer.as_slice()))?;
        self.named_taken.set(true);
        self.walk_stopped.set(true);
        if let Some((_, handed)) = answer {
            self.read_bytes.set(self.read_bytes.get() || handed.read_bytes);
            self.read_inside.borrow_mut().push(handed.inner_read());
        }
        Some(outcome)
    }

    fn duplex_outcome(&self) -> Option<core_pack_api::outside::duplex::Outcome> {
        let key = crate::effect::IntentKey {
            call: self.outer,
            number: 0,
        };
        let held = key.awaited();
        let answer = self.handed.as_ref().filter(|(id, _)| *id == held);
        if self.named_taken.get()
            || (answer.is_none() && !self.dropped.as_ref().is_some_and(|(id, _)| *id == held))
        {
            return None;
        }
        let gate = self.gate.try_borrow().ok()?;
        let outcome = gate.duplex_answer(key, answer.map(|(_, h)| h.answer.as_slice()))?;
        self.named_taken.set(true);
        self.walk_stopped.set(true);
        if let Some((_, handed)) = answer {
            self.read_bytes
                .set(self.read_bytes.get() || handed.read_bytes);
            self.read_inside.borrow_mut().push(handed.inner_read());
        }
        Some(outcome)
    }

    fn called_by_a_body(&self) -> bool {
        matches!(self.header.act.origin, Origin::Nested { .. })
    }

    fn carry_session(&self) -> Option<core_pack_api::CarrySessionId> {
        if self.is_dispatch_seat_fill_call() {
            return self.seat_session().ok().map(|(session, ..)| session.id);
        }
        self.live_session().ok().map(|(session, _)| session.id)
    }

    // Need G34: the forward of a step of a bridge's run, for the person its session binds. The session is read in
    // the store as it stands; the inner act's own judgement reads it again in its snapshot (`carry::prove_forwarded`).
    fn forward(
        &self,
        verb: &Name,
        input: &[u8],
        narrowing: &core_pack_api::Narrowing,
    ) -> InnerCall {
        if self.is_dispatch_seat_fill_call() {
            return self.seat_forward(verb, input, narrowing);
        }
        if let Some(refusal) = self.stopped.borrow().clone() {
            return InnerCall::Refused(refusal);
        }
        // Until the answer's way back is built (run 3), a step that was handed a carried answer forwards nothing
        // more, a read or a write: no later act carries the answer's bytes on.
        if let Err(refusal) = self.no_carried_answer_held() {
            return InnerCall::Refused(refusal);
        }
        let (session, work) = match self.live_session() {
            Ok(found) => found,
            Err(refusal) => return InnerCall::Refused(refusal),
        };
        if narrowing
            .verbs
            .as_ref()
            .is_some_and(|verbs| !verbs.contains(verb))
        {
            return InnerCall::Refused(Refusal::new(
                carry::words::CARRY_NOT_THIS_TARGET,
                format!("the step narrowed its forward to verbs other than {verb}"),
            ));
        }
        let at = narrowing.place.unwrap_or(session.place);
        if !at.is_inside(&session.place) {
            return InnerCall::Refused(Refusal::new(
                carry::words::CARRY_OUTSIDE_PLACE,
                "the step names a place outside its session's place",
            ));
        }
        // A forward's id is its own (the session, this step's act, the n-th call): no call of `call_verb` and no
        // later try finds it, so a forward's answer is served to this step alone (DESIGN-READING line 9).
        let n = self.next.get();
        self.next.set(n.saturating_add(1));
        let call = CallId::of(&[
            b"gate.forward",
            &session.id.0.to_stored()[..],
            &self.outer.0.to_stored()[..],
            &n.to_le_bytes()[..],
            verb.as_str().as_bytes(),
        ]);
        let carried = crate::types::CarriedBy {
            session: session.id,
            bridge: session.bridge.clone(),
            pin: session.pin.clone(),
            step: self.outer,
            work: work.0,
        };
        // An answer, or a refusal of the target's (`inner_act` hands the Gate's word for it), is a carried answer.
        let answer = self.inner_act(
            verb,
            input.to_vec(),
            vec![session.caller],
            None,
            None,
            Some(at),
            Some((carried, call)),
        );
        if matches!(
            answer,
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) | InnerCall::Held(_)
        ) {
            self.carried_answer.set(true);
        }
        answer
    }

    fn call_as_caller(&self, verb: &Name, input: &[u8]) -> InnerCall {
        let caller = match self.program_caller(verb) {
            Ok(caller) => caller,
            Err(refusal) if refusal.word == carry::words::DIRECT_ONLY => {
                return opening::call_direct_only(self, verb, input);
            }
            Err(refusal) => return InnerCall::Refused(refusal),
        };
        let (input, at) = match self.placed(verb, input) {
            Ok(pair) => pair,
            Err(refusal) => return InnerCall::Refused(refusal),
        };
        if self.outer_program_owner.is_some()
            && !opening::is_replaying_inner(self, verb, &input)
            && self
                .gate
                .try_borrow()
                .is_ok_and(|gate| opening::has_outstanding_hold(&gate.store.snapshot(), self.outer))
        {
            return InnerCall::Refused(opening::concurrent_hold_refusal());
        }
        self.inner_act(verb, input, caller, None, None, at, None)
    }

    fn read_as_viewer(
        &self,
        verb: &Name,
        input: &[u8],
    ) -> Result<core_pack_api::ViewRead, Refusal> {
        view_read::read(self, verb, input)
    }

    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        // After a port operation the verb did not declare or a request that carried a login, the act is stopped:
        // every later call of the core by this body answers that refusal and starts nothing, whatever the body did
        // with it.
        if let Some(refusal) = self.stopped.borrow().clone() {
            return InnerCall::Refused(refusal);
        }
        if let Err(refusal) = self.no_carried_answer_held() {
            return InnerCall::Refused(refusal);
        }
        if let Some(answer) = home_reads::try_read(self, verb, input) {
            return answer;
        }
        match self.placed(verb, input) {
            Ok((input, at)) => {
                self.inner_act(verb, input, self.chain.clone(), None, None, at, None)
            }
            Err(refusal) => InnerCall::Refused(refusal),
        }
    }

    // Need G3. Each staging is one part, bounded by a Setting as the working memory it takes; the part is sealed
    // into the Store's staging on this machine at once, and only its hash and its scan stay here, with the act's sum.
    // The act's commit binds the parts its batch uses as they lie; the act's end removes those no row uses
    // (`super::go_on`). A part that holds a pattern of Secret's scan lies sealed on the disk until its act ends.
    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        self.no_carried_answer_held()?;
        use crate::tables::{LARGE_BYTES_ONE_DEFAULT, keys};
        let mut gate = self.gate.try_borrow_mut().map_err(|_| {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        let (one, act) = (
            crate::tick::number_in_force(
                &gate,
                &keys::LARGE_BYTES_ONE_MAX,
                LARGE_BYTES_ONE_DEFAULT,
            )?,
            crate::tick::bound_in_force(&gate, &keys::LARGE_BYTES_ACT_MAX)?,
        );
        // Both bounds are judged on the length alone, before a byte is hashed or copied.
        let size = bytes.len() as u64;
        if size > one {
            return Err(Refusal::new(
                super::words::LARGE_BYTES_OVER_BOUND,
                format!(
                    "{size} bytes staged at once, and the Setting {} allows {one}",
                    keys::LARGE_BYTES_ONE_MAX
                ),
            ));
        }
        let mut staged = self.staged.borrow_mut();
        let held = self.staged_sum.get();
        let hash = BlobHash::of(bytes);
        if staged.contains_key(&hash) {
            return Ok(hash);
        }
        if let Some(act) = act.filter(|act| held.saturating_add(size) > *act) {
            return Err(Refusal::new(
                super::words::LARGE_BYTES_OVER_BOUND,
                format!(
                    "{size} bytes staged after {held} in this act, and the Setting {} allows {act} for one act",
                    keys::LARGE_BYTES_ACT_MAX
                ),
            ));
        }
        let part = StagedPart::scanned(bytes);
        crate::commit::stage_blob(&mut gate, bytes)?;
        // Each open act holds what it staged (S71's second reading, HIGH): an inner act that stages and binds the same
        // bytes gives back its own hold at its end, and the outer act's hold keeps the file until the outer act ends.
        gate.staged_parts.push(hash);
        staged.insert(hash, part);
        self.staged_sum.set(held.saturating_add(size));
        Ok(hash)
    }

    // Need G3. The view the body hands in is NOT asked: a body can make a view of its own. The row is judged by
    // the narrowed view the Gate made for this act, and the bytes by the Store's own list of what that row uses.
    // The stretch is judged on the length the Store says, before a byte of it is copied for the body; what a
    // length and a stretch cost inside the Store is the Store's mark (`core_store::Store::blob_len`).
    fn read_blob(
        &self,
        _view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        // One word and one sentence for a row that is not there, a row this act's view hides, and a row that does not use these bytes.
        let none = || {
            Refusal::new(
                super::words::NO_SUCH_LARGE_BYTES,
                format!(
                    "no row of {} that this act may read uses those large bytes",
                    row.table
                ),
            )
        };
        if !(self.header.gives)(row) {
            return Err(none());
        }
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        if !gate.store.blobs_of_row(row).contains(hash) {
            return Err(none());
        }
        let len = gate.store.blob_len(hash)?.ok_or_else(none)?;
        // The stretch is judged against the length before anything is sized by it.
        if range
            .from
            .checked_add(range.len)
            .is_none_or(|end| end > len)
        {
            return Err(Refusal::new(
                super::words::RANGE_PAST_THE_END,
                format!(
                    "the stretch from {} of {} bytes ends past the end of the {len} large bytes",
                    range.from, range.len
                ),
            ));
        }
        let stretch = gate.store.blob_range(hash, range)?.ok_or_else(none)?;
        // The stretch is in the body's hands: its act keeps no answer, so that no stored row holds bytes past their erase.
        self.read_bytes.set(true);
        Ok(stretch)
    }

    fn call_port(
        &self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        match self
            .no_carried_answer_held()
            .and_then(|()| self.port_call(call, request, bound))
        {
            Ok(answer) => answer,
            Err(refusal) => PortAnswer::Refused(refusal),
        }
    }

    // Need TAG-N4 of the fan-out: the calling pack's own key at a place inside the place this act was judged at.
    fn setting_at(&self, key: &Name, place: &Place) -> Result<core_decls::setting::Value, Refusal> {
        if !self.header.memory.act_view().run_sight_admits_place(place) {
            return Err(super::run_cut::run_narrowed());
        }
        let (view, at) = self.setting_reader(place)?;
        Ok(core_setting::value_at_place(
            &view.whole(),
            &view.tables().keys,
            &self.pack,
            key,
            &self.place,
            place,
            &at,
        )?
        .value)
    }

    // Need SHARE-PERSON-KEY of the fan-out: one person's value of the calling pack's own key. The pack's own act is
    // the one whose first caller is the pack itself and that no body called: a body of another pack that calls back
    // into this pack's verb inside the pack's own job reads as an act by hand of that job's first caller.
    fn setting_of_person(
        &self,
        key: &Name,
        person: core_base::fingerprint::Id,
    ) -> Result<core_decls::setting::Value, Refusal> {
        if !self
            .header
            .memory
            .act_view()
            .run_sight_admits_place(&self.place)
        {
            return Err(super::run_cut::run_narrowed());
        }
        let (view, at) = self.setting_reader(&self.place)?;
        let reader = match self.chain.first() {
            Some(first)
                if *first == core_decls::grant::pack_holder(&self.pack)
                    && !self.called_by_a_body() =>
            {
                core_setting::PersonReader::PacksOwnAct
            }
            Some(first) => core_setting::PersonReader::ByHand {
                actor: first.id,
                for_whom: self.for_whom.map_or(first.id, |h| h.id),
            },
            None => {
                return Err(Refusal::new(
                    core_setting::words::ANOTHER_PERSONS_VALUE,
                    "an act with no proved caller reads no person's value",
                ));
            }
        };
        Ok(core_setting::value_of_person(
            &view.whole(),
            &view.tables().keys,
            &self.pack,
            key,
            person,
            reader,
            &at,
        )?
        .value)
    }

    // Needs AV-3, C-4 and OPS-MARK-READ of the fan-out: the value with the signed acts that set it, each named from
    // the vault's log of acts (its moment, and the person its frame names, else the person its key speaks for), and
    // the key's mark. An act whose person People cannot name is left out.
    fn setting_origin(&self, key: &Name) -> Result<core_pack_api::SettingOrigin, Refusal> {
        let (view, at) = self.setting_reader(&self.place)?;
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        let origin = core_setting::value_with_origin(
            &view.whole(),
            &gate.folded.setting,
            &view.tables().keys,
            &self.pack,
            key,
            &at,
            gate.folded.rooted,
        )?;
        let named = |act: &core_base::fingerprint::Id| {
            let signed = core_vault::log::act(&view.whole(), &core_vault::ActId(*act))?;
            let who = signed.body.actor.or_else(|| {
                gate.folded
                    .people
                    .person_of_key(&signed.body.signer)
                    .map(Into::into)
            })?;
            Some(core_pack_api::SigningAct {
                act: *act,
                at: signed.body.at,
                who: Holder::person(who),
            })
        };
        Ok(core_pack_api::SettingOrigin {
            value: origin.in_force.value,
            mark: origin.mark,
            acts: origin.acts.iter().filter_map(named).collect(),
        })
    }

    // Need MR-8 of the fan-out: the fill this act already started, read and never started.
    fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
        self.fill_outcome_read(call)
            .unwrap_or_else(|refusal| Some(PortAnswer::Refused(refusal)))
    }

    fn inner_outcome(&self, verb: &Name, input: &[u8]) -> Option<InnerCall> {
        self.inner_outcome_read(verb, input)
            .unwrap_or_else(|refusal| Some(InnerCall::Refused(refusal)))
    }

    // Needs HEALTH-RANDOM and ESIGN-LINK: the n-th draw of the act's seed, for this pack.
    fn act_random(&self) -> Result<[u8; 32], Refusal> {
        let (seed, next) = &self.random;
        let n = next.get();
        next.set(n.saturating_add(1));
        Ok(*core_base::fingerprint::Id::of(
            super::PURPOSE_ACT_RANDOM,
            &[seed, self.pack.as_str().as_bytes(), &n.to_le_bytes()],
        )
        .as_bytes())
    }

    // Need RANK-N2: measured on the host's steady clock since the body was handed its act, rounded down to whole
    // milliseconds: a finer grain would let a body time a read or an inner call.
    fn act_spent_micros(&self) -> Result<u64, Refusal> {
        let now = self
            .gate
            .try_borrow()
            .ok()
            .and_then(|gate| gate.ports.steady_micros());
        match (self.started, now) {
            (Some(started), Some(now)) => Ok(now.saturating_sub(started) / 1_000 * 1_000),
            _ => Err(Refusal::new(
                core_pack_api::words::NO_ACT_TIME,
                "the host handed this vault no steady clock, so the time of an act is not measured",
            )),
        }
    }

    // Need CORR-MADE-WITH: the row through the act's OWN view (asking serves it), the receipt through the Gate's.
    fn made_with_of_version(
        &self,
        _view: &dyn View,
        row: &RowKey,
        version: core_base::fingerprint::Id,
    ) -> Option<core_rows::act::MadeWith> {
        if self.stopped.borrow().is_some() {
            return None;
        }
        let shown = self
            .header
            .memory
            .act_view()
            .get(row)
            .filter(|shown| shown.version() == version)?;
        let gate = self.gate.try_borrow().ok()?;
        model_reads::made_with_of_receipt(&gate.store.snapshot(), shown.stamp.basis)
    }

    fn turn_making_model(&self, row: &RowKey) -> Option<String> {
        use core_rows::conversation::{PORT_CONVERSATION_KEEPER, TABLE_TURN};

        if row.table != TABLE_TURN || self.stopped.borrow().is_some() {
            return None;
        }
        let gate = self.gate.try_borrow().ok()?;
        if !gate
            .tables
            .keeper_of(&PORT_CONVERSATION_KEEPER)
            .is_some_and(|pin| pin.name == self.pack)
        {
            return None;
        }
        let view = self.header.memory.act_view();
        let stored = view.get(row)?;
        if stored.kind != TABLE_TURN {
            return None;
        }
        model_reads::made_with_of_receipt(&view.whole(), stored.stamp.basis)
            .map(|m| m.answered.unwrap_or(m.model))
    }

    fn room_has_member(
        &self,
        room: core_base::fingerprint::Id,
        person: core_base::fingerprint::Id,
    ) -> bool {
        self.check_room_member(room, person).unwrap_or(false)
    }

    fn person_has_own_power(&self, person: core_base::fingerprint::Id, power: &Name) -> bool {
        self.check_person_own_power(person, power).unwrap_or(false)
    }

    // Need PERSONA-N5-RECEIPT-READ: judged on the act's proved actor, the packs the Gate proved and the folded state it holds, never on the input.
    fn models_of_persons_acts(
        &self,
        person: core_base::fingerprint::Id,
        after: Option<(core_rows::scope::Moment, core_base::fingerprint::Id)>,
    ) -> Result<Vec<core_pack_api::ModelOfAct>, Refusal> {
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        model_reads::may_read_models_of(
            &gate.folded,
            &self.header.act.actor,
            &self.pack,
            self.calling.as_ref(),
            person,
            self.place,
        )?;
        Ok(model_reads::models_of_acts(
            &gate.store.snapshot(),
            person,
            after,
        ))
    }

    // Need MR-SAID-DROP: Secret's scan as the Gate runs it on a put (`first_secret_pattern_of_put`), with the pattern
    // the vault's Setting allows; the Gate scans the act's puts again at its end.
    fn first_secret_pattern(&self, content: &[u8]) -> Result<Option<Name>, Refusal> {
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        let allowed = core_secret::scan::allowed_pattern_in_force(
            crate::tables::value_at_vault(
                &gate.store.snapshot(),
                &gate.tables.keys,
                &core_secret::scan::KEY_SCAN_ALLOWS_PATTERN,
            )
            .as_ref(),
        );
        Ok(core_secret::scan::first_pattern_in_stored(
            content,
            allowed.as_ref(),
        ))
    }

    // Need TASKS-CALLER-PACK: proved by the Gate's own call (`FromOuter::by_pack`), never by the input.
    fn calling_pack(&self) -> Option<Name> {
        self.calling.clone()
    }

    // Need CRIT-RUN-ACTOR: read by the Gate from the work's queued row, never from the input.
    fn run_of_act(&self) -> Option<core_pack_api::ActRun> {
        self.run.clone()
    }

    fn agent_run(&self) -> Option<core_pack_api::body::AgentRun> {
        self.agent_run.clone()
    }

    fn fork_context(&self, child: core_base::fingerprint::Id) -> Result<Option<Vec<u8>>, Refusal> {
        self.recorded_fork(child)
    }

    fn child_layout(&self) -> Result<Option<core_pack_api::body::ChildLayout>, Refusal> {
        self.board_seed()
    }

    fn person_is_live_agent(&self, agent: core_base::fingerprint::Id) -> bool {
        self.check_live_agent(agent).unwrap_or(false)
    }

    fn owner_access(&self) -> core_decls::grant::OwnerAccess {
        if self.stopped.borrow().is_some() {
            return core_decls::grant::OwnerAccess::Closed;
        }
        self.owner_access.check()
    }

    fn deny_opening(&self, family: Refusal) -> Refusal {
        if self.stopped.borrow().is_some() {
            return family;
        }
        super::deny_opening(family)
    }

    fn version_made_by_owner_access(
        &self,
        _view: &dyn View,
        row: &RowKey,
        version: core_base::fingerprint::Id,
    ) -> bool {
        if self.stopped.borrow().is_some() {
            return false;
        }
        let Some(shown) = self
            .header
            .memory
            .act_view()
            .get(row)
            .filter(|shown| shown.version() == version)
        else {
            return false;
        };
        let Ok(gate) = self.gate.try_borrow() else {
            return false;
        };
        let Some(receipt) = gate
            .store
            .snapshot()
            .get(&crate::commit::receipt_key(&crate::types::ReceiptId(
                shown.stamp.basis,
            )))
            .and_then(|head| head.read_in_form::<crate::types::Receipt>().ok())
        else {
            return false;
        };
        super::owner_access::receipt_head_made_by_owner_access(
            &gate.tables.keys,
            &gate.folded.grant,
            &receipt,
        )
    }

    fn take_waiting_outer_verb(
        &self,
        cx: &core_pack_api::ActContext,
        verb: &Name,
        args: &[u8],
    ) -> Option<Name> {
        if self.stopped.borrow().is_some() {
            return None;
        }
        let matched = self.waiting_inner.borrow_mut().take_if(|w| {
            w.act == cx.act
                && w.actor == cx.actor
                && w.for_whom == cx.for_whom
                && w.place == cx.place
                && w.verb == *verb
                && w.args.as_slice() == args
        })?;
        self.bound
            .borrow_mut()
            .insert(matched.row_key, matched.row_version);
        *self.waiting_outer_view.borrow_mut() = matched.outer_view;
        Some(matched.outer_verb)
    }

    fn waiting_outer_reads_record(&self, key: &RowKey) -> bool {
        if self.stopped.borrow().is_some() {
            return false;
        }
        let view = self.waiting_outer_view.borrow();
        let Some(outer) = view.as_ref() else {
            return false;
        };
        let memory = outer.memory();
        if outer.get(key).is_some() {
            core_rows::memory::MemoryCalls::read_row(&memory, outer, key).is_some()
        } else {
            core_rows::memory::MemoryCalls::read_archived_row(&memory, outer, key).is_some()
        }
    }
}

impl GateCalls<'_> {
    fn program_caller(&self, verb: &Name) -> Result<InnerCaller, Refusal> {
        let holders = self.caller_program.ok_or_else(|| {
            Refusal::new(
                core_pack_api::words::NOT_CALLER_PROGRAM_VERB,
                "this act does not run a caller's program",
            )
        })?;
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        self.no_carried_answer_held()?;
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call",
            )
        })?;
        if gate
            .tables
            .verbs
            .get(verb)
            .is_some_and(|entry| entry.direct_only_in_program)
        {
            return Err(Refusal::new(
                carry::words::DIRECT_ONLY,
                format!("call {verb} yourself, not through {}", self.pack),
            ));
        }
        Ok(InnerCaller::Program(holders.to_vec()))
    }

    /// Need G34: the live session of the run this act is a try of; a step of no run forwards nothing.
    fn live_session(&self) -> Result<(carry::CarrySession, core_run::WorkId), Refusal> {
        let Origin::Work { work, .. } = &self.header.act.origin else {
            return Err(Refusal::new(
                carry::words::NOT_A_CARRY_ENTRY,
                "only a step of a bridge's run forwards",
            ));
        };
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        let work = core_run::WorkId(*work);
        carry::live_session_in(&gate.store.snapshot(), &gate.tables.pins, work)
            .map(|session| (session, work))
    }
    /// The packs' need CHAN-R5: the row an operation inside is bound to when the body hands an envelope, read
    /// through this act's OWN view (a row the act is not shown binds nothing and answers as a row that is gone).
    /// Only the envelope's row and revision are read here: its recipients, account and attachments say nothing for
    /// a fill inside the vault. A fill that is held keeps the pair (`Origin::Nested::bound`).
    fn bound_row(
        &self,
        bound: Option<&BoundEnvelope>,
    ) -> Result<Option<(RowKey, core_base::fingerprint::Id)>, Refusal> {
        let Some(envelope) = bound else {
            return Ok(None);
        };
        match super::held::stands_at(
            self.header.memory.act_view(),
            &envelope.row,
            &envelope.revision,
        ) {
            true => Ok(Some((envelope.row.clone(), envelope.revision))),
            false => Err(bound_row_changed()),
        }
    }

    fn local_tool(
        &self,
        gate: &Gate,
        call: &PortCall,
    ) -> Result<std::sync::Arc<dyn crate::host::LocalPort>, Refusal> {
        if call.filler.is_some() || call.at.is_some() {
            return Err(Refusal::new(
                crate::words::NOT_AVAILABLE_HERE,
                format!(
                    "the host fills {} locally: name no filler or place",
                    call.port
                ),
            ));
        }
        self.route_through(gate, &call.port, None)?;
        gate.ports.local.get(&call.port).cloned().ok_or_else(|| {
            Refusal::new(
                crate::words::NOT_AVAILABLE_HERE,
                format!("this host does not fill the local port {}", call.port),
            )
        })
    }

    fn check_port_line(&self, call: &PortCall) -> Result<(), Refusal> {
        // The act was stopped by an earlier call of this body (an operation its verb did not declare, or a request
        // that carried a login): nothing more.
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        // The verb lists the port operations its body may call; a call beyond the list is stopped with a word that
        // names the missing line, and the act ends with it whatever the body does with the refusal.
        // TRIAL[gate-T12-undeclared-ask]: the builders' paragraph also opens one ask for the missing line; no ask is opened here.
        if !self.header.declared.contains(&call.line()) {
            let refusal = Refusal::new(
                crate::effect::words::OPERATION_NOT_DECLARED,
                format!(
                    "the verb {} called the operation {} of the port {}, and its declaration lists no such port operation: the missing line is `ports: {} {}`",
                    self.header.act.verb, call.operation, call.port, call.port, call.operation
                ),
            );
            self.stopped
                .borrow_mut()
                .get_or_insert_with(|| refusal.clone());
            return Err(refusal);
        }
        Ok(())
    }

    /// Card T12, "What a port call answers": by the reach the operation declares.
    fn port_call(
        &self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> Result<PortAnswer, Refusal> {
        self.check_port_line(call)?;
        if self.walk_stopped.get() {
            return Err(crate::meter::conflict());
        }
        let key = crate::effect::IntentKey { call: self.outer, number: 0 };
        if (self.handed.as_ref().is_some_and(|(h, _)| *h == key.awaited())
            || self.dropped.as_ref().is_some_and(|(h, _)| *h == key.awaited()))
            && self.gate.try_borrow().is_ok_and(|g| g.has_named_attempt(key))
        {
            // A named reply belongs to named_outcome, not another port slot.
            return Err(crate::meter::conflict());
        }
        // Every call of a declared operation takes its number here, whether or not it is refused below: a call
        // refused at the door (its filler off, not a filler, none named) must not move the numbers of the calls
        // after it between two runs of one body, or a fill that landed would be done again under a new number.
        let slot = self.fill_slot(&call.line(), request);
        let lent = || {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        };
        let reach = {
            let gate = self.gate.try_borrow().map_err(|_| lent())?;
            let Some(port) = gate.tables.ports.get(&call.port) else {
                return Err(Refusal::new(
                    crate::words::NOT_AVAILABLE_HERE,
                    format!(
                        "no port {} is declared in the tables of this call",
                        call.port
                    ),
                ));
            };
            // A port that lists no operations is called whole, inside the vault.
            let operation = port.operation(&call.operation);
            let reach = operation.map_or(Reach::Inside, |o| o.reach);
            if reach == Reach::Inside && call.port == core_pack_api::runner::PORT {
                // Need G23: the Gate fills the runner port itself, with the host's local runner.
                drop(gate);
                let mut gate = self.gate.try_borrow_mut().map_err(|_| lent())?;
                return self.runner_call(&mut gate, call, slot, request);
            }
            if operation.is_some_and(|op| op.is_host_filled()) {
                let tool = self.local_tool(&gate, call)?;
                drop(gate);
                let answer = tool.call(&call.operation, request);
                return Ok(answer.map_or_else(PortAnswer::Refused, PortAnswer::Answered));
            }
            if reach == Reach::Inside {
                // Need G1: the one pack the call names fills it.
                let (filler, entry) = self.filler_entry(&gate, call)?;
                let at = call
                    .at
                    .map(|place| self.place_named(&gate, place))
                    .transpose()?;
                drop(gate);
                return Ok(self.fill(
                    call,
                    slot,
                    filler,
                    &entry,
                    request,
                    self.bound_row(bound)?,
                    at,
                ));
            }
            if let Some(filler) = &call.filler {
                return Err(Refusal::new(
                    crate::words::NOT_AVAILABLE_HERE,
                    format!(
                        "the operation {} of the port {} leaves the vault: a host fills it, and the call names the pack {filler} as its filler",
                        call.operation, call.port
                    ),
                ));
            }
            // GA-10: on a copy that has not joined, nothing leaves.
            // TRIAL[gate-T12-read-on-a-copy]: the card holds a read outside on such a copy "like a queued send"; built: refused with the word, as a send is.
            if !gate.copy.joined {
                return Err(Refusal::new(
                    crate::words::COPY_NOT_JOINED,
                    format!(
                        "this copy has not joined a live machine, so nothing leaves through {}",
                        call.port
                    ),
                ));
            }
            if !gate.ports.outside.contains_key(&call.port) {
                return Err(Refusal::new(
                    crate::words::NOT_AVAILABLE_HERE,
                    format!(
                        "no port {} through which a request leaves is filled on this machine",
                        call.port
                    ),
                ));
            }
            self.route_through(&gate, &call.port, None)?;
            // Before it is journalled or sent: the request carries no login of its own. This refusal tells a body
            // whether bytes it chose are a value the keystore knows, so the act is stopped as for an undeclared
            // operation: it ends with the word and its receipt, whatever the body does with the refusal.
            if let Err(refusal) = crate::effect::clean_request(&gate, request) {
                self.stopped
                    .borrow_mut()
                    .get_or_insert_with(|| refusal.clone());
                return Err(refusal);
            }
            if reach == Reach::EffectOutside {
                // Before it is journalled: the request is one a row of the pack's own declared requests covers.
                crate::effect::RequestFrame::read(request).map_or(Ok(()), |frame| {
                    crate::effect::declared(
                        &gate.tables,
                        &gate.store.snapshot(),
                        &self.header.act.verb,
                        &frame,
                    )
                })?;
                let mut outside = self.outside.borrow_mut();
                let number = outside.len() as u32;
                if core_pack_api::outside::duplex::Frame::has_tag(request) {
                    crate::effect::broker::named::validate_duplex_frame(request)?;
                    if number != 0 || !operation.is_some_and(|op| op.is_awaited_send()) {
                        return Err(crate::meter::conflict());
                    }
                    self.walk_stopped.set(true);
                } else if core_pack_api::outside::named::Frame::read(request).is_ok() {
                    if number != 0 || !operation.is_some_and(|op| op.is_awaited_send()) {
                        return Err(crate::meter::conflict());
                    }
                    self.walk_stopped.set(true);
                }
                // MW-1 run 2: the act run again after its awaited send's outcome was recorded. The same call answers
                // with the far side's answer handed over (`waiting::send_decided`), or is refused with the word the
                // send ended with; nothing is journalled or sent again.
                // TRIAL[mw1-one-awaited]: one awaited send per run of a body: a second awaited call after the answer takes the same number, and is handed the same answer.
                if operation.is_some_and(|o| o.is_awaited_send()) {
                    let key = crate::effect::IntentKey {
                        call: self.outer,
                        number: u16::try_from(number).map_err(|_| {
                            Refusal::new(
                                crate::effect::words::TOO_MANY_REQUESTS,
                                "one act makes at most 65,535 outside requests",
                            )
                        })?,
                    };
                    let held = HeldId(key.awaited().0);
                    if let Some((_, handed)) =
                        self.handed.as_ref().filter(|(waited, _)| *waited == held)
                    {
                        return Ok(PortAnswer::Answered(handed.answer.clone()));
                    }
                    if let Some((_, refusal)) =
                        self.dropped.as_ref().filter(|(waited, _)| *waited == held)
                    {
                        return Err(refusal.clone());
                    }
                }
                outside.push(OutsideRequest {
                    port: call.port.clone(),
                    request: request.to_vec(),
                    operation: Some(call.operation.clone()),
                    safe_to_repeat: operation.map(|o| o.safe_to_repeat),
                    bound: bound.cloned(),
                    look_up: operation.map(|o| o.look_up),
                    never_sent_again: never_sent_again(&gate, &self.pack, call)
                        || operation.is_some_and(|o| o.is_awaited_send()),
                    until: call.until,
                });
                // MW-1: an awaited send is journalled the same way; the body is told to wait on it, and the commit
                // that keeps its act waiting journals it (`waiting::keep`).
                if operation.is_some_and(|o| o.is_awaited_send()) {
                    let key = crate::effect::IntentKey {
                        call: self.outer,
                        number: number as u16,
                    };
                    return Ok(PortAnswer::Held(core_pack_api::HeldAct(key.awaited().0)));
                }
                return Ok(PortAnswer::Journalled(RequestKey {
                    act: self.outer.0,
                    number,
                }));
            }
            reach
        };
        debug_assert_eq!(reach, Reach::ReadOutside);
        let number = self.reads.get();
        self.reads.set(number.saturating_add(1));
        let mut gate = self.gate.try_borrow_mut().map_err(|_| lent())?;
        let (carried, marked) = (
            self.header
                .route
                .clone()
                .map(|route| Carried::of(route, &(self.header.shown)())),
            never_sent_again(&gate, &self.pack, call),
        );
        let read = self.read_so_far(&gate);
        let of_the_act = crate::effect::OfItsAct {
            carried: carried.as_ref(),
            hold: self.header.hold,
            read: &read,
            act_request: Some(self.outer_request),
            pricing: self.header.pricing.as_ref(),
        };
        let read = crate::effect::read_outside_of_act(
            &mut gate,
            &self.header.act,
            of_the_act,
            call,
            number,
            request,
            marked,
            self.times,
        )?;
        self.paid_read.set(self.paid_read.get() || read.paid);
        let answer = if read.paid {
            let allowed = crate::call::pattern_scan_allows(&gate.read_state(self.times));
            crate::effect::scrub_paid_read_answer(read.answer, allowed.as_ref())
        } else {
            read.answer
        };
        Ok(PortAnswer::Answered(answer))
    }
}
