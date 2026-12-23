//! The names of other packs that this crate spells again (`src/called.rs`), compared with those packs' own: a pack's
//! crate cannot name another pack's crate, so only a test can hold them together. The forms of the hub, of recall, of
//! agent-voices and of `egress-policy` are the types of their crates of forms, which keep their bytes.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use pack_voice::called as mine;
use serde::Serialize;

fn bytes<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// The hub's forms are its own here (the crate `forms-model-call` keeps their bytes): what this crate still spells of
/// the hub are the names of its verbs and of a kind of row, and what it reads of an answer is its words and its sound.
#[test]
fn the_hubs_verbs_are_named_as_it_names_them_and_its_answers_words_and_sound_are_read() {
    use mine::names;
    use pack_model_routing::verbs;
    assert_eq!(
        [
            names::MODEL_TRANSCRIBE_UNKEPT,
            names::MODEL_SPEAK_UNKEPT,
            names::MODEL_GENERATE_UNKEPT,
            names::MODEL_BIND,
            names::MODEL_ATTEMPT_FREE_UNKEPT,
            names::MODEL_OFFERS,
        ],
        [
            verbs::TRANSCRIBE_UNKEPT,
            verbs::SPEAK_UNKEPT,
            verbs::GENERATE_UNKEPT,
            verbs::BIND,
            verbs::ATTEMPT_FREE_UNKEPT,
            verbs::OFFERS,
        ]
    );
    assert_eq!(
        names::MODEL_FILL,
        pack_model_routing::kinds::FILL,
        "the row a caller held first names"
    );
    let answered = mine::CallAnswered {
        parts: vec![
            mine::Part::Text {
                text: "heard words".to_string(),
                signature: Some("s".to_string()),
            },
            mine::Part::Audio {
                media_type: "audio/wav".to_string(),
                data: "UklGRg==".to_string(),
            },
        ],
        finish: mine::Finish::Stop,
        usage: None,
        served: mine::ServedBy {
            offer: "offer-b".to_string(),
            model: "family/model".to_string(),
            locality: mine::Locality::ThirdParty,
            passed_over: Vec::new(),
            cost: None,
            attempt: Id::of(Purpose::new("voice.tests"), &[b"attempt"]),
            model_answered: None,
        },
        partial: None,
    };
    let words: Vec<_> = mine::texts(&answered).collect();
    assert_eq!(words, ["heard words"]);
    assert_eq!(mine::first_audio(&answered), Some("UklGRg=="));
}

#[test]
fn the_verdict_of_egress_policy_is_read_byte_for_byte_as_that_pack_writes_it() {
    let about = Some(RowKey::new(Name::new("talk.turn"), vec![1, 2, 3]));
    assert_eq!(bytes(&mine::JudgeArgs { text: "a clause".to_string(), about: about.clone() }), bytes(&pack_egress_policy::forms::JudgeArgs { text: "a clause".to_string(), about: about.clone() }));
    let verdict = pack_egress_policy::forms::Verdict { word: Name::new("egress.stopped"), rule: Some("a-rule".to_string()), deliver: false, matched: vec!["a-rule".to_string()], not_judged: vec!["b".to_string()], help: about };
    let read: mine::Verdict = postcard::from_bytes(&bytes(&verdict)).expect("this crate reads the verdict");
    assert_eq!(bytes(&read), bytes(&verdict));
    assert!(!read.deliver);
    assert_eq!(mine::names::EGRESS_JUDGE, pack_egress_policy::verbs::JUDGE);
}

#[test]
fn the_verbs_of_recall_and_of_agent_voices_are_named_as_those_packs_name_them() {
    assert_eq!(mine::names::RECALL_ASK, pack_recall_ranking::verbs::ASK);
    assert_eq!(mine::names::VOICE_FOR, pack_agent_voices::verbs::VOICE_FOR);
}
