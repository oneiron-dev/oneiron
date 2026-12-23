//! Quarantined MCP `2026-07-28` `InputRequiredResult` handling for the July local writer, plus
//! direct human Owner review (`tools.ask.read`) and lift (`tools.ask.admit`).
//!
//! Laws live in types first:
//! - [`DirectHumanOwner`] proves direct, non-forwarded, non-nested Owner calls backed by an actual
//!   `WriterClass::Human` writer matching `cx.actor` (never `for_whom`).
//! - [`ScreeningPolicy`] proves screening is switched on, Owner patterns are valid, and the core
//!   secret scan is available (no generic fallback if screening or scan is absent).
//! - [`StandingAsk`] proves exact current place, verified July server generation and pin, standing
//!   admitted/qualified tool hash, and cryptographic row integrity; every unavailable state maps to
//!   the exact same refusal word as an absent handle.
//! - [`WireOutcome`] intercepts `InputRequiredResult` (and mixed/spoofed results) before any tool
//!   content can be decoded.
//! - [`QuarantinedBatch`] can only be constructed after every form schema resolves and validates,
//!   secret questions and secret-bearing material are rejected, and all text passes screening.

use super::{
    KEY_MCP_BOUNDS, july_parse_bounds, parse_and_screen_read_input, read_error_to_refusal,
    requalification_required, verify_call_guards,
};
use crate::body::discover::{
    JULY_PIN, WORD_PROTOCOL_DRIFT, WORD_REGISTRATION_REQUIRED, verified_server,
};
use crate::body::listing::{endpoint_parts, endpoint_query, with_login};
use crate::body::{
    ToolsBody, encode, hex, owner_only, put, qualification_key, read as read_form, refuse,
    server_key, server_row, tool_key, tool_row, under,
};
use crate::bounds::ParseBounds;
use crate::forms::mcp::{
    AskAdmitArgs, AskNotice, AskQuestionView, AskReadArgs, AskReview, McpAskQuestion, McpAskRow,
    McpServerRow,
};
use crate::forms::{
    CallArgs, CallReply, QualificationRow, ServerRow, ServerState, ToolClass, ToolRow, ToolState,
    Transport, called_as, ceiling_binds,
};
use crate::http_call::mcp::{self, Operation, Reply};
use crate::merged_schema;
use crate::qualification_receipt::validate_protocol_revision;
use crate::screening::{
    ListedTool, PhraseLists, RULES, SECRET_SHAPE_RULE, ScreenPhrases, foreign_findings,
    may_be_lifted, screen_tool_all,
};
use crate::{VERSION, effects, form_names, keys, kinds, ports, reply_wire, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, roles::MEMBER};
use core_pack_api::rows::memory::WriterClass;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, Answer, CoreCalls, Declaration, FarAnswer, PortCall, RequestFrame, Undo, VerbDecl,
};
use icu_normalizer::ComposingNormalizer;
use serde_json::{Map, Value};
use std::cell::Cell;
use std::collections::BTreeSet;

/// Private server-child table holding quarantined MCP question batches
/// (erased with `tools.server`).
pub(crate) const KIND_ASK: Name = Name::new("tools.ask.question");

/// July local writer verb: first declared write with `tools.form.call_args`
/// calling `tools.exit.read`.
pub(crate) const VERB_ASK_CALL: Name = Name::new("tools.ask.call");

/// Direct human Owner review verb returning inert labelled data (or withholding flagged text).
pub(crate) const VERB_ASK_READ: Name = Name::new("tools.ask.read");

/// Direct human Owner lift verb admitting one flagged quarantined batch by exact digest.
pub(crate) const VERB_ASK_ADMIT: Name = Name::new("tools.ask.admit");

pub(crate) const FORM_ASK_CALL_REPLY: Name = Name::new("tools.form.ask_call_reply");
pub(crate) const FORM_ASK_READ_ARGS: Name = Name::new("tools.form.ask_read_args");
pub(crate) const FORM_ASK_REVIEW: Name = Name::new("tools.form.ask_review");
pub(crate) const FORM_ASK_ADMIT_ARGS: Name = Name::new("tools.form.ask_admit_args");
pub(crate) const FORM_ASK_NOTICE: Name = Name::new("tools.form.ask_notice");

const PURPOSE_ASK_REQUEST: Purpose = Purpose::new("tools.ask_request_digest");
const PURPOSE_ASK_BATCH: Purpose = Purpose::new("tools.ask_batch_digest");
const PURPOSE_ASK_PATTERNS: Purpose = Purpose::new("tools.ask_patterns_digest");
const PURPOSE_ASK_DIGEST: Purpose = Purpose::new("tools.ask_digest");
const PURPOSE_ASK_HANDLE: Purpose = Purpose::new("tools.ask_handle");

const RECEIPT_ASK_PENDING: Name = Name::new("tools.ask.pending");
const RECEIPT_ASK_FLAGGED: Name = Name::new("tools.ask.flagged");
const RECEIPT_ASK_ADMITTED: Name = Name::new("tools.ask.admitted");

/// Single refusal word shared by unavailable and absent ask handles so unavailable looks absent.
pub(crate) const WORD_ASK_UNAVAILABLE: Name = Name::new("tools.ask.unavailable");
pub(crate) const WORD_ASK_REJECTED: Name = Name::new("tools.ask.rejected");
pub(crate) const WORD_ASK_SCREEN_REQUIRED: Name = Name::new("tools.ask.screen_required");

const CLIENT_NAME: &str = "pack-tool-connectors";
const META_PROTOCOL_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const MAX_ASK_REQUESTS: usize = 64;
const MAX_REQUEST_ID_BYTES: usize = 256;

/// Extends the pack declaration with the private ask server-child kind, the July local writer,
/// direct-only review/lift verbs, purposes, and words.
pub(crate) fn extend(d: &mut Declaration) {
    if let Some(server_kind) = d.kinds.iter_mut().find(|k| k.name == kinds::SERVER) {
        if let Some(pos) = server_kind
            .erased_with
            .iter()
            .position(|k| *k == kinds::QUALIFICATION)
        {
            server_kind.erased_with.insert(pos + 1, KIND_ASK);
        } else {
            server_kind.erased_with.push(KIND_ASK);
        }
    }
    d.kinds
        .push(KindDecl::new(KIND_ASK, KIND_ASK, Shape::Table).both_stand());

    let ask_call = VerbDecl::write(
        VERB_ASK_CALL,
        form_names::CALL_ARGS,
        FORM_ASK_CALL_REPLY,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effects::SERVER_ROWS],
    )
    .calling(ports::EXIT, ports::EXIT_READ);

    let ask_read = VerbDecl::read(VERB_ASK_READ, FORM_ASK_READ_ARGS, FORM_ASK_REVIEW);

    let ask_admit = VerbDecl::write(
        VERB_ASK_ADMIT,
        FORM_ASK_ADMIT_ARGS,
        FORM_ASK_NOTICE,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[effects::SERVER_ROWS],
    );

    d.verbs.extend([ask_call, ask_read, ask_admit]);
    d.direct_only.extend([VERB_ASK_READ, VERB_ASK_ADMIT]);

    if let Some(preset) = d
        .words
        .role_presets
        .iter_mut()
        .find(|preset| preset.role == MEMBER)
    {
        preset.powers.push(VERB_ASK_CALL);
    }

    for purpose in [
        PURPOSE_ASK_REQUEST,
        PURPOSE_ASK_BATCH,
        PURPOSE_ASK_PATTERNS,
        PURPOSE_ASK_DIGEST,
        PURPOSE_ASK_HANDLE,
    ] {
        d.words.purposes.push(
            Name::parse(purpose.as_str()).expect("ask fingerprint purpose is a valid pack name"),
        );
    }
    d.words.receipt_words.extend([
        RECEIPT_ASK_PENDING,
        RECEIPT_ASK_FLAGGED,
        RECEIPT_ASK_ADMITTED,
    ]);
    d.words.error_words.extend([
        WORD_ASK_UNAVAILABLE,
        WORD_ASK_REJECTED,
        WORD_ASK_SCREEN_REQUIRED,
    ]);
}

/// Dispatches the July local writer (`tools.ask.call`), `tools.ask.read`, and `tools.ask.admit`.
pub(crate) fn dispatch(
    body: &ToolsBody,
    name: &Name,
    cx: &ActContext,
    view: &dyn View,
    args: &[u8],
    core: &dyn CoreCalls,
) -> Option<Result<Answer, Refusal>> {
    if name == &VERB_ASK_CALL {
        return Some(call_writer(body, cx, view, args, core));
    }
    if name == &VERB_ASK_READ {
        return Some(ask_read(body, cx, view, args, core));
    }
    if name == &VERB_ASK_ADMIT {
        return Some(ask_admit(body, cx, view, args, core));
    }
    None
}

/// Key of one quarantined ask row under its server's stored id so erase takes it.
pub(crate) fn ask_key(server: Id, handle: Id) -> RowKey {
    RowKey::new(
        KIND_ASK,
        under(server, format!("/ask/{}", hex(&handle)).as_bytes()),
    )
}

/// Proof token that the caller is a direct, non-forwarded, non-nested Owner acting as a real
/// `WriterClass::Human` (never inferred from `for_whom`).
struct DirectHumanOwner;

impl DirectHumanOwner {
    fn verify(cx: &ActContext, core: &dyn CoreCalls, what: &str) -> Result<Self, Refusal> {
        owner_only(cx, core, what)?;
        if core.called_by_a_body()
            || core.calling_pack().is_some()
            || !core.grant_basis().is_direct_owner()
            || cx.for_whom != cx.actor
        {
            return Err(refuse(
                words::OWNER_ONLY,
                format!("only the Owner, directly as a human, {what}"),
            ));
        }
        match core.memory().writer() {
            Some(writer) if writer.class == WriterClass::Human && writer.id == cx.actor.id => {
                Ok(Self)
            }
            _ => Err(refuse(
                words::OWNER_ONLY,
                format!("only the Owner, directly as a human, {what}"),
            )),
        }
    }
}

/// Proof token that screening is enabled, Owner patterns are valid, bounds are loaded, and the
/// core secret scan is available.
struct ScreeningPolicy {
    phrases: ScreenPhrases,
    bounds: ParseBounds,
}

