//! One-form elicitation for missing audited facts in revision `2026-07-28` (row
//! `mcp-one-form-for-missing-facts`).
//!
//! Only a form-capable `2026-07-28` `tools/call` (`clientCapabilities.elicitation.form` object)
//! targeting `tasks.create` on the full projection with missing audited required fields (`line`,
//! `watch`, in that order), all other required fields present, valid existing values, no unknown
//! fields, and a live Grant at the effective place returns an `InputRequiredResult` with one
//! `elicitation/create` form in `inputRequests` and a recomputed `requestState` correlation
//! carrier. Incomplete writes are never dispatched.
//!
//! A same-call retry with `requestState` and `inputResponses` re-verifies the live form, Grants,
//! and recomputed correlation carrier before filling only the exact missing holes and dispatching
//! through the ordinary keyed Gate path. Decline and cancel stop cleanly without effect; forged,
//! mismatched, excess, partial, or mistyped answers are rejected without effect.

use super::{
    CAPABILITIES_KEY, Refusal, Replies, Request, Server, framed, framed_error, hash_part,
    path_bytes,
};
use crate::pages::Pages;
use crate::{
    CallArguments, CallParams, LIST_VERBS, RECEIPT_FIELD, VIEW_FIELD, args_text, kind, names_of,
    sent_width,
};
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};

const TASKS_CREATE_VERB: &str = "tasks.create";
const TASKS_CREATE_TOOL: &str = "tasks_create";
const INPUT_REQUEST_KEY: &str = "missing_facts";
const REQUEST_STATE_PREFIX: &str = "form1.";
const REQUEST_STATE_DOMAIN: &str = "oneiron host-mcp 2026-07-28 form request state v1";
const RESULT_TYPE_INPUT_REQUIRED: &str = "input_required";
const ID_HEX_LEN: usize = 66;
const ID_BYTE_LEN: usize = 33;
const ID_RULE_VERSION: u8 = 1;

/// Audited non-secret fact holes for `tasks.create`, in required presentation order.
const AUDITED_HOLES: [(&str, &str); 2] = [("line", "string"), ("watch", "boolean")];

/// Outcome of form admission or same-call retry handling before ordinary tool dispatch.
pub(super) enum Decision {
    Ordinary,
    Reply(Value),
    Dispatch(CallParams),
}

/// Whether `request` carries either MRTR continuation parameter (`requestState` or
/// `inputResponses`).
pub(super) fn has_round_trip(request: &Request) -> bool {
    request.params.contains_key("requestState") || request.params.contains_key("inputResponses")
}

/// Evaluates a `2026-07-28` `tools/call` for one-form admission or same-call retry completion.
pub(super) fn handle(
    server: &Server,
    pages: &Pages,
    request: &Request,
    call: &CallParams,
) -> Result<Decision, Refusal> {
    if has_round_trip(request) {
        handle_retry(server, pages, request, call)
    } else {
        handle_initial(server, pages, request, call)
    }
}

/// Whether `request` declares `clientCapabilities.elicitation.form` as a JSON object.
fn form_capable(request: &Request) -> bool {
    request
        .params
        .get("_meta")
        .and_then(|meta| meta.get(CAPABILITIES_KEY))
        .and_then(|caps| caps.get("elicitation"))
        .and_then(|elicit| elicit.get("form"))
        .is_some_and(Value::is_object)
}

/// Handles an initial `tools/call` without `requestState`/`inputResponses`.
/// Any ineligible call falls back to [`Decision::Ordinary`] without changing ordinary bytes.
fn handle_initial(
    server: &Server,
    pages: &Pages,
    request: &Request,
    call: &CallParams,
) -> Result<Decision, Refusal> {
    if !form_capable(request) || !is_tasks_create_name(&call.name) {
        return Ok(Decision::Ordinary);
    }
    let Some(parsed) = parse_call(server, call) else {
        return Ok(Decision::Ordinary);
    };
    if AUDITED_HOLES
        .iter()
        .all(|(field, _)| parsed.args.get(*field).is_some())
    {
        return Ok(Decision::Ordinary);
    }
    let VerbsRead::Done(verbs) = list_verbs_at(server, parsed.effective_place.as_ref()) else {
        return Ok(Decision::Ordinary);
    };
    let Some(form) = inspect_form(server, pages.replies, &call.name, &verbs, &parsed.args) else {
        return Ok(Decision::Ordinary);
    };
    if !form.granted {
        return Ok(Decision::Ordinary);
    }
    let state = request_state(server, &call.name, &parsed, &form);
    let result = input_required_result(state, &form.holes);
    check_budget(request.id, pages.replies.budget, result).map(Decision::Reply)
}

