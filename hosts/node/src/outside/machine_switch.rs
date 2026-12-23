//! Host-side execution switch adapter for `gpu.machine.switch` / `gpu.machine.switch_ack`.
//!
//! Runs on the target machine itself (home or paired):
//! - Inspects ONLY this machine's own `gpu.machine_switch` request row (`gate.machine()`).
//!   Never touches or forges a foreign machine's slot.
//! - Signs both `setting.set` (at `SettingPlace::Machine(me)`) and `gpu.machine.switch_ack`
//!   strictly with `Gate::present_machine_key` — never falling back to an ambient Owner key.
//! - Binds deterministic `CallId`s to `(me, request_revision)` so restarts are idempotent
//!   and never blind-retry against a newer request.
//! - Refuses to overwrite a direct person-signed `gpu.machine.execution` Setting act that
//!   superseded a pending switch request (Owner direct pause/retirement always wins).

use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_gate::types::{CallAnswer, CallId, ReadState, Receipt, ReceiptEnd, ReceiptId, Times};
use core_gate::{Gate, commit, judge};
use core_pack_api::ActInput;
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_people::PersonId;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Row, View};
use pack_gpu_jobs::fleet::switch::{
    self, SWITCH, SWITCH_ACK, SwitchAckArgs, SwitchAckRow, SwitchRequestRow, SwitchStatus,
};
use pack_gpu_jobs::keys;

/// Outcome of one host-side pass applying any pending execution switch for this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SwitchDriveOutcome {
    /// No switch request stands for this machine.
    Idle,
    /// The standing switch request was already acknowledged by this machine.
    AlreadyAcked { request: Id, setting_act: Id },
    /// A direct person-signed Setting write superseded the pending switch request.
    Superseded { setting_act: Id },
    /// A switch row exists for this machine but is malformed, foreign, or lacks an authorized direct person receipt.
    Ignored,
    /// This machine has no local machine signing key; no ambient owner fallback is attempted.
    NoMachineKey,
    /// Applying `gpu.machine.execution` at this machine's own slot via `setting.set` was refused.
    SettingRefused(Refusal),
    /// Calling `gpu.machine.switch_ack` was refused.
    AckRefused(Refusal),
    /// Either `setting.set` or `gpu.machine.switch_ack` did not settle synchronously (e.g. held).
    Pending,
    /// Target machine applied `setting.set` at its own slot and acknowledged the revision.
    Acked(SwitchStatus),
}

fn encode<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("switch adapter form encodes")
}

/// Core request verification shared by `ReadState` (ports) and `&Gate` (host adapter / queries).
pub(crate) fn verified_request_with(
    view: &dyn View,
    machine: Id,
    person_authorized: impl FnOnce(Id, Place, Moment) -> bool,
) -> Option<(Row, SwitchRequestRow, Receipt)> {
    let req_key = switch::request_key(machine);
    let req_row = view.get(&req_key)?;
    let req = req_row.read_in_form::<SwitchRequestRow>().ok()?;
    if req.machine != machine || req_row.stamp.who != req.requested_by {
        return None;
    }
    let req_receipt = commit::read_receipt(view, &ReceiptId(req_row.stamp.basis))?;
    if req_receipt.end != ReceiptEnd::Applied
        || req_receipt.outer.is_some()
        || req_receipt.carried.is_some()
        || req_receipt.verb != SWITCH
        || req_receipt.call.0 != req.revision
        || req_receipt.actor.kind != HolderKind::Person
        || req_receipt.actor.id != req.requested_by
        || req_receipt.for_whom != req_receipt.actor
        || !req_receipt.changed.contains(&req_key)
    {
        return None;
    }
    person_authorized(req.requested_by, req_receipt.place, req_receipt.at).then_some((
        req_row,
        req,
        req_receipt,
    ))
}

/// Verifies that `machine` has a standing `gpu.machine_switch` request backed by an applied,
/// direct person receipt from an Owner or holder of a vault-level Owner Grant naming
/// `setting.key.gpu.machine.execution`.
pub(crate) fn verified_request(
    read: &ReadState,
    owners: &[PersonId],
    machine: Id,
) -> Option<(Row, SwitchRequestRow, Receipt)> {
    verified_request_with(&read.snapshot, machine, |person_id, place, at| {
        let person = PersonId(person_id);
        if owners.contains(&person) {
            return true;
        }
        if !read.folded.people.is_in(&person) {
            return false;
        }
        let Ok(chain) = judge::parent_chain_of(read, &place) else {
            return false;
        };
        !core_grant::judge::owner_grants_naming(
            &Holder::person(person),
            &keys::MACHINE_EXECUTION,
            &core_grant::Reach::Vault,
            &read.folded.grant,
            &read.folded.people,
            &chain,
            at,
        )
        .is_empty()
    })
}

