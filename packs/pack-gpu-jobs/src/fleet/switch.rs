//! Revision-bound execution switching (`gpu.machine.switch`, `gpu.machine.switch_ack`)
//! and safety-incident reporting / conditional clearing (`gpu.machine.drained`,
//! `gpu.machine.clear_incident`).

use super::super::body::{Call, answer, refuse};
use crate::forms::{Blocker, OfferRow};
use crate::{blocker, effects, fit, keys, kinds, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::{SetBy, Value};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape};
use core_pack_api::{Answer, Declaration, FormWalker, Undo, VerbDecl};
use serde::{Deserialize, Serialize};

/// Verb: request an execution switch (`on` or `paused`) conditioned on the expected signed revision.
pub const SWITCH: Name = Name::new("gpu.machine.switch");
/// Verb: target machine acknowledges applying the requested switch at its own Setting slot.
pub const SWITCH_ACK: Name = Name::new("gpu.machine.switch_ack");
/// Verb: read drained safety incidents (all, or per-id for named home machines / leased box ids).
pub const DRAINED: Name = Name::new("gpu.machine.drained");
/// Verb: conditionally clear an observed safety incident with an ordered clear stamp.
pub const CLEAR_INCIDENT: Name = Name::new("gpu.machine.clear_incident");

/// Stored table holding person-signed switch requests (`<machine>`) and machine-signed acks (`<machine>/ack`).
pub const SWITCH_ROW: Name = Name::new("gpu.machine_switch");
/// Stored table holding safety incident records keyed by machine `Id` or leased box `Id`.
pub const INCIDENT_ROW: Name = Name::new("gpu.machine_incident");

/// Refusal word when a switch request or acknowledgement names a stale revision or mismatched state.
pub const SWITCH_STALE: Name = Name::new("gpu.switch_stale");
/// Refusal word when an incident clear names a stale/mismatched incident or a stale/equal/future stamp.
pub const INCIDENT_STALE: Name = Name::new("gpu.incident_stale");

/// Operator power guarding `gpu.machine.switch`: the existing risky Setting key power, no second power.
pub const EXECUTION_KEY_POWER: Name = Name::new("setting.key.gpu.machine.execution");

const SWITCH_REQ_FORM: Name = Name::new("gpu.form.machine_switch");
const SWITCH_STATUS_FORM: Name = Name::new("gpu.form.machine_switch_status");
const SWITCH_ACK_FORM: Name = Name::new("gpu.form.machine_switch_ack");
const DRAINED_ASK_FORM: Name = Name::new("gpu.form.machine_drained_ask");
const DRAINED_SEEN_FORM: Name = Name::new("gpu.form.machine_drained_seen");
const CLEAR_INCIDENT_FORM: Name = Name::new("gpu.form.machine_clear_incident");
const CLEAR_INCIDENT_OUT_FORM: Name = Name::new("gpu.form.machine_clear_incident_out");

const MAX_REASON_BYTES: usize = 4096;

/// Target execution state that `gpu.machine.switch` may request.
/// Making this a two-variant enum prevents requesting `off`, `draining`, or arbitrary names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwitchMode {
    On,
    Paused,
}

impl SwitchMode {
    pub fn as_setting_name(self) -> Name {
        match self {
            Self::On => Name::new(fit::EXECUTION_ON),
            Self::Paused => Name::new("paused"),
        }
    }

    pub fn from_setting_name(name: &str) -> Option<Self> {
        match name {
            "on" => Some(Self::On),
            "paused" => Some(Self::Paused),
            _ => None,
        }
    }
}

/// Input of `gpu.machine.switch`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchRequest {
    pub machine: Id,
    /// Signed act `Id` of the execution value currently in force for `machine`
    /// (`None` when no settled revision stands yet).
    pub expected_revision: Option<Id>,
    pub mode: SwitchMode,
    /// Optional operator reason; kept and shown to eligible pickers when given, never required.
    #[serde(default)]
    pub reason: Option<String>,
}

/// Stored row at `request_key(machine)` in table `gpu.machine_switch`.
/// Written exclusively by direct person calls to `gpu.machine.switch`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchRequestRow {
    pub machine: Id,
    /// The `gpu.machine.switch` act `Id` identifying this request.
    pub revision: Id,
    /// The revision this request was conditioned on.
    pub expected_revision: Option<Id>,
    pub mode: SwitchMode,
    #[serde(default)]
    pub reason: Option<String>,
    /// Proved person `Id` who signed this switch request.
    pub requested_by: Id,
    pub requested_at: Moment,
    /// Settled `gpu.machine.execution` Setting act `Id` in force when this pending switch chain
    /// was opened; distinguishes a superseding direct person Setting write from the prior act.
    #[serde(default)]
    pub base_setting_act: Option<Id>,
}

/// Input of `gpu.machine.switch_ack`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchAckArgs {
    pub machine: Id,
    /// The `gpu.machine.switch` request act `Id` being acknowledged.
    pub request: Id,
    /// The mode applied by the target machine to `gpu.machine.execution` at its own slot.
    pub mode: SwitchMode,
}

/// Stored row at `ack_key(machine)` in table `gpu.machine_switch`.
/// Written exclusively by direct machine calls to `gpu.machine.switch_ack`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchAckRow {
    pub machine: Id,
    pub request: Id,
    pub mode: SwitchMode,
    /// Signed `setting.set` act `Id` applied by `machine` at `SettingPlace::Machine(machine)`.
    pub setting_act: Id,
    pub acked_at: Moment,
    /// Version of `gpu.drain_ack` for `machine` at acknowledgement time, distinguishing a stale
    /// pre-ack observation from a later serving pass that observed a superseding direct Owner write.
    #[serde(default)]
    pub drain_ack_version_at_ack: Option<Id>,
}

/// Public view of a machine's execution switch state (returned by `switch`, `switch_ack`, and eligible reads).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchStatus {
    pub machine: Id,
    /// Current revision `Id`: `applied_revision` once acknowledged, else `request`.
    pub revision: Id,
    /// The `gpu.machine.switch` request act `Id`.
    pub request: Id,
    /// Signed `setting.set` act `Id` once acknowledged by `machine`.
    #[serde(default)]
    pub applied_revision: Option<Id>,
    pub mode: SwitchMode,
    #[serde(default)]
    pub reason: Option<String>,
    pub requested_by: Id,
    pub requested_at: Moment,
    pub acked: bool,
    #[serde(default)]
    pub acked_at: Option<Moment>,
}

/// Key of the person-signed switch request row for `machine` in `gpu.machine_switch`.
pub fn request_key(machine: Id) -> RowKey {
    RowKey::by_id(SWITCH_ROW, machine)
}

/// Key of the machine-signed switch acknowledgement row for `machine` in `gpu.machine_switch`.
pub fn ack_key(machine: Id) -> RowKey {
    let mut key = machine.to_stored().to_vec();
    key.extend_from_slice(b"/ack");
    RowKey::new(SWITCH_ROW, key)
}

pub(super) fn walk(w: &mut impl FormWalker) {
    w.form::<SwitchRequest>(SWITCH_REQ_FORM);
    w.form::<SwitchStatus>(SWITCH_STATUS_FORM);
    w.form::<SwitchAckArgs>(SWITCH_ACK_FORM);
    w.form::<incident::DrainedAsk>(DRAINED_ASK_FORM);
    w.form::<incident::DrainedSeen>(DRAINED_SEEN_FORM);
    w.form::<incident::ClearIncidentArgs>(CLEAR_INCIDENT_FORM);
    w.form::<incident::ClearIncidentOutcome>(CLEAR_INCIDENT_OUT_FORM);
}

