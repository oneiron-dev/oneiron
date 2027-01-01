//! Current-revision tool calls share paging and board delivery with legacy clients.
//! An elicited call enters the same dispatch path once its arguments are complete.

use super::{Group, Refusal, Replies, Request, Server, arguments, form, tasks};
use crate::projection::HELP_TOOL;
use crate::{CallParams, MORE_TOOL, pages::Pages};
use host_node::hook::MAP_TOOL;
use serde_json::Value;
#[cfg(test)]
use serde_json::json;

const CALL: &str = "tools/call";

pub(super) const GROUP: Group = Group {
    methods: &[CALL],
    fresh: &[],
    extension: None,
    answer,
};

fn answer(server: &Server, replies: &Replies, request: &Request) -> Result<Value, Refusal> {
    let call = arguments::prepared(request)?;
    let pages = Pages::current(server, replies);
    let asked = request.id;
    match call.name.as_str() {
        MORE_TOOL | MAP_TOOL | HELP_TOOL if form::has_round_trip(request) => {
            Err(Refusal::Params(format!(
                "tool {} does not accept form requestState or inputResponses",
                call.name
            )))
        }
        MORE_TOOL => pages.reply_more(server, asked, &call).map_err(Refusal::of),
        MAP_TOOL => pages.map(server, asked).map_err(Refusal::of),
        HELP_TOOL => pages.help(server, asked, call).map_err(Refusal::of),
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
    let deliver_err = std::cell::RefCell::new(None);
    let out = dispatch_decision(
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
        |result| match pages
            .ordinary(server, request.id, result, call_meta.borrow_mut().take())
            .map_err(Refusal::of)
        {
            Ok(reply) => reply,
            Err(refusal) => {
                *deliver_err.borrow_mut() = Some(refusal);
                Value::Null
            }
        },
    )?;
    if let Some(refusal) = deliver_err.into_inner() {
        return Err(refusal);
    }
    Ok(out)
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
