//! The word index: the rule from text to terms, one posting per (term, row), one word document
//! per row, the shared counts of a partition, and BM25 over what the reader may see.
//!
//! The counts are kept per partition (a table of indexed rows, a place, a level, and the marks of
//! the rows' sources), not per table (TRIAL[memory-index-2]). Since the fourth pass (gate-j7c-1)
//! no partition has a shared count row: each row's word document is its count (one document, its
//! length), keyed by the partition and then the row, and the corpus is summed at read time over
//! the documents the reader may see. So the corpus a reader is scored against is exactly the rows
//! it may see, derived rows included (step 2, 3.7 and 5.2 R4), and no writer has to read and
//! expect a row that the rows of other writers share.

use crate::stored::Body;
use super::{IndexedRow, Narrowing, TABLE_POSTING, table_prefix};
use crate::lineage::SourceMark;
use leaf_analyzer::analyzer::{AnalyzerChannel, AnalyzerContext, MultilingualAnalyzer};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::scope::Place;
use core_scope::ScopeValue;
use core_rows::store::{Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The purpose of a term's fingerprint, the first part of a posting's key.
pub const PURPOSE_TERM: Purpose = Purpose::new("memory.index.term");
/// The purpose of the fingerprint of a list of sources' marks, the last part of the key of a
/// partition of derived rows.
pub const PURPOSE_SOURCES: Purpose = Purpose::new("memory.index.sources");

/// BM25's term-frequency saturation (Okapi; today's default, `crates/oneiron-store/src/config/bm25.rs`).
pub const BM25_K1: f64 = 1.2;
/// BM25's length normalisation.
pub const BM25_B: f64 = 0.75;

/// One posting: a term in one row. Carries the row's length, so scoring reads no other entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Posting {
    pub of: IndexedRow,
    /// How often the term stands in the row's text.
    pub frequency: u32,
    /// The number of terms in the row's text.
    pub length: u32,
}

/// One word document: a row whose text is in the word index.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordDocument {
    pub of: IndexedRow,
    pub length: u32,
}

/// The counts of one partition: how many word documents it holds and their total length. Since
/// the fourth pass a value summed at read time ([`counts_in`]), never written by Memory's upkeep;
/// the table [`super::TABLE_COUNT`] stays declared and empty.
// TRIAL[memory-index-2]: counts per (table, place, level), not per table, so a narrowed corpus stays exact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordCount {
    /// The table of the indexed rows.
    pub table: Name,
    pub place: Place,
    pub level: u8,
    /// The marks of the sources every row of the partition has, sorted, each once; empty for
    /// ground truth.
    pub sources: Vec<SourceMark>,
    pub documents: u64,
    pub length: u64,
}

/// The analyzer of the word index: the workspace's multilingual analyzer in its portable lanes,
/// which read no dictionary and no file, so every machine cuts the same text into the same terms
/// (ME28). A host that has dictionaries hands a fuller analyzer in with its manifest's hash; that
/// port is not built.
// TRIAL[memory-index-7]: one stream of terms (the analyzer's surface tokens and its CJK n-grams) scored as one channel; the old score weighs four channels (BM25F), and a dictionary analyzer is a port the host would fill.
static ANALYZER: std::sync::LazyLock<MultilingualAnalyzer> = std::sync::LazyLock::new(MultilingualAnalyzer::portable);

// PORTED FROM crates/oneiron/src/store/text_index/index.rs @ fc850abbb26
/// The word rule, version 2: the terms of a text are the multilingual analyzer's surface tokens
/// and, for text written without spaces (Japanese, Chinese, Korean), its character n-grams. The
/// same rule cuts a row's text and a query's words. A change of this rule changes matching and
/// means every word index is made again.
pub fn tokenise(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    ANALYZER.analyze(text, &AnalyzerContext::for_index(), &mut tokens);
    tokens.into_iter().filter(|t| matches!(t.channel, AnalyzerChannel::Surface | AnalyzerChannel::CjkNgram)).map(|t| t.term.into()).collect()
}

