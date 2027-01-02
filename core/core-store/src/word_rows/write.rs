//! The words of a moment as the sorted run of their file ([`super::paged`]). What the file of before holds and no
//! change touched is carried over as it lies, a page at a time; only the changes since are made in memory.

use super::agree::Agreeing;
use super::below::damaged;
use super::image::{GuardKept, KEPT_AS_ROWS};
use super::paged::{self, Base, CHUNK, META, Meta, PAGED, Told, own};
use super::{Id, PAGE, Segment, TOLD_TOGETHER, Words, bytes_of};
use crate::engine::hold;
use crate::pages::file::{Entry, Held, Slot, Unread};
use crate::pages::merge::{Merge, Run};
use crate::pages::stand::{Fault, Stand};
use crate::pages::{
    PART_ROWS, PART_WORD_BY_ROW, PART_WORD_COLS, PART_WORD_DOC, PART_WORD_GUARD, PART_WORD_KINDS,
    PART_WORD_LOTS, PART_WORD_META,
};
use crate::state::over::row_slot;
use core_rows::words::{NO_FACET, Page, TABLE_LIST};
use std::borrow::Cow;
use std::iter::Peekable;
use std::sync::Arc;

fn bytes(slot: Slot, bytes: Vec<u8>) -> (Slot, Entry) {
    (
        slot,
        Entry {
            seq: 0,
            held: Held::Bytes(bytes),
        },
    )
}

