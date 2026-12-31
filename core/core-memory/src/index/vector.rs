//! The vector index: the text a vector is made from, the vector, its fill from a marker after the
//! write, and an exact scan by cosine similarity.
//!
//! The fill keeps ST-3 by two guards: the Gate clears the marker with the token it took (a newer
//! write of the row owes the work again and so changes the token), and the fill's batch expects
//! the text entry to be exactly the version it read (a newer write, a removal or a kind that no
//! longer has a vector changes or deletes it). Either one alone refuses a vector made from text
//! the row no longer holds.
//!
//! The search asks the graph of the query's embedding space when the space has one, and scans
//! every vector of a small space ([`score`]).

use crate::stored::Body;
use super::vector_graph::{BEAM_SEARCH, GraphRead, Node};
use super::vector_rows::{SpaceGraph, node_gone, node_key};
use super::{IndexedRow, Narrowing, TABLE_TEXT, TABLE_VECTOR, decode_row_key, encode_row_key, words::scan_by_table};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::scope::{Axis, Place};
use core_rows::store::{Batch, Expectation, Expected, Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, btree_map::Entry};
use std::rc::Rc;

use super::vector_codec::{PreparedQuery, VectorRow, VectorRowRef};
use super::vector_index::{GraphView, VectorUpdate, partition_legacy_into};
use super::{Embedder, GraphVectorIndex, MrlFunnel, VectorEncoding, VectorIndex, read_vector_entry};

/// The purpose of a text's fingerprint: which text a vector was made from.
pub const PURPOSE_TEXT: Purpose = Purpose::new("memory.index.text");

/// The fingerprint of the text a vector is made from.
pub fn text_fingerprint(text: &str) -> Id {
    Id::of(PURPOSE_TEXT, &[text.as_bytes()])
}

// TRIAL[memory-index-4]: the index keeps a copy of the row's text for the fill after the write; an erase reaches it by the row key.
/// The text a vector is made from. The core cannot read a pack's row body, so the text the row
/// was indexed with is kept here until the fill (TRIAL[memory-index-4]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextEntry {
    pub of: IndexedRow,
    pub text: String,
    pub fingerprint: Id,
}

impl TextEntry {
    fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }
}

/// A decoded vector. Serializing this type still writes the untagged v1 layout.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VectorEntry {
    pub of: IndexedRow,
    pub vector: Vec<f32>,
    /// The fingerprint of the text it was made from.
    pub text: Id,
    /// The embedding space it was made in ([`Embedder::space`]).
    pub space: Id,
}

/// The purpose of an embedding space's id.
pub const PURPOSE_SPACE: Purpose = Purpose::new("memory.index.space");

/// The space of an embedder that names none.
pub fn unnamed_space() -> Id {
    Id::of(PURPOSE_SPACE, &[])
}

// PORTED FROM crates/oneiron/src/store/pending_embedding.rs @ fc850abbb26
/// The explicit move of a change of embedding space: the vector work is owed again for every row
/// that has a text entry. Each fill then replaces a vector made in another space
/// ([`vector_fill`]); a vector already in the embedder's space owes nothing and its marker is
/// cleared. The old engine's marker token held the space's epoch for the same end: a marker or a
/// vector of an older space is never taken as current.
pub fn owe_vectors_again(view: &dyn View) -> Batch {
    view.scan(&TABLE_TEXT, b"").into_iter().fold(Batch::new(), |batch, (key, _)| batch.owe(super::WORK_VECTOR, key))
}

/// How many rows with a text entry have no vector of `space` yet: what is left of the backfill
/// after a change of embedding space ([`owe_vectors_again`]). A question is embedded in the space
/// bound now, whatever is left: until this is 0 its vector misses the rows not yet filled, which
/// the words still find, and `memory.vector_status` says how many they are.
pub fn vectors_owed_in(view: &dyn View, space: Id) -> usize {
    rows_without_vector(view, space).len()
}

/// The rows with a text entry that have no vector of `space` yet, by their encoded keys. A row whose text is blank has
/// nothing to embed and is none of them.
pub fn rows_without_vector(view: &dyn View, space: Id) -> Vec<Vec<u8>> {
    let stands = |key: &[u8]| {
        GraphView::new(view, space)
            .get(&vector_key(key))
            .is_some_and(|row| {
                VectorRowRef::parse(&row.body).is_some_and(|have| have.space == space)
            })
    };
    let blank = |row: &Row| row.body::<TextEntry>().is_some_and(|entry| entry.is_blank());
    let texts = view.scan(&TABLE_TEXT, b"").into_iter();
    texts.filter(|(key, row)| !stands(key) && !blank(row)).map(|(key, _)| key).collect()
}