/// Handles a same-call retry carrying `requestState` and/or `inputResponses`.
/// Never falls through to unverified dispatch; every failure rejects without effect.
fn handle_retry(
    server: &Server,
    pages: &Pages,
    request: &Request,
    call: &CallParams,
) -> Result<Decision, Refusal> {
    if !form_capable(request) {
        return Err(Refusal::Params(
            "tools/call with requestState or inputResponses requires clientCapabilities.elicitation.form".into(),
        ));
    }
    let provided_state = require_request_state(request.params)?;
    let action = parse_input_responses(request.params)?;
    if !is_tasks_create_name(&call.name) {
        return Err(Refusal::Params(format!(
            "tool {} does not accept form inputResponses",
            call.name
        )));
    }
    let parsed = parse_call(server, call).ok_or_else(|| {
        Refusal::Params("params.arguments is not eligible for form completion".into())
    })?;
    let refused = |word: &str, why: &str| {
        pages
            .refused_word(request.id, word, why)
            .map_err(Refusal::of)
            .map(Decision::Reply)
    };
    let verbs = match list_verbs_at(server, parsed.effective_place.as_ref()) {
        VerbsRead::Done(verbs) => verbs,
        VerbsRead::DoorRefused {
            code: -32602,
            message,
        } => return Err(Refusal::Params(message)),
        VerbsRead::DoorRefused { message, .. } => {
            return refused("mcp.form.not_granted", &message);
        }
        VerbsRead::NotReleased => {
            return Err(Refusal::Internal(
                "pack.list_verbs did not return a released done answer".into(),
            ));
        }
        VerbsRead::Transport(message) => return Err(Refusal::Internal(message)),
    };
    let form = inspect_form(server, pages.replies, &call.name, &verbs, &parsed.args)
        .ok_or_else(|| Refusal::Params("request is not eligible for form completion".into()))?;
    let expected_state = request_state(server, &call.name, &parsed, &form);
    if provided_state != expected_state {
        return Err(Refusal::Params(
            "requestState does not match this request".into(),
        ));
    }
    if !form.granted {
        return refused(
            "mcp.form.not_granted",
            "tasks.create is not granted at this place",
        );
    }
    match action {
        ElicitAction::Decline => refused(
            "mcp.form.declined",
            "tasks.create declined: no task was created",
        ),
        ElicitAction::Cancel => refused(
            "mcp.form.cancelled",
            "tasks.create cancelled: no task was created",
        ),
        ElicitAction::Accept(content) => {
            apply_answers(parsed, form, content).map(Decision::Dispatch)
        }
    }
}

fn is_tasks_create_name(name: &str) -> bool {
    matches!(name, TASKS_CREATE_TOOL | TASKS_CREATE_VERB)
}

fn require_request_state(params: &Map<String, Value>) -> Result<&str, Refusal> {
    match params.get("requestState") {
        Some(Value::String(state)) if !state.is_empty() => Ok(state.as_str()),
        Some(Value::String(_)) => Err(Refusal::Params(
            "params.requestState must be a non-empty string".into(),
        )),
        Some(other) => Err(Refusal::Params(format!(
            "params.requestState is {}: requestState is a string",
            kind(other)
        ))),
        None => Err(Refusal::Params(
            "params.requestState is missing: inputResponses requires requestState".into(),
        )),
    }
}

enum ElicitAction<'a> {
    Accept(&'a Map<String, Value>),
    Decline,
    Cancel,
}

