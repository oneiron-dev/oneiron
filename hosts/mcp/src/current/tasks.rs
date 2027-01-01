//! MCP Tasks add-on (`io.modelcontextprotocol/tasks`) for durable `program.run` and bound
//! builder (`gpu.order.authorize`) tasks.
//!
//! Locators identify work and confer no authority. Every operation re-reads its exact
//! receipt or ticket as the current proved person at the fixed place. Missing, revoked,
//! cross-seat and wrong-place requests all return the same `Task not found` error.

use super::{
    Group, LEAD_DEFAULTS_KEY, Refusal, Replies, Request, SETTING_READ_VERB, Server, builder,
    format_moment, granted_here, is_lower_hex, kind,
};
use crate::{
    CallArguments, CallParams, arguments_text, names_of, parse_call_arguments, strip_untrusted_as,
};
use serde_json::{Map, Value, json};

/// Extension identifier published in `ext-tasks-2026-07-28`.
pub(super) const EXTENSION: &str = "io.modelcontextprotocol/tasks";

const GET: &str = "tasks/get";
const UPDATE: &str = "tasks/update";
const CANCEL: &str = "tasks/cancel";

const VERSION: &str = "v1";
const ADAPTER: &str = "program-run";
const PLACE_DOMAIN: &str = "oneiron host-mcp 2026-07-28 task place v1";
const LOCATOR_CHECK_DOMAIN: &str = "oneiron host-mcp 2026-07-28 task locator v1";
pub(super) const PLACE_HEX: usize = 32;
const CREATED_HEX: usize = 16;
pub(super) const CHECK_HEX: usize = 16;

const RUN_VERB: &str = "program.run";
const STOP_VERB: &str = "program.stop";
const RUN_TOOL: &str = "program_run";
const RECEIPTS_VERB: &str = "program.receipts";
const AUTHORIZE_TOOL: &str = "gpu_order_authorize";
const CANCEL_VERB: &str = "gpu.order.cancel";
const CANCEL_WHY: &str = "gpu.stopped";
const GATE_SEND_FAILED: &str = "gate.send_failed";
const MACHINE_WORD_PROOF: &str = "proved by the machine's word";

const MISSING_TASK: &str = "Task not found";
const UNSOLICITED_INPUT: &str = "task is not awaiting input: unsolicited input rejected";

/// The task methods (`tasks/get`, `tasks/update`, `tasks/cancel`). None is in `fresh`: an
/// envelope-less message naming one stays a legacy message.
pub(super) const GROUP: Group = Group {
    methods: &[GET, UPDATE, CANCEL],
    fresh: &[],
    extension: Some(EXTENSION),
    answer,
};

enum Provider {
    Program,
    Builder,
}

impl Provider {
    fn check_call(&self, server: &Server, call: &CallParams, place: &Value) -> Option<()> {
        let raw = call.arguments.as_deref()?.get();
        if raw.trim() == "null" {
            return None;
        }
        let text = arguments_text(raw);
        let arguments = match self {
            Self::Program => serde_json::from_str::<CallArguments>(&text).ok()?,
            Self::Builder => parse_call_arguments(&call.name, strip_untrusted_as(text)).ok()?,
        };
        if let Some(given) = arguments.place.as_deref()
            && &serde_json::from_str::<Value>(given.get()).ok()? != place
        {
            return None;
        }
        let name = match arguments.call.as_ref() {
            Some(value) => server.call_name(value).ok()?,
            None => None,
        };
        (name.is_some() || matches!(self, Self::Builder)).then_some(())
    }

    fn verb(&self) -> &'static str {
        match self {
            Self::Program => RUN_VERB,
            Self::Builder => builder::AUTHORIZE_VERB,
        }
    }
}

pub(super) struct PreparedTask {
    provider: Provider,
    place: Value,
    poll_ms: Option<u64>,
}

/// Eligibility must be known before the single dispatch. A durable run requires a named
/// call and catalogue cadence. Builder tickets are durable even without either.
pub(super) fn prepare(
    server: &Server,
    request: &Request,
    call: &CallParams,
) -> Option<PreparedTask> {
    if !request.declares(EXTENSION) {
        return None;
    }
    let provider = match call.name.as_str() {
        RUN_VERB | RUN_TOOL => Provider::Program,
        builder::AUTHORIZE_VERB | AUTHORIZE_TOOL => Provider::Builder,
        _ => return None,
    };
    server.key.as_ref()?;
    let place = fixed_place(server)?;
    provider.check_call(server, call, &place)?;
    let verbs = server.verbs().ok()?;
    let verb = provider.verb();
    let resolves = if call.name == verb {
        verbs
            .iter()
            .any(|v| v.get("name").and_then(Value::as_str) == Some(verb))
    } else {
        names_of(&verbs).get(&call.name).map(String::as_str) == Some(verb)
    };
    if !resolves {
        return None;
    }
    let poll_ms = match provider {
        Provider::Program if verbs.iter().any(|entry| granted_here(entry, RECEIPTS_VERB)) => {
            Some(read_poll_ms(server)?)
        }
        Provider::Builder if builder::granted(&verbs) => read_poll_ms(server),
        _ => return None,
    };
    Some(PreparedTask {
        provider,
        place,
        poll_ms,
    })
}

