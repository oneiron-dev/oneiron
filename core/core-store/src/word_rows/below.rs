//! What a moment reads of the file of the words under its own changes ([`super::paged`]), and how it comes to stand
//! on one: at an open, and when a compaction has written the next.

use super::paged::{Base, Told};
use super::{
    Doc, Id, LARGE, ListRead, Lot, NO_FACET, PAGE, Said, Since, TERM, TOLD_TOGETHER, Words,
    encoded, paged, partition_key, posting_parts, posting_read, row_of_document_key, whole,
};
use crate::engine::hold;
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
use std::collections::{BTreeSet, HashMap, HashSet};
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
        for touched in base
            .into_iter()
            .chain(self.since.as_mut().map(|since| &mut since.touched))
        {
            let was = touched.get(row).copied();
            if was != Some(true) && was != Some(documents) {
                touched.insert(row.to_vec(), documents);
            }
        }
    }

    /// An index row reads as none, or one that did goes.
    pub(super) fn misread(&mut self, more: bool) {
        self.soil();
        match if more {
            self.unusable.checked_add(1)
        } else {
            self.unusable.checked_sub(1)
        } {
            Some(unusable) => self.unusable = unusable,
            None => self
                .fault
                .note(damaged("fewer rows that read as none than there are")),
        }
    }

    // --- documents by number

    /// The file, when document `number` is one of its own that stands.
    fn base_of(&self, number: u32) -> Option<&Base> {
        let base = self.base.as_deref().filter(|base| number < base.next)?;
        (!self.killed.contains_key(&number)).then_some(base)
    }

    /// What the file says of document `number`, which something of this moment names: where the file has none of it,
    /// that is noted as damage. `None` in quiet: the file is not where it lies, or it has gone since.
    pub(super) fn told(&self, number: u32) -> Option<Told> {
        let told = self.base_of(number)?.told(number);
        let told = told
            .and_then(|told| told.ok_or_else(|| damaged("no document that another entry names")));
        self.noted(told.and_then(|told| self.fits(number, &told).map(|()| told)))
    }

    /// Refuses what the file says of document `number`, which stands, where its columns say another length, or say
    /// otherwise whether it counts as a word document: a search scores by the columns and reads no document for it.
    pub(super) fn fits(&self, number: u32, told: &Told) -> Result<(), Unread> {
        let (page, at) = (
            self.columns.get(number as usize / PAGE),
            number as usize % PAGE,
        );
        match page.is_some_and(|page| {
            page.length[at] == told.doc.length && page.counts_at(at) == told.doc.counts()
        }) {
            true => Ok(()),
            false => Err(damaged("a document that its columns deny")),
        }
    }

    /// [`Base::told_each`] of documents that stand, each held against its columns ([`Words::fits`]).
    fn told_each(&self, base: &Base, numbers: &[u32]) -> Result<Vec<Option<Told>>, Unread> {
        let told = base.told_each(numbers)?;
        for (number, told) in numbers.iter().zip(&told) {
            told.as_ref()
                .map_or(Ok(()), |told| self.fits(*number, told))?;
        }
        Ok(told)
    }

    /// [`Words::told`] of a number that comes from outside the moment: one that counts in no facet may be of none.
    pub(super) fn told_at(&self, number: u32) -> Option<Told> {
        match self.facet_at(number) {
            NO_FACET => {
                let told = self.base_of(number)?.told(number);
                let fits = |told: Option<Told>| {
                    told.map(|told| self.fits(number, &told).map(|()| told))
                        .transpose()
                };
                self.noted(told.and_then(fits))?
            }
            _ => self.told(number),
        }
    }

    fn facet_at(&self, number: u32) -> u32 {
        self.columns
            .get(number as usize / PAGE)
            .map_or(NO_FACET, |page| page.facet[number as usize % PAGE])
    }

    /// The documents of `row` that the file holds and that stand, in their order: each says that it is of this row, or
    /// it is damage and none is given, so that no write for one row takes the document of another.
    pub(super) fn docs_below(&self, row: &[u8]) -> Vec<u32> {
        let Some(base) = &self.base else {
            return Vec::new();
        };
        let docs = base
            .docs_of(row)
            .and_then(|docs| self.hold_row(base, row, &docs).map(|()| docs));
        let mut docs = self.noted(docs).unwrap_or_default();
        docs.retain(|number| !self.killed.contains_key(number));
        docs
    }

    fn hold_row(&self, base: &Base, row: &[u8], docs: &[u32]) -> Result<(), Unread> {
        for told in base.told_each(docs)? {
            let told = told.ok_or_else(|| damaged("no document that another entry names"))?;
            if encoded(&told.doc.of.0) != row {
                return Err(damaged("the document of another row under this one"));
            }
        }
        // Once a write changed the documents of the row, those in memory are scored with them.
        match docs.is_empty() || self.touched.get(row) == Some(&true) || self.scored_as_one(docs) {
            true => Ok(()),
            false => Err(damaged("documents of a row that are not scored as one")),
        }
    }

    /// True when `docs` are all scored as one of them.
    pub(super) fn scored_as_one(&self, docs: &[u32]) -> bool {
        let scored_as = |number: &u32| {
            Some(self.columns.get(*number as usize / PAGE)?.scored_as[*number as usize % PAGE])
        };
        let first = docs.first().and_then(scored_as);
        first.is_some_and(|first| docs.contains(&first))
            && docs.iter().all(|number| scored_as(number) == first)
    }

    /// Notes as damage a document among `lots` that is scored with one of another row: its words would be another
    /// row's. Only what a file says is asked, and only of a document that is not scored as itself.
    pub(super) fn hold_links(&self, lots: &[Lot<'_>]) {
        let in_file = self.in_file();
        let link = |number: &u32| {
            let (page, at) = (
                self.columns.get(*number as usize / PAGE)?,
                *number as usize % PAGE,
            );
            (page.facet[at] != NO_FACET && page.scored_as[at] != *number)
                .then(|| (*number, page.scored_as[at]))
        };
        let below = lots
            .iter()
            .flat_map(|lot| lot.documents.iter().take_while(|number| **number < in_file));
        let links: Vec<(u32, u32)> = below.filter_map(link).collect();
        for together in links.chunks(TOLD_TOGETHER / 2) {
            let numbers: BTreeSet<u32> = together
                .iter()
                .flat_map(|(number, first)| [*number, *first])
                .collect();
            let numbers: Vec<u32> = numbers.into_iter().collect();
            let said = numbers.iter().copied().zip(self.said_each(&numbers));
            let said: HashMap<u32, Said> = said
                .filter_map(|(number, said)| Some((number, said?)))
                .collect();
            let row = |number: &u32| said.get(number).map(|said| &said.doc.of.0);
            if together
                .iter()
                .any(|(number, first)| row(number).is_none() || row(number) != row(first))
            {
                return self
                    .fault
                    .note(damaged("a document that is scored as another row"));
            }
        }
    }

    pub(super) fn said(&self, number: u32) -> Option<Said> {
        if let Some(doc) = self.here(number) {
            return Some(Said {
                doc: doc.clone(),
                terms: doc.terms.len(),
            });
        }
        self.told(number).map(Said::of)
    }

    /// [`Words::said`] of a number that comes from outside the moment ([`Words::told_at`]).
    pub(super) fn said_at(&self, number: u32) -> Option<Said> {
        match self.here(number) {
            Some(_) => self.said(number),
            None => self.told_at(number).map(Said::of),
        }
    }

    /// [`Words::said`] of each of `numbers`, the pages of the file asked for together.
    pub(super) fn said_each(&self, numbers: &[u32]) -> Vec<Option<Said>> {
        let below: Vec<u32> = numbers
            .iter()
            .copied()
            .filter(|number| self.base_of(*number).is_some())
            .collect();
        let told = match &self.base {
            Some(base) if !below.is_empty() => {
                self.noted(self.told_each(base, &below)).unwrap_or_default()
            }
            _ => Vec::new(),
        };
        if told.iter().any(Option::is_none) {
            self.fault
                .note(damaged("no document that another entry names"));
        }
        let mut told: HashMap<u32, Told> = below
            .into_iter()
            .zip(told)
            .filter_map(|(n, told)| Some((n, told?)))
            .collect();
        let said = |number: &u32| match self.here(*number) {
            Some(doc) => Some(Said {
                doc: doc.clone(),
                terms: doc.terms.len(),
            }),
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
            let list = self.list_read_below(&told)?;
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

    /// The list that the document `told` of the file is, read whole. Both are of one write, or that is noted.
    fn list_read_below(&self, told: &Told) -> Option<ListRead> {
        let row = encoded(&told.doc.of.0);
        let list = self.base.as_ref()?.list(&row).and_then(|list| {
            let (list, seq) = list.ok_or_else(|| damaged("a document without its list"))?;
            let read = list_in(&row, &list, seq)?;
            let (doc, of) = (&read.doc, &told.doc);
            let words = paged::words_sum(read.ids.iter().zip(doc.frequency.iter().copied()));
            let one = doc.of == of.of
                && doc.seq == of.seq
                && doc.length == of.length
                && read.ids.len() == told.terms as usize
                && words == told.words;
            one.then_some(read)
                .ok_or_else(|| damaged("another list than its document says"))
        });
        self.noted(list)
    }

    // --- rows

    /// True when the list the file holds of `row` is the moment's.
    pub(super) fn list_stands_below(&self, row: &[u8]) -> bool {
        let is_list = |number: &u32| {
            self.told(*number)
                .is_some_and(|told| told.doc.list.is_some())
        };
        self.touched.get(row) != Some(&true) || self.docs_below(row).iter().any(is_list)
    }

    /// True when the posting at `key` that the file holds as a row of its own is the moment's.
    pub(super) fn posting_stands_below(&self, key: &[u8]) -> bool {
        let Some((term, row)) = posting_parts(key) else {
            return true;
        };
        self.touched.get(row) != Some(&true) || self.posting_below(row, &term).is_some()
    }

    /// The document of the file that holds a posting of `term` in `row` which came as a row of its own.
    fn posting_below(&self, row: &[u8], term: &Id) -> Option<(u32, Told, ByChannel)> {
        let base = self.base.as_ref()?;
        let found = self.docs_below(row).into_iter().rev().find_map(|number| {
            let told = self.told(number)?;
            let frequency = told.frequency_alone(term)?;
            Some((number, told, frequency))
        });
        // No document of an untouched row has gone: a posting the file holds as a row is one of theirs.
        if found.is_none()
            && self.touched.get(row) != Some(&true)
            && self.noted(base.holds_posting(row, term)) == Some(true)
        {
            self.fault.note(damaged("a posting of no document"));
        }
        found
    }

    /// The document of `row` that holds a posting of `term`: the newest, should there be two.
    pub(super) fn posting_of(&self, row: &[u8], term: &Id) -> Option<(u32, Said)> {
        if let Some((number, doc, _)) = self.posting_here(row, term) {
            return Some((
                number,
                Said {
                    doc: doc.clone(),
                    terms: doc.terms.len(),
                },
            ));
        }
        if let Some((number, told, _)) = self.posting_below(row, term) {
            return Some((number, Said::of(told)));
        }
        let list = |number: u32| {
            self.told(number)
                .filter(|told| told.doc.list.is_some())
                .map(|told| (number, told))
        };
        let (number, told) = self.docs_below(row).into_iter().find_map(list)?;
        let list = self.list_read_below(&told)?;
        list.ids.contains(term).then(|| (number, Said::of(told)))
    }

    pub(super) fn get_below(&self, key: &RowKey) -> Option<(Row, u64)> {
        let base = self.base.as_ref()?;
        let posting = (key.table == TABLE_POSTING).then(|| posting_parts(&key.key));
        let row = match &posting {
            Some(parts) => parts.as_ref()?.1,
            None if key.table == TABLE_LIST => &key.key,
            None => row_of_document_key(&key.key)?,
        };
        let list = self
            .noted(base.list(row))?
            .filter(|_| self.list_stands_below(row));
        if let Some((list, seq)) = list {
            let read = self.noted(list_in(row, &list, seq))?;
            if key.table == TABLE_LIST {
                return Some((list, seq));
            }
            let Some(Some((term, _))) = posting else {
                return (read.doc.document_key() == key.key)
                    .then(|| (read.doc.word_document(), seq));
            };
            let at = read.ids.iter().position(|id| *id == term)?;
            return Some((read.doc.posting(at), seq));
        }
        let (term, _) = posting??;
        let (_, told, frequency) = self.posting_below(row, &term)?;
        Some((told.doc.posting_of(frequency), told.doc.seq))
    }

    /// The rows of [`Words::scan`] that the documents of the file give, in no order.
    pub(super) fn scan_below(
        &self,
        table: &Name,
        prefix: &[u8],
        within: &dyn Fn(&[u8]) -> bool,
    ) -> Rows {
        let Some(base) = &self.base else {
            return Vec::new();
        };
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

    fn lists_below(
        &self,
        base: &Base,
        prefix: &[u8],
        within: &dyn Fn(&[u8]) -> bool,
        out: &mut Rows,
    ) -> Result<(), Unread> {
        let first = Slot {
            part: PART_ROWS,
            table: TABLE_LIST,
            key: prefix.to_vec(),
        };
        let mut met = 0;
        base.each(&first, prefix.is_empty(), &mut |slot, entry| {
            if slot.part != PART_ROWS || slot.table != TABLE_LIST || !slot.key.starts_with(prefix) {
                return Ok(false);
            }
            if (prefix.is_empty() || within(&slot.key)) && self.list_stands_below(&slot.key) {
                met += 1;
                if within(&slot.key) {
                    let list = row_in(entry)?;
                    list_in(&slot.key, list, entry.seq)?;
                    out.push((slot.key.clone(), list.clone()));
                }
            }
            Ok(true)
        })?;
        // A pass over all of them meets as many as there are.
        let here = self.docs().filter(|(_, doc)| doc.list.is_some()).count();
        match prefix.is_empty() && met + here != self.lists {
            true => Err(damaged("another number of lists than it counts")),
            false => Ok(()),
        }
    }

    fn documents_below(
        &self,
        base: &Base,
        prefix: &[u8],
        within: &dyn Fn(&[u8]) -> bool,
        out: &mut Rows,
    ) -> Result<(), Unread> {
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
            may.insert(
                *number,
                begins.starts_with(prefix) || prefix.starts_with(&begins),
            );
        }
        let facets = self
            .columns
            .iter()
            .flat_map(|page| page.facet)
            .zip(0..base.next);
        let numbers = facets
            .filter(|(facet, _)| may.get(facet) == Some(&true))
            .map(|(_, number)| number);
        let numbers: Vec<u32> = numbers
            .filter(|number| !self.killed.contains_key(number))
            .collect();
        if numbers.len() > base.next as usize / 8 {
            return self.each_told(base, &mut |_, told| {
                give(told);
                true
            });
        }
        for together in numbers.chunks(TOLD_TOGETHER) {
            for (number, told) in together.iter().zip(self.told_each(base, together)?) {
                match told {
                    Some(told) => give(told),
                    None if self.facet_at(*number) == NO_FACET => {}
                    None => return Err(damaged("no document that its columns count")),
                }
            }
        }
        Ok(())
    }

    fn postings_below(
        &self,
        base: &Base,
        term: &Id,
        prefix: &[u8],
        within: &dyn Fn(&[u8]) -> bool,
        out: &mut Rows,
    ) -> Result<(), Unread> {
        let (documents, frequency) = base.lot(term)?;
        let postings: Vec<(u32, u32)> = documents
            .into_iter()
            .zip(frequency)
            .filter(|(n, _)| !self.killed.contains_key(n))
            .collect();
        for together in postings.chunks(TOLD_TOGETHER) {
            let numbers: Vec<u32> = together.iter().map(|(number, _)| *number).collect();
            for ((_, packed), told) in together.iter().zip(self.told_each(base, &numbers)?) {
                let told = told.ok_or_else(|| damaged("a posting of no document"))?;
                let key = [&term.to_stored()[..], &encoded(&told.doc.of.0)].concat();
                if key.starts_with(prefix) && within(&key) {
                    let frequency = told
                        .frequency(term, *packed)
                        .ok_or_else(|| damaged("a frequency it does not say"))?;
                    out.push((key, told.doc.posting_of(frequency)));
                }
            }
        }
        Ok(())
    }

    /// The postings of every term that `prefix`, shorter than one, begins: the lists are gone through, and all the
    /// postings that are rows of their own. They come to as many as the moment has, or one is not there and that is
    /// damage: none is left out in quiet.
    fn all_postings_below(
        &self,
        base: &Base,
        prefix: &[u8],
        within: &dyn Fn(&[u8]) -> bool,
        out: &mut Rows,
    ) -> Result<(), Unread> {
        let mut met: usize = self.docs().map(|(_, doc)| doc.terms.len()).sum();
        let first = Slot {
            part: PART_ROWS,
            table: TABLE_LIST,
            key: Vec::new(),
        };
        base.each(&first, true, &mut |slot, entry| {
            if slot.part != PART_ROWS || slot.table != TABLE_LIST {
                return Ok(false);
            }
            if self.list_stands_below(&slot.key) {
                let read = list_in(&slot.key, row_in(entry)?, entry.seq)?;
                met += read.ids.len();
                for (at, term) in read.ids.iter().enumerate() {
                    let stored = term.to_stored();
                    let key = || [&stored[..], &slot.key].concat();
                    if let Some(key) = stored
                        .starts_with(prefix)
                        .then(key)
                        .filter(|key| within(key))
                    {
                        out.push((key, read.doc.posting(at)));
                    }
                }
            }
            Ok(true)
        })?;
        let first = Slot {
            part: PART_ROWS,
            table: TABLE_POSTING,
            key: Vec::new(),
        };
        base.each(&first, true, &mut |slot, entry| {
            if slot.part != PART_ROWS || slot.table != TABLE_POSTING {
                return Ok(false);
            }
            if self.posting_stands_below(&slot.key) {
                met += 1;
                if slot.key.starts_with(prefix) && within(&slot.key) {
                    let (key, row) = (RowKey::new(TABLE_POSTING, slot.key.clone()), row_in(entry)?);
                    posting_read(&key, row)
                        .ok_or_else(|| damaged("a posting that cannot be read"))?;
                    out.push((key.key, row.clone()));
                }
            }
            Ok(true)
        })?;
        match met == self.postings {
            true => Ok(()),
            false => Err(damaged("another number of postings than it counts")),
        }
    }

    /// Every document of the file that stands, in their order, for a pass that takes them all; until `give` says no.
    /// A pass that went to the end met as many as stand there, or it is damage. Nothing is noted here.
    pub(super) fn each_told(
        &self,
        base: &Base,
        give: &mut dyn FnMut(u32, Told) -> bool,
    ) -> Result<(), Unread> {
        let mut left = self.standing_below()?;
        for next in base.part(PART_WORD_DOC) {
            let (slot, entry) = next?;
            let number = base.document_in(&slot)?;
            if !self.killed.contains_key(&number) {
                let told = Base::told_in(entry)?;
                self.fits(number, &told)?;
                left = left
                    .checked_sub(1)
                    .ok_or_else(|| damaged("more documents than it counts"))?;
                if !give(number, told) {
                    return Ok(());
                }
            }
        }
        match left {
            0 => Ok(()),
            _ => Err(damaged("fewer documents than it counts")),
        }
    }

    /// How many of the documents that stand are the file's.
    fn standing_below(&self) -> Result<u64, Unread> {
        let here = self.docs().count() as u64;
        self.standing
            .checked_sub(here)
            .ok_or_else(|| damaged("smaller sums than its documents have"))
    }

    /// The documents of the file that are postings beside a word document, each a row of its own. The sums say when
    /// there is none, as in every vault whose lists hold the words: then no document is read.
    pub(super) fn alone_below(&self) -> Vec<u32> {
        let mut alone = Vec::new();
        if self.kept_documents > 0 && self.standing > self.lists as u64 + self.kept_documents {
            if let Some(base) = &self.base {
                self.noted(self.each_told(base, &mut |number, told| {
                    if told.doc.list.is_none() && told.doc.document.is_none() {
                        alone.push(number);
                    }
                    true
                }));
            }
        }
        alone
    }

    // --- postings

    pub(super) fn lot_below(&self, term: &Id) -> Option<Lot<'_>> {
        let (documents, frequency) = self.noted(self.base.as_ref()?.lot(term))?;
        (!documents.is_empty()).then_some(Lot {
            documents: Cow::Owned(documents),
            frequency: Cow::Owned(frequency),
        })
    }

    /// The frequency of `term` in a document of the file. Where a lot says [`LARGE`] the document itself says it, so
    /// one that does not hold the term at all is damage, and not a frequency of nought.
    pub(super) fn frequency_below(&self, number: u32, term: &Id) -> Option<ByChannel> {
        let told = self.told_at(number)?;
        if let Some(frequency) = told
            .frequency(term, LARGE)
            .or_else(|| told.frequency_alone(term))
        {
            return Some(frequency);
        }
        let at = match told.doc.list {
            Some(_) => {
                let list = self.list_read_below(&told)?;
                let at = list.ids.iter().position(|id| id == term);
                at.map(|at| list.doc.frequency_at(at))
            }
            None => None,
        };
        self.noted(at.ok_or_else(|| damaged("a posting that its document does not say")))
    }

    // --- standing on a file

    /// Stands on the file of the words that `stand` names: its sums and its columns are read, and none of its
    /// documents. False, with nothing taken, for a file whose lists are to be read whole: one in the form of before,
    /// or one most of whose numbers are of documents that have gone.
    pub fn read_paged(&mut self, stand: &Stand) -> Result<bool, Unread> {
        let Some(open) = &stand.words else {
            return Ok(true);
        };
        let base = Base::of(open, stand, 0);
        let meta = if base.is_paged()? {
            Some(base.meta()?)
        } else {
            None
        };
        let Some(meta) = meta.filter(|meta| !meta.mostly_gone()) else {
            self.upgrade = true;
            return Ok(false);
        };
        let base = Base::of(open, stand, meta.next);
        let known: HashSet<u32> = meta.facets.iter().map(|(number, ..)| *number).collect();
        let columns = base.columns(&|facet| known.contains(&facet))?;
        if !meta.agrees(&columns) {
            return Err(damaged("sums that its columns do not have"));
        }
        for (table, key, bytes) in base
            .kinds()?
            .into_iter()
            .filter(|(table, ..)| *table != OWN)
        {
            let read = whole::<(Place, Name)>(&key).zip(<[u8; 8]>::try_from(&bytes[..]).ok());
            let read = read
                .map(|(of, count)| (of, u64::from_le_bytes(count)))
                .filter(|(_, count)| *count > 0);
            let ((place, kind), count) =
                read.ok_or_else(|| damaged("a count that cannot be read"))?;
            self.kinds.insert((table, place, kind), count);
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

    /// Refuses words that were read whole from the lists and postings of the file `stand` names, where they come to
    /// something else than the sums that file holds: a row of it that is not there is never left out in quiet. `pages`:
    /// the file has entries of the index in pages.
    pub fn hold_reread(&self, stand: &Stand, pages: bool) -> Result<(), Unread> {
        let Some(open) = &stand.words else {
            return Ok(());
        };
        let Some((said, as_many)) = Base::of(open, stand, 0).said_in_all(pages)? else {
            return Ok(());
        };
        let rows = (self.lists as u64, self.postings as u64, self.kept_documents)
            == (said.lists, said.postings, said.kept_documents);
        let documents = if as_many {
            self.standing == said.standing
        } else {
            self.standing <= said.standing
        };
        match rows && documents {
            true => Ok(()),
            false => Err(damaged("other rows than its sums count")),
        }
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
        let Some(since) = self.since.take() else {
            return;
        };
        let file = stand.words.as_ref().map(|open| open.file.name());
        if file.is_some() && file == self.base.as_ref().map(|base| base.open.file.name()) {
            return;
        }
        let holes = std::mem::take(&mut *hold(&self.holes));
        let numbers = self.columns.len() * PAGE;
        for number in holes
            .into_iter()
            .filter(|number| (*number as usize) < numbers)
        {
            let (columns, at) = (self.columns_mut(number), number as usize % PAGE);
            (columns.length[at], columns.scored_as[at]) = ([0; 4], 0);
            columns.set_counts(at, false);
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
                    doc.terms
                        .iter()
                        .map(|term| known.ids[*term as usize])
                        .collect()
                };
                Arc::make_mut(doc).terms = self.dictionary.numbers(&ids);
            }
        }
        let rows: Vec<(u32, Vec<u8>)> = self
            .docs()
            .map(|(number, doc)| (number, encoded(&doc.of.0)))
            .collect();
        self.by_row = SharedMap::default();
        for (number, row) in rows {
            self.by_row.get_or_insert_with(row, Vec::new).push(number);
        }
        self.base = stand
            .words
            .as_ref()
            .map(|open| Arc::new(Base::of(open, stand, since.next)));
        (self.killed, self.touched, self.dirty) = (since.killed, since.touched, since.dirty);
        self.upgrade = false;
        self.segments = Arc::default();
        if self.base.is_none() && self.standing == 0 {
            // No file and no document: the numbers begin again, and no column of one that has gone is kept.
            (self.columns, self.docs, self.docs_from, self.next) =
                (Chunks::default(), Chunks::default(), 0, 0);
            self.killed = SharedMap::default();
            self.touched = SharedMap::default();
        }
        self.through = self.in_file();
        if self.away.is_none() {
            self.make_segments();
        }
        self.views = OnceLock::new();
    }
}

impl Said {
    fn of(told: Told) -> Said {
        Said {
            terms: told.terms as usize,
            doc: Arc::new(told.doc),
        }
    }
}

pub(super) fn damaged(what: &str) -> Unread {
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