/// Verifies that `machine` has a standing `gpu.machine_switch` ack row matching `req`,
/// backed by an applied direct machine receipt from `Holder::machine(machine)`.
pub(crate) fn verified_ack(
    view: &dyn View,
    machine: Id,
    req: &SwitchRequestRow,
) -> Option<SwitchAckRow> {
    let ack_key = switch::ack_key(machine);
    let ack_row = view.get(&ack_key)?;
    let ack = ack_row.read_in_form::<SwitchAckRow>().ok()?;
    if ack.machine != machine
        || ack.request != req.revision
        || ack.mode != req.mode
        || ack_row.stamp.who != machine
    {
        return None;
    }
    let ack_receipt = commit::read_receipt(view, &ReceiptId(ack_row.stamp.basis))?;
    let ok = ack_receipt.end == ReceiptEnd::Applied
        && ack_receipt.outer.is_none()
        && ack_receipt.carried.is_none()
        && ack_receipt.verb == SWITCH_ACK
        && ack_receipt.actor == Holder::machine(machine)
        && ack_receipt.for_whom == Holder::machine(machine)
        && ack_receipt.changed.contains(&ack_key);
    ok.then_some(ack)
}

/// Whether the slot of `gpu.machine.execution` at `place` holds a value. A slot that was cleared keeps the act that
/// cleared it as its head, and that act puts nothing in force: the pack reads none there either.
fn holds_a_value(view: &dyn View, place: SettingPlace) -> bool {
    let slot = core_setting::value_row_key(&keys::MACHINE_EXECUTION, &place);
    view.get(&slot).is_some()
}

/// Returns the settled person-signed `gpu.machine.execution` act `Id` currently in force for
/// `machine` (preferring `SettingPlace::Machine(machine)` over `SettingPlace::Vault`), if any.
pub(crate) fn live_person_setting_act(read: &ReadState, machine: Id) -> Option<Id> {
    let heads_at = |place: SettingPlace| {
        if !holds_a_value(&read.snapshot, place) {
            return Vec::new();
        }
        read.folded.setting.heads(&core_setting::SlotId {
            key: keys::MACHINE_EXECUTION,
            place,
        })
    };
    let machine_heads = heads_at(SettingPlace::Machine(machine));
    let heads = if !machine_heads.is_empty() {
        machine_heads
    } else {
        heads_at(SettingPlace::Vault)
    };
    let [head] = heads.as_slice() else {
        return None;
    };
    let signed = core_vault::log::act(&read.snapshot, &core_vault::ActId(*head))?;
    let is_person = signed.body.actor.is_some()
        || read
            .folded
            .people
            .person_of_key(&signed.body.signer)
            .is_some();
    is_person.then_some(*head)
}

pub(crate) fn live_person_setting_act_on_gate(gate: &Gate, machine: Id) -> Option<Id> {
    let snapshot = gate.store_snapshot();
    let act_at = |place: SettingPlace| {
        holds_a_value(&snapshot, place)
            .then(|| gate.setting_slot_signed_act(&keys::MACHINE_EXECUTION, place))
            .flatten()
    };
    let (act_id, who) =
        act_at(SettingPlace::Machine(machine)).or_else(|| act_at(SettingPlace::Vault))?;
    who.person_id().map(|_| act_id)
}

pub(crate) fn pending_switch_fences_with(
    view: &dyn View,
    machine: Id,
    person_authorized: impl FnOnce(Id, Place, Moment) -> bool,
    live_person_act: impl FnOnce() -> Option<Id>,
) -> bool {
    let req_key = switch::request_key(machine);
    if view.get(&req_key).is_none() {
        return false;
    }
    let Some((_, req, _)) = verified_request_with(view, machine, person_authorized) else {
        return false;
    };
    if verified_ack(view, machine, &req).is_some() {
        return false;
    }
    if let Some(person_act) = live_person_act()
        && Some(person_act) != req.base_setting_act
    {
        return false;
    }
    true
}

