//! The door: [`Store`], [`WriteHandle`] and [`Snapshot`], the same over either engine.

use crate::engine::{CommitStep, Engine, MemoryEngine, Opened, Room, hold, phase};
use crate::files::{FolderFiles, StoreFiles};
use crate::journal::JournalEngine;
use crate::kinds::KindDecl;
use crate::life::{CHANGE_LIFE, ChangeMove, ChangeState, STORE_LIFE, StoreMove, StoreState};
use crate::rows::{Made, Rows};
use crate::shared::SharedMap;
use crate::snapshot_slot::PublishedState;
use crate::journal::paged::{Erase, Flush, HeadFacts, MoveLarge, MoveTexts, Old};
use crate::pages::packing::{
    CopyKept, CopyPacking, CopyPair, CopyPlace, LargeKept, LargeListCopy, LargeListEntry,
    LargeMoved, TextKept, TextsMoved,
};
use crate::pages::cache::{Counted as PagesHeld, Memory};
use crate::pages::file::FileName;
use crate::pages::stand::{Fault, Stand};
use crate::state::over::{BlobRows, BlobUses, Indexed, Lower, Markers};
use crate::state::{Cursor, Filed, MarkerKey, Record, State};
use crate::carriers::{Carrier, Scrubbed};
use crate::constraints::Relaxed;
use crate::{
    BlobHash, BlobUploadFinished, Change, Committed, FeedEntry, Marker, Op, Row, RowKey, View,
    WholeView, words,
};
use core_rows::store::RowIndex;
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal, Register};
use core_rows::scope::Moment;
use core_rows::time::{ReadKind, ReadSpan, Step, StepHandle, StepObserver};
use core_secret::{CommitProof, CommitWitness, CommitWitnessKey, FileKey, committed_body_digest};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use crate::engine::CompactionStep;
use std::sync::{Arc, Mutex};

pub use crate::state::FeedPage;
pub use group::DEFAULT_READ_WAIT;
use group::Tail;
pub use whole_count::{TableCount, UnreadTables, WholeCount};

mod group;
#[cfg(test)]
mod tests_t2_hardening;
mod whole_count;

/// What a store and its write handle share: the moment readers see, the engine, and the journal's tail with the
/// commits that wait for it ([`group`]). A writer takes the tail before the moment, never the other way.
struct Inner {
    state: PublishedState,
    engine: Box<dyn Engine>,
    tail: Mutex<Tail>,
    /// Last durable sequence while a group waits; otherwise the published sequence is durable.
    durable_limit: std::sync::atomic::AtomicU64,
    /// The erase epoch, independent of both the commit number and publication epoch.
    erased: Arc<std::sync::atomic::AtomicU64>,
    /// The reads of the files that could not be given, of every snapshot this store lent ([`Store::unread_since`]).
    unread: Arc<crate::pages::stand::Unreads>,
}

impl Inner {
    /// Loads the latest published immutable `Arc<State>` without blocking concurrent readers.
    fn load_state(&self) -> Arc<State> {
        self.state.load()
    }

    /// Loads the latest published immutable `Arc<State>` together with its monotonic epoch.
    fn load_state_with_epoch(&self) -> (u64, Arc<State>) {
        self.state.load_with_epoch()
    }

    /// Publishes a newly committed `State` into the double-buffered epoch slot.
    fn publish(&self, next: State) -> u64 {
        self.state.publish(next)
    }

    /// The moment readers see now, with a fault cell of its own so a read on one moment never
    /// poisons a later one.
    fn now(&self) -> State {
        self.load_state().with_own_fault()
    }

    /// The moment readers see now, with a fresh fault cell of its own that also tells the store's
    /// counter ([`Store::unread_since`]).
    fn now_telling(&self) -> State {
        self.load_state().with_fault(&Fault::telling(&self.unread))
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        // The move "close": reads under way keep their moments (a snapshot holds its own maps);
        // the engine's writer lock goes when the engine is dropped right after this.
        let _ = STORE_LIFE.go(StoreState::Open, StoreMove::Close, StoreState::Closed);
    }
}

/// One call of the write handle that commits or compacts. When it ends, by any path, the store's
/// files are told ([`crate::StoreFiles::call_ended`]): a stop armed for a step the call never
/// reached (it refused, or had nothing to write) must not cut the call after it.
struct WritingCall(Arc<Inner>);

impl Drop for WritingCall {
    fn drop(&mut self) {
        self.0.engine.seam().call_ended();
    }
}

/// The store of one vault on one machine. Cheap to clone; every clone reads the same store.
#[derive(Clone)]
pub struct Store {
    inner: Arc<Inner>,
}

/// The mode a store opened in ([`Store::open_on_as`]): the writer with its one write handle, or a
/// reader beside the writer with none.
pub enum OpenedAs {
    Writer(Store, WriteHandle),
    Reader(Store),
}

/// The one write handle of an open store. Not `Clone`: whoever opened the store holds it, and
/// that is the Gate.
pub struct WriteHandle {
    inner: Arc<Inner>,
    /// The bytes of the last image this handle wrote or its store opened from, as kept: compressed where it was
    /// compressed (0: none yet). On the journal: the bytes of the files the last compaction wrote (the file of what
    /// changed, with the files it took along, and the file of the words), or of the file of the words at the open. The tick's compaction waits until the log after the image holds at least as many
    /// bytes as the image itself, so the bytes a compaction writes for each byte of log stay flat however large
    /// the vault grows. The log's bytes are counted as kept too.
    image_bytes: u64,
    /// The tick's next compaction waits for no length of the log, an empty one included ([`Opened::image_due`]).
    image_due: bool,
    /// The keystore's witness key, once the Gate handed it in at open (store-15, fourth pass):
    /// every proof of a commit then carries a tag only this handle can make.
    witness: Option<CommitWitnessKey>,
    /// The constraints of the store the Gate found relaxed (none, until it hands some in).
    relaxed: Relaxed,
    /// The large bytes staged and still held, with their holders (S71's second reading, HIGH): while a hold stands,
    /// no commit removes their file when it drops their last use.
    open_stagings: BTreeMap<BlobHash, Holds>,
    /// The live materialized folders of this store, by lease id, as their manifests on disk say (need G38).
    pub(crate) folders: BTreeMap<Id, crate::folder::Laid>,
    /// What the folders of this store still owe (need G38), boxed: most stores hold none.
    pub(crate) folder_bytes: Box<crate::folder::FolderBytes>,
    /// The image written beside the writer's thread, while one is (q178): one at a time. On the journal it is the
    /// file of what changed, and the thread gives the list of files the moment stands on from then.
    beside: Option<std::thread::JoinHandle<Result<(Compacted, Option<Beside>), Refusal>>>,
    /// What draws the random name of each file of pages, handed in by whoever holds this handle
    /// ([`WriteHandle::name_files_by`]): the Store draws no randomness of its own.
    names: Option<NameSource>,
    /// The step profile's handle of the call whose commit is next ([`WriteHandle::carry_steps`]), until
    /// [`WriteHandle::apply_proved`] takes it.
    steps: Option<StepHandle>,
    /// True while a byte ceiling is set via [`WriteHandle::keep_within_room`].
    room_limited: bool,
}

impl Drop for WriteHandle {
    /// The commits that wait are written, one try, by a store that still writes (one stopped by a failed write or a
    /// cut writes nothing more). A stop waits for the image written beside: it ends whole with its cut, or the old
    /// image keeps its whole log.
    fn drop(&mut self) {
        let _ = self.drain_waiting();
        let _ = self.finish_beside();
        self.inner.engine.cancel_all_blob_uploads();
    }
}

/// Draws the 16 random bytes a file of pages is named by ([`WriteHandle::name_files_by`]).
pub type NameSource = Box<dyn FnMut() -> [u8; 16] + Send>;

/// What a compaction beside the writer hands back: the files the moment stands on from here.
struct Beside {
    stand: Arc<Stand>,
}

/// How a compaction of the journal treats the files its list names.
#[derive(Clone, Copy, PartialEq)]
enum Taking {
    /// The newest changes become one file; a few of the newest files may go into it.
    Few,
    /// As `Few`, and what the new list no longer names goes at once, whoever reads it (an erase).
    FewAtOnce,
    /// Every file goes into the new one, and the old ones at once (a scrub).
    All,
}

/// The refusal of a compaction while the changes of one that failed beside the writer are still set apart.
fn not_ended() -> Refusal {
    Refusal::new(words::STOPPED, "a compaction of this store did not end".to_string())
}

