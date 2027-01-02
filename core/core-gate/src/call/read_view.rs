//! Lock-free, immutable read-only Gate snapshot view ([`GateReadView`]) for concurrent
//! off-loop execution of pure read verbs on a host's bounded read-worker pool.
//!
//! Security & linearizability invariants:
//! - Holds NO [`core_store::WriteHandle`] and NO signing key handle; cannot mutate the Store.
//! - Spawns ZERO threads inside `core-gate`; hosts own thread pools and scheduling.
//! - Enforces 100% identical vault-serving, verb-admission, caller-proof / [`BoundKey`],
//!   Copy-standing, Grant, Scope, Readers, Settings, Audience, and Sight checks as [`Gate::call`].
//! - Only pure-read verbs (no writes, no logged reads, no hooks, no money/effects/losses/ports,
//!   no dynamic act-power selectors, no special Gate-hand routes, and for packs only verbs
//!   marked [`VerbMark::ReadBeside`] or row lists marked [`VerbMark::ReadBesideOnTheGatesThread`])
//!   are eligible.
//! - Any post-proof refusal (which must commit a GA-1 refusal receipt), repeat call (GA-3),
//!   daily app/agent Grant `last_use` write, metered/blocked/named-refusal call, `RunCut` frame,
//!   non-empty body batch/acts, pack `CoreCalls` escape, store stop, or snapshot fault returns
//!   [`PureReadOutcome::Fallback`] so the main single-writer Gate loop handles it verbatim.
//! - Records every answered pure read in the Gate's 16-way sharded `ReadsAnswered` table so
//!   no read proof can ever be replayed to [`Gate::bind_key`].

use super::connection::{BoundKey, ReadsAnswered};
use super::{
    callers_admit_at, face_body, hands, held, last_uses, required_power, vault_serves_verb,
    versions_beside_for_served,
};
use crate::Gate;
use crate::commit;
use crate::judge::{self, Judged, Money, Waits};
use crate::types::{
    CallAnswer, CallId, CallReq, CoreFacts, Origin, ReadState, Receipt, ReceiptEnd, Times,
};
use crate::verbs::{VerbBody, VerbRow};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::GoBasis;
use core_decls::grant::HolderKind;
use core_pack_api::carry::RunCut;
use core_pack_api::{
    Access, ActInput, BoundEnvelope, Callers, CoreCalls, InnerCall, Phase, PortAnswer, PortCall,
    VerbMark,
};
use core_people::Challenge;
use core_rows::scope::Place;
use core_rows::store::{BlobHash, ByteRange, RowKey, View};
use core_rows::time::StepClock;
use std::cell::Cell;
use std::sync::Arc;

/// Outcome of attempting to execute a read-only call concurrently on a [`GateReadView`].
#[derive(Debug)]
pub enum PureReadOutcome {
    /// Completed as a pure read with zero Store mutations; `receipt` matches [`Gate::call`].
    Done(CallAnswer),
    /// Pre-proof refusal that writes nothing in [`Gate::call`] (vault stopped/deleted, unknown
    /// verb, CoreOnly verb, bad proof, or invalid/revoked [`BoundKey`]).
    Refused {
        answer: CallAnswer,
        /// True when a [`BoundKey`] no longer stands: the host should close that connection.
        disconnect: bool,
    },
    /// Call is not eligible for zero-write concurrent execution (write verb, logged read, hook,
    /// repeat call, post-proof refusal needing a GA-1 receipt, daily Grant `last_use` update,
    /// pack `CoreCalls` escape, or snapshot fault): execute inline on the main writer loop.
    Fallback,
}

/// Immutable, `Send + Sync` snapshot of a [`Gate`]'s committed read state.
///
/// Hosts publish a fresh `Arc<GateReadView>` whenever the Gate's store publication epoch advances
/// after a commit or turn, and dispatch pure-read calls across a bounded read-worker pool without
/// contending on `&mut Gate`.
#[derive(Clone)]
pub struct GateReadView {
    store: core_store::Store,
    snapshot: core_store::Snapshot,
    snapshot_epoch: u64,
    folded: Arc<crate::folded::Folded>,
    tables: Arc<core_pack::Tables>,
    verbs: Arc<crate::verbs::VerbTable>,
    machine: Id,
    copy: core_rows::replica::CopyState,
    boot: Id,
    public_places: Vec<Place>,
    parent_fields: Arc<Vec<(Name, String)>>,
    // Clones share the Gate's Arc of replay shards, including with GateReadHandle.
    reads_answered: ReadsAnswered,
    provider: core_secret::signing::MlDsa87ProviderId,
    step_clock: Option<StepClock>,
}

