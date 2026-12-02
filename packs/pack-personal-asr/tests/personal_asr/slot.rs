//! The hub's forms as this pack spells them, compared byte for byte with the hub's own crate (guide 9.15): one
//! request this pack reads, one answer it writes, the description, and the teacher's call and its answer's head.

use pack_model_routing::forms as hub;
use pack_personal_asr::slot_forms as asr;
use std::collections::BTreeMap;

fn bytes<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

#[test]
fn a_transcribe_request_of_the_hub_reads_as_this_packs_slot_request() {
    let route = hub::Route { provider: "asr".into(), codec: "local".into(), host: None, base_path: String::new(), login: None };
    let request = hub::SlotRequest {
        kind: hub::CallKind::Transcribe,
        model: "stand-in-base".into(),
        route,
        messages: vec![hub::Message { role: hub::Role::User, parts: vec![hub::Part::Audio { media_type: "audio/wav".into(), data: "UklGRg==".into() }] }],
        tools: Vec::new(),
        params: BTreeMap::from([("temperature".to_string(), "0".to_string())]),
        provider_options: BTreeMap::new(),
        schema: None,
        deadline: Some(core_pack_api::rows::scope::Moment(7)),
        limits: hub::ModelLimits { audio_input: true, context_tokens: 3, ..hub::ModelLimits::default() },
        voice: None,
        raw_controls: vec!["tools".into()],
    };
    let read: asr::SlotRequest = postcard::from_bytes(&bytes(&request)).expect("reads as this pack's form");
    assert_eq!(bytes(&read), bytes(&request), "the same bytes again");
    assert_eq!(read.kind, asr::CallKind::Transcribe);
}

#[test]
fn this_packs_served_answer_and_description_read_as_the_hubs() {
    let terminal = asr::Terminal { finish: asr::Finish::Stop, usage: None, model_answered: Some("stand-in-base+asr.v2".into()), partial: None };
    let served = asr::SlotAnswer::Served { parts: vec![asr::Part::Text { text: "words".into(), signature: None }], terminal };
    let theirs: hub::SlotAnswer = postcard::from_bytes(&bytes(&served)).expect("the hub reads it");
    assert_eq!(bytes(&theirs), bytes(&served));
    let failed = asr::SlotAnswer::Failed(asr::Failure::of(asr::FailureClass::NotSent, "asr.no_adapter_in_force"));
    let theirs: hub::SlotAnswer = postcard::from_bytes(&bytes(&failed)).expect("the hub reads it");
    assert!(matches!(theirs, hub::SlotAnswer::Failed(ref f) if f.class == hub::FailureClass::NotSent && f.class.after() == hub::AfterFailure::HandOn), "a failure the walk hands on");
    let described = asr::SlotDescribed { models: vec![asr::ModelHere { model: "stand-in-base".into(), ready: true, kinds: vec![asr::CallKind::Transcribe] }], serve_keeps_no_answer: true };
    let theirs: hub::SlotDescribed = postcard::from_bytes(&bytes(&described)).expect("the hub reads it");
    assert_eq!(bytes(&theirs), bytes(&described));
}

#[test]
fn the_teachers_call_is_the_hubs_call_asked_and_its_answers_head_reads() {
    let call = asr::CallAsked {
        bind: asr::Bind::Role("asr_teacher".into()),
        messages: vec![asr::Message { role: asr::Role::User, parts: vec![asr::Part::Audio { media_type: "audio/wav".into(), data: "UklGRg==".into() }] }],
        tools: Vec::new(),
        params: BTreeMap::new(),
        schema: None,
        deadline: None,
        nobody_waits: true,
        voice: None,
    };
    let theirs: hub::CallAsked = postcard::from_bytes(&bytes(&call)).expect("the hub reads it");
    assert_eq!(bytes(&theirs), bytes(&call));
    let attempt = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("asr.test"), &[b"a"]);
    let served = hub::ServedBy { offer: "offer-teacher".into(), model: "teacher".into(), locality: hub::Locality::OnDevice, passed_over: Vec::new(), cost: None, attempt, model_answered: None };
    let answered = hub::CallAnswered { parts: vec![hub::Part::Text { text: "the label".into(), signature: None }], finish: hub::Finish::Stop, usage: None, served, partial: None };
    let (head, _): (asr::CallAnsweredHead, _) = postcard::take_from_bytes(&bytes(&answered)).expect("the head reads");
    assert_eq!((head.locality, head.offer.as_str()), (asr::Locality::OnDevice, "offer-teacher"));
}
