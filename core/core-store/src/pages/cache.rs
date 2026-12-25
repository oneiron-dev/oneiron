//! What is held of the files in memory, under the one number (`store.memory_bytes`).
//!
//! Everything held of the files counts: the opened pages, and the first keys, the filter and the
//! dictionary of each open file. When a page would pass the number, the page used longest ago goes
//! first. The first keys, the filters and the dictionaries are not let go (a read needs them before
//! it knows its page and to open it), so a number smaller than they are holds no page at all: the
//! read is then answered from the disk each time, and still answers the same.
//!
//! The number refuses nothing and changes no answer. [`Memory::Free`] keeps every page read.
//! Nothing here reads a clock: use is counted, one for each ask.
//!
//! The cache also holds THE MARKS OF THE COPIES, which the stands and the writer share: when a copy's file was
//! last read with its content hashed good (at the moment whoever drives the store last told, [`Cache::reads_at`]),
//! which copies count as missing (a piece of theirs did not open), and which files packed as one unit had a
//! thing opened while they slept. A mark changes no answer and refuses nothing; the marks of good reads are
//! written into the list's head in batches ([`Cache::good_reads_wait`]).

use super::file::{FileName, Page, Unread};
use crate::engine::hold;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};

/// The one number of memory, as the Setting gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Memory {
    /// Every page read stays.
    Free,
    /// No more than this many bytes of the files are held.
    Most(u64),
}

/// What the cache holds now and what it did since it was made, by part.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counted {
    /// The opened pages held now, and their bytes.
    pub pages: u64,
    pub page_bytes: u64,
    /// The bytes of the first keys and of the filters of the files held open.
    pub first_key_bytes: u64,
    pub filter_bytes: u64,
    /// The bytes of the dictionaries of the files held open (a file of many compressed pages has one).
    pub dictionary_bytes: u64,
    /// The most bytes ever held at once, all parts together.
    pub most_held: u64,
    /// Pages read from the disk because the cache did not hold them.
    pub opened: u64,
    /// Asks the cache answered with a page it held.
    pub found: u64,
    /// Pages let go to stay under the number.
    pub let_go: u64,
    /// Packed pieces of bodies that left their pages, read from the disk because the cache did not hold them,
    /// and how many times the disk was asked for them: the pieces of one ask are read together.
    pub body_pieces_opened: u64,
    pub body_asks: u64,
}

impl Counted {
    /// The bytes held now, all parts together.
    pub fn held(&self) -> u64 {
        self.page_bytes + self.first_key_bytes + self.filter_bytes + self.dictionary_bytes
    }
}

type At = (FileName, u32);

struct HeldPage {
    page: Arc<Page>,
    bytes: u64,
    /// The count of asks at its last use.
    used: u64,
}

struct Inner {
    memory: Memory,
    pages: HashMap<At, HeldPage>,
    /// The pages by their last use, the one used longest ago first.
    by_use: BTreeMap<u64, At>,
    asks: u64,
    /// The first key bytes, the filter bytes and the dictionary bytes of each file held open.
    files: HashMap<FileName, [u64; 3]>,
    counted: Counted,
    /// The moment reads are read at, as it was last told; 0 before any was.
    clock: u64,
    /// When each copy's file was last read good since this store was opened.
    good: HashMap<FileName, u64>,
    /// True while a mark of `good` may be newer than what the list's head holds.
    good_waits: bool,
    /// The copies counted missing: a piece of theirs did not open, or they did not open at all.
    missing: HashSet<FileName>,
    /// The files packed as one unit of which a thing was opened from the disk: their other pieces follow.
    waking: Vec<FileName>,
}

impl Inner {
    fn fits(&self, more: u64) -> bool {
        match self.memory {
            Memory::Free => true,
            Memory::Most(most) => self.counted.held() + more <= most,
        }
    }

    fn let_go_of(&mut self, at: &At) -> bool {
        let Some(held) = self.pages.remove(at) else {
            return false;
        };
        self.by_use.remove(&held.used);
        self.counted.pages -= 1;
        self.counted.page_bytes -= held.bytes;
        true
    }

    /// Lets the pages used longest ago go until `more` bytes fit, or no page is left.
    fn make_room(&mut self, more: u64) {
        while !self.fits(more) {
            let Some((_, at)) = self.by_use.first_key_value() else {
                return;
            };
            let at = *at;
            self.let_go_of(&at);
            self.counted.let_go += 1;
        }
    }

    fn noted(&mut self) {
        self.counted.most_held = self.counted.most_held.max(self.counted.held());
    }

