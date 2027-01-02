//! The words of the vault's rows, kept packed. Memory writes ONE row for the words of an indexed row, its list
//! (`memory.index.row`); a posting for each of its terms and its word document follow from that one row, and a vault
//! of long turns would hold about 170 rows a turn if each were kept as a row (nine tenths of the store's memory). Here
//! a list is a [`Doc`]: the terms by their number in one [`Dictionary`], a frequency in four bytes each. The rows that
//! follow from it are made when a view reads them ([`Words::get`], [`Words::scan`]), byte for byte the rows Memory
//! wrote before, so a reader cannot tell. Postings and documents written one by one (a vault of before the lists
//! held the words, a test) are taken in the same way: a `Doc` that grows by a term a put.
//!
//! Like `filed`, all of this belongs to the moment: it shares its unchanged parts with the moments before and after it,
//! and a commit costs what it writes. The inverted index a search reads is a list of [`Segment`]s that never change,
//! each over a stretch of documents; the newest documents (fewer than [`RECENT`]) are read one by one. So a write files
//! nothing in it, and every 256th write makes one small segment.
//!
//! On the journal the documents a compaction wrote lie in the file of the words ([`paged`]) and are read from it as
//! they are asked for; in memory are the columns and the sums of all of them, and the documents written since.
//!
//! The counts of a search ([`Facet`]) are summed as documents come and go. A change of the indexed row or of a row
//! beside it (its holders, its lineage), also one that arrives after its words, and a kind whose reader rule changed,
//! move the documents of that row to another facet and write no row.

use crate::held::key_heap;
use crate::kinds::{KindDecl, ReaderRule};
use crate::pages::file::Unread;
use crate::pages::stand::Fault;
use crate::rows::{Kept, KeptRows};
use crate::shared::{Chunks, Held, SharedMap};
use crate::{Row, RowKey, Stamp};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::memory::{TABLE_CLAIM, TABLE_EDGE, TABLE_ENTITY, TABLE_HOLDERS, TABLE_RECORD};
use core_rows::readers::Readers;
use core_rows::scope::{Moment, Place};
use core_rows::words::{
    ByChannel, Corpus, Counted, Counts, Facet, Impact, LARGE, Lot, NO_FACET, Newest, PAGE, Page, Run, TABLE_DOCUMENT,
    TABLE_LINEAGE, TABLE_LIST, TABLE_POSTING, WordIndex, packed, partition_key, unpacked,
};
use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};

mod agree;
mod paged;
mod segment;
mod write;
pub(crate) use paged::WORDS_PIECE_BYTES;
use paged::Base;
use segment::Segment;

/// The table of kinds of the moment (`State::kinds`).
type Kinds = BTreeMap<Name, KindDecl>;

/// This many documents are read one by one before a segment is made of them.
const RECENT: u32 = 256;
/// The bytes of a term's id at the head of a posting's key.
const TERM: usize = 33;
/// So many documents of the file are asked for together where many are wanted.
const TOLD_TOGETHER: usize = 256;
/// A walk over the documents asks whether it goes on each time it went through this many.
const WALK_LOOK: u64 = 1_024;

// ---------------------------------------------------------------------------------------------
// The bodies, as Memory writes them (positional)
// ---------------------------------------------------------------------------------------------

/// What every index row begins with, Memory's `IndexedRow`: the indexed row, its place, when it was written, its
/// level, the marks of its sources.
pub(crate) type Header = (RowKey, Place, Moment, u8, Vec<Mark>);

// The two cases of Memory's SourceMark on the wire. Only the place and level
// of a Seen mark enter a facet; the moment still lives in each posting.
#[derive(Clone, Debug, PartialEq, serde::Deserialize, serde::Serialize)]
pub(crate) enum Mark {
    Seen { place: Place, written: Moment, level: u8 },
    Unknown,
}

/// A list as Memory writes it (`RowEntries`): the header, the terms, the length over all channels, the edges, whether
/// the row has a text to make a vector of, and the words.
type ListBody = (Header, Vec<Id>, Option<u32>, Vec<(Id, Id)>, bool, Option<Counted>);

fn bytes_of<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("an index row encodes")
}

/// The value `body` is the one form of; `None` when it reads as none, or as one that is written otherwise.
fn whole<T: serde::Serialize + serde::de::DeserializeOwned>(body: &[u8]) -> Option<T> {
    let value: T = postcard::from_bytes(body).ok()?;
    (bytes_of(&value) == body).then_some(value)
}

/// A row key inside an index key: the table's name, a zero byte, the key.
pub(crate) fn encoded(row: &RowKey) -> Vec<u8> {
    let table = row.table.as_str().as_bytes();
    let mut out = Vec::with_capacity(table.len() + 1 + row.key.len());
    out.extend_from_slice(table);
    out.push(0);
    out.extend_from_slice(&row.key);
    out
}

// ---------------------------------------------------------------------------------------------
// The dictionary
// ---------------------------------------------------------------------------------------------

fn has_duplicate_terms(terms: &[Id]) -> bool {
    if terms.len() <= 16 {
        for (i, term) in terms.iter().enumerate().skip(1) {
            if terms[..i].contains(term) {
                return true;
            }
        }
        return false;
    }
    let mut unique = std::collections::HashSet::with_capacity_and_hasher(
        terms.len(),
        BuildHasherDefault::<OfAnId>::default(),
    );
    terms.iter().any(|term| !unique.insert(*term))
}

/// The hash of an id is its own first bytes: an id is a hash already.
#[derive(Default)]
struct OfAnId(u64);

impl Hasher for OfAnId {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        if let Some(first) = bytes.first_chunk::<8>() {
            self.0 = u64::from_le_bytes(*first);
        }
    }
    fn write_u8(&mut self, _: u8) {}
    fn write_usize(&mut self, _: usize) {}
}

/// Every term this open store has met, numbered in the order it met them. It only grows, so a number says the same term
/// in every moment and all of them share the one dictionary. A term is its fingerprint, never its text.
#[derive(Default)]
struct Dictionary(RwLock<Terms>);

#[derive(Default)]
struct Terms {
    ids: Vec<Id>,
    numbers: HashMap<Id, u32, BuildHasherDefault<OfAnId>>,
}

impl Dictionary {
    fn read(&self) -> std::sync::RwLockReadGuard<'_, Terms> {
        self.0.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn number(&self, term: &Id) -> Option<u32> {
        self.read().numbers.get(term).copied()
    }

    /// The numbers of `terms`, each given one when it has none.
    fn numbers(&self, terms: &[Id]) -> Vec<u32> {
        self.numbers_after(terms, self.known(terms))
    }

    /// A number once given never changes. Openers can look it up, but leave new terms
    /// unnumbered until the caller reaches them in file order.
    fn known(&self, terms: &[Id]) -> Vec<u32> {
        let known = self.read();
        terms
            .iter()
            .map(|term| known.numbers.get(term).copied().unwrap_or(u32::MAX))
            .collect()
    }

    fn numbers_after(&self, terms: &[Id], mut out: Vec<u32>) -> Vec<u32> {
        if out.contains(&u32::MAX) {
            let mut known = self.0.write().unwrap_or_else(PoisonError::into_inner);
            for (term, number) in terms.iter().zip(&mut out).filter(|(_, number)| **number == u32::MAX) {
                let next = u32::try_from(known.ids.len()).expect("fewer than four thousand million terms");
                *number = *known.numbers.entry(*term).or_insert(next);
                if *number == next {
                    known.ids.push(*term);
                }
            }
        }
        out
    }

    fn len(&self) -> usize {
        self.read().ids.len()
    }
}

// ---------------------------------------------------------------------------------------------
// One document
// ---------------------------------------------------------------------------------------------