fn parse_input_responses(params: &Map<String, Value>) -> Result<ElicitAction<'_>, Refusal> {
    let responses = match params.get("inputResponses") {
        Some(Value::Object(map)) => map,
        Some(other) => {
            return Err(Refusal::Params(format!(
                "params.inputResponses is {}: inputResponses is an object",
                kind(other)
            )));
        }
        None => {
            return Err(Refusal::Params(
                "params.inputResponses is missing: requestState requires inputResponses".into(),
            ));
        }
    };
    if responses.len() != 1 {
        return Err(Refusal::Params(
            "params.inputResponses must hold exactly one form response".into(),
        ));
    }
    let Some(entry) = responses.get(INPUT_REQUEST_KEY) else {
        return Err(Refusal::Params(
            "params.inputResponses does not match the requested form key".into(),
        ));
    };
    let Value::Object(elicit) = entry else {
        return Err(Refusal::Params(format!(
            "inputResponses.{INPUT_REQUEST_KEY} is {}: expected an object",
            kind(entry)
        )));
    };
    for (key, value) in elicit {
        match key.as_str() {
            "action" | "content" => {}
            "_meta" if value.is_object() => {}
            "_meta" => {
                return Err(Refusal::Params(format!(
                    "inputResponses.{INPUT_REQUEST_KEY}._meta is {}: expected an object",
                    kind(value)
                )));
            }
            _ => {
                return Err(Refusal::Params(format!(
                    "inputResponses.{INPUT_REQUEST_KEY} has unknown field {key:?}"
                )));
            }
        }
    }
    let action = match elicit.get("action") {
        Some(Value::String(action)) => action.as_str(),
        Some(other) => {
            return Err(Refusal::Params(format!(
                "inputResponses.{INPUT_REQUEST_KEY}.action is {}: expected a string",
                kind(other)
            )));
        }
        None => {
            return Err(Refusal::Params(
                "inputResponses entry is missing action".into(),
            ));
        }
    };
    match action {
        "accept" => match elicit.get("content") {
            Some(Value::Object(content)) => Ok(ElicitAction::Accept(content)),
            Some(other) => Err(Refusal::Params(format!(
                "inputResponses.{INPUT_REQUEST_KEY}.content is {}: accept requires an object",
                kind(other)
            ))),
            None => Err(Refusal::Params(
                "inputResponses accept action requires content".into(),
            )),
        },
        "decline" => match elicit.get("content") {
            None | Some(Value::Null) => Ok(ElicitAction::Decline),
            Some(_) => Err(Refusal::Params(
                "inputResponses decline action must not carry content".into(),
            )),
        },
        "cancel" => match elicit.get("content") {
            None | Some(Value::Null) => Ok(ElicitAction::Cancel),
            Some(_) => Err(Refusal::Params(
                "inputResponses cancel action must not carry content".into(),
            )),
        },
        other => Err(Refusal::Params(format!(
            "inputResponses action {other:?} must be accept, decline, or cancel"
        ))),
    }
}

struct ParsedCall {
    args: Value,
    effect_bytes: Vec<u8>,
    explicit_place: Option<Value>,
    effective_place: Option<Value>,
    raw_call: Option<Value>,
    call_key: Option<String>,
    /// The view the completed call's reply has, as this call names it. It is not of the effect the state binds.
    view: Option<Value>,
    /// The receipt that reply has. No more of the effect than the view is.
    receipt: Option<Value>,
}

fn parse_call(server: &Server, call: &CallParams) -> Option<ParsedCall> {
    let raw = call.arguments.as_deref()?;
    let Value::Object(top) = serde_json::from_str::<Value>(raw.get()).ok()? else {
        return None;
    };
    if top.keys().any(|key| {
        !matches!(
            key.as_str(),
            "args" | "place" | "call" | VIEW_FIELD | RECEIPT_FIELD
        )
    }) {
        return None;
    }
    let parsed: CallArguments = serde_json::from_str(raw.get()).ok()?;
    let call_key = parsed
        .call
        .as_ref()
        .map(|given| server.call_name(given))
        .transpose()
        .ok()?
        .flatten();
    let explicit_place = match parsed.place.as_deref() {
        Some(place) => Some(serde_json::from_str::<Value>(place.get()).ok()?),
        None => None,
    };
    let effective_place = match &explicit_place {
        Some(Value::Null) => None,
        Some(place) => Some(place.clone()),
        None => match server.place.as_deref() {
            Some(place) => {
                let value = serde_json::from_str::<Value>(place).ok()?;
                (!value.is_null()).then_some(value)
            }
            None => None,
        },
    };
    let args_raw = parsed.args.as_deref()?;
    let unwrapped = args_text(args_raw.get());
    let args @ Value::Object(_) = serde_json::from_str(&unwrapped).ok()? else {
        return None;
    };
    let effect_bytes = args_raw.get().as_bytes().to_vec();
    Some(ParsedCall {
        args,
        effect_bytes,
        explicit_place,
        effective_place,
        raw_call: parsed.call,
        call_key,
        view: parsed.view,
        receipt: parsed.receipt,
    })
}

enum VerbsRead {
    Done(Vec<Value>),
    DoorRefused { code: i64, message: String },
    NotReleased,
    Transport(String),
}

