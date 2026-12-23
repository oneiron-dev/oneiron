//! The Setting `judge.side.ask_up_permille`, as a real vault holds it: the side reading "ask a person?" from which on
//! the walk answers nothing and a person is asked.

use core_gate::core_body::part_a::setting::READ;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::{Value, ValueInForce};
use core_pack_api::rows::scope::Place;
use pack_typed_judgments::values::{
    AnswerContract, DecisionAnswer, DecisionBand, DecisionClass, DecisionQuestion, ProviderPin,
    Rung,
};
use pack_typed_judgments::walk::{
    AbstainWhy, Policy, Read, Reader, RungAnswer, ask_up_permille, walk,
};
use pack_typed_judgments::{body, declaration, defaults, keys};
use proofs_host::{Build, Vault};

/// A rung that is sure of its yes and gives this side reading of "ask a person?".
struct Says(u16);

impl Reader for Says {
    fn takes(&self, _: Rung, _: &DecisionQuestion) -> bool {
        true
    }
    fn read(&mut self, rung: Rung, _: &DecisionQuestion) -> Read {
        Read::Answer(RungAnswer {
            answer: DecisionAnswer::Noul(true),
            chance_permille: Some(990),
            pin: ProviderPin {
                rung,
                model: "stand-in".into(),
                version: "1".into(),
            },
            think_more_permille: None,
            ask_up_permille: Some(self.0),
        })
    }
    fn may_start(&self) -> bool {
        true
    }
}

type Walked = (DecisionAnswer, Option<AbstainWhy>);

/// What the walk of one question gives at this side reading, under the Setting as the vault holds it now.
fn walked(vault: &mut Vault, reading: u16) -> Walked {
    let home = Id::of(Purpose::new("judge.ask_up_test"), &[b"home"]);
    let place = Place::whole_world(home);
    let in_force: ValueInForce = vault.owner(READ, &keys::SIDE_ASK_UP_PERMILLE, place);
    let policy = Policy {
        band: DecisionBand::default(),
        band_enforced: defaults::BAND_ENFORCED,
        more_thought_permille: defaults::MORE_THOUGHT_PERMILLE as u16,
        ask_up_permille: ask_up_permille(&in_force.value),
        one_way: false,
    };
    let question = DecisionQuestion {
        name: "mail.unwanted".into(),
        version: 1,
        text: "Is this message unwanted?".into(),
        class: DecisionClass::Triage,
        contract: AnswerContract::Noul,
        accept_type: false,
    };
    let list = [Rung::DecisionWire];
    let walked = walk(&list, &question, &policy, &mut Says(reading));
    (walked.answer, walked.abstained)
}

#[test]
fn the_walk_asks_a_person_from_the_threshold_the_setting_holds_and_answers_below_it() {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    let answers: Walked = (DecisionAnswer::Noul(true), None);
    let asks_a_person: Walked = (DecisionAnswer::Abstain, Some(AbstainWhy::AskUp));
    for (set, from) in [(None, 900), (Some(700), 700)] {
        if let Some(permille) = set {
            vault.put_setting(keys::SIDE_ASK_UP_PERMILLE, Value::Int(permille));
        }
        assert_eq!(walked(&mut vault, from - 1), answers, "{set:?}");
        assert_eq!(walked(&mut vault, from), asks_a_person, "{set:?}");
    }
    vault.put_setting(keys::SIDE_ASK_UP_PERMILLE, Value::Int(1_001));
    assert_eq!(walked(&mut vault, 1_000), answers, "above every reading");
}
