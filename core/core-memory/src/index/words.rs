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
//!
//! The Store also totals these per-row contributions in memory. `impact` uses
//! those totals only for whole facets; a full read below remains independent
//! of that order and those counts.

use crate::stored::Body;
use super::{IndexedRow, Narrowing, TABLE_POSTING, table_prefix};
use crate::lineage::SourceMark;
use leaf_analyzer::analyzer::{AnalyzerChannel, AnalyzerContext, MultilingualAnalyzer};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::memory::WordCorpusStats;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Row, RowKey, View};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// The purpose of a term's fingerprint, the first part of a posting's key.
pub const PURPOSE_TERM: Purpose = Purpose::new("memory.index.term");
pub use core_rows::words::PURPOSE_SOURCES;

/// The term-frequency saturation of the word score, one for the weighted sum of all channels.
pub const BM25_K1: f64 = 1.2;
/// The length normalisation of the surface channel.
pub const BM25_B: f64 = 0.75;

// PORTED FROM crates/oneiron-store/src/config/bm25.rs @ fc850abbb26
/// One channel of the analyzer as the word score weighs it: its weight in the one sum, and its
/// length normalisation (`None`: the channel's length does not count).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChannelRule {
    pub weight: f64,
    pub b: Option<f64>,
}

/// The channels of the word index in their stored order (a posting and a word document count by
/// channel in this order): the surface form, the stem, the overlay of normalised forms, and the
/// character n-grams of text written without spaces. The weights are the old engine's default profile.
pub const CHANNELS: [ChannelRule; 4] = [
    ChannelRule { weight: 1.00, b: Some(BM25_B) },
    ChannelRule { weight: 0.35, b: Some(0.65) },
    ChannelRule { weight: 0.55, b: None },
    ChannelRule { weight: 0.45, b: Some(0.30) },
];

/// A count for each channel of [`CHANNELS`].
pub type ByChannel = core_rows::words::ByChannel;

/// The slot of an analyzer channel in [`CHANNELS`]: the analyzer's own field number, for the channels scored here.
fn channel_of(channel: AnalyzerChannel) -> Option<usize> {
    Some(usize::from(channel.field_id())).filter(|slot| *slot < CHANNELS.len())
}

/// One posting: a term in one row. Carries the row's lengths, so scoring reads no other entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Posting {
    pub of: IndexedRow,
    /// How often the term stands in the row's text, in each channel.
    pub frequency: ByChannel,
    /// The length of the row's text in each channel.
    pub length: ByChannel,
}

/// One word document: a row whose text is in the word index, with its length in each channel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordDocument {
    pub of: IndexedRow,
    pub length: ByChannel,
}

impl super::JudgedEntry for Posting {
    fn of(&self) -> &IndexedRow {
        &self.of
    }
}

impl super::JudgedEntry for WordDocument {
    fn of(&self) -> &IndexedRow {
        &self.of
    }
}

