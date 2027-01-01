//! Bound index embedder resolution and exact live source verification for `WORK_VECTOR`.
//!
//! Only the installed embedder object bound via [`Gate::bind_index_embedder`] to a proved
//! [`ModelChannel`] — either a home channel (`InProcess`, `Supervised`, or live `Paired` as
//! `Yours` for this vault and owner -> `Destination::Home`) or a proved external endpoint channel
//! (`ChannelKind::External(target_id)` -> `Destination::External(target_id)`) — may embed, and
//! only after verifying the exact live index source revision, transitive lineage
//! (`NarrowedView::word_sources`), and `scope.model_routes` on the same stable snapshot. For any
//! external embedder, unpermitted places, bands above the route floor, and all `level::SEALED`
//! rows are blocked before any bytes leave. A question is embedded by the same bound embedder on
//! the same proof and route check for the caller's `Place` ([`Gate::question_vector`]).

use super::{CoreCommit, land};
use crate::commit::{
    entity_all_document_rows, entity_docs_not_newer, is_deferred_index_verb, is_entity_doc_change,
    live_source_row_in_view, matches_live_content, read_text_revision_witness,
    snapshot_revision_witness, text_witness_key,
};
use crate::host::model_channel::{
    ChannelKind, Facts, Link, ModelChannel, ModelPath, Registry, Transport,
};
use crate::types::{CommitDone, ReadState, ReceiptEnd, ReceiptId, Times};
use crate::view::{BodyOf, NarrowedView, Reader};
use crate::{BoundIndexEmbedder, DeferredVectorWork, Gate, StaleVectorWitness};
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_gate_read::model_routes::{self, Destination};
use core_machine::MachineId;
use core_memory::index::{
    Embedder, TextEntry, VectorFill, WORK_VECTOR, decode_row_key, encode_row_key,
    owe_vectors_again, rows_without_vector, text_key, vector_fill,
};
use core_memory::keys::{archive_key_of, entity_of_document_key, mark_key_of, row_of_side_key};
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::stored::Body;
use core_memory::{EntityId, TABLE_ENTITY, lineage_key};
use core_people::PersonId;
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Batch, Expectation, Expected, Marker, Row, RowKey, View};
use core_setting::KeyTable;
use core_store::Snapshot;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, MutexGuard, PoisonError};

struct ProvedEmbedder {
    registry: Arc<Registry>,
    path: ModelPath,
    vault: Id,
    owner: PersonId,
    channel: ModelChannel,
    destination: Destination,
    binding_gen: u64,
}

pub(super) struct BoundEmbedderReady {
    pub(super) embedder: Arc<dyn Embedder + Send + Sync>,
    owner: PersonId,
    destination: Destination,
    binding_gen: u64,
    session_gen: Id,
    space: Id,
}

pub(super) struct LiveWitness {
    text_version: Id,
    source_version: Id,
    expects: Vec<Expectation>,
}

pub(super) enum IndexSourceState {
    NothingOwed,
    Live(LiveWitness),
    Blocked,
}

/// For each key the kept feed names, the last commit it names it in. It is carried through the open Gate and takes in
/// only what the feed gained since, so a tick in a vault with a long feed costs what was written since the last one.
#[derive(Default)]
pub(crate) struct FeedRecency {
    last_key_seq: BTreeMap<RowKey, u64>,
    last_doc_seq_by_entity: BTreeMap<EntityId, u64>,
    /// The commit it has taken the feed in up to, and the commit up to which the feed was pruned then.
    through: u64,
    pruned: u64,
}

impl FeedRecency {
    /// The feed as the store keeps it now.
    pub(super) fn of(gate: &Gate) -> MutexGuard<'_, FeedRecency> {
        let mut recency = gate
            .index_embedder
            .recency
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        recency.catch_up(gate);
        recency
    }

    fn catch_up(&mut self, gate: &Gate) {
        for entry in gate.store.feed_since(self.through) {
            self.through = self.through.max(entry.seq);
            if entry.key.table == TABLE_DOCUMENT
                && let Some(entity) = entity_of_document_key(&entry.key)
            {
                self.last_doc_seq_by_entity.insert(entity, entry.seq);
            }
            self.last_key_seq.insert(entry.key, entry.seq);
        }
        // What the feed no longer keeps says nothing: it was latched before it went.
        let pruned = gate.store.feed_pruned_through();
        if pruned > self.pruned {
            self.pruned = pruned;
            self.last_key_seq.retain(|_, seq| *seq > pruned);
            self.last_doc_seq_by_entity.retain(|_, seq| *seq > pruned);
        }
    }

    fn last_seq(&self, key: &RowKey) -> Option<u64> {
        self.last_key_seq.get(key).copied()
    }

    fn moved_past_text(&self, snap: &Snapshot, row: &RowKey, text_row_key: &RowKey) -> bool {
        let text_seq = self.last_seq(text_row_key);
        let newer = |dep_seq: u64| text_seq.is_none_or(|t_seq| dep_seq > t_seq);
        for dep_key in [
            row.clone(),
            lineage_key(row),
            mark_key_of(row),
            archive_key_of(row),
        ] {
            if self.last_seq(&dep_key).is_some_and(newer) {
                return true;
            }
        }
        if row.table == TABLE_ENTITY
            && let Some(id) = Id::from_stored(&row.key).map(EntityId)
        {
            if self
                .last_doc_seq_by_entity
                .get(&id)
                .copied()
                .is_some_and(newer)
            {
                return true;
            }
            for (doc_key, _) in entity_all_document_rows(snap, id) {
                for dep_key in [
                    lineage_key(&doc_key),
                    mark_key_of(&doc_key),
                    archive_key_of(&doc_key),
                ] {
                    if self.last_seq(&dep_key).is_some_and(newer) {
                        return true;
                    }
                }
            }
        }
        false
    }
}

