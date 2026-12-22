//! MCP Tasks add-on (`io.modelcontextprotocol/tasks`) provider for one bound GPU builder
//! authorization (`gpu.order.authorize`).
//!
//! Only a proved lead at its fixed place calling `gpu.order.authorize` (never the carrier's
//! `gpu.order.place_bound` or ordinary `gpu.order.place`) with `gpu.order.for_ticket`,
//! `gpu.order.bound`, and `gpu.result.read` all in force and granted at that fixed place enters
//! task mode. Nothing is stored in memory or on disk. Only the committed returned ticket id from a
//! `done` `gpu.order.authorize` answer becomes a reversible, unambiguous locator
//! (`v1.gpu-builder.<place_hex>.<ticket_hex>.<check_hex>`); a keyed replay returns the same
//! committed ticket and therefore the same task id without creating a second ticket or order.
//!
//! Every `tasks/get`, `tasks/update`, and `tasks/cancel` re-authorizes live as the current proved
//! lead by polling `gpu.order.for_ticket` at the server's fixed place (never falling back to
//! `gpu.order.list`, `gpu.order.read`, `gpu.order.by_key`, or `gpu.order.status`). Before
//! placement, the task is `working` (never missing) using the immutable `authorised_at` timestamp
//! from `gpu.order.for_ticket`. After placement, both `gpu.order.bound` and `gpu.result.read` are
//! re-read through the same door and cross-checked on ticket, order, place, return-path binding,
//! proved lead, and current `done` release. Cost, prompts, machine details, and raw returns are
//! never emitted. Stopping a live placed order sends a separate authorized `gpu.order.cancel` on
//! that exact placed order (`key` omitted); missing, cross-seat, wrong-place, or revoked reads
//! fail identically (`-32602` `Task not found`), and missing, terminal, or unplaced work never
//! triggers a new order or extra writes.

use super::{Refusal, Request, Server, tasks};
use crate::{CallParams, arguments_text, names_of, parse_call_arguments, strip_untrusted_as};
use serde_json::{Map, Value, json};

const VERSION: &str = "v1";
const ADAPTER: &str = "gpu-builder";
const LOCATOR_CHECK_DOMAIN: &str = "oneiron host-mcp 2026-07-28 builder locator v1";
const ID_HEX: usize = 66;
const BLOB_HASH_HEX: usize = 64;
const VERDICT_MAX_BYTES: usize = 256;
const WORD_MAX_BYTES: usize = 96;

const AUTHORIZE_VERB: &str = "gpu.order.authorize";
const AUTHORIZE_TOOL: &str = "gpu_order_authorize";
const FOR_TICKET_VERB: &str = "gpu.order.for_ticket";
const BOUND_VERB: &str = "gpu.order.bound";
const RESULT_READ_VERB: &str = "gpu.result.read";
const CANCEL_VERB: &str = "gpu.order.cancel";
const CANCEL_WHY: &str = "gpu.stopped";

const UNPUBLISHABLE_FAILURES: &[&str] = &[
    "gpu.written_off",
    "gpu.never_started",
    "gpu.start_window_passed",
    "gpu.lost",
];

/// Pre-dispatch proof that a `tools/call` targeting `gpu.order.authorize` is eligible for task
/// mode: tasks add-on declared, proved seat, fixed place not overridden, and `gpu.order.for_ticket`,
/// `gpu.order.bound`, and `gpu.result.read` all in force and granted at the fixed place.
pub(super) struct PreparedBuilder {
    place: Value,
    poll_ms: Option<u64>,
}

/// Checks builder task-mode eligibility BEFORE dispatch. Returns `None` for any ineligible call so
/// the ordinary `tools/call` reply stays unchanged.
pub(super) fn prepare(
    server: &Server,
    request: &Request,
    call: &CallParams,
) -> Option<PreparedBuilder> {
    if !tasks::declared(request) || !matches!(call.name.as_str(), AUTHORIZE_VERB | AUTHORIZE_TOOL) {
        return None;
    }
    server.key.as_ref()?;
    let place = tasks::fixed_place(server)?;
    if !call_at_fixed_place(server, call, &place) {
        return None;
    }
    let verbs = server.verbs().ok()?;
    if !resolves_to_authorize(&call.name, &verbs)
        || !verb_granted_here(&verbs, AUTHORIZE_VERB, None)
        || !verb_granted_here(&verbs, FOR_TICKET_VERB, Some(false))
        || !verb_granted_here(&verbs, BOUND_VERB, Some(false))
        || !verb_granted_here(&verbs, RESULT_READ_VERB, Some(false))
    {
        return None;
    }
    let poll_ms = tasks::read_poll_ms(server);
    Some(PreparedBuilder { place, poll_ms })
}

/// Wraps an already-dispatched `gpu.order.authorize` reply into a task handle ONLY when it
/// succeeded (`done`, not `held`, not `isError`), returned a committed ticket id, and a live read
/// through `gpu.order.for_ticket` (plus `gpu.order.bound` and `gpu.result.read` when already
/// placed, e.g. on keyed replay) confirms the exact ticket for the same proved lead. Never
/// dispatches `gpu.order.authorize` a second time.
pub(super) fn wrap(server: &Server, ready: PreparedBuilder, result: &Value) -> Option<Value> {
    if result.get("isError") != Some(&Value::Bool(false)) {
        return None;
    }
    let structured = result.get("structuredContent")?;
    if structured.get("answer").and_then(Value::as_str) != Some("done") {
        return None;
    }
    let door_receipt = structured.get("receipt")?;
    if door_receipt.get("verb").and_then(Value::as_str) != Some(AUTHORIZE_VERB) {
        return None;
    }
    let actor = tasks::proved_person_actor(door_receipt)?;
    if door_receipt.get("place") != Some(&ready.place) {
        return None;
    }
    let ticket_hex = structured.get("output").and_then(Value::as_str)?;
    let locator = BuilderLocator::new(tasks::place_binding(&ready.place), ticket_hex.to_string())?;
    let verified = read_verified_builder(server, &ready.place, &locator)?;
    if verified.actor != actor {
        return None;
    }
    let task_id = locator.encode();
    Some(detailed_task(&task_id, &verified, ready.poll_ms))
}