static TRACE_IMAGES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Says each image write on the standard error, `store.image: <ms since 1970> <step> ...` (the host's trace, q178):
/// `began <commit> <us the writer took to take the moment>` at its moment, `whole <generation> <bytes as kept> <ms> <bytes before compression>` once it is
/// on the disk, `cut <generation> <bytes of the log carried> <ms the log was held>` when the fresh log took its place.
pub fn trace_images(on: bool) {
    TRACE_IMAGES.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn image_trace(line: std::fmt::Arguments<'_>) {
    if TRACE_IMAGES.load(std::sync::atomic::Ordering::Relaxed) {
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        eprintln!("store.image: {ms} {line}");
    }
}

/// The holders of one staged part. Need G3.
#[derive(Default)]
struct Holds {
    /// Staged by [`WriteHandle::stage_blob`]: the next commit that binds the part gives this hold back.
    until_bound: bool,
    /// One for each staging by [`WriteHandle::stage_blob_until_taken_back`]: only [`WriteHandle::unstage_blob`] gives
    /// one back, whatever a commit binds or drops.
    until_taken_back: u32,
}

/// Which rows a [`Snapshot`] shows (ST-7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapshotMode {
    /// Every row kept, of any kind, as [`Store::snapshot`] has always given: for Replica and
    /// export, which carry bytes they do not read, and for the Gate's own steps.
    Raw,
    /// Only rows whose kind is in the table of kinds handed to the Store: what every other
    /// reader is given. A row of an unknown kind is shown to nobody.
    Shown,
}

/// One moment of a store (ST-5): rows, markers and the table of kinds, all of one commit.
#[derive(Clone)]
pub struct Snapshot {
    seq: u64,
    rows: Rows,
    /// The rows the words stand for, made when somebody asks for every row ([`Snapshot::raw_rows`]).
    made: Made,
    markers: SharedMap<MarkerKey, Marker>,
    kinds: Option<Arc<BTreeMap<Name, KindDecl>>>,
    mode: SnapshotMode,
    blob_uses: SharedMap<BlobHash, u64>,
    blob_rows: SharedMap<RowKey, BTreeSet<BlobHash>>,
    changed: SharedMap<Name, u64>,
    kept: Arc<crate::kept::Kept>,
    indexes: Arc<Vec<RowIndex>>,
    filed: SharedMap<Filed, ()>,
    /// What this moment reads below its maps, with a cell of this snapshot and its copies for a read of the files
    /// that could not be given ([`Snapshot::fault`]).
    lower: Lower,
    /// The store's monotonic erase epoch, and the epoch observed when this snapshot was lent:
    /// any erase or scrub (even at the same `seq`) bumps the epoch and lets this snapshot go.
    erased: Option<(Arc<std::sync::atomic::AtomicU64>, u64)>,
    /// The tables read from this snapshot since [`Snapshot::note_reads`]; `None`: reads are not noted.
    reads: Option<Arc<Mutex<crate::kept::Reads>>>,
    /// Optional subscription read trace (`None` for ordinary calls).
    trace: Option<Arc<Mutex<crate::kept::ReadTrace>>>,
    /// The step profile's handle of the call whose body reads this copy ([`Snapshot::carry_steps`]); `None`: no
    /// read is timed, and the clock is not read.
    steps: Option<StepHandle>,
}

impl Snapshot {
    /// A copy with its own fault cell and no read tracing or timing. Its faults don't reach
    /// this snapshot or the store's [`Store::unread_since`] counter. It still lets go after
    /// the same erase or scrub, even when the commit number hasn't changed.
    pub fn with_isolated_fault(&self) -> Snapshot {
        let mut copy = self.clone();
        if copy.lower.under.is_some() {
            copy.lower = copy.lower.with_fault(&Fault::default());
            copy.rows.stand_under(copy.lower.under.clone());
        }
        copy.reads = None;
        copy.trace = None;
        copy.steps = None;
        copy
    }

    #[cold]
    #[inline(never)]
    fn note_let_go(&self) {
        if let Some(under) = &self.lower.under
            && under.fault.seen().is_none()
        {
            under.fault.note(crate::pages::file::Unread::LetGo);
        }
    }

    /// True when an erase or scrub ran since this snapshot was taken (even at the same `seq`):
    /// the snapshot has let go, notes `Unread::LetGo` on its fault cell/store counter, reads
    /// nothing more, and says so in [`Snapshot::fault`].
    #[inline]
    fn let_go(&self) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        let gone = self
            .erased
            .as_ref()
            .is_some_and(|(mark, taken)| mark.load(SeqCst) != *taken);
        if gone {
            self.note_let_go();
        }
        gone
    }

    /// What a read of this snapshot or of a copy of it could not give, if one could not: a page that cannot be read
    /// ([`words::DAMAGED`]), or a moment that an erase let go since it was taken ([`words::MOMENT_GONE`]). Such a read
    /// answered as if nothing were there; whoever answers or commits on what was read asks here first, so "could
    /// not be read" never ends as "no such row".
    pub fn fault(&self) -> Option<Refusal> {
        if self.let_go() {
            return Some(crate::pages::file::Unread::LetGo.to_a_reader());
        }
        self.lower.fault().map(|unread| unread.to_a_reader())
    }

    fn of_store(inner: &Inner, mode: SnapshotMode) -> (u64, Snapshot) {
        // Take the erase mark first: an old state must never borrow a newer erase mark.
        let taken = inner.erased.load(std::sync::atomic::Ordering::SeqCst);
        let (epoch, state) = inner.load_state_with_epoch();
        let mut rows = state.rows.clone();
        let lower = if state.lower.under.is_some() {
            let lower = state.lower.with_fault(&Fault::telling(&inner.unread));
            rows.stand_under(lower.under.clone());
            lower
        } else {
            state.lower.clone()
        };
        let snapshot = Snapshot {
            seq: state.seq,
            rows,
            lower,
            made: Made::new(),
            markers: state.markers.clone(),
            kinds: state.kinds.clone(),
            mode,
            blob_uses: state.blob_uses.clone(),
            blob_rows: state.blob_rows.clone(),
            changed: state.changed.clone(),
            kept: state.kept.clone(),
            indexes: state.indexes.clone(),
            filed: state.filed.clone(),
            erased: Some((inner.erased.clone(), taken)),
            reads: None,
            trace: None,
            steps: None,
        };
        (epoch, snapshot)
    }

    /// The mark of the last change of a row of `table` on the way to this moment; 0: none since the store was
    /// opened. Two moments of one store that give the same mark hold the same rows of the table.
    pub(crate) fn changed(&self, table: &Name) -> u64 {
        self.changed.get(table).copied().unwrap_or(0)
    }

    /// The value a reader kept under `what` beside the store ([`Snapshot::keep`]), when no table it was read
    /// from has changed between the moment it was kept at and this one. The keeper puts in `what` everything
    /// else the value hangs on (who reads, what was asked).
    pub fn kept(&self, what: &[u8]) -> Option<crate::KeptValue> {
        if self.trace.is_none() {
            return self.kept.get(what, |table| self.changed(table));
        }
        let (value, tables) = self.kept.get_with_tables(what, |table| self.changed(table))?;
        for table in &tables {
            self.trace_table(table);
        }
        Some(value)
    }

    /// Keeps `value` under `what` beside the store, never in it (no row, no commit; gone when the store
    /// closes or takes a new table of kinds), as computed at this moment from the tables `read`.
    pub fn keep(&self, what: &[u8], read: &BTreeSet<Name>, value: crate::KeptValue) {
        self.kept.put(what, read, |table| self.changed(table), value);
    }

    /// The value kept under `what`, if `fits` takes it; else the one `make` reads from this moment, kept for the
    /// moments in which no table it was read from changes. What else it hangs on is in `what`, or for `fits` to see.
    pub fn kept_or_made<T: std::any::Any + Send + Sync, E>(
        &self,
        what: &[u8],
        fits: impl Fn(&T) -> bool,
        make: impl FnOnce(&Snapshot) -> Result<T, E>,
    ) -> Result<Arc<T>, E> {
        struct Made<T>(Arc<T>, BTreeSet<Name>);
        if let Some(made) = self.kept(what).and_then(|value| value.downcast::<Made<T>>().ok())
            && fits(&made.0)
        {
            made.1.iter().for_each(|table| self.note(table));
            return Ok(made.0.clone());
        }
        let mut noted = self.clone();
        noted.note_reads();
        let made = Arc::new(make(&noted)?);
        match noted.reads_noted() {
            Some(tables) => {
                tables.iter().for_each(|table| self.note(table));
                self.keep(what, &tables, Arc::new(Made(made.clone(), tables.clone())));
            }
            None => self.note_whole(),
        }
        Ok(made)
    }

    /// From here every table this snapshot (and a copy made of it after) is read from is noted, until
    /// [`Snapshot::reads_noted`].
    pub fn note_reads(&mut self) {
        self.reads = Some(Arc::default());
    }

    /// The tables read since [`Snapshot::note_reads`], and the noting ends. `None` when reads were not noted,
    /// or when the snapshot was read as a whole (every row, the markers, the blobs): no list of tables covers that.
    pub fn reads_noted(&mut self) -> Option<BTreeSet<Name>> {
        let reads = self.reads.take()?;
        let reads = hold(&reads);
        (!reads.whole).then(|| reads.tables.clone())
    }

    /// From here this snapshot (and every copy made of it after) carries the step profile's handle of one call: a raw
    /// read ([`View::get`], [`View::scan`], [`View::scan_range`]) in that call's body's span is timed into its
    /// `memory_reads` ([`StepHandle::read_span`]). A snapshot that carries none reads as before.
    pub fn carry_steps(&mut self, steps: StepHandle) {
        self.steps = Some(steps);
    }

    /// The span of one raw read, for the step profile when this copy carries a call's handle: open until dropped.
    fn read_span(&self) -> Option<ReadSpan<'_>> {
        self.steps.as_ref().and_then(StepHandle::read_span)
    }

    /// The span of one read Memory's door answers over this copy ([`StepHandle::read_span_of`]), under the profile of
    /// the call whose body reads it: open until dropped.
    pub fn read_span_of(&self, kind: ReadKind) -> Option<ReadSpan<'_>> {
        self.steps.as_ref().and_then(|steps| steps.read_span_of(kind))
    }

    /// The step profile's handle this copy carries ([`Snapshot::carry_steps`]).
    pub fn steps(&self) -> Option<StepHandle> {
        self.steps.clone()
    }

    fn note(&self, table: &Name) {
        if let Some(reads) = &self.reads {
            let mut reads = hold(reads);
            if !reads.tables.contains(table) {
                reads.tables.insert(table.clone());
            }
        }
    }

    /// Attaches a shared [`crate::ReadTrace`] to this snapshot and every clone made from it.
    pub fn attach_trace(&mut self, trace: Arc<Mutex<crate::kept::ReadTrace>>) {
        self.trace = Some(trace);
    }

    fn trace_key(&self, key: &RowKey) {
        if let Some(trace) = &self.trace {
            hold(trace).note_key(key);
        }
    }

    fn trace_prefix(&self, table: &Name, prefix: &[u8]) {
        if let Some(trace) = &self.trace {
            hold(trace).note_prefix(table, prefix);
        }
    }

    fn trace_range(&self, table: &Name, from: &[u8], to: Option<&[u8]>) {
        if let Some(trace) = &self.trace {
            hold(trace).note_range(table, from, to);
        }
    }

    fn trace_table(&self, table: &Name) {
        if let Some(trace) = &self.trace {
            hold(trace).note_table(table);
        }
    }

    fn note_whole(&self) {
        if let Some(reads) = &self.reads {
            hold(reads).whole = true;
        }
        if let Some(trace) = &self.trace {
            hold(trace).note_whole();
        }
    }

    /// Every blob some use holds at this moment, with its count of uses, in hash order
    /// (replica-28: what an archive carries, and how many uses each file comes back with).
    pub fn blobs_in_use(&self) -> Vec<(BlobHash, u64)> {
        self.note_whole();
        if self.let_go() {
            return Vec::new();
        }
        self.lower.from::<BlobUses>(&self.blob_uses, None).collect()
    }

    /// The blobs the row at `key` uses by a use that names it ([`Op::UseBlobFor`]): the files an
    /// erase of the row must see gone. Empty for a row this snapshot does not show.
    pub fn blobs_of_row(&self, key: &RowKey) -> Vec<BlobHash> {
        self.note_whole();
        if self.let_go() {
            return Vec::new();
        }
        if self.rows.get(key).is_some_and(|r| !self.admits(&r)) {
            return Vec::new();
        }
        self.lower.get::<BlobRows>(&self.blob_rows, key).map(|used| used.into_iter().collect()).unwrap_or_default()
    }

    /// The rows that use large bytes by a use that names them ([`Op::UseBlobFor`]), in the order of their keys
    /// after `after` (from the first, with `None`), `most` at the most, each with the hashes it uses: a page of
    /// the walk of whoever moves large files. It reads no row and no large byte.
    pub fn rows_with_blobs(&self, after: Option<&RowKey>, most: usize) -> Vec<(RowKey, Vec<BlobHash>)> {
        self.note_whole();
        if self.let_go() {
            return Vec::new();
        }
        self.lower
            .from::<BlobRows>(&self.blob_rows, after)
            .filter(|(key, used)| Some(key) != after && !used.is_empty())
            .take(most)
            .map(|(key, used)| (key, used.into_iter().collect()))
            .collect()
    }

    /// The rows kept as rows, in the order of their keys after `after` (from the first, with `None`), `most` at
    /// the most: a page of the walk of whoever moves texts (objective 52, piece A2). Each comes without its body,
    /// with the bytes of that body, and true where the body has left its page. No body that left is opened.
    pub fn texts_after(
        &self,
        after: Option<&RowKey>,
        most: usize,
    ) -> Vec<(RowKey, Row, u64, bool)> {
        self.note_whole();
        if self.let_go() {
            return Vec::new();
        }
        let light = self.rows.light(after, most);
        light
            .into_iter()
            .map(|(key, kept, bytes, away)| (key, kept.row, bytes, away.is_some()))
            .collect()
    }

    /// How the body of the row at `key` is kept, as the core knows it: in the page of its row, or in a file of
    /// bodies packed as the pair of a tier says, in the folder. `None`: no such row at this moment. The body is
    /// not opened where one file of bodies alone can hold it.
    pub fn text_kept(&self, key: &RowKey) -> Option<TextKept> {
        if self.let_go() {
            return None;
        }
        if let Some((_, Some(_), plain_bytes)) = self.rows.lying(key) {
            let under = self.lower.under.as_ref()?;
            let slot = crate::state::over::row_slot(key);
            let open = match under.stand.body_file(&slot) {
                Ok(open) => open?,
                Err(unread) => {
                    under.fault.note(unread);
                    return None;
                }
            };
            let (listed, cache) = (&open.lying.listed, &under.stand.cache);
            // Each copy as the list names it, with what the reads since the open marked: read good, or missing.
            let kept = |copy: &crate::pages::CopyAt| -> Option<CopyKept> {
                let pair = CopyPair { packing: copy.packing?, place: copy.place };
                let name = copy.file?;
                let last_read_good = copy.last_read_good.max(cache.last_read_good(&name));
                Some(CopyKept { pair, bytes: copy.bytes, last_read_good, missing: cache.counts_missing(&name) })
            };
            let copies: Vec<CopyKept> = listed.copies.iter().filter_map(kept).collect();
            let files: Vec<String> = listed.files().iter().map(|name| name.on_disk()).collect();
            let away = copies.first().copied()?;
            let file = files.first().cloned();
            return Some(TextKept { plain_bytes, away: Some(away), file, copies, files });
        }
        let row = self.rows.get(key)?;
        Some(TextKept { plain_bytes: row.body.len() as u64, away: None, file: None, copies: Vec::new(), files: Vec::new() })
    }

    pub fn mode(&self) -> SnapshotMode {
        self.mode
    }

    /// The same moment, showing only rows of known kinds.
    pub fn shown(mut self) -> Snapshot {
        self.mode = SnapshotMode::Shown;
        self
    }

    /// True when the table of kinds of this moment declares `kind`.
    pub fn is_known(&self, kind: &Name) -> bool {
        self.kinds.as_ref().is_some_and(|k| k.contains_key(kind))
    }

    /// The declaration of a kind, as handed in. Its travel class is data the Store only keeps.
    pub fn kind(&self, kind: &Name) -> Option<&KindDecl> {
        self.kinds.as_ref()?.get(kind)
    }

    /// The kinds of this moment whose rows stay on one machine, in name order: a sender's mark of what it judges a
    /// peer by carries them, so that a kind that starts to travel (a pack's accepted upgrade) is sent in full once.
    pub fn kinds_that_stay(&self) -> Vec<&Name> {
        self.kinds.as_ref().map(|kinds| kinds.iter().filter(|(_, k)| !k.travels()).map(|(name, _)| name).collect()).unwrap_or_default()
    }

    /// Every row of this moment whatever its kind and whatever the mode, in key order, bytes
    /// untouched: what export writes (ST-7). The rows that follow from a list of the word index are made
    /// for it, about 170 a long turn, and stay with this snapshot: a reader of a vault that needs none of them
    /// reads [`Snapshot::rows_kept`]. Each row is owned by the reader it is given to: nothing of
    /// the pass stays lent from the moment.
    pub fn raw_rows(&self) -> impl Iterator<Item = (RowKey, Row)> + '_ {
        self.note_whole();
        let made = self.made.get_or_init(|| {
            let mut made = self.rows.of_words();
            made.sort_unstable_by(|a, b| a.0.cmp(&b.0));
            Arc::new(made)
        });
        let kept = self.rows.kept_from(None, true).map(|(key, kept)| (key, kept.row));
        let (mut kept, mut made) = (kept.peekable(), made.iter().cloned().peekable());
        std::iter::from_fn(move || match (kept.peek(), made.peek()) {
            _ if self.let_go() => None,
            (Some(a), Some(b)) if b.0 < a.0 => made.next(),
            (None, _) => made.next(),
            _ => kept.next(),
        })
    }

    /// Every row but those that follow from the lists of the word index (a list, its word document, its postings),
    /// which stay on one machine and are made again on each: what Replica looks through. Owned
    /// rows, as [`Snapshot::raw_rows`] gives them.
    pub fn rows_kept(&self) -> impl Iterator<Item = (RowKey, Row)> + '_ {
        self.rows_kept_from(None)
    }

    /// The same walk as [`Snapshot::rows_kept`], strictly after the last key of the previous
    /// page. A seek can land on that key or on its successor if the key is no longer present.
    pub fn rows_kept_from<'a>(
        &'a self,
        after: Option<&'a RowKey>,
    ) -> impl Iterator<Item = (RowKey, Row)> + 'a {
        self.note_whole();
        self.rows
            .kept_from(after, true)
            .take_while(|_| !self.let_go())
            .skip_while(move |(key, _)| Some(key) == after)
            .map(|(key, kept)| (key, kept.row))
    }

    /// The markers of work owed for `work` at this moment, in key order.
    pub fn markers(&self, work: &Name) -> Vec<Marker> {
        self.note_whole();
        if self.let_go() {
            return Vec::new();
        }
        // They lie together: the markers of other work, however many, are not passed over.
        let first: MarkerKey = (work.clone(), Vec::new());
        self.lower.from::<Markers>(&self.markers, Some(&first)).take_while(|((of, _), _)| of == work).map(|(_, marker)| marker).collect()
    }

    /// Whether any work of `work` is owed at this moment.
    pub fn owes(&self, work: &Name) -> bool {
        self.note_whole();
        if self.let_go() {
            return false;
        }
        let first: MarkerKey = (work.clone(), Vec::new());
        self.lower.from::<Markers>(&self.markers, Some(&first)).next().is_some_and(|((of, _), _)| of == *work)
    }

    /// Whether `work` is owed for `key` at this moment.
    pub fn owes_for(&self, work: &Name, key: &[u8]) -> bool {
        self.note_whole();
        if self.let_go() {
            return false;
        }
        self.lower.has::<Markers>(&self.markers, &(work.clone(), key.to_vec()))
    }

    fn admits(&self, row: &Row) -> bool {
        match self.mode {
            SnapshotMode::Raw => true,
            SnapshotMode::Shown => self.is_known(&row.kind),
        }
    }
}

impl WholeView for Snapshot {
    fn raw_rows<'a>(&'a self) -> Box<dyn Iterator<Item = (RowKey, Row)> + 'a> {
        Box::new(Snapshot::raw_rows(self))
    }
    fn rows_kept<'a>(&'a self) -> Box<dyn Iterator<Item = (RowKey, Row)> + 'a> {
        Box::new(Snapshot::rows_kept(self))
    }
    fn kind(&self, kind: &Name) -> Option<&KindDecl> {
        Snapshot::kind(self, kind)
    }
    /// Whatever the mode: a raw or a shown snapshot is a trusted reader's (only the Gate's narrowed
    /// view reaches a body or a reader, and it is a `View`, not a `WholeView`).
    fn written_at(&self, key: &RowKey) -> Option<u64> {
        self.note(&key.table);
        self.trace_key(key);
        if self.let_go() {
            return None;
        }
        self.rows.written_at(key)
    }
}

/// Every row a snapshot of this process handed out through [`View`] (a row by key, each row of a scan or a range):
/// the store's own count of what reads cost, which a host shows at its door (row hole-room-read-flat).
static ROWS_READ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

