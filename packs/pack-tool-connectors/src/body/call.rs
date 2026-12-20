//! The three call verbs: what is checked before a request is made, the request of each transport, and the reply.
//!
//! The order of the checks is the order a caller is told in: the server and the tool are there; the server is in
//! force; the tool is admitted; the hash named is the current one; that exact shape is vouched for; it states no
//! price (none can be held yet); the mode it was accepted under is one the pack can honour; the verb is the one of
//! the tool's class; a destructive tool is previewed first. Then the pack FAILS CLOSED on what it cannot honour: a
//! call of a tool whose data ceiling would bind is refused (G8), and so is every call of a tool ADMITTED as a write,
//! a send or a destructive tool, under any verb and for a module before its plan is asked, whose outcome no entry can
//! take yet (G19). Only a read of a tool admitted as Read whose ceiling does not bind makes a request.

use super::life::stale;
use super::listing::{endpoint_parts, json_rpc_frame, planned_within, with_login};
use super::{ToolsBody, encode, refuse, server_row, tool_row};
use crate::forms::*;
use crate::http_call::{
    HEADERS_NO_TOOL_CARRIES, HttpAnswer, ToolReply, http_call_request, read_http_answer,
    request_headers, split_header_arguments,
};
use crate::http_operation::HttpOperation;
use crate::{keys, ports, reply_wire, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CoreCalls, FarAnswer, PortAnswer, PortCall, RequestFrame};
use serde_json::{Value, json};

/// The most requests one call of a module's tool is planned as. A ceiling in code: it keeps one act finite and
/// is no policy.
const MOST_REQUESTS_OF_ONE_CALL: usize = 64;

fn reply(tool: ToolReply) -> CallReply {
    let text = |value: &Value| serde_json::to_string(value).expect("a JSON value encodes");
    CallReply {
        content: text(&tool.content),
        structured_content: tool.structured_content.as_ref().map(text),
        is_error: tool.is_error || tool.rpc_error.is_some(),
    }
}

impl ToolsBody {
    fn check_qualified(
        &self,
        cx: &ActContext,
        view: &dyn View,
        server: core_pack_api::base::fingerprint::Id,
        server_name: &str,
        tool: &ToolRow,
    ) -> Result<(), Refusal> {
        let qualified = super::qualification(view, server).is_some_and(|q| {
            super::qualification_is_valid(&q, server_name) && q.shapes.contains(&tool.hash)
        });
        let must_qualify = super::modern::requalification_required(view, server);
        if !qualified && (must_qualify || !self.switch(cx, &keys::CALL_UNQUALIFIED)) {
            let msg = format!(
                "neither the probes nor the Owner vouched for this tool as it stands ({}); the Setting {} lets a call through without",
                verbs::ATTEST,
                keys::CALL_UNQUALIFIED
            );
            return Err(refuse(words::NOT_ADMITTED, msg));
        }
        Ok(())
    }

