//! Bounded local job execution scope on one enrolled home machine.
//!
//! Connects the linked home's `linux-scope.host` outside port to the durable local
//! [`job_journal::Journal`] under `state/journal`, [`host_job_unit::JobControl`] under
//! `state/units`, and checksummed atomic binary postcard receipts under `state/receipts.bin`.
//!
//! A scope installed with this node's own load reader ([`install_measured`], the program's way)
//! reports the reading as this machine and takes a fresh one under the journal's lock right before
//! a unit runs: a machine over the Owner's marks lets nothing go, and the order hears the word.
//! The same node lists the machine's cards (`cards`): the offer names them, and an attempt placed on
//! one runs in a unit that is given that card and no other. A scope without one offers no card.
//!
//! A trainer's workload runs here as the same unit: the offer names its form, and the meter and the
//! launch go by one translation of it ([`training`]).

mod cards;
pub mod measure;
pub mod training;

use crate::outside::job_journal::{
    self, Environment, Facts, Journal, Probe, Record, Request as JournalRequest, Resource,
    State as JournalState, UnitManager,
};
use crate::outside::peaks::CardWatch;
use core_base::fingerprint::{FileHasher, Id, Purpose};
use core_base::register::{Name, Refusal};
use core_gate::effect::{
    IntentKey, IntentOutcome, IntentState, LookUp, OutsidePort, RequestFrame, SendOutcome,
    WireRequest,
};
use core_gate::meter::{
    Admission, End as MeterEnd, Mode, Quote, Restriction, Scope as MeterScope, Stage as MeterStage,
};
use core_gate::types::{CallId, Clock, ReadState, ReceiptId, Times};
use core_gate::{Gate, commit, judge};
use core_line::{
    HeldFor, HoldRequest, HoldRow, HoldStage, IssuerRequest, LineId, LineRow, UnitClass,
};
use core_machine::MachineId;
use core_memory::Body as _;
use core_memory::shapes::{TABLE_ARCHIVED, TABLE_MARK};
use core_pack_api::decls::grant::{GrantBasis, Holder, HolderKind};
use core_pack_api::decls::setting::{AtPlace, SetBy, SettingPlace, SlotStanding, Value};
use core_pack_api::{
    ActContext, ActInput, ContentHash, FarAnswer, READ_ROSTER, RequestKey, ScopeRoster,
    ScopeRosterQuery,
};
use core_people::PersonId;
use core_rows::memory::{EntityBody, TABLE_ENTITY};
use core_rows::scope::{Moment, Place, Window};
use core_rows::store::{BlobHash, Row, RowKey, View};
use core_schedule::{DueKey, DueRow};
use core_secret::{KeyHandle, Keystore, PublicKey, PurposeSigner};
use host_job_unit::{
    Backend, Bounds, Cause, End as UnitEnd, Error as UnitError, JobControl, Request as UnitRequest,
};
use pack_budget_presets::{kinds as budget_kinds, limits_snapshot, policy};
use pack_gpu_jobs::declaration::defaults::OFFER_STALE_AFTER_MS;
use pack_gpu_jobs::fleet::admission::{
    self, AdmissionRecord, EffectiveMarks, Observations, VerifiedMark,
};
use pack_gpu_jobs::fleet::snapshot::{Load, Sample, Snapshot, Stamp};
use pack_gpu_jobs::fleet::switch as gpu_switch;
use pack_gpu_jobs::fleet::{self, STALE_AFTER_MS};
use pack_gpu_jobs::forms::{
    AttemptPhase, AttemptRef, AttemptRow, CancelRow, ChargeRef, CheckpointSeen, End as GpuEnd,
    EndEvidence, Finish, JobTicket, NETWORK_NONE, OrderRow, OrderState, OrderStateRow,
    OutputStored, PlacementRow, RanOn, RunningHere, ScopeFacts, ScopeKey, ScopeLaunch,
    ScopeLookedUp, ScopeOutput, ScopeOutputAsk, ScopeSignal, ScopeState, ScopeStop, ScopeTold,
    Signal, StopKind, Wait, WorkloadPin, WorkloadRow,
};
use pack_gpu_jobs::{
    fit, jobs as gpu_jobs, keys as gpu_keys, kinds as gpu_kinds, pin as gpu_pin, scope_bounds,
    stop as gpu_stop, verbs as gpu_verbs, words as gpu_words,
};
use pack_model_training::forms::{EVALUATION_SCOPE, JUDGED_SCOPE, TRAINER_SCOPE};
use rustix::fs::{CWD, FileType, Mode as FsMode, OFlags, Stat, fstat, openat};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::fd::OwnedFd;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::SystemTime;

/// The workload scope form name for bounded local Linux units.
pub const UNIT: Name = Name::new("linux-scope.form.unit");

const HOST_PORT: &str = "linux-scope.host";
const LAUNCH_OP: &str = "linux-scope.host.launch";
const PROVIDER_NAME: &str = "linux-scope";
const PURPOSE_NOT_SENT: Purpose = Purpose::new("host.local_scope.not_sent");
const LOCAL_SCOPE_INVALID: Name = Name::new("host.local_scope_invalid");
const METER_UNAVAILABLE: Name = Name::new("gate.meter_unavailable");
const METER_NO_ROOM: Name = Name::new("gate.meter_no_room");
const TABLE_GATE_METER: Name = Name::new("gate.meter");
const RECEIPTS_VERSION_V1: u32 = 1;
const RECEIPTS_VERSION_V2: u32 = 2;
const RECEIPTS_VERSION: u32 = 3;
const MIB: u64 = 1_048_576;

/// Local bounded unit descriptor carried inside `WorkloadPin.spec`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnitSpec {
    pub entry: String,
    pub pin: ContentHash,
    pub inputs: Vec<(String, ContentHash)>,
    pub tasks: u32,
    pub grace_ms: u64,
}

/// Protected operator configuration for one local bounded scope on this home host.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LocalScope {
    pub machine: Id,
    pub place: Place,
    pub room: Id,
    pub lead: Id,
    pub mirror: PathBuf,
    pub state: PathBuf,
    pub scratch: PathBuf,
    pub account: String,
    pub line: Id,
    pub unit: Name,
}

impl LocalScope {
    /// Warm inputs are named files in `state/cache` and the hashes of whole checkpoints the
    /// trainer kept. Hidden staging files and links are not inputs. Never read the weights to
    /// make an offer: the trainer verifies the bytes when showing them to a unit.
    fn warm_inputs(&self) -> Vec<String> {
        use rustix::fs::{AtFlags, Dir, statat};

        let mut names = BTreeSet::new();
        let how = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        for (folder, kept) in [("cache", false), ("train-kept/by-hash", true)] {
            let Some((parent, leaf)) = walk_no_symlink(&self.state, Path::new(folder)) else {
                continue;
            };
            let Ok(dir) = openat(&parent, leaf, how, FsMode::empty()) else {
                continue;
            };
            let Ok(entries) = Dir::read_from(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(name) = entry.file_name().to_str() else {
                    continue;
                };
                if name.starts_with('.') || kept && !core_base::hex::is_lower_hex(name, Some(64)) {
                    continue;
                }
                let Ok(stat) = statat(&dir, entry.file_name(), AtFlags::SYMLINK_NOFOLLOW) else {
                    continue;
                };
                if FileType::from_raw_mode(stat.st_mode as _) == FileType::RegularFile
                    && (!kept || stat.st_nlink == 1 && stat.st_mode & 0o777 == 0o444)
                {
                    names.insert(name.to_owned());
                }
            }
        }
        names.into_iter().collect()
    }

    /// To drain, publish the start time in Unix milliseconds in `state/drained_since` by
    /// rename. Remove it to resume. An unreadable marker must not reopen the machine.
    fn drained_since(&self) -> std::io::Result<Option<Moment>> {
        use std::io::ErrorKind;

        let marker = Path::new("drained_since");
        match fs::symlink_metadata(self.state.join(marker)) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
            // A decimal u64 with an optional line ending.
            Ok(meta) if meta.is_file() && meta.len() <= 22 => {}
            Ok(_) => return Err(ErrorKind::InvalidData.into()),
        }
        let bytes = read_regular_bytes(&self.state, marker).ok_or(ErrorKind::InvalidData)?;
        let text = std::str::from_utf8(&bytes).map_err(|_| ErrorKind::InvalidData)?;
        let at = text.trim().parse().map_err(|_| ErrorKind::InvalidData)?;
        Ok(Some(Moment(at)))
    }
}

/// Installs the private local-scope adapter for `linux-scope.host` on `opening`, with no reader of
/// this node's load. A machine no reading was ever stored of runs its units as before; one that
/// was measured once lets nothing go this way, for a reading that is missing never opens it. It
/// offers no card and no tool, and tells of no unit what it ran on.
pub fn install(
    opening: &mut crate::Opening,
    scope: LocalScope,
    backend: Arc<dyn Backend + Send + Sync>,
) -> Result<(), String> {
    install_with(opening, scope, backend, None).map(|_| ())
}

/// Installs the adapter as [`install`] does, with `node` to read this machine's own load: the
/// offer says so, the machine reports its readings under its own Grant for `gpu.machine.report`,
/// and no unit runs without a fresh reading within the Owner's marks. The offer also lists the
/// node's cards and tools.
pub fn install_measured(
    opening: &mut crate::Opening,
    scope: LocalScope,
    backend: Arc<dyn Backend + Send + Sync>,
    node: measure::Node,
) -> Result<(), String> {
    install_measured_with_leases(opening, scope, backend, node).map(|_| ())
}

/// Install the measured scope and share its admission and job journal with local CUDA workers.
pub fn install_measured_with_leases(
    opening: &mut crate::Opening,
    scope: LocalScope,
    backend: Arc<dyn Backend + Send + Sync>,
    node: measure::Node,
) -> Result<Arc<dyn crate::local_models::GpuLeases>, String> {
    Ok(install_with(opening, scope, backend, Some(node))?)
}

/// Installs the adapter as [`install`] does, or as [`install_measured`] does with a `node`, with `cards` as the watch
/// on the cards its training runs are on: a laboratory's stand-in for the cgroup tree and the cards' tool. Any other
/// scope watches by this machine's own.
pub fn install_watching(
    opening: &mut crate::Opening,
    scope: LocalScope,
    backend: Arc<dyn Backend + Send + Sync>,
    node: Option<measure::Node>,
    cards: CardWatch,
) -> Result<(), String> {
    let watches = CARD_WATCHES.get_or_init(Default::default);
    let mut watches = watches.lock().unwrap_or_else(PoisonError::into_inner);
    watches.insert(scope.state.clone(), cards);
    drop(watches);
    install_with(opening, scope, backend, node).map(|_| ())
}

/// The watch on the cards of each scope installed with one, by the scope's state folder. A port is made of fields an
/// older test names one by one, so the watch is found by the folder: a scope's own, else this machine's.
static CARD_WATCHES: OnceLock<Mutex<BTreeMap<PathBuf, CardWatch>>> = OnceLock::new();

fn card_watch(state: &Path) -> CardWatch {
    let watches = CARD_WATCHES.get_or_init(Default::default);
    let watches = watches.lock().unwrap_or_else(PoisonError::into_inner);
    let watch = watches.get(state).cloned();
    watch.unwrap_or_else(CardWatch::of_this_machine)
}

fn install_with(
    opening: &mut crate::Opening,
    scope: LocalScope,
    backend: Arc<dyn Backend + Send + Sync>,
    node: Option<measure::Node>,
) -> Result<Arc<LocalScopePort>, String> {
    validate_descriptor(&scope)?;
    let clock = opening.clock.clone();
    // A training run's take asks whether its attempts held their cards alone: this scope's word on its own attempts.
    let cards = Arc::new(training::CardsPort::at(scope.state.clone()));
    opening
        .ports
        .local
        .insert(pack_model_training::ports::CARDS, cards);
    let port = Arc::new(LocalScopePort::new(scope, backend, clock, node));
    opening
        .ports
        .outside
        .insert(Name::new(HOST_PORT), port.clone());
    Ok(port)
}

/// Exact structural and filesystem checks on `LocalScope` before opening the vault.
pub(crate) fn validate_descriptor(scope: &LocalScope) -> Result<(), String> {
    let roots = [
        ("mirror", scope.mirror.as_path()),
        ("state", scope.state.as_path()),
        ("scratch", scope.scratch.as_path()),
    ];
    let mut canonical = Vec::with_capacity(3);
    for (label, path) in roots {
        if !is_absolute_plain(path) {
            return Err(format!("LocalScope.{label} must be an absolute plain path"));
        }
        let meta = fs::symlink_metadata(path)
            .map_err(|e| format!("LocalScope.{label} does not exist: {e}"))?;
        if meta.file_type().is_symlink() || !meta.is_dir() {
            return Err(format!(
                "LocalScope.{label} must be an existing directory, not a symlink"
            ));
        }
        #[cfg(unix)]
        if matches!(label, "state" | "scratch") {
            use std::os::unix::fs::MetadataExt;
            if (meta.mode() & 0o077) != 0 {
                return Err(format!(
                    "LocalScope.{label} must have no access for group or others"
                ));
            }
        }
        let real = path
            .canonicalize()
            .map_err(|e| format!("LocalScope.{label} cannot be canonicalized: {e}"))?;
        canonical.push(real);
    }
    let raw = [
        scope.mirror.as_path(),
        scope.state.as_path(),
        scope.scratch.as_path(),
    ];
    let resolved = [
        canonical[0].as_path(),
        canonical[1].as_path(),
        canonical[2].as_path(),
    ];
    if !disjoint_three(&raw) || !disjoint_three(&resolved) {
        return Err("LocalScope mirror, state and scratch roots must be disjoint".into());
    }
    if !valid_account(&scope.account) {
        return Err("LocalScope.account must be a non-root local OS worker account name".into());
    }
    if scope.unit.as_str().trim().is_empty() {
        return Err("LocalScope.unit must not be empty".into());
    }
    Ok(())
}

pub(crate) fn is_plain(path: &Path) -> bool {
    let mut parts = path.components().peekable();
    parts.peek().is_some() && parts.all(|p| matches!(p, Component::Normal(_)))
}

fn is_absolute_plain(path: &Path) -> bool {
    path.strip_prefix("/").is_ok_and(is_plain)
}

fn disjoint_three(roots: &[&Path; 3]) -> bool {
    let apart = |a: &Path, b: &Path| !a.starts_with(b) && !b.starts_with(a);
    apart(roots[0], roots[1]) && apart(roots[0], roots[2]) && apart(roots[1], roots[2])
}

fn valid_account(name: &str) -> bool {
    let lead = name
        .bytes()
        .next()
        .is_some_and(|b| b.is_ascii_lowercase() || b == b'_');
    let word = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-';
    lead && name.len() <= 32 && name.bytes().all(word) && name != "root"
}

fn offered_bounds() -> Vec<Name> {
    vec![
        Name::new("gpu.require.tree_kill.kernel"),
        Name::new("gpu.require.cutoff_without_engine.kernel"),
        Name::new("gpu.require.emptiness.kernel"),
        Name::new("gpu.require.file_wall.kernel"),
        Name::new("gpu.require.own_account.kernel"),
        Name::new("gpu.require.closed_network.kernel"),
        Name::new("gpu.require.memory_cap.kernel"),
        Name::new("gpu.require.disk_cap.kernel"),
    ]
}

fn invalid_scope(why: impl Into<String>) -> Refusal {
    Refusal::new(LOCAL_SCOPE_INVALID, why)
}

fn meter_unavailable(why: impl Into<String>) -> Refusal {
    Refusal::new(METER_UNAVAILABLE, why)
}

fn meter_no_room(why: impl Into<String>) -> Refusal {
    Refusal::new(METER_NO_ROOM, why)
}

fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("local scope value encodes")
}

fn decode_exact<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    let (value, rest) = postcard::take_from_bytes(bytes).ok()?;
    rest.is_empty().then_some(value)
}

fn far_answer(status: u16, body: Vec<u8>) -> Vec<u8> {
    FarAnswer {
        status,
        body,
        headers: Vec::new(),
    }
    .encode()
}

pub(crate) fn gpu_part(kind: Name, order: Id, rest: &[u8]) -> RowKey {
    let mut key = order.to_stored().to_vec();
    key.push(b'/');
    key.extend_from_slice(rest);
    RowKey::new(kind, key)
}

fn gpu_parted(key: &[u8]) -> Option<(Id, &[u8])> {
    let (id, rest) = key.split_at_checked(33)?;
    Some((Id::from_stored(id)?, rest.strip_prefix(b"/")?))
}