thread_local! {
    static THREAD_ROWS_READ: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

fn note_rows_read(count: u64) {
    if count == 0 {
        return;
    }
    ROWS_READ.fetch_add(count, std::sync::atomic::Ordering::Relaxed);
    THREAD_ROWS_READ.with(|cell| cell.set(cell.get().saturating_add(count)));
}

/// The rows the snapshots of this process handed out through [`View`] since it started.
pub fn rows_read() -> u64 {
    ROWS_READ.load(std::sync::atomic::Ordering::Relaxed)
}

/// The rows snapshots handed out through [`View`] on the calling thread since the thread started.
///
/// Unlike [`rows_read`], this counter is thread-local so concurrent read workers can measure exact
/// per-call row counts without double-counting sibling threads.
pub fn thread_rows_read() -> u64 {
    THREAD_ROWS_READ.with(std::cell::Cell::get)
}

/// Where this process spent its time in the store's writes, in microseconds and counts (row
/// m3-write-cost-flat-in-a-big-store): a change built on the moment, a record appended to the journal with its sync,
/// the moment published (the old one let go), an image written by a compaction. A host shows them on its loop's clock.
static WRITE_TIMES: [std::sync::atomic::AtomicU64; 8] = [const { std::sync::atomic::AtomicU64::new(0) }; 8];

/// The parts of a write, as `[built_us, built, appended_us, appended, published_us, published, imaged_us, imaged]`.
pub fn write_times() -> [u64; 8] {
    std::array::from_fn(|i| WRITE_TIMES[i].load(std::sync::atomic::Ordering::Relaxed))
}

fn timed_part<T>(part: usize, f: impl FnOnce() -> T) -> T {
    let began = std::time::Instant::now();
    let out = f();
    WRITE_TIMES[2 * part].fetch_add(began.elapsed().as_micros() as u64, std::sync::atomic::Ordering::Relaxed);
    WRITE_TIMES[2 * part + 1].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    out
}

// Lengths only, for Ops in an already encoded record. Canonical map order cannot change
// the length. Even a counting writer under serde would copy Names and build Readers' wire terms.
mod journal_size {
    use super::{Op, Row, RowKey};
    use core_rows::readers::{Readers, TERM_LEVEL, TERM_NAMED, TERM_ROSTER, Term};
    use core_rows::scope::Axis;

    // MessagePack: all maps here have fewer than 16 fields, and all strings are field names,
    // variant names or register Names (at most 96 bytes). An id is one binary of 33 bytes.
    const ID: usize = 2 + 33;

    fn text(s: &str) -> usize {
        s.len() + 1 + usize::from(s.len() > 31)
    }

    fn map(fields: &[(&str, usize)]) -> usize {
        1 + fields.iter().map(|&(name, len)| text(name) + len).sum::<usize>()
    }

    fn binary(len: usize) -> usize {
        len + match len {
            0..=255 => 2,
            256..=65535 => 3,
            _ => 5,
        }
    }

    fn uint(n: u64) -> usize {
        match n {
            0..=127 => 1,
            128..=255 => 2,
            256..=65535 => 3,
            65536..=0xffff_ffff => 5,
            _ => 9,
        }
    }

    fn array_header(len: usize) -> usize {
        match len {
            0..=15 => 1,
            16..=65535 => 3,
            _ => 5,
        }
    }

    // Marker and cursor keys are arrays of unsigned integers, unlike row keys and bodies.
    fn numbers(bytes: &[u8]) -> usize {
        array_header(bytes.len()) + bytes.len() + bytes.iter().filter(|&&b| b >= 128).count()
    }

    fn row_key(key: &RowKey) -> usize {
        map(&[("table", text(key.table.as_str())), ("key", binary(key.key.len()))])
    }

    fn axis(axis: Axis) -> usize {
        match axis {
            Axis::Whole => text("Whole"),
            Axis::One(_) => map(&[("One", ID)]),
        }
    }

    fn readers(readers: &Readers) -> usize {
        let mut len = array_header(readers.terms().len());
        for term in readers.terms() {
            let (number, bytes) = match term {
                Term::Named(ids) => (TERM_NAMED, ids.len() * 33),
                Term::Roster(_) => (TERM_ROSTER, 33),
                Term::Level(_) => (TERM_LEVEL, 1),
                Term::Later { number, bytes } => (*number, bytes.len()),
            };
            len += array_header(2) + uint(number.into()) + binary(bytes);
        }
        len
    }

    fn row_len(row: &Row) -> usize {
        let place = map(&[
            ("world", ID),
            ("facet", axis(row.place.facet)),
            ("relationship", axis(row.place.relationship)),
            ("project", axis(row.place.project)),
        ]);
        let stamp = map(&[
            ("who", ID),
            ("when", uint(row.stamp.when.0)),
            ("basis", ID),
            ("machine", ID),
        ]);
        let fields = map(&[
            ("kind", text(row.kind.as_str())),
            ("place", place),
            ("stamp", stamp),
            ("body", binary(row.body.len())),
        ]);
        fields + row.readers.as_ref().map_or(0, |r| text("readers") + readers(r))
    }

    fn cursor(reader: &[u8], through: u64, at: u64) -> usize {
        map(&[("reader", numbers(reader)), ("through", uint(through)), ("at", uint(at))])
    }

    pub(super) fn encoded_len(op: &Op) -> u64 {
        let (variant, fields) = match op {
            Op::Put { key, row } => ("Put", map(&[("key", row_key(key)), ("row", row_len(row))])),
            Op::Delete { key } => ("Delete", map(&[("key", row_key(key))])),
            Op::Owe { work, key } => {
                ("Owe", map(&[("work", text(work.as_str())), ("key", numbers(key))]))
            }
            Op::Clear { work, key, .. } => {
                let fields = [("work", text(work.as_str())), ("key", numbers(key)), ("token", ID)];
                ("Clear", map(&fields))
            }
            Op::Acknowledge { reader, through, at } => {
                ("Acknowledge", cursor(reader, *through, at.0))
            }
            Op::Resync { reader, through, at } => ("Resync", cursor(reader, *through, at.0)),
            Op::UseBlob { hash } => ("UseBlob", map(&[("hash", binary(hash.0.len()))])),
            Op::DropBlob { hash } => ("DropBlob", map(&[("hash", binary(hash.0.len()))])),
            Op::UseBlobFor { key, hash } => {
                ("UseBlobFor", map(&[("key", row_key(key)), ("hash", binary(hash.0.len()))]))
            }
            Op::DropBlobFor { key, hash } => {
                ("DropBlobFor", map(&[("key", row_key(key)), ("hash", binary(hash.0.len()))]))
            }
        };
        // FORM_V1 followed by the single-entry variant map.
        (1 + map(&[(variant, fields)])) as u64
    }
}

// Borrow the names while counting a record. Only the process totals need to own them, and
// only a reader needs the "delete " prefix on a table name.
struct JournalBytes<K> {
    kinds: BTreeMap<K, (u64, u64)>,
    deletes: BTreeMap<K, (u64, u64)>,
}

impl<K> JournalBytes<K> {
    const fn new() -> Self {
        Self { kinds: BTreeMap::new(), deletes: BTreeMap::new() }
    }
}

impl JournalBytes<String> {
    fn merge(&mut self, record: JournalBytes<&str>) {
        for (total, counts) in [
            (&mut self.kinds, record.kinds),
            (&mut self.deletes, record.deletes),
        ] {
            for (name, (steps, bytes)) in counts {
                if let Some(entry) = total.get_mut(name) {
                    entry.0 += steps;
                    entry.1 += bytes;
                } else {
                    total.insert(name.to_owned(), (steps, bytes));
                }
            }
        }
    }

    fn by_kind(&self) -> Vec<(String, u64, u64)> {
        let kinds = self.kinds.iter().map(|(k, &(n, b))| (k.clone(), n, b));
        let deletes = self.deletes.iter().map(|(t, &(n, b))| (format!("delete {t}"), n, b));
        kinds.chain(deletes).collect()
    }
}

/// The bytes of the records this process appended to its journal, by what each step of a commit holds (row
/// m3-an-act-is-small-in-the-vault): a put by the kind of its row, a delete by its table, the Store's own steps by
/// their name. Each step is counted at the length of its own stored form, the form the record holds it in.
static JOURNAL_BYTES: Mutex<JournalBytes<String>> = Mutex::new(JournalBytes::new());

/// What [`JOURNAL_BYTES`] counted since this process started: each kind with its steps and their bytes.
pub fn journal_bytes_by_kind() -> Vec<(String, u64, u64)> {
    let mut kinds = hold(&JOURNAL_BYTES).by_kind();
    kinds.sort_unstable_by(|a, b| a.0.cmp(&b.0));
    kinds
}

fn count_journal<'a>(ops: impl IntoIterator<Item = &'a Op>) -> JournalBytes<&'a str> {
    let mut record = JournalBytes::new();
    for op in ops {
        let (counts, kind) = match op {
            Op::Put { row, .. } => (&mut record.kinds, row.kind.as_str()),
            Op::Delete { key } => (&mut record.deletes, key.table.as_str()),
            Op::Owe { .. } => (&mut record.kinds, "store.owe"),
            Op::Clear { .. } => (&mut record.kinds, "store.clear"),
            Op::Acknowledge { .. } | Op::Resync { .. } => (&mut record.kinds, "store.cursor"),
            Op::UseBlob { .. }
            | Op::DropBlob { .. }
            | Op::UseBlobFor { .. }
            | Op::DropBlobFor { .. } => (&mut record.kinds, "store.blob_use"),
        };
        let entry = counts.entry(kind).or_default();
        entry.0 += 1;
        entry.1 += journal_size::encoded_len(op);
    }
    record
}

fn counted<T>(rows: Vec<T>) -> Vec<T> {
    note_rows_read(rows.len() as u64);
    rows
}

// A byte string strictly between two bounds. At the first differing byte, bisect the gap.
// If there is no room there, continue along the low key, now free of the upper bound.
fn between_bytes(low: &[u8], mut high: Option<&[u8]>) -> Option<Vec<u8>> {
    for i in 0..=low.len() {
        let min = low.get(i).map_or(0, |b| u16::from(*b) + 1);
        let max = match high {
            Some(bytes) => u16::from(*bytes.get(i)?),
            None => 256,
        };
        if min < max || (min == max && high.is_some_and(|h| h.len() > i + 1)) {
            let mut mid = low[..i].to_vec();
            mid.push(((min + max) / 2) as u8);
            return Some(mid);
        }
        if min == max {
            high = None;
        }
    }
    None
}

// If the filed keys are equal or adjacent, split on the row key instead. The caller
// already found another entry after `low` and before `high`, so a split exists.
fn filed_split(low: &Filed, high: Option<&Filed>) -> Filed {
    let upper = high.map(|entry| entry.1.as_slice());
    if let Some(mid) = between_bytes(&low.1, upper) {
        return (low.0.clone(), mid, Vec::new());
    }
    let upper = high.filter(|e| e.1 == low.1).map(|e| e.2.as_slice());
    let mid = between_bytes(&low.2, upper).expect("another row in this interval");
    (low.0.clone(), low.1.clone(), mid)
}

impl Snapshot {
    fn filed_between<'a>(
        &'a self,
        start: &'a Filed,
        end: Option<&'a Filed>,
    ) -> impl Iterator<Item = Filed> + 'a {
        self.lower
            .from::<Indexed>(&self.filed, Some(start))
            .map(|(entry, ())| entry)
            .take_while(move |entry| entry.0 == start.0 && end.is_none_or(|stop| entry < stop))
    }

    // SharedMap seeks forward only. Bisect to find the last `limit` entries, probing at
    // most one page plus one key at a time, never loading rows for probes. An overfull
    // probe leaves a known lower bound; a fitting suffix is consumed backwards.
    fn filed_tail(
        &self,
        start: &Filed,
        end: Option<&Filed>,
        limit: usize,
    ) -> Vec<Filed> {
        let mut tail = Vec::new();
        let mut low: Option<Filed> = None;
        let mut probe = start.clone();
        let mut high = end.cloned();
        while tail.len() < limit {
            let needed = limit - tail.len();
            let block: Vec<_> = self
                .filed_between(&probe, high.as_ref())
                .take(needed.saturating_add(1))
                .collect();
            if block.len() > needed {
                low = block.into_iter().next();
            } else {
                tail.extend(block.into_iter().rev());
                high = Some(probe);
            }
            match &low {
                Some(first) if tail.len() < limit => probe = filed_split(first, high.as_ref()),
                _ => break,
            }
        }
        tail
    }
}

impl View for Snapshot {
    fn word_index(&self) -> Option<&dyn core_rows::words::WordIndex> {
        use core_rows::words::{TABLE_DOCUMENT, TABLE_POSTING};
        if matches!(self.mode, SnapshotMode::Shown)
            && !(self.is_known(&TABLE_DOCUMENT) && self.is_known(&TABLE_POSTING))
        {
            return None;
        }
        self.note_whole();
        if self.let_go() {
            return None;
        }
        if self.rows.words.away_too_many()
            && let Some(under) = &self.lower.under
        {
            // Never "nothing found": the ask ends with the word, and is asked again when the index is made.
            under.fault.note(crate::pages::file::Unread::BeingMade);
            return None;
        }
        self.rows.words.index()
    }

    fn ahead(&self, keys: &[RowKey]) {
        if !self.let_go() {
            self.rows.ahead(keys);
        }
    }

    fn get(&self, key: &RowKey) -> Option<Row> {
        let _span = self.read_span();
        self.note(&key.table);
        self.trace_key(key);
        if self.let_go() {
            return None;
        }
        let row = self.rows.get(key).filter(|r| self.admits(r)).map(std::borrow::Cow::into_owned);
        if row.is_some() {
            note_rows_read(1);
        }
        row
    }
    fn kind_of(&self, kind: &Name) -> Option<core_rows::store::ReaderRule> {
        Snapshot::kind(self, kind).map(|kind| kind.readers)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let _span = self.read_span();
        self.note(table);
        self.trace_prefix(table, prefix);
        if self.let_go() {
            return Vec::new();
        }
        counted(self.rows.scan(table, prefix, &|_| true, &|row| self.admits(row), usize::MAX))
    }
    /// A real range read: it starts at `from` and stops at `to` or after `limit` rows shown,
    /// whichever comes first, and reads nothing else (schedule-8).
    fn scan_range(&self, table: &Name, from: &[u8], to: Option<&[u8]>, limit: usize) -> Vec<(Vec<u8>, Row)> {
        let _span = self.read_span();
        self.note(table);
        self.trace_range(table, from, to);
        if self.let_go() {
            return Vec::new();
        }
        counted(self.rows.range(table, from, to, &|row| self.admits(row), limit))
    }
    /// The rows an index kept at this moment ([`WriteHandle::keep_index`]) files under `key`, in key order: only those
    /// are read, each by its key, and each row given counts as read, as a scan's do.
    fn indexed(&self, index: &RowIndex, key: &[u8]) -> Option<Vec<(Vec<u8>, Row)>> {
        let kept = |kept: &RowIndex| kept.name == index.name && kept.table == index.table;
        if !self.indexes.iter().any(kept) {
            return None;
        }
        if self.let_go() {
            return Some(Vec::new());
        }
        let _span = self.read_span();
        self.note(&index.table);
        if let Some(trace) = &self.trace {
            hold(trace).trace_indexed_range(index, key, Some(&[key, &[0]].concat()));
        }
        let first: Filed = (index.name.clone(), key.to_vec(), Vec::new());
        let ours = |(name, filed, _): &Filed| *name == index.name && filed.as_slice() == key;
        let filed = self
            .lower
            .from::<Indexed>(&self.filed, Some(&first))
            .map(|(entry, ())| entry)
            .take_while(ours);
        let mut rows = Vec::new();
        for (_, _, at) in filed {
            let row = self.rows.get(&RowKey::new(index.table.clone(), at.clone()));
            if let Some(row) = row.filter(|row| self.admits(row)) {
                rows.push((at, row.into_owned()));
            }
        }
        Some(counted(rows))
    }
    fn indexed_range(
        &self,
        name: &Name,
        lo: &[u8],
        hi: Option<&[u8]>,
        limit: usize,
        newest: bool,
    ) -> Option<Vec<(Vec<u8>, Row)>> {
        let index = self.indexes.iter().find(|index| &index.name == name)?;
        if self.let_go() {
            return Some(Vec::new());
        }
        let _span = self.read_span();
        self.note(&index.table);
        if let Some(trace) = &self.trace {
            hold(trace).trace_indexed_range(index, lo, hi);
        }
        let bound = |key: &[u8]| (name.clone(), key.to_vec(), Vec::new());
        let first = bound(lo);
        let mut end = hi.map(bound);
        let read = |(_, key, at): &Filed| {
            let row = self.rows.get(&RowKey::new(index.table.clone(), at.clone()))?;
            self.admits(&row).then(|| (key.clone(), row.into_owned()))
        };
        if !newest {
            let entries = self.filed_between(&first, end.as_ref());
            return Some(counted(entries.filter_map(|entry| read(&entry)).take(limit).collect()));
        }
        let mut rows = Vec::new();
        while rows.len() < limit {
            let tail = self.filed_tail(&first, end.as_ref(), limit - rows.len());
            let Some(last) = tail.last() else { break };
            end = Some(last.clone());
            rows.extend(tail.iter().filter_map(read));
        }
        Some(counted(rows))
    }
    /// The entries an index kept at this moment holds from `from` to `to`, each row read by its key and counted as read,
    /// as [`View::indexed`] reads them; the keys of a lot are asked for ahead together.
    fn indexed_entries(
        &self,
        index: &RowIndex,
        from: (&[u8], &[u8]),
        to: Option<&[u8]>,
        limit: usize,
    ) -> Option<Vec<(Vec<u8>, Vec<u8>, Row)>> {
        let kept = |kept: &RowIndex| kept.name == index.name && kept.table == index.table;
        if !self.indexes.iter().any(kept) {
            return None;
        }
        if self.let_go() {
            return Some(Vec::new());
        }
        let _span = self.read_span();
        self.note(&index.table);
        if let Some(trace) = &self.trace {
            hold(trace).trace_indexed_range(index, from.0, to);
        }
        let first: Filed = (index.name.clone(), from.0.to_vec(), from.1.to_vec());
        let end: Option<Filed> = to.map(|to| (index.name.clone(), to.to_vec(), Vec::new()));
        let mut entries = self.filed_between(&first, end.as_ref());
        let mut rows = Vec::new();
        while rows.len() < limit {
            let lot: Vec<Filed> = entries.by_ref().take((limit - rows.len()).clamp(8, core_rows::store::ROWS_A_LOOK)).collect();
            if lot.is_empty() {
                break;
            }
            let keys: Vec<RowKey> = lot.iter().map(|(_, _, at)| RowKey::new(index.table.clone(), at.clone())).collect();
            self.ahead(&keys);
            for ((_, filed, at), key) in lot.into_iter().zip(keys) {
                if rows.len() == limit {
                    break;
                }
                if let Some(row) = self.rows.get(&key).filter(|row| self.admits(row)) {
                    rows.push((filed, at, row.into_owned()));
                }
            }
        }
        note_rows_read(rows.len() as u64);
        Some(rows)
    }
    fn seq(&self) -> u64 {
        self.seq
    }
    fn fault(&self) -> Option<Refusal> {
        Snapshot::fault(self)
    }
    /// Kept beside the store ([`Snapshot::kept`]) under `what` and this snapshot's mode, which decides the rows it gives.
    /// The tables are noted as read all the same, so a sum kept over this read hangs on them too.
    fn kept_from(&self, what: &[u8], tables: &[Name]) -> Option<Vec<u8>> {
        let value = self.kept(&self.kept_from_name(what))?;
        let bytes = value.downcast::<Vec<u8>>().ok().map(|bytes| (*bytes).clone())?;
        for table in tables {
            self.note(table);
            self.trace_table(table);
        }
        Some(bytes)
    }
    fn keep_from(&self, what: &[u8], tables: &[Name], value: &[u8]) {
        self.keep(&self.kept_from_name(what), &tables.iter().cloned().collect(), Arc::new(value.to_vec()));
    }
}

