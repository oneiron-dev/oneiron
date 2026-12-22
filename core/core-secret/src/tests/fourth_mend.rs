//! The fourth mend of Secret (the reading of the third mend): the release of an answer is judged ONCE, on the
//! bytes that would leave, and fails closed; a mark never breaks text. Each line with the test that shows it.

use super::*;
use crate::broker::{OutsideSend, PlacedRequest, place, use_through};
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
