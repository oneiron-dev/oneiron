//! One foreground controller per execution lane (vault, world, lead, room).
//! With `inbox: true`, omit `carrier` and `carrier_key`: the lead reads and takes
//! its own dispatch wakes. The room and place still bind the home kit and Owner
//! controls; all shown rooms share one execution lane and one harness session.
//! The operator quiesces the old loop, reviews the first due reason and fixes HOME
//! before arming. To hand back: pause, wait for cleanup and end, stop this process,
//! then disarm.
//!
//! `events.jsonl` is the store's ordered stream. Its `user.oneiron.clock`
//! attribute seals the whole stream on the same inode. Every line carries
//! vault/world/room/lead/carrier. A refusal names the candidate token and reason,
//! rule, observed, bound and optional eligible boot ms (gap in ms, other rules in
//! counts). Attempts share session and named call. Intent samples the token,
//! reason, prior takes, stop revision and three limits. Won adds receipt, takes
//! and the actual task; uncertain records prior and observed takes, not a win.
//! Start dates authorization (boot id, elapsed and wall ms), not successful exec.
//! End gives outcome, nullable code, signal, duration in ms and verified turn id.
//!
//! From a take on the clock asks once a second whether the wake still stands, one
//! question at a time, and hears one of three things. It stands: the turn may go on
//! for one lease (`LEASE`) from the moment the door read it. It ended, by the
//! Owner's pause or because the wake or the profile is not what was won: the turn
//! stops at once. Or nothing, from a door that is slow or silent. That alone stops
//! nothing: a wake not yet released waits for a word; a house turn that hears no
//! other one stops at the end of its lease, while a native turn holds at the end of
//! its lease (beginning nothing new) until a fresh word read after the lapse, an
//! ended wake, a stop, or its deadline.
//!
//! The profile's `harness_protocol` says how its lead's harness is driven:
//! `claude-code` when it says nothing, or `antigravity`, the boxed lead kit
//! (boxed_turn.rs, with the outcomes such a turn can end with). An end whose
//! outcome is `refused` is the provider's refusal for capacity, not the clock's
//! own line of that kind. It adds `reset_ms`, the wall clock from which the input
//! it holds may run again. Until then nothing more is taken. Retry then admits
//! that input under a new session and names the refused one in `of`: no second
//! take, so no second won. Gap and cap do not count the refused start.
//!
//! `definition` in the profile binds the lead to one saved definition, by its
//! full id and for as long as the clock is armed. Before arming, the Owner
//! installs `agentdef` in the vault and lets the lead read it at this place.
//! A take then runs from the list of the version that is newest at that take, and
//! a retry from the list of the one that is newest when it is admitted. For one
//! that is off, retired or not shown nothing is taken and no retry is admitted.
//! Start says where the list came from (`source`): the definition's own, the
//! profile's `entries` when none is bound or its list is empty, or `legacy`, the
//! command with no list. It names the definition and version read, also of an
//! empty list.

mod boxed_turn;
mod definition;
mod guard;
pub mod inbox;
mod lanes;
mod record;
mod supervisor;
mod turn;

pub use lanes::{Decide, DecideFallback, LaneGate, LaneOf, RoomLane, RoomSet};
pub use record::{ClockAnchorKind, ClockLaneKey};

pub mod handoff;
pub mod native;
pub mod returns;

use crate::vault_ids::whole_id;
use ClockError::{Busy, InvalidProfile, Unavailable};
use core_gate::types::CallId;
use core_rows::scope::Place;
use guard::{Cause, Stage};
use host_door_client::{OwnKey, ask, call_as, fresh_name};
use native::{Asked, Heard, RELEASE_WAIT};
use record::{Decision, Request, StartEntry, Store, Time};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::env;
use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::process::ExitStatusExt;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const IDLE: Duration = Duration::from_secs(4);
const SECOND: Duration = Duration::from_secs(1);
/// How long a permission outlives the last moment that its wake stood, in the clock of a house and in a native one. An
/// act of the turn's own can hold the serving host for longer than a tick, and a read that waited behind it is no stop.
/// A native host asks for the win and both stops itself at each effect.
const LEASE: Duration = Duration::from_secs(10);
const READ: &str = "talk.wake.read";
const ROOM: &str = "talk.read.room";
const TAKE: &str = "talk.wake.take";
static STOP: AtomicBool = AtomicBool::new(false);

type ClockResult<T> = std::result::Result<T, ClockError>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelEntry {
    pub name: String,
    pub when: String,
    pub args: [String; 2],
}

/// How a lead's harness is driven, under the names the kits give as `ONEIRON_HARNESS`. Only the trusted profile says
/// it: it is never read out of a model's, a program's or an entry's text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HarnessProtocol {
    /// The resident turn of a Claude Code kit.
    #[default]
    ClaudeCode,
    /// The boxed print of an Antigravity lead kit.
    Antigravity,
}

impl HarnessProtocol {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub fn wire_name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude-code",
            Self::Antigravity => "antigravity",
        }
    }
}

/// How the lead's harness is held: `boxed` runs in the isolated user/PID namespace (default),
/// while `house` keeps the host PID namespace and session environment with subreaper cleanup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum HarnessHold {
    #[default]
    Boxed,
    House,
}

impl HarnessHold {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

fn deserialize_entries<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Vec<ModelEntry>>, D::Error> {
    Vec::<ModelEntry>::deserialize(d).map(Some)
}

fn deserialize_definition<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub vault: String,
    pub place: Place,
    pub room: String,
    #[serde(default)]
    pub reply_in_thread: bool,
    pub lead: String,
    /// Read this resident's dispatch inbox. The home room is the fallback for non-room causes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub inbox: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub carrier: String,
    pub seats: PathBuf,
    #[serde(default)]
    pub receivers: Vec<handoff::Receiver>,
    #[serde(default)]
    pub carrier_key: PathBuf,
    pub new: PathBuf,
    pub lead_key: PathBuf,
    #[serde(default)]
    pub program: PathBuf,
    #[serde(default)]
    pub harness: PathBuf,
    #[serde(default, skip_serializing_if = "HarnessProtocol::is_default")]
    pub harness_protocol: HarnessProtocol,
    #[serde(default, skip_serializing_if = "HarnessHold::is_default")]
    pub harness_hold: HarnessHold,
    #[serde(default)]
    pub resume: String,
    pub table: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_entries"
    )]
    pub entries: Option<Vec<ModelEntry>>,
    /// The lead's own definition, by its full id. Its list, when it names any model, stands before `entries`.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_definition"
    )]
    pub definition: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "native::deserialize_native"
    )]
    pub native: Option<native::NativeReference>,
    /// The gate of this room's lane (`lanes`): `None` wakes the lead on every turn of the room, as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gate: Option<LaneGate>,
    /// The lead's decision model for the pings of a gated lane (`lanes`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decide: Option<Decide>,
    /// More rooms than `room`, one lane each (`lanes`): the clock then runs the lanes and no turn itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rooms: Option<RoomSet>,
    /// On the profile of one lane of a set: the set's own room and workspace, which the lead's and the carrier's
    /// install name (their `.made`); the lane's workspace is the set's with its kit led to the lane's room.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lane_of: Option<LaneOf>,
    /// The anchor kind of this profile's fork lane (F18): `None` is the room's lane, or the inbox's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anchor: Option<ClockAnchorKind>,
    /// The slot of this profile's fork lane (F18): two forks of one lead in one room (a thread fork beside a channel
    /// fork, a Shadow Clone beside a Wood Clone) name different slots and hold different lanes. `None` keeps the lane,
    /// its journal and its workspace exactly where they were before forks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    #[serde(skip)]
    validated_scope: Option<returns::Scope>,
    #[serde(skip)]
    validated_native: Option<native::ValidatedNative>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClockError {
    InvalidProfile,
    Busy,
    Unavailable,
}

impl From<io::Error> for ClockError {
    fn from(_: io::Error) -> Self {
        Unavailable
    }
}

fn valid(ok: bool) -> ClockResult<()> {
    ok.then_some(()).ok_or(InvalidProfile)
}

fn check_refusal_actor(reply: &Value, person: &str) -> ClockResult<()> {
    if let Some(actor) = reply.pointer("/error/data/receipt/actor")
        && !actor.is_null()
    {
        valid(*actor == json!({"kind":"Person","id":person}))?;
    }
    Ok(())
}

fn open_key(key: &Path) -> ClockResult<OwnKey> {
    OwnKey::open(key).map_err(|_| InvalidProfile)
}

fn id(s: &str) -> bool {
    whole_id(s).is_some()
}

struct NoDupJson(Value);

impl<'de> Deserialize<'de> for NoDupJson {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::{Error, MapAccess, SeqAccess, Visitor};
        struct JsonVisitor;
        impl<'de> Visitor<'de> for JsonVisitor {
            type Value = NoDupJson;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("JSON without duplicate keys")
            }
            fn visit_bool<E>(self, v: bool) -> Result<NoDupJson, E> {
                Ok(NoDupJson(Value::Bool(v)))
            }
            fn visit_i64<E>(self, v: i64) -> Result<NoDupJson, E> {
                Ok(NoDupJson(v.into()))
            }
            fn visit_u64<E>(self, v: u64) -> Result<NoDupJson, E> {
                Ok(NoDupJson(v.into()))
            }
            fn visit_f64<E: Error>(self, v: f64) -> Result<NoDupJson, E> {
                serde_json::Number::from_f64(v)
                    .map(|n| NoDupJson(Value::Number(n)))
                    .ok_or_else(|| E::custom("non-finite number"))
            }
            fn visit_str<E>(self, v: &str) -> Result<NoDupJson, E> {
                Ok(NoDupJson(Value::String(v.to_owned())))
            }
            fn visit_string<E>(self, v: String) -> Result<NoDupJson, E> {
                Ok(NoDupJson(Value::String(v)))
            }
            fn visit_unit<E>(self) -> Result<NoDupJson, E> {
                Ok(NoDupJson(Value::Null))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<NoDupJson, A::Error> {
                let mut out = Vec::new();
                while let Some(elem) = seq.next_element::<NoDupJson>()? {
                    out.push(elem.0);
                }
                Ok(NoDupJson(Value::Array(out)))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<NoDupJson, A::Error> {
                let mut out = serde_json::Map::new();
                while let Some((k, v)) = map.next_entry::<String, NoDupJson>()? {
                    if out.insert(k, v.0).is_some() {
                        return Err(A::Error::custom("duplicate key"));
                    }
                }
                Ok(NoDupJson(Value::Object(out)))
            }
        }
        deserializer.deserialize_any(JsonVisitor)
    }
}

fn json_bytes(bytes: &[u8]) -> ClockResult<Value> {
    serde_json::from_slice::<NoDupJson>(bytes)
        .map(|v| v.0)
        .map_err(|_| InvalidProfile)
}

fn json(text: &str) -> ClockResult<Value> {
    json_bytes(text.as_bytes())
}

fn place(text: &str) -> ClockResult<Place> {
    valid(!text.is_empty() && text.trim() == text)?;
    let raw = json(text)?;
    let p: Place = serde_json::from_value(raw.clone()).map_err(|_| InvalidProfile)?;
    valid(raw == json!(p))?;
    Ok(p)
}

fn current_euid() -> u32 {
    unsafe extern "C" {
        fn geteuid() -> u32;
    }
    // SAFETY: POSIX geteuid has no preconditions or side effects.
    unsafe { geteuid() }
}

fn profile_io_err(e: io::Error) -> ClockError {
    if matches!(
        e.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory | io::ErrorKind::InvalidInput
    ) {
        InvalidProfile
    } else {
        Unavailable
    }
}

fn canon_profile(path: &Path) -> ClockResult<PathBuf> {
    path.canonicalize().map_err(|_| InvalidProfile)
}

fn is_safe_ancestor(dir: &Path) -> io::Result<bool> {
    let meta = fs::metadata(dir)?;
    if !meta.is_dir() {
        return Ok(false);
    }
    // Reject world-writable non-sticky ancestors (e.g. 0777), while allowing
    // non-world-writable host/userns ancestors (including overflowuid 65534 and
    // group-owned temp/workspace roots) and sticky temp directories (e.g. /tmp).
    let mode = meta.mode();
    Ok(mode & 0o002 == 0 || mode & 0o1000 != 0)
}

fn check_ancestors(start: &Path, err: ClockError) -> ClockResult<()> {
    for anc in start.ancestors().skip(1) {
        if !is_safe_ancestor(anc).map_err(|_| err.clone())? {
            return Err(err);
        }
    }
    Ok(())
}

fn protected_home(path: &Path) -> ClockResult<PathBuf> {
    if path.as_os_str().is_empty()
        || !path.is_absolute()
        || path.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Err(Unavailable);
    }
    let euid = current_euid();
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() || meta.uid() != euid || meta.mode() & 0o022 != 0 {
        return Err(Unavailable);
    }
    let canon = path.canonicalize()?;
    check_ancestors(&canon, Unavailable)?;
    Ok(canon)
}

fn protected_profile(path: &Path) -> ClockResult<PathBuf> {
    valid(!path.as_os_str().is_empty())?;
    valid(path.is_absolute())?;
    let euid = current_euid();
    let meta = fs::symlink_metadata(path).map_err(profile_io_err)?;
    valid(
        meta.is_file() && meta.len() <= 64 * 1024 && meta.uid() == euid && meta.mode() & 0o022 == 0,
    )?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let pmeta = fs::symlink_metadata(parent).map_err(profile_io_err)?;
    valid(pmeta.is_dir() && pmeta.uid() == euid && pmeta.mode() & 0o022 == 0)?;
    let parent_canon = parent.canonicalize().map_err(profile_io_err)?;
    check_ancestors(&parent_canon, InvalidProfile)?;
    let name = path.file_name().ok_or(InvalidProfile)?;
    Ok(parent_canon.join(name))
}

fn is_valid_entry_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn is_valid_when(when: &str) -> bool {
    !when.trim().is_empty()
        && !when
            .chars()
            .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
}

fn is_valid_model_id(model: &str) -> bool {
    !model.is_empty()
        && !model.starts_with('-')
        && !model.chars().any(|c| c.is_control() || c.is_whitespace())
}

fn validate_entries(entries: &[ModelEntry]) -> ClockResult<()> {
    valid(!entries.is_empty())?;
    let mut names = std::collections::BTreeSet::new();
    for entry in entries {
        valid(is_valid_entry_name(&entry.name))?;
        valid(names.insert(entry.name.as_str()))?;
        valid(is_valid_when(&entry.when))?;
        valid(entry.args[0] == "--model")?;
        valid(is_valid_model_id(&entry.args[1]))?;
    }
    Ok(())
}

fn validate_raw_entries(raw: &Value) -> ClockResult<()> {
    valid(raw.get("entries").is_none_or(Value::is_array))
}

pub fn read_profile(path: &Path) -> Result<Profile, ClockError> {
    let profile_path = protected_profile(path)?;
    let bytes = fs::read(&profile_path).map_err(profile_io_err)?;
    let raw = json_bytes(&bytes)?;
    validate_raw_entries(&raw)?;
    let mut p: Profile = serde_json::from_value(raw.clone()).map_err(|_| InvalidProfile)?;
    p.entries.as_deref().map_or(Ok(()), validate_entries)?;
    // Even a lane at a whole-world place must agree with its set about crossing worlds.
    valid(raw["place"] == json!(p.place))?;
    valid(match &p.lane_of {
        None => p.place == Place::whole_world(p.place.world),
        Some(set) if set.all_worlds => {
            set.place == Place::whole_world(set.place.world) && p.place.world != set.place.world
        }
        Some(set) => {
            set.place == Place::whole_world(p.place.world) && p.place.is_inside(&set.place)
        }
    })?;
    valid(
        [&p.vault, &p.room, &p.lead]
            .into_iter()
            .chain(&p.definition)
            .all(|s| id(s)),
    )?;
    if p.inbox {
        valid(
            p.carrier.is_empty()
                && p.carrier_key.as_os_str().is_empty()
                && p.rooms.is_none()
                && p.lane_of.is_none()
                && p.gate.is_none()
                && p.decide.is_none()
                && p.receivers.is_empty(),
        )?;
    } else {
        valid(id(&p.carrier) && p.lead != p.carrier)?;
    }
    valid(!(p.native.is_some() && p.harness_hold == HarnessHold::House))?;
    if let Some(set) = &p.rooms {
        valid(
            p.native.is_none()
                && p.lane_of.is_none()
                && !p.uses_box()
                && set.rooms.iter().all(|lane| id(&lane.room))
                && set.worlds.iter().all(|w| id(w)),
        )?;
    }
    if let Some(set) = &p.lane_of {
        valid(id(&set.room) && set.new.is_absolute())?;
    }
    valid(p.native.is_none() || (p.gate.is_none() && p.decide.is_none()))?;
    handoff::validate(&p, raw.get("receivers"))?;
    boxed_turn::validate(&p)?;
    if let Some(table) = &p.table {
        place(table)?;
    }
    p.paths(&profile_path)?;
    p.validated_native = native::validate(&p)?;
    p.validated_scope = returns::Scope::of(&p);
    Ok(p)
}