impl Snapshot {
    /// The name [`View::kept_from`] keeps a value under: its own, then the snapshot's mode.
    fn kept_from_name(&self, what: &[u8]) -> Vec<u8> {
        let mode = match self.mode {
            SnapshotMode::Raw => b'r',
            SnapshotMode::Shown => b's',
        };
        [b"view.kept_from/".as_slice(), &[mode], what].concat()
    }
}

impl Store {
    fn over(engine: Box<dyn Engine>, state: State, next_record: u64) -> (Store, WriteHandle) {
        let tail = Mutex::new(Tail::new(next_record));
        let erased = Arc::default();
        let unread = Arc::default();
        let inner = Arc::new(Inner {
            state: PublishedState::new(state),
            engine,
            tail,
            durable_limit: std::sync::atomic::AtomicU64::new(u64::MAX),
            erased,
            unread,
        });
        let handle = WriteHandle {
            inner: inner.clone(),
            image_bytes: 0,
            image_due: false,
            names: None,
            witness: None,
            relaxed: Relaxed::default(),
            open_stagings: BTreeMap::new(),
            folders: BTreeMap::new(),
            folder_bytes: Box::default(),
            beside: None,
            steps: None,
            room_limited: false,
        };
        (Store { inner }, handle)
    }

    /// Opens a store that lives only as long as the process. Gives the store and its one write
    /// handle.
    pub fn open_in_memory() -> (Store, WriteHandle) {
        Store::over(Box::new(MemoryEngine::new()), State::default(), 1)
    }

    /// Opens the store kept in `folder` on this machine, or makes it in an empty folder. Gives
    /// the store and its one write handle; the Gate's `open` writes the first commit when the
    /// store is new (its [`View::seq`] is 0).
    ///
    /// Refused with [`words::WRITER_LOCKED`] while another open store holds the folder (ST-1),
    /// with [`words::FORMAT_MISMATCH`] when the stamp on disk is not exactly this build's
    /// `format_stamp` and this engine's format (ST-4), with [`words::KEY_MISMATCH`] when `key`
    /// does not open the files, and with [`words::DAMAGED`] when a record before the journal's
    /// last cannot be read.
    pub fn open(folder: &Path, key: impl Into<Arc<FileKey>>, format_stamp: &str) -> Result<(Store, WriteHandle), Refusal> {
        Store::open_on(Arc::new(FolderFiles::new(folder)), key, format_stamp)
    }

    /// [`Store::open`], its phases told to the step profile's observer: `store_files` (the journal and the image read,
    /// unsealed and decompressed), `store_image` (the image decoded into the moment), `store_index` (the word rows of
    /// the image filed), `store_journal` (the records after it applied again) and `store_sweep`.
    pub fn open_observed(
        folder: &Path,
        key: impl Into<Arc<FileKey>>,
        format_stamp: &str,
        steps: Option<&StepObserver>,
    ) -> Result<(Store, WriteHandle), Refusal> {
        let files = Arc::new(FolderFiles::new(folder));
        Store::open_observed_on(files, key, format_stamp, Relaxed::default(), steps)
    }

    /// Opens the store whose files are `files` (the journal engine), as [`Store::open`] does for
    /// a folder. Every byte the store reads or writes goes through `files`, one call per durable
    /// step, and an `Err` from a call that writes stops the store until it is opened again: a
    /// proof stops a commit or a compaction after any call by handing in a value that refuses it.
    pub fn open_on(files: Arc<dyn StoreFiles>, key: impl Into<Arc<FileKey>>, format_stamp: &str) -> Result<(Store, WriteHandle), Refusal> {
        Store::open_on_relaxed(files, key, format_stamp, Relaxed::default())
    }

    /// [`Store::open_on`] with the Gate's word on the constraints of the store (it reads the three
    /// risky Settings of [`crate::setting_keys`]; the Store reads none). With
    /// [`Relaxed::second_reader`], when another store holds the writer lock, this one opens as a
    /// READER beside it: it reads the moment on disk at its open and refuses every write with
    /// [`words::WRITER_LOCKED`]. A second WRITER is refused whatever the Setting says: two writers
    /// would number their records alike. The handle starts with `relaxed`, and
    /// [`WriteHandle::relax`] never changes the policy of the open.
    pub fn open_on_relaxed(
        files: Arc<dyn StoreFiles>,
        key: impl Into<Arc<FileKey>>,
        format_stamp: &str,
        relaxed: Relaxed,
    ) -> Result<(Store, WriteHandle), Refusal> {
        Store::open_observed_on(files, key, format_stamp, relaxed, None)
    }

    fn open_observed_on(
        files: Arc<dyn StoreFiles>,
        key: impl Into<Arc<FileKey>>,
        format_stamp: &str,
        relaxed: Relaxed,
        steps: Option<&StepObserver>,
    ) -> Result<(Store, WriteHandle), Refusal> {
        phase(steps, "store_files");
        // TRIAL[store-1]: the key is taken as an `Arc<FileKey>`, not `&FileKey`: every commit is sealed long after `open`.
        STORE_LIFE.go(StoreState::Closed, StoreMove::Open, StoreState::Open)?;
        let (engine, opened) = JournalEngine::open(files, key.into(), format_stamp, relaxed.second_reader, steps)?;
        let (store, mut w) = Store::from_opened(Box::new(engine), opened, steps)?;
        w.relaxed = relaxed;
        Ok((store, w))
    }

    /// The read-only way to start beside a writer: [`Store::open_on_relaxed`], given as the mode
    /// the store was opened in. A [`OpenedAs::Reader`] comes with no write handle, so whoever
    /// opened it runs no `set_kinds`, no upkeep and no first commit on it; its open made no
    /// repair and swept nothing. With [`Relaxed::second_reader`] false it is always the writer
    /// (or refused).
    pub fn open_on_as(
        files: Arc<dyn StoreFiles>,
        key: impl Into<Arc<FileKey>>,
        format_stamp: &str,
        relaxed: Relaxed,
    ) -> Result<OpenedAs, Refusal> {
        let (store, w) = Store::open_on_relaxed(files, key, format_stamp, relaxed)?;
        Ok(if store.inner.engine.seam().reads_only() { OpenedAs::Reader(store) } else { OpenedAs::Writer(store, w) })
    }

    /// Opens the store kept in `folder` with the second engine, LMDB (the feature `lmdb`), with
    /// the same writer lock, format stamp, sealing and behaviour as [`Store::open`]. A folder
    /// made by one engine is refused by the other with [`words::FORMAT_MISMATCH`]: the engine is
    /// part of the stamp (ST-4).
    #[cfg(feature = "lmdb")]
    pub fn open_lmdb(folder: &Path, key: impl Into<Arc<FileKey>>, format_stamp: &str) -> Result<(Store, WriteHandle), Refusal> {
        Store::open_lmdb_with_options(folder, key, format_stamp, crate::LmdbOptions::default())
    }

    /// [`Store::open_lmdb`] with explicit [`crate::LmdbOptions`] (for example sizing LMDB's
    /// concurrent reader table via `max_readers`).
    #[cfg(feature = "lmdb")]
    pub fn open_lmdb_with_options(
        folder: &Path,
        key: impl Into<Arc<FileKey>>,
        format_stamp: &str,
        options: crate::LmdbOptions,
    ) -> Result<(Store, WriteHandle), Refusal> {
        let files = Arc::new(FolderFiles::new(folder));
        Store::open_lmdb_on_with_options(files, key, format_stamp, options)
    }

    /// [`Store::open_lmdb`] over `files` (their folder holds LMDB's own file, which LMDB writes;
    /// the stamp, the lock, the large bytes and the steps go through `files`).
    #[cfg(feature = "lmdb")]
    pub fn open_lmdb_on(files: Arc<dyn StoreFiles>, key: impl Into<Arc<FileKey>>, format_stamp: &str) -> Result<(Store, WriteHandle), Refusal> {
        Store::open_lmdb_on_with_options(files, key, format_stamp, crate::LmdbOptions::default())
    }

    /// [`Store::open_lmdb_on`] with explicit [`crate::LmdbOptions`].
    #[cfg(feature = "lmdb")]
    pub fn open_lmdb_on_with_options(
        files: Arc<dyn StoreFiles>,
        key: impl Into<Arc<FileKey>>,
        format_stamp: &str,
        options: crate::LmdbOptions,
    ) -> Result<(Store, WriteHandle), Refusal> {
        STORE_LIFE.go(StoreState::Closed, StoreMove::Open, StoreState::Open)?;
        let (engine, opened) =
            crate::lmdb::LmdbEngine::open_with_options(files, key.into(), format_stamp, options)?;
        Store::from_opened(Box::new(engine), opened, None)
    }

    /// Maximum concurrent read transactions reported by LMDB, or `None` for other engines.
    #[cfg(feature = "lmdb")]
    pub fn lmdb_max_readers(&self) -> Option<u32> {
        self.inner.engine.lmdb_max_readers()
    }

    /// LMDB reader slots used, as reported by the environment (a high-water mark).
    #[cfg(feature = "lmdb")]
    pub fn lmdb_active_readers(&self) -> Option<u32> {
        self.inner.engine.lmdb_active_readers()
    }

    /// LMDB only: reads and unseals committed record `number` through a concurrent LMDB read
    /// transaction (`RoTxn`), never serializing against sibling readers or a single writer.
    #[cfg(feature = "lmdb")]
    pub fn lmdb_read_record(&self, number: u64) -> Result<Option<Vec<u8>>, Refusal> {
        self.inner.engine.lmdb_read_record(number)
    }

    /// The store over the moment an engine on disk holds; the large bytes no row uses are swept.
    fn from_opened(engine: Box<dyn Engine>, opened: Opened, steps: Option<&StepObserver>) -> Result<(Store, WriteHandle), Refusal> {
        let Opened { state, image_bytes, next_record, image_due } = opened;
        phase(steps, "store_sweep");
        // A reader beside the writer removes nothing: a blob it sees unused may be staged by the writer.
        let writes = !engine.seam().reads_only();
        if writes {
            engine.sweep_blobs(&|h| Ok(state.try_uses_of(h)? > 0))?;
        }
        let (store, mut w) = Store::over(engine, state, next_record);
        w.image_bytes = image_bytes;
        w.image_due = image_due && writes;
        if writes {
            w.open_folders()?;
        }
        Ok((store, w))
    }

    pub(crate) fn now(&self) -> State {
        self.inner.now()
    }

    /// What the store's moment now holds in memory, by holder (row m3-an-act-is-small-in-memory): one line a holder,
    /// `(holder, entries, bytes, spare)`, the spare being the capacity among those bytes that holds no entry. The rows
    /// of each table are one holder, `rows <table>`.
    pub fn held_by_holder(&self) -> Vec<(String, u64, u64, u64)> {
        let mut held = crate::held::census(&self.now());
        held.push(("journal waiting".into(), hold(&self.inner.tail).held()));
        held.into_iter().map(|(name, h)| (name, h.entries, h.bytes, h.spare)).collect()
    }

    /// Current monotonically increasing publication epoch of the store's published snapshot.
    pub fn snapshot_epoch(&self) -> u64 {
        self.inner.state.epoch()
    }

    /// True while the store accepts writes (neither read-only nor stopped).
    pub fn is_alive(&self) -> bool {
        self.inner.engine.seam().alive().is_ok()
    }

    /// One moment of the store, for reading: every row, of any kind ([`SnapshotMode::Raw`]).
    // TRIAL[store-4]: the fixed snapshot stays raw, as other crates were built on it; ST-7 holds only where the Gate hands out `shown()`.
    pub fn snapshot(&self) -> Snapshot {
        self.snapshot_with_epoch().1
    }

    /// [`Store::snapshot`] together with its publication epoch.
    pub fn snapshot_with_epoch(&self) -> (u64, Snapshot) {
        Snapshot::of_store(&self.inner, SnapshotMode::Raw)
    }

    /// One moment of the store showing only rows of known kinds ([`SnapshotMode::Shown`]): the
    /// view the Gate narrows further for a body or a reader (ST-7).
    // CHOICE[C74]: undeclared kinds are hidden, not refused or dropped.
    pub fn shown(&self) -> Snapshot {
        self.shown_with_epoch().1
    }

    /// [`Store::shown`] together with its publication epoch.
    pub fn shown_with_epoch(&self) -> (u64, Snapshot) {
        Snapshot::of_store(&self.inner, SnapshotMode::Shown)
    }

    /// The markers of work owed for `work`, in key order.
    pub fn markers(&self, work: &Name) -> Vec<Marker> {
        self.snapshot().markers(work)
    }

    /// The feed entries with a commit number above `after` that the feed still keeps, in commit
    /// order. A reader with a cursor uses [`Store::read_feed`], which tells it of a gap.
    pub fn feed_since(&self, after: u64) -> Vec<FeedEntry> {
        let s = self.inner.now_telling();
        s.feed_after(after).map(|i| i.entry).collect()
    }

    /// Has the retained feed touched any of these tables? Stop at the first match and
    /// never collect the intervening keys. As with `feed_since`, callers check for pruning.
    pub fn feed_touches_since(&self, after: u64, tables: &[Name]) -> bool {
        let s = self.inner.now_telling();
        s.feed_after(after).any(|item| tables.contains(&item.entry.key.table))
    }

    /// The feed items (carrying each changed row's place and write moment beside its [`FeedEntry`])
    /// with a commit number above `after` that the feed still keeps, in commit order.
    pub fn feed_items_since(&self, after: u64) -> Vec<crate::FeedItem> {
        let s = self.inner.now_telling();
        s.feed_after(after).collect()
    }

    /// True when the feed keeps more than `most` entries with a commit number above `after`.
    /// It passes over `most` of them and one more, however many there are.
    pub fn feed_names_more(&self, after: u64, most: usize) -> bool {
        let s = self.inner.now_telling();
        s.feed_after(after).nth(most).is_some()
    }

    /// The next page of one reader's feed, from its cursor (ST-8). Refused with
    /// [`words::FEED_GAP`] when the feed no longer keeps what follows the cursor: the reader
    /// then takes a fresh state and resyncs ([`crate::Op::Resync`]). A page holds keys, kinds
    /// and places; what this reader may see of them is the Gate's to judge as it hands them over.
    pub fn read_feed(&self, reader: &[u8], limit: usize) -> Result<FeedPage, Refusal> {
        self.inner.now_telling().read_feed(reader, limit)
    }

    /// A reader's cursor, when it has one.
    pub fn cursor(&self, reader: &[u8]) -> Option<Cursor> {
        self.inner.load_state().cursors.get(reader).copied()
    }

    /// The feed no longer keeps the entries of commits up to this one.
    pub fn feed_pruned_through(&self) -> u64 {
        self.inner.load_state().pruned_through
    }

    /// The declaration of a kind in the table handed in last.
    pub fn kind(&self, kind: &Name) -> Option<KindDecl> {
        self.inner.load_state().kinds.as_ref()?.get(kind).cloned()
    }

    fn blob_in_use(&self, hash: &BlobHash) -> Result<bool, Refusal> {
        let own = self.inner.now_telling();
        let uses = own.uses_of(hash);
        if let Some(unread) = own.lower.fault() {
            return Err(unread.to_a_writer());
        }
        Ok(uses != 0)
    }

    /// The large bytes with this hash, while a row uses them.
    pub fn blob(&self, hash: &BlobHash) -> Result<Option<Vec<u8>>, Refusal> {
        if !self.blob_in_use(hash)? {
            return Ok(None);
        }
        self.inner.engine.read_blob(hash)
    }

    /// The length of the large bytes with this hash, while a row uses them: what a caller judges a
    /// stretch on before it reads one ([`Store::blob_range`]).
    pub fn blob_len(&self, hash: &BlobHash) -> Result<Option<u64>, Refusal> {
        if !self.blob_in_use(hash)? {
            return Ok(None);
        }
        self.inner.engine.blob_len(hash)
    }

    /// One stretch of the large bytes with this hash, while a row uses them. `None` when no row
    /// uses them or the stretch ends past their end ([`Store::blob_len`] says the length first).
    pub fn blob_range(&self, hash: &BlobHash, range: core_rows::store::ByteRange) -> Result<Option<Vec<u8>>, Refusal> {
        match self.blob_range_checked(hash, range)? {
            BlobRangeOutcome::Ready(bytes) => Ok(Some(bytes)),
            BlobRangeOutcome::Missing | BlobRangeOutcome::PastEnd(_) => Ok(None),
        }
    }

    /// Validates the stretch against the authenticated length. For a chunked file only the
    /// chunks the stretch touches need to be opened and checked.
    pub fn blob_range_checked(
        &self,
        hash: &BlobHash,
        range: core_rows::store::ByteRange,
    ) -> Result<BlobRangeOutcome, Refusal> {
        if !self.blob_in_use(hash)? {
            return Ok(BlobRangeOutcome::Missing);
        }
        self.inner.engine.read_blob_range(hash, range)
    }

