//! One paid rung through the Gate: the hold, the request count, and the final receipt.

use super::*;
use core_gate::types::{CallAnswer, Receipt};
use core_line::{HeldFor, HoldRow, TABLE_HOLD};
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::MemoryCalls;
use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
use core_pack_api::{
    ActInput, AnswerNotAtHand, BoundEnvelope, CoreCalls, Cost, InnerCall, PortAnswer, PortCall,
};
use pack_model_routing::UNIT_MICRO_USD;
use pack_model_routing::forms::{
    AttemptAnswered, Finish, ImageContent, Model, OfferRow, Part, Prices, Provider, RowsChanged,
};
use pack_model_routing::quote::{AtMost, largest_cost, settled_cost};
use proofs_host::{Steered, Steps, decode, done};
use std::sync::Arc;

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

#[test]
fn paid_media_quote_and_settlement_charge_images_and_audio_and_ignore_unsent_cap() {
    let mut vault = vault_with(&[Offered {
        paid: PaidBy::Use,
        ..offered("filler-a", serves)
    }]);
    let mut model = rows_in_form::<Model>(&mut vault, &kinds::MODEL).remove(0);
    let mut provider = rows_in_form::<Provider>(&mut vault, &kinds::PROVIDER).remove(0);
    let mut offer = rows_in_form::<OfferRow>(&mut vault, &kinds::OFFER).remove(0);
    model.kinds = vec![CallKind::Image, CallKind::Speak];
    model.takes_images = true;
    model.takes_audio = true;
    model.prices = Prices {
        output: 1_000_000,
        image: 17,
        audio_in_second: 3,
        audio_out_second: 5,
        ..Prices::default()
    };
    provider.max_output_tokens = 2;
    provider.sends_output_cap = false;
    for kind in &model.kinds {
        provider.codecs.insert(*kind, "media".into());
    }
    offer.kinds = model.kinds.clone();
    let _: RowsChanged = vault.owner(verbs::MODEL_PUT, &model, home());
    let _: RowsChanged = vault.owner(verbs::PROVIDER_PUT, &provider, home());
    let _: RowsChanged = vault.owner(verbs::OFFER_PUT, &offer, home());
    let mut call = chat();
    let image = ImageContent::Base64 {
        data: "AAAA".into(),
    };
    call.messages[0].parts = vec![
        Part::Image {
            media_type: "image/png".into(),
            image: image.clone(),
        },
        Part::ImageMask {
            media_type: "image/png".into(),
            image,
        },
        Part::Audio {
            media_type: "audio/wav".into(),
            data: "AAAA".into(),
        },
    ];
    let input = (&call.messages, &call.tools, &call.schema, &call.params);
    let bytes = postcard::to_allocvec(&input).unwrap().len() as u64;
    let line = open_a_line(&mut vault);
    let mut spent = 0;
    for (verb, output) in [
        (verbs::IMAGE, 17),
        (verbs::SPEAK, 5 * MODEL_MAX_OUTPUT_TOKENS),
    ] {
        let media = 2 * 17 + 4 * 3 + output;
        let answer: CallAnswered = vault.owner(verb, &call, home());
        let holds = rows_in_form::<HoldRow>(&mut vault, &TABLE_HOLD);
        let hold = holds
            .iter()
            .find(|h| h.held_for == HeldFor::Act(answer.served.attempt))
            .unwrap();
        assert_eq!(hold.amount, bytes + MODEL_MAX_OUTPUT_TOKENS + media);
        // The filler reports five output tokens. Only the token lines shrink.
        assert_eq!(answer.served.cost, Some(5 + media));
        spent += 5 + media;
        assert_eq!(held_and_spent(&mut vault, line), (0, spent));
    }
}

// The Gate can hand a simple kept answer straight to fill_outcome. Withhold it only
// from that requestless lookup: the Gate still checks the request and hands back the
// real filler's answer on call_port.
struct KeptUntilRequested<'a>(&'a dyn CoreCalls);