/// How many vectors of `space` stand: what a question of that space is compared with.
pub fn vectors_standing_in(view: &dyn View, space: Id) -> usize {
    let prefix = if has_partition(view, &[VECTOR_PARTITION_TAG]) {
        vector_space_prefix(&space)
    } else {
        Vec::new()
    };
    view.scan(&TABLE_VECTOR, &prefix).into_iter()
        .filter(|(_, row)| VectorRowRef::parse(&row.body).is_some_and(|have| have.space == space))
        .count()
}

/// The vector that stands of `row`, and the space it was made in, by the rule an entry of a search is admitted by. That
/// its reader is given the row itself is for the door that asks to see first: a vector is told of no other row.
pub(crate) fn vector_held(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    row: &RowKey,
) -> Option<(Vec<f32>, Id)> {
    let entry = VectorRow::read(&view.get(&vector_key(&encode_row_key(row)))?)?;
    let of_the_row = entry.of.row == *row && super::admitted_now(view, narrowing, &entry.of);
    of_the_row.then(|| (entry.vector.decode(), entry.space))
}

/// Join the upkeep for a travelling vector to its landing. Without the arriving
/// body, drop the old partitions and let the fill restore the active one.
pub fn vector_arrived(view: &dyn View, row: &[u8]) -> Batch {
    vector_arrived_body(view, row, None)
}

/// Read the directory before the landing. The first travelling partition
/// switches the whole vault to partition scans; a primary instead retires
/// the held graph nodes and only the partitions it no longer names.
pub fn vector_arrived_body(view: &dyn View, row: &[u8], arriving_body: Option<&[u8]>) -> Batch {
    if row.first() == Some(&VECTOR_PARTITION_TAG) {
        let mut batch = Batch::new();
        if !has_partition(view, &[VECTOR_PARTITION_TAG]) {
            partition_legacy_into(view, &mut batch, Some(row), false);
        }
        return batch;
    }
    let mut batch = Batch::new().owe(super::WORK_VECTOR, row.to_vec());
    let Some(held) = view.get(&vector_key(row)).as_ref().and_then(VectorRow::read) else {
        return batch;
    };
    let arriving_parts: Vec<(Id, Place)> = arriving_body
        .and_then(VectorRowRef::parse)
        .and_then(VectorRowRef::to_owned_row)
        .map(|arriving| arriving.partitions().collect())
        .unwrap_or_default();
    for (space, place) in held.partitions() {
        batch.wants.push(node_gone(&space, row));
        if !arriving_parts.contains(&(space, place)) {
            batch = batch.delete(vector_partition_key(&space, &place, row));
        }
    }
    batch
}

/// Node and marker upkeep when only the previous space is known. Without a
/// view this cannot retire old partitions or migrate legacy vectors.
pub fn vector_arrived_over(row: &[u8], held_space: Option<Id>) -> Batch {
    // A travelling search copy is not an independent owner or marker.
    if row.first() == Some(&VECTOR_PARTITION_TAG) {
        return Batch::new();
    }
    let mut batch = Batch::new().owe(super::WORK_VECTOR, row.to_vec());
    if let Some(space) = held_space {
        batch.wants.push(node_gone(&space, row));
    }
    batch
}

/// The key of a row's text entry.
pub fn text_key(row: &[u8]) -> RowKey {
    RowKey::new(TABLE_TEXT, row)
}

/// The key of a row's vector entry.
pub fn vector_key(row: &[u8]) -> RowKey {
    RowKey::new(TABLE_VECTOR, row)
}

/// Encoded row keys start with a nonempty table name, never this byte.
pub const VECTOR_PARTITION_TAG: u8 = 0x00;

pub fn vector_space_prefix(space: &Id) -> Vec<u8> {
    let mut key = vec![VECTOR_PARTITION_TAG];
    key.extend_from_slice(&space.to_stored());
    key
}

// Project first. The room and thread positions in this index are the
// relationship and facet axes. They may vary independently in a Place.
fn place_key(space: &Id, place: &Place, scan: bool) -> Vec<u8> {
    let mut key = vector_space_prefix(space);
    key.extend_from_slice(&place.world.to_stored());
    for axis in [place.project, place.relationship, place.facet] {
        match axis {
            Axis::Whole if scan => break,
            Axis::Whole => key.push(0),
            Axis::One(id) => {
                key.push(1);
                key.extend_from_slice(&id.to_stored());
            }
        }
    }
    key
}

/// Stop before the first wildcard: a narrower row can name any id there.
pub fn vector_place_scan_prefix(space: &Id, place: &Place) -> Vec<u8> {
    place_key(space, place, true)
}

pub fn vector_partition_key(space: &Id, place: &Place, encoded: &[u8]) -> RowKey {
    let mut key = place_key(space, place, false);
    key.extend_from_slice(encoded);
    RowKey::new(TABLE_VECTOR, key)
}

