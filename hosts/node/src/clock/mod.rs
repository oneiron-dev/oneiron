//! One foreground controller per vault and whole world. The operator quiesces the
//! old loop, reviews the first due reason and fixes HOME before arming. To hand
//! back: pause, wait for cleanup and end, stop this process, then disarm.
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
//! The profile's `harness_protocol` says how its lead's harness is driven:
//! `claude-code` when it says nothing, or `antigravity`, the boxed lead kit
//! (boxed_turn.rs, with the outcomes such a turn can end with). An end whose
//! outcome is `refused` is the provider's refusal for capacity, not the clock's
//! own line of that kind. It adds `reset_ms`, the wall clock from which the input
//! it holds may run again. Until then nothing more is taken. Retry then admits
//! that input under a new session and names the refused one in `of`: no second
//! take, so no second won. Gap and cap do not count the refused start.

mod boxed_turn;
mod guard;
mod record;
mod turn;

pub mod handoff;
pub mod native;
pub mod returns;

use ClockError::{Busy, InvalidProfile, Unavailable};
use core_base::Id;
use core_gate::types::CallId;
use core_rows::scope::Place;
use guard::{Cause, Stage};
use host_door_client::{OwnKey, ask, call_as, fresh_name};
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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const IDLE: Duration = Duration::from_secs(4);
const SECOND: Duration = Duration::from_secs(1);
const READ: &str = "talk.wake.read";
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
}

fn deserialize_entries<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Vec<ModelEntry>>, D::Error> {
    Vec::<ModelEntry>::deserialize(d).map(Some)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub vault: String,
    pub place: Place,
    pub room: String,
    pub lead: String,
    pub carrier: String,
    pub seats: PathBuf,
    #[serde(default)]
    pub receivers: Vec<handoff::Receiver>,
    pub carrier_key: PathBuf,
    pub new: PathBuf,
    pub lead_key: PathBuf,
    #[serde(default)]
    pub program: PathBuf,
    #[serde(default)]
    pub harness: PathBuf,
    #[serde(default, skip_serializing_if = "HarnessProtocol::is_default")]
    pub harness_protocol: HarnessProtocol,
    #[serde(default)]
    pub resume: String,
    pub table: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_entries"
    )]
    pub entries: Option<Vec<ModelEntry>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "native::deserialize_native"
    )]
    pub native: Option<native::NativeReference>,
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

