//! Shared MCP `2026-07-28` discovery, wire exchange, companion verification, and drift-hold commit.
//!
//! Supplies `discover`, `exchange`, `verified_server`, and `hold_drift` to every July user.
//! Laws live in types first: [`ExchangeReply`] separates confirmed protocol replies from positive
//! revision-drift evidence, and [`ExchangeError`] separates transport/malformed failures (never
//! drift) from protocol answers.

use super::life::declared;
use super::listing::{endpoint_parts, endpoint_query, with_login};
use super::{
    encode, hex, put, qualification_key, refuse, server_answer, server_key, tool_rows, under,
};
use crate::bounds::ParseBounds;
use crate::declaration_drift::{DeclarationDrift, DriftKind, ResolvedDeclaration, ToolDeclaration};
use crate::forms::mcp::{DriftHold, DriftReason, McpServerRow};
use crate::forms::{ServerRow, ServerState, ToolRow, Transport};
use crate::http_call::mcp::{self, Operation, Reply};
use crate::qualification_receipt::validate_protocol_revision;
use crate::{VERSION, kinds, ports, reply_wire, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls, FarAnswer, PortCall, RequestFrame};
use serde_json::Value;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};

/// The MCP Requests profile revision pinned by this module.
pub(crate) const JULY_PIN: &str = "2026-07-28";

/// Table kind holding verified MCP companion rows (erased with `tools.server`).
pub(crate) const KIND_MCP_SERVER: Name = Name::new("tools.mcp.server");

/// Refusal word when the far side contradicts or rejects the pinned `2026-07-28` revision.
pub(crate) const WORD_PROTOCOL_DRIFT: Name = Name::new("tools.mcp.protocol_drift");

/// Refusal word when an operation targets a server placed in a disabled protocol-drift hold.
pub(crate) const WORD_DRIFT_HELD: Name = Name::new("tools.mcp.drift_held");

/// Refusal word when a `2026-07-28` server row lacks a matching verified companion registration.
pub(crate) const WORD_REGISTRATION_REQUIRED: Name = Name::new("tools.mcp.registration_required");

/// Receipt word recorded when a write exchange commits a disabled protocol-drift hold.
pub(crate) const RECEIPT_HELD_FOR_DRIFT: Name = Name::new("tools.mcp.held_for_drift");

const CLIENT_NAME: &str = "pack-tool-connectors";
const MAX_OBSERVED_REVISIONS: usize = 16;
const MAX_OBSERVED_REV_BYTES: usize = 64;
const META_PROTOCOL_VERSION: &str = "io.modelcontextprotocol/protocolVersion";

static REQUEST_SEQ: AtomicU64 = AtomicU64::new(1);

/// Positive contradictory revision evidence returned by the far side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DriftEvidence {
    pub reason: DriftReason,
    pub observed_revisions: Vec<String>,
}

/// Decoded outcome of one stateless July HTTP POST exchange.
#[derive(Debug)]
pub(crate) enum ExchangeReply {
    Reply(Reply),
    Drift(DriftEvidence),
}

/// Outcome of live `server/discover` for the pinned `2026-07-28` revision.
#[derive(Debug)]
pub(crate) enum DiscoverOutcome {
    Confirmed { capabilities_tools: bool },
    Drift(DriftEvidence),
}

/// Non-drift failures of one July exchange (malformed/interrupted replies are never drift).
#[derive(Debug)]
pub(crate) enum ExchangeError {
    Transport(Refusal),
    RateRefused(Option<u64>),
    ServerAsked,
    HttpStatus(u16),
    RpcError(i64),
    InputInvalid(String),
    Unreadable,
}

/// Key of a server's MCP companion row, under the server's stored id so erase takes it.
pub(crate) fn mcp_server_key(server: Id) -> RowKey {
    RowKey::new(KIND_MCP_SERVER, under(server, b"/mcp"))
}

/// Reads the raw companion row and its stored form, when present at a place visible to `cx`.
pub(crate) fn companion_row_at(
    cx: &ActContext,
    view: &dyn View,
    server: Id,
) -> Option<(Row, McpServerRow)> {
    let row = view.get(&mcp_server_key(server))?;
    if row.kind != KIND_MCP_SERVER || !row.place.is_inside(&cx.place) {
        return None;
    }
    let parsed = row.read_in_form::<McpServerRow>().ok()?;
    Some((row, parsed))
}

