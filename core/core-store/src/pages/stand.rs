//! The list opened: the files a moment stands on, each held open (its head, its first keys and
//! its filter in memory, its pages on the disk), and what a read below the newest changes asks
//! of them.
//!
//! A file leaves the folder in one of two ways. A merge that replaced it dooms it
//! ([`Open::doom`]): it goes when the last moment that stands on it lets go, so a pass over the
//! whole vault that began before the merge reads on. An erase removes it at once
//! ([`Open::remove_now`]): a reader whose moment held it gets [`Unread::Gone`] at its next read,
//! and the erase waits for nobody.

use super::cache::Cache;
use super::file::{BodyAt, Entry, Held, Page, PageFile, Passed, Slot, TOGETHER, Unread};
use super::merge::Run;
use super::{Listed, PART_BODY, PART_INDEX};
use crate::BlobHash;
use crate::engine::hold;
use crate::files::StoreFiles;
use core_secret::FileKey;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// What a read of the files could not give, remembered by the moment that asked: the first such
/// read of a snapshot and its copies, or of one change while it is built. A read that fails
/// answers its caller as if nothing were there and leaves the reason here; whoever answers or
/// commits on what was read asks for it first, so "could not be read" never ends as "no such row".
#[derive(Clone, Default)]
pub(crate) struct Fault {
    first: Arc<Mutex<Option<Unread>>>,
    /// The store's own count of such reads, for a snapshot that a store lent.
    told: Option<Arc<Unreads>>,
}

/// Every read of a store's files that could not be given, whichever snapshot asked: how many
/// since the open, and the last. Whoever read through many short snapshots asks here.
#[derive(Default)]
pub(crate) struct Unreads(Mutex<(u64, Option<Unread>)>);

impl Unreads {
    pub fn so_far(&self) -> u64 {
        hold(&self.0).0
    }

    /// The last read that could not be given, when one came after the count `mark`.
    pub fn since(&self, mark: u64) -> Option<Unread> {
        let seen = hold(&self.0);
        (seen.0 > mark).then(|| seen.1.clone()).flatten()
    }
}

impl Fault {
    /// A cell whose notes are counted by the store too.
    pub fn telling(store: &Arc<Unreads>) -> Fault {
        Fault {
            first: Arc::default(),
            told: Some(store.clone()),
        }
    }

    pub fn note(&self, unread: Unread) {
        if let Some(store) = &self.told {
            let mut seen = hold(&store.0);
            seen.0 += 1;
            seen.1 = Some(unread.clone());
        }
        hold(&self.first).get_or_insert(unread);
    }

    /// The first read that failed, if one did.
    pub fn seen(&self) -> Option<Unread> {
        hold(&self.first).clone()
    }

    /// A run that ends at the first entry that could not be read, which is noted.
    pub fn ending<'a>(
        &'a self,
        run: impl Iterator<Item = Result<(Slot, Entry), Unread>> + 'a,
    ) -> impl Iterator<Item = (Slot, Entry)> + 'a {
        run.map_while(move |next| match next {
            Ok(entry) => Some(entry),
            Err(unread) => {
                self.note(unread);
                None
            }
        })
    }
}

/// One file of a list as it lies in the folder.
pub(crate) struct Lying {
    pub listed: Listed,
    files: Arc<dyn StoreFiles>,
    cache: Arc<Cache>,
    doomed: AtomicBool,
    /// True once the file has been removed from the folder; serializes `remove_now` and `Drop`.
    removed: Arc<Mutex<bool>>,
}

impl Lying {
    pub fn new(files: &Arc<dyn StoreFiles>, cache: &Arc<Cache>, listed: Listed) -> Lying {
        Lying {
            listed,
            files: files.clone(),
            cache: cache.clone(),
            doomed: AtomicBool::new(false),
            removed: Arc::new(Mutex::new(false)),
        }
    }

    /// Handle telling whether this file has already been removed from the folder.
    pub fn removed_handle(&self) -> Arc<Mutex<bool>> {
        self.removed.clone()
    }

    /// No list names the file any more: it goes when the last moment lets go of it.
    pub fn doom(&self) {
        self.doomed.store(true, Ordering::SeqCst);
    }

