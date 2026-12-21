//! Native host wake delivery: frozen protected references, live role-free grant
//! preflight, and one-shot revocable delivery without kit or harness execution.

use super::{
    ClockError::InvalidProfile, ClockResult, Control, Profile, ResolvedEntry, SECOND, STOP, Store,
    canon_profile, check_ancestors, check_refusal_actor, current_euid, disjoint, handoff, id,
    json as parse_json, json_bytes, place, record::Request, stopping, time, valid,
};
use core_base::fingerprint::file_hash;
use core_gate::types::CallId;
use core_rows::scope::Place;
use host_door_client::{OwnKey, fresh_name};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::env;
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const MAX_NATIVE_BYTES: u64 = 64 * 1024;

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
    pub carrier: String,
    pub role: String,
    pub entries: Vec<String>,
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

#[derive(Debug)]
struct PermissionState {
    deadline_at: Instant,
    expires: Mutex<Option<Instant>>,
    cancelled: AtomicBool,
    host_stop: Option<Arc<AtomicBool>>,
}

impl PermissionState {
    fn revoked(&self) -> bool {
        STOP.load(Ordering::Acquire)
            || self
                .host_stop
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Acquire))
            || self.cancelled.load(Ordering::Acquire)
            || self
                .expires
                .lock()
                .unwrap()
                .is_none_or(|end| Instant::now() >= end)
    }

    fn is_live(&self) -> bool {
        !self.revoked() && Instant::now() < self.deadline_at
    }

    fn remaining(&self) -> Duration {
        if self.revoked() {
            Duration::ZERO
        } else {
            self.deadline_at.saturating_duration_since(Instant::now())
        }
    }
}

#[derive(Clone, Debug)]
pub struct Permission {
    state: Arc<PermissionState>,
}

impl Permission {
    pub fn is_live(&self) -> bool {
        self.state.is_live()
    }

    pub fn revoked(&self) -> bool {
        self.state.revoked()
    }

    pub fn remaining(&self) -> Duration {
        self.state.remaining()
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Complete { turn: String },
    Success,
    Stopped,
    Deadline,
    Failed { code: Option<i32> },
}

pub struct NativeHost<'a> {
    pub deliver: &'a mut (dyn FnMut(Delivery) -> Outcome + 'a),
    pub stop: Option<Arc<AtomicBool>>,
}

impl<'a> NativeHost<'a> {
    pub fn new(deliver: &'a mut (dyn FnMut(Delivery) -> Outcome + 'a)) -> Self {
        Self {
            deliver,
            stop: None,
        }
    }

    pub fn with_stop(
        deliver: &'a mut (dyn FnMut(Delivery) -> Outcome + 'a),
        stop: Arc<AtomicBool>,
    ) -> Self {
        Self {
            deliver,
            stop: Some(stop),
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
    let mut roots = vec![
        canon_profile(&p.new)?,
        canon_profile(&p.lead_key)?,
        canon_profile(&p.carrier_key)?,
    ];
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

fn validate_ticket(p: &Profile, bytes: &[u8]) -> ClockResult<()> {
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
    )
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
    check_made_if_present(p)?;
    let roots = forbidden_roots(p)?;
    let ticket = read_protected_file(&reference.ticket, &roots)?;
    let resident = read_protected_file(&reference.resident, &roots)?;
    let mut seen_paths = BTreeSet::new();
    let mut seen_ids = BTreeSet::new();
    valid(seen_paths.insert(ticket.canon.clone()) && seen_ids.insert((ticket.dev, ticket.ino)))?;
    valid(
        seen_paths.insert(resident.canon.clone()) && seen_ids.insert((resident.dev, resident.ino)),
    )?;
    validate_ticket(p, &ticket.bytes)?;
    validate_resident(p, &resident.bytes)?;
    let assignment = match &reference.assignment {
        Some(path) => {
            let file = read_protected_file(path, &roots)?;
            valid(seen_paths.insert(file.canon.clone()) && seen_ids.insert((file.dev, file.ino)))?;
            validate_assignment(p, &file.bytes)?;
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
    }))
}

pub(super) fn check_store_disjoint(p: &Profile, root: &Path, state: &Path) -> ClockResult<()> {
    let Some(pinned) = &p.validated_native else {
        return Err(InvalidProfile);
    };
    for path in std::iter::once(&pinned.ticket_canon)
        .chain(std::iter::once(&pinned.resident_canon))
        .chain(pinned.assignment.as_ref().map(|(p, _, _)| p))
    {
        valid(disjoint(path, root) && disjoint(path, state))?;
    }
    Ok(())
}

