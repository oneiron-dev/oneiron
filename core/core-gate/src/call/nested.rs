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

use super::{FromOuter, NestedOutcome, held, run_cut, run_nested_boxed, words};
use crate::Gate;
use crate::effect::{Carried, OutsideRequest};
use crate::judge::FirstProof;
use crate::types::{ActHeader, CallAnswer, CallId, CallReq, HeldId, Origin, Times};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_gate_read::carry;
use core_pack_api::{
    ActInput, BoundEnvelope, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall, Reach,
    RequestKey, VerbMark,
};
use core_rows::scope::Place;
use core_rows::store::{Batch, BlobHash, ByteRange, Expected, RowKey, View};
use core_scope::audience::Shown;
use core_scope::route::Route;
use std::cell::{Cell, RefCell};

use super::Authority;
use super::read_handle::Worker;
use crate::types::ReadState;

pub(crate) trait CallSource: Authority + Sized {
    fn state(&self, times: Times) -> ReadState;
    fn snapshot(&self) -> core_store::Snapshot;
    fn row_uses(&self, row: &RowKey, hash: &BlobHash) -> bool;
    fn blobs(&self) -> &core_store::Store;
    fn tables(&self) -> &core_pack::Tables;
    fn folded(&self) -> &crate::folded::Folded;
    fn compiled(&self) -> &[core_pack_api::Declaration];
    fn steady_micros(&self) -> Option<u64>;
    fn step_clock(&self) -> Option<core_rows::time::StepClock>;
    fn stopped_walk(&self, key: crate::effect::IntentKey, held: &HeldId) -> bool;
    fn viewer(
        calls: &GateCalls<'_, Self>,
        verb: &Name,
        input: Vec<u8>,
        caller: InnerCaller,
        at: Option<Place>,
    ) -> InnerCall;
}

impl CallSource for Gate {
    fn state(&self, times: Times) -> ReadState {
        self.read_state(times)
    }
    fn row_uses(&self, row: &RowKey, hash: &BlobHash) -> bool {
        self.store.blobs_of_row(row).contains(hash)
    }
    fn blobs(&self) -> &core_store::Store {
        &self.store
    }
    fn snapshot(&self) -> core_store::Snapshot {
        self.store.snapshot()
    }
    fn tables(&self) -> &core_pack::Tables {
        &self.tables
    }
    fn folded(&self) -> &crate::folded::Folded {
        &self.folded
    }
    fn compiled(&self) -> &[core_pack_api::Declaration] {
        &self.compiled
    }
    fn steady_micros(&self) -> Option<u64> {
        self.ports.steady_micros()
    }
    fn step_clock(&self) -> Option<core_rows::time::StepClock> {
        self.ports.step_clock()
    }
    fn stopped_walk(&self, key: crate::effect::IntentKey, held: &HeldId) -> bool {
        self.attempt_stops_walk(key) || super::held::is_policy_stopped(&self.store.snapshot(), held)
    }
    fn viewer(
        calls: &GateCalls<'_, Self>,
        verb: &Name,
        input: Vec<u8>,
        caller: InnerCaller,
        at: Option<Place>,
    ) -> InnerCall {
        calls.inner_act_for_view_read(verb, input, caller, at)
    }
}

impl CallSource for Worker<'_> {
    fn state(&self, _: Times) -> ReadState {
        self.read.clone()
    }
    fn row_uses(&self, row: &RowKey, hash: &BlobHash) -> bool {
        self.read.snapshot.blobs_of_row(row).contains(hash)
    }
    fn blobs(&self) -> &core_store::Store {
        self.blobs
    }
    fn snapshot(&self) -> core_store::Snapshot {
        self.read.snapshot.clone()
    }
    fn tables(&self) -> &core_pack::Tables {
        &self.read.tables
    }
    fn folded(&self) -> &crate::folded::Folded {
        &self.read.folded
    }
    fn compiled(&self) -> &[core_pack_api::Declaration] {
        Worker::compiled(self)
    }
    fn steady_micros(&self) -> Option<u64> {
        self.clock().map(|now| now())
    }
    fn step_clock(&self) -> Option<core_rows::time::StepClock> {
        self.clock()
    }
    fn stopped_walk(&self, _: crate::effect::IntentKey, _: &HeldId) -> bool {
        false
    }
    fn viewer(
        calls: &GateCalls<'_, Self>,
        verb: &Name,
        input: Vec<u8>,
        caller: InnerCaller,
        at: Option<Place>,
    ) -> InnerCall {
        calls.inner_read(verb, input, caller, at, true)
    }
}

mod board_seed;
pub(crate) mod bound_place;
mod calls_act;
mod calls_agent;
mod calls_blobs;
mod calls_caller;
mod calls_carry;
mod calls_evidence;
mod calls_fork;
mod calls_grants;
mod calls_memory;
mod calls_models;
mod calls_named;
mod calls_ports;
mod calls_producer;
mod calls_scan;
mod calls_settings;
mod calls_talk;
mod calls_verbs;
mod calls_view;
mod calls_window;
mod calls_work;
mod fork_context;
mod gate_facts;
mod inner_act;
mod model_reads;
pub(crate) mod opening;
pub(crate) mod runner;
pub(super) mod sandboxed;
mod seat;
mod text;
pub(crate) mod view_read;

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

