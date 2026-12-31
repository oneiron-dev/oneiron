//! Native host wake delivery: frozen protected references, live role-free grant
//! preflight, and one-shot revocable delivery without kit or harness execution.

use super::{
    ClockError::InvalidProfile, ClockResult, Control, LEASE, Profile, READ, ROOM, Reply,
    ResolvedEntry, SECOND, STOP, Store, canon_profile, check_ancestors, check_refusal_actor,
    current_euid, disjoint, handoff, id, json as parse_json, json_bytes, place, record::Request,
    stopping, time, valid,
};
use crate::detached::Dispatch;
use crate::outside::local_scope::UnitSpec;
use core_base::Id;
use core_base::fingerprint::file_hash;
use core_gate::types::CallId;
use core_people::words::BAD_PROOF;
use core_rows::scope::Place;
use host_door_client::{OwnKey, ask, ask_calls, fresh_proofs_as};
use pack_gpu_jobs::forms::{Difficulty, JobTicket};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

pub use super::record::{NativeState, NativeStep};

const MAX_NATIVE_BYTES: u64 = 64 * 1024;
const GRANTS: &str = "grant.show";

/// How often the bridge of a turn's journal looks whether the turn is over.
const BRIDGE_LOOK: Duration = Duration::from_millis(20);

/// How often a held permission looks for a process or host stop while waiting for the door.
const HOLD_LOOK: Duration = Duration::from_millis(20);

pub fn deserialize_native<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<NativeReference>, D::Error> {
    NativeReference::deserialize(d).map(Some)
}

fn deserialize_assignment<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<PathBuf>, D::Error> {
    PathBuf::deserialize(d).map(Some)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeReference {
    pub ticket: PathBuf,
    pub resident: PathBuf,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_assignment"
    )]
    pub assignment: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeTicket {
    pub vault: String,
    pub place: Place,
    pub room: String,
    pub lead: String,
    #[serde(default)]
    pub carrier: String,
    pub role: String,
    pub entries: Vec<String>,
    /// The approved order this builder's turns run in: a protected file, a [`NativeOrder`]. None: the entries
    /// stand, and nothing of this machine is run for them.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_assignment"
    )]
    pub order: Option<PathBuf>,
    /// What turns of this person's own run on, when they answer as the lead of the room and build nothing: a protected
    /// file, a [`NativeLead`]. Beside no order and no assignment.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_assignment"
    )]
    pub turns: Option<PathBuf>,
}

/// What the turns of a native lead run on, as the operator approved it. It names no task, check or hand-in: a turn
/// answers what woke it, and ends with its own reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeLead {
    /// The operator's local scope, whose lead this is: the file the serving host was started with.
    pub scope: PathBuf,
    /// The role its model answers in, how hard its turns are, and the data they show the model.
    pub role: String,
    pub difficulty: Difficulty,
    pub need: String,
    pub effort: Option<String>,
    /// The orders it may give, by the name its model asks for each under, and the folder what became of them is kept in.
    pub orders: BTreeMap<String, Dispatch>,
    pub state: PathBuf,
}

/// The one approved order a native builder's turn runs in, and the work it does. Its lead, place and room are
/// another's: the order alone wakes nobody, and a wake alone runs none of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeOrder {
    /// The operator's local scope: the file the serving host was started with.
    pub scope: PathBuf,
    /// What the ordering lead asked, and the ticket the vault answered.
    pub dispatch: Dispatch,
    pub ticket: JobTicket,
    /// The unit the order's workload pins.
    pub spec: UnitSpec,
    /// The standing `resumed` note of the ordering place, and of the builder's own: ending either stops the turn.
    pub stops: Vec<(Place, Id)>,
    pub work: NativeWork,
}

/// The work of the order's task: one file of one worktree, checked by one command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeWork {
    /// Where the builder's plan and result notes are kept.
    pub place: Place,
    pub repo: PathBuf,
    pub base: String,
    pub branch: String,
    /// The one writable file, beneath `repo`.
    pub file: String,
    /// The task's done command and the last line it prints when the work is right.
    pub command: String,
    pub expect: String,
    pub route: String,
}

/// What the protected files of a native profile say, read again together: the same bytes the clock was armed with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NativeBinding {
    pub vault: String,
    pub place: Place,
    pub room: String,
    pub builder: String,
    pub carrier: String,
    pub seats: PathBuf,
    /// The builder's own key folder.
    pub key: PathBuf,
    pub resident: ResidentReference,
    pub assignment: Option<AssignmentReference>,
    pub order: Option<NativeOrder>,
    pub lead: Option<NativeLead>,
    /// What the due wake would run under. None at arming, and where a bound definition's list is read with the take.
    pub due: Option<Due>,
}

/// The entry a wake runs under, its model, and the longest its turn may take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Due {
    pub entry: String,
    pub model: String,
    pub deadline: Duration,
}

impl Due {
    /// What a wake that asks for the entry `requested` runs under, as far as the profile alone says it.
    pub(super) fn of(p: &Profile, requested: Option<String>, deadline_s: u64) -> Option<Self> {
        if p.definition.is_some() {
            return None;
        }
        Self::resolved(
            &super::definition::resolve(None, p.entries.as_deref(), requested),
            deadline_s,
        )
    }

    fn resolved(resolved: &ResolvedEntry, deadline_s: u64) -> Option<Self> {
        Some(Self {
            entry: resolved.start.entry.clone()?,
            model: resolved.start.model.clone()?,
            deadline: Duration::from_secs(deadline_s),
        })
    }
}

/// When the home side is asked for its proof.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The clock owns the vault's one store and is not armed yet.
    Arming,
    /// A wake is due and not taken.
    BeforeTake,
    /// The wake is taken and nothing is released to the builder yet.
    BeforeRelease,
}

type Fold = Vec<(NativeStep, Option<NativeState>)>;

/// Outcome of asking the clock's journal bridge to begin a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Begin {
    /// The permission was live (and in the expected lease, when checked) and the step was written.
    Begun,
    /// Refused because the permission was held (or crossed a hold since the supplied [`LeaseMark`]).
    Held,
    /// Refused because the permission had ended (stopped or past deadline).
    Ended,
    /// The permission was live, but the store refused the step (or the bridge was already closed).
    Refused,
}

enum Ask {
    Begin(Box<NativeStep>, Option<LeaseMark>, mpsc::Sender<Begin>),
    End(Box<NativeStep>, NativeState, mpsc::Sender<bool>),
    Fold(mpsc::Sender<Option<Fold>>),
}

/// The step journal of the running turn: the clock's own store, asked across the turn. A step is written before its
/// effect and its observation after it; once the turn is over nothing is written and every answer is no.
#[derive(Clone, Debug)]
pub struct Steps {
    asks: mpsc::Sender<Ask>,
}

impl std::fmt::Debug for Ask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ask")
    }
}

impl Steps {
    fn asked<T>(&self, ask: impl FnOnce(mpsc::Sender<T>) -> Ask) -> Option<T> {
        let (send, answer) = mpsc::channel();
        self.asks.send(ask(send)).ok()?;
        answer.recv().ok()
    }

    fn ask_begin(&self, step: &NativeStep, mark: Option<LeaseMark>) -> Begin {
        self.asked(|answer| Ask::Begin(Box::new(step.clone()), mark, answer))
            .unwrap_or(Begin::Refused)
    }

    /// Writes the intent of `step`. True: this caller alone may make its effect.
    pub fn begin(&self, step: &NativeStep) -> bool {
        self.ask_begin(step, None) == Begin::Begun
    }

    /// Writes the intent of `step` only if the permission is still live in `mark` (no hold since
    /// `mark` was taken), returning the exact reason if refused.
    pub fn try_begin_in(&self, step: &NativeStep, mark: LeaseMark) -> Begin {
        self.ask_begin(step, Some(mark))
    }

    /// Writes what became of `step`.
    pub fn end(&self, step: &NativeStep, state: NativeState) -> bool {
        self.asked(|answer| Ask::End(Box::new(step.clone()), state, answer))
            .unwrap_or(false)
    }

    /// The steps of this session in the order of their intents.
    pub fn fold(&self) -> Option<Fold> {
        self.asked(Ask::Fold).flatten()
    }