impl Gate {
    /// Binds the installed `Ports::embedder` object to `link` when `embedder` is the exact
    /// installed object and `link` targets `(ports::EMBEDDER, WORK_VECTOR)`. After a bind to
    /// another space the next tick owes the vectors again ([`owe_after_bind`]).
    pub fn bind_index_embedder(
        &mut self,
        embedder: Arc<dyn Embedder + Send + Sync>,
        link: Link,
    ) -> bool {
        let Some(installed) = self.ports.embedder.as_ref() else {
            return false;
        };
        if !std::ptr::addr_eq(Arc::as_ptr(installed), Arc::as_ptr(&embedder)) {
            return false;
        }
        if link.path.call.port != crate::tables::ports::EMBEDDER
            || link.path.call.operation != WORK_VECTOR
        {
            return false;
        }
        let generation = self.index_embedder.next_binding_gen.saturating_add(1);
        self.index_embedder.next_binding_gen = generation;
        let path = link.path.clone();
        let destination = destination_of_channel(link.expected);
        self.index_embedder.binding = Some(BoundIndexEmbedder {
            embedder: Arc::downgrade(&embedder),
            registry: Arc::new(Registry::new(vec![link])),
            path,
            generation,
            destination,
        });
        self.index_embedder.bound_anew = true;
        self.index_embedder.deferred_no_answer.clear();
        self.refresh_read_handle();
        true
    }

    /// Ends the binding: from here no row's words and no question reach the embedder. The vectors
    /// that stand are kept, for a caller that hands a vector of their space and for a bind to it.
    pub fn unbind_index_embedder(&mut self) {
        self.index_embedder.binding = None;
        self.index_embedder.deferred_no_answer.clear();
        self.refresh_read_handle();
    }

    /// The space of the bound embedder (home or external), whether it answers now or not. `None`: none is.
    pub(crate) fn bound_index_space(&self) -> Option<Id> {
        let installed = self.ports.embedder.as_ref()?;
        installed_binding(self, installed)?;
        Some(installed.space())
    }

    /// True when an embedder is bound and permitted to embed questions from `place`.
    /// For home channels, any bound channel returns true. For external channels, `scope.model_routes`
    /// must admit `place` at least at `level::PRIVATE` for the bound target.
    pub(crate) fn has_bound_embedder_for(&self, place: Place) -> bool {
        let Some(installed) = self.ports.embedder.as_ref() else {
            return false;
        };
        let Some((_, _, _, destination)) = installed_binding(self, installed) else {
            return false;
        };
        match destination {
            Destination::Home => true,
            Destination::External(target) => {
                let snap = self.store.snapshot();
                external_place_admits_question(&snap, &self.tables.keys, target, place)
            }
        }
    }

    /// The vector of a question in the bound space, with that space: what lets a search by words
    /// alone find a row by its meaning. `None`: no embedder proves its bound channel, `place` is not
    /// admitted by `scope.model_routes` for an external embedder, or it gives no vector within
    /// `within_ms` and its own bound; the words then answer alone and zero query bytes leave.
    pub(crate) fn question_vector(
        &self,
        place: Place,
        question: &str,
        within_ms: u64,
    ) -> Option<(Vec<f32>, Id)> {
        let installed = self.ports.embedder.as_ref()?;
        let proved = prove_embedder_channel(self, installed)?;
        let destination = proved.destination;
        if let Destination::External(target) = destination {
            let snap = self.store.snapshot();
            if !external_place_admits_question(&snap, &self.tables.keys, target, place) {
                return None;
            }
        }
        let vector =
            proved.with_session(self, |_| installed.embed_question(question, within_ms))?;
        let usable = !vector.is_empty() && vector.iter().all(|x| x.is_finite());
        usable.then(|| (vector, installed.space()))
    }
}