pub(super) fn declare(d: &mut Declaration) {
    let mut switch_verb = VerbDecl::write(
        SWITCH,
        SWITCH_REQ_FORM,
        SWITCH_STATUS_FORM,
        REVERSIBLE_WORK,
        Undo::ByVerb { verb: SWITCH },
        &[effects::ROWS],
    );
    switch_verb.power = EXECUTION_KEY_POWER;

    let switch_ack_verb = VerbDecl::write(
        SWITCH_ACK,
        SWITCH_ACK_FORM,
        SWITCH_STATUS_FORM,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effects::ROWS],
    );

    let drained_verb = VerbDecl::read(DRAINED, DRAINED_ASK_FORM, DRAINED_SEEN_FORM).calling(
        core_pack_api::gate_facts::PORT,
        core_pack_api::gate_facts::HOLDS_POWER,
    );

    let clear_incident_verb = VerbDecl::write(
        CLEAR_INCIDENT,
        CLEAR_INCIDENT_FORM,
        CLEAR_INCIDENT_OUT_FORM,
        REVERSIBLE_WORK,
        Undo::OneWay,
        &[effects::ROWS],
    )
    .calling(
        core_pack_api::gate_facts::PORT,
        core_pack_api::gate_facts::HOLDS_POWER,
    );

    d.verbs.extend([
        switch_verb,
        switch_ack_verb,
        drained_verb,
        clear_incident_verb,
    ]);
    d.direct_only.extend([SWITCH, SWITCH_ACK]);
    d.kinds.extend(
        [SWITCH_ROW, INCIDENT_ROW].map(|name| KindDecl::new(name.clone(), name, Shape::Table)),
    );
    d.words.error_words.extend([SWITCH_STALE, INCIDENT_STALE]);
    d.words.purposes.push(
        Name::parse(incident::PURPOSE_INCIDENT.as_str()).expect("incident purpose is a name"),
    );
}

pub(super) fn call(name: &Name, c: &Call) -> Option<Result<Answer, Refusal>> {
    match name {
        n if n == &SWITCH => Some(switch_request(c)),
        n if n == &SWITCH_ACK => Some(switch_ack(c)),
        n if n == &DRAINED => Some(incident::drained(c)),
        n if n == &CLEAR_INCIDENT => Some(incident::clear_incident(c)),
        _ => None,
    }
}

fn read_request(c: &Call, machine: Id) -> (Option<SwitchRequestRow>, bool) {
    let Some(row) = c.view.get(&request_key(machine)) else {
        return (None, true);
    };
    match row.read_in_form::<SwitchRequestRow>() {
        Ok(req) if req.machine == machine && row.stamp.who == req.requested_by => (Some(req), true),
        _ => (None, false),
    }
}

fn read_ack(c: &Call, machine: Id) -> (Option<SwitchAckRow>, bool) {
    let Some(row) = c.view.get(&ack_key(machine)) else {
        return (None, true);
    };
    match row.read_in_form::<SwitchAckRow>() {
        Ok(ack) if ack.machine == machine && row.stamp.who == machine => (Some(ack), true),
        _ => (None, false),
    }
}

fn ack_matches_request(req: &SwitchRequestRow, ack: &SwitchAckRow) -> bool {
    ack.machine == req.machine && ack.request == req.revision && ack.mode == req.mode
}

fn status_of(req: &SwitchRequestRow, ack: Option<&SwitchAckRow>) -> SwitchStatus {
    let matched = ack.filter(|a| ack_matches_request(req, a));
    SwitchStatus {
        machine: req.machine,
        revision: matched.map_or(req.revision, |a| a.setting_act),
        request: req.revision,
        applied_revision: matched.map(|a| a.setting_act),
        mode: req.mode,
        reason: req.reason.clone(),
        requested_by: req.requested_by,
        requested_at: req.requested_at,
        acked: matched.is_some(),
        acked_at: matched.map(|a| a.acked_at),
    }
}

pub(crate) fn current_status(c: &Call, machine: Id) -> Option<SwitchStatus> {
    let (req, req_ok) = read_request(c, machine);
    let (ack, ack_ok) = read_ack(c, machine);
    if !req_ok || !ack_ok {
        return None;
    }
    req.as_ref().map(|r| status_of(r, ack.as_ref()))
}

fn vault_place() -> Place {
    Place::whole_world(Id::of(Purpose::new("vault.log_place"), &[]))
}

fn live_machine_setting(
    c: &Call,
    machine: Id,
    is_live: bool,
) -> (Option<Name>, Option<(Id, Holder)>, bool) {
    let origin = c
        .core
        .setting_origin_for_machine(&keys::MACHINE_EXECUTION, machine)
        .ok()
        .or_else(|| {
            is_live
                .then(|| c.core.setting_origin(&keys::MACHINE_EXECUTION).ok())
                .flatten()
        });
    let Some(origin) = origin else {
        let val = is_live
            .then(|| {
                c.setting(&keys::MACHINE_EXECUTION)
                    .and_then(Value::as_name)
                    .cloned()
            })
            .flatten();
        return (val, None, false);
    };
    let val = origin.value.as_name().cloned();
    if origin.mark != SetBy::Risky
        || (is_live && c.setting(&keys::MACHINE_EXECUTION) != Some(&origin.value))
    {
        return (val, None, true);
    }
    match origin.acts.as_slice() {
        [head] => (val, Some((head.act, head.who)), false),
        [] => (val, None, false),
        _ => (val, None, true),
    }
}

fn observed_superseding_direct(c: &Call, machine: Id, ack: &SwitchAckRow) -> Option<Id> {
    let row = c.view.get(&RowKey::by_id(kinds::DRAIN_ACK, machine))?;
    if Some(row.version()) == ack.drain_ack_version_at_ack {
        return None;
    }
    let obs = super::super::body::place_exit::recorded_ack(c, machine)?;
    (obs != ack.setting_act).then_some(obs)
}

fn current_revision(c: &Call, machine: Id) -> Result<Option<Id>, Refusal> {
    let (req, req_ok) = read_request(c, machine);
    let (ack, ack_ok) = read_ack(c, machine);
    if !req_ok || !ack_ok {
        return Err(refuse(
            words::INPUT_UNREADABLE,
            "corrupted machine switch row",
        ));
    }
    let (_, live_head, _) = live_machine_setting(c, machine, false);
    let observed_ack = super::super::body::place_exit::recorded_ack(c, machine);
    if let Some(req) = req {
        if let Some(ack) = ack.filter(|a| ack_matches_request(&req, a)) {
            if let Some((act_id, who)) = live_head
                && who.person_id().is_some()
                && act_id != ack.setting_act
            {
                return Ok(Some(act_id));
            }
            if live_head.is_none()
                && let Some(direct) = observed_superseding_direct(c, machine, &ack)
            {
                return Ok(Some(direct));
            }
            return Ok(Some(ack.setting_act));
        }
        if let Some((act_id, who)) = live_head
            && who.person_id().is_some()
            && Some(act_id) != req.base_setting_act
        {
            return Ok(Some(act_id));
        }
        return Ok(Some(req.revision));
    }
    if let Some((act_id, who)) = live_head {
        return Ok(who.person_id().map(|_| act_id));
    }
    Ok(observed_ack)
}

fn expect_as_read(c: &Call, batch: Batch, key: RowKey) -> Batch {
    let is = c
        .view
        .get(&key)
        .map_or(Expected::Absent, |row| Expected::Version(row.version()));
    batch.expect(key, is)
}

