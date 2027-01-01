//! The index kernels of Memory: the word index, the vector index, the graph walk, their upkeep,
//! their erase, and one plain search over them (DESIGN.md 3.5, "The indexes stay with Memory;
//! ranking is a pack"; his question S1-Q2, answer A built).
//!
//! Index entries are rows of the Store, in tables under `memory.index`, written in the same
//! commit as the row they index (the word index, the graph) or filled after it from a marker
//! committed with the write (vectors). So an erase reaches every index entry on a machine that
//! has no body of any pack (DESIGN.md 4.1; ME-8).
//!
//! FIXED INTERFACE between the builder of Memory's rows and the builder of this module
//! (keep the names and the signatures): [`IndexDoc`], [`entries_for`], [`remove_entries`],
//! [`Query`], [`Hit`], [`search`], [`graph_walk`], [`Embedder`], [`WORK_VECTOR`], [`fill_vector`].
//!
//! Beside it, since the second pass the documented ways (see `crates/memory/NOTES.md`, "Second pass"):
//! - [`Upkeep`], the one builder of index changes that the fixed functions are made from. Every
//!   move of Memory builds one `Upkeep` per batch, for every row the batch indexes or removes (the
//!   shared word counts are read once and carried through; TRIAL[memory-index-1]).
//! - [`vector_fill`], which says whether the Gate clears the marker (`Filled`, `NothingOwed`) or
//!   keeps it (`NoAnswer`); [`fill_vector`] stays as it was (TRIAL[memory-index-6]).
//! - [`IndexDoc::sources`]: the marks of a derived row's sources. Every entry carries them in
//!   [`IndexedRow`], so [`search`] and [`graph_walk`] drop an entry by the same rule as the scoped
//!   read (Scope's reader rule, through `crate::lineage`) before any count, score or cut.
//!
//! How the entries are laid out (every key starts so that a prefix scan reaches what a step needs):
//! - [`TABLE_ROW`], keyed by the indexed row's key: the per-row list of what was indexed for it.
//!   An erase starts here, from the row key alone.
//! - [`TABLE_POSTING`]: one posting per (term, row), keyed by the term's fingerprint, then the row.
//! - [`TABLE_DOCUMENT`]: one word document per row, keyed by its count partition, then the row.
//! - [`TABLE_COUNT`]: declared, and empty since the fourth pass: a partition's counts (a table of
//!   indexed rows, a place, a level and the marks of the rows' sources, [`partition_key_of`]) are
//!   summed at read time from its word documents ([`counts_in`]), one per row (gate-j7c-1).
//! - [`TABLE_EDGE`]: two entries per edge of a row (outward and inward), keyed by the node first.
//! - [`TABLE_TEXT`] and [`TABLE_VECTOR`], keyed by the row's key: the text a vector is made from,
//!   and its primary vector. A second key per space files the vector under its place.

pub mod graph;
mod doc_head;
mod impact;
pub use impact::{sights_reach, walk_words, whole_sight, word_corpus_stats};
mod order;
pub mod physics_embed;
mod upkeep;
mod vector;
mod vector_codec;
mod vector_index;
pub mod vector_graph;
mod vector_rows;
mod words;

#[cfg(test)]
mod tests;

pub use doc_head::{DocumentHeadSummary, TABLE_DOC_HEAD, doc_head_key, document_head_owner};
pub use graph::{
    EdgeEntry, RESTART, ScanEdges, WALK_DEGREE_CAP, WALK_PRUNE_EPS, WALK_STEPS_MAX, WalkDirection,
    WalkEdgeFilter, WalkOptions, edge_key,
};
pub use order::{ORDER_BUILT, ORDER_FACET_FIELD, ORDER_TAGS_FIELD, OrderEntries, facet_of_row_kind, facet_of_tag, facet_of_writer, facets_of, file_held_by_writer, keep_no_order, TABLE_ORDER, TABLE_ORDER_ROW, newest_rows, order_built_key, order_kept, order_owed, order_prefix, newest_entries};
pub use physics_embed::{
    BuiltInPhysicsEmbedder, EmbedQueryOutput, FWHT_DIM, PHYSICS_EMBED_DEFAULT_DIM,
    PHYSICS_EMBED_SPACE_NAME, PartitionedPhysicsIndex, PhysicsEmbedder, PhysicsRowMeta,
    PhysicsViewerSight, ScopePartitionKey, encode_raw_spinor, fwht_inplace, physics_embed_space,
};
pub use upkeep::{RowEntries, Upkeep};
pub use vector_rows::{NodeEntry, node_key};
pub use vector::{GRAPH_FROM, PURPOSE_SPACE, PURPOSE_TEXT, TextEntry, VectorEntry, VectorFill, owe_vectors_again, text_fingerprint, text_key, unnamed_space, vector_arrived, vector_arrived_over, vector_fill, vector_key, vector_relink, vectors_owed_in};
pub use vector::{
    VectorFillBatch, mrl_prefix_space, rows_without_vector, vector_fill_batch,
    VECTOR_PARTITION_TAG, vector_arrived_body, vector_fill_batch_with_encoding, vector_fill_space,
    vector_fill_with_encoding, vector_partition_key, vector_place_scan_prefix, vector_space_prefix,
    vectors_standing_in,
};
pub use vector_codec::{
    StoredVector, VectorEncoding, decode_vector_entry_bytes, read_vector_entry, vector_entry_owner,
};
pub use vector_index::{GraphVectorIndex, MrlFunnel, VectorIndex};
pub(crate) use vector::vector_held;
pub use words::{
    BM25_B, BM25_K1, ByChannel, CHANNELS, ChannelRule, PURPOSE_SOURCES, PURPOSE_TERM, Posting, WordCount, WordDocument, channel_terms,
    document_key, partition_key, partition_key_of, posting_key, sources_id, term_id, tokenise, counts_in,
};