/// The first tick after a bind: when a row has no vector of the bound space and no marker of its
/// own, as after a change of embedder, every vector is owed again ([`owe_vectors_again`]). A row
/// written from then on owes its own.
pub(super) fn owe_after_bind(gate: &mut Gate, times: Times) -> Result<Option<CommitDone>, Refusal> {
    if !std::mem::take(&mut gate.index_embedder.bound_anew) {
        return Ok(None);
    }
    let Some(space) = gate.bound_index_space() else {
        return Ok(None);
    };
    let snap = gate.store.snapshot();
    let lacking = rows_without_vector(&snap, space);
    if lacking.iter().all(|key| snap.owes_for(&WORK_VECTOR, key)) {
        return Ok(None);
    }
    let commit =
        CoreCommit::new(gate, WORK_VECTOR, &space.to_stored()).batch(owe_vectors_again(&snap));
    let landed = land(gate, commit, times);
    gate.index_embedder.bound_anew = landed.is_err();
    landed.map(Some)
}

/// Returns the installed embedder and live session metadata when bound and currently proving
/// its bound channel (home or external); clears deferred `NoAnswer` suppression when readiness drops.
pub(super) fn bound_index_embedder(gate: &mut Gate) -> Option<BoundEmbedderReady> {
    let ready = ready_embedder(gate);
    if ready.is_none() {
        gate.index_embedder.deferred_no_answer.clear();
    }
    ready
}

/// The installed embedder and its live session, while it is bound and proves its channel.
fn ready_embedder(gate: &Gate) -> Option<BoundEmbedderReady> {
    let installed = gate.ports.embedder.clone()?;
    let proved = prove_embedder_channel(gate, &installed)?;
    let owner = proved.owner;
    let destination = proved.destination;
    let binding_gen = proved.binding_gen;
    let session_gen = proved.with_session(gate, Some)?;
    let space = installed.space();
    Some(BoundEmbedderReady {
        embedder: installed,
        owner,
        destination,
        binding_gen,
        session_gen,
        space,
    })
}

impl BoundEmbedderReady {
    /// True while the embedder's last word on `marker` was no answer and neither the marker, its
    /// text, its source, the binding nor what the embedder has answered has moved since.
    fn waits(&self, gate: &Gate, snap: &Snapshot, marker: &Marker, progress: u64) -> bool {
        let Some(asked) = gate.index_embedder.deferred_no_answer.get(&marker.key) else {
            return false;
        };
        let stands =
            |key: &RowKey, version: Id| snap.get(key).is_some_and(|row| row.version() == version);
        asked.binding_gen == self.binding_gen
            && asked.session_gen == self.session_gen
            && asked.space == self.space
            && asked.progress == progress
            && asked.marker_token == marker.token
            && stands(&text_key(&marker.key), asked.text_version)
            && decode_row_key(&marker.key).is_some_and(|row| stands(&row, asked.source_version))
    }
}

/// Drops in-memory deferral and stale-witness entries whose markers are no longer pending.
pub(super) fn prune_marker_state(gate: &mut Gate, snap: &Snapshot) {
    let live = |key: &Vec<u8>| snap.owes_for(&WORK_VECTOR, key);
    gate.index_embedder
        .deferred_no_answer
        .retain(|k, _| live(k));
    gate.index_embedder.stale_witnesses.retain(|k, _| live(k));
}

/// The keys of the vector markers that a change of the row at `key` can make stale: the marker of the text, of the
/// row itself, of the row a side row is about, and of the entity a document row belongs to.
fn markers_moved_by(key: &RowKey, into: &mut BTreeSet<Vec<u8>>) {
    if *key == text_key(&key.key) {
        into.insert(key.key.clone());
        return;
    }
    let about = row_of_side_key(key);
    for row in [Some(key), about.as_ref()].into_iter().flatten() {
        into.insert(encode_row_key(row));
        if row.table == TABLE_DOCUMENT
            && let Some(entity) = entity_of_document_key(row)
        {
            into.insert(encode_row_key(&RowKey::by_id(TABLE_ENTITY, entity.0)));
        }
    }
}