impl CoreCalls for KeptUntilRequested<'_> {
    fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
        match self.0.fill_outcome(call) {
            Some(PortAnswer::Answered(_)) => {
                Some(PortAnswer::DoneNotAtHand(AnswerNotAtHand::Withheld))
            }
            other => other,
        }
    }

    fn call_port(&self, call: &PortCall, ask: &[u8], bound: Option<&BoundEnvelope>) -> PortAnswer {
        self.0.call_port(call, ask, bound)
    }

    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        self.0.call_verb(verb, input)
    }

    fn memory(&self) -> &dyn MemoryCalls {
        self.0.memory()
    }

    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        self.0.stage_blob(bytes)
    }

    fn read_blob(
        &self,
        view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        self.0.read_blob(view, row, hash, range)
    }
}

#[test]
fn paid_asks_first_filler_keeping_answer_recovers_and_settles_reported_usage() {
    let mut vault = vault_with(&[Offered {
        paid: PaidBy::Use,
        asks_first: true,
        asks_and_keeps_no_answer: false,
        ..offered("filler-a", serves)
    }]);
    let prices = rows_in_form::<Model>(&mut vault, &kinds::MODEL)[0].prices;
    let quote = chat_quote(&prices);
    let member = vault.let_in("member-a", Some(home()));
    let unit = Unit::new(UnitClass::Cash, UNIT_MICRO_USD);
    let line = vault.open_line(member.person, unit, home());
    let frame = ActInput {
        args: postcard::to_allocvec(&chat()).unwrap(),
        ..ActInput::default()
    };
    let held = vault.call(Some(member.key), verbs::GENERATE, frame.clone(), home());
    let CallAnswer::Held { receipt, .. } = held else {
        panic!("the call waits for approval: {held:?}");
    };
    assert_eq!(held_and_spent(&mut vault, line), (quote, 0));
    assert_eq!(requests_at(&mut vault, "filler-a"), 0);

    let steps = Steps::default();
    let routing = vault
        .build
        .bodies
        .iter_mut()
        .find(|body| body.pin().name == pack_model_routing::PACK)
        .unwrap();
    *routing = Arc::new(Steered::new(pack_model_routing::body(), steps.clone()));
    vault.reopen();
    steps.next(verbs::ATTEMPT_PAID, |call| {
        let core = KeptUntilRequested(call.core);
        let mut call = call;
        call.core = &core;
        call.answer()
    });
    vault.confirm_the_one_open_ask();

    let replay = vault.call_with_id(
        Some(member.key),
        receipt.call,
        verbs::GENERATE,
        frame,
        home(),
    );
    let (bytes, receipt) = done(replay, &verbs::GENERATE);
    assert_eq!(receipt.word, Some(words::SERVED));
    let answer: CallAnswered = decode(&bytes);
    assert!(matches!(
        answer.parts.as_slice(),
        [Part::Text { text, .. }] if text == ANSWER_WORDS
    ));
    assert_eq!(answer.finish, Finish::Stop);
    assert!(answer.partial.is_none());
    let usage = answer.usage.expect("the kept answer reports usage");
    let settled = settled_cost(&prices, Some(&usage), quote);
    assert!(0 < settled && settled < quote);
    assert_eq!(answer.served.cost, Some(settled));
    assert_eq!(held_and_spent(&mut vault, line), (0, settled));
    assert_eq!(requests_at(&mut vault, "filler-a"), 1);
}

