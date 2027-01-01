use crate::test_slot::{self, message};
use pack_model_wire::forms::{CallKind, ChainRow, Role, SlotRequest, ToolSpec, limits_not_stated};
use pack_model_wire::responses::{ResponsesChain, ResponsesTurn, build_turn};
use serde_json::{Value, json};

fn request() -> SlotRequest {
    let options = json!({
        "type": "other", "store": true, "previous_response_id": "wrong", "input": [],
        "stream": false, "stream_options": {"include_usage": true}, "background": true,
        "conversation": "elsewhere", "generate": false, "response": {"model": "wrong"},
        "instructions": "Be brief."
    });
    let mut request = test_slot::request(CallKind::Generate, "gpt-5", "openai", "openai.responses");
    request.route.base_path = "/v1".into();
    request.limits = limits_not_stated();
    request.messages.push(message(Role::User, "Hi"));
    request.tools.push(ToolSpec {
        name: "look".into(),
        description: "Look up a word".into(),
        input_schema: r#"{"type":"object"}"#.into(),
    });
    request.params.insert("max_tokens".into(), "100".into());
    request
        .provider_options
        .insert("openai".into(), options.to_string());
    request
}

fn create(turn: &ResponsesTurn, full: bool) -> Value {
    serde_json::from_slice(&turn.socket_create(full).unwrap()).unwrap()
}

#[test]
fn turn_messages() {
    let mut request = request();
    let mut chain = ResponsesChain::default();
    let first = build_turn(&request, &request.limits, &chain, false, false).unwrap();
    let answer = json!({"id": "resp_1", "status": "completed", "output": [{
        "type": "message", "content": [{"type": "output_text", "text": "Hello"}]
    }]});
    chain.record(&first.items, &answer);
    request.messages.extend([
        message(Role::Assistant, "Hello"),
        message(Role::User, "Again"),
        message(Role::User, "En français"),
    ]);

    let turn = build_turn(&request, &request.limits, &chain, false, true).unwrap();
    assert_eq!(turn.items.len(), 4);
    let row = ChainRow { provider_answer_id: "resp_9".into(), answered_at: Default::default() };
    let resumed = ResponsesChain::resumed(&first.items, &row);
    assert!(resumed.extended_by(&turn.items));
    assert_eq!(chain.plan(&turn.items[..2]).0, None, "no new input");
    let mut expected = json!({
        "type": "response.create", "model": "gpt-5", "store": false,
        "instructions": "Be brief.", "max_output_tokens": 100,
        "include": ["reasoning.encrypted_content"],
        "tools": [{"type": "function", "name": "look", "description": "Look up a word",
                   "parameters": {"type": "object"}}],
        "previous_response_id": "resp_1", "input": &turn.items[2..]
    });
    assert_eq!(create(&turn, false), expected);

    // HTTP keeps its stream flag and the raw options that the socket must not forward.
    let mut http = expected.clone();
    http["stream"] = json!(true);
    http["type"] = json!("other");
    http["conversation"] = json!("elsewhere");
    http["generate"] = json!(false);
    http["response"] = json!({"model": "wrong"});

    expected
        .as_object_mut()
        .unwrap()
        .remove("previous_response_id");
    expected["input"] = json!(turn.items);
    assert_eq!(create(&turn, true), expected);
    assert_eq!(
        serde_json::from_slice::<Value>(&turn.request.body).unwrap(),
        http
    );

    request.messages[0] = message(Role::User, "Edited");
    let edited = build_turn(&request, &request.limits, &chain, true, false).unwrap();
    expected["store"] = json!(true);
    expected["input"] = json!(edited.items);
    assert_eq!(create(&edited, false), expected);

    chain.record(&turn.items, &json!({"id": "resp_2"}));
    assert_eq!(
        chain.response_id(),
        None,
        "an unreadable reply breaks the chain"
    );
}