pub(super) fn owner_suffix(bytes: &[u8]) -> Option<&[u8]> {
    let Some(mut rest) = bytes.strip_prefix(&[VECTOR_PARTITION_TAG]) else {
        return Some(bytes);
    };
    let skip_id = |bytes: &mut &[u8]| {
        let (id, tail) = bytes.split_first_chunk::<33>()?;
        Id::from_stored(id)?;
        *bytes = tail;
        Some(())
    };
    skip_id(&mut rest)?; // space
    skip_id(&mut rest)?; // world
    for _ in 0..3 {
        let (tag, tail) = rest.split_first()?;
        rest = tail;
        match tag {
            0 => (),
            1 => skip_id(&mut rest)?,
            _ => return None,
        }
    }
    Some(rest)
}

/// What a vector fill came to.
// TRIAL[memory-index-6]: the fixed fill_vector's None means both "clear the marker" and "keep it"; this says which.
#[derive(Clone, Debug, PartialEq)]
pub enum VectorFill {
    /// The batch that writes the vector entry and links its node in the graph of its space (or
    /// only links the node of a vector that is already there). The Gate joins its clear of the marker.
    Filled(Batch),
    /// Nothing is owed: the row is gone, its kind no longer has a vector, the marker's key is not
    /// a row's, or the vector of this text is already there with its node. The Gate clears the marker.
    NothingOwed,
    /// The embedder gave no usable vector (empty, or not all finite). The Gate keeps the marker
    /// for a later `tick`; the word index and the graph walk answer meanwhile.
    NoAnswer,
}

/// Fills the vector of one row from its marker's key. Reads the row's text entry, asks the
/// embedder, and gives the batch that writes the vector entry with the text entry's place,
/// written moment and level.
pub fn vector_fill(view: &dyn View, marker_key: &[u8], embedder: &dyn Embedder) -> VectorFill {
    vector_fill_with_encoding(view, marker_key, embedder, VectorEncoding::default())
}

/// Choose the encoding of a new vector. An existing current vector keeps its encoding.
pub fn vector_fill_with_encoding(
    view: &dyn View,
    marker_key: &[u8],
    embedder: &dyn Embedder,
    encoding: VectorEncoding,
) -> VectorFill {
    fill_one(view, marker_key, embedder, encoding, false)
}

/// Fill this space without replacing a different primary space.
pub fn vector_fill_space(
    view: &dyn View,
    marker_key: &[u8],
    embedder: &dyn Embedder,
    encoding: VectorEncoding,
) -> VectorFill {
    fill_one(view, marker_key, embedder, encoding, true)
}

fn fill_one(
    view: &dyn View,
    marker_key: &[u8],
    embedder: &dyn Embedder,
    encoding: VectorEncoding,
    additive: bool,
) -> VectorFill {
    let Some(row) = decode_row_key(marker_key) else {
        return VectorFill::NothingOwed;
    };
    let encoded = encode_row_key(&row);
    let mode = if additive {
        FillMode::Add
    } else {
        FillMode::Primary
    };
    match plan_fill(view, &row, &encoded, embedder, mode) {
        FillPlan::NothingOwed => VectorFill::NothingOwed,
        FillPlan::NoAnswer => VectorFill::NoAnswer,
        FillPlan::Upsert(entry, guard) => {
            let index = GraphVectorIndex::new(view);
            let batch = if additive {
                index.upsert_space(entry, encoding)
            } else {
                index.upsert(entry, encoding)
            };
            VectorFill::Filled(batch.expect(guard.key, guard.is))
        }
        FillPlan::Relink(have, guard) => link_held(view, guard, have),
    }
}

/// Result of filling a batch of `WORK_VECTOR` markers into one Store commit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VectorFillBatch {
    /// Vector puts, shared graph updates, and per-row `TextEntry` version guards.
    pub batch: Batch,
    /// Resolved marker keys (`Filled` or `NothingOwed`): clear these with `batch`.
    pub cleared: Vec<Vec<u8>>,
    /// Marker keys with no usable embedding: keep these for a later tick.
    pub no_answer: Vec<Vec<u8>>,
}

/// Fill several markers, sharing the neighbour lists changed in each space.
pub fn vector_fill_batch(
    view: &dyn View,
    marker_keys: &[Vec<u8>],
    embedder: &dyn Embedder,
) -> VectorFillBatch {
    vector_fill_batch_with_encoding(view, marker_keys, embedder, VectorEncoding::default())
}