/// The words of one row, from one commit.
#[derive(Clone)]
pub(crate) struct Doc {
    of: Header,
    /// What the index rows it stands for carry beside their body: the act that wrote them, their readers, their
    /// commit. Their place is the header's, or they are not packed.
    stamp: Stamp,
    readers: Option<Readers>,
    seq: u64,
    length: ByChannel,
    /// The terms by their number, in the order of the list, and the frequency of each, packed.
    terms: Vec<u32>,
    frequency: Vec<u32>,
    /// The frequencies too large to pack, by their place in `terms`.
    large: Vec<(u32, ByChannel)>,
    /// `Some`: the whole list of the row, its word document with it. `None`: postings that came as rows of their own.
    list: Option<Rest>,
    /// The key of a word document that came as a row of its own and is kept as one: this `Doc` is its count alone.
    document: Option<Box<RowKey>>,
}

/// What a list holds beside the words.
#[derive(Clone)]
struct Rest {
    edges: Vec<(Id, Id)>,
    text: bool,
}

impl Doc {
    /// True when it counts as a word document in the corpus.
    fn counts(&self) -> bool {
        self.list.is_some() || self.document.is_some()
    }

    /// True when `other` is of the same act and header: postings of both are one document's.
    fn of_one_write(&self, other: &Doc) -> bool {
        self.list.is_none() && self.document.is_none() && self.seq == other.seq && self.of == other.of && self.stamp == other.stamp && self.readers == other.readers && self.length == other.length
    }

    fn frequency_at(&self, at: usize) -> ByChannel {
        match self.frequency[at] {
            LARGE => {
                let found = self.large.iter().find(|(place, _)| *place as usize == at);
                found.expect("a large frequency is listed").1
            }
            packed => unpacked(packed),
        }
    }

    fn push(&mut self, term: u32, frequency: ByChannel) {
        self.terms.push(term);
        self.push_frequency(frequency);
    }

    fn push_frequency(&mut self, frequency: ByChannel) {
        let at = self.frequency.len() as u32;
        self.frequency.push(packed(&frequency).unwrap_or_else(|| {
            self.large.push((at, frequency));
            LARGE
        }));
    }

    fn take(&mut self, at: usize) {
        self.terms.remove(at);
        self.frequency.remove(at);
        self.large.retain(|(place, _)| *place as usize != at);
        for (place, _) in self.large.iter_mut().filter(|(place, _)| *place as usize > at) {
            *place -= 1;
        }
    }

    fn position(&self, term: u32) -> Option<usize> {
        self.terms.iter().position(|t| *t == term)
    }

    fn row(&self, kind: Name, body: Vec<u8>) -> Row {
        Row::new(kind, self.of.1, self.stamp, body).with_readers(self.readers.clone())
    }

    fn posting(&self, at: usize) -> Row {
        self.posting_of(self.frequency_at(at))
    }

    fn posting_of(&self, frequency: ByChannel) -> Row {
        self.row(TABLE_POSTING, bytes_of(&(&self.of, frequency, self.length)))
    }

    fn word_document(&self) -> Row {
        self.row(TABLE_DOCUMENT, bytes_of(&(&self.of, self.length)))
    }

    fn document_key(&self) -> Vec<u8> {
        document_key(&self.of)
    }

    /// True when this is the count of the word document `kept` at `key`: that row is the one this makes, its place, its
    /// stamp and its readers with it, of the same commit.
    fn is_count_of(&self, key: &RowKey, kept: &Kept) -> bool {
        self.document.as_deref() == Some(key)
            && kept.seq == self.seq
            && kept.row == self.word_document()
            && document_read(key, &kept.row).is_some()
    }

    /// The whole list with the words in it, as Memory writes it.
    fn list_row(&self, dictionary: &Dictionary) -> Option<Row> {
        self.list.as_ref()?;
        let frequency = (0..self.terms.len()).map(|at| self.frequency_at(at)).collect();
        self.list_holding(dictionary, Some(Counted { length: self.length, frequency }))
    }

    /// The whole list with `counted` in the place of the words; `None` where the postings and the word document stand
    /// as rows of their own.
    fn list_holding(&self, dictionary: &Dictionary, counted: Option<Counted>) -> Option<Row> {
        let rest = self.list.as_ref()?;
        let known = dictionary.read();
        let terms: Vec<Id> = self.terms.iter().map(|term| known.ids[*term as usize]).collect();
        drop(known);
        let sum = Some(total(self.length));
        let body = bytes_of(&(&self.of, terms, sum, &rest.edges, rest.text, counted));
        Some(self.row(TABLE_LIST, body))
    }

    fn bytes(&self) -> usize {
        let marks = self.of.4.capacity() * std::mem::size_of::<Mark>();
        let edges = self.list.as_ref().map_or(0, |rest| rest.edges.capacity() * std::mem::size_of::<(Id, Id)>());
        std::mem::size_of::<Doc>() + 16 + key_heap(&self.of.0) + marks + edges + 4 * (self.terms.capacity() + self.frequency.capacity())
    }
}

/// A checked list with its frequencies packed, awaiting term numbers in file order.
pub(crate) struct ListRead {
    doc: Doc,
    ids: Vec<Id>,
    known: Vec<u32>,
}

impl ListRead {
    fn of(key: &RowKey, row: &Row, seq: u64) -> Option<Self> {
        let (of, ids, sum, edges, text, counted) = whole::<ListBody>(&row.body)?;
        let counted = counted?;
        let fits = row.kind == TABLE_LIST
            && row.place == of.1
            && encoded(&of.0) == key.key
            && ids.len() == counted.frequency.len()
            && sum == Some(total(counted.length));
        if !fits || has_duplicate_terms(&ids) {
            return None;
        }
        let mut doc = Doc {
            list: Some(Rest { edges, text }),
            ..Doc::empty(of, row, seq, counted.length)
        };
        doc.frequency.reserve_exact(ids.len());
        for frequency in counted.frequency {
            doc.push_frequency(frequency);
        }
        Some(Self {
            doc,
            ids,
            known: Vec::new(),
        })
    }

    fn numbered(mut self, dictionary: &Dictionary) -> Doc {
        self.doc.terms = if self.known.is_empty() {
            dictionary.numbers(&self.ids)
        } else {
            dictionary.numbers_after(&self.ids, self.known)
        };
        self.doc
    }
}

/// The read-only view of the dictionary shared by the openers.
pub(crate) struct ListReader(Arc<Dictionary>);

impl ListReader {
    pub fn read(&self, key: &RowKey, row: &Row, seq: u64) -> Option<ListRead> {
        let mut list = ListRead::of(key, row, seq)?;
        list.known = self.0.known(&list.ids);
        Some(list)
    }
}

/// The length over all channels, as a list keeps it.
fn total(length: ByChannel) -> u32 {
    length.into_iter().fold(0u32, u32::saturating_add)
}

/// The parts of a posting's key: its term, the encoded key of its row.
fn posting_parts(key: &[u8]) -> Option<(Id, &[u8])> {
    let (term, row) = key.split_at_checked(TERM)?;
    Some((Id::from_stored(term)?, row))
}

/// The key of the word document of a row with this header.
fn document_key((row, place, _, level, marks): &Header) -> Vec<u8> {
    let sources = (!marks.is_empty()).then(|| bytes_of(marks));
    let mut key = partition_key(&row.table, place, *level, sources.as_deref());
    key.extend(encoded(row));
    key
}

/// What a word document that is a row of its own says; `None` when it does not read as one Memory writes: another kind,
/// a place or a key that is not the one of its header, bytes that are not the one form of what they hold.
fn document_read(key: &RowKey, row: &Row) -> Option<(Header, ByChannel)> {
    let (of, length) = whole::<(Header, ByChannel)>(&row.body)?;
    let fits = row.kind == TABLE_DOCUMENT
        && row.place == of.1
        && key.table == TABLE_DOCUMENT
        && key.key == document_key(&of);
    fits.then_some((of, length))
}

/// The encoded key of the row a word document's key ends with.
fn row_of_document_key(key: &[u8]) -> Option<&[u8]> {
    let zero = key.iter().position(|b| *b == 0)?;
    let (_, rest) = postcard::take_from_bytes::<Place>(&key[zero + 1..]).ok()?;
    let rest = rest.get(1..)?;
    match rest.first()? {
        0 => rest.get(1 + TERM..),
        _ => Some(rest),
    }
}