    /// How the large bytes with this hash are kept, while a row uses them (objective 52): their copies, each a
    /// packing at a place with its bytes there and when it was last read good, in the order a read takes them.
    /// `None` when no row uses them, and on an engine that keeps no copies to move (in memory, LMDB).
    pub fn large_kept(&self, hash: &BlobHash) -> Option<LargeKept> {
        if self.inner.now_telling().uses_of(hash) == 0 {
            return None;
        }
        self.inner.engine.large_kept(hash)
    }

    /// The list of large files held in memory now, for proofs that check it against the journal's
    /// head on the disk ([`Store::large_list_on_disk`]). `None` on an engine that keeps no files of
    /// pages.
    pub fn large_list_in_memory(&self) -> Option<Vec<LargeListEntry>> {
        self.inner.engine.large_list_in_memory()
    }

    /// The list of large files named by the journal's head on the disk now, read directly from the
    /// journal file. `None` on an engine that keeps no files of pages.
    pub fn large_list_on_disk(&self) -> Result<Option<Vec<LargeListEntry>>, Refusal> {
        self.inner.engine.large_list_on_disk()
    }

    /// The files of bodies the list in memory names now, newest first, for proofs that check it against the
    /// journal's head on the disk ([`Store::text_list_on_disk`]). `None` on an engine that keeps no files of pages.
    pub fn text_list_in_memory(&self) -> Option<Vec<LargeListCopy>> {
        self.inner.engine.text_list_in_memory()
    }

    /// The files of bodies the journal's head on the disk names now, read directly from the journal file.
    pub fn text_list_on_disk(&self) -> Result<Option<Vec<LargeListCopy>>, Refusal> {
        self.inner.engine.text_list_on_disk()
    }

    /// How the body of the row at `key` is kept at the store's moment ([`Snapshot::text_kept`]).
    pub fn text_kept(&self, key: &RowKey) -> Option<TextKept> {
        self.snapshot().text_kept(key)
    }

    /// THE MOMENT READS ARE READ AT from here on (objective 52, piece A3), as whoever drives the store tells it:
    /// the store reads no clock. A read that hashes a copy good (of a large file, of a body that left its page)
    /// marks that copy read good at this moment, in memory. [`Store::large_kept`] and [`Store::text_kept`] say it at
    /// once, and [`WriteHandle::keep_good_reads`] writes the marks into the list's head, a batch at a time. It never
    /// goes back, changes no answer and writes nothing.
    pub fn reads_at(&self, at: Moment) {
        self.inner.engine.reads_at(at.0);
    }

    /// THE WHOLE UNIT WAKES (objective 52, piece A3): of every file of bodies packed as one unit of which a thing was
    /// opened from the disk since the last call, the pieces not held in memory are read, so the next thing opened
    /// of that unit asks the disk for nothing. The first thing opened came at once, with its one piece: this is
    /// what follows it when the caller has the time. Gives how many pieces were read. Held under the one number
    /// of memory like every page: under a number too small for a piece the unit stays asleep and every thing of it
    /// is still opened, each with its own piece. Nothing is written and no answer changes.
    pub fn wake_units(&self) -> Result<u64, Refusal> {
        let now = self.inner.now();
        match now.stand() {
            Some(stand) => stand.wake().map_err(|unread| unread.to_a_reader()),
            None => Ok(0),
        }
    }

    /// Whether the word index (the inverted index over the documents the list rows give) is here, and its bytes.
    pub fn word_index_kept(&self) -> WordIndexKept {
        let now = self.inner.load_state();
        let words = &now.rows.words;
        WordIndexKept { here: !words.is_away(), bytes: words.index_bytes() }
    }

    /// How many rows use the large bytes with this hash.
    pub fn blob_uses(&self, hash: &BlobHash) -> u64 {
        self.inner.now_telling().uses_of(hash)
    }

    /// Every blob in use now, with its count of uses ([`Snapshot::blobs_in_use`]).
    pub fn blobs_in_use(&self) -> Vec<(BlobHash, u64)> {
        self.snapshot().blobs_in_use()
    }

    /// The blobs the row at `key` uses now ([`Snapshot::blobs_of_row`] of a raw snapshot).
    pub fn blobs_of_row(&self, key: &RowKey) -> Vec<BlobHash> {
        self.snapshot().blobs_of_row(key)
    }

    /// The bytes of a blob that `snapshot`'s moment uses, for an archive of that moment. Only a
    /// raw snapshot reads them ([`words::RAW_VIEW_ONLY`]): a blob is content, and a shown view
    /// cannot tell which row of an unknown kind it belongs to. `None` when that moment holds no
    /// use of it, or when a later commit dropped its last use and the file went since.
    pub fn blob_at(&self, snapshot: &Snapshot, hash: &BlobHash) -> Result<Option<Vec<u8>>, Refusal> {
        if snapshot.mode != SnapshotMode::Raw {
            return Err(Refusal::new(words::RAW_VIEW_ONLY, "the bytes of a blob are read from a raw snapshot only"));
        }
        if snapshot.let_go() {
            return Err(crate::pages::file::Unread::LetGo.to_a_reader());
        }
        let has = match snapshot.lower.try_get::<BlobUses>(&snapshot.blob_uses, hash) {
            Ok(uses) => uses.is_some(),
            Err(unread) => {
                if let Some(under) = &snapshot.lower.under {
                    under.fault.note(unread.clone());
                }
                return Err(unread.to_a_reader());
            }
        };
        if !has {
            return Ok(None);
        }
        self.inner.engine.read_blob(hash)
    }

    /// How many reads of this store's files could not be given since the open, whichever snapshot of it asked. The
    /// mark for [`Store::unread_since`].
    pub fn unread_so_far(&self) -> u64 {
        self.inner.unread.so_far()
    }

    /// The refusal of the last read that could not be given, when one came after the mark `so_far`
    /// ([`Store::unread_so_far`]): [`words::DAMAGED`] for a page that does not open, [`words::MOMENT_GONE`] for a
    /// file an erase removed under a reader. Such a read answered as if nothing were there. The Gate reads through
    /// many short snapshots; it takes the mark when an act begins and asks here before it commits and before it
    /// answers, so "could not be read" never ends as "no such row".
    pub fn unread_since(&self, so_far: u64) -> Option<Refusal> {
        self.inner.unread.since(so_far).map(|unread| unread.to_a_reader())
    }

    /// What the store holds of its files of pages in memory now, and what it did since the open: pages read from the
    /// disk, asks answered from memory, pages let go, the most bytes ever held at once. Counted, by no clock. `None`
    /// for an engine that keeps no pages.
    pub fn pages_held(&self) -> Option<PagesHeld> {
        self.inner.engine.pages_counted()
    }

    /// What may still hold, on this machine, bytes that a delete or a write over a row took out
    /// of the moment (Memory's memory-19), with what removes each ([`Carrier::removed_by`]). As
    /// data: the Gate's erase compares it with what it must see gone.
    pub fn old_carriers(&self) -> Result<Vec<Carrier>, Refusal> {
        let state = self.now();
        let engine = &self.inner.engine;
        let facts = engine.facts();
        let mut out = Vec::new();
        let log = engine.log_bytes();
        if facts.on_disk && log > 0 {
            out.push(Carrier::Log { bytes: log });
            if facts.image_generation > 0 {
                out.push(Carrier::Image { generation: facts.image_generation });
            }
        }
        if facts.superseded || (facts.pages > 0 && log > 0) {
            out.push(Carrier::Pages { files: facts.pages });
        }
        if let Some(bytes) = facts.free_page_bytes.filter(|b| *b > 0) {
            out.push(Carrier::FreePages { bytes });
        }
        let mut unused = Vec::new();
        for h in engine.blob_files()? {
            if state.try_uses_of(&h)? == 0 {
                unused.push(h);
            }
        }
        if !unused.is_empty() {
            out.push(Carrier::UnusedBlobFiles { hashes: unused });
        }
        if facts.on_disk {
            out.push(Carrier::FreedFileBlocks);
        }
        Ok(out)
    }
}

impl WriteHandle {
    /// Applies a change whole, or not at all (ST-2). Refused with [`words::STALE`] when an
    /// expectation no longer holds, with [`words::MARKER_NOT_YOURS`] when a marker to clear is no
    /// longer the one that was taken; the words of the feed and of blobs for those steps; and
    /// [`words::STOPPED`] after a write failed.
    pub fn apply(&mut self, change: Change) -> Result<Committed, Refusal> {
        let _call = WritingCall(self.inner.clone());
        let room = if frees_space(&change.ops) { Room::Reserve } else { Room::Ordinary };
        self.apply_change(change, false, None, false, room).map(|(committed, _, _)| committed)
    }

    // CHOICE[T20]: the held writer is this handle under `&mut`: the judgement reads the newest moment and the change
    // lands before any other write can, because every write of the store goes through the one handle.
    /// The held writer (card T20: the power is live at the moment of the write). Reads the newest
    /// moment, hands it to `judge`, and applies the change it answers, with no other write in
    /// between: the handle is the store's one writer and is held, under `&mut`, from the read to
    /// the publication. The Gate calls `judge_again` here at the commit's own moment; a refusal of
    /// the judgement writes nothing. Keep the judgement short: no body, no ask, nothing outside,
    /// no fold of the log (Secret's two phases run before and after this call, never inside it).
    ///
    /// The time the writer is held is from the read of the newest moment here to the publication
    /// in `commit` (ST29); the meter of the hold hangs on this function.
    pub fn apply_judged(&mut self, judge: impl FnOnce(&Snapshot) -> Result<Change, Refusal>) -> Result<Committed, Refusal> {
        let _call = WritingCall(self.inner.clone());
        let change = self.judge_at_the_newest_moment(judge)?;
        let room = if frees_space(&change.ops) { Room::Reserve } else { Room::Ordinary };
        self.apply_change(change, false, None, false, room).map(|(committed, _, _)| committed)
    }

    /// The judged door is one call from here: its caller holds the call's guard, so a judgement
    /// that refuses ends the call for the store's files too, and a stopped store judges nothing.
    fn judge_at_the_newest_moment(&self, judge: impl FnOnce(&Snapshot) -> Result<Change, Refusal>) -> Result<Change, Refusal> {
        self.inner.engine.seam().alive()?;
        let newest = Snapshot::of_store(&self.inner, SnapshotMode::Raw).1;
        let judged = judge(&newest);
        match newest.fault() {
            Some(refusal) => Err(refusal),
            None => judged,
        }
    }

    /// Applies a change as [`WriteHandle::apply`] does, and gives the proof that it landed: a
    /// [`ProofOfCommit`] that lists the digest of every row body the change put and that no
    /// other crate can make. Secret hands over the bytes of a lend or a reveal only against it
    /// (SE-7). The proof is given once the change is durable and readers see it; when the
    /// engine stops at any step, there is no proof.
    ///
    /// Once the Gate handed in the keystore's witness key ([`WriteHandle::take_witness_key`]),
    /// the proof also carries the witness of the commit: a tag over the store's name, the
    /// commit's number and the digests of the bodies, which Secret's `verify_commit` checks.
    ///
    /// The step profile's handle this handle carries ([`WriteHandle::carry_steps`]) is taken for this one commit: it
    /// reads where the store's build begins (here), where the journal's append is called, and the one sync of the
    /// journal from its entry to its return. With none, not one reading.
    pub fn apply_proved(&mut self, change: Change) -> Result<ProofOfCommit, Refusal> {
        let steps = self.steps.take();
        Step::StoreBuild.begins(steps.as_ref());
        let _call = WritingCall(self.inner.clone());
        let room = if frees_space(&change.ops) { Room::Reserve } else { Room::Ordinary };
        self.prove_change(change, steps.as_ref(), room)
    }

    /// Like [`WriteHandle::apply_proved`], drawing its record from the room kept back for an erase
    /// and the commits its sweep needs before compaction so they still land at a full place.
    pub fn apply_proved_from_reserve(&mut self, change: Change) -> Result<ProofOfCommit, Refusal> {
        let steps = self.steps.take();
        Step::StoreBuild.begins(steps.as_ref());
        let _call = WritingCall(self.inner.clone());
        self.prove_change(change, steps.as_ref(), Room::Reserve)
    }

    /// The step profile's handle of the call whose commit [`WriteHandle::apply_proved`] makes next (row
    /// step-profile-of-notes-find-and-create): the write path carries it for that commit alone. `None` carries none.
    pub fn carry_steps(&mut self, steps: Option<StepHandle>) {
        self.steps = steps;
    }

    /// [`WriteHandle::apply_proved`] under its caller's guard of the call.
    fn prove_change(
        &mut self,
        change: Change,
        steps: Option<&StepHandle>,
        room: Room,
    ) -> Result<ProofOfCommit, Refusal> {
        let (committed, bodies, _) = self.apply_change(change, true, steps, false, room)?;
        Ok(self.proof_of(committed, bodies))
    }

    /// Takes the keystore's witness key for this store (Secret's `Keystore::commit_witness_key`,
    /// asked by the Gate at open with the store's name: the file key's name, or any fresh id for
    /// a store in memory). From then on every [`ProofOfCommit`] carries the witness of its
    /// commit, and a keystore that gave the key accepts no proof without one. A second key
    /// replaces the first.
    // TRIAL[store-21]: the Store cannot check that the key's store is this store: its name is Secret's (the file key's name), outside the sealed files, and the Gate pairs the two.
    pub fn take_witness_key(&mut self, key: CommitWitnessKey) {
        self.witness = Some(key);
    }

    /// Takes the Gate's word on the constraints of the store, for every change from here on: the
    /// Gate reads the three risky Settings ([`crate::setting_keys`]) and calls this when one
    /// changes. A relaxed constraint lets the write through that it would refuse. The second open
    /// is a policy of the open alone: it stays as the store was opened, whatever `relaxed` says.
    pub fn relax(&mut self, relaxed: Relaxed) {
        self.relaxed = Relaxed { second_reader: self.relaxed.second_reader, ..relaxed };
    }

    /// Takes the Gate's word on the Setting `store.compression`: each record and each image written from here on is
    /// compressed before it is sealed (`true`), or sealed in its stored form as it is (`false`). The Store reads no
    /// Setting, so a handle starts with `false` until its caller hands the value in. What is on the disk stays as
    /// it was written and reads the same either way; the next compaction writes the whole state anew. The engine
    /// in memory and LMDB keep no compressed form ([`WriteHandle::keeps_compressed`] stays `false`).
    pub fn keep_compressed(&mut self, on: bool) {
        self.inner.engine.keep_compressed(on);
    }

    /// Whether what this handle writes now is compressed ([`WriteHandle::keep_compressed`]).
    pub fn keeps_compressed(&self) -> bool {
        self.inner.engine.keeps_compressed()
    }

    /// The constraints this handle holds relaxed (for the Gate's taint line: [`Relaxed::keys`]).
    pub fn relaxed(&self) -> Relaxed {
        self.relaxed
    }

    /// The store named by the witness key this handle holds, if it holds one.
    pub fn witnessed_store(&self) -> Option<Id> {
        self.witness.as_ref().map(CommitWitnessKey::store)
    }

