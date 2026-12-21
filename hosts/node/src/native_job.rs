//! Native local box binding, immutable entry pin reservation, dual-authority launch guard,
//! and host-owned bounded request/result exchange records.

use crate::detached::{
    COMPLETE_FILE, Dispatch, Product, Selection, VERDICT_FILE, decode_plan_v1,
    dispatch_matches_ticket, is_plain_rel, product_from_filename, validate_dispatch_shape,
};
use crate::outside::local_scope::{
    LocalScope, UnitSpec, is_plain, read_regular_hash, validate_descriptor,
};
use core_base::fingerprint::{Id, file_hash};
use core_base::hex;
use core_pack_api::ContentHash;
use core_rows::scope::{Moment, Place};
use pack_gpu_jobs::forms::{JobTicket, ScopeLaunch, Wait};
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

fn win_stands_now(bound: &BoundJob, resumed_notes: &BTreeMap<Place, Id>) -> bool {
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

    let _guard = lock_state();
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

/// Arms or renews current `WinAuthority` for an already bound native job.
///
/// Error shapes:
/// - `Error::NotFound`: no bound job for `key`.
/// - `Error::Invalid`: inactive win, zero `win_id`, conflated or mismatched personas/places,
///   or invalid `stop_revisions` set.
pub fn arm(scope: &LocalScope, key: Id, win: WinAuthority) -> Result<BoundJob, Error> {
    validate_scope(scope)?;
    let _guard = lock_state();
    let mut state = NativeState::load_unlocked(&scope.state)?;
    let bound = state.jobs.get_mut(&key).ok_or(Error::NotFound)?;
    validate_win_against_bound(bound, &win)?;
    bound.armed = Some(win);
    let updated = bound.clone();
    state.save_unlocked(&scope.state)?;
    Ok(updated)
}

/// Revokes current `WinAuthority` (`armed = None`) while keeping the reservation intact.
pub fn disarm(scope: &LocalScope, key: Id) -> Result<BoundJob, Error> {
    validate_scope(scope)?;
    let _guard = lock_state();
    let mut state = NativeState::load_unlocked(&scope.state)?;
    let bound = state.jobs.get_mut(&key).ok_or(Error::NotFound)?;
    bound.armed = None;
    let updated = bound.clone();
    state.save_unlocked(&scope.state)?;
    Ok(updated)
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
    let _guard = lock_state();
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

pub(crate) fn is_bound_job(state_dir: &Path, key: Id) -> Result<bool, Error> {
    let _guard = lock_state();
    let state = NativeState::load_unlocked(state_dir)?;
    Ok(state.jobs.contains_key(&key))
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
    use core_base::fingerprint::Purpose;
    use core_base::register::Name;
    use core_pack_api::decls::setting::Value as SettingValue;
    use pack_gpu_jobs::forms::{
        Difficulty, DispatchSeen, Limits, OrderClass, PlaceArgs, ReturnPath, Wishes,
    };
    use pack_model_routing::forms::{
        Locality, OfferAble, OfferRoute, OffersAsked, OffersShown, OffersShownOnRoutes,
    };
    use pack_model_routing::job_offer::Catalogue;
    use pack_model_routing::job_offer::{AccountTime, LiveFacts, OfferFacts, PlanRefusal};
    use proptest::prelude::*;
    use std::os::unix::fs::PermissionsExt;

    fn tid(label: &str) -> Id {
        Id::of(Purpose::new("test.native_job.unit"), &[label.as_bytes()])
    }

    fn zero_id() -> Id {
        let mut raw = [0u8; 33];
        raw[0] = core_base::fingerprint::RULE_VERSION;
        Id::from_stored(&raw).expect("valid versioned zero id")
    }

    fn mk_dir_0700(path: &Path) {
        fs::create_dir_all(path).expect("create dir");
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).expect("chmod 0700");
    }

    struct StaticCatalogue {
        facts: LiveFacts,
        shown: OffersShownOnRoutes,
    }

    impl Catalogue for StaticCatalogue {
        fn facts(&self) -> Result<LiveFacts, PlanRefusal> {
            Ok(self.facts.clone())
        }

        fn offers(&self, _asked: &OffersAsked) -> Result<OffersShownOnRoutes, PlanRefusal> {
            Ok(self.shown.clone())
        }
    }

    struct Fixture {
        _tmp: tempfile::TempDir,
        scope: LocalScope,
        req: BindRequest,
        win: WinAuthority,
    }

    fn make_fixture(tag: &str, with_control: bool) -> Fixture {
        let tmp = tempfile::tempdir().expect("tempdir");
        let mirror = tmp.path().join("mirror");
        let state = tmp.path().join("state");
        let scratch = tmp.path().join("scratch");
        fs::create_dir_all(mirror.join("bin")).expect("mirror bin");
        fs::create_dir_all(mirror.join("in")).expect("mirror in");
        mk_dir_0700(&state);
        mk_dir_0700(&scratch);

        let entry_bytes = format!("#!/bin/sh\necho native-{tag}\n").into_bytes();
        let input_bytes = format!("input-payload-{tag}\n").into_bytes();
        fs::write(mirror.join("bin/native_worker"), &entry_bytes).expect("write entry");
        fs::write(mirror.join("in/brief.txt"), &input_bytes).expect("write input");

        let place = Place::whole_world(tid(&format!("world-{tag}")));
        let control_place = Place::whole_world(tid(&format!("ctrl-{tag}")));
        let machine = tid(&format!("machine-{tag}"));
        let room = tid(&format!("room-{tag}"));
        let lead = tid(&format!("lead-{tag}"));
        let carrier = tid(&format!("carrier-{tag}"));
        let builder = tid(&format!("builder-{tag}"));
        let line = tid(&format!("line-{tag}"));
        let request = tid(&format!("request-{tag}"));
        let task = tid(&format!("task-{tag}"));
        let given = tid(&format!("given-{tag}"));
        let grant = tid(&format!("grant-{tag}"));
        let ticket_id = tid(&format!("ticket-{tag}"));
        let workload = tid(&format!("workload-{tag}"));
        let rule_rev = tid(&format!("rule-{tag}"));
        let offer_rev = tid(&format!("offer-{tag}"));

        let scope = LocalScope {
            machine,
            place,
            room,
            lead,
            mirror,
            state,
            scratch,
            account: "worker-acct".into(),
            line,
            unit: Name::new("second"),
        };

        let dispatch = Dispatch {
            ticket: ticket_id,
            target: ReturnPath {
                place,
                lead,
                carrier,
                room,
                request,
                task,
                dispatch: given,
                attempt: None,
                grant,
            },
            assignment: DispatchSeen {
                task,
                place,
                given,
                by: lead,
                to: builder,
                attempt: None,
                revision: 1,
                digest: file_hash(b"brief-v1"),
                versions: vec![],
            },
            role: "build".into(),
            need: "source".into(),
            prompt: "build one native step".into(),
            difficulty: Difficulty::Hardest,
            effort: Some("high".into()),
            offer: None,
            product: Product::Result,
            entry: "bin/native_worker".into(),
            inputs: vec![("in/brief.txt".into(), file_hash(&input_bytes))],
            order: PlaceArgs {
                workload,
                request: None,
                cutoff_ms: Some(30_000),
                limits: Limits {
                    machines: vec![machine],
                    ..Limits::default()
                },
                wishes: Wishes::default(),
                class: OrderClass::Normal,
                wait: Wait::Until(Moment(20_000)),
                retry_on: vec![],
                rent_from: None,
                after: None,
                output_to: Some(request),
            },
            deadline: Moment(60_000),
            unit: "second".into(),
        };

        let offer_name = "offer-alpha".to_string();
        let cat = StaticCatalogue {
            facts: LiveFacts {
                person: lead,
                at: Moment(10_000),
                rule_revision: rule_rev,
                roles: SettingValue::Map(BTreeMap::from([(
                    "build.hardest".into(),
                    SettingValue::List(vec![SettingValue::Text(offer_name.clone())]),
                )])),
                offers: BTreeMap::from([(
                    offer_name.clone(),
                    OfferFacts {
                        account: "acct-alpha".into(),
                        revision: offer_rev,
                        gate_open: true,
                        allowed_needs: vec!["source".into()],
                        quota_left: 100,
                        model_room: 8,
                        family: "fam".into(),
                        reviewer: None,
                        subscription: Some(AccountTime {
                            seconds_left: 3_600,
                            in_use: 0,
                            concurrent_cap: 1,
                        }),
                        cost_micro_usd: 0,
                    },
                )]),
                total_room: 16,
                reviewers: BTreeMap::new(),
            },
            shown: OffersShownOnRoutes {
                offers: OffersShown {
                    role: "build.hardest".into(),
                    able: vec![OfferAble {
                        offer: offer_name.clone(),
                        model: "fam/alpha-1".into(),
                        provider: "prov-alpha".into(),
                        locality: Locality::ThirdParty,
                        paid: PaidBy::Plan,
                    }],
                    unable: vec![],
                },
                routes: vec![OfferRoute {
                    offer: offer_name.clone(),
                    route_name: route_name_of(&offer_name),
                    host: Some("model.example".into()),
                }],
            },
        };

        let ticket = prepare(&dispatch, &cat).expect("prepare ticket");
        let selection = decode_selection(&ticket.rule).expect("decode selection");
        let order = order_id_for_ticket(&ticket);
        let key = attempt_key_for(order, 1);
        let spec = UnitSpec {
            entry: "bin/native_worker".into(),
            pin: ContentHash::of(&entry_bytes),
            inputs: vec![("in/brief.txt".into(), ContentHash::of(&input_bytes))],
            tasks: 16,
            grace_ms: 2_000,
        };

        let rev_place = tid(&format!("rev-place-{tag}"));
        let rev_ctrl = tid(&format!("rev-ctrl-{tag}"));
        let (cp, stop_revisions) = if with_control {
            (
                Some(control_place),
                vec![(place, rev_place), (control_place, rev_ctrl)],
            )
        } else {
            (None, vec![(place, rev_place)])
        };

        let req = BindRequest {
            dispatch,
            selection,
            ticket,
            spec,
            key,
            control_place: cp,
            stop_revisions: stop_revisions.clone(),
        };
        let win = WinAuthority {
            win_id: tid(&format!("win-{tag}")),
            place,
            control_place: cp,
            ordering_person: lead,
            carrier,
            stop_revisions,
            active: true,
        };

        Fixture {
            _tmp: tmp,
            scope,
            req,
            win,
        }
    }

    #[test]
    fn bind_arm_disarm_recover_and_exchange_laws() {
        let f = make_fixture("core", true);
        assert!(!is_native_pin(&f.scope, "bin/native_worker").unwrap());

        let bound = bind(&f.scope, &f.req).expect("bind succeeds");
        assert!(bound.armed.is_none());
        assert_eq!(bound.attempt, 1);
        assert_eq!(bound.ordering_person, f.req.ticket.target.lead);
        assert_eq!(bound.carrier, f.req.ticket.target.carrier);
        assert_eq!(bound.selected_model, "fam/alpha-1");
        assert!(is_native_pin(&f.scope, "bin/native_worker").unwrap());

        // Idempotent bind replay returns identical record.
        assert_eq!(bind(&f.scope, &f.req).unwrap(), bound);

        // Wrong key returns KeyMismatch.
        let mut bad_key = f.req.clone();
        bad_key.key = attempt_key_for(bound.order, 2);
        assert_eq!(bind(&f.scope, &bad_key), Err(Error::KeyMismatch));

        // Conflated ordering person and carrier rejected.
        let mut conflated = f.req.clone();
        conflated.dispatch.target.carrier = conflated.dispatch.target.lead;
        conflated.ticket.target.carrier = conflated.ticket.target.lead;
        assert_eq!(bind(&f.scope, &conflated), Err(Error::Invalid));

        // Unarmed exchange denied; recovery strictly for ordering_person.
        assert_eq!(
            record_exchange(&f.scope, bound.key, 0, b"req", b"res"),
            Err(Error::Denied)
        );
        assert_eq!(
            recover_for_lead(&f.scope, bound.carrier, bound.key),
            Err(Error::Denied)
        );
        assert_eq!(
            recover_for_lead(&f.scope, bound.ordering_person, bound.key),
            Ok(bound.clone())
        );

        // Invalid arm cases.
        let mut inactive = f.win.clone();
        inactive.active = false;
        assert_eq!(arm(&f.scope, bound.key, inactive), Err(Error::Invalid));

        let mut zero_win = f.win.clone();
        zero_win.win_id = zero_id();
        assert_eq!(arm(&f.scope, bound.key, zero_win), Err(Error::Invalid));

        // Valid arm enables bounded exchanges.
        let armed = arm(&f.scope, bound.key, f.win.clone()).expect("arm succeeds");
        assert_eq!(armed.armed, Some(f.win.clone()));

        let ex0 = record_exchange(&f.scope, bound.key, 0, b"req-0", b"res-0").expect("ex0");
        assert_eq!(ex0.ordinal, 0);
        assert_eq!(ex0.request_bytes, 5);
        assert_eq!(ex0.result_bytes, 5);
        assert_eq!(
            record_exchange(&f.scope, bound.key, 0, b"req-0", b"res-0"),
            Ok(ex0.clone())
        );
        assert_eq!(
            record_exchange(&f.scope, bound.key, 0, b"req-other", b"res-0"),
            Err(Error::Conflict)
        );
        assert_eq!(
            record_exchange(&f.scope, bound.key, 2, b"req-2", b"res-2"),
            Err(Error::Invalid)
        );
        assert_eq!(
            record_exchange(&f.scope, bound.key, 1, b"", b"res-1"),
            Err(Error::Invalid)
        );
        let too_big = vec![b'x'; MAX_EXCHANGE_BYTES + 1];
        assert_eq!(
            record_exchange(&f.scope, bound.key, 1, &too_big, b"res-1"),
            Err(Error::Invalid)
        );
        assert_eq!(
            record_exchange(&f.scope, bound.key, MAX_EXCHANGE_ORDINALS, b"r", b"s"),
            Err(Error::Invalid)
        );

        let ex1 = record_exchange(&f.scope, bound.key, 1, b"req-1", b"res-1").expect("ex1");
        assert_eq!(
            read_exchanges(&f.scope, bound.ordering_person, bound.key),
            Ok(vec![ex0, ex1])
        );
        assert_eq!(
            read_exchanges(&f.scope, bound.carrier, bound.key),
            Err(Error::Denied)
        );

        // Disarm revokes WinAuthority while keeping pin reservation intact.
        let disarmed = disarm(&f.scope, bound.key).expect("disarm succeeds");
        assert!(disarmed.armed.is_none());
        assert!(is_native_pin(&f.scope, "bin/native_worker").unwrap());
        assert_eq!(
            record_exchange(&f.scope, bound.key, 2, b"req-2", b"res-2"),
            Err(Error::Denied)
        );
    }

    #[test]
    fn pin_conflict_and_ticket_conflict_enforced() {
        let f = make_fixture("conflict", false);
        let bound = bind(&f.scope, &f.req).expect("first bind");

        // Rebinding same entry with a different pin hash yields PinConflict.
        let alt_bytes = b"#!/bin/sh\necho different-binary\n";
        fs::write(f.scope.mirror.join("bin/native_worker"), alt_bytes).expect("swap mirror");
        let mut req2 = f.req.clone();
        req2.spec.pin = ContentHash::of(alt_bytes);
        req2.dispatch.target.request = tid("request-conflict-2");
        req2.dispatch.order.output_to = Some(req2.dispatch.target.request);
        req2.ticket.target.request = req2.dispatch.target.request;
        req2.ticket.order.output_to = Some(req2.dispatch.target.request);
        req2.dispatch.ticket = tid("ticket-conflict-2");
        req2.ticket.ticket = req2.dispatch.ticket;
        req2.key = attempt_key_for(order_id_for_ticket(&req2.ticket), 1);
        assert_eq!(bind(&f.scope, &req2), Err(Error::PinConflict));

        // Restore original mirror binary and test ticket conflict under a different key.
        fs::write(
            f.scope.mirror.join("bin/native_worker"),
            b"#!/bin/sh\necho native-conflict\n",
        )
        .expect("restore mirror");
        let mut req3 = f.req.clone();
        req3.dispatch.target.request = tid("request-conflict-3");
        req3.dispatch.order.output_to = Some(req3.dispatch.target.request);
        req3.ticket.target.request = req3.dispatch.target.request;
        req3.ticket.order.output_to = Some(req3.dispatch.target.request);
        req3.key = attempt_key_for(order_id_for_ticket(&req3.ticket), 1);
        assert_ne!(req3.key, bound.key);
        assert_eq!(bind(&f.scope, &req3), Err(Error::Conflict));
    }

    #[test]
    fn canonical_entry_pin_spellings_and_bind_strictness() {
        for spelling in [
            "bin/native_worker",
            "bin//native_worker",
            "bin///native_worker",
            "bin/./native_worker",
            "bin/././native_worker",
            "bin/native_worker/",
            "bin/native_worker//",
            "bin/native_worker/.",
            "bin/native_worker/./",
        ] {
            assert_eq!(
                CanonicalEntry::parse(spelling)
                    .as_ref()
                    .map(CanonicalEntry::as_str),
                Some("bin/native_worker"),
                "expected canonical match for {spelling:?}"
            );
        }
        for spelling in ["worker", "worker/", "worker//", "worker/.", "worker/./"] {
            assert_eq!(
                CanonicalEntry::parse(spelling)
                    .as_ref()
                    .map(CanonicalEntry::as_str),
                Some("worker"),
                "expected single-component canonical match for {spelling:?}"
            );
        }
        for non_plain in [
            "",
            "/",
            "/bin/native_worker",
            ".",
            "./",
            "./worker",
            "./bin/native_worker",
            "..",
            "../worker",
            "../bin/native_worker",
            "bin/../native_worker",
            "bin/native_worker/..",
        ] {
            assert_eq!(
                CanonicalEntry::parse(non_plain),
                None,
                "expected None for non-plain {non_plain:?}"
            );
        }

        let f = make_fixture("canonical", false);
        // bind keeps strict is_plain_rel validation and rejects non-canonical spellings.
        for non_canonical in [
            "bin//native_worker",
            "bin/./native_worker",
            "bin/native_worker/",
            "bin/native_worker/.",
        ] {
            let mut bad = f.req.clone();
            bad.spec.entry = non_canonical.into();
            bad.ticket.entry = non_canonical.into();
            bad.dispatch.entry = non_canonical.into();
            assert_eq!(bind(&f.scope, &bad), Err(Error::Invalid));
        }

        let bound = bind(&f.scope, &f.req).expect("canonical bind succeeds");
        for spelling in [
            "bin/native_worker",
            "bin//native_worker",
            "bin/./native_worker",
            "bin/native_worker/",
            "bin/native_worker/.",
        ] {
            assert!(
                is_native_pin(&f.scope, spelling).unwrap(),
                "is_native_pin must match {spelling:?}"
            );
        }
        for non_pin in [
            "",
            "/bin/native_worker",
            "../bin/native_worker",
            "./bin/native_worker",
            "bin/other_worker",
        ] {
            assert!(
                !is_native_pin(&f.scope, non_pin).unwrap(),
                "is_native_pin must be false for {non_pin:?}"
            );
        }

        // Ordinary check_launch refuses every non-canonical plain spelling of a reserved pin.
        let ordinary_order = tid("ordinary-order");
        let ordinary_key = attempt_key_for(ordinary_order, 1);
        assert_ne!(ordinary_key, bound.key);
        let dummy_ask = ScopeLaunch {
            key: ordinary_key,
            scope_form: Name::new("linux-scope.unit"),
            spec: vec![],
            args: vec![],
            request: pack_gpu_jobs::forms::Request {
                threads: 1,
                memory_mib: 64,
                disk_mib: 64,
                devices: vec![],
                tools: vec![],
                whole_machine: false,
            },
            devices: vec![],
            cutoff_at: None,
            require: vec![],
            network: pack_gpu_jobs::forms::NETWORK_NONE,
            outputs: vec![],
        };
        for spelling in [
            "bin/native_worker",
            "bin//native_worker",
            "bin/./native_worker",
            "bin/native_worker/",
            "bin/native_worker/.",
        ] {
            let mut spec = f.req.spec.clone();
            spec.entry = spelling.into();
            let guard = check_launch(
                &f.scope,
                ordinary_key,
                ordinary_order,
                1,
                Some(f.scope.lead),
                &dummy_ask,
                &spec,
                None,
                false,
                true,
                &BTreeMap::new(),
            );
            assert!(
                matches!(
                    guard,
                    LaunchGuard::Refuse(
                        "reserved native entry pin cannot run on the ordinary path"
                    )
                ),
                "expected refusal on ordinary path for {spelling:?}"
            );
        }

        // Unreserved ordinary entry still returns LaunchGuard::NotNative.
        let mut unreserved_spec = f.req.spec.clone();
        unreserved_spec.entry = "bin/unreserved_worker".into();
        let guard = check_launch(
            &f.scope,
            ordinary_key,
            ordinary_order,
            1,
            Some(f.scope.lead),
            &dummy_ask,
            &unreserved_spec,
            None,
            false,
            true,
            &BTreeMap::new(),
        );
        assert!(matches!(guard, LaunchGuard::NotNative));

        // Legacy non-canonical stored pin key in state.pins is also matched via normalization.
        let mut legacy = NativeState::default();
        let legacy_pin = ContentHash::of(b"legacy");
        legacy
            .pins
            .insert("bin//legacy_worker/.".into(), legacy_pin);
        let legacy_canon = CanonicalEntry::parse("bin/legacy_worker").unwrap();
        assert!(legacy.has_pin(&legacy_canon));
        assert_eq!(legacy.pin_for(&legacy_canon), Some(legacy_pin));
        assert!(legacy.has_pin_conflict(&legacy_canon, ContentHash::of(b"other")));
        assert!(!legacy.has_pin_conflict(&legacy_canon, legacy_pin));
    }

    proptest! {
        #[test]
        fn order_id_depends_only_on_place_lead_request_never_carrier(
            lead_seed in any::<u64>(),
            carrier_a in any::<u64>(),
            carrier_b in any::<u64>(),
            req_seed in any::<u64>(),
            world_seed in any::<u64>(),
        ) {
            let f = make_fixture("prop-order", false);
            let mut t1 = f.req.ticket.clone();
            let place = Place::whole_world(Id::of(
                Purpose::new("test.prop.w"),
                &[&world_seed.to_le_bytes()],
            ));
            let lead = Id::of(Purpose::new("test.prop.l"), &[&lead_seed.to_le_bytes()]);
            let request = Id::of(Purpose::new("test.prop.r"), &[&req_seed.to_le_bytes()]);
            t1.target.place = place;
            t1.target.lead = lead;
            t1.target.request = request;
            t1.target.carrier = Id::of(Purpose::new("test.prop.c"), &[&carrier_a.to_le_bytes()]);

            let mut t2 = t1.clone();
            t2.target.carrier = Id::of(Purpose::new("test.prop.c"), &[&carrier_b.to_le_bytes()]);

            prop_assert_eq!(order_id_for_ticket(&t1), order_id_for_ticket(&t2));
            prop_assert_eq!(
                attempt_key_for(order_id_for_ticket(&t1), 1),
                attempt_key_for(order_id_for_ticket(&t2), 1)
            );
        }

        #[test]
        fn exchange_monotonicity_and_idempotency_hold(
            payloads in proptest::collection::vec(
                (
                    proptest::collection::vec(any::<u8>(), 1..64),
                    proptest::collection::vec(any::<u8>(), 1..64),
                ),
                1..8
            )
        ) {
            let f = make_fixture("prop-ex", false);
            let bound = bind(&f.scope, &f.req).unwrap();
            let _ = arm(&f.scope, bound.key, f.win.clone()).unwrap();

            let mut expected = Vec::new();
            for (idx, (req_bytes, res_bytes)) in payloads.iter().enumerate() {
                let ord = idx as u32;
                let rec = record_exchange(&f.scope, bound.key, ord, req_bytes, res_bytes).unwrap();
                prop_assert_eq!(rec.ordinal, ord);
                prop_assert_eq!(rec.request_digest, file_hash(req_bytes));
                prop_assert_eq!(rec.result_digest, file_hash(res_bytes));
                // Idempotent replay succeeds with identical record.
                let replay =
                    record_exchange(&f.scope, bound.key, ord, req_bytes, res_bytes).unwrap();
                prop_assert_eq!(replay, rec.clone());
                // Skipping ahead by +2 always fails as Invalid.
                prop_assert_eq!(
                    record_exchange(&f.scope, bound.key, ord + 2, req_bytes, res_bytes),
                    Err(Error::Invalid)
                );
                expected.push(rec);
            }
            let read_back = read_exchanges(&f.scope, bound.ordering_person, bound.key).unwrap();
            prop_assert_eq!(read_back, expected);
        }

        #[test]
        fn canonical_entry_matches_is_plain_and_path_components(
            raw in "[a-z0-9_./\\\\]{0,24}",
        ) {
            let parsed = CanonicalEntry::parse(&raw);
            let plain = is_plain(Path::new(&raw));
            prop_assert_eq!(parsed.is_some(), plain);
            if let Some(canonical) = parsed {
                prop_assert_eq!(CanonicalEntry::parse(canonical.as_str()), Some(canonical.clone()));
                let raw_components: Vec<_> = Path::new(&raw).components().collect();
                let canon_components: Vec<_> = Path::new(canonical.as_str()).components().collect();
                prop_assert_eq!(raw_components, canon_components);

                let mut state = NativeState::default();
                let pin = ContentHash::of(canonical.as_str().as_bytes());
                state.insert_pin(canonical.clone(), pin);
                let lookup = CanonicalEntry::parse(&raw).unwrap();
                prop_assert!(state.has_pin(&lookup));
                prop_assert_eq!(state.pin_for(&lookup), Some(pin));
            }
        }

        #[test]
        fn non_canonical_plain_decorations_match_canonical_pin(
            segments in proptest::collection::vec("[a-z][a-z0-9_]{0,6}", 1..=4),
            extra_slashes in proptest::collection::vec(1usize..=3, 1..=4),
            insert_dot in proptest::collection::vec(any::<bool>(), 1..=4),
            trailing_slash in any::<bool>(),
            trailing_dot in any::<bool>(),
        ) {
            let canonical_str = segments.join("/");
            let mut decorated = String::new();
            for (idx, seg) in segments.iter().enumerate() {
                if idx > 0 {
                    let slashes = extra_slashes[idx % extra_slashes.len()];
                    for _ in 0..slashes {
                        decorated.push('/');
                    }
                    if insert_dot[idx % insert_dot.len()] {
                        decorated.push_str("./");
                    }
                }
                decorated.push_str(seg);
            }
            if trailing_dot {
                decorated.push_str("/.");
            }
            if trailing_slash {
                decorated.push('/');
            }

            let parsed = CanonicalEntry::parse(&decorated);
            prop_assert!(is_plain(Path::new(&decorated)));
            prop_assert_eq!(parsed.as_ref().map(CanonicalEntry::as_str), Some(canonical_str.as_str()));
            if decorated != canonical_str {
                prop_assert!(!is_plain_rel(&decorated));
            }
        }
    }
}
