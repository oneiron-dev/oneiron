//! The names and forms of other packs that this crate spells again (`src/called.rs`), compared with those packs'
//! own, byte for byte: a pack's crate cannot name another pack's crate, so only a test can hold them together.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use pack_model_routing::forms as hub;
use pack_voice::called as mine;
use serde::Serialize;
use std::collections::BTreeMap;

fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

#[test]
fn a_call_of_the_hub_is_written_and_its_answer_read_byte_for_byte_as_the_hub_does() {
    let params = BTreeMap::from([("temperature".to_string(), "0.2".to_string())]);
    let theirs = hub::CallAsked {
        bind: hub::Bind::Role("tts_deferred".to_string()),
        messages: vec![hub::Message { role: hub::Role::User, parts: vec![hub::Part::Text { text: "say this".to_string(), signature: None }, hub::Part::Audio { media_type: "audio/wav".to_string(), data: "UklGRg==".to_string() }] }],
        tools: Vec::new(),
        params: params.clone(),
        schema: Some("{}".to_string()),
        deadline: Some(Moment(5)),
        nobody_waits: true,
        voice: Some("provider-voice-0001".to_string()),
    };
    let ours = mine::CallAsked {
        bind: mine::Bind::Role("tts_deferred".to_string()),
        messages: vec![mine::Message { role: mine::Role::User, parts: vec![mine::Part::Text { text: "say this".to_string(), signature: None }, mine::Part::Audio { media_type: "audio/wav".to_string(), data: "UklGRg==".to_string() }] }],
        tools: Vec::new(),
        params,
        schema: Some("{}".to_string()),
        deadline: Some(Moment(5)),
        nobody_waits: true,
        voice: Some("provider-voice-0001".to_string()),
    };
    assert_eq!(bytes(&ours), bytes(&theirs));
    assert_eq!(bytes(&mine::Bind::Purpose("voice".to_string())), bytes(&hub::Bind::Purpose("voice".to_string())));

    // An answer with every part of it filled: read as this crate's form and written again, it is the same bytes.
    let passed = |why| hub::PassedOver { offer: "offer-a".to_string(), why };
    let answered = hub::CallAnswered {
        parts: vec![hub::Part::Text { text: "heard words".to_string(), signature: Some("s".to_string()) }, hub::Part::Audio { media_type: "audio/wav".to_string(), data: "UklGRg==".to_string() }],
        finish: hub::Finish::Other { name: "provider:odd".to_string() },
        usage: Some(hub::Usage { input: hub::InputUsage { total: 12, cache_read: 4, cache_write: 1 }, output: hub::OutputUsage { total: 5, text: 4, reasoning: 1 } }),
        served: hub::ServedBy {
            offer: "offer-b".to_string(),
            model: "family/model".to_string(),
            locality: hub::Locality::ThirdParty,
            passed_over: vec![
                passed(hub::Unable::Cooling { until: Moment(9), why: hub::CooldownWhy::Cleared }),
                passed(hub::Unable::Failed(hub::FailureClass::CutAfterSend)),
                passed(hub::Unable::PaidNotCarried),
                passed(hub::Unable::AnswerKept),
            ],
            cost: Some(7),
            attempt: Id::of(Purpose::new("voice.tests"), &[b"attempt"]),
            model_answered: Some("model-echo".to_string()),
        },
        partial: Some(hub::Failure { class: hub::FailureClass::QuotaSpent, retry_after_secs: Some(3), resets_at: vec![1, 2], spent: Some(hub::SpentKind::Credit), detail: "code".to_string() }),
    };
    let read: mine::CallAnswered = postcard::from_bytes(&bytes(&answered)).expect("this crate reads the hub's answer");
    assert_eq!(bytes(&read), bytes(&answered));
    assert_eq!(read.texts().collect::<Vec<_>>(), ["heard words"]);
    assert_eq!(read.first_audio(), Some("UklGRg=="));

    use pack_model_routing::verbs;
    assert_eq!(
        [mine::names::MODEL_TRANSCRIBE_UNKEPT, mine::names::MODEL_SPEAK_UNKEPT, mine::names::MODEL_GENERATE_UNKEPT, mine::names::MODEL_BIND, mine::names::MODEL_ATTEMPT_FREE_UNKEPT, mine::names::MODEL_OFFERS],
        [verbs::TRANSCRIBE_UNKEPT, verbs::SPEAK_UNKEPT, verbs::GENERATE_UNKEPT, verbs::BIND, verbs::ATTEMPT_FREE_UNKEPT, verbs::OFFERS]
    );

    assert_eq!(mine::names::MODEL_FILL, pack_model_routing::kinds::FILL, "the row a caller held first names");
    // The question a bound voice asks before each clause, and its answer (reading line 11): `model.offers`.
    assert_eq!(bytes(&mine::OffersAsked { bind: mine::Bind::Role("tts_deferred".to_string()), kind: mine::CallKind::Speak }), bytes(&hub::OffersAsked { bind: hub::Bind::Role("tts_deferred".to_string()), kind: hub::CallKind::Speak }));
    assert_eq!(bytes(&mine::CallKind::Image), bytes(&hub::CallKind::Image), "the kinds of call, to the last, in the hub's order");
    let able = |paid| hub::OfferAble { offer: "offer-a".to_string(), model: "family/model".to_string(), provider: "provider".to_string(), locality: hub::Locality::OwnServer, paid };
    let shown = hub::OffersShown { role: "tts_deferred".to_string(), able: vec![able(hub::PaidBy::Use), able(hub::PaidBy::Plan), able(hub::PaidBy::Free)], unable: vec![passed(hub::Unable::KindNotServed)] };
    let read: mine::OffersShown = postcard::from_bytes(&bytes(&shown)).expect("this crate reads the offers shown");
    assert_eq!(bytes(&read), bytes(&shown));
    assert_eq!(read.able[0].provider, "provider");
}