impl Gate {
    /// Captures an immutable, `Send + Sync` [`GateReadView`] at the Gate's latest committed
    /// snapshot for concurrent read-only evaluation on a host's read-worker pool.
    ///
    /// Holds no write handle and no signing key handle.
    pub fn read_view(&self) -> GateReadView {
        self.ports.attach_bodies(&self.verbs);
        let (snapshot_epoch, snapshot) = self.store.snapshot_with_epoch();
        let parent_fields = Arc::new(crate::tables::parent_fields(self, &self.tables));
        GateReadView {
            store: self.store.clone(),
            snapshot,
            snapshot_epoch,
            folded: self.folded.clone(),
            tables: Arc::clone(&self.tables),
            verbs: Arc::clone(&self.verbs),
            machine: self.machine,
            copy: self.copy,
            boot: self.boot,
            public_places: self.public_places.clone(),
            parent_fields,
            reads_answered: self.reads_answered.clone(),
            provider: self.mldsa87_status.serving,
            step_clock: self.ports.step_clock(),
        }
    }
}

impl GateReadView {
    /// Store commit sequence captured in this view.
    pub fn seq(&self) -> u64 {
        self.snapshot.seq()
    }

    /// Monotonic store publication epoch captured in this view.
    pub fn snapshot_epoch(&self) -> u64 {
        self.snapshot_epoch
    }

    /// Machine id of the Gate that produced this view.
    pub fn machine(&self) -> Id {
        self.machine
    }

    /// The caller proof message for this vault, machine, call and authority moment.
    pub fn challenge_for(&self, call: CallId, times: Times) -> Challenge {
        super::challenge_for_parts(
            self.folded.vault.vault(),
            self.machine,
            call,
            times.authority,
        )
    }

    /// Installed host observers, in the same firing order as [`Gate::active_host_moments`].
    pub fn active_host_moments(&self) -> Vec<(core_pack_api::HostMoment, Phase)> {
        let mut active = Vec::new();
        for hook in &self.tables.hooks {
            if let core_pack_api::HookAt::Host { moment, phase } = hook.decl.at
                && self.verbs.runs_here(&hook.owner)
                && !active.contains(&(moment, phase))
            {
                active.push((moment, phase));
            }
        }
        active
    }

    /// Checks whether `verb` is statically eligible for off-loop pure-read execution on this view.
    ///
    /// Never admits write verbs, logged reads, verbs with effects/losses/money/ports, `CoreOnly`
    /// or port-filler verbs, verbs with `Before`/`After` hooks, verbs with registered act-power
    /// descriptors, special Gate-hand core verbs, or pack verbs without an eligible read mark.
    pub fn is_offloadable_read(&self, verb: &Name) -> bool {
        self.verbs
            .get(verb)
            .is_some_and(|row| self.is_offloadable_row(row))
    }

    /// Verifies that `bound` still stands in this view's folded state (identical to
    /// [`Gate::check_bound`], without borrowing `&Gate`).
    pub fn check_bound(&self, bound: &BoundKey, times: Times) -> Result<(), Refusal> {
        let read = self.build_read_state(times);
        bound.resolve_for(&read, self.boot).map(drop)
    }

    /// Evaluates a caller-proved host read call (`req` proved over a challenge made at `asked`)
    /// concurrently against this immutable snapshot.
    pub fn eval_pure_read(&self, req: CallReq, asked: Times, times: Times) -> PureReadOutcome {
        self.eval_inner(req, None, asked, times)
    }

    /// Evaluates a connection-bound WebSocket/RPC read call (`bound` proved at handshake)
    /// concurrently against this immutable snapshot.
    pub fn eval_pure_read_bound(
        &self,
        bound: &BoundKey,
        req: CallReq,
        times: Times,
    ) -> PureReadOutcome {
        self.eval_inner(req, Some(bound), times, times)
    }

    fn build_read_state(&self, times: Times) -> ReadState {
        ReadState {
            snapshot: self.snapshot.with_isolated_fault(),
            folded: self.folded.clone(),
            tables: Arc::clone(&self.tables),
            verbs: Arc::clone(&self.verbs),
            copy: self.copy,
            machine: self.machine,
            times,
        }
    }

