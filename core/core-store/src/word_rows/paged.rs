//! The words on the disk, read a page at a time: what the file of the words holds beside the lists ([`Base`]), so that
//! an open reads the sums and the columns alone, and a search the postings of its terms.
//!
//! The file says of each document all but its words ([`Told`]), of each row which documents are its own, and of each
//! term its postings in the order of their documents. The changes since it was written are kept in memory over it
//! ([`super::Words`]): a document of the file is never changed, it goes ([`super::Words::killed`]) and comes again
//! under a new number. A read that fails is noted in the moment's [`crate::pages::stand::Fault`], like one of a row.

use super::below::damaged;
use super::{Doc, Header, Id, LARGE, PAGE, Rest, Sum, TERM, document_key, unpacked};
use crate::files::StoreFiles;
use crate::pages::cache::Cache;
use crate::pages::file::{Entry, Held, Slot, TOGETHER, Unread};
use crate::pages::stand::{Open, Stand};
use crate::pages::{
    PART_ROWS, PART_WORD_BY_ROW, PART_WORD_COLS, PART_WORD_DOC, PART_WORD_KINDS, PART_WORD_LOTS,
    PART_WORD_META, entries_at, entry_at,
};
use crate::state::over::OWN;
use crate::{Row, RowKey, Stamp};
use core_base::fingerprint::file_hash;
use core_base::register::Name;
use core_rows::readers::Readers;
use core_rows::words::{
    ByChannel, Facet, NO_FACET, Page, TABLE_DOCUMENT, TABLE_LIST, TABLE_POSTING,
};
use core_secret::FileKey;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

/// The key of the one entry that says the file holds the index in pages.
pub(super) const PAGED: &[u8] = b"paged index v4";
/// The forms in pages of the builds before. A file of one is read whole and written again: of its pages only the sums are
/// believed ([`Base::said_in_all`]).
pub(super) const PAGED_V3: &[u8] = b"paged index v3";
pub(super) const PAGED_V2: &[u8] = b"paged index v2";
pub(super) const META: &[u8] = b"meta";
/// The most postings one entry of the file holds.
pub(super) const CHUNK: usize = 4096;
/// A page of the file of the words is cut once it holds about this many plain bytes: most of it is read in stretches.
pub(crate) const WORDS_PIECE_BYTES: u32 = 64 * 1024;
/// Numbers of documents that have gone are not given again while the file is written over itself. Once more than half
/// are of none, and more than this many, an open reads the lists and numbers their documents anew.
const GONE_NUMBERS: u64 = 1 << 16;

/// The sums of the words as the file holds them.
#[derive(Serialize, Deserialize)]
pub(super) struct Meta {
    /// The number the next document gets.
    pub next: u32,
    /// How many documents stand.
    pub standing: u64,
    /// How many of them are the count of a word document kept as a row.
    pub kept_documents: u64,
    pub postings: u64,
    pub lists: u64,
    pub unusable: u64,
    pub next_facet: u32,
    pub facets: Vec<(u32, Facet, Sum)>,
}

impl Meta {
    pub fn mostly_gone(&self) -> bool {
        u64::from(self.next) > (2 * self.standing).max(GONE_NUMBERS)
    }

    /// True when the sums can be those of one set of documents.
    fn is_sound(&self) -> bool {
        let numbers: BTreeSet<u32> = self.facets.iter().map(|(number, ..)| *number).collect();
        let facets: BTreeSet<&Facet> = self.facets.iter().map(|(_, facet, _)| facet).collect();
        let once = numbers.len() == self.facets.len() && facets.len() == self.facets.len();
        let numbered = numbers
            .last()
            .is_none_or(|last| *last < self.next_facet && *last != NO_FACET);
        let counted = self
            .lists
            .checked_add(self.kept_documents)
            .is_some_and(|counted| counted <= self.standing);
        let fits = |n: u64| usize::try_from(n).is_ok();
        let sums = self.facets.iter().all(|(.., Sum { corpus, docs })| {
            *docs > 0
                && *docs <= self.standing
                && corpus.documents <= *docs
                && corpus.with.iter().all(|with| *with <= corpus.documents)
        });
        once && numbered
            && counted
            && sums
            && self.standing <= u64::from(self.next)
            && fits(self.postings)
            && fits(self.unusable)
    }

