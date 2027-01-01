//! MCP Tasks add-on (`io.modelcontextprotocol/tasks`) provider for one bound GPU builder
//! authorization (`gpu.order.authorize`).
//!
//! The committed ticket is stable across keyed replay. Before placement we can only
//! report progress. After placement we verify the bound order, result, return path,
//! lead and current release at the same door. Missing or closed work must never
//! create a new order. Only a live placed order admits cancellation.

use super::{Refusal, Server, granted_here, is_lower_hex, readable_here, tasks};
use serde_json::{Map, Value, json};

const VERSION: &str = "v1";
const ADAPTER: &str = "gpu-builder";
const LOCATOR_CHECK_DOMAIN: &str = "oneiron host-mcp 2026-07-28 builder locator v1";
const ID_HEX: usize = 66;
const BLOB_HASH_HEX: usize = 64;
const VERDICT_MAX_BYTES: usize = 256;
const WORD_MAX_BYTES: usize = 96;

pub(super) const AUTHORIZE_VERB: &str = "gpu.order.authorize";
const FOR_TICKET_VERB: &str = "gpu.order.for_ticket";
const BOUND_VERB: &str = "gpu.order.bound";
const RESULT_READ_VERB: &str = "gpu.result.read";

pub(super) const CLOSED_ORDER: &str = "cannot cancel task: builder order is already closed";

const UNPUBLISHABLE_FAILURES: &[&str] = &[
    "gpu.written_off",
    "gpu.never_started",
    "gpu.start_window_passed",
    "gpu.lost",
];

pub(super) fn granted(verbs: &[Value]) -> bool {
    verbs
        .iter()
        .any(|entry| granted_here(entry, AUTHORIZE_VERB))
        && [FOR_TICKET_VERB, BOUND_VERB, RESULT_READ_VERB]
            .iter()
            .all(|name| readable_here(verbs, name))
}

impl VerifiedBuilder {
    pub(super) fn live_order(&self) -> Result<&str, Refusal> {
        match &self.cancel_target {
            CancelTarget::LivePlaced { order } => Ok(order),
            CancelTarget::Unplaced => Err(Refusal::Params(
                "cannot cancel task: builder order is not yet placed".into(),
            )),
            CancelTarget::Closed => Err(Refusal::Params(CLOSED_ORDER.into())),
        }
    }
}

/// Reversible, unambiguous, stateless locator for a bound builder ticket:
/// `v1.gpu-builder.<place_hex>.<ticket_hex>.<check_hex>`.
/// Holds no prompt, cost, machine detail, return payload, or secret, and confers zero authority.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BuilderLocator {
    pub(super) place: String,
    ticket: String,
}

impl BuilderLocator {
    pub(super) fn new(place: String, ticket: String) -> Option<Self> {
        if !is_lower_hex(&place, tasks::PLACE_HEX) || !is_lower_hex(&ticket, ID_HEX) {
            return None;
        }
        Some(Self { place, ticket })
    }

    pub(super) fn encode(&self) -> String {
        let check = locator_check(&self.place, &self.ticket);
        format!("{VERSION}.{ADAPTER}.{}.{}.{check}", self.place, self.ticket)
    }

    pub(super) fn decode(task_id: &str) -> Option<Self> {
        let [version, adapter, place, ticket, check] = tasks::split_locator(task_id)?;
        if version != VERSION || adapter != ADAPTER {
            return None;
        }
        let locator = Self::new(place.to_string(), ticket.to_string())?;
        let expected = locator_check(&locator.place, &locator.ticket);
        (check == expected).then_some(locator)
    }
}

fn locator_check(place: &str, ticket: &str) -> String {
    let mut digest = blake3::Hasher::new_derive_key(LOCATOR_CHECK_DOMAIN);
    for field in [place.as_bytes(), ticket.as_bytes()] {
        digest.update(&(field.len() as u64).to_be_bytes());
        digest.update(field);
    }
    digest.finalize().to_hex()[..tasks::CHECK_HEX].to_string()
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum CancelTarget {
    Unplaced,
    Closed,
    LivePlaced { order: String },
}

/// Working phases expose progress without prompts, costs or machine details.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WorkingPhase {
    AwaitingPlacement,
    Open,
    Stalled,
    Placed,
    Asked,
    Running,
    Stopping,
    StopRequested,
    Unconfirmed,
    AwaitingPublication,
}

