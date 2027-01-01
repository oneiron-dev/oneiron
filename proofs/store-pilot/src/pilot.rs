//! The model follows the recovered image after each crash. The state machine generates
//! calls before the Store runs, so its generation state cannot make that decision.

use crate::calls::{
    Call, ChangePlan, ExpectPlan, OpPlan, PackingPlan, PairsPlan, Plan, ScanView, Source,
    StoreCalls, Target,
};
use crate::model::{self, Model, Token};
use core_store::{CopyPacking, CopyPair, CopyPlace, FolderFiles, LargeKept, PackCodec, Unpacked, unpack};
use core_store::{StepFiles, StopAfter};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal, Register, RegisterBuilder};
use core_rows::scope::{Axis, Moment, Place};
use core_secret::{CommitProof, FileKey, Keystore};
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
fn key_space() -> [RowKey; 4] {
    std::array::from_fn(row_key)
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
fn single(op: Op) -> Change {
    Change { expects: Vec::new(), ops: vec![op] }
}

fn delete(key: usize) -> Change {
    single(Op::Delete { key: row_key(key) })
}

fn made_up() -> Id {
    Id::of(P, &[b"a token or a version the Store never gave"])
}
fn copy_packing(plan: PackingPlan) -> CopyPacking {
    let packing = match plan {
        PackingPlan::Whole => CopyPacking::new(PackCodec::Plain, 0, 0, false),
        PackingPlan::Packed => {
            CopyPacking::new(PackCodec::Zstd, 3, CopyPacking::SMALLEST_PIECE, false)
        }
    };
    packing.expect("each packing of the pilot is one the Store keeps a copy in")
}
fn unit_packing() -> CopyPacking {
    let packing = CopyPacking::new(PackCodec::Zstd, 19, CopyPacking::SMALLEST_PIECE, true);
    packing.expect("the packing of the pilot's unit is one the Store keeps a copy in")
}
fn copy_pairs(plan: PairsPlan) -> Vec<CopyPair> {
    let pair = |packing, place| CopyPair { packing: copy_packing(packing), place };
    let (folder, memory) = (CopyPlace::Folder, CopyPlace::Memory);
    match plan {
        PairsPlan::One(p) => vec![pair(p, folder)],
        PairsPlan::Two(a, b) => vec![pair(a, folder), pair(b, folder)],
        PairsPlan::MemoryWithFolder(a, b) => vec![pair(a, memory), pair(b, folder)],
    }
}
fn pairs_of(kept: &LargeKept) -> Vec<CopyPair> {
    kept.copies.iter().map(|copy| copy.pair).collect()
}

/// Keep less than a page so even a one-row read must touch disk on the next access.
const TINY_MEMORY: u64 = 1;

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
                handle.hold_pages_under(Some(TINY_MEMORY));
                Ok((store, handle))
            }
            #[cfg(feature = "lmdb")]
            DiskEngine::Lmdb => Store::open_lmdb_on(Arc::new(StepFiles::new(folder)), key, build),
            #[cfg(not(feature = "lmdb"))]
            DiskEngine::Lmdb => unreachable!("`chosen` gives LMDB only with the feature `lmdb`"),
        }
    }

    /// The journal counts an unflushed whole frame. LMDB requires a committed transaction.
    pub fn lands_from_commit_step(self) -> usize {
        match self {
            DiskEngine::Journal => 4,
            DiskEngine::Lmdb => 5,
        }
    }

    /// LMDB has no page files and must refuse moves.
    pub fn keeps_pages(self) -> bool {
        self == DiskEngine::Journal
    }
}

/// For both engines installing the fresh log switches to the new image.
const SWITCHES_FROM_COMPACTION_STEP: usize = 6;

/// Counters are thread-local so each test includes only its own cases and shrinks.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    pub cases: u64,
    pub transitions: u64,
    pub commits: u64,
    pub refusals: u64,
    pub refused_by: BTreeMap<String, u64>,
    pub reopens: u64,
    pub second_opens: u64,
    pub gaps_told: u64,
    pub resyncs: u64,
    pub crashes: u64,
    /// Step counts use indices 1 through 7. Indistinguishable outcomes count separately.
    pub crash_landed: [u64; 8],
    pub crash_lost: [u64; 8],
    /// A refused or short operation must disarm its stop.
    pub armed_not_reached: u64,
    pub crash_alike: u64,
    pub proofs: u64,
    pub no_proof_at_crash: u64,
    pub witnessed: u64,
    pub foreign_refused: u64,
    pub uses_by_row: u64,
    pub scrubs: u64,
    pub scrub_files_removed: u64,
    pub compactions: u64,
    /// `compact_when_larger` that found the log not larger than its limit.
    pub compactions_skipped: u64,
    pub compaction_crashes: u64,
    pub compaction_switched: [u64; 8],
    pub compaction_kept: [u64; 8],
    pub compaction_alike: u64,
    pub scans: u64,
    pub kind_changes: u64,
    pub shown_changes: u64,
    pub move_calls: u64,
    pub moves: u64,
    pub move_crashes: u64,
    pub move_switched: [u64; 8],
    pub move_kept: [u64; 8],
    pub move_alike: u64,
    pub text_move_calls: u64,
    pub text_moves: u64,
    pub text_move_crashes: u64,
    pub text_switched: [u64; 8],
    pub text_kept: [u64; 8],
    pub text_alike: u64,
    pub unit_wakes: u64,
    pub unit_pieces_woken: u64,
    pub folders_looked_through: u64,
    pub erases: u64,
    pub erase_commit_crashes: u64,
    pub erase_compaction_crashes: u64,
    pub one_list_checks: u64,
    /// Keep the first failure separate from subsequent shrinking attempts.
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
fn count_refusal(r: &Refusal) {
    count(|t| {
        t.refusals += 1;
        *t.refused_by.entry(r.word.to_string()).or_insert(0) += 1;
    });
}

