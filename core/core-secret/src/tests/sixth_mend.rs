//! The sixth mend of Secret (the reading of the fifth mend): every decoding step's bytes are judged, and a stream
//! lets no byte of a form leave that it may not cut. Each line of the reading with its test.

use super::*;
use crate::broker::{PlacedRequest, StreamStrip, release_all, strip_values};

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