/// Each term of the text with how often it stands there.
pub fn term_frequencies(text: &str) -> BTreeMap<String, u32> {
    let mut out = BTreeMap::new();
    for term in tokenise(text) {
        let n: &mut u32 = out.entry(term).or_default();
        *n = n.saturating_add(1);
    }
    out
}

// TRIAL[memory-index-5]: postings are keyed by a term's fingerprint, not its text, because the feed keeps the keys of deleted rows.
/// The fingerprint of a term: the first part of its postings' keys. The term's text is in no key,
/// because the keys of deleted rows stay in the Store's feed (TRIAL[memory-index-5]).
pub fn term_id(term: &str) -> Id {
    Id::of(PURPOSE_TERM, &[term.as_bytes()])
}

/// The key of the posting of the term `term` (its fingerprint) in the row whose encoded key is `row`.
pub fn posting_key(term: &Id, row: &[u8]) -> RowKey {
    let mut key = term.to_stored().to_vec();
    key.extend_from_slice(row);
    RowKey::new(TABLE_POSTING, key)
}

/// The key of a partition's counts, and the prefix of its word documents' keys: the table of the
/// indexed rows, the place (postcard, which no other place's form starts with), the level.
pub fn partition_key(table: &Name, place: &Place, level: u8) -> Vec<u8> {
    let mut key = table_prefix(table);
    key.extend(postcard::to_allocvec(place).expect("a place encodes"));
    key.push(level);
    key
}

/// The fingerprint of a list of sources' marks (in the stored form of the list).
pub fn sources_id(sources: &[SourceMark]) -> Id {
    Id::of(PURPOSE_SOURCES, &[&postcard::to_allocvec(sources).expect("a list of marks encodes")])
}

/// The key of the partition an indexed row is counted in: [`partition_key`] for a row with no
/// sources; for a derived row, that key, a zero byte and the fingerprint of its sources' marks.
/// An encoded row key never starts with a zero byte, so a partition of ground truth is told
/// apart from a partition of derived rows that shares its table, place and level.
pub fn partition_key_of(of: &IndexedRow) -> Vec<u8> {
    partition_key_with(&of.row.table, &of.place, of.level, &of.sources)
}

pub(super) fn partition_key_with(table: &Name, place: &Place, level: u8, sources: &[SourceMark]) -> Vec<u8> {
    let mut key = partition_key(table, place, level);
    if !sources.is_empty() {
        key.push(0);
        key.extend_from_slice(&sources_id(sources).to_stored());
    }
    key
}

/// The key of the word document of an indexed row (the partition first, then the row).
pub fn document_key(of: &IndexedRow, row: &[u8]) -> RowKey {
    let mut key = partition_key_of(of);
    key.extend_from_slice(row);
    RowKey::new(super::TABLE_DOCUMENT, key)
}

/// The rows of `table` under `prefix`, for every table of `tables` (empty: every table) whose
/// encoded row keys follow the prefix.
pub(super) fn scan_by_table(view: &dyn View, table: &Name, prefix: &[u8], tables: &BTreeSet<Name>) -> Vec<Row> {
    if tables.is_empty() {
        return view.scan(table, prefix).into_iter().map(|(_, row)| row).collect();
    }
    let mut out = Vec::new();
    for t in tables {
        let mut p = prefix.to_vec();
        p.extend(table_prefix(t));
        out.extend(view.scan(table, &p).into_iter().map(|(_, row)| row));
    }
    out
}

/// The corpus the reader may see in `tables`: the number of word documents and their total length,
/// summed over the documents whose rows the reader may see (fourth pass: each document is the
/// count of its one row, so no count of rows the reader may not see is ever read).
// TRIAL[memory-25]: no shared count row; the corpus scans the word documents of the queried tables on every search (cost in NOTES.md, fourth pass).
fn corpus(view: &dyn View, scope: &ScopeValue, tables: &BTreeSet<Name>) -> (u64, u64) {
    let (mut documents, mut length) = (0u64, 0u64);
    for row in scan_by_table(view, &super::TABLE_DOCUMENT, &[], tables) {
        let Some(doc) = row.body::<WordDocument>() else { continue };
        if doc.of.admitted(scope) {
            documents = documents.saturating_add(1);
            length = length.saturating_add(u64::from(doc.length));
        }
    }
    (documents, length)
}

