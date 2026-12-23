//! The fifth mend of Secret (the reading of the fourth mend): the final check of a released answer reads every
//! spelling the masking reads, through ONE decoder; a refusal's sentence carries no value. Each line with its test.

use super::*;
use crate::broker::{
    OutsideSend, PlacedRequest, StreamStrip, release_all, strip_values, use_through,
};
use core_base::register::Refusal;

fn owner_puts() -> PutAsk {
    PutAsk { place: world_place(), bindings: vec![binding()], placement: Placement::BearerHeader, paid: false, by: PutBy::Owner(id("owner")), now: Moment(10) }
}

/// MED (`broker.rs:550`, `:620`): the sentence and the word of a refusal are bytes that leave too. A kept value
/// that stands in Secret's own sentence of a withheld answer leaves that sentence empty; a port's word or
/// sentence that holds a value is not handed on.
#[test]
fn a_refusal_of_a_withheld_answer_carries_no_kept_value_in_its_sentence_or_word() {
    let mut ks = Keystore::in_memory();
    put(
        &mut ks,
        SecretValue::from_text("the answer from outside"),
        owner_puts(),
    )
    .unwrap();
    put(&mut ks, SecretValue::new(vec![0xa9]), owner_puts()).unwrap();
    let refused = release_all(&ks, None, &[], "caf\u{e9}".as_bytes()).unwrap_err();
    assert_eq!(
        (refused.word, refused.why.as_str()),
        (words::ANSWER_WITHHELD, "")
    );

    struct Refuses(Option<Refusal>);
    impl OutsideSend for Refuses {
        fn send(&mut self, _: &PlacedRequest) -> Result<Vec<u8>, Refusal> {
            Err(self.0.take().unwrap())
        }
    }
    let record = keep(&mut ks, "stand-in-placed-0008", false);
    put(
        &mut ks,
        SecretValue::from_text("stand-in.kept-0007"),
        owner_puts(),
    )
    .unwrap();
    let admitted = || {
        admit_use(
            &record,
            UseAsk {
                granted: Some(binding()),
                request: OutsideRequest {
                    host: binding().destination.host.clone(),
                    method: "GET".into(),
                    path: "/messages".into(),
                },
                hold: None,
            },
            &RequestTable::default(),
        )
        .unwrap()
    };
    // The port's word is a name the port made: one that holds a kept value is replaced by Secret's word.
    let word = core_base::register::Name::parse("stand-in.kept-0007").unwrap();
    let refused = use_through(
        &ks,
        &record,
        admitted(),
        &mut Refuses(Some(Refusal::new(word, "no route"))),
    )
    .unwrap_err();
    assert_eq!(
        (refused.word, refused.why.as_str()),
        (words::ANSWER_WITHHELD, "no route")
    );
    // The port's sentence spells a kept value so that no mark covers it: what is said instead is Secret's own
    // sentence of a withheld answer after the same check, and a kept value stands in that here: nothing is said.
    let spelled = format!("no route to {}u0073tand-in.kept-0007", '\\');
    let refused = use_through(
        &ks,
        &record,
        admitted(),
        &mut Refuses(Some(Refusal::new(words::EMPTY_VALUE, spelled))),
    )
    .unwrap_err();
    assert_eq!(
        (refused.word, refused.why.as_str()),
        (words::EMPTY_VALUE, "")
    );
}

/// MED (`broker.rs:920`, `:953`): a stream of valid text is never cut inside one of its characters, whatever the
/// sizes of its parts (a kept value that is the second byte of a character: the part that holds it and the rest
/// are withheld, and what left before is whole characters); and the stream's check is the whole answer's, so a
/// spelling under an escape that no mark covered withholds the rest too.
#[test]
fn a_stream_never_cuts_a_character_and_ends_in_the_check_of_the_whole_answer() {
    let mut ks = Keystore::in_memory();
    // A login that renews itself, whose kept value is one byte: the stream reads it beside the placed value.
    let placement = Placement::BearerRenewed {
        issuer: Destination {
            host: "issuer.example".into(),
            subdomains: false,
        },
        path: "/token".into(),
    };
    let record = put(
        &mut ks,
        SecretValue::new(vec![0xa9]),
        PutAsk {
            placement,
            ..owner_puts()
        },
    )
    .unwrap()
    .record;
    let ask = UseAsk {
        granted: Some(binding()),
        request: OutsideRequest {
            host: binding().destination.host.clone(),
            method: "GET".into(),
            path: "/messages".into(),
        },
        hold: None,
    };
    let placed = crate::broker::place_renewed(
        &ks,
        &record,
        admit_use(&record, ask, &RequestTable::default()).unwrap(),
        b"stand-in-placed-0012",
    )
    .unwrap();
    let answer =
        "a long line of text before the caf\u{e9} and a long line of text after it".as_bytes();
    for size in [1, 2, 3, 5, 36, 200] {
        let mut strip = StreamStrip::of(&placed);
        let mut out = Vec::new();
        for part in answer.chunks(size) {
            out.extend(strip.feed(part));
        }
        assert_eq!(
            strip.end().unwrap_err().word,
            words::ANSWER_WITHHELD,
            "parts of {size}"
        );
        assert!(
            std::str::from_utf8(&out).is_ok()
                && answer.starts_with(&out)
                && !contains(&out, b"\xa9"),
            "parts of {size}: {}",
            String::from_utf8_lossy(&out)
        );
    }
    // Bytes that are no text have no character to break: the value becomes its mark at any byte, and the stream goes on.
    let mut strip = StreamStrip::of(&placed);
    let mut out = strip
        .feed(b"\xff\xa9\xfe stand-in-placed-0012\x80 and the rest of a stream that is no text");
    out.extend(strip.end().unwrap());
    assert_eq!(
        out,
        b"\xff[redacted]\xfe [redacted]\x80 and the rest of a stream that is no text"
    );
    // A spelling under two layers of escapes, which no mark covers: the whole answer's check reads it here too,
    // and the stream's end says that it was withheld.
    let mut ks = Keystore::in_memory();
    let record = keep(&mut ks, "stand-in/placed+0013", false);
    let ask = UseAsk {
        granted: Some(binding()),
        request: OutsideRequest {
            host: binding().destination.host.clone(),
            method: "GET".into(),
            path: "/messages".into(),
        },
        hold: None,
    };
    let placed = crate::broker::place(
        &ks,
        &record,
        admit_use(&record, ask, &RequestTable::default()).unwrap(),
    )
    .unwrap();
    let twice = crate::broker::percent_encoded(
        &crate::broker::percent_encoded(b"stand-in/placed+0013", b"0123456789ABCDEF"),
        b"0123456789ABCDEF",
    );
    let answer = [&b"said "[..], &twice, b" in a stream"].concat();
    let mut strip = StreamStrip::of(&placed);
    let out = strip.feed(&answer);
    assert_eq!(strip.end().unwrap_err().word, words::ANSWER_WITHHELD);
    assert!(
        answer.starts_with(&out) && out.len() < 5 + twice.len(),
        "{}",
        String::from_utf8_lossy(&out)
    );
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