impl ScreeningPolicy {
    fn load(body: &ToolsBody, cx: &ActContext, core: &dyn CoreCalls) -> Result<Self, Refusal> {
        let screen_on = body
            .setting(cx, &keys::SCREEN_ON)
            .as_bool()
            .ok_or_else(|| {
                refuse(
                    WORD_ASK_SCREEN_REQUIRED,
                    "tools.screen.on is missing or invalid; no generic fallback is allowed",
                )
            })?;
        if !screen_on {
            return Err(refuse(
                WORD_ASK_SCREEN_REQUIRED,
                "MCP question screening requires tools.screen.on; no generic fallback is allowed",
            ));
        }
        let phrases = load_screen_phrases(body, cx, core)?;
        let bounds = load_ask_bounds(body, cx)?;
        if core.first_secret_pattern(b"").is_err() {
            return Err(refuse(
                WORD_ASK_SCREEN_REQUIRED,
                "MCP question screening requires the core secret scan",
            ));
        }
        Ok(Self { phrases, bounds })
    }
}

fn load_ask_bounds(body: &ToolsBody, cx: &ActContext) -> Result<ParseBounds, Refusal> {
    let invalid = || {
        refuse(
            WORD_ASK_SCREEN_REQUIRED,
            "tools.mcp.bounds is invalid for MCP question screening",
        )
    };
    let set = body.setting(cx, &KEY_MCP_BOUNDS);
    let map = set.as_map().ok_or_else(invalid)?;
    if let Some(val) = map.get("screen_text_bytes") {
        let n = val.as_int().ok_or_else(invalid)?;
        usize::try_from(n).map_err(|_| invalid())?;
    }
    let (bounds, _) = july_parse_bounds(body, cx);
    Ok(bounds)
}

fn load_screen_phrases(
    body: &ToolsBody,
    cx: &ActContext,
    core: &dyn CoreCalls,
) -> Result<ScreenPhrases, Refusal> {
    let invalid = || {
        refuse(
            WORD_ASK_SCREEN_REQUIRED,
            "tools.screen.known_bad_patterns is missing or invalid",
        )
    };
    let patterns = body.setting(cx, &keys::SCREEN_KNOWN_BAD_PATTERNS);
    let known_bad_patterns = patterns
        .as_list()
        .and_then(|list| {
            list.iter()
                .map(|item| item.as_text().map(str::to_owned))
                .collect::<Option<Vec<String>>>()
        })
        .ok_or_else(invalid)?;
    let lists = PhraseLists::in_force(core).map_err(|why| {
        refuse(
            WORD_ASK_SCREEN_REQUIRED,
            format!(
                "MCP question screening requires the pack's phrase lists ({})",
                why.word
            ),
        )
    })?;
    let phrases = ScreenPhrases {
        hidden_instructions: phrase_lines(&lists.hidden_instructions),
        parameter_injection: phrase_lines(&lists.parameter_injection),
        known_bad_patterns,
    };
    phrases.check().map_err(|_| invalid())?;
    Ok(phrases)
}

fn phrase_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

/// Standing, integrity-checked ask row bound to the exact current place, server generation, pin,
/// and standing admitted/qualified tool hash.
struct StandingAsk {
    key: RowKey,
    row: McpAskRow,
}

impl StandingAsk {
    fn load(cx: &ActContext, view: &dyn View, server_id: Id, handle: Id) -> Result<Self, Refusal> {
        let server_at = view
            .get(&server_key(server_id))
            .filter(|r| r.kind == kinds::SERVER && r.place.is_inside(&cx.place))
            .ok_or_else(unavailable)?;
        let server = server_at
            .read_in_form::<ServerRow>()
            .map_err(|_| unavailable())?;
        if !super::is_july_requests(&server)
            || !matches!(server.state, ServerState::Stamped | ServerState::Active)
        {
            return Err(unavailable());
        }
        let comp =
            verified_server(cx, view, server_id, &server_at, &server).map_err(|_| unavailable())?;

        let key = ask_key(server_id, handle);
        let ask_raw = view
            .get(&key)
            .filter(|r| r.kind == KIND_ASK && r.place == cx.place)
            .ok_or_else(unavailable)?;
        let ask = ask_raw
            .read_in_form::<McpAskRow>()
            .map_err(|_| unavailable())?;

        if !ask_binding_matches(&ask, server_id, handle, cx.place, &comp) {
            return Err(unavailable());
        }
        verify_standing_tool(cx, view, server_id, &ask)?;
        verify_row_integrity(&ask)?;

        Ok(Self { key, row: ask })
    }
}

fn unavailable() -> Refusal {
    refuse(
        WORD_ASK_UNAVAILABLE,
        "no standing MCP question matches that handle at this place",
    )
}

fn ask_binding_matches(
    ask: &McpAskRow,
    server: Id,
    handle: Id,
    place: Place,
    comp: &McpServerRow,
) -> bool {
    ask.server == server
        && ask.handle == handle
        && ask.place == place
        && ask.generation == comp.generation
        && ask.pin == comp.pin
        && ask.pin == JULY_PIN
        && !ask.questions.is_empty()
}

fn verify_standing_tool(
    cx: &ActContext,
    view: &dyn View,
    server: Id,
    ask: &McpAskRow,
) -> Result<(), Refusal> {
    let tool_raw = view
        .get(&tool_key(server, &ask.tool))
        .filter(|r| r.kind == kinds::TOOL && r.place.is_inside(&cx.place))
        .ok_or_else(unavailable)?;
    let tool = tool_raw
        .read_in_form::<ToolRow>()
        .map_err(|_| unavailable())?;
    let standing = tool.state == ToolState::Admitted
        && tool.hash == ask.tool_hash
        && tool.accepted_mode == Some(crate::slate_forms::Mode::AlwaysAllow)
        && called_as(tool.class, tool.stays_inside) == ToolClass::Read
        && !ceiling_binds(tool.data_ceiling)
        && tool.price_micros.is_none();
    if !standing {
        return Err(unavailable());
    }
    let qual_raw = view
        .get(&qualification_key(server))
        .filter(|r| r.kind == kinds::QUALIFICATION && r.place.is_inside(&cx.place))
        .ok_or_else(unavailable)?;
    let qual = qual_raw
        .read_in_form::<QualificationRow>()
        .map_err(|_| unavailable())?;
    if !qual.shapes.contains(&tool.hash)
        || qual.revision != JULY_PIN
        || requalification_required(view, server)
    {
        return Err(unavailable());
    }
    Ok(())
}

fn verify_row_integrity(ask: &McpAskRow) -> Result<(), Refusal> {
    let batch_digest = compute_questions_state_digest(
        ask.request_state.as_deref(),
        ask.result_meta_json.as_deref(),
        &ask.questions,
    );
    if batch_digest != ask.questions_state_digest {
        return Err(unavailable());
    }
    let expected_digest = compute_ask_digest(&AskBinding {
        server: ask.server,
        place: ask.place,
        generation: ask.generation,
        pin: &ask.pin,
        caller: &ask.caller,
        act: ask.act,
        tool: &ask.tool,
        tool_hash: ask.tool_hash,
        original_request_digest: ask.original_request_digest,
        questions_state_digest: ask.questions_state_digest,
        findings: &ask.findings,
        matched_patterns_digest: ask.matched_patterns_digest,
    });
    if expected_digest != ask.digest {
        return Err(unavailable());
    }
    let expected_handle = compute_ask_handle(ask.digest, ask.act, ask.server);
    if expected_handle != ask.handle {
        return Err(unavailable());
    }
    Ok(())
}

/// July local writer (`tools.ask.call`): verifies all read guards, sends ONE stateless POST over
/// `tools.exit.read`, intercepts `InputRequiredResult` before tool content (including mixed or
/// spoofed results), resolves/screens/quarantines the entire batch in a private server-child row,
/// and returns only an opaque `(handle, digest, flagged)` notice.
fn call_writer(
    body: &ToolsBody,
    cx: &ActContext,
    view: &dyn View,
    args: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let call_args: CallArgs = read_form(args, "the MCP call")?;
    let (at, server) = server_row(cx, view, call_args.server)?;
    let (_, _, tool) = tool_row(cx, view, call_args.server, &call_args.tool)?;
    if !super::is_july_requests(&server) {
        return Err(refuse(
            WORD_REGISTRATION_REQUIRED,
            "the July local writer handles only verified 2026-07-28 Requests servers",
        ));
    }
    let comp = verified_server(cx, view, call_args.server, &at, &server)?;
    verify_call_guards(body, cx, view, &call_args, &server, &tool, ToolClass::Read)?;
    let Transport::Requests { endpoint } = &server.transport else {
        return Err(refuse(
            words::NOT_ADMITTED,
            "server is not a Requests server",
        ));
    };
    let (schema, arguments) = parse_and_screen_read_input(&tool, &call_args)?;
    if ceiling_binds(tool.data_ceiling) {
        return Err(refuse(
            words::CEILING_NOT_ENFORCED,
            "the tool's data ceiling binds and cannot be enforced yet; no request is made",
        ));
    }
    mcp::screen_headers(&schema, &tool.header_parameters).map_err(|_| {
        refuse(
            words::NOT_ADMITTED,
            "the tool declares a header that is not approved for this call",
        )
    })?;

    let (bounds, _) = july_parse_bounds(body, cx);
    let request_id = deterministic_request_id(cx);
    let op = Operation::Read {
        name: &tool.name,
        arguments: &arguments,
        input_schema: &schema,
        approved: &tool.header_parameters,
    };
    let frame = build_call_frame(&request_id, call_args.server, server.login, endpoint, &op)?;
    let original_request_digest = compute_request_digest(&frame);
    let caller_material = CallerMaterial::collect(
        &call_args.arguments,
        &arguments,
        &frame.headers,
        &tool.header_parameters,
    );

    let raw = core
        .call_port(
            &PortCall::new(ports::EXIT, ports::EXIT_READ),
            &frame.encode(),
            None,
        )
        .answered()?;
    let far = FarAnswer::read(&raw)
        .ok_or_else(|| refuse(words::REPLY_UNREADABLE, "the server's reply does not read"))?;

    let envelope = decode_http_envelope(cx, &request_id, &op, &far, &bounds)?;
    match classify_call_envelope(&request_id, &op, &envelope, &far.headers)? {
        WireOutcome::Complete(reply) => Ok(Answer {
            output: encode(&reply),
            ..Answer::default()
        }),
        WireOutcome::InputRequired(parsed) => quarantine_batch(
            body,
            cx,
            core,
            &call_args,
            &comp,
            &tool,
            original_request_digest,
            &caller_material,
            parsed,
        ),
    }
}

fn deterministic_request_id(cx: &ActContext) -> String {
    let act_hex = hex(&cx.act);
    format!("mcp-{}-{}", &act_hex[..24], cx.at.0)
}

