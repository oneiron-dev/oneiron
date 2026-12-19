//! Pure GPU admission check: evaluates measured host pressure and free memory
//! against Owner-verified effective marks.

use crate::fleet::STALE_AFTER_MS;
use crate::fleet::snapshot::{Load, Sample, Snapshot, Stamp};
use crate::forms::{Blocker, ScopeFacts};
use crate::{keys, scope_bounds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::BlobHash;
use serde::{Deserialize, Serialize};

/// Catalogue default for `gpu.machine.pressure_high_permille` (smaller is stricter).
pub const DEFAULT_PRESSURE_HIGH_PERMILLE: i64 = 900;
/// Catalogue default for `gpu.machine.free_floor_permille` (larger is stricter).
pub const DEFAULT_FREE_FLOOR_PERMILLE: i64 = 100;
/// Maximum valid stall-share permille (1000 = 100% stalled).
pub const PERMILLE_MAX: u32 = 1_000;
/// Capability bound advertised by a scope that carries a host load reader.
pub const READER_BOUND: Name = Name::new("gpu.require.load_reader");

/// Sample stream generation: membership epoch and boot counter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Generation {
    pub membership: u64,
    pub boot: u64,
}

impl Generation {
    pub fn of(stamp: &Stamp) -> Self {
        Self {
            membership: stamp.membership,
            boot: stamp.boot,
        }
    }
}

/// Verified effective value of one admission Setting on a machine.
///
/// Only `VerifiedMark::Owner` can ever hold an Owner's widest mark that waives
/// a measure's reading; catalogue defaults and unproved values cannot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerifiedMark {
    /// Catalogue default on genuine absence.
    Default(u64),
    /// Effective signed change proved against an Owner signer.
    Owner(u64),
    /// Unproved, delegated, ambiguous, negative, wrong type, stale fold, or weakened mark.
    Unproved,
}

impl VerifiedMark {
    pub fn value(self) -> Option<u64> {
        match self {
            Self::Default(v) | Self::Owner(v) => Some(v),
            Self::Unproved => None,
        }
    }

    pub fn is_valid(self) -> bool {
        !matches!(self, Self::Unproved)
    }

    /// True only when the Owner set `gpu.machine.pressure_high_permille >= 1000`.
    pub fn is_owner_widest_pressure(self) -> bool {
        matches!(self, Self::Owner(v) if v >= u64::from(PERMILLE_MAX))
    }

    /// True only when the Owner set `gpu.machine.free_floor_permille == 0`.
    pub fn is_owner_widest_memory(self) -> bool {
        matches!(self, Self::Owner(0))
    }
}

/// Verified effective admission marks for one machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectiveMarks {
    pub pressure_high_permille: VerifiedMark,
    pub free_floor_permille: VerifiedMark,
    pub stale_after_ms: VerifiedMark,
}

impl EffectiveMarks {
    pub fn defaults() -> Self {
        Self {
            pressure_high_permille: VerifiedMark::Default(DEFAULT_PRESSURE_HIGH_PERMILLE as u64),
            free_floor_permille: VerifiedMark::Default(DEFAULT_FREE_FLOOR_PERMILLE as u64),
            stale_after_ms: VerifiedMark::Default(super::STALE as u64),
        }
    }

    pub fn unproved() -> Self {
        Self {
            pressure_high_permille: VerifiedMark::Unproved,
            free_floor_permille: VerifiedMark::Unproved,
            stale_after_ms: VerifiedMark::Unproved,
        }
    }
}

/// Signing act identity and timestamp of an Owner-verified setting value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkOrigin {
    pub act: Id,
    pub at: Moment,
}

/// Signing act origins for the three admission marks when backed by Owner acts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarkOrigins {
    pub pressure_high_permille: Option<MarkOrigin>,
    pub free_floor_permille: Option<MarkOrigin>,
    pub stale_after_ms: Option<MarkOrigin>,
}

/// Owner-verified policy observation published by a machine beside its offer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyObservation {
    pub machine: Id,
    pub offer_seen_at: Moment,
    pub offer_hash: BlobHash,
    pub generation: Option<Generation>,
    pub measured: bool,
    pub marks: EffectiveMarks,
    pub origins: MarkOrigins,
}

/// Monotonic enrollment marker written when `gpu.machine.observe` publishes a reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnrolledMarker {
    pub machine: Id,
    pub first_generation: Generation,
    pub highest_generation: Generation,
}

/// Stored row payload of the `gpu.admission` table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdmissionRecord {
    Policy(PolicyObservation),
    Enrolled(EnrolledMarker),
}

