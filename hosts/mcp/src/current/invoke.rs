//! The calls of revision 2026-07-28: `tools/call` through the legacy server's one call path ([`Server::call_tool`]:
//! the raw args, the aliases of Code Mode, the dotted and the projected names, the caller's name for a write), the
//! server's own tools (`reply_more`, `start_map`, `help`), and the delivery as the legacy server delivers a reply: the start at
//! the door in the session's first ordinary reply, the board, then the reply budget. The budget counts each line as
//! this revision sends it, its discriminator included, BEFORE it decides whether a reply goes whole, whole without its
//! structured copy, or in pages. The pages are held apart from the legacy ones, and each handle ends in the scope of
//! the reader it was cut for ([`super::scope`]): another reader is refused before anything of the page is released,
//! as is a reader whose board no longer reads.

use super::{
    Group, Refusal, Replies, Request, Server, arguments, form, framed, framed_error, scope, tasks,
    tools,
};
use crate::projection::HELP_TOOL;
use crate::{
    CallMeta, CallParams, HELD_REPLIES, Held, MIN_SLICE, MORE_TOOL, PageRelease, RowProbe,
    START_FIELD, board, cursor_of, part, part_line_width,
};
use crate::{part_said, refused_result, sent_len, sent_width, start_carried};
use host_node::hook::MAP_TOOL;
use serde_json::value::RawValue;
use serde_json::{Value, json};

const CALL: &str = "tools/call";

/// The calls: `tools/call`, which adds the tools to the capabilities.
pub(super) const GROUP: Group = Group {
    methods: &[CALL],
    fresh: &[],
    capabilities: tools,
    answer,
};

/// The answer to a call: the server's own tools here, every other tool through the one call path, then delivered.
fn answer(server: &Server, replies: &Replies, request: &Request) -> Result<Value, Refusal> {
    let call = arguments::prepared(request)?;
    let pages = Pages {
        replies,
        scope: scope(server),
    };
    let asked = request.id;
    match call.name.as_str() {
        MORE_TOOL | MAP_TOOL | HELP_TOOL if form::has_round_trip(request) => {
            Err(Refusal::Params(format!(
                "tool {} does not accept form requestState or inputResponses",
                call.name
            )))
        }
        MORE_TOOL => more(server, &pages, asked, &cursor_of(call.arguments.as_deref())),
        MAP_TOOL => Ok(pages.budgeted(
            server,
            asked,
            server.start_map(),
            None,
            false,
            PageOrigin::None,
        )),
        HELP_TOOL => server
            .help(replies, &call)
            .map(|said| {
                let origin = PageOrigin::Help {
                    call_name: call.name.clone(),
                    call_arguments: call.arguments.as_deref().map(|r| r.get().to_string()),
                };
                pages.budgeted(server, asked, said, None, false, origin)
            })
            .map_err(Refusal::of),
        _ => invoke_tool(server, &pages, request, &call),
    }
}

/// Dispatches one door tool call once; an eligible durable `program.run` with the tasks add-on
/// declared returns a task handle once the receipt is readable, else the ordinary reply.
fn invoke_tool(
    server: &Server,
    pages: &Pages,
    request: &Request,
    call: &CallParams,
) -> Result<Value, Refusal> {
    let decision = form::handle(server, pages, request, call)?;
    let call_meta = std::cell::RefCell::new(None);
    dispatch_decision(
        decision,
        call,
        |effective| tasks::prepare(server, request, effective),
        |effective| {
            let (result, meta) = server
                .call_tool_with_meta(pages.replies, effective)
                .map_err(Refusal::of)?;
            *call_meta.borrow_mut() = meta;
            Ok(result)
        },
        |ready, result| tasks::wrap(server, ready, result),
        |result| {
            delivered(
                server,
                pages,
                request.id,
                result,
                call_meta.borrow_mut().take(),
            )
        },
    )
}

