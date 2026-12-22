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
    CallParams, HELD_REPLIES, Held, MIN_SLICE, MORE_TOOL, START_FIELD, board, cursor_of, part,
    part_line_width,
};
use crate::{part_said, refused_result, sent_len, sent_width, start_carried};
use host_node::hook::MAP_TOOL;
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
        MAP_TOOL => Ok(pages.budgeted(asked, server.start_map(), None, false)),
        HELP_TOOL => server
            .help(replies, &call)
            .map(|said| pages.budgeted(asked, said, None, false))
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
    dispatch_decision(
        decision,
        call,
        |effective| tasks::prepare(server, request, effective),
        |effective| {
            server
                .call_tool(pages.replies, effective)
                .map_err(Refusal::of)
        },
        |ready, result| tasks::wrap(server, ready, result),
        |result| delivered(server, pages, request.id, result),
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
fn delivered(server: &Server, pages: &Pages, asked: &Value, mut result: Value) -> Value {
    let mut board = pages.replies.board.borrow_mut();
    let mut update = match result["isError"] {
        Value::Bool(false) => board.build(server),
        _ => None,
    };
    if let Some(update) = &mut update {
        update.attach(&mut result);
    }
    let reply = match server.start_for_reply(pages.replies) {
        Some((start, beside)) => pages.budgeted(asked, result, Some(&start), beside),
        None => pages.budgeted(asked, result, None, false),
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
    let held = pages.replies.pages.borrow();
    let Some(reply) = held.1.iter().find(|held| held.id == id) else {
        return Err(format!(
            "reply_more.refused: the cursor {cursor} is of a long reply this server does not hold: it holds the {HELD_REPLIES} newest, for as long as it runs. Call the tool again: its reply comes with a new cursor"
        ));
    };
    if reply
        .board
        .as_ref()
        .is_some_and(|board| !board::readable(server, board))
    {
        return Err("reply_more.refused: board no longer readable; call the tool again".into());
    }
    if at > reply.text.len() || !reply.text.is_char_boundary(at) {
        return Err(format!(
            "reply_more.refused: the cursor {cursor} names no part of its reply"
        ));
    }
    let text = part(id, &reply.text, at, pages.room(asked, &json!(false)));
    drop(held);
    let page = json!({"content": [{"type": "text", "text": text}], "isError": false});
    pages.replies.board.borrow_mut().page(cursor, &page);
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
    fn budgeted(&self, asked: &Value, result: Value, extra: Option<&str>, beside: bool) -> Value {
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
        self.paged(asked, &result, text, extra, beside)
    }

    /// The first page of `text`, the one text of `result`, the whole of it held for `reply_more` under a handle of
    /// this reader.
    fn paged(
        &self,
        asked: &Value,
        result: &Value,
        text: String,
        extra: Option<&str>,
        beside: bool,
    ) -> Value {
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
        held.1.push_back(Held { id, text, board });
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

    #[test]
    fn reply_decision_returns_immediately_without_dispatch() {
        let original = call_params("tasks_create", r#"{"args":{}}"#);
        let reply = json!({
            "resultType": "input_required",
            "requestState": "form1.test",
            "inputRequests": {}
        });
        let out = dispatch_decision::<()>(
            form::Decision::Reply(reply.clone()),
            &original,
            |_| panic!("prepare must not run for Decision::Reply"),
            |_| panic!("call_tool must not run for Decision::Reply"),
            |_, _| panic!("wrap must not run for Decision::Reply"),
            |_| panic!("deliver must not run for Decision::Reply"),
        );
        assert_eq!(out.ok(), Some(reply));
    }
}
