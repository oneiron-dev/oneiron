//! One paid rung through the Gate: the hold, the request count, and the final receipt.

use super::*;
use core_gate::types::Receipt;
use core_line::{HeldFor, HoldRow, TABLE_HOLD};
use core_pack_api::{ActInput, Cost};
use pack_model_routing::UNIT_MICRO_USD;
use pack_model_routing::forms::{AttemptAnswered, Model, Prices};
use pack_model_routing::quote::{AtMost, largest_cost, settled_cost};
use proofs_host::{decode, done};

fn attempt_at(pack: &str) -> AttemptAsked {
    AttemptAsked {
        offer: offer_of(pack),
        kind: CallKind::Generate,
        call: chat(),
        ends_when_held: false,
    }
}

fn paid_frame(pack: &str, amount: u64) -> ActInput {
    ActInput {
        args: postcard::to_allocvec(&attempt_at(pack)).unwrap(),
        amount: Some(amount),
        ..ActInput::default()
    }
}

fn chat_quote(prices: &Prices) -> u64 {
    let call = chat();
    let input = (call.messages, call.tools, call.schema, call.params);
    largest_cost(
        prices,
        &AtMost {
            input_tokens: postcard::to_allocvec(&input).unwrap().len() as u64,
            output_tokens: MODEL_MAX_OUTPUT_TOKENS,
            ..AtMost::default()
        },
    )
}

#[test]
fn paid_attempt_holds_quote_settles_reported_usage_and_populates_receipt_cost() {
    let mut vault = vault_with(&[Offered {
        paid: PaidBy::Use,
        ..offered("filler-a", |n, at| {
            let mut answer = serves(n, at);
            if let SlotAnswer::Served { terminal, .. } = &mut answer {
                match n {
                    2 => terminal.usage = None,
                    3 => terminal.usage.as_mut().unwrap().input.total = 0, // less than cached
                    _ => {}
                }
            }
            answer
        })
    }]);
    let prices = rows_in_form::<Model>(&mut vault, &kinds::MODEL)[0].prices;
    let quote = chat_quote(&prices);
    let unit = Unit::new(UnitClass::Cash, UNIT_MICRO_USD);
    let owner = vault.owner_person();
    let line = vault.open_line(owner, unit, home());
    let frame = paid_frame("filler-a", quote);
    let (bytes, receipt) = done(
        vault.owner_frame(verbs::ATTEMPT_PAID, frame, home()),
        &verbs::ATTEMPT_PAID,
    );
    let direct: AttemptAnswered = decode(&bytes);
    let SlotAnswer::Served { terminal, .. } = direct.answer else {
        panic!("a funded attempt must serve");
    };
    let usage = terminal.usage.expect("the filler reports usage");
    let settled = settled_cost(&prices, Some(&usage), quote);
    assert!(0 < settled && settled < quote);
    assert_eq!(direct.cost, Some(settled));
    assert_eq!(receipt.cost, Some(Cost::actual(UNIT_MICRO_USD, settled)));
    assert_eq!(held_and_spent(&mut vault, line), (0, settled));
    let holds = rows_in_form::<HoldRow>(&mut vault, &TABLE_HOLD);
    let hold = holds
        .iter()
        .find(|h| h.held_for == HeldFor::Act(direct.attempt))
        .unwrap();
    assert_eq!(
        (hold.line, hold.amount, hold.charged),
        (line, quote, settled)
    );

    // The inner attempt, not the walk, pays. Missing and contradictory usage both cost the hold.
    let mut spent = settled;
    for expected in [
        Cost::actual(UNIT_MICRO_USD, settled),
        Cost::estimated(UNIT_MICRO_USD, quote),
        Cost::estimated(UNIT_MICRO_USD, quote),
    ] {
        let walked: CallAnswered = vault.owner(verbs::GENERATE, &chat(), home());
        assert_eq!(walked.served.cost, Some(expected.amount));
        let receipts = rows_in_form::<Receipt>(&mut vault, &core_gate::kinds::TABLE_RECEIPT);
        let paid = receipts.iter().find(|r| {
            r.verb == verbs::ATTEMPT_PAID && r.call.0 == walked.served.attempt && r.cost.is_some()
        });
        assert_eq!(paid.and_then(|r| r.cost.as_ref()), Some(&expected));
        spent += expected.amount;
        assert_eq!(held_and_spent(&mut vault, line), (0, spent));
    }
    assert_eq!(requests_at(&mut vault, "filler-a"), 4);
}

