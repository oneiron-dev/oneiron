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
    // The five-hour reset is within the default cap of eight days (691_200 seconds).
    // Four hours later the offer still rests, one hour short of its reset.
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

#[test]
fn prepaid_credit_clears_live_siblings_but_only_the_named_removed_offer() {
    use crate::model;
    use pack_model_routing::forms::{Named, RowsChanged};
    let prepaid = |name| Offered { prepaid: true, ..offered(name, credit_spent) };
    let named = |pack| Named { name: offer_of(pack) };
    let a = named("filler-a");
    let b = named("filler-b");
    let sibling = Named { name: "offer-filler-a-second".into() };
    let spent = |pack| passed(pack, Unable::Failed(FailureClass::QuotaSpent));
    for remove in [false, true] {
        let mut inputs = vec![prepaid("filler-a")];
        if remove {
            inputs.extend([prepaid("filler-b"), offered("filler-c", serves)]);
        } else {
            inputs.push(offered("filler-b", serves));
        }
        let mut v = vault_with(&inputs);
        let same = model::model("family/filler-a", CallKind::Generate);
        let offer = model::offer(&sibling.name, "filler-a", &same, &model_of("filler-a"));
        model::put(&mut v, home(), verbs::OFFER_PUT, &offer);
        let answer: CallAnswered = v.owner(verbs::GENERATE, &chat(), home());
        let mut expected = vec![spent("filler-a")];
        let mut parked = vec![a.name.clone(), sibling.name.clone()];
        if remove {
            expected.push(spent("filler-b"));
            parked.push(b.name.clone());
        }
        assert_eq!(answer.served.passed_over, expected);
        let mut rests: Vec<Cooldown> = rows_in_form(&mut v, &kinds::COOLDOWN);
        rests.sort_by(|a, b| a.offer.cmp(&b.offer));
        assert!(rests.iter().all(|r| r.why == CooldownWhy::SpentCredit));
        assert_eq!(rests.into_iter().map(|r| r.offer).collect::<Vec<_>>(), parked);
        let clear = |v: &mut Vault, which: &Named, count| {
            let changed: RowsChanged = v.owner(verbs::COOLDOWN_CLEAR, which, home());
            assert_eq!((changed.put, changed.removed), (count, 0));
            let absent = refused(v.owner_answer(verbs::COOLDOWN_CLEAR, which, home()));
            assert_eq!(absent.word, words::NO_SUCH_ROW);
        };
        if remove {
            for which in [&a, &b] {
                let removed: RowsChanged = v.owner(verbs::OFFER_REMOVE, which, home());
                assert_eq!(removed.removed, 1);
            }
            for which in [&a, &sibling, &b] {
                clear(&mut v, which, 1);
            }
        } else {
            assert!(v.tick_after(24 * HOUR_MS).refused.is_empty());
            let mut again = chat();
            again.params.insert("temperature".into(), "0".into());
            let later: CallAnswered = v.owner(verbs::GENERATE, &again, home());
            assert!(matches!(
                later.served.passed_over.as_slice(),
                [PassedOver { why: Unable::Cooling { why: CooldownWhy::SpentCredit, .. }, .. }]
            ));
            clear(&mut v, &a, 2);
            let asked = OffersAsked { bind: chat().bind, kind: CallKind::Generate };
            let shown: OffersShown = v.owner(verbs::OFFERS, &asked, home());
            assert_eq!((shown.able.len(), shown.unable.len()), (2, 0));
        }
        assert_eq!(requests_at(&mut v, "filler-a"), 1);
    }
}