/// The corpus of `tables` in a view the Gate narrowed (third pass): every word document it gives
/// (`super::entry_admitted` gives one where its reader may see the row). So the corpus is exactly
/// the rows the reader may see, as [`corpus`] makes it from the reader's scope value.
fn corpus_given(view: &dyn View, tables: &BTreeSet<Name>) -> (u64, u64) {
    let (mut documents, mut length) = (0u64, 0u64);
    for row in scan_by_table(view, &super::TABLE_DOCUMENT, &[], tables) {
        let Some(doc) = row.body::<WordDocument>() else { continue };
        documents = documents.saturating_add(1);
        length = length.saturating_add(u64::from(doc.length));
    }
    (documents, length)
}

/// The counts of every partition of `tables` (empty: every table) that the view gives, summed at
/// read time from its word documents (fourth pass): what the shared count rows held before, for a
/// caller or a test that reads counts. Behind a narrowed view, only the rows it gives are counted.
pub fn counts_in(view: &dyn View, tables: &BTreeSet<Name>) -> Vec<WordCount> {
    let mut by_partition: BTreeMap<Vec<u8>, WordCount> = BTreeMap::new();
    for row in scan_by_table(view, &super::TABLE_DOCUMENT, &[], tables) {
        let Some(doc) = row.body::<WordDocument>() else { continue };
        let of = &doc.of;
        let count = by_partition.entry(partition_key_of(of)).or_insert_with(|| WordCount {
            table: of.row.table.clone(),
            place: of.place,
            level: of.level,
            sources: of.sources.clone(),
            documents: 0,
            length: 0,
        });
        count.documents = count.documents.saturating_add(1);
        count.length = count.length.saturating_add(u64::from(doc.length));
    }
    by_partition.into_values().collect()
}

/// Adds the BM25 score of every admitted row that holds a term of `text` to `scores`.
///
/// Every number is taken over admitted entries only: the document count and the mean length
/// ([`corpus`]), and each term's document frequency (its admitted postings). Terms are taken in
/// their sorted order, each once, so the sum is the same on every run.
pub(super) fn score(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    tables: &BTreeSet<Name>,
    text: &str,
    scores: &mut BTreeMap<RowKey, f64>,
) {
    let terms: BTreeSet<String> = term_frequencies(text).into_keys().collect();
    if terms.is_empty() {
        return;
    }
    let (documents, length) = match narrowing {
        Narrowing::Scope(scope) => corpus(view, scope, tables),
        Narrowing::View => corpus_given(view, tables),
    };
    if documents == 0 {
        return;
    }
    let n = documents as f64;
    let mean_length = length as f64 / n;
    for term in &terms {
        let postings: Vec<Posting> = scan_by_table(view, &TABLE_POSTING, &term_id(term).to_stored(), tables)
            .into_iter()
            .filter_map(|row| row.body::<Posting>())
            .filter(|p| narrowing.admits(&p.of))
            .collect();
        if postings.is_empty() {
            continue;
        }
        let df = postings.len() as f64;
        // PORTED FROM crates/oneiron/src/bm25/scoring.rs @ fc850abbb26: the corpus is never taken as smaller than the
        // rows a term is found in, so a count that fell behind its postings gives a low weight, never one below zero.
        let n = n.max(df);
        let idf = ((n - df + 0.5) / (df + 0.5) + 1.0).ln();
        for p in postings {
            let tf = f64::from(p.frequency);
            let norm = if mean_length > 0.0 { 1.0 - BM25_B + BM25_B * f64::from(p.length) / mean_length } else { 1.0 };
            let s = idf * tf * (BM25_K1 + 1.0) / (tf + BM25_K1 * norm);
            *scores.entry(p.of.row).or_default() += s;
        }
    }
}