#[test]
fn paid_by_use_offer_is_refused_on_free_attempt_and_underquoted_paid_attempt_sends_nothing() {
    let mut vault = vault_with(&[
        Offered {
            paid: PaidBy::Use,
            ..offered("filler-a", serves)
        },
        offered("filler-b", serves),
    ]);
    let mut only_paid = chat();
    only_paid.bind = Bind::Scoped {
        role: "chat".into(),
        models: vec!["family/filler-a".into()],
    };
    let unpaid = refused(vault.owner_answer(verbs::GENERATE, &only_paid, home()));
    assert_eq!(unpaid.word, words::UNPAID);
    let free = refused(vault.owner_answer(verbs::ATTEMPT_FREE, &attempt_at("filler-a"), home()));
    assert_eq!(free.word, words::OFFER_PAID_BY_USE);
    assert_eq!(requests_at(&mut vault, "filler-a"), 0);

    let line = open_a_line(&mut vault);
    let prices = rows_in_form::<Model>(&mut vault, &kinds::MODEL)[0].prices;
    let quote = chat_quote(&prices);
    for (pack, amount, word) in [
        ("filler-b", quote, words::OFFER_NOT_PAID_BY_USE),
        ("filler-a", quote - 1, words::QUOTE_BELOW_COST),
    ] {
        let frame = paid_frame(pack, amount);
        let refusal = refused(vault.owner_frame(verbs::ATTEMPT_PAID, frame, home()));
        assert_eq!(refusal.word, word);
        assert_eq!(held_and_spent(&mut vault, line), (0, 0));
        assert_eq!(requests_at(&mut vault, pack), 0);
    }
}

#[test]
fn an_unkept_walk_passes_an_over_cap_offer_and_tries_the_plan() {
    let mut vault = vault_with(&[
        Offered {
            paid: PaidBy::Use,
            ..offered("filler-a", serves)
        },
        Offered {
            paid: PaidBy::Plan,
            ..offered("filler-b", serves)
        },
    ]);
    assert!(vault.tick_after(24 * HOUR_MS).refused.is_empty());
    let unit = Unit::new(UnitClass::Cash, UNIT_MICRO_USD);
    let owner = vault.owner_person();
    let line = vault.open_line_with_cap(owner, unit, home(), 1);
    let answer: CallAnswered = vault.owner(verbs::GENERATE_UNKEPT, &chat(), home());
    assert_eq!(
        answer.served.passed_over,
        [passed("filler-a", Unable::Unpaid)]
    );
    assert_eq!(answer.served.offer, offer_of("filler-b"));
    assert_eq!(answer.served.cost, None);
    assert_eq!(held_and_spent(&mut vault, line), (0, 0));
    assert_eq!(requests_at(&mut vault, "filler-a"), 0);
}

#[test]
fn a_paid_route_refusal_costs_zero_but_a_cut_after_send_keeps_the_whole_quote() {
    let mut vault = vault_with(&[Offered {
        paid: PaidBy::Use,
        ..offered("filler-a", |n, _| {
            fails_with(if n == 0 {
                FailureClass::RouteRefused
            } else {
                FailureClass::CutAfterSend
            })
        })
    }]);
    let line = open_a_line(&mut vault);
    let quote = chat_quote(&rows_in_form::<Model>(&mut vault, &kinds::MODEL)[0].prices);
    for (cost, spent) in [(Some(Cost::actual(UNIT_MICRO_USD, 0)), 0), (None, quote)] {
        let frame = paid_frame("filler-a", quote);
        let (_, receipt) = done(
            vault.owner_frame(verbs::ATTEMPT_PAID, frame, home()),
            &verbs::ATTEMPT_PAID,
        );
        assert_eq!(receipt.cost, cost);
        assert_eq!(held_and_spent(&mut vault, line), (0, spent));
    }
}