/// Answers `tasks/get` for a bound builder locator by re-reading live under the current proved lead.
pub(super) fn get_task(
    server: &Server,
    task_id: &str,
    locator: &BuilderLocator,
) -> Result<Value, Refusal> {
    let resolved = resolve_builder(server, locator)?;
    let poll_ms = tasks::read_poll_ms(server);
    Ok(detailed_task(task_id, &resolved.verified, poll_ms))
}

/// Answers `tasks/update` for a bound builder locator: re-authorizes live first so missing,
/// cross-seat, wrong-place, or revoked callers receive identical `-32602` `Task not found`.
pub(super) fn update_task(server: &Server, locator: &BuilderLocator) -> Result<Value, Refusal> {
    let _resolved = resolve_builder(server, locator)?;
    Err(Refusal::Params(tasks::UNSOLICITED_INPUT.into()))
}

/// Answers `tasks/cancel` for a bound builder locator: re-authorizes live first, refuses missing /
/// cross-seat / wrong-place / revoked identically as `Task not found`, refuses unplaced or closed
/// orders without calling `gpu.order.cancel` or creating any order, and issues a separate
/// authorized `gpu.order.cancel` on the exact live placed order otherwise.
pub(super) fn cancel_task(server: &Server, locator: &BuilderLocator) -> Result<Value, Refusal> {
    let resolved = resolve_builder(server, locator)?;
    let order_hex = match &resolved.verified.cancel_target {
        CancelTarget::LivePlaced { order } => order,
        CancelTarget::Unplaced => {
            return Err(Refusal::Params(
                "cannot cancel task: builder order is not yet placed".into(),
            ));
        }
        CancelTarget::Closed => {
            return Err(Refusal::Params(
                "cannot cancel task: builder order is already closed".into(),
            ));
        }
    };
    let request = json!({
        "verb": CANCEL_VERB,
        "place": resolved.place,
        "args": {
            "order": order_hex,
            "why": CANCEL_WHY,
        },
    });
    let answer = server
        .ask(&request.to_string())
        .map_err(|e| Refusal::Internal(format!("host.door: {e}")))?;
    if let Some(error) = answer.get("error") {
        let word = error.pointer("/data/word").and_then(Value::as_str);
        let msg = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("gpu.order.cancel was refused");
        return match word {
            Some("gpu.order_closed") => Err(Refusal::Params(
                "cannot cancel task: builder order is already closed".into(),
            )),
            Some(w)
                if w.starts_with("grant.")
                    || w == "gpu.no_such_order"
                    || w == "gate.no_such_verb" =>
            {
                Err(Refusal::Params(format!("cannot cancel task: {msg}")))
            }
            _ => Err(Refusal::Internal(format!(
                "{CANCEL_VERB} was refused: {msg}"
            ))),
        };
    }
    let result = answer
        .get("result")
        .ok_or_else(|| Refusal::Internal(format!("{CANCEL_VERB} gave no result")))?;
    if result.get("answer").and_then(Value::as_str) != Some("done") {
        return Err(Refusal::Internal(format!("{CANCEL_VERB} did not complete")));
    }
    let receipt = result
        .get("receipt")
        .ok_or_else(|| Refusal::Internal(format!("{CANCEL_VERB} gave no receipt")))?;
    if receipt.get("verb").and_then(Value::as_str) != Some(CANCEL_VERB)
        || tasks::proved_person_actor(receipt) != Some(resolved.verified.actor.as_str())
        || receipt.get("place") != Some(&resolved.place)
    {
        return Err(Refusal::Internal(format!(
            "{CANCEL_VERB} receipt did not match the authorized lead and place"
        )));
    }
    if result.pointer("/output/order").and_then(Value::as_str) != Some(order_hex.as_str()) {
        return Err(Refusal::Internal(format!(
            "{CANCEL_VERB} output did not match the target order"
        )));
    }
    Ok(json!({}))
}

/// Reversible, unambiguous, stateless locator for a bound builder ticket:
/// `v1.gpu-builder.<place_hex>.<ticket_hex>.<check_hex>`.
/// Holds no prompt, cost, machine detail, return payload, or secret, and confers zero authority.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct BuilderLocator {
    place: String,
    ticket: String,
}

impl BuilderLocator {
    fn new(place: String, ticket: String) -> Option<Self> {
        if !tasks::is_lower_hex(&place, Some(tasks::PLACE_HEX))
            || !tasks::is_lower_hex(&ticket, Some(ID_HEX))
        {
            return None;
        }
        Some(Self { place, ticket })
    }

    fn encode(&self) -> String {
        let check = locator_check(&self.place, &self.ticket);
        format!("{VERSION}.{ADAPTER}.{}.{}.{check}", self.place, self.ticket)
    }

    pub(super) fn decode(task_id: &str) -> Option<Self> {
        let [version, adapter, place, ticket, check] = split_locator(task_id)?;
        if version != VERSION || adapter != ADAPTER {
            return None;
        }
        let locator = Self::new(place.to_string(), ticket.to_string())?;
        let expected = locator_check(&locator.place, &locator.ticket);
        (check == expected).then_some(locator)
    }
}

fn split_locator(task_id: &str) -> Option<[&str; 5]> {
    let mut parts = task_id.split('.');
    let out = [
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
    ];
    parts.next().is_none().then_some(out)
}

fn locator_check(place: &str, ticket: &str) -> String {
    let mut digest = blake3::Hasher::new_derive_key(LOCATOR_CHECK_DOMAIN);
    for field in [place.as_bytes(), ticket.as_bytes()] {
        digest.update(&(field.len() as u64).to_be_bytes());
        digest.update(field);
    }
    digest.finalize().to_hex()[..tasks::CHECK_HEX].to_string()
}