fn list_verbs_at(server: &Server, effective_place: Option<&Value>) -> VerbsRead {
    let place = effective_place
        .map(|place| format!(",\"place\":{place}"))
        .unwrap_or_default();
    let request = format!("{{\"verb\":{}{place},\"args\":null}}", json!(LIST_VERBS));
    let mut answer = match server.ask(&request) {
        Ok(answer) => answer,
        Err(e) => return VerbsRead::Transport(format!("host.door: {e}")),
    };
    if let Some(error) = answer.get("error") {
        let code = error.get("code").and_then(Value::as_i64).unwrap_or(-32603);
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("the door gave no answer")
            .to_string();
        return VerbsRead::DoorRefused { code, message };
    }
    if answer.pointer("/result/answer").and_then(Value::as_str) != Some("done") {
        return VerbsRead::NotReleased;
    }
    match answer
        .pointer_mut("/result/output")
        .and_then(|output| crate::checked_verbs(output.take()))
    {
        Some(verbs) => VerbsRead::Done(verbs),
        None => VerbsRead::NotReleased,
    }
}

struct PreparedForm {
    verb: String,
    form_name: String,
    schema: Value,
    granted: bool,
    holes: Vec<(&'static str, &'static str)>,
}

fn inspect_form(
    server: &Server,
    replies: &Replies,
    call_name: &str,
    verbs: &[Value],
    args: &Value,
) -> Option<PreparedForm> {
    let codemode = verbs.iter().any(|v| {
        v["name"]
            .as_str()
            .is_some_and(|name| name.starts_with("codemode."))
    });
    if codemode && !replies.has_exposed_tools() {
        return None;
    }
    let resolved = if call_name.contains('.') {
        call_name.to_string()
    } else {
        names_of(verbs).get(call_name)?.clone()
    };
    if resolved != TASKS_CREATE_VERB {
        return None;
    }
    let entry = verbs
        .iter()
        .find(|v| v.get("name").and_then(Value::as_str) == Some(TASKS_CREATE_VERB))?;
    if !entry.get("not_here").is_none_or(Value::is_null) {
        return None;
    }
    let granted = entry.get("granted") == Some(&Value::Bool(true));
    let form_str = entry.get("input").and_then(Value::as_str)?;
    let form_id = host_node::forms::form_name(form_str)?;
    let schema = server.forms.schema(&form_id)?;
    if schema.get("type").and_then(Value::as_str) != Some("object") {
        return None;
    }
    let props = schema.get("properties").and_then(Value::as_object)?;
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)?
        .iter()
        .map(Value::as_str)
        .collect::<Option<_>>()?;
    let args_map = args.as_object()?;
    if host_node::wants::stray(args, &schema).is_some() {
        return None;
    }
    for req in &required {
        if !args_map.contains_key(*req) && !AUDITED_HOLES.iter().any(|(name, _)| name == req) {
            return None;
        }
    }
    let mut holes = Vec::new();
    for &(name, expected_type) in &AUDITED_HOLES {
        if !required.contains(&name) || args_map.contains_key(name) {
            continue;
        }
        let prop = props.get(name)?;
        if prop.get("type").and_then(Value::as_str) != Some(expected_type) {
            return None;
        }
        holes.push((name, expected_type));
    }
    if holes.is_empty() {
        return None;
    }
    for (field, value) in args_map {
        let field_schema = props.get(field)?;
        if !valid_field(field, value, field_schema) {
            return None;
        }
    }
    Some(PreparedForm {
        verb: resolved,
        form_name: form_str.to_owned(),
        schema,
        granted,
        holes,
    })
}

fn apply_answers(
    parsed: ParsedCall,
    form: PreparedForm,
    content: &Map<String, Value>,
) -> Result<CallParams, Refusal> {
    if content.len() != form.holes.len() {
        return Err(Refusal::Params(
            "inputResponses content must provide exactly the requested fields".into(),
        ));
    }
    let props = form
        .schema
        .get("properties")
        .and_then(Value::as_object)
        .ok_or_else(|| Refusal::Internal("walked form lacks properties".into()))?;
    let mut merged = parsed.args;
    for &(hole_name, expected_type) in &form.holes {
        let Some(value) = content.get(hole_name) else {
            return Err(Refusal::Params(format!(
                "inputResponses content is missing required field {hole_name:?}"
            )));
        };
        let type_ok = match expected_type {
            "string" => value.is_string(),
            "boolean" => value.is_boolean(),
            _ => false,
        };
        let Some(field_schema) = props.get(hole_name) else {
            return Err(Refusal::Internal("walked form lacks hole schema".into()));
        };
        if !type_ok || !valid_field(hole_name, value, field_schema) {
            return Err(Refusal::Params(format!(
                "inputResponses field {hole_name:?} is {}: expected {expected_type}",
                kind(value)
            )));
        }
        merged[hole_name] = value.clone();
    }
    if host_node::wants::stray(&merged, &form.schema).is_some() {
        return Err(Refusal::Params(
            "completed arguments contain an unknown field".into(),
        ));
    }
    let mut envelope = Map::new();
    envelope.insert("args".into(), merged);
    for (key, value) in [
        ("place", parsed.explicit_place),
        ("call", parsed.raw_call),
        (VIEW_FIELD, parsed.view),
        (RECEIPT_FIELD, parsed.receipt),
    ] {
        if let Some(value) = value {
            envelope.insert(key.into(), value);
        }
    }
    let raw = RawValue::from_string(Value::Object(envelope).to_string())
        .map_err(|e| Refusal::Internal(format!("failed to serialize completed call: {e}")))?;
    Ok(CallParams {
        name: form.verb,
        arguments: Some(raw),
    })
}

