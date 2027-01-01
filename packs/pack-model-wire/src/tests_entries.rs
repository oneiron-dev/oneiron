//! Drive the compiled entries and inspect the frames they give to the core.
use crate::forms::{
    CallKind, CloneDelete, CloneDeleted, CloneLook, CloneSeen, FailureClass, ImageContent, LoginHandle, Message, Part,
    Role, Route, SlotAnswer, SlotRequest, TargetState, limits_not_stated,
};
use crate::requests::hosts::*;
use crate::speech_hosted::{CARTESIA_VERSION, act_marker};
use crate::test_slot::{message, request, text};
use crate::{Wire, WireBody, body, keys, requests};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Place;
use core_pack_api::{Answer, FarAnswer, HeldAct, PortAnswer, RequestFrame, RequestKey};
use proofs_host::{
    decode,
    models::{BodyAlone, Rows, call_of_a_person, encode, id},
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value as Json, json};

mod awaited;

fn scripted<'a>(
    filler: &'a WireBody,
    settings: &[(Name, i64)],
    replies: impl IntoIterator<Item = PortAnswer>,
) -> BodyAlone<'a> {
    let settings = settings.iter().map(|(k, n)| (k.clone(), Value::Int(*n))).collect();
    let cx = call_of_a_person(Place::whole_world(id("home")), 1, settings);
    BodyAlone::new(filler, cx, Rows::default(), replies)
}

fn call<A: DeserializeOwned>(core: &BodyAlone<'_>, entry: Name, input: &impl Serialize) -> A {
    decode(&core.call(&entry, encode(input)).unwrap().output)
}

fn far(status: u16, body: Json) -> PortAnswer {
    let answer = FarAnswer { status, body: serde_json::to_vec(&body).unwrap(), ..Default::default() };
    PortAnswer::Answered(answer.encode())
}

fn frames(core: &BodyAlone<'_>) -> Vec<RequestFrame> {
    core.ports.take().into_iter().map(|(_, bytes, _)| RequestFrame::read(&bytes).unwrap()).collect()
}

fn route(provider: &str, codec: &str, host: &str, base_path: &str) -> Route {
    Route {
        provider: provider.into(),
        codec: codec.into(),
        host: Some(host.into()),
        base_path: base_path.into(),
        login: Some(LoginHandle { login: id("login"), account: id("account") }),
    }
}

fn cartesia_route() -> Route {
    route("cartesia", "cartesia.speech", CARTESIA, "")
}

fn look() -> CloneLook {
    CloneLook { act: id("the make"), provider: Name::new("cartesia"), route: cartesia_route() }
}

fn delete(provider: &'static str, route: Route) -> CloneDelete {
    CloneDelete { provider: Name::new(provider), route, provider_voice_id: "voice-b".into(), act: id("the drop") }
}

fn page(voice: &str, ours: bool) -> PortAnswer {
    let description = if ours { act_marker(&id("the make")) } else { "someone else's".to_string() };
    far(200, json!({ "data": [{"id":voice, "description":description}], "has_more": !ours }))
}

fn made(id: &str) -> CloneSeen {
    CloneSeen::Made { provider_voice_id: id.into(), state: TargetState::Verified }
}

#[test]
fn cartesias_look_and_delete_name_its_version_and_the_look_follows_the_own_voices_pages() {
    let wire = Wire::SpeechHosted;
    let filler = body(wire);
    let replies = [page("voice-a", false), page("voice-b", true), far(200, json!({}))];
    let core = scripted(&filler, &[], replies);
    assert_eq!(call::<CloneSeen>(&core, wire.name("clone_look"), &look()), made("voice-b"));
    let deleted: CloneDeleted = call(&core, wire.name("clone_delete"), &delete("cartesia", cartesia_route()));
    assert!(deleted.deleted);
    let sent = frames(&core);
    assert_eq!(sent.len(), 3);
    let header = ("cartesia-version".into(), CARTESIA_VERSION.into());
    assert!(sent.iter().all(|frame| frame.headers.contains(&header)));
    let query = |i: usize, name: &str| sent[i].query.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str());
    assert_eq!(query(0, "is_owner"), Some("true"));
    assert_eq!(query(0, "limit"), Some("100"));
    assert_eq!(query(0, "starting_after"), None);
    assert_eq!(query(1, "starting_after"), Some("voice-a"));
    assert_eq!((sent[2].method.as_str(), sent[2].path.as_str()), ("DELETE", "/voices/voice-b"));
}