/// Latches feed-observed stale `WORK_VECTOR` markers into Gate-owned memory before `prune_feed`
/// drops feed history, so a stale marker never flips back to runnable after upkeep.
///
/// Whether a marker is stale hangs on the feed's entries of a few keys alone ([`FeedRecency::moved_past_text`]), so
/// after the first look at every marker of an open it looks at those owed since, and at those a new entry names.
pub(crate) fn latch_stale_vector_markers(gate: &mut Gate) {
    let snap = gate.store.snapshot();
    let looked = gate.index_embedder.latched.replace(snap.seq());
    if looked == Some(snap.seq()) {
        return;
    }
    let owed = std::mem::take(&mut gate.index_embedder.owed);
    if !snap.owes(&WORK_VECTOR) {
        gate.index_embedder.stale_witnesses.clear();
        gate.index_embedder.deferred_no_answer.clear();
        return;
    }
    prune_marker_state(gate, &snap);
    let keys: BTreeSet<Vec<u8>> = match looked {
        None => snap
            .markers(&WORK_VECTOR)
            .into_iter()
            .map(|m| m.key)
            .collect(),
        Some(looked) => {
            let mut keys = owed;
            for entry in gate.store.feed_since(looked) {
                markers_moved_by(&entry.key, &mut keys);
            }
            keys.retain(|key| snap.owes_for(&WORK_VECTOR, key));
            keys
        }
    };
    let mut stale = Vec::new();
    let feed = FeedRecency::of(gate);
    for key in keys {
        let Some(row) = decode_row_key(&key).filter(|r| encode_row_key(r) == key) else {
            continue;
        };
        let text_row_key = text_key(&key);
        let Some(text_row) = snap.get(&text_row_key) else {
            continue;
        };
        let Some(source_row) = snap.get(&row) else {
            continue;
        };
        if feed.moved_past_text(&snap, &row, &text_row_key)
            && let Some(revision) = snapshot_revision_witness(&snap, &row, &text_row, &source_row)
        {
            stale.push((key, StaleVectorWitness { revision }));
        }
    }
    drop(feed);
    gate.index_embedder.stale_witnesses.extend(stale);
}

/// Everything an answer of [`has_runnable_vector_work`] is made from (job oneiron-engine-perf-build-opus-20261229): the
/// commit the snapshot stands at, the feed as the Gate took it in, the tables of kinds, the bound embedder as proved
/// and how far it has come, and the changes of the markers it gave no answer for and of the stale witnesses. The same
/// look answers the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RunnableVectorLook {
    seq: u64,
    feed: (u64, u64),
    tables: usize,
    owner: PersonId,
    destination: Destination,
    binding_gen: u64,
    session_gen: Id,
    space: Id,
    progress: u64,
    deferrals: u64,
    witnesses: u64,
}

/// True when `gate` has a proved embedder (home or external) and at least one runnable `WORK_VECTOR` marker. The
/// markers are read only once an embedder is ready (none ready, none runs), and the answer is kept for the next look
/// that stands on the same [`RunnableVectorLook`]: the host asks it after every call and the tick twice, and a vault
/// whose markers all wait for the embedder walked every marker at each ask.
pub(crate) fn has_runnable_vector_work(gate: &Gate, snap: &Snapshot) -> bool {
    if gate.ports.embedder.is_none() || !snap.owes(&WORK_VECTOR) {
        return false;
    }
    let Some(ready) = ready_embedder(gate) else {
        return false;
    };
    let Some(progress) = ready.embedder.progress() else {
        return false;
    };
    let feed = FeedRecency::of(gate);
    let look = RunnableVectorLook {
        seq: snap.seq(),
        feed: (feed.through, feed.pruned),
        tables: Arc::as_ptr(&gate.tables) as usize,
        owner: ready.owner,
        destination: ready.destination,
        binding_gen: ready.binding_gen,
        session_gen: ready.session_gen,
        space: ready.space,
        progress,
        deferrals: gate.index_embedder.deferred_no_answer.changes(),
        witnesses: gate.index_embedder.stale_witnesses.changes(),
    };
    let mut looked = gate
        .index_embedder
        .runnable_looked
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some((before, runnable)) = looked.as_ref()
        && *before == look
    {
        return *runnable;
    }
    let times = Times {
        recording: Moment(0),
        authority: Moment(0),
    };
    let runnable = snap
        .markers(&WORK_VECTOR)
        .iter()
        .any(|m| ready.runnable(gate, snap, m, progress, times, &feed));
    *looked = Some((look, runnable));
    runnable
}

impl BoundEmbedderReady {
    /// A blocked or deferred marker takes no step of the tick budget.
    pub(super) fn runnable(
        &self,
        gate: &Gate,
        snap: &Snapshot,
        marker: &Marker,
        progress: u64,
        times: Times,
        feed: &FeedRecency,
    ) -> bool {
        !self.waits(gate, snap, marker, progress)
            && !matches!(
                resolve_live_source(
                    gate,
                    snap,
                    marker,
                    self.owner,
                    self.destination,
                    times,
                    feed
                ),
                IndexSourceState::Blocked
            )
    }
}

struct VectorRequest {
    embedder: Arc<dyn Embedder + Send + Sync>,
    binding_gen: u64,
    space: Id,
    progress: u64,
}