fn disjoint(a: &Path, b: &Path) -> bool {
    !a.starts_with(b) && !b.starts_with(a)
}

impl Profile {
    pub fn uses_box(&self) -> bool {
        self.harness_protocol == HarnessProtocol::Antigravity
            && self.harness_hold == HarnessHold::Boxed
    }

    fn folders(&self) -> impl Iterator<Item = &PathBuf> {
        [&self.new, &self.lead_key]
            .into_iter()
            .chain((!self.inbox).then_some(&self.carrier_key))
    }

    fn paths(&self, profile_path: &Path) -> ClockResult<()> {
        for dir in self.folders() {
            valid(dir.is_absolute() && dir.is_dir())?;
        }
        let new = canon_profile(&self.new)?;
        let lead_key = canon_profile(&self.lead_key)?;
        valid(!profile_path.starts_with(&new) && disjoint(&lead_key, &new))?;
        if !self.inbox {
            let carrier_key = canon_profile(&self.carrier_key)?;
            valid(disjoint(&carrier_key, &lead_key) && disjoint(&carrier_key, &new))?;
        }
        valid(
            self.seats.is_absolute()
                && fs::metadata(&self.seats).is_ok_and(|m| m.file_type().is_socket()),
        )?;
        if self.native.is_none() {
            turn::preflight(&self.program, &self.harness, &self.resume)
                .map_err(|_| InvalidProfile)?;
        }
        Ok(())
    }

    fn store(&self) -> ClockResult<Store> {
        let home = PathBuf::from(env::var_os("HOME").ok_or(Unavailable)?);
        self.store_in(&home)
    }

    fn store_in(&self, home: &Path) -> ClockResult<Store> {
        let base = protected_home(home)?.join(".oneiron");
        let root = base.join("clock");
        let state = root.join(&self.vault).join(self.place.world.to_hex());
        for dir in self.folders() {
            let canon = dir.canonicalize()?;
            if !disjoint(&state, &canon) {
                return Err(Unavailable);
            }
        }
        if self.native.is_some() {
            native::check_store_disjoint(self, &root, &state)?;
        }
        self.installed()?;
        if !base.try_exists()? {
            record::create_dir(&base)?;
        }
        let meta = base.symlink_metadata()?;
        if !meta.is_dir() || meta.uid() != current_euid() || meta.mode() & 0o022 != 0 {
            return Err(Unavailable);
        }
        record::create_dir(&root)?;
        self.open_lane(&root)
    }

    /// The key of this profile's execution lane (F18): `(vault, lead, room or the inbox)`, narrowed by the profile's
    /// anchor and slot when it is one fork of several in the same room.
    pub fn lane_key(&self) -> ClockLaneKey {
        let (default_anchor, lane) = if self.inbox {
            (ClockAnchorKind::Inbox, "dispatch.inbox")
        } else {
            (ClockAnchorKind::Room, self.room.as_str())
        };
        ClockLaneKey::room(&self.vault, &self.lead, lane)
            .fork(self.anchor.unwrap_or(default_anchor), self.slot.as_deref())
    }

    fn open_lane(&self, root: &Path) -> ClockResult<Store> {
        record::create_dir(&root.join(&self.vault))?;
        let world = self.place.world.to_hex();
        Store::open_lane_key(root, &world, &self.lane_key()).map_err(|e| {
            if e.kind() == io::ErrorKind::WouldBlock {
                Busy
            } else {
                Unavailable
            }
        })
    }

    fn made(&self, key: &Path, person: &str, role: &str) -> ClockResult<String> {
        let key = canon_profile(key)?;
        let signer = OwnKey::open(&key).map_err(|_| InvalidProfile)?;
        if key.with_added_extension("removed").exists() {
            return Err(InvalidProfile);
        }
        let text =
            fs::read_to_string(key.with_added_extension("made")).map_err(|_| InvalidProfile)?;
        let field = |name: &str| {
            text.lines()
                .rev()
                .filter_map(|line| line.split_once('='))
                .find_map(|(k, v)| (k == name).then_some(v))
        };
        let company = field("company")
            .filter(|c| !c.is_empty())
            .ok_or(InvalidProfile)?;
        let expected = format!("{role}-{company}");
        valid(key.file_name() == Some(expected.as_ref()))?;
        let bound = self.lane_of.as_ref().map_or(&self.room, |set| &set.room);
        valid(field("room") == Some(bound) && field("person") == Some(person))?;
        let bound_place = self.lane_of.as_ref().map_or(self.place, |set| set.place);
        valid(place(field("place").ok_or(InvalidProfile)?)? == bound_place)?;
        if role == "carrier" {
            valid(json(field("key").ok_or(InvalidProfile)?)? == json!(signer.public()))?;
        } else {
            if role == "lead" && self.harness_hold == HarnessHold::House {
                valid(field("harness_hold") == Some("house"))?;
            }
            match (field("table"), self.table.as_deref()) {
                (None, None) => {}
                (Some(a), Some(b)) => valid(place(a)? == place(b)?)?,
                _ => return Err(InvalidProfile),
            }
            if let Some(dir) = field("new_seat") {
                let new = self.lane_of.as_ref().map_or(&self.new, |set| &set.new);
                valid(canon_profile(Path::new(dir))? == canon_profile(new)?)?;
            }
        }
        Ok(company.to_owned())
    }

    fn installed(&self) -> ClockResult<()> {
        let lead_signer = OwnKey::open(&self.lead_key).map_err(|_| InvalidProfile)?;
        if self.inbox {
            let key = canon_profile(&self.lead_key)?;
            valid(!key.with_added_extension("removed").try_exists()?)?;
            if key.with_added_extension("made").try_exists()?
                || self.harness_hold == HarnessHold::House
            {
                self.made(&self.lead_key, &self.lead, "lead")?;
            }
        } else {
            let carrier_signer = open_key(&self.carrier_key)?;
            valid(lead_signer.public() != carrier_signer.public())?;
            let lead = self.made(&self.lead_key, &self.lead, "lead")?;
            let carrier = self.made(&self.carrier_key, &self.carrier, "carrier")?;
            valid(lead == carrier)?;
        }
        if self.native.is_some() {
            return native::installed(self);
        }
        turn::preflight(&self.program, &self.harness, &self.resume).map_err(|_| InvalidProfile)?;
        if self.uses_box() {
            return boxed_turn::installed(self);
        }
        let program = canon_profile(&self.program)?;
        let lead_key = canon_profile(&self.lead_key)?;
        let seats = canon_profile(&self.seats)?;
        let mcp_path = self.new.join(".mcp.json");
        turn::installed(
            &mcp_path,
            &program,
            &lead_key,
            &seats,
            self.place,
            &self.room,
            self.table.as_deref(),
            self.harness_protocol,
        )
        .map_err(|_| InvalidProfile)
    }

    fn prove_lead(&self) -> ClockResult<bool> {
        if self.native.is_some() || self.inbox {
            return Ok(native::shown(self, false)?.lead);
        }
        self.check_door()?;
        let name = fresh_name();
        let reply = self.call(&self.lead_key, ROOM, self.room_args(), &name)?;
        self.reads_room(&name, &reply)
    }

    fn check_door(&self) -> ClockResult<()> {
        let probe = ask(&self.seats, "call", &json!({}))?;
        valid(probe["error"]["data"]["word"] == "host.door_not_the_owners_side")?;
        let status = ask(&self.seats, "status", &json!({}))?;
        valid(status["result"]["vault"] == self.vault)
    }

    fn room_args(&self) -> Value {
        json!({"room":self.room,"after":null,"rows":1})
    }

    /// Whether the answer to the lead's call `name` shows it the room.
    fn reads_room(&self, name: &str, reply: &Value) -> ClockResult<bool> {
        self.reads_as_lead(ROOM, name, reply)
    }

    fn reads_as_lead(&self, verb: &str, name: &str, reply: &Value) -> ClockResult<bool> {
        if reply["result"]["answer"] != "done" {
            check_refusal_actor(reply, &self.lead)?;
            return Ok(false);
        }
        let r = &reply["result"]["receipt"];
        let call = CallId::of(&[name.as_bytes()]);
        valid(
            r["actor"] == json!({"kind":"Person","id":self.lead})
                && r["verb"] == verb
                && r["place"] == json!(self.place)
                && r["call"] == call.id().to_hex(),
        )?;
        Ok(true)
    }

    fn call(&self, key: &Path, verb: &str, args: Value, name: &str) -> ClockResult<Value> {
        self.call_at(key, &json!(self.place), verb, args, name)
    }

    /// As [`Profile::call`], at another place than the profile's.
    fn call_at(
        &self,
        key: &Path,
        place: &Value,
        verb: &str,
        args: Value,
        name: &str,
    ) -> ClockResult<Value> {
        let params = json!({"place":place,"verb":verb,"args":args,"call":name});
        let key = open_key(key)?;
        let (reply, _) = call_as(&self.seats, &key, &params.to_string())?;
        Ok(reply)
    }
}

#[derive(Deserialize)]
struct Control {
    gap_s: u64,
    per_hour: u64,
    deadline_s: u64,
    stop_revision: String,
    due_token: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
struct WakeTurn {
    turn: String,
    #[serde(default)]
    thread: Option<String>,
    #[serde(default)]
    message: Option<String>,
}

/// A trunk reply has neither a thread nor an answered message.
#[derive(Debug, PartialEq, Eq)]
struct ThreadReply {
    thread: String,
    answers: Option<String>,
}

#[derive(Deserialize)]
struct Wake {
    line: String,
    taken: bool,
    takes: u64,
    #[serde(rename = "rows")]
    _rows: u64,
    clock: Option<Box<Control>>,
    #[serde(default)]
    entry: Option<String>,
    /// Under a gate: the turns it kept from waking the lead (`lanes::consider`).
    #[serde(default)]
    pings: Vec<lanes::Ping>,
    #[serde(default)]
    turns: Vec<WakeTurn>,
    #[serde(default)]
    stop_turn: Option<String>,
}

impl Wake {
    fn target(&self, reply_in_thread: bool) -> Option<ThreadReply> {
        let last = self.turns.last()?;
        let thread = last
            .thread
            .as_ref()
            .or(reply_in_thread.then_some(&last.turn))?;
        Some(ThreadReply {
            thread: thread.clone(),
            answers: last.message.clone(),
        })
    }

    fn live(&self) -> Option<&Control> {
        let c = self.clock.as_deref()?;
        if c.gap_s == 0 || c.per_hour == 0 || c.deadline_s == 0 || c.stop_revision.trim().is_empty()
        {
            return None;
        }
        c.gap_s.checked_mul(1000)?;
        c.deadline_s.checked_mul(1000)?;
        if !self.taken && self.due().is_some() {
            return (!c.due_token.as_ref()?.trim().is_empty()).then_some(c);
        }
        if self.taken && self.taken_reason().is_some() {
            return c
                .due_token
                .as_deref()
                .is_none_or(|t| !t.trim().is_empty())
                .then_some(c);
        }
        let quiet = !self.taken
            && (self.line == "nothing due"
                || self
                    .line
                    .strip_prefix("on a turn in the room: ")
                    .is_some_and(|reason| !reason.trim().is_empty())
                || self
                    .line
                    .strip_prefix("not before ")
                    .and_then(|rest| rest.split_once(": "))
                    .is_some_and(|(s, reason)| {
                        !s.is_empty()
                            && s.bytes().all(|b| b.is_ascii_digit())
                            && s.parse::<u64>().is_ok()
                            && !reason.trim().is_empty()
                    }));
        (quiet && c.due_token.is_none()).then_some(c)
    }

    fn due(&self) -> Option<&str> {
        self.line
            .strip_prefix("due now: ")
            .filter(|s| !s.trim().is_empty())
    }

    fn taken_reason(&self) -> Option<&str> {
        self.line
            .strip_prefix("taken: ")
            .filter(|s| !s.trim().is_empty())
    }

    fn request(&self, p: &Profile, busy: bool) -> Option<Request> {
        let c = self.live()?;
        let reason = match self.due() {
            Some(reason) => reason,
            None if !busy && self.stop_turn.is_some() => "owner stop",
            None => return None,
        };
        let session = fresh_name();
        let call = format!(
            "clock-take/{}/{}/{session}",
            p.vault,
            p.place.world.to_hex()
        );
        Some(Request {
            session,
            call,
            lead: p.lead.clone(),
            carrier: p.carrier.clone(),
            due_token: c.due_token.as_ref().or(self.stop_turn.as_ref())?.clone(),
            reason: reason.to_owned(),
            prior_takes: self.takes,
            gap_s: c.gap_s,
            per_hour: c.per_hour,
            busy,
            epoch: 0,
        })
    }
}

/// A real wake that arrived between reading a bare stop and taking it.
/// Keep it through gap, cap or a boxed retry; it must not be taken twice.
struct PendingTake {
    req: Request,
    wake: Wake,
    receipt: String,
    sampled: Option<definition::Sampled>,
}

enum Reply {
    Done(Wake, String),
    Refused,
    Uncertain,
}

impl Profile {
    fn wake_args(&self, expect_entry: Option<&str>) -> Value {
        let mut args = json!({"room":self.room,"lead":self.lead,"page":64});
        if let Some(entry) = expect_entry {
            args["expect_entry"] = json!(entry);
        }
        if let Some(filter) = lanes::filter(self) {
            args["filter"] = filter;
        }
        args
    }

    fn wake(&self, verb: &str, name: &str, expect_entry: Option<&str>) -> ClockResult<Reply> {
        let args = self.wake_args(expect_entry);
        let reply = self.call(&self.carrier_key, verb, args, name)?;
        self.wake_reply(verb, name, &reply)
    }

    fn wake_reply(&self, verb: &str, name: &str, reply: &Value) -> ClockResult<Reply> {
        let result = &reply["result"];
        if reply.get("error").is_some() && reply.get("result").is_some() {
            return Ok(Reply::Uncertain);
        }
        if reply["error"]["data"]["word"].is_string() {
            check_refusal_actor(reply, &self.carrier)?;
            return Ok(Reply::Refused);
        }
        if result["answer"] != "done" {
            return Ok(Reply::Uncertain);
        }
        let r = &result["receipt"];
        valid(r["actor"] == json!({"kind":"Person","id":self.carrier}))?;
        let call = CallId::of(&[name.as_bytes()]);
        if r["call"] != call.id().to_hex() || r["verb"] != verb || r["place"] != json!(self.place) {
            return Ok(Reply::Uncertain);
        }
        let receipt = r["id"].as_str().filter(|s| id(s)).ok_or(Unavailable)?;
        let wake = serde_json::from_value(result["output"].clone()).map_err(|_| Unavailable)?;
        Ok(Reply::Done(wake, receipt.to_owned()))
    }

    fn read(&self, prove: bool) -> ClockResult<Option<Wake>> {
        self.installed()?;
        if self.inbox || (prove && self.native.is_some()) {
            let shown = native::shown(self, true)?;
            return Ok(shown.wake.filter(|_| shown.lead));
        }
        if prove && !self.prove_lead()? {
            return Ok(None);
        }
        match self.wake(READ, &fresh_name(), None)? {
            Reply::Done(w, _) if !w.taken => Ok(Some(w)),
            _ => Ok(None),
        }
    }

    // The reads before a take and after a turn. One that is slower than `timeout` costs
    // nothing: the next tick asks again. A late reply has no consumer and cannot grant
    // anything. While a turn runs `Watch` hears of its wake, and slowness is no stop there.
    fn fresh_within(&self, prove: bool, timeout: Duration) -> ClockResult<Option<Wake>> {
        let p = self.clone();
        let (tx, rx) = mpsc::channel();
        thread::Builder::new().spawn(move || {
            let _ = tx.send(p.read(prove));
        })?;
        match rx.recv_timeout(timeout) {
            Ok(Err(InvalidProfile)) => Err(InvalidProfile),
            Ok(Ok(w)) => Ok(w),
            _ => Ok(None),
        }
    }

    fn fresh(&self, prove: bool) -> ClockResult<Option<Wake>> {
        self.fresh_within(prove, SECOND)
    }

    fn prove_lead_within(&self, timeout: Duration) -> ClockResult<bool> {
        let proven = self.lead_within(timeout, Profile::prove_lead)?;
        Ok(proven == Some(true))
    }

