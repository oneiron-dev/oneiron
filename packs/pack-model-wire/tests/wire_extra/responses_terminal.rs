use crate::terminal::check_end;
use pack_model_wire::forms::{
    FailureClass, Finish, InputUsage, OutputUsage, StreamEvent, Terminal, Usage,
};
use pack_model_wire::responses::{ResponsesStream, parse_output};
use proptest::prelude::*;
use serde_json::{Value, json};

fn matches_whole(whole: &Value, events: &[Value]) -> Terminal {
    let (parts, expected) = parse_output(whole).unwrap();
    let mut stream = ResponsesStream::new();
    let mut emitted = Vec::new();
    for event in events {
        emitted.extend(stream.push_event(event).unwrap());
    }
    let late = json!({"type": "response.output_text.delta", "delta": "late"});
    assert!(stream.push_event(&late).unwrap().is_empty());
    assert!(stream.push_event(events.last().unwrap()).unwrap().is_empty());
    assert!(stream.finish_eof().unwrap().is_empty());
    check_end(&emitted, parts, expected)
}

proptest! {
    #[test]
    fn terminal_echo_and_token_subtotals_match_whole(
        cached in 0u64..10000,
        uncached in 0u64..10000,
        reasoning in 0u64..10000,
        text in 0u64..10000,
    ) {
        let thought = json!({
            "type": "reasoning", "id": "rs_1", "encrypted_content": "blob",
            "summary": [{"text": "plan"}]
        });
        let response = json!({
            "status": "completed", "model": "snapshot",
            "output": [thought, {"type": "message", "content": [{"text": "hello"}]}],
            "usage": {
                "input_tokens": uncached + cached,
                "input_tokens_details": {"cached_tokens": cached},
                "output_tokens": reasoning + text,
                "output_tokens_details": {"reasoning_tokens": reasoning}
            }
        });
        let terminal = matches_whole(&response, &[
            json!({"type": "response.created", "response": {"model": "alias"}}),
            json!({"type": "response.reasoning_summary_text.delta", "delta": "plan"}),
            json!({"type": "response.output_item.done", "item": thought}),
            json!({"type": "response.output_text.delta", "output_index": 1, "delta": "he"}),
            json!({"type": "response.output_text.delta", "output_index": 1, "delta": "llo"}),
            json!({"type": "response.completed", "response": response}),
        ]);
        prop_assert_eq!(terminal.finish, Finish::Stop);
        prop_assert_eq!(terminal.model_answered.as_deref(), Some("snapshot"));
        prop_assert_eq!(terminal.usage, Some(Usage {
            input: InputUsage { total: uncached + cached, cache_read: cached, cache_write: 0 },
            output: OutputUsage { total: reasoning + text, reasoning, text },
        }));
    }
}

#[test]
fn streamed_arguments_are_not_repeated_when_the_tool_item_closes() {
    let call = json!({"type": "function_call", "name": "look", "call_id": "c1"});
    let mut item = call.clone();
    item["arguments"] = json!(r#"{"q": 1}"#);
    let other = json!({"type": "function_call", "name": "lookup", "call_id": "c2"});
    let mut whole = other.clone();
    whole["arguments"] = json!(r#"{"q":2}"#);
    let text = json!({"type":"message","content":[{"text":"hello"}]});
    let response = json!({"status": "completed", "model": "final", "output": [item,text,whole]});
    let terminal = matches_whole(
        &response,
        &[
            json!({"type": "response.output_item.added", "item": call}),
            json!({"type": "response.function_call_arguments.delta", "delta": "{\"q\":"}),
            json!({"type": "response.function_call_arguments.delta", "delta": "1}"}),
            json!({"type": "response.output_item.done", "item": item}),
            json!({"type": "response.output_text.delta", "output_index":1, "delta":"hello"}),
            json!({"type": "response.output_item.added", "output_index":2, "item":other}),
            json!({"type": "response.output_item.done", "output_index":2, "item":whole}),
            json!({"type": "response.completed", "response": response}),
        ],
    );
    assert_eq!(terminal.finish, Finish::ToolCalls);
    assert_eq!(terminal.model_answered.as_deref(), Some("final"));
}

#[test]
fn failures_and_an_early_eof_do_not_complete_the_answer() {
    let failed = json!({
        "type": "response.failed", "response": {"error": {"type": "rate_limit_error"}}
    });
    for (event, class) in [
        (failed, FailureClass::RateLimited),
        (
            json!({"type":"response.output_item.added", "item":{"type":"web_search_call"}}),
            FailureClass::InvalidRequest,
        ),
        (
            json!({"type":"response.function_call_arguments.delta","output_index":4,"delta":"{"}),
            FailureClass::InvalidRequest,
        ),
        (json!({"type": "error", "status": 401}), FailureClass::Auth),
        (
            json!({"type": "response.function_call_arguments.delta"}),
            FailureClass::InvalidRequest,
        ),
    ] {
        let mut stream = ResponsesStream::new();
        assert_eq!(stream.push_event(&event).unwrap_err().class, class);
    }
    let mut stream = ResponsesStream::new();
    let delta = json!({"type": "response.output_text.delta", "delta": "half"});
    let events = stream.push_event(&delta).unwrap();
    assert!(!events.iter().any(|e| matches!(e, StreamEvent::Done { .. })));
    assert_eq!(
        stream.finish_eof().unwrap_err().class,
        FailureClass::CutAfterSend
    );
}
