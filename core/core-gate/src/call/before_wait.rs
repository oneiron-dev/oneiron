//! Read-only pre-wait opening checks and `reaches` earlier-exit binding:
//!
//! 1. Core pre-wait probe ([`check_core`], [`probe_core`]): before `Waits::Ask` creates an ask,
//!    held act, launch draft, or money hold for a keyed core write whose Owner-access decision is
//!    `Closed`, runs the pure `CoreVerbFn` body on a disposable fresh narrowed view inside one
//!    `closed_write::Exit` so a bound `gate.opening_required` denial refuses immediately with zero
//!    wait artifacts.
//! 2. Pack pre-wait probe ([`check_pack`]): before `Waits::Ask` holds a fresh keyed pack write
//!    whose Owner-access decision is `Closed`, runs [`CompiledBody::before_wait`] against a
//!    strictly read-only `CoreCalls` implementation with a poison latch. Any forbidden call
//!    (mutating Memory move, nested call, port, blob, random/time, effect, grant-binding, etc.)
//!    refuses and poisons the probe so its result is discarded even if caught.
//! 3. Earlier exit on `reaches` ([`bind_reaches_error`]): when a keyed core write returns a
//!    terminal `Err(orig_err)` from `core_body::reaches` inside `_reaching` before `Go`'s exit or
//!    `Waits::Ask`, re-runs the pure direct core body under its own `closed_write::Exit` after
//!    `_reaching` has ended and replaces `orig_err` ONLY when the pre-binding refusal matches
//!    `orig_err` (same `word` and `why`) and binds to `gate.opening_required`.
//!
//! Only a bound `gate.opening_required` refusal survives (`closed_write::Exit::of` verified via
//! `closed_write::opening_key`). Every `Ok`, unsignalled `Err`, poisoned probe, check-only or
//! no-check `Err`, altered-`why` `Err`, and fabricated `gate.opening_required` is discarded along
//! with all temporary reads, outputs, batches, drafts, and tracker state so the original path
//! proceeds untouched.

use super::nested::bound_place;
use super::{Flight, closed_write, hands, owner_access, run_cut, sign};
use crate::Gate;
use crate::judge::{Judged, Waits};
use crate::types::{CoreFacts, CoreVerbFn, Origin, ReadState, Receipt, ReceiptId};
use crate::verbs::VerbBody;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_decls::grant::{Holder, OwnerAccess};
use core_decls::setting::Value;
use core_gate_read::opening::REQUEST_OPENING;
use core_pack_api::body::{AgentRun, ChildLayout};
use core_pack_api::leave::{Plan, Report, WaitMode, Window};
use core_pack_api::outside::named;
use core_pack_api::run_evidence::{EvidenceRef, ProducerFact, RunPage, RunWindow};
use core_pack_api::{
    ActContext, ActRun, BoundEnvelope, CarrySessionId, ChildPick, CompiledBody, CoreCalls,
    InnerCall, ModelOfAct, Narrowing, PortAnswer, PortCall, SettingOrigin, VerbMark,
};
use core_rows::act::MadeWith;
use core_rows::document::{DocumentId, DocumentRead, TextChange, TextCursor, Version};
use core_rows::layout::{CutWritten, DocumentCut, DocumentEdits, LayoutChange, LayoutRead};
use core_rows::memory::{
    ByClocks, ClaimId, EntityId, Filter, Found, LayoutOn, MemoryCalls, NewClaim, NewEdge,
    NewEntity, NewRecord, Newest, Query, RecordId, Seen, Source, SourcesOf, SourcesSeen,
    WriteContext, Writer,
};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, BlobHash, ByteRange, Draft, KindDecl, Row, RowKey, View};
use std::cell::Cell;

/// Runs the read-only pre-wait opening probe for a fresh core write that would wait (`Waits::Ask`)
/// on a keyed `owner_open` verb whose current Owner-access decision is `Closed`.
pub(super) fn check_core(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    active_cut: Option<&run_cut::ActiveCut>,
) -> Result<(), Refusal> {
    if !matches!(judged.wait, Waits::Ask { .. }) {
        return Ok(());
    }
    probe_core(gate, read, f, judged, active_cut)
}

/// Core pre-wait probe shared with `body_would_answer` (where `judged.wait` is not yet assigned
/// even though Check-in already answered `Waits::Ask`): checks eligibility, runs the pure
/// `CoreVerbFn` on a disposable narrowed view with actual public signing eligibility
/// (`sign::acting_key`) and `OwnerAccess::Closed`, and surfaces ONLY a bound `gate.opening_required`
/// refusal.
pub(super) fn probe_core(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    active_cut: Option<&run_cut::ActiveCut>,
) -> Result<(), Refusal> {
    let Some(body) = eligible_core_body(read, f, judged) else {
        return Ok(());
    };
    run_core_under_exit(gate, read, f, judged, active_cut, body, |res, exit| {
        let bound = exit.of(res.map(|_| ()));
        match bound {
            Err(refusal) if closed_write::opening_key(&refusal, &judged.verb.name).is_some() => {
                Err(refusal)
            }
            Ok(()) | Err(_) => Ok(()),
        }
    })
}

