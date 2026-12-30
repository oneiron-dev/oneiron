//! What a changed Setting key's hook owes (step 2, seam 9: "D3 names the page's one hook as data:
//! which job of the pack is armed again and which waits are cleared when the key changes. The Gate
//! does both in the commit of the change; no code of the pack runs inside the write"; setting's
//! notes: "apply `KeyDecl::on_change` in the commit of every change of a value in force, including
//! a projection and an arriving act").

use core_pack::Tables;
use core_schedule::KnownZones;
use core_base::register::{Refusal, RegisterBuilder};
use core_decls::schedule::JobDecl;
use core_rows::scope::Moment;
use core_decls::setting::{KeyDecl, Value};
use core_setting::{DefaultRow, RowValue, TABLE_VALUE, ValueRow, default_row_key, slot_of_row_key};
use core_rows::store::{Batch, Op, RowKey, View, Want};

/// One change of a row, as the hook reads it: the key, and the new body (`None`: deleted).
type Changed<'a> = (&'a RowKey, Option<&'a [u8]>);

/// What the hooks of the keys `batch` changes owe: the due rows of the jobs each hook names, armed
/// again from the key's new value (Schedule's `arm_again_from_changed_key`). Empty when the batch
/// changes no `setting.value` row whose key has a hook, or writes a value equal to the one there.
/// A value that is not a cadence refuses the whole change (Schedule's rule).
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
    let mut changes: Vec<Changed<'_>> = Vec::new();
    for want in &batch.wants {
        match want {
            Want::Put(d) => changes.push((&d.key, Some(&d.body))),
            Want::Delete(key) => changes.push((key, None)),
            Want::Owe { .. } => {}
        }
    }
    for op in arrived {
        match op {
            Op::Put { key, row } => changes.push((key, Some(&row.body))),
            Op::Delete { key } => changes.push((key, None)),
            _ => {}
        }
    }
    let mut out = Batch::new();
    let mut woken = false;
    for (key, body) in changes {
        if key.table != TABLE_VALUE {
            continue;
        }
        let Some(slot) = slot_of_row_key(key).or_else(|| core_setting::pin_of_row_key(key)) else {
            continue;
        };
        let Some(decl) = tables.keys.get(&slot.key) else { continue };
        if decl.on_change.is_empty() {
            continue;
        }
        // The one named kind of wait the Gate keeps: an act parked because its seal waits for the encryption policy
        // (`secret.seal_waits_for_policy`). ANY change of the row of the policy's key (its value or what stands on
        // it) owes each parked act its next run, in this commit; that run reads the policy again. Only the policy's
        // own key wakes them: a pack's key that names the wait in its hook wakes nothing.
        let clears_the_seals = slot.key == core_secret::policy::KEY_CRYPTO_POLICY && decl.on_change.waits_cleared.contains(&core_secret::policy::WAIT_SEAL_FOR_POLICY);
        if !woken && clears_the_seals && view.get(key).map(|row| row.body) != body.map(<[u8]>::to_vec) {
            out = crate::call::wake_parked(view, out);
            woken = true;
        }
        let Some(value) = new_value(view, decl, key, body) else { continue };
        // TRIAL[gate-g5-6]: Run has no named kind of wait, so any other name in `waits_cleared` matches nothing; a wait on the key's own row wakes at tick from this change's feed entry.
        out = out.and(arm_named_jobs(view, tables, decl, &value, now, zones)?);
    }
    Ok(out)
}

/// Need G80: the stored values at every row of a keyed kind that leaves this machine's view in this commit, taken
/// in the same commit (`core_setting::end_values_at_row`): a row of a pack's kind has no making, so a row made again
/// under the same key is the same place, and its read leans on the old value having left with the old row. Every
/// path is seen here: a delete of a body's or of the core's, an erase, and a delete that arrived from another
/// machine, and a put of ANOTHER KIND over the row's key (made here or arriving), which takes the row of the keyed
/// kind away as a delete does. The row's kind is read from the row as it stands before the commit. A row deleted
/// and put again under its kind in the same commit does not leave. Nothing is signed and no power to change a
/// Setting is asked: the values go with their row.
pub(super) fn values_leaving(view: &dyn View, tables: &Tables, batch: &Batch, arrived: &[Op]) -> Batch {
    if !tables.keys.iter().any(|key| !key.row_kinds.is_empty()) {
        return Batch::new();
    }
    // The last thing this commit does at each key: none for a delete, else the kind of the row it puts.
    let mut last: std::collections::BTreeMap<&RowKey, Option<&core_base::register::Name>> = std::collections::BTreeMap::new();
    for want in &batch.wants {
        match want {
            Want::Put(d) => drop(last.insert(&d.key, Some(&d.kind))),
            Want::Delete(key) => drop(last.insert(key, None)),
            Want::Owe { .. } => {}
        }
    }
    for op in arrived {
        match op {
            Op::Put { key, row } => drop(last.insert(key, Some(&row.kind))),
            Op::Delete { key } => drop(last.insert(key, None)),
            _ => {}
        }
    }
    let mut out = Batch::new();
    for (row, put) in last {
        let Some(held) = view.get(row) else { continue };
        if put != Some(&held.kind) && tables.keys.iter().any(|key| key.row_kinds.contains(&held.kind)) {
            out = out.and(core_setting::end_values_at_row(view, &tables.keys, None, &held.kind, row, None, core_setting::RowLeaves::Removed).0);
        }
    }
    out
}

/// The value the hook arms from, or `None` when the change leaves the slot's value as it was.
// TRIAL[gate-g5-7]: the hook arms every due row of a job from the slot's new value, whatever place the slot is at; Schedule's move takes one value, not the value in force for each due row.
fn new_value(view: &dyn View, decl: &KeyDecl, key: &RowKey, body: Option<&[u8]>) -> Option<Value> {
    let read = |bytes: &[u8]| postcard::from_bytes::<ValueRow>(bytes).ok().map(|r| r.value);
    let old = view.get(key).and_then(|r| read(&r.body));
    let new = match body {
        Some(bytes) => Some(read(bytes).unwrap_or(RowValue::Unreadable)),
        None => None,
    };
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

/// Arms again the jobs the hook names, and only those.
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
        view, &named.close(), &decl.name, value, now, zones,
    )
}