/// Runs one `form::Decision` through the single unified dispatch pipeline (`prepare -> call_tool ->
/// wrap -> deliver`): `Reply` returns immediately without dispatch, while both `Dispatch(completed)`
/// and `Ordinary` bind the effective `&CallParams` and flow through the exact same path.
fn dispatch_decision<P>(
    decision: form::Decision,
    call: &CallParams,
    prepare: impl FnOnce(&CallParams) -> Option<P>,
    call_tool: impl FnOnce(&CallParams) -> Result<Value, Refusal>,
    wrap: impl FnOnce(P, &Value) -> Option<Value>,
    deliver: impl FnOnce(Value) -> Value,
) -> Result<Value, Refusal> {
    let completed;
    let effective = match decision {
        form::Decision::Reply(reply) => return Ok(reply),
        form::Decision::Dispatch(params) => {
            completed = params;
            &completed
        }
        form::Decision::Ordinary => call,
    };
    let prepared = prepare(effective);
    let result = call_tool(effective)?;
    match prepared.and_then(|ready| wrap(ready, &result)) {
        Some(task) => Ok(task),
        None => Ok(deliver(result)),
    }
}

/// THE DELIVERY of an ordinary tool's reply, as the legacy server's: the board's update in both projections, the start
/// at the door in the session's first ordinary reply (beside the reply's own text when the instructions gave it, else
/// inside it), then the budget; the board moves on only with what was handed over.
fn delivered(
    server: &Server,
    pages: &Pages,
    asked: &Value,
    mut result: Value,
    meta: Option<CallMeta>,
) -> Value {
    let origin = match meta {
        Some(meta) => PageOrigin::Tool(meta),
        None => PageOrigin::None,
    };
    if crate::in_http_dispatch() {
        // Fresh per-POST board stream: never share mutable start or board baselines across HTTP
        // clients or connections.
        let fresh_board = board::Stream::new();
        let mut update = match result["isError"] {
            Value::Bool(false) => fresh_board.build(server),
            _ => None,
        };
        if let Some(update) = &mut update {
            update.attach(&mut result);
        }
        return pages.budgeted(server, asked, result, None, false, origin);
    }
    let mut board = pages.replies.board.borrow_mut();
    let mut update = match result["isError"] {
        Value::Bool(false) => board.build(server),
        _ => None,
    };
    if let Some(update) = &mut update {
        update.attach(&mut result);
    }
    let reply = match server.start_for_reply(pages.replies) {
        Some((start, beside)) => {
            pages.budgeted(server, asked, result, Some(&start), beside, origin)
        }
        None => pages.budgeted(server, asked, result, None, false, origin),
    };
    if let Some(update) = update {
        board.sent(update, &reply);
    }
    reply
}

/// What `reply_more` answers the reader of `pages` for `cursor`: the next page of a reply cut for this reader, or a
/// refusal obeying the reply budget without advancing any held reply or board. A handle of another reader is refused
/// before its page is even looked up.
fn more(server: &Server, pages: &Pages, asked: &Value, cursor: &str) -> Result<Value, Refusal> {
    match next_page(server, pages, asked, cursor) {
        Ok(page) => Ok(page),
        Err(why) => pages.refused(asked, &why),
    }
}

/// Resolves `cursor` for `pages` into the next page, or returns the refusal reason without mutating held replies or
/// the board.
fn next_page(server: &Server, pages: &Pages, asked: &Value, cursor: &str) -> Result<Value, String> {
    let Some((id, at)) = cursor
        .rsplit_once('@')
        .and_then(|(id, at)| Some((id, at.parse::<usize>().ok()?)))
    else {
        return Err(format!(
            "reply_more.refused: {cursor:?} is no cursor: a cursor is what the first line of a page names"
        ));
    };
    if !id.ends_with(&format!("-{}", pages.scope)) {
        return Err(format!(
            "reply_more.refused: the cursor {cursor} names no page cut for this reader: a page goes to the seat and place it was cut for alone. Call the tool again"
        ));
    }
    let (board_val, release, reply_text) = {
        let held = pages.replies.pages.borrow();
        let Some(reply) = held.1.iter().find(|held| held.id == id) else {
            return Err(format!(
                "reply_more.refused: the cursor {cursor} is of a long reply this server does not hold: it holds the {HELD_REPLIES} newest, for as long as it runs. Call the tool again: its reply comes with a new cursor"
            ));
        };
        (
            reply.board.clone(),
            reply.release.clone(),
            reply.text.clone(),
        )
    };
    if board_val
        .as_ref()
        .is_some_and(|board| !board::readable(server, board))
    {
        return Err("reply_more.refused: board no longer readable; call the tool again".into());
    }
    if crate::in_http_dispatch() {
        let Some(release) = release.as_ref() else {
            return Err(
                "reply_more.refused: page admission can no longer be established; call the tool again"
                    .into(),
            );
        };
        verify_page_release(server, pages.replies, release)?;
    }
    if at > reply_text.len() || !reply_text.is_char_boundary(at) {
        return Err(format!(
            "reply_more.refused: the cursor {cursor} names no part of its reply"
        ));
    }
    let text = part(id, &reply_text, at, pages.room(asked, &json!(false)));
    let page = json!({"content": [{"type": "text", "text": text}], "isError": false});
    if !crate::in_http_dispatch() {
        pages.replies.board.borrow_mut().page(cursor, &page);
    }
    Ok(page)
}