/// Reads the companion row for `server`, if any stands.
pub(crate) fn companion_row(view: &dyn View, server: Id) -> Option<McpServerRow> {
    let row = view.get(&mcp_server_key(server))?;
    (row.kind == KIND_MCP_SERVER)
        .then(|| row.read_in_form::<McpServerRow>().ok())
        .flatten()
}

/// True when `server` has an active protocol-drift hold.
pub(crate) fn is_held(view: &dyn View, server: Id) -> bool {
    companion_row(view, server).is_some_and(|comp| comp.hold.is_some())
}

/// Verifies that `server` has a live, unheld companion registration bound to its server id, place,
/// pin (`2026-07-28`), transport, endpoint, and login handle. Refuses unverified legacy rows,
/// disabled/removed rows, and drift-held rows before any network call can be made.
pub(crate) fn verified_server(
    cx: &ActContext,
    view: &dyn View,
    server: Id,
    at: &Row,
    row: &ServerRow,
) -> Result<McpServerRow, Refusal> {
    let Transport::Requests { endpoint } = &row.transport else {
        return Err(refuse(
            WORD_REGISTRATION_REQUIRED,
            "server is not a verified 2026-07-28 Requests server",
        ));
    };
    if row.revision != JULY_PIN {
        return Err(refuse(
            WORD_REGISTRATION_REQUIRED,
            "server is not pinned to 2026-07-28",
        ));
    }
    let Some((comp_row, comp)) = companion_row_at(cx, view, server) else {
        return Err(refuse(
            WORD_REGISTRATION_REQUIRED,
            "server pinned to 2026-07-28 has no verified registration and must be registered again",
        ));
    };
    if comp.hold.is_some() {
        return Err(refuse(
            WORD_DRIFT_HELD,
            "server is held for MCP protocol drift; re-register directly as Owner, admit a fresh slate, and attest",
        ));
    }
    if matches!(row.state, ServerState::Disabled | ServerState::Removed) {
        return Err(refuse(
            words::NOT_ADMITTED,
            "the server is switched off or removed",
        ));
    }
    if !companion_matches(server, at, row, endpoint, &comp_row, &comp) {
        return Err(refuse(
            WORD_REGISTRATION_REQUIRED,
            "server 2026-07-28 companion binding does not match; direct Owner re-registration is required",
        ));
    }
    Ok(comp)
}

fn companion_matches(
    server: Id,
    at: &Row,
    row: &ServerRow,
    endpoint: &str,
    comp_row: &Row,
    comp: &McpServerRow,
) -> bool {
    comp.verified
        && comp_row.place == at.place
        && comp.server == server
        && comp.place == at.place
        && comp.pin == JULY_PIN
        && comp.pin == row.revision
        && comp.transport == row.transport
        && comp.endpoint == endpoint
        && comp.login == row.login
        && comp.generation >= 1
}

/// Sends one stateless July `POST` through `tools.exit.read`, validates the whole HTTP/JSON/SSE
/// response through EOF, and classifies protocol replies vs positive drift evidence.
pub(crate) fn exchange(
    cx: &ActContext,
    core: &dyn CoreCalls,
    server: Id,
    login: Option<Id>,
    endpoint: &str,
    bounds: &ParseBounds,
    op: &Operation<'_>,
) -> Result<ExchangeReply, ExchangeError> {
    let (host, path) = endpoint_parts(endpoint).map_err(|r| ExchangeError::InputInvalid(r.why))?;
    let query = endpoint_query(endpoint);
    let request_id = next_request_id(cx);
    let version = format!("{}.{}.{}", VERSION.major, VERSION.minor, VERSION.patch);
    let post = mcp::request(&request_id, CLIENT_NAME, &version, op)
        .map_err(ExchangeError::InputInvalid)?;
    let frame = with_login(
        RequestFrame {
            host,
            method: post.method,
            path,
            query,
            headers: post.headers,
            body: post.body,
            ..RequestFrame::default()
        },
        server,
        login,
    );
    let raw = core
        .call_port(
            &PortCall::new(ports::EXIT, ports::EXIT_READ),
            &frame.encode(),
            None,
        )
        .answered()
        .map_err(ExchangeError::Transport)?;
    let far = FarAnswer::read(&raw).ok_or(ExchangeError::Unreadable)?;
    decode_far_answer(cx, &request_id, op, &far, bounds)
}

