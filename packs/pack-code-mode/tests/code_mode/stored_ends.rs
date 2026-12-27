use core_pack_api::base::register::Name;
use core_pack_api::base::{Id, Purpose};
use pack_code_mode::call_journal::CallAnswer;
use pack_code_mode::forms::{RunState, encode, read};
use serde::{Serialize, de::DeserializeOwned};

fn stored<T: Serialize + DeserializeOwned + PartialEq + std::fmt::Debug>(bytes: &[u8], value: T) {
    let decoded = read::<T>(bytes).unwrap();
    assert_eq!(decoded, value);
    assert_eq!(encode(&decoded), bytes);
}

#[test]
fn run_states_keep_their_postcard_tags_and_payloads() {
    use RunState::*;
    stored(&[0], Running);
    stored(&[1], Finished);
    stored(
        b"\x02\x03a.b",
        Failed {
            word: Name::new("a.b"),
        },
    );
    stored(&[3], Cancelled);
    stored(&[4], AwaitingReview);
    stored(&[5, 0], EndedOnHeld { held: None });
    let id = Id::of(Purpose::new("codemode.test"), &[b"held"]);
    let mut bytes = vec![5, 1, 33];
    bytes.extend(id.to_stored());
    stored(&bytes, EndedOnHeld { held: Some(id) });
    stored(&[6], Expired);
}

#[test]
fn call_answers_keep_their_postcard_tags_and_held_is_only_one_byte() {
    use CallAnswer::*;
    stored(&[0, 2, 0, 255], Inline(vec![0, 255]));
    stored(
        b"\x01\x02ab\x80\x01",
        Kept {
            handle: "ab".into(),
            len: 128,
        },
    );
    stored(b"\x02\x03a.b", VerbRefused { word: "a.b".into() });
    stored(b"\x03\x03a.b", GateRefused { word: "a.b".into() });
    stored(b"\x04\x03a.b", Failed { word: "a.b".into() });
    stored(&[5], Erased);
    stored(b"\x06\x03a.b", NotAtHand { word: "a.b".into() });
    stored(&[7], AnswerWithheld);
    stored(&[8], Held);
    assert_eq!(read::<CallAnswer>(&[8, 1]), None);
}
