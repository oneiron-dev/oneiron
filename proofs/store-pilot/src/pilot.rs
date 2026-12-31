//! The system under test: the real Store on disk in a temporary folder, the model beside it, and
//! the comparison of the two after every call.
//!
//! The model lives here, not in the reference state machine of `proptest-state-machine`: that
//! state is computed before the Store runs, and after a crash the model must follow what the
//! Store really kept (the change whole, or nothing of it).

use crate::calls::{
    Call, ChangePlan, ExpectPlan, OpPlan, Plan, ScanView, Source, StoreCalls, StoreCallsLargeFiles,
    StoreCallsWithBrokenModel, Target,
};
use crate::calls::{PackingPlan, PairsPlan};
use crate::model::{self, Model, Token};
use core_store::{CopyPacking, CopyPair, CopyPlace, FolderFiles, LargeKept, PackCodec, unpack};
use core_store::{StepFiles, StopAfter};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal, Register, RegisterBuilder};
use core_rows::scope::{Axis, Moment, Place};
use core_secret::{CommitProof, CommitWitness, FileKey, Keystore};
use core_rows::store::{BlobHash, Change, Expectation, Expected, FeedEntry, KindDecl, Marker, Op, Row, RowKey, Shape, Stamp, View, words};
use core_store::{
    Carrier, CommitStep, Compacted, CompactionStep, FeedItem, Removal, Snapshot, SnapshotMode,
    Store, WriteHandle,
};
use proptest_state_machine::StateMachineTest;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const P: Purpose = Purpose::new("pilot.store");
pub const BUILD: &str = "pilot-build-1";
const OTHER_BUILD: &str = "pilot-build-2";
/// Snapshots held at once (ST-5); the oldest goes first.
pub(crate) const HELD: usize = 4;
const TAKEN: usize = 8;

// The small spaces the calls draw from, so that keys, markers and readers collide.
fn table(i: usize) -> Name {
    if i % 2 == 0 { Name::new("pilot.note") } else { Name::new("pilot.task") }
}
fn row_key(i: usize) -> RowKey {
    match i % 4 {
        0 => RowKey::new(table(0), &b"k0"[..]),
        1 => RowKey::new(table(0), &b"k1"[..]),
        2 => RowKey::new(table(0), &b"k2"[..]),
        _ => RowKey::new(table(1), &b"k0"[..]),
    }
}
fn key_space() -> Vec<RowKey> {
    (0..4).map(row_key).collect()
}
/// Kind 2 is declared only when a table of kinds names it: bytes of a kind nobody knows (ST-7).
fn kind(i: usize) -> Name {
    match i % 3 {
        0 => Name::new("pilot.note"),
        1 => Name::new("pilot.task"),
        _ => Name::new("other.foreign"),
    }
}
fn work(i: usize) -> Name {
    if i % 2 == 0 { Name::new("pilot.index") } else { Name::new("pilot.vector") }
}
fn marker_key(i: usize) -> Vec<u8> {
    format!("k{}", i % 3).into_bytes()
}
fn reader(i: usize) -> Vec<u8> {
    if i % 2 == 0 { b"reader-a".to_vec() } else { b"reader-b".to_vec() }
}
fn readers() -> [Vec<u8>; 2] {
    [reader(0), reader(1)]
}
fn blob_bytes(i: usize) -> &'static [u8] {
    if i % 2 == 0 { b"pilot large bytes, the first" } else { b"pilot large bytes, the second" }
}
fn place(i: usize) -> Place {
    let world = Place::whole_world(Id::of(P, &[b"world"]));
    if i % 2 == 0 { world } else { Place { project: Axis::One(Id::of(P, &[b"room"])), ..world } }
}
/// Odd bytes, so that "kept untouched" is about bytes, not text.
fn body(value: u8) -> Vec<u8> {
    vec![0xff, value, 0x00, 0x13 ^ value]
}
/// The ends of a bounded scan: around, between and past the keys of the key space.
fn bound(i: usize) -> &'static [u8] {
    const BOUNDS: [&[u8]; 8] = [b"", b"k", b"k0", b"k0\x00", b"k1", b"k2", b"k3", b"l"];
    BOUNDS[i % BOUNDS.len()]
}
fn kinds_of(mask: u8) -> BTreeSet<Name> {
    (0..3).filter(|i| mask & (1 << i) != 0).map(kind).collect()
}
fn table_of_kinds(known: &BTreeSet<Name>) -> Register<KindDecl> {
    let mut b = RegisterBuilder::new("kind");
    for k in known {
        let decl = KindDecl::new(k.clone(), table(0), Shape::Table);
        b.declare(&Name::new("pilot"), k.clone(), decl).expect("each kind of the pilot is declared once");
    }
    b.close()
}
fn made_up() -> Id {
    Id::of(P, &[b"a token or a version the Store never gave"])
}
/// The packing of one copy of a move: the thing whole and not packed, or zstd at level 3 in pieces
/// of the smallest size (the pilot's large bytes are a few dozen: one piece).
fn copy_packing(plan: PackingPlan) -> CopyPacking {
    let packing = match plan {
        PackingPlan::Whole => CopyPacking::new(PackCodec::Plain, 0, 0, false),
        PackingPlan::Packed => {
            CopyPacking::new(PackCodec::Zstd, 3, CopyPacking::SMALLEST_PIECE, false)
        }
    };
    packing.expect("each packing of the pilot is one the Store keeps a copy in")
}
/// The packing of the pilot's cold unit: zstd at its hardest shipped level, in pieces of the smallest
/// size, as ONE UNIT.
fn unit_packing() -> CopyPacking {
    let packing = CopyPacking::new(PackCodec::Zstd, 19, CopyPacking::SMALLEST_PIECE, true);
    packing.expect("the packing of the pilot's unit is one the Store keeps a copy in")
}
/// The pairs of a move, in the order a read takes them.
fn copy_pairs(plan: PairsPlan) -> Vec<CopyPair> {
    let pair = |packing, place| CopyPair { packing: copy_packing(packing), place };
    let (folder, memory) = (CopyPlace::Folder, CopyPlace::Memory);
    match plan {
        PairsPlan::One(p) => vec![pair(p, folder)],
        PairsPlan::Two(a, b) => vec![pair(a, folder), pair(b, folder)],
        PairsPlan::MemoryWithFolder(a, b) => vec![pair(a, memory), pair(b, folder)],
    }
}
/// The pairs of the copies the Store says it keeps, in the order a read takes them.
fn pairs_of(kept: &LargeKept) -> Vec<CopyPair> {
    kept.copies.iter().map(|copy| copy.pair).collect()
}

/// What the pilot's journal store may hold of its files of pages: less than any page (even a
/// single-row body page is larger than 1 byte, so no page read stays cached).
const TINY_MEMORY: u64 = 1;

/// The engine on disk the run goes through: `STORE_PILOT_ENGINE=lmdb` (with the feature `lmdb`)
/// for `Store::open_lmdb`; else the journal, `Store::open`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskEngine {
    Journal,
    Lmdb,
}

impl DiskEngine {
    pub fn chosen() -> DiskEngine {
        match std::env::var("STORE_PILOT_ENGINE").ok().as_deref() {
            Some("lmdb") if cfg!(feature = "lmdb") => DiskEngine::Lmdb,
            Some("lmdb") => panic!("STORE_PILOT_ENGINE=lmdb needs the pilot built with `--features lmdb`"),
            _ => DiskEngine::Journal,
        }
    }

    fn open(self, folder: &Path, key: Arc<FileKey>, build: &str) -> Result<(Store, WriteHandle), Refusal> {
        match self {
            DiskEngine::Journal => {
                let files = Arc::new(StepFiles::new(folder));
                let (store, mut handle) = Store::open_on(files, key, build)?;
                // The one number of memory, far under one page: no page read stays, and every answer is as the
                // reference model says.
                handle.hold_pages_under(Some(TINY_MEMORY));
                Ok((store, handle))
            }
            #[cfg(feature = "lmdb")]
            DiskEngine::Lmdb => Store::open_lmdb_on(Arc::new(StepFiles::new(folder)), key, build),
            #[cfg(not(feature = "lmdb"))]
            DiskEngine::Lmdb => unreachable!("`chosen` gives LMDB only with the feature `lmdb`"),
        }
    }

    /// The first step of a commit after which the commit is there at the next open (the
    /// Store's notes, "What the two engines differ in"): the journal counts a whole frame not
    /// yet flushed, LMDB only a committed transaction.
    pub fn lands_from_commit_step(self) -> usize {
        match self {
            DiskEngine::Journal => 4,
            DiskEngine::Lmdb => 5,
        }
    }

    /// True for the engine that keeps files of pages, the journal: only there a large file moves
    /// (`WriteHandle::move_large` is refused `store.stopped` where "the engine keeps no files of
    /// pages", and `Store::large_kept` is `None` "on an engine that keeps no copies to move").
    pub fn keeps_pages(self) -> bool {
        self == DiskEngine::Journal
    }
}

/// The first step of a compaction after which an open reads the new image: "the fresh log in
/// place is the switch", in both engines.
const SWITCHES_FROM_COMPACTION_STEP: usize = 6;

/// What the runs counted, per test thread (each test runs on its own thread; proptest runs its
/// cases on that thread).
#[derive(Clone, Debug, Default)]
pub struct Tally {
    pub cases: u64,
    pub transitions: u64,
    pub commits: u64,
    pub refusals: u64,
    /// Refusals by their word, as the Store gave them.
    pub refused_by: BTreeMap<String, u64>,
    pub reopens: u64,
    pub second_opens: u64,
    pub gaps_told: u64,
    pub resyncs: u64,
    /// Crash points of a commit (a change, a table of kinds, a prune) that cut their call.
    pub crashes: u64,
    /// By the step the engine stopped after (1 to 7): the change was there after the open.
    pub crash_landed: [u64; 8],
    /// By step: nothing of the change was there.
    pub crash_lost: [u64; 8],
    /// A crash point armed for a call that ended without reaching it (it refused, had nothing to
    /// write, or has no such step): the store went on, and the point was gone with the call.
    pub armed_not_reached: u64,
    /// A crash whose call changed nothing a reader can see, so both outcomes look alike.
    pub crash_alike: u64,
    /// Proofs of commit given and checked; and changes cut at a crash point that gave none.
    pub proofs: u64,
    pub no_proof_at_crash: u64,
    /// Fourth pass: proofs whose witness the keystore checked for every body; and proofs of
    /// another store with the same rows, and of a type outside the Store, that it refused.
    pub witnessed: u64,
    pub foreign_refused: u64,
    /// Uses that name their row, committed; scrubs, and the blob files they removed.
    pub uses_by_row: u64,
    pub scrubs: u64,
    pub scrub_files_removed: u64,
    pub compactions: u64,
    /// `compact_when_larger` that found the log not larger than its limit.
    pub compactions_skipped: u64,
    pub compaction_crashes: u64,
    /// By step: after the open, the store follows the new image (the log after it is empty).
    pub compaction_switched: [u64; 8],
    /// By step: after the open, the store follows the old log, whole.
    pub compaction_kept: [u64; 8],
    /// A compaction cut with an empty log before it: both outcomes look alike.
    pub compaction_alike: u64,
    pub scans: u64,
    /// Puts that changed the kind of a row: told as a delete, then the put (rule (a)).
    pub kind_changes: u64,
    /// Tables of kinds that changed what is shown: every reader in a gap (rule (b)).
    pub shown_changes: u64,
    /// Objective 52: calls of `move_large` (whole or with a stop armed), and the moves that
    /// landed whole.
    pub move_calls: u64,
    pub moves: u64,
    /// Moves cut at a stop, then an open.
    pub move_crashes: u64,
    /// By step: after the open the bytes are at the move's new pairs, or at the old ones.
    pub move_switched: [u64; 8],
    pub move_kept: [u64; 8],
    /// A move cut whose new pairs are its old ones: both outcomes look alike.
    pub move_alike: u64,
    /// Objective 52, piece A2: calls of `move_texts` (whole or with a stop armed), the bodies that
    /// moved, the moves cut at a stop then an open, and by step where the body lay after the open:
    /// where the move put it, or where it was.
    pub text_move_calls: u64,
    pub text_moves: u64,
    pub text_move_crashes: u64,
    pub text_switched: [u64; 8],
    pub text_kept: [u64; 8],
    pub text_alike: u64,
    /// Objective 52, piece A3: the wakes of a unit after which no thing of it asked the disk for a
    /// piece, and the pieces `Store::wake_units` read.
    pub unit_wakes: u64,
    pub unit_pieces_woken: u64,
    /// Opens, scrubs and erases after which every piece of the folder was opened and looked through.
    pub folders_looked_through: u64,
    /// Objective 52, row 2: clean erases (S2), erases stopped in their delete commit or in their
    /// compaction, and one-list + copy-presence checks run after calls, stops and opens.
    pub erases: u64,
    pub erase_commit_crashes: u64,
    pub erase_compaction_crashes: u64,
    pub one_list_checks: u64,
    /// Cases begun, and the one that failed first (shrinking runs more after it): C of P1.
    pub started: u64,
    pub first_failed: u64,
}