fn id(s: &str) -> bool {
    core_base::hex::decode_vec_any_case(s)
        .and_then(|b| Id::from_stored(&b))
        .is_some_and(|i| i.to_hex() == s)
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
    valid(raw["place"] == json!(p.place) && p.place == Place::whole_world(p.place.world))?;
    valid(
        [&p.vault, &p.room, &p.lead, &p.carrier]
            .into_iter()
            .all(|s| id(s)),
    )?;
    valid(p.lead != p.carrier)?;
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
    fn paths(&self, profile_path: &Path) -> ClockResult<()> {
        for dir in [&self.new, &self.carrier_key, &self.lead_key] {
            valid(dir.is_absolute() && dir.is_dir())?;
        }
        let new = canon_profile(&self.new)?;
        let carrier_key = canon_profile(&self.carrier_key)?;
        let lead_key = canon_profile(&self.lead_key)?;
        valid(!profile_path.starts_with(&new))?;
        valid(disjoint(&carrier_key, &lead_key))?;
        valid(disjoint(&carrier_key, &new) && disjoint(&lead_key, &new))?;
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
        let home = protected_home(&home)?;
        let base = home.join(".oneiron");
        let root = base.join("clock");
        let state = root.join(&self.vault).join(self.place.world.to_hex());
        for dir in [&self.new, &self.lead_key, &self.carrier_key] {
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
        record::create_dir(&root.join(&self.vault))?;
        Store::open_clock(&root, &self.vault, &self.place.world.to_hex(), &self.room).map_err(|e| {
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
        valid(field("room") == Some(&self.room) && field("person") == Some(person))?;
        valid(place(field("place").ok_or(InvalidProfile)?)? == self.place)?;
        if role == "carrier" {
            valid(json(field("key").ok_or(InvalidProfile)?)? == json!(signer.public()))?;
        } else {
            match (field("table"), self.table.as_deref()) {
                (None, None) => {}
                (Some(a), Some(b)) => valid(place(a)? == place(b)?)?,
                _ => return Err(InvalidProfile),
            }
            if let Some(dir) = field("new_seat") {
                valid(canon_profile(Path::new(dir))? == canon_profile(&self.new)?)?;
            }
        }
        Ok(company.to_owned())
    }

    fn installed(&self) -> ClockResult<()> {
        let lead_signer = OwnKey::open(&self.lead_key).map_err(|_| InvalidProfile)?;
        let carrier_signer = OwnKey::open(&self.carrier_key).map_err(|_| InvalidProfile)?;
        valid(lead_signer.public() != carrier_signer.public())?;
        let lead = self.made(&self.lead_key, &self.lead, "lead")?;
        let carrier = self.made(&self.carrier_key, &self.carrier, "carrier")?;
        valid(lead == carrier)?;
        if self.native.is_some() {
            return native::installed(self);
        }
        turn::preflight(&self.program, &self.harness, &self.resume).map_err(|_| InvalidProfile)?;
        if self.harness_protocol == HarnessProtocol::Antigravity {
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
        )
        .map_err(|_| InvalidProfile)
    }

    fn prove_lead(&self) -> ClockResult<bool> {
        let probe = ask(&self.seats, "call", &json!({}))?;
        valid(probe["error"]["data"]["word"] == "host.door_not_the_owners_side")?;
        let status = ask(&self.seats, "status", &json!({}))?;
        valid(status["result"]["vault"] == self.vault)?;
        if self.native.is_some() {
            native::check_grants(self)?;
        }
        let name = fresh_name();
        let args = json!({"room":self.room,"after":null,"rows":1});
        let reply = self.call(&self.lead_key, "talk.read.room", args, &name)?;
        if reply["result"]["answer"] != "done" {
            check_refusal_actor(&reply, &self.lead)?;
            return Ok(false);
        }
        let r = &reply["result"]["receipt"];
        let call = CallId::of(&[name.as_bytes()]);
        valid(
            r["actor"] == json!({"kind":"Person","id":self.lead})
                && r["verb"] == "talk.read.room"
                && r["place"] == json!(self.place)
                && r["call"] == call.id().to_hex(),
        )?;
        Ok(true)
    }

    fn call(&self, key: &Path, verb: &str, args: Value, name: &str) -> ClockResult<Value> {
        let params = json!({"place":self.place,"verb":verb,"args":args,"call":name});
        let key = OwnKey::open(key).map_err(|_| InvalidProfile)?;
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

#[derive(Deserialize)]
struct Wake {
    line: String,
    taken: bool,
    takes: u64,
    #[serde(rename = "rows")]
    _rows: u64,
    clock: Option<Control>,
    #[serde(default)]
    entry: Option<String>,
}

impl Wake {
    fn live(&self) -> Option<&Control> {
        let c = self.clock.as_ref()?;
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
        let reason = self.due()?.to_owned();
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
            due_token: c.due_token.clone()?,
            reason,
            prior_takes: self.takes,
            gap_s: c.gap_s,
            per_hour: c.per_hour,
            busy,
        })
    }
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
        args
    }

    fn wake(&self, verb: &str, name: &str, expect_entry: Option<&str>) -> ClockResult<Reply> {
        let args = self.wake_args(expect_entry);
        let reply = self.call(&self.carrier_key, verb, args, name)?;
        let result = &reply["result"];
        if reply.get("error").is_some() && reply.get("result").is_some() {
            return Ok(Reply::Uncertain);
        }
        if reply["error"]["data"]["word"].is_string() {
            check_refusal_actor(&reply, &self.carrier)?;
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
        if prove && !self.prove_lead()? {
            return Ok(None);
        }
        match self.wake(READ, &fresh_name(), None)? {
            Reply::Done(w, _) if !w.taken => Ok(Some(w)),
            _ => Ok(None),
        }
    }

    // A slow challenge, filesystem or answer must never hold the watcher's stop path.
    // Late read replies have no consumer and cannot subsequently grant permission.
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
        let p = self.clone();
        let (tx, rx) = mpsc::channel();
        thread::Builder::new().spawn(move || {
            let _ = tx.send(p.prove_lead());
        })?;
        match rx.recv_timeout(timeout) {
            Ok(Err(InvalidProfile)) => Err(InvalidProfile),
            Ok(Ok(ok)) => Ok(ok),
            _ => Ok(false),
        }
    }

    fn continuing(&self, c: &Control) -> Option<Wake> {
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

#[cfg(not(target_os = "linux"))]
fn time() -> io::Result<Time> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "clock requires Linux",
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
        store.recover(None)?;
        boxed_turn::tidy_last(self, &store);
        let mut arming = true;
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
                if !stopping() {
                    handoff::sweep(self, &store, &read)?;
                    self.tick_with(profile_arg, &mut store, read, host.as_deref_mut())?;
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
        self.tick_with(profile_arg, store, read, None)
    }

    fn tick_with(
        &self,
        profile_arg: &Path,
        store: &mut Store,
        read: Wake,
        host: Option<&mut native::NativeHost<'_>>,
    ) -> ClockResult<()> {
        // What this lead is already owed comes before anything new, and holds it back.
        if self.native.is_none()
            && let Some(held) = store.held(&self.lead)?
        {
            return self.retry(profile_arg, store, &read, &held);
        }
        let Some(original) = read.live().filter(|_| read.due().is_some()) else {
            return Ok(());
        };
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
        match self.prove_lead_within(SECOND) {
            Ok(true) => {}
            Ok(false) | Err(InvalidProfile) => return Ok(()),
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
        match self.wake(TAKE, &req.call, expected_entry) {
            Ok(Reply::Refused) => lost(store),
            Ok(Reply::Done(w, _)) if !w.taken && w.takes >= req.prior_takes => lost(store),
            Ok(Reply::Done(w, receipt))
                if w.taken
                    && w.takes == req.prior_takes + 1
                    && w.entry.as_deref() == expected_entry =>
            {
                self.winner_with(profile_arg, store, req, c, w, receipt, host)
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
        host: Option<&mut native::NativeHost<'_>>,
    ) -> ClockResult<()> {
        let Some(reason) = w
            .line
            .strip_prefix("taken: ")
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
        else {
            store.recover(None)?;
            return Ok(());
        };
        // A room answer can supersede a timer between read and take. The take
        // alone says which reason actually won; the original stop still vetoes it.
        store.won(&req.session, w.takes, &receipt, &reason)?;
        if stopping()
            || w.live()
                .is_none_or(|now| now.stop_revision != c.stop_revision)
        {
            store.close(&req.session, "stopped-before-run", None, None, None)?;
            return Ok(());
        }
        let mut resolved = resolve_entry(self.entries.as_deref(), w.entry);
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
        let scope = self.validated_scope.as_ref().ok_or(InvalidProfile)?;
        let holds = scope.outstanding(store.events()).map_err(|_| Unavailable)?;
        let line = |hold: &returns::CarryHold| format!("Carrying held: cap ({})", hold.suspension);
        Ok(holds.iter().map(line).collect())
    }

    fn turn(&self, session: &str, task: &str) -> turn::Turn {
        turn::Turn {
            program: self.program.clone(),
            harness: self.harness.clone(),
            new: self.new.clone(),
            seats: self.seats.clone(),
            lead_key: self.lead_key.clone(),
            place: json!(self.place).to_string(),
            room: self.room.clone(),
            lead: self.lead.clone(),
            resume: self.resume.clone(),
            session: session.into(),
            task: task.into(),
            table: self.table.clone(),
        }
    }

    fn spec(
        &self,
        profile_arg: &Path,
        session: &str,
        deadline_s: u64,
        reason: &str,
        resolved: &ResolvedEntry,
    ) -> ClockResult<guard::Spec> {
        let payload = RunnerInput {
            harness_protocol: self.harness_protocol,
            turn: self.turn(session, reason),
            launch: turn::TurnLaunch {
                model: resolved.start.model.clone(),
                opening_lines: resolved.opening_lines.clone(),
            },
        };
        let mut args: Vec<std::ffi::OsString> = env::args_os().skip(1).collect();
        let program = if args.len() == 3 && args[0] == "host" && args[1] == "clock" {
            env::current_exe()?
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
            cwd: self.new.clone(),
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
        self.run_within(profile_arg, store, req, c, reason, resolved, SECOND)
    }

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
        };
        let mut start = None;
        let mut released = false;
        let mut failure = None;
        let outcome = thread::scope(|scope| {
            let (send, recv) = mpsc::channel();
            let worker = scope.spawn(|| watch.monitor(recv));
            let mut permit = |stage| {
                let checked = Instant::now();
                self.continuing(c)?;
                if stage == Stage::Release {
                    let at = Instant::now();
                    if let Err(e) = watch.start(&req.session, &resolved.start, at) {
                        failure = Some(e);
                        return None;
                    }
                    start = Some(at);
                    if checked.elapsed() >= release_budget {
                        return None;
                    }
                    send.send(at).ok()?;
                    released = true;
                }
                start
            };
            let result = guard::supervise(spec, slot, &mut permit, &|| watch.stop());
            drop(send);
            worker.join().unwrap()?;
            result
        });
        let boxed = self.harness_protocol == HarnessProtocol::Antigravity;
        if boxed {
            boxed_turn::tidy(&self.lead_key, &req.session);
        }
        if let Some(err) = failure {
            return Err(err.into());
        }
        let store = watch.store.into_inner().unwrap();
        if !released {
            store.close(&req.session, "stopped-before-run", None, None, None)?;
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
            return boxed_turn::finish(self, store, c, &req.session, outcome);
        }
        let swept = handoff::after_turn(self, store, c);
        finish(store, &req.session, outcome)?;
        swept
    }
}

// The guard samples only a latch and a short-held expiry, never waiting on the
// door, a hook, or the journal. Only the release gate may write a start.
struct Watch<'a> {
    p: &'a Profile,
    c: &'a Control,
    store: Mutex<&'a mut Store>,
    expires: Mutex<Option<Instant>>,
    cancelled: AtomicBool,
}

struct ResolvedEntry {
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

fn pick_from_list<'a>(
    list: &'a [ModelEntry],
    requested: Option<&str>,
) -> (&'a ModelEntry, Option<&'static str>) {
    match requested {
        None => (&list[0], None),
        Some("") => (&list[0], Some("invalid-entry")),
        Some(name) => list
            .iter()
            .find(|item| item.name == name)
            .map_or((&list[0], Some("entry-not-listed")), |found| (found, None)),
    }
}

fn legacy_default_reason(requested: Option<&str>) -> Option<&'static str> {
    match requested {
        None => None,
        Some("") => Some("invalid-entry"),
        Some(_) => Some("entry-not-listed"),
    }
}

fn resolve_entry(entries: Option<&[ModelEntry]>, requested: Option<String>) -> ResolvedEntry {
    let mut opening_lines = Vec::new();
    let (entry, model, default_reason) = match entries {
        Some(list) => {
            opening_lines.extend(
                list.iter()
                    .map(|item| format!("Wake entry {}: {}", item.name, item.when)),
            );
            let (chosen, reason) = pick_from_list(list, requested.as_deref());
            (
                Some(chosen.name.clone()),
                Some(chosen.args[1].clone()),
                reason,
            )
        }
        None => (None, None, legacy_default_reason(requested.as_deref())),
    };
    if let (Some(_), Some(req)) = (default_reason, requested.as_deref()) {
        opening_lines.push(default_notice(req, entry.as_deref()));
    }
    ResolvedEntry {
        start: StartEntry {
            requested,
            entry,
            model,
            default_reason: default_reason.map(str::to_owned),
        },
        opening_lines,
    }
}

#[derive(Serialize, Deserialize)]
struct RunnerInput {
    harness_protocol: HarnessProtocol,
    turn: turn::Turn,
    launch: turn::TurnLaunch,
}

impl Watch<'_> {
    fn start(&self, session: &str, choice: &StartEntry, at: Instant) -> io::Result<()> {
        self.store
            .lock()
            .unwrap()
            .start_with(session, time()?, choice)?;
        *self.expires.lock().unwrap() = Some(at + 2 * SECOND);
        Ok(())
    }

    fn stop(&self) -> bool {
        stopping()
            || self.cancelled.load(Ordering::Acquire)
            || self
                .expires
                .lock()
                .unwrap()
                .is_some_and(|end| Instant::now() >= end)
    }

    fn monitor(&self, recv: mpsc::Receiver<Instant>) -> io::Result<()> {
        let Ok(start) = recv.recv() else {
            return Ok(());
        };
        let mut next = start + SECOND;
        while recv.recv_timeout(next.saturating_duration_since(Instant::now()))
            == Err(mpsc::RecvTimeoutError::Timeout)
        {
            if self.stop() {
                break;
            }
            let Some(w) = self.p.continuing(self.c) else {
                break;
            };
            next += SECOND;
            *self.expires.lock().unwrap() = Some(next + SECOND);
            if let Some(req) = w.request(self.p, true) {
                let result = time().and_then(|now| self.store.lock().unwrap().admit(&req, now));
                if let Err(e) = result {
                    self.cancelled.store(true, Ordering::Release);
                    return Err(e);
                }
            }
        }
        self.cancelled.store(true, Ordering::Release);
        Ok(())
    }
}

fn finish(store: &mut Store, session: &str, o: guard::Outcome) -> io::Result<()> {
    if o.cause == Cause::Denied && o.status.is_none() {
        return store.close(session, "stopped-before-run", None, None, None);
    }
    let report = serde_json::from_slice::<turn::Outcome>(&o.report).ok();
    let clean = o.status.is_some_and(|s| s.success()) && !o.killed;
    let outcome = match o.cause {
        Cause::Stopped | Cause::Denied => "stopped",
        Cause::Deadline => "deadline",
        Cause::Exited if clean && report.as_ref().is_some_and(turn::Outcome::succeeded) => {
            "complete"
        }
        Cause::Exited => "failed",
    };
    let (code, signal, turn) = match report {
        Some(t) => (t.code, t.signal, t.kept_turn),
        None => (
            o.status.and_then(|s| s.code()),
            o.status.and_then(|s| s.signal()),
            None,
        ),
    };
    store.finish(
        session,
        outcome,
        code,
        signal,
        Some(o.elapsed.as_millis() as u64),
        turn.as_deref(),
    )
}

const RUNNER: &str = "ONEIRON_CLOCK_GATE";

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
    let outcome = match input.harness_protocol {
        HarnessProtocol::ClaudeCode => json!(turn::run_turn_with(turn, launch, &mut allow)),
        HarnessProtocol::Antigravity => json!(boxed_turn::run(turn, launch, &mut allow)),
    };
    serde_json::to_writer(io::stdout(), &outcome)?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn runner() -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "clock runner requires Linux",
    ))
}

