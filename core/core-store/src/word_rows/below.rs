//! What a moment reads of the file of the words under its own changes ([`super::paged`]), and how it comes to stand
//! on one: at an open, and when a compaction has written the next.

use super::paged::{Base, Told, number_in};
use super::{
    Doc, Id, LARGE, ListRead, Lot, NO_FACET, PAGE, Said, Since, TERM, TOLD_TOGETHER, Words, encoded, partition_key,
    posting_parts, row_of_document_key, whole,
};
use crate::pages::file::{Entry, Held, Slot, Unread};
use crate::pages::stand::{Fault, Stand};
use crate::pages::{PART_ROWS, PART_WORD_DOC};
use crate::shared::{Chunks, SharedMap};
use crate::state::over::OWN;
use crate::{Row, RowKey};
use core_base::register::Name;
use core_rows::scope::Place;
use core_rows::words::{ByChannel, TABLE_DOCUMENT, TABLE_LIST, TABLE_POSTING};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, OnceLock};

type Rows = Vec<(Vec<u8>, Row)>;

impl Words {
    /// A read of the file, or the note that it failed.
    fn noted<T>(&self, read: Result<T, Unread>) -> Option<T> {
        read.map_err(|unread| self.fault.note(unread)).ok()
    }

    /// The moment's cell for what a read could not give, from here on.
    pub fn note_in(&mut self, fault: Fault) {
        self.fault = fault;
        self.views = OnceLock::new();
    }

    /// The documents under this number are the file's.
    pub(super) fn in_file(&self) -> u32 {
        self.base.as_ref().map_or(0, |base| base.next)
    }

    /// The words are not what the file says any more.
    pub(super) fn soil(&mut self) {
        self.dirty = true;
        if let Some(since) = &mut self.since {
            since.dirty = true;
        }
    }

    /// The file says something else of `row` than the moment: of its `documents`, or of their facet alone.
    pub(super) fn touch(&mut self, row: &[u8], documents: bool) {
        self.soil();
        let base = self.base.is_some().then_some(&mut self.touched);
        for touched in base.into_iter().chain(self.since.as_mut().map(|since| &mut since.touched)) {
            let was = touched.get(row).copied();
            if was != Some(true) && was != Some(documents) {
                touched.insert(row.to_vec(), documents);
            }
        }
    }

    /// An index row reads as none, or one that did goes.
    pub(super) fn misread(&mut self, more: bool) {
        self.soil();
        self.unusable = if more { self.unusable + 1 } else { self.unusable - 1 };
    }

    // --- documents by number

    /// The file, when document `number` is one of its own that stands.
    fn base_of(&self, number: u32) -> Option<&Base> {
        let base = self.base.as_deref().filter(|base| number < base.next)?;
        (!self.killed.contains_key(&number)).then_some(base)
    }

    pub(super) fn told(&self, number: u32) -> Option<Told> {
        self.noted(self.base_of(number)?.told(number))?
    }

    /// The documents of `row` that the file holds and that stand, in their order.
    pub(super) fn docs_below(&self, row: &[u8]) -> Vec<u32> {
        let Some(base) = &self.base else { return Vec::new() };
        let mut docs = self.noted(base.docs_of(row)).unwrap_or_default();
        docs.retain(|number| !self.killed.contains_key(number));
        docs
    }

    pub(super) fn said(&self, number: u32) -> Option<Said> {
        if let Some(doc) = self.here(number) {
            return Some(Said { doc: doc.clone(), terms: doc.terms.len() });
        }
        self.told(number).map(Said::of)
    }

    /// [`Words::said`] of each of `numbers`, the pages of the file asked for together.
    pub(super) fn said_each(&self, numbers: &[u32]) -> Vec<Option<Said>> {
        let below: Vec<u32> = numbers.iter().copied().filter(|number| self.base_of(*number).is_some()).collect();
        let told = match &self.base {
            Some(base) if !below.is_empty() => self.noted(base.told_each(&below)).unwrap_or_default(),
            _ => Vec::new(),
        };
        let mut told: HashMap<u32, Told> = below.into_iter().zip(told).filter_map(|(n, told)| Some((n, told?))).collect();
        let said = |number: &u32| match self.here(*number) {
            Some(doc) => Some(Said { doc: doc.clone(), terms: doc.terms.len() }),
            None => told.remove(number).map(Said::of),
        };
        numbers.iter().map(said).collect()
    }

