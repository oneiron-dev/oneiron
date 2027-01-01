//! One clock controller per (vault, world, lead, room). The protected root belongs to the host,
//! never to the lead. Only this process's live intent can authorize a run; the durable
//! history is evidence for recovery and limits, not a work queue.

use core_base::fingerprint::file_hash;
use core_base::{Id, Purpose};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, DirBuilder, File};
use std::io::{Error, ErrorKind, Result, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[path = "native_record.rs"]
mod native_record;
#[allow(unused_imports)]
pub use native_record::{NativeState, NativeStep};

#[derive(Serialize, Deserialize)]
pub(crate) struct Request {
    pub(crate) session: String,
    pub(crate) call: String,
    pub(crate) lead: String,
    pub(crate) carrier: String,
    pub(crate) due_token: String,
    pub(crate) reason: String,
    pub(crate) prior_takes: u64,
    pub(crate) gap_s: u64,
    pub(crate) per_hour: u64,
    pub(crate) busy: bool,
    /// The fence epoch of the claim that asks (F18): the native lease's epoch, promoted into the house claim. `0` is
    /// an unfenced claim, as every claim was before lanes had fences, and it is neither written nor required: an old
    /// journal line and an old profile read as before. A claim whose epoch is below the highest the lane has admitted
    /// is stale and is refused, so a holder that lost its lease can neither take again nor commit over a newer claim.
    #[serde(default, skip_serializing_if = "is_unfenced")]
    pub(crate) epoch: u64,
}

fn is_unfenced(epoch: &u64) -> bool {
    *epoch == 0
}

/// What binds a fork's lane (F18): the anchor kinds of the Kagebunshin ontology. `Room` and `Inbox` are the two
/// lanes the clock had before forks; a lane of either with no slot keeps its old id, directory and journal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClockAnchorKind {
    #[default]
    Room,
    Inbox,
    Thread,
    Attempt,
    Occurrence,
    Call,
    Home,
}

impl ClockAnchorKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Room => "room",
            Self::Inbox => "inbox",
            Self::Thread => "thread",
            Self::Attempt => "attempt",
            Self::Occurrence => "occurrence",
            Self::Call => "call",
            Self::Home => "home",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        Some(match word {
            "room" => Self::Room,
            "inbox" => Self::Inbox,
            "thread" => Self::Thread,
            "attempt" => Self::Attempt,
            "occurrence" => Self::Occurrence,
            "call" => Self::Call,
            "home" => Self::Home,
            _ => return None,
        })
    }
}

/// The key of one execution lane (F18): `LaneKey = (vault, PrincipalId, lane)`, where the lane is an anchor and, for
/// a fork, its slot. Two forks of the same Being in the same room (a thread fork beside a channel fork, a Shadow Clone
/// beside a Wood Clone) differ by anchor or slot, and so hold distinct lane directories, locks, journals and
/// workspaces. `world` is not part of it: the store's path already puts each world apart, and the place stays the
/// anchor's.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ClockLaneKey {
    pub vault: String,
    pub principal: String,
    #[serde(default)]
    pub anchor_kind: ClockAnchorKind,
    pub room_or_lane: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
}

impl ClockLaneKey {
    /// The lane of a principal in a room, as the clock keyed it before forks.
    pub fn room(vault: &str, principal: &str, room: &str) -> Self {
        Self {
            vault: vault.into(),
            principal: principal.into(),
            anchor_kind: ClockAnchorKind::Room,
            room_or_lane: room.into(),
            slot: None,
        }
    }

    /// The same lane narrowed to one fork: its anchor kind and its slot.
    pub fn fork(mut self, anchor_kind: ClockAnchorKind, slot: Option<&str>) -> Self {
        self.anchor_kind = anchor_kind;
        self.slot = slot.map(str::to_owned);
        self
    }

    /// A lane of a room or of the inbox with no slot: it keeps the id it had before forks, so its `first-lane`
    /// binding, its `lane-<hex>` directory and its journal stay where they are.
    pub fn is_legacy(&self) -> bool {
        self.slot.is_none() && matches!(self.anchor_kind, ClockAnchorKind::Room | ClockAnchorKind::Inbox)
    }

    /// The lane's id: the legacy `clock.lane` hash of `[principal, room]` for a legacy lane, else the `clock.fork_lane`
    /// hash of every part of the key, vault and anchor kind included, so no two forks meet.
    pub fn fork_lane_id(&self) -> Id {
        if self.is_legacy() {
            return Id::of(
                Purpose::new("clock.lane"),
                &[self.principal.as_bytes(), self.room_or_lane.as_bytes()],
            );
        }
        Id::of(
            Purpose::new("clock.fork_lane"),
            &[
                self.vault.as_bytes(),
                self.principal.as_bytes(),
                self.anchor_kind.as_str().as_bytes(),
                self.room_or_lane.as_bytes(),
                self.slot.as_deref().unwrap_or("").as_bytes(),
            ],
        )
    }

    /// The name a per-lane file or folder takes beside others of the same room: the room itself for a legacy lane
    /// (as before), else the room and the fork's lane id, which is safe in any path.
    pub fn file_stem(&self) -> String {
        if self.is_legacy() {
            self.room_or_lane.clone()
        } else {
            format!("{}.fork-{}", self.room_or_lane, self.fork_lane_id().to_hex())
        }
    }

    /// What a journal line of a fork lane carries beyond a legacy one: its anchor kind and its slot.
    fn fork_marks(&self) -> Option<(ClockAnchorKind, Option<String>)> {
        (!self.is_legacy()).then(|| (self.anchor_kind, self.slot.clone()))
    }
}

#[derive(Serialize)]
pub(crate) struct Time {
    pub(crate) elapsed_ms: u64,
    pub(crate) wall_ms: u64,
    pub(crate) boot_id: String,
}

/// Whose list a start chose from; `Legacy` is the old command, which has none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Source {
    Definition,
    Profile,
    #[default]
    Legacy,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub(crate) struct StartEntry {
    pub(crate) requested: Option<String>,
    pub(crate) entry: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) default_reason: Option<String>,
    /// A start written before lists had a source reads as `Legacy`, with or without an entry.
    #[serde(default)]
    pub(crate) source: Source,
    /// The bound definition and the version its list was read in, also when that list was empty.
    pub(crate) definition: Option<String>,
    pub(crate) definition_version: Option<u32>,
}

/// An input whose last attempt was refused for capacity: its one take is spent and nothing of it was worked on, so it
/// is still owed a run, from `reset_ms` (wall clock, the provider's own moment) on.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[allow(dead_code)]
pub(crate) struct Held {
    pub(crate) session: String,
    pub(crate) call: String,
    pub(crate) takes: u64,
    pub(crate) receipt: String,
    pub(crate) reason: String,
    #[serde(flatten)]
    pub(crate) choice: StartEntry,
    #[serde(default)]
    pub(crate) due_token: String,
    #[serde(default)]
    pub(crate) reset_ms: u64,
}