fn request_state(
    server: &Server,
    call_name: &str,
    parsed: &ParsedCall,
    form: &PreparedForm,
) -> String {
    let seat = server.key.as_ref().map(|key| key.public().id().to_hex());
    let place = parsed.effective_place.as_ref().map(Value::to_string);
    let schema = form.schema.to_string();
    let mut digest = blake3::Hasher::new_derive_key(REQUEST_STATE_DOMAIN);
    hash_part(&mut digest, seat.as_deref().map(str::as_bytes));
    if seat.is_none() {
        let door = path_bytes(&server.door);
        hash_part(&mut digest, Some(door.as_slice()));
    }
    hash_part(&mut digest, place.as_deref().map(str::as_bytes));
    hash_part(&mut digest, Some(call_name.as_bytes()));
    hash_part(&mut digest, Some(form.verb.as_bytes()));
    hash_part(&mut digest, Some(form.form_name.as_bytes()));
    hash_part(&mut digest, Some(schema.as_bytes()));
    hash_part(&mut digest, parsed.call_key.as_deref().map(str::as_bytes));
    hash_part(&mut digest, Some(parsed.effect_bytes.as_slice()));
    digest.update(&(form.holes.len() as u64).to_le_bytes());
    for &(name, kind) in &form.holes {
        hash_part(&mut digest, Some(name.as_bytes()));
        hash_part(&mut digest, Some(kind.as_bytes()));
    }
    format!("{REQUEST_STATE_PREFIX}{}", digest.finalize().to_hex())
}

fn input_required_result(state: String, holes: &[(&'static str, &'static str)]) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::with_capacity(holes.len());
    for &(name, field_type) in holes {
        properties.insert(name.into(), json!({"type": field_type}));
        required.push(Value::String(name.into()));
    }
    let message = match holes {
        [("line", _), ("watch", _)] => "Provide the missing task fields: line and watch.",
        [("line", _)] => "Provide the missing task field: line.",
        [("watch", _)] => "Provide the missing task field: watch.",
        _ => "Provide the missing required task fields.",
    };
    json!({
        "resultType": RESULT_TYPE_INPUT_REQUIRED,
        "requestState": state,
        "inputRequests": {
            INPUT_REQUEST_KEY: {
                "method": "elicitation/create",
                "params": {
                    "mode": "form",
                    "message": message,
                    "requestedSchema": {
                        "type": "object",
                        "properties": properties,
                        "required": required,
                    }
                }
            }
        }
    })
}

fn check_budget(id: &Value, budget: usize, result: Value) -> Result<Value, Refusal> {
    if budget > 0 {
        let needed = framed(id, &result).len();
        if needed > budget {
            return Err(budget_refusal(id, budget, needed));
        }
    }
    Ok(result)
}

fn budget_refusal(id: &Value, budget: usize, needed: usize) -> Refusal {
    let full = format!(
        "tools/call: reply budget ({budget} bytes) cannot fit input_required form ({needed} bytes); raise --reply-budget"
    );
    if framed_error(id, Refusal::Params(full.clone())).len() <= budget {
        return Refusal::Params(full);
    }
    let base = framed_error(id, Refusal::Params(String::new())).len();
    let room = budget.saturating_sub(base);
    let (mut end, mut used) = (0, 0);
    for (at, ch) in full.char_indices() {
        let width = sent_width(ch);
        if used + width > room {
            break;
        }
        used += width;
        end = at + ch.len_utf8();
    }
    Refusal::Params(full[..end].to_string())
}