/// `gpu.machine.switch`: Owner or delegated operator (holding `setting.key.gpu.machine.execution`)
/// requests `on` or `paused` for `machine`, conditioned on the current signed revision `Id`.
fn switch_request(c: &Call) -> Result<Answer, Refusal> {
    if c.core.called_by_a_body() || c.cx.actor != c.cx.for_whom || c.cx.actor.person_id().is_none()
    {
        return Err(refuse(
            super::WRONG_MACHINE,
            "only a direct person holding execution switch authority may request a switch",
        ));
    }
    let args: SwitchRequest = c.args()?;
    if args
        .reason
        .as_deref()
        .is_some_and(|r| r.len() > MAX_REASON_BYTES)
    {
        return Err(refuse(
            words::INPUT_UNREADABLE,
            "switch reason exceeds maximum length",
        ));
    }
    let current = current_revision(c, args.machine)?;
    if args.expected_revision != current {
        return Err(refuse(
            SWITCH_STALE,
            "expected execution revision does not match the revision in force",
        ));
    }
    let (prev_req, _) = read_request(c, args.machine);
    let (prev_ack, _) = read_ack(c, args.machine);
    let (_, live_head, _) = live_machine_setting(c, args.machine, false);
    let live_act = live_head.map(|(id, _)| id);
    let base_setting_act = match (prev_req, prev_ack) {
        (Some(pr), pa)
            if !pa.as_ref().is_some_and(|a| ack_matches_request(&pr, a))
                && (live_act.is_none() || live_act == pr.base_setting_act) =>
        {
            pr.base_setting_act
        }
        _ => live_act,
    };
    let row = SwitchRequestRow {
        machine: args.machine,
        revision: c.cx.act,
        expected_revision: args.expected_revision,
        mode: args.mode,
        reason: args.reason,
        requested_by: c.cx.actor.id,
        requested_at: c.cx.at,
        base_setting_act,
    };
    let req_key = request_key(args.machine);
    let target_place = vault_place();
    let mut batch = expect_as_read(c, Batch::new(), req_key.clone());
    batch = expect_as_read(c, batch, ack_key(args.machine));
    batch = expect_as_read(c, batch, RowKey::by_id(kinds::DRAIN_ACK, args.machine));
    let draft = Draft::in_form(req_key, SWITCH_ROW, target_place, &row)
        .map_err(|_| refuse(words::INPUT_UNREADABLE, "the switch row has no stored form"))?;
    batch = batch.put(draft);
    let out = status_of(&row, None);
    Ok(Answer {
        batch,
        ..answer(&out)
    })
}

/// `gpu.machine.switch_ack`: target machine acknowledges applying the requested mode
/// to `gpu.machine.execution` at its own slot via a fresh machine-signed `setting.set` act.
fn switch_ack(c: &Call) -> Result<Answer, Refusal> {
    let args: SwitchAckArgs = c.args()?;
    if c.core.called_by_a_body()
        || c.cx.actor != Holder::machine(args.machine)
        || c.cx.for_whom != Holder::machine(args.machine)
    {
        return Err(refuse(
            super::WRONG_MACHINE,
            "only the target machine itself may acknowledge its execution switch",
        ));
    }
    let (req, req_ok) = read_request(c, args.machine);
    let (prev_ack, ack_ok) = read_ack(c, args.machine);
    if !req_ok || !ack_ok {
        return Err(refuse(
            words::INPUT_UNREADABLE,
            "corrupted machine switch row",
        ));
    }
    let Some(req) = req else {
        return Err(refuse(
            SWITCH_STALE,
            "no person-signed switch request stands for this machine",
        ));
    };
    if req.revision != args.request || req.mode != args.mode {
        return Err(refuse(
            SWITCH_STALE,
            "switch acknowledgement does not match the standing request",
        ));
    }
    if prev_ack.as_ref().is_some_and(|a| a.request == args.request) {
        return Err(refuse(
            SWITCH_STALE,
            "this switch request was already acknowledged",
        ));
    }
    let origin = c.core.setting_origin(&keys::MACHINE_EXECUTION)?;
    let expected_val = Value::Name(args.mode.as_setting_name());
    if origin.mark != SetBy::Risky
        || c.setting(&keys::MACHINE_EXECUTION) != Some(&origin.value)
        || origin.value != expected_val
    {
        return Err(refuse(
            SWITCH_STALE,
            "machine's live gpu.machine.execution setting does not match the requested mode",
        ));
    }
    let [head] = origin.acts.as_slice() else {
        return Err(refuse(
            SWITCH_STALE,
            "machine's gpu.machine.execution setting has no settled signed act",
        ));
    };
    if head.who != Holder::machine(args.machine) {
        return Err(refuse(
            super::WRONG_MACHINE,
            "machine acknowledgement requires a fresh setting.set signed by the target machine",
        ));
    }
    if prev_ack.as_ref().is_some_and(|a| a.setting_act == head.act)
        || req.expected_revision == Some(head.act)
        || req.base_setting_act == Some(head.act)
    {
        return Err(refuse(
            SWITCH_STALE,
            "execution setting has not advanced to a fresh signed act for this request",
        ));
    }
    let drain_ack_key = RowKey::by_id(kinds::DRAIN_ACK, args.machine);
    let drain_ack_version_at_ack = c.view.get(&drain_ack_key).map(|r| r.version());
    let ack = SwitchAckRow {
        machine: args.machine,
        request: req.revision,
        mode: args.mode,
        setting_act: head.act,
        acked_at: c.cx.at,
        drain_ack_version_at_ack,
    };
    let r_key = request_key(args.machine);
    let a_key = ack_key(args.machine);
    let mut batch = expect_as_read(c, Batch::new(), r_key.clone());
    batch = expect_as_read(c, batch, a_key.clone());
    batch = expect_as_read(c, batch, drain_ack_key);
    let draft = c.draft_beside(&r_key, a_key, &ack)?;
    batch = batch.put(draft);
    let out = status_of(&req, Some(&ack));
    Ok(Answer {
        batch,
        ..answer(&out)
    })
}

/// Checks whether a machine-signed `setting.set` act `setting_act` with live value `value`
/// on `machine` is backed by a matching person-signed switch request AND `machine`'s signed
/// `gpu.machine.switch_ack` for that exact `setting_act` (Rule A).
///
/// A machine acting alone (missing request, missing ack, wrong mode, or mismatched `setting_act`)
/// returns `false`.
pub(crate) fn paired_execution_proof(
    c: &Call,
    machine: Id,
    setting_act: Id,
    value: &Value,
) -> bool {
    let Some(mode) = value
        .as_name()
        .and_then(|n| SwitchMode::from_setting_name(n.as_str()))
    else {
        return false;
    };
    let (Some(req), true) = read_request(c, machine) else {
        return false;
    };
    let (Some(ack), true) = read_ack(c, machine) else {
        return false;
    };
    ack_matches_request(&req, &ack) && req.mode == mode && ack.setting_act == setting_act
}

/// Pure fence decision over decoded switch and incident evidence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FenceInput<'a> {
    pub machine: Id,
    pub request: Option<&'a SwitchRequestRow>,
    pub request_ok: bool,
    pub ack: Option<&'a SwitchAckRow>,
    pub ack_ok: bool,
    pub offer_execution: &'a str,
    pub observed_drain_ack: Option<Id>,
    pub drain_ack_version: Option<Id>,
    pub live_setting_value: Option<&'a str>,
    pub live_setting_act: Option<(Id, Holder)>,
    pub is_live: bool,
    pub machine_incident_active: bool,
    pub machine_incident_ok: bool,
    pub box_incident_active: bool,
    pub box_incident_ok: bool,
}