    fn is_offloadable_row(&self, row: &VerbRow) -> bool {
        let decl = &row.entry.decl;
        let verb = &decl.name;
        if !matches!(decl.access, Access::Read)
            || decl.is_write()
            || decl.logged_in.is_some()
            || !decl.effects.is_empty()
            || !decl.losses.is_empty()
            || decl.money.is_some()
            || !decl.ports.is_empty()
            || decl.callers == Callers::CoreOnly
            || decl.fills.is_some()
            || row.entry.room_seat.is_some()
            || judge::leaves_store(&self.tables, decl)
        {
            return false;
        }
        if self.tables.hooks_on(verb, Phase::Before).next().is_some()
            || self.tables.hooks_on(verb, Phase::After).next().is_some()
        {
            return false;
        }
        if self
            .folded
            .act_power_descriptor(&self.tables, verb)
            .is_some()
        {
            return false;
        }
        match &row.body {
            VerbBody::Core(_) => {
                if *verb == super::RETURN_DELETED
                    || *verb == crate::opening::REQUEST_OPENING
                    || *verb == crate::core_body::part_a::memory::OPEN_HELD
                    || *verb == crate::core_body::part_a::memory::SEARCH
                    || *verb == crate::core_body::part_a::memory::VECTOR_STATUS
                    || *verb == crate::core_body::part_b::replica_versions::VERSIONS_BESIDE
                    || *verb == crate::core_body::part_b::replica_versions::SETTLE_VERSIONS
                    || *verb == crate::core_body::part_b::checkin::ANSWER
                    || *verb == crate::core_body::part_b::checkin::OPEN_SUDO
                    || *verb == crate::core_body::part_b::machine::RETIRE_KEY_RECORD
                    || *verb == core_pack::verbs::ACCEPT_NON_WIDENING_UPGRADES
                    || hands::route_of(verb, self.folded.rooted).is_some()
                    || face_body(verb).is_some()
                {
                    return false;
                }
                true
            }
            VerbBody::Pack(_) => {
                let marks = &row.entry.marks;
                marks.contains(&VerbMark::ReadBeside)
                    || (marks.contains(&VerbMark::ListsRows)
                        && marks.contains(&VerbMark::ReadBesideOnTheGatesThread))
            }
            VerbBody::Sandboxed { .. }
            | VerbBody::Wasm { .. }
            | VerbBody::Organ { .. }
            | VerbBody::NotHere => false,
        }
    }

    fn eval_inner(
        &self,
        req: CallReq,
        bound: Option<&BoundKey>,
        asked: Times,
        times: Times,
    ) -> PureReadOutcome {
        if !self.store.is_alive() || RunCut::is_framed(&req.input) {
            return PureReadOutcome::Fallback;
        }

        let read = self.build_read_state(times);
        let result = core_secret::signing::with_mldsa87_provider(self.provider, || {
            self.evaluate(&read, req, bound, asked)
        });
        // Even a pre-proof refusal or the final receipt lookup can hide a failed read.
        if read.snapshot.fault().is_some() || !self.store.is_alive() {
            return PureReadOutcome::Fallback;
        }
        result
    }

