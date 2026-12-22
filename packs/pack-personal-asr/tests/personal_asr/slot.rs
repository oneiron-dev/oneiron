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