/// ST-8 / T8 applies every acknowledged page to the last resync, including unknown kinds.
type CopyRows = BTreeMap<RowKey, (Name, Place, Moment)>;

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
        .map(|(k, row)| (k, (row.kind, row.place, row.stamp.when)))
        .collect()
}

/// ST-7 promises key order. Collecting the Store rows in a map would hide duplicates and reordering.
fn check_rows<'a>(
    mut store: impl Iterator<Item = (RowKey, Row)>,
    mut model: impl Iterator<Item = (&'a RowKey, &'a Row)>,
) -> Result<(), String> {
    loop {
        match (store.next(), model.next()) {
            (None, None) => return Ok(()),
            (Some((k, r)), Some((key, row))) if &k == key && &r == row => {}
            (got, want) => return Err(format!("Store {got:?}, model {want:?}")),
        }
    }
}

/// Also test the trait's default scan_range against the same reference rows.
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

type Readable = BTreeMap<Vec<u8>, Vec<FeedItem>>;

#[derive(Clone, Copy)]
enum Cut<'a> {
    Commit(&'a Readable),
    Move(Material),
}

#[derive(Clone, Copy)]
enum Material {
    Blob,
    Text,
}

enum TextTarget<'a> {
    Single(Option<CopyPacking>),
    Copies(&'a [CopyPacking]),
}

enum Sweep {
    OpenOrScrub,
    Erase,
}

pub struct Pilot {
    folder: tempfile::TempDir,
    key: Arc<FileKey>,
    engine: DiskEngine,
    open: Option<Session>,
    model: Model,
    real_of: BTreeMap<Token, Id>,
    token_of: BTreeMap<Id, Token>,
    taken: Vec<Marker>,
    /// ST-5 keeps the model from the same moment. The flag marks an earlier Store open.
    pub(crate) held: Vec<(Snapshot, Model, bool)>,
    seen: BTreeMap<Vec<u8>, u64>,
    copies: BTreeMap<Vec<u8>, CopyRows>,
    /// Each step advances time by one, including refusals.
    clock: u64,
    /// A proof of identical rows witnessed by another keystore must fail.
    other: Session,
    swept: bool,
}

fn store_name() -> Id {
    Id::of(P, &[b"the pilot's store"])
}

/// A foreign proof that claims every body.
struct Believed;

impl CommitProof for Believed {
    fn holds_body(&self, _: &Id) -> bool {
        true
    }
}

/// Each open gets a fresh witness key. The verifier lives only as long as its writer.
struct Session {
    store: Store,
    write: WriteHandle,
    keys: Keystore,
}