/// Pure fence law: evaluates whether new placement/launch on `machine` is blocked
/// by a pending/acknowledged switch fence, an unproved machine-only Setting, a live
/// retirement/pause Setting, or an active safety incident.
pub fn evaluate_fence(input: &FenceInput<'_>) -> Vec<Blocker> {
    let on = |word: Name| blocker::because(word, Some(input.machine));
    let mut blocked = Vec::new();

    if !input.machine_incident_ok
        || !input.box_incident_ok
        || input.machine_incident_active
        || input.box_incident_active
    {
        blocked.push(on(words::MACHINE_DRAINING));
    }

    if !input.request_ok || !input.ack_ok {
        blocked.push(on(words::EXECUTION_OFF));
        return blocked;
    }

    if let Some(live_val) = input.live_setting_value {
        if live_val == fit::EXECUTION_DRAINING {
            if !blocked.iter().any(|b| b.word == words::MACHINE_DRAINING) {
                blocked.push(on(words::MACHINE_DRAINING));
            }
            return blocked;
        }
        if live_val != fit::EXECUTION_ON {
            blocked.push(on(words::EXECUTION_OFF));
            return blocked;
        }
    }

    let superseded_pending_by_person_on = |req: &SwitchRequestRow| {
        input.live_setting_value == Some(fit::EXECUTION_ON)
            && input.live_setting_act.is_some_and(|(act_id, who)| {
                who.person_id().is_some() && Some(act_id) != req.base_setting_act
            })
    };

    match (input.request, input.ack) {
        (None, Some(_)) => {
            // Orphan ack without a person-signed request: fail closed.
            blocked.push(on(words::EXECUTION_OFF));
        }
        (None, None) => {
            // A machine-signed `on` with no switch request proves nothing on either side.
            if input.live_setting_value == Some(fit::EXECUTION_ON)
                && input
                    .live_setting_act
                    .is_some_and(|(_, who)| who == Holder::machine(input.machine))
            {
                blocked.push(on(words::EXECUTION_OFF));
            }
        }
        (Some(req), ack) => {
            let matched = ack.filter(|a| ack_matches_request(req, a));
            match (req.mode, matched) {
                // Pending disable: fence new placement and launch immediately unless superseded
                // by a newer direct person-signed `on`.
                (SwitchMode::Paused, None) => {
                    if !superseded_pending_by_person_on(req) {
                        blocked.push(on(words::EXECUTION_OFF));
                    }
                }
                // Acknowledged pause: stays fenced unless superseded by a direct person-signed `on`.
                (SwitchMode::Paused, Some(a)) => {
                    let superseded_by_person_on =
                        if let Some((act_id, who)) = input.live_setting_act {
                            input.live_setting_value == Some(fit::EXECUTION_ON)
                                && act_id != a.setting_act
                                && who.person_id().is_some()
                        } else if !input.is_live {
                            input.offer_execution == fit::EXECUTION_ON
                                && input.drain_ack_version != a.drain_ack_version_at_ack
                                && input
                                    .observed_drain_ack
                                    .is_some_and(|obs| obs != a.setting_act)
                        } else {
                            false
                        };
                    if !superseded_by_person_on {
                        blocked.push(on(words::EXECUTION_OFF));
                    }
                }
                // Pending `on`: NEVER effective before fresh machine acknowledgement (unless
                // superseded by a newer direct person-signed `on`).
                (SwitchMode::On, None) => {
                    if !superseded_pending_by_person_on(req) {
                        blocked.push(on(words::EXECUTION_OFF));
                    }
                }
                // Acknowledged `on`: verify a machine-signed live `on` still matches
                // `a.setting_act` on both placing and serving sides (never replay after pause!).
                (SwitchMode::On, Some(a)) => {
                    if let Some((act_id, who)) = input.live_setting_act
                        && who == Holder::machine(input.machine)
                        && act_id != a.setting_act
                    {
                        blocked.push(on(words::EXECUTION_OFF));
                    }
                }
            }
        }
    }

    blocked
}

/// Evaluates switch and safety-incident blockers for `machine` in `at_offer` / `at_offer_live`.
pub(crate) fn fence_blockers(
    c: &Call,
    machine: Id,
    offer: &OfferRow,
    is_live: bool,
) -> Vec<Blocker> {
    let (req, request_ok) = read_request(c, machine);
    let (ack, ack_ok) = read_ack(c, machine);
    let (m_inc, m_inc_ok) = incident::read_record(c, incident::IncidentTarget::machine(machine));
    let mut box_incident_active = false;
    let mut box_incident_ok = true;
    for box_id in incident::leased_boxes_for_machine(c, machine, Some(offer)) {
        let (b_inc, ok) = incident::read_record(c, incident::IncidentTarget::leased(box_id));
        if !ok {
            box_incident_ok = false;
        }
        if b_inc.as_ref().is_some_and(incident::is_active) {
            box_incident_active = true;
        }
    }
    let drain_ack_version = c
        .view
        .get(&RowKey::by_id(kinds::DRAIN_ACK, machine))
        .map(|r| r.version());
    let observed_drain_ack = super::super::body::place_exit::recorded_ack(c, machine);
    let (live_val_name, live_setting_act, live_conflicted) =
        live_machine_setting(c, machine, is_live);
    let mut blocked = evaluate_fence(&FenceInput {
        machine,
        request: req.as_ref(),
        request_ok,
        ack: ack.as_ref(),
        ack_ok,
        offer_execution: offer.execution.as_str(),
        observed_drain_ack,
        drain_ack_version,
        live_setting_value: live_val_name.as_ref().map(Name::as_str),
        live_setting_act,
        is_live,
        machine_incident_active: m_inc.as_ref().is_some_and(incident::is_active),
        machine_incident_ok: m_inc_ok,
        box_incident_active,
        box_incident_ok,
    });
    if live_conflicted && !blocked.iter().any(|b| b.word == words::EXECUTION_OFF) {
        blocked.push(blocker::because(words::EXECUTION_OFF, Some(machine)));
    }
    blocked
}

/// Adds switch and safety-incident row expectations to `expect_slot_evidence`.
pub(crate) fn expect_evidence(c: &Call, mut batch: Batch, machine: Id) -> Batch {
    batch = expect_as_read(c, batch, request_key(machine));
    batch = expect_as_read(c, batch, ack_key(machine));
    batch = expect_as_read(c, batch, RowKey::by_id(kinds::DRAIN_ACK, machine));
    batch = expect_as_read(c, batch, incident::row_key(machine));
    let offer = c.offer(machine);
    for box_id in incident::leased_boxes_for_machine(c, machine, offer.as_ref()) {
        batch = expect_as_read(c, batch, incident::row_key(box_id));
    }
    batch
}

/// Shared safety-incident record, inspection (`gpu.machine.drained`), and conditional clear
/// (`gpu.machine.clear_incident`) exported for both this row and child `fleet-drain-on-fast-ends`.
pub mod incident {
    use super::super::super::body::{Call, answer, refuse};
    use super::{
        CLEAR_INCIDENT, DRAINED, INCIDENT_ROW, INCIDENT_STALE, SwitchStatus, current_status,
        expect_as_read,
    };
    use crate::forms::{BoxRow, BoxState, DrainClearRow, OfferRow};
    use crate::{kinds, words};
    use core_pack_api::Answer;
    use core_pack_api::base::fingerprint::{Id, Purpose};
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::rows::scope::{Moment, Place};
    use core_pack_api::rows::store::{Batch, Draft, RowKey};
    use serde::{Deserialize, Serialize};
    use std::collections::BTreeMap;

    /// Fingerprint purpose for deterministic incident ids.
    pub const PURPOSE_INCIDENT: Purpose = Purpose::new("gpu.machine_incident");

    /// Re-exported names for child modules importing `pack_gpu_jobs::fleet::switch::incident`.
    pub const ROW: Name = INCIDENT_ROW;
    pub const VERB_DRAINED: Name = DRAINED;
    pub const VERB_CLEAR: Name = CLEAR_INCIDENT;
    pub const STALE: Name = INCIDENT_STALE;

