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
use super::file::{Entry, Page, PageFile, Passed, Slot, TOGETHER, Unread};
use super::merge::Run;
use super::{Listed, PART_INDEX};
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
        }
    }

    /// The files that hold the entries of `part`, newest first.
    pub fn of(&self, part: u8) -> &[Arc<Open>] {
        if part == PART_INDEX {
            &self.made
        } else {
            &self.rows
        }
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
