//! What the parts of a file of the words say of each other, held together while one is written over another: a file
//! whose parts deny each other is not carried over, it is damage.
//!
//! Nothing is kept of a document for it. Each thing that two parts say is made a number, and the numbers of either
//! part are summed: the parts go in orders of their own, and the sums are the same when they say the same things.

use super::below::damaged;
use super::paged::{Base, chunk_read, mixed, number_in, word_mark, words_sum};
use super::{Doc, ListBody, Mark, PAGE, Words, bytes_of, encoded, packed, posting_read, total};
use crate::RowKey;
use crate::pages::file::{Entry, Held, Slot, Unread};
use crate::pages::merge::Run;
use crate::pages::{PART_ROWS, PART_WORD_BY_ROW, PART_WORD_DOC, PART_WORD_LOTS};
use core_rows::words::{ByChannel, LARGE, TABLE_LIST};
use std::collections::BTreeSet;
use std::hash::{DefaultHasher, Hash, Hasher};

/// A number of this one file while it is written; it is never kept.
fn mark(of: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

/// What the postings of a document are weighed by: a stretch of postings names the number and not the row.
fn weight(document: u32) -> u128 {
    u128::from(mixed(u64::from(document)) | 1)
}

/// What the documents say of the other parts, or the other parts themselves.
#[derive(Default, PartialEq)]
struct Sums {
    /// How many lists, postings, and postings under their terms.
    lists: u64,
    postings: u64,
    under_terms: u64,
    /// Each list: whose it is, its commit, its words.
    list: u64,
    /// Each posting that is a row of its own.
    alone: u64,
    /// Each document of a row, under the key of the row.
    of_row: u64,
    /// Each posting under its term, weighed by its document.
    words: u128,
}

impl Sums {
    fn list(
        &mut self,
        of: &[u8],
        seq: u64,
        length: ByChannel,
        terms: u64,
        words: u128,
        large: u64,
    ) {
        self.lists += 1;
        self.postings += terms;
        add(&mut self.list, mark((of, seq, length, terms, words, large)));
    }

    fn alone(&mut self, of: &[u8], seq: u64, length: ByChannel, term: &[u8], frequency: ByChannel) {
        self.postings += 1;
        add(&mut self.alone, mark((of, seq, length, term, frequency)));
    }
}

fn add(sum: &mut u64, n: u64) {
    *sum = sum.wrapping_add(n);
}

/// The entries of a file of the words as they are written, and at the end an error unless they agree.
pub(super) struct Agreeing<'a> {
    words: &'a Words,
    run: Run<'a>,
    /// By the documents, and by the parts they are of.
    told: Sums,
    held: Sums,
    standing: u64,
    ended: bool,
}