/// Choose the encoding for new vectors only. Relinks never rewrite a stored vector.
pub fn vector_fill_batch_with_encoding(
    view: &dyn View,
    marker_keys: &[Vec<u8>],
    embedder: &dyn Embedder,
    encoding: VectorEncoding,
) -> VectorFillBatch {
    let mut result = VectorFillBatch::default();
    let mut seen = BTreeMap::new();
    let mut updates = Vec::new();
    for marker in marker_keys {
        let Some(row) = decode_row_key(marker) else {
            result.cleared.push(marker.clone());
            continue;
        };
        let outcome = match seen.entry(row) {
            Entry::Occupied(slot) => *slot.get(),
            Entry::Vacant(slot) => {
                // Only the first occurrence of a row can ask the embedder or
                // expect the text row; repeats follow its recorded outcome.
                let encoded = encode_row_key(slot.key());
                let outcome = match plan_fill(view, slot.key(), &encoded, embedder, FillMode::Batch) {
                    FillPlan::NoAnswer => BatchOutcome::NoAnswer,
                    FillPlan::NothingOwed => BatchOutcome::Cleared,
                    FillPlan::Upsert(entry, guard) => {
                        updates.push((encoded, VectorUpdate::Upsert(entry)));
                        result.batch.expects.push(guard);
                        BatchOutcome::Cleared
                    }
                    FillPlan::Relink(have, guard) => {
                        updates.push((encoded, VectorUpdate::Relink(have)));
                        result.batch.expects.push(guard);
                        BatchOutcome::Cleared
                    }
                };
                *slot.insert(outcome)
            }
        };
        match outcome {
            BatchOutcome::Cleared => result.cleared.push(marker.clone()),
            BatchOutcome::NoAnswer => result.no_answer.push(marker.clone()),
        }
    }
    result.batch = GraphVectorIndex::new(view).link_many(updates, encoding, result.batch);
    result
}

#[derive(Clone, Copy)]
enum BatchOutcome {
    Cleared,
    NoAnswer,
}

enum FillMode {
    Primary,
    Add,
    Batch,
}

enum FillPlan {
    NothingOwed,
    NoAnswer,
    Upsert(VectorEntry, Expectation),
    Relink(VectorRow, Expectation),
}

fn plan_fill(
    view: &dyn View,
    row: &RowKey,
    encoded: &[u8],
    embedder: &dyn Embedder,
    mode: FillMode,
) -> FillPlan {
    let key = text_key(encoded);
    let Some(text_row) = view.get(&key) else {
        return FillPlan::NothingOwed;
    };
    let Some(text) = text_row.body::<TextEntry>() else {
        return FillPlan::NothingOwed;
    };
    let space = embedder.space();
    // Single fills historically relink even a held vector of blank text.
    // In a batch a blank marker is always resolved without work.
    let blank = text.is_blank();
    if text.of.row != *row || (blank && matches!(mode, FillMode::Batch)) {
        return FillPlan::NothingOwed;
    }
    let guard = || Expectation {
        key,
        is: Expected::Version(text_row.version()),
    };
    let resolver = GraphView::new(view, space);
    let source: &dyn View = match mode {
        FillMode::Add => &resolver,
        _ => view,
    };
    if let Some(have) = source
        .get(&vector_key(encoded))
        .as_ref()
        .and_then(VectorRow::read)
        && have.text == text.fingerprint
        && have.of == text.of
        && have.space == space
    {
        return if view.get(&node_key(&space, encoded)).is_some()
            && (view.get(&vector_partition_key(&space, &have.of.place, encoded)).is_some()
                || !has_partition(view, &[VECTOR_PARTITION_TAG]))
        {
            FillPlan::NothingOwed
        } else {
            FillPlan::Relink(have, guard())
        };
    }
    if blank {
        return FillPlan::NothingOwed;
    }
    let Some(vector) = embedder.embed(&text.text) else {
        return FillPlan::NoAnswer;
    };
    if vector.is_empty() || !vector.iter().all(|x| x.is_finite()) {
        return FillPlan::NoAnswer;
    }
    let entry = VectorEntry {
        of: text.of,
        vector,
        text: text.fingerprint,
        space,
    };
    FillPlan::Upsert(entry, guard())
}

/// A vector that arrived from another machine has no node here. Link it in
/// its own space without asking the embedder or rewriting the vector.
fn link_held(view: &dyn View, guard: Expectation, have: VectorRow) -> VectorFill {
    let encoding = have.vector.encoding();
    let batch = GraphVectorIndex::new(view).one(VectorUpdate::Relink(have), encoding);
    VectorFill::Filled(batch.expect(guard.key, guard.is))
}

/// [`vector_fill`] when the host has no embedder: links the node of a vector that is there for the
/// row's text, in the vector's own space (one that arrived from another machine), and asks nothing.
/// `NoAnswer` when a vector must be made: the marker stays for an embedder. A marker of a row that
/// is gone is `NothingOwed`, as in [`vector_fill`].
pub fn vector_relink(view: &dyn View, marker_key: &[u8]) -> VectorFill {
    let Some(row) = decode_row_key(marker_key) else {
        return VectorFill::NothingOwed;
    };
    let encoded = encode_row_key(&row);
    let key = text_key(&encoded);
    let Some(text_row) = view.get(&key) else {
        return VectorFill::NothingOwed;
    };
    let Some(text) = text_row.body::<TextEntry>() else {
        return VectorFill::NothingOwed;
    };
    match view
        .get(&vector_key(&encoded))
        .as_ref()
        .and_then(VectorRow::read)
    {
        Some(have) if have.text == text.fingerprint && have.of == text.of => {
            if view.get(&node_key(&have.space, &encoded)).is_some() {
                return VectorFill::NothingOwed;
            }
            let guard = Expectation {
                key,
                is: Expected::Version(text_row.version()),
            };
            link_held(view, guard, have)
        }
        _ => VectorFill::NoAnswer,
    }
}