thread_local! {
    static TALLY: RefCell<Tally> = RefCell::new(Tally::default());
}

pub fn take_tally() -> Tally {
    TALLY.with(|t| std::mem::take(&mut *t.borrow_mut()))
}
fn count(f: impl FnOnce(&mut Tally)) {
    TALLY.with(|t| f(&mut t.borrow_mut()));
}
/// A refusal the model allows, counted by its word.
fn count_refusal(r: &Refusal) {
    count(|t| {
        t.refusals += 1;
        *t.refused_by.entry(r.word.to_string()).or_insert(0) += 1;
    });
}

/// What a reader holds when it applies every page it acknowledged on top of the state it
/// resynced from: per key, the kind, place and written moment it was told (ST-8 end to end).
/// Since card T8 it is held to every row of the moment on every key, whatever its kind: the feed
/// passes over nothing, so a reader never holds a row that is gone.
type CopyRows = BTreeMap<RowKey, (Name, Place, Moment)>;

/// The reader applies what it was told, in order.
fn take<'a>(copy: &mut CopyRows, told: impl IntoIterator<Item = &'a FeedItem>) {
    for i in told {
        if i.entry.deleted {
            copy.remove(&i.entry.key);
        } else {
            copy.insert(i.entry.key.clone(), (i.entry.kind.clone(), i.place, i.written));
        }
    }
}

fn rows_of(view: &Snapshot) -> CopyRows {
    let tables = [table(0), table(1)];
    view.raw_rows()
        .filter(|(k, _)| tables.contains(&k.table))
        .map(|(k, row)| (k.clone(), (row.kind.clone(), row.place, row.stamp.when)))
        .collect()
}
fn rows_differ(store: &BTreeMap<RowKey, Row>, model: &BTreeMap<RowKey, Row>) -> String {
    let mut out = Vec::new();
    for k in store.keys().chain(model.keys()).collect::<BTreeSet<_>>() {
        let (a, b) = (store.get(k), model.get(k));
        if a != b {
            let show = |r: Option<&Row>| r.map(|r| format!("{} {:?} at {}", r.kind, r.body, r.stamp.when.0)).unwrap_or("none".into());
            out.push(format!("{}/{}: Store {}, model {}", k.table, String::from_utf8_lossy(&k.key), show(a), show(b)));
        }
    }
    out.join("; ")
}

/// A view with only the three methods every view must have, so that `scan_range` is the
/// provided body of the trait, checked on the same calls as the Snapshot's own range read.
struct ProvidedScan<'a>(&'a Snapshot);

impl View for ProvidedScan<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key)
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.scan(table, prefix)
    }
    fn seq(&self) -> u64 {
        self.0.seq()
    }
}

pub struct Pilot {
    folder: tempfile::TempDir,
    key: Arc<FileKey>,
    engine: DiskEngine,
    open: Option<(Store, WriteHandle)>,
    model: Model,
    /// The Store's token for each of the model's.
    real_of: BTreeMap<Token, Id>,
    token_of: BTreeMap<Id, Token>,
    /// Markers as a worker took them.
    taken: Vec<Marker>,
    /// Snapshots held, each with the model of its moment and whether it came from a closed or
    /// crashed open before a reopen (ST-5).
    pub(crate) held: Vec<(Snapshot, Model, bool)>,
    /// The last cursor seen per reader (ST-8: never back).
    seen: BTreeMap<Vec<u8>, u64>,
    copies: BTreeMap<Vec<u8>, CopyRows>,
    /// The pilot's clock: one tick per call. Stamps, acknowledges and prunes read it.
    clock: u64,
    calls: usize,
    /// The keystore whose witness key the open handle holds (a new one at each open: one key per
    /// keystore per process).
    keystore: Keystore,
    /// Another store, witnessed by another keystore under the same name, that commits the same
    /// rows as each witnessed proof: its proof must be refused.
    other: (Store, WriteHandle),
    /// An open or a scrub since the last comparison: the folder is then looked through.
    swept: bool,
}

/// The name the Gate gives the store when it asks for the witness key.
fn store_name() -> Id {
    Id::of(P, &[b"the pilot's store"])
}

/// A type outside the Store that says yes to every body.
struct Believed(Option<CommitWitness>);

impl CommitProof for Believed {
    fn holds_body(&self, _: &Id) -> bool {
        true
    }
    fn witness(&self) -> Option<&CommitWitness> {
        self.0.as_ref()
    }
}

fn witnessed(mut opened: (Store, WriteHandle)) -> Result<((Store, WriteHandle), Keystore), String> {
    let mut keystore = Keystore::in_memory();
    let key = keystore.commit_witness_key(store_name()).map_err(|r| format!("no witness key: {r}"))?;
    opened.1.take_witness_key(key);
    Ok((opened, keystore))
}