/// Current stamped observations for one machine at assessment time.
#[derive(Clone, Copy, Debug)]
pub struct Observations<'a> {
    pub snapshot: Option<&'a Snapshot>,
    pub pending: Option<&'a Sample>,
    pub reading_required: bool,
    pub policy_paired: bool,
    pub expected_generation: Option<Generation>,
}

/// True when the installed scope advertises a host load reader.
pub fn scope_carries_reader(facts: &ScopeFacts) -> bool {
    scope_bounds::missing(&facts.bounds, &[READER_BOUND]).is_empty()
}

/// True for the four measured admission blocker words.
pub fn is_admission_word(word: &Name) -> bool {
    [
        words::PRESSURE_HIGH,
        words::FREE_MEMORY_LOW,
        words::PRESSURE_UNKNOWN,
        words::FREE_MEMORY_UNKNOWN,
    ]
    .contains(word)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MeasureVerdict {
    Ok,
    Closed,
    Unknown,
}

#[derive(Clone, Copy, Debug)]
enum LoadSource<'a> {
    Published(&'a Load),
    Unincorporated {
        head: Option<&'a Load>,
        pending: Option<&'a Load>,
        stale: bool,
    },
    Unavailable {
        stale: bool,
    },
}

fn blocker(word: Name, machine: Id, key: Name) -> Blocker {
    Blocker {
        word,
        machine: Some(machine),
        key: Some(key),
        clears_at: None,
    }
}

fn unknown_pair(machine: Id, pressure_key: Name, memory_key: Name) -> Vec<Blocker> {
    vec![
        blocker(words::PRESSURE_UNKNOWN, machine, pressure_key),
        blocker(words::FREE_MEMORY_UNKNOWN, machine, memory_key),
    ]
}

fn stamp_status(
    stamp: &Stamp,
    machine: Id,
    expected_gen: Option<Generation>,
    stale_after_ms: u64,
    now: Moment,
) -> Result<(), bool> {
    if stamp.machine != machine || stamp.at > now {
        return Err(false);
    }
    if expected_gen.is_some_and(|exp| Generation::of(stamp) != exp) {
        return Err(false);
    }
    if now.0 - stamp.at.0 > stale_after_ms {
        return Err(true);
    }
    Ok(())
}

fn classify_observations<'a>(
    machine: Id,
    obs: &Observations<'a>,
    stale_after_ms: u64,
    now: Moment,
) -> LoadSource<'a> {
    match (obs.snapshot, obs.pending) {
        (None, None) => LoadSource::Unavailable { stale: false },
        (None, Some(pending)) => classify_pending_only(machine, pending, stale_after_ms, now),
        (Some(head), None) => {
            classify_head_only(machine, head, obs.expected_generation, stale_after_ms, now)
        }
        (Some(head), Some(pending)) => {
            if pending.stamp == head.stamp || head.stamp.follows(&pending.stamp) {
                classify_head_only(machine, head, obs.expected_generation, stale_after_ms, now)
            } else {
                let head_res = stamp_status(
                    &head.stamp,
                    machine,
                    obs.expected_generation,
                    stale_after_ms,
                    now,
                );
                let pend_res = stamp_status(&pending.stamp, machine, None, stale_after_ms, now);
                let stale = pend_res == Err(true) || (pend_res.is_err() && head_res == Err(true));
                LoadSource::Unincorporated {
                    head: head_res.ok().map(|()| &head.load),
                    pending: pend_res.ok().map(|()| &pending.load),
                    stale,
                }
            }
        }
    }
}

fn classify_pending_only<'a>(
    machine: Id,
    pending: &'a Sample,
    stale_after_ms: u64,
    now: Moment,
) -> LoadSource<'a> {
    match stamp_status(&pending.stamp, machine, None, stale_after_ms, now) {
        Ok(()) => LoadSource::Unincorporated {
            head: None,
            pending: Some(&pending.load),
            stale: false,
        },
        Err(stale) => LoadSource::Unavailable { stale },
    }
}

fn classify_head_only<'a>(
    machine: Id,
    head: &'a Snapshot,
    expected_gen: Option<Generation>,
    stale_after_ms: u64,
    now: Moment,
) -> LoadSource<'a> {
    match stamp_status(&head.stamp, machine, expected_gen, stale_after_ms, now) {
        Ok(()) => LoadSource::Published(&head.load),
        Err(stale) => LoadSource::Unavailable { stale },
    }
}

