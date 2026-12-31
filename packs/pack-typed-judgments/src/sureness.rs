//! Translate Check-in's names to a judge contract and back. The gate, not the walk,
//! decides whether the chance of the returned label is high enough to act.

use crate::declaration::{DEFAULT_RUNGS, defaults};
use crate::values::{
    AnswerContract, DecisionAnswer, DecisionBand, DecisionClass, DecisionQuestion, Reasoning, Rung,
    StopCause,
};
use crate::walk::{self, AbstainWhy, Policy, Reader, Walked};
use core_pack_api::base::fingerprint::Id;

pub const ASK_UP_QUESTION: &str = "checkin.question.ask_up";
pub const LABEL_GO: &str = "checkin.label.go";
pub const LABEL_ASK: &str = "checkin.label.ask";

pub struct TypedInput<'a> {
    pub asks: &'a str,
    pub about: Id,
    pub context: &'a [&'a str],
    pub labels: &'a [&'a str],
}

pub fn default_rungs() -> Vec<Rung> {
    DEFAULT_RUNGS
        .into_iter()
        .filter_map(Rung::from_name)
        .collect()
}

pub fn default_policy() -> Policy {
    Policy {
        band: DecisionBand::default(),
        band_enforced: defaults::BAND_ENFORCED,
        more_thought_permille: defaults::MORE_THOUGHT_PERMILLE as u16,
        ask_up_permille: defaults::ASK_UP_PERMILLE as u16,
        one_way: true,
    }
}

pub fn to_decision_question(input: &TypedInput<'_>) -> Option<DecisionQuestion> {
    if input.asks.trim().is_empty()
        || input.labels.len() < 2
        || input.labels.iter().any(|s| s.trim().is_empty())
    {
        return None;
    }
    let contract = if input.asks == ASK_UP_QUESTION && input.labels == [LABEL_GO, LABEL_ASK] {
        AnswerContract::Noul
    } else {
        AnswerContract::Choice {
            options: input.labels.iter().map(|s| s.to_string()).collect(),
        }
    };
    contract.validate().ok()?;
    Some(DecisionQuestion {
        name: input.asks.to_string(),
        version: 1,
        text: format!("{}: {}", input.asks, input.context.join(", ")),
        class: DecisionClass::Judgment,
        contract,
        accept_type: false,
    })
}

/// A no on the binary contract still carries P(yes); Check-in needs P(no) for that label.
fn chosen(labels: &[&str], contract: &AnswerContract, walked: &Walked) -> Option<(String, u16)> {
    if walked.stop != StopCause::Done
        || walked.abstained.is_some()
        || walked.answered.is_none()
        || !contract.accepts(&walked.answer)
    {
        return None;
    }
    let Some(p @ 0..=1000) = walked.chance_permille else {
        return None;
    };
    match &walked.answer {
        DecisionAnswer::Noul(true) => Some((labels[0].to_string(), p)),
        DecisionAnswer::Noul(false) => Some((labels[1].to_string(), 1000 - p)),
        DecisionAnswer::Choice(opt) if labels.contains(&opt.as_str()) => Some((opt.clone(), p)),
        _ => None,
    }
}

pub fn decide_typed(
    input: &TypedInput<'_>,
    rungs: &[Rung],
    policy: &Policy,
    reader: &mut dyn Reader,
) -> (Option<(String, u16)>, Walked) {
    let Some(question) = to_decision_question(input) else {
        let abstained = Walked {
            answer: DecisionAnswer::Abstain,
            chance_permille: None,
            answered: None,
            abstained: Some(AbstainWhy::NoRungFits),
            in_band: false,
            stop: StopCause::Done,
            reasoning: Reasoning::NotNeeded,
            pins: Vec::new(),
        };
        return (None, abstained);
    };
    let effective_policy = Policy {
        one_way: policy.one_way || input.asks == ASK_UP_QUESTION,
        ..*policy
    };
    let walked = walk::walk(rungs, &question, &effective_policy, reader);
    (chosen(input.labels, &question.contract, &walked), walked)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::values::{OPTION_MAX_BYTES, ProviderPin};
    use crate::walk::{Read, RungAnswer};
    use proofs_host::models::id;

    struct Wire(RungAnswer);

    impl Reader for Wire {
        fn takes(&self, rung: Rung, _: &DecisionQuestion) -> bool {
            matches!(rung, Rung::DecisionWire | Rung::Large)
        }

        fn read(&mut self, rung: Rung, _: &DecisionQuestion) -> Read {
            match rung {
                Rung::DecisionWire => Read::Answer(self.0.clone()),
                Rung::Large => Read::Cut { pin: None },
                _ => unreachable!(),
            }
        }

        fn may_start(&self) -> bool {
            true
        }
    }

    fn wire(answer: DecisionAnswer, chance: u16) -> Wire {
        Wire(RungAnswer {
            answer,
            chance_permille: Some(chance),
            pin: ProviderPin {
                rung: Rung::DecisionWire,
                model: "scorer".into(),
                version: "1".into(),
            },
            think_more_permille: None,
            ask_up_permille: None,
        })
    }

    #[test]
    fn b4_judge_walk_ask_up_maps_go_ask_and_enforces_one_way_fail_closed() {
        let input = TypedInput {
            asks: ASK_UP_QUESTION,
            about: id("act"),
            context: &["work"],
            labels: &[LABEL_GO, LABEL_ASK],
        };
        let policy = Policy {
            one_way: false,
            ..default_policy()
        };
        let decide = |reader: &mut Wire| decide_typed(&input, &default_rungs(), &policy, reader);
        let mut yes = wire(DecisionAnswer::Noul(true), 980);
        assert_eq!(decide(&mut yes).0, Some((LABEL_GO.into(), 980)));
        let mut no = wire(DecisionAnswer::Noul(false), 30);
        assert_eq!(decide(&mut no).0, Some((LABEL_ASK.into(), 970)));
        no.0.chance_permille = Some(1001);
        assert_eq!(decide(&mut no).0, None);

        // The first answer is outside the band. Only one-way admission drops it at the cut.
        yes.0.think_more_permille = Some(policy.more_thought_permille);
        let (label, walked) = decide(&mut yes);
        assert_eq!(label, None);
        assert_eq!(walked.stop, StopCause::Deadline);
        assert_eq!(walked.abstained, Some(AbstainWhy::Late));
        assert_eq!(walked.answered, None);
    }

    #[test]
    fn b4_judge_walk_choice_multi_label_and_unlisted_refused() {
        let input = TypedInput {
            asks: "checkin.decide",
            about: id("choice"),
            context: &["work", "review"],
            labels: &["first", "second", "third"],
        };
        let mut reader = wire(DecisionAnswer::Choice("third".into()), 840);
        let decide = |q: &TypedInput<'_>, reader: &mut Wire| {
            decide_typed(q, &default_rungs(), &default_policy(), reader)
        };
        assert_eq!(decide(&input, &mut reader).0, Some(("third".into(), 840)));
        reader.0.answer = DecisionAnswer::Choice("other".into());
        assert_eq!(decide(&input, &mut reader).0, None);

        let unnamed = TypedInput { asks: "", ..input };
        assert!(decide(&unnamed, &mut reader).1.pins.is_empty());
        let long = "x".repeat(OPTION_MAX_BYTES + 1);
        for labels in [
            &["one"][..],
            &["a", " "],
            &["a", "a"],
            &["a", long.as_str()],
        ] {
            let (label, walked) = decide(&TypedInput { labels, ..input }, &mut reader);
            assert_eq!(label, None);
            assert!(walked.abstained.is_some() && walked.pins.is_empty());
        }
    }
}