/// The bytes of the answer to `asked` for `result`, as it is sent: the line [`framed`] writes.
fn sent(asked: &Value, result: &Value) -> usize {
    framed(asked, result).len()
}

/// A reply with the start at the door (`extra`) as a legacy reply carries it: one text more after its own, and the
/// same in its structured copy under [`START_FIELD`].
fn with_start(mut result: Value, extra: Option<&str>) -> Value {
    let Some(extra) = extra else { return result };
    if let Some(content) = result.get_mut("content").and_then(Value::as_array_mut) {
        content.push(json!({"type": "text", "text": extra}));
    }
    if let Some(copy) = result
        .get_mut("structuredContent")
        .and_then(Value::as_object_mut)
    {
        copy.insert(START_FIELD.into(), json!(extra));
    }
    result
}

/// The pages of one reader: the session's budget and the replies of this revision it holds, each handle ending in the
/// scope of the reader it was cut for.
pub(super) struct Pages<'a> {
    pub(super) replies: &'a Replies,
    scope: String,
}

impl Pages<'_> {
    /// A reply as the client gets it in the answer to `asked`, each line counted as it is sent: whole when that line is
    /// within the budget; its text whole without the structured copy when that line is; else its first page, the whole
    /// text held for `reply_more`. `extra`, the start at the door, rides inside the first page, or `beside` it, as in a
    /// legacy reply.
    fn budgeted(
        &self,
        server: &Server,
        asked: &Value,
        result: Value,
        extra: Option<&str>,
        beside: bool,
        origin: PageOrigin,
    ) -> Value {
        let budget = self.replies.budget;
        let carried = with_start(result.clone(), extra);
        let long = match result
            .get("content")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
        {
            Some([only]) if budget > 0 && sent(asked, &carried) > budget => {
                only.get("text").and_then(Value::as_str)
            }
            _ => None,
        };
        let Some(text) = long.map(str::to_string) else {
            return carried;
        };
        let mut alone = carried;
        if let Some(fields) = alone.as_object_mut() {
            fields.remove("structuredContent");
        }
        if sent(asked, &alone) <= budget {
            return alone;
        }
        self.paged(server, asked, &result, text, extra, beside, origin)
    }

    /// The first page of `text`, the one text of `result`, the whole of it held for `reply_more` under a handle of
    /// this reader.
    fn paged(
        &self,
        server: &Server,
        asked: &Value,
        result: &Value,
        text: String,
        extra: Option<&str>,
        beside: bool,
        origin: PageOrigin,
    ) -> Value {
        let release = crate::in_http_dispatch().then(|| build_page_release(server, origin, &text));
        let failed = result.get("isError").cloned().unwrap_or(json!(false));
        let stamp = format!("{}-{}", self.replies.stamp, self.scope);
        let mut held = self.replies.pages.borrow_mut();
        held.0 += 1;
        let id = format!("r{}-{stamp}", held.0);
        let room = self.room(asked, &failed);
        let beside = extra.filter(|_| beside).and_then(|start| {
            let texts = json!([{"type": "text", "text": ""}, {"type": "text", "text": start}]);
            let both = json!({"content": texts, "isError": failed});
            let room = self.replies.budget.saturating_sub(sent(asked, &both));
            (room >= part_line_width(&id, &text) + MIN_SLICE).then_some((start, room))
        });
        let content = match beside {
            Some((start, room)) => {
                let first = part(&id, &text, 0, room);
                json!([{"type": "text", "text": first}, {"type": "text", "text": start}])
            }
            None => {
                let left =
                    room.saturating_sub(part_line_width(&id, &text) + sent_width(' ') + MIN_SLICE);
                let said = extra.map(|start| start_carried(&mut held, &stamp, start, left));
                json!([{"type": "text", "text": part_said(&id, &text, 0, room, said.as_deref())}])
            }
        };
        let board = board::in_text(result);
        held.1.push_back(Held {
            id,
            text,
            board,
            release,
        });
        while held.1.len() > HELD_REPLIES {
            held.1.pop_front();
        }
        json!({"content": content, "isError": failed})
    }

    /// A `reply_more` refusal shaped to the reply budget, counting the final line as sent: whole with its structured
    /// copy when that fits; primary text alone without the structured copy when that fits; fitted non-empty primary
    /// text when room remains; else a shorter compliant JSON-RPC error frame fitted to the budget, without holding a
    /// new page or advancing any held reply or board.
    fn refused(&self, asked: &Value, why: &str) -> Result<Value, Refusal> {
        self.refused_word(asked, "reply_more.refused", why)
    }

    pub(super) fn refused_word(
        &self,
        asked: &Value,
        word: &str,
        why: &str,
    ) -> Result<Value, Refusal> {
        let whole = refused_result(why, json!({"word": word, "message": why}));
        let budget = self.replies.budget;
        if budget == 0 || sent(asked, &whole) <= budget {
            return Ok(whole);
        }
        let alone = json!({"content": [{"type": "text", "text": why}], "isError": true});
        if sent(asked, &alone) <= budget {
            return Ok(alone);
        }
        if let Some(fitted) = fit_text(why, self.room(asked, &json!(true))) {
            return Ok(json!({"content": [{"type": "text", "text": fitted}], "isError": true}));
        }
        let base = framed_error(asked, Refusal::Params(String::new())).len();
        let message = fit_text(why, budget.saturating_sub(base)).unwrap_or_default();
        Err(Refusal::Params(message))
    }

    /// The bytes a page's text may take, escaped as it is sent, in the line of the answer to `asked`.
    fn room(&self, asked: &Value, failed: &Value) -> usize {
        let empty = json!({"content": [{"type": "text", "text": ""}], "isError": failed});
        self.replies.budget.saturating_sub(sent(asked, &empty))
    }
}