    /// One change, under the guard of the public call that holds it (one guard per call: the
    /// store's files hear of its end once). With `may_wait`, its record may wait ([`WriteHandle::apply_or_wait`]):
    /// the last of the three says it does.
    fn apply_change(
        &mut self,
        change: Change,
        prove: bool,
        steps: Option<&StepHandle>,
        may_wait: bool,
        room: Room,
    ) -> Result<(Committed, BTreeSet<Id>, bool), Refusal> {
        let inner = self.inner.clone();
        inner.engine.seam().alive()?;
        STORE_LIFE.go(StoreState::Open, StoreMove::ApplyAChange, StoreState::Open)?;
        let current = inner.load_state();
        // Bytes that an unpaid erase debt names bind only under an act's own staging (need G38).
        let staged = |h: &BlobHash| {
            inner.engine.has_blob(h) && (self.open_stagings.contains_key(h) || !self.folder_bytes.erased_owed.owes(h))
        };
        let built = match timed_part(0, || current.build(&change, &staged, self.relaxed)) {
            Ok(built) => built,
            Err(refusal) => {
                CHANGE_LIFE.go(ChangeState::Staged, ChangeMove::ApplyAChange, ChangeState::Nothing)?;
                return Err(refusal);
            }
        };
        CHANGE_LIFE.go(ChangeState::Staged, ChangeMove::ApplyAChange, built.outcome)?;
        inner.engine.seam().reached(CommitStep::Checked)?;
        let seq = built.next.seq;
        let bodies = if prove { bodies_put(&change.ops, &built.next) } else { BTreeSet::new() };
        let bound: Vec<BlobHash> = change.ops.iter().filter_map(|op| if let Op::UseBlob { hash } | Op::UseBlobFor { hash, .. } = op { Some(*hash) } else { None }).collect();
        let deleted: BTreeSet<RowKey> = change.ops.iter().filter_map(|op| if let Op::Delete { key } = op { Some(key.clone()) } else { None }).collect();
        let any_token = self.relaxed.token_used_twice;
        let commit = crate::state::Grouped { seq, ops: change.ops, any_token };
        // The debt of the erase is durable before the delete lands (need G38): a crash after the
        // record, or a reach that fails, leaves it owed for the next tick or open. A row the
        // change puts back is not erased.
        if !deleted.is_empty() {
            let erased: BTreeSet<RowKey> = deleted
                .iter()
                .filter(|key| !built.next.rows.contains(key))
                .cloned()
                .collect();
            if !erased.is_empty() {
                self.check_room_for(&commit, room)?;
                self.owe_erase(&erased)?;
            }
        }
        let waits = self.commit_change(commit, built.next, steps, may_wait, room)?;
        // A binding commit gives back the hold of `stage_blob` alone: a hold until taken back stays.
        for hash in &bound {
            if let Some(holds) = self.open_stagings.get_mut(hash) {
                holds.until_bound = false;
                if holds.until_taken_back == 0 {
                    self.open_stagings.remove(hash);
                }
            }
        }
        let freed: Vec<BlobHash> = built
            .freed
            .iter()
            .copied()
            .filter(|hash| !self.open_stagings.contains_key(hash))
            .collect();
        if !freed.is_empty() {
            if self.beside.is_some() && freed.iter().any(|h| inner.engine.lists_large(h)) {
                // One switch of the journal at a time: a compaction written beside ends first,
                // before the head switches to drop freed entries from its list of large files.
                let _ = self.finish_beside();
            }
            // A file that cannot be removed now is removed by the sweep of the next open; a failed
            // switch or removal of a listed copy stops the store, so `BlobsFreed` surfaces it and
            // `reach_folders` clears no erase debt while stopped.
            let _ = inner.engine.remove_blobs(&freed);
        }
        // A delete revokes every lease that names the row (need G38). The commit stands; the erase stays
        // owed, in `folder_copies_of`, while the folder of such a lease is on the disk.
        if !deleted.is_empty() && self.folders_may_carry() && inner.engine.seam().alive().is_ok() {
            self.reach_folders();
        }
        inner.engine.seam().reached(CommitStep::BlobsFreed)?;
        Ok((Committed { seq }, bodies, waits))
    }

    /// The bytes of the records kept after the last image: what the next open replays one by
    /// one. The Gate compares it with its own limit at `tick`.
    pub fn log_bytes(&self) -> u64 {
        self.inner.engine.log_bytes()
    }

    /// Writes the whole state as one sealed image and starts a fresh log after it, so that an
    /// open reads the image and replays only what came after. The state readers see does not
    /// change. Interrupted at any step (a crash, a full disk), the store opens to exactly the
    /// state before it or after it, which are the same moment; after any failed step the store
    /// stops until it is opened again. When to compact is the caller's choice.
    pub fn compact(&mut self) -> Result<Compacted, Refusal> {
        // One image at a time: one written beside ends first (an erase's image must follow it).
        self.finish_beside()?;
        let _call = WritingCall(self.inner.clone());
        self.inner.engine.seam().alive()?;
        // TRIAL[store-16]: step 3's table has no move for compaction; it is the added row "open, compact, open".
        STORE_LIFE.go(StoreState::Open, StoreMove::Compact, StoreState::Open)?;
        if self.inner.engine.keeps_pages() {
            return self.flush(Taking::Few);
        }
        // The commits that wait go to the disk before the image captures the moment that holds them.
        let mut tail = hold(&self.inner.tail);
        self.inner.write_waiting(&mut tail)?;
        let current = self.inner.load_state();
        let log_bytes_before = self.inner.engine.log_bytes();
        let image_bytes = timed_part(3, || {
            self.inner.engine.compact(tail.next_record, &current)
        })?;
        self.image_bytes = image_bytes;
        self.image_due = false;
        Ok(Compacted { seq: current.seq, log_bytes_before, image_bytes })
    }

    /// A folder as a build of before format 8 left it after a compaction: the whole moment as one image, and a
    /// journal whose head names it. For the proofs of the carrying over, on a store that stands on no file yet.
    #[cfg(test)]
    pub(crate) fn compact_as_before(&mut self) -> Result<Compacted, Refusal> {
        let mut tail = hold(&self.inner.tail);
        self.inner.write_waiting(&mut tail)?;
        let current = self.inner.now();
        let on_files = current
            .stand()
            .is_some_and(|stand| !stand.rows.is_empty() || !stand.made.is_empty());
        assert!(!on_files, "an image of before holds a moment that stands on no file");
        let log_bytes_before = self.inner.engine.log_bytes();
        let image_bytes = self.inner.engine.image_of_before(tail.next_record, &current)?;
        Ok(Compacted { seq: current.seq, log_bytes_before, image_bytes })
    }

    /// Takes the Gate's word on the Setting `store.memory_bytes`, the one number of memory: no more than `bytes` are
    /// held of the files of pages (the opened pages, and the first keys and the filter of each file), and the page
    /// used longest ago goes first. `None`: every page read stays. It refuses nothing and changes no answer. An
    /// engine that keeps no pages (in memory, LMDB) holds its whole moment whatever the number.
    pub fn hold_pages_under(&mut self, bytes: Option<u64>) {
        let memory = bytes.map_or(Memory::Free, Memory::Most);
        self.inner.engine.hold_under(memory);
    }

    /// Takes the Gate's word on the Setting `store.room_bytes`: the most bytes the journal and the files of pages may
    /// take at their place. `None`: the disk's own end. A commit whose record would pass it is refused with
    /// [`words::NO_ROOM`] and nothing of it is written; what was written before reads, and an erase runs, without a
    /// new open: room is kept back from ordinary writes for it (the bytes of the journal's records, of the file of
    /// the words and of the largest file of pages, and 64 KiB). A merge of files that has no room does not begin.
    pub fn keep_within_room(&mut self, bytes: Option<u64>) {
        self.room_limited = bytes.is_some();
        self.inner.engine.keep_within(bytes);
    }

    /// Hands in what draws the random names of the files of pages (the Gate, from Secret's keystore). Until one is
    /// handed in, a name is the first bytes of the hash of a seal Secret makes for it, which draws fresh randomness
    /// there: the Store draws none itself either way.
    pub fn name_files_by(&mut self, source: NameSource) {
        self.names = Some(source);
    }

    fn fresh_name(&mut self) -> Result<FileName, Refusal> {
        if let Some(source) = &mut self.names {
            return Ok(FileName(source()));
        }
        let why = "this engine names no file of pages";
        let none = || Refusal::new(words::STOPPED, why.to_string());
        self.inner.engine.fresh_name().ok_or_else(none)
    }

    /// One compaction of the journal, on the writer's thread: the newest changes of the moment become one new file
    /// of pages, the fresh journal's head names the list with it, and the moment stands on that list.
    fn flush(&mut self, taking: Taking) -> Result<Compacted, Refusal> {
        let names = [self.fresh_name()?, self.fresh_name()?, self.fresh_name()?];
        let inner = self.inner.clone();
        // The commits that wait go to the disk before the file captures the moment that holds them.
        let mut tail = hold(&inner.tail);
        inner.write_waiting(&mut tail)?;
        let current = inner.now();
        let log_bytes_before = inner.engine.log_bytes();
        let frozen = current.frozen().zip(current.stand().cloned());
        let Some(((mut live, written), stand)) = frozen else {
            return Err(not_ended());
        };
        let job = Flush {
            written: &written,
            words: &current.rows.words,
            stand: &stand,
            facts: HeadFacts::of(&current),
            first_record: tail.next_record,
            names,
            beside: false,
            at_once: taking != Taking::Few,
            all: taking == Taking::All,
        };
        let flushed = timed_part(3, || inner.engine.flush(job))?;
        live.standing_on(flushed.stand);
        inner.publish(live);
        self.image_bytes = flushed.bytes;
        self.image_due = false;
        Ok(Compacted { seq: current.seq, log_bytes_before, image_bytes: flushed.bytes })
    }

    /// The compaction an erase asks for, with the commit at which the erase began: the newest changes become a file
    /// as in any compaction, and then every file that holds an older version of a row (or of anything kept beside the
    /// rows) changed or deleted after `since` is written again without it and the old file removed at once. The
    /// journal's records go with the compaction and the words' file is written whole by it. A snapshot taken before
    /// lets go: its next read ends [`words::MOMENT_GONE`], and the erase waits for none. An engine that keeps one
    /// image (in memory, LMDB) compacts as [`WriteHandle::compact`] does.
    pub fn compact_erasing(&mut self, since: u64) -> Result<Compacted, Refusal> {
        match self.inner.engine.keeps_pages() {
            true => self.compact_taking_out(Old::Since(since)),
            false => self.compact(),
        }
    }

    /// The compaction of an erase on files of pages: a flush, then each file that holds what `old` names written again.
    fn compact_taking_out(&mut self, old: Old<'_>) -> Result<Compacted, Refusal> {
        self.finish_beside()?;
        let _call = WritingCall(self.inner.clone());
        self.inner.engine.seam().alive()?;
        STORE_LIFE.go(StoreState::Open, StoreMove::Compact, StoreState::Open)?;
        let mut done = self.flush(Taking::FewAtOnce)?;
        self.inner.erased.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.erase_files(old, &mut done)?;
        Ok(done)
    }

    /// The second half of an erase, on a store whose newest changes are all in its files ([`Engine::erase`]).
    fn erase_files(&mut self, old: Old<'_>, done: &mut Compacted) -> Result<(), Refusal> {
        let inner = self.inner.clone();
        let tail = hold(&inner.tail);
        let current = inner.now();
        let stand = current.stand().cloned().expect("a moment of the journal stands on files");
        let _seq = current.seq;
        let inner_pub = inner.clone();
        let mut publish = |after: Arc<Stand>| {
            let mut now = inner_pub.now();
            now.standing_on(after);
            inner_pub.publish(now);
            // As in the initial flush, invalidate after switching and before unlinking files.
            inner_pub.erased.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        };
        let mut names = || self.fresh_name();
        let job = Erase {
            old,
            stand: &stand,
            facts: HeadFacts::of(&current),
            first_record: tail.next_record,
            names: &mut names,
            publish: &mut publish,
        };
        let erased = inner.engine.erase(job)?;
        done.image_bytes += erased.bytes;
        Ok(())
    }

    /// THE ONE WAY TO MOVE a long text (objective 52, piece A2): the bodies of the rows at `keys` are from here on
    /// kept in the folder packed as `packing` says, in files of bodies beside the files of rows; with `None`
    /// each lies in the page of its row again. The key, the place, the stamp and the kind of each row stay in
    /// its page, and its words where they were; a read gives the same row. The newest changes become a file
    /// first; then every file the move writes is written whole, the new file of bodies read back and hashed; then
    /// the head of the journal is switched to name them; then the files they were written from go. Stopped at
    /// any step before the switch the store has all it had, and the next open removes what was written; stopped
    /// after it the next open removes the old files. No record is written and no commit number moves. A key with
    /// no row, with an empty body, or kept so already is passed over. A row written again lies whole in its page:
    /// the body that left belongs to the version before, and an erase or a scrub takes it out of its file.
    /// `at`: the moment on the mover's clock, kept as the new file's last good read.
    ///
    /// Refused, with nothing changed: the engine keeps no files of pages ([`words::STOPPED`]).
    pub fn move_texts(
        &mut self,
        keys: &[RowKey],
        packing: Option<CopyPacking>,
        at: Moment,
    ) -> Result<TextsMoved, Refusal> {
        self.move_texts_to(keys, packing.as_slice(), at)
    }

    /// [`WriteHandle::move_texts`] INTO SEVERAL COPIES (objective 52, piece A3): the bodies are from here on kept
    /// as `packings` say, ONE COPY FOR EACH, in the order a read takes them, each copy a file of bodies of its own
    /// in the folder under its own name, every one read back and hashed before the one switch that names them
    /// all. With no packing each body lies in the page of its row again. A body kept so already, every copy good,
    /// is passed over. A body one of whose copies counts as missing moves like any other, so the copy is written
    /// again, and nothing is removed before the switch.
    ///
    /// Where the first packing says ONE UNIT, give the whole unit's keys in one call. A small
    /// tail packs together with new bodies, but sealed segments with good copies stay in place.
    /// The first thing opened needs only its piece; [`Store::wake_units`] wakes its segment.
    pub fn move_texts_to(
        &mut self,
        keys: &[RowKey],
        packings: &[CopyPacking],
        at: Moment,
    ) -> Result<TextsMoved, Refusal> {
        self.move_texts_to_with_segment_limits(
            keys,
            packings,
            at,
            crate::COLD_UNIT_SEGMENT_SEAL_BYTES,
            crate::COLD_UNIT_SEGMENT_MAX_BYTES,
        )
    }

    pub(crate) fn move_texts_to_with_segment_limits(
        &mut self,
        keys: &[RowKey],
        packings: &[CopyPacking],
        at: Moment,
        seal_bytes: u64,
        max_segment_bytes: u64,
    ) -> Result<TextsMoved, Refusal> {
        // One switch of the journal at a time: a compaction written beside ends first.
        self.finish_beside()?;
        let _call = WritingCall(self.inner.clone());
        self.inner.engine.seam().alive()?;
        if !self.inner.engine.keeps_pages() {
            let why = "this engine keeps no files of pages: no text of it moves";
            return Err(Refusal::new(words::STOPPED, why.to_string()));
        }
        STORE_LIFE.go(StoreState::Open, StoreMove::Compact, StoreState::Open)?;
        // The head a move writes holds no record: where the journal holds one, or names no list yet, the newest
        // changes become a file first (a compaction like any other, with its own steps).
        let inner = self.inner.clone();
        let waits = {
            let mut tail = hold(&inner.tail);
            inner.write_waiting(&mut tail)?;
            let current = inner.now();
            inner.engine.log_bytes() > 0
                || !inner.engine.lists_files()
                || current.has_unflushed_index()
        };
        if waits {
            self.flush(Taking::Few)?;
        }
        let tail = hold(&inner.tail);
        let current = inner.now();
        let stand = current.stand().cloned().expect("a moment of the journal stands on files");
        let mut names = || self.fresh_name();
        let place = CopyPlace::Folder;
        let in_folder = |packing: &CopyPacking| CopyPair { packing: *packing, place };
        let pairs: Vec<CopyPair> = packings.iter().map(in_folder).collect();
        let job = MoveTexts {
            keys,
            seal_bytes,
            max_segment_bytes,
            pairs: &pairs,
            at: at.0,
            stand: &stand,
            facts: HeadFacts::of(&current),
            first_record: tail.next_record,
            names: &mut names,
        };
        let (after, moved) = inner.engine.move_texts(job)?;
        let mut now = inner.now();
        now.standing_on(after);
        inner.publish(now);
        Ok(moved)
    }

    /// Lets the word index go: what a full place asks when the Owner's policy says so (the shipped policy stops
    /// before it). Its segments leave memory; the list rows, and the documents they give, stay. An ask that
    /// needs the index is answered from those documents one by one with the same rows and scores, while they are
    /// no more than `one_by_one_most`; above that it ends [`words::WORD_INDEX_BEING_MADE`], never as "nothing
    /// found". Gives the bytes let go. Nothing is written.
    pub fn let_go_of_word_index(&mut self, one_by_one_most: u64) -> Result<u64, Refusal> {
        self.finish_beside()?;
        let _call = WritingCall(self.inner.clone());
        self.inner.engine.seam().alive()?;
        let mut now = self.inner.now();
        let bytes = now.rows.words.let_go(one_by_one_most);
        self.inner.publish(now);
        Ok(bytes)
    }

    /// Makes the word index again from the documents the list rows gave, as an open makes it. Nothing is written.
    pub fn make_word_index_again(&mut self) -> Result<(), Refusal> {
        self.finish_beside()?;
        let _call = WritingCall(self.inner.clone());
        self.inner.engine.seam().alive()?;
        let mut now = self.inner.now();
        now.rows.words.make_again();
        self.inner.publish(now);
        Ok(())
    }

