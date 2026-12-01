//! The fifth mend of Secret (the reading of the fourth mend): the final check of a released answer reads every
//! spelling the masking reads, through ONE decoder; a refusal's sentence carries no value. Each line with its test.

use super::*;
use crate::broker::{OutsideSend, PlacedRequest, StreamStrip, release_all, strip_values, use_through};
use core_base::register::Refusal;

fn owner_puts() -> PutAsk {
    PutAsk { place: world_place(), bindings: vec![binding()], placement: Placement::BearerHeader, paid: false, by: PutBy::Owner(id("owner")), now: Moment(10) }
}

/// HIGH (`broker.rs:1061`): a kept value with a character outside ASCII, or a control character, and an answer
/// that spells it as JSON may: `\u` of one unit, a surrogate pair, `\b` and `\f`, and the percent form. The final
/// check reads each spelling to the value's own UTF-8 bytes, so the answer is withheld; handed in plain, the same
/// decoder finds the spelling for the masking and the run it stands in becomes the mark.
#[test]
fn an_answer_that_spells_a_kept_value_with_json_escapes_is_withheld() {
    // The start of the escape of one UTF-16 unit, written apart from its digits.
    let u = |digits: &str| format!("{}u{digits}", '\\');
    for (kept, spelled) in [
        ("stand-in-caf\u{e9}-0001", format!("stand-in-caf{}-0001", u("00e9"))),
        ("stand-in-caf\u{e9}-0001", format!("stand-in-caf{}-0001", u("00E9"))),
        ("stand-in-\u{1f600}-0002", format!("stand-in-{}{}-0002", u("d83d"), u("de00"))),
        ("stand-in\u{8}\u{c}-0003", format!("stand-in{0}b{0}f-0003", '\\')),
        ("stand-in-caf\u{e9}-0004", "stand-in-caf%C3%A9-0004".to_string()),
        ("stand-in-caf\u{e9}-0005", "stand-in-caf%5Cu00e9-0005".to_string()),
    ] {
        let mut ks = Keystore::in_memory();
        put(&mut ks, SecretValue::from_text(kept), owner_puts()).unwrap();
        let answer = format!("{{\"echo\":\"{spelled}\"}}");
        let refused = release_all(&ks, None, &[], answer.as_bytes()).expect_err(&spelled);
        assert_eq!(refused.word, words::ANSWER_WITHHELD, "{spelled}");
        assert_eq!(ks.mask_known_bytes(answer.as_bytes()), crate::broker::WITHHELD, "{spelled}");
        assert_eq!(strip_values(answer.as_bytes(), &[kept.as_bytes()]), b"{\"echo\":\"[redacted]\"}", "{spelled}");
    }
    // An escape the grammar does not have, and half of a pair, stand for themselves: such an answer is handed on.
    let mut ks = Keystore::in_memory();
    put(&mut ks, SecretValue::from_text("stand-in-\u{1f600}-0006"), owner_puts()).unwrap();
    for answer in [format!("stand-in-{}-0006 {}q {} {}", u("d83d"), '\\', u("de00"), u("12")), format!("caf\u{e9} {}", u("00e9"))] {
        assert_eq!(release_all(&ks, None, &[], answer.as_bytes()).unwrap(), answer.as_bytes());
    }
}

/// MED (`broker.rs:550`, `:620`): the sentence and the word of a refusal are bytes that leave too. A kept value
/// that stands in Secret's own sentence of a withheld answer leaves that sentence empty; a port's word or
/// sentence that holds a value is not handed on.
#[test]
fn a_refusal_of_a_withheld_answer_carries_no_kept_value_in_its_sentence_or_word() {
    let mut ks = Keystore::in_memory();
    put(&mut ks, SecretValue::from_text("the answer from outside"), owner_puts()).unwrap();
    put(&mut ks, SecretValue::new(vec![0xa9]), owner_puts()).unwrap();
    let refused = release_all(&ks, None, &[], "caf\u{e9}".as_bytes()).unwrap_err();
    assert_eq!((refused.word, refused.why.as_str()), (words::ANSWER_WITHHELD, ""));

    struct Refuses(Option<Refusal>);
    impl OutsideSend for Refuses {
        fn send(&mut self, _: &PlacedRequest) -> Result<Vec<u8>, Refusal> {
            Err(self.0.take().unwrap())
        }
    }
    let record = keep(&mut ks, "stand-in-placed-0008", false);
    put(&mut ks, SecretValue::from_text("stand-in.kept-0007"), owner_puts()).unwrap();
    let admitted = || admit_use(&record, UseAsk { granted: Some(binding()), request: OutsideRequest { host: binding().destination.host.clone(), method: "GET".into(), path: "/messages".into() }, hold: None }, &RequestTable::default()).unwrap();
    // The port's word is a name the port made: one that holds a kept value is replaced by Secret's word.
    let word = core_base::register::Name::parse("stand-in.kept-0007").unwrap();
    let refused = use_through(&ks, &record, admitted(), &mut Refuses(Some(Refusal::new(word, "no route")))).unwrap_err();
    assert_eq!((refused.word, refused.why.as_str()), (words::ANSWER_WITHHELD, "no route"));
    // The port's sentence spells a kept value so that no mark covers it: what is said instead is Secret's own
    // sentence of a withheld answer after the same check, and a kept value stands in that here: nothing is said.
    let spelled = format!("no route to {}u0073tand-in.kept-0007", '\\');
    let refused = use_through(&ks, &record, admitted(), &mut Refuses(Some(Refusal::new(words::EMPTY_VALUE, spelled)))).unwrap_err();
    assert_eq!((refused.word, refused.why.as_str()), (words::EMPTY_VALUE, ""));
}

