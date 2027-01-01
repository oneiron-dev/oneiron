//! The words of a moment to the disk and back: what of them an image holds, the rows of an image taken in without a
//! count until all are there, and the vaults of before, whose every posting was a row of its own.

use super::{
    Doc, Guard, Header, Kinds, ListRead, ListReader, PAGE, Segment, Words, encoded, posting_parts,
    posting_read, whole,
};
use crate::pages::{PART_WORD_GUARD, PART_WORD_KINDS};
use crate::rows::{Kept, KeptRows};
use crate::state::over::OWN;
use crate::{Row, RowKey};
use core_base::fingerprint::Id;
use core_base::register::Name;
use core_rows::scope::Place;
use core_rows::words::{ByChannel, TABLE_DOCUMENT, TABLE_LIST, TABLE_POSTING};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

const SEGMENT_MAKERS: usize = 8;

/// What the file of the words says of the row a document is of: its kind, who holds it, and whether only Memory can
/// judge who reads it ([`Guard`]).
type GuardKept = (Option<Name>, Option<Id>, bool);
/// The key of the one entry that says rows of the word tables are kept as rows beside the words.
const KEPT_AS_ROWS: &[u8] = b"kept as rows";

/// What a file of the words holds beside the words' rows ([`Words::sides`]), as an open read it.
#[derive(Default)]
pub(crate) struct Sides {
    /// By the encoded key of the row a document is of.
    pub guards: BTreeMap<Vec<u8>, Vec<u8>>,
    /// By a content table: the place and kind, and how many of its rows stand there.
    pub kinds: Vec<(Name, Vec<u8>, Vec<u8>)>,
}

/// One row of [`Words::written`]: a document's list, or one posting of a document that has none.
#[derive(Clone, Copy)]
pub(crate) struct Written {
    number: u32,
    at: usize,
}

impl Words {
    /// The rows a store writes for the words, by their keys: a whole list as its one row; a posting that came
    /// as a row of its own as it came. (A word document that came as a row is among the rows kept.)
    pub fn written(&self) -> Vec<(RowKey, Written)> {
        let known = self.dictionary.read();
        let mut out = Vec::with_capacity(self.lists);
        for (number, doc) in self.docs() {
            if doc.list.is_some() {
                out.push((RowKey::new(TABLE_LIST, encoded(&doc.of.0)), Written { number, at: 0 }));
                continue;
            }
            for (at, term) in doc.terms.iter().enumerate() {
                let mut key = known.ids[*term as usize].to_stored().to_vec();
                key.extend(encoded(&doc.of.0));
                out.push((RowKey::new(TABLE_POSTING, key), Written { number, at }));
            }
        }
        out
    }

    /// One of the rows [`Words::written`] names, with its commit.
    pub fn row_written(&self, which: Written) -> (Row, u64) {
        let doc = self.doc(which.number).expect("a document of this moment");
        (doc.list_row(&self.dictionary).unwrap_or_else(|| doc.posting(which.at)), doc.seq)
    }

    pub fn list_reader(&self) -> ListReader {
        ListReader(self.dictionary.clone())
    }

    pub fn take_list(&mut self, list: ListRead) {
        let doc = list.numbered(&self.dictionary);
        self.place(doc, None);
    }

    /// Takes in one row, uncounted. A zero commit is filled in later by `commit_of`.
    /// False when it is to be kept as a row.
    pub fn take_in(&mut self, key: &RowKey, row: &Row, seq: u64) -> bool {
        if key.table == TABLE_LIST {
            let doc = self.list_read(key, row, seq);
            let packs = doc.is_some();
            if let Some(doc) = doc {
                self.place(doc, None);
            }
            return packs;
        }
        if key.table != TABLE_POSTING {
            return false;
        }
        let Some((term, of, frequency, length)) = posting_read(key, row) else {
            self.unusable += 1;
            return false;
        };
        let term = self.dictionary.numbers(&[term])[0];
        let doc = Doc::empty(of, row, seq, length);
        let found = self.docs_of(&key.key[super::TERM..]).iter().copied().find(|n| self.doc(*n).is_some_and(|old| old.of_one_write(&doc)));
        let number = match found {
            Some(number) => number,
            None => {
                self.place(doc, None);
                self.next - 1
            }
        };
        self.edit(number, |doc| doc.push(term, frequency));
        true
    }

    /// The commit of a row of an image: a posting's or a list's document takes it.
    pub fn commit_of(&mut self, key: &RowKey, seq: u64) {
        if key.table == TABLE_LIST {
            if let Some((number, _)) = self.list_of(&key.key) {
                self.edit(number, |doc| doc.seq = seq);
            }
            return;
        }
        let Some((term, row)) = posting_parts(&key.key) else { return };
        let Some(term) = self.dictionary.number(&term) else { return };
        let Some((number, doc, at)) = self.posting_of(row, term) else { return };
        if doc.seq == 0 {
            self.edit(number, |doc| doc.seq = seq);
        } else if doc.seq != seq {
            // A posting of the same header from another commit is a document of its own.
            let frequency = doc.frequency_at(at);
            let mut other = Doc { terms: Vec::new(), frequency: Vec::new(), large: Vec::new(), seq, ..(**doc).clone() };
            other.push(term, frequency);
            self.edit(number, |doc| doc.take(at));
            self.place(other, None);
        }
    }