use crate::stored::Body;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::scope::{Moment, Place};
use core_scope::ScopeValue;
use core_rows::store::kinds::{KindDecl, OverLive, Shape};
use core_rows::store::{Batch, Indexed, ReaderRule, RowKey, View};
use crate::lineage::{Held, SourceMark, canonical_marks, lineage_held, proved, reader_admits};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub use core_rows::memory::{Hit, Query};

/// The marker of vector work owed: its key is the encoded [`RowKey`] of the indexed row
/// ([`encode_row_key`]).
pub const WORK_VECTOR: Name = Name::new("memory.index.vector");

/// The marker of index entries owed for a row that is already stored: its key is the encoded
/// [`RowKey`] of the row. Written by `crate::restore`; the Gate drains it at `tick` with
/// `crate::index_arrived`, which also drains Replica's markers of the same form.
pub const WORK_INDEX_OWED: Name = Name::new("memory.index.owed");

/// The prefix of every index table. A row of a table under it is never indexed itself.
pub const INDEX_PREFIX: Name = Name::new("memory.index");
/// The per-row list of what was indexed for one row (kind of the same name).
pub const TABLE_ROW: Name = Name::new("memory.index.row");
/// Postings of the word index.
pub const TABLE_POSTING: Name = core_rows::words::TABLE_POSTING;
/// One word document per row: its length, for the corpus of a narrowed search.
pub const TABLE_DOCUMENT: Name = core_rows::words::TABLE_DOCUMENT;
/// The table that held one shared count row per partition until the third pass; declared, never
/// written since the fourth (a stored name keeps its spelling).
pub const TABLE_COUNT: Name = Name::new("memory.index.words.count");
/// Edges of the graph, two entries per edge.
pub const TABLE_EDGE: Name = Name::new("memory.index.graph.edge");
/// The text a vector is made from, kept until the fill and for a later one.
pub const TABLE_TEXT: Name = Name::new("memory.index.vector.text");
/// The vectors.
pub const TABLE_VECTOR: Name = Name::new("memory.index.vector.entry");

/// The nodes of the vector graph: one per vector, keyed by its embedding space, then its row.
pub const TABLE_VECTOR_NODE: Name = Name::new("memory.index.vector.node");

/// Every index table. Each is also the name of the one kind of row it holds.
pub const INDEX_TABLES: &[Name] = &[
    TABLE_ROW,
    TABLE_POSTING,
    TABLE_DOCUMENT,
    TABLE_COUNT,
    TABLE_EDGE,
    TABLE_TEXT,
    TABLE_VECTOR,
    TABLE_VECTOR_NODE,
    TABLE_ORDER,
    TABLE_ORDER_ROW,
    TABLE_DOC_HEAD,
];

/// The purposes this module declares (the Gate's `open` checks them against every other).
pub const INDEX_PURPOSES: &[Purpose] = &[PURPOSE_TERM, PURPOSE_TEXT, PURPOSE_SOURCES, PURPOSE_SPACE];

/// The kinds of the index tables, one per table, named as the table.
///
/// Every index row but the vector is made again on each machine from the rows that machine holds,
/// in the commit that writes them (the Gate's `receive`: "markers for the indexes"), so it stays
/// on one machine: a shared count cannot be merged from two machines. A vector travels, so that a
/// thin machine whose embedder is in the cloud has it (DESIGN.md 3.5, ARCH-0035
/// `#stored-vs-rebuilt`). No index row is taken from a saved image: what a restore keeps of the
/// indexed rows differs by their kind, so the entries are made again from the rows it kept.
pub fn index_kinds() -> Vec<KindDecl> {
    const MADE_ON_EACH_MACHINE: &str = "an index entry is made again on each machine from the rows it holds; a shared count cannot be merged from two machines";
    INDEX_TABLES
        .iter()
        .map(|table| {
            let mut kind = KindDecl::new(table.clone(), table.clone(), Shape::Table);
            if table != &TABLE_VECTOR {
                kind = kind.stays_on_one_machine(MADE_ON_EACH_MACHINE);
            }
            kind.over_live = OverLive::NotImaged;
            kind
        })
        .collect()
}

