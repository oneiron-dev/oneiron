//! Gate-local durable approval record and eligibility planner for `ApproveOnce` on
//! `pack.accept_non_widening_upgrades`.
//!
//! Ensures `checkin.once_yes` ONLY ever commits to pins verified eligible and non-widening
//! against real compiled declarations, bodies, installed catalogue, Owner-proved catalogue base,
//! install checks, first-due scheduling, and rebuilt tables; and keeps that exact verified pin
//! list across resume/reopen even if a pin later becomes `BodyNotHere`, `CheckFailed`, or
//! `NotWaiting` before `tick()` runs.

use super::held::HeldAct;
use crate::Gate;
use crate::core_body::part_a::pack::{AcceptNonWideningUpgradesArgs, VerifiedBatchUpgradePins};
use crate::types::{HeldId, ReadState};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_checkin::{AskId, AskRow};
use core_gate_read::opening::canonical_batch_upgrade_pins;
use core_pack_api::{ActInput, Pin};
use core_rows::scope::Place;
use core_rows::store::{Batch, Draft, Expected, RowKey, View};
use serde::{Deserialize, Serialize};

const PACK_BATCH_ONCE_PREFIX: &[u8] = b"pack_batch_once/";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct PackBatchOnceRecord {
    pub ask: AskId,
    pub held: HeldId,
    pub effect: Id,
    pub place: Place,
    pub pins: Vec<Pin>,
}

fn record_key(id: &HeldId) -> RowKey {
    let stored = id.0.to_stored();
    let mut key = Vec::with_capacity(PACK_BATCH_ONCE_PREFIX.len() + stored.len());
    key.extend_from_slice(PACK_BATCH_ONCE_PREFIX);
    key.extend_from_slice(&stored);
    RowKey::new(crate::kinds::TABLE_LOCAL, key)
}

pub(crate) fn read_record(view: &dyn View, id: &HeldId) -> Option<PackBatchOnceRecord> {
    view.get(&record_key(id))?.read()
}

fn decode_frozen_batch_args(frame_bytes: &[u8]) -> Result<AcceptNonWideningUpgradesArgs, Refusal> {
    let invalid = || {
        Refusal::new(
            core_gate_read::words::INPUT_UNREADABLE,
            "the attached target frame is not a canonical ActInput encoding",
        )
    };
    let (frame, rest) =
        postcard::take_from_bytes::<ActInput>(frame_bytes).map_err(|_| invalid())?;
    if !rest.is_empty() || frame.encode() != frame_bytes {
        return Err(invalid());
    }
    let (args, tail) = postcard::take_from_bytes::<AcceptNonWideningUpgradesArgs>(&frame.args)
        .map_err(|_| invalid())?;
    if !tail.is_empty() {
        return Err(invalid());
    }
    Ok(args)
}

fn validate_record_against_held(
    rec: PackBatchOnceRecord,
    held: &HeldAct,
) -> Option<VerifiedBatchUpgradePins> {
    if rec.ask != held.ask || rec.held != held.id || rec.effect != held.effect {
        return None;
    }
    let args = decode_frozen_batch_args(&held.input).ok()?;
    let verified = VerifiedBatchUpgradePins::from_approved(rec.pins)?;
    let requested = canonical_batch_upgrade_pins(&args.upgrades);
    verified
        .pins()
        .iter()
        .all(|pin| requested.contains(pin))
        .then_some(verified)
}

/// Reloads and verifies the saved `PackBatchOnceRecord` for a resumed held act + ask pair.
pub(crate) fn read_verified_for_held(
    view: &dyn View,
    held: &HeldAct,
    ask: &AskRow,
) -> Option<VerifiedBatchUpgradePins> {
    if held.ask != ask.id || held.effect != ask.act.effect {
        return None;
    }
    let rec = read_record(view, &held.id)?;
    if rec.ask != ask.id || rec.effect != ask.act.effect {
        return None;
    }
    validate_record_against_held(rec, held)
}

/// Reloads and verifies the saved `PackBatchOnceRecord` for a resumed held act at execution.
pub(crate) fn read_verified_for_resumed(
    view: &dyn View,
    held: &HeldAct,
) -> Option<VerifiedBatchUpgradePins> {
    let rec = read_record(view, &held.id)?;
    validate_record_against_held(rec, held)
}

pub(crate) fn put_record(view: &dyn View, record: &PackBatchOnceRecord) -> Batch {
    let key = record_key(&record.held);
    crate::budget::pin(view, key.clone()).put(Draft::of(
        key,
        crate::kinds::KIND_LOCAL,
        record.place,
        record,
    ))
}

pub(crate) fn clear_record(view: &dyn View, id: &HeldId) -> Batch {
    let key = record_key(id);
    match view.get(&key) {
        Some(row) => Batch::new()
            .expect(key.clone(), Expected::Version(row.version()))
            .delete(key),
        None => Batch::new(),
    }
}

/// Shared table-rebuild check used by both `ApproveOnce` eligibility planning and execution of
/// `pack.accept_non_widening_upgrades`.
pub(crate) fn rebuild_tables_for_batch(
    gate: &Gate,
    read: &ReadState,
    over: &dyn View,
) -> Result<core_pack::Tables, Refusal> {
    let core = crate::tables::core_decl()?;
    // Judge held-row liveness over the whole snapshot before narrowing (PK-1) so rebuilding
    // tables over an act's overlay reads catalogue rows without serving held rows into the act.
    let opened = crate::tables::open_tables_from_judged(&core, &gate.compiled, over, |row| {
        core_pack::catalogue::live_held(&read.snapshot, row)
    })?;
    if !opened.left_out.is_empty() {
        let baseline_left_out: std::collections::BTreeSet<Name> =
            crate::tables::open_tables_from(&core, &gate.compiled, &read.snapshot)
                .map(|b| b.left_out.into_iter().map(|(p, _)| p.name).collect())
                .unwrap_or_default();
        if let Some((pin, refusal)) = opened
            .left_out
            .into_iter()
            .find(|(p, _)| !baseline_left_out.contains(&p.name))
        {
            return Err(Refusal::new(
                refusal.word,
                format!("{} {}: {}", pin.name, pin.version, refusal.why),
            ));
        }
    }
    let mut tables = opened.tables;
    tables.line_raise_allowed = gate.line_raise_allowed;
    tables.texts.linked = gate.tables.texts.linked.clone();
    let _ = crate::verbs::build_verb_table(&tables, &crate::core_body::all(), &gate.bodies, over)?;
    Ok(tables)
}

/// Computes the canonical non-empty set of eligible non-widening waiting pack upgrades for
/// `frame_bytes` against this machine's real compiled declarations, bodies, catalogue, proved
/// catalogue base, install checks, first-due scheduling, and rebuilt tables.
/// Returns `Ok(None)` when zero named pins are eligible.
pub(crate) fn plan_eligible(
    gate: &Gate,
    read: &ReadState,
    place: Place,
    frame_bytes: &[u8],
) -> Result<Option<VerifiedBatchUpgradePins>, Refusal> {
    let args = decode_frozen_batch_args(frame_bytes)?;
    let bodies: Vec<Pin> = gate.bodies.iter().map(|b| b.pin()).collect();
    Ok(VerifiedBatchUpgradePins::plan(
        &read.snapshot,
        &read.folded,
        &read.tables,
        read.machine,
        read.copy.storage,
        read.times.recording,
        place,
        &args.upgrades,
        &gate.compiled,
        &bodies,
        |pack| crate::open::read_proved_catalogue_record(&read.snapshot, pack),
        |over| rebuild_tables_for_batch(gate, read, over),
    ))
}