    /// What the file of the words keeps beside their rows, so that an open counts the words without one row of the
    /// vault: for each row a document is of, what [`Words::settle`] reads of it and of the rows beside it (its kind,
    /// who holds it, whether only Memory can judge who reads it), and how many rows of each content table stand at
    /// each place under each kind. One entry more says that rows of the word tables are kept as rows: only then an
    /// open reads those. Each as `(part, table, key, bytes)`.
    pub fn sides(&self) -> Vec<(u8, Name, Vec<u8>, Vec<u8>)> {
        let mut out = Vec::new();
        for (row, docs) in self.by_row.iter() {
            let mut guard: Option<GuardKept> = None;
            for number in docs {
                let (Some(doc), Some(facet)) = (self.doc(*number), self.facet_of(*number)) else {
                    continue;
                };
                // A document with readers of its own is individual whatever its row says: the row's word is read
                // from one that has none.
                let individual = facet.individual && doc.readers.is_none();
                match &mut guard {
                    Some(guard) => guard.2 |= individual,
                    None => guard = Some((facet.kind, facet.held_by, individual)),
                }
            }
            if let Some(guard) = guard.filter(|guard| *guard != (None, None, false)) {
                out.push((PART_WORD_GUARD, OWN, row.clone(), super::bytes_of(&guard)));
            }
        }
        for ((table, place, kind), count) in self.kinds.iter() {
            let key = super::bytes_of(&(*place, kind.clone()));
            out.push((PART_WORD_KINDS, table.clone(), key, count.to_le_bytes().to_vec()));
        }
        if self.unusable > 0 || self.docs().any(|(_, doc)| doc.document.is_some()) {
            out.push((PART_WORD_KINDS, OWN, KEPT_AS_ROWS.to_vec(), Vec::new()));
        }
        out
    }

    /// Every row of a file of the words is in ([`Words::take_in`], [`Words::commit_of`]): the counts are taken from
    /// what the file holds beside them, and each document is counted once by what the file says of its row. `kept`:
    /// the rows of the vault, asked only where the file says that rows of the word tables are kept as rows. False
    /// when a count of the file does not read.
    pub fn settle_from(&mut self, sides: Sides, kept: &KeptRows) -> bool {
        let mut kept_as_rows = false;
        for (table, key, bytes) in sides.kinds {
            if table == OWN {
                kept_as_rows |= key == KEPT_AS_ROWS;
                continue;
            }
            let read = whole::<(Place, Name)>(&key).zip(<[u8; 8]>::try_from(&bytes[..]).ok());
            let Some(((place, kind), count)) = read else { return false };
            self.kinds.insert((table, place, kind), u64::from_le_bytes(count));
        }
        if kept_as_rows {
            for table in [TABLE_DOCUMENT, TABLE_POSTING] {
                let first = RowKey::new(table.clone(), Vec::new());
                for (key, kept) in kept.from(Some(&first), true).take_while(|(key, _)| key.table == table) {
                    match table == TABLE_DOCUMENT {
                        true => self.count_document(&key, &kept.row),
                        false => self.unusable += 1,
                    }
                }
            }
        }
        let guard_of = |doc: &Doc| {
            let said = sides
                .guards
                .get(&encoded(&doc.of.0))
                .and_then(|bytes| whole::<GuardKept>(bytes));
            let (kind, held_by, individual) = said.unwrap_or((None, None, false));
            Guard { kind, held_by, individual }
        };
        self.count_all(guard_of);
        true
    }

    /// Every row of the image is in: each document is counted once, by the rows as they stand, and the inverted index
    /// is made of them all.
    pub fn settle(&mut self, kept: &KeptRows, kinds: Option<&Kinds>) {
        for (key, row) in kept.here().iter().map(|(key, kept)| (key, &kept.row)) {
            if key.table == TABLE_DOCUMENT {
                self.count_document(key, row);
            }
            if super::CONTENT.contains(&key.table) {
                self.kinds_changed(key, None, Some((row.place, &row.kind)));
            }
        }
        self.count_all(|doc| Guard::read(&doc.of.0, kinds, kept));
    }

    /// Counts each document once, in the facet `guard_of` its row gives it, and makes the inverted index of them all.
    fn count_all(&mut self, guard_of: impl Fn(&Doc) -> Guard) {
        for number in 0..self.next {
            let Some(doc) = self.doc(number).cloned() else { continue };
            let facet = guard_of(&doc).facet(&doc);
            let facet = self.count(facet, &doc, true);
            let page = Arc::make_mut(self.pages.make_mut(number as usize / PAGE));
            page.columns.facet[number as usize % PAGE] = facet;
        }
        let mut stretches = Vec::new();
        while self.next - self.through >= super::RECENT {
            let end = self.next.min(self.through + Segment::widest());
            stretches.push((self.through, end));
            self.through = end;
        }
        self.segments = Arc::new(self.segments_of(&stretches));
    }