    fn evaluate(
        &self,
        read: &ReadState,
        req: CallReq,
        bound: Option<&BoundKey>,
        asked: Times,
    ) -> PureReadOutcome {
        let times = read.times;
        if crate::meter::has_entry(&read.snapshot, req.call)
            || commit::find_call(&read.snapshot, &req.call).is_some()
            || !read
                .snapshot
                .scan(&crate::kinds::TABLE_READ_LEFT, &req.call.0.to_stored())
                .is_empty()
            || read.snapshot.fault().is_some()
        {
            return PureReadOutcome::Fallback;
        }

        let refused = |refusal, disconnect| PureReadOutcome::Refused {
            answer: super::unstored(refusal),
            disconnect,
        };
        if let Err(refusal) = vault_serves_verb(read, false) {
            return refused(refusal, false);
        }
        let Some(row) = read.verbs.get(&req.verb).cloned() else {
            let why = format!("no verb {} is in the table of verbs", req.verb);
            return refused(Refusal::new(crate::words::NO_SUCH_VERB, why), false);
        };
        if let Err(refusal) =
            callers_admit_at(&row.entry.decl, &row.owner, &Origin::Host, false, false)
        {
            return refused(refusal, false);
        }
        if !self.is_offloadable_row(&row) {
            return PureReadOutcome::Fallback;
        }

        let actor = match bound {
            Some(bound) => bound.resolve_for(read, self.boot),
            None => judge::prove_actor(
                read,
                &req,
                &Origin::Host,
                &self.challenge_for(req.call, asked),
            ),
        };
        let actor = match actor {
            Ok(actor) => actor,
            Err(refusal) => return refused(refusal, bound.is_some()),
        };

        // As on the pinned Gate read path, close the handshake replay window as soon as the
        // proof is accepted, including while a body runs or a refusal waits for the writer.
        if !self.reads_answered.keep(req.call, times.authority)
            || read
                .snapshot
                .get(&crate::budget::blocked_key(req.call))
                .is_some()
            || held::read_named_refusal(&read.snapshot, &req.call).is_some()
            || Gate::shallow_at(
                read.copy,
                &read.folded,
                read.machine,
                &read.tables,
                &read.snapshot,
                times,
            )
            || read.snapshot.fault().is_some()
        {
            return PureReadOutcome::Fallback;
        }

        // Post-proof refusals need a GA-1 receipt from the writer.
        let decl = row.entry.decl.clone();
        if judge::copy_may_act(read, &decl).is_err() {
            return PureReadOutcome::Fallback;
        }
        let Ok(input) = judge::read_input(&decl, &req) else {
            return PureReadOutcome::Fallback;
        };
        let Ok(mut power) =
            judge::judge_power_of_call_at(read, &decl, &actor, &Origin::Host, req.for_whom, &input)
        else {
            return PureReadOutcome::Fallback;
        };
        power.grant_basis = required_power::direct_owner_basis_for(
            read,
            &Origin::Host,
            &actor,
            req.for_whom,
            &power.holders,
        );
        let for_whom = req.for_whom.unwrap_or_else(|| actor.holder());
        let person = Some(for_whom)
            .filter(|h| h.kind == HolderKind::Person)
            .map(|h| h.id);
        let Ok(settings) = judge::settings_in_force(read, &row.owner, &power.chain, person) else {
            return PureReadOutcome::Fallback;
        };
        let readers: Vec<crate::view::Reader> = power
            .holders
            .iter()
            .map(|h| judge::scope_of(read, h, &power.role_table))
            .collect();
        let Ok(audience) = judge::audience_and_route(
            read,
            &decl,
            &input,
            &power.role_table,
            None,
            &self.public_places,
        ) else {
            return PureReadOutcome::Fallback;
        };
        if audience.route.is_some() {
            return PureReadOutcome::Fallback;
        }
        if row.entry.marks.contains(&VerbMark::RequiresReadSight)
            && !judge::effective_readers_cover_place(&readers, &audience.readers, &input.place)
        {
            return PureReadOutcome::Fallback;
        }
        let Ok(money) = judge::money(read, &decl, &input, &actor, &power) else {
            return PureReadOutcome::Fallback;
        };
        if !matches!(money, Money::None) {
            return PureReadOutcome::Fallback;
        }

        let mut judged = Judged {
            call: req.call,
            verb: decl,
            owner: row.owner.clone(),
            actor,
            for_whom,
            input,
            power,
            settings,
            readers,
            audience,
            wait: Waits::Go(GoBasis::Read),
            money,
            times,
            seq: read.snapshot.seq(),
        };

        if judged
            .project_fork_choice(read, std::convert::identity)
            .is_err()
        {
            return PureReadOutcome::Fallback;
        }
        let under = judged.under();
        // Daily app/agent Grant last-use row write must run on the single writer loop.
        if !last_uses(read, &under, times).is_empty() {
            return PureReadOutcome::Fallback;
        }

        // 5. Execute the pure read body over the narrowed view (applying optional deadline).
        let view = judged.view(read);
        let deadline_ms = postcard::from_bytes::<ActInput>(&req.input)
            .ok()
            .and_then(|frame| frame.deadline_ms);
        let started = if deadline_ms.is_some() || matches!(row.body, VerbBody::Pack(_)) {
            self.step_clock.as_ref().map(|clock| clock())
        } else {
            None
        };
        if matches!(row.body, VerbBody::Core(_))
            && let (Some(ms), Some(clock), Some(started)) =
                (deadline_ms, self.step_clock.as_ref(), started)
        {
            let end = started.saturating_add(ms.saturating_mul(1_000));
            view.end_reads_at(Arc::clone(clock), end);
        }
        let cx = judged.context();
        let output = match &row.body {
            VerbBody::Core(body) => {
                let facts = CoreFacts {
                    folded: &read.folded,
                    tables: &read.tables,
                    machine: read.machine,
                    copy: read.copy,
                    times,
                    signer: None,
                    large_bytes_of: &|key| read.snapshot.blobs_of_row(key),
                    children_in_vault: &|key, field| {
                        core_memory::children_of(&read.snapshot, key, field)
                    },
                    live_held_of: &|cat| core_pack::catalogue::live_held(&read.snapshot, cat),
                    called_by: None,
                    parent_fields: &self.parent_fields,
                    grant_basis: judged.power.grant_basis.clone(),
                    heard_rows: None,
                    person_labels_of: &|person| {
                        crate::types::person_labels_of(&read.snapshot, person)
                    },
                };
                let answer = body(&cx, &view, &req.input, &facts);
                let Ok(answer) = answer else {
                    return PureReadOutcome::Fallback;
                };
                if !answer.batch.is_empty() || !answer.acts.is_empty() {
                    return PureReadOutcome::Fallback;
                }
                answer.output
            }
            VerbBody::Pack(body) => {
                let owners: Vec<Id> = read.folded.owners().iter().map(|owner| owner.0).collect();
                let escaped = Cell::new(false);
                let calls = ReadOnlyCalls {
                    memory: view.memory(),
                    read,
                    settings: super::nested::Settings {
                        view: &view,
                        machine: read.machine,
                        pack: &row.owner,
                        place: judged.input.place,
                        actor: Some(judged.actor.holder()),
                        for_whom: Some(judged.for_whom),
                    },
                    escaped: &escaped,
                    owners,
                    readers: judged.readers.clone(),
                    audience: judged.audience.readers.clone(),
                    step_clock: self.step_clock.as_ref(),
                    started,
                    deadline_ms,
                };
                let Ok(mut answer) = body.call(&req.verb, &cx, &view, &req.input, &calls) else {
                    return PureReadOutcome::Fallback;
                };
                if escaped.get() {
                    return PureReadOutcome::Fallback;
                }
                let output = std::mem::take(&mut answer.output);
                if answer != core_pack_api::Answer::default() {
                    return PureReadOutcome::Fallback;
                }
                output
            }
            VerbBody::Sandboxed { .. }
            | VerbBody::Wasm { .. }
            | VerbBody::Organ { .. }
            | VerbBody::NotHere => {
                return PureReadOutcome::Fallback;
            }
        };

        // 6. Bind audience sources and fail closed on any snapshot fault or stopped store.
        let sources = view.sources();
        if judged
            .audience
            .bind_sources_with_read(read, &sources, times.authority)
            .is_err()
        {
            return PureReadOutcome::Fallback;
        }
        let served = view.served();
        let partial = view.reads_were_cut();
        // The caller receives the same ephemeral receipt as an inline plain read.
        let served_keys: Vec<RowKey> = served.into_iter().map(|s| s.key).collect();
        let all_readers: Vec<crate::view::Reader> = judged
            .readers
            .iter()
            .chain(&judged.audience.readers)
            .cloned()
            .collect();
        let versions_beside = versions_beside_for_served(
            &read.snapshot,
            &read.tables,
            &all_readers,
            &judged,
            &served_keys,
        );
        let id = commit::receipt_id(
            &read.snapshot,
            &read.machine,
            &req.call,
            ReceiptEnd::Applied,
        );
        let receipt = Receipt {
            id,
            call: req.call,
            verb: judged.verb.name,
            actor: judged.actor.holder(),
            for_whom: judged.for_whom,
            place: judged.input.place,
            at: times.recording,
            machine: read.machine,
            under,
            end: ReceiptEnd::Applied,
            word: None,
            changed: Vec::new(),
            acts: Vec::new(),
            outer: None,
            proved: judged.actor.how().map(|how| how.says().to_string()),
            made_with: None,
            carried: None,
            cost: None,
            partial,
            versions_beside,
        };
        PureReadOutcome::Done(CallAnswer::Done { output, receipt })
    }
}

