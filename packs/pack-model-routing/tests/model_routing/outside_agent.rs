//! An offer marked as an outside agent (`OfferRow::outside_agent`): every walk passes it over, and only an attempt
//! that names it is served by it.

use super::fillers::*;
use pack_model_routing::forms::{CallKind, OfferRow, PaidBy, RowsChanged, AttemptAnswered, AttemptAsked, RungAsked, SlotAnswer};
use pack_model_routing::{verbs, words};
use proofs_host::refused;

fn mark(vault: &mut proofs_host::Vault, pack: &str) {
    let marked = OfferRow {
        name: offer_of(pack),
        model: format!("family/{pack}"),
        provider: pack.to_string(),
        wire_model: model_of(pack),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
        outside_agent: true,
        question_prefix: String::new(),
        document_prefix: String::new(),
        question_fields: Default::default(),
        document_fields: Default::default(),
    };
    let put: RowsChanged = vault.owner(verbs::OFFER_PUT, &marked, home());
    assert_eq!(put.put, 1);
}

// Guards against a waiting walk sending its words to a marked outside offer.
#[test]
fn a_rung_of_a_walk_is_handed_no_call_at_an_offer_marked_as_an_outside_agent() {
    let mut vault = vault_with(&[offered("filler-a", serves), offered("filler-b", serves)]);
    mark(&mut vault, "filler-b");
    let member = vault.let_in("member-a", Some(home()));
    let rung = RungAsked { offer: offer_of("filler-b"), kind: CallKind::Generate, call: chat(), ends_when_held: false, rung_of_walk: true };
    let refusal = refused(vault.call_as(&member.key, verbs::ATTEMPT_FREE, &rung, home()));
    assert_eq!(refusal.word, words::OFFER_OUTSIDE_AGENT, "a rung of a walk at the marked offer: {refusal}");
    assert_eq!(requests_at(&mut vault, "filler-b"), 0, "no request reached the marked offer's filler");
    // An attempt of a caller's own that names the marked offer is served by it.
    let asked = AttemptAsked { offer: offer_of("filler-b"), kind: CallKind::Generate, call: chat(), ends_when_held: false };
    let attempted: AttemptAnswered = vault.done_by(Some(member.key), verbs::ATTEMPT_FREE, &asked, home());
    assert!(matches!(attempted.answer, SlotAnswer::Served { .. }), "{attempted:?}");
    assert_eq!(requests_at(&mut vault, "filler-b"), 1);
}
