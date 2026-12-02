//! The doors of an offer's rest: one row for each place, a plan's spent window, a prepaid account's spent credit,
//! the Owner's clear, the stable recovery and the one probe. The scripts and helpers they use stand in `gate.rs`.

use super::*;

// An act stays where it was judged: an offer's rest is one row for each place that met it.
#[test]
fn an_offers_rest_is_one_row_for_each_place_and_a_clear_in_one_place_leaves_the_row_of_another() {
    let offers = [offered("filler-a", rate_limited), offered("filler-b", serves)];
    let mut vault = vault_with(&offers);
    catalogue_at(&mut vault, &offers, elsewhere());
    let _: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    let there: CallAnswered = vault.owner(verbs::GENERATE, &chat(), elsewhere());
    assert_eq!(there.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::RateLimited))], "the other world met the limit itself");
    assert_eq!(rows_in_form::<Cooldown>(&mut vault, &kinds::COOLDOWN).len(), 2, "one row for each place");
    let cleared: pack_model_routing::forms::RowsChanged = vault.owner(verbs::COOLDOWN_CLEAR, &pack_model_routing::forms::Named { name: offer_of("filler-a") }, home());
    assert_eq!((cleared.put, cleared.removed), (1, 0), "a clear is a put of a row in the cleared state: a put travels, a delete would come back from another machine");
    let rows: Vec<Cooldown> = rows_in_form(&mut vault, &kinds::COOLDOWN);
    assert_eq!(rows.iter().filter(|row| row.why == CooldownWhy::Cleared).count(), 1, "{rows:?}");
    assert_eq!(rows.len(), 3, "no row was deleted: both rests stand beside the clear, and the same rows give the same state");
    // There the offer still rests; here it is tried again.
    let mut again = chat();
    again.params.insert("temperature".to_string(), "0".to_string());
    let still: CallAnswered = vault.owner(verbs::GENERATE, &again, elsewhere());
    assert!(matches!(still.served.passed_over.as_slice(), [PassedOver { why: Unable::Cooling { .. }, .. }]), "{:?}", still.served.passed_over);
    let _: CallAnswered = vault.owner(verbs::GENERATE, &again, home());
    assert_eq!(requests_at(&mut vault, "filler-a"), 3, "home, elsewhere, and home again after the clear");
}

// The invariant kept from the dropped sign-in of a plan: a plan's spent window is a rest of that offer until its
// reset, and leads to no charge.
#[test]
fn a_plans_spent_window_is_a_rest_of_that_offer_until_its_reset_and_leads_to_no_charge() {
    let mut vault = vault_with(&[Offered { paid: PaidBy::Plan, ..offered("filler-a", window_spent) }, offered("filler-b", serves)]);
    let line = open_a_line(&mut vault);
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(answered.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::QuotaSpent))]);
    assert_eq!(answered.served.cost, None, "the offer that served is free");
    assert_eq!(held_and_spent(&mut vault, line), (0, 0), "nothing is held or counted on the line for an offer paid by a plan");
    let rests: Vec<Cooldown> = rows_in_form(&mut vault, &kinds::COOLDOWN);
    assert_eq!(rests.len(), 1);
    assert_eq!((rests[0].offer.clone(), rests[0].why), (offer_of("filler-a"), CooldownWhy::SpentWindow));
    // Five hours is past the longest rest of a rate limit's default, and inside the window's own reset: it still rests
    // one hour before its reset, and is tried again after it.
    assert!(vault.tick_after(4 * HOUR_MS).refused.is_empty());
    let mut again = chat();
    again.params.insert("temperature".to_string(), "0".to_string());
    let second: CallAnswered = vault.owner(verbs::GENERATE, &again, home());
    assert!(matches!(second.served.passed_over.as_slice(), [PassedOver { why: Unable::Cooling { why: CooldownWhy::SpentWindow, .. }, .. }]), "{:?}", second.served.passed_over);
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "the plan's offer was not asked while its window is spent");
}