    /// THE ONE WAY TO MOVE a large file (objective 52, piece A1): the bytes of `hash`, which a row uses, are from
    /// here on kept as `pairs`, one copy each, in the order a read takes them. Every new copy in the folder is
    /// written in pieces (packed as its pair says, then sealed), read back and hashed; then the head of the journal
    /// is switched to name them; then the old bytes are removed. Stopped at any step before the switch the store
    /// has all it had, and the next open removes what was written; stopped after it the next open removes the old
    /// bytes. No record is written and no commit number moves: readers and answers stay as they are. `at`: the
    /// moment on the mover's clock, kept as each new copy's last good read.
    ///
    /// Refused, with nothing changed: no row uses the bytes ([`words::BLOB_NOT_IN_USE`]); no pair is in the
    /// folder (nothing is kept in memory alone); the engine keeps no files of pages ([`words::STOPPED`]).
    pub fn move_large(&mut self, hash: &BlobHash, pairs: &[CopyPair], at: Moment) -> Result<LargeMoved, Refusal> {
        // One switch of the journal at a time: a compaction written beside ends first.
        self.finish_beside()?;
        let _call = WritingCall(self.inner.clone());
        self.inner.engine.seam().alive()?;
        if self.inner.now().try_uses_of(hash)? == 0 {
            let hex = hash.to_hex();
            let why = format!("no row uses the large bytes {}: nothing of them moves", &hex[..12]);
            return Err(Refusal::new(words::BLOB_NOT_IN_USE, why));
        }
        if self.inner.engine.keeps_pages() && !self.inner.engine.lists_files() {
            // A store never compacted, or a folder of before the lists: its first compaction makes the list.
            STORE_LIFE.go(StoreState::Open, StoreMove::Compact, StoreState::Open)?;
            self.flush(Taking::Few)?;
        }
        let inner = self.inner.clone();
        let mut names = || self.fresh_name();
        let job = MoveLarge { hash, pairs, at: at.0, names: &mut names };
        inner.engine.move_large(job)
    }

    /// THE BATCH OF LAST GOOD READS (objective 52, piece A3): where a read since the last batch hashed a copy good
    /// ([`Store::reads_at`]), one switch of the journal's head writes when each copy was last read good, with every
    /// record carried as it is. Whoever keeps the marks of last use in batches calls this with them. True when a
    /// head was written. False, with nothing written, when no mark waits or the engine keeps no copies. Stopped
    /// before the switch the marks are the older ones, which is all that is lost: no answer rests on them.
    pub fn keep_good_reads(&mut self) -> Result<bool, Refusal> {
        if !self.inner.engine.good_reads_wait() {
            return Ok(false);
        }
        self.finish_beside()?;
        let _call = WritingCall(self.inner.clone());
        self.inner.engine.seam().alive()?;
        self.inner.engine.keep_good_reads()
    }

    /// True when a copy of the large bytes `hash` may be kept by the engine: as they were staged, or as an entry of
    /// the list. What an erase's debt waits for (need G38).
    pub(crate) fn may_keep_large(&self, hash: &BlobHash) -> bool {
        self.inner.engine.may_keep_blob(hash)
    }

    pub(crate) fn seam_alive(&self) -> bool {
        self.inner.engine.seam().alive().is_ok()
    }

    /// The compaction of a sweep (after an erase, a redaction, a cleanup of rows): when it is done, no file of the
    /// journal engine holds a version of a row, or of anything kept beside the rows, that the moment no longer has.
    /// On files of pages that is [`WriteHandle::compact_erasing`] from the first commit on, whatever the journal
    /// holds; an engine that keeps one image compacts when its log is not empty, as before. `None`: nothing was due.
    pub fn compact_leaving_no_older(&mut self) -> Result<Option<Compacted>, Refusal> {
        match self.inner.engine.keeps_pages() {
            true => self.compact_erasing(0).map(Some),
            false => self.compact_when_larger(0),
        }
    }

    /// [`WriteHandle::compact_leaving_no_older`] for the rows of `tables` alone: when it is done, no file of the
    /// journal engine holds a version of a row of theirs that the moment no longer has. A file that holds none stays as
    /// it is, with what else in it is old by now, so this costs what was written lately and not what the vault holds.
    pub fn compact_leaving_no_older_of(&mut self, tables: &[Name]) -> Result<Option<Compacted>, Refusal> {
        match self.inner.engine.keeps_pages() {
            true => self.compact_taking_out(Old::RowsOf(tables)).map(Some),
            false => self.compact_when_larger(0),
        }
    }

    /// Removes what the Store itself can of the old carriers ([`Store::old_carriers`]): it
    /// compacts when the log after the last image is not empty, so no record and no image holds
    /// a row the moment no longer has, and it removes every blob file no use holds. Gives what it
    /// did and the carriers it could not remove (LMDB's free pages, the disk's freed blocks).
    ///
    /// Bytes staged for a change not yet applied are removed too: stage them again after a scrub.
    pub fn scrub(&mut self) -> Result<Scrubbed, Refusal> {
        let compacted = match self.inner.engine.keeps_pages() {
            true => self.scrub_pages()?,
            false if self.inner.engine.log_bytes() > 0 => Some(self.compact()?),
            false => None,
        };
        let _call = WritingCall(self.inner.clone());
        self.inner.engine.seam().alive()?;
        let in_use = self.inner.now();
        let mut to_remove = Vec::new();
        for hash in self.inner.engine.blob_files()? {
            if in_use.try_uses_of(&hash)? == 0 {
                to_remove.push(hash);
            }
        }
        self.inner.engine.remove_blobs(&to_remove)?;
        for hash in &to_remove {
            self.open_stagings.remove(hash);
        }
        let removed = to_remove;
        // Card T11, store-23: the second engine's file copied without its free pages.
        let had_free_pages = self.inner.engine.facts().free_page_bytes.is_some_and(|b| b > 0);
        let free_pages_copied_away = had_free_pages && self.inner.engine.copy_compact()?;
        let store = Store { inner: self.inner.clone() };
        let left = store.old_carriers()?;
        Ok(Scrubbed { compacted, blob_files_removed: removed, free_pages_copied_away, left })
    }

    /// The compaction of a scrub on the journal: every file of the list and the newest changes become one file, which
    /// holds one version of each row and no mark of one gone, and the files it was made of go at once. None when the
    /// log is empty and no file may hold an older version.
    fn scrub_pages(&mut self) -> Result<Option<Compacted>, Refusal> {
        self.finish_beside()?;
        if self.inner.engine.log_bytes() == 0 && !self.inner.engine.facts().superseded {
            return Ok(None);
        }
        let _call = WritingCall(self.inner.clone());
        self.inner.engine.seam().alive()?;
        STORE_LIFE.go(StoreState::Open, StoreMove::Compact, StoreState::Open)?;
        let mut done = self.flush(Taking::All)?;
        self.inner.erased.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        // A file of bodies may hold a body its row no longer names: those go too, as in an erase from the first
        // commit on, and with them the marks "gone" that stayed for them.
        let bodies = self.inner.now().stand().is_some_and(|stand| !stand.bodies.is_empty());
        if bodies {
            self.erase_files(Old::Since(0), &mut done)?;
        }
        Ok(Some(done))
    }

    /// Compacts only when the log after the last image holds more than `limit` bytes (the
    /// number is the caller's: the Gate's `tick` hands in its Setting). `None` when it does not.
    pub fn compact_when_larger(&mut self, limit: u64) -> Result<Option<Compacted>, Refusal> {
        let _call = WritingCall(self.inner.clone());
        if self.inner.engine.log_bytes() <= limit {
            return Ok(None);
        }
        self.compact().map(Some)
    }

    /// The bytes of the last image this handle wrote or its store opened from, as kept ([`Compacted::image_bytes`]);
    /// 0 before the first.
    pub fn image_bytes(&self) -> u64 {
        self.image_bytes
    }

    /// The tick's compaction: compacts when the log after the last image holds more than the larger of `floor`
    /// (the Setting `store.compaction_threshold_bytes`) and the bytes of that image. A fixed limit alone writes
    /// the whole image again every `floor` bytes of log, so an old vault wrote more for each act the larger it
    /// grew; with the image as the limit, the bytes written whole stay within those of the log written since.
    /// An erase still compacts at once with [`WriteHandle::compact_when_larger`] and a limit of 0.
    ///
    /// The first image after a vault of before was opened is due whatever the log holds: such a vault closed right
    /// after a compaction has an empty log, and each open would read its old image again until some commit came.
    pub fn compact_past_image(&mut self, floor: u64) -> Result<Option<Compacted>, Refusal> {
        if self.image_due {
            return self.compact().map(Some);
        }
        self.compact_when_larger(self.log_kept(floor))
    }

    /// How many bytes of log the tick's compaction leaves standing while no image is due.
    /// On an engine that keeps files of pages, a compaction writes what changed (plus any merged
    /// files), so the log and the newest changes in memory stay bounded by `floor`
    /// (`store.compaction_threshold_bytes`), never growing with merged files or a scrub.
    fn log_kept(&self, floor: u64) -> u64 {
        if self.inner.engine.keeps_pages() {
            floor
        } else {
            floor.max(self.image_bytes)
        }
    }

    /// [`WriteHandle::compact_past_image`] with the image written beside the writer's thread (q178): the moment is
    /// handed to a thread that encodes, seals and writes the image whole on the disk, and only then cuts the log
    /// (the records appended meanwhile follow the new image in the fresh log). The writer goes on committing; one
    /// image at a time. Gives the image that ended since the last call, if one did; an engine that writes its image
    /// only whole compacts here as `compact_past_image` does.
    pub fn compact_past_image_beside(&mut self, floor: u64) -> Result<Option<Compacted>, Refusal> {
        if let Some(thread) = &self.beside {
            if !thread.is_finished() {
                return Ok(None);
            }
            return self.finish_beside();
        }
        if !self.inner.engine.keeps_pages() {
            return self.compact_past_image(floor);
        }
        let _call = WritingCall(self.inner.clone());
        let log_bytes_before = self.inner.engine.log_bytes();
        if !self.image_due && log_bytes_before <= self.log_kept(floor) {
            return Ok(None);
        }
        self.inner.engine.seam().alive()?;
        STORE_LIFE.go(StoreState::Open, StoreMove::Compact, StoreState::Open)?;
        let taking = std::time::Instant::now();
        let names = [self.fresh_name()?, self.fresh_name()?, self.fresh_name()?];
        // The commits that wait go to the disk before the file captures the moment that holds them.
        let mut tail = hold(&self.inner.tail);
        self.inner.write_waiting(&mut tail)?;
        let current = self.inner.now();
        let frozen = current.frozen().zip(current.stand().cloned());
        let Some(((live, written), stand)) = frozen else {
            return Err(not_ended());
        };
        self.inner.engine.begin_image()?;
        let first_record = tail.next_record;
        let prev = current.clone();
        // From here the writer's changes are the newest, over those the thread writes.
        self.inner.publish(live);
        let (inner, began) = (self.inner.clone(), std::time::Instant::now());
        drop(tail);
        image_trace(format_args!("began {} {}", current.seq, taking.elapsed().as_micros()));
        let spawned = std::thread::Builder::new().name("store-image".into()).spawn(move || {
            let seq = current.seq;
            let done = timed_part(3, || {
                let job = Flush {
                    written: &written,
                    words: &current.rows.words,
                    stand: &stand,
                    facts: HeadFacts::of(&current),
                    first_record,
                    names,
                    beside: true,
                    at_once: false,
                    all: false,
                };
                let flushed = inner.engine.flush(job)?;
                let (image_bytes, carried) = (flushed.bytes, inner.engine.log_bytes());
                let elapsed = began.elapsed().as_millis();
                image_trace(format_args!("whole {seq} {image_bytes} {elapsed} {carried}"));
                let beside = Beside { stand: flushed.stand };
                Ok((Compacted { seq, log_bytes_before, image_bytes }, Some(beside)))
            });
            if done.is_err() {
                // The changes it was writing stay in memory under the newest, and no later compaction can take them:
                // the store stops, and the next open reads them from the journal.
                inner.engine.drop_image();
                inner.engine.seam().stop();
            }
            done
        });
        match spawned {
            Ok(thread) => {
                self.beside = Some(thread);
                Ok(None)
            }
            Err(e) => {
                self.inner.publish(prev);
                self.inner.engine.drop_image();
                Err(Refusal::new(words::STOPPED, format!("no thread to write the image beside: {e}")))
            }
        }
    }

    /// Waits for a compaction running beside the writer, when one is, and publishes its files.
    pub fn finish_compaction(&mut self) -> Result<Option<Compacted>, Refusal> {
        self.finish_beside()
    }

    /// Waits for the compaction beside, when one is: the moment stands on its list of files from here, and its bytes
    /// are the last compaction's.
    fn finish_beside(&mut self) -> Result<Option<Compacted>, Refusal> {
        let Some(thread) = self.beside.take() else { return Ok(None) };
        let (done, beside) = thread.join().unwrap_or_else(|_| {
            self.inner.engine.drop_image();
            self.inner.engine.seam().stop();
            Err(Refusal::new(words::STOPPED, "the thread that wrote the image beside ended in a panic".to_string()))
        })?;
        self.image_bytes = done.image_bytes;
        if let Some(Beside { stand }) = beside {
            // Only this handle publishes a moment, so the one read here is the newest until it is put back.
            let mut now = self.inner.now();
            now.standing_on(stand);
            self.inner.publish(now);
        }
        self.image_due = false;
        Ok(Some(done))
    }

    /// Hands the Store the table of kinds (step 2, 4.3; ST-7). Rows of a kind not in it are kept
    /// untouched and shown to nobody. The table is kept, so a store opened again knows what it
    /// knew.
    ///
    /// The table changes which rows a shown view holds. It moves no reader and takes no commit
    /// number (card T8): the feed tells every change of every key, whatever its kind, so a
    /// reader that was told of a row is told when it goes, known kind or not. What a newly known
    /// kind owes (its index) is work owed by a marker, written by whoever installs the pack.
    ///
    /// The same table as the store holds is no write. A reader beside the writer is told the
    /// table it already holds; any other store checks first that it writes, so a store stopped
    /// after a write that did not finish refuses ([`words::STOPPED`]) whatever the table.
    pub fn set_kinds(&mut self, kinds: &Register<KindDecl>) -> Result<Committed, Refusal> {
        let _call = WritingCall(self.inner.clone());
        let current = self.inner.now_telling();
        let table: BTreeMap<Name, KindDecl> = kinds.iter().map(|d| (d.what.name.clone(), d.what.clone())).collect();
        let same = current.kinds.as_deref() == Some(&table);
        if !(same && self.inner.engine.seam().reads_only()) {
            self.inner.engine.seam().alive()?;
        }
        if same {
            return Ok(Committed { seq: current.seq });
        }
        let next = current.with_kinds(table);
        if let Some(unread) = next.lower.fault() {
            return Err(unread.to_a_writer());
        }
        let next = next.with_own_fault();
        let seq = next.seq;
        let listed = next.kinds.as_ref().map(|k| k.values().cloned().collect()).unwrap_or_default();
        self.inner.engine.seam().reached(CommitStep::Checked)?;
        self.commit(&Record::Kinds { seq, table: listed }, next, None, Room::Ordinary)?;
        Ok(Committed { seq })
    }

    /// Keeps `index` beside the rows of its table from this moment on ([`View::indexed`]).
    /// This takes no commit and writes nothing now. If the files may hold rows of the table
    /// but do not hold the index, the next tick writes it to avoid a scan at every open.
    /// An index already kept under its name stays.
    /// If any page cannot be read while building or updating it, the fault is told ([`Store::unread_since`]) and
    /// no partial index is kept or named whole in the next compaction's head.
    pub fn keep_index(&mut self, index: RowIndex) {
        let own = self.inner.now_telling();
        if let Ok((next, owed)) = own.try_with_index(index) {
            self.inner.publish(next);
            self.image_due |= owed && !self.inner.engine.seam().reads_only();
        }
    }

    /// Drops the feed that no reader needs any more (ST-8). `retention` is the Setting
    /// `feeds.retention`, in milliseconds of the recording clock: a cursor moved within it holds
    /// the feed at its place; a cursor idle for longer does not, and its reader is told of the
    /// gap. Called by the Gate at `tick`, with `now` read there. Gives the commit up to which the
    /// feed is no longer kept.
    pub fn prune_feed(&mut self, now: Moment, retention: u64) -> Result<u64, Refusal> {
        self.prune_feed_held(now, retention, None)
    }