/// Strictly typed target of a `tasks/cancel` call: prevents sending `gpu.order.cancel` on
/// unplaced or already-closed work.
#[derive(Clone, Debug, PartialEq, Eq)]
enum CancelTarget {
    Unplaced,
    Closed,
    LivePlaced { order: String },
}

/// Safe working sub-phase for an unplaced, live, stalled, stop-requested, unconfirmed, or
/// awaiting-publication bound builder task. Carries no result, cost, prompt, machine, or raw data.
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

/// Verified safe output reference from a published `ResultRecord`: metadata only, never bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
struct SafeOutputRef {
    attempt: u16,
    name: String,
    hash_hex: String,
    bytes: u64,
    declared: bool,
    refused: Option<String>,
}

/// Strictly typed verified published settlement. By construction, carries NO cost, prompt,
/// machine details, `Report.call`, `Report.args`, or raw output bytes.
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

/// Closed task outcome enum: makes fabricating a result during working/failed/cancelled
/// impossible by type.
#[derive(Clone, Debug, PartialEq, Eq)]
enum BuilderOutcome {
    Working(WorkingPhase),
    Completed(PublishedSettlement),
    Failed(String),
    Cancelled(Option<String>),
}

/// Live-verified state of one bound builder task; constructible only after live door verification.
#[derive(Clone, Debug, PartialEq, Eq)]
struct VerifiedBuilder {
    actor: String,
    authorised_at: u64,
    updated_at: u64,
    cancel_target: CancelTarget,
    outcome: BuilderOutcome,
}

