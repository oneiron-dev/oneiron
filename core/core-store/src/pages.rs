//! The files of pages a moment stands on: sorted runs on the disk, read a page at a time and
//! held in memory under one number (row `a-vault-is-larger-than-its-memory`).
//!
//! Three small doors, each a module of its own, so that a later row changes one without the
//! others:
//! - [`file`]: one file. Write a sorted run, read at a key, read ahead.
//! - [`cache`]: what is held of the files in memory. Hold under the number.
//! - the list, here: which files a moment stands on, newest first, with the copies of each, and the large files
//!   kept in pieces ([`LargeListed`]), each a copy a file of its own ([`packing`]).
//!
//! [`merge`] reads several runs as one: what a merge of files writes, and what a file written
//! again for an erase leaves out.
//!
//! The journal engine stands every moment on them (`crate::journal::paged`): a compaction writes
//! one new file with what changed since the last, the head of the fresh journal names the list,
//! and [`stand`] is the list opened, which a moment reads below its newest changes.
//! [`carry_over`] reads a folder of before, which held one image of the whole state.

pub(crate) mod cache;
pub(crate) mod carry_over;
pub(crate) mod file;
pub(crate) mod merge;
pub(crate) mod packing;
pub(crate) mod stand;
#[cfg(test)]
mod tests;

use crate::files::StoreFiles;
use cache::Cache;
use core_secret::FileKey;
use file::{Entry, FileName, Marks, Page, PageFile, Slot, TOGETHER, Unread, Written};
use packing::{CopyPacking, CopyPlace};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

/// The part of a slot ([`Slot::part`]) for a row of the vault.
pub(crate) const PART_ROWS: u8 = 1;
/// The part for an entry of a kept index. Its file is made from rows ([`file::Head`]).
pub(crate) const PART_INDEX: u8 = 2;
/// The part for a marker of work owed.
pub(crate) const PART_MARKERS: u8 = 3;
/// The part for a use of large bytes.
pub(crate) const PART_BLOB_USES: u8 = 4;
/// The part for an item of the feed, filed by its commit's number.
pub(crate) const PART_FEED: u8 = 5;
/// The part for the blobs one row uses.
pub(crate) const PART_BLOB_ROWS: u8 = 6;
/// The part for the count of a blob's uses that were written with a row's key.
pub(crate) const PART_BLOB_ROW_USES: u8 = 7;
/// In the file of the words: what the rows of the vault say of one indexed row.
pub(crate) const PART_WORD_GUARD: u8 = 8;
/// In the file of the words: how many rows of a kind stand in a table at a place.
pub(crate) const PART_WORD_KINDS: u8 = 9;
/// In the file of one copy of a large file: a piece of its plain bytes ([`packing`]).
pub(crate) const PART_LARGE: u8 = 10;
/// In a file of bodies: the body of a row of the vault that left its page (format 10, piece A2 of
/// `a-program-names-the-tier-of-a-thing`). The row's entry stays in its page without the body and names the
/// body's hash and length ([`file::Held::away`]); the body's entry has the commit of the row's.
pub(crate) const PART_BODY: u8 = 11;
/// In the file of the words: the sums of the word index ([`crate::word_rows`]), one entry.
pub(crate) const PART_WORD_META: u8 = 12;
/// In the file of the words: what a search reads of 256 documents, in columns.
pub(crate) const PART_WORD_COLS: u8 = 13;
/// In the file of the words: what is said of one document beside its words, by its number.
pub(crate) const PART_WORD_DOC: u8 = 14;
/// In the file of the words: the numbers of the documents of one row.
pub(crate) const PART_WORD_BY_ROW: u8 = 15;
/// In the file of the words: a stretch of the postings of one term.
pub(crate) const PART_WORD_LOTS: u8 = 16;

/// One copy, an entry of the list: where it lies, how it is packed, its file and its bytes there, and when it was
/// last read good. The list's head is laid out with all of them from format 9 on, also where only a later piece
/// of the cut first uses one (a second copy, a second folder, the batches of last reads).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct CopyAt {
    pub place: CopyPlace,
    /// How the copy is packed. `None` for a file of rows: its pages as they are, packed as its own head says.
    pub packing: Option<CopyPacking>,
    /// The copy's file in its place; `None` for a copy in memory.
    pub file: Option<FileName>,
    /// The bytes of the copy at its place.
    pub bytes: u64,
    /// The moment its content was last hashed good, as whoever read it said; 0: not since it was written.
    pub last_read_good: u64,
}