    pub(super) fn call_tool(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        args: CallArgs,
        class: ToolClass,
    ) -> Result<Answer, Refusal> {
        let (at, server) = server_row(cx, view, args.server)?;
        let (_, _, tool) = tool_row(cx, view, args.server, &args.tool)?;
        if super::modern::is_july_requests(&server) {
            return super::modern::read(self, cx, view, core, &args, &at, &server, &tool, class);
        }
        super::modern::guard_live_server(cx, view, args.server, &at, &server)?;
        let not_admitted = |why: String| refuse(words::NOT_ADMITTED, why);
        if !matches!(server.state, ServerState::Stamped | ServerState::Active) {
            return Err(not_admitted(
                "the server has no accepted slate, or it is switched off".into(),
            ));
        }
        if tool.state != ToolState::Admitted {
            return Err(not_admitted(
                "the tool is not admitted by an accepted slate".into(),
            ));
        }
        if tool.hash != args.hash {
            return Err(stale(&tool.hash));
        }
        // A qualification is of the exact shape: the receipt names the tool shapes it was made for, and a shape
        // admitted or changed since waits for its own (old `lifecycle/manifest_ops.rs`).
        self.check_qualified(cx, view, args.server, &server.name, &tool)?;
        // A stated price is held on the payer's line before the request, or no request is made: no line can hold a
        // tool's price yet (TOOLS-N1), so a call of a priced tool is refused here.
        if tool.price_micros.is_some() {
            return Err(not_admitted("the tool states a price, and no payer's line can hold it before the request yet (the pack's need TOOLS-N1)".into()));
        }
        // The slate's row gave the tool a mode. "Always ask" and "ask when unsure" are asks about ONE tool, and a
        // row that names no mode keeps the ask of its class (the slate drafts none for an irreversible or
        // header-bearing tool): no call of one tool can be held to any of them yet. Only a tool whose row says
        // "always allow" is called; any other is refused before anything is planned.
        if tool.accepted_mode != Some(crate::slate_forms::Mode::AlwaysAllow) {
            let mode = tool.accepted_mode.map_or_else(
                || "of its class (its row names none and keeps its ask)".to_owned(),
                |mode| format!("{mode:?}"),
            );
            return Err(refuse(
                words::MODE_NOT_HONOURED,
                format!(
                    "the tool was accepted under the mode {mode}, which no call of one tool can be held to yet: it waits for a Check-in mode row that names one tool (the trial's CR-connectors-1); nothing is planned and nothing is sent"
                ),
            ));
        }
        // A tool that sends is a send: called under the send verb alone (old open-world guard). A module's batch
        // says its own class, so its check waits for the plan; every other tool's class is its row's.
        let described = called_as(tool.class, tool.stays_inside);
        // FAIL CLOSED ON THE ADMITTED CLASS (the ruling on the second reading's MED): a module's tool admitted as
        // anything but Read is refused for its outcome (G19) under every verb, BEFORE its plan is asked. A plan
        // may lower its batch to Read; that does not make the tool a read, and the caller's arguments reach no
        // module.
        if matches!(server.transport, Transport::Module { .. }) && described != ToolClass::Read {
            return Err(outcome_not_taken(described));
        }
        if !matches!(server.transport, Transport::Module { .. }) && described != class {
            return Err(wrong_class(described, None));
        }
        let bounds = self.bounds(cx);
        let unreadable = |why: String| refuse(words::INPUT_UNREADABLE, why);
        // The requests of this one call, by transport. The repeat-safe key is the act's id.
        let key = super::hex(&cx.act);
        let mut set_by: Option<u32> = None;
        // The path of each request as the tool was ADMITTED with it, for the preview: no argument of the caller.
        let admitted_paths: Vec<String>;
        let frames: Vec<RequestFrame> = match &server.transport {
            Transport::Described { endpoint } => {
                let operation: HttpOperation = tool
                    .http
                    .as_deref()
                    .and_then(|text| serde_json::from_str(text).ok())
                    .ok_or_else(|| unreadable("the tool's row names no operation".into()))?;
                // The header arguments come out of the JSON and travel as the headers the Owner approved.
                let schema: Value = serde_json::from_str(&tool.input_schema)
                    .map_err(|_| unreadable("the tool's schema does not read".into()))?;
                let (arguments, header_arguments) =
                    split_header_arguments(&schema, &args.arguments).map_err(unreadable)?;
                if let Some((name, _)) = header_arguments
                    .iter()
                    .find(|(name, _)| !tool.header_parameters.contains(name))
                {
                    return Err(not_admitted(format!(
                        "the header {name} is not one the Owner approved for this tool"
                    )));
                }
                let request =
                    http_call_request(endpoint, &operation, arguments.as_bytes(), &bounds)
                        .map_err(unreadable)?;
                let url = url::Url::parse(&request.url)
                    .map_err(|_| unreadable("the call's address does not read".into()))?;
                let (host, under) = endpoint_parts(endpoint)?;
                admitted_paths = vec![format!("{}{}", under.trim_end_matches('/'), operation.path)];
                let mut headers = request_headers(&header_arguments, &operation, Some(&key))
                    .ok_or_else(|| unreadable("a header of the call is not a header".into()))?;
                headers.push(("accept".into(), "application/json".into()));
                if request.body.is_some() {
                    headers.push(("content-type".into(), "application/json".into()));
                }
                let query = url
                    .query_pairs()
                    .map(|(name, value)| (name.into_owned(), value.into_owned()))
                    .collect();
                vec![RequestFrame {
                    host,
                    method: request.method.as_str().into(),
                    path: url.path().to_owned(),
                    query,
                    headers,
                    body: request.body.unwrap_or_default(),
                    ..RequestFrame::default()
                }]
            }
            Transport::Requests { endpoint } => {
                let schema: Value = serde_json::from_str(&tool.input_schema)
                    .map_err(|_| unreadable("the tool's schema does not read".into()))?;
                let (arguments, header_arguments) =
                    split_header_arguments(&schema, &args.arguments).map_err(unreadable)?;
                if let Some((name, _)) = header_arguments
                    .iter()
                    .find(|(name, _)| !tool.header_parameters.contains(name))
                {
                    return Err(not_admitted(format!(
                        "the header {name} is not one the Owner approved for this tool"
                    )));
                }
                let arguments: Value = serde_json::from_str(&arguments)
                    .map_err(|_| unreadable("the call's arguments are not JSON".into()))?;
                let mut frame = json_rpc_frame(
                    endpoint,
                    &server.revision,
                    &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool.name, "arguments": arguments}}),
                )?;
                frame.headers.extend(header_arguments);
                admitted_paths = vec![frame.path.clone()];
                vec![frame]
            }
            Transport::Module { pack } => {
                let plan = encode(&ModulePlan {
                    tool: tool.name.clone(),
                    arguments: args.arguments.clone(),
                    repeat_safe_key: cx.act,
                });
                let planned = match core.call_port(
                    &PortCall::new(ports::MODULE, ports::MODULE_PLAN).filled_by(pack.clone()),
                    &plan,
                    None,
                ) {
                    PortAnswer::Held(held) => return Ok(Answer::waiting_on(held)),
                    other => other.answered()?,
                };
                let planned: ModulePlanned = postcard::from_bytes(&planned).map_err(|_| {
                    unreadable("the module's plan does not read as its form".into())
                })?;
                // The class of a batch is read from the batch, the strictest winning; unsaid, it is the strictest the
                // tool describes. A class not within the one described (Send and Destructive are each their own
                // class, neither within the other) is not admitted; any verb but its own is refused, before
                // anything leaves (the ruling on the brief's G27).
                let batch = planned.class.unwrap_or(described);
                if !batch.within(described, sends_outward(tool.class, tool.stays_inside)) {
                    return Err(not_admitted(format!(
                        "the module planned a {batch:?} batch for a tool admitted as at most {described:?}"
                    )));
                }
                if batch != class {
                    return Err(wrong_class(
                        batch,
                        planned
                            .class_set_by
                            .and_then(|i| planned.requests.get(i as usize)),
                    ));
                }
                set_by = planned
                    .class_set_by
                    .filter(|i| (*i as usize) < planned.requests.len());
                if planned.requests.len() > MOST_REQUESTS_OF_ONE_CALL {
                    return Err(unreadable(format!(
                        "the module planned more than {MOST_REQUESTS_OF_ONE_CALL} requests for one call"
                    )));
                }
                // What was admitted is the tool with the request shapes it described: a plan is a wish of the
                // module's, and a request outside those shapes is not made.
                let shapes: Vec<ModuleRequestShape> = tool
                    .http
                    .as_deref()
                    .and_then(|text| serde_json::from_str(text).ok())
                    .unwrap_or_default();
                if let Some(outside) = planned
                    .requests
                    .iter()
                    .find(|r| !planned_within(&shapes, &r.host, &r.method, &r.path))
                {
                    return Err(not_admitted(format!(
                        "the module planned a {} request that the tool's admitted request shapes do not cover",
                        outside.method
                    )));
                }
                // A planned header is one of the names approved with the tool; a credential's is never planned.
                let approved = |name: &str| {
                    tool.header_parameters
                        .iter()
                        .any(|header| header.eq_ignore_ascii_case(name))
                        && !HEADERS_NO_TOOL_CARRIES
                            .iter()
                            .any(|header| header.eq_ignore_ascii_case(name))
                };
                if let Some((name, _)) = planned
                    .requests
                    .iter()
                    .flat_map(|r| &r.headers)
                    .find(|(name, _)| !approved(name))
                {
                    return Err(not_admitted(format!(
                        "the module planned the header {name}, which is not one the Owner approved for this tool"
                    )));
                }
                admitted_paths = planned
                    .requests
                    .iter()
                    .map(|r| {
                        shapes
                            .iter()
                            .find(|shape| {
                                planned_within(
                                    std::slice::from_ref(shape),
                                    &r.host,
                                    &r.method,
                                    &r.path,
                                )
                            })
                            .map_or_else(String::new, |shape| shape.path.clone())
                    })
                    .collect();
                planned
                    .requests
                    .into_iter()
                    .map(|r| RequestFrame {
                        host: r.host,
                        method: r.method,
                        path: r.path,
                        query: r.query,
                        headers: r.headers,
                        body: r.body,
                        ..RequestFrame::default()
                    })
                    .collect()
            }
            Transport::ChildProcess => {
                return Err(refuse(
                    words::TRANSPORT_NOT_BUILT,
                    "a server that is a child process waits for the runner of fenced programs",
                ));
            }
        };
        // A call is at least one request: a plan of none would answer "called" with nothing sent.
        if frames.is_empty() {
            return Err(unreadable("the call was planned as no request".into()));
        }
        // A destructive tool runs on an explicit call; without one, the pack answers what it would send and sends
        // nothing. A write's answer is KEPT, and an erase does not reach kept answers: the preview names each
        // request by its method, its host and the path the tool was admitted with, never by the caller's values.
        // Its preview rendered over the caller's view waits for the core (the brief's G92).
        if class == ToolClass::Destructive
            && !args.explicit
            && self.switch(cx, &keys::DESTRUCTIVE_PREVIEW)
        {
            let marked = |i: usize| {
                if set_by == Some(i as u32) {
                    " (this request makes the call destructive)"
                } else {
                    ""
                }
            };
            let would_send = frames
                .iter()
                .zip(&admitted_paths)
                .enumerate()
                .map(|(i, (frame, path))| {
                    format!("{} {}{}{}", frame.method, frame.host, path, marked(i))
                })
                .collect();
            return Ok(Answer {
                output: encode(&CallAnswer {
                    call: cx.act,
                    state: CallState::Previewed,
                    would_send,
                }),
                ..Answer::default()
            });
        }
        // FAIL CLOSED, before anything that could leave. A write, a send or a destructive call would leave after the
        // act's commit, and what became of it (delivered, refused, unknown, deferred, a 429) must come back as the
        // tool's result: no outcome entry of the pack can take it yet. Nothing is journalled, so `tools.called` is
        // never earned before a delivery.
        // Keyed on the ADMITTED class, not the verb's: past the checks above, the verb's class is the tool's.
        if described != ToolClass::Read {
            return Err(outcome_not_taken(described));
        }
        // The tool's data ceiling, for every call that is left (and for a write again once its outcome is taken): what a calling run read is seen
        // by the Gate alone, and the Gate binds no route of a server to a ceiling yet (the brief's G8).
        if ceiling_binds(tool.data_ceiling) {
            return Err(refuse(
                words::CEILING_NOT_ENFORCED,
                format!(
                    "the tool is admitted with the data ceiling {:?}, and nothing can hold a call to it yet: it waits for a server as an outside party with a ceiling on what it is shown (the brief's G8); no request is made",
                    tool.data_ceiling
                ),
            ));
        }
        let frames: Vec<RequestFrame> = frames
            .into_iter()
            .map(|frame| with_login(frame, args.server, server.login))
            .collect();
        {
            // A reading tool: each request is answered inside the act; the last answer is the tool's reply.
            let mut last = None;
            for frame in &frames {
                let answer = core
                    .call_port(
                        &PortCall::new(ports::EXIT, ports::EXIT_READ),
                        &frame.encode(),
                        None,
                    )
                    .answered()?;
                last = Some(FarAnswer::read(&answer).ok_or_else(|| {
                    refuse(words::REPLY_UNREADABLE, "the server's answer does not read")
                })?);
            }
            let far = last.ok_or_else(|| {
                refuse(
                    words::REPLY_UNREADABLE,
                    "the call was planned as no request",
                )
            })?;
            // A 429 is classed with its wait on either wire and is not sent again by the pack.
            if let Some(wait) =
                reply_wire::rate_wait(far.status, far.header("retry-after"), cx.at.0 / 1000)
            {
                return Err(refuse(
                    words::RATE_REFUSED,
                    format!(
                        "the server refused for its rate; it names a wait of {} s",
                        wait.unwrap_or(0)
                    ),
                ));
            }
            let read = if matches!(server.transport, Transport::Requests { .. }) {
                // A tool server answers a JSON body or an event stream: the one message that answers the call.
                reply_wire::retry_status(far.status)
                    .map_err(|(_, word)| refuse(words::REPLY_UNREADABLE, word))?;
                let (message, _) =
                    reply_wire::read_reply(far.header("content-type"), &far.body, 1, &bounds)
                        .map_err(|fault| {
                            fault
                                .refusal(refuse(words::REPLY_UNREADABLE, "the reply does not read"))
                        })?
                        .ok_or_else(|| {
                            refuse(words::REPLY_UNREADABLE, "no message answers the call")
                        })?;
                reply_wire::tool_result(message).ok_or_else(|| {
                    refuse(words::REPLY_UNREADABLE, "the message is no tool reply")
                })?
            } else {
                match read_http_answer(
                    far.status,
                    far.header("retry-after"),
                    &far.body,
                    false,
                    cx.at.0 / 1000,
                    &bounds,
                ) {
                    HttpAnswer::Replied(tool) => tool,
                    // A 429 is classed with its wait and is not sent again by the pack.
                    HttpAnswer::RateRefused { retry_after_secs } => {
                        return Err(refuse(
                            words::RATE_REFUSED,
                            format!(
                                "the server refused for its rate; it names a wait of {} s",
                                retry_after_secs.unwrap_or(0)
                            ),
                        ));
                    }
                    HttpAnswer::Ambiguous(word) => {
                        return Err(refuse(words::REPLY_UNREADABLE, word));
                    }
                }
            };
            Ok(Answer {
                output: encode(&reply(read)),
                ..Answer::default()
            })
        }
    }
}

