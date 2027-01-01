use crate::terminal::check_end;
use pack_model_wire::forms::{FailureClass, Finish, StreamEvent, Terminal};
use pack_model_wire::messages::{MessagesStream, parse_response};
use serde_json::{Value, json};

fn check_done(events: impl IntoIterator<Item = Value>, whole: Value) -> Terminal {
    let mut stream = MessagesStream::new();
    for event in events {
        let emitted = stream.push_event(event).unwrap();
        assert!(!emitted.iter().any(|e| matches!(e, StreamEvent::Done { .. })));
    }
    let stop = json!({"type": "message_stop"});
    let stopped = stream.push_event(stop.clone()).unwrap();
    assert_eq!(stopped.len(), 1);
    let (parts, expected) = parse_response(&whole).unwrap();

    for late in [
        stop,
        json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": "late"}}),
        json!({"type": "error", "error": {"type": "overloaded_error"}}),
    ] {
        assert!(stream.push_event(late).unwrap().is_empty());
    }
    check_end(&stopped, parts, expected)
}

#[test]
fn signed_thinking_and_fragmented_tool_input_match_the_whole_reply() {
    let tool = json!({"type": "tool_use", "id": "call-1", "name": "lookup", "input": {}});
    let whole = json!({"type": "tool_use", "id": "call-2", "name": "f", "input": {"a":1}});
    let terminal = check_done(
        [
            json!({"type": "message_start", "message": {"model": "echo", "content": [], "usage":{"input_tokens":3}}}),
            json!({"type": "content_block_start", "index": 0,
                   "content_block": {"type": "thinking", "thinking": "pl"}}),
            json!({"type": "content_block_delta", "index": 0,
                   "delta": {"type": "thinking_delta", "thinking": "an"}}),
            json!({"type": "content_block_delta", "index": 0,
                   "delta": {"type": "signature_delta", "signature": "si"}}),
            json!({"type": "content_block_delta", "index": 0,
                   "delta": {"type": "signature_delta", "signature": "gned"}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "content_block_start", "index": 1, "content_block": tool}),
            json!({"type": "content_block_delta", "index": 1,
                   "delta": {"type": "input_json_delta", "partial_json": "{\"n\":"}}),
            json!({"type": "content_block_delta", "index": 1,
                   "delta": {"type": "input_json_delta", "partial_json": "7}"}}),
            json!({"type": "content_block_stop", "index": 1}),
            json!({"type": "content_block_start", "index": 2, "content_block": whole}),
            json!({"type": "content_block_stop", "index": 2}),
            json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}, "usage":{"output_tokens":9}}),
        ],
        json!({"model": "echo", "stop_reason": "tool_use", "content": [
            {"type": "thinking", "thinking": "plan", "signature": "signed"},
            {"type": "tool_use", "id": "call-1", "name": "lookup", "input": {"n": 7}},
            whole
        ], "usage":{"input_tokens":3, "output_tokens":9}}),
    );
    let usage = terminal.usage.unwrap();
    assert_eq!((usage.input.total, usage.output.total), (3, 9));
    assert_eq!(terminal.finish, Finish::ToolCalls);
    assert_eq!(terminal.model_answered.as_deref(), Some("echo"));
}

#[test]
fn an_error_before_stop_is_a_failure_not_a_done() {
    let mut stream = MessagesStream::new();
    let error = json!({"type": "error", "error": {"type": "overloaded_error"}});
    let failure = stream.push_event(error).unwrap_err();
    assert_eq!(failure.class, FailureClass::ServerError);
}