impl CopyAt {
    /// The one copy of a file of pages in the store's folder.
    pub fn of_pages(name: FileName, bytes: u64) -> CopyAt {
        CopyAt {
            place: CopyPlace::Folder,
            packing: None,
            file: Some(name),
            bytes,
            last_read_good: 0,
        }
    }
}

/// One large file as the list names it: the hash of its plain bytes, their length, and its copies in the order a
/// read takes them (the order of its tier). A large file no entry names lies as it was staged: sealed whole.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct LargeListed {
    pub hash: [u8; 32],
    pub plain_bytes: u64,
    pub copies: Vec<CopyAt>,
}

impl LargeListed {
    /// True when a copy of it is the file `name`.
    pub fn names(&self, name: &FileName) -> bool {
        self.copies.iter().any(|copy| copy.file == Some(*name))
    }
}

/// One file as the list names it: its name, what its head says of it, and its copies, each a
/// packing at a place. A file of rows has one copy, in the folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Listed {
    pub name: FileName,
    pub made_from_rows: bool,
    /// The bytes of the file on the disk.
    pub bytes: u64,
    pub entries: u64,
    /// The oldest and the newest commit of its entries.
    pub oldest: u64,
    pub newest: u64,
    pub copies: Vec<CopyAt>,
}

impl Listed {
    /// ONE ENTRY OF SEVERAL COPIES: the same bodies written once for each copy, each a file of its own under its
    /// own name and packed as its pair says, in the order a read takes them. The entry goes by the name of its
    /// first copy and counts the bytes of all of them. `None` when no copy was written.
    pub fn of_copies(written: &[(Written, CopyPacking, u64)]) -> Option<Listed> {
        let (first, _, _) = written.first()?;
        let mut listed = Listed::here(first);
        listed.bytes = written.iter().map(|(copy, _, _)| copy.bytes).sum();
        listed.copies = written
            .iter()
            .map(|(copy, packing, at)| CopyAt {
                place: CopyPlace::Folder,
                packing: Some(*packing),
                file: Some(copy.name),
                bytes: copy.bytes,
                last_read_good: *at,
            })
            .collect();
        Some(listed)
    }

    /// The packing of a file of bodies (of its first copy); `None` for a file of rows.
    pub fn packing_of_bodies(&self) -> Option<CopyPacking> {
        self.copies.first().and_then(|copy| copy.packing)
    }

    /// The packings of the copies of a file of bodies, in the order a read takes them; empty for a file of rows.
    pub fn packings_of_bodies(&self) -> Vec<CopyPacking> {
        self.copies.iter().filter_map(|copy| copy.packing).collect()
    }

    /// True for a file of bodies packed as ONE UNIT: what a cold tier makes of a whole project.
    pub fn one_unit(&self) -> bool {
        self.copies
            .iter()
            .any(|copy| copy.packing.is_some_and(|packing| packing.one_unit()))
    }

    /// The files of the entry in the folder, one for each copy, in the order a read takes them.
    pub fn files(&self) -> Vec<FileName> {
        let files: Vec<FileName> = self.copies.iter().filter_map(|copy| copy.file).collect();
        if files.is_empty() {
            return vec![self.name];
        }
        files
    }

    /// True when the entry or one of its copies is the file `name`.
    pub fn names(&self, name: &FileName) -> bool {
        self.name == *name || self.copies.iter().any(|copy| copy.file == Some(*name))
    }

    /// A file just written, with its one copy here.
    pub fn here(written: &Written) -> Listed {
        Listed {
            name: written.name,
            made_from_rows: written.made_from_rows,
            bytes: written.bytes,
            entries: written.entries,
            oldest: written.oldest,
            newest: written.newest,
            copies: vec![CopyAt::of_pages(written.name, written.bytes)],
        }
    }
}

/// The files a moment stands on, newest first: of the entries of one slot, the one of the file
/// named first is the slot's. A list is never changed: a compaction or a merge makes the next.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct List {
    files: Vec<Listed>,
}

