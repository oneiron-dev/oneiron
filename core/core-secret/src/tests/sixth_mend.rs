//! An uncuttable spelling must stay withheld at every possible chunk boundary.

use super::*;
use crate::broker::{PlacedRequest, StreamStrip};

/// A placed request of a login that renews itself, whose kept value is `kept`: a stream reads it beside the placed value.
fn placed_over(kept: &[u8]) -> PlacedRequest {
    let mut ks = Keystore::in_memory();
    let placement = Placement::BearerRenewed { issuer: Destination { host: "issuer.example".into(), subdomains: false }, path: "/token".into() };
    let record = put(&mut ks, SecretValue::new(kept.to_vec()), PutAsk { placement, ..put_ask() }).unwrap().record;
    crate::broker::place_renewed(&ks, &record, admitted(&record), b"stand-in-placed-0015").unwrap()
}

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