fn eval_pressure(load: &Load, high: u64) -> MeasureVerdict {
    match load.pressure {
        Some(p) if p <= PERMILLE_MAX => {
            if u128::from(p) > u128::from(high) {
                MeasureVerdict::Closed
            } else {
                MeasureVerdict::Ok
            }
        }
        _ => MeasureVerdict::Unknown,
    }
}

fn eval_memory(load: &Load, floor: u64) -> MeasureVerdict {
    match &load.ram {
        Some(ram) if ram.total > 0 && ram.free <= ram.total => {
            if u128::from(ram.free) * 1_000 < u128::from(ram.total) * u128::from(floor) {
                MeasureVerdict::Closed
            } else {
                MeasureVerdict::Ok
            }
        }
        _ => MeasureVerdict::Unknown,
    }
}

fn check_unmeasured(machine: Id, marks: &EffectiveMarks) -> Vec<Blocker> {
    let mut out = Vec::new();
    if !marks.pressure_high_permille.is_valid() {
        out.push(blocker(
            words::PRESSURE_UNKNOWN,
            machine,
            keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        ));
    }
    if !marks.free_floor_permille.is_valid() {
        out.push(blocker(
            words::FREE_MEMORY_UNKNOWN,
            machine,
            keys::MACHINE_FREE_FLOOR_PERMILLE,
        ));
    }
    out
}

fn check_published(machine: Id, load: &Load, marks: &EffectiveMarks) -> Vec<Blocker> {
    let mut out = Vec::new();
    if let Some(reason) = pressure_on_load(machine, load, marks.pressure_high_permille) {
        out.push(reason);
    }
    if let Some(reason) = memory_on_load(machine, load, marks.free_floor_permille) {
        out.push(reason);
    }
    out
}

fn pressure_on_load(machine: Id, load: &Load, mark: VerifiedMark) -> Option<Blocker> {
    if mark.is_owner_widest_pressure() {
        return None;
    }
    let Some(high) = mark.value() else {
        return Some(blocker(
            words::PRESSURE_UNKNOWN,
            machine,
            keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        ));
    };
    match eval_pressure(load, high) {
        MeasureVerdict::Ok => None,
        MeasureVerdict::Closed => Some(blocker(
            words::PRESSURE_HIGH,
            machine,
            keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        )),
        MeasureVerdict::Unknown => Some(blocker(
            words::PRESSURE_UNKNOWN,
            machine,
            keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        )),
    }
}

fn memory_on_load(machine: Id, load: &Load, mark: VerifiedMark) -> Option<Blocker> {
    if mark.is_owner_widest_memory() {
        return None;
    }
    let Some(floor) = mark.value() else {
        return Some(blocker(
            words::FREE_MEMORY_UNKNOWN,
            machine,
            keys::MACHINE_FREE_FLOOR_PERMILLE,
        ));
    };
    match eval_memory(load, floor) {
        MeasureVerdict::Ok => None,
        MeasureVerdict::Closed => Some(blocker(
            words::FREE_MEMORY_LOW,
            machine,
            keys::MACHINE_FREE_FLOOR_PERMILLE,
        )),
        MeasureVerdict::Unknown => Some(blocker(
            words::FREE_MEMORY_UNKNOWN,
            machine,
            keys::MACHINE_FREE_FLOOR_PERMILLE,
        )),
    }
}

fn check_unavailable(machine: Id, marks: &EffectiveMarks, stale: bool) -> Vec<Blocker> {
    let mut out = Vec::new();
    if !marks.pressure_high_permille.is_owner_widest_pressure() {
        let key = if stale && marks.pressure_high_permille.is_valid() {
            STALE_AFTER_MS
        } else {
            keys::MACHINE_PRESSURE_HIGH_PERMILLE
        };
        out.push(blocker(words::PRESSURE_UNKNOWN, machine, key));
    }
    if !marks.free_floor_permille.is_owner_widest_memory() {
        let key = if stale && marks.free_floor_permille.is_valid() {
            STALE_AFTER_MS
        } else {
            keys::MACHINE_FREE_FLOOR_PERMILLE
        };
        out.push(blocker(words::FREE_MEMORY_UNKNOWN, machine, key));
    }
    out
}

fn unincorporated_pressure(
    machine: Id,
    head: Option<&Load>,
    pending: Option<&Load>,
    mark: VerifiedMark,
) -> Option<Blocker> {
    if mark.is_owner_widest_pressure() {
        return None;
    }
    let Some(high) = mark.value() else {
        return Some(blocker(
            words::PRESSURE_UNKNOWN,
            machine,
            keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        ));
    };
    let closed = [head, pending]
        .into_iter()
        .flatten()
        .any(|load| eval_pressure(load, high) == MeasureVerdict::Closed);
    if closed {
        return Some(blocker(
            words::PRESSURE_HIGH,
            machine,
            keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        ));
    }
    let pending_unknown =
        pending.is_some_and(|load| eval_pressure(load, high) == MeasureVerdict::Unknown);
    pending_unknown.then(|| {
        blocker(
            words::PRESSURE_UNKNOWN,
            machine,
            keys::MACHINE_PRESSURE_HIGH_PERMILLE,
        )
    })
}