    /// The whole document with its terms numbered, as one in memory is; one of the file is read for a change of it.
    pub(super) fn numbered(&self, number: u32) -> Option<Arc<Doc>> {
        if let Some(doc) = self.here(number) {
            return Some(doc.clone());
        }
        let told = self.told(number)?;
        if told.doc.list.is_some() {
            let list = self.list_read_below(&encoded(&told.doc.of.0))?;
            return Some(Arc::new(list.numbered(&self.dictionary)));
        }
        let ids: Vec<Id> = told.alone().iter().map(|(term, _)| *term).collect();
        let numbers = self.dictionary.numbers(&ids);
        let mut doc = told.doc.clone();
        for ((term, packed), number) in told.alone().iter().zip(numbers) {
            doc.push(number, told.frequency(term, *packed)?);
        }
        Some(Arc::new(doc))
    }

    /// The list the file holds of `row`, read whole.
    fn list_read_below(&self, row: &[u8]) -> Option<ListRead> {
        let (list, seq) = self.noted(self.base.as_ref()?.list(row))??;
        self.noted(list_in(row, &list, seq))
    }

    // --- rows

    /// True when the list the file holds of `row` is the moment's.
    pub(super) fn list_stands_below(&self, row: &[u8]) -> bool {
        let is_list = |number: &u32| self.told(*number).is_some_and(|told| told.doc.list.is_some());
        self.touched.get(row) != Some(&true) || self.docs_below(row).iter().any(is_list)
    }

    /// True when the posting at `key` that the file holds as a row of its own is the moment's.
    pub(super) fn posting_stands_below(&self, key: &[u8]) -> bool {
        let Some((term, row)) = posting_parts(key) else { return true };
        self.touched.get(row) != Some(&true) || self.posting_below(row, &term).is_some()
    }

    /// The document of the file that holds a posting of `term` in `row` which came as a row of its own.
    fn posting_below(&self, row: &[u8], term: &Id) -> Option<(u32, Told, ByChannel)> {
        self.docs_below(row).into_iter().rev().find_map(|number| {
            let told = self.told(number)?;
            let frequency = told.frequency_alone(term)?;
            Some((number, told, frequency))
        })
    }

    /// The document of `row` that holds a posting of `term`: the newest, should there be two.
    pub(super) fn posting_of(&self, row: &[u8], term: &Id) -> Option<(u32, Said)> {
        if let Some((number, doc, _)) = self.posting_here(row, term) {
            return Some((number, Said { doc: doc.clone(), terms: doc.terms.len() }));
        }
        if let Some((number, told, _)) = self.posting_below(row, term) {
            return Some((number, Said::of(told)));
        }
        let number = self.docs_below(row).into_iter().find(|n| self.told(*n).is_some_and(|told| told.doc.list.is_some()))?;
        let list = self.list_read_below(row)?;
        list.ids.contains(term).then(|| self.said(number)).flatten().map(|said| (number, said))
    }

    pub(super) fn get_below(&self, key: &RowKey) -> Option<(Row, u64)> {
        let base = self.base.as_ref()?;
        let posting = (key.table == TABLE_POSTING).then(|| posting_parts(&key.key));
        let row = match &posting {
            Some(parts) => parts.as_ref()?.1,
            None if key.table == TABLE_LIST => &key.key,
            None => row_of_document_key(&key.key)?,
        };
        let list = self.noted(base.list(row))?.filter(|_| self.list_stands_below(row));
        if let Some((list, seq)) = list {
            if key.table == TABLE_LIST {
                return Some((list, seq));
            }
            let read = self.noted(list_in(row, &list, seq))?;
            let Some(Some((term, _))) = posting else {
                return (read.doc.document_key() == key.key).then(|| (read.doc.word_document(), seq));
            };
            let at = read.ids.iter().position(|id| *id == term)?;
            return Some((read.doc.posting(at), seq));
        }
        let (term, _) = posting??;
        let (_, told, frequency) = self.posting_below(row, &term)?;
        Some((told.doc.posting_of(frequency), told.doc.seq))
    }