    /// Whether nobody can say what became of this session's last step: it was begun and no end of it is kept, or the
    /// journal does not answer.
    pub fn unsettled(&self) -> bool {
        self.fold()
            .is_none_or(|steps| steps.last().is_some_and(|(_, state)| state.is_none()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResidentReference {
    pub vault: String,
    pub place: Place,
    pub person: String,
    pub definition: String,
    pub version: u32,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssignmentReference {
    pub table: Place,
    pub task: String,
    pub builder: String,
    pub revision: u32,
    pub digest: String,
}

/// The standing of a native turn's permission at one instant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Within the current lease, before the deadline, and not stopped: may begin a new step.
    Live,
    /// The lease lapsed with nothing heard, before the deadline and not stopped: begins nothing new and holds.
    Held,
    /// Stopped by an ended wake, the host's stop, or the process's stop: permanently over.
    Revoked,
    /// Past the profile's deadline: permanently over.
    Deadline,
}

/// Identifies one continuous live lease (before any hold). Two checks with the same `LeaseMark`
/// and `Standing::Live` guarantee the permission did not enter `Standing::Held` in between.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeaseMark(u64);

/// What happened to a permission since a [`LeaseMark`] taken while it was live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Since {
    /// Still live in the very same lease (no hold occurred since the mark).
    Live,
    /// Currently held, or a hold occurred and already resumed since the mark.
    Held,
    /// Permanently over (stopped or past deadline).
    Ended,
}

#[derive(Debug)]
struct Lease {
    expires: Instant,
    cancelled: bool,
    /// Incremented every time a held permission recovers to `Standing::Live`.
    /// Never changes while continuously `Standing::Live`.
    epoch: u64,
}

#[derive(Debug)]
pub(super) struct PermissionState {
    deadline_at: Instant,
    lease: Mutex<Lease>,
    changed: Condvar,
    host_stop: Option<Arc<AtomicBool>>,
    /// What ended the permission, as it was first seen to end.
    ended: OnceLock<Ended>,
}

/// What ended a turn's permission, as it was first seen to end: one cause of a closed list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// A stop was heard: the wake or its profile is not what was won.
    Heard,
    /// The host's or the process's own stop.
    HostStopped,
    /// Nothing was heard for a whole lease: the last word that the wake stood was read at the door at `last_word`. A
    /// house turn ends so; a native one holds instead ([`Standing::Held`]), and its permission never ends so.
    Silent { last_word: Instant },
    /// The profile's deadline.
    Deadline,
    /// The clock took it back: it could not keep what it heard.
    Failed,
}

impl PermissionState {
    /// A native permission that ends at `deadline_at` at the latest, and holds once `expires` passes until a fresh
    /// word read after the lapse renews it, or a stop or deadline ends it.
    pub(super) fn new(
        deadline_at: Instant,
        expires: Instant,
        host_stop: Option<Arc<AtomicBool>>,
    ) -> Arc<Self> {
        Arc::new(Self {
            deadline_at,
            lease: Mutex::new(Lease {
                expires,
                cancelled: false,
                epoch: 0,
            }),
            changed: Condvar::new(),
            host_stop,
            ended: OnceLock::new(),
        })
    }

    /// Its standing at `now`. An end is kept as it is first seen: the host's or the process's stop, or the deadline; a
    /// cancel says its own cause before it is made ([`PermissionState::ends`]), and one that said none is the clock's.
    fn standing_in(&self, lease: &Lease, now: Instant) -> Standing {
        let host = STOP.load(Ordering::Acquire)
            || self
                .host_stop
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Acquire));
        let stopped = host || lease.cancelled;
        if stopped {
            self.ends(if host {
                Ended::HostStopped
            } else {
                Ended::Failed
            });
            Standing::Revoked
        } else if now >= self.deadline_at {
            self.ends(Ended::Deadline);
            Standing::Deadline
        } else if now < lease.expires {
            Standing::Live
        } else {
            Standing::Held
        }
    }

    /// `ended` ends the permission, unless it was seen to end before.
    fn ends(&self, ended: Ended) {
        let _ = self.ended.set(ended);
    }

    /// What ended the permission, as it was first seen to end; `None` while it is live or held.
    pub(super) fn ended(&self) -> Option<Ended> {
        match self.standing() {
            Standing::Live | Standing::Held => None,
            Standing::Revoked | Standing::Deadline => self.ended.get().copied(),
        }
    }

    fn standing_at(&self, now: Instant) -> Standing {
        let lease = self.lease.lock().unwrap();
        self.standing_in(&lease, now)
    }

    pub(super) fn standing(&self) -> Standing {
        let lease = self.lease.lock().unwrap();
        self.standing_in(&lease, Instant::now())
    }

    /// Permanently stops this permission and wakes any thread holding on it.
    pub(super) fn cancel(&self) {
        let mut lease = self.lease.lock().unwrap();
        lease.cancelled = true;
        self.changed.notify_all();
    }

    #[cfg(test)]
    fn renew_at(&self, stood_at: Instant, lease_len: Duration, now: Instant) -> bool {
        self.renew_in(&mut self.lease.lock().unwrap(), stood_at, lease_len, now)
    }

    /// The door read at `stood_at` that the wake stands, granting one `lease_len` from that read.
    /// While live, advances `expires` when `stood_at + lease_len` is later. While held after a lapse,
    /// renews only when the word was read at or after the lapse (`stood_at >= expires`) and its own
    /// lease is still live (`now < stood_at + lease_len`). A word read before the lapse that arrives
    /// late renews nothing, and a stopped or timed-out permission never comes back.
    fn renew_in(
        &self,
        lease: &mut Lease,
        stood_at: Instant,
        lease_len: Duration,
        now: Instant,
    ) -> bool {
        let new_expires = stood_at + lease_len;
        match self.standing_in(lease, now) {
            Standing::Revoked | Standing::Deadline => false,
            Standing::Live => {
                if new_expires > lease.expires {
                    lease.expires = new_expires;
                    true
                } else {
                    false
                }
            }
            Standing::Held => {
                if stood_at >= lease.expires && now < new_expires {
                    lease.expires = new_expires;
                    lease.epoch += 1;
                    self.changed.notify_all();
                    true
                } else {
                    false
                }
            }
        }
    }

    pub(super) fn renew(&self, stood_at: Instant, lease_len: Duration) -> bool {
        // Sample time under the same lock as a waiter: once it has seen Held, a
        // concurrent renewal cannot treat the old lease as continuously live.
        let mut lease = self.lease.lock().unwrap();
        self.renew_in(&mut lease, stood_at, lease_len, Instant::now())
    }

    pub(super) fn revoked(&self) -> bool {
        self.standing() == Standing::Revoked
    }

    pub(super) fn is_live(&self) -> bool {
        self.standing() == Standing::Live
    }

    pub(super) fn is_held(&self) -> bool {
        self.standing() == Standing::Held
    }

    pub(super) fn is_ended(&self) -> bool {
        matches!(self.standing(), Standing::Revoked | Standing::Deadline)
    }

    fn remaining_at(&self, now: Instant) -> Duration {
        match self.standing_at(now) {
            Standing::Revoked | Standing::Deadline => Duration::ZERO,
            Standing::Live | Standing::Held => self.deadline_at.saturating_duration_since(now),
        }
    }

    fn remaining(&self) -> Duration {
        self.remaining_at(Instant::now())
    }

    fn since_in(&self, lease: &Lease, mark: LeaseMark, now: Instant) -> Since {
        match self.standing_in(lease, now) {
            Standing::Revoked | Standing::Deadline => Since::Ended,
            Standing::Held => Since::Held,
            Standing::Live if lease.epoch != mark.0 => Since::Held,
            Standing::Live => Since::Live,
        }
    }

    fn since(&self, mark: LeaseMark) -> Since {
        let lease = self.lease.lock().unwrap();
        self.since_in(&lease, mark, Instant::now())
    }

    fn wait_live_mark(&self) -> Option<LeaseMark> {
        let mut lease = self.lease.lock().unwrap();
        loop {
            let now = Instant::now();
            match self.standing_in(&lease, now) {
                Standing::Live => return Some(LeaseMark(lease.epoch)),
                Standing::Revoked | Standing::Deadline => return None,
                Standing::Held => {
                    let left = self.deadline_at.saturating_duration_since(now);
                    let (guard, _) = self
                        .changed
                        .wait_timeout(lease, left.min(HOLD_LOOK))
                        .unwrap();
                    lease = guard;
                }
            }
        }
    }

    /// Waits while this permission is held until a fresh word after the lapse makes it live (`true`)
    /// or a stop or deadline ends it (`false`).
    pub(super) fn wait_live(&self) -> bool {
        self.wait_live_mark().is_some()
    }
}

#[derive(Clone, Debug)]
pub struct Permission {
    state: Arc<PermissionState>,
}

impl Permission {
    pub fn standing(&self) -> Standing {
        self.state.standing()
    }

    pub fn is_live(&self) -> bool {
        self.state.is_live()
    }

    pub fn is_held(&self) -> bool {
        self.state.is_held()
    }

    pub fn revoked(&self) -> bool {
        self.state.revoked()
    }

    pub fn is_ended(&self) -> bool {
        self.state.is_ended()
    }

    pub fn remaining(&self) -> Duration {
        self.state.remaining()
    }

    pub fn wait_live(&self) -> bool {
        self.state.wait_live()
    }

    /// Wait through a hold. The returned mark also detects a hold that ends before the next check.
    pub fn wait_live_mark(&self) -> Option<LeaseMark> {
        self.state.wait_live_mark()
    }

    pub fn since(&self, mark: LeaseMark) -> Since {
        self.state.since(mark)
    }

    /// What ended the permission, as the clock first saw it end; `None` while it is live or held.
    pub fn ended(&self) -> Option<Ended> {
        self.state.ended()
    }
}

#[derive(Clone, Debug)]
pub struct Delivery {
    pub session: String,
    pub receipt: String,
    pub takes: u64,
    pub requested: Option<String>,
    pub entry: String,
    pub model: String,
    pub default_reason: Option<String>,
    pub when_lines: Vec<String>,
    pub default_notice: Option<String>,
    pub carried_holds: Vec<String>,
    pub task: String,
    pub deadline: Duration,
    pub permission: Permission,
    pub binding: Arc<NativeBinding>,
    pub steps: Steps,
}

/// How a turn ended. One that did not end whole names one cause of a closed list, and its record names it the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Complete {
        turn: String,
    },
    Success,
    /// A stop that was heard, and nothing else: the Owner's pause, or the wake or the profile not what was won.
    Stopped,
    /// The profile's deadline.
    Deadline,
    /// The host's or the process's own stop.
    HostStopped,
    /// The lease lapsed with nothing heard: the time since the last word read at the door.
    Silent {
        since_last_word_ms: u64,
    },
    /// The order's unit ended, with the unit's own word where it has one.
    UnitEnded {
        word: Option<String>,
    },
    Failed {
        code: Option<i32>,
    },
    /// Nobody can say what became of the turn's last step: the one end the journal takes while that step is open.
    Unknown,
}

pub struct NativeHost<'a> {
    pub deliver: &'a mut (dyn FnMut(Delivery) -> Outcome + 'a),
    pub stop: Option<Arc<AtomicBool>>,
    /// The home side's own proof of the profile's people and work; none: the clock's checks stand alone.
    prove: Option<&'a mut Prove<'a>>,
    release_budget: Option<Duration>,
}

type Prove<'a> = dyn FnMut(Stage, &NativeBinding) -> bool + 'a;

