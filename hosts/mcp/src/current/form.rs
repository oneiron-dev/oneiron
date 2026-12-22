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

use super::invoke::Pages;
use super::{
    CAPABILITIES_KEY, Refusal, Replies, Request, Server, framed, framed_error, hash_part,
    path_bytes,
};
use crate::{
    CallArguments, CallParams, LIST_VERBS, VIEW_FIELD, args_text, kind, names_of, sent_width,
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
        .all(|(field, _)| parsed.args_map.contains_key(*field))
    {
        return Ok(Decision::Ordinary);
    }
    let VerbsRead::Done(verbs) = list_verbs_at(server, parsed.effective_place.as_ref()) else {
        return Ok(Decision::Ordinary);
    };
    let Some(form) = inspect_form(server, pages.replies, &call.name, &verbs, &parsed.args_map)
    else {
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
    let verbs = match list_verbs_at(server, parsed.effective_place.as_ref()) {
        VerbsRead::Done(verbs) => verbs,
        VerbsRead::DoorRefused {
            code: -32602,
            message,
        } => return Err(Refusal::Params(message)),
        VerbsRead::DoorRefused { message, .. } => {
            return pages
                .refused_word(request.id, "mcp.form.not_granted", &message)
                .map(Decision::Reply);
        }
        VerbsRead::NotReleased => {
            return Err(Refusal::Internal(
                "pack.list_verbs did not return a released done answer".into(),
            ));
        }
        VerbsRead::Transport(message) => return Err(Refusal::Internal(message)),
    };
    let form = inspect_form(server, pages.replies, &call.name, &verbs, &parsed.args_map)
        .ok_or_else(|| Refusal::Params("request is not eligible for form completion".into()))?;
    let expected_state = request_state(server, &call.name, &parsed, &form);
    if provided_state != expected_state {
        return Err(Refusal::Params(
            "requestState does not match this request".into(),
        ));
    }
    if !form.granted {
        return pages
            .refused_word(
                request.id,
                "mcp.form.not_granted",
                "tasks.create is not granted at this place",
            )
            .map(Decision::Reply);
    }
    match action {
        ElicitAction::Decline => pages
            .refused_word(
                request.id,
                "mcp.form.declined",
                "tasks.create declined: no task was created",
            )
            .map(Decision::Reply),
        ElicitAction::Cancel => pages
            .refused_word(
                request.id,
                "mcp.form.cancelled",
                "tasks.create cancelled: no task was created",
            )
            .map(Decision::Reply),
        ElicitAction::Accept(content) => {
            let completed = apply_answers(&parsed, &form, &content)?;
            Ok(Decision::Dispatch(completed))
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

enum ElicitAction {
    Accept(Map<String, Value>),
    Decline,
    Cancel,
}

fn parse_input_responses(params: &Map<String, Value>) -> Result<ElicitAction, Refusal> {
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
            Some(Value::Object(content)) => Ok(ElicitAction::Accept(content.clone())),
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
    args_map: Map<String, Value>,
    effect_bytes: Vec<u8>,
    explicit_place: Option<Value>,
    effective_place: Option<Value>,
    raw_call: Option<Value>,
    call_key: Option<String>,
    /// The view the completed call's reply has, as this call names it. It is not of the effect the state binds.
    view: Option<Value>,
}

fn parse_call(server: &Server, call: &CallParams) -> Option<ParsedCall> {
    let raw = call.arguments.as_deref()?;
    let Value::Object(top) = serde_json::from_str::<Value>(raw.get()).ok()? else {
        return None;
    };
    if top
        .keys()
        .any(|key| !matches!(key.as_str(), "args" | "place" | "call" | VIEW_FIELD))
    {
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
    let Value::Object(args_map) = serde_json::from_str::<Value>(&unwrapped).ok()? else {
        return None;
    };
    let effect_bytes = args_raw.get().as_bytes().to_vec();
    Some(ParsedCall {
        args_map,
        effect_bytes,
        explicit_place,
        effective_place,
        raw_call: parsed.call,
        call_key,
        view: parsed.view,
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
    let Some(Value::Array(verbs)) = answer.pointer_mut("/result/output").map(Value::take) else {
        return VerbsRead::NotReleased;
    };
    for verb in &verbs {
        let name = verb["name"].as_str().and_then(host_node::forms::form_name);
        if name.is_none() || verb.get("granted").is_some_and(|g| !g.is_boolean()) {
            return VerbsRead::NotReleased;
        }
    }
    VerbsRead::Done(verbs)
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
    args_map: &Map<String, Value>,
) -> Option<PreparedForm> {
    let codemode = verbs.iter().any(|v| {
        v["name"]
            .as_str()
            .is_some_and(|name| name.starts_with("codemode."))
    });
    if codemode && !replies.full {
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
    inspect_with_schema(resolved, form_str.to_string(), granted, schema, args_map)
}

fn inspect_with_schema(
    verb: String,
    form_name: String,
    granted: bool,
    schema: Value,
    args_map: &Map<String, Value>,
) -> Option<PreparedForm> {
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
    let args_val = Value::Object(args_map.clone());
    if host_node::wants::stray(&args_val, &schema).is_some() {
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
        verb,
        form_name,
        schema,
        granted,
        holes,
    })
}

fn apply_answers(
    parsed: &ParsedCall,
    form: &PreparedForm,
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
    let mut merged = parsed.args_map.clone();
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
        merged.insert(hole_name.into(), value.clone());
    }
    let merged_value = Value::Object(merged);
    if host_node::wants::stray(&merged_value, &form.schema).is_some() {
        return Err(Refusal::Params(
            "completed arguments contain an unknown field".into(),
        ));
    }
    let mut envelope = Map::new();
    envelope.insert("args".into(), merged_value);
    if let Some(place) = &parsed.explicit_place {
        envelope.insert("place".into(), place.clone());
    }
    if let Some(call_id) = &parsed.raw_call {
        envelope.insert("call".into(), call_id.clone());
    }
    if let Some(view) = &parsed.view {
        envelope.insert(VIEW_FIELD.into(), view.clone());
    }
    let raw = RawValue::from_string(Value::Object(envelope).to_string())
        .map_err(|e| Refusal::Internal(format!("failed to serialize completed call: {e}")))?;
    Ok(CallParams {
        name: form.verb.clone(),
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
    use super::*;
    use crate::OwnKey;
    use host_node::forms::Forms;
    use serde::{Deserialize, Serialize};
    use std::path::PathBuf;

    #[derive(Serialize, Deserialize)]
    enum FakeRole {
        Task,
        Goal,
    }

    #[derive(Serialize, Deserialize)]
    struct FakeBrief {
        objective: String,
        intent: String,
    }

    #[derive(Serialize, Deserialize)]
    struct FakeCreateArgs {
        line: String,
        role: FakeRole,
        brief: FakeBrief,
        open_to_take: Option<bool>,
        watch: bool,
    }

    fn fake_schema() -> Value {
        host_node::shape::schema::<FakeCreateArgs>()
    }

    fn fake_server(key: Option<OwnKey>, place: Option<&str>) -> Server {
        Server {
            door: PathBuf::from("/nonexistent/door"),
            key,
            folder: None,
            place: place.map(str::to_string),
            forms: Forms::walked(&[]),
        }
    }

    fn make_req<'a>(id: &'a Value, params: &'a Map<String, Value>) -> Request<'a> {
        Request {
            id,
            method: "tools/call",
            params,
            line: "",
        }
    }

    #[test]
    fn capability_detection_requires_elicitation_form_object() {
        let id = json!(1);
        for (caps, expected) in [
            (json!({}), false),
            (json!({"roots": {}}), false),
            (json!({"elicitation": {}}), false),
            (json!({"elicitation": {"url": {}}}), false),
            (json!({"elicitation": {"form": true}}), false),
            (json!({"elicitation": {"form": null}}), false),
            (json!({"elicitation": {"form": {}}}), true),
            (
                json!({"elicitation": {"form": {"applyDefaults": false}}}),
                true,
            ),
            (json!({"elicitation": {"form": {}, "url": {}}}), true),
        ] {
            let mut params = Map::new();
            params.insert(
                "_meta".into(),
                json!({
                    "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                    CAPABILITIES_KEY: caps,
                }),
            );
            assert_eq!(form_capable(&make_req(&id, &params)), expected);
        }
    }

    #[test]
    fn inspect_schema_orders_holes_and_rejects_invalid_or_unknown_fields() {
        let schema = fake_schema();
        let check = |args: &Map<String, Value>| {
            inspect_with_schema(
                TASKS_CREATE_VERB.into(),
                "tasks.form.create_args".into(),
                true,
                schema.clone(),
                args,
            )
        };

        let both: Map<String, Value> = serde_json::from_value(json!({
            "role": "Task",
            "brief": {"objective": "ship", "intent": "ok"}
        }))
        .unwrap();
        let form = check(&both).unwrap();
        assert_eq!(form.holes, vec![("line", "string"), ("watch", "boolean")]);

        let mut only_line = both.clone();
        only_line.insert("watch".into(), json!(false));
        assert_eq!(check(&only_line).unwrap().holes, vec![("line", "string")]);

        let mut only_watch = both.clone();
        only_watch.insert("line".into(), json!("already set"));
        assert_eq!(
            check(&only_watch).unwrap().holes,
            vec![("watch", "boolean")]
        );

        let mut complete = only_watch.clone();
        complete.insert("watch".into(), json!(true));
        assert!(check(&complete).is_none());

        let mut missing_role = both.clone();
        missing_role.remove("role");
        assert!(check(&missing_role).is_none());

        let mut unknown = both.clone();
        unknown.insert("extra".into(), json!(1));
        assert!(check(&unknown).is_none());

        let mut bad_line = both.clone();
        bad_line.insert("line".into(), json!(42));
        assert!(check(&bad_line).is_none());
    }

    #[test]
    fn request_state_binds_context_and_excludes_rpc_id_and_metadata() {
        let dir1 = std::env::temp_dir().join(format!("mcp-form-key1-{}", std::process::id()));
        let dir2 = std::env::temp_dir().join(format!("mcp-form-key2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir1);
        let _ = std::fs::remove_dir_all(&dir2);
        std::fs::create_dir_all(&dir1).unwrap();
        std::fs::create_dir_all(&dir2).unwrap();
        let key1 = OwnKey::make(&dir1).unwrap();
        let key2 = OwnKey::make(&dir2).unwrap();

        let s1 = fake_server(Some(key1), None);
        let s2 = fake_server(Some(key2), None);
        let schema = fake_schema();

        let make_call = |name: &str, place: &str, call_id: Option<&str>, obj: &str| {
            let mut env = json!({
                "args": {"role": "Task", "brief": {"objective": obj, "intent": ""}},
                "place": serde_json::from_str::<Value>(place).unwrap()
            });
            if let Some(c) = call_id {
                env["call"] = json!(c);
            }
            CallParams {
                name: name.into(),
                arguments: Some(RawValue::from_string(env.to_string()).unwrap()),
            }
        };

        let c_base = make_call("tasks_create", r#"{"world":"a"}"#, Some("k1"), "obj-1");
        let p_base = parse_call(&s1, &c_base).unwrap();
        let f_base = inspect_with_schema(
            TASKS_CREATE_VERB.into(),
            "tasks.form.create_args".into(),
            true,
            schema.clone(),
            &p_base.args_map,
        )
        .unwrap();
        let st_base = request_state(&s1, &c_base.name, &p_base, &f_base);
        assert!(st_base.starts_with(REQUEST_STATE_PREFIX));
        assert!(!st_base.contains("obj-1"));

        let p_s2 = parse_call(&s2, &c_base).unwrap();
        assert_ne!(st_base, request_state(&s2, &c_base.name, &p_s2, &f_base));

        let c_place = make_call("tasks_create", r#"{"world":"b"}"#, Some("k1"), "obj-1");
        let p_place = parse_call(&s1, &c_place).unwrap();
        assert_ne!(
            st_base,
            request_state(&s1, &c_place.name, &p_place, &f_base)
        );

        let c_tool = make_call("tasks.create", r#"{"world":"a"}"#, Some("k1"), "obj-1");
        let p_tool = parse_call(&s1, &c_tool).unwrap();
        assert_ne!(st_base, request_state(&s1, &c_tool.name, &p_tool, &f_base));

        let c_key = make_call("tasks_create", r#"{"world":"a"}"#, Some("k2"), "obj-1");
        let p_key = parse_call(&s1, &c_key).unwrap();
        assert_ne!(st_base, request_state(&s1, &c_key.name, &p_key, &f_base));

        let c_eff = make_call("tasks_create", r#"{"world":"a"}"#, Some("k1"), "obj-2");
        let p_eff = parse_call(&s1, &c_eff).unwrap();
        assert_ne!(st_base, request_state(&s1, &c_eff.name, &p_eff, &f_base));

        // Same JSON value with different supplied effect bytes (key order, spacing, string form)
        // must produce distinct requestState values.
        for alt_raw in [
            r#"{"args":{"role":"Task","brief":{"objective":"obj-1","intent":""}},"place":{"world":"a"},"call":"k1"}"#,
            r#"{"args":{"brief":{"intent":"","objective":"obj-1"},"role": "Task"},"place":{"world":"a"},"call":"k1"}"#,
            r#"{"args":"{\"brief\":{\"intent\":\"\",\"objective\":\"obj-1\"},\"role\":\"Task\"}","place":{"world":"a"},"call":"k1"}"#,
        ] {
            let c_alt = CallParams {
                name: "tasks_create".into(),
                arguments: Some(RawValue::from_string(alt_raw.into()).unwrap()),
            };
            let p_alt = parse_call(&s1, &c_alt).unwrap();
            assert_ne!(
                st_base,
                request_state(&s1, &c_alt.name, &p_alt, &f_base),
                "expected distinct state for raw bytes: {alt_raw}"
            );
        }

        let _ = std::fs::remove_dir_all(&dir1);
        let _ = std::fs::remove_dir_all(&dir2);
    }

    /// Row mcp-shows-vault-ids-for-models: a call that names its reply's view is offered the form as one that names
    /// none, under the same state, and the call that the answers complete names that view.
    #[test]
    fn a_completed_call_has_the_view_its_caller_named() {
        let server = fake_server(None, None);
        let parsed = |view: Option<&str>| {
            let brief = json!({"objective": "obj-1", "intent": ""});
            let mut arguments = json!({"args": {"role": "Task", "brief": brief}});
            if let Some(view) = view {
                arguments[VIEW_FIELD] = json!(view);
            }
            let call = CallParams {
                name: TASKS_CREATE_TOOL.into(),
                arguments: Some(RawValue::from_string(arguments.to_string()).unwrap()),
            };
            parse_call(&server, &call).expect("a call that may be offered the form")
        };
        let (bare, viewed) = (parsed(None), parsed(Some("model")));
        let form = inspect_with_schema(
            TASKS_CREATE_VERB.into(),
            "tasks.form.create_args".into(),
            true,
            fake_schema(),
            &viewed.args_map,
        )
        .unwrap();
        let state = |parsed| request_state(&server, TASKS_CREATE_TOOL, parsed, &form);
        assert_eq!(state(&bare), state(&viewed));

        let line = format!("01{}", "a0".repeat(32));
        let answers = Map::from_iter([("line".into(), json!(line)), ("watch".into(), json!(true))]);
        let completed = |parsed| {
            let call = apply_answers(parsed, &form, &answers).ok().unwrap();
            serde_json::from_str::<Value>(call.arguments.unwrap().get()).unwrap()
        };
        assert_eq!(completed(&viewed)[VIEW_FIELD], "model");
        assert_eq!(completed(&viewed)["args"], completed(&bare)["args"]);
        assert!(completed(&bare).get(VIEW_FIELD).is_none());
    }

    #[test]
    fn id_validation_accepts_rule_one_hex_or_bytes_only() {
        let valid_hex = format!("01{}", "a0".repeat(32));
        assert!(is_valid_id(&json!(valid_hex)));
        assert!(!is_valid_id(&json!(format!("00{}", "a0".repeat(32)))));
        assert!(!is_valid_id(&json!(format!("02{}", "a0".repeat(32)))));
        assert!(!is_valid_id(&json!(format!("01{}", "A0".repeat(32)))));
        assert!(!is_valid_id(&json!("not-an-id")));

        let mut bytes = vec![1u8];
        bytes.extend(std::iter::repeat_n(7u8, 32));
        assert!(is_valid_id(&json!(bytes)));
        bytes[0] = 0;
        assert!(!is_valid_id(&json!(bytes)));
    }
}