/// Runs live `server/discover` against `endpoint` and confirms positive support for `2026-07-28`.
pub(crate) fn discover(
    cx: &ActContext,
    core: &dyn CoreCalls,
    server: Id,
    login: Option<Id>,
    endpoint: &str,
    bounds: &ParseBounds,
) -> Result<DiscoverOutcome, ExchangeError> {
    let op = Operation::Discover { events: false };
    match exchange(cx, core, server, login, endpoint, bounds, &op)? {
        ExchangeReply::Drift(evidence) => {
            if !confirms_revision_drift(&[], bounds, &evidence) {
                return Err(ExchangeError::Unreadable);
            }
            Ok(DiscoverOutcome::Drift(evidence))
        }
        ExchangeReply::Reply(Reply::Discovery {
            supported_versions,
            capabilities,
        }) => {
            if !supported_versions.iter().any(|v| v == JULY_PIN) {
                return Ok(DiscoverOutcome::Drift(drift_conflict(supported_versions)));
            }
            let capabilities_tools = capabilities.get("tools").is_some_and(Value::is_object);
            Ok(DiscoverOutcome::Confirmed { capabilities_tools })
        }
        ExchangeReply::Reply(Reply::RpcError { code }) => Err(ExchangeError::RpcError(code)),
        ExchangeReply::Reply(_) => Err(ExchangeError::Unreadable),
    }
}

/// Commits a disabled protocol-drift hold in a successful local batch: disables the server,
/// clears waiting slate and qualification (deleting stored shape receipts), bumps tool row
/// versions and companion generation, disarms `tools.refresh.due`, and records safe evidence.
#[allow(clippy::too_many_arguments)]
pub(crate) fn hold_drift(
    cx: &ActContext,
    view: &dyn View,
    server: Id,
    at: Place,
    mut row: ServerRow,
    mut comp: McpServerRow,
    evidence: DriftEvidence,
    bounds: &ParseBounds,
) -> Result<Answer, Refusal> {
    let stored = tool_rows(cx, view, server);
    let decls: Vec<ToolDeclaration> = stored.iter().map(|(_, _, tool)| declared(tool)).collect();
    if !confirms_revision_drift(&decls, bounds, &evidence) {
        return Err(refuse(
            words::REPLY_UNREADABLE,
            "protocol drift evidence did not establish a revision change",
        ));
    }
    row.state = ServerState::Disabled;
    row.slate_waiting = None;
    row.qualified_for = None;
    comp.generation = comp.generation.saturating_add(1);
    comp.verified = false;
    comp.requalification_required = true;
    comp.last_refresh_attempt_ms = Some(cx.at.0);
    comp.hold = Some(DriftHold {
        pinned_revision: JULY_PIN.to_owned(),
        observed_revisions: evidence.observed_revisions,
        reason: evidence.reason,
        detected_at_ms: cx.at.0,
        generation: comp.generation,
    });
    let mut batch = Batch::new()
        .put(put(server_key(server), kinds::SERVER, at, &row)?)
        .put(put(mcp_server_key(server), KIND_MCP_SERVER, at, &comp)?)
        .delete(qualification_key(server));
    // Bump every tool row version so any journalled envelope fails closed.
    for (key, row_meta, tool) in &stored {
        batch = batch.put(put(key.clone(), kinds::TOOL, row_meta.place, tool)?);
    }
    let tools: Vec<ToolRow> = stored.into_iter().map(|(_, _, tool)| tool).collect();
    Ok(Answer {
        output: encode(&server_answer(server, &row, &tools)),
        batch,
        ..Answer::default()
    }
    .disarming(verbs::REFRESH_DUE, server_key(server))
    .ending_in(RECEIPT_HELD_FOR_DRIFT))
}

fn next_request_id(cx: &ActContext) -> String {
    let seq = REQUEST_SEQ.fetch_add(1, Ordering::Relaxed);
    let act = hex(&cx.act);
    format!("mcp-{}-{}-{seq}", &act[..16], cx.at.0)
}