    // `None`: the door gave no answer, or a late one.
    fn lead_within<T: Send + 'static>(
        &self,
        timeout: Duration,
        check: fn(&Profile) -> ClockResult<T>,
    ) -> ClockResult<Option<T>> {
        let p = self.clone();
        let (tx, rx) = mpsc::channel();
        thread::Builder::new().spawn(move || {
            let _ = tx.send(check(&p));
        })?;
        match rx.recv_timeout(timeout) {
            Ok(Err(InvalidProfile)) => Err(InvalidProfile),
            Ok(Ok(said)) => Ok(Some(said)),
            _ => Ok(None),
        }
    }

    fn continuing(&self, c: &Control) -> Option<Wake> {
        // Only a carrier can sweep the company's handoffs after a boxed turn.
        if self.inbox {
            return None;
        }
        let w = self.fresh(self.native.is_some()).ok()??;
        (w.live()?.stop_revision == c.stop_revision && !stopping()).then_some(w)
    }
}

#[cfg(target_os = "linux")]
fn time() -> io::Result<Time> {
    unsafe extern "C" {
        fn clock_gettime(clock: i32, t: *mut [i64; 2]) -> i32;
    }
    let mut boot = [0; 2];
    // SAFETY: Linux x86_64/aarch64 timespec is two longs; CLOCK_MONOTONIC is 1.
    if unsafe { clock_gettime(1, &mut boot) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let wall = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(io::Error::other)?;
    Ok(Time {
        elapsed_ms: (boot[0] * 1000 + boot[1] / 1_000_000) as u64,
        wall_ms: wall.as_millis() as u64,
        boot_id: fs::read_to_string("/proc/sys/kernel/random/boot_id")?
            .trim()
            .into(),
    })
}

#[cfg(any(target_os = "macos", test))]
fn parse_macos_boot_id(
    uuid_bytes: Option<&[u8]>,
    boottime: Option<(i64, i32)>,
) -> io::Result<String> {
    if let Some(uuid) = uuid_bytes.and_then(|bytes| std::str::from_utf8(bytes).ok()) {
        let uuid = uuid.trim_matches(|c: char| c == '\0' || c.is_whitespace());
        if !uuid.is_empty() && !uuid.contains('\0') {
            return Ok(uuid.to_owned());
        }
    }
    match boottime {
        Some((sec, usec)) if sec > 0 && (0..1_000_000).contains(&usec) => {
            Ok(format!("{sec}.{usec}"))
        }
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "missing boot id",
        )),
    }
}