// ---------------------------------------------------------------------------------------------
// Which facet a document counts in
// ---------------------------------------------------------------------------------------------

#[derive(Clone, PartialEq)]
struct Guard {
    kind: Option<Name>,
    held_by: Option<Id>,
    individual: bool,
}

impl Guard {
    /// What the rows of the moment say of the row at `key` now.
    fn read(key: &RowKey, kinds: Option<&Kinds>, rows: &KeptRows) -> Self {
        let (row_kept, bytes) = (rows.get(key), bytes_of(key));
        let holders_kept = rows.get(&RowKey::new(TABLE_HOLDERS, bytes.clone()));
        let lineage_kept = rows.get(&RowKey::new(TABLE_LINEAGE, bytes));
        let row = row_kept.as_deref().map(|kept| &kept.row);
        let holders = holders_kept.as_deref().map(|kept| &kept.row);
        let lineage = lineage_kept.as_deref().map(|kept| &kept.row);
        // A row whose kind declares `Holders` is held with no list too (Memory's
        // `is_held`): filed by its writer, as a listed row is, never open.
        let held = holders.or(row.filter(|r| rule_of(kinds, &r.kind) == Some(ReaderRule::Holders)));
        Self {
            kind: row.map(|r| r.kind.clone()),
            held_by: held.map(|h| row.unwrap_or(h).stamp.who),
            // Only Memory can judge a standing lineage (including kept sources).
            individual: lineage.is_some() || row.is_some_and(|r| r.readers.is_some()),
        }
    }

    /// The facet of `doc`; `None` when a source of it is unknown: it is in no count.
    fn facet(&self, doc: &Doc) -> Option<Facet> {
        let (key, place, _, level, sources) = &doc.of;
        let marks = sources.iter().map(|mark| match mark {
            Mark::Seen { place, level, .. } => Some((*place, *level)),
            Mark::Unknown => None,
        });
        Some(Facet {
            ground: (key.table.clone(), *place, *level),
            sources: marks.collect::<Option<_>>()?,
            kind: self.kind.clone(),
            held_by: self.held_by,
            individual: self.individual || doc.readers.is_some(),
        })
    }
}

/// The reader rule the table of kinds declares for `kind`, as `View::kind_of` reads it.
fn rule_of(kinds: Option<&Kinds>, kind: &Name) -> Option<ReaderRule> {
    kinds?.get(kind).map(|decl| decl.readers)
}

/// A facet with what its documents sum to; it goes with its last document or posting.
#[derive(Clone, Default, serde::Deserialize, serde::Serialize)]
struct Sum {
    corpus: Corpus,
    docs: u64,
}

// ---------------------------------------------------------------------------------------------
// The words of a moment
// ---------------------------------------------------------------------------------------------

/// 256 documents in memory.
type DocPage = [Option<Arc<Doc>>; PAGE];

/// What was changed after a compaction took the words to write them: what stays over the file it makes.
#[derive(Clone)]
struct Since {
    /// The documents under this number are in the file it writes.
    next: u32,
    killed: SharedMap<u32, ()>,
    touched: SharedMap<Vec<u8>, bool>,
    dirty: bool,
}

/// What is said of a document beside its words, wherever it lies.
struct Said {
    doc: Arc<Doc>,
    terms: usize,
}

pub(crate) struct Words {
    /// The terms of the documents in memory.
    dictionary: Arc<Dictionary>,
    /// What a search reads of every document, those of the file too.
    columns: Chunks<Arc<Page>>,
    /// The documents in memory, from the page `docs_from` on.
    docs: Chunks<Arc<DocPage>>,
    docs_from: usize,
    /// The number the next document gets.
    next: u32,
    segments: Arc<Vec<Arc<Segment>>>,
    /// The documents from this number on are in no segment yet.
    through: u32,
    /// The documents in memory of each row, by its encoded key; one, but for a row whose postings came apart.
    by_row: SharedMap<Vec<u8>, Vec<u32>>,
    facets: SharedMap<Facet, u32>,
    sums: SharedMap<u32, (Facet, Sum)>,
    next_facet: u32,
    kinds: SharedMap<(Name, Place, Name), u64>,
    /// Index rows that read as none: a search cannot go by these words while there is one.
    unusable: usize,
    /// `Some`: the inverted index was let go ([`Words::let_go`]) and no segment is made until it is made again
    /// ([`Words::make_again`]). A search reads the documents one by one meanwhile, while they are no more than
    /// this many.
    away: Option<u64>,
    /// How many rows it stands for: postings, then whole lists (each with its word document).
    postings: usize,
    lists: usize,
    /// How many documents there are, and how many of them are the count of a word document kept as a row.
    standing: u64,
    kept_documents: u64,
    /// The file of the words, which holds the documents under `base.next`; `None`: all are in memory.
    base: Option<Arc<Base>>,
    /// The documents of the file that have gone since.
    killed: SharedMap<u32, ()>,
    /// The rows the file says something else of than the moment: `true`, of their documents; `false`, of their facet
    /// alone.
    touched: SharedMap<Vec<u8>, bool>,
    /// True when the words are not what the file says.
    dirty: bool,
    since: Option<Since>,
    /// True for words read whole from a file that holds them in the form of before: the next image is due.
    upgrade: bool,
    /// Where a read of the file that fails is noted: the moment's own cell.
    fault: Fault,
    /// Numbers of no document whose columns a write found not to be empty, as an older build left them: the file it
    /// wrote holds nothing there, and the words that come to stand on it forget it too ([`Words::stand_on`]). Shared
    /// with the copy that is written; a number that has gone is never given again.
    holes: Arc<Mutex<Vec<u32>>>,
    /// Each facet as [`Counts`], made at the first ask.
    views: OnceLock<Vec<(Facet, FacetCounts)>>,
}

impl Clone for Words {
    fn clone(&self) -> Self {
        Words {
            dictionary: self.dictionary.clone(),
            columns: self.columns.clone(),
            docs: self.docs.clone(),
            docs_from: self.docs_from,
            next: self.next,
            segments: self.segments.clone(),
            through: self.through,
            by_row: self.by_row.clone(),
            facets: self.facets.clone(),
            sums: self.sums.clone(),
            next_facet: self.next_facet,
            kinds: self.kinds.clone(),
            unusable: self.unusable,
            away: self.away,
            postings: self.postings,
            lists: self.lists,
            standing: self.standing,
            kept_documents: self.kept_documents,
            base: self.base.clone(),
            killed: self.killed.clone(),
            touched: self.touched.clone(),
            dirty: self.dirty,
            since: self.since.clone(),
            upgrade: self.upgrade,
            fault: self.fault.clone(),
            holes: self.holes.clone(),
            views: OnceLock::new(),
        }
    }
}

impl Default for Words {
    fn default() -> Self {
        Words {
            dictionary: Arc::default(),
            columns: Chunks::default(),
            docs: Chunks::default(),
            docs_from: 0,
            next: 0,
            segments: Arc::default(),
            through: 0,
            by_row: SharedMap::default(),
            facets: SharedMap::default(),
            sums: SharedMap::default(),
            next_facet: 0,
            kinds: SharedMap::default(),
            unusable: 0,
            away: None,
            postings: 0,
            lists: 0,
            standing: 0,
            kept_documents: 0,
            base: None,
            killed: SharedMap::default(),
            touched: SharedMap::default(),
            dirty: false,
            since: None,
            upgrade: false,
            fault: Fault::default(),
            holes: Arc::default(),
            views: OnceLock::new(),
        }
    }
}

/// Memory's own tables: a search asks which kinds stand in them at a place ([`WordIndex::kinds_at`]).
const CONTENT: [Name; 4] = [TABLE_ENTITY, TABLE_RECORD, TABLE_EDGE, TABLE_CLAIM];