#[test]
fn the_verdict_of_egress_policy_and_the_voice_of_agent_voices_are_read_byte_for_byte_as_those_packs_write_them() {
    let about = Some(RowKey::new(Name::new("talk.turn"), vec![1, 2, 3]));
    assert_eq!(bytes(&mine::JudgeArgs { text: "a clause".to_string(), about: about.clone() }), bytes(&pack_egress_policy::forms::JudgeArgs { text: "a clause".to_string(), about: about.clone() }));
    let verdict = pack_egress_policy::forms::Verdict { word: Name::new("egress.stopped"), rule: Some("a-rule".to_string()), deliver: false, matched: vec!["a-rule".to_string()], not_judged: vec!["b".to_string()], help: about };
    let read: mine::Verdict = postcard::from_bytes(&bytes(&verdict)).expect("this crate reads the verdict");
    assert_eq!(bytes(&read), bytes(&verdict));
    assert!(!read.deliver);
    assert_eq!(mine::names::EGRESS_JUDGE, pack_egress_policy::verbs::JUDGE);

    use pack_agent_voices::forms as voices;
    let ours = mine::VoiceFor { voice: "narrator".to_string(), provider: Name::new("provider"), clip_each_call: false, register: Some("calm".to_string()), include_generated: true };
    let theirs = voices::VoiceFor { voice: "narrator".to_string(), provider: Name::new("provider"), clip_each_call: false, register: Some("calm".to_string()), include_generated: true };
    assert_eq!(bytes(&ours), bytes(&theirs));
    let clip = voices::Clip { media_type: "audio/wav".to_string(), audio: vec![1, 2], words: "words".to_string() };
    for given in [voices::VoiceGiven::Target { provider_voice_id: "provider-voice-0001".to_string() }, voices::VoiceGiven::Clips { voice: "narrator".to_string(), register: "calm".to_string(), clips: vec![clip] }] {
        let read: mine::VoiceGiven = postcard::from_bytes(&bytes(&given)).expect("this crate reads the voice given");
        assert_eq!(bytes(&read), bytes(&given));
    }
    assert_eq!(mine::names::VOICE_FOR, pack_agent_voices::verbs::VOICE_FOR);
}

/// Every part of the ask and of a reply filled, a served row with its two times among them: the same bytes both ways.
#[test]
fn an_ask_of_recall_is_written_and_its_reply_read_byte_for_byte_as_recall_does() {
    use pack_recall_ranking::forms as recall;
    let id = Id::of(Purpose::new("voice.tests"), &[b"row"]);
    let key = RowKey::new(Name::new("memory.claim"), vec![1, 2, 3]);
    let ours = mine::AskArgs {
        question: "the plan".to_string(),
        vector: Some(vec![0.5]),
        vector_space: Some(id),
        kinds: vec![Name::new("memory.claim")],
        seeds: vec![key.clone()],
        window: Some(mine::TimeWindow {
            from_ms: Some(1),
            until_ms: Some(2),
            clock: mine::Clock::Both,
        }),
        effort: Some(mine::names::RECALL_EFFORT_CALL.to_string()),
        rows: Some(3),
        reader: Some("reader".to_string()),
        reader_tokens: Some(4),
        deadline_ms: Some(5),
        form: Some("txt".to_string()),
    };
    let theirs = recall::AskArgs {
        question: "the plan".to_string(),
        vector: Some(vec![0.5]),
        vector_space: Some(id),
        kinds: vec![Name::new("memory.claim")],
        seeds: vec![key.clone()],
        window: Some(recall::TimeWindow {
            from_ms: Some(1),
            until_ms: Some(2),
            clock: recall::Clock::Both,
        }),
        effort: Some("call".to_string()),
        rows: Some(3),
        reader: Some("reader".to_string()),
        reader_tokens: Some(4),
        deadline_ms: Some(5),
        form: Some("txt".to_string()),
    };
    assert_eq!(bytes(&ours), bytes(&theirs));

    let served = recall::Served {
        key: key.clone(),
        version: id,
        kind: Name::new("memory.claim"),
        place: Place::whole_world(id),
        sources: vec![key.clone()],
        sources_not_shown: 1,
        score: 0.5,
        parts: vec![recall::Part {
            signal: recall::Signal::Matched,
            value: 1.0,
        }],
        text: "the plan is to leave at nine".to_string(),
        occurred: Some(Moment(6)),
        learned: Moment(7),
    };
    let reply = recall::Reply {
        mark: recall::Mark::Partial,
        why: vec![recall::Why::RowsCeiling { at_most: 8 }],
        effort: "light".to_string(),
        rows: vec![served.clone(), served],
        cut: vec![recall::Cut {
            key,
            why: recall::CutWhy::NotApproved,
        }],
        withheld_by_floor: 9,
        empty: Some(recall::Empty {
            reason: "no_data".to_string(),
            hint: "a hint".to_string(),
        }),
        reads: vec![recall::ReadMade {
            read: recall::Read::Ladder,
            hits: 10,
        }],
        run: Some(id),
        text: Some("the text".to_string()),
        handle: Some(vec![11]),
    };
    let read: mine::Reply =
        postcard::from_bytes(&bytes(&reply)).expect("this crate reads recall's reply");
    assert_eq!(bytes(&read), bytes(&reply));
    assert_eq!(
        (read.rows[1].occurred, read.rows[1].learned),
        (Some(Moment(6)), Moment(7))
    );
    assert_eq!(mine::names::RECALL_ASK, pack_recall_ranking::verbs::ASK);
}
