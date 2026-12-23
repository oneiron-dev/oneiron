//! Scoped order status, report paging, home-verified durable intake, keyed acknowledgement,
//! and Owner-authorised single handover for bound GPU job reports.

use super::orders::{self, Binding};
use super::results;
use super::serving::{self, MeterSuspension};
use super::{Call, answer, encode, part, refuse};
use crate::fleet::card;
use crate::fleet::disk::Book;
use crate::fleet::window::{self, Terms};
use crate::forms::{
    AttemptPhase, AttemptRow, Blocker, CancelRow, OrderRef, OrderRow, OrderState, OrderStateRow,
    OrderStatusSeen, PlacementRow, Report, ReportAck, ReportHandover, ReportIntake, ReportItem,
    ReportPageAsk, ReportPageSeen, ReportState, ResultRecord, ScopeLaunch, StatusPhase, Wait,
    WorkloadRow,
};
use crate::{keys, kinds, ports, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::gate_facts::{
    self, HoldsPowerAnswer, HoldsPowerRequest, MeterBookingAnswer, MeterBookingRequest,
    MeterShortageAnswer, MeterShortageRequest, OpeningIntakeAnswer, OpeningIntakeRequest,
};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, RowKey};
use core_pack_api::{Answer, PortAnswer, PortCall, RequestFrame};
use serde::{Deserialize, Serialize};

const PURPOSE_TALK_CONVERSATION: Purpose = Purpose::new("talk.conversation");
const TALK_TURN_POST: Name = Name::new("talk.turn.post");
const LINUX_SCOPE_LAUNCH_OP: Name = Name::new("linux-scope.host.launch");
const LINUX_SCOPE_HOST: &str = "linux-scope.host";
const LINUX_SCOPE_LAUNCH_PATH: &str = "/scope/launch";

const MAX_PAGE_LIMIT: u32 = 64;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct HandoverRecord {
    pub(super) from: Id,
    pub(super) to: Id,
    pub(super) revision: Id,
    pub(super) act: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct IntakeRecord {
    pub(super) act: Id,
    pub(super) lead: Id,
    pub(super) opening: Id,
    pub(super) receipt: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct AckRecord {
    pub(super) act: Id,
    pub(super) lead: Id,
    pub(super) at: Moment,
}

/// Strictly typed report progress stage: `Acked` cannot be represented without durable `Intake`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub(super) enum ProgressStage {
    #[default]
    Unread,
    Received(IntakeRecord),
    Acked {
        intake: IntakeRecord,
        ack: AckRecord,
    },
}

/// Internal per-report progress row stored at `gpu.report_progress` under `<order>/<report>`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub(super) struct ReportProgress {
    pub(super) successor: Option<HandoverRecord>,
    pub(super) stage: ProgressStage,
}

impl ReportProgress {
    pub(super) fn intake(&self) -> Option<&IntakeRecord> {
        match &self.stage {
            ProgressStage::Unread => None,
            ProgressStage::Received(intake) | ProgressStage::Acked { intake, .. } => Some(intake),
        }
    }

    pub(super) fn is_acked(&self) -> bool {
        matches!(self.stage, ProgressStage::Acked { .. })
    }

    pub(super) fn effective_lead(&self, original_lead: Id) -> Id {
        self.successor
            .as_ref()
            .map_or(original_lead, |handover| handover.to)
    }

    pub(super) fn state(&self, report: Id, unread_flag: bool) -> ReportState {
        if self.is_acked() || !unread_flag {
            ReportState::Acked(report)
        } else if self.intake().is_some() {
            ReportState::Received(report)
        } else {
            ReportState::Unread(report)
        }
    }
}

pub(super) fn report_progress_key(order: Id, report: Id) -> RowKey {
    part(kinds::REPORT_PROGRESS, order, &report.to_stored())
}

fn exact_input<T: serde::de::DeserializeOwned>(call: &Call) -> Result<T, Refusal> {
    match postcard::take_from_bytes(&call.input.args) {
        Ok((value, [])) => Ok(value),
        _ => Err(refuse(
            words::INPUT_UNREADABLE,
            "the arguments do not read as the verb's form",
        )),
    }
}

#[derive(Serialize)]
struct WireRoomStandingAsk {
    room: Id,
    person: Id,
}

#[derive(Clone, Copy, Deserialize)]
enum WireCarryStanding {
    NotSet,
    Invalid,
    Good { act: Id, room: Id, lead: Id },
}

#[derive(Clone, Copy, Deserialize)]
struct WireRoomStandingAnswer {
    in_room: bool,
    carry: WireCarryStanding,
}

enum RoomStandingOutcome {
    Answered(WireRoomStandingAnswer),
    NoTalkInVault,
    Refused,
}

fn no_talk_in_vault(refusal: &Refusal) -> bool {
    refusal.word.as_str() == "pack.route_halted"
        && refusal
            .why
            .starts_with("the pack talk is not installed in this vault")
}

fn query_room_standing(call: &Call, room: Id, person: Id) -> RoomStandingOutcome {
    let Some(filler) = call.filler(&keys::ROOM_FILLED_BY) else {
        return RoomStandingOutcome::Refused;
    };
    let port_call =
        PortCall::new(ports::TALK_ROOM, ports::TALK_ROOM_STANDING).filled_by(filler.clone());
    let req = encode(&WireRoomStandingAsk { room, person });
    match call.core.call_port(&port_call, &req, None) {
        PortAnswer::Answered(bytes) => {
            match postcard::take_from_bytes::<WireRoomStandingAnswer>(&bytes) {
                Ok((ans, [])) => RoomStandingOutcome::Answered(ans),
                _ => RoomStandingOutcome::Refused,
            }
        }
        PortAnswer::Refused(refusal) if filler.as_str() == "talk" && no_talk_in_vault(&refusal) => {
            RoomStandingOutcome::NoTalkInVault
        }
        _ => RoomStandingOutcome::Refused,
    }
}