/// Earlier-exit binding for `core_body::reaches` (`_reaching`) errors: MUST be called only AFTER
/// `_reaching`'s `BoundRun` has been dropped and ONLY on `Err(orig_err)` (never on `Ok(reached)`).
///
/// Re-runs the pure direct core body on this exact frame under its own `closed_write::Exit` and
/// replaces `orig_err` ONLY when the pre-binding refusal returned by the body matches `orig_err`
/// (same `word` and `why`) AND `exit.of(Err(raw))` binds to `gate.opening_required` for this verb.
/// Otherwise returns `orig_err` completely unchanged.
pub(super) fn bind_reaches_error(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    active_cut: Option<&run_cut::ActiveCut>,
    orig_err: Refusal,
) -> Refusal {
    let Some(body) = eligible_core_body(read, f, judged) else {
        return orig_err;
    };
    run_core_under_exit(gate, read, f, judged, active_cut, body, |res, exit| {
        let Err(raw) = res else {
            return None;
        };
        if raw.word != orig_err.word || raw.why != orig_err.why {
            return None;
        }
        match exit.of(Err(raw)) {
            Err(refusal) if closed_write::opening_key(&refusal, &judged.verb.name).is_some() => {
                Some(refusal)
            }
            Ok(()) | Err(_) => None,
        }
    })
    .unwrap_or(orig_err)
}

/// Runs the read-only pre-wait opening probe for a fresh pack write that would wait (`Waits::Ask`)
/// on a keyed `owner_open` verb whose current Owner-access decision is `Closed`.
pub(super) fn check_pack(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    active_cut: Option<&run_cut::ActiveCut>,
    body: &dyn CompiledBody,
) -> Result<(), Refusal> {
    if f.went_on_before()
        || !judged.verb.is_write()
        || !matches!(judged.wait, Waits::Ask { .. })
        || judged.verb.name == REQUEST_OPENING
    {
        return Ok(());
    }
    if !owner_access::opening_would_open(read, &judged.verb.name)
        || owner_access::decide(read, f, judged) != OwnerAccess::Closed
    {
        return Ok(());
    }
    let view = run_cut::apply_sight(judged.view(read), active_cut);
    let poisoned = Cell::new(false);
    let bound = {
        let ro_core = PackProbeCalls::new(gate, read, f, judged, active_cut, &view, &poisoned);
        let exit = closed_write::Exit::open(read, &judged.verb);
        let res = body.before_wait(
            &judged.verb.name,
            &judged.context(),
            &view,
            &f.input,
            &ro_core,
        );
        exit.of(res)
    };
    drop(view);
    if poisoned.get() {
        return Ok(());
    }
    match bound {
        Err(refusal) if closed_write::opening_key(&refusal, &judged.verb.name).is_some() => {
            Err(refusal)
        }
        Ok(()) | Err(_) => Ok(()),
    }
}

fn eligible_core_body(read: &ReadState, f: &Flight, judged: &Judged) -> Option<CoreVerbFn> {
    if f.went_on_before() || !judged.verb.is_write() {
        return None;
    }
    let VerbBody::Core(body) = &f.row.body else {
        return None;
    };
    if judged.verb.name == REQUEST_OPENING
        || hands::route_of(&judged.verb.name, read.folded.rooted).is_some()
    {
        return None;
    }
    if !owner_access::opening_would_open(read, &judged.verb.name)
        || owner_access::decide(read, f, judged) != OwnerAccess::Closed
    {
        return None;
    }
    Some(*body)
}

fn run_core_under_exit<R>(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    active_cut: Option<&run_cut::ActiveCut>,
    body: CoreVerbFn,
    finish: impl FnOnce(Result<crate::types::CoreAnswer, Refusal>, closed_write::Exit<'_>) -> R,
) -> R {
    let signer = sign::acting_key(gate, read, &judged.actor);
    let owner_tracker = owner_access::Tracker::new(OwnerAccess::Closed);
    let parent_fields = crate::tables::parent_fields(gate, &read.tables);
    let core = CoreFacts {
        folded: &read.folded,
        tables: &read.tables,
        machine: read.machine,
        copy: read.copy,
        times: read.times,
        signer,
        large_bytes_of: &|key| read.snapshot.blobs_of_row(key),
        children_in_vault: &|key, field| core_memory::children_of(&read.snapshot, key, field),
        called_by: f.from_outer.by_pack.as_ref(),
        parent_fields: &parent_fields,
        owner_access_of: &owner_tracker,
    };
    let view = run_cut::apply_sight(judged.view(read), active_cut);
    let exit = closed_write::Exit::open(read, &judged.verb);
    let res = body(&judged.context(), &view, &f.input, &core);
    let out = finish(res, exit);
    drop(view);
    out
}

fn probe_forbidden() -> Refusal {
    Refusal::new(
        crate::words::READ_WROTE,
        "pre-wait opening probe is read-only and cannot start another act, write, or use effects",
    )
}

fn made_with_of_receipt(store: &dyn View, basis: Id) -> Option<MadeWith> {
    store
        .get(&crate::commit::receipt_key(&ReceiptId(basis)))?
        .read_in_form::<Receipt>()
        .ok()?
        .made_with
}

/// Read-only `MemoryCalls` wrapper around `ActMemory`: forwards read operations and poisons the
/// probe on every mutating / batch-producing operation.
struct ReadOnlyMemory<'a> {
    inner: crate::memory_door::ActMemory<'a>,
    poisoned: &'a Cell<bool>,
}