/// What the indexes are told about one row when it is written.
#[derive(Clone, Debug, PartialEq)]
pub struct IndexDoc {
    /// The row that is indexed.
    pub row: RowKey,
    pub place: Place,
    /// When the row was written (for a reader's time window): the moment of its stamp.
    pub written: Moment,
    /// The row's sensitivity level.
    pub level: u8,
    /// The text to index, if the kind indexes words or a vector.
    pub text: Option<String>,
    /// Edges of the graph this row adds: `(from, to, weight)`.
    pub edges: Vec<(Id, Id, f32)>,
    /// The marks of every source of the words indexed, as the lineage holds them (place, written
    /// moment, level; `Unknown` admits no one). Empty for ground truth. Added in the second pass:
    /// a struct literal outside this crate adds `sources: Vec::new()`, or uses [`IndexDoc::new`].
    pub sources: Vec<SourceMark>,
    /// Row hole-list-index: when its text was last edited (`None`: at `written`), for the order by newest version.
    pub edited: Option<Moment>,
    /// Row hole-list-index: the order's facets of an entity beside the facet of every row ([`facets_of`]).
    pub facets: Vec<String>,
}

impl IndexDoc {
    /// A row with no text, no edges and no sources; set the fields that apply after.
    pub fn new(row: RowKey, place: Place, written: Moment, level: u8) -> IndexDoc {
        IndexDoc { row, place, written, level, text: None, edges: Vec::new(), sources: Vec::new(), edited: None, facets: Vec::new() }
    }
}

/// What every index entry carries of the row it indexes, so that a search narrows without reading
/// the row itself: its key, its place, when it was written, its level, and its sources' marks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct IndexedRow {
    pub row: RowKey,
    pub place: Place,
    pub written: Moment,
    pub level: u8,
    /// The marks of the row's sources, sorted, each once.
    pub sources: Vec<SourceMark>,
}

impl IndexedRow {
    pub fn of(doc: &IndexDoc) -> IndexedRow {
        IndexedRow {
            row: doc.row.clone(),
            place: doc.place,
            written: doc.written,
            level: doc.level,
            sources: canonical_marks(doc.sources.iter().copied()),
        }
    }
    /// True when the reader may see the indexed row: by the row's own place, moment and level, and
    /// by every source: the reader rule, asked as the scoped read asks it (seam 7).
    pub fn admitted(&self, scope: &ScopeValue) -> bool {
        reader_admits(scope, self.place, self.written, self.level, proved(&self.sources))
    }
}

/// The stored form of a row key inside index keys and in a vector marker's key: the table's
/// name, a zero byte, the key. A name holds no zero byte, so the table is a prefix of its rows.
pub fn encode_row_key(row: &RowKey) -> Vec<u8> {
    let mut out = table_prefix(&row.table);
    out.extend_from_slice(&row.key);
    out
}

/// The row key from its encoded form, including the owner suffix of a travelling
/// vector partition. Arrival must judge both keys by the same erase mark.
pub fn decode_row_key(bytes: &[u8]) -> Option<RowKey> {
    let bytes = vector::owner_suffix(bytes)?;
    let zero = bytes.iter().position(|b| *b == 0)?;
    let table = Name::parse(std::str::from_utf8(&bytes[..zero]).ok()?).ok()?;
    Some(RowKey::new(table, &bytes[zero + 1..]))
}

/// The prefix of every encoded row key of `table`.
pub fn table_prefix(table: &Name) -> Vec<u8> {
    let mut out = table.as_str().as_bytes().to_vec();
    out.push(0);
    out
}

/// The index rows and markers owed for one written row, as a batch to be joined onto the write.
/// Replaces the entries of an earlier version of the same row.
///
/// For one row only: two of these made from one view and joined in one batch would each count
/// their row from the same shared count, and the second would overwrite the first. Use one
/// [`Upkeep`] for every row of a batch (TRIAL[memory-index-1]).
pub fn entries_for(view: &dyn View, doc: &IndexDoc, indexed: &Indexed) -> Batch {
    let mut upkeep = Upkeep::new(view);
    upkeep.index(doc, indexed);
    upkeep.finish()
}

/// Everything the indexes hold of one row, as deletes: joined onto a delete or an erase.
/// It needs the row key alone: the per-row list says where every entry is (ME-8).
pub fn remove_entries(view: &dyn View, row: &RowKey) -> Batch {
    let mut upkeep = Upkeep::new(view);
    upkeep.remove(row);
    upkeep.finish()
}