impl<'a> Agreeing<'a> {
    pub fn of(words: &'a Words, run: Run<'a>) -> Agreeing<'a> {
        Agreeing {
            words,
            run,
            told: Sums::default(),
            held: Sums::default(),
            standing: 0,
            ended: false,
        }
    }

    fn take(&mut self, slot: &Slot, entry: &Entry) -> Result<(), Unread> {
        match (slot.part, &entry.held) {
            (PART_ROWS, Held::Row(row)) if slot.table == TABLE_LIST => {
                let read = postcard::from_bytes::<ListBody>(&row.body).ok();
                let read =
                    read.and_then(|(of, ids, sum, _, _, counted)| Some((of, ids, sum, counted?)));
                let (of, ids, sum, counted) =
                    read.ok_or_else(|| damaged("a list that cannot be read"))?;
                let fits = row.place == of.1
                    && encoded(&of.0) == slot.key
                    && ids.len() == counted.frequency.len()
                    && sum == Some(total(counted.length));
                if !fits {
                    return Err(damaged("a list that is not its row's"));
                }
                let plain = |frequency: &ByChannel| packed(frequency).unwrap_or(LARGE);
                let words = words_sum(ids.iter().zip(counted.frequency.iter().map(plain)));
                let large = ids
                    .iter()
                    .zip(&counted.frequency)
                    .filter(|(_, frequency)| plain(frequency) == LARGE);
                let large = large.fold(0u64, |sum, (id, frequency)| {
                    sum.wrapping_add(mark((id.to_stored(), frequency)))
                });
                let of = bytes_of(&(&of, row.stamp, &row.readers));
                self.held.list(
                    &of,
                    entry.seq,
                    counted.length,
                    ids.len() as u64,
                    words,
                    large,
                );
            }
            (PART_ROWS, Held::Row(row)) => {
                let key = RowKey::new(slot.table.clone(), slot.key.clone());
                let read = posting_read(&key, row)
                    .ok_or_else(|| damaged("a posting that cannot be read"))?;
                let (term, of, frequency, length) = read;
                let of = bytes_of(&(&of, row.stamp, &row.readers));
                self.held
                    .alone(&of, entry.seq, length, &term.to_stored(), frequency);
            }
            (PART_WORD_DOC, Held::Bytes(_)) => self.document(number_in(slot)?, entry)?,
            (PART_WORD_BY_ROW, Held::Bytes(bytes)) => self.of_row(&slot.key, bytes)?,
            (PART_WORD_LOTS, Held::Bytes(bytes)) => {
                let (term, _) = Base::lot_of(slot)?;
                let (mut documents, mut frequency) = (Vec::new(), Vec::new());
                chunk_read(bytes, &mut documents, &mut frequency)?;
                self.held.under_terms += documents.len() as u64;
                // Most postings of a term are as frequent as the one before.
                let (mut of, mut mark) = (frequency[0], word_mark(&term, frequency[0]));
                for (document, packed) in documents.into_iter().zip(frequency) {
                    if packed != of {
                        (of, mark) = (packed, word_mark(&term, packed));
                    }
                    self.held.words = self
                        .held
                        .words
                        .wrapping_add(mark.wrapping_mul(weight(document)));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn document(&mut self, number: u32, entry: &Entry) -> Result<(), Unread> {
        let told = Base::told_in(entry.clone())?;
        self.words.fits(number, &told)?;
        let doc = &told.doc;
        if !self.in_its_facet(number, doc) {
            return Err(damaged("a document in another facet than its own"));
        }
        self.standing += 1;
        let of = bytes_of(&(&doc.of, doc.stamp, &doc.readers));
        if doc.list.is_some() {
            let large = told.large().iter();
            let large = large.fold(0u64, |sum, (id, frequency)| {
                sum.wrapping_add(mark((id.to_stored(), frequency)))
            });
            self.told.list(
                &of,
                doc.seq,
                doc.length,
                u64::from(told.terms),
                told.words,
                large,
            );
        }
        for (term, packed) in told.alone() {
            let frequency = told
                .frequency(term, *packed)
                .ok_or_else(|| damaged("a frequency it does not say"))?;
            self.told
                .alone(&of, doc.seq, doc.length, &term.to_stored(), frequency);
        }
        self.told.under_terms += u64::from(told.terms);
        self.told.words = self
            .told
            .words
            .wrapping_add(told.words.wrapping_mul(weight(number)));
        add(
            &mut self.told.of_row,
            mark((&encoded(&doc.of.0)[..], number)),
        );
        Ok(())
    }

    /// True when `doc` counts under its own table, place, level and sources, or nowhere where a source is unknown.
    fn in_its_facet(&self, number: u32, doc: &Doc) -> bool {
        let (key, place, _, level, marks) = &doc.of;
        let sources = marks.iter().map(|mark| match mark {
            Mark::Seen { place, level, .. } => Some((*place, *level)),
            Mark::Unknown => None,
        });
        let (sources, facet) = (
            sources.collect::<Option<BTreeSet<_>>>(),
            self.words.facet_of(number),
        );
        match (&sources, &facet) {
            (Some(sources), Some(facet)) => {
                let (table, at, of_level) = &facet.ground;
                *table == key.table && at == place && of_level == level && facet.sources == *sources
            }
            (None, None) => true,
            _ => false,
        }
    }

    /// The documents of one row: all are scored as one of them.
    fn of_row(&mut self, row: &[u8], bytes: &[u8]) -> Result<(), Unread> {
        let (numbers, _) = bytes.as_chunks::<4>();
        let docs: Vec<u32> = numbers
            .iter()
            .map(|number| u32::from_le_bytes(*number))
            .collect();
        if !self.words.scored_as_one(&docs) {
            return Err(damaged("documents of a row that are not scored as one"));
        }
        for number in docs {
            add(&mut self.held.of_row, mark((row, number)));
        }
        Ok(())
    }

    fn agrees(&self) -> bool {
        let Words {
            standing,
            lists,
            postings,
            ..
        } = self.words;
        self.told == self.held
            && self.standing == *standing
            && self.told.lists == *lists as u64
            && self.told.postings == *postings as u64
    }
}

impl Iterator for Agreeing<'_> {
    type Item = Result<(Slot, Entry), Unread>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.ended {
            return None;
        }
        let next = match self.run.next() {
            Some(Ok((slot, entry))) => Some(self.take(&slot, &entry).map(|()| (slot, entry))),
            None if !self.agrees() => Some(Err(damaged("parts that do not say the same"))),
            other => other,
        };
        self.ended = !matches!(next, Some(Ok(_)));
        next
    }
}

const _: () = assert!(PAGE.is_multiple_of(32), "a bit for each document of a page");