// The old account park: a prepaid provider's spent credit rests every offer of that provider until an Owner clears
// it, and one clear puts them all back.
#[test]
fn a_prepaid_providers_spent_credit_parks_every_offer_of_it_and_one_clear_puts_them_all_back() {
    use pack_model_routing::forms::{Named, Offer, RowsChanged};
    let mut vault = vault_with(&[Offered { prepaid: true, ..offered("filler-a", credit_spent) }, offered("filler-b", serves)]);
    // A second offer of the same provider, bound to no role.
    let second = Offer { name: "offer-filler-a-second".to_string(), model: "family/filler-a".to_string(), provider: "filler-a".to_string(), wire_model: model_of("filler-a"), kinds: vec![CallKind::Generate], paid: PaidBy::Free, outside_agent: false };
    let put: RowsChanged = vault.owner(verbs::OFFER_PUT, &second, home());
    assert_eq!(put.put, 1);
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(answered.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::QuotaSpent))]);
    let mut rests: Vec<Cooldown> = rows_in_form(&mut vault, &kinds::COOLDOWN);
    rests.sort_by(|a, b| a.offer.cmp(&b.offer));
    let parked: Vec<(String, CooldownWhy)> = rests.iter().map(|rest| (rest.offer.clone(), rest.why)).collect();
    assert_eq!(parked, vec![(offer_of("filler-a"), CooldownWhy::SpentCredit), ("offer-filler-a-second".to_string(), CooldownWhy::SpentCredit)], "every offer of the prepaid provider rests");
    // A day later it still rests: spent credit waits for an Owner, not for a reset.
    assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
    let mut again = chat();
    again.params.insert("temperature".to_string(), "0".to_string());
    let later: CallAnswered = vault.owner(verbs::GENERATE, &again, home());
    assert!(matches!(later.served.passed_over.as_slice(), [PassedOver { why: Unable::Cooling { why: CooldownWhy::SpentCredit, .. }, .. }]), "{:?}", later.served.passed_over);
    let cleared: RowsChanged = vault.owner(verbs::COOLDOWN_CLEAR, &Named { name: offer_of("filler-a") }, home());
    assert_eq!((cleared.put, cleared.removed), (2, 0), "one clear puts every offer of the account back");
    let shown: OffersShown = vault.owner(verbs::OFFERS, &OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate }, home());
    assert_eq!((shown.able.len(), shown.unable.len()), (2, 0), "no offer rests after the clear: {shown:?}");
    let again_cleared = refused(vault.owner_answer(verbs::COOLDOWN_CLEAR, &Named { name: offer_of("filler-a") }, home()));
    assert_eq!(again_cleared.word, words::NO_SUCH_ROW, "nothing rests here any more: {again_cleared}");
    assert_eq!(requests_at(&mut vault, "filler-a"), 1, "the parked offer was not asked while it rested");
}

// A stable recovery is a PUT that ends the health rests that counted toward it, at the place, above it and inside
// it: no row is deleted, a reopen and a second machine read the same state, and a later failure starts from the
// first strike again (a rest row that had survived the recovery would have counted a second one).
#[test]
fn a_stable_recovery_is_a_put_that_ends_the_rests_above_and_inside_its_place_and_after_a_reopen_and_an_exchange_a_second_machine_reads_the_same_state_and_a_later_failure_is_a_first_strike() {
    let mut vault = vault_with(&[offered("filler-a", down_at_first_and_again_after_two_hundred_seconds), offered("filler-b", serves)]);
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    let asking = |temperature: &str| {
        let mut call = chat();
        call.params.insert("temperature".to_string(), temperature.to_string());
        call
    };
    let first: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(first.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::ServerError))]);
    assert!(vault.tick_after(10_000).refused.is_empty());
    // Three answers over thirty seconds, counted at a place inside the world, at the world, and inside it again.
    let _: CallAnswered = vault.owner(verbs::GENERATE, &asking("1"), a_facet_of_home());
    let _: CallAnswered = vault.owner(verbs::GENERATE, &asking("2"), home());
    assert!(vault.tick_after(31_000).refused.is_empty());
    let third: CallAnswered = vault.owner(verbs::GENERATE, &asking("3"), a_facet_of_home());
    assert_eq!(third.served.offer, offer_of("filler-a"));
    // After a close and a reopen: the world's rest row and the inner place's stand beside ONE recovery; none was deleted.
    let whys = |rows: &[Cooldown]| {
        let mut whys: Vec<CooldownWhy> = rows.iter().map(|row| row.why).collect();
        whys.sort();
        whys
    };
    let rows: Vec<Cooldown> = rows_in_form(&mut vault, &kinds::COOLDOWN);
    assert_eq!(whys(&rows), vec![CooldownWhy::Unhealthy, CooldownWhy::Unhealthy, CooldownWhy::Recovered], "{rows:?}");
    // A second machine holds the same rows after an exchange.
    vault.exchange_with(&mut second);
    vault.exchange_with(&mut second);
    let there: Vec<Cooldown> = rows_in_form(&mut second, &kinds::COOLDOWN);
    assert_eq!(whys(&there), whys(&rows), "the recovery travelled as a row: {there:?}");
    // The provider fails again: the rest it starts is a FIRST strike, at the world, whose own old row counted no more.
    assert!(vault.tick_after(200_000).refused.is_empty());
    let again: CallAnswered = vault.owner(verbs::GENERATE, &asking("4"), home());
    assert_eq!(again.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::ServerError))]);
    let rows: Vec<Cooldown> = rows_in_form(&mut vault, &kinds::COOLDOWN);
    let newest = rows.iter().filter(|row| row.why == CooldownWhy::Unhealthy).max_by_key(|row| row.until).expect("the new rest");
    assert_eq!((newest.strikes, newest.answers), (1, 0), "the recovery ended the earlier rests: {rows:?}");
}