    /// Removes the file now, and what the cache holds of it: what an erase does.
    pub fn remove_now(&self) -> std::io::Result<()> {
        self.doomed.store(true, Ordering::SeqCst);
        self.cache.forget(self.listed.name);
        let mut removed = hold(&self.removed);
        if !*removed {
            self.files.remove(&self.listed.name.on_disk())?;
            *removed = true;
        }
        Ok(())
    }
}

impl Drop for Lying {
    fn drop(&mut self) {
        self.cache.forget(self.listed.name);
        if self.doomed.load(Ordering::SeqCst) {
            let mut removed = hold(&self.removed);
            // A file that cannot be removed now is removed by the next open: no list names it.
            if !*removed && self.files.remove(&self.listed.name.on_disk()).is_ok() {
                *removed = true;
            }
        }
    }
}

/// One file of the list, held open.
pub(crate) struct Open {
    pub file: PageFile,
    pub lying: Arc<Lying>,
}

impl Open {
    /// Opens the file the list names: its front, its head and its index are read, and no page.
    pub fn open(
        files: &Arc<dyn StoreFiles>,
        key: &FileKey,
        cache: &Arc<Cache>,
        listed: Listed,
    ) -> Result<Arc<Open>, Unread> {
        let file = PageFile::open(files.as_ref(), key, listed.name)?;
        let (first_keys, filter) = file.held_bytes();
        cache.hold_file(listed.name, [first_keys, filter, file.dictionary_bytes()]);
        Ok(Arc::new(Open {
            file,
            lying: Arc::new(Lying::new(files, cache, listed)),
        }))
    }
}

/// The slot the body of the row at `row` lies under in a file of bodies.
pub(crate) fn body_slot(row: &Slot) -> Slot {
    Slot {
        part: PART_BODY,
        table: row.table.clone(),
        key: row.key.clone(),
    }
}

/// Where a run of a file begins.
#[derive(Clone, Copy)]
pub(crate) enum Begin<'s> {
    /// At the first entry of this part.
    Part(u8),
    /// At the first slot not below this one.
    At(&'s Slot),
}

/// The files a moment stands on, held open.
pub(crate) struct Stand {
    pub files: Arc<dyn StoreFiles>,
    pub key: Arc<FileKey>,
    pub cache: Arc<Cache>,
    /// The files that hold rows and what is kept beside them, newest first.
    pub rows: Vec<Arc<Open>>,
    /// The files made from rows (the entries of the kept indexes), newest first.
    pub made: Vec<Arc<Open>>,
    /// The file of the words: read whole at open, written whole by each compaction.
    pub words: Option<Arc<Lying>>,
    /// The files of bodies that left their pages, newest first, each packed as the pair of its tier says. A merge
    /// takes none of them along: only a move of texts and an erase write one again.
    pub bodies: Vec<Arc<Open>>,
}

impl Stand {
    /// The stand of a store with no file of pages yet.
    pub fn empty(files: Arc<dyn StoreFiles>, key: Arc<FileKey>, cache: Arc<Cache>) -> Stand {
        Stand {
            files,
            key,
            cache,
            rows: Vec::new(),
            made: Vec::new(),
            words: None,
            bodies: Vec::new(),
        }
    }

    /// The files that hold the entries of `part`, newest first.
    pub fn of(&self, part: u8) -> &[Arc<Open>] {
        if part == PART_INDEX {
            &self.made
        } else if part == PART_BODY {
            &self.bodies
        } else {
            &self.rows
        }
    }

    /// The pages `numbers` of a file of bodies through the cache: the pieces it does not hold are asked of the
    /// disk together, and the ask is counted.
    fn body_pages(&self, open: &Open, numbers: &[u32]) -> Result<Vec<Arc<Page>>, Unread> {
        self.cache.pages(open.file.name(), numbers, |missing| {
            self.cache.bodies_asked(missing.len());
            open.file
                .read_pages(self.files.as_ref(), &self.key, missing)
        })
    }

