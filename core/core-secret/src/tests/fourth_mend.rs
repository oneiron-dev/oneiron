//! The fourth mend of Secret (the reading of the third mend): the release of an answer is judged ONCE, on the
//! bytes that would leave, and fails closed; a mark never breaks text. Each line with the test that shows it.

use super::*;
use crate::broker::{OutsideSend, PlacedRequest, StreamStrip, place, release, strip_values, use_through};
use core_base::register::Refusal;

fn owner_puts() -> PutAsk {
    PutAsk { place: world_place(), bindings: vec![binding()], placement: Placement::BearerHeader, paid: false, by: PutBy::Owner(id("owner")), now: Moment(10) }
}

fn use_ask() -> UseAsk {
    UseAsk { granted: Some(binding()), request: OutsideRequest { host: binding().destination.host.clone(), method: "GET".into(), path: "/messages".into() }, hold: None }
}

/// A placed value that ends as a handle's mark begins, and a kept value of one byte (`C3`).
const ENDS_AS_THE_MARK_BEGINS: &str = "xa[secre";

fn placed_beside_a_kept_byte(ks: &mut Keystore, byte: u8) -> (CustodyRecord, PlacedRequest) {
    put(ks, SecretValue::new(vec![byte]), owner_puts()).unwrap();
    let record = keep(ks, ENDS_AS_THE_MARK_BEGINS, false);
    let placed = place(ks, &record, admit_use(&record, use_ask(), &RequestTable::default()).unwrap()).unwrap();
    (record, placed)
}

/// HIGH (`broker.rs:493`): the last mask wrote a placed value back after the strip had checked the answer (the
/// handle written for the kept byte completes the value before it). The answer is judged on its final bytes: it
/// is withheld whole, with a word of its own, and no door hands on a byte of it.
#[test]
fn an_answer_whose_last_mask_would_complete_a_placed_value_is_withheld_whole() {
    let mut ks = Keystore::in_memory();
    let (_, placed) = placed_beside_a_kept_byte(&mut ks, 0xc3);
    // No text (the mask may cut at any byte), and valid text (the kept byte stands inside a character).
    for answer in [&b"xa\xc3"[..], "xa\u{e9}".as_bytes(), b"{\"echo\":\"xa\xc3\"}"] {
        let out = release(&ks, Some(&placed), answer);
        assert!(!contains(&out, ENDS_AS_THE_MARK_BEGINS.as_bytes()) && !contains(&out, b"\xc3"), "{}", String::from_utf8_lossy(&out));
        assert_eq!(out, crate::broker::WITHHELD, "nothing of the answer is handed on");
        let refused = crate::broker::release_all(&ks, Some(&placed), &[], answer).unwrap_err();
        assert_eq!(refused.word, words::ANSWER_WITHHELD);
        assert!(!refused.why.contains("xa") && !refused.why.contains('\u{e9}'), "{}", refused.why);
    }
    // The reader's own fixture holds the fixed text of a handle's mark: it is refused where it would be kept, and
    // is not one a placement takes.
    assert_eq!(put(&mut ks, SecretValue::from_text("a[secret:"), owner_puts()).map(|_| ()).unwrap_err().word, words::VALUE_HOLDS_A_MARK);
    assert!(!crate::broker::watchable(b"a[secret:") && crate::broker::watchable(ENDS_AS_THE_MARK_BEGINS.as_bytes()));
    // One release is handed every value at once: a value cached beside the placed one is judged in the same end.
    let cached: &[u8] = b"stand-in-cached-0005";
    let said = [&b"said "[..], cached].concat();
    assert_eq!(crate::broker::release_all(&ks, None, &[cached], &said).unwrap(), b"said [redacted]");
    // A second value that the mark of the first would complete: one end for both, and what leaves holds neither.
    let out = crate::broker::release_all(&ks, None, &[cached, b"d [redac"], &said).unwrap();
    assert!(!contains(&out, cached) && !contains(&out, b"d [redac"), "{}", String::from_utf8_lossy(&out));
}