pub(crate) fn has_explicit_machine_list(call: &Call) -> bool {
    if call.cx.actor != call.cx.for_whom {
        return false;
    }
    results::call_fact::<_, HoldsPowerAnswer>(
        call,
        gate_facts::HOLDS_POWER,
        &HoldsPowerRequest {
            holder: call.cx.actor,
            power: verbs::MACHINE_LIST,
        },
    )
    .is_ok_and(|ans| ans.holds)
}

/// Whether `person` is in `room` now, whoever asks.
pub(super) fn in_room(call: &Call, room: Id, person: Id) -> bool {
    matches!(
        query_room_standing(call, room, person),
        RoomStandingOutcome::Answered(ans) if ans.in_room
    )
}

/// Checks whether `person` holds live consumption reach under verified Owner-signed `talk.carry`
/// and active enrollment in `room` at `call.cx.place`.
fn has_live_carry_reach(call: &Call, room: Id, person: Id) -> bool {
    matches!(
        query_room_standing(call, room, person),
        RoomStandingOutcome::Answered(WireRoomStandingAnswer {
            in_room: true,
            carry: WireCarryStanding::Good {
                room: carry_room,
                lead: carry_lead,
                ..
            },
        }) if carry_room == room && carry_lead == person
    )
}

/// Returns the current consuming lead for `order`, respecting any recorded `ReportProgress` handover.
pub(super) fn effective_lead_for_order(call: &Call, order: Id, bound: &Binding) -> (Id, bool) {
    let Some(record) = call.row::<ResultRecord>(&results::result_key(order)) else {
        return (bound.ticket.target.lead, false);
    };
    let Some(progress) = call.row::<ReportProgress>(&report_progress_key(order, record.report))
    else {
        return (bound.ticket.target.lead, false);
    };
    match &progress.successor {
        Some(h) => (h.to, true),
        None => (bound.ticket.target.lead, false),
    }
}

/// Checks whether legacy bound reads (`order.read`, `order.list`, `output.read`, `result.read`)
/// should admit `caller` for a bound order, respecting handover and configured `talk.carry`.
pub(super) fn legacy_bound_lead_allowed(
    call: &Call,
    order: Id,
    bound: &Binding,
    caller: Id,
    allow_successor: bool,
) -> bool {
    if bound.ticket.target.place != call.cx.place {
        return false;
    }
    let (current_lead, handed_over) = effective_lead_for_order(call, order, bound);
    if handed_over && (!allow_successor || caller != current_lead) {
        return false;
    }
    if caller != current_lead {
        return false;
    }
    match query_room_standing(call, bound.ticket.target.room, caller) {
        RoomStandingOutcome::NoTalkInVault => !handed_over,
        RoomStandingOutcome::Refused => false,
        RoomStandingOutcome::Answered(standing) => match standing.carry {
            WireCarryStanding::NotSet => !handed_over,
            WireCarryStanding::Invalid => false,
            WireCarryStanding::Good { room, lead, .. } => {
                standing.in_room && room == bound.ticket.target.room && lead == caller
            }
        },
    }
}

fn find_report_at_place(call: &Call, report: Id) -> Option<(ResultRecord, Moment, Binding)> {
    for (_, row) in call.view.scan(&kinds::RESULT, &[]) {
        if row.place != call.cx.place {
            continue;
        }
        let Ok(record) = row.read_in_form::<ResultRecord>() else {
            continue;
        };
        if record.report != report {
            continue;
        }
        let Some(bound) = orders::order_binding(call, record.order) else {
            return None;
        };
        if !bound.placed
            || bound.ticket.target.place != call.cx.place
            || orders::ticket_order(&bound.ticket) != record.order
        {
            return None;
        }
        return Some((record, row.stamp.when, bound));
    }
    None
}

fn direct_owner(call: &Call) -> Result<bool, Refusal> {
    let owners = call.core.owners()?;
    Ok(!call.core.called_by_a_body()
        && call.cx.actor == call.cx.for_whom
        && call.cx.actor_is_owner(&owners))
}

fn report_state_of(
    call: &Call,
    order: Id,
    result: Option<&ResultRecord>,
) -> (ReportState, Option<ReportProgress>) {
    let Some(rec) = result else {
        return (ReportState::None, None);
    };
    let progress = call.row::<ReportProgress>(&report_progress_key(order, rec.report));
    let unread = call
        .row::<bool>(&results::unread_key(order))
        .unwrap_or(true);
    let state = match &progress {
        Some(p) => p.state(rec.report, unread),
        None => {
            if unread {
                ReportState::Unread(rec.report)
            } else {
                ReportState::Acked(rec.report)
            }
        }
    };
    (state, progress)
}

fn meter_booking_for_placement(call: &Call, key: Id) -> Option<(Id, u64)> {
    results::call_fact::<_, MeterBookingAnswer>(
        call,
        gate_facts::METER_BOOKING,
        &MeterBookingRequest { effect: key },
    )
    .ok()
    .and_then(|ans| ans.held.map(|b| (b.hold, b.booked_seconds)))
}

fn meter_booking_for_order(
    call: &Call,
    placements: &[(u16, PlacementRow)],
) -> (Option<Id>, Option<u64>) {
    for (_, placement) in placements.iter().rev() {
        if let Some((hold, booked_seconds)) = meter_booking_for_placement(call, placement.key) {
            return (Some(hold), Some(booked_seconds));
        }
    }
    (None, None)
}

