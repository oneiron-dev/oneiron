//! The third mend of Secret (the reading of the second mend): the lines on what goes back from outside and on a
//! deposit's rollback, each with the test that shows it.

use super::*;
use crate::broker::{place_renewed, release};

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

/// MED (`broker.rs:294`): the mark written for one value never completes another. A short-lived value that ends
/// as the mark begins, in an answer that says its first byte and then the kept value, is not written back by the
/// strip of the kept value: the three values are stripped in ONE pass, and what is left is checked against all.
#[test]
fn the_mark_of_a_stripped_kept_value_does_not_write_the_short_lived_value_back() {
    let mut ks = Keystore::in_memory();
    let (refresh, short_lived) = ("stand-in-refresh-0003", "a[redact");
    let placement = Placement::BearerRenewed { issuer: Destination { host: "issuer.example".into(), subdomains: false }, path: "/token".into() };
    let record = put(&mut ks, SecretValue::from_text(refresh), owner_puts(placement)).unwrap().record;
    let ask = UseAsk { granted: Some(binding()), request: OutsideRequest { host: binding().destination.host.clone(), method: "GET".into(), path: "/messages".into() }, hold: None };
    let placed = place_renewed(&ks, &record, admit_use(&record, ask, &RequestTable::default()).unwrap(), short_lived.as_bytes()).unwrap();
    for answer in [format!("a{refresh}"), format!("said a{refresh} and {short_lived}"), format!("{short_lived}{refresh}")] {
        for out in [placed.strip_answer(answer.as_bytes()), release(&ks, Some(&placed), answer.as_bytes())] {
            assert!(!contains(&out, short_lived.as_bytes()) && !contains(&out, refresh.as_bytes()), "{answer}: {}", String::from_utf8_lossy(&out));
        }
    }
}

/// MED (`codec.rs:108`): a stored envelope that arrives in pieces (a list of numbers, hex text) is judged frame by
/// frame as it is read, and refused at its first bad frame: what stands after that frame is never asked for, so
/// it is never materialized. A whole one reads as the binary form reads it.
#[test]
fn a_stored_envelope_that_arrives_in_pieces_is_refused_at_its_first_bad_frame() {
    use serde::Deserialize;
    use serde::de::value::{Error, SeqDeserializer, StrDeserializer};
    let one = crate::envelope::seal_with(&[7; 32], T, b"thing", b"value").into_bytes();
    let (head, frame) = one.split_at(17);
    let part = &frame[4..];
    // A frame one byte longer than the envelope of the leaf inside it, then a great many bytes more.
    let long_frame = [&(part.len() as u32 + 1).to_le_bytes()[..], part, &[0]].concat();
    let bad = [head, &long_frame, &frame.repeat(200)].concat();
    let whole = [head, frame, frame].concat();
    let asked = std::cell::Cell::new(0usize);
    let in_pieces = |bytes: &[u8]| {
        asked.set(0);
        Envelope::deserialize(SeqDeserializer::<_, Error>::new(bytes.iter().copied().inspect(|_| asked.set(asked.get() + 1))))
    };
    assert_eq!(in_pieces(&whole).unwrap().as_bytes(), &whole[..]);
    assert!(in_pieces(&bad).is_err());
    assert!(asked.get() <= head.len() + long_frame.len() + 1, "{} of {} bytes were asked for", asked.get(), bad.len());
    let cut = &whole[..whole.len() - 1];
    assert!(in_pieces(cut).is_err() && in_pieces(head).is_err() && in_pieces(&[]).is_err() && in_pieces(&[1; 40]).is_err());
    // The text form goes the same way, and gives the same verdicts.
    let as_text = |bytes: &[u8]| Envelope::deserialize(StrDeserializer::<Error>::new(&core_base::hex::encode(bytes)));
    assert_eq!(as_text(&whole).unwrap().as_bytes(), &whole[..]);
    assert!(as_text(&bad).is_err() && as_text(cut).is_err() && Envelope::deserialize(StrDeserializer::<Error>::new("02zz")).is_err());
    assert!(Envelope::deserialize(StrDeserializer::<Error>::new(&core_base::hex::encode(&whole).to_uppercase())).is_err(), "lowercase hex only, as before");
}

/// MED (`custody/deposit.rs:129`), with the LOW on the test before this one (`tests/second_mend.rs:40`): a deposit
/// that is rolled back takes away the key of the index of known values where it made that key. Each draw that
/// ends starts from an empty keystore on disk, and what a later save writes is compared whole, as the file's
/// plain contents: they are those of the keystore that never saw the deposit (no index key, no wrapping key, no
/// pending entry, no known value).
#[test]
fn a_deposit_that_is_rolled_back_takes_away_the_index_key_it_made() {
    let mut refused = 0;
    // The file's seal draws more than 24 bytes, so a step of 24 meets the save that fails.
    for gives in (0usize..4096).step_by(24) {
        let folder = tempfile::tempdir().unwrap();
        let mut ks = Keystore::open(folder.path()).unwrap();
        ks.save().unwrap();
        let empty = super::keystore_file::keystore_file_contents(folder.path());
        let mut left = gives;
        let mut ends = |bytes: &mut [u8]| {
            left = left.checked_sub(bytes.len()).ok_or(leaf_crypto::Error::Rng)?;
            Ok(bytes.fill(gives as u8 | 1))
        };
        if crate::custody::deposit_from(&mut ks, SecretValue::from_text("stand-in-value-0004"), None, &mut ends).is_ok() {
            assert!(refused > 96 / 24, "the draw ended at least once after the wrapping key and the index key were made");
            return;
        }
        refused += 1;
        assert!(ks.is_saved() && ks.fingerprint(b"stand-in-value-0004").is_none(), "the draw gave {gives} bytes: the index has no key again");
        ks.save().unwrap();
        assert_eq!(super::keystore_file::keystore_file_contents(folder.path()), empty, "the draw gave {gives} bytes");
    }
    panic!("no draw was long enough for a deposit");
}