/// `run` with what `stands` says no to left out. An entry it cannot judge is the error it gives.
fn standing<'a>(
    run: impl Iterator<Item = Result<(Slot, Entry), Unread>> + 'a,
    stands: impl Fn(&Slot, &Entry) -> Result<bool, Unread> + 'a,
) -> Run<'a> {
    Box::new(run.filter_map(move |next| {
        let judged =
            next.and_then(|(slot, entry)| Ok(stands(&slot, &entry)?.then_some((slot, entry))));
        judged.transpose()
    }))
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
        Words {
            fault: Fault::default(),
            ..self.clone()
        }
    }

    pub fn unread(&self) -> Option<Unread> {
        self.fault.seen()
    }

    /// Everything the file of the words holds, in the order of its slots; nothing for a vault with no words. Where it is
    /// written over a file of before, the parts are held against each other ([`Agreeing`]).
    pub fn run(&self) -> Run<'_> {
        if self.standing == 0 && self.unusable == 0 && self.kinds.len() == 0 {
            return Box::new(std::iter::empty());
        }
        let parts = [
            self.rows_run(),
            self.guards_run(),
            self.kinds_run(),
            self.meta_run(),
            self.columns_run(),
        ];
        let documents = [self.documents_run(), self.by_row_run()];
        let lots = std::iter::once_with(|| self.lots_run());
        let all: Run<'_> = Box::new(parts.into_iter().chain(documents).chain(lots).flatten());
        match self.base {
            Some(_) => Box::new(Agreeing::of(self, all)),
            None => all,
        }
    }

    fn below<'a>(
        &'a self,
        part: u8,
        stands: impl Fn(&Slot, &Entry) -> Result<bool, Unread> + 'a,
    ) -> Option<Run<'a>> {
        self.base
            .as_ref()
            .map(|base| standing(base.part(part), stands))
    }

    /// The lists, and the postings that came as rows of their own.
    fn rows_run(&self) -> Run<'_> {
        let mut here = self.written();
        here.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let here = here.into_iter().map(|(key, which)| {
            let (row, seq) = self.row_written(which);
            (
                row_slot(&key),
                Entry {
                    seq,
                    held: Held::Row(row),
                },
            )
        });
        let stands = |slot: &Slot, _: &Entry| {
            Ok(match slot.table == TABLE_LIST {
                true => self.list_stands_below(&slot.key),
                false => self.posting_stands_below(&slot.key),
            })
        };
        over(here, self.below(PART_ROWS, stands))
    }

    /// For each row a document is of, what an open that numbers the documents anew reads of it and of the rows beside
    /// it ([`GuardKept`]), where that is anything.
    fn guards_run(&self) -> Run<'_> {
        let guard = |row: &Vec<u8>| {
            let guard = self
                .guard_of(row)
                .filter(|guard| *guard != (None, None, false))?;
            Some(bytes(own(PART_WORD_GUARD, row.clone()), bytes_of(&guard)))
        };
        if self.base.is_none() {
            return over(
                self.by_row.iter().filter_map(move |(row, _)| guard(row)),
                None,
            );
        }
        let touched = self.touched.clone();
        let below = self.below(PART_WORD_GUARD, move |slot, _| {
            Ok(!touched.contains_key(&slot.key))
        });
        over(
            self.touched.iter().filter_map(move |(row, _)| guard(row)),
            below,
        )
    }

    fn guard_of(&self, row: &[u8]) -> Option<GuardKept> {
        let mut guard: Option<GuardKept> = None;
        for number in self.docs_of(row).iter() {
            let (Some(said), Some(facet)) = (self.said(*number), self.facet_of(*number)) else {
                continue;
            };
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
            out.push(bytes(
                own(PART_WORD_KINDS, KEPT_AS_ROWS.to_vec()),
                Vec::new(),
            ));
        }
        for ((table, place, kind), count) in self.kinds.iter() {
            let key = bytes_of(&(*place, kind.clone()));
            let slot = Slot {
                part: PART_WORD_KINDS,
                table: table.clone(),
                key,
            };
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
            facets: self
                .sums
                .iter()
                .map(|(number, (facet, sum))| (*number, facet.clone(), sum.clone()))
                .collect(),
        };
        let slot = own(PART_WORD_META, META.to_vec());
        // What an open would refuse is not written.
        Box::new(std::iter::once_with(move || {
            let columns: Vec<Arc<Page>> = self.columns.iter().cloned().collect();
            match meta.agrees(&columns) {
                true => Ok(bytes(slot, bytes_of(&meta))),
                false => Err(damaged("sums that its columns do not have")),
            }
        }))
    }

    fn columns_run(&self) -> Run<'_> {
        hold(&self.holes).clear();
        let page = |(n, page): (u32, &Arc<Page>)| {
            let slot = own(PART_WORD_COLS, n.to_be_bytes().to_vec());
            Ok(bytes(
                slot,
                paged::columns_plain(self.without_holes(n, page)?.as_ref()),
            ))
        };
        Box::new((0..).zip(self.columns.iter()).map(page))
    }

    /// Page `n` of the columns with nothing in the places of documents that have gone. [`Words::kill`] leaves nothing
    /// there; a file of an older build may hold the length of one still. A document with a source that is unknown
    /// counts in no facet either and stands all the same, so each such place is asked for its document.
    fn without_holes<'a>(&self, n: u32, page: &'a Page) -> Result<Cow<'a, Page>, Unread> {
        let first = n * PAGE as u32;
        let used = |at: &usize| {
            page.facet[*at] == NO_FACET
                && (page.length[*at] != [0; 4] || page.scored_as[*at] != 0 || page.counts_at(*at))
        };
        let asked: Vec<u32> = (0..PAGE)
            .filter(used)
            .map(|at| first + at as u32)
            .filter(|n| self.here(*n).is_none())
            .collect();
        let mut out = Cow::Borrowed(page);
        for together in asked.chunks(TOLD_TOGETHER) {
            let below: Vec<u32> = together
                .iter()
                .copied()
                .filter(|number| *number < self.in_file() && !self.killed.contains_key(number))
                .collect();
            let told = match &self.base {
                Some(base) if !below.is_empty() => base.told_each(&below)?,
                _ => Vec::new(),
            };
            let stand: Vec<u32> = below
                .into_iter()
                .zip(told)
                .filter_map(|(number, told)| told.map(|_| number))
                .collect();
            for number in together.iter().filter(|number| !stand.contains(number)) {
                let (out, at) = (out.to_mut(), *number as usize % PAGE);
                (out.length[at], out.scored_as[at]) = ([0; 4], 0);
                out.set_counts(at, false);
                hold(&self.holes).push(*number);
            }
        }
        Ok(out)
    }

    fn documents_run(&self) -> Run<'_> {
        let here = self.docs().map(|(number, doc)| {
            let plain = Told::plain(doc, &self.dictionary.read().ids);
            bytes(own(PART_WORD_DOC, number.to_be_bytes().to_vec()), plain)
        });
        let below = self.base.as_deref().map(|base| {
            let stands =
                |slot: &Slot, _: &Entry| Ok(!self.killed.contains_key(&base.document_in(slot)?));
            standing(base.part(PART_WORD_DOC), stands)
        });
        over(here, below)
    }

    fn by_row_run(&self) -> Run<'_> {
        let entry = |row: &Vec<u8>, docs: &[u32]| {
            let numbers = docs
                .iter()
                .flat_map(|number| number.to_le_bytes())
                .collect();
            bytes(own(PART_WORD_BY_ROW, row.clone()), numbers)
        };
        if self.base.is_none() {
            return over(
                self.by_row.iter().map(move |(row, docs)| entry(row, docs)),
                None,
            );
        }
        let changed = self.touched.iter().filter(|(_, documents)| **documents);
        let here = changed.filter_map(move |(row, _)| {
            let docs = self.docs_of(row);
            (!docs.is_empty()).then(|| entry(row, &docs))
        });
        let below = self.base.as_deref().map(|base| {
            let stands = |slot: &Slot, entry: &Entry| {
                if self.touched.get(&slot.key) == Some(&true) {
                    return Ok(false);
                }
                match &entry.held {
                    Held::Bytes(bytes) => base.docs_in(bytes).map(|_| true),
                    _ => Err(damaged("documents of a row that are no bytes")),
                }
            };
            standing(base.part(PART_WORD_BY_ROW), stands)
        });
        over(here, below)
    }

    fn lots_run(&self) -> Run<'_> {
        Box::new(self.lots())
    }

    pub(super) fn lots(&self) -> Lots<'_> {
        let mut terms: Vec<(Id, u32)> = match self.docs().next() {
            Some(_) => self
                .dictionary
                .read()
                .ids
                .iter()
                .copied()
                .zip(0..)
                .collect(),
            None => Vec::new(),
        };
        terms.sort_unstable();
        let loose =
            (self.through < self.next && !terms.is_empty()).then(|| Loose::of(self, &terms));
        let below: Run<'_> = match &self.base {
            Some(base) => Box::new(base.part(PART_WORD_LOTS)),
            None => Box::new(std::iter::empty()),
        };
        Lots {
            words: self,
            loose,
            here: terms.into_iter().peekable(),
            below: below.peekable(),
            at: None,
            given: 0,
            ended: false,
        }
    }
}

