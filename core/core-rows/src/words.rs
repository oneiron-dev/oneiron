//! Word index values shared by Memory and the Store's in-memory filing pass.
//!
//! The words of one indexed row are ONE row of the Store: its list (`memory.index.row`), whose body ends with
//! [`Counted`], how often each of its terms stands in it. The Store keeps the lists packed and gives, through every
//! [`crate::store::View`], the rows that follow from them as if each were stored: a posting for each term of a row
//! ([`TABLE_POSTING`]) and the row's word document ([`TABLE_DOCUMENT`]).

use crate::scope::{Moment, Place};
use crate::store::RowKey;
use core_base::fingerprint::{Id, Purpose};
use core_base::register::Name;
use serde::{Deserialize, Deserializer, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeSet;

pub const TABLE_POSTING: Name = Name::new("memory.index.words.posting");
pub const TABLE_DOCUMENT: Name = Name::new("memory.index.words.document");
/// The per-row list of what the indexes hold of one row.
pub const TABLE_LIST: Name = Name::new("memory.index.row");
pub const TABLE_LINEAGE: Name = Name::new("memory.lineage");

/// The purpose of the fingerprint of a list of sources' marks, the last part of the key of a
/// partition of derived rows.
pub const PURPOSE_SOURCES: Purpose = Purpose::new("memory.index.sources");

pub type ByChannel = [u32; 4];

/// The words of a row as its list holds them: the length of its text in each channel, and for each term of the list,
/// in the list's order, how often it stands in each channel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counted {
    pub length: ByChannel,
    pub frequency: Vec<ByChannel>,
}

/// Reads the last field of a list's body, [`Counted`], which a list written before it does not hold: a body that ends
/// where the field would begin reads as `None`. Positional bodies end there; use it on a LAST field alone.
pub fn counted_or_none<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Counted>, D::Error> {
    Ok(Option::<Counted>::deserialize(from).unwrap_or(None))
}

/// The key of a partition's word documents, and the prefix of its documents' keys: the table of the indexed rows (its
/// name, a zero byte), the place (postcard, which no other place's form starts with), the level; for derived rows a
/// zero byte and the fingerprint of their sources' marks (`sources`: the list of marks as postcard writes it, `None`
/// when it is empty). An encoded row key never starts with a zero byte, so a partition of ground truth is told apart
/// from one of derived rows that shares its table, place and level.
pub fn partition_key(table: &Name, place: &Place, level: u8, sources: Option<&[u8]>) -> Vec<u8> {
    let mut key = table.as_str().as_bytes().to_vec();
    key.push(0);
    key.extend(postcard::to_allocvec(place).expect("a place encodes"));
    key.push(level);
    if let Some(marks) = sources {
        key.push(0);
        key.extend_from_slice(&Id::of(PURPOSE_SOURCES, &[marks]).to_stored());
    }
    key
}

/// All the word documents under one partition prefix, including derived documents.
pub type Ground = (Name, Place, u8);

/// Moment-free marks. The last three fields keep changes of rule, holders and
/// row-specific restrictions from making an open count cover a restricted row.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub struct Facet {
    pub ground: Ground,
    pub sources: BTreeSet<(Place, u8)>,
    pub kind: Option<Name>,
    pub held_by: Option<Id>,
    pub individual: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Corpus {
    pub documents: u64,
    pub with: [u64; 4],
    pub length: [u64; 4],
}

/// Equal inputs to BM25 give an exact bound for every posting in this run,
/// even after a write has changed the corpus means.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct Impact {
    pub frequency: ByChannel,
    pub length: ByChannel,
}

pub type Newest = (Reverse<Moment>, RowKey);

pub struct Run<'a> {
    pub impact: Impact,
    pub rows: Box<dyn Iterator<Item = Newest> + 'a>,
}

pub trait Counts {
    fn corpus(&self) -> &Corpus;
    fn frequency(&self, term: &Id) -> u64;
    fn runs(&self, term: &Id) -> Vec<Run<'_>>;
}

/// How many word documents one [`Page`] of the index holds.
pub const PAGE: usize = 256;
/// The facet number of a place of a [`Page`] that no search counts: none, or one that has gone.
pub const NO_FACET: u32 = u32::MAX;

/// What a search reads of every word document it scores, in columns: 256 documents a page, a document's number its
/// page's times 256 and its place there.
#[derive(Clone)]
pub struct Page {
    /// The number of its facet ([`WordIndex::numbered`]); [`NO_FACET`]: it is not counted.
    pub facet: [u32; PAGE],
    /// The length of its text in each channel.
    pub length: [ByChannel; PAGE],
    /// The document its scores are added to: itself, or the first document of the same row where one row's postings
    /// came apart into several.
    pub scored_as: [u32; PAGE],
    /// A bit for each: whether it counts as a word document in the corpus of its facet ([`Page::counts_at`]).
    pub counts: [u32; PAGE / 32],
}

impl Page {
    /// Whether the document at `at` counts as a word document in the corpus. Postings that came without one do not.
    pub fn counts_at(&self, at: usize) -> bool {
        self.counts[at / 32] >> (at % 32) & 1 == 1
    }

    pub fn set_counts(&mut self, at: usize, counts: bool) {
        let bit = 1 << (at % 32);
        match counts {
            true => self.counts[at / 32] |= bit,
            false => self.counts[at / 32] &= !bit,
        }
    }
}

/// The postings of one term in a stretch of documents: their numbers, growing, and how often the term stands in each,
/// packed ([`packed`]).
pub struct Lot<'a> {
    pub documents: std::borrow::Cow<'a, [u32]>,
    pub frequency: std::borrow::Cow<'a, [u32]>,
}

/// A frequency whose channels are each under 255, in four bytes; `None` for one that is not.
pub fn packed(frequency: &ByChannel) -> Option<u32> {
    let mut out = 0u32;
    for (c, n) in frequency.iter().enumerate() {
        out |= u32::from(u8::try_from(*n).ok().filter(|n| *n < u8::MAX)?) << (8 * c);
    }
    Some(out)
}

/// The mark in a [`Lot`] of a frequency too large to pack: [`WordIndex::frequency_in`] reads it.
pub const LARGE: u32 = u32::MAX;

/// The frequency [`packed`] wrote.
pub fn unpacked(frequency: u32) -> ByChannel {
    std::array::from_fn(|c| (frequency >> (8 * c)) & 0xff)
}

/// Only on a trusted, whole snapshot. Narrowing views expose neither the
/// existence nor the size of a facet.
pub trait WordIndex {
    fn facets(&self) -> Box<dyn Iterator<Item = (&Facet, &dyn Counts)> + '_>;
    fn kinds_at(&self, table: &Name, place: Place) -> Vec<&Name>;
    /// Each facet that holds a document or a posting, with its number and what its documents sum to.
    fn numbered(&self) -> Vec<(u32, &Facet, &Corpus)>;
    /// The documents in columns, page by page.
    fn pages(&self) -> Vec<&Page>;
    /// The postings of `term`, in the order of their documents. A document of [`NO_FACET`] is passed over.
    fn lots(&self, term: &Id) -> Vec<Lot<'_>>;
    /// The frequency of `term` in `document`, where a [`Lot`] says [`LARGE`].
    fn frequency_in(&self, document: u32, term: &Id) -> ByChannel;
    /// The key of one row that stands for `document`, its word document or, where its postings came with none, the first
    /// of them; and whether it counts as a word document in the corpus.
    fn witness(&self, document: u32) -> Option<(RowKey, bool)>;
    /// The row a document is of and when that row was written, as its postings say.
    fn named(&self, document: u32) -> Option<(RowKey, Moment)>;
}