/// An inbox batch whose last attempt was refused for capacity or stopped before release:
/// its vault take is already spent under `vault_owner`, so it is still owed one run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct InboxHeld {
    pub(crate) held: Held,
    pub(crate) cursor: Value,
    pub(crate) reset_ms: Option<u64>,
    pub(crate) vault_owner: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Decision {
    Admit,
    Busy,
    Gap,
    Cap,
}

#[derive(Debug, Serialize, Deserialize)]
struct Journal {
    vault: String,
    world: String,
    events: Vec<Value>,
    checksum: [u8; 32],
}

#[derive(Debug, PartialEq)]
enum Phase {
    Ready,
    Taking,
    Won,
    Started,
    Interrupted,
    Failed,
}

#[derive(Debug)]
pub(crate) struct Store {
    pub(super) dir: PathBuf,
    lock: Arc<Slot>,
    journal: Journal,
    phase: Phase,
    room: Option<String>,
    /// The anchor kind and slot of a fork lane, stamped on each of its lines; `None` for a legacy lane.
    fork: Option<(ClockAnchorKind, Option<String>)>,
}

/// The lock on a store's folder, held by the store and by the guard of its turn. The system keeps it while any copy of
/// the descriptor is open, and a child has a copy of each from its fork to its exec: the last holder in this process
/// therefore unlocks it, and does not only close it. A killed controller unlocks nothing, so the copy that its guard's
/// child owns still holds it.
#[derive(Debug)]
pub(crate) struct Slot(File);

impl AsFd for Slot {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

fn invalid() -> Error {
    Error::new(
        ErrorKind::InvalidData,
        "invalid clock journal or transition",
    )
}

fn require(ok: bool) -> Result<()> {
    ok.then_some(()).ok_or_else(invalid)
}

fn current_euid() -> u32 {
    unsafe extern "C" {
        fn geteuid() -> u32;
    }
    // SAFETY: POSIX geteuid has no preconditions or side effects.
    unsafe { geteuid() }
}

pub(crate) fn create_dir(path: &Path) -> Result<bool> {
    let fresh = match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => true,
        Err(e) if e.kind() == ErrorKind::AlreadyExists => false,
        Err(e) => return Err(e),
    };
    private_dir(path)?;
    if fresh {
        File::open(path.parent().ok_or_else(invalid)?)?.sync_all()?;
    }
    Ok(fresh)
}

// The JSONL representation keeps the original whole-journal checksum on the
// same inode. This also detects losing an exact suffix of complete lines, or
// truncation to zero. Both data and attribute are synced before the one rename.
const HASH: &std::ffi::CStr = c"user.oneiron.clock";

