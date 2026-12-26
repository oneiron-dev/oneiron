//! The entries called through the body with a scripted core: what each request carries and how the answers of
//! several requests make one.

use crate::forms::{
    CallKind, CloneDelete, CloneDeleted, CloneLook, CloneSeen, FailureClass, LoginHandle, Message,
    Part, Role, Route, SlotAnswer, SlotRequest, TargetState, limits_not_stated,
};
use crate::speech_hosted::{CARTESIA_VERSION, act_marker};
use crate::wire_common::apply_output_cap;
use crate::{Wire, body, keys, requests};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Holder, HolderKind};
use core_pack_api::decls::secret::{Destination, RequestClass, RequestShape};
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

// A 404 delete proves no end and must never be told as deleted.
#[test]
fn a_delete_the_provider_answers_404_is_told_neither_deleted_nor_not_deleted() {
    let wire = Wire::SpeechHosted;
    let login = Some(LoginHandle { login: id("login"), account: id("account") });
    for status in [404_u16, 410] {
        let route = Route { provider: "elevenlabs".into(), codec: "elevenlabs.speech".into(), host: Some(requests::hosts::ELEVENLABS.into()), base_path: String::new(), login: login.clone() };
        let core = Scripted::answering(vec![far(status, json!({"detail": {"status": "voice_not_found"}}))]);
        let delete = CloneDelete { provider: Name::new("elevenlabs"), route, provider_voice_id: "voice-b".into(), act: id("the drop") };
        let deleted: CloneDeleted = call(wire, wire.name("clone_delete"), &delete, &[], &core);
        assert!(!deleted.deleted, "a {status} delete proves neither end: {deleted:?}");
        assert_eq!(core.sent.borrow().iter().map(|request| (request.method.as_str(), request.path.as_str())).collect::<Vec<_>>(), vec![("DELETE", "/v1/voices/voice-b")]);
    }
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

/// With no bound set a look reads page after page, past the ten of the old default; the Owner's own number stops it,
/// and so does a list that names a page it already gave.
#[test]
fn a_look_reads_every_page_until_the_owner_sets_a_bound_or_the_list_goes_round() {
    let wire = Wire::SpeechHosted;
    let look = CloneLook {
        act: id("the make"),
        provider: Name::new("cartesia"),
        route: cartesia_route(),
    };
    let page = |voice: usize| {
        far(
            200,
            json!({ "data": [{ "id": format!("voice-{voice}"), "description": "someone else's" }], "has_more": true }),
        )
    };
    let ours = || {
        far(
            200,
            json!({ "data": [{ "id": "voice-ours", "description": act_marker(&id("the make")) }], "has_more": false }),
        )
    };
    let on_the_twelfth = || (0..11).map(page).chain([ours()]).collect();
    let seen = |pages: Vec<PortAnswer>, set: &[(Name, i64)]| {
        let core = Scripted::answering(pages);
        let seen: CloneSeen = call(wire, wire.name("clone_look"), &look, set, &core);
        (seen, core.sent.borrow().len())
    };
    let made = CloneSeen::Made {
        provider_voice_id: "voice-ours".into(),
        state: TargetState::Verified,
    };
    assert_eq!(seen(on_the_twelfth(), &[]), (made, 12));
    assert_eq!(
        seen(on_the_twelfth(), &[(keys::CLONE_LOOK_PAGES_MAX, 10)]),
        (CloneSeen::CannotTell, 10)
    );
    assert_eq!(
        seen(vec![page(0), page(1), page(0)], &[]),
        (CloneSeen::CannotTell, 3)
    );
}

/// A rerank call of two documents, one to a batch, whose first batch the provider scores and whose second is
/// answered `second`.
fn rerank_with_second_batch(second: PortAnswer) -> (core_pack_api::Answer, usize) {
    let text = |text: &str| Message { role: Role::User, parts: vec![Part::Text { text: text.into(), signature: None }] };
    let route = Route { provider: "cohere".into(), codec: "cohere.rerank".into(), host: Some(requests::hosts::COHERE.into()), base_path: String::new(), login: None };
    let messages = vec![text("the query"), text("first"), text("second")];
    let request = SlotRequest {
        kind: CallKind::Rerank,
        model: "stand-in-reranker".into(),
        route,
        messages,
        tools: Vec::new(),
        params: Default::default(),
        provider_options: Default::default(),
        schema: None,
        deadline: None,
        limits: limits_not_stated(),
        voice: None,
        raw_controls: Vec::new(),
    };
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

// ---- Every request frame of each wire fits a row of that wire's own table (host, method, path) ----
//
// A request with a kept login leaves to the binding's destination whatever its shape; the Gate's next rule holds it
// to the pack's own rows of `d.requests`. So each wire's door builds every frame its codecs can build, through the
// body where the body builds it, at the base path of the provider row whose protocol it is, and asserts a row of
// THAT wire's table fits it by the core's own matcher (`*` one segment). A route to a host the wire's table does not
// name is refused before anything is built, and nothing is sent.

fn slot(kind: CallKind, codec: &str, host: &str, base_path: &str, parts: Vec<Part>) -> SlotRequest {
    let route = Route { provider: "stand-in".into(), codec: codec.into(), host: Some(host.into()), base_path: base_path.into(), login: Some(LoginHandle { login: id("login"), account: id("account") }) };
    SlotRequest { kind, model: "stand-in-model".into(), route, messages: vec![Message { role: Role::User, parts }], tools: Vec::new(), params: Default::default(), provider_options: Default::default(), schema: None, deadline: None, limits: limits_not_stated(), voice: None, raw_controls: Vec::new() }
}

fn words() -> Part {
    Part::Text { text: "a plain question".into(), signature: None }
}

/// A core whose every far side answers 500: each call hands over its first frame and ends.
fn far_failing() -> Scripted {
    Scripted::answering((0..32).map(|_| far(500, json!({}))).collect())
}

/// The frames the body hands the core for each request, one at least for each (so a door cannot pass empty).
fn served_frames(wire: Wire, requests: &[SlotRequest]) -> Vec<RequestFrame> {
    let core = far_failing();
    for request in requests {
        let before = core.sent.borrow().len();
        let _ = try_call(wire, wire.serve(), request, &[], &core);
        assert!(core.sent.borrow().len() > before, "{wire:?} through {} at {:?}{} built no frame", request.route.codec, request.route.host, request.route.base_path);
    }
    core.sent.take()
}

fn under_base(base_path: &str, built: crate::forms::WireRequest) -> RequestFrame {
    RequestFrame { method: built.method, path: format!("{}{}", base_path.trim_end_matches('/'), built.path), ..RequestFrame::default() }
}

/// Every frame fits a row of the wire's own table by host, method and path; returns the paths seen.
fn every_frame_fits_a_row(wire: Wire, frames: &[RequestFrame]) -> Vec<String> {
    let table = requests(wire);
    for frame in frames {
        let fits = table.shapes.iter().any(|row| row.host == frame.host && row.method == frame.method && core_secret::broker::path_matches(&row.path, &frame.path));
        assert!(fits, "{wire:?}: no row of its table fits {} {} {}", frame.method, frame.host, frame.path);
    }
    frames.iter().map(|frame| format!("{} {}{}", frame.method, frame.host, frame.path)).collect()
}

/// The same call to a host the wire's table does not name: no route, and nothing is sent.
fn a_host_off_the_table_is_refused(wire: Wire, mut request: SlotRequest) {
    request.route.host = Some("elsewhere.example.com".into());
    let core = far_failing();
    let answer: SlotAnswer = call(wire, wire.serve(), &request, &[], &core);
    let SlotAnswer::Failed(failure) = answer else { panic!("{wire:?}: a host off the table is no route: {answer:?}") };
    assert_eq!((failure.class, failure.detail.as_str()), (FailureClass::RouteRefused, "host not declared"));
    assert!(core.sent.borrow().is_empty(), "{wire:?}: nothing is sent");
}

#[test]
fn every_messages_frame_fits_a_row_of_the_messages_table() {
    let wire = Wire::Messages;
    let request = slot(CallKind::Generate, "anthropic.messages", requests::hosts::ANTHROPIC, "/v1", vec![words()]);
    let seen = every_frame_fits_a_row(wire, &served_frames(wire, std::slice::from_ref(&request)));
    assert_eq!(seen, ["POST api.anthropic.com/v1/messages"]);
    a_host_off_the_table_is_refused(wire, request);
}

#[test]
fn wire_embed_fixed_host_single_request_awaits_and_returns_vectors() {
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode};
    use requests::hosts::{COHERE, OPENAI};

    let wire = Wire::Embed;
    let filler = body(wire);
    let held = core_pack_api::HeldAct(id("embed"));
    let openai = json!({
        "data": [{"index":1,"embedding":[2.0]}, {"index":0,"embedding":[1.0]}],
        "usage":{"prompt_tokens":9}
    });
    let cohere = json!({
        "embeddings":{"float":[[1.0],[2.0]]},
        "meta":{"billed_units":{"input_tokens":9}}
    });
    for (codec, host, reply) in [
        ("openai.embed", OPENAI, openai),
        ("cohere.embed", COHERE, cohere),
    ] {
        let request = slot(CallKind::Embed, codec, host, "/v1", vec![words(), words()]);
        let cx = call_of_a_person(Place::whole_world(id("home")), 1, Default::default());
        let answers = [PortAnswer::Held(held), far(200, reply)];
        let core = BodyAlone::new(&filler, cx, Rows::default(), answers);
        let serve = || core.call(&wire.serve(), encode(&request)).unwrap();
        assert_eq!(serve().waits_on, Some(held));
        let SlotAnswer::Served { parts, terminal } = proofs_host::decode(&serve().output) else {
            panic!("{codec} did not return its vectors");
        };
        assert_eq!(
            parts,
            [
                Part::Vector { values: vec![1.0] },
                Part::Vector { values: vec![2.0] }
            ]
        );
        assert_eq!(terminal.usage.unwrap().input.total, 9);
        let calls = core.ports.take();
        assert_eq!(calls[0].1, calls[1].1, "resume the same request");
    }
}

#[test]
fn one_hold_cannot_answer_several_embedding_requests() {
    use crate::forms::ImageContent;

    let wire = Wire::Embed;
    let image = Part::Image {
        media_type: "image/png".into(),
        image: ImageContent::Base64 {
            data: "AQID".into(),
        },
    };
    let request = slot(
        CallKind::Embed,
        "cohere.embed",
        requests::hosts::COHERE,
        "/v2",
        vec![words(), image],
    );
    let core = Scripted::answering(vec![PortAnswer::Held(core_pack_api::HeldAct(id("held")))]);
    let refusal = try_call(wire, wire.serve(), &request, &[], &core).unwrap_err();
    assert_eq!(refusal.word, wire.name(crate::words::ANSWER_NOT_AT_HAND));
    assert_eq!(core.sent.borrow().len(), 1);
}

/// A provider row has ONE base path for all its codecs: a Cohere row that serves the embedding at `/v1` builds
/// `/v1/embed`, one at `/v2` builds `/v2/embed`; both are rows.
#[test]
fn every_embed_frame_of_each_codec_at_both_paths_of_a_pair_fits_a_row_of_the_embed_table() {
    let wire = Wire::Embed;
    let (openai, cohere) = (requests::hosts::OPENAI, requests::hosts::COHERE);
    let requests = [
        slot(CallKind::Embed, "openai.embed", openai, "/v1", vec![words()]),
        slot(CallKind::Embed, "infinity.embed", openai, "/v1", vec![words()]),
        slot(CallKind::Embed, "jina.embed", openai, "/v1", vec![words()]),
        slot(CallKind::Embed, "cohere.embed", cohere, "/v2", vec![words()]),
        slot(CallKind::Embed, "cohere.embed", cohere, "/v1", vec![words()]),
    ];
    let seen = every_frame_fits_a_row(wire, &served_frames(wire, &requests));
    assert_eq!(seen, ["POST api.openai.com/v1/embeddings", "POST api.openai.com/v1/embeddings", "POST api.openai.com/v1/embeddings", "POST api.cohere.com/v2/embed", "POST api.cohere.com/v1/embed"]);
    let mut jina = requests[2].clone();
    jina.route.host = Some("api.jina.ai".into());
    a_host_off_the_table_is_refused(wire, jina);
}

#[test]
fn hosted_speech_requires_the_codec_to_match_the_call_before_sending() {
    use proofs_host::models::{BodyAlone, Rows, call_of_a_person, encode};
    use requests::hosts::OPENAI;

    let wire = Wire::SpeechHosted;
    let filler = body(wire);
    let cx = call_of_a_person(Place::whole_world(id("home")), 1, Default::default());
    let audio = Part::Audio {
        media_type: "audio/wav".into(),
        data: "UklGRg==".into(),
    };
    let heard = slot(CallKind::Transcribe, "openai.transcribe", OPENAI, "/v1", vec![audio]);
    let spoken = slot(CallKind::Speak, "openai.speech", OPENAI, "/v1", vec![words()]);
    let sound = FarAnswer {
        status: 200,
        body: vec![0xff, 0xfb],
        ..FarAnswer::default()
    };
    let answers = [far(200, json!({"text": "hi"})), PortAnswer::Answered(sound.encode())];
    let core = BodyAlone::new(&filler, cx, Rows::default(), answers);
    let serve = |request: &SlotRequest| -> SlotAnswer {
        proofs_host::decode(&core.call(&wire.serve(), encode(request)).unwrap().output)
    };
    for (mut request, wrong_kind) in [(heard, CallKind::Speak), (spoken, CallKind::Transcribe)] {
        assert!(matches!(serve(&request), SlotAnswer::Served { .. }));
        assert_eq!(core.ports.take().len(), 1);
        request.kind = wrong_kind;
        let SlotAnswer::Failed(failure) = serve(&request) else {
            panic!("{wrong_kind:?} accepted {}", request.route.codec);
        };
        assert_eq!(failure.class, FailureClass::Unsupported);
        assert!(core.ports.borrow().is_empty());
    }
}

/// Hosted speech: the transcription, the speech of each of the three protocols, and the clone's make, look and
/// delete at each vendor that clones.
#[test]
fn every_hosted_speech_frame_with_the_clones_make_look_and_delete_fits_a_row_of_the_hosted_speech_table() {
    let wire = Wire::SpeechHosted;
    let (openai, cartesia, elevenlabs) = (requests::hosts::OPENAI, requests::hosts::CARTESIA, requests::hosts::ELEVENLABS);
    let speak = |codec: &str, host: &str, base: &str| {
        let mut request = slot(CallKind::Speak, codec, host, base, vec![words()]);
        request.voice = Some("stand-in-voice".into());
        request
    };
    let audio = Part::Audio { media_type: "audio/wav".into(), data: "UklGRg==".into() };
    let requests = [slot(CallKind::Transcribe, "openai.transcribe", openai, "/v1", vec![audio]), speak("openai.speech", openai, "/v1"), speak("cartesia.speech", cartesia, ""), speak("elevenlabs.speech", elevenlabs, "")];
    let mut frames = served_frames(wire, &requests);
    let core = far_failing();
    for (provider, codec, host) in [("cartesia", "cartesia.speech", cartesia), ("elevenlabs", "elevenlabs.speech", elevenlabs)] {
        let route = Route { provider: provider.into(), codec: codec.into(), host: Some(host.into()), base_path: String::new(), login: Some(LoginHandle { login: id("login"), account: id("account") }) };
        let clips = vec![crate::forms::Clip { media_type: "audio/mpeg".into(), audio: vec![1, 2, 3], words: "a plain line".into() }];
        let make = crate::forms::CloneMake { act: id("the make"), provider: Name::new(provider), route: route.clone(), name: "a voice".into(), language: "en".into(), clips };
        let look = CloneLook { act: id("the make"), provider: Name::new(provider), route: route.clone() };
        let delete = CloneDelete { provider: Name::new(provider), route, provider_voice_id: "voice-b".into(), act: id("the drop") };
        let _ = try_call(wire, wire.name("clone_make"), &make, &[], &core);
        let _ = try_call(wire, wire.name("clone_look"), &look, &[], &core);
        let _ = try_call(wire, wire.name("clone_delete"), &delete, &[], &core);
    }
    frames.extend(core.sent.take());
    let seen = every_frame_fits_a_row(wire, &frames);
    assert_eq!(
        seen,
        [
            "POST api.openai.com/v1/audio/transcriptions",
            "POST api.openai.com/v1/audio/speech",
            "POST api.cartesia.ai/tts/bytes",
            "POST api.elevenlabs.io/v1/text-to-speech/stand-in-voice",
            "POST api.cartesia.ai/voices/clone",
            "GET api.cartesia.ai/voices",
            "DELETE api.cartesia.ai/voices/voice-b",
            "POST api.elevenlabs.io/v1/voices/add",
            "GET api.elevenlabs.io/v1/voices",
            "DELETE api.elevenlabs.io/v1/voices/voice-b",
        ]
    );
    a_host_off_the_table_is_refused(wire, requests[0].clone());
}

#[test]
fn every_openai_image_frame_the_generation_and_the_edit_fits_a_row_of_its_table() {
    let wire = Wire::ImageOpenai;
    let reference = Part::Image { media_type: "image/png".into(), image: crate::forms::ImageContent::Base64 { data: "iVBORw0KGgo=".into() } };
    let requests = [slot(CallKind::Image, "openai.image", requests::hosts::OPENAI, "/v1", vec![words()]), slot(CallKind::Image, "openai.image", requests::hosts::OPENAI, "/v1", vec![words(), reference])];
    let seen = every_frame_fits_a_row(wire, &served_frames(wire, &requests));
    assert_eq!(seen, ["POST api.openai.com/v1/images/generations", "POST api.openai.com/v1/images/edits"]);
    a_host_off_the_table_is_refused(wire, requests[0].clone());
}

#[test]
fn every_gemini_image_frame_fits_a_row_of_its_table() {
    let wire = Wire::ImageGemini;
    let request = slot(CallKind::Image, "gemini.image", requests::hosts::GEMINI, "/v1beta", vec![words()]);
    let seen = every_frame_fits_a_row(wire, &served_frames(wire, std::slice::from_ref(&request)));
    assert_eq!(seen, ["POST generativelanguage.googleapis.com/v1beta/models/stand-in-model:generateContent"]);
    a_host_off_the_table_is_refused(wire, request);
}

#[test]
fn every_openrouter_image_frame_fits_a_row_of_its_table() {
    let wire = Wire::ImageOpenrouter;
    let request = slot(CallKind::Image, "openrouter.image", requests::hosts::OPENROUTER, "/api/v1", vec![words()]);
    let seen = every_frame_fits_a_row(wire, &served_frames(wire, std::slice::from_ref(&request)));
    assert_eq!(seen, ["POST openrouter.ai/api/v1/images"]);
    a_host_off_the_table_is_refused(wire, request);
}

/// A wire whose call is a session (need G25) declares no row; a wire whose host is the route's (System One,
/// ComfyUI) declares its rows at the bound login's destination only, and its serve through the body is a later run's
/// (MW-1): every call of each of its codecs is refused before a frame is built.
fn a_wire_with_no_row_sends_no_frame(wire: Wire, kind: CallKind) {
    assert!(requests(wire).shapes.iter().all(|row| row.host == RequestShape::BOUND_LOGIN_DESTINATION), "{wire:?} has no row at a fixed host");
    for codec in crate::body::codecs(wire) {
        let mut request = slot(kind, codec, "models.example.com", "", vec![words()]);
        request.voice = Some("stand-in-voice".into());
        a_host_off_the_table_is_refused(wire, request);
    }
}

// ---- The wires whose host is the route's, given at run time: rows at the bound login's destination ----
//
// Every frame such a wire's codec builds, at the owner's host, is covered by a row of its table at the marker when
// the request carries a kept login bound to that host, with its fixed-host twins' class; by the core's own matcher,
// no row covers it without a login, under a login bound to another host, or at a path no row names.

/// Each frame's class under the route's login, and no class without it; returns the shapes seen.
fn every_frame_fits_a_marker_row_only_under_its_login(wire: Wire, frames: Vec<(crate::forms::WireRequest, RequestClass)>) -> Vec<String> {
    use core_secret::broker::{Classified, OutsideRequest, classify_for};
    let table = requests(wire);
    assert!(!table.shapes.is_empty() && table.shapes.iter().all(|row| row.host == RequestShape::BOUND_LOGIN_DESTINATION), "{wire:?}: rows at the marker only");
    let owners = Destination { host: "models.example.com".into(), subdomains: false };
    let elsewhere = Destination { host: "elsewhere.example.com".into(), subdomains: false };
    let mut seen = Vec::new();
    for (built, class) in frames {
        let asked = OutsideRequest { host: owners.host.clone(), method: built.method.clone(), path: built.path.clone() };
        let shape = format!("{} {}", asked.method, asked.path);
        assert!(matches!(classify_for(&table, &asked, Some(&owners)), Classified::Listed(got) if got == class), "{wire:?}: {shape} under the login is {class:?}");
        assert!(matches!(classify_for(&table, &asked, None), Classified::Unlisted), "{wire:?}: {shape} without a login fits no row");
        assert!(matches!(classify_for(&table, &asked, Some(&elsewhere)), Classified::Unlisted), "{wire:?}: {shape} under a login bound elsewhere fits no row");
        seen.push(shape);
    }
    let stray = OutsideRequest { host: owners.host.clone(), method: "POST".into(), path: "/elsewhere".into() };
    assert!(matches!(classify_for(&table, &stray, Some(&owners)), Classified::Unlisted), "{wire:?}: a path no row names fits no row");
    seen
}
