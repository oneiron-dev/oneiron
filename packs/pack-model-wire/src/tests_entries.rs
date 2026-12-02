//! The entries called through the body with a scripted core: what each request carries and how the answers of
//! several requests make one.

use crate::forms::{CallKind, CloneDelete, CloneDeleted, CloneLook, CloneSeen, FailureClass, LoginHandle, Message, ModelLimits, Part, Role, Route, SlotAnswer, SlotRequest, TargetState};
use crate::speech_hosted::{CARTESIA_VERSION, act_marker};
use crate::wire_common::apply_output_cap;
use crate::{Wire, body, keys, requests};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Moment, Place, ScopeValue};
use core_pack_api::rows::store::{BlobHash, ByteRange, Row, RowKey, View};
use core_pack_api::{ActContext, ActInput, CompiledBody, CoreCalls, FarAnswer, InnerCall, PortAnswer, PortCall, RequestFrame, SettingsInForce};
use serde_json::json;
use std::cell::RefCell;
use std::collections::VecDeque;

fn id(text: &str) -> Id {
    Id::of(Purpose::new("model-wire.tests"), &[text.as_bytes()])
}

/// A core that answers each port call with the next scripted answer and keeps every frame the body handed it.
#[derive(Default)]
struct Scripted {
    answers: RefCell<VecDeque<PortAnswer>>,
    sent: RefCell<Vec<RequestFrame>>,
}

impl Scripted {
    fn answering(answers: Vec<PortAnswer>) -> Scripted {
        Scripted { answers: RefCell::new(answers.into()), ..Scripted::default() }
    }
}

fn far(status: u16, body: serde_json::Value) -> PortAnswer {
    PortAnswer::Answered(FarAnswer { status, body: serde_json::to_vec(&body).unwrap(), ..FarAnswer::default() }.encode())
}

impl CoreCalls for Scripted {
    fn call_verb(&self, verb: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(Name::new("model-wire.tests.no_verb"), format!("no verb {verb} here")))
    }
    fn call_port(&self, _: &PortCall, request: &[u8], _: Option<&core_pack_api::BoundEnvelope>) -> PortAnswer {
        self.sent.borrow_mut().push(RequestFrame::read(request).expect("a request frame"));
        self.answers.borrow_mut().pop_front().expect("a scripted answer")
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(Name::new("model-wire.tests.no_blob"), "no bytes here"))
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None // this stand-in starts no fill
    }
    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(Name::new("model-wire.tests.no_blob"), "no bytes here"))
    }
    fn memory(&self) -> &dyn core_pack_api::rows::memory::MemoryCalls {
        &core_memory::narrowed::NarrowedMemory
    }
}

struct NoRows;
impl View for NoRows {
    fn get(&self, _: &RowKey) -> Option<Row> {
        None
    }
    fn scan(&self, _: &Name, _: &[u8]) -> Vec<(Vec<u8>, Row)> {
        Vec::new()
    }
    fn seq(&self) -> u64 {
        0
    }
}

fn call<T: serde::Serialize, A: serde::de::DeserializeOwned>(wire: Wire, entry: Name, request: &T, settings: &[(Name, i64)], core: &Scripted) -> A {
    let answer = try_call(wire, entry, request, settings, core).expect("the entry answers");
    postcard::from_bytes(&answer.output).expect("the port's form")
}

fn try_call<T: serde::Serialize>(wire: Wire, entry: Name, request: &T, settings: &[(Name, i64)], core: &Scripted) -> Result<core_pack_api::Answer, Refusal> {
    let owner = Holder { kind: HolderKind::Person, id: id("owner") };
    let settings: SettingsInForce = settings.iter().map(|(key, value)| (key.clone(), Value::Int(*value))).collect();
    let cx = ActContext { actor: owner, for_whom: owner, place: Place::whole_world(id("home")), settings, at: Moment(1), act: id("act"), scope: ScopeValue::nothing(owner.id, Moment(1)) };
    let input = ActInput { args: postcard::to_allocvec(request).unwrap(), ..ActInput::default() };
    body(wire).call(&entry, &cx, &NoRows, &postcard::to_allocvec(&input).unwrap(), core)
}

fn cartesia_route() -> Route {
    let login = Some(LoginHandle { login: id("login"), account: id("account") });
    Route { provider: "cartesia".into(), codec: "cartesia.speech".into(), host: Some(requests::hosts::CARTESIA.into()), base_path: String::new(), login }
}

fn query(frame: &RequestFrame, name: &str) -> Option<String> {
    frame.query.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone())
}