// After a health rest the next attempt is the offer's one probe, inside its own act (old `models/cooldown/
// offer_core.rs`, `try_probe`): no verb marks a probe as out, so no member reserves a recovering offer without a
// request. A mark that stands while a probe's request is out across acts has no writer today (need G213).
#[test]
fn after_a_health_rest_the_next_attempt_is_the_offers_one_probe_inside_its_own_act_and_no_verb_a_member_can_call_reserves_the_recovering_offer() {
    use pack_model_routing::forms::Named;
    let mut vault = vault_with(&[offered("filler-a", fails_once_then_serves), offered("filler-b", serves)]);
    let member = vault.let_in("member-a", Some(home()));
    let first: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(first.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::ServerError))]);
    assert!(vault.tick_after(10_000).refused.is_empty());
    // The verb that marked a probe as out is gone: a member's call of it is refused and writes no mark.
    let refusal = refused(vault.call_as(&member.key, Name::new("model.probe.out"), &Named { name: offer_of("filler-a") }, home()));
    let rests: Vec<Cooldown> = rows_in_form(&mut vault, &kinds::COOLDOWN);
    assert_eq!(rests.iter().map(|rest| rest.probe_since).collect::<Vec<_>>(), vec![None], "no mark was written ({refusal})");
    // The member's next call is tried at the recovering offer: its attempt is the probe, and its answer is counted.
    let mut again = chat();
    again.params.insert("temperature".to_string(), "0".to_string());
    let second: CallAnswered = vault.done_by(Some(member.key), verbs::GENERATE, &again, home());
    assert_eq!((second.served.offer.clone(), second.served.passed_over.len()), (offer_of("filler-a"), 0));
    assert_eq!(requests_at(&mut vault, "filler-a"), 2);
    let rests: Vec<Cooldown> = rows_in_form(&mut vault, &kinds::COOLDOWN);
    assert_eq!(rests.iter().map(|rest| (rest.answers, rest.probe_since)).collect::<Vec<_>>(), vec![(1, None)], "the probe's answer is counted: {rests:?}");
}

// One state an offer, whatever place's row carries its rest (old `models/cooldown/offer_core.rs`): a rest written at
// a world binds a place inside it that has no row of its own, that place's attempt after the rest is the probe
// and is counted, and the world's next attempt goes on from the row that counted most.
#[test]
fn a_rest_written_at_a_world_binds_a_place_inside_it_that_has_no_row_of_its_own_and_the_recovery_is_counted_on_from_the_row_that_counted_most() {
    let mut vault = vault_with(&[offered("filler-a", down_for_the_first_ten_seconds), offered("filler-b", serves)]);
    let first: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(first.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::ServerError))]);
    let asking = |temperature: &str| {
        let mut call = chat();
        call.params.insert("temperature".to_string(), temperature.to_string());
        call
    };
    // While the world's rest runs, the place inside it passes the offer over as well.
    let inside: CallAnswered = vault.owner(verbs::GENERATE, &asking("0"), a_facet_of_home());
    assert!(matches!(inside.served.passed_over.as_slice(), [PassedOver { why: Unable::Cooling { why: CooldownWhy::Unhealthy, .. }, .. }]), "{:?}", inside.served.passed_over);
    assert!(vault.tick_after(10_000).refused.is_empty());
    // Past the rest the inner place's attempt is the probe: its answer is counted from the world's row on, in a row
    // of the inner place's own. The world's next attempt goes on from that row.
    let probe: CallAnswered = vault.owner(verbs::GENERATE, &asking("1"), a_facet_of_home());
    let next: CallAnswered = vault.owner(verbs::GENERATE, &asking("2"), home());
    assert_eq!((probe.served.offer, next.served.offer), (offer_of("filler-a"), offer_of("filler-a")));
    let mut answers: Vec<u32> = rows_in_form::<Cooldown>(&mut vault, &kinds::COOLDOWN).iter().map(|rest| rest.answers).collect();
    answers.sort_unstable();
    assert_eq!(answers, vec![1, 2], "the inner place's row counted the first answer, the world's the second");
}