    /// [`Self::prune_feed`], keeping besides the entries after `held`: the commit a sender's peer applied last, from
    /// which the sender hands it only what changed (Replica's `units_for_rows`). A hold kept in memory, not a cursor:
    /// a sender that opens again passes over the whole vault once for each peer.
    pub fn prune_feed_held(&mut self, now: Moment, retention: u64, held: Option<u64>) -> Result<u64, Refusal> {
        let _call = WritingCall(self.inner.clone());
        self.inner.engine.seam().alive()?;
        let current = self.inner.load_state();
        let through = held.map_or(current.prune_floor(now, retention), |held| current.prune_floor(now, retention).min(held).max(current.pruned_through));
        if through == current.pruned_through {
            return Ok(through);
        }
        self.inner.engine.seam().reached(CommitStep::Checked)?;
        self.commit(&Record::Prune { through }, current.pruned(through), None, Room::Reserve)?;
        Ok(through)
    }

    /// Keeps large bytes beside the rows, sealed with the file key, before the commit that uses
    /// them ([`crate::Op::UseBlob`]). Bytes already kept are not written again. Bytes staged for
    /// a commit that never lands are removed at the next open. Until a commit binds them or
    /// [`Self::unstage_blob`] takes them back, no commit removes their file.
    pub fn stage_blob(&mut self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        let hash = self.write_staged(bytes)?;
        self.open_stagings.entry(hash).or_default().until_bound = true;
        Ok(hash)
    }

    /// Stages as [`Self::stage_blob`] does, with one hold that no commit gives back, also one that binds the bytes:
    /// only [`Self::unstage_blob`] does. Each call is one holder (an act of the Gate, a run of rows that arrive): its
    /// file stays while any holder holds it, whatever another holder binds or drops, and until the next open at most.
    pub fn stage_blob_until_taken_back(&mut self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        let hash = self.write_staged(bytes)?;
        self.open_stagings.entry(hash).or_default().until_taken_back += 1;
        Ok(hash)
    }

    /// Opens an upload under `upload_id`: large bytes that come a piece at a time, for a file too long to be handed
    /// over whole. Nothing of it is kept until [`Self::finish_blob_upload_until_taken_back`]; an upload still open
    /// when the store closes is dropped. `now_ms` is read by [`Self::sweep_blob_uploads`] alone.
    pub fn begin_blob_upload(&mut self, upload_id: Id, now_ms: u64) -> Result<(), Refusal> {
        self.inner.engine.begin_blob_upload(upload_id, now_ms)
    }

    /// Takes the next piece of an upload, of any length, and gives the offset after it. `offset` is where the piece
    /// begins: when the upload stands elsewhere the piece is refused ([`words::STAGING_NOT_WRITTEN`]) and nothing
    /// changes. An empty piece only says the upload is still wanted. A write the disk refuses ends the upload.
    pub fn append_blob_upload(&mut self, upload_id: Id, offset: u64, chunk: &[u8], now_ms: u64) -> Result<u64, Refusal> {
        self.inner.engine.append_blob_upload(upload_id, offset, chunk, now_ms)
    }

    /// Where the upload stands: the offset its next piece begins at. `None` when it is not open.
    pub fn blob_upload_offset(&self, upload_id: Id) -> Option<u64> {
        self.inner.engine.blob_upload_offset(upload_id)
    }

    /// Ends an upload and keeps its bytes as [`Self::stage_blob_until_taken_back`] keeps a staging, with one hold
    /// that [`Self::unstage_blob`] gives back. A refusal ends the upload too, unless the store had stopped before.
    pub fn finish_blob_upload_until_taken_back(&mut self, upload_id: Id) -> Result<BlobUploadFinished, Refusal> {
        // A stopped store answers no retry as kept: its last write of these bytes may not be durable.
        self.inner.engine.seam().alive()?;
        let done = self.inner.engine.finish_blob_upload(upload_id)?;
        self.open_stagings.entry(done.hash).or_default().until_taken_back += 1;
        Ok(done)
    }

    /// Ends an upload and drops its bytes. False when it is not open.
    pub fn cancel_blob_upload(&mut self, upload_id: Id) -> Result<bool, Refusal> {
        self.inner.engine.cancel_blob_upload(upload_id)
    }

    /// Cancels every upload that took no piece in the `ttl_ms` before `now_ms`, and gives how many.
    pub fn sweep_blob_uploads(&mut self, now_ms: u64, ttl_ms: u64) -> Result<usize, Refusal> {
        self.inner.engine.sweep_blob_uploads(now_ms, ttl_ms)
    }

    /// The bytes of a staging this handle holds open (staged by [`Self::stage_blob`] or
    /// [`Self::stage_blob_until_taken_back`], and no hold given back yet), read whole; `None` for any other hash. Need
    /// G23: the Gate hands a runner the code an act staged. It can NOT read bytes no staging holds, also not bytes a
    /// row uses ([`Store::blob`] reads those).
    pub fn staged_blob(&self, hash: &BlobHash) -> Result<Option<Vec<u8>>, Refusal> {
        if !self.open_stagings.contains_key(hash) {
            return Ok(None);
        }
        self.inner.engine.read_blob(hash)
    }

    /// Writes the file of `bytes` unless it is there. Held also when a row already uses these bytes: an inner act may
    /// drop that row before the holder binds them.
    fn write_staged(&mut self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        let hash = BlobHash::of(bytes);
        // A stopped store answers no retry as kept: its last write of these bytes may not be durable.
        self.inner.engine.seam().alive()?;
        if !self.inner.engine.has_blob(&hash) {
            self.inner.engine.stage_blob(&hash, bytes)?;
        }
        Ok(hash)
    }

    /// True while an act holds the staged file of `hash` ([`Self::stage_blob`] and its kin).
    pub(crate) fn act_holds(&self, hash: &BlobHash) -> bool {
        self.open_stagings.contains_key(hash)
    }

    /// Removes the staged file of `hash` when no act holds it and no row uses it: what an erase
    /// still owes of the bytes it erased. Need G38.
    pub(crate) fn release_folder_staging(&mut self, hash: &BlobHash) -> Result<(), Refusal> {
        if self.act_holds(hash)
            || self.inner.now().try_uses_of(hash)? > 0
            || !self.inner.engine.may_keep_blob(hash)
        {
            return Ok(());
        }
        if self.beside.is_some() && self.inner.engine.lists_large(hash) {
            self.finish_beside()?;
        }
        self.inner.engine.remove_blob(hash)
    }

    /// Gives back one hold on staged bytes (one of [`Self::stage_blob_until_taken_back`] while any stands, else that
    /// of [`Self::stage_blob`]), and removes their file when no hold stands and no row uses them: the commit they were
    /// staged for did not land. A stopped store removes nothing: the record of the commit that failed may be in the
    /// journal, and the next open then reads it back with its row's use of these bytes; that open removes what no row uses.
    pub fn unstage_blob(&mut self, hash: &BlobHash) -> Result<(), Refusal> {
        let still_held = self.open_stagings.get_mut(hash).is_some_and(|holds| {
            if holds.until_taken_back > 0 {
                holds.until_taken_back -= 1;
            } else {
                holds.until_bound = false;
            }
            holds.until_bound || holds.until_taken_back > 0
        });
        if !still_held {
            self.open_stagings.remove(hash);
        }
        self.inner.engine.seam().alive()?;
        if still_held || self.inner.now().try_uses_of(hash)? > 0 {
            return Ok(());
        }
        if self.beside.is_some() && self.inner.engine.lists_large(hash) {
            self.finish_beside()?;
        }
        self.inner.engine.remove_blob(hash)
    }

    /// Makes one record of the Store's own (a table of kinds, a prune) durable, then shows its moment to readers. The
    /// commits that wait go first, as their own record ([`group`]). `steps`: the step profile's handle of the call the
    /// record is for, read where the journal's append is called.
    fn commit(
        &mut self,
        record: &Record,
        next: State,
        steps: Option<&StepHandle>,
        room: Room,
    ) -> Result<(), Refusal> {
        let inner = self.inner.clone();
        let mut tail = hold(&inner.tail);
        inner.write_waiting(&mut tail)?;
        inner.append(&mut tail, record, steps, room)?;
        timed_part(2, || inner.publish(next));
        drop(tail);
        inner.engine.seam().reached(CommitStep::Published)
    }
}

/// True when a change only deletes rows, drops large bytes or clears markers, so it frees space
/// and may draw its record from the room kept back at a full place.
pub(super) fn frees_space(ops: &[Op]) -> bool {
    !ops.is_empty()
        && ops.iter().all(|op| {
            matches!(
                op,
                Op::Delete { .. }
                    | Op::DropBlob { .. }
                    | Op::DropBlobFor { .. }
                    | Op::Clear { .. }
            )
        })
}

/// What [`WriteHandle::apply_or_wait`] gives.
#[derive(Debug)]
pub enum Landed {
    /// The change is on the disk and published: the proof [`WriteHandle::apply_proved`] gives.
    Proved(ProofOfCommit),
    /// The change is published and its record waits for the next record that must be durable: no proof.
    Waiting(Committed),
}

impl Landed {
    /// The answer [`WriteHandle::apply`] gives for the same change.
    pub fn committed(&self) -> Committed {
        match self {
            Landed::Proved(proof) => proof.committed(),
            Landed::Waiting(committed) => *committed,
        }
    }
}

/// The digests of the row bodies a change put that the moment after it holds (a put overwritten
/// later in the same change is not listed).
fn bodies_put(ops: &[Op], next: &State) -> BTreeSet<Id> {
    ops.iter()
        .filter_map(|op| match op {
            Op::Put { key, row } if next.rows.get(key).is_some_and(|r| r.body == row.body) => {
                Some(committed_body_digest(&row.body))
            }
            _ => None,
        })
        .collect()
}

/// The proof that a change landed, given only by [`WriteHandle::apply_proved`] once the change
/// is durable and published. It lists the digest
/// ([`core_secret::committed_body_digest`]) of every row body the change put.
///
/// Its fields are private and it has no public constructor, no `Default`, no `Clone` and no
/// serde, so no other crate can make one:
///
/// ```compile_fail
/// let forged = core_store::ProofOfCommit { committed: core_rows::store::Committed { seq: 1 }, bodies: Default::default(), witness: None };
/// ```
// TRIAL[store-15]: Secret's `hand_over` takes any `&dyn CommitProof`; this type cannot be forged, but any crate can implement the trait for a type of its own.
#[derive(Debug)]
pub struct ProofOfCommit {
    committed: Committed,
    bodies: BTreeSet<Id>,
    /// The witness of the commit by the key the Gate handed in; none before it did.
    witness: Option<CommitWitness>,
}

impl ProofOfCommit {
    /// The answer [`WriteHandle::apply`] gives for the same change.
    pub fn committed(&self) -> Committed {
        self.committed
    }
    pub fn seq(&self) -> u64 {
        self.committed.seq
    }
    /// The digests of the row bodies the change put, in order of the digest.
    pub fn bodies(&self) -> impl Iterator<Item = &Id> {
        self.bodies.iter()
    }
}

impl CommitProof for ProofOfCommit {
    fn holds_body(&self, digest: &Id) -> bool {
        self.bodies.contains(digest)
    }
    fn witness(&self) -> Option<&CommitWitness> {
        self.witness.as_ref()
    }
}

/// Whether the Store's word index is here ([`Store::word_index_kept`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WordIndexKept {
    /// False while it is let go ([`WriteHandle::let_go_of_word_index`]) and not made again.
    pub here: bool,
    /// The bytes its segments hold in memory now.
    pub bytes: u64,
}

/// What a compaction did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Compacted {
    /// The last commit the image holds.
    pub seq: u64,
    /// The bytes of the log before the compaction (the log after it is empty).
    pub log_bytes_before: u64,
    /// The bytes of the image as kept: its compressed form, or its plain encoding where it was not compressed
    /// (sealing adds a few dozen).
    pub image_bytes: u64,
}

/// The named steps of ST-2 ([`crate::StoreStep`]): where a proof's files stop a commit or a compaction.
impl WriteHandle {
    /// The number of steps of one commit.
    pub const COMMIT_STEPS: usize = CommitStep::ALL.len();

    /// The number of steps of one compaction.
    pub const COMPACTION_STEPS: usize = CompactionStep::ALL.len();

    /// The files handed in at open (`None` for a store in memory).
    pub fn files(&self) -> Option<&Arc<dyn StoreFiles>> {
        self.inner.engine.seam().files()
    }

    /// The latest published immutable moment readers see.
    pub(crate) fn current_state(&self) -> Arc<State> {
        self.inner.load_state()
    }
}

/// Outcome of a single-pass checked blob stretch read ([`Store::blob_range_checked`]).
pub enum BlobRangeOutcome {
    /// No row uses the blob (or its bytes are absent).
    Missing,
    /// The requested stretch ends past the blob's actual length (in bytes).
    PastEnd(u64),
    /// The validated stretch bytes.
    Ready(Vec<u8>),
}

impl BlobRangeOutcome {
    /// Engines and file formats which give the whole blob can hand its buffer on unchanged.
    pub(crate) fn from_plain(bytes: Option<Vec<u8>>, range: crate::ByteRange) -> Self {
        let Some(bytes) = bytes else {
            return Self::Missing;
        };
        let len = bytes.len() as u64;
        let Some(end) = range.from.checked_add(range.len).filter(|end| *end <= len) else {
            return Self::PastEnd(len);
        };
        if range.from == 0 && end == len {
            return Self::Ready(bytes);
        }
        Self::Ready(bytes[range.from as usize..end as usize].to_vec())
    }
}

#[cfg(test)]
mod range_tests {
    use super::*;
    use crate::tests::{K, T, commit, place};
    use crate::{Batch, Draft};
    use proofs_harness::proptest::prelude::*;

    #[test]
    fn exclusive_kept_pages_match_the_whole_walk() {
        let (store, mut writer) = Store::open_in_memory();
        for n in 0..=6 {
            if n != 0 {
                let table = if n % 2 == 0 { T } else { crate::tests::UNKNOWN };
                let key = RowKey::new(table, vec![n]);
                commit(&mut writer, Batch::new().put(Draft::new(key, K, place(), vec![n])));
            }
            let snapshot = store.snapshot();
            let expected: Vec<_> = snapshot.rows_kept().collect();
            for size in 1..=4 {
                let mut after = None;
                for page in expected.chunks(size) {
                    let got: Vec<_> = snapshot.rows_kept_from(after).take(size).collect();
                    assert_eq!(got, page);
                    after = page.last().map(|(key, _)| key);
                }
                assert!(snapshot.rows_kept_from(after).next().is_none());
            }
        }
    }

    #[test]
    fn a_checked_stretch_distinguishes_missing_bytes_from_an_invalid_range() {
        use crate::tests::{key, put};
        use core_rows::store::ByteRange;

        let (store, mut writer) = Store::open_in_memory();
        let hash = writer.stage_blob(b"abcd").unwrap();
        let read = |from, len| store.blob_range_checked(&hash, ByteRange { from, len }).unwrap();
        assert!(matches!(read(0, 4), BlobRangeOutcome::Missing));
        commit(&mut writer, put("r", "row").use_blob(key("r"), hash));
        for (from, len) in [(0, 4), (1, 2), (4, 0)] {
            let BlobRangeOutcome::Ready(bytes) = read(from, len) else {
                panic!("valid stretch refused");
            };
            assert_eq!(bytes, &b"abcd"[from as usize..(from + len) as usize]);
        }
        for (from, len) in [(4, 1), (1, u64::MAX)] {
            assert!(matches!(read(from, len), BlobRangeOutcome::PastEnd(4)));
        }
    }

    // Short, often adjacent prefixes exercise ties and splits on the row key.
    fn bytes() -> impl Strategy<Value = Vec<u8>> {
        prop::collection::vec(prop_oneof![Just(0), Just(255), any::<u8>()], 0..5)
    }

    proptest! {
        #[test]
        fn indexed_ranges_agree_with_sorted_rows(
            entries in prop::collection::btree_map(bytes(), bytes(), 1..50),
            lo in bytes(),
            hi in prop::option::of(bytes()),
            limit in 0usize..15,
        ) {
            let (store, mut writer) = Store::open_in_memory();
            let index = RowIndex {
                name: Name::new("test.by_body"),
                table: T,
                keys: |row| [row.body.clone()].into(),
            };
            writer.keep_index(index.clone());
            let mut batch = Batch::new();
            for (key, value) in entries {
                batch = batch.put(Draft::new(RowKey::new(T, key), K, place(), value));
            }
            commit(&mut writer, batch);
            let view = store.snapshot();
            let mut want: Vec<_> = view.scan(&T, b"").into_iter()
                .map(|(_, r)| (r.body.clone(), r))
                .filter(|(k, _)| *k >= lo && hi.as_ref().is_none_or(|h| k < h))
                .collect();
            want.sort_by(|a, b| a.0.cmp(&b.0));
            for newest in [false, true] {
                let got = view.indexed_range(&index.name, &lo, hi.as_deref(), limit, newest);
                prop_assert_eq!(got.unwrap(), &want[..limit.min(want.len())]);
                want.reverse();
            }
        }
    }
}