    /// The held page at `at`, counted as used now.
    fn used(&mut self, at: &At) -> Option<Arc<Page>> {
        self.asks += 1;
        let asks = self.asks;
        let held = self.pages.get_mut(at)?;
        self.by_use.remove(&held.used);
        held.used = asks;
        self.by_use.insert(asks, *at);
        self.counted.found += 1;
        Some(held.page.clone())
    }

    /// Holds a page just read, when it fits once the pages used longest ago are gone.
    fn hold_page(&mut self, at: At, page: Page) -> Arc<Page> {
        self.counted.opened += 1;
        if let Some(held) = self.pages.get(&at) {
            // Another reader read the same page meanwhile: one copy is held.
            return held.page.clone();
        }
        let bytes = page.held_bytes() as u64;
        let page = Arc::new(page);
        self.make_room(bytes);
        if self.fits(bytes) {
            self.asks += 1;
            let used = self.asks;
            self.pages.insert(
                at,
                HeldPage {
                    page: page.clone(),
                    bytes,
                    used,
                },
            );
            self.by_use.insert(used, at);
            self.counted.pages += 1;
            self.counted.page_bytes += bytes;
            self.noted();
        }
        page
    }
}

/// The pages held of the files of one store, under the one number.
pub(crate) struct Cache {
    inner: Mutex<Inner>,
}

impl Cache {
    pub fn new(memory: Memory) -> Cache {
        let inner = Inner {
            memory,
            pages: HashMap::new(),
            by_use: BTreeMap::new(),
            asks: 0,
            files: HashMap::new(),
            counted: Counted::default(),
            clock: 0,
            good: HashMap::new(),
            good_waits: false,
            missing: HashSet::new(),
            waking: Vec::new(),
        };
        Cache {
            inner: Mutex::new(inner),
        }
    }

    /// Takes a new number: pages go at once until what is held fits it.
    pub fn set_memory(&self, memory: Memory) {
        let mut inner = hold(&self.inner);
        inner.memory = memory;
        inner.make_room(0);
    }

    /// The one number in bytes, as large as can be with [`Memory::Free`]: what a pass that holds its
    /// pages beside the cache keeps to.
    pub fn most(&self) -> u64 {
        match hold(&self.inner).memory {
            Memory::Free => u64::MAX,
            Memory::Most(most) => most,
        }
    }

    /// Counts the first keys, the filter and the dictionary of a file that is held open from here on.
    pub fn hold_file(
        &self,
        name: FileName,
        [first_key_bytes, filter_bytes, dictionary_bytes]: [u64; 3],
    ) {
        let mut inner = hold(&self.inner);
        let held = [first_key_bytes, filter_bytes, dictionary_bytes];
        if inner.files.insert(name, held).is_some() {
            return;
        }
        inner.counted.first_key_bytes += first_key_bytes;
        inner.counted.filter_bytes += filter_bytes;
        inner.counted.dictionary_bytes += dictionary_bytes;
        inner.make_room(0);
        inner.noted();
    }

    /// A file was removed, or is no longer held open: its pages leave at once, and its first
    /// keys, its filter and its dictionary are counted no more.
    pub fn forget(&self, name: FileName) {
        let mut inner = hold(&self.inner);
        if let Some([first_key_bytes, filter_bytes, dictionary_bytes]) = inner.files.remove(&name) {
            inner.counted.first_key_bytes -= first_key_bytes;
            inner.counted.filter_bytes -= filter_bytes;
            inner.counted.dictionary_bytes -= dictionary_bytes;
        }
        let of_file: Vec<At> = inner
            .pages
            .keys()
            .filter(|at| at.0 == name)
            .copied()
            .collect();
        for at in of_file {
            inner.let_go_of(&at);
        }
        inner.good.remove(&name);
        inner.missing.remove(&name);
        inner.waking.retain(|waking| *waking != name);
    }

    /// The moment reads are read at from here on, as whoever drives the store tells it. It never goes back.
    pub fn reads_at(&self, at: u64) {
        let mut inner = hold(&self.inner);
        inner.clock = inner.clock.max(at);
    }

    /// The copy in the file `name` was read and its content hashed good: it is marked at the moment last told,
    /// and counts as missing no more.
    pub fn read_good(&self, name: FileName) {
        let mut inner = hold(&self.inner);
        inner.missing.remove(&name);
        let at = inner.clock;
        if at > inner.good.get(&name).copied().unwrap_or(0) {
            inner.good.insert(name, at);
            inner.good_waits = true;
        }
    }

