//! What the journal engine keeps in files of pages (row `a-vault-is-larger-than-its-memory`): the
//! head of a journal that names a list of them, the compaction that writes one new file with
//! what changed since the last (and may take a few of the newest files along into it), the file
//! of the words, and the rewrite of files for an erase. And the large files the list names (format 9, piece A1 of
//! `a-program-names-the-tier-of-a-thing`): the one way to move one, a read of its first good copy, and its removal.

use super::{
    Frame, JOURNAL_FILE, JOURNAL_TMP, JournalEngine, NOT_THE_KEY, damaged, frame_at, frame_of,
};
use crate::engine::{CompactionStep, LogHead, hold};
use crate::files::{BLOB_FOLDER, io};
use crate::kinds::KindDecl;
use crate::pages::cache::Memory;
use crate::pages::file::BodyAt;
use crate::pages::file::{
    Entry, FILE_PREFIX, FileName, Held, Packing, Slot, Unread, Written as FileWritten,
    put_in_place, write_run,
};
use crate::pages::merge::{Merge, Run};
use crate::pages::packing::TextsMoved;
use crate::pages::packing::{
    CopyKept, CopyPacking, CopyPair, CopyPlace, LargeKept, LargeListCopy, LargeListEntry,
    LargeMoved, read_pieces, write_pieces,
};
use crate::pages::stand::body_slot;
use crate::pages::stand::{Lying, Open, Stand};
use crate::pages::{CopyAt, LargeListed};
use crate::pages::{List, Listed, PART_FEED, PART_INDEX, PART_ROWS, entry_at};
use crate::state::over::Written;
use crate::state::over::row_slot;
use crate::state::{Cursor, State};
use crate::word_rows::{WORDS_PIECE_BYTES, Words};
use crate::words;
use crate::{BlobHash, RowKey};
use core_base::register::{Name, Refusal};
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, Weak};

/// What the head of a journal of format 9 begins with: its list names the packing, the place and the last good
/// read of every copy, and the large files kept in pieces.
const LIST_HEAD_TEXT: &[u8] = b"core-store lists head 9";
/// What the head of a journal of format 8 begins with ([`of_format_8`]).
const LIST_HEAD_TEXT_8: &[u8] = b"core-store list head";
/// A correctly packed cold segment whose uncompressed `plain_bytes()` or on-disk `bytes`
/// (all copies together) reaches this threshold is sealed: appends leave its files and
/// body pages alone.
pub const COLD_UNIT_SEGMENT_SEAL_BYTES: u64 = 8 * 1024 * 1024;
/// Maximum uncompressed body bytes in a new cold segment. A single larger body gets
/// a segment of its own; bodies are never split between files.
pub const COLD_UNIT_SEGMENT_MAX_BYTES: u64 = 16 * 1024 * 1024;
/// A compaction takes files along only where the list names at least this many.
const FEW: usize = 4;
/// The fewest bytes the newest changes count as, when files are weighed against them.
const SMALLEST: u64 = 64 * 1024;
/// Room kept back for what an erase needs beside its compaction: its delete, the Gate's sweep
/// commits before compaction, waiting read receipts, and the page files' fronts, heads, indexes
/// and fresh journal heads.
const SLACK: u64 = 256 * 1024;

/// A file of pages replaced by an ordinary compaction while a snapshot still stands on it.
#[derive(Clone)]
pub(super) struct Doomed {
    /// The file of each of its copies.
    names: Vec<FileName>,
    bytes: u64,
    lying: Weak<Lying>,
    removed: Arc<Mutex<bool>>,
}
/// The room of a store that is given none: the disk's own end.
pub(super) const FREE: u64 = u64::MAX;

/// The head of a journal of format 8, sealed as piece 0: the list of files the journal
/// follows, and what of the moment they hold stays in memory and lies in no file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ListHead {
    /// How many heads this store has had before this one: each switch counts one up.
    pub generation: u64,
    pub first_record: u64,
    /// The last commit the files hold.
    pub seq: u64,
    pub pruned_through: u64,
    pub cursors: Vec<(Vec<u8>, Cursor)>,
    /// The table of kinds, in its stored form; `None` before any was handed in.
    pub kinds: Option<Vec<u8>>,
    /// The files that hold rows and what is kept beside them, newest first.
    pub rows: List,
    /// The files made from rows, newest first.
    pub made: List,
    /// The file of the words.
    pub words: Option<Listed>,
    /// The large files kept as entries of the list, in the order of their hashes: each with its copies, in pieces.
    /// A large file none of them names lies as it was staged (`blobs/`, sealed whole).
    pub large: Vec<LargeListed>,
    /// The indexes whose entries the files made from rows hold whole, each with its table.
    pub indexes: Vec<(String, String)>,
    /// True while a file of the list may hold a version of a slot that a newer file has again or
    /// marks as gone: false for a list of one file each, and after every file was written again.
    pub superseded: bool,
}

impl ListHead {
    pub fn plain(&self) -> Vec<u8> {
        let mut out = LIST_HEAD_TEXT.to_vec();
        out.extend(postcard::to_allocvec(self).expect("a list head encodes"));
        out
    }

    /// Reads a head: one of format 9, or one of format 8, which names no large file and one copy of each file.
    pub fn read(plain: &[u8]) -> Option<ListHead> {
        let head: ListHead = match plain.strip_prefix(LIST_HEAD_TEXT) {
            Some(rest) => postcard::from_bytes(rest).ok()?,
            None => {
                let rest = plain.strip_prefix(LIST_HEAD_TEXT_8)?;
                postcard::from_bytes::<of_format_8::ListHead>(rest)
                    .ok()?
                    .now()
            }
        };
        (head.first_record >= 1).then_some(head)
    }

    /// True when the head names the file `name`.
    pub fn names(&self, name: &FileName) -> bool {
        let words = self.words.as_ref().is_some_and(|words| words.name == *name);
        let large = self.large.iter().any(|large| large.names(name));
        words || large || self.rows.names(name) || self.made.names(name)
    }

    /// The table of kinds it holds.
    pub fn kinds(&self) -> Result<Option<Vec<KindDecl>>, Refusal> {
        let Some(stored) = &self.kinds else {
            return Ok(None);
        };
        let unread = |_| {
            Refusal::new(
                words::DAMAGED,
                "the head of the journal holds a table of kinds that cannot be read",
            )
        };
        core_rows::form::decode(stored).map(Some).map_err(unread)
    }
}

/// The head of a journal of format 8 as a build of format 9 reads it, with no conversion by hand: its list said of
/// a copy only that it lies here, and named no large file. The next head this build writes is of format 9.
mod of_format_8 {
    use crate::pages::file::FileName;
    use crate::pages::{CopyAt, List};
    use crate::state::Cursor;
    use serde::Deserialize;

    #[derive(Deserialize)]
    enum Site {
        Here,
    }

    #[derive(Deserialize)]
    struct CopyHere {
        _site: Site,
    }

    #[derive(Deserialize)]
    struct Listed {
        name: FileName,
        made_from_rows: bool,
        bytes: u64,
        entries: u64,
        oldest: u64,
        newest: u64,
        _copies: Vec<CopyHere>,
    }

    #[derive(Deserialize)]
    struct Files {
        files: Vec<Listed>,
    }

    #[derive(Deserialize)]
    pub(super) struct ListHead {
        generation: u64,
        first_record: u64,
        seq: u64,
        pruned_through: u64,
        cursors: Vec<(Vec<u8>, Cursor)>,
        kinds: Option<Vec<u8>>,
        rows: Files,
        made: Files,
        words: Option<Listed>,
        indexes: Vec<(String, String)>,
        superseded: bool,
    }

    impl Listed {
        fn now(self) -> crate::pages::Listed {
            crate::pages::Listed {
                name: self.name,
                made_from_rows: self.made_from_rows,
                bytes: self.bytes,
                entries: self.entries,
                oldest: self.oldest,
                newest: self.newest,
                copies: vec![CopyAt::of_pages(self.name, self.bytes)],
            }
        }
    }

    impl ListHead {
        pub(super) fn now(self) -> super::ListHead {
            let list = |files: Files| List::of(files.files.into_iter().map(Listed::now));
            super::ListHead {
                generation: self.generation,
                first_record: self.first_record,
                seq: self.seq,
                pruned_through: self.pruned_through,
                cursors: self.cursors,
                kinds: self.kinds,
                rows: list(self.rows),
                made: list(self.made),
                words: self.words.map(Listed::now),
                large: Vec::new(),
                indexes: self.indexes,
                superseded: self.superseded,
            }
        }
    }
}

/// What the head of a journal names: one image of the whole state (a folder of before format
/// 8, or a store never compacted), or a list of files of pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Head {
    Image(LogHead),
    List(Box<ListHead>),
}

impl Head {
    /// Reads a head opened with the key, by what the head itself says. `None` when it is none.
    pub fn read(plain: &[u8]) -> Option<Head> {
        match ListHead::read(plain) {
            Some(list) => Some(Head::List(Box::new(list))),
            None => LogHead::read(plain).map(Head::Image),
        }
    }

    pub fn generation(&self) -> u64 {
        match self {
            Head::Image(head) => head.generation,
            Head::List(head) => head.generation,
        }
    }

    pub fn first_record(&self) -> u64 {
        match self {
            Head::Image(head) => head.first_record,
            Head::List(head) => head.first_record,
        }
    }

    /// True when the head names the file that lies in the folder as `on_disk`, or when that
    /// file is none of pages.
    pub fn names_pages(&self, on_disk: &str) -> bool {
        if !on_disk.starts_with(FILE_PREFIX) {
            return true;
        }
        match (self, FileName::of_file(on_disk)) {
            (Head::List(head), Some(name)) => head.names(&name),
            _ => false,
        }
    }
}

/// What of a moment stays in memory and lies in no file: the head of the journal holds it.
pub(crate) struct HeadFacts {
    pub seq: u64,
    pub pruned_through: u64,
    pub cursors: Vec<(Vec<u8>, Cursor)>,
    pub kinds: Option<Vec<KindDecl>>,
    pub indexes: Vec<(Name, Name)>,
}

impl HeadFacts {
    pub fn of(state: &State) -> HeadFacts {
        HeadFacts {
            seq: state.seq,
            pruned_through: state.pruned_through,
            cursors: state
                .cursors
                .iter()
                .map(|(reader, cursor)| (reader.clone(), *cursor))
                .collect(),
            kinds: state
                .kinds
                .as_ref()
                .map(|kinds| kinds.values().cloned().collect()),
            indexes: state
                .indexes
                .iter()
                .map(|index| (index.name.clone(), index.table.clone()))
                .collect(),
        }
    }
}

/// One compaction: the newest changes of a moment, to be written as one new file.
pub(crate) struct Flush<'a> {
    pub written: &'a Written,
    pub words: &'a Words,
    /// The files the moment stands on.
    pub stand: &'a Arc<Stand>,
    pub facts: HeadFacts,
    pub first_record: u64,
    /// Names drawn for the files this compaction may write: three.
    pub names: [FileName; 3],
    /// True beside the writer: the records appended since the compaction began follow the new
    /// head, and no step is a crash point.
    pub beside: bool,
    /// True for an erase: a file the new list no longer names goes at once, whoever reads it.
    pub at_once: bool,
    /// True when every file of the list is taken along: the new list names one file of each
    /// sort, which holds one version of each slot and no mark of one gone.
    pub all: bool,
}

/// The files a compaction wrote, before the journal names them.
pub(super) struct Wrote {
    rows_new: Option<FileWritten>,
    made_new: Option<FileWritten>,
    words_new: Option<FileWritten>,
    /// True when the words are what their file says already: it stays in the list, and none was written.
    words_stay: bool,
    rows_taken: usize,
    made_taken: usize,
    /// True when the new file of rows holds a row, or a mark of one gone, whose older body lies in a file of bodies.
    bodies_shadowed: bool,
}

/// One move of texts ([`crate::engine::Engine::move_texts`]), on a store whose newest changes are all in its
/// files: the bodies of the rows at `keys` are from here on kept as `pair` says.
pub(crate) struct MoveTexts<'a> {
    pub keys: &'a [RowKey],
    /// The pairs of the tier, one copy each, in the order a read takes them; none: each body goes back into the
    /// page of its row. Where the first packs as ONE UNIT, the bodies at `keys` form one cold unit.
    pub pairs: &'a [CopyPair],
    /// Threshold for leaving a settled segment in place once either its uncompressed
    /// `plain_bytes()` or on-disk `bytes` reaches it.
    pub seal_bytes: u64,
    /// Plain body byte budget per new segment of a cold unit.
    pub max_segment_bytes: u64,
    /// The moment of the move as the mover's clock says it: when the new file of bodies was read back good.
    pub at: u64,
    pub stand: &'a Arc<Stand>,
    pub facts: HeadFacts,
    pub first_record: u64,
    /// Draws the name of each file the move writes.
    pub names: &'a mut dyn FnMut() -> Result<FileName, Refusal>,
}