    /// The body of the row at `row` that left its page at the commit `seq`, as the newest file of bodies that has
    /// it holds it. A body no file gives with the length and the hash its row names is damage, never "no body".
    pub fn body(&self, row: &Slot, seq: u64, at: &BodyAt) -> Result<Vec<u8>, Unread> {
        let slot = body_slot(row);
        for open in &self.bodies {
            let Some(number) = open.file.page_of(&slot) else {
                continue;
            };
            let pages = self.body_pages(open, &[number])?;
            let Some(entry) = pages.first().and_then(|page| page.get(&slot)) else {
                continue;
            };
            if let Held::Bytes(bytes) = &entry.held
                && entry.seq == seq
                && bytes.len() as u64 == at.bytes
                && BlobHash::of(bytes).0 == at.hash
            {
                return Ok(bytes.clone());
            }
        }
        let why = "the body of a row left its page, and no file of bodies the list names \
                   holds it as the row names it";
        Err(Unread::Damaged(why.to_string()))
    }

    /// An entry of a row as a reader takes it: with its body, also where that left its page.
    pub fn whole(&self, slot: &Slot, entry: Entry) -> Result<Entry, Unread> {
        if !entry.held.is_left(slot) {
            return Ok(entry);
        }
        let Some((mut row, at)) = entry.held.left(slot) else {
            let why = "the slot of a row holds bytes that are no row whose body left its page";
            return Err(Unread::Damaged(why.to_string()));
        };
        row.body = self.body(slot, entry.seq, &at)?;
        Ok(Entry {
            seq: entry.seq,
            held: Held::Row(row),
        })
    }

    /// The file of bodies that holds the body of the row at `row`: the newest that has it.
    pub fn body_file(&self, row: &Slot) -> Result<Option<&Arc<Open>>, Unread> {
        let slot = body_slot(row);
        let may = |open: &&Arc<Open>| open.file.page_of(&slot).is_some();
        let may: Vec<&Arc<Open>> = self.bodies.iter().filter(may).collect();
        if let [one] = may[..] {
            // By the first keys and the filters alone: no piece is opened to say how a body is kept.
            return Ok(Some(one));
        }
        for open in may {
            let held = super::entry_at(
                self.files.as_ref(),
                &self.key,
                &self.cache,
                &open.file,
                &slot,
            )?;
            if held.is_some() {
                return Ok(Some(open));
            }
        }
        Ok(None)
    }

    /// The rows at `rows` are about to be read: the pages of the files of rows that hold them, and then the
    /// packed pieces of the bodies that left their pages, are asked of the disk together where the cache does not
    /// hold them, [`TOGETHER`] at a time.
    pub fn ahead(&self, rows: &[Slot]) -> Result<(), Unread> {
        let files = self.files.as_ref();
        let (mut left, mut away) = (rows.to_vec(), Vec::new());
        for open in &self.rows {
            if left.is_empty() {
                break;
            }
            let held = super::entries_at(files, &self.key, &self.cache, &open.file, &left)?;
            let mut rest = Vec::new();
            for (slot, entry) in left.into_iter().zip(held) {
                match entry {
                    Some(entry) if entry.held.is_left(&slot) => away.push(body_slot(&slot)),
                    Some(_) => {}
                    None => rest.push(slot),
                }
            }
            left = rest;
        }
        for open in &self.bodies {
            if away.is_empty() {
                break;
            }
            let wanted: Vec<Option<u32>> =
                away.iter().map(|slot| open.file.page_of(slot)).collect();
            let mut numbers: Vec<u32> = wanted.iter().flatten().copied().collect();
            numbers.sort_unstable();
            numbers.dedup();
            for together in numbers.chunks(TOGETHER) {
                self.body_pages(open, together)?;
            }
            let rest = away.into_iter().zip(wanted);
            away = rest
                .filter(|(_, number)| number.is_none())
                .map(|(slot, _)| slot)
                .collect();
        }
        Ok(())
    }

    /// What the files hold under `slot`: the entry of the newest file that has one, which may
    /// say the slot is gone. `None` is "not here".
    pub fn get(&self, slot: &Slot) -> Result<Option<Entry>, Unread> {
        for open in self.of(slot.part) {
            let held = super::entry_at(
                self.files.as_ref(),
                &self.key,
                &self.cache,
                &open.file,
                slot,
            )?;
            if held.is_some() {
                return Ok(held);
            }
        }
        Ok(None)
    }

    /// False when no file can hold `slot`: answered by the first keys and the filters, with no read.
    pub fn may_hold(&self, slot: &Slot) -> bool {
        self.of(slot.part)
            .iter()
            .any(|open| open.file.page_of(slot).is_some())
    }