#[test]
fn paid_attempt_settles_full_quote_after_wait_when_fill_changed_or_not_at_hand() {
    let mut vault = vault_with(&[Offered {
        paid: PaidBy::Use,
        asks_first: true,
        ..offered("filler-a", serves)
    }]);
    let member = vault.let_in("member-a", Some(home()));
    let unit = Unit::new(UnitClass::Cash, UNIT_MICRO_USD);
    let line = vault.open_line(member.person, unit, home());
    let quote = chat_quote(&rows_in_form::<Model>(&mut vault, &kinds::MODEL)[0].prices);
    let mut provider = rows_in_form::<Provider>(&mut vault, &kinds::PROVIDER).remove(0);
    let frame = paid_frame("filler-a", quote);
    let attempt = verbs::ATTEMPT_PAID;
    let held = vault.call(Some(member.key), attempt.clone(), frame.clone(), home());
    let CallAnswer::Held { receipt, .. } = held else {
        panic!("the attempt waits for approval: {held:?}");
    };
    assert_eq!(held_and_spent(&mut vault, line), (quote, 0));
    // No walk has put a turn. The ask binds the offer, not its provider. The yes sends
    // the original request but the resumed attempt can no longer name that filler.
    provider.filler = Name::new("filler-b");
    let _: RowsChanged = vault.owner(verbs::PROVIDER_PUT, &provider, home());
    vault.confirm_the_one_open_ask();
    assert_eq!(requests_at(&mut vault, "filler-a"), 1);
    assert_eq!(held_and_spent(&mut vault, line), (0, quote));
    let replay = vault.call_with_id(
        Some(member.key),
        receipt.call,
        attempt.clone(),
        frame,
        home(),
    );
    let (bytes, _) = done(replay, &attempt);
    let answered: AttemptAnswered = decode(&bytes);
    let SlotAnswer::Failed(failure) = answered.answer else {
        panic!("the old fill must not be treated as served");
    };
    assert_eq!(failure.class, FailureClass::CutAfterSend);
}

#[test]
fn paid_walk_remembers_unpaid_skip_across_wait_and_never_sends_twice() {
    let mut vault = vault_with(&[
        Offered {
            paid: PaidBy::Use,
            ..offered("filler-a", serves)
        },
        Offered {
            paid: PaidBy::Use,
            asks_first: true,
            ..offered("filler-b", serves)
        },
    ]);
    let member = vault.let_in("member-a", Some(home()));
    let mut second = rows_in_form::<Model>(&mut vault, &kinds::MODEL)
        .into_iter()
        .find(|model| model.id == "family/filler-b")
        .unwrap();
    second.prices = Prices {
        output: 1_000_000,
        ..Prices::default()
    };
    let _: RowsChanged = vault.owner(verbs::MODEL_PUT, &second, home());
    let quote = chat_quote(&second.prices);
    let unit = Unit::new(UnitClass::Cash, UNIT_MICRO_USD);
    let line = vault.open_line_with_cap(member.person, unit, home(), quote as i64);
    let held = vault.call_as(&member.key, verbs::GENERATE, &chat(), home());
    let CallAnswer::Held { receipt, .. } = held else {
        panic!("the second offer waits: {held:?}");
    };
    assert_eq!(held_and_spent(&mut vault, line), (quote, 0));
    vault.put_setting_at(
        core_line::KEY_CAP,
        core_line::cap_place(&line),
        Value::Int(100_000),
    );
    // Exceeding the first offer's cap can also open a billing notice. Approve only B.
    let ask = vault
        .open_asks()
        .into_iter()
        .find(|ask| ask.verb == Some(Name::new("filler-b.serve")))
        .expect("the second fill's ask");
    done(
        vault.answer_ask_with(&ask, core_checkin::Reply::ApproveOnce),
        &core_gate::core_body::part_b::checkin::ANSWER,
    );
    vault.ticks(8);
    let frame = ActInput {
        args: postcard::to_allocvec(&chat()).unwrap(),
        ..ActInput::default()
    };
    let replay = vault.call_with_id(
        Some(member.key),
        receipt.call,
        verbs::GENERATE,
        frame,
        home(),
    );
    let (bytes, _) = done(replay, &verbs::GENERATE);
    let answer: CallAnswered = decode(&bytes);
    assert_eq!(answer.served.offer, offer_of("filler-b"));
    assert_eq!(
        answer.served.passed_over,
        [passed("filler-a", Unable::Unpaid)]
    );
    assert_eq!(requests_at(&mut vault, "filler-a"), 0);
    assert_eq!(requests_at(&mut vault, "filler-b"), 1);
    assert_eq!(held_and_spent(&mut vault, line), (0, 5));
}