// The Owner's clear is a put at the place it is called at, and it ends the rests written inside that place: no row
// of another place is touched (an act stays where it was judged), and none is deleted.
#[test]
fn an_owners_clear_at_a_world_ends_a_rest_written_at_a_place_inside_it_with_one_put_and_deletes_no_row() {
    use pack_model_routing::forms::{Named, RowsChanged};
    let mut vault = vault_with(&[offered("filler-a", rate_limited), offered("filler-b", serves)]);
    let inside: CallAnswered = vault.owner(verbs::GENERATE, &chat(), a_facet_of_home());
    assert_eq!(inside.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::RateLimited))], "the rest is written at the inner place");
    let asked = OffersAsked { bind: Bind::Role("chat".to_string()), kind: CallKind::Generate };
    let resting: OffersShown = vault.owner(verbs::OFFERS, &asked, a_facet_of_home());
    assert_eq!((resting.able.len(), resting.unable.len()), (1, 1), "{resting:?}");
    let cleared: RowsChanged = vault.owner(verbs::COOLDOWN_CLEAR, &Named { name: offer_of("filler-a") }, home());
    assert_eq!((cleared.put, cleared.removed), (1, 0));
    let back: OffersShown = vault.owner(verbs::OFFERS, &asked, a_facet_of_home());
    assert_eq!((back.able.len(), back.unable.len()), (2, 0), "the inner place's rest counts no more: {back:?}");
    let rows: Vec<Cooldown> = rows_in_form(&mut vault, &kinds::COOLDOWN);
    assert_eq!(rows.iter().map(|row| row.why).collect::<std::collections::BTreeSet<_>>(), [CooldownWhy::RateWindow, CooldownWhy::Cleared].into(), "the rest stands beside the clear: {rows:?}");
}

// A sibling offer that a failure of this very call parked is named with its real rest: spent credit, until an Owner
// clears it, not "a rate limit until now" (the walk's own view does not show the rows its attempts wrote).
#[test]
fn a_sibling_offer_parked_by_a_spent_prepaid_account_in_this_very_call_is_passed_over_as_resting_for_spent_credit() {
    use pack_model_routing::forms::{Offer, RowsChanged};
    let mut vault = vault_with(&[Offered { prepaid: true, ..offered("filler-a", credit_spent) }, offered("filler-b", serves)]);
    let second = Offer { name: "offer-filler-a-second".to_string(), model: "family/filler-a".to_string(), provider: "filler-a".to_string(), wire_model: model_of("filler-a"), kinds: vec![CallKind::Generate], paid: PaidBy::Free, outside_agent: false };
    let put: RowsChanged = vault.owner(verbs::OFFER_PUT, &second, home());
    assert_eq!(put.put, 1);
    let roles = Value::Map([("chat".to_string(), Value::List(vec![Value::Text(offer_of("filler-a")), Value::Text(second.name.clone()), Value::Text(offer_of("filler-b"))]))].into());
    proofs_host::done(vault.set(None, keys::ROLES, roles), &Name::new("setting.set"));
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    let parked = PassedOver { offer: second.name.clone(), why: Unable::Cooling { until: core_pack_api::rows::scope::Moment(u64::MAX), why: CooldownWhy::SpentCredit } };
    assert_eq!(answered.served.passed_over, vec![passed("filler-a", Unable::Failed(FailureClass::QuotaSpent)), parked]);
    assert_eq!((answered.served.offer, requests_at(&mut vault, "filler-a")), (offer_of("filler-b"), 1), "the sibling was not asked");
}