impl<'a> NativeHost<'a> {
    pub fn new(deliver: &'a mut (dyn FnMut(Delivery) -> Outcome + 'a)) -> Self {
        Self {
            deliver,
            stop: None,
            prove: None,
            release_budget: None,
        }
    }

    /// This host, asking `prove` at each [`Stage`]: what it does not prove is neither armed, taken nor released.
    pub fn with_proof(
        mut self,
        prove: &'a mut (dyn FnMut(Stage, &NativeBinding) -> bool + 'a),
    ) -> Self {
        self.prove = Some(prove);
        self
    }

    /// Override how old the pre-release word may be after `start_with` before closing as `stopped-before-run`.
    pub fn with_release_budget(mut self, budget: Duration) -> Self {
        self.release_budget = Some(budget);
        self
    }

    pub(super) fn proves(
        &mut self,
        stage: Stage,
        p: &Profile,
        due: Option<Due>,
    ) -> ClockResult<bool> {
        let Some(prove) = &mut self.prove else {
            return Ok(true);
        };
        let bound = NativeBinding { due, ..binding(p)? };
        Ok(prove(stage, &bound))
    }

    pub fn with_stop(
        deliver: &'a mut (dyn FnMut(Delivery) -> Outcome + 'a),
        stop: Arc<AtomicBool>,
    ) -> Self {
        Self {
            deliver,
            stop: Some(stop),
            prove: None,
            release_budget: None,
        }
    }
}