impl WordDocument {
    /// The length over all channels.
    pub fn total(&self) -> u64 {
        self.length.iter().map(|n| u64::from(*n)).sum()
    }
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
// TRIAL[memory-index-7]: the analyzer is the portable one for every vault; an analyzer with dictionaries is a port the host would fill, with its manifest's hash kept beside the index.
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

/// The text as the word index holds it: each term with how often it stands in each channel, and
/// the text's length in each channel (the analyzer says which of its tokens count in a length).
/// The same rule reads a row's text and a query's words.
pub fn channel_terms(text: &str) -> (BTreeMap<String, ByChannel>, ByChannel) {
    let mut tokens = Vec::new();
    ANALYZER.analyze(text, &AnalyzerContext::for_index(), &mut tokens);
    let (mut terms, mut length) = (BTreeMap::new(), ByChannel::default());
    for token in tokens {
        let Some(c) = channel_of(token.channel) else { continue };
        let counts: &mut ByChannel = terms.entry(String::from(token.term)).or_default();
        counts[c] = counts[c].saturating_add(1);
        length[c] = length[c].saturating_add(u32::from(token.length_increment));
    }
    (terms, length)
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
    core_rows::words::partition_key(table, place, level, None)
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
    let marks = (!sources.is_empty()).then(|| postcard::to_allocvec(sources).expect("a list of marks encodes"));
    core_rows::words::partition_key(table, place, level, marks.as_deref())
}

/// The key of the word document of an indexed row (the partition first, then the row).
pub fn document_key(of: &IndexedRow, row: &[u8]) -> RowKey {
    let mut key = partition_key_of(of);
    key.extend_from_slice(row);
    RowKey::new(super::TABLE_DOCUMENT, key)
}

/// Hands `each` the rows of `table` under `prefix`, for every table of `tables` (empty: every table) whose
/// encoded row keys follow the prefix. False: the act's deadline cut it ([`View::scan_in_time`]).
pub(super) fn scan_by_table(view: &dyn View, table: &Name, prefix: &[u8], tables: &BTreeSet<Name>, each: &mut dyn FnMut(Row)) -> bool {
    if tables.is_empty() {
        return view.scan_in_time(table, prefix, each);
    }
    tables.iter().all(|t| view.scan_in_time(table, &[prefix, table_prefix(t).as_slice()].concat(), each))
}

use core_rows::words::{Corpus, Impact};

pub(super) fn add_document(corpus: &mut Corpus, length: ByChannel) {
    corpus.documents = corpus.documents.saturating_add(1);
    for (c, n) in length.into_iter().enumerate() {
        corpus.with[c] += u64::from(n > 0);
        corpus.length[c] = corpus.length[c].saturating_add(u64::from(n));
    }
}

pub(super) fn means(corpus: &Corpus) -> [f64; 4] {
    std::array::from_fn(|c| {
        if corpus.with[c] == 0 {
            0.0
        } else {
            corpus.length[c] as f64 / corpus.with[c] as f64
        }
    })
}

pub(super) fn idf(documents: u64, df: u64) -> f64 {
    // A missing word document may lower the weight, never make it nonpositive.
    let n = documents.max(df) as f64;
    let df = df as f64;
    ((n - df + 0.5) / (df + 0.5) + 1.0).ln()
}

pub(super) fn contribution(p: Impact, idf: f64, mean: &[f64; 4]) -> f64 {
    let weighed: f64 = (0..4)
        .map(|c| {
            let norm = match CHANNELS[c].b {
                // No counted length on a normalised channel contributes nothing.
                Some(_) if p.length[c] == 0 => return 0.0,
                Some(b) if mean[c] > 0.0 => 1.0 - b + b * f64::from(p.length[c]) / mean[c],
                _ => 1.0,
            };
            CHANNELS[c].weight * f64::from(p.frequency[c]) / norm
        })
        .sum();
    idf * (BM25_K1 + 1.0) * weighed / (BM25_K1 + weighed)
}

/// The corpus the reader may see in `tables`, summed over the word documents the narrowing admits
/// (each document is the count of its one row, so no count of a row the reader may not see is
/// ever read; behind a view the Gate narrowed, every document it gives).
///
/// Behind a view the Gate narrowed the sum is the view's to keep ([`View::kept`]): it is summed again only when a
/// table it was read from has changed, or for other readers. A sum over the places a query names is that query's own
/// and is not kept.
// TRIAL[memory-25]: no shared count row; the corpus scans the word documents of the queried tables on a search by a scope value, and behind a narrowed view on the first search after a change to a table the sum read (cost in NOTES.md, fourth pass).
fn corpus(view: &dyn View, narrowing: Narrowing<'_>, tables: &BTreeSet<Name>) -> Corpus {
    let what = matches!(narrowing, Narrowing::View).then(|| {
        let mut what = b"memory.index.words.corpus".to_vec();
        for table in tables {
            what.push(0);
            what.extend_from_slice(table.as_str().as_bytes());
        }
        what
    });
    if let Some(kept) = what.as_ref().and_then(|what| view.kept(what)).and_then(|sum| postcard::from_bytes(&sum).ok()) {
        return kept;
    }
    let mut corpus = Corpus::default();
    let mut whole = true;
    let documents = |take: &mut dyn FnMut(WordDocument) -> bool| {
        whole = scan_by_table(view, &super::TABLE_DOCUMENT, &[], tables, &mut |row| {
            if let Some(doc) = row.body::<WordDocument>() {
                take(doc);
            }
        });
    };
    // Each is judged as it is read, the rows they are of asked for ahead turn by turn where the judgement reads them.
    super::judge_entries(view, narrowing, documents, |doc: WordDocument, admitted| {
        if admitted {
            add_document(&mut corpus, doc.length);
        }
    });
    // The sum of a part is no sum to keep: the next search would be scored by it.
    if let Some(what) = what.filter(|_| whole) {
        view.keep(&what, &postcard::to_allocvec(&corpus).expect("a corpus encodes"));
    }
    corpus
}

/// The counts of every partition of `tables` (empty: every table) that the view gives, summed at
/// read time from its word documents (fourth pass): what the shared count rows held before, for a
/// caller or a test that reads counts. Behind a narrowed view, only the rows it gives are counted.
pub fn counts_in(view: &dyn View, tables: &BTreeSet<Name>) -> Vec<WordCount> {
    let mut by_partition: BTreeMap<Vec<u8>, WordCount> = BTreeMap::new();
    scan_by_table(view, &super::TABLE_DOCUMENT, &[], tables, &mut |row| {
        let Some(doc) = row.body::<WordDocument>() else { return };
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
        count.length = count.length.saturating_add(doc.total());
    });
    by_partition.into_values().collect()
}

// PORTED FROM crates/oneiron/src/bm25/scoring.rs @ fc850abbb26
/// Adds the word score (BM25F) of every admitted row that holds a term of `text` to `scores`: for
/// each term, one sum over the channels it stands in (each channel's frequency by its weight, over
/// its own length normalisation), then one saturation, times the term's weight in the corpus.
///
/// Every number is taken over admitted entries only: the document count and each channel's mean
/// length ([`corpus`]), and each term's document frequency (its admitted postings). Terms are taken
/// in their sorted order, each once, so the sum is the same on every run. Past the act's deadline no
/// posting is read any more: the scores are those of the postings read by then. Each row's score
/// stands in `scores` with the moment it was written, the last posting of it that scored.
pub(super) fn score(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    tables: &BTreeSet<Name>,
    text: &str,
    scores: &mut BTreeMap<RowKey, (f64, Moment)>,
) {
    let terms = channel_terms(text).0;
    if terms.is_empty() {
        return;
    }
    let corpus = corpus(view, narrowing, tables);
    // A channel's mean length is over the documents that have text in it; a channel no document
    // has takes no length normalisation.
    let mean = means(&corpus);
    // Only what scoring needs survives until a term's document frequency is known: the row, its
    // written moment and its two counts (the rest of a posting, its sources above all, is dropped
    // as it is read). One buffer serves every term.
    let mut postings: Vec<(RowKey, Moment, Impact)> = Vec::new();
    for term in terms.keys() {
        let term = term_id(term).to_stored();
        let scanned = |take: &mut dyn FnMut(Posting) -> bool| {
            scan_by_table(view, &TABLE_POSTING, &term, tables, &mut |row| {
                if let Some(posting) = row.body::<Posting>() {
                    take(posting);
                }
            });
        };
        super::judge_entries(view, narrowing, scanned, |posting: Posting, admitted| {
            if admitted {
                let Posting { of: IndexedRow { row, written, .. }, frequency, length } = posting;
                postings.push((row, written, Impact { frequency, length }));
            }
        });
        if postings.is_empty() {
            continue;
        }
        let weight = idf(corpus.documents, postings.len() as u64);
        for (row, written, impact) in postings.drain(..) {
            let score = contribution(impact, weight, &mean);
            if score > 0.0 {
                let (sum, last) = scores.entry(row).or_insert((0.0, written));
                *sum += score;
                *last = written;
            }
        }
    }
}

/// Maximum number of unique normalized terms counted by one [`corpus_stats`] call.
const MAX_CORPUS_STATS_TERMS: usize = 256;

/// Distinct admitted rows holding a posting for one analyzed `term` under `narrowing` and `tables`.
/// Returns `(rows, whole)` where `whole` is false if the act's deadline cut the scan.
fn term_admitted_rows(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    tables: &BTreeSet<Name>,
    term: &str,
) -> (HashSet<RowKey>, bool) {
    let prefix = term_id(term).to_stored();
    let mut whole = true;
    let mut rows = HashSet::new();
    let scanned = |take: &mut dyn FnMut(Posting) -> bool| {
        whole = scan_by_table(view, &TABLE_POSTING, &prefix, tables, &mut |row| {
            if let Some(posting) = row.body::<Posting>() {
                take(posting);
            }
        });
    };
    super::judge_entries(view, narrowing, scanned, |posting: Posting, admitted| {
        if admitted {
            rows.insert(posting.of.row);
        }
    });
    (rows, whole)
}

/// Counts admitted postings for a single analyzed `term` without allocating a set of every matching `RowKey`
/// (`TABLE_POSTING` holds at most one posting per `(term, row)`).
fn term_admitted_count(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    tables: &BTreeSet<Name>,
    term: &str,
) -> (u64, bool) {
    let prefix = term_id(term).to_stored();
    let mut whole = true;
    let mut count = 0_u64;
    let scanned = |take: &mut dyn FnMut(Posting) -> bool| {
        whole = scan_by_table(view, &TABLE_POSTING, &prefix, tables, &mut |row| {
            if let Some(posting) = row.body::<Posting>() {
                take(posting);
            }
        });
    };
    super::judge_entries(view, narrowing, scanned, |_posting: Posting, admitted| {
        if admitted {
            count = count.saturating_add(1);
        }
    });
    (count, whole)
}

/// Visibility-narrowed corpus document count (`documents`) and per-term document frequencies
/// (`term_df`).
///
/// Reuses [`corpus`] (preserving [`View::kept`] caching under `Narrowing::View`) when `inside`
/// is empty. When `inside` is non-empty, applies [`Narrowing::Inside`] so only entries inside
/// `inside` count and narrowed counts are never read from or written to [`View::kept`].
pub(crate) fn corpus_stats(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    tables: &BTreeSet<Name>,
    inside: &[Place],
    terms: &[String],
) -> WordCorpusStats {
    let effective = narrowing.inside(inside);
    let documents = corpus(view, effective, tables).documents;

    let mut unique_terms: BTreeSet<String> = BTreeSet::new();
    for term in terms {
        let normalized = term.trim().to_lowercase();
        if normalized.is_empty() {
            continue;
        }
        if !unique_terms.contains(&normalized) {
            if unique_terms.len() >= MAX_CORPUS_STATS_TERMS {
                break;
            }
            unique_terms.insert(normalized);
        }
    }

    let mut term_df = BTreeMap::new();
    for key in unique_terms {
        if view.past_deadline() {
            break;
        }
        let tokens = tokenise(&key);
        if tokens.is_empty() {
            term_df.insert(key, 0);
            continue;
        }
        let (df, whole) = if tokens.iter().any(|t| t == &key) {
            term_admitted_count(view, effective, tables, &key)
        } else {
            let parts: BTreeSet<&str> = tokens.iter().map(String::as_str).collect();
            let mut iter = parts.into_iter();
            let first = iter.next().expect("non-empty tokens");
            let (mut rows, mut whole) = term_admitted_rows(view, effective, tables, first);
            for part in iter {
                if rows.is_empty() || !whole {
                    break;
                }
                if view.past_deadline() {
                    whole = false;
                    break;
                }
                let (next, w) = term_admitted_rows(view, effective, tables, part);
                rows.retain(|row| next.contains(row));
                whole = w;
            }
            (rows.len() as u64, whole)
        };
        if !whole {
            break;
        }
        term_df.insert(key, df);
    }

    WordCorpusStats { documents, term_df }
}
