//! An offer marked as an outside agent (`OfferRow::outside_agent`): every walk passes it over, and only an attempt
//! that names it is served by it.

use super::{fillers::*, model};
use pack_model_routing::forms::{AttemptAnswered, CallKind, OfferRow, RungAsked, SlotAnswer};
use pack_model_routing::{kinds, verbs, words};
use proofs_host::refused;

#[test]
fn a_rung_of_a_walk_is_handed_no_call_at_an_offer_marked_as_an_outside_agent() {
    let mut vault = vault_with(&[offered("filler-a", serves), offered("filler-b", serves)]);
    let mut offer = rows_in_form::<OfferRow>(&mut vault, &kinds::OFFER)
        .into_iter()
        .find(|o| o.name == offer_of("filler-b"))
        .unwrap();
    offer.outside_agent = true;
    model::put(&mut vault, home(), verbs::OFFER_PUT, &offer);
    let member = vault.let_in("member-a", Some(home()));
    let rung = RungAsked {
        offer: offer_of("filler-b"),
        kind: CallKind::Generate,
        call: chat(),
        ends_when_held: false,
        rung_of_walk: true,
    };
    let refusal = refused(vault.call_as(&member.key, verbs::ATTEMPT_FREE, &rung, home()));
    assert_eq!(refusal.word, words::OFFER_OUTSIDE_AGENT, "a rung of a walk at the marked offer: {refusal}");
    assert_eq!(requests_at(&mut vault, "filler-b"), 0, "no request reached the marked offer's filler");
    // An attempt of a caller's own that names the marked offer is served by it.
    let asked = attempt_at("filler-b");
    let attempted: AttemptAnswered = vault.done_by(Some(member.key), verbs::ATTEMPT_FREE, &asked, home());
    assert!(matches!(attempted.answer, SlotAnswer::Served { .. }), "{attempted:?}");
    assert_eq!(requests_at(&mut vault, "filler-b"), 1);
}