/// One plain search over the indexes. It narrows to what `scope` admits BEFORE any cut, count or
/// score (step 2, 5.2 R4): a row the reader may not see adds nothing to any number.
///
/// Places the query names ([`Query::inside`]) are held to in the same step: an entry of a row outside them is passed
/// over before it is counted or scored, so every number is that of a vault that holds no row outside.
///
/// The score of a row is its BM25 score for the query's words over the corpus the reader may see,
/// plus the cosine similarity of its vector to the query's vector when that is above zero. A row
/// with neither is not a hit. Hits are ordered by score, then the newest first (the moment the row's word entries
/// carry; a row found by its vector alone counts as the oldest), then by row key; a `limit` of 0 gives none (row
/// hook-start-flat-with-notes: a caller that ranks ties newest first, as `notes.find` does, reads the hits that make
/// its cut and not every hit that ties with the last of them).
// CHOICE[C71]: the core narrows before any cut, count or score; a pack ranks only what it is handed.
// OPEN[S1-Q2]: under B this search and its narrowing leave the core; reranking, expansion and folding are a pack's under A.
pub fn search(view: &dyn View, scope: &ScopeValue, query: &Query) -> Vec<Hit> {
    if query.limit > 0 {
        let mut hits = Vec::new();
        let mut take = |hit: Hit| {
            hits.push(hit);
            hits.len() < query.limit
        };
        if view.find_words(query, Some(scope), &mut take).is_some() {
            return hits;
        }
        if let Some(hits) = impact::scoped(view, scope, query) {
            return hits;
        }
    }
    search_by(view, Narrowing::Scope(scope), query, None)
}

/// The plain search for a body behind a view the Gate narrowed: it takes no scope value and trusts
/// the view (third pass; see `crate::narrowed`, whose rule binds it). Exact, every count and score
/// equal to [`search`]'s for the reader, only when the view gives index rows by [`entry_admitted`]
/// for every reader. A view that gives no index row finds nothing; a view that is not narrowed
/// counts and finds every row the store holds.
pub fn search_narrowed(view: &dyn View, query: &Query) -> Vec<Hit> {
    search_by(view, Narrowing::View, query, None)
}

/// Visibility-narrowed corpus document count and per-term document frequencies for `scope`,
/// narrowed further to `inside` when non-empty.
pub fn corpus_stats(
    view: &dyn View,
    scope: &ScopeValue,
    tables: &[Name],
    inside: &[Place],
    terms: &[String],
) -> core_rows::memory::WordCorpusStats {
    if let Some(stats) = impact::corpus_stats_scoped(view, scope, tables, inside, terms) {
        return stats;
    }
    let tables: BTreeSet<Name> = tables.iter().cloned().collect();
    words::corpus_stats(view, Narrowing::Scope(scope), &tables, inside, terms)
}

/// Visibility-narrowed corpus document count and per-term document frequencies over the index
/// rows a narrowed view gives (`Narrowing::View`), narrowed further to `inside` when non-empty.
pub fn corpus_stats_narrowed(
    view: &dyn View,
    tables: &[Name],
    inside: &[Place],
    terms: &[String],
) -> core_rows::memory::WordCorpusStats {
    let tables: BTreeSet<Name> = tables.iter().cloned().collect();
    words::corpus_stats(view, Narrowing::View, &tables, inside, terms)
}

/// As [`search`], with an optional prefix shortlist for the vector leg alone.
pub fn search_with_funnel(
    view: &dyn View,
    scope: &ScopeValue,
    query: &Query,
    funnel: MrlFunnel,
) -> Vec<Hit> {
    if !query.vector.as_ref().is_some_and(|v| funnel.active(v.len())) {
        return search(view, scope, query);
    }
    search_by(view, Narrowing::Scope(scope), query, Some(funnel))
}

fn search_by(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    query: &Query,
    funnel: Option<MrlFunnel>,
) -> Vec<Hit> {
    if query.limit == 0 {
        return Vec::new();
    }
    let narrowing = narrowing.inside(&query.inside);
    let tables: BTreeSet<Name> = query.tables.iter().cloned().collect();
    let mut scores: BTreeMap<RowKey, f64> = BTreeMap::new();
    let mut written: BTreeMap<RowKey, Moment> = BTreeMap::new();
    if let Some(text) = &query.words {
        let mut words = BTreeMap::new();
        words::score(view, narrowing, &tables, text, &mut words);
        if query.vector.is_none() {
            let scored = words.into_iter().map(|(row, (score, at))| (row, score, Some(at)));
            return rank_hits(scored, query.limit);
        }
        // Seed the vector accumulator with the word subtotal, preserving addition order.
        for (row, (score, at)) in words {
            written.insert(row.clone(), at);
            scores.insert(row, score);
        }
    }
    if let Some(wanted) = &query.vector {
        let space = query.vector_space.unwrap_or_else(unnamed_space);
        vector::score(view, narrowing, &tables, wanted, space, query.limit, funnel, &mut scores);
    }
    finish_hits(scores, written, query.limit)
}

fn finish_hits(
    scores: BTreeMap<RowKey, f64>,
    written: BTreeMap<RowKey, Moment>,
    limit: usize,
) -> Vec<Hit> {
    let scored = scores.into_iter().map(|(row, score)| {
        let at = written.get(&row).copied();
        (row, score, at)
    });
    rank_hits(scored, limit)
}