/// Where the stores of the run are made: `STORE_PILOT_TMPDIR` when set (a folder on a real
/// disk), else the system's temporary folder.
fn scratch() -> PathBuf {
    std::env::var_os("STORE_PILOT_TMPDIR").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

impl Pilot {
    pub fn new(plan: Plan) -> Result<Pilot, String> {
        let folder = tempfile::Builder::new()
            .prefix("store-pilot-")
            .tempdir_in(scratch())
            .map_err(|e| format!("no temporary folder: {e}"))?;
        let key = Arc::new(FileKey::generate());
        let engine = DiskEngine::chosen();
        let open = engine.open(folder.path(), key.clone(), BUILD).map_err(|r| format!("a new store does not open: {r}"))?;
        let (open, keystore) = witnessed(open)?;
        let mut other = Store::open_in_memory();
        let mut other_keystore = Keystore::in_memory();
        other.1.take_witness_key(other_keystore.commit_witness_key(store_name()).map_err(|r| format!("no witness key: {r}"))?);
        let mut pilot = Pilot {
            keystore,
            other,
            folder,
            key,
            engine,
            open: Some(open),
            model: Model { broken: plan.broken, ..Model::default() },
            real_of: BTreeMap::new(),
            token_of: BTreeMap::new(),
            taken: Vec::new(),
            held: Vec::new(),
            seen: BTreeMap::new(),
            copies: BTreeMap::new(),
            clock: 0,
            calls: 0,
            swept: false,
        };
        pilot.check()?;
        // The Gate hands the Store its table of kinds at open (step 2, 4.3): the pilot's two
        // kinds; the third stays unknown until a call declares it. Before the first commit it
        // takes no commit number. The Gate gives a reader its first place before its first
        // read: reader-a here; reader-b starts with no cursor.
        pilot.call(&Call::SetKinds { known: 0b011 })?;
        pilot.call(&Call::Resync { reader: 0, from: Source::Fresh })?;
        pilot.check()?;
        Ok(pilot)
    }

    fn store(&self) -> &Store {
        &self.open.as_ref().expect("the pilot holds an open store between calls").0
    }
    fn handle(&mut self) -> &mut WriteHandle {
        &mut self.open.as_mut().expect("the pilot holds an open store between calls").1
    }
    fn log_bytes(&self) -> u64 {
        self.open.as_ref().expect("the pilot holds an open store between calls").1.log_bytes()
    }
    pub(crate) fn hold_pages_under(&mut self, bytes: Option<u64>) {
        self.handle().hold_pages_under(bytes);
    }
    pub(crate) fn pages_held_count(&self) -> Option<u64> {
        self.store().pages_held().map(|held| held.pages)
    }
    pub(crate) fn held_snapshots_len(&self) -> usize {
        self.held.len()
    }

    /// Makes one call at the door, then compares the Store with the model.
    pub fn step(&mut self, call: &Call) -> Result<(), String> {
        self.clock += 1;
        self.calls += 1;
        count(|t| t.transitions += 1);
        self.call(call).map_err(|e| format!("call {} ({call:?}): {e}", self.calls))?;
        self.check().map_err(|e| format!("after call {} ({call:?}): {e}", self.calls))
    }

    fn call(&mut self, call: &Call) -> Result<(), String> {
        match call {
            Call::Apply(plan) => {
                let change = self.resolve(plan);
                self.apply(change).map(|_| ())
            }
            Call::ApplyProved(plan) => {
                let change = self.resolve(plan);
                self.apply_with(change, true).map(|_| ())
            }
            Call::CrashApply { change, step, proved } => {
                let change = self.resolve(change);
                self.crash_apply(change, *step, *proved)
            }
            Call::CrashSetKinds { known, step } => self.crash_set_kinds(kinds_of(*known), *step),
            Call::CrashPrune { prune, step } => self.crash_prune(self.clock + prune.later, prune.retention, *step),
            Call::Compact => {
                let log_before = self.log_bytes();
                let done = self.handle().compact().map_err(|r| format!("compact: {r}"))?;
                self.compacted(done, log_before)
            }
            Call::CrashCompact { step } => self.crash_compact(*step, None),
            Call::CompactWhenLarger { limit, crash_step: Some(step) } => self.crash_compact(*step, Some(*limit)),
            Call::CompactWhenLarger { limit, crash_step: None } => {
                let log_before = self.log_bytes();
                match self.handle().compact_when_larger(*limit) {
                    Ok(None) if log_before <= *limit => {
                        count(|t| t.compactions_skipped += 1);
                        if self.log_bytes() != log_before {
                            return Err("compact_when_larger answered None and changed the log".into());
                        }
                        Ok(())
                    }
                    Ok(Some(done)) if log_before > *limit => self.compacted(done, log_before),
                    other => Err(format!("compact_when_larger({limit}) with a log of {log_before} bytes answered {other:?}")),
                }
            }
            Call::ScanRange { table: t, from, to, limit, view } => self.scan_range(&table(*t), bound(*from), to.map(bound), *limit, *view),
            Call::Reopen { wrong_stamp_first } => {
                let log_before = self.log_bytes();
                self.reopen(*wrong_stamp_first)?;
                if self.log_bytes() != log_before {
                    return Err(format!("the log is {} bytes after an open again, {log_before} before the close", self.log_bytes()));
                }
                self.model = self.model.at_open();
                Ok(())
            }
            Call::SecondOpen => {
                count(|t| t.second_opens += 1);
                // Twice: a refused open must not take the first one's lock with it when it closes.
                for _ in 0..2 {
                    match self.engine.open(self.folder.path(), self.key.clone(), BUILD) {
                        Err(r) if r.word == words::WRITER_LOCKED => {}
                        Err(r) => return Err(format!("ST-1: a second open was refused with {r}, not {}", words::WRITER_LOCKED)),
                        Ok(_) => return Err("ST-1: a second open of an open store succeeded".into()),
                    }
                }
                Ok(())
            }
            Call::TakeMarker { pick } => {
                let all: Vec<Marker> = (0..2).flat_map(|w| self.store().markers(&work(w))).collect();
                if !all.is_empty() {
                    self.taken.push(all[pick % all.len()].clone());
                    if self.taken.len() > TAKEN {
                        self.taken.remove(0);
                    }
                }
                Ok(())
            }
            Call::ClearTaken { pick, made_up } => {
                let op = self.clear_op(*pick, *made_up);
                self.apply(Change { expects: vec![], ops: vec![op] }).map(|_| ())
            }
            Call::Acknowledge { reader: r, to } => {
                let op = self.acknowledge_op(*r, *to);
                self.apply(Change { expects: vec![], ops: vec![op] }).map(|_| ())
            }
            Call::ReadFeed { reader: r, limit, then_acknowledge } => self.read_feed(&reader(*r), *limit, *then_acknowledge),
            Call::Prune(prune) => {
                let now = self.clock + prune.later;
                let next = self.model.prune(now, prune.retention);
                let through = self.handle().prune_feed(Moment(now), prune.retention).map_err(|r| format!("prune: {r}"))?;
                if through != next.pruned_through {
                    return Err(format!("ST-8: the Store pruned the feed through {through}, the model through {}", next.pruned_through));
                }
                self.model = next;
                Ok(())
            }
            Call::Resync { reader: r, from } => self.resync(&reader(*r), *from),
            Call::SetKinds { known } => {
                let known = kinds_of(*known);
                let next = self.model.set_kinds(known.clone());
                let c = self.handle().set_kinds(&table_of_kinds(&known)).map_err(|r| format!("set_kinds: {r}"))?;
                if c.seq != next.seq {
                    return Err(format!("ST-7/ST-8: the table of kinds gave commit {}, the model {}", c.seq, next.seq));
                }
                if next.kinds != self.model.kinds {
                    count(|t| t.shown_changes += 1);
                }
                self.model = next;
                Ok(())
            }
            Call::TakeSnapshot { shown } => {
                let s = if *shown { self.store().shown() } else { self.store().snapshot() };
                self.held.push((s, self.model.clone(), false));
                if self.held.len() > HELD {
                    self.held.remove(0);
                    self.held_let_go(true)?;
                }
                Ok(())
            }
            Call::DropSnapshot { pick } => {
                if !self.held.is_empty() {
                    let i = pick % self.held.len();
                    self.held.remove(i);
                    self.held_let_go(true)?;
                }
                Ok(())
            }
            Call::Scrub => {
                let log_before = self.log_bytes();
                let next = self.model.scrubbed();
                // A scrub writes when the log holds a record, or when a file of pages may hold a version of a row
                // that a newer file has again: the store says so itself among its old carriers.
                let carriers = self
                    .store()
                    .old_carriers()
                    .map_err(|r| format!("old_carriers: {r}"))?;
                let files_owed = carriers.iter().any(|c| matches!(c, Carrier::Pages { .. }));
                let done = self.handle().scrub().map_err(|r| format!("scrub: {r}"))?;
                if done.compacted.is_some() != (log_before > 0 || files_owed) {
                    let did = done.compacted;
                    return Err(format!(
                        "scrub with a log of {log_before} bytes compacted: {did:?}"
                    ));
                }
                if let Some(c) = done.compacted
                    && c.seq != self.model.seq
                {
                    return Err(format!("scrub's compaction holds commit {}, the model's last is {}", c.seq, self.model.seq));
                }
                let want: Vec<BlobHash> = self.model.blob_files.difference(&next.blob_files).copied().collect();
                if done.blob_files_removed != want {
                    return Err(format!("scrub removed {:?}, the model {:?}", done.blob_files_removed, want));
                }
                if let Some(c) = done.left.iter().find(|c| c.removed_by() != Removal::RetireTheFileKey) {
                    return Err(format!("scrub left {c:?}, which it removes"));
                }
                if done.compacted.is_some() {
                    self.held_let_go(false)?;
                }
                count(|t| {
                    t.scrubs += 1;
                    t.scrub_files_removed += want.len() as u64;
                });
                self.model = next;
                self.swept = true;
                Ok(())
            }
            Call::StageBlob { blob } => {
                let bytes = blob_bytes(*blob);
                let h = self.handle().stage_blob(bytes).map_err(|r| format!("stage_blob: {r}"))?;
                if h != BlobHash::of(bytes) {
                    return Err("stage_blob gave another hash than the bytes'".into());
                }
                self.model.blob_files.insert(h);
                self.model.staged.insert(h);
                Ok(())
            }
            Call::MoveLarge { blob, pairs } => self.move_large(*blob, &copy_pairs(*pairs)),
            Call::CrashMoveLarge { blob, pairs, step } => {
                self.crash_move(*blob, &copy_pairs(*pairs), *step)
            }
            Call::Erase { key } => self.erase(*key),
            Call::CrashErase { key, in_compaction, step } => {
                self.crash_erase(*key, *in_compaction, *step)
            }
            Call::MoveText { key, packing } => self.move_text(*key, packing.map(copy_packing)),
            Call::CrashMoveText { key, packing, step } => {
                self.crash_move_text(*key, packing.map(copy_packing), *step)
            }
            Call::MoveTextTwo { key, first, second, step } => {
                let packings = [copy_packing(*first), copy_packing(*second)];
                self.move_texts_to(&[*key], &packings, *step)
            }
            Call::ReadDamagedCopy { key, step } => self.read_damaged_copy(*key, *step),
            Call::PackUnit { step } => self.move_texts_to(&[0, 1, 2, 3], &[unit_packing()], *step),
            Call::WakeUnit { key, step } => self.wake_unit(*key, *step),
        }
    }

    // -----------------------------------------------------------------------------------------
    // Turning a plan into the Store's values
    // -----------------------------------------------------------------------------------------

    fn stamp(&self) -> Stamp {
        let who = Id::of(P, &[b"the gate"]);
        Stamp { who, when: Moment(self.clock), basis: Id::of(P, &[b"an act"]), machine: Id::of(P, &[b"this machine"]) }
    }

    fn resolve(&self, plan: &ChangePlan) -> Change {
        let expects = plan
            .expects
            .iter()
            .map(|(k, is)| {
                let key = row_key(*k);
                let is = match is {
                    ExpectPlan::Absent => Expected::Absent,
                    ExpectPlan::Present => Expected::Present,
                    ExpectPlan::Current => Expected::Version(self.model.rows.get(&key).map(|r| r.version()).unwrap_or_else(made_up)),
                    ExpectPlan::Old => Expected::Version(
                        self.held
                            .iter()
                            .find_map(|(s, _, _)| {
                                let held = s.raw_rows().find(|(k, _)| *k == key);
                                held.map(|(_, r)| r.version())
                            })
                            .unwrap_or_else(made_up),
                    ),
                };
                Expectation { key, is }
            })
            .collect();
        let ops = plan
            .ops
            .iter()
            .map(|op| match op {
                OpPlan::Put { key, kind: k, value, place: p } => {
                    Op::Put { key: row_key(*key), row: Row::new(kind(*k), place(*p), self.stamp(), body(*value)) }
                }
                OpPlan::Delete { key } => Op::Delete { key: row_key(*key) },
                OpPlan::Owe { work: w, key } => Op::Owe { work: work(*w), key: marker_key(*key) },
                OpPlan::Clear { pick, made_up } => self.clear_op(*pick, *made_up),
                OpPlan::UseBlob { blob } => Op::UseBlob { hash: BlobHash::of(blob_bytes(*blob)) },
                OpPlan::DropBlob { blob } => Op::DropBlob { hash: BlobHash::of(blob_bytes(*blob)) },
                OpPlan::UseBlobFor { key, blob } => Op::UseBlobFor { key: row_key(*key), hash: BlobHash::of(blob_bytes(*blob)) },
                OpPlan::DropBlobFor { key, blob } => Op::DropBlobFor { key: row_key(*key), hash: BlobHash::of(blob_bytes(*blob)) },
                OpPlan::Acknowledge { reader: r, to } => self.acknowledge_op(*r, *to),
            })
            .collect();
        Change { expects, ops }
    }

    fn clear_op(&self, pick: usize, made_up_token: bool) -> Op {
        if made_up_token || self.taken.is_empty() {
            Op::Clear { work: work(pick), key: marker_key(pick), token: made_up() }
        } else {
            let m = &self.taken[pick % self.taken.len()];
            Op::Clear { work: m.work.clone(), key: m.key.clone(), token: m.token }
        }
    }

    fn acknowledge_op(&self, r: usize, to: Target) -> Op {
        let reader = reader(r);
        let at = self.model.cursors.get(&reader).map(|c| c.through).unwrap_or(0);
        let last = self.model.seq;
        let through = match to {
            Target::Back(d) => at.saturating_sub(d),
            Target::Same => at,
            Target::Forward(d) => (at + d).min(last),
            Target::Last => last,
            Target::Ahead(d) => last + 1 + d,
        };
        Op::Acknowledge { reader, through, at: Moment(self.clock) }
    }

    // -----------------------------------------------------------------------------------------
    // Calls with an outcome to compare
    // -----------------------------------------------------------------------------------------

    /// What each reader at a place could read now, all of it: what an acknowledge in the next
    /// change says the reader has taken.
    fn readable(&self) -> BTreeMap<Vec<u8>, Vec<FeedItem>> {
        readers().into_iter().filter_map(|r| self.store().read_feed(&r, usize::MAX).ok().map(|p| (r, p.items))).collect()
    }

    /// The model moves to `next`; a reader whose cursor moved forward has taken what it could
    /// read up to its new place.
    fn adopt(&mut self, next: Model, readable: &BTreeMap<Vec<u8>, Vec<FeedItem>>) {
        for (r, copy) in self.copies.iter_mut() {
            let from = self.model.cursors.get(r).map(|c| c.through);
            let to = next.cursors.get(r).map(|c| c.through);
            if let (Some(from), Some(to), Some(items)) = (from, to, readable.get(r))
                && to > from
            {
                take(copy, items.iter().filter(|i| i.entry.seq > from && i.entry.seq <= to));
            }
        }
        count(|t| t.kind_changes += next.kind_changes - self.model.kind_changes);
        self.model = next;
    }

    fn model_apply(&self, change: &Change) -> Result<Model, BTreeSet<Name>> {
        let tokens = &self.token_of;
        self.model.apply(change, &|id| tokens.get(id).copied())
    }

    fn apply(&mut self, change: Change) -> Result<bool, String> {
        self.apply_with(change, false)
    }

    /// Applies a change to both, through `apply_proved` when `proved`; true when it committed.
    fn apply_with(&mut self, change: Change, proved: bool) -> Result<bool, String> {
        let readable = self.readable();
        let expected = self.model_apply(&change);
        let got = if proved {
            self.handle().apply_proved(change.clone()).map(|p| (p.committed(), Some(p)))
        } else {
            self.handle().apply(change.clone()).map(|c| (c, None))
        };
        match (expected, got) {
            (Ok(next), Ok((c, proof))) => {
                if c.seq != next.seq {
                    return Err(format!("ST-2: the Store committed {} where the model's next commit is {}", c.seq, next.seq));
                }
                if let Some(proof) = proof {
                    let want = model::bodies_put(&change);
                    let listed: BTreeSet<Id> = proof.bodies().copied().collect();
                    if listed != want {
                        return Err(format!("SE-7: the proof lists {} bodies, the model {}: {change:?}", listed.len(), want.len()));
                    }
                    if proof.seq() != c.seq || !want.iter().all(|d| proof.holds_body(d)) || proof.holds_body(&made_up()) {
                        return Err("SE-7: the proof answers otherwise than it lists".into());
                    }
                    count(|t| t.proofs += 1);
                    self.check_witness(&proof, &change, &want)?;
                }
                if change.ops.iter().any(|o| matches!(o, Op::UseBlobFor { .. })) {
                    count(|t| t.uses_by_row += 1);
                }
                count(|t| t.commits += 1);
                self.adopt(next, &readable);
                Ok(true)
            }
            (Err(words), Err(r)) if words.contains(&r.word) => {
                count(|t| {
                    t.refusals += 1;
                    *t.refused_by.entry(r.word.to_string()).or_insert(0) += 1;
                });
                Ok(false)
            }
            (Err(words), Err(r)) => Err(format!("the Store refused with {r}, the model with one of {words:?}")),
            (Ok(_), Err(r)) => Err(format!("the Store refused ({r}) a change the model applies: {change:?}")),
            (Err(words), Ok((c, _))) => Err(format!("the Store committed {} a change the model refuses with {words:?}: {change:?}", c.seq)),
        }
    }

    /// The witness of a proof (fourth pass, store-15): the keystore that gave the open handle its
    /// key checks every body the proof lists; a body it does not list is refused; a proof of
    /// another store with the same rows, and a type outside the Store, are refused.
    fn check_witness(&mut self, proof: &core_store::ProofOfCommit, change: &Change, bodies: &BTreeSet<Id>) -> Result<(), String> {
        let seq = proof.seq();
        for d in bodies {
            let w = self.keystore.verify_commit(proof, d).map_err(|r| format!("SE-7: the witness of commit {seq} is refused: {r}"))?;
            if (w.store, w.seq) != (store_name(), seq) {
                return Err(format!("SE-7: the witness names {:?}", w));
            }
        }
        match self.keystore.verify_commit(proof, &made_up()) {
            Err(r) if r.word == core_secret::words::NOT_COMMITTED => {}
            other => return Err(format!("SE-7: a body the commit did not put: {other:?}")),
        }
        if let Some(d) = bodies.first() {
            match self.keystore.verify_commit(&Believed(None), d) {
                Err(r) if r.word == core_secret::words::WITNESS_MISSING => {}
                other => return Err(format!("SE-7: a type outside the Store: {other:?}")),
            }
            let puts: Vec<Op> = change.ops.iter().filter(|o| matches!(o, Op::Put { .. })).cloned().collect();
            let foreign = self.other.1.apply_proved(Change { expects: vec![], ops: puts }).map_err(|r| format!("the other store: {r}"))?;
            match self.keystore.verify_commit(&foreign, d) {
                Err(r) if r.word == core_secret::words::WITNESS_INVALID => {}
                other => return Err(format!("SE-7: a proof of another store with the same rows: {other:?}")),
            }
            count(|t| t.foreign_refused += 1);
        }
        count(|t| t.witnessed += 1);
        Ok(())
    }

    /// Closes the store (drops it) and opens it again.
    fn reopen(&mut self, wrong_stamp_first: bool) -> Result<(), String> {
        count(|t| t.reopens += 1);
        self.open = None;
        if wrong_stamp_first {
            match self.engine.open(self.folder.path(), self.key.clone(), OTHER_BUILD) {
                Err(r) if r.word == words::FORMAT_MISMATCH => {}
                Err(r) => return Err(format!("ST-4: another build's open was refused with {r}, not {}", words::FORMAT_MISMATCH)),
                Ok(_) => return Err("ST-4: a build with another stamp opened the store".into()),
            }
        }
        let opened = self.engine.open(self.folder.path(), self.key.clone(), BUILD).map_err(|r| format!("the store does not open again: {r}"))?;
        let (opened, keystore) = witnessed(opened)?;
        self.open = Some(opened);
        self.keystore = keystore;
        self.swept = true;
        self.check_one_list_and_copies("after open")?;
        for (_, _, earlier) in &mut self.held {
            *earlier = true;
        }
        // An open removes page files its head no longer names: a snapshot from a closed or crashed
        // open either still reads its whole moment or ends `store.moment_gone`.
        self.held_let_go(true)
    }

    /// After a crash and an open: the Store holds the model before the call or the model after
    /// it, whole (ST-2); the model follows what the Store kept.
    fn settle(&mut self, before: Model, after: Model, step: usize, readable: &BTreeMap<Vec<u8>, Vec<FeedItem>>) -> Result<(), String> {
        let (before, after) = (before.at_open(), after.at_open());
        match (self.differences(&after), self.differences(&before)) {
            (Ok(binds), Err(_)) => {
                count(|t| t.crash_landed[step] += 1);
                self.bind(binds);
                self.adopt(after, readable);
                Ok(())
            }
            (Err(_), Ok(binds)) => {
                count(|t| t.crash_lost[step] += 1);
                self.bind(binds);
                self.model = before;
                Ok(())
            }
            // The call changed nothing a reader can see (a first table of kinds that declares
            // nothing): either model is the Store.
            (Ok(binds), Ok(_)) => {
                count(|t| t.crash_alike += 1);
                self.bind(binds);
                self.adopt(after, readable);
                Ok(())
            }
            (Err(not_after), Err(not_before)) => Err(format!(
                "ST-2: after a crash after step {step} ({}) the Store holds neither the model before the change ({not_before}) nor after it ({not_after})",
                CommitStep::ALL[step - 1].name()
            )),
        }
    }

    /// The dead engine takes nothing more until it is opened again.
    fn dead_takes_nothing(&mut self) -> Result<(), String> {
        let row = Row::new(kind(0), place(0), self.stamp(), body(9));
        let late = Change { expects: vec![], ops: vec![Op::Put { key: row_key(0), row }] };
        match self.handle().apply(late) {
            Err(r) if r.word == words::STOPPED => Ok(()),
            other => Err(format!("ST-2: a store stopped at a crash point answered {other:?} to the next change")),
        }
    }

    fn crash_apply(&mut self, change: Change, step: usize, proved: bool) -> Result<(), String> {
        let readable = self.readable();
        let before = self.model.clone();
        let expected = self.model_apply(&change);
        if !self.handle().stop_after_step(step) {
            return Err(format!("the Store has no commit step {step}"));
        }
        let got = if proved { self.handle().apply_proved(change).map(|p| p.committed()) } else { self.handle().apply(change) };
        match (expected, got) {
            (Err(words), Err(r)) if words.contains(&r.word) => {
                // Refused before the first step: nothing to cut. The point goes with the call
                // (the third pass's mend of the seam), so the store goes on: the next commit
                // of the run must land.
                count(|t| t.armed_not_reached += 1);
                Ok(())
            }
            (Err(words), other) => Err(format!("the Store answered {other:?} with a crash point armed; the model refuses with {words:?}")),
            (Ok(after), Err(r)) if r.word == words::STOPPED => {
                count(|t| {
                    t.crashes += 1;
                    if proved {
                        t.no_proof_at_crash += 1;
                    }
                });
                self.check_one_list_and_copies("at commit stop")?;
                self.dead_takes_nothing()?;
                self.reopen(false)?;
                self.settle(before, after, step, &readable)
            }
            (Ok(_), other) => Err(format!("ST-2: a change with the crash point after step {step} answered {other:?}, not {}", words::STOPPED)),
        }
    }

    fn crash_set_kinds(&mut self, known: BTreeSet<Name>, step: usize) -> Result<(), String> {
        let before = self.model.clone();
        let after = before.set_kinds(known.clone());
        let nothing_to_write = before.kinds.as_ref() == Some(&known);
        if !self.handle().stop_after_step(step) {
            return Err(format!("the Store has no commit step {step}"));
        }
        let got = self.handle().set_kinds(&table_of_kinds(&known));
        match got {
            Ok(c) if nothing_to_write && c.seq == before.seq => {
                count(|t| t.armed_not_reached += 1);
                Ok(())
            }
            // A table of kinds has no step 7 ("blobs freed"): the call ends whole and the point
            // goes with it.
            Ok(c) if !nothing_to_write && step == 7 && c.seq == after.seq => {
                count(|t| {
                    t.armed_not_reached += 1;
                    t.shown_changes += 1;
                });
                self.model = after;
                Ok(())
            }
            Err(r) if !nothing_to_write && step < 7 && r.word == words::STOPPED => {
                count(|t| t.crashes += 1);
                self.check_one_list_and_copies("at set_kinds stop")?;
                self.reopen(false)?;
                self.settle(before.clone(), after.clone(), step, &BTreeMap::new())?;
                if self.model.kinds == after.kinds {
                    count(|t| t.shown_changes += 1);
                }
                Ok(())
            }
            other => Err(format!("ST-2: set_kinds with the crash point after step {step} answered {other:?}")),
        }
    }

    fn crash_prune(&mut self, now: u64, retention: u64, step: usize) -> Result<(), String> {
        let before = self.model.clone();
        let after = before.prune(now, retention);
        let nothing_to_write = after.pruned_through == before.pruned_through;
        if !self.handle().stop_after_step(step) {
            return Err(format!("the Store has no commit step {step}"));
        }
        let got = self.handle().prune_feed(Moment(now), retention);
        match got {
            Ok(through) if nothing_to_write && through == before.pruned_through => {
                count(|t| t.armed_not_reached += 1);
                Ok(())
            }
            // A prune has no step 7 ("blobs freed"): the call ends whole.
            Ok(through) if !nothing_to_write && step == 7 && through == after.pruned_through => {
                count(|t| t.armed_not_reached += 1);
                self.model = after;
                Ok(())
            }
            Err(r) if !nothing_to_write && step < 7 && r.word == words::STOPPED => {
                count(|t| t.crashes += 1);
                self.check_one_list_and_copies("at prune stop")?;
                self.reopen(false)?;
                self.settle(before, after, step, &BTreeMap::new())
            }
            other => Err(format!("ST-2: prune_feed with the crash point after step {step} answered {other:?}")),
        }
    }

    /// A clean compaction: the image holds the moment the model is at, and the log after it is
    /// empty. The comparison after the call shows the moment did not change.
    fn compacted(&mut self, done: Compacted, log_before: u64) -> Result<(), String> {
        count(|t| t.compactions += 1);
        if done.seq != self.model.seq {
            return Err(format!("the image holds commit {}, the model is at {}", done.seq, self.model.seq));
        }
        if done.log_bytes_before != log_before || self.log_bytes() != 0 {
            return Err(format!(
                "a compaction says the log was {} bytes ({log_before} read before) and leaves {}",
                done.log_bytes_before,
                self.log_bytes()
            ));
        }
        // A merge on a newly opened store removes replaced files that only a snapshot of an earlier
        // open still points to: those earlier snapshots either still read whole or end `moment_gone`.
        // Snapshots of the current open stay strictly checked in `held_moments_hold`.
        self.held_let_go(true)?;
        self.no_leftovers()
    }

    /// A compaction (or `compact_when_larger(limit)`) with the engine made to stop after its step
    /// `step`, then an open: the moment is the one before, which is the one after (ST-2); the
    /// store follows the old log whole before the switch and the new image from it.
    fn crash_compact(&mut self, step: usize, when_larger: Option<u64>) -> Result<(), String> {
        let log_before = self.log_bytes();
        let compacts = when_larger.is_none_or(|limit| log_before > limit);
        if !self.handle().stop_after_compaction_step(step) {
            return Err(format!("the Store has no compaction step {step}"));
        }
        let got = match when_larger {
            Some(limit) => self.handle().compact_when_larger(limit).map(|c| c.is_some()),
            None => self.handle().compact().map(|_| true),
        };
        match got {
            Ok(false) if !compacts => {
                // Nothing to compact: the point goes with the call, and the store goes on.
                count(|t| {
                    t.armed_not_reached += 1;
                    t.compactions_skipped += 1;
                });
                return Ok(());
            }
            Err(r) if compacts && r.word == words::STOPPED => {}
            other => return Err(format!("ST-2: a compaction with the crash point after step {step} answered {other:?}")),
        }
        count(|t| t.compaction_crashes += 1);
        self.check_one_list_and_copies("at compaction stop")?;
        self.differences(&self.model).map_err(|e| format!("a compaction cut at step {step} changed what readers see: {e}"))?;
        self.dead_takes_nothing()?;
        self.reopen(false)?;
        self.model = self.model.at_open();
        let log_after = self.log_bytes();
        let name = CompactionStep::ALL[step - 1].name();
        if log_before == 0 {
            if log_after != 0 {
                return Err(format!("a compaction of an empty log cut at step {step} ({name}) left a log of {log_after} bytes"));
            }
            count(|t| t.compaction_alike += 1);
        } else if log_after == 0 {
            count(|t| t.compaction_switched[step] += 1);
        } else if log_after == log_before {
            count(|t| t.compaction_kept[step] += 1);
        } else {
            return Err(format!("ST-2: after a compaction cut at step {step} ({name}) the log is {log_after} bytes, neither the old {log_before} nor empty"));
        }
        if log_before != 0 && (log_after == 0) != (step >= SWITCHES_FROM_COMPACTION_STEP) {
            return Err(format!("a compaction cut at step {step} ({name}): the switch is the fresh log in place (step 6), but the log is {log_after} bytes"));
        }
        self.no_leftovers()
    }

    /// No temporary file and at most one image beside the store (what an interrupted compaction
    /// leaves is removed at open).
    fn no_leftovers(&self) -> Result<(), String> {
        let names: Vec<String> = std::fs::read_dir(self.folder.path())
            .map_err(|e| format!("the store's folder cannot be listed: {e}"))?
            .filter_map(|e| e.ok().and_then(|e| e.file_name().into_string().ok()))
            .collect();
        if names.iter().any(|n| n.ends_with(".tmp")) || names.iter().filter(|n| n.starts_with("oneiron.image.")).count() > 1 {
            return Err(format!("files left over beside the store: {names:?}"));
        }
        Ok(())
    }

    /// After an open or a scrub (objective 52, row 1): no file of the folder holds the bytes of a
    /// blob no row uses. Every piece of the folder is opened with the store's key
    /// (`core_store::unpack`), so the bytes are looked for unpacked, in every copy; a piece that
    /// does not open could hide them, and so could a temporary file, whose sealed bytes no number
    /// opens.
    fn no_file_holds_a_blob_no_row_uses(&self) -> Result<(), String> {
        count(|t| t.folders_looked_through += 1);
        let files = FolderFiles::new(self.folder.path());
        let folder = unpack(&files, &self.key)
            .map_err(|r| format!("the folder does not unpack: {r}"))?;
        if folder.unopened > 0 {
            let why = "pieces of the folder do not open with its key";
            return Err(format!("{} {why}", folder.unopened));
        }
        for i in 0..2 {
            let bytes = blob_bytes(i);
            if !self.model.blob_uses.contains_key(&BlobHash::of(bytes)) && folder.holds(bytes) {
                let why = "no row uses it, and a file of the folder holds its bytes";
                return Err(format!("blob {i}: {why}"));
            }
        }
        self.no_leftovers()
    }

    /// A move of a large file (objective 52, `WriteHandle::move_large`): the bytes a row uses are
    /// kept from here on as `pairs`; no record is written and no commit number moves. A large file
    /// moves only once the journal's head names a list, which a compaction writes: a snapshot of an
    /// earlier open may then end `store.moment_gone`, as after any compaction.
    fn move_large(&mut self, blob: usize, pairs: &[CopyPair]) -> Result<(), String> {
        count(|t| t.move_calls += 1);
        let (hash, at) = (BlobHash::of(blob_bytes(blob)), Moment(self.clock));
        let expected = self.model.move_large(&hash, pairs, self.engine.keeps_pages());
        let got = self.handle().move_large(&hash, pairs, at);
        match (expected, got) {
            (Ok(next), Ok(_)) => {
                count(|t| t.moves += 1);
                self.model = next;
                self.held_let_go(true)
            }
            (Err(words), Err(r)) if words.contains(&r.word) => {
                count_refusal(&r);
                Ok(())
            }
            (expected, got) => {
                let expected = expected.map(|_| "moved");
                let call = format!("move_large of blob {blob} to {pairs:?}");
                Err(format!("{call} answered {got:?}, the model {expected:?}"))
            }
        }
    }

    /// The move with the engine made to stop after its step `step`, then an open (objective 52):
    /// "Stopped at any step before the switch the store has all it had, and the next open removes
    /// what was written; stopped after it the next open removes the old bytes." The store holds the
    /// model before the move or after it, whole, with nothing left over; the model follows what the
    /// Store kept.
    fn crash_move(&mut self, blob: usize, pairs: &[CopyPair], step: usize) -> Result<(), String> {
        count(|t| t.move_calls += 1);
        let (hash, at) = (BlobHash::of(blob_bytes(blob)), Moment(self.clock));
        let before = self.model.clone();
        let expected = before.move_large(&hash, pairs, self.engine.keeps_pages());
        if !self.handle().stop_after_compaction_step(step) {
            return Err(format!("the Store has no compaction step {step}"));
        }
        let got = self.handle().move_large(&hash, pairs, at);
        match (expected, got) {
            (Err(words), Err(r)) if words.contains(&r.word) => {
                // Refused before its first step: the point goes with the call, and the store goes
                // on.
                count(|t| t.armed_not_reached += 1);
                Ok(())
            }
            (Ok(after), Err(r)) if r.word == words::STOPPED => {
                count(|t| t.move_crashes += 1);
                self.check_one_list_and_copies("at move stop")?;
                self.dead_takes_nothing()?;
                self.reopen(false)?;
                self.settle_move(before, after, step)?;
                self.what_the_cut_move_wrote_is_gone(step)?;
                self.no_leftovers()
            }
            (expected, got) => {
                let expected = expected.map(|_| "moved");
                let call = format!("a move of blob {blob} to {pairs:?} stopped after step {step}");
                let stopped = words::STOPPED;
                Err(format!("{call} answered {got:?}, not {stopped}: the model {expected:?}"))
            }
        }
    }

    /// A move of a text (objective 52, piece A2, `WriteHandle::move_texts`): the body of row `key` is
    /// kept from here on packed as `packing` says, or in its page again; nothing a reader sees
    /// changes, which the check after the call holds against the model's rows. The move writes
    /// files of rows again ("the newest changes become a file first", then "the files they were
    /// written from go"): a snapshot of an earlier open may then end `store.moment_gone`, as after
    /// any compaction and any move of a large file.
    fn move_text(&mut self, key: usize, packing: Option<CopyPacking>) -> Result<(), String> {
        count(|t| t.text_move_calls += 1);
        let (key, at) = (row_key(key), Moment(self.clock));
        let expected = self.model.move_text(&key, packing, self.engine.keeps_pages());
        let got = self.handle().move_texts(std::slice::from_ref(&key), packing, at);
        match (expected, got) {
            (Ok(next), Ok(moved)) => {
                let changed = next.texts.get(&key) != self.model.texts.get(&key);
                if moved.moved != u64::from(changed) {
                    let call = format!("move_texts of {key:?} to {packing:?}");
                    let said = moved.moved;
                    let model = format!("in the model it changes: {changed}");
                    return Err(format!("{call} moved {said} bodies; {model}"));
                }
                count(|t| t.text_moves += moved.moved);
                self.model = next;
                self.held_let_go(true)
            }
            (Err(words), Err(r)) if words.contains(&r.word) => {
                count_refusal(&r);
                Ok(())
            }
            (expected, got) => {
                let expected = expected.map(|_| "moved");
                let call = format!("move_texts of {key:?} to {packing:?}");
                Err(format!("{call} answered {got:?}, the model {expected:?}"))
            }
        }
    }

    /// The move of a text with the engine made to stop after its step `step`, then an open:
    /// "Stopped at any step before the switch the store has all it had, and the next open removes
    /// what was written; stopped after it the next open removes the old files." Where the journal
    /// holds a record, "the newest changes become a file first", a compaction with the same steps:
    /// the stop then cuts that, and the body lies where it lay.
    fn crash_move_text(
        &mut self,
        key: usize,
        packing: Option<CopyPacking>,
        step: usize,
    ) -> Result<(), String> {
        count(|t| t.text_move_calls += 1);
        let (key, at) = (row_key(key), Moment(self.clock));
        let before = self.model.clone();
        let expected = before.move_text(&key, packing, self.engine.keeps_pages());
        if !self.handle().stop_after_compaction_step(step) {
            return Err(format!("the Store has no compaction step {step}"));
        }
        let got = self.handle().move_texts(std::slice::from_ref(&key), packing, at);
        match (expected, got) {
            (Err(words), Err(r)) if words.contains(&r.word) => {
                count(|t| t.armed_not_reached += 1);
                Ok(())
            }
            // Nothing to move and no record to write as a file first: no step is reached, and the
            // point goes with the call.
            (Ok(after), Ok(moved)) if moved.moved == 0 && after.texts == before.texts => {
                count(|t| t.armed_not_reached += 1);
                Ok(())
            }
            (Ok(after), Err(r)) if r.word == words::STOPPED => {
                count(|t| t.text_move_crashes += 1);
                self.check_one_list_and_copies("at text move stop")?;
                self.dead_takes_nothing()?;
                self.reopen(false)?;
                self.settle_text_move(before, after, step)?;
                self.what_the_cut_move_wrote_is_gone(step)?;
                self.no_leftovers()
            }
            (expected, got) => {
                let expected = expected.map(|_| "moved");
                let cut = format!("stopped after step {step}");
                let call = format!("a move of the text {key:?} to {packing:?} {cut}");
                let stopped = words::STOPPED;
                Err(format!("{call} answered {got:?}, not {stopped}: the model {expected:?}"))
            }
        }
    }

    /// Objective 52, piece A3: `WriteHandle::move_texts_to`, the bodies of the rows `keys` kept from
    /// here on as `packings` say, one copy for each, or (a first packing of one unit) as one unit in
    /// one file. With `step` the engine is made to stop after that step, then the store is opened:
    /// "nothing is removed before the switch", so it holds the model before the move or after it.
    fn move_texts_to(
        &mut self,
        keys: &[usize],
        packings: &[CopyPacking],
        step: Option<usize>,
    ) -> Result<(), String> {
        count(|t| t.text_move_calls += 1);
        let keys: Vec<RowKey> = keys.iter().map(|key| row_key(*key)).collect();
        let at = Moment(self.clock);
        let before = self.model.clone();
        let expected = before.move_texts_to(&keys, packings, self.engine.keeps_pages());
        if let Some(step) = step
            && !self.handle().stop_after_compaction_step(step)
        {
            return Err(format!("the Store has no compaction step {step}"));
        }
        let got = self.handle().move_texts_to(&keys, packings, at);
        let call = format!("move_texts_to of {keys:?} to {packings:?} with the stop {step:?}");
        match (expected, got, step) {
            (Err(words), Err(r), step) if words.contains(&r.word) => {
                match step {
                    Some(_) => count(|t| t.armed_not_reached += 1),
                    None => count_refusal(&r),
                }
                Ok(())
            }
            (Ok(after), Ok(moved), step) => {
                let unit = packings.first().is_some_and(|packing| packing.one_unit());
                let differs = |key: &&RowKey| after.texts.get(*key) != before.texts.get(*key);
                let changed = keys.iter().filter(differs).count() as u64;
                let of_the_unit = keys.iter().filter(|key| after.texts.contains_key(*key));
                let of_the_unit = of_the_unit.count() as u64;
                // A unit: "passed over only when one file holds them all, packed as told; else all
                // of them move into one file".
                let as_told = match unit {
                    true => moved.moved == of_the_unit || (changed == 0 && moved.moved == 0),
                    false => moved.moved == changed,
                };
                if !as_told {
                    let said = moved.moved;
                    let model = format!("in the model {changed} change, of {of_the_unit}");
                    return Err(format!("{call} moved {said} bodies; {model}"));
                }
                if step.is_some() && moved.moved > 0 {
                    return Err(format!("{call} moved {} bodies past its stop", moved.moved));
                }
                if step.is_some() {
                    // Nothing to move: no step is reached, and the point goes with the call.
                    count(|t| t.armed_not_reached += 1);
                }
                count(|t| t.text_moves += moved.moved);
                self.model = after;
                if unit {
                    self.the_unit_is_one_file(&keys)?;
                }
                // As after any move of a text: the files it was written from went.
                self.held_let_go(true)
            }
            (Ok(after), Err(r), Some(step)) if r.word == words::STOPPED => {
                count(|t| t.text_move_crashes += 1);
                self.check_one_list_and_copies("at the stop of a move into copies")?;
                self.dead_takes_nothing()?;
                self.reopen(false)?;
                self.settle_text_move(before, after, step)?;
                self.what_the_cut_move_wrote_is_gone(step)?;
                self.no_leftovers()
            }
            (expected, got, _) => {
                let expected = expected.map(|_| "moved");
                Err(format!("{call} answered {got:?}, the model {expected:?}"))
            }
        }
    }

    /// "They are passed over only when one file holds them all": after a unit was packed, every
    /// body of `keys` that left its page lies in the same file of bodies.
    fn the_unit_is_one_file(&self, keys: &[RowKey]) -> Result<(), String> {
        let store = self.store();
        let kept = keys.iter().filter_map(|key| store.text_kept(key));
        let files: BTreeSet<Vec<String>> = kept
            .filter(|kept| kept.away.is_some())
            .map(|kept| kept.files)
            .collect();
        if files.len() > 1 {
            return Err(format!("a unit lies in more files than one: {files:?}"));
        }
        Ok(())
    }

    /// A DAMAGED FIRST COPY'S READ (objective 52, piece A3). `Stand::body` and `Open::open` by their
    /// contract in `WriteHandle::move_texts_to` and `CopyKept::missing`: "A copy that could not give
    /// its piece COUNTS AS MISSING [...] and the next one answers"; "The next good copy answers and
    /// the mover writes this one again; nothing is removed for it". One byte of the first copy's
    /// file is changed while the store is closed; after the open every row reads as the model has
    /// it, the list names the copies it named, and their files lie in the folder. Then the copy is
    /// written again by the one way to move, with `step` under a stop and an open, and every piece
    /// of the folder opens again.
    fn read_damaged_copy(&mut self, key: usize, step: Option<usize>) -> Result<(), String> {
        let key = row_key(key);
        let kept = self.store().text_kept(&key);
        let Some(kept) = kept.filter(|kept| kept.files.len() >= 2) else {
            // Not kept in two copies: there is no first copy to damage.
            return Ok(());
        };
        let packings: Vec<CopyPacking> = kept.copies.iter().map(|copy| copy.pair.packing).collect();
        self.open = None;
        let first = self.folder.path().join(&kept.files[0]);
        let read = std::fs::read(&first);
        let mut bytes = read.map_err(|e| format!("the first copy cannot be read: {e}"))?;
        let middle = bytes.len() / 2;
        bytes[middle] ^= 0x55;
        std::fs::write(&first, &bytes).map_err(|e| format!("the first copy is not written: {e}"))?;
        self.reopen(false)?;
        self.model = self.model.at_open();
        // The read: every row as the model has it. The second copy answers.
        let binds = self.differences(&self.model)?;
        self.bind(binds);
        let now = self.store().text_kept(&key);
        let now = now.ok_or_else(|| format!("{key:?} is gone after a read of a damaged copy"))?;
        if now.files != kept.files {
            let (was, is) = (&kept.files, &now.files);
            return Err(format!("a damaged copy changed the list: it named {was:?}, now {is:?}"));
        }
        if let Some(gone) = now.files.iter().find(|file| !self.folder.path().join(file).exists()) {
            return Err(format!("the copy {gone} was removed for a damaged copy"));
        }
        let missing: Vec<bool> = now.copies.iter().map(|copy| copy.missing).collect();
        if missing.first() != Some(&true) || missing.iter().skip(1).any(|missing| *missing) {
            let read = "after a read of a damaged first copy";
            return Err(format!("{read} the copies count missing: {missing:?}"));
        }
        // The mover writes the missing copy again as it writes any other.
        let at = Moment(self.clock);
        if let Some(step) = step
            && !self.handle().stop_after_compaction_step(step)
        {
            return Err(format!("the Store has no compaction step {step}"));
        }
        count(|t| t.text_move_calls += 1);
        let mut written = self.handle().move_texts_to(std::slice::from_ref(&key), &packings, at);
        if step.is_some() && written.as_ref().is_err_and(|r| r.word == words::STOPPED) {
            count(|t| t.text_move_crashes += 1);
            self.check_one_list_and_copies("at the stop of a copy written again")?;
            self.reopen(false)?;
            self.model = self.model.at_open();
            let binds = self.differences(&self.model)?;
            self.bind(binds);
            self.no_leftovers()?;
            // Where the stop came before the switch the copy is written again now.
            written = self.handle().move_texts_to(std::slice::from_ref(&key), &packings, at);
        }
        let not_written = |r| format!("a missing copy of {key:?} was not written again: {r}");
        let moved = written.map_err(not_written)?;
        count(|t| t.text_moves += moved.moved);
        let after = self.store().text_kept(&key);
        let gone = || format!("{key:?} is gone after its copy was written again");
        let after = after.ok_or_else(gone)?;
        let good = after.copies.iter().filter(|copy| !copy.missing);
        let good: Vec<CopyPacking> = good.map(|copy| copy.pair.packing).collect();
        if good != packings {
            let again = "after a copy was written again";
            return Err(format!("{again} the good copies are {good:?}, not {packings:?}"));
        }
        let folder = unpack(&FolderFiles::new(self.folder.path()), &self.key)
            .map_err(|r| format!("the folder does not unpack: {r}"))?;
        if folder.unopened != 0 {
            let unopened = folder.unopened;
            let again = "after a copy was written again";
            return Err(format!("{again} {unopened} pieces of the folder do not open"));
        }
        self.held_let_go(true)
    }

    /// A UNIT'S WAKE (objective 52, piece A3), `Store::wake_units`: "of every file of bodies packed
    /// as one unit of which a thing was opened from the disk since the last call, the pieces not
    /// held in memory are read, so the next thing opened of that unit asks the disk for nothing";
    /// "Nothing is written and no answer changes". Then `WriteHandle::keep_good_reads`: "one switch
    /// of the journal's head writes when each copy was last read good, with every record carried as
    /// it is", after which the one list holds as after every call. With `step` a stop is armed that
    /// no step of a wake reaches, and the store is opened: it holds the model.
    ///
    /// The pilot's store holds no page ([`TINY_MEMORY`]), and of that `Store::wake_units` says
    /// "under a number too small for a piece the unit stays asleep and every thing of it is still
    /// opened, each with its own piece", which every other call of a run reads by. For this one
    /// call every page read stays (`hold_pages_under(None)`), and the number is the tiny one again
    /// when it ends.
    fn wake_unit(&mut self, key: usize, step: Option<usize>) -> Result<(), String> {
        let key = row_key(key);
        if let Some(step) = step
            && !self.handle().stop_after_compaction_step(step)
        {
            return Err(format!("the Store has no compaction step {step}"));
        }
        self.handle().hold_pages_under(None);
        let woken = self.the_unit_wakes(&key);
        self.handle().hold_pages_under(Some(TINY_MEMORY));
        woken?;
        match step {
            None => {
                let kept = self.handle().keep_good_reads();
                kept.map_err(|r| format!("the marks of good reads are not written: {r}"))?;
                Ok(())
            }
            Some(_) => {
                count(|t| t.armed_not_reached += 1);
                self.reopen(false)?;
                self.model = self.model.at_open();
                Ok(())
            }
        }
    }

    /// The first thing of a unit opened, the unit's wake, and every thing of it opened after.
    fn the_unit_wakes(&self, key: &RowKey) -> Result<(), String> {
        let store = self.store();
        store.reads_at(Moment(self.clock));
        // The first thing opened.
        if store.snapshot().get(key) != self.model.rows.get(key).cloned() {
            let first = "the first thing opened of a unit";
            return Err(format!("{first}, {key:?}, is not the model's row"));
        }
        let woke = store.wake_units().map_err(|r| format!("a unit does not wake: {r}"))?;
        count(|t| t.unit_pieces_woken += woke);
        let of_a_unit = |kept: &core_store::TextKept| {
            let first = kept.copies.first();
            first.is_some_and(|copy| copy.pair.packing.one_unit())
        };
        if let Some(unit) = store.text_kept(key).filter(of_a_unit) {
            let asked = || store.pages_held().map_or(0, |held| held.body_pieces_opened);
            let before = asked();
            for other in key_space() {
                if store.text_kept(&other).is_some_and(|kept| kept.files == unit.files)
                    && store.snapshot().get(&other) != self.model.rows.get(&other).cloned()
                {
                    let woke = "a thing of a unit that woke";
                    return Err(format!("{woke}, {other:?}, is not the model's row"));
                }
            }
            if asked() != before {
                let more = asked() - before;
                let woke = "after a unit woke";
                return Err(format!("{woke}, its things asked the disk for {more} pieces"));
            }
            count(|t| t.unit_wakes += 1);
        }
        Ok(())
    }

    /// After a move of a text cut at a stop and an open: the Store holds the model before the move
    /// or after it, whole: every row reads as it did, and the body lies where it lay before the
    /// switch, or where the move put it from the switch on.
    fn settle_text_move(&mut self, before: Model, after: Model, step: usize) -> Result<(), String> {
        let (before, after) = (before.at_open(), after.at_open());
        let (kept, binds) = match (self.differences(&after), self.differences(&before)) {
            (Ok(binds), Err(_)) => {
                count(|t| t.text_switched[step] += 1);
                (after, binds)
            }
            (Err(_), Ok(binds)) => {
                count(|t| t.text_kept[step] += 1);
                (before, binds)
            }
            (Ok(binds), Ok(_)) => {
                count(|t| t.text_alike += 1);
                (after, binds)
            }
            (Err(not_after), Err(not_before)) => {
                let name = CompactionStep::ALL[step - 1].name();
                return Err(format!(
                    "after a move of a text cut at step {step} ({name}) the Store holds \
                     neither the \
                     model before the move ({not_before}) nor after it ({not_after})"
                ));
            }
        };
        self.bind(binds);
        self.model = kept;
        Ok(())
    }

    /// After a move cut at a stop and the open after it: "the next open removes what was written"
    /// (stopped before the switch) or "the old bytes" (stopped after it), so no file of pages is
    /// left that the journal's head does not name.
    fn what_the_cut_move_wrote_is_gone(&self, step: usize) -> Result<(), String> {
        let files = FolderFiles::new(self.folder.path());
        let folder = unpack(&files, &self.key)
            .map_err(|r| format!("the folder does not unpack: {r}"))?;
        if !folder.unlisted.is_empty() {
            let name = CompactionStep::ALL[step - 1].name();
            let left = &folder.unlisted;
            let why = format!("files no head names are left: {left:?}");
            return Err(format!("after a move cut at step {step} ({name}) and an open, {why}"));
        }
        Ok(())
    }

    /// After a move cut at a stop and an open: the Store holds the model before the move or after
    /// it, whole: the bytes at the old pairs before the switch, at the new ones from it.
    fn settle_move(&mut self, before: Model, after: Model, step: usize) -> Result<(), String> {
        let (before, after) = (before.at_open(), after.at_open());
        let (kept, binds) = match (self.differences(&after), self.differences(&before)) {
            (Ok(binds), Err(_)) => {
                count(|t| t.move_switched[step] += 1);
                (after, binds)
            }
            (Err(_), Ok(binds)) => {
                count(|t| t.move_kept[step] += 1);
                (before, binds)
            }
            (Ok(binds), Ok(_)) => {
                count(|t| t.move_alike += 1);
                (after, binds)
            }
            (Err(not_after), Err(not_before)) => {
                let name = CompactionStep::ALL[step - 1].name();
                return Err(format!(
                    "after a move cut at step {step} ({name}) the Store holds neither the model \
                     before the move ({not_before}) nor after it ({not_after})"
                ));
            }
        };
        self.bind(binds);
        self.model = kept;
        Ok(())
    }

    /// Objective 52, row 2 (a) and (b): the list of large files in memory equals the list of the
    /// head on the disk, and every copy file the disk's head names exists in the folder.
    #[cfg(feature = "one-list")]
    fn check_one_list_and_copies(&self, when: &str) -> Result<(), String> {
        if !self.engine.keeps_pages() {
            return Ok(());
        }
        let store = self.store();
        let in_memory = store
            .large_list_in_memory()
            .ok_or_else(|| format!("{when}: journal store gave no in-memory large list"))?;
        let on_disk = store
            .large_list_on_disk()
            .map_err(|r| format!("{when}: large_list_on_disk failed: {r}"))?
            .ok_or_else(|| format!("{when}: journal store gave no on-disk large list"))?;
        if in_memory != on_disk {
            return Err(format!(
                "{when}: ONE LIST violated: in memory {in_memory:?}, on disk {on_disk:?}"
            ));
        }
        for entry in &on_disk {
            for copy in &entry.copies {
                if let Some(file) = &copy.file
                    && !self.folder.path().join(file).exists()
                {
                    return Err(format!(
                        "{when}: copy {file} of large file {} named by the disk head is missing from the folder",
                        &entry.hash.to_hex()[..12]
                    ));
                }
            }
        }
        // Piece A2: the same two for the files of bodies, which the list of the files of rows names.
        let in_memory = store
            .text_list_in_memory()
            .ok_or_else(|| format!("{when}: no in-memory list of files of bodies"))?;
        let on_disk = store
            .text_list_on_disk()
            .map_err(|r| format!("{when}: text_list_on_disk failed: {r}"))?
            .ok_or_else(|| format!("{when}: no on-disk list of files of bodies"))?;
        if in_memory != on_disk {
            return Err(format!(
                "{when}: ONE LIST violated for the files of bodies: in memory {in_memory:?}, \
                 on disk {on_disk:?}"
            ));
        }
        for copy in &on_disk {
            if let Some(file) = &copy.file
                && !self.folder.path().join(file).exists()
            {
                return Err(format!(
                    "{when}: the file of bodies {file} named by the disk head is missing \
                     from the folder"
                ));
            }
        }
        count(|t| t.one_list_checks += 1);
        Ok(())
    }

    #[cfg(not(feature = "one-list"))]
    fn check_one_list_and_copies(&self, _when: &str) -> Result<(), String> {
        Ok(())
    }

    /// Objective 52, row 2 (S2): an erase of row `key` (delete the row, then `compact_erasing`
    /// from before the delete). Once it says done, no file of the folder holds any blob not kept by
    /// a live row or an active staging, every piece opens, and no unlisted file remains.
    fn erase(&mut self, key: usize) -> Result<(), String> {
        let rk = row_key(key);
        let delete = Change { expects: Vec::new(), ops: vec![Op::Delete { key: rk }] };
        self.apply(delete)?;
        let done = self
            .handle()
            .compact_erasing(0)
            .map_err(|r| format!("compact_erasing(0): {r}"))?;
        if done.seq != self.model.seq {
            return Err(format!(
                "erase's compaction holds commit {}, the model is at {}",
                done.seq, self.model.seq
            ));
        }
        if self.log_bytes() != 0 {
            return Err(format!(
                "erase left a log of {} bytes after compact_erasing",
                self.log_bytes()
            ));
        }
        self.held_let_go(false)?;
        self.no_erased_copy_left()?;
        count(|t| t.erases += 1);
        Ok(())
    }

    /// S2: after an erase says done, no file of the folder holds the bytes of a blob not kept by a
    /// live row or an active staging, every piece opens under the key, and no unlisted file of pages
    /// remains.
    fn no_erased_copy_left(&self) -> Result<(), String> {
        count(|t| t.folders_looked_through += 1);
        let files = FolderFiles::new(self.folder.path());
        let folder =
            unpack(&files, &self.key).map_err(|r| format!("the folder does not unpack: {r}"))?;
        if folder.unopened > 0 {
            return Err(format!(
                "{} pieces of the folder do not open with its key after erase",
                folder.unopened
            ));
        }
        if !folder.unlisted.is_empty() {
            return Err(format!(
                "files of pages no head names are left after erase: {:?}",
                folder.unlisted
            ));
        }
        for i in 0..2 {
            let bytes = blob_bytes(i);
            let h = BlobHash::of(bytes);
            if !self.model.blob_files.contains(&h) && folder.holds(bytes) {
                return Err(format!(
                    "S2: blob {i} has no use and no active staging after erase, yet a file of the folder holds its bytes"
                ));
            }
        }
        self.no_leftovers()
    }

    /// An erase stopped after step `step` of its delete commit (`!in_compaction`) or of its
    /// `compact_erasing` (`in_compaction`), then an open.
    fn crash_erase(&mut self, key: usize, in_compaction: bool, step: usize) -> Result<(), String> {
        let rk = row_key(key);
        let delete = Change { expects: Vec::new(), ops: vec![Op::Delete { key: rk }] };
        if !in_compaction {
            count(|t| t.erase_commit_crashes += 1);
            return self.crash_apply(delete, step, false);
        }
        self.apply(delete)?;
        self.check_one_list_and_copies("after erase delete")?;
        let log_before = self.log_bytes();
        if !self.handle().stop_after_compaction_step(step) {
            return Err(format!("the Store has no compaction step {step}"));
        }
        match self.handle().compact_erasing(0) {
            Err(r) if r.word == words::STOPPED => {}
            other => {
                return Err(format!(
                    "S2: compact_erasing with a stop after step {step} answered {other:?}, not {}",
                    words::STOPPED
                ));
            }
        }
        count(|t| t.erase_compaction_crashes += 1);
        self.check_one_list_and_copies("at erase compaction stop")?;
        self.dead_takes_nothing()?;
        self.reopen(false)?;
        self.model = self.model.at_open();
        let log_after = self.log_bytes();
        let name = CompactionStep::ALL[step - 1].name();
        if log_before != 0 && (log_after == 0) != (step >= SWITCHES_FROM_COMPACTION_STEP) {
            return Err(format!(
                "an erase compaction cut at step {step} ({name}): the switch is step 6, but log is {log_after} bytes (was {log_before})"
            ));
        }
        let files = FolderFiles::new(self.folder.path());
        let folder =
            unpack(&files, &self.key).map_err(|r| format!("the folder does not unpack: {r}"))?;
        if !folder.unlisted.is_empty() {
            return Err(format!(
                "after an erase compaction cut at step {step} ({name}) and an open, unlisted files remain: {:?}",
                folder.unlisted
            ));
        }
        self.no_leftovers()
    }

    /// A bounded range read (schedule-8) of the moment `view` names, against the model's rows of
    /// that moment; the provided body of `View::scan_range` must give the same.
    fn scan_range(&mut self, t: &Name, from: &[u8], to: Option<&[u8]>, limit: usize, view: ScanView) -> Result<(), String> {
        count(|t| t.scans += 1);
        let (snapshot, rows) = match view {
            ScanView::Raw => (self.store().snapshot(), self.model.rows.clone()),
            ScanView::Held(i) if !self.held.is_empty() => {
                let (s, m, _) = &self.held[i % self.held.len()];
                (s.clone(), if s.mode() == SnapshotMode::Shown { m.shown_rows() } else { m.rows.clone() })
            }
            ScanView::Shown | ScanView::Held(_) => (self.store().shown(), self.model.shown_rows()),
        };
        let want = model::scan_range(&rows, t, from, to, limit);
        let got = snapshot.scan_range(t, from, to, limit);
        let label = |rows: &[(Vec<u8>, Row)]| rows.iter().map(|(k, _)| String::from_utf8_lossy(k).into_owned()).collect::<Vec<_>>();
        if got != want {
            return Err(format!(
                "a bounded scan of {t} from {from:?} to {to:?}, limit {limit}, mode {:?}, gives {:?}; the model {:?}",
                snapshot.mode(),
                label(&got),
                label(&want)
            ));
        }
        let provided = ProvidedScan(&snapshot).scan_range(t, from, to, limit);
        if provided != want {
            return Err(format!("the provided body of scan_range gives {:?}; the model {:?}", label(&provided), label(&want)));
        }
        Ok(())
    }

    fn read_feed(&mut self, reader: &[u8], limit: usize, then_acknowledge: bool) -> Result<(), String> {
        let got = self.store().read_feed(reader, limit);
        let expected = self.model.read_all(reader);
        let page = match (got, expected) {
            (Err(r), Err(word)) if r.word == word => {
                if word == words::FEED_GAP {
                    count(|t| t.gaps_told += 1);
                }
                return Ok(());
            }
            (Ok(page), Ok((all, last))) => {
                let after = self.model.cursors.get(reader).map(|c| c.through).unwrap_or(0);
                self.page_holds(&page.items, page.through, &all, after, last, limit)?;
                page
            }
            (got, expected) => return Err(format!("ST-8: read_feed answered {got:?}, the model {expected:?}")),
        };
        if then_acknowledge {
            let ack = Op::Acknowledge { reader: reader.to_vec(), through: page.through, at: Moment(self.clock) };
            if !self.apply(Change { expects: vec![], ops: vec![ack] })? {
                return Err(format!("ST-8: acknowledging the page just read (through {}) was refused", page.through));
            }
        }
        Ok(())
    }

    /// A page of the feed (ST-8): whole commits after the cursor, every entry of a known kind in
    /// them and nothing else, in commit order; it moves on when there is something to read; and
    /// it ends at the first commit's end where it holds `limit` items.
    fn page_holds(&self, items: &[FeedItem], through: u64, all: &[FeedItem], after: u64, last: u64, limit: usize) -> Result<(), String> {
        if through < after || through > last {
            return Err(format!("ST-8: a page ends at commit {through}, outside the cursor {after} and the last commit {last}"));
        }
        let want: Vec<FeedItem> = all.iter().filter(|i| i.entry.seq <= through).cloned().collect();
        if items != want.as_slice() {
            return Err(format!("ST-8: a page through {through} holds {:?}, the model {:?}", seqs(items), seqs(&want)));
        }
        if !all.is_empty() && items.is_empty() {
            return Err("ST-8: a page is empty while there are entries to read".into());
        }
        let in_page: Vec<u64> = self.model.feed.iter().map(|i| i.entry.seq).filter(|s| *s > after && *s <= through).collect();
        if let Some(final_commit) = in_page.last() {
            let before_final = items.iter().filter(|i| i.entry.seq < *final_commit).count();
            if before_final >= limit.max(1) {
                return Err(format!("ST-8: a page of limit {limit} runs past a commit's end where it was full"));
            }
        }
        if through < last && (items.len() < limit.max(1) || in_page.last() != Some(&through)) {
            return Err(format!("ST-8: a page stops at commit {through} before it is full or not at a commit's end"));
        }
        Ok(())
    }

    fn resync(&mut self, reader: &[u8], from: Source) -> Result<(), String> {
        let source = match from {
            Source::Held(i) if !self.held.is_empty() => Some(self.held[i % self.held.len()].0.clone().shown()),
            Source::Ahead => None,
            _ => Some(self.store().shown()),
        };
        let through = source.as_ref().map(|s| s.seq()).unwrap_or(self.model.seq + 1);
        let op = Op::Resync { reader: reader.to_vec(), through, at: Moment(self.clock) };
        if self.apply(Change { expects: vec![], ops: vec![op] })? {
            count(|t| t.resyncs += 1);
            let source = source.ok_or("ST-8: a resync to a commit that does not exist was taken")?;
            self.copies.insert(reader.to_vec(), rows_of(&source));
        }
        Ok(())
    }

    // -----------------------------------------------------------------------------------------
    // The comparison
    // -----------------------------------------------------------------------------------------

    fn bind(&mut self, binds: Vec<(Token, Id)>) {
        for (t, id) in binds {
            self.real_of.insert(t, id);
            self.token_of.insert(id, t);
        }
    }

    /// After every call: the Store is the model, every held snapshot still shows its moment, no
    /// cursor moved back, and every reader that applies what it was told sees what is shown. After
    /// an open or a scrub, no file of the folder holds a blob no row uses.
    fn check(&mut self) -> Result<(), String> {
        self.check_one_list_and_copies("after call")?;
        let binds = self.differences(&self.model)?;
        self.bind(binds);
        if std::mem::take(&mut self.swept) {
            self.no_file_holds_a_blob_no_row_uses()?;
        }
        self.held_moments_hold()?;
        self.cursors_only_move_forward()?;
        self.reader_copies_hold()
    }

    /// How the open Store differs from `m`, or the tokens it gave for markers `m` names first.
    fn differences(&self, m: &Model) -> Result<Vec<(Token, Id)>, String> {
        let store = self.store();
        let raw = store.snapshot();
        let shown = store.shown();
        if raw.seq() != m.seq {
            return Err(format!("the Store is at commit {}, the model at {}", raw.seq(), m.seq));
        }
        let rows: BTreeMap<RowKey, Row> = raw.raw_rows().map(|(k, r)| (k.clone(), r.clone())).collect();
        if rows != m.rows {
            return Err(format!("ST-2/ST-7 rows: {}", rows_differ(&rows, &m.rows)));
        }
        let want_shown = m.shown_rows();
        for k in key_space() {
            // Piece A2: where the body of each row lies, as the core knows it (`Store::text_kept`).
            // From piece A3 every copy of it, in the order a read takes them.
            let packings = |kept: core_store::TextKept| -> Vec<CopyPacking> {
                kept.copies.iter().map(|copy| copy.pair.packing).collect()
            };
            let kept = store.text_kept(&k).map(packings);
            let want = m.rows.get(&k).map(|_| m.texts.get(&k).cloned().unwrap_or_default());
            if kept != want {
                return Err(format!("the body of {k:?} is kept as {kept:?}, the model {want:?}"));
            }
            if raw.get(&k) != m.rows.get(&k).cloned() {
                return Err(format!("the raw view's get of {k:?} differs"));
            }
            if shown.get(&k) != want_shown.get(&k).cloned() {
                return Err(format!("ST-7: the shown view's get of {k:?} differs"));
            }
        }
        for t in [table(0), table(1)] {
            for (view, want) in [(&raw, &m.rows), (&shown, &want_shown)] {
                let expected: Vec<(Vec<u8>, Row)> = want.iter().filter(|(k, _)| k.table == t).map(|(k, r)| (k.key.clone(), r.clone())).collect();
                if view.scan(&t, b"") != expected {
                    return Err(format!("ST-7: a scan of {t} in mode {:?} differs", view.mode()));
                }
            }
        }
        let unknown: BTreeMap<RowKey, Row> = raw
            .raw_rows()
            .filter(|(_, r)| !raw.is_known(&r.kind))
            .map(|(k, r)| (k.clone(), r.clone()))
            .collect();
        let want_unknown: BTreeMap<RowKey, Row> = m.rows.iter().filter(|(_, r)| !m.knows(&r.kind)).map(|(k, r)| (k.clone(), r.clone())).collect();
        if unknown != want_unknown {
            return Err(format!("ST-7: the rows of unknown kinds differ: {}", rows_differ(&unknown, &want_unknown)));
        }
        for k in (0..3).map(kind) {
            if store.kind(&k).is_some() != m.knows(&k) || raw.is_known(&k) != m.knows(&k) {
                return Err(format!("ST-7: the Store and the model disagree whether {k} is known"));
            }
        }
        let binds = self.marker_tokens(&(0..2).flat_map(|w| store.markers(&work(w))).collect::<Vec<_>>(), m, true)?;
        let feed = store.feed_since(0);
        let want: Vec<FeedEntry> = m.feed.iter().map(|i| i.entry.clone()).collect();
        if feed != want {
            return Err(format!("ST-2/ST-8: the feed kept is {:?}, the model's {:?}", entries(&feed), entries(&want)));
        }
        if store.feed_pruned_through() != m.pruned_through {
            return Err(format!("ST-8: the feed is pruned through {}, the model's through {}", store.feed_pruned_through(), m.pruned_through));
        }
        for r in readers() {
            if store.cursor(&r) != m.cursors.get(&r).copied() {
                return Err(format!("ST-8: the cursor of {} is {:?}, the model's {:?}", label(&r), store.cursor(&r), m.cursors.get(&r)));
            }
            let real = store.read_feed(&r, usize::MAX).map(|p| (p.items, p.through)).map_err(|e| e.word);
            let want = m.read_all(&r);
            if real != want {
                return Err(format!("ST-8: what {} may read next is {:?}, the model's {:?}", label(&r), real, want));
            }
        }
        for i in 0..2 {
            let bytes = blob_bytes(i);
            let h = BlobHash::of(bytes);
            let uses = m.blob_uses.get(&h).copied().unwrap_or(0);
            if store.blob_uses(&h) != uses {
                return Err(format!("ST-2: blob {i} has {} uses, the model {uses}", store.blob_uses(&h)));
            }
            let read = store.blob(&h).map_err(|r| format!("blob {i} cannot be read: {r}"))?;
            if read.as_deref() != (uses > 0).then_some(bytes) {
                return Err(format!("blob {i}: the Store gives {read:?} with {uses} uses"));
            }
            // The file as staged lies beside the rows until a move: the move removes the old bytes,
            // and staging bytes it keeps writes nothing.
            let as_staged = m.blob_files.contains(&h) && !m.moved.contains_key(&h);
            let file = self.folder.path().join("blobs").join(h.to_hex()).exists();
            if file != as_staged {
                let why = format!("its file as staged is there: {file}; in the model: {as_staged}");
                return Err(format!("blob {i}: {why}"));
            }
            // Objective 52, where large files move: bytes a row uses are kept as staged before
            // their first move, then at the pairs of the last move, in the order a read takes them.
            if self.engine.keeps_pages() {
                let kept = store.large_kept(&h).map(|k| pairs_of(&k));
                let as_moved = || m.moved.get(&h).cloned().unwrap_or(vec![CopyPair::AS_STAGED]);
                let want = (uses > 0).then(as_moved);
                if kept != want {
                    return Err(format!("blob {i} is kept as {kept:?}, the model {want:?}"));
                }
            }
        }
        // Fourth pass: the blobs in use, each row's uses, and the unused files as an old carrier.
        let in_use: Vec<(BlobHash, u64)> = m.blob_uses.iter().map(|(h, n)| (*h, *n)).collect();
        if store.blobs_in_use() != in_use {
            return Err(format!("blobs in use: the Store {:?}, the model {in_use:?}", store.blobs_in_use()));
        }
        for k in 0..4 {
            let key = row_key(k);
            let want: Vec<BlobHash> = m.blob_rows.get(&key).map(|u| u.iter().copied().collect()).unwrap_or_default();
            if store.blobs_of_row(&key) != want {
                return Err(format!("the blobs of row {k}: the Store {:?}, the model {want:?}", store.blobs_of_row(&key)));
            }
        }
        let unused: Vec<BlobHash> = m.blob_files.iter().filter(|h| !m.blob_uses.contains_key(h)).copied().collect();
        let carriers = store.old_carriers().map_err(|r| format!("old_carriers: {r}"))?;
        let listed = carriers.iter().find_map(|c| match c {
            Carrier::UnusedBlobFiles { hashes } => Some(hashes.clone()),
            _ => None,
        });
        if listed.unwrap_or_default() != unused {
            return Err(format!("old carriers {carriers:?}; the model's unused blob files {unused:?}"));
        }
        Ok(binds)
    }

    /// The Store's markers against the model's, token by token (ST-3). A token the model gave
    /// first must be one the Store never gave before: a rewritten marker has a new token.
    fn marker_tokens(&self, real: &[Marker], m: &Model, may_bind: bool) -> Result<Vec<(Token, Id)>, String> {
        let want: Vec<(&(Name, Vec<u8>), &Token)> = m.markers.iter().collect();
        let real_keys: Vec<(Name, Vec<u8>)> = real.iter().map(|k| (k.work.clone(), k.key.clone())).collect();
        let want_keys: Vec<(Name, Vec<u8>)> = want.iter().map(|(k, _)| (*k).clone()).collect();
        if real_keys != want_keys {
            return Err(format!("ST-3: the markers are {:?}, the model's {:?}", marker_labels(&real_keys), marker_labels(&want_keys)));
        }
        let mut binds: Vec<(Token, Id)> = Vec::new();
        for (marker, (_, t)) in real.iter().zip(want) {
            match self.real_of.get(t) {
                Some(id) if *id == marker.token => {}
                Some(_) => return Err(format!("ST-3: the token of the marker {} changed with no write of it", marker.work)),
                None if !may_bind => return Err("ST-3: a held snapshot shows a marker the run never saw".into()),
                None => {
                    if self.token_of.contains_key(&marker.token) || binds.iter().any(|(_, id)| *id == marker.token) {
                        return Err(format!("ST-3: a marker of {} written again has a token given out before", marker.work));
                    }
                    binds.push((*t, marker.token));
                }
            }
        }
        Ok(binds)
    }

    /// Retires held snapshots that lawfully ended `store.moment_gone` (after a scrub for any
    /// snapshot, or after a reopen/merge for snapshots of a closed or crashed open). Any snapshot
    /// checked here must either still read its whole moment or report `store.moment_gone`, never
    /// another refusal or silent missing rows.
    fn held_let_go(&mut self, only_earlier: bool) -> Result<(), String> {
        let mut still = Vec::new();
        for (s, m, earlier) in std::mem::take(&mut self.held) {
            if only_earlier && !earlier {
                still.push((s, m, earlier));
                continue;
            }
            let read = s.raw_rows().count();
            if s.fault().is_none() {
                for k in key_space() {
                    let _ = s.get(&k);
                    if s.fault().is_some() {
                        break;
                    }
                }
            }
            if s.fault().is_none() {
                for w in 0..2 {
                    let _ = s.markers(&work(w));
                    if s.fault().is_some() {
                        break;
                    }
                }
            }
            if s.fault().is_none() {
                let _ = s.raw_rows().count();
            }
            match s.fault() {
                None => still.push((s, m, earlier)),
                Some(r) if r.word == words::MOMENT_GONE => {}
                Some(r) => {
                    let seq = m.seq;
                    return Err(format!(
                        "the snapshot of commit {seq} read {read} rows and ended {r}"
                    ));
                }
            }
        }
        self.held = still;
        Ok(())
    }

    /// ST-5: a snapshot keeps one moment, whatever was written, compacted, closed or crashed since.
    fn held_moments_hold(&self) -> Result<(), String> {
        for (s, m, _) in &self.held {
            let moment = |why: String| format!("ST-5: the snapshot of commit {} no longer shows its moment: {why}", m.seq);
            if let Some(refusal) = s.fault() {
                return Err(moment(format!("a read of it ended {refusal}")));
            }
            if s.seq() != m.seq {
                return Err(moment(format!("it says commit {}", s.seq())));
            }
            let rows: BTreeMap<RowKey, Row> = s.raw_rows().map(|(k, r)| (k.clone(), r.clone())).collect();
            // A read that could not be given says so: it is never told as rows that are not there.
            if let Some(refusal) = s.fault() {
                return Err(moment(format!("a read of it ended {refusal}")));
            }
            if rows != m.rows {
                return Err(moment(rows_differ(&rows, &m.rows)));
            }
            let want = if s.mode() == SnapshotMode::Shown { m.shown_rows() } else { m.rows.clone() };
            for k in key_space() {
                let got = s.get(&k);
                if let Some(refusal) = s.fault() {
                    return Err(moment(format!("a read of it ended {refusal}")));
                }
                if got != want.get(&k).cloned() {
                    return Err(moment(format!("its get of {k:?} differs")));
                }
            }
            for k in (0..3).map(kind) {
                if s.is_known(&k) != m.knows(&k) {
                    return Err(moment(format!("it now says {k} is known: {}", s.is_known(&k))));
                }
            }
            let markers: Vec<Marker> = (0..2).flat_map(|w| s.markers(&work(w))).collect();
            if let Some(refusal) = s.fault() {
                return Err(moment(format!("a read of it ended {refusal}")));
            }
            self.marker_tokens(&markers, m, false).map_err(moment)?;
        }
        Ok(())
    }

    /// ST-8: a cursor never moves back, across crashes, compactions and opens too.
    fn cursors_only_move_forward(&mut self) -> Result<(), String> {
        for r in readers() {
            let now = self.store().cursor(&r).map(|c| c.through);
            match (self.seen.get(&r).copied(), now) {
                (Some(seen), Some(now)) if now < seen => {
                    return Err(format!("ST-8: the cursor of {} moved back from {seen} to {now}", label(&r)));
                }
                (Some(_), None) => return Err(format!("ST-8: the cursor of {} is gone", label(&r))),
                (_, Some(now)) => {
                    self.seen.insert(r, now);
                }
                (None, None) => {}
            }
        }
        Ok(())
    }

    /// ST-8 end to end: a reader that resynced from a state and applied every page it
    /// acknowledged, and then reads what is left, holds exactly the rows the moment holds, on
    /// every key and of every kind (the regression of PF-1, held as card T8 decided it).
    fn reader_copies_hold(&self) -> Result<(), String> {
        let shown = rows_of(&self.store().snapshot());
        for (r, copy) in &self.copies {
            if self.model.in_gap(r) {
                continue;
            }
            let page = self.store().read_feed(r, usize::MAX).map_err(|e| format!("ST-8: {} cannot read: {e}", label(r)))?;
            let mut view = copy.clone();
            take(&mut view, &page.items);
            if view != shown {
                let keys = |m: &CopyRows| m.iter().map(|(k, v)| format!("{}/{}={}@{}", k.table, String::from_utf8_lossy(&k.key), v.0, v.2.0)).collect::<Vec<_>>();
                return Err(format!(
                    "ST-8: {} applied all it was told and holds {:?}; the shown view holds {:?}",
                    label(r),
                    keys(&view),
                    keys(&shown)
                ));
            }
        }
        Ok(())
    }
}

fn label(r: &[u8]) -> String {
    String::from_utf8_lossy(r).into_owned()
}
fn seqs(items: &[FeedItem]) -> Vec<(u64, String)> {
    items.iter().map(|i| (i.entry.seq, format!("{}{}", String::from_utf8_lossy(&i.entry.key.key), if i.entry.deleted { "-" } else { "+" }))).collect()
}
fn entries(feed: &[FeedEntry]) -> Vec<(u64, String)> {
    feed.iter().map(|e| (e.seq, format!("{}{}", String::from_utf8_lossy(&e.key.key), if e.deleted { "-" } else { "+" }))).collect()
}
fn marker_labels(keys: &[(Name, Vec<u8>)]) -> Vec<String> {
    keys.iter().map(|(w, k)| format!("{w}/{}", String::from_utf8_lossy(k))).collect()
}

// ---------------------------------------------------------------------------------------------
// The pilot as proptest-state-machine's system under test
// ---------------------------------------------------------------------------------------------

fn run_call(mut pilot: Pilot, call: Call) -> Pilot {
    if let Err(e) = pilot.step(&call) {
        // The first case that fails, before shrinking begins any other.
        count(|t| {
            if t.first_failed == 0 {
                t.first_failed = t.started;
            }
        });
        panic!("{e}");
    }
    pilot
}

impl StateMachineTest for Pilot {
    type SystemUnderTest = Pilot;
    type Reference = StoreCalls;

    fn init_test(plan: &Plan) -> Pilot {
        count(|t| t.started += 1);
        Pilot::new(*plan).unwrap_or_else(|e| panic!("{e}"))
    }
    fn apply(pilot: Pilot, _: &Plan, call: Call) -> Pilot {
        run_call(pilot, call)
    }
    fn teardown(_: Pilot, _: Plan) {
        count(|t| t.cases += 1);
    }
}

/// The pilot run with the large-file mix (`StoreCallsLargeFiles`).
#[allow(dead_code)] // used by the large-file mix, not by `after_merge`
pub struct LargeFilePilot;

impl StateMachineTest for LargeFilePilot {
    type SystemUnderTest = Pilot;
    type Reference = StoreCallsLargeFiles;

    fn init_test(plan: &Plan) -> Pilot {
        count(|t| t.started += 1);
        Pilot::new(*plan).unwrap_or_else(|e| panic!("{e}"))
    }
    fn apply(pilot: Pilot, _: &Plan, call: Call) -> Pilot {
        run_call(pilot, call)
    }
    fn teardown(_: Pilot, _: Plan) {
        count(|t| t.cases += 1);
    }
}

/// The pilot run against a model broken on purpose (`StoreCallsWithBrokenModel`).
pub struct BrokenPilot<const BREAK: u8>;

impl<const BREAK: u8> StateMachineTest for BrokenPilot<BREAK> {
    type SystemUnderTest = Pilot;
    type Reference = StoreCallsWithBrokenModel<BREAK>;

    fn init_test(plan: &Plan) -> Pilot {
        Pilot::new(*plan).unwrap_or_else(|e| panic!("{e}"))
    }
    fn apply(pilot: Pilot, _: &Plan, call: Call) -> Pilot {
        run_call(pilot, call)
    }
    fn teardown(_: Pilot, _: Plan) {
        count(|t| t.cases += 1);
    }
}