#[cfg(target_os = "linux")]
fn save_checksum(file: &File, hash: &[u8; 32]) -> Result<()> {
    unsafe extern "C" {
        fn fsetxattr(
            fd: i32,
            name: *const std::ffi::c_char,
            value: *const u8,
            n: usize,
            flags: i32,
        ) -> i32;
    }
    // SAFETY: live descriptor, terminated attribute name and 32 readable bytes.
    let rc = unsafe {
        fsetxattr(
            file.as_raw_fd(),
            HASH.as_ptr(),
            hash.as_ptr(),
            hash.len(),
            0,
        )
    };
    if rc < 0 {
        return Err(Error::last_os_error());
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn save_checksum(file: &File, hash: &[u8; 32]) -> Result<()> {
    // SAFETY: live descriptor, terminated attribute name and 32 readable bytes.
    let rc = unsafe {
        libc::fsetxattr(
            file.as_raw_fd(),
            HASH.as_ptr(),
            hash.as_ptr().cast(),
            hash.len(),
            0,
            0,
        )
    };
    if rc < 0 {
        return Err(Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn save_checksum(_file: &File, _hash: &[u8; 32]) -> Result<()> {
    Err(Error::new(
        ErrorKind::Unsupported,
        "clock journal requires Linux or macOS",
    ))
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn validate_checksum_len(n: isize) -> Result<()> {
    require(n == 32)
}

#[cfg(target_os = "linux")]
fn checksum(file: &File) -> Result<[u8; 32]> {
    unsafe extern "C" {
        fn fgetxattr(fd: i32, name: *const std::ffi::c_char, value: *mut u8, n: usize) -> isize;
    }
    let mut hash = [0; 32];
    // SAFETY: live descriptor and name, with room for the indicated bytes.
    let n = unsafe {
        fgetxattr(
            file.as_raw_fd(),
            HASH.as_ptr(),
            hash.as_mut_ptr(),
            hash.len(),
        )
    };
    validate_checksum_len(n)?;
    Ok(hash)
}

#[cfg(target_os = "macos")]
fn checksum(file: &File) -> Result<[u8; 32]> {
    let mut hash = [0; 32];
    // SAFETY: live descriptor and name, with room for the indicated bytes.
    let n = unsafe {
        libc::fgetxattr(
            file.as_raw_fd(),
            HASH.as_ptr(),
            hash.as_mut_ptr().cast(),
            hash.len(),
            0,
            0,
        )
    };
    validate_checksum_len(n)?;
    Ok(hash)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn checksum(_file: &File) -> Result<[u8; 32]> {
    Err(Error::new(
        ErrorKind::Unsupported,
        "clock journal requires Linux or macOS",
    ))
}

fn private_dir(path: &Path) -> Result<()> {
    let meta = fs::symlink_metadata(path)?;
    require(meta.is_dir() && meta.uid() == current_euid() && meta.mode() & 0o077 == 0)
}

fn private_file(path: &Path) -> Result<File> {
    let meta = fs::symlink_metadata(path)?;
    require(
        meta.is_file()
            && meta.uid() == current_euid()
            && meta.mode() & 0o077 == 0
            && meta.nlink() == 1,
    )?;
    File::open(path)
}

pub(super) fn read_events(dir: &Path, vault: &str, world: &str) -> Result<Vec<Value>> {
    // The read-only holds projection takes a world and selects its lead and room.
    // Keep each lane's starts and refusals together. Admission never reads this view.
    let mut events = Journal::lines(dir, vault, world)?.events;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name().as_encoded_bytes().starts_with(b"lane-") {
            private_dir(&entry.path())?;
            events.extend(Journal::lines(&entry.path(), vault, world)?.events);
        }
    }
    Ok(events)
}

impl Journal {
    fn encode_lines(events: &[Value]) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        for event in events {
            serde_json::to_writer(&mut bytes, event)?;
            bytes.push(b'\n');
        }
        Ok(bytes)
    }

    fn lines(dir: &Path, vault: &str, world: &str) -> Result<Self> {
        use std::io::{BufRead, BufReader};
        let file = private_file(&dir.join("events.jsonl"))?;
        let checksum = checksum(&file)?;
        let mut events = Vec::new();
        let mut reader = BufReader::new(file);
        let mut line = String::new();
        while reader.read_line(&mut line)? != 0 {
            let event: Value = serde_json::from_str(&line)?;
            require(event["vault"] == vault && event["world"] == world)?;
            // The checksum covers values. Also reject changed encoding or a torn final newline.
            require(line.strip_suffix('\n') == Some(serde_json::to_string(&event)?.as_str()))?;
            events.push(event);
            line.clear();
        }
        require(checksum == file_hash(&serde_json::to_vec(&events)?))?;
        Ok(Self {
            vault: vault.into(),
            world: world.into(),
            events,
            checksum,
        })
    }
}

fn lane(key: &ClockLaneKey) -> Id {
    key.fork_lane_id()
}

fn lane_dir(dir: &Path, key: Id) -> PathBuf {
    dir.join(format!("lane-{}", key.to_hex()))
}

// A native receipt may arrive during a later turn. Its call, not the most
// recent start in the room, identifies the resident whose step it records.
fn event_lanes(events: &[Value]) -> impl Iterator<Item = Result<ClockLaneKey>> + '_ {
    event_owners(events).zip(events).map(|(owner, event)| {
        let (lead, room) = owner?;
        let vault = event["vault"].as_str().ok_or_else(invalid)?;
        // A line with no anchor is a legacy line: of a room, or of the inbox, whose id is the same.
        let anchor_kind = match event.get("anchor") {
            None => ClockAnchorKind::Room,
            Some(word) => word.as_str().and_then(ClockAnchorKind::parse).ok_or_else(invalid)?,
        };
        let slot = match event.get("slot") {
            None => None,
            Some(slot) => Some(slot.as_str().ok_or_else(invalid)?),
        };
        Ok(ClockLaneKey::room(vault, lead, room).fork(anchor_kind, slot))
    })
}

fn event_owners(events: &[Value]) -> impl Iterator<Item = Result<(&str, &str)>> {
    let mut calls = HashMap::new();
    events.iter().map(move |event| {
        let room = event["room"].as_str().ok_or_else(invalid)?;
        let lead = if event["kind"] != "native" {
            event["lead"].as_str().ok_or_else(invalid)?
        } else if let Some(step) = event.get("step") {
            let resident = step["resident"].as_str().ok_or_else(invalid)?;
            let call = step["call"].as_str().ok_or_else(invalid)?;
            require(calls.insert(call, (resident, room)).is_none())?;
            resident
        } else {
            let call = event["observed"].as_str().ok_or_else(invalid)?;
            let &(resident, original) = calls.get(call).ok_or_else(invalid)?;
            require(room == original)?;
            resident
        };
        Ok((lead, room))
    })
}

impl Store {
    // Keep the original directory (and its recovery evidence) for exactly one
    // lane. Other lanes have their own directory in it, never its lock.
    #[allow(dead_code)]
    pub(crate) fn open_lane(
        root: &Path,
        vault: &str,
        world: &str,
        lead: &str,
        room: &str,
    ) -> Result<Self> {
        Self::open_lane_key(root, world, &ClockLaneKey::room(vault, lead, room))
    }

    /// [`Store::open_lane`] for any lane key: a fork lane (an anchor other than room or inbox, or a slot) has its own
    /// directory, lock and journal beside every other lane of the same principal and room.
    pub(crate) fn open_lane_key(root: &Path, world: &str, lane_key: &ClockLaneKey) -> Result<Self> {
        let (vault, room) = (lane_key.vault.as_str(), lane_key.room_or_lane.as_str());
        let key = lane(lane_key);
        let dir = root.join(vault).join(world);
        let binding = dir.join("first-lane");
        if dir.try_exists()? {
            private_dir(&dir)?;
        }
        if !binding.try_exists()? {
            // Serialize only first installation. Publish the binding before
            // letting any other opener choose a directory for this world.
            let setup = File::open(root.join(vault))?;
            setup.lock()?;
            if !binding.try_exists()? {
                let mut store = Self::open_clock(root, vault, world, room)?;
                let first = store.bind_first(&binding, key)?;
                if first == key {
                    return store.for_lane(lane_key);
                }
            }
        }
        let file = private_file(&binding)?;
        let first: Id = serde_json::from_reader(&file)?;
        require(checksum(&file)? == file_hash(&first.to_stored()))?;
        let dir = if key == first {
            dir
        } else {
            lane_dir(&dir, key)
        };
        Self::open_at(dir, vault, world, Some(room.into()))?.for_lane(lane_key)
    }

    fn for_lane(mut self, lane_key: &ClockLaneKey) -> Result<Self> {
        // A valid seal from another lane must not supply this one's recovery or limits.
        let key = lane(lane_key);
        for owner in event_lanes(self.events()) {
            require(lane(&owner?) == key)?;
        }
        self.fork = lane_key.fork_marks();
        Ok(self)
    }

    /// The highest fence epoch this lane has admitted a claim under; `0` where no claim was fenced.
    pub(crate) fn fence_epoch(&self) -> u64 {
        self.events()
            .iter()
            .filter(|e| matches!(e["kind"].as_str(), Some("intent" | "retry")))
            .filter_map(|e| e["epoch"].as_u64())
            .max()
            .unwrap_or(0)
    }

    /// Whether a holder at `epoch` still holds the current claim: not below the lane's fence, and the epoch of the
    /// claim in flight (its intent or retry) is its own. A stale holder commits nothing.
    pub(crate) fn fenced(&self, epoch: u64) -> Result<()> {
        require(epoch >= self.fence_epoch())?;
        let claim = self
            .phases()
            .find(|e| matches!(e["kind"].as_str(), Some("intent" | "retry")))
            .unwrap_or(&Value::Null);
        require(claim["epoch"].as_u64().unwrap_or(0) == epoch)
    }

    /// [`Store::won`] by a fenced holder: refused when a newer claim fenced this one out.
    #[allow(dead_code)]
    pub(crate) fn won_fenced(
        &mut self,
        epoch: u64,
        session: &str,
        takes: u64,
        receipt: &str,
        reason: &str,
    ) -> Result<()> {
        self.fenced(epoch)?;
        self.won(session, takes, receipt, reason)
    }

    /// [`Store::finish`] by a fenced holder: a stale holder cannot overwrite a newer claim's turn with its end.
    #[allow(dead_code, clippy::too_many_arguments)]
    pub(crate) fn finish_fenced(
        &mut self,
        epoch: u64,
        session: &str,
        outcome: &str,
        code: Option<i32>,
        signal: Option<i32>,
        elapsed_ms: Option<u64>,
        turn: Option<&str>,
    ) -> Result<()> {
        self.fenced(epoch)?;
        self.finish(session, outcome, code, signal, elapsed_ms, turn)
    }

    fn bind_first(&mut self, binding: &Path, requested: Id) -> Result<Id> {
        let mut keys = Vec::with_capacity(self.events().len());
        for owner in event_lanes(self.events()) {
            keys.push(lane(&owner?));
        }
        let first = keys.first().copied().unwrap_or(requested);
        if keys.iter().any(|&key| key != first) {
            self.split_lanes(first, keys)?;
        }
        let seal = file_hash(&first.to_stored());
        self.lock
            .publish_file(binding, &serde_json::to_vec(&first)?, Some(&seal))?;
        Ok(first)
    }

    fn split_lanes(&mut self, first: Id, keys: Vec<Id>) -> Result<()> {
        let mut others = BTreeMap::<Id, Vec<Value>>::new();
        let events = std::mem::take(&mut self.journal.events);
        for (key, event) in keys.into_iter().zip(events) {
            if key == first {
                self.journal.events.push(event);
            } else {
                others.entry(key).or_default().push(event);
            }
        }
        self.restore_phase()?;
        // Until the world journal is replaced it can rebuild every other lane
        // on retry. After that it names only the first, so retry just binds it.
        for (key, events) in others {
            let dir = lane_dir(&self.dir, key);
            let (lock, _) = Slot::open(&dir)?;
            lock.publish_lines(&dir.join("events.jsonl"), &events)?;
        }
        self.publish()
    }

    #[allow(dead_code)]
    pub(crate) fn open(root: &Path, vault: &str, world: &str) -> Result<Self> {
        require(!vault.is_empty() && !world.is_empty())?;
        let key = Id::of(
            Purpose::new("clock.slot"),
            &[vault.as_bytes(), world.as_bytes()],
        );
        let dir = root.join(key.to_hex());
        Self::open_at(dir, vault, world, None)
    }

    #[allow(dead_code)]
    pub(crate) fn open_clock(root: &Path, vault: &str, world: &str, room: &str) -> Result<Self> {
        let dir = root.join(vault).join(world);
        Self::open_at(dir, vault, world, Some(room.into()))
    }

    fn open_at(dir: PathBuf, vault: &str, world: &str, room: Option<String>) -> Result<Self> {
        // The directory is both the stable lock inode and the establishment marker. Only
        // its creator may initialize; losing the published file never resets a budget.
        let (lock, fresh) = Slot::open(&dir)?;
        let lock = Arc::new(lock);
        let journal = if fresh {
            Journal {
                vault: vault.into(),
                world: world.into(),
                events: Vec::new(),
                checksum: [0; 32],
            }
        } else if room.is_some() {
            Journal::lines(&dir, vault, world)?
        } else {
            let saved: Journal = serde_json::from_slice(&fs::read(dir.join("events.json"))?)?;
            require(saved.vault == vault && saved.world == world)?;
            require(saved.checksum == file_hash(&serde_json::to_vec(&saved.events)?))?;
            saved
        };
        let mut store = Self {
            dir,
            lock,
            journal,
            phase: Phase::Ready,
            room,
            fork: None,
        };
        if fresh {
            store.publish()?;
        }
        store.restore_phase()?;
        Ok(store)
    }

    fn restore_phase(&mut self) -> Result<()> {
        self.phase = match self.last()["kind"].as_str() {
            None | Some("end" | "refused") => Phase::Ready,
            Some("uncertain") if self.last()["resolved"] == true => Phase::Ready,
            Some("intent" | "won" | "retry" | "start" | "uncertain") => Phase::Interrupted,
            _ => return Err(invalid()),
        };
        Ok(())
    }

    fn path(&self) -> PathBuf {
        self.dir.join(if self.room.is_some() {
            "events.jsonl"
        } else {
            "events.json"
        })
    }

    fn encode(&self) -> Result<Vec<u8>> {
        if self.room.is_none() {
            return Ok(serde_json::to_vec(&self.journal)?);
        }
        Journal::encode_lines(self.events())
    }

    /// For the guard of a turn, which holds it until its child has ended.
    pub(crate) fn slot(&self) -> Result<Arc<Slot>> {
        Ok(Arc::clone(&self.lock))
    }

    pub(crate) fn events(&self) -> &[Value] {
        &self.journal.events
    }

    pub(super) fn failed(&self) -> bool {
        self.phase == Phase::Failed
    }

    fn clock_events(&self) -> impl Iterator<Item = &Value> {
        self.events().iter().rev().filter(|e| e["kind"] != "native")
    }

    fn phases(&self) -> impl Iterator<Item = &Value> {
        // Busy observations and native progress never advance the clock phase.
        self.clock_events().filter(|e| e["kind"] != "refused")
    }

    fn last(&self) -> &Value {
        self.phases().next().unwrap_or(&Value::Null)
    }

    pub(super) fn check(&mut self) -> Result<()> {
        // Never repair missing or damaged evidence from an in-memory copy. After an I/O
        // error (including a failed directory sync), require a fresh open and recovery.
        require(self.phase != Phase::Failed)?;
        let phase = std::mem::replace(&mut self.phase, Phase::Failed);
        if self.room.is_some() {
            let file = private_file(&self.path())?;
            require(checksum(&file)? == self.journal.checksum)?;
        }
        require(fs::read(self.path())? == self.encode()?)?;
        self.phase = phase;
        Ok(())
    }

    fn publish(&mut self) -> Result<()> {
        if self.room.is_some() {
            self.journal.checksum = self.lock.publish_lines(&self.path(), self.events())?;
            return Ok(());
        }
        self.journal.checksum = file_hash(&serde_json::to_vec(self.events())?);
        self.lock.publish_file(&self.path(), &self.encode()?, None)
    }
}

impl Slot {
    fn open(dir: &Path) -> Result<(Self, bool)> {
        let fresh = create_dir(dir)?;
        let lock = File::open(dir)?;
        lock.try_lock()?;
        Ok((Self(lock), fresh))
    }

    fn publish_lines(&self, path: &Path, events: &[Value]) -> Result<[u8; 32]> {
        let seal = file_hash(&serde_json::to_vec(events)?);
        self.publish_file(path, &Journal::encode_lines(events)?, Some(&seal))?;
        Ok(seal)
    }

    fn publish_file(&self, path: &Path, bytes: &[u8], seal: Option<&[u8; 32]>) -> Result<()> {
        let next = path.with_extension("next");
        if next.symlink_metadata().is_ok() {
            fs::remove_file(&next)?;
        }
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&next)?;
        file.write_all(bytes)?;
        if let Some(hash) = seal {
            save_checksum(&file, hash)?;
        }
        file.sync_all()?;
        fs::rename(next, path)?;
        self.0.sync_all()
    }
}

impl Store {
    fn stamp(&mut self, event: &mut Value) -> Result<()> {
        if let Some(room) = &self.room {
            event["vault"] = json!(self.journal.vault);
            event["world"] = json!(self.journal.world);
            event["room"] = json!(room);
            // A fork lane's line names its anchor and slot; a legacy line stays exactly as it was.
            if let Some((anchor, slot)) = &self.fork {
                event["anchor"] = json!(anchor.as_str());
                match slot {
                    Some(slot) => event["slot"] = json!(slot),
                    None => {
                        if let Some(line) = event.as_object_mut() {
                            line.remove("slot");
                        }
                    }
                }
            }
            if event["kind"] == "refused" {
                event.as_object_mut().unwrap().remove("call");
                event.as_object_mut().unwrap().remove("session");
            } else if event["kind"] != "intent"
                && event["kind"] != "retry"
                && event["kind"] != "native"
            {
                for key in ["call", "lead", "carrier", "room"] {
                    event[key] = self.last()[key].clone();
                }
            }
        }
        Ok(())
    }

    fn append(&mut self, mut event: Value, phase: Phase) -> Result<()> {
        self.phase = Phase::Failed;
        self.stamp(&mut event)?;
        self.journal.events.push(event);
        if let Err(e) = self.publish() {
            self.journal.events.pop();
            return Err(e);
        }
        self.phase = phase;
        Ok(())
    }

    #[allow(dead_code)]
    pub(crate) fn would_admit(&self, req: &Request, now: &Time) -> Result<bool> {
        Ok(self.block(req, now, None)?.is_none())
    }

    pub(crate) fn admit(&mut self, req: &Request, now: Time) -> Result<Decision> {
        self.admit_with(req, now, None)
    }

    pub(crate) fn admit_with(
        &mut self,
        req: &Request,
        now: Time,
        control: Option<(&str, u64)>,
    ) -> Result<Decision> {
        self.admit_as(req, now, control, None, None)
    }

    /// The second attempt at a held input, admitted as any other but with no second take: from here it is won.
    #[allow(dead_code)]
    pub(crate) fn retry(
        &mut self,
        held: &Held,
        req: &Request,
        now: Time,
        control: (&str, u64),
    ) -> Result<Decision> {
        self.admit_as(req, now, Some(control), Some(held), None)
    }

    pub(super) fn admit_inbox(
        &mut self,
        req: &Request,
        now: Time,
        control: (&str, u64),
        cursor: Value,
        at: u64,
    ) -> Result<Decision> {
        self.admit_as(req, now, Some(control), None, Some((cursor, at)))
    }

    /// Only an inbox intent can prove who won after a lost answer. Never replay a start.
    pub(super) fn pending_inbox(&mut self) -> Result<Option<(Request, bool)>> {
        self.check()?;
        let won = self.last()["kind"] == "won";
        if !won && self.last()["kind"] != "intent" {
            self.recover(None)?;
            return Ok(None);
        }
        let intent = self.phases().nth(usize::from(won)).ok_or_else(invalid)?;
        require(intent["cursor"].is_array() && intent["session"] == self.last()["session"])?;
        let request = Request::deserialize(intent)?;
        self.phase = if won { Phase::Won } else { Phase::Taking };
        Ok(Some((request, won)))
    }

    fn admit_as(
        &mut self,
        req: &Request,
        now: Time,
        control: Option<(&str, u64)>,
        held: Option<&Held>,
        inbox: Option<(Value, u64)>,
    ) -> Result<Decision> {
        self.check()?;
        require(self.phase == Phase::Ready || (req.busy && self.phase == Phase::Started))?;
        require(!now.boot_id.is_empty())?;
        // A claim under an epoch below the lane's fence is stale: its holder lost the lane to a newer claim.
        require(req.epoch >= self.fence_epoch())?;
        let mut event = serde_json::to_value(req)?;
        event["boot_id"] = json!(now.boot_id);
        event["elapsed_ms"] = json!(now.elapsed_ms);
        event["wall_ms"] = json!(now.wall_ms);
        if let Some(block) = self.block(req, &now, inbox.as_ref().map(|(_, at)| *at))? {
            block.describe(&mut event);
            if !same_block(self.clock_events().next().unwrap_or(&Value::Null), &event) {
                let phase = std::mem::replace(&mut self.phase, Phase::Failed);
                self.append(event, phase)?;
            }
            return Ok(block.rule);
        }
        require(!req.session.is_empty() && !req.call.is_empty() && req.prior_takes < u64::MAX)?;
        if let Some((revision, deadline)) = control {
            event["stop_revision"] = json!(revision);
            event["deadline_s"] = json!(deadline);
        }
        if let Some(held) = held {
            self.release(held, &mut event)?;
            self.append(event, Phase::Won)?;
            return Ok(Decision::Admit);
        }
        if let Some((cursor, at)) = inbox {
            event["cursor"] = cursor;
            event["inbox_at"] = json!(at);
        }
        let replay = self.events().iter().any(|e| {
            (e["kind"] == "intent" && (e["session"] == req.session || e["call"] == req.call))
                || (e["kind"] == "native" && e["step"]["call"] == req.call)
        });
        require(!replay)?;
        event["kind"] = json!("intent");
        self.append(event, Phase::Taking)?;
        Ok(Decision::Admit)
    }

    // Only the input this lead is owed, only from its reset on, and under a session of its own.
    fn release(&self, held: &Held, event: &mut Value) -> Result<()> {
        let lead = event["lead"].as_str().ok_or_else(invalid)?;
        require(self.held(lead)?.as_ref() == Some(held))?;
        require(event["wall_ms"].as_u64() >= Some(held.reset_ms))?;
        require(
            !self
                .events()
                .iter()
                .any(|e| e["session"] == event["session"]),
        )?;
        event["kind"] = json!("retry");
        event["of"] = json!(held.session);
        event["takes"] = json!(held.takes);
        event["receipt"] = json!(held.receipt);
        Ok(())
    }

    /// The input `lead` is owed in this room: its last attempt there was refused for capacity, and no attempt at it
    /// has run since. Any other end leaves nothing held.
    #[allow(dead_code)]
    pub(crate) fn held(&self, lead: &str) -> Result<Option<Held>> {
        let room = self.room.as_deref().map(|room| json!(room));
        let mut phases = self
            .phases()
            .filter(|e| Some(&e["room"]) == room.as_ref() && e["lead"] == lead);
        while let Some(end) = phases.next() {
            let mut begun = phases.next().unwrap_or(&Value::Null);
            if end["outcome"] == "refused" {
                return self.owed(begun, end["reset_ms"].as_u64());
            }
            if begun["kind"] == "start" {
                begun = phases.next().unwrap_or(&Value::Null);
            }
            if end["outcome"] != "stopped-before-run" || begun["kind"] != "retry" {
                break;
            }
        }
        Ok(None)
    }

    fn owed_start(&self, start: &Value, reset_ms: u64) -> Result<Held> {
        let admitted = |e: &&Value| {
            (e["kind"] == "intent" || e["kind"] == "retry") && e["session"] == start["session"]
        };
        let admitted = self.events().iter().rev().find(admitted);
        let token = admitted.and_then(|e| e["due_token"].as_str());
        let mut held = Held::deserialize(start)?;
        held.due_token = token.ok_or_else(invalid)?.to_owned();
        held.reset_ms = reset_ms;
        Ok(held)
    }

    fn owed(&self, start: &Value, reset_ms: Option<u64>) -> Result<Option<Held>> {
        let Some(reset_ms) = reset_ms else {
            return Ok(None);
        };
        Ok(Some(self.owed_start(start, reset_ms)?))
    }

    /// Walk `of` links (through `retry`/`start` events) back to the original `intent` session
    /// that claimed `origin("turn", n)` in the vault.
    pub(super) fn inbox_turn_owner(&self, session: &str) -> Result<String> {
        let mut current = session;
        let mut visited = BTreeSet::new();
        loop {
            require(visited.insert(current))?;
            let event = self
                .events()
                .iter()
                .rev()
                .find(|e| {
                    e["session"] == current
                        && matches!(e["kind"].as_str(), Some("intent" | "retry" | "start"))
                })
                .ok_or_else(invalid)?;
            if let Some(of) = event["of"].as_str() {
                current = of;
                continue;
            }
            require(event["kind"] != "retry")?;
            require(
                self.events()
                    .iter()
                    .any(|e| e["kind"] == "intent" && e["session"] == current),
            )?;
            return Ok(current.to_owned());
        }
    }

    /// The inbox batch `lead` is still owed in this lane: either its last start was refused for
    /// capacity (carrying `reset_ms`) or it stopped after `start_with` before release. Stopping a
    /// retry before run never bypasses an earlier refusal's `reset_ms`.
    pub(super) fn held_inbox(&self, lead: &str) -> Result<Option<InboxHeld>> {
        let room = self.room.as_deref().map(|room| json!(room));
        let mut phases = self
            .phases()
            .filter(|e| Some(&e["room"]) == room.as_ref() && e["lead"] == lead);
        while let Some(end) = phases.next() {
            if end["kind"] != "end" {
                break;
            }
            let begun = phases.next().unwrap_or(&Value::Null);
            match end["outcome"].as_str() {
                Some("refused") => {
                    let Some(reset_ms) = end["reset_ms"].as_u64() else {
                        break;
                    };
                    if begun["kind"] != "start" || !begun["cursor"].is_array() {
                        break;
                    }
                    let held = self.owed_start(begun, reset_ms)?;
                    let vault_owner = self.inbox_turn_owner(&held.session)?;
                    return Ok(Some(InboxHeld {
                        held,
                        cursor: begun["cursor"].clone(),
                        reset_ms: Some(reset_ms),
                        vault_owner,
                    }));
                }
                Some("stopped-before-run") => {
                    if begun["kind"] == "retry" && begun["cursor"].is_array() {
                        continue;
                    }
                    if begun["kind"] == "start" && begun["cursor"].is_array() {
                        let prev = phases.next().unwrap_or(&Value::Null);
                        if prev["kind"] == "retry" || begun["of"].is_string() {
                            continue;
                        }
                        let held = self.owed_start(begun, 0)?;
                        let vault_owner = self.inbox_turn_owner(&held.session)?;
                        return Ok(Some(InboxHeld {
                            held,
                            cursor: begun["cursor"].clone(),
                            reset_ms: None,
                            vault_owner,
                        }));
                    }
                    break;
                }
                _ => break,
            }
        }
        Ok(None)
    }

    /// Admit a retry for a held inbox batch under a fresh `inbox-` session with no second take.
    pub(super) fn retry_inbox(
        &mut self,
        held: &InboxHeld,
        req: &Request,
        now: Time,
        control: (&str, u64),
        at: u64,
    ) -> Result<Decision> {
        self.check()?;
        require(self.phase == Phase::Ready)?;
        require(!now.boot_id.is_empty())?;
        require(
            !req.session.is_empty()
                && req.session.starts_with("inbox-")
                && !req.call.is_empty()
                && req.prior_takes < u64::MAX,
        )?;
        require(held.cursor.is_array())?;
        require(req.epoch >= self.fence_epoch())?;
        require(self.held_inbox(&req.lead)?.as_ref() == Some(held))?;
        if let Some(reset_ms) = held.reset_ms {
            require(now.wall_ms >= reset_ms)?;
        }
        require(!self.events().iter().any(|e| e["session"] == req.session))?;
        let mut event = serde_json::to_value(req)?;
        event["boot_id"] = json!(now.boot_id);
        event["elapsed_ms"] = json!(now.elapsed_ms);
        event["wall_ms"] = json!(now.wall_ms);
        if let Some(block) = self.block(req, &now, Some(at))? {
            block.describe(&mut event);
            if !same_block(self.clock_events().next().unwrap_or(&Value::Null), &event) {
                let phase = std::mem::replace(&mut self.phase, Phase::Failed);
                self.append(event, phase)?;
            }
            return Ok(block.rule);
        }
        event["stop_revision"] = json!(control.0);
        event["deadline_s"] = json!(control.1);
        event["kind"] = json!("retry");
        event["of"] = json!(held.held.session);
        event["takes"] = json!(held.held.takes);
        event["receipt"] = json!(held.held.receipt);
        event["cursor"] = held.cursor.clone();
        event["inbox_at"] = json!(at);
        self.append(event, Phase::Won)?;
        Ok(Decision::Admit)
    }

    pub(crate) fn won(
        &mut self,
        session: &str,
        takes: u64,
        receipt: &str,
        reason: &str,
    ) -> Result<()> {
        self.check()?;
        let intent = self.last();
        require(self.phase == Phase::Taking && intent["session"] == session)?;
        require(takes.checked_sub(1) == intent["prior_takes"].as_u64())?;
        require(!receipt.is_empty() && !reason.is_empty())?;
        require(!self.events().iter().any(|e| e["receipt"] == receipt))?;
        let win = json!({"kind":"won", "session":session, "call":intent["call"],
            "takes":takes, "receipt":receipt, "reason":reason});
        self.append(win, Phase::Won)
    }

    #[cfg(test)]
    pub(crate) fn start(&mut self, session: &str, now: Time) -> Result<()> {
        self.start_with(session, now, &StartEntry::default())
    }

    pub(crate) fn start_with(
        &mut self,
        session: &str,
        now: Time,
        choice: &StartEntry,
    ) -> Result<()> {
        self.check()?;
        require(self.phase == Phase::Won && self.last()["session"] == session)?;
        require(
            choice
                .default_reason
                .as_deref()
                .is_none_or(|r| matches!(r, "entry-not-listed" | "invalid-entry")),
        )?;
        require((choice.source == Source::Legacy) == choice.entry.is_none())?;
        require(choice.source != Source::Definition || choice.definition.is_some())?;
        require(choice.definition.is_some() == choice.definition_version.is_some())?;
        // A retry took nothing: it is its own admission.
        let intent = match self.last() {
            retry if retry["kind"] == "retry" => retry,
            _ => self.phases().nth(1).ok_or_else(invalid)?,
        };
        let mut start = self.last().clone();
        if intent["cursor"].is_array() {
            // A vault win can survive a reboot. Use the vault's admission date for inbox spacing.
            start["cursor"] = intent["cursor"].clone();
            start["inbox_at"] = intent["inbox_at"].clone();
        } else {
            require(intent["boot_id"] == now.boot_id)?;
            require(now.elapsed_ms >= intent["elapsed_ms"].as_u64().ok_or_else(invalid)?)?;
        }
        start["kind"] = json!("start");
        start["boot_id"] = json!(now.boot_id);
        start["elapsed_ms"] = json!(now.elapsed_ms);
        start["wall_ms"] = json!(now.wall_ms);
        start["requested"] = json!(choice.requested);
        start["entry"] = json!(choice.entry);
        start["model"] = json!(choice.model);
        start["default_reason"] = json!(choice.default_reason);
        start["source"] = json!(choice.source);
        start["definition"] = json!(choice.definition);
        start["definition_version"] = json!(choice.definition_version);
        self.append(start, Phase::Started)
    }

    /// Called after cleanup. The caller may attest "success" only after verifying the
    /// kept turn for this session as well as the harness exit.
    pub(crate) fn close(
        &mut self,
        session: &str,
        outcome: &str,
        code: Option<i32>,
        signal: Option<i32>,
        elapsed_ms: Option<u64>,
    ) -> Result<()> {
        self.finish(session, outcome, code, signal, elapsed_ms, None)
    }

    pub(crate) fn finish(
        &mut self,
        session: &str,
        outcome: &str,
        code: Option<i32>,
        signal: Option<i32>,
        elapsed_ms: Option<u64>,
        turn: Option<&str>,
    ) -> Result<()> {
        self.finish_beside(session, outcome, code, signal, elapsed_ms, turn, None)
    }

    /// The same, with one member `beside` the outcome that says more of it, as `reset_ms` does beside "refused": the
    /// time since the last word beside "silent", and the unit's word beside "unit_ended". A reader that knows nothing of
    /// it reads the end as before.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn finish_beside(
        &mut self,
        session: &str,
        outcome: &str,
        code: Option<i32>,
        signal: Option<i32>,
        elapsed_ms: Option<u64>,
        turn: Option<&str>,
        beside: Option<(&str, Value)>,
    ) -> Result<()> {
        self.check()?;
        require(self.last()["session"] == session && !outcome.is_empty())?;
        require(outcome != "complete" || turn.is_some())?;
        let no_run = code.is_none() && signal.is_none() && elapsed_ms.is_none() && turn.is_none();
        require(match outcome {
            "no-take" => self.phase == Phase::Taking && no_run,
            "stopped-before-run" => matches!(self.phase, Phase::Won | Phase::Started) && no_run,
            "success" | "complete" => {
                self.phase == Phase::Started
                    && code == Some(0)
                    && signal.is_none()
                    && elapsed_ms.is_some()
            }
            _ => self.phase == Phase::Started && !(code.is_some() && signal.is_some()),
        })?;
        // An inbox take is owed until release. Leave the sealed win pending on a pre-start stop.
        if self.phase == Phase::Won
            && self.last()["kind"] == "won"
            && self.phases().nth(1).is_some_and(|e| e["cursor"].is_array())
        {
            return Ok(());
        }
        self.check_native_end(session, outcome, turn)?;
        let mut end = json!({"kind":"end", "session":session, "outcome":outcome,
            "code":code, "signal":signal, "elapsed_ms":elapsed_ms, "turn":turn});
        if let Some((member, said)) = beside {
            end[member] = said;
        }
        self.append(end, Phase::Ready)
    }

    /// The end of an attempt its provider refused for capacity. Only this end holds the input, and only a caller that
    /// proved nothing of it was worked on may write it.
    #[allow(dead_code)]
    pub(crate) fn refuse(
        &mut self,
        session: &str,
        code: Option<i32>,
        elapsed_ms: u64,
        reset_ms: u64,
    ) -> Result<()> {
        self.check()?;
        let start = self.last();
        require(self.phase == Phase::Started && start["session"] == session)?;
        require(start["wall_ms"].as_u64().is_some_and(|at| at < reset_ms))?;
        let end = json!({"kind":"end", "session":session, "outcome":"refused",
            "code":code, "signal":null, "elapsed_ms":elapsed_ms, "turn":null,
            "reset_ms":reset_ms});
        self.append(end, Phase::Ready)
    }

    pub(crate) fn recover(&mut self, takes: Option<u64>) -> Result<bool> {
        self.check()?;
        if self.phase == Phase::Ready {
            return Ok(true);
        }
        let last = self.last();
        let session = last["session"].as_str().ok_or_else(invalid)?.to_owned();
        let outcome = match last["kind"].as_str() {
            Some("intent" | "uncertain") => return self.reconcile(takes),
            Some("won" | "retry") => "stopped-before-run",
            Some("start") => "unknown",
            _ => return Err(invalid()),
        };
        let end = json!({"kind":"end", "session":session, "outcome":outcome,
            "code":null, "signal":null, "elapsed_ms":null, "turn":null});
        self.append(end, Phase::Ready)?;
        Ok(true)
    }

    fn reconcile(&mut self, takes: Option<u64>) -> Result<bool> {
        let pending = self.last();
        let prior = pending["prior_takes"].as_u64().ok_or_else(invalid)?;
        // A newer mark rules out a resend. It says nothing about who won or ran.
        let resolved = takes.is_some_and(|count| count > prior);
        if !resolved && pending["kind"] == "uncertain" {
            return Ok(false);
        }
        let event = json!({"kind":"uncertain", "session":pending["session"],
            "call":pending["call"], "prior_takes":prior, "observed_takes":takes, "takes":takes,
            "resolved":resolved});
        self.append(
            event,
            if resolved {
                Phase::Ready
            } else {
                Phase::Interrupted
            },
        )?;
        Ok(resolved)
    }
}

const HOUR_MS: u64 = 3_600_000;

struct Block {
    rule: Decision,
    observed: u64,
    bound: u64,
    eligible_ms: Option<u64>,
}

impl Block {
    fn describe(&self, event: &mut Value) {
        event["kind"] = json!("refused");
        event["rule"] = json!(self.rule);
        // Gap is in milliseconds, cap counts the proposed start, busy counts occupants.
        event["observed"] = json!(self.observed);
        event["bound"] = json!(self.bound);
        event["eligible_ms"] = json!(self.eligible_ms);
    }
}

fn same_block(old: &Value, new: &Value) -> bool {
    // Poll time, observed value and speculative session/call names are not candidates.
    [
        "kind",
        "lead",
        "prior_takes",
        "due_token",
        "reason",
        "rule",
        "bound",
    ]
    .iter()
    .all(|key| old[*key] == new[*key])
}

impl Store {
    fn unserved(&self) -> BTreeSet<&str> {
        self.events()
            .iter()
            .filter(|e| e["kind"] == "end" && e["outcome"] == "refused" && e["reset_ms"].is_u64())
            .filter_map(|e| e["session"].as_str())
            .collect()
    }

    fn block(&self, req: &Request, now: &Time, inbox_at: Option<u64>) -> Result<Option<Block>> {
        if req.busy {
            return Ok(Some(Block {
                rule: Decision::Busy,
                observed: 1,
                bound: 0,
                eligible_ms: None,
            }));
        }
        // Never subtract wall clocks. Across boots only this boot's uptime is proved.
        // Treat earlier starts as at boot zero, even if wall time jumped forward.
        let elapsed = inbox_at.unwrap_or(now.elapsed_ms);
        let at = |e: &Value| {
            if let Some(now) = inbox_at {
                e["inbox_at"].as_u64().unwrap_or(now)
            } else if e["boot_id"] == now.boot_id {
                e["elapsed_ms"].as_u64().unwrap()
            } else {
                0
            }
        };
        // A start refused for capacity was never served: neither limit bills it. Only the
        // refusal of a retry spaces the next one, so that resets which keep passing do not
        // launch at every tick.
        let unserved = self.unserved();
        let stopped_before_run: BTreeSet<&str> = self
            .events()
            .iter()
            .filter(|e| e["kind"] == "end" && e["outcome"] == "stopped-before-run")
            .filter_map(|e| e["session"].as_str())
            .collect();
        let inbox_unstarted = |e: &&Value| {
            e["cursor"].is_array()
                && stopped_before_run.contains(e["session"].as_str().unwrap_or_default())
        };
        let billed = |e: &&Value| {
            !unserved.contains(e["session"].as_str().unwrap_or_default()) && !inbox_unstarted(e)
        };
        let starts = self.events().iter().rev().filter(|e| e["kind"] == "start");
        let gap = req.gap_s.checked_mul(1000).ok_or_else(invalid)?;
        let mut spacing = starts
            .clone()
            .filter(|e| !inbox_unstarted(e) && (billed(e) || e["of"].is_string()));
        if let Some(last) = spacing.next().map(at) {
            let age = elapsed.saturating_sub(last);
            if age < gap {
                return Ok(Some(Block {
                    rule: Decision::Gap,
                    observed: age,
                    bound: gap,
                    eligible_ms: last.checked_add(gap),
                }));
            }
        }
        let recent: Vec<_> = starts
            .filter(billed)
            .map(at)
            .filter(|s| elapsed.saturating_sub(*s) < HOUR_MS)
            .collect();
        let proposed = recent.len() as u64 + 1;
        if proposed <= req.per_hour {
            return Ok(None);
        }
        // The cap-th newest must expire, even if a smaller cap was just installed.
        let eligible_ms = req
            .per_hour
            .checked_sub(1)
            .and_then(|i| recent.get(i as usize))
            .and_then(|s| s.checked_add(HOUR_MS));
        Ok(Some(Block {
            rule: Decision::Cap,
            observed: proposed,
            bound: req.per_hour,
            eligible_ms,
        }))
    }
}

#[cfg(test)]
#[test]
fn clock_record_checksum_length_validation_and_roundtrip() -> Result<()> {
    for n in [-1, 0, 31, 33] {
        assert_eq!(
            validate_checksum_len(n).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
    }
    validate_checksum_len(32)?;

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let machine = proofs_host::Machine::new();
        let dir = machine.folder();
        let file = File::options()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(dir.join("events.jsonl"))?;
        let mut hash = file_hash(b"[]");
        save_checksum(&file, &hash)?;
        assert_eq!(checksum(&file)?, hash);
        assert!(Journal::lines(dir, "vault", "world")?.events.is_empty());
        hash[0] ^= 1;
        save_checksum(&file, &hash)?;
        let err = Journal::lines(dir, "vault", "world").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidData);
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn inbox_refusal_and_stopped_before_run_preserve_batch_and_vault_owner() -> Result<()> {
    let time_at = |ms: u64| Time {
        elapsed_ms: ms,
        wall_ms: ms,
        boot_id: "boot-1".into(),
    };
    use Decision::{Admit, Gap};
    use Retry::{Refuse, Stop, StopBeforeStart};
    enum Retry {
        Refuse(u64),
        Stop,
        StopBeforeStart,
    }
    let reason = r#"[{"wake":"wake-1"}]"#;
    let control = ("rev-1", 60);
    let cursor = json!(["c1"]);
    let request = |session: &str| Request {
        session: session.into(),
        call: "clock-inbox/inbox-1".into(),
        lead: "lead".into(),
        carrier: String::new(),
        due_token: "wake-1".into(),
        reason: reason.into(),
        prior_takes: 0,
        gap_s: 60,
        per_hour: 1,
        busy: false,
        epoch: 0,
    };
    let first = request("inbox-1");
    for attempts in [
        vec![(Refuse(20_000), 20_000), (Refuse(25_000), 80_000)],
        vec![(Stop, 10_001)],
        vec![
            (Refuse(30_000), 30_000),
            (Stop, 30_001),
            (StopBeforeStart, 30_002),
        ],
    ] {
        let machine = proofs_host::Machine::new();
        create_dir(&machine.folder().join("vault"))?;
        let mut store = Store::open_clock(machine.folder(), "vault", "world", "room")?;
        let mut at = 10_000;
        let mut active = first.session.clone();
        let mut owner = active.clone();
        let mut reset = None;
        let decision = store.admit_inbox(&first, time_at(at), control, cursor.clone(), at)?;
        assert_eq!(decision, Admit);
        store.won(&active, 1, "receipt-1", reason)?;

        for (i, (outcome, next)) in attempts.into_iter().enumerate() {
            if !matches!(outcome, StopBeforeStart) {
                store.start(&active, time_at(at))?;
            }
            match outcome {
                Refuse(until) => {
                    store.refuse(&active, Some(1), 50, until)?;
                    reset = Some(until);
                    owner = active.clone();
                }
                Stop | StopBeforeStart => {
                    store.close(&active, "stopped-before-run", None, None, None)?
                }
            }
            assert_eq!(store.phase, Phase::Ready);
            let held = store.held_inbox("lead")?.unwrap();
            assert_eq!(held.held.session, owner);
            assert_eq!(held.held.takes, 1);
            assert_eq!(held.held.receipt, "receipt-1");
            assert_eq!(held.cursor, cursor);
            assert_eq!(held.reset_ms, reset);
            assert_eq!(held.vault_owner, first.session);
            assert_eq!(store.held_inbox("other")?, None);

            let mut retry = |session: &str, at| {
                store.retry_inbox(&held, &request(session), time_at(at), control, at)
            };
            assert!(retry("plain-2", next).is_err());
            assert!(retry(&first.session, next).is_err());
            active = format!("inbox-{}", i + 2);
            if let Some(until) = reset {
                assert!(retry(&active, until - 1).is_err());
                if matches!(outcome, Refuse(t) if t < next) {
                    assert_eq!(retry(&active, until)?, Gap);
                }
            }
            assert_eq!(retry(&active, next)?, Admit);
            assert_eq!(store.phase, Phase::Won);
            at = next;
        }
        store.start(&active, time_at(at))?;
        store.finish(&active, "complete", Some(0), None, Some(100), Some("turn"))?;
        assert_eq!(store.held_inbox("lead")?, None);
        assert_eq!(store.inbox_turn_owner(&active)?, first.session);
    }
    Ok(())
}