/// The most postings of the documents that are in no segment that are put under their terms at a time, whatever the
/// number of those documents: 1 MiB.
pub(super) const WINDOW: usize = 32 * CHUNK;

/// The documents in memory that are in no segment: the newest few, and all of them once the inverted index was let go
/// ([`Words::let_go`]). Their postings are put under their terms for a window of the terms at a time. A term with more
/// of them than one stretch holds is in no window: the documents are gone through for it, a stretch at a time.
struct Loose {
    first: u32,
    /// By the number of a term: its window, [`GONE_THROUGH`] or [`IN_NONE`].
    window_of: Vec<u32>,
    /// The window that is made, and its number.
    made: Option<(u32, Segment)>,
}

/// No document that is in no segment holds the term.
const IN_NONE: u32 = u32::MAX;
/// The documents are gone through for the term.
const GONE_THROUGH: u32 = u32::MAX - 1;

impl Loose {
    /// `terms`: every term of a document in memory, in the order they are written in.
    fn of(words: &Words, terms: &[(Id, u32)]) -> Loose {
        let first = words.through;
        let mut window_of = vec![0u32; terms.len()];
        for doc in (first..words.next).filter_map(|number| words.here(number)) {
            doc.terms
                .iter()
                .for_each(|term| window_of[*term as usize] += 1);
        }
        let (mut window, mut filled) = (0, 0);
        for (_, term) in terms {
            let window_of = &mut window_of[*term as usize];
            let holds = *window_of as usize;
            *window_of = match holds {
                0 => IN_NONE,
                1..=CHUNK => {
                    if filled + holds > WINDOW {
                        (window, filled) = (window + 1, 0);
                    }
                    filled += holds;
                    window
                }
                _ => GONE_THROUGH,
            };
        }
        Loose {
            first,
            window_of,
            made: None,
        }
    }

    /// Makes the window `term` is in, unless it is made. False: no document here holds the term.
    fn reach(&mut self, words: &Words, term: u32) -> bool {
        let window = self.window_of[term as usize];
        let is_made = self.made.as_ref().is_some_and(|(made, _)| *made == window);
        if window < GONE_THROUGH && !is_made {
            self.made = None;
            let docs = (self.first..words.next).filter_map(|n| Some((n, words.here(n)?.as_ref())));
            let wanted = |term: u32| self.window_of[term as usize] == window;
            let segment =
                Segment::of_terms(self.first, words.next, self.window_of.len(), docs, wanted);
            self.made = Some((window, segment));
        }
        window != IN_NONE
    }
}