fn decode_far_answer(
    cx: &ActContext,
    request_id: &str,
    op: &Operation<'_>,
    far: &FarAnswer,
    bounds: &ParseBounds,
) -> Result<ExchangeReply, ExchangeError> {
    if let Some(wait) = reply_wire::rate_wait(far.status, far.header("retry-after"), cx.at.0 / 1000)
    {
        return Err(ExchangeError::RateRefused(wait));
    }
    if far.status == 400 {
        return decode_binding_version_error(request_id, op, far, bounds);
    }
    if far.status != 200 {
        return Err(ExchangeError::HttpStatus(far.status));
    }
    let expected = Value::String(request_id.to_owned());
    let envelope =
        reply_wire::complete_message(far.header("content-type"), &far.body, &expected, bounds)
            .map_err(|fault| match fault {
                reply_wire::ReplyFault::ServerAsked => ExchangeError::ServerAsked,
                reply_wire::ReplyFault::Unreadable => ExchangeError::Unreadable,
            })?;
    match mcp::decode(request_id, op, &envelope, &far.headers) {
        Ok(reply) => classify_reply(&envelope, reply),
        Err(_) if is_unadvertised_server_ask(op, &envelope) => Err(ExchangeError::ServerAsked),
        Err(_) => Err(ExchangeError::Unreadable),
    }
}

fn decode_binding_version_error(
    request_id: &str,
    op: &Operation<'_>,
    far: &FarAnswer,
    bounds: &ParseBounds,
) -> Result<ExchangeReply, ExchangeError> {
    let expected = Value::String(request_id.to_owned());
    let Ok(envelope) =
        reply_wire::complete_message(far.header("content-type"), &far.body, &expected, bounds)
    else {
        return Err(ExchangeError::HttpStatus(400));
    };
    match mcp::decode(request_id, op, &envelope, &far.headers) {
        Ok(Reply::UnsupportedVersion {
            requested,
            supported,
        }) if requested == JULY_PIN => Ok(ExchangeReply::Drift(drift_unsupported(supported))),
        _ => Err(ExchangeError::HttpStatus(400)),
    }
}

fn classify_reply(envelope: &Value, reply: Reply) -> Result<ExchangeReply, ExchangeError> {
    match reply {
        Reply::Conflict { supported_versions } => {
            if supported_versions
                .iter()
                .any(|v| validate_protocol_revision(v).is_err())
            {
                return Err(ExchangeError::Unreadable);
            }
            Ok(ExchangeReply::Drift(drift_conflict(supported_versions)))
        }
        Reply::UnsupportedVersion {
            requested,
            supported,
        } => {
            if requested != JULY_PIN {
                return Err(ExchangeError::Unreadable);
            }
            Ok(ExchangeReply::Drift(drift_unsupported(supported)))
        }
        other => {
            if let Some(conflict) = conflicting_selection(envelope)? {
                return Ok(ExchangeReply::Drift(drift_conflict(vec![conflict])));
            }
            Ok(ExchangeReply::Reply(other))
        }
    }
}

/// Checks result metadata (`_meta["io.modelcontextprotocol/protocolVersion"]`) for positive
/// contradiction of `JULY_PIN`. Malformed non-revision values fail closed as unreadable, not drift.
fn conflicting_selection(envelope: &Value) -> Result<Option<String>, ExchangeError> {
    let Some(result) = envelope.get("result").and_then(Value::as_object) else {
        return Ok(None);
    };
    if let Some(meta_val) = result.get("_meta") {
        let meta = meta_val.as_object().ok_or(ExchangeError::Unreadable)?;
        if let Some(conflict) = check_version_field(meta.get(META_PROTOCOL_VERSION))? {
            return Ok(Some(conflict));
        }
    }
    Ok(None)
}

fn check_version_field(value: Option<&Value>) -> Result<Option<String>, ExchangeError> {
    let Some(value) = value else { return Ok(None) };
    let rev = value
        .as_str()
        .filter(|s| !s.is_empty() && validate_protocol_revision(s).is_ok())
        .ok_or(ExchangeError::Unreadable)?;
    Ok((rev != JULY_PIN).then(|| rev.to_owned()))
}

