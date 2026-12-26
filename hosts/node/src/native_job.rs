//! Native local box binding, immutable entry pin reservation, dual-authority launch guard,
//! and host-owned bounded request/result exchange records.

use crate::detached::{
    COMPLETE_FILE, Dispatch, Product, Selection, VERDICT_FILE, approved, decode_plan_v1,
    dispatch_matches_ticket, is_plain_rel, product_from_filename, validate_dispatch_shape,
};
use crate::outside::local_scope::{
    LocalScope, UnitSpec, is_plain, read_regular_hash, validate_descriptor,
};
use core_base::fingerprint::{Id, file_hash};
use core_base::hex;
use core_base::register::{Name, Refusal};
use core_gate::host::LocalPort;
use core_gate::words::{INPUT_UNREADABLE, NOT_AVAILABLE_HERE};
use core_pack_api::ContentHash;
use core_rows::scope::{Moment, Place};
use pack_gpu_jobs::forms::{ApprovedAsk, ApprovedOrder, JobTicket, ScopeLaunch, Wait};
use pack_gpu_jobs::ports::APPROVED_ORDER;
use pack_gpu_jobs::purposes::{ATTEMPT_KEY, ORDER_BY_KEY};
use pack_model_routing::forms::{PaidBy, route_name_of};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// Maximum number of host-owned request/result exchange ordinals per bound native attempt.
pub const MAX_EXCHANGE_ORDINALS: u32 = 64;

/// Maximum byte length of one request or result exchange payload.
pub const MAX_EXCHANGE_BYTES: usize = 65_536;

const NATIVE_STATE_VERSION: u32 = 1;
const NATIVE_STATE_FILE: &str = "native_jobs.bin";
const NATIVE_STATE_NEXT: &str = "native_jobs.bin.next";
/// The folder of the armed wins: a file for each job, written again while the clock that armed it lives. So no other
/// job's clock keeps the win of a clock that died.
const NATIVE_WINS: &str = "native_wins";
/// The folder of the leads' own wins: a file for each lead, written again while the clock that armed it lives.
const NATIVE_LEADS: &str = "native_leads";
/// The folder of the orders that the operator approved for the leads: a file for each lead, which its clock writes.
const NATIVE_ORDERS: &str = "native_orders";
/// The folder of what the acts of a builder's program are served from: a file for each builder, while a program of its
/// turn runs.
const NATIVE_ACTS: &str = "native_acts";

