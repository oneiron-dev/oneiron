//! BM25 counts only visible documents, including derived rows. Each word
//! document contributes one length to a partition defined by table, place,
//! level and source marks (TRIAL[memory-index-2]). This avoids a count row
//! shared by unrelated writers. The packed index can reuse Store totals
//! for a fully visible facet. The scan here is independent of those totals.

use super::{IndexedRow, JudgedEntry, Narrowing, TABLE_POSTING, table_prefix};
use crate::lineage::SourceMark;
use crate::stored::Body;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use core_rows::memory::WordCorpusStats;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Row, RowKey, View};
use core_rows::words::{Corpus, Impact};
use leaf_analyzer::analyzer::{AnalyzerChannel, AnalyzerContext, MultilingualAnalyzer, Token};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::hash::Hash;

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

impl JudgedEntry for Posting {
    fn of(&self) -> &IndexedRow {
        &self.of
    }
}

impl JudgedEntry for WordDocument {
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

/// Partition totals are computed at read time. The legacy [`super::TABLE_COUNT`]
/// table stays declared and empty.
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

// TRIAL[memory-index-7]: portable analysis keeps terms identical on every machine,
// independent of local dictionaries (ME28).
static ANALYZER: std::sync::LazyLock<MultilingualAnalyzer> = std::sync::LazyLock::new(MultilingualAnalyzer::portable);

fn tokens(text: &str) -> impl Iterator<Item = Token> {
    let mut tokens = Vec::new();
    ANALYZER.analyze(text, &AnalyzerContext::for_index(), &mut tokens);
    tokens.into_iter()
}

fn indexed_tokens(text: &str) -> impl Iterator<Item = (usize, Token)> {
    tokens(text).filter_map(|token| {
        let channel = usize::from(token.channel.field_id());
        (channel < CHANNELS.len()).then_some((channel, token))
    })
}

/// BM25 sums in lexical term order, independent of fingerprint order.
pub(super) fn query_terms(text: &str) -> impl ExactSizeIterator<Item = Id> {
    let terms: BTreeSet<_> = indexed_tokens(text).map(|(_, token)| token.term).collect();
    terms.into_iter().map(|term| term_id(&term))
}

// PORTED FROM crates/oneiron/src/store/text_index/index.rs @ fc850abbb26
/// The word rule, version 2: the terms of a text are the multilingual analyzer's surface tokens
/// and, for text written without spaces (Japanese, Chinese, Korean), its character n-grams. The
/// same rule cuts a row's text and a query's words. A change of this rule changes matching and
/// means every word index is made again.
pub fn tokenise(text: &str) -> Vec<String> {
    tokens(text)
        .filter(|t| matches!(t.channel, AnalyzerChannel::Surface | AnalyzerChannel::CjkNgram))
        .map(|t| t.term.into())
        .collect()
}

/// The text as the word index holds it: each term with how often it stands in each channel, and
/// the text's length in each channel (the analyzer says which of its tokens count in a length).
/// The same rule reads a row's text and a query's words.
pub fn channel_terms(text: &str) -> (BTreeMap<String, ByChannel>, ByChannel) {
    let (mut terms, mut length) = (BTreeMap::new(), ByChannel::default());
    for (c, token) in indexed_tokens(text) {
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

pub(super) fn corpus_key<N: Borrow<Name>>(tables: &BTreeSet<N>) -> Vec<u8> {
    let mut key = b"memory.index.words.corpus".to_vec();
    for table in tables {
        let name: &Name = table.borrow();
        key.push(0);
        key.extend_from_slice(name.as_str().as_bytes());
    }
    key
}

struct WordScan<'a> {
    view: &'a dyn View,
    narrowing: Narrowing<'a>,
    tables: &'a BTreeSet<Name>,
}

impl WordScan<'_> {
    fn admitted<T: JudgedEntry + Serialize + DeserializeOwned>(
        &self,
        table: &Name,
        prefix: &[u8],
        mut each: impl FnMut(T),
    ) -> bool {
        let mut whole = true;
        let entries = |take: &mut dyn FnMut(T) -> bool| {
            whole = scan_by_table(self.view, table, prefix, self.tables, &mut |row| {
                if let Some(entry) = row.body::<T>() {
                    take(entry);
                }
            });
        };
        super::judge_entries(self.view, self.narrowing, entries, |entry, admitted| {
            if admitted {
                each(entry);
            }
        });
        whole
    }

    fn documents(&self, each: impl FnMut(WordDocument)) -> bool {
        self.admitted(&super::TABLE_DOCUMENT, &[], each)
    }

    /// Scores can use the admitted prefix of a scan. A frequency needs the complete scan.
    fn postings(&self, term: &Id, each: impl FnMut(Posting)) -> bool {
        self.admitted(&TABLE_POSTING, &term.to_stored(), each)
    }

    // TRIAL[memory-25]: only a complete, unrestricted sum for the narrowed view
    // can be reused. A scope or an explicit set of places changes the corpus.
    fn corpus(&self) -> Corpus {
        let key = matches!(self.narrowing, Narrowing::View).then(|| corpus_key(self.tables));
        if let Some(kept) = key
            .as_ref()
            .and_then(|key| self.view.kept(key))
            .and_then(|sum| postcard::from_bytes(&sum).ok())
        {
            return kept;
        }
        let mut corpus = Corpus::default();
        let whole = self.documents(|doc| add_document(&mut corpus, doc.length));
        if let Some(key) = key.filter(|_| whole) {
            self.view.keep(&key, &postcard::to_allocvec(&corpus).expect("a corpus encodes"));
        }
        corpus
    }
}

/// Partition counts over the rows this view gives, for all tables when `tables` is empty.
pub fn counts_in(view: &dyn View, tables: &BTreeSet<Name>) -> Vec<WordCount> {
    let scan = WordScan { view, narrowing: Narrowing::View, tables };
    let mut by_partition = BTreeMap::new();
    scan.documents(|doc| {
        let length = doc.total();
        let of = doc.of;
        let count = by_partition.entry(partition_key_of(&of)).or_insert(WordCount {
            table: of.row.table,
            place: of.place,
            level: of.level,
            sources: of.sources,
            documents: 0,
            length: 0,
        });
        count.documents = count.documents.saturating_add(1);
        count.length = count.length.saturating_add(length);
    });
    by_partition.into_values().collect()
}

// PORTED FROM crates/oneiron/src/bm25/scoring.rs @ fc850abbb26
/// BM25F saturates the weighted channel sum once per term. On a deadline
/// the admitted postings so far still score. The last scoring posting
/// supplies the moment used to break ties.
pub(super) fn score(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    tables: &BTreeSet<Name>,
    text: &str,
    scores: &mut BTreeMap<RowKey, (f64, Moment)>,
) {
    let terms = query_terms(text);
    if terms.len() == 0 {
        return;
    }
    let scan = WordScan { view, narrowing, tables };
    let corpus = scan.corpus();
    let mean = means(&corpus);
    // Source marks may dwarf the score inputs for a common term.
    let mut postings: Vec<(RowKey, Moment, Impact)> = Vec::new();
    for term in terms {
        scan.postings(&term, |posting| {
            let Posting { of, frequency, length } = posting;
            postings.push((of.row, of.written, Impact { frequency, length }));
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

pub(super) enum Term<'a> {
    Exact(&'a str),
    All(BTreeSet<String>),
}

impl Term<'_> {
    /// A posting is unique per (term, row). For compound terms, intersect by row
    /// even when an older index splits a row across multiple documents.
    pub(super) fn count<K: Eq + Hash>(
        self,
        view: &dyn View,
        mut postings: impl FnMut(&Id, &mut dyn FnMut(K)) -> Option<()>,
    ) -> Option<u64> {
        let parts = match self {
            Term::Exact(word) => {
                let mut df = 0u64;
                postings(&term_id(word), &mut |_| df = df.saturating_add(1))?;
                return Some(df);
            }
            Term::All(parts) => parts,
        };
        let mut rows: Option<HashSet<K>> = None;
        for part in parts {
            if rows.is_some() && view.past_deadline() {
                return None;
            }
            let mut next = HashSet::new();
            postings(&term_id(&part), &mut |row| {
                if rows.as_ref().is_none_or(|previous| previous.contains(&row)) {
                    next.insert(row);
                }
            })?;
            if next.is_empty() {
                return Some(0);
            }
            rows = Some(next);
        }
        Some(rows.map_or(0, |rows| rows.len() as u64))
    }
}

/// Limit in request order, then answer in key order. A cut scan invalidates
/// the current frequency and leaves all earlier, complete frequencies intact.
pub(super) fn term_frequencies(
    view: &dyn View,
    terms: &[String],
    mut count: impl FnMut(Term<'_>) -> Option<u64>,
) -> BTreeMap<String, u64> {
    const MAX_CORPUS_STATS_TERMS: usize = 256;
    let mut keys = BTreeSet::new();
    for term in terms {
        let key = term.trim().to_lowercase();
        if !key.is_empty() && keys.insert(key) && keys.len() == MAX_CORPUS_STATS_TERMS {
            break;
        }
    }
    let mut term_df = BTreeMap::new();
    for key in keys {
        if view.past_deadline() {
            break;
        }
        let tokens = tokenise(&key);
        let df = if tokens.is_empty() {
            Some(0)
        } else if tokens.contains(&key) {
            count(Term::Exact(&key))
        } else {
            count(Term::All(tokens.into_iter().collect()))
        };
        let Some(df) = df else { break };
        term_df.insert(key, df);
    }
    term_df
}

/// Apply the same place restriction to the corpus and all posting scans.
pub(crate) fn corpus_stats(
    view: &dyn View,
    narrowing: Narrowing<'_>,
    tables: &BTreeSet<Name>,
    inside: &[Place],
    terms: &[String],
) -> WordCorpusStats {
    let scan = WordScan { view, narrowing: narrowing.inside(inside), tables };
    let documents = scan.corpus().documents;
    let term_df = term_frequencies(view, terms, |term| {
        term.count(view, |id, add| {
            scan.postings(id, |posting| add(posting.of.row)).then_some(())
        })
    });
    WordCorpusStats { documents, term_df }
}