fn active_placement_for<'a>(
    state: &OrderState,
    placements: &'a [(u16, PlacementRow)],
) -> Option<&'a (u16, PlacementRow)> {
    match state {
        OrderState::Placed { n } => placements.iter().find(|(m, _)| *m == *n),
        OrderState::Open { .. } => placements.last(),
        _ => None,
    }
}

fn should_probe_meter_shortage(
    suspension_present: bool,
    active_has_booking: bool,
    cancelled: bool,
    active_has_attempt: bool,
) -> bool {
    !suspension_present && !active_has_booking && !cancelled && !active_has_attempt
}

fn order_observed_moment(
    call: &Call,
    order: Id,
    placements: &[(u16, PlacementRow)],
    matched_machine: Option<Id>,
    report_id: Option<Id>,
) -> Moment {
    let mut observed = Moment(0);
    let mut bump = |key: &RowKey| {
        if let Some(row) = call.view.get(key)
            && (call.own || row.place.is_inside(&call.cx.place))
        {
            observed = observed.max(row.stamp.when);
        }
    };
    bump(&RowKey::by_id(kinds::ORDER, order));
    bump(&part(kinds::ORDER_STATE, order, &[]));
    bump(&part(kinds::OPEN, order, &[]));
    bump(&part(kinds::STEER, order, &[]));
    bump(&part(kinds::CANCEL, order, &[]));
    bump(&card::standing_key(order));
    bump(&orders::binding_key(order));
    bump(&results::result_key(order));
    bump(&results::report_key(order));
    bump(&results::unread_key(order));
    if let Some(report) = report_id {
        bump(&report_progress_key(order, report));
    }
    for (n, _) in placements {
        bump(&serving::meter_suspension_key(order, *n));
    }
    for table in [&kinds::PLACEMENT, &kinds::ATTEMPT, &kinds::COST] {
        let prefix = part(table.clone(), order, &[]).key;
        for (_, row) in call.view.scan(table, &prefix) {
            if call.own || row.place.is_inside(&call.cx.place) {
                observed = observed.max(row.stamp.when);
            }
        }
    }
    if let Some(machine) = matched_machine
        && let Some(row) = call.view.get(&RowKey::by_id(kinds::OFFER, machine))
    {
        observed = observed.max(row.stamp.when);
    }
    observed
}

#[allow(clippy::too_many_arguments)]
fn project_status_fields(
    order_row: &OrderRow,
    state_row: &OrderStateRow,
    placements: &[(u16, PlacementRow)],
    attempts: &[(u16, AttemptRow)],
    suspension: Option<MeterSuspension>,
    cancel_row: Option<&CancelRow>,
    offer_stale: bool,
    ticket_deadline: Moment,
    now: Moment,
) -> (
    StatusPhase,
    Option<Id>,
    Option<AttemptRow>,
    Option<Blocker>,
    Option<Name>,
    Option<u64>,
) {
    let find_placement = |n: u16| placements.iter().find(|(m, _)| *m == n).map(|(_, p)| p);
    let find_attempt = |n: u16| attempts.iter().find(|(m, _)| *m == n).map(|(_, a)| a);

    let (active_n, current_placement) = match &state_row.state {
        OrderState::Placed { n } => (Some(*n), find_placement(*n)),
        _ => match placements.last() {
            Some((n, p)) => (Some(*n), Some(p)),
            None => (None, None),
        },
    };
    let machine = current_placement.map(|p| p.machine);
    let latest = active_n.and_then(find_attempt).cloned();

    let susp_blocker = match (suspension, machine) {
        (Some(MeterSuspension::NoRoom { machine: m }), Some(pm)) if m == pm => Some(Blocker {
            word: words::CAP_FULL,
            machine: Some(m),
            key: None,
            clears_at: None,
        }),
        (Some(MeterSuspension::Unavailable { machine: m }), Some(pm)) if m == pm => Some(Blocker {
            word: words::MACHINE_NOT_READY,
            machine: Some(m),
            key: None,
            clears_at: None,
        }),
        _ => None,
    };

    let (phase, blocker) = match &state_row.state {
        OrderState::Open { blocked, .. } => {
            if latest
                .as_ref()
                .is_some_and(|a| a.phase == AttemptPhase::Unconfirmed)
            {
                (StatusPhase::Unconfirmed, blocked.first().cloned())
            } else if latest.is_none()
                && current_placement.is_some()
                && let Some(b) = susp_blocker
            {
                (StatusPhase::PlacedNoAttempt, Some(b))
            } else {
                (StatusPhase::Waiting, blocked.first().cloned())
            }
        }
        OrderState::Placed { .. } => match &latest {
            Some(att) => (phase_of_attempt(att.phase), None),
            None => (StatusPhase::PlacedNoAttempt, susp_blocker),
        },
        OrderState::Done | OrderState::GivenUp { .. } | OrderState::Cancelled => {
            (StatusPhase::Ended, None)
        }
    };

    let reason = if let Some(b) = &blocker {
        Some(b.word.clone())
    } else if phase == StatusPhase::Unconfirmed {
        Some(words::ATTEMPT_UNCONFIRMED)
    } else if let OrderState::GivenUp { why } = &state_row.state {
        Some(why.clone())
    } else if let Some(end) = latest.as_ref().and_then(|a| a.end.as_ref()) {
        Some(end.cause.clone())
    } else if let Some(cancel) = cancel_row {
        Some(cancel.why.clone())
    } else if phase != StatusPhase::Ended && offer_stale {
        Some(words::MACHINE_NOT_READY)
    } else {
        None
    };

    let remaining_ms = if phase == StatusPhase::Ended {
        Some(0)
    } else {
        let mut earliest = ticket_deadline;
        if let Wait::Until(until) = order_row.wait
            && attempts.is_empty()
        {
            earliest = earliest.min(until);
        }
        if let Some(cutoff_at) = latest
            .as_ref()
            .filter(|a| a.end.is_none())
            .and_then(|a| a.cutoff_at)
        {
            earliest = earliest.min(cutoff_at);
        }
        Some(earliest.0.saturating_sub(now.0))
    };

    (phase, machine, latest, blocker, reason, remaining_ms)
}