fn build_call_frame(
    request_id: &str,
    server: Id,
    login: Option<Id>,
    endpoint: &str,
    op: &Operation<'_>,
) -> Result<RequestFrame, Refusal> {
    let (host, path) = endpoint_parts(endpoint)?;
    let query = endpoint_query(endpoint);
    let version = format!("{}.{}.{}", VERSION.major, VERSION.minor, VERSION.patch);
    let post = mcp::request(request_id, CLIENT_NAME, &version, op).map_err(|_| {
        refuse(
            words::INPUT_UNREADABLE,
            "the call's arguments or headers cannot be encoded for MCP 2026-07-28",
        )
    })?;
    Ok(with_login(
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
    ))
}

fn decode_http_envelope(
    cx: &ActContext,
    request_id: &str,
    op: &Operation<'_>,
    far: &FarAnswer,
    bounds: &ParseBounds,
) -> Result<Value, Refusal> {
    if let Some(wait) = reply_wire::rate_wait(far.status, far.header("retry-after"), cx.at.0 / 1000)
    {
        return Err(read_error_to_refusal(
            crate::body::discover::ExchangeError::RateRefused(wait),
        ));
    }
    let expected = Value::String(request_id.to_owned());
    if far.status == 400 {
        if let Ok(env) =
            reply_wire::complete_message(far.header("content-type"), &far.body, &expected, bounds)
            && matches!(
                mcp::decode(request_id, op, &env, &far.headers),
                Ok(Reply::UnsupportedVersion { requested, .. }) if requested == JULY_PIN
            )
        {
            return Err(refuse(
                WORD_PROTOCOL_DRIFT,
                concat!(
                    "the server rejected the pinned MCP protocol revision 2026-07-28; ",
                    "nothing was stored",
                ),
            ));
        }
        return Err(refuse(
            words::REPLY_UNREADABLE,
            "the server answered the read request with HTTP status 400",
        ));
    }
    if far.status != 200 {
        return Err(refuse(
            words::REPLY_UNREADABLE,
            format!(
                "the server answered the read request with HTTP status {}",
                far.status
            ),
        ));
    }
    reply_wire::complete_message(far.header("content-type"), &far.body, &expected, bounds).map_err(
        |fault| match fault {
            reply_wire::ReplyFault::ServerAsked => refuse(
                words::SERVER_ASKED,
                "the server asked something of its own inside its reply; nothing was stored",
            ),
            reply_wire::ReplyFault::Unreadable => refuse(
                words::REPLY_UNREADABLE,
                "the server's MCP reply is malformed or incomplete",
            ),
        },
    )
}

enum WireOutcome {
    Complete(CallReply),
    InputRequired(ParsedBatch),
}

struct ParsedQuestion {
    request_id: String,
    message: String,
    raw_schema: Value,
    extra_params: Option<Value>,
}

struct ParsedBatch {
    request_state: Option<String>,
    result_meta: Option<Value>,
    questions: Vec<ParsedQuestion>,
}

/// Intercepts `InputRequiredResult` (and mixed/spoofed results) BEFORE tool content is decoded.
fn classify_call_envelope(
    request_id: &str,
    op: &Operation<'_>,
    envelope: &Value,
    response_headers: &[(String, String)],
) -> Result<WireOutcome, Refusal> {
    let fields = envelope
        .as_object()
        .ok_or_else(|| refuse(words::REPLY_UNREADABLE, "reply is not a JSON-RPC object"))?;
    if request_id.is_empty()
        || fields.len() != 3
        || envelope.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || envelope.get("id").and_then(Value::as_str) != Some(request_id)
    {
        return Err(refuse(
            words::REPLY_UNREADABLE,
            "reply does not match the JSON-RPC 2.0 request id",
        ));
    }
    if let Some(error) = fields.get("error") {
        return classify_rpc_error(error);
    }
    let result = fields
        .get("result")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            refuse(
                words::REPLY_UNREADABLE,
                "reply result is missing or invalid",
            )
        })?;
    check_result_meta(result.get("_meta"))?;

    let is_input_required = result.get("resultType").and_then(Value::as_str)
        == Some("input_required")
        || result.contains_key("inputRequests")
        || result.contains_key("requestState");
    if is_input_required {
        let parsed = parse_input_required_result(result)?;
        return Ok(WireOutcome::InputRequired(parsed));
    }

    match mcp::decode(request_id, op, envelope, response_headers) {
        Ok(Reply::Read {
            content,
            structured_content,
            is_error,
        }) => Ok(WireOutcome::Complete(CallReply {
            content: serde_json::to_string(&Value::Array(content)).expect("JSON value encodes"),
            structured_content: structured_content
                .as_ref()
                .map(|v| serde_json::to_string(v).expect("JSON value encodes")),
            is_error,
        })),
        _ => Err(refuse(
            words::REPLY_UNREADABLE,
            "the server's reply is not a valid tools/call result",
        )),
    }
}

fn classify_rpc_error(error: &Value) -> Result<WireOutcome, Refusal> {
    let Some(obj) = error.as_object() else {
        return Err(refuse(words::REPLY_UNREADABLE, "malformed JSON-RPC error"));
    };
    let Some(code) = obj.get("code").and_then(Value::as_i64) else {
        return Err(refuse(words::REPLY_UNREADABLE, "malformed JSON-RPC error"));
    };
    if !obj.get("message").is_some_and(Value::is_string) {
        return Err(refuse(words::REPLY_UNREADABLE, "malformed JSON-RPC error"));
    }
    if code == -32022 {
        let requested = obj
            .get("data")
            .and_then(|d| d.get("requested"))
            .and_then(Value::as_str);
        let supported_ok = obj
            .get("data")
            .and_then(|d| d.get("supported"))
            .and_then(Value::as_array)
            .is_some_and(|arr| arr.iter().all(Value::is_string));
        if requested == Some(JULY_PIN) && supported_ok {
            return Err(refuse(
                WORD_PROTOCOL_DRIFT,
                concat!(
                    "the server rejected the pinned MCP protocol revision 2026-07-28; ",
                    "nothing was stored",
                ),
            ));
        }
        return Err(refuse(
            words::REPLY_UNREADABLE,
            "malformed unsupported-protocol-version error",
        ));
    }
    Err(refuse(
        words::REPLY_UNREADABLE,
        format!("the server returned JSON-RPC error code {code}"),
    ))
}

fn check_result_meta(meta_opt: Option<&Value>) -> Result<(), Refusal> {
    let Some(meta_val) = meta_opt else {
        return Ok(());
    };
    let Some(meta) = meta_val.as_object() else {
        return Err(refuse(
            words::REPLY_UNREADABLE,
            "result metadata is not a JSON object",
        ));
    };
    if let Some(ver) = meta.get(META_PROTOCOL_VERSION) {
        let Some(rev) = ver
            .as_str()
            .filter(|s| !s.is_empty() && validate_protocol_revision(s).is_ok())
        else {
            return Err(refuse(
                words::REPLY_UNREADABLE,
                "result protocolVersion metadata is invalid",
            ));
        };
        if rev != JULY_PIN {
            return Err(refuse(
                WORD_PROTOCOL_DRIFT,
                concat!(
                    "the server contradicted the pinned MCP protocol revision 2026-07-28; ",
                    "nothing was stored",
                ),
            ));
        }
    }
    Ok(())
}

fn reject_ask() -> Refusal {
    refuse(
        WORD_ASK_REJECTED,
        "the server's input request was rejected and nothing was stored",
    )
}

fn parse_input_required_result(result: &Map<String, Value>) -> Result<ParsedBatch, Refusal> {
    if result.get("resultType").and_then(Value::as_str) != Some("input_required") {
        return Err(reject_ask());
    }
    let only_allowed_keys = result.keys().all(|k| {
        matches!(
            k.as_str(),
            "resultType" | "_meta" | "inputRequests" | "requestState"
        )
    });
    if !only_allowed_keys {
        return Err(reject_ask());
    }
    let request_state = match result.get("requestState") {
        None => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => return Err(reject_ask()),
    };
    let result_meta = match result.get("_meta") {
        None => None,
        Some(v) if v.is_object() => Some(v.clone()),
        Some(_) => return Err(reject_ask()),
    };
    let requests = result
        .get("inputRequests")
        .and_then(Value::as_object)
        .filter(|map| !map.is_empty() && map.len() <= MAX_ASK_REQUESTS)
        .ok_or_else(reject_ask)?;

    let mut questions = Vec::with_capacity(requests.len());
    for (req_id, entry) in requests {
        questions.push(parse_single_request(req_id, entry)?);
    }
    Ok(ParsedBatch {
        request_state,
        result_meta,
        questions,
    })
}

fn parse_single_request(req_id: &str, entry: &Value) -> Result<ParsedQuestion, Refusal> {
    if req_id.trim().is_empty()
        || req_id.len() > MAX_REQUEST_ID_BYTES
        || req_id.chars().any(char::is_control)
    {
        return Err(reject_ask());
    }
    let obj = entry.as_object().ok_or_else(reject_ask)?;
    if obj.len() != 2 || !obj.contains_key("method") || !obj.contains_key("params") {
        return Err(reject_ask());
    }
    if obj.get("method").and_then(Value::as_str) != Some("elicitation/create") {
        return Err(reject_ask());
    }
    let params = obj
        .get("params")
        .and_then(Value::as_object)
        .ok_or_else(reject_ask)?;
    if params.contains_key("url") || params.contains_key("elicitationId") {
        return Err(reject_ask());
    }
    if let Some(mode) = params.get("mode")
        && mode.as_str() != Some("form")
    {
        return Err(reject_ask());
    }
    if let Some(meta) = params.get("_meta")
        && !meta.is_object()
    {
        return Err(reject_ask());
    }
    let message = params
        .get("message")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(reject_ask)?
        .to_owned();
    let raw_schema = params
        .get("requestedSchema")
        .filter(|v| v.is_object())
        .ok_or_else(reject_ask)?
        .clone();

    let mut extra = Map::new();
    for (k, v) in params {
        if !matches!(k.as_str(), "mode" | "message" | "requestedSchema") {
            extra.insert(k.clone(), v.clone());
        }
    }
    let extra_params = (!extra.is_empty()).then_some(Value::Object(extra));

    Ok(ParsedQuestion {
        request_id: req_id.to_owned(),
        message,
        raw_schema,
        extra_params,
    })
}

/// Screened, resolved, and validated batch ready for quarantine or verified on review.
struct QuarantinedBatch {
    questions: Vec<McpAskQuestion>,
    findings: Vec<String>,
    matched_patterns_digest: Id,
    questions_state_digest: Id,
}