    /// The rows of [`Words::scan`] that the documents of the file give, in no order.
    pub(super) fn scan_below(&self, table: &Name, prefix: &[u8], within: &dyn Fn(&[u8]) -> bool) -> Rows {
        let Some(base) = &self.base else { return Vec::new() };
        let mut out = Vec::new();
        let read = if *table == TABLE_LIST {
            self.lists_below(base, prefix, within, &mut out)
        } else if *table == TABLE_DOCUMENT {
            self.documents_below(base, prefix, within, &mut out)
        } else if *table != TABLE_POSTING {
            Ok(())
        } else if let Some(term) = prefix.get(..TERM) {
            match Id::from_stored(term) {
                Some(term) => self.postings_below(base, &term, prefix, within, &mut out),
                None => Ok(()),
            }
        } else {
            self.all_postings_below(base, prefix, within, &mut out)
        };
        self.noted(read);
        out
    }

    fn lists_below(&self, base: &Base, prefix: &[u8], within: &dyn Fn(&[u8]) -> bool, out: &mut Rows) -> Result<(), Unread> {
        let first = Slot { part: PART_ROWS, table: TABLE_LIST, key: prefix.to_vec() };
        base.each(&first, prefix.is_empty(), &mut |slot, entry| {
            if slot.part != PART_ROWS || slot.table != TABLE_LIST || !slot.key.starts_with(prefix) {
                return Ok(false);
            }
            if within(&slot.key) && self.list_stands_below(&slot.key) {
                out.push((slot.key.clone(), row_in(entry)?.clone()));
            }
            Ok(true)
        })
    }

    fn documents_below(&self, base: &Base, prefix: &[u8], within: &dyn Fn(&[u8]) -> bool, out: &mut Rows) -> Result<(), Unread> {
        let mut give = |told: Told| {
            if told.doc.list.is_some() {
                let key = told.doc.document_key();
                if key.starts_with(prefix) && within(&key) {
                    out.push((key, told.doc.word_document()));
                }
            }
        };
        // A facet names the table, the place and the level that the keys of its word documents begin with.
        let mut may: HashMap<u32, bool> = HashMap::from([(NO_FACET, true)]);
        for (number, (facet, _)) in self.sums.iter() {
            let (table, place, level) = &facet.ground;
            let begins = partition_key(table, place, *level, None);
            may.insert(*number, begins.starts_with(prefix) || prefix.starts_with(&begins));
        }
        let facets = self.columns.iter().flat_map(|page| page.facet).zip(0..base.next);
        let numbers = facets.filter(|(facet, _)| may.get(facet) == Some(&true)).map(|(_, number)| number);
        let numbers: Vec<u32> = numbers.filter(|number| !self.killed.contains_key(number)).collect();
        if numbers.len() > base.next as usize / 8 {
            return self.each_told(base, &mut |_, told| give(told));
        }
        for together in numbers.chunks(TOLD_TOGETHER) {
            base.told_each(together)?.into_iter().flatten().for_each(&mut give);
        }
        Ok(())
    }

    fn postings_below(&self, base: &Base, term: &Id, prefix: &[u8], within: &dyn Fn(&[u8]) -> bool, out: &mut Rows) -> Result<(), Unread> {
        let (documents, frequency) = base.lot(term)?;
        let postings: Vec<(u32, u32)> = documents.into_iter().zip(frequency).filter(|(n, _)| !self.killed.contains_key(n)).collect();
        for together in postings.chunks(TOLD_TOGETHER) {
            let numbers: Vec<u32> = together.iter().map(|(number, _)| *number).collect();
            for ((_, packed), told) in together.iter().zip(base.told_each(&numbers)?) {
                let told = told.ok_or_else(|| damaged("a posting of no document"))?;
                let key = [&term.to_stored()[..], &encoded(&told.doc.of.0)].concat();
                if key.starts_with(prefix) && within(&key) {
                    let frequency = told.frequency(term, *packed).ok_or_else(|| damaged("a frequency it does not say"))?;
                    out.push((key, told.doc.posting_of(frequency)));
                }
            }
        }
        Ok(())
    }