/// The postings of every term in the order of the terms, those of the file of before with those made since. They are
/// read, and written in stretches again, a stretch at a time: of a term that every document holds no more is in memory
/// than two of them.
pub(super) struct Lots<'a> {
    words: &'a Words,
    loose: Option<Loose>,
    here: Peekable<std::vec::IntoIter<(Id, u32)>>,
    below: Peekable<Run<'a>>,
    at: Option<OfTerm>,
    /// How many postings were given.
    given: u64,
    ended: bool,
}

/// The postings of one term while they are written.
struct OfTerm {
    term: Id,
    /// The stretch of the file of before that comes next; `None`: no more of them.
    below: Option<u32>,
    /// The last document the file of before named.
    last: Option<u32>,
    /// The term's number where documents in memory may hold it, and the segment and the place in it that come next:
    /// behind the last segment the window of those in none, and behind that those documents themselves.
    here: Option<u32>,
    segment: usize,
    place: usize,
    /// Nothing of the term changed: its entries are carried over as they lie.
    carried: bool,
    /// Those read and not written yet.
    documents: Vec<u32>,
    frequency: Vec<u32>,
    /// The next stretch to write.
    chunk: u32,
}

impl OfTerm {
    /// The first `count` of those read, as the next stretch.
    fn cut(&mut self, count: usize, more: bool) -> (Slot, Entry) {
        let plain = paged::chunk_plain(&self.documents[..count], &self.frequency[..count], more);
        self.documents.drain(..count);
        self.frequency.drain(..count);
        let key = [&self.term.to_stored()[..], &self.chunk.to_be_bytes()].concat();
        self.chunk += 1;
        bytes(own(PART_WORD_LOTS, key), plain)
    }
}