/// The verb a call of this class comes under.
pub(super) fn verb_of(class: ToolClass) -> Name {
    match class {
        ToolClass::Read => verbs::CALL_READ,
        ToolClass::Write => verbs::CALL_WRITE,
        ToolClass::Send => verbs::CALL_SEND,
        ToolClass::Destructive => verbs::CALL_DESTRUCTIVE,
    }
}

/// `tools.outcome_not_taken` (G19): no outcome entry of the pack can take a call of this class yet.
pub(super) fn outcome_not_taken(class: ToolClass) -> Refusal {
    refuse(
        words::OUTCOME_NOT_TAKEN,
        format!(
            "a {class:?} call's outcome cannot be taken yet: it waits for a request whose host is a row made at admission, with its outcome entry (the brief's G19); nothing is planned, nothing is journalled and nothing leaves"
        ),
    )
}

/// `tools.wrong_class`, naming the verb to call and, for a module's batch, the request that set its class.
pub(super) fn wrong_class(class: ToolClass, set_by: Option<&PlannedRequest>) -> Refusal {
    let by = set_by
        .map(|r| {
            format!(
                " (the batch's {} {}{} makes it {class:?})",
                r.method, r.host, r.path
            )
        })
        .unwrap_or_default();
    refuse(
        words::WRONG_CLASS,
        format!("this call is called with {}{by}", verb_of(class)),
    )
}