pub(super) fn installed(p: &Profile) -> ClockResult<()> {
    let Some(pinned) = &p.validated_native else {
        return Err(InvalidProfile);
    };
    check_made_identities(p)?;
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

pub(super) fn check_grants(p: &Profile) -> ClockResult<()> {
    let name = fresh_name();
    let reply = p.call(&p.lead_key, "grant.show", Value::Null, &name)?;
    if reply["result"]["answer"] != "done" {
        check_refusal_actor(&reply, &p.lead)?;
        return Err(InvalidProfile);
    }
    let r = &reply["result"]["receipt"];
    let call = CallId::of(&[name.as_bytes()]);
    valid(
        r["actor"] == json!({"kind": "Person", "id": p.lead})
            && r["verb"] == "grant.show"
            && r["place"] == json!(p.place)
            && r["call"] == call.id().to_hex(),
    )?;
    let grants = reply["result"]["output"]["grants"]
        .as_array()
        .ok_or(InvalidProfile)?;
    evaluate_grants(grants, &p.lead, &p.carrier, p.place)?;

    let cname = fresh_name();
    let creply = p.call(&p.carrier_key, "grant.show", Value::Null, &cname)?;
    if creply["result"]["answer"] == "done" {
        let cr = &creply["result"]["receipt"];
        let ccall = CallId::of(&[cname.as_bytes()]);
        valid(
            cr["actor"] == json!({"kind": "Person", "id": p.carrier})
                && cr["verb"] == "grant.show"
                && cr["place"] == json!(p.place)
                && cr["call"] == ccall.id().to_hex(),
        )?;
        let cgrants = creply["result"]["output"]["grants"]
            .as_array()
            .ok_or(InvalidProfile)?;
        reject_role_or_vault_grants(cgrants, &p.lead, &p.carrier)?;
    } else {
        check_refusal_actor(&creply, &p.carrier)?;
    }
    Ok(())
}

struct NativeWatch<'a> {
    p: &'a Profile,
    c: &'a Control,
    store: Mutex<&'a mut Store>,
    state: Arc<PermissionState>,
}