fn phase_of_attempt(phase: AttemptPhase) -> StatusPhase {
    match phase {
        AttemptPhase::Asked => StatusPhase::Asked,
        AttemptPhase::Running => StatusPhase::Running,
        AttemptPhase::Stopping => StatusPhase::Stopping,
        AttemptPhase::Unconfirmed => StatusPhase::Unconfirmed,
        AttemptPhase::Ended => StatusPhase::Ended,
    }
}

/// `gpu.order.status` (`OrderRef -> OrderStatusSeen`).
pub(super) fn order_status(call: &Call) -> Result<Answer, Refusal> {
    let OrderRef { order: id } = exact_input(call)?;
    let no_order = || {
        refuse(
            words::REPORT_DENIED,
            "no accessible bound order of this id stands here",
        )
    };
    let order_row = orders::order(call, id).map_err(|_| no_order())?;
    let bound = orders::order_binding(call, id).ok_or_else(no_order)?;
    if !bound.placed
        || bound.ticket.target.place != call.cx.place
        || orders::ticket_order(&bound.ticket) != id
    {
        return Err(no_order());
    }
    let is_owner = direct_owner(call)?;
    if !is_owner {
        let caller = orders::person(call).map_err(|_| no_order())?;
        let (current_lead, _) = effective_lead_for_order(call, id, &bound);
        if caller != current_lead || !has_live_carry_reach(call, bound.ticket.target.room, caller) {
            return Err(no_order());
        }
    }
    let state_row = orders::visible_state(call, id).ok_or_else(no_order)?;
    let terms = Terms::of(call, id);
    let placements = call.placements(id);
    let attempts = call.attempts(id);
    let cancel_row = call.row::<CancelRow>(&part(kinds::CANCEL, id, &[]));
    let (reservation, maximum) = meter_booking_for_order(call, &placements);
    let active_placement = active_placement_for(&state_row.state, &placements);
    let active_has_attempt =
        active_placement.is_some_and(|(n, _)| attempts.iter().any(|(m, _)| m == n));
    let mut suspension = match active_placement {
        Some((n, _)) if !active_has_attempt => {
            call.row::<MeterSuspension>(&serving::meter_suspension_key(id, *n))
        }
        _ => None,
    };
    let active_has_booking = active_placement
        .filter(|_| suspension.is_none() && cancel_row.is_none() && !active_has_attempt)
        .is_some_and(|(_, placement)| meter_booking_for_placement(call, placement.key).is_some());
    if should_probe_meter_shortage(
        suspension.is_some(),
        active_has_booking,
        cancel_row.is_some(),
        active_has_attempt,
    ) && let Some((_, placement)) = active_placement
    {
        let launch_body = call
            .row::<WorkloadRow>(&RowKey::by_id(kinds::WORKLOAD, order_row.workload))
            .map(|pinned| {
                encode(&ScopeLaunch {
                    key: placement.key,
                    scope_form: pinned.pin.scope_form.clone(),
                    spec: pinned.pin.spec.clone(),
                    args: pinned.pin.args.clone(),
                    request: order_row.request.clone(),
                    devices: placement.devices.clone(),
                    cutoff_at: window::cutoff_at(terms.as_ref(), &order_row, call.cx.at),
                    require: Book::read(call).launch_bounds(&pinned.pin, placement.key),
                    network: pinned.pin.network.clone(),
                    outputs: pinned.pin.outputs.clone(),
                })
            })
            .unwrap_or_default();
        let ticket_key = orders::ticket_key_at(bound.ticket.target.place, bound.ticket.ticket);
        let frame = RequestFrame {
            host: LINUX_SCOPE_HOST.into(),
            method: "POST".into(),
            path: LINUX_SCOPE_LAUNCH_PATH.into(),
            body: launch_body,
            ..RequestFrame::default()
        };
        if results::call_fact::<_, MeterShortageAnswer>(
            call,
            gate_facts::METER_SHORTAGE,
            &MeterShortageRequest {
                effect: placement.key,
                ticket_key,
                operation: LINUX_SCOPE_LAUNCH_OP,
                frame,
            },
        )
        .is_ok_and(|ans| ans.short)
        {
            suspension = Some(MeterSuspension::NoRoom {
                machine: placement.machine,
            });
        }
    }

    let matched_machine = match state_row.state {
        OrderState::Placed { n } => placements
            .iter()
            .find(|(m, _)| *m == n)
            .map(|(_, p)| p.machine),
        _ => placements.last().map(|(_, p)| p.machine),
    };
    let offer_check_machine = matched_machine.or_else(|| match &state_row.state {
        OrderState::Open { blocked, .. } => blocked.first().and_then(|b| b.machine),
        _ => None,
    });
    let offer_stale = match matched_machine {
        Some(m) => call.offer(m).is_none_or(|offer| {
            crate::fit::window_passed(offer.seen_at, call.cx.at, call.window_ms())
        }),
        None => {
            !order_row.limits.machines.is_empty()
                && order_row.limits.machines.iter().all(|m| {
                    call.offer(*m).is_some_and(|offer| {
                        crate::fit::window_passed(offer.seen_at, call.cx.at, call.window_ms())
                    })
                })
        }
    };

    let (phase, machine, latest, blocker, reason, remaining_ms) = project_status_fields(
        &order_row,
        &state_row,
        &placements,
        &attempts,
        suspension,
        cancel_row.as_ref(),
        offer_stale,
        terms
            .and_then(|terms| terms.end())
            .unwrap_or(bound.ticket.deadline),
        call.cx.at,
    );

    // A job on a card of the pool has no attempt: its booking says how it stands.
    let (phase, blocker, reason, remaining_ms) = match card::told(call, id)? {
        Some((phase, left_ms)) => {
            let why = cancel_row.as_ref().map(|cancel| cancel.why.clone());
            (phase, None, why, Some(left_ms))
        }
        None => (phase, blocker, reason, remaining_ms),
    };

    let result_record = call.row::<ResultRecord>(&results::result_key(id));
    let report_row = if result_record.is_some() {
        call.row::<Report>(&results::report_key(id))
    } else {
        None
    };
    let (report, _) = report_state_of(call, id, result_record.as_ref());
    let observed = order_observed_moment(
        call,
        id,
        &placements,
        offer_check_machine,
        result_record.as_ref().map(|r| r.report),
    );

    Ok(answer(&OrderStatusSeen {
        order: id,
        phase,
        machine,
        observed,
        latest,
        blocker,
        reason,
        remaining_ms,
        reservation,
        maximum,
        result: result_record.map(|r| r.handle),
        delivery: report_row.map(|r| r.status),
        report,
    }))
}

