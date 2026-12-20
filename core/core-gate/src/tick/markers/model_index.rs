//! Bound home embedder resolution and exact live source verification for `WORK_VECTOR`.
//!
//! `Ports::embedder` is a synchronous host port with no journal or remote admission: only the
//! installed embedder object bound via [`Gate::bind_index_embedder`] to a proved home
//! [`ModelChannel`] (`InProcess`, `Supervised`, or live `Paired` as `Yours` for this vault and
//! owner) may embed, and only after verifying the exact live index source revision and transitive
//! lineage (`NarrowedView::word_sources`) on the same stable snapshot.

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
    Embedder, TextEntry, VectorFill, WORK_VECTOR, decode_row_key, encode_row_key, text_key,
    vector_fill,
};
use core_memory::keys::{archive_key_of, entity_of_document_key, mark_key_of, row_of_side_key};
use core_memory::shapes::TABLE_DOCUMENT;
use core_memory::stored::Body;
use core_memory::{EntityId, TABLE_ENTITY, lineage_key};
use core_people::PersonId;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Expectation, Expected, Marker, Row, RowKey, View};
use core_store::Snapshot;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

struct ProvedHome {
    registry: Arc<Registry>,
    path: ModelPath,
    vault: Id,
    owner: PersonId,
    channel: ModelChannel,
    binding_gen: u64,
}