/// Returns `true` when an unacknowledged, authorized person-signed `gpu.machine.switch`
/// request stands for `machine` and has not been superseded by a newer direct person Setting write.
pub(crate) fn pending_switch_fences(read: &ReadState, owners: &[PersonId], machine: Id) -> bool {
    let view: &dyn View = &read.snapshot;
    let req_key = switch::request_key(machine);
    if view.get(&req_key).is_none() {
        return false;
    }
    let Some((_, req, _)) = verified_request(read, owners, machine) else {
        return false;
    };
    if verified_ack(view, machine, &req).is_some() {
        return false;
    }
    if let Some(person_act) = live_person_setting_act(read, machine)
        && Some(person_act) != req.base_setting_act
    {
        return false;
    }
    true
}

/// Applies any pending person-signed `gpu.machine.switch` request targeting `gate.machine()`:
/// 1. Verifies the request row, direct person receipt, vault-level authorization, and that no
///    newer direct person-signed Setting act superseded the request.
/// 2. Applies `gpu.machine.execution` at `SettingPlace::Machine(me)` via normal `setting.set` checks.
/// 3. Only after `setting.set` succeeds, calls `gpu.machine.switch_ack` signed as `Holder::machine(me)`.
pub fn drive_pending(gate: &mut Gate, now: Times) -> SwitchDriveOutcome {
    let me = gate.machine();
    let snapshot = gate.store_snapshot();

    // Fast path: O(1) lookup when no switch request exists or it is already acknowledged.
    let req_key = switch::request_key(me);
    let Some(req_row) = snapshot.get(&req_key) else {
        return SwitchDriveOutcome::Idle;
    };
    let Ok(req) = req_row.read_in_form::<SwitchRequestRow>() else {
        return SwitchDriveOutcome::Ignored;
    };
    if req.machine != me || req_row.stamp.who != req.requested_by {
        return SwitchDriveOutcome::Ignored;
    }
    if let Some(ack) = verified_ack(&snapshot, me, &req) {
        return SwitchDriveOutcome::AlreadyAcked {
            request: ack.request,
            setting_act: ack.setting_act,
        };
    }

    let Some((req_row, req, _)) = verified_request_with(&snapshot, me, |person, place, at| {
        gate.person_may_change_risky_setting(person, &keys::MACHINE_EXECUTION, place, at)
    }) else {
        return SwitchDriveOutcome::Ignored;
    };
    if let Some(person_act) = live_person_setting_act_on_gate(gate, me)
        && Some(person_act) != req.base_setting_act
    {
        return SwitchDriveOutcome::Superseded {
            setting_act: person_act,
        };
    }

    let place = req_row.place;
    drop(snapshot);

    let set_call = CallId::of(&[
        b"host.machine_switch.set",
        me.as_bytes(),
        req.revision.as_bytes(),
    ]);
    let Some(set_presented) = gate.present_machine_key(set_call, now) else {
        return SwitchDriveOutcome::NoMachineKey;
    };
    let set_args = SlotValue {
        key: keys::MACHINE_EXECUTION,
        place: SettingPlace::Machine(me),
        value: Value::Name(req.mode.as_setting_name()),
    };
    let set_input = ActInput {
        args: encode(&set_args),
        ..ActInput::default()
    }
    .encode();
    match gate.call(
        core_gate::types::CallReq {
            call: set_call,
            verb: SET,
            input: set_input,
            presented: set_presented,
            for_whom: None,
            place,
        },
        now,
    ) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Refused { refusal, .. } => return SwitchDriveOutcome::SettingRefused(refusal),
        _ => return SwitchDriveOutcome::Pending,
    }

    let ack_call = CallId::of(&[
        b"host.machine_switch.ack",
        me.as_bytes(),
        req.revision.as_bytes(),
    ]);
    let Some(ack_presented) = gate.present_machine_key(ack_call, now) else {
        return SwitchDriveOutcome::NoMachineKey;
    };
    let ack_args = SwitchAckArgs {
        machine: me,
        request: req.revision,
        mode: req.mode,
    };
    let ack_input = ActInput {
        args: encode(&ack_args),
        ..ActInput::default()
    }
    .encode();
    match gate.call(
        core_gate::types::CallReq {
            call: ack_call,
            verb: SWITCH_ACK,
            input: ack_input,
            presented: ack_presented,
            for_whom: None,
            place,
        },
        now,
    ) {
        CallAnswer::Done { output, .. } => match postcard::from_bytes::<SwitchStatus>(&output) {
            Ok(status) => SwitchDriveOutcome::Acked(status),
            Err(_) => SwitchDriveOutcome::Ignored,
        },
        CallAnswer::Refused { refusal, .. } => SwitchDriveOutcome::AckRefused(refusal),
        _ => SwitchDriveOutcome::Pending,
    }
}