fn valid_field(field: &str, value: &Value, schema: &Value) -> bool {
    if !valid_value(value, schema) {
        return false;
    }
    match field {
        "written_from" => {
            let Some(items) = value.as_array() else {
                return false;
            };
            items.iter().all(valid_row_key)
        }
        "caller_key" => match value {
            Value::Null => true,
            Value::Array(items) => items.iter().all(is_u8),
            _ => false,
        },
        _ => true,
    }
}

fn valid_row_key(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    let table_ok = obj
        .get("table")
        .and_then(Value::as_str)
        .is_some_and(|table| host_node::forms::form_name(table).is_some());
    let key_ok = obj
        .get("key")
        .and_then(Value::as_array)
        .is_some_and(|bytes| bytes.iter().all(is_u8));
    table_ok && key_ok
}

fn is_u8(value: &Value) -> bool {
    value.as_u64().is_some_and(|n| n <= u8::MAX as u64)
}

fn is_valid_id(value: &Value) -> bool {
    match value {
        Value::String(text) => {
            text.len() == ID_HEX_LEN
                && text.starts_with("01")
                && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        }
        Value::Array(items) => {
            items.len() == ID_BYTE_LEN
                && items[0].as_u64() == Some(ID_RULE_VERSION as u64)
                && items.iter().all(is_u8)
        }
        _ => false,
    }
}

fn valid_value(value: &Value, schema: &Value) -> bool {
    let Some(obj) = schema.as_object() else {
        return false;
    };
    if let Some(branches) = obj.get("anyOf").and_then(Value::as_array) {
        return branches.iter().any(|branch| valid_value(value, branch));
    }
    if let Some(branches) = obj.get("oneOf").and_then(Value::as_array) {
        return branches
            .iter()
            .filter(|branch| valid_value(value, branch))
            .count()
            == 1;
    }
    if obj
        .get("description")
        .and_then(Value::as_str)
        .is_some_and(|desc| desc.starts_with("an id:"))
    {
        return is_valid_id(value);
    }
    if let Some(allowed) = obj.get("enum").and_then(Value::as_array)
        && !allowed.iter().any(|item| item == value)
    {
        return false;
    }
    match obj.get("type").and_then(Value::as_str) {
        None => true,
        Some("null") => value.is_null(),
        Some("boolean") => value.is_boolean(),
        Some("string") => value.is_string(),
        Some("integer") => valid_integer(value, obj),
        Some("number") => value.is_number(),
        Some("array") => valid_array(value, obj),
        Some("object") => valid_object(value, obj),
        Some(_) => false,
    }
}

fn valid_integer(value: &Value, obj: &Map<String, Value>) -> bool {
    let Value::Number(n) = value else {
        return false;
    };
    let unsigned = obj.get("minimum").and_then(Value::as_u64) == Some(0);
    let kind_ok = if unsigned {
        n.is_u64()
    } else {
        n.is_i64() || n.is_u64()
    };
    if !kind_ok {
        return false;
    }
    if let Some(max) = obj.get("maximum").and_then(Value::as_u64)
        && n.as_u64().is_none_or(|v| v > max)
    {
        return false;
    }
    true
}

fn valid_array(value: &Value, obj: &Map<String, Value>) -> bool {
    let Value::Array(items) = value else {
        return false;
    };
    if let Some(min) = obj.get("minItems").and_then(Value::as_u64)
        && (items.len() as u64) < min
    {
        return false;
    }
    if let Some(max) = obj.get("maxItems").and_then(Value::as_u64)
        && (items.len() as u64) > max
    {
        return false;
    }
    if let Some(prefix) = obj.get("prefixItems").and_then(Value::as_array)
        && !items
            .iter()
            .zip(prefix.iter())
            .all(|(item, sub)| valid_value(item, sub))
    {
        return false;
    }
    if let Some(item_schema) = obj.get("items")
        && !items.iter().all(|item| valid_value(item, item_schema))
    {
        return false;
    }
    true
}