fn unincorporated_memory(
    machine: Id,
    head: Option<&Load>,
    pending: Option<&Load>,
    mark: VerifiedMark,
) -> Option<Blocker> {
    if mark.is_owner_widest_memory() {
        return None;
    }
    let Some(floor) = mark.value() else {
        return Some(blocker(
            words::FREE_MEMORY_UNKNOWN,
            machine,
            keys::MACHINE_FREE_FLOOR_PERMILLE,
        ));
    };
    let closed = [head, pending]
        .into_iter()
        .flatten()
        .any(|load| eval_memory(load, floor) == MeasureVerdict::Closed);
    if closed {
        return Some(blocker(
            words::FREE_MEMORY_LOW,
            machine,
            keys::MACHINE_FREE_FLOOR_PERMILLE,
        ));
    }
    let pending_unknown =
        pending.is_some_and(|load| eval_memory(load, floor) == MeasureVerdict::Unknown);
    pending_unknown.then(|| {
        blocker(
            words::FREE_MEMORY_UNKNOWN,
            machine,
            keys::MACHINE_FREE_FLOOR_PERMILLE,
        )
    })
}

fn check_unincorporated(
    machine: Id,
    head: Option<&Load>,
    pending: Option<&Load>,
    marks: &EffectiveMarks,
    stale: bool,
) -> Vec<Blocker> {
    let mut direct = Vec::new();
    if let Some(b) = unincorporated_pressure(machine, head, pending, marks.pressure_high_permille) {
        direct.push(b);
    }
    if let Some(b) = unincorporated_memory(machine, head, pending, marks.free_floor_permille) {
        direct.push(b);
    }
    if !direct.is_empty() {
        return direct;
    }
    check_unavailable(machine, marks, stale)
}

/// Flags proving a peer's observed signing act was also observed by another machine
/// (possible only for a `SettingPlace::Vault` act, never a `SettingPlace::Machine` act).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SharedVaultOrigins {
    pub pressure_high_permille: bool,
    pub free_floor_permille: bool,
    pub stale_after_ms: bool,
}

#[derive(Clone, Copy)]
struct ThresholdRule {
    default: u64,
    higher_is_wider: bool,
}

fn is_strictly_wider(a: u64, b: u64, higher_is_wider: bool) -> bool {
    if higher_is_wider { a > b } else { a < b }
}

fn reconcile_threshold_mark(
    peer: VerifiedMark,
    peer_origin: Option<MarkOrigin>,
    shared_vault_origin: bool,
    home: VerifiedMark,
    home_origin: Option<MarkOrigin>,
    rule: ThresholdRule,
) -> VerifiedMark {
    let home_wider_than_default = match home {
        VerifiedMark::Owner(h) => is_strictly_wider(h, rule.default, rule.higher_is_wider),
        _ => false,
    };
    let origin_changed = shared_vault_origin && home_origin != peer_origin;
    match (peer, home) {
        // Under SmallerIsStricter / LargerIsStricter, a value strictly wider than default
        // can only come from SettingPlace::Vault (never SettingPlace::Machine(home) alone).
        (VerifiedMark::Default(_), VerifiedMark::Owner(h)) if home_wider_than_default => {
            VerifiedMark::Owner(h)
        }
        (VerifiedMark::Owner(p), VerifiedMark::Owner(h))
            if home_wider_than_default
                && origin_changed
                && is_strictly_wider(h, p, rule.higher_is_wider) =>
        {
            VerifiedMark::Owner(h)
        }
        (VerifiedMark::Unproved, VerifiedMark::Owner(h))
            if home_wider_than_default && origin_changed =>
        {
            VerifiedMark::Owner(h)
        }
        // home == Default proves Vault is absent (cleared): revert Vault-widened or shared Vault acts,
        // while preserving local Machine(peer) overrides and local Machine(peer) delegate taints.
        (VerifiedMark::Owner(p), VerifiedMark::Default(d))
            if d == rule.default
                && (is_strictly_wider(p, d, rule.higher_is_wider) || shared_vault_origin) =>
        {
            VerifiedMark::Default(d)
        }
        (VerifiedMark::Unproved, VerifiedMark::Default(d))
            if d == rule.default && shared_vault_origin =>
        {
            VerifiedMark::Default(d)
        }
        // Unproved change on home (e.g. Vault delegate relaxation or unreadable/conflicted fold)
        // never opens a peer; an Owner's SettingPlace::Machine(home) never produces Unproved.
        (_, VerifiedMark::Unproved) => VerifiedMark::Unproved,
        // Tighter Owner marks on home (<= default pressure / >= default floor) cannot be
        // distinguished from SettingPlace::Machine(home) without projecting onto peers;
        // peer refreshes on LOOP_SERVE and enforces its own live policy before launch.
        _ => peer,
    }
}