/// A missing or inconsistent commitment leaves the ordinary reply intact. Never retry the write.
pub(super) fn wrap(server: &Server, ready: PreparedTask, result: &Value) -> Option<Value> {
    let structured = result.get("structuredContent")?;
    let receipt = structured.get("receipt")?;
    if result.get("isError") != Some(&Value::Bool(false))
        || structured.get("answer")?.as_str()? != "done"
        || receipt.get("verb")?.as_str()? != ready.provider.verb()
        || receipt.get("place")? != &ready.place
    {
        return None;
    }
    let actor = proved_person_actor(receipt)?;
    let output = structured.get("output")?;
    let binding = place_binding(&ready.place);
    let (task_id, task) = match ready.provider {
        Provider::Program => {
            let locator = TaskLocator::new(
                binding,
                output.get("work")?.as_str()?.to_owned(),
                receipt.get("call")?.as_str()?.to_owned(),
                receipt.get("at")?.as_u64()?,
            )?;
            let verified = read_verified_receipt(server, &ready.place, &locator)?;
            if verified.who != actor {
                return None;
            }
            (locator.encode(), Task::Program(locator, verified))
        }
        Provider::Builder => {
            let locator = builder::BuilderLocator::new(binding, output.as_str()?.to_owned())?;
            let verified = builder::read_verified_builder(server, &ready.place, &locator)?;
            if verified.actor != actor {
                return None;
            }
            (locator.encode(), Task::Builder(verified))
        }
    };
    Some(task.details(&task_id, ready.poll_ms))
}

fn answer(server: &Server, _replies: &Replies, request: &Request) -> Result<Value, Refusal> {
    if !request.declares(EXTENSION) {
        return Err(Refusal::Capability(EXTENSION));
    }
    match request.method {
        GET => {
            let id = required_task_id(request.params)?;
            let (_, task) = resolve(server, id)?;
            Ok(task.details(id, read_poll_ms(server)))
        }
        UPDATE => {
            let id = required_task_id(request.params)?;
            require_input_responses(request.params)?;
            // Authorize first, even though neither provider solicits input.
            resolve(server, id)?;
            Err(Refusal::Params(UNSOLICITED_INPUT.into()))
        }
        CANCEL => cancel_task(server, request.params),
        other => Err(Refusal::Method(format!("no method {other}"))),
    }
}

enum Task {
    Program(TaskLocator, VerifiedReceipt),
    Builder(builder::VerifiedBuilder),
}

impl Task {
    fn details(&self, id: &str, poll_ms: Option<u64>) -> Value {
        match self {
            Self::Program(locator, verified) => {
                let created = locator.created_ms;
                let elapsed = match &verified.outcome {
                    RunOutcome::Running => 0,
                    RunOutcome::Ended(ended) => ended.millis,
                    RunOutcome::Failed(_) => verified.millis,
                };
                detailed_task(
                    id,
                    &verified.outcome,
                    created,
                    created.saturating_add(elapsed),
                    poll_ms,
                )
            }
            Self::Builder(verified) => builder::detailed_task(id, verified, poll_ms),
        }
    }
}

fn resolve(server: &Server, id: &str) -> Result<(Value, Task), Refusal> {
    let missing = || Refusal::Params(MISSING_TASK.into());
    server.key.as_ref().ok_or_else(missing)?;
    let place = fixed_place(server).ok_or_else(missing)?;
    let binding = place_binding(&place);
    let task = if let Some(locator) = TaskLocator::decode(id) {
        if locator.place != binding {
            return Err(missing());
        }
        let verified = read_verified_receipt(server, &place, &locator).ok_or_else(missing)?;
        Task::Program(locator, verified)
    } else {
        let locator = builder::BuilderLocator::decode(id).ok_or_else(missing)?;
        if locator.place != binding {
            return Err(missing());
        }
        let verified =
            builder::read_verified_builder(server, &place, &locator).ok_or_else(missing)?;
        Task::Builder(verified)
    };
    Ok((place, task))
}

