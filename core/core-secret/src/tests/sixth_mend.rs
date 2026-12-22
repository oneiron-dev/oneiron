//! The sixth mend of Secret (the reading of the fifth mend): every decoding step's bytes are judged, and a stream
//! lets no byte of a form leave that it may not cut. Each line of the reading with its test.

use super::*;
use crate::broker::{PlacedRequest, StreamStrip};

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
