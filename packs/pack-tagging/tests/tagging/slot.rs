//! The tag slot beside the pack that serves it. A pack's crate cannot name another pack's, so `src/slot.rs` spells
//! the forms of `model.tag` and `model.offers` a second time. Here one request and one answer of each are
//! compared byte for byte with the forms of the pack `model` itself, named for the tests only.

use crate::gate::SPANS;
use core_pack_api::base::fingerprint::{Id, Purpose};
use pack_model_routing::forms as theirs;
use pack_tagging::slot as ours;

fn bytes<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

#[test]
fn one_request_and_one_answer_of_model_tag_and_of_model_offers_are_byte_for_byte_the_forms_of_the_pack_that_serves_the_tag_slot() {
    assert_eq!((pack_model_routing::verbs::TAG, pack_model_routing::verbs::OFFERS), (pack_tagging::theirs::MODEL_TAG, pack_tagging::theirs::MODEL_OFFERS), "the two verbs' names");
    let request = r#"{"turn":"00ff","messages":[{"id":"01","text":"Marguerite met Jonas in Lisbon"}],"context":[]}"#;
    // The request of `model.tag`, as `tag.pay` sends it: the same bytes, and the serving pack reads them.
    let asked = ours::CallAsked {
        bind: ours::Bind::Purpose(pack_tagging::theirs::TAG_PURPOSE.into()),
        messages: vec![ours::Message { role: ours::Role::User, parts: vec![ours::Part::Text { text: request.into(), signature: None }] }],
        tools: Vec::new(),
        params: Default::default(),
        schema: None,
        deadline: None,
        nobody_waits: true,
        voice: None,
    };
    let served = theirs::CallAsked {
        bind: theirs::Bind::Purpose("tag".into()),
        messages: vec![theirs::Message { role: theirs::Role::User, parts: vec![theirs::Part::Text { text: request.into(), signature: None }] }],
        tools: Vec::new(),
        params: Default::default(),
        schema: None,
        deadline: None,
        nobody_waits: true,
        voice: None,
    };
    assert_eq!(bytes(&asked), bytes(&served), "CallAsked");
    assert_eq!(postcard::from_bytes::<theirs::CallAsked>(&bytes(&asked)).expect("the serving pack reads the request"), served);
    // The answer of `model.tag`, every field filled: this pack reads its head, which is its first bytes.
    let answered = theirs::CallAnswered {
        parts: vec![theirs::Part::Text { text: SPANS.into(), signature: None }],
        finish: theirs::Finish::Stop,
        usage: Some(theirs::Usage { input: theirs::InputUsage { total: 1_200, cache_read: 300, cache_write: 2 }, output: theirs::OutputUsage { total: 70_000, text: 69_000, reasoning: 1_000 } }),
        served: theirs::ServedBy {
            offer: "stand-in-offer".into(),
            model: "stand-in-tagger-v1".into(),
            locality: theirs::Locality::OnDevice,
            passed_over: vec![theirs::PassedOver { offer: "stand-in-offer-2".into(), why: theirs::Unable::AnswerKept }],
            cost: Some(12),
            attempt: Id::of(Purpose::new("tag.tests"), &[b"attempt"]),
            model_answered: Some("stand-in-tagger-v1-0".into()),
        },
        partial: None,
    };
    let head = ours::CallAnsweredHead {
        parts: vec![ours::Part::Text { text: SPANS.into(), signature: None }],
        finish: ours::Finish::Stop,
        usage: Some(ours::Usage { input: [1_200, 300, 2], output: [70_000, 69_000, 1_000] }),
        served_offer: "stand-in-offer".into(),
        served_model: "stand-in-tagger-v1".into(),
    };
    let (read, _) = postcard::take_from_bytes::<ours::CallAnsweredHead>(&bytes(&answered)).expect("this pack reads the head of the answer");
    assert_eq!(read, head, "CallAnswered, as far as this pack reads it");
    assert!(bytes(&answered).starts_with(&bytes(&head)), "the head is the first bytes of CallAnswered");
    // `model.offers`: the request, and the head of the answer.
    let offers = ours::OffersAsked { bind: ours::Bind::Purpose("tag".into()), kind: ours::CallKind::Tag };
    assert_eq!(bytes(&offers), bytes(&theirs::OffersAsked { bind: theirs::Bind::Purpose("tag".into()), kind: theirs::CallKind::Tag }), "OffersAsked");
    let shown = theirs::OffersShown {
        role: "extraction_encoder".into(),
        able: vec![theirs::OfferAble { offer: "stand-in-offer".into(), model: "stand-in-tagger-v1".into(), provider: "stand-in".into(), locality: theirs::Locality::OwnServer, paid: theirs::PaidBy::Free }],
        unable: vec![theirs::PassedOver { offer: "stand-in-offer-2".into(), why: theirs::Unable::PaidNotCarried }],
    };
    let head = ours::OffersShownHead {
        role: "extraction_encoder".into(),
        able: vec![ours::OfferAble { offer: "stand-in-offer".into(), model: "stand-in-tagger-v1".into(), provider: "stand-in".into(), locality: ours::Locality::OwnServer, paid: ours::PaidBy::Free }],
    };
    let (read, _) = postcard::take_from_bytes::<ours::OffersShownHead>(&bytes(&shown)).expect("this pack reads the head of the offers");
    assert_eq!(read, head, "OffersShown, as far as this pack reads it");
    assert!(bytes(&shown).starts_with(&bytes(&head)), "the head is the first bytes of OffersShown");
}
