//! The words of a moment to the disk and back: what of them an image holds, the rows of an image taken in without a
//! count until all are there, and the vaults of before, whose every posting was a row of its own.

use super::{Doc, Guard, Header, Kinds, PAGE, Segment, Words, encoded, posting_parts, posting_read, whole};
use crate::rows::Kept;
use crate::shared::TableMap;
use crate::{Row, RowKey};
use core_rows::words::{ByChannel, TABLE_DOCUMENT, TABLE_LIST, TABLE_POSTING};
use std::sync::Arc;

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

    /// Takes in one row of an image, uncounted and with no commit; false when it is to be kept as a row.
    pub fn take_in(&mut self, key: &RowKey, row: &Row) -> bool {
        if key.table == TABLE_LIST {
            let doc = self.list_read(key, row, 0);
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
        let doc = Doc::empty(of, row, 0, length);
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

    /// Every row of the image is in: each document is counted once, by the rows as they stand, and the inverted index
    /// is made of them all.
    pub fn settle(&mut self, kept: &TableMap<Kept>, kinds: Option<&Kinds>) {
        for (key, row) in kept.iter().map(|(key, kept)| (key, &kept.row)) {
            if key.table == TABLE_DOCUMENT {
                self.count_document(key, row);
            }
            if super::CONTENT.contains(&key.table) {
                self.kinds_changed(key, None, Some(row));
            }
        }
        for number in 0..self.next {
            let Some(doc) = self.doc(number).cloned() else { continue };
            let facet = Guard::read(&doc.of.0, kinds, kept).facet(&doc);
            let facet = self.count(facet, &doc, true);
            let page = Arc::make_mut(self.pages.make_mut(number as usize / PAGE));
            page.columns.facet[number as usize % PAGE] = facet;
        }
        let mut segments = Vec::new();
        while self.next - self.through >= super::RECENT {
            let end = self.next.min(self.through + Segment::widest());
            let docs = (self.through..end).filter_map(|n| Some((n, self.doc(n)?.as_ref())));
            segments.push(Arc::new(Segment::of(self.through, end, self.dictionary.len(), docs)));
            self.through = end;
        }
        self.segments = Arc::new(segments);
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
    pub fn pack_lists(&mut self, rows: &mut TableMap<Kept>, kinds: Option<&Kinds>) -> bool {
        let alone: Vec<u32> = self.docs().filter(|(_, doc)| doc.list.is_none() && doc.document.is_none()).map(|(n, _)| n).collect();
        let mut packed = false;
        for number in alone {
            let Some((doc, list, document)) = self.packs(rows, number) else { continue };
            for number in self.docs_of(&list.key).to_vec() {
                self.kill(number);
            }
            rows.remove(&list);
            rows.remove(&document);
            self.add(rows, kinds, doc);
            packed = true;
        }
        packed
    }

    /// The whole list the postings of document `number` make with the list and the word document kept as rows beside
    /// them, and the keys of those two. `None` also where the row has a posting or a word document more than these,
    /// written by itself since: no list says it, and packed it would be lost.
    pub(super) fn packs(&self, rows: &TableMap<Kept>, number: u32) -> Option<(Doc, RowKey, RowKey)> {
        let doc = self.doc(number)?;
        let key = RowKey::new(TABLE_LIST, encoded(&doc.of.0));
        let list = rows.get(&key).filter(|_| self.docs_of(&key.key).len() == 2)?;
        let same = |kept: &Kept| kept.seq == doc.seq && kept.row.place == doc.of.1 && kept.row.stamp == doc.stamp && kept.row.readers == doc.readers;
        let (of, terms, sum, edges, text) = whole::<OldList>(&list.row.body)?;
        let fits = same(list) && list.row.kind == TABLE_LIST && of == doc.of && sum == Some(super::total(doc.length)) && terms.len() == doc.terms.len();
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