#[derive(Serialize, Deserialize)]
pub(crate) struct StoredBinding {
    pub(crate) ticket: JobTicket,
    pub(crate) authorised_by: Id,
    pub(crate) placed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ObservedEnd {
    key: Id,
    unit: String,
    start: Moment,
    empty: Moment,
    cause: StoredCause,
    exit: Option<i32>,
    release: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum StoredCause {
    Exited,
    Cutoff,
    Stopped,
    Barred,
    /// The host failed to make or start the unit, and said why (`JobControl::failed`).
    Failed,
}

impl From<&UnitEnd> for ObservedEnd {
    fn from(end: &UnitEnd) -> Self {
        Self {
            key: end.key,
            unit: end.unit.clone(),
            start: end.start,
            empty: end.empty,
            cause: match end.cause {
                Cause::Exited => StoredCause::Exited,
                Cause::Cutoff => StoredCause::Cutoff,
                Cause::Stopped => StoredCause::Stopped,
                Cause::Barred => StoredCause::Barred,
                Cause::Failed => StoredCause::Failed,
            },
            exit: end.exit,
            release: end.release,
        }
    }
}

impl ObservedEnd {
    fn to_gpu_end(&self) -> GpuEnd {
        let cause = match self.cause {
            StoredCause::Exited => gpu_words::EXITED,
            StoredCause::Cutoff => gpu_words::TIME_LIMIT,
            StoredCause::Stopped => gpu_words::STOPPED,
            StoredCause::Barred | StoredCause::Failed => gpu_words::NEVER_STARTED,
        };
        GpuEnd {
            cause,
            occupied_ms: self.empty.0.saturating_sub(self.start.0),
            exit: self.exit,
            checkpoint: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct DetachedExpectation {
    ticket: Id,
    product: crate::detached::Product,
    deliverable: String,
    entry: String,
    entry_pin: ContentHash,
    inputs: Vec<(String, ContentHash)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct LegacyAttemptMetaV1 {
    order: Id,
    attempt: u16,
    cutoff_at: Moment,
    outputs: Vec<String>,
    observed_end: Option<ObservedEnd>,
    settlement_receipt: Option<Id>,
    forgotten: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct LegacyDurableState<M> {
    version: u32,
    receipts: BTreeMap<(Id, String, Id), Vec<u8>>,
    by_request: BTreeMap<(Id, u32), Vec<u8>>,
    attempts: BTreeMap<Id, M>,
}

type LegacyDurableStateV1 = LegacyDurableState<LegacyAttemptMetaV1>;
type LegacyDurableStateV2 = LegacyDurableState<AttemptMeta>;

impl From<LegacyDurableStateV1> for DurableState {
    fn from(legacy: LegacyDurableStateV1) -> Self {
        Self {
            version: RECEIPTS_VERSION,
            receipts: legacy.receipts,
            by_request: legacy.by_request,
            signals: BTreeMap::new(),
            attempts: legacy
                .attempts
                .into_iter()
                .map(|(key, meta)| {
                    (
                        key,
                        AttemptMeta {
                            order: meta.order,
                            attempt: meta.attempt,
                            cutoff_at: meta.cutoff_at,
                            outputs: meta.outputs,
                            observed_end: meta.observed_end,
                            settlement_receipt: meta.settlement_receipt,
                            forgotten: meta.forgotten,
                            detached: None,
                            verified_outcome: None,
                        },
                    )
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct AttemptMeta {
    order: Id,
    attempt: u16,
    cutoff_at: Moment,
    outputs: Vec<String>,
    observed_end: Option<ObservedEnd>,
    settlement_receipt: Option<Id>,
    forgotten: bool,
    detached: Option<DetachedExpectation>,
    verified_outcome: Option<(String, String)>,
}

/// Durable binary postcard state stored under `LocalScope.state/receipts.bin`.
/// Never parsed as UTF-8; protected by a 32-byte ContentHash prefix and atomic rename.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct DurableState {
    version: u32,
    receipts: BTreeMap<(Id, String, Id), Vec<u8>>,
    by_request: BTreeMap<(Id, u32), Vec<u8>>,
    attempts: BTreeMap<Id, AttemptMeta>,
    /// Only delivered signals, by attempt and act. A receipt alone may say the unit was gone.
    #[serde(default)]
    signals: BTreeMap<(Id, Id), (Moment, Signal)>,
}

impl Default for DurableState {
    fn default() -> Self {
        Self {
            version: RECEIPTS_VERSION,
            receipts: BTreeMap::new(),
            by_request: BTreeMap::new(),
            attempts: BTreeMap::new(),
            signals: BTreeMap::new(),
        }
    }
}

impl DurableState {
    fn path(state_dir: &Path) -> PathBuf {
        state_dir.join("receipts.bin")
    }

    fn load(state_dir: &Path) -> Result<Self, Refusal> {
        let path = Self::path(state_dir);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => {
                return Err(invalid_scope(format!(
                    "cannot read local-scope receipts: {e}"
                )));
            }
        };
        let (digest, body) = bytes
            .split_first_chunk::<32>()
            .ok_or_else(|| invalid_scope("corrupt local-scope receipts: truncated header"))?;
        if ContentHash::of(body).0 != *digest {
            return Err(invalid_scope(
                "corrupt local-scope receipts: checksum mismatch",
            ));
        }
        let malformed = || invalid_scope("corrupt local-scope receipts: malformed postcard");
        let (version, _) = postcard::take_from_bytes::<u32>(body).map_err(|_| malformed())?;
        match version {
            RECEIPTS_VERSION => decode_exact::<Self>(body).ok_or_else(malformed),
            RECEIPTS_VERSION_V1 | RECEIPTS_VERSION_V2 => {
                // Postcard has no field names: serde(default) alone cannot read a missing tail.
                // V2 and the later V1 files both had detached attempts but no signals.
                if let Some(old) = decode_exact::<LegacyDurableStateV2>(body) {
                    return Ok(Self {
                        receipts: old.receipts,
                        by_request: old.by_request,
                        attempts: old.attempts,
                        ..Self::default()
                    });
                }
                if version == RECEIPTS_VERSION_V2 {
                    return Err(malformed());
                }
                if let Some(mut state) = decode_exact::<Self>(body) {
                    state.version = RECEIPTS_VERSION;
                    return Ok(state);
                }
                decode_exact::<LegacyDurableStateV1>(body)
                    .map(Self::from)
                    .ok_or_else(malformed)
            }
            other => Err(invalid_scope(format!(
                "unsupported local-scope receipts version {other}"
            ))),
        }
    }

    fn save(&self, state_dir: &Path) -> Result<(), String> {
        let body = encode(self);
        let digest = ContentHash::of(&body).0;
        let next = state_dir.join("receipts.bin.next");
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let mut file = opts
            .open(&next)
            .map_err(|e| format!("open receipts staging: {e}"))?;
        file.write_all(&digest)
            .and_then(|_| file.write_all(&body))
            .and_then(|_| file.sync_all())
            .map_err(|e| format!("write receipts staging: {e}"))?;
        fs::rename(&next, Self::path(state_dir)).map_err(|e| format!("rename receipts: {e}"))?;
        if let Ok(dir) = File::open(state_dir) {
            let _ = dir.sync_all();
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
struct VaultFacts {
    execution_on: bool,
    filled_by_linux_scope: bool,
    network_empty: bool,
    k1_resumed: bool,
    /// The Owner's wake clock as it is set, a map by exact place.
    wake_clock: Option<Value>,
    room_valid: bool,
    line_generation: Option<u64>,
    cancelled_orders: BTreeSet<Id>,
    /// The stop due now of each local placement whose order is cancelled, by `attempt_key`; `None` while the job
    /// still has the time to write its checkpoint. A cancelled order with no entry here is stopped at once.
    stops_due: BTreeMap<Id, Option<StopKind>>,
    /// Keyed by `attempt_key` -> `(order_id, attempt_n, ticket_deadline)`
    placements: BTreeMap<Id, (Id, u16, Option<Moment>)>,
    /// Local placement keys whose bound `JobTicket` satisfies all local-scope constraints.
    valid_bindings: BTreeSet<Id>,
    /// Declared workload outputs per local placement `attempt_key` (used during crash recovery, and to tell what a
    /// unit on a rented box has written so far).
    placement_outputs: BTreeMap<Id, Vec<String>>,
    /// The local placements this machine has as a rented box: the box may go at any moment, so what such a unit writes
    /// is told while it runs.
    on_a_box: BTreeSet<Id>,
    /// Decoded `UnitSpec` per local placement `attempt_key` (used during detached crash recovery).
    placement_specs: BTreeMap<Id, UnitSpec>,
    /// Frozen `plan-v1:` tickets for local placements, keyed by `attempt_key`.
    detached_tickets: BTreeMap<Id, JobTicket>,
    /// Attempt keys whose `plan-v1:` selection still validates live.
    detached_valid: BTreeSet<Id>,
    /// Attempt keys whose live return path and brief revisions stand for native launch.
    native_vault_valid: BTreeSet<Id>,
    /// Standing Owner `"resumed"` wake-pause note id per place.
    resumed_notes: BTreeMap<Place, Id>,
    /// Intent keys proved to have failed before send (`before_send: true`).
    before_send_failed: BTreeSet<IntentKey>,
    /// This machine's admission marks as the signed Settings say them now.
    marks: EffectiveMarks,
    /// Whether this machine was ever measured, so that a missing reading holds its units back.
    measured: bool,
}

/// The readings this start of the host tells the vault of: one generation, counted up.
struct Reports {
    membership: u64,
    boot: u64,
    seq: u64,
    /// When the last one was taken and whether it closed the machine.
    last: Option<(Moment, bool)>,
    /// The one this tick settled on, with the tick's clocks.
    next: Option<(Sample, Times)>,
}

impl Reports {
    /// The generation after every one the vault holds of `machine`: a reading of an earlier start
    /// is an old one.
    fn after(view: &dyn View, machine: Id) -> Self {
        let row = |kind| view.get(&RowKey::by_id(kind, machine));
        let told = row(fleet::PENDING).and_then(|row| row.read_in_form::<Sample>().ok());
        let head = row(fleet::HEAD).and_then(|row| row.read_in_form::<Snapshot>().ok());
        let stamps = told.map(|sample| sample.stamp).into_iter();
        let (membership, boot) = stamps
            .chain(head.map(|head| head.stamp))
            .fold((1, 0), |(membership, boot), stamp| {
                (stamp.membership.max(membership), stamp.boot.max(boot))
            });
        Self {
            membership,
            boot: boot.saturating_add(1),
            seq: 0,
            last: None,
            next: None,
        }
    }
}

struct Runtime {
    machine: MachineId,
    journal_dir: PathBuf,
    journal: Journal,
    job_control: JobControl,
    start_signer: PurposeSigner,
    stop_signer: PurposeSigner,
    durable: DurableState,
    facts: VaultFacts,
    reports: Reports,
    /// The strongest stop the backend took for each unit, and when. Not durable: after a restart a unit that is not
    /// empty is stopped anew, and an end no stop is known for is told without one.
    stops: BTreeMap<Id, StopPut>,
    /// What each unit on a rented box had written when it was last looked up. Not durable: it is read again.
    so_far: BTreeMap<Id, BTreeMap<String, SoFar>>,
}

/// An output of a unit that runs, and the length and the time of its file when it was read for it.
struct SoFar {
    file: (u64, Option<SystemTime>),
    output: ScopeOutput,
}

/// One stop the backend took for a unit. It is no proof that the unit is empty.
#[derive(Clone, Copy, Debug)]
struct StopPut {
    kind: StopKind,
    at: Moment,
}

/// Private local-scope host adapter wired into `Opening.ports.outside["linux-scope.host"]`.
struct LocalScopePort {
    scope: LocalScope,
    backend: Arc<dyn Backend + Send + Sync>,
    clock: Arc<dyn Clock + Send + Sync>,
    /// The reader of this node's load, when the scope was installed with one.
    node: Option<measure::Node>,
    runtime: Mutex<Option<Runtime>>,
}

impl LocalScopePort {
    fn new(
        scope: LocalScope,
        backend: Arc<dyn Backend + Send + Sync>,
        clock: Arc<dyn Clock + Send + Sync>,
        node: Option<measure::Node>,
    ) -> Self {
        Self {
            scope,
            backend,
            clock,
            node,
            runtime: Mutex::new(None),
        }
    }

    fn lock_runtime(&self) -> std::sync::MutexGuard<'_, Option<Runtime>> {
        self.runtime.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Validates `LocalScope` against the opened vault and initializes durable state.
    /// Allows a fresh vault before `line.open` or `scope.make_room` has run, while rejecting
    /// wrong machine identity, wrong existing line class/unit, wrong existing room/lead, or
    /// corrupt durable state before serving.
    fn bind_on_open(&self, read: &ReadState) -> Result<(), Refusal> {
        let actual_machine = read.machine;
        if self.scope.machine != actual_machine {
            return Err(invalid_scope(
                "LocalScope.machine does not match the installed machine",
            ));
        }
        // Line, room, K1 and policy authority are checked live at booking/launch time so
        // `Host::open` succeeds cleanly across fresh vaults, setup sequences, and restarts.
        self.hear_wait(read);
        self.hear_owner_readable(read);

        let journal_dir = self.scope.state.join("journal");
        let units_dir = self.scope.state.join("units");
        let signer_dir = self.scope.state.join("signer");
        ensure_protected_dir(&journal_dir)?;
        ensure_protected_dir(&units_dir)?;
        ensure_protected_dir(&signer_dir)?;

        let machine = MachineId(actual_machine);
        let journal = if journal_dir.join("owner").exists() {
            Journal::open(&journal_dir, machine)
        } else {
            Journal::init(&journal_dir, machine)
        }
        .map_err(|e| invalid_scope(format!("local-scope journal failed to open: {e:?}")))?;

        let job_control = JobControl::open(&units_dir).map_err(|e| {
            invalid_scope(format!("local-scope unit control failed to open: {e:?}"))
        })?;

        let (start_signer, stop_signer) = open_or_create_signers(&signer_dir)?;
        let durable = DurableState::load(&self.scope.state)?;
        let facts = collect_vault_facts(read, &self.scope, actual_machine);

        let mut rt = Runtime {
            machine,
            journal_dir,
            journal,
            job_control,
            start_signer,
            stop_signer,
            durable,
            facts,
            reports: Reports::after(&read.snapshot, actual_machine),
            stops: BTreeMap::new(),
            so_far: BTreeMap::new(),
        };
        if recover_missing_attempts(&mut rt) {
            let _ = rt.durable.save(&self.scope.state);
        }
        *self.lock_runtime() = Some(rt);
        Ok(())
    }

    /// How long the programs of this machine's cards and tools are waited for, as it is set now.
    fn hear_wait(&self, read: &ReadState) {
        if let Some(node) = &self.node {
            node.programs.hear_wait(read, read.machine);
        }
    }

    /// Extra host paths this machine's Owner named for every job unit's read-only view, as the
    /// Setting reads now (empty when unset or unreadable). Read by the unit's view and nothing else.
    fn hear_owner_readable(&self, read: &ReadState) {
        let paths = core_machine::unit_readable_paths_in_force(
            &read.snapshot,
            &read.tables.keys,
            &MachineId(read.machine),
        );
        self.backend.set_owner_readable(paths);
    }

    fn refresh_from_read(&self, read: &ReadState) {
        self.hear_wait(read);
        self.hear_owner_readable(read);
        let facts = collect_vault_facts(read, &self.scope, read.machine);
        if let Some(rt) = self.lock_runtime().as_mut() {
            rt.facts = facts;
            if recover_missing_attempts(rt) {
                let _ = rt.durable.save(&self.scope.state);
            }
        }
    }

    /// True while at least one local unit is still live (used to cap Host::run sleep to 1 s).
    fn has_live_units(&self) -> bool {
        let guard = self.lock_runtime();
        let Some(rt) = guard.as_ref() else {
            return false;
        };
        let mut keys: BTreeSet<Id> = rt.durable.attempts.keys().copied().collect();
        keys.extend(rt.facts.placements.keys().copied());
        keys.into_iter().any(|key| {
            let meta_allows = rt
                .durable
                .attempts
                .get(&key)
                .is_none_or(|meta| meta.observed_end.is_none() && !meta.forgotten);
            meta_allows
                && job_journal::committed(&rt.journal_dir, key)
                    .ok()
                    .flatten()
                    .is_some_and(|r| r.state != JournalState::Closed)
        })
    }

    /// Runs at the start of `Gate::tick`: refreshes vault facts, enforces active place pause and
    /// order cancellations by requesting the stops that are due (at once, but for a resumable job
    /// that still writes its checkpoint), and polls backend observations on live units. A stop the
    /// backend refused, a stronger one, and one whose grace passed with the unit still there are
    /// requested again.
    fn run_on_tick(&self, read: &ReadState) {
        self.hear_owner_readable(read);
        let facts = collect_vault_facts(read, &self.scope, read.machine);
        let mut guard = self.lock_runtime();
        let Some(rt) = guard.as_mut() else {
            return;
        };
        rt.facts = facts;
        let mut dirty = recover_missing_attempts(rt);
        let keys: Vec<Id> = rt.durable.attempts.keys().copied().collect();
        let paused = !rt.facts.k1_resumed;
        let native_state = crate::native_job::load_for_scope(&self.scope.state);
        for key in keys {
            let Some(meta) = rt.durable.attempts.get(&key).cloned() else {
                continue;
            };
            if meta.forgotten {
                continue;
            }
            let cancelled = rt.facts.cancelled_orders.contains(&meta.order);
            let paused = paused && !k1_stands(&rt.facts, &self.scope, key);
            let native_paused = match &native_state {
                Ok(state) => state.must_stop_on_tick(key, &rt.facts.resumed_notes),
                Err(_) => true,
            };
            let paused = (paused || native_paused).then_some(StopKind::Graceful);
            let asked = cancelled.then(|| match rt.facts.stops_due.get(&key) {
                Some(due) => *due,
                None => Some(StopKind::Graceful),
            });
            if let Some(kind) = paused.max(asked.flatten())
                && let Ok(Some(record)) = job_journal::committed(&rt.journal_dir, key)
                && matches!(
                    record.state,
                    JournalState::Intent | JournalState::Running | JournalState::Stopping
                )
            {
                let _ = put_stop(
                    rt,
                    self.backend.as_ref(),
                    self.clock.as_ref(),
                    &record,
                    kind,
                );
            }
            if meta.observed_end.is_none()
                && let Ok(Some(end)) = poll_unit_end(rt, self.backend.as_ref(), key)
            {
                if let Some(entry) = rt.durable.attempts.get_mut(&key) {
                    entry.observed_end = Some(ObservedEnd::from(&end));
                    dirty = true;
                }
            }
        }
        if dirty {
            let _ = rt.durable.save(&self.scope.state);
        }
        self.plan_report(read, rt);
    }

    /// Takes this tick's reading and settles whether the vault is told of it ([`measure::tells`]).
    fn plan_report(&self, read: &ReadState, rt: &mut Runtime) {
        let Some(node) = &self.node else {
            return;
        };
        if !rt.facts.execution_on || !rt.facts.filled_by_linux_scope {
            return;
        }
        let machine = self.scope.machine;
        let now = read.times.authority;
        let load = node.read(host_threads(), &held_here(rt));
        let runs = |job: Name| {
            let row = read.snapshot.get(&DueKey::new(job, None).row_key())?;
            Some(DueRow::from_row(&row)?.due_at() <= read.times.recording)
        };
        let tick = measure::Tick {
            now,
            observed: runs(fleet::OBSERVE),
            loops: runs(gpu_jobs::LOOP_PLACE) == Some(true)
                || runs(gpu_jobs::LOOP_SERVE) == Some(true),
            shut: start_barred(machine, Some(load.clone()), &rt.facts, now).is_some(),
            stale_after_ms: rt.facts.marks.stale_after_ms.value().unwrap_or(0),
        };
        let reports = &mut rt.reports;
        if measure::tells(reports.last, tick) {
            reports.seq += 1;
            reports.last = Some((now, tick.shut));
            let stamp = Stamp {
                machine,
                membership: reports.membership,
                boot: reports.boot,
                seq: reports.seq,
                at: now,
            };
            let probes = Vec::new();
            let sample = Sample {
                stamp,
                load,
                probes,
            };
            reports.next = Some((sample, read.times));
        }
    }

    /// Reports the reading this tick settled on, as this machine under its own Grant. Without that
    /// Grant the Gate refuses it, and the pack holds this machine's work back as unmeasured.
    fn report_reading(&self, gate: &mut Gate) {
        let next = self
            .lock_runtime()
            .as_mut()
            .and_then(|rt| rt.reports.next.take());
        let Some((sample, times)) = next else {
            return;
        };
        let stamp = &sample.stamp;
        let call_id = CallId::of(&[
            b"local_scope.machine.report",
            stamp.machine.as_bytes(),
            &stamp.boot.to_be_bytes(),
            &stamp.seq.to_be_bytes(),
            &stamp.at.0.to_be_bytes(),
        ]);
        if let Some(presented) = gate.present_machine_key(call_id, times) {
            let input = ActInput {
                args: encode(&sample),
                ..ActInput::default()
            }
            .encode();
            let _ = gate.call(
                core_gate::types::CallReq {
                    call: call_id,
                    verb: fleet::REPORT,
                    input,
                    presented,
                    for_whom: None,
                    place: self.scope.place,
                },
                times,
            );
        }
    }

    /// Reconciles metered leases against observed unit ends and proved pre-send losses.
    fn reconcile_meters(&self, gate: &mut Gate) {
        let now = self.clock.now();
        let (candidates, before_send_failed): (
            Vec<(Id, Option<ObservedEnd>)>,
            BTreeSet<IntentKey>,
        ) = {
            let mut guard = self.lock_runtime();
            let Some(rt) = guard.as_mut() else {
                return;
            };
            let mut dirty = recover_missing_attempts(rt);
            let mut keys: BTreeSet<Id> = rt.durable.attempts.keys().copied().collect();
            keys.extend(rt.facts.placements.keys().copied());
            for key in keys {
                let needs_poll = match rt.durable.attempts.get(&key) {
                    Some(m) => !m.forgotten && m.observed_end.is_none(),
                    None => {
                        job_journal::committed(&rt.journal_dir, key)
                            .ok()
                            .flatten()
                            .is_some()
                            || rt.job_control.end(key).ok().flatten().is_some()
                    }
                };
                if needs_poll && let Ok(Some(end)) = poll_unit_end(rt, self.backend.as_ref(), key) {
                    dirty |= recover_missing_attempt(rt, key);
                    if let Some(entry) = rt.durable.attempts.get_mut(&key) {
                        entry.observed_end = Some(ObservedEnd::from(&end));
                        dirty = true;
                    }
                }
            }
            if dirty {
                let _ = rt.durable.save(&self.scope.state);
            }
            let mut cands: Vec<(Id, Option<ObservedEnd>)> = rt
                .durable
                .attempts
                .iter()
                .filter(|(_, m)| m.settlement_receipt.is_none())
                .map(|(k, m)| (*k, m.observed_end.clone()))
                .collect();
            for &placement_key in rt.facts.placements.keys() {
                if !cands.iter().any(|(k, _)| *k == placement_key) {
                    let end = rt
                        .job_control
                        .end(placement_key)
                        .ok()
                        .flatten()
                        .map(|e| ObservedEnd::from(&e));
                    cands.push((placement_key, end));
                }
            }
            (cands, rt.facts.before_send_failed.clone())
        };

        let mut settled_updates: Vec<(Id, Id)> = Vec::new();
        for (key, maybe_end) in candidates {
            let Ok(Some(reading)) = gate.read_metered(key, now) else {
                continue;
            };
            if matches!(reading.stage, MeterStage::Settled | MeterStage::Returned) {
                continue;
            }
            // Case 1: Authenticated unit end observed -> settle measured exposure once.
            if let Some(end) = maybe_end
                && reading.stage == MeterStage::Accepted
                && end.empty <= now.authority
            {
                let meter_end = MeterEnd::Measured {
                    evidence: end.release,
                    start: end.start,
                    empty: end.empty,
                };
                if let Ok(receipt) = gate.finish_metered(&reading.admission.lease, &meter_end, now)
                {
                    settled_updates.push((key, receipt.id.0));
                }
                continue;
            }
            // Case 2: Proved pre-send refusal (`before_send: true`) and never in journal/units.
            if reading.stage != MeterStage::Accepted
                && let Some(evidence) =
                    proved_pre_send_loss(&before_send_failed, &reading.intents, &self.runtime, key)
            {
                let meter_end = MeterEnd::NotSent { evidence };
                if let Ok(receipt) = gate.finish_metered(&reading.admission.lease, &meter_end, now)
                {
                    settled_updates.push((key, receipt.id.0));
                }
            }
        }

        if !settled_updates.is_empty() {
            let mut guard = self.lock_runtime();
            if let Some(rt) = guard.as_mut() {
                for (key, receipt_id) in settled_updates {
                    if let Some(meta) = rt.durable.attempts.get_mut(&key) {
                        meta.settlement_receipt = Some(receipt_id);
                    }
                }
                let _ = rt.durable.save(&self.scope.state);
            }
        }

        self.reconcile_detached_results(gate, now);
    }

    /// Observes measured home cost and publishes the terminal `ResultRecord` for settled
    /// `plan-v1:` detached worker attempts as `Holder::machine(self.scope.machine)`.
    fn reconcile_detached_results(&self, gate: &mut Gate, now: core_gate::types::Times) {
        let detached_metas: Vec<(Id, AttemptMeta)> = {
            let guard = self.lock_runtime();
            let Some(rt) = guard.as_ref() else {
                return;
            };
            rt.durable
                .attempts
                .iter()
                .filter(|(_, m)| m.detached.is_some() && m.observed_end.is_some())
                .map(|(k, m)| (*k, m.clone()))
                .collect()
        };

        for (key, meta) in detached_metas {
            let Some(obs_end) = &meta.observed_end else {
                continue;
            };
            let Ok(Some(reading)) = gate.read_metered(key, now) else {
                continue;
            };
            if reading.stage != MeterStage::Settled {
                continue;
            }
            let Some(settlement_receipt) = reading.receipts.last().map(|r| r.id.0) else {
                continue;
            };

            let snapshot = gate.store_snapshot();
            let order = meta.order;
            let n = meta.attempt;
            let attempt_key_row = gpu_part(gpu_kinds::ATTEMPT, order, &n.to_be_bytes());
            let Some(attempt_row) = snapshot
                .get(&attempt_key_row)
                .and_then(|r| r.read_in_form::<AttemptRow>().ok())
            else {
                continue;
            };
            let Some(attempt_end) = attempt_row.end.clone() else {
                continue;
            };
            if attempt_row.phase != AttemptPhase::Ended {
                continue;
            }
            let Some(placement_row) = snapshot
                .get(&gpu_part(gpu_kinds::PLACEMENT, order, &n.to_be_bytes()))
                .and_then(|r| r.read_in_form::<PlacementRow>().ok())
            else {
                continue;
            };
            let Some(binding) = snapshot
                .get(&gpu_part(gpu_kinds::BINDING, order, &[]))
                .and_then(|r| r.read_in_form::<StoredBinding>().ok())
            else {
                continue;
            };

            // Step A: `gpu.result.observe` if Cost row does not yet exist.
            let cost_key = gpu_part(gpu_kinds::COST, order, &n.to_be_bytes());
            if snapshot.get(&cost_key).is_none() {
                let mut out_prefix = gpu_part(gpu_kinds::OUTPUT, order, &n.to_be_bytes()).key;
                out_prefix.push(b'/');
                let outputs: Vec<ScopeOutput> = snapshot
                    .scan(&gpu_kinds::OUTPUT, &out_prefix)
                    .into_iter()
                    .filter_map(|(raw_k, row)| {
                        let name =
                            String::from_utf8(raw_k.strip_prefix(out_prefix.as_slice())?.to_vec())
                                .ok()?;
                        let stored = row.read_in_form::<OutputStored>().ok()?;
                        if stored.refused.is_some() {
                            return None;
                        }
                        Some(ScopeOutput {
                            name,
                            hash: stored.hash,
                            bytes: stored.bytes,
                        })
                    })
                    .collect();
                let worker_model =
                    if attempt_end.cause == gpu_words::EXITED && attempt_end.exit == Some(0) {
                        meta.verified_outcome.as_ref().map(|(_, m)| m.clone())
                    } else {
                        None
                    };
                let charge = ChargeRef {
                    line: reading.admission.lease.line.0,
                    generation: reading.admission.lease.generation,
                    hold: reading.admission.lease.hold.0,
                    take: reading.admission.lease.take,
                    effect: reading.admission.lease.effect,
                    receipt: settlement_receipt,
                    unit: core_line::read_line(&snapshot, &reading.admission.lease.line)
                        .map(|l| l.unit.name.as_str().to_string())
                        .unwrap_or_else(|| self.scope.unit.as_str().to_string()),
                };
                let ev = EndEvidence {
                    attempt: AttemptRef { order, n },
                    key,
                    machine: self.scope.machine,
                    devices: placement_row.devices,
                    start: obs_end.start,
                    empty: obs_end.empty,
                    end: attempt_end.clone(),
                    evidence: obs_end.release,
                    evaluated_model: binding.ticket.model.clone(),
                    worker_model,
                    outputs,
                    charge: Some(charge),
                };
                let call_id = CallId::of(&[
                    b"local_scope.result.observe",
                    order.as_bytes(),
                    &n.to_be_bytes(),
                ]);
                if let Some(presented) = gate.present_machine_key(call_id, now) {
                    let input = ActInput {
                        args: encode(&ev),
                        ..ActInput::default()
                    }
                    .encode();
                    let _ = gate.call(
                        core_gate::types::CallReq {
                            call: call_id,
                            verb: gpu_verbs::RESULT_OBSERVE,
                            input,
                            presented,
                            for_whom: None,
                            place: self.scope.place,
                        },
                        now,
                    );
                }
            }

            // Step B: `gpu.result.finish` once Cost exists and OrderState is terminal.
            let snapshot = gate.store_snapshot();
            if snapshot.get(&cost_key).is_none()
                || snapshot
                    .get(&gpu_part(gpu_kinds::RESULT, order, &[]))
                    .is_some()
            {
                continue;
            }
            let Some(state_row) = snapshot
                .get(&gpu_part(gpu_kinds::ORDER_STATE, order, &[]))
                .and_then(|r| r.read_in_form::<OrderStateRow>().ok())
            else {
                continue;
            };
            let verdict = match &state_row.state {
                OrderState::Done => {
                    let Some((v, _)) = &meta.verified_outcome else {
                        continue;
                    };
                    v.clone()
                }
                OrderState::GivenUp { .. } | OrderState::Cancelled => {
                    attempt_end.cause.as_str().to_string()
                }
                OrderState::Open { .. } | OrderState::Placed { .. } => continue,
            };
            let finish_req = Finish {
                order,
                last: Some(n),
                verdict,
            };
            let call_id = CallId::of(&[b"local_scope.result.finish", order.as_bytes()]);
            if let Some(presented) = gate.present_machine_key(call_id, now) {
                let input = ActInput {
                    args: encode(&finish_req),
                    ..ActInput::default()
                }
                .encode();
                let _ = gate.call(
                    core_gate::types::CallReq {
                        call: call_id,
                        verb: gpu_verbs::RESULT_FINISH,
                        input,
                        presented,
                        for_whom: None,
                        place: self.scope.place,
                    },
                    now,
                );
            }
        }
    }

    /// `ask` as the unit it runs as (a trainer's workload is translated, [`training::unit`]), with only the bounds that
    /// unit must keep: a measured scope keeps the reader's itself.
    fn asked_of_the_unit(&self, ask: &ScopeLaunch) -> Result<ScopeLaunch, Refusal> {
        let mut ask = training::unit(&self.scope.mirror, ask)?;
        if self.node.is_some() {
            ask.require
                .retain(|bound| *bound != admission::READER_BOUND);
        }
        Ok(ask)
    }

    fn handle_describe(&self, payload: &[u8]) -> SendOutcome {
        if decode_exact::<()>(payload).is_none() {
            return SendOutcome::Failed {
                why: "describe expects unit payload".into(),
            };
        }
        // Asked with nothing locked: a card's tool may take its time.
        let now = self.clock.now().authority;
        let node = self.node.as_ref();
        let offered = node.map(|node| node.programs.offered(now));
        let (cards, tools) = offered.unwrap_or_default();
        let warm = self.scope.warm_inputs();
        let drain = self.scope.drained_since();
        let mut guard = self.lock_runtime();
        let Some(rt) = guard.as_mut() else {
            return SendOutcome::Failed {
                why: "local scope is not bound".into(),
            };
        };
        if recover_missing_attempts(rt) {
            let _ = rt.durable.save(&self.scope.state);
        }
        let (threads_total, memory_total_mib, disk_total_mib) = host_capacity(&self.scope.scratch);
        let mut bounds = offered_bounds();
        bounds.extend(self.node.is_some().then_some(admission::READER_BOUND));
        let held = held_here(rt);
        let threads_used = u32::try_from(held.threads).unwrap_or(u32::MAX);
        let ended = rt.durable.attempts.iter();
        let ended = ended.filter(|(_, meta)| !meta.forgotten && meta.observed_end.is_some());

        // A failed fit ends a placed attempt before the meter sees it. Leave wake and
        // room authority to the quote and launch checks: a pause holds the placement,
        // and a lost native return path invalidates the binding, not the machine.
        let host_ready = rt.facts.execution_on
            && rt.facts.filled_by_linux_scope
            && rt.facts.network_empty
            && rt.facts.line_generation.is_some();
        let facts = ScopeFacts {
            machine: self.scope.machine,
            scopes: vec![UNIT, TRAINER_SCOPE, JUDGED_SCOPE, EVALUATION_SCOPE],
            bounds,
            tools,
            warm,
            devices: cards
                .iter()
                .filter(|_| !held.cuda)
                .map(|card| card.offered(held.cards.get(&card.id)))
                .collect(),
            threads_total,
            threads_free: threads_total.saturating_sub(threads_used),
            memory_total_mib,
            memory_free_mib: memory_total_mib.saturating_sub(held.memory_mib),
            disk_free_mib: disk_total_mib.saturating_sub(held.disk_mib),
            running: held
                .running
                .into_iter()
                .map(|(key, cutoff_at)| RunningHere { key, cutoff_at })
                .collect(),
            ended: ended.map(|(key, _)| *key).collect(),
            ready: matches!(drain, Ok(None)) && host_ready,
            drained_since: drain.ok().flatten(),
        };
        SendOutcome::Sent {
            answer: far_answer(200, encode(&facts)),
        }
    }

    /// The card this launch names, as the machine lists it now, and what its unit will run on. The error says what the
    /// launch asks for that is not this machine's own.
    fn read_for(
        &self,
        ask: &ScopeLaunch,
    ) -> Result<(Option<cards::Card>, Option<RanOn>), &'static str> {
        let Some(node) = &self.node else {
            return if ask.devices.is_empty() && ask.request.tools.is_empty() {
                Ok((None, None))
            } else {
                Err("this scope was installed with no reader of the machine's cards and tools")
            };
        };
        let card = match ask.devices.first() {
            Some(id) => {
                let mut cards = node.programs.cards().into_iter();
                let card = cards.find(|card| card.id == *id);
                Some(card.ok_or("the machine lists no card of the id this launch names")?)
            }
            None => None,
        };
        let tools = node.programs.versions(&ask.request.tools);
        let ran_on = RanOn {
            card: card.as_ref().map(cards::Card::given),
            kernel: node.kernel(),
            tools: tools.ok_or("a tool is not here in the version this launch names")?,
        };
        Ok((card, Some(ran_on)))
    }

    fn handle_launch(&self, wire: &WireRequest) -> SendOutcome {
        let req_key = RequestKey {
            act: wire.act,
            number: u32::from(wire.number),
        };
        let Some(ask) = decode_exact::<ScopeLaunch>(&wire.payload) else {
            return SendOutcome::Failed {
                why: "malformed ScopeLaunch payload".into(),
            };
        };
        let mut guard = self.lock_runtime();
        let Some(rt) = guard.as_mut() else {
            return SendOutcome::Failed {
                why: "local scope is not bound".into(),
            };
        };
        if let Some(saved) = rt.durable.by_request.get(&(req_key.act, req_key.number)) {
            return SendOutcome::Sent {
                answer: saved.clone(),
            };
        }
        let receipt_key = (ask.key, "launch".to_string(), wire.act);
        if let Some(saved) = rt.durable.receipts.get(&receipt_key) {
            return SendOutcome::Sent {
                answer: saved.clone(),
            };
        }

        // Idempotency: if this attempt key already exists in the durable journal, never start a
        // second unit; observe and answer its real state.
        if let Ok(Some(existing)) = job_journal::committed(&rt.journal_dir, ask.key) {
            let _ = recover_missing_attempt(rt, ask.key);
            let state = observe_scope_state(
                rt,
                self.backend.as_ref(),
                &self.scope.state,
                &self.scope.mirror,
                &self.scope.scratch,
                ask.key,
                Some(&existing),
            );
            let ans = far_answer(200, encode(&state));
            rt.durable.receipts.insert(receipt_key, ans.clone());
            rt.durable
                .by_request
                .insert((req_key.act, req_key.number), ans.clone());
            let _ = rt.durable.save(&self.scope.state);
            return SendOutcome::Sent { answer: ans };
        }

        let now = self.clock.now().authority;
        if !rt.facts.valid_bindings.contains(&ask.key) {
            return SendOutcome::Failed {
                why: "launch binding does not satisfy local constraints".into(),
            };
        }
        let unit = self.asked_of_the_unit(&ask).and_then(|unit_ask| {
            let placement = rt.facts.placements.get(&ask.key);
            let validated = validate_launch_inputs(&self.scope, &unit_ask, now, placement)?;
            Ok((unit_ask.args, validated))
        });
        let Ok((args, validated)) = unit else {
            return SendOutcome::Failed {
                why: "launch failed local validation".into(),
            };
        };
        let Some(generation) = rt.facts.line_generation else {
            return SendOutcome::Failed {
                why: "local scope line is not open".into(),
            };
        };
        if !rt.facts.execution_on
            || !rt.facts.filled_by_linux_scope
            || !rt.facts.network_empty
            || !k1_stands(&rt.facts, &self.scope, ask.key)
            || !rt.facts.room_valid
            || rt.facts.cancelled_orders.contains(&validated.order)
        {
            return SendOutcome::Failed {
                why: "local scope authority or order state no longer permits start".into(),
            };
        }
        match crate::native_job::check_launch(
            &self.scope,
            ask.key,
            validated.order,
            validated.attempt,
            None,
            &ask,
            &validated.spec,
            rt.facts.detached_tickets.get(&ask.key),
            rt.facts.detached_valid.contains(&ask.key),
            rt.facts.native_vault_valid.contains(&ask.key),
            &rt.facts.resumed_notes,
        ) {
            crate::native_job::LaunchGuard::NotNative | crate::native_job::LaunchGuard::Allow => {}
            crate::native_job::LaunchGuard::Hold(why)
            | crate::native_job::LaunchGuard::Refuse(why) => {
                return SendOutcome::Failed { why: why.into() };
            }
        }
        let detached_exp = if let Some(ticket) = rt.facts.detached_tickets.get(&ask.key) {
            if !rt.facts.detached_valid.contains(&ask.key) {
                return SendOutcome::Failed {
                    why: "detached worker selection no longer stands at launch".into(),
                };
            }
            let Some(product) = crate::detached::product_from_filename(&ticket.deliverable) else {
                return SendOutcome::Failed {
                    why: "detached worker deliverable invalid".into(),
                };
            };
            if !detached_launch_matches_ticket(&ask, &validated.spec, ticket) {
                return SendOutcome::Failed {
                    why: "detached worker launch does not match frozen ticket manifest".into(),
                };
            }
            Some(DetachedExpectation {
                ticket: ticket.ticket,
                product,
                deliverable: ticket.deliverable.clone(),
                entry: validated.spec.entry.clone(),
                entry_pin: validated.spec.pin,
                inputs: validated.spec.inputs.clone(),
            })
        } else {
            None
        };

        let (card, ran_on) = match self.read_for(&ask) {
            Ok(read) => read,
            Err(why) => return SendOutcome::Failed { why: why.into() },
        };

        let scratch_dir = self.scope.scratch.join(ask.key.to_hex());
        if let Err(e) = ensure_protected_dir(&scratch_dir) {
            return SendOutcome::Failed {
                why: format!("cannot prepare scratch directory: {e}"),
            };
        }
        // A new attempt of a run that keeps checkpoints is shown the last whole one of its order.
        let shown = training::before_launch(
            &self.scope.state,
            &scratch_dir,
            validated.order,
            ask.key,
            &ask,
        );
        if let Err(e) = shown {
            return SendOutcome::Failed {
                why: format!("cannot show the run's last checkpoint: {e}"),
            };
        }

        let journal_req = JournalRequest {
            key: ask.key,
            issuer: rt.machine,
            generation,
            order: validated.order,
            attempt: validated.attempt,
            pin: validated.spec.pin,
            starter: self.scope.machine,
            machine: rt.machine,
            resource: card
                .as_ref()
                .map_or(Resource::Cpu, |card| card.booked(&ask.request)),
            threads: ask.request.threads,
            memory_bytes: validated.memory_bytes,
            disk_bytes: validated.disk_bytes,
            entry: self.scope.mirror.join(&validated.spec.entry),
            args: args.clone(),
            valid_from: now,
            // Allow stop requests even after cutoff if unit observation lags.
            expires: Moment(u64::MAX / 2),
            cutoff: validated.effective_cutoff,
        };
        let unit_req = UnitRequest {
            key: ask.key,
            mirror: self.scope.mirror.clone(),
            entry: PathBuf::from(&validated.spec.entry),
            pin: validated.spec.pin,
            args,
            inputs: validated
                .spec
                .inputs
                .iter()
                .map(|(p, h)| (PathBuf::from(p), *h))
                .collect(),
            scratch: scratch_dir,
            outputs: ask.outputs.iter().map(PathBuf::from).collect(),
            account: self.scope.account.clone(),
            bounds: Bounds {
                memory_bytes: validated.memory_bytes,
                tasks: validated.spec.tasks,
                disk_bytes: validated.disk_bytes,
                device: card.as_ref().map(|card| card.node.clone()),
                maximum_ms: validated.maximum_ms,
                grace_ms: validated.spec.grace_ms,
            },
        };

        let sig = rt.start_signer.sign(&encode(&journal_req));
        let env = LocalEnv {
            now,
            machine: rt.machine,
            signer: rt.start_signer.public(),
            generation,
            starter: self.scope.machine,
            enabled: rt.facts.execution_on
                && rt.facts.filled_by_linux_scope
                && rt.facts.network_empty,
            paused: !k1_stands(&rt.facts, &self.scope, ask.key) || !rt.facts.room_valid,
            scratch: &self.scope.scratch,
        };
        let env = WithCard { env, card };
        let threads = host_threads();
        let held = held_here(rt);
        // Asked under the journal's lock, the last time with the unit armed: whatever held this
        // launch back until now, the reading and the clock are those of its release.
        let admit = || {
            let load = self.node.as_ref().map(|node| node.read(threads, &held));
            let now = self.clock.now().authority;
            start_barred(self.scope.machine, load, &rt.facts, now).map_or(Ok(()), Err)
        };
        let manager = LocalUnitManager {
            job_control: &rt.job_control,
            backend: self.backend.as_ref(),
            now,
            launch_req: Some((&unit_req, &admit)),
        };

        let started = rt.journal.start(&journal_req, &sig, &env, &manager);
        // A unit that was barred, or that its host failed to make or start, ran on nothing.
        let may_run = matches!(started, Ok(_) | Err(job_journal::Error::Uncertain));
        if let Some(ran_on) = ran_on.filter(|_| may_run) {
            rt.durable
                .receipts
                .insert(ran_on_key(ask.key), encode(&ran_on));
        }
        match started {
            Ok(_) | Err(job_journal::Error::Barred) => {
                rt.durable.attempts.insert(
                    ask.key,
                    AttemptMeta {
                        order: validated.order,
                        attempt: validated.attempt,
                        cutoff_at: validated.effective_cutoff,
                        outputs: ask.outputs.clone(),
                        observed_end: None,
                        settlement_receipt: None,
                        forgotten: false,
                        detached: detached_exp.clone(),
                        verified_outcome: None,
                    },
                );
                let state = if started.is_ok() {
                    ScopeState::Running {
                        cutoff_at: Some(validated.effective_cutoff),
                    }
                } else {
                    // Barred, or failed by the host: its end is recorded, at no length, with the
                    // word or with what the host said.
                    observe_scope_state(
                        rt,
                        self.backend.as_ref(),
                        &self.scope.state,
                        &self.scope.mirror,
                        &self.scope.scratch,
                        ask.key,
                        None,
                    )
                };
                let ans = far_answer(200, encode(&state));
                rt.durable.receipts.insert(receipt_key, ans.clone());
                rt.durable
                    .by_request
                    .insert((req_key.act, req_key.number), ans.clone());
                let _ = rt.durable.save(&self.scope.state);
                SendOutcome::Sent { answer: ans }
            }
            Err(job_journal::Error::Uncertain) => {
                rt.durable.attempts.entry(ask.key).or_insert(AttemptMeta {
                    order: validated.order,
                    attempt: validated.attempt,
                    cutoff_at: validated.effective_cutoff,
                    outputs: ask.outputs.clone(),
                    observed_end: None,
                    settlement_receipt: None,
                    forgotten: false,
                    detached: detached_exp,
                    verified_outcome: None,
                });
                let _ = rt.durable.save(&self.scope.state);
                SendOutcome::Unknown
            }
            Err(err) => SendOutcome::Failed {
                why: format!("local job journal refused start: {err:?}"),
            },
        }
    }

    fn handle_look_up(&self, payload: &[u8]) -> SendOutcome {
        let Some(ScopeKey { key }) = decode_exact::<ScopeKey>(payload) else {
            return SendOutcome::Failed {
                why: "malformed ScopeKey payload".into(),
            };
        };
        let mut guard = self.lock_runtime();
        let Some(rt) = guard.as_mut() else {
            return SendOutcome::Failed {
                why: "local scope is not bound".into(),
            };
        };
        let _ = recover_missing_attempt(rt, key);
        let state = observe_scope_state(
            rt,
            self.backend.as_ref(),
            &self.scope.state,
            &self.scope.mirror,
            &self.scope.scratch,
            key,
            None,
        );
        let _ = rt.durable.save(&self.scope.state);
        // While a trainer's attempt runs, each whole checkpoint it wrote is kept here by its hash, and the scope looks
        // whether the attempt holds its card alone.
        if matches!(state, ScopeState::Running { .. }) {
            let _ = training::keep(&self.scope.state, &self.scope.scratch, key);
            let now = self.clock.now().authority;
            let watch = card_watch(&self.scope.state);
            training::look_at_cards(&self.scope.state, key, now.0, &watch);
        }
        let stop = rt.stops.get(&key).map(|put| put.kind);
        let checkpoint = match state {
            ScopeState::NotKnown => None,
            _ => completed_checkpoint(&self.scope.scratch, key),
        };
        let told =
            (stop.is_some() || checkpoint.is_some()).then_some(ScopeTold { stop, checkpoint });
        let so_far = match state {
            ScopeState::Running { .. } => outputs_so_far(rt, &self.scope.scratch, key),
            _ => None,
        };
        let ran_on = rt.durable.receipts.get(&ran_on_key(key));
        let seen = ScopeLookedUp {
            state,
            told,
            ran_on: ran_on.and_then(|kept| decode_exact(kept)),
            so_far,
            said: rt.job_control.failed(key).ok().flatten(),
        };
        SendOutcome::Sent {
            answer: far_answer(200, encode(&seen)),
        }
    }

    fn handle_stop(&self, wire: &WireRequest) -> SendOutcome {
        let req_key = RequestKey {
            act: wire.act,
            number: u32::from(wire.number),
        };
        let Some(ScopeStop { key, kind }) = decode_exact::<ScopeStop>(&wire.payload) else {
            return SendOutcome::Failed {
                why: "malformed ScopeStop payload".into(),
            };
        };
        let kind = kind.unwrap_or_default();
        let mut guard = self.lock_runtime();
        let Some(rt) = guard.as_mut() else {
            return SendOutcome::Failed {
                why: "local scope is not bound".into(),
            };
        };
        let receipt_key = (key, "stop".to_string(), wire.act);
        if let Some(saved) = rt.durable.receipts.get(&receipt_key) {
            return SendOutcome::Sent {
                answer: saved.clone(),
            };
        }
        let _ = recover_missing_attempt(rt, key);
        let state = match job_journal::committed(&rt.journal_dir, key) {
            Ok(Some(record)) if record.state == JournalState::Closed => observe_scope_state(
                rt,
                self.backend.as_ref(),
                &self.scope.state,
                &self.scope.mirror,
                &self.scope.scratch,
                key,
                Some(&record),
            ),
            Ok(Some(record)) => {
                let (backend, clock) = (self.backend.as_ref(), self.clock.as_ref());
                match put_stop(rt, backend, clock, &record, kind) {
                    Ok(()) => ScopeState::Stopping,
                    Err(_) => ScopeState::CannotTell,
                }
            }
            Ok(None) => ScopeState::NotKnown,
            Err(_) => ScopeState::CannotTell,
        };
        let ans = far_answer(200, encode(&state));
        rt.durable.receipts.insert(receipt_key, ans.clone());
        rt.durable
            .by_request
            .insert((req_key.act, req_key.number), ans.clone());
        let _ = rt.durable.save(&self.scope.state);
        SendOutcome::Sent { answer: ans }
    }

    fn handle_signal(&self, wire: &WireRequest) -> SendOutcome {
        let req_key = RequestKey {
            act: wire.act,
            number: u32::from(wire.number),
        };
        let Some(ScopeSignal { key, signal }) = decode_exact::<ScopeSignal>(&wire.payload) else {
            return SendOutcome::Failed {
                why: "malformed ScopeSignal payload".into(),
            };
        };
        let mut guard = self.lock_runtime();
        let Some(rt) = guard.as_mut() else {
            return SendOutcome::Failed {
                why: "local scope is not bound".into(),
            };
        };
        let receipt_key = (key, "signal".to_string(), wire.act);
        if let Some(saved) = rt.durable.receipts.get(&receipt_key) {
            return SendOutcome::Sent {
                answer: saved.clone(),
            };
        }
        let _ = recover_missing_attempt(rt, key);
        let committed = job_journal::committed(&rt.journal_dir, key);
        let state = match &committed {
            Ok(Some(record)) => observe_scope_state(
                rt,
                self.backend.as_ref(),
                &self.scope.state,
                &self.scope.mirror,
                &self.scope.scratch,
                key,
                Some(record),
            ),
            Ok(None) => ScopeState::NotKnown,
            Err(_) => ScopeState::CannotTell,
        };
        // Observing the unit can itself close a previously running journal entry.
        if let Ok(Some(record)) = committed
            && record.state != JournalState::Closed
            && !matches!(state, ScopeState::Ended { .. } | ScopeState::NotKnown)
        {
            let scratch = self.scope.scratch.join(key.to_hex());
            let at = self.clock.now().authority;
            if let Err(e) = deliver_signal(&scratch, wire.act, at, signal) {
                return SendOutcome::Failed {
                    why: format!("cannot deliver local scope signal: {e}"),
                };
            }
            rt.durable.signals.insert((key, wire.act), (at, signal));
        }
        let ans = far_answer(200, encode(&state));
        rt.durable.receipts.insert(receipt_key, ans.clone());
        rt.durable
            .by_request
            .insert((req_key.act, req_key.number), ans.clone());
        let _ = rt.durable.save(&self.scope.state);
        SendOutcome::Sent { answer: ans }
    }

    fn handle_forget(&self, wire: &WireRequest) -> SendOutcome {
        let req_key = RequestKey {
            act: wire.act,
            number: u32::from(wire.number),
        };
        let Some(ScopeKey { key }) = decode_exact::<ScopeKey>(&wire.payload) else {
            return SendOutcome::Failed {
                why: "malformed ScopeKey payload".into(),
            };
        };
        let mut guard = self.lock_runtime();
        let Some(rt) = guard.as_mut() else {
            return SendOutcome::Failed {
                why: "local scope is not bound".into(),
            };
        };
        let _ = recover_missing_attempt(rt, key);
        let state = if let Some(meta) = rt.durable.attempts.get_mut(&key) {
            if meta.observed_end.is_some() {
                meta.forgotten = true;
                rt.stops.remove(&key);
                let scratch = self.scope.scratch.join(key.to_hex());
                let _ = fs::remove_dir_all(&scratch);
                ScopeState::NotKnown
            } else {
                observe_scope_state(
                    rt,
                    self.backend.as_ref(),
                    &self.scope.state,
                    &self.scope.mirror,
                    &self.scope.scratch,
                    key,
                    None,
                )
            }
        } else {
            ScopeState::NotKnown
        };
        let ans = far_answer(200, encode(&state));
        rt.durable
            .receipts
            .insert((key, "forget".to_string(), wire.act), ans.clone());
        rt.durable
            .by_request
            .insert((req_key.act, req_key.number), ans.clone());
        let _ = rt.durable.save(&self.scope.state);
        SendOutcome::Sent { answer: ans }
    }

    fn handle_output(&self, payload: &[u8]) -> SendOutcome {
        let Some(ask) = decode_exact::<ScopeOutputAsk>(payload) else {
            return SendOutcome::Failed {
                why: "malformed ScopeOutputAsk payload".into(),
            };
        };
        let rel = Path::new(&ask.name);
        if !is_plain(rel) {
            return SendOutcome::Sent {
                answer: far_answer(404, Vec::new()),
            };
        }
        let base = self.scope.scratch.join(ask.key.to_hex());
        match read_regular_slice(&base, rel, ask.from, ask.len) {
            Some(bytes) => SendOutcome::Sent {
                answer: far_answer(200, bytes),
            },
            None => SendOutcome::Sent {
                answer: far_answer(404, Vec::new()),
            },
        }
    }
}

/// The model pool drops this after reaping its worker. An unrelated fork may
/// still hold a copy of the descriptor until exec, so closing ours alone need
/// not release the reservation at that point.
struct CudaLease(File);

impl Drop for CudaLease {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl crate::local_models::GpuLeases for LocalScopePort {
    fn acquire(&self, memory_bytes: u64) -> Result<crate::local_models::GpuLease, Refusal> {
        use pack_gpu_jobs::forms::{DeviceClaim, Request, Sharing};

        let node = self
            .node
            .as_ref()
            .ok_or_else(|| Refusal::new(gpu_words::NO_DEVICE, "no local card reader"))?;
        let cards = node.programs.cards();
        let guard = self.lock_runtime();
        let rt = guard
            .as_ref()
            .ok_or_else(|| invalid_scope("local scope is not bound"))?;
        if !matches!(self.scope.drained_since(), Ok(None)) {
            return Err(invalid_scope("local scope is draining"));
        }
        let held = held_here(rt);
        let load = node.read_with_cards(host_threads(), &held, &cards);
        let now = self.clock.now().authority;
        if let Some(word) = start_barred(self.scope.machine, Some(load), &rt.facts, now) {
            return Err(Refusal::new(word, "local GPU admission is closed"));
        }

        // No ordinal in neon-decode's strict launch schema. Require every visible
        // card to fit its budget, and reserve the set exclusively in the journal.
        let request = Request {
            devices: vec![DeviceClaim {
                kind: Name::new("gpu"),
                count: u32::try_from(cards.len()).unwrap_or(u32::MAX).max(1),
                memory_mib: memory_bytes.div_ceil(MIB),
                features: Vec::new(),
                sharing: Sharing::Exclusive,
            }],
            ..Request::default()
        };
        let devices: Vec<_> = cards
            .iter()
            .map(|card| card.offered(held.cards.get(&card.id)))
            .collect();
        pack_gpu_jobs::device::place_devices(&request, &devices, &[]).map_err(|reasons| {
            let word = reasons
                .into_iter()
                .next()
                .map_or(gpu_words::NO_DEVICE, |r| r.word);
            Refusal::new(word, "no available GPU set for local inference")
        })?;
        let lease = rt.journal.lease_cuda().map_err(|err| match err {
            job_journal::Error::Capacity => Refusal::new(gpu_words::DEVICE_BUSY, "GPU in use"),
            _ => invalid_scope("cannot reserve the local GPU set"),
        })?;
        Ok(Box::new(CudaLease(lease)))
    }
}

impl OutsidePort for LocalScopePort {
    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        let Some(wire) = WireRequest::read(request) else {
            return SendOutcome::Failed {
                why: "unreadable wire request".into(),
            };
        };
        if wire.act != act
            || wire.destination != HOST_PORT
            || wire.header.is_some()
            || wire.is_look_up
            || wire.method != "POST"
        {
            return SendOutcome::Failed {
                why: "unexpected destination, method or credential header on local scope port"
                    .into(),
            };
        }
        match wire.path.as_str() {
            "/scope/describe" => self.handle_describe(&wire.payload),
            "/scope/launch" => self.handle_launch(&wire),
            "/scope/look_up" => self.handle_look_up(&wire.payload),
            "/scope/stop" => self.handle_stop(&wire),
            "/scope/signal" => self.handle_signal(&wire),
            "/scope/forget" => self.handle_forget(&wire),
            "/scope/output" => self.handle_output(&wire.payload),
            _ => SendOutcome::Failed {
                why: format!("unknown local scope path {}", wire.path),
            },
        }
    }

    fn look_up(&self, act: Id, request: &[u8]) -> LookUp {
        let Some(wire) = WireRequest::read(request) else {
            return LookUp::CannotTell;
        };
        if wire.act != act || wire.destination != HOST_PORT || wire.header.is_some() {
            return LookUp::CannotTell;
        }
        let mut guard = self.lock_runtime();
        let Some(rt) = guard.as_mut() else {
            return LookUp::CannotTell;
        };
        if wire.is_look_up {
            if wire.method != "GET" || wire.path != "/scope/receipt" {
                return LookUp::CannotTell;
            }
            let query_of = |name: &str| {
                wire.query
                    .iter()
                    .find(|(k, _)| k == name)
                    .map(|(_, v)| v.as_str())
            };
            let (Some(key_hex), Some(op), Some(act_hex)) =
                (query_of("key"), query_of("op"), query_of("act"))
            else {
                return LookUp::CannotTell;
            };
            if act_hex != wire.act.to_hex() {
                return LookUp::CannotTell;
            }
            let Some(key_bytes) = core_base::hex::decode::<33>(key_hex) else {
                return LookUp::CannotTell;
            };
            let Some(key) = Id::from_stored(&key_bytes) else {
                return LookUp::CannotTell;
            };
            if let Some(saved) = rt.durable.receipts.get(&(key, op.to_string(), wire.act)) {
                return LookUp::Answered {
                    answer: saved.clone(),
                };
            }
            if op == "launch"
                && let Ok(Some(record)) = job_journal::committed(&rt.journal_dir, key)
            {
                let _ = recover_missing_attempt(rt, key);
                let state = observe_scope_state(
                    rt,
                    self.backend.as_ref(),
                    &self.scope.state,
                    &self.scope.mirror,
                    &self.scope.scratch,
                    key,
                    Some(&record),
                );
                if matches!(
                    state,
                    ScopeState::Running { .. } | ScopeState::Stopping | ScopeState::Ended { .. }
                ) {
                    let ans = far_answer(200, encode(&state));
                    rt.durable
                        .receipts
                        .insert((key, op.to_string(), wire.act), ans.clone());
                    let _ = rt.durable.save(&self.scope.state);
                    return LookUp::Answered { answer: ans };
                }
            }
            return LookUp::CannotTell;
        }
        let req_key = RequestKey {
            act: wire.act,
            number: u32::from(wire.number),
        };
        match rt.durable.by_request.get(&(req_key.act, req_key.number)) {
            Some(saved) => LookUp::Sent {
                answer: saved.clone(),
            },
            None => LookUp::CannotTell,
        }
    }

    fn on_open(&self, read: &ReadState) -> Result<(), Refusal> {
        self.bind_on_open(read)
    }

    fn observes_vault(&self) -> bool {
        true
    }

    fn observe_vault(&self, read: &ReadState) {
        self.refresh_from_read(read);
    }

    fn on_tick(&self, read: &ReadState) {
        self.run_on_tick(read);
    }

    fn reconcile_tick(&self, gate: &mut Gate) {
        self.report_reading(gate);
        self.reconcile_meters(gate);
    }

    fn has_live_work(&self) -> bool {
        self.has_live_units()
    }

    fn meters_operation(&self, operation: Option<&Name>) -> bool {
        operation.is_some_and(|op| op.as_str() == LAUNCH_OP)
    }

    fn meter_quote(
        &self,
        read: &ReadState,
        call: CallId,
        person: Id,
        place: Place,
        operation: Option<&Name>,
        request: &[u8],
        now: Moment,
    ) -> Result<Quote, Refusal> {
        let view: &dyn View = &read.snapshot;
        if operation.map(Name::as_str) != Some(LAUNCH_OP) {
            return Err(meter_unavailable("unsupported metered operation"));
        }
        let frame = RequestFrame::read(request)
            .ok_or_else(|| meter_unavailable("launch request frame unreadable"))?;
        if frame.host != HOST_PORT
            || frame.method != "POST"
            || frame.path != "/scope/launch"
            || !frame.headers.is_empty()
            || frame.login.is_some()
        {
            return Err(meter_unavailable("launch request frame mismatch"));
        }
        let ask: ScopeLaunch = decode_exact(&frame.body)
            .ok_or_else(|| meter_unavailable("launch payload unreadable"))?;
        if place != self.scope.place {
            return Err(meter_unavailable(
                "launch place does not match LocalScope.place",
            ));
        }

        // Verify live host & K1 authority directly from `read` (Owner decisions on settings, room/lead, K1 pause).
        if self.lock_runtime().is_none() {
            return Err(meter_unavailable("local scope is not bound"));
        }
        let owners = read.folded.owners();
        let room_valid = room_has_lead(read, self.scope.room, self.scope.place, self.scope.lead);
        let resumed_notes = collect_resumed_wake_pause_notes(&read.snapshot, owners);
        // A native job's wake was won at its control place, when it has one: the clock may be set there alone.
        let clocks = [
            Some(self.scope.place),
            crate::native_job::won_at(&self.scope.state, ask.key),
        ];
        if !clocks
            .into_iter()
            .flatten()
            .any(|at| owner_settings_active(read, owners, self.scope.machine, at))
            || !resumed_notes.contains_key(&self.scope.place)
        {
            return Err(meter_unavailable(
                "local scope execution, K1 wake clock, or room authority does not stand",
            ));
        }
        if !room_valid {
            if crate::native_job::is_bound_job(&self.scope.state, ask.key).unwrap_or(false) {
                return Err(Refusal::new(
                    gpu_words::INVALID_BINDING,
                    "native job return room authority no longer stands",
                ));
            }
            return Err(meter_unavailable(
                "local scope execution, K1 wake clock, or room authority does not stand",
            ));
        }

        // Find the matching committed placement and binding in the live snapshot.
        let (order_id, attempt_n, bound_ticket) = find_bound_placement(
            view,
            self.scope.machine,
            self.scope.place,
            self.scope.room,
            &ask,
        )?;
        if view
            .get(&gpu_part(gpu_kinds::CANCEL, order_id, &[]))
            .is_some()
        {
            return Err(meter_unavailable("order is cancelled"));
        }

        // Strictly validate unit spec, bounds, pins, and deadline before taking any hold.
        let validated = validate_launch_inputs(
            &self.scope,
            &self.asked_of_the_unit(&ask)?,
            now,
            Some(&(order_id, attempt_n, Some(bound_ticket.deadline))),
        )?;
        let selection_stands = bound_ticket
            .rule
            .starts_with(crate::detached::PLAN_V1_PREFIX)
            && detached_launch_matches_ticket(&ask, &validated.spec, &bound_ticket)
            && crate::detached::validate_live_selection(read, &bound_ticket, now);
        let vault_authority_stands = request_note_stands(view, &bound_ticket)
            && task_versions_still_stand(view, &bound_ticket.assignment);
        match crate::native_job::check_launch(
            &self.scope,
            ask.key,
            order_id,
            attempt_n,
            Some(person),
            &ask,
            &validated.spec,
            Some(&bound_ticket),
            selection_stands,
            vault_authority_stands,
            &resumed_notes,
        ) {
            crate::native_job::LaunchGuard::NotNative | crate::native_job::LaunchGuard::Allow => {}
            crate::native_job::LaunchGuard::Hold(why) => return Err(meter_unavailable(why)),
            crate::native_job::LaunchGuard::Refuse(why) => {
                return Err(Refusal::new(gpu_words::INVALID_BINDING, why));
            }
        }
        if bound_ticket
            .rule
            .starts_with(crate::detached::PLAN_V1_PREFIX)
            && !selection_stands
        {
            return Err(Refusal::new(
                gpu_words::INVALID_BINDING,
                "detached worker selection or manifest no longer stands",
            ));
        }

        // Check `LocalScope.line` stands in the vault as a ComputeSeconds line on this machine.
        let line = core_line::read_line(view, &LineId(self.scope.line))
            .ok_or_else(|| meter_unavailable("LocalScope.line is not open"))?;
        if line.issuer != MachineId(self.scope.machine)
            || line.unit.class != UnitClass::ComputeSeconds
        {
            return Err(meter_unavailable(
                "LocalScope.line must be a ComputeSeconds line issued by this machine",
            ));
        }

        // Evaluate signed limits from `budget.limits` via `limits_snapshot` -> `policy::show`.
        let snapshot = limits_snapshot(view).map_err(|_| meter_unavailable("limits unreadable"))?;
        let amount = validated.maximum_ms.div_ceil(1_000);
        let policy_scope = policy::Scope {
            line: policy::LineKey {
                provider: PROVIDER_NAME.to_string(),
                payer: line.payer,
                class: policy::Class::ComputeSeconds,
                unit: line.unit.name.clone(),
            },
            place,
            account: None,
            person: Some(person),
            tree: None,
            project: None,
            purpose: None,
        };
        let mut filtered_snapshot = snapshot;
        for entry in &mut filtered_snapshot.history {
            entry
                .change
                .limits
                .retain(|limit| limit_applies(&policy_scope, limit, now));
        }
        let usage = collect_policy_usage(
            view,
            &self.scope,
            &line,
            &policy_scope.line,
            &self.runtime,
            ask.key,
        );
        let query = policy::Query {
            scope: policy_scope.clone(),
            ancestors: Vec::new(),
            at: now,
            line_cap: None,
            duration_ms: validated.maximum_ms,
            price: policy::Tariff {
                quantum_ms: 1_000,
                units: 1,
            },
            usage,
        };
        let shown = policy::show(&filtered_snapshot, &query)
            .map_err(|_| meter_unavailable("signed budget limits failed evaluation"))?;
        let has_authority = shown
            .effective
            .iter()
            .flat_map(|e| &e.change.limits)
            .any(|l| limit_applies(&policy_scope, l, now) && l.kind == policy::Kind::Authority);
        if !has_authority {
            return Err(meter_unavailable(
                "no signed authority limit covers this local scope launch",
            ));
        }
        let has_pause = shown
            .effective
            .iter()
            .flat_map(|e| &e.change.limits)
            .any(|l| limit_applies(&policy_scope, l, now) && l.kind == policy::Kind::Pause);
        if has_pause {
            return Err(meter_unavailable("a signed pause limit blocks this launch"));
        }
        if shown.slots_left == Some(0) {
            return Err(meter_no_room("signed slot limit leaves no room"));
        }
        if !shown.allowed {
            if shown.room.is_some_and(|r| shown.quote > r) {
                return Err(meter_no_room("signed budget limit leaves no room"));
            }
            return Err(meter_unavailable(
                "signed price ceiling rejects this tariff",
            ));
        }

        // Map each active bounding limit to a pinned Gate meter `Restriction`.
        let mut entry_rows: BTreeMap<Id, (RowKey, Id)> = BTreeMap::new();
        for (raw_key, row) in view.scan(&budget_kinds::TABLE_LIMITS, &[]) {
            if let Ok(entry) = row.read_in_form::<policy::Entry>() {
                entry_rows.insert(
                    entry.signed.act,
                    (
                        RowKey::new(budget_kinds::TABLE_LIMITS, raw_key),
                        row.version(),
                    ),
                );
            }
        }
        let mut restrictions = Vec::new();
        for entry in &shown.effective {
            let Some((row_key, version)) = entry_rows.get(&entry.signed.act) else {
                return Err(meter_unavailable(
                    "effective limit row missing from snapshot",
                ));
            };
            for limit in entry
                .change
                .limits
                .iter()
                .filter(|l| limit_applies(&policy_scope, l, now))
            {
                if !matches!(limit.kind, policy::Kind::Authority | policy::Kind::Ceiling) {
                    continue;
                }
                let scope = match limit.scope.person {
                    Some(p) => MeterScope::Person(p),
                    None => MeterScope::Provider,
                };
                let mut cap = limit.cap;
                for w in &limit.windows {
                    if (w.from..w.until).contains(&now) {
                        cap = cap.min(w.cap);
                    }
                }
                restrictions.push(Restriction {
                    scope,
                    row: row_key.clone(),
                    version: *version,
                    cap,
                });
            }
        }

        Ok(Quote {
            request: IssuerRequest {
                issuer: MachineId(self.scope.machine),
                generation: line.generation,
                hold: HoldRequest {
                    line: line.line,
                    amount,
                    unit: line.unit,
                    held_for: HeldFor::Act(call.0),
                },
            },
            effect: ask.key,
            client: MachineId(self.scope.machine),
            person,
            provider: PROVIDER_NAME.to_string(),
            account: self.scope.account.clone(),
            parents: Vec::new(),
            mode: Mode::Measured,
            quantum_ms: 1_000,
            units: 1,
            restrictions,
        })
    }
}

struct ValidatedLaunch {
    order: Id,
    attempt: u16,
    spec: UnitSpec,
    memory_bytes: u64,
    disk_bytes: u64,
    effective_cutoff: Moment,
    maximum_ms: u64,
}

fn validate_launch_inputs(
    scope: &LocalScope,
    ask: &ScopeLaunch,
    now: Moment,
    placement_meta: Option<&(Id, u16, Option<Moment>)>,
) -> Result<ValidatedLaunch, Refusal> {
    let invalid = |why: &str| Refusal::new(gpu_words::INVALID_BINDING, why);
    let Some((order, attempt, ticket_deadline)) = placement_meta.copied() else {
        return Err(invalid("attempt key matches no committed local placement"));
    };
    let claimed = ask.request.devices.iter();
    let claimed: u64 = claimed.map(|claim| u64::from(claim.count)).sum();
    let mut tools = ask.request.tools.iter();
    if ask.scope_form != UNIT
        || ask.network != NETWORK_NONE
        || ask.devices.len() > 1
        || claimed != ask.devices.len() as u64
        || !tools.all(|tool| cards::is_tool(&tool.name))
    {
        return Err(invalid(
            "local launch must use UNIT form, NETWORK_NONE, the one card it claims, and offered tools",
        ));
    }
    let Some(cutoff_at) = ask.cutoff_at else {
        return Err(Refusal::new(
            gpu_words::CUTOFF_NEEDED,
            "local bounded launch requires a nonzero cutoff",
        ));
    };
    let effective_cutoff = match ticket_deadline {
        Some(deadline) => Moment(cutoff_at.0.min(deadline.0)),
        None => cutoff_at,
    };
    let Some(maximum_ms) = effective_cutoff.0.checked_sub(now.0).filter(|ms| *ms > 0) else {
        return Err(Refusal::new(
            gpu_words::CUTOFF_NEEDED,
            "local launch cutoff must be strictly after now",
        ));
    };
    if !scope_bounds::missing(&offered_bounds(), &ask.require).is_empty() {
        return Err(Refusal::new(
            gpu_words::BOUND_MISSING,
            "local scope cannot satisfy all required isolation bounds",
        ));
    }
    let spec: UnitSpec = decode_exact(&ask.spec)
        .filter(|s| encode(s) == ask.spec)
        .ok_or_else(|| invalid("WorkloadPin.spec is not a canonical UnitSpec"))?;
    if ask.request.threads == 0
        || ask.request.memory_mib == 0
        || ask.request.disk_mib == 0
        || spec.tasks == 0
        || spec.grace_ms == 0
        || spec.grace_ms >= maximum_ms
    {
        return Err(invalid(
            "local launch resource bounds or grace window invalid",
        ));
    }
    let memory_bytes = ask
        .request
        .memory_mib
        .checked_mul(MIB)
        .ok_or_else(|| invalid("memory_mib overflow"))?;
    let disk_bytes = ask
        .request
        .disk_mib
        .checked_mul(MIB)
        .ok_or_else(|| invalid("disk_mib overflow"))?;

    // Check entry, inputs, and outputs are distinct plain relative paths with verified hashes and no symlinks.
    let mut seen_reads = BTreeSet::new();
    let entry_rel = Path::new(&spec.entry);
    if !is_plain(entry_rel) || !seen_reads.insert(entry_rel.to_path_buf()) {
        return Err(invalid("UnitSpec.entry must be a plain relative path"));
    }
    if read_regular_hash(&scope.mirror, entry_rel) != Some(spec.pin) {
        return Err(invalid("UnitSpec.entry digest mismatch or unsafe path"));
    }
    for (input_name, hash) in &spec.inputs {
        let rel = Path::new(input_name);
        if !is_plain(rel) || !seen_reads.insert(rel.to_path_buf()) {
            return Err(invalid(
                "UnitSpec.inputs must be distinct plain relative paths",
            ));
        }
        if read_regular_hash(&scope.mirror, rel) != Some(*hash) {
            return Err(invalid("UnitSpec input digest mismatch or unsafe path"));
        }
    }
    let mut seen_outputs = BTreeSet::new();
    for out_name in &ask.outputs {
        let rel = Path::new(out_name);
        if !is_plain(rel) || !seen_outputs.insert(rel.to_path_buf()) {
            return Err(invalid(
                "declared outputs must be distinct plain relative paths",
            ));
        }
    }

    Ok(ValidatedLaunch {
        order,
        attempt,
        spec,
        memory_bytes,
        disk_bytes,
        effective_cutoff,
        maximum_ms,
    })
}

fn find_bound_placement(
    view: &dyn View,
    machine: Id,
    place: Place,
    room: Id,
    ask: &ScopeLaunch,
) -> Result<(Id, u16, JobTicket), Refusal> {
    let invalid = |why: &str| Refusal::new(gpu_words::INVALID_BINDING, why);
    for (raw_key, row) in view.scan(&gpu_kinds::PLACEMENT, &[]) {
        if row.place != place {
            continue;
        }
        let Some((order_id, rest)) = gpu_parted(&raw_key) else {
            continue;
        };
        let Ok(n_bytes) = <[u8; 2]>::try_from(rest) else {
            continue;
        };
        let n = u16::from_be_bytes(n_bytes);
        let Ok(placement) = row.read_in_form::<PlacementRow>() else {
            continue;
        };
        if placement.key != ask.key || placement.machine != machine {
            continue;
        }
        if placement.devices != ask.devices {
            return Err(invalid("the launch names other devices than its placement"));
        }
        let Some(bind_row) = view.get(&gpu_part(gpu_kinds::BINDING, order_id, &[])) else {
            return Err(invalid("local launch requires a bound order"));
        };
        if bind_row.place != place {
            return Err(invalid("binding place mismatch"));
        }
        let binding: StoredBinding = bind_row
            .read_in_form()
            .map_err(|_| invalid("binding row unreadable"))?;
        if !valid_local_binding(&binding, machine, place, room) {
            return Err(invalid(
                "binding place, room, placed state, machine limit, or wait bound mismatch",
            ));
        }
        return Ok((order_id, n, binding.ticket));
    }
    Err(invalid("no bound placement found for attempt key"))
}

/// Whether this home launches an attempt whose stored placement names this machine. The placement is the one word on
/// who won it: that the order may also rent is no reason against the home. The machines the order is limited to are
/// taken as they are written, and an empty list is any machine.
fn valid_local_binding(binding: &StoredBinding, machine: Id, place: Place, room: Id) -> bool {
    let machines = &binding.ticket.order.limits.machines;
    binding.placed
        && binding.ticket.target.place == place
        && binding.ticket.target.room == room
        && (machines.is_empty() || machines.contains(&machine))
        && matches!(binding.ticket.order.wait, Wait::Until(_))
}

fn limit_applies(policy_scope: &policy::Scope, limit: &policy::Limit, now: Moment) -> bool {
    (limit.from..limit.until).contains(&now)
        && limit.scope.line == policy_scope.line
        && limit.scope.place == policy_scope.place
        && limit
            .scope
            .person
            .is_none_or(|p| Some(p) == policy_scope.person)
        && limit.scope.account.is_none()
        && limit.scope.tree.is_none()
        && limit.scope.project.is_none()
        && limit.scope.purpose.is_none()
}

#[derive(Serialize, Deserialize)]
struct StoredMeterBooking {
    under: Vec<Id>,
    policy: Id,
    revision: u64,
    label: String,
    from: Moment,
    until: Moment,
}

#[derive(Serialize, Deserialize)]
struct StoredMeterDispute {
    evidence: Id,
    reported: u64,
    difference: u64,
    settlement: ReceiptId,
    capped: Option<HoldRow>,
    adjustment: Option<ReceiptId>,
    resolution: Option<(Id, ReceiptId)>,
}

#[derive(Serialize, Deserialize)]
struct StoredMeter {
    admission: Admission,
    quote: Quote,
    call: CallId,
    request: Id,
    explicit_beneficiary: bool,
    cash: Option<u64>,
    bill: Option<CallId>,
    payer: Id,
    place: Place,
    reserved: Moment,
    started: Option<Moment>,
    intent: Option<IntentKey>,
    closed: Option<(MeterEnd, HoldRow)>,
    receipts: Vec<ReceiptId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    booking: Option<StoredMeterBooking>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    dispute: Option<StoredMeterDispute>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    authorizer_verb: Option<Name>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bound_row: Option<(RowKey, Id)>,
}

impl StoredMeter {
    fn terminal(&self) -> Option<&HoldRow> {
        self.closed
            .as_ref()
            .map(|(_, h)| h)
            .or_else(|| self.dispute.as_ref()?.capped.as_ref())
    }
}

#[derive(Deserialize)]
struct StoredJournalJob {
    #[allow(dead_code)]
    request: JournalRequest,
    #[allow(dead_code)]
    state: JournalState,
}

#[derive(Deserialize)]
struct StoredJournalSnapshot {
    #[allow(dead_code)]
    machine: MachineId,
    jobs: BTreeMap<Id, StoredJournalJob>,
}

fn committed_journal_keys(journal_dir: &Path) -> Vec<Id> {
    let Ok(bytes) = fs::read(journal_dir.join("jobs")) else {
        return Vec::new();
    };
    let Some((digest, body)) = bytes.split_first_chunk::<32>() else {
        return Vec::new();
    };
    if ContentHash::of(body).0 != *digest {
        return Vec::new();
    }
    let Ok(snapshot) = postcard::from_bytes::<StoredJournalSnapshot>(body) else {
        return Vec::new();
    };
    snapshot.jobs.into_keys().collect()
}

fn recover_missing_attempt(rt: &mut Runtime, key: Id) -> bool {
    if rt.durable.attempts.contains_key(&key) {
        return false;
    }
    let committed = job_journal::committed(&rt.journal_dir, key).ok().flatten();
    let unit_end = rt.job_control.end(key).ok().flatten();
    if committed.is_none() && unit_end.is_none() {
        return false;
    }
    let (order, attempt, cutoff_at) = match (&committed, rt.facts.placements.get(&key)) {
        (Some(rec), _) => (rec.request.order, rec.request.attempt, rec.request.cutoff),
        (None, Some(&(order, attempt, deadline))) => {
            (order, attempt, deadline.unwrap_or(Moment(0)))
        }
        (None, None) => return false,
    };
    let outputs = rt
        .facts
        .placement_outputs
        .get(&key)
        .cloned()
        .unwrap_or_default();
    let detached = rt.facts.detached_tickets.get(&key).and_then(|ticket| {
        let product = crate::detached::product_from_filename(&ticket.deliverable)?;
        let spec = rt.facts.placement_specs.get(&key);
        let entry_pin = committed
            .as_ref()
            .map(|r| r.request.pin)
            .or_else(|| spec.map(|s| s.pin))?;
        let inputs = spec.map(|s| s.inputs.clone()).unwrap_or_else(|| {
            ticket
                .inputs
                .iter()
                .map(|(name, hash)| (name.clone(), ContentHash(*hash)))
                .collect()
        });
        Some(DetachedExpectation {
            ticket: ticket.ticket,
            product,
            deliverable: ticket.deliverable.clone(),
            entry: ticket.entry.clone(),
            entry_pin,
            inputs,
        })
    });
    rt.durable.attempts.insert(
        key,
        AttemptMeta {
            order,
            attempt,
            cutoff_at,
            outputs,
            observed_end: unit_end.as_ref().map(ObservedEnd::from),
            settlement_receipt: None,
            forgotten: false,
            detached,
            verified_outcome: None,
        },
    );
    true
}

fn recover_missing_attempts(rt: &mut Runtime) -> bool {
    let mut keys: BTreeSet<Id> = rt.facts.placements.keys().copied().collect();
    keys.extend(committed_journal_keys(&rt.journal_dir));
    let mut dirty = false;
    for key in keys {
        if recover_missing_attempt(rt, key) {
            dirty = true;
        }
    }
    dirty
}

/// Every hold on `line` as the signed policy counts it: a metered one by its own quote, any other by the person its
/// act was for. `account_of` names the account a use is counted at, for a metered one from its quote. With them, the
/// effects and holds that were seen.
pub(crate) fn line_usage(
    view: &dyn View,
    place: &Place,
    line: &LineRow,
    policy_line: &policy::LineKey,
    account_of: impl Fn(Option<&Quote>) -> Option<String>,
) -> (Vec<policy::Use>, BTreeSet<Id>) {
    let mut usage = Vec::new();
    let mut seen_effects = BTreeSet::new();
    let mut seen_holds = BTreeSet::new();

    for (_, row) in view.scan(&TABLE_GATE_METER, b"e") {
        let Ok(meter) = row.read_in_form::<StoredMeter>() else {
            continue;
        };
        if meter.quote.request.hold.line != line.line
            || meter.payer != line.payer
            || meter.quote.request.hold.unit != line.unit
        {
            continue;
        }
        seen_effects.insert(meter.quote.effect);
        seen_holds.insert(meter.admission.lease.hold);

        let (held, spent, occupied) = if let Some(term) = meter.terminal() {
            let spent = if let Some(d) = &meter.dispute
                && d.adjustment.is_some()
            {
                d.reported
            } else {
                term.charged
            };
            (0, spent, false)
        } else {
            match core_line::read_hold_row(view, &meter.admission.lease.hold) {
                Some(h) if h.stage == HoldStage::Spent => (0, h.charged, false),
                Some(h) if matches!(h.stage, HoldStage::GivenBack | HoldStage::WrittenOff) => {
                    (0, 0, false)
                }
                Some(h) => (h.amount, 0, true),
                None => (meter.quote.request.hold.amount, 0, true),
            }
        };

        if !occupied && held == 0 && spent == 0 {
            continue;
        }

        usage.push(policy::Use {
            key: meter.quote.effect,
            scope: policy::Scope {
                line: policy::LineKey {
                    provider: meter.quote.provider.clone(),
                    payer: meter.payer,
                    class: policy_line.class.clone(),
                    unit: meter.quote.request.hold.unit.name.clone(),
                },
                place: meter.place,
                account: account_of(Some(&meter.quote)),
                person: Some(meter.quote.person),
                tree: None,
                project: None,
                purpose: None,
            },
            ancestors: meter.quote.parents.clone(),
            at: meter.reserved,
            held,
            spent,
            occupied,
        });
    }

    for (_, row) in view.scan(&core_line::TABLE_HOLD, &[]) {
        let Some(hold) = core_line::hold_row_of(&row) else {
            continue;
        };
        if hold.line != line.line
            || seen_holds.contains(&hold.hold)
            || seen_effects.contains(&hold.hold.0)
        {
            continue;
        }
        let (held, spent, occupied) = match hold.stage {
            HoldStage::Held | HoldStage::HeldOutcomeUnknown | HoldStage::NoHold => {
                (hold.amount, 0, true)
            }
            HoldStage::Spent => (0, hold.charged, false),
            HoldStage::GivenBack | HoldStage::WrittenOff => continue,
        };
        if !occupied && held == 0 && spent == 0 {
            continue;
        }
        seen_effects.insert(hold.hold.0);
        let hold_person = commit::read_receipt(view, &ReceiptId(row.stamp.basis))
            .and_then(|r| r.for_whom.person_id())
            .or(Some(row.stamp.who));
        let hold_place = if row.place.is_inside(place) {
            row.place
        } else {
            *place
        };
        usage.push(policy::Use {
            key: hold.hold.0,
            scope: policy::Scope {
                line: policy_line.clone(),
                place: hold_place,
                account: account_of(None),
                person: hold_person,
                tree: None,
                project: None,
                purpose: None,
            },
            ancestors: Vec::new(),
            at: row.stamp.when,
            held,
            spent,
            occupied,
        });
    }
    (usage, seen_effects)
}

fn collect_policy_usage(
    view: &dyn View,
    scope: &LocalScope,
    line: &LineRow,
    policy_line: &policy::LineKey,
    runtime: &Mutex<Option<Runtime>>,
    current_key: Id,
) -> Vec<policy::Use> {
    let (mut usage, mut seen_effects) = line_usage(view, &scope.place, line, policy_line, |_| None);

    let guard = runtime.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(rt) = guard.as_ref() {
        let mut local_keys: BTreeSet<Id> = rt.durable.attempts.keys().copied().collect();
        local_keys.extend(rt.facts.placements.keys().copied());
        local_keys.extend(committed_journal_keys(&rt.journal_dir));
        for key in local_keys {
            if key == current_key || seen_effects.contains(&key) {
                continue;
            }
            if rt
                .durable
                .attempts
                .get(&key)
                .is_some_and(|m| m.forgotten || m.observed_end.is_some())
            {
                continue;
            }
            if rt.job_control.end(key).ok().flatten().is_some() {
                continue;
            }
            let Ok(Some(record)) = job_journal::committed(&rt.journal_dir, key) else {
                continue;
            };
            if record.state == JournalState::Closed {
                continue;
            }
            seen_effects.insert(key);
            let person = view
                .get(&gpu_part(gpu_kinds::BINDING, record.request.order, &[]))
                .and_then(|r| r.read_in_form::<StoredBinding>().ok())
                .map(|b| b.ticket.target.lead);
            usage.push(policy::Use {
                key,
                scope: policy::Scope {
                    line: policy_line.clone(),
                    place: scope.place,
                    account: None,
                    person,
                    tree: None,
                    project: None,
                    purpose: None,
                },
                ancestors: Vec::new(),
                at: record.request.valid_from,
                held: 0,
                spent: 0,
                occupied: true,
            });
        }
    }

    usage
}

struct LocalEnv<'a> {
    now: Moment,
    machine: MachineId,
    signer: PublicKey,
    generation: u64,
    starter: Id,
    enabled: bool,
    paused: bool,
    scratch: &'a Path,
}

impl Environment for LocalEnv<'_> {
    fn observe(&self, _key: Id) -> Result<Facts, job_journal::Error> {
        let (threads, mem_mib, disk_mib) = host_capacity(self.scratch);
        Ok(Facts {
            now: self.now,
            issuer: self.machine,
            signer: self.signer,
            generation: self.generation,
            starter: self.starter,
            machine: self.machine,
            enabled: self.enabled,
            paused: self.paused,
            draining: false,
            available: true,
            free_threads: threads,
            free_bytes: mem_mib.saturating_mul(MIB),
            free_disk: disk_mib.saturating_mul(MIB),
            free_devices: Vec::new(),
        })
    }
}

/// The environment of a launch that was given this card of the machine: the one device free for it. Whether another job
/// has it is the journal's to say.
struct WithCard<'a> {
    env: LocalEnv<'a>,
    card: Option<cards::Card>,
}

impl Environment for WithCard<'_> {
    fn observe(&self, key: Id) -> Result<Facts, job_journal::Error> {
        let card = self.card.iter().map(|card| card.id.clone());
        Ok(Facts {
            free_devices: card.collect(),
            ..self.env.observe(key)?
        })
    }
}

/// Where the receipts keep what the unit of `key` was started on.
fn ran_on_key(key: Id) -> (Id, String, Id) {
    (key, "ran_on".to_string(), key)
}

/// Asked right before a unit runs; a refusal is the word its order hears.
type Admit<'a> = &'a dyn Fn() -> Result<(), Name>;

struct LocalUnitManager<'a> {
    job_control: &'a JobControl,
    backend: &'a dyn Backend,
    now: Moment,
    launch_req: Option<(&'a UnitRequest, Admit<'a>)>,
}

impl UnitManager for LocalUnitManager<'_> {
    fn create(&self, intent: &Record) -> Result<(), job_journal::Error> {
        let (req, admit) = self.launch_req.ok_or(job_journal::Error::Invalid)?;
        if req.key != intent.key {
            return Err(job_journal::Error::Invalid);
        }
        let launched = self
            .job_control
            .launch_when(req, self.now, self.backend, admit);
        match launched {
            Ok(_) => Ok(()),
            // A unit its host failed to make or start never ran either: its end is recorded.
            Err(UnitError::Barred | UnitError::Failed(_)) => Err(job_journal::Error::Barred),
            Err(UnitError::Pin) => Err(job_journal::Error::Pin),
            Err(UnitError::Exists) => Err(job_journal::Error::Conflict),
            Err(_) => Err(job_journal::Error::Uncertain),
        }
    }

    fn inspect(&self, unit: &str) -> Result<Probe, job_journal::Error> {
        let key = parse_unit_key(unit).ok_or(job_journal::Error::Invalid)?;
        match self.job_control.collect(key, self.backend) {
            Ok(Some(_)) => Ok(Probe::EmptyClean),
            Ok(None) => Ok(Probe::Running),
            Err(UnitError::Late) => match self.job_control.end(key) {
                Ok(Some(_)) => Ok(Probe::EmptyClean),
                _ => Ok(Probe::Unknown),
            },
            Err(_) => Ok(Probe::Unknown),
        }
    }

    fn stop(&self, unit: &str) -> Result<(), job_journal::Error> {
        let key = parse_unit_key(unit).ok_or(job_journal::Error::Invalid)?;
        self.job_control
            .stop(key, self.backend)
            .map_err(|_| job_journal::Error::Uncertain)
    }

    fn kill(&self, unit: &str) -> Result<(), job_journal::Error> {
        let key = parse_unit_key(unit).ok_or(job_journal::Error::Invalid)?;
        self.job_control
            .kill(key, self.backend)
            .map_err(|_| job_journal::Error::Uncertain)
    }
}

fn parse_unit_key(unit: &str) -> Option<Id> {
    let hex = unit.strip_prefix("oneiron-job-")?;
    let bytes = core_base::hex::decode::<33>(hex)?;
    Id::from_stored(&bytes)
}

/// Whether the job's own grace has passed since `at`. A job whose spec is not at hand has a grace without end here:
/// its unit kills it by the grace it was launched with.
fn grace_passed(rt: &Runtime, clock: &dyn Clock, key: Id, at: Moment) -> bool {
    let grace = rt.facts.placement_specs.get(&key).map(|spec| spec.grace_ms);
    let passed = clock.now().authority.0.saturating_sub(at.0);
    grace.is_some_and(|grace| passed >= grace)
}

/// Puts a stop to the unit of `record`, unless one at least as strong stands: the backend took it, and the job's grace
/// has not passed since. A unit that is still there once it has is killed, whatever the kind of its stop. The strongest
/// kind the backend took is kept in mind. An error says that the backend took nothing: the caller asks again.
fn put_stop(
    rt: &mut Runtime,
    backend: &dyn Backend,
    clock: &dyn Clock,
    record: &Record,
    kind: StopKind,
) -> Result<(), job_journal::Error> {
    let key = record.key;
    let put = rt.stops.get(&key).copied();
    let late = put.is_some_and(|put| grace_passed(rt, clock, key, put.at));
    if put.is_some_and(|put| put.kind >= kind) && !late {
        return Ok(());
    }
    let kind = put.map_or(kind, |put| put.kind.max(kind));
    stop_record(rt, backend, clock, record, late || kind == StopKind::Force)?;
    let at = clock.now().authority;
    rt.stops.insert(key, StopPut { kind, at });
    Ok(())
}

fn stop_record(
    rt: &Runtime,
    backend: &dyn Backend,
    clock: &dyn Clock,
    record: &Record,
    by_kill: bool,
) -> Result<Record, job_journal::Error> {
    let now = clock.now().authority;
    let sig = rt.stop_signer.sign(&encode(&record.request));
    let env = LocalEnv {
        now,
        machine: rt.machine,
        signer: rt.stop_signer.public(),
        generation: record.request.generation,
        starter: record.request.starter,
        enabled: true,
        paused: false,
        scratch: &rt.journal_dir,
    };
    let manager = LocalUnitManager {
        job_control: &rt.job_control,
        backend,
        now,
        launch_req: None,
    };
    if by_kill {
        rt.journal.kill(&record.request, &sig, &env, &manager)
    } else {
        rt.journal.stop(&record.request, &sig, &env, &manager)
    }
}

fn poll_unit_end(
    rt: &Runtime,
    backend: &dyn Backend,
    key: Id,
) -> Result<Option<UnitEnd>, UnitError> {
    let manager = LocalUnitManager {
        job_control: &rt.job_control,
        backend,
        now: Moment(0),
        launch_req: None,
    };
    let _ = rt.journal.status(key, &manager);
    match rt.job_control.collect(key, backend) {
        Ok(Some(end)) => Ok(Some(end)),
        Ok(None) => Ok(None),
        Err(UnitError::Late) => rt.job_control.end(key),
        Err(UnitError::Unknown) => rt.job_control.end(key),
        Err(e) => Err(e),
    }
}

fn detached_launch_matches_ticket(ask: &ScopeLaunch, spec: &UnitSpec, ticket: &JobTicket) -> bool {
    let expected_outputs = [
        ticket.deliverable.as_str(),
        crate::detached::VERDICT_FILE,
        crate::detached::COMPLETE_FILE,
    ];
    if ask.outputs.len() != expected_outputs.len()
        || ask
            .outputs
            .iter()
            .zip(expected_outputs.iter())
            .any(|(got, want)| got != want)
        || !ask.request.tools.is_empty()
        || spec.entry != ticket.entry
        || spec.inputs.len() != ticket.inputs.len()
    {
        return false;
    }
    for ((spec_name, spec_hash), (ticket_name, ticket_hash)) in
        spec.inputs.iter().zip(ticket.inputs.iter())
    {
        if spec_name != ticket_name || spec_hash.0 != *ticket_hash {
            return false;
        }
    }
    true
}

fn scan_detached_outputs(
    mirror_root: &Path,
    scratch_root: &Path,
    key: Id,
    exp: &DetachedExpectation,
    expected_model: Option<&str>,
) -> Option<(Vec<ScopeOutput>, String, String)> {
    // Verify pinned mirror entry and inputs are still intact (not stale).
    if read_regular_hash(mirror_root, Path::new(&exp.entry)) != Some(exp.entry_pin) {
        return None;
    }
    for (input_name, hash) in &exp.inputs {
        if read_regular_hash(mirror_root, Path::new(input_name)) != Some(*hash) {
            return None;
        }
    }
    let base = scratch_root.join(key.to_hex());
    let base_meta = fs::symlink_metadata(&base).ok()?;
    if base_meta.file_type().is_symlink() || !base_meta.is_dir() {
        return None;
    }

    let prod_bytes = read_regular_bytes(&base, Path::new(&exp.deliverable))?;
    if prod_bytes.len() > crate::detached::PRODUCT_MAX_BYTES
        || std::str::from_utf8(&prod_bytes).is_err()
    {
        return None;
    }
    let prod_digest = core_base::fingerprint::file_hash(&prod_bytes);

    let verdict_bytes = read_regular_bytes(&base, Path::new(crate::detached::VERDICT_FILE))?;
    let verdict_text = std::str::from_utf8(&verdict_bytes).ok()?;
    let verdict_line = crate::detached::validate_verdict_line(verdict_text)?.to_string();
    let verdict_digest = core_base::fingerprint::file_hash(&verdict_bytes);

    let comp_bytes = read_regular_bytes(&base, Path::new(crate::detached::COMPLETE_FILE))?;
    let completion = crate::detached::parse_completion_strict(&comp_bytes)?;
    if completion.ticket != exp.ticket
        || completion.product != exp.product
        || completion.digest != prod_digest
        || completion.reported_model.trim().is_empty()
        || expected_model.is_some_and(|want| completion.reported_model != want)
    {
        return None;
    }
    let comp_digest = core_base::fingerprint::file_hash(&comp_bytes);

    Some((
        vec![
            ScopeOutput {
                name: exp.deliverable.clone(),
                hash: BlobHash(prod_digest),
                bytes: prod_bytes.len() as u64,
            },
            ScopeOutput {
                name: crate::detached::VERDICT_FILE.to_string(),
                hash: BlobHash(verdict_digest),
                bytes: verdict_bytes.len() as u64,
            },
            ScopeOutput {
                name: crate::detached::COMPLETE_FILE.to_string(),
                hash: BlobHash(comp_digest),
                bytes: comp_bytes.len() as u64,
            },
        ],
        verdict_line,
        completion.reported_model,
    ))
}

/// Publish only the latest signal. The host owns the new file, but the unit runs as
/// another user, so it must be readable inside the unit's private scratch directory.
fn deliver_signal(scratch: &Path, act: Id, at: Moment, signal: Signal) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    let control = match signal {
        Signal::Checkpoint(percent) => serde_json::json!({
            "act": act, "at_ms": at.0, "kind": "checkpoint", "percent": percent
        }),
        Signal::Warning => serde_json::json!({"act": act, "at_ms": at.0, "kind": "warning"}),
    };
    ensure_protected_dir(scratch).map_err(std::io::Error::other)?;
    // Never open an existing scratch file for writing, even a staging file.
    let mut nonce = [0; 16];
    getrandom::getrandom(&mut nonce).map_err(|e| std::io::Error::other(e.to_string()))?;
    let temp = scratch.join(format!(
        ".oneiron-signal-{}.tmp",
        core_base::hex::encode(&nonce)
    ));
    let mut file = File::create_new(&temp)?;
    let result = file
        .write_all(control.to_string().as_bytes())
        .and_then(|_| file.set_permissions(fs::Permissions::from_mode(0o444)))
        .and_then(|_| file.sync_all())
        .and_then(|_| fs::rename(&temp, scratch.join("oneiron-signal.json")));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

/// The unit publishes the completed digest and time together, not on receiving the request.
fn completed_checkpoint(scratch: &Path, key: Id) -> Option<CheckpointSeen> {
    let marker = Path::new(&key.to_hex()).join("oneiron-checkpoint.json");
    let (dir, leaf) = walk_no_symlink(scratch, &marker)?;
    let (file, stat) = open_regular_at(&dir, leaf)?;
    // Bound the read of a unit-controlled file and reject a changing length.
    let len = u64::try_from(stat.st_size).ok()?;
    if len > 4_096 {
        return None;
    }
    let mut bytes = Vec::new();
    if file.take(len + 1).read_to_end(&mut bytes).ok()? as u64 != len {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

fn observe_scope_state(
    rt: &mut Runtime,
    backend: &dyn Backend,
    state_root: &Path,
    mirror_root: &Path,
    scratch_root: &Path,
    key: Id,
    fallback_record: Option<&Record>,
) -> ScopeState {
    if let Some(meta) = rt.durable.attempts.get(&key)
        && meta.forgotten
    {
        return ScopeState::NotKnown;
    }
    let manager = LocalUnitManager {
        job_control: &rt.job_control,
        backend,
        now: Moment(0),
        launch_req: None,
    };
    let status = rt.journal.status(key, &manager);
    let observed_end = match rt.job_control.end(key) {
        Ok(Some(end)) => Some(ObservedEnd::from(&end)),
        _ => rt
            .durable
            .attempts
            .get(&key)
            .and_then(|m| m.observed_end.clone()),
    };
    if let Some(end) = observed_end {
        let (declared, detached) = rt
            .durable
            .attempts
            .get(&key)
            .map(|m| (m.outputs.clone(), m.detached.clone()))
            .unwrap_or_default();
        if let Some(meta) = rt.durable.attempts.get_mut(&key) {
            meta.observed_end = Some(end.clone());
        }
        // A unit that never ran, barred or failed by its host, left nothing to look for.
        if matches!(end.cause, StoredCause::Barred | StoredCause::Failed) {
            let mut end = end.to_gpu_end();
            if let Ok(Some(word)) = rt.job_control.barred(key) {
                end.cause = word;
            }
            return ScopeState::Ended {
                end,
                outputs: Vec::new(),
            };
        }
        if let Some(exp) = detached {
            if end.cause == StoredCause::Exited && end.exit == Some(0) {
                let expected = crate::native_job::expected_model_for(state_root, key)
                    .and_then(|model| Ok((model, crate::native_job::handed_for(state_root, key)?)));
                let (expected_model, handed) = match expected {
                    Ok(expected) => expected,
                    Err(_) => {
                        if let Some(meta) = rt.durable.attempts.get_mut(&key) {
                            meta.verified_outcome = None;
                        }
                        return ScopeState::Ended {
                            end: GpuEnd {
                                cause: gpu_words::OUTPUT_MISMATCH,
                                occupied_ms: end.empty.0.saturating_sub(end.start.0),
                                exit: end.exit,
                                checkpoint: None,
                            },
                            outputs: Vec::new(),
                        };
                    }
                };
                return match scan_detached_outputs(
                    mirror_root,
                    scratch_root,
                    key,
                    &exp,
                    expected_model.as_deref(),
                )
                // A native turn's product is what its host kept as handed in, and nothing else.
                .filter(|(outputs, ..)| {
                    handed.is_none_or(|digest| {
                        outputs
                            .first()
                            .is_some_and(|product| product.hash == BlobHash(digest))
                    })
                }) {
                    Some((outputs, verdict_line, reported_model)) => {
                        if let Some(meta) = rt.durable.attempts.get_mut(&key) {
                            meta.verified_outcome = Some((verdict_line, reported_model));
                        }
                        ScopeState::Ended {
                            end: end.to_gpu_end(),
                            outputs,
                        }
                    }
                    None => {
                        if let Some(meta) = rt.durable.attempts.get_mut(&key) {
                            meta.verified_outcome = None;
                        }
                        ScopeState::Ended {
                            end: GpuEnd {
                                cause: gpu_words::OUTPUT_MISMATCH,
                                occupied_ms: end.empty.0.saturating_sub(end.start.0),
                                exit: end.exit,
                                checkpoint: None,
                            },
                            outputs: Vec::new(),
                        }
                    }
                };
            }
            return ScopeState::Ended {
                end: end.to_gpu_end(),
                outputs: Vec::new(),
            };
        }
        // A trainer's attempt that keeps checkpoints has its last whole ones kept, and its end names the latest.
        let checkpoint = training::at_end(state_root, scratch_root, key);
        let outputs = collect_existing_outputs(scratch_root, key, &declared);
        let mut end = end.to_gpu_end();
        end.checkpoint = end.checkpoint.or(checkpoint);
        return ScopeState::Ended { end, outputs };
    }
    match status {
        Ok(Some(record)) => match record.state {
            JournalState::Intent | JournalState::Running => ScopeState::Running {
                cutoff_at: Some(record.request.cutoff),
            },
            JournalState::Stopping => ScopeState::Stopping,
            JournalState::Uncertain => ScopeState::CannotTell,
            JournalState::Closed => ScopeState::CannotTell,
        },
        Ok(None) => match fallback_record {
            Some(r) if r.state == JournalState::Stopping => ScopeState::Stopping,
            Some(r) if matches!(r.state, JournalState::Intent | JournalState::Running) => {
                ScopeState::Running {
                    cutoff_at: Some(r.request.cutoff),
                }
            }
            _ => ScopeState::NotKnown,
        },
        Err(_) => ScopeState::CannotTell,
    }
}

fn collect_existing_outputs(scratch_root: &Path, key: Id, declared: &[String]) -> Vec<ScopeOutput> {
    let base = scratch_root.join(key.to_hex());
    let mut out = Vec::new();
    for name in declared {
        let rel = Path::new(name);
        if !is_plain(rel) {
            continue;
        }
        if let Some((hash, bytes)) = read_regular_file_hash(&base, rel) {
            out.push(ScopeOutput {
                name: name.clone(),
                hash,
                bytes,
            });
        }
    }
    out
}

/// What the unit of `key`, which runs on a rented box, has written so far of the outputs its workload names; `None` for
/// any other unit. A file is read again only once its length or the time it was written changed: a look-up comes at every
/// pass, and a checkpoint may be large.
fn outputs_so_far(rt: &mut Runtime, scratch_root: &Path, key: Id) -> Option<Vec<ScopeOutput>> {
    let mut before = rt.so_far.remove(&key).unwrap_or_default();
    let declared = rt.facts.placement_outputs.get(&key);
    let declared = declared.filter(|_| rt.facts.on_a_box.contains(&key))?;
    let mut now = BTreeMap::new();
    for name in declared {
        // Its length and its time are taken before it is read: a write meanwhile is seen at the next look-up.
        let Ok(told) = fs::symlink_metadata(scratch_root.join(key.to_hex()).join(name)) else {
            continue;
        };
        let file = (told.len(), told.modified().ok());
        let as_before = before.remove(name).filter(|kept| kept.file == file);
        let read = || collect_existing_outputs(scratch_root, key, std::slice::from_ref(name)).pop();
        let output = as_before.map(|kept| kept.output).or_else(read);
        now.extend(output.map(|output| (name.clone(), SoFar { file, output })));
    }
    let told = now.values().map(|kept| kept.output.clone()).collect();
    rt.so_far.insert(key, now);
    Some(told)
}

fn proved_pre_send_loss(
    before_send_failed: &BTreeSet<IntentKey>,
    intents: &[(IntentKey, IntentState)],
    runtime: &Mutex<Option<Runtime>>,
    key: Id,
) -> Option<Id> {
    if intents.is_empty() {
        return None;
    }
    let mut before_send_key = None;
    for (intent_key, state) in intents {
        if *state != IntentState::Closed || !before_send_failed.contains(intent_key) {
            return None;
        }
        before_send_key = Some(*intent_key);
    }
    let intent_key = before_send_key?;
    let guard = runtime.lock().unwrap_or_else(PoisonError::into_inner);
    let rt = guard.as_ref()?;
    if job_journal::committed(&rt.journal_dir, key)
        .ok()
        .flatten()
        .is_some()
        || rt.job_control.end(key).ok().flatten().is_some()
    {
        return None;
    }
    Some(Id::of(
        PURPOSE_NOT_SENT,
        &[
            key.as_bytes(),
            intent_key.call.0.as_bytes(),
            &intent_key.number.to_be_bytes(),
        ],
    ))
}

fn ensure_protected_dir(dir: &Path) -> Result<(), Refusal> {
    match fs::symlink_metadata(dir) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_dir() {
                return Err(invalid_scope(format!(
                    "{} must be a directory, not a symlink",
                    dir.display()
                )));
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if (meta.mode() & 0o077) != 0 {
                    return Err(invalid_scope(format!(
                        "{} must have no group/other permissions",
                        dir.display()
                    )));
                }
            }
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir_all(dir)
                .map_err(|e| invalid_scope(format!("create {}: {e}", dir.display())))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
                    .map_err(|e| invalid_scope(format!("chmod {}: {e}", dir.display())))?;
            }
            Ok(())
        }
        Err(e) => Err(invalid_scope(format!("stat {}: {e}", dir.display()))),
    }
}

fn open_or_create_signers(signer_dir: &Path) -> Result<(PurposeSigner, PurposeSigner), Refusal> {
    let mut ks = Keystore::open(signer_dir)
        .map_err(|e| invalid_scope(format!("open local-scope signer keystore: {e}")))?;
    let handle_path = signer_dir.join("journal.handle");
    let handle = if handle_path.exists() {
        let bytes = fs::read(&handle_path)
            .map_err(|e| invalid_scope(format!("read local-scope signer handle: {e}")))?;
        let handle: KeyHandle = decode_exact(&bytes)
            .ok_or_else(|| invalid_scope("corrupt local-scope signer handle"))?;
        if !ks.holds(&handle) {
            return Err(invalid_scope(
                "local-scope signer key missing from keystore",
            ));
        }
        handle
    } else {
        let handle = ks
            .try_generate()
            .map_err(|e| invalid_scope(format!("generate local-scope signer key: {e}")))?;
        ks.save()
            .map_err(|e| invalid_scope(format!("save local-scope signer keystore: {e}")))?;
        let encoded = encode(&handle);
        let next = signer_dir.join("journal.handle.next");
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let mut f = opts
            .open(&next)
            .map_err(|e| invalid_scope(format!("write signer handle: {e}")))?;
        f.write_all(&encoded)
            .and_then(|_| f.sync_all())
            .map_err(|e| invalid_scope(format!("sync signer handle: {e}")))?;
        fs::rename(&next, &handle_path)
            .map_err(|e| invalid_scope(format!("rename signer handle: {e}")))?;
        handle
    };
    let start = ks
        .signer_for(&handle, job_journal::START)
        .ok_or_else(|| invalid_scope("local-scope start signer unavailable"))?;
    let stop = ks
        .signer_for(&handle, job_journal::STOP)
        .ok_or_else(|| invalid_scope("local-scope stop signer unavailable"))?;
    Ok((start, stop))
}

/// The stop due now of a job whose order is cancelled, by the rule the serving loop goes by. The loop tells the
/// workload to write its checkpoint; when it has not by the end of the window past which a silent machine counts as
/// gone, and of the job's own grace, no loop serves here, and the job is stopped as it is.
fn stop_due(
    cancel: &CancelRow,
    pin: &WorkloadPin,
    window_ms: u64,
    now: Moment,
) -> Option<StopKind> {
    let unheard = window_ms.saturating_add(gpu_pin::grace_ms(pin).unwrap_or(0));
    match gpu_stop::due(cancel, Some(pin), now) {
        gpu_stop::Due::Stop(kind) => Some(kind),
        gpu_stop::Due::Checkpoint if fit::window_passed(cancel.at, now, unheard) => {
            Some(cancel.kind)
        }
        gpu_stop::Due::Checkpoint | gpu_stop::Due::Wait => None,
    }
}

fn collect_vault_facts(read: &ReadState, scope: &LocalScope, machine: Id) -> VaultFacts {
    let view = &read.snapshot;
    let owners = read.folded.owners().to_vec();
    let chain = judge::parent_chain_of(read, &scope.place).unwrap_or_default();
    let gpu =
        judge::settings_in_force(read, &pack_gpu_jobs::PACK, &chain, None).unwrap_or_default();
    let execution_on = gpu
        .get(&gpu_keys::MACHINE_EXECUTION)
        .and_then(Value::as_name)
        .is_some_and(|n| n.as_str() == "on")
        && execution_set_by_owner_or_paired_switch(read, &owners, machine);
    let filled_by_linux_scope = gpu
        .get(&gpu_keys::SCOPE_FILLED_BY)
        .and_then(Value::as_text)
        .is_some_and(|t| t == PROVIDER_NAME)
        && setting_set_by_owner_at_machine_or_vault(
            view,
            &owners,
            &gpu_keys::SCOPE_FILLED_BY,
            machine,
        );
    let network_empty = gpu
        .get(&gpu_keys::MACHINE_NETWORK)
        .and_then(Value::as_list)
        .is_none_or(|list| list.is_empty());

    let k1_clock_ok = k1_wake_clock_setting_ok(read, &owners, scope.place);
    let clock_key = Name::new("talk.wake.clock");
    let wake_clock = read_owner_setting_value(&read.snapshot, &owners, &clock_key, None);
    let resumed_notes = collect_resumed_wake_pause_notes(&read.snapshot, &owners);
    let k1_resumed = k1_clock_ok && resumed_notes.contains_key(&scope.place);
    let room_valid = room_has_lead(read, scope.room, scope.place, scope.lead);
    let line_generation = core_line::read_line(view, &LineId(scope.line))
        .filter(|l| l.issuer == MachineId(machine) && l.unit.class == UnitClass::ComputeSeconds)
        .map(|l| l.generation);

    let mut cancelled_orders = BTreeSet::new();
    for (raw_key, _) in view.scan(&gpu_kinds::CANCEL, &[]) {
        if let Some((order_id, _)) = gpu_parted(&raw_key) {
            cancelled_orders.insert(order_id);
        }
    }

    let stale_after = gpu
        .get(&gpu_keys::OFFER_STALE_AFTER_MS)
        .and_then(Value::as_int)
        .unwrap_or(OFFER_STALE_AFTER_MS);
    let window_ms = u64::try_from(stale_after).unwrap_or(0);
    let mut stops_due = BTreeMap::new();
    let mut placements = BTreeMap::new();
    let mut valid_bindings = BTreeSet::new();
    let mut placement_outputs = BTreeMap::new();
    let mut on_a_box = BTreeSet::new();
    let mut placement_specs = BTreeMap::new();
    let mut detached_tickets = BTreeMap::new();
    let mut detached_valid = BTreeSet::new();
    let mut native_vault_valid = BTreeSet::new();
    for (raw_key, row) in view.scan(&gpu_kinds::PLACEMENT, &[]) {
        if row.place != scope.place {
            continue;
        }
        let Some((order_id, rest)) = gpu_parted(&raw_key) else {
            continue;
        };
        let Ok(n_bytes) = <[u8; 2]>::try_from(rest) else {
            continue;
        };
        let n = u16::from_be_bytes(n_bytes);
        let Ok(placement) = row.read_in_form::<PlacementRow>() else {
            continue;
        };
        if placement.machine != machine {
            continue;
        }
        if placement.box_id.is_some() {
            on_a_box.insert(placement.key);
        }
        if let Some(order_row) = view
            .get(&RowKey::by_id(gpu_kinds::ORDER, order_id))
            .and_then(|r| r.read_in_form::<OrderRow>().ok())
            && let Some(workload) = view
                .get(&RowKey::by_id(gpu_kinds::WORKLOAD, order_row.workload))
                .and_then(|r| r.read_in_form::<WorkloadRow>().ok())
        {
            if let Some(cancel) = view
                .get(&gpu_part(gpu_kinds::CANCEL, order_id, &[]))
                .and_then(|r| r.read_in_form::<CancelRow>().ok())
            {
                let due = stop_due(&cancel, &workload.pin, window_ms, read.times.authority);
                stops_due.insert(placement.key, due);
            }
            placement_outputs.insert(placement.key, workload.pin.outputs);
            if let Some(spec) = decode_exact::<UnitSpec>(&workload.pin.spec) {
                placement_specs.insert(placement.key, spec);
            }
        }
        let binding = view
            .get(&gpu_part(gpu_kinds::BINDING, order_id, &[]))
            .and_then(|r| r.read_in_form::<StoredBinding>().ok())
            .filter(|b| valid_local_binding(b, machine, scope.place, scope.room));
        let deadline = binding.as_ref().map(|b| b.ticket.deadline);
        if let Some(b) = binding {
            valid_bindings.insert(placement.key);
            if b.ticket.rule.starts_with(crate::detached::PLAN_V1_PREFIX) {
                if crate::detached::validate_live_selection(read, &b.ticket, read.times.authority) {
                    detached_valid.insert(placement.key);
                }
                if request_note_stands(view, &b.ticket)
                    && task_versions_still_stand(view, &b.ticket.assignment)
                {
                    native_vault_valid.insert(placement.key);
                }
                detached_tickets.insert(placement.key, b.ticket);
            }
        }
        placements.insert(placement.key, (order_id, n, deadline));
    }

    let mut before_send_failed = BTreeSet::new();
    for (_, row) in view.scan(&core_gate::kinds::TABLE_INTENT, &[]) {
        if let Ok(intent) = row.read_in_form::<core_gate::effect::rows::IntentRow>()
            && intent.state == IntentState::Closed
            && matches!(
                intent.outcome,
                Some(IntentOutcome::Failed {
                    before_send: true,
                    ..
                })
            )
        {
            before_send_failed.insert(intent.key);
        }
    }

    VaultFacts {
        execution_on,
        filled_by_linux_scope,
        network_empty,
        k1_resumed,
        wake_clock,
        room_valid,
        line_generation,
        cancelled_orders,
        stops_due,
        placements,
        valid_bindings,
        placement_outputs,
        on_a_box,
        placement_specs,
        detached_tickets,
        detached_valid,
        native_vault_valid,
        resumed_notes,
        before_send_failed,
        marks: live_marks(
            read,
            &core_setting::ReadAt {
                chain,
                person: None,
                machine: Some(machine),
                item: None,
                row: None,
            },
            &owners,
        ),
        measured: ever_measured(view, machine),
    }
}

/// This machine's admission marks from the signed Settings themselves, never from a copy that
/// travelled: the value in force and the persons behind the acts that set it, by the pack's rule.
fn live_marks(read: &ReadState, at: &core_setting::ReadAt, owners: &[PersonId]) -> EffectiveMarks {
    let owners: Vec<Id> = owners.iter().map(|owner| owner.0).collect();
    let signer = |act: &Id| {
        let signed = core_vault::log::act(&read.snapshot, &core_vault::ActId(*act))?;
        let by_key = || read.folded.people.person_of_key(&signed.body.signer);
        signed
            .body
            .actor
            .or_else(|| by_key().map(|person| person.0))
    };
    let mark = |key: &Name, default: VerifiedMark, risky: bool| {
        let origin = core_setting::value_with_origin(
            &read.snapshot,
            &read.folded.setting,
            &read.tables.keys,
            &pack_gpu_jobs::PACK,
            key,
            at,
            read.folded.rooted,
        );
        match origin {
            Ok(origin) if !risky || origin.mark == SetBy::Risky => {
                // An act nobody can be named for proves nothing; it is no absence of an act.
                let signers: Vec<_> = origin.acts.iter().map(signer).collect();
                // `None`: the catalogue has no number of its own.
                let default = default.value().and_then(|v| i64::try_from(v).ok());
                admission::verified_mark(&origin.in_force.value, default, &signers, &owners)
            }
            _ => VerifiedMark::Unproved,
        }
    };
    let default = EffectiveMarks::defaults();
    EffectiveMarks {
        pressure_high_permille: mark(
            &gpu_keys::MACHINE_PRESSURE_HIGH_PERMILLE,
            default.pressure_high_permille,
            true,
        ),
        free_floor_permille: mark(
            &gpu_keys::MACHINE_FREE_FLOOR_PERMILLE,
            default.free_floor_permille,
            true,
        ),
        stale_after_ms: mark(&STALE_AFTER_MS, default.stale_after_ms, false),
    }
}

/// Whether the vault holds a reading of `machine`, or the pack wrote it down as measured; a row
/// that does not read counts as one.
fn ever_measured(view: &dyn View, machine: Id) -> bool {
    let row = |kind| view.get(&RowKey::by_id(kind, machine));
    row(fleet::PENDING).is_some()
        || row(fleet::HEAD).is_some()
        || row(fleet::ADMISSION).is_some_and(|row| match row.read_in_form::<AdmissionRecord>() {
            Ok(AdmissionRecord::Policy(policy)) => policy.measured,
            _ => true,
        })
}

/// The first word that bars a start on `machine` with this fresh `load`; the pack's own check.
fn start_barred(machine: Id, load: Option<Load>, facts: &VaultFacts, now: Moment) -> Option<Name> {
    let seen = load.map(|load| Snapshot {
        stamp: Stamp {
            machine,
            membership: 0,
            boot: 0,
            seq: 0,
            at: now,
        },
        age_ms: 0,
        stale: false,
        load,
        places: Vec::new(),
    });
    let observations = Observations {
        snapshot: seen.as_ref(),
        pending: None,
        reading_required: facts.measured,
        policy_paired: true,
        expected_generation: None,
    };
    let blockers = admission::check(machine, &observations, &facts.marks, now);
    blockers.into_iter().next().map(|blocker| blocker.word)
}

/// What the units this host still holds have booked, by the job journal; an attempt that ended
/// books nothing.
fn held_here(rt: &Runtime) -> measure::Held {
    let mut held = measure::Held {
        cuda: job_journal::cuda_held(&rt.journal_dir),
        ..measure::Held::default()
    };
    for (key, meta) in &rt.durable.attempts {
        if meta.forgotten || meta.observed_end.is_some() {
            continue;
        }
        if let Ok(Some(record)) = job_journal::committed(&rt.journal_dir, *key)
            && record.state != JournalState::Closed
        {
            let request = &record.request;
            let (memory, disk) = (request.memory_bytes, request.disk_bytes);
            held.threads = held.threads.saturating_add(u64::from(request.threads));
            held.memory_mib = held.memory_mib.saturating_add(memory.div_ceil(MIB));
            held.disk_mib = held.disk_mib.saturating_add(disk.div_ceil(MIB));
            held.running.push((*key, Some(request.cutoff)));
            if let Some(card) = request.resource.device() {
                held.cards.insert(card.into(), (*key, request.cutoff));
                if let Resource::SharedDevice { memory_mib, .. } = &request.resource {
                    let booked = held.shared_mib.entry(card.into()).or_default();
                    *booked = booked.saturating_add(*memory_mib);
                }
            }
        }
    }
    held
}

fn setting_row_key(key: &Name, machine: Option<Id>) -> RowKey {
    let mut bytes = key.as_str().as_bytes().to_vec();
    bytes.push(0);
    match machine {
        None => bytes.push(0), // SettingPlace::Vault
        Some(id) => {
            bytes.push(3); // SettingPlace::Machine(id)
            bytes.extend_from_slice(&id.to_stored());
        }
    }
    RowKey::new(Name::new("setting.value"), bytes)
}

#[derive(Deserialize)]
struct StoredSettingValueRow {
    #[allow(dead_code)]
    key: Name,
    #[allow(dead_code)]
    place: SettingPlace,
    value: StoredRowValue,
    standing: SlotStanding,
}

#[derive(Deserialize)]
enum StoredRowValue {
    Set(Value),
    Unreadable,
}

fn read_owner_setting_value(
    view: &dyn View,
    owners: &[PersonId],
    key: &Name,
    machine: Option<Id>,
) -> Option<Value> {
    let row = view.get(&setting_row_key(key, machine))?;
    if !is_direct_owner_write(view, owners, &row) {
        return None;
    }
    let stored: StoredSettingValueRow = row.read()?;
    if stored.standing != SlotStanding::Settled {
        return None;
    }
    match stored.value {
        StoredRowValue::Set(v) => Some(v),
        StoredRowValue::Unreadable => None,
    }
}

fn read_owner_machine_or_vault_setting(
    view: &dyn View,
    owners: &[PersonId],
    key: &Name,
    machine: Id,
) -> Option<Value> {
    if view.get(&setting_row_key(key, Some(machine))).is_some() {
        read_owner_setting_value(view, owners, key, Some(machine))
    } else {
        read_owner_setting_value(view, owners, key, None)
    }
}

fn setting_set_by_owner_at_machine_or_vault(
    view: &dyn View,
    owners: &[PersonId],
    key: &Name,
    machine: Id,
) -> bool {
    let row = view
        .get(&setting_row_key(key, Some(machine)))
        .or_else(|| view.get(&setting_row_key(key, None)));
    row.is_some_and(|row| is_direct_owner_write(view, owners, &row))
}

fn is_direct_owner_write(view: &dyn View, owners: &[PersonId], row: &Row) -> bool {
    let writer = PersonId(row.stamp.who);
    if !owners.contains(&writer) {
        return false;
    }
    let Some(receipt) = commit::read_receipt(view, &ReceiptId(row.stamp.basis)) else {
        return false;
    };
    receipt.outer.is_none()
        && receipt.carried.is_none()
        && receipt.actor.kind == HolderKind::Person
        && receipt.actor.id == row.stamp.who
        && owners.contains(&PersonId(receipt.actor.id))
}

/// Returns `true` when `row` is `machine`'s own settled `gpu.machine.execution` slot written
/// by `machine` itself AND paired with both a direct person-signed `gpu.machine.switch` request
/// (by Owner or holder of a vault-level Owner Grant naming `setting.key.gpu.machine.execution`)
/// AND `machine`'s direct `gpu.machine.switch_ack` bound to that exact `setting.set` act (Rule A).
/// A machine acting alone returns `false`.
fn is_paired_machine_execution_write(
    read: &ReadState,
    owners: &[PersonId],
    machine: Id,
    row: &Row,
) -> bool {
    let view: &dyn View = &read.snapshot;
    if read
        .folded
        .setting
        .mark(&gpu_keys::MACHINE_EXECUTION)
        .unwrap_or(SetBy::Risky)
        != SetBy::Risky
    {
        return false;
    }
    let Some(stored) = row.read::<StoredSettingValueRow>() else {
        return false;
    };
    if stored.key != gpu_keys::MACHINE_EXECUTION
        || stored.place != SettingPlace::Machine(machine)
        || stored.standing != SlotStanding::Settled
    {
        return false;
    }
    let StoredRowValue::Set(Value::Name(ref val_name)) = stored.value else {
        return false;
    };
    let Some(mode) = gpu_switch::SwitchMode::from_setting_name(val_name.as_str()) else {
        return false;
    };

    let heads = read.folded.setting.heads(&core_setting::SlotId {
        key: gpu_keys::MACHINE_EXECUTION,
        place: SettingPlace::Machine(machine),
    });
    let [setting_act] = heads.as_slice() else {
        return false;
    };
    let Some(signed) = core_vault::log::act(view, &core_vault::ActId(*setting_act)) else {
        return false;
    };
    let target_machine = MachineId(machine);
    if signed.body.actor.is_some()
        || read.folded.machine.machine_of_key(&signed.body.signer) != Some(target_machine)
        || !read.folded.machine.stood_for(
            &target_machine,
            &signed.id(),
            &signed.body.parents,
            read.folded.ancestry(),
        )
    {
        return false;
    }
    let Some(payload) = core_setting::SettingActPayload::decode(&signed.body.payload) else {
        return false;
    };
    let expected_bytes = core_setting::encode_value(&Value::Name(val_name.clone()));
    let act_writes_slot = payload.writes.iter().any(|w| {
        w.key == gpu_keys::MACHINE_EXECUTION
            && w.place == SettingPlace::Machine(machine)
            && matches!(&w.value, core_setting::Written::Set(bytes) if *bytes == expected_bytes)
    });
    if !act_writes_slot {
        return false;
    }

    let Some((_, req, _)) = crate::outside::machine_switch::verified_request(read, owners, machine)
    else {
        return false;
    };
    if req.mode != mode {
        return false;
    }
    let Some(ack) = crate::outside::machine_switch::verified_ack(view, machine, &req) else {
        return false;
    };
    ack.setting_act == *setting_act
}

/// The default of `gpu.machine.execution` that this vault accepted: what counts where nobody set the key, neither at
/// the machine nor at the vault. An older vault holds the older default until it takes the new one.
fn accepted_execution(view: &dyn View) -> Option<Value> {
    let key = core_setting::default_row_key(&gpu_keys::MACHINE_EXECUTION);
    let row: core_setting::DefaultRow = view.get(&key)?.read()?;
    (row.key == gpu_keys::MACHINE_EXECUTION).then_some(row.value)
}

fn read_execution_setting_value(
    read: &ReadState,
    owners: &[PersonId],
    machine: Id,
) -> Option<Value> {
    if crate::outside::machine_switch::pending_switch_fences(read, owners, machine) {
        return None;
    }
    let view: &dyn View = &read.snapshot;
    if let Some(row) = view.get(&setting_row_key(
        &gpu_keys::MACHINE_EXECUTION,
        Some(machine),
    )) {
        if !is_direct_owner_write(view, owners, &row)
            && !is_paired_machine_execution_write(read, owners, machine, &row)
        {
            return None;
        }
        let stored: StoredSettingValueRow = row.read()?;
        if stored.standing != SlotStanding::Settled {
            return None;
        }
        return match stored.value {
            StoredRowValue::Set(v) => Some(v),
            StoredRowValue::Unreadable => None,
        };
    }
    let vault = setting_row_key(&gpu_keys::MACHINE_EXECUTION, None);
    if view.get(&vault).is_none() {
        return accepted_execution(view);
    }
    read_owner_setting_value(view, owners, &gpu_keys::MACHINE_EXECUTION, None)
}

/// Whether the value in force of `gpu.machine.execution` counts: an Owner's own, one of a paired switch, or the
/// default where nobody set the key; and no pending switch fences the machine.
fn execution_set_by_owner_or_paired_switch(
    read: &ReadState,
    owners: &[PersonId],
    machine: Id,
) -> bool {
    if crate::outside::machine_switch::pending_switch_fences(read, owners, machine) {
        return false;
    }
    let view: &dyn View = &read.snapshot;
    if let Some(row) = view.get(&setting_row_key(
        &gpu_keys::MACHINE_EXECUTION,
        Some(machine),
    )) {
        return is_direct_owner_write(view, owners, &row)
            || is_paired_machine_execution_write(read, owners, machine, &row);
    }
    view.get(&setting_row_key(&gpu_keys::MACHINE_EXECUTION, None))
        .is_none_or(|row| is_direct_owner_write(view, owners, &row))
}

fn is_direct_owner_write_on_gate(gate: &Gate, view: &dyn View, row: &Row) -> bool {
    if !gate.is_owner_person(row.stamp.who) {
        return false;
    }
    let Some(receipt) = commit::read_receipt(view, &ReceiptId(row.stamp.basis)) else {
        return false;
    };
    receipt.outer.is_none()
        && receipt.carried.is_none()
        && receipt.actor.kind == HolderKind::Person
        && receipt.actor.id == row.stamp.who
        && gate.is_owner_person(receipt.actor.id)
}

fn is_paired_machine_execution_write_on_gate(
    gate: &Gate,
    view: &dyn View,
    machine: Id,
    row: &Row,
) -> bool {
    if gate
        .setting_mark(&gpu_keys::MACHINE_EXECUTION)
        .unwrap_or(SetBy::Risky)
        != SetBy::Risky
    {
        return false;
    }
    let Some(stored) = row.read::<StoredSettingValueRow>() else {
        return false;
    };
    if stored.key != gpu_keys::MACHINE_EXECUTION
        || stored.place != SettingPlace::Machine(machine)
        || stored.standing != SlotStanding::Settled
    {
        return false;
    }
    let StoredRowValue::Set(Value::Name(ref val_name)) = stored.value else {
        return false;
    };
    let Some(mode) = gpu_switch::SwitchMode::from_setting_name(val_name.as_str()) else {
        return false;
    };
    let Some((setting_act, who)) =
        gate.setting_slot_signed_act(&gpu_keys::MACHINE_EXECUTION, SettingPlace::Machine(machine))
    else {
        return false;
    };
    if who != Holder::machine(machine) {
        return false;
    }
    let Some(signed) = core_vault::log::act(view, &core_vault::ActId(setting_act)) else {
        return false;
    };
    let Some(payload) = core_setting::SettingActPayload::decode(&signed.body.payload) else {
        return false;
    };
    let expected_bytes = core_setting::encode_value(&Value::Name(val_name.clone()));
    let act_writes_slot = payload.writes.iter().any(|w| {
        w.key == gpu_keys::MACHINE_EXECUTION
            && w.place == SettingPlace::Machine(machine)
            && matches!(&w.value, core_setting::Written::Set(bytes) if *bytes == expected_bytes)
    });
    if !act_writes_slot {
        return false;
    }
    let Some((_, req, _)) = crate::outside::machine_switch::verified_request_with(
        view,
        machine,
        |person, place, at| {
            gate.person_may_change_risky_setting(person, &gpu_keys::MACHINE_EXECUTION, place, at)
        },
    ) else {
        return false;
    };
    if req.mode != mode {
        return false;
    }
    let Some(ack) = crate::outside::machine_switch::verified_ack(view, machine, &req) else {
        return false;
    };
    ack.setting_act == setting_act
}

/// Checks whether `machine`'s `gpu.machine.execution` Setting on `gate` stands as `"on"`
/// under either a direct Owner write or Rule A's paired-machine switch proof, or by the
/// vault's accepted default where nobody set the key, with no pending switch fence standing.
pub fn execution_on_authorized(gate: &Gate, machine: Id) -> bool {
    let snapshot = gate.store_snapshot();
    let view: &dyn View = &snapshot;
    if crate::outside::machine_switch::pending_switch_fences_with(
        view,
        machine,
        |person, place, at| {
            gate.person_may_change_risky_setting(person, &gpu_keys::MACHINE_EXECUTION, place, at)
        },
        || crate::outside::machine_switch::live_person_setting_act_on_gate(gate, machine),
    ) {
        return false;
    }
    let value = if let Some(row) = view.get(&setting_row_key(
        &gpu_keys::MACHINE_EXECUTION,
        Some(machine),
    )) {
        if !is_direct_owner_write_on_gate(gate, view, &row)
            && !is_paired_machine_execution_write_on_gate(gate, view, machine, &row)
        {
            return false;
        }
        let Some(stored) = row.read::<StoredSettingValueRow>() else {
            return false;
        };
        if stored.standing != SlotStanding::Settled {
            return false;
        }
        match stored.value {
            StoredRowValue::Set(v) => Some(v),
            StoredRowValue::Unreadable => None,
        }
    } else if let Some(row) = view.get(&setting_row_key(&gpu_keys::MACHINE_EXECUTION, None)) {
        if !is_direct_owner_write_on_gate(gate, view, &row) {
            return false;
        }
        let Some(stored) = row.read::<StoredSettingValueRow>() else {
            return false;
        };
        if stored.standing != SlotStanding::Settled {
            return false;
        }
        match stored.value {
            StoredRowValue::Set(v) => Some(v),
            StoredRowValue::Unreadable => None,
        }
    } else {
        accepted_execution(view)
    };
    value
        .and_then(|v| v.as_name().cloned())
        .is_some_and(|n| n.as_str() == "on")
}

fn owner_settings_active(read: &ReadState, owners: &[PersonId], machine: Id, place: Place) -> bool {
    let view: &dyn View = &read.snapshot;
    let exec_ok = read_execution_setting_value(read, owners, machine)
        .and_then(|v| v.as_name().cloned())
        .is_some_and(|n| n.as_str() == "on");
    let filler_ok =
        read_owner_machine_or_vault_setting(view, owners, &gpu_keys::SCOPE_FILLED_BY, machine)
            .and_then(|v| v.as_text().map(str::to_owned))
            .is_some_and(|t| t == PROVIDER_NAME);
    let net_ok = [Some(machine), None].into_iter().all(|slot| {
        view.get(&setting_row_key(&gpu_keys::MACHINE_NETWORK, slot))
            .and_then(|r| r.read::<StoredSettingValueRow>())
            .is_none_or(|s| match s.value {
                StoredRowValue::Set(Value::List(l)) => l.is_empty(),
                StoredRowValue::Set(Value::Absent) => true,
                _ => false,
            })
    });
    let wake_ok = read_owner_setting_value(view, owners, &Name::new("talk.wake.clock"), None)
        .is_some_and(|v| valid_wake_clock_value(&v, place));
    exec_ok && filler_ok && net_ok && wake_ok
}

fn k1_wake_clock_setting_ok(read: &ReadState, owners: &[PersonId], place: Place) -> bool {
    let key = Name::new("talk.wake.clock");
    let Some(raw) = read_owner_setting_value(&read.snapshot, owners, &key, None) else {
        return false;
    };
    valid_wake_clock_value(&raw, place)
}

/// Whether the Owner's K1 stands for the attempt `key`: clock and resume at this scope's own place, or, for a native
/// job whose win is armed, this place's resume with the clock where that win was won. That job's own check asks for
/// both of its stops besides (`native_job::win_stands_now`).
fn k1_stands(facts: &VaultFacts, scope: &LocalScope, key: Id) -> bool {
    let clocked = |at| {
        let clock = facts.wake_clock.as_ref();
        clock.is_some_and(|clock| valid_wake_clock_value(clock, at))
    };
    facts.k1_resumed
        || facts.resumed_notes.contains_key(&scope.place)
            && crate::native_job::won_at(&scope.state, key).is_some_and(clocked)
}

fn valid_wake_clock_value(value: &Value, place: Place) -> bool {
    let Value::Map(places) = value else {
        return false;
    };
    let AtPlace::One(_, Value::Map(fields)) = AtPlace::of(places, &place) else {
        return false;
    };
    let positive = |k: &str| match fields.get(k)? {
        Value::Int(n) if *n > 0 => u64::try_from(*n).ok(),
        _ => None,
    };
    let (Some(gap), Some(_per_hour), Some(deadline)) = (
        positive("gap_s"),
        positive("per_hour"),
        positive("deadline_s"),
    ) else {
        return false;
    };
    fields.len() == 3 && gap.checked_mul(1_000).is_some() && deadline.checked_mul(1_000).is_some()
}

fn note_kind(kind: &Name) -> bool {
    matches!(kind.as_str(), "notes.note" | "notes.private_note")
}

fn has_wake_pause_tag(row: &Row) -> bool {
    if !note_kind(&row.kind) {
        return false;
    }
    let Some(body) = row.body::<EntityBody>() else {
        return false;
    };
    body.fields
        .get("tags")
        .is_some_and(|s| s.lines().any(|t| t == "wake-pause"))
}

fn k1_wake_pause_resumed_note_id(
    snapshot: &core_store::Snapshot,
    owners: &[PersonId],
    place: Place,
) -> Option<Id> {
    use core_rows::store::WholeView as _;
    let view: &dyn View = snapshot;
    let mut latest: Option<(Moment, u64, RowKey, Row)> = None;
    for (raw, row) in view.scan(&TABLE_ENTITY, &[]) {
        if row.place != place || !has_wake_pause_tag(&row) {
            continue;
        }
        let key = RowKey::new(TABLE_ENTITY, raw);
        let commit = snapshot.written_at(&key).unwrap_or(0);
        if latest
            .as_ref()
            .is_none_or(|(when, c, k, _)| (row.stamp.when, commit, &key) > (*when, *c, k))
        {
            latest = Some((row.stamp.when, commit, key, row));
        }
    }
    let (resumed_at, resumed_commit, resumed_key, row) = latest?;
    let body = row.body::<EntityBody>()?;
    if body.label != "resumed" || !owners.contains(&PersonId(row.stamp.who)) {
        return None;
    }
    // Ensure no newer archived or removed wake-pause note supersedes this resume decision.
    for (bytes, archive) in view.scan(&TABLE_ARCHIVED, &[]) {
        if archive.place != place {
            continue;
        }
        let Some(other) = core_memory::row_of_archive_key(&RowKey::new(TABLE_ARCHIVED, bytes))
        else {
            continue;
        };
        if other == resumed_key {
            return None;
        }
        if other.table == TABLE_ENTITY
            && let Some(r) = view.get(&other)
            && has_wake_pause_tag(&r)
        {
            let other_commit = snapshot.written_at(&other).unwrap_or(0);
            if (r.stamp.when, other_commit) >= (resumed_at, resumed_commit) {
                return None;
            }
        }
    }
    for (bytes, mark) in view.scan(&TABLE_MARK, &[]) {
        if mark.place.world != place.world {
            continue;
        }
        let key = RowKey::new(TABLE_MARK, bytes);
        let mark_commit = snapshot.written_at(&key).unwrap_or(0);
        if (mark.stamp.when, mark_commit) <= (resumed_at, resumed_commit) {
            continue;
        }
        if let Some(other) = core_memory::row_of_mark_key(&key)
            && other.table == TABLE_ENTITY
            && mark
                .body::<core_memory::Mark>()
                .is_none_or(|m| m.kept_kind().is_none_or(note_kind))
        {
            return None;
        }
    }
    Id::from_stored(&resumed_key.key)
}

/// The Owner's standing `resumed` note of each place with a wake control, in the vault as `read` shows it.
pub(crate) fn resumed_notes(read: &ReadState) -> BTreeMap<Place, Id> {
    collect_resumed_wake_pause_notes(&read.snapshot, read.folded.owners())
}

fn collect_resumed_wake_pause_notes(
    snapshot: &core_store::Snapshot,
    owners: &[PersonId],
) -> BTreeMap<Place, Id> {
    let view: &dyn View = snapshot;
    let mut places = BTreeSet::new();
    for (_, row) in view.scan(&TABLE_ENTITY, &[]) {
        if has_wake_pause_tag(&row) {
            places.insert(row.place);
        }
    }
    let mut out = BTreeMap::new();
    for place in places {
        if let Some(note_id) = k1_wake_pause_resumed_note_id(snapshot, owners, place) {
            out.insert(place, note_id);
        }
    }
    out
}

fn request_note_stands(view: &dyn View, ticket: &JobTicket) -> bool {
    let path = &ticket.target;
    let key = RowKey::by_id(TABLE_ENTITY, path.request);
    let Some(note) = core_memory::narrowed::read_row(view, &key) else {
        return false;
    };
    if note.kind.as_str() != "notes.note" || note.place != path.place || note.stamp.who != path.lead
    {
        return false;
    }
    let Some(body) = note.body::<EntityBody>() else {
        return false;
    };
    let reference = format!("ticket:{}", ticket.ticket.to_hex());
    let Some(text) =
        core_memory::narrowed::read_document(view, core_rows::memory::EntityId(path.request))
    else {
        return false;
    };
    let Some(tags) = body.fields.get("tags") else {
        return false;
    };
    text == reference
        && body.label == format!("request job: {reference}")
        && body
            .fields
            .get("kind")
            .is_some_and(|kind| kind == "observation")
        && ["request", "request-job"]
            .iter()
            .all(|want| tags.lines().any(|tag| tag == *want))
}

fn task_versions_still_stand(view: &dyn View, seen: &pack_gpu_jobs::forms::DispatchSeen) -> bool {
    let task_key = RowKey::by_id(TABLE_ENTITY, seen.task);
    if seen.versions.is_empty() {
        return view.get(&task_key).is_none();
    }
    if core_memory::narrowed::read_row(view, &task_key).is_none() {
        return false;
    }
    let mut keys = BTreeSet::from([task_key]);
    for table in [
        "tasks.fact",
        "tasks.result",
        "tasks.report",
        "memory.document",
    ]
    .map(Name::new)
    {
        let rows = view.scan(&table, &seen.task.to_stored());
        keys.extend(
            rows.into_iter()
                .map(|(key, _)| RowKey::new(table.clone(), key)),
        );
    }
    if keys.iter().ne(seen.versions.iter().map(|(key, _)| key)) {
        return false;
    }
    for (key, version) in &seen.versions {
        let Some(row) = view.get(key) else {
            return false;
        };
        if row.version() != *version {
            return false;
        }
    }
    true
}

fn room_has_lead(read: &ReadState, room: Id, place: Place, lead: Id) -> bool {
    let Some(row) = read
        .snapshot
        .get(&RowKey::by_id(Name::new("scope.room"), room))
    else {
        return false;
    };
    if row.place != place || !read.folded.people.is_in(&PersonId(lead)) {
        return false;
    }
    let Some(verb) = core_gate_bodies::core_body::all()
        .into_iter()
        .find(|v| v.decl.name == READ_ROSTER)
    else {
        return false;
    };
    let actor = Holder::person(PersonId(lead));
    let scope = judge::scope_now(read, &actor, &place)
        .unwrap_or_else(|| core_rows::scope::ScopeValue::nothing(lead, read.times.authority));
    let cx = ActContext {
        act: Id::of(
            Purpose::new("host.local_scope.roster_check"),
            &[room.as_bytes()],
        ),
        actor,
        for_whom: actor,
        place,
        at: read.times.authority,
        settings: BTreeMap::new(),
        scope,
    };
    let query = ScopeRosterQuery {
        of: room,
        within: Window::ALWAYS,
        labels: false,
    };
    let input = ActInput {
        args: encode(&query),
        ..ActInput::default()
    }
    .encode();
    let no_blobs = |_: &RowKey| Vec::new();
    let no_children = |_: &RowKey, _: &str| Vec::new();
    let no_live_held = |_: &core_pack::CatalogueRow| Ok(std::collections::BTreeSet::new());
    let facts = core_gate::types::CoreFacts {
        folded: &read.folded,
        tables: &read.tables,
        machine: read.machine,
        copy: read.copy,
        times: read.times,
        signer: None,
        large_bytes_of: &no_blobs,
        called_by: None,
        parent_fields: &[],
        children_in_vault: &no_children,
        live_held_of: &no_live_held,
        grant_basis: GrantBasis::None,
        heard_rows: None,
        person_labels_of: &|_| None,
    };
    let Ok(ans) = (verb.run)(&cx, &read.snapshot, &input, &facts) else {
        return false;
    };
    let Ok(Some(roster)) = postcard::from_bytes::<Option<ScopeRoster>>(&ans.output) else {
        return false;
    };
    !roster.private_thread && roster.member(&lead).is_some_and(|m| m.in_now)
}

/// Walks every component of `rel` below `base` without following a symlink at any component,
/// returning the open parent directory handle and the final normal component name.
pub(super) fn walk_no_symlink<'a>(base: &Path, rel: &'a Path) -> Option<(OwnedFd, &'a OsStr)> {
    let mut parts = Vec::new();
    for part in rel.components() {
        let Component::Normal(seg) = part else {
            return None;
        };
        parts.push(seg);
    }
    let leaf = parts.pop()?;
    let open_base = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let step = open_base | OFlags::NOFOLLOW;
    let mut dir = openat(CWD, base, open_base, FsMode::empty()).ok()?;
    for seg in parts {
        dir = openat(&dir, seg, step, FsMode::empty()).ok()?;
    }
    Some((dir, leaf))
}

/// Opens the regular file `leaf` directly inside an already-opened directory `dir` without
/// following a symlink, returning the opened file handle and its `fstat` metadata.
pub(super) fn open_regular_at(dir: &OwnedFd, leaf: &OsStr) -> Option<(File, Stat)> {
    let how = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let fd = openat(dir, leaf, how, FsMode::empty()).ok()?;
    let stat = fstat(&fd).ok()?;
    if FileType::from_raw_mode(stat.st_mode as _) != FileType::RegularFile {
        return None;
    }
    Some((File::from(fd), stat))
}

fn read_regular_bytes(base: &Path, rel: &Path) -> Option<Vec<u8>> {
    let (dir, leaf) = walk_no_symlink(base, rel)?;
    let (mut file, _) = open_regular_at(&dir, leaf)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

pub(crate) fn read_regular_hash(base: &Path, rel: &Path) -> Option<ContentHash> {
    read_regular_bytes(base, rel).map(|b| ContentHash::of(&b))
}

fn read_regular_file_hash(base: &Path, rel: &Path) -> Option<(BlobHash, u64)> {
    let bytes = read_regular_bytes(base, rel)?;
    let mut h = FileHasher::new();
    h.update(&bytes);
    Some((BlobHash(h.finish()), bytes.len() as u64))
}

fn read_regular_slice(base: &Path, rel: &Path, from: u64, len: u64) -> Option<Vec<u8>> {
    let (dir, leaf) = walk_no_symlink(base, rel)?;
    let (mut file, stat) = open_regular_at(&dir, leaf)?;
    let total = u64::try_from(stat.st_size).ok()?;
    if from.checked_add(len).is_none_or(|end| end > total) {
        return None;
    }
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut buf = vec![0u8; usize::try_from(len).ok()?];
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn host_threads() -> u32 {
    thread_count(std::thread::available_parallelism().ok())
}

fn thread_count(available: Option<std::num::NonZeroUsize>) -> u32 {
    available.map_or(0, |n| u32::try_from(n.get()).unwrap_or(u32::MAX))
}

fn host_capacity(scratch: &Path) -> (u32, u64, u64) {
    let threads = host_threads();
    let mem_mib = read_mem_total_mib().unwrap_or(0);
    #[cfg(unix)]
    let disk_mib = scratch_available_mib(scratch).unwrap_or(0);
    #[cfg(not(unix))]
    let disk_mib = 0;
    (threads, mem_mib, disk_mib)
}

/// Only an absent directory lets us ask its parent. An inaccessible scratch may be on another disk.
#[cfg(unix)]
fn scratch_directory(mut path: &Path) -> Option<&Path> {
    loop {
        match path.metadata() {
            Ok(meta) => return meta.is_dir().then_some(path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                path = path.parent()?;
                if path.as_os_str().is_empty() {
                    return Some(Path::new("."));
                }
            }
            Err(_) => return None,
        }
    }
}

#[cfg(unix)]
fn scratch_available_mib(scratch: &Path) -> Option<u64> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let dir = scratch_directory(scratch)?;
    let path = CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut stats = std::mem::MaybeUninit::<libc::statvfs>::zeroed();
    #[allow(unsafe_code)]
    // SAFETY: `path` is NUL-terminated and `stats` is writable throughout the call.
    if unsafe { libc::statvfs(path.as_ptr(), stats.as_mut_ptr()) } != 0 {
        return None;
    }
    #[allow(unsafe_code)]
    // SAFETY: statvfs succeeded and filled the output structure.
    let stats = unsafe { stats.assume_init() };
    let bytes = u128::from(stats.f_bavail) * u128::from(stats.f_frsize);
    u64::try_from(bytes / u128::from(MIB)).ok()
}

#[cfg(target_os = "macos")]
fn read_mem_total_mib() -> Option<u64> {
    let mut name = [libc::CTL_HW, libc::HW_MEMSIZE];
    let mut bytes = 0_u64;
    let mut size = size_of::<u64>();
    #[allow(unsafe_code)]
    // SAFETY: the name and the writable output buffer are live and passed with their exact lengths.
    let result = unsafe {
        libc::sysctl(
            name.as_mut_ptr(),
            name.len() as libc::c_uint,
            (&raw mut bytes).cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (result == 0 && size == size_of::<u64>()).then_some(bytes / MIB)
}

#[cfg(not(target_os = "macos"))]
fn read_mem_total_mib() -> Option<u64> {
    let text = fs::read_to_string("/proc/meminfo").ok()?;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kb / 1024);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    mod telemetry;

    use super::*;
    use pack_gpu_jobs::forms::{
        DeviceClaim, DeviceFacts, Difficulty, DispatchSeen, Limits, OrderClass, PlaceArgs, Request,
        ReturnPath, Sharing, Wishes,
    };
    use proofs_host::cards::{CARDS, two_cards};
    use proofs_host::seats::Unit;
    use std::process::Command;

    #[test]
    fn small_and_unknown_thread_counts_are_not_rounded_up() {
        for n in 0..=4 {
            assert_eq!(thread_count(std::num::NonZeroUsize::new(n)), n as u32);
        }
    }

    #[cfg(unix)]
    #[test]
    fn existing_and_missing_scratch_space_match_statvfs() {
        let machine = proofs_host::Machine::new();
        let root = machine.folder();
        let missing = root.join("not-yet/scratch");
        assert_eq!(scratch_directory(&missing), Some(root));
        for path in [missing.as_path(), root] {
            // Other tests can write between the two readings. Require an exact match on a pair.
            let matches = (0..3).any(|_| {
                let reported = host_capacity(path).2;
                let stats = rustix::fs::statvfs(root).unwrap();
                let bytes = u128::from(stats.f_bavail) * u128::from(stats.f_frsize);
                u128::from(reported) == bytes / u128::from(MIB)
            });
            assert!(matches, "scratch space differs from statvfs for {path:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn an_unmeasurable_scratch_does_not_offer_disk_space() {
        let machine = proofs_host::Machine::new();
        let invalid = machine.folder().join("bad\0path");
        assert_eq!(host_capacity(&invalid).2, 0);
    }

    fn tid(label: &str) -> Id {
        Id::of(
            Purpose::new("test.local_scope.durable"),
            &[label.as_bytes()],
        )
    }

    // Guards against a scratch folder inside the state or the mirror: a wipe of the scratch would take them with it.
    #[test]
    fn mirror_state_and_scratch_never_hold_one_another() {
        let three =
            |a: &str, b: &str, c: &str| disjoint_three(&[Path::new(a), Path::new(b), Path::new(c)]);
        assert!(three("/w/mirror", "/w/state", "/w/state-scratch"));
        assert!(!three("/w/mirror", "/w/state", "/w/state/scratch"));
        assert!(!three("/w/state/mirror", "/w/state", "/w/scratch"));
        assert!(!three("/w/mirror", "/w/state", "/w/mirror"));
    }

    /// The attempts of a state as version 1 first wrote them, and as it wrote them with the detached job of each.
    fn states() -> (LegacyDurableStateV1, DurableState) {
        let end = ObservedEnd {
            key: tid("a"),
            unit: "unit".into(),
            start: Moment(1_000),
            empty: Moment(5_000),
            cause: StoredCause::Exited,
            exit: Some(0),
            release: tid("release"),
        };
        let legacy = |attempt, observed_end: Option<ObservedEnd>, forgotten| LegacyAttemptMetaV1 {
            order: tid("order"),
            attempt,
            cutoff_at: Moment(20_000),
            outputs: vec!["RESULT".into()],
            settlement_receipt: observed_end.as_ref().map(|_| tid("settled")),
            observed_end,
            forgotten,
        };
        let old = LegacyDurableStateV1 {
            version: RECEIPTS_VERSION_V1,
            receipts: BTreeMap::from([((tid("a"), "launch".into(), tid("act")), vec![9, 8])]),
            by_request: BTreeMap::from([((tid("act"), 3), vec![7, 6])]),
            attempts: BTreeMap::from([
                (tid("a"), legacy(1, Some(end), false)),
                (tid("b"), legacy(2, None, true)),
            ]),
        };
        let mut detached = DurableState::from(old.clone());
        detached.version = RECEIPTS_VERSION_V1;
        for attempt in detached.attempts.values_mut() {
            attempt.detached = Some(DetachedExpectation {
                ticket: tid("ticket"),
                product: crate::detached::Product::Review,
                deliverable: "REVIEW".into(),
                entry: "bin/review".into(),
                entry_pin: ContentHash::of(b"review"),
                inputs: vec![("in/doc.md".into(), ContentHash::of(b"doc"))],
            });
            attempt.verified_outcome = Some(("passed".into(), "fam/alpha-1".into()));
        }
        (old, detached)
    }

    /// Writes `value` as the receipts of the folder, under its checksum, and reads them.
    fn loaded<T: Serialize>(dir: &Path, value: &T) -> Result<DurableState, Refusal> {
        let body = encode(value);
        fs::write(
            DurableState::path(dir),
            [&ContentHash::of(&body).0[..], &body].concat(),
        )
        .unwrap();
        DurableState::load(dir)
    }

    /// The wake clock lets an exact place launch, whatever other places the Owner enrolled beside it.
    #[test]
    fn a_wake_clock_entry_is_its_own_places_alone() {
        let world = Place::whole_world(tid("world"));
        let project = |name: &str| Place {
            project: core_rows::scope::Axis::One(tid(name)),
            ..world
        };
        let key = core_pack_api::decls::setting::place_key;
        let limits = |per_hour| {
            let limits = [("gap_s", 60), ("per_hour", per_hour), ("deadline_s", 300)];
            let limits = limits.map(|(name, n)| (name.to_owned(), Value::Int(n)));
            Value::Map(limits.into())
        };
        let clock = Value::Map(BTreeMap::from([
            (world.world.to_hex(), limits(2)),
            (key(&project("a")), limits(2)),
            (key(&project("b")), limits(0)),
        ]));
        let runs = |place| valid_wake_clock_value(&clock, place);
        assert!(runs(world) && runs(project("a")));
        assert!(!runs(project("b")) && !runs(project("c")));
        assert!(!runs(Place::whole_world(tid("another world"))));
    }

    /// Receipts of both layouts of version 1 are read whole, and are of today's version once saved.
    #[test]
    fn legacy_v1_seven_field_receipts_load_and_round_trip_with_detached() {
        let folder = tempfile::tempdir().unwrap();
        let (old, detached) = states();
        let mut one = old.clone();
        one.attempts.remove(&tid("b"));
        for legacy in [
            LegacyDurableStateV1 {
                attempts: BTreeMap::new(),
                ..old.clone()
            },
            one,
            old,
        ] {
            let read = loaded(folder.path(), &legacy).unwrap();
            assert_eq!(
                (&read, read.version),
                (&DurableState::from(legacy), RECEIPTS_VERSION)
            );
            read.save(folder.path()).unwrap();
            assert_eq!(DurableState::load(folder.path()).unwrap(), read);
        }
        let read = loaded(folder.path(), &detached).unwrap();
        assert_eq!(
            read,
            DurableState {
                version: RECEIPTS_VERSION,
                ..detached
            }
        );
    }

    /// Receipts of an unknown version, of today's version in the old layout, and with a byte changed or missing are refused.
    #[test]
    fn existing_v1_nine_field_receipts_load_and_reject_corrupt_or_unknown_versions() {
        let folder = tempfile::tempdir().unwrap();
        let (old, detached) = states();
        let refused = loaded(
            folder.path(),
            &DurableState {
                version: 99,
                ..detached.clone()
            },
        )
        .unwrap_err();
        assert!(
            refused
                .why
                .contains("unsupported local-scope receipts version 99"),
            "{refused:?}"
        );
        assert!(
            loaded(
                folder.path(),
                &LegacyDurableStateV1 {
                    version: RECEIPTS_VERSION,
                    ..old
                }
            )
            .is_err()
        );
        loaded(folder.path(), &detached).unwrap();
        let mut raw = fs::read(DurableState::path(folder.path())).unwrap();
        raw[0] ^= 0xff;
        for raw in [&raw[..], &raw[..10]] {
            fs::write(DurableState::path(folder.path()), raw).unwrap();
            assert!(DurableState::load(folder.path()).is_err());
        }
    }

    /// A unit that keeps what it is asked, takes it or refuses it, and never gets empty.
    #[derive(Default)]
    struct AskedUnit {
        asked: Mutex<Vec<&'static str>>,
        refuses: std::cell::Cell<bool>,
    }

    impl AskedUnit {
        fn ask(&self, what: &'static str) -> Result<(), UnitError> {
            self.asked.lock().expect("one thread").push(what);
            if self.refuses.get() {
                Err(UnitError::Unknown)
            } else {
                Ok(())
            }
        }

        fn asked(&self) -> Vec<&'static str> {
            self.asked.lock().expect("one thread").clone()
        }
    }

    impl Backend for AskedUnit {
        fn isolate(&self, _: &host_job_unit::Plan) -> Result<(), UnitError> {
            Ok(())
        }

        fn arm(&self, _: &host_job_unit::Plan, _: &Path) -> Result<(), UnitError> {
            Ok(())
        }

        fn exec(&self, _: &host_job_unit::Plan) -> Result<(), UnitError> {
            Ok(())
        }

        fn observe(
            &self,
            _: &host_job_unit::Plan,
        ) -> Result<host_job_unit::Observation, UnitError> {
            Ok(host_job_unit::Observation::Live)
        }

        fn stop(&self, _: &host_job_unit::Plan) -> Result<(), UnitError> {
            self.ask("stop")
        }

        fn kill(&self, _: &host_job_unit::Plan) -> Result<(), UnitError> {
            self.ask("kill")
        }
    }

    struct At(u64);

    impl Clock for At {
        fn now(&self) -> core_gate::types::Times {
            core_gate::types::Times {
                recording: Moment(self.0),
                authority: Moment(self.0),
            }
        }
    }

    const GRACE_MS: u64 = 5_000;

    fn unit_spec() -> UnitSpec {
        UnitSpec {
            entry: "run.sh".into(),
            pin: ContentHash::of(b"run"),
            inputs: Vec::new(),
            tasks: 1,
            grace_ms: GRACE_MS,
        }
    }

    /// One unit that runs, with the journals the local scope keeps of it below `root`.
    fn running_unit(root: &Path, unit: &AskedUnit) -> (Runtime, Record) {
        let dir = |name: &str| {
            let dir = root.join(name);
            ensure_protected_dir(&dir).expect("a folder of its own");
            dir
        };
        let mirror = dir("mirror");
        fs::write(mirror.join("run.sh"), b"run").expect("an entry");
        let machine = MachineId(tid("machine"));
        let (key, starter) = (tid("unit"), tid("starter"));
        let spec = unit_spec();
        let request = JournalRequest {
            key,
            issuer: machine,
            generation: 1,
            order: tid("order"),
            attempt: 1,
            pin: spec.pin,
            starter,
            machine,
            resource: Resource::Cpu,
            threads: 1,
            memory_bytes: 1,
            disk_bytes: 1,
            entry: mirror.join(&spec.entry),
            args: Vec::new(),
            valid_from: Moment(0),
            expires: Moment(u64::MAX / 2),
            cutoff: Moment(u64::MAX / 2),
        };
        let unit_request = UnitRequest {
            key,
            entry: PathBuf::from(&spec.entry),
            mirror,
            pin: spec.pin,
            args: Vec::new(),
            inputs: Vec::new(),
            scratch: dir("scratch"),
            outputs: Vec::new(),
            account: "worker".into(),
            bounds: Bounds {
                memory_bytes: 1,
                tasks: 1,
                disk_bytes: 1,
                device: None,
                maximum_ms: 10 * GRACE_MS,
                grace_ms: GRACE_MS,
            },
        };
        let journal_dir = dir("journal");
        let (start_signer, stop_signer) = open_or_create_signers(&dir("signer")).expect("signers");
        let rt = Runtime {
            machine,
            journal: Journal::init(&journal_dir, machine).expect("a journal"),
            journal_dir,
            job_control: JobControl::open(&dir("units")).expect("unit control"),
            start_signer,
            stop_signer,
            durable: DurableState::default(),
            facts: VaultFacts {
                execution_on: true,
                filled_by_linux_scope: true,
                network_empty: true,
                k1_resumed: true,
                wake_clock: None,
                room_valid: true,
                line_generation: None,
                cancelled_orders: BTreeSet::new(),
                stops_due: BTreeMap::new(),
                placements: BTreeMap::new(),
                valid_bindings: BTreeSet::new(),
                placement_outputs: BTreeMap::new(),
                on_a_box: BTreeSet::new(),
                placement_specs: BTreeMap::from([(key, spec)]),
                detached_tickets: BTreeMap::new(),
                detached_valid: BTreeSet::new(),
                native_vault_valid: BTreeSet::new(),
                resumed_notes: BTreeMap::new(),
                before_send_failed: BTreeSet::new(),
                marks: EffectiveMarks::defaults(),
                measured: false,
            },
            reports: Reports {
                membership: 1,
                boot: 1,
                seq: 0,
                last: None,
                next: None,
            },
            stops: BTreeMap::new(),
            so_far: BTreeMap::new(),
        };
        let env = LocalEnv {
            now: Moment(0),
            machine,
            signer: rt.start_signer.public(),
            generation: 1,
            starter,
            enabled: true,
            paused: false,
            scratch: &rt.journal_dir,
        };
        let manager = LocalUnitManager {
            job_control: &rt.job_control,
            backend: unit,
            now: Moment(0),
            launch_req: Some((&unit_request, &|| Ok(()))),
        };
        let signature = rt.start_signer.sign(&encode(&request));
        let started = rt.journal.start(&request, &signature, &env, &manager);
        let record = started.expect("the unit runs");
        (rt, record)
    }

    /// Within the job's grace a graceful stop is asked of the unit once, however often it is put. Past it the unit is
    /// killed, and the stop that ended it is still a graceful one.
    #[test]
    fn a_graceful_stop_is_put_as_a_kill_once_the_grace_has_passed() {
        let root = tempfile::tempdir().expect("tempdir");
        let unit = AskedUnit::default();
        let (mut rt, record) = running_unit(root.path(), &unit);
        for (at, asked) in [
            (1_000, vec!["stop"]),
            (5_999, vec!["stop"]),
            (6_000, vec!["stop", "kill"]),
            (10_999, vec!["stop", "kill"]),
            (11_000, vec!["stop", "kill", "kill"]),
        ] {
            put_stop(&mut rt, &unit, &At(at), &record, StopKind::Graceful).expect("it is taken");
            assert_eq!(unit.asked(), asked, "at {at}");
        }
        assert_eq!(rt.stops[&record.key].kind, StopKind::Graceful);
    }

    /// A force kills the unit at once, also in the grace of a graceful stop, and once. A kill the unit refused is no
    /// stop it took: it is asked again. What is put after a force asks nothing of the unit until the grace has passed
    /// with the unit still there.
    #[test]
    fn a_force_stop_is_put_over_a_graceful_one_until_the_unit_takes_it() {
        let root = tempfile::tempdir().expect("tempdir");
        let unit = AskedUnit::default();
        let (mut rt, record) = running_unit(root.path(), &unit);
        let (graceful, force) = (StopKind::Graceful, StopKind::Force);
        let put = |rt: &mut Runtime, at, kind| put_stop(rt, &unit, &At(at), &record, kind);
        put(&mut rt, 1_000, graceful).expect("it is taken");
        unit.refuses.set(true);
        assert!(put(&mut rt, 1_001, force).is_err());
        assert_eq!(rt.stops[&record.key].kind, graceful);
        unit.refuses.set(false);
        put(&mut rt, 1_002, force).expect("it is taken");
        assert_eq!(unit.asked(), ["stop", "kill", "kill"]);
        for kind in [graceful, force] {
            put(&mut rt, 6_001, kind).expect("nothing is left to ask");
        }
        assert_eq!(unit.asked().len(), 3);
        put(&mut rt, 6_002, graceful).expect("it is taken");
        assert_eq!(unit.asked(), ["stop", "kill", "kill", "kill"]);
        assert_eq!(rt.stops[&record.key].kind, force);
    }

    /// A unit that is still live: it takes what it is asked and never ends.
    struct StillLive;

    impl Backend for StillLive {
        fn isolate(&self, _: &host_job_unit::Plan) -> Result<(), UnitError> {
            Ok(())
        }

        fn arm(&self, _: &host_job_unit::Plan, _: &Path) -> Result<(), UnitError> {
            Ok(())
        }

        fn exec(&self, _: &host_job_unit::Plan) -> Result<(), UnitError> {
            Ok(())
        }

        fn observe(
            &self,
            _: &host_job_unit::Plan,
        ) -> Result<host_job_unit::Observation, UnitError> {
            Ok(host_job_unit::Observation::Live)
        }

        fn stop(&self, _: &host_job_unit::Plan) -> Result<(), UnitError> {
            Ok(())
        }

        fn kill(&self, _: &host_job_unit::Plan) -> Result<(), UnitError> {
            Ok(())
        }
    }

    /// A forget before the end was seen must not wipe the scratch holding the only copy of the outputs.
    #[test]
    fn forget_before_the_end_keeps_scratch_and_after_it_wipes() {
        let root = tempfile::tempdir().expect("tempdir");
        let unit = AskedUnit::default();
        let (mut rt, record) = running_unit(root.path(), &unit);
        let key = record.key;
        let scratch_root = root.path().join("forget-scratch");
        let scratch = scratch_root.join(key.to_hex());
        fs::create_dir_all(&scratch).unwrap();
        fs::write(scratch.join("RESULT"), b"the only copy").unwrap();
        rt.durable.attempts.insert(
            key,
            AttemptMeta {
                order: tid("order"),
                attempt: 1,
                cutoff_at: Moment(20_000),
                outputs: vec!["RESULT".into()],
                observed_end: None,
                settlement_receipt: None,
                forgotten: false,
                detached: None,
                verified_outcome: None,
            },
        );
        let state = root.path().join("state");
        fs::create_dir_all(&state).unwrap();
        let port = LocalScopePort {
            scope: LocalScope {
                machine: tid("machine"),
                place: Place::whole_world(tid("world")),
                room: tid("room"),
                lead: tid("lead"),
                mirror: root.path().join("mirror"),
                state,
                scratch: scratch_root,
                account: "worker".into(),
                line: tid("line"),
                unit: Name::new("second"),
            },
            backend: Arc::new(StillLive),
            clock: Arc::new(At(0)),
            node: None,
            runtime: Mutex::new(Some(rt)),
        };
        let forget = |number: u16| {
            let wire = WireRequest {
                act: tid("forget-act"),
                number,
                destination: HOST_PORT.into(),
                method: "POST".into(),
                path: "/scope/forget".into(),
                query: Vec::new(),
                headers: Vec::new(),
                header: None,
                payload: encode(&ScopeKey { key }),
                is_look_up: false,
                within_ms: None,
            };
            port.handle_forget(&wire)
        };
        assert!(matches!(forget(0), SendOutcome::Sent { .. }));
        assert_eq!(
            fs::read(scratch.join("RESULT")).unwrap(),
            b"the only copy",
            "the scratch is kept until the end was observed"
        );
        {
            let guard = port.lock_runtime();
            let meta = &guard.as_ref().unwrap().durable.attempts[&key];
            assert!(!meta.forgotten, "not forgotten before its end was observed");
            assert!(meta.observed_end.is_none());
        }
        port.lock_runtime()
            .as_mut()
            .unwrap()
            .durable
            .attempts
            .get_mut(&key)
            .unwrap()
            .observed_end = Some(ObservedEnd {
            key,
            unit: "unit".into(),
            start: Moment(1_000),
            empty: Moment(5_000),
            cause: StoredCause::Exited,
            exit: Some(0),
            release: tid("release"),
        });
        assert!(matches!(forget(1), SendOutcome::Sent { .. }));
        assert!(
            !scratch.exists(),
            "after its end was observed, the scratch is wiped"
        );
        let guard = port.lock_runtime();
        assert!(guard.as_ref().unwrap().durable.attempts[&key].forgotten);
    }

    /// The scope of a machine whose programs `start` starts, its folders below `root`, and the stand-in of its units.
    fn scope_on(
        root: &Path,
        start: impl Fn(&str) -> Command + Send + Sync + 'static,
    ) -> (LocalScopePort, Arc<Unit>) {
        let (mut rt, _) = running_unit(root, &AskedUnit::default());
        rt.facts.line_generation = Some(1);
        let unit = Arc::new(Unit::default());
        let port = LocalScopePort {
            scope: LocalScope {
                machine: tid("machine"),
                place: Place::whole_world(tid("world")),
                room: tid("room"),
                lead: tid("lead"),
                mirror: root.join("mirror"),
                state: root.join("state"),
                scratch: root.join("scratch"),
                account: "worker".into(),
                line: tid("line"),
                unit: Name::new("second"),
            },
            backend: unit.clone(),
            clock: Arc::new(At(1_000)),
            node: Some(measure::Node::at(root).with_programs(start)),
            runtime: Mutex::new(Some(rt)),
        };
        (port, unit)
    }

    fn answered<T: DeserializeOwned>(sent: SendOutcome) -> T {
        let SendOutcome::Sent { answer } = &sent else {
            panic!("it is answered: {sent:?}")
        };
        let answer = FarAnswer::read(answer).expect("an answer");
        decode_exact(&answer.body).expect("its form")
    }

    fn offer_of(port: &LocalScopePort) -> ScopeFacts {
        answered(port.handle_describe(&encode(&())))
    }

    /// The launch of the attempt `key`, which was placed on `cards` and claims as many.
    fn launch(port: &LocalScopePort, key: Id, cards: &[&str]) -> SendOutcome {
        launch_beside(port, key, cards, (Sharing::Exclusive, 0))
    }

    /// The same, which has each of the cards alone or shares it, and states what it takes of its memory.
    fn launch_beside(
        port: &LocalScopePort,
        key: Id,
        cards: &[&str],
        (sharing, memory_mib): (Sharing, u64),
    ) -> SendOutcome {
        if let Some(rt) = port.lock_runtime().as_mut() {
            rt.facts.placements.insert(key, (tid("order"), 1, None));
            rt.facts.valid_bindings.insert(key);
        }
        let claim = DeviceClaim {
            kind: Name::new("gpu"),
            count: 1,
            memory_mib,
            features: Vec::new(),
            sharing,
        };
        let ask = ScopeLaunch {
            key,
            scope_form: UNIT,
            spec: encode(&unit_spec()),
            args: Vec::new(),
            request: Request {
                threads: 1,
                memory_mib: 1,
                disk_mib: 1,
                devices: vec![claim; cards.len()],
                ..Request::default()
            },
            devices: cards.iter().map(|card| card.to_string()).collect(),
            cutoff_at: Some(Moment(60_000)),
            require: Vec::new(),
            network: NETWORK_NONE,
            outputs: Vec::new(),
        };
        port.handle_launch(&WireRequest {
            act: key,
            number: 0,
            destination: HOST_PORT.into(),
            method: "POST".into(),
            path: "/scope/launch".into(),
            query: Vec::new(),
            headers: Vec::new(),
            header: None,
            payload: encode(&ask),
            is_look_up: false,
            within_ms: None,
        })
    }

    #[test]
    fn local_models_cuda_lease_and_gpu_jobs_exclude_each_other() {
        use crate::local_models::GpuLeases;

        let machine = proofs_host::Machine::new();
        let (port, unit) = scope_on(machine.folder(), two_cards());
        let journal =
            Journal::open(&machine.folder().join("journal"), MachineId(tid("machine"))).unwrap();
        port.lock_runtime().as_mut().unwrap().facts.marks = EffectiveMarks::unproved();
        assert!(port.acquire(4 * MIB).is_err());
        port.lock_runtime().as_mut().unwrap().facts.marks = EffectiveMarks::defaults();
        assert!(port.acquire(24_564 * MIB + 1).is_err());
        let lease = port.acquire(4 * MIB).unwrap();
        assert!(offer_of(&port).devices.is_empty());
        assert_eq!(
            journal.lease_cuda().unwrap_err(),
            job_journal::Error::Capacity
        );
        // A placement based on a stale offer must also be stopped at actual launch.
        let blocked = launch(&port, tid("blocked"), &CARDS[..1]);
        assert!(matches!(blocked, SendOutcome::Failed { .. }));
        assert!(unit.launches().is_empty());
        drop(lease);
        assert_eq!(offer_of(&port).devices.len(), 2);
        let started: ScopeState = answered(launch(&port, tid("job"), &CARDS[..1]));
        assert!(matches!(started, ScopeState::Running { .. }));
        assert!(port.acquire(4 * MIB).is_err());
        assert_eq!(
            journal.lease_cuda().unwrap_err(),
            job_journal::Error::Capacity
        );
    }

    #[test]
    fn the_scope_offers_the_cards_of_its_machine() {
        let root = tempfile::tempdir().expect("tempdir");
        let (port, _) = scope_on(root.path(), two_cards());
        let card = |id: &str| DeviceFacts {
            id: id.into(),
            kind: Name::new("gpu"),
            memory_mib: 24_564,
            features: vec![id.to_lowercase(), "nvidia-geforce-rtx-4090".into()],
            held_by: None,
            busy_until: None,
        };
        assert_eq!(offer_of(&port).devices, CARDS.map(card));

        let root = tempfile::tempdir().expect("tempdir");
        let no_tool = root.path().join("no-tool");
        let (port, _) = scope_on(root.path(), move |_| Command::new(&no_tool));
        assert!(
            offer_of(&port).devices.is_empty(),
            "a machine with no card tool"
        );
    }

    /// Guards against a unit on another card than its attempt was placed on, and against a second job on that card.
    #[test]
    fn an_attempt_placed_on_a_card_launches_its_unit_with_that_card() {
        let root = tempfile::tempdir().expect("tempdir");
        let (port, unit) = scope_on(root.path(), two_cards());
        let elsewhere = launch(&port, tid("elsewhere"), &["GPU-of-another-machine"]);
        assert!(matches!(elsewhere, SendOutcome::Failed { .. }));
        let scratch = fs::read_dir(root.path().join("scratch")).expect("the scratch");
        assert_eq!(scratch.count(), 0, "refused before anything is made");

        let key = tid("on the second card");
        let state: ScopeState = answered(launch(&port, key, &CARDS[1..]));
        let cutoff_at = Some(Moment(60_000));
        assert_eq!(state, ScopeState::Running { cutoff_at });
        let again = launch(&port, tid("on the same card"), &CARDS[1..]);
        assert!(matches!(again, SendOutcome::Failed { .. }), "{again:?}");
        let given = unit.launches();
        let given = given
            .iter()
            .map(|plan| plan.request.bounds.device.as_deref());
        assert_eq!(given.collect::<Vec<_>>(), [Some("nvidia1")]);
        let held = offer_of(&port).devices.into_iter();
        let held: Vec<_> = held.map(|card| (card.held_by, card.busy_until)).collect();
        assert_eq!(held, [(None, None), (Some(key), cutoff_at)]);
    }

    /// Guards against a second job turned away from a card that both share and fit on, and against one more there that
    /// does not fit or has its card alone.
    #[test]
    fn attempts_that_share_a_card_run_there_together_while_what_they_state_fits() {
        let root = tempfile::tempdir().expect("tempdir");
        let (port, unit) = scope_on(root.path(), two_cards());
        let on_one_card =
            |tag, sharing, mib| launch_beside(&port, tid(tag), &CARDS[1..], (sharing, mib));
        for tag in ["first", "second"] {
            let state: ScopeState = answered(on_one_card(tag, Sharing::Shared, 12_000));
            assert!(matches!(state, ScopeState::Running { .. }), "{tag}");
        }
        for (tag, sharing) in [("no room", Sharing::Shared), ("alone", Sharing::Exclusive)] {
            let sent = on_one_card(tag, sharing, 1_000);
            let refused = matches!(sent, SendOutcome::Failed { .. });
            assert!(refused, "{tag}: {sent:?}");
        }
        let given = unit.launches();
        let given = given
            .iter()
            .map(|plan| plan.request.bounds.device.as_deref());
        assert_eq!(given.collect::<Vec<_>>(), [Some("nvidia1"); 2]);
    }

    fn scope_wire(act: Id, path: &str, payload: Vec<u8>) -> WireRequest {
        WireRequest {
            act,
            number: 0,
            destination: HOST_PORT.into(),
            method: "POST".into(),
            path: path.into(),
            query: Vec::new(),
            headers: Vec::new(),
            header: None,
            payload,
            is_look_up: false,
            within_ms: None,
        }
    }

    #[test]
    fn local_scope_handle_signal_delivers_checkpoint_and_warning_to_live_unit() {
        let root = tempfile::tempdir().unwrap();
        let (port, unit) = scope_on(root.path(), two_cards());
        ensure_protected_dir(&port.scope.state).unwrap();
        let key = tid("signalled");
        let running: ScopeState = answered(launch(&port, key, &[]));
        assert!(matches!(running, ScopeState::Running { .. }));

        // A running attempt may have been launched before signals were recorded.
        let saved = DurableState::load(&port.scope.state).unwrap();
        let old = LegacyDurableStateV2 {
            version: RECEIPTS_VERSION_V2,
            receipts: saved.receipts,
            by_request: saved.by_request,
            attempts: saved.attempts,
        };
        let restored = loaded(&port.scope.state, &old).unwrap();
        assert_eq!(restored.attempts, old.attempts);
        port.lock_runtime().as_mut().unwrap().durable = restored;

        let send = |key, act, signal| {
            let payload = encode(&ScopeSignal { key, signal });
            port.handle_signal(&scope_wire(act, "/scope/signal", payload))
        };
        let control = |key: Id| {
            port.scope
                .scratch
                .join(key.to_hex())
                .join("oneiron-signal.json")
        };
        let read = |file: File| serde_json::from_reader::<_, serde_json::Value>(file).unwrap();
        let latest = || read(File::open(control(key)).unwrap());
        let checkpoint = tid("checkpoint");
        let first = send(key, checkpoint, Signal::Checkpoint(75));
        assert_eq!(answered::<ScopeState>(first.clone()), running);
        let request = latest();
        assert_eq!(request["act"], checkpoint.to_hex());
        assert_eq!(request["at_ms"], 1_000);
        assert_eq!(request["kind"], "checkpoint");
        assert_eq!(request["percent"], 75);

        let open = File::open(control(key)).unwrap();
        let warning = tid("warning");
        let second = send(key, warning, Signal::Warning);
        assert_eq!(answered::<ScopeState>(second), running);
        assert_eq!(
            read(open),
            request,
            "an open reader keeps the whole first signal"
        );
        let warned = latest();
        assert_eq!(warned["act"], warning.to_hex());
        assert_eq!(warned["kind"], "warning");
        assert!(warned.get("percent").is_none());

        let saved = DurableState::load(&port.scope.state).unwrap();
        assert_eq!(saved.signals[&(key, checkpoint)].1, Signal::Checkpoint(75));
        assert_eq!(saved.signals[&(key, warning)].1, Signal::Warning);
        port.lock_runtime().as_mut().unwrap().durable = saved;
        assert_eq!(send(key, checkpoint, Signal::Checkpoint(75)), first);
        assert_eq!(
            latest(),
            warned,
            "replay must not replace the newer warning"
        );

        let unknown = tid("unknown");
        let missing = send(unknown, tid("missing"), Signal::Warning);
        assert_eq!(answered::<ScopeState>(missing), ScopeState::NotKnown);
        assert!(!control(unknown).exists());

        unit.end(key, Cause::Exited, Some(0), 10);
        let closed: ScopeLookedUp = answered(port.handle_look_up(&encode(&ScopeKey { key })));
        assert!(matches!(closed.state, ScopeState::Ended { .. }));
        fs::remove_file(control(key)).unwrap();
        assert_eq!(send(key, checkpoint, Signal::Checkpoint(75)), first);
        let late = send(key, tid("late"), Signal::Warning);
        assert_eq!(answered::<ScopeState>(late), closed.state);
        assert!(!control(key).exists());
    }

    #[test]
    fn local_scope_handle_look_up_reports_complete_checkpoint_in_scope_told() {
        let root = tempfile::tempdir().unwrap();
        let (port, _) = scope_on(root.path(), two_cards());
        let key = tid("resumable");
        let running: ScopeState = answered(launch(&port, key, &[]));
        assert!(matches!(running, ScopeState::Running { .. }));
        let told = || {
            let seen: ScopeLookedUp = answered(port.handle_look_up(&encode(&ScopeKey { key })));
            seen.told
        };
        assert_eq!(told(), None);
        let marker = port
            .scope
            .scratch
            .join(key.to_hex())
            .join("oneiron-checkpoint.json");
        let complete = CheckpointSeen {
            digest: BlobHash::of(b"complete checkpoint"),
            at: Moment(1_000),
        };
        fs::write(&marker, serde_json::to_vec(&complete).unwrap()).unwrap();
        let checkpoint = Some(complete);
        assert_eq!(
            told(),
            Some(ScopeTold {
                stop: None,
                checkpoint
            })
        );

        let stop = Some(StopKind::Graceful);
        let wire = scope_wire(
            tid("stop"),
            "/scope/stop",
            encode(&ScopeStop { key, kind: stop }),
        );
        let stopping: ScopeState = answered(port.handle_stop(&wire));
        assert_eq!(stopping, ScopeState::Stopping);
        assert_eq!(told(), Some(ScopeTold { stop, checkpoint }));
        for partial in [r#"{"at":1000}"#, r#"{"digest":["#] {
            fs::write(&marker, partial).unwrap();
            assert_eq!(
                told(),
                Some(ScopeTold {
                    stop,
                    checkpoint: None
                })
            );
        }
    }

    /// Guards against a run whose only copy goes with its box: what it writes is told as it stands, before its end.
    #[test]
    fn what_a_unit_on_a_rented_box_has_written_is_told_while_it_runs() {
        let root = tempfile::tempdir().expect("tempdir");
        let (port, _) = scope_on(root.path(), two_cards());
        let key = tid("on a box");
        let _runs: ScopeState = answered(launch(&port, key, &[]));
        let scratch = root.path().join("scratch").join(key.to_hex());
        let writes = |text: &str| fs::write(scratch.join("log"), text).expect("the log");
        let told = || {
            let seen: ScopeLookedUp = answered(port.handle_look_up(&encode(&ScopeKey { key })));
            assert!(matches!(seen.state, ScopeState::Running { .. }));
            seen.so_far
        };
        let facts = |change: &dyn Fn(&mut VaultFacts)| {
            change(&mut port.lock_runtime().as_mut().expect("bound").facts)
        };
        writes("step 1\n");
        facts(&|facts| {
            let named = vec!["log".to_string(), "checkpoint".to_string()];
            facts.placement_outputs.insert(key, named);
        });
        assert_eq!(told(), None, "at home its files are here already");
        facts(&|facts| {
            facts.on_a_box.insert(key);
        });
        for text in ["step 1\n", "step 1\nstep 2\n"] {
            writes(text);
            let log = ScopeOutput {
                name: "log".into(),
                hash: BlobHash::of(text.as_bytes()),
                bytes: text.len() as u64,
            };
            assert_eq!(told(), Some(vec![log]));
        }
    }

    #[test]
    fn an_attempt_whose_request_names_no_card_launches_its_unit_with_none() {
        let root = tempfile::tempdir().expect("tempdir");
        let (port, unit) = scope_on(root.path(), two_cards());
        let _runs: ScopeState = answered(launch(&port, tid("no card"), &[]));
        let [plan] = &unit.launches()[..] else {
            panic!("one unit")
        };
        assert_eq!(plan.request.bounds.device, None);
    }

    /// The tick leaves a resumable job the time for its checkpoint. A job that no loop told of it within the window
    /// of a silent machine and its own grace is stopped as it is.
    #[test]
    fn the_tick_leaves_a_resumable_job_the_time_for_its_checkpoint() {
        let due = |cancel: &CancelRow, resumable, now| {
            let pin = WorkloadPin {
                spec: encode(&unit_spec()),
                scope_form: UNIT,
                args: Vec::new(),
                request: Default::default(),
                network: NETWORK_NONE,
                require: Vec::new(),
                outputs: Vec::new(),
                retry_safe: true,
                resumable,
            };
            stop_due(cancel, &pin, 10_000, Moment(now))
        };
        let asked = |kind| {
            let row = gpu_stop::asked(None, gpu_words::STOPPED, kind, Moment(1_000));
            row.expect("a first request")
        };
        let (graceful, force) = (StopKind::Graceful, StopKind::Force);
        assert_eq!(due(&asked(graceful), false, 1_000), Some(graceful));
        assert_eq!(due(&asked(force), true, 1_000), Some(force));
        assert_eq!(due(&asked(graceful), true, 16_000), None);
        assert_eq!(due(&asked(graceful), true, 16_001), Some(graceful));
        let told = CancelRow {
            checkpoint_asked_at: Some(Moment(20_000)),
            ..asked(graceful)
        };
        assert_eq!(due(&told, true, 24_999), None);
        assert_eq!(due(&told, true, 25_000), Some(graceful));
    }

    /// The binding of a placed order that waits until a moment.
    fn bound(place: Place, room: Id, rent_from: Option<Id>, machines: Vec<Id>) -> StoredBinding {
        let (lead, carrier, request) = (tid("lead"), tid("carrier"), tid("request"));
        let (task, given) = (tid("task"), tid("given"));
        StoredBinding {
            ticket: JobTicket {
                ticket: tid("ticket"),
                target: ReturnPath {
                    place,
                    lead,
                    carrier,
                    room,
                    request,
                    task,
                    dispatch: given,
                    attempt: None,
                    grant: tid("grant"),
                },
                assignment: DispatchSeen {
                    task,
                    place,
                    given,
                    by: lead,
                    to: carrier,
                    attempt: None,
                    revision: 1,
                    digest: [0; 32],
                    versions: Vec::new(),
                },
                need: "a result".into(),
                prompt: "make it".into(),
                difficulty: Difficulty::Hard,
                deliverable: "RESULT".into(),
                budget: 6,
                unit: "second".into(),
                deadline: Moment(20_000),
                entry: "bin/worker".into(),
                inputs: Vec::new(),
                model: "local-unit".into(),
                revision: "1".into(),
                rule: "exact".into(),
                verdict_file: "VERDICT".into(),
                recipient: lead,
                order: PlaceArgs {
                    workload: tid("workload"),
                    request: None,
                    cutoff_ms: Some(6_000),
                    limits: Limits {
                        machines,
                        ..Limits::default()
                    },
                    wishes: Wishes::default(),
                    class: OrderClass::Normal,
                    wait: Wait::Until(Moment(10_000)),
                    retry_on: Vec::new(),
                    rent_from,
                    after: None,
                    output_to: Some(request),
                },
            },
            authorised_by: tid("authorised"),
            placed: true,
        }
    }

    /// An order placed on this machine is launched whether or not it may also rent, unless its own list of machines
    /// leaves this one out. The mark that it was placed, its place, its room and a wait with an end are asked of both.
    #[test]
    fn an_order_that_may_also_rent_is_launched_on_the_machines_it_allows() {
        let (here, other) = (tid("machine"), tid("another machine"));
        let (place, room) = (Place::whole_world(tid("world")), tid("room"));
        for rent_from in [None, Some(tid("line"))] {
            for (machines, launched) in [
                (vec![], true),
                (vec![here], true),
                (vec![other, here], true),
                (vec![other], false),
            ] {
                let binding = bound(place, room, rent_from, machines);
                let limits = &binding.ticket.order.limits;
                assert_eq!(
                    valid_local_binding(&binding, here, place, room),
                    launched,
                    "{rent_from:?} {limits:?}"
                );
            }
            let changes: [fn(&mut StoredBinding); 5] = [
                |binding| binding.placed = false,
                |binding| binding.ticket.target.place = Place::whole_world(tid("another world")),
                |binding| binding.ticket.target.room = tid("another room"),
                |binding| binding.ticket.order.wait = Wait::No,
                |binding| binding.ticket.order.wait = Wait::Open,
            ];
            for (n, change) in changes.into_iter().enumerate() {
                let mut binding = bound(place, room, rent_from, vec![]);
                change(&mut binding);
                let launched = valid_local_binding(&binding, here, place, room);
                assert!(!launched, "{rent_from:?}, change {n}");
            }
        }
    }

    // Guards against a workload symlink in scratch leading the host read outside it.
    #[test]
    fn scope_output_slice_does_not_follow_a_symlink_out_of_scratch() {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join("scratch");
        let outside = root.path().join("outside");
        std::fs::create_dir(&base).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("secret"), b"kept").unwrap();
        std::fs::write(base.join("plain"), b"plain bytes").unwrap();
        std::os::unix::fs::symlink(outside.join("secret"), base.join("link")).unwrap();
        std::os::unix::fs::symlink(&outside, base.join("linkdir")).unwrap();
        assert_eq!(
            read_regular_slice(&base, Path::new("plain"), 0, 5).as_deref(),
            Some(&b"plain"[..])
        );
        assert_eq!(read_regular_slice(&base, Path::new("link"), 0, 4), None);
        assert_eq!(
            read_regular_slice(&base, Path::new("linkdir/secret"), 0, 4),
            None
        );
    }

    fn trainer_launch_with_checkpoints(key: Id, checkpoints: Vec<String>) -> ScopeLaunch {
        use pack_model_training::forms::{
            Base, CheckpointPin, Destination, FileKind, FilePin, Layout, OnDisk, PinnedPlan,
            PinnedVersion, ProbePlan, StartPlan, TrainerSpec, gpu,
        };
        let version = |label: &str, ch: &str| PinnedVersion {
            version: tid(label),
            hash: ch.repeat(64),
        };
        let plan = StartPlan {
            argv: vec!["python3".into(), "train.py".into()],
            settings: b"{}".to_vec(),
            base: Base::Scratch,
            layout: Layout {
                nodes: 1,
                processes: 1,
                rows: "rows.jsonl".into(),
                settings: "settings.json".into(),
                base: None,
            },
            resources: gpu::Request {
                threads: 1,
                memory_mib: 64,
                disk_mib: 64,
                devices: Vec::new(),
                tools: Vec::new(),
                whole_machine: false,
            },
            placement: Vec::new(),
            destination: Destination::Here,
            evaluation: ProbePlan {
                harness: "count/exact@1".into(),
                settings: Vec::new(),
                cases: Vec::new(),
            },
            writes: vec![(FileKind::Weights, "out.bin".into())],
        };
        let pinned = PinnedPlan {
            skill: version("skill", "a"),
            program: version("program", "b"),
            entry: FilePin {
                name: "train.py".into(),
                bytes: 4,
                hash: BlobHash::of(b"pass"),
            },
            plan,
        };
        let spec = TrainerSpec {
            spec: tid("trainer-spec"),
            training: (BlobHash::of(b"rows"), tid("rows-record")),
            base: CheckpointPin {
                model: String::new(),
                files: Vec::new(),
            },
            recipe: "a".repeat(64),
            plan: Some(pinned),
            on_disk: Some(OnDisk {
                data: None,
                checkpoints,
            }),
        };
        ScopeLaunch {
            key,
            scope_form: TRAINER_SCOPE,
            spec: encode(&spec),
            args: Vec::new(),
            request: Request {
                threads: 1,
                memory_mib: 1,
                disk_mib: 1,
                ..Request::default()
            },
            devices: Vec::new(),
            cutoff_at: Some(Moment(60_000)),
            require: Vec::new(),
            network: NETWORK_NONE,
            outputs: Vec::new(),
        }
    }

    // Guards against a symlinked folder on a checkpoint path leading checkpoint keeping outside
    // scratch or changing an outside file's mode.
    #[test]
    fn a_checkpoint_reached_through_a_symlinked_folder_is_not_kept_and_the_outside_file_keeps_its_mode()
     {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        let root = tempfile::tempdir().expect("tempdir");
        let (port, _) = scope_on(root.path(), two_cards());
        let outside = root.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        let outside_file = outside.join("secret.ckpt");
        let secret = b"private-key-material";
        fs::write(&outside_file, secret).unwrap();
        fs::set_permissions(&outside_file, fs::Permissions::from_mode(0o600)).unwrap();

        let order = tid("symlink-ckpt-order");
        let attempt1 = tid("symlink-ckpt-attempt-1");
        let attempt2 = tid("symlink-ckpt-attempt-2");
        let _runs: ScopeState = answered(launch(&port, attempt1, &[]));
        let scratch1 = port.scope.scratch.join(attempt1.to_hex());
        let ask1 = trainer_launch_with_checkpoints(
            attempt1,
            vec!["ck/secret.ckpt".into(), "link.ckpt".into()],
        );
        training::before_launch(&port.scope.state, &scratch1, order, attempt1, &ask1).unwrap();

        std::os::unix::fs::symlink(&outside, scratch1.join("ck")).unwrap();
        std::os::unix::fs::symlink(&outside_file, scratch1.join("link.ckpt")).unwrap();

        let seen: ScopeLookedUp =
            answered(port.handle_look_up(&encode(&ScopeKey { key: attempt1 })));
        assert!(matches!(seen.state, ScopeState::Running { .. }));
        assert_eq!(
            training::at_end(&port.scope.state, &port.scope.scratch, attempt1),
            None,
            "nothing is kept at look-up or at end"
        );
        assert!(
            !training::kept_at(&port.scope.state, &BlobHash::of(secret)).exists(),
            "outside file is never kept by hash"
        );
        let by_hash = port.scope.state.join("train-kept").join("by-hash");
        if by_hash.exists() {
            assert_eq!(fs::read_dir(&by_hash).unwrap().count(), 0);
        }

        let meta = fs::symlink_metadata(&outside_file).unwrap();
        assert_eq!(meta.mode() & 0o777, 0o600, "outside file keeps its mode");
        assert_eq!(meta.nlink(), 1, "outside file was not linked");
        assert_eq!(
            fs::read(&outside_file).unwrap(),
            secret,
            "outside file keeps its bytes"
        );

        let scratch2 = port.scope.scratch.join(attempt2.to_hex());
        fs::create_dir_all(&scratch2).unwrap();
        let ask2 = trainer_launch_with_checkpoints(
            attempt2,
            vec!["ck/secret.ckpt".into(), "link.ckpt".into()],
        );
        training::before_launch(&port.scope.state, &scratch2, order, attempt2, &ask2).unwrap();
        assert!(!scratch2.join("ck/secret.ckpt").exists());
        assert!(!scratch2.join("ck").exists());
        assert!(!scratch2.join("link.ckpt").exists());
        assert_eq!(
            training::keep(&port.scope.state, &port.scope.scratch, attempt2),
            Some(training::Kept::default()),
            "nothing is shown to the next attempt"
        );
    }

    #[test]
    fn a_checkpoint_kept_and_unchanged_is_not_read_again_at_a_look_up() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        use std::time::Duration;

        let root = tempfile::tempdir().expect("tempdir");
        let (port, _) = scope_on(root.path(), two_cards());
        let order = tid("cached-ckpt-order");
        let attempt1 = tid("cached-ckpt-attempt-1");
        let attempt2 = tid("cached-ckpt-attempt-2");
        let _runs: ScopeState = answered(launch(&port, attempt1, &[]));
        let scratch1 = port.scope.scratch.join(attempt1.to_hex());
        let ask1 = trainer_launch_with_checkpoints(attempt1, vec!["ck/state.ckpt".into()]);
        training::before_launch(&port.scope.state, &scratch1, order, attempt1, &ask1).unwrap();

        fs::create_dir_all(scratch1.join("ck")).unwrap();
        let ckpt = scratch1.join("ck/state.ckpt");
        let first = b"checkpoint-0001-bytes";
        let second = b"checkpoint-0002-bytes";
        let third = b"checkpoint-0003-longer-bytes";
        fs::write(&ckpt, first).unwrap();
        fs::set_permissions(&ckpt, fs::Permissions::from_mode(0o600)).unwrap();

        let look_up = || {
            let seen: ScopeLookedUp =
                answered(port.handle_look_up(&encode(&ScopeKey { key: attempt1 })));
            assert!(matches!(seen.state, ScopeState::Running { .. }));
        };

        look_up();
        let hash1 = BlobHash::of(first);
        assert_eq!(
            fs::read(training::kept_at(&port.scope.state, &hash1)).unwrap(),
            first
        );
        let meta1 = fs::symlink_metadata(&ckpt).unwrap();
        assert_eq!(
            meta1.mode() & 0o777,
            0o600,
            "keeping never changes the unit inode's mode"
        );
        let orig_mtime = meta1.modified().unwrap();

        // Mutate the file in place with the same length and restore its modified time: a look-up
        // that compares length and modified time before reading will not read it again.
        let mut f = fs::OpenOptions::new().write(true).open(&ckpt).unwrap();
        f.write_all(second).unwrap();
        f.flush().unwrap();
        f.set_modified(orig_mtime).unwrap();
        drop(f);
        let meta_same = fs::symlink_metadata(&ckpt).unwrap();
        assert_eq!(
            (
                meta_same.dev(),
                meta_same.ino(),
                meta_same.len(),
                meta_same.mtime(),
                meta_same.mtime_nsec(),
            ),
            (
                meta1.dev(),
                meta1.ino(),
                meta1.len(),
                meta1.mtime(),
                meta1.mtime_nsec(),
            ),
        );

        look_up();
        let hash2 = BlobHash::of(second);
        assert!(
            !training::kept_at(&port.scope.state, &hash2).exists(),
            "unchanged length and modified time must not be read again"
        );
        assert_eq!(
            fs::read(training::kept_at(&port.scope.state, &hash1)).unwrap(),
            first,
            "first kept checkpoint keeps its bytes after the second is written in place"
        );

        // Once the modified time advances, the next look-up reads and keeps the updated bytes.
        fs::OpenOptions::new()
            .write(true)
            .open(&ckpt)
            .unwrap()
            .set_modified(orig_mtime + Duration::from_secs(2))
            .unwrap();
        look_up();
        assert_eq!(
            fs::read(training::kept_at(&port.scope.state, &hash2)).unwrap(),
            second
        );
        assert_eq!(
            fs::read(training::kept_at(&port.scope.state, &hash1)).unwrap(),
            first,
            "first kept checkpoint still holds its bytes after the second is kept"
        );

        // Replacing the checkpoint with a new length is also read and kept, and shown read-only to
        // the next attempt without changing attempt 1's inode mode.
        let beside = scratch1.join("ck/state.ckpt.tmp");
        fs::write(&beside, third).unwrap();
        fs::set_permissions(&beside, fs::Permissions::from_mode(0o600)).unwrap();
        fs::rename(&beside, &ckpt).unwrap();
        look_up();
        let hash3 = BlobHash::of(third);
        assert_eq!(
            fs::read(training::kept_at(&port.scope.state, &hash3)).unwrap(),
            third
        );
        assert_eq!(fs::symlink_metadata(&ckpt).unwrap().mode() & 0o777, 0o600);

        let scratch2 = port.scope.scratch.join(attempt2.to_hex());
        fs::create_dir_all(&scratch2).unwrap();
        let ask2 = trainer_launch_with_checkpoints(attempt2, vec!["ck/state.ckpt".into()]);
        training::before_launch(&port.scope.state, &scratch2, order, attempt2, &ask2).unwrap();
        let shown2 = scratch2.join("ck/state.ckpt");
        assert_eq!(fs::read(&shown2).unwrap(), third);
        assert_eq!(
            fs::symlink_metadata(&shown2).unwrap().mode() & 0o777,
            0o444,
            "shown checkpoint is read-only"
        );
        assert_eq!(
            fs::symlink_metadata(&ckpt).unwrap().mode() & 0o777,
            0o600,
            "attempt 1's inode keeps its mode"
        );
    }

    // Guards against a unit's in-place checkpoint write mutating or corrupting a kept checkpoint
    // in `by-hash/`.
    #[test]
    fn a_kept_checkpoint_keeps_its_bytes_after_its_unit_writes_the_next_one_in_place() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        let root = tempfile::tempdir().expect("tempdir");
        let (port, _) = scope_on(root.path(), two_cards());
        let order = tid("in-place-ckpt-order");
        let attempt1 = tid("in-place-ckpt-attempt-1");
        let attempt2 = tid("in-place-ckpt-attempt-2");
        let _runs: ScopeState = answered(launch(&port, attempt1, &[]));
        let scratch1 = port.scope.scratch.join(attempt1.to_hex());
        let ask1 = trainer_launch_with_checkpoints(attempt1, vec!["ck/state.ckpt".into()]);
        training::before_launch(&port.scope.state, &scratch1, order, attempt1, &ask1).unwrap();

        fs::create_dir_all(scratch1.join("ck")).unwrap();
        let ckpt = scratch1.join("ck/state.ckpt");
        let first = b"checkpoint-first-whole-bytes";
        let second = b"checkpoint-second-overwritten-in-place-longer";
        fs::write(&ckpt, first).unwrap();
        fs::set_permissions(&ckpt, fs::Permissions::from_mode(0o600)).unwrap();

        let look_up = || {
            let seen: ScopeLookedUp =
                answered(port.handle_look_up(&encode(&ScopeKey { key: attempt1 })));
            assert!(matches!(seen.state, ScopeState::Running { .. }));
        };

        look_up();
        let hash1 = BlobHash::of(first);
        let kept1 = training::kept_at(&port.scope.state, &hash1);
        let ckpt_meta1 = fs::symlink_metadata(&ckpt).unwrap();
        let kept1_meta = fs::symlink_metadata(&kept1).unwrap();
        assert_eq!(fs::read(&kept1).unwrap(), first);
        assert_eq!(kept1_meta.mode() & 0o777, 0o444, "kept file is read-only");
        assert_eq!(kept1_meta.nlink(), 1, "kept file is not hard-linked");
        assert_ne!(
            (kept1_meta.dev(), kept1_meta.ino()),
            (ckpt_meta1.dev(), ckpt_meta1.ino()),
            "kept file is a fresh host-made inode, not the unit's inode"
        );
        assert_eq!(ckpt_meta1.mode() & 0o777, 0o600);
        assert_eq!(ckpt_meta1.nlink(), 1);

        // Overwrite the unit's checkpoint in place without replacing the inode.
        let mut f = fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(&ckpt)
            .unwrap();
        f.write_all(second).unwrap();
        f.flush().unwrap();
        drop(f);
        assert_eq!(
            fs::read(&kept1).unwrap(),
            first,
            "first kept checkpoint keeps its bytes immediately after in-place write"
        );

        look_up();
        let hash2 = BlobHash::of(second);
        let kept2 = training::kept_at(&port.scope.state, &hash2);
        let kept2_meta = fs::symlink_metadata(&kept2).unwrap();
        assert_eq!(fs::read(&kept1).unwrap(), first);
        assert_eq!(fs::read(&kept2).unwrap(), second);
        assert_eq!(kept2_meta.mode() & 0o777, 0o444);
        assert_eq!(kept2_meta.nlink(), 1);
        assert_ne!(
            (kept2_meta.dev(), kept2_meta.ino()),
            (kept1_meta.dev(), kept1_meta.ino())
        );
        assert_ne!(
            (kept2_meta.dev(), kept2_meta.ino()),
            (ckpt_meta1.dev(), ckpt_meta1.ino())
        );

        // Even truncating and deleting the unit's checkpoint leaves both kept checkpoints intact.
        fs::OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(&ckpt)
            .unwrap();
        fs::remove_file(&ckpt).unwrap();
        assert_eq!(fs::read(&kept1).unwrap(), first);
        assert_eq!(fs::read(&kept2).unwrap(), second);

        let scratch2 = port.scope.scratch.join(attempt2.to_hex());
        fs::create_dir_all(&scratch2).unwrap();
        let ask2 = trainer_launch_with_checkpoints(attempt2, vec!["ck/state.ckpt".into()]);
        training::before_launch(&port.scope.state, &scratch2, order, attempt2, &ask2).unwrap();
        assert_eq!(fs::read(scratch2.join("ck/state.ckpt")).unwrap(), second);
    }

    // Guards against `before_launch` linking `by-hash/` into a unit's scratch or marking an
    // unverified, unbounded, writable, or shared kept file as shown.
    #[test]
    fn a_checkpoint_shown_to_the_next_attempt_is_a_checked_copy_and_no_link_into_the_store() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        let root = tempfile::tempdir().expect("tempdir");
        let (port, _) = scope_on(root.path(), two_cards());
        let order = tid("shown-copy-order");
        let attempt1 = tid("shown-copy-attempt-1");
        let _runs: ScopeState = answered(launch(&port, attempt1, &[]));
        let scratch1 = port.scope.scratch.join(attempt1.to_hex());
        let ask1 = trainer_launch_with_checkpoints(attempt1, vec!["ck/state.ckpt".into()]);
        training::before_launch(&port.scope.state, &scratch1, order, attempt1, &ask1).unwrap();

        fs::create_dir_all(scratch1.join("ck")).unwrap();
        let ckpt1 = scratch1.join("ck/state.ckpt");
        let first = b"checkpoint-bytes-for-next-attempt";
        fs::write(&ckpt1, first).unwrap();
        // Even if the unit creates its checkpoint mode 0444, neither store nor before_launch links.
        fs::set_permissions(&ckpt1, fs::Permissions::from_mode(0o444)).unwrap();

        let seen: ScopeLookedUp =
            answered(port.handle_look_up(&encode(&ScopeKey { key: attempt1 })));
        assert!(matches!(seen.state, ScopeState::Running { .. }));

        let hash1 = BlobHash::of(first);
        let kept = training::kept_at(&port.scope.state, &hash1);
        let ckpt1_meta = fs::symlink_metadata(&ckpt1).unwrap();
        let kept_meta = fs::symlink_metadata(&kept).unwrap();
        assert_eq!(kept_meta.mode() & 0o777, 0o444);
        assert_eq!(kept_meta.nlink(), 1);
        assert_ne!(
            (kept_meta.dev(), kept_meta.ino()),
            (ckpt1_meta.dev(), ckpt1_meta.ino())
        );

        let launch_next = |label: &str| {
            let attempt = tid(label);
            let scratch = port.scope.scratch.join(attempt.to_hex());
            fs::create_dir_all(&scratch).unwrap();
            let ask = trainer_launch_with_checkpoints(attempt, vec!["ck/state.ckpt".into()]);
            training::before_launch(&port.scope.state, &scratch, order, attempt, &ask).unwrap();
            (attempt, scratch)
        };

        // Attempt 2 receives a fresh read-only copy with its own inode.
        let (_, scratch2) = launch_next("shown-copy-attempt-2");
        let shown2 = scratch2.join("ck/state.ckpt");
        let shown2_meta = fs::symlink_metadata(&shown2).unwrap();
        assert_eq!(fs::read(&shown2).unwrap(), first);
        assert_eq!(shown2_meta.mode() & 0o777, 0o444);
        assert_eq!(shown2_meta.nlink(), 1);
        assert_ne!(
            (shown2_meta.dev(), shown2_meta.ino()),
            (kept_meta.dev(), kept_meta.ino()),
            "shown checkpoint is a copy, never a link into the store"
        );
        assert_ne!(
            (shown2_meta.dev(), shown2_meta.ino()),
            (ckpt1_meta.dev(), ckpt1_meta.ino()),
            "shown checkpoint is never linked to attempt 1"
        );

        // Attempt 2 chmod-ing and overwriting its shown copy cannot touch the store or attempt 1.
        fs::set_permissions(&shown2, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(&shown2, b"tampered-inside-attempt-2").unwrap();
        assert_eq!(fs::read(&kept).unwrap(), first);
        assert_eq!(fs::symlink_metadata(&kept).unwrap().mode() & 0o777, 0o444);
        assert_eq!(fs::read(&ckpt1).unwrap(), first);

        // A store file whose bytes or length no longer match the pin is never shown.
        fs::set_permissions(&kept, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(&kept, b"checkpoint-bytes-for-next-attempt-with-extra-bytes").unwrap();
        fs::set_permissions(&kept, fs::Permissions::from_mode(0o444)).unwrap();
        let (attempt3, scratch3) = launch_next("shown-copy-attempt-3");
        assert!(!scratch3.join("ck/state.ckpt").exists());
        assert!(!scratch3.join("ck").exists());
        assert_eq!(
            training::keep(&port.scope.state, &port.scope.scratch, attempt3),
            Some(training::Kept::default()),
            "mismatched store file is not marked shown"
        );

        // Restore valid kept bytes, then mutate the store file mid-copy during before_launch:
        // the bounded copy and destination check reject it and leave nothing shown or staged.
        fs::set_permissions(&kept, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(&kept, first).unwrap();
        fs::set_permissions(&kept, fs::Permissions::from_mode(0o444)).unwrap();
        let kept_for_hook = kept.clone();
        let _hook = training::on_next_copy("ckpt", move || {
            fs::set_permissions(&kept_for_hook, fs::Permissions::from_mode(0o600)).unwrap();
            let mut f = fs::OpenOptions::new()
                .append(true)
                .open(&kept_for_hook)
                .unwrap();
            f.write_all(b"-grew-under-copy").unwrap();
            f.flush().unwrap();
            fs::set_permissions(&kept_for_hook, fs::Permissions::from_mode(0o444)).unwrap();
        });
        let (attempt4, scratch4) = launch_next("shown-copy-attempt-4");
        assert!(!scratch4.join("ck/state.ckpt").exists());
        assert_eq!(
            fs::read_dir(scratch4.join("ck")).unwrap().count(),
            0,
            "rejected copy leaves no staged temp file in scratch"
        );
        assert_eq!(
            training::keep(&port.scope.state, &port.scope.scratch, attempt4),
            Some(training::Kept::default()),
            "copy changed mid-flight is not marked shown"
        );

        // Restore valid bytes, then verify writable (0600) or hard-linked (nlink > 1) store entries
        // are refused by open_kept and never shown.
        fs::set_permissions(&kept, fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(&kept, first).unwrap();
        let (attempt5, scratch5) = launch_next("shown-copy-attempt-5");
        assert!(!scratch5.join("ck/state.ckpt").exists());
        assert_eq!(
            training::keep(&port.scope.state, &port.scope.scratch, attempt5),
            Some(training::Kept::default()),
            "writable store file is refused"
        );

        fs::set_permissions(&kept, fs::Permissions::from_mode(0o444)).unwrap();
        let alias = root.path().join("kept-alias");
        fs::hard_link(&kept, &alias).unwrap();
        let (attempt6, scratch6) = launch_next("shown-copy-attempt-6");
        assert!(!scratch6.join("ck/state.ckpt").exists());
        assert_eq!(
            training::keep(&port.scope.state, &port.scope.scratch, attempt6),
            Some(training::Kept::default()),
            "hard-linked store file is refused"
        );
        fs::remove_file(&alias).unwrap();

        let (_, scratch7) = launch_next("shown-copy-attempt-7");
        assert_eq!(fs::read(scratch7.join("ck/state.ckpt")).unwrap(), first);
    }

    // Guards against keeping a torn checkpoint that changes while being read or copied; it must be
    // skipped at that look and kept whole at a later look.
    #[test]
    fn a_checkpoint_caught_while_it_is_written_is_kept_at_a_later_look_and_never_torn() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        let root = tempfile::tempdir().expect("tempdir");
        let (port, _) = scope_on(root.path(), two_cards());
        let order = tid("torn-ckpt-order");
        let attempt1 = tid("torn-ckpt-attempt-1");
        let _runs: ScopeState = answered(launch(&port, attempt1, &[]));
        let scratch1 = port.scope.scratch.join(attempt1.to_hex());
        let ask1 = trainer_launch_with_checkpoints(attempt1, vec!["ck/state.ckpt".into()]);
        training::before_launch(&port.scope.state, &scratch1, order, attempt1, &ask1).unwrap();

        fs::create_dir_all(scratch1.join("ck")).unwrap();
        let ckpt = scratch1.join("ck/state.ckpt");
        let by_hash = port.scope.state.join("train-kept").join("by-hash");
        let by_hash_count = || {
            if !by_hash.exists() {
                0
            } else {
                fs::read_dir(&by_hash).unwrap().count()
            }
        };
        let look_up = || {
            let seen: ScopeLookedUp =
                answered(port.handle_look_up(&encode(&ScopeKey { key: attempt1 })));
            assert!(matches!(seen.state, ScopeState::Running { .. }));
        };

        // 1. Checkpoint grows while being copied into by-hash: not kept at that look, kept whole
        // at the next look.
        let partial = b"half-written-checkpoint";
        let rest = b"-and-the-rest-of-it";
        let mut whole = partial.to_vec();
        whole.extend_from_slice(rest);
        fs::write(&ckpt, partial).unwrap();
        let ckpt_a = ckpt.clone();
        let _hook_a = training::on_next_copy("kept", move || {
            let mut f = fs::OpenOptions::new().append(true).open(&ckpt_a).unwrap();
            f.write_all(rest).unwrap();
            f.flush().unwrap();
        });
        look_up();
        assert_eq!(by_hash_count(), 0, "growing checkpoint is never kept torn");
        assert!(!training::kept_at(&port.scope.state, &BlobHash::of(partial)).exists());
        assert!(!training::kept_at(&port.scope.state, &BlobHash::of(&whole)).exists());

        look_up();
        let hash_whole = BlobHash::of(&whole);
        let kept_whole = training::kept_at(&port.scope.state, &hash_whole);
        assert_eq!(fs::read(&kept_whole).unwrap(), whole);
        assert_eq!(
            fs::symlink_metadata(&kept_whole).unwrap().mode() & 0o777,
            0o444
        );
        assert_eq!(fs::symlink_metadata(&kept_whole).unwrap().nlink(), 1);
        assert_eq!(
            by_hash_count(),
            1,
            "only the whole checkpoint is in by-hash"
        );

        // 2. Checkpoint overwritten in place with the same length (and restored mtime) under the
        // copy: destination hash disagrees with pin, so not kept at that look and kept at the next.
        let v1 = b"same-length-ckpt-version-1";
        let v2 = b"same-length-ckpt-version-2";
        fs::write(&ckpt, v1).unwrap();
        let v1_mtime = fs::symlink_metadata(&ckpt).unwrap().modified().unwrap();
        let ckpt_b = ckpt.clone();
        let _hook_b = training::on_next_copy("kept", move || {
            let mut f = fs::OpenOptions::new().write(true).open(&ckpt_b).unwrap();
            f.write_all(v2).unwrap();
            f.flush().unwrap();
            f.set_modified(v1_mtime).unwrap();
        });
        look_up();
        assert!(
            !training::kept_at(&port.scope.state, &BlobHash::of(v1)).exists(),
            "stale hash is not kept with overwritten bytes"
        );
        assert!(
            !training::kept_at(&port.scope.state, &BlobHash::of(v2)).exists(),
            "in-flight overwrite is not kept at that look"
        );
        assert_eq!(by_hash_count(), 1);

        look_up();
        let hash_v2 = BlobHash::of(v2);
        let kept_v2 = training::kept_at(&port.scope.state, &hash_v2);
        assert_eq!(fs::read(&kept_v2).unwrap(), v2);
        assert_eq!(
            fs::symlink_metadata(&kept_v2).unwrap().mode() & 0o777,
            0o444
        );
        assert_eq!(fs::symlink_metadata(&kept_v2).unwrap().nlink(), 1);
        assert!(!training::kept_at(&port.scope.state, &BlobHash::of(v1)).exists());
        assert_eq!(by_hash_count(), 2);

        // 3. Checkpoint changes while open_whole hashes it: not kept at that look, kept whole next.
        let c1 = b"open-whole-partial-1";
        let c1_rest = b"-completed";
        let mut c1_whole = c1.to_vec();
        c1_whole.extend_from_slice(c1_rest);
        fs::write(&ckpt, c1).unwrap();
        let ckpt_c = ckpt.clone();
        let _hook_c = training::on_next_open_whole(move || {
            let mut f = fs::OpenOptions::new().append(true).open(&ckpt_c).unwrap();
            f.write_all(c1_rest).unwrap();
            f.flush().unwrap();
        });
        look_up();
        assert!(!training::kept_at(&port.scope.state, &BlobHash::of(c1)).exists());
        assert!(!training::kept_at(&port.scope.state, &BlobHash::of(&c1_whole)).exists());
        assert_eq!(by_hash_count(), 2);

        look_up();
        let kept_c1 = training::kept_at(&port.scope.state, &BlobHash::of(&c1_whole));
        assert_eq!(fs::read(&kept_c1).unwrap(), c1_whole);
        assert_eq!(by_hash_count(), 3);
    }

    // Guards against two orders with equal checkpoints sharing a unit inode or reaching each
    // other's kept or shown files; they share one host-owned read-only entry in `by-hash/`.
    #[test]
    fn two_orders_with_equal_checkpoints_share_one_read_only_kept_file_and_reach_neither_others_scratch()
     {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};

        let root = tempfile::tempdir().expect("tempdir");
        let (port, _) = scope_on(root.path(), two_cards());
        let order_a = tid("equal-ckpt-order-a");
        let order_b = tid("equal-ckpt-order-b");
        let a1 = tid("equal-ckpt-a-1");
        let b1 = tid("equal-ckpt-b-1");
        let a2 = tid("equal-ckpt-a-2");
        let b2 = tid("equal-ckpt-b-2");
        let names = vec!["ck/state.ckpt".into(), "ck/ro.ckpt".into()];

        let _runs_a: ScopeState = answered(launch(&port, a1, &[]));
        let _runs_b: ScopeState = answered(launch(&port, b1, &[]));
        let scratch_a1 = port.scope.scratch.join(a1.to_hex());
        let scratch_b1 = port.scope.scratch.join(b1.to_hex());
        training::before_launch(
            &port.scope.state,
            &scratch_a1,
            order_a,
            a1,
            &trainer_launch_with_checkpoints(a1, names.clone()),
        )
        .unwrap();
        training::before_launch(
            &port.scope.state,
            &scratch_b1,
            order_b,
            b1,
            &trainer_launch_with_checkpoints(b1, names.clone()),
        )
        .unwrap();

        let shared = b"equal-checkpoint-bytes-across-two-orders";
        let shared_ro = b"equal-readonly-checkpoint-bytes-across-orders";
        for scratch in [&scratch_a1, &scratch_b1] {
            fs::create_dir_all(scratch.join("ck")).unwrap();
            fs::write(scratch.join("ck/state.ckpt"), shared).unwrap();
            fs::set_permissions(
                scratch.join("ck/state.ckpt"),
                fs::Permissions::from_mode(0o600),
            )
            .unwrap();
            fs::write(scratch.join("ck/ro.ckpt"), shared_ro).unwrap();
            fs::set_permissions(
                scratch.join("ck/ro.ckpt"),
                fs::Permissions::from_mode(0o444),
            )
            .unwrap();
        }

        let look_up = |key: Id| {
            let seen: ScopeLookedUp = answered(port.handle_look_up(&encode(&ScopeKey { key })));
            assert!(matches!(seen.state, ScopeState::Running { .. }));
        };
        let ino_of = |p: &Path| {
            let m = fs::symlink_metadata(p).unwrap();
            (m.dev(), m.ino())
        };

        look_up(a1);
        let kept_state = training::kept_at(&port.scope.state, &BlobHash::of(shared));
        let kept_ro = training::kept_at(&port.scope.state, &BlobHash::of(shared_ro));
        let kept_state_id = ino_of(&kept_state);
        let kept_ro_id = ino_of(&kept_ro);
        assert_eq!(
            fs::symlink_metadata(&kept_state).unwrap().mode() & 0o777,
            0o444
        );
        assert_eq!(fs::symlink_metadata(&kept_state).unwrap().nlink(), 1);
        assert_eq!(
            fs::symlink_metadata(&kept_ro).unwrap().mode() & 0o777,
            0o444
        );
        assert_eq!(fs::symlink_metadata(&kept_ro).unwrap().nlink(), 1);

        look_up(b1);
        assert_eq!(
            ino_of(&kept_state),
            kept_state_id,
            "equal checkpoints across orders share one read-only kept file"
        );
        assert_eq!(
            ino_of(&kept_ro),
            kept_ro_id,
            "equal read-only checkpoints across orders share one read-only kept file"
        );
        assert_eq!(
            fs::read_dir(port.scope.state.join("train-kept/by-hash"))
                .unwrap()
                .count(),
            2
        );
        for (name, kept_id) in [("ck/state.ckpt", kept_state_id), ("ck/ro.ckpt", kept_ro_id)] {
            let a1_id = ino_of(&scratch_a1.join(name));
            let b1_id = ino_of(&scratch_b1.join(name));
            assert_ne!(a1_id, kept_id);
            assert_ne!(b1_id, kept_id);
            assert_ne!(a1_id, b1_id);
            assert_eq!(
                fs::symlink_metadata(scratch_a1.join(name)).unwrap().nlink(),
                1
            );
            assert_eq!(
                fs::symlink_metadata(scratch_b1.join(name)).unwrap().nlink(),
                1
            );
        }

        // Order A mutating its own scratch files touches neither the store nor Order B's scratch.
        fs::set_permissions(
            scratch_a1.join("ck/ro.ckpt"),
            fs::Permissions::from_mode(0o600),
        )
        .unwrap();
        fs::write(scratch_a1.join("ck/state.ckpt"), b"order-a-poison").unwrap();
        fs::write(scratch_a1.join("ck/ro.ckpt"), b"order-a-ro-poison").unwrap();
        assert_eq!(fs::read(&kept_state).unwrap(), shared);
        assert_eq!(fs::read(&kept_ro).unwrap(), shared_ro);
        assert_eq!(fs::read(scratch_b1.join("ck/state.ckpt")).unwrap(), shared);
        assert_eq!(fs::read(scratch_b1.join("ck/ro.ckpt")).unwrap(), shared_ro);

        // Retries of both orders receive distinct fresh read-only copies.
        let scratch_a2 = port.scope.scratch.join(a2.to_hex());
        let scratch_b2 = port.scope.scratch.join(b2.to_hex());
        fs::create_dir_all(&scratch_a2).unwrap();
        fs::create_dir_all(&scratch_b2).unwrap();
        training::before_launch(
            &port.scope.state,
            &scratch_a2,
            order_a,
            a2,
            &trainer_launch_with_checkpoints(a2, names.clone()),
        )
        .unwrap();
        training::before_launch(
            &port.scope.state,
            &scratch_b2,
            order_b,
            b2,
            &trainer_launch_with_checkpoints(b2, names),
        )
        .unwrap();

        for (name, bytes, kept_id) in [
            ("ck/state.ckpt", shared.as_slice(), kept_state_id),
            ("ck/ro.ckpt", shared_ro.as_slice(), kept_ro_id),
        ] {
            let shown_a2 = scratch_a2.join(name);
            let shown_b2 = scratch_b2.join(name);
            assert_eq!(fs::read(&shown_a2).unwrap(), bytes);
            assert_eq!(fs::read(&shown_b2).unwrap(), bytes);
            assert_eq!(
                fs::symlink_metadata(&shown_a2).unwrap().mode() & 0o777,
                0o444
            );
            assert_eq!(
                fs::symlink_metadata(&shown_b2).unwrap().mode() & 0o777,
                0o444
            );
            assert_eq!(fs::symlink_metadata(&shown_a2).unwrap().nlink(), 1);
            assert_eq!(fs::symlink_metadata(&shown_b2).unwrap().nlink(), 1);
            assert_ne!(ino_of(&shown_a2), kept_id);
            assert_ne!(ino_of(&shown_b2), kept_id);
            assert_ne!(ino_of(&shown_a2), ino_of(&shown_b2));
        }

        // Order A's retry chmod-ing and overwriting its shown files reaches neither store nor B's retry.
        for name in ["ck/state.ckpt", "ck/ro.ckpt"] {
            let shown_a2 = scratch_a2.join(name);
            fs::set_permissions(&shown_a2, fs::Permissions::from_mode(0o600)).unwrap();
            fs::write(&shown_a2, b"order-a2-poison").unwrap();
        }
        assert_eq!(fs::read(&kept_state).unwrap(), shared);
        assert_eq!(fs::read(&kept_ro).unwrap(), shared_ro);
        assert_eq!(fs::read(scratch_b2.join("ck/state.ckpt")).unwrap(), shared);
        assert_eq!(fs::read(scratch_b2.join("ck/ro.ckpt")).unwrap(), shared_ro);
        assert_eq!(
            fs::symlink_metadata(scratch_b2.join("ck/state.ckpt"))
                .unwrap()
                .mode()
                & 0o777,
            0o444
        );
        assert_eq!(
            fs::symlink_metadata(scratch_b2.join("ck/ro.ckpt"))
                .unwrap()
                .mode()
                & 0o777,
            0o444
        );
    }
    /// Records what the launch-path facts say after every vault change, as the Gate hands
    /// each change to the ports that observe the vault.
    struct ExecutionProbe {
        scope: LocalScope,
        seen: Arc<Mutex<bool>>,
    }

    impl OutsidePort for ExecutionProbe {
        fn send(&self, _act: Id, _request: &[u8]) -> SendOutcome {
            SendOutcome::Unknown
        }

        fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
            LookUp::CannotTell
        }

        fn observes_vault(&self) -> bool {
            true
        }

        fn observe_vault(&self, read: &ReadState) {
            *self.seen.lock().unwrap() =
                collect_vault_facts(read, &self.scope, read.machine).execution_on;
        }
    }

    // Guards against a machine turning execution on by itself under cover of an earlier switch's ack.
    #[test]
    fn a_machine_switch_ack_counts_only_for_the_setting_act_it_acknowledged() {
        use core_gate::core_body::part_a::setting::{SET, SlotValue};
        use core_grant::Reach;
        use pack_gpu_jobs::fleet::switch::{
            EXECUTION_KEY_POWER, SWITCH, SWITCH_ACK, SwitchMode, SwitchRequest, SwitchStatus,
        };
        use pack_gpu_jobs::keys;
        use proofs_host::{Build, Vault, done};

        let place = core_vault::log::log_place();
        let seen = Arc::new(Mutex::new(false));
        let probe_scope = LocalScope {
            machine: tid("machine"),
            place,
            room: tid("room"),
            lead: tid("lead"),
            mirror: PathBuf::from("/mirror"),
            state: PathBuf::from("/state"),
            scratch: PathBuf::from("/scratch"),
            account: "test".into(),
            line: tid("line"),
            unit: UNIT,
        };
        let probe = Arc::new(ExecutionProbe {
            scope: probe_scope,
            seen: seen.clone(),
        });
        let build = Build::default()
            .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
            .opening_with(move |opening| {
                opening
                    .ports
                    .outside
                    .insert(Name::new("test.execution_probe"), probe.clone());
            });
        let mut home = Vault::open(build);
        home.install(&pack_gpu_jobs::declaration());
        home.never_ask_for_reversible_work();
        let me = home.this_machine();
        let home_id = me.id;
        home.give(
            me,
            None,
            &[SET, EXECUTION_KEY_POWER, SWITCH_ACK],
            Reach::Vault,
        );
        let asked: SwitchStatus = home.owner(
            SWITCH,
            &SwitchRequest {
                machine: home_id,
                expected_revision: None,
                mode: SwitchMode::On,
                reason: None,
            },
            place,
        );
        assert!(!asked.acked);
        let outcome = home.host().drive_machine_switch();
        assert!(
            format!("{outcome:?}").starts_with("Acked"),
            "the home machine takes the owner's switch on: {outcome:?}"
        );
        assert!(*seen.lock().unwrap(), "the acked switch act itself counts");
        let pause = home.set_signed_at(
            None,
            keys::MACHINE_EXECUTION,
            SettingPlace::Machine(home_id),
            Value::Name(Name::new("paused")),
        );
        home.done_or_confirmed(pause, &SET);
        assert!(!*seen.lock().unwrap(), "the owner's pause stops it");
        let rogue_now = Moment(home.now());
        let rogue_times = Times {
            recording: rogue_now,
            authority: rogue_now,
        };
        let rogue_call = CallId::of(&[b"rogue-home-on"]);
        let rogue_presented = home
            .host()
            .gate()
            .present_machine_key(rogue_call, rogue_times)
            .unwrap();
        let rogue_input = ActInput {
            args: postcard::to_allocvec(&SlotValue {
                key: keys::MACHINE_EXECUTION,
                place: SettingPlace::Machine(home_id),
                value: Value::Name(Name::new("on")),
            })
            .unwrap(),
            ..ActInput::default()
        }
        .encode();
        let rogue_ans = home.host().call(core_gate::types::CallReq {
            call: rogue_call,
            verb: SET,
            input: rogue_input,
            presented: rogue_presented,
            for_whom: None,
            place,
        });
        done(rogue_ans, &SET);
        assert!(
            !*seen.lock().unwrap(),
            "a setting act the ack never acknowledged does not turn execution on"
        );
    }
}
