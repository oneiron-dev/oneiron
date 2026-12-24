//! What the journal engine keeps in files of pages (row `a-vault-is-larger-than-its-memory`): the
//! head of a journal that names a list of them, the compaction that writes one new file with
//! what changed since the last (and may take a few of the newest files along into it), the file
//! of the words, and the rewrite of files for an erase.

use super::{JOURNAL_FILE, JOURNAL_TMP, JournalEngine, frame_of};
use crate::engine::{CompactionStep, LogHead, hold};
use crate::kinds::KindDecl;
use crate::pages::cache::Memory;
use crate::pages::file::{
    Entry, FILE_PREFIX, FileName, Held, Packing, Slot, Unread, Written as FileWritten,
    put_in_place, write_run,
};
use crate::pages::merge::{Merge, Run};
use crate::pages::stand::{Lying, Open, Stand};
use crate::pages::{List, Listed, PART_FEED, PART_ROWS, entry_at};
use crate::state::over::Written;
use crate::state::{Cursor, State};
use crate::word_rows::Words;
use crate::words;
use core_base::register::{Name, Refusal};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, Weak};

const LIST_HEAD_TEXT: &[u8] = b"core-store list head";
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
    name: FileName,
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

    pub fn read(plain: &[u8]) -> Option<ListHead> {
        let head: ListHead = postcard::from_bytes(plain.strip_prefix(LIST_HEAD_TEXT)?).ok()?;
        (head.first_record >= 1).then_some(head)
    }

    /// True when the head names the file `name`.
    pub fn names(&self, name: &FileName) -> bool {
        let words = self.words.as_ref().is_some_and(|words| words.name == *name);
        words || self.rows.names(name) || self.made.names(name)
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
    rows_taken: usize,
    made_taken: usize,
}

/// What a compaction left.
pub(crate) struct Flushed {
    pub stand: Arc<Stand>,
    /// The bytes of the files it wrote.
    pub bytes: u64,
    /// The files it took along into the one it wrote.
    pub merged: u64,
}

/// One erase, on a store whose newest changes are all in its files: every file that holds an
/// older version of a slot changed after the commit `since`, or a mark "gone" made after it
/// that hides nothing any more, is written again without them.
pub(crate) struct Erase<'a> {
    pub since: u64,
    pub stand: &'a Arc<Stand>,
    pub facts: HeadFacts,
    pub first_record: u64,
    /// Draws the name of each file written again.
    pub names: &'a mut dyn FnMut() -> Result<FileName, Refusal>,
    /// Publishes each switched list to the store's moment as soon as the journal names it, so a
    /// failure on a later file never leaves the store standing on a list naming a removed file.
    pub publish: &'a mut dyn FnMut(Arc<Stand>),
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
            name: lying.listed.name,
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
                    self.cache.forget(item.name);
                    self.wrote(
                        "remove a doomed file of pages",
                        self.files.remove(&item.name.on_disk()),
                    )?;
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
            if entry.held == Held::Gone {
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

    /// Writes the file of the words whole under its temporary name: every row the words stand
    /// for, as a store writes them, and beside them what an open would else read from the rows
    /// of the vault to count them ([`Words::sides`]). None for a vault with no words.
    fn write_words(&self, words: &Words, name: FileName) -> Result<Option<FileWritten>, Refusal> {
        let mut rows = words.written();
        rows.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let rows = rows.iter().map(|(key, which)| {
            let (row, seq) = words.row_written(*which);
            let slot = Slot {
                part: PART_ROWS,
                table: key.table.clone(),
                key: key.key.clone(),
            };
            (
                slot,
                Entry {
                    seq,
                    held: Held::Row(row),
                },
            )
        });
        let side = |(part, table, key, bytes): (u8, Name, Vec<u8>, Vec<u8>)| {
            (
                Slot { part, table, key },
                Entry {
                    seq: 0,
                    held: Held::Bytes(bytes),
                },
            )
        };
        let mut sides: Vec<(Slot, Entry)> = words.sides().into_iter().map(side).collect();
        sides.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        let mut run = rows.chain(sides).map(Ok);
        let packing = Packing::of(self.compress.load(Ordering::SeqCst));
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
        let name = |name: &Name| name.as_str().to_string();
        Ok(ListHead {
            generation: hold(&self.head).generation() + 1,
            first_record,
            seq: facts.seq,
            pruned_through: facts.pruned_through,
            cursors: facts.cursors.clone(),
            kinds,
            rows: list(&stand.rows),
            made: list(&stand.made),
            words: stand.words.as_ref().map(|words| words.listed.clone()),
            indexes: facts
                .indexes
                .iter()
                .map(|(index, table)| (name(index), name(table)))
                .collect(),
            superseded,
        })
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
        let (rows_new, rows_taken) = match job.written.holds_rows() || again(&old.rows) {
            true => self.write_one(
                &old.rows,
                job.written.run(),
                rows_name,
                false,
                (job.facts.pruned_through, job.all, 0),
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
            )?,
            false => (None, 0),
        };
        let words_new = self.write_words(job.words, words_name)?;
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
            rows_taken,
            made_taken,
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
            rows_taken,
            made_taken,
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
        let lying = |written: &FileWritten| {
            Arc::new(Lying::new(&self.files, &self.cache, Listed::here(written)))
        };
        let stand = Arc::new(Stand {
            files: self.files.clone(),
            key: self.key.clone(),
            cache: self.cache.clone(),
            rows: with_new(&rows_new, &old.rows[rows_taken..])?,
            made: with_new(&made_new, &old.made[made_taken..])?,
            words: words_new.as_ref().map(lying),
        });
        let was = matches!(&before, Head::List(head) if head.superseded);
        let older = |new: &Option<FileWritten>, rest: &[Arc<Open>]| {
            !rest.is_empty() && (was || new.is_some())
        };
        let superseded =
            older(&rows_new, &old.rows[rows_taken..]) || older(&made_new, &old.made[made_taken..]);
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
        if let Some(words) = &old.words {
            match job.at_once {
                true => self.wrote("remove the old file of the words", words.remove_now())?,
                false => self.doom_file(words),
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

    /// True when the file at `at` of `listed` (newest first) holds what an erase since the
    /// commit `since` takes out: an entry of a slot that a newer file changed after `since`, or
    /// a mark "gone" made after `since` that hides nothing in the files older than it.
    fn holds_old(&self, listed: &[Arc<Open>], at: usize, since: u64) -> Result<bool, Unread> {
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
            if fresh_mark && !self.held_below(&listed[at + 1..], &slot)? {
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
        listed: &[Arc<Open>],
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
            Ok(entry.held != Held::Gone || self.held_below(older, slot)?)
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
                if !self.holds_old(&listed, at, job.since).map_err(refused)? {
                    continue;
                }
                let name = (job.names)()?;
                let pruned = job.facts.pruned_through;
                let written = self.write_without(&listed, at, name, pruned)?;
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
                });
                let head = self.head_of(&job.facts, job.first_record, &after, was)?;
                self.switch_to(head, true)?;
                (job.publish)(after.clone());
                self.wrote("remove a file of pages", listed[at].lying.remove_now())?;
                self.wrote("flush the store's folder", self.files.flush_folder(""))?;
                bytes += written.as_ref().map_or(0, |written| written.bytes);
                written_again += 1;
                stand = after;
            }
        }
        self.remove_doomed()?;
        self.wrote("flush the store's folder", self.files.flush_folder(""))?;
        Ok(Erased {
            stand,
            bytes,
            files: written_again,
        })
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