/// Old `design/cartesia.rs` lines 3-4: every call to Cartesia names its version; the look asks for the caller's
/// own voices, 100 to a page, and follows `has_more` by the last voice's id.
#[test]
fn cartesias_look_and_delete_name_its_version_and_the_look_follows_the_own_voices_pages() {
    let wire = Wire::SpeechHosted;
    let marker = act_marker(&id("the make"));
    let core = Scripted::answering(vec![
        far(200, json!({ "data": [{ "id": "voice-a", "description": "someone else's" }], "has_more": true })),
        far(200, json!({ "data": [{ "id": "voice-b", "description": marker }], "has_more": false })),
        far(200, json!({})),
    ]);
    let look = CloneLook { act: id("the make"), provider: Name::new("cartesia"), route: cartesia_route() };
    let seen: CloneSeen = call(wire, wire.name("clone_look"), &look, &[], &core);
    assert_eq!(seen, CloneSeen::Made { provider_voice_id: "voice-b".into(), state: TargetState::Verified });
    let delete = CloneDelete { provider: Name::new("cartesia"), route: cartesia_route(), provider_voice_id: "voice-b".into(), act: id("the drop") };
    let deleted: CloneDeleted = call(wire, wire.name("clone_delete"), &delete, &[], &core);
    assert!(deleted.deleted);
    let sent = core.sent.borrow();
    assert_eq!(sent.len(), 3, "two pages, one delete");
    assert!(sent.iter().all(|frame| frame.headers.contains(&("cartesia-version".into(), CARTESIA_VERSION.into()))), "every call names the version: {sent:?}");
    assert_eq!((query(&sent[0], "is_owner").as_deref(), query(&sent[0], "limit").as_deref(), query(&sent[0], "starting_after")), (Some("true"), Some("100"), None));
    assert_eq!(query(&sent[1], "starting_after").as_deref(), Some("voice-a"));
    assert_eq!((sent[2].method.as_str(), sent[2].path.as_str()), ("DELETE", "/voices/voice-b"));
}

/// The lead's ruling on a delete's answer, inline: a 404 or 410 (no proof the voice is gone) and a 5xx (the delete may
/// have run) are NOT CONFIRMED, `deleted: false` ("not known yet"); only a refusal of the request is "not deleted".
#[test]
fn an_inline_delete_answered_without_proof_either_way_is_not_known_yet_and_only_a_refusal_is_not_deleted() {
    let wire = Wire::SpeechHosted;
    let delete = CloneDelete { provider: Name::new("cartesia"), route: cartesia_route(), provider_voice_id: "voice-b".into(), act: id("the drop") };
    for status in [404, 410, 503] {
        let core = Scripted::answering(vec![far(status, json!({ "detail": { "status": "voice_not_found", "message": "stand-in" } }))]);
        let deleted: CloneDeleted = call(wire, wire.name("clone_delete"), &delete, &[], &core);
        assert!(!deleted.deleted, "status {status}: not known yet");
    }
    let core = Scripted::answering(vec![far(403, json!({ "detail": { "status": "forbidden", "message": "stand-in" } }))]);
    let refused = try_call(wire, wire.name("clone_delete"), &delete, &[], &core).expect_err("a refused delete is not deleted");
    assert_eq!(refused.word, wire.name(crate::words::PROVIDER_REFUSED));
}

/// Past the Setting's bound of pages the look answers that it cannot tell, never that the voice is not there.
#[test]
fn a_look_past_its_bound_of_pages_cannot_tell() {
    let wire = Wire::SpeechHosted;
    let page = || far(200, json!({ "data": [{ "id": "voice-a", "description": "someone else's" }], "has_more": true }));
    let core = Scripted::answering(vec![page(), page(), page()]);
    let look = CloneLook { act: id("the make"), provider: Name::new("cartesia"), route: cartesia_route() };
    let seen: CloneSeen = call(wire, wire.name("clone_look"), &look, &[(keys::CLONE_LOOK_PAGES_MAX, 2)], &core);
    assert_eq!((seen, core.sent.borrow().len()), (CloneSeen::CannotTell, 2));
}

/// Old FIX 11228 (`models/rerank.rs`): a later batch that does not leave ends the call with what the batches
/// before it scored, a partial, never the whole call refused.
#[test]
fn a_rerank_batch_that_does_not_leave_answers_what_the_batches_before_it_scored_fix_11228() {
    let text = |text: &str| Message { role: Role::User, parts: vec![Part::Text { text: text.into(), signature: None }] };
    let route = Route { provider: "cohere".into(), codec: "cohere.rerank".into(), host: Some(requests::hosts::COHERE.into()), base_path: String::new(), login: None };
    let request = SlotRequest {
        kind: CallKind::Rerank,
        model: "stand-in-reranker".into(),
        route,
        messages: vec![text("the query"), text("first"), text("second")],
        tools: Vec::new(),
        params: Default::default(),
        provider_options: Default::default(),
        schema: None,
        deadline: None,
        limits: ModelLimits::not_stated(),
        voice: None,
        raw_controls: Vec::new(),
    };
    let refused = PortAnswer::Refused(Refusal::new(Name::new("model-wire.tests.refused"), "the second batch"));
    let core = Scripted::answering(vec![far(200, json!({ "results": [{ "index": 0, "relevance_score": 0.5 }] })), refused]);
    let answer: SlotAnswer = call(Wire::Rerank, Wire::Rerank.serve(), &request, &[(keys::RERANK_BATCH_DOCUMENTS, 1)], &core);
    let SlotAnswer::Served { parts, terminal } = answer else { panic!("a partial is served: {answer:?}") };
    assert_eq!(parts, vec![Part::Score { index: 0, score: 0.5 }]);
    assert_eq!(terminal.partial.map(|failure| failure.class), Some(FailureClass::NotSent));
}