/// True for the tables whose rows [`Words`] may stand for.
pub(crate) fn is_word_table(table: &Name) -> bool {
    *table == TABLE_POSTING || *table == TABLE_LIST || *table == TABLE_DOCUMENT
}

/// True for the tables whose rows follow from a list: none is written where the list holds the words.
pub(crate) fn follows_from_a_list(table: &Name) -> bool {
    *table == TABLE_POSTING || *table == TABLE_DOCUMENT
}

/// What a put of an index row came to.
pub(crate) enum Taken {
    /// It is in the words; no row is kept.
    Packed,
    /// The row is kept as it is.
    Keep,
}

impl Words {
    /// The document `number`, when it is in memory.
    fn here(&self, number: u32) -> Option<&Arc<Doc>> {
        let page = self.docs.get((number as usize / PAGE).checked_sub(self.docs_from)?)?;
        page[number as usize % PAGE].as_ref()
    }

    /// Document `number` in memory, to change or take out.
    fn here_mut(&mut self, number: u32) -> Option<&mut Option<Arc<Doc>>> {
        self.here(number)?;
        let page = self.docs.make_mut(number as usize / PAGE - self.docs_from);
        Some(&mut Arc::make_mut(page)[number as usize % PAGE])
    }

    /// The documents of `row` in memory, in their order.
    fn docs_here(&self, row: &[u8]) -> &[u32] {
        self.by_row.get(row).map_or(&[], Vec::as_slice)
    }