impl VectorRequest {
    fn begin(gate: &Gate, embedder: &dyn Embedder) -> Option<(ProvedEmbedder, Self)> {
        let installed = gate.ports.embedder.clone()?;
        if !std::ptr::addr_eq(
            installed.as_ref() as *const dyn Embedder,
            embedder as *const dyn Embedder,
        ) {
            return None;
        }
        let proved = prove_embedder_channel(gate, &installed)?;
        // Capture progress before handing over text so a concurrent answer is never missed.
        let request = Self {
            binding_gen: proved.binding_gen,
            space: installed.space(),
            progress: installed.progress()?,
            embedder: installed,
        };
        Some((proved, request))
    }

    fn request(
        &self,
        gate: &Gate,
        session_gen: Id,
        marker: &Marker,
        witness: &LiveWitness,
    ) -> Option<DeferredVectorWork> {
        let asked = DeferredVectorWork {
            binding_gen: self.binding_gen,
            session_gen,
            space: self.space,
            progress: self.progress,
            marker_token: marker.token,
            text_version: witness.text_version,
            source_version: witness.source_version,
        };
        (gate.index_embedder.deferred_no_answer.get(&marker.key) != Some(&asked)).then_some(asked)
    }
}

/// Drains one `WORK_VECTOR` marker only through the bound installed embedder, exact live source
/// revision, and admitted model route; returns `Ok(None)` without calling `embed` when unbound,
/// unattested, route-blocked, stale, or deferred after `NoAnswer`.
pub(super) fn vector_one_bound(
    gate: &mut Gate,
    marker: &Marker,
    embedder: &dyn Embedder,
    times: Times,
) -> Result<Option<CommitDone>, Refusal> {
    let Some((proved, fill)) = VectorRequest::begin(gate, embedder) else {
        return Ok(None);
    };
    let snap = gate.store.snapshot();
    let source = {
        let feed = FeedRecency::of(gate);
        resolve_live_source(
            gate,
            &snap,
            marker,
            proved.owner,
            proved.destination,
            times,
            &feed,
        )
    };
    let witness = match source {
        IndexSourceState::NothingOwed => {
            let commit =
                CoreCommit::new(gate, marker.work.clone(), &marker.key).clear(marker.clone());
            let done = land(gate, commit, times)?;
            clear_marker_state(gate, &marker.key);
            return Ok(Some(done));
        }
        IndexSourceState::Blocked => return Ok(None),
        IndexSourceState::Live(witness) => witness,
    };
    let Some((asked, filled)) = proved.with_session(gate, |session| {
        let asked = fill.request(gate, session, marker, &witness)?;
        Some((
            asked,
            vector_fill(&snap, &marker.key, fill.embedder.as_ref()),
        ))
    }) else {
        return Ok(None);
    };
    let commit = CoreCommit::new(gate, marker.work.clone(), &marker.key).clear(marker.clone());
    let mut batch = match filled {
        VectorFill::Filled(batch) => batch,
        VectorFill::NothingOwed => Batch::new(),
        VectorFill::NoAnswer => {
            gate.index_embedder
                .deferred_no_answer
                .insert(marker.key.clone(), asked);
            return Ok(None);
        }
    };
    append_expects(&mut batch, witness.expects);
    let done = land(gate, commit.batch(batch), times)?;
    clear_marker_state(gate, &marker.key);
    Ok(Some(done))
}

/// A stale commit can be split. Retry only its proposed clears, never a blocked or unanswered
/// marker, even if the embedder has made progress in the meantime.
pub(super) enum BatchFailure<'a> {
    Retry(Vec<&'a Marker>),
    Refused(Refusal),
}

/// Prove the channel again and witness all the sources on the same snapshot as the graph update.
pub(super) fn vector_batch_bound<'a>(
    gate: &mut Gate,
    markers: &'a [Marker],
    embedder: &dyn Embedder,
    times: Times,
) -> Result<Option<(CommitDone, usize)>, BatchFailure<'a>> {
    let Some((proved, fill)) = VectorRequest::begin(gate, embedder) else {
        return Ok(None);
    };
    let snap = gate.store.snapshot();
    let feed = FeedRecency::of(gate);
    let mut cleared = Vec::new();
    let mut live = Vec::new();
    for marker in markers {
        match resolve_live_source(
            gate,
            &snap,
            marker,
            proved.owner,
            proved.destination,
            times,
            &feed,
        ) {
            IndexSourceState::NothingOwed => cleared.push(marker),
            IndexSourceState::Blocked => {}
            IndexSourceState::Live(witness) => live.push((marker, witness)),
        }
    }
    drop(feed);

    let mut work = BTreeMap::new();
    let Some(mut filled) = proved.with_session(gate, |session| {
        let mut live_keys = Vec::with_capacity(live.len());
        for (marker, witness) in live {
            let Some(asked) = fill.request(gate, session, marker, &witness) else {
                continue;
            };
            live_keys.push(marker.key.clone());
            work.insert(marker.key.as_slice(), (marker, asked, witness.expects));
        }
        Some(core_memory::index::vector_fill_batch(
            &snap,
            &live_keys,
            fill.embedder.as_ref(),
        ))
    }) else {
        return Ok(None);
    };
    for key in filled.no_answer {
        let (_, asked, _) = work.remove(key.as_slice()).expect("a key sent for filling");
        gate.index_embedder.deferred_no_answer.insert(key, asked);
    }
    for key in filled.cleared {
        let (marker, _, expects) = work.remove(key.as_slice()).expect("a key sent for filling");
        append_expects(&mut filled.batch, expects);
        cleared.push(marker);
    }
    let Some(first) = cleared.first() else {
        return Ok(None);
    };
    let mut commit = CoreCommit::new(gate, WORK_VECTOR, &first.key).batch(filled.batch);
    commit.clear.extend(cleared.iter().copied().cloned());
    match land(gate, commit, times) {
        Ok(done) => {
            for marker in &cleared {
                clear_marker_state(gate, &marker.key);
            }
            Ok(Some((done, cleared.len())))
        }
        Err(r)
            if markers.len() > 1
                && (r.word == crate::words::STALE
                    || r.word == core_rows::store::words::MARKER_NOT_YOURS) =>
        {
            Err(BatchFailure::Retry(cleared))
        }
        Err(r) => Err(BatchFailure::Refused(r)),
    }
}

