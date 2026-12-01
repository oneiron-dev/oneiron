//! The sixth mend of Secret (the reading of the fifth mend): every decoding step's bytes are judged, and a stream
//! lets no byte of a form leave that it may not cut. Each line of the reading with its test.

use super::*;
use crate::broker::{OutsideSend, PlacedRequest, StreamStrip, release_all, strip_values, use_through};
use core_base::register::Refusal;

fn owner_puts() -> PutAsk {
    PutAsk { place: world_place(), bindings: vec![binding()], placement: Placement::BearerHeader, paid: false, by: PutBy::Owner(id("owner")), now: Moment(10) }
}

/// A placed request of a login that renews itself, whose kept value is `kept`: a stream reads it beside the placed value.
fn placed_over(kept: &[u8]) -> PlacedRequest {
    let mut ks = Keystore::in_memory();
    let placement = Placement::BearerRenewed { issuer: Destination { host: "issuer.example".into(), subdomains: false }, path: "/token".into() };
    let record = put(&mut ks, SecretValue::new(kept.to_vec()), PutAsk { placement, ..owner_puts() }).unwrap().record;
    let ask = UseAsk { granted: Some(binding()), request: OutsideRequest { host: binding().destination.host.clone(), method: "GET".into(), path: "/messages".into() }, hold: None };
    crate::broker::place_renewed(&ks, &record, admit_use(&record, ask, &RequestTable::default()).unwrap(), b"stand-in-placed-0015").unwrap()
}

/// HIGH (`broker.rs:1131`): the bytes of EVERY decoding step are a reading of their own. A kept value that holds a
/// percent triplet, spelled with one JSON escape, is the JSON-decoded bytes before any percent pass; one that
/// holds a JSON escape's text, spelled with one percent triplet, is the percent-decoded bytes before any JSON
/// pass. Both are withheld by the final check, and the masking writes its mark over the run of each.
#[test]
fn the_bytes_of_every_decoding_step_are_judged_in_both_orders() {
    let b = '\\';
    for (kept, spelled) in [
        ("stand-in:p%40ss@h?a=1&b=2-0016".to_string(), format!("stand-in:p%40ss@h?a=1{b}u0026b=2-0016")),
        ("stand-in/p%40ss@host-0017".to_string(), format!("stand-in{b}/p%40ss@host-0017")),
        (format!("stand-in{b}n@host-0018"), format!("stand-in{b}n%40host-0018")),
    ] {
        let mut ks = Keystore::in_memory();
        put(&mut ks, SecretValue::from_text(&kept), owner_puts()).unwrap();
        let answer = format!("{{\"echo\":\"{spelled}\"}}");
        let refused = release_all(&ks, None, &[], answer.as_bytes()).expect_err(&spelled);
        assert_eq!(refused.word, words::ANSWER_WITHHELD, "{spelled}");
        assert_eq!(strip_values(answer.as_bytes(), &[kept.as_bytes()]), b"{\"echo\":\"[redacted]\"}", "{spelled}");
    }
    // The same escapes around another text hold no value: the answer is handed on as it is.
    let mut ks = Keystore::in_memory();
    put(&mut ks, SecretValue::from_text("stand-in:p%40ss@h?a=1&b=2-0016"), owner_puts()).unwrap();
    let other = format!("{{\"echo\":\"stand-in:p%40ss@h?a=1{b}u0026b=3-0016 {b}n%40\"}}");
    assert_eq!(release_all(&ks, None, &[], other.as_bytes()).unwrap(), other.as_bytes());
}

/// MED (`broker.rs:992`): a form that starts before the bytes a part may release and may not be cut (it starts
/// inside a character of a stream that is valid text) withholds at once: no byte of it leaves, wherever the
/// edge of what is held back falls in it.
#[test]
fn a_form_that_may_not_be_cut_withholds_before_a_byte_of_it_leaves() {
    let kept = [0xa9, b'k', 1, 2, 3, 4, 5, 6];
    let placed = placed_over(&kept);
    for tail in 0..96 {
        let answer = [&b"a line of text before the value \xc3"[..], &kept, &vec![b'.'; tail]].concat();
        let mut strip = StreamStrip::of(&placed);
        let out = strip.feed(&answer);
        assert!(answer.starts_with(&out) && !out.contains(&0xa9), "{tail} bytes after the value: {out:?}");
        assert_eq!(strip.end().unwrap_err().word, words::ANSWER_WITHHELD, "{tail} bytes after the value");
    }
}

/// MED (`broker.rs:1044`): once the bytes seen are no valid text there is no character to cut, as in the whole
/// answer's pass: a value that follows a lead byte becomes its mark and the stream goes on (SC5), whether the
/// byte that is no text came in an earlier part or stands after the value in the same one.
#[test]
fn a_stream_that_is_no_text_is_cut_at_any_byte() {
    let kept = [0xa9, b'k', 1, 2, 3, 4, 5, 6];
    let placed = placed_over(&kept);
    let rest = b" and the rest of a stream that is no text, longer than the bytes a stream holds back";
    for (parts, marked) in [
        ([&b"\xff"[..], &[&b"\xc3"[..], &kept, rest].concat()], [&b"\xff\xc3[redacted]"[..], rest].concat()),
        ([&[&b"\xc3"[..], &kept, b"\xff"].concat()[..], rest], [&b"\xc3[redacted]\xff"[..], rest].concat()),
        ([&[&b"\xf0\x9f"[..], &kept].concat()[..], rest], [&b"\xf0\x9f[redacted]"[..], rest].concat()),
    ] {
        let mut strip = StreamStrip::of(&placed);
        let mut out = Vec::new();
        for part in parts {
            out.extend(strip.feed(part));
        }
        out.extend(strip.end().unwrap());
        assert_eq!(out, marked, "{}", String::from_utf8_lossy(&marked));
    }
}

/// LOW (`tests/fifth_mend.rs:70`): the usual case of a port's sentence that is withheld. No kept value stands in
/// Secret's own sentence of a withheld answer, so that sentence is what is said, under the port's word, which
/// the release leaves as it is. (Whether such a refusal should also take Secret's word is an open line of the notes.)
#[test]
fn a_withheld_sentence_of_the_port_is_replaced_by_the_sentence_of_a_withheld_answer() {
    struct Refuses(Option<Refusal>);
    impl OutsideSend for Refuses {
        fn send(&mut self, _: &PlacedRequest) -> Result<Vec<u8>, Refusal> {
            Err(self.0.take().unwrap())
        }
    }
    let mut ks = Keystore::in_memory();
    let record = keep(&mut ks, "stand-in-placed-0020", false);
    put(&mut ks, SecretValue::from_text("stand-in.kept-0021"), owner_puts()).unwrap();
    let ask = UseAsk { granted: Some(binding()), request: OutsideRequest { host: binding().destination.host.clone(), method: "GET".into(), path: "/messages".into() }, hold: None };
    let admitted = admit_use(&record, ask, &RequestTable::default()).unwrap();
    let spelled = format!("no route to {}u0073tand-in.kept-0021", '\\');
    let refused = use_through(&ks, &record, admitted, &mut Refuses(Some(Refusal::new(words::EMPTY_VALUE, spelled)))).unwrap_err();
    assert_eq!(refused.word, words::EMPTY_VALUE);
    assert!(refused.why.starts_with("the answer from outside still held a kept value") && !refused.why.contains("kept-0021"), "{}", refused.why);
}