/// Rank at the precision of the answer. The last tie-breaker is the unique row key,
/// so selecting the prefix before sorting it preserves the exact cut, including ties.
fn rank_hits(scored: impl Iterator<Item = (RowKey, f64, Option<Moment>)>, limit: usize) -> Vec<Hit> {
    if limit == 0 {
        return Vec::new();
    }
    let mut hits: Vec<_> = scored
        .filter(|(_, score, _)| *score > 0.0 && score.is_finite())
        .map(|(row, score, at)| (Hit { row, score: score as f32 }, at))
        .collect();
    let order = |a: &(Hit, Option<Moment>), b: &(Hit, Option<Moment>)| {
        b.0.score.total_cmp(&a.0.score).then_with(|| b.1.cmp(&a.1)).then_with(|| a.0.row.cmp(&b.0.row))
    };
    if limit < hits.len() {
        hits.select_nth_unstable_by(limit, order);
        hits.truncate(limit);
    }
    hits.sort_unstable_by(order);
    hits.into_iter().map(|(hit, _)| hit).collect()
}

#[cfg(test)]
#[test]
fn the_cut_breaks_ties_after_rounding_to_the_answer_precision() {
    let key = |n| RowKey::new(Name::new("test.note"), vec![n]);
    let scores = BTreeMap::from([
        (key(1), 1.0 + f64::EPSILON), (key(2), 1.0), (key(3), 1.0), (key(4), 2.0),
    ]);
    let written = BTreeMap::from([(key(2), Moment(7)), (key(3), Moment(7))]);
    let hits = finish_hits(scores, written, 2);
    assert_eq!(hits.into_iter().map(|hit| hit.row).collect::<Vec<_>>(), [key(4), key(2)]);
}

/// The unweighted API gives each distinct seed one share. Keep duplicate positions for
/// the deadline check, but do not count their weight again.
fn equal_seeds(seeds: &[Id]) -> Vec<(Id, f64)> {
    let mut seen = BTreeSet::new();
    seeds
        .iter()
        .map(|&seed| (seed, if seen.insert(seed) { 1.0 } else { 0.0 }))
        .collect()
}

/// A walk of the graph from `seeds`, over edges of rows the reader may see. Gives nodes with a
/// weight, heaviest first. Replica calls this for the sixth residence level.
// CHOICE[C74]: Replica calls Memory's walk directly; the predictor is no port.
pub fn graph_walk(view: &dyn View, scope: &ScopeValue, seeds: &[Id], steps: u32) -> Vec<(Id, f32)> {
    graph_walk_with(view, scope, &equal_seeds(seeds), steps, WalkOptions::default())
}

/// [`graph_walk`] with a weighted start and restart. Positive finite weights for the same
/// seed add. The result is the distribution after `steps` rounds (at most [`WALK_STEPS_MAX`]).
pub fn graph_walk_with(
    view: &dyn View,
    scope: &ScopeValue,
    seeds: &[(Id, f64)],
    steps: u32,
    options: WalkOptions,
) -> Vec<(Id, f32)> {
    let scan = &|node: &Id, each: &mut dyn FnMut(&RowKey, Id, bool, f32)| {
        graph::scan_edges(view, Narrowing::Scope(scope), node, each);
    };
    weighed(view, || graph::walk(view, scan, None, seeds, steps, options))
}

/// [`graph_walk_with`] restricted and reweighted by `filter`.
pub fn graph_walk_filtered(
    view: &dyn View,
    scope: &ScopeValue,
    seeds: &[(Id, f64)],
    steps: u32,
    options: WalkOptions,
    filter: WalkEdgeFilter<'_>,
) -> Vec<(Id, f32)> {
    let scan = &|node: &Id, each: &mut dyn FnMut(&RowKey, Id, bool, f32)| {
        graph::scan_edges(view, Narrowing::Scope(scope), node, each);
    };
    weighed(view, || {
        graph::walk_filtered(view, scan, None, seeds, steps, options, filter)
    })
}

/// `walk` with every row it reads weighed (`View::weighs`): a walk hands ids and weights, no row's content, so no row
/// it stood on or crossed is a use of it (objective 52).
fn weighed<T>(view: &dyn View, walk: impl FnOnce() -> T) -> T {
    view.weighs(true);
    let walked = walk();
    view.weighs(false);
    walked
}

/// [`graph_walk`] for a body, by its reader's scope: it stands only on entities the reader is shown
/// and crosses only edges whose own row the reader is shown (`crate::read_row`), and of both only
/// those that stand inside one of `inside`, where places are named.
pub fn graph_walk_shown(
    view: &dyn View,
    scope: &ScopeValue,
    inside: &[Place],
    seeds: &[Id],
    steps: u32,
) -> Vec<(Id, f32)> {
    graph_walk_shown_with(view, scope, inside, &equal_seeds(seeds), steps, WalkOptions::default())
}

