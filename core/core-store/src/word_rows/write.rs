//! The words of a moment as the sorted run of their file ([`super::paged`]). What the file of before holds and no
//! change touched is carried over as it lies, a page at a time; only the changes since are made in memory.

use super::image::{GuardKept, KEPT_AS_ROWS};
use super::paged::{self, Base, CHUNK, META, Meta, PAGED, Told, own};
use super::{Id, PAGE, Segment, TERM, Words, bytes_of};
use crate::pages::file::{Entry, Held, Slot, Unread};
use crate::pages::merge::{Merge, Run};
use crate::pages::stand::{Fault, Stand};
use crate::pages::{
    PART_ROWS, PART_WORD_BY_ROW, PART_WORD_COLS, PART_WORD_DOC, PART_WORD_GUARD, PART_WORD_KINDS, PART_WORD_LOTS,
    PART_WORD_META,
};
use crate::state::over::row_slot;
use core_rows::words::TABLE_LIST;
use std::collections::VecDeque;
use std::iter::Peekable;

fn bytes(slot: Slot, bytes: Vec<u8>) -> (Slot, Entry) {
    (slot, Entry { seq: 0, held: Held::Bytes(bytes) })
}

/// `run` with what `stands` says no to left out.
fn standing<'a>(
    run: impl Iterator<Item = Result<(Slot, Entry), Unread>> + 'a,
    stands: impl Fn(&Slot) -> bool + 'a,
) -> Run<'a> {
    Box::new(run.filter(move |next| next.as_ref().map_or(true, |(slot, _)| stands(slot))))
}

/// The file of before under what is made of the changes, both in the order of their slots.
fn over<'a>(here: impl Iterator<Item = (Slot, Entry)> + 'a, below: Option<Run<'a>>) -> Run<'a> {
    let here: Run<'a> = Box::new(here.map(Ok));
    match below {
        Some(below) => Box::new(Merge::new(vec![here, below], true)),
        None => here,
    }
}

impl Words {
    /// True when the file of the words that `stand` names says all of these words already.
    pub fn stand_in(&self, stand: &Stand) -> bool {
        let file = self.base.as_ref().map(|base| base.open.file.name());
        !self.dirty && file.is_some() && file == stand.words.as_ref().map(|open| open.file.name())
    }

    /// The words to be written: what a read of them cannot give is theirs alone to tell ([`Words::unread`]).
    pub fn to_write(&self) -> Words {
        Words { fault: Fault::default(), ..self.clone() }
    }

    pub fn unread(&self) -> Option<Unread> {
        self.fault.seen()
    }