fn clear_marker_state(gate: &mut Gate, marker_key: &[u8]) {
    gate.index_embedder.deferred_no_answer.remove(marker_key);
    gate.index_embedder.stale_witnesses.remove(marker_key);
}

fn live_vault_owner(gate: &Gate) -> Option<PersonId> {
    let candidate = gate
        .folded
        .machine
        .owner_of(&MachineId(gate.machine))
        .or_else(|| gate.first_person())?;
    let live = gate.folded.people.is_in(&candidate) && gate.folded.owners().contains(&candidate);
    live.then_some(candidate)
}

fn destination_of_channel(kind: ChannelKind) -> Destination {
    match kind {
        ChannelKind::InProcess | ChannelKind::Supervised | ChannelKind::Paired(_) => {
            Destination::Home
        }
        ChannelKind::External(target) => Destination::External(target),
    }
}

fn transport_admitted(destination: Destination, transport: &Transport) -> bool {
    match destination {
        Destination::Home => matches!(transport, Transport::Runtime(_)),
        Destination::External(_) => {
            matches!(transport, Transport::Runtime(_) | Transport::Http(_))
        }
    }
}

fn external_place_admits_question(
    snap: &Snapshot,
    keys: &KeyTable,
    target: Id,
    place: Place,
) -> bool {
    let (route, _) = model_routes::read(
        snap,
        keys,
        &WORK_VECTOR,
        Destination::External(target),
        &[place],
    );
    route.may_carry(&place, level::PRIVATE)
}

fn installed_binding(
    gate: &Gate,
    installed: &Arc<dyn Embedder + Send + Sync>,
) -> Option<(Arc<Registry>, ModelPath, u64, Destination)> {
    let entry = gate.index_embedder.binding.as_ref()?;
    let bound = entry.embedder.upgrade()?;
    std::ptr::addr_eq(Arc::as_ptr(&bound), Arc::as_ptr(installed)).then(|| {
        (
            entry.registry.clone(),
            entry.path.clone(),
            entry.generation,
            entry.destination,
        )
    })
}

fn prove_embedder_channel(
    gate: &Gate,
    installed: &Arc<dyn Embedder + Send + Sync>,
) -> Option<ProvedEmbedder> {
    let (registry, path, binding_gen, expected_destination) = installed_binding(gate, installed)?;
    let vault = gate.folded.vault.vault()?.0;
    let owner = live_vault_owner(gate)?;
    let facts = Facts {
        path: &path,
        vault,
        owner,
        machines: &gate.folded.machine,
    };
    let channel = registry.resolve(&facts)?;
    let destination = destination_of_channel(channel.kind());
    (destination == expected_destination).then_some(ProvedEmbedder {
        registry,
        path,
        vault,
        owner,
        channel,
        destination,
        binding_gen,
    })
}

impl ProvedEmbedder {
    /// Consume this single-use witness at the point bytes may leave the Gate.
    fn with_session<T>(self, gate: &Gate, run: impl FnOnce(Id) -> Option<T>) -> Option<T> {
        let facts = Facts {
            path: &self.path,
            vault: self.vault,
            owner: self.owner,
            machines: &gate.folded.machine,
        };
        self.registry
            .with_channel(self.channel, &facts, |transport, session| {
                if !transport_admitted(self.destination, transport) {
                    return None;
                }
                run(session)
            })?
    }
}