/// MED (`gmail.rs:253`, the wire of a pack): a kept value that is the second byte of a two-byte character, and an
/// answer of valid text with that character. The mask never cuts a character of valid text, so the answer is not
/// broken; its final bytes still hold the kept byte, so it is WITHHELD WHOLE (the promise is on the bytes that
/// leave, and a byte inside a character is a byte that leaves).
#[test]
fn an_answer_of_valid_text_is_never_broken_by_a_kept_value_inside_one_of_its_characters() {
    let mut ks = Keystore::in_memory();
    put(&mut ks, SecretValue::new(vec![0xa9]), owner_puts()).unwrap();
    let answer = "{\"name\":\"caf\u{e9}\"}".as_bytes();
    let out = release(&ks, None, answer);
    assert!(std::str::from_utf8(&out).is_ok() && !contains(&out, b"\xa9"), "{}", String::from_utf8_lossy(&out));
    assert_eq!(out, crate::broker::WITHHELD);
    assert_eq!(ks.mask_known_bytes(answer), crate::broker::WITHHELD);
    // An answer of valid text without the byte is handed on unchanged.
    assert_eq!(release(&ks, None, b"{\"name\":\"cafe \xe2\x82\xac\"}"), b"{\"name\":\"cafe \xe2\x82\xac\"}");
}

/// MED (`broker.rs:592`): a value that holds the text of a mark (the mark of a stripped value, the fixed start of
/// a handle's mark) is refused where it would be kept, with a word of its own, and nothing is kept.
#[test]
fn a_value_that_holds_the_text_of_a_mark_is_refused_where_it_would_be_kept() {
    let mut ks = Keystore::in_memory();
    for value in ["[redacted]", "[secret:", "stand-in [redacted] value", "stand-in [secret:0006"] {
        let refused = put(&mut ks, SecretValue::from_text(value), owner_puts()).map(|_| ()).unwrap_err();
        assert_eq!(refused.word, words::VALUE_HOLDS_A_MARK, "{value}");
        assert!(ks.pending_deposits().is_empty() && ks.is_saved(), "{value}: nothing was kept");
    }
    assert!(put(&mut ks, SecretValue::from_text("stand-in [secret value 0007"), owner_puts()).is_ok());
    // A value kept before this rule that IS the mark: the strip's last resort was the mark alone, which is the
    // value. The end judges that too, and nothing is handed on.
    assert_eq!(strip_values(b"said [redacted] twice", &[b"[redacted]"]), crate::broker::WITHHELD);
}

/// The stream's door ends in the same check, on what leaves with the tail of what left before: a mark that would
/// complete the placed value (one that ends as the mark begins, said after its own start) is never given, in one
/// part or across an edge; that part and the rest of the stream are withheld, and the stream's end says so.
#[test]
fn a_stream_withholds_its_rest_where_a_mark_would_complete_the_placed_value() {
    let mut ks = Keystore::in_memory();
    let value = "stand-in[r";
    let record = keep(&mut ks, value, false);
    let placed = place(&ks, &record, admit_use(&record, use_ask(), &RequestTable::default()).unwrap()).unwrap();
    let answer = format!("first stand-in{value} last");
    for size in [1, 4, 9, 14, 100] {
        let mut strip = StreamStrip::of(&placed);
        let mut out = Vec::new();
        for part in answer.as_bytes().chunks(size) {
            out.extend(strip.feed(part));
        }
        assert_eq!(strip.end().unwrap_err().word, words::ANSWER_WITHHELD, "parts of {size}");
        assert!(!contains(&out, value.as_bytes()) && answer.as_bytes().starts_with(&out), "parts of {size}: {}", String::from_utf8_lossy(&out));
    }
    // With more of the stream behind the mark, the part that would give it says so as it passes, and no later
    // part is given.
    let mut strip = StreamStrip::of(&placed);
    let long = format!("{answer}{}", " and a long tail of the stream".repeat(3));
    assert!(strip.feed(long.as_bytes()).is_empty() && strip.withheld() && strip.feed(b" more of it").is_empty());
    assert!(strip.finish().is_empty());
    // A stream that says the value where no mark completes it goes on with the mark, as before.
    let mut strip = StreamStrip::of(&placed);
    let out = [strip.feed(format!("first {value} last").as_bytes()), strip.end().unwrap()].concat();
    assert_eq!(out, b"first [redacted] last");
}