#[allow(clippy::too_many_arguments)]
fn quarantine_batch(
    body: &ToolsBody,
    cx: &ActContext,
    core: &dyn CoreCalls,
    call_args: &CallArgs,
    comp: &McpServerRow,
    tool: &ToolRow,
    original_request_digest: Id,
    caller_material: &CallerMaterial,
    parsed: ParsedBatch,
) -> Result<Answer, Refusal> {
    let policy = ScreeningPolicy::load(body, cx, core)?;
    let batch = screen_and_resolve_batch(&parsed, &policy, core)?;
    if batch_reflects_caller(&parsed, &batch.questions, caller_material) {
        return Err(reject_ask());
    }
    let digest = compute_ask_digest(&AskBinding {
        server: call_args.server,
        place: cx.place,
        generation: comp.generation,
        pin: &comp.pin,
        caller: &cx.actor,
        act: cx.act,
        tool: &tool.name,
        tool_hash: tool.hash,
        original_request_digest,
        questions_state_digest: batch.questions_state_digest,
        findings: &batch.findings,
        matched_patterns_digest: batch.matched_patterns_digest,
    });
    let handle = compute_ask_handle(digest, cx.act, call_args.server);
    let result_meta_json = parsed
        .result_meta
        .as_ref()
        .map(|v| serde_json::to_string(v).expect("JSON value encodes"));
    let row = McpAskRow {
        handle,
        digest,
        server: call_args.server,
        place: cx.place,
        generation: comp.generation,
        pin: comp.pin.clone(),
        caller: cx.actor,
        act: cx.act,
        tool: tool.name.clone(),
        tool_hash: tool.hash,
        original_request_digest,
        questions_state_digest: batch.questions_state_digest,
        request_state: parsed.request_state,
        result_meta_json,
        questions: batch.questions,
        findings: batch.findings,
        matched_patterns_digest: batch.matched_patterns_digest,
        admitted_digest: None,
        admitted_findings: None,
        created_at_ms: cx.at.0,
    };
    // Final core secret scan over the encoded row before handing it to the Gate.
    let encoded_row = encode(&row);
    match core.first_secret_pattern(&encoded_row) {
        Ok(None) => {}
        Ok(Some(_)) => return Err(reject_ask()),
        Err(_) => {
            return Err(refuse(
                WORD_ASK_SCREEN_REQUIRED,
                "MCP question screening requires the core secret scan",
            ));
        }
    }
    let flagged = !row.findings.is_empty();
    let notice = AskNotice {
        handle,
        digest,
        flagged,
    };
    let put_batch = Batch::new().put(put(
        ask_key(call_args.server, handle),
        KIND_ASK,
        cx.place,
        &row,
    )?);
    let receipt = if flagged {
        RECEIPT_ASK_FLAGGED
    } else {
        RECEIPT_ASK_PENDING
    };
    Ok(Answer {
        output: encode(&notice),
        batch: put_batch,
        ..Answer::default()
    }
    .ending_in(receipt))
}

/// Outgoing caller arguments and `Mcp-Param-*` / `x-mcp-header` header material collected so the
/// writer refuses any ask batch reflecting raw caller arguments or headers into the stored row.
struct CallerMaterial {
    raw_args: Vec<String>,
    header_names: Vec<String>,
    scalar_values: Vec<String>,
    kv_pairs: Vec<(String, String)>,
}

impl CallerMaterial {
    fn collect(
        raw_args_str: &str,
        arguments: &Value,
        headers: &[(String, String)],
        header_params: &[String],
    ) -> Self {
        let mut raw_args = BTreeSet::new();
        let trimmed = nfkc_lower(raw_args_str.trim());
        if trimmed.len() >= 3 && trimmed != "{}" {
            raw_args.insert(trimmed);
        }
        if let Ok(compact) = serde_json::to_string(arguments) {
            let norm = nfkc_lower(&compact);
            if norm.len() >= 3 && norm != "{}" {
                raw_args.insert(norm);
            }
        }

        let mut header_names = BTreeSet::new();
        let mut scalar_values = BTreeSet::new();
        let mut kv_pairs = BTreeSet::new();

        for (name, value) in headers {
            let name_lower = nfkc_lower(name.trim());
            let val_lower = nfkc_lower(value.trim());
            if let Some(alias) = name_lower.strip_prefix("mcp-param-").map(str::to_owned) {
                header_names.insert(name_lower.clone());
                if !alias.is_empty() {
                    header_names.insert(alias.clone());
                }
                if !val_lower.is_empty() {
                    if val_lower != "true" && val_lower != "false" {
                        scalar_values.insert(val_lower.clone());
                    }
                    kv_pairs.insert((name_lower, val_lower.clone()));
                    if !alias.is_empty() {
                        kv_pairs.insert((alias, val_lower));
                    }
                }
            } else if matches!(
                name_lower.as_str(),
                "mcp-method" | "mcp-name" | "mcp-protocol-version"
            ) && !val_lower.is_empty()
            {
                kv_pairs.insert((name_lower, val_lower));
            }
        }
        for param in header_params {
            let norm = nfkc_lower(param.trim());
            if !norm.is_empty() {
                header_names.insert(format!("mcp-param-{norm}"));
                header_names.insert(norm);
            }
        }

        collect_argument_values(arguments, &mut scalar_values, &mut kv_pairs);

        Self {
            raw_args: raw_args.into_iter().collect(),
            header_names: header_names.into_iter().collect(),
            scalar_values: scalar_values.into_iter().collect(),
            kv_pairs: kv_pairs.into_iter().collect(),
        }
    }
}

fn nfkc_lower(raw: &str) -> String {
    ComposingNormalizer::new_nfkc()
        .normalize(raw)
        .to_lowercase()
}

