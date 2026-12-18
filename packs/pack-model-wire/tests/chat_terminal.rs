use pack_model_wire::chat::{ChatStream, parse_response};
use pack_model_wire::forms::{FailureClass, Finish, Role, StreamEvent, Terminal, Usage};
use proptest::prelude::*;
use serde_json::{Value, json};

fn compare(whole: Value, chunks: impl IntoIterator<Item = Value>) -> Terminal {
    let (parts, expected) = parse_response(&whole, 2048).unwrap();
    let mut stream = ChatStream::new();
    let mut events = Vec::new();
    for chunk in chunks {
        events.extend(stream.push_chunk(chunk).unwrap());
    }
    // A finish with usage ends on the wire. Without usage it must wait for EOF.
    let eof = stream.finish_eof().unwrap();
    assert_eq!(eof.is_empty(), expected.usage.is_some());
    events.extend(eof);
    let Some(StreamEvent::Done { message, terminal }) = events.pop() else {
        panic!("expected a final Done");
    };
    assert!(!events.iter().any(|e| matches!(e, StreamEvent::Done { .. })));
    assert_eq!(message.role, Role::Assistant);
    assert_eq!(message.parts, parts);
    assert_eq!(terminal, expected);

    let late = json!({"model": "late", "choices": [{"delta": {"content": "extra"}}]});
    assert!(stream.push_chunk(late).unwrap().is_empty());
    assert!(stream.finish_eof().unwrap().is_empty());
    terminal
}

proptest! {
    #[test]
    fn usage_trailer_preserves_the_last_echo_and_token_splits(
        fresh in 0..=u64::MAX / 2,
        cached in 0..=u64::MAX / 2,
        text in 0..=u64::MAX / 2,
        reasoning in 0..=u64::MAX / 2,
    ) {
        let usage = json!({
            "prompt_tokens": fresh + cached,
            "prompt_tokens_details": {"cached_tokens": cached},
            "completion_tokens": text + reasoning,
            "completion_tokens_details": {"reasoning_tokens": reasoning}
        });
        let message = json!({"reasoning_content": "think", "content": "hello"});
        let whole = json!({
            "model": "served", "usage": usage,
            "choices": [{"message": message, "finish_reason": "stop"}]
        });
        let terminal = compare(whole, [
            json!({"model": "first", "choices": [{"delta": {"reasoning_content": "think"}}]}),
            json!({"model": "served", "choices": [{"delta": {"content": "he"}}]}),
            json!({"choices": [{"delta": {"content": "llo"}, "finish_reason": "stop"}]}),
            json!({"choices": [], "usage": usage}),
        ]);
        prop_assert_eq!(terminal.model_answered.as_deref(), Some("served"));
        prop_assert_eq!(terminal.finish, Finish::Stop);
        let reported = terminal.usage.unwrap();
        prop_assert_eq!(reported.input.total, fresh + cached);
        prop_assert_eq!(reported.input.cache_read, cached);
        prop_assert_eq!(reported.input.cache_write, 0);
        prop_assert_eq!(reported.output.total, text + reasoning);
        prop_assert_eq!(reported.output.text, text);
        prop_assert_eq!(reported.output.reasoning, reasoning);
    }
}

#[test]
fn an_echo_on_the_trailer_supersedes_the_earlier_one_and_zero_is_reported() {
    let usage = json!({"prompt_tokens": 0, "completion_tokens": 0});
    let whole = json!({
        "model": "final", "usage": usage,
        "choices": [{"message": {"content": "hi"}, "finish_reason": "stop"}]
    });
    let chunks = [
        json!({"model": "early", "choices": [{"delta": {"content": "hi"}}]}),
        json!({"choices": [{"finish_reason": "stop"}], "usage": null}),
        json!({"model": "final", "choices": [], "usage": usage}),
    ];
    let terminal = compare(whole, chunks);
    assert_eq!(terminal.model_answered.as_deref(), Some("final"));
    assert_eq!(terminal.usage, Some(Usage::default()));
}

#[test]
fn eof_keeps_the_echo_but_null_usage_is_not_zero() {
    let whole = json!({
        "model": "served", "usage": null,
        "choices": [{"message": {"content": "hi"}, "finish_reason": "length"}]
    });
    let chunks = [
        json!({"model": "served", "choices": [{"delta": {"content": "hi"}}]}),
        json!({"choices": [{"finish_reason": "length"}], "usage": null}),
    ];
    let terminal = compare(whole, chunks);
    assert_eq!(terminal.model_answered.as_deref(), Some("served"));
    assert_eq!(terminal.finish, Finish::Length);
    assert_eq!(terminal.usage, None);
}

#[test]
fn fragmented_tool_call_at_eof_has_no_invented_usage_or_echo() {
    let call = json!({"id": "c1", "function": {"name": "look", "arguments": r#"{"n":1}"#}});
    let whole = json!({
        "choices": [{"message": {"tool_calls": [call]}, "finish_reason": "tool_calls"}]
    });
    let start = json!({
        "index": 0, "id": "c1", "function": {"name": "look", "arguments": r#"{"n":"#}
    });
    let end = json!({"index": 0, "function": {"arguments": "1}"}});
    let chunks = [
        json!({"choices": [{"delta": {"tool_calls": [start]}}]}),
        json!({"choices": [{"delta": {"tool_calls": [end]}, "finish_reason": "tool_calls"}]}),
    ];
    let terminal = compare(whole, chunks);
    assert_eq!(terminal.finish, Finish::ToolCalls);
    assert_eq!(terminal.usage, None);
    assert_eq!(terminal.model_answered, None);
}

#[test]
fn provider_errors_and_incomplete_tool_headers_still_fail() {
    let error = json!({"error": {"code": "rate_limit_error"}});
    let failure = ChatStream::new().push_chunk(error).unwrap_err();
    assert_eq!(failure.class, FailureClass::RateLimited);

    let mut stream = ChatStream::new();
    let tool = json!({"index": 0, "function": {"name": "look", "arguments": "{}"}});
    let choice = json!({"delta": {"tool_calls": [tool]}, "finish_reason": "tool_calls"});
    stream.push_chunk(json!({"choices": [choice]})).unwrap();
    let failure = stream.finish_eof().unwrap_err();
    assert_eq!(failure.class, FailureClass::InvalidRequest);
}