pub(super) struct BoundHomeReady {
    pub(super) embedder: Arc<dyn Embedder + Send + Sync>,
    owner: PersonId,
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

struct FeedRecency {
    last_key_seq: BTreeMap<RowKey, u64>,
    last_doc_seq_by_entity: BTreeMap<EntityId, u64>,
}

impl FeedRecency {
    fn of(gate: &Gate) -> Self {
        let mut last_key_seq: BTreeMap<RowKey, u64> = BTreeMap::new();
        let mut last_doc_seq_by_entity: BTreeMap<EntityId, u64> = BTreeMap::new();
        for entry in gate.store.feed_since(0) {
            last_key_seq
                .entry(entry.key.clone())
                .and_modify(|seq| *seq = (*seq).max(entry.seq))
                .or_insert(entry.seq);
            if entry.key.table == TABLE_DOCUMENT
                && let Some(entity) = entity_of_document_key(&entry.key)
            {
                last_doc_seq_by_entity
                    .entry(entity)
                    .and_modify(|seq| *seq = (*seq).max(entry.seq))
                    .or_insert(entry.seq);
            }
        }
        Self {
            last_key_seq,
            last_doc_seq_by_entity,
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
    /// installed object and `link` targets `(ports::EMBEDDER, WORK_VECTOR)`.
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
        self.index_embedder.binding = Some(BoundIndexEmbedder {
            embedder: Arc::downgrade(&embedder),
            registry: Arc::new(Registry::new(vec![link])),
            path,
            generation,
        });
        self.index_embedder.deferred_no_answer.clear();
        true
    }
}

/// Returns the installed embedder and live runtime session metadata when bound and currently
/// proving a home channel; clears deferred `NoAnswer` suppression when readiness drops.
pub(super) fn bound_home_embedder(gate: &mut Gate) -> Option<BoundHomeReady> {
    let Some(installed) = gate.ports.embedder.clone() else {
        gate.index_embedder.deferred_no_answer.clear();
        return None;
    };
    let Some(proved) = prove_home_channel(gate, &installed) else {
        gate.index_embedder.deferred_no_answer.clear();
        return None;
    };
    let owner = proved.owner;
    let binding_gen = proved.binding_gen;
    let Some(session_gen) = proved_runtime_session(gate, proved) else {
        gate.index_embedder.deferred_no_answer.clear();
        return None;
    };
    let space = installed.space();
    Some(BoundHomeReady {
        embedder: installed,
        owner,
        binding_gen,
        session_gen,
        space,
    })
}

/// Drops in-memory deferral and stale-witness entries whose markers are no longer pending.
pub(super) fn prune_marker_state(gate: &mut Gate, markers: &[Marker]) {
    let live: BTreeSet<&[u8]> = markers.iter().map(|m| m.key.as_slice()).collect();
    gate.index_embedder
        .deferred_no_answer
        .retain(|k, _| live.contains(k.as_slice()));
    gate.index_embedder
        .stale_witnesses
        .retain(|k, _| live.contains(k.as_slice()));
}

/// Latches feed-observed stale `WORK_VECTOR` markers into Gate-owned memory before `prune_feed`
/// drops feed history, so a stale marker never flips back to runnable after upkeep.
pub(crate) fn latch_stale_vector_markers(gate: &mut Gate) {
    let snap = gate.store.snapshot();
    let markers = snap.markers(&WORK_VECTOR);
    if markers.is_empty() {
        gate.index_embedder.stale_witnesses.clear();
        gate.index_embedder.deferred_no_answer.clear();
        return;
    }
    prune_marker_state(gate, &markers);
    let feed = FeedRecency::of(gate);
    for marker in &markers {
        let Some(row) = decode_row_key(&marker.key).filter(|r| encode_row_key(r) == marker.key)
        else {
            continue;
        };
        let text_row_key = text_key(&marker.key);
        let Some(text_row) = snap.get(&text_row_key) else {
            continue;
        };
        let Some(source_row) = snap.get(&row) else {
            continue;
        };
        if feed.moved_past_text(&snap, &row, &text_row_key)
            && let Some(revision) = snapshot_revision_witness(&snap, &row, &text_row, &source_row)
        {
            gate.index_embedder
                .stale_witnesses
                .insert(marker.key.clone(), StaleVectorWitness { revision });
        }
    }
}

/// True when `gate` has a proved home embedder and at least one runnable `WORK_VECTOR` marker.
pub(crate) fn has_runnable_vector_work(gate: &Gate, snap: &Snapshot) -> bool {
    let markers = snap.markers(&WORK_VECTOR);
    if markers.is_empty() {
        return false;
    }
    let Some(installed) = gate.ports.embedder.as_ref() else {
        return false;
    };
    let Some(proved) = prove_home_channel(gate, installed) else {
        return false;
    };
    let owner = proved.owner;
    let binding_gen = proved.binding_gen;
    let Some(session_gen) = proved_runtime_session(gate, proved) else {
        return false;
    };
    let space = installed.space();
    let feed = FeedRecency::of(gate);
    let times = Times {
        recording: Moment(0),
        authority: Moment(0),
    };
    markers.iter().any(
        |m| match resolve_live_source(gate, snap, m, owner, times, &feed) {
            IndexSourceState::NothingOwed => true,
            IndexSourceState::Blocked => false,
            IndexSourceState::Live(witness) => {
                !is_deferred_no_answer(gate, m, binding_gen, session_gen, space, &witness)
            }
        },
    )
}

/// True when `marker` is actionable (live and not deferred, or nothing-owed) under the current
/// snapshot of `gate`.
pub(super) fn marker_is_runnable(
    gate: &Gate,
    marker: &Marker,
    ready: &BoundHomeReady,
    times: Times,
) -> bool {
    let snap = gate.store.snapshot();
    let feed = FeedRecency::of(gate);
    match resolve_live_source(gate, &snap, marker, ready.owner, times, &feed) {
        IndexSourceState::NothingOwed => true,
        IndexSourceState::Blocked => false,
        IndexSourceState::Live(witness) => !is_deferred_no_answer(
            gate,
            marker,
            ready.binding_gen,
            ready.session_gen,
            ready.space,
            &witness,
        ),
    }
}

/// Drains one `WORK_VECTOR` marker only through the bound installed home embedder and exact live
/// source revision; returns `Ok(None)` without calling `embed` when unbound, remote, unattested,
/// stale, or deferred after `NoAnswer`.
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
    let Some(proved) = prove_home_channel(gate, &installed) else {
        return Ok(None);
    };
    let binding_gen = proved.binding_gen;
    let space = installed.space();
    let snap = gate.store.snapshot();
    let feed = FeedRecency::of(gate);
    let witness = match resolve_live_source(gate, &snap, marker, proved.owner, times, &feed) {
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
    let Some((session_gen, filled)) = proved
        .registry
        .with_channel(proved.channel, &facts, |transport, session_gen| {
            if !matches!(transport, Transport::Runtime(_)) {
                return None;
            }
            if is_deferred_no_answer(gate, marker, binding_gen, session_gen, space, &witness) {
                return None;
            }
            Some((
                session_gen,
                vector_fill(&snap, &marker.key, installed.as_ref()),
            ))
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
            gate.index_embedder.deferred_no_answer.insert(
                marker.key.clone(),
                DeferredVectorWork {
                    binding_gen,
                    session_gen,
                    space,
                    marker_token: marker.token,
                    text_version: witness.text_version,
                    source_version: witness.source_version,
                },
            );
            return Ok(None);
        }
    };
    let done = land(gate, commit, times)?;
    clear_marker_state(gate, &marker.key);
    Ok(Some(done))
}

fn clear_marker_state(gate: &mut Gate, marker_key: &[u8]) {
    gate.index_embedder.deferred_no_answer.remove(marker_key);
    gate.index_embedder.stale_witnesses.remove(marker_key);
}

fn is_deferred_no_answer(
    gate: &Gate,
    marker: &Marker,
    binding_gen: u64,
    session_gen: Id,
    space: Id,
    witness: &LiveWitness,
) -> bool {
    gate.index_embedder
        .deferred_no_answer
        .get(&marker.key)
        .is_some_and(|deferred| {
            deferred.binding_gen == binding_gen
                && deferred.session_gen == session_gen
                && deferred.space == space
                && deferred.marker_token == marker.token
                && deferred.text_version == witness.text_version
                && deferred.source_version == witness.source_version
        })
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

fn is_home_channel(kind: ChannelKind) -> bool {
    matches!(
        kind,
        ChannelKind::InProcess | ChannelKind::Supervised | ChannelKind::Paired(_)
    )
}

fn installed_binding(
    gate: &Gate,
    installed: &Arc<dyn Embedder + Send + Sync>,
) -> Option<(Arc<Registry>, ModelPath, u64)> {
    let entry = gate.index_embedder.binding.as_ref()?;
    let bound = entry.embedder.upgrade()?;
    std::ptr::addr_eq(Arc::as_ptr(&bound), Arc::as_ptr(installed))
        .then(|| (entry.registry.clone(), entry.path.clone(), entry.generation))
}

fn prove_home_channel(
    gate: &Gate,
    installed: &Arc<dyn Embedder + Send + Sync>,
) -> Option<ProvedHome> {
    let (registry, path, binding_gen) = installed_binding(gate, installed)?;
    let vault = gate.folded.vault.vault()?.0;
    let owner = live_vault_owner(gate)?;
    let facts = Facts {
        path: &path,
        vault,
        owner,
        machines: &gate.folded.machine,
    };
    let channel = registry.resolve(&facts)?;
    is_home_channel(channel.kind()).then_some(ProvedHome {
        registry,
        path,
        vault,
        owner,
        channel,
        binding_gen,
    })
}

fn proved_runtime_session(gate: &Gate, proved: ProvedHome) -> Option<Id> {
    let facts = Facts {
        path: &proved.path,
        vault: proved.vault,
        owner: proved.owner,
        machines: &gate.folded.machine,
    };
    proved
        .registry
        .with_channel(proved.channel, &facts, |transport, session_gen| {
            matches!(transport, Transport::Runtime(_)).then_some(session_gen)
        })
        .flatten()
}

fn resolve_live_source(
    gate: &Gate,
    snap: &Snapshot,
    marker: &Marker,
    owner: PersonId,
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
    if !home_route_admits_word_sources(gate, snap, &row, source_version, owner, times) {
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

fn home_route_admits_word_sources(
    gate: &Gate,
    snap: &Snapshot,
    row: &RowKey,
    witnessed_source_version: Id,
    owner: PersonId,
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
    let visible: Vec<_> = ws.shown.iter().map(|s| s.place).collect();
    let (route, _) = model_routes::read(
        snap,
        &gate.tables.keys,
        &WORK_VECTOR,
        Destination::Home,
        &visible,
    );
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
    use crate::tick::{TickBudget, markers::vector_one};
    use crate::types::{CallAnswer, CallId, CallReq, Ports};
    use core_base::fingerprint::Purpose;
    use core_base::register::Name;
    use core_decls::grant::{Holder, HolderKind};
    use core_memory::index::{
        Query, VectorEntry, WORK_INDEX_OWED, node_key, search_narrowed, unnamed_space, vector_key,
    };
    use core_memory::moves::{DocumentChange, edit_document};
    use core_memory::shapes::{
        ClaimBody, DocumentEdit, KIND_LINEAGE, KIND_RECORD, RecordBody, TABLE_CLAIM,
    };
    use core_memory::stored::{bytes, draft};
    use core_memory::{
        EntityBody, Lineage, NewClaim, NewRecord, SealCause, Source, Stake, WriteContext, Writer,
        WriterClass, claim_key, entity_id, entity_key, put_entity, put_record, record_key,
        state_claim,
    };
    use core_pack_api::{
        ActContext, ActInput, Answer, BodyForm, CompiledBody, ContentHash, CoreCalls, Declaration,
        HookOutcome, HookPoint, Pin, PortCall, Version,
    };
    use core_rows::scope::{Place, Window, level};
    use core_rows::store::{DocumentForm, Indexed, KindDecl, Op, Shape, Stamp};
    use core_secret::Keystore;
    use std::sync::{Mutex, Weak};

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

    struct DualAdapter {
        space: Id,
        vec: Vec<f32>,
        calls: Mutex<Vec<String>>,
    }

    impl DualAdapter {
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

    impl Embedder for DualAdapter {
        fn embed(&self, text: &str) -> Option<Vec<f32>> {
            self.calls
                .lock()
                .expect("calls lock")
                .push(text.to_string());
            Some(self.vec.clone())
        }

        fn space(&self) -> Id {
            self.space
        }
    }

    impl crate::host::model_channel::ModelPort for DualAdapter {
        fn accept(&self, _generation: Id, bytes: &[u8]) -> Option<Vec<u8>> {
            Some(bytes.to_vec())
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
            },
        )
        .expect("put_record");
        land_batch(gate, tag.as_bytes(), batch, ms);
        record_key(rid)
    }

    #[test]
    fn stale_text_revision_and_sealed_lineage_block_embed_without_spin() {
        let embedder = SpyEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
        let mut gate = bound_gate(embedder.clone());
        let key = write_record(
            &mut gate,
            "stale-rec",
            "old private text",
            level::PRIVATE,
            20,
        );
        let encoded = encode_row_key(&key);

        // Overwrite the live record body without updating TABLE_TEXT: TextEntry is now stale.
        let mut body = gate
            .store
            .snapshot()
            .get(&key)
            .and_then(|r| r.body::<RecordBody>())
            .expect("record body");
        body.text = "newer live text".to_string();
        let stale_batch = Batch::new().put(draft(key.clone(), KIND_RECORD, world(), &body));
        land_batch(&mut gate, b"overwrite-record", stale_batch, 21);

        assert!(!gate.owes_work(), "stale text revision must not spin");
        let report = gate.tick(at(22), TickBudget::default());
        assert!(report.refused.is_empty());
        assert!(!report.more);
        assert_ne!(report.next_wake, Some(Moment(22)));
        assert!(
            embedder.calls().is_empty(),
            "stale text must never reach embed"
        );
        assert_eq!(
            gate.store.markers(&WORK_VECTOR).len(),
            1,
            "marker kept pending"
        );

        // Ordinary word search remains intact over the existing word index.
        let hits = search_narrowed(
            &gate.store.snapshot(),
            &Query {
                words: Some("private".to_string()),
                limit: 8,
                ..Query::default()
            },
        );
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].row, key);

        // Sealed lineage (`SourceErased`) on a fresh record also blocks embed without spin.
        let key2 = write_record(
            &mut gate,
            "sealed-rec",
            "sealed secret text",
            level::RESTRICTED,
            30,
        );
        let lin_key = lineage_key(&key2);
        let lin = Lineage {
            sealed: Some(SealCause::SourceErased),
            ..Lineage::default()
        };
        let seal_batch = Batch::new().put(draft(lin_key, KIND_LINEAGE, world(), &lin));
        land_batch(&mut gate, b"seal-lineage", seal_batch, 31);
        assert!(!gate.owes_work(), "sealed lineage must not spin");
        let report = gate.tick(at(32), TickBudget::default());
        assert!(report.refused.is_empty());
        assert!(
            embedder.calls().is_empty(),
            "sealed lineage must never reach embed"
        );
        assert!(gate.store.snapshot().get(&vector_key(&encoded)).is_none());
    }

    #[test]
    fn cache_identity_space_switch_and_uninstalled_embedder_check() {
        let space_a = test_id("space-a");
        let emb_a = SpyEmbedder::new(space_a, vec![1.0, 0.0]);
        let mut gate = bound_gate(emb_a.clone());
        let key = write_record(
            &mut gate,
            "cache-rec",
            "exact live text",
            level::PRIVATE,
            40,
        );
        let encoded = encode_row_key(&key);

        // Calling vector_one directly with an uninstalled embedder object must not embed.
        let marker = gate.store.markers(&WORK_VECTOR).remove(0);
        let impostor = SpyEmbedder::new(space_a, vec![0.0, 1.0]);
        assert!(
            vector_one(&mut gate, &marker, impostor.as_ref(), at(41))
                .expect("ok none")
                .is_none()
        );
        assert!(impostor.calls().is_empty());

        // Normal tick embeds once in space_a and links node_key(&space_a, &encoded).
        let report = gate.tick(at(42), TickBudget::default());
        assert!(report.refused.is_empty());
        assert_eq!(emb_a.calls(), vec!["exact live text".to_string()]);
        let snap = gate.store.snapshot();
        let entry = snap
            .get(&vector_key(&encoded))
            .and_then(|r| r.body::<VectorEntry>())
            .expect("vector entry");
        assert_eq!(entry.space, space_a);
        assert!(snap.get(&node_key(&space_a, &encoded)).is_some());

        // Re-owing WORK_VECTOR in the same space reuses cache with zero extra embed calls.
        land_batch(
            &mut gate,
            b"reowe-same",
            Batch::new().owe(WORK_VECTOR, encoded.clone()),
            43,
        );
        let report = gate.tick(at(44), TickBudget::default());
        assert!(report.refused.is_empty());
        assert_eq!(emb_a.calls().len(), 1, "cache hit must not re-call embed");
        assert!(gate.store.markers(&WORK_VECTOR).is_empty());
    }

    #[test]
    fn same_moment_non_text_rewrites_block_record_claim_and_entity() {
        let embedder = SpyEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
        let mut gate = bound_gate(embedder.clone());
        let owner = gate.first_person().expect("owner");

        let overwrite_same_moment =
            |gate: &mut Gate, tag: &[u8], key: &RowKey, body_bytes: Vec<u8>, ms: u64| {
                let before = gate.store.snapshot().get(key).expect("source row before");
                let new_stamp = Stamp {
                    basis: test_id(&format!(
                        "same-moment-basis-{}",
                        String::from_utf8_lossy(tag)
                    )),
                    ..before.stamp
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
                let after = gate.store.snapshot().get(key).expect("source row after");
                assert_eq!(after.stamp.when, before.stamp.when);
                assert_ne!(after.version(), before.version());
            };

        // 1. Record rewritten at the SAME Moment with a different non-text field.
        let rec_key = write_record(
            &mut gate,
            "same-moment-rec",
            "unchanged record words",
            level::PRIVATE,
            50,
        );
        let mut rec_body = gate
            .store
            .snapshot()
            .get(&rec_key)
            .and_then(|r| r.body::<RecordBody>())
            .expect("record body");
        rec_body.source = Source::Observed;
        rec_body
            .fields
            .insert("meta".to_string(), "rev-2".to_string());
        overwrite_same_moment(
            &mut gate,
            b"rec-same-moment-nontext",
            &rec_key,
            bytes(&rec_body),
            50,
        );

        // 2. Claim rewritten at the SAME Moment with a different non-text field.
        let subject = entity_id(&KIND_VEC_ENTITY, b"claim-subject");
        let ent_kind = gate
            .tables
            .kinds
            .get(&KIND_VEC_ENTITY)
            .expect("entity kind")
            .clone();
        let claim_kind = gate
            .tables
            .kinds
            .get(&KIND_VEC_CLAIM)
            .expect("claim kind")
            .clone();
        let cx60 = WriteContext {
            writer: Writer {
                id: owner.0,
                class: WriterClass::Human,
            },
            at: Moment(60),
        };
        let mut subject_body = EntityBody::new(KIND_VEC_ENTITY, "subject label");
        subject_body.level = level::PRIVATE;
        let subject_batch = put_entity(
            &gate.store.snapshot(),
            &ent_kind,
            &cx60,
            subject,
            world(),
            &subject_body,
            &[],
        )
        .expect("put subject");
        land_batch(&mut gate, b"put-subject", subject_batch, 60);
        // Drain subject vector so only the rewritten claim and entity remain under test.
        let report = gate.tick(at(61), TickBudget::default());
        assert!(report.refused.is_empty());
        assert_eq!(embedder.calls(), vec!["subject label".to_string()]);

        let cx70 = WriteContext {
            writer: Writer {
                id: owner.0,
                class: WriterClass::Human,
            },
            at: Moment(70),
        };
        let (cid, claim_batch) = state_claim(
            &gate.store.snapshot(),
            &claim_kind,
            &cx70,
            NewClaim {
                subject,
                predicate: Name::new("standin.pred"),
                value: "unchanged claim words".to_string(),
                holds: Window::ALWAYS,
                place: world(),
                source: Source::UserStated,
                stake: Stake::Ordinary,
                level: level::PRIVATE,
                written_from: Vec::new(),
                origin: b"claim-1".to_vec(),
            },
        )
        .expect("state_claim");
        land_batch(&mut gate, b"put-claim", claim_batch, 70);
        let ckey = claim_key(subject, cid);
        let mut cbody = gate
            .store
            .snapshot()
            .get(&ckey)
            .and_then(|r| r.body::<ClaimBody>())
            .expect("claim body");
        cbody.source = Source::Observed;
        overwrite_same_moment(
            &mut gate,
            b"claim-same-moment-nontext",
            &ckey,
            bytes(&cbody),
            70,
        );

        // 3. Entity rewritten at the SAME Moment renaming a field key (identical live text).
        let eid = entity_id(&KIND_VEC_ENTITY, b"nontext-entity");
        let ekey = entity_key(eid);
        let cx80 = WriteContext {
            writer: Writer {
                id: owner.0,
                class: WriterClass::Human,
            },
            at: Moment(80),
        };
        let mut ebody = EntityBody::new(KIND_VEC_ENTITY, "entity title").with("k1", "same val");
        ebody.level = level::PRIVATE;
        let ebatch = put_entity(
            &gate.store.snapshot(),
            &ent_kind,
            &cx80,
            eid,
            world(),
            &ebody,
            &[],
        )
        .expect("put_entity");
        land_batch(&mut gate, b"put-nontext-entity", ebatch, 80);
        let mut ebody2 = EntityBody::new(KIND_VEC_ENTITY, "entity title").with("k2", "same val");
        ebody2.level = level::PRIVATE;
        overwrite_same_moment(
            &mut gate,
            b"entity-same-moment-nontext",
            &ekey,
            bytes(&ebody2),
            80,
        );

        // All three stale entries must be blocked without spin and keep their markers pending.
        assert!(
            !gate.owes_work(),
            "same-Moment non-text rewrites must not spin"
        );
        let report = gate.tick(at(85), TickBudget::default());
        assert!(report.refused.is_empty());
        assert!(!report.more);
        assert_ne!(report.next_wake, Some(Moment(85)));
        assert_eq!(
            embedder.calls().len(),
            1,
            "none of the same-Moment stale record/claim/entity entries may reach embed"
        );
        assert_eq!(gate.store.markers(&WORK_VECTOR).len(), 3);
        assert!(!gate.owes_work(), "stays non-runnable after tick/prune");
    }

    #[test]
    fn forged_same_stamp_overwrite_stays_blocked_across_prune_feed() {
        let embedder = SpyEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
        let mut gate = bound_gate(embedder.clone());
        let owner = gate.first_person().expect("owner");
        let key = write_record(
            &mut gate,
            "same-stamp-rec",
            "identical text bytes",
            level::PRIVATE,
            50,
        );
        let old_row = gate.store.snapshot().get(&key).expect("row");
        let mut body = old_row.body::<RecordBody>().expect("record body");
        body.source = Source::Observed;
        let forged = Row::new(
            old_row.kind.clone(),
            old_row.place,
            old_row.stamp,
            bytes(&body),
        );
        assert_ne!(forged.version(), old_row.version());
        let mut commit =
            CoreCommit::new(&gate, Name::new("gate.test_model_index"), b"forged-stamp");
        commit.actor = Holder {
            kind: HolderKind::Person,
            id: owner.0,
        };
        commit.place = world();
        commit.arrived.push(Op::Put {
            key: key.clone(),
            row: forged,
        });
        land(&mut gate, commit, at(50)).expect("forged put lands");

        assert!(!gate.owes_work(), "forged same-stamp overwrite is blocked");
        let r1 = gate.tick(at(51), TickBudget::default());
        assert!(r1.refused.is_empty());
        assert_ne!(r1.next_wake, Some(Moment(51)));
        assert!(embedder.calls().is_empty());

        // Even after tick 1 ran store_upkeep/prune_feed, tick 2 and owes_work stay blocked.
        assert!(!gate.owes_work(), "must remain blocked after prune_feed");
        let r2 = gate.tick(at(52), TickBudget::default());
        assert!(r2.refused.is_empty());
        assert!(embedder.calls().is_empty());
        assert_eq!(gate.store.markers(&WORK_VECTOR).len(), 1);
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

    #[test]
    fn gate_drop_releases_shared_embedder_and_runtime_arc() {
        let adapter = DualAdapter::new(unnamed_space(), vec![1.0, 0.0]);
        let weak: Weak<DualAdapter> = Arc::downgrade(&adapter);
        {
            let mut gate = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(10))
                .ports(Ports {
                    embedder: Some(adapter.clone()),
                    ..Ports::default()
                })
                .start(Start::OwnersKey)
                .first_person("Local Owner")
                .open()
                .expect("open gate");
            let _ = gate.tick(at(11), TickBudget::default());
            let vault = gate.folded.vault.vault().expect("vault").0;
            let pin = Pin {
                name: PACK_HOME,
                version: Version::new(1, 0, 0),
                hash: ContentHash::of(b"dual-home-body"),
            };
            let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(StubBody(pin.clone()));
            let transport = Transport::Runtime(adapter.clone());
            let session_transport = transport.clone();
            let generation = test_id("dual-gen");
            let link = Link {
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
                        generation,
                        kind: ChannelKind::InProcess,
                        transport: session_transport.clone(),
                    })
                })),
            };
            assert!(gate.bind_index_embedder(adapter.clone(), link));
            let _ = write_record(
                &mut gate,
                "dual-rec",
                "shared arc embed",
                level::PRIVATE,
                20,
            );
            let report = gate.tick(at(21), TickBudget::default());
            assert!(report.refused.is_empty());
            assert_eq!(adapter.calls(), vec!["shared arc embed".to_string()]);
            drop(adapter);
            assert!(
                weak.strong_count() > 0,
                "Gate keeps the shared adapter alive while open"
            );
        }
        assert_eq!(
            weak.strong_count(),
            0,
            "dropping Gate must release shared Embedder + ModelPort Arc completely"
        );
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

