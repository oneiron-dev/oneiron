use crate::terminal::check_end;
use pack_model_wire::chat::{ChatStream, parse_response};
use pack_model_wire::forms::{FailureClass, Finish, Terminal, Usage};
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
    let late = json!({"model": "late", "choices": [{"delta": {"content": "extra"}}]});
    assert!(stream.push_chunk(late).unwrap().is_empty());
    assert!(stream.finish_eof().unwrap().is_empty());
    check_end(&events, parts, expected)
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
fn fragmented_tool_call_at_eof_has_no_invented_usage_or_echo() {
    let call = json!({"id": "c1", "function": {"name": "look", "arguments": r#"{"n":1}"#}});
    let whole = json!({
        "choices": [{"message": {"content": "hi", "tool_calls": [call]}, "finish_reason": "tool_calls"}]
    });
    let start = json!({
        "index": 0, "id": "c1", "function": {"name": "look", "arguments": r#"{"n":"#}
    });
    let end = json!({"index": 0, "id": "c1", "function": {"name": "look", "arguments": "1}"}});
    let chunks = [
        json!({"choices": [{"index": 0, "delta": {"content": "hi"}}]}),
        json!({"choices": [{"delta": {"tool_calls": [start]}}]}),
        json!({"choices": [{"delta": {"tool_calls": [end]}, "finish_reason": "tool_calls"}]}),
    ];
    for (id, name) in [("c2", "look"), ("c1", "erase")] {
        let mut stream = ChatStream::new();
        stream.push_chunk(chunks[1].clone()).unwrap();
        let mut changed = chunks[2].clone();
        let tool = &mut changed["choices"][0]["delta"]["tool_calls"][0];
        tool["id"] = json!(id);
        tool["function"]["name"] = json!(name);
        assert_eq!(stream.push_chunk(changed).unwrap_err().class, FailureClass::InvalidRequest);
    }
    let terminal = compare(whole, chunks);
    assert_eq!(terminal.finish, Finish::ToolCalls);
    assert_eq!(terminal.usage, None);
    assert_eq!(terminal.model_answered, None);
}

#[test]
fn provider_errors_and_incomplete_tool_headers_still_fail() {
    let second = json!({"choices": [{"index": 1, "delta": {}}]});
    assert!(ChatStream::new().push_chunk(second).is_err());
    let error = json!({"error": {"code": "rate_limit_error"}});
    let failure = ChatStream::new().push_chunk(error).unwrap_err();
    assert_eq!(failure.class, FailureClass::RateLimited);

    for function in [
        json!({"name": "look", "arguments": "{}"}),
        json!({"arguments":"{}"}),
    ] {
        let mut stream = ChatStream::new();
        let tool = json!({"index": 0, "function": function});
        let choice = json!({"delta": {"tool_calls": [tool]}, "finish_reason": "tool_calls"});
        stream.push_chunk(json!({"choices": [choice]})).unwrap();
        let failure = stream.finish_eof().unwrap_err();
        assert_eq!(failure.class, FailureClass::InvalidRequest);
    }
}
