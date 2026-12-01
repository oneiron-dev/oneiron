//! The doors of the gate (brief section 6) that the core as built lets through, one test each, named as the
//! sentence; the others are NOT PASSED in `NOTES.md` with the need's id.

use crate::caller::{ATTEMPT, Attempt, DESCRIBED, home, vault_reaching};
use pack_model_wire::Wire;
use pack_model_wire::forms::{CallKind, FailureClass, Message, Part, Role, Route, SlotAnswer, SlotDescribed, SlotRequest};
use proofs_host::{Answer, Route as ServiceRoute, Service};
use std::collections::BTreeMap;

const OPENAI: &str = "api.openai.com";

/// A chat completion as the provider answers one (shape: old `crates/oneiron-llm/src/openai_compat/tests.rs`).
fn a_chat_completion() -> Service {
    let body = r#"{"id":"chatcmpl-1","object":"chat.completion","model":"stand-in-model","choices":[{"index":0,"message":{"role":"assistant","content":"stand-in answer"},"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":2,"total_tokens":5}}"#;
    Service::start(vec![ServiceRoute::new("POST", "/v1/chat/completions", move |_| Answer::new(200, body))])
}

fn chat_request(host: Option<&str>, kind: CallKind) -> SlotRequest {
    SlotRequest {
        kind,
        model: "stand-in-model".to_string(),
        route: Route { provider: "stand-in".to_string(), codec: "openai.chat".to_string(), host: host.map(str::to_string), base_path: "/v1".to_string(), login: None },
        messages: vec![Message { role: Role::User, parts: vec![Part::Text { text: "the-request-words-41c7".to_string(), signature: None }] }],
        tools: Vec::new(),
        params: BTreeMap::new(),
        provider_options: BTreeMap::new(),
        schema: None,
        deadline: None,
    }
}

fn attempt(request: &SlotRequest) -> Attempt {
    Attempt { filler: Wire::Chat.pack(), request: postcard::to_allocvec(request).expect("plain data") }
}

#[test]
fn every_wire_installs_beside_the_offering_pack_and_is_reached_as_the_filler_the_caller_names() {
    let service = a_chat_completion();
    let mut vault = vault_reaching(&service, &[OPENAI]);
    for wire in Wire::ALL {
        let described: SlotDescribed = vault.owner(DESCRIBED, &wire.pack(), home());
        assert_eq!(described, SlotDescribed::default(), "{wire:?} names no model of its own");
    }
    assert!(service.seen().is_empty(), "a describe sends nothing");
}

#[test]
fn a_request_the_wire_builds_for_a_host_other_than_the_bindings_destination_is_not_sent() {
    let service = a_chat_completion();
    let mut vault = vault_reaching(&service, &[OPENAI, "elsewhere.example.com"]);
    let answer: SlotAnswer = vault.owner(ATTEMPT, &attempt(&chat_request(Some("elsewhere.example.com"), CallKind::Generate)), home());
    let SlotAnswer::Failed(failure) = answer else { panic!("a host with no row of the wire is no route: {answer:?}") };
    assert_eq!((failure.class, failure.detail.as_str()), (FailureClass::RouteRefused, "host not declared"));
    vault.reopen();
    assert!(service.seen().is_empty(), "the service saw no request, before the close and after the reopen");
}

#[test]
fn a_request_is_checked_against_what_the_wire_carries_before_it_is_built_and_nothing_is_sent() {
    let service = a_chat_completion();
    let mut vault = vault_reaching(&service, &[OPENAI]);
    let answer: SlotAnswer = vault.owner(ATTEMPT, &attempt(&chat_request(Some(OPENAI), CallKind::Embed)), home());
    let SlotAnswer::Failed(failure) = answer else { panic!("an embedding is not carried by the chat wire: {answer:?}") };
    assert_eq!((failure.class, failure.detail.as_str()), (FailureClass::Unsupported, "kind"));
    assert!(service.seen().is_empty());
}