    /// The numbers of documents and terms are settled. Each maker claims a stretch, but
    /// its place in the index depends only on the stretch, never on which maker finishes first.
    pub(super) fn segments_of(&self, stretches: &[(u32, u32)]) -> Vec<Arc<Segment>> {
        let known = self.dictionary.len();
        let make = |&(first, end): &(u32, u32)| {
            let docs = (first..end).filter_map(|n| Some((n, self.doc(n)?.as_ref())));
            Arc::new(Segment::of(first, end, known, docs))
        };
        let makers = if stretches.len() < 2 {
            stretches.len()
        } else {
            std::thread::available_parallelism()
                .map_or(1, std::num::NonZero::get)
                .min(SEGMENT_MAKERS)
                .min(stretches.len())
        };
        if makers < 2 {
            return stretches.iter().map(make).collect();
        }

        let next = AtomicUsize::new(0);
        let made: Vec<OnceLock<Arc<Segment>>> =
            (0..stretches.len()).map(|_| OnceLock::new()).collect();
        let work = || loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(stretch) = stretches.get(at) else {
                break;
            };
            made[at].get_or_init(|| make(stretch));
        };
        std::thread::scope(|scope| {
            for _ in 1..makers {
                let maker = std::thread::Builder::new().name("store-segment".into());
                if maker.spawn_scoped(scope, work).is_err() {
                    break;
                }
            }
            // The caller takes all remaining stretches even if no thread could start.
            work();
        });
        made.into_iter()
            .map(|slot| slot.into_inner().expect("every stretch made"))
            .collect()
    }

    /// The mark of a word document kept as a row, uncounted; [`Words::settle`] counts it.
    fn count_document(&mut self, key: &RowKey, row: &Row) {
        match whole::<(Header, ByChannel)>(&row.body).filter(|_| row.kind == TABLE_DOCUMENT) {
            Some((of, length)) => {
                let document = Some(Box::new(key.clone()));
                self.place(Doc { document, ..Doc::empty(of, row, 0, length) }, None);
            }
            None => self.unusable += 1,
        }
    }

    /// A vault of before the lists held the words: each row whose postings, word document and list are what Memory
    /// wrote in one act gets the one list it would be written with today, and those rows go. What does not fit
    /// together stays as it came and reads as it did. True when a row was packed.
    pub fn pack_lists(&mut self, rows: &mut KeptRows, kinds: Option<&Kinds>) -> bool {
        let alone: Vec<u32> = self.docs().filter(|(_, doc)| doc.list.is_none() && doc.document.is_none()).map(|(n, _)| n).collect();
        let mut packed = false;
        for number in alone {
            let Some((doc, list, document)) = self.packs(rows, number) else { continue };
            for number in self.docs_of(&list.key).to_vec() {
                self.kill(number);
            }
            rows.drop_key(&list);
            rows.drop_key(&document);
            self.add(rows, kinds, doc);
            packed = true;
        }
        packed
    }

    /// The whole list the postings of document `number` make with the list and the word document kept as rows beside
    /// them, and the keys of those two. `None` also where the row has a posting or a word document more than these,
    /// written by itself since: no list says it, and packed it would be lost.
    pub(super) fn packs(&self, rows: &KeptRows, number: u32) -> Option<(Doc, RowKey, RowKey)> {
        let doc = self.doc(number)?;
        let key = RowKey::new(TABLE_LIST, encoded(&doc.of.0));
        let list = rows.get(&key).filter(|_| self.docs_of(&key.key).len() == 2)?;
        let same = |kept: &Kept| kept.seq == doc.seq && kept.row.place == doc.of.1 && kept.row.stamp == doc.stamp && kept.row.readers == doc.readers;
        let (of, terms, sum, edges, text) = whole::<OldList>(&list.row.body)?;
        let fits = same(&list)
            && list.row.kind == TABLE_LIST
            && of == doc.of
            && sum == Some(super::total(doc.length))
            && terms.len() == doc.terms.len();
        if !fits {
            return None;
        }
        let document = RowKey::new(TABLE_DOCUMENT, doc.document_key());
        let word_document = rows.get(&document)?;
        if word_document.seq != doc.seq || word_document.row != doc.word_document() {
            return None;
        }
        let mut made = Doc { list: Some(super::Rest { edges, text }), terms: Vec::new(), frequency: Vec::new(), large: Vec::new(), ..(**doc).clone() };
        for term in &terms {
            let term = self.dictionary.number(term)?;
            made.push(term, doc.frequency_at(doc.position(term)?));
        }
        Some((made, key, document))
    }
}

/// A list as Memory wrote it before it held the words.
type OldList = (Header, Vec<core_base::fingerprint::Id>, Option<u32>, Vec<(core_base::fingerprint::Id, core_base::fingerprint::Id)>, bool);