fn resolve_live_source(
    gate: &Gate,
    snap: &Snapshot,
    marker: &Marker,
    owner: PersonId,
    destination: Destination,
    times: Times,
    feed: &FeedRecency,
) -> IndexSourceState {
    let marker_key = marker.key.as_slice();
    let Some(row) = decode_row_key(marker_key).filter(|r| encode_row_key(r) == marker_key) else {
        return IndexSourceState::NothingOwed;
    };
    let text_row_key = text_key(marker_key);
    let Some(text_row) = snap.get(&text_row_key) else {
        return IndexSourceState::NothingOwed;
    };
    let Some(text_entry) = text_row.body::<TextEntry>() else {
        return IndexSourceState::NothingOwed;
    };
    let Some(source_row) =
        live_source_row_in_view(snap, &gate.tables.kinds, &row, &text_row, &text_entry)
    else {
        return IndexSourceState::Blocked;
    };
    if !witness_source_revision(
        gate,
        snap,
        marker,
        &row,
        &text_row_key,
        &source_row,
        &text_row,
        feed,
    ) {
        return IndexSourceState::Blocked;
    }
    if !matches_live_content(snap, &row, &source_row, &text_row, &text_entry) {
        return IndexSourceState::Blocked;
    }
    let source_version = source_row.version();
    if !embedder_route_admits_word_sources(
        gate,
        snap,
        &row,
        source_version,
        owner,
        destination,
        times,
    ) {
        return IndexSourceState::Blocked;
    }
    let text_version = text_row.version();
    IndexSourceState::Live(LiveWitness {
        text_version,
        source_version,
        expects: source_expectations(snap, &row, &text_row_key, source_version, text_version),
    })
}

#[allow(clippy::too_many_arguments)]
fn witness_source_revision(
    gate: &Gate,
    snap: &Snapshot,
    marker: &Marker,
    row: &RowKey,
    text_row_key: &RowKey,
    source_row: &Row,
    text_row: &Row,
    feed: &FeedRecency,
) -> bool {
    let Some(current) = snapshot_revision_witness(snap, row, text_row, source_row) else {
        return false;
    };
    if gate
        .index_embedder
        .stale_witnesses
        .get(&marker.key)
        .is_some_and(|s| s.revision == current)
    {
        return false;
    }
    if feed.moved_past_text(snap, row, text_row_key) {
        return false;
    }
    if read_text_revision_witness(snap, &marker.key).as_ref() != Some(&current) {
        return false;
    }
    provenance_binds_exact_revision(gate, snap, row, text_row_key, source_row, text_row, feed)
}

fn provenance_binds_exact_revision(
    gate: &Gate,
    snap: &Snapshot,
    row: &RowKey,
    text_row_key: &RowKey,
    source_row: &Row,
    text_row: &Row,
    feed: &FeedRecency,
) -> bool {
    let Some(text_receipt) = crate::commit::read_receipt(snap, &ReceiptId(text_row.stamp.basis))
    else {
        return false;
    };
    if text_row.stamp.when != text_receipt.at
        || text_row.stamp.machine != text_receipt.machine
        || text_row.stamp.who != text_receipt.actor.id
    {
        return false;
    }
    let entity_id = if row.table == TABLE_ENTITY {
        let Some(id) = Id::from_stored(&row.key).map(EntityId) else {
            return false;
        };
        if !entity_docs_not_newer(snap, id, text_row.stamp.when) {
            return false;
        }
        Some(id)
    } else {
        None
    };

    // Path 1: Direct same-commit write (`text_row` and `source_row` carry the exact commit stamp).
    if text_row.stamp == source_row.stamp {
        return text_receipt.changed.contains(row);
    }

    // Path 2: Entity document-only reindex (document edit/op or edit removal updating `TABLE_TEXT`
    // without rewriting `entity_row`).
    if let Some(id) = entity_id
        && !text_receipt.changed.contains(row)
        && text_receipt
            .changed
            .iter()
            .any(|k| is_entity_doc_change(k, id))
    {
        let source_not_after =
            crate::commit::read_receipt(snap, &ReceiptId(source_row.stamp.basis))
                .is_none_or(|sr| sr.at <= text_receipt.at);
        return source_row.stamp.when <= text_row.stamp.when && source_not_after;
    }

    // Path 3: Arrived row indexed in the same commit (`Gate::receive` `ReceiptEnd::Received`, or a
    // single commit carrying an arrived peer row with identical feed commit sequence).
    let arrived_in_text_commit = text_receipt.changed.contains(row)
        || entity_id.is_some_and(|id| {
            text_receipt
                .changed
                .iter()
                .any(|k| is_entity_doc_change(k, id))
        })
        || text_receipt
            .changed
            .iter()
            .any(|k| row_of_side_key(k).as_ref() == Some(row));
    if arrived_in_text_commit {
        let local_overwrite_after =
            crate::commit::read_receipt(snap, &ReceiptId(source_row.stamp.basis)).is_some_and(
                |sr| {
                    sr.id != text_receipt.id
                        && sr.machine == gate.machine
                        && sr.end != ReceiptEnd::Received
                        && sr.at >= text_receipt.at
                        && sr.changed.contains(row)
                },
            );
        if local_overwrite_after {
            return false;
        }
        if text_receipt.end == ReceiptEnd::Received {
            return true;
        }
        if text_receipt.verb == crate::core_body::part_a::memory::OPEN_HELD
            && text_receipt.end == ReceiptEnd::Applied
        {
            if text_receipt.changed.contains(row) {
                return source_row.stamp.basis == text_row.stamp.basis
                    && source_row.stamp.machine == gate.machine
                    && source_row.stamp.when <= text_row.stamp.when;
            }
            let source_not_after =
                crate::commit::read_receipt(snap, &ReceiptId(source_row.stamp.basis))
                    .is_none_or(|sr| sr.at <= text_receipt.at);
            return source_row.stamp.when <= text_row.stamp.when && source_not_after;
        }
        let same_commit_in_feed = feed
            .last_seq(row)
            .zip(feed.last_seq(text_row_key))
            .is_some_and(|(s_seq, t_seq)| s_seq == t_seq);
        return source_row.stamp.machine != gate.machine && same_commit_in_feed;
    }

    // Path 4: Deferred reindex (`WORK_INDEX_OWED`, `WORK_INDEX_ARRIVAL`,
    // `core_replica::copies::WORK_INDEX_OWED`) committed after `source_row`.
    if is_deferred_index_verb(&text_receipt.verb) && !text_receipt.changed.contains(row) {
        let source_not_after =
            crate::commit::read_receipt(snap, &ReceiptId(source_row.stamp.basis))
                .is_none_or(|sr| sr.at <= text_receipt.at);
        return source_row.stamp.when <= text_row.stamp.when && source_not_after;
    }

    false
}