/// The longest non-empty prefix of `text` whose JSON-escaped bytes fit within `room` (with a trailing ellipsis when
/// truncated and room allows), or `None` when no character fits.
fn fit_text(text: &str, room: usize) -> Option<String> {
    if text.is_empty() || room == 0 {
        return None;
    }
    if sent_len(text) <= room {
        return Some(text.to_string());
    }
    fit_ellipsized(text, room).or_else(|| {
        let (end, _) = fit_prefix(text, room);
        (end > 0).then(|| text[..end].to_string())
    })
}

/// Fits a truncated prefix of `text` followed by `…` within `room`, when room allows at least one character plus `…`.
fn fit_ellipsized(text: &str, room: usize) -> Option<String> {
    let ellipsis = sent_width('…');
    let limit = room.checked_sub(ellipsis)?;
    let (end, used) = fit_prefix(text, limit);
    (end > 0 && used + ellipsis <= room).then(|| format!("{}…", &text[..end]))
}

/// The byte end and JSON-escaped width of the longest prefix of `text` within `limit`.
fn fit_prefix(text: &str, limit: usize) -> (usize, usize) {
    let (mut end, mut used) = (0, 0);
    for (at, ch) in text.char_indices() {
        let width = sent_width(ch);
        if used + width > limit {
            break;
        }
        used += width;
        end = at + ch.len_utf8();
    }
    (end, used)
}