impl Lots<'_> {
    /// How many postings there is room for in memory that are read and not written yet.
    #[cfg(test)]
    pub(super) fn held(&self) -> usize {
        self.at.as_ref().map_or(0, |of| of.documents.len())
    }

    /// How many postings of the documents in no segment are put under their terms now: of the term that is written, and
    /// of all.
    #[cfg(test)]
    pub(super) fn held_loose(&self) -> (usize, usize) {
        let Some((_, made)) = self.loose.as_ref().and_then(|loose| loose.made.as_ref()) else {
            return (0, 0);
        };
        let here = self.at.as_ref().and_then(|of| of.here);
        (
            here.and_then(|term| made.lot(term))
                .map_or(0, |lot| lot.documents.len()),
            made.postings(),
        )
    }

    /// The `at`-th segment of the documents in memory, the window of those in none behind the last.
    fn segment(&self, at: usize) -> Option<&Segment> {
        let segments = &self.words.segments;
        match segments.get(at) {
            Some(segment) => Some(segment),
            None if at == segments.len() => {
                self.loose.as_ref()?.made.as_ref().map(|(_, made)| made)
            }
            None => None,
        }
    }

    /// The next term, in the order of both; `None` when none is left. The first stretch the file of before holds of a
    /// term is its first: one that lacks it, or goes on behind its end, is damaged.
    fn begin(&mut self) -> Result<Option<OfTerm>, Unread> {
        let below = match self.below.peek() {
            Some(Ok((slot, _))) => match Base::lot_of(slot)? {
                (term, 0) => Some(term),
                _ => return Err(damaged("a stretch of postings out of its order")),
            },
            Some(Err(unread)) => return Err(unread.clone()),
            None => None,
        };
        let here = self.here.peek().map(|(term, _)| *term);
        let Some(term) = below.into_iter().chain(here).min() else {
            return Ok(None);
        };
        let here = self
            .here
            .next_if(|(here, _)| *here == term)
            .map(|(_, number)| number);
        let loose = match (&mut self.loose, here) {
            (Some(loose), Some(number)) => loose.reach(self.words, number),
            _ => false,
        };
        let here = here.filter(|number| {
            loose
                || self
                    .words
                    .segments
                    .iter()
                    .any(|segment| segment.lot(*number).is_some())
        });
        Ok(Some(OfTerm {
            term,
            below: (below == Some(term)).then_some(0),
            last: None,
            here,
            segment: 0,
            place: 0,
            carried: here.is_none() && self.words.killed.len() == 0,
            documents: Vec::new(),
            frequency: Vec::new(),
            chunk: 0,
        }))
    }

    /// Reads stretch `chunk` of the term of the file of before. Gives its entry where it is carried over.
    fn take_below(&mut self, of: &mut OfTerm, chunk: u32) -> Result<Option<(Slot, Entry)>, Unread> {
        let (slot, entry) = match self.below.next() {
            Some(next) => next?,
            None => return Err(damaged("the postings of a term without their end")),
        };
        if Base::lot_of(&slot)? != (of.term, chunk) {
            return Err(damaged("the postings of a term without their end"));
        }
        let Held::Bytes(plain) = &entry.held else {
            return Err(damaged("the postings of a term that are no bytes"));
        };
        let (mut documents, mut frequency) = (Vec::new(), Vec::new());
        let more = paged::chunk_read(plain, &mut documents, &mut frequency)?;
        if of.last.is_some_and(|last| documents[0] <= last) {
            return Err(damaged("postings out of the order of their documents"));
        }
        if let Some(base) = &self.words.base {
            base.hold_postings(&documents)?;
        }
        of.last = documents.last().copied();
        of.below = more.then_some(chunk + 1);
        if of.carried {
            self.given += documents.len() as u64;
            return Ok(Some((slot, entry)));
        }
        let postings = documents.into_iter().zip(frequency);
        for (document, packed) in
            postings.filter(|(document, _)| !self.words.killed.contains_key(document))
        {
            of.documents.push(document);
            of.frequency.push(packed);
        }
        Ok(None)
    }

    /// Takes the postings of the documents in memory until there are more than one stretch of them. False: no more.
    fn take_here(&self, of: &mut OfTerm) -> bool {
        let Some(number) = of.here else { return false };
        while let Some(segment) = self.segment(of.segment) {
            if let Some(lot) = segment.lot(number) {
                let postings = lot.documents.iter().zip(lot.frequency.iter());
                for (document, packed) in postings.skip(of.place) {
                    if of.documents.len() > CHUNK {
                        return true;
                    }
                    of.place += 1;
                    if self.words.here(*document).is_some() {
                        of.documents.push(*document);
                        of.frequency.push(*packed);
                    }
                }
            }
            (of.segment, of.place) = (of.segment + 1, 0);
        }
        if let Some(loose) = self
            .loose
            .as_ref()
            .filter(|loose| loose.window_of[number as usize] == GONE_THROUGH)
        {
            while let Some(document) =
                Some(loose.first + of.place as u32).filter(|document| *document < self.words.next)
            {
                if of.documents.len() > CHUNK {
                    return true;
                }
                of.place += 1;
                if let Some(doc) = self.words.here(document)
                    && let Some(at) = doc.position(number)
                {
                    of.documents.push(document);
                    of.frequency.push(doc.frequency[at]);
                }
            }
        }
        of.here = None;
        true
    }

    fn step(&mut self) -> Result<Option<(Slot, Entry)>, Unread> {
        loop {
            let mut of = match self.at.take() {
                Some(of) => of,
                None => match self.begin()? {
                    Some(of) => of,
                    None => break,
                },
            };
            let entry = if of.documents.len() > CHUNK {
                self.given += CHUNK as u64;
                Some(of.cut(CHUNK, true))
            } else if let Some(chunk) = of.below {
                self.take_below(&mut of, chunk)?
            } else if self.take_here(&mut of) {
                None
            } else if of.documents.is_empty() {
                // All of it is written.
                continue;
            } else {
                self.given += of.documents.len() as u64;
                Some(of.cut(of.documents.len(), false))
            };
            self.at = Some(of);
            if entry.is_some() {
                return Ok(entry);
            }
        }
        match self.words.base.is_some() && self.given != self.words.postings as u64 {
            true => Err(damaged("another number of postings than it counts")),
            false => Ok(None),
        }
    }
}

impl Iterator for Lots<'_> {
    type Item = Result<(Slot, Entry), Unread>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.ended {
            return None;
        }
        let next = self.step().transpose();
        self.ended = !matches!(next, Some(Ok(_)));
        next
    }
}

const _: () = assert!(
    PAGE == 256,
    "the file of the words holds columns of 256 documents"
);