impl NativeWatch<'_> {
    fn monitor(&self, recv: mpsc::Receiver<Instant>) -> io::Result<()> {
        let Ok(start) = recv.recv() else {
            return Ok(());
        };
        let mut next = start + SECOND;
        while recv.recv_timeout(next.saturating_duration_since(Instant::now()))
            == Err(mpsc::RecvTimeoutError::Timeout)
        {
            if self.state.revoked() {
                break;
            }
            let Some(w) = self.p.continuing(self.c) else {
                break;
            };
            next += SECOND;
            *self.state.expires.lock().unwrap() = Some(next + SECOND);
            if let Some(req) = w.request(self.p, true) {
                let result = time().and_then(|now| self.store.lock().unwrap().admit(&req, now));
                if let Err(e) = result {
                    self.state.cancelled.store(true, Ordering::Release);
                    return Err(e);
                }
            }
        }
        self.state.cancelled.store(true, Ordering::Release);
        Ok(())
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
        Outcome::Failed { code } => store.finish(session, "failed", code, None, elapsed_ms, None),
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
        SECOND,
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
    let entries = p.entries.as_deref().ok_or(InvalidProfile)?;
    valid(!entries.is_empty())?;
    let entry = resolved.start.entry.clone().ok_or(InvalidProfile)?;
    let model = resolved.start.model.clone().ok_or(InvalidProfile)?;
    let when_lines = entries
        .iter()
        .map(|item| format!("Wake entry {}: {}", item.name, item.when))
        .collect();
    let default_notice = match (
        resolved.start.default_reason.as_deref(),
        resolved.start.requested.as_deref(),
    ) {
        (Some(_), Some(req_name)) => Some(super::default_notice(req_name, Some(&entry))),
        _ => None,
    };
    let deadline = Duration::from_secs(c.deadline_s);
    let host_stop = host.stop.clone();

    let checked = Instant::now();
    if p.continuing(c).is_none() {
        store.close(&req.session, "stopped-before-run", None, None, None)?;
        return Ok(());
    }
    let at = Instant::now();
    store.start_with(&req.session, time()?, &resolved.start)?;
    if checked.elapsed() >= release_budget || stopping() {
        store.close(&req.session, "stopped-before-run", None, None, None)?;
        return Ok(());
    }

    let state = Arc::new(PermissionState {
        deadline_at: at + deadline,
        expires: Mutex::new(Some(at + 2 * SECOND)),
        cancelled: AtomicBool::new(false),
        host_stop: host_stop.clone(),
    });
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
    };

    let watch = NativeWatch {
        p,
        c,
        store: Mutex::new(store),
        state: Arc::clone(&state),
    };
    let (outcome, elapsed, monitor_result) = thread::scope(|scope| {
        let (send, recv) = mpsc::channel();
        let monitor_stop = host_stop.clone();
        let worker = scope.spawn(|| {
            let _guard = HostStopGuard::push(monitor_stop);
            watch.monitor(recv)
        });
        if send.send(at).is_err() {
            state.cancelled.store(true, Ordering::Release);
            drop(send);
            let res = worker.join().unwrap();
            return (None, Duration::ZERO, res);
        }
        let outcome = (host.deliver)(delivery);
        let elapsed = at.elapsed();
        state.cancelled.store(true, Ordering::Release);
        drop(send);
        let res = worker.join().unwrap();
        (Some(outcome), elapsed, res)
    });
    let store = watch.store.into_inner().unwrap();
    if let Err(e) = monitor_result {
        store.recover(None)?;
        return Err(e.into());
    }
    let Some(outcome) = outcome else {
        store.close(&req.session, "stopped-before-run", None, None, None)?;
        return Ok(());
    };
    store.check()?;
    let swept = handoff::after_turn(p, store, c);
    finish_native(store, &req.session, outcome, elapsed)?;
    swept
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::{Id, Purpose};
    use proptest::prelude::*;

    fn test_id(tag: &[u8]) -> Id {
        Id::of(Purpose::new("clock.native.test"), &[tag])
    }

    fn grant_pair(holder: &str, role: Option<&str>, reach: Value, state: &str) -> Value {
        json!([
            {
                "holder": {"kind": "Person", "id": holder},
                "role": role,
                "reach": reach,
            },
            state,
        ])
    }

    proptest! {
        #[test]
        fn grant_preflight_requires_role_free_standing_grants_at_place(
            lead_at_place in any::<bool>(),
            carrier_at_place in any::<bool>(),
            lead_role in any::<bool>(),
            carrier_role in any::<bool>(),
            lead_vault in any::<bool>(),
            carrier_vault in any::<bool>(),
            ended_role in any::<bool>(),
            other_vault_role in any::<bool>(),
        ) {
            let lead = test_id(b"lead").to_hex();
            let carrier = test_id(b"carrier").to_hex();
            let other = test_id(b"other").to_hex();
            let at = Place::whole_world(test_id(b"world"));
            let at_json = json!({"At": at});

            let mut grants = Vec::new();
            if lead_at_place {
                grants.push(grant_pair(&lead, None, at_json.clone(), "Standing"));
            }
            if carrier_at_place {
                grants.push(grant_pair(&carrier, None, at_json.clone(), "Standing"));
            }
            if lead_role {
                grants.push(grant_pair(&lead, Some("member"), at_json.clone(), "Standing"));
            }
            if carrier_role {
                grants.push(grant_pair(&carrier, Some("member"), at_json.clone(), "Standing"));
            }
            if lead_vault {
                grants.push(grant_pair(&lead, None, json!("Vault"), "Standing"));
            }
            if carrier_vault {
                grants.push(grant_pair(&carrier, None, json!("Vault"), "Standing"));
            }
            if ended_role {
                grants.push(grant_pair(&lead, Some("member"), json!("Vault"), "Ended"));
                grants.push(grant_pair(&carrier, Some("member"), json!("Vault"), "Ended"));
            }
            if other_vault_role {
                grants.push(grant_pair(&other, Some("owner"), json!("Vault"), "Standing"));
            }

            let expected_ok = lead_at_place
                && carrier_at_place
                && !lead_role
                && !carrier_role
                && !lead_vault
                && !carrier_vault;
            let got = evaluate_grants(&grants, &lead, &carrier, at);
            prop_assert_eq!(got.is_ok(), expected_ok);
        }

        #[test]
        fn permission_state_obeys_liveness_and_revocation_laws(
            cancelled in any::<bool>(),
            host_stopped in any::<bool>(),
            lease_expired in any::<bool>(),
            deadline_expired in any::<bool>(),
        ) {
            STOP.store(false, Ordering::Release);
            let now = Instant::now();
            let deadline_at = if deadline_expired {
                now - Duration::from_secs(1)
            } else {
                now + Duration::from_secs(30)
            };
            let expires = if lease_expired {
                Some(now - Duration::from_secs(1))
            } else {
                Some(now + Duration::from_secs(30))
            };
            let flag = Arc::new(AtomicBool::new(host_stopped));
            let perm = Permission {
                state: Arc::new(PermissionState {
                    deadline_at,
                    expires: Mutex::new(expires),
                    cancelled: AtomicBool::new(cancelled),
                    host_stop: Some(flag),
                }),
            };
            let expect_revoked = cancelled || host_stopped || lease_expired;
            prop_assert_eq!(perm.revoked(), expect_revoked);
            prop_assert_eq!(perm.is_live(), !expect_revoked && !deadline_expired);
            if expect_revoked || deadline_expired {
                prop_assert_eq!(perm.remaining(), Duration::ZERO);
            } else {
                prop_assert!(perm.remaining() > Duration::ZERO);
            }
        }
    }

    #[test]
    fn native_reference_rejects_explicit_null_assignment() {
        let bad = json!({
            "ticket": "/tmp/t.json",
            "resident": "/tmp/r.json",
            "assignment": null
        });
        assert!(serde_json::from_value::<NativeReference>(bad).is_err());

        let ok = json!({
            "ticket": "/tmp/t.json",
            "resident": "/tmp/r.json"
        });
        let parsed: NativeReference = serde_json::from_value(ok).unwrap();
        assert_eq!(parsed.assignment, None);
        let serialized = serde_json::to_value(&parsed).unwrap();
        assert!(serialized.get("assignment").is_none());
    }
}