/// From how many nodes on a space's graph is asked. Under it the scan answers: it is exact, and
/// faster. Set where the measurement puts the crossing (the notes, cw5-1; release build, vectors of
/// 64 numbers, the shipped sizes: 64 neighbours, search beam 128). The beam reads nearly the whole
/// space when it is small: 994 of 1,000 vectors, 1,859 of 2,000, 3,401 of 5,000, 4,580 of 10,000,
/// 5,540 of 20,000. Through the Store one search by the graph against one by the scan: 1,000
/// vectors 2.5 ms against 0.8 ms, 2,000 7.3 against 3.5, 4,000 6.1 against 3.8, 8,000 9.1 against
/// 8.9: even at 8,000, and the graph reads an ever smaller share above it. Longer vectors make every
/// read dearer for both paths alike, so the graph pays earlier with them; this is the bound from
/// the short ones.
pub const GRAPH_FROM: usize = 8_192;

/// The vector leg of the one search. It asks the graph of `space` when the space has one of
/// [`GRAPH_FROM`] nodes or more and the query asks for no more hits than a beam gives; otherwise
/// it scans every vector of the space. Nobody chooses the path but this rule. Behind a view the Gate
/// narrowed it scans: a node is given to no pack, so there is no graph to ask, and the look for one
/// read every node of the space, which no deadline cut. Held to places its caller names it scans too:
/// a beam is spent on the nearest of the whole space, and can end before it meets one inside them.
///
/// Past the act's deadline neither path reads a further vector ([`View::past_deadline`]): the scan
/// gives the nearest of those it read, the beam the nearest it met.
///
/// Either way a row's similarity is its own vector's cosine to `wanted`, where that is above zero,
/// and a vector of another embedding space is never compared (two models' numbers share no meaning,
/// whatever their length). The graph gives the nearest admitted vectors its beam reaches
/// ([`BEAM_SEARCH`](super::vector_graph::BEAM_SEARCH) of them at most); a row the words already
/// scored gets its own vector's similarity by a read of that one vector, so a row found by both
/// paths has the same score in both. What the graph may lose against the scan is a row found by
/// its vector alone that the beam did not reach (its stated recall; `NOTES.md`, cw3-1).
// CHOICE[T31]: under a beam a hidden row moves no score and no count, but the walk passes over it, so it can move which rows are reached.
pub(super) fn score(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    tables: &BTreeSet<Name>,
    wanted: &[f32],
    space: Id,
    limit: usize,
    funnel: Option<MrlFunnel>,
    scores: &mut BTreeMap<RowKey, f64>,
) {
    if let Some(funnel) = funnel.filter(|f| f.active(wanted.len())) {
        score_by_funnel(view, narrowing, tables, wanted, space, funnel, scores);
        return;
    }
    let graph_view = GraphView::new(view, space);
    let graph = SpaceGraph::new(&graph_view, space);
    let has_graph =
        || graph.nodes_up_to(GRAPH_FROM) >= GRAPH_FROM && graph.usable_entry().is_some();
    if limit <= BEAM_SEARCH && matches!(narrowing, Narrowing::Scope(_)) && has_graph() {
        score_by_graph(view, narrowing, tables, wanted, space, scores);
    } else if scores.is_empty() && limit < usize::MAX {
        score_by_scan_limit(view, narrowing, tables, wanted, space, Some(limit), scores);
    } else {
        score_by_scan(view, narrowing, tables, wanted, space, scores);
    }
}

/// The similarity of one admitted vector entry of `space` and `tables` to `prepared`; `None` when it
/// is not of them, not admitted, or not above zero.
fn similarity(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    tables: &BTreeSet<Name>,
    prepared: &PreparedQuery<'_>,
    space: Id,
    entry: &VectorEntry,
) -> Option<f64> {
    if !asked_of(tables, space, entry) || !super::admitted_now(view, narrowing, &entry.of) {
        return None;
    }
    cosine(prepared, entry)
}

/// Whether `entry` is of `space` and of one of `tables` (empty: of any).
fn asked_of(tables: &BTreeSet<Name>, space: Id, entry: &VectorEntry) -> bool {
    entry.space == space && (tables.is_empty() || tables.contains(&entry.of.row.table))
}

/// The cosine of `entry`'s vector and `prepared`; `None` where it is not above zero.
fn cosine(prepared: &PreparedQuery<'_>, entry: &VectorEntry) -> Option<f64> {
    Some(f64::from(prepared.cosine_f32(&entry.vector))).filter(|s| *s > 0.0)
}

impl super::JudgedEntry for VectorRow {
    fn of(&self) -> &IndexedRow {
        &self.of
    }
}