impl List {
    /// The list of `files`, newest first.
    pub fn of(files: impl Iterator<Item = Listed>) -> List {
        List {
            files: files.collect(),
        }
    }

    /// The files, newest first.
    pub fn files(&self) -> &[Listed] {
        &self.files
    }

    /// True when the list names the file `name`: a file of pages no list names is what a write
    /// cut short left behind.
    pub fn names(&self, name: &FileName) -> bool {
        self.files.iter().any(|file| file.names(name))
    }

    /// Every copy of every file, to mark its last good read.
    pub fn copies_mut(&mut self) -> impl Iterator<Item = &mut CopyAt> {
        self.files
            .iter_mut()
            .flat_map(|file| file.copies.iter_mut())
    }

    /// The bytes of all its files on the disk.
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|file| file.bytes).sum()
    }

    /// The list after a compaction wrote `written` with what changed since the last.
    #[cfg(test)]
    pub fn with_newest(&self, written: &Written) -> List {
        let mut files = vec![Listed::here(written)];
        files.extend(self.files.iter().cloned());
        List { files }
    }

    /// The list after the files `merged` became `into` (none, when nothing of them was left).
    /// The files merged lie side by side in the list, in its order: the new file takes their
    /// place, so what was newer than all of them stays newer. `None` when they do not.
    #[cfg(test)]
    pub fn with_merged(&self, merged: &[FileName], into: Option<&Written>) -> Option<List> {
        let first = self
            .files
            .iter()
            .position(|file| Some(&file.name) == merged.first())?;
        let stretch = self.files.get(first..first + merged.len())?;
        if !stretch.iter().map(|file| &file.name).eq(merged.iter()) {
            return None;
        }
        let mut files = self.files[..first].to_vec();
        files.extend(into.map(Listed::here));
        files.extend_from_slice(&self.files[first + merged.len()..]);
        Some(List { files })
    }
}

/// What `file` holds under `slot`, read at the key through the cache: `None` is "not here".
pub(crate) fn entry_at(
    files: &dyn StoreFiles,
    key: &FileKey,
    cache: &Cache,
    file: &PageFile,
    slot: &Slot,
) -> Result<Option<Entry>, Unread> {
    entry_at_marked(files, key, cache, file, slot, &Marks::new())
}

/// [`entry_at`] for a read that asks more than one file for `slot` ([`PageFile::page_of_marked`]).
pub(crate) fn entry_at_marked(
    files: &dyn StoreFiles,
    key: &FileKey,
    cache: &Cache,
    file: &PageFile,
    slot: &Slot,
    marks: &Marks,
) -> Result<Option<Entry>, Unread> {
    let Some(number) = file.page_of_marked(slot, marks) else {
        return Ok(None);
    };
    let page = cache.page(file.name(), number, || file.read_page(files, key, number))?;
    Ok(page.get(slot).cloned())
}

/// What `file` holds under each of `slots`, in the order asked (the hits of a search, the rows
/// an index names): the pages the cache does not hold are asked of the disk together,
/// [`TOGETHER`] at a time.
pub(crate) fn entries_at(
    files: &dyn StoreFiles,
    key: &FileKey,
    cache: &Cache,
    file: &PageFile,
    slots: &[Slot],
) -> Result<Vec<Option<Entry>>, Unread> {
    let wanted: Vec<Option<u32>> = slots.iter().map(|slot| file.page_of(slot)).collect();
    let mut numbers: Vec<u32> = wanted.iter().flatten().copied().collect();
    numbers.sort_unstable();
    numbers.dedup();
    let mut pages: HashMap<u32, Arc<Page>> = HashMap::with_capacity(numbers.len());
    for together in numbers.chunks(TOGETHER) {
        let open = |missing: &[u32]| file.read_pages(files, key, missing);
        let read = cache.pages(file.name(), together, open)?;
        pages.extend(together.iter().copied().zip(read));
    }
    let held = |(slot, number): (&Slot, Option<u32>)| {
        let page = pages.get(&number?)?;
        page.get(slot).cloned()
    };
    Ok(slots.iter().zip(wanted).map(held).collect())
}