/// Pure read-only [`CoreCalls`] adapter for eligible pack bodies.
///
/// Any escape attempt (nested verb call, port call, blob staging/reading, room membership query,
/// or turn-making-model lookup) sets `escaped` so [`GateReadView`] discards the probe and falls
/// back cleanly to the main Gate thread. Steady-clock elapsed time and read-deadline tightening
/// are pure over the act's narrowed view and execute off-loop without escaping.
struct ReadOnlyCalls<'a> {
    memory: crate::memory_door::ActMemory<'a>,
    read: &'a ReadState,
    settings: super::nested::Settings<'a>,
    escaped: &'a Cell<bool>,
    owners: Vec<Id>,
    readers: Vec<crate::view::Reader>,
    audience: Vec<crate::view::Reader>,
    step_clock: Option<&'a StepClock>,
    started: Option<u64>,
    deadline_ms: Option<u64>,
}

fn read_only_escape() -> Refusal {
    Refusal::new(
        crate::words::READ_WROTE,
        "off-loop pure read fell back to the Gate thread",
    )
}

impl CoreCalls for ReadOnlyCalls<'_> {
    fn memory(&self) -> &dyn core_rows::memory::MemoryCalls {
        &self.memory
    }
    fn setting_at_row(
        &self,
        key: &Name,
        kind: &Name,
        row: &RowKey,
        person: Option<Id>,
    ) -> Result<core_decls::setting::Value, Refusal> {
        self.settings.at_row(key, kind, row, person)
    }
    fn setting_at(&self, key: &Name, place: &Place) -> Result<core_decls::setting::Value, Refusal> {
        self.settings.at(key, place)
    }
    fn setting_of_person(
        &self,
        key: &Name,
        person: Id,
    ) -> Result<core_decls::setting::Value, Refusal> {
        self.settings.of_person(key, person, false)
    }
    fn setting_origin(&self, key: &Name) -> Result<core_pack_api::SettingOrigin, Refusal> {
        self.settings.origin(&self.read.folded, key, None)
    }
    fn setting_origin_for_machine(
        &self,
        key: &Name,
        machine: Id,
    ) -> Result<core_pack_api::SettingOrigin, Refusal> {
        self.settings.origin(&self.read.folded, key, Some(machine))
    }
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        Ok(self.owners.clone())
    }
    fn readers_cover_place(&self, place: &Place) -> bool {
        judge::effective_readers_cover_place(&self.readers, &self.audience, place)
    }
    fn signature_stands(&self, key: &[u8], message: &[u8], signature: &[u8]) -> Option<bool> {
        Some(core_secret::signing::verify_ed25519_raw(
            key, message, signature,
        ))
    }
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        self.escaped.set(true);
        InnerCall::Refused(read_only_escape())
    }
    fn call_as_caller(&self, verb: &Name, input: &[u8]) -> InnerCall {
        self.call_verb(verb, input)
    }
    fn forward(&self, verb: &Name, input: &[u8], _: &core_pack_api::Narrowing) -> InnerCall {
        self.call_verb(verb, input)
    }
    fn read_as_viewer(&self, _: &Name, _: &[u8]) -> Result<core_pack_api::ViewRead, Refusal> {
        self.escaped.set(true);
        Err(read_only_escape())
    }
    fn run_armers_program(&self, _: &core_pack_api::ArmersProgramCall) -> InnerCall {
        self.escaped.set(true);
        InnerCall::Refused(read_only_escape())
    }
    fn inner_outcome(&self, verb: &Name, input: &[u8]) -> Option<InnerCall> {
        Some(self.call_verb(verb, input))
    }
    fn call_window<'p>(
        &'p self,
        _: &Name,
        _: &[u8],
        _: &'p core_pack_api::leave::Plan,
        _: core_pack_api::leave::WaitMode,
    ) -> core_pack_api::leave::Window<'p, InnerCall> {
        self.escaped.set(true);
        core_pack_api::leave::Window::Unavailable
    }
    fn fill_window<'p>(
        &'p self,
        _: &PortCall,
        _: &[u8],
        _: Option<&BoundEnvelope>,
        _: &'p core_pack_api::leave::Plan,
        _: core_pack_api::leave::WaitMode,
    ) -> core_pack_api::leave::Window<'p, PortAnswer> {
        self.escaped.set(true);
        core_pack_api::leave::Window::Unavailable
    }
    fn preview_window(
        &self,
        _: &Name,
        _: &[u8],
        _: &core_pack_api::leave::Plan,
    ) -> Option<core_pack_api::leave::Report> {
        self.escaped.set(true);
        None
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        self.escaped.set(true);
        PortAnswer::Refused(read_only_escape())
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        self.escaped.set(true);
        Err(read_only_escape())
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        self.escaped.set(true);
        Err(read_only_escape())
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        self.escaped.set(true);
        Some(PortAnswer::Refused(read_only_escape()))
    }
    fn act_random(&self) -> Result<[u8; 32], Refusal> {
        self.escaped.set(true);
        Err(read_only_escape())
    }
    // Sub-millisecond precision would let a body time individual reads.
    fn act_spent_micros(&self) -> Result<u64, Refusal> {
        let now = self.step_clock.map(|clock| clock());
        match (self.started, now) {
            (Some(started), Some(now)) => Ok(now.saturating_sub(started) / 1_000 * 1_000),
            _ => Err(Refusal::new(
                core_pack_api::words::NO_ACT_TIME,
                "the host handed this vault no steady clock, so the time of an act is not measured",
            )),
        }
    }
    fn reads_end_by(&self, deadline_ms: Option<u64>) -> Option<u64> {
        let ms = [deadline_ms, self.deadline_ms]
            .into_iter()
            .flatten()
            .min()?;
        let clock = self.step_clock?;
        let end = self.started?.saturating_add(ms.saturating_mul(1_000));
        self.memory.act_view().end_reads_at(Arc::clone(clock), end);
        Some(ms)
    }
    fn wake_pause_current(&self, _: Id) -> bool {
        self.escaped.set(true);
        false
    }
    fn turn_making_model(&self, _: &RowKey) -> Option<String> {
        self.escaped.set(true);
        None
    }
    fn room_has_member(&self, _: Id, _: Id) -> bool {
        self.escaped.set(true);
        false
    }
    fn private_thread_has_member(&self, _: Id, _: Id) -> bool {
        self.escaped.set(true);
        false
    }
}

