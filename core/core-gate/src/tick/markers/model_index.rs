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
        let facts = Facts {
            path: &proved.path,
            vault: proved.vault,
            owner: proved.owner,
            machines: &self.folded.machine,
        };
        let vector = proved
            .registry
            .with_channel(proved.channel, &facts, |transport, _| {
                transport_admitted(destination, transport)
                    .then(|| installed.embed_question(question, within_ms))
            })
            .flatten()
            .flatten()?;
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
    let session_gen = proved_session(gate, proved)?;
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
    let mut looked = gate.index_embedder.runnable_looked.lock().unwrap_or_else(PoisonError::into_inner);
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

/// Drains one `WORK_VECTOR` marker only through the bound installed embedder, exact live source
/// revision, and admitted model route; returns `Ok(None)` without calling `embed` when unbound,
/// unattested, route-blocked, stale, or deferred after `NoAnswer`.
pub(super) fn vector_one_bound(
    gate: &mut Gate,
    marker: &Marker,
    embedder: &dyn Embedder,
    times: Times,
) -> Result<Option<CommitDone>, Refusal> {
    let Some(installed) = gate.ports.embedder.clone() else {
        return Ok(None);
    };
    if !std::ptr::addr_eq(
        installed.as_ref() as *const dyn Embedder,
        embedder as *const dyn Embedder,
    ) {
        return Ok(None);
    }
    let Some(proved) = prove_embedder_channel(gate, &installed) else {
        return Ok(None);
    };
    let destination = proved.destination;
    let binding_gen = proved.binding_gen;
    let space = installed.space();
    // Read before the text is handed over: an answer that comes in from here on is not missed.
    let Some(progress) = installed.progress() else {
        return Ok(None);
    };
    let snap = gate.store.snapshot();
    let source = {
        let feed = FeedRecency::of(gate);
        resolve_live_source(gate, &snap, marker, proved.owner, destination, times, &feed)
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
    let facts = Facts {
        path: &proved.path,
        vault: proved.vault,
        owner: proved.owner,
        machines: &gate.folded.machine,
    };
    let Some((asked, filled)) = proved
        .registry
        .with_channel(proved.channel, &facts, |transport, session_gen| {
            if !transport_admitted(destination, transport) {
                return None;
            }
            let asked = DeferredVectorWork {
                binding_gen,
                session_gen,
                space,
                progress,
                marker_token: marker.token,
                text_version: witness.text_version,
                source_version: witness.source_version,
            };
            if gate.index_embedder.deferred_no_answer.get(&marker.key) == Some(&asked) {
                return None;
            }
            Some((asked, vector_fill(&snap, &marker.key, installed.as_ref())))
        })
        .flatten()
    else {
        return Ok(None);
    };
    let commit = CoreCommit::new(gate, marker.work.clone(), &marker.key).clear(marker.clone());
    let commit = match filled {
        VectorFill::Filled(mut batch) => {
            append_expects(&mut batch, witness.expects);
            commit.batch(batch)
        }
        VectorFill::NothingOwed => {
            let mut batch = Batch::new();
            append_expects(&mut batch, witness.expects);
            commit.batch(batch)
        }
        VectorFill::NoAnswer => {
            gate.index_embedder
                .deferred_no_answer
                .insert(marker.key.clone(), asked);
            return Ok(None);
        }
    };
    let done = land(gate, commit, times)?;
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
    let Some(installed) = gate.ports.embedder.clone() else {
        return Ok(None);
    };
    if !std::ptr::addr_eq(
        installed.as_ref() as *const dyn Embedder,
        embedder as *const dyn Embedder,
    ) {
        return Ok(None);
    }
    let Some(proved) = prove_embedder_channel(gate, &installed) else {
        return Ok(None);
    };
    let destination = proved.destination;
    let space = installed.space();
    let Some(progress) = installed.progress() else {
        return Ok(None);
    };
    let snap = gate.store.snapshot();
    let feed = FeedRecency::of(gate);
    let mut cleared = Vec::new();
    let mut live = Vec::new();
    for marker in markers {
        match resolve_live_source(gate, &snap, marker, proved.owner, destination, times, &feed) {
            IndexSourceState::NothingOwed => cleared.push(marker),
            IndexSourceState::Blocked => {}
            IndexSourceState::Live(witness) => live.push((marker, witness)),
        }
    }
    drop(feed);

    let facts = Facts {
        path: &proved.path,
        vault: proved.vault,
        owner: proved.owner,
        machines: &gate.folded.machine,
    };
    let mut work = BTreeMap::new();
    let Some(mut filled) = proved
        .registry
        .with_channel(proved.channel, &facts, |transport, session_gen| {
            if !transport_admitted(destination, transport) {
                return None;
            }
            let mut live_keys = Vec::with_capacity(live.len());
            for (marker, witness) in live {
                let asked = DeferredVectorWork {
                    binding_gen: proved.binding_gen,
                    session_gen,
                    space,
                    progress,
                    marker_token: marker.token,
                    text_version: witness.text_version,
                    source_version: witness.source_version,
                };
                if gate.index_embedder.deferred_no_answer.get(&marker.key) == Some(&asked) {
                    continue;
                }
                live_keys.push(marker.key.clone());
                work.insert(marker.key.as_slice(), (marker, asked, witness.expects));
            }
            Some(core_memory::index::vector_fill_batch(
                &snap,
                &live_keys,
                installed.as_ref(),
            ))
        })
        .flatten()
    else {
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

fn proved_session(gate: &Gate, proved: ProvedEmbedder) -> Option<Id> {
    let facts = Facts {
        path: &proved.path,
        vault: proved.vault,
        owner: proved.owner,
        machines: &gate.folded.machine,
    };
    let destination = proved.destination;
    proved
        .registry
        .with_channel(proved.channel, &facts, |transport, session_gen| {
            transport_admitted(destination, transport).then_some(session_gen)
        })
        .flatten()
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
mod tests {
    use super::*;
    use crate::open::{OpenArgs, OpenRequest, Start, StoreAt};
    use crate::tick::TickBudget;
    use crate::types::{CallAnswer, CallId, CallReq, Ports};
    use core_base::fingerprint::Purpose;
    use core_base::register::Name;
    use core_decls::grant::{Holder, HolderKind};
    use core_memory::index::{WORK_INDEX_OWED, unnamed_space, vector_key};
    use core_memory::moves::{DocumentChange, edit_document};
    use core_memory::shapes::{KIND_RECORD, RecordBody, TABLE_CLAIM};
    use core_memory::stored::bytes;
    use core_memory::{
        EntityBody, NewRecord, Source, WriteContext, Writer, WriterClass, entity_id, put_entity,
        put_record, record_key,
    };
    use core_pack_api::{
        ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration,
        HookOutcome, HookPoint, Pin, PortCall, Version,
    };
    use core_rows::scope::{Place, level};
    use core_rows::store::{DocumentForm, Indexed, KindDecl, Op, Shape, Stamp};
    use core_secret::Keystore;
    use std::sync::Mutex;

    const TEST_PURPOSE: Purpose = Purpose::new("test.model_index");
    const PACK_HOME: Name = Name::new("standin.model_index_home");
    const PACK_KINDS: Name = Name::new("standin.model_index_kinds");
    const KIND_VEC_CLAIM: Name = Name::new("standin.model_index_kinds.claim");
    const KIND_VEC_ENTITY: Name = Name::new("standin.model_index_kinds.entity");
    const ENTRY_EMBED: Name = Name::new("standin.embed");
    const UNUSED: Name = Name::new("standin.unused");

    fn test_id(label: &str) -> Id {
        Id::of(TEST_PURPOSE, &[label.as_bytes()])
    }

    fn at(ms: u64) -> Times {
        Times {
            recording: Moment(ms),
            authority: Moment(ms),
        }
    }

    fn world() -> Place {
        Place::whole_world(test_id("world"))
    }

    struct StubBody(Pin);

    impl CompiledBody for StubBody {
        fn pin(&self) -> Pin {
            self.0.clone()
        }

        fn call(
            &self,
            _name: &Name,
            _cx: &ActContext,
            _view: &dyn View,
            _input: &[u8],
            _core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            Err(Refusal::new(UNUSED, "unused"))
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

    struct StubPort;

    impl crate::host::model_channel::ModelPort for StubPort {
        fn accept(&self, _generation: Id, bytes: &[u8]) -> Option<Vec<u8>> {
            Some(bytes.to_vec())
        }
    }

    struct SpyEmbedder {
        space: Id,
        vec: Vec<f32>,
        calls: Mutex<Vec<String>>,
    }

    impl SpyEmbedder {
        fn new(space: Id, vec: Vec<f32>) -> Arc<Self> {
            Arc::new(Self {
                space,
                vec,
                calls: Mutex::new(Vec::new()),
            })
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("calls lock").clone()
        }
    }

    impl Embedder for SpyEmbedder {
        fn embed(&self, text: &str) -> Option<Vec<f32>> {
            self.calls
                .lock()
                .expect("calls lock")
                .push(text.to_string());
            Some(self.vec.clone())
        }

        fn embed_question(&self, question: &str, _within_ms: u64) -> Option<Vec<f32>> {
            self.calls
                .lock()
                .expect("calls lock")
                .push(question.to_string());
            Some(self.vec.clone())
        }

        fn space(&self) -> Id {
            self.space
        }
    }

    struct ControllableEmbedder {
        space: Id,
        answer: Mutex<Option<Vec<f32>>>,
        calls: Mutex<Vec<String>>,
    }

    impl ControllableEmbedder {
        fn new(space: Id, answer: Option<Vec<f32>>) -> Arc<Self> {
            Arc::new(Self {
                space,
                answer: Mutex::new(answer),
                calls: Mutex::new(Vec::new()),
            })
        }

        fn set_answer(&self, answer: Option<Vec<f32>>) {
            *self.answer.lock().expect("answer lock") = answer;
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().expect("calls lock").clone()
        }
    }

    impl Embedder for ControllableEmbedder {
        fn embed(&self, text: &str) -> Option<Vec<f32>> {
            self.calls
                .lock()
                .expect("calls lock")
                .push(text.to_string());
            self.answer.lock().expect("answer lock").clone()
        }

        fn space(&self) -> Id {
            self.space
        }
    }

    fn vectored_kinds_pack() -> (Declaration, Arc<dyn CompiledBody + Send + Sync>) {
        let mut decl = Declaration::new(PACK_KINDS, Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        let mut claim = KindDecl::new(KIND_VEC_CLAIM, TABLE_CLAIM, Shape::Claim);
        claim.indexed = Indexed {
            words: true,
            vector: true,
            graph: false,
        };
        let mut entity = KindDecl::new(
            KIND_VEC_ENTITY,
            TABLE_ENTITY,
            Shape::Entity {
                document: Some(DocumentForm::Text),
            },
        );
        entity.indexed = Indexed {
            words: true,
            vector: true,
            graph: false,
        };
        decl.kinds = vec![claim, entity];
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(StubBody(decl.pin()));
        (decl, body)
    }

    fn make_home_link(vault: Id, generation: Arc<Mutex<Id>>) -> Link {
        let pin = Pin {
            name: PACK_HOME,
            version: Version::new(1, 0, 0),
            hash: ContentHash::of(b"home-body"),
        };
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(StubBody(pin.clone()));
        let transport = Transport::Runtime(Arc::new(StubPort));
        let session_transport = transport.clone();
        Link {
            path: ModelPath {
                call: PortCall::new(crate::tables::ports::EMBEDDER, WORK_VECTOR)
                    .filled_by(PACK_HOME),
                entry: ENTRY_EMBED,
                pin,
                body,
                transport,
                outside: Vec::new(),
            },
            expected: ChannelKind::InProcess,
            attest: Some(Arc::new(move || {
                Some(crate::host::model_channel::Session {
                    vault,
                    generation: *generation.lock().expect("gen lock"),
                    kind: ChannelKind::InProcess,
                    transport: session_transport.clone(),
                })
            })),
        }
    }

    fn bound_gate_with_kinds(embedder: Arc<dyn Embedder + Send + Sync>) -> (Gate, Arc<Mutex<Id>>) {
        let (decl, body) = vectored_kinds_pack();
        let mut gate = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(10))
            .compiled(vec![decl.clone()])
            .bodies(vec![body])
            .ports(Ports {
                embedder: Some(embedder.clone()),
                ..Ports::default()
            })
            .start(Start::OwnersKey)
            .first_person("Local Owner")
            .open()
            .expect("open gate");
        let _ = gate.tick(at(11), TickBudget::default());

        let call = CallId::of(&[b"install-vectored-kinds"]);
        let presented = gate.present_signing_key(call, at(12)).expect("owner key");
        let input = ActInput {
            args: decl.encode(),
            ..ActInput::default()
        }
        .encode();
        let ans = gate.call(
            CallReq {
                call,
                verb: Name::new("pack.install"),
                input,
                presented,
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            at(12),
        );
        assert!(matches!(ans, CallAnswer::Done { .. }));
        let _ = gate.tick(at(13), TickBudget::default());

        let vault = gate.folded.vault.vault().expect("vault").0;
        let session_gen = Arc::new(Mutex::new(test_id("gen-1")));
        let link = make_home_link(vault, session_gen.clone());
        assert!(gate.bind_index_embedder(embedder, link));
        (gate, session_gen)
    }

    fn bound_gate(embedder: Arc<SpyEmbedder>) -> Gate {
        let (gate, _) = bound_gate_with_kinds(embedder);
        gate
    }

    fn land_batch(gate: &mut Gate, tag: &[u8], batch: Batch, ms: u64) {
        let owner = gate.first_person().expect("owner");
        let mut commit =
            CoreCommit::new(gate, Name::new("gate.test_model_index"), tag).batch(batch);
        commit.actor = Holder {
            kind: HolderKind::Person,
            id: owner.0,
        };
        commit.place = world();
        land(gate, commit, at(ms)).expect("core commit lands");
    }

    fn write_record(gate: &mut Gate, tag: &str, text: &str, band: u8, ms: u64) -> RowKey {
        let owner = gate.first_person().expect("owner");
        let kind = gate
            .tables
            .kinds
            .get(&KIND_RECORD)
            .expect("record kind")
            .clone();
        let cx = WriteContext {
            writer: Writer {
                id: owner.0,
                class: WriterClass::Human,
            },
            at: Moment(ms),
        };
        let (rid, batch) = put_record(
            &gate.store.snapshot(),
            &kind,
            &cx,
            NewRecord {
                place: world(),
                text: text.to_string(),
                fields: BTreeMap::new(),
                source: Source::UserStated,
                level: band,
                written_from: Vec::new(),
                origin: tag.as_bytes().to_vec(),
                occurred: None,
            },
        )
        .expect("put_record");
        land_batch(gate, tag.as_bytes(), batch, ms);
        record_key(rid)
    }

    fn drain_vectors(gate: &mut Gate, ms: u64, budget: usize) -> crate::tick::TickReport {
        let mut report = crate::tick::TickReport::default();
        let mut pass = crate::tick::Pass {
            times: at(ms),
            budget,
            used: 0,
            core_jobs: &[],
            report: &mut report,
            stop_after: None,
            stopped: false,
            door: None,
        };
        super::super::vectors(gate, &mut pass);
        assert!(report.refused.is_empty(), "{:?}", report.refused);
        report
    }

    #[test]
    fn batched_vector_drain_commits_up_to_64_markers_in_single_commit() {
        let questions = proofs_host::long_turns::questions();
        for count in [20, 70] {
            let embedder = SpyEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
            let mut gate = bound_gate(embedder.clone());
            for (i, question) in questions.iter().cycle().take(count).enumerate() {
                let tag = format!("excerpt-{i}");
                write_record(&mut gate, &tag, question, level::PRIVATE, 20 + i as u64);
            }
            let pending = gate.store.markers(&WORK_VECTOR);
            assert_eq!(pending.len(), count);
            let before = gate.seq();
            let report = drain_vectors(&mut gate, 100, count);
            let commits = count.div_ceil(64);
            assert_eq!(gate.seq() - before, commits as u64);
            assert_eq!(report.receipts.len(), commits);
            assert_eq!(report.drained, count);
            assert_eq!(embedder.calls().len(), count);
            let snap = gate.store.snapshot();
            assert!(!snap.owes(&WORK_VECTOR));
            for (i, marker) in pending.iter().enumerate() {
                let row = snap.get(&vector_key(&marker.key)).expect("vector written");
                assert_eq!(row.stamp.basis, report.receipts[i / 64].id.0);
            }
        }
    }

    #[test]
    fn batched_vector_drain_yields_between_batches_and_respects_the_remaining_budget() {
        use std::sync::atomic::AtomicBool;

        let mut gate = bound_gate(SpyEmbedder::new(unnamed_space(), vec![1.0]));
        let owed = (0..70).fold(Batch::new(), |batch, i| {
            let id = proofs_host::seats::id(&format!("absent-{i}"));
            batch.owe(
                WORK_VECTOR,
                encode_row_key(&RowKey::by_id(TABLE_ENTITY, id)),
            )
        });
        land_batch(&mut gate, b"missing-texts", owed, 20);
        gate.yield_to_door(Some(Arc::new(AtomicBool::new(true))));
        let first = drain_vectors(&mut gate, 21, 70);
        assert!(first.more);
        assert_eq!(first.drained, 64);
        gate.yield_to_door(None);
        let second = drain_vectors(&mut gate, 22, 4);
        assert!(second.more);
        assert_eq!(second.drained, 4);
        assert_eq!(gate.store.markers(&WORK_VECTOR).len(), 2);
    }

    #[test]
    fn batched_vector_drain_mixed_no_answer_blocked_and_nothing_owed() {
        struct Selective(Arc<SpyEmbedder>);
        impl Embedder for Selective {
            fn embed(&self, text: &str) -> Option<Vec<f32>> {
                self.0
                    .embed(text)
                    .filter(|_| text != "waiting for an answer")
            }
        }

        let spy = SpyEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
        let embedder = Arc::new(Selective(spy.clone()));
        let (mut gate, generation) = bound_gate_with_kinds(embedder.clone());
        let vault = gate.folded.vault.vault().unwrap().0;
        let target = proofs_host::seats::id("remote endpoint");
        let link = make_external_link(vault, target, generation.clone());
        assert!(gate.bind_index_embedder(embedder, link));
        let empty = core_decls::setting::Value::Map(BTreeMap::new());
        let (routes, _) =
            model_routes::preview(&empty, &WORK_VECTOR, target, &[(world(), None)], &[])
                .expect("admit private records only");
        set_model_routes(&mut gate, routes, b"admitted", 15);

        let good = [("row-a", "blue sky"), ("row-b", "green grass")].map(|(tag, text)| {
            encode_row_key(&write_record(&mut gate, tag, text, level::PRIVATE, 20))
        });
        let unanswered = encode_row_key(&write_record(
            &mut gate,
            "pending",
            "waiting for an answer",
            level::PRIVATE,
            21,
        ));
        let blocked = encode_row_key(&write_record(
            &mut gate,
            "above-floor",
            "denied by route",
            level::SENSITIVE,
            22,
        ));
        let absent = RowKey::by_id(TABLE_ENTITY, proofs_host::seats::id("absent entity"));
        let owed = Batch::new().owe(WORK_VECTOR, encode_row_key(&absent));
        land_batch(&mut gate, b"no-text", owed, 23);
        let mut pending = gate.store.markers(&WORK_VECTOR);
        assert_eq!(pending.len(), 5);
        pending.retain(|m| m.key == unanswered || m.key == blocked);

        let before = gate.seq();
        let report = drain_vectors(&mut gate, 24, 4);
        assert_eq!(report.drained, 3);
        assert_eq!(report.receipts.len(), 1);
        assert_eq!(gate.seq(), before + 1);
        let snap = gate.store.snapshot();
        assert_eq!(snap.markers(&WORK_VECTOR), pending);
        for key in good {
            let row = snap.get(&vector_key(&key)).unwrap();
            assert_eq!(row.stamp.basis, report.receipts[0].id.0);
        }
        assert!(snap.get(&vector_key(&blocked)).is_none());
        assert!(snap.get(&vector_key(&unanswered)).is_none());
        let deferred = &gate.index_embedder.deferred_no_answer;
        assert!(deferred.get(&unanswered).is_some());
        assert!(deferred.get(&blocked).is_none());
        let mut calls = spy.calls();
        calls.sort();
        assert_eq!(calls, ["blue sky", "green grass", "waiting for an answer"]);

        // An unchanged deferral costs no call. A new session can ask again but still owes no commit.
        drain_vectors(&mut gate, 25, 4);
        assert_eq!(spy.calls().len(), 3);
        *generation.lock().unwrap() = proofs_host::seats::id("next session");
        let retry = drain_vectors(&mut gate, 26, 4);
        assert_eq!(spy.calls().len(), 4);
        assert!(retry.receipts.is_empty());
        assert_eq!(gate.seq(), before + 1);
        assert_eq!(gate.store.markers(&WORK_VECTOR), pending);
    }

    #[test]
    fn batched_vector_drain_conflict_falls_back_without_stalling_siblings() {
        use crate::commit::{GroupWriteRequest, SubmitOutcome, WriteClass};
        use crate::types::{ActHeader, CommitPlan, Origin};

        let embedder = SpyEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
        let mut gate = bound_gate(embedder.clone());
        crate::commit::p19_tests::enroll_machine_pq_pins(&mut gate, 16);
        let key = write_record(&mut gate, "racing", "before edit", level::PRIVATE, 20);
        let racing = gate.store.markers(&WORK_VECTOR);
        assert_eq!(racing.len(), 1);
        let siblings =
            [("peer-a", "first sibling"), ("peer-b", "second sibling")].map(|(tag, text)| {
                encode_row_key(&write_record(&mut gate, tag, text, level::PRIVATE, 21))
            });

        // The writer fence in land flushes the queued edit AFTER vector_fill_batch reads the
        // source. Only the source version changes, not the text row or the marker token.
        let row = gate.store.snapshot().get(&key).unwrap();
        let mut edited = row.body::<RecordBody>().unwrap();
        edited.text = "after edit".into();
        let draft = core_memory::stored::draft(key.clone(), KIND_RECORD, world(), &edited);
        let actor = Holder::person(gate.first_person().unwrap());
        let edit = GroupWriteRequest {
            logical_write_id: proofs_host::seats::id("queued edit"),
            request_digest: proofs_host::seats::id("edit request"),
            write_class: WriteClass::PageData,
            enqueued_at: at(22),
            payload_commitment: None,
            plan: CommitPlan {
                header: ActHeader {
                    call: CallId::of(&[b"queued-edit"]),
                    verb: Name::new("gate.test_model_index"),
                    actor,
                    for_whom: actor,
                    place: world(),
                    origin: Origin::Host,
                    under: Vec::new(),
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                batch: Batch::new().put(draft),
                acts: Vec::new(),
                arrived: Vec::new(),
                clear: Vec::new(),
                keep_answer: None,
            },
        };
        assert!(matches!(
            gate.submit_group_write(edit).unwrap(),
            SubmitOutcome::QueuedProvisional { .. }
        ));
        let report = drain_vectors(&mut gate, 23, 3);
        assert_eq!(report.receipts.len(), 2);
        assert_eq!(report.drained, 2);
        let snap = gate.store.snapshot();
        assert_ne!(snap.get(&key).unwrap().version(), row.version());
        assert_eq!(snap.markers(&WORK_VECTOR), racing);
        assert!(snap.get(&vector_key(&racing[0].key)).is_none());
        for sibling in siblings {
            assert!(snap.get(&vector_key(&sibling)).is_some());
        }
        let mut calls = embedder.calls();
        calls.sort();
        assert_eq!(
            calls,
            [
                "before edit",
                "first sibling",
                "first sibling",
                "second sibling",
                "second sibling"
            ]
        );
    }

    #[test]
    fn entity_document_edit_and_deferred_index_remain_runnable() {
        let embedder = SpyEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
        let mut gate = bound_gate(embedder.clone());
        let owner = gate.first_person().expect("owner");
        let ent_kind = gate
            .tables
            .kinds
            .get(&KIND_VEC_ENTITY)
            .expect("entity kind")
            .clone();

        // Legitimate entity + later document edit updates TABLE_TEXT without rewriting entity row.
        let eid = entity_id(&KIND_VEC_ENTITY, b"doc-entity");
        let mut ebody = EntityBody::new(KIND_VEC_ENTITY, "journal");
        ebody.level = level::PRIVATE;
        let cx20 = WriteContext {
            writer: Writer {
                id: owner.0,
                class: WriterClass::Human,
            },
            at: Moment(20),
        };
        let b1 = put_entity(
            &gate.store.snapshot(),
            &ent_kind,
            &cx20,
            eid,
            world(),
            &ebody,
            &[],
        )
        .expect("put_entity");
        land_batch(&mut gate, b"put-doc-entity", b1, 20);

        let cx25 = WriteContext {
            writer: Writer {
                id: owner.0,
                class: WriterClass::Human,
            },
            at: Moment(25),
        };
        let b2 = edit_document(
            &gate.store.snapshot(),
            &ent_kind,
            &cx25,
            eid,
            DocumentChange {
                offset: 0,
                remove: 0,
                insert: "harbor notes".to_string(),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("edit_document");
        land_batch(&mut gate, b"edit-doc-entity", b2, 25);

        assert!(gate.owes_work(), "valid entity document edit is runnable");
        let r = gate.tick(at(26), TickBudget::default());
        assert!(r.refused.is_empty());
        assert_eq!(embedder.calls(), vec!["journal harbor notes".to_string()]);
        assert!(gate.store.markers(&WORK_VECTOR).is_empty());

        // Legitimate deferred reindex via WORK_INDEX_OWED remains runnable too.
        let rec_key = write_record(
            &mut gate,
            "deferred-rec",
            "lantern catalog",
            level::PRIVATE,
            30,
        );
        let r = gate.tick(at(31), TickBudget::default());
        assert!(r.refused.is_empty());
        assert_eq!(embedder.calls().len(), 2);

        // Remove index entries and owe WORK_INDEX_OWED so index_one rebuilds TABLE_TEXT.
        let rm_snap = gate.store.snapshot();
        let mut rm = core_memory::index::Upkeep::new(&rm_snap);
        rm.remove(&rec_key);
        let rm_batch = rm.finish().owe(WORK_INDEX_OWED, encode_row_key(&rec_key));
        land_batch(&mut gate, b"reowe-index", rm_batch, 32);

        let r1 = gate.tick(at(33), TickBudget::default());
        assert!(r1.refused.is_empty());
        assert!(gate.owes_work(), "rebuilt TABLE_TEXT owes vector work");
        let r2 = gate.tick(at(34), TickBudget::default());
        assert!(r2.refused.is_empty());
        assert_eq!(embedder.calls().len(), 3);
        assert!(gate.store.markers(&WORK_VECTOR).is_empty());
    }

    #[test]
    fn no_answer_suppresses_spin_until_readiness_or_state_changes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir.path().join("vault");
        let keys = dir.path().join("keys");
        let embedder = ControllableEmbedder::new(unnamed_space(), None);
        let keystore = Keystore::open(&keys).expect("open keystore");
        let mut gate = OpenArgs::new(StoreAt::Folder(folder.clone()), keystore, at(10))
            .ports(Ports {
                embedder: Some(embedder.clone()),
                ..Ports::default()
            })
            .start(Start::OwnersKey)
            .first_person("Local Owner")
            .open()
            .expect("open folder gate");
        let _ = gate.tick(at(11), TickBudget::default());
        let vault = gate.folded.vault.vault().expect("vault").0;
        let session_gen = Arc::new(Mutex::new(test_id("no-answer-gen-1")));
        assert!(
            gate.bind_index_embedder(embedder.clone(), make_home_link(vault, session_gen.clone()))
        );

        let k1 = write_record(
            &mut gate,
            "na-rec-1",
            "deferred record one",
            level::PRIVATE,
            20,
        );
        assert!(gate.owes_work(), "initial live marker owes work");

        // Tick 1: adapter returns None (VectorFill::NoAnswer); marker stays pending, no spin.
        let r1 = gate.tick(at(21), TickBudget::default());
        assert!(r1.refused.is_empty());
        assert!(!r1.more);
        assert_ne!(r1.next_wake, Some(Moment(21)));
        assert_eq!(embedder.calls(), vec!["deferred record one".to_string()]);
        assert_eq!(gate.store.markers(&WORK_VECTOR).len(), 1);
        assert!(
            !gate.owes_work(),
            "owes_work must return false after NoAnswer without state/readiness change"
        );

        // Repeated tick() without readiness/source change must NOT spin-call the adapter.
        let r2 = gate.tick(at(22), TickBudget::default());
        assert!(r2.refused.is_empty());
        assert!(!r2.more);
        assert_ne!(r2.next_wake, Some(Moment(22)));
        assert_eq!(
            embedder.calls().len(),
            1,
            "repeated tick must not spin-call adapter after NoAnswer"
        );
        assert_eq!(gate.store.markers(&WORK_VECTOR).len(), 1);

        // Recovery 1: session generation rotation wakes the pending marker.
        embedder.set_answer(Some(vec![1.0, 0.0]));
        *session_gen.lock().expect("gen lock") = test_id("no-answer-gen-2");
        assert!(gate.owes_work(), "new session generation must wake marker");
        let r3 = gate.tick(at(23), TickBudget::default());
        assert!(r3.refused.is_empty());
        assert_eq!(embedder.calls().len(), 2);
        assert!(gate.store.markers(&WORK_VECTOR).is_empty());
        assert!(
            gate.store
                .snapshot()
                .get(&vector_key(&encode_row_key(&k1)))
                .is_some()
        );

        // Recovery 2: rebind wakes a NoAnswer marker (empty vector also produces NoAnswer).
        embedder.set_answer(Some(Vec::new()));
        let k2 = write_record(
            &mut gate,
            "na-rec-2",
            "deferred record two",
            level::PRIVATE,
            30,
        );
        let r4 = gate.tick(at(31), TickBudget::default());
        assert!(r4.refused.is_empty());
        assert_eq!(embedder.calls().len(), 3);
        assert!(!gate.owes_work());
        let _ = gate.tick(at(32), TickBudget::default());
        assert_eq!(
            embedder.calls().len(),
            3,
            "no spin on empty vector NoAnswer"
        );

        embedder.set_answer(Some(vec![0.0, 1.0]));
        assert!(
            gate.bind_index_embedder(embedder.clone(), make_home_link(vault, session_gen.clone()))
        );
        assert!(gate.owes_work(), "rebind must wake deferred marker");
        let r5 = gate.tick(at(33), TickBudget::default());
        assert!(r5.refused.is_empty());
        assert_eq!(embedder.calls().len(), 4);
        assert!(gate.store.markers(&WORK_VECTOR).is_empty());
        assert!(
            gate.store
                .snapshot()
                .get(&vector_key(&encode_row_key(&k2)))
                .is_some()
        );

        // Recovery 3: new marker / re-owe wakes a NoAnswer marker; unrelated record still embeds.
        embedder.set_answer(None);
        let k3 = write_record(
            &mut gate,
            "na-rec-3",
            "deferred record three",
            level::PRIVATE,
            40,
        );
        let _ = gate.tick(at(41), TickBudget::default());
        assert_eq!(embedder.calls().len(), 5);
        assert!(!gate.owes_work());

        embedder.set_answer(Some(vec![1.0, 0.0]));
        let _k4 = write_record(
            &mut gate,
            "live-rec-4",
            "fresh record four",
            level::PRIVATE,
            42,
        );
        assert!(gate.owes_work());
        let _ = gate.tick(at(43), TickBudget::default());
        assert_eq!(
            embedder.calls().last().map(String::as_str),
            Some("fresh record four")
        );
        assert_eq!(
            embedder.calls().len(),
            6,
            "k4 embeds without spin-retrying deferred k3"
        );
        assert!(!gate.owes_work());

        land_batch(
            &mut gate,
            b"reowe-k3",
            Batch::new().owe(WORK_VECTOR, encode_row_key(&k3)),
            44,
        );
        assert!(gate.owes_work(), "new marker token wakes k3");
        let _ = gate.tick(at(45), TickBudget::default());
        assert_eq!(embedder.calls().len(), 7);
        assert!(gate.store.markers(&WORK_VECTOR).is_empty());

        // Recovery 4: reopen wakes a pending NoAnswer marker.
        embedder.set_answer(None);
        let _k5 = write_record(
            &mut gate,
            "na-rec-5",
            "deferred record five",
            level::PRIVATE,
            50,
        );
        let _ = gate.tick(at(51), TickBudget::default());
        assert_eq!(embedder.calls().len(), 8);
        assert!(!gate.owes_work());
        drop(gate);

        embedder.set_answer(Some(vec![0.5, 0.5]));
        let reopened_ks = Keystore::open(&keys).expect("reopen keystore");
        let reopened_args =
            OpenArgs::new(StoreAt::Folder(folder), reopened_ks, at(60)).ports(Ports {
                embedder: Some(embedder.clone()),
                ..Ports::default()
            });
        let mut reopened =
            Gate::open_existing(OpenRequest::from(reopened_args)).expect("reopen folder gate");
        assert!(reopened.bind_index_embedder(embedder.clone(), make_home_link(vault, session_gen)));
        assert!(
            reopened.owes_work(),
            "reopened gate must wake pending marker"
        );
        let r_reopen = reopened.tick(at(61), TickBudget::default());
        assert!(r_reopen.refused.is_empty());
        assert_eq!(embedder.calls().len(), 9);
        assert!(reopened.store.markers(&WORK_VECTOR).is_empty());
    }

    const TABLE_VEC_CUSTOM: Name = Name::new("standin.model_index_kinds.custom");
    const KIND_VEC_CUSTOM: Name = Name::new("standin.model_index_kinds.custom");

    fn custom_kinds_pack() -> (Declaration, Arc<dyn CompiledBody + Send + Sync>) {
        let mut decl = Declaration::new(PACK_KINDS, Version::new(1, 0, 0));
        decl.body = BodyForm::Compiled;
        let mut claim = KindDecl::new(KIND_VEC_CLAIM, TABLE_CLAIM, Shape::Claim);
        claim.indexed = Indexed {
            words: true,
            vector: true,
            graph: false,
        };
        let mut entity = KindDecl::new(
            KIND_VEC_ENTITY,
            TABLE_ENTITY,
            Shape::Entity {
                document: Some(DocumentForm::Text),
            },
        );
        entity.indexed = Indexed {
            words: true,
            vector: true,
            graph: false,
        };
        let mut custom = KindDecl::new(KIND_VEC_CUSTOM, TABLE_VEC_CUSTOM, Shape::Table);
        custom.indexed = Indexed {
            words: false,
            vector: true,
            graph: false,
        };
        decl.kinds = vec![claim, entity, custom];
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(StubBody(decl.pin()));
        (decl, body)
    }

    fn open_folder_gate_with_kinds(
        folder: &std::path::Path,
        keys: &std::path::Path,
        embedder: Option<Arc<dyn Embedder + Send + Sync>>,
    ) -> Gate {
        let (decl, body) = custom_kinds_pack();
        let ks = Keystore::open(keys).expect("open keystore");
        let mut gate = OpenArgs::new(StoreAt::Folder(folder.to_path_buf()), ks, at(10))
            .compiled(vec![decl.clone()])
            .bodies(vec![body])
            .ports(Ports {
                embedder,
                ..Ports::default()
            })
            .start(Start::OwnersKey)
            .first_person("Local Owner")
            .open()
            .expect("open folder gate");
        let _ = gate.tick(at(11), TickBudget::default());

        let call = CallId::of(&[b"install-custom-kinds"]);
        let presented = gate.present_signing_key(call, at(12)).expect("owner key");
        let input = ActInput {
            args: decl.encode(),
            ..ActInput::default()
        }
        .encode();
        let ans = gate.call(
            CallReq {
                call,
                verb: Name::new("pack.install"),
                input,
                presented,
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            at(12),
        );
        assert!(matches!(ans, CallAnswer::Done { .. }));
        let _ = gate.tick(at(13), TickBudget::default());
        gate
    }

    fn reopen_folder_gate_with_kinds(
        folder: &std::path::Path,
        keys: &std::path::Path,
        embedder: Arc<dyn Embedder + Send + Sync>,
        ms: u64,
    ) -> Gate {
        let (decl, body) = custom_kinds_pack();
        let ks = Keystore::open(keys).expect("reopen keystore");
        let args = OpenArgs::new(StoreAt::Folder(folder.to_path_buf()), ks, at(ms))
            .compiled(vec![decl])
            .bodies(vec![body])
            .ports(Ports {
                embedder: Some(embedder.clone()),
                ..Ports::default()
            });
        let mut gate = Gate::open_existing(OpenRequest::from(args)).expect("reopen folder gate");
        let vault = gate.folded.vault.vault().expect("vault").0;
        let session_gen = Arc::new(Mutex::new(test_id(&format!("reopen-gen-{ms}"))));
        assert!(gate.bind_index_embedder(embedder, make_home_link(vault, session_gen)));
        gate
    }

    fn overwrite_row_same_moment(
        gate: &mut Gate,
        tag: &[u8],
        key: &RowKey,
        body_bytes: Vec<u8>,
        keep_exact_stamp: bool,
        ms: u64,
    ) {
        let owner = gate.first_person().expect("owner");
        let before = gate.store.snapshot().get(key).expect("row before");
        let new_stamp = if keep_exact_stamp {
            before.stamp
        } else {
            Stamp {
                basis: test_id(&format!(
                    "unit-same-moment-{}",
                    String::from_utf8_lossy(tag)
                )),
                ..before.stamp
            }
        };
        let rewritten = Row::new(before.kind.clone(), before.place, new_stamp, body_bytes);
        assert_eq!(rewritten.stamp.when, before.stamp.when);
        assert_ne!(rewritten.version(), before.version());
        let mut commit = CoreCommit::new(gate, Name::new("gate.test_model_index"), tag);
        commit.actor = Holder {
            kind: HolderKind::Person,
            id: owner.0,
        };
        commit.place = world();
        commit.arrived.push(Op::Put {
            key: key.clone(),
            row: rewritten,
        });
        land(gate, commit, at(ms)).expect("same-moment overwrite lands");
    }

    #[test]
    fn reowing_work_vector_after_prune_keeps_stale_entry_blocked_same_gate_and_reopen() {
        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir.path().join("vault");
        let keys = dir.path().join("keys");
        let embedder = SpyEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
        let mut gate = open_folder_gate_with_kinds(&folder, &keys, Some(embedder.clone()));
        let vault = gate.folded.vault.vault().expect("vault").0;
        let session_gen = Arc::new(Mutex::new(test_id("reowe-stale-gen")));
        assert!(gate.bind_index_embedder(embedder.clone(), make_home_link(vault, session_gen)));

        let key = write_record(
            &mut gate,
            "reowe-stale",
            "steady stale text",
            level::PRIVATE,
            20,
        );
        let encoded = encode_row_key(&key);
        let mut body = gate
            .store
            .snapshot()
            .get(&key)
            .and_then(|r| r.body::<RecordBody>())
            .expect("record body");
        body.source = Source::Observed;
        overwrite_row_same_moment(&mut gate, b"reowe-stale-ow", &key, bytes(&body), true, 20);

        let token1 = gate.store.markers(&WORK_VECTOR)[0].token;
        assert!(!gate.owes_work());
        let seq_before_prune = gate.seq();
        let r1 = gate.tick(at(25), TickBudget::default());
        assert!(r1.refused.is_empty());
        assert_eq!(r1.drained, 0);
        assert!(embedder.calls().is_empty());
        assert!(gate.feed_pruned_through() >= seq_before_prune);

        // Re-owe WORK_VECTOR on the SAME open Gate: assigns a brand-new marker.token!
        land_batch(
            &mut gate,
            b"reowe-new-token-1",
            Batch::new().owe(WORK_VECTOR, encoded.clone()),
            26,
        );
        let token2 = gate.store.markers(&WORK_VECTOR)[0].token;
        assert_ne!(
            token2, token1,
            "re-owing WORK_VECTOR must assign a new token"
        );
        assert!(
            !gate.owes_work(),
            "new marker.token must NOT bypass stale latch on the same open Gate"
        );
        let r2 = gate.tick(at(27), TickBudget::default());
        assert!(r2.refused.is_empty());
        assert_eq!(r2.drained, 0);
        assert!(embedder.calls().is_empty());
        assert_eq!(gate.store.markers(&WORK_VECTOR).len(), 1);
        drop(gate);

        // Reopen Gate and re-owe WORK_VECTOR again: must STILL remain Blocked.
        let mut reopened = reopen_folder_gate_with_kinds(&folder, &keys, embedder.clone(), 40);
        land_batch(
            &mut reopened,
            b"reowe-new-token-2",
            Batch::new().owe(WORK_VECTOR, encoded),
            41,
        );
        let token3 = reopened.store.markers(&WORK_VECTOR)[0].token;
        assert_ne!(token3, token2);
        assert!(
            !reopened.owes_work(),
            "new marker.token must NOT bypass durable witness after reopen"
        );
        let r3 = reopened.tick(at(42), TickBudget::default());
        assert!(r3.refused.is_empty());
        assert_eq!(r3.drained, 0);
        assert!(embedder.calls().is_empty());
        assert_eq!(reopened.store.markers(&WORK_VECTOR).len(), 1);
    }

    fn make_external_link(vault: Id, target: Id, generation: Arc<Mutex<Id>>) -> Link {
        let pin = Pin {
            name: PACK_HOME,
            version: Version::new(1, 0, 0),
            hash: ContentHash::of(b"external-body"),
        };
        let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(StubBody(pin.clone()));
        let transport = Transport::Runtime(Arc::new(StubPort));
        let session_transport = transport.clone();
        let kind = ChannelKind::External(target);
        Link {
            path: ModelPath {
                call: PortCall::new(crate::tables::ports::EMBEDDER, WORK_VECTOR)
                    .filled_by(PACK_HOME),
                entry: ENTRY_EMBED,
                pin,
                body,
                transport,
                outside: Vec::new(),
            },
            expected: kind,
            attest: Some(Arc::new(move || {
                Some(crate::host::model_channel::Session {
                    vault,
                    generation: *generation.lock().expect("gen lock"),
                    kind,
                    transport: session_transport.clone(),
                })
            })),
        }
    }

    fn set_model_routes(gate: &mut Gate, value: core_decls::setting::Value, tag: &[u8], ms: u64) {
        let call = CallId::of(&[b"set-model-routes", tag]);
        let presented = gate.present_signing_key(call, at(ms)).expect("owner key");
        let slot = core_decls::setting::SlotValue {
            key: model_routes::KEY_MODEL_ROUTES,
            place: core_setting::SettingPlace::Vault,
            value,
        };
        let input = ActInput {
            args: postcard::to_allocvec(&slot).expect("encode slot"),
            ..ActInput::default()
        }
        .encode();
        let ans = gate.call(
            CallReq {
                call,
                verb: crate::core_body::part_a::setting::SET,
                input,
                presented,
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            at(ms),
        );
        assert!(matches!(ans, CallAnswer::Done { .. }), "{ans:?}");
    }

    fn write_record_in(
        gate: &mut Gate,
        place: Place,
        tag: &str,
        text: &str,
        band: u8,
        written_from: Vec<RowKey>,
        ms: u64,
    ) -> RowKey {
        let owner = gate.first_person().expect("owner");
        let kind = gate
            .tables
            .kinds
            .get(&KIND_RECORD)
            .expect("record kind")
            .clone();
        let cx = WriteContext {
            writer: Writer {
                id: owner.0,
                class: WriterClass::Human,
            },
            at: Moment(ms),
        };
        let (rid, batch) = put_record(
            &gate.store.snapshot(),
            &kind,
            &cx,
            NewRecord {
                place,
                text: text.to_string(),
                fields: BTreeMap::new(),
                source: Source::UserStated,
                level: band,
                written_from,
                origin: tag.as_bytes().to_vec(),
                occurred: None,
            },
        )
        .expect("put_record");
        let mut commit =
            CoreCommit::new(gate, Name::new("gate.test_model_index"), tag.as_bytes()).batch(batch);
        commit.actor = Holder {
            kind: HolderKind::Person,
            id: owner.0,
        };
        commit.place = place;
        land(gate, commit, at(ms)).expect("core commit lands");
        record_key(rid)
    }

    #[test]
    fn external_embedder_enforces_scope_model_routes_blocks_sealed_and_gates_question_vector() {
        let embedder = SpyEmbedder::new(test_id("ext-space"), vec![1.0, 0.0]);
        let mut gate = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(10))
            .ports(Ports {
                embedder: Some(embedder.clone()),
                ..Ports::default()
            })
            .start(Start::OwnersKey)
            .first_person("Local Owner")
            .open()
            .expect("open gate");
        let _ = gate.tick(at(11), TickBudget::default());

        let vault = gate.folded.vault.vault().expect("vault").0;
        let target = model_routes::target(
            &WORK_VECTOR,
            &model_routes::Endpoint {
                provider: "remote",
                filler: "standin.embed",
                codec: "openai.embed",
                scheme: "https",
                host: "embed.example.test",
                port: 443,
                base_path: "/v1",
                account: None,
                custody: None,
                server: None,
            },
        );
        let other_target = test_id("other-target");
        let session_gen = Arc::new(Mutex::new(test_id("ext-gen-1")));
        assert!(gate.bind_index_embedder(
            embedder.clone(),
            make_external_link(vault, target, session_gen),
        ));
        assert_eq!(gate.bound_index_space(), Some(test_id("ext-space")));

        let permitted = Place::whole_world(test_id("permitted-world"));
        let unlisted = Place::whole_world(test_id("unlisted-world"));

        let k_perm_priv = write_record_in(
            &mut gate,
            permitted,
            "perm-priv",
            "permitted private row",
            level::PRIVATE,
            Vec::new(),
            20,
        );
        let k_perm_sens = write_record_in(
            &mut gate,
            permitted,
            "perm-sens",
            "permitted sensitive row",
            level::SENSITIVE,
            Vec::new(),
            21,
        );
        let k_perm_sealed = write_record_in(
            &mut gate,
            permitted,
            "perm-sealed",
            "permitted sealed row",
            level::SEALED,
            Vec::new(),
            22,
        );
        let k_derived_from_sealed = write_record_in(
            &mut gate,
            permitted,
            "derived-sealed",
            "private row derived from sealed",
            level::PRIVATE,
            vec![k_perm_sealed.clone()],
            23,
        );
        let k_unlisted = write_record_in(
            &mut gate,
            unlisted,
            "unlisted-priv",
            "unlisted world row",
            level::PRIVATE,
            Vec::new(),
            24,
        );

        // Empty scope.model_routes: zero rows embedded, zero questions embedded, no spin.
        assert!(!gate.has_bound_embedder_for(permitted));
        assert!(gate.question_vector(permitted, "blocked q1", 100).is_none());
        assert!(!gate.owes_work());
        let r0 = gate.tick(at(25), TickBudget::default());
        assert!(r0.refused.is_empty());
        assert!(embedder.calls().is_empty());

        // Wrong target_id in scope.model_routes: still admits nothing.
        let empty = core_decls::setting::Value::Map(BTreeMap::new());
        let (wrong_map, _) = model_routes::preview(
            &empty,
            &WORK_VECTOR,
            other_target,
            &[(permitted, None)],
            &[],
        )
        .expect("preview wrong target");
        set_model_routes(&mut gate, wrong_map, b"wrong-target", 26);
        assert!(!gate.has_bound_embedder_for(permitted));
        assert!(gate.question_vector(permitted, "blocked q2", 100).is_none());
        let _ = gate.tick(at(27), TickBudget::default());
        assert!(embedder.calls().is_empty());

        // Exact target_id admitting permitted at default PRIVATE floor.
        let (good_map, _) =
            model_routes::preview(&empty, &WORK_VECTOR, target, &[(permitted, None)], &[])
                .expect("preview good target");
        set_model_routes(&mut gate, good_map, b"good-target", 28);
        assert!(gate.has_bound_embedder_for(permitted));
        assert!(!gate.has_bound_embedder_for(unlisted));

        assert!(gate.owes_work());
        let r1 = gate.tick(at(29), TickBudget::default());
        assert!(r1.refused.is_empty());
        assert_eq!(embedder.calls(), vec!["permitted private row".to_string()]);
        assert!(!gate.owes_work(), "blocked rows must not spin");
        assert!(
            gate.store
                .snapshot()
                .get(&vector_key(&encode_row_key(&k_perm_priv)))
                .is_some()
        );
        for blocked in [
            &k_perm_sens,
            &k_perm_sealed,
            &k_derived_from_sealed,
            &k_unlisted,
        ] {
            assert!(
                gate.store
                    .snapshot()
                    .get(&vector_key(&encode_row_key(blocked)))
                    .is_none()
            );
        }

        // question_vector: permitted place embeds; unlisted place returns None with zero embedder calls.
        assert!(
            gate.question_vector(unlisted, "unlisted query", 100)
                .is_none()
        );
        assert_eq!(embedder.calls().len(), 1);
        let qv = gate
            .question_vector(permitted, "permitted query", 100)
            .expect("permitted question embeds");
        assert_eq!(qv.1, test_id("ext-space"));
        assert_eq!(
            embedder.calls(),
            vec![
                "permitted private row".to_string(),
                "permitted query".to_string()
            ]
        );

        // Even if scope.model_routes sets floor = SEALED, sealed rows (and lineage from sealed) NEVER leave.
        let (sealed_floor_map, _) = model_routes::preview(
            &empty,
            &WORK_VECTOR,
            target,
            &[(permitted, Some(level::SEALED))],
            &[],
        )
        .expect("preview sealed floor");
        set_model_routes(&mut gate, sealed_floor_map, b"sealed-floor", 30);
        let r2 = gate.tick(at(31), TickBudget::default());
        assert!(r2.refused.is_empty());
        assert_eq!(
            embedder.calls(),
            vec![
                "permitted private row".to_string(),
                "permitted query".to_string(),
                "permitted sensitive row".to_string()
            ]
        );
        assert!(
            gate.store
                .snapshot()
                .get(&vector_key(&encode_row_key(&k_perm_sealed)))
                .is_none()
        );
        assert!(
            gate.store
                .snapshot()
                .get(&vector_key(&encode_row_key(&k_derived_from_sealed)))
                .is_none()
        );
        assert!(!gate.owes_work());
    }
}
