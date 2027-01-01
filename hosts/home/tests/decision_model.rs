use core_gate::core_body::part_a::memory::{DELETE, ERASE};
use core_gate::core_body::part_b::checkin::{Mode, Whom};
use core_gate::host::{
    DecisionModel, TypedAnswer, TypedQuestion,
    decision_labels::{ASK, ASK_UP, GO},
};
use core_gate::judge::effect_of;
use core_gate::{CallAnswer, CallId, ReceiptEnd};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::scope::Place;
use host_home::decision_model::{DecisionSeat, HomeDecisionModel, configure_ports};
use pack_typed_judgments::rung_read::RuleRow;
use pack_typed_judgments::sureness::{ASK_UP_QUESTION, default_policy};
use pack_typed_judgments::values::{DecisionAnswer, DecisionQuestion, ProviderPin, Rung};
use pack_typed_judgments::walk::{Read, RungAnswer};
use proofs_host::{Build, Vault, log_place};
use proofs_host::{models::id, openings::at};
use proptest::prelude::*;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Default)]
struct Seat {
    rules: Mutex<Vec<RuleRow>>,
    wire: Mutex<Option<Read>>,
    deadline: Mutex<Option<Instant>>,
    last: Mutex<Option<(Id, Vec<String>)>>,
}

impl DecisionSeat for Seat {
    fn rules(&self) -> Vec<RuleRow> {
        self.rules.lock().unwrap().clone()
    }

    fn deadline(&self) -> Option<Instant> {
        *self.deadline.lock().unwrap()
    }

    fn takes(&self, rung: Rung, question: &DecisionQuestion) -> bool {
        rung == Rung::DecisionWire
            && question.name == ASK_UP_QUESTION
            && self.wire.lock().unwrap().is_some()
    }

    fn try_read(&self, rung: Rung, _: &DecisionQuestion, about: Id, context: &[String]) -> Read {
        *self.last.lock().unwrap() = Some((about, context.to_owned()));
        assert_eq!(rung, Rung::DecisionWire);
        self.wire.lock().unwrap().take().unwrap()
    }
}

fn score(chance: u16, ask_up: Option<u16>) -> RungAnswer {
    RungAnswer {
        answer: DecisionAnswer::Noul(true),
        chance_permille: Some(chance),
        pin: ProviderPin {
            rung: Rung::DecisionWire,
            model: "scorer".into(),
            version: "1".into(),
        },
        think_more_permille: None,
        ask_up_permille: ask_up,
    }
}

#[test]
fn b4_decision_model_unseated_asks_and_sure_rule_or_model_rung_goes_ahead() {
    use ReceiptEnd::{Applied, Held};

    let seat = Arc::new(Seat::default());
    let model = Arc::new(HomeDecisionModel::new(seat.clone()));
    let mut vault = Vault::open(Build::default().opening_with(move |opening| {
        opening.ports.sure_model = Some(model.clone());
        configure_ports(&mut opening.ports);
    }));
    // A guarded erase needs the acting Owner. A different Owner reviews an ordinary hold.
    let reviewer = vault.let_in_owner("reviewer");
    vault.class_row(classes::DELETE_ITEMS, Whom::Everyone, Mode::AskWhenUnsure);
    let place = Place::whole_world(id("home"));
    let act = |vault: &mut Vault, case: &str, verb: Name, revoked: Option<bool>| {
        let frame = at(place, &vault.keep_record(case, place));
        let call = CallId(id(case));
        let about = effect_of(call, &verb, &frame.encode(), &place);
        let mut rules = Vec::new();
        if let Some(revoked) = revoked {
            let row = RuleRow {
                question: ASK_UP_QUESTION.into(),
                version: 1,
                about,
                answer: DecisionAnswer::Noul(true),
                chance_permille: 1000,
                revision: 1,
                revoked: false,
            };
            rules.push(row.clone());
            if revoked {
                rules.push(RuleRow {
                    revision: 2,
                    revoked: true,
                    ..row
                });
            }
        }
        *seat.rules.lock().unwrap() = rules;
        match vault.call_with_id(None, call, verb, frame, place) {
            CallAnswer::Done { receipt, .. } => receipt.end,
            CallAnswer::Held { receipt, .. } => {
                let asks = if receipt.verb == ERASE {
                    vault.open_asks()
                } else {
                    vault.open_asks_at(&reviewer.key, log_place())
                };
                assert!(
                    asks.iter().any(|ask| ask.effect == about),
                    "{case}: {asks:?}"
                );
                receipt.end
            }
            other => panic!("{case}: {other:?}"),
        }
    };
    assert_eq!(act(&mut vault, "unseated", DELETE, None), Held);
    assert_eq!(act(&mut vault, "rule", DELETE, Some(false)), Applied);
    assert_eq!(act(&mut vault, "revoked", DELETE, Some(true)), Held);

    let threshold = default_policy().ask_up_permille;
    for (case, read, expected) in [
        ("sure", Read::Answer(score(950, None)), Applied),
        ("below", Read::Answer(score(949, None)), Held),
        ("ask up", Read::Answer(score(1000, Some(threshold))), Held),
        ("error", Read::Errored { pin: None }, Held),
        ("cut", Read::Cut { pin: None }, Held),
        ("out of range", Read::Answer(score(1001, None)), Held),
    ] {
        *seat.wire.lock().unwrap() = Some(read);
        assert_eq!(act(&mut vault, case, DELETE, None), expected, "{case}");
        assert!(
            seat.wire.lock().unwrap().is_none(),
            "{case} used the scorer"
        );
    }

    *seat.wire.lock().unwrap() = Some(Read::Answer(score(1000, None)));
    *seat.deadline.lock().unwrap() = Some(Instant::now());
    assert_eq!(act(&mut vault, "expired", DELETE, None), Held);
    *seat.deadline.lock().unwrap() = None;
    vault.class_row(classes::DELETE_ITEMS, Whom::Everyone, Mode::AlwaysAsk);
    assert_eq!(act(&mut vault, "always ask", DELETE, None), Held);
    assert!(
        seat.wire.lock().unwrap().is_some(),
        "neither case starts a read"
    );
    vault.class_row(classes::ERASE, Whom::Everyone, Mode::AskWhenUnsure);
    assert_eq!(act(&mut vault, "guarded", ERASE, None), Held);
}