impl<'a> ReadOnlyMemory<'a> {
    fn new(inner: crate::memory_door::ActMemory<'a>, poisoned: &'a Cell<bool>) -> Self {
        Self { inner, poisoned }
    }

    fn poison<T>(&self) -> Result<T, Refusal> {
        self.poisoned.set(true);
        Err(probe_forbidden())
    }
}

impl MemoryCalls for ReadOnlyMemory<'_> {
    fn put_record(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _new: NewRecord,
    ) -> Result<(RecordId, Batch), Refusal> {
        self.poison()
    }

    fn archive(
        &self,
        _view: &dyn View,
        _cx: &WriteContext,
        _key: &RowKey,
    ) -> Result<Batch, Refusal> {
        self.poison()
    }

    fn restore(
        &self,
        _view: &dyn View,
        _cx: &WriteContext,
        _key: &RowKey,
    ) -> Result<Batch, Refusal> {
        self.poison()
    }

    fn read_archived_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        self.inner.read_archived_row(view, key)
    }

    fn read_archived_document(&self, view: &dyn View, entity: EntityId) -> Option<String> {
        self.inner.read_archived_document(view, entity)
    }

    fn put_entity(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _new: NewEntity,
    ) -> Result<(EntityId, Batch), Refusal> {
        self.poison()
    }

    fn put_entity_with_claims(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _new: NewEntity,
        _claims: Vec<(&KindDecl, NewClaim)>,
    ) -> Result<(EntityId, Vec<ClaimId>, Batch), Refusal> {
        self.poison()
    }

    fn state_claim(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _new: NewClaim,
    ) -> Result<(ClaimId, Batch), Refusal> {
        self.poison()
    }

    fn state_claim_about_record(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _record: &RowKey,
        _new: NewClaim,
    ) -> Result<(ClaimId, Batch), Refusal> {
        self.poison()
    }

    fn put_table_row(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _row: Draft,
        _written_from: &[RowKey],
    ) -> Result<Batch, Refusal> {
        self.poison()
    }

    fn put_table_row_in_batch(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _row: Draft,
        _written_from: &[RowKey],
        _batch: &Batch,
    ) -> Result<Batch, Refusal> {
        self.poison()
    }

    fn put_record_in_batch(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _new: NewRecord,
        _batch: &Batch,
    ) -> Result<(RecordId, Batch), Refusal> {
        self.poison()
    }

    fn put_entity_in_batch(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _new: NewEntity,
        _batch: &Batch,
    ) -> Result<(EntityId, Batch), Refusal> {
        self.poison()
    }

    fn put_edge_in_batch(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _new: NewEdge,
        _batch: &Batch,
    ) -> Result<Batch, Refusal> {
        self.poison()
    }

    fn delete_own_kind(
        &self,
        _view: &dyn View,
        _cx: &WriteContext,
        _key: &RowKey,
    ) -> Result<Batch, Refusal> {
        self.poison()
    }

    fn read_document(&self, view: &dyn View, entity: EntityId) -> Option<String> {
        self.inner.read_document(view, entity)
    }

    fn accept_claim(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _subject: EntityId,
        _id: ClaimId,
    ) -> Result<Batch, Refusal> {
        self.poison()
    }

    fn withdraw_claim(
        &self,
        _view: &dyn View,
        _cx: &WriteContext,
        _key: &RowKey,
    ) -> Result<Batch, Refusal> {
        self.poison()
    }

    fn writer(&self) -> Option<Writer> {
        self.inner.writer()
    }

    fn sources_seen(&self, view: &dyn View, row: &RowKey) -> Option<SourcesSeen> {
        self.inner.sources_seen(view, row)
    }

    fn sources_of(&self, view: &dyn View, row: &RowKey) -> Option<SourcesOf> {
        self.inner.sources_of(view, row)
    }

    fn rows_written_from(&self, view: &dyn View, source: &RowKey) -> Vec<RowKey> {
        self.inner.rows_written_from(view, source)
    }

    fn read_row(&self, view: &dyn View, key: &RowKey) -> Option<Row> {
        self.inner.read_row(view, key)
    }

    fn read_rows(&self, view: &dyn View, table: &Name, filter: &Filter, limit: usize) -> Vec<Seen> {
        self.inner.read_rows(view, table, filter, limit)
    }

    fn read_rows_after(
        &self,
        view: &dyn View,
        table: &Name,
        filter: &Filter,
        prefix: &[u8],
        after: Option<&[u8]>,
        limit: usize,
    ) -> Vec<Seen> {
        self.inner
            .read_rows_after(view, table, filter, prefix, after, limit)
    }

    fn read_by_clocks(
        &self,
        view: &dyn View,
        table: &Name,
        filter: &Filter,
        by: &ByClocks,
        limit: usize,
    ) -> Vec<Seen> {
        self.inner.read_by_clocks(view, table, filter, by, limit)
    }

    fn newest(
        &self,
        view: &dyn View,
        at: &Newest,
        after: Option<&[u8]>,
        limit: usize,
    ) -> Option<(Vec<Seen>, Option<Vec<u8>>)> {
        self.inner.newest(view, at, after, limit)
    }

    fn plain_search(&self, view: &dyn View, query: &Query) -> Vec<Found> {
        self.inner.plain_search(view, query)
    }

    fn graph_walk(&self, view: &dyn View, seeds: &[Id], steps: u32) -> Vec<(Id, f32)> {
        self.inner.graph_walk(view, seeds, steps)
    }

    fn search_each(&self, view: &dyn View, query: &Query, each: &mut dyn FnMut(Found) -> bool) {
        self.inner.search_each(view, query, each)
    }

    fn read_at(
        &self,
        view: &dyn View,
        document: DocumentId,
        at: Option<&Version>,
    ) -> Option<DocumentRead> {
        self.inner.read_at(view, document, at)
    }

    fn version_written(&self, view: &dyn View, batch: &Batch, entity: EntityId) -> Option<Version> {
        self.inner.version_written(view, batch, entity)
    }

    fn document_edited(&self, view: &dyn View, entity: EntityId) -> Option<(Moment, Id)> {
        self.inner.document_edited(view, entity)
    }

    fn head_edited(
        &self,
        view: &dyn View,
        entity: EntityId,
    ) -> (Option<Version>, Option<(Moment, Id)>) {
        self.inner.head_edited(view, entity)
    }

    fn cursor_offset(
        &self,
        view: &dyn View,
        document: DocumentId,
        at: Option<&Version>,
        cursor: &TextCursor,
    ) -> Option<usize> {
        self.inner.cursor_offset(view, document, at, cursor)
    }

    fn read_many_at(
        &self,
        view: &dyn View,
        at: &[(DocumentId, Option<Version>)],
    ) -> Vec<Option<DocumentRead>> {
        self.inner.read_many_at(view, at)
    }

    #[allow(clippy::too_many_arguments)]
    fn edit(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _document: DocumentId,
        _at: &Version,
        _changes: Vec<TextChange>,
        _source: Source,
        _written_from: &[RowKey],
    ) -> Result<(Version, Batch), Refusal> {
        self.poison()
    }

    fn fork_at(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _document: DocumentId,
        _at: &Version,
    ) -> Result<(DocumentId, Batch), Refusal> {
        self.poison()
    }

    #[allow(clippy::too_many_arguments)]
    fn fork_at_and_edit(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _document: DocumentId,
        _at: &Version,
        _changes: Vec<TextChange>,
        _source: Source,
        _written_from: &[RowKey],
    ) -> Result<(DocumentId, Version, Batch), Refusal> {
        self.poison()
    }

    fn import(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _into: DocumentId,
        _from: DocumentId,
        _at: &Version,
    ) -> Result<(Version, Batch), Refusal> {
        self.poison()
    }

    fn read_layout(
        &self,
        view: &dyn View,
        kind: &KindDecl,
        document: DocumentId,
        at: Option<&Version>,
        text_at: Option<&Version>,
    ) -> Result<LayoutRead, Refusal> {
        self.inner.read_layout(view, kind, document, at, text_at)
    }

    #[allow(clippy::too_many_arguments)]
    fn edit_layout(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _document: DocumentId,
        _at: &Version,
        _changes: Vec<LayoutChange>,
        _source: Source,
        _written_from: &[RowKey],
    ) -> Result<(Version, Batch), Refusal> {
        self.poison()
    }

    #[allow(clippy::too_many_arguments)]
    fn edit_layout_in_batch(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _on: LayoutOn,
        _changes: Vec<LayoutChange>,
        _source: Source,
        _written_from: &[RowKey],
        _batch: &Batch,
    ) -> Result<(DocumentId, Version, Batch), Refusal> {
        self.poison()
    }

    fn put_entity_laid_out(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _new: NewEntity,
        _laid: &dyn Fn(core_rows::layout::ContainerId) -> Vec<LayoutChange>,
    ) -> Result<(EntityId, DocumentCut, Batch), Refusal> {
        self.poison()
    }

    fn layout_now(
        &self,
        view: &dyn View,
        kind: &KindDecl,
        document: DocumentId,
    ) -> Result<Option<Version>, Refusal> {
        self.inner.layout_now(view, kind, document)
    }

    fn import_layout(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _into: DocumentId,
        _from: DocumentId,
        _at: &DocumentCut,
    ) -> Result<(DocumentCut, Batch), Refusal> {
        self.poison()
    }

    #[allow(clippy::too_many_arguments)]
    fn fork_at_cut(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _document: DocumentId,
        _at: &DocumentCut,
        _edits: DocumentEdits,
        _source: Source,
        _written_from: &[RowKey],
    ) -> Result<(DocumentId, CutWritten, Batch), Refusal> {
        self.poison()
    }

    #[allow(clippy::too_many_arguments)]
    fn edit_cut(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _document: DocumentId,
        _at: &DocumentCut,
        _edits: DocumentEdits,
        _source: Source,
        _written_from: &[RowKey],
    ) -> Result<(CutWritten, Batch), Refusal> {
        self.poison()
    }

    #[allow(clippy::too_many_arguments)]
    fn take_back(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _document: DocumentId,
        _before: &DocumentCut,
        _after: &DocumentCut,
        _source: Source,
    ) -> Result<(DocumentCut, Batch), Refusal> {
        self.poison()
    }

    fn freeze_cut(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _document: DocumentId,
        _at: &DocumentCut,
    ) -> Result<(DocumentCut, Batch), Refusal> {
        self.poison()
    }
}

