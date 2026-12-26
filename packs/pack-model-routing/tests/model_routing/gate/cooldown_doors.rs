//! The doors of an offer's rest: one row for each place, a plan's spent window, a prepaid account's spent credit,
//! the Owner's clear, the stable recovery and the one probe. The scripts and helpers they use stand in `gate.rs`.

use super::*;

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

fn limited_for_forty_days(_: u64, at: core_pack_api::rows::scope::Moment) -> SlotAnswer {
    let failure = pack_model_routing::forms::Failure::of(FailureClass::RateLimited);
    SlotAnswer::Failed(pack_model_routing::forms::Failure {
        resets_at: vec![at.0 / 1000 + 40 * 86_400],
        ..failure
    })
}

// The longest rest is the number the Owner set and no other: a rate limit that names a reset 40 days on rests its
// offer that long once he allows 60.
#[test]
fn a_rate_limit_rests_its_offer_until_its_reset_as_far_as_the_owner_set_the_longest_rest() {
    const DAY_MS: u64 = 24 * HOUR_MS;
    let mut vault = vault_with(&[
        offered("filler-a", limited_for_forty_days),
        offered("filler-b", serves),
    ]);
    vault.put_setting(keys::COOLDOWN_LONGEST_SECS, Value::Int(60 * 86_400));
    let asked_at = vault.now();
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(
        answered.served.passed_over,
        vec![passed(
            "filler-a",
            Unable::Failed(FailureClass::RateLimited)
        )]
    );
    let rests: Vec<Cooldown> = rows_in_form(&mut vault, &kinds::COOLDOWN);
    let [rest] = rests.as_slice() else {
        panic!("one offer rests: {rests:?}")
    };
    assert_eq!(
        (rest.offer.clone(), rest.why),
        (offer_of("filler-a"), CooldownWhy::RateWindow)
    );
    assert!(
        rest.until.0 > asked_at + 39 * DAY_MS,
        "it rests until the reset its provider named: {rest:?}"
    );
}

// The old account park: a prepaid provider's spent credit rests every offer of that provider until an Owner clears
// it, and one clear puts them all back.
#[test]
fn a_prepaid_providers_spent_credit_parks_every_offer_of_it_and_one_clear_puts_them_all_back() {
    use pack_model_routing::forms::{Named, Offer, RowsChanged};
    let mut vault = vault_with(&[Offered { prepaid: true, ..offered("filler-a", credit_spent) }, offered("filler-b", serves)]);
    // A second offer of the same provider, bound to no role.
    let second = Offer { name: "offer-filler-a-second".to_string(), model: "family/filler-a".to_string(), provider: "filler-a".to_string(), wire_model: model_of("filler-a"), kinds: vec![CallKind::Generate], paid: PaidBy::Free };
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

// Clearing a spent-credit rest for a removed offer clears only that named offer, never other
// removed offers whose provider also resolves to None.
#[test]
fn clearing_rest_of_removed_offer_does_not_clear_other_removed_offers() {
    use pack_model_routing::forms::{Named, Offer, RowsChanged};
    let mut vault = vault_with(&[
        Offered {
            prepaid: true,
            ..offered("filler-a", credit_spent)
        },
        Offered {
            prepaid: true,
            ..offered("filler-b", credit_spent)
        },
        offered("filler-c", serves),
    ]);
    let kept = Offer {
        name: "offer-filler-a-kept".to_string(),
        model: "family/filler-a".to_string(),
        provider: "filler-a".to_string(),
        wire_model: model_of("filler-a"),
        kinds: vec![CallKind::Generate],
        paid: PaidBy::Free,
    };
    let put: RowsChanged = vault.owner(verbs::OFFER_PUT, &kept, home());
    assert_eq!(put.put, 1);
    let answered: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
    assert_eq!(
        answered.served.passed_over,
        vec![
            passed("filler-a", Unable::Failed(FailureClass::QuotaSpent)),
            passed("filler-b", Unable::Failed(FailureClass::QuotaSpent)),
        ]
    );
    let removed_a: RowsChanged = vault.owner(
        verbs::OFFER_REMOVE,
        &Named {
            name: offer_of("filler-a"),
        },
        home(),
    );
    let removed_b: RowsChanged = vault.owner(
        verbs::OFFER_REMOVE,
        &Named {
            name: offer_of("filler-b"),
        },
        home(),
    );
    assert_eq!((removed_a.removed, removed_b.removed), (1, 1));
    let cleared_a: RowsChanged = vault.owner(
        verbs::COOLDOWN_CLEAR,
        &Named {
            name: offer_of("filler-a"),
        },
        home(),
    );
    assert_eq!(
        (cleared_a.put, cleared_a.removed),
        (1, 0),
        "clearing a removed offer's credit rest must not clear unrelated removed offers"
    );
    let again_a = refused(vault.owner_answer(
        verbs::COOLDOWN_CLEAR,
        &Named {
            name: offer_of("filler-a"),
        },
        home(),
    ));
    assert_eq!(
        again_a.word,
        words::NO_SUCH_ROW,
        "the named removed offer was cleared: {again_a}"
    );
    let cleared_kept: RowsChanged = vault.owner(
        verbs::COOLDOWN_CLEAR,
        &Named {
            name: "offer-filler-a-kept".to_string(),
        },
        home(),
    );
    assert_eq!((cleared_kept.put, cleared_kept.removed), (1, 0));
    let cleared_b: RowsChanged = vault.owner(
        verbs::COOLDOWN_CLEAR,
        &Named {
            name: offer_of("filler-b"),
        },
        home(),
    );
    assert_eq!(
        (cleared_b.put, cleared_b.removed),
        (1, 0),
        "the other removed offer's credit rest must remain until cleared directly"
    );
}