#[test]
fn a_delete_the_provider_answers_404_is_told_neither_deleted_nor_not_deleted() {
    let wire = Wire::SpeechHosted;
    let filler = body(wire);
    let delete = delete("elevenlabs", route("elevenlabs", "elevenlabs.speech", ELEVENLABS, ""));
    for status in [404, 410] {
        let reply = far(status, json!({"detail":{"status":"voice_not_found"}}));
        let core = scripted(&filler, &[], [reply]);
        let deleted: CloneDeleted = call(&core, wire.name("clone_delete"), &delete);
        assert!(!deleted.deleted, "status {status}");
        let [sent]: [_; 1] = frames(&core).try_into().unwrap();
        assert_eq!((sent.method.as_str(), sent.path.as_str()), ("DELETE", "/v1/voices/voice-b"));
    }
}

#[test]
fn a_look_past_its_bound_of_pages_cannot_tell() {
    let wire = Wire::SpeechHosted;
    let filler = body(wire);
    let seen = |pages: Vec<_>, settings: &[(Name, i64)]| {
        let core = scripted(&filler, settings, pages);
        let found: CloneSeen = call(&core, wire.name("clone_look"), &look());
        (found, frames(&core).len())
    };
    let other = |n| page(&format!("voice-{n}"), false);
    let twelfth = || (0..11).map(other).chain([page("voice-ours", true)]).collect();
    let bound = |n| [(keys::CLONE_LOOK_PAGES_MAX, n)];
    assert_eq!(seen(twelfth(), &[]), (made("voice-ours"), 12));
    assert_eq!(seen(twelfth(), &bound(10)), (CloneSeen::CannotTell, 10));
    assert_eq!(seen(vec![other(0), other(1), other(0)], &[]), (CloneSeen::CannotTell, 3));
    assert_eq!(seen(vec![other(0), other(0), other(0)], &bound(2)), (CloneSeen::CannotTell, 2));
}

fn slot(kind: CallKind, codec: &str, host: &str, base: &str, parts: Vec<Part>) -> SlotRequest {
    let mut r = request(kind, "stand-in-model", "stand-in", codec);
    r.route = route("stand-in", codec, host, base);
    r.messages.push(Message { role: Role::User, parts });
    r.limits = limits_not_stated();
    r
}

fn words() -> Part {
    text("a plain question")
}

fn png() -> Part {
    Part::Image { media_type: "image/png".into(), image: ImageContent::Base64 { data: "iVBORw0KGgo=".into() } }
}

fn speech() -> Part {
    Part::Audio { media_type: "audio/wav".into(), data: "UklGRg==".into() }
}

fn rank(docs: &[&str]) -> SlotRequest {
    let mut r = slot(CallKind::Rerank, "cohere.rerank", COHERE, "/v2", vec![words()]);
    r.messages.extend(docs.iter().map(|s| message(Role::User, s)));
    r
}

fn rerank_with_second_batch(second: PortAnswer) -> Answer {
    let wire = Wire::Rerank;
    let filler = body(wire);
    let first = far(200, json!({"results":[{"index":0,"relevance_score":0.5}]}));
    let core = scripted(&filler, &[(keys::RERANK_BATCH_DOCUMENTS, 1)], [first, second]);
    let mut request = rank(&["first", "second"]);
    request.model = "stand-in-reranker".into();
    request.route = Route {
        provider: "cohere".into(),
        codec: "cohere.rerank".into(),
        host: Some(COHERE.into()),
        ..Default::default()
    };
    request.messages[0] = message(Role::User, "the query");
    let answer = core.call(&wire.serve(), encode(&request)).unwrap();
    assert_eq!(frames(&core).len(), 2);
    answer
}

// A journalled second batch may have left. Retrying could charge twice.
#[test]
fn a_later_rerank_batch_journalled_to_leave_ends_not_known_never_not_sent() {
    let key = RequestKey { act: id("act"), number: 1 };
    let answer = rerank_with_second_batch(PortAnswer::Journalled(key));
    let SlotAnswer::Served { parts, terminal } = decode(&answer.output) else { panic!("no partial scores") };
    assert_eq!(parts, [Part::Score { index: 0, score: 0.5 }]);
    assert_eq!(terminal.partial.unwrap().class, FailureClass::CutAfterSend);
}