impl MoveTexts<'_> {
    /// Find the file to take this version from, and whether it is a settled tail. A filter can
    /// give a false positive, so check every possible moving source before concluding that the
    /// body is in a sealed file. No page of such a file is needed, even for this lookup.
    fn moving_from(
        &self,
        body: &Slot,
        seq: u64,
        told: &[CopyPacking],
        unit: bool,
    ) -> Result<Option<(usize, bool)>, Unread> {
        let old = self.stand;
        let mut sealed = false;
        for (from, lies) in old.bodies.iter().enumerate() {
            let listed = &lies.lying.listed;
            if seq < listed.oldest || seq > listed.newest || lies.file.page_of(body).is_none() {
                continue;
            }
            let so_already = || {
                !told.is_empty()
                    && listed.packings_of_bodies() == told
                    && lies.every_copy_good(&old.cache)
            };
            let segment_bytes = || listed.bytes.max(lies.file.plain_bytes());
            if unit && segment_bytes() >= self.seal_bytes && so_already() {
                sealed = true;
                continue;
            }
            let held = lies.entry_of(old.files.as_ref(), &old.key, &old.cache, body)?;
            if held.is_some_and(|entry| entry.seq == seq) {
                let settled = so_already();
                if settled && !unit {
                    return Ok(None);
                }
                return Ok(Some((from, settled)));
            }
        }
        if sealed {
            return Ok(None);
        }
        let why = "a row names a body that left its page, and no file of bodies holds it";
        Err(Unread::Damaged(why.to_string()))
    }
}

/// Pack whole bodies in slot order. Non-unit moves use an unlimited budget.
fn body_segments(bodies: BTreeMap<Slot, (u64, Vec<u8>)>, limit: u64) -> Vec<Vec<(Slot, Entry)>> {
    let mut segments = Vec::new();
    let mut segment = Vec::new();
    let mut used = 0;
    for (slot, (seq, bytes)) in bodies {
        let len = bytes.len() as u64;
        if !segment.is_empty() && used + len > limit {
            segments.push(std::mem::take(&mut segment));
            used = 0;
        }
        used += len;
        let held = Held::Bytes(bytes);
        segment.push((slot, Entry { seq, held }));
    }
    if !segment.is_empty() {
        segments.push(segment);
    }
    segments
}

/// True when `segments` keeps every file in `out_of` whole with the exact same slot partition.
fn same_segment_partition(
    bodies: &[Arc<Open>],
    out_of: &BTreeMap<usize, BTreeSet<Slot>>,
    segments: &[Vec<(Slot, Entry)>],
) -> bool {
    if out_of.is_empty() || segments.len() != out_of.len() {
        return false;
    }
    let whole_files = out_of
        .iter()
        .all(|(&at, leaving)| bodies[at].lying.listed.entries == leaving.len() as u64);
    if !whole_files {
        return false;
    }
    let existing: BTreeSet<&BTreeSet<Slot>> = out_of.values().collect();
    let planned: BTreeSet<BTreeSet<Slot>> = segments
        .iter()
        .map(|segment| segment.iter().map(|(slot, _)| slot.clone()).collect())
        .collect();
    existing.len() == planned.len() && planned.iter().all(|slots| existing.contains(slots))
}

/// What a compaction left.
pub(crate) struct Flushed {
    pub stand: Arc<Stand>,
    /// The bytes of the files it wrote.
    pub bytes: u64,
    /// The files it took along into the one it wrote.
    pub merged: u64,
}

/// What an erase looks for: a file that holds any of it is written again.
pub(crate) enum Old<'a> {
    /// An older version of a slot changed after this commit, or a mark "gone" made after it that
    /// hides nothing any more.
    Since(u64),
    /// An older version of a row of one of these tables.
    RowsOf(&'a [Name]),
}

/// One erase, on a store whose newest changes are all in its files: every file that holds what
/// `old` names is written again without any older version.
pub(crate) struct Erase<'a> {
    pub old: Old<'a>,
    pub stand: &'a Arc<Stand>,
    pub facts: HeadFacts,
    pub first_record: u64,
    /// Draws the name of each file written again.
    pub names: &'a mut dyn FnMut() -> Result<FileName, Refusal>,
    /// Publishes each switched list to the store's moment as soon as the journal names it, so a
    /// failure on a later file never leaves the store standing on a list naming a removed file.
    pub publish: &'a mut dyn FnMut(Arc<Stand>),
}

/// One move of a large file ([`crate::engine::Engine::move_large`]): it is to be kept as `pairs`, one copy each.
pub(crate) struct MoveLarge<'a> {
    pub hash: &'a BlobHash,
    pub pairs: &'a [CopyPair],
    /// The moment of the move as the mover's clock says it: when each new copy was read back good.
    pub at: u64,
    /// Draws the name of the file of each copy in the folder.
    pub names: &'a mut dyn FnMut() -> Result<FileName, Refusal>,
}

/// What an erase left.
pub(crate) struct Erased {
    pub stand: Arc<Stand>,
    /// The bytes of the files it wrote.
    pub bytes: u64,
    /// How many files it wrote again.
    pub files: u64,
}

/// How many of the newest files a compaction takes along: none while the list is short; then
/// each next file that is no more than four times what is gathered so far. A file stays alone
/// only while it outweighs everything newer, so the list stays short however large the vault.
fn taken_along(listed: &[Arc<Open>], newest_bytes: u64) -> usize {
    if listed.len() < FEW {
        return 0;
    }
    let mut gathered = newest_bytes.max(SMALLEST);
    let mut taken = 0;
    while taken < listed.len() && listed[taken].lying.listed.bytes <= 4 * gathered {
        gathered += listed[taken].lying.listed.bytes;
        taken += 1;
    }
    taken
}

fn refused(unread: Unread) -> Refusal {
    unread.to_a_writer()
}

/// What a store takes at its place, in bytes.
struct Takes {
    /// The journal's records and every file its head names.
    all: u64,
    log: u64,
    /// The file of the words: each compaction writes it whole.
    words: u64,
    /// The largest file of pages: an erase may write it again beside itself.
    largest: u64,
}

impl JournalEngine {
    /// The number of memory, as the Setting gives it.
    pub(super) fn hold_under(&self, memory: Memory) {
        self.cache.set_memory(memory);
    }

    /// Records `lying` as doomed beside the head so `old_carriers` names it and an erase removes
    /// it at once while any snapshot still stands on it.
    fn doom_file(&self, lying: &Arc<Lying>) {
        lying.doom();
        let entry = Doomed {
            names: lying.listed.files(),
            bytes: lying.listed.bytes,
            lying: Arc::downgrade(lying),
            removed: lying.removed_handle(),
        };
        let mut doomed = hold(&self.doomed);
        doomed.retain(|item| !*hold(&item.removed));
        doomed.push(entry);
    }

    /// How many doomed files are still in the folder (held by a snapshot or awaiting removal).
    pub(super) fn live_doomed_count(&self) -> u64 {
        let mut doomed = hold(&self.doomed);
        doomed.retain(|item| !*hold(&item.removed));
        doomed.len() as u64
    }

    /// Bytes of doomed files still in the folder.
    fn live_doomed_bytes(&self) -> u64 {
        let mut doomed = hold(&self.doomed);
        doomed.retain(|item| !*hold(&item.removed));
        doomed.iter().map(|item| item.bytes).sum()
    }

    /// Removes every doomed file still in the folder at once: what an erase and a scrub call so no
    /// old file held by a snapshot remains in the folder.
    fn remove_doomed(&self) -> Result<(), Refusal> {
        let pending: Vec<Doomed> = {
            let mut doomed = hold(&self.doomed);
            doomed.retain(|item| !*hold(&item.removed));
            doomed.clone()
        };
        for item in &pending {
            if let Some(lying) = item.lying.upgrade() {
                self.wrote("remove a doomed file of pages", lying.remove_now())?;
            } else {
                let mut removed = hold(&item.removed);
                if !*removed {
                    for name in &item.names {
                        self.cache.forget(*name);
                        self.wrote(
                            "remove a doomed file of pages",
                            self.files.remove(&name.on_disk()),
                        )?;
                    }
                    *removed = true;
                }
            }
        }
        hold(&self.doomed).retain(|item| !*hold(&item.removed));
        Ok(())
    }

    fn takes(&self) -> Takes {
        let doomed = self.live_doomed_bytes();
        let log = self.log_bytes.load(Ordering::SeqCst);
        let Head::List(list) = &*hold(&self.head) else {
            return Takes {
                all: log + doomed,
                log,
                words: 0,
                largest: 0,
            };
        };
        let words = list.words.as_ref().map_or(0, |words| words.bytes);
        let files = list.rows.files().iter().chain(list.made.files());
        let largest = files.map(|file| file.bytes).max().unwrap_or(0);
        Takes {
            all: log + list.rows.bytes() + list.made.bytes() + words + doomed,
            log,
            words,
            largest,
        }
    }

    /// The room an erase needs and no ordinary write may take: its compaction writes the
    /// journal's records as a file and the file of the words again, and it writes files again
    /// one at a time, each beside the file it is written from.
    fn kept_back(takes: &Takes) -> u64 {
        takes.log + takes.words + takes.largest + SLACK
    }

    /// Refuses a record of `asked` bytes that would pass the room the store may take at its
    /// place (the Setting `store.room_bytes`), with nothing written. A record counts twice: in
    /// the journal, and in the room kept back for the file an erase writes it into.
    pub(super) fn room_for_a_record(&self, asked: u64) -> Result<(), Refusal> {
        let room = self.room.load(Ordering::SeqCst);
        if room == FREE {
            return Ok(());
        }
        let takes = self.takes();
        let free = room.saturating_sub(takes.all + Self::kept_back(&takes)) / 2;
        if asked <= free {
            return Ok(());
        }
        let place = match self.files.folder() {
            Some(folder) => folder.display().to_string(),
            None => "the store's folder".to_string(),
        };
        let why = format!("no room at {place}: {asked} bytes asked, {free} bytes free");
        Err(Refusal::new(words::NO_ROOM, why))
    }

    /// False when writing files of `bytes` together into one, with the journal's records, would
    /// pass the room, or leave less than an erase needs after it: the merge does not begin.
    fn room_for_a_merge(&self, bytes: u64) -> bool {
        let room = self.room.load(Ordering::SeqCst);
        let takes = self.takes();
        let written = takes
            .log
            .saturating_add(bytes)
            .saturating_add(takes.words)
            .saturating_add(takes.log);
        room == FREE || takes.all.saturating_add(written).saturating_add(SLACK) <= room
    }

    /// True when a file of `below`, newest first, holds `slot` as more than "gone".
    fn held_below(&self, below: &[Arc<Open>], slot: &Slot) -> Result<bool, Unread> {
        for open in below {
            let held = entry_at(
                self.files.as_ref(),
                &self.key,
                &self.cache,
                &open.file,
                slot,
            )?;
            if let Some(entry) = held {
                return Ok(entry.held != Held::Gone);
            }
        }
        Ok(false)
    }

