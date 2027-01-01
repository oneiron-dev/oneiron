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
use super::file::{
    BodyAt, Entry, FileName, Held, Marks, Page, PageFile, Passed, Slot, TOGETHER, Unread,
};
use super::merge::Run;
use super::{Listed, PART_BODY, PART_INDEX};
use crate::BlobHash;
use crate::engine::hold;
use crate::files::StoreFiles;
use core_base::register::Name;
use core_secret::FileKey;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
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
struct UnreadLog {
    count: u64,
    last: Option<Unread>,
    last_damaged_at: u64,
    last_damaged: Option<Unread>,
}

#[derive(Default)]
pub(crate) struct Unreads(Mutex<UnreadLog>);

impl Unreads {
    pub fn so_far(&self) -> u64 {
        hold(&self.0).count
    }

    /// The read that could not be given after the count `mark`, prioritizing fatal
    /// [`Unread::Damaged`] over transient unread states in `(mark, count]`.
    pub fn since(&self, mark: u64) -> Option<Unread> {
        let seen = hold(&self.0);
        if seen.count <= mark {
            return None;
        }
        if seen.last_damaged_at > mark {
            return seen.last_damaged.clone();
        }
        seen.last.clone()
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
            seen.count += 1;
            if matches!(unread, Unread::Damaged(_)) {
                seen.last_damaged_at = seen.count;
                seen.last_damaged = Some(unread.clone());
            }
            seen.last = Some(unread.clone());
        }
        let mut first = hold(&self.first);
        if matches!(unread, Unread::Damaged(_)) && !matches!(*first, Some(Unread::Damaged(_))) {
            *first = Some(unread);
        } else {
            first.get_or_insert(unread);
        }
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
    /// True only when an erase immediately removed this file ([`Lying::remove_now`]),
    /// distinct from deferred [`Lying::doom`] during merges / text moves.
    removed_now: AtomicBool,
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
            removed_now: AtomicBool::new(false),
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

    /// True once no list names the file any more.
    #[allow(dead_code)]
    pub fn is_doomed(&self) -> bool {
        self.doomed.load(Ordering::SeqCst)
    }

    /// True once an erase took this file immediately via [`Lying::remove_now`].
    pub fn is_removed_now(&self) -> bool {
        self.removed_now.load(Ordering::SeqCst)
    }

    /// Removes the file now, every copy of it, and what the cache holds of them: what an erase does.
    pub fn remove_now(&self) -> std::io::Result<()> {
        self.doomed.store(true, Ordering::SeqCst);
        self.removed_now.store(true, Ordering::SeqCst);
        let copies = self.listed.files();
        for name in &copies {
            self.cache.forget(*name);
        }
        let mut removed = hold(&self.removed);
        if !*removed {
            for name in &copies {
                self.files.remove(&name.on_disk())?;
            }
            *removed = true;
        }
        Ok(())
    }
}

impl Drop for Lying {
    fn drop(&mut self) {
        let copies = self.listed.files();
        for name in &copies {
            self.cache.forget(*name);
        }
        if self.doomed.load(Ordering::SeqCst) {
            let mut removed = hold(&self.removed);
            // A file that cannot be removed now is removed by the next open: no list names it.
            let gone = |name: &FileName| self.files.remove(&name.on_disk()).is_ok();
            if !*removed && copies.iter().all(gone) {
                *removed = true;
            }
        }
    }
}

/// One file of the list, held open: every copy of it that opens.
pub(crate) struct Open {
    /// The first copy that opened. A file of rows has one copy.
    pub file: PageFile,
    /// The other copies that opened, in the order of the list: each holds the same entries, packed its own way.
    pub others: Vec<PageFile>,
    pub lying: Arc<Lying>,
}

