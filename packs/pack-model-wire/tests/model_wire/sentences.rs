//! The doors of the gate (brief section 6) that the core as built lets through, one test each, named as the
//! sentence; the others are NOT PASSED in `NOTES.md` with the need's id.

use crate::caller::{ATTEMPT, Attempt, DESCRIBED, home, vault_reaching};
use pack_model_wire::Wire;
use core_pack_api::base::register::Name;
use pack_model_wire::forms::{CallKind, FailureClass, Message, Part, Role, Route, SlotAnswer, SlotDescribed, SlotRequest};
use proofs_host::{Answer, Route as ServiceRoute, Service, refused};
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
        deadline: None, limits: pack_model_wire::forms::ModelLimits::not_stated(), voice: None, raw_controls: Vec::new(),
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
        assert_eq!(described, SlotDescribed { models: Vec::new(), serve_keeps_no_answer: true }, "{wire:?} names no model of its own, and the Gate keeps no answer of its serve entry");
    }
    assert!(service.seen().is_empty(), "a describe sends nothing");
}

/// SENTENCE 2b (a request the wire builds for a host other than the binding's destination is not sent) IS NOT
/// PASSED: need MW-1. The broker judges a kept login's binding (`secret.binding_not_on_record`,
/// `secret.wrong_destination`) when the journalled request is about to leave, after the commit; a wire's act ends
/// refused before it commits an intent, so no request with a login reaches that judgement today. What this proves:
/// a host that no row of the wire's own table names is no route, and nothing is sent. It names no login.
#[test]
fn a_request_for_a_host_no_row_of_the_wire_names_is_no_route_and_nothing_is_sent() {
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

/// The port's "one deadline of the call": an attempt whose deadline has passed at the act's moment ends as
/// `timeout` before a request is built, and nothing is sent. (A request in flight is not cut at the deadline: the
/// request frame carries none, need MW-16.)
#[test]
fn a_call_whose_deadline_has_passed_ends_as_a_timeout_before_a_request_is_built_and_nothing_is_sent() {
    let service = a_chat_completion();
    let mut vault = vault_reaching(&service, &[OPENAI]);
    let mut late = chat_request(Some(OPENAI), CallKind::Generate);
    late.deadline = Some(core_pack_api::rows::scope::Moment(0));
    let answer: SlotAnswer = vault.owner(ATTEMPT, &attempt(&late), home());
    let SlotAnswer::Failed(failure) = answer else { panic!("a call past its deadline: {answer:?}") };
    assert_eq!((failure.class, failure.detail.as_str()), (FailureClass::Timeout, "deadline"));
    assert!(service.seen().is_empty(), "nothing was sent");
}

/// A request of `kind` for `wire`, through the codec `codec`, at `host` under `base_path`, holding `parts`.
fn request_for(kind: CallKind, codec: &str, host: &str, base_path: &str, parts: Vec<Part>) -> SlotRequest {
    let route = Route { provider: "stand-in".to_string(), codec: codec.to_string(), host: Some(host.to_string()), base_path: base_path.to_string(), login: None };
    SlotRequest { kind, route, messages: vec![Message { role: Role::User, parts }], ..chat_request(None, kind) }
}

fn words() -> Part {
    Part::Text { text: "the-request-words-41c7".to_string(), signature: None }
}

/// SENTENCE 1 (a `model.generate` on `wire_chat` is served) IS NOT PASSED: need MW-1. What this proves today: the
/// chat codec builds the request through the real Gate, the filler's entry is not held (no ask is open), the send
/// is refused with MW-1's word, no request leaves (before the close, after the reopen and three ticks) and no
/// stored row holds the request's words.
#[test]
fn a_chat_request_its_codec_builds_reaches_the_send_unheld_and_is_refused_for_mw_1_so_nothing_leaves_and_no_row_holds_its_words() {
    let service = a_chat_completion();
    let mut vault = vault_reaching(&service, &[OPENAI]);
    let refusal = refused(vault.owner_answer(ATTEMPT, &attempt(&chat_request(Some(OPENAI), CallKind::Generate)), home()));
    assert_eq!(refusal.word, Wire::Chat.name("answer_not_at_hand"), "{}", refusal.why);
    assert!(vault.open_asks().is_empty(), "the filler's entry is not held: no ask waits for the Owner");
    vault.reopen();
    let (receipts, refusals) = vault.ticks_and_refusals(3);
    // The core may keep its own one-machine bookkeeping of a refused act that called a port (the act's random seed, kept
    // for a try of the same call) and end it at a tick: such a tick changes no row and holds no act.
    let left: Vec<_> = receipts.iter().filter(|r| !(r.verb == Name::new("gate.tick") && r.changed.is_empty() && r.acts.is_empty())).collect();
    assert!(left.is_empty() && refusals.is_empty(), "a refused act left no work behind: {left:?}");
    assert!(service.seen().is_empty(), "the service saw no request, before the close and after the reopen");
    vault.close();
    assert!(!vault.machine.a_stored_row_holds(b"the-request-words-41c7"), "no row keeps the request's words");
}

/// Every wire whose codec is filled: its request is built from the port's form through the real Gate, its host,
/// method and path are under a row of the wire's own declared requests (else the Gate's `gate.request_not_declared`
/// would stand here), and the send meets MW-1's refusal: nothing leaves. It proves the building and the table,
/// not a served call.
#[test]
fn every_wire_with_a_filled_codec_builds_a_request_its_own_table_covers_and_meets_the_refusal_of_mw_1() {
    const ANTHROPIC: &str = "api.anthropic.com";
    const GEMINI: &str = "generativelanguage.googleapis.com";
    const OPENROUTER: &str = "openrouter.ai";
    const COHERE: &str = "api.cohere.com";
    let service = a_chat_completion();
    let mut vault = vault_reaching(&service, &[OPENAI, ANTHROPIC, GEMINI, OPENROUTER, COHERE, "api.cartesia.ai"]);
    let audio = Part::Audio { media_type: "audio/wav".to_string(), data: "UklGRg==".to_string() };
    let cases = [
        (Wire::Chat, request_for(CallKind::Generate, "openai.chat", OPENROUTER, "/api/v1", vec![words()])),
        (Wire::Messages, request_for(CallKind::Generate, "anthropic.messages", ANTHROPIC, "/v1", vec![words()])),
        (Wire::Gemini, request_for(CallKind::Generate, "gemini.generate", GEMINI, "/v1beta", vec![words()])),
        (Wire::Responses, request_for(CallKind::Generate, "openai.responses", OPENAI, "/v1", vec![words()])),
        (Wire::Embed, request_for(CallKind::Embed, "openai.embed", OPENAI, "/v1", vec![words()])),
        (Wire::Embed, request_for(CallKind::Embed, "cohere.embed", COHERE, "/v2", vec![words()])),
        (Wire::SpeechHosted, request_for(CallKind::Transcribe, "openai.transcribe", OPENAI, "/v1", vec![audio])),
        (Wire::ImageOpenai, request_for(CallKind::Image, "openai.image", OPENAI, "/v1", vec![words()])),
        (Wire::ImageGemini, request_for(CallKind::Image, "gemini.image", GEMINI, "/v1beta", vec![words()])),
        (Wire::ImageOpenrouter, request_for(CallKind::Image, "openrouter.image", OPENROUTER, "/api/v1", vec![words()])),
    ];
    // A Speak call in the voice it names.
    let mut speak = request_for(CallKind::Speak, "cartesia.speech", "api.cartesia.ai", "", vec![words()]);
    speak.voice = Some("stand-in-voice".to_string());
    let cases = cases.into_iter().chain([(Wire::SpeechHosted, speak)]);
    // A rerank call: the query, then one message for each document; its first batch reaches the send.
    let mut rerank = request_for(CallKind::Rerank, "cohere.rerank", COHERE, "/v1", vec![words()]);
    rerank.messages.push(Message { role: Role::User, parts: vec![Part::Text { text: "a document".to_string(), signature: None }] });
    for (wire, request) in cases.chain([(Wire::Rerank, rerank)]) {
        let attempt = Attempt { filler: wire.pack(), request: postcard::to_allocvec(&request).expect("plain data") };
        let refusal = refused(vault.owner_answer(ATTEMPT, &attempt, home()));
        assert_eq!(refusal.word, wire.name("answer_not_at_hand"), "{wire:?} through {}: {}", request.route.codec, refusal.why);
    }
    assert!(vault.open_asks().is_empty(), "no filler's entry is held");
    assert!(service.seen().is_empty(), "nothing left");
}

/// The other side of the test above, so that it cannot pass for the wrong reason: a request the codec builds for
/// a path that no row of the wire's table covers is refused by the Gate as not declared, and is not sent.
#[test]
fn a_request_built_for_a_path_no_row_of_the_wire_covers_is_refused_as_not_declared_and_not_sent() {
    let service = a_chat_completion();
    let mut vault = vault_reaching(&service, &[OPENAI]);
    let request = request_for(CallKind::Generate, "openai.chat", OPENAI, "/v9", vec![words()]);
    let refusal = refused(vault.owner_answer(ATTEMPT, &attempt(&request), home()));
    assert_eq!(refusal.word, Name::new("gate.request_not_declared"), "{}", refusal.why);
    vault.reopen();
    assert!(service.seen().is_empty(), "the service saw no request, before the close and after the reopen");
}

/// The old rule of the filler's entry, through the real Gate: a request is checked against what its model can take
/// (the limits the walk copied into the request) before it is built; one the model cannot take ends the call and
/// nothing is sent. Beside it: a mask needs a wire that carries one, and a Speak call needs the voice it speaks in.
#[test]
fn a_request_its_model_cannot_take_a_mask_for_a_wire_that_carries_none_and_a_speak_call_with_no_voice_end_before_anything_is_sent() {
    use pack_model_wire::forms::{ImageContent, ModelLimits, ToolSpec};
    let service = a_chat_completion();
    let mut vault = vault_reaching(&service, &[OPENAI, "generativelanguage.googleapis.com", "api.cartesia.ai"]);
    let mut answer = |wire: Wire, request: &SlotRequest| -> SlotAnswer {
        vault.owner(ATTEMPT, &Attempt { filler: wire.pack(), request: postcard::to_allocvec(request).expect("plain data") }, home())
    };
    // The model of the offer takes no tool: all false and 0, as the walk hands the limits of a model it has no row of.
    let mut tooled = chat_request(Some(OPENAI), CallKind::Generate);
    tooled.tools = vec![ToolSpec { name: "look".to_string(), description: String::new(), input_schema: "{}".to_string() }];
    tooled.limits = ModelLimits { streaming: false, tool_calling: false, tool_results: false, image_input: false, audio_input: false, json_response: false, reasoning: false, context_tokens: 0, max_output_tokens: 0, prefill: false, reasoning_history: false, provider_max_output_tokens: 0 };
    let SlotAnswer::Failed(failure) = answer(Wire::Chat, &tooled) else { panic!("a tool for a model that takes none") };
    assert_eq!((failure.class, failure.detail.as_str()), (FailureClass::Unsupported, "tool_calling"));
    let image = |data: &str| ImageContent::Base64 { data: data.to_string() };
    let masked = request_for(CallKind::Image, "gemini.image", "generativelanguage.googleapis.com", "/v1beta", vec![words(), Part::Image { media_type: "image/png".to_string(), image: image("AQID") }, Part::ImageMask { media_type: "image/png".to_string(), image: image("CQk=") }]);
    let SlotAnswer::Failed(failure) = answer(Wire::ImageGemini, &masked) else { panic!("a mask for a wire that carries none") };
    assert_eq!((failure.class, failure.detail.as_str()), (FailureClass::Unsupported, "mask"));
    let voiceless = request_for(CallKind::Speak, "cartesia.speech", "api.cartesia.ai", "", vec![words()]);
    let SlotAnswer::Failed(failure) = answer(Wire::SpeechHosted, &voiceless) else { panic!("a Speak call that names no voice") };
    assert_eq!((failure.class, failure.detail.as_str()), (FailureClass::InvalidRequest, "voice id"));
    assert!(service.seen().is_empty(), "nothing was sent");
}