fn reconcile_stale_mark(
    peer: VerifiedMark,
    shared_vault_origin: bool,
    home: VerifiedMark,
) -> VerifiedMark {
    let default = super::STALE as u64;
    match (peer, home) {
        (VerifiedMark::Unproved, VerifiedMark::Default(d))
            if d == default && shared_vault_origin =>
        {
            VerifiedMark::Default(d)
        }
        (_, VerifiedMark::Unproved) => VerifiedMark::Unproved,
        _ => peer,
    }
}

/// Reconciles a peer's offer-bound marks with mathematically provable Vault-level changes
/// on the placing machine without ever projecting the issuer's own machine-scoped Settings
/// onto another machine or erasing a peer's local machine-scoped override or delegate taint.
pub(crate) fn reconcile_vault_marks(
    peer: EffectiveMarks,
    peer_origins: MarkOrigins,
    shared: SharedVaultOrigins,
    home: EffectiveMarks,
    home_origins: MarkOrigins,
) -> EffectiveMarks {
    EffectiveMarks {
        pressure_high_permille: reconcile_threshold_mark(
            peer.pressure_high_permille,
            peer_origins.pressure_high_permille,
            shared.pressure_high_permille,
            home.pressure_high_permille,
            home_origins.pressure_high_permille,
            ThresholdRule {
                default: DEFAULT_PRESSURE_HIGH_PERMILLE as u64,
                higher_is_wider: true,
            },
        ),
        free_floor_permille: reconcile_threshold_mark(
            peer.free_floor_permille,
            peer_origins.free_floor_permille,
            shared.free_floor_permille,
            home.free_floor_permille,
            home_origins.free_floor_permille,
            ThresholdRule {
                default: DEFAULT_FREE_FLOOR_PERMILLE as u64,
                higher_is_wider: false,
            },
        ),
        stale_after_ms: reconcile_stale_mark(
            peer.stale_after_ms,
            shared.stale_after_ms,
            home.stale_after_ms,
        ),
    }
}