/// Strictly read-only `CoreCalls` implementation for [`CompiledBody::before_wait`].
///
/// Serves only pure read-only facts from the disposable `read`, `f`, `judged`, and narrowed `view`,
/// plus the probe's `owner_access` / `deny_opening` transport. Every forbidden or side-effecting
/// call sets `poisoned` and refuses so `check_pack` discards the probe result even if caught.
struct PackProbeCalls<'a> {
    gate: &'a Gate,
    read: &'a ReadState,
    f: &'a Flight,
    judged: &'a Judged,
    active_cut: Option<&'a run_cut::ActiveCut>,
    view: &'a crate::view::NarrowedView,
    memory: ReadOnlyMemory<'a>,
    owner_access: owner_access::Tracker,
    poisoned: &'a Cell<bool>,
}

impl<'a> PackProbeCalls<'a> {
    fn new(
        gate: &'a Gate,
        read: &'a ReadState,
        f: &'a Flight,
        judged: &'a Judged,
        active_cut: Option<&'a run_cut::ActiveCut>,
        view: &'a crate::view::NarrowedView,
        poisoned: &'a Cell<bool>,
    ) -> Self {
        Self {
            gate,
            read,
            f,
            judged,
            active_cut,
            view,
            memory: ReadOnlyMemory::new(view.memory(), poisoned),
            owner_access: owner_access::Tracker::new(OwnerAccess::Closed),
            poisoned,
        }
    }