enum Cancellation<'a> {
    Run(&'a TaskLocator),
    Order(&'a str),
}

fn cancel_task(server: &Server, params: &Map<String, Value>) -> Result<Value, Refusal> {
    let (place, task) = resolve(server, required_task_id(params)?)?;
    let (actor, target) = match &task {
        Task::Program(locator, run) if matches!(run.outcome, RunOutcome::Running) => {
            (&run.who, Cancellation::Run(locator))
        }
        Task::Program(..) => {
            return Err(Refusal::Params(
                "cannot cancel task: program run has already ended".into(),
            ));
        }
        Task::Builder(builder) => (&builder.actor, Cancellation::Order(builder.live_order()?)),
    };
    let (verb, role, args) = match target {
        Cancellation::Run(locator) => (STOP_VERB, "starter", json!(locator.receipt)),
        Cancellation::Order(order) => (
            CANCEL_VERB,
            "lead",
            json!({"order": order, "why": CANCEL_WHY}),
        ),
    };
    let request = json!({"verb": verb, "place": place, "args": args});
    let answer = server
        .ask(&request.to_string())
        .map_err(|e| Refusal::Internal(format!("host.door: {e}")))?;
    if let Some(error) = answer.get("error") {
        return Err(cancel_refusal(verb, error));
    }
    let result = answer
        .get("result")
        .ok_or_else(|| Refusal::Internal(format!("{verb} gave no result")))?;
    if result.get("answer").and_then(Value::as_str) != Some("done") {
        return Err(Refusal::Internal(format!("{verb} did not complete")));
    }
    let receipt = result
        .get("receipt")
        .ok_or_else(|| Refusal::Internal(format!("{verb} gave no receipt")))?;
    if receipt.get("verb").and_then(Value::as_str) != Some(verb)
        || proved_person_actor(receipt) != Some(actor.as_str())
        || receipt.get("place") != Some(&place)
    {
        return Err(Refusal::Internal(format!(
            "{verb} receipt did not match the authorized {role} and place"
        )));
    }
    let output = &result["output"];
    match target {
        Cancellation::Run(locator)
            if output["work"] != locator.work || output["receipt"] != locator.receipt =>
        {
            Err(Refusal::Internal(format!(
                "{verb} output did not match the target run"
            )))
        }
        Cancellation::Order(order) if output["order"].as_str() != Some(order) => Err(
            Refusal::Internal(format!("{verb} output did not match the target order")),
        ),
        _ => Ok(json!({})),
    }
}

fn cancel_refusal(verb: &str, error: &Value) -> Refusal {
    let word = error
        .pointer("/data/word")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let msg = error
        .get("message")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{verb} was refused"));
    match (verb, word) {
        (CANCEL_VERB, "gpu.order_closed") => Refusal::Params(builder::CLOSED_ORDER.into()),
        (CANCEL_VERB, "gpu.no_such_order")
        | (STOP_VERB, "program.no_such_run" | "program.not_the_starter")
        | (_, "gate.no_such_verb") => Refusal::Params(format!("cannot cancel task: {msg}")),
        _ if word.starts_with("grant.") => Refusal::Params(format!("cannot cancel task: {msg}")),
        _ => Refusal::Internal(format!("{verb} was refused: {msg}")),
    }
}

fn required_task_id(params: &Map<String, Value>) -> Result<&str, Refusal> {
    match params.get("taskId") {
        Some(Value::String(id)) => Ok(id.as_str()),
        Some(other) => Err(Refusal::Params(format!(
            "params.taskId is {}: a task id is a text",
            kind(other)
        ))),
        None => Err(Refusal::Params(
            "params.taskId is missing: a task request names its taskId".into(),
        )),
    }
}

fn require_input_responses(params: &Map<String, Value>) -> Result<(), Refusal> {
    match params.get("inputResponses") {
        Some(Value::Object(_)) => Ok(()),
        Some(other) => Err(Refusal::Params(format!(
            "params.inputResponses is {}: inputResponses is an object",
            kind(other)
        ))),
        None => Err(Refusal::Params(
            "params.inputResponses is missing: tasks/update carries inputResponses".into(),
        )),
    }
}

/// Reversible, unambiguous task locator:
/// `v1.program-run.<place_hex>.<receipt_hex>.<work_hex>.<created_hex>.<check_hex>`.
/// Carries `created_ms` as non-authoritative issued-time metadata bound by `check_hex` against
/// tampering; holds no filesystem path, command, result, or secret, and confers zero authority.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TaskLocator {
    place: String,
    work: String,
    receipt: String,
    created_ms: u64,
}