#[cfg(target_os = "macos")]
fn macos_boot_id() -> io::Result<String> {
    let mut uuid = [0u8; 37]; // UUID and terminating NUL
    let mut len = uuid.len();
    // SAFETY: the name is terminated and len gives the size of the writable buffer.
    let rc = unsafe {
        libc::sysctlbyname(
            c"kern.bootsessionuuid".as_ptr(),
            uuid.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc == 0
        && let Ok(id) = parse_macos_boot_id(uuid.get(..len), None)
    {
        return Ok(id);
    }

    let mut boot = libc::timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    let mut len = size_of::<libc::timeval>();
    // SAFETY: kern.boottime writes a timeval; no new value is supplied.
    let rc = unsafe {
        libc::sysctlbyname(
            c"kern.boottime".as_ptr(),
            (&raw mut boot).cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    let boottime = (len == size_of::<libc::timeval>()).then_some((boot.tv_sec, boot.tv_usec));
    parse_macos_boot_id(None, boottime)
}

#[cfg(target_os = "macos")]
fn time() -> io::Result<Time> {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: ts is writable for the duration of the clock read.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let wall = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(io::Error::other)?;
    Ok(Time {
        elapsed_ms: (ts.tv_sec * 1000 + ts.tv_nsec / 1_000_000) as u64,
        wall_ms: wall.as_millis() as u64,
        boot_id: macos_boot_id()?,
    })
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn time() -> io::Result<Time> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "clock requires Linux or macOS",
    ))
}

impl Profile {
    fn serve(&self, profile_arg: &Path) -> ClockResult<()> {
        self.serve_with(profile_arg, None)
    }

    fn serve_with(
        &self,
        profile_arg: &Path,
        mut host: Option<&mut native::NativeHost<'_>>,
    ) -> ClockResult<()> {
        if self.native.is_some() {
            self.installed()?;
            if let Err(InvalidProfile) = self.prove_lead_within(3 * SECOND) {
                return Err(InvalidProfile);
            }
        }
        let mut store = self.store()?;
        if self.inbox {
            return inbox::serve(self, profile_arg, &mut store, host);
        }
        store.recover(None)?;
        if let Some(host) = host.as_deref_mut() {
            valid(host.proves(native::Stage::Arming, self, None)?)?;
        }
        boxed_turn::tidy_last(self, &store);
        let mut arming = true;
        let mut pending = None;
        while !stopping() {
            let tick = Instant::now();
            // Reject mismatches at arming. After that, loss of the provisioned
            // seat is a stop, not a successful exit or a reason to switch seats.
            if arming {
                self.installed()?;
            }
            let budget = if arming { 3 * SECOND } else { SECOND };
            let read = match self.fresh_within(arming, budget) {
                Err(InvalidProfile) if !arming => None,
                result => result?,
            };
            if let Some(read) = read
                && store.recover(Some(read.takes))?
            {
                arming = false;
                // A gated lane's pings go to the lead's decision model once each; what it wakes on is due next tick.
                if read.due().is_none() && read.stop_turn.is_none() {
                    lanes::consider(self, &read.pings);
                }
                if !stopping() {
                    handoff::sweep(self, &store, &read)?;
                    let before = store.events().len();
                    self.tick_with(
                        profile_arg,
                        &mut store,
                        read,
                        host.as_deref_mut(),
                        &mut pending,
                    )?;
                    // Read again immediately after a stop, even on a short turn.
                    if store.events()[before..]
                        .last()
                        .is_some_and(|end| end["outcome"] == "stopped")
                    {
                        continue;
                    }
                }
            }
            // A long turn never accumulates a debt of missed ticks.
            while !stopping() && tick.elapsed() < IDLE {
                thread::sleep(
                    IDLE.saturating_sub(tick.elapsed())
                        .min(Duration::from_millis(50)),
                );
            }
        }
        Ok(())
    }

    #[cfg_attr(not(test), allow(dead_code))]
    fn tick(&self, profile_arg: &Path, store: &mut Store, read: Wake) -> ClockResult<()> {
        self.tick_with(profile_arg, store, read, None, &mut None)
    }

    fn tick_with(
        &self,
        profile_arg: &Path,
        store: &mut Store,
        read: Wake,
        mut host: Option<&mut native::NativeHost<'_>>,
        pending: &mut Option<PendingTake>,
    ) -> ClockResult<()> {
        if self.native.is_none() {
            if pending.is_none() && read.stop_turn.is_some() && read.due().is_none() {
                *pending = self.take_stop(store, &read)?;
            }
            // An input held for capacity comes before any new work.
            if let Some(held) = store.held(&self.lead)? {
                return self.retry(profile_arg, store, &read, &held);
            }
            if let Some(taken) = pending.as_mut() {
                let Some(c) = read.live() else { return Ok(()) };
                taken.req.gap_s = c.gap_s;
                taken.req.per_hour = c.per_hour;
                let sample = Some((c.stop_revision.as_str(), c.deadline_s));
                if store.admit_with(&taken.req, time()?, sample)? == Decision::Admit {
                    let win = pending.take().ok_or(Unavailable)?;
                    self.winner_with(
                        profile_arg,
                        store,
                        &win.req,
                        c,
                        win.wake,
                        win.receipt,
                        win.sampled,
                        None,
                    )?;
                }
                return Ok(());
            }
        }
        let Some(original) = read.live().filter(|_| read.due().is_some()) else {
            return Ok(());
        };
        // The home side's proof takes several reads: before the fresh read below, whose second it must not use up.
        let due = native::Due::of(self, read.entry.clone(), original.deadline_s);
        if let Some(host) = host.as_deref_mut()
            && !host.proves(native::Stage::BeforeTake, self, due)?
        {
            return Ok(());
        }
        // Sample limits from C's fresh read before take; prove L only when
        // admission would proceed (never polling L while refused by gap or cap).
        let fresh = match self.fresh_within(false, 2 * SECOND) {
            Ok(Some(w)) => w,
            Ok(None) | Err(InvalidProfile) => return Ok(()),
            Err(e) => return Err(e),
        };
        let after_read = Instant::now();
        let Some(c) = fresh
            .live()
            .filter(|c| c.stop_revision == original.stop_revision)
        else {
            return Ok(());
        };
        if original.due_token != c.due_token
            || read.takes != fresh.takes
            || read.entry != fresh.entry
            || stopping()
        {
            return Ok(());
        }
        let Some(req) = fresh.request(self, false) else {
            return Ok(());
        };
        let now = time()?;
        let sample = Some((c.stop_revision.as_str(), c.deadline_s));
        if !store.would_admit(&req, &now)? {
            store.admit_with(&req, now, sample)?;
            return Ok(());
        }
        match self.lead_within(SECOND, Profile::lead_ready) {
            Ok(Some(_)) => {}
            Ok(None) | Err(InvalidProfile) => return Ok(()),
            Err(e) => return Err(e),
        }
        if stopping() || after_read.elapsed() >= SECOND || self.installed().is_err() {
            return Ok(());
        }
        if store.admit_with(&req, time()?, sample)? == Decision::Admit {
            self.take_with(
                profile_arg,
                store,
                &req,
                c,
                fresh.entry.as_deref(),
                after_read,
                host,
            )?;
        }
        Ok(())
    }

    fn ask_take(
        &self,
        call: &str,
        expected_entry: Option<&str>,
    ) -> ClockResult<(Reply, Option<definition::Sampled>)> {
        match &self.definition {
            Some(own) => self.take_with_definition(own, call, expected_entry),
            None => self
                .wake(TAKE, call, expected_entry)
                .map(|reply| (reply, None)),
        }
    }

    fn take_stop(&self, store: &mut Store, read: &Wake) -> ClockResult<Option<PendingTake>> {
        let Some(mut req) = read.request(self, false) else {
            return Ok(None);
        };
        match self.ask_take(&req.call, read.entry.as_deref()) {
            Ok((Reply::Refused, _)) => Ok(None),
            Ok((Reply::Done(wake, _), _))
                if !wake.taken
                    || (wake.taken_reason() == Some("owner stop") && wake.turns.is_empty()) =>
            {
                Ok(None)
            }
            Ok((Reply::Done(wake, receipt), sampled))
                if wake.taken
                    && req.prior_takes.checked_add(1) == Some(wake.takes)
                    && (read.entry.is_none() || wake.entry == read.entry) =>
            {
                // The take also spent a question. Submit that exact batch, not a new read.
                let Some(reason) = wake.taken_reason().map(str::to_owned) else {
                    store.recover(None)?;
                    return Ok(None);
                };
                req.reason = reason;
                if let Some(token) = wake.live().and_then(|c| c.due_token.as_ref()) {
                    req.due_token.clone_from(token);
                }
                Ok(Some(PendingTake {
                    req,
                    wake,
                    receipt,
                    sampled,
                }))
            }
            _ => {
                store.recover(None)?;
                Ok(None)
            }
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    fn take(
        &self,
        profile_arg: &Path,
        store: &mut Store,
        req: &Request,
        c: &Control,
        expected_entry: Option<&str>,
        before: Instant,
    ) -> ClockResult<()> {
        self.take_with(profile_arg, store, req, c, expected_entry, before, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn take_with(
        &self,
        profile_arg: &Path,
        store: &mut Store,
        req: &Request,
        c: &Control,
        expected_entry: Option<&str>,
        before: Instant,
        host: Option<&mut native::NativeHost<'_>>,
    ) -> ClockResult<()> {
        let lost = |s: &mut Store| {
            s.close(&req.session, "no-take", None, None, None)
                .map_err(Into::into)
        };
        // An fsync that outlives the read's authority cannot release a take.
        if stopping() || before.elapsed() >= SECOND || self.installed().is_err() {
            return lost(store);
        }
        match self.ask_take(&req.call, expected_entry) {
            Ok((Reply::Refused, _)) => lost(store),
            Ok((Reply::Done(w, _), _)) if !w.taken && w.takes >= req.prior_takes => lost(store),
            Ok((Reply::Done(w, receipt), sampled))
                if w.taken
                    && w.takes == req.prior_takes + 1
                    && w.entry.as_deref() == expected_entry =>
            {
                self.winner_with(profile_arg, store, req, c, w, receipt, sampled, host)
            }
            _ => store.recover(None).map(drop).map_err(Into::into),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn winner_with(
        &self,
        profile_arg: &Path,
        store: &mut Store,
        req: &Request,
        c: &Control,
        w: Wake,
        receipt: String,
        sampled: Option<definition::Sampled>,
        host: Option<&mut native::NativeHost<'_>>,
    ) -> ClockResult<()> {
        let Some(reason) = w.taken_reason().map(str::to_owned) else {
            store.recover(None)?;
            return Ok(());
        };
        // A room answer can supersede a timer between read and take. The take
        // alone says which reason actually won; the original stop still vetoes it.
        store.won(&req.session, w.takes, &receipt, &reason)?;
        // The take is spent either way. A line that took and could not read the
        // bound definition leaves no list to run from: lost authority, no default.
        if stopping()
            || self.definition.is_some() != sampled.is_some()
            || (reason == "owner stop" && w.turns.is_empty())
            || w.live()
                .is_none_or(|now| now.stop_revision != c.stop_revision)
        {
            store.close(&req.session, "stopped-before-run", None, None, None)?;
            return Ok(());
        }
        let reply = w.target(self.reply_in_thread);
        let mut resolved = definition::resolve(sampled.as_ref(), self.entries.as_deref(), w.entry);
        resolved.reply = reply;
        let carried_holds = self.carried(store)?;
        if let Some(host) = host {
            return native::run(
                self,
                store,
                req,
                c,
                &receipt,
                w.takes,
                &reason,
                &resolved,
                carried_holds,
                host,
            );
        }
        if self.native.is_some() {
            return Err(InvalidProfile);
        }
        resolved.opening_lines.extend(carried_holds);
        self.run(profile_arg, store, req, c, &reason, &resolved)
    }

    fn carried(&self, store: &Store) -> ClockResult<Vec<String>> {
        if self.inbox {
            return Ok(Vec::new());
        }
        let scope = self.validated_scope.as_ref().ok_or(InvalidProfile)?;
        let holds = scope.outstanding(store.events()).map_err(|_| Unavailable)?;
        let line = |hold: &returns::CarryHold| format!("Carrying held: cap ({})", hold.suspension);
        Ok(holds.iter().map(line).collect())
    }

    fn turn(&self, session: &str, task: &str, reply: Option<&ThreadReply>) -> turn::Turn {
        turn::Turn {
            program: self.program.clone(),
            harness: self.harness.clone(),
            new: self.new.clone(),
            seats: self.seats.clone(),
            lead_key: self.lead_key.clone(),
            place: json!(self.place).to_string(),
            room: self.room.clone(),
            thread: reply.map(|r| r.thread.clone()),
            answers: reply.and_then(|r| r.answers.clone()),
            lead: self.lead.clone(),
            resume: self.resume.clone(),
            session: session.into(),
            task: task.into(),
            table: self.table.clone(),
        }
    }

    /// A killed runner cannot tell us if hook start posted. Read the lead's own
    /// Incomplete opening, never just a local mark or the newest room turn.
    fn session_opening(&self, t: &turn::Turn) -> ClockResult<Option<Value>> {
        let mut after = Value::Null;
        for _ in 0..turn::MAX_ROOM_PAGES {
            let (verb, args) = turn::page_query(t, &after, 64);
            let name = fresh_name();
            let reply = self.call(&self.lead_key, verb, args, &name)?;
            if !self.reads_as_lead(verb, &name, &reply)? {
                return Err(Unavailable);
            }
            let page = &reply["result"]["output"];
            let turns = page["turns"].as_array().ok_or(Unavailable)?;
            if let Some(open) = turns.iter().find(|row| turn::is_open_session_turn(row, t)) {
                return Ok(Some(open.clone()));
            }
            let next = &page["next_after"];
            if next.is_null() {
                return Ok(None);
            }
            if *next == after {
                return Err(Unavailable);
            }
            after = next.clone();
        }
        Err(Unavailable)
    }

    fn close_stopped(
        &self,
        session: &str,
        reason: &str,
        resolved: &ResolvedEntry,
    ) -> ClockResult<()> {
        let mut t = self.turn(session, reason, resolved.reply.as_ref());
        self.route(&mut t)?;
        let mut at = self.clone();
        at.place = place(&t.place)?;
        if let Some(open) = at.session_opening(&t)? {
            let id = open["turn"].as_str().ok_or(Unavailable)?;
            turn::end_stopped(
                &t,
                id,
                self.harness_protocol,
                resolved.start.model.as_deref(),
            )
            .map_err(|_| Unavailable)?;
        }
        Ok(())
    }

    fn spec(
        &self,
        profile_arg: &Path,
        session: &str,
        deadline_s: u64,
        reason: &str,
        resolved: &ResolvedEntry,
    ) -> ClockResult<guard::Spec> {
        let mut turn = self.turn(session, reason, resolved.reply.as_ref());
        // The boxed runner must first authenticate its unmodified home kit.
        // It routes the hook and relay together after that check, under the key lock.
        if !self.uses_box() {
            self.route(&mut turn)?;
        }
        let payload = RunnerInput {
            harness_protocol: self.harness_protocol,
            harness_hold: self.harness_hold,
            turn,
            launch: turn::TurnLaunch {
                model: resolved.start.model.clone(),
                opening_lines: resolved.opening_lines.clone(),
                harness_protocol: self.harness_protocol,
                harness_hold: self.harness_hold,
            },
        };
        let mut args: Vec<std::ffi::OsString> = env::args_os().skip(1).collect();
        let program = if args.len() == 3 && args[0] == "host" && args[1] == "clock" {
            env::current_exe().inspect_err(|e| {
                if self.inbox {
                    eprintln!("clock.inbox: cannot locate the clock executable: {e}");
                }
            })?
        } else {
            args = vec![
                "host".into(),
                "clock".into(),
                profile_arg.as_os_str().to_os_string(),
            ];
            self.program.clone()
        };
        Ok(guard::Spec {
            program,
            cwd: payload.turn.new.clone(),
            // Re-exec the same command; no additional command or argument can
            // ask for a single turn. Only the watcher arranges the private gate.
            args,
            env: {
                let mut vars = vec![
                    ("HOME".into(), env::var_os("HOME").ok_or(Unavailable)?),
                    (RUNNER.into(), "3".into()),
                ];
                if let Some(path) = env::var_os("ONEIRON_MACHINE_ID_PATH") {
                    vars.push(("ONEIRON_MACHINE_ID_PATH".into(), path));
                }
                if self.harness_hold == HarnessHold::House {
                    vars.push((HOUSE_RUNNER.into(), "1".into()));
                    let path = env::var_os("PATH").unwrap_or_else(|| SAFE_PATH.into());
                    vars.push(("PATH".into(), path));
                    for key in [
                        "XDG_RUNTIME_DIR",
                        "DBUS_SESSION_BUS_ADDRESS",
                        "SSH_AUTH_SOCK",
                        "USER",
                        "LOGNAME",
                    ] {
                        if let Some(val) = env::var_os(key) {
                            vars.push((key.into(), val));
                        }
                    }
                }
                vars
            },
            input: serde_json::to_vec(&payload).map_err(|_| Unavailable)?,
            deadline: Duration::from_secs(deadline_s),
        })
    }

    fn run(
        &self,
        profile_arg: &Path,
        store: &mut Store,
        req: &Request,
        c: &Control,
        reason: &str,
        resolved: &ResolvedEntry,
    ) -> ClockResult<()> {
        self.run_within(profile_arg, store, req, c, reason, resolved, LEASE)
    }

    /// `release_budget`: how old the word that the wake stands may be when the turn is released.
    #[allow(clippy::too_many_arguments)]
    fn run_within(
        &self,
        profile_arg: &Path,
        store: &mut Store,
        req: &Request,
        c: &Control,
        reason: &str,
        resolved: &ResolvedEntry,
        release_budget: Duration,
    ) -> ClockResult<()> {
        let spec = self.spec(profile_arg, &req.session, c.deadline_s, reason, resolved)?;
        let slot = store.slot()?;
        let watch = Watch {
            p: self,
            c,
            store: Mutex::new(store),
            expires: Mutex::new(None),
            cancelled: AtomicBool::new(false),
            stop_word: AtomicBool::new(false),
            prior_stop: resolved.prior_stop.as_deref(),
            epoch: AtomicU64::new(req.epoch),
        };
        // What stopped the turn, as it was first seen: by the guard, or by the wait before its harness may run.
        let ended = OnceLock::new();
        let mut released: Option<(Instant, mpsc::Sender<()>)> = None;
        let mut failure = None;
        let outcome = thread::scope(|scope| {
            let (send, recv) = mpsc::channel();
            let worker = scope.spawn(|| watch.monitor(recv));
            let mut permit = |stage| {
                if stage == Stage::Exec {
                    let (start, sooner) = released.as_ref()?;
                    if watch.stands_now(sooner, *start) {
                        return Some(*start);
                    }
                    // The wait ends with the permission or at the turn's deadline, and by nothing else: the refusal
                    // keeps which it was, so that only a stop that was heard reads as one.
                    let _ = ended.set(watch.ending().unwrap_or(native::Ended::Deadline));
                    return None;
                }
                let asked = Asked::of(self).ok()?;
                let mut stood = watch.before_release(&asked)?;
                let start = Instant::now();
                if let Err(e) = watch.start(&req.session, &resolved.start) {
                    failure = Some(e);
                    return None;
                }
                // A journal that is slow to keep the start loses no wake either: it is heard once more.
                if stood.elapsed() >= release_budget {
                    stood = watch.before_release(&asked)?;
                }
                if stood.elapsed() >= release_budget {
                    return None;
                }
                watch.renew(stood);
                let sooner = asked.sooner.clone();
                send.send(asked).ok()?;
                released = Some((start, sooner));
                Some(start)
            };
            let stop = || {
                let ending = watch.ending();
                if let Some(why) = ending {
                    let _ = ended.set(why);
                }
                ending.is_some()
            };
            let result = if self.harness_hold == HarnessHold::House {
                guard::supervise_house(spec, slot, &mut permit, &stop)
            } else {
                guard::supervise(spec, slot, &mut permit, &stop)
            };
            drop(send);
            worker.join().unwrap()?;
            result
        });
        let boxed = self.uses_box();
        let closed = if released.is_some() && watch.stop_word.load(Ordering::Acquire) {
            self.close_stopped(&req.session, reason, resolved)
        } else {
            Ok(())
        };
        if boxed {
            boxed_turn::tidy(&self.lead_key, &req.session);
        }
        if let Some(err) = failure {
            return Err(err.into());
        }
        // Where nobody kept what stopped the turn, it is what the watch says now.
        let ended = ended.get().copied().or_else(|| watch.ending());
        let store = watch.store.into_inner().unwrap();
        if released.is_none() {
            store.close(&req.session, "stopped-before-run", None, None, None)?;
            if self.inbox
                && let Err(e) = &outcome
            {
                eprintln!("clock.inbox: runner not released, batch still pending: {e}");
            }
            outcome?;
            return Ok(());
        }
        let outcome = match outcome {
            Ok(o) => o,
            Err(e) => {
                store.recover(None)?;
                return Err(e.into());
            }
        };
        // The guard and its watcher have joined. Validate the journal before
        // sending, then publish the session end only after the exit sweep.
        store.check()?;
        if boxed {
            boxed_turn::finish(self, store, c, &req.session, outcome, ended)?;
            return closed;
        }
        let swept = if self.inbox {
            Ok(())
        } else {
            handoff::after_turn(self, store, c)
        };
        finish(store, &req.session, outcome, ended)?;
        swept.and(closed)
    }
}

// The guard samples only a latch and a short-held expiry, never waiting on the
// door, a hook, or the journal. Only the release gate may write a start.
struct Watch<'a> {
    p: &'a Profile,
    c: &'a Control,
    store: Mutex<&'a mut Store>,
    /// One lease after the last moment that the wake stood. `None` before the release.
    expires: Mutex<Option<Instant>>,
    cancelled: AtomicBool,
    stop_word: AtomicBool,
    prior_stop: Option<&'a str>,
    /// The fence epoch of the claim this watch holds (F18): the native lease's epoch, promoted. A renewal under an
    /// older epoch is a stale holder's and renews nothing.
    epoch: AtomicU64,
}

struct ResolvedEntry {
    reply: Option<ThreadReply>,
    prior_stop: Option<String>,
    start: StartEntry,
    opening_lines: Vec<String>,
}

fn default_notice(requested: &str, resolved: Option<&str>) -> String {
    let req_text = if requested.is_empty() {
        "<invalid>".to_owned()
    } else {
        format!("\"{requested}\"")
    };
    let res_text = match resolved {
        Some(name) => format!("\"{name}\""),
        None => "the usual command (no entries)".to_owned(),
    };
    format!("Wake entry {req_text} is not on your list; running {res_text}.")
}

fn resolve_entry(entries: Option<&[ModelEntry]>, requested: Option<String>) -> ResolvedEntry {
    let list = entries.unwrap_or_default();
    let mut opening_lines: Vec<_> = list
        .iter()
        .map(|item| format!("Wake entry {}: {}", item.name, item.when))
        .collect();
    let matched = requested
        .as_deref()
        .filter(|name| !name.is_empty())
        .and_then(|name| list.iter().find(|item| item.name == name));
    let chosen = matched.or_else(|| list.first());
    let default_reason = requested
        .as_deref()
        .filter(|_| matched.is_none())
        .map(|name| {
            opening_lines.push(default_notice(name, chosen.map(|item| item.name.as_str())));
            if name.is_empty() {
                "invalid-entry"
            } else {
                "entry-not-listed"
            }
            .to_owned()
        });
    ResolvedEntry {
        reply: None,
        prior_stop: None,
        start: StartEntry {
            requested,
            entry: chosen.map(|item| item.name.clone()),
            model: chosen.map(|item| item.args[1].clone()),
            default_reason,
            ..StartEntry::default()
        },
        opening_lines,
    }
}

#[derive(Serialize, Deserialize)]
struct RunnerInput {
    harness_protocol: HarnessProtocol,
    #[serde(default)]
    harness_hold: HarnessHold,
    turn: turn::Turn,
    launch: turn::TurnLaunch,
}

impl Watch<'_> {
    fn start(&self, session: &str, choice: &StartEntry) -> io::Result<()> {
        let mut store = self.store.lock().unwrap();
        store.start_with(session, time()?, choice)
    }

    /// The wake stood at `stood`: a permission that lives, or was not given yet, ends one lease after that. One that
    /// ran out stays ended, whatever is heard after that.
    fn renew(&self, stood: Instant) -> bool {
        self.renew_fenced(stood, self.epoch.load(Ordering::Acquire))
    }

    /// [`Watch::renew`] by a holder at `epoch`, as the native lease renews (`native::renew_in`): a holder below the
    /// watch's epoch was fenced out by a newer claim and extends nothing; a newer epoch is adopted before it renews.
    fn renew_fenced(&self, stood: Instant, epoch: u64) -> bool {
        let mut end = self.expires.lock().unwrap();
        if self.epoch.fetch_max(epoch, Ordering::AcqRel) > epoch {
            return false;
        }
        let lives = end.is_none_or(|end| Instant::now() < end);
        if lives {
            *end = Some(stood + LEASE);
        }
        lives
    }

    fn stop(&self) -> bool {
        self.ending().is_some()
    }

    /// What stops the turn now, where anything does: a stop that was heard first, then the host's or the process's own
    /// stop, then a lease that lapsed with nothing heard. Only a stop that was heard is a cancel here.
    fn ending(&self) -> Option<native::Ended> {
        if self.cancelled.load(Ordering::Acquire) {
            return Some(native::Ended::Heard);
        }
        if stopping() {
            return Some(native::Ended::HostStopped);
        }
        let end = (*self.expires.lock().unwrap()).filter(|&end| Instant::now() >= end)?;
        // A lease runs one lease from the word that the wake stood.
        let last_word = end.checked_sub(LEASE).unwrap_or(end);
        Some(native::Ended::Silent { last_word })
    }

    /// A retry makes no take. A stop already waiting when it was admitted
    /// is not a request to interrupt that new attempt.
    fn hear(&self, asked: &Asked) -> Heard {
        let heard = asked.heard(self.c);
        if let Heard::Stands(_, w) = &heard
            && w.stop_turn.is_some()
            && w.stop_turn.as_deref() != self.prior_stop
        {
            self.stop_word.store(true, Ordering::Release);
            self.cancelled.store(true, Ordering::Release);
            return Heard::Ended;
        }
        heard
    }

    fn before_release(&self, asked: &Asked) -> Option<Instant> {
        let began = Instant::now();
        while began.elapsed() < RELEASE_WAIT && !stopping() {
            match self.hear(asked) {
                Heard::Stands(at, _) if at.elapsed() < LEASE => return Some(at),
                Heard::Ended => return None,
                Heard::Stands(..) | Heard::Nothing => {}
            }
        }
        None
    }

    /// Whether the wake still stands now that the harness of the turn begun at `start` is ready: a pause that came
    /// before it is heard first. A slow door holds the harness up and no more. The wait ends with the permission, or
    /// at the turn's deadline.
    fn stands_now(&self, sooner: &mpsc::Sender<()>, start: Instant) -> bool {
        let ready = Instant::now();
        // Nobody asks any more where the watch is over, and that ends the wait as well.
        let _ = sooner.send(());
        while !self.stop() && start.elapsed() < Duration::from_secs(self.c.deadline_s) {
            let end = *self.expires.lock().unwrap();
            if end.is_some_and(|end| end >= ready + LEASE) {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
        }
        false
    }

    /// Watches by what is asked from the release on, which `recv` hands over, until its sender is gone.
    fn monitor(&self, recv: mpsc::Receiver<Asked>) -> io::Result<()> {
        let Ok(asked) = recv.recv() else {
            return Ok(());
        };
        let mut requested = false;
        while matches!(recv.try_recv(), Err(mpsc::TryRecvError::Empty)) && !self.stop() {
            let (stood, w) = match self.hear(&asked) {
                Heard::Stands(stood, w) => (stood, w),
                Heard::Nothing => {
                    // Ask again after one 250 ms look, leaving the guard its
                    // two-second grace. Never queue more reads on a slow door.
                    if !requested {
                        let _ = asked.sooner.send(());
                        requested = true;
                    }
                    continue;
                }
                // The one end that the watch says by itself: the host's stop and a lease that ran out stand by their
                // own, and the turn's end is nobody's stop.
                Heard::Ended => {
                    self.cancelled.store(true, Ordering::Release);
                    return Ok(());
                }
            };
            requested = false;
            if !self.renew(stood) {
                break;
            }
            if let Some(mut req) = w.request(self.p, true) {
                req.epoch = self.epoch.load(Ordering::Acquire);
                let result = time().and_then(|now| self.store.lock().unwrap().admit(&req, now));
                if let Err(e) = result {
                    self.cancelled.store(true, Ordering::Release);
                    return Err(e);
                }
            }
        }
        Ok(())
    }
}

/// The end of a turn of a house, which `ended` stopped where the watch saw it stop.
fn finish(
    store: &mut Store,
    session: &str,
    o: guard::Outcome,
    ended: Option<native::Ended>,
) -> io::Result<()> {
    if o.cause == Cause::Denied && o.status.is_none() {
        return store.close(session, "stopped-before-run", None, None, None);
    }
    let report = serde_json::from_slice::<turn::Outcome>(&o.report).ok();
    let clean = o.status.is_some_and(|s| s.success()) && !o.killed;
    let (outcome, beside) = match o.cause {
        Cause::Stopped | Cause::Denied => stopped_by(ended),
        Cause::Deadline => ("deadline", None),
        Cause::Exited if clean && report.as_ref().is_some_and(turn::Outcome::succeeded) => {
            ("complete", None)
        }
        Cause::Exited => ("failed", None),
    };
    let (code, signal, turn) = match report {
        Some(t) => (t.code, t.signal, t.kept_turn),
        None => (
            o.status.and_then(|s| s.code()),
            o.status.and_then(|s| s.signal()),
            None,
        ),
    };
    store.finish_beside(
        session,
        outcome,
        code,
        signal,
        Some(o.elapsed.as_millis() as u64),
        turn.as_deref(),
        beside,
    )
}

/// The word of a house's turn that its watch stopped, and what is said beside it: a stop that was heard, or one the
/// watch did not see, is "stopped"; the host's stop, a lease that lapsed with nothing heard and the turn's deadline say
/// themselves.
fn stopped_by(ended: Option<native::Ended>) -> (&'static str, Option<(&'static str, Value)>) {
    match ended {
        Some(native::Ended::HostStopped) => ("host_stopped", None),
        Some(native::Ended::Silent { last_word }) => {
            let since = u64::try_from(last_word.elapsed().as_millis()).unwrap_or(u64::MAX);
            ("silent", Some(("since_last_word_ms", json!(since))))
        }
        Some(native::Ended::Deadline) => ("deadline", None),
        _ => ("stopped", None),
    }
}

const RUNNER: &str = "ONEIRON_CLOCK_GATE";
const HOUSE_RUNNER: &str = "ONEIRON_CLOCK_HOUSE";
const SAFE_PATH: &str = "/usr/local/bin:/usr/bin:/bin";

// PID 2 of the guard's private namespace, with no public runner arguments. The
// input pipe contains only the lead's Turn; the gate closes on every child exec.
#[cfg(target_os = "linux")]
fn runner() -> io::Result<()> {
    // The kit starts a hook before request_exec. Keep the gate and any other
    // inherited descriptors out of that first hook as well as the harness.
    unsafe extern "C" {
        fn close_range(low: u32, high: u32, flags: i32) -> i32;
    }
    const CLOSE_RANGE_CLOEXEC: i32 = 4;
    // SAFETY: scalar arguments, only setting close-on-exec in the private runner.
    if unsafe { close_range(3, u32::MAX, CLOSE_RANGE_CLOEXEC) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let input: RunnerInput = serde_json::from_reader(io::stdin())?;
    let mut allow = || guard::request_exec().unwrap_or(false);
    let (turn, launch) = (&input.turn, &input.launch);
    let boxed = input.harness_protocol == HarnessProtocol::Antigravity
        && input.harness_hold == HarnessHold::Boxed;
    let outcome = if boxed {
        json!(boxed_turn::run(turn, launch, &mut allow))
    } else {
        json!(turn::run_turn_with(turn, launch, &mut allow))
    };
    serde_json::to_writer(io::stdout(), &outcome)?;
    Ok(())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn runner() -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "clock runner requires Linux",
    ))
}

fn stopping() -> bool {
    STOP.load(Ordering::Acquire) || native::host_stopping()
}
#[cfg(any(target_os = "linux", target_os = "macos"))]
extern "C" fn stop(_: i32) {
    STOP.store(true, Ordering::Release);
}

#[cfg(target_os = "linux")]
fn is_socket_fd(fd: i32) -> bool {
    unsafe extern "C" {
        fn getsockopt(fd: i32, level: i32, optname: i32, optval: *mut i32, optlen: *mut u32)
        -> i32;
    }
    const SOL_SOCKET: i32 = 1;
    const SO_TYPE: i32 = 3;
    const SOCK_STREAM: i32 = 1;
    let mut kind = 0i32;
    let mut len = std::mem::size_of::<i32>() as u32;
    // SAFETY: valid pointers for querying the descriptor type of fd.
    unsafe { getsockopt(fd, SOL_SOCKET, SO_TYPE, &mut kind, &mut len) == 0 && kind == SOCK_STREAM }
}

#[cfg(target_os = "linux")]
fn is_private_gate_fd(fd: i32) -> bool {
    let mut domain = 0i32;
    let mut domain_len = std::mem::size_of::<i32>() as libc::socklen_t;
    let mut kind = 0i32;
    let mut kind_len = std::mem::size_of::<i32>() as libc::socklen_t;
    let mut cred = libc::ucred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut cred_len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: valid pointers and lengths for querying socket domain, type, and peer credentials.
    unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            libc::SO_DOMAIN,
            (&raw mut domain).cast(),
            &mut domain_len,
        ) == 0
            && domain == libc::AF_UNIX
            && libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_TYPE,
                (&raw mut kind).cast(),
                &mut kind_len,
            ) == 0
            && kind == libc::SOCK_STREAM
            && libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&raw mut cred).cast(),
                &mut cred_len,
            ) == 0
            && cred.uid == current_euid()
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn listen_for_stop() -> ClockResult<()> {
    STOP.store(false, Ordering::Release);
    for sig in [libc::SIGINT, libc::SIGTERM] {
        // SAFETY: the static C handler performs only a lock-free store.
        if unsafe { libc::signal(sig, stop as *const () as libc::sighandler_t) } == libc::SIG_ERR {
            return Err(Unavailable);
        }
    }
    Ok(())
}

// A house turn needs the Linux runner. Check before serving opens the wake store.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn check_clock_profile(os: &str, native: bool) -> ClockResult<()> {
    match (os, native) {
        ("linux", _) | ("macos", true) => Ok(()),
        _ => Err(Unavailable),
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn foreground(path: &Path) -> ClockResult<()> {
    #[cfg(target_os = "linux")]
    if env::var_os(RUNNER).as_deref() == Some("3".as_ref()) {
        let boxed_runner = std::process::id() == 2 && is_socket_fd(3);
        let house_runner =
            env::var_os(HOUSE_RUNNER).as_deref() == Some("1".as_ref()) && is_private_gate_fd(3);
        if boxed_runner || house_runner {
            return Ok(runner()?);
        }
    }
    listen_for_stop()?;
    let profile = read_profile(path)?;
    check_clock_profile(env::consts::OS, profile.native.is_some())?;
    valid(profile.native.is_none())?;
    if profile.rooms.is_some() {
        profile.installed()?;
        return lanes::serve_rooms(&profile);
    }
    profile.serve(path)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn default_profiles_dir() -> ClockResult<PathBuf> {
    let home = PathBuf::from(env::var_os("HOME").ok_or(Unavailable)?);
    let home = protected_home(&home)?;
    Ok(home.join(".oneiron").join("clock-profiles"))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn foreground_all(dir: Option<&Path>) -> ClockResult<()> {
    listen_for_stop()?;
    let dir = match dir {
        Some(path) => path.to_path_buf(),
        None => default_profiles_dir()?,
    };
    supervisor::serve_all(&dir)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn foreground_all(_dir: Option<&Path>) -> ClockResult<()> {
    Err(Unavailable)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn foreground(_path: &Path) -> ClockResult<()> {
    let _ = runner;
    Err(Unavailable)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn foreground_native(path: &Path, mut host: native::NativeHost<'_>) -> ClockResult<()> {
    listen_for_stop()?;
    let _stop_guard = native::HostStopGuard::push(host.stop.clone());
    let profile = read_profile(path)?;
    check_clock_profile(env::consts::OS, profile.native.is_some())?;
    valid(profile.native.is_some() && profile.entries.as_deref().is_some_and(|e| !e.is_empty()))?;
    profile.serve_with(path, Some(&mut host))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn foreground_native(_path: &Path, _host: native::NativeHost<'_>) -> ClockResult<()> {
    Err(Unavailable)
}

pub fn main(args: &[&str]) -> ExitCode {
    let result = match args {
        ["--all"] => foreground_all(None),
        ["--all", dir] if !dir.starts_with('-') => foreground_all(Some(Path::new(dir))),
        [path] if !path.starts_with('-') => foreground(Path::new(path)),
        _ => {
            eprintln!("usage: oneiron host clock PROFILE | oneiron host clock --all [DIR]");
            return ExitCode::from(2);
        }
    };
    let (code, word) = match result {
        Ok(()) => return ExitCode::SUCCESS,
        Err(InvalidProfile) => (2, "clock.invalid_profile"),
        Err(Busy) => (1, "clock.busy"),
        Err(Unavailable) => (1, "clock.unavailable"),
    };
    eprintln!("{word}");
    ExitCode::from(code)
}

pub fn main_with_native(args: &[&str], host: Option<native::NativeHost<'_>>) -> ExitCode {
    let (code, word) = match args {
        [path] if !path.starts_with('-') => match host {
            Some(host) => match foreground_native(Path::new(path), host) {
                Ok(()) => return ExitCode::SUCCESS,
                Err(InvalidProfile) => (2, "clock.invalid_profile"),
                Err(Busy) => (1, "clock.busy"),
                Err(Unavailable) => (1, "clock.unavailable"),
            },
            None => (2, "clock.invalid_profile"),
        },
        _ => (2, "usage: oneiron host clock PROFILE"),
    };
    eprintln!("{word}");
    ExitCode::from(code)
}

#[cfg(test)]
#[test]
fn macos_house_clock_profile_refused_before_taking_wake() {
    assert_eq!(check_clock_profile("macos", false), Err(Unavailable));
    assert_eq!(check_clock_profile("macos", true), Ok(()));
}

#[cfg(test)]
#[test]
fn clock_macos_boot_id_helper_prefers_session_uuid_and_falls_back_to_boottime() {
    let boot = Some((1_700_000_000, 42));
    let uuid = b" 7f680050-c218-4fd3-9808-21a4db1060ac\n\0";
    assert_eq!(
        parse_macos_boot_id(Some(uuid), boot).unwrap(),
        "7f680050-c218-4fd3-9808-21a4db1060ac"
    );
    for missing in [
        None,
        Some(&b""[..]),
        Some(&b" \0\n"[..]),
        Some(&b"\xff"[..]),
    ] {
        assert_eq!(parse_macos_boot_id(missing, boot).unwrap(), "1700000000.42");
        assert!(parse_macos_boot_id(missing, None).is_err());
    }
    assert!(parse_macos_boot_id(None, Some((0, 0))).is_err());
}

#[cfg(test)]
mod entry_tests {
    use super::*;

    #[test]
    fn read_profile_validates_entries_strictly() {
        let seat = hold_defect_tests::Seat::new("nothing due");
        let base = fs::read_to_string(&seat.profile_path).unwrap();
        let raw = base.strip_suffix('}').unwrap();
        let read = |entries: &str| seat.read(format_args!(r#"{raw},"entries":{entries}}}"#));
        assert_eq!(seat.profile.entries, None);
        let entry = |name: &str, when: &str, args: &[&str]| json!({"name": name, "when": when, "args": args});
        let run = entry("run", "go", &["--model", "m"]);
        let good = json!([
            run,
            entry("Plan_2.0-fast", "decide carefully", &["--model", "amber"])
        ]);
        assert_eq!(read(&good.to_string()).unwrap().entries.unwrap().len(), 2);
        let mut more = run.clone();
        more["extra"] = json!(1);
        let twice = r#"{"name":"run","name":"plan","when":"go","args":["--model","m"]}"#;

        for entries in [
            "null".to_owned(),
            "[]".into(),
            json!([more]).to_string(),
            json!([run, run]).to_string(),
            format!("[{twice}]"),
        ] {
            assert_eq!(read(&entries), Err(InvalidProfile), "{entries}");
        }
        let names = ["", "-run", ".run", "_run", "run fast", "run:1"]
            .map(|name| entry(name, "go", &["--model", "m"]));
        let whens =
            ["", "   ", "a\nb", "a\rb", "a\tb"].map(|when| entry("run", when, &["--model", "m"]));
        let models =
            ["", "   ", "-bad", "a b", "a\nb"].map(|model| entry("run", "go", &["--model", model]));
        let args = [&["--model"][..], &["--model", "m", "--extra"], &["-m", "m"]]
            .map(|args| entry("run", "go", args));

        for entry in names.into_iter().chain(whens).chain(models).chain(args) {
            assert_eq!(
                read(&json!([entry]).to_string()),
                Err(InvalidProfile),
                "{entry}"
            );
        }
    }
}

#[cfg(test)]
mod hold_defect_tests {
    use super::*;
    use crate::test_door::TestDoor;
    use core_base::Id;
    #[cfg(target_os = "linux")]
    use proofs_host::program::wait_for;
    use std::sync::Arc;

    pub(super) fn write_private(path: &Path, text: &str, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        fs::write(path, text).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    fn test_id(byte: u8) -> Id {
        let mut raw = [byte; 33];
        raw[0] = 1;
        Id::from_stored(&raw).unwrap()
    }

    fn wake_line(line: &str, takes: u64) -> Value {
        json!({"line":line,"taken":false,"takes":takes,"rows":1,
            "clock":{"gap_s":1,"per_hour":10,"deadline_s":30,"stop_revision":"rev-1","due_token":null}})
    }

    fn seat_probe(method: &str, params: &Value, vault: &str) -> Option<Value> {
        match method {
            "status" => Some(json!({"result": {"vault": vault}})),
            "call" if !params["verb"].is_string() => {
                Some(json!({"error": {"data": {"word": "host.door_not_the_owners_side"}}}))
            }
            _ => None,
        }
    }

    fn answered(verb: &str, call: &Value, actor: &str, place: Place, output: Value) -> Value {
        let name = call["call"].as_str().unwrap_or_default();
        let at = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap();
        let receipt = json!({"id":test_id(7),"actor":{"kind":"Person","id":actor},
            "verb":verb,"place":place,"call":CallId::of(&[name.as_bytes()]).id(),"at":at.as_millis() as u64});
        json!({"result":{"answer":"done","receipt":receipt,"output":output}})
    }

    /// An installed lead, its keys, wake door and journal. A 'silent' file stalls all wake reads.
    pub(super) struct Seat {
        pub(super) profile_path: PathBuf,
        pub(super) profile: Profile,
        line: Arc<Mutex<String>>,
        pub(super) door: TestDoor,
        dir: tempfile::TempDir,
    }

    impl Seat {
        pub(super) fn new(line: &str) -> Seat {
            Self::open(line, false, None)
        }

        fn open(line: &str, inbox: bool, taken: Option<Value>) -> Seat {
            let dir = tempfile::Builder::new()
                .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
                .tempdir_in(fs::canonicalize("/tmp").unwrap())
                .unwrap();
            let at = |name: &str| dir.path().join(name);
            for folder in ["new", "store"] {
                fs::create_dir(at(folder)).unwrap();
                fs::set_permissions(
                    at(folder),
                    std::os::unix::fs::PermissionsExt::from_mode(0o700),
                )
                .unwrap();
            }
            OwnKey::make(&at("lead-P")).unwrap();
            let carriers = OwnKey::make(&at("carrier-P")).unwrap();
            write_private(
                &at("program"),
                &format!("#!/bin/sh\ntouch {}\n", at("ran").display()),
                0o700,
            );
            write_private(&at("harness"), "#!/bin/sh\n", 0o700);
            let place = Place::whole_world(test_id(0x11));
            let [vault, room, lead, carrier] = [1, 2, 3, 4].map(|byte| test_id(byte).to_hex());
            let env = json!({
                "ONEIRON_DOOR": at("door"), "ONEIRON_PLACE": json!(place).to_string(), "ONEIRON_ROOM": room,
                "ONEIRON_HARNESS": "claude-code", "ONEIRON_MODEL": "unknown",
            });
            let server = json!({"command": at("program"), "args": ["--as", at("lead-P"), "mcp"], "env": env});
            fs::write(
                at("new/.mcp.json"),
                json!({"mcpServers": {"oneiron": server}}).to_string(),
            )
            .unwrap();
            let record = |person: &str| {
                format!(
                    "company=P\nroom={room}\nperson={person}\nplace={}\n",
                    json!(place)
                )
            };
            fs::write(
                at("lead-P.made"),
                format!("{}new_seat={}\n", record(&lead), at("new").display()),
            )
            .unwrap();
            fs::write(
                at("carrier-P.made"),
                format!("{}key={}\n", record(&carrier), json!(carriers.public())),
            )
            .unwrap();
            let mut profile = json!({
                "vault": vault, "place": place, "room": room, "lead": lead, "carrier": carrier, "seats": at("door"),
                "carrier_key": at("carrier-P"), "new": at("new"), "lead_key": at("lead-P"), "program": at("program"),
                "harness": at("harness"), "resume": "fixed-session",
            });
            if inbox {
                profile["inbox"] = json!(true);
                for key in ["carrier", "carrier_key"] {
                    profile.as_object_mut().unwrap().remove(key);
                }
            }
            let profile_path = at("profile.json");
            write_private(&profile_path, &profile.to_string(), 0o600);
            let line = Arc::new(Mutex::new(line.to_owned()));
            let (says, silent) = (line.clone(), at("silent"));
            let actor = if inbox { lead } else { carrier };
            let door = TestDoor::with_rpc(
                &at("door"),
                move |method, params| seat_probe(method, params, &vault),
                move |verb, call| {
                    if verb == READ && silent.exists() {
                        return None;
                    }
                    let line = says.lock().unwrap().clone();
                    if let Some(word) = line.strip_prefix("refused: ") {
                        let mut data = json!({"word":word});
                        if inbox {
                            data["receipt"] = json!({"actor":{"kind":"Person","id":actor}});
                        }
                        return Some(json!({"error":{"data":data}}));
                    }
                    let output = if verb == TAKE {
                        let Some(output) = &taken else {
                            return Some(json!({"result":{"answer":"pending"}}));
                        };
                        output.clone()
                    } else {
                        let takes = taken
                            .as_ref()
                            .and_then(|t| t["takes"].as_u64())
                            .unwrap_or(0);
                        wake_line(&line, takes)
                    };
                    Some(answered(verb, call, &actor, place, output))
                },
            );
            let profile = read_profile(&profile_path).unwrap();
            Seat {
                dir,
                profile_path,
                profile,
                line,
                door,
            }
        }

        pub(super) fn read(&self, raw: impl std::fmt::Display) -> ClockResult<Profile> {
            write_private(&self.profile_path, &raw.to_string(), 0o600);
            read_profile(&self.profile_path)
        }

        fn request(&self) -> Request {
            wake(DUE).request(&self.profile, false).unwrap()
        }

        fn admitted(&self, store: &mut Store) -> Request {
            let req = self.request();
            assert_eq!(store.admit(&req, time().unwrap()).unwrap(), Decision::Admit);
            assert_eq!(store.events().last().unwrap()["kind"], "intent");
            req
        }

        fn won(&self, store: &mut Store) -> Request {
            let request = self.admitted(store);
            store
                .won(&request.session, 1, &test_id(9).to_hex(), "check")
                .unwrap();
            request
        }

        fn watch<'a>(&'a self, c: &'a Control, store: &'a mut Store, expiry: Instant) -> Watch<'a> {
            Watch {
                p: &self.profile,
                c,
                store: Mutex::new(store),
                expires: Mutex::new(Some(expiry)),
                cancelled: AtomicBool::new(false),
                stop_word: AtomicBool::new(false),
                prior_stop: None,
                epoch: AtomicU64::new(0),
            }
        }
        fn store(&self) -> Store {
            let world = self.profile.place.world.to_hex();
            Store::open(&self.dir.path().join("store"), &self.profile.vault, &world).unwrap()
        }
    }

    #[test]
    fn read_profile_checks_every_world_of_a_room_set() {
        let seat = Seat::new("");
        let read = |worlds: Value| {
            let mut raw = json!(seat.profile);
            raw["rooms"] = json!({"member": true, "worlds": worlds});

            seat.read(&raw)
        };
        let world = test_id(5);
        assert!(read(json!([world])).is_ok());
        assert_eq!(read(json!([world, "not-hex"])), Err(InvalidProfile));
    }

    #[test]
    fn read_profile_requires_a_whole_world_home_and_explicit_cross_world_lane() {
        use core_rows::scope::Axis;

        let seat = Seat::new("");
        let p = &seat.profile;
        let mut raw = json!(p);
        raw["room"] = json!(test_id(5));
        raw["lane_of"] = json!({"room": p.room, "new": p.new, "place": p.place});
        let other = Place::whole_world(test_id(6));
        let project = Axis::One(test_id(7));
        for place in [other, Place { project, ..other }] {
            raw["place"] = json!(place);
            raw["lane_of"]["all_worlds"] = json!(false);
            assert_eq!(seat.read(&raw), Err(InvalidProfile));
            raw["lane_of"]["all_worlds"] = json!(true);
            assert_eq!(seat.read(&raw).unwrap().place, place);
        }
        raw["lane_of"]["place"] = json!(Place { project, ..p.place });
        assert_eq!(seat.read(&raw), Err(InvalidProfile));
        raw["lane_of"]["place"] = json!(p.place);
        raw["place"] = json!(Place { project, ..p.place });
        assert_eq!(seat.read(&raw), Err(InvalidProfile));
        raw["lane_of"].as_object_mut().unwrap().remove("all_worlds");
        assert!(seat.read(&raw).is_ok());
        raw["place"] = json!(other);
        assert_eq!(seat.read(&raw), Err(InvalidProfile));
    }

    fn control(due: bool) -> Control {
        wake(if due { DUE } else { "nothing due" })
            .clock
            .map(|c| *c)
            .unwrap()
    }

    fn wake(line: &str) -> Wake {
        let mut output = wake_line(line, 0);
        if line.starts_with("due now") {
            output["clock"]["due_token"] = json!("tok-1");
        }
        serde_json::from_value(output).unwrap()
    }

    #[test]
    fn clock_thread_stop_wake_deserializes_turns_and_stop_turn_and_defaults() {
        let mut line = json!({"line":"nothing due", "taken":false, "takes":1, "rows":2,
            "clock":{"gap_s":1, "per_hour":10, "deadline_s":30, "stop_revision":"rev"}});
        let old: Wake = serde_json::from_value(line.clone()).unwrap();
        assert!(old.live().is_some() && old.turns.is_empty() && old.stop_turn.is_none());
        line["line"] = json!("due now: an answer in the room");
        line["clock"]["due_token"] = json!("token");
        line["turns"] = json!([{"turn":"q", "thread":"root", "message":"msg"}]);
        line["stop_turn"] = json!("stop");
        let due: Wake = serde_json::from_value(line.clone()).unwrap();
        assert!(due.live().is_some());
        assert_eq!(due.stop_turn.as_deref(), Some("stop"));
        assert_eq!(
            due.turns,
            [WakeTurn {
                turn: "q".into(),
                thread: Some("root".into()),
                message: Some("msg".into()),
            }]
        );
        line["line"] = json!("taken: owner stop");
        line["taken"] = json!(true);
        line["turns"] = json!([]);
        line["clock"]["due_token"] = Value::Null;
        assert!(
            serde_json::from_value::<Wake>(line)
                .unwrap()
                .live()
                .is_some()
        );
    }

    #[test]
    fn clock_thread_stop_target_selection_handles_thread_trunk_and_reply_in_thread() {
        let mut w = wake("taken: an answer in the room");
        w.turns = serde_json::from_value(json!([
            {"turn":"first", "thread":"root", "message":"older"},
            {"turn":"last", "thread":"root", "message":"newest"}
        ]))
        .unwrap();
        let reply = |thread: &str| {
            Some(ThreadReply {
                thread: thread.into(),
                answers: Some("newest".into()),
            })
        };
        assert_eq!(w.target(false), reply("root"));
        assert_eq!(w.target(true), reply("root"));
        for turn in &mut w.turns {
            turn.thread = None;
        }
        assert_eq!(w.target(false), None);
        assert_eq!(w.target(true), reply("last"));
    }

    const DUE: &str = "due now: check the ledger";

    #[test]
    fn two_residents_and_two_forks_in_same_world_hold_distinct_execution_lane_locks() {
        let seat = Seat::new(DUE);
        let root = seat.dir.path().join("store");
        let lead = &seat.profile;
        let other = Profile {
            lead: proofs_host::seats::id("another lead").to_hex(),
            ..lead.clone()
        };
        let fork = Profile {
            room: proofs_host::seats::id("another room").to_hex(),
            ..lead.clone()
        };
        let mut first = lead.open_lane(&root).unwrap();
        let request = seat.admitted(&mut first);
        let second = other.open_lane(&root).unwrap();
        let third = fork.open_lane(&root).unwrap();
        for profile in [lead, &other, &fork] {
            assert_eq!(profile.open_lane(&root).unwrap_err(), ClockError::Busy);
        }
        assert!(second.events().is_empty() && third.events().is_empty());
        drop(first);
        let reopened = lead.open_lane(&root).unwrap();
        assert_eq!(reopened.events()[0]["session"], request.session);
    }

    /// F18: two forks of the SAME lead in the SAME room and world (a thread fork beside a channel fork, a Shadow Clone
    /// beside a Wood Clone) hold independent locks, directories and journals at once, and neither sees `Busy` from
    /// the other; the room's own lane keeps its legacy journal lines.
    #[test]
    fn f18_two_forks_of_one_lead_in_one_room_hold_independent_locks_and_journals() {
        let seat = Seat::new(DUE);
        let root = seat.dir.path().join("store");
        let lead = &seat.profile;
        let thread_fork = Profile {
            anchor: Some(ClockAnchorKind::Thread),
            slot: Some("thread-aa".into()),
            ..lead.clone()
        };
        let other_thread = Profile {
            anchor: Some(ClockAnchorKind::Thread),
            slot: Some("thread-bb".into()),
            ..lead.clone()
        };
        let shadow = Profile {
            anchor: Some(ClockAnchorKind::Attempt),
            slot: Some("attempt-1/shadow-1".into()),
            ..lead.clone()
        };
        let wood = Profile {
            slot: Some("wood-1".into()),
            ..lead.clone()
        };
        let forks = [&thread_fork, &other_thread, &shadow, &wood];
        // Same vault, lead, room and world: only anchor and slot tell them apart.
        let mut ids: Vec<_> = std::iter::once(lead)
            .chain(forks)
            .map(|p| p.lane_key().fork_lane_id())
            .collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 5);
        let mut room_lane = lead.open_lane(&root).unwrap();
        let mut stores: Vec<_> = forks.iter().map(|p| p.open_lane(&root).unwrap()).collect();
        for p in std::iter::once(lead).chain(forks) {
            assert_eq!(p.open_lane(&root).unwrap_err(), ClockError::Busy);
        }
        let mut dirs: Vec<_> = stores.iter().map(|s| s.dir.clone()).collect();
        dirs.push(room_lane.dir.clone());
        dirs.sort();
        dirs.dedup();
        assert_eq!(dirs.len(), 5, "every fork has a directory (and lock) of its own");
        // Every lane admits its own claim at the same moment: no clock.busy collision between forks.
        let room_req = seat.admitted(&mut room_lane);
        let mut sessions = vec![room_req.session.clone()];
        for (store, p) in stores.iter_mut().zip(forks) {
            let req = wake(DUE).request(p, false).unwrap();
            assert_eq!(store.admit(&req, time().unwrap()).unwrap(), Decision::Admit);
            let line = store.events().last().unwrap();
            assert_eq!(line["kind"], "intent");
            assert_eq!(line["anchor"], p.lane_key().anchor_kind.as_str());
            assert_eq!(line["slot"], json!(p.slot));
            sessions.push(req.session);
        }
        assert!(room_lane.events()[0].get("anchor").is_none() && room_lane.events()[0].get("slot").is_none());
        // Each journal holds its own claim alone, and survives a reopen.
        drop(stores);
        for (p, session) in forks.iter().zip(&sessions[1..]) {
            let reopened = p.open_lane(&root).unwrap();
            assert_eq!(reopened.events().len(), 1);
            assert_eq!(reopened.events()[0]["session"], *session);
        }
        let world = lead.place.world.to_hex();
        let all = record::read_events(&room_lane.dir, &lead.vault, &world).unwrap();
        assert_eq!(all.len(), 5);
        // Workspaces and lane profiles of forks in one room never alias; the room's own keeps its old name.
        assert_eq!(lanes::lane_stem(lead, &lead.room), lead.room);
        let mut stems: Vec<_> = forks.iter().map(|p| lanes::lane_stem(p, &p.room)).collect();
        stems.sort();
        stems.dedup();
        assert_eq!(stems.len(), 4);
        assert!(stems.iter().all(|s| s.starts_with(&lead.room) && s.len() > lead.room.len()));
    }

    /// F18: a lane fenced by a claim at epoch N refuses a stale holder (epoch < N): it can neither take again nor
    /// commit its win or its end over the newer claim's turn. An unfenced lane (epoch 0) works as before.
    #[test]
    fn f18_stale_fence_epoch_is_refused_at_claim_win_and_end() {
        let seat = Seat::new(DUE);
        let root = seat.dir.path().join("store");
        let fork = Profile {
            anchor: Some(ClockAnchorKind::Thread),
            slot: Some("thread-fenced".into()),
            ..seat.profile.clone()
        };
        let mut store = fork.open_lane(&root).unwrap();
        let claim = |epoch| Request {
            epoch,
            ..wake(DUE).request(&fork, false).unwrap()
        };
        let newer = claim(2);
        assert_eq!(store.admit(&newer, clock_at(1_000)).unwrap(), Decision::Admit);
        assert_eq!(store.events().last().unwrap()["epoch"], 2);
        assert_eq!(store.fence_epoch(), 2);
        // The holder fenced out at epoch 1 may not win the newer claim's take.
        assert!(store.won_fenced(1, &newer.session, 1, "receipt-a", "check").is_err());
        store.won_fenced(2, &newer.session, 1, "receipt-a", "check").unwrap();
        store.start(&newer.session, clock_at(1_001)).unwrap();
        assert!(
            store
                .finish_fenced(1, &newer.session, "failed", Some(1), None, Some(5), None)
                .is_err()
        );
        store
            .finish_fenced(2, &newer.session, "failed", Some(1), None, Some(5), None)
            .unwrap();
        // A stale claim, and an unfenced one, cannot take the lane back.
        let later = || clock_at(10_000_000);
        assert!(store.admit(&claim(1), later()).is_err());
        assert!(store.admit(&claim(0), later()).is_err());
        assert_eq!(store.admit(&claim(3), later()).unwrap(), Decision::Admit);
        assert_eq!(store.fence_epoch(), 3);
        // Reopened, the fence still stands: it is read from the journal.
        drop(store);
        let store = fork.open_lane(&root).unwrap();
        assert_eq!(store.fence_epoch(), 3);
    }

    /// F18: the house watch renews as the native lease does, by epoch: a newer epoch is adopted, a stale one renews
    /// nothing; and a claim without an epoch reads and writes exactly as before.
    #[test]
    fn f18_watch_renewal_is_fenced_and_old_requests_read_unfenced() {
        let seat = Seat::new(DUE);
        let c = control(true);
        let mut store = seat.store();
        let watch = seat.watch(&c, &mut store, Instant::now() + LEASE);
        assert!(watch.renew(Instant::now()));
        assert!(watch.renew_fenced(Instant::now(), 5));
        assert_eq!(watch.epoch.load(Ordering::Acquire), 5);
        assert!(!watch.renew_fenced(Instant::now(), 4), "a stale holder renews nothing");
        assert!(watch.renew(Instant::now()), "the holder of the newest epoch renews");
        drop(watch);
        let old = seat.request();
        let line = serde_json::to_value(&old).unwrap();
        assert!(line.get("epoch").is_none(), "an unfenced claim writes no epoch");
        let read: Request = serde_json::from_value(line).unwrap();
        assert_eq!(read.epoch, 0);
        // The legacy lane keeps its legacy id: its first-lane binding and lane-<hex> folder stay where they were.
        let p = &seat.profile;
        let legacy = Id::of(
            core_base::Purpose::new("clock.lane"),
            &[p.lead.as_bytes(), p.room.as_bytes()],
        );
        assert_eq!(p.lane_key().fork_lane_id(), legacy);
        let inbox = Profile {
            inbox: true,
            ..p.clone()
        };
        let legacy_inbox = Id::of(
            core_base::Purpose::new("clock.lane"),
            &[p.lead.as_bytes(), b"dispatch.inbox"],
        );
        assert_eq!(inbox.lane_key().fork_lane_id(), legacy_inbox);
        // A profile written before forks (no anchor, no slot) reads, and one naming them reads them back.
        let mut raw = json!(p);
        assert!(raw.get("slot").is_none() && raw.get("anchor").is_none());
        raw["anchor"] = json!("thread");
        raw["slot"] = json!("t-1");
        let forked = seat.read(&raw).unwrap();
        assert_eq!(forked.anchor, Some(ClockAnchorKind::Thread));
        assert_eq!(forked.slot.as_deref(), Some("t-1"));
        assert_ne!(forked.lane_key().fork_lane_id(), legacy);
    }

    pub(super) fn clock_at(ms: u64) -> Time {
        Time {
            elapsed_ms: ms,
            wall_ms: ms,
            boot_id: "boot".into(),
        }
    }

    fn pre_lane_start(root: &Path, p: &Profile, ms: u64, receipt: &str) -> (Store, String) {
        let world = p.place.world.to_hex();
        record::create_dir(&root.join(&p.vault)).unwrap();
        let mut old = Store::open_clock(root, &p.vault, &world, &p.room).unwrap();
        let req = wake(DUE).request(p, false).unwrap();
        assert_eq!(old.admit(&req, clock_at(ms)).unwrap(), Decision::Admit);
        old.won(&req.session, 1, receipt, &req.reason).unwrap();
        old.start(&req.session, clock_at(ms)).unwrap();
        (old, req.session)
    }

    #[test]
    fn pre_lane_mixed_journal_splits_cleanly_preserving_both_lanes_history_and_limits() {
        for (b_first, refused) in [(false, false), (true, false), (false, true), (true, true)] {
            let seat = Seat::new(DUE);
            let root = seat.dir.path().join("store");
            let a = &seat.profile;
            let mut b = a.clone();
            if refused {
                b.room = proofs_host::seats::id("another room").to_hex();
            } else {
                b.lead = proofs_host::seats::id("another lead").to_hex();
            }
            let world = a.place.world.to_hex();
            let (mut old, session) = pre_lane_start(&root, a, 1000, "win-a");
            old.close(&session, "success", Some(0), None, Some(10))
                .unwrap();
            let boundary = old.events().len();
            drop(old);
            let (mut old, session) = pre_lane_start(&root, &b, 3000, "win-b");
            if refused {
                old.refuse(&session, Some(1), 10, 5000).unwrap();
            }
            let history = old.events().to_vec();
            drop(old);

            let open = || {
                if b_first {
                    let second = b.open_lane(&root).unwrap();
                    (a.open_lane(&root).unwrap(), second)
                } else {
                    (a.open_lane(&root).unwrap(), b.open_lane(&root).unwrap())
                }
            };
            let (mut first, mut second) = open();
            for p in [a, &b] {
                assert_eq!(p.open_lane(&root).unwrap_err(), ClockError::Busy);
            }
            assert_eq!(first.events(), &history[..boundary]);
            assert_eq!(second.events(), &history[boundary..]);
            assert_eq!(first.held(&a.lead).unwrap(), None);
            let next = |p| Request {
                per_hour: 1,
                ..wake(DUE).request(p, false).unwrap()
            };
            // A is ready, but its start still counts. Only B can owe recovery.
            assert_eq!(
                first.admit(&next(a), clock_at(3100)).unwrap(),
                Decision::Cap
            );
            if refused {
                let held = second.held(&b.lead).unwrap().unwrap();
                assert_eq!((held.session, held.reset_ms), (session, 5000));
                assert!(second.would_admit(&next(&b), &clock_at(3100)).unwrap());
            } else {
                assert!(second.admit(&next(&b), clock_at(3100)).is_err());
                assert!(second.recover(None).unwrap());
                assert_eq!(second.events().last().unwrap()["outcome"], "unknown");
                assert_eq!(
                    second.admit(&next(&b), clock_at(3100)).unwrap(),
                    Decision::Gap
                );
            }
            drop((first, second));
            let (first, second) = open();
            assert_eq!(first.events().last().unwrap()["rule"], "cap");
            assert_eq!(second.held(&b.lead).unwrap().is_some(), refused);
            let all = record::read_events(&first.dir, &a.vault, &world).unwrap();
            assert_eq!(all.len(), first.events().len() + second.events().len());
        }
    }

    #[test]
    fn split_retries_on_either_side_of_the_world_rewrite_keep_late_native_receipts() {
        use record::{NativeState, NativeStep};

        let seat = Seat::new(DUE);
        let root = seat.dir.path().join("store");
        let a = &seat.profile;
        let b = Profile {
            lead: proofs_host::seats::id("another lead").to_hex(),
            ..a.clone()
        };
        let (mut old, session) = pre_lane_start(&root, a, 1000, "win");
        let step = NativeStep {
            vault: a.vault.clone(),
            resident: a.lead.clone(),
            session: session.clone(),
            turn: Some("turn".into()),
            order: None,
            attempt: None,
            ordinal: 1,
            operation: "close".into(),
            tool: None,
            input: [1; 32],
            policy: [2; 32],
            call: "effect".into(),
            after: None,
        };
        old.native_step(&step, None).unwrap();
        old.close(&session, "unknown", None, None, None).unwrap();
        let other = wake(DUE).request(&b, true).unwrap();
        assert_eq!(old.admit(&other, clock_at(3000)).unwrap(), Decision::Busy);
        let state = NativeState::Complete {
            receipt: "posted".into(),
        };
        let observed = |kept: &NativeStep| Some((kept.clone(), state.clone()));
        old.native_step(&step, Some(&observed)).unwrap();
        let dir = old.dir.clone();
        let count = old.events().len();
        drop(old);

        // Interrupt first the replacement of the mixed file, then the binding.
        for stage in ["events.next", "first-lane.next"] {
            let path = dir.join(stage);
            fs::create_dir(&path).unwrap();
            assert_eq!(b.open_lane(&root).unwrap_err(), ClockError::Unavailable);
            assert!(!dir.join("first-lane").exists());
            fs::remove_dir(path).unwrap();
        }
        let second = b.open_lane(&root).unwrap();
        let mut first = a.open_lane(&root).unwrap();
        assert_eq!(second.events().len(), 1);
        assert_eq!(second.events()[0]["rule"], "busy");
        assert_eq!(first.events().len() + second.events().len(), count);
        assert_eq!(
            first.native_fold(&a.lead, &session).unwrap(),
            [(step, Some(state))]
        );
    }

    #[cfg(target_os = "linux")]
    const ASKS_TO_RUN: &str = r#"#!/bin/sh
: > ../silent
printf 1 >&3 && : > ../asked
read -r may <&3
[ -z "$may" ] || : > ../ran
"#;

    #[cfg(target_os = "linux")]
    fn ended_before_its_harness(deadline_s: u64, meanwhile: impl FnOnce() + Send) -> Value {
        let seat = Seat::new("on a turn in the room: holding");
        let [program, asked, ran] =
            ["program", "asked", "ran"].map(|name| seat.dir.path().join(name));
        write_private(&program, ASKS_TO_RUN, 0o700);
        let mut store = seat.store();

        let request = seat.won(&mut store);
        let clock = Control {
            deadline_s,
            ..control(true)
        };
        thread::scope(|scope| {
            scope.spawn(|| {
                wait_for("the harness to ask", || asked.exists().then_some(()));
                meanwhile();
            });
            seat.profile
                .run(
                    &seat.profile_path,
                    &mut store,
                    &request,
                    &clock,
                    "check",
                    &resolve_entry(None, None),
                )
                .unwrap();
        });
        assert!(!ran.exists());
        store.events().last().unwrap().clone()
    }

    #[test]
    fn missing_provisioning_records_block_installed_admission_and_take() {
        let seat = Seat::new(DUE);
        let mut store = seat.store();
        assert_eq!(seat.profile.installed(), Ok(()));

        let request = seat.request();
        for record in ["carrier-P.made", "lead-P.made"] {
            let at = seat.dir.path().join(record);
            let kept = fs::read(&at).unwrap();
            fs::remove_file(&at).unwrap();
            assert_eq!(seat.profile.installed(), Err(InvalidProfile));
            assert!(matches!(seat.profile.read(false), Err(InvalidProfile)));
            seat.profile
                .tick(&seat.profile_path, &mut store, wake(DUE))
                .unwrap();
            assert!(store.events().is_empty(), "{record}");
            if record.starts_with("lead") {
                assert_eq!(
                    store.admit(&request, time().unwrap()).unwrap(),
                    Decision::Admit
                );
                seat.profile
                    .take(
                        &seat.profile_path,
                        &mut store,
                        &request,
                        &control(true),
                        None,
                        Instant::now(),
                    )
                    .unwrap();
                assert_eq!(store.events().last().unwrap()["outcome"], "no-take");
            }
            fs::write(&at, kept).unwrap();
        }
        assert!(seat.profile.installed().is_ok() && seat.door.told(TAKE).is_empty());
    }

    #[test]
    fn malformed_quiet_answers_fail_closed_and_do_not_renew_watch() {
        let seat = Seat::new("");
        for (line, reads) in [
            ("on a turn in the room: active turn", true),
            ("not before 10: check the ledger", true),
            ("nothing due", true),
            ("on a turn in the room:   \t\n", false),
            ("not before 10", false),
            ("not before 10: ", false),
            ("not before abc: check", false),
        ] {
            assert_eq!(wake(line).live().is_some(), reads, "{line:?}");
            *seat.line.lock().unwrap() = line.into();
            assert!(
                line == "nothing due"
                    || seat.profile.continuing(&control(false)).is_some() == reads,
                "{line:?}"
            );
        }
        let (mut store, clock, expiry) =
            (seat.store(), control(false), Instant::now() + 60 * SECOND);

        let watch = seat.watch(&clock, &mut store, expiry);
        let (send, receive) = mpsc::channel();
        send.send(Asked::of(&seat.profile).unwrap()).unwrap();
        watch.monitor(receive).unwrap();
        assert!(watch.cancelled.load(Ordering::Acquire) && Instant::now() < expiry);
        assert_eq!(*watch.expires.lock().unwrap(), Some(expiry));
    }

    #[test]
    fn a_house_turn_that_was_stopped_ends_with_what_stopped_it() {
        let seat = Seat::new("nothing due");
        let (mut store, clock) = (seat.store(), control(false));
        let word = Instant::now().checked_sub(LEASE + SECOND).unwrap();

        let watch = seat.watch(&clock, &mut store, word + LEASE);
        let silent = native::Ended::Silent { last_word: word };
        assert_eq!(watch.ending(), Some(silent));
        assert!(watch.stop());
        watch.cancelled.store(true, Ordering::Release);
        assert_eq!(watch.ending(), Some(native::Ended::Heard));
        let (said, beside) = stopped_by(Some(silent));
        let since = beside.as_ref().map(|(member, ms)| (*member, ms.as_u64()));
        assert_eq!(said, "silent");
        assert!(
            since
                .is_some_and(|(member, ms)| member == "since_last_word_ms"
                    && ms.is_some_and(|ms| ms >= 11_000)),
            "{since:?}"
        );
        let host = stopped_by(Some(native::Ended::HostStopped));
        assert_eq!(host, ("host_stopped", None));
        for heard in [Some(native::Ended::Heard), None] {
            assert_eq!(stopped_by(heard), ("stopped", None));
        }
    }

    #[test]
    fn house_and_inbox_distinguish_standing_wakes_bad_proof_refusals_and_removal() {
        for inbox in [false, true] {
            let seat = Seat::open("", inbox, None);
            let p = &seat.profile;
            assert_eq!(p.inbox, inbox);
            let heard = |line: &str, c: &Control| {
                *seat.line.lock().unwrap() = line.into();
                let before = seat.door.told(READ).len();
                let asked = Asked::of(p).unwrap();
                let deadline = Instant::now() + 30 * SECOND;
                loop {
                    assert!(Instant::now() < deadline, "no wake read for {line}");
                    // Silence only counts after a second read proves the first has finished.
                    let answered = seat.door.told(READ).len() > before + 1;
                    match asked.heard(c) {
                        Heard::Stands(..) => return "stands",
                        Heard::Ended => return "ended",
                        Heard::Nothing if answered => return "nothing",
                        Heard::Nothing => {}
                    }
                }
            };
            let won = control(false);
            let other = Control {
                stop_revision: "rev-0".into(),
                ..control(false)
            };
            for (line, c, want) in [
                ("nothing due", &won, "stands"),
                ("nothing due", &other, "ended"),
                ("refused: grant.missing_power", &won, "ended"),
                ("refused: people.bad_proof", &won, "nothing"),
            ] {
                assert_eq!(heard(line, c), want, "{line}, inbox={inbox}");
            }
            if inbox {
                for answer in [
                    json!({"error":{},"result":{"answer":"done"}}),
                    json!({"result":{"answer":"pending"}}),
                ] {
                    assert!(p.inbox_policy("c1", &answer).unwrap().is_none());
                }
                write_private(&seat.dir.path().join("lead-P.removed"), "", 0o600);
            } else {
                fs::remove_file(seat.dir.path().join("carrier-P.made")).unwrap();
            }
            assert_eq!(heard("nothing due", &won), "ended");
        }
    }

    fn native_profile(seat: &Seat, seats: &Path) -> Profile {
        let p = &seat.profile;
        let file = |name: &str, text: Value| {
            let path = seat.dir.path().join(name);
            write_private(&path, &text.to_string(), 0o600);
            path
        };
        let ticket = json!({
            "vault": p.vault, "place": p.place, "room": p.room, "lead": p.lead,
            "carrier": p.carrier, "role": "native", "entries": ["run"],
        });
        let resident = json!({
            "vault": p.vault, "place": p.place, "person": p.lead, "definition": test_id(0x05),
            "version": 1, "digest": "a".repeat(64),
        });
        let profile = json!({
            "vault": p.vault, "place": p.place, "room": p.room, "lead": p.lead,
            "carrier": p.carrier, "seats": seats, "carrier_key": p.carrier_key, "new": p.new,
            "lead_key": p.lead_key,
            "entries": [{"name": "run", "when": "go", "args": ["--model", "m"]}],
            "native": {
                "ticket": file("ticket.json", ticket),
                "resident": file("resident.json", resident),
            },
        });
        read_profile(&file("native.json", profile)).unwrap()
    }
    fn busy_door(path: &Path, p: &Profile, works: &Arc<Mutex<Option<Duration>>>) -> TestDoor {
        let p = p.clone();
        let lead = json!(OwnKey::open(&p.lead_key).unwrap().public());
        let vault = p.vault.clone();
        let works = Arc::downgrade(works);
        let grants = [&p.lead, &p.carrier].map(|id| {
            let holder = json!({"kind":"Person","id":id});
            json!([{"holder":holder,"role":null,"reach":{"At":p.place}},"Standing"])
        });
        TestDoor::with_rpc(
            path,
            move |method, params| {
                if method == host_door_client::BEAT {
                    return Some(json!({"result":{}}));
                }
                // One delay for a batch. Heartbeats continue while the host is busy.
                while let Some(delay) = works.upgrade() {
                    let pause = *delay.lock().unwrap();
                    if let Some(duration) = pause {
                        thread::sleep(duration);
                        break;
                    }
                    thread::sleep(Duration::from_millis(10));
                }
                seat_probe(method, params, &vault)
            },
            move |verb, call| {
                let actor = if call["as"]["key"] == lead {
                    &p.lead
                } else {
                    &p.carrier
                };
                let output = match verb {
                    "grant.show" => json!({"grants":grants}),
                    READ => wake_line("nothing due", 0),
                    _ => json!({}),
                };
                Some(answered(verb, call, actor, p.place, output))
            },
        )
    }

    #[test]
    fn a_native_permission_lives_on_slow_answers_holds_in_silence_and_resumes() {
        let seat = Seat::new("nothing due");
        // Two such pieces of the host's own work outlast the lease: a question may wait for one of them, and what the
        // host read after it counts from there.
        let works = Arc::new(Mutex::new(Some(3 * SECOND)));
        let lease = 5 * SECOND;

        let path = seat.dir.path().join("busy.sock");
        let _busy = busy_door(&path, &seat.profile, &works);
        let p = native_profile(&seat, &path);
        let (mut store, c) = (seat.store(), control(false));
        let asked = native::Asked::of(&p).unwrap();
        let known = asked.stands(&c, 60 * SECOND).expect("the wake stands");
        let state = native::PermissionState::new(known + 60 * SECOND, known + lease, None);
        let watch = native::NativeWatch {
            p: &p,
            c: &c,
            store: Mutex::new(&mut store),
            state: state.clone(),
            session: test_id(0x0B).to_hex(),
            lease,
        };
        let (send, recv) = mpsc::channel();
        send.send(()).unwrap();
        thread::scope(|scope| {
            let watching = scope.spawn(|| watch.monitor(recv, asked));
            while known.elapsed() < lease + SECOND {
                assert!(state.is_live(), "ended after {:?}", known.elapsed());
                thread::sleep(Duration::from_millis(50));
            }
            *works.lock().unwrap() = None;
            let silent = Instant::now();
            while state.is_live() {
                assert!(silent.elapsed() < 60 * SECOND, "no answer, no hold");
                thread::sleep(Duration::from_millis(50));
            }
            assert_eq!(state.standing(), native::Standing::Held);
            assert!(!state.revoked() && !state.is_ended());
            *works.lock().unwrap() = Some(Duration::from_millis(10));
            assert!(
                state.wait_live(),
                "a fresh answer after the lapse did not resume it"
            );
            assert!(state.is_live());
            drop(send);
            watching.join().unwrap().unwrap();
        });
    }

    #[test]
    fn an_answer_counts_from_the_date_of_its_receipt() {
        let asked = Instant::now().checked_sub(60 * SECOND).unwrap();
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let now = now.unwrap().as_millis() as u64;
        let dated = |at: Value| native::judged(&json!({"result": {"receipt": {"at": at}}}), asked);
        let after = dated(json!(now - 20_000)).duration_since(asked);
        assert!((35..=45).contains(&after.as_secs()), "{after:?}");
        // From before the question, from a clock that was set back since, and no date at all.
        for at in [json!(now - 3_600_000), json!(now + 3_600_000), Value::Null] {
            assert_eq!(dated(at), asked);
        }
    }

    #[test]
    fn denied_release_after_persisted_start_records_stopped_before_run() {
        let seat = Seat::new("on a turn in the room: holding");
        let mut store = seat.store();

        let request = seat.won(&mut store);
        let entry = resolve_entry(None, None);

        let outcome = seat.profile.run_within(
            &seat.profile_path,
            &mut store,
            &request,
            &control(true),
            "check",
            &entry,
            Duration::ZERO,
        );
        assert!(!seat.dir.path().join("ran").exists());

        let kinds: Vec<_> = store.events().iter().map(|event| &event["kind"]).collect();
        if cfg!(target_os = "linux") {
            outcome.unwrap();
            assert_eq!(kinds, ["intent", "won", "start", "end"]);
        } else {
            assert_eq!(outcome, Err(Unavailable));
            assert_eq!(kinds, ["intent", "won", "end"]);
        }
        let end = store.events().last().unwrap();
        assert_eq!(
            (&end["session"], &end["outcome"]),
            (&json!(request.session), &json!("stopped-before-run"))
        );
        assert!(end["code"].is_null() && end["signal"].is_null() && end["elapsed_ms"].is_null());

        let mut ran = seat.request();
        ran.prior_takes = 1;
        let later = || {
            let mut at = time().unwrap();
            at.elapsed_ms += 60_000;
            at.wall_ms += 60_000;
            at
        };
        assert_eq!(store.admit(&ran, later()).unwrap(), Decision::Admit);
        store
            .won(&ran.session, 2, &test_id(10).to_hex(), "check")
            .unwrap();
        store
            .start_with(&ran.session, later(), &StartEntry::default())
            .unwrap();
        let status = Some(std::process::ExitStatus::from_raw(0));
        let outcome = guard::Outcome {
            status,
            elapsed: Duration::from_millis(15),
            cause: Cause::Denied,
            killed: false,
            report: Vec::new(),
        };
        finish(&mut store, &ran.session, outcome, None).unwrap();
        let end = store.events().last().unwrap();
        assert_eq!(
            (&end["outcome"], &end["elapsed_ms"]),
            (&json!("stopped"), &json!(15))
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_door_silent_before_exec_release_records_silent_not_stopped() {
        let end = ended_before_its_harness(30, || {});
        assert_eq!(end["outcome"], "silent", "{end}");
        let since = end["since_last_word_ms"]
            .as_u64()
            .map(Duration::from_millis);
        assert!(since.is_some_and(|since| since >= LEASE), "{end}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_host_stop_and_a_deadline_before_exec_release_end_with_their_own_words() {
        let stop = Arc::new(AtomicBool::new(false));
        let stops = native::HostStopGuard::push(Some(stop.clone()));
        let end = ended_before_its_harness(30, || stop.store(true, Ordering::Release));
        assert_eq!(end["outcome"], "host_stopped", "{end}");
        drop(stops);
        // Shorter than the lease, which lapses with the same silence.
        let end = ended_before_its_harness(6, || {});
        assert_eq!(end["outcome"], "deadline", "{end}");
        assert_eq!(
            stopped_by(Some(native::Ended::Deadline)),
            ("deadline", None)
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn house_guard_keeps_host_pid_ns_and_kills_detached_grandchild() {
        use guard::{Spec, supervise_house};
        let dir = tempfile::tempdir().unwrap();
        let slot = fs::File::create(dir.path().join("slot")).unwrap();
        let ready = dir.path().join("ready");
        let run =
            |program: &str, args: &[&str], deadline, stop: &(dyn Fn() -> bool + Send + Sync)| {
                let mut start = None;
                supervise_house(
                    Spec {
                        program: program.into(),
                        cwd: dir.path().to_owned(),
                        args: args.iter().copied().map(Into::into).collect(),
                        env: vec![],
                        input: vec![],
                        deadline,
                    },
                    slot.try_clone().unwrap(),
                    &mut |_| Some(*start.get_or_insert_with(Instant::now)),
                    stop,
                )
                .unwrap()
            };

        // The pipe orders publication after setsid. SIG_IGN, when requested, is
        // inherited at fork, so a stop cannot arrive before both processes ignore TERM.
        let detached = r#"
import os, pathlib, signal, sys, time
stubborn = sys.argv[1] == "stop"
if stubborn:
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
pathlib.Path("child_ns").write_text(os.readlink("/proc/self/ns/pid"))
r, w = os.pipe()
pid = os.fork()
if pid == 0:
    os.close(r)
    os.setsid()
    os.write(w, b"1")
    os.close(w)
    while stubborn:
        time.sleep(10)
    with open("/dev/null", "r+b") as null:
        for fd in (0, 1, 2):
            os.dup2(null.fileno(), fd)
    os.execv("/bin/sleep", ["sleep", "60"])
os.close(w)
assert os.read(r, 1) == b"1"
os.close(r)
pathlib.Path("pid.tmp").write_text(str(pid))
os.replace("pid.tmp", "ready")
while stubborn:
    time.sleep(10)
"#;
        let host = fs::read_link("/proc/self/ns/pid").unwrap();
        for (mode, cause) in [("exit", Cause::Exited), ("stop", Cause::Stopped)] {
            let outcome = run(
                "/usr/bin/python3",
                &["-I", "-c", detached, mode],
                Duration::from_secs(10),
                &|| cause == Cause::Stopped && ready.exists(),
            );
            assert_eq!(outcome.cause, cause, "{outcome:?}");
            if cause == Cause::Stopped {
                assert!(outcome.killed, "{outcome:?}");
            } else {
                assert!(outcome.status.is_some_and(|s| s.success()), "{outcome:?}");
            }
            let ns = fs::read_to_string(dir.path().join("child_ns")).unwrap();
            assert_eq!(Path::new(&ns), host);
            let pid: i32 = fs::read_to_string(&ready).unwrap().parse().unwrap();
            assert!(pid > 1);
            // SAFETY: signal zero only checks process existence.
            let rc = unsafe { libc::kill(pid, 0) };
            let error = io::Error::last_os_error();
            assert_eq!(
                (rc, error.raw_os_error()),
                (-1, Some(libc::ESRCH)),
                "grandchild {pid}"
            );
            fs::remove_file(&ready).unwrap();
        }

        let deadline = run("/bin/sleep", &["60"], Duration::from_millis(250), &|| false);
        assert_eq!(deadline.cause, Cause::Deadline, "{deadline:?}");
        assert!(
            deadline.killed
                || deadline
                    .status
                    .is_some_and(|s| matches!(s.signal(), Some(libc::SIGTERM | libc::SIGKILL))),
            "{deadline:?}"
        );
    }

    // Guards against the harness inheriting the gate and files the runner held.
    #[cfg(target_os = "linux")]
    #[test]
    fn runner_marks_inherited_descriptors_close_on_exec() {
        use std::io::Write as _;
        if std::env::var_os("ONEIRON_CLOCK_RUNNER_PROBE").is_some() {
            let at = std::ffi::CString::new("/dev/null").unwrap();
            // SAFETY: a plain open of a fixed path, then a flag query on its descriptor.
            let fd = unsafe { libc::open(at.as_ptr(), libc::O_RDONLY) };
            let _ = runner();
            // SAFETY: F_GETFD takes only the descriptor; an invalid one yields EBADF.
            let flags = unsafe { libc::fcntl(fd, libc::F_GETFD) };
            std::process::exit(if flags >= 0 && flags & libc::FD_CLOEXEC != 0 {
                0
            } else {
                4
            });
        }
        let input = RunnerInput {
            harness_protocol: HarnessProtocol::ClaudeCode,
            harness_hold: HarnessHold::Boxed,
            turn: turn::Turn {
                program: PathBuf::from("/nonexistent/program"),
                harness: PathBuf::from("/nonexistent/harness"),
                new: PathBuf::from("/nonexistent/workspace"),
                seats: PathBuf::from("/nonexistent/seats"),
                lead_key: PathBuf::from("/nonexistent/lead-key"),
                place: "{}".into(),
                room: "room".into(),
                lead: "lead".into(),
                thread: None,
                answers: None,
                resume: "resume".into(),
                session: "session".into(),
                task: "task".into(),
                table: None,
            },
            launch: turn::TurnLaunch::default(),
        };
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("runner_marks_inherited_descriptors_close_on_exec")
            .env("ONEIRON_CLOCK_RUNNER_PROBE", "1")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(serde_json::to_string(&input).unwrap().as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn bare_stop(entry: Option<&str>) -> Wake {
        let mut read = wake("nothing due");
        read.stop_turn = Some("stop-turn-1".into());
        read.entry = entry.map(str::to_owned);
        read
    }

    fn taken(entry: Option<&str>, takes: u64) -> Value {
        let mut reply = wake_line("taken: an answer in the room", takes);
        reply["taken"] = json!(true);
        reply["entry"] = json!(entry);
        reply["clock"]["due_token"] = json!("tok-1");
        reply["turns"] = json!([{"turn":"q-1"}]);
        reply
    }

    #[test]
    fn a_bare_stop_records_an_uncertain_intent_on_transport_or_answer_mismatch() {
        let mut no_reason = taken(None, 1);
        no_reason["line"] = json!("taken:   ");
        for (fault, entry, response) in [
            ("offline", None, None),
            ("pending", None, None),
            ("entry", Some("entry-a"), Some(taken(Some("entry-b"), 1))),
            ("takes", None, Some(taken(None, 3))),
            ("reason", None, Some(no_reason)),
        ] {
            let seat = Seat::open("nothing due", false, response);
            let mut profile = seat.profile.clone();
            let mut pending = None;
            if fault == "offline" {
                profile.seats = seat.dir.path().join("missing-door");
                profile
                    .tick_with(
                        &seat.profile_path,
                        &mut seat.store(),
                        bare_stop(None),
                        None,
                        &mut pending,
                    )
                    .unwrap();
                assert!(pending.is_none());
            }
            let mut store = seat.store();
            seat.admitted(&mut store);
            profile
                .tick_with(
                    &seat.profile_path,
                    &mut store,
                    bare_stop(entry),
                    None,
                    &mut pending,
                )
                .unwrap();
            assert!(pending.is_none(), "{fault}");
            let last = store.events().last().unwrap();
            assert_eq!(last["kind"], "uncertain", "{fault}");
            assert_eq!(last["resolved"], false, "{fault}");
            if let Some(name) = entry {
                let calls = seat.door.told(TAKE);
                assert_eq!(calls.last().unwrap()["args"]["expect_entry"], name);
            }
        }
    }

    #[test]
    fn a_stop_racing_an_entry_keeps_one_take_and_resolves_it_after_the_cap() {
        let mut reply = taken(Some("deep"), 2);
        reply["clock"]["due_token"] = json!("tok-race");
        reply["turns"] = json!([{"turn":"q-1","thread":"root-1","message":"msg-1"}]);
        let seat = Seat::open("on a turn in the room: active", false, Some(reply));
        let mut raw_profile = json!(seat.profile);
        raw_profile["entries"] = json!([
            {"name": "default", "when": "Routine", "args": ["--model", "model-default"]},
            {"name": "deep", "when": "Complex", "args": ["--model", "model-deep"]},
        ]);

        let profile = seat.read(&raw_profile).unwrap();
        let input_path = seat.dir.path().join("input.json");
        let ran_path = seat.dir.path().join("ran");
        write_private(
            &seat.dir.path().join("program"),
            &format!(
                "#!/bin/sh\ncat > '{}'\n: > '{}'\n",
                input_path.display(),
                ran_path.display()
            ),
            0o700,
        );

        let mut store = seat.store();
        let now = time().unwrap();
        let earlier = || Time {
            elapsed_ms: now.elapsed_ms.saturating_sub(5_000),
            wall_ms: now.wall_ms.saturating_sub(5_000),
            boot_id: now.boot_id.clone(),
        };
        let prior_req = wake(DUE).request(&profile, false).unwrap();
        assert_eq!(store.admit(&prior_req, earlier()).unwrap(), Decision::Admit);
        store
            .won(&prior_req.session, 1, &test_id(0x20).to_hex(), "prior")
            .unwrap();
        store
            .start_with(&prior_req.session, earlier(), &StartEntry::default())
            .unwrap();
        store
            .finish(
                &prior_req.session,
                "complete",
                Some(0),
                None,
                Some(10),
                Some(&test_id(0x19).to_hex()),
            )
            .unwrap();

        let mut read = bare_stop(None);
        read.takes = 1;
        read.clock.as_deref_mut().unwrap().per_hour = 1;
        let mut pending = None;
        profile
            .tick_with(&seat.profile_path, &mut store, read, None, &mut pending)
            .unwrap();
        let taken = pending
            .as_ref()
            .expect("racing wake must stay in pending while held by cap");
        assert_eq!(taken.wake.entry.as_deref(), Some("deep"));
        assert_eq!(taken.wake.takes, 2);
        assert_eq!(taken.req.reason, "an answer in the room");
        assert_eq!(taken.req.due_token, "tok-race");
        assert_eq!(taken.wake.turns.len(), 1);
        let takes = seat.door.told(TAKE);
        assert_eq!(takes.len(), 1);
        assert!(takes[0]["args"].get("expect_entry").is_none());
        assert!(!ran_path.exists());

        let mut next = wake("nothing due");
        next.takes = 2;
        let outcome = profile.tick_with(&seat.profile_path, &mut store, next, None, &mut pending);
        assert!(pending.is_none());
        assert_eq!(seat.door.told(TAKE).len(), 1);
        if cfg!(target_os = "macos") {
            assert_eq!(outcome, Err(Unavailable));
            assert!(!ran_path.exists());
            assert_eq!(
                store.events().last().unwrap()["outcome"],
                "stopped-before-run"
            );
            return;
        }
        outcome.unwrap();
        assert!(ran_path.exists());
        let last = |kind: &str| store.events().iter().rfind(|e| e["kind"] == kind).unwrap();
        let [intent, won, start] = ["intent", "won", "start"].map(last);
        assert_eq!(intent["due_token"], "tok-race");
        assert_eq!(won["takes"], 2);
        assert_eq!(won["reason"], "an answer in the room");
        assert_eq!(start["requested"], "deep");
        assert_eq!(start["entry"], "deep");
        assert_eq!(start["model"], "model-deep");
        assert_eq!(start["source"], "profile");

        let runner_input: RunnerInput =
            serde_json::from_slice(&fs::read(&input_path).unwrap()).unwrap();
        assert_eq!(runner_input.launch.model.as_deref(), Some("model-deep"));
        assert_eq!(runner_input.turn.task, "an answer in the room");
        assert_eq!(runner_input.turn.thread.as_deref(), Some("root-1"));
        assert_eq!(runner_input.turn.answers.as_deref(), Some("msg-1"));
    }
}

#[cfg(test)]
#[test]
fn harness_hold_serde_and_profile_validation() {
    use hold_defect_tests::Seat;

    use HarnessHold::{Boxed, House};
    use HarnessProtocol::{Antigravity, ClaudeCode};
    assert_eq!(ClaudeCode.wire_name(), "claude-code");
    assert_eq!(Antigravity.wire_name(), "antigravity");
    assert_eq!(HarnessHold::default(), Boxed);
    assert!(serde_json::from_value::<HarnessHold>(json!("other")).is_err());

    let seat = Seat::new("nothing due");
    let mut p = seat.profile.clone();
    assert_eq!(p.harness_hold, Boxed);
    assert!(!p.uses_box());
    for (protocol, hold, boxed) in [
        (ClaudeCode, Boxed, false),
        (ClaudeCode, House, false),
        (Antigravity, Boxed, true),
        (Antigravity, House, false),
    ] {
        p.harness_protocol = protocol;
        p.harness_hold = hold;
        assert_eq!(p.uses_box(), boxed);
        let word = if hold == Boxed { "boxed" } else { "house" };
        assert_eq!(
            serde_json::from_value::<HarnessHold>(json!(word)).unwrap(),
            hold
        );
        assert_eq!(
            json!(p).get("harness_hold"),
            (hold == House).then_some(&json!("house"))
        );
    }

    let mut raw = json!(seat.profile);
    raw["harness_hold"] = json!("house");
    raw["native"] = json!({"ticket":"/tmp/t","resident":"/tmp/r"});
    assert_eq!(seat.read(&raw), Err(InvalidProfile));

    let mut raw = json!(seat.profile);
    raw["harness_protocol"] = json!("antigravity");
    raw["rooms"] = json!({"member":true});
    raw["entries"] = json!([{"name":"run","when":"now","args":["--model","m1"]}]);
    assert_eq!(seat.read(&raw), Err(InvalidProfile));
    raw.as_object_mut().unwrap().remove("entries");
    raw["harness_hold"] = json!("house");
    let ag = seat.read(&raw).unwrap();
    assert_eq!(ag.harness_protocol, Antigravity);
    assert_eq!(ag.harness_hold, House);
    assert!(!ag.uses_box());
    assert_eq!(ag.installed(), Err(InvalidProfile));
    let made = seat.profile.lead_key.with_added_extension("made");
    let original = fs::read_to_string(&made).unwrap();
    fs::write(&made, format!("{original}harness_hold=house")).unwrap();
    assert_eq!(ag.installed(), Err(InvalidProfile));

    let kit = seat.profile.new.join(".mcp.json");
    let mut mcp: Value = serde_json::from_slice(&fs::read(&kit).unwrap()).unwrap();
    for protocol in [None, Some(Antigravity), Some(ClaudeCode)] {
        let env = mcp["mcpServers"]["oneiron"]["env"].as_object_mut().unwrap();
        env.remove("ONEIRON_HARNESS");
        if let Some(name) = protocol {
            env.insert("ONEIRON_HARNESS".into(), json!(name.wire_name()));
        }
        fs::write(&kit, mcp.to_string()).unwrap();
        let is_ag = protocol == Some(Antigravity);
        assert_eq!(
            ag.installed(),
            if is_ag { Ok(()) } else { Err(InvalidProfile) }
        );
        assert_eq!(
            seat.profile.installed(),
            if is_ag { Err(InvalidProfile) } else { Ok(()) }
        );
    }

    let mut raw = json!(seat.profile);
    raw["harness_hold"] = json!("house");
    let cc = seat.read(&raw).unwrap();
    assert_eq!(cc.installed(), Ok(()));
    fs::write(&made, original).unwrap();
    assert_eq!(cc.installed(), Err(InvalidProfile));
}