    /// Everything the file of the words holds, in the order of its slots; nothing for a vault with no words.
    pub fn run(&self) -> Run<'_> {
        if self.standing == 0 && self.unusable == 0 && self.kinds.len() == 0 {
            return Box::new(std::iter::empty());
        }
        let parts = [self.rows_run(), self.guards_run(), self.kinds_run(), self.meta_run(), self.columns_run()];
        let documents = [self.documents_run(), self.by_row_run()];
        let lots = std::iter::once_with(|| self.lots_run());
        Box::new(parts.into_iter().chain(documents).chain(lots).flatten())
    }

    fn below(&self, part: u8, stands: impl Fn(&Slot) -> bool + 'static) -> Option<Run<'_>> {
        self.base.as_ref().map(|base| standing(base.part(part), stands))
    }

    /// The lists, and the postings that came as rows of their own.
    fn rows_run(&self) -> Run<'_> {
        let mut here = self.written();
        here.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let here = here.into_iter().map(|(key, which)| {
            let (row, seq) = self.row_written(which);
            (row_slot(&key), Entry { seq, held: Held::Row(row) })
        });
        let stands = |slot: &Slot| match slot.table == TABLE_LIST {
            true => self.list_stands_below(&slot.key),
            false => self.posting_stands_below(&slot.key),
        };
        over(here, self.base.as_ref().map(|base| standing(base.part(PART_ROWS), stands)))
    }

    /// For each row a document is of, what an open that numbers the documents anew reads of it and of the rows beside
    /// it ([`GuardKept`]), where that is anything.
    fn guards_run(&self) -> Run<'_> {
        let guard = |row: &Vec<u8>| {
            let guard = self.guard_of(row).filter(|guard| *guard != (None, None, false))?;
            Some(bytes(own(PART_WORD_GUARD, row.clone()), bytes_of(&guard)))
        };
        if self.base.is_none() {
            return over(self.by_row.iter().filter_map(move |(row, _)| guard(row)), None);
        }
        let touched = self.touched.clone();
        let below = self.below(PART_WORD_GUARD, move |slot| !touched.contains_key(&slot.key));
        over(self.touched.iter().filter_map(move |(row, _)| guard(row)), below)
    }

    fn guard_of(&self, row: &[u8]) -> Option<GuardKept> {
        let mut guard: Option<GuardKept> = None;
        for number in self.docs_of(row).iter() {
            let (Some(said), Some(facet)) = (self.said(*number), self.facet_of(*number)) else { continue };
            // A document with readers of its own is individual whatever its row says: the row's word is read from one
            // that has none.
            let individual = facet.individual && said.doc.readers.is_none();
            match &mut guard {
                Some(guard) => guard.2 |= individual,
                None => guard = Some((facet.kind, facet.held_by, individual)),
            }
        }
        guard
    }

    /// How many rows of each content table stand at each place under each kind, and the marks of the file.
    fn kinds_run(&self) -> Run<'_> {
        let mut out = vec![bytes(own(PART_WORD_KINDS, PAGED.to_vec()), Vec::new())];
        // A word document kept as a row counts for a document with no posting and no list.
        if self.unusable > 0 || self.kept_documents > 0 {
            out.push(bytes(own(PART_WORD_KINDS, KEPT_AS_ROWS.to_vec()), Vec::new()));
        }
        for ((table, place, kind), count) in self.kinds.iter() {
            let key = bytes_of(&(*place, kind.clone()));
            let slot = Slot { part: PART_WORD_KINDS, table: table.clone(), key };
            out.push(bytes(slot, count.to_le_bytes().to_vec()));
        }
        out.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        over(out.into_iter(), None)
    }

    fn meta_run(&self) -> Run<'_> {
        let meta = Meta {
            next: self.next,
            standing: self.standing,
            kept_documents: self.kept_documents,
            postings: self.postings as u64,
            lists: self.lists as u64,
            unusable: self.unusable as u64,
            next_facet: self.next_facet,
            facets: self.sums.iter().map(|(number, (facet, sum))| (*number, facet.clone(), sum.clone())).collect(),
        };
        let slot = own(PART_WORD_META, META.to_vec());
        over(std::iter::once_with(move || bytes(slot, bytes_of(&meta))), None)
    }

    fn columns_run(&self) -> Run<'_> {
        let page = |(n, page): (usize, &_)| {
            let slot = own(PART_WORD_COLS, (n as u32).to_be_bytes().to_vec());
            bytes(slot, paged::columns_plain(page))
        };
        over(self.columns.iter().map(|page| page.as_ref()).enumerate().map(page), None)
    }

    fn documents_run(&self) -> Run<'_> {
        let here = self.docs().map(|(number, doc)| {
            let plain = Told::plain(doc, &self.dictionary.read().ids);
            bytes(own(PART_WORD_DOC, number.to_be_bytes().to_vec()), plain)
        });
        let killed = self.killed.clone();
        let stands = move |slot: &Slot| {
            let number = paged::number_in(slot);
            killed.len() == 0 || !number.is_ok_and(|number| killed.contains_key(&number))
        };
        over(here, self.below(PART_WORD_DOC, stands))
    }

    fn by_row_run(&self) -> Run<'_> {
        let entry = |row: &Vec<u8>, docs: &[u32]| {
            let numbers = docs.iter().flat_map(|number| number.to_le_bytes()).collect();
            bytes(own(PART_WORD_BY_ROW, row.clone()), numbers)
        };
        if self.base.is_none() {
            return over(self.by_row.iter().map(move |(row, docs)| entry(row, docs)), None);
        }
        let changed = self.touched.iter().filter(|(_, documents)| **documents);
        let here = changed.filter_map(move |(row, _)| {
            let docs = self.docs_of(row);
            (!docs.is_empty()).then(|| entry(row, &docs))
        });
        let touched = self.touched.clone();
        over(here, self.below(PART_WORD_BY_ROW, move |slot| touched.get(&slot.key) != Some(&true)))
    }

    fn lots_run(&self) -> Run<'_> {
        // The newest documents are in no segment: one is made of them here, so each term is found by a search of a few
        // lists and no document is gone through for it.
        let mut segments: Vec<_> = self.segments.iter().cloned().collect();
        if self.through < self.next {
            let docs = (self.through..self.next).filter_map(|n| Some((n, self.here(n)?.as_ref())));
            segments.push(Segment::of(self.through, self.next, self.dictionary.len(), docs).into());
        }
        let mut terms: Vec<(Id, u32)> = match self.docs().next() {
            Some(_) => self.dictionary.read().ids.iter().copied().zip(0..).collect(),
            None => Vec::new(),
        };
        terms.sort_unstable();
        let below: Run<'_> = match &self.base {
            Some(base) => Box::new(base.part(PART_WORD_LOTS)),
            None => Box::new(std::iter::empty()),
        };
        Box::new(Lots {
            words: self,
            segments,
            here: terms.into_iter().peekable(),
            below: below.peekable(),
            ready: VecDeque::new(),
        })
    }
}

