//! A redaction boundary inside a UTF-8 character withholds the answer.

use super::*;
use crate::broker::{OutsideSend, PlacedRequest, place, release, use_through};
use core_base::register::Refusal;

/// A placed value that ends as a handle's mark begins, and a kept value of one byte (`C3`).
const ENDS_AS_THE_MARK_BEGINS: &str = "xa[secre";

fn placed_beside_a_kept_byte(ks: &mut Keystore, byte: u8) -> (CustodyRecord, PlacedRequest) {
    put(ks, SecretValue::new(vec![byte]), put_ask()).unwrap();
    let record = keep(ks, ENDS_AS_THE_MARK_BEGINS, false);
    let placed = place(ks, &record, admit_use(&record, request("GET", "/messages"), &RequestTable::default()).unwrap()).unwrap();
    (record, placed)
}

#[test]
fn an_answer_of_valid_text_is_never_broken_by_a_kept_value_inside_one_of_its_characters() {
    let mut ks = Keystore::in_memory();
    put(&mut ks, SecretValue::new(vec![0xa9]), put_ask()).unwrap();
    let answer = "{\"name\":\"caf\u{e9}\"}".as_bytes();
    let out = release(&ks, None, answer);
    assert!(
        std::str::from_utf8(&out).is_ok() && !contains(&out, b"\xa9"),
        "{}",
        String::from_utf8_lossy(&out)
    );
    assert_eq!(out, crate::broker::WITHHELD);
    assert_eq!(ks.mask_known_bytes(answer), crate::broker::WITHHELD);
    // An answer of valid text without the byte is handed on unchanged.
    assert_eq!(
        release(&ks, None, b"{\"name\":\"cafe \xe2\x82\xac\"}"),
        b"{\"name\":\"cafe \xe2\x82\xac\"}"
    );
}
/// A port that refuses with a sentence of its own.
struct Refuses(&'static str);

impl OutsideSend for Refuses {
    fn send(&mut self, _: &PlacedRequest) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::WRONG_DESTINATION, self.0))
    }
}

#[test]
fn a_refusal_sentence_that_would_carry_a_value_is_not_said() {
    let mut ks = Keystore::in_memory();
    let (record, _) = placed_beside_a_kept_byte(&mut ks, 0xc3);
    let refused = use_through(&ks, &record, admitted(&record), &mut Refuses("the far side said xa\u{e9} and went away")).unwrap_err();
    assert!(!refused.why.contains(ENDS_AS_THE_MARK_BEGINS) && !refused.why.contains("far side") && !refused.why.contains('\u{fffd}'), "{}", refused.why);
    assert_eq!(refused.word, words::WRONG_DESTINATION, "the port's word stays");
    // A sentence that holds no value is said as the port said it.
    assert_eq!(use_through(&ks, &record, admitted(&record), &mut Refuses("no route to the far side")).unwrap_err().why, "no route to the far side");
}
