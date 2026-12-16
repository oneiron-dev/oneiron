//! Word index values shared by Memory and the Store's in-memory filing pass.

use crate::scope::{Moment, Place};
use crate::store::RowKey;
use core_base::fingerprint::Id;
use core_base::register::Name;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BTreeSet;

pub const TABLE_POSTING: Name = Name::new("memory.index.words.posting");
pub const TABLE_DOCUMENT: Name = Name::new("memory.index.words.document");
pub const TABLE_LINEAGE: Name = Name::new("memory.lineage");

pub type ByChannel = [u32; 4];

/// All the word documents under one partition prefix, including derived documents.
pub type Ground = (Name, Place, u8);

/// Moment-free marks. The last three fields keep changes of rule, holders and
/// row-specific restrictions from making an open count cover a restricted row.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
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
    pub rows: Box<dyn Iterator<Item = &'a Newest> + 'a>,
}

pub trait Counts {
    fn corpus(&self) -> &Corpus;
    fn frequency(&self, term: &Id) -> u64;
    fn runs(&self, term: &Id) -> Vec<Run<'_>>;
}

/// Only on a trusted, whole snapshot. Narrowing views expose neither the
/// existence nor the size of a facet.
pub trait WordIndex {
    fn facets(&self) -> Box<dyn Iterator<Item = (&Facet, &dyn Counts)> + '_>;
    fn kinds_at(&self, table: &Name, place: Place) -> Vec<&Name>;
}
