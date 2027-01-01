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
        bound.resolve_for_read(&read, self.boot).map(drop)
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

        // 1. Pre-proof vault & verb admission (refusals here write nothing in Gate::call).
        if let Err(refusal) = vault_serves_verb(read, false) {
            return PureReadOutcome::Refused {
                answer: CallAnswer::Refused {
                    refusal,
                    receipt: None,
                },
                disconnect: false,
            };
        }
        let Some(row) = read.verbs.get(&req.verb).cloned() else {
            return PureReadOutcome::Refused {
                answer: CallAnswer::Refused {
                    refusal: Refusal::new(
                        crate::words::NO_SUCH_VERB,
                        format!("no verb {} is in the table of verbs", req.verb),
                    ),
                    receipt: None,
                },
                disconnect: false,
            };
        };
        if let Err(refusal) =
            callers_admit_at(&row.entry.decl, &row.owner, &Origin::Host, false, false)
        {
            return PureReadOutcome::Refused {
                answer: CallAnswer::Refused {
                    refusal,
                    receipt: None,
                },
                disconnect: false,
            };
        }
        if !self.is_offloadable_row(&row) {
            return PureReadOutcome::Fallback;
        }

        // 2. Caller authentication (pre-proof refusals write nothing in Gate::call).
        let actor = match bound {
            Some(bound) => match bound.resolve_for_read(read, self.boot) {
                Ok(actor) => actor,
                Err(refusal) => {
                    return PureReadOutcome::Refused {
                        answer: CallAnswer::Refused {
                            refusal,
                            receipt: None,
                        },
                        disconnect: true,
                    };
                }
            },
            None => {
                let challenge = self.challenge_for(req.call, asked);
                match judge::prove_actor(read, &req, &Origin::Host, &challenge) {
                    Ok(actor) => actor,
                    Err(refusal) => {
                        return PureReadOutcome::Refused {
                            answer: CallAnswer::Refused {
                                refusal,
                                receipt: None,
                            },
                            disconnect: false,
                        };
                    }
                }
            }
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

        // 4. Full Gate judgement: any post-proof refusal must commit a GA-1 refusal receipt
        //    on the main writer loop, so fall back cleanly on any Err.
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
        if let (Some(ms), Some(clock)) = (deadline_ms, self.step_clock.as_ref()) {
            let end = clock().saturating_add(ms.saturating_mul(1_000));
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
/// turn-making-model lookup, or explicit deadline hook) sets `escaped` so [`GateReadView`]
/// discards the probe and falls back cleanly to the main Gate thread.
struct ReadOnlyCalls<'a> {
    memory: crate::memory_door::ActMemory<'a>,
    read: &'a ReadState,
    settings: super::nested::Settings<'a>,
    escaped: &'a Cell<bool>,
    owners: Vec<Id>,
    readers: Vec<crate::view::Reader>,
    audience: Vec<crate::view::Reader>,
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
    fn act_spent_micros(&self) -> Result<u64, Refusal> {
        self.escaped.set(true);
        Err(read_only_escape())
    }
    fn reads_end_by(&self, _: Option<u64>) -> Option<u64> {
        self.escaped.set(true);
        None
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
    use crate::core_body::part_a::memory::{
        KindSelection, PUT_RECORD, PutRecordInput, READ_BY_KIND, SeenRow,
    };
    use crate::core_body::part_b::vault as vault_verbs;
    use crate::types::CallId;
    use core_people::Presented;
    use core_rows::scope::Moment;
    use core_secret::Signature;

    #[test]
    fn read_view_matches_gate_challenge_and_installed_host_moments() {
        use core_pack_api::{ContentHash, HookAt, HookDecl, HostMoment, OutcomeKind};

        let mut gate = open_bench();
        let observer = |owner, moment| core_pack::HookEntry {
            owner,
            decl: HookDecl {
                name: Name::new("observer.open"),
                at: HookAt::Host {
                    moment,
                    phase: Phase::Before,
                },
                actors: Vec::new(),
                priority: 0,
                outcomes: vec![OutcomeKind::Continue],
            },
            tie: ContentHash::of(b"observer"),
        };
        Arc::make_mut(&mut gate.tables).hooks.extend([
            observer(core_pack::CORE, HostMoment::SessionOpen),
            observer(Name::new("uninstalled"), HostMoment::Wake),
            observer(core_pack::CORE, HostMoment::SessionOpen),
        ]);
        let view = gate.read_view();
        let call = CallId::of(&[b"view challenge"]);
        let times = Times {
            recording: Moment(1_200),
            ..at(1_100)
        };
        assert_eq!(
            view.challenge_for(call, times).message(),
            gate.challenge_for(call, times).message()
        );
        assert_eq!(view.active_host_moments(), gate.active_host_moments());
    }

    fn assert_send_sync<T: Clone + Send + Sync>() {}

    #[test]
    fn read_view_matches_gate_call_enforces_replay_and_rejects_writes() {
        assert_send_sync::<GateReadView>();

        let mut gate = open_bench();
        // Seed one record so the pure read exercises real serialized row output and served keys.
        let seed_call = CallId::of(&[b"read-view-seed"]);
        let seed_presented = gate.present_signing_key(seed_call, at(1_050)).unwrap();
        let seed_input = ActInput {
            place: Some(core_vault::log::log_place()),
            args: postcard::to_allocvec(&PutRecordInput {
                kind: Name::new("memory.record"),
                text: "seeded-record".into(),
                fields: Default::default(),
                source: core_rows::memory::Source::UserStated,
                level: 0,
                written_from: Vec::new(),
                origin: b"seed".to_vec(),
                occurred: None,
            })
            .unwrap(),
            ..ActInput::default()
        }
        .encode();
        let seed_ans = gate.call(
            CallReq {
                call: seed_call,
                verb: PUT_RECORD,
                input: seed_input,
                presented: seed_presented,
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            at(1_050),
        );
        assert!(
            matches!(seed_ans, CallAnswer::Done { .. }),
            "seed put_record must succeed: {seed_ans:?}"
        );

        let seq_before = gate.seq();
        let view = gate.read_view();
        assert_eq!(view.seq(), seq_before);
        assert!(view.is_offloadable_read(&READ_BY_KIND));
        assert!(
            !view.is_offloadable_read(&vault_verbs::RECEIPTS),
            "privileged ActPowerDescriptor verbs must not offload"
        );
        assert!(!view.is_offloadable_read(&PUT_RECORD));

        let ask = KindSelection {
            kind: Name::new("memory.record"),
            limit: 0,
        };
        let input = ActInput {
            args: postcard::to_allocvec(&ask).unwrap(),
            ..ActInput::default()
        }
        .encode();

        // 1. Pure read matches Gate::call byte-for-byte on output and receipt fields.
        let call_a = CallId::of(&[b"read-view-a"]);
        let presented_a = gate.present_signing_key(call_a, at(1_100)).unwrap();
        let req_a = CallReq {
            call: call_a,
            verb: READ_BY_KIND,
            input: input.clone(),
            presented: presented_a.clone(),
            for_whom: None,
            place: core_vault::log::log_place(),
        };
        let PureReadOutcome::Done(CallAnswer::Done {
            output: off_out,
            receipt: off_receipt,
        }) = view.eval_pure_read(req_a.clone(), at(1_100), at(1_100))
        else {
            panic!("expected PureReadOutcome::Done for memory.read_by_kind");
        };
        let seen_rows: Vec<SeenRow> = postcard::from_bytes(&off_out).unwrap();
        assert_eq!(seen_rows.len(), 1);
        assert_eq!(
            gate.seq(),
            seq_before,
            "off-loop read must not mutate Store"
        );

        // Replay of the answered pure read's handshake to bind_key MUST be rejected.
        let replay = gate.bind_key(call_a, &presented_a, at(1_100));
        assert!(
            replay.is_err(),
            "bind_key must reject replayed pure read proof"
        );

        assert!(matches!(
            view.eval_pure_read(req_a, at(1_100), at(1_100)),
            PureReadOutcome::Fallback
        ));

        let call_b = CallId::of(&[b"read-view-b"]);
        let presented_b = gate.present_signing_key(call_b, at(1_100)).unwrap();
        let CallAnswer::Done {
            output: gate_out,
            receipt: gate_receipt,
        } = gate.call(
            CallReq {
                call: call_b,
                verb: READ_BY_KIND,
                input: input.clone(),
                presented: presented_b,
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            at(1_100),
        )
        else {
            panic!("expected Gate::call Done");
        };
        assert_eq!(off_out, gate_out);
        assert_eq!(off_receipt.verb, gate_receipt.verb);
        assert_eq!(off_receipt.actor, gate_receipt.actor);
        assert_eq!(off_receipt.proved, gate_receipt.proved);
        assert_eq!(off_receipt.end, gate_receipt.end);
        assert_eq!(off_receipt.partial, gate_receipt.partial);

        // 2. Privileged ActPowerDescriptor read verbs always fall back with zero mutations.
        let receipts_call = CallId::of(&[b"read-view-privileged-receipts"]);
        let receipts_presented = gate.present_signing_key(receipts_call, at(1_125)).unwrap();
        let receipts_input = ActInput {
            args: postcard::to_allocvec(&vault_verbs::ReceiptsAsk {
                from: Moment(0),
                to: Moment(u64::MAX),
                after: None,
            })
            .unwrap(),
            ..ActInput::default()
        }
        .encode();
        let receipts_out = view.eval_pure_read(
            CallReq {
                call: receipts_call,
                verb: vault_verbs::RECEIPTS,
                input: receipts_input,
                presented: receipts_presented,
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            at(1_125),
            at(1_125),
        );
        assert!(
            matches!(receipts_out, PureReadOutcome::Fallback),
            "privileged ActPowerDescriptor verb must fall back to the Gate thread"
        );
        assert_eq!(gate.seq(), seq_before);

        // 3. Write verb always falls back with zero mutations.
        let write_call = CallId::of(&[b"read-view-write"]);
        let write_presented = gate.present_signing_key(write_call, at(1_150)).unwrap();
        let write_input = ActInput {
            place: Some(core_vault::log::log_place()),
            args: postcard::to_allocvec(&PutRecordInput {
                kind: Name::new("memory.record"),
                text: "must fallback".into(),
                fields: Default::default(),
                source: core_rows::memory::Source::UserStated,
                level: 0,
                written_from: Vec::new(),
                origin: b"w".to_vec(),
                occurred: None,
            })
            .unwrap(),
            ..ActInput::default()
        }
        .encode();
        let write_out = view.eval_pure_read(
            CallReq {
                call: write_call,
                verb: PUT_RECORD,
                input: write_input,
                presented: write_presented,
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            at(1_150),
            at(1_150),
        );
        assert!(matches!(write_out, PureReadOutcome::Fallback));
        assert_eq!(gate.seq(), seq_before);

        // 4. Bound-key read succeeds identically across concurrent evaluations.
        let bind_call = CallId::of(&[b"read-view-bind"]);
        let bind_presented = gate.present_signing_key(bind_call, at(1_200)).unwrap();
        let bound = gate
            .bind_key(bind_call, &bind_presented, at(1_200))
            .unwrap();
        let unsigned = Signature::from_stored(&[0]).unwrap();
        let bound_req = CallReq {
            call: CallId::of(&[b"read-view-bound-call"]),
            verb: READ_BY_KIND,
            input,
            presented: Presented::Key {
                key: bound.key(),
                signature: unsigned,
            },
            for_whom: None,
            place: core_vault::log::log_place(),
        };
        let PureReadOutcome::Done(CallAnswer::Done {
            output: bound_out, ..
        }) = view.eval_pure_read_bound(&bound, bound_req, at(1_210))
        else {
            panic!("expected PureReadOutcome::Done for bound pure read");
        };
        assert_eq!(bound_out, gate_out);
    }
}