/// One part a body staged: what Secret's scan found in it while its bytes were in hand, or
/// ephemeral in-memory bytes for a read-only act that cannot bind a blob to a stored row.
#[derive(Clone, Debug)]
pub(crate) struct StagedPart {
    /// The first pattern of Secret's scan in the part, and the first other than that one: with them the scan's
    /// answer for any one allowed pattern is known without the bytes ([`StagedPart::pattern_other_than`]).
    found: (Option<Name>, Option<Name>),
    /// Present only for a read-only act's ephemeral staging (e.g., `codemode.view` guest code),
    /// kept in memory for the act's life and never written to disk or bound via `UseBlob`.
    ephemeral: Option<Vec<u8>>,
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
            ephemeral: None,
        }
    }

    fn ephemeral(bytes: Vec<u8>) -> StagedPart {
        StagedPart {
            found: (None, None),
            ephemeral: Some(bytes),
        }
    }

    pub(crate) fn ephemeral_bytes(&self) -> Option<&[u8]> {
        self.ephemeral.as_deref()
    }

    pub(crate) fn on_disk(&self) -> bool {
        self.ephemeral.is_none()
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
    /// of an outcome or change, or a fill or plain nested call inside one): a fill or plain nested call it starts
    /// is judged by the same rule, on the called verb.
    pub own_work: bool,
    /// True only when this act is an `Origin::Outcome { .. }` callback or a non-forwarded chain
    /// call nested inside one.
    pub in_outcome: bool,
    /// Who a fill started by this body asks again, and for what (`types::OnTheWay`).
    pub on_the_way: crate::types::OnTheWay,
    /// The act's audience and what it carried from further out, as ids: an inner act it starts keeps them (`Origin::Nested::audience`).
    pub audience: Vec<core_pack_api::Audience>,
    /// Deduplicated Gate-proved destination places from enclosing frames (`shows_to != Caller`),
    /// propagated in-memory so viewer-read disclosure resolves proved Owner presence live without
    /// altering `Origin::Nested` or `FrozenOrigin`.
    pub proved_destination_places: Vec<Place>,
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
    /// Whether the calling pack holds a live `people.read` Grant at this act's judged place
    /// (including `packs_grants_count` and pause checks), gating `person_is_in`, `companion_of`,
    /// and `is_companion_of_for_whom`.
    pub pack_holds_people_read: Box<dyn Fn() -> bool + 'g>,
    /// The declared file pack's reader rules and read power, for the act's holders and this
    /// pack. Every admitted read is served into the act's own view.
    pub artifact_file_place: Box<dyn Fn(core_base::fingerprint::Id, u64) -> Option<Place> + 'g>,
    /// Whether the meet of this act's live holder readers and audience readers overlaps `place`
    /// (`judge::effective_readers_cover_place`).
    pub readers_cover_place: Box<dyn Fn(&Place) -> bool + 'g>,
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
/// Gate-proved armer and pinned program row for a firing of a `runs_armers_program` job.
#[derive(Clone, Debug)]
pub(crate) struct ArmersProgram {
    pub(crate) job: Name,
    pub(crate) armer: Id,
    pub(crate) program: RowKey,
    pub(crate) started_at: Option<core_rows::scope::Moment>,
}

pub(crate) enum InnerCaller {
    Chain(Vec<Holder>, Option<Id>),
    Program(Vec<Holder>),
    /// A firing of a `runs_armers_program` job invoking `codemode.execute` strictly as the armer.
    ArmersProgram(Holder),
}

impl InnerCaller {
    fn with_proof(self, first: FirstProof) -> (Vec<Holder>, FirstProof) {
        match self {
            Self::Chain(chain, _) => (chain, first),
            Self::Program(holders) => (
                holders,
                FirstProof {
                    owner_grade: false,
                    sign_in_alone: first.sign_in_alone,
                },
            ),
            Self::ArmersProgram(armer) => (
                vec![armer],
                FirstProof {
                    owner_grade: false,
                    sign_in_alone: false,
                },
            ),
        }
    }
}

impl From<Vec<Holder>> for InnerCaller {
    fn from(chain: Vec<Holder>) -> Self {
        Self::Chain(chain, None)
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
pub(crate) struct GateCalls<'g, G = Gate> {
    gate: RefCell<&'g mut G>,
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
    /// Deterministic per-body ordinal stamped onto every nested act (`Origin::Nested::ordinal`).
    call_ordinal: Cell<u32>,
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
    header: Box<PortFacts<'g>>,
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
    /// The deadline the act's frame carries, which the body's reads of Memory end by from where it asks
    /// (`CoreCalls::reads_end_by`).
    deadline_ms: Option<u64>,
    /// Need TASKS-CALLER-PACK: the pack whose body called this act (`FromOuter::by_pack`).
    calling: Option<Name>,
    /// The pack this act serves when it is a fill of a port (`Origin::Nested { fills: Some(fill), .. }`).
    fill_for_pack: Option<Name>,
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
    /// Single chosen Grant basis decided before execution (read-only fact).
    grant_basis: core_decls::grant::GrantBasis,
    /// One-shot durable `gate.waiting` proof for a resumed held inner act of the same pack.
    waiting_inner: RefCell<Option<WaitingInner>>,
    /// The waiting outer act's live narrowed view, unlocked only after `take_waiting_outer_verb`.
    waiting_outer_view: RefCell<Option<crate::view::NarrowedView>>,
    /// Row gate-run-session-lanes: the run this act belongs to (`session::run_of`), handed to the
    /// acts its body starts (`FromOuter::scope`).
    scope: Option<super::session::RunScope>,
    /// Active run-cut reference carried from Gate-only context to nested calls, fills, and runner.
    pub(super) run_cut: Option<super::run_cut::RunCutRef>,
    /// Admissible contributors accumulated on this run cut and propagated into nested calls.
    contributors: RefCell<super::run_cut::ContributorLedger>,
    /// Frozen narrowed-run / run-proposal binding propagated in-memory to nested calls of a single
    /// resumed approval (never granted to a fresh `forward`).
    pub(super) frozen_run_bound: Option<super::run_proposal::RunBoundMeta>,
    /// Active plain carry work id (for `agent_run` on plain Run carry sessions).
    plain_carry_work: Option<core_run::WorkId>,
    /// Gate-proved active agent run exposed by `CoreCalls::agent_run`.
    agent_run: Option<core_pack_api::body::AgentRun>,
    /// Trusted Gate-only provenance when this outer act is a direct sole-Owner caller program.
    outer_program_owner: Option<opening::OuterProgramOwner>,
    /// True for an act that was asked about and goes on because its ask was answered (`Flight::resumed`).
    settled: bool,
    /// Person ids who answered the Check-in ask that settled this resumed act (`Settlement::by`).
    settled_by: Vec<core_base::fingerprint::Id>,
    /// Write-side producer observations recorded via `CoreCalls::note_run_fact` during this run.
    run_facts: RefCell<Vec<core_pack_api::run_evidence::ProducerFact>>,
    /// Need ROOM-N3 (Design 12:33 + 14:01): kept rows handed to this hearing entry's stretch,
    /// propagated one hop to direct nested calls (`scope.read_roster`, `dispatch.wake`). `None`
    /// for every non-hearing act.
    pub(super) heard_rows: Option<std::sync::Arc<Vec<core_gate_read::types::HeardRow>>>,
    /// Gate-proved armer and pinned program for a `runs_armers_program` firing; `None` for every
    /// other act.
    armers_program: Option<ArmersProgram>,
    /// Unkept `codemode.execute` answer carried over a wait for a resumed `runs_armers_program` firing.
    program_answer_handed: Option<(CallId, super::waiting::Handed)>,
    /// Unkept `codemode.execute` answer produced in this run of a `runs_armers_program` firing.
    program_answer_made: RefCell<Option<(CallId, super::waiting::Handed)>>,
    /// Marks the live execution span of a pack body for forwarded run-cut provenance.
    _cut_body_scope: super::run_cut::PackBodyScope,
    /// Active call-stack scope carrying this body's accumulated contributors into nested calls and `open_cut`.
    _contributor_scope: super::run_cut::ContributorCallScope,
}

pub(super) struct PreparedNested {
    pub(super) req: CallReq,
    pub(super) origin: Origin,
    pub(super) of_first: FirstProof,
    pub(super) from_outer: super::FromOuter,
}

impl<'g, G: CallSource> GateCalls<'g, G> {
    #[inline(never)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        gate: &'g mut G,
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
        header: Box<PortFacts<'g>>,
    ) -> Box<Self> {
        let started = gate.steady_micros();
        let this_pack = crate::judge::pack_holder(&pack);
        let caller_program = (runs_caller_program && !holders.is_empty() && holders != [this_pack])
            .then_some(holders);
        // Ordinary calls also meet this pack's Grant. Never remove a holder already on the way.
        let mut chain = holders.to_vec();
        if !chain.contains(&this_pack) {
            chain.push(this_pack);
        }
        Box::new(GateCalls {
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
            call_ordinal: Cell::new(0),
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
            deadline_ms: None,
            calling: None,
            fill_for_pack: None,
            run: None,
            work_of_try: None,
            made_with: None,
            carried_answer: Cell::new(false),
            blind_submitted: Cell::new(false),
            grant_basis: core_decls::grant::GrantBasis::None,
            waiting_inner: RefCell::new(None),
            waiting_outer_view: RefCell::new(None),
            scope: None,
            run_cut: None,
            contributors: RefCell::new(super::run_cut::active_contributors_snapshot()),
            frozen_run_bound: None,
            plain_carry_work: None,
            agent_run: None,
            outer_program_owner: None,
            settled: false,
            settled_by: Vec::new(),
            run_facts: RefCell::new(Vec::new()),
            heard_rows: None,
            armers_program: None,
            program_answer_handed: None,
            program_answer_made: RefCell::new(None),
            _cut_body_scope: super::run_cut::PackBodyScope::enter(outer),
            _contributor_scope: super::run_cut::ContributorCallScope::enter(
                super::run_cut::active_contributors_snapshot(),
            ),
        })
    }

    pub(crate) fn with_armers_program(
        &mut self,
        armers_program: Option<ArmersProgram>,
        program_answer_handed: Option<(CallId, super::waiting::Handed)>,
    ) -> &mut Self {
        self.armers_program = armers_program;
        self.program_answer_handed = program_answer_handed;
        self
    }

    pub(crate) fn take_program_answer(&self) -> Option<(CallId, super::waiting::Handed)> {
        self.program_answer_made
            .borrow_mut()
            .take()
            .or_else(|| self.program_answer_handed.clone())
    }

    calls_view::gate_viewer_disclosure_helpers!();
    calls_settings::gate_open_point_setting_helpers!();

    /// Need ROOM-N3 (Design 12:33 + 14:01): hands the kept rows of a hearing entry's stretch to
    /// its direct nested calls (`scope.read_roster`, `dispatch.wake`).
    pub(crate) fn with_heard_rows(
        &mut self,
        heard_rows: Option<std::sync::Arc<Vec<core_gate_read::types::HeardRow>>>,
    ) -> &mut Self {
        self.heard_rows = heard_rows;
        self
    }

    /// Need N4: the work whose open try the act is a step of; the acts its body starts are steps of the same try.
    pub(crate) fn in_try_of(
        &mut self,
        work_of_try: Option<core_run::WorkId>,
        made_with: Option<core_rows::act::MadeWith>,
    ) -> &mut Self {
        self.work_of_try = work_of_try;
        self.made_with = made_with;
        self
    }
    /// The act's own: the seed of its random bytes, the pack whose body called it and the run it belongs to.
    pub(crate) fn of_act(
        &mut self,
        random: [u8; 32],
        calling: Option<Name>,
        run: Option<core_pack_api::ActRun>,
    ) -> &mut Self {
        self.random = (random, Cell::new(0));
        self.calling = calling;
        self.run = run;
        self
    }
    /// The pack this act serves when it runs as a fill of a port.
    pub(crate) fn filling_for(&mut self, pack: Option<Name>) -> &mut Self {
        self.fill_for_pack = pack;
        self
    }
    /// Trusted sole-Owner caller-program provenance for `InnerCaller::Program` opening holds.
    pub(crate) fn with_outer_program_owner(
        &mut self,
        outer_program_owner: Option<opening::OuterProgramOwner>,
    ) -> &mut Self {
        self.outer_program_owner = outer_program_owner;
        self
    }
    /// Whether the act goes on because its ask was answered, which its body may read (`CoreCalls::settled`).
    pub(crate) fn settled_by_an_answer(&mut self, settled: bool) -> &mut Self {
        self.settled = settled;
        self
    }
    /// Who answered the Check-in ask that resumed this act (`CoreCalls::settled_by`).
    pub(crate) fn with_settled_by(
        &mut self,
        settled_by: Vec<core_base::fingerprint::Id>,
    ) -> &mut Self {
        self.settled_by = settled_by;
        self
    }
    /// The deadline the act's frame carries (`ActInput::deadline_ms`).
    pub(crate) fn with_deadline(&mut self, deadline_ms: Option<u64>) -> &mut Self {
        self.deadline_ms = deadline_ms;
        self
    }
    /// Row gate-run-session-lanes: the run the act belongs to, which the acts its body starts share.
    pub(crate) fn in_run(&mut self, scope: Option<super::session::RunScope>) -> &mut Self {
        self.scope = scope;
        self
    }
    /// Carries Gate-only run-cut reference and proved agent-run identity into this body's `CoreCalls`.
    pub(crate) fn with_run_cut(
        &mut self,
        run_cut: Option<super::run_cut::RunCutRef>,
        plain_carry_work: Option<core_run::WorkId>,
        agent_run: Option<core_pack_api::body::AgentRun>,
    ) -> &mut Self {
        self.run_cut = run_cut;
        self.plain_carry_work = plain_carry_work;
        self.agent_run = agent_run;
        if let Some(cut_ref) = run_cut
            && let Ok(gate) = self.gate.try_borrow()
            && let Some(rec) = super::run_cut::read_verified_record(&gate.snapshot(), &cut_ref)
        {
            self.contributors.borrow_mut().merge_from(&rec.contributors);
            super::run_cut::merge_into_active_contributors(&rec.contributors);
        }
        self
    }

    /// Merges propagated contributors from an enclosing call into this call context and its active scope.
    pub(crate) fn with_contributors(
        &mut self,
        ledger: &super::run_cut::ContributorLedger,
    ) -> &mut Self {
        if !ledger.is_empty() {
            self.contributors.borrow_mut().merge_from(ledger);
            super::run_cut::merge_into_active_contributors(ledger);
        }
        self
    }

    /// Records the acting person, any heard-row writers, and any served nested-origin row authors
    /// onto this call context via [`Self::record_contributor`].
    pub(crate) fn record_call_context_contributors(
        &mut self,
        read: &crate::types::ReadState,
        actor: Holder,
        call_id: Id,
        heard_rows: Option<&[core_gate_read::types::HeardRow]>,
        origin: &Origin,
    ) -> &mut Self {
        if actor.kind == core_decls::grant::HolderKind::Person {
            let person = core_people::PersonId(actor.id);
            let is_human = read.folded.people.kind(&person) == Some(core_people::PersonKind::Human);
            self.record_contributor(
                person.0,
                if is_human {
                    core_checkin::ContributorKind::Human
                } else {
                    core_checkin::ContributorKind::TurnAuthor
                },
                Some(call_id),
                read.folded.people.is_in(&person),
            );
        }
        if let Some(rows) = heard_rows {
            for h in rows {
                let p = core_people::PersonId(h.writer);
                self.record_contributor(
                    h.writer,
                    core_checkin::ContributorKind::TurnAuthor,
                    Some(h.basis),
                    read.folded.people.is_in(&p),
                );
            }
        }
        if let Origin::Nested {
            read: served_rows, ..
        } = origin
        {
            let mut tmp = super::run_cut::ContributorLedger::default();
            super::run_cut::collect_row_contributors(read, served_rows, &mut tmp);
            for c in tmp.contributors {
                self.record_contributor(c.person, c.kind, c.source, true);
            }
        }
        self
    }

    /// Records an admissible contributor on this nested call context (propagated to descendant cuts).
    pub(crate) fn record_contributor(
        &self,
        person: core_base::fingerprint::Id,
        kind: core_checkin::ContributorKind,
        source: Option<core_base::fingerprint::Id>,
        admissible: bool,
    ) {
        self.contributors
            .borrow_mut()
            .record_admissible(person, kind, source, admissible);
        super::run_cut::record_active_contributor(person, kind, source, admissible);
    }

    /// Propagates accumulated contributors from this nested call context into a child `RunCutRecord`.
    pub(crate) fn propagate_contributors_to(&self, child: &mut super::run_cut::RunCutRecord) {
        let ledger = self.contributor_ledger();
        child.contributors.merge_from(&ledger);
    }

    /// Returns a snapshot of the accumulated contributor ledger for this call context.
    pub(crate) fn contributor_ledger(&self) -> super::run_cut::ContributorLedger {
        self.contributors.borrow().clone()
    }

    /// Carries the verified frozen run-cut binding into nested calls of one resumed approval.
    pub(crate) fn with_frozen_run_bound(
        &mut self,
        frozen_run_bound: Option<super::run_proposal::RunBoundMeta>,
    ) -> &mut Self {
        self.frozen_run_bound = frozen_run_bound;
        self
    }

    /// Binds this run's single chosen Grant basis decided before execution.
    pub(crate) fn with_grant_basis(
        &mut self,
        grant_basis: core_decls::grant::GrantBasis,
    ) -> &mut Self {
        self.grant_basis = grant_basis;
        self
    }

    /// Binds the durable `gate.waiting` proof for a resumed held inner act of the same pack.
    pub(crate) fn with_waiting_inner(&mut self, waiting: Option<WaitingInner>) -> &mut Self {
        self.waiting_inner = RefCell::new(waiting);
        self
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

    pub(super) fn take_run_facts(&self) -> Vec<core_pack_api::run_evidence::ProducerFact> {
        std::mem::take(&mut *self.run_facts.borrow_mut())
    }
}

impl<'g> GateCalls<'g> {
    #[inline(never)]
    pub(crate) fn finish(
        self: Box<Self>,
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
}

impl<'g, G: CallSource> GateCalls<'g, G> {
    /// Records a terminal stop refusal on this body's `calls.stopped` slot.
    pub(super) fn record_stopped(&self, refusal: &Refusal) {
        self.stopped
            .borrow_mut()
            .get_or_insert_with(|| refusal.clone());
    }

    /// Returns accumulated inner reads when this act has already been stopped, so `run_body_with_input`
    /// can preserve served inner rows for `view_read` disclosure enforcement before returning the refusal.
    pub(crate) fn read_inside_if_stopped(&self) -> Option<(Vec<super::InnerRead>, bool)> {
        self.stopped
            .borrow()
            .is_some()
            .then(|| (self.read_inside.borrow().clone(), self.read_bytes.get()))
    }

    /// The refusal of an inner act, as this body is told it: now, or when this act runs again after the inner act it
    /// waited on ended. An inner act stopped for a guess at a kept value (`port_call`) would tell this body what
    /// that stop keeps from the inner one, so this act is stopped with the word too, and so is every body on the way.
    fn inner_refused(&self, refusal: Refusal) -> InnerCall {
        if refusal.word == crate::effect::words::REQUEST_CARRIES_LOGIN {
            self.record_stopped(&refusal);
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

    pub(super) fn take_ordinal(&self) -> u32 {
        let n = self.call_ordinal.get();
        self.call_ordinal.set(n.saturating_add(1));
        n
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
}

impl<'g> GateCalls<'g> {
    fn call_in_slot(&self, verb: &Name, input: &[u8], key: Option<Id>) -> InnerCall {
        // After a port operation the verb did not declare or a request that carried a login, the act is stopped:
        // every later call of the core by this body answers that refusal and starts nothing, whatever the body did
        // with it.
        if let Some(refusal) = self.stopped.borrow().clone() {
            return InnerCall::Refused(refusal);
        }
        if let Err(refusal) = self.no_carried_answer_held() {
            return InnerCall::Refused(refusal);
        }
        match self.placed(verb, input) {
            Ok((input, at)) => {
                let caller = InnerCaller::Chain(self.chain.clone(), key);
                self.inner_act(verb, input, caller, None, None, at, None)
            }
            Err(refusal) => InnerCall::Refused(refusal),
        }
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
    fn fill_slot(&self, line: &PortCall, request: &[u8]) -> (CallId, u32) {
        let mut slots = self.fill_slots.borrow_mut();
        let n = slots.entry(line.clone()).or_insert(0);
        let call = self.fill_slot_at(line, request, *n);
        *n = n.saturating_add(1);
        (call, self.take_ordinal())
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
            let key = crate::effect::IntentKey {
                call: slot,
                number: 0,
            };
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
                let key = crate::effect::IntentKey {
                    call: slot,
                    number: 0,
                };
                if gate.attempt_stops_walk(key) || super::held::is_policy_stopped(&now, &held) {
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
        let key = crate::effect::IntentKey {
            call: slot,
            number: 0,
        };
        if kept.end == crate::types::ReceiptEnd::Held
            || (kept.end == crate::types::ReceiptEnd::IntentWritten && gate.has_named_attempt(key))
        {
            return Ok(Some(PortAnswer::Held(HeldAct(held.0))));
        }
        if gate.attempt_stops_walk(key) || super::held::is_policy_stopped(&now, &held) {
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
                        held_from_helper: false,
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
}

impl<'g, G: CallSource> GateCalls<'g, G> {
    /// The origin of an act this body starts: a call of `verb`, or the fill of the operation `fills` names (need G1).
    fn nested_origin(
        &self,
        gate: &G,
        verb: &Name,
        chain: Vec<Holder>,
        fills: Option<PortCall>,
        bound: Option<(RowKey, core_base::fingerprint::Id)>,
        ordinal: u32,
    ) -> Result<Origin, Refusal> {
        // An inner write can commit before the outer floor is checked. Its origin carries keys
        // and versions, not readers, so it cannot carry a held picture from the helper.
        if self.header.memory.act_view().held_from_helper()
            || self
                .read_inside
                .borrow()
                .iter()
                .any(|inner| inner.held_from_helper)
        {
            return Err(crate::commit::held_floor_not_carried("start an inner act"));
        }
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
        if !read.is_empty() {
            let read_state = gate.state(self.times);
            let mut row_ledger = super::run_cut::ContributorLedger::default();
            super::run_cut::collect_row_contributors(&read_state, &read, &mut row_ledger);
            for c in row_ledger.contributors {
                self.record_contributor(c.person, c.kind, c.source, true);
            }
        }
        let ledger = self.contributor_ledger();
        super::run_cut::merge_into_active_contributors(&ledger);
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
            ordinal,
        })
    }
}

impl<'g> GateCalls<'g> {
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
            .nested_origin(gate, &entry, chain, Some(call.line()), None, 0)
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
            contributors: self.contributor_ledger(),
            frozen_run_bound: self.frozen_run_bound.clone(),
            plain_carry_work: self.plain_carry_work,
            ..Default::default()
        };
        super::kept_fill_now_with(gate, req, origin, self.of_first, from_outer, self.times)
    }
}

impl<'g, G: CallSource> GateCalls<'g, G> {
    /// The rows the request of an act this body starts NOW may have been made from (`Origin::Nested::read`; the
    /// packs' need TAG-N8): the rows this act carries itself, the rows its view served so far, and the rows the
    /// acts inside it that are done had read, each once, in the order of the keys. A row an inner act read is
    /// taken at the version that stands now: this body was handed that act's answer within this same run.
    fn read_so_far(&self, gate: &G) -> Vec<(RowKey, core_base::fingerprint::Id)> {
        let above = match &self.header.act.origin {
            Origin::Nested { read, .. } => read.clone(),
            _ => Vec::new(),
        };
        let now = gate.snapshot();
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

    /// The packs' needs C-9 and TASK-FILL-PLACE: the place a body named for an inner act of its own. Only a pack's
    /// OWN act may name one (no person started the chain), and only a place inside the place it was judged at. The
    /// firing of a job at the vault's level (so every entry that hears) names a place where a row its view served
    /// stands: the commit door's own rule for such a job's writes, and the heard row's place. The inner act is then
    /// judged AT that place like every act: each holder's Grant must reach it.
    fn place_named(&self, gate: &G, place: Place) -> Result<Place, Refusal> {
        let whole_vault = matches!(
            &self.header.act.origin,
            Origin::Job { job, .. } if gate.tables().jobs.get(job)
                .is_some_and(|d| d.place == core_decls::schedule::JobPlace::Vault)
        );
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
            .tables()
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

    /// Call-level place for an inner act (`PlaceFrom::Call` override or `self.place`).
    pub(super) fn call_place(&self, at: Option<Place>) -> Place {
        at.unwrap_or(self.place)
    }

    /// Resolves the judged destination place of an inner call identically to `prepare_inner_act`
    /// plus `core_pack_api::read_input`: `at` when `PlaceFrom::Call` named a validated place,
    /// `ActInput::place` when the verb declares `PlaceFrom::Input`, else `self.place`.
    pub(super) fn resolved_inner_place(
        &self,
        verb: &Name,
        input: &[u8],
        at: Option<Place>,
    ) -> Result<Place, Refusal> {
        let call_place = self.call_place(at);
        if at.is_some() {
            return Ok(call_place);
        }
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        let Some(entry) = gate.tables().verbs.get(verb) else {
            return Ok(call_place);
        };
        if entry.decl.place == core_pack_api::PlaceFrom::Input
            && let Ok(frame) = postcard::from_bytes::<ActInput>(input)
            && let Some(place) = frame.place
        {
            return Ok(place);
        }
        Ok(call_place)
    }
}

impl<'g> GateCalls<'g> {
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
    #[allow(clippy::too_many_arguments)]
    fn fill(
        &self,
        call: &PortCall,
        slot: CallId,
        ordinal: u32,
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
            Some((call.line(), slot, ordinal)),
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
}

impl<'g, G: CallSource> GateCalls<'g, G> {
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
            .state(self.times)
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

    fn setting_origin_read(
        &self,
        key: &Name,
        machine: Option<core_base::fingerprint::Id>,
    ) -> Result<core_pack_api::SettingOrigin, Refusal> {
        let (view, mut at) = self.setting_reader(&self.place)?;
        if let Some(m) = machine {
            if view.tables().keys.owner_of(key) != Some(&self.pack) {
                return Err(Refusal::new(
                    core_setting::words::UNKNOWN_KEY,
                    format!("the pack {} declares no setting key {key}", self.pack),
                ));
            }
            let decl = view.tables().keys.require(key)?;
            if !decl.admits(core_decls::setting::PlaceKind::Machine) {
                return Err(Refusal::new(
                    core_setting::words::PLACE_NOT_ADMITTED,
                    format!("the setting key {key} keeps no value at a machine's place"),
                ));
            }
            at.machine = Some(m);
        }
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        let origin = core_setting::value_with_origin(
            &view.whole(),
            &gate.folded().setting,
            &view.tables().keys,
            &self.pack,
            key,
            &at,
            gate.folded().rooted,
        )?;
        let named = |act: &core_base::fingerprint::Id| {
            bound_place::signing_act(&view.whole(), gate.folded(), act)
        };
        Ok(core_pack_api::SettingOrigin {
            value: origin.in_force.value,
            mark: origin.mark,
            acts: origin.acts.iter().filter_map(named).collect(),
        })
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
            .tables()
            .keeper_of(&PORT_CONVERSATION_KEEPER)
            .is_some_and(|pin| pin.name == self.pack);
        if !keeper || !gate.folded().people.is_in(&core_people::PersonId(person)) {
            return Some(false);
        }
        let whole = self.header.memory.act_view().whole();
        super::room_at_place_has_member(&whole, &gate.folded().people, self.place, room, person)
    }

    fn check_private_thread_member(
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
            .tables()
            .keeper_of(&PORT_CONVERSATION_KEEPER)
            .is_some_and(|pin| pin.name == self.pack);
        if !keeper || !gate.folded().people.is_in(&core_people::PersonId(person)) {
            return Some(false);
        }
        let whole = self.header.memory.act_view().whole();
        super::private_thread_at_place_has_member(
            &whole,
            &gate.folded().people,
            self.place,
            room,
            person,
        )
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
            .compiled()
            .iter()
            .any(|d| d.name == self.pack && d.verbs.iter().any(|v| v.power == *power));
        let pid = core_people::PersonId(person);
        if !own || !gate.folded().people.is_in(&pid) {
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
            &gate.tables().keys,
            &core_grant::KEY_ROLE_TABLE,
            &at,
        )
        .ok()?
        .value;
        let role_table =
            core_grant::with_presets(role_val, gate.state(self.times).verbs.role_presets());
        let allowed = crate::judge::judge_with_max_hops_folded(
            gate.folded(),
            &gate.tables().keys,
            &Holder::person(pid),
            power,
            &core_grant::Reach::At(self.place),
            &role_table,
            &chain,
            self.times.authority,
        )
        .into_result()
        .ok()?;
        let cites_proposal = allowed
            .under
            .iter()
            .filter_map(|u| u.basis.grant())
            .any(|id| {
                gate.folded()
                    .grant
                    .grant(&id)
                    .is_some_and(|(g, _)| g.kind.is_proposal())
            });
        if cites_proposal {
            return Some(false);
        }
        Some(grants_unpaused(
            &**gate,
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
        let gate = self.gate.try_borrow().ok()?;
        // The mark is the word of the verb's own pack: a hook of another pack in this act has none.
        let may_ask = gate
            .state(self.times)
            .verbs
            .get(&self.header.act.verb)
            .is_some_and(|row| {
                row.owner == self.pack && row.entry.marks.contains(&VerbMark::AsksLiveAgent)
            });
        if !may_ask {
            return Some(false);
        }
        let pid = core_people::PersonId(agent);
        Some(
            gate.folded().people.is_in(&pid)
                && gate.folded().people.kind(&pid) == Some(core_people::PersonKind::Agent),
        )
    }
}

fn grants_unpaused(
    gate: &impl CallSource,
    whole: &dyn View,
    at: &core_setting::ReadAt,
    allowed: &core_grant::Allowed,
    recording: core_rows::scope::Moment,
) -> bool {
    let pause_key = core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    let pause_after = gate
        .tables()
        .keys
        .get(&pause_key)
        .and_then(|_| core_setting::value_in_force(whole, &gate.tables().keys, &pause_key, at).ok())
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
            let Some((grant, _)) = gate.folded().grant.grant(&id) else {
                return true;
            };
            let last = core_grant::access::last_use_of(whole, &id);
            core_grant::access::paused(grant, last, &pause_after, &gate.folded().people, recording)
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
    if gate.tables.ports.owner_of(&fill.line.port) == Some(&core_pack::CORE) {
        return Err(Refusal::new(
            crate::words::NOT_AVAILABLE_HERE,
            format!(
                "the port {} is the core's own: only the core asks its filler",
                fill.line.port
            ),
        ));
    }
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

#[allow(clippy::too_many_arguments)]
#[inline(never)]
pub(super) fn read_pack(
    worker: &Worker<'_>,
    f: &super::Flight,
    judged: &super::Judged,
    view: &crate::view::NarrowedView,
    body: &dyn core_pack_api::CompiledBody,
    deadline: Option<u64>,
    inside: &mut Vec<super::InnerRead>,
    read_bytes: &mut bool,
) -> Result<(Vec<u8>, Option<Name>), Refusal> {
    let read = worker.read;
    let cx = judged.context();
    let ports = super::port_facts(read, f, judged, None, &cx, view);
    let mut context = *worker;
    let mut calls = GateCalls::new(
        &mut context,
        judged.owner.clone(),
        f.call,
        f.request,
        &judged.power.holders,
        f.row.entry.runs_caller_program,
        f.actor.carries(),
        f.for_whom,
        judged.input.place,
        read.times,
        None,
        None,
        ports,
    );
    calls.calling = f.from_outer.by_pack.clone();
    calls
        .with_grant_basis(judged.power.grant_basis.clone())
        .with_outer_program_owner(opening::OuterProgramOwner::from_outer(read, f, judged))
        .with_contributors(&f.from_outer.contributors)
        .record_call_context_contributors(
            read,
            f.actor.holder(),
            f.call.0,
            f.effective_heard_rows(),
            &f.origin,
        )
        .with_deadline(deadline);
    let answer = body.call(&judged.verb.name, &cx, view, &f.input, calls.as_ref());
    *inside = calls.read_inside.take();
    *read_bytes = calls.read_bytes.get();
    if let Some(err) = calls.stopped.take() {
        return Err(err);
    }
    calls.take_exact_grants()?;
    let mut answer = answer?;
    let output = std::mem::take(&mut answer.output);
    let word = answer.ends_in.take();
    // Asked-to-read hints are not effects. Everything else must be a plain answer.
    answer.asked.clear();
    if answer != core_pack_api::Answer::default() {
        return Err(worker.defer());
    }
    Ok((output, word))
}

impl GateCalls<'_, Worker<'_>> {
    fn inner_read(
        &self,
        verb: &Name,
        input: Vec<u8>,
        caller: InnerCaller,
        at: Option<Place>,
        viewer: bool,
    ) -> InnerCall {
        if view_read::refuses(self, verb).is_some() {
            return InnerCall::Refused(self.gate.borrow().defer());
        }
        let prep = match self.prepare_inner_act(verb, input, caller, None, None, at, None, viewer) {
            Ok(prep) => prep,
            Err(answer) => return answer,
        };
        let out = *self.gate.borrow().run_nested_read_only(prep.prepared);
        if let Some(inner) = out.read_inside
            && (matches!(out.answer, CallAnswer::Done { .. }) || view_read::in_view_read())
        {
            self.read_bytes
                .set(self.read_bytes.get() || inner.read_bytes);
            self.read_inside.borrow_mut().push(inner);
        }
        match out.answer {
            CallAnswer::Done { output, .. } => InnerCall::Done(output),
            CallAnswer::Refused { refusal, .. } if viewer => InnerCall::Refused(refusal),
            CallAnswer::Refused { refusal, .. } => self.inner_refused(refusal),
            CallAnswer::Held { .. } => InnerCall::Refused(self.gate.borrow().defer()),
        }
    }
}

impl CoreCalls for GateCalls<'_, Worker<'_>> {
    calls_grants::slot_expect_grants!();
    calls_grants::slot_owners!();
    calls_grants::slot_person_has_own_power!();
    calls_grants::slot_grant_basis!();
    calls_grants::slot_settled_by!();
    calls_grants::slot_version_made_by_owner_access!();
    calls_grants::slot_person_is_in!();
    calls_grants::slot_companion_of!();
    calls_grants::slot_is_companion_of_for_whom!();
    calls_grants::slot_artifact_file_place!();
    calls_grants::slot_readers_cover_place!();
    calls_memory::slot_memory!();
    calls_memory::slot_row_writer_class!();
    calls_caller::slot_called_by_a_body!();
    calls_caller::slot_calling_pack!();
    calls_view::slot_read_as_viewer!();
    calls_act::slot_act_spent_micros!();
    calls_act::slot_reads_end_by!();
    calls_settings::slot_setting_at!();
    calls_settings::slot_setting_of_person!();
    calls_settings::slot_setting_at_row!();
    calls_settings::slot_setting_origin!();
    calls_settings::slot_setting_decided!();
    calls_talk::slot_wake_pause_current!();
    calls_talk::slot_turn_making_model!();
    calls_talk::slot_room_has_member!();
    calls_talk::slot_private_thread_has_member!();
    calls_agent::slot_person_is_live_agent!();
    calls_agent::slot_agent_run!();
    calls_agent::slot_actor_in_lineage_of!();
    calls_scan::slot_first_secret_pattern!();
    calls_models::slot_made_with_of_version!();
    calls_models::slot_models_of_persons_acts!();
    calls_evidence::overrides!();
    calls_memory::slot_question_vector!();
    calls_verbs::slot_firing_started_at!();
    calls_work::slot_run_of_act!();
    calls_blobs::slot_read_blob!();

    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        if let Some(err) = self.stopped.borrow().clone() {
            return InnerCall::Refused(err);
        }
        match self.placed(verb, input) {
            Ok((input, at)) => self.inner_read(verb, input, self.chain.clone().into(), at, false),
            Err(err) => InnerCall::Refused(err),
        }
    }
    fn has_embedder(&self) -> bool {
        let worker = self.gate.borrow();
        if worker.bound_index_space().is_some() {
            worker.deferred.set(true);
        }
        false
    }
    fn call_as_caller(&self, _: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(self.gate.borrow().defer())
    }
    fn inner_outcome(&self, _: &Name, _: &[u8]) -> Option<InnerCall> {
        Some(InnerCall::Refused(self.gate.borrow().defer()))
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(self.gate.borrow().defer())
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        Some(PortAnswer::Refused(self.gate.borrow().defer()))
    }
    // Secret taint is classified against live keystore custody, not just stored rows.
    fn bytes_taint(&self, _: &[u8]) -> Result<core_pack_api::BlobTaint, Refusal> {
        Err(self.gate.borrow().defer())
    }
    fn blob_taint(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
    ) -> Result<core_pack_api::BlobTaint, Refusal> {
        Err(self.gate.borrow().defer())
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(self.gate.borrow().defer())
    }
    fn act_random(&self) -> Result<[u8; 32], Refusal> {
        Err(self.gate.borrow().defer())
    }
}

impl CoreCalls for GateCalls<'_> {
    fn note_run_fact(&self, fact: core_pack_api::run_evidence::ProducerFact) {
        self.run_facts.borrow_mut().push(fact);
    }

    calls_grants::slot_expect_grants!();

    calls_memory::slot_memory!();
    calls_memory::slot_question_vector!();
    calls_memory::slot_has_embedder!();
    calls_memory::slot_supersede_own_claim!();
    calls_memory::slot_delete_own_kind_picked!();
    calls_memory::slot_bind_goes_with!();
    calls_memory::slot_row_writer_class!();

    calls_work::slot_work_not_asked_again!();
    calls_settings::slot_setting_at_row!();

    calls_grants::slot_owners!();

    calls_talk::slot_wake_pause_current!();

    text::slot_text_in_force!();

    calls_named::slot_named_outcome!();

    calls_named::slot_duplex_outcome!();

    calls_caller::slot_called_by_a_body!();

    calls_carry::slot_carry_session!();

    calls_carry::slot_forward!();

    calls_verbs::slot_call_as_caller!();

    calls_verbs::slot_run_armers_program!();

    calls_verbs::slot_firing_started_at!();

    calls_view::slot_read_as_viewer!();

    calls_verbs::slot_call_verb!();

    calls_blobs::slot_stage_blob!();

    calls_blobs::slot_read_blob!();

    calls_ports::slot_call_port!();

    calls_settings::slot_setting_at!();

    calls_settings::slot_setting_of_person!();

    calls_settings::slot_setting_origin!();

    calls_settings::slot_setting_decided!();

    calls_ports::slot_fill_outcome!();

    calls_verbs::slot_inner_outcome!();

    calls_act::slot_act_random!();

    calls_act::slot_act_spent_micros!();

    calls_act::slot_reads_end_by!();

    calls_act::slot_guest_span!();

    calls_models::slot_made_with_of_version!();

    calls_talk::slot_turn_making_model!();

    calls_talk::slot_room_has_member!();

    calls_talk::slot_private_thread_has_member!();

    calls_grants::slot_person_has_own_power!();

    calls_grants::slot_person_is_in!();

    calls_grants::slot_companion_of!();

    calls_grants::slot_is_companion_of_for_whom!();

    calls_grants::slot_artifact_file_place!();

    calls_grants::slot_readers_cover_place!();

    calls_models::slot_models_of_persons_acts!();

    calls_scan::slot_first_secret_pattern!();

    calls_scan::slot_bytes_taint!();

    calls_scan::slot_blob_taint!();

    calls_caller::slot_calling_pack!();

    calls_work::slot_run_of_act!();

    calls_agent::slot_agent_run!();

    calls_fork::slot_fork_context!();

    calls_agent::slot_child_layout!();

    calls_agent::slot_person_is_live_agent!();

    calls_agent::slot_actor_in_lineage_of!();

    calls_grants::slot_grant_basis!();

    calls_grants::slot_settled_by!();

    calls_grants::slot_version_made_by_owner_access!();

    calls_verbs::slot_take_waiting_outer_verb!();

    calls_verbs::slot_waiting_outer_reads_record!();

    calls_evidence::overrides!();
    calls_producer::overrides!();
    calls_window::overrides!();
}

impl<'g> GateCalls<'g> {
    pub(super) fn caller_program_holders(&self) -> Option<&[Holder]> {
        self.caller_program
    }

    pub(super) fn placed_for_proposal(
        &self,
        verb: &Name,
        input: &[u8],
    ) -> Result<(Vec<u8>, Option<Place>), Refusal> {
        self.placed(verb, input)
    }

    pub(super) fn borrow_gate(
        &self,
    ) -> Result<std::cell::Ref<'_, &'g mut Gate>, std::cell::BorrowError> {
        self.gate.try_borrow()
    }

    pub(super) fn proposal_times(&self) -> Times {
        self.times
    }

    pub(super) fn proposal_place(&self) -> Place {
        self.place
    }

    pub(super) fn proposal_for_whom(&self) -> Option<Holder> {
        self.for_whom
    }

    pub(super) fn proposal_outer(&self) -> CallId {
        self.outer
    }

    pub(super) fn proposal_sign_in_alone(&self) -> bool {
        self.of_first.sign_in_alone
    }

    pub(super) fn peek_next_inner_call(&self, verb: &Name, input: &[u8]) -> CallId {
        self.next_inner_call(verb, input)
    }

    pub(super) fn is_dropped_held(&self, held: &HeldId) -> bool {
        self.dropped.as_ref().is_some_and(|(h, _)| h == held)
    }

    pub(super) fn inner_act_as_program(
        &self,
        verb: &Name,
        input: Vec<u8>,
        holders: Vec<Holder>,
        at: Option<Place>,
    ) -> InnerCall {
        self.inner_act(
            verb,
            input,
            InnerCaller::Program(holders),
            None,
            None,
            at,
            None,
        )
    }
}

impl<'g, G: CallSource> GateCalls<'g, G> {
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
            .tables()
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
}

impl<'g> GateCalls<'g> {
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
        let key = crate::effect::IntentKey {
            call: self.outer,
            number: 0,
        };
        if (self
            .handed
            .as_ref()
            .is_some_and(|(h, _)| *h == key.awaited())
            || self
                .dropped
                .as_ref()
                .is_some_and(|(h, _)| *h == key.awaited()))
            && self
                .gate
                .try_borrow()
                .is_ok_and(|g| g.has_named_attempt(key))
        {
            // A named reply belongs to named_outcome, not another port slot.
            return Err(crate::meter::conflict());
        }
        // Every call of a declared operation takes its number here, whether or not it is refused below: a call
        // refused at the door (its filler off, not a filler, none named) must not move the numbers of the calls
        // after it between two runs of one body, or a fill that landed would be done again under a new number.
        let (slot, ordinal) = self.fill_slot(&call.line(), request);
        let lent = || {
            Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        };
        let reach = {
            let gate = self.gate.try_borrow().map_err(|_| lent())?;
            let Some(port) = gate.tables.ports.get(&call.port) else {
                if let Some(filler) = &call.filler
                    && *filler != core_pack::CORE
                {
                    let now = gate.store.snapshot();
                    if core_pack::read_row(&now, filler)?.is_none() {
                        return Err(Refusal::new(
                            core_pack::words::ROUTE_HALTED,
                            format!(
                                "the pack {filler} is not installed in this vault: the tables of this call were built from no pin of it"
                            ),
                        ));
                    }
                }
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
            if reach == Reach::Inside && call.port == core_pack_api::gate_facts::PORT {
                drop(gate);
                return self.gate_facts_call(call, request);
            }
            if operation.is_some_and(|op| op.is_host_filled()) {
                let tool = self.local_tool(&gate, call)?;
                drop(gate);
                let answer = tool.call(&call.operation, request);
                return Ok(answer.map_or_else(PortAnswer::Refused, PortAnswer::Answered));
            }
            if reach == Reach::Inside {
                if gate.tables.ports.owner_of(&call.port) == Some(&core_pack::CORE) {
                    return Err(Refusal::new(
                        crate::words::NOT_AVAILABLE_HERE,
                        format!(
                            "the port {} is the core's own: only the core asks its filler",
                            call.port
                        ),
                    ));
                }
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
                    ordinal,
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

#[cfg(test)]
mod tests {
    use crate::Gate;
    use crate::open::{OpenArgs, Start, StoreAt};
    use crate::types::{CallAnswer, CallId, CallReq, Times};
    use core_base::register::{Name, Refusal};
    use core_pack_api::{
        ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, HookOutcome,
        HookPoint, Pin, PortAnswer, PortCall, VerbDecl, Version, read_input,
    };
    use core_rows::scope::Moment;
    use core_rows::store::View;
    use std::sync::Arc;

    const CALLER: Name = Name::new("portprobe");
    const CALLER_ASK: Name = Name::new("portprobe.ask");
    const CALLER_FORM: Name = Name::new("portprobe.form");
    const GHOST: Name = Name::new("ghost");
    const GHOST_ROOM: Name = Name::new("ghost.room");
    const GHOST_ROOM_STANDING: Name = Name::new("ghost.room.standing");

    fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    fn caller_decl() -> Declaration {
        let mut d = Declaration::new(CALLER, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.verbs = vec![
            VerbDecl::read(CALLER_ASK, CALLER_FORM, CALLER_FORM)
                .calling(GHOST_ROOM, GHOST_ROOM_STANDING),
        ];
        d
    }

    struct CallerBody(Declaration);

    impl CompiledBody for CallerBody {
        fn pin(&self) -> Pin {
            self.0.pin()
        }

        fn call(
            &self,
            _name: &Name,
            cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let read = read_input(&self.0.verbs[0], &cx.place, input)?;
            let call = if read.args.as_slice() == b"with" {
                PortCall::new(GHOST_ROOM, GHOST_ROOM_STANDING).filled_by(GHOST)
            } else {
                PortCall::new(GHOST_ROOM, GHOST_ROOM_STANDING)
            };
            match core.call_port(&call, &[], None) {
                PortAnswer::Refused(refusal) => Err(refusal),
                _ => Ok(Answer::default()),
            }
        }

        fn hook(
            &self,
            _hook: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }

    fn call_owner(gate: &mut Gate, tag: &[u8], verb: Name, args: Vec<u8>, ms: u64) -> CallAnswer {
        let call = CallId::of(&[tag]);
        let req = CallReq {
            call,
            verb,
            input: ActInput {
                args,
                ..ActInput::default()
            }
            .encode(),
            presented: gate.present_signing_key(call, at(ms)).unwrap(),
            place: core_vault::log::log_place(),
            for_whom: None,
        };
        gate.call(req, at(ms))
    }

    #[test]
    fn missing_port_returns_route_halted_only_when_filler_is_not_installed() {
        let decl = caller_decl();
        let mut gate = Gate::open(OpenArgs {
            store: StoreAt::InMemory,
            keystore: core_secret::Keystore::in_memory(),
            compiled: vec![decl.clone()],
            bodies: vec![Arc::new(CallerBody(decl.clone()))],
            ports: crate::Ports::default(),
            start: Start::OwnersKey,
            first_person: "Owner".into(),
            times: at(1000),
        })
        .unwrap();
        assert!(matches!(
            call_owner(
                &mut gate,
                b"install-caller",
                core_pack::verbs::INSTALL,
                decl.encode(),
                1010
            ),
            CallAnswer::Done { .. }
        ));
        gate.tick(at(1020), crate::tick::TickBudget::default());

        assert!(gate.tables.ports.get(&GHOST_ROOM).is_none());

        // 1. Named filler has NO catalogue row in this vault -> pack.route_halted ("not installed").
        let CallAnswer::Refused { refusal, .. } = call_owner(
            &mut gate,
            b"ask-uninstalled",
            CALLER_ASK,
            b"with".to_vec(),
            1030,
        ) else {
            panic!("expected refusal when ghost is not installed");
        };
        assert_eq!(refusal.word, core_pack::words::ROUTE_HALTED);
        assert!(
            refusal
                .why
                .starts_with("the pack ghost is not installed in this vault"),
            "unexpected why: {}",
            refusal.why
        );

        // 2. Call with no filler named -> gate.not_available_here.
        let CallAnswer::Refused { refusal, .. } = call_owner(
            &mut gate,
            b"ask-no-filler",
            CALLER_ASK,
            b"none".to_vec(),
            1040,
        ) else {
            panic!("expected refusal when no filler is named");
        };
        assert_eq!(refusal.word, crate::words::NOT_AVAILABLE_HERE);

        // 3. Install ghost WITHOUT declaring `ghost.room` -> catalogue row exists, port still absent -> gate.not_available_here.
        let ghost_decl = Declaration::new(GHOST, Version::new(0, 1, 0));
        assert!(matches!(
            call_owner(
                &mut gate,
                b"install-ghost",
                core_pack::verbs::INSTALL,
                ghost_decl.encode(),
                1050
            ),
            CallAnswer::Done { .. }
        ));
        gate.tick(at(1060), crate::tick::TickBudget::default());

        assert!(gate.tables.ports.get(&GHOST_ROOM).is_none());
        assert!(
            core_pack::read_row(&gate.store.snapshot(), &GHOST)
                .unwrap()
                .is_some()
        );
        let CallAnswer::Refused { refusal, .. } = call_owner(
            &mut gate,
            b"ask-installed-no-port",
            CALLER_ASK,
            b"with".to_vec(),
            1070,
        ) else {
            panic!("expected refusal when ghost is installed without ghost.room");
        };
        assert_eq!(refusal.word, crate::words::NOT_AVAILABLE_HERE);
    }
}