    /// The postings of every term that `prefix`, shorter than one, begins: the lists are gone through.
    fn all_postings_below(&self, base: &Base, prefix: &[u8], within: &dyn Fn(&[u8]) -> bool, out: &mut Rows) -> Result<(), Unread> {
        let first = Slot { part: PART_ROWS, table: TABLE_LIST, key: Vec::new() };
        base.each(&first, true, &mut |slot, entry| {
            if slot.part != PART_ROWS || slot.table != TABLE_LIST {
                return Ok(false);
            }
            if self.list_stands_below(&slot.key) {
                let read = list_in(&slot.key, row_in(entry)?, entry.seq)?;
                for (at, term) in read.ids.iter().enumerate() {
                    let stored = term.to_stored();
                    let key = || [&stored[..], &slot.key].concat();
                    if let Some(key) = stored.starts_with(prefix).then(key).filter(|key| within(key)) {
                        out.push((key, read.doc.posting(at)));
                    }
                }
            }
            Ok(true)
        })?;
        let first = Slot { part: PART_ROWS, table: TABLE_POSTING, key: prefix.to_vec() };
        base.each(&first, prefix.is_empty(), &mut |slot, entry| {
            if slot.part != PART_ROWS || slot.table != TABLE_POSTING || !slot.key.starts_with(prefix) {
                return Ok(false);
            }
            if within(&slot.key) && self.posting_stands_below(&slot.key) {
                out.push((slot.key.clone(), row_in(entry)?.clone()));
            }
            Ok(true)
        })
    }

    /// Every document of the file that stands, in their order, for a pass that takes them all.
    fn each_told(&self, base: &Base, give: &mut dyn FnMut(u32, Told)) -> Result<(), Unread> {
        for next in base.part(PART_WORD_DOC) {
            let (slot, entry) = next?;
            let number = number_in(&slot)?;
            if !self.killed.contains_key(&number) {
                give(number, Base::told_in(entry)?);
            }
        }
        Ok(())
    }

    pub(super) fn walk_below(&self, give: &mut dyn FnMut(u32, Told)) {
        if let Some(base) = &self.base {
            self.noted(self.each_told(base, give));
        }
    }

    /// The documents of the file that are postings beside a word document, each a row of its own. The sums say when
    /// there is none, as in every vault whose lists hold the words: then no document is read.
    pub(super) fn alone_below(&self) -> Vec<u32> {
        let mut alone = Vec::new();
        if self.kept_documents > 0 && self.standing > self.lists as u64 + self.kept_documents {
            self.walk_below(&mut |number, told| {
                if told.doc.list.is_none() && told.doc.document.is_none() {
                    alone.push(number);
                }
            });
        }
        alone
    }

    // --- postings