    /// True when the columns hold the documents these sums are of: as many in each facet, and of those that count as
    /// word documents as many and as long as its corpus says. A document of a facet scores under one that scores as
    /// itself, and each under itself where all are lists, which are each of a row of its own. No place behind the last
    /// number is used.
    pub fn agrees(&self, columns: &[Arc<Page>]) -> bool {
        let mut sums: HashMap<u32, Sum> = HashMap::new();
        let (mut used, mut counting) = (0, 0);
        let all_lists = self.lists == self.standing;
        for (number, (page, at)) in (0..).zip(
            columns
                .iter()
                .flat_map(|page| (0..PAGE).map(move |at| (page, at))),
        ) {
            let (facet, length, first, counts) = (
                page.facet[at],
                page.length[at],
                page.scored_as[at],
                page.counts_at(at),
            );
            if first >= self.next.max(1)
                || (number >= self.next
                    && (facet, length, first, counts) != (NO_FACET, [0; 4], 0, false))
            {
                return false;
            }
            if all_lists && counts && first != number {
                return false;
            }
            counting += u64::from(counts);
            if facet == NO_FACET {
                continue;
            }
            let of = &columns[first as usize / PAGE];
            if of.scored_as[first as usize % PAGE] != first {
                return false;
            }
            used += 1;
            let sum = sums.entry(facet).or_default();
            sum.docs += 1;
            if !counts {
                continue;
            }
            sum.corpus.documents += 1;
            for (c, n) in length.iter().enumerate() {
                sum.corpus.with[c] += u64::from(*n != 0);
                sum.corpus.length[c] += u64::from(*n);
            }
        }
        let same = |(number, _, said): &(u32, Facet, Sum)| {
            sums.get(number)
                .is_some_and(|has| has.docs == said.docs && has.corpus == said.corpus)
        };
        counting == self.lists + self.kept_documents
            && used <= self.standing
            && sums.len() == self.facets.len()
            && self.facets.iter().all(same)
    }
}

/// What the file says of one document: all of it but the words of a list, which the list's own row holds.
pub(super) struct Told {
    /// The document with no term, and with no edge where it is a list.
    pub doc: Doc,
    pub terms: u32,
    /// What its postings sum to ([`word_mark`]): its list, or they themselves, say the same.
    pub words: u128,
    /// The terms of postings that came as rows of their own, each with its packed frequency.
    alone: Vec<(Id, u32)>,
    /// The frequencies too large to pack.
    large: Vec<(Id, ByChannel)>,
}

pub(super) type ToldPlain = (
    (Header, Stamp, Option<Readers>, u64, ByChannel),
    (bool, Option<RowKey>),
    (u32, u128, Vec<(Id, u32)>, Vec<(Id, ByChannel)>),
);

const MARK_TAG: [u8; 16] = *b"oneiron.wordmark";

/// What the posting of `term` with this packed frequency adds to the sum of its document ([`Told::words`]): the first
/// half of a BLAKE3 hash over every byte of the stored term, so that no term stands for another. Which document it is of
/// is no part of it, for a list does not know its number; where that counts, the sum is weighed by it
/// (`word_rows/agree.rs`). It lies on the file, so it is never changed but with [`PAGED`].
pub(super) fn word_mark(term: &Id, packed: u32) -> u128 {
    let mut said = [0u8; 16 + 4 + TERM];
    said[..16].copy_from_slice(&MARK_TAG);
    said[16..20].copy_from_slice(&packed.to_le_bytes());
    said[20..].copy_from_slice(&term.to_stored());
    let hash = file_hash(&said);
    u128::from_le_bytes(*hash.first_chunk().expect("a hash is 32 bytes"))
}

/// What the postings `of` one document sum to.
pub(super) fn words_sum<'a>(of: impl Iterator<Item = (&'a Id, u32)>) -> u128 {
    of.fold(0u128, |sum, (term, packed)| {
        sum.wrapping_add(word_mark(term, packed))
    })
}