fn embedder_route_admits_word_sources(
    gate: &Gate,
    snap: &Snapshot,
    row: &RowKey,
    witnessed_source_version: Id,
    owner: PersonId,
    destination: Destination,
    times: Times,
) -> bool {
    let read = ReadState {
        snapshot: snap.clone(),
        folded: gate.folded.clone(),
        tables: gate.tables.clone(),
        verbs: gate.verbs.clone(),
        copy: gate.copy,
        machine: gate.machine,
        times,
    };
    let narrowed = NarrowedView::new(
        &read,
        BodyOf::Core,
        Reader::Everything {
            reader: owner.0,
            at: times.authority,
        },
        Vec::new(),
    );
    let Some(served) = View::get(&narrowed, row) else {
        return false;
    };
    if served.version() != witnessed_source_version {
        return false;
    }
    let Some(ws) = narrowed.word_sources(row, witnessed_source_version) else {
        return false;
    };
    if ws.shown.is_empty() {
        return false;
    }
    if matches!(destination, Destination::External(_))
        && ws.shown.iter().any(|s| s.level >= level::SEALED)
    {
        return false;
    }
    let visible: Vec<_> = ws.shown.iter().map(|s| s.place).collect();
    let (route, _) =
        model_routes::read(snap, &gate.tables.keys, &WORK_VECTOR, destination, &visible);
    route.check_all(&ws.shown).is_ok()
}

fn expect_row(snap: &Snapshot, key: RowKey) -> Expectation {
    let is = match snap.get(&key) {
        Some(r) => Expected::Version(r.version()),
        None => Expected::Absent,
    };
    Expectation { key, is }
}

fn source_expectations(
    snap: &Snapshot,
    row: &RowKey,
    text_row_key: &RowKey,
    source_version: Id,
    text_version: Id,
) -> Vec<Expectation> {
    let mut expects = vec![
        Expectation {
            key: text_row_key.clone(),
            is: Expected::Version(text_version),
        },
        Expectation {
            key: row.clone(),
            is: Expected::Version(source_version),
        },
        expect_row(snap, lineage_key(row)),
        expect_row(snap, mark_key_of(row)),
        expect_row(snap, archive_key_of(row)),
        expect_row(snap, text_witness_key(&encode_row_key(row))),
    ];
    if row.table == TABLE_ENTITY
        && let Some(id) = Id::from_stored(&row.key).map(EntityId)
    {
        for (doc_key, doc_row) in entity_all_document_rows(snap, id) {
            expects.push(Expectation {
                key: doc_key.clone(),
                is: Expected::Version(doc_row.version()),
            });
            expects.push(expect_row(snap, lineage_key(&doc_key)));
            expects.push(expect_row(snap, mark_key_of(&doc_key)));
            expects.push(expect_row(snap, archive_key_of(&doc_key)));
        }
    }
    expects
}

fn append_expects(batch: &mut Batch, expects: Vec<Expectation>) {
    for exp in expects {
        if !batch.expects.iter().any(|existing| existing.key == exp.key) {
            batch.expects.push(exp);
        }
    }
}

#[cfg(test)]
mod tests;