impl Open {
    /// Opens the file the list names: its front, its head and its index are read, and no page. Of an entry of
    /// several copies each copy is opened; one that does not open COUNTS AS MISSING and is no reason to refuse
    /// while another opens, and never a reason to drop it from the list.
    pub fn open(
        files: &Arc<dyn StoreFiles>,
        key: &FileKey,
        cache: &Arc<Cache>,
        listed: Listed,
    ) -> Result<Arc<Open>, Unread> {
        let (mut opened, mut unopened, mut first) = (Vec::new(), Vec::new(), None);
        for name in listed.files() {
            match PageFile::open(files.as_ref(), key, name) {
                Ok(file) => opened.push(file),
                Err(unread) => {
                    unopened.push(name);
                    first.get_or_insert(unread);
                }
            }
        }
        let mut opened = opened.into_iter();
        let Some(file) = opened.next() else {
            let none = || Unread::Damaged("the list names a file with no copy".to_string());
            return Err(first.unwrap_or_else(none));
        };
        let others: Vec<PageFile> = opened.collect();
        for copy in std::iter::once(&file).chain(&others) {
            let (first_keys, filter) = copy.held_bytes();
            cache.hold_file(copy.name(), [first_keys, filter, copy.dictionary_bytes()]);
        }
        for name in unopened {
            cache.count_missing(name);
        }
        Ok(Arc::new(Open {
            file,
            others,
            lying: Arc::new(Lying::new(files, cache, listed)),
        }))
    }

    /// The copies that opened, in the order a read takes them: those that count as missing last.
    pub fn readers(&self, cache: &Cache) -> Vec<&PageFile> {
        let all = || std::iter::once(&self.file).chain(&self.others);
        if self.others.is_empty() {
            return vec![&self.file];
        }
        let good = all().filter(|copy| !cache.counts_missing(&copy.name()));
        let missing = all().filter(|copy| cache.counts_missing(&copy.name()));
        good.chain(missing).collect()
    }

    /// The copy a read takes first.
    pub fn reader(&self, cache: &Cache) -> &PageFile {
        let all = || std::iter::once(&self.file).chain(&self.others);
        all()
            .find(|copy| !cache.counts_missing(&copy.name()))
            .unwrap_or(&self.file)
    }

    /// True when every copy the list names opened and none counts as missing.
    pub fn every_copy_good(&self, cache: &Cache) -> bool {
        let names = self.lying.listed.files();
        names.len() == 1 + self.others.len() && names.iter().all(|name| !cache.counts_missing(name))
    }

    /// Asks the copies in turn, the good ones first, and gives the first answer. A copy that could not give its
    /// piece COUNTS AS MISSING from here on and the next one answers; with no copy left the first reason is given,
    /// so "could not be read" is a refusal at the read and never "not here". A file an erase took is gone whole.
    pub fn of_copies<T>(
        &self,
        cache: &Cache,
        mut ask: impl FnMut(&PageFile) -> Result<T, Unread>,
    ) -> Result<T, Unread> {
        let mut first = None;
        for copy in self.readers(cache) {
            match ask(copy) {
                Ok(given) => return Ok(given),
                Err(unread) => {
                    let missing = matches!(unread, Unread::Damaged(_) | Unread::Gone(_));
                    if !missing || self.lying.is_removed_now() {
                        return Err(unread);
                    }
                    cache.count_missing(copy.name());
                    first.get_or_insert(unread);
                }
            }
        }
        let none = || Unread::Damaged("a file of the list has no copy that opens".to_string());
        Err(first.unwrap_or_else(none))
    }