    /// Which fleet execution target an incident belongs to.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    pub enum TargetKind {
        /// A home or paired machine, keyed by its machine `Id`.
        Machine,
        /// A leased incarnation, keyed by its box `Id`.
        Box,
    }

    /// Identifies either a home/paired machine or a leased incarnation (by box `Id`).
    #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
    pub struct IncidentTarget {
        pub kind: TargetKind,
        pub id: Id,
    }

    impl IncidentTarget {
        pub fn machine(id: Id) -> Self {
            Self {
                kind: TargetKind::Machine,
                id,
            }
        }

        pub fn leased(box_id: Id) -> Self {
            Self {
                kind: TargetKind::Box,
                id: box_id,
            }
        }
    }

    /// Proof of a conditional clear for one exact observed safety incident.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct IncidentClear {
        /// The exact incident `Id` that was cleared.
        pub incident: Id,
        /// The ordered clear stamp (strictly greater than `tripped_at` and any prior clear stamp).
        pub cleared_at: Moment,
        /// The `gpu.machine.clear_incident` act `Id`.
        pub clear_act: Id,
        /// Proved actor `Id` who cleared the incident.
        pub cleared_by: Id,
    }

    /// Stored `gpu.machine_incident` record shape shared with child `fleet-drain-on-fast-ends`.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct IncidentRecord {
        pub target: IncidentTarget,
        /// Unique revision-bound `Id` identifying this particular trip.
        pub incident: Id,
        /// Moment this trip occurred.
        pub tripped_at: Moment,
        /// Cause word (e.g. `gpu.machine_draining` or fast-ends drain cause from child E).
        pub cause: Name,
        /// Optional human detail / reason.
        #[serde(default)]
        pub reason: Option<String>,
        /// Optional triggering attempts `(order_id, attempt_n)` recorded by fast-ends detectors.
        #[serde(default)]
        pub attempts: Vec<(Id, u16)>,
        /// Last conditional clear recorded on this target; never absolves a different or newer trip.
        #[serde(default)]
        pub cleared: Option<IncidentClear>,
    }

    /// Input of `gpu.machine.drained`.
    #[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
    pub struct DrainedAsk {
        /// Empty: list all currently drained incidents visible to the caller.
        /// Non-empty: return one per-id entry in request order for each named home machine or leased box `Id`.
        #[serde(default)]
        pub targets: Vec<IncidentTarget>,
    }

    /// Per-target drain state distinguishing missing, clear (empty), and active drained incident.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum TargetDrainState {
        Missing,
        Clear {
            #[serde(default)]
            last_cleared: Option<IncidentClear>,
        },
        Drained(IncidentRecord),
    }

    /// One per-target result returned by `gpu.machine.drained`.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct DrainedEntry {
        pub target: IncidentTarget,
        pub state: TargetDrainState,
        /// Current switch state (including optional operator reason) for eligible pickers.
        #[serde(default)]
        pub switch: Option<SwitchStatus>,
    }

    /// Output of `gpu.machine.drained`.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct DrainedSeen {
        pub entries: Vec<DrainedEntry>,
    }

    /// Input of `gpu.machine.clear_incident`.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct ClearIncidentArgs {
        pub target: IncidentTarget,
        /// Observed incident `Id` being cleared.
        pub incident: Id,
        /// Observed `tripped_at` moment of that incident.
        pub tripped_at: Moment,
        /// Optional caller-supplied ordered clear stamp; when given, must satisfy
        /// `tripped_at < clear_at <= call.cx.at` (and `> previous cleared_at`).
        /// When absent, `call.cx.at` is used under the same strict ordering check.
        #[serde(default)]
        pub clear_at: Option<Moment>,
    }

    /// Output of `gpu.machine.clear_incident`.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct ClearIncidentOutcome {
        pub target: IncidentTarget,
        pub incident: Id,
        pub cleared_at: Moment,
        pub clear_act: Id,
    }

    /// Row key in `gpu.machine_incident` for a home machine `Id` or leased box `Id`.
    pub fn row_key(id: Id) -> RowKey {
        RowKey::by_id(INCIDENT_ROW, id)
    }

    /// Deterministic incident `Id` derived from target, trip moment, cause, and salt.
    pub fn incident_id(
        target: IncidentTarget,
        tripped_at: Moment,
        cause: &Name,
        salt: &[u8],
    ) -> Id {
        let kind_tag: &[u8] = match target.kind {
            TargetKind::Machine => b"machine",
            TargetKind::Box => b"box",
        };
        Id::of(
            PURPOSE_INCIDENT,
            &[
                kind_tag,
                target.id.as_bytes(),
                &tripped_at.0.to_be_bytes(),
                cause.as_str().as_bytes(),
                salt,
            ],
        )
    }

    /// Pure predicate: `true` iff `record` is currently an active (uncleared) safety incident.
    ///
    /// A previous clear only clears `record` if it names this exact `record.incident` AND
    /// carries a strictly later timestamp (`cleared_at > tripped_at`).
    pub fn is_active(record: &IncidentRecord) -> bool {
        record
            .cleared
            .as_ref()
            .is_none_or(|c| c.incident != record.incident || c.cleared_at <= record.tripped_at)
    }

    /// Pure constructor for child `fleet-drain-on-fast-ends` when recording a new safety trip:
    /// preserves any prior clear record so future clear stamps remain strictly monotonic,
    /// while ensuring `is_active` is `true` whenever `next.incident` differs from the prior cleared incident.
    pub fn record_trip(prev: Option<&IncidentRecord>, mut next: IncidentRecord) -> IncidentRecord {
        next.cleared = prev.and_then(|p| p.cleared.clone());
        next
    }

    /// Pure conditional-clear law: validates that clearing `record` with `(expected_incident,
    /// observed_tripped_at, stamp)` at wall time `now` is lawful.
    ///
    /// - Already-clear target -> `Err(words::DRAIN_NOT_CLEARABLE)`.
    /// - Mismatched incident id or trip moment -> `Err(INCIDENT_STALE)`.
    /// - Future stamp (`stamp > now`), stale/equal stamp (`stamp <= tripped_at`),
    ///   or non-increasing clear stamp (`stamp <= prev_cleared_at`) -> `Err(INCIDENT_STALE)`.
    pub fn validate_clear(
        record: &IncidentRecord,
        expected_incident: Id,
        observed_tripped_at: Moment,
        stamp: Moment,
        now: Moment,
    ) -> Result<(), Name> {
        if !is_active(record) {
            return Err(words::DRAIN_NOT_CLEARABLE);
        }
        if expected_incident != record.incident || observed_tripped_at != record.tripped_at {
            return Err(INCIDENT_STALE);
        }
        if stamp > now || stamp <= record.tripped_at {
            return Err(INCIDENT_STALE);
        }
        if record
            .cleared
            .as_ref()
            .is_some_and(|prev| stamp <= prev.cleared_at)
        {
            return Err(INCIDENT_STALE);
        }
        Ok(())
    }

    /// Pure state transition applying a validated `IncidentClear` to an `IncidentRecord`.
    pub fn apply_clear(
        record: &IncidentRecord,
        observed_tripped_at: Moment,
        clear: IncidentClear,
        now: Moment,
    ) -> Result<IncidentRecord, Name> {
        validate_clear(
            record,
            clear.incident,
            observed_tripped_at,
            clear.cleared_at,
            now,
        )?;
        Ok(IncidentRecord {
            cleared: Some(clear),
            ..record.clone()
        })
    }

    /// Builds a `Draft` for a new safety incident row at `place`, merging any prior clear
    /// record so future clear stamps remain strictly monotonic.
    /// Shared with child `fleet-drain-on-fast-ends`.
    pub fn trip_draft(
        place: Place,
        prev: Option<&IncidentRecord>,
        next: IncidentRecord,
    ) -> Result<(Draft, IncidentRecord), Refusal> {
        let key = row_key(next.target.id);
        let merged = record_trip(prev, next);
        let draft = Draft::in_form(key, INCIDENT_ROW, place, &merged).map_err(|_| {
            refuse(
                words::INPUT_UNREADABLE,
                "the incident row has no stored form",
            )
        })?;
        Ok((draft, merged))
    }

    pub(crate) fn read_record(c: &Call, target: IncidentTarget) -> (Option<IncidentRecord>, bool) {
        let Some(row) = c.view.get(&row_key(target.id)) else {
            return (None, true);
        };
        match row.read_in_form::<IncidentRecord>() {
            Ok(rec) if rec.target == target => (Some(rec), true),
            _ => (None, false),
        }
    }

    fn scope_incident_for(target: IncidentTarget, drained_since: Moment) -> IncidentRecord {
        let cause = words::MACHINE_DRAINING;
        let id = incident_id(target, drained_since, &cause, b"scope");
        IncidentRecord {
            target,
            incident: id,
            tripped_at: drained_since,
            cause,
            reason: None,
            attempts: Vec::new(),
            cleared: None,
        }
    }

    fn effective_drain_cleared_at(c: &Call, machine: Id, offer: &OfferRow) -> Option<Moment> {
        let row_clear = c
            .view
            .get(&RowKey::by_id(kinds::DRAIN_CLEAR, machine))
            .and_then(|r| r.read_in_form::<DrainClearRow>().ok())
            .map(|r| r.at);
        [offer.drain_cleared_at, row_clear]
            .into_iter()
            .flatten()
            .max()
    }

    fn scope_drain_active(c: &Call, machine: Id, offer: &OfferRow) -> Option<Moment> {
        let since = offer.facts.drained_since?;
        let cleared = effective_drain_cleared_at(c, machine, offer);
        if cleared.is_some_and(|at| since < at) {
            None
        } else {
            Some(since)
        }
    }

    fn is_owner_direct(c: &Call) -> bool {
        !c.core.called_by_a_body()
            && c.cx.actor == c.cx.for_whom
            && c.core
                .owners()
                .is_ok_and(|owners| c.cx.actor_is_owner(&owners))
    }

    fn eligible_for_machine(c: &Call, machine: Id) -> bool {
        if c.own
            || is_owner_direct(c)
            || super::super::super::body::reports::has_explicit_machine_list(c)
        {
            return true;
        }
        if let Some(snap_row) = c.view.get(&RowKey::by_id(super::super::HEAD, machine))
            && let Ok(snap) = snap_row.read_in_form::<super::super::Snapshot>()
        {
            return snap
                .places
                .iter()
                .any(|d| d.mount.lane.is_inside(&c.cx.place));
        }
        if let Some(offer_row) = c.view.get(&RowKey::by_id(kinds::OFFER, machine)) {
            return offer_row.place.is_inside(&c.cx.place);
        }
        if let Some(inc_row) = c.view.get(&row_key(machine)) {
            return inc_row.place.is_inside(&c.cx.place);
        }
        if let Some(sw_row) = c.view.get(&super::request_key(machine)) {
            return sw_row.place.is_inside(&c.cx.place);
        }
        false
    }

    fn box_in_scope(c: &Call, box_id: Id) -> Option<BoxRow> {
        c.row::<BoxRow>(&RowKey::by_id(kinds::BOX, box_id))
    }

    fn incident_in_scope(c: &Call, box_id: Id) -> Option<IncidentRecord> {
        let row = c.view.get(&row_key(box_id))?;
        if !c.own && !row.place.is_inside(&c.cx.place) {
            return None;
        }
        row.read_in_form::<IncidentRecord>()
            .ok()
            .filter(|r| r.target == IncidentTarget::leased(box_id))
    }

    pub(super) fn leased_boxes_for_machine(
        c: &Call,
        machine: Id,
        offer: Option<&OfferRow>,
    ) -> Vec<Id> {
        let mut boxes = Vec::new();
        if let Some(box_id) = offer.and_then(|o| o.rented) {
            boxes.push(box_id);
        }
        for (raw_key, row) in c.view.scan(&kinds::BOX, &[]) {
            if let Ok(box_row) = row.read_in_form::<BoxRow>()
                && box_row.machine == Some(machine)
                && !matches!(box_row.state, BoxState::Gone | BoxState::Lost)
                && let Some(box_id) = Id::from_stored(&raw_key)
                && !boxes.contains(&box_id)
            {
                boxes.push(box_id);
            }
        }
        boxes
    }

    fn offer_for_box(c: &Call, box_id: Id, box_row: Option<&BoxRow>) -> Option<(Id, OfferRow)> {
        if let Some(machine) = box_row.and_then(|b| b.machine)
            && let Some(offer) = c.offer(machine)
            && offer.rented.is_none_or(|r| r == box_id)
        {
            return Some((machine, offer));
        }
        c.offers()
            .into_iter()
            .find(|(_, offer)| offer.rented == Some(box_id))
    }

    /// Resolves the live incident record (if active) or last clear for one target.
    /// Returns `None` when the target is unknown or outside the caller's scope.
    fn resolve_target(
        c: &Call,
        target: IncidentTarget,
    ) -> Result<(TargetDrainState, Option<SwitchStatus>), Refusal> {
        match target.kind {
            TargetKind::Machine => {
                if !eligible_for_machine(c, target.id) {
                    return Ok((TargetDrainState::Missing, None));
                }
                let offer = c.offer(target.id);
                let (stored_inc, ok) = read_record(c, target);
                if !ok {
                    return Err(refuse(
                        words::INPUT_UNREADABLE,
                        "corrupted machine incident row",
                    ));
                }
                let sw = current_status(c, target.id);
                let scope_since = offer
                    .as_ref()
                    .and_then(|o| scope_drain_active(c, target.id, o));
                let known = offer.is_some() || stored_inc.is_some() || sw.is_some();
                if !known {
                    return Ok((TargetDrainState::Missing, None));
                }
                if let Some(rec) = stored_inc.as_ref().filter(|r| is_active(r)) {
                    return Ok((TargetDrainState::Drained(rec.clone()), sw));
                }
                if let Some(since) = scope_since {
                    let mut synth = scope_incident_for(target, since);
                    if !stored_inc
                        .as_ref()
                        .and_then(|r| r.cleared.as_ref())
                        .is_some_and(|cl| cl.incident == synth.incident && cl.cleared_at > since)
                    {
                        synth.cleared = stored_inc.and_then(|r| r.cleared);
                        return Ok((TargetDrainState::Drained(synth), sw));
                    }
                }
                Ok((
                    TargetDrainState::Clear {
                        last_cleared: stored_inc.and_then(|r| r.cleared),
                    },
                    sw,
                ))
            }
            TargetKind::Box => {
                let box_row = box_in_scope(c, target.id);
                let stored_inc = incident_in_scope(c, target.id);
                if box_row.is_none() && stored_inc.is_none() {
                    return Ok((TargetDrainState::Missing, None));
                }
                let linked_offer = offer_for_box(c, target.id, box_row.as_ref());
                let scope_since = linked_offer
                    .as_ref()
                    .and_then(|(m, o)| scope_drain_active(c, *m, o));
                if let Some(rec) = stored_inc.as_ref().filter(|r| is_active(r)) {
                    return Ok((TargetDrainState::Drained(rec.clone()), None));
                }
                if let Some(since) = scope_since {
                    let mut synth = scope_incident_for(target, since);
                    if !stored_inc
                        .as_ref()
                        .and_then(|r| r.cleared.as_ref())
                        .is_some_and(|cl| cl.incident == synth.incident && cl.cleared_at > since)
                    {
                        synth.cleared = stored_inc.and_then(|r| r.cleared);
                        return Ok((TargetDrainState::Drained(synth), None));
                    }
                }
                Ok((
                    TargetDrainState::Clear {
                        last_cleared: stored_inc.and_then(|r| r.cleared),
                    },
                    None,
                ))
            }
        }
    }

    /// `gpu.machine.drained`: lists drained incidents when `targets` is empty,
    /// or returns per-id results for named home machines / leased incarnations (by box `Id`).
    pub(crate) fn drained(c: &Call) -> Result<Answer, Refusal> {
        let ask: DrainedAsk = c.args()?;
        if !ask.targets.is_empty() {
            let mut entries = Vec::with_capacity(ask.targets.len());
            for target in ask.targets {
                let (state, switch) = resolve_target(c, target)?;
                entries.push(DrainedEntry {
                    target,
                    state,
                    switch,
                });
            }
            return Ok(answer(&DrainedSeen { entries }));
        }

        // Empty targets: collect all currently drained targets in scope, deduplicated and ordered.
        let mut candidates: BTreeMap<IncidentTarget, ()> = BTreeMap::new();
        for (machine, offer) in c.offers() {
            candidates.insert(IncidentTarget::machine(machine), ());
            if let Some(box_id) = offer.rented {
                candidates.insert(IncidentTarget::leased(box_id), ());
            }
        }
        for (_, row) in c.view.scan(&INCIDENT_ROW, &[]) {
            if let Ok(rec) = row.read_in_form::<IncidentRecord>() {
                candidates.insert(rec.target, ());
            }
        }
        for (raw_key, _) in c.rows::<BoxRow>(&kinds::BOX, &[]) {
            if let Some(box_id) = Id::from_stored(&raw_key) {
                candidates.insert(IncidentTarget::leased(box_id), ());
            }
        }

        let mut entries = Vec::new();
        for target in candidates.into_keys() {
            let (state, switch) = resolve_target(c, target)?;
            if matches!(state, TargetDrainState::Drained(_)) {
                entries.push(DrainedEntry {
                    target,
                    state,
                    switch,
                });
            }
        }
        Ok(answer(&DrainedSeen { entries }))
    }

    /// `gpu.machine.clear_incident`: conditional clear matching the observed incident
    /// and ordered clear stamp, reusing `orders::clear_drain_at` for scope-level drains.
    pub(crate) fn clear_incident(c: &Call) -> Result<Answer, Refusal> {
        let args: ClearIncidentArgs = c.args()?;
        let stamp = args.clear_at.unwrap_or(c.cx.at);
        let (state, _) = resolve_target(c, args.target)?;
        let active_record = match state {
            TargetDrainState::Missing => {
                return Err(refuse(
                    words::NO_SUCH_MACHINE,
                    "no machine or leased box of this id is visible here",
                ));
            }
            TargetDrainState::Clear { .. } => {
                return Err(refuse(
                    words::DRAIN_NOT_CLEARABLE,
                    "the target is not drained: there is nothing to clear",
                ));
            }
            TargetDrainState::Drained(rec) => rec,
        };

        let clear = IncidentClear {
            incident: args.incident,
            cleared_at: stamp,
            clear_act: c.cx.act,
            cleared_by: c.cx.actor.id,
        };
        let updated = apply_clear(&active_record, args.tripped_at, clear, c.cx.at).map_err(
            |word| {
                let why = if word == INCIDENT_STALE {
                    "observed incident or clear stamp is stale, equal, or does not match the active trip"
                } else {
                    "the target is not drained: there is nothing to clear"
                };
                refuse(word, why)
            },
        )?;

        let mut batch = Batch::new();
        let inc_key = row_key(args.target.id);
        batch = expect_as_read(c, batch, inc_key.clone());

        let anchor = match args.target.kind {
            TargetKind::Machine => {
                let offer_key = RowKey::by_id(kinds::OFFER, args.target.id);
                batch = expect_as_read(c, batch, offer_key.clone());
                if let Some(offer) = c.offer(args.target.id) {
                    if scope_drain_active(c, args.target.id, &offer)
                        .is_some_and(|since| since <= active_record.tripped_at)
                    {
                        let drain_batch = super::super::super::body::orders::clear_drain_at(
                            c,
                            args.target.id,
                            stamp,
                        )?;
                        batch = expect_as_read(
                            c,
                            batch,
                            RowKey::by_id(kinds::DRAIN_CLEAR, args.target.id),
                        );
                        batch = batch.and(drain_batch);
                    }
                    offer_key
                } else {
                    inc_key.clone()
                }
            }
            TargetKind::Box => {
                let box_key = RowKey::by_id(kinds::BOX, args.target.id);
                let box_row = box_in_scope(c, args.target.id);
                if let Some((machine, offer)) = offer_for_box(c, args.target.id, box_row.as_ref())
                    && scope_drain_active(c, machine, &offer)
                        .is_some_and(|since| since <= active_record.tripped_at)
                {
                    let offer_key = RowKey::by_id(kinds::OFFER, machine);
                    if c.view
                        .get(&offer_key)
                        .is_some_and(|r| c.own || r.place.is_inside(&c.cx.place))
                    {
                        batch = expect_as_read(c, batch, offer_key);
                        batch =
                            expect_as_read(c, batch, RowKey::by_id(kinds::DRAIN_CLEAR, machine));
                        let drain_batch =
                            super::super::super::body::orders::clear_drain_at(c, machine, stamp)?;
                        batch = batch.and(drain_batch);
                    }
                }
                if c.view.get(&box_key).is_some() {
                    box_key
                } else {
                    inc_key.clone()
                }
            }
        };

        let draft: Draft = c.draft_beside(&anchor, inc_key, &updated)?;
        batch = batch.put(draft);
        Ok(Answer {
            batch,
            ..answer(&ClearIncidentOutcome {
                target: args.target,
                incident: args.incident,
                cleared_at: stamp,
                clear_act: c.cx.act,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::incident::*;
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;
    use proptest::prelude::*;

    fn test_id(tag: &[u8]) -> Id {
        Id::of(Purpose::new("gpu.test_switch"), &[tag])
    }

    fn req(machine: Id, revision: Id, mode: SwitchMode) -> SwitchRequestRow {
        SwitchRequestRow {
            machine,
            revision,
            expected_revision: None,
            mode,
            reason: Some("op reason".into()),
            requested_by: test_id(b"person"),
            requested_at: Moment(10),
            base_setting_act: None,
        }
    }

    fn ack(machine: Id, request: Id, mode: SwitchMode, setting_act: Id) -> SwitchAckRow {
        SwitchAckRow {
            machine,
            request,
            mode,
            setting_act,
            acked_at: Moment(20),
            drain_ack_version_at_ack: Some(test_id(b"drain-ack-v1")),
        }
    }

    proptest! {
        #[test]
        fn prop_incident_stale_or_equal_stamp_never_clears(
            t1 in 1u64..100_000,
            stamp in 0u64..200_000,
            now in 0u64..200_000,
            wrong_id in any::<bool>(),
            wrong_trip_at in any::<bool>(),
            is_box in any::<bool>(),
        ) {
            let target = if is_box {
                IncidentTarget::leased(test_id(b"box-1"))
            } else {
                IncidentTarget::machine(test_id(b"machine-1"))
            };
            let cause = words::MACHINE_DRAINING;
            let id1 = incident_id(target, Moment(t1), &cause, b"trip1");
            let rec = IncidentRecord {
                target,
                incident: id1,
                tripped_at: Moment(t1),
                cause,
                reason: None,
                attempts: vec![],
                cleared: None,
            };
            prop_assert!(is_active(&rec));
            let expected_id = if wrong_id { test_id(b"other") } else { id1 };
            let observed_at = if wrong_trip_at { Moment(t1.saturating_sub(1)) } else { Moment(t1) };
            let res = validate_clear(&rec, expected_id, observed_at, Moment(stamp), Moment(now));
            let should_pass = !wrong_id && !wrong_trip_at && stamp > t1 && stamp <= now;
            if should_pass {
                prop_assert_eq!(res, Ok(()));
                let clear = IncidentClear {
                    incident: id1,
                    cleared_at: Moment(stamp),
                    clear_act: test_id(b"clear1"),
                    cleared_by: test_id(b"owner"),
                };
                let cleared = apply_clear(&rec, Moment(t1), clear, Moment(now)).unwrap();
                prop_assert!(!is_active(&cleared));
                // Any subsequent newer trip is immediately active and cannot be absolved by the old clear
                // nor by any stamp <= max(t2, stamp).
                let t2 = t1.saturating_add(1);
                let id2 = incident_id(target, Moment(t2), &words::MACHINE_DRAINING, b"trip2");
                let newer = record_trip(Some(&cleared), IncidentRecord {
                    target,
                    incident: id2,
                    tripped_at: Moment(t2),
                    cause: words::MACHINE_DRAINING,
                    reason: None,
                    attempts: vec![],
                    cleared: None,
                });
                prop_assert!(is_active(&newer));
                prop_assert_eq!(
                    validate_clear(&newer, id1, Moment(t1), Moment(now.max(stamp).max(t2).saturating_add(1)), Moment(now.max(stamp).max(t2).saturating_add(1))),
                    Err(INCIDENT_STALE)
                );
                let ceiling = stamp.max(t2);
                prop_assert_eq!(
                    validate_clear(&newer, id2, Moment(t2), Moment(ceiling), Moment(ceiling.saturating_add(10))),
                    Err(INCIDENT_STALE)
                );
            } else {
                prop_assert_eq!(res, Err(INCIDENT_STALE));
            }
        }

        #[test]
        fn prop_fence_law_blocks_unacked_on_pending_pause_machine_alone_and_incident(
            mode_on in any::<bool>(),
            has_req in any::<bool>(),
            has_matching_ack in any::<bool>(),
            is_live in any::<bool>(),
            machine_signed_alone in any::<bool>(),
            incident_active in any::<bool>(),
            box_incident_active in any::<bool>(),
        ) {
            let m = test_id(b"m1");
            let r_id = test_id(b"req1");
            let s_act = test_id(b"set1");
            let rogue_act = test_id(b"rogue");
            let mode = if mode_on { SwitchMode::On } else { SwitchMode::Paused };
            let req_row = has_req.then(|| SwitchRequestRow {
                base_setting_act: Some(s_act),
                ..req(m, r_id, mode)
            });
            let ack_row = (has_req && has_matching_ack).then(|| ack(m, r_id, mode, s_act));
            let live_act = if machine_signed_alone {
                Some((rogue_act, Holder::machine(m)))
            } else if has_req && has_matching_ack {
                Some((s_act, Holder::machine(m)))
            } else {
                Some((s_act, Holder::person(test_id(b"owner"))))
            };
            let blockers = evaluate_fence(&FenceInput {
                machine: m,
                request: req_row.as_ref(),
                request_ok: true,
                ack: ack_row.as_ref(),
                ack_ok: true,
                offer_execution: "on",
                observed_drain_ack: ack_row.as_ref().map(|a| a.setting_act),
                drain_ack_version: Some(test_id(b"drain-ack-v1")),
                live_setting_value: Some("on"),
                live_setting_act: live_act,
                is_live,
                machine_incident_active: incident_active,
                machine_incident_ok: true,
                box_incident_active,
                box_incident_ok: true,
            });
            if incident_active || box_incident_active {
                prop_assert!(blockers.iter().any(|b| b.word == words::MACHINE_DRAINING));
            }
            if has_req && !mode_on && !has_matching_ack {
                prop_assert!(blockers.iter().any(|b| b.word == words::EXECUTION_OFF));
            }
            if has_req && mode_on && !has_matching_ack {
                prop_assert!(blockers.iter().any(|b| b.word == words::EXECUTION_OFF));
            }
            if machine_signed_alone {
                prop_assert!(blockers.iter().any(|b| b.word == words::EXECUTION_OFF));
            }
        }
    }

    #[test]
    fn acknowledged_pause_stays_fenced_while_drain_ack_version_is_stale() {
        let m = test_id(b"m-stale-pause");
        let r_id = test_id(b"req-pause");
        let rev_on = test_id(b"rev-on");
        let rev_pause = test_id(b"rev-pause");
        let v1 = test_id(b"drain-v1");
        let v2 = test_id(b"drain-v2");
        let owner_on = test_id(b"owner-direct-on");
        let req_row = req(m, r_id, SwitchMode::Paused);
        let ack_row = SwitchAckRow {
            machine: m,
            request: r_id,
            mode: SwitchMode::Paused,
            setting_act: rev_pause,
            acked_at: Moment(20),
            drain_ack_version_at_ack: Some(v1),
        };
        // Pre-pause offer still reads `on` and `DRAIN_ACK` still holds `rev_on` at `v1`: MUST stay fenced!
        let stale_blocked = evaluate_fence(&FenceInput {
            machine: m,
            request: Some(&req_row),
            request_ok: true,
            ack: Some(&ack_row),
            ack_ok: true,
            offer_execution: "on",
            observed_drain_ack: Some(rev_on),
            drain_ack_version: Some(v1),
            live_setting_value: None,
            live_setting_act: None,
            is_live: false,
            machine_incident_active: false,
            machine_incident_ok: true,
            box_incident_active: false,
            box_incident_ok: true,
        });
        assert!(stale_blocked.iter().any(|b| b.word == words::EXECUTION_OFF));

        // After a newer serving pass advances `DRAIN_ACK` to `v2` with a direct Owner `on` act, Owner wins!
        let direct_override = evaluate_fence(&FenceInput {
            machine: m,
            request: Some(&req_row),
            request_ok: true,
            ack: Some(&ack_row),
            ack_ok: true,
            offer_execution: "on",
            observed_drain_ack: Some(owner_on),
            drain_ack_version: Some(v2),
            live_setting_value: None,
            live_setting_act: None,
            is_live: false,
            machine_incident_active: false,
            machine_incident_ok: true,
            box_incident_active: false,
            box_incident_ok: true,
        });
        assert!(direct_override.is_empty(), "{direct_override:?}");
    }

    #[test]
    fn record_trip_preserves_prior_clear_on_duplicate_incident_id() {
        let target = IncidentTarget::machine(test_id(b"m-dup"));
        let cause = words::MACHINE_DRAINING;
        let id1 = incident_id(target, Moment(100), &cause, b"trip1");
        let rec = IncidentRecord {
            target,
            incident: id1,
            tripped_at: Moment(100),
            cause,
            reason: None,
            attempts: vec![],
            cleared: None,
        };
        let cleared = apply_clear(
            &rec,
            Moment(100),
            IncidentClear {
                incident: id1,
                cleared_at: Moment(200),
                clear_act: test_id(b"clr1"),
                cleared_by: test_id(b"owner"),
            },
            Moment(250),
        )
        .unwrap();
        assert!(!is_active(&cleared));
        let replayed = record_trip(Some(&cleared), rec);
        assert!(!is_active(&replayed));
        assert_eq!(replayed.cleared, cleared.cleared);
    }
}
