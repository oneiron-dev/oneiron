//! Reported samples stay pending until the pack's observation job publishes them.
//! The rows span places: inventory scopes their contents, not the row as a whole.

pub mod snapshot;
pub use snapshot::{Snapshot, assess};

use super::body::{Call, answer, refuse};
use crate::effects;
use crate::forms::{Blocker, OfferRow, OrderRow, WorkloadPin, names};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::schedule::{JobDecl, Trigger, When};
use core_pack_api::decls::setting::{ChangeHook, CompareRule, KeyDecl, PlaceKind, Value};
use core_pack_api::rows::store::{Batch, Expected, KindDecl, Row, RowKey, Shape};
use core_pack_api::{Answer, Declaration, Undo, VerbDecl};
use serde::{Serialize, de::DeserializeOwned};
use snapshot::Sample;

pub const REPORT: Name = Name::new("gpu.machine.report");
pub const OBSERVE: Name = Name::new("gpu.machine.observe");
pub const INVENTORY: Name = Name::new("gpu.machine.inventory");
pub const PENDING: Name = Name::new("gpu.sample");
pub const HEAD: Name = Name::new("gpu.snapshot");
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

const TIMEOUT: i64 = 4_000;
const STALE: i64 = 60_000;
const RESERVE: i64 = 50 * 1024;

pub(crate) fn walk(w: &mut impl core_pack_api::FormWalker) {
    w.form::<Sample>(SAMPLE_FORM);
    w.form::<(Id, u32, u32)>(INVENTORY_FORM);
    w.form::<Option<Snapshot>>(SNAPSHOT_FORM);
}

pub(crate) fn declare(d: &mut Declaration) {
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
    d.verbs.extend([
        VerbDecl::read(INVENTORY, INVENTORY_FORM, SNAPSHOT_FORM),
        write(REPORT, SAMPLE_FORM),
        write(OBSERVE, names::NOTHING),
    ]);
    d.kinds
        .extend([PENDING, HEAD].map(|name| KindDecl::new(name.clone(), name, Shape::Table)));
    d.words.error_words.extend([WRONG_MACHINE, OLD_SAMPLE]);
    d.jobs.push(
        JobDecl::new(OBSERVE, When::Setting(EVERY))
            .may_be_taken_again()
            .under_power(OBSERVE),
    );
    d.grant_asked.powers.insert(OBSERVE);

    let key =
        |name, value: Value| KeyDecl::new(name, value.clone(), value, CompareRule::NotComparable);
    let machine = [PlaceKind::Vault, PlaceKind::Machine];
    let cadence = Trigger::Every {
        period_ms: 30_000,
        first: None,
    }
    .to_value();
    d.keys.extend([
        key(PROBE_TIMEOUT_MS, Value::Int(TIMEOUT)).at(&machine),
        key(STALE_AFTER_MS, Value::Int(STALE)).at(&machine),
        key(DEFAULT_RESERVE_MIB, Value::Int(RESERVE)).at(&machine),
        key(RESERVE_MIB, Value::Map(Default::default())).at(&machine),
        key(EVERY, cadence).on_change(ChangeHook {
            jobs_armed_again: vec![OBSERVE],
            waits_cleared: vec![],
        }),
    ]);
}

fn decode<T: Serialize + DeserializeOwned>(row: &Row) -> Result<T, Refusal> {
    row.read_in_form()
        .map_err(|_| refuse(crate::words::INPUT_UNREADABLE, "invalid machine row"))
}

// Both ordering and admission need the machine-wide head even on calls at a narrower place.
fn stored<T: Serialize + DeserializeOwned>(c: &Call, key: &RowKey) -> Result<Option<T>, Refusal> {
    c.view.get(key).as_ref().map(decode).transpose()
}

pub(crate) fn report(c: &Call) -> Result<Answer, Refusal> {
    let sample: Sample = c.args()?;
    let stamp = &sample.stamp;
    if c.cx.actor != Holder::machine(stamp.machine) || c.core.called_by_a_body() {
        return Err(refuse(
            WRONG_MACHINE,
            "only the sampled machine can report directly",
        ));
    }
    let key = RowKey::by_id(PENDING, c.cx.actor.id);
    let head = RowKey::by_id(HEAD, stamp.machine);
    if stamp.at > c.cx.at
        || stored::<Sample>(c, &key)?.is_some_and(|old| !stamp.follows(&old.stamp))
        || stored::<Snapshot>(c, &head)?.is_some_and(|old| !stamp.follows(&old.stamp))
    {
        return Err(refuse(
            OLD_SAMPLE,
            "a future or out-of-order machine sample",
        ));
    }
    let batch = c.put_as_read(Batch::new(), c.draft(key, &sample)?);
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
    let default = c.setting_int(&DEFAULT_RESERVE_MIB, RESERVE);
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

pub(crate) fn inventory(c: &Call) -> Result<Answer, Refusal> {
    let (machine, offset, limit): (Id, u32, u32) = c.args()?;
    let Some(mut head) = live(c, machine)? else {
        return Ok(answer(&None::<Snapshot>));
    };
    if c.core.called_by_a_body() || !c.cx.actor_is_owner(&c.core.owners()?) {
        head.places
            .retain(|disk| disk.mount.lane.is_inside(&c.cx.place));
        if head.places.is_empty() {
            return Ok(answer(&None::<Snapshot>));
        }
        head.load.running.clear();
    }
    head.places = head
        .places
        .into_iter()
        .skip(offset as usize)
        .take(limit as usize)
        .collect();
    Ok(answer(&Some(head)))
}

pub(crate) fn at_offer(
    c: &Call,
    pin: &WorkloadPin,
    order: &OrderRow,
    machine: Id,
    offer: &OfferRow,
) -> Result<Vec<Blocker>, Refusal> {
    let head = live(c, machine)?;
    Ok(assess(
        head.as_ref(),
        pin,
        order,
        machine,
        offer,
        c.cx.at,
        c.window_ms(),
    ))
}