    /// Every document of `row`, in their order: those of the file come first.
    fn docs_of(&self, row: &[u8]) -> Cow<'_, [u32]> {
        let here = self.docs_here(row);
        let mut docs = self.docs_below(row);
        if docs.is_empty() {
            return Cow::Borrowed(here);
        }
        docs.extend_from_slice(here);
        Cow::Owned(docs)
    }

    /// The document in memory of `row` that is its whole list.
    fn list_here(&self, row: &[u8]) -> Option<(u32, &Arc<Doc>)> {
        self.docs_here(row).iter().filter_map(|n| Some((*n, self.here(*n)?))).find(|(_, doc)| doc.list.is_some())
    }

    /// The number of the document of `row` that is its whole list.
    fn list_of(&self, row: &[u8]) -> Option<u32> {
        let below = || {
            self.docs_below(row)
                .into_iter()
                .find(|n| self.told(*n).is_some_and(|told| told.doc.list.is_some()))
        };
        self.list_here(row).map(|(number, _)| number).or_else(below)
    }

    /// The document in memory of `row` that holds a posting of `term` (the newest, should there be two), and the
    /// posting's place.
    fn posting_here(&self, row: &[u8], term: &Id) -> Option<(u32, &Arc<Doc>, usize)> {
        let term = self.dictionary.number(term)?;
        let docs = self.docs_here(row).iter().rev().filter_map(|n| Some((*n, self.here(*n)?)));
        docs.into_iter().find_map(|(n, doc)| doc.position(term).map(|at| (n, doc, at)))
    }

    // --- the rows it stands for

    /// The row at `key` of a word table, made from the words, and the commit that wrote it.
    pub fn get(&self, key: &RowKey) -> Option<(Row, u64)> {
        self.get_here(key).or_else(|| self.get_below(key))
    }

    fn get_here(&self, key: &RowKey) -> Option<(Row, u64)> {
        if key.table == TABLE_POSTING {
            let (term, row) = posting_parts(&key.key)?;
            let (_, doc, at) = self.posting_here(row, &term)?;
            Some((doc.posting(at), doc.seq))
        } else if key.table == TABLE_LIST {
            let (_, doc) = self.list_here(&key.key)?;
            Some((doc.list_row(&self.dictionary)?, doc.seq))
        } else {
            let (_, doc) = self.list_here(row_of_document_key(&key.key)?)?;
            (doc.document_key() == key.key).then(|| (doc.word_document(), doc.seq))
        }
    }

    /// The rows of `table` it stands for whose key begins with `prefix` and that `within` takes, in key order.
    pub fn scan(&self, table: &Name, prefix: &[u8], within: &dyn Fn(&[u8]) -> bool) -> Vec<(Vec<u8>, Row)> {
        let mut out = self.scan_here(table, prefix, within);
        if self.base.is_some() {
            out.extend(self.scan_below(table, prefix, within));
            out.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        }
        out
    }

    /// The rows of [`Words::scan`] that the documents in memory give.
    fn scan_here(&self, table: &Name, prefix: &[u8], within: &dyn Fn(&[u8]) -> bool) -> Vec<(Vec<u8>, Row)> {
        let mut out = Vec::new();
        if *table == TABLE_POSTING {
            let mut give = |term: &Id, doc: &Doc, at: usize| {
                let mut key = term.to_stored().to_vec();
                key.extend(encoded(&doc.of.0));
                if key.starts_with(prefix) && within(&key) {
                    out.push((key, doc.posting(at)));
                }
            };
            if let Some(term) = prefix.get(..TERM) {
                let Some(term) = Id::from_stored(term) else { return Vec::new() };
                let Some(number) = self.dictionary.number(&term) else { return Vec::new() };
                for lot in self.lots_here(number) {
                    for doc in lot.documents.iter().filter_map(|n| self.here(*n)) {
                        give(&term, doc, doc.position(number).expect("a posting's document holds its term"));
                    }
                }
            } else {
                let ids = self.dictionary.read();
                for (_, doc) in self.docs() {
                    for (at, term) in doc.terms.iter().enumerate() {
                        give(&ids.ids[*term as usize], doc, at);
                    }
                }
            }
            out.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        } else if *table == TABLE_LIST {
            for (row, docs) in self
                .by_row
                .range_from(prefix)
                .take_while(|(row, _)| row.starts_with(prefix))
            {
                let list = docs
                    .iter()
                    .filter_map(|n| self.here(*n))
                    .find_map(|doc| doc.list_row(&self.dictionary));
                if let Some(list) = list.filter(|_| within(row)) {
                    out.push((row.clone(), list));
                }
            }
        } else if *table == TABLE_DOCUMENT {
            for (_, doc) in self.docs().filter(|(_, doc)| doc.list.is_some()) {
                let key = doc.document_key();
                if key.starts_with(prefix) && within(&key) {
                    out.push((key, doc.word_document()));
                }
            }
            out.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        }
        out
    }

    /// How many rows it stands for.
    pub fn rows(&self) -> usize {
        self.postings + 2 * self.lists
    }

    /// How many rows of each word table it stands for, counted by going through its documents as a read that makes
    /// the rows does, and never by the sums kept beside them ([`Words::rows`]). A document that does not read, or
    /// documents that come to something else than those sums, are the refusal this gives, never a smaller number, and it is told here alone: nothing is noted as unread in the
    /// moment or the store. `None`: `go_on`, asked now and again and at the end, said no. An erase that `let_go`
    /// tells of, also asked at the end, is [`Unread::LetGo`] whatever was counted.
    pub fn walked_checked(&self, go_on: &dyn Fn() -> bool, let_go: &dyn Fn() -> bool) -> Option<Result<[(Name, u64); 3], Unread>> {
        let (mut lists, mut postings, mut seen) = (0u64, 0u64, 0u64);
        let mut stopped = false;
        let mut take = |list: bool, terms: u64| {
            lists += u64::from(list);
            postings += terms;
            seen += 1;
            if !seen.is_multiple_of(WALK_LOOK) {
                return true;
            }
            stopped = !go_on();
            !stopped && !let_go()
        };
        let here = self.docs().all(|(_, doc)| take(doc.list.is_some(), doc.terms.len() as u64));
        let below = match &self.base {
            Some(base) if here => self.each_told(base, &mut |_, told| take(told.doc.list.is_some(), u64::from(told.terms))),
            _ => Ok(()),
        };
        if stopped || !go_on() {
            return None;
        }
        if let_go() {
            return Some(Err(Unread::LetGo));
        }
        // What the file says of a document is held against what the sums say of them all.
        let below = below.and_then(|()| match (lists, postings) == (self.lists as u64, self.postings as u64) {
            true => Ok(()),
            false => Err(below::damaged("other sums than its documents have")),
        });
        // Each whole list has its word document with it.
        Some(below.map(|()| [(TABLE_LIST, lists), (TABLE_DOCUMENT, lists), (TABLE_POSTING, postings)]))
    }

    #[cfg(test)]
    fn walked(&self) -> [(Name, u64); 3] {
        self.walked_checked(&|| true, &|| false).expect("nobody stops it").expect("every document reads")
    }

    /// Every document in memory, by its number.
    fn docs(&self) -> impl Iterator<Item = (u32, &Arc<Doc>)> {
        self.docs.iter().zip(self.docs_from..).flat_map(|(page, p)| {
            let docs = page.iter().enumerate();
            docs.filter_map(move |(at, doc)| Some(((p * PAGE + at) as u32, doc.as_ref()?)))
        })
    }

    // --- the writes

    /// Takes an index row in: called before the row is kept, with the rows of the moment beside it.
    pub fn put(&mut self, rows: &mut KeptRows, kinds: Option<&Kinds>, key: &RowKey, row: &Row, seq: u64) -> Taken {
        if key.table == TABLE_LIST {
            let Some(doc) = self.list_read(key, row, seq) else {
                // Words packed in the list this one replaces go with it. Those of a vault of before were packed too
                // when this build wrote over them, but its log, read again before an image is written, meets them
                // while they still stand in rows of their own.
                let packed_by_then = whole::<ListBody>(&row.body).is_some()
                    && self.docs_of(&key.key).iter().any(|n| self.packs(rows, *n).is_some());
                if packed_by_then || self.list_of(&key.key).is_some() {
                    self.remove_words(rows, &key.key);
                }
                return Taken::Keep;
            };
            self.remove_words(rows, &key.key);
            self.add(rows, kinds, doc);
            return Taken::Packed;
        }
        if key.table == TABLE_DOCUMENT {
            self.unfold(rows, row_of_document_key(&key.key));
            self.forget_document(rows, key);
            match document_read(key, row) {
                Some((of, length)) => {
                    let document = Some(Box::new(key.clone()));
                    self.add(rows, kinds, Doc { document, ..Doc::empty(of, row, seq, length) });
                }
                None => self.misread(true),
            }
            return Taken::Keep;
        }
        // A posting: into the document of its row, its commit, its header; a new one where there is none. The row's
        // whole list does not say it, so that comes apart first, also when the term is new to the row.
        self.unfold(rows, posting_parts(&key.key).map(|(_, row)| row));
        if rows.remove(key).is_some() {
            self.misread(false);
        }
        self.remove_posting(rows, kinds, &key.key);
        let Some((term, of, frequency, length)) = posting_read(key, row) else {
            self.misread(true);
            return Taken::Keep;
        };
        let term = self.dictionary.numbers(&[term])[0];
        let mut doc = Doc::empty(of, row, seq, length);
        let found = self
            .docs_of(&key.key[TERM..])
            .iter()
            .copied()
            .find(|n| self.said(*n).is_some_and(|old| old.doc.of_one_write(&doc)));
        match found {
            Some(number) => self.change(rows, kinds, number, |doc| doc.push(term, frequency)),
            None => {
                doc.push(term, frequency);
                self.add(rows, kinds, doc);
            }
        }
        Taken::Packed
    }

    /// Takes the index row at `key` out. `kept`: the row as it was kept, when it was.
    pub fn remove(&mut self, rows: &mut KeptRows, kinds: Option<&Kinds>, key: &RowKey, kept: Option<&Row>) {
        if key.table == TABLE_LIST {
            self.remove_words(rows, &key.key);
        } else if key.table == TABLE_DOCUMENT {
            if kept.is_some() {
                self.forget_document(rows, key);
            } else if self.get(key).is_some() {
                self.unfold(rows, row_of_document_key(&key.key));
                self.forget_document(rows, key);
                rows.drop_key(key);
            }
        } else if kept.is_some() {
            self.misread(false);
        } else {
            self.remove_posting(rows, kinds, &key.key);
        }
    }

    /// The document a list row packs into; `None` for a list that holds no words, or in another form than Memory's.
    fn list_read(&self, key: &RowKey, row: &Row, seq: u64) -> Option<Doc> {
        Some(ListRead::of(key, row, seq)?.numbered(&self.dictionary))
    }

    /// Everything the word index holds of `row` goes: its list says all of it, so a whole list put in its place, or
    /// the list's delete, takes out also what was written before a list held the words. A row that a document names and
    /// that is not the one it counts is not touched: that is damage, and the write is refused.
    fn remove_words(&mut self, rows: &mut KeptRows, row: &[u8]) {
        for number in self.docs_of(row).into_owned() {
            if let Some(said) = self.said(number)
                && let Some(document) = said.doc.document.as_deref()
            {
                if !rows.get(document).is_some_and(|kept| said.doc.is_count_of(document, &kept)) {
                    if self.fault.seen().is_none() {
                        self.fault.note(below::damaged(
                            "a word document that is not the row kept of it",
                        ));
                    }
                    return;
                }
                rows.drop_key(document);
            }
            self.kill(number);
        }
    }

    /// Takes one posting out; the last one takes its document with it.
    fn remove_posting(&mut self, rows: &mut KeptRows, kinds: Option<&Kinds>, key: &[u8]) {
        let Some((term, row)) = posting_parts(key) else { return };
        if self.posting_of(row, &term).is_some_and(|(_, said)| said.doc.list.is_some()) {
            self.unfold(rows, Some(row));
        }
        let Some((number, said)) = self.posting_of(row, &term) else { return };
        if said.terms == 1 {
            self.kill(number);
        } else {
            let Some(term) = self
                .numbered(number)
                .and_then(|_| self.dictionary.number(&term))
            else {
                return;
            };
            self.change(rows, kinds, number, |doc| {
                if let Some(at) = doc.position(term) {
                    doc.take(at);
                }
            });
        }
    }

    /// The whole list of `row` comes apart: its list and its word document are kept as rows from here on, its postings
    /// stand alone. The list is kept without the words (`counted: None`): the rows beside it say them now, and with them
    /// it would be packed whole again from the next image, what was taken out since with it. Only a write of one of the
    /// rows it stands for asks it; Memory writes the list alone.
    fn unfold(&mut self, rows: &mut KeptRows, row: Option<&[u8]>) {
        let Some(number) = row.and_then(|row| self.list_of(row)) else { return };
        let Some(doc) = self.numbered(number) else { return };
        let list = doc.list_holding(&self.dictionary, None).expect("a whole list");
        rows.insert(RowKey::new(TABLE_LIST, encoded(&doc.of.0)), Kept { row: list, seq: doc.seq });
        let key = RowKey::new(TABLE_DOCUMENT, doc.document_key());
        rows.insert(key.clone(), Kept { row: doc.word_document(), seq: doc.seq });
        let facet = self.facet_of(number);
        self.kill(number);
        let none = |list, document, terms: bool| Doc {
            list,
            document,
            terms: if terms { doc.terms.clone() } else { Vec::new() },
            frequency: if terms { doc.frequency.clone() } else { Vec::new() },
            large: if terms { doc.large.clone() } else { Vec::new() },
            ..(*doc).clone()
        };
        self.add_to(none(None, Some(Box::new(key)), false), facet.clone());
        if !doc.terms.is_empty() {
            self.add_to(none(None, None, true), facet);
        }
    }

    /// The count of a word document kept as a row goes, or the mark that it read as none. Whether a document names the
    /// row is asked first: a row that is counted and is not the one its count makes is damage, and never the mark of
    /// another row that reads as none. One that reads was counted: where its document is not found the file could not
    /// give it or does not say it, and no count is changed for that.
    fn forget_document(&mut self, rows: &KeptRows, key: &RowKey) {
        let Some(kept) = rows.get(key) else { return };
        // The key of every counted word document is the one its header makes, and that ends with the row it is found by.
        let docs = row_of_document_key(&key.key)
            .map_or_else(Vec::new, |row| self.docs_of(row).into_owned());
        let named = docs.into_iter().find_map(|n| {
            let said = self.said(n).filter(|said| said.doc.document.as_deref() == Some(key))?;
            Some((n, said.doc.is_count_of(key, &kept)))
        });
        if self.fault.seen().is_some() {
            return;
        }
        match named {
            Some((number, true)) => self.kill(number),
            Some((_, false)) => self.fault.note(below::damaged("a word document that is not the row kept of it")),
            None if document_read(key, &kept.row).is_some() => {
                self.fault.note(below::damaged("no document of a word document kept as a row"));
            }
            None => self.misread(false),
        }
    }

    // --- documents by number

    fn add(&mut self, rows: &KeptRows, kinds: Option<&Kinds>, doc: Doc) {
        let facet = Guard::read(&doc.of.0, kinds, rows).facet(&doc);
        self.add_to(doc, facet);
    }

    fn add_to(&mut self, doc: Doc, facet: Option<Facet>) {
        let facet = self.count(facet, &doc, true);
        self.place(doc, Some(facet));
        if self.away.is_none() && self.next - self.through >= RECENT {
            self.make_segment();
        }
    }

    /// Gives `doc` the next number, under the facet it was counted in; `None`: it is counted later.
    fn place(&mut self, doc: Doc, facet: Option<u32>) {
        let number = self.next;
        self.next += 1;
        if number as usize % PAGE == 0 {
            self.columns.push(Arc::new(Page {
                facet: [NO_FACET; PAGE],
                length: [[0; 4]; PAGE],
                scored_as: [0; PAGE],
                counts: [0; PAGE / 32],
            }));
        }
        let row = encoded(&doc.of.0);
        self.tally(&doc, doc.terms.len(), true);
        let at = number as usize % PAGE;
        let columns = self.columns_mut(number);
        columns.facet[at] = facet.unwrap_or(NO_FACET);
        columns.length[at] = doc.length;
        columns.scored_as[at] = number;
        columns.set_counts(at, doc.counts());
        let page = number as usize / PAGE - self.docs_from;
        while self.docs.len() <= page {
            self.docs.push(Arc::new([const { None }; PAGE]));
        }
        Arc::make_mut(self.docs.make_mut(page))[at] = Some(Arc::new(doc));
        self.touch(&row, true);
        self.by_row.get_or_insert_with(row.clone(), || Vec::with_capacity(1)).push(number);
        self.score_as_one(&row);
    }

    fn kill(&mut self, number: u32) {
        let Some(Said { doc, terms }) = self.said(number) else { return };
        let (facet, at) = (self.facet_of(number), number as usize % PAGE);
        let columns = self.columns_mut(number);
        if columns.length[at] != doc.length {
            return self.fault.note(below::damaged("another length of a document than its columns"));
        }
        // Nothing of a document that goes stays in the columns: they are written to the file as they stand.
        columns.facet[at] = NO_FACET;
        columns.length[at] = [0; 4];
        columns.scored_as[at] = 0;
        columns.set_counts(at, false);
        match self.here_mut(number) {
            Some(here) => *here = None,
            None => drop(self.killed.insert(number, ())),
        }
        if let Some(since) = self.since.as_mut().filter(|since| number < since.next) {
            since.killed.insert(number, ());
        }
        self.tally(&doc, terms, false);
        self.count(facet, &doc, false);
        let row = encoded(&doc.of.0);
        self.touch(&row, true);
        if let Some(docs) = self.by_row.get_mut(&row) {
            docs.retain(|n| *n != number);
            if docs.is_empty() {
                self.by_row.remove(&row);
            }
        }
        self.score_as_one(&row);
    }

    /// Changes the terms of a document. One a segment or a file holds is never changed in place: it goes, and comes
    /// again under a new number.
    fn change(&mut self, rows: &KeptRows, kinds: Option<&Kinds>, number: u32, change: impl FnOnce(&mut Doc)) {
        let written = self.since.as_ref().map_or(0, |since| since.next);
        if number < self.through.max(written) {
            let Some(mut doc) = self.numbered(number).map(Arc::unwrap_or_clone) else { return };
            self.kill(number);
            change(&mut doc);
            return self.add(rows, kinds, doc);
        }
        self.edit(number, change);
    }

    /// Changes a document in place: one no segment holds, or a part of it no segment holds.
    fn edit(&mut self, number: u32, change: impl FnOnce(&mut Doc)) {
        let doc = self.here_mut(number).and_then(Option::as_mut).expect("a document to change");
        let doc = Arc::make_mut(doc);
        let had = doc.terms.len();
        change(doc);
        let has = doc.terms.len();
        self.postings = self.postings + has - had;
    }

    fn tally(&mut self, doc: &Doc, terms: usize, add: bool) {
        let list = usize::from(doc.list.is_some());
        let kept = u64::from(doc.document.is_some());
        if add {
            self.standing += 1;
            self.kept_documents += kept;
            self.postings += terms;
            self.lists += list;
            return;
        }
        let left = (
            self.standing.checked_sub(1),
            self.kept_documents.checked_sub(kept),
            self.postings.checked_sub(terms),
            self.lists.checked_sub(list),
        );
        let (Some(standing), Some(kept_documents), Some(postings), Some(lists)) = left else {
            return self.fault.note(below::damaged("smaller sums than its documents have"));
        };
        (
            self.standing,
            self.kept_documents,
            self.postings,
            self.lists,
        ) = (standing, kept_documents, postings, lists);
    }

    /// The postings of one row that came apart into several documents score as one: under the first of them
    /// ([`Words::first_of`]).
    fn score_as_one(&mut self, row: &[u8]) {
        let docs = self.docs_of(row);
        let first = match docs.as_ref() {
            [] => return,
            [alone] => Some(*alone),
            several => self.first_of(several),
        };
        // `None`: one of them does not read, which is noted.
        let Some(first) = first else { return };
        let scored_as = |n: &u32| self.columns[*n as usize / PAGE].scored_as[*n as usize % PAGE];
        if docs.iter().all(|n| scored_as(n) == first) {
            return;
        }
        for number in docs.into_owned() {
            self.columns_mut(number).scored_as[number as usize % PAGE] = first;
        }
    }

    /// The document of one row that stands for all of `docs` in a search: the one written first. It is told by what the
    /// documents say and not by their numbers: a change gives a document that a segment or a file holds a new number,
    /// and one that neither holds keeps its own, so by the numbers the answer of a search would hang on when the
    /// words were last written. The number decides only between documents that say the same but for their terms.
    fn first_of(&self, docs: &[u32]) -> Option<u32> {
        let said = docs
            .iter()
            .zip(self.said_each(docs))
            .map(|(number, said)| Some((*number, said?.doc)));
        let said: Vec<(u32, Arc<Doc>)> = said.collect::<Option<_>>()?;
        let written = |doc: &Doc| (doc.of.2, doc.seq, doc.document.is_none());
        let rest = |doc: &Doc| bytes_of(&(&doc.of, doc.stamp, &doc.readers, doc.length));
        let first = said.iter().min_by(|(n, a), (m, b)| {
            let by_what_they_say = written(a).cmp(&written(b)).then_with(|| rest(a).cmp(&rest(b)));
            by_what_they_say.then(n.cmp(m))
        });
        first.map(|(number, _)| *number)
    }

    // --- the counts

    fn facet_of(&self, number: u32) -> Option<Facet> {
        let page = self.columns.get(number as usize / PAGE)?;
        self.sums.get(&page.facet[number as usize % PAGE]).map(|(facet, _)| facet.clone())
    }

    /// The columns of the 256 documents `number` is among, to change.
    fn columns_mut(&mut self, number: u32) -> &mut Page {
        Arc::make_mut(self.columns.make_mut(number as usize / PAGE))
    }

    /// Counts `doc` in its facet, or takes it out; the facet's number.
    fn count(&mut self, facet: Option<Facet>, doc: &Doc, add: bool) -> u32 {
        let Some(facet) = facet else { return NO_FACET };
        let number = match self.facets.get(&facet) {
            Some(number) => *number,
            None => {
                let number = self.next_facet;
                self.next_facet += 1;
                self.facets.insert(facet.clone(), number);
                self.sums.insert(number, (facet.clone(), Sum::default()));
                number
            }
        };
        let (_, sum) = self.sums.get_mut(&number).expect("a numbered facet");
        let mut short = false;
        let mut change = |n: &mut u64, by: u64| match n.checked_sub(by) {
            _ if add => *n += by,
            Some(left) => *n = left,
            None => short = true,
        };
        change(&mut sum.docs, 1);
        if doc.counts() {
            change(&mut sum.corpus.documents, 1);
            for (c, n) in doc.length.iter().enumerate() {
                change(&mut sum.corpus.with[c], u64::from(*n != 0));
                change(&mut sum.corpus.length[c], u64::from(*n));
            }
        }
        if sum.docs == 0 {
            self.sums.remove(&number);
            self.facets.remove(&facet);
        }
        if short {
            self.fault.note(below::damaged("smaller sums than its documents have"));
        }
        number
    }

    /// The documents of `row` move to the facet its rows say now, when it is another.
    fn recount(&mut self, rows: &KeptRows, kinds: Option<&Kinds>, row: &RowKey) {
        if self.standing == 0 {
            return;
        }
        let named = encoded(row);
        let docs = self.docs_of(&named);
        if docs.is_empty() {
            return;
        }
        let docs = docs.into_owned();
        let guard = Guard::read(row, kinds, rows);
        for number in docs {
            let Some(Said { doc, .. }) = self.said(number) else { continue };
            let (was, now) = (self.facet_of(number), guard.facet(&doc));
            if was != now {
                self.count(was, &doc, false);
                let facet = self.count(now, &doc, true);
                self.columns_mut(number).facet[number as usize % PAGE] = facet;
                self.touch(&named, false);
            }
        }
    }

    /// `rows` already reflects the change to this non-word row. The kind counts
    /// need only the old and new place and kind, so the caller can move the row
    /// into storage without cloning its body.
    pub fn row_changed(&mut self, rows: &KeptRows, kinds: Option<&Kinds>, key: &RowKey, old: Option<(Place, &Name)>, new: Option<(Place, &Name)>) {
        if CONTENT.contains(&key.table) {
            self.kinds_changed(key, old, new);
            self.recount(rows, kinds, key);
        } else if key.table == TABLE_HOLDERS || key.table == TABLE_LINEAGE {
            if let Ok(named) = postcard::from_bytes::<RowKey>(&key.key) {
                self.recount(rows, kinds, &named);
            }
        } else if self.next > 0 {
            self.recount(rows, kinds, key);
        }
    }

    /// The table of kinds goes from `was` to `now`: the documents of every row whose kind's reader rule changed move
    /// in this same moment, and no word row or side row is written again for it.
    pub fn kinds_replaced(&mut self, rows: &KeptRows, was: Option<&Kinds>, now: &Kinds) {
        let turned = |kind: &Name| rule_of(was, kind) != rule_of(Some(now), kind);
        let facets: BTreeSet<u32> = self.sums.iter().filter(|(_, (facet, _))| facet.kind.as_ref().is_some_and(turned)).map(|(n, _)| *n).collect();
        if facets.is_empty() {
            return;
        }
        let numbers = self.columns.iter().flat_map(|page| page.facet).zip(0..);
        let numbers: Vec<u32> = numbers
            .filter(|(facet, _)| facets.contains(facet))
            .map(|(_, number)| number)
            .collect();
        let mut moved: BTreeSet<RowKey> = BTreeSet::new();
        for together in numbers.chunks(TOLD_TOGETHER) {
            moved.extend(
                self.said_each(together)
                    .into_iter()
                    .flatten()
                    .map(|said| said.doc.of.0.clone()),
            );
        }
        for row in moved {
            self.recount(rows, Some(now), &row);
        }
    }

    fn kinds_changed(&mut self, key: &RowKey, old: Option<(Place, &Name)>, new: Option<(Place, &Name)>) {
        if old == new {
            return;
        }
        self.soil();
        if let Some((place, kind)) = old {
            let at = (key.table.clone(), place, kind.clone());
            match self.kinds.get(&at).copied() {
                Some(0) | None => self.fault.note(below::damaged("no count of a kind that stands")),
                Some(1) => drop(self.kinds.remove(&at)),
                Some(_) => *self.kinds.get_mut(&at).expect("filed kind") -= 1,
            }
        }
        if let Some((place, kind)) = new {
            *self.kinds.get_or_insert_with((key.table.clone(), place, kind.clone()), || 0) += 1;
        }
    }

    // --- the inverted index

    /// The newest documents become a segment, and segments of a like width become one.
    fn make_segment(&mut self) {
        let docs = (self.through..self.next).filter_map(|n| Some((n, self.here(n)?.as_ref())));
        let made = Segment::of(self.through, self.next, self.dictionary.len(), docs);
        self.through = self.next;
        let mut segments = (*self.segments).clone();
        segments.push(Arc::new(made));
        while let [.., before, last] = segments.as_slice()
            && Segment::may_join(before, last)
        {
            let joined = Segment::join(before, last, &|n| self.here(n).is_some());
            segments.truncate(segments.len() - 2);
            segments.push(Arc::new(joined));
        }
        self.segments = Arc::new(segments);
    }

    /// The postings of `term`: those of the file, then those of the documents in memory.
    fn lots_of(&self, term: &Id) -> Vec<Lot<'_>> {
        let mut lots: Vec<Lot<'_>> = self.lot_below(term).into_iter().collect();
        if let Some(number) = self.dictionary.number(term) {
            lots.extend(self.lots_here(number));
        }
        lots
    }

    fn lots_here(&self, term: u32) -> Vec<Lot<'_>> {
        let mut lots: Vec<Lot<'_>> = self.segments.iter().filter_map(|segment| segment.lot(term)).collect();
        let (mut documents, mut frequency) = (Vec::new(), Vec::new());
        for number in self.through..self.next {
            if let Some(doc) = self.here(number)
                && let Some(at) = doc.position(term)
            {
                documents.push(number);
                frequency.push(doc.frequency[at]);
            }
        }
        if !documents.is_empty() {
            lots.push(Lot { documents: Cow::Owned(documents), frequency: Cow::Owned(frequency) });
        }
        lots
    }

    /// Lets the inverted index go (a full place, as the Owner's policy says): its segments leave memory, and
    /// every document is read one by one from here on, as the newest always are, so an ask finds the same rows
    /// with the same scores. `most`: how many documents an ask reads so before it is told that the index is
    /// being made ([`Words::away_too_many`]). Gives the bytes the segments held. The postings of the file of the
    /// words are no part of it: none is held in memory but by the cache, which goes by its own number.
    pub fn let_go(&mut self, most: u64) -> u64 {
        let bytes = self.segments.iter().map(|segment| segment.bytes()).sum::<usize>();
        self.segments = Arc::default();
        self.through = self.in_file();
        self.away = Some(most);
        self.views = OnceLock::new();
        bytes as u64
    }

    /// Makes the inverted index again from the documents, which the list rows gave: as an open makes it.
    pub fn make_again(&mut self) {
        if self.away.take().is_none() {
            return;
        }
        self.make_segments();
    }

    /// Makes the segments of the documents in memory anew.
    fn make_segments(&mut self) {
        let mut segments = Vec::new();
        self.through = self.in_file();
        while self.next - self.through >= RECENT {
            let end = self.next.min(self.through + Segment::widest());
            let docs = (self.through..end).filter_map(|n| Some((n, self.here(n)?.as_ref())));
            segments.push(Arc::new(Segment::of(self.through, end, self.dictionary.len(), docs)));
            self.through = end;
        }
        self.segments = Arc::new(segments);
        self.views = OnceLock::new();
    }

    /// True while the inverted index is let go.
    pub fn is_away(&self) -> bool {
        self.away.is_some()
    }

    /// True while the inverted index is let go and the documents are more than an ask reads one by one.
    pub fn away_too_many(&self) -> bool {
        self.away.is_some_and(|most| u64::from(self.next) > most)
    }

    /// The bytes the segments of the inverted index hold now.
    pub fn index_bytes(&self) -> u64 {
        self.segments.iter().map(|segment| segment.bytes()).sum::<usize>() as u64
    }

    /// The word index of the moment; `None` while an index row reads as none.
    pub fn index(&self) -> Option<&dyn WordIndex> {
        (self.unusable == 0).then_some(self)
    }

    /// What the words hold in memory: the documents with their terms, the inverted index, the dictionary with the
    /// counts.
    pub fn census(&self) -> Vec<(String, Held)> {
        let mut documents = self.by_row.held(|row, docs| row.capacity() + 4 * docs.capacity());
        documents.entries = (self.postings + 2 * self.lists) as u64;
        documents.bytes +=
            (self.columns.len() * std::mem::size_of::<Page>() + self.columns.list_bytes()) as u64;
        documents.bytes +=
            (self.docs.len() * std::mem::size_of::<DocPage>() + self.docs.list_bytes()) as u64;
        documents.bytes +=
            self.touched.held(|row, _| row.capacity()).bytes + self.killed.held(|_, _| 0).bytes;
        documents.bytes += self.docs().map(|(_, doc)| doc.bytes()).sum::<usize>() as u64;
        let segments = Held { entries: self.segments.len() as u64, bytes: self.segments.iter().map(|s| s.bytes()).sum::<usize>() as u64, spare: 0 };
        let known = self.dictionary.read();
        let each = std::mem::size_of::<Id>();
        let mut dictionary = Held { entries: known.ids.len() as u64, bytes: (known.ids.capacity() * each + known.numbers.capacity() * (each + 5)) as u64, spare: 0 };
        dictionary.bytes += self.sums.held(|_, _| 0).bytes + self.facets.held(|_, _| 0).bytes + self.kinds.held(|_, _| 0).bytes;
        vec![("word lists".into(), documents), ("word postings".into(), segments), ("word dictionary".into(), dictionary)]
    }
}

