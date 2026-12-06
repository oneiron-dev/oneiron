//! T8 of the design of the model call (MW-1): a request without a key leaves only to the server the Owner's own
//! Setting `wire_chat.own_server` names. Unset, the route is refused and nothing is seen; a member cannot set it (it
//! is risky); named, another host is refused by the Gate (`gate.request_not_declared`, handed on as `not_sent`); and
//! the named server's request is an awaited send: the call waits, and nothing leaves inside it. The answer handed to
//! the act run again is MW-1 run 2's (`mw1-gate-send`).

use crate::caller::{ATTEMPT, Attempt, home, vault_reaching};
use core_gate::core_body::part_a::setting::SET;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use pack_model_wire::forms::{CallKind, FailureClass, Message, ModelLimits, Part, Role, Route, SlotAnswer, SlotRequest};
use pack_model_wire::{Wire, keys};
use proofs_host::{Answer, Route as ServiceRoute, Service, Vault, refused};
use std::collections::BTreeMap;

/// The Owner's own model server, and a host he did not name; both lead to the loopback service.
const OWN: &str = "own-model-server.example.com";
const OTHER: &str = "another-model-server.example.com";

fn a_model_server() -> Service {
    let body = r#"{"id":"chatcmpl-1","object":"chat.completion","model":"own-model","choices":[{"index":0,"message":{"role":"assistant","content":"own answer"},"finish_reason":"stop"}]}"#;
    Service::start(vec![ServiceRoute::new("POST", "/v1/chat/completions", move |_| Answer::new(200, body))])
}

/// One generation at `host` under `/v1`, with no login: a free offer of the Owner's own server.
fn generate_at(host: &str) -> Attempt {
    let request = SlotRequest {
        kind: CallKind::Generate,
        model: "own-model".to_string(),
        route: Route { provider: "own".to_string(), codec: "openai.chat".to_string(), host: Some(host.to_string()), base_path: "/v1".to_string(), login: None },
        messages: vec![Message { role: Role::User, parts: vec![Part::Text { text: "the-own-request-5b2e".to_string(), signature: None }] }],
        tools: Vec::new(),
        params: BTreeMap::new(),
        provider_options: BTreeMap::new(),
        schema: None,
        deadline: None,
        limits: ModelLimits::not_stated(),
        voice: None,
        raw_controls: Vec::new(),
    };
    Attempt { filler: Wire::Chat.pack(), request: postcard::to_allocvec(&request).expect("plain data") }
}

fn failure_of(vault: &mut Vault, host: &str) -> (FailureClass, String) {
    let answer: SlotAnswer = vault.owner(ATTEMPT, &generate_at(host), home());
    let SlotAnswer::Failed(failure) = answer else { panic!("the generation at {host} is not served: {answer:?}") };
    (failure.class, failure.detail)
}

fn name_the_own_server(vault: &mut Vault, host: &str) {
    let set = vault.set(None, keys::CHAT_OWN_SERVER, Value::Text(host.to_string()));
    vault.done_or_confirmed(set, &SET);
}

#[test]
fn t8_unset_a_route_to_the_own_server_is_refused_and_nothing_is_seen() {
    let service = a_model_server();
    let mut vault = vault_reaching(&service, &[OWN]);
    assert_eq!(failure_of(&mut vault, OWN), (FailureClass::RouteRefused, "host not declared".to_string()));
    vault.ticks(3);
    assert!(service.seen().is_empty(), "the service saw no request");
}

#[test]
fn t8_a_members_setting_of_the_own_server_is_refused_as_risky_and_the_route_stays_shut() {
    let service = a_model_server();
    let mut vault = vault_reaching(&service, &[OWN]);
    let member = vault.let_in("a member", Some(home()));
    // The member holds the power to set a Setting by the Owner's Grant: only the key's RISKY mark stands in the way.
    vault.give(Holder::person(member.person.0), None, &[SET], core_grant::Reach::Vault);
    let refusal = refused(vault.set(Some(member.key), keys::CHAT_OWN_SERVER, Value::Text(OWN.to_string())));
    assert_eq!(refusal.word, Name::new("setting.risky_needs_owner"), "{}", refusal.why);
    assert_eq!(failure_of(&mut vault, OWN), (FailureClass::RouteRefused, "host not declared".to_string()));
    assert!(service.seen().is_empty(), "the service saw no request");
}

#[test]
fn t8_with_the_owners_server_named_a_request_to_another_host_is_refused_by_the_gate_and_nothing_is_seen() {
    let service = a_model_server();
    let mut vault = vault_reaching(&service, &[OWN, OTHER]);
    name_the_own_server(&mut vault, OWN);
    assert_eq!(failure_of(&mut vault, OTHER), (FailureClass::NotSent, "gate.request_not_declared".to_string()), "the Gate holds a request without a key to the host the Owner named");
    vault.ticks(3);
    assert!(service.seen().is_empty(), "the service saw no request");
}

#[test]
fn t8_a_request_to_the_server_the_owner_named_is_an_awaited_send_and_nothing_leaves_inside_the_call() {
    let service = a_model_server();
    let mut vault = vault_reaching(&service, &[OWN]);
    name_the_own_server(&mut vault, OWN);
    let answer = vault.owner_answer(ATTEMPT, &generate_at(OWN), home());
    assert!(matches!(answer, core_gate::types::CallAnswer::Held { .. }), "the attempt waits on the chat wire's send: {answer:?}");
    assert!(service.seen().is_empty(), "nothing leaves inside the call");
    assert!(vault.open_asks().is_empty(), "nobody is asked: the act waits on its send, not on a person");
}

/// T8's served half: the request leaves at the tick after the commit that keeps the attempt waiting, once, to the
/// server the Owner named, and the attempt run again with the answer ends applied.
#[test]
#[ignore = "MW-1 run 2 (row mw1-gate-send): the awaited send at the tick and its answer handed to the act run again"]
fn t8_the_server_the_owner_named_is_sent_the_request_once_at_the_tick_and_the_attempt_ends_applied() {
    let service = a_model_server();
    let mut vault = vault_reaching(&service, &[OWN]);
    name_the_own_server(&mut vault, OWN);
    let core_gate::types::CallAnswer::Held { receipt, .. } = vault.owner_answer(ATTEMPT, &generate_at(OWN), home()) else { panic!("the attempt waits on its send") };
    assert!(service.seen().is_empty(), "nothing leaves inside the call");
    let receipts = vault.ticks(6);
    let seen = service.seen();
    assert_eq!(seen.len(), 1, "one request, to the named server: {seen:?}");
    assert_eq!(seen[0].path, "/v1/chat/completions");
    let ended = receipts.iter().rev().find(|r| r.call == receipt.call && r.end != core_gate::types::ReceiptEnd::Held).map(|r| (r.end, r.word.clone()));
    assert_eq!(ended, Some((core_gate::types::ReceiptEnd::Applied, None)), "the attempt run again with the answer ends applied");
    vault.ticks(3);
    assert_eq!(service.seen().len(), 1, "never sent a second time");
}