    fn poison_refusal(&self) -> Refusal {
        self.poisoned.set(true);
        probe_forbidden()
    }

    fn first_holder(&self) -> Option<Holder> {
        self.judged
            .power
            .holders
            .first()
            .copied()
            .or_else(|| Some(crate::judge::pack_holder(&self.judged.owner)))
    }

    fn setting_read_at(&self, place: &Place) -> core_setting::ReadAt {
        let chain = match place.project {
            core_rows::scope::Axis::One(project) => {
                core_project::parent_chain(&self.view.whole(), core_project::ProjectId(project))
                    .unwrap_or_default()
            }
            core_rows::scope::Axis::Whole => core_scope::ParentChain::alone(*place),
        };
        let person = self
            .f
            .for_whom
            .or_else(|| self.first_holder())
            .and_then(|h| h.person_id());
        core_setting::ReadAt {
            chain,
            person,
            machine: Some(self.read.machine),
            item: None,
            row: None,
        }
    }

    fn check_room_member(&self, room: Id, person: Id) -> Option<bool> {
        use core_rows::conversation::PORT_CONVERSATION_KEEPER;

        let keeper = self
            .read
            .tables
            .keeper_of(&PORT_CONVERSATION_KEEPER)
            .is_some_and(|pin| pin.name == self.judged.owner);
        if !keeper
            || !self
                .read
                .folded
                .people
                .is_in(&core_people::PersonId(person))
        {
            return Some(false);
        }
        let whole = self.view.whole();
        super::room_at_place_has_member(
            &whole,
            &self.read.folded.people,
            self.judged.input.place,
            room,
            person,
        )
    }

    fn check_private_thread_member(&self, room: Id, person: Id) -> Option<bool> {
        use core_rows::conversation::PORT_CONVERSATION_KEEPER;

        let keeper = self
            .read
            .tables
            .keeper_of(&PORT_CONVERSATION_KEEPER)
            .is_some_and(|pin| pin.name == self.judged.owner);
        if !keeper
            || !self
                .read
                .folded
                .people
                .is_in(&core_people::PersonId(person))
        {
            return Some(false);
        }
        let whole = self.view.whole();
        super::private_thread_at_place_has_member(
            &whole,
            &self.read.folded.people,
            self.judged.input.place,
            room,
            person,
        )
    }