pub(crate) enum PageOrigin {
    None,
    Tool(CallMeta),
    Help {
        call_name: String,
        call_arguments: Option<String>,
    },
}

fn verb_granted_here<'a>(verbs: &'a [Value], name: &str) -> Option<&'a Value> {
    verbs.iter().find(|entry| {
        entry.get("name").and_then(Value::as_str) == Some(name)
            && entry.get("granted") == Some(&Value::Bool(true))
            && entry.get("not_here").is_none_or(Value::is_null)
    })
}

fn is_pure_read_verb(entry: &Value) -> bool {
    entry.get("writes") == Some(&Value::Bool(false))
        && entry.get("spends") == Some(&Value::Bool(false))
        && entry.get("class").is_none_or(Value::is_null)
        && entry
            .get("effects")
            .and_then(Value::as_array)
            .is_some_and(Vec::is_empty)
}

fn decode_id_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() != 66 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = Vec::with_capacity(33);
    for pair in text.as_bytes().chunks_exact(2) {
        let hex_pair = std::str::from_utf8(pair).ok()?;
        out.push(u8::from_str_radix(hex_pair, 16).ok()?);
    }
    Some(out)
}

fn read_row_request(server: &Server, probe: &RowProbe) -> Option<String> {
    let place = server.place.as_deref()?;
    let args = json!({"table": probe.table, "key": probe.key});
    Some(format!(
        "{{\"verb\":\"memory.read_row\",\"place\":{place},\"args\":{args}}}"
    ))
}

fn row_visible(server: &Server, probe: &RowProbe) -> bool {
    let Some(req) = read_row_request(server, probe) else {
        return false;
    };
    let Ok(reply) = server.ask(&req) else {
        return false;
    };
    reply.pointer("/result/answer").and_then(Value::as_str) == Some("done")
        && reply
            .pointer("/result/output")
            .is_some_and(Value::is_object)
}

pub(crate) fn build_page_release(server: &Server, origin: PageOrigin, text: &str) -> PageRelease {
    match origin {
        PageOrigin::None => PageRelease::Unavailable,
        PageOrigin::Help {
            call_name,
            call_arguments,
        } => PageRelease::Help {
            call_name,
            call_arguments,
            expected_text: text.to_string(),
        },
        PageOrigin::Tool(meta) => {
            let Ok(verbs) = server.verbs() else {
                return PageRelease::Unavailable;
            };
            let Some(entry) = verb_granted_here(&verbs, &meta.verb) else {
                return PageRelease::Unavailable;
            };
            let answer_kind = meta
                .answer
                .pointer("/result/answer")
                .and_then(Value::as_str);
            if answer_kind == Some("done") && is_pure_read_verb(entry) {
                let expected_output = meta
                    .answer
                    .pointer("/result/output")
                    .cloned()
                    .unwrap_or(Value::Null);
                return PageRelease::Read {
                    verb: meta.verb,
                    request: meta.read_request,
                    expected_output,
                };
            }
            // Write, effectful, spending, or held reply: NEVER store a replayable write request!
            let mut governing_verbs = vec![meta.verb.clone()];
            if matches!(meta.verb.as_str(), "codemode.execute" | "codemode.resume")
                && let Some(raw) = meta.args_raw.as_deref()
                && let Ok(parsed) = serde_json::from_str::<Value>(raw)
                && let Some(imports) = parsed.get("imports").and_then(Value::as_array)
            {
                for item in imports {
                    if let Some(name) = item.as_str()
                        && verb_granted_here(&verbs, name).is_some()
                        && !governing_verbs.iter().any(|v| v == name)
                    {
                        governing_verbs.push(name.to_string());
                    }
                }
            }
            let mut row_probes = Vec::new();
            let can_read_row =
                verb_granted_here(&verbs, "memory.read_row").is_some_and(is_pure_read_verb);
            if can_read_row
                && answer_kind == Some("done")
                && let Some(out_obj) = meta
                    .answer
                    .pointer("/result/output")
                    .and_then(Value::as_object)
            {
                for (field, table) in [
                    ("note", "memory.entity"),
                    ("task", "memory.entity"),
                    ("run", "memory.record"),
                    ("record", "memory.record"),
                ] {
                    if let Some(id_hex) = out_obj.get(field).and_then(Value::as_str)
                        && let Some(key) = decode_id_hex(id_hex)
                    {
                        let probe = RowProbe { table, key };
                        if row_visible(server, &probe) {
                            row_probes.push(probe);
                        }
                    }
                }
            }
            PageRelease::Write {
                governing_verbs,
                row_probes,
            }
        }
    }
}

