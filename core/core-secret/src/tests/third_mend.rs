//! The third mend of Secret (the reading of the second mend): the lines on what goes back from outside and on a
//! deposit's rollback, each with the test that shows it.

use super::*;
use crate::broker::release;

fn owner_puts(placement: Placement) -> PutAsk {
    PutAsk { place: world_place(), bindings: vec![binding()], placement, paid: false, by: PutBy::Owner(id("owner")), now: Moment(10) }
}

/// HIGH (`broker.rs:504`): a kept value is bytes, and need not be text. An answer to a request with no placed
/// login that says such a value back is masked as one that says a text back: known values are matched on windows
/// of the answer's bytes, before anything is split into runs of text.
#[test]
fn a_kept_value_that_is_no_text_is_masked_in_an_answer_to_a_request_with_no_placed_login() {
    let mut ks = Keystore::in_memory();
    let no_text: &[u8] = b"\xffstand-in\xfe\x80value\xc3-0001";
    assert!(String::from_utf8(no_text.to_vec()).is_err());
    let kept = put(&mut ks, SecretValue::new(no_text.to_vec()), owner_puts(Placement::BearerHeader)).unwrap().record;
    let text = keep(&mut ks, "stand-in-value-0002", false);
    // Said back alone, between text, between bytes that are no text, and beside a kept value that is text.
    let answer = [&b"{\"echo\":\""[..], no_text, b"\"} \xfe", no_text, b"\x80 stand-in-value-0002 ", no_text].concat();
    let released = release(&ks, None, &answer);
    assert!(!contains(&released, no_text) && !contains(&released, b"stand-in-value-0002"), "{}", String::from_utf8_lossy(&released));
    let (handle, text_handle) = (crate::Handle(kept.id).text(), crate::Handle(text.id).text());
    assert_eq!(released, [&b"{\"echo\":\""[..], handle.as_bytes(), b"\"} \xfe", handle.as_bytes(), b"\x80 ", text_handle.as_bytes(), b" ", handle.as_bytes()].concat());
    // The text door answers as before, on whole characters.
    assert_eq!(ks.mask_known_values("say stand-in-value-0002 \u{e9}"), format!("say {text_handle} \u{e9}"));
}