impl Doc {
    fn empty(of: Header, row: &Row, seq: u64, length: ByChannel) -> Doc {
        Doc {
            of,
            stamp: row.stamp,
            readers: row.readers.clone(),
            seq,
            length,
            terms: Vec::new(),
            frequency: Vec::new(),
            large: Vec::new(),
            list: None,
            document: None,
        }
    }
}

/// A posting row as a document takes it in; `None` when it does not read as one Memory writes: another kind, another
/// place than its header's, a key of another row, bytes that are not the one form of what they hold.
fn posting_read(key: &RowKey, row: &Row) -> Option<(Id, Header, ByChannel, ByChannel)> {
    if row.kind != TABLE_POSTING {
        return None;
    }
    let (of, frequency, length) = whole::<(Header, ByChannel, ByChannel)>(&row.body)?;
    let (term, named) = posting_parts(&key.key)?;
    (row.place == of.1 && named == encoded(&of.0)).then_some((term, of, frequency, length))
}

// ---------------------------------------------------------------------------------------------
// What a search reads
// ---------------------------------------------------------------------------------------------

/// One facet of a moment as [`Counts`].
struct FacetCounts {
    words: Words,
    number: u32,
    corpus: Corpus,
}

impl FacetCounts {
    /// The documents of this facet with a posting of `term`, each with its packed frequency.
    fn each(&self, term: &Id) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for lot in self.words.lots_of(term) {
            let postings = lot.documents.iter().copied().zip(lot.frequency.iter().copied());
            out.extend(postings.filter(|(number, _)| {
                self.words.columns[*number as usize / PAGE].facet[*number as usize % PAGE] == self.number
            }));
        }
        out
    }
}