pub(crate) fn verify_page_release(
    server: &Server,
    replies: &Replies,
    release: &PageRelease,
) -> Result<(), String> {
    let denied = || {
        "reply_more.refused: governing grant or source visibility can no longer be established; call the tool again"
            .to_string()
    };
    match release {
        PageRelease::Unavailable => Err(denied()),
        PageRelease::Help {
            call_name,
            call_arguments,
            expected_text,
        } => {
            let arguments = match call_arguments {
                Some(raw) => Some(RawValue::from_string(raw.clone()).map_err(|_| denied())?),
                None => None,
            };
            let call = CallParams {
                name: call_name.clone(),
                arguments,
            };
            let fresh = server.help(replies, &call).map_err(|_| denied())?;
            let fresh_text = fresh
                .pointer("/content/0/text")
                .and_then(Value::as_str)
                .ok_or_else(denied)?;
            if fresh_text != expected_text {
                return Err(denied());
            }
            Ok(())
        }
        PageRelease::Read {
            verb,
            request,
            expected_output,
        } => {
            let verbs = server.verbs().map_err(|_| denied())?;
            let entry = verb_granted_here(&verbs, verb).ok_or_else(denied)?;
            if !is_pure_read_verb(entry) {
                return Err(denied());
            }
            let reply = server.ask(request).map_err(|_| denied())?;
            if reply.pointer("/result/answer").and_then(Value::as_str) != Some("done") {
                return Err(denied());
            }
            let output = reply.pointer("/result/output").unwrap_or(&Value::Null);
            if output != expected_output {
                return Err(denied());
            }
            Ok(())
        }
        PageRelease::Write {
            governing_verbs,
            row_probes,
        } => {
            let verbs = server.verbs().map_err(|_| denied())?;
            for verb in governing_verbs {
                if verb_granted_here(&verbs, verb).is_none() {
                    return Err(denied());
                }
            }
            if !row_probes.is_empty() {
                let read_entry = verb_granted_here(&verbs, "memory.read_row").ok_or_else(denied)?;
                if !is_pure_read_verb(read_entry) {
                    return Err(denied());
                }
                for probe in row_probes {
                    if !row_visible(server, probe) {
                        return Err(denied());
                    }
                }
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::value::RawValue;
    use std::cell::RefCell;

    fn call_params(name: &str, args: &str) -> CallParams {
        CallParams {
            name: name.to_string(),
            arguments: Some(RawValue::from_string(args.to_string()).unwrap()),
        }
    }

    fn raw_args(call: &CallParams) -> Option<&str> {
        call.arguments.as_deref().map(RawValue::get)
    }

    #[test]
    fn dispatch_and_ordinary_share_prepare_call_and_wrap_pipeline() {
        let original = call_params("program_run", r#"{"args":{"partial":true}}"#);
        let completed_args = r#"{"args":{"partial":true,"filled":"yes"},"call":"k-1"}"#;

        for is_dispatch in [true, false] {
            let make_decision = || {
                if is_dispatch {
                    form::Decision::Dispatch(call_params("program_run", completed_args))
                } else {
                    form::Decision::Ordinary
                }
            };
            let expected_args = if is_dispatch {
                Some(completed_args)
            } else {
                raw_args(&original)
            };

            // 1. When prepare -> Some and wrap -> Some(task), both Dispatch and Ordinary return
            // the wrapped task handle and never call deliver.
            let steps = RefCell::new(Vec::new());
            let raw_result = json!({
                "content": [{"type": "text", "text": "done"}],
                "isError": false,
                "structuredContent": {"answer": "done"}
            });
            let wrapped_task = json!({"taskId": "v1.program-run.test", "status": "working"});
            let out = dispatch_decision(
                make_decision(),
                &original,
                |effective| {
                    steps.borrow_mut().push("prepare");
                    assert_eq!(effective.name, "program_run");
                    assert_eq!(raw_args(effective), expected_args);
                    Some("prepared-token")
                },
                |effective| {
                    steps.borrow_mut().push("call_tool");
                    assert_eq!(effective.name, "program_run");
                    assert_eq!(raw_args(effective), expected_args);
                    Ok(raw_result.clone())
                },
                |ready, result| {
                    steps.borrow_mut().push("wrap");
                    assert_eq!(ready, "prepared-token");
                    assert_eq!(result, &raw_result);
                    Some(wrapped_task.clone())
                },
                |_| {
                    steps.borrow_mut().push("deliver");
                    panic!("deliver must not run when wrap returns Some(task)");
                },
            );
            assert_eq!(out.ok(), Some(wrapped_task));
            assert_eq!(*steps.borrow(), vec!["prepare", "call_tool", "wrap"]);

            // 2. When prepare -> None, wrap is skipped and deliver returns the ordinary reply.
            let steps = RefCell::new(Vec::new());
            let delivered_reply = json!({"delivered": true, "raw": raw_result});
            let out = dispatch_decision::<&str>(
                make_decision(),
                &original,
                |effective| {
                    steps.borrow_mut().push("prepare");
                    assert_eq!(raw_args(effective), expected_args);
                    None
                },
                |effective| {
                    steps.borrow_mut().push("call_tool");
                    assert_eq!(raw_args(effective), expected_args);
                    Ok(raw_result.clone())
                },
                |_, _| {
                    steps.borrow_mut().push("wrap");
                    panic!("wrap must not run when prepare returns None");
                },
                |result| {
                    steps.borrow_mut().push("deliver");
                    assert_eq!(result, raw_result);
                    delivered_reply.clone()
                },
            );
            assert_eq!(out.ok(), Some(delivered_reply.clone()));
            assert_eq!(*steps.borrow(), vec!["prepare", "call_tool", "deliver"]);

            // 3. When prepare -> Some and wrap -> None, deliver still returns the ordinary reply.
            let steps = RefCell::new(Vec::new());
            let out = dispatch_decision(
                make_decision(),
                &original,
                |effective| {
                    steps.borrow_mut().push("prepare");
                    assert_eq!(raw_args(effective), expected_args);
                    Some("prepared-token")
                },
                |effective| {
                    steps.borrow_mut().push("call_tool");
                    assert_eq!(raw_args(effective), expected_args);
                    Ok(raw_result.clone())
                },
                |ready, result| {
                    steps.borrow_mut().push("wrap");
                    assert_eq!(ready, "prepared-token");
                    assert_eq!(result, &raw_result);
                    None
                },
                |result| {
                    steps.borrow_mut().push("deliver");
                    assert_eq!(result, raw_result);
                    delivered_reply.clone()
                },
            );
            assert_eq!(out.ok(), Some(delivered_reply));
            assert_eq!(
                *steps.borrow(),
                vec!["prepare", "call_tool", "wrap", "deliver"]
            );

            // 4. When call_tool returns Err, wrap and deliver are never invoked.
            let steps = RefCell::new(Vec::new());
            let out = dispatch_decision(
                make_decision(),
                &original,
                |effective| {
                    steps.borrow_mut().push("prepare");
                    assert_eq!(raw_args(effective), expected_args);
                    Some("prepared-token")
                },
                |effective| {
                    steps.borrow_mut().push("call_tool");
                    assert_eq!(raw_args(effective), expected_args);
                    Err(Refusal::Params("rejected by door".into()))
                },
                |_, _| {
                    steps.borrow_mut().push("wrap");
                    panic!("wrap must not run after call_tool error");
                },
                |_| {
                    steps.borrow_mut().push("deliver");
                    panic!("deliver must not run after call_tool error");
                },
            );
            match out {
                Err(Refusal::Params(msg)) => assert_eq!(msg, "rejected by door"),
                _ => panic!("expected Refusal::Params from call_tool"),
            }
            assert_eq!(*steps.borrow(), vec!["prepare", "call_tool"]);
        }
    }
}
