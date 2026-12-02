//! An offer marked as an outside agent (`OfferRow::outside_agent`): every walk passes it over, and only an attempt
//! that names it is served by it.

use super::fillers::*;
use pack_model_routing::forms::{AttemptAnswered, AttemptAsked, Bind, CallAnswered, CallKind, OfferRow, OffersAsked, OffersShown, PaidBy, PassedOver, RowsChanged, SlotAnswer, Unable};
use pack_model_routing::{kinds, verbs, words};
use proofs_host::refused;

fn mark(vault: &mut proofs_host::Vault, pack: &str) {
    let marked = OfferRow { name: offer_of(pack), model: format!("family/{pack}"), provider: pack.to_string(), wire_model: model_of(pack), kinds: vec![CallKind::Generate], paid: PaidBy::Free, outside_agent: true };
    let put: RowsChanged = vault.owner(verbs::OFFER_PUT, &marked, home());
    assert_eq!(put.put, 1);
}

#[test]
fn an_offer_marked_as_an_outside_agent_and_bound_under_chat_is_passed_over_by_a_walk_of_chat_with_no_request_at_its_filler_and_model_offers_lists_it_with_the_mark_and_an_attempt_that_names_it_is_served_and_an_unmarked_offer_walks_as_before() {
    let mut vault = vault_with(&[offered("filler-a", serves), offered("filler-b", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    // Not marked (the fixture's put leaves the field out of its bytes, as a caller's copy from before the field does):
    // the first bound offer serves, as before.
    let before: CallAnswered = vault.done_by(Some(member.key), verbs::GENERATE, &chat(), home());
    assert_eq!((before.served.offer.clone(), before.served.passed_over.len()), (offer_of("filler-a"), 0));
    mark(&mut vault, "filler-a");
    let marks: Vec<(String, bool)> = rows_in_form::<OfferRow>(&mut vault, &kinds::OFFER).into_iter().map(|row| (row.name, row.outside_agent)).collect();
    assert_eq!(marks, vec![(offer_of("filler-a"), true), (offer_of("filler-b"), false)], "the stored rows: one marked, one written with no field and read as not marked");
    let passed_over = vec![PassedOver { offer: offer_of("filler-a"), why: Unable::OutsideAgent }];
    // The read and every walk: the marked offer is listed with the mark and handed no call.
    let shown: OffersShown = vault.done_by(Some(member.key), verbs::OFFERS, &OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate }, home());
    assert_eq!((shown.able.iter().map(|able| able.offer.clone()).collect::<Vec<_>>(), shown.unable), (vec![offer_of("filler-b")], passed_over.clone()));
    let walked: CallAnswered = vault.done_by(Some(member.key), verbs::GENERATE, &chat(), home());
    assert_eq!((walked.served.offer.clone(), walked.served.passed_over.clone()), (offer_of("filler-b"), passed_over));
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (1, 1), "the walk after the mark handed the marked offer's filler nothing");
    // An attempt that names it is served by it.
    let asked = AttemptAsked { offer: offer_of("filler-a"), kind: CallKind::Generate, call: chat(), ends_when_held: false, rung_of_walk: false };
    let attempted: AttemptAnswered = vault.done_by(Some(member.key), verbs::ATTEMPT_FREE, &asked, home());
    assert!(matches!(attempted.answer, SlotAnswer::Served { .. }), "{attempted:?}");
    assert_eq!((requests_at(&mut vault, "filler-a"), requests_at(&mut vault, "filler-b")), (2, 1));
}

#[test]
fn a_role_whose_one_offer_is_marked_as_an_outside_agent_serves_no_walk_and_the_call_ends_with_model_no_offer_and_no_request() {
    let mut vault = vault_with(&[offered("filler-a", serves)]);
    mark(&mut vault, "filler-a");
    let member = vault.let_in("member-a", Some(home()));
    let refusal = refused(vault.call_as(&member.key, verbs::GENERATE, &chat(), home()));
    assert_eq!(refusal.word, words::NO_OFFER, "{refusal}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 0);
}

// The PUBLISHED form of the answer (`OffersShown`, whose `Unable` has eleven variants since the mark): a list with
// one able offer and one marked offer names the able one, and the marked one under the eleventh variant, which is
// byte 10 of the form. A caller's copy of the form with ten variants cannot read that byte: it takes the variant.
#[test]
fn a_list_with_one_able_offer_and_one_marked_offer_names_the_able_one_and_the_marked_one_under_the_eleventh_variant_of_the_published_form() {
    let mut vault = vault_with(&[offered("filler-a", serves), offered("filler-b", serves)]);
    mark(&mut vault, "filler-a");
    let member = vault.let_in("member-a", Some(home()));
    let shown: OffersShown = vault.done_by(Some(member.key), verbs::OFFERS, &OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate }, home());
    assert_eq!(shown.able.iter().map(|able| able.offer.as_str()).collect::<Vec<_>>(), vec![offer_of("filler-b")], "the able offer is named: {shown:?}");
    assert_eq!(shown.unable, vec![PassedOver { offer: offer_of("filler-a"), why: Unable::OutsideAgent }]);
    assert_eq!(postcard::to_allocvec(&Unable::OutsideAgent).expect("plain data"), vec![10], "the eleventh variant of the published form");
}