/// [`graph_walk_shown`] with weighted seeds and explicit walk options.
pub fn graph_walk_shown_with(
    view: &dyn View,
    scope: &ScopeValue,
    inside: &[Place],
    seeds: &[(Id, f64)],
    steps: u32,
    options: WalkOptions,
) -> Vec<(Id, f32)> {
    graph_walk_shown_filtered(
        view,
        scope,
        inside,
        seeds,
        steps,
        options,
        WalkEdgeFilter::default(),
    )
}

/// [`graph_walk_shown_with`] restricted and reweighted by `filter`.
pub fn graph_walk_shown_filtered(
    view: &dyn View,
    scope: &ScopeValue,
    inside: &[Place],
    seeds: &[(Id, f64)],
    steps: u32,
    options: WalkOptions,
    filter: WalkEdgeFilter<'_>,
) -> Vec<(Id, f32)> {
    let row = |key: &RowKey| crate::read_row(view, scope, key);
    let given = |key: &RowKey| row(key).is_some_and(|row| row.place.is_inside_one_of(inside));
    let reader = Narrowing::Scope(scope);
    let scan = &|node: &Id, each: &mut dyn FnMut(&RowKey, Id, bool, f32)| {
        graph::scan_edges(view, reader.inside(inside), node, each);
    };
    weighed(view, || {
        graph::walk_filtered(view, scan, Some(&given), seeds, steps, options, filter)
    })
}

/// The walk for a body behind a view the Gate narrowed, under the rule of [`search_narrowed`]. As a hit of that
/// search is read back through the view, so is each entity this walk stands on and each edge it crosses: a row the
/// view does not give, or one outside the places `inside` names, is never stood on or crossed, and weighs nothing.
pub fn graph_walk_narrowed(
    view: &dyn View,
    inside: &[Place],
    seeds: &[Id],
    steps: u32,
) -> Vec<(Id, f32)> {
    graph_walk_narrowed_with(view, inside, &equal_seeds(seeds), steps, WalkOptions::default())
}

/// [`graph_walk_narrowed`] with weighted seeds and explicit walk options.
pub fn graph_walk_narrowed_with(
    view: &dyn View,
    inside: &[Place],
    seeds: &[(Id, f64)],
    steps: u32,
    options: WalkOptions,
) -> Vec<(Id, f32)> {
    graph_walk_narrowed_filtered(view, inside, seeds, steps, options, WalkEdgeFilter::default())
}

/// [`graph_walk_narrowed_with`] restricted and reweighted by `filter`.
pub fn graph_walk_narrowed_filtered(
    view: &dyn View,
    inside: &[Place],
    seeds: &[(Id, f64)],
    steps: u32,
    options: WalkOptions,
    filter: WalkEdgeFilter<'_>,
) -> Vec<(Id, f32)> {
    graph_walk_narrowed_by_filtered(view, inside, seeds, steps, options, filter, &|node, each| {
        graph::scan_edges(view, Narrowing::View.inside(inside), node, each);
    })
}

/// The Gate can discover private links without giving their shared index entries to a body.
/// A candidate has no weight unless this same view gives the edge and both endpoints in scope.
pub fn graph_walk_narrowed_by(
    view: &dyn View,
    inside: &[Place],
    seeds: &[Id],
    steps: u32,
    scan: &ScanEdges<'_>,
) -> Vec<(Id, f32)> {
    graph_walk_narrowed_by_with(
        view,
        inside,
        &equal_seeds(seeds),
        steps,
        WalkOptions::default(),
        scan,
    )
}

/// [`graph_walk_narrowed_by`] with weighted seeds and explicit walk options.
pub fn graph_walk_narrowed_by_with(
    view: &dyn View,
    inside: &[Place],
    seeds: &[(Id, f64)],
    steps: u32,
    options: WalkOptions,
    scan: &ScanEdges<'_>,
) -> Vec<(Id, f32)> {
    graph_walk_narrowed_by_filtered(
        view,
        inside,
        seeds,
        steps,
        options,
        WalkEdgeFilter::default(),
        scan,
    )
}

/// [`graph_walk_narrowed_by_with`] restricted and reweighted by `filter`.
pub fn graph_walk_narrowed_by_filtered(
    view: &dyn View,
    inside: &[Place],
    seeds: &[(Id, f64)],
    steps: u32,
    options: WalkOptions,
    filter: WalkEdgeFilter<'_>,
    scan: &ScanEdges<'_>,
) -> Vec<(Id, f32)> {
    let row = |key: &RowKey| crate::narrowed::read_row(view, key);
    let given = |key: &RowKey| row(key).is_some_and(|row| row.place.is_inside_one_of(inside));
    weighed(view, || {
        graph::walk_filtered(view, scan, Some(&given), seeds, steps, options, filter)
    })
}