/// The postings of every term in the order of the terms, those of the file of before with those made since.
struct Lots<'a> {
    words: &'a Words,
    segments: Vec<std::sync::Arc<Segment>>,
    here: Peekable<std::vec::IntoIter<(Id, u32)>>,
    below: Peekable<Run<'a>>,
    ready: VecDeque<(Slot, Entry)>,
}

impl Lots<'_> {
    /// The stretches the file of before holds of the term its run is at.
    fn take_below(&mut self, term: &Id) -> Result<Vec<(Slot, Entry)>, Unread> {
        let stored = term.to_stored();
        let of_term = |next: &Result<(Slot, Entry), Unread>| match next {
            Ok((slot, _)) => slot.key.get(..TERM) == Some(&stored[..]),
            Err(_) => true,
        };
        let mut out = Vec::new();
        while let Some(next) = self.below.next_if(of_term) {
            out.push(next?);
        }
        Ok(out)
    }

    /// The next term's postings are made ready. False when no term is left.
    fn more(&mut self) -> Result<bool, Unread> {
        let below = match self.below.peek() {
            Some(Ok((slot, _))) => Some(Base::lot_of(slot)?.0),
            Some(Err(unread)) => return Err(unread.clone()),
            None => None,
        };
        let here = self.here.peek().map(|(term, _)| *term);
        let Some(term) = below.into_iter().chain(here).min() else { return Ok(false) };
        let old = if below == Some(term) { self.take_below(&term)? } else { Vec::new() };
        let (mut documents, mut frequency) = (Vec::new(), Vec::new());
        if let Some((_, number)) = self.here.next_if(|(here, _)| *here == term) {
            for lot in self.segments.iter().filter_map(|segment| segment.lot(number)) {
                for (document, packed) in lot.documents.iter().zip(lot.frequency.iter()) {
                    if self.words.here(*document).is_some() {
                        documents.push(*document);
                        frequency.push(*packed);
                    }
                }
            }
        }
        if documents.is_empty() && self.words.killed.len() == 0 {
            self.ready.extend(old);
            return Ok(true);
        }
        let (mut all, mut packed) = (Vec::new(), Vec::new());
        for (_, entry) in &old {
            let Held::Bytes(bytes) = &entry.held else {
                return Err(Unread::Damaged("the postings of a term are no bytes".into()));
            };
            paged::chunk_read(bytes, &mut all, &mut packed)?;
        }
        let was = all.len();
        let mut stands = all.iter().map(|document| !self.words.killed.contains_key(document)).collect::<Vec<_>>();
        if documents.is_empty() && !stands.contains(&false) {
            self.ready.extend(old);
            return Ok(true);
        }
        stands.extend(std::iter::repeat_n(true, documents.len()));
        debug_assert_eq!(stands.len(), was + documents.len());
        all.extend(documents);
        packed.extend(frequency);
        let keep = |values: Vec<u32>| -> Vec<u32> {
            values.into_iter().zip(&stands).filter(|(_, stands)| **stands).map(|(value, _)| value).collect()
        };
        let (all, packed) = (keep(all), keep(packed));
        let chunks = all.len().div_ceil(CHUNK);
        for (n, (documents, frequency)) in all.chunks(CHUNK).zip(packed.chunks(CHUNK)).enumerate() {
            let key = [&term.to_stored()[..], &(n as u32).to_be_bytes()].concat();
            let plain = paged::chunk_plain(documents, frequency, n + 1 < chunks);
            self.ready.push_back(bytes(own(PART_WORD_LOTS, key), plain));
        }
        Ok(true)
    }
}

impl Iterator for Lots<'_> {
    type Item = Result<(Slot, Entry), Unread>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(entry) = self.ready.pop_front() {
                return Some(Ok(entry));
            }
            match self.more() {
                Ok(true) => {}
                Ok(false) => return None,
                Err(unread) => {
                    self.here = Vec::new().into_iter().peekable();
                    self.below = (Box::new(std::iter::empty()) as Run<'_>).peekable();
                    return Some(Err(unread));
                }
            }
        }
    }
}

const _: () = assert!(PAGE == 256, "the file of the words holds columns of 256 documents");