impl TaskLocator {
    fn new(place: String, work: String, receipt: String, created_ms: u64) -> Option<Self> {
        if !is_lower_hex(&place, PLACE_HEX)
            || receipt.is_empty()
            || !receipt.len().is_multiple_of(2)
            || !receipt.bytes().all(|byte| hex_nibble(byte).is_some())
        {
            return None;
        }
        Some(Self {
            place,
            work,
            receipt,
            created_ms,
        })
    }

    fn encode(&self) -> String {
        let check = locator_check(&self.place, &self.receipt, &self.work, self.created_ms);
        format!(
            "{VERSION}.{ADAPTER}.{}.{}.{}.{:016x}.{check}",
            self.place,
            self.receipt,
            hex_encode(self.work.as_bytes()),
            self.created_ms,
        )
    }

    fn decode(task_id: &str) -> Option<Self> {
        let [
            version,
            adapter,
            place,
            receipt,
            work_hex,
            created_hex,
            check,
        ] = split_locator(task_id)?;
        if version != VERSION || adapter != ADAPTER {
            return None;
        }
        let created_ms = parse_created_hex(created_hex)?;
        let work = decode_work_hex(work_hex)?;
        let locator = Self::new(place.to_string(), work, receipt.to_string(), created_ms)?;
        let expected = locator_check(&locator.place, &locator.receipt, &locator.work, created_ms);
        (check == expected).then_some(locator)
    }
}

pub(super) fn split_locator<const N: usize>(task_id: &str) -> Option<[&str; N]> {
    let mut parts = task_id.split('.');
    let mut fields = [""; N];
    for field in &mut fields {
        *field = parts.next()?;
    }
    parts.next().is_none().then_some(fields)
}

fn parse_created_hex(text: &str) -> Option<u64> {
    is_lower_hex(text, CREATED_HEX)
        .then(|| u64::from_str_radix(text, 16).ok())
        .flatten()
}

fn decode_work_hex(work_hex: &str) -> Option<String> {
    let bytes = hex_decode_lower(work_hex)?;
    String::from_utf8(bytes).ok()
}

fn locator_check(place: &str, receipt: &str, work: &str, created_ms: u64) -> String {
    let mut digest = blake3::Hasher::new_derive_key(LOCATOR_CHECK_DOMAIN);
    for field in [place.as_bytes(), receipt.as_bytes(), work.as_bytes()] {
        digest.update(&(field.len() as u64).to_be_bytes());
        digest.update(field);
    }
    digest.update(&created_ms.to_be_bytes());
    digest.finalize().to_hex()[..CHECK_HEX].to_string()
}

/// Safe projection of a verified `program.receipts` row; can only be constructed after live
/// door re-authorization and ownership verification.
struct VerifiedReceipt {
    who: String,
    millis: u64,
    outcome: RunOutcome,
}

enum RunOutcome {
    Running,
    Ended(EndedRun),
    Failed(&'static str),
}

struct EndedRun {
    work: String,
    receipt: String,
    number: u64,
    exit: Option<i64>,
    millis: u64,
    seconds: u64,
    reads: String,
    printed: bool,
    passed: bool,
    commit: Option<String>,
    changed: bool,
    not_started: Option<String>,
}

/// Calls `program.receipts` as the current proved seat at `place`, requiring `done`, matching
/// scope, unique exact `(work, receipt)` row, and `row.who == newly proved actor`.
fn read_verified_receipt(
    server: &Server,
    place: &Value,
    locator: &TaskLocator,
) -> Option<VerifiedReceipt> {
    server.key.as_ref()?;
    let request = json!({
        "verb": RECEIPTS_VERB,
        "place": place,
        "args": locator.work,
    });
    let answer = server.ask(&request.to_string()).ok()?;
    if answer.get("error").is_some() {
        return None;
    }
    let result = answer.get("result")?;
    if result.get("answer").and_then(Value::as_str) != Some("done") {
        return None;
    }
    let door_receipt = result.get("receipt")?;
    let actor = proved_person_actor(door_receipt)?;
    if door_receipt.get("place") != Some(place) {
        return None;
    }
    let _at_ms = door_receipt.get("at").and_then(Value::as_u64)?;
    let rows = result.get("output").and_then(Value::as_array)?;
    let row = unique_receipt_row(rows, &locator.work, &locator.receipt)?;
    if row.get("who").and_then(Value::as_str) != Some(actor) {
        return None;
    }
    let millis = row.get("millis").and_then(Value::as_u64).unwrap_or(0);
    let outcome = parse_outcome(row, &locator.work, &locator.receipt)?;
    Some(VerifiedReceipt {
        who: actor.to_string(),
        millis,
        outcome,
    })
}

fn unique_receipt_row<'a>(rows: &'a [Value], work: &str, receipt: &str) -> Option<&'a Value> {
    let mut matched = rows.iter().filter(|row| {
        row.get("work").and_then(Value::as_str) == Some(work)
            && row.get("receipt").and_then(Value::as_str) == Some(receipt)
    });
    let first = matched.next()?;
    matched.next().is_none().then_some(first)
}