/// How a search narrows to what its reader may see (third pass): by the reader's scope value, or
/// by trusting a view the Gate narrowed by [`entry_admitted`]; and to the places its caller names.
#[derive(Clone, Copy)]
pub(crate) enum Narrowing<'a> {
    Scope(&'a ScopeValue),
    View,
    /// What the other gives, and of it only the rows inside one of these places.
    Inside(&'a [Place], &'a Narrowing<'a>),
}

impl<'a> Narrowing<'a> {
    /// This narrowing, held to `places` also; where none is named, this narrowing as it is.
    pub(super) fn inside(&'a self, places: &'a [Place]) -> Narrowing<'a> {
        if places.is_empty() {
            *self
        } else {
            Narrowing::Inside(places, self)
        }
    }

    /// Whether [`admitted_now`] reads the row `of` stands for whole to judge an entry of it: by a scope value, where the
    /// marks of the entry admit its reader; behind a view the Gate narrowed, never.
    fn reads(&self, of: &IndexedRow) -> bool {
        match self {
            Narrowing::Scope(scope) => of.admitted(scope),
            Narrowing::View => false,
            Narrowing::Inside(places, reader) => of.place.is_inside_one_of(places) && reader.reads(of),
        }
    }

    /// True when this narrowing may read lineage/held/roster rows during admission (`Narrowing::Scope`),
    /// and false when the view already narrowed entries (`Narrowing::View` or `Inside(_, View)`).
    pub(super) fn reads_any(&self) -> bool {
        match self {
            Narrowing::Scope(_) => true,
            Narrowing::View => false,
            Narrowing::Inside(_, reader) => reader.reads_any(),
        }
    }
}

/// An entry of one indexed row, as a search judges it ([`judge_entries`]).
trait JudgedEntry {
    fn of(&self) -> &IndexedRow;
}

/// Each entry `entries` hands, given to `judged` with whether `narrowing` admits it now ([`admitted_now`]). Where the
/// judgement reads the row of an entry whole ([`Narrowing::reads`]), the rows of the entries are asked for ahead
/// together, turn by turn, as every reader of a question's bodies asks for them ([`crate::read::read_back`]).
fn judge_entries<T: JudgedEntry>(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    entries: impl FnOnce(&mut dyn FnMut(T) -> bool),
    mut judged: impl FnMut(T, bool),
) {
    if !narrowing.reads_any() {
        entries(&mut |entry: T| {
            let admitted = admitted_now(view, narrowing, entry.of());
            judged(entry, admitted);
            true
        });
        return;
    }
    let row_of = |entry: &T| narrowing.reads(entry.of()).then(|| entry.of().row.clone());
    crate::read::read_back(view, crate::read::HowFar::Whole, 0, entries, row_of, |entry: T| {
        let admitted = admitted_now(view, narrowing, entry.of());
        judged(entry, admitted);
        crate::read::HitRead::Kept
    });
}

/// The judgement on values: an entry of the indexed row `of` may be scored, counted, walked or given
/// to `scope`'s reader by the marks the entry was written with AND by the row's lineage as it
/// stands now (`held`, which the caller fetched with `crate::lineage_held`). An entry keeps the marks
/// of its write; a lineage that stopped reading after it leaves the row's sources unproved, and the
/// scoped read admits no one to such a row, so no entry of it counts either.
pub fn row_admitted_as_held(scope: &ScopeValue, of: &IndexedRow, held: &Held) -> bool {
    of.admitted(scope) && !matches!(held, Held::Unreadable)
}

/// True when `key` is excluded from shared index admission: held by a holders list or
/// `ReaderRule::Holders`, or restricted by its own `row.readers` field. Reads `key` at most once.
fn row_excluded_from_index(view: &dyn View, key: &RowKey) -> bool {
    crate::holders_of(view, key).is_some()
        || view.get(key).is_some_and(|row| {
            row.readers.is_some() || view.kind_of(&row.kind) == Some(ReaderRule::Holders)
        })
}

/// True when any lineage source of `held` carries a `row.readers` restriction in `view`.
fn lineage_source_has_readers(view: &dyn View, held: &Held) -> bool {
    let Held::Lineage(lineage) = held else {
        return false;
    };
    lineage
        .sources
        .keys()
        .any(|source| view.get(source).is_some_and(|row| row.readers.is_some()))
}

/// The fetch of the scan layer for [`row_admitted_as_held`]: one read of the lineage row for each
/// entry of a scoped search; none behind a view the Gate narrowed, nor for an entry of a row
/// outside the places named.
pub(crate) fn admitted_now(view: &dyn View, narrowing: Narrowing<'_>, of: &IndexedRow) -> bool {
    match narrowing {
        Narrowing::Scope(scope) => {
            if !of.admitted(scope) {
                return false;
            }
            let held = lineage_held(view, &of.row);
            // Need G50: an entry of a kept row or of a row written from one counts only where its row is given.
            // F-T1-09: reject rows carrying `row.readers` or derived from sources carrying it.
            !matches!(held, Held::Unreadable)
                && !row_excluded_from_index(view, &of.row)
                && !lineage_source_has_readers(view, &held)
                && (!crate::kept_readers::names_kept(&of.row, &held)
                    || crate::kept_readers::roster_admits_row(view, scope, &of.row))
        }
        Narrowing::View => true,
        Narrowing::Inside(places, reader) => {
            of.place.is_inside_one_of(places) && admitted_now(view, *reader, of)
        }
    }
}