pub(super) fn verb(call: &Call, name: &Name) -> Result<Answer, Refusal> {
    match name {
        n if n == &verbs::REPORT_PAGE => report_page(call),
        n if n == &verbs::REPORT_INTAKE => report_intake(call),
        n if n == &verbs::REPORT_ACK => report_ack(call),
        n if n == &verbs::REPORT_HANDOVER => report_handover(call),
        _ => Err(refuse(words::NO_SUCH_ENTRY, "no such GPU report verb")),
    }
}

fn paginate_items(
    mut visible: Vec<ReportItem>,
    after: Option<(Moment, Id)>,
    limit: u32,
) -> Result<ReportPageSeen, Refusal> {
    if limit == 0 || limit > MAX_PAGE_LIMIT {
        return Err(refuse(
            words::INPUT_UNREADABLE,
            "report page limit must be between 1 and 64",
        ));
    }
    visible.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.report.cmp(&a.report)));
    let unread_total = visible
        .iter()
        .filter(|item| {
            matches!(
                item.state,
                ReportState::Unread(_) | ReportState::Received(_)
            )
        })
        .count() as u64;
    let slice: &[ReportItem] = match after {
        None => &visible,
        Some(cursor) => {
            let Some(pos) = visible
                .iter()
                .position(|item| (item.at, item.report) == cursor)
            else {
                return Err(refuse(
                    words::REPORT_DENIED,
                    "report page cursor is not accessible here",
                ));
            };
            &visible[pos + 1..]
        }
    };
    let take = limit as usize;
    let items: Vec<ReportItem> = slice.iter().take(take).cloned().collect();
    let next = if slice.len() > take {
        items.last().map(|item| (item.at, item.report))
    } else {
        None
    };
    Ok(ReportPageSeen {
        items,
        next,
        unread_total,
    })
}

/// `gpu.report.page` (`ReportPageAsk -> ReportPageSeen`).
fn report_page(call: &Call) -> Result<Answer, Refusal> {
    let ask: ReportPageAsk = exact_input(call)?;
    if ask.limit == 0 || ask.limit > MAX_PAGE_LIMIT {
        return Err(refuse(
            words::INPUT_UNREADABLE,
            "report page limit must be between 1 and 64",
        ));
    }
    let caller = orders::person(call).map_err(|_| {
        refuse(
            words::REPORT_DENIED,
            "only a proved consuming lead may page reports",
        )
    })?;
    let mut visible = Vec::new();
    for (_, row) in call.view.scan(&kinds::RESULT, &[]) {
        if row.place != call.cx.place {
            continue;
        }
        let Ok(record) = row.read_in_form::<ResultRecord>() else {
            continue;
        };
        let Some(bound) = orders::order_binding(call, record.order) else {
            continue;
        };
        if !bound.placed
            || bound.ticket.target.place != call.cx.place
            || orders::ticket_order(&bound.ticket) != record.order
        {
            continue;
        }
        let (state, progress) = report_state_of(call, record.order, Some(&record));
        let current_lead = progress.as_ref().map_or(bound.ticket.target.lead, |p| {
            p.effective_lead(bound.ticket.target.lead)
        });
        if caller != current_lead || !has_live_carry_reach(call, bound.ticket.target.room, caller) {
            continue;
        }
        visible.push(ReportItem {
            at: row.stamp.when,
            report: record.report,
            order: record.order,
            handle: record.handle,
            state,
        });
    }
    Ok(answer(&paginate_items(visible, ask.after, ask.limit)?))
}

