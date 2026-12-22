//! The one text of a whole Chat reply, byte for byte, or nothing.
#[path = "../src/native/reply.rs"]
mod reply;

use pack_model_routing::forms::SlotAnswer;
use serde_json::{Value, json};

const TEXT: &str = " \t{\"action\":\"reply\"}\r\n";

/// What a served answer of these parts gives to the caller of `chat-a`.
fn whole(parts: Value, terminal: Value) -> Option<String> {
    let mut end = json!({"finish": "Stop", "usage": null, "model_answered": null, "partial": null});
    end.as_object_mut()
        .unwrap()
        .extend(terminal.as_object().unwrap().clone());
    let answer: SlotAnswer =
        serde_json::from_value(json!({"Served": {"parts": parts, "terminal": end}})).unwrap();
    assert_eq!(reply::whole(&answer, " "), None, "no name of a model");
    reply::whole(&answer, "chat-a").map(str::to_string)
}

#[test]
fn native_reply() {
    let text = |text: &str| json!({"Text": {"text": text, "signature": null}});
    let thought =
        json!({"Reasoning": {"text": "private", "signature": null, "kind": "Full", "data": null}});
    let one = json!([thought, text(TEXT), thought]);
    for end in [json!({}), json!({"model_answered": "chat-a"})] {
        assert_eq!(whole(one.clone(), end).as_deref(), Some(TEXT));
    }
    let failure = pack_model_routing::forms::Failure::of(
        pack_model_routing::forms::FailureClass::CutAfterSend,
    );
    for end in [
        json!({"model_answered": "chat-b"}),
        json!({"finish": "Length"}),
        json!({"finish": "Incomplete"}),
        json!({ "partial": failure }),
    ] {
        assert_eq!(whole(one.clone(), end), None);
    }
    let call =
        json!({"ToolCall": {"call_id": "1", "name": "lookup", "input": "{}", "signature": null}});
    for parts in [
        json!([]),
        json!([thought]),
        json!([text(" \n")]),
        json!([text(TEXT), text("")]),
        json!([text(TEXT), call]),
    ] {
        assert_eq!(whole(parts, json!({})), None);
    }
}