    pub(super) fn lot_below(&self, term: &Id) -> Option<Lot<'_>> {
        let (documents, frequency) = self.noted(self.base.as_ref()?.lot(term))?;
        (!documents.is_empty()).then_some(Lot { documents: Cow::Owned(documents), frequency: Cow::Owned(frequency) })
    }

    /// The frequency of `term` in a document of the file. Where a lot says [`LARGE`] the document itself says it.
    pub(super) fn frequency_below(&self, number: u32, term: &Id) -> Option<ByChannel> {
        let told = self.told(number)?;
        if let Some(frequency) = told.frequency(term, LARGE).or_else(|| told.frequency_alone(term)) {
            return Some(frequency);
        }
        told.doc.list.as_ref()?;
        let list = self.list_read_below(&encoded(&told.doc.of.0))?;
        let at = list.ids.iter().position(|id| id == term)?;
        Some(list.doc.frequency_at(at))
    }

    // --- standing on a file

    /// Stands on the file of the words that `stand` names: its sums and its columns are read, and none of its
    /// documents. False, with nothing taken, for a file whose lists are to be read whole: one in the form of before,
    /// or one most of whose numbers are of documents that have gone.
    pub fn read_paged(&mut self, stand: &Stand) -> Result<bool, Unread> {
        let Some(open) = &stand.words else { return Ok(true) };
        let base = Base::of(open, stand, 0);
        let meta = if base.is_paged()? { Some(base.meta()?) } else { None };
        let Some(meta) = meta.filter(|meta| !meta.mostly_gone()) else {
            self.upgrade = true;
            return Ok(false);
        };
        let base = Base::of(open, stand, meta.next);
        let known: HashSet<u32> = meta.facets.iter().map(|(number, ..)| *number).collect();
        let columns = base.columns(&|facet| known.contains(&facet))?;
        for (table, key, bytes) in base.kinds()?.into_iter().filter(|(table, ..)| *table != OWN) {
            let read = whole::<(Place, Name)>(&key).zip(<[u8; 8]>::try_from(&bytes[..]).ok());
            let ((place, kind), count) = read.ok_or_else(|| damaged("a count that cannot be read"))?;
            self.kinds.insert((table, place, kind), u64::from_le_bytes(count));
        }
        for (number, facet, sum) in meta.facets {
            self.facets.insert(facet.clone(), number);
            self.sums.insert(number, (facet, sum));
        }
        self.columns = Chunks::from(columns);
        self.docs_from = meta.next as usize / PAGE;
        (self.next, self.through, self.next_facet) = (meta.next, meta.next, meta.next_facet);
        (self.standing, self.kept_documents) = (meta.standing, meta.kept_documents);
        (self.postings, self.lists) = (meta.postings as usize, meta.lists as usize);
        self.unusable = meta.unusable as usize;
        self.base = Some(Arc::new(base));
        Ok(true)
    }

    /// A compaction takes the words to write them: what changes from here on is told apart.
    pub fn freeze(&mut self) {
        self.since = Some(Since {
            next: self.next,
            killed: SharedMap::default(),
            touched: SharedMap::default(),
            dirty: false,
        });
    }

    /// The compaction is done and `stand` names what it wrote: the words stand on that file, and only what was changed
    /// since they were taken stays in memory. Nothing is read. Where the words were what the file of before says, no
    /// other was written and all that changed since stands over it as it is; so it is too for a list of files made by
    /// anything but a compaction.
    pub fn stand_on(&mut self, stand: &Stand) {
        let Some(since) = self.since.take() else { return };
        let file = stand.words.as_ref().map(|open| open.file.name());
        if file.is_some() && file == self.base.as_ref().map(|base| base.open.file.name()) {
            return;
        }
        let first = since.next as usize / PAGE;
        let before = (first - self.docs_from).min(self.docs.len());
        self.docs.drain_front(before);
        self.docs_from = first;
        if !self.docs.is_empty() {
            let page = Arc::make_mut(self.docs.make_mut(0usize));
            page[..since.next as usize % PAGE].fill(None);
        }
        // The dictionary holds the terms of the documents in memory: those of the file's go with them.
        let known = std::mem::take(&mut self.dictionary);
        for page in 0..self.docs.len() {
            for doc in Arc::make_mut(self.docs.make_mut(page)).iter_mut().flatten() {
                let ids: Vec<Id> = {
                    let known = known.read();
                    doc.terms.iter().map(|term| known.ids[*term as usize]).collect()
                };
                Arc::make_mut(doc).terms = self.dictionary.numbers(&ids);
            }
        }
        let rows: Vec<(u32, Vec<u8>)> = self.docs().map(|(number, doc)| (number, encoded(&doc.of.0))).collect();
        self.by_row = SharedMap::default();
        for (number, row) in rows {
            self.by_row.get_or_insert_with(row, Vec::new).push(number);
        }
        self.base = stand.words.as_ref().map(|open| Arc::new(Base::of(open, stand, since.next)));
        (self.killed, self.touched, self.dirty) = (since.killed, since.touched, since.dirty);
        self.upgrade = false;
        self.segments = Arc::default();
        self.through = self.in_file();
        if self.away.is_none() {
            self.make_segments();
        }
        self.views = OnceLock::new();
    }
}

impl Said {
    fn of(told: Told) -> Said {
        Said { terms: told.terms as usize, doc: Arc::new(told.doc) }
    }
}

fn damaged(what: &str) -> Unread {
    Unread::Damaged(format!("the file of the words holds {what}"))
}

fn row_in(entry: &Entry) -> Result<&Row, Unread> {
    match &entry.held {
        Held::Row(row) => Ok(row),
        _ => Err(damaged("a list that is no row")),
    }
}

fn list_in(row: &[u8], list: &Row, seq: u64) -> Result<ListRead, Unread> {
    let key = RowKey::new(TABLE_LIST, row.to_vec());
    ListRead::of(&key, list, seq).ok_or_else(|| damaged("a list that cannot be read"))
}
