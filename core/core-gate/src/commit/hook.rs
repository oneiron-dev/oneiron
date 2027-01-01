//! Setting hooks must run in the same commit as local changes, projections
//! and incoming writes. The hook is data, so no pack code runs during commit.

use core_base::register::{Name, Refusal, RegisterBuilder};
use core_decls::schedule::JobDecl;
use core_decls::setting::{KeyDecl, Value};
use core_pack::Tables;
use core_rows::scope::Moment;
use core_rows::store::{Batch, Op, RowKey, View, Want};
use core_schedule::KnownZones;
use core_setting::{DefaultRow, RowValue, TABLE_VALUE, ValueRow, default_row_key, slot_of_row_key};
use std::collections::BTreeMap;

/// Arrived rows land after batch writes. Hooks inspect each change in
/// order, while row-scoped settings depend only on the final kind.
type Change<'a> = (&'a RowKey, Option<(&'a Name, &'a [u8])>);

fn changes<'a>(batch: &'a Batch, arrived: &'a [Op]) -> impl Iterator<Item = Change<'a>> {
    let local = batch.wants.iter().filter_map(|want| match want {
        Want::Put(d) => Some((&d.key, Some((&d.kind, d.body.as_slice())))),
        Want::Delete(key) => Some((key, None)),
        Want::Owe { .. } => None,
    });
    let incoming = arrived.iter().filter_map(|op| match op {
        Op::Put { key, row } => Some((key, Some((&row.kind, row.body.as_slice())))),
        Op::Delete { key } => Some((key, None)),
        _ => None,
    });
    local.chain(incoming)
}

// TRIAL[gate-g5-9]: the brief's `hook_rows(view, tables, &batch) -> Batch` also needs the moment and can be refused (a value that is not a cadence); the commit joins it itself.
pub(crate) fn hook_rows(
    view: &dyn View,
    tables: &Tables,
    batch: &Batch,
    now: Moment,
    zones: &KnownZones,
) -> Result<Batch, Refusal> {
    owed(view, tables, batch, &[], now, zones)
}

/// [`hook_rows`] over a batch and the ops that arrived stamped, as the commit applies them.
pub(super) fn owed(
    view: &dyn View,
    tables: &Tables,
    batch: &Batch,
    arrived: &[Op],
    now: Moment,
    zones: &KnownZones,
) -> Result<Batch, Refusal> {
    let mut out = Batch::new();
    let mut woken = false;
    for (key, put) in changes(batch, arrived) {
        if key.table != TABLE_VALUE {
            continue;
        }
        let Some(slot) = slot_of_row_key(key).or_else(|| core_setting::pin_of_row_key(key)) else {
            continue;
        };
        let Some(decl) = tables.keys.get(&slot.key) else {
            continue;
        };
        if decl.on_change.is_empty() {
            continue;
        }
        let body = put.map(|(_, bytes)| bytes);
        let standing = view.get(key);
        let old = standing.as_ref().map(|row| row.body.as_slice());
        // Only the crypto policy itself can wake a parked seal. A pin
        // change matters even if the resulting setting value is unchanged.
        if !woken
            && slot.key == core_secret::policy::KEY_CRYPTO_POLICY
            && decl
                .on_change
                .waits_cleared
                .contains(&core_secret::policy::WAIT_SEAL_FOR_POLICY)
            && old != body
        {
            out = crate::call::wake_parked(view, out);
            woken = true;
        }
        let Some(value) = new_value(view, decl, old, body) else {
            continue;
        };
        // TRIAL[gate-g5-6]: Run has no named kind of wait, so any other name in `waits_cleared` matches nothing; a wait on the key's own row wakes at tick from this change's feed entry.
        out = out.and(arm_named_jobs(view, tables, decl, &value, now, zones)?);
    }
    Ok(out)
}

/// Row-scoped values leave with their kind, even on a replacement by a
/// different kind. A delete followed by a put of the same kind keeps them.
pub(super) fn values_leaving(
    view: &dyn View,
    tables: &Tables,
    batch: &Batch,
    arrived: &[Op],
) -> Batch {
    if !tables.keys.iter().any(|key| !key.row_kinds.is_empty()) {
        return Batch::new();
    }
    let last: BTreeMap<_, _> = changes(batch, arrived)
        .map(|(key, put)| (key, put.map(|(kind, _)| kind)))
        .collect();
    let mut out = Batch::new();
    for (row, put) in last {
        let Some(held) = view.get(row) else { continue };
        if put != Some(&held.kind)
            && tables
                .keys
                .iter()
                .any(|key| key.row_kinds.contains(&held.kind))
        {
            out = out.and(
                core_setting::end_values_at_row(
                    view,
                    &tables.keys,
                    None,
                    &held.kind,
                    row,
                    None,
                    core_setting::RowLeaves::Removed,
                )
                .0,
            );
        }
    }
    out
}

/// The value the hook arms from, or `None` when the change leaves the slot's value as it was.
// TRIAL[gate-g5-7]: the hook arms every due row of a job from the slot's new value, whatever place the slot is at; Schedule's move takes one value, not the value in force for each due row.
fn new_value(
    view: &dyn View,
    decl: &KeyDecl,
    previous: Option<&[u8]>,
    body: Option<&[u8]>,
) -> Option<Value> {
    let read = |bytes: &[u8]| {
        postcard::from_bytes::<ValueRow>(bytes)
            .ok()
            .map(|r| r.value)
    };
    let old = previous.and_then(read);
    let new = body.map(|bytes| read(bytes).unwrap_or(RowValue::Unreadable));
    if old == new {
        return None;
    }
    Some(match new {
        Some(RowValue::Set(v)) => v,
        // SG-2: an unreadable row reads as the strictest value.
        Some(RowValue::Unreadable) => decl.strictest.clone(),
        // A cleared slot falls back to the default the vault accepted, else the declared one.
        None => view
            .get(&default_row_key(&decl.name))
            .and_then(|r| r.read::<DefaultRow>())
            .filter(|d| d.key == decl.name)
            .map_or_else(|| decl.default.clone(), |d| d.value),
    })
}

fn arm_named_jobs(
    view: &dyn View,
    tables: &Tables,
    decl: &KeyDecl,
    value: &Value,
    now: Moment,
    zones: &KnownZones,
) -> Result<Batch, Refusal> {
    let mut named = RegisterBuilder::<JobDecl>::new("job");
    for job in &decl.on_change.jobs_armed_again {
        if let Some(found) = tables.jobs.declared(job) {
            // Names are unique in the table they come from, so this list cannot hold one twice.
            let _ = named.declare(&found.owner, found.name.clone(), found.what.clone());
        }
    }
    core_schedule::arm_again_from_changed_key_with_zones(
        view,
        &named.close(),
        &decl.name,
        value,
        now,
        zones,
    )
}
