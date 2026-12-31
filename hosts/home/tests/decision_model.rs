//! Real calls through Check-in. Deleting an item uses the unsure test; erasing
//! one is guarded even when the same scorer offers to let it through.

use core_gate::core_body::part_a::memory::{DELETE, ERASE};
use core_gate::core_body::part_b::checkin::{Mode, Whom};
use core_gate::judge::effect_of;
use core_gate::{CallAnswer, CallId, ReceiptEnd};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::scope::Place;
use host_home::decision_model::{DecisionSeat, HomeDecisionModel};
use pack_typed_judgments::rung_read::RuleRow;
use pack_typed_judgments::sureness::{ASK_UP_QUESTION, default_policy};
use pack_typed_judgments::values::{DecisionAnswer, DecisionQuestion, ProviderPin, Rung};
use pack_typed_judgments::walk::{Read, RungAnswer};
use proofs_host::models::{encode, id};
use proofs_host::{Build, Vault, log_place};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Default)]
struct Seat {
    rules: Mutex<Vec<RuleRow>>,
    wire: Mutex<Option<Read>>,
    deadline: Mutex<Option<Instant>>,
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

    fn try_read(&self, rung: Rung, _: &DecisionQuestion, _: Id, _: &[String]) -> Read {
        assert_eq!(rung, Rung::DecisionWire);
        self.wire.lock().unwrap().take().unwrap()
    }
}

fn score(chance: u16, ask_up: Option<u16>) -> Read {
    Read::Answer(RungAnswer {
        answer: DecisionAnswer::Noul(true),
        chance_permille: Some(chance),
        pin: ProviderPin {
            rung: Rung::DecisionWire,
            model: "scorer".into(),
            version: "1".into(),
        },
        think_more_permille: None,
        ask_up_permille: ask_up,
    })
}

#[test]
fn b4_decision_model_unseated_asks_and_sure_rule_or_model_rung_goes_ahead() {
    use ReceiptEnd::{Applied, Held};

    let seat = Arc::new(Seat::default());
    let model = Arc::new(HomeDecisionModel::new(seat.clone()));
    let mut vault = Vault::open(Build::default().opening_with(move |opening| {
        opening.ports.sure_model = Some(model.clone());
    }));
    // A caller cannot answer an ordinary ladder ask. A guarded erase, by contrast,
    // requires the acting Owner's own confirmation.
    let reviewer = vault.let_in_owner("reviewer");
    vault.class_row(classes::DELETE_ITEMS, Whom::Everyone, Mode::AskWhenUnsure);
    let place = Place::whole_world(id("home"));
    let act = |vault: &mut Vault, case: &str, verb: Name, revoked: Option<bool>| {
        let frame = ActInput {
            place: Some(place),
            args: encode(&vault.keep_record(case, place)),
            ..ActInput::default()
        };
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
        ("sure", score(950, None), Applied),
        ("below", score(949, None), Held),
        ("ask up", score(1000, Some(threshold)), Held),
        ("error", Read::Errored { pin: None }, Held),
        ("cut", Read::Cut { pin: None }, Held),
        ("out of range", score(1001, None), Held),
    ] {
        *seat.wire.lock().unwrap() = Some(read);
        assert_eq!(act(&mut vault, case, DELETE, None), expected, "{case}");
        assert!(
            seat.wire.lock().unwrap().is_none(),
            "{case} used the scorer"
        );
    }

    *seat.wire.lock().unwrap() = Some(score(1000, None));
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