/// A projection has its own embedding space, named by its parent and both
/// widths. This lets a pack ask for a prefix shortlist over the ordinary Query
/// port without ever treating an accidental width mismatch as a prefix request.
pub fn mrl_prefix_space(space: Id, dimensions: usize, fast_dims: usize) -> Id {
    let dimensions = (dimensions as u64).to_le_bytes();
    let fast_dims = (fast_dims as u64).to_le_bytes();
    Id::of(PURPOSE_SPACE, &[b"mrl", &space.to_stored(), &dimensions, &fast_dims])
}

/// Both the partition tag and the space prefix are followed by a stored
/// Id. Its leading rule byte is below 0xff, so both range ends share the
/// whole prefix even on a View backed by prefix scans.
pub(super) fn has_partition(view: &dyn View, prefix: &[u8]) -> bool {
    let mut end = prefix.to_vec();
    end.push(u8::MAX);
    !view
        .scan_range(&TABLE_VECTOR, prefix, Some(&end), 1)
        .is_empty()
}

/// Sort the covering prefixes, not the places: even incomparable places may
/// share a prefix when an outer axis is Whole. Dropping descendants here makes
/// the ranges disjoint, so no per-hit seen set is needed.
fn covering_prefixes(space: &Id, places: &[Place]) -> Vec<Vec<u8>> {
    let mut prefixes: Vec<_> = places
        .iter()
        .map(|place| vector_place_scan_prefix(space, place))
        .collect();
    prefixes.sort_unstable();
    prefixes.dedup_by(|next, previous| next.starts_with(previous));
    prefixes
}

struct VectorScan<'a> {
    view: &'a dyn View,
    narrowing: Narrowing<'a>,
    tables: &'a BTreeSet<Name>,
    space: Id,
    projection: bool,
}

impl VectorScan<'_> {
    fn each(&self, mut visit: impl FnMut(VectorRowRef<'_>)) {
        let view = self.view;
        if view.past_deadline() {
            return;
        }
        let mut read = |row: Row| {
            if let Some(entry) = VectorRowRef::parse(&row.body)
                && (self.tables.is_empty() || self.tables.contains(&entry.of.row.table))
            {
                visit(entry);
            }
        };
        let prefix = vector_space_prefix(&self.space);
        // An inside scan's first row is already proof of the space. Probe
        // more broadly only on a miss: a View with the default scan_range
        // materializes the shared prefix even when its limit is one.
        if let Narrowing::Inside(places, _) = self.narrowing {
            let mut found = false;
            for range in covering_prefixes(&self.space, places) {
                if view.past_deadline()
                    || !view.scan_in_time(&TABLE_VECTOR, &range, &mut |row| {
                        found = true;
                        read(row);
                    })
                {
                    return;
                }
            }
            if found || view.past_deadline() || has_partition(view, &prefix) {
                return;
            }
        } else if has_partition(view, &prefix) {
            if !view.past_deadline() {
                view.scan_in_time(&TABLE_VECTOR, &prefix, &mut read);
            }
            return;
        }
        if !view.past_deadline() {
            let tag = [VECTOR_PARTITION_TAG];
            let partitioned = has_partition(view, &tag);
            if view.past_deadline() {
                return;
            }
            if !partitioned {
                scan_by_table(view, &TABLE_VECTOR, &[], self.tables, &mut read);
            } else if self.projection {
                // A projection id is a fingerprint, not a reversible parent id.
                view.scan_in_time(&TABLE_VECTOR, &tag, &mut read);
            }
        }
    }

    /// Batch the admission reads for scoped searches. Behind a narrowed view
    /// the caller uses `each` directly to score the borrowed bytes.
    fn scan_vectors(
        &self,
        matches: impl Fn(&VectorRowRef<'_>) -> bool,
        mut visit: impl FnMut(VectorRow),
    ) {
        let entries = |take: &mut dyn FnMut(VectorRow) -> bool| {
            self.each(|entry| {
                if matches(&entry)
                    && let Some(row) = entry.to_owned_row()
                {
                    take(row);
                }
            });
        };
        super::judge_entries(self.view, self.narrowing, entries, |entry, admitted| {
            if admitted {
                visit(entry);
            }
        });
    }
}

fn add_similarity(prepared: &PreparedQuery<'_>, entry: &VectorRow, scores: &mut BTreeMap<RowKey, f64>) {
    let sim = prepared.cosine_exact(entry.vector.encoding(), entry.vector.data());
    if sim > 0.0 {
        *scores.entry(entry.of.row.clone()).or_default() += f64::from(sim);
    }
}

/// Worst hit first in the bounded top-K heap; preserves `rank_hits`'s exact f32 score & row-key tie-break.
struct TopHit(f32, f64, RowKey);

impl Ord for TopHit {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.0.total_cmp(&self.0).then_with(|| self.2.cmp(&other.2))
    }
}