#[test]
fn a_later_rerank_batch_held_for_a_yes_is_waited_on() {
    let held = HeldAct(id("held"));
    assert_eq!(rerank_with_second_batch(PortAnswer::Held(held)).waits_on, Some(held));
}

#[test]
fn one_hold_cannot_answer_several_embedding_requests() {
    let wire = Wire::Embed;
    let filler = body(wire);
    let image = Part::Image { media_type: "image/png".into(), image: ImageContent::Base64 { data: "AQID".into() } };
    let request = slot(CallKind::Embed, "cohere.embed", COHERE, "/v2", vec![words(), image]);
    let core = scripted(&filler, &[], [PortAnswer::Held(HeldAct(id("held")))]);
    let refusal = core.call(&wire.serve(), encode(&request)).unwrap_err();
    assert_eq!(refusal.word, wire.name(crate::words::ANSWER_NOT_AT_HAND));
    assert_eq!(frames(&core).len(), 1);
}

#[test]
fn hosted_speech_requires_the_codec_to_match_the_call_before_sending() {
    let wire = Wire::SpeechHosted;
    let filler = body(wire);
    let heard = slot(CallKind::Transcribe, "openai.transcribe", OPENAI, "/v1", vec![speech()]);
    let spoken = slot(CallKind::Speak, "openai.speech", OPENAI, "/v1", vec![words()]);
    let sound = FarAnswer { status: 200, body: vec![0xff, 0xfb], ..Default::default() };
    let core = scripted(&filler, &[], [far(200, json!({"text":"hi"})), PortAnswer::Answered(sound.encode())]);
    for (mut request, wrong) in [(heard, CallKind::Speak), (spoken, CallKind::Transcribe)] {
        assert!(matches!(call(&core, wire.serve(), &request), SlotAnswer::Served { .. }));
        assert_eq!(frames(&core).len(), 1);
        request.kind = wrong;
        let SlotAnswer::Failed(failure) = call(&core, wire.serve(), &request) else { panic!("{wrong:?}") };
        assert_eq!(failure.class, FailureClass::Unsupported);
        assert!(frames(&core).is_empty());
    }
}

fn check_frame(wire: Wire, frame: &RequestFrame, expected: &str) {
    let fits = requests(wire).shapes.iter().any(|row| {
        row.host == frame.host
            && row.method == frame.method
            && core_secret::broker::path_matches(&row.path, &frame.path)
    });
    assert!(fits, "{wire:?} {frame:?}");
    assert_eq!(format!("{} {}{}", frame.method, frame.host, frame.path), expected);
}

#[test]
fn clone_operations_fit_the_hosted_speech_table() {
    use crate::forms::{Clip, CloneMake};
    let wire = Wire::SpeechHosted;
    for (name, host, paths) in [
        (
            "cartesia",
            CARTESIA,
            [
                "POST api.cartesia.ai/voices/clone",
                "GET api.cartesia.ai/voices",
                "DELETE api.cartesia.ai/voices/voice-b",
            ],
        ),
        (
            "elevenlabs",
            ELEVENLABS,
            [
                "POST api.elevenlabs.io/v1/voices/add",
                "GET api.elevenlabs.io/v1/voices",
                "DELETE api.elevenlabs.io/v1/voices/voice-b",
            ],
        ),
    ] {
        let filler = body(wire);
        let core = scripted(&filler, &[], paths.map(|_| far(500, json!({}))));
        let route = route(name, &format!("{name}.speech"), host, "");
        let provider = Name::new(name);
        let clips = vec![Clip { media_type: "audio/mpeg".into(), audio: vec![1, 2, 3], words: "a plain line".into() }];
        let make = CloneMake {
            act: id("the make"),
            provider: provider.clone(),
            route: route.clone(),
            name: "a voice".into(),
            language: "en".into(),
            clips,
        };
        let look = CloneLook { act: make.act, provider, route: route.clone() };
        for (entry, args) in [
            ("clone_make", encode(&make)),
            ("clone_look", encode(&look)),
            ("clone_delete", encode(&delete(name, route))),
        ] {
            let reply = core.call(&wire.name(entry), args);
            if entry == "clone_make" {
                assert_eq!(reply.unwrap_err().word, wire.name(crate::words::PROVIDER_REFUSED));
            } else {
                reply.unwrap();
            }
        }
        let sent = frames(&core);
        assert_eq!(sent.len(), paths.len());
        for (frame, expected) in sent.iter().zip(paths) {
            check_frame(wire, frame, expected);
        }
    }
}