/// Recognizes well-shaped `resultType: "input_required"` server asks on `tools/call` that
/// `http_call::mcp::decode` rejects because this client does not advertise them (e.g.,
/// `sampling/createMessage`, URL elicitation, `roots/list`, or minimal object elicitation schema).
/// Malformed or mixed `input_required` objects stay unreadable.
fn is_unadvertised_server_ask(op: &Operation<'_>, envelope: &Value) -> bool {
    if !matches!(op, Operation::Read { .. }) {
        return false;
    }
    let Some(result) = envelope.get("result").and_then(Value::as_object) else {
        return false;
    };
    if result.get("resultType").and_then(Value::as_str) != Some("input_required") {
        return false;
    }
    let allowed_keys = result.keys().all(|k| {
        matches!(
            k.as_str(),
            "resultType" | "_meta" | "inputRequests" | "requestState"
        )
    });
    if !allowed_keys
        || !result.get("_meta").is_none_or(Value::is_object)
        || !result.get("requestState").is_none_or(Value::is_string)
    {
        return false;
    }
    let Some(requests) = result.get("inputRequests").and_then(Value::as_object) else {
        return false;
    };
    !requests.is_empty() && requests.values().all(is_known_input_request)
}

fn is_known_input_request(req: &Value) -> bool {
    let Some(obj) = req.as_object() else {
        return false;
    };
    if obj
        .keys()
        .any(|k| !matches!(k.as_str(), "method" | "params"))
    {
        return false;
    }
    match obj.get("method").and_then(Value::as_str) {
        Some("elicitation/create") => is_elicitation_params(obj.get("params")),
        Some("sampling/createMessage") => is_sampling_params(obj.get("params")),
        Some("roots/list") => obj.get("params").is_none_or(Value::is_object),
        _ => false,
    }
}

fn is_elicitation_params(params: Option<&Value>) -> bool {
    let Some(p) = params.and_then(Value::as_object) else {
        return false;
    };
    if !p.get("message").is_some_and(Value::is_string) {
        return false;
    }
    match p.get("mode").and_then(Value::as_str) {
        None | Some("form") => p
            .get("requestedSchema")
            .and_then(Value::as_object)
            .is_some_and(|s| s.get("type").and_then(Value::as_str) == Some("object")),
        Some("url") => p.get("url").is_some_and(Value::is_string),
        _ => false,
    }
}

fn is_sampling_params(params: Option<&Value>) -> bool {
    let Some(p) = params.and_then(Value::as_object) else {
        return false;
    };
    p.get("messages").is_some_and(Value::is_array)
        && p.get("maxTokens")
            .and_then(Value::as_number)
            .is_some_and(|n| n.is_i64() || n.is_u64())
}

fn drift_conflict(supported: Vec<String>) -> DriftEvidence {
    DriftEvidence {
        reason: DriftReason::DiscoveryConflict,
        observed_revisions: sanitize_revisions(supported),
    }
}

fn drift_unsupported(supported: Vec<String>) -> DriftEvidence {
    DriftEvidence {
        reason: DriftReason::UnsupportedProtocolVersion,
        observed_revisions: sanitize_revisions(supported),
    }
}

fn sanitize_revisions(raw: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for rev in raw {
        if rev.len() <= MAX_OBSERVED_REV_BYTES
            && validate_protocol_revision(&rev).is_ok()
            && seen.insert(rev.clone())
        {
            out.push(rev);
            if out.len() >= MAX_OBSERVED_REVISIONS {
                break;
            }
        }
    }
    out
}

/// Confirms protocol drift via [`DeclarationDrift::between`] with unequal revisions (or empty
/// replacement when explicit unsupported names no alternative).
fn confirms_revision_drift(
    tools: &[ToolDeclaration],
    bounds: &ParseBounds,
    evidence: &DriftEvidence,
) -> bool {
    let replacement = evidence
        .observed_revisions
        .iter()
        .find(|r| r.as_str() != JULY_PIN)
        .map(String::as_str)
        .unwrap_or("");
    let resolved = resolve_or_sentinel(tools, bounds);
    let drift = DeclarationDrift::between(&resolved, &resolved, JULY_PIN, replacement);
    drift.requires_reregistration && drift.kinds.contains(&DriftKind::ProtocolRevision)
}

fn resolve_or_sentinel(tools: &[ToolDeclaration], bounds: &ParseBounds) -> ResolvedDeclaration {
    if !tools.is_empty()
        && let Ok(resolved) = ResolvedDeclaration::resolve(tools.to_vec(), bounds)
    {
        return resolved;
    }
    let sentinel = ToolDeclaration {
        name: "_protocol".to_owned(),
        permissions: BTreeSet::new(),
        triggers: BTreeSet::new(),
        input_schema: serde_json::json!({ "type": "object" }),
        output_schema: None,
    };
    ResolvedDeclaration::resolve(vec![sentinel], &ParseBounds::default())
        .expect("sentinel declaration resolves")
}