    /// True when a file of `bodies` holds a body of the row at `slot`: one that left its page.
    fn body_held(&self, bodies: &[Arc<Open>], slot: &Slot) -> Result<bool, Unread> {
        if slot.part != PART_ROWS || bodies.is_empty() {
            return Ok(false);
        }
        let body = body_slot(slot);
        let files = self.files.as_ref();
        for open in bodies {
            let held = open.entry_of(files, &self.key, &self.cache, &body)?;
            if held.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Writes `newest` and the files of `listed` it takes along as ONE new file, whole under
    /// its temporary name: of each slot the newest entry, no entry "gone" that hides nothing
    /// below any more, and nothing of the feed at or before `pruned`. Gives the file (none,
    /// when nothing was left to hold) and how many files went into it.
    fn write_one<'a>(
        &'a self,
        listed: &'a [Arc<Open>],
        newest: Box<dyn Iterator<Item = (Slot, Entry)> + 'a>,
        name: FileName,
        made_from_rows: bool,
        (pruned, all, already_along): (u64, bool, u64),
        (bodies, shadowed): (&'a [Arc<Open>], &'a Cell<bool>),
    ) -> Result<(Option<FileWritten>, usize), Refusal> {
        let mut taken = match all {
            true => listed.len(),
            false => taken_along(listed, self.log_bytes.load(Ordering::SeqCst)),
        };
        let along: u64 = listed[..taken]
            .iter()
            .map(|open| open.lying.listed.bytes)
            .sum();
        if !all && taken > 0 && !self.room_for_a_merge(already_along.saturating_add(along)) {
            taken = 0;
        }
        let files = self.files.as_ref();
        let mut runs: Vec<Run<'a>> = vec![Box::new(newest.map(Ok))];
        for open in &listed[..taken] {
            runs.push(Box::new(open.file.ahead(files, &self.key, None)));
        }
        let below = &listed[taken..];
        let mut entries = Merge::new(runs, true).filter_map(|next| {
            let (slot, entry) = match next {
                Ok(given) => given,
                Err(unread) => return Some(Err(refused(unread))),
            };
            if slot.part == PART_FEED && entry.seq <= pruned {
                return None;
            }
            // A body that left its page stays in its file of bodies when its row is changed or taken out, until
            // an erase or a scrub: a mark "gone" stays with it, and the list says a file may hold an older version.
            let body_left = match entry.held.is_left(&slot) {
                true => Ok(false),
                false => self.body_held(bodies, &slot),
            };
            let body_left = match body_left {
                Ok(left) => left,
                Err(unread) => return Some(Err(refused(unread))),
            };
            if body_left {
                shadowed.set(true);
            }
            if entry.held == Held::Gone && !body_left {
                match self.held_below(below, &slot) {
                    Ok(true) => {}
                    Ok(false) => return None,
                    Err(unread) => return Some(Err(refused(unread))),
                }
            }
            Some(Ok((slot, entry)))
        });
        let packing = Packing::of(self.compress.load(Ordering::SeqCst));
        let written = write_run(
            files,
            &self.key,
            name,
            packing,
            made_from_rows,
            &mut entries,
        );
        let written = written.inspect_err(|_| self.seam.stop())?;
        if written.entries == 0 {
            self.wrote(
                "remove an empty file of pages",
                files.remove(&name.tmp_on_disk()),
            )?;
            return Ok((None, taken));
        }
        Ok((Some(written), taken))
    }

    /// Writes the file of the words under its temporary name: every row the words stand for, as a store writes them,
    /// and beside them the word index in pages ([`Words::run`]). What the file of before says and nothing changed is
    /// carried over as it lies. None for a vault with no words.
    fn write_words(&self, words: &Words, name: FileName) -> Result<Option<FileWritten>, Refusal> {
        let words = words.to_write();
        // A read of the file of before that failed on the way, and was answered as if nothing were there, ends the
        // file it was for.
        let failed = std::iter::once_with(|| words.unread()).flatten().map(Err);
        let mut run = words.run().chain(failed).map(|next| next.map_err(refused));
        let packing = Packing {
            piece_bytes: WORDS_PIECE_BYTES,
            ..Packing::of(self.compress.load(Ordering::SeqCst))
        };
        let written = write_run(
            self.files.as_ref(),
            &self.key,
            name,
            packing,
            false,
            &mut run,
        );
        let written = written.inspect_err(|_| self.seam.stop())?;
        if written.entries == 0 {
            let removed = self.files.remove(&name.tmp_on_disk());
            self.wrote("remove an empty file of the words", removed)?;
            return Ok(None);
        }
        Ok(Some(written))
    }

    fn open_written(&self, written: &FileWritten) -> Result<Arc<Open>, Refusal> {
        Open::open(&self.files, &self.key, &self.cache, Listed::here(written)).map_err(|unread| {
            self.seam.stop();
            refused(unread)
        })
    }

    /// A step of a compaction: a crash point when the compaction holds the writer.
    fn step(&self, beside: bool, step: CompactionStep) -> Result<(), Refusal> {
        if beside {
            self.seam.alive()
        } else {
            self.seam.reached(step)
        }
    }

    /// The head that names `stand`, after the head the journal has now.
    fn head_of(
        &self,
        facts: &HeadFacts,
        first_record: u64,
        stand: &Stand,
        superseded: bool,
    ) -> Result<ListHead, Refusal> {
        let kinds = match &facts.kinds {
            Some(kinds) => Some(core_rows::form::encode(kinds).map_err(|e| {
                Refusal::new(
                    words::IO,
                    format!("a table of kinds could not be encoded: {e}"),
                )
            })?),
            None => None,
        };
        let list =
            |files: &[Arc<Open>]| List::of(files.iter().map(|open| open.lying.listed.clone()));
        // The files of bodies are named by the list of the files of rows, after them: each says its packing.
        let rows_and_bodies = stand.rows.iter().chain(&stand.bodies);
        let rows = List::of(rows_and_bodies.map(|open| open.lying.listed.clone()));
        let name = |name: &Name| name.as_str().to_string();
        let (generation, large) = match &*hold(&self.head) {
            Head::List(list) => (list.generation + 1, list.large.clone()),
            Head::Image(image) => (image.generation + 1, Vec::new()),
        };
        let mut head = ListHead {
            generation,
            first_record,
            seq: facts.seq,
            pruned_through: facts.pruned_through,
            cursors: facts.cursors.clone(),
            kinds,
            rows,
            made: list(&stand.made),
            words: stand.words.as_ref().map(|words| words.lying.listed.clone()),
            large,
            indexes: facts
                .indexes
                .iter()
                .map(|(index, table)| (name(index), name(table)))
                .collect(),
            superseded,
        };
        // Every head carries the marks of good reads: a batch of them rides with whatever switches the list.
        self.good_reads_into(&mut head);
        Ok(head)
    }

    /// Writes into `head` when each copy was last read good, where a read since the open marked it later than
    /// the list says. True when a mark changed.
    fn good_reads_into(&self, head: &mut ListHead) -> bool {
        let mut changed = false;
        let large = head
            .large
            .iter_mut()
            .flat_map(|large| large.copies.iter_mut());
        for copy in head.rows.copies_mut().chain(large) {
            let read = copy.file.map_or(0, |name| self.cache.last_read_good(&name));
            if read > copy.last_read_good {
                copy.last_read_good = read;
                changed = true;
            }
        }
        changed
    }

    /// True while a good read is marked later than the list's head holds ([`JournalEngine::keep_good_reads_now`]).
    pub(super) fn good_reads_wait_now(&self) -> bool {
        self.cache.good_reads_wait()
    }

    /// THE BATCH OF LAST GOOD READS: where a read marked a copy good later than the list says, one switch of the
    /// journal's head writes every such mark, with every record carried as it is. Where a compaction runs beside
    /// the writer, or the head names no list yet, the marks wait for the next head, which carries them anyway.
    /// True when a head was written. No answer changes, and no file but the journal is written.
    pub(super) fn keep_good_reads_now(&self) -> Result<bool, Refusal> {
        if !self.cache.good_reads_wait() {
            return Ok(false);
        }
        let waits = hold(&self.tail).is_some() || !matches!(&*hold(&self.head), Head::List(_));
        if waits {
            return Ok(false);
        }
        let kept = self.switch_head_with(None, |before| {
            let mut head = before.clone();
            self.good_reads_into(&mut head).then_some((head, ()))
        })?;
        self.cache.good_reads_written();
        Ok(kept.is_some())
    }

    /// Puts a journal that holds `head` and no record in place of the journal, under the
    /// writer's hold: the one step that switches lists.
    fn switch_to(&self, head: ListHead, beside: bool) -> Result<(), Refusal> {
        let frame = frame_of(&self.key.seal(0, &head.plain()));
        let _writing = hold(&self.writing);
        self.seam.alive()?;
        self.wrote(
            "write the fresh journal",
            self.files.write_new(JOURNAL_TMP, &frame),
        )?;
        self.step(beside, CompactionStep::LogWritten)?;
        let renamed = self.files.rename(JOURNAL_TMP, JOURNAL_FILE);
        self.wrote("put the fresh journal in place", renamed)?;
        *hold(&self.head) = Head::List(Box::new(head));
        self.log_bytes.store(0, Ordering::SeqCst);
        // The switch may not be on the disk until the folder is flushed: a commit appended
        // before that could be lost with it, so a failure here stops the store.
        self.wrote("flush the store's folder", self.files.flush_folder(""))
    }

    /// One compaction ([`crate::engine::Engine::flush`]).
    pub(super) fn flush_pages(&self, job: Flush<'_>) -> Result<Flushed, Refusal> {
        let wrote = self.write_files(&job)?;
        self.switch_files(job, wrote)
    }

    /// The first half of a compaction: its files are written whole and lie in the folder under
    /// their names. The journal is as it was, and names none of them.
    pub(super) fn write_files(&self, job: &Flush<'_>) -> Result<Wrote, Refusal> {
        self.seam.alive()?;
        let (beside, old) = (job.beside, job.stand);
        self.step(beside, CompactionStep::ImageSealed)?;
        let [rows_name, made_name, words_name] = job.names;
        // Until the fresh journal takes the journal's name, an interrupted compaction leaves
        // the old journal and its list as they were, and the next open removes the rest.
        let again = |listed: &[Arc<Open>]| job.all && listed.len() > 1;
        let shadowed = Cell::new(false);
        let (rows_new, rows_taken) = match job.written.holds_rows() || again(&old.rows) {
            true => self.write_one(
                &old.rows,
                job.written.run(),
                rows_name,
                false,
                (job.facts.pruned_through, job.all, 0),
                (&old.bodies, &shadowed),
            )?,
            false => (None, 0),
        };
        let rows_along: u64 = old.rows[..rows_taken]
            .iter()
            .map(|open| open.lying.listed.bytes)
            .sum();
        let (made_new, made_taken) = match job.written.makes() || again(&old.made) {
            true => self.write_one(
                &old.made,
                job.written.run_made(),
                made_name,
                true,
                (job.facts.pruned_through, job.all, rows_along),
                (&[], &shadowed),
            )?,
            false => (None, 0),
        };
        // An erase writes them again whatever they say: nothing of a file from before it stays.
        let words_stay = !job.at_once && job.words.stand_in(old);
        let words_new = match words_stay {
            true => None,
            false => self.write_words(job.words, words_name)?,
        };
        self.step(beside, CompactionStep::ImagePartWritten)?;
        self.step(beside, CompactionStep::ImageWritten)?;
        let all_new = [&rows_new, &made_new, &words_new];
        for written in all_new.into_iter().flatten() {
            put_in_place(self.files.as_ref(), written).inspect_err(|_| self.seam.stop())?;
        }
        self.step(beside, CompactionStep::ImageInPlace)?;
        Ok(Wrote {
            rows_new,
            made_new,
            words_new,
            words_stay,
            rows_taken,
            made_taken,
            bodies_shadowed: shadowed.get(),
        })
    }

    /// The second half: the fresh journal, whose head names the list with the new files, takes
    /// the journal's name, and what that list no longer names goes.
    pub(super) fn switch_files(&self, job: Flush<'_>, wrote: Wrote) -> Result<Flushed, Refusal> {
        let (beside, old) = (job.beside, job.stand);
        let before = hold(&self.head).clone();
        let Wrote {
            rows_new,
            made_new,
            words_new,
            words_stay,
            rows_taken,
            made_taken,
            bodies_shadowed,
        } = wrote;
        let all_new = [&rows_new, &made_new, &words_new];

        let with_new = |new: &Option<FileWritten>, rest: &[Arc<Open>]| {
            let mut files = Vec::with_capacity(rest.len() + 1);
            if let Some(written) = new {
                files.push(self.open_written(written)?);
            }
            files.extend(rest.iter().cloned());
            Ok::<_, Refusal>(files)
        };
        let words = match (&words_new, words_stay) {
            (Some(written), _) => Some(self.open_written(written)?),
            (None, true) => old.words.clone(),
            (None, false) => None,
        };
        let stand = Arc::new(Stand {
            files: self.files.clone(),
            key: self.key.clone(),
            cache: self.cache.clone(),
            rows: with_new(&rows_new, &old.rows[rows_taken..])?,
            made: with_new(&made_new, &old.made[made_taken..])?,
            words,
            bodies: old.bodies.clone(),
        });
        let was = matches!(&before, Head::List(head) if head.superseded);
        let older = |new: &Option<FileWritten>, rest: &[Arc<Open>]| {
            !rest.is_empty() && (new.is_some() || (was && rest.len() > 1))
        };
        let superseded = older(&rows_new, &old.rows[rows_taken..])
            || older(&made_new, &old.made[made_taken..])
            || bodies_shadowed
            || (was && !old.bodies.is_empty());
        let head = self.head_of(&job.facts, job.first_record, &stand, superseded)?;
        if beside {
            let frame = frame_of(&self.key.seal(0, &head.plain()));
            self.replace_log(Head::List(Box::new(head)), frame)?;
        } else {
            self.switch_to(head, beside)?;
        }
        self.step(beside, CompactionStep::LogInPlace)?;

        // What the new list no longer names goes: at once for an erase, else when the last
        // moment that stands on it lets go. A removal that fails stops the store like any
        // failed step; the next open removes a file no head names.
        let replaced = old.rows[..rows_taken].iter().chain(&old.made[..made_taken]);
        for open in replaced {
            match job.at_once {
                true => self.wrote("remove a file of pages", open.lying.remove_now())?,
                false => self.doom_file(&open.lying),
            }
        }
        if let Some(words) = old.words.as_ref().filter(|_| !words_stay) {
            match job.at_once {
                true => self.wrote("remove the old file of the words", words.lying.remove_now())?,
                false => self.doom_file(&words.lying),
            }
        }
        if job.at_once {
            self.remove_doomed()?;
        }
        if let Head::Image(image) = before
            && image.generation > 0
        {
            let name = crate::pages::carry_over::image_file(image.generation);
            self.wrote("remove the old image", self.files.remove(&name))?;
        }
        self.wrote("flush the store's folder", self.files.flush_folder(""))?;
        self.step(beside, CompactionStep::OldImageRemoved)?;
        let bytes = all_new
            .into_iter()
            .flatten()
            .map(|written| written.bytes)
            .sum();
        Ok(Flushed {
            stand,
            bytes,
            merged: (rows_taken + made_taken) as u64,
        })
    }

    /// True when the file at `at` of `listed` (newest first) holds a row of one of `tables` that
    /// a newer file has again or marks as gone. Of the newer files it reads those tables alone,
    /// so it costs what is written of them and not what the vault holds.
    fn holds_old_rows_of(
        &self,
        listed: &[Arc<Open>],
        at: usize,
        tables: &[Name],
        indexes: &[(Name, Name)],
    ) -> Result<bool, Unread> {
        let files = self.files.as_ref();
        let file = &listed[at].file;
        if listed[at].lying.listed.made_from_rows {
            let index_names: Vec<&Name> = indexes
                .iter()
                .filter(|(_, table)| tables.contains(table))
                .map(|(name, _)| name)
                .collect();
            for (newer, index_name) in listed[..at]
                .iter()
                .flat_map(|open| index_names.iter().map(move |name| (open, *name)))
            {
                let first = Slot {
                    part: PART_INDEX,
                    table: index_name.clone(),
                    key: Vec::new(),
                };
                for next in newer.file.ahead(files, &self.key, Some(&first)) {
                    let (slot, _) = next?;
                    if (slot.part, &slot.table) != (PART_INDEX, index_name) {
                        break;
                    }
                    if entry_at(files, &self.key, &self.cache, file, &slot)?.is_some() {
                        return Ok(true);
                    }
                }
            }
            for index_name in &index_names {
                let first = Slot {
                    part: PART_INDEX,
                    table: (*index_name).clone(),
                    key: Vec::new(),
                };
                for next in file.ahead(files, &self.key, Some(&first)) {
                    let (slot, entry) = next?;
                    if (slot.part, &slot.table) != (PART_INDEX, *index_name) {
                        break;
                    }
                    if entry.held == Held::Gone && !self.held_below(&listed[at + 1..], &slot)? {
                        return Ok(true);
                    }
                }
            }
            return Ok(false);
        }
        let rows = listed[..at]
            .iter()
            .filter(|open| !open.lying.listed.made_from_rows);
        for (newer, table) in rows.flat_map(|open| tables.iter().map(move |table| (open, table))) {
            let first = Slot {
                part: PART_ROWS,
                table: table.clone(),
                key: Vec::new(),
            };
            for next in newer.file.ahead(files, &self.key, Some(&first)) {
                let (slot, _) = next?;
                if (slot.part, &slot.table) != (PART_ROWS, table) {
                    break;
                }
                if entry_at(files, &self.key, &self.cache, file, &slot)?.is_some() {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// True when the file at `at` of `listed` (newest first) holds what an erase since the
    /// commit `since` takes out: an entry of a slot that a newer file changed after `since`, or
    /// a mark "gone" made after `since` that hides nothing in the files older than it.
    fn holds_old(
        &self,
        (listed, bodies): (&[Arc<Open>], &[Arc<Open>]),
        at: usize,
        since: u64,
    ) -> Result<bool, Unread> {
        let files = self.files.as_ref();
        let file = &listed[at].file;
        for newer in listed[..at]
            .iter()
            .filter(|open| open.lying.listed.newest > since)
        {
            for next in newer.file.ahead(files, &self.key, None) {
                let (slot, entry) = next?;
                if entry.seq > since
                    && entry_at(files, &self.key, &self.cache, file, &slot)?.is_some()
                {
                    return Ok(true);
                }
            }
        }
        if listed[at].lying.listed.newest <= since {
            return Ok(false);
        }
        for next in file.ahead(files, &self.key, None) {
            let (slot, entry) = next?;
            let fresh_mark = entry.held == Held::Gone && entry.seq > since;
            if fresh_mark
                && !self.held_below(&listed[at + 1..], &slot)?
                && !self.body_held(bodies, &slot)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Writes the file at `at` of `listed` again, whole under its temporary name: without each
    /// entry a newer file has again or marks as gone, without each mark "gone" that hides
    /// nothing in the files older than it, and without the feed at or before `pruned`.
    fn write_without(
        &self,
        (listed, bodies): (&[Arc<Open>], &[Arc<Open>]),
        at: usize,
        name: FileName,
        pruned: u64,
    ) -> Result<Option<FileWritten>, Refusal> {
        let files = self.files.as_ref();
        let (newer, open, older) = (&listed[..at], &listed[at], &listed[at + 1..]);
        let stays = |slot: &Slot, entry: &Entry| -> Result<bool, Unread> {
            if slot.part == PART_FEED && entry.seq <= pruned {
                return Ok(false);
            }
            for above in newer {
                if entry_at(files, &self.key, &self.cache, &above.file, slot)?.is_some() {
                    return Ok(false);
                }
            }
            Ok(entry.held != Held::Gone
                || self.held_below(older, slot)?
                || self.body_held(bodies, slot)?)
        };
        let mut entries = open.file.ahead(files, &self.key, None).filter_map(|next| {
            let kept = next.and_then(|(slot, entry)| Ok((stays(&slot, &entry)?, slot, entry)));
            match kept {
                Ok((true, slot, entry)) => Some(Ok((slot, entry))),
                Ok((false, ..)) => None,
                Err(unread) => Some(Err(refused(unread))),
            }
        });
        let packing = Packing::of(self.compress.load(Ordering::SeqCst));
        let made = open.lying.listed.made_from_rows;
        let written = write_run(files, &self.key, name, packing, made, &mut entries);
        let written = written.inspect_err(|_| self.seam.stop())?;
        if written.entries == 0 {
            self.wrote(
                "remove an empty file of pages",
                files.remove(&name.tmp_on_disk()),
            )?;
            return Ok(None);
        }
        Ok(Some(written))
    }

    /// One erase ([`crate::engine::Engine::erase`]): the files of each sort from the oldest to
    /// the newest, each written again alone where it holds what the erase takes out. Each takes
    /// the place of the file it was written from by a head of its own, and that file goes at
    /// once: interrupted, the journal names the files written so far and the rest as they were.
    pub(super) fn erase_pages(&self, job: Erase<'_>) -> Result<Erased, Refusal> {
        self.seam.alive()?;
        let was = matches!(&*hold(&self.head), Head::List(head) if head.superseded);
        let mut stand = job.stand.clone();
        let (mut bytes, mut written_again) = (0, 0);
        // After an erase from the first commit on no file of bodies holds a body its row does not name.
        let whole = matches!(job.old, Old::Since(0));
        let still = |after: &Stand| {
            let older = after.rows.len() > 1 || after.made.len() > 1;
            was && (older || (!whole && !after.bodies.is_empty()))
        };
        // The files of bodies first: a body whose row the erase looks at, and that the row no longer names, goes,
        // so a mark "gone" that stayed for it hides nothing any more when the files of rows are looked at.
        for (name_was, leaving) in self.dead_bodies(&stand, &job.old).map_err(refused)? {
            let found = stand
                .bodies
                .iter()
                .position(|open| open.lying.listed.name == name_was);
            let Some(at) = found else { continue };
            let open = stand.bodies[at].clone();
            // Every copy of the file is written again without them: an erase takes every copy.
            let written = self
                .write_bodies_without(&open, &mut *job.names, &leaving)
                .inspect_err(|_| self.seam.stop())?;
            let mut bodies = stand.bodies.clone();
            match &written {
                Some(written) => {
                    for copy in written {
                        put_in_place(self.files.as_ref(), copy)
                            .inspect_err(|_| self.seam.stop())?;
                    }
                    bodies[at] = self.open_bodies_again(written, &open.lying.listed)?;
                }
                None => drop(bodies.remove(at)),
            }
            let after = Arc::new(Stand {
                files: self.files.clone(),
                key: self.key.clone(),
                cache: self.cache.clone(),
                rows: stand.rows.clone(),
                made: stand.made.clone(),
                words: stand.words.clone(),
                bodies,
            });
            let head = self.head_of(&job.facts, job.first_record, &after, still(&after))?;
            self.switch_to(head, true)?;
            (job.publish)(after.clone());
            self.wrote("remove a file of bodies", open.lying.remove_now())?;
            self.wrote("flush the store's folder", self.files.flush_folder(""))?;
            let copies = written.iter().flatten();
            bytes += copies.map(|copy| copy.bytes).sum::<u64>();
            written_again += 1;
            stand = after;
        }
        for made in [false, true] {
            let of = |stand: &Arc<Stand>| {
                if made {
                    stand.made.clone()
                } else {
                    stand.rows.clone()
                }
            };
            let mut at = of(&stand).len();
            while at > 0 {
                at -= 1;
                let listed = of(&stand);
                let bodies: &[Arc<Open>] = if made { &[] } else { &stand.bodies };
                let holds = match job.old {
                    Old::Since(since) => self.holds_old((&listed, bodies), at, since),
                    Old::RowsOf(tables) => {
                        self.holds_old_rows_of(&listed, at, tables, &job.facts.indexes)
                    }
                };
                if !holds.map_err(refused)? {
                    continue;
                }
                let name = (job.names)()?;
                let pruned = job.facts.pruned_through;
                let written = self.write_without((&listed, bodies), at, name, pruned)?;
                let mut next = listed.clone();
                match &written {
                    Some(written) => {
                        put_in_place(self.files.as_ref(), written)
                            .inspect_err(|_| self.seam.stop())?;
                        next[at] = self.open_written(written)?;
                    }
                    None => drop(next.remove(at)),
                }
                let (rows, made_files) = match made {
                    true => (stand.rows.clone(), next),
                    false => (next, stand.made.clone()),
                };
                let after = Arc::new(Stand {
                    files: self.files.clone(),
                    key: self.key.clone(),
                    cache: self.cache.clone(),
                    rows,
                    made: made_files,
                    words: stand.words.clone(),
                    bodies: stand.bodies.clone(),
                });
                let head = self.head_of(&job.facts, job.first_record, &after, still(&after))?;
                self.switch_to(head, true)?;
                (job.publish)(after.clone());
                self.wrote("remove a file of pages", listed[at].lying.remove_now())?;
                self.wrote("flush the store's folder", self.files.flush_folder(""))?;
                bytes += written.as_ref().map_or(0, |written| written.bytes);
                written_again += 1;
                stand = after;
            }
        }
        // Nothing was written again and the head still says a file of bodies may hold an older body: it holds
        // none now, and the head says so.
        let flagged = matches!(&*hold(&self.head), Head::List(head) if head.superseded);
        if flagged && !stand.bodies.is_empty() && !still(&stand) {
            let head = self.head_of(&job.facts, job.first_record, &stand, false)?;
            self.switch_to(head, true)?;
        }
        self.remove_doomed()?;
        self.wrote("flush the store's folder", self.files.flush_folder(""))?;
        Ok(Erased {
            stand,
            bytes,
            files: written_again,
        })
    }

    /// The bodies an erase takes out, by the file of bodies that holds each: of a row the erase looks at (one
    /// that a file of rows holds changed, or marked gone, after the commit of [`Old::Since`], or any row of the
    /// tables of [`Old::RowsOf`]), every body but the one the row of the moment names (the newest that has the
    /// row's commit).
    fn dead_bodies(
        &self,
        stand: &Stand,
        old: &Old<'_>,
    ) -> Result<Vec<(FileName, BTreeSet<Slot>)>, Unread> {
        let files = self.files.as_ref();
        if stand.bodies.is_empty() {
            return Ok(Vec::new());
        }
        // The rows looked at that a file of bodies may hold a body of.
        let mut looked: BTreeSet<Slot> = BTreeSet::new();
        let mut look = |slot: Slot| {
            let body = body_slot(&slot);
            let may = |open: &Arc<Open>| open.reader(&self.cache).page_of(&body).is_some();
            if stand.bodies.iter().any(may) {
                looked.insert(slot);
            }
        };
        match *old {
            Old::Since(since) => {
                let changed = stand
                    .rows
                    .iter()
                    .filter(|open| open.lying.listed.newest > since);
                for newer in changed {
                    for next in newer.file.ahead(files, &self.key, None) {
                        let (slot, entry) = next?;
                        if slot.part == PART_ROWS && entry.seq > since {
                            look(slot);
                        }
                    }
                }
            }
            Old::RowsOf(tables) => {
                let each = stand
                    .rows
                    .iter()
                    .flat_map(|open| tables.iter().map(move |table| (open, table)));
                for (open, table) in each {
                    let first = Slot {
                        part: PART_ROWS,
                        table: table.clone(),
                        key: Vec::new(),
                    };
                    for next in open.file.ahead(files, &self.key, Some(&first)) {
                        let (slot, _) = next?;
                        if (slot.part, &slot.table) != (PART_ROWS, table) {
                            break;
                        }
                        look(slot);
                    }
                }
            }
        }
        let mut dead: BTreeMap<usize, BTreeSet<Slot>> = BTreeMap::new();
        for slot in looked {
            let body = body_slot(&slot);
            let live = match stand.get(&slot)? {
                Some(entry) if entry.held.is_left(&slot) => Some(entry.seq),
                _ => None,
            };
            let mut found = false;
            for (at, open) in stand.bodies.iter().enumerate() {
                let held = open.entry_of(files, &self.key, &self.cache, &body)?;
                let Some(held) = held else { continue };
                if Some(held.seq) == live && !found {
                    found = true;
                } else {
                    dead.entry(at).or_default().insert(body.clone());
                }
            }
        }
        let name =
            |(at, slots): (usize, BTreeSet<Slot>)| (stand.bodies[at].lying.listed.name, slots);
        Ok(dead.into_iter().map(name).collect())
    }

    /// Writes a file of bodies again, EVERY COPY of it whole under a temporary name of its own and packed as it
    /// was, without the bodies at `leaving`. Each copy is written from the first copy that gives every piece: one
    /// that does not counts as missing, and is written again here from a good one like any other. `None` when no
    /// body was left to hold. Refused when no copy gives every piece: nothing is written from half a file.
    fn write_bodies_without(
        &self,
        open: &Open,
        names: &mut dyn FnMut() -> Result<FileName, Refusal>,
        leaving: &BTreeSet<Slot>,
    ) -> Result<Option<Vec<FileWritten>>, Refusal> {
        let files = self.files.as_ref();
        let mut packings: Vec<Packing> = Vec::new();
        for packing in open.lying.listed.packings_of_bodies() {
            packings.push(packing.of_pages());
        }
        if packings.is_empty() {
            packings.push(open.file.head().packing);
        }
        let give_up = |written: &[FileWritten]| {
            for copy in written {
                let _ = files.remove(&copy.name.tmp_on_disk());
            }
        };
        let mut written: Vec<FileWritten> = Vec::new();
        for packing in packings {
            let name = names().inspect_err(|_| give_up(&written))?;
            let wrote = open.of_copies(&self.cache, |copy| {
                let mut unread = None;
                let all = copy.ahead(files, &self.key, None);
                let mut entries = all.filter_map(|next| match next {
                    Ok((slot, _)) if leaving.contains(&slot) => None,
                    Ok(kept) => Some(Ok(kept)),
                    Err(why) => {
                        unread = Some(why.clone());
                        Some(Err(refused(why)))
                    }
                });
                let wrote = write_run(files, &self.key, name, packing, false, &mut entries);
                drop(entries);
                match (wrote, unread) {
                    (Err(_), Some(why)) => {
                        let _ = files.remove(&name.tmp_on_disk());
                        Err(why)
                    }
                    (wrote, _) => Ok(wrote),
                }
            });
            match wrote.map_err(refused).and_then(|wrote| wrote) {
                Ok(copy) => written.push(copy),
                Err(refusal) => {
                    give_up(&written);
                    return Err(refusal);
                }
            }
        }
        if written.iter().all(|copy| copy.entries == 0) {
            for copy in &written {
                self.wrote(
                    "remove an empty file of bodies",
                    files.remove(&copy.name.tmp_on_disk()),
                )?;
            }
            return Ok(None);
        }
        Ok(Some(written))
    }

    fn open_listed(&self, listed: Listed) -> Result<Arc<Open>, Refusal> {
        Open::open(&self.files, &self.key, &self.cache, listed).map_err(|unread| {
            self.seam.stop();
            refused(unread)
        })
    }

    /// Opens a file of bodies written again, every copy of it, from the one the list named as `was`: each copy
    /// packed as that copy was and read good when that was.
    fn open_bodies_again(
        &self,
        written: &[FileWritten],
        was: &Listed,
    ) -> Result<Arc<Open>, Refusal> {
        let mut copies: Vec<(FileWritten, CopyPacking, u64)> = Vec::new();
        for (copy, before) in written.iter().zip(&was.copies) {
            let Some(packing) = before.packing else {
                continue;
            };
            let read = before
                .file
                .map_or(0, |name| self.cache.last_read_good(&name));
            copies.push((*copy, packing, read.max(before.last_read_good)));
        }
        let Some(listed) = Listed::of_copies(&copies) else {
            self.seam.stop();
            return Err(damaged("a file of bodies was written again with no copy"));
        };
        self.open_listed(listed)
    }

    /// Open and check every copy against this segment, not just the first good copy a reader
    /// would take. A valid body belonging to a different segment is not a substitute.
    fn open_segment(
        &self,
        segment: &[(Slot, Entry)],
        copies: &[(FileWritten, CopyPacking, u64)],
        named_by_rows: &BTreeMap<Slot, [u8; 32]>,
    ) -> Result<Arc<Open>, Refusal> {
        let bad = || {
            let why =
                "a file of bodies read back is not what was written; nothing of the move stands";
            refused(Unread::Damaged(why.to_string()))
        };
        let listed = Listed::of_copies(copies).ok_or_else(bad)?;
        let open = self.open_listed(listed)?;
        if 1 + open.others.len() != copies.len() {
            return Err(bad());
        }
        for copy in std::iter::once(&open.file).chain(&open.others) {
            let mut same_bodies = 0;
            for next in copy.ahead(self.files.as_ref(), &self.key, None) {
                let (slot, entry) = next.map_err(|_| bad())?;
                let Held::Bytes(bytes) = entry.held else {
                    return Err(bad());
                };
                let Some((expected, original)) = segment.get(same_bodies) else {
                    return Err(bad());
                };
                if &slot != expected
                    || entry.seq != original.seq
                    || Some(&BlobHash::of(&bytes).0) != named_by_rows.get(&slot)
                {
                    return Err(bad());
                }
                same_bodies += 1;
            }
            if same_bodies != segment.len() {
                return Err(bad());
            }
        }
        Ok(open)
    }

    /// One move of texts ([`crate::engine::Engine::move_texts`]). Write changed rows, files
    /// bodies leave, and each new segment (one copy per pair) under fresh names. Only new or
    /// unsettled bodies and small tails move within a cold unit. Missing copies are repaired by
    /// moving the affected bodies, even when the file would otherwise be sealed.
    ///
    /// Every new segment is read back before one journal switch publishes them all. A stop
    /// before the switch leaves the old list intact; after it the next open removes old files.
    /// No record is written and no commit moves.
    pub(super) fn move_texts_now(
        &self,
        job: MoveTexts<'_>,
    ) -> Result<(Arc<Stand>, TextsMoved), Refusal> {
        self.seam.alive()?;
        if hold(&self.tail).is_some() {
            let why = "a text moves only while no compaction runs beside the writer";
            return Err(Refusal::new(words::IO, why.to_string()));
        }
        let was = match &*hold(&self.head) {
            Head::List(head) => head.superseded,
            Head::Image(_) => {
                let why = "a text moves once the journal's head names a list";
                return Err(Refusal::new(words::IO, why.to_string()));
            }
        };
        let (old, files) = (job.stand, self.files.as_ref());
        // What moves: of each key the entry of the newest file of rows that has one.
        let mut in_rows: BTreeMap<usize, BTreeMap<Slot, Entry>> = BTreeMap::new();
        let mut new_bodies = BTreeMap::new();
        let mut named_by_rows: BTreeMap<Slot, [u8; 32]> = BTreeMap::new();
        let mut out_of: BTreeMap<usize, BTreeSet<Slot>> = BTreeMap::new();
        let mut moved = TextsMoved::default();
        let mut seen: BTreeSet<Slot> = BTreeSet::new();
        let target = job.pairs;
        let told: Vec<CopyPacking> = target.iter().map(|pair| pair.packing).collect();
        let unit = told.first().is_some_and(|packing| packing.one_unit());
        // Of one unit: the files that hold its bodies as told already, and whether a body lies otherwise.
        let (mut settled, mut unsettled): (BTreeSet<usize>, bool) = (BTreeSet::new(), false);
        for key in job.keys {
            let slot = row_slot(key);
            if !seen.insert(slot.clone()) {
                continue;
            }
            let mut found = None;
            for (at, open) in old.rows.iter().enumerate() {
                let held = entry_at(files, &self.key, &self.cache, &open.file, &slot);
                if let Some(entry) = held.map_err(refused)? {
                    found = Some((at, entry));
                    break;
                }
            }
            let Some((at, Entry { seq, held })) = found else {
                continue;
            };
            let body = body_slot(&slot);
            let left = held.left(&slot);
            match (held, left) {
                (Held::Row(mut row), _) if !target.is_empty() && !row.body.is_empty() => {
                    unsettled = true;
                    let bytes = std::mem::take(&mut row.body);
                    let named = BodyAt {
                        hash: BlobHash::of(&bytes).0,
                        bytes: bytes.len() as u64,
                    };
                    named_by_rows.insert(body.clone(), named.hash);
                    let here = Held::away(&row, named)?;
                    new_bodies.insert(body, (seq, bytes));
                    let changed = in_rows.entry(at).or_default();
                    changed.insert(slot, Entry { seq, held: here });
                }
                (_, Some((mut row, named))) => {
                    let source = job.moving_from(&body, seq, &told, unit).map_err(refused)?;
                    let Some((from, so_already)) = source else {
                        continue;
                    };
                    if so_already {
                        settled.insert(from);
                    } else {
                        unsettled = true;
                    }
                    let bytes = old
                        .body_in(&old.bodies[from..=from], &slot, seq, &named, false)
                        .map_err(refused)?;
                    out_of.entry(from).or_default().insert(body.clone());
                    if !target.is_empty() {
                        named_by_rows.insert(body.clone(), named.hash);
                        new_bodies.insert(body, (seq, bytes));
                    } else {
                        row.body = bytes;
                        let held = Held::Row(row);
                        in_rows
                            .entry(at)
                            .or_default()
                            .insert(slot, Entry { seq, held });
                    }
                }
                _ => continue,
            }
            moved.moved += 1;
        }
        if unit && !unsettled && settled.len() <= 1 {
            // Sealed segments and at most one settled tail: nothing moves.
            return Ok((old.clone(), TextsMoved::default()));
        }
        if moved.moved == 0 {
            return Ok((old.clone(), moved));
        }
        let limit = if unit {
            job.max_segment_bytes
        } else {
            u64::MAX
        };
        let segments = body_segments(new_bodies, limit);
        if unit
            && !unsettled
            && in_rows.is_empty()
            && same_segment_partition(&old.bodies, &out_of, &segments)
        {
            // Settled segments already match the planned partition: nothing moves.
            return Ok((old.clone(), TextsMoved::default()));
        }
        let bytes_of = |open: &Arc<Open>| open.lying.listed.bytes;
        moved.bytes_before = in_rows
            .keys()
            .map(|at| bytes_of(&old.rows[*at]))
            .sum::<u64>()
            + out_of
                .keys()
                .map(|at| bytes_of(&old.bodies[*at]))
                .sum::<u64>();

        self.seam.reached(CompactionStep::ImageSealed)?;
        let packing_of_rows = Packing::of(self.compress.load(Ordering::SeqCst));
        let mut written: Vec<FileWritten> = Vec::new();
        let mut rows_new: Vec<(usize, FileWritten)> = Vec::new();
        let mut bodies_again = BTreeMap::new();
        let names = job.names;
        let mut prepare = || -> Result<(Arc<Stand>, ListHead), Refusal> {
            for (at, changed) in &in_rows {
                let name = names()?;
                let all = old.rows[*at].file.ahead(files, &self.key, None);
                let mut entries = all.map(|next| {
                    let (slot, entry) = next.map_err(refused)?;
                    let entry = changed.get(&slot).cloned().unwrap_or(entry);
                    Ok((slot, entry))
                });
                let one = write_run(files, &self.key, name, packing_of_rows, false, &mut entries)?;
                written.push(one);
                rows_new.push((*at, one));
            }
            for (at, leaving) in &out_of {
                let one = self.write_bodies_without(&old.bodies[*at], &mut *names, leaving)?;
                written.extend(one.iter().flatten().copied());
                bodies_again.insert(*at, one);
            }
            let mut segment_copies = Vec::with_capacity(segments.len());
            for segment in &segments {
                let mut copies = Vec::with_capacity(target.len());
                for pair in target {
                    let name = names()?;
                    let packing = pair.packing.of_pages();
                    let mut entries = segment.iter().cloned().map(Ok);
                    let one = write_run(files, &self.key, name, packing, false, &mut entries)?;
                    written.push(one);
                    copies.push((one, pair.packing, job.at));
                }
                segment_copies.push(copies);
            }
            self.seam.reached(CompactionStep::ImagePartWritten)?;
            self.seam.reached(CompactionStep::ImageWritten)?;
            for one in &written {
                put_in_place(files, one).inspect_err(|_| self.seam.stop())?;
            }
            let mut rows = old.rows.clone();
            for (at, one) in &rows_new {
                rows[*at] = self.open_written(one)?;
            }
            let mut bodies = Vec::with_capacity(old.bodies.len() + segments.len());
            for (segment, copies) in segments.iter().zip(&segment_copies) {
                bodies.push(self.open_segment(segment, copies, &named_by_rows)?);
            }
            for (at, open) in old.bodies.iter().enumerate() {
                match bodies_again.get(&at) {
                    Some(Some(copies)) => {
                        bodies.push(self.open_bodies_again(copies, &open.lying.listed)?)
                    }
                    Some(None) => {}
                    None => bodies.push(open.clone()),
                }
            }
            self.seam.reached(CompactionStep::ImageInPlace)?;
            let after = Arc::new(Stand {
                files: self.files.clone(),
                key: self.key.clone(),
                cache: self.cache.clone(),
                rows,
                made: old.made.clone(),
                words: old.words.clone(),
                bodies,
            });
            let head = self.head_of(&job.facts, job.first_record, &after, was)?;
            Ok((after, head))
        };
        // What was written of a move that ends before its switch goes: no list names it.
        let give_up = |written: &[FileWritten]| {
            for one in written {
                let _ = files.remove(&one.name.tmp_on_disk());
                let _ = files.remove(&one.name.on_disk());
            }
        };
        let prepared = prepare();
        let (after, head) = prepared.inspect_err(|_| give_up(&written))?;
        let generation = head.generation;
        if let Err(refusal) = self.switch_to(head, false) {
            // A folder flush can fail *after* the rename. Remove files only if the old
            // journal is still in place; otherwise recovery decides what is unlisted.
            if self
                .read_head_on_disk()
                .is_ok_and(|old| old.generation() < generation)
            {
                give_up(&written);
            }
            return Err(refusal);
        }
        self.seam.reached(CompactionStep::LogInPlace)?;
        // The files the new list no longer names go when the last moment that stands on them lets go.
        for (at, _) in &rows_new {
            self.doom_file(&old.rows[*at].lying);
        }
        for at in bodies_again.keys() {
            self.doom_file(&old.bodies[*at].lying);
        }
        self.wrote("flush the store's folder", self.files.flush_folder(""))?;
        self.seam.reached(CompactionStep::OldImageRemoved)?;
        moved.bytes = written.iter().map(|one| one.bytes).sum();
        Ok((after, moved))
    }

    fn body_list_of(head: &Head) -> Vec<LargeListCopy> {
        let Head::List(list) = head else {
            return Vec::new();
        };
        let of_bodies = |listed: &&Listed| listed.packing_of_bodies().is_some();
        let copies = list.rows.files().iter().filter(of_bodies);
        copies
            .flat_map(|listed| listed.copies.iter())
            .map(|copy| LargeListCopy {
                place: copy.place,
                packing: copy.packing,
                file: copy.file.map(|name| name.on_disk()),
                bytes: copy.bytes,
                last_read_good: copy.last_read_good,
            })
            .collect()
    }

    /// The files of bodies the list in memory names now, newest first.
    pub(super) fn body_list_now(&self) -> Vec<LargeListCopy> {
        Self::body_list_of(&hold(&self.head))
    }

    fn read_head_on_disk(&self) -> Result<Head, Refusal> {
        let read = self.files.read(JOURNAL_FILE);
        let bytes = read
            .map_err(|e| io("read the journal", e))?
            .unwrap_or_default();
        let Frame::Whole { sealed, .. } = frame_at(&bytes, 0) else {
            return Err(damaged("the head of the journal cannot be read"));
        };
        let plain = self.key.open(0, sealed);
        let plain = plain.ok_or_else(|| Refusal::new(words::KEY_MISMATCH, NOT_THE_KEY))?;
        Head::read(&plain).ok_or_else(|| damaged("the head of the journal cannot be read"))
    }

    /// The files of bodies the journal's head on the disk names now, read directly from the journal file.
    pub(super) fn read_body_list_on_disk(&self) -> Result<Vec<LargeListCopy>, Refusal> {
        let head = self.read_head_on_disk()?;
        Ok(Self::body_list_of(&head))
    }
}

impl JournalEngine {
    /// The list of large files named by the journal's head (the one list in memory and on disk).
    fn large_entries(&self) -> Vec<LargeListed> {
        match &*hold(&self.head) {
            Head::List(head) => head.large.clone(),
            Head::Image(_) => Vec::new(),
        }
    }

    /// The entry of the list for the large file `hash`, when it has one.
    fn large_entry(&self, hash: &BlobHash) -> Option<LargeListed> {
        let head = hold(&self.head);
        let Head::List(list) = &*head else {
            return None;
        };
        list.large
            .iter()
            .find(|large| large.hash == hash.0)
            .cloned()
    }

    /// True when the list names the large file `hash`.
    pub(super) fn lists_large(&self, hash: &BlobHash) -> bool {
        self.large_entry(hash).is_some()
    }

    /// True when the list names `hash` AND at least one of its copies in the folder is there
    /// (a stat, no read).
    pub(super) fn has_large_copy_in_folder(&self, hash: &BlobHash) -> bool {
        let Some(entry) = self.large_entry(hash) else {
            return false;
        };
        entry
            .copies
            .iter()
            .filter_map(|copy| copy.file)
            .any(|name| self.files.exists(&name.on_disk()).unwrap_or(false))
    }

    /// Fallible variant of [`Self::has_large_copy_in_folder`] for staging/finish: propagates stat
    /// I/O errors instead of swallowing them as `false`.
    pub(super) fn has_large_copy_in_folder_checked(
        &self,
        hash: &BlobHash,
    ) -> Result<bool, Refusal> {
        let Some(entry) = self.large_entry(hash) else {
            return Ok(false);
        };
        for name in entry.copies.iter().filter_map(|copy| copy.file) {
            if self
                .files
                .exists(&name.on_disk())
                .map_err(|e| crate::files::io("check a file", e))?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The hashes of the large files the list names.
    pub(super) fn large_listed(&self) -> Vec<BlobHash> {
        let head = hold(&self.head);
        let Head::List(list) = &*head else {
            return Vec::new();
        };
        list.large
            .iter()
            .map(|large| BlobHash(large.hash))
            .collect()
    }

    fn large_list_of(head: &Head) -> Vec<LargeListEntry> {
        let Head::List(list) = head else {
            return Vec::new();
        };
        list.large
            .iter()
            .map(|entry| LargeListEntry {
                hash: BlobHash(entry.hash),
                plain_bytes: entry.plain_bytes,
                copies: entry
                    .copies
                    .iter()
                    .map(|copy| LargeListCopy {
                        place: copy.place,
                        packing: copy.packing,
                        file: copy.file.map(|name| name.on_disk()),
                        bytes: copy.bytes,
                        last_read_good: copy.last_read_good,
                    })
                    .collect(),
            })
            .collect()
    }

    /// The list of large files held in memory now.
    pub(super) fn large_list_now(&self) -> Vec<LargeListEntry> {
        Self::large_list_of(&hold(&self.head))
    }

    /// The list of large files named by the journal's head on the disk now, read directly from the
    /// journal file.
    pub(super) fn read_large_list_on_disk(&self) -> Result<Vec<LargeListEntry>, Refusal> {
        let head = self.read_head_on_disk()?;
        Ok(Self::large_list_of(&head))
    }

    /// How the large file `hash` is kept ([`crate::engine::Engine::large_kept`]).
    pub(super) fn large_kept_now(&self, hash: &BlobHash) -> Option<LargeKept> {
        if let Some(entry) = self.large_entry(hash) {
            let kept = |copy: &CopyAt| {
                let read = copy.file.map_or(0, |name| self.cache.last_read_good(&name));
                Some(CopyKept {
                    pair: CopyPair {
                        packing: copy.packing?,
                        place: copy.place,
                    },
                    bytes: copy.bytes,
                    last_read_good: copy.last_read_good.max(read),
                    missing: copy
                        .file
                        .is_some_and(|name| self.cache.counts_missing(&name)),
                })
            };
            return Some(LargeKept {
                plain_bytes: entry.plain_bytes,
                listed: true,
                copies: entry.copies.iter().filter_map(kept).collect(),
            });
        }
        let bytes = self.blobs.len(hash)?;
        Some(LargeKept {
            plain_bytes: bytes,
            listed: false,
            copies: vec![CopyKept {
                pair: CopyPair::AS_STAGED,
                bytes,
                last_read_good: 0,
                missing: false,
            }],
        })
    }

    /// The plain bytes of the large file `hash`: of its FIRST GOOD COPY in the order of its tier, when the list
    /// names it. A copy that does not open, or does not give the content of its hash, counts as missing, and the
    /// next is read; nobody goes looking for bad ones. The copy that answers was hashed whole, so it is marked
    /// read good at the moment last told the store; one that counts as missing is asked after the others. A file
    /// the list does not name is read as it was staged, and is not there (`None`) only when the list still does
    /// not name it after that read.
    pub(super) fn read_large(&self, hash: &BlobHash) -> Result<Option<Vec<u8>>, Refusal> {
        let mut unread = None;
        let mut listed = false;
        // A move may switch the list between the look and the read of a file it then removed: one more look. That
        // holds for a file's FIRST move too, which lists it and removes the bytes as they were staged.
        for _ in 0..2 {
            let Some(entry) = self.large_entry(hash) else {
                listed = false;
                match self.blobs.read(hash)? {
                    Some(plain) => return Ok(Some(plain)),
                    None => continue,
                }
            };
            listed = true;
            let in_memory = entry.copies.iter().any(|copy| copy.file.is_none());
            let counted = |copy: &&CopyAt| {
                copy.file
                    .is_some_and(|name| self.cache.counts_missing(&name))
            };
            let mut copies: Vec<&CopyAt> = entry.copies.iter().collect();
            copies.sort_by_key(counted);
            for copy in copies {
                let Some(name) = copy.file else {
                    if let Some(held) = crate::engine::read_lock(&self.held_large).get(&hash.0) {
                        return Ok(Some(held.to_vec()));
                    }
                    continue;
                };
                match read_pieces(self.files.as_ref(), &self.key, name, hash) {
                    Ok(plain) => {
                        if in_memory {
                            let mut held = crate::engine::write_lock(&self.held_large);
                            if let Some(live) = self.large_entry(hash) {
                                if live.copies.iter().any(|c| c.file == Some(name)) {
                                    self.cache.read_good(name);
                                }
                                if live.copies.iter().any(|c| c.file.is_none()) {
                                    held.insert(hash.0, Arc::new(plain.clone()));
                                }
                            }
                        } else if self
                            .large_entry(hash)
                            .is_some_and(|live| live.copies.iter().any(|c| c.file == Some(name)))
                        {
                            self.cache.read_good(name);
                        }
                        return Ok(Some(plain));
                    }
                    Err(why) => {
                        self.cache.count_missing(name);
                        unread = Some(why);
                    }
                }
            }
        }
        if !listed {
            return Ok(None);
        }
        // No copy of the list opens. A move cut before it removed the bytes as they were staged left them.
        if let Ok(Some(plain)) = self.blobs.read(hash) {
            return Ok(Some(plain));
        }
        Err(match unread {
            Some(why) => why.to_a_writer(),
            None => damaged(format!(
                "the large bytes {} have no copy that opens",
                &hash.to_hex()[..12]
            )),
        })
    }

    /// Puts a journal whose head carries the next list of large files (computed under `self.writing`
    /// from the current head's list), and every record of the journal as it is, in place of the
    /// journal: the one step that switches the list of large files. Returns `Ok(None)` without
    /// writing when `next` signals no change. No record is written again under another number, none
    /// is lost, and no file of rows changes.
    fn switch_large_with<T>(
        &self,
        step: Option<CompactionStep>,
        next: impl FnOnce(&[LargeListed]) -> Option<(Vec<LargeListed>, T)>,
    ) -> Result<Option<T>, Refusal> {
        self.switch_head_with(step, |before| {
            let (large, carried) = next(&before.large)?;
            let head = ListHead {
                large,
                ..before.clone()
            };
            Some((head, carried))
        })
    }

    /// Puts a journal whose head is the next head (computed under `self.writing` from the current one), and
    /// every record of the journal as it is, in place of the journal. The next head counts one generation up and
    /// carries the marks of good reads. `Ok(None)` without writing when `next` signals no change.
    fn switch_head_with<T>(
        &self,
        step: Option<CompactionStep>,
        next: impl FnOnce(&ListHead) -> Option<(ListHead, T)>,
    ) -> Result<Option<T>, Refusal> {
        let _writing = hold(&self.writing);
        self.seam.alive()?;
        if hold(&self.tail).is_some() {
            let why =
                "the list of large files switches only while no compaction runs beside the writer";
            return Err(Refusal::new(words::IO, why));
        }
        let Head::List(before) = hold(&self.head).clone() else {
            let why = "a large file moves once the journal's head names a list";
            return Err(Refusal::new(words::IO, why));
        };
        let Some((mut head, carried)) = next(&*before) else {
            return Ok(None);
        };
        head.generation = before.generation + 1;
        self.good_reads_into(&mut head);
        let journal = self.files.read(JOURNAL_FILE);
        let journal = journal.map_err(|e| io("read the journal", e))?;
        let journal = journal.unwrap_or_default();
        let Frame::Whole { end, .. } = frame_at(&journal, 0) else {
            return Err(damaged("the head of the journal cannot be read"));
        };
        let mut fresh = frame_of(&self.key.seal(0, &head.plain()));
        fresh.extend_from_slice(&journal[end..]);
        self.wrote(
            "write the fresh journal",
            self.files.write_new(JOURNAL_TMP, &fresh),
        )?;
        if let Some(step) = step {
            self.seam.reached(step)?;
        }
        let renamed = self.files.rename(JOURNAL_TMP, JOURNAL_FILE);
        self.wrote("put the fresh journal in place", renamed)?;
        *hold(&self.head) = Head::List(Box::new(head));
        // An append after the switch lands in the journal that has the name now; a commit acknowledged before
        // the folder is flushed could be lost with the rename, so a failure here stops the store.
        self.wrote("flush the store's folder", self.files.flush_folder(""))?;
        Ok(Some(carried))
    }

    /// THE ONE WAY TO MOVE ([`crate::engine::Engine::move_large`]), what a merge is already: every copy of the
    /// new pairs is written whole under a temporary name, takes its own name, is READ BACK AND HASHED, then the
    /// journal's head is SWITCHED to name them, and only then the old bytes are REMOVED. Stopped before the switch,
    /// the list and every old byte are as they were and the next open removes what was written; stopped after it,
    /// the list names the new copies and the next open removes the old bytes. It holds no write back: no record
    /// is written, and the journal's own are carried as they are.
    pub(super) fn move_large_now(&self, job: MoveLarge<'_>) -> Result<LargeMoved, Refusal> {
        self.seam.alive()?;
        let MoveLarge {
            hash,
            pairs,
            at,
            names,
        } = job;
        if hold(&self.tail).is_some() {
            let why = "a large file moves only while no compaction runs beside the writer";
            return Err(Refusal::new(words::IO, why));
        }
        if !matches!(&*hold(&self.head), Head::List(_)) {
            let why = "a large file moves once the journal's head names a list";
            return Err(Refusal::new(words::IO, why));
        }
        let before = self.large_kept_now(hash);
        let Some(plain) = self.read_large(hash)? else {
            let why = format!("the large bytes {} are not kept here", &hash.to_hex()[..12]);
            return Err(Refusal::new(words::BLOB_MISSING, why));
        };
        self.seam.reached(CompactionStep::ImageSealed)?;
        let files = self.files.as_ref();
        // What was written of a move that ends before its switch goes: no list names it.
        let give_up = |written: &[FileWritten]| {
            for copy in written {
                let _ = files.remove(&copy.name.tmp_on_disk());
                let _ = files.remove(&copy.name.on_disk());
            }
        };
        let mut copies = Vec::with_capacity(pairs.len());
        let mut written: Vec<FileWritten> = Vec::new();
        for pair in pairs {
            if pair.place == CopyPlace::Memory {
                copies.push(CopyAt {
                    place: CopyPlace::Memory,
                    packing: Some(pair.packing),
                    file: None,
                    bytes: plain.len() as u64,
                    last_read_good: at,
                });
                continue;
            }
            let wrote = names()
                .and_then(|name| write_pieces(files, &self.key, name, &pair.packing, &plain));
            match wrote {
                Ok(copy) => {
                    copies.push(CopyAt {
                        place: CopyPlace::Folder,
                        packing: Some(pair.packing),
                        file: Some(copy.name),
                        bytes: copy.bytes,
                        last_read_good: at,
                    });
                    written.push(copy);
                }
                Err(refusal) => {
                    give_up(&written);
                    return Err(refusal);
                }
            }
        }
        if written.is_empty() {
            let why = "a large file keeps a copy in the folder: nothing is kept in memory alone";
            return Err(Refusal::new(words::IO, why));
        }
        self.seam.reached(CompactionStep::ImagePartWritten)?;
        self.seam.reached(CompactionStep::ImageWritten)?;
        for copy in &written {
            let good = put_in_place(files, copy).and_then(|()| {
                let read = read_pieces(files, &self.key, copy.name, hash);
                read.map(drop).map_err(|unread| unread.to_a_writer())
            });
            if let Err(refusal) = good {
                give_up(&written);
                return Err(refusal);
            }
        }
        self.seam.reached(CompactionStep::ImageInPlace)?;
        let old = self
            .switch_large_with(Some(CompactionStep::LogWritten), |current| {
                let old = current.iter().find(|listed| listed.hash == hash.0).cloned();
                let mut large: Vec<LargeListed> = current
                    .iter()
                    .filter(|listed| listed.hash != hash.0)
                    .cloned()
                    .collect();
                large.push(LargeListed {
                    hash: hash.0,
                    plain_bytes: plain.len() as u64,
                    copies: copies.clone(),
                });
                large.sort_by(|a, b| a.hash.cmp(&b.hash));
                Some((large, old))
            })?
            .flatten();
        match copies.iter().any(|copy| copy.file.is_none()) {
            true => {
                drop(crate::engine::write_lock(&self.held_large).insert(hash.0, Arc::new(plain)))
            }
            false => drop(crate::engine::write_lock(&self.held_large).remove(&hash.0)),
        }
        self.seam.reached(CompactionStep::LogInPlace)?;
        // The old bytes go: the file as it was staged, and the copies the list named before.
        self.blobs.remove(hash).inspect_err(|_| self.seam.stop())?;
        self.wrote(
            "flush the folder of large bytes",
            self.files.flush_folder(BLOB_FOLDER),
        )?;
        for copy in old.iter().flat_map(|old| &old.copies) {
            if let Some(name) = copy.file {
                self.cache.forget(name);
                let removed = self.files.remove(&name.on_disk());
                self.wrote("remove an old copy of a large file", removed)?;
            }
        }
        self.wrote("flush the store's folder", self.files.flush_folder(""))?;
        self.seam.reached(CompactionStep::OldImageRemoved)?;
        let in_folder = |kept: &LargeKept| -> u64 {
            let folder = |copy: &&CopyKept| copy.pair.place == CopyPlace::Folder;
            kept.copies
                .iter()
                .filter(folder)
                .map(|copy| copy.bytes)
                .sum()
        };
        Ok(LargeMoved {
            bytes_before: before.as_ref().map_or(0, in_folder),
            bytes: written.iter().map(|copy| copy.bytes).sum(),
        })
    }

    /// Drops every entry of `hashes` from the journal's head on the disk FIRST (durable), and ONLY
    /// THEN removes its copies from memory and from the folder: what an erase, a scrub, an open's
    /// sweep and the commit that drops the last use do, so no copy the head on the disk names is
    /// ever removed. Writes no head when the list names none of `hashes`.
    pub(super) fn remove_large_many(&self, hashes: &[BlobHash]) -> Result<(), Refusal> {
        if hashes.is_empty() || !hashes.iter().any(|hash| self.lists_large(hash)) {
            return Ok(());
        }
        let Some(dropped) = self.switch_large_with(None, |current| {
            let (dropped, keep): (Vec<LargeListed>, Vec<LargeListed>) = current
                .iter()
                .cloned()
                .partition(|entry| hashes.iter().any(|hash| hash.0 == entry.hash));
            (!dropped.is_empty()).then_some((keep, dropped))
        })?
        else {
            return Ok(());
        };
        {
            let mut held = crate::engine::write_lock(&self.held_large);
            for entry in &dropped {
                held.remove(&entry.hash);
            }
        }
        for copy in dropped.iter().flat_map(|entry| &entry.copies) {
            if let Some(name) = copy.file {
                self.cache.forget(name);
                let removed = self.files.remove(&name.on_disk());
                self.wrote("remove a copy of large bytes", removed)?;
            }
        }
        self.wrote("flush the store's folder", self.files.flush_folder(""))
    }

    /// True when at least one copy `entry` names in the folder is there and reads whole with its hash.
    fn has_good_copy(&self, entry: &LargeListed) -> bool {
        let (files, hash) = (self.files.as_ref(), BlobHash(entry.hash));
        entry
            .copies
            .iter()
            .filter_map(|copy| copy.file)
            .any(|name| {
                files.exists(&name.on_disk()).unwrap_or(false)
                    && read_pieces(files, &self.key, name, &hash).is_ok()
            })
    }

    /// At open: every large file of the list that no row uses leaves the head on the disk FIRST
    /// (durable), and only then do its copies go. An entry a row uses is NEVER dropped here: a copy
    /// that is missing or does not open is damage or a place that is away, never a reason to remove
    /// or drop anything. Gives the large files in use that lie as they were staged BESIDE a copy of
    /// the list that is there and READS GOOD: of those alone the staged file is spare (a move cut
    /// after its switch left it). Where no listed copy reads good, neither the staged file nor any
    /// copy nor the entry goes.
    pub(super) fn sweep_large(
        &self,
        in_use: &dyn Fn(&BlobHash) -> Result<bool, Refusal>,
    ) -> Result<Vec<BlobHash>, Refusal> {
        let (mut unused, mut spare) = (Vec::new(), Vec::new());
        for entry in &self.large_entries() {
            let hash = BlobHash(entry.hash);
            if !in_use(&hash)? {
                unused.push(hash);
                continue;
            }
            // Only beside a staged file is a copy read whole: every other open reads none.
            if self.blobs.has(&hash) && self.has_good_copy(entry) {
                spare.push(hash);
            }
        }
        self.remove_large_many(&unused)?;
        Ok(spare)
    }
}

/// Removes what an interrupted compaction left: temporary files, images no head names, and
/// files of pages no head names.
pub(super) fn is_leftover(head: &Head, name: &str) -> bool {
    use crate::pages::carry_over::{IMAGE_PREFIX, image_file};
    let named = match head {
        Head::Image(head) if head.generation > 0 => Some(image_file(head.generation)),
        _ => None,
    };
    let image = name.starts_with(IMAGE_PREFIX) && Some(name) != named.as_deref();
    name == JOURNAL_TMP || image || !head.names_pages(name)
}

#[cfg(test)]
mod segment_tests {
    use super::{CompactionStep, CopyPacking, FileName, JOURNAL_TMP, Refusal, RowKey, TextsMoved};
    use crate::tests::{JOURNAL, K, commit, key, place, put, value};
    use crate::{Batch, Draft, PackCodec, StopAfter, Store, View, WriteHandle, unpack, words};
    use core_rows::scope::Moment;
    use core_secret::FileKey;
    use std::fs;
    use std::sync::Arc;

    const SEAL: u64 = 6 * 1024;
    const MAX: u64 = 8 * 1024;
    const ROWS: [(&str, usize); 4] = [("a", 4096), ("b", 4096), ("c", 4096), ("d", 4096)];

    fn cold() -> CopyPacking {
        CopyPacking::new(PackCodec::Plain, 0, 1024, true).unwrap()
    }

    fn add(w: &mut WriteHandle, rows: &[(&str, usize)]) -> Vec<RowKey> {
        let mut batch = Batch::new();
        for &(name, size) in rows {
            let bytes = vec![name.as_bytes()[0]; size];
            batch = batch.put(Draft::new(key(name), K, place(), bytes));
        }
        commit(w, batch);
        rows.iter().map(|(name, _)| key(name)).collect()
    }

    fn pack(
        w: &mut WriteHandle,
        keys: &[RowKey],
        copies: &[CopyPacking],
    ) -> Result<TextsMoved, Refusal> {
        w.move_texts_to_with_segment_limits(keys, copies, Moment(2), SEAL, MAX)
    }

    fn check_rows(store: &Store, rows: &[(&str, usize)]) {
        let view = store.snapshot();
        for &(name, size) in rows {
            let row = view.get(&key(name)).unwrap();
            assert_eq!(row.body, vec![name.as_bytes()[0]; size], "{name}");
        }
    }

    fn file(store: &Store, name: &str) -> String {
        store.text_kept(&key(name)).unwrap().file.unwrap()
    }

    #[test]
    fn cold_unit_segments_split_in_slot_order_and_admit_a_single_oversize_body() {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (store, mut w) = JOURNAL.open(dir.path(), &fk);
        let rows = [
            ("d", 8193),
            ("b", 4096),
            ("f", 4096),
            ("a", 4096),
            ("c", 1),
            ("e", 4096),
        ];
        let keys = add(&mut w, &rows);
        // Even bodies which compress to a few bytes count at their full plain length.
        let zstd = CopyPacking::new(PackCodec::Zstd, 1, 1024, true).unwrap();
        assert_eq!(pack(&mut w, &keys, &[zstd]).unwrap().moved, 6);
        let files = store.text_list_on_disk().unwrap().unwrap();
        assert_eq!(files.len(), 4);
        for (segment, names) in files
            .iter()
            .zip([&["a", "b"][..], &["c"], &["d"], &["e", "f"]])
        {
            let mut size = 0;
            for name in names {
                let kept = store.text_kept(&key(name)).unwrap();
                assert_eq!(kept.file, segment.file);
                size += kept.plain_bytes;
            }
            assert!(size <= MAX || (names.len() == 1 && size == MAX + 1));
        }
        check_rows(&store, &rows);
        drop((store, w));
        let (store, _w) = JOURNAL.open(dir.path(), &fk);
        check_rows(&store, &rows);
    }

    #[test]
    fn cold_unit_segments_append_leaves_sealed_files_asleep_and_moves_only_the_tail_and_batch() {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (store, mut w) = JOURNAL.open(dir.path(), &fk);
        let mut keys = add(&mut w, &ROWS);
        keys.extend(add(&mut w, &[("e", 512)]));
        pack(&mut w, &keys, &[cold()]).unwrap();
        let before = store.text_list_on_disk().unwrap().unwrap();
        assert_eq!(before.len(), 3);
        assert!(before[..2].iter().all(|copy| copy.bytes >= SEAL));
        assert!(before[2].bytes < SEAL);
        let late = [("f", 4096), ("g", 2048)];
        keys.extend(add(&mut w, &late));
        w.compact().unwrap();
        let disk = unpack(w.files().unwrap().as_ref(), &fk).unwrap();
        let hot = disk.listed[0].bytes;
        let moved = pack(&mut w, &keys, &[cold()]).unwrap();
        assert_eq!(moved.moved, 3);
        assert_eq!(moved.bytes_before, hot + before[2].bytes);
        let after = store.text_list_on_disk().unwrap().unwrap();
        assert_eq!(after.len(), 3);
        assert_eq!(after[1..], before[..2]);
        assert_ne!(after[0].file, before[2].file);
        for name in ["e", "f", "g"] {
            assert_eq!(Some(file(&store, name)), after[0].file);
        }
        assert_eq!(
            pack(&mut w, &keys, &[cold()]).unwrap(),
            TextsMoved::default()
        );

        // Neither move even loaded the sealed pages. Opening a wakes only b, not c or d.
        let opened = || store.pages_held().unwrap().body_pieces_opened;
        let start = opened();
        check_rows(&store, &ROWS[..1]);
        assert_eq!(opened(), start + 1);
        assert_eq!(store.wake_units().unwrap(), 1);
        check_rows(&store, &ROWS[1..]);
        assert_eq!(opened(), start + 4);
        check_rows(&store, &late);
    }

    #[test]
    fn cold_unit_segments_small_append_and_separate_tiny_tails_consolidate() {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (store, mut w) = JOURNAL.open(dir.path(), &fk);
        let mut keys = add(&mut w, &[("a", 512)]);
        pack(&mut w, &keys, &[cold()]).unwrap();
        keys.extend(add(&mut w, &[("b", 512)]));
        assert_eq!(pack(&mut w, &keys, &[cold()]).unwrap().moved, 2);
        assert_eq!(store.text_list_on_disk().unwrap().unwrap().len(), 1);
        let more = add(&mut w, &[("c", 512)]);
        pack(&mut w, &more, &[cold()]).unwrap();
        assert_eq!(store.text_list_on_disk().unwrap().unwrap().len(), 2);
        keys.extend(more);
        assert_eq!(pack(&mut w, &keys, &[cold()]).unwrap().moved, 3);
        assert_eq!(store.text_list_on_disk().unwrap().unwrap().len(), 1);
        check_rows(&store, &[("a", 512), ("b", 512), ("c", 512)]);
    }

    #[test]
    fn cold_unit_segments_edit_and_erase_rewrite_only_the_affected_segment() {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (store, mut w) = JOURNAL.open(dir.path(), &fk);
        let rows = [
            ("a", 2048),
            ("b", 2048),
            ("c", 4096),
            ("d", 8192),
            ("e", 8192),
        ];
        let keys = add(&mut w, &rows);
        pack(&mut w, &keys, &[cold()]).unwrap();
        let first = file(&store, "c");
        let siblings = [file(&store, "d"), file(&store, "e")];
        let erased = [b'b'; 32];
        let before = unpack(w.files().unwrap().as_ref(), &fk).unwrap();
        assert!(before.holds(&erased));
        let since = store.snapshot().seq();
        commit(&mut w, put("a", "edited").delete(key("b")));
        w.compact_erasing(since).unwrap();
        assert_ne!(file(&store, "c"), first);
        assert!(!dir.path().join(first).exists());
        assert_eq!(pack(&mut w, &keys, &[cold()]).unwrap().moved, 2);
        let disk = unpack(w.files().unwrap().as_ref(), &fk).unwrap();
        assert_eq!(disk.unopened, 0);
        assert!(!disk.holds(&erased));
        assert!(!disk.holds(&[b'a'; 32]));
        drop((store, w));
        let (store, _w) = JOURNAL.open(dir.path(), &fk);
        assert_eq!(value(&store.snapshot(), "a").as_deref(), Some("edited"));
        assert!(store.snapshot().get(&key("b")).is_none());
        assert_eq!([file(&store, "d"), file(&store, "e")], siblings);
        check_rows(&store, &rows[2..]);
    }

    #[test]
    fn cold_unit_segments_every_crash_reopens_with_all_or_none_and_no_orphans() {
        for (i, step) in CompactionStep::ALL.into_iter().enumerate() {
            let dir = tempfile::tempdir().unwrap();
            let fk = Arc::new(FileKey::generate());
            let (store, mut w) = JOURNAL.open(dir.path(), &fk);
            let keys = add(&mut w, &ROWS);
            w.compact().unwrap();
            assert!(w.stop_after_compaction_step(i + 1));
            let err = pack(&mut w, &keys, &[cold()]).unwrap_err();
            assert_eq!(err.word, words::STOPPED, "{step:?}");
            drop((store, w));

            let (store, w) = JOURNAL.open(dir.path(), &fk);
            let count = match step {
                CompactionStep::LogInPlace | CompactionStep::OldImageRemoved => 2,
                _ => 0,
            };
            assert_eq!(
                store.text_list_on_disk().unwrap().unwrap().len(),
                count,
                "{step:?}"
            );
            check_rows(&store, &ROWS);
            let files = w.files().unwrap();
            let disk = unpack(files.as_ref(), &fk).unwrap();
            assert_eq!(disk.unopened, 0, "{step:?}");
            assert!(disk.unlisted.is_empty(), "{step:?}: {:?}", disk.unlisted);
            assert!(!files.exists(JOURNAL_TMP).unwrap());
            assert!(!files.list("").unwrap().iter().any(|f| f.ends_with(".tmp")));
        }
    }

    #[test]
    fn cold_unit_segments_repair_replaces_both_copies_of_only_the_incomplete_segment() {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (store, mut w) = JOURNAL.open(dir.path(), &fk);
        let keys = add(&mut w, &ROWS);
        let copies = [
            cold(),
            CopyPacking::new(PackCodec::Zstd, 1, 1024, true).unwrap(),
        ];
        pack(&mut w, &keys, &copies).unwrap();
        let sibling = store.text_kept(&key("a")).unwrap().files;
        let repair = store.text_kept(&key("c")).unwrap().files;
        assert_eq!(store.text_list_on_disk().unwrap().unwrap().len(), 4);
        drop((store, w));
        fs::remove_file(dir.path().join(&repair[0])).unwrap();

        let (store, mut w) = JOURNAL.open(dir.path(), &fk);
        assert!(store.text_kept(&key("c")).unwrap().copies[0].missing);
        check_rows(&store, &ROWS);
        assert_eq!(pack(&mut w, &keys, &copies).unwrap().moved, 2);
        drop((store, w));
        let (store, _w) = JOURNAL.open(dir.path(), &fk);
        assert_eq!(store.text_kept(&key("a")).unwrap().files, sibling);
        let repaired = store.text_kept(&key("c")).unwrap();
        assert_eq!(repaired.files.len(), 2);
        assert!(repaired.files.iter().all(|name| !repair.contains(name)));
        assert!(repaired.copies.iter().all(|copy| !copy.missing));
        check_rows(&store, &ROWS);
    }

    #[test]
    fn cold_unit_segments_damage_in_a_later_copy_abandons_the_whole_move() {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (store, mut w) = JOURNAL.open(dir.path(), &fk);
        let rows = [("a", 8192), ("b", 8192), ("c", 8192)];
        let keys = add(&mut w, &rows);
        w.compact().unwrap();
        let files = w.files().unwrap().clone();
        let before = unpack(files.as_ref(), &fk).unwrap();
        // A row file, then two copies per segment. While naming the next file, damage a
        // body page in the second copy of segment two, leaving its index intact.
        let path = dir.path().join(FileName([5; 16]).tmp_on_disk());
        let mut n = 0;
        w.name_files_by(Box::new(move || {
            n += 1;
            if n == 6 {
                let mut bytes = fs::read(&path).unwrap();
                let middle = bytes.len() / 2;
                bytes[middle] ^= 1;
                fs::write(&path, bytes).unwrap();
            }
            [n; 16]
        }));
        let err = pack(&mut w, &keys, &[cold(), cold()]).unwrap_err();
        assert_eq!(err.word, words::DAMAGED);
        let after = unpack(files.as_ref(), &fk).unwrap();
        assert_eq!(after.generation, before.generation);
        assert!(after.unlisted.is_empty());
        assert!(!files.list("").unwrap().iter().any(|f| f.ends_with(".tmp")));
        check_rows(&store, &rows);
    }

    #[test]
    fn cold_unit_segments_plain_seal_compressed_repeat_and_append_leave_sealed_files_asleep() {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (store, mut w) = JOURNAL.open(dir.path(), &fk);
        let zstd = CopyPacking::new(PackCodec::Zstd, 1, 1024, true).unwrap();
        let mut keys = add(&mut w, &ROWS);
        keys.extend(add(&mut w, &[("e", 512)]));
        pack(&mut w, &keys, &[zstd]).unwrap();
        let before = store.text_list_on_disk().unwrap().unwrap();
        assert_eq!(before.len(), 3);
        assert!(before.iter().all(|copy| copy.bytes < SEAL));

        let opened = || store.pages_held().unwrap().body_pieces_opened;
        let start = opened();
        assert_eq!(pack(&mut w, &keys, &[zstd]).unwrap(), TextsMoved::default());
        assert_eq!(store.text_list_on_disk().unwrap().unwrap(), before);
        assert_eq!(opened(), start);

        let late = [("f", 2048)];
        keys.extend(add(&mut w, &late));
        w.compact().unwrap();
        let disk = unpack(w.files().unwrap().as_ref(), &fk).unwrap();
        let hot = disk.listed[0].bytes;
        let moved = pack(&mut w, &keys, &[zstd]).unwrap();
        assert_eq!(moved.moved, 2);
        assert_eq!(moved.bytes_before, hot + before[2].bytes);
        let after = store.text_list_on_disk().unwrap().unwrap();
        assert_eq!(after.len(), 3);
        assert_eq!(after[1..], before[..2]);
        assert_ne!(after[0].file, before[2].file);
        for name in ["e", "f"] {
            assert_eq!(Some(file(&store, name)), after[0].file);
        }
        assert_eq!(opened(), start);

        // Neither move loaded the sealed zstd segments. Opening a wakes only b, not c or d.
        check_rows(&store, &ROWS[..1]);
        assert_eq!(opened(), start + 1);
        assert_eq!(store.wake_units().unwrap(), 1);
        check_rows(&store, &ROWS[1..]);
        assert_eq!(opened(), start + 4);
        check_rows(&store, &[("e", 512), ("f", 2048)]);
    }

    #[test]
    fn cold_unit_segments_plain_seal_zstd_split_repeat_is_noop() {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (store, mut w) = JOURNAL.open(dir.path(), &fk);
        let rows = [
            ("d", 8193),
            ("b", 4096),
            ("f", 4096),
            ("a", 4096),
            ("c", 1),
            ("e", 4096),
        ];
        let keys = add(&mut w, &rows);
        let zstd = CopyPacking::new(PackCodec::Zstd, 1, 1024, true).unwrap();
        assert_eq!(pack(&mut w, &keys, &[zstd]).unwrap().moved, 6);
        let before = store.text_list_on_disk().unwrap().unwrap();
        assert_eq!(before.len(), 4);
        assert!(before.iter().all(|copy| copy.bytes < SEAL));

        let opened = || store.pages_held().unwrap().body_pieces_opened;
        let start = opened();
        assert_eq!(pack(&mut w, &keys, &[zstd]).unwrap(), TextsMoved::default());
        assert_eq!(store.text_list_on_disk().unwrap().unwrap(), before);
        assert_eq!(opened(), start);

        // Sealed segments ({a, b}, {d}, {e, f}) stayed asleep; only c was probed as the unsealed tail.
        check_rows(&store, &rows);
        assert_eq!(opened(), start + 5);
    }

    #[test]
    fn cold_unit_segments_plain_seal_unsealed_pair_over_max_repeat_is_noop() {
        let dir = tempfile::tempdir().unwrap();
        let fk = Arc::new(FileKey::generate());
        let (store, mut w) = JOURNAL.open(dir.path(), &fk);
        let rows = [("a", 5 * 1024), ("b", 5 * 1024)];
        let keys = add(&mut w, &rows);
        let zstd = CopyPacking::new(PackCodec::Zstd, 1, 1024, true).unwrap();
        assert_eq!(pack(&mut w, &keys, &[zstd]).unwrap().moved, 2);
        let before = store.text_list_on_disk().unwrap().unwrap();
        assert_eq!(before.len(), 2);
        assert!(before.iter().all(|copy| copy.bytes < SEAL));

        // Even with CompactionStep::ImageSealed armed, the exact-partition guard returns early.
        assert!(w.stop_after_compaction_step(1));
        assert_eq!(pack(&mut w, &keys, &[zstd]).unwrap(), TextsMoved::default());
        assert_eq!(store.text_list_on_disk().unwrap().unwrap(), before);
        check_rows(&store, &rows);
    }
}