/// A port that refuses with a sentence of its own.
struct Refuses(&'static str);

impl OutsideSend for Refuses {
    fn send(&mut self, _: &PlacedRequest) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(words::WRONG_DESTINATION, self.0))
    }
}

/// MED (`broker.rs:528`): the sentence of a port's refusal goes through the same end as an answer. One that would
/// carry a value is not said: the caller gets the port's word and a sentence of Secret's, with no copy of the
/// port's sentence in it, lossy or whole.
#[test]
fn a_refusal_sentence_that_would_carry_a_value_is_not_said() {
    let mut ks = Keystore::in_memory();
    let (record, _) = placed_beside_a_kept_byte(&mut ks, 0xc3);
    let admitted = || admit_use(&record, use_ask(), &RequestTable::default()).unwrap();
    let refused = use_through(&ks, &record, admitted(), &mut Refuses("the far side said xa\u{e9} and went away")).unwrap_err();
    assert!(!refused.why.contains(ENDS_AS_THE_MARK_BEGINS) && !refused.why.contains("far side") && !refused.why.contains('\u{fffd}'), "{}", refused.why);
    assert_eq!(refused.word, words::WRONG_DESTINATION, "the port's word stays");
    // A sentence that holds no value is said as the port said it.
    assert_eq!(use_through(&ks, &record, admitted(), &mut Refuses("no route to the far side")).unwrap_err().why, "no route to the far side");
}

/// MED (`codec.rs:93`): a public key and a receiving key that arrive in pieces (a list of numbers, hex text) are
/// read no further than the length their type has: what stands after it is never asked for.
#[test]
fn a_key_that_arrives_in_pieces_is_read_no_further_than_its_own_length() {
    use serde::Deserialize;
    use serde::de::value::{Error, SeqDeserializer};
    let mut ks = Keystore::in_memory();
    let handle = ks.generate();
    let public = ks.public(&handle).unwrap().to_stored().to_vec();
    let receiving = ks.receiving_key().unwrap().as_bytes().to_vec();
    let asked = std::cell::Cell::new(0usize);
    let pieces = |bytes: &[u8]| SeqDeserializer::<_, Error>::new(bytes.to_vec().into_iter().inspect(|_| asked.set(asked.get() + 1)));
    assert_eq!(PublicKey::deserialize(pieces(&public)).unwrap().to_stored().to_vec(), public);
    assert_eq!(ReceivingKey::deserialize(pieces(&receiving)).unwrap().as_bytes(), &receiving[..]);
    asked.set(0);
    assert!(PublicKey::deserialize(pieces(&[public.clone(), vec![7; 4000]].concat())).is_err());
    assert!(asked.get() <= public.len() + 1, "{} bytes were asked for", asked.get());
    asked.set(0);
    assert!(ReceivingKey::deserialize(pieces(&[receiving.clone(), vec![7; 4000]].concat())).is_err());
    assert!(asked.get() <= receiving.len() + 1, "{} bytes were asked for", asked.get());
}

/// MED (`envelope.rs:177`): a stored envelope that arrives in pieces and whose first frame says a length no
/// envelope of the leaf can have is refused at that length: no byte of the frame is asked for.
#[test]
fn a_frame_that_says_a_length_no_part_can_have_is_refused_before_it_is_read() {
    use serde::Deserialize;
    use serde::de::value::{Error, SeqDeserializer};
    let one = crate::envelope::seal_with(&[7; 32], T, b"thing", b"value").into_bytes();
    let (head, frame) = one.split_at(17);
    let asked = std::cell::Cell::new(0usize);
    for says in [u32::MAX, 0x7fff_ffff, 64 * 1024 * 1024] {
        let bad = [head, &says.to_le_bytes()[..], &frame[4..], &[0; 4000]].concat();
        asked.set(0);
        assert!(Envelope::deserialize(SeqDeserializer::<_, Error>::new(bad.iter().copied().inspect(|_| asked.set(asked.get() + 1)))).is_err());
        assert!(asked.get() <= head.len() + 4 + 1, "a frame said {says}: {} of {} bytes were asked for", asked.get(), bad.len());
    }
}