impl WorkingPhase {
    const fn message(self) -> &'static str {
        match self {
            Self::AwaitingPlacement => "builder ticket authorized; awaiting placement",
            Self::Open => "builder order is open",
            Self::Stalled => "builder order is stalled",
            Self::Placed => "builder order is placed",
            Self::Asked => "builder order attempt requested",
            Self::Running => "builder order is running",
            Self::Stopping => "builder order is stopping",
            Self::StopRequested => "builder order stop requested",
            Self::Unconfirmed => "builder order attempt is unconfirmed",
            Self::AwaitingPublication => "builder order awaiting result publication",
        }
    }
}

/// Output metadata only. Raw bytes stay in the vault.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SafeOutputRef {
    attempt: u16,
    name: String,
    hash_hex: String,
    bytes: u64,
    declared: bool,
    refused: Option<String>,
}

/// The public settlement omits costs, prompts, machine details, report calls and report
/// arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PublishedSettlement {
    ticket: String,
    order: String,
    result_handle: String,
    report_id: String,
    state: &'static str,
    verdict: String,
    passed: bool,
    why: Option<String>,
    exit: Option<i64>,
    delivery: &'static str,
    unread: bool,
    outputs: Vec<SafeOutputRef>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum BuilderOutcome {
    Working(WorkingPhase),
    Completed(PublishedSettlement),
    Failed(String),
    Cancelled(Option<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct VerifiedBuilder {
    pub(super) actor: String,
    authorised_at: u64,
    updated_at: u64,
    cancel_target: CancelTarget,
    outcome: BuilderOutcome,
}

struct DoorDone {
    actor: String,
    output: Value,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ParsedOrderState {
    Open { blocked_count: usize },
    Placed { n: u64 },
    Done,
    GivenUp { why: String },
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AttemptPhase {
    Asked,
    Running,
    Stopping,
    Ended,
    Unconfirmed,
}

struct ParsedAttempt {
    phase: AttemptPhase,
    end_cause: Option<String>,
    exit: Option<i64>,
}

struct VerifiedBinding {
    target: Value,
    row: Value,
    bound_state: ParsedOrderState,
}

fn door_done(server: &Server, place: &Value, verb: &str, args: Value) -> Option<DoorDone> {
    let request = json!({
        "verb": verb,
        "place": place,
        "args": args,
    });
    let mut answer = server.ask(&request.to_string()).ok()?;
    if answer.get("error").is_some() {
        return None;
    }
    let result = answer.get_mut("result")?;
    if result.get("answer").and_then(Value::as_str) != Some("done") {
        return None;
    }
    let receipt = result.get("receipt")?;
    if receipt.get("verb").and_then(Value::as_str) != Some(verb) {
        return None;
    }
    let actor = tasks::proved_person_actor(receipt)?.to_owned();
    if receipt.get("place") != Some(place) {
        return None;
    }
    let _at = receipt.get("at").and_then(Value::as_u64)?;
    let output = result.get_mut("output")?.take();
    Some(DoorDone { actor, output })
}

/// A ticket can report progress before placement. Once placed, verify the order and released
/// result as the current lead at the same door.
pub(super) fn read_verified_builder(
    server: &Server,
    place: &Value,
    locator: &BuilderLocator,
) -> Option<VerifiedBuilder> {
    server.key.as_ref()?;
    let ticket_read = door_done(server, place, FOR_TICKET_VERB, json!(locator.ticket))?;
    let authorised_at = ticket_read.output.get("authorised_at")?.as_u64()?;
    let placed_order = match ticket_read.output.get("order")? {
        Value::Null => None,
        Value::String(id) if is_lower_hex(id, ID_HEX) => Some(id.as_str()),
        _ => return None,
    };
    let Some(order_hex) = placed_order else {
        return Some(VerifiedBuilder {
            actor: ticket_read.actor,
            authorised_at,
            updated_at: authorised_at,
            cancel_target: CancelTarget::Unplaced,
            outcome: BuilderOutcome::Working(WorkingPhase::AwaitingPlacement),
        });
    };

    let bound_read = door_done(server, place, BOUND_VERB, json!({ "order": order_hex }))?;
    if bound_read.actor != ticket_read.actor {
        return None;
    }
    let binding = verify_bound_order(
        &bound_read.output,
        &locator.ticket,
        order_hex,
        place,
        &ticket_read.actor,
    )?;

    let result_read = door_done(
        server,
        place,
        RESULT_READ_VERB,
        json!({ "order": order_hex }),
    )?;
    if result_read.actor != ticket_read.actor {
        return None;
    }
    let (updated_at, cancel_target, outcome) = classify_placed(
        &locator.ticket,
        order_hex,
        &binding,
        &result_read.output,
        authorised_at,
    )?;

    Some(VerifiedBuilder {
        actor: ticket_read.actor,
        authorised_at,
        updated_at,
        cancel_target,
        outcome,
    })
}

fn verify_bound_order(
    bound: &Value,
    expected_ticket: &str,
    expected_order: &str,
    expected_place: &Value,
    expected_lead: &str,
) -> Option<VerifiedBinding> {
    let bound_obj = bound.as_object()?;
    let authorised_by = bound_obj.get("authorised_by")?.as_str()?;
    if !is_lower_hex(authorised_by, ID_HEX) {
        return None;
    }
    let ticket = bound_obj.get("ticket")?.as_object()?;
    if ticket.get("ticket").and_then(Value::as_str) != Some(expected_ticket) {
        return None;
    }
    if ticket.get("recipient").and_then(Value::as_str) != Some(expected_lead) {
        return None;
    }
    let target = ticket.get("target")?;
    verify_return_path(target, expected_place, expected_lead)?;
    verify_assignment(ticket.get("assignment")?, target)?;

    let order = bound_obj.get("order")?.as_object()?;
    if order.get("order").and_then(Value::as_str) != Some(expected_order) {
        return None;
    }
    let row = order.get("row")?;
    let row_obj = row.as_object()?;
    let request_id = target.get("request")?.as_str()?;
    if row_obj.get("output_to").and_then(Value::as_str) != Some(request_id) {
        return None;
    }
    row_obj.get("placed_at")?.as_u64()?;
    let ticket_order = ticket.get("order")?.as_object()?;
    if ticket_order.get("output_to").and_then(Value::as_str) != Some(request_id) {
        return None;
    }
    let workload = row_obj.get("workload")?.as_str()?;
    if !is_lower_hex(workload, ID_HEX)
        || ticket_order.get("workload").and_then(Value::as_str) != Some(workload)
    {
        return None;
    }
    let bound_state = parse_order_state(order.get("state")?.get("state")?)?;
    Some(VerifiedBinding {
        target: target.clone(),
        row: row.clone(),
        bound_state,
    })
}

fn verify_assignment(assignment: &Value, target: &Value) -> Option<()> {
    let seen = assignment.as_object()?;
    let path = target.as_object()?;
    if seen.get("place") != path.get("place")
        || seen.get("task") != path.get("task")
        || seen.get("given") != path.get("dispatch")
        || seen.get("by") != path.get("lead")
        || seen.get("attempt") != path.get("attempt")
    {
        return None;
    }
    Some(())
}

fn verify_return_path(target: &Value, expected_place: &Value, expected_lead: &str) -> Option<()> {
    let map = target.as_object()?;
    if map.get("place") != Some(expected_place) {
        return None;
    }
    if map.get("lead").and_then(Value::as_str) != Some(expected_lead) {
        return None;
    }
    for field in ["carrier", "room", "request", "task", "dispatch", "grant"] {
        let id = map.get(field)?.as_str()?;
        if !is_lower_hex(id, ID_HEX) {
            return None;
        }
    }
    match map.get("attempt") {
        Some(Value::Null) => {}
        Some(Value::String(id)) if is_lower_hex(id, ID_HEX) => {}
        _ => return None,
    }
    Some(())
}

fn classify_placed(
    ticket_hex: &str,
    order_hex: &str,
    binding: &VerifiedBinding,
    result_seen: &Value,
    authorised_at: u64,
) -> Option<(u64, CancelTarget, BuilderOutcome)> {
    let seen = result_seen.as_object()?;
    let order = seen.get("order")?.as_object()?;
    if order.get("order").and_then(Value::as_str) != Some(order_hex) {
        return None;
    }
    if order.get("row") != Some(&binding.row) {
        return None;
    }
    let res_state = parse_order_state(order.get("state")?.get("state")?)?;
    let cancel_row = parse_cancel_row(order.get("cancelled")?)?;
    let has_observed_costs = !seen.get("costs")?.as_array()?.is_empty();
    let unread = seen.get("unread")?.as_bool()?;
    let updated_at = compute_updated_at(authorised_at, order, cancel_row.as_ref())?;

    let result_field = seen.get("result")?;
    let report_field = seen.get("report")?;
    match (result_field, report_field) {
        (Value::Object(record), Value::Object(report)) => {
            let outcome = verify_published(
                ticket_hex,
                order_hex,
                binding,
                order,
                &res_state,
                cancel_row.as_ref(),
                record,
                report,
                unread,
            )?;
            Some((updated_at, CancelTarget::Closed, outcome))
        }
        (Value::Null, Value::Null) => {
            let (cancel_target, outcome) = classify_unpublished(
                order_hex,
                binding,
                order,
                &res_state,
                cancel_row.as_ref(),
                has_observed_costs,
            )?;
            Some((updated_at, cancel_target, outcome))
        }
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn verify_published(
    ticket_hex: &str,
    order_hex: &str,
    binding: &VerifiedBinding,
    order: &Map<String, Value>,
    res_state: &ParsedOrderState,
    cancel_row: Option<&ParsedCancel>,
    record: &Map<String, Value>,
    report: &Map<String, Value>,
    unread: bool,
) -> Option<BuilderOutcome> {
    let handle = record.get("handle")?.as_str()?;
    if !is_lower_hex(handle, ID_HEX) {
        return None;
    }
    if record.get("order").and_then(Value::as_str) != Some(order_hex) {
        return None;
    }
    if record.get("target") != Some(&binding.target) {
        return None;
    }
    let report_id = record.get("report")?.as_str()?;
    if !is_lower_hex(report_id, ID_HEX) {
        return None;
    }
    if report.get("id").and_then(Value::as_str) != Some(report_id) {
        return None;
    }
    if report.get("order").and_then(Value::as_str) != Some(order_hex) {
        return None;
    }
    let delivery = parse_delivery(report.get("status")?)?;
    let verdict = valid_verdict(record.get("verdict")?.as_str()?)?;
    let record_state = parse_order_state(record.get("state")?)?;
    if &record_state != res_state {
        return None;
    }
    let outputs = parse_safe_outputs(record.get("outputs")?.as_array()?)?;
    let exit = final_attempt_exit(order)?;

    match record_state {
        ParsedOrderState::Cancelled => {
            let why = cancel_row?.why.clone();
            Some(BuilderOutcome::Cancelled(Some(why)))
        }
        ParsedOrderState::Done => Some(BuilderOutcome::Completed(PublishedSettlement {
            ticket: ticket_hex.to_string(),
            order: order_hex.to_string(),
            result_handle: handle.to_string(),
            report_id: report_id.to_string(),
            state: "Done",
            verdict,
            passed: true,
            why: None,
            exit,
            delivery,
            unread,
            outputs,
        })),
        ParsedOrderState::GivenUp { why } => Some(BuilderOutcome::Completed(PublishedSettlement {
            ticket: ticket_hex.to_string(),
            order: order_hex.to_string(),
            result_handle: handle.to_string(),
            report_id: report_id.to_string(),
            state: "GivenUp",
            verdict,
            passed: false,
            why: Some(why),
            exit,
            delivery,
            unread,
            outputs,
        })),
        ParsedOrderState::Open { .. } | ParsedOrderState::Placed { .. } => None,
    }
}

fn classify_unpublished(
    order_hex: &str,
    binding: &VerifiedBinding,
    order: &Map<String, Value>,
    res_state: &ParsedOrderState,
    cancel_row: Option<&ParsedCancel>,
    has_observed_costs: bool,
) -> Option<(CancelTarget, BuilderOutcome)> {
    match res_state {
        ParsedOrderState::Cancelled => {
            let why = cancel_row?.why.clone();
            Some((CancelTarget::Closed, BuilderOutcome::Cancelled(Some(why))))
        }
        ParsedOrderState::Open { blocked_count } => {
            let phase = if cancel_row.is_some() {
                WorkingPhase::StopRequested
            } else if *blocked_count > 0 {
                WorkingPhase::Stalled
            } else {
                WorkingPhase::Open
            };
            Some((
                CancelTarget::LivePlaced {
                    order: order_hex.to_string(),
                },
                BuilderOutcome::Working(phase),
            ))
        }
        ParsedOrderState::Placed { n } => {
            let phase = if cancel_row.is_some() {
                WorkingPhase::StopRequested
            } else {
                let attempts = order.get("attempts")?.as_array()?;
                match find_attempt(attempts, *n)? {
                    None => {
                        if matches!(
                            binding.bound_state,
                            ParsedOrderState::Open { blocked_count } if blocked_count > 0
                        ) {
                            WorkingPhase::Stalled
                        } else {
                            WorkingPhase::Placed
                        }
                    }
                    Some(att) => match att.phase {
                        AttemptPhase::Asked => WorkingPhase::Asked,
                        AttemptPhase::Running => WorkingPhase::Running,
                        AttemptPhase::Stopping => WorkingPhase::Stopping,
                        AttemptPhase::Unconfirmed => WorkingPhase::Unconfirmed,
                        AttemptPhase::Ended => WorkingPhase::AwaitingPublication,
                    },
                }
            };
            Some((
                CancelTarget::LivePlaced {
                    order: order_hex.to_string(),
                },
                BuilderOutcome::Working(phase),
            ))
        }
        ParsedOrderState::Done => Some((
            CancelTarget::Closed,
            BuilderOutcome::Working(WorkingPhase::AwaitingPublication),
        )),
        ParsedOrderState::GivenUp { why } => {
            let awaiting = awaiting_given_up_publication(order, has_observed_costs, why)?;
            let outcome = if awaiting {
                BuilderOutcome::Working(WorkingPhase::AwaitingPublication)
            } else {
                BuilderOutcome::Failed(why.clone())
            };
            Some((CancelTarget::Closed, outcome))
        }
    }
}

fn awaiting_given_up_publication(
    order: &Map<String, Value>,
    has_observed_costs: bool,
    why: &str,
) -> Option<bool> {
    let Some(last_n) = last_placement_number(order)? else {
        return Some(false);
    };
    let attempts = order.get("attempts")?.as_array()?;
    let Some(last_attempt) = find_attempt(attempts, last_n)? else {
        return Some(false);
    };
    let Some(end_cause) = last_attempt.end_cause.as_deref() else {
        return Some(false);
    };
    if last_attempt.phase != AttemptPhase::Ended {
        return Some(false);
    }
    if has_observed_costs {
        return Some(true);
    }
    Some(end_cause == why && !UNPUBLISHABLE_FAILURES.contains(&why))
}

fn last_placement_number(order: &Map<String, Value>) -> Option<Option<u64>> {
    let placements = order.get("placements")?.as_array()?;
    let Some(last) = placements.last() else {
        return Some(None);
    };
    let pair = last.as_array()?;
    if pair.len() != 2 {
        return None;
    }
    Some(Some(pair[0].as_u64()?))
}

struct ParsedCancel {
    why: String,
    at: u64,
}

fn parse_cancel_row(value: &Value) -> Option<Option<ParsedCancel>> {
    match value {
        Value::Null => Some(None),
        Value::Object(map) => {
            let why = map.get("why")?.as_str()?;
            if !is_safe_word(why) {
                return None;
            }
            let at = map.get("at")?.as_u64()?;
            Some(Some(ParsedCancel {
                why: why.to_string(),
                at,
            }))
        }
        _ => None,
    }
}

fn parse_order_state(value: &Value) -> Option<ParsedOrderState> {
    if let Some(word) = value.as_str() {
        return match word {
            "Done" => Some(ParsedOrderState::Done),
            "Cancelled" => Some(ParsedOrderState::Cancelled),
            _ => None,
        };
    }
    let map = value.as_object()?;
    if map.len() != 1 {
        return None;
    }
    if let Some(open) = map.get("Open") {
        let blocked = open.get("blocked")?.as_array()?;
        return Some(ParsedOrderState::Open {
            blocked_count: blocked.len(),
        });
    }
    if let Some(placed) = map.get("Placed") {
        let n = placed.get("n")?.as_u64()?;
        return Some(ParsedOrderState::Placed { n });
    }
    if let Some(given_up) = map.get("GivenUp") {
        let why = given_up.get("why")?.as_str()?;
        if !is_safe_word(why) {
            return None;
        }
        return Some(ParsedOrderState::GivenUp {
            why: why.to_string(),
        });
    }
    None
}

fn find_attempt(attempts: &[Value], target_n: u64) -> Option<Option<ParsedAttempt>> {
    for pair in attempts {
        let arr = pair.as_array()?;
        if arr.len() != 2 {
            return None;
        }
        let n = arr[0].as_u64()?;
        let obj = arr[1].as_object()?;
        if n != target_n {
            continue;
        }
        let phase = match obj.get("phase")?.as_str()? {
            "Asked" => AttemptPhase::Asked,
            "Running" => AttemptPhase::Running,
            "Stopping" => AttemptPhase::Stopping,
            "Ended" => AttemptPhase::Ended,
            "Unconfirmed" => AttemptPhase::Unconfirmed,
            _ => return None,
        };
        let (end_cause, exit) = match obj.get("end") {
            None | Some(Value::Null) => (None, None),
            Some(Value::Object(end)) => {
                let cause = end.get("cause")?.as_str()?;
                if !is_safe_word(cause) {
                    return None;
                }
                let exit = match end.get("exit") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(v.as_i64()?),
                };
                (Some(cause.to_string()), exit)
            }
            Some(_) => return None,
        };
        return Some(Some(ParsedAttempt {
            phase,
            end_cause,
            exit,
        }));
    }
    Some(None)
}

fn final_attempt_exit(order: &Map<String, Value>) -> Option<Option<i64>> {
    let Some(last_n) = last_placement_number(order)? else {
        return Some(None);
    };
    let attempts = order.get("attempts")?.as_array()?;
    Some(find_attempt(attempts, last_n)?.and_then(|att| att.exit))
}

/// Use persisted transition times for `lastUpdatedAt`. Poll-time receipts, costs and occupied
/// time cannot advance it.
fn compute_updated_at(
    authorised_at: u64,
    order: &Map<String, Value>,
    cancel_row: Option<&ParsedCancel>,
) -> Option<u64> {
    let mut updated = authorised_at;
    let placed_at = order.get("row")?.get("placed_at")?.as_u64()?;
    updated = updated.max(placed_at);
    for pair in order.get("placements")?.as_array()? {
        let arr = pair.as_array()?;
        if arr.len() != 2 {
            return None;
        }
        let _n = arr[0].as_u64()?;
        let at = arr[1].get("at")?.as_u64()?;
        updated = updated.max(at);
    }
    for pair in order.get("attempts")?.as_array()? {
        let arr = pair.as_array()?;
        if arr.len() != 2 {
            return None;
        }
        let _n = arr[0].as_u64()?;
        let att = arr[1].as_object()?;
        let started_at = att.get("started_at")?.as_u64()?;
        updated = updated.max(started_at);
        match att.get("unconfirmed_since") {
            None | Some(Value::Null) => {}
            Some(v) => updated = updated.max(v.as_u64()?),
        }
    }
    if let Some(cancel) = cancel_row {
        updated = updated.max(cancel.at);
    }
    Some(updated)
}

fn parse_delivery(value: &Value) -> Option<&'static str> {
    if let Some(word) = value.as_str() {
        return match word {
            "Due" => Some("due"),
            "Unknown" => Some("unknown"),
            _ => None,
        };
    }
    let applied = value.as_object()?.get("Applied")?.as_object()?;
    let receipt = applied.get("receipt")?.as_str()?;
    let turn = applied.get("turn")?.as_str()?;
    if !is_lower_hex(receipt, ID_HEX) || !is_lower_hex(turn, ID_HEX) {
        return None;
    }
    Some("applied")
}

fn parse_safe_outputs(entries: &[Value]) -> Option<Vec<SafeOutputRef>> {
    let mut out = Vec::with_capacity(entries.len());
    for entry in entries {
        let tuple = entry.as_array()?;
        if tuple.len() != 3 {
            return None;
        }
        let attempt = u16::try_from(tuple[0].as_u64()?).ok()?;
        let name = tuple[1].as_str()?;
        if name.is_empty() {
            return None;
        }
        let row = tuple[2].as_object()?;
        let hash_hex = parse_blob_hash(row.get("hash")?)?;
        let bytes = row.get("bytes")?.as_u64()?;
        let declared = row.get("declared")?.as_bool()?;
        let refused = match row.get("refused") {
            None | Some(Value::Null) => None,
            Some(Value::String(word)) if is_safe_word(word) => Some(word.clone()),
            _ => return None,
        };
        out.push(SafeOutputRef {
            attempt,
            name: name.to_string(),
            hash_hex,
            bytes,
            declared,
            refused,
        });
    }
    Some(out)
}

fn parse_blob_hash(value: &Value) -> Option<String> {
    match value {
        Value::String(hex) if is_lower_hex(hex, BLOB_HASH_HEX) => Some(hex.clone()),
        Value::Array(bytes) if bytes.len() == 32 => {
            let mut out = String::with_capacity(BLOB_HASH_HEX);
            for item in bytes {
                let byte = u8::try_from(item.as_u64()?).ok()?;
                use std::fmt::Write;
                let _ = write!(&mut out, "{byte:02x}");
            }
            Some(out)
        }
        _ => None,
    }
}

fn valid_verdict(verdict: &str) -> Option<String> {
    if verdict.trim().is_empty()
        || verdict.len() > VERDICT_MAX_BYTES
        || verdict.contains('\n')
        || verdict.contains('\r')
        || verdict.bytes().any(|b| b == 0)
    {
        return None;
    }
    Some(verdict.to_string())
}

fn is_safe_word(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= WORD_MAX_BYTES
        && word.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-')
        })
}

pub(super) fn detailed_task(
    task_id: &str,
    verified: &VerifiedBuilder,
    poll_ms: Option<u64>,
) -> Value {
    use tasks::Status;
    let status = match &verified.outcome {
        BuilderOutcome::Working(phase) => Status::Working(phase.message()),
        BuilderOutcome::Completed(settled) => {
            Status::Completed(&settled.verdict, completed_result(settled))
        }
        BuilderOutcome::Failed(why) => {
            Status::Failed(format!("builder order failed without result ({why})"))
        }
        BuilderOutcome::Cancelled(why) => Status::Cancelled(match why {
            Some(word) => format!("builder order cancelled ({word})"),
            None => "builder order cancelled".to_owned(),
        }),
    };
    status.details(
        task_id,
        verified.authorised_at,
        verified.updated_at,
        poll_ms,
    )
}

fn completed_result(settled: &PublishedSettlement) -> Value {
    let partial = !settled.passed
        && settled
            .outputs
            .iter()
            .any(|output| output.refused.is_none());
    let mut summary = Map::new();
    summary.insert("ticket".into(), json!(settled.ticket));
    summary.insert("order".into(), json!(settled.order));
    summary.insert("result".into(), json!(settled.result_handle));
    summary.insert("report".into(), json!(settled.report_id));
    summary.insert("state".into(), json!(settled.state));
    summary.insert("verdict".into(), json!(settled.verdict));
    summary.insert("passed".into(), json!(settled.passed));
    summary.insert("partial".into(), json!(partial));
    if let Some(why) = &settled.why {
        summary.insert("why".into(), json!(why));
    }
    summary.insert("exit".into(), json!(settled.exit));
    summary.insert("delivery".into(), json!(settled.delivery));
    summary.insert("unread".into(), json!(settled.unread));
    let outputs: Vec<Value> = settled
        .outputs
        .iter()
        .map(|output| {
            let mut entry = Map::new();
            entry.insert("attempt".into(), json!(output.attempt));
            entry.insert("name".into(), json!(output.name));
            entry.insert("hash".into(), json!(output.hash_hex));
            entry.insert("bytes".into(), json!(output.bytes));
            entry.insert("declared".into(), json!(output.declared));
            if let Some(refused) = &output.refused {
                entry.insert("refused".into(), json!(refused));
            }
            Value::Object(entry)
        })
        .collect();
    summary.insert("outputs".into(), Value::Array(outputs));
    crate::structured_result(Value::Object(summary), !settled.passed)
}