fn parse_outcome(row: &Value, work: &str, receipt: &str) -> Option<RunOutcome> {
    match row.get("state").and_then(Value::as_str)? {
        "Running" => Some(RunOutcome::Running),
        "Cut" => Some(RunOutcome::Failed("program run cut before completion")),
        "Stopped" => Some(RunOutcome::Failed("program run stopped")),
        "Ended" => parse_ended(row, work, receipt),
        _ => None,
    }
}

fn parse_ended(row: &Value, work: &str, receipt: &str) -> Option<RunOutcome> {
    let not_started = row
        .get("not_started")
        .and_then(Value::as_str)
        .map(str::to_string);
    if not_started.as_deref() == Some(GATE_SEND_FAILED) {
        return Some(RunOutcome::Failed(
            "program run failed: transport send failed (gate.send_failed)",
        ));
    }
    let number = row.get("number").and_then(Value::as_u64)?;
    let exit = match row.get("exit") {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.as_i64()?),
    };
    let millis = row.get("millis").and_then(Value::as_u64).unwrap_or(0);
    let seconds = row
        .get("seconds")
        .and_then(Value::as_u64)
        .unwrap_or(millis / 1_000);
    let reads = row.get("reads").and_then(Value::as_str)?.to_string();
    let printed = row.get("printed").and_then(Value::as_bool)?;
    let passed = row.get("passed").and_then(Value::as_bool)?;
    let commit = row
        .get("commit")
        .and_then(Value::as_str)
        .map(str::to_string);
    let changed = row.get("changed").and_then(Value::as_bool).unwrap_or(false);
    Some(RunOutcome::Ended(EndedRun {
        work: work.to_string(),
        receipt: receipt.to_string(),
        number,
        exit,
        millis,
        seconds,
        reads,
        printed,
        passed,
        commit,
        changed,
        not_started,
    }))
}

pub(super) enum Status<'a> {
    Working(&'a str),
    Completed(&'a str, Value),
    Failed(String),
    Cancelled(String),
}

impl Status<'_> {
    pub(super) fn details(
        self,
        id: &str,
        created: u64,
        updated: u64,
        poll_ms: Option<u64>,
    ) -> Value {
        let mut task = json!({
            "taskId": id,
            "createdAt": format_moment(created),
            "lastUpdatedAt": format_moment(updated),
            "ttlMs": null,
        });
        if let Some(ms) = poll_ms {
            task["pollIntervalMs"] = json!(ms);
        }
        let (status, message) = match &self {
            Self::Working(msg) => ("working", *msg),
            Self::Completed(msg, _) => ("completed", *msg),
            Self::Failed(msg) => ("failed", msg.as_str()),
            Self::Cancelled(msg) => ("cancelled", msg.as_str()),
        };
        task["status"] = json!(status);
        task["statusMessage"] = json!(message);
        match self {
            Self::Completed(_, result) => task["result"] = result,
            Self::Failed(msg) => task["error"] = json!({"code": -32603, "message": msg}),
            _ => {}
        }
        task
    }
}

fn detailed_task(
    task_id: &str,
    outcome: &RunOutcome,
    created_ms: u64,
    updated_ms: u64,
    poll_ms: Option<u64>,
) -> Value {
    let status = match outcome {
        RunOutcome::Running => Status::Working("program run is running"),
        RunOutcome::Ended(ended) => Status::Completed(&ended.reads, completed_result(ended)),
        RunOutcome::Failed(message) => Status::Failed((*message).to_owned()),
    };
    status.details(task_id, created_ms, updated_ms, poll_ms)
}

/// Safe `CallToolResult` for an ended program run: carries the run reference and outcome only,
/// never stdout, stderr, other tries, paths, commands, or secrets.
fn completed_result(ended: &EndedRun) -> Value {
    let mut summary = Map::new();
    summary.insert("work".into(), json!(ended.work));
    summary.insert("receipt".into(), json!(ended.receipt));
    summary.insert("number".into(), json!(ended.number));
    summary.insert("state".into(), json!("Ended"));
    summary.insert("exit".into(), json!(ended.exit));
    summary.insert("millis".into(), json!(ended.millis));
    summary.insert("seconds".into(), json!(ended.seconds));
    summary.insert("reads".into(), json!(ended.reads));
    summary.insert("printed".into(), json!(ended.printed));
    summary.insert("passed".into(), json!(ended.passed));
    summary.insert("changed".into(), json!(ended.changed));
    if let Some(commit) = &ended.commit {
        summary.insert("commit".into(), json!(commit));
    }
    if let Some(why) = &ended.not_started {
        summary.insert("not_started".into(), json!(why));
    }
    crate::structured_result(Value::Object(summary), !ended.passed)
}