impl PartialOrd for TopHit {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for TopHit {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for TopHit {}

/// The exact scan. A query in an explicitly projected space compares only
/// prefixes. Its rank is shifted above zero: even an opposite or empty prefix
/// can be a positive hit after the caller rescores the full vector.
pub(super) fn score_by_scan(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    tables: &BTreeSet<Name>,
    wanted: &[f32],
    space: Id,
    scores: &mut BTreeMap<RowKey, f64>,
) {
    score_by_scan_limit(view, narrowing, tables, wanted, space, None, scores);
}

fn score_by_scan_limit(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    tables: &BTreeSet<Name>,
    wanted: &[f32],
    space: Id,
    bounded_limit: Option<usize>,
    scores: &mut BTreeMap<RowKey, f64>,
) {
    if bounded_limit == Some(0) {
        return;
    }
    let prepared = PreparedQuery::new(wanted);
    let prefix_cache: Cell<Option<(Id, usize, bool)>> = Cell::new(None);
    let matches_space = |entry_space: Id, dims: usize| -> bool {
        if entry_space == space {
            return true;
        }
        if wanted.is_empty() || dims <= wanted.len() {
            return false;
        }
        if let Some((cached_space, cached_dims, ok)) = prefix_cache.get()
            && cached_space == entry_space
            && cached_dims == dims
        {
            return ok;
        }
        let ok = mrl_prefix_space(entry_space, dims, wanted.len()) == space;
        prefix_cache.set(Some((entry_space, dims, ok)));
        ok
    };
    let mut top: BinaryHeap<TopHit> = bounded_limit
        .map(|l| BinaryHeap::with_capacity(l.min(1024)))
        .unwrap_or_default();
    let mut record = |row: RowKey, raw: f64| {
        if !(raw > 0.0 && raw.is_finite()) {
            return;
        }
        if let Some(limit) = bounded_limit {
            let cand = TopHit(raw as f32, raw, row);
            if top.len() < limit {
                top.push(cand);
            } else if let Some(mut worst) = top.peek_mut()
                && cand < *worst
            {
                *worst = cand;
            }
        } else {
            *scores.entry(row).or_default() += raw;
        }
    };
    let scan = VectorScan {
        view,
        narrowing,
        tables,
        space,
        projection: !wanted.is_empty(),
    };
    if !narrowing.reads_any() {
        scan.each(|entry| {
            if !matches_space(entry.space, entry.dimensions()) {
                return;
            }
            if !super::admitted_now(view, narrowing, &entry.of) {
                return;
            }
            let raw = if entry.space == space {
                f64::from(prepared.cosine_exact(entry.encoding, entry.data))
            } else {
                2.0 + f64::from(prepared.cosine_bytes(entry.encoding, entry.data))
            };
            record(entry.of.row, raw);
        });
    } else {
        let matches = |entry: &VectorRowRef<'_>| matches_space(entry.space, entry.dimensions());
        scan.scan_vectors(matches, |entry| {
            let raw = if entry.space == space {
                f64::from(prepared.cosine_exact(entry.vector.encoding(), entry.vector.data()))
            } else {
                2.0 + f64::from(prepared.cosine_bytes(entry.vector.encoding(), entry.vector.data()))
            };
            record(entry.of.row, raw);
        });
    }
    if bounded_limit.is_some() {
        for TopHit(_, raw, row) in top {
            *scores.entry(row).or_default() += raw;
        }
    }
}

/// Worst prefix first in the bounded heap; on equal scores keep the smaller row key.
struct Candidate(f32, VectorRow);

impl Ord for Candidate {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.0.total_cmp(&self.0).then_with(|| self.1.of.row.cmp(&other.1.of.row))
    }
}

impl PartialOrd for Candidate {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Candidate {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Candidate {}

fn score_by_funnel(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    tables: &BTreeSet<Name>,
    wanted: &[f32],
    space: Id,
    funnel: MrlFunnel,
    scores: &mut BTreeMap<RowKey, f64>,
) {
    let prepared_prefix = PreparedQuery::new(&wanted[..funnel.fast_dims]);
    let prepared_full = PreparedQuery::new(wanted);
    let mut shortlist: BinaryHeap<Candidate> =
        BinaryHeap::with_capacity(funnel.shortlist_k.min(1024));
    let scan = VectorScan {
        view,
        narrowing,
        tables,
        space,
        projection: false,
    };
    if !narrowing.reads_any() {
        scan.each(|entry| {
            if entry.space != space || entry.dimensions() != wanted.len() {
                return;
            }
            if !super::admitted_now(view, narrowing, &entry.of) {
                return;
            }
            let sim = prepared_prefix.cosine_bytes(entry.encoding, entry.data);
            if shortlist.len() < funnel.shortlist_k {
                if let Some(row) = entry.to_owned_row() {
                    shortlist.push(Candidate(sim, row));
                }
            } else if let Some(mut worst) = shortlist.peek_mut() {
                let better = sim
                    .total_cmp(&worst.0)
                    .then_with(|| worst.1.of.row.cmp(&entry.of.row))
                    .is_gt();
                if better && let Some(row) = entry.to_owned_row() {
                    *worst = Candidate(sim, row);
                }
            }
        });
    } else {
        let matches =
            |entry: &VectorRowRef<'_>| entry.space == space && entry.dimensions() == wanted.len();
        scan.scan_vectors(matches, |entry| {
            let sim = prepared_prefix.cosine_bytes(entry.vector.encoding(), entry.vector.data());
            let candidate = Candidate(sim, entry);
            if shortlist.len() < funnel.shortlist_k {
                shortlist.push(candidate);
            } else if let Some(mut worst) = shortlist.peek_mut()
                && candidate < *worst
            {
                *worst = candidate;
            }
        });
    }
    for Candidate(_, entry) in shortlist {
        add_similarity(&prepared_full, &entry, scores);
    }
}

/// The graph of a space as one search reads it: each vector entry the walk reaches is decoded once,
/// for the walk's distance, for the admission and for the score (the walk read it three times
/// before; the notes, cw5-1).
struct SearchedGraph<'v> {
    graph: SpaceGraph<'v>,
    view: &'v dyn View,
    space: Id,
    entries: RefCell<HashMap<Node, Option<Rc<VectorEntry>>>>,
}

impl SearchedGraph<'_> {
    /// The vector entry of `node` when it is of this space.
    fn vector_entry(&self, node: &[u8]) -> Option<Rc<VectorEntry>> {
        if let Some(entry) = self.entries.borrow().get(node) {
            return entry.clone();
        }
        let entry = self.view.get(&vector_key(node))
            .as_ref()
            .and_then(read_vector_entry)
            .filter(|e| e.space == self.space)
            .map(Rc::new);
        self.entries.borrow_mut().insert(node.to_vec(), entry.clone());
        entry
    }
}

impl GraphRead for SearchedGraph<'_> {
    /// Past the act's deadline a node leads nowhere: the beam ends with the nearest it met.
    fn neighbours(&self, node: &[u8]) -> Option<Vec<Node>> {
        (!self.view.past_deadline()).then(|| self.graph.neighbours(node)).flatten()
    }
    fn vector(&self, node: &[u8]) -> Option<Vec<f32>> {
        self.vector_entry(node).map(|entry| entry.vector.clone())
    }
    fn distance(&self, node: &[u8], prepared: &leaf_analyzer::distance::PreparedCosine) -> Option<f32> {
        self.vector_entry(node).map(|entry| prepared.distance(&entry.vector))
    }
    fn entry(&self) -> Option<Node> {
        self.graph.entry()
    }
    fn first_node_but(&self, node: &[u8]) -> Option<Node> {
        self.graph.first_node_but(node)
    }
}