    fn check_person_own_power(&self, person: Id, power: &Name) -> Option<bool> {
        let own = self
            .gate
            .compiled
            .iter()
            .any(|d| d.name == self.judged.owner && d.verbs.iter().any(|v| v.power == *power));
        let pid = core_people::PersonId(person);
        if !own || !self.read.folded.people.is_in(&pid) {
            return Some(false);
        }
        let whole = self.view.whole();
        let place = self.judged.input.place;
        let chain = match place.project {
            core_rows::scope::Axis::One(p) => {
                core_project::parent_chain(&whole, core_project::ProjectId(p)).unwrap_or_default()
            }
            core_rows::scope::Axis::Whole => core_scope::ParentChain::alone(place),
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
            &self.read.tables.keys,
            &core_grant::KEY_ROLE_TABLE,
            &at,
        )
        .ok()?
        .value;
        let role_table = core_grant::with_presets(role_val, self.read.verbs.role_presets());
        let allowed = core_grant::judge(
            &Holder::person(pid),
            power,
            &core_grant::Reach::At(place),
            &self.read.folded.grant,
            &role_table,
            &self.read.folded.people,
            &chain,
            self.read.times.authority,
        )
        .into_result()
        .ok()?;
        Some(grants_unpaused_read(
            self.read,
            &whole,
            &at,
            &allowed,
            self.read.times.recording,
        ))
    }
}

fn grants_unpaused_read(
    read: &ReadState,
    whole: &dyn View,
    at: &core_setting::ReadAt,
    allowed: &core_grant::Allowed,
    recording: Moment,
) -> bool {
    let pause_key = core_decls::grant::keys::AGENT_ACCESS_PAUSES_AFTER_UNUSED_MS;
    let pause_after = read
        .tables
        .keys
        .get(&pause_key)
        .and_then(|_| core_setting::value_in_force(whole, &read.tables.keys, &pause_key, at).ok())
        .and_then(|f| f.value.as_int())
        .map_or(Value::Absent, Value::Int);
    allowed
        .under
        .iter()
        .filter_map(|u| u.basis.grant())
        .all(|id| {
            let Some((grant, _)) = read.folded.grant.grant(&id) else {
                return true;
            };
            let last = core_grant::access::last_use_of(whole, &id);
            core_grant::access::paused(grant, last, &pause_after, &read.folded.people, recording)
                .is_ok()
        })
}

