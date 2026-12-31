//! The publication lock protects only the choice of a version. A call (including every
//! call made by its body) holds that version, never the lock, while judging or reading.

use super::*;
use core_pack_api::{CompiledBody, Declaration, Phase};
use core_rows::replica::CopyState;
use core_rows::scope::Moment;
use core_store::{ReadTrace, Snapshot, Store};
use std::cell::Cell;
use std::sync::{Arc, Mutex, PoisonError, RwLock, Weak};

#[derive(Clone)]
pub struct GateReadHandle {
    current: Arc<RwLock<Arc<PublishedReadState>>>,
}

/// A version pinned before dispatch. It cannot expose a raw snapshot or outlive the open vault.
#[derive(Clone)]
pub struct PinnedRead(Arc<PublishedReadState>);

#[derive(Clone)]
struct PublishedReadState {
    snapshot: Snapshot,
    folded: Arc<crate::folded::Folded>,
    tables: Arc<core_pack::Tables>,
    verbs: Arc<crate::verbs::VerbTable>,
    bodies: Arc<Vec<Arc<dyn CompiledBody + Send + Sync>>>,
    compiled: Arc<Vec<Declaration>>,
    copy: CopyState,
    machine: Id,
    boot: Id,
    public_places: Vec<Place>,
    serves_ok: Result<(), Refusal>,
    clock: Option<core_rows::time::StepClock>,
    index_space: Option<Id>,
    provider: core_secret::signing::MlDsa87ProviderId,
    reads_answered: crate::call::connection::ReadsAnswered,
    // Only for content-addressed bytes. Row membership and permission come from `snapshot`.
    // Dropping the Gate revokes the handle, without keeping the open Store alive.
    blobs: Weak<Store>,
}

#[derive(Debug)]
pub enum PureReadOutcome {
    Done {
        output: Vec<u8>,
        receipt: Receipt,
        partial: bool,
    },
    Refused(Refusal),
    NeedsGateThread,
}

impl Gate {
    /// Until the first worker attaches there is no extra snapshot keeping writer pages shared.
    pub fn read_handle(&self) -> GateReadHandle {
        self.read_handle
            .get_or_init(|| {
                let blobs = Arc::new(self.store.clone());
                let first = self.published_read_state(
                    Arc::downgrade(&blobs),
                    Arc::new(self.compiled.clone()),
                    Arc::new(self.bodies.clone()),
                );
                (
                    GateReadHandle {
                        current: Arc::new(RwLock::new(first)),
                    },
                    blobs,
                )
            })
            .0
            .clone()
    }

    fn published_read_state(
        &self,
        blobs: Weak<Store>,
        compiled: Arc<Vec<Declaration>>,
        bodies: Arc<Vec<Arc<dyn CompiledBody + Send + Sync>>>,
    ) -> Arc<PublishedReadState> {
        self.ports.attach_bodies(&self.verbs);
        Arc::new(PublishedReadState {
            snapshot: self.store.snapshot(),
            folded: self.folded.clone(),
            tables: self.tables.clone(),
            verbs: self.verbs.clone(),
            bodies,
            compiled,
            copy: self.copy,
            machine: self.machine,
            boot: self.boot,
            public_places: self.public_places.clone(),
            serves_ok: self.serves(),
            clock: self.ports.step_clock(),
            index_space: self.bound_index_space(),
            provider: self.mldsa87_status.serving,
            reads_answered: self.reads_answered.clone(),
            blobs,
        })
    }

    pub fn refresh_read_handle(&self) {
        let Some((handle, blobs)) = self.read_handle.get() else {
            return;
        };
        if self.publishing_deferred.get().is_some() {
            self.publishing_deferred.set(Some(true));
            return;
        }
        // The linked build never changes during an open. The active catalogue and verbs can.
        let old = handle.pin().0;
        let state = self.published_read_state(
            Arc::downgrade(blobs),
            old.compiled.clone(),
            old.bodies.clone(),
        );
        *handle
            .current
            .write()
            .unwrap_or_else(PoisonError::into_inner) = state;
    }