impl Session {
    fn new((store, mut write): (Store, WriteHandle)) -> Result<Self, String> {
        let mut keys = Keystore::in_memory();
        let key = keys.commit_witness_key(store_name()).map_err(|r| format!("no witness key: {r}"))?;
        write.take_witness_key(key);
        Ok(Self { store, write, keys })
    }
}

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
        let mut pilot = Pilot {
            open: Some(Session::new(open)?),
            other: Session::new(Store::open_in_memory())?,
            folder,
            key,
            engine,
            model: Model { broken: plan.broken, ..Model::default() },
            real_of: BTreeMap::new(),
            token_of: BTreeMap::new(),
            taken: Vec::new(),
            held: Vec::new(),
            seen: BTreeMap::new(),
            copies: BTreeMap::new(),
            clock: 0,
            swept: false,
        };
        pilot.check()?;
        // Leave the third kind unknown and the second reader without a cursor.
        pilot.call(&Call::SetKinds { known: 0b011 })?;
        pilot.call(&Call::Resync { reader: 0, from: Source::Fresh })?;
        pilot.check()?;
        Ok(pilot)
    }

    fn session(&self) -> &Session {
        self.open.as_ref().expect("the pilot holds an open store between calls")
    }

    fn store(&self) -> &Store {
        &self.session().store
    }

    fn handle(&mut self) -> &mut WriteHandle {
        &mut self.open.as_mut().expect("the pilot holds an open store between calls").write
    }

    fn log_bytes(&self) -> u64 {
        self.session().write.log_bytes()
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

    pub fn step(&mut self, call: &Call) -> Result<(), String> {
        self.clock += 1;
        count(|t| t.transitions += 1);
        self.call(call).map_err(|e| format!("call {} ({call:?}): {e}", self.clock))?;
        self.check().map_err(|e| format!("after call {} ({call:?}): {e}", self.clock))
    }

    fn call(&mut self, call: &Call) -> Result<(), String> {
        match call {
            Call::Apply(plan) | Call::ApplyProved(plan) => {
                let change = self.resolve(plan);
                self.apply_with(change, matches!(call, Call::ApplyProved(_))).map(drop)
            }
            Call::CrashApply { change, step, proved } => {
                let change = self.resolve(change);
                self.crash_apply(change, *step, *proved)
            }
            Call::CrashSetKinds { known, step } => {
                let kinds = kinds_of(*known);
                let table = table_of_kinds(&kinds);
                self.crash_metadata(*step, "set_kinds", self.model.set_kinds(kinds),
                    |w| w.set_kinds(&table), |c, m| c.seq == m.seq)
            }
            Call::CrashPrune { prune, step } => {
                let now = self.clock + prune.later;
                self.crash_metadata(*step, "prune_feed", self.model.prune(now, prune.retention),
                    |w| w.prune_feed(Moment(now), prune.retention), |through, m| *through == m.pruned_through)
            }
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
                self.apply(single(op)).map(drop)
            }
            Call::Acknowledge { reader: r, to } => {
                let op = self.acknowledge_op(*r, *to);
                self.apply(single(op)).map(drop)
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
                // Replaced versions can survive in old pages even with an empty log.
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
            Call::MoveLarge { blob, pairs } => self.move_large(*blob, &copy_pairs(*pairs), None),
            Call::CrashMoveLarge { blob, pairs, step } => {
                self.move_large(*blob, &copy_pairs(*pairs), Some(*step))
            }
            Call::Erase { key } => {
                self.apply(delete(*key))?;
                self.erase_compaction()
            }
            Call::CrashErase { key, in_compaction: true, step } => {
                self.apply(delete(*key))?;
                self.stop_erase_compaction(*step)
            }
            Call::CrashErase { key, in_compaction: false, step } => {
                count(|t| t.erase_commit_crashes += 1);
                self.crash_apply(delete(*key), *step, false)
            }
            Call::MoveText { key, packing } => {
                self.move_texts(&[row_key(*key)], TextTarget::Single(packing.map(copy_packing)), None)
            }
            Call::CrashMoveText { key, packing, step } => {
                self.move_texts(&[row_key(*key)], TextTarget::Single(packing.map(copy_packing)), Some(*step))
            }
            Call::MoveTextTwo { key, first, second, step } => {
                let packings = [copy_packing(*first), copy_packing(*second)];
                self.move_texts(&[row_key(*key)], TextTarget::Copies(&packings), *step)
            }
            Call::ReadDamagedCopy { key, step } => self.read_damaged_copy(*key, *step),
            Call::PackUnit { step } => self.move_texts(&key_space(), TextTarget::Copies(&[unit_packing()]), *step),
            Call::WakeUnit { key, step } => self.wake_unit(*key, *step),
        }
    }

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

    /// The feed available to each reader before the next acknowledgment.
    fn readable(&self) -> Result<Readable, String> {
        let mut pages = Readable::new();
        for reader in readers() {
            if let Some(items) = self.checked_page(&self.model, &reader)? {
                pages.insert(reader, items);
            }
        }
        Ok(pages)
    }

    fn adopt(&mut self, next: Model, readable: &Readable) {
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

    /// Returns whether the change committed.
    fn apply_with(&mut self, change: Change, proved: bool) -> Result<bool, String> {
        let readable = self.readable()?;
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
                count_refusal(&r);
                Ok(false)
            }
            (Err(words), Err(r)) => Err(format!("the Store refused with {r}, the model with one of {words:?}")),
            (Ok(_), Err(r)) => Err(format!("the Store refused ({r}) a change the model applies: {change:?}")),
            (Err(words), Ok((c, _))) => Err(format!("the Store committed {} a change the model refuses with {words:?}: {change:?}", c.seq)),
        }
    }

    /// Store-15 checks every listed body, an unlisted body, and two foreign proofs.
    fn check_witness(&mut self, proof: &core_store::ProofOfCommit, change: &Change, bodies: &BTreeSet<Id>) -> Result<(), String> {
        let seq = proof.seq();
        let keys = &self.open.as_ref().expect("the pilot holds an open store between calls").keys;
        for digest in bodies {
            let w = keys.verify_commit(proof, digest)
                .map_err(|r| format!("SE-7: the witness of commit {seq} is refused: {r}"))?;
            if (w.store, w.seq) != (store_name(), seq) {
                return Err(format!("SE-7: the witness names {w:?}"));
            }
        }
        let refused = |proof: &dyn CommitProof, digest: &Id, word: Name, what: &str| {
            match keys.verify_commit(proof, digest) {
                Err(r) if r.word == word => Ok(()),
                other => Err(format!("SE-7: {what}: {other:?}")),
            }
        };
        use core_secret::words::{NOT_COMMITTED, WITNESS_INVALID, WITNESS_MISSING};
        refused(proof, &made_up(), NOT_COMMITTED, "a body the commit did not put")?;
        if let Some(digest) = bodies.first() {
            refused(&Believed, digest, WITNESS_MISSING, "a type outside the Store")?;
            let ops = change.ops.iter().filter(|o| matches!(o, Op::Put { .. })).cloned().collect();
            let foreign = self.other.write.apply_proved(Change { expects: Vec::new(), ops })
                .map_err(|r| format!("the other store: {r}"))?;
            refused(&foreign, digest, WITNESS_INVALID, "a proof of another store with the same rows")?;
            count(|t| t.foreign_refused += 1);
        }
        count(|t| t.witnessed += 1);
        Ok(())
    }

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
        self.open = Some(Session::new(opened)?);
        self.model.at_open();
        self.swept = true;
        self.check_one_list_and_copies("after open")?;
        for (_, _, earlier) in &mut self.held {
            *earlier = true;
        }
        // An open removes page files its head no longer names: a snapshot from a closed or crashed
        // open either still reads its whole moment or ends `store.moment_gone`.
        self.held_let_go(true)
    }

    fn arm_commit(&mut self, step: usize) -> Result<(), String> {
        self.handle().stop_after_step(step).then_some(())
            .ok_or_else(|| format!("the Store has no commit step {step}"))
    }

    fn arm_compaction(&mut self, step: Option<usize>) -> Result<(), String> {
        if let Some(s) = step && !self.handle().stop_after_compaction_step(s) {
            return Err(format!("the Store has no compaction step {s}"));
        }
        Ok(())
    }

    /// ST-2 permits either complete image. Comparing both also identifies cuts where
    /// the call made no observable change. Bind tokens only from the accepted image.
    fn settle(&mut self, mut after: Model, step: usize, cut: Cut<'_>) -> Result<(), String> {
        self.reopen(false)?;
        after.at_open();
        let (landed, alike, binds) = match (self.differences(&after), self.differences(&self.model)) {
            (Ok(binds), before) => (true, before.is_ok(), binds),
            (Err(_), Ok(binds)) => (false, false, binds),
            (Err(not_after), Err(not_before)) => {
                let what = match cut {
                    Cut::Commit(_) => {
                        let name = CommitStep::ALL[step - 1].name();
                        format!("ST-2: after a crash after step {step} ({name}) the Store holds neither the model before the change")
                    }
                    Cut::Move(_) => {
                        let name = CompactionStep::ALL[step - 1].name();
                        let of = if matches!(cut, Cut::Move(Material::Text)) { " of a text" } else { "" };
                        format!("after a move{of} cut at step {step} ({name}) the Store holds neither the model before the move")
                    }
                };
                return Err(format!("{what} ({not_before}) nor after it ({not_after})"));
            }
        };
        count(|t| {
            let (new, old, same) = match cut {
                Cut::Commit(_) => (&mut t.crash_landed, &mut t.crash_lost, &mut t.crash_alike),
                Cut::Move(Material::Blob) => (&mut t.move_switched, &mut t.move_kept, &mut t.move_alike),
                Cut::Move(Material::Text) => (&mut t.text_switched, &mut t.text_kept, &mut t.text_alike),
            };
            if alike {
                *same += 1;
            } else if landed {
                new[step] += 1;
            } else {
                old[step] += 1;
            }
        });
        self.bind(binds);
        if landed {
            match cut {
                Cut::Commit(readable) => self.adopt(after, readable),
                Cut::Move(_) => self.model = after,
            }
        }
        Ok(())
    }

    fn dead_takes_nothing(&mut self) -> Result<(), String> {
        let row = Row::new(kind(0), place(0), self.stamp(), body(9));
        let late = single(Op::Put { key: row_key(0), row });
        match self.handle().apply(late) {
            Err(r) if r.word == words::STOPPED => Ok(()),
            other => Err(format!("ST-2: a store stopped at a crash point answered {other:?} to the next change")),
        }
    }

    fn crash_apply(&mut self, change: Change, step: usize, proved: bool) -> Result<(), String> {
        let readable = self.readable()?;
        let expected = self.model_apply(&change);
        self.arm_commit(step)?;
        let got = if proved { self.handle().apply_proved(change).map(|p| p.committed()) } else { self.handle().apply(change) };
        match (expected, got) {
            (Err(words), Err(r)) if words.contains(&r.word) => {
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
                self.settle(after, step, Cut::Commit(&readable))
            }
            (Ok(_), other) => Err(format!("ST-2: a change with the crash point after step {step} answered {other:?}, not {}", words::STOPPED)),
        }
    }

    /// Neither updating the kind table nor pruning frees blobs. A no-op reaches no
    /// stop, and even an effective change must finish before step seven.
    fn crash_metadata<T: std::fmt::Debug>(
        &mut self, step: usize, name: &str, after: Model,
        write: impl FnOnce(&mut WriteHandle) -> Result<T, Refusal>,
        correct: fn(&T, &Model) -> bool,
    ) -> Result<(), String> {
        let previous = self.model.kinds.clone();
        let kinds = previous != after.kinds;
        let changed = kinds || self.model.pruned_through != after.pruned_through;
        self.arm_commit(step)?;
        let got = write(self.handle());
        let stops = changed && step < 7;
        match &got {
            Ok(result) if !stops && correct(result, &after) => {
                count(|t| t.armed_not_reached += 1);
                self.model = after;
            }
            Err(r) if stops && r.word == words::STOPPED => {
                count(|t| t.crashes += 1);
                self.check_one_list_and_copies(if kinds { "at set_kinds stop" } else { "at prune stop" })?;
                self.dead_takes_nothing()?;
                self.settle(after, step, Cut::Commit(&Readable::new()))?;
            }
            _ => return Err(format!("ST-2: {name} with the crash point after step {step} answered {got:?}")),
        }
        if previous != self.model.kinds {
            count(|t| t.shown_changes += 1);
        }
        Ok(())
    }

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
        self.held_let_go(true)?;
        self.no_leftovers()
    }

    /// ST-2 preserves the moment on either side of a compaction switch.
    fn crash_compact(&mut self, step: usize, when_larger: Option<u64>) -> Result<(), String> {
        let log_before = self.log_bytes();
        let compacts = when_larger.is_none_or(|limit| log_before > limit);
        self.arm_compaction(Some(step))?;
        let got = match when_larger {
            Some(limit) => self.handle().compact_when_larger(limit).map(|c| c.is_some()),
            None => self.handle().compact().map(|_| true),
        };
        match got {
            Ok(false) if !compacts => {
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

    fn unpack(&self) -> Result<Unpacked, String> {
        unpack(&FolderFiles::new(self.folder.path()), &self.key)
            .map_err(|r| format!("the folder does not unpack: {r}"))
    }

    fn no_leftovers(&self) -> Result<(), String> {
        let list = || -> std::io::Result<Vec<String>> {
            std::fs::read_dir(self.folder.path())?
                .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned())).collect()
        };
        let names = list().map_err(|e| format!("the store's folder cannot be listed: {e}"))?;
        let images = names.iter().filter(|n| n.starts_with("oneiron.image.")).count();
        if images > 1 || names.iter().any(|n| n.ends_with(".tmp")) {
            return Err(format!("files left over beside the store: {names:?}"));
        }
        Ok(())
    }

    /// Inspect every copy. An unopened piece could hide stale bytes, and only an
    /// erase may leave an unused file still protected by active staging.
    fn check_sweep(&self, sweep: Sweep) -> Result<(), String> {
        count(|t| t.folders_looked_through += 1);
        let folder = self.unpack()?;
        if folder.unopened > 0 {
            let when = if matches!(sweep, Sweep::Erase) { " after erase" } else { "" };
            return Err(format!("{} pieces of the folder do not open with its key{when}", folder.unopened));
        }
        if matches!(sweep, Sweep::Erase) && !folder.unlisted.is_empty() {
            return Err(format!("files of pages no head names are left after erase: {:?}", folder.unlisted));
        }
        for i in 0..2 {
            let bytes = blob_bytes(i);
            let hash = BlobHash::of(bytes);
            if !folder.holds(bytes) {
                continue;
            }
            match sweep {
                Sweep::OpenOrScrub if !self.model.blob_uses.contains_key(&hash) => {
                    return Err(format!("blob {i}: no row uses it, and a file of the folder holds its bytes"));
                }
                Sweep::Erase if !self.model.blob_files.contains(&hash) => {
                    return Err(format!(
                        "S2: blob {i} has no use and no active staging after erase, yet a file of the folder holds its bytes"
                    ));
                }
                _ => {}
            }
        }
        self.no_leftovers()
    }

    fn move_refused(&self, refusal: &Refusal, step: Option<usize>) -> Result<(), String> {
        if step.is_some() {
            count(|t| t.armed_not_reached += 1);
        } else {
            count_refusal(refusal);
        }
        Ok(())
    }

    fn stopped_move(&mut self, after: Model, step: usize, material: Material, when: &str) -> Result<(), String> {
        count(|t| match material {
            Material::Blob => t.move_crashes += 1,
            Material::Text => t.text_move_crashes += 1,
        });
        self.check_one_list_and_copies(when)?;
        self.dead_takes_nothing()?;
        self.settle(after, step, Cut::Move(material))?;
        let folder = self.unpack()?;
        if !folder.unlisted.is_empty() {
            let name = CompactionStep::ALL[step - 1].name();
            let left = &folder.unlisted;
            return Err(format!("after a move cut at step {step} ({name}) and an open, files no head names are left: {left:?}"));
        }
        self.no_leftovers()
    }

    fn move_large(&mut self, blob: usize, pairs: &[CopyPair], step: Option<usize>) -> Result<(), String> {
        count(|t| t.move_calls += 1);
        let hash = BlobHash::of(blob_bytes(blob));
        let expected = self.model.move_large(&hash, pairs, self.engine.keeps_pages());
        self.arm_compaction(step)?;
        let at = Moment(self.clock);
        let got = self.handle().move_large(&hash, pairs, at);
        match (expected, got, step) {
            (Ok(next), Ok(_), None) => {
                count(|t| t.moves += 1);
                self.model = next;
                self.held_let_go(true)
            }
            (Err(words), Err(r), _) if words.contains(&r.word) => self.move_refused(&r, step),
            (Ok(after), Err(r), Some(s)) if r.word == words::STOPPED => {
                self.stopped_move(after, s, Material::Blob, "at move stop")
            }
            (expected, got, None) => {
                let expected = expected.map(|_| "moved");
                Err(format!("move_large of blob {blob} to {pairs:?} answered {got:?}, the model {expected:?}"))
            }
            (expected, got, Some(s)) => {
                let expected = expected.map(|_| "moved");
                let call = format!("a move of blob {blob} to {pairs:?} stopped after step {s}");
                Err(format!("{call} answered {got:?}, not {}: the model {expected:?}", words::STOPPED))
            }
        }
    }

    fn move_texts(&mut self, keys: &[RowKey], target: TextTarget<'_>, step: Option<usize>) -> Result<(), String> {
        count(|t| t.text_move_calls += 1);
        let packings = match &target {
            TextTarget::Single(packing) => packing.as_slice(),
            TextTarget::Copies(copies) => *copies,
        };
        let expected = self.model.move_texts_to(keys, packings, self.engine.keeps_pages());
        self.arm_compaction(step)?;
        let at = Moment(self.clock);
        let (call, got, when) = match target {
            TextTarget::Single(packing) => ("move_texts", self.handle().move_texts(keys, packing, at), "at text move stop"),
            TextTarget::Copies(copies) => (
                "move_texts_to", self.handle().move_texts_to(keys, copies, at), "at the stop of a move into copies",
            ),
        };
        match (expected, got, step) {
            (Err(words), Err(r), _) if words.contains(&r.word) => self.move_refused(&r, step),
            (Ok(after), Ok(moved), step) => {
                let unit = packings.first().is_some_and(|packing| packing.one_unit());
                let differs = |key: &&RowKey| after.texts.get(*key) != self.model.texts.get(*key);
                let changed = keys.iter().filter(differs).count() as u64;
                let members = keys.iter().filter(|key| after.texts.contains_key(*key)).count() as u64;
                // Repacking a unit moves every member, even when only one changed.
                let correct = if unit {
                    moved.moved == members || (changed == 0 && moved.moved == 0)
                } else {
                    moved.moved == changed
                };
                if !correct {
                    return Err(format!("{call} moved {} bodies; in the model {changed} change, of {members}", moved.moved));
                }
                if step.is_some() {
                    if moved.moved > 0 {
                        return Err(format!("{call} moved {} bodies past its stop", moved.moved));
                    }
                    count(|t| t.armed_not_reached += 1);
                }
                count(|t| t.text_moves += moved.moved);
                self.model = after;
                if unit {
                    self.the_unit_is_one_file(keys)?;
                }
                self.held_let_go(true)
            }
            (Ok(after), Err(r), Some(step)) if r.word == words::STOPPED => {
                self.stopped_move(after, step, Material::Text, when)
            }
            (expected, got, _) => {
                let expected = expected.map(|_| "moved");
                Err(format!("{call} answered {got:?}, the model {expected:?}"))
            }
        }
    }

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

    /// A damaged first copy must yield to the next, remain listed and be repaired by the mover.
    fn read_damaged_copy(&mut self, key: usize, step: Option<usize>) -> Result<(), String> {
        let key = row_key(key);
        let kept = self.store().text_kept(&key);
        let Some(kept) = kept.filter(|kept| kept.files.len() >= 2) else {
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
        let at = Moment(self.clock);
        self.arm_compaction(step)?;
        count(|t| t.text_move_calls += 1);
        let mut written = self.handle().move_texts_to(std::slice::from_ref(&key), &packings, at);
        if step.is_some() && written.as_ref().is_err_and(|r| r.word == words::STOPPED) {
            count(|t| t.text_move_crashes += 1);
            self.check_one_list_and_copies("at the stop of a copy written again")?;
            self.reopen(false)?;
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
        let folder = self.unpack()?;
        if folder.unopened != 0 {
            let unopened = folder.unopened;
            let again = "after a copy was written again";
            return Err(format!("{again} {unopened} pieces of the folder do not open"));
        }
        self.held_let_go(true)
    }

    /// Keep a whole unit in memory for this call only. A wake reads without writing,
    /// so an armed stop must remain unreached.
    fn wake_unit(&mut self, key: usize, step: Option<usize>) -> Result<(), String> {
        let key = row_key(key);
        self.arm_compaction(step)?;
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
                Ok(())
            }
        }
    }

    fn the_unit_wakes(&self, key: &RowKey) -> Result<(), String> {
        let store = self.store();
        store.reads_at(Moment(self.clock));
        if store.snapshot().get(key).as_ref() != self.model.rows.get(key) {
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
                    && store.snapshot().get(&other).as_ref() != self.model.rows.get(&other)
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

    /// Objective 52 requires identical memory and disk lists, with every named file present.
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

    fn erase_compaction(&mut self) -> Result<(), String> {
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
        self.check_sweep(Sweep::Erase)?;
        count(|t| t.erases += 1);
        Ok(())
    }

    fn stop_erase_compaction(&mut self, step: usize) -> Result<(), String> {
        self.check_one_list_and_copies("after erase delete")?;
        let log_before = self.log_bytes();
        self.arm_compaction(Some(step))?;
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
        let log_after = self.log_bytes();
        let name = CompactionStep::ALL[step - 1].name();
        if log_before != 0 && (log_after == 0) != (step >= SWITCHES_FROM_COMPACTION_STEP) {
            return Err(format!(
                "an erase compaction cut at step {step} ({name}): the switch is step 6, but log is {log_after} bytes (was {log_before})"
            ));
        }
        let folder = self.unpack()?;
        if !folder.unlisted.is_empty() {
            return Err(format!(
                "after an erase compaction cut at step {step} ({name}) and an open, unlisted files remain: {:?}",
                folder.unlisted
            ));
        }
        self.no_leftovers()
    }

    fn scan_range(&mut self, t: &Name, from: &[u8], to: Option<&[u8]>, limit: usize, view: ScanView) -> Result<(), String> {
        count(|t| t.scans += 1);
        let (snapshot, model, mode) = match view {
            ScanView::Raw => (self.store().snapshot(), &self.model, SnapshotMode::Raw),
            ScanView::Held(i) if !self.held.is_empty() => {
                let (snapshot, model, _) = &self.held[i % self.held.len()];
                (snapshot.clone(), model, snapshot.mode())
            }
            ScanView::Shown | ScanView::Held(_) => (self.store().shown(), &self.model, SnapshotMode::Shown),
        };
        let want = model.scan(mode, t, from, to, limit);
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
                let after = self.model.cursors[reader].through;
                Self::page_holds(&page.items, page.through, all, after, last, limit)?;
                page
            }
            (got, expected) => return Err(format!("ST-8: read_feed answered {got:?}, the model {expected:?}")),
        };
        if then_acknowledge {
            let ack = Op::Acknowledge { reader: reader.to_vec(), through: page.through, at: Moment(self.clock) };
            if !self.apply(single(ack))? {
                return Err(format!("ST-8: acknowledging the page just read (through {}) was refused", page.through));
            }
        }
        Ok(())
    }

    /// ST-8 pages end on a whole commit, including changes of unknown kinds.
    fn page_holds(
        items: &[FeedItem], through: u64, all: &[FeedItem], after: u64, last: u64, limit: usize,
    ) -> Result<(), String> {
        if through < after || through > last {
            return Err(format!("ST-8: a page ends at commit {through}, outside the cursor {after} and the last commit {last}"));
        }
        let want = &all[..all.partition_point(|i| i.entry.seq <= through)];
        if items != want {
            let labels = |items: &[FeedItem]| items.iter().map(|i| entry_label(&i.entry)).collect::<Vec<_>>();
            return Err(format!("ST-8: a page through {through} holds {:?}, the model {:?}", labels(items), labels(want)));
        }
        if !all.is_empty() && items.is_empty() {
            return Err("ST-8: a page is empty while there are entries to read".into());
        }
        let final_commit = want.last().map(|item| item.entry.seq);
        if let Some(end) = final_commit {
            let before_final = items.partition_point(|i| i.entry.seq < end);
            if before_final >= limit.max(1) {
                return Err(format!("ST-8: a page of limit {limit} runs past a commit's end where it was full"));
            }
        }
        if through < last && (items.len() < limit.max(1) || final_commit != Some(through)) {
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
        if self.apply(single(op))? {
            count(|t| t.resyncs += 1);
            let source = source.ok_or("ST-8: a resync to a commit that does not exist was taken")?;
            self.copies.insert(reader.to_vec(), rows_of(&source));
        }
        Ok(())
    }

    fn bind(&mut self, binds: Vec<(Token, Id)>) {
        for (t, id) in binds {
            self.real_of.insert(t, id);
            self.token_of.insert(id, t);
        }
    }

    fn check(&mut self) -> Result<(), String> {
        self.check_one_list_and_copies("after call")?;
        let binds = self.differences(&self.model)?;
        self.bind(binds);
        if std::mem::take(&mut self.swept) {
            self.check_sweep(Sweep::OpenOrScrub)?;
        }
        self.held_moments_hold()?;
        self.cursors_only_move_forward()?;
        self.reader_copies_hold()
    }

    /// How the open Store differs from `m`, or the tokens it gave for markers `m` names first.
    fn differences(&self, m: &Model) -> Result<Vec<(Token, Id)>, String> {
        self.compare_rows(m)?;
        let markers: Vec<_> = (0..2).flat_map(|w| self.store().markers(&work(w))).collect();
        let binds = self.marker_tokens(&markers, m, true)?;
        self.compare_feed(m)?;
        self.compare_blobs(m)?;
        Ok(binds)
    }

    fn compare_rows(&self, m: &Model) -> Result<(), String> {
        let store = self.store();
        let raw = store.snapshot();
        let shown = store.shown();
        if raw.seq() != m.seq {
            return Err(format!("the Store is at commit {}, the model at {}", raw.seq(), m.seq));
        }
        check_rows(raw.raw_rows(), m.rows.iter()).map_err(|e| format!("ST-2/ST-7 rows: {e}"))?;
        for k in key_space() {
            let packings = |kept: core_store::TextKept| -> Vec<CopyPacking> {
                kept.copies.iter().map(|copy| copy.pair.packing).collect()
            };
            let kept = store.text_kept(&k).map(packings);
            let want = m.rows.get(&k).map(|_| m.texts.get(&k).cloned().unwrap_or_default());
            if kept != want {
                return Err(format!("the body of {k:?} is kept as {kept:?}, the model {want:?}"));
            }
            if raw.get(&k).as_ref() != m.rows.get(&k) {
                return Err(format!("the raw view's get of {k:?} differs"));
            }
            if shown.get(&k).as_ref() != m.row(SnapshotMode::Shown, &k) {
                return Err(format!("ST-7: the shown view's get of {k:?} differs"));
            }
        }
        for t in [table(0), table(1)] {
            for (view, mode) in [(&raw, SnapshotMode::Raw), (&shown, SnapshotMode::Shown)] {
                let expected = m.scan(mode, &t, b"", None, usize::MAX);
                if view.scan(&t, b"") != expected {
                    return Err(format!("ST-7: a scan of {t} in mode {:?} differs", view.mode()));
                }
            }
        }
        let unknown = raw.raw_rows().filter(|(_, r)| !raw.is_known(&r.kind));
        let expected = m.rows.iter().filter(|(_, r)| !m.knows(&r.kind));
        check_rows(unknown, expected).map_err(|e| format!("ST-7: the rows of unknown kinds differ: {e}"))?;
        for k in (0..3).map(kind) {
            if store.kind(&k).is_some() != m.knows(&k) || raw.is_known(&k) != m.knows(&k) {
                return Err(format!("ST-7: the Store and the model disagree whether {k} is known"));
            }
        }
        Ok(())
    }

    fn compare_feed(&self, m: &Model) -> Result<(), String> {
        let store = self.store();
        let feed = store.feed_since(0);
        let want = m.feed.iter().map(|i| &i.entry);
        if !feed.iter().eq(want.clone()) {
            let feed: Vec<_> = feed.iter().map(entry_label).collect();
            let want: Vec<_> = want.map(entry_label).collect();
            return Err(format!("ST-2/ST-8: the feed kept is {feed:?}, the model's {want:?}"));
        }
        if store.feed_pruned_through() != m.pruned_through {
            return Err(format!("ST-8: the feed is pruned through {}, the model's through {}", store.feed_pruned_through(), m.pruned_through));
        }
        for r in readers() {
            if store.cursor(&r) != m.cursors.get(&r).copied() {
                return Err(format!("ST-8: the cursor of {} is {:?}, the model's {:?}", label(&r), store.cursor(&r), m.cursors.get(&r)));
            }
            self.checked_page(m, &r)?;
        }
        Ok(())
    }

    fn checked_page(&self, m: &Model, reader: &[u8]) -> Result<Option<Vec<FeedItem>>, String> {
        let page = self.store().read_feed(reader, usize::MAX);
        let real = page.as_ref().map(|p| (p.items.as_slice(), p.through)).map_err(|e| e.word.clone());
        let want = m.read_all(reader);
        if real != want {
            return Err(format!("ST-8: what {} may read next is {real:?}, the model's {want:?}", label(reader)));
        }
        // Only a matching model refusal (a gap or an absent cursor) can omit a page.
        Ok(page.ok().map(|p| p.items))
    }

    fn compare_blobs(&self, m: &Model) -> Result<(), String> {
        let store = self.store();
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
            let as_staged = m.blob_files.contains(&h) && !m.moved.contains_key(&h);
            let file = self.folder.path().join("blobs").join(h.to_hex()).exists();
            if file != as_staged {
                let why = format!("its file as staged is there: {file}; in the model: {as_staged}");
                return Err(format!("blob {i}: {why}"));
            }
            if self.engine.keeps_pages() {
                let kept = store.large_kept(&h).map(|k| pairs_of(&k));
                let as_moved = || m.moved.get(&h).cloned().unwrap_or(vec![CopyPair::AS_STAGED]);
                let want = (uses > 0).then(as_moved);
                if kept != want {
                    return Err(format!("blob {i} is kept as {kept:?}, the model {want:?}"));
                }
            }
        }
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
        Ok(())
    }

    /// ST-3 forbids reusing a token even for a rewrite of the same marker.
    fn marker_tokens(&self, real: &[Marker], m: &Model, may_bind: bool) -> Result<Vec<(Token, Id)>, String> {
        let actual = real.iter().map(|marker| (&marker.work, marker.key.as_slice()));
        let expected = m.markers.keys().map(|(work, key)| (work, key.as_slice()));
        if !actual.clone().eq(expected.clone()) {
            let labels = |(work, key): (&Name, &[u8])| format!("{work}/{}", label(key));
            let actual: Vec<_> = actual.map(labels).collect();
            let expected: Vec<_> = expected.map(labels).collect();
            return Err(format!("ST-3: the markers are {actual:?}, the model's {expected:?}"));
        }
        let mut binds = Vec::new();
        for (marker, t) in real.iter().zip(m.markers.values()) {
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

    /// Only a scrub or erase may retire current snapshots. A reopen or merge may retire old ones.
    fn held_let_go(&mut self, only_earlier: bool) -> Result<(), String> {
        let mut still = Vec::new();
        for (s, m, earlier) in std::mem::take(&mut self.held) {
            if only_earlier && !earlier {
                still.push((s, m, earlier));
                continue;
            }
            let read = s.raw_rows().count();
            for k in key_space().into_iter().take_while(|_| s.fault().is_none()) {
                let _ = s.get(&k);
            }
            for w in (0..2).take_while(|_| s.fault().is_none()) {
                let _ = s.markers(&work(w));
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

    fn held_moments_hold(&self) -> Result<(), String> {
        for (s, m, _) in &self.held {
            let moment = |why: String| format!("ST-5: the snapshot of commit {} no longer shows its moment: {why}", m.seq);
            let readable = || match s.fault() {
                Some(refusal) => Err(moment(format!("a read of it ended {refusal}"))),
                None => Ok(()),
            };
            readable()?;
            if s.seq() != m.seq {
                return Err(moment(format!("it says commit {}", s.seq())));
            }
            let rows = check_rows(s.raw_rows(), m.rows.iter());
            readable()?;
            rows.map_err(moment)?;
            for k in key_space() {
                let got = s.get(&k);
                readable()?;
                if got.as_ref() != m.row(s.mode(), &k) {
                    return Err(moment(format!("its get of {k:?} differs")));
                }
            }
            for k in (0..3).map(kind) {
                if s.is_known(&k) != m.knows(&k) {
                    return Err(moment(format!("it now says {k} is known: {}", s.is_known(&k))));
                }
            }
            let markers: Vec<Marker> = (0..2).flat_map(|w| s.markers(&work(w))).collect();
            readable()?;
            self.marker_tokens(&markers, m, false).map_err(moment)?;
        }
        Ok(())
    }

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

    /// PF-1 / T8 compares complete reader copies after replay, across every kind.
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
fn entry_label(e: &FeedEntry) -> (u64, String) {
    let suffix = if e.deleted { "-" } else { "+" };
    (e.seq, format!("{}{suffix}", label(&e.key.key)))
}

impl<const LARGE: bool> StateMachineTest for StoreCalls<LARGE> {
    type SystemUnderTest = Pilot;
    type Reference = Self;

    fn init_test(plan: &Plan) -> Pilot {
        count(|t| t.started += 1);
        Pilot::new(*plan).unwrap_or_else(|e| panic!("{e}"))
    }

    fn apply(mut pilot: Pilot, _: &Plan, call: Call) -> Pilot {
        if let Err(e) = pilot.step(&call) {
            // Preserve the original case number through shrinking.
            count(|t| {
                if t.first_failed == 0 {
                    t.first_failed = t.started;
                }
            });
            panic!("{e}");
        }
        pilot
    }

    fn teardown(_: Pilot, _: Plan) {
        count(|t| t.cases += 1);
    }
}