fn stopping() -> bool {
    STOP.load(Ordering::Acquire) || native::host_stopping()
}
#[cfg(target_os = "linux")]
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
fn foreground(path: &Path) -> ClockResult<()> {
    if std::process::id() == 2
        && env::var_os(RUNNER).as_deref() == Some("3".as_ref())
        && is_socket_fd(3)
    {
        return Ok(runner()?);
    }
    STOP.store(false, Ordering::Release);
    unsafe extern "C" {
        fn signal(sig: i32, handler: usize) -> usize;
    }
    for sig in [2, 15] {
        // SAFETY: SIGINT and SIGTERM, static C handler with only a lock-free store.
        if unsafe { signal(sig, stop as *const () as usize) } == usize::MAX {
            return Err(Unavailable);
        }
    }
    let profile = read_profile(path)?;
    valid(profile.native.is_none())?;
    profile.serve(path)
}

#[cfg(not(target_os = "linux"))]
fn foreground(_path: &Path) -> ClockResult<()> {
    let _ = runner;
    Err(Unavailable)
}

#[cfg(target_os = "linux")]
fn foreground_native(path: &Path, mut host: native::NativeHost<'_>) -> ClockResult<()> {
    STOP.store(false, Ordering::Release);
    unsafe extern "C" {
        fn signal(sig: i32, handler: usize) -> usize;
    }
    for sig in [2, 15] {
        // SAFETY: SIGINT and SIGTERM, static C handler with only a lock-free store.
        if unsafe { signal(sig, stop as *const () as usize) } == usize::MAX {
            return Err(Unavailable);
        }
    }
    let _stop_guard = native::HostStopGuard::push(host.stop.clone());
    let profile = read_profile(path)?;
    valid(profile.native.is_some() && profile.entries.as_deref().is_some_and(|e| !e.is_empty()))?;
    profile.serve_with(path, Some(&mut host))
}