/// Reads `mcp.poll_ms` from the real installed catalogue (`talk.lead.defaults`) as this seat.
/// Never falls back to a hard-coded literal and never enforces a rate limit.
fn read_poll_ms(server: &Server) -> Option<u64> {
    let output = server
        .read_at(SETTING_READ_VERB, json!(LEAD_DEFAULTS_KEY))
        .ok()?;
    let ms = output
        .pointer("/value/Map/mcp/Map/poll_ms/Int")
        .and_then(Value::as_i64)?;
    (ms > 0).then_some(ms as u64)
}

fn fixed_place(server: &Server) -> Option<Value> {
    let raw = server.place.as_deref()?;
    let value: Value = serde_json::from_str(raw).ok()?;
    value.is_object().then_some(value)
}

pub(super) fn place_binding(place: &Value) -> String {
    let text = place.to_string();
    let mut digest = blake3::Hasher::new_derive_key(PLACE_DOMAIN);
    digest.update(text.as_bytes());
    digest.finalize().to_hex()[..PLACE_HEX].to_string()
}

pub(super) fn proved_person_actor(receipt: &Value) -> Option<&str> {
    let proved = receipt.get("proved").and_then(Value::as_str)?;
    if proved.is_empty() || proved == MACHINE_WORD_PROOF {
        return None;
    }
    let actor = receipt.get("actor")?;
    if actor.get("kind").and_then(Value::as_str) != Some("Person") {
        return None;
    }
    actor
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn hex_decode_lower(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(text.len() / 2);
    for pair in text.as_bytes().chunks_exact(2) {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use host_node::forms::Forms;
    use std::path::PathBuf;

    const NO_ADDON_META: &str = concat!(
        r#""_meta":{"io.modelcontextprotocol/protocolVersion":"2026-07-28","#,
        r#""io.modelcontextprotocol/clientCapabilities":{}}"#
    );

    fn server() -> Server {
        Server {
            door: PathBuf::from("/nonexistent/door"),
            key: None,
            folder: None,
            place: Some(r#"{"world":"01aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","facet":"Whole","relationship":"Whole","project":"Whole"}"#.into()),
            forms: Forms::walked(&[]),
        }
    }

    fn ask(server: &Server, line: &str) -> Value {
        serde_json::from_str(&server.answer_within(&Replies::new(0), line).unwrap()).unwrap()
    }

    #[test]
    fn locator_round_trips_and_rejects_tampering() {
        let place = place_binding(&json!({"world": "w1", "facet": "Whole"}));
        let receipt = "01".to_string() + &"ab".repeat(32);
        let created_ms = 1_709_210_096_789;
        let samples = [
            "",
            "work-1",
            "a.b.c/d:e f",
            "01fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210",
            "unicode-λ-日本",
        ];
        for (work, moment) in samples
            .into_iter()
            .zip([0, created_ms, 1, 951_782_400_000, u64::MAX])
        {
            let loc = TaskLocator::new(place.clone(), work.to_string(), receipt.clone(), moment)
                .expect("valid locator");
            let encoded = loc.encode();
            assert_eq!(TaskLocator::decode(&encoded), Some(loc.clone()));
            assert!(!encoded.contains("/tmp/worktree"));
            assert!(!encoded.contains("secret"));
        }

        let valid = TaskLocator::new(place.clone(), "row-7".into(), receipt.clone(), created_ms)
            .unwrap()
            .encode();
        let parts: Vec<&str> = valid.split('.').collect();
        assert_eq!(parts.len(), 7);
        let mut bad_ids = vec![
            valid.replace("v1.", "v2."),
            valid.replace("program-run", "other"),
            valid.to_uppercase(),
            format!("{valid}.extra"),
            valid.trim_end_matches(|_| true).to_string(),
            format!("v1.program-run.{place}.{receipt}.726f77"),
            format!("v1.program-run.{place}.{receipt}.726f77.{created_ms:016x}"),
            format!("v1.program-run.{place}.{receipt}.zz.{created_ms:016x}.0000000000000000"),
            format!("v1.program-run.{place}.{receipt}.a.{created_ms:016x}.0000000000000000"),
            format!("v1.program-run.short.{receipt}.726f77.{created_ms:016x}.0000000000000000"),
            format!("v1.program-run.{place}..726f77.{created_ms:016x}.0000000000000000"),
            format!("v1.program-run.{place}.{receipt}.726f77.1234.0000000000000000"),
        ];
        for idx in 0..parts.len() {
            let mut mutated = parts.clone();
            let mut seg = mutated[idx].to_string();
            let last = seg.pop().unwrap();
            seg.push(if last == '0' { '1' } else { '0' });
            mutated[idx] = &seg;
            bad_ids.push(mutated.join("."));
        }
        for bad in bad_ids {
            assert_eq!(TaskLocator::decode(&bad), None, "must reject {bad:?}");
        }
    }

    #[test]
    fn non_declaring_2026_07_28_gets_identical_32021_for_every_task_id() {
        let s = server();
        let place = place_binding(&fixed_place(&s).unwrap());
        let own = TaskLocator::new(
            place.clone(),
            "w1".into(),
            "01".to_string() + &"11".repeat(32),
            1_700_000_000_000,
        )
        .unwrap()
        .encode();
        let other = TaskLocator::new(
            place,
            "w2".into(),
            "01".to_string() + &"22".repeat(32),
            1_700_000_000_000,
        )
        .unwrap()
        .encode();
        let bogus = "not-a-task-id";

        for (method, extra) in [
            ("tasks/get", ""),
            ("tasks/update", r#","inputResponses":{}"#),
            ("tasks/cancel", ""),
        ] {
            let answers: Vec<Value> = [own.as_str(), other.as_str(), bogus]
                .into_iter()
                .map(|id| {
                    let line = format!(
                        r#"{{"jsonrpc":"2.0","id":9,"method":"{method}","params":{{"taskId":"{id}"{extra},{NO_ADDON_META}}}}}"#
                    );
                    ask(&s, &line)
                })
                .collect();
            assert_eq!(
                answers[0]["error"]["code"], -32021,
                "{method}: {}",
                answers[0]
            );
            assert_eq!(
                answers[0]["error"]["data"]["requiredCapabilities"]["extensions"][EXTENSION],
                json!({})
            );
            assert!(
                answers[0]["error"]["message"]
                    .as_str()
                    .is_some_and(|m| m.contains(EXTENSION)),
                "{}",
                answers[0]
            );
            assert_eq!(answers[0], answers[1], "{method}: own vs other");
            assert_eq!(answers[0], answers[2], "{method}: own vs bogus");
        }
    }

    #[test]
    fn cancel_task_dispatches_program_stop_and_rejects_non_running_or_mismatched_receipt() {
        use proofs_host::Machine;
        use proofs_host::seats::{at_a_door, id};

        let place = fixed_place(&server()).unwrap();
        let binding = place_binding(&place);
        let locator = TaskLocator::new(binding, "work".into(), "0111".into(), 1).unwrap();
        let params = json!({"taskId": locator.encode()});
        let receipt = |verb: &str| {
            json!({"verb": verb, "place": place, "at": 1, "proved": "by key",
                "actor": {"kind": "Person", "id": "starter"}})
        };
        let stopped = json!({"result": {
            "answer": "done", "receipt": receipt("program.stop"),
            "output": {"work": "work", "receipt": "0111"}
        }});
        let cancel = |state: &str, stop: &Value| {
            let mut calls = Vec::new();
            let answer = |request: &Value| {
                match request["method"].as_str()? {
                    "beat" => return Some(json!({})),
                    "challenge" => {
                        return Some(json!({"result": {"challenge": {
                            "vault": null, "machine": id("door"), "nonce": vec![7u8; 32], "at": 1
                        }}}));
                    }
                    "call" => (),
                    _ => return None,
                }
                let p = &request["params"];
                calls.push(json!([p["verb"], p["place"], p["args"]]));
                if p["verb"] == "program.stop" {
                    return Some(stop.clone());
                }
                Some(json!({"result": {
                    "answer": "done", "receipt": receipt("program.receipts"),
                    "output": [{"work": "work", "receipt": "0111", "who": "starter",
                        "state": state, "number": 1, "exit": 0, "reads": "passed",
                        "printed": true, "passed": true}]
                }}))
            };
            let reply = at_a_door(Machine::new().folder(), answer, |door| {
                let s = Server {
                    door: door.to_owned(),
                    key: Some(crate::OwnKey::in_memory()),
                    ..server()
                };
                cancel_task(&s, params.as_object().unwrap()).map_err(Refusal::error)
            });
            let mut expected = vec![json!(["program.receipts", place, "work"])];
            if state == "Running" {
                expected.push(json!(["program.stop", place, "0111"]));
            }
            assert_eq!(calls, expected, "{state}: {reply:?}");
            reply
        };

        assert_eq!(cancel("Running", &stopped), Ok(json!({})));
        for state in ["Ended", "Stopped", "Cut"] {
            let error = cancel(state, &stopped).unwrap_err();
            assert_eq!(error["code"], -32602);
            assert_eq!(
                error["message"],
                "cannot cancel task: program run has already ended"
            );
        }
        for field in [
            "/receipt/actor/id",
            "/receipt/place",
            "/receipt/verb",
            "/output/work",
            "/output/receipt",
            "/answer",
        ] {
            let mut wrong = stopped.clone();
            *wrong["result"].pointer_mut(field).unwrap() = json!("other");
            let error = cancel("Running", &wrong).unwrap_err();
            assert_eq!(error["code"], -32603, "{field}: {error}");
        }
        for (word, code) in [
            ("grant.missing_power", -32602),
            ("program.no_such_run", -32602),
            ("program.not_the_starter", -32602),
            ("gate.no_such_verb", -32602),
            ("gate.send_failed", -32603),
        ] {
            let refused = json!({"error": {"data": {"word": word}, "message": "denied"}});
            let error = cancel("Running", &refused).unwrap_err();
            assert_eq!(error["code"], code, "{word}: {error}");
        }
    }

    #[test]
    fn outcome_mapping_enforces_status_shapes_and_hides_stdout_and_secrets() {
        let tid = "v1.program-run.00000000000000000000000000000000.0111.77";

        let working = detailed_task(tid, &RunOutcome::Running, 1_000, 1_000, Some(5_000));
        assert_eq!(working["status"], "working");
        assert_eq!(working["ttlMs"], Value::Null);
        assert_eq!(working["pollIntervalMs"], 5_000);
        for forbidden in [
            "result",
            "error",
            "content",
            "structuredContent",
            "isError",
            "outcome",
        ] {
            assert!(working.get(forbidden).is_none(), "forbidden {forbidden}");
        }

        let raw_ended = json!({
            "work": "w1",
            "receipt": "0111",
            "number": 2,
            "state": "Ended",
            "exit": 7,
            "millis": 321,
            "seconds": 0,
            "reads": "exited 7",
            "printed": false,
            "passed": false,
            "changed": false,
            "last_lines": ["TOP_SECRET_STDOUT"],
            "last_error_lines": ["TOP_SECRET_STDERR"],
            "last": "TOP_SECRET_LAST",
            "differs": {"line": 1, "expected": "ok", "printed": "TOP_SECRET_DIFF"},
            "worktree": "/secret/path/wt",
            "command": "echo TOP_SECRET_CMD",
        });
        let ended = parse_outcome(&raw_ended, "w1", "0111").expect("ended");
        let completed = detailed_task(tid, &ended, 1_000, 1_321, Some(2_500));
        assert_eq!(completed["status"], "completed");
        assert_eq!(completed["result"]["isError"], true);
        assert_eq!(completed["result"]["structuredContent"]["exit"], 7);
        assert_eq!(
            completed["result"]["structuredContent"]["reads"],
            "exited 7"
        );
        let text = completed.to_string();
        for hidden in [
            "TOP_SECRET_STDOUT",
            "TOP_SECRET_STDERR",
            "TOP_SECRET_LAST",
            "TOP_SECRET_DIFF",
            "/secret/path/wt",
            "TOP_SECRET_CMD",
        ] {
            assert!(!text.contains(hidden), "leaked {hidden} in {text}");
        }

        let send_failed = json!({
            "work": "w1",
            "receipt": "0111",
            "number": 1,
            "state": "Ended",
            "exit": null,
            "millis": 0,
            "seconds": 0,
            "reads": "not started",
            "not_started": "gate.send_failed",
            "printed": false,
            "passed": false,
        });
        let failed = detailed_task(
            tid,
            &parse_outcome(&send_failed, "w1", "0111").unwrap(),
            1_000,
            1_000,
            None,
        );
        assert_eq!(failed["status"], "failed");
        assert_eq!(failed["error"]["code"], -32603);
        assert!(failed.get("result").is_none());

        let cut = detailed_task(
            tid,
            &parse_outcome(&json!({"state": "Cut"}), "w1", "0111").unwrap(),
            1_000,
            1_000,
            None,
        );
        assert_eq!(cut["status"], "failed");
        assert_eq!(cut["error"]["code"], -32603);
        assert!(cut.get("result").is_none());
    }
}