/// MED (`custody/deposit.rs:118`): the refusal of a value that holds a mark says which mark, and never writes
/// the mark's text: a refused value that IS the mark would otherwise stand whole in the sentence.
#[test]
fn the_refusal_of_a_value_that_holds_a_mark_never_writes_the_value() {
    let mut ks = Keystore::in_memory();
    for (value, says) in [("[redacted]", "stripped value"), ("stand-in [secret:0009", "handle")] {
        let refused = put(&mut ks, SecretValue::from_text(value), owner_puts()).map(|_| ()).unwrap_err();
        assert_eq!(refused.word, words::VALUE_HOLDS_A_MARK);
        assert!(refused.why.contains(says) && !crate::broker::holds_a_mark(refused.why.as_bytes()), "{}", refused.why);
    }
}

/// MED (`keystore.rs:609`, `broker.rs:937`): the mask's output is sized before its first byte is copied, and the
/// stream's held bytes grow into a new buffer after which the old one is wiped: no growth frees an unmasked copy.
/// Only the helper (`reserve_wiping`) is proved for the stream: the call of it in `StreamStrip::feed` is not.
#[test]
fn the_buffers_of_the_mask_and_of_the_stream_never_grow_over_an_unmasked_copy() {
    let mut ks = Keystore::in_memory();
    put(&mut ks, SecretValue::from_text("k1"), owner_puts()).unwrap();
    let answer = [&b"an unmatched stand-in-escaped-0010 first, then "[..], &b"k1 ".repeat(40)].concat();
    let out = ks.with_known_masked(&answer);
    assert!(out.len() > 2 * answer.len() && !contains(&out, b"k1"));
    assert_eq!(out.capacity(), out.len(), "sized once, for exactly what is written");

    let mut held = b"stand-in-held-0011".to_vec();
    held.shrink_to_fit();
    crate::envelope::reserve_wiping(&mut held, 64);
    let at = held.as_ptr();
    held.extend_from_slice(&[b'x'; 64]);
    assert!(held.as_ptr() == at && held.starts_with(b"stand-in-held-0011"), "the copy after the wiped growth moves nothing");
}