/// `gpu.report.intake` (`ReportIntake -> Id`).
fn report_intake(call: &Call) -> Result<Answer, Refusal> {
    let req: ReportIntake = exact_input(call)?;
    results::require_issuer(call).map_err(|_| {
        refuse(
            words::REPORT_DENIED,
            "only the authenticated home opening host may record report intake",
        )
    })?;
    let (record, published_at, bound) =
        find_report_at_place(call, req.report).ok_or_else(|| {
            refuse(
                words::REPORT_DENIED,
                "no reachable report of this id stands here",
            )
        })?;
    let progress_key = report_progress_key(record.order, req.report);
    let progress = call.row::<ReportProgress>(&progress_key);
    let current_lead = progress.as_ref().map_or(bound.ticket.target.lead, |p| {
        p.effective_lead(bound.ticket.target.lead)
    });
    if req.lead != current_lead {
        return Err(refuse(
            words::REPORT_DENIED,
            "lead does not hold current consumption reach for this report",
        ));
    }
    let live_ok = has_live_carry_reach(call, bound.ticket.target.room, req.lead)
        && call
            .core
            .person_has_own_power(req.lead, &verbs::REPORT_PAGE)
        && call.core.person_has_own_power(req.lead, &verbs::REPORT_ACK);
    if !live_ok {
        return Err(refuse(
            words::REPORT_DENIED,
            "consuming lead lacks live reach or authority for this report",
        ));
    }
    if let Some(prior) = progress.as_ref().and_then(ReportProgress::intake) {
        return if prior.lead == req.lead
            && prior.opening == req.opening
            && prior.receipt == req.receipt
        {
            Ok(answer(&prior.act))
        } else {
            Err(refuse(
                words::REPORT_CONFLICT,
                "report intake already recorded with a different binding",
            ))
        };
    }
    let conversation = Id::of(
        PURPOSE_TALK_CONVERSATION,
        &[bound.ticket.target.room.to_stored().as_slice()],
    );
    let verified: OpeningIntakeAnswer = results::call_fact(
        call,
        gate_facts::OPENING_INTAKE,
        &OpeningIntakeRequest {
            conversation,
            turn: req.opening,
            author: req.lead,
            room_id: bound.ticket.target.room,
            verb: TALK_TURN_POST,
            receipt: req.receipt,
            published_at,
        },
    )
    .map_err(|_| {
        refuse(
            words::REPORT_DENIED,
            "unable to verify opening intake evidence",
        )
    })?;
    match verified {
        OpeningIntakeAnswer::Complete => {}
        OpeningIntakeAnswer::NotReady => {
            return Err(refuse(
                words::REPORT_NOT_READY,
                "opening turn has not durably completed intake",
            ));
        }
        OpeningIntakeAnswer::Denied => {
            return Err(refuse(
                words::REPORT_DENIED,
                "opening turn and receipt do not prove complete intake for this report",
            ));
        }
    }
    let mut next = progress.unwrap_or_default();
    next.stage = ProgressStage::Received(IntakeRecord {
        act: call.cx.act,
        lead: req.lead,
        opening: req.opening,
        receipt: req.receipt,
    });
    let batch = call.put_as_read(Batch::new(), call.draft(progress_key, &next)?);
    Ok(Answer {
        batch,
        ..answer(&call.cx.act)
    })
}

/// `gpu.report.ack` (`ReportAck -> Id`).
fn report_ack(call: &Call) -> Result<Answer, Refusal> {
    let req: ReportAck = exact_input(call)?;
    if call.core.called_by_a_body() {
        return Err(refuse(
            words::REPORT_DENIED,
            "report acknowledgement must be called directly by the consuming lead",
        ));
    }
    let caller = orders::person(call).map_err(|_| {
        refuse(
            words::REPORT_DENIED,
            "only the current proved consuming lead may acknowledge a report",
        )
    })?;
    let (record, _, bound) = find_report_at_place(call, req.report).ok_or_else(|| {
        refuse(
            words::REPORT_DENIED,
            "no reachable report of this id stands here",
        )
    })?;
    let progress_key = report_progress_key(record.order, req.report);
    let progress = call.row::<ReportProgress>(&progress_key);
    let current_lead = progress.as_ref().map_or(bound.ticket.target.lead, |p| {
        p.effective_lead(bound.ticket.target.lead)
    });
    if caller != current_lead || !has_live_carry_reach(call, bound.ticket.target.room, caller) {
        return Err(refuse(
            words::REPORT_DENIED,
            "caller does not hold live consumption reach for this report",
        ));
    }
    let Some(mut next) = progress else {
        return Err(refuse(
            words::REPORT_NOT_READY,
            "report has not completed durable intake yet",
        ));
    };
    let Some(intake) = next.intake().cloned() else {
        return Err(refuse(
            words::REPORT_NOT_READY,
            "report has not completed durable intake yet",
        ));
    };
    let expected_key = req.report.to_stored().to_vec();
    if req.intake != intake.act || req.key != expected_key || intake.lead != caller {
        return Err(refuse(
            words::REPORT_CONFLICT,
            "acknowledgement intake id or key conflicts with recorded intake",
        ));
    }
    let unread_key = results::unread_key(record.order);
    let currently_unread = call.row::<bool>(&unread_key).unwrap_or(true);
    if next.is_acked() && !currently_unread {
        return Ok(answer(&req.report));
    }
    next.stage = ProgressStage::Acked {
        intake,
        ack: AckRecord {
            act: call.cx.act,
            lead: caller,
            at: call.cx.at,
        },
    };
    let batch = call.put_as_read(Batch::new(), call.draft(progress_key, &next)?);
    let batch = call.put_as_read(batch, call.draft(unread_key, &false)?);
    Ok(Answer {
        batch,
        ..answer(&req.report)
    })
}

