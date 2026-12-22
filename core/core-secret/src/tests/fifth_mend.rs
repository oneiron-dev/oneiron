//! The fifth mend of Secret (the reading of the fourth mend): the final check of a released answer reads every
//! spelling the masking reads, through ONE decoder; a refusal's sentence carries no value. Each line with its test.

use super::*;
use crate::broker::{release_all, strip_values};

fn owner_puts() -> PutAsk {
    PutAsk { place: world_place(), bindings: vec![binding()], placement: Placement::BearerHeader, paid: false, by: PutBy::Owner(id("owner")), now: Moment(10) }
}

/// The decoder reads an escape to the UTF-8 of its character; a far side that writes a value that is NO text into
/// JSON byte by byte spells each byte from 0x80 up as the character of that number, with an escape or without.
/// The final check reads each layer that way too, so such an answer is withheld (no mark is written for it).
#[test]
fn an_answer_that_spells_a_value_that_is_no_text_byte_by_byte_is_withheld() {
    let u = |digits: &str| format!("{}u{digits}", '\\');
    let kept = [b's', b't', 0xe9, 0xff, 0x80, b'-', b'0', b'0', b'1', b'4'];
    let mut ks = Keystore::in_memory();
    put(&mut ks, SecretValue::new(kept.to_vec()), owner_puts()).unwrap();
    for spelled in [format!("st{}{}{}-0014", u("00e9"), u("00ff"), u("0080")), "st\u{e9}\u{ff}\u{80}-0014".to_string()] {
        let answer = format!("{{\"echo\":\"{spelled}\"}}");
        assert_eq!(release_all(&ks, None, &[], answer.as_bytes()).expect_err(&spelled).word, words::ANSWER_WITHHELD);
        assert_eq!(strip_values(answer.as_bytes(), &[&kept]), crate::broker::WITHHELD, "{spelled}");
    }
    // The same characters around another text hold no value: the answer is handed on as it is.
    let other = "{\"echo\":\"st\u{e9}\u{ff}-0014 caf\u{e9}\"}".as_bytes();
    assert_eq!(release_all(&ks, None, &[], other).unwrap(), other);
}