struct ResolvedBuilder {
    place: Value,
    verified: VerifiedBuilder,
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

fn resolve_builder(server: &Server, locator: &BuilderLocator) -> Result<ResolvedBuilder, Refusal> {
    let missing = || Refusal::Params(tasks::MISSING_TASK.into());
    server.key.as_ref().ok_or_else(missing)?;
    let place = tasks::fixed_place(server).ok_or_else(missing)?;
    if locator.place != tasks::place_binding(&place) {
        return Err(missing());
    }
    let verified = read_verified_builder(server, &place, locator).ok_or_else(missing)?;
    Ok(ResolvedBuilder { place, verified })
}

fn door_done(server: &Server, place: &Value, verb: &str, args: Value) -> Option<DoorDone> {
    let request = json!({
        "verb": verb,
        "place": place,
        "args": args,
    });
    let answer = server.ask(&request.to_string()).ok()?;
    if answer.get("error").is_some() {
        return None;
    }
    let result = answer.get("result")?;
    if result.get("answer").and_then(Value::as_str) != Some("done") {
        return None;
    }
    let receipt = result.get("receipt")?;
    if receipt.get("verb").and_then(Value::as_str) != Some(verb) {
        return None;
    }
    let actor = tasks::proved_person_actor(receipt)?;
    if receipt.get("place") != Some(place) {
        return None;
    }
    let _at = receipt.get("at").and_then(Value::as_u64)?;
    let output = result.get("output")?.clone();
    Some(DoorDone {
        actor: actor.to_string(),
        output,
    })
}

/// Polls `gpu.order.for_ticket` live as the current proved lead. Before placement, returns
/// `Working(AwaitingPlacement)` with the immutable `authorised_at`. After placement, re-reads
/// both `gpu.order.bound` and `gpu.result.read` through the same door and verifies ticket/order,
/// place, return-path binding, lead, and current `done` release.
fn read_verified_builder(
    server: &Server,
    place: &Value,
    locator: &BuilderLocator,
) -> Option<VerifiedBuilder> {
    server.key.as_ref()?;
    let ticket_read = door_done(server, place, FOR_TICKET_VERB, json!(locator.ticket))?;
    let authorised_at = ticket_read.output.get("authorised_at")?.as_u64()?;
    let placed_order = match ticket_read.output.get("order")? {
        Value::Null => None,
        Value::String(id) if tasks::is_lower_hex(id, Some(ID_HEX)) => Some(id.as_str()),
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
    if !tasks::is_lower_hex(authorised_by, Some(ID_HEX)) {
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
    if !tasks::is_lower_hex(workload, Some(ID_HEX))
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
        if !tasks::is_lower_hex(id, Some(ID_HEX)) {
            return None;
        }
    }
    match map.get("attempt") {
        Some(Value::Null) => {}
        Some(Value::String(id)) if tasks::is_lower_hex(id, Some(ID_HEX)) => {}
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
    if !tasks::is_lower_hex(handle, Some(ID_HEX)) {
        return None;
    }
    if record.get("order").and_then(Value::as_str) != Some(order_hex) {
        return None;
    }
    if record.get("target") != Some(&binding.target) {
        return None;
    }
    let report_id = record.get("report")?.as_str()?;
    if !tasks::is_lower_hex(report_id, Some(ID_HEX)) {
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

/// Computes a stable, monotonic `lastUpdatedAt` exclusively from stored order transition
/// timestamps (never from poll-time door receipts, `Cost`, or `occupied_ms`).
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
    if !tasks::is_lower_hex(receipt, Some(ID_HEX)) || !tasks::is_lower_hex(turn, Some(ID_HEX)) {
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
        Value::String(hex) if tasks::is_lower_hex(hex, Some(BLOB_HASH_HEX)) => Some(hex.clone()),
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

fn detailed_task(task_id: &str, verified: &VerifiedBuilder, poll_ms: Option<u64>) -> Value {
    let mut fields = Map::new();
    fields.insert("taskId".into(), json!(task_id));
    fields.insert(
        "createdAt".into(),
        json!(tasks::iso8601_utc(verified.authorised_at)),
    );
    fields.insert(
        "lastUpdatedAt".into(),
        json!(tasks::iso8601_utc(verified.updated_at)),
    );
    fields.insert("ttlMs".into(), Value::Null);
    if let Some(ms) = poll_ms {
        fields.insert("pollIntervalMs".into(), json!(ms));
    }
    match &verified.outcome {
        BuilderOutcome::Working(phase) => {
            fields.insert("status".into(), json!("working"));
            fields.insert("statusMessage".into(), json!(phase.message()));
        }
        BuilderOutcome::Completed(settled) => {
            fields.insert("status".into(), json!("completed"));
            fields.insert("statusMessage".into(), json!(settled.verdict));
            fields.insert("result".into(), completed_result(settled));
        }
        BuilderOutcome::Failed(why) => {
            let message = format!("builder order failed without result ({why})");
            fields.insert("status".into(), json!("failed"));
            fields.insert("statusMessage".into(), json!(message));
            fields.insert("error".into(), json!({"code": -32603, "message": message}));
        }
        BuilderOutcome::Cancelled(why) => {
            let message = match why {
                Some(word) => format!("builder order cancelled ({word})"),
                None => "builder order cancelled".to_string(),
            };
            fields.insert("status".into(), json!("cancelled"));
            fields.insert("statusMessage".into(), json!(message));
        }
    }
    Value::Object(fields)
}

/// Safe `CallToolResult` for a published bound builder settlement: carries verified ticket, order,
/// result handle, report id, verdict/outcome, delivery state, and safe output metadata only —
/// never cost, prompts, machine details, or raw return bytes.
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
    let structured = Value::Object(summary);
    json!({
        "content": [{"type": "text", "text": structured.to_string()}],
        "structuredContent": structured,
        "isError": !settled.passed,
    })
}

fn call_at_fixed_place(server: &Server, call: &CallParams, fixed: &Value) -> bool {
    let Some(raw) = call.arguments.as_deref() else {
        return false;
    };
    if raw.get().trim() == "null" {
        return false;
    }
    let text = strip_untrusted_as(arguments_text(raw.get()));
    let Ok(arguments) = parse_call_arguments(&call.name, text) else {
        return false;
    };
    if let Some(given_place) = arguments.place.as_deref()
        && serde_json::from_str::<Value>(given_place.get())
            .ok()
            .as_ref()
            != Some(fixed)
    {
        return false;
    }
    if let Some(given_call) = arguments.call.as_ref()
        && server.call_name(given_call).is_err()
    {
        return false;
    }
    true
}

fn resolves_to_authorize(tool_name: &str, verbs: &[Value]) -> bool {
    if tool_name == AUTHORIZE_VERB {
        return verbs
            .iter()
            .any(|v| v.get("name").and_then(Value::as_str) == Some(AUTHORIZE_VERB));
    }
    names_of(verbs).get(tool_name).map(String::as_str) == Some(AUTHORIZE_VERB)
}

fn verb_granted_here(verbs: &[Value], verb: &str, expected_writes: Option<bool>) -> bool {
    verbs.iter().any(|entry| {
        entry.get("name").and_then(Value::as_str) == Some(verb)
            && entry.get("granted") == Some(&Value::Bool(true))
            && entry.get("not_here").is_none_or(Value::is_null)
            && expected_writes.is_none_or(|w| entry.get("writes") == Some(&Value::Bool(w)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Replies;
    use host_node::forms::Forms;
    use std::path::PathBuf;

    fn sample_id(byte: u8) -> String {
        format!("01{}", format!("{byte:02x}").repeat(32))
    }

    fn sample_place() -> Value {
        json!({
            "world": sample_id(0xaa),
            "facet": "Whole",
            "relationship": {"One": sample_id(0xbb)},
            "project": "Whole",
        })
    }

    fn sample_return_path(place: &Value, lead: &str) -> Value {
        json!({
            "place": place,
            "lead": lead,
            "carrier": sample_id(0x12),
            "room": sample_id(0x13),
            "request": sample_id(0x14),
            "task": sample_id(0x15),
            "dispatch": sample_id(0x16),
            "attempt": null,
            "grant": sample_id(0x17),
        })
    }

    fn sample_order_row() -> Value {
        json!({
            "workload": sample_id(0x21),
            "request": {"threads": 1},
            "cutoff_ms": 60_000,
            "limits": {"machines": [sample_id(0x99)]},
            "wishes": {"machine": sample_id(0x99)},
            "class": "Normal",
            "wait": {"Until": 9_000_000},
            "retry_on": [],
            "rent_from": null,
            "after": null,
            "output_to": sample_id(0x14),
            "network": "gpu.net.none",
            "placed_at": 1_500,
        })
    }

    fn sample_bound(
        ticket: &str,
        order: &str,
        place: &Value,
        lead: &str,
        bound_state: Value,
    ) -> Value {
        json!({
            "order": {
                "order": order,
                "row": sample_order_row(),
                "state": {"state": bound_state, "tries_by_cause": {}, "retry_not_before": null},
                "cancelled": null,
                "placements": [],
                "attempts": [],
                "outputs": [],
            },
            "ticket": {
                "ticket": ticket,
                "target": sample_return_path(place, lead),
                "assignment": {
                    "task": sample_id(0x15),
                    "place": place,
                    "given": sample_id(0x16),
                    "by": lead,
                    "to": sample_id(0x12),
                    "attempt": null,
                    "revision": 1,
                    "digest": vec![0u8; 32],
                    "versions": [],
                },
                "need": "SECRET_TICKET_NEED_CANARY",
                "prompt": "SECRET_BUILDER_PROMPT_CANARY",
                "difficulty": "Hardest",
                "deliverable": "secret-product.md",
                "budget": 987_654_321,
                "unit": "secret-credits",
                "deadline": 9_999_999,
                "entry": "secret-entry.sh",
                "inputs": [],
                "model": "secret-model-v9",
                "revision": "secret-rev",
                "rule": "secret-rule",
                "verdict_file": "verdict.txt",
                "recipient": lead,
                "order": {
                    "workload": sample_id(0x21),
                    "output_to": sample_id(0x14),
                },
            },
            "authorised_by": sample_id(0x31),
        })
    }

    #[test]
    fn builder_locator_round_trips_rejects_tampering_and_is_disjoint_from_program_run() {
        let place = tasks::place_binding(&sample_place());
        let ticket = sample_id(0x42);
        let loc = BuilderLocator::new(place.clone(), ticket.clone()).expect("valid locator");
        let encoded = loc.encode();
        assert_eq!(BuilderLocator::decode(&encoded), Some(loc.clone()));
        assert_eq!(BuilderLocator::decode(&encoded).unwrap().encode(), encoded);
        assert!(encoded.starts_with("v1.gpu-builder."));
        assert_eq!(encoded.split('.').count(), 5);

        let parts: Vec<&str> = encoded.split('.').collect();
        let mut bad = vec![
            encoded.replace("v1.", "v2."),
            encoded.replace("gpu-builder", "program-run"),
            encoded.to_uppercase(),
            format!("{encoded}.extra"),
            format!("v1.gpu-builder.{place}.{ticket}"),
            format!("v1.gpu-builder.short.{ticket}.0000000000000000"),
            format!("v1.gpu-builder.{place}.01ab.0000000000000000"),
            format!("v1.program-run.{place}.{ticket}.77.0000000000000001.0000000000000000"),
        ];
        for idx in 0..parts.len() {
            let mut mutated = parts.clone();
            let mut seg = mutated[idx].to_string();
            let last = seg.pop().unwrap();
            seg.push(if last == '0' { '1' } else { '0' });
            mutated[idx] = &seg;
            bad.push(mutated.join("."));
        }
        for id in bad {
            assert_eq!(BuilderLocator::decode(&id), None, "must reject {id:?}");
        }
    }

    #[test]
    fn non_declaring_gets_identical_32021_for_builder_locator() {
        let place = sample_place();
        let server = Server {
            door: PathBuf::from("/nonexistent/door"),
            key: None,
            folder: None,
            place: Some(place.to_string()),
            forms: Forms::walked(&[]),
        };
        let tid = BuilderLocator::new(tasks::place_binding(&place), sample_id(0x55))
            .unwrap()
            .encode();
        let no_addon = concat!(
            r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","#,
            r#""io.modelcontextprotocol/clientCapabilities":{}}"#
        );
        for (method, extra) in [
            ("tasks/get", ""),
            ("tasks/update", r#","inputResponses":{}"#),
            ("tasks/cancel", ""),
        ] {
            let a: Value = serde_json::from_str(
                &server
                    .answer_within(
                        &Replies::new(0),
                        &format!(
                            r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":{{"taskId":"{tid}"{extra},{no_addon}}}}}"#
                        ),
                    )
                    .unwrap(),
            )
            .unwrap();
            let b: Value = serde_json::from_str(
                &server
                    .answer_within(
                        &Replies::new(0),
                        &format!(
                            r#"{{"jsonrpc":"2.0","id":1,"method":"{method}","params":{{"taskId":"bogus"{extra},{no_addon}}}}}"#
                        ),
                    )
                    .unwrap(),
            )
            .unwrap();
            assert_eq!(a["error"]["code"], -32021);
            assert_eq!(a, b);
        }
    }

    #[test]
    fn working_states_never_fabricate_results_and_suppress_private_details() {
        let place = sample_place();
        let lead = sample_id(0x01);
        let ticket = sample_id(0x02);
        let order = sample_id(0x03);
        let machine = sample_id(0x99);
        let tid = BuilderLocator::new(tasks::place_binding(&place), ticket.clone())
            .unwrap()
            .encode();

        let cases: Vec<(
            &str,
            Value,
            Value,
            Option<Value>,
            Vec<Value>,
            Vec<Value>,
            Vec<Value>,
            WorkingPhase,
            bool,
        )> = vec![
            (
                "open",
                json!({"Open": {"blocked": [], "earliest": null}}),
                json!({"Open": {"blocked": [], "earliest": null}}),
                None,
                vec![],
                vec![],
                vec![],
                WorkingPhase::Open,
                true,
            ),
            (
                "stalled",
                json!({"Open": {"blocked": [{"word": "gpu.device_busy", "machine": machine, "key": null, "clears_at": null}], "earliest": null}}),
                json!({"Open": {"blocked": [{"word": "gpu.device_busy", "machine": machine, "key": null, "clears_at": null}], "earliest": null}}),
                None,
                vec![],
                vec![],
                vec![],
                WorkingPhase::Stalled,
                true,
            ),
            (
                "placed-cap-full-overlay",
                json!({"Open": {"blocked": [{"word": "gpu.cap_full", "machine": machine, "key": null, "clears_at": null}], "earliest": null}}),
                json!({"Placed": {"n": 1}}),
                None,
                vec![json!([1, {"machine": machine, "devices": ["gpu-secret-0"], "at": 2_000}])],
                vec![],
                vec![],
                WorkingPhase::Stalled,
                true,
            ),
            (
                "placed-no-attempt",
                json!({"Placed": {"n": 1}}),
                json!({"Placed": {"n": 1}}),
                None,
                vec![json!([1, {"machine": machine, "devices": ["gpu-secret-0"], "at": 2_000}])],
                vec![],
                vec![],
                WorkingPhase::Placed,
                true,
            ),
            (
                "running",
                json!({"Placed": {"n": 1}}),
                json!({"Placed": {"n": 1}}),
                None,
                vec![json!([1, {"machine": machine, "devices": ["gpu-secret-0"], "at": 2_000}])],
                vec![
                    json!([1, {"phase": "Running", "machine": machine, "started_at": 2_500, "end": null, "unconfirmed_since": null}]),
                ],
                vec![],
                WorkingPhase::Running,
                true,
            ),
            (
                "stop-requested",
                json!({"Placed": {"n": 1}}),
                json!({"Placed": {"n": 1}}),
                Some(json!({"why": "gpu.stopped", "at": 3_000})),
                vec![json!([1, {"machine": machine, "devices": ["gpu-secret-0"], "at": 2_000}])],
                vec![
                    json!([1, {"phase": "Running", "machine": machine, "started_at": 2_500, "end": null, "unconfirmed_since": null}]),
                ],
                vec![],
                WorkingPhase::StopRequested,
                true,
            ),
            (
                "unconfirmed",
                json!({"Placed": {"n": 1}}),
                json!({"Placed": {"n": 1}}),
                None,
                vec![json!([1, {"machine": machine, "devices": ["gpu-secret-0"], "at": 2_000}])],
                vec![
                    json!([1, {"phase": "Unconfirmed", "machine": machine, "started_at": 2_500, "end": null, "unconfirmed_since": 4_000}]),
                ],
                vec![],
                WorkingPhase::Unconfirmed,
                true,
            ),
            (
                "done-awaiting-publication",
                json!("Done"),
                json!("Done"),
                None,
                vec![json!([1, {"machine": machine, "devices": ["gpu-secret-0"], "at": 2_000}])],
                vec![
                    json!([1, {"phase": "Ended", "machine": machine, "started_at": 2_500, "end": {"cause": "gpu.exited", "occupied_ms": 500, "exit": 0, "checkpoint": null}, "unconfirmed_since": null}]),
                ],
                vec![json!({"seconds": 77, "cash": 9999})],
                WorkingPhase::AwaitingPublication,
                false,
            ),
            (
                "nonzero-awaiting-publication",
                json!({"GivenUp": {"why": "gpu.exited"}}),
                json!({"GivenUp": {"why": "gpu.exited"}}),
                None,
                vec![json!([1, {"machine": machine, "devices": ["gpu-secret-0"], "at": 2_000}])],
                vec![
                    json!([1, {"phase": "Ended", "machine": machine, "started_at": 2_500, "end": {"cause": "gpu.exited", "occupied_ms": 500, "exit": 7, "checkpoint": null}, "unconfirmed_since": null}]),
                ],
                vec![],
                WorkingPhase::AwaitingPublication,
                false,
            ),
        ];

        for (
            label,
            b_state,
            r_state,
            cancelled,
            placements,
            attempts,
            costs,
            expected_phase,
            live,
        ) in cases
        {
            let bound = sample_bound(&ticket, &order, &place, &lead, b_state);
            let binding =
                verify_bound_order(&bound, &ticket, &order, &place, &lead).expect("bound verifies");
            let res_seen = json!({
                "order": {
                    "order": order,
                    "row": sample_order_row(),
                    "state": {"state": r_state, "tries_by_cause": {}, "retry_not_before": null},
                    "cancelled": cancelled,
                    "placements": placements,
                    "attempts": attempts,
                    "outputs": [],
                },
                "costs": costs,
                "result": null,
                "report": null,
                "unread": false,
            });
            let (updated_at, cancel_target, outcome) =
                classify_placed(&ticket, &order, &binding, &res_seen, 1_000)
                    .unwrap_or_else(|| panic!("case {label} failed to classify"));
            assert_eq!(outcome, BuilderOutcome::Working(expected_phase), "{label}");
            assert_eq!(
                matches!(cancel_target, CancelTarget::LivePlaced { .. }),
                live,
                "{label}"
            );
            let task = detailed_task(
                &tid,
                &VerifiedBuilder {
                    actor: lead.clone(),
                    authorised_at: 1_000,
                    updated_at,
                    cancel_target,
                    outcome,
                },
                Some(5_000),
            );
            assert_eq!(task["status"], "working", "{label}: {task}");
            for forbidden in [
                "result",
                "error",
                "content",
                "structuredContent",
                "isError",
                "outcome",
            ] {
                assert!(task.get(forbidden).is_none(), "{label}: leaked {forbidden}");
            }
            let text = task.to_string();
            for canary in [
                "SECRET_TICKET_NEED_CANARY",
                "SECRET_BUILDER_PROMPT_CANARY",
                "gpu-secret-0",
                "987654321",
                "9999",
                &machine,
            ] {
                assert!(!text.contains(canary), "{label}: leaked {canary} in {text}");
            }
        }
    }

    #[test]
    fn published_settlement_completed_and_nonzero_partial_hide_cost_prompts_machine_and_raw_return()
    {
        let place = sample_place();
        let lead = sample_id(0x01);
        let ticket = sample_id(0x02);
        let order = sample_id(0x03);
        let machine = sample_id(0x99);
        let handle = sample_id(0x71);
        let report_id = sample_id(0x72);
        let tid = BuilderLocator::new(tasks::place_binding(&place), ticket.clone())
            .unwrap()
            .encode();

        let target = sample_return_path(&place, &lead);
        let bound = sample_bound(
            &ticket,
            &order,
            &place,
            &lead,
            json!({"GivenUp": {"why": "gpu.exited"}}),
        );
        let binding = verify_bound_order(&bound, &ticket, &order, &place, &lead).unwrap();

        let res_seen = json!({
            "order": {
                "order": order,
                "row": sample_order_row(),
                "state": {"state": {"GivenUp": {"why": "gpu.exited"}}, "tries_by_cause": {}, "retry_not_before": null},
                "cancelled": null,
                "placements": [[1, {"machine": machine, "devices": ["gpu-secret-0"], "at": 2_000}]],
                "attempts": [[1, {"phase": "Ended", "machine": machine, "started_at": 2_500, "end": {"cause": "gpu.exited", "occupied_ms": 4_200, "exit": 3, "checkpoint": null}, "unconfirmed_since": null}]],
                "outputs": [[1, "partial.log", {"hash": vec![0xab_u8; 32], "bytes": 42, "declared": true, "refused": null}]],
            },
            "costs": [{"seconds": 42, "cash": 555_555, "observed": {"machine": machine, "worker_model": "SECRET_WORKER_MODEL"}}],
            "result": {
                "handle": handle,
                "order": order,
                "target": target,
                "state": {"GivenUp": {"why": "gpu.exited"}},
                "verdict": "gpu.exited",
                "costs": [{"seconds": 42, "cash": 555_555}],
                "outputs": [[1, "partial.log", {"hash": vec![0xab_u8; 32], "bytes": 42, "declared": true, "refused": null}]],
                "report": report_id,
            },
            "report": {
                "id": report_id,
                "order": order,
                "call": "job-end/SECRET_VAULT_CALL/order",
                "args": [0xde, 0xad, 0xbe, 0xef],
                "status": "Due",
            },
            "unread": true,
        });

        let (updated_at, cancel_target, outcome) =
            classify_placed(&ticket, &order, &binding, &res_seen, 1_000).unwrap();
        assert_eq!(cancel_target, CancelTarget::Closed);
        assert_eq!(updated_at, 2_500);

        let task = detailed_task(
            &tid,
            &VerifiedBuilder {
                actor: lead,
                authorised_at: 1_000,
                updated_at,
                cancel_target,
                outcome,
            },
            Some(2_500),
        );
        assert_eq!(task["status"], "completed", "{task}");
        assert!(task.get("error").is_none());
        assert_eq!(task["result"]["isError"], true);
        let sc = &task["result"]["structuredContent"];
        assert_eq!(sc["ticket"], ticket);
        assert_eq!(sc["order"], order);
        assert_eq!(sc["result"], handle);
        assert_eq!(sc["report"], report_id);
        assert_eq!(sc["state"], "GivenUp");
        assert_eq!(sc["why"], "gpu.exited");
        assert_eq!(sc["verdict"], "gpu.exited");
        assert_eq!(sc["passed"], false);
        assert_eq!(sc["partial"], true);
        assert_eq!(sc["exit"], 3);
        assert_eq!(sc["delivery"], "due");
        assert_eq!(sc["unread"], true);
        assert_eq!(sc["outputs"][0]["name"], "partial.log");
        assert_eq!(sc["outputs"][0]["hash"], "ab".repeat(32));
        assert_eq!(sc["outputs"][0]["bytes"], 42);

        let text = task.to_string();
        for canary in [
            "SECRET_TICKET_NEED_CANARY",
            "SECRET_BUILDER_PROMPT_CANARY",
            "SECRET_WORKER_MODEL",
            "SECRET_VAULT_CALL",
            "gpu-secret-0",
            "555555",
            "987654321",
            "secret-credits",
            "222,173,190,239",
            &machine,
        ] {
            assert!(!text.contains(canary), "leaked {canary} in {text}");
        }
    }

    #[test]
    fn definitive_failure_without_result_and_confirmed_cancellation() {
        let place = sample_place();
        let lead = sample_id(0x01);
        let ticket = sample_id(0x02);
        let order = sample_id(0x03);
        let tid = BuilderLocator::new(tasks::place_binding(&place), ticket.clone())
            .unwrap()
            .encode();

        let bound_fail = sample_bound(
            &ticket,
            &order,
            &place,
            &lead,
            json!({"GivenUp": {"why": "gpu.no_machine"}}),
        );
        let binding_fail = verify_bound_order(&bound_fail, &ticket, &order, &place, &lead).unwrap();
        let res_fail = json!({
            "order": {
                "order": order,
                "row": sample_order_row(),
                "state": {"state": {"GivenUp": {"why": "gpu.no_machine"}}, "tries_by_cause": {}, "retry_not_before": null},
                "cancelled": null,
                "placements": [],
                "attempts": [],
                "outputs": [],
            },
            "costs": [],
            "result": null,
            "report": null,
            "unread": false,
        });
        let (updated_fail, cancel_fail, outcome_fail) =
            classify_placed(&ticket, &order, &binding_fail, &res_fail, 1_000).unwrap();
        assert_eq!(cancel_fail, CancelTarget::Closed);
        assert_eq!(
            outcome_fail,
            BuilderOutcome::Failed("gpu.no_machine".into())
        );
        let failed = detailed_task(
            &tid,
            &VerifiedBuilder {
                actor: lead.clone(),
                authorised_at: 1_000,
                updated_at: updated_fail,
                cancel_target: cancel_fail,
                outcome: outcome_fail,
            },
            None,
        );
        assert_eq!(failed["status"], "failed");
        assert_eq!(failed["error"]["code"], -32603);
        assert!(failed.get("result").is_none());

        let bound_cancel = sample_bound(&ticket, &order, &place, &lead, json!("Cancelled"));
        let binding_cancel =
            verify_bound_order(&bound_cancel, &ticket, &order, &place, &lead).unwrap();
        let res_cancel = json!({
            "order": {
                "order": order,
                "row": sample_order_row(),
                "state": {"state": "Cancelled", "tries_by_cause": {}, "retry_not_before": null},
                "cancelled": {"why": "gpu.stopped", "at": 4_500},
                "placements": [],
                "attempts": [],
                "outputs": [],
            },
            "costs": [],
            "result": null,
            "report": null,
            "unread": false,
        });
        let (updated_cancel, cancel_target, outcome_cancel) =
            classify_placed(&ticket, &order, &binding_cancel, &res_cancel, 1_000).unwrap();
        assert_eq!(cancel_target, CancelTarget::Closed);
        assert_eq!(updated_cancel, 4_500);
        assert_eq!(
            outcome_cancel,
            BuilderOutcome::Cancelled(Some("gpu.stopped".into()))
        );
        let cancelled = detailed_task(
            &tid,
            &VerifiedBuilder {
                actor: lead.clone(),
                authorised_at: 1_000,
                updated_at: updated_cancel,
                cancel_target,
                outcome: outcome_cancel,
            },
            None,
        );
        assert_eq!(cancelled["status"], "cancelled");
        assert!(cancelled.get("result").is_none());
        assert!(cancelled.get("error").is_none());

        // Published Cancelled ResultRecord still reports confirmed cancelled with no fabricated tool result.
        let mut res_cancel_pub = res_cancel;
        res_cancel_pub["result"] = json!({
            "handle": sample_id(0x81),
            "order": order,
            "target": sample_return_path(&place, &lead),
            "state": "Cancelled",
            "verdict": "gpu.cancelled",
            "costs": [],
            "outputs": [],
            "report": sample_id(0x82),
        });
        res_cancel_pub["report"] = json!({
            "id": sample_id(0x82),
            "order": order,
            "call": "job-end/v/o",
            "args": [],
            "status": "Due",
        });
        let (_, pub_cancel_target, pub_cancel_outcome) =
            classify_placed(&ticket, &order, &binding_cancel, &res_cancel_pub, 1_000).unwrap();
        assert_eq!(pub_cancel_target, CancelTarget::Closed);
        assert_eq!(
            pub_cancel_outcome,
            BuilderOutcome::Cancelled(Some("gpu.stopped".into()))
        );

        // Scheduler give-up (gpu.wait_over) after a prior attempt ended without observed costs -> failed.
        let bound_wait = sample_bound(
            &ticket,
            &order,
            &place,
            &lead,
            json!({"GivenUp": {"why": "gpu.wait_over"}}),
        );
        let binding_wait = verify_bound_order(&bound_wait, &ticket, &order, &place, &lead).unwrap();
        let res_wait = json!({
            "order": {
                "order": order,
                "row": sample_order_row(),
                "state": {"state": {"GivenUp": {"why": "gpu.wait_over"}}, "tries_by_cause": {}, "retry_not_before": null},
                "cancelled": null,
                "placements": [[1, {"machine": sample_id(0x99), "devices": [], "at": 2_000}]],
                "attempts": [[1, {"phase": "Ended", "machine": sample_id(0x99), "started_at": 2_100, "end": {"cause": "gpu.lost", "occupied_ms": 50, "exit": null, "checkpoint": null}, "unconfirmed_since": null}]],
                "outputs": [],
            },
            "costs": [],
            "result": null,
            "report": null,
            "unread": false,
        });
        let (_, wait_target, wait_outcome) =
            classify_placed(&ticket, &order, &binding_wait, &res_wait, 1_000).unwrap();
        assert_eq!(wait_target, CancelTarget::Closed);
        assert_eq!(wait_outcome, BuilderOutcome::Failed("gpu.wait_over".into()));
    }

    #[test]
    fn binding_and_publication_mismatches_fail_closed() {
        let place = sample_place();
        let other_place = json!({
            "world": sample_id(0xee),
            "facet": "Whole",
            "relationship": "Whole",
            "project": "Whole",
        });
        let lead = sample_id(0x01);
        let other_lead = sample_id(0x09);
        let ticket = sample_id(0x02);
        let order = sample_id(0x03);
        let handle = sample_id(0x71);
        let report_id = sample_id(0x72);

        let bound = sample_bound(&ticket, &order, &place, &lead, json!("Done"));
        assert!(verify_bound_order(&bound, &sample_id(0x99), &order, &place, &lead).is_none());
        assert!(verify_bound_order(&bound, &ticket, &sample_id(0x99), &place, &lead).is_none());
        assert!(verify_bound_order(&bound, &ticket, &order, &other_place, &lead).is_none());
        assert!(verify_bound_order(&bound, &ticket, &order, &place, &other_lead).is_none());

        let mut wrong_recipient = bound.clone();
        wrong_recipient["ticket"]["recipient"] = json!(other_lead);
        assert!(verify_bound_order(&wrong_recipient, &ticket, &order, &place, &lead).is_none());

        let mut wrong_assignment = bound.clone();
        wrong_assignment["ticket"]["assignment"]["given"] = json!(sample_id(0x98));
        assert!(verify_bound_order(&wrong_assignment, &ticket, &order, &place, &lead).is_none());

        let mut wrong_output_to = bound.clone();
        wrong_output_to["order"]["row"]["output_to"] = json!(sample_id(0x97));
        assert!(verify_bound_order(&wrong_output_to, &ticket, &order, &place, &lead).is_none());

        let mut wrong_workload = bound.clone();
        wrong_workload["ticket"]["order"]["workload"] = json!(sample_id(0x96));
        assert!(verify_bound_order(&wrong_workload, &ticket, &order, &place, &lead).is_none());

        let binding = verify_bound_order(&bound, &ticket, &order, &place, &lead).unwrap();

        let half_published = json!({
            "order": {
                "order": order,
                "row": sample_order_row(),
                "state": {"state": "Done", "tries_by_cause": {}, "retry_not_before": null},
                "cancelled": null,
                "placements": [],
                "attempts": [],
                "outputs": [],
            },
            "costs": [],
            "result": {
                "handle": handle,
                "order": order,
                "target": sample_return_path(&place, &lead),
                "state": "Done",
                "verdict": "PASS",
                "costs": [],
                "outputs": [],
                "report": report_id,
            },
            "report": null,
            "unread": true,
        });
        assert!(classify_placed(&ticket, &order, &binding, &half_published, 1_000).is_none());

        let mut wrong_report = half_published.clone();
        wrong_report["report"] = json!({
            "id": sample_id(0x73),
            "order": order,
            "call": "job-end/x/y",
            "args": [],
            "status": "Due",
        });
        assert!(classify_placed(&ticket, &order, &binding, &wrong_report, 1_000).is_none());

        let mut wrong_target = half_published;
        wrong_target["result"]["target"] = sample_return_path(&place, &other_lead);
        wrong_target["report"] = json!({
            "id": report_id,
            "order": order,
            "call": "job-end/x/y",
            "args": [],
            "status": "Due",
        });
        assert!(classify_placed(&ticket, &order, &binding, &wrong_target, 1_000).is_none());
    }
}