#[cfg(test)]
mod tests {
    use super::super::connection::tests::{at, open_bench};
    use super::*;
    use crate::call::tests::{args_frame, done, record, rooted::Caller::Owner};
    use crate::core_body::part_a::memory::{KindSelection, PUT_RECORD, READ_BY_KIND, SeenRow};
    use crate::core_body::part_b::vault as vault_verbs;
    use crate::open::vault_place;
    use crate::types::CallId;
    use core_people::Presented;
    use core_rows::scope::Moment;
    use core_secret::Signature;
    use proofs_host::openings::at as frame_at;

    fn record_frame(text: &str, origin: &[u8]) -> Vec<u8> {
        frame_at(vault_place(), &record(text, origin)).encode()
    }

    fn result(out: PureReadOutcome) -> (Vec<u8>, crate::types::Receipt) {
        let PureReadOutcome::Done(answer) = out else {
            panic!("pure read did not answer")
        };
        done(answer)
    }

    #[test]
    fn read_view_matches_gate_call_enforces_replay_and_rejects_writes() {
        let mut gate = open_bench();
        done(Owner.call(
            &mut gate,
            "seed",
            PUT_RECORD,
            record_frame("seeded-record", b"seed"),
            at(1050),
        ));
        let seq = gate.seq();
        let view = gate.read_view();
        assert_eq!(view.seq(), seq);
        assert!(view.is_offloadable_read(&READ_BY_KIND));

        let input = args_frame(&KindSelection {
            kind: Name::new("memory.record"),
            limit: 0,
        });
        let time = at(1100);
        let req = Owner.request(
            &gate,
            CallId::of(&[b"read-a"]),
            READ_BY_KIND,
            input.clone(),
            time,
        );
        let times = Times {
            recording: Moment(1_200),
            ..time
        };
        assert_eq!(
            view.challenge_for(req.call, times).message(),
            gate.challenge_for(req.call, times).message()
        );
        let (output, receipt) = result(view.eval_pure_read(req.clone(), time, time));
        let rows: Vec<SeenRow> = postcard::from_bytes(&output).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(gate.seq(), seq);
        let replay = gate
            .bind_key(req.call, &req.presented, time)
            .expect_err("read proof already spent");
        assert_eq!(replay.word, crate::words::CALL_ID_REUSED);
        assert!(matches!(
            view.eval_pure_read(req, time, time),
            PureReadOutcome::Fallback
        ));

        let (reference, inline) =
            done(Owner.call(&mut gate, "read-b", READ_BY_KIND, input.clone(), time));
        assert_eq!(output, reference);
        assert_eq!(receipt.verb, inline.verb);
        assert_eq!(receipt.actor, inline.actor);
        assert_eq!(receipt.proved, inline.proved);
        assert_eq!(receipt.end, inline.end);
        assert_eq!(receipt.partial, inline.partial);

        let receipts = args_frame(&vault_verbs::ReceiptsAsk {
            from: Moment(0),
            to: Moment(u64::MAX),
            after: None,
        });
        for (verb, frame, ms) in [
            (vault_verbs::RECEIPTS, receipts, 1125),
            (PUT_RECORD, record_frame("must fallback", b"w"), 1150),
        ] {
            assert!(!view.is_offloadable_read(&verb));
            let req = Owner.request(
                &gate,
                CallId::of(&[verb.as_str().as_bytes()]),
                verb,
                frame,
                at(ms),
            );
            assert!(matches!(
                view.eval_pure_read(req, at(ms), at(ms)),
                PureReadOutcome::Fallback
            ));
            assert_eq!(gate.seq(), seq);
        }

        let handshake = CallId::of(&[b"read-view-bind"]);
        let proof = gate.present_signing_key(handshake, at(1200)).unwrap();
        let bound = gate.bind_key(handshake, &proof, at(1200)).unwrap();
        let shared = Arc::new(view.clone());
        std::thread::scope(|threads| {
            let calls = [b"bound-a", b"bound-b"].map(|tag| {
                let view = shared.clone();
                let bound = bound.clone();
                let req = CallReq {
                    call: CallId::of(&[tag]),
                    verb: READ_BY_KIND,
                    input: input.clone(),
                    presented: Presented::Key {
                        key: bound.key(),
                        signature: Signature::from_stored(&[0]).unwrap(),
                    },
                    for_whom: None,
                    place: vault_place(),
                };
                threads.spawn(move || result(view.eval_pure_read_bound(&bound, req, at(1210))).0)
            });
            for call in calls {
                assert_eq!(call.join().unwrap(), reference);
            }
        });
        assert_eq!(gate.seq(), seq);
    }