thread_local! {
    static HOST_STOP: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

pub(super) fn host_stopping() -> bool {
    HOST_STOP.with(|cell| {
        cell.borrow()
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
    })
}

pub(super) struct HostStopGuard {
    previous: Option<Arc<AtomicBool>>,
}

impl HostStopGuard {
    pub(super) fn push(stop: Option<Arc<AtomicBool>>) -> Self {
        let previous = HOST_STOP.with(|cell| cell.replace(stop));
        Self { previous }
    }
}

impl Drop for HostStopGuard {
    fn drop(&mut self) {
        HOST_STOP.with(|cell| {
            cell.replace(self.previous.take());
        });
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ValidatedNative {
    reference: NativeReference,
    ticket_canon: PathBuf,
    ticket_id: (u64, u64),
    ticket_digest: [u8; 32],
    resident_canon: PathBuf,
    resident_id: (u64, u64),
    resident_digest: [u8; 32],
    assignment: Option<(PathBuf, (u64, u64), [u8; 32])>,
    order: Option<(PathBuf, (u64, u64), [u8; 32])>,
    lead: Option<(PathBuf, (u64, u64), [u8; 32])>,
}

struct ProtectedFile {
    canon: PathBuf,
    dev: u64,
    ino: u64,
    bytes: Vec<u8>,
    digest: [u8; 32],
}

fn is_lower_hex_64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn forbidden_roots(p: &Profile) -> ClockResult<Vec<PathBuf>> {
    let mut roots = p
        .folders()
        .map(|dir| canon_profile(dir))
        .collect::<ClockResult<Vec<_>>>()?;
    if let Some(home_os) = env::var_os("HOME") {
        let home_path = PathBuf::from(home_os);
        if let Ok(home_canon) = home_path.canonicalize() {
            let clock_root = home_canon.join(".oneiron").join("clock");
            let clock_state = clock_root.join(&p.vault).join(p.place.world.to_hex());
            roots.push(clock_root);
            roots.push(clock_state);
        }
    }
    Ok(roots)
}

fn read_protected_file(path: &Path, roots: &[PathBuf]) -> ClockResult<ProtectedFile> {
    valid(!path.as_os_str().is_empty())?;
    valid(path.is_absolute())?;
    valid(!path.components().any(|c| matches!(c, Component::ParentDir)))?;
    let name = path.file_name().ok_or(InvalidProfile)?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or(InvalidProfile)?;
    let euid = current_euid();
    let pmeta = fs::symlink_metadata(parent).map_err(|_| InvalidProfile)?;
    valid(pmeta.is_dir() && pmeta.uid() == euid && pmeta.mode() & 0o022 == 0)?;
    let parent_canon = parent.canonicalize().map_err(|_| InvalidProfile)?;
    check_ancestors(&parent_canon, InvalidProfile)?;
    check_ancestors(parent, InvalidProfile)?;
    let meta = fs::symlink_metadata(path).map_err(|_| InvalidProfile)?;
    valid(
        meta.is_file()
            && meta.len() <= MAX_NATIVE_BYTES
            && meta.nlink() == 1
            && meta.uid() == euid
            && meta.mode() & 0o022 == 0,
    )?;
    let canon = parent_canon.join(name);
    for root in roots {
        valid(disjoint(&canon, root))?;
    }
    let file = File::open(&canon).map_err(|_| InvalidProfile)?;
    let fmeta = file.metadata().map_err(|_| InvalidProfile)?;
    valid(
        fmeta.is_file()
            && fmeta.dev() == meta.dev()
            && fmeta.ino() == meta.ino()
            && fmeta.len() <= MAX_NATIVE_BYTES
            && fmeta.nlink() == 1
            && fmeta.uid() == euid
            && fmeta.mode() & 0o022 == 0,
    )?;
    let mut bytes = Vec::new();
    file.take(MAX_NATIVE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| InvalidProfile)?;
    valid(bytes.len() as u64 <= MAX_NATIVE_BYTES)?;
    let digest = file_hash(&bytes);
    Ok(ProtectedFile {
        canon,
        dev: fmeta.dev(),
        ino: fmeta.ino(),
        bytes,
        digest,
    })
}

/// The ticket's own two files: the order, and what a lead's turns run on.
fn validate_ticket(p: &Profile, bytes: &[u8]) -> ClockResult<(Option<PathBuf>, Option<PathBuf>)> {
    let entries = p.entries.as_deref().ok_or(InvalidProfile)?;
    valid(!entries.is_empty())?;
    let raw = json_bytes(bytes)?;
    let ticket: NativeTicket = serde_json::from_value(raw.clone()).map_err(|_| InvalidProfile)?;
    valid(raw["place"] == json!(ticket.place))?;
    valid(
        ticket.vault == p.vault
            && ticket.place == p.place
            && ticket.room == p.room
            && ticket.lead == p.lead
            && ticket.carrier == p.carrier,
    )?;
    valid(ticket.role == "native")?;
    valid(
        ticket.entries.len() == entries.len()
            && ticket
                .entries
                .iter()
                .zip(entries)
                .all(|(name, entry)| name == &entry.name),
    )?;
    // One wake is a builder's or a lead's, never both.
    valid(ticket.order.is_none() || ticket.turns.is_none())?;
    Ok((ticket.order, ticket.turns))
}

/// The lead's own file: it says all a turn needs, and each order in it is this lead's own, at its place and in its room.
fn validate_lead(p: &Profile, bytes: &[u8]) -> ClockResult<()> {
    let lead: NativeLead =
        serde_json::from_value(json_bytes(bytes)?).map_err(|_| InvalidProfile)?;
    valid(lead.scope.is_absolute() && lead.state.is_absolute())?;
    valid(!lead.role.trim().is_empty() && !lead.need.trim().is_empty())?;
    valid(lead.orders.iter().all(|(name, order)| {
        !name.trim().is_empty()
            && order.target.lead.to_hex() == p.lead
            && order.target.room.to_hex() == p.room
            && order.target.place == p.place
    }))
}

/// The order is of the very assignment the profile names, approved by another lead in another place and room, and
/// is stopped from both places.
fn validate_order(
    p: &Profile,
    assignment: Option<&AssignmentReference>,
    bytes: &[u8],
) -> ClockResult<()> {
    let order: NativeOrder =
        serde_json::from_value(json_bytes(bytes)?).map_err(|_| InvalidProfile)?;
    let assigned = assignment.ok_or(InvalidProfile)?;
    let (ticket, path) = (&order.ticket, &order.ticket.target);
    valid(
        path.room.to_hex() != p.room
            && path.lead.to_hex() != p.lead
            && ticket.assignment.to.to_hex() == p.lead,
    )?;
    valid(
        ticket.assignment.place == assigned.table
            && ticket.assignment.task.to_hex() == assigned.task
            && ticket.assignment.revision == assigned.revision
            && core_base::hex::encode(&ticket.assignment.digest) == assigned.digest,
    )?;
    // One stop at the ordering place, and one more: the resident's own place, or a control place of the Owner's when
    // both rooms lie in one.
    let stopped: BTreeSet<Place> = order.stops.iter().map(|(place, _)| *place).collect();
    valid(order.stops.len() == 2 && stopped.len() == 2)?;
    valid(stopped.is_superset(&BTreeSet::from([path.place, p.place])))?;
    let work = &order.work;
    valid(order.scope.is_absolute() && work.repo.is_absolute())?;
    valid(
        [
            &work.base,
            &work.branch,
            &work.file,
            &work.command,
            &work.expect,
        ]
        .into_iter()
        .all(|word| !word.trim().is_empty()),
    )?;
    valid(crate::detached::is_plain_rel(&work.file))
}

fn validate_resident(p: &Profile, bytes: &[u8]) -> ClockResult<()> {
    let raw = json_bytes(bytes)?;
    let resident: ResidentReference =
        serde_json::from_value(raw.clone()).map_err(|_| InvalidProfile)?;
    valid(raw["place"] == json!(resident.place))?;
    valid(resident.vault == p.vault && resident.place == p.place)?;
    valid(resident.person == p.lead && resident.person != p.carrier)?;
    valid(id(&resident.definition))?;
    valid(resident.version >= 1)?;
    valid(is_lower_hex_64(&resident.digest))
}

fn validate_assignment(p: &Profile, bytes: &[u8]) -> ClockResult<()> {
    let raw = json_bytes(bytes)?;
    let assignment: AssignmentReference =
        serde_json::from_value(raw.clone()).map_err(|_| InvalidProfile)?;
    valid(raw["table"] == json!(assignment.table))?;
    if let Some(profile_table) = &p.table {
        valid(place(profile_table)? == assignment.table)?;
    }
    valid(id(&assignment.task))?;
    valid(assignment.builder == p.lead)?;
    valid(assignment.revision >= 1)?;
    valid(is_lower_hex_64(&assignment.digest))
}

fn check_made_identities(p: &Profile) -> ClockResult<()> {
    let lead_signer = OwnKey::open(&p.lead_key).map_err(|_| InvalidProfile)?;
    let carrier_signer = OwnKey::open(&p.carrier_key).map_err(|_| InvalidProfile)?;
    valid(lead_signer.public() != carrier_signer.public())?;
    let lead = p.made(&p.lead_key, &p.lead, "lead")?;
    let carrier = p.made(&p.carrier_key, &p.carrier, "carrier")?;
    valid(lead == carrier)?;
    let lead_made = canon_profile(&p.lead_key)?.with_added_extension("made");
    let carrier_made = canon_profile(&p.carrier_key)?.with_added_extension("made");
    let lead_meta = fs::symlink_metadata(&lead_made).map_err(|_| InvalidProfile)?;
    let carrier_meta = fs::symlink_metadata(&carrier_made).map_err(|_| InvalidProfile)?;
    valid(
        lead_meta.is_file()
            && carrier_meta.is_file()
            && (lead_meta.dev(), lead_meta.ino()) != (carrier_meta.dev(), carrier_meta.ino()),
    )?;
    let lead_text = fs::read_to_string(&lead_made).map_err(|_| InvalidProfile)?;
    if let Some(k) = lead_text
        .lines()
        .rev()
        .filter_map(|line| line.split_once('='))
        .find_map(|(k, v)| (k == "key").then_some(v))
    {
        valid(parse_json(k)? == json!(lead_signer.public()))?;
    }
    Ok(())
}

fn check_made_if_present(p: &Profile) -> ClockResult<()> {
    let lead_key = canon_profile(&p.lead_key)?;
    let carrier_key = canon_profile(&p.carrier_key)?;
    if lead_key
        .with_added_extension("made")
        .symlink_metadata()
        .is_ok()
        || carrier_key
            .with_added_extension("made")
            .symlink_metadata()
            .is_ok()
        || lead_key
            .with_added_extension("removed")
            .symlink_metadata()
            .is_ok()
        || carrier_key
            .with_added_extension("removed")
            .symlink_metadata()
            .is_ok()
    {
        check_made_identities(p)?;
    }
    Ok(())
}

pub(super) fn validate(p: &Profile) -> ClockResult<Option<ValidatedNative>> {
    let Some(reference) = &p.native else {
        return Ok(None);
    };
    let entries = p.entries.as_deref().ok_or(InvalidProfile)?;
    valid(!entries.is_empty())?;
    if !p.inbox {
        check_made_if_present(p)?;
    }
    let roots = forbidden_roots(p)?;
    let ticket = read_protected_file(&reference.ticket, &roots)?;
    let resident = read_protected_file(&reference.resident, &roots)?;
    let mut seen_paths = BTreeSet::new();
    let mut seen_ids = BTreeSet::new();
    valid(seen_paths.insert(ticket.canon.clone()) && seen_ids.insert((ticket.dev, ticket.ino)))?;
    valid(
        seen_paths.insert(resident.canon.clone()) && seen_ids.insert((resident.dev, resident.ino)),
    )?;
    let (order, lead) = validate_ticket(p, &ticket.bytes)?;
    validate_resident(p, &resident.bytes)?;
    let mut assigned = None;
    let assignment = match &reference.assignment {
        Some(path) => {
            let file = read_protected_file(path, &roots)?;
            valid(seen_paths.insert(file.canon.clone()) && seen_ids.insert((file.dev, file.ino)))?;
            validate_assignment(p, &file.bytes)?;
            assigned = serde_json::from_slice(&file.bytes).ok();
            Some((file.canon, (file.dev, file.ino), file.digest))
        }
        None => None,
    };
    let order = match order {
        Some(path) => {
            let file = read_protected_file(&path, &roots)?;
            valid(seen_paths.insert(file.canon.clone()) && seen_ids.insert((file.dev, file.ino)))?;
            validate_order(p, assigned.as_ref(), &file.bytes)?;
            Some((file.canon, (file.dev, file.ino), file.digest))
        }
        None => None,
    };
    let lead = match lead {
        Some(path) => {
            valid(assignment.is_none())?;
            let file = read_protected_file(&path, &roots)?;
            valid(seen_paths.insert(file.canon.clone()) && seen_ids.insert((file.dev, file.ino)))?;
            validate_lead(p, &file.bytes)?;
            Some((file.canon, (file.dev, file.ino), file.digest))
        }
        None => None,
    };
    Ok(Some(ValidatedNative {
        reference: reference.clone(),
        ticket_canon: ticket.canon,
        ticket_id: (ticket.dev, ticket.ino),
        ticket_digest: ticket.digest,
        resident_canon: resident.canon,
        resident_id: (resident.dev, resident.ino),
        resident_digest: resident.digest,
        assignment,
        order,
        lead,
    }))
}

/// What the protected files say now, when they are the bytes the clock was armed with.
fn binding(p: &Profile) -> ClockResult<NativeBinding> {
    let pinned = p.validated_native.as_ref().ok_or(InvalidProfile)?;
    let roots = forbidden_roots(p)?;
    let read = |path: &Path, digest: &[u8; 32]| {
        let file = read_protected_file(path, &roots)?;
        valid(file.digest == *digest)?;
        Ok::<_, super::ClockError>(file.bytes)
    };
    let resident = read(&pinned.resident_canon, &pinned.resident_digest)?;
    let assignment = pinned
        .assignment
        .as_ref()
        .map(|(path, _, digest)| read(path, digest))
        .transpose()?;
    let order = pinned
        .order
        .as_ref()
        .map(|(path, _, digest)| read(path, digest))
        .transpose()?;
    let lead = pinned
        .lead
        .as_ref()
        .map(|(path, _, digest)| read(path, digest))
        .transpose()?;
    fn parsed<T: serde::de::DeserializeOwned>(bytes: Vec<u8>) -> ClockResult<T> {
        serde_json::from_slice(&bytes).map_err(|_| InvalidProfile)
    }
    Ok(NativeBinding {
        vault: p.vault.clone(),
        place: p.place,
        room: p.room.clone(),
        builder: p.lead.clone(),
        carrier: p.carrier.clone(),
        seats: p.seats.clone(),
        key: p.lead_key.clone(),
        resident: parsed(resident)?,
        assignment: assignment.map(parsed).transpose()?,
        order: order.map(parsed).transpose()?,
        lead: lead.map(parsed).transpose()?,
        due: None,
    })
}

pub(super) fn check_store_disjoint(p: &Profile, root: &Path, state: &Path) -> ClockResult<()> {
    let Some(pinned) = &p.validated_native else {
        return Err(InvalidProfile);
    };
    for path in std::iter::once(&pinned.ticket_canon)
        .chain(std::iter::once(&pinned.resident_canon))
        .chain(pinned.assignment.as_ref().map(|(p, _, _)| p))
        .chain(pinned.order.as_ref().map(|(p, _, _)| p))
        .chain(pinned.lead.as_ref().map(|(p, _, _)| p))
    {
        valid(disjoint(path, root) && disjoint(path, state))?;
    }
    Ok(())
}

pub(super) fn installed(p: &Profile) -> ClockResult<()> {
    let Some(pinned) = &p.validated_native else {
        return Err(InvalidProfile);
    };
    if !p.inbox {
        check_made_identities(p)?;
    }
    let fresh = validate(p)?.ok_or(InvalidProfile)?;
    valid(fresh == *pinned)
}

fn reject_role_or_vault_grants(grants: &[Value], lead: &str, carrier: &str) -> ClockResult<()> {
    let lead_holder = json!({"kind": "Person", "id": lead});
    let carrier_holder = json!({"kind": "Person", "id": carrier});
    for pair in grants {
        let Some([grant, state]) = pair.as_array().map(Vec::as_slice) else {
            return Err(InvalidProfile);
        };
        if state.as_str() != Some("Standing") {
            continue;
        }
        let holder = &grant["holder"];
        if *holder != lead_holder && *holder != carrier_holder {
            continue;
        }
        let role = grant.get("role").ok_or(InvalidProfile)?;
        let reach = grant.get("reach").ok_or(InvalidProfile)?;
        if !role.is_null() || *reach == json!("Vault") {
            return Err(InvalidProfile);
        }
    }
    Ok(())
}

fn evaluate_grants(grants: &[Value], lead: &str, carrier: &str, at: Place) -> ClockResult<()> {
    reject_role_or_vault_grants(grants, lead, carrier)?;
    let expected_reach = json!({"At": at});
    let lead_holder = json!({"kind": "Person", "id": lead});
    let carrier_holder = json!({"kind": "Person", "id": carrier});
    let mut lead_at_place = false;
    let mut carrier_at_place = false;
    for pair in grants {
        let Some([grant, state]) = pair.as_array().map(Vec::as_slice) else {
            return Err(InvalidProfile);
        };
        if state.as_str() != Some("Standing") {
            continue;
        }
        let holder = &grant["holder"];
        let reach = grant.get("reach").ok_or(InvalidProfile)?;
        if *reach == expected_reach {
            if *holder == lead_holder {
                lead_at_place = true;
            }
            if *holder == carrier_holder {
                carrier_at_place = true;
            }
        }
    }
    valid(lead_at_place && carrier_at_place)
}

/// The grants that the answer to `who`'s own call `name` shows; `None`: it was refused.
fn grants_in<'a>(
    p: &Profile,
    who: &str,
    name: &str,
    reply: &'a Value,
) -> ClockResult<Option<&'a [Value]>> {
    if reply["result"]["answer"] != "done" {
        check_refusal_actor(reply, who)?;
        return Ok(None);
    }
    let r = &reply["result"]["receipt"];
    let call = CallId::of(&[name.as_bytes()]);
    valid(
        r["actor"] == json!({"kind": "Person", "id": who})
            && r["verb"] == GRANTS
            && r["place"] == json!(p.place)
            && r["call"] == call.id().to_hex(),
    )?;
    let grants = reply["result"]["output"]["grants"].as_array();
    grants.map(|g| Some(&g[..])).ok_or(InvalidProfile)
}

/// What the vault shows a clock of its wake, and of what that rests on.
pub(super) struct Shown {
    /// When the host read it.
    pub(super) at: Instant,
    /// Whether the lead reads its room. The clock of a house asks that before a take, and not with its wake.
    pub(super) lead: bool,
    /// The wake, when it was asked for and is not taken.
    pub(super) wake: Option<super::Wake>,
}

/// Both at once: two lines wait at the door together, not one after the other.
fn at_once<A: Send, B>(a: impl FnOnce() -> A + Send, b: impl FnOnce() -> B) -> io::Result<(A, B)> {
    thread::scope(|scope| {
        let a = thread::Builder::new().spawn_scoped(scope, a)?;
        let b = b();
        let a = a.join().map_err(|_| io::Error::other("nobody asked"))?;
        Ok((a, b))
    })
}

/// When the host judged `answer`: it dates a receipt by the clock of the machine, which is this process's too. That is
/// no earlier than `asked`, when the answer was asked for, and `asked` is what counts where the date says nothing.
pub(super) fn judged(answer: &Value, asked: Instant) -> Instant {
    let at = answer["result"]["receipt"]["at"].as_u64();
    let at = at.and_then(|at| SystemTime::UNIX_EPOCH.checked_add(Duration::from_millis(at)));
    at.and_then(|at| SystemTime::now().duration_since(at).ok())
        .and_then(|ago| Instant::now().checked_sub(ago))
        .map_or(asked, |at| at.max(asked))
}

/// One question to the vault, ready to be asked: the lead's grants and its room, the carrier's grants and, when it is
/// asked for, the wake. The clock of a house asks for the wake alone.
struct Question {
    names: Vec<String>,
    calls: Vec<String>,
}

impl Question {
    /// Has it proved by the lead and the carrier at the door of `p`, which shows its side and its vault. A proof is
    /// good only at the host that it was asked of, so the answer is that host's.
    fn proved(p: &Profile, wake: bool) -> ClockResult<Self> {
        let proofs = |key: &Path, reads| {
            let key = OwnKey::open(key).map_err(|_| InvalidProfile)?;
            Ok::<_, super::ClockError>(fresh_proofs_as(&p.seats, &key, reads)?)
        };
        let the_wake = (READ, p.wake_args(None));
        if p.inbox {
            p.check_door()?;
            return Ok(Self::of(p, [the_wake], proofs(&p.lead_key, 1)?));
        }
        if p.native.is_none() {
            return Ok(Self::of(p, [the_wake], proofs(&p.carrier_key, 1)?));
        }
        let door = |method: &str| ask(&p.seats, method, &json!({}));
        let (proofs, side) = at_once(
            || {
                at_once(
                    || proofs(&p.lead_key, 2),
                    || proofs(&p.carrier_key, 1 + usize::from(wake)),
                )
            },
            || at_once(|| door("call"), || door("status")),
        )?;
        let (probe, status) = side?;
        valid(probe?["error"]["data"]["word"] == "host.door_not_the_owners_side")?;
        valid(status?["result"]["vault"] == p.vault)?;
        let (lead, carrier) = proofs?;
        // A read with no proof of its own is not asked: the wake stands last.
        let reads = [
            (GRANTS, Value::Null),
            (ROOM, p.room_args()),
            (GRANTS, Value::Null),
            the_wake,
        ];
        Ok(Self::of(p, reads, lead?.into_iter().chain(carrier?)))
    }

    /// These reads, each under the name that its proof is for.
    fn of(
        p: &Profile,
        reads: impl IntoIterator<Item = (&'static str, Value)>,
        proofs: impl IntoIterator<Item = (String, Value)>,
    ) -> Self {
        let (names, calls) = (reads.into_iter().zip(proofs))
            .map(|((verb, args), (name, proof))| {
                let call = json!({
                    "place": p.place, "verb": verb, "args": args, "call": &name, "as": proof,
                });
                (name, call.to_string())
            })
            .unzip();
        Self { names, calls }
    }

    /// Asks it, in one line at the door.
    fn shown(&self, p: &Profile) -> ClockResult<Shown> {
        let asked = Instant::now();
        let answers = ask_calls(&p.seats, &self.calls)?;
        let names = &self.names;
        if p.inbox {
            let wake = p.inbox_policy(&names[0], &answers[0])?;
            return Ok(Shown {
                at: judged(&answers[0], asked),
                lead: wake.is_some(),
                wake,
            });
        }
        if p.native.is_none() {
            return Ok(Shown {
                at: judged(&answers[0], asked),
                lead: true,
                wake: wake_of_a_house(p, &names[0], &answers[0])?,
            });
        }
        let grants = grants_in(p, &p.lead, &names[0], &answers[0])?.ok_or(InvalidProfile)?;
        evaluate_grants(grants, &p.lead, &p.carrier, p.place)?;
        if let Some(grants) = grants_in(p, &p.carrier, &names[2], &answers[2])? {
            reject_role_or_vault_grants(grants, &p.lead, &p.carrier)?;
        }
        let wake = match names.get(3) {
            Some(name) => match p.wake_reply(READ, name, &answers[3])? {
                Reply::Done(w, _) if !w.taken => Some(w),
                _ => None,
            },
            None => None,
        };
        Ok(Shown {
            at: judged(&answers[0], asked),
            lead: p.reads_room(&names[1], &answers[1])?,
            wake,
        })
    }
}

/// The wake in the answer to the question of a house's clock. A vault that refuses the carrier its read says that the
/// profile is not what was won. A host that does not know the challenge says nothing of the wake: the one that gave it
/// out is gone, and the next question is proved at its successor.
fn wake_of_a_house(p: &Profile, name: &str, answer: &Value) -> ClockResult<Option<super::Wake>> {
    match p.wake_reply(READ, name, answer)? {
        Reply::Done(w, _) if !w.taken => Ok(Some(w)),
        Reply::Refused if answer["error"]["data"]["word"] != BAD_PROOF.as_str() => {
            Err(InvalidProfile)
        }
        _ => Ok(None),
    }
}

/// Reads the door's side, its vault, the lead's and the carrier's grants, the lead's room and, when `wake` says so,
/// the wake.
pub(super) fn shown(p: &Profile, wake: bool) -> ClockResult<Shown> {
    Question::proved(p, wake)?.shown(p)
}

/// Keeps the permission of one turn while its wake stands.
pub(super) struct NativeWatch<'a> {
    pub(super) p: &'a Profile,
    pub(super) c: &'a Control,
    pub(super) store: Mutex<&'a mut Store>,
    pub(super) state: Arc<PermissionState>,
    pub(super) session: String,
    /// How long the permission outlives the last word that the wake stands.
    pub(super) lease: Duration,
}

/// How long the clock waits for an answer before it looks whether anybody still wants it.
const ANSWER_LOOK: Duration = Duration::from_millis(250);

/// How long the clock waits, with a wake taken and nothing released for it yet, to hear that the wake stands. What is
/// not released is lost, and an answer counts from when the host read it: it is as good after a long wait.
pub(super) const RELEASE_WAIT: Duration = Duration::from_secs(60);

/// What a clock hears of a wake it won.
pub(super) enum Heard {
    /// It stood at this moment.
    Stands(Instant, super::Wake),
    /// No answer yet, or one that says nothing of the wake. Another follows; a house turn ends with its lease, a native one holds.
    Nothing,
    /// The wake, its stop or its profile is not what was won.
    Ended,
}

/// The vault asked again and again whether a won wake stands, until nobody listens.
///
/// It is asked from a thread of its own, so that a slow answer holds up neither a stop nor the end of the turn. A host
/// does its own work between two looks at its door, and on a loaded machine that takes seconds: so a question is one
/// line, proved beside the one before it, and waits for that work once. There is one at a time, for a host that is slow
/// is not to be asked on top of that.
pub(super) struct Asked {
    told: mpsc::Receiver<ClockResult<Shown>>,
    /// Has the next question follow the one before it at once, and not a second after it.
    pub(super) sooner: mpsc::Sender<()>,
}

impl Asked {
    pub(super) fn of(p: &Profile) -> io::Result<Self> {
        let (tell, told) = mpsc::channel();
        let (sooner, wanted) = mpsc::channel();
        let p = p.clone();
        thread::Builder::new().spawn(move || {
            let mut question = Question::proved(&p, true);
            loop {
                let began = Instant::now();
                let shown = || question.and_then(|q| p.installed().and_then(|()| q.shown(&p)));
                let both = at_once(|| tell.send(shown()), || Question::proved(&p, true));
                let Ok((Ok(()), next)) = both else {
                    return;
                };
                question = next;
                let rest = SECOND.saturating_sub(began.elapsed());
                if wanted.recv_timeout(rest) == Err(mpsc::RecvTimeoutError::Disconnected) {
                    return;
                }
            }
        })?;
        Ok(Self { told, sooner })
    }

    pub(super) fn heard(&self, c: &Control) -> Heard {
        match self.told.recv_timeout(ANSWER_LOOK) {
            Ok(Ok(Shown {
                at,
                lead: true,
                wake: Some(w),
            })) => match w.live() {
                Some(now) if now.stop_revision == c.stop_revision => Heard::Stands(at, w),
                _ => Heard::Ended,
            },
            Ok(Err(InvalidProfile)) | Err(mpsc::RecvTimeoutError::Disconnected) => Heard::Ended,
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => Heard::Nothing,
        }
    }

    /// Whether the wake that was won still stands before anything is released for it: when it did, less than a lease
    /// ago. `None`: it does not, the clock stops, or nobody said so within `budget`.
    pub(super) fn stands(&self, c: &Control, budget: Duration) -> Option<Instant> {
        let began = Instant::now();
        while began.elapsed() < budget && !stopping() {
            match self.heard(c) {
                Heard::Stands(at, _) if at.elapsed() < LEASE => return Some(at),
                Heard::Ended => return None,
                // A word as old as that permits nothing any more: the next one may.
                Heard::Stands(..) | Heard::Nothing => {}
            }
        }
        None
    }
}

impl NativeWatch<'_> {
    /// Watches by what is `asked` from the moment that `recv` says so, until its sender is gone or the permission ends.
    /// Silence past the lease holds the turn rather than ending it; `monitor` keeps asking until a fresh word arrives
    /// after the lapse, `Ended` is heard, a stop is raised, or the deadline runs out.
    pub(super) fn monitor(&self, recv: mpsc::Receiver<()>, asked: Asked) -> io::Result<()> {
        if recv.recv().is_err() {
            return Ok(());
        }
        while recv.try_recv() == Err(mpsc::TryRecvError::Empty) && !self.state.is_ended() {
            let (at, w) = match asked.heard(self.c) {
                Heard::Stands(at, w) => (at, w),
                Heard::Nothing => continue,
                Heard::Ended => {
                    self.state.ends(Ended::Heard);
                    self.state.cancel();
                    return Ok(());
                }
            };
            if !self.state.renew(at, self.lease) {
                continue;
            }
            if let Some(req) = w.request(self.p, true) {
                let result = time().and_then(|now| self.store.lock().unwrap().admit(&req, now));
                if let Err(e) = result {
                    self.state.ends(Ended::Failed);
                    self.state.cancel();
                    return Err(e);
                }
            }
        }
        Ok(())
    }
}