    /// What the file holds under `slot`, of the first copy that gives it ([`Open::of_copies`]).
    pub fn entry_of(
        &self,
        files: &dyn StoreFiles,
        key: &FileKey,
        cache: &Cache,
        slot: &Slot,
    ) -> Result<Option<Entry>, Unread> {
        self.of_copies(cache, |copy| super::entry_at(files, key, cache, copy, slot))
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

/// How many pages of bodies a pass has at hand at the most ([`PassBodies`]).
pub(crate) const PASS_BODY_PAGES: usize = TOGETHER;

/// The pages of bodies a pass over many rows has at hand: those it used last, gone with the pass.
/// A page a pass opens is held here and never by the cache, so a pass over a vault of any size
/// holds [`PASS_BODY_PAGES`] of them at the most and pushes nothing out that readers use.
#[derive(Default)]
pub(crate) struct PassBodies {
    /// The page used longest ago first.
    pages: VecDeque<((FileName, u32), Arc<Page>)>,
}

impl PassBodies {
    /// The page `number` of the file `name`, when the pass has it at hand: it counts as used now.
    fn page(&mut self, name: FileName, number: u32) -> Option<Arc<Page>> {
        let at = self
            .pages
            .iter()
            .position(|(at, _)| *at == (name, number))?;
        let used = self.pages.remove(at)?;
        let page = used.1.clone();
        self.pages.push_back(used);
        Some(page)
    }

    /// Takes in a page just opened; the one used longest ago goes where there is no room.
    fn hold(&mut self, name: FileName, number: u32, page: Arc<Page>) {
        if self.pages.len() >= PASS_BODY_PAGES {
            self.pages.pop_front();
        }
        self.pages.push_back(((name, number), page));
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
    /// The file of the words: read a page at a time like the files of rows, written again by each compaction that
    /// finds the words changed.
    pub words: Option<Arc<Open>>,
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
    fn body_pages(&self, copy: &PageFile, numbers: &[u32]) -> Result<Vec<Arc<Page>>, Unread> {
        self.cache.pages(copy.name(), numbers, |missing| {
            self.cache.bodies_asked(missing.len());
            copy.read_pages(self.files.as_ref(), &self.key, missing)
        })
    }

    /// The body of the row at `row` that left its page at the commit `seq`, as the newest file of bodies that has
    /// it holds it: of its FIRST GOOD COPY. A copy whose piece does not open counts as missing and the next one
    /// answers; the copy that answers was hashed, so it is marked read good at the moment last told. A body no
    /// copy gives with the length and the hash its row names is damage, a refusal at this read, never "no body".
    /// A thing opened from the disk out of a file packed as one unit wakes the unit ([`Stand::wake`]) where `wakes`
    /// says a reader opened it: a pass ([`Stand::body_in_a_pass`]) and the mover open bodies and wake nothing.
    pub fn body(&self, row: &Slot, seq: u64, at: &BodyAt, wakes: bool) -> Result<Vec<u8>, Unread> {
        self.body_in(&self.bodies, row, seq, at, wakes)
    }

    /// A mover that has already located a body can ask just its file, without probing other
    /// versions or opening pieces in sealed segments whose filters also matched the slot.
    pub fn body_in(
        &self,
        bodies: &[Arc<Open>],
        row: &Slot,
        seq: u64,
        at: &BodyAt,
        wakes: bool,
    ) -> Result<Vec<u8>, Unread> {
        self.body_by(bodies, row, seq, at, wakes, |_, copy, number| {
            let pages = self.body_pages(copy, &[number])?;
            Ok(pages.into_iter().next())
        })
    }

    /// [`Stand::body`] for a pass over many rows: the same copies are asked in the same order and
    /// judged the same way, but a page it opens is held by `pass` and never by the cache. The cache
    /// is looked at first, and no page of it comes or goes for a pass.
    pub fn body_in_a_pass(
        &self,
        pass: &mut PassBodies,
        row: &Slot,
        seq: u64,
        at: &BodyAt,
    ) -> Result<Vec<u8>, Unread> {
        self.body_by(&self.bodies, row, seq, at, false, |open, copy, number| {
            let name = copy.name();
            // An erase makes the cache forget its file at once; what `pass` holds of the file is
            // served no longer than that either, and the disk answers that it is gone.
            if !open.lying.is_removed_now() {
                let at_hand = pass.page(name, number);
                if let Some(page) = at_hand.or_else(|| self.cache.peek(name, number)) {
                    return Ok(Some(page));
                }
            }
            self.cache.bodies_asked(1);
            let page = Arc::new(copy.read_page(self.files.as_ref(), &self.key, number)?);
            pass.hold(name, number, page.clone());
            Ok(Some(page))
        })
    }

    /// How a body is found, whoever asks ([`Stand::body`]): the copies in their order, the page of
    /// each that may hold it as `page_of` gives it, and what is judged of what that page holds.
    fn body_by(
        &self,
        bodies: &[Arc<Open>],
        row: &Slot,
        seq: u64,
        at: &BodyAt,
        wakes: bool,
        mut page_of: impl FnMut(&Open, &PageFile, u32) -> Result<Option<Arc<Page>>, Unread>,
    ) -> Result<Vec<u8>, Unread> {
        let slot = body_slot(row);
        let marks = Marks::new();
        let mut unread = None;
        for open in bodies {
            for copy in open.readers(&self.cache) {
                let Some(number) = copy.page_of_marked(&slot, &marks) else {
                    continue;
                };
                let asleep =
                    wakes && open.lying.listed.one_unit() && !self.cache.holds(copy.name(), number);
                let page = match page_of(open, copy, number) {
                    Ok(page) => page,
                    Err(why) => {
                        let missing = matches!(why, Unread::Damaged(_) | Unread::Gone(_));
                        if !missing || open.lying.is_removed_now() {
                            return Err(why);
                        }
                        self.cache.count_missing(copy.name());
                        // A file that is gone says more than a piece that does not open: the moment went.
                        if unread.is_none() || matches!(why, Unread::Gone(_)) {
                            unread = Some(why);
                        }
                        continue;
                    }
                };
                let Some(entry) = page.as_ref().and_then(|page| page.get(&slot)) else {
                    continue;
                };
                if let Held::Bytes(bytes) = &entry.held
                    && entry.seq == seq
                    && bytes.len() as u64 == at.bytes
                    && BlobHash::of(bytes).0 == at.hash
                {
                    self.cache.read_good(copy.name());
                    if asleep {
                        self.cache.opened_asleep(copy.name());
                    }
                    return Ok(bytes.clone());
                }
            }
        }
        let why = "the body of a row left its page, and no file of bodies the list names \
                   holds it as the row names it";
        Err(unread.unwrap_or_else(|| Unread::Damaged(why.to_string())))
    }

    /// The page a read of the body of the row at `row` asks for first, told by the first keys and
    /// the filters alone: of the newest file of bodies that may hold it, in the copy read first.
    pub fn body_page_of(&self, row: &Slot) -> Option<(&PageFile, u32)> {
        let slot = body_slot(row);
        let marks = Marks::new();
        self.bodies
            .iter()
            .flat_map(|open| open.readers(&self.cache))
            .find_map(|copy| Some((copy, copy.page_of_marked(&slot, &marks)?)))
    }

    /// A pass is about to take the bodies of the rows at `slots`: the pages that hold them, but for
    /// those at hand in `pass` or in the cache, are asked of the disk together, [`PASS_BODY_PAGES`]
    /// at a time, and held by `pass`. A help and no answer: it ends at the first ask that fails, and
    /// the read of each body ([`Stand::body_in_a_pass`]) goes to the next copy or says why none is
    /// given.
    pub fn prefetch_bodies_in_a_pass(&self, pass: &mut PassBodies, slots: &[Slot]) {
        let mut missing: BTreeMap<FileName, (&PageFile, BTreeSet<u32>)> = BTreeMap::new();
        for (copy, number) in slots.iter().filter_map(|row| self.body_page_of(row)) {
            let name = copy.name();
            if pass.page(name, number).is_none() && self.cache.peek(name, number).is_none() {
                let (_, numbers) = missing.entry(name).or_insert((copy, BTreeSet::new()));
                numbers.insert(number);
            }
        }
        for (name, (copy, numbers)) in missing {
            let numbers: Vec<u32> = numbers.into_iter().collect();
            for together in numbers.chunks(PASS_BODY_PAGES) {
                self.cache.bodies_asked(together.len());
                let Ok(read) = copy.read_pages(self.files.as_ref(), &self.key, together) else {
                    return;
                };
                for (number, page) in together.iter().zip(read) {
                    pass.hold(name, *number, Arc::new(page));
                }
            }
        }
    }

    /// THE WHOLE UNIT WAKES: of every file packed as one unit of which a thing was opened from the disk since the
    /// last wake, the pieces the cache does not hold are read, [`TOGETHER`] at a time, so the next thing opened of
    /// it asks the disk for nothing. The first thing came at once, with its one piece; this follows it, when
    /// whoever drives the store has the time. Under a number too small to hold a piece the unit stays asleep.
    /// Gives how many pieces were read. It changes no answer.
    pub fn wake(&self) -> Result<u64, Unread> {
        let mut read = 0;
        for name in self.cache.waking() {
            self.cache.woke(&name);
            let copies = self
                .bodies
                .iter()
                .flat_map(|open| open.readers(&self.cache));
            let Some(copy) = copies.into_iter().find(|copy| copy.name() == name) else {
                continue;
            };
            let numbers: Vec<u32> = (0..copy.pages())
                .filter(|number| !self.cache.holds(name, *number))
                .collect();
            for together in numbers.chunks(TOGETHER) {
                self.body_pages(copy, together)?;
                read += together.len() as u64;
                if !together
                    .iter()
                    .any(|number| self.cache.holds(name, *number))
                {
                    break;
                }
            }
        }
        Ok(read)
    }

    /// An entry of a row as a reader takes it: with its body, also where that left its page.
    pub fn whole(&self, slot: &Slot, entry: Entry) -> Result<Entry, Unread> {
        self.whole_by(slot, entry, |seq, at| self.body(slot, seq, at, true))
    }

    /// [`Stand::whole_in_a_pass_with`] for one row alone: the page it opens is let go with the answer.
    #[allow(dead_code)]
    pub fn whole_in_a_pass(&self, slot: &Slot, entry: Entry) -> Result<Entry, Unread> {
        self.whole_in_a_pass_with(&mut PassBodies::default(), slot, entry)
    }

    /// [`Stand::whole`] for a pass over many rows: a body that left its page comes by way of `pass`
    /// ([`Stand::body_in_a_pass`]), and wakes no unit.
    pub fn whole_in_a_pass_with(
        &self,
        pass: &mut PassBodies,
        slot: &Slot,
        entry: Entry,
    ) -> Result<Entry, Unread> {
        self.whole_by(slot, entry, |seq, at| {
            self.body_in_a_pass(pass, slot, seq, at)
        })
    }

    fn whole_by(
        &self,
        slot: &Slot,
        entry: Entry,
        body: impl FnOnce(u64, &BodyAt) -> Result<Vec<u8>, Unread>,
    ) -> Result<Entry, Unread> {
        if !entry.held.is_left(slot) {
            return Ok(entry);
        }
        let Some((mut row, at)) = entry.held.left(slot) else {
            let why = "the slot of a row holds bytes that are no row whose body left its page";
            return Err(Unread::Damaged(why.to_string()));
        };
        row.body = body(entry.seq, &at)?;
        Ok(Entry {
            seq: entry.seq,
            held: Held::Row(row),
        })
    }

    /// The file of bodies that holds the body of the row at `row`: the newest that has it.
    pub fn body_file(&self, row: &Slot) -> Result<Option<&Arc<Open>>, Unread> {
        let slot = body_slot(row);
        let may = |open: &&Arc<Open>| open.reader(&self.cache).page_of(&slot).is_some();
        let may: Vec<&Arc<Open>> = self.bodies.iter().filter(may).collect();
        if let [one] = may[..] {
            // By the first keys and the filters alone: no piece is opened to say how a body is kept.
            return Ok(Some(one));
        }
        for open in may {
            let held = open.entry_of(self.files.as_ref(), &self.key, &self.cache, &slot)?;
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
            let copy = open.reader(&self.cache);
            let wanted: Vec<Option<u32>> = away.iter().map(|slot| copy.page_of(slot)).collect();
            let mut numbers: Vec<u32> = wanted.iter().flatten().copied().collect();
            numbers.sort_unstable();
            numbers.dedup();
            // Things about to be opened from the disk out of a unit asleep: the unit wakes.
            let asleep = |number: &u32| !self.cache.holds(copy.name(), *number);
            if open.lying.listed.one_unit() && numbers.iter().any(asleep) {
                self.cache.opened_asleep(copy.name());
            }
            for together in numbers.chunks(TOGETHER) {
                self.body_pages(copy, together)?;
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
        let marks = Marks::new();
        for open in self.of(slot.part) {
            let held = super::entry_at_marked(
                self.files.as_ref(),
                &self.key,
                &self.cache,
                &open.file,
                slot,
                &marks,
            )?;
            if held.is_some() {
                return Ok(held);
            }
        }
        Ok(None)
    }

    /// False when no file can hold `slot`: answered by the first keys and the filters, with no read.
    pub fn may_hold(&self, slot: &Slot) -> bool {
        let marks = Marks::new();
        self.of(slot.part)
            .iter()
            .any(|open| open.file.page_of_marked(slot, &marks).is_some())
    }

    /// Whether any file could hold a slot of the table, without reading a page.
    pub fn may_hold_table(&self, part: u8, table: &Name) -> bool {
        self.of(part)
            .iter()
            .any(|open| open.file.may_hold_table(part, table))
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

    /// One run a file of `part`, newest first, of the entries under `table` alone, for a pass that
    /// takes them all: it reads ahead beside the cache, and no page that can hold none of them
    /// ([`PageFile::ahead_table`]).
    pub fn runs_table<'a>(&'a self, part: u8, table: &Name) -> Vec<Run<'a>> {
        let files = self.files.as_ref();
        let run = |open: &'a Arc<Open>| -> Run<'a> {
            Box::new(open.file.ahead_table(files, &self.key, part, table))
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