impl CoreCalls for PackProbeCalls<'_> {
    // --- Allowed pure read-only facts & bound Owner-access transport ---

    fn memory(&self) -> &dyn MemoryCalls {
        &self.memory
    }

    fn owner_access(&self) -> OwnerAccess {
        if self.poisoned.get() {
            return OwnerAccess::Closed;
        }
        self.owner_access.check()
    }

    fn deny_opening(&self, family: Refusal) -> Refusal {
        if self.poisoned.get() {
            return family;
        }
        super::deny_opening(family)
    }

    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        Ok(self.read.folded.owners().iter().map(|p| p.0).collect())
    }

    fn called_by_a_body(&self) -> bool {
        matches!(self.f.origin, Origin::Nested { .. })
    }

    fn calling_pack(&self) -> Option<Name> {
        self.f.from_outer.by_pack.clone()
    }

    fn person_is_live_agent(&self, agent: Id) -> bool {
        let marks = &self.f.row.entry.marks;
        if !marks.contains(&VerbMark::AsksLiveAgent) {
            return false;
        }
        let pid = core_people::PersonId(agent);
        self.read.folded.people.is_in(&pid)
            && self.read.folded.people.kind(&pid) == Some(core_people::PersonKind::Agent)
    }

    fn person_has_own_power(&self, person: Id, power: &Name) -> bool {
        self.check_person_own_power(person, power).unwrap_or(false)
    }

    fn room_has_member(&self, room: Id, person: Id) -> bool {
        self.check_room_member(room, person).unwrap_or(false)
    }

    fn private_thread_has_member(&self, room: Id, person: Id) -> bool {
        self.check_private_thread_member(room, person)
            .unwrap_or(false)
    }

    fn run_of_act(&self) -> Option<ActRun> {
        let Origin::Work { work, .. } = &self.f.origin else {
            return self
                .f
                .from_outer
                .run
                .clone()
                .filter(|_| self.f.from_outer.by_pack.as_ref() == Some(&self.f.row.owner));
        };
        let row = core_run::read_pack_work(&self.read.snapshot, core_run::WorkId(*work))?;
        Some(ActRun {
            kind: row.kind.clone(),
            key: row.key().to_vec(),
            started_by: row.started_by,
        })
    }

    fn agent_run(&self) -> Option<AgentRun> {
        run_cut::agent_run_of(self.read, self.f, self.active_cut)
    }

    fn setting_at(&self, key: &Name, place: &Place) -> Result<Value, Refusal> {
        if !self.view.run_sight_admits_place(place) {
            return Err(run_cut::generic_run_narrowed());
        }
        let at = self.setting_read_at(place);
        Ok(core_setting::value_at_place(
            &self.view.whole(),
            &self.view.tables().keys,
            &self.judged.owner,
            key,
            &self.judged.input.place,
            place,
            &at,
        )?
        .value)
    }

    fn setting_of_person(&self, key: &Name, person: Id) -> Result<Value, Refusal> {
        if !self.view.run_sight_admits_place(&self.judged.input.place) {
            return Err(run_cut::generic_run_narrowed());
        }
        let at = self.setting_read_at(&self.judged.input.place);
        let reader = match self.first_holder() {
            Some(first)
                if first == core_decls::grant::pack_holder(&self.judged.owner)
                    && !self.called_by_a_body() =>
            {
                core_setting::PersonReader::PacksOwnAct
            }
            Some(first) => core_setting::PersonReader::ByHand {
                actor: first.id,
                for_whom: self.f.for_whom.map_or(first.id, |h| h.id),
            },
            None => {
                return Err(Refusal::new(
                    core_setting::words::ANOTHER_PERSONS_VALUE,
                    "an act with no proved caller reads no person's value",
                ));
            }
        };
        Ok(core_setting::value_of_person(
            &self.view.whole(),
            &self.view.tables().keys,
            &self.judged.owner,
            key,
            person,
            reader,
            &at,
        )?
        .value)
    }

    fn setting_origin(&self, key: &Name) -> Result<SettingOrigin, Refusal> {
        let at = self.setting_read_at(&self.judged.input.place);
        let whole = self.view.whole();
        let origin = core_setting::value_with_origin(
            &whole,
            &self.read.folded.setting,
            &self.view.tables().keys,
            &self.judged.owner,
            key,
            &at,
            self.read.folded.rooted,
        )?;
        let named = |act: &Id| bound_place::signing_act(&whole, &self.read.folded, act);
        Ok(SettingOrigin {
            value: origin.in_force.value,
            mark: origin.mark,
            acts: origin.acts.iter().filter_map(named).collect(),
        })
    }

    fn setting_decided(&self, key: &Name) -> Result<core_pack_api::SettingDecided, Refusal> {
        let at = self.setting_read_at(&self.judged.input.place);
        let (whole, keys) = (self.view.whole(), &self.view.tables().keys);
        bound_place::decided(
            &whole,
            &self.read.folded,
            keys,
            &self.judged.owner,
            key,
            &at,
        )
    }

    fn setting_at_row(
        &self,
        key: &Name,
        kind: &Name,
        row: &RowKey,
        person: Option<Id>,
    ) -> Result<Value, Refusal> {
        let machine = self.read.machine;
        let fits = |row: &core_setting::RowPlace, slot: &core_setting::SettingPlace| {
            let actor = self.first_holder().map(|h| h.id);
            let act = actor.map(|actor| core_setting::ActAt {
                place: &self.judged.input.place,
                actor,
                for_whom: self.f.for_whom.map_or(actor, |h| h.id),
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
            self.view,
            machine,
            &self.judged.owner,
            key,
            kind,
            row,
            person,
            &fits,
        )
    }

    fn made_with_of_version(
        &self,
        _view: &dyn View,
        row: &RowKey,
        version: Id,
    ) -> Option<MadeWith> {
        let shown = self
            .view
            .get(row)
            .filter(|shown| shown.version() == version)?;
        made_with_of_receipt(&self.read.snapshot, shown.stamp.basis)
    }

    fn turn_making_model(&self, row: &RowKey) -> Option<String> {
        use core_rows::conversation::{PORT_CONVERSATION_KEEPER, TABLE_TURN};

        if row.table != TABLE_TURN {
            return None;
        }
        if !self
            .read
            .tables
            .keeper_of(&PORT_CONVERSATION_KEEPER)
            .is_some_and(|pin| pin.name == self.judged.owner)
        {
            return None;
        }
        let stored = self.view.get(row)?;
        if stored.kind != TABLE_TURN {
            return None;
        }
        made_with_of_receipt(&self.view.whole(), stored.stamp.basis)
            .map(|m| m.answered.unwrap_or(m.model))
    }

    fn version_made_by_owner_access(&self, _view: &dyn View, row: &RowKey, version: Id) -> bool {
        let Some(shown) = self
            .view
            .get(row)
            .filter(|shown| shown.version() == version)
        else {
            return false;
        };
        let Some(receipt) = self
            .read
            .snapshot
            .get(&crate::commit::receipt_key(&ReceiptId(shown.stamp.basis)))
            .and_then(|head| head.read_in_form::<Receipt>().ok())
        else {
            return false;
        };
        owner_access::receipt_head_made_by_owner_access(
            &self.read.tables.keys,
            &self.read.folded.grant,
            &receipt,
        )
    }

    // --- Forbidden / poisoned calls ---

    fn call_verb(&self, _verb: &Name, _input: &[u8]) -> InnerCall {
        InnerCall::Refused(self.poison_refusal())
    }

    fn call_as_caller(&self, _verb: &Name, _input: &[u8]) -> InnerCall {
        InnerCall::Refused(self.poison_refusal())
    }

    fn forward(&self, _verb: &Name, _input: &[u8], _narrowing: &Narrowing) -> InnerCall {
        InnerCall::Refused(self.poison_refusal())
    }

    fn call_port(
        &self,
        _call: &PortCall,
        _request: &[u8],
        _bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        PortAnswer::Refused(self.poison_refusal())
    }

    fn stage_blob(&self, _bytes: &[u8]) -> Result<BlobHash, Refusal> {
        Err(self.poison_refusal())
    }

    fn read_blob(
        &self,
        _view: &dyn View,
        _row: &RowKey,
        _hash: &BlobHash,
        _range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(self.poison_refusal())
    }

    fn fill_outcome(&self, _call: &PortCall) -> Option<PortAnswer> {
        Some(PortAnswer::Refused(self.poison_refusal()))
    }

    fn inner_outcome(&self, _verb: &Name, _input: &[u8]) -> Option<InnerCall> {
        Some(InnerCall::Refused(self.poison_refusal()))
    }

    fn act_random(&self) -> Result<[u8; 32], Refusal> {
        Err(self.poison_refusal())
    }

    fn act_spent_micros(&self) -> Result<u64, Refusal> {
        Err(self.poison_refusal())
    }

    fn expect_grants(&self, _expected: &[Id]) -> Result<(), Refusal> {
        Err(self.poison_refusal())
    }

    fn supersede_own_claim(
        &self,
        _view: &dyn View,
        _kind: &KindDecl,
        _cx: &WriteContext,
        _old: &RowKey,
        _new: NewClaim,
    ) -> Result<(ClaimId, Batch), Refusal> {
        Err(self.poison_refusal())
    }

    fn delete_own_kind_picked(
        &self,
        _view: &dyn View,
        _cx: &WriteContext,
        _key: &RowKey,
        _pick: Option<ChildPick>,
    ) -> Result<Batch, Refusal> {
        Err(self.poison_refusal())
    }

    fn bind_goes_with(
        &self,
        _view: &dyn View,
        _entity: &RowKey,
        _rows: &[RowKey],
    ) -> Result<Batch, Refusal> {
        Err(self.poison_refusal())
    }

    fn take_waiting_outer_verb(
        &self,
        _cx: &ActContext,
        _verb: &Name,
        _args: &[u8],
    ) -> Option<Name> {
        self.poisoned.set(true);
        None
    }

    fn waiting_outer_reads_record(&self, _key: &RowKey) -> bool {
        self.poisoned.set(true);
        false
    }

    fn work_not_asked_again(&self, _kind: &Name, _key: &[u8]) -> Option<Name> {
        self.poisoned.set(true);
        None
    }

    fn wake_pause_current(&self, _note: Id) -> bool {
        self.poisoned.set(true);
        false
    }

    fn named_outcome(&self) -> Option<named::Outcome> {
        self.poisoned.set(true);
        None
    }

    fn duplex_outcome(&self) -> Option<core_pack_api::outside::duplex::Outcome> {
        self.poisoned.set(true);
        None
    }

    fn carry_session(&self) -> Option<CarrySessionId> {
        self.poisoned.set(true);
        None
    }

    fn child_layout(&self) -> Result<Option<ChildLayout>, Refusal> {
        Err(self.poison_refusal())
    }

    fn models_of_persons_acts(
        &self,
        _person: Id,
        _after: Option<(Moment, Id)>,
    ) -> Result<Vec<ModelOfAct>, Refusal> {
        Err(self.poison_refusal())
    }

    fn first_secret_pattern(&self, _content: &[u8]) -> Result<Option<Name>, Refusal> {
        Err(self.poison_refusal())
    }

    fn run_evidence(&self, _ask: &RunWindow) -> Result<RunPage, Refusal> {
        Err(self.poison_refusal())
    }

    fn bind_run_source(&self, _anchor: &RowKey, _refs: &[EvidenceRef]) -> Result<Batch, Refusal> {
        Err(self.poison_refusal())
    }

    fn note_run_fact(&self, _fact: ProducerFact) {
        self.poisoned.set(true);
    }

    fn call_window<'p>(
        &'p self,
        _verb: &Name,
        _input: &[u8],
        _plan: &'p Plan,
        _mode: WaitMode,
    ) -> Window<'p, InnerCall> {
        self.poisoned.set(true);
        Window::Unavailable
    }

    fn fill_window<'p>(
        &'p self,
        _call: &PortCall,
        _request: &[u8],
        _bound: Option<&BoundEnvelope>,
        _plan: &'p Plan,
        _mode: WaitMode,
    ) -> Window<'p, PortAnswer> {
        self.poisoned.set(true);
        Window::Unavailable
    }

    fn preview_window(&self, _verb: &Name, _input: &[u8], _plan: &Plan) -> Option<Report> {
        self.poisoned.set(true);
        None
    }
}