/// What an index row of one indexed row carries of it: every index table but the shared counts.
/// THE reader of an index row's body: a crate that judges an index row (the Gate's view, its
/// commit check) calls this and decodes no entry type itself.
pub fn entry_of(key: &RowKey, row: &core_rows::store::Row) -> Option<IndexedRow> {
    let t = &key.table;
    if *t == TABLE_ROW {
        row.body::<RowEntries>().map(|e| e.of)
    } else if *t == TABLE_POSTING {
        row.body::<Posting>().map(|e| e.of)
    } else if *t == TABLE_DOCUMENT {
        row.body::<WordDocument>().map(|e| e.of)
    } else if *t == TABLE_EDGE {
        row.body::<EdgeEntry>().map(|e| e.of)
    } else if *t == TABLE_TEXT {
        row.body::<TextEntry>().map(|e| e.of)
    } else if *t == TABLE_VECTOR {
        vector_entry_owner(&row.body)
    } else if *t == TABLE_ORDER {
        row.body::<IndexedRow>()
    } else if *t == TABLE_ORDER_ROW {
        row.body::<OrderEntries>().map(|e| e.of)
    } else if *t == TABLE_DOC_HEAD {
        row.body::<DocumentHeadSummary>().map(|e| e.of)
    } else {
        None
    }
}

/// Whether a view that narrows a body's reads may give one index row to a reader (third pass,
/// item 6; gate-g3-27, notes-2): an entry of one row only where the reader may see that row, by
/// the marks the entry carries (the row's place, moment and level, and its sources'), the rule of
/// the scoped read. A row of [`TABLE_COUNT`] is given to no one: Memory has written none since the
/// fourth pass, and no search reads one.
pub fn entry_admitted(scope: &ScopeValue, key: &RowKey, row: &core_rows::store::Row) -> bool {
    key.table != TABLE_COUNT && entry_of(key, row).is_some_and(|of| of.admitted(scope))
}

/// The level an index row carries: the indexed row's, or a shared count's partition's.
pub(crate) fn level_of_entry(key: &RowKey, row: &core_rows::store::Row) -> Option<u8> {
    if key.table == TABLE_COUNT {
        return row.body::<WordCount>().map(|c| c.level);
    }
    entry_of(key, row).map(|of| of.level)
}

/// The embedder: a port (step 2, 5.2 R14). Empty: no vectors; the word index and the graph walk
/// still answer.
// CHOICE[C74]: the embedder is a port with a working empty state.
pub trait Embedder {
    fn embed(&self, text: &str) -> Option<Vec<f32>>;
    /// The embedding space this embedder's vectors are in: the id of the resolved model and its
    /// transform, never of an alias. A vector is kept only while the embedder that fills is of the
    /// space it was made in ([`vector_fill`]); a change of space is the move [`owe_vectors_again`].
    // TRIAL[join-space]: a default, so that an embedder written before the space had a name still compiles; a host's embedder names its own.
    fn space(&self) -> Id {
        vector::unnamed_space()
    }
    /// The vector of a question, in this space, for a search whose caller handed none. A reader waits for it, so it
    /// is answered within `within_ms` and within a bound of the embedder's own, or not at all: the words then answer
    /// alone. An embedder that only fills the index answers none.
    fn embed_question(&self, _question: &str, _within_ms: u64) -> Option<Vec<f32>> {
        None
    }
    /// How far an embedder that answers later has come: a count that moves with every answer that came in. A text it
    /// had no vector for is handed over again once the count moved, and no sooner. `None`: it has all it can work on
    /// and is handed nothing. One that answers at once stays where it is.
    fn progress(&self) -> Option<u64> {
        Some(0)
    }
}

/// Fills the vector of one row from its marker (drained at `tick`). `None` when the row is gone
/// or there is no embedder answer; the batch writes the vector entry, and the Gate clears the
/// marker in the same commit.
///
/// Kept as it was fixed. The documented way at `tick` is [`vector_fill`]: its `NothingOwed` means
/// "clear the marker", its `NoAnswer` "keep it for a later tick"; here both are `None`.
// CHOICE[C48]: the fill is work owed by a marker committed with the write, drained at `tick`; no callback.
pub fn fill_vector(view: &dyn View, marker_key: &[u8], embedder: &dyn Embedder) -> Option<Batch> {
    match vector_fill(view, marker_key, embedder) {
        VectorFill::Filled(batch) => Some(batch),
        VectorFill::NothingOwed | VectorFill::NoAnswer => None,
    }
}