    /// One run a file of `part`, newest first, each from `begin` on. A scan reads through the
    /// cache; a pass over the whole vault (`passing`) reads ahead beside it and counts as no use.
    pub fn runs<'a>(&'a self, part: u8, begin: Begin<'_>, passing: bool) -> Vec<Run<'a>> {
        let run = |open: &'a Arc<Open>| -> Run<'a> {
            if passing {
                let files = self.files.as_ref();
                match begin {
                    Begin::Part(part) => Box::new(open.file.ahead_part(files, &self.key, part)),
                    Begin::At(slot) => Box::new(open.file.ahead(files, &self.key, Some(slot))),
                }
            } else {
                Box::new(Through::new(self, open, begin))
            }
        };
        self.of(part).iter().map(run).collect()
    }

    /// One run a file of `part`, newest first, for a pass over the whole vault that goes on past
    /// what a file cannot give ([`PageFile::past`]). The runs share the one number: the pages they
    /// hold beside the cache fit in it together, but for the one page of each file a pass needs.
    pub fn runs_past<'a>(&'a self, part: u8, passed: &'a Passed<'a>) -> Vec<Run<'a>> {
        let open = self.of(part);
        let most = self.cache.most() / open.len().max(1) as u64;
        let run = |open: &'a Arc<Open>| -> Run<'a> {
            let files = self.files.as_ref();
            Box::new(open.file.past(files, &self.key, part, most, passed).map(Ok))
        };
        open.iter().map(run).collect()
    }
}

/// Where a scan begins, kept until its first page is at hand.
enum Began {
    Part(u8),
    At(Slot),
}

/// The entries of one file from a place on, read through the cache: a scan. It asks for one
/// page, then two, then four, then [`TOGETHER`] at a time, so a short scan reads one page and a
/// long one reads its pages side by side. After an [`Unread`] it gives nothing more.
struct Through<'a> {
    stand: &'a Stand,
    open: &'a Open,
    /// The next page to ask for, and how many to ask for together.
    next: u32,
    together: usize,
    began: Option<Began>,
    /// The pages at hand, and the next entry of the first of them.
    pages: VecDeque<Arc<Page>>,
    at: usize,
}

impl<'a> Through<'a> {
    fn new(stand: &'a Stand, open: &'a Open, begin: Begin<'_>) -> Through<'a> {
        let (next, began) = match begin {
            Begin::Part(part) => (open.file.page_from_part(part), Began::Part(part)),
            Begin::At(slot) => (open.file.page_from(slot), Began::At(slot.clone())),
        };
        Through {
            stand,
            open,
            next,
            together: 1,
            began: Some(began),
            pages: VecDeque::new(),
            at: 0,
        }
    }

    /// Asks the cache for the next pages. False when the file has no more.
    fn more(&mut self) -> Result<bool, Unread> {
        let pages = self.open.file.pages();
        if self.next >= pages {
            return Ok(false);
        }
        let until = pages.min(self.next.saturating_add(self.together as u32));
        let numbers: Vec<u32> = (self.next..until).collect();
        self.next = until;
        self.together = (self.together * 2).min(TOGETHER);
        let (file, stand) = (&self.open.file, self.stand);
        let read = stand.cache.pages(file.name(), &numbers, |missing| {
            file.read_pages(stand.files.as_ref(), &stand.key, missing)
        })?;
        self.pages.extend(read);
        self.at = 0;
        if let (Some(began), Some(first)) = (self.began.take(), self.pages.front()) {
            let from = match &began {
                Began::Part(part) => first.from_part(*part),
                Began::At(slot) => first.from(slot),
            };
            self.at = first.entries().len() - from.len();
        }
        Ok(true)
    }
}

impl Iterator for Through<'_> {
    type Item = Result<(Slot, Entry), Unread>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(page) = self.pages.front() {
                if let Some(entry) = page.entries().get(self.at) {
                    self.at += 1;
                    return Some(Ok(entry.clone()));
                }
                self.pages.pop_front();
                self.at = 0;
                continue;
            }
            match self.more() {
                Ok(true) => {}
                Ok(false) => return None,
                Err(unread) => {
                    self.next = self.open.file.pages();
                    return Some(Err(unread));
                }
            }
        }
    }
}