#[cfg(not(target_os = "linux"))]
fn foreground_native(_path: &Path, _host: native::NativeHost<'_>) -> ClockResult<()> {
    Err(Unavailable)
}

pub fn main(args: &[&str]) -> ExitCode {
    let (code, word) = match args {
        [path] if !path.starts_with('-') => match foreground(Path::new(path)) {
            Ok(()) => return ExitCode::SUCCESS,
            Err(InvalidProfile) => (2, "clock.invalid_profile"),
            Err(Busy) => (1, "clock.busy"),
            Err(Unavailable) => (1, "clock.unavailable"),
        },
        _ => (2, "usage: oneiron host clock PROFILE"),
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
mod entry_tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    fn entry(name: &str, when: &str, model: &str) -> ModelEntry {
        ModelEntry {
            name: name.into(),
            when: when.into(),
            args: ["--model".into(), model.into()],
        }
    }

    #[test]
    fn resolve_entry_covers_all_list_and_legacy_cases() {
        let list = vec![
            entry("run", "execute", "fixture-slate"),
            entry("plan", "decide", "fixture-amber"),
        ];

        // 1. List, unnamed -> first entry, no notice, no default_reason.
        let r = resolve_entry(Some(&list), None);
        assert_eq!(r.start.requested, None);
        assert_eq!(r.start.entry.as_deref(), Some("run"));
        assert_eq!(r.start.model.as_deref(), Some("fixture-slate"));
        assert_eq!(r.start.default_reason, None);
        assert_eq!(
            r.opening_lines,
            vec!["Wake entry run: execute", "Wake entry plan: decide"]
        );

        // 2. List, listed -> matched entry, no notice.
        let r = resolve_entry(Some(&list), Some("plan".into()));
        assert_eq!(r.start.requested.as_deref(), Some("plan"));
        assert_eq!(r.start.entry.as_deref(), Some("plan"));
        assert_eq!(r.start.model.as_deref(), Some("fixture-amber"));
        assert_eq!(r.start.default_reason, None);
        assert_eq!(
            r.opening_lines,
            vec!["Wake entry run: execute", "Wake entry plan: decide"]
        );

        // 3. List, case-sensitive miss -> first entry, entry-not-listed, notice.
        for miss in ["plam", "Plan", "RUN"] {
            let r = resolve_entry(Some(&list), Some(miss.into()));
            assert_eq!(r.start.requested.as_deref(), Some(miss));
            assert_eq!(r.start.entry.as_deref(), Some("run"));
            assert_eq!(r.start.model.as_deref(), Some("fixture-slate"));
            assert_eq!(r.start.default_reason.as_deref(), Some("entry-not-listed"));
            assert_eq!(
                r.opening_lines,
                vec![
                    "Wake entry run: execute".to_owned(),
                    "Wake entry plan: decide".to_owned(),
                    format!("Wake entry \"{miss}\" is not on your list; running \"run\"."),
                ]
            );
        }

        // 4. List, empty invalid marker -> first entry, invalid-entry, <invalid> notice.
        let r = resolve_entry(Some(&list), Some(String::new()));
        assert_eq!(r.start.requested.as_deref(), Some(""));
        assert_eq!(r.start.entry.as_deref(), Some("run"));
        assert_eq!(r.start.model.as_deref(), Some("fixture-slate"));
        assert_eq!(r.start.default_reason.as_deref(), Some("invalid-entry"));
        assert_eq!(
            r.opening_lines,
            vec![
                "Wake entry run: execute",
                "Wake entry plan: decide",
                "Wake entry <invalid> is not on your list; running \"run\".",
            ]
        );

        // 5. Legacy (no list), unnamed -> null entry/model/reason, no opening lines.
        let r = resolve_entry(None, None);
        assert_eq!(r.start.requested, None);
        assert_eq!(r.start.entry, None);
        assert_eq!(r.start.model, None);
        assert_eq!(r.start.default_reason, None);
        assert!(r.opening_lines.is_empty());

        // 6. Legacy, named -> null entry/model, entry-not-listed, legacy notice, no menu lines.
        let r = resolve_entry(None, Some("plam".into()));
        assert_eq!(r.start.requested.as_deref(), Some("plam"));
        assert_eq!(r.start.entry, None);
        assert_eq!(r.start.model, None);
        assert_eq!(r.start.default_reason.as_deref(), Some("entry-not-listed"));
        assert_eq!(
            r.opening_lines,
            vec![
                "Wake entry \"plam\" is not on your list; running the usual command (no entries)."
            ]
        );

        // 7. Legacy, invalid marker -> null entry/model, invalid-entry, legacy <invalid> notice.
        let r = resolve_entry(None, Some(String::new()));
        assert_eq!(r.start.requested.as_deref(), Some(""));
        assert_eq!(r.start.entry, None);
        assert_eq!(r.start.model, None);
        assert_eq!(r.start.default_reason.as_deref(), Some("invalid-entry"));
        assert_eq!(
            r.opening_lines,
            vec![
                "Wake entry <invalid> is not on your list; running the usual command (no entries)."
            ]
        );
    }

    #[test]
    fn read_profile_validates_entries_strictly() {
        let dir = PathBuf::from(format!(
            "/tmp/clock-entry-test-{}",
            host_door_client::fresh_name()
        ));
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        for sub in ["new", "lead_key", "carrier_key"] {
            let p = dir.join(sub);
            fs::create_dir_all(&p).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
        }
        for bin in ["program", "harness"] {
            let p = dir.join(bin);
            fs::write(&p, b"#!/bin/sh\nexit 0\n").unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let sock = dir.join("seats.sock");
        let _listener = UnixListener::bind(&sock).unwrap();

        let hex = |b: u8| {
            let mut raw = [b; 33];
            raw[0] = 1;
            Id::from_stored(&raw).unwrap().to_hex()
        };
        let world = hex(0x11);
        let base = json!({
            "vault": hex(0x01),
            "place": {"world": world, "facet": "Whole", "relationship": "Whole", "project": "Whole"},
            "room": hex(0x02),
            "lead": hex(0x03),
            "carrier": hex(0x04),
            "seats": sock,
            "carrier_key": dir.join("carrier_key"),
            "new": dir.join("new"),
            "lead_key": dir.join("lead_key"),
            "program": dir.join("program"),
            "harness": dir.join("harness"),
            "resume": "fixed-resume-id",
        });

        let write_and_read = |name: &str, body: &str| {
            let p = dir.join(name);
            fs::write(&p, body).unwrap();
            fs::set_permissions(&p, fs::Permissions::from_mode(0o600)).unwrap();
            read_profile(&p)
        };

        // Absent entries -> legacy None.
        let legacy = write_and_read("legacy.json", &base.to_string()).unwrap();
        assert_eq!(legacy.entries, None);
        // Serializing a legacy profile omits entries and reads back cleanly.
        let rt =
            write_and_read("legacy_rt.json", &serde_json::to_string(&legacy).unwrap()).unwrap();
        assert_eq!(rt.entries, None);

        // Valid entries list (including case-distinct names and allowed punctuation).
        let mut ok = base.clone();
        ok["entries"] = json!([
            {"name": "run", "when": "execute", "args": ["--model", "fixture-slate"]},
            {"name": "Plan_2.0-fast", "when": "decide carefully", "args": ["--model", "fixture-amber"]},
        ]);
        let parsed = write_and_read("ok.json", &ok.to_string()).unwrap();
        assert_eq!(parsed.entries.as_ref().unwrap().len(), 2);

        // Explicit null entries -> InvalidProfile.
        let mut null_entries = base.clone();
        null_entries["entries"] = Value::Null;
        assert_eq!(
            write_and_read("null.json", &null_entries.to_string()),
            Err(InvalidProfile)
        );

        // Empty list -> InvalidProfile.
        let mut empty = base.clone();
        empty["entries"] = json!([]);
        assert_eq!(
            write_and_read("empty.json", &empty.to_string()),
            Err(InvalidProfile)
        );

        let bad_cases = [
            // Extra key in entry
            json!([{"name": "run", "when": "go", "args": ["--model", "m"], "extra": 1}]),
            // Duplicate names
            json!([
                {"name": "run", "when": "go", "args": ["--model", "m1"]},
                {"name": "run", "when": "alt", "args": ["--model", "m2"]},
            ]),
            // Bad entry names
            json!([{"name": "", "when": "go", "args": ["--model", "m"]}]),
            json!([{"name": "-run", "when": "go", "args": ["--model", "m"]}]),
            json!([{"name": ".run", "when": "go", "args": ["--model", "m"]}]),
            json!([{"name": "_run", "when": "go", "args": ["--model", "m"]}]),
            json!([{"name": "run fast", "when": "go", "args": ["--model", "m"]}]),
            json!([{"name": "run:1", "when": "go", "args": ["--model", "m"]}]),
            // Bad when lines
            json!([{"name": "run", "when": "", "args": ["--model", "m"]}]),
            json!([{"name": "run", "when": "   ", "args": ["--model", "m"]}]),
            json!([{"name": "run", "when": "line1\nline2", "args": ["--model", "m"]}]),
            json!([{"name": "run", "when": "line1\rline2", "args": ["--model", "m"]}]),
            json!([{"name": "run", "when": "bad\tline", "args": ["--model", "m"]}]),
            // Bad args shape / flag / model id
            json!([{"name": "run", "when": "go", "args": ["--model"]}]),
            json!([{"name": "run", "when": "go", "args": ["--model", "m", "--extra"]}]),
            json!([{"name": "run", "when": "go", "args": ["-m", "m"]}]),
            json!([{"name": "run", "when": "go", "args": ["--model", ""]}]),
            json!([{"name": "run", "when": "go", "args": ["--model", "   "]}]),
            json!([{"name": "run", "when": "go", "args": ["--model", "-bad"]}]),
            json!([{"name": "run", "when": "go", "args": ["--model", "--danger"]}]),
            json!([{"name": "run", "when": "go", "args": ["--model", "a b"]}]),
            json!([{"name": "run", "when": "go", "args": ["--model", "a\nb"]}]),
        ];
        for (i, entries) in bad_cases.into_iter().enumerate() {
            let mut bad = base.clone();
            bad["entries"] = entries;
            assert_eq!(
                write_and_read(&format!("bad_{i}.json"), &bad.to_string()),
                Err(InvalidProfile),
                "bad case {i} should fail"
            );
        }

        // Duplicate JSON key inside entry object -> InvalidProfile.
        let mut dup = base.to_string();
        dup.pop();
        dup.push_str(
            r#","entries":[{"name":"run","name":"plan","when":"go","args":["--model","m"]}]}"#,
        );
        assert_eq!(write_and_read("dup.json", &dup), Err(InvalidProfile));

        fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod hold_defect_tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    fn test_id(b: u8) -> String {
        let mut raw = [b; 33];
        raw[0] = 1;
        Id::from_stored(&raw).unwrap().to_hex()
    }

    struct MockDoor {
        stop: Arc<AtomicBool>,
        takes: Arc<AtomicUsize>,
        handle: Option<thread::JoinHandle<()>>,
        sock: PathBuf,
    }

    impl MockDoor {
        fn start(
            sock: PathBuf,
            carrier: String,
            place: Place,
            reply_line: Arc<Mutex<String>>,
        ) -> Self {
            let listener = UnixListener::bind(&sock).unwrap();
            listener.set_nonblocking(true).unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let takes = Arc::new(AtomicUsize::new(0));
            let stop_c = stop.clone();
            let takes_c = takes.clone();
            let receipt_id = test_id(0x77);
            let machine_id = test_id(0x88);
            let handle = thread::spawn(move || {
                while !stop_c.load(Ordering::Acquire) {
                    let Ok((mut stream, _)) = listener.accept() else {
                        thread::sleep(Duration::from_millis(5));
                        continue;
                    };
                    let _ = stream.set_nonblocking(false);
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    while reader.read_line(&mut line).unwrap_or(0) > 0 {
                        let req: Value = serde_json::from_str(&line).unwrap();
                        line.clear();
                        let id = req["id"].clone();
                        let method = req["method"].as_str().unwrap_or("");
                        let resp = if method == "challenge" {
                            json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "challenge": {
                                        "vault": null,
                                        "machine": machine_id,
                                        "nonce": vec![0u8; 32],
                                        "at": 1
                                    }
                                }
                            })
                        } else if method == "call" {
                            let params = &req["params"];
                            let verb = params["verb"].as_str().unwrap_or("");
                            let call_name = params["call"].as_str().unwrap_or("");
                            let call_id = CallId::of(&[call_name.as_bytes()]).id().to_hex();
                            if verb == TAKE {
                                takes_c.fetch_add(1, Ordering::AcqRel);
                            }
                            let wake_line = reply_line.lock().unwrap().clone();
                            let due_token = wake_line
                                .strip_prefix("due now: ")
                                .filter(|s| !s.trim().is_empty())
                                .map(|_| json!("tok-1"))
                                .unwrap_or(Value::Null);
                            json!({
                                "jsonrpc": "2.0",
                                "id": id,
                                "result": {
                                    "answer": "done",
                                    "receipt": {
                                        "id": receipt_id,
                                        "actor": {"kind": "Person", "id": carrier},
                                        "verb": verb,
                                        "place": place,
                                        "call": call_id
                                    },
                                    "output": {
                                        "line": wake_line,
                                        "taken": false,
                                        "takes": 0,
                                        "rows": 1,
                                        "clock": {
                                            "gap_s": 1,
                                            "per_hour": 10,
                                            "deadline_s": 30,
                                            "stop_revision": "rev-1",
                                            "due_token": due_token
                                        }
                                    }
                                }
                            })
                        } else {
                            json!({"jsonrpc": "2.0", "id": id, "result": {}})
                        };
                        let _ = writeln!(stream, "{resp}");
                        let _ = stream.flush();
                    }
                }
            });
            Self {
                stop,
                takes,
                handle: Some(handle),
                sock,
            }
        }
    }

    impl Drop for MockDoor {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            let _ = std::os::unix::net::UnixStream::connect(&self.sock);
            if let Some(h) = self.handle.take() {
                let _ = h.join();
            }
        }
    }

    struct ProvisionedFixture {
        dir: tempfile::TempDir,
        profile_path: PathBuf,
        profile: Profile,
        lead_made: PathBuf,
        carrier_made: PathBuf,
        sentinel: PathBuf,
        reply_line: Arc<Mutex<String>>,
        door: MockDoor,
    }

    impl ProvisionedFixture {
        fn new(initial_line: &str) -> Self {
            let dir = tempfile::tempdir().unwrap();
            let d = dir.path();
            fs::set_permissions(d, fs::Permissions::from_mode(0o700)).unwrap();
            let new_dir = d.join("new");
            fs::create_dir(&new_dir).unwrap();
            fs::set_permissions(&new_dir, fs::Permissions::from_mode(0o700)).unwrap();

            let lead_key = d.join("lead-P");
            let carrier_key = d.join("carrier-P");
            let _lead_own = OwnKey::make(&lead_key).unwrap();
            let carrier_own = OwnKey::make(&carrier_key).unwrap();

            let sentinel = d.join("runner-invoked");
            let program = d.join("program");
            fs::write(
                &program,
                format!("#!/bin/sh\ntouch {}\nexit 0\n", sentinel.display()),
            )
            .unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
            let harness = d.join("harness");
            fs::write(&harness, "#!/bin/sh\nexit 0\n").unwrap();
            fs::set_permissions(&harness, fs::Permissions::from_mode(0o700)).unwrap();

            let vault = test_id(0x01);
            let world = Id::from_stored(&{
                let mut raw = [0x11; 33];
                raw[0] = 1;
                raw
            })
            .unwrap();
            let place = Place::whole_world(world);
            let room = test_id(0x02);
            let lead = test_id(0x03);
            let carrier = test_id(0x04);
            let seats = d.join("seats.sock");

            let reply_line = Arc::new(Mutex::new(initial_line.to_owned()));
            let door = MockDoor::start(seats.clone(), carrier.clone(), place, reply_line.clone());

            let mcp = json!({
                "mcpServers": {
                    "oneiron": {
                        "command": program,
                        "args": ["--as", lead_key, "mcp"],
                        "env": {
                            "ONEIRON_DOOR": seats,
                            "ONEIRON_PLACE": json!(place).to_string(),
                            "ONEIRON_ROOM": room,
                            "ONEIRON_HARNESS": "claude-code",
                            "ONEIRON_MODEL": "unknown"
                        }
                    }
                }
            });
            fs::write(new_dir.join(".mcp.json"), mcp.to_string()).unwrap();

            let lead_made = lead_key.with_added_extension("made");
            fs::write(
                &lead_made,
                format!(
                    "company=P\nroom={room}\nperson={lead}\nplace={}\nnew_seat={}\n",
                    json!(place),
                    new_dir.display()
                ),
            )
            .unwrap();
            let carrier_made = carrier_key.with_added_extension("made");
            fs::write(
                &carrier_made,
                format!(
                    "company=P\nroom={room}\nperson={carrier}\nplace={}\nkey={}\n",
                    json!(place),
                    json!(carrier_own.public())
                ),
            )
            .unwrap();

            let profile_json = json!({
                "vault": vault,
                "place": place,
                "room": room,
                "lead": lead,
                "carrier": carrier,
                "seats": seats,
                "carrier_key": carrier_key,
                "new": new_dir,
                "lead_key": lead_key,
                "program": program,
                "harness": harness,
                "resume": "fixed-session"
            });
            let profile_path = d.join("profile.json");
            fs::write(&profile_path, profile_json.to_string()).unwrap();
            fs::set_permissions(&profile_path, fs::Permissions::from_mode(0o600)).unwrap();
            let profile = read_profile(&profile_path).unwrap();

            Self {
                dir,
                profile_path,
                profile,
                lead_made,
                carrier_made,
                sentinel,
                reply_line,
                door,
            }
        }
    }

    fn sample_control(due_token: Option<&str>) -> Control {
        Control {
            gap_s: 1,
            per_hour: 10,
            deadline_s: 30,
            stop_revision: "rev-1".into(),
            due_token: due_token.map(str::to_owned),
        }
    }

    fn sample_wake(line: &str, taken: bool, due_token: Option<&str>) -> Wake {
        Wake {
            line: line.into(),
            taken,
            takes: 0,
            _rows: 1,
            clock: Some(sample_control(due_token)),
            entry: None,
        }
    }

    #[test]
    fn missing_provisioning_records_block_installed_admission_and_take() {
        let f = ProvisionedFixture::new("due now: check the ledger");
        assert_eq!(f.profile.installed(), Ok(()));

        let store_root = f.dir.path().join("store");
        fs::create_dir(&store_root).unwrap();
        fs::set_permissions(&store_root, fs::Permissions::from_mode(0o700)).unwrap();
        let mut store =
            Store::open(&store_root, &f.profile.vault, &f.profile.place.world.to_hex()).unwrap();

        let lead_saved = fs::read_to_string(&f.lead_made).unwrap();
        let carrier_saved = fs::read_to_string(&f.carrier_made).unwrap();

        // Removing carrier-P.made without a .removed marker must block installed(), read(),
        // tick() admission, and wake(TAKE, ...).
        fs::remove_file(&f.carrier_made).unwrap();
        assert_eq!(f.profile.installed(), Err(InvalidProfile));
        assert!(matches!(f.profile.read(false), Err(InvalidProfile)));
        let due_wake = sample_wake("due now: check the ledger", false, Some("tok-1"));
        f.profile
            .tick(&f.profile_path, &mut store, due_wake)
            .unwrap();
        assert!(
            store.events().is_empty(),
            "must not admit when carrier-P.made is absent"
        );
        assert_eq!(f.door.takes.load(Ordering::Acquire), 0);

        // Removing both records without .removed must also block installed(), admission, and take.
        fs::remove_file(&f.lead_made).unwrap();
        assert_eq!(f.profile.installed(), Err(InvalidProfile));
        let due_wake = sample_wake("due now: check the ledger", false, Some("tok-1"));
        f.profile
            .tick(&f.profile_path, &mut store, due_wake)
            .unwrap();
        assert!(
            store.events().is_empty(),
            "must not admit when both .made records are absent"
        );
        assert_eq!(f.door.takes.load(Ordering::Acquire), 0);

        // Restoring only carrier-P.made (lead-P.made still absent) must still refuse.
        fs::write(&f.carrier_made, &carrier_saved).unwrap();
        assert_eq!(f.profile.installed(), Err(InvalidProfile));

        // Direct take() with missing lead-P.made must close intent as no-take without calling TAKE.
        let due_wake = sample_wake("due now: check the ledger", false, Some("tok-1"));
        let req = due_wake.request(&f.profile, false).unwrap();
        let c = sample_control(Some("tok-1"));
        assert_eq!(store.admit(&req, time().unwrap()).unwrap(), Decision::Admit);
        f.profile
            .take(&f.profile_path, &mut store, &req, &c, None, Instant::now())
            .unwrap();
        assert_eq!(f.door.takes.load(Ordering::Acquire), 0);
        assert_eq!(store.events().last().unwrap()["outcome"], "no-take");

        // Restoring both records restores installed().
        fs::write(&f.lead_made, &lead_saved).unwrap();
        assert_eq!(f.profile.installed(), Ok(()));
    }

    #[test]
    fn malformed_quiet_answers_fail_closed_and_do_not_renew_watch() {
        for bad in [
            "on a turn in the room:",
            "on a turn in the room: ",
            "on a turn in the room:   \t\n",
            "not before 10",
            "not before 10:",
            "not before 10: ",
            "not before 10:   \t\n",
            "not before : check",
            "not before abc: check",
        ] {
            let w = sample_wake(bad, false, None);
            assert!(
                w.live().is_none(),
                "malformed quiet line must be rejected: {bad:?}"
            );
        }
        for good in [
            "nothing due",
            "on a turn in the room: active turn",
            "not before 10: check the ledger",
        ] {
            let w = sample_wake(good, false, None);
            assert!(
                w.live().is_some(),
                "valid quiet line must be accepted: {good:?}"
            );
        }

        let f = ProvisionedFixture::new("on a turn in the room: ");
        let c = sample_control(None);
        assert!(f.profile.continuing(&c).is_none());

        *f.reply_line.lock().unwrap() = "not before 10:   ".into();
        assert!(f.profile.continuing(&c).is_none());

        *f.reply_line.lock().unwrap() = "on a turn in the room: valid reason".into();
        assert!(f.profile.continuing(&c).is_some());

        *f.reply_line.lock().unwrap() = "not before 10: valid reason".into();
        assert!(f.profile.continuing(&c).is_some());

        // Watch::monitor must cancel without renewing expires on a blank-reason quiet answer.
        *f.reply_line.lock().unwrap() = "on a turn in the room: ".into();
        let store_root = f.dir.path().join("watch-store");
        fs::create_dir(&store_root).unwrap();
        fs::set_permissions(&store_root, fs::Permissions::from_mode(0o700)).unwrap();
        let mut store =
            Store::open(&store_root, &f.profile.vault, &f.profile.place.world.to_hex()).unwrap();
        let initial_expiry = Instant::now() + 5 * SECOND;
        let watch = Watch {
            p: &f.profile,
            c: &c,
            store: Mutex::new(&mut store),
            expires: Mutex::new(Some(initial_expiry)),
            cancelled: AtomicBool::new(false),
        };
        let (send, recv) = mpsc::channel();
        // Send a start instant 1s in the past so monitor polls continuing() immediately.
        send.send(Instant::now() - SECOND).unwrap();
        watch.monitor(recv).unwrap();
        assert!(watch.cancelled.load(Ordering::Acquire));
        assert_eq!(*watch.expires.lock().unwrap(), Some(initial_expiry));
    }

    #[test]
    fn denied_release_after_persisted_start_records_stopped_before_run() {
        let f = ProvisionedFixture::new("on a turn in the room: holding");
        let store_root = f.dir.path().join("run-store");
        fs::create_dir(&store_root).unwrap();
        fs::set_permissions(&store_root, fs::Permissions::from_mode(0o700)).unwrap();
        let mut store =
            Store::open(&store_root, &f.profile.vault, &f.profile.place.world.to_hex()).unwrap();

        let due = sample_wake("due now: check the ledger", false, Some("tok-1"));
        let req = due.request(&f.profile, false).unwrap();
        let c = sample_control(Some("tok-1"));
        let resolved = resolve_entry(None, None);

        assert_eq!(store.admit(&req, time().unwrap()).unwrap(), Decision::Admit);
        store
            .won(&req.session, 1, &test_id(0x99), "check the ledger")
            .unwrap();

        // release_budget = ZERO deterministically exceeds the budget after watch.start() persists
        // the start event, denying release before any hook or runner exec.
        f.profile
            .run_within(
                &f.profile_path,
                &mut store,
                &req,
                &c,
                "check the ledger",
                &resolved,
                Duration::ZERO,
            )
            .unwrap();
        assert!(
            !f.sentinel.exists(),
            "denied release must never exec the runner"
        );
        let kinds: Vec<_> = store
            .events()
            .iter()
            .map(|e| e["kind"].as_str().unwrap())
            .collect();
        assert_eq!(kinds, ["intent", "won", "start", "end"]);
        let end = store.events().last().unwrap();
        assert_eq!(end["session"], req.session);
        assert_eq!(end["outcome"], "stopped-before-run");
        assert!(end["code"].is_null() && end["signal"].is_null() && end["elapsed_ms"].is_null());

        // Distinguish pre-exec Denied (status == None -> stopped-before-run) from Exec Denied
        // (status == Some(...) -> stopped) in finish().
        let store_root_2 = f.dir.path().join("finish-store");
        fs::create_dir(&store_root_2).unwrap();
        fs::set_permissions(&store_root_2, fs::Permissions::from_mode(0o700)).unwrap();
        let mut s2 = Store::open(
            &store_root_2,
            &f.profile.vault,
            &f.profile.place.world.to_hex(),
        )
        .unwrap();
        let mut req_pre = due.request(&f.profile, false).unwrap();
        req_pre.gap_s = 1;
        let t0 = Time {
            elapsed_ms: 10_000,
            wall_ms: 10_000,
            boot_id: "b1".into(),
        };
        assert_eq!(s2.admit(&req_pre, t0).unwrap(), Decision::Admit);
        s2.won(&req_pre.session, 1, &test_id(0x91), "r1").unwrap();
        s2.start_with(
            &req_pre.session,
            Time {
                elapsed_ms: 10_010,
                wall_ms: 10_010,
                boot_id: "b1".into(),
            },
            &StartEntry::default(),
        )
        .unwrap();
        finish(
            &mut s2,
            &req_pre.session,
            guard::Outcome {
                status: None,
                elapsed: Duration::ZERO,
                cause: Cause::Denied,
                killed: false,
                report: Vec::new(),
            },
        )
        .unwrap();
        let end_pre = s2.events().last().unwrap();
        assert_eq!(end_pre["outcome"], "stopped-before-run");
        assert!(end_pre["elapsed_ms"].is_null());

        let mut req_exec = due.request(&f.profile, false).unwrap();
        req_exec.prior_takes = 1;
        req_exec.gap_s = 1;
        assert_eq!(
            s2.admit(
                &req_exec,
                Time {
                    elapsed_ms: 20_000,
                    wall_ms: 20_000,
                    boot_id: "b1".into(),
                }
            )
            .unwrap(),
            Decision::Admit
        );
        s2.won(&req_exec.session, 2, &test_id(0x92), "r2").unwrap();
        s2.start_with(
            &req_exec.session,
            Time {
                elapsed_ms: 20_010,
                wall_ms: 20_010,
                boot_id: "b1".into(),
            },
            &StartEntry::default(),
        )
        .unwrap();
        finish(
            &mut s2,
            &req_exec.session,
            guard::Outcome {
                status: Some(std::process::ExitStatus::from_raw(0)),
                elapsed: Duration::from_millis(15),
                cause: Cause::Denied,
                killed: false,
                report: Vec::new(),
            },
        )
        .unwrap();
        let end_exec = s2.events().last().unwrap();
        assert_eq!(end_exec["outcome"], "stopped");
        assert_eq!(end_exec["elapsed_ms"], 15);
    }
}