/// A rerank call of two documents, one to a batch, whose first batch the provider scores and whose second is
/// answered `second`.
fn rerank_with_second_batch(second: PortAnswer) -> (core_pack_api::Answer, usize) {
    let text = |text: &str| Message { role: Role::User, parts: vec![Part::Text { text: text.into(), signature: None }] };
    let route = Route { provider: "cohere".into(), codec: "cohere.rerank".into(), host: Some(requests::hosts::COHERE.into()), base_path: String::new(), login: None };
    let messages = vec![text("the query"), text("first"), text("second")];
    let request = SlotRequest { kind: CallKind::Rerank, model: "stand-in-reranker".into(), route, messages, tools: Vec::new(), params: Default::default(), provider_options: Default::default(), schema: None, deadline: None, limits: ModelLimits::not_stated(), voice: None, raw_controls: Vec::new() };
    let core = Scripted::answering(vec![far(200, json!({ "results": [{ "index": 0, "relevance_score": 0.5 }] })), second]);
    let owner = Holder { kind: HolderKind::Person, id: id("owner") };
    let settings: SettingsInForce = [(keys::RERANK_BATCH_DOCUMENTS, Value::Int(1))].into_iter().collect();
    let cx = ActContext { actor: owner, for_whom: owner, place: Place::whole_world(id("home")), settings, at: Moment(1), act: id("act"), scope: ScopeValue::nothing(owner.id, Moment(1)) };
    let input = ActInput { args: postcard::to_allocvec(&request).unwrap(), ..ActInput::default() };
    let answer = body(Wire::Rerank).call(&Wire::Rerank.serve(), &cx, &NoRows, &postcard::to_allocvec(&input).unwrap(), &core).expect("the entry answers");
    let sent = core.sent.borrow().len();
    (answer, sent)
}

/// The lead's ruling on FIX 11228 (old `models/rerank.rs`): a later batch journalled to leave at the commit DID
/// leave, so the later part ends `CutAfterSend` ("not known: nothing is sent again", the hub's names), never
/// `NotSent`, which a caller hands on and pays for twice; the earlier scores stand as the partial.
#[test]
fn a_later_rerank_batch_journalled_to_leave_ends_not_known_never_not_sent() {
    let key = core_pack_api::RequestKey { act: id("act"), number: 1 };
    let (answer, sent) = rerank_with_second_batch(PortAnswer::Journalled(key));
    assert_eq!(sent, 2);
    let served: SlotAnswer = postcard::from_bytes(&answer.output).expect("a slot answer");
    let SlotAnswer::Served { parts, terminal } = served else { panic!("a partial is served: {served:?}") };
    assert_eq!(parts, vec![Part::Score { index: 0, score: 0.5 }]);
    assert_eq!(terminal.partial.map(|failure| failure.class), Some(FailureClass::CutAfterSend));
}

/// The lead's ruling: a later batch held for a yes is waited on, as every held fill of the pack, never answered
/// as a batch that was not sent.
#[test]
fn a_later_rerank_batch_held_for_a_yes_is_waited_on() {
    let held = core_pack_api::HeldAct(id("held"));
    let (answer, _) = rerank_with_second_batch(PortAnswer::Held(held));
    assert_eq!(answer.waits_on, Some(held), "the act waits on the held batch: {answer:?}");
}

/// Old `models/output_cap.rs` `apply`: with no ask the provider's ceiling is sent; the wire's fallback only where
/// no ceiling is stated; an ask is cut at the ceiling.
#[test]
fn with_no_ask_the_providers_ceiling_is_sent_before_the_wires_fallback() {
    let capped = |provider: u64, asked: Option<u64>| {
        let mut body = serde_json::Map::new();
        if let Some(asked) = asked {
            body.insert("max_tokens".into(), asked.into());
        }
        let limits = ModelLimits { provider_max_output_tokens: provider, ..ModelLimits::not_stated() };
        apply_output_cap(&mut body, "max_tokens", &limits, Some(4096));
        body["max_tokens"].as_u64()
    };
    assert_eq!(capped(64_000, None), Some(64_000), "a row's 64000 is not cut at the Setting's 4096");
    assert_eq!(capped(0, None), Some(4096), "no ceiling stated: the fallback");
    assert_eq!(capped(64_000, Some(100_000)), Some(64_000), "an ask is cut at the ceiling");
}