    /// A commit followed by a row fold or catalogue rebuild is one publication, not a
    /// snapshot of new rows under yesterday's authority followed by a correction.
    pub(crate) fn publish_after<T>(&mut self, update: impl FnOnce(&mut Self) -> T) -> T {
        if self.read_handle.get().is_none() || self.publishing_deferred.get().is_some() {
            return update(self);
        }
        self.publishing_deferred.set(Some(false));
        let result = update(self);
        if self.publishing_deferred.take() == Some(true) {
            self.refresh_read_handle();
        }
        result
    }
}

impl GateReadHandle {
    pub(crate) fn close(&self) {
        let mut current = self.current.write().unwrap_or_else(PoisonError::into_inner);
        let closed = Arc::make_mut(&mut current);
        closed.blobs = Weak::new();
        closed.serves_ok = Err(Refusal::new(crate::words::STALE, "the vault is closed"));
    }

    pub fn pin(&self) -> PinnedRead {
        PinnedRead(
            self.current
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .clone(),
        )
    }

    pub fn seq(&self) -> u64 {
        self.pin().seq()
    }

    pub fn try_call_pure_read(
        &self,
        req: &CallReq,
        times: Times,
        trace: Option<Arc<Mutex<ReadTrace>>>,
    ) -> PureReadOutcome {
        self.pin().try_call_pure_read(req, times, trace)
    }

    pub fn try_call_bound_read(
        &self,
        bound: &BoundKey,
        req: &CallReq,
        times: Times,
        trace: Option<Arc<Mutex<ReadTrace>>>,
    ) -> PureReadOutcome {
        self.pin().evaluate(req, Some(bound), times, trace)
    }
}

impl PinnedRead {
    pub fn seq(&self) -> u64 {
        self.0.snapshot.seq()
    }

    pub fn try_call_pure_read(
        &self,
        req: &CallReq,
        times: Times,
        trace: Option<Arc<Mutex<ReadTrace>>>,
    ) -> PureReadOutcome {
        self.evaluate(req, None, times, trace)
    }

    fn evaluate(
        &self,
        req: &CallReq,
        bound: Option<&BoundKey>,
        times: Times,
        trace: Option<Arc<Mutex<ReadTrace>>>,
    ) -> PureReadOutcome {
        let state = &self.0;
        let Some(blobs) = state.blobs.upgrade() else {
            return PureReadOutcome::Refused(Refusal::new(
                crate::words::STALE,
                "the vault is closed",
            ));
        };
        let mut snapshot = state.snapshot.clone();
        if let Some(trace) = trace {
            snapshot.attach_trace(trace);
        }
        let read = ReadState {
            snapshot,
            folded: state.folded.clone(),
            tables: state.tables.clone(),
            verbs: state.verbs.clone(),
            machine: state.machine,
            copy: state.copy,
            times,
        };
        let deferred = Cell::new(false);
        let worker = Worker {
            state,
            read: &read,
            depth: 0,
            deferred: &deferred,
            blobs: &blobs,
        };
        let answer = core_secret::signing::with_mldsa87_provider(state.provider, || {
            worker.evaluate(
                req,
                Origin::Host,
                FirstProof::default(),
                bound,
                FromOuter::default(),
                &mut None,
            )
        });
        if deferred.get() {
            return PureReadOutcome::NeedsGateThread;
        }
        if let Some(err) = read.snapshot.fault() {
            return PureReadOutcome::Refused(err);
        }
        match answer {
            Ok((output, receipt)) => PureReadOutcome::Done {
                output,
                partial: receipt.partial,
                receipt,
            },
            Err(err) => PureReadOutcome::Refused(err),
        }
    }
}

/// The only facts needed from the open instance during admission and power selection.
pub(crate) trait Authority {
    fn boot(&self) -> Id;
    fn asked_at(&self) -> Option<(CallId, Moment)>;
    fn public_places(&self) -> &[Place];
    fn parent_fields(&self, read: &ReadState) -> Vec<(Name, String)>;
    fn acting_key(&self, read: &ReadState, actor: &ProvedActor) -> Option<core_secret::PublicKey>;
    fn question_vector(
        &self,
        place: Place,
        question: &str,
        within_ms: u64,
    ) -> Option<(Vec<f32>, Id)>;
    fn bound_index_space(&self) -> Option<Id>;
}