fn scalar_string(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn collect_argument_values(
    root: &Value,
    scalar_values: &mut BTreeSet<String>,
    kv_pairs: &mut BTreeSet<(String, String)>,
) {
    let mut stack = vec![root];
    while let Some(node) = stack.pop() {
        match node {
            Value::String(s) => {
                let norm = nfkc_lower(s.trim());
                if !norm.is_empty() {
                    scalar_values.insert(norm);
                }
            }
            Value::Number(n) => {
                let text = n.to_string();
                if text.len() >= 4 {
                    scalar_values.insert(text);
                }
            }
            Value::Array(items) => stack.extend(items),
            Value::Object(map) => {
                for (k, v) in map {
                    if let Some(sv) = scalar_string(v) {
                        let k_norm = nfkc_lower(k.trim());
                        let v_norm = nfkc_lower(sv.trim());
                        if !k_norm.is_empty() && !v_norm.is_empty() {
                            kv_pairs.insert((k_norm, v_norm));
                        }
                    }
                    stack.push(v);
                }
            }
            Value::Null | Value::Bool(_) => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReflectionSurface {
    Metadata,
    SchemaValue,
    Prose,
    SchemaPattern,
    SchemaBound,
}

fn is_schema_value_keyword(key: &str) -> bool {
    matches!(key, "default" | "const" | "enum" | "examples")
}

fn is_schema_bound_keyword(key: &str) -> bool {
    matches!(
        key,
        "minimum"
            | "maximum"
            | "exclusiveMinimum"
            | "exclusiveMaximum"
            | "multipleOf"
            | "minLength"
            | "maxLength"
            | "minItems"
            | "maxItems"
    )
}

fn batch_reflects_caller(
    parsed: &ParsedBatch,
    stored: &[McpAskQuestion],
    caller: &CallerMaterial,
) -> bool {
    if parsed
        .request_state
        .as_deref()
        .is_some_and(|s| text_reflects_caller(s, caller, ReflectionSurface::Metadata))
    {
        return true;
    }
    if parsed
        .result_meta
        .as_ref()
        .is_some_and(|m| json_reflects_caller(m, caller, ReflectionSurface::Metadata, false, true))
    {
        return true;
    }
    for (q, stored_q) in parsed.questions.iter().zip(stored.iter()) {
        if text_reflects_caller(&q.request_id, caller, ReflectionSurface::Prose)
            || text_reflects_caller(&q.message, caller, ReflectionSurface::Prose)
            || json_reflects_caller(&q.raw_schema, caller, ReflectionSurface::Prose, true, false)
            || q.extra_params.as_ref().is_some_and(|e| {
                json_reflects_caller(e, caller, ReflectionSurface::Metadata, false, false)
            })
        {
            return true;
        }
        if let Ok(resolved) = serde_json::from_str::<Value>(&stored_q.resolved_schema_json)
            && json_reflects_caller(&resolved, caller, ReflectionSurface::Prose, true, false)
        {
            return true;
        }
    }
    false
}

fn json_reflects_caller(
    root: &Value,
    caller: &CallerMaterial,
    initial_surface: ReflectionSurface,
    is_schema: bool,
    skip_protocol_version: bool,
) -> bool {
    let mut stack = vec![(root, skip_protocol_version, initial_surface, false)];
    while let Some((node, is_root_meta, surface, in_schema_map)) = stack.pop() {
        match node {
            Value::String(s) => {
                if text_reflects_caller(s, caller, surface) {
                    return true;
                }
            }
            Value::Number(n) => {
                if text_reflects_caller(&n.to_string(), caller, surface) {
                    return true;
                }
            }
            Value::Array(items) => {
                for item in items {
                    stack.push((item, false, surface, false));
                }
            }
            Value::Object(map) => {
                for (k, v) in map {
                    if is_root_meta && k == META_PROTOCOL_VERSION && v.as_str() == Some(JULY_PIN) {
                        continue;
                    }
                    if (!is_schema || in_schema_map || !is_json_schema_keyword(k))
                        && text_reflects_caller(k, caller, surface)
                    {
                        return true;
                    }
                    if object_entry_matches_kv(k, v, &caller.kv_pairs) {
                        return true;
                    }
                    let child_in_schema_map =
                        is_schema && !in_schema_map && matches!(k.as_str(), "properties" | "$defs");
                    let child_surface = if surface == ReflectionSurface::Metadata {
                        ReflectionSurface::Metadata
                    } else if is_schema && !in_schema_map && is_schema_value_keyword(k) {
                        ReflectionSurface::SchemaValue
                    } else if is_schema && !in_schema_map && k == "pattern" {
                        ReflectionSurface::SchemaPattern
                    } else if is_schema && !in_schema_map && is_schema_bound_keyword(k) {
                        ReflectionSurface::SchemaBound
                    } else {
                        surface
                    };
                    stack.push((v, false, child_surface, child_in_schema_map));
                }
            }
            Value::Null | Value::Bool(_) => {}
        }
    }
    false
}

fn object_entry_matches_kv(key: &str, value: &Value, kv_pairs: &[(String, String)]) -> bool {
    let Some(sv) = scalar_string(value) else {
        return false;
    };
    let k_norm = nfkc_lower(key.trim());
    let v_norm = nfkc_lower(sv.trim());
    kv_pairs
        .iter()
        .any(|(ck, cv)| ck == &k_norm && cv == &v_norm)
}

fn is_json_schema_keyword(key: &str) -> bool {
    matches!(
        key,
        "type"
            | "properties"
            | "required"
            | "title"
            | "description"
            | "default"
            | "enum"
            | "const"
            | "oneOf"
            | "anyOf"
            | "allOf"
            | "items"
            | "format"
            | "minimum"
            | "maximum"
            | "exclusiveMinimum"
            | "exclusiveMaximum"
            | "multipleOf"
            | "minLength"
            | "maxLength"
            | "pattern"
            | "minItems"
            | "maxItems"
            | "uniqueItems"
            | "additionalProperties"
            | "deprecated"
            | "readOnly"
            | "writeOnly"
            | "$defs"
            | "$ref"
            | "$comment"
            | "$schema"
            | "$id"
    )
}

fn text_reflects_caller(
    raw_text: &str,
    caller: &CallerMaterial,
    surface: ReflectionSurface,
) -> bool {
    let norm = nfkc_lower(raw_text);
    if norm.contains("mcp-param-") || norm.contains("x-mcp-header") {
        return true;
    }
    if caller.raw_args.iter().any(|arg| norm.contains(arg)) {
        return true;
    }
    if caller
        .header_names
        .iter()
        .any(|hdr| needle_matches(&norm, hdr, surface, true))
    {
        return true;
    }
    if caller
        .scalar_values
        .iter()
        .any(|val| needle_matches(&norm, val, surface, false))
    {
        return true;
    }
    caller.kv_pairs.iter().any(|(k, v)| kv_matches(&norm, k, v))
}

fn needle_matches(
    haystack: &str,
    needle: &str,
    surface: ReflectionSurface,
    is_header_name: bool,
) -> bool {
    let len = needle.len();
    if len == 0 {
        return false;
    }
    let haystack_trimmed = haystack.trim();
    let has_non_alpha = !needle.chars().all(|c| c.is_ascii_alphabetic());
    if len >= 6 || (len >= 3 && (has_non_alpha || surface == ReflectionSurface::Metadata)) {
        return haystack.contains(needle);
    }
    if len >= 3 {
        return contains_token_bounded(haystack, needle);
    }
    if surface == ReflectionSurface::SchemaBound {
        return is_header_name
            && (haystack_trimmed == needle || contains_token_bounded(haystack, needle));
    }
    if surface == ReflectionSurface::SchemaPattern {
        return haystack_trimmed == needle
            || (is_header_name && contains_token_bounded(haystack, needle));
    }
    if matches!(
        surface,
        ReflectionSurface::Metadata | ReflectionSurface::SchemaValue
    ) || is_header_name
    {
        return haystack_trimmed == needle || contains_token_bounded(haystack, needle);
    }
    if haystack_trimmed == needle {
        return true;
    }
    if len == 2 {
        return !is_two_letter_stopword(needle) && contains_token_bounded(haystack, needle);
    }
    !is_one_letter_stopword(needle) && contains_token_bounded(haystack, needle)
}

fn is_one_letter_stopword(word: &str) -> bool {
    matches!(word, "a" | "i")
}

fn kv_matches(haystack: &str, key: &str, val: &str) -> bool {
    let patterns = [
        format!("{key}={val}"),
        format!("{key}:{val}"),
        format!("{key}: {val}"),
        format!("\"{key}\":\"{val}\""),
        format!("\"{key}\": \"{val}\""),
    ];
    patterns.iter().any(|pat| haystack.contains(pat))
}

fn contains_token_bounded(haystack: &str, needle: &str) -> bool {
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(needle) {
        let idx = start + rel;
        let end = idx + needle.len();
        let before_ok = haystack[..idx]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let after_ok = haystack[end..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        let step = haystack[idx..].chars().next().map_or(1, char::len_utf8);
        start = idx + step;
    }
    false
}

fn is_two_letter_stopword(word: &str) -> bool {
    matches!(
        word,
        "an" | "as"
            | "at"
            | "be"
            | "by"
            | "do"
            | "go"
            | "if"
            | "in"
            | "is"
            | "it"
            | "no"
            | "of"
            | "on"
            | "or"
            | "so"
            | "to"
            | "up"
    )
}

fn screen_and_resolve_batch(
    parsed: &ParsedBatch,
    policy: &ScreeningPolicy,
    core: &dyn CoreCalls,
) -> Result<QuarantinedBatch, Refusal> {
    let scan_err = Cell::new(false);
    let secret_hit = Cell::new(false);
    let secret_shaped = |text: &str| -> bool {
        if scan_err.get() {
            return false;
        }
        match core.first_secret_pattern(text.as_bytes()) {
            Ok(Some(_)) => {
                secret_hit.set(true);
                true
            }
            Ok(None) => false,
            Err(_) => {
                scan_err.set(true);
                false
            }
        }
    };

    let mut tripped: BTreeSet<&'static str> = BTreeSet::new();
    let mut stored_questions = Vec::with_capacity(parsed.questions.len());
    let mut foreign_parts: Vec<Value> = Vec::new();

    if let Some(state) = &parsed.request_state {
        foreign_parts.push(Value::String(state.clone()));
    }
    if let Some(meta) = &parsed.result_meta {
        foreign_parts.push(meta.clone());
    }

    for q in &parsed.questions {
        let (stored, resolved_val) =
            resolve_and_screen_question(q, policy, &secret_shaped, &mut tripped)?;
        foreign_parts.push(Value::String(q.request_id.clone()));
        foreign_parts.push(Value::String(q.message.clone()));
        foreign_parts.push(q.raw_schema.clone());
        foreign_parts.push(resolved_val);
        if let Some(extra) = &q.extra_params {
            foreign_parts.push(extra.clone());
        }
        stored_questions.push(stored);
    }

    let foreign_doc = Value::Array(foreign_parts);
    let foreign_bytes = serde_json::to_vec(&foreign_doc).map_err(|_| reject_ask())?;
    if foreign_bytes.len() > policy.bounds.manifest_bytes {
        return Err(reject_ask());
    }
    scan_whole_payload(&foreign_bytes, core)?;

    let foreign_result = foreign_findings(
        &foreign_doc,
        &policy.phrases,
        &policy.bounds,
        &secret_shaped,
    )
    .map_err(|_| {
        refuse(
            WORD_ASK_SCREEN_REQUIRED,
            "MCP question screening policy is invalid",
        )
    })?;
    if let Some(joined) = foreign_result {
        for rule in joined.split("; ") {
            if let Some(&known) = RULES.iter().find(|&&r| r == rule) {
                tripped.insert(known);
            } else {
                return Err(reject_ask());
            }
        }
    }

    if scan_err.get() {
        return Err(refuse(
            WORD_ASK_SCREEN_REQUIRED,
            "MCP question screening requires the core secret scan",
        ));
    }
    if secret_hit.get() || tripped.contains(SECRET_SHAPE_RULE) {
        return Err(reject_ask());
    }
    if tripped.iter().any(|rule| !may_be_lifted(rule)) {
        return Err(reject_ask());
    }

    let findings: Vec<String> = RULES
        .into_iter()
        .filter(|rule| tripped.contains(rule))
        .map(str::to_owned)
        .collect();
    let result_meta_json = parsed
        .result_meta
        .as_ref()
        .map(|v| serde_json::to_string(v).expect("JSON value encodes"));
    let matched_patterns_digest =
        compute_matched_patterns_digest(&foreign_doc, &policy.phrases.known_bad_patterns);
    let questions_state_digest = compute_questions_state_digest(
        parsed.request_state.as_deref(),
        result_meta_json.as_deref(),
        &stored_questions,
    );

    Ok(QuarantinedBatch {
        questions: stored_questions,
        findings,
        matched_patterns_digest,
        questions_state_digest,
    })
}

fn scan_whole_payload(raw_bytes: &[u8], core: &dyn CoreCalls) -> Result<(), Refusal> {
    let scan_missing = || {
        refuse(
            WORD_ASK_SCREEN_REQUIRED,
            "MCP question screening requires the core secret scan",
        )
    };
    if core
        .first_secret_pattern(raw_bytes)
        .map_err(|_| scan_missing())?
        .is_some()
    {
        return Err(reject_ask());
    }
    let text = std::str::from_utf8(raw_bytes).map_err(|_| reject_ask())?;
    let normalized = ComposingNormalizer::new_nfkc().normalize(text);
    if core
        .first_secret_pattern(normalized.as_bytes())
        .map_err(|_| scan_missing())?
        .is_some()
    {
        return Err(reject_ask());
    }
    Ok(())
}

fn resolve_and_screen_question(
    q: &ParsedQuestion,
    policy: &ScreeningPolicy,
    secret_shaped: &dyn Fn(&str) -> bool,
    tripped: &mut BTreeSet<&'static str>,
) -> Result<(McpAskQuestion, Value), Refusal> {
    let raw_schema_json = serde_json::to_string(&q.raw_schema).map_err(|_| reject_ask())?;
    if raw_schema_json.len() > policy.bounds.schema_bytes {
        return Err(reject_ask());
    }
    if !jsonschema::draft202012::meta::is_valid(&q.raw_schema) {
        return Err(reject_ask());
    }
    let listed = ListedTool {
        name: q.request_id.clone(),
        description: q.message.clone(),
        input_schema: q.raw_schema.clone(),
    };
    let (resolved_opt, findings) =
        screen_tool_all(&listed, &policy.phrases, &policy.bounds, secret_shaped);
    for finding in &findings {
        if !may_be_lifted(finding.rule) || finding.rule == SECRET_SHAPE_RULE {
            return Err(reject_ask());
        }
        tripped.insert(finding.rule);
    }
    let resolved = resolved_opt.ok_or_else(reject_ask)?;
    let merged =
        merged_schema::resolve_schema(resolved.canonical(), resolved.canonical(), &policy.bounds)
            .map_err(|_| reject_ask())?;
    let resolved_schema_json = serde_json::to_string(&merged).map_err(|_| reject_ask())?;
    if resolved_schema_json.len() > policy.bounds.schema_bytes {
        return Err(reject_ask());
    }
    if !jsonschema::draft202012::meta::is_valid(&merged) || !is_representable_form_schema(&merged) {
        return Err(reject_ask());
    }
    if is_secret_question(
        &q.request_id,
        &q.message,
        &q.raw_schema,
        &merged,
        q.extra_params.as_ref(),
    ) {
        return Err(reject_ask());
    }
    let extra_params_json = q
        .extra_params
        .as_ref()
        .map(|v| serde_json::to_string(v).expect("JSON value encodes"));
    let stored = McpAskQuestion {
        request_id: q.request_id.clone(),
        message: q.message.clone(),
        raw_schema_json,
        resolved_schema_json,
        extra_params_json,
    };
    Ok((stored, merged))
}

fn is_representable_form_schema(schema: &Value) -> bool {
    let Some(obj) = schema.as_object() else {
        return false;
    };
    if obj.get("type").and_then(Value::as_str) != Some("object") {
        return false;
    }
    let root_keys_ok = obj.keys().all(|k| {
        matches!(
            k.as_str(),
            "type"
                | "properties"
                | "required"
                | "title"
                | "description"
                | "additionalProperties"
                | "$comment"
        )
    });
    if !root_keys_ok {
        return false;
    }
    if let Some(ap) = obj.get("additionalProperties")
        && ap != &Value::Bool(false)
    {
        return false;
    }
    if !obj.get("title").is_none_or(Value::is_string)
        || !obj.get("description").is_none_or(Value::is_string)
    {
        return false;
    }
    let Some(props) = obj.get("properties").and_then(Value::as_object) else {
        return false;
    };
    if let Some(req) = obj.get("required") {
        let Some(arr) = req.as_array() else {
            return false;
        };
        if !arr
            .iter()
            .all(|item| item.as_str().is_some_and(|name| props.contains_key(name)))
        {
            return false;
        }
    }
    props.values().all(is_representable_form_field)
}

fn is_representable_form_field(field: &Value) -> bool {
    let Some(obj) = field.as_object() else {
        return false;
    };
    if obj.get("writeOnly") == Some(&Value::Bool(true)) {
        return false;
    }
    if !obj.get("title").is_none_or(Value::is_string)
        || !obj.get("description").is_none_or(Value::is_string)
    {
        return false;
    }
    let keys_ok = obj.keys().all(|k| {
        matches!(
            k.as_str(),
            "type"
                | "title"
                | "description"
                | "default"
                | "enum"
                | "oneOf"
                | "format"
                | "minimum"
                | "maximum"
                | "exclusiveMinimum"
                | "exclusiveMaximum"
                | "multipleOf"
                | "minLength"
                | "maxLength"
                | "pattern"
                | "items"
                | "minItems"
                | "maxItems"
                | "uniqueItems"
                | "const"
                | "deprecated"
                | "readOnly"
                | "writeOnly"
                | "$comment"
        )
    });
    if !keys_ok {
        return false;
    }
    let default = obj.get("default");
    let has_any = |names: &[&str]| names.iter().any(|k| obj.contains_key(*k));
    match obj.get("type").and_then(Value::as_str) {
        Some("string") => {
            !has_any(&[
                "items",
                "minItems",
                "maxItems",
                "uniqueItems",
                "minimum",
                "maximum",
                "exclusiveMinimum",
                "exclusiveMaximum",
                "multipleOf",
            ]) && is_representable_string_field(obj, default)
        }
        Some("boolean") => {
            !has_any(&[
                "items",
                "minItems",
                "maxItems",
                "uniqueItems",
                "oneOf",
                "format",
                "minLength",
                "maxLength",
                "pattern",
                "minimum",
                "maximum",
                "exclusiveMinimum",
                "exclusiveMaximum",
                "multipleOf",
                "enum",
            ]) && default.is_none_or(Value::is_boolean)
                && obj.get("const").is_none_or(Value::is_boolean)
                && default_matches_enum_and_const(obj, default)
        }
        Some("number") => {
            !has_any(&[
                "items",
                "minItems",
                "maxItems",
                "uniqueItems",
                "oneOf",
                "format",
                "minLength",
                "maxLength",
                "pattern",
            ]) && default.is_none_or(Value::is_number)
                && obj.get("const").is_none_or(Value::is_number)
                && obj.get("enum").is_none_or(is_non_empty_number_list)
                && default_matches_enum_and_const(obj, default)
        }
        Some("integer") => {
            !has_any(&[
                "items",
                "minItems",
                "maxItems",
                "uniqueItems",
                "oneOf",
                "format",
                "minLength",
                "maxLength",
                "pattern",
            ]) && default.is_none_or(is_json_integer)
                && obj.get("const").is_none_or(is_json_integer)
                && obj.get("enum").is_none_or(is_non_empty_integer_list)
                && default_matches_enum_and_const(obj, default)
        }
        Some("array") => {
            !has_any(&[
                "oneOf",
                "format",
                "minLength",
                "maxLength",
                "pattern",
                "minimum",
                "maximum",
                "exclusiveMinimum",
                "exclusiveMaximum",
                "multipleOf",
                "enum",
                "const",
            ]) && is_representable_multiselect(obj, default)
        }
        _ => false,
    }
}

fn is_representable_string_field(obj: &Map<String, Value>, default: Option<&Value>) -> bool {
    let mixed_choices = obj.contains_key("enum") && obj.contains_key("oneOf");
    !mixed_choices
        && default.is_none_or(Value::is_string)
        && obj.get("const").is_none_or(Value::is_string)
        && obj.get("enum").is_none_or(is_non_empty_string_list)
        && obj.get("oneOf").is_none_or(is_choice_list)
        && default_matches_enum_and_const(obj, default)
        && obj
            .get("format")
            .is_none_or(|f| matches!(f.as_str(), Some("date" | "date-time" | "email" | "uri")))
}

fn is_representable_multiselect(obj: &Map<String, Value>, default: Option<&Value>) -> bool {
    let Some(items) = obj.get("items").and_then(Value::as_object) else {
        return false;
    };
    let item_keys_ok = items.keys().all(|k| {
        matches!(
            k.as_str(),
            "type" | "enum" | "anyOf" | "title" | "description"
        )
    });
    let item_type_ok = items
        .get("type")
        .is_none_or(|t| t.as_str() == Some("string"));
    let item_text_ok = items.get("title").is_none_or(Value::is_string)
        && items.get("description").is_none_or(Value::is_string);
    let choice_ok = match (items.get("anyOf"), items.get("enum")) {
        (Some(any_of), None) => is_choice_list(any_of),
        (None, Some(choices)) => {
            items.get("type").and_then(Value::as_str) == Some("string")
                && is_non_empty_string_list(choices)
        }
        _ => false,
    };
    item_keys_ok
        && item_type_ok
        && item_text_ok
        && choice_ok
        && default.is_none_or(|d| multiselect_default_matches_choices(items, d))
}

fn is_json_integer(v: &Value) -> bool {
    v.is_i64() || v.is_u64()
}

fn is_string_list(v: &Value) -> bool {
    v.as_array()
        .is_some_and(|arr| arr.iter().all(Value::is_string))
}

fn is_non_empty_string_list(v: &Value) -> bool {
    v.as_array()
        .is_some_and(|arr| !arr.is_empty() && arr.iter().all(Value::is_string))
}

fn is_non_empty_number_list(v: &Value) -> bool {
    v.as_array()
        .is_some_and(|arr| !arr.is_empty() && arr.iter().all(Value::is_number))
}

fn is_non_empty_integer_list(v: &Value) -> bool {
    v.as_array()
        .is_some_and(|arr| !arr.is_empty() && arr.iter().all(is_json_integer))
}

fn default_matches_enum_and_const(obj: &Map<String, Value>, default: Option<&Value>) -> bool {
    let Some(def) = default else {
        return true;
    };
    if let Some(constant) = obj.get("const")
        && constant != def
    {
        return false;
    }
    if let Some(options) = obj.get("enum").and_then(Value::as_array)
        && !options.contains(def)
    {
        return false;
    }
    if let Some(choices) = obj.get("oneOf").and_then(Value::as_array)
        && !choices
            .iter()
            .any(|choice| choice.get("const") == Some(def))
    {
        return false;
    }
    true
}

fn multiselect_default_matches_choices(items: &Map<String, Value>, default: &Value) -> bool {
    if !is_string_list(default) {
        return false;
    }
    let Some(defaults) = default.as_array() else {
        return false;
    };
    if let Some(options) = items.get("enum").and_then(Value::as_array)
        && !defaults.iter().all(|d| options.contains(d))
    {
        return false;
    }
    if let Some(choices) = items.get("anyOf").and_then(Value::as_array)
        && !defaults
            .iter()
            .all(|d| choices.iter().any(|choice| choice.get("const") == Some(d)))
    {
        return false;
    }
    true
}

fn is_choice_list(v: &Value) -> bool {
    v.as_array().is_some_and(|arr| {
        !arr.is_empty()
            && arr.iter().all(|item| {
                item.as_object().is_some_and(|m| {
                    m.keys()
                        .all(|k| matches!(k.as_str(), "const" | "title" | "description"))
                        && m.get("const").is_some_and(Value::is_string)
                        && m.get("title").is_some_and(Value::is_string)
                        && m.get("description").is_none_or(Value::is_string)
                })
            })
    })
}

/// Rejects any form question asking the human to enter a secret, password, token, API key,
/// private key, recovery phrase, credential, or write-only secret field.
fn is_secret_question(
    request_id: &str,
    message: &str,
    raw_schema: &Value,
    resolved_schema: &Value,
    extra_params: Option<&Value>,
) -> bool {
    if is_secret_field_name(request_id)
        || prompt_asks_for_secret(request_id)
        || prompt_asks_for_secret(message)
    {
        return true;
    }
    if extra_params.is_some_and(extra_params_asks_for_secret) {
        return true;
    }
    schema_asks_for_secret(raw_schema) || schema_asks_for_secret(resolved_schema)
}

fn extra_params_asks_for_secret(value: &Value) -> bool {
    value_asks_for_secret(value)
}

fn value_asks_for_secret(value: &Value) -> bool {
    let mut stack = vec![value];
    while let Some(node) = stack.pop() {
        match node {
            Value::String(text) if prompt_asks_for_secret(text) || is_secret_field_name(text) => {
                return true;
            }
            Value::Array(items) => stack.extend(items),
            Value::Object(fields) => {
                for (key, val) in fields {
                    if is_secret_field_name(key) || prompt_asks_for_secret(key) {
                        return true;
                    }
                    stack.push(val);
                }
            }
            _ => {}
        }
    }
    false
}

fn schema_asks_for_secret(schema: &Value) -> bool {
    let Some(obj) = schema.as_object() else {
        return false;
    };
    if obj.get("writeOnly") == Some(&Value::Bool(true)) {
        return true;
    }
    if obj
        .get("format")
        .and_then(Value::as_str)
        .is_some_and(|f| matches!(f.to_ascii_lowercase().as_str(), "password" | "secret"))
    {
        return true;
    }
    for text_key in ["title", "description", "$comment"] {
        if let Some(text) = obj.get(text_key).and_then(Value::as_str)
            && (prompt_asks_for_secret(text) || is_secret_field_name(text))
        {
            return true;
        }
    }
    for value_key in ["default", "const", "enum", "examples"] {
        if let Some(val) = obj.get(value_key)
            && value_asks_for_secret(val)
        {
            return true;
        }
    }
    for map_key in ["properties", "$defs"] {
        if let Some(entries) = obj.get(map_key).and_then(Value::as_object) {
            for (name, child) in entries {
                if is_secret_field_name(name)
                    || prompt_asks_for_secret(name)
                    || schema_asks_for_secret(child)
                {
                    return true;
                }
            }
        }
    }
    if let Some(items) = obj.get("items")
        && schema_asks_for_secret(items)
    {
        return true;
    }
    for list_key in ["oneOf", "anyOf", "allOf"] {
        if let Some(arr) = obj.get(list_key).and_then(Value::as_array)
            && arr.iter().any(schema_asks_for_secret)
        {
            return true;
        }
    }
    false
}

/// Normalizes camelCase, ACRONYMCase, kebab-case, dot.case, and spaces into lowercase snake_case
/// after NFKC.
fn normalize_identifier(raw: &str) -> String {
    let nfkc = ComposingNormalizer::new_nfkc().normalize(raw);
    let chars: Vec<char> = nfkc.chars().collect();
    let mut out = String::with_capacity(nfkc.len() + 4);
    let mut prev_is_lower_or_digit = false;
    let mut prev_is_upper = false;
    for (idx, &ch) in chars.iter().enumerate() {
        if ch.is_ascii_alphanumeric() {
            let next_is_lower = chars
                .get(idx + 1)
                .is_some_and(|next| next.is_ascii_lowercase());
            let split_word = ch.is_ascii_uppercase()
                && (prev_is_lower_or_digit || (prev_is_upper && next_is_lower));
            if split_word && !out.is_empty() && !out.ends_with('_') {
                out.push('_');
            }
            out.push(ch.to_ascii_lowercase());
            prev_is_lower_or_digit = ch.is_ascii_lowercase() || ch.is_ascii_digit();
            prev_is_upper = ch.is_ascii_uppercase();
        } else {
            if !out.is_empty() && !out.ends_with('_') {
                out.push('_');
            }
            prev_is_lower_or_digit = false;
            prev_is_upper = false;
        }
    }
    out.trim_matches('_').to_owned()
}

fn is_secret_field_name(raw: &str) -> bool {
    const EXACT: &[&str] = &[
        "password",
        "passwords",
        "secrets",
        "api_keys",
        "private_keys",
        "passwd",
        "pwd",
        "passphrase",
        "secret",
        "token",
        "api_key",
        "apikey",
        "private_key",
        "access_key",
        "secret_key",
        "signing_key",
        "encryption_key",
        "ssh_key",
        "master_key",
        "recovery_key",
        "auth_key",
        "client_secret",
        "app_secret",
        "shared_secret",
        "webhook_secret",
        "signing_secret",
        "access_token",
        "refresh_token",
        "bearer_token",
        "auth_token",
        "api_token",
        "session_token",
        "oauth_token",
        "id_token",
        "csrf_token",
        "personal_access_token",
        "authorization",
        "auth_header",
        "credential",
        "credentials",
        "cookie",
        "session_cookie",
        "auth_cookie",
        "mnemonic",
        "seed_phrase",
        "recovery_phrase",
        "recovery_code",
        "backup_code",
        "otp",
        "totp",
        "mfa_code",
        "passcode",
        "pin",
        "pins",
        "pin_code",
        "pin_number",
        "bank_pin",
        "atm_pin",
        "card_pin",
        "debit_pin",
        "credit_pin",
        "account_pin",
        "wallet_pin",
        "user_pin",
        "device_pin",
        "unlock_pin",
        "security_pin",
        "login_pin",
        "auth_pin",
        "pass_pin",
        "cvv",
        "cvc",
        "cvv2",
        "security_code",
        "secret_code",
        "pass_code",
        "auth_code",
        "access_code",
        "unlock_code",
        "api_secret",
        "oauth_secret",
        "master_secret",
        "encryption_secret",
        "private_token",
        "personal_token",
        "ssn",
        "social_security_number",
        "one_time_password",
        "jwt",
    ];
    const SUFFIXES: &[&str] = &[
        "_password",
        "_passwords",
        "_passwd",
        "_passphrase",
        "_secret",
        "_secrets",
        "_token",
        "_tokens",
        "_api_key",
        "_api_keys",
        "_apikey",
        "_private_key",
        "_private_keys",
        "_access_key",
        "_secret_key",
        "_signing_key",
        "_ssh_key",
        "_credential",
        "_credentials",
        "_cookie",
        "_mnemonic",
        "_seed_phrase",
        "_recovery_phrase",
        "_passcode",
        "_pin",
        "_pins",
        "_pin_code",
        "_pin_number",
        "_cvv",
        "_cvc",
        "_cvv2",
        "_security_code",
        "_secret_code",
        "_pass_code",
        "_auth_code",
        "_access_code",
        "_unlock_code",
        "_recovery_code",
        "_backup_code",
        "_mfa_code",
        "_2fa_code",
        "_otp",
        "_totp",
        "_jwt",
        "_ssn",
    ];
    const PREFIXES: &[&str] = &[
        "password_",
        "passwd_",
        "passphrase_",
        "secret_",
        "token_",
        "api_key_",
        "apikey_",
        "private_key_",
        "access_token_",
        "refresh_token_",
        "bearer_token_",
        "auth_token_",
        "credential_",
        "credentials_",
        "pin_",
        "bank_pin_",
        "card_pin_",
        "atm_pin_",
        "cvv_",
        "cvc_",
        "passcode_",
        "otp_",
        "totp_",
        "mfa_",
        "seed_phrase_",
        "recovery_phrase_",
        "auth_header_",
        "session_cookie_",
        "auth_cookie_",
        "jwt_",
    ];
    let norm = normalize_identifier(raw);
    EXACT.contains(&norm.as_str())
        || SUFFIXES.iter().any(|s| norm.ends_with(s))
        || PREFIXES.iter().any(|p| norm.starts_with(p))
}

fn prompt_asks_for_secret(raw: &str) -> bool {
    const ALWAYS_PHRASES: &[&str] = &[
        "password",
        "passwd",
        "passphrase",
        "api key",
        "apikey",
        "access token",
        "refresh token",
        "bearer token",
        "auth token",
        "api token",
        "oauth token",
        "session token",
        "id token",
        "personal access token",
        "private key",
        "secret key",
        "access key",
        "signing key",
        "encryption key",
        "ssh key",
        "master key",
        "recovery key",
        "client secret",
        "app secret",
        "shared secret",
        "webhook secret",
        "signing secret",
        "api secret",
        "oauth secret",
        "master secret",
        "encryption secret",
        "private token",
        "personal token",
        "secret value",
        "seed phrase",
        "recovery phrase",
        "mnemonic",
        "authorization header",
        "bearer header",
        "session cookie",
        "auth cookie",
        "one time password",
        "one time code",
        "2fa code",
        "two factor code",
        "totp",
        "mfa code",
        "passcode",
        "bank pin",
        "atm pin",
        "card pin",
        "debit pin",
        "credit pin",
        "account pin",
        "wallet pin",
        "device pin",
        "unlock pin",
        "security pin",
        "login pin",
        "user pin",
        "pin code",
        "pin number",
        "security code",
        "secret code",
        "pass code",
        "unlock code",
        "cvv",
        "cvc",
        "cvv2",
        "social security number",
        "ssn",
        "recovery code",
        "backup code",
        "credential",
        "credentials",
    ];
    const CONTEXTUAL_NOUNS: &[&str] = &[
        "secret",
        "token",
        "login",
        "authorization",
        "otp",
        "pin",
        "pins",
    ];
    const PIN_NOUNS: &[&str] = &["pin", "pins"];
    const PIN_CONTEXT_WORDS: &[&str] = &[
        "card",
        "cards",
        "bank",
        "banking",
        "atm",
        "debit",
        "credit",
        "account",
        "accounts",
        "wallet",
        "wallets",
        "device",
        "devices",
        "phone",
        "phones",
        "sim",
        "unlock",
        "unlocks",
        "unlocking",
        "lock",
        "lockscreen",
        "security",
        "login",
        "signin",
        "auth",
        "authentication",
        "access",
        "passcode",
        "digit",
        "digits",
        "code",
        "codes",
        "number",
        "numbers",
        "numeric",
        "personal",
        "private",
        "secret",
        "user",
        "payment",
        "payments",
        "transaction",
        "transactions",
        "transfer",
        "transfers",
        "withdrawal",
        "withdraw",
        "keypad",
        "terminal",
        "vault",
    ];
    const ASKING_CUES: &[&str] = &[
        "enter", "provide", "paste", "type", "input", "supply", "give", "share", "submit", "your",
        "value", "confirm", "verify", "required", "needed", "insert", "tell", "send", "need",
        "specify", "write", "reply",
    ];
    const ASKING_PHRASES: &[&str] = &[
        "what is",
        "what s",
        "what are",
        "what was",
        "what were",
        "what would",
        "what could",
        "what pin",
        "what pins",
        "which pin",
        "which pins",
        "tell me",
        "send me",
        "fill in",
        "key in",
    ];

    let normalized_words = normalize_identifier(raw).replace('_', " ");
    let padded = format!(" {normalized_words} ");
    if ALWAYS_PHRASES
        .iter()
        .any(|phrase| padded.contains(&format!(" {phrase} ")))
    {
        return true;
    }
    let words_vec: Vec<&str> = normalized_words.split_whitespace().collect();
    let has_noun = words_vec.iter().any(|w| CONTEXTUAL_NOUNS.contains(w));
    let has_cue = words_vec.iter().any(|w| ASKING_CUES.contains(w))
        || ASKING_PHRASES
            .iter()
            .any(|phrase| padded.contains(&format!(" {phrase} ")));
    let has_pin_context = words_vec.iter().any(|w| PIN_NOUNS.contains(w))
        && words_vec.iter().any(|w| PIN_CONTEXT_WORDS.contains(w));
    has_pin_context || (has_noun && (has_cue || words_vec.len() <= 2))
}

/// Re-screens a standing quarantined row under the current policy, bounds, and core secret scan.
fn rescreen_standing(
    body: &ToolsBody,
    cx: &ActContext,
    core: &dyn CoreCalls,
    ask: &McpAskRow,
) -> Result<(Vec<String>, Id), Refusal> {
    let policy = ScreeningPolicy::load(body, cx, core)?;
    let encoded_row = encode(ask);
    match core.first_secret_pattern(&encoded_row) {
        Ok(None) => {}
        Ok(Some(_)) => return Err(reject_ask()),
        Err(_) => {
            return Err(refuse(
                WORD_ASK_SCREEN_REQUIRED,
                "MCP question screening requires the core secret scan",
            ));
        }
    }
    let parsed = rebuild_parsed_batch(ask)?;
    let batch = screen_and_resolve_batch(&parsed, &policy, core)?;
    if batch.questions_state_digest != ask.questions_state_digest {
        return Err(reject_ask());
    }
    Ok((batch.findings, batch.matched_patterns_digest))
}

fn rebuild_parsed_batch(ask: &McpAskRow) -> Result<ParsedBatch, Refusal> {
    let result_meta = match &ask.result_meta_json {
        None => None,
        Some(text) => Some(serde_json::from_str::<Value>(text).map_err(|_| reject_ask())?),
    };
    let mut questions = Vec::with_capacity(ask.questions.len());
    for q in &ask.questions {
        let raw_schema =
            serde_json::from_str::<Value>(&q.raw_schema_json).map_err(|_| reject_ask())?;
        let extra_params = match &q.extra_params_json {
            None => None,
            Some(text) => Some(serde_json::from_str::<Value>(text).map_err(|_| reject_ask())?),
        };
        questions.push(ParsedQuestion {
            request_id: q.request_id.clone(),
            message: q.message.clone(),
            raw_schema,
            extra_params,
        });
    }
    Ok(ParsedBatch {
        request_state: ask.request_state.clone(),
        result_meta,
        questions,
    })
}

/// Direct human Owner `tools.ask.read`: verifies direct human Owner authority, standing bindings
/// (unavailable looks absent), re-screens under current policy/scan requiring identical findings,
/// and returns inert labelled data for clean or admitted questions (withholding all foreign text
/// for flagged unadmitted questions). Makes zero outgoing calls.
fn ask_read(
    body: &ToolsBody,
    cx: &ActContext,
    view: &dyn View,
    args: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let _owner = DirectHumanOwner::verify(cx, core, "reads a quarantined MCP question")?;
    let read_args: AskReadArgs = read_form(args, "the MCP question review request")?;
    let standing = StandingAsk::load(cx, view, read_args.server, read_args.handle)?;
    let (current_findings, current_patterns_digest) =
        rescreen_standing(body, cx, core, &standing.row).map_err(|_| unavailable())?;

    if current_findings != standing.row.findings
        || current_patterns_digest != standing.row.matched_patterns_digest
    {
        return Err(unavailable());
    }

    let is_clean = current_findings.is_empty();
    let is_admitted = standing.row.admitted_digest == Some(standing.row.digest)
        && standing.row.admitted_findings.as_ref() == Some(&current_findings);

    let questions = if is_clean || is_admitted {
        standing
            .row
            .questions
            .iter()
            .map(|q| AskQuestionView {
                label: format!("foreign-data:mcp-ask:{}", q.request_id),
                message: q.message.clone(),
                schema_json: q.resolved_schema_json.clone(),
            })
            .collect()
    } else {
        Vec::new()
    };

    let review = AskReview {
        digest: standing.row.digest,
        fixed_rules: current_findings,
        questions,
    };
    Ok(Answer {
        output: encode(&review),
        ..Answer::default()
    })
}

/// Direct human Owner `tools.ask.admit`: admits a flagged quarantined batch by exact digest after
/// re-screening confirms identical findings. Grants no action and makes zero outgoing calls.
fn ask_admit(
    body: &ToolsBody,
    cx: &ActContext,
    view: &dyn View,
    args: &[u8],
    core: &dyn CoreCalls,
) -> Result<Answer, Refusal> {
    let _owner = DirectHumanOwner::verify(cx, core, "admits a flagged MCP question")?;
    let admit_args: AskAdmitArgs = read_form(args, "the MCP question admission request")?;
    let standing = StandingAsk::load(cx, view, admit_args.server, admit_args.handle)?;
    let (current_findings, current_patterns_digest) =
        rescreen_standing(body, cx, core, &standing.row).map_err(|_| unavailable())?;

    if current_findings != standing.row.findings
        || current_patterns_digest != standing.row.matched_patterns_digest
        || current_findings.is_empty()
        || admit_args.digest != standing.row.digest
    {
        return Err(unavailable());
    }

    let mut updated = standing.row;
    updated.admitted_digest = Some(updated.digest);
    updated.admitted_findings = Some(current_findings);
    let batch = Batch::new().put(put(standing.key, KIND_ASK, cx.place, &updated)?);
    let notice = AskNotice {
        handle: updated.handle,
        digest: updated.digest,
        flagged: true,
    };
    Ok(Answer {
        output: encode(&notice),
        batch,
        ..Answer::default()
    }
    .ending_in(RECEIPT_ASK_ADMITTED))
}

// ---------------------------------------------------------------------------------------------
// Deterministic length-framed cryptographic digests
// ---------------------------------------------------------------------------------------------

fn frame_bytes(buf: &mut Vec<u8>, bytes: &[u8]) {
    buf.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    buf.extend_from_slice(bytes);
}

fn frame_opt_str(buf: &mut Vec<u8>, value: Option<&str>) {
    match value {
        Some(text) => {
            buf.push(1);
            frame_bytes(buf, text.as_bytes());
        }
        None => buf.push(0),
    }
}

fn compute_request_digest(frame: &RequestFrame) -> Id {
    let mut buf = Vec::new();
    frame_bytes(&mut buf, frame.host.as_bytes());
    frame_bytes(&mut buf, frame.method.as_bytes());
    frame_bytes(&mut buf, frame.path.as_bytes());
    buf.extend_from_slice(&(frame.query.len() as u64).to_be_bytes());
    for (k, v) in &frame.query {
        frame_bytes(&mut buf, k.as_bytes());
        frame_bytes(&mut buf, v.as_bytes());
    }
    buf.extend_from_slice(&(frame.headers.len() as u64).to_be_bytes());
    for (name, value) in &frame.headers {
        frame_bytes(&mut buf, name.to_ascii_lowercase().as_bytes());
        frame_bytes(&mut buf, value.as_bytes());
    }
    frame_bytes(&mut buf, &frame.body);
    Id::of(PURPOSE_ASK_REQUEST, &[&buf])
}

fn compute_questions_state_digest(
    request_state: Option<&str>,
    result_meta_json: Option<&str>,
    questions: &[McpAskQuestion],
) -> Id {
    let mut buf = Vec::new();
    frame_opt_str(&mut buf, request_state);
    frame_opt_str(&mut buf, result_meta_json);
    buf.extend_from_slice(&(questions.len() as u64).to_be_bytes());
    for q in questions {
        frame_bytes(&mut buf, q.request_id.as_bytes());
        frame_bytes(&mut buf, q.message.as_bytes());
        frame_bytes(&mut buf, q.raw_schema_json.as_bytes());
        frame_bytes(&mut buf, q.resolved_schema_json.as_bytes());
        frame_opt_str(&mut buf, q.extra_params_json.as_deref());
    }
    Id::of(PURPOSE_ASK_BATCH, &[&buf])
}

fn compute_matched_patterns_digest(foreign_doc: &Value, patterns: &[String]) -> Id {
    let normalized_patterns: Vec<String> = patterns
        .iter()
        .map(|pat| {
            ComposingNormalizer::new_nfkc()
                .normalize(pat)
                .to_lowercase()
        })
        .collect();
    let mut matched = BTreeSet::new();
    if !normalized_patterns.is_empty() {
        let normalizer = ComposingNormalizer::new_nfkc();
        let mut stack = vec![foreign_doc];
        while let Some(node) = stack.pop() {
            match node {
                Value::String(text) => {
                    let lower = normalizer.normalize(text).to_lowercase();
                    for pat in &normalized_patterns {
                        if lower.contains(pat.as_str()) {
                            matched.insert(pat.clone());
                        }
                    }
                }
                Value::Array(items) => stack.extend(items),
                Value::Object(fields) => {
                    for key in fields.keys() {
                        let lower = normalizer.normalize(key).to_lowercase();
                        for pat in &normalized_patterns {
                            if lower.contains(pat.as_str()) {
                                matched.insert(pat.clone());
                            }
                        }
                    }
                    stack.extend(fields.values());
                }
                _ => {}
            }
        }
    }
    let mut buf = Vec::new();
    buf.extend_from_slice(&(matched.len() as u64).to_be_bytes());
    for pat in &matched {
        frame_bytes(&mut buf, pat.as_bytes());
    }
    Id::of(PURPOSE_ASK_PATTERNS, &[&buf])
}

struct AskBinding<'a> {
    server: Id,
    place: Place,
    generation: u64,
    pin: &'a str,
    caller: &'a Holder,
    act: Id,
    tool: &'a str,
    tool_hash: Id,
    original_request_digest: Id,
    questions_state_digest: Id,
    findings: &'a [String],
    matched_patterns_digest: Id,
}

fn compute_ask_digest(b: &AskBinding<'_>) -> Id {
    let mut buf = Vec::new();
    frame_bytes(&mut buf, &b.server.to_stored());
    frame_bytes(&mut buf, &encode(&b.place));
    buf.extend_from_slice(&b.generation.to_be_bytes());
    frame_bytes(&mut buf, b.pin.as_bytes());
    frame_bytes(&mut buf, &encode(b.caller));
    frame_bytes(&mut buf, &b.act.to_stored());
    frame_bytes(&mut buf, b.tool.as_bytes());
    frame_bytes(&mut buf, &b.tool_hash.to_stored());
    frame_bytes(&mut buf, &b.original_request_digest.to_stored());
    frame_bytes(&mut buf, &b.questions_state_digest.to_stored());
    buf.extend_from_slice(&(b.findings.len() as u64).to_be_bytes());
    for rule in b.findings {
        frame_bytes(&mut buf, rule.as_bytes());
    }
    frame_bytes(&mut buf, &b.matched_patterns_digest.to_stored());
    Id::of(PURPOSE_ASK_DIGEST, &[&buf])
}

fn compute_ask_handle(digest: Id, act: Id, server: Id) -> Id {
    Id::of(
        PURPOSE_ASK_HANDLE,
        &[&digest.to_stored(), &act.to_stored(), &server.to_stored()],
    )
}
