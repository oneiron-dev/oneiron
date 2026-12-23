//! Reported samples stay pending until the pack's observation job publishes them.
//! The rows span places: inventory scopes their contents, not the row as a whole.

pub mod admission;
pub mod boxes;
pub mod cache;
pub mod disk;
pub mod history;
pub mod measured;
pub mod pick;
pub mod pool;
pub mod retire;
pub mod snapshot;
pub mod switch;
pub mod wake;
pub mod window;
pub use snapshot::{Snapshot, assess};

use super::body::{Call, answer, refuse};
use crate::forms::{Blocker, OfferRow, OrderRow, WorkloadPin, names};
use crate::{effects, keys, kinds};
use admission::{
    AdmissionRecord, EffectiveMarks, EnrolledMarker, Generation, MarkOrigin, MarkOrigins,
    Observations, PolicyObservation, SharedVaultOrigins, VerifiedMark,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{
    AbsentEnd, ChangeHook, CompareRule, KeyDecl, PlaceKind, SetBy, Value, ValueType,
};
use core_pack_api::rows::store::{Batch, BlobHash, Draft, Expected, KindDecl, Row, RowKey, Shape};
use core_pack_api::{Answer, Declaration, FormWalker, Undo, VerbDecl};
use serde::{Serialize, de::DeserializeOwned};
use snapshot::{AssessOrigin, Sample};
use std::cell::Cell;

macro_rules! roster {
    ($($part:ident),+ $(,)?) => {
        pub(crate) fn declare(d: &mut Declaration) {
            $($part::declare(d);)+
        }

        pub(crate) fn walk(w: &mut impl FormWalker) {
            $($part::walk(w);)+
        }

        /// `None`: the name is no verb of the fleet's.
        pub(crate) fn call(name: &Name, c: &Call) -> Option<Result<Answer, Refusal>> {
            None$(.or_else(|| $part::call(name, c)))+
        }
    };
}

// The one list of the fleet's parts. A part is a module that declares itself, walks its forms and answers its verbs.
roster![machine, retire, history, pool, boxes, cache, pick, switch];

pub const REPORT: Name = Name::new("gpu.machine.report");
pub const OBSERVE: Name = Name::new("gpu.machine.observe");
pub const INVENTORY: Name = Name::new("gpu.machine.inventory");
pub const PENDING: Name = Name::new("gpu.sample");
pub const HEAD: Name = Name::new("gpu.snapshot");
pub const ADMISSION: Name = Name::new("gpu.admission");
pub const WRONG_MACHINE: Name = Name::new("gpu.wrong_machine");
pub const OLD_SAMPLE: Name = Name::new("gpu.old_sample");

pub const PROBE_TIMEOUT_MS: Name = Name::new("gpu.probe.timeout_ms");
pub const STALE_AFTER_MS: Name = Name::new("gpu.snapshot.stale_after_ms");
pub const DEFAULT_RESERVE_MIB: Name = Name::new("gpu.place.default_reserve_mib");
pub const RESERVE_MIB: Name = Name::new("gpu.place.reserve_mib");
pub const EVERY: Name = Name::new("gpu.snapshot.every");

const SAMPLE_FORM: Name = Name::new("gpu.form.sample");
const INVENTORY_FORM: Name = Name::new("gpu.form.inventory");
const SNAPSHOT_FORM: Name = Name::new("gpu.form.snapshot");
const DISK_ASK_FORM: Name = Name::new("gpu.form.disk_ask");
const DISK_PLAN_FORM: Name = Name::new("gpu.form.disk_plan");

const TIMEOUT: i64 = 4_000;
pub(crate) const STALE: i64 = 60_000;
/// How a default reserve that cannot be read is read, in MiB. One that is not set reserves nothing.
const RESERVE_UNREADABLE: i64 = 50 * 1024;

thread_local! {
    static SERVING_MACHINE: Cell<Option<Id>> = const { Cell::new(None) };
}

/// Runs `f` with `machine` marked as the locally serving machine so every
/// `at_offer` check during this serving pass re-reads live machine policy.
pub(crate) fn with_serving_machine<R>(machine: Id, f: impl FnOnce() -> R) -> R {
    struct Reset(Option<Id>);
    impl Drop for Reset {
        fn drop(&mut self) {
            SERVING_MACHINE.with(|slot| slot.set(self.0));
        }
    }
    let prev = SERVING_MACHINE.with(|slot| slot.replace(Some(machine)));
    let _guard = Reset(prev);
    f()
}

/// The machine's own samples and disks, and what is decided from them.
mod machine {
    use super::*;

    pub(super) fn walk(w: &mut impl FormWalker) {
        wake::walk(w);
        w.form::<measured::Reported>(SAMPLE_FORM);
        w.form::<(Id, u32, u32)>(INVENTORY_FORM);
        w.form::<Option<Snapshot>>(SNAPSHOT_FORM);
        w.form::<disk::Ask>(DISK_ASK_FORM);
        w.form::<disk::Plan>(DISK_PLAN_FORM);
        w.form::<disk::Leases>(disk::LEASE);
    }

    pub(super) fn declare(d: &mut Declaration) {
        let write = |name, input| {
            VerbDecl::write(
                name,
                input,
                names::NOTHING,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[effects::ROWS],
            )
        };
        d.kinds
            .push(KindDecl::new(wake::INTAKE, wake::INTAKE, Shape::Table));
        d.kinds
            .iter_mut()
            .find(|kind| kind.name == kinds::ORDER)
            .expect("order kind")
            .erased_with
            .push(wake::INTAKE);
        d.verbs.extend([
            VerbDecl::read(INVENTORY, INVENTORY_FORM, SNAPSHOT_FORM),
            // In no preset, as the inventory: a Grant names them. Both show a caller the disks of its own lanes alone.
            VerbDecl::read(disk::FIT, DISK_ASK_FORM, DISK_PLAN_FORM),
            VerbDecl::read(disk::CHECK, DISK_ASK_FORM, DISK_PLAN_FORM),
            write(REPORT, SAMPLE_FORM),
            write(OBSERVE, names::NOTHING),
        ]);
        d.kinds.extend(
            // A lease holds ids and numbers, no content of its order: it outlives an erase until its bytes are gone.
            [PENDING, HEAD, ADMISSION, disk::LEASE]
                .map(|name| KindDecl::new(name.clone(), name, Shape::Table)),
        );
        d.words.error_words.extend([WRONG_MACHINE, OLD_SAMPLE]);
        d.jobs.push(
            JobDecl::new(OBSERVE, When::Setting(EVERY))
                .may_be_taken_again()
                .under_power(OBSERVE),
        );
        d.grant_asked.powers.insert(OBSERVE);

        let key = |name, value: Value| {
            KeyDecl::new(name, value.clone(), value, CompareRule::NotComparable)
        };
        let machine = [PlaceKind::Vault, PlaceKind::Machine];
        let cadence = Trigger::Every {
            period_ms: 30_000,
            first: None,
        }
        .to_value();
        d.keys.extend([
            key(PROBE_TIMEOUT_MS, Value::Int(TIMEOUT)).at(&machine),
            key(STALE_AFTER_MS, Value::Int(STALE)).at(&machine),
            KeyDecl::new(
                DEFAULT_RESERVE_MIB,
                Value::Absent,
                Value::Int(RESERVE_UNREADABLE),
                CompareRule::LargerIsStricter,
            )
            .absent(AbsentEnd::Loosest, ValueType::Int)
            .at(&machine),
            key(RESERVE_MIB, Value::Map(Default::default())).at(&machine),
            key(EVERY, cadence).on_change(ChangeHook {
                jobs_armed_again: vec![OBSERVE],
                waits_cleared: vec![],
            }),
            // Not set, neither of these two closes a machine.
            KeyDecl::new(
                keys::MACHINE_PRESSURE_HIGH_PERMILLE,
                Value::Absent,
                Value::Int(0),
                CompareRule::SmallerIsStricter,
            )
            .absent(AbsentEnd::Loosest, ValueType::Int)
            .at(&machine)
            .risky(),
            KeyDecl::new(
                keys::MACHINE_FREE_FLOOR_PERMILLE,
                Value::Absent,
                Value::Int(i64::from(admission::PERMILLE_MAX)),
                CompareRule::LargerIsStricter,
            )
            .absent(AbsentEnd::Loosest, ValueType::Int)
            .at(&machine)
            .risky(),
        ]);
        window::declare(d);
    }

    pub(super) fn call(name: &Name, c: &Call) -> Option<Result<Answer, Refusal>> {
        match name {
            n if n == &REPORT => Some(report(c)),
            n if n == &OBSERVE => Some(observe(c)),
            n if n == &INVENTORY => Some(inventory(c)),
            n if [disk::FIT, disk::CHECK].contains(n) => Some(disk::storage(c, n)),
            _ => None,
        }
    }
}

pub(crate) fn enrolled_key(machine: Id) -> RowKey {
    let mut key = machine.to_stored().to_vec();
    key.extend_from_slice(b"/enrolled");
    RowKey::new(ADMISSION, key)
}

fn decode<T: Serialize + DeserializeOwned>(row: &Row) -> Result<T, Refusal> {
    row.read_in_form()
        .map_err(|_| refuse(crate::words::INPUT_UNREADABLE, "invalid machine row"))
}

// Both ordering and admission need the machine-wide head even on calls at a narrower place.
fn stored<T: Serialize + DeserializeOwned>(c: &Call, key: &RowKey) -> Result<Option<T>, Refusal> {
    c.view.get(key).as_ref().map(decode).transpose()
}

fn read_enrolled(c: &Call, machine: Id) -> (Option<EnrolledMarker>, bool) {
    let Some(row) = c.view.get(&enrolled_key(machine)) else {
        return (None, true);
    };
    match row.read_in_form::<AdmissionRecord>() {
        Ok(AdmissionRecord::Enrolled(marker)) if marker.machine == machine => (Some(marker), true),
        _ => (None, false),
    }
}

fn read_policy_record(row: &Row) -> Option<PolicyObservation> {
    match row.read_in_form::<AdmissionRecord>().ok()? {
        AdmissionRecord::Policy(obs) => Some(obs),
        AdmissionRecord::Enrolled(_) => None,
    }
}

fn read_authentic_pending(c: &Call, machine: Id) -> (Option<Sample>, bool) {
    let Some(row) = c.view.get(&RowKey::by_id(PENDING, machine)) else {
        return (None, true);
    };
    let Ok(sample) = row.read_in_form::<Sample>() else {
        return (None, false);
    };
    let authentic = sample.stamp.machine == machine && row.stamp.who == machine;
    if authentic {
        (Some(sample), true)
    } else {
        (None, false)
    }
}

fn read_head_unchecked(c: &Call, machine: Id) -> (Option<Snapshot>, bool) {
    let Some(row) = c.view.get(&RowKey::by_id(HEAD, machine)) else {
        return (None, true);
    };
    match row.read_in_form::<Snapshot>() {
        Ok(snap) => (Some(snap), true),
        Err(_) => (None, false),
    }
}

pub(crate) fn report(c: &Call) -> Result<Answer, Refusal> {
    let (sample, sampled) = c.args::<measured::Reported>()?.parts();
    let stamp = &sample.stamp;
    if c.cx.actor != Holder::machine(stamp.machine) || c.core.called_by_a_body() {
        return Err(refuse(
            WRONG_MACHINE,
            "only the sampled machine can report directly",
        ));
    }
    let key = RowKey::by_id(PENDING, c.cx.actor.id);
    let head = RowKey::by_id(HEAD, stamp.machine);
    let before = stored::<Sample>(c, &key)?;
    if stamp.at > c.cx.at
        || before
            .as_ref()
            .is_some_and(|old| !stamp.follows(&old.stamp))
        || stored::<Snapshot>(c, &head)?.is_some_and(|old| !stamp.follows(&old.stamp))
    {
        return Err(refuse(
            OLD_SAMPLE,
            "a future or out-of-order machine sample",
        ));
    }
    let batch = measured::pend(c, Batch::new(), &sample, before.as_ref(), &sampled)?;
    let batch = c.put_as_read(batch, c.draft(key, &sample)?);
    Ok(Answer {
        batch,
        ..Answer::default()
    })
}

fn publish(c: &Call, sample: Sample) -> Snapshot {
    let Sample {
        stamp,
        load,
        probes,
    } = sample;
    let timeout = c.setting_int(&PROBE_TIMEOUT_MS, TIMEOUT);
    let default = c.setting_int(&DEFAULT_RESERVE_MIB, 0);
    let reserves = c.setting(&RESERVE_MIB).and_then(Value::as_map);
    let places = probes
        .into_iter()
        .map(|probe| {
            let reserve = reserves
                .and_then(|map| map.get(&probe.mount.id.to_hex()))
                .and_then(Value::as_int)
                .and_then(|v| u64::try_from(v).ok())
                .unwrap_or(default);
            probe.disk(stamp.at, timeout, reserve)
        })
        .collect();
    let mut head = Snapshot {
        stamp,
        load,
        places,
        age_ms: 0,
        stale: false,
    };
    head.refresh(c.cx.at, c.setting_int(&STALE_AFTER_MS, STALE));
    head
}

fn put_enrolled(c: &Call, batch: Batch, stamp: &snapshot::Stamp) -> Result<Batch, Refusal> {
    let generation = Generation::of(stamp);
    let (prev, _) = read_enrolled(c, stamp.machine);
    let next = match prev {
        Some(old) => EnrolledMarker {
            machine: stamp.machine,
            first_generation: old.first_generation,
            highest_generation: old.highest_generation.max(generation),
        },
        None => EnrolledMarker {
            machine: stamp.machine,
            first_generation: generation,
            highest_generation: generation,
        },
    };
    if prev == Some(next) {
        return Ok(batch);
    }
    let draft = c.draft(
        enrolled_key(stamp.machine),
        &AdmissionRecord::Enrolled(next),
    )?;
    Ok(c.put_as_read(batch, draft))
}

pub(crate) fn observe(c: &Call) -> Result<Answer, Refusal> {
    if !c.own || c.core.called_by_a_body() {
        return Err(refuse(
            WRONG_MACHINE,
            "only the pack's observation job publishes samples",
        ));
    }
    let mut batch = Batch::new();
    for (key, row) in c.view.scan(&PENDING, &[]) {
        let sample: Sample = decode(&row)?;
        let head = RowKey::by_id(HEAD, sample.stamp.machine);
        if stored::<Snapshot>(c, &head)?.is_some_and(|old| !sample.stamp.follows(&old.stamp)) {
            continue;
        }
        batch = batch.expect(RowKey::new(PENDING, key), Expected::Version(row.version()));
        batch = put_enrolled(c, batch, &sample.stamp)?;
        batch = c.put_as_read(batch, c.draft(head, &publish(c, sample))?);
    }
    Ok(Answer {
        batch,
        ..Answer::default()
    })
}

fn live(c: &Call, machine: Id) -> Result<Option<Snapshot>, Refusal> {
    let mut head = stored::<Snapshot>(c, &RowKey::by_id(HEAD, machine))?;
    if let Some(snapshot) = &mut head {
        snapshot.refresh(c.cx.at, c.setting_int(&STALE_AFTER_MS, STALE));
    }
    Ok(head)
}

/// The Owner reads every report whole, in a call of their own: one that another body relays is not the Owner's.
fn reads_whole(c: &Call) -> Result<bool, Refusal> {
    Ok(!c.core.called_by_a_body() && c.cx.actor_is_owner(&c.core.owners()?))
}

/// The one cut of a report. Whoever does not read it `whole` is shown the disks inside the place of the call and
/// nobody's running work, and nothing at all of a machine with no disk there.
fn cut(c: &Call, whole: bool, mut head: Snapshot) -> Option<Snapshot> {
    if !whole {
        head.places
            .retain(|disk| disk.mount.lane.is_inside(&c.cx.place));
        if head.places.is_empty() {
            return None;
        }
        head.load.running.clear();
    }
    Some(head)
}

pub(crate) fn inventory(c: &Call) -> Result<Answer, Refusal> {
    let (machine, offset, limit): (Id, u32, u32) = c.args()?;
    let Some(head) = live(c, machine)? else {
        return Ok(answer(&None::<Snapshot>));
    };
    let Some(mut head) = cut(c, reads_whole(c)?, head) else {
        return Ok(answer(&None::<Snapshot>));
    };
    head.places = head
        .places
        .into_iter()
        .skip(offset as usize)
        .take(limit as usize)
        .collect();
    Ok(answer(&Some(head)))
}

/// The mark `key` stands for, and the act that set it. `default`: the catalogue's own number, where it has one.
fn verify_setting(
    c: &Call,
    key: &Name,
    default: Option<i64>,
    must_be_risky: bool,
) -> (VerifiedMark, Option<MarkOrigin>) {
    let (Ok(owners), Some(cx_val), Ok(origin)) =
        (c.core.owners(), c.setting(key), c.core.setting_origin(key))
    else {
        return (VerifiedMark::Unproved, None);
    };
    if origin.value != *cx_val || (must_be_risky && origin.mark != SetBy::Risky) {
        return (VerifiedMark::Unproved, None);
    }
    let signers: Vec<Option<Id>> = origin.acts.iter().map(|act| act.who.person_id()).collect();
    let mark = admission::verified_mark(&origin.value, default, &signers, &owners);
    let readable =
        origin.value == Value::Absent || origin.value.as_int().is_some_and(|raw| raw >= 0);
    let act_origin = match origin.acts.as_slice() {
        [act] if readable => Some(MarkOrigin {
            act: act.act,
            at: act.at,
        }),
        _ => None,
    };
    (mark, act_origin)
}

fn live_marks_with_origins(c: &Call) -> (EffectiveMarks, MarkOrigins) {
    let (pressure_high_permille, pressure_origin) =
        verify_setting(c, &keys::MACHINE_PRESSURE_HIGH_PERMILLE, None, true);
    let (free_floor_permille, memory_origin) =
        verify_setting(c, &keys::MACHINE_FREE_FLOOR_PERMILLE, None, true);
    let (stale_after_ms, stale_origin) = verify_setting(c, &STALE_AFTER_MS, Some(STALE), false);
    (
        EffectiveMarks {
            pressure_high_permille,
            free_floor_permille,
            stale_after_ms,
        },
        MarkOrigins {
            pressure_high_permille: pressure_origin,
            free_floor_permille: memory_origin,
            stale_after_ms: stale_origin,
        },
    )
}

fn live_marks(c: &Call) -> EffectiveMarks {
    live_marks_with_origins(c).0
}

fn needs_measurement(offer: &OfferRow) -> bool {
    admission::scope_carries_reader(&offer.facts) || offer.facts.scopes.contains(&wake::RESIDENT)
}

/// Builds the owner-verified policy observation row written beside `gpu.offer`
/// in the same commit by `gpu.loop.serve`.
pub(crate) fn policy_draft(
    c: &Call,
    offer_key: &RowKey,
    machine: Id,
    offer: &OfferRow,
    offer_body: &[u8],
) -> Result<Draft, Refusal> {
    let (marks, origins) = live_marks_with_origins(c);
    let prev = c
        .view
        .get(&RowKey::by_id(ADMISSION, machine))
        .and_then(|row| read_policy_record(&row));
    let (enrolled, _) = read_enrolled(c, machine);
    let (head, _) = read_head_unchecked(c, machine);
    let (pending, _) = read_authentic_pending(c, machine);
    let measured = prev.as_ref().is_some_and(|p| p.measured)
        || enrolled.is_some()
        || head.is_some()
        || pending.is_some()
        || needs_measurement(offer);
    let generation = [
        prev.and_then(|p| p.generation),
        enrolled.map(|e| e.highest_generation),
        head.as_ref()
            .filter(|h| h.stamp.machine == machine)
            .map(|h| Generation::of(&h.stamp)),
        pending.as_ref().map(|p| Generation::of(&p.stamp)),
    ]
    .into_iter()
    .flatten()
    .max();
    let obs = PolicyObservation {
        machine,
        offer_seen_at: offer.seen_at,
        offer_hash: BlobHash::of(offer_body),
        generation,
        measured,
        marks,
        origins,
    };
    c.draft_beside(
        offer_key,
        RowKey::by_id(ADMISSION, machine),
        &AdmissionRecord::Policy(obs),
    )
}

/// Expects the offer, policy observation, enrollment marker, snapshot and pending sample
/// versions read for `machine` when taking a slot, so stale evaluation loses and recomputes.
pub(crate) fn expect_slot_evidence(c: &Call, mut batch: Batch, machine: Id) -> Batch {
    let evidence_keys = [
        RowKey::by_id(kinds::OFFER, machine),
        RowKey::by_id(ADMISSION, machine),
        enrolled_key(machine),
        RowKey::by_id(HEAD, machine),
        RowKey::by_id(PENDING, machine),
    ];
    for key in evidence_keys {
        let is = c
            .view
            .get(&key)
            .map_or(Expected::Absent, |row| Expected::Version(row.version()));
        batch = batch.expect(key, is);
    }
    switch::expect_evidence(c, batch, machine)
}

fn shared_vault_origins(c: &Call, machine: Id, peer: MarkOrigins) -> SharedVaultOrigins {
    let mut shared = SharedVaultOrigins::default();
    if peer.pressure_high_permille.is_none()
        && peer.free_floor_permille.is_none()
        && peer.stale_after_ms.is_none()
    {
        return shared;
    }
    for (key, or) in c.view.scan(&kinds::OFFER, &[]) {
        let Some(other) = Id::from_stored(&key) else {
            continue;
        };
        if other == machine {
            continue;
        }
        let Some(pr) = c.view.get(&RowKey::by_id(ADMISSION, other)) else {
            continue;
        };
        if or.stamp.basis != pr.stamp.basis || or.stamp.machine != pr.stamp.machine {
            continue;
        }
        let Some(obs) = read_policy_record(&pr) else {
            continue;
        };
        if obs.machine != other {
            continue;
        }
        if peer.pressure_high_permille.is_some()
            && obs.origins.pressure_high_permille == peer.pressure_high_permille
        {
            shared.pressure_high_permille = true;
        }
        if peer.free_floor_permille.is_some()
            && obs.origins.free_floor_permille == peer.free_floor_permille
        {
            shared.free_floor_permille = true;
        }
        if peer.stale_after_ms.is_some() && obs.origins.stale_after_ms == peer.stale_after_ms {
            shared.stale_after_ms = true;
        }
    }
    shared
}

struct PeerPolicy {
    paired: bool,
    actor_is_machine: bool,
    marks: EffectiveMarks,
    origins: MarkOrigins,
    measured: bool,
    generation: Option<Generation>,
}

fn peer_policy(
    c: &Call,
    machine: Id,
    offer: &OfferRow,
    any_measured_evidence: bool,
    has_reported_row: bool,
    enrolled: Option<EnrolledMarker>,
) -> PeerPolicy {
    let unproved = PeerPolicy {
        paired: false,
        actor_is_machine: false,
        marks: EffectiveMarks::unproved(),
        origins: MarkOrigins::default(),
        measured: true,
        generation: None,
    };
    let offer_row = c.view.get(&RowKey::by_id(kinds::OFFER, machine));
    let policy_row = c.view.get(&RowKey::by_id(ADMISSION, machine));
    let pending_row = c.view.get(&RowKey::by_id(PENDING, machine));
    let Some(pr) = policy_row else {
        return if any_measured_evidence {
            unproved
        } else {
            PeerPolicy {
                paired: true,
                actor_is_machine: false,
                marks: EffectiveMarks::defaults(),
                origins: MarkOrigins::default(),
                measured: false,
                generation: None,
            }
        };
    };
    let (Some(or), Some(obs)) = (offer_row, read_policy_record(&pr)) else {
        return unproved;
    };
    let same_commit = or.stamp.basis == pr.stamp.basis
        && or.stamp.machine == pr.stamp.machine
        && obs.machine == machine
        && offer.facts.machine == machine
        && obs.offer_seen_at == offer.seen_at
        && obs.offer_hash == BlobHash::of(&or.body);
    let same_reporter = pending_row
        .as_ref()
        .is_none_or(|pend| or.stamp.machine == pend.stamp.machine)
        && (!has_reported_row || or.stamp.machine == machine);
    let behind_enrolled = enrolled.is_some_and(|e| match obs.generation {
        Some(pg) => pg < e.highest_generation,
        None => e.highest_generation > e.first_generation,
    });
    if !same_commit || !same_reporter || behind_enrolled {
        return unproved;
    }
    let actor_is_machine = c.cx.actor == Holder::machine(machine) && or.stamp.who == machine;
    PeerPolicy {
        paired: true,
        actor_is_machine,
        marks: obs.marks,
        origins: obs.origins,
        measured: obs.measured,
        generation: obs.generation,
    }
}

#[allow(clippy::too_many_arguments)]
fn compose_assessment(
    c: &Call,
    pin: &WorkloadPin,
    order: &OrderRow,
    machine: Id,
    offer: &OfferRow,
    mut head: Option<Snapshot>,
    pending: Option<Sample>,
    reading_required: bool,
    policy_paired: bool,
    expected_generation: Option<Generation>,
    marks: EffectiveMarks,
    claim: Option<disk::Claim>,
) -> Vec<Blocker> {
    let stale_ms = marks.stale_after_ms.value().unwrap_or(STALE as u64);
    if let Some(snap) = &mut head {
        snap.refresh(c.cx.at, stale_ms);
    }
    let obs = Observations {
        snapshot: head.as_ref(),
        pending: pending.as_ref(),
        reading_required,
        policy_paired,
        expected_generation,
    };
    let admission_reasons = admission::check(machine, &obs, &marks, c.cx.at);
    let waive_missing_ram = policy_paired
        && marks.stale_after_ms.is_valid()
        && marks.free_floor_permille.waives_memory();
    let (origin, mut ordinary) = snapshot::assess_parts(
        head.as_ref(),
        pin,
        order,
        machine,
        offer,
        c.cx.at,
        c.window_ms(),
        waive_missing_ram,
        claim.as_ref(),
    );
    let mut blocked = match origin {
        AssessOrigin::ScalarOrExpiry => {
            ordinary.extend(admission_reasons);
            ordinary
        }
        AssessOrigin::SnapshotFreshCapacity | AssessOrigin::SnapshotUnavailable => {
            if admission_reasons.is_empty() {
                ordinary
            } else {
                admission_reasons
            }
        }
        AssessOrigin::Fit if !admission_reasons.is_empty() => admission_reasons,
        AssessOrigin::Fit if head.as_ref().is_some_and(|h| h.stamp.at > c.cx.at) => {
            vec![crate::blocker::because(
                crate::words::MACHINE_NOT_READY,
                Some(machine),
            )]
        }
        AssessOrigin::Fit => Vec::new(),
    };
    // A carrier's cooldown stands beside every other reason: what clears one of those says nothing of it.
    blocked.extend(boxes::blockers(c, machine));
    blocked
}

/// Placing-side composed assessment: pairs `machine`'s offer-bound verified policy
/// observation with its latest authentic sample. Never projects the issuer's own
/// machine Settings onto peers. During a local serving pass for `machine`, delegates
/// to [`at_offer_live`] so the serving node always checks its own live policy.
///
/// `terms` is what its lead bound beside the order, when an order stands that has any: it is
/// asked first, at a placement and at a launch alike ([`window::Terms::vetoes`]).
pub(crate) fn at_offer(
    c: &Call,
    asker: &disk::Asker,
    terms: Option<&window::Terms>,
    pin: &WorkloadPin,
    order: &OrderRow,
    machine: Id,
    offer: &OfferRow,
) -> Result<Vec<Blocker>, Refusal> {
    let bound = terms.map(|terms| terms.vetoes(c, order, &asker.place, machine));
    if let Some(bound) = bound.filter(|reasons| !reasons.is_empty()) {
        return Ok(bound);
    }
    if SERVING_MACHINE.with(|slot| slot.get()) == Some(machine) {
        return at_offer_live(c, asker, pin, order, machine, offer);
    }
    let (head, head_ok) = read_head_unchecked(c, machine);
    let (pending, pending_ok) = read_authentic_pending(c, machine);
    let (enrolled, enrolled_ok) = read_enrolled(c, machine);
    let has_reader = needs_measurement(offer);
    let has_reported_row = head.is_some() || pending.is_some() || enrolled.is_some();
    let any_evidence = has_reported_row || !head_ok || !pending_ok || !enrolled_ok || has_reader;
    let peer = peer_policy(c, machine, offer, any_evidence, has_reported_row, enrolled);
    let policy_paired = peer.paired && head_ok && pending_ok && enrolled_ok;
    let reading_required = peer.measured || any_evidence;
    let expected_generation = peer
        .generation
        .or_else(|| enrolled.map(|e| e.highest_generation));
    let marks = if !peer.paired {
        peer.marks
    } else if peer.actor_is_machine {
        live_marks(c)
    } else if c.core.owners().is_ok() {
        let (home_marks, home_origins) = live_marks_with_origins(c);
        let shared = shared_vault_origins(c, machine, peer.origins);
        admission::reconcile_vault_marks(peer.marks, peer.origins, shared, home_marks, home_origins)
    } else {
        peer.marks
    };
    let mut blocked = compose_assessment(
        c,
        pin,
        order,
        machine,
        offer,
        head,
        pending,
        reading_required,
        policy_paired,
        expected_generation,
        marks,
        asker.claim(pin, &order.request, machine),
    );
    merge_fence_blockers(
        &mut blocked,
        switch::fence_blockers(c, machine, offer, false),
    );
    Ok(blocked)
}

fn merge_fence_blockers(blocked: &mut Vec<Blocker>, fence: Vec<Blocker>) {
    for b in fence {
        if !blocked
            .iter()
            .any(|existing| existing.word == b.word && existing.machine == b.machine)
        {
            blocked.push(b);
        }
    }
}

/// Serving-side composed assessment: re-reads THIS machine's live verified policy
/// directly, never trusting an issuer's or replica's copy.
pub(crate) fn at_offer_live(
    c: &Call,
    asker: &disk::Asker,
    pin: &WorkloadPin,
    order: &OrderRow,
    machine: Id,
    offer: &OfferRow,
) -> Result<Vec<Blocker>, Refusal> {
    // No resident permit exists yet. This is a refusal to serve, not a failed
    // attempt. Even a replicated placement and a ready scope cannot issue it.
    if pin.scope_form == wake::RESIDENT {
        return Err(refuse(
            crate::words::INVALID_BINDING,
            "resident permit required",
        ));
    }
    let marks = live_marks(c);
    let prev_measured = c
        .view
        .get(&RowKey::by_id(ADMISSION, machine))
        .and_then(|row| read_policy_record(&row))
        .is_some_and(|p| p.measured);
    let (head, head_ok) = read_head_unchecked(c, machine);
    let (pending, pending_ok) = read_authentic_pending(c, machine);
    let (enrolled, enrolled_ok) = read_enrolled(c, machine);
    let policy_paired = head_ok && pending_ok && enrolled_ok;
    let reading_required = prev_measured
        || head.is_some()
        || !head_ok
        || pending.is_some()
        || !pending_ok
        || enrolled.is_some()
        || !enrolled_ok
        || needs_measurement(offer);
    let expected_generation = [
        enrolled.map(|e| e.highest_generation),
        pending.as_ref().map(|p| Generation::of(&p.stamp)),
    ]
    .into_iter()
    .flatten()
    .max();
    let mut blocked = compose_assessment(
        c,
        pin,
        order,
        machine,
        offer,
        head,
        pending,
        reading_required,
        policy_paired,
        expected_generation,
        marks,
        asker.claim(pin, &order.request, machine),
    );
    merge_fence_blockers(
        &mut blocked,
        switch::fence_blockers(c, machine, offer, true),
    );
    Ok(blocked)
}