    fn pair_yours_peer(primary: &mut Gate, ms: u64) -> MachineId {
        let owner = primary.first_person().expect("owner");
        let mut peer = OpenArgs::new(StoreAt::InMemory, Keystore::in_memory(), at(ms))
            .start(Start::Joining)
            .open()
            .expect("joining peer");
        let call = CallId::of(&[b"unit-show-link", &ms.to_le_bytes()]);
        let presented = primary.present_signing_key(call, at(ms)).expect("key");
        let args = crate::core_body::part_b::machine::ShowLinkArgs {
            reach: core_grant::Reach::Vault,
            answer: Some(core_machine::pairing::LinkAnswer {
                owner,
                class: core_machine::MachineClass::Yours,
            }),
            temporary: None,
        };
        let input = ActInput {
            args: postcard::to_allocvec(&args).expect("encode show_link"),
            ..ActInput::default()
        }
        .encode();
        let offer: core_machine::pairing::ChallengeBoundPin = match primary.call(
            CallReq {
                call,
                verb: crate::core_body::part_b::machine::SHOW_LINK,
                input,
                presented,
                for_whom: None,
                place: core_vault::log::log_place(),
            },
            at(ms),
        ) {
            CallAnswer::Done { output, .. } => postcard::from_bytes(&output).expect("decode offer"),
            other => panic!("show_link failed: {other:?}"),
        };
        let answer = peer
            .answer_pairing(&offer, at(ms + 1))
            .expect("peer answers pairing");
        let redeem_call = CallId::of(&[b"unit-redeem", &ms.to_le_bytes()]);
        let redeem_pres = primary
            .present_signing_key(redeem_call, at(ms + 2))
            .expect("key");
        let redeem_input = ActInput {
            args: postcard::to_allocvec(&answer).expect("encode answer"),
            ..ActInput::default()
        }
        .encode();
        assert!(matches!(
            primary.call(
                CallReq {
                    call: redeem_call,
                    verb: crate::core_body::part_b::machine::REDEEM,
                    input: redeem_input,
                    presented: redeem_pres,
                    for_whom: None,
                    place: core_vault::log::log_place(),
                },
                at(ms + 2),
            ),
            CallAnswer::Done { .. }
        ));
        MachineId(peer.machine())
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
    fn durable_witness_blocks_all_four_paths_and_custom_table_across_prune_and_reopen() {
        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir.path().join("vault");
        let keys = dir.path().join("keys");
        // Keep embedder absent while setting up pending stale entries so WORK_VECTOR stays pending.
        let mut gate = open_folder_gate_with_kinds(&folder, &keys, None);
        let owner = gate.first_person().expect("owner");
        let peer = pair_yours_peer(&mut gate, 15);
        let ent_kind = gate
            .tables
            .kinds
            .get(&KIND_VEC_ENTITY)
            .expect("entity kind")
            .clone();

        // Path 4 (deferred index_one via WORK_INDEX_OWED) + same-Moment non-text rewrite.
        let p4_key = write_record(
            &mut gate,
            "p4-stale",
            "path four steady text",
            level::PRIVATE,
            20,
        );
        let rm_snap = gate.store.snapshot();
        let mut rm = core_memory::index::Upkeep::new(&rm_snap);
        rm.remove(&p4_key);
        let rm_batch = rm.finish().owe(WORK_INDEX_OWED, encode_row_key(&p4_key));
        land_batch(&mut gate, b"p4-reowe-index", rm_batch, 20);
        let r = gate.tick(at(20), TickBudget::default());
        assert!(r.refused.is_empty());
        assert!(
            gate.store
                .markers(&WORK_VECTOR)
                .iter()
                .any(|m| m.key == encode_row_key(&p4_key)),
            "index_one rebuilt TABLE_TEXT and owed WORK_VECTOR"
        );
        let mut p4_body = gate
            .store
            .snapshot()
            .get(&p4_key)
            .and_then(|r| r.body::<RecordBody>())
            .expect("p4 record body");
        p4_body.source = Source::Observed;
        p4_body.fields.insert("rev".to_string(), "2".to_string());
        overwrite_row_same_moment(
            &mut gate,
            b"p4-overwrite",
            &p4_key,
            bytes(&p4_body),
            false,
            20,
        );

        // Path 2 (entity edit_document) + same-Moment entity_row rewrite AND doc_row rewrite.
        let cx24 = WriteContext {
            writer: Writer {
                id: owner.0,
                class: WriterClass::Human,
            },
            at: Moment(24),
        };
        let cx25 = WriteContext {
            writer: Writer {
                id: owner.0,
                class: WriterClass::Human,
            },
            at: Moment(25),
        };
        // 2a: entity_row non-text rewrite at Moment(25).
        let e2a = entity_id(&KIND_VEC_ENTITY, b"p2-entity-rewrite");
        let e2a_key = entity_key(e2a);
        let mut e2a_body = EntityBody::new(KIND_VEC_ENTITY, "path two entity").with("a", "val");
        e2a_body.level = level::PRIVATE;
        let b = put_entity(
            &gate.store.snapshot(),
            &ent_kind,
            &cx24,
            e2a,
            world(),
            &e2a_body,
            &[],
        )
        .expect("put e2a");
        land_batch(&mut gate, b"put-e2a", b, 24);
        let b = edit_document(
            &gate.store.snapshot(),
            &ent_kind,
            &cx25,
            e2a,
            DocumentChange {
                offset: 0,
                remove: 0,
                insert: "doc words a".to_string(),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("edit e2a");
        land_batch(&mut gate, b"edit-e2a", b, 25);
        let mut e2a_body2 = EntityBody::new(KIND_VEC_ENTITY, "path two entity").with("b", "val");
        e2a_body2.level = level::PRIVATE;
        overwrite_row_same_moment(
            &mut gate,
            b"p2a-ent-ow",
            &e2a_key,
            bytes(&e2a_body2),
            false,
            25,
        );

        // 2b: doc_row non-text rewrite at Moment(25).
        let e2b = entity_id(&KIND_VEC_ENTITY, b"p2-doc-rewrite");
        let e2b_key = entity_key(e2b);
        let mut e2b_body = EntityBody::new(KIND_VEC_ENTITY, "path two doc");
        e2b_body.level = level::PRIVATE;
        let b = put_entity(
            &gate.store.snapshot(),
            &ent_kind,
            &cx24,
            e2b,
            world(),
            &e2b_body,
            &[],
        )
        .expect("put e2b");
        land_batch(&mut gate, b"put-e2b", b, 24);
        let b = edit_document(
            &gate.store.snapshot(),
            &ent_kind,
            &cx25,
            e2b,
            DocumentChange {
                offset: 0,
                remove: 0,
                insert: "doc words b".to_string(),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("edit e2b");
        land_batch(&mut gate, b"edit-e2b", b, 25);
        let (doc2b_key, doc2b_row) = entity_all_document_rows(&gate.store.snapshot(), e2b)
            .into_iter()
            .next()
            .expect("e2b doc row");
        let mut doc2b = doc2b_row.body::<DocumentEdit>().expect("doc edit");
        doc2b.source = Source::Observed;
        overwrite_row_same_moment(
            &mut gate,
            b"p2b-doc-ow",
            &doc2b_key,
            bytes(&doc2b),
            false,
            25,
        );

        // Path 1 (put_entity) + same-Moment doc_row non-text rewrite.
        let e1 = entity_id(&KIND_VEC_ENTITY, b"p1-put-entity-doc-ow");
        let e1_key = entity_key(e1);
        let mut e1_body = EntityBody::new(KIND_VEC_ENTITY, "path one entity");
        e1_body.level = level::PRIVATE;
        let b = put_entity(
            &gate.store.snapshot(),
            &ent_kind,
            &cx24,
            e1,
            world(),
            &e1_body,
            &[],
        )
        .expect("put e1");
        land_batch(&mut gate, b"put-e1-init", b, 24);
        let b = edit_document(
            &gate.store.snapshot(),
            &ent_kind,
            &cx25,
            e1,
            DocumentChange {
                offset: 0,
                remove: 0,
                insert: "doc words c".to_string(),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("edit e1");
        land_batch(&mut gate, b"edit-e1", b, 25);
        // Re-write entity via Path 1 at Moment(25) so TABLE_TEXT carries Path 1 stamp.
        let mut e1_body2 = EntityBody::new(KIND_VEC_ENTITY, "path one entity updated");
        e1_body2.level = level::PRIVATE;
        let b = put_entity(
            &gate.store.snapshot(),
            &ent_kind,
            &cx25,
            e1,
            world(),
            &e1_body2,
            &[],
        )
        .expect("put e1 again");
        land_batch(&mut gate, b"put-e1-path1", b, 25);
        let (doc1_key, doc1_row) = entity_all_document_rows(&gate.store.snapshot(), e1)
            .into_iter()
            .next()
            .expect("e1 doc row");
        let mut doc1 = doc1_row.body::<DocumentEdit>().expect("e1 doc edit");
        doc1.source = Source::Observed;
        overwrite_row_same_moment(&mut gate, b"p1-doc-ow", &doc1_key, bytes(&doc1), false, 25);

        // Path 3 (Gate::receive / ReceiptEnd::Received): peer v1 -> peer v2 same-Moment overwrite.
        let p3_rid = core_rows::memory::RecordId(test_id("p3-peer-rec"));
        let p3_key = record_key(p3_rid);
        let p3_body_v1 = RecordBody {
            writer: Writer {
                id: owner.0,
                class: WriterClass::Human,
            },
            text: "peer steady words".to_string(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PRIVATE,
        };
        let p3_row_v1 = Row::new(
            KIND_RECORD,
            world(),
            Stamp {
                who: owner.0,
                when: Moment(26),
                basis: test_id("peer-basis-v1"),
                machine: peer.0,
            },
            bytes(&p3_body_v1),
        );
        let unit_v1 =
            core_replica::encode(&core_replica::Unit::Row(core_replica::CarriedRow::new(
                p3_key.clone(),
                p3_row_v1.clone(),
                core_replica::MergeRule::LaterStamp,
                Vec::new(),
            )));
        let recv = gate.receive(peer, vec![unit_v1], at(26));
        assert!(recv.refused.is_empty());
        assert_eq!(recv.taken, 1);
        let mut p3_body_v2 = p3_body_v1;
        p3_body_v2.source = Source::Observed;
        p3_body_v2
            .fields
            .insert("peer_rev".to_string(), "2".to_string());
        overwrite_row_same_moment(
            &mut gate,
            b"p3-peer-ow-v2",
            &p3_key,
            bytes(&p3_body_v2),
            false,
            26,
        );

        // Non-record/claim/entity table (`else` branch):
        // (a) Path 1 write followed by forged same-stamp rewrite, and
        // (b) Path 4 / unverified mismatched-stamp TABLE_TEXT.
        let custom_key = RowKey::new(TABLE_VEC_CUSTOM, b"custom-row-1".to_vec());
        let custom_encoded = encode_row_key(&custom_key);
        let custom_snap = gate.store.snapshot();
        let mut custom_ix = core_memory::index::Upkeep::new(&custom_snap);
        let mut custom_doc = core_memory::index::IndexDoc::new(
            custom_key.clone(),
            world(),
            Moment(27),
            level::PRIVATE,
        );
        custom_doc.text = Some("custom table text".to_string());
        custom_ix.index(
            &custom_doc,
            &Indexed {
                words: false,
                vector: true,
                graph: false,
            },
        );
        let custom_batch = Batch::new()
            .put(draft(
                custom_key.clone(),
                KIND_VEC_CUSTOM,
                world(),
                &"custom-payload-v1".to_string(),
            ))
            .and(custom_ix.finish());
        land_batch(&mut gate, b"custom-path1", custom_batch, 27);
        overwrite_row_same_moment(
            &mut gate,
            b"custom-forged-same-stamp",
            &custom_key,
            bytes(&"custom-payload-v2".to_string()),
            true,
            27,
        );

        let custom2_key = RowKey::new(TABLE_VEC_CUSTOM, b"custom-row-2".to_vec());
        land_batch(
            &mut gate,
            b"custom2-source",
            Batch::new().put(draft(
                custom2_key.clone(),
                KIND_VEC_CUSTOM,
                world(),
                &"custom2-v1".to_string(),
            )),
            27,
        );
        let custom2_snap = gate.store.snapshot();
        let mut custom2_ix = core_memory::index::Upkeep::new(&custom2_snap);
        let mut custom2_doc = core_memory::index::IndexDoc::new(
            custom2_key.clone(),
            world(),
            Moment(27),
            level::PRIVATE,
        );
        custom2_doc.text = Some("forged mismatched custom text".to_string());
        custom2_ix.index(
            &custom2_doc,
            &Indexed {
                words: false,
                vector: true,
                graph: false,
            },
        );
        let mut c2_commit = CoreCommit::new(&gate, WORK_INDEX_OWED, &encode_row_key(&custom2_key))
            .batch(custom2_ix.finish());
        c2_commit.actor = Holder {
            kind: HolderKind::Person,
            id: owner.0,
        };
        c2_commit.place = world();
        land(&mut gate, c2_commit, at(28)).expect("custom2 path4 commit");

        let expected_keys = [
            encode_row_key(&p4_key),
            encode_row_key(&e2a_key),
            encode_row_key(&e2b_key),
            encode_row_key(&e1_key),
            encode_row_key(&p3_key),
            custom_encoded,
            encode_row_key(&custom2_key),
        ];
        assert_eq!(gate.store.markers(&WORK_VECTOR).len(), expected_keys.len());

        // Run store_upkeep / prune_feed and drop Gate completely (no RAM witnesses remain).
        let seq_before_prune = gate.seq();
        let prune_tick = gate.tick(at(30), TickBudget::default());
        assert!(prune_tick.refused.is_empty());
        assert!(
            gate.feed_pruned_through() >= seq_before_prune,
            "prune_feed must have trimmed feed through all writes"
        );
        drop(gate);

        // Reopen with bound home embedder: ALL 7 stale entries must FAIL CLOSED (Blocked).
        let embedder = SpyEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
        let mut reopened = reopen_folder_gate_with_kinds(&folder, &keys, embedder.clone(), 40);
        assert!(
            !reopened.owes_work(),
            "all stale entries across Paths 1/2/3/4 and custom table must fail closed after prune + reopen"
        );
        let blocked = reopened.tick(at(41), TickBudget::default());
        assert!(blocked.refused.is_empty());
        assert!(!blocked.more);
        assert_eq!(blocked.drained, 0);
        assert!(
            embedder.calls().is_empty(),
            "zero embed calls on stale entries"
        );
        assert_eq!(
            reopened.store.markers(&WORK_VECTOR).len(),
            expected_keys.len(),
            "all stale WORK_VECTOR markers must remain pending"
        );
    }

    #[test]
    fn legitimate_paths_one_through_four_drain_after_prune_and_reopen() {
        let dir = tempfile::tempdir().expect("tempdir");
        let folder = dir.path().join("vault");
        let keys = dir.path().join("keys");
        let mut gate = open_folder_gate_with_kinds(&folder, &keys, None);
        let owner = gate.first_person().expect("owner");
        let peer = pair_yours_peer(&mut gate, 15);
        let ent_kind = gate
            .tables
            .kinds
            .get(&KIND_VEC_ENTITY)
            .expect("entity kind")
            .clone();

        // Path 1: direct write.
        let _p1 = write_record(&mut gate, "legit-p1", "legit path one", level::PRIVATE, 20);

        // Path 2: entity + edit_document.
        let e2 = entity_id(&KIND_VEC_ENTITY, b"legit-p2-entity");
        let cx21 = WriteContext {
            writer: Writer {
                id: owner.0,
                class: WriterClass::Human,
            },
            at: Moment(21),
        };
        let cx22 = WriteContext {
            writer: Writer {
                id: owner.0,
                class: WriterClass::Human,
            },
            at: Moment(22),
        };
        let mut e2_body = EntityBody::new(KIND_VEC_ENTITY, "legit entity");
        e2_body.level = level::PRIVATE;
        let b = put_entity(
            &gate.store.snapshot(),
            &ent_kind,
            &cx21,
            e2,
            world(),
            &e2_body,
            &[],
        )
        .expect("put e2");
        land_batch(&mut gate, b"legit-put-e2", b, 21);
        let b = edit_document(
            &gate.store.snapshot(),
            &ent_kind,
            &cx22,
            e2,
            DocumentChange {
                offset: 0,
                remove: 0,
                insert: "legit doc text".to_string(),
                source: Source::UserStated,
                written_from: Vec::new(),
            },
        )
        .expect("edit e2");
        land_batch(&mut gate, b"legit-edit-e2", b, 22);

        // Path 3: Gate::receive peer record.
        let p3_key = record_key(core_rows::memory::RecordId(test_id("legit-p3-rec")));
        let p3_body = RecordBody {
            writer: Writer {
                id: owner.0,
                class: WriterClass::Human,
            },
            text: "legit path three peer".to_string(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PRIVATE,
        };
        let p3_row = Row::new(
            KIND_RECORD,
            world(),
            Stamp {
                who: owner.0,
                when: Moment(23),
                basis: test_id("legit-peer-basis"),
                machine: peer.0,
            },
            bytes(&p3_body),
        );
        let unit = core_replica::encode(&core_replica::Unit::Row(core_replica::CarriedRow::new(
            p3_key.clone(),
            p3_row,
            core_replica::MergeRule::LaterStamp,
            Vec::new(),
        )));
        let recv = gate.receive(peer, vec![unit], at(23));
        assert!(recv.refused.is_empty());
        assert_eq!(recv.taken, 1);

        // Path 4: deferred index_one rebuild via WORK_INDEX_OWED.
        let p4_key = write_record(&mut gate, "legit-p4", "legit path four", level::PRIVATE, 24);
        let rm_snap = gate.store.snapshot();
        let mut rm = core_memory::index::Upkeep::new(&rm_snap);
        rm.remove(&p4_key);
        let rm_batch = rm.finish().owe(WORK_INDEX_OWED, encode_row_key(&p4_key));
        land_batch(&mut gate, b"legit-p4-reowe", rm_batch, 25);
        let r = gate.tick(at(26), TickBudget::default());
        assert!(r.refused.is_empty());
        assert_eq!(gate.store.markers(&WORK_VECTOR).len(), 4);

        // Prune feed past retention and reopen Gate.
        let past_retention = 8 * 24 * 60 * 60 * 1000;
        let seq_before_prune = gate.seq();
        let prune = gate.tick(at(30 + past_retention), TickBudget::default());
        assert!(prune.refused.is_empty());
        assert!(gate.feed_pruned_through() >= seq_before_prune);
        drop(gate);

        let embedder = SpyEmbedder::new(unnamed_space(), vec![1.0, 0.0]);
        let mut reopened =
            reopen_folder_gate_with_kinds(&folder, &keys, embedder.clone(), 40 + past_retention);
        assert!(
            reopened.owes_work(),
            "legitimate Paths 1/2/3/4 must remain runnable after prune_feed + reopen"
        );
        let drained = reopened.tick(at(41 + past_retention), TickBudget::default());
        assert!(drained.refused.is_empty());
        assert_eq!(drained.drained, 4);
        assert!(reopened.store.markers(&WORK_VECTOR).is_empty());
        assert!(!reopened.owes_work());
        let mut seen = embedder.calls();
        seen.sort();
        assert_eq!(
            seen,
            vec![
                "legit entity legit doc text".to_string(),
                "legit path four".to_string(),
                "legit path one".to_string(),
                "legit path three peer".to_string(),
            ]
        );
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
}