/// `gpu.report.handover` (`ReportHandover -> Id`).
fn report_handover(call: &Call) -> Result<Answer, Refusal> {
    let req: ReportHandover = exact_input(call)?;
    if !direct_owner(call)? {
        return Err(refuse(
            words::REPORT_DENIED,
            "only a direct vault Owner may hand over a report",
        ));
    }
    let (record, _, bound) = find_report_at_place(call, req.report)
        .ok_or_else(|| refuse(words::REPORT_DENIED, "no report of this id stands here"))?;
    let progress_key = report_progress_key(record.order, req.report);
    let progress = call.row::<ReportProgress>(&progress_key);
    let unread_key = results::unread_key(record.order);
    let currently_unread = call.row::<bool>(&unread_key).unwrap_or(true);

    if let Some(existing) = progress.as_ref().and_then(|p| p.successor.as_ref()) {
        if existing.from == req.from && existing.to == req.to && existing.revision == req.revision {
            return Ok(answer(&req.report));
        }
        return Err(refuse(
            words::REPORT_CONFLICT,
            "report has already been handed over",
        ));
    }
    if !currently_unread
        || progress
            .as_ref()
            .is_some_and(|p| p.intake().is_some() || p.is_acked())
    {
        return Err(refuse(
            words::REPORT_CONFLICT,
            "consumed or acknowledged report cannot be handed over",
        ));
    }
    let RoomStandingOutcome::Answered(standing) =
        query_room_standing(call, bound.ticket.target.room, req.to)
    else {
        return Err(refuse(
            words::REPORT_DENIED,
            "unable to verify carry revision or successor membership",
        ));
    };
    let carry_ok = matches!(
        standing.carry,
        WireCarryStanding::Good { act, room, lead }
            if act == req.revision && room == bound.ticket.target.room && lead == req.to
    );
    let to_powers_ok = call.core.person_has_own_power(req.to, &verbs::REPORT_PAGE)
        && call.core.person_has_own_power(req.to, &verbs::REPORT_ACK);
    if !carry_ok || !standing.in_room || !to_powers_ok {
        return Err(refuse(
            words::REPORT_DENIED,
            "successor lead lacks verified carry revision, room membership, or report powers",
        ));
    }
    if req.from != bound.ticket.target.lead || req.to == req.from {
        return Err(refuse(
            words::REPORT_CONFLICT,
            "handover source must match current unread lead and differ from successor",
        ));
    }
    let mut next = progress.unwrap_or_default();
    next.successor = Some(HandoverRecord {
        from: req.from,
        to: req.to,
        revision: req.revision,
        act: call.cx.act,
    });
    let batch = call.put_as_read(Batch::new(), call.draft(progress_key, &next)?);
    let batch = call.put_as_read(batch, call.draft(unread_key, &true)?);
    Ok(Answer {
        batch,
        ..answer(&req.report)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{Limits, NETWORK_NONE, OrderClass, Request, Wishes};
    use crate::purposes;
    use proptest::prelude::*;
    use std::collections::BTreeMap;

    #[test]
    fn no_talk_in_vault_never_accepts_not_available_here_or_other_halted_routes() {
        assert!(!no_talk_in_vault(&Refusal::new(
            Name::new("gate.not_available_here"),
            "no port talk.room is declared in the tables of this call",
        )));
        assert!(!no_talk_in_vault(&Refusal::new(
            Name::new("gate.not_available_here"),
            "the body of talk.room.standing is not on this machine",
        )));
        assert!(!no_talk_in_vault(&Refusal::new(
            Name::new("gate.not_available_here"),
            "the pack talk is not installed in this vault",
        )));
        assert!(!no_talk_in_vault(&Refusal::new(
            Name::new("pack.route_halted"),
            "the pack talk is Off: its routes are halted",
        )));
        assert!(!no_talk_in_vault(&Refusal::new(
            Name::new("pack.route_halted"),
            "the pack talk has another pin in force than the one this call was built from",
        )));
        assert!(!no_talk_in_vault(&Refusal::new(
            Name::new("pack.route_halted"),
            "the pack other is not installed in this vault",
        )));
        assert!(no_talk_in_vault(&Refusal::new(
            Name::new("pack.route_halted"),
            "the pack talk is not installed in this vault",
        )));
        assert!(no_talk_in_vault(&Refusal::new(
            Name::new("pack.route_halted"),
            "the pack talk is not installed in this vault: the tables of this call were built from no pin of it",
        )));
    }

    fn test_id(seed: u64) -> Id {
        Id::of(purposes::REPORT, &[&seed.to_be_bytes()])
    }

    fn sample_order(wait: Wait) -> OrderRow {
        OrderRow {
            workload: test_id(1),
            request: Request::default(),
            cutoff_ms: Some(5_000),
            limits: Limits::default(),
            wishes: Wishes::default(),
            class: OrderClass::Normal,
            wait,
            retry_on: Vec::new(),
            rent_from: None,
            after: None,
            output_to: None,
            network: NETWORK_NONE,
            placed_at: Moment(100),
        }
    }

    proptest! {
        #[test]
        fn pagination_orders_newest_first_with_id_tiebreak_and_denies_foreign_cursors(
            raw in prop::collection::vec((0u64..10, any::<u64>(), 0u8..3), 0..25),
            limit in 1u32..=16,
            foreign_ts in 0u64..20,
            foreign_seed in any::<u64>(),
        ) {
            let mut items = Vec::new();
            let mut seen_reports = std::collections::BTreeSet::new();
            for (at, seed, st) in raw {
                let report = test_id(seed);
                if !seen_reports.insert(report) {
                    continue;
                }
                let state = match st {
                    0 => ReportState::Unread(report),
                    1 => ReportState::Received(report),
                    _ => ReportState::Acked(report),
                };
                items.push(ReportItem {
                    at: Moment(at),
                    report,
                    order: test_id(seed ^ 0x55aa),
                    handle: test_id(seed ^ 0xaa55),
                    state,
                });
            }
            let expected_unread = items
                .iter()
                .filter(|i| matches!(i.state, ReportState::Unread(_) | ReportState::Received(_)))
                .count() as u64;
            let mut collected = Vec::new();
            let mut cursor = None;
            loop {
                let page = paginate_items(items.clone(), cursor, limit).unwrap();
                prop_assert_eq!(page.unread_total, expected_unread);
                prop_assert!(page.items.len() <= limit as usize);
                for win in page.items.windows(2) {
                    prop_assert!((win[0].at, win[0].report) > (win[1].at, win[1].report));
                }
                if let Some(prev) = cursor {
                    for it in &page.items {
                        prop_assert!((it.at, it.report) < prev);
                    }
                }
                collected.extend(page.items.clone());
                match page.next {
                    Some(next) => {
                        prop_assert_eq!(page.items.last().map(|i| (i.at, i.report)), Some(next));
                        cursor = Some(next);
                    }
                    None => break,
                }
            }
            let mut expected = items.clone();
            expected.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.report.cmp(&a.report)));
            prop_assert_eq!(collected, expected);

            let foreign = (Moment(foreign_ts), test_id(foreign_seed));
            if !items.iter().any(|i| (i.at, i.report) == foreign) {
                let err = paginate_items(items.clone(), Some(foreign), limit).unwrap_err();
                prop_assert_eq!(err.word, words::REPORT_DENIED);
            }
            let bad_zero = paginate_items(items.clone(), None, 0).unwrap_err();
            prop_assert_eq!(bad_zero.word, words::INPUT_UNREADABLE);
            let bad_high = paginate_items(items, None, 65).unwrap_err();
            prop_assert_eq!(bad_high.word, words::INPUT_UNREADABLE);
        }

        #[test]
        fn report_progress_state_is_monotonic_and_keeps_unread_until_ack(
            report_seed in any::<u64>(),
            lead_seed in any::<u64>(),
            succ_seed in any::<u64>(),
        ) {
            let report = test_id(report_seed);
            let lead = test_id(lead_seed);
            let succ = test_id(succ_seed);
            let mut progress = ReportProgress::default();
            prop_assert_eq!(progress.state(report, true), ReportState::Unread(report));
            prop_assert_eq!(progress.effective_lead(lead), lead);
            progress.successor = Some(HandoverRecord {
                from: lead,
                to: succ,
                revision: test_id(99),
                act: test_id(100),
            });
            prop_assert_eq!(progress.state(report, true), ReportState::Unread(report));
            prop_assert_eq!(progress.effective_lead(lead), succ);
            let intake = IntakeRecord {
                act: test_id(101),
                lead: succ,
                opening: test_id(102),
                receipt: test_id(103),
            };
            progress.stage = ProgressStage::Received(intake.clone());
            prop_assert_eq!(progress.state(report, true), ReportState::Received(report));
            progress.stage = ProgressStage::Acked {
                intake,
                ack: AckRecord {
                    act: test_id(104),
                    lead: succ,
                    at: Moment(500),
                },
            };
            prop_assert_eq!(progress.state(report, false), ReportState::Acked(report));
        }

        #[test]
        fn status_projection_distinguishes_placed_no_attempt_and_terminal_zero_remaining(
            now_ms in 100u64..10_000,
            wait_ms in 100u64..20_000,
            deadline_ms in 100u64..20_000,
            no_room in any::<bool>(),
        ) {
            let machine = test_id(7);
            let order = sample_order(Wait::Until(Moment(wait_ms)));
            let decision = crate::forms::Decision {
                options: Vec::new(),
                pick: String::new(),
                by: Name::new("gpu.decide.default"),
                why: String::new(),
            };
            let placement = PlacementRow {
                machine,
                devices: Vec::new(),
                box_id: None,
                hold: None,
                key: test_id(8),
                ranked: decision.clone(),
                placed: decision,
                at: Moment(100),
            };
            let placed_state = OrderStateRow {
                state: OrderState::Placed { n: 1 },
                tries_by_cause: BTreeMap::new(),
                retry_not_before: None,
            };
            let susp = no_room.then_some(MeterSuspension::NoRoom { machine });
            let (phase, m, latest, blocker, reason, rem) = project_status_fields(
                &order,
                &placed_state,
                &[(1, placement.clone())],
                &[],
                susp,
                None,
                false,
                Moment(deadline_ms),
                Moment(now_ms),
            );
            prop_assert_eq!(phase, StatusPhase::PlacedNoAttempt);
            prop_assert_eq!(m, Some(machine));
            prop_assert!(latest.is_none());
            if no_room {
                prop_assert_eq!(reason, Some(words::CAP_FULL));
                prop_assert_eq!(blocker.map(|b| b.word), Some(words::CAP_FULL));
            } else {
                prop_assert!(reason.is_none());
                prop_assert!(blocker.is_none());
            }
            let expected_rem = wait_ms.min(deadline_ms).saturating_sub(now_ms);
            prop_assert_eq!(rem, Some(expected_rem));

            let done_state = OrderStateRow {
                state: OrderState::Done,
                tries_by_cause: BTreeMap::new(),
                retry_not_before: None,
            };
            let (end_phase, _, _, _, _, end_rem) = project_status_fields(
                &order,
                &done_state,
                &[(1, placement)],
                &[],
                None,
                None,
                false,
                Moment(deadline_ms),
                Moment(now_ms),
            );
            prop_assert_eq!(end_phase, StatusPhase::Ended);
            prop_assert_eq!(end_rem, Some(0));
        }
    }
}