impl Counts for FacetCounts {
    fn corpus(&self) -> &Corpus {
        &self.corpus
    }

    fn frequency(&self, term: &Id) -> u64 {
        self.each(term).len() as u64
    }

    fn runs(&self, term: &Id) -> Vec<Run<'_>> {
        let mut runs: BTreeMap<Impact, BTreeSet<Newest>> = BTreeMap::new();
        for together in self.each(term).chunks(TOLD_TOGETHER) {
            let numbers: Vec<u32> = together.iter().map(|(number, _)| *number).collect();
            for ((number, packed), said) in together.iter().zip(self.words.said_each(&numbers)) {
                let Some(Said { doc, .. }) = said else { continue };
                let frequency = match *packed {
                    LARGE => self.words.frequency_in(*number, term),
                    packed => unpacked(packed),
                };
                let impact = Impact { frequency, length: doc.length };
                runs.entry(impact).or_default().insert((Reverse(doc.of.2), doc.of.0.clone()));
            }
        }
        runs.into_iter().map(|(impact, rows)| Run { impact, rows: Box::new(rows.into_iter()) }).collect()
    }
}

impl WordIndex for Words {
    fn facets(&self) -> Box<dyn Iterator<Item = (&Facet, &dyn Counts)> + '_> {
        let views = self.views.get_or_init(|| {
            let view = |(facet, number): (&Facet, &u32)| {
                let corpus = self.sums.get(number).map(|(_, sum)| sum.corpus.clone()).unwrap_or_default();
                (facet.clone(), FacetCounts { words: self.clone(), number: *number, corpus })
            };
            self.facets.iter().map(view).collect()
        });
        Box::new(views.iter().map(|(facet, counts)| (facet, counts as &dyn Counts)))
    }

    fn kinds_at(&self, table: &Name, place: Place) -> Vec<&Name> {
        self.kinds.iter().filter(|((t, p, _), _)| t == table && *p == place).map(|((_, _, kind), _)| kind).collect()
    }

    fn numbered(&self) -> Vec<(u32, &Facet, &Corpus)> {
        self.sums.iter().map(|(number, (facet, sum))| (*number, facet, &sum.corpus)).collect()
    }

    fn pages(&self) -> Vec<&Page> {
        self.columns.iter().map(|page| page.as_ref()).collect()
    }

    fn lots(&self, term: &Id) -> Vec<Lot<'_>> {
        let lots = self.lots_of(term);
        self.hold_links(&lots);
        lots
    }

    fn frequency_in(&self, document: u32, term: &Id) -> ByChannel {
        let Some(doc) = self.here(document) else {
            return self.frequency_below(document, term).unwrap_or_default();
        };
        let at = self.dictionary.number(term).and_then(|term| doc.position(term));
        at.map(|at| doc.frequency_at(at)).unwrap_or_default()
    }

    fn witness(&self, document: u32) -> Option<(RowKey, bool)> {
        let Said { doc, .. } = self.said_at(document)?;
        if let Some(kept) = &doc.document {
            return Some(((**kept).clone(), true));
        }
        if doc.list.is_some() {
            return Some((RowKey::new(TABLE_DOCUMENT, doc.document_key()), true));
        }
        let term = match self.here(document) {
            Some(doc) => self.dictionary.read().ids[*doc.terms.first()? as usize],
            None => self.told(document)?.alone().first()?.0,
        };
        let mut key = term.to_stored().to_vec();
        key.extend(encoded(&doc.of.0));
        Some((RowKey::new(TABLE_POSTING, key), false))
    }

    fn named(&self, document: u32) -> Option<(RowKey, Moment)> {
        match self.here(document) {
            Some(doc) => Some((doc.of.0.clone(), doc.of.2)),
            None => self.told_at(document).map(|told| (told.doc.of.0, told.doc.of.2)),
        }
    }
}

mod below;
mod image;
pub(crate) use image::{Sides, Written};

#[cfg(test)]
mod tests;
#[cfg(test)]
mod paged_tests;
#[cfg(test)]
mod sound_tests;