fn valid_object(value: &Value, obj: &Map<String, Value>) -> bool {
    let Value::Object(map) = value else {
        return false;
    };
    let props = obj.get("properties").and_then(Value::as_object);
    let extra = obj.get("additionalProperties");
    if let Some(required) = obj.get("required").and_then(Value::as_array) {
        for field in required {
            let Some(name) = field.as_str() else {
                return false;
            };
            if !map.contains_key(name) {
                return false;
            }
        }
    }
    for (key, item) in map {
        if let Some(prop_schema) = props.and_then(|p| p.get(key)) {
            if !valid_value(item, prop_schema) {
                return false;
            }
        } else if let Some(add) = extra {
            if add == &Value::Bool(false) || (add.is_object() && !valid_value(item, add)) {
                return false;
            }
        } else if props.is_some() {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use crate::{
        Server,
        door_tests::{Door, current, id_hex},
    };
    use serde_json::{Value, json};
    const FORM: &str = "tasks.form.create_args";
    const ARGS: &str = r#"{"role":"Task","brief":{"objective":"obj-1","intent":""}}"#;

    fn server(input: &str) -> (Door, Server) {
        let verbs = json!([{"name":"tasks.create","input":input,"granted":true}]);
        let answer = json!({"result":{"answer":"done","output":"whole","model_output":"short"}});
        let door = Door::answering(verbs, answer);
        let server = door.server();
        let mut pack =
            proofs_host::running_pack::Runs::of(host_node::forms::form_name("tasks").unwrap())
                .declaration();
        let fields = json!([
            {"name":"line","shape":"text"},{"name":"watch","shape":"bool"},
            {"name":"role","shape":{"one_of":[
                {"name":"Task","shape":"nothing"},{"name":"Goal","shape":"nothing"}
            ]}},
            {"name":"brief","shape":{"record":[
                {"name":"objective","shape":"text"},{"name":"intent","shape":"text"}
            ]}},
            {"name":"open_to_take","shape":{"optional":"bool"}},
        ]);
        let forms = json!([{"name":FORM,"shape":{"record":fields}}]);
        pack.forms = serde_json::from_value(forms).unwrap();
        server.forms.register_declaration(&pack);
        (door, server)
    }

    fn offer(s: &Server, args: &str) -> Value {
        let request = format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{
            "name":"tasks_create","arguments":{{"args":{args}}},"_meta":{{
            "io.modelcontextprotocol/protocolVersion":"2026-07-28",
            "io.modelcontextprotocol/clientCapabilities":{{"elicitation":{{"form":{{}}}}}}
        }} }} }}"#
        );
        let answer: Value = serde_json::from_str(&s.answer(&request).unwrap()).unwrap();
        assert_eq!(answer["result"]["resultType"], "input_required", "{answer}");
        answer["result"]["requestState"].clone()
    }

    #[test]
    fn request_state_changes_with_the_exact_effect_bytes_of_the_call() {
        let (door, s) = server(FORM);
        let state = offer(&s, ARGS);
        assert_eq!(state, offer(&s, ARGS));
        for args in [
            r#"{"role":"Task","brief":{"objective":"obj-2","intent":""}}"#,
            r#"{"brief": {"intent": "", "objective": "obj-1"}, "role": "Task"}"#,
        ] {
            assert_ne!(state, offer(&s, args), "{args}");
        }
        assert!(door.calls().iter().all(|p| p["verb"] == "pack.list_verbs"));
    }

    #[test]
    fn request_state_binds_the_effective_place() {
        let (_door, mut s) = server(FORM);
        let args: Value = serde_json::from_str(ARGS).unwrap();
        let params = json!({"name":"tasks_create","arguments":{"args":args}});
        let state = |s: &Server, req: Value| submit(s, req)["result"]["requestState"].clone();
        let [a, b] = ["a", "b"].map(|world| {
            let mut explicit = params.clone();
            explicit["arguments"]["place"] = json!({"world":world});
            let given = state(&s, explicit);
            s.place = Some(json!({"world":world}).to_string());
            assert_eq!(given, state(&s, params.clone()));
            given
        });
        assert_ne!(a, b);
    }

    fn submit(server: &Server, params: Value) -> Value {
        current(
            server,
            "tools/call",
            params,
            json!({"elicitation":{"form":{}},"extensions":{"io.modelcontextprotocol/tasks":{}}}),
        )
    }

    #[test]
    fn the_form_asks_only_for_missing_audited_fields_on_an_eligible_call() {
        let (_door, s) = server(FORM);
        let base: Value = serde_json::from_str(ARGS).unwrap();
        for (fields, required) in [
            (json!({}), json!(["line", "watch"])),
            (json!({"watch":false}), json!(["line"])),
            (json!({"line":"already set"}), json!(["watch"])),
            (json!({"watch":true,"line":"complete"}), Value::Null),
            (json!({"role":null}), Value::Null),
            (json!({"extra":1}), Value::Null),
            (json!({"line":42}), Value::Null),
        ] {
            let mut args = base.clone();
            args.as_object_mut()
                .unwrap()
                .extend(fields.as_object().unwrap().clone());
            if fields.get("role").is_some() {
                args.as_object_mut().unwrap().remove("role");
            }
            let reply = submit(&s, json!({"name":"tasks_create","arguments":{"args":args}}));
            let form =
                &reply["result"]["inputRequests"]["missing_facts"]["params"]["requestedSchema"];
            assert_eq!(form["required"], required, "{reply}");
            if required.is_null() {
                assert_eq!(reply["result"]["resultType"], "complete");
            } else {
                for key in required.as_array().unwrap() {
                    let kind = if key == "line" { "string" } else { "boolean" };
                    assert_eq!(form["properties"][key.as_str().unwrap()]["type"], kind);
                }
            }
        }
    }

    #[test]
    fn only_an_accepted_form_dispatches_once_with_the_callers_view() {
        let (door, s) = server(FORM);
        let args: Value = serde_json::from_str(ARGS).unwrap();
        let mut params = json!({"name":"tasks_create","arguments":{"args":args}});
        let state = submit(&s, params.clone())["result"]["requestState"].clone();
        for (view, output) in [("model", "short"), ("whole", "whole")] {
            params["arguments"]["view"] = json!(view);
            assert_eq!(submit(&s, params.clone())["result"]["requestState"], state);
            let mut retry = params.clone();
            retry["requestState"] = state.clone();
            for action in ["decline", "cancel"] {
                retry["inputResponses"] = json!({"missing_facts":{"action":action}});
                assert_eq!(submit(&s, retry.clone())["result"]["isError"], true);
            }
            assert!(door.calls().iter().all(|p| p["verb"] == "pack.list_verbs"));
            let content = json!({"line":id_hex(0xa0),"watch":true});
            retry["inputResponses"] =
                json!({"missing_facts":{"action":"accept","content":content}});
            let reply = submit(&s, retry);
            assert_eq!(
                reply["result"]["structuredContent"]["output"], output,
                "{reply}"
            );
            let writes = door.calls_to("tasks.create");
            assert_eq!(writes.len(), 1);
            let mut wanted = args.clone();
            wanted["line"] = content["line"].clone();
            wanted["watch"] = json!(true);
            assert_eq!(writes[0]["args"], wanted);
        }
    }

    #[test]
    fn a_completed_form_replies_with_the_receipt_the_call_named() {
        let (_door, mut s) = server(FORM);
        let door = Door::answering(
            json!([{"name":"tasks.create","input":FORM,"granted":true}]),
            json!({"result":{"answer":"done","receipt":{"id":id_hex(1),"end":"Applied","changed":[]}}}),
        );
        s.door = door.path();
        let args: Value = serde_json::from_str(ARGS).unwrap();
        let mut params = json!({"name":"tasks_create","arguments":{"args":args}});
        let state = submit(&s, params.clone())["result"]["requestState"].clone();
        let content = json!({"line":id_hex(0xa0),"watch":true});
        for (named, receipt) in [
            ("minimal", Some(json!({"id":id_hex(1),"end":"Applied"}))),
            ("none", None),
        ] {
            params["arguments"]["receipt"] = json!(named);
            assert_eq!(submit(&s, params.clone())["result"]["requestState"], state);
            let mut retry = params.clone();
            retry["requestState"] = state.clone();
            retry["inputResponses"] =
                json!({"missing_facts":{"action":"accept","content":content}});
            let reply = submit(&s, retry);
            let copy = &reply["result"]["structuredContent"];
            assert_eq!(copy["answer"], "done", "{reply}");
            assert_eq!(copy.get("receipt"), receipt.as_ref(), "{reply}");
        }
    }

    #[test]
    fn existing_id_fields_accept_rule_one_hex_or_bytes_only() {
        let (_door, s) = server("line.spend_ask");
        let mut bytes = vec![7u8; 33];
        bytes[0] = 1;
        for (under, eligible) in [
            (json!(id_hex(0xa0)), true),
            (json!(bytes), true),
            (json!(format!("00{}", "a0".repeat(32))), false),
            (json!(format!("02{}", "a0".repeat(32))), false),
            (json!(id_hex(0xa0).to_uppercase()), false),
            (json!("not-an-id"), false),
            (json!(vec![0u8; 33]), false),
        ] {
            let args = json!({"from":0,"to":10,"size":1,"under":under});
            let reply = submit(&s, json!({"name":"tasks_create","arguments":{"args":args}}));
            assert_eq!(
                reply["result"]["resultType"] == "input_required",
                eligible,
                "{under}: {reply}"
            );
        }
    }
}