fn question() -> TypedQuestion {
    TypedQuestion {
        asks: ASK_UP,
        about: id("act"),
        context: vec![Name::new("work")],
        labels: vec![GO, ASK],
    }
}

#[test]
fn b4_decision_model_configure_ports_installs_fail_closed_default_and_preserves_custom() {
    let mut ports = core_gate::Ports::default();
    configure_ports(&mut ports);
    let q = question();
    assert_eq!(
        ports.sure_model.take().unwrap().answer(&q),
        TypedAnswer::Abstain
    );

    let seat = Arc::new(Seat::default());
    *seat.wire.lock().unwrap() = Some(Read::Answer(score(990, None)));
    ports.sure_model = Some(Arc::new(HomeDecisionModel::new(seat.clone())));
    configure_ports(&mut ports);
    let answer = ports.sure_model.unwrap().answer(&q);
    assert_eq!(
        answer,
        TypedAnswer::Label {
            label: GO,
            chance_permille: 990
        }
    );
    assert_eq!(
        seat.last.lock().unwrap().take(),
        Some((q.about, vec!["work".into()]))
    );
}

proptest! {
    #[test]
    fn b4_decision_model_rejects_bad_rung_pin_out_of_range_chance_and_expired_deadline(
        chance in 950u16..=1000,
        invalid in 1001u16..=u16::MAX,
    ) {
        let seat = Arc::new(Seat::default());
        let model = HomeDecisionModel::new(seat.clone());
        let q = question();
        let answer = |value| {
            *seat.wire.lock().unwrap() = Some(Read::Answer(value));
            model.answer(&q)
        };
        let sure = score(chance, None);
        let expected = TypedAnswer::Label { label: GO, chance_permille: chance };
        prop_assert_eq!(answer(sure.clone()), expected);

        let mut wrong = sure.clone();
        wrong.pin.rung = Rung::Head;
        for bad in [
            wrong,
            RungAnswer { chance_permille: None, ..sure.clone() },
            RungAnswer { answer: DecisionAnswer::Choice(GO.to_string()), ..sure.clone() },
        ] {
            prop_assert_eq!(answer(bad), TypedAnswer::Abstain);
        }
        for bad in [1001, invalid] {
            prop_assert_eq!(answer(score(bad, None)), TypedAnswer::Abstain);
            prop_assert_eq!(answer(score(chance, Some(bad))), TypedAnswer::Abstain);
            let more = RungAnswer { think_more_permille: Some(bad), ..sure.clone() };
            prop_assert_eq!(answer(more), TypedAnswer::Abstain);
        }
        *seat.deadline.lock().unwrap() = Some(Instant::now());
        prop_assert_eq!(answer(sure), TypedAnswer::Abstain);
        prop_assert!(seat.wire.lock().unwrap().is_some());
    }
}