/// The graph's path: the nearest admitted vectors the beam reaches, and the own vector of every row
/// the words scored.
pub(super) fn score_by_graph(view: &dyn View, narrowing: Narrowing<'_>, tables: &BTreeSet<Name>, wanted: &[f32], space: Id, scores: &mut BTreeMap<RowKey, f64>) {
    let prepared = PreparedQuery::new(wanted);
    let graph_view = GraphView::new(view, space);
    let graph = SearchedGraph {
        graph: SpaceGraph::new(&graph_view, space),
        view: &graph_view,
        space,
        entries: RefCell::new(HashMap::new()),
    };
    let mut admitted_scores: HashMap<Node, (RowKey, f64)> = HashMap::new();
    // The admission only says yes or no; the scores are taken from the nodes the beam gives, so a
    // node the beam let go of scores nothing. Cache the admitted score so `given` does not re-judge
    // admission or recompute cosine.
    let given = super::vector_graph::search(&graph, wanted, BEAM_SEARCH, &mut |node| {
        if let Some(entry) = graph.vector_entry(node)
            && let Some(sim) = similarity(view, narrowing, tables, &prepared, space, &entry)
        {
            admitted_scores.insert(node.to_vec(), (entry.of.row.clone(), sim));
            return true;
        }
        false
    });
    let mut near: BTreeMap<RowKey, f64> = BTreeMap::new();
    for (node, _) in given {
        if let Some((row, sim)) = admitted_scores.remove(&node) {
            near.insert(row, sim);
        } else if let Some(entry) = graph.vector_entry(&node)
            && let Some(sim) = similarity(view, narrowing, tables, &prepared, space, &entry)
        {
            near.insert(entry.of.row.clone(), sim);
        }
    }
    for row in scores.keys() {
        if near.contains_key(row) {
            continue;
        }
        if view.past_deadline() {
            break;
        }
        if let Some(entry) = graph.vector_entry(&encode_row_key(row))
            && let Some(sim) = similarity(view, narrowing, tables, &prepared, space, &entry)
        {
            near.insert(row.clone(), sim);
        }
    }
    for (row, similarity) in near {
        *scores.entry(row).or_default() += similarity;
    }
}