    /// When the copy in the file `name` was last read good since the open; 0: not yet.
    pub fn last_read_good(&self, name: &FileName) -> u64 {
        hold(&self.inner).good.get(name).copied().unwrap_or(0)
    }

    /// True while a mark of a good read may be newer than the list's head holds: a batch is due.
    pub fn good_reads_wait(&self) -> bool {
        hold(&self.inner).good_waits
    }

    /// A head that holds every mark is in place.
    pub fn good_reads_written(&self) {
        hold(&self.inner).good_waits = false;
    }

    /// The copy in the file `name` did not open: it counts as missing until it is read good or written again.
    pub fn count_missing(&self, name: FileName) {
        hold(&self.inner).missing.insert(name);
    }

    /// True while the copy in the file `name` counts as missing.
    pub fn counts_missing(&self, name: &FileName) -> bool {
        hold(&self.inner).missing.contains(name)
    }

    /// A thing of the file `name`, packed as one unit, was opened from the disk: the unit wakes.
    pub fn opened_asleep(&self, name: FileName) {
        let mut inner = hold(&self.inner);
        if !inner.waking.contains(&name) {
            inner.waking.push(name);
        }
    }

    /// The files packed as one unit that are waking, in the order their first thing was opened.
    pub fn waking(&self) -> Vec<FileName> {
        hold(&self.inner).waking.clone()
    }

    /// The unit in the file `name` wakes no more: its pieces were read, or it is gone.
    pub fn woke(&self, name: &FileName) {
        hold(&self.inner).waking.retain(|waking| waking != name);
    }

    /// True when the cache holds the page `number` of the file `name` now. Counts as no use.
    pub fn holds(&self, name: FileName, number: u32) -> bool {
        hold(&self.inner).pages.contains_key(&(name, number))
    }

    /// The pages `numbers` of the file `name`, in the order asked: those held, and the others
    /// from `open`, which is handed the numbers the cache does not hold, all together, and gives
    /// their pages in that order. Each page given counts as used now.
    pub fn pages(
        &self,
        name: FileName,
        numbers: &[u32],
        open: impl FnOnce(&[u32]) -> Result<Vec<Page>, Unread>,
    ) -> Result<Vec<Arc<Page>>, Unread> {
        let mut found: Vec<Option<Arc<Page>>> = Vec::with_capacity(numbers.len());
        let mut missing: Vec<u32> = Vec::new();
        {
            let mut inner = hold(&self.inner);
            for number in numbers {
                let held = inner.used(&(name, *number));
                if held.is_none() && !missing.contains(number) {
                    missing.push(*number);
                }
                found.push(held);
            }
        }
        if missing.is_empty() {
            return Ok(found.into_iter().flatten().collect());
        }
        // The disk is read with the cache free: other readers go on meanwhile.
        let opened = open(&missing)?;
        if opened.len() != missing.len() {
            let why = format!(
                "{} pages were asked of a file and {} given",
                missing.len(),
                opened.len()
            );
            return Err(Unread::Damaged(why));
        }
        let mut inner = hold(&self.inner);
        let mut read: HashMap<u32, Arc<Page>> = HashMap::with_capacity(missing.len());
        for (number, page) in missing.iter().zip(opened) {
            read.insert(*number, inner.hold_page((name, *number), page));
        }
        let given = numbers
            .iter()
            .zip(found)
            .map(|(number, held)| held.or_else(|| read.get(number).cloned()));
        Ok(given.flatten().collect())
    }

    /// One page ([`Cache::pages`]).
    pub fn page(
        &self,
        name: FileName,
        number: u32,
        open: impl FnOnce() -> Result<Page, Unread>,
    ) -> Result<Arc<Page>, Unread> {
        let mut pages = self.pages(name, &[number], |_| open().map(|page| vec![page]))?;
        pages
            .pop()
            .ok_or_else(|| Unread::Damaged("a page asked of a file was not given".into()))
    }

    /// The page at hand for a pass over the whole vault, when the cache holds it: it is not
    /// counted as used, and a page the cache does not hold is not taken in for a pass.
    pub fn passing(&self, name: FileName, number: u32) -> Option<Arc<Page>> {
        hold(&self.inner)
            .pages
            .get(&(name, number))
            .map(|held| held.page.clone())
    }

    /// The disk is asked once for `pieces` packed pieces of bodies, together.
    pub fn bodies_asked(&self, pieces: usize) {
        let mut inner = hold(&self.inner);
        inner.counted.body_pieces_opened += pieces as u64;
        inner.counted.body_asks += 1;
    }

    /// What is held now and what was done, by part.
    pub fn counted(&self) -> Counted {
        hold(&self.inner).counted
    }
}
