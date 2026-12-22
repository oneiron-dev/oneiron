//! The third mend of Secret (the reading of the second mend): the lines on what goes back from outside and on a
//! deposit's rollback, each with the test that shows it.

use super::*;

fn owner_puts(placement: Placement) -> PutAsk {
    PutAsk { place: world_place(), bindings: vec![binding()], placement, paid: false, by: PutBy::Owner(id("owner")), now: Moment(10) }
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