static STATE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativePin {
    pub entry: String,
    pub pin: ContentHash,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WinAuthority {
    pub win_id: Id,
    pub place: Place,
    pub control_place: Option<Place>,
    pub ordering_person: Id,
    pub carrier: Id,
    pub stop_revisions: Vec<(Place, Id)>,
    pub active: bool,
}

/// The win of one turn of a lead's own. No order and no unit stands behind it: what the turn sends leaves this machine
/// while the win is active, its clock renews it, `resumed` is the word the wakes of the place go on by, and `until`
/// is ahead.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeadWin {
    pub win_id: Id,
    pub lead: Id,
    pub place: Place,
    pub resumed: Id,
    pub until: Moment,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindRequest {
    pub dispatch: Dispatch,
    pub selection: Selection,
    pub ticket: JobTicket,
    pub spec: UnitSpec,
    pub key: Id,
    pub control_place: Option<Place>,
    pub stop_revisions: Vec<(Place, Id)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoundJob {
    pub key: Id,
    pub order: Id,
    pub attempt: u16,
    pub ticket: Id,
    pub given: Id,
    pub task: Id,
    pub builder: Id,
    pub brief_revision: u32,
    pub brief_digest: [u8; 32],
    pub ordering_person: Id,
    pub carrier: Id,
    pub place: Place,
    pub control_place: Option<Place>,
    pub room: Id,
    pub request: Id,
    pub grant: Id,
    pub pin: NativePin,
    pub inputs: Vec<(String, ContentHash)>,
    pub deliverable: String,
    pub product: Product,
    pub offer: String,
    pub account: String,
    pub offer_revision: Id,
    pub rule_revision: Id,
    pub selected_model: String,
    pub maximum_ms: u64,
    pub deadline: Moment,
    pub tasks_limit: u32,
    pub grace_ms: u64,
    pub stop_revisions: Vec<(Place, Id)>,
    pub armed: Option<WinAuthority>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExchangeRecord {
    pub key: Id,
    pub attempt: u16,
    pub ordinal: u32,
    pub request_digest: [u8; 32],
    pub result_digest: [u8; 32],
    pub request_bytes: u64,
    pub result_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Error {
    Invalid,
    Denied,
    Conflict,
    PinConflict,
    KeyMismatch,
    NotFound,
    Io,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for Error {}

/// Canonical plain-relative entry key normalized using the exact `Path::components()` walk
/// accepted by `local_scope::is_plain` and `local_scope::read_regular_bytes`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct CanonicalEntry(String);

impl CanonicalEntry {
    fn parse(entry: &str) -> Option<Self> {
        let mut segments = Vec::new();
        for part in Path::new(entry).components() {
            let Component::Normal(seg) = part else {
                return None;
            };
            segments.push(seg.to_str()?);
        }
        if segments.is_empty() {
            return None;
        }
        Some(Self(segments.join("/")))
    }

    fn as_str(&self) -> &str {
        &self.0
    }

    fn into_string(self) -> String {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct NativeState {
    version: u32,
    pins: BTreeMap<String, ContentHash>,
    jobs: BTreeMap<Id, BoundJob>,
    exchanges: BTreeMap<Id, Vec<ExchangeRecord>>,
}

impl Default for NativeState {
    fn default() -> Self {
        Self {
            version: NATIVE_STATE_VERSION,
            pins: BTreeMap::new(),
            jobs: BTreeMap::new(),
            exchanges: BTreeMap::new(),
        }
    }
}

impl NativeState {
    fn path(state_dir: &Path) -> PathBuf {
        state_dir.join(NATIVE_STATE_FILE)
    }

    fn load_unlocked(state_dir: &Path) -> Result<Self, Error> {
        let path = Self::path(state_dir);
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(_) => return Err(Error::Io),
        };
        let (digest, body) = bytes.split_first_chunk::<32>().ok_or(Error::Io)?;
        if ContentHash::of(body).0 != *digest {
            return Err(Error::Io);
        }
        let (state, rest) = postcard::take_from_bytes::<Self>(body).map_err(|_| Error::Io)?;
        if !rest.is_empty() || state.version != NATIVE_STATE_VERSION {
            return Err(Error::Io);
        }
        Ok(state)
    }

    fn save_unlocked(&self, state_dir: &Path) -> Result<(), Error> {
        let body = postcard::to_allocvec(self).map_err(|_| Error::Io)?;
        let digest = ContentHash::of(&body).0;
        let next = state_dir.join(NATIVE_STATE_NEXT);
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
        let mut file = opts.open(&next).map_err(|_| Error::Io)?;
        file.write_all(&digest)
            .and_then(|_| file.write_all(&body))
            .and_then(|_| file.sync_all())
            .map_err(|_| Error::Io)?;
        fs::rename(&next, Self::path(state_dir)).map_err(|_| Error::Io)?;
        if let Ok(dir) = File::open(state_dir) {
            let _ = dir.sync_all();
        }
        Ok(())
    }

    pub(crate) fn must_stop_on_tick(&self, key: Id, resumed_notes: &BTreeMap<Place, Id>) -> bool {
        let Some(bound) = self.jobs.get(&key) else {
            return false;
        };
        !win_stands_now(bound, resumed_notes)
    }

    fn pin_for(&self, canonical: &CanonicalEntry) -> Option<ContentHash> {
        if let Some(&pin) = self.pins.get(canonical.as_str()) {
            return Some(pin);
        }
        self.pins.iter().find_map(|(stored, &pin)| {
            (CanonicalEntry::parse(stored).as_ref() == Some(canonical)).then_some(pin)
        })
    }

    fn has_pin(&self, canonical: &CanonicalEntry) -> bool {
        self.pin_for(canonical).is_some()
    }

    fn has_pin_conflict(&self, canonical: &CanonicalEntry, pin: ContentHash) -> bool {
        if self
            .pins
            .get(canonical.as_str())
            .is_some_and(|&reserved| reserved != pin)
        {
            return true;
        }
        self.pins.iter().any(|(stored, &reserved)| {
            reserved != pin && CanonicalEntry::parse(stored).as_ref() == Some(canonical)
        })
    }

    fn insert_pin(&mut self, canonical: CanonicalEntry, pin: ContentHash) {
        self.pins.insert(canonical.into_string(), pin);
    }
}

/// Decision for guarded local-scope admission and launch checks.
pub(crate) enum LaunchGuard {
    NotNative,
    Hold(&'static str),
    Refuse(&'static str),
    Allow,
}

fn lock_state() -> std::sync::MutexGuard<'static, ()> {
    STATE_LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Held while the bound jobs are read, changed and written again. Every native builder's clock on this machine is a
/// process of its own and writes the same file, so the state folder is locked besides this process's own threads.
/// The folder comes first: whoever waits for another process holds up no reader of this one.
struct Writing {
    _here: std::sync::MutexGuard<'static, ()>,
    _folder: File,
}

fn lock_to_write(state_dir: &Path) -> Result<Writing, Error> {
    let folder = File::open(state_dir).map_err(|_| Error::Io)?;
    loop {
        match folder.lock() {
            Ok(()) => break,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Err(Error::Io),
        }
    }
    Ok(Writing {
        _here: lock_state(),
        _folder: folder,
    })
}

fn win_file(state_dir: &Path, key: Id) -> PathBuf {
    state_dir.join(NATIVE_WINS).join(key.to_hex())
}

fn is_zero_id(id: Id) -> bool {
    id.as_bytes() == &[0u8; 32]
}

fn stop_revisions_map(revs: &[(Place, Id)]) -> BTreeMap<Place, Id> {
    revs.iter().copied().collect()
}

fn validate_stop_revisions(
    place: Place,
    control_place: Option<Place>,
    stop_revisions: &[(Place, Id)],
) -> Result<(), Error> {
    let mut expected = BTreeSet::new();
    expected.insert(place);
    if let Some(cp) = control_place {
        if cp == place {
            return Err(Error::Invalid);
        }
        expected.insert(cp);
    }
    if stop_revisions.len() != expected.len() {
        return Err(Error::Invalid);
    }
    let mut seen = BTreeSet::new();
    for &(p, rev) in stop_revisions {
        if is_zero_id(rev) || !expected.contains(&p) || !seen.insert(p) {
            return Err(Error::Invalid);
        }
    }
    if seen != expected {
        return Err(Error::Invalid);
    }
    Ok(())
}

fn validate_win_against_bound(bound: &BoundJob, win: &WinAuthority) -> Result<(), Error> {
    if !win.active
        || is_zero_id(win.win_id)
        || win.ordering_person == win.carrier
        || win.ordering_person != bound.ordering_person
        || win.carrier != bound.carrier
        || win.place != bound.place
        || win.control_place != bound.control_place
    {
        return Err(Error::Invalid);
    }
    validate_stop_revisions(win.place, win.control_place, &win.stop_revisions)
}

pub(crate) fn win_stands_now(bound: &BoundJob, resumed_notes: &BTreeMap<Place, Id>) -> bool {
    let Some(win) = &bound.armed else {
        return false;
    };
    if validate_win_against_bound(bound, win).is_err() {
        return false;
    }
    win.stop_revisions
        .iter()
        .all(|(p, expected_rev)| resumed_notes.get(p) == Some(expected_rev))
}

fn same_bound_job(a: &BoundJob, b: &BoundJob) -> bool {
    a.key == b.key
        && a.order == b.order
        && a.attempt == b.attempt
        && a.ticket == b.ticket
        && a.given == b.given
        && a.task == b.task
        && a.builder == b.builder
        && a.brief_revision == b.brief_revision
        && a.brief_digest == b.brief_digest
        && a.ordering_person == b.ordering_person
        && a.carrier == b.carrier
        && a.place == b.place
        && a.control_place == b.control_place
        && a.room == b.room
        && a.request == b.request
        && a.grant == b.grant
        && a.pin == b.pin
        && a.inputs == b.inputs
        && a.deliverable == b.deliverable
        && a.product == b.product
        && a.offer == b.offer
        && a.account == b.account
        && a.offer_revision == b.offer_revision
        && a.rule_revision == b.rule_revision
        && a.selected_model == b.selected_model
        && a.maximum_ms == b.maximum_ms
        && a.deadline == b.deadline
        && a.tasks_limit == b.tasks_limit
        && a.grace_ms == b.grace_ms
        && stop_revisions_map(&a.stop_revisions) == stop_revisions_map(&b.stop_revisions)
}

fn validate_scope(scope: &LocalScope) -> Result<(), Error> {
    validate_descriptor(scope).map_err(|_| Error::Invalid)?;
    if is_zero_id(scope.machine)
        || is_zero_id(scope.room)
        || is_zero_id(scope.lead)
        || is_zero_id(scope.line)
    {
        return Err(Error::Invalid);
    }
    Ok(())
}

/// Deterministic bound order id derived from `ticket.target.place`, `ticket.target.lead`,
/// and `ticket.target.request` (never from `ticket.target.carrier`).
pub fn order_id_for_ticket(ticket: &JobTicket) -> Id {
    let place_bytes = postcard::to_allocvec(&ticket.target.place).expect("Place is plain data");
    Id::of(
        ORDER_BY_KEY,
        &[
            &place_bytes,
            ticket.target.lead.as_bytes(),
            &ticket.target.request.to_stored(),
        ],
    )
}

/// Deterministic attempt key derived from `(order, attempt)` using `pack_gpu_jobs::purposes::ATTEMPT_KEY`.
pub fn attempt_key_for(order: Id, attempt: u16) -> Id {
    Id::of(ATTEMPT_KEY, &[order.as_bytes(), &attempt.to_be_bytes()])
}

/// Decodes a canonical `plan-v1:` `Selection` from `JobTicket.rule`.
pub fn decode_selection(rule: &str) -> Result<Selection, Error> {
    decode_plan_v1(rule).ok_or(Error::Invalid)
}

/// Reserves a distinct immutable native entry pin in `scope.state` and durably binds one
/// native job before redemption, initially unarmed (`armed: None`).
///
/// Error shapes:
/// - `Error::Invalid`: invalid scope descriptor, malformed dispatch/selection/ticket/spec/inputs,
///   conflated ordering person and carrier, mismatched mirror hashes, or invalid `stop_revisions`.
/// - `Error::KeyMismatch`: `req.key` does not match `attempt_key_for(order_id_for_ticket(&req.ticket), 1)`.
/// - `Error::PinConflict`: `req.spec.entry` is already reserved with a different pin hash.
/// - `Error::Conflict`: `req.key` or `req.ticket.ticket` is already bound with conflicting fields.
/// - `Error::Io`: durable state file read/write failure.
pub fn bind(scope: &LocalScope, req: &BindRequest) -> Result<BoundJob, Error> {
    validate_scope(scope)?;
    let (maximum_ms, _care, _choice) =
        validate_dispatch_shape(&req.dispatch).map_err(|_| Error::Invalid)?;

    let decoded = decode_selection(&req.ticket.rule)?;
    if decoded != req.selection || !dispatch_matches_ticket(&req.dispatch, &req.ticket) {
        return Err(Error::Invalid);
    }

    let ticket = &req.ticket;
    let path = &ticket.target;
    let seen = &ticket.assignment;

    if decoded.role.trim().is_empty()
        || decoded.person != path.lead
        || decoded.selected.paid != PaidBy::Plan
        || decoded.selected.offer.trim().is_empty()
        || decoded.selected.model.trim().is_empty()
        || decoded.selected.provider.trim().is_empty()
        || decoded.route.offer != decoded.selected.offer
        || decoded.route.route_name != route_name_of(&decoded.selected.offer)
        || decoded.auto.trim().is_empty()
        || decoded.account.trim().is_empty()
        || decoded.maximum_ms == 0
        || decoded.maximum_ms != maximum_ms
        || ticket.order.cutoff_ms != Some(maximum_ms)
        || ticket.budget != maximum_ms.div_ceil(1_000)
        || ticket.model != decoded.selected.model
        || ticket.revision != decoded.revision.to_hex()
        || product_from_filename(&ticket.deliverable) != Some(req.dispatch.product.clone())
        || ticket.verdict_file != VERDICT_FILE
        || ticket.recipient != path.lead
    {
        return Err(Error::Invalid);
    }
    match &decoded.requested {
        Some(requested) if requested != &decoded.selected.offer => return Err(Error::Invalid),
        None if decoded.selected.offer != decoded.auto => return Err(Error::Invalid),
        _ => {}
    }

    match ticket.order.wait {
        Wait::No => {
            if ticket.deadline.0.saturating_sub(decoded.at.0) < maximum_ms {
                return Err(Error::Invalid);
            }
        }
        Wait::Until(until) => {
            if until <= decoded.at || ticket.deadline.0.saturating_sub(until.0) < maximum_ms {
                return Err(Error::Invalid);
            }
        }
        Wait::Open => return Err(Error::Invalid),
    }

    if path.place != scope.place
        || path.room != scope.room
        || path.lead != scope.lead
        || path.lead == path.carrier
        || ticket.order.limits.machines != vec![scope.machine]
        || seen.revision == 0
        || is_zero_id(ticket.ticket)
        || is_zero_id(path.lead)
        || is_zero_id(path.carrier)
        || is_zero_id(path.room)
        || is_zero_id(path.request)
        || is_zero_id(path.task)
        || is_zero_id(path.dispatch)
        || is_zero_id(path.grant)
        || is_zero_id(seen.to)
        || is_zero_id(decoded.revision)
        || is_zero_id(decoded.rule_revision)
        || is_zero_id(ticket.order.workload)
    {
        return Err(Error::Invalid);
    }

    let spec = &req.spec;
    if spec.tasks == 0
        || spec.grace_ms == 0
        || spec.grace_ms >= maximum_ms
        || spec.entry != ticket.entry
        || !is_plain_rel(&spec.entry)
        || !is_plain(Path::new(&spec.entry))
        || spec.inputs.is_empty()
        || spec.inputs.len() != ticket.inputs.len()
    {
        return Err(Error::Invalid);
    }
    let Some(canonical_entry) = CanonicalEntry::parse(&spec.entry) else {
        return Err(Error::Invalid);
    };

    let mut seen_paths = BTreeSet::new();
    seen_paths.insert(spec.entry.as_str());
    for ((spec_name, spec_hash), (ticket_name, ticket_hash)) in
        spec.inputs.iter().zip(ticket.inputs.iter())
    {
        if spec_name != ticket_name
            || spec_hash.0 != *ticket_hash
            || !is_plain_rel(spec_name)
            || !is_plain(Path::new(spec_name))
            || !seen_paths.insert(spec_name.as_str())
        {
            return Err(Error::Invalid);
        }
    }

    if read_regular_hash(&scope.mirror, Path::new(&spec.entry)) != Some(spec.pin) {
        return Err(Error::Invalid);
    }
    for (input_name, input_hash) in &spec.inputs {
        if read_regular_hash(&scope.mirror, Path::new(input_name)) != Some(*input_hash) {
            return Err(Error::Invalid);
        }
    }

    validate_stop_revisions(scope.place, req.control_place, &req.stop_revisions)?;

    let order = order_id_for_ticket(ticket);
    let expected_key = attempt_key_for(order, 1);
    if req.key != expected_key {
        return Err(Error::KeyMismatch);
    }

    let candidate = BoundJob {
        key: req.key,
        order,
        attempt: 1,
        ticket: ticket.ticket,
        given: path.dispatch,
        task: path.task,
        builder: seen.to,
        brief_revision: seen.revision,
        brief_digest: seen.digest,
        ordering_person: path.lead,
        carrier: path.carrier,
        place: path.place,
        control_place: req.control_place,
        room: path.room,
        request: path.request,
        grant: path.grant,
        pin: NativePin {
            entry: spec.entry.clone(),
            pin: spec.pin,
        },
        inputs: spec.inputs.clone(),
        deliverable: ticket.deliverable.clone(),
        product: req.dispatch.product.clone(),
        offer: decoded.selected.offer.clone(),
        account: decoded.account.clone(),
        offer_revision: decoded.revision,
        rule_revision: decoded.rule_revision,
        selected_model: decoded.selected.model.clone(),
        maximum_ms,
        deadline: ticket.deadline,
        tasks_limit: spec.tasks,
        grace_ms: spec.grace_ms,
        stop_revisions: req.stop_revisions.clone(),
        armed: None,
    };

    let _writing = lock_to_write(&scope.state)?;
    let mut state = NativeState::load_unlocked(&scope.state)?;
    if state.has_pin_conflict(&canonical_entry, spec.pin) {
        return Err(Error::PinConflict);
    }
    if let Some(existing) = state.jobs.get(&req.key) {
        if same_bound_job(existing, &candidate) {
            return Ok(existing.clone());
        }
        return Err(Error::Conflict);
    }
    if state.jobs.values().any(|job| job.ticket == ticket.ticket) {
        return Err(Error::Conflict);
    }

    state.insert_pin(canonical_entry, spec.pin);
    state.jobs.insert(req.key, candidate.clone());
    state.save_unlocked(&scope.state)?;
    Ok(candidate)
}

/// Arms or renews current `WinAuthority` for an already bound native job. A renewal of the same win writes its own
/// file alone.
///
/// Error shapes:
/// - `Error::NotFound`: no bound job for `key`.
/// - `Error::Invalid`: inactive win, zero `win_id`, conflated or mismatched personas/places,
///   or invalid `stop_revisions` set.
pub fn arm(scope: &LocalScope, key: Id, win: WinAuthority) -> Result<BoundJob, Error> {
    validate_scope(scope)?;
    let _writing = lock_to_write(&scope.state)?;
    let mut state = NativeState::load_unlocked(&scope.state)?;
    let bound = state.jobs.get_mut(&key).ok_or(Error::NotFound)?;
    validate_win_against_bound(bound, &win)?;
    let renewed = bound.armed.as_ref() == Some(&win);
    bound.armed = Some(win);
    let updated = bound.clone();
    if !renewed {
        state.save_unlocked(&scope.state)?;
    }
    fs::create_dir_all(scope.state.join(NATIVE_WINS))
        .and_then(|()| fs::write(win_file(&scope.state, key), key.to_hex()))
        .map_err(|_| Error::Io)?;
    Ok(updated)
}

/// Revokes current `WinAuthority` (`armed = None`) while keeping the reservation intact.
pub fn disarm(scope: &LocalScope, key: Id) -> Result<BoundJob, Error> {
    validate_scope(scope)?;
    let _writing = lock_to_write(&scope.state)?;
    let mut state = NativeState::load_unlocked(&scope.state)?;
    let bound = state.jobs.get_mut(&key).ok_or(Error::NotFound)?;
    bound.armed = None;
    let updated = bound.clone();
    state.save_unlocked(&scope.state)?;
    let _ = fs::remove_file(win_file(&scope.state, key));
    Ok(updated)
}

/// Revokes every `WinAuthority` still armed for a job of `builder`. For the clock that came to own that builder's
/// wakes and has won none yet: one clock at a time does, so a win it finds armed is of a clock that died.
pub fn disarm_for_builder(scope: &LocalScope, builder: Id) -> Result<(), Error> {
    validate_scope(scope)?;
    let _writing = lock_to_write(&scope.state)?;
    let mut state = NativeState::load_unlocked(&scope.state)?;
    let mut left = Vec::new();
    for job in state.jobs.values_mut() {
        if job.builder == builder && job.armed.take().is_some() {
            left.push(job.key);
        }
    }
    if left.is_empty() {
        return Ok(());
    }
    state.save_unlocked(&scope.state)?;
    for key in left {
        let _ = fs::remove_file(win_file(&scope.state, key));
    }
    Ok(())
}

fn lead_file(state_dir: &Path, lead: Id) -> PathBuf {
    state_dir.join(NATIVE_LEADS).join(lead.to_hex())
}

fn write_lead(state_dir: &Path, win: &LeadWin) -> Result<(), Error> {
    write_whole(&lead_file(state_dir, win.lead), win)
}

/// Whole or not at all: the serving host reads what stands of a lead at every send, and at every order by a name.
fn write_whole<T: Serialize>(file: &Path, told: &T) -> Result<(), Error> {
    let next = file.with_extension("next");
    let bytes = postcard::to_allocvec(told).map_err(|_| Error::Io)?;
    fs::create_dir_all(file.parent().ok_or(Error::Io)?)
        .and_then(|()| fs::write(&next, bytes))
        .and_then(|()| fs::rename(&next, file))
        .map_err(|_| Error::Io)
}

/// Arms or renews the win of a turn of the scope's own lead at its place. `Error::Invalid`: it is another's, it is not
/// active, or it names nobody or no word.
pub fn arm_lead(scope: &LocalScope, win: &LeadWin) -> Result<(), Error> {
    validate_scope(scope)?;
    let names_all = ![win.win_id, win.lead, win.resumed]
        .into_iter()
        .any(is_zero_id);
    if !win.active || !names_all || win.lead != scope.lead || win.place != scope.place {
        return Err(Error::Invalid);
    }
    let _writing = lock_to_write(&scope.state)?;
    write_lead(&scope.state, win)
}

/// Takes the win of `lead` back, whichever clock armed it. The file stays: until the turn's time is over, what the turn
/// asked for and nobody sent yet is still that turn's, and leaves no more.
pub fn disarm_lead(scope: &LocalScope, lead: Id) -> Result<(), Error> {
    validate_scope(scope)?;
    let _writing = lock_to_write(&scope.state)?;
    match lead_win(&scope.state, lead)? {
        Some((win, _)) if win.active => write_lead(
            &scope.state,
            &LeadWin {
                active: false,
                ..win
            },
        ),
        _ => Ok(()),
    }
}

/// The win of `lead`, and when it was last written. `None`: none was ever armed here.
pub(crate) fn lead_win(
    state_dir: &Path,
    lead: Id,
) -> Result<Option<(LeadWin, std::time::SystemTime)>, Error> {
    let file = lead_file(state_dir, lead);
    let bytes = match fs::read(&file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Error::Io),
    };
    let written = fs::metadata(&file).and_then(|kept| kept.modified());
    match postcard::take_from_bytes::<LeadWin>(&bytes) {
        Ok((win, [])) if win.lead == lead => Ok(Some((win, written.map_err(|_| Error::Io)?))),
        _ => Err(Error::Io),
    }
}

/// What the operator approved for one lead at one place: its orders, by the name each goes by.
#[derive(Serialize, Deserialize)]
struct Approvals {
    lead: Id,
    place: Place,
    orders: BTreeMap<String, ApprovedOrder>,
}

/// Says which orders the scope's lead may give by their names from now on; one that is not among them is approved no
/// more. This stands after the turn that said it: the Owner's yes to an order may come when that is over.
pub fn approve_orders(
    scope: &LocalScope,
    orders: &BTreeMap<String, Dispatch>,
) -> Result<(), Error> {
    validate_scope(scope)?;
    let named = |(name, order): (&String, &Dispatch)| (name.clone(), approved(order));
    let approvals = Approvals {
        lead: scope.lead,
        place: scope.place,
        orders: orders.iter().map(named).collect(),
    };
    let _writing = lock_to_write(&scope.state)?;
    write_whole(&approvals_file(&scope.state, scope.lead), &approvals)
}

fn approvals_file(state_dir: &Path, lead: Id) -> PathBuf {
    state_dir.join(NATIVE_ORDERS).join(lead.to_hex())
}

/// Fills the port `gpu.approved` for the packs of the serving host: what [`approve_orders`] said last, read again at
/// every ask. A caller can write none of it.
pub(crate) struct ApprovedOrders {
    /// The state folder of the local scope, which the clocks of its leads share.
    pub state: PathBuf,
}

impl LocalPort for ApprovedOrders {
    fn call(&self, operation: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        if *operation != APPROVED_ORDER {
            let why = format!("nothing is approved by {operation}");
            return Err(Refusal::new(NOT_AVAILABLE_HERE, why));
        }
        let Ok((asked, [])) = postcard::take_from_bytes::<ApprovedAsk>(request) else {
            let why = "the ask of an approved order does not read as its form";
            return Err(Refusal::new(INPUT_UNREADABLE, why));
        };
        let order = match fs::read(approvals_file(&self.state, asked.lead)) {
            Ok(bytes) => match postcard::take_from_bytes::<Approvals>(&bytes) {
                Ok((mut all, [])) if (all.lead, all.place) == (asked.lead, asked.place) => {
                    all.orders.remove(&asked.name)
                }
                Ok(_) => None,
                Err(_) => {
                    let why = "what is approved for this lead does not read";
                    return Err(Refusal::new(NOT_AVAILABLE_HERE, why));
                }
            },
            // Nothing was ever approved for this lead.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(Refusal::new(NOT_AVAILABLE_HERE, e.to_string())),
        };
        Ok(postcard::to_allocvec(&order).expect("an approved order is plain data"))
    }
}

fn acts_file(state_dir: &Path, builder: Id) -> PathBuf {
    state_dir.join(NATIVE_ACTS).join(builder.to_hex())
}

/// Lays down what the acts of `builder`'s next program are served from, whole or not at all. The bytes are its
/// harness's own: this machine's word for the builder's assignment, which no caller at the door can write.
pub fn lay_acts(scope: &LocalScope, builder: Id, laid: &[u8]) -> Result<(), Error> {
    validate_scope(scope)?;
    let file = acts_file(&scope.state, builder);
    let next = file.with_extension("next");
    fs::create_dir_all(scope.state.join(NATIVE_ACTS))
        .and_then(|()| fs::write(&next, laid))
        .and_then(|()| fs::rename(&next, &file))
        .map_err(|_| Error::Io)
}

/// Takes it back, whether it was there or not: from here on no act of a program of `builder`'s is served.
pub fn lift_acts(scope: &LocalScope, builder: Id) {
    let _ = fs::remove_file(acts_file(&scope.state, builder));
}

/// What is laid down for `builder`'s program now. `None`: nothing is.
pub(crate) fn laid_acts(state_dir: &Path, builder: Id) -> Option<Vec<u8>> {
    fs::read(acts_file(state_dir, builder)).ok()
}

/// Recovers a bound native job record strictly for `bound.ordering_person`.
/// Returns `Error::NotFound` if unbound, `Error::Denied` for any caller other than `bound.ordering_person`.
pub fn recover_for_lead(scope: &LocalScope, caller: Id, key: Id) -> Result<BoundJob, Error> {
    validate_scope(scope)?;
    let _guard = lock_state();
    let state = NativeState::load_unlocked(&scope.state)?;
    let bound = state.jobs.get(&key).ok_or(Error::NotFound)?;
    if caller != bound.ordering_person {
        return Err(Error::Denied);
    }
    Ok(bound.clone())
}

/// Reports whether `entry` is reserved as an immutable native entry pin in `scope.state`.
pub fn is_native_pin(scope: &LocalScope, entry: &str) -> Result<bool, Error> {
    validate_scope(scope)?;
    let _guard = lock_state();
    let state = NativeState::load_unlocked(&scope.state)?;
    let Some(canonical) = CanonicalEntry::parse(entry) else {
        return Ok(false);
    };
    Ok(state.has_pin(&canonical))
}

/// Records one host-owned bounded request/result exchange entry by attempt key and monotonic
/// zero-based `ordinal`.
///
/// Error shapes:
/// - `Error::NotFound`: unknown attempt `key`.
/// - `Error::Denied`: job is not currently armed with active `WinAuthority`.
/// - `Error::Invalid`: `ordinal >= MAX_EXCHANGE_ORDINALS`, skipped ordinal, empty payload,
///   or payload byte length exceeding `MAX_EXCHANGE_BYTES`.
/// - `Error::Conflict`: `ordinal` already recorded with different request or result bytes.
/// Idempotent replay with identical `(key, ordinal, request, result)` returns `Ok(existing)`.
pub fn record_exchange(
    scope: &LocalScope,
    key: Id,
    ordinal: u32,
    request: &[u8],
    result: &[u8],
) -> Result<ExchangeRecord, Error> {
    validate_scope(scope)?;
    let _writing = lock_to_write(&scope.state)?;
    let mut state = NativeState::load_unlocked(&scope.state)?;
    let bound = state.jobs.get(&key).ok_or(Error::NotFound)?;
    let Some(win) = &bound.armed else {
        return Err(Error::Denied);
    };
    if !win.active {
        return Err(Error::Denied);
    }
    if ordinal >= MAX_EXCHANGE_ORDINALS
        || request.is_empty()
        || result.is_empty()
        || request.len() > MAX_EXCHANGE_BYTES
        || result.len() > MAX_EXCHANGE_BYTES
    {
        return Err(Error::Invalid);
    }
    let attempt = bound.attempt;
    let candidate = ExchangeRecord {
        key,
        attempt,
        ordinal,
        request_digest: file_hash(request),
        result_digest: file_hash(result),
        request_bytes: request.len() as u64,
        result_bytes: result.len() as u64,
    };
    let entries = state.exchanges.entry(key).or_default();
    let next_ordinal = entries.len() as u32;
    if ordinal < next_ordinal {
        let existing = &entries[ordinal as usize];
        if existing == &candidate {
            return Ok(existing.clone());
        }
        return Err(Error::Conflict);
    }
    if ordinal > next_ordinal {
        return Err(Error::Invalid);
    }
    entries.push(candidate.clone());
    state.save_unlocked(&scope.state)?;
    Ok(candidate)
}

/// Reads host-owned bounded exchange records for `key` in ascending ordinal order.
/// Returns `Error::NotFound` if unbound, `Error::Denied` for any caller other than `bound.ordering_person`.
pub fn read_exchanges(
    scope: &LocalScope,
    caller: Id,
    key: Id,
) -> Result<Vec<ExchangeRecord>, Error> {
    validate_scope(scope)?;
    let _guard = lock_state();
    let state = NativeState::load_unlocked(&scope.state)?;
    let bound = state.jobs.get(&key).ok_or(Error::NotFound)?;
    if caller != bound.ordering_person {
        return Err(Error::Denied);
    }
    Ok(state.exchanges.get(&key).cloned().unwrap_or_default())
}

pub(crate) fn load_for_scope(state_dir: &Path) -> Result<NativeState, Error> {
    let _guard = lock_state();
    NativeState::load_unlocked(state_dir)
}

/// The jobs bound on this machine for `builder`, whatever became of them.
pub(crate) fn jobs_of_builder(state_dir: &Path, builder: Id) -> Result<Vec<BoundJob>, Error> {
    let jobs = load_for_scope(state_dir)?.jobs;
    Ok(jobs
        .into_values()
        .filter(|job| job.builder == builder)
        .collect())
}

/// When the win of `key` was last written: the clock that armed it writes it again while it lives. `None`: it is not
/// armed.
pub(crate) fn renewed_at(state_dir: &Path, key: Id) -> Option<std::time::SystemTime> {
    fs::metadata(win_file(state_dir, key)).ok()?.modified().ok()
}

/// What the last exchange its host kept for a bound job came to: a turn that kept its exchanges here hands in that one
/// as its product. `None`: the job is not bound, or its host kept none.
pub(crate) fn handed_for(state_dir: &Path, key: Id) -> Result<Option<[u8; 32]>, Error> {
    let state = load_for_scope(state_dir)?;
    Ok(state
        .exchanges
        .get(&key)
        .and_then(|kept| kept.last())
        .map(|last| last.result_digest))
}

pub(crate) fn is_bound_job(state_dir: &Path, key: Id) -> Result<bool, Error> {
    let _guard = lock_state();
    let state = NativeState::load_unlocked(state_dir)?;
    Ok(state.jobs.contains_key(&key))
}

/// Whether the unit of `key` runs on this machine, as the serving host's journal says: it is started, and neither
/// ended nor being stopped.
pub fn unit_runs(scope: &LocalScope, key: Id) -> Result<bool, Error> {
    use crate::outside::job_journal::{State, committed};
    let kept = committed(&scope.state.join("journal"), key).map_err(|_| Error::Io)?;
    Ok(kept.is_some_and(|record| matches!(record.state, State::Intent | State::Running)))
}

/// The word that the unit of `key` ended with, as the unit's own journal keeps it: `exited`, `cutoff`, `stopped`,
/// `barred` or `failed`. `None`: it keeps no end of it, or none that reads.
pub fn unit_end_word(scope: &LocalScope, key: Id) -> Option<&'static str> {
    let units = scope.state.join("units");
    // The serving host makes the journal; a reader makes nothing where there is none.
    if !units.is_dir() {
        return None;
    }
    let units = host_job_unit::JobControl::open(&units).ok()?;
    let end = units.end(key).ok().flatten()?;
    Some(end.cause.word())
}

/// Where the wake of the armed win of `key` was won, when that is not the order's own place.
pub(crate) fn won_at(state_dir: &Path, key: Id) -> Option<Place> {
    let _guard = lock_state();
    let state = NativeState::load_unlocked(state_dir).ok()?;
    state.jobs.get(&key)?.armed.as_ref()?.control_place
}

pub(crate) fn expected_model_for(state_dir: &Path, key: Id) -> Result<Option<String>, Error> {
    let _guard = lock_state();
    let state = NativeState::load_unlocked(state_dir)?;
    Ok(state.jobs.get(&key).map(|b| b.selected_model.clone()))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn check_launch(
    scope: &LocalScope,
    key: Id,
    order: Id,
    attempt: u16,
    beneficiary: Option<Id>,
    ask: &ScopeLaunch,
    spec: &UnitSpec,
    ticket: Option<&JobTicket>,
    selection_stands: bool,
    vault_authority_stands: bool,
    resumed_notes: &BTreeMap<Place, Id>,
) -> LaunchGuard {
    let state = match load_for_scope(&scope.state) {
        Ok(state) => state,
        Err(_) => return LaunchGuard::Hold("native job state unreadable"),
    };
    let Some(bound) = state.jobs.get(&key) else {
        if CanonicalEntry::parse(&spec.entry).is_some_and(|canonical| state.has_pin(&canonical)) {
            return LaunchGuard::Refuse(
                "reserved native entry pin cannot run on the ordinary path",
            );
        }
        return LaunchGuard::NotNative;
    };

    let bound_pin_stands = CanonicalEntry::parse(&bound.pin.entry).is_some_and(|canonical| {
        state.pin_for(&canonical) == Some(bound.pin.pin)
            && !state.has_pin_conflict(&canonical, bound.pin.pin)
    });
    if bound.key != key
        || bound.order != order
        || bound.attempt != attempt
        || bound.place != scope.place
        || bound.room != scope.room
        || bound.ordering_person != scope.lead
        || bound.ordering_person == bound.carrier
        || beneficiary.is_some_and(|p| p != bound.ordering_person)
        || !bound_pin_stands
    {
        return LaunchGuard::Refuse("native job binding or persona mismatch");
    }

    let Some(ticket) = ticket else {
        return LaunchGuard::Refuse("native job ticket missing");
    };
    let Ok(decoded) = decode_selection(&ticket.rule) else {
        return LaunchGuard::Refuse("native job ticket selection unreadable");
    };

    let expected_outputs = [bound.deliverable.as_str(), VERDICT_FILE, COMPLETE_FILE];
    let mut expected_args = Vec::with_capacity(1 + 2 * bound.inputs.len());
    expected_args.push(bound.pin.entry.clone());
    for (name, hash) in &bound.inputs {
        expected_args.push(name.clone());
        expected_args.push(hex::encode(&hash.0));
    }

    let ticket_matches = ticket.ticket == bound.ticket
        && ticket.target.place == bound.place
        && ticket.target.room == bound.room
        && ticket.target.lead == bound.ordering_person
        && ticket.target.carrier == bound.carrier
        && ticket.target.request == bound.request
        && ticket.target.task == bound.task
        && ticket.target.dispatch == bound.given
        && ticket.target.grant == bound.grant
        && ticket.recipient == bound.ordering_person
        && ticket.assignment.place == bound.place
        && ticket.assignment.task == bound.task
        && ticket.assignment.given == bound.given
        && ticket.assignment.by == bound.ordering_person
        && ticket.assignment.to == bound.builder
        && ticket.assignment.revision == bound.brief_revision
        && ticket.assignment.digest == bound.brief_digest
        && ticket.deliverable == bound.deliverable
        && product_from_filename(&ticket.deliverable) == Some(bound.product.clone())
        && ticket.entry == bound.pin.entry
        && ticket.model == bound.selected_model
        && ticket.revision == bound.offer_revision.to_hex()
        && ticket.deadline == bound.deadline
        && ticket.order.cutoff_ms == Some(bound.maximum_ms)
        && ticket.order.output_to == Some(bound.request)
        && ticket.verdict_file == VERDICT_FILE
        && ticket.inputs.len() == bound.inputs.len()
        && ticket
            .inputs
            .iter()
            .zip(bound.inputs.iter())
            .all(|((tn, th), (bn, bh))| tn == bn && *th == bh.0);

    let selection_matches = decoded.person == bound.ordering_person
        && decoded.selected.offer == bound.offer
        && decoded.account == bound.account
        && decoded.revision == bound.offer_revision
        && decoded.rule_revision == bound.rule_revision
        && decoded.selected.model == bound.selected_model
        && decoded.maximum_ms == bound.maximum_ms;

    let manifest_matches = spec.entry == bound.pin.entry
        && spec.pin == bound.pin.pin
        && spec.inputs == bound.inputs
        && spec.tasks == bound.tasks_limit
        && spec.grace_ms == bound.grace_ms
        && ask.request.tools.is_empty()
        && ask.outputs.len() == expected_outputs.len()
        && ask
            .outputs
            .iter()
            .zip(expected_outputs.iter())
            .all(|(got, want)| got == want)
        && ask.args == expected_args;

    if !ticket_matches || !selection_matches || !manifest_matches {
        return LaunchGuard::Refuse("native job ticket, selection, or manifest mismatch");
    }

    if read_regular_hash(&scope.mirror, Path::new(&bound.pin.entry)) != Some(bound.pin.pin)
        || bound
            .inputs
            .iter()
            .any(|(name, hash)| read_regular_hash(&scope.mirror, Path::new(name)) != Some(*hash))
    {
        return LaunchGuard::Refuse("native job mirror pin or input hash changed");
    }

    if !selection_stands {
        return LaunchGuard::Refuse("native job live selection no longer stands");
    }
    if !vault_authority_stands {
        return LaunchGuard::Refuse("native job return path or brief revisions no longer stand");
    }

    if !win_stands_now(bound, resumed_notes) {
        return LaunchGuard::Hold(
            "native job awaits active win authority and standing stop revisions",
        );
    }

    LaunchGuard::Allow
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detached::prepare;
    use crate::detached::tests::{dispatch, id, offers};
    use core_base::register::Name;
    use std::os::unix::fs::PermissionsExt;

    const ENTRY: &[u8] = b"#!/bin/sh\n";

    /// A machine whose mirror holds one job's files, the job's bind, and the authority of the lead's win over it.
    struct Fixture {
        _folder: tempfile::TempDir,
        scope: LocalScope,
        request: BindRequest,
        win: WinAuthority,
    }

    fn fixture() -> Fixture {
        let folder = tempfile::tempdir().unwrap();
        let at = |name: &str| folder.path().join(name);
        for name in ["mirror/bin", "mirror/data", "state", "scratch"] {
            fs::create_dir_all(at(name)).unwrap();
            fs::set_permissions(at(name), fs::Permissions::from_mode(0o700)).unwrap();
        }
        fs::write(at("mirror/bin/worker"), ENTRY).unwrap();
        fs::write(at("mirror/data/in.txt"), "input").unwrap();
        let dispatch = dispatch();
        let target = &dispatch.target;
        let (place, lead, carrier) = (target.place, target.lead, target.carrier);
        let scope = LocalScope {
            machine: id("machine"),
            place,
            room: target.room,
            lead,
            mirror: at("mirror"),
            state: at("state"),
            scratch: at("scratch"),
            account: "worker".into(),
            line: id("line"),
            unit: Name::new("second"),
        };
        let ticket = prepare(&dispatch, &offers()).unwrap();
        let inputs = vec![("data/in.txt".into(), ContentHash::of(b"input"))];
        let spec = UnitSpec {
            entry: "bin/worker".into(),
            pin: ContentHash::of(ENTRY),
            inputs,
            tasks: 16,
            grace_ms: 2_000,
        };
        let control_place = Some(Place::whole_world(id("control")));
        let stop_revisions = vec![
            (place, id("stop")),
            (control_place.unwrap(), id("control stop")),
        ];
        let win = WinAuthority {
            win_id: id("win"),
            place,
            control_place,
            ordering_person: lead,
            carrier,
            stop_revisions: stop_revisions.clone(),
            active: true,
        };
        let selection = decode_selection(&ticket.rule).unwrap();
        let key = attempt_key_for(order_id_for_ticket(&ticket), 1);
        let request = BindRequest {
            dispatch,
            selection,
            ticket,
            spec,
            key,
            control_place,
            stop_revisions,
        };
        Fixture {
            _folder: folder,
            scope,
            request,
            win,
        }
    }

    /// A bound job runs nothing until its lead's win arms it; it then keeps a numbered record of what crossed, for the lead
    /// alone, until it is disarmed. Its entry stays pinned.
    #[test]
    fn bind_arm_disarm_recover_and_exchange_laws() {
        let Fixture {
            _folder,
            scope,
            request,
            win,
        } = fixture();
        assert!(!is_native_pin(&scope, "bin/worker").unwrap());
        let bound = bind(&scope, &request).unwrap();
        assert_eq!(
            (&bound.armed, bound.attempt, bound.selected_model.as_str()),
            (&None, 1, "fam/primary")
        );
        assert_eq!(
            (bound.ordering_person, bound.carrier),
            (win.ordering_person, win.carrier)
        );
        assert!(is_native_pin(&scope, "bin/worker").unwrap());
        assert_eq!(bind(&scope, &request).as_ref(), Ok(&bound));
        let other_key = BindRequest {
            key: attempt_key_for(bound.order, 2),
            ..request.clone()
        };
        assert_eq!(bind(&scope, &other_key), Err(Error::KeyMismatch));
        let mut one_person = request;
        one_person.dispatch.target.carrier = win.ordering_person;
        one_person.ticket.target.carrier = win.ordering_person;
        assert_eq!(bind(&scope, &one_person), Err(Error::Invalid));
        let exchange = |ordinal, asked: &[u8], told: &[u8]| {
            record_exchange(&scope, bound.key, ordinal, asked, told)
        };
        assert_eq!(exchange(0, b"ask", b"answer"), Err(Error::Denied));
        assert_eq!(
            recover_for_lead(&scope, win.carrier, bound.key),
            Err(Error::Denied)
        );
        assert_eq!(
            recover_for_lead(&scope, win.ordering_person, bound.key).as_ref(),
            Ok(&bound)
        );

        let mut nobody = [0; 33];
        nobody[0] = core_base::fingerprint::RULE_VERSION;
        let win_id = Id::from_stored(&nobody).unwrap();
        for bad in [
            WinAuthority {
                active: false,
                ..win.clone()
            },
            WinAuthority {
                win_id,
                ..win.clone()
            },
        ] {
            assert_eq!(arm(&scope, bound.key, bad), Err(Error::Invalid));
        }
        assert_eq!(
            arm(&scope, bound.key, win.clone()).unwrap().armed,
            Some(win.clone())
        );
        let first = exchange(0, b"ask", b"answer").unwrap();
        assert_eq!(
            (first.ordinal, first.request_bytes, first.result_bytes),
            (0, 3, 6)
        );
        assert_eq!(exchange(0, b"ask", b"answer").as_ref(), Ok(&first));
        let too_big = vec![b'x'; MAX_EXCHANGE_BYTES + 1];
        for (ordinal, asked, why) in [
            (0, &b"another"[..], Error::Conflict),
            (2, b"ask", Error::Invalid),
            (1, b"", Error::Invalid),
            (1, &too_big, Error::Invalid),
            (MAX_EXCHANGE_ORDINALS, b"ask", Error::Invalid),
        ] {
            assert_eq!(exchange(ordinal, asked, b"answer"), Err(why), "{ordinal}");
        }
        let second = exchange(1, b"ask again", b"answer").unwrap();
        assert_eq!(
            read_exchanges(&scope, win.ordering_person, bound.key),
            Ok(vec![first, second])
        );
        assert_eq!(
            read_exchanges(&scope, win.carrier, bound.key),
            Err(Error::Denied)
        );
        assert!(disarm(&scope, bound.key).unwrap().armed.is_none());
        assert_eq!(exchange(2, b"ask", b"answer"), Err(Error::Denied));
        assert!(is_native_pin(&scope, "bin/worker").unwrap());
    }

    /// Another order of the same builder's.
    fn another_order(of: &BindRequest) -> BindRequest {
        let mut other = of.clone();
        let (ticket, request) = (id("another ticket"), id("another request"));
        (other.dispatch.ticket, other.ticket.ticket) = (ticket, ticket);
        other.dispatch.target.request = request;
        other.ticket.target.request = request;
        other.dispatch.order.output_to = Some(request);
        other.ticket.order.output_to = Some(request);
        other.key = attempt_key_for(order_id_for_ticket(&other.ticket), 1);
        other
    }

    /// A win stands renewed by its own clock alone, and the next clock of its builder takes back whatever a dead one
    /// left armed, whichever order that was for.
    #[test]
    fn a_win_is_renewed_for_its_own_job_and_taken_back_for_its_builder() {
        let Fixture {
            _folder,
            scope,
            request,
            win,
        } = fixture();
        let first = bind(&scope, &request).unwrap().key;
        let second = bind(&scope, &another_order(&request)).unwrap().key;
        let state = &scope.state;
        assert_eq!(renewed_at(state, first), None, "bound is not armed");
        for key in [first, second] {
            arm(&scope, key, win.clone()).unwrap();
        }
        let long_ago = std::time::SystemTime::UNIX_EPOCH;
        for key in [first, second] {
            let win = File::options().write(true).open(win_file(state, key));
            win.unwrap().set_modified(long_ago).unwrap();
        }
        arm(&scope, second, win).unwrap();
        assert_eq!(renewed_at(state, first), Some(long_ago));
        assert!(renewed_at(state, second).unwrap() > long_ago);

        disarm_for_builder(&scope, id("somebody else")).unwrap();
        let armed = || {
            let jobs = load_for_scope(state).unwrap().jobs;
            [first, second]
                .map(|key| (jobs[&key].armed.is_some(), renewed_at(state, key).is_some()))
        };
        assert_eq!(
            armed(),
            [(true, true); 2],
            "nobody else's win is taken back"
        );
        disarm_for_builder(&scope, request.dispatch.assignment.to).unwrap();
        assert_eq!(armed(), [(false, false); 2]);
    }

    /// The win of a lead's own turn is the scope's lead's alone. Taken back, whoever armed it, it stays known as the
    /// turn's until the next one.
    #[test]
    fn a_leads_win_is_its_own_and_stays_known_once_it_is_taken_back() {
        let Fixture { _folder, scope, .. } = fixture();
        let win = LeadWin {
            win_id: id("win"),
            lead: scope.lead,
            place: scope.place,
            resumed: id("resumed"),
            until: Moment(9),
            active: true,
        };
        let kept = || lead_win(&scope.state, scope.lead).map(|kept| kept.map(|(win, _)| win));
        disarm_lead(&scope, scope.lead).unwrap();
        assert_eq!(kept(), Ok(None));
        let wrong: [fn(&mut LeadWin); 3] = [
            |win| win.lead = id("somebody else"),
            |win| win.place = Place::whole_world(id("control")),
            |win| win.active = false,
        ];
        for change in wrong {
            let mut win = win.clone();
            change(&mut win);
            assert_eq!(arm_lead(&scope, &win), Err(Error::Invalid));
        }
        assert_eq!(kept(), Ok(None));
        arm_lead(&scope, &win).unwrap();
        assert_eq!(kept(), Ok(Some(win.clone())));
        disarm_lead(&scope, scope.lead).unwrap();
        assert_eq!(
            kept(),
            Ok(Some(LeadWin {
                active: false,
                ..win
            }))
        );
        fs::write(lead_file(&scope.state, scope.lead), "torn").unwrap();
        assert_eq!(kept(), Err(Error::Io));
    }

    /// Two clocks are two processes: while one writes the bound jobs the other waits, and loses nothing of the first's.
    #[test]
    fn a_writer_waits_for_the_writer_of_another_process() {
        let f = fixture();
        let key = bind(&f.scope, &f.request).unwrap().key;
        let other = File::open(&f.scope.state).unwrap();
        other.lock().unwrap();
        let (scope, win) = (f.scope.clone(), f.win.clone());
        let (told, armed) = std::sync::mpsc::channel();
        let writer = std::thread::spawn(move || told.send(arm(&scope, key, win)));
        let early = armed.recv_timeout(std::time::Duration::from_millis(300));
        assert!(
            early.is_err(),
            "it wrote beside the other process: {early:?}"
        );
        assert!(
            load_for_scope(&f.scope.state).unwrap().jobs[&key]
                .armed
                .is_none()
        );
        other.unlock().unwrap();
        let written = armed.recv_timeout(std::time::Duration::from_secs(30));
        assert_eq!(written.unwrap().unwrap().armed, Some(f.win.clone()));
        writer.join().unwrap().unwrap();
    }

    /// An entry that is bound has one content, and a ticket one job.
    #[test]
    fn pin_conflict_and_ticket_conflict_enforced() {
        let Fixture {
            _folder,
            scope,
            request,
            ..
        } = fixture();
        bind(&scope, &request).unwrap();
        for (bytes, ticket, why) in [
            (&b"other"[..], "another ticket", Error::PinConflict),
            (ENTRY, "ticket", Error::Conflict),
        ] {
            fs::write(scope.mirror.join("bin/worker"), bytes).unwrap();
            let mut other = request.clone();
            other.spec.pin = ContentHash::of(bytes);
            other.dispatch.ticket = id(ticket);
            other.dispatch.target.request = id("another request");
            other.dispatch.order.output_to = Some(id("another request"));
            other.ticket.ticket = id(ticket);
            other.ticket.target.request = id("another request");
            other.ticket.order.output_to = Some(id("another request"));
            other.key = attempt_key_for(order_id_for_ticket(&other.ticket), 1);
            assert_eq!(bind(&scope, &other), Err(why));
        }
    }

    /// However it is written, one entry has one pin.
    #[test]
    fn canonical_entry_matches_is_plain_and_path_components() {
        for path in [
            "bin/worker",
            "bin//worker",
            "bin/./worker",
            "bin/worker/",
            "",
            ".",
            "/bin",
            "../bin",
            "bin/../worker",
            "a\\b",
        ] {
            let entry = CanonicalEntry::parse(path);
            assert_eq!(entry.is_some(), is_plain(Path::new(path)), "{path}");
            if let Some(entry) = entry {
                assert!(
                    Path::new(entry.as_str())
                        .components()
                        .eq(Path::new(path).components()),
                    "{path}"
                );
                assert_eq!(CanonicalEntry::parse(entry.as_str()), Some(entry));
            }
        }
    }

    // Guards against a carrier launching the lead's bound job under its own name.
    #[test]
    fn a_launch_by_anyone_but_the_ordering_person_is_refused() {
        let Fixture {
            _folder,
            scope,
            request,
            win,
        } = fixture();
        let ticket = request.ticket.clone();
        let spec = request.spec.clone();
        let bound = bind(&scope, &request).unwrap();
        arm(&scope, bound.key, win.clone()).unwrap();
        let mut args = vec![bound.pin.entry.clone()];
        for (name, hash) in &bound.inputs {
            args.push(name.clone());
            args.push(core_base::hex::encode(&hash.0));
        }
        let ask = ScopeLaunch {
            key: bound.key,
            scope_form: Name::new("test.scope"),
            spec: Vec::new(),
            args,
            request: Default::default(),
            devices: Vec::new(),
            cutoff_at: None,
            require: Vec::new(),
            network: Name::new("none"),
            outputs: vec![
                bound.deliverable.clone(),
                VERDICT_FILE.into(),
                COMPLETE_FILE.into(),
            ],
        };
        let resumed_notes: BTreeMap<Place, Id> = win.stop_revisions.iter().copied().collect();
        let launch = |beneficiary| {
            check_launch(
                &scope,
                bound.key,
                bound.order,
                bound.attempt,
                beneficiary,
                &ask,
                &spec,
                Some(&ticket),
                true,
                true,
                &resumed_notes,
            )
        };
        assert!(matches!(
            launch(Some(bound.ordering_person)),
            LaunchGuard::Allow
        ));
        assert!(matches!(launch(None), LaunchGuard::Allow));
        assert!(matches!(
            launch(Some(bound.carrier)),
            LaunchGuard::Refuse("native job binding or persona mismatch")
        ));
    }

    // Guards against spending the lead's plan account on work the lead never armed.
    #[test]
    fn a_win_from_another_ordering_person_arms_no_bound_job() {
        let Fixture {
            _folder,
            scope,
            request,
            win,
        } = fixture();
        let bound = bind(&scope, &request).unwrap();
        let mut other_person = win.clone();
        other_person.ordering_person = id("third person");
        assert_ne!(other_person.ordering_person, bound.ordering_person);
        assert_ne!(other_person.ordering_person, other_person.carrier);
        assert_eq!(arm(&scope, bound.key, other_person), Err(Error::Invalid));
        assert_eq!(
            arm(&scope, bound.key, win.clone()).unwrap().armed,
            Some(win)
        );
    }
}