/// Pure admission check: evaluates `machine` using its current stamped observations
/// and verified effective marks at `now`. Returns ordered blockers (pressure then
/// memory, at most once each).
pub fn check(
    machine: Id,
    observations: &Observations<'_>,
    marks: &EffectiveMarks,
    now: Moment,
) -> Vec<Blocker> {
    if !observations.policy_paired {
        return unknown_pair(
            machine,
            keys::MACHINE_PRESSURE_HIGH_PERMILLE,
            keys::MACHINE_FREE_FLOOR_PERMILLE,
        );
    }
    let Some(stale_after_ms) = marks.stale_after_ms.value() else {
        return unknown_pair(machine, STALE_AFTER_MS, STALE_AFTER_MS);
    };
    let required = observations.reading_required
        || observations.snapshot.is_some()
        || observations.pending.is_some();
    if !required {
        return check_unmeasured(machine, marks);
    }
    match classify_observations(machine, observations, stale_after_ms, now) {
        LoadSource::Published(load) => check_published(machine, load, marks),
        LoadSource::Unincorporated {
            head,
            pending,
            stale,
        } => check_unincorporated(machine, head, pending, marks, stale),
        LoadSource::Unavailable { stale } => check_unavailable(machine, marks, stale),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocker::{self, Clearing};
    use crate::fleet::snapshot::Capacity;
    use core_pack_api::base::fingerprint::Purpose;

    fn machine(tag: &str) -> Id {
        Id::of(Purpose::new("gpu.test_admission"), &[tag.as_bytes()])
    }

    fn load_with(pressure: Option<u32>, ram: Option<Capacity>) -> Load {
        Load {
            threads: None,
            ram,
            unheld_mib: Some(0),
            load_milli: Some(99_999),
            pressure,
            cards: Vec::new(),
            running: Vec::new(),
            strengths: Vec::new(),
        }
    }

    fn ram(total: u64, free: u64) -> Capacity {
        Capacity {
            total,
            free,
            leased: total,
            ceiling: total,
        }
    }

    fn snap(m: Id, membership: u64, boot: u64, seq: u64, at: u64, load: Load) -> Snapshot {
        Snapshot {
            stamp: Stamp {
                machine: m,
                membership,
                boot,
                seq,
                at: Moment(at),
            },
            age_ms: 0,
            stale: false,
            load,
            places: Vec::new(),
        }
    }

    fn words_of(bs: &[Blocker]) -> Vec<Name> {
        bs.iter().map(|b| b.word.clone()).collect()
    }

    #[test]
    fn equality_is_allowed_and_one_past_closes_independently() {
        let m = machine("m1");
        let marks = EffectiveMarks::defaults();
        let eq = snap(
            m,
            1,
            1,
            1,
            1_000,
            load_with(Some(900), Some(ram(1_000, 100))),
        );
        let obs = Observations {
            snapshot: Some(&eq),
            pending: None,
            reading_required: true,
            policy_paired: true,
            expected_generation: Some(Generation {
                membership: 1,
                boot: 1,
            }),
        };
        assert_eq!(check(m, &obs, &marks, Moment(61_000)), Vec::new());

        let high_p = snap(
            m,
            1,
            1,
            2,
            1_000,
            load_with(Some(901), Some(ram(1_000, 100))),
        );
        let out_p = check(
            m,
            &Observations {
                snapshot: Some(&high_p),
                ..obs
            },
            &marks,
            Moment(1_000),
        );
        assert_eq!(words_of(&out_p), vec![words::PRESSURE_HIGH]);
        assert_eq!(out_p[0].machine, Some(m));
        assert_eq!(out_p[0].key, Some(keys::MACHINE_PRESSURE_HIGH_PERMILLE));
        assert_eq!(out_p[0].clears_at, None);
        assert_eq!(blocker::clearing(&out_p[0].word), Clearing::Standing);

        let low_m = snap(
            m,
            1,
            1,
            3,
            1_000,
            load_with(Some(900), Some(ram(1_000, 99))),
        );
        let out_m = check(
            m,
            &Observations {
                snapshot: Some(&low_m),
                ..obs
            },
            &marks,
            Moment(1_000),
        );
        assert_eq!(words_of(&out_m), vec![words::FREE_MEMORY_LOW]);
        assert_eq!(out_m[0].key, Some(keys::MACHINE_FREE_FLOOR_PERMILLE));

        let both = snap(m, 1, 1, 4, 1_000, load_with(Some(950), Some(ram(1_000, 0))));
        let out_both = check(
            m,
            &Observations {
                snapshot: Some(&both),
                ..obs
            },
            &marks,
            Moment(1_000),
        );
        assert_eq!(
            words_of(&out_both),
            vec![words::PRESSURE_HIGH, words::FREE_MEMORY_LOW]
        );
    }

    #[test]
    fn widened_arithmetic_handles_huge_memory_totals_without_overflow() {
        let m = machine("wide");
        let marks = EffectiveMarks::defaults();
        let total = u64::MAX / 10;
        let ok_free = total / 10 + 1;
        let low_free = total / 10;
        let s_ok = snap(
            m,
            1,
            1,
            1,
            10,
            load_with(Some(0), Some(ram(total, ok_free))),
        );
        let s_low = snap(
            m,
            1,
            1,
            2,
            10,
            load_with(Some(0), Some(ram(total, low_free))),
        );
        let obs = |s| Observations {
            snapshot: Some(s),
            pending: None,
            reading_required: true,
            policy_paired: true,
            expected_generation: None,
        };
        assert_eq!(check(m, &obs(&s_ok), &marks, Moment(10)), Vec::new());
        assert_eq!(
            words_of(&check(m, &obs(&s_low), &marks, Moment(10))),
            vec![words::FREE_MEMORY_LOW]
        );
    }

    #[test]
    fn unavailable_conditions_fail_closed_and_stale_uses_freshness_key() {
        let m = machine("m2");
        let marks = EffectiveMarks::defaults();
        let fresh = snap(
            m,
            1,
            1,
            1,
            10_000,
            load_with(Some(100), Some(ram(1_000, 500))),
        );
        let obs = Observations {
            snapshot: Some(&fresh),
            pending: None,
            reading_required: true,
            policy_paired: true,
            expected_generation: Some(Generation {
                membership: 1,
                boot: 1,
            }),
        };

        let stale = check(m, &obs, &marks, Moment(70_001));
        assert_eq!(
            words_of(&stale),
            vec![words::PRESSURE_UNKNOWN, words::FREE_MEMORY_UNKNOWN]
        );
        assert_eq!(stale[0].key, Some(STALE_AFTER_MS));
        assert_eq!(stale[1].key, Some(STALE_AFTER_MS));

        let future = check(m, &obs, &marks, Moment(9_999));
        assert_eq!(
            words_of(&future),
            vec![words::PRESSURE_UNKNOWN, words::FREE_MEMORY_UNKNOWN]
        );
        assert_eq!(future[0].key, Some(keys::MACHINE_PRESSURE_HIGH_PERMILLE));

        let bad_gen = check(
            m,
            &Observations {
                expected_generation: Some(Generation {
                    membership: 1,
                    boot: 2,
                }),
                ..obs
            },
            &marks,
            Moment(10_000),
        );
        assert_eq!(
            words_of(&bad_gen),
            vec![words::PRESSURE_UNKNOWN, words::FREE_MEMORY_UNKNOWN]
        );

        let wrong_id = snap(
            machine("other"),
            1,
            1,
            1,
            10_000,
            load_with(Some(100), Some(ram(1_000, 500))),
        );
        let out_wrong = check(
            m,
            &Observations {
                snapshot: Some(&wrong_id),
                ..obs
            },
            &marks,
            Moment(10_000),
        );
        assert_eq!(
            words_of(&out_wrong),
            vec![words::PRESSURE_UNKNOWN, words::FREE_MEMORY_UNKNOWN]
        );

        let bad_units = snap(
            m,
            1,
            1,
            2,
            10_000,
            load_with(Some(1_001), Some(ram(1_000, 1_001))),
        );
        assert_eq!(
            words_of(&check(
                m,
                &Observations {
                    snapshot: Some(&bad_units),
                    ..obs
                },
                &marks,
                Moment(10_000),
            )),
            vec![words::PRESSURE_UNKNOWN, words::FREE_MEMORY_UNKNOWN]
        );

        let zero_total = snap(m, 1, 1, 3, 10_000, load_with(Some(100), Some(ram(0, 0))));
        assert_eq!(
            words_of(&check(
                m,
                &Observations {
                    snapshot: Some(&zero_total),
                    ..obs
                },
                &marks,
                Moment(10_000),
            )),
            vec![words::FREE_MEMORY_UNKNOWN]
        );
    }

    #[test]
    fn only_owners_widest_mark_waives_missing_reading() {
        let m = machine("m3");
        let obs = Observations {
            snapshot: None,
            pending: None,
            reading_required: true,
            policy_paired: true,
            expected_generation: None,
        };
        let default_widest = EffectiveMarks {
            pressure_high_permille: VerifiedMark::Default(1_000),
            free_floor_permille: VerifiedMark::Default(0),
            stale_after_ms: VerifiedMark::Default(60_000),
        };
        assert_eq!(
            words_of(&check(m, &obs, &default_widest, Moment(100))),
            vec![words::PRESSURE_UNKNOWN, words::FREE_MEMORY_UNKNOWN]
        );

        let only_pressure = EffectiveMarks {
            pressure_high_permille: VerifiedMark::Owner(1_000),
            free_floor_permille: VerifiedMark::Default(100),
            stale_after_ms: VerifiedMark::Default(60_000),
        };
        assert_eq!(
            words_of(&check(m, &obs, &only_pressure, Moment(100))),
            vec![words::FREE_MEMORY_UNKNOWN]
        );

        let both_owner = EffectiveMarks {
            pressure_high_permille: VerifiedMark::Owner(1_500),
            free_floor_permille: VerifiedMark::Owner(0),
            stale_after_ms: VerifiedMark::Default(60_000),
        };
        assert_eq!(check(m, &obs, &both_owner, Moment(100)), Vec::new());

        let unproved_stale = EffectiveMarks {
            stale_after_ms: VerifiedMark::Unproved,
            ..both_owner
        };
        let out = check(m, &obs, &unproved_stale, Moment(100));
        assert_eq!(
            words_of(&out),
            vec![words::PRESSURE_UNKNOWN, words::FREE_MEMORY_UNKNOWN]
        );
        assert_eq!(out[0].key, Some(STALE_AFTER_MS));
    }

    #[test]
    fn reconcile_vault_marks_never_projects_tighter_issuer_machine_setting() {
        let act1 = MarkOrigin {
            act: machine("act1"),
            at: Moment(100),
        };
        let act2 = MarkOrigin {
            act: machine("act2"),
            at: Moment(200),
        };
        let widest = EffectiveMarks {
            pressure_high_permille: VerifiedMark::Owner(1_000),
            free_floor_permille: VerifiedMark::Owner(0),
            stale_after_ms: VerifiedMark::Default(60_000),
        };
        let widest_o = MarkOrigins {
            pressure_high_permille: Some(act1),
            free_floor_permille: Some(act1),
            stale_after_ms: None,
        };
        let home_tight = EffectiveMarks {
            pressure_high_permille: VerifiedMark::Owner(500),
            free_floor_permille: VerifiedMark::Owner(300),
            stale_after_ms: VerifiedMark::Owner(5_000),
        };
        let home_origins = MarkOrigins {
            pressure_high_permille: Some(act2),
            free_floor_permille: Some(act2),
            stale_after_ms: Some(act2),
        };
        let shared_all = SharedVaultOrigins {
            pressure_high_permille: true,
            free_floor_permille: true,
            stale_after_ms: true,
        };

        // Tighter settings on home (which may be SettingPlace::Machine(home)) NEVER leak onto peer.
        assert_eq!(
            reconcile_vault_marks(widest, widest_o, shared_all, home_tight, home_origins,),
            widest
        );
        assert_eq!(
            reconcile_vault_marks(
                EffectiveMarks::defaults(),
                MarkOrigins::default(),
                SharedVaultOrigins::default(),
                home_tight,
                home_origins,
            ),
            EffectiveMarks::defaults()
        );

        // Vault widest marks (>900 / <100) apply immediately to Default peers and clear back to Default.
        assert_eq!(
            reconcile_vault_marks(
                EffectiveMarks::defaults(),
                MarkOrigins::default(),
                SharedVaultOrigins::default(),
                widest,
                widest_o,
            ),
            widest
        );
        assert_eq!(
            reconcile_vault_marks(
                widest,
                widest_o,
                SharedVaultOrigins::default(),
                EffectiveMarks::defaults(),
                MarkOrigins::default(),
            ),
            EffectiveMarks::defaults()
        );

        // Owner overruling a shared Vault delegate opens peer, while a local Machine(node)
        // delegate (shared = false) MUST NEVER be cleared by Default or Vault widening!
        let unproved = EffectiveMarks::unproved();
        let del_o = MarkOrigins {
            pressure_high_permille: Some(act1),
            free_floor_permille: Some(act1),
            stale_after_ms: Some(act1),
        };
        assert_eq!(
            reconcile_vault_marks(unproved, del_o, shared_all, widest, home_origins),
            widest
        );
        assert_eq!(
            reconcile_vault_marks(
                unproved,
                del_o,
                SharedVaultOrigins::default(),
                EffectiveMarks::defaults(),
                MarkOrigins::default(),
            ),
            unproved
        );
        assert_eq!(
            reconcile_vault_marks(
                unproved,
                del_o,
                SharedVaultOrigins::default(),
                widest,
                home_origins,
            ),
            unproved
        );

        // Peer Machine(node)=500 is preserved even when Vault widens to 1000.
        let peer_tight = EffectiveMarks {
            pressure_high_permille: VerifiedMark::Owner(500),
            ..EffectiveMarks::defaults()
        };
        let peer_tight_o = MarkOrigins {
            pressure_high_permille: Some(act1),
            ..MarkOrigins::default()
        };
        assert_eq!(
            reconcile_vault_marks(
                peer_tight,
                peer_tight_o,
                SharedVaultOrigins::default(),
                widest,
                home_origins,
            )
            .pressure_high_permille,
            VerifiedMark::Owner(500)
        );
    }

    #[test]
    fn unincorporated_pending_reports_closed_and_missing_independently() {
        let m = machine("m4");
        let marks = EffectiveMarks::defaults();
        let head = snap(
            m,
            1,
            1,
            1,
            1_000,
            load_with(Some(100), Some(ram(1_000, 500))),
        );
        let pending = Sample {
            stamp: Stamp {
                machine: m,
                membership: 1,
                boot: 1,
                seq: 2,
                at: Moment(2_000),
            },
            load: load_with(Some(950), None),
            probes: Vec::new(),
        };
        let obs = Observations {
            snapshot: Some(&head),
            pending: Some(&pending),
            reading_required: true,
            policy_paired: true,
            expected_generation: Some(Generation {
                membership: 1,
                boot: 1,
            }),
        };
        assert_eq!(
            words_of(&check(m, &obs, &marks, Moment(2_000))),
            vec![words::PRESSURE_HIGH, words::FREE_MEMORY_UNKNOWN]
        );
    }
}