impl Authority for Gate {
    fn boot(&self) -> Id {
        self.boot
    }
    fn asked_at(&self) -> Option<(CallId, Moment)> {
        self.asked_at
    }
    fn public_places(&self) -> &[Place] {
        &self.public_places
    }
    fn parent_fields(&self, read: &ReadState) -> Vec<(Name, String)> {
        crate::tables::parent_fields(self, &read.tables)
    }
    fn acting_key(&self, read: &ReadState, actor: &ProvedActor) -> Option<core_secret::PublicKey> {
        sign::acting_key(self, read, actor)
    }
    fn question_vector(
        &self,
        place: Place,
        question: &str,
        within_ms: u64,
    ) -> Option<(Vec<f32>, Id)> {
        Gate::question_vector(self, place, question, within_ms)
    }
    fn bound_index_space(&self) -> Option<Id> {
        Gate::bound_index_space(self)
    }
}

/// One call stack, with no Gate, writer, signing keys or outside ports. A body cannot
/// swallow a request to switch to the writer: `deferred` belongs to the whole stack.
#[derive(Clone, Copy)]
pub(super) struct Worker<'a> {
    state: &'a PublishedReadState,
    pub(super) read: &'a ReadState,
    depth: u8,
    pub(super) deferred: &'a Cell<bool>,
    pub(super) blobs: &'a Store,
}

impl std::ops::Deref for Worker<'_> {
    type Target = ReadState;
    fn deref(&self) -> &ReadState {
        self.read
    }
}

impl Authority for Worker<'_> {
    fn boot(&self) -> Id {
        self.state.boot
    }
    fn asked_at(&self) -> Option<(CallId, Moment)> {
        None
    }
    fn public_places(&self) -> &[Place] {
        &self.state.public_places
    }
    fn parent_fields(&self, read: &ReadState) -> Vec<(Name, String)> {
        crate::tables::linked_parent_fields(&self.state.compiled, &read.tables)
    }
    // A read never signs drafts. Routes requiring signing stay on the writer.
    fn acting_key(&self, _: &ReadState, _: &ProvedActor) -> Option<core_secret::PublicKey> {
        None
    }
    fn question_vector(&self, _: Place, _: &str, _: u64) -> Option<(Vec<f32>, Id)> {
        if self.state.index_space.is_some() {
            self.deferred.set(true);
        }
        None
    }
    fn bound_index_space(&self) -> Option<Id> {
        self.state.index_space
    }
}