    #[test]
    fn read_view_supports_pack_deadline_and_act_spent_without_fallback() {
        use crate::call::tests::rooted::{Vault, open_args};
        use core_pack_api::{
            Answer, BodyForm, CompiledBody, Declaration, HookOutcome, HookPoint, VerbDecl,
            VerbMark, Version,
        };
        use core_rows::store::{Batch, View};
        use std::sync::atomic::{AtomicU64, Ordering};

        struct Stepper(AtomicU64);
        impl crate::types::SteadyClock for Stepper {
            fn micros(&self) -> u64 {
                self.0.fetch_add(100_000, Ordering::Relaxed)
            }
        }

        struct DeadlineProbeBody;
        impl CompiledBody for DeadlineProbeBody {
            fn pin(&self) -> core_pack_api::Pin {
                probe_decl().pin()
            }
            fn call(
                &self,
                _name: &Name,
                _cx: &core_pack_api::ActContext,
                view: &dyn View,
                _input: &[u8],
                core: &dyn CoreCalls,
            ) -> Result<Answer, Refusal> {
                let bound = core.reads_end_by(Some(50));
                let spent = core.act_spent_micros()?;
                let cut = view.past_deadline();
                Ok(Answer {
                    output: postcard::to_allocvec(&(bound, spent, cut)).unwrap(),
                    batch: Batch::new(),
                    ..Answer::default()
                })
            }
            fn hook(
                &self,
                _hook: &Name,
                _cx: &core_pack_api::ActContext,
                _view: &dyn View,
                _point: &HookPoint,
            ) -> Result<Vec<HookOutcome>, Refusal> {
                Ok(Vec::new())
            }
        }

        fn probe_decl() -> Declaration {
            let mut d = Declaration::new(Name::new("deadline_probe"), Version::new(0, 1, 0));
            d.body = BodyForm::Compiled;
            let verb = VerbDecl::read(
                Name::new("deadline_probe.check"),
                Name::new("deadline_probe.in"),
                Name::new("deadline_probe.out"),
            );
            d.verbs = vec![verb];
            d.verb_marks = vec![(Name::new("deadline_probe.check"), VerbMark::ReadBeside)];
            d
        }

        let decl = probe_decl();
        let mut args = open_args(vec![decl.clone()], vec![Arc::new(DeadlineProbeBody)]);
        args.ports.steady = Some(Arc::new(Stepper(AtomicU64::new(1_000_000))));
        let vault = Vault::installed(args);
        let gate = vault.gate;
        let view = gate.read_view();
        let verb = Name::new("deadline_probe.check");
        assert!(view.is_offloadable_read(&verb));

        let time = at(1_100);
        let req = Owner.request(
            &gate,
            CallId::of(&[b"probe-offloop"]),
            verb,
            args_frame(&()),
            time,
        );
        let (output, receipt) = result(view.eval_pure_read(req, time, time));
        let (bound, spent, cut): (Option<u64>, u64, bool) = postcard::from_bytes(&output).unwrap();
        assert_eq!(bound, Some(50));
        assert_eq!(spent, 100_000);
        assert!(cut);
        assert!(receipt.partial);
    }
}