fn bridge_begin(
    state: &PermissionState,
    store: &mut Store,
    step: &NativeStep,
    mark: Option<LeaseMark>,
) -> Begin {
    let since = match mark {
        Some(mark) => state.since(mark),
        None => match state.standing() {
            Standing::Live => Since::Live,
            Standing::Held => Since::Held,
            Standing::Revoked | Standing::Deadline => Since::Ended,
        },
    };
    match since {
        Since::Live => {
            if store.native_step(step, None).is_ok() {
                Begin::Begun
            } else {
                Begin::Refused
            }
        }
        Since::Held => Begin::Held,
        Since::Ended => Begin::Ended,
    }
}

impl NativeWatch<'_> {
    /// Answers the turn's asks of the journal until `over`: a step it still asks for before that is written, also
    /// when its permission went, so what an effect left behind is settled.
    fn bridge(&self, asks: mpsc::Receiver<Ask>, over: &AtomicBool) {
        loop {
            let ask = match asks.recv_timeout(BRIDGE_LOOK) {
                Ok(ask) => ask,
                Err(mpsc::RecvTimeoutError::Timeout) if !over.load(Ordering::Acquire) => continue,
                Err(_) => return,
            };
            let mut store = self.store.lock().unwrap();
            match ask {
                Ask::Begin(step, mark, answer) => {
                    let _ = answer.send(bridge_begin(&self.state, &mut store, &step, mark));
                }
                Ask::End(step, state, answer) => {
                    let proved = |kept: &NativeStep| Some((kept.clone(), state.clone()));
                    let _ = answer.send(store.native_step(&step, Some(&proved)).is_ok());
                }
                Ask::Fold(answer) => {
                    let _ = answer.send(store.native_fold(&self.p.lead, &self.session).ok());
                }
            }
        }
    }
}

