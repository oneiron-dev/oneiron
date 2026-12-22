//! The pack's copy of `model-routing`'s forms (`src/model_forms.rs`) against the landed hub (a dev-dependency):
//! one request and one answer, byte for byte, and the eleventh variant of `Unable` on the copy's bytes.

use core_pack_api::base::fingerprint::{Id, Purpose};
use pack_model_routing::forms as hub;
use pack_span_summary::model_forms as copy;

fn bytes<T: serde::Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// A list of one able offer and one offer marked `outside_agent`: the copy writes the eleventh variant as byte 10
/// (the hub's tenth, `AnswerKept`, is byte 9 in the same place), reads it back, and the able offer is the one served.
#[test]
fn an_answer_that_passed_over_a_marked_offer_reads_with_the_eleventh_variant_at_byte_ten_and_the_able_offer_is_found() {
    let attempt = Id::of(Purpose::new("summary.test"), &[b"attempt"]);
    let served = |why: copy::Unable| copy::CallAnswered {
        parts: vec![copy::Part::Text { text: "the words".into(), signature: None }],
        finish: copy::Finish::Stop,
        usage: None,
        served: copy::ServedBy { offer: "able".into(), model: "m".into(), locality: copy::Locality::ThirdParty, passed_over: vec![copy::PassedOver { offer: "marked".into(), why }], cost: None, attempt, model_answered: None },
        partial: None,
    };
    let theirs = hub::CallAnswered {
        parts: vec![hub::Part::Text { text: "the words".into(), signature: None }],
        finish: hub::Finish::Stop,
        usage: None,
        served: hub::ServedBy { offer: "able".into(), model: "m".into(), locality: hub::Locality::ThirdParty, passed_over: vec![hub::PassedOver { offer: "marked".into(), why: hub::Unable::AnswerKept }], cost: None, attempt, model_answered: None },
        partial: None,
    };
    let (kept, marked) = (bytes(&served(copy::Unable::AnswerKept)), bytes(&served(copy::Unable::OutsideAgent)));
    assert_eq!(kept, bytes(&theirs), "the copy's tenth variant is the hub's");
    let differ: Vec<(u8, u8)> = kept.iter().zip(&marked).filter(|(a, b)| a != b).map(|(a, b)| (*a, *b)).collect();
    assert_eq!((kept.len(), differ), (marked.len(), vec![(9, 10)]), "the eleventh variant is byte 10, in the same place");
    let read: copy::CallAnswered = postcard::from_bytes(&marked).expect("an answer naming a marked offer reads");
    assert_eq!((read.served.offer.as_str(), &read.served.passed_over[0].why), ("able", &copy::Unable::OutsideAgent), "the able offer is found");
}