/// MED (`broker.rs:920`, `:953`): a stream of valid text is never cut inside one of its characters, whatever the
/// sizes of its parts (a kept value that is the second byte of a character: the part that holds it and the rest
/// are withheld, and what left before is whole characters); and the stream's check is the whole answer's, so a
/// spelling under an escape that no mark covered withholds the rest too.
#[test]
fn a_stream_never_cuts_a_character_and_ends_in_the_check_of_the_whole_answer() {
    let mut ks = Keystore::in_memory();
    // A login that renews itself, whose kept value is one byte: the stream reads it beside the placed value.
    let placement = Placement::BearerRenewed { issuer: Destination { host: "issuer.example".into(), subdomains: false }, path: "/token".into() };
    let record = put(&mut ks, SecretValue::new(vec![0xa9]), PutAsk { placement, ..owner_puts() }).unwrap().record;
    let ask = UseAsk { granted: Some(binding()), request: OutsideRequest { host: binding().destination.host.clone(), method: "GET".into(), path: "/messages".into() }, hold: None };
    let placed = crate::broker::place_renewed(&ks, &record, admit_use(&record, ask, &RequestTable::default()).unwrap(), b"stand-in-placed-0012").unwrap();
    let answer = "a long line of text before the caf\u{e9} and a long line of text after it".as_bytes();
    for size in [1, 2, 3, 5, 36, 200] {
        let mut strip = StreamStrip::of(&placed);
        let mut out = Vec::new();
        for part in answer.chunks(size) {
            out.extend(strip.feed(part));
        }
        assert_eq!(strip.end().unwrap_err().word, words::ANSWER_WITHHELD, "parts of {size}");
        assert!(std::str::from_utf8(&out).is_ok() && answer.starts_with(&out) && !contains(&out, b"\xa9"), "parts of {size}: {}", String::from_utf8_lossy(&out));
    }
    // Bytes that are no text have no character to break: the value becomes its mark at any byte, and the stream goes on.
    let mut strip = StreamStrip::of(&placed);
    let mut out = strip.feed(b"\xff\xa9\xfe stand-in-placed-0012\x80 and the rest of a stream that is no text");
    out.extend(strip.end().unwrap());
    assert_eq!(out, b"\xff[redacted]\xfe [redacted]\x80 and the rest of a stream that is no text");
    // A spelling under two layers of escapes, which no mark covers: the whole answer's check reads it here too,
    // and the stream's end says that it was withheld.
    let mut ks = Keystore::in_memory();
    let record = keep(&mut ks, "stand-in/placed+0013", false);
    let ask = UseAsk { granted: Some(binding()), request: OutsideRequest { host: binding().destination.host.clone(), method: "GET".into(), path: "/messages".into() }, hold: None };
    let placed = crate::broker::place(&ks, &record, admit_use(&record, ask, &RequestTable::default()).unwrap()).unwrap();
    let twice = crate::broker::percent_encoded(&crate::broker::percent_encoded(b"stand-in/placed+0013", b"0123456789ABCDEF"), b"0123456789ABCDEF");
    let answer = [&b"said "[..], &twice, b" in a stream"].concat();
    let mut strip = StreamStrip::of(&placed);
    let out = strip.feed(&answer);
    assert_eq!(strip.end().unwrap_err().word, words::ANSWER_WITHHELD);
    assert!(answer.starts_with(&out) && out.len() < 5 + twice.len(), "{}", String::from_utf8_lossy(&out));
}

/// MED (`envelope.rs:186`, `:187`): a stored envelope that arrives in pieces has each frame's header judged
/// before its body is buffered. One byte past the longest part the leaf can make is refused at the length; a
/// frame inside that bound whose header the leaf refuses, or whose header says another length than the frame,
/// is refused once the header's bytes are read, however long the body it claims. A whole envelope still reads.
#[test]
fn a_frame_in_pieces_has_its_header_judged_before_its_body_is_buffered() {
    use serde::Deserialize;
    use serde::de::value::{Error, SeqDeserializer};
    let one = crate::envelope::seal_with(&[7; 32], T, b"thing", &vec![9; leaf_crypto::ONEV_HEADER_PREFIX_MAX + 6000]).into_bytes();
    let (head, frame) = one.split_at(17);
    let read = |bytes: &[u8]| {
        let asked = std::cell::Cell::new(0usize);
        let read = Envelope::deserialize(SeqDeserializer::<_, Error>::new(bytes.iter().copied().inspect(|_| asked.set(asked.get() + 1))));
        (read.ok().map(Envelope::into_bytes), asked.get())
    };
    assert_eq!(read(&one), (Some(one.clone()), one.len()));
    let longest = leaf_crypto::ONEV_HEADER_PREFIX_MAX + leaf_crypto::MAX_PLAINTEXT_LEN + leaf_crypto::TAG_LEN;
    let said = |len: usize, part: &[u8]| [head, &(len as u32).to_le_bytes()[..], part, &[0; 8000]].concat();
    assert_eq!(read(&said(longest + 1, &frame[4..])), (None, head.len() + 4 + 1), "one byte past the longest part");
    let header_read = head.len() + 4 + leaf_crypto::ONEV_HEADER_PREFIX_MAX + 1;
    assert!(header_read < one.len(), "the fixture's body is longer than a header");
    // A header the leaf refuses (its first byte is changed), and a frame that says more than its header does.
    let mut bad_header = frame[4..].to_vec();
    bad_header[0] ^= 0xff;
    for bad in [said(frame.len() - 4, &bad_header), said(frame.len() - 4 + 2000, &frame[4..])] {
        assert_eq!(read(&bad), (None, header_read), "refused at the header, with no more of the body asked for");
    }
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