/// Every bit of `n` in every bit (the last step of SplitMix64).
pub(super) fn mixed(n: u64) -> u64 {
    let n = n.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let n = (n ^ (n >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let n = (n ^ (n >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    n ^ (n >> 31)
}

impl Told {
    /// What the file says of `doc`, whose terms are numbered as `ids` lists them.
    pub fn plain(doc: &Doc, ids: &[Id]) -> Vec<u8> {
        let id = |term: &u32| ids[*term as usize];
        let alone = match doc.list {
            Some(_) => Vec::new(),
            None => doc
                .terms
                .iter()
                .map(id)
                .zip(doc.frequency.iter().copied())
                .collect(),
        };
        let words = words_sum(
            doc.terms
                .iter()
                .map(|term| &ids[*term as usize])
                .zip(doc.frequency.iter().copied()),
        );
        let large = doc
            .large
            .iter()
            .map(|(at, frequency)| (id(&doc.terms[*at as usize]), *frequency))
            .collect();
        let told: ToldPlain = (
            (
                doc.of.clone(),
                doc.stamp,
                doc.readers.clone(),
                doc.seq,
                doc.length,
            ),
            (doc.list.is_some(), doc.document.as_deref().cloned()),
            (doc.terms.len() as u32, words, alone, large),
        );
        super::bytes_of(&told)
    }

    fn read(bytes: &[u8]) -> Option<Told> {
        let (said, (list, document), (terms, words, alone, large)): ToldPlain =
            postcard::from_bytes(bytes).ok()?;
        let (of, stamp, readers, seq, length) = said;
        // A list says its words itself, and a word document kept as a row has none: its key is the one its own header
        // makes, so it never names a row of another.
        let says = match (list, &document) {
            (true, Some(_)) => false,
            (true, None) => alone.is_empty() && large.len() <= terms as usize,
            (false, Some(key)) => {
                key.table == TABLE_DOCUMENT
                    && key.key == document_key(&of)
                    && terms == 0
                    && words == 0
                    && alone.is_empty()
                    && large.is_empty()
            }
            (false, None) => {
                let named = |(id, packed): &(Id, u32)| {
                    *packed != LARGE || large.iter().any(|(of, _)| of == id)
                };
                let sum = words_sum(alone.iter().map(|(id, packed)| (id, *packed)));
                alone.len() == terms as usize && alone.iter().all(named) && sum == words
            }
        };
        if !says {
            return None;
        }
        let doc = Doc {
            of,
            stamp,
            readers,
            seq,
            length,
            terms: Vec::new(),
            frequency: Vec::new(),
            large: Vec::new(),
            list: list.then(|| Rest {
                edges: Vec::new(),
                text: false,
            }),
            document: document.map(Box::new),
        };
        Some(Told {
            doc,
            terms,
            words,
            alone,
            large,
        })
    }

    /// The frequency a posting of `term` packs as `packed`.
    pub fn frequency(&self, term: &Id, packed: u32) -> Option<ByChannel> {
        match packed {
            LARGE => self
                .large
                .iter()
                .find(|(id, _)| id == term)
                .map(|(_, frequency)| *frequency),
            packed => Some(unpacked(packed)),
        }
    }

    /// The frequencies too large to pack.
    pub fn large(&self) -> &[(Id, ByChannel)] {
        &self.large
    }

    /// The terms of a document that is no list.
    pub fn alone(&self) -> &[(Id, u32)] {
        &self.alone
    }

    pub fn frequency_alone(&self, term: &Id) -> Option<ByChannel> {
        let (_, packed) = self.alone.iter().find(|(id, _)| id == term)?;
        self.frequency(term, *packed)
    }
}

pub(super) fn own(part: u8, key: Vec<u8>) -> Slot {
    Slot {
        part,
        table: OWN,
        key,
    }
}

fn bytes_in(entry: Entry) -> Result<Vec<u8>, Unread> {
    match entry.held {
        Held::Bytes(bytes) => Ok(bytes),
        _ => Err(damaged("an entry that is none of its own")),
    }
}

/// The number an entry is filed under.
pub(super) fn number_in(slot: &Slot) -> Result<u32, Unread> {
    let key = <[u8; 4]>::try_from(slot.key.as_slice());
    key.map(u32::from_be_bytes)
        .map_err(|_| damaged("a number that cannot be read"))
}

/// The file of the words under the changes of a moment.
pub(super) struct Base {
    pub open: Arc<Open>,
    files: Arc<dyn StoreFiles>,
    key: Arc<FileKey>,
    cache: Arc<Cache>,
    /// The documents under this number are the file's; those from it on are in memory.
    pub next: u32,
}

impl Base {
    pub fn of(open: &Arc<Open>, stand: &Stand, next: u32) -> Base {
        Base {
            open: open.clone(),
            files: stand.files.clone(),
            key: stand.key.clone(),
            cache: stand.cache.clone(),
            next,
        }
    }

    fn at(&self, slot: &Slot) -> Result<Option<Entry>, Unread> {
        entry_at(
            self.files.as_ref(),
            &self.key,
            &self.cache,
            &self.open.file,
            slot,
        )
    }

    fn bytes_at(&self, slot: &Slot) -> Result<Option<Vec<u8>>, Unread> {
        self.at(slot)?.map(bytes_in).transpose()
    }

    pub fn is_paged(&self) -> Result<bool, Unread> {
        self.is_marked(PAGED)
    }

    fn is_marked(&self, form: &[u8]) -> Result<bool, Unread> {
        Ok(self.at(&own(PART_WORD_KINDS, form.to_vec()))?.is_some())
    }

    /// The sums of a file that is read whole, and whether as many documents must come of it: a build that wrote
    /// [`PAGED_V2`] could hold the postings of one commit in several documents, which are one now. `None` for a file of the
    /// form before the pages, which has none: one that says it has pages, or has some (`pages`), has sums that read.
    pub fn said_in_all(&self, pages: bool) -> Result<Option<(Meta, bool)>, Unread> {
        let of_v2 = self.is_marked(PAGED_V2)?;
        let has_pages = pages || of_v2 || self.is_marked(PAGED_V3)? || self.is_paged()?;
        has_pages.then(|| Ok((self.meta()?, !of_v2))).transpose()
    }

    pub fn meta(&self) -> Result<Meta, Unread> {
        let bytes = self.bytes_at(&own(PART_WORD_META, META.to_vec()))?;
        let meta = bytes
            .and_then(|bytes| postcard::from_bytes(&bytes).ok())
            .filter(Meta::is_sound);
        meta.ok_or_else(|| damaged("no sums that can be read"))
    }

    /// The entries of `part`, for a pass that takes them all: read ahead beside the cache.
    pub fn part(&self, part: u8) -> impl Iterator<Item = Result<(Slot, Entry), Unread>> + '_ {
        let all = self
            .open
            .file
            .ahead_part_alone(self.files.as_ref(), &self.key, part);
        all.take_while(move |next| next.as_ref().map_or(true, |(slot, _)| slot.part == part))
    }

    /// Hands the entries from `first` on to `give` until it says false: through the cache, or beside it for a pass
    /// that takes a whole table (`passing`).
    pub fn each(
        &self,
        first: &Slot,
        passing: bool,
        give: &mut dyn FnMut(&Slot, &Entry) -> Result<bool, Unread>,
    ) -> Result<(), Unread> {
        let (file, files) = (&self.open.file, self.files.as_ref());
        if passing {
            for next in file.ahead(files, &self.key, Some(first)) {
                let (slot, entry) = next?;
                if !give(&slot, &entry)? {
                    break;
                }
            }
            return Ok(());
        }
        let (mut next, mut together) = (file.page_from(first), 1);
        while next < file.pages() {
            let until = file.pages().min(next + together as u32);
            let numbers: Vec<u32> = (next..until).collect();
            let open = |missing: &[u32]| file.read_pages(files, &self.key, missing);
            for page in self.cache.pages(file.name(), &numbers, open)? {
                for (slot, entry) in page.from(first) {
                    if !give(slot, entry)? {
                        return Ok(());
                    }
                }
            }
            next = until;
            together = (together * 2).min(TOGETHER);
        }
        Ok(())
    }

    /// The columns of every document of the file, each facet one of `known`.
    pub fn columns(&self, known: &dyn Fn(u32) -> bool) -> Result<Vec<Arc<Page>>, Unread> {
        let pages = (self.next as usize).div_ceil(PAGE);
        let mut out = Vec::with_capacity(pages);
        for next in self.part(PART_WORD_COLS) {
            let (slot, entry) = next?;
            let page = columns_read(&bytes_in(entry)?)
                .filter(|_| number_in(&slot) == Ok(out.len() as u32));
            let page = page.ok_or_else(|| damaged("columns that cannot be read"))?;
            if page
                .facet
                .iter()
                .any(|facet| *facet != NO_FACET && !known(*facet))
            {
                return Err(damaged("a document of no facet it names"));
            }
            out.push(Arc::new(page));
        }
        match out.len() == pages {
            true => Ok(out),
            false => Err(damaged("other columns than its documents have")),
        }
    }

    /// How many rows stand in each content table at each place under each kind, as they were written.
    pub fn kinds(&self) -> Result<Vec<(Name, Vec<u8>, Vec<u8>)>, Unread> {
        let all = self.part(PART_WORD_KINDS);
        all.map(|next| next.and_then(|(slot, entry)| Ok((slot.table, slot.key, bytes_in(entry)?))))
            .collect()
    }

    /// The documents of `row`, by its encoded key, in their order; none of a row the file does not know. One whose list
    /// it holds it knows.
    pub fn docs_of(&self, row: &[u8]) -> Result<Vec<u32>, Unread> {
        match self.bytes_at(&own(PART_WORD_BY_ROW, row.to_vec()))? {
            Some(bytes) => self.docs_in(&bytes),
            None if self.list(row)?.is_some() => Err(damaged("a list of no document")),
            None => Ok(Vec::new()),
        }
    }

    /// The documents an entry names for its row: one at least, growing, each one of the file's.
    pub fn docs_in(&self, bytes: &[u8]) -> Result<Vec<u32>, Unread> {
        let (numbers, rest) = bytes.as_chunks::<4>();
        let docs: Vec<u32> = numbers
            .iter()
            .map(|number| u32::from_le_bytes(*number))
            .collect();
        let grow = docs.windows(2).all(|two| two[0] < two[1]);
        match rest.is_empty() && grow && docs.last().is_some_and(|last| *last < self.next) {
            true => Ok(docs),
            false => Err(damaged("documents of a row that cannot be read")),
        }
    }

    /// The number of the document an entry is of.
    pub fn document_in(&self, slot: &Slot) -> Result<u32, Unread> {
        let number = number_in(slot)?;
        (number < self.next)
            .then_some(number)
            .ok_or_else(|| damaged("a document past its last number"))
    }

    /// True when it holds the posting of `term` in `row` as a row of its own.
    pub fn holds_posting(&self, row: &[u8], term: &Id) -> Result<bool, Unread> {
        let key = [&term.to_stored()[..], row].concat();
        Ok(self
            .at(&Slot {
                part: PART_ROWS,
                table: TABLE_POSTING,
                key,
            })?
            .is_some())
    }

    pub fn told_in(entry: Entry) -> Result<Told, Unread> {
        Told::read(&bytes_in(entry)?).ok_or_else(|| damaged("a document that cannot be read"))
    }

    /// What is said of document `number`; `None`: it had gone when the file was written.
    pub fn told(&self, number: u32) -> Result<Option<Told>, Unread> {
        let entry = self.at(&own(PART_WORD_DOC, number.to_be_bytes().to_vec()))?;
        entry.map(Base::told_in).transpose()
    }

    /// [`Base::told`] of each of `numbers`: their pages are asked of the disk together.
    pub fn told_each(&self, numbers: &[u32]) -> Result<Vec<Option<Told>>, Unread> {
        let slot = |number: &u32| own(PART_WORD_DOC, number.to_be_bytes().to_vec());
        let slots: Vec<Slot> = numbers.iter().map(slot).collect();
        let entries = entries_at(
            self.files.as_ref(),
            &self.key,
            &self.cache,
            &self.open.file,
            &slots,
        )?;
        entries
            .into_iter()
            .map(|entry| entry.map(Base::told_in).transpose())
            .collect()
    }

    /// The list of `row`, by its encoded key, with its commit.
    pub fn list(&self, row: &[u8]) -> Result<Option<(Row, u64)>, Unread> {
        let slot = Slot {
            part: PART_ROWS,
            table: TABLE_LIST,
            key: row.to_vec(),
        };
        match self.at(&slot)? {
            None => Ok(None),
            Some(Entry {
                seq,
                held: Held::Row(row),
            }) => Ok(Some((row, seq))),
            Some(_) => Err(damaged("a list that is no row")),
        }
    }

    /// The postings of `term`: the numbers of their documents, growing, and the packed frequency in each. All that lies
    /// under the term is gone through: a stretch that is not there, or that lies behind the one that says it is the
    /// last, is damage.
    pub fn lot(&self, term: &Id) -> Result<(Vec<u32>, Vec<u32>), Unread> {
        let (mut documents, mut frequency) = (Vec::new(), Vec::new());
        let (mut next, mut more) = (0, true);
        let first = own(PART_WORD_LOTS, [&term.to_stored()[..], &[0; 4]].concat());
        self.each(&first, false, &mut |slot, entry| {
            if slot.part != PART_WORD_LOTS || !slot.key.starts_with(&term.to_stored()) {
                return Ok(false);
            }
            if !more || Base::lot_of(slot)?.1 != next {
                return Err(damaged("a stretch of postings out of its order"));
            }
            let Held::Bytes(bytes) = &entry.held else {
                return Err(damaged("the postings of a term that are no bytes"));
            };
            more = chunk_read(bytes, &mut documents, &mut frequency)?;
            next += 1;
            Ok(true)
        })?;
        if next > 0 && more {
            return Err(damaged("the postings of a term without their end"));
        }
        self.hold_postings(&documents)?;
        Ok((documents, frequency))
    }

    /// Refuses postings, in the order of their documents, of one that is not the file's.
    pub fn hold_postings(&self, documents: &[u32]) -> Result<(), Unread> {
        match documents.last() {
            Some(last) if *last >= self.next => Err(damaged("a posting of no document")),
            _ => Ok(()),
        }
    }

    /// The term of an entry of postings, and which of its stretches it is.
    pub fn lot_of(slot: &Slot) -> Result<(Id, u32), Unread> {
        let parts = slot.key.split_at_checked(TERM);
        let read = parts.and_then(|(term, chunk)| {
            Some((Id::from_stored(term)?, <[u8; 4]>::try_from(chunk).ok()?))
        });
        let (term, chunk) = read.ok_or_else(|| damaged("postings of no term"))?;
        Ok((term, u32::from_be_bytes(chunk)))
    }
}

// --- the columns

const COLUMNS: usize = PAGE * (4 + 16 + 4) + PAGE / 8;

pub(super) fn columns_plain(page: &Page) -> Vec<u8> {
    let length = page.length.iter().flatten();
    let all = page
        .facet
        .iter()
        .chain(length)
        .chain(&page.scored_as)
        .chain(&page.counts);
    let mut out = Vec::with_capacity(COLUMNS);
    all.for_each(|n| out.extend_from_slice(&n.to_le_bytes()));
    out
}

pub(super) fn columns_read(bytes: &[u8]) -> Option<Page> {
    let (all, rest) = bytes.as_chunks::<4>();
    if bytes.len() != COLUMNS || !rest.is_empty() {
        return None;
    }
    let at = |n: usize| u32::from_le_bytes(all[n]);
    Some(Page {
        facet: std::array::from_fn(at),
        length: std::array::from_fn(|doc| std::array::from_fn(|c| at(PAGE + 4 * doc + c))),
        scored_as: std::array::from_fn(|doc| at(5 * PAGE + doc)),
        counts: std::array::from_fn(|n| at(6 * PAGE + n)),
    })
}

// --- the postings

fn put_number(out: &mut Vec<u8>, mut n: u32) {
    while n >= 0x80 {
        out.push(n as u8 | 0x80);
        n >>= 7;
    }
    out.push(n as u8);
}

fn take_number(bytes: &mut &[u8]) -> Option<u32> {
    let mut out = 0u32;
    for shift in (0..35).step_by(7) {
        let (byte, rest) = bytes.split_first()?;
        *bytes = rest;
        let bits = u32::from(byte & 0x7f);
        out |= bits
            .checked_shl(shift)
            .filter(|shifted| shifted >> shift == bits)?;
        if byte & 0x80 == 0 {
            return Some(out);
        }
    }
    None
}

/// One stretch of postings: whether another follows, how many it holds, then each: how far its document's number is
/// from the one before (the first: the number itself), and its packed frequency.
pub(super) fn chunk_plain(documents: &[u32], frequency: &[u32], more: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + 3 * documents.len());
    out.push(u8::from(more));
    put_number(&mut out, documents.len() as u32);
    let mut before = 0;
    for (document, packed) in documents.iter().zip(frequency) {
        put_number(&mut out, document - before);
        put_number(&mut out, *packed);
        before = *document;
    }
    out
}

/// Reads one stretch after those before it; true when another follows.
pub(super) fn chunk_read(
    bytes: &[u8],
    documents: &mut Vec<u32>,
    frequency: &mut Vec<u32>,
) -> Result<bool, Unread> {
    let mut read = || {
        let (more, mut rest) = bytes.split_first().filter(|(more, _)| **more < 2)?;
        let count = take_number(&mut rest)? as usize;
        if count == 0 || count > CHUNK {
            return None;
        }
        let last = documents.last().copied();
        let mut before = 0u32;
        for n in 0..count {
            let step = take_number(&mut rest)?;
            let document = before.checked_add(step)?;
            let grows = if n == 0 {
                last.is_none_or(|last| document > last)
            } else {
                step > 0
            };
            if !grows {
                return None;
            }
            documents.push(document);
            frequency.push(take_number(&mut rest)?);
            before = document;
        }
        rest.is_empty().then_some(*more == 1)
    };
    read().ok_or_else(|| damaged("postings that cannot be read"))
}