fn is_valid_turn_token(turn: &str) -> bool {
    !turn.is_empty() && !turn.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn finish_native(
    store: &mut Store,
    session: &str,
    outcome: Outcome,
    elapsed: Duration,
) -> io::Result<()> {
    let elapsed_ms = Some(elapsed.as_millis() as u64);
    match outcome {
        Outcome::Complete { turn } if is_valid_turn_token(&turn) => {
            store.finish(session, "complete", Some(0), None, elapsed_ms, Some(&turn))
        }
        Outcome::Complete { .. } => store.finish(session, "failed", None, None, elapsed_ms, None),
        Outcome::Success => store.finish(session, "success", Some(0), None, elapsed_ms, None),
        Outcome::Stopped => store.finish(session, "stopped", None, None, elapsed_ms, None),
        Outcome::Deadline => store.finish(session, "deadline", None, None, elapsed_ms, None),
        Outcome::HostStopped => store.finish(session, "host_stopped", None, None, elapsed_ms, None),
        Outcome::Silent { since_last_word_ms } => {
            let beside = ("since_last_word_ms", json!(since_last_word_ms));
            store.finish_beside(
                session,
                "silent",
                None,
                None,
                elapsed_ms,
                None,
                Some(beside),
            )
        }
        Outcome::UnitEnded { word } => {
            let beside = ("word", json!(word));
            store.finish_beside(
                session,
                "unit_ended",
                None,
                None,
                elapsed_ms,
                None,
                Some(beside),
            )
        }
        Outcome::Failed { code } => store.finish(session, "failed", code, None, elapsed_ms, None),
        Outcome::Unknown => store.finish(session, "unknown", None, None, elapsed_ms, None),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    p: &Profile,
    store: &mut Store,
    req: &Request,
    c: &Control,
    receipt: &str,
    takes: u64,
    reason: &str,
    resolved: &ResolvedEntry,
    carried_holds: Vec<String>,
    host: &mut NativeHost<'_>,
) -> ClockResult<()> {
    let budget = host.release_budget.unwrap_or(LEASE);
    run_within(
        p,
        store,
        req,
        c,
        receipt,
        takes,
        reason,
        resolved,
        carried_holds,
        host,
        budget,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_within(
    p: &Profile,
    store: &mut Store,
    req: &Request,
    c: &Control,
    receipt: &str,
    takes: u64,
    reason: &str,
    resolved: &ResolvedEntry,
    carried_holds: Vec<String>,
    host: &mut NativeHost<'_>,
    release_budget: Duration,
) -> ClockResult<()> {
    valid(p.native.is_some())?;
    valid(p.entries.as_deref().is_some_and(|list| !list.is_empty()))?;
    let entry = resolved.start.entry.clone().ok_or(InvalidProfile)?;
    let model = resolved.start.model.clone().ok_or(InvalidProfile)?;
    // The lines of the list that was chosen from, then the notice when the choice was a default.
    let mut when_lines = resolved.opening_lines.clone();
    let default_notice = match resolved.start.default_reason {
        Some(_) => when_lines.pop(),
        None => None,
    };
    let deadline = Duration::from_secs(c.deadline_s);
    let host_stop = host.stop.clone();
    let bound = Arc::new(binding(p)?);
    let builder = bound.order.is_some();
    let due = Due::resolved(resolved, c.deadline_s);
    if !host.proves(Stage::BeforeRelease, p, due)? {
        store.close(&req.session, "stopped-before-run", None, None, None)?;
        return Ok(());
    }

    let asked = Asked::of(p)?;
    let Some(checked) = asked.stands(c, RELEASE_WAIT) else {
        store.close(&req.session, "stopped-before-run", None, None, None)?;
        return Ok(());
    };
    let at = Instant::now();
    store.start_with(&req.session, time()?, &resolved.start)?;
    if checked.elapsed() >= release_budget || stopping() {
        store.close(&req.session, "stopped-before-run", None, None, None)?;
        return Ok(());
    }

    let state = PermissionState::new(at + deadline, checked + LEASE, host_stop.clone());
    let (ask, asks) = mpsc::channel();
    let delivery = Delivery {
        session: req.session.clone(),
        receipt: receipt.to_owned(),
        takes,
        requested: resolved.start.requested.clone(),
        entry,
        model,
        default_reason: resolved.start.default_reason.clone(),
        when_lines,
        default_notice,
        carried_holds,
        task: reason.to_owned(),
        deadline,
        permission: Permission {
            state: Arc::clone(&state),
        },
        binding: bound,
        steps: Steps { asks: ask },
    };

    let watch = NativeWatch {
        p,
        c,
        store: Mutex::new(store),
        state: Arc::clone(&state),
        session: req.session.clone(),
        lease: LEASE,
    };
    let over = AtomicBool::new(false);
    let (outcome, elapsed, monitor_result) = thread::scope(|scope| {
        scope.spawn(|| watch.bridge(asks, &over));
        let (send, recv) = mpsc::channel();
        let monitor_stop = host_stop.clone();
        let worker = scope.spawn(|| {
            let _guard = HostStopGuard::push(monitor_stop);
            watch.monitor(recv, asked)
        });
        if send.send(()).is_err() {
            state.cancel();
            over.store(true, Ordering::Release);
            drop(send);
            let res = worker.join().unwrap();
            return (None, Duration::ZERO, res);
        }
        let outcome = (host.deliver)(delivery);
        over.store(true, Ordering::Release);
        let elapsed = at.elapsed();
        let live_at_end = state.is_live();
        state.cancel();
        drop(send);
        let res = worker.join().unwrap();
        (Some((outcome, live_at_end)), elapsed, res)
    });
    let store = watch.store.into_inner().unwrap();
    if let Err(e) = monitor_result {
        store.recover(None)?;
        return Err(e.into());
    }
    let Some((outcome, live_at_end)) = outcome else {
        store.close(&req.session, "stopped-before-run", None, None, None)?;
        return Ok(());
    };
    store.check()?;
    let swept = if live_at_end && !p.inbox {
        handoff::after_turn(p, store, c)
    } else {
        Ok(())
    };
    // A stopped builder has left its turn Incomplete, but is no longer working on it.
    // Only a recorded stop retires that opening; recovery after a lost clock cannot say so.
    let stopped = builder && matches!(outcome, Outcome::Stopped | Outcome::UnitEnded { .. });
    finish_native(store, &req.session, outcome, elapsed)?;
    if stopped
        && let Some((step, _)) = store.native_fold(&p.lead, &req.session)?.last()
        && let Some(turn) = &step.turn
    {
        crate::hook::close_open_turn(&p.lead_key, &req.session, &p.room, turn);
    }
    swept
}

#[cfg(test)]
mod tests {
    use super::super::record::{Decision, Time, create_dir};
    use super::*;
    use core_base::{Id, Purpose};

    fn id(tag: &str) -> Id {
        Id::of(Purpose::new("clock.native.test"), &[tag.as_bytes()])
    }

    /// A wake is won after `takes` others, and its turn is started as `session`.
    fn started(store: &mut Store, session: &str, takes: u64) {
        let now = || Time {
            elapsed_ms: takes * 3_600_000,
            wall_ms: takes * 3_600_000,
            boot_id: "boot".into(),
        };
        let request = Request {
            session: session.into(),
            call: format!("take-{session}"),
            lead: "lead".into(),
            carrier: "carrier".into(),
            due_token: "due".into(),
            reason: "check the ledger".into(),
            prior_takes: takes,
            gap_s: 1,
            per_hour: 1,
            busy: false,
        };
        assert_eq!(store.admit(&request, now()).unwrap(), Decision::Admit);
        let receipt = format!("receipt-{session}");
        store.won(session, takes + 1, &receipt, "due").unwrap();
        store.start(session, now()).unwrap();
    }

    /// While nobody can say what became of its last step a turn ends as unknown and as nothing else, and the next wake is
    /// taken after it.
    #[test]
    fn a_turn_with_an_open_step_ends_as_unknown_alone() {
        let root = tempfile::tempdir().unwrap();
        create_dir(&root.path().join("vault")).unwrap();
        let mut store = Store::open_clock(root.path(), "vault", "world", "room").unwrap();
        started(&mut store, "one", 0);
        let step = NativeStep {
            vault: "vault".into(),
            resident: "lead".into(),
            session: "one".into(),
            turn: Some("turn".into()),
            order: None,
            attempt: None,
            ordinal: 1,
            operation: "tool".into(),
            tool: Some("tasks.take".into()),
            input: [1; 32],
            policy: [2; 32],
            call: "native/one/1".into(),
            after: None,
        };
        store.native_step(&step, None).unwrap();
        let turn = "turn".to_string();
        for outcome in [
            Outcome::Complete { turn },
            Outcome::Success,
            Outcome::Stopped,
            Outcome::Deadline,
            Outcome::Failed { code: None },
        ] {
            let told = format!("{outcome:?}");
            let ended = finish_native(&mut store, "one", outcome, SECOND);
            assert!(ended.is_err(), "{told}");
        }
        finish_native(&mut store, "one", Outcome::Unknown, SECOND).unwrap();
        assert_eq!(store.events().last().unwrap()["outcome"], "unknown");
        started(&mut store, "two", 1);
    }

    /// A held permission is renewed only by a word read at or after the lapse whose own lease still lives.
    /// A word read before the lapse that arrives late renews nothing, even when its lease would still cover `now`.
    #[test]
    fn a_held_permission_is_renewed_only_by_a_word_after_the_lapse() {
        let base = Instant::now();
        let deadline = base + 60 * SECOND;
        let lapse = base + LEASE;

        // Held at `lapse + 2s`: a word read BEFORE the lapse (even with read + LEASE > now) renews nothing.
        let state = PermissionState::new(deadline, lapse, None);
        let after_lapse = lapse + 2 * SECOND;
        assert_eq!(state.standing_at(after_lapse), Standing::Held);
        assert!(!state.renew_at(base + 5 * SECOND, LEASE, after_lapse));
        assert_eq!(state.lease.lock().unwrap().expires, lapse);
        assert_eq!(state.standing_at(after_lapse), Standing::Held);

        // A word read after the lapse whose own lease already ran out renews nothing.
        let much_later = lapse + 25 * SECOND;
        assert!(!state.renew_at(lapse + SECOND, LEASE, much_later));
        assert_eq!(state.lease.lock().unwrap().expires, lapse);
        assert_eq!(state.standing_at(much_later), Standing::Held);

        // A word read after the lapse with a live lease makes the held permission live again.
        let fresh_read = lapse + SECOND;
        assert!(state.renew_at(fresh_read, LEASE, after_lapse));
        assert_eq!(state.lease.lock().unwrap().expires, fresh_read + LEASE);
        assert_eq!(state.standing_at(after_lapse), Standing::Live);

        // While live, an older word does not shrink `expires`, and a newer word advances it.
        assert!(!state.renew_at(base + 5 * SECOND, LEASE, after_lapse));
        assert_eq!(state.lease.lock().unwrap().expires, fresh_read + LEASE);
        let newer = lapse + 2 * SECOND;
        assert!(state.renew_at(newer, LEASE, after_lapse));
        assert_eq!(state.lease.lock().unwrap().expires, newer + LEASE);

        // Once cancelled or past the deadline, nothing renews it.
        state.cancel();
        assert!(!state.renew_at(newer + SECOND, LEASE, after_lapse));
        let timed_out = PermissionState::new(deadline, lapse, None);
        assert!(!timed_out.renew_at(deadline, LEASE, deadline));
    }

    // Guards against an assignment built by another person being accepted for the lead.
    #[test]
    fn an_assignment_built_by_another_person_is_not_accepted() {
        let lead = id("lead").to_hex();
        let place = Place::whole_world(id("world"));
        let table = json!(place);
        let profile: Profile = serde_json::from_value(json!({
            "vault": id("vault").to_hex(),
            "place": table,
            "room": id("room").to_hex(),
            "lead": lead,
            "carrier": id("carrier").to_hex(),
            "seats": "/seats",
            "carrier_key": "/carrier-key",
            "new": "/new",
            "lead_key": "/lead-key",
        }))
        .unwrap();
        let assignment = |builder: &str| {
            let value = json!({
                "table": table,
                "task": id("task").to_hex(),
                "builder": builder,
                "revision": 1,
                "digest": "a".repeat(64),
            });
            serde_json::to_vec(&value).unwrap()
        };
        assert!(validate_assignment(&profile, &assignment(&lead)).is_ok());
        assert!(validate_assignment(&profile, &assignment(&id("another").to_hex())).is_err());
    }

    /// The lead and the carrier each hold a Grant with no role at the place, and neither of them a role or a Grant of the
    /// whole vault that stands.
    #[test]
    fn grant_preflight_requires_role_free_standing_grants_at_place() {
        let (lead, carrier) = (id("lead").to_hex(), id("carrier").to_hex());
        let at = Place::whole_world(id("world"));
        let grant = |holder: &str, role: Value, reach: Value, state: &str| json!([{"holder": {"kind": "Person", "id": holder}, "role": role, "reach": reach}, state]);
        let here = || json!({"At": at});
        let both = [&lead, &carrier].map(|holder| grant(holder, Value::Null, here(), "Standing"));
        let member = |holder: &str, state| grant(holder, json!("member"), here(), state);
        for (more, holds) in [
            (vec![], true),
            (
                vec![
                    member(&lead, "Ended"),
                    member(&id("other").to_hex(), "Standing"),
                ],
                true,
            ),
            (vec![member(&lead, "Standing")], false),
            (vec![member(&carrier, "Standing")], false),
            (
                vec![grant(&carrier, Value::Null, json!("Vault"), "Standing")],
                false,
            ),
        ] {
            let grants = [&both[..], &more].concat();
            assert_eq!(
                evaluate_grants(&grants, &lead, &carrier, at).is_ok(),
                holds,
                "{more:?}"
            );
        }
        assert!(
            both.iter()
                .all(|one| evaluate_grants(&[one.clone()], &lead, &carrier, at).is_err())
        );
    }

    /// A native permission lives within its lease before its deadline and without a stop; holds (neither live nor
    /// ended) when its lease ran out before its deadline; and is over at its deadline or when it or its host was
    /// stopped, in a hold too.
    #[test]
    fn permission_state_obeys_liveness_and_revocation_laws() {
        STOP.store(false, Ordering::Release);
        let now = Instant::now();
        let (past, later) = (now - Duration::from_secs(1), now + Duration::from_secs(30));
        for (deadline_at, expires, cancelled, stopped, standing) in [
            (later, later, false, false, Standing::Live),
            (later, past, false, false, Standing::Held),
            (past, later, false, false, Standing::Deadline),
            (past, past, false, false, Standing::Deadline),
            (later, later, true, false, Standing::Revoked),
            (later, past, true, false, Standing::Revoked),
            (later, later, false, true, Standing::Revoked),
            (later, past, false, true, Standing::Revoked),
        ] {
            let state = PermissionState {
                deadline_at,
                lease: Mutex::new(Lease {
                    expires,
                    cancelled,
                    epoch: 0,
                }),
                changed: Condvar::new(),
                host_stop: Some(Arc::new(AtomicBool::new(stopped))),
                ended: OnceLock::new(),
            };
            let permission = Permission {
                state: Arc::new(state),
            };
            let live = standing == Standing::Live;
            let held = standing == Standing::Held;
            let revoked = standing == Standing::Revoked;
            let ended = matches!(standing, Standing::Revoked | Standing::Deadline);
            assert_eq!(
                (
                    permission.standing(),
                    permission.is_live(),
                    permission.is_held(),
                    permission.revoked(),
                    permission.is_ended(),
                ),
                (standing, live, held, revoked, ended)
            );
            assert_eq!(permission.remaining() > Duration::ZERO, !ended);
        }

        // wait_live wakes as soon as a fresh post-lapse word renews a held permission,
        // and ends immediately on cancel or deadline while held.
        let held = PermissionState::new(later, past, None);
        let perm = Permission {
            state: held.clone(),
        };
        thread::scope(|scope| {
            let waiter = scope.spawn(|| perm.wait_live());
            thread::sleep(Duration::from_millis(30));
            assert!(held.renew(Instant::now(), LEASE));
            assert!(waiter.join().unwrap());
        });

        let held_cancel = PermissionState::new(later, past, None);
        let perm = Permission {
            state: held_cancel.clone(),
        };
        thread::scope(|scope| {
            let waiter = scope.spawn(|| perm.wait_live());
            thread::sleep(Duration::from_millis(30));
            held_cancel.cancel();
            assert!(!waiter.join().unwrap());
            assert_eq!(perm.standing(), Standing::Revoked);
        });

        let held_deadline =
            PermissionState::new(Instant::now() + Duration::from_millis(60), past, None);
        let perm = Permission {
            state: held_deadline,
        };
        assert!(!perm.wait_live());
        assert_eq!(perm.standing(), Standing::Deadline);
    }

    proptest::proptest! {
        /// Across arbitrary sequences of time steps, door words (early, fresh, or stale), and stops,
        /// `PermissionState` upholds H1 (not live past lease), H2 (ended stays ended), H3 (a pre-lapse
        /// word arriving after lapse renews nothing), monotonicity of `expires`, and post-lapse recovery.
        #[test]
        fn permission_state_transitions_obey_hold_and_renewal_laws(
            deadline_ms in 1_000u64..60_000,
            lease_ms in 100u64..15_000,
            events in proptest::collection::vec(
                (0u64..8_000, 0u8..4, 0u64..20_000),
                1..40,
            )
        ) {
            STOP.store(false, Ordering::Release);
            let base = Instant::now();
            let lease_len = Duration::from_millis(lease_ms);
            let deadline = base + Duration::from_millis(deadline_ms);
            let host_stop = Arc::new(AtomicBool::new(false));
            let state = PermissionState::new(deadline, base + lease_len, Some(host_stop.clone()));
            let mut now = base;
            let mut stopped = false;
            let mut expires = base + lease_len;

            for (dt_ms, kind, read_ago_ms) in events {
                now += Duration::from_millis(dt_ms);
                let expected_standing = |now: Instant, expires: Instant, stopped: bool| {
                    if stopped {
                        Standing::Revoked
                    } else if now >= deadline {
                        Standing::Deadline
                    } else if now < expires {
                        Standing::Live
                    } else {
                        Standing::Held
                    }
                };
                proptest::prop_assert_eq!(
                    state.standing_at(now),
                    expected_standing(now, expires, stopped)
                );

                match kind {
                    0 | 1 => {
                        let read_at = now
                            .checked_sub(Duration::from_millis(read_ago_ms))
                            .unwrap_or(base);
                        let new_expires = read_at + lease_len;
                        let before = state.standing_at(now);
                        let renewed = state.renew_at(read_at, lease_len, now);
                        let should_renew = match before {
                            Standing::Revoked | Standing::Deadline => false,
                            Standing::Live => new_expires > expires,
                            Standing::Held => read_at >= expires && now < new_expires,
                        };
                        proptest::prop_assert_eq!(renewed, should_renew);
                        if should_renew {
                            proptest::prop_assert!(new_expires >= expires);
                            expires = new_expires;
                        }
                        proptest::prop_assert_eq!(state.lease.lock().unwrap().expires, expires);
                        proptest::prop_assert_eq!(
                            state.standing_at(now),
                            expected_standing(now, expires, stopped)
                        );
                    }
                    2 => {
                        state.cancel();
                        stopped = true;
                        proptest::prop_assert_eq!(state.standing_at(now), Standing::Revoked);
                    }
                    _ => {
                        host_stop.store(true, Ordering::Release);
                        stopped = true;
                        proptest::prop_assert_eq!(state.standing_at(now), Standing::Revoked);
                    }
                }
            }
        }

        /// Across arbitrary sequences of time steps, door words, and stops, `since_in(lease, mark, now)`
        /// is `Since::Live` iff the permission stayed continuously `Standing::Live` at every point
        /// from when `mark` was taken through `now`, `Since::Held` whenever currently held OR a
        /// hold occurred and already resumed in between, and `Since::Ended` iff revoked or past
        /// deadline.
        #[test]
        fn lease_mark_and_since_detect_every_hold_including_resumed_ones(
            deadline_ms in 2_000u64..60_000,
            lease_ms in 100u64..15_000,
            events in proptest::collection::vec(
                (0u64..8_000, 0u8..5, 0u64..20_000),
                1..40,
            )
        ) {
            STOP.store(false, Ordering::Release);
            let base = Instant::now();
            let lease_len = Duration::from_millis(lease_ms);
            let deadline = base + Duration::from_millis(deadline_ms);
            let host_stop = Arc::new(AtomicBool::new(false));
            let state = PermissionState::new(deadline, base + lease_len, Some(host_stop.clone()));
            let mut now = base;
            let mut mark = LeaseMark(0);
            let mut held_since_mark = false;

            for (dt_ms, kind, read_ago_ms) in events {
                now += Duration::from_millis(dt_ms);
                if state.standing_at(now) == Standing::Held {
                    held_since_mark = true;
                }
                match kind {
                    0 | 1 => {
                        let read_at = now
                            .checked_sub(Duration::from_millis(read_ago_ms))
                            .unwrap_or(base);
                        let _ = state.renew_at(read_at, lease_len, now);
                    }
                    2 => {
                        // Take a fresh mark whenever currently live.
                        let lease = state.lease.lock().unwrap();
                        if state.standing_in(&lease, now) == Standing::Live {
                            mark = LeaseMark(lease.epoch);
                            held_since_mark = false;
                        }
                    }
                    3 => state.cancel(),
                    _ => host_stop.store(true, Ordering::Release),
                }
                let standing = state.standing_at(now);
                if standing == Standing::Held {
                    held_since_mark = true;
                }
                let expected = match standing {
                    Standing::Revoked | Standing::Deadline => Since::Ended,
                    Standing::Held => Since::Held,
                    Standing::Live if held_since_mark => Since::Held,
                    Standing::Live => Since::Live,
                };
                let lease = state.lease.lock().unwrap();
                proptest::prop_assert_eq!(state.since_in(&lease, mark, now), expected);
            }
        }
    }

    /// Each end that is not whole is kept with its own word, and with a member beside it where it says more: the time
    /// since the last word of a lease that lapsed, and the word of an order's unit that ended. The next wake is taken
    /// after each of them.
    #[test]
    fn each_end_that_is_not_whole_is_kept_with_its_own_word() {
        let root = tempfile::tempdir().unwrap();
        create_dir(&root.path().join("vault")).unwrap();
        let mut store = Store::open_clock(root.path(), "vault", "world", "room").unwrap();
        let ends = [
            (Outcome::Stopped, "stopped", None),
            (Outcome::Deadline, "deadline", None),
            (Outcome::HostStopped, "host_stopped", None),
            (
                Outcome::Silent {
                    since_last_word_ms: 10_250,
                },
                "silent",
                Some(("since_last_word_ms", json!(10_250))),
            ),
            (
                Outcome::UnitEnded {
                    word: Some("exited".into()),
                },
                "unit_ended",
                Some(("word", json!("exited"))),
            ),
            (
                Outcome::UnitEnded { word: None },
                "unit_ended",
                Some(("word", Value::Null)),
            ),
            (Outcome::Failed { code: None }, "failed", None),
        ];
        for (takes, (outcome, word, beside)) in ends.into_iter().enumerate() {
            let session = format!("turn-{takes}");
            started(&mut store, &session, takes as u64);
            finish_native(&mut store, &session, outcome, SECOND).unwrap();
            let end = store.events().last().unwrap().clone();
            assert_eq!(
                (&end["session"], &end["outcome"]),
                (&json!(session), &json!(word))
            );
            // Each member stands beside the one word that has it, and beside no other.
            for member in ["since_last_word_ms", "word"] {
                let said = beside.as_ref().filter(|(beside, _)| *beside == member);
                assert_eq!(end.get(member), said.map(|(_, said)| said), "{end}");
            }
        }
        started(&mut store, "next", 7);
    }

    /// A permission keeps what ended it first, as it was first seen to end, and that alone: the host's stop, a stop that
    /// was heard, the clock's own cancel, or the deadline. What comes after does not take its place, and a hold is no
    /// end.
    #[test]
    fn a_permission_keeps_what_ended_it_first() {
        let now = Instant::now();
        let (later, past) = (now + 60 * SECOND, now.checked_sub(SECOND).unwrap());
        // Its lease lapsed with nothing heard: it holds, and that ends nothing. Then the host stops it in its hold.
        let stop = Arc::new(AtomicBool::new(false));
        let held = PermissionState::new(later, past, Some(stop.clone()));
        assert_eq!((held.standing(), held.ended()), (Standing::Held, None));
        stop.store(true, Ordering::Release);
        assert_eq!(held.standing(), Standing::Revoked);
        held.ends(Ended::Heard);
        held.cancel();
        assert_eq!(held.ended(), Some(Ended::HostStopped));

        // A stop that was heard is said before the cancel that makes it an end; the host's stop after it takes nothing.
        let stop = Arc::new(AtomicBool::new(false));
        let heard = PermissionState::new(later, later, Some(stop.clone()));
        heard.ends(Ended::Heard);
        assert_eq!((heard.standing(), heard.ended()), (Standing::Live, None));
        heard.cancel();
        stop.store(true, Ordering::Release);
        let seen = (heard.standing(), heard.ended());
        assert_eq!(seen, (Standing::Revoked, Some(Ended::Heard)));

        // A cancel that said no cause is the clock's own.
        let cancelled = PermissionState::new(later, later, None);
        cancelled.cancel();
        assert_eq!(cancelled.ended(), Some(Ended::Failed));

        // The deadline passed in a hold: that ended it, and a stop heard after that takes nothing.
        let due = PermissionState::new(past, past, None);
        let seen = (due.standing(), due.ended());
        assert_eq!(seen, (Standing::Deadline, Some(Ended::Deadline)));
        due.ends(Ended::Heard);
        due.cancel();
        let seen = (due.standing(), due.ended());
        assert_eq!(seen, (Standing::Revoked, Some(Ended::Deadline)));
    }
}