impl Worker<'_> {
    pub(super) fn compiled(&self) -> &[Declaration] {
        &self.state.compiled
    }
    pub(super) fn clock(&self) -> Option<core_rows::time::StepClock> {
        self.state.clock.clone()
    }
    pub(super) fn defer(&self) -> Refusal {
        self.deferred.set(true);
        Refusal::new(crate::words::READ_WROTE, "the call needs the Gate thread")
    }

    fn eligible(&self, req: &CallReq) -> bool {
        let read = self.read;
        if self.deferred.get() || commit::find_call(&read.snapshot, &req.call).is_some() {
            return false;
        }
        let Some(row) = read.verbs.get(&req.verb) else {
            return true;
        };
        let decl = &row.entry.decl;
        subscription::is_pure_read_decl(&read.tables, decl)
            && decl.ports.is_empty()
            && row.entry.room_seat.is_none()
            && [Phase::Before, Phase::After]
                .into_iter()
                .all(|phase| read.tables.hooks_on(&req.verb, phase).next().is_none())
            && match &row.body {
                VerbBody::NotHere
                | VerbBody::Sandboxed { .. }
                | VerbBody::Wasm { .. }
                | VerbBody::Organ { .. } => false,
                VerbBody::Core(_) => {
                    hands::route_of(&req.verb, read.folded.rooted).is_none()
                        && req.verb != crate::core_body::part_a::memory::OPEN_HELD
                        && req.verb != crate::core_body::part_b::replica_versions::VERSIONS_BESIDE
                }
                VerbBody::Pack(_) => {
                    !session_evidence::needs_reply_reconstruction(&row.owner, &req.verb)
                }
            }
    }

    #[inline(never)]
    fn evaluate(
        &self,
        req: &CallReq,
        origin: Origin,
        first: FirstProof,
        bound: Option<&BoundKey>,
        outer: FromOuter,
        inside: &mut Option<InnerRead>,
    ) -> Result<(Vec<u8>, Receipt), Refusal> {
        if !self.eligible(req) {
            return Err(self.defer());
        }
        let read = self.read;
        self.state.serves_ok.clone()?;
        crate::meter::at_entry(None, &read.snapshot, req.call)?;
        let flight = flight_of_with_outer(
            self,
            read,
            req.clone(),
            origin,
            first,
            bound,
            outer,
            read.times,
        )
        .map_err(|turned| match turned.answer {
            CallAnswer::Refused { refusal, .. } => refusal,
            _ => self.defer(),
        })?;
        // A host caller proof signs the same challenge `Gate::bind_key` verifies: record it
        // immediately upon proof acceptance so neither a concurrent handshake nor a replay after
        // Done or post-proof Refused can bind a connection from this call's proof.
        if matches!(flight.origin, Origin::Host) {
            self.state
                .reads_answered
                .keep(flight.call, read.times.authority);
        }
        let flight = admit_fresh(read, flight).map_err(|turned| match turned.answer {
            CallAnswer::Refused { refusal, .. } => refusal,
            _ => self.defer(),
        })?;
        self.run(Box::new(flight), inside)
    }

    #[inline(never)]
    fn run(
        &self,
        f: Box<Flight>,
        inside: &mut Option<InnerRead>,
    ) -> Result<(Vec<u8>, Receipt), Refusal> {
        let read = self.read;
        let times = read.times;
        let (judged, cut, _) = match judge_flight_base(self, read, &f) {
            Ok(result) => result,
            Err(required_power::JudgePowerOutcome::Refused(err)) => {
                if err.word == core_grant::words::MISSING_POWER
                    && matches!(f.origin, Origin::Host)
                    && let VerbBody::Pack(body) = &f.row.body
                    && let Ok(input) = judge::read_input(&f.row.entry.decl, &f.as_request())
                    && body.made_on(&f.row.entry.decl.name, &input.args).is_some()
                {
                    return Err(self.defer());
                }
                return Err(err);
            }
            Err(required_power::JudgePowerOutcome::Shortfall(sf))
                if matches!(f.origin, Origin::Nested { .. })
                    && f.from_outer.program_opening.is_none() =>
            {
                return Err(sf.refusal);
            }
            Err(_) => return Err(self.defer()),
        };
        let under = judged.under();
        if cut.is_some()
            || judged.audience.route.is_some()
            || shallow_read::needs_peer(read, &f, &judged)
            || !super::last_uses(read, &under, times).is_empty()
        {
            return Err(self.defer());
        }
        let view = body_view(read, &f, &judged, None, self.public_places());
        let deadline = postcard::from_bytes::<core_pack_api::ActInput>(&f.input)
            .ok()
            .and_then(|frame| frame.deadline_ms);
        let mut nested = Vec::new();
        let mut read_bytes = false;
        let answer = match &f.row.body {
            VerbBody::Core(body) => {
                if let (Some(ms), Some(clock)) = (deadline, self.clock()) {
                    let end = clock().saturating_add(ms.saturating_mul(1_000));
                    view.end_reads_at(clock, end);
                }
                let signer = self.acting_key(read, &judged.actor);
                let parent_fields = self.parent_fields(read);
                let facts = CoreFacts {
                    folded: &read.folded,
                    tables: &read.tables,
                    machine: read.machine,
                    copy: read.copy,
                    times,
                    signer,
                    large_bytes_of: &|key| read.snapshot.blobs_of_row(key),
                    children_in_vault: &|key, field| {
                        core_memory::children_of(&read.snapshot, key, field)
                    },
                    live_held_of: &|row| core_pack::catalogue::live_held(&read.snapshot, row),
                    called_by: f.from_outer.by_pack.as_ref(),
                    parent_fields: &parent_fields,
                    grant_basis: judged.power.grant_basis.clone(),
                    heard_rows: f.effective_heard_rows(),
                    person_labels_of: &|person| {
                        crate::types::person_labels_of(&read.snapshot, person)
                    },
                };
                declared_core_body(
                    self, read, &f, &judged, &view, None, deadline, *body, &facts,
                )
                .and_then(|answer| {
                    if !answer.acts.is_empty() || !answer.batch.is_empty() {
                        return Err(self.defer());
                    }
                    Ok((answer.output, None))
                })
            }
            VerbBody::Pack(body) => nested::read_pack(
                self,
                &f,
                &judged,
                &view,
                body.as_ref(),
                deadline,
                &mut nested,
                &mut read_bytes,
            ),
            _ => return Err(self.defer()),
        };
        let sources = InnerRead::joined(view.sources(), &nested);
        let served: Vec<RowKey> = view
            .served()
            .into_iter()
            .map(|s| s.key)
            .chain(nested.iter().flat_map(|r| r.served.iter().cloned()))
            .collect();
        if self.depth > 0 && (answer.is_ok() || nested::view_read::in_view_read()) {
            let own = view.served_floor();
            *inside = Some(InnerRead {
                served: served.clone(),
                sources: sources.clone(),
                read_bytes,
                floor: crate::types::served_floor(
                    [],
                    nested
                        .iter()
                        .map(|r| r.floor.as_ref())
                        .chain([own.as_ref()]),
                ),
                held_from_helper: view.held_from_helper()
                    || nested.iter().any(|r| r.held_from_helper),
            });
        }
        let profile =
            || crate::tables::disclosure_profile_in_force(&read.snapshot, &read.tables.keys);
        let (output, word) = answer.map_err(|err| {
            clamp_outer_audience_refusal(profile, &judged, &view, &nested, times, err)
        })?;
        judged
            .audience
            .bind_sources_with_profile(&sources, times.authority, profile())?;
        let word = receipt_word(&read.snapshot, &judged, word)?;
        let header = f.header(judged.input.place, under);
        let readers: Vec<_> = judged
            .readers
            .iter()
            .chain(&judged.audience.readers)
            .cloned()
            .collect();
        let receipt = Receipt {
            id: commit::receipt_id(&read.snapshot, &read.machine, &f.call, ReceiptEnd::Applied),
            call: f.call,
            verb: header.verb,
            actor: header.actor,
            for_whom: header.for_whom,
            place: header.place,
            at: times.recording,
            machine: read.machine,
            under: header.under,
            end: ReceiptEnd::Applied,
            word,
            changed: Vec::new(),
            acts: Vec::new(),
            outer: match f.origin {
                Origin::Nested { outer, .. } => Some(outer),
                _ => None,
            },
            proved: header.proved.map(|how| how.says().to_string()),
            made_with: None,
            carried: None,
            cost: None,
            partial: view.reads_were_cut(),
            versions_beside: versions_beside_for_served(
                &read.snapshot,
                &read.tables,
                &readers,
                &judged,
                &served,
            ),
        };
        Ok((output, receipt))
    }

    #[inline(never)]
    pub(super) fn run_nested_read_only(
        &self,
        prepared: Box<nested::PreparedNested>,
    ) -> Box<NestedOutcome> {
        if self.depth >= nested::MAX_NESTED {
            return nested_too_deep(&prepared.req.verb);
        }
        let nested::PreparedNested {
            req,
            origin,
            of_first,
            from_outer,
        } = *prepared;
        let inner = Worker {
            depth: self.depth + 1,
            ..*self
        };
        let mut read_inside = None;
        let answer =
            match inner.evaluate(&req, origin, of_first, None, from_outer, &mut read_inside) {
                Ok((output, receipt)) => CallAnswer::Done { output, receipt },
                Err(err) => unstored(err),
            };
        Box::new(NestedOutcome {
            answer,
            read_inside,
            not_at_hand: None,
        })
    }
}
