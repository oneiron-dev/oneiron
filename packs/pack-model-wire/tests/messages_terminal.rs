use pack_model_wire::forms::{FailureClass, Finish, Role, StreamEvent, Terminal, Usage};
use pack_model_wire::messages::{MessagesStream, parse_response};
use proptest::prelude::*;
use serde_json::{Value, json};

fn check_done(events: impl IntoIterator<Item = Value>, whole: Value) -> Terminal {
    let mut stream = MessagesStream::new();
    for event in events {
        let emitted = stream.push_event(event).unwrap();
        assert!(
            !emitted
                .iter()
                .any(|e| matches!(e, StreamEvent::Done { .. }))
        );
    }
    let stop = json!({"type": "message_stop"});
    let stopped = stream.push_event(stop.clone()).unwrap();
    let [StreamEvent::Done { message, terminal }] = stopped.as_slice() else {
        panic!("expected one Done after the closed blocks: {stopped:?}");
    };
    let (parts, expected) = parse_response(&whole).unwrap();
    assert_eq!(message.role, Role::Assistant);
    assert_eq!(message.parts, parts);
    assert_eq!(terminal, &expected);

    for late in [
        stop,
        json!({"type": "content_block_delta", "delta": {"type": "text_delta", "text": "late"}}),
        json!({"type": "error", "error": {"type": "overloaded_error"}}),
    ] {
        assert!(stream.push_event(late).unwrap().is_empty());
    }
    expected
}

proptest! {
    #[test]
    fn output_only_deltas_keep_the_opening_model_and_cached_input(
        model in "model-[a-z0-9-]{1,20}",
        input in 1u64..100_000,
        read in 1u64..100_000,
        write in 1u64..100_000,
        output in 3u64..100_000,
    ) {
        let mut usage = json!({
            "input_tokens": input, "cache_read_input_tokens": read,
            "cache_creation_input_tokens": write, "output_tokens": 1
        });
        let start = json!({"model": model, "content": [], "usage": usage});
        usage["output_tokens"] = json!(output);
        let terminal = check_done(
            [
                json!({"type": "message_start", "message": start}),
                json!({"type": "content_block_start", "index": 0,
                       "content_block": {"type": "text", "text": "he"}}),
                json!({"type": "content_block_delta", "index": 0,
                       "delta": {"type": "text_delta", "text": "llo"}}),
                json!({"type": "content_block_stop", "index": 0}),
                json!({"type": "message_delta", "usage": {"output_tokens": 2}}),
                json!({"type": "message_delta", "usage": {"output_tokens": output},
                       "delta": {"stop_reason": "end_turn"}}),
            ],
            json!({"content": [{"type": "text", "text": "hello"}],
                   "stop_reason": "end_turn", "model": model, "usage": usage}),
        );
        prop_assert_eq!(terminal.model_answered, Some(model));
        prop_assert_eq!(terminal.finish, Finish::Stop);
        let usage = terminal.usage.unwrap();
        prop_assert_eq!(usage.input.total, input + read + write);
        prop_assert_eq!(usage.input.cache_read, read);
        prop_assert_eq!(usage.input.cache_write, write);
        prop_assert_eq!(usage.output.total, output);
        prop_assert_eq!(usage.output.text, output);
    }
}

#[test]
fn missing_and_null_usage_differ_from_zero_at_start_or_delta() {
    let block = json!({"type": "text", "text": "answer"});
    let zero = json!({"usage": {"input_tokens": 0, "output_tokens": 0}});
    for (fields, expected) in [
        (json!({}), None),
        (json!({"usage": null}), None),
        (zero, Some(Usage::default())),
    ] {
        let mut whole = fields.clone();
        whole["content"] = json!([block]);
        let mut delta = fields.clone();
        delta["type"] = json!("message_delta");
        for (message, delta) in [
            (fields, json!({"type": "message_delta"})),
            (json!({}), delta),
        ] {
            let terminal = check_done(
                [
                    json!({"type": "message_start", "message": message}),
                    json!({"type": "content_block_start", "index": 0, "content_block": block}),
                    json!({"type": "content_block_stop", "index": 0}),
                    delta,
                ],
                whole.clone(),
            );
            assert_eq!(terminal.model_answered, None);
            assert_eq!(terminal.usage, expected);
        }
    }
}

#[test]
fn signed_thinking_and_fragmented_tool_input_match_the_whole_reply() {
    let tool = json!({"type": "tool_use", "id": "call-1", "name": "lookup", "input": {}});
    let terminal = check_done(
        [
            json!({"type": "message_start", "message": {"model": "echo", "content": []}}),
            json!({"type": "content_block_start", "index": 0,
                   "content_block": {"type": "thinking", "thinking": "plan"}}),
            json!({"type": "content_block_delta", "index": 0,
                   "delta": {"type": "signature_delta", "signature": "signed"}}),
            json!({"type": "content_block_stop", "index": 0}),
            json!({"type": "content_block_start", "index": 1, "content_block": tool}),
            json!({"type": "content_block_delta", "index": 1,
                   "delta": {"type": "input_json_delta", "partial_json": "{\"n\":"}}),
            json!({"type": "content_block_delta", "index": 1,
                   "delta": {"type": "input_json_delta", "partial_json": "7}"}}),
            json!({"type": "content_block_stop", "index": 1}),
            json!({"type": "message_delta", "delta": {"stop_reason": "tool_use"}}),
        ],
        json!({"model": "echo", "stop_reason": "tool_use", "content": [
            {"type": "thinking", "thinking": "plan", "signature": "signed"},
            {"type": "tool_use", "id": "call-1", "name": "lookup", "input": {"n": 7}}
        ]}),
    );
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
