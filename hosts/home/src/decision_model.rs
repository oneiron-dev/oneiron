//! The home host's Check-in port. Only an explicitly installed seat can supply rules
//! or score a question. With no seat the port abstains without starting a walk.

use core_gate::host::{DecisionModel, TypedAnswer, TypedQuestion};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use pack_typed_judgments::rung_read::{self, RuleRow};
use pack_typed_judgments::sureness::{self, TypedInput};
use pack_typed_judgments::values::{DecisionAnswer, DecisionQuestion, Rung};
use pack_typed_judgments::walk::{Policy, Read, Reader, RungAnswer};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

/// A trusted host adapter. `takes` admits only scoring routes the adapter has
/// authorized for this question; a role binding alone grants no access.
pub trait DecisionSeat: Send + Sync {
    fn rules(&self) -> Vec<RuleRow> {
        Vec::new()
    }

    fn rungs(&self) -> Vec<Rung> {
        sureness::default_rungs()
    }

    fn policy(&self) -> Policy {
        sureness::default_policy()
    }

    fn deadline(&self) -> Option<Instant> {
        None
    }

    fn takes(&self, _rung: Rung, _question: &DecisionQuestion) -> bool {
        false
    }

    fn try_read(
        &self,
        _rung: Rung,
        _question: &DecisionQuestion,
        _about: Id,
        _context: &[String],
    ) -> Read {
        Read::NotStarted
    }
}

static SEAT: OnceLock<Arc<dyn DecisionSeat>> = OnceLock::new();

/// Install once at host startup, before configuring ports.
pub fn install_seat(seat: Arc<dyn DecisionSeat>) {
    assert!(SEAT.set(seat).is_ok(), "one decision seat per host");
}

struct WalkReader<'a> {
    seat: &'a dyn DecisionSeat,
    rules: Vec<RuleRow>,
    deadline: Option<Instant>,
    about: Id,
    context: Vec<String>,
}

fn valid(rung: Rung, question: &DecisionQuestion, a: &RungAnswer) -> bool {
    a.pin.rung == rung
        && question.contract.accepts(&a.answer)
        && [a.chance_permille, a.ask_up_permille, a.think_more_permille]
            .into_iter()
            .flatten()
            .all(|p| p <= 1000)
        && (a.answer == DecisionAnswer::Abstain || a.chance_permille.is_some())
}

impl Reader for WalkReader<'_> {
    fn takes(&self, rung: Rung, question: &DecisionQuestion) -> bool {
        rung == Rung::Rule || self.seat.takes(rung, question)
    }

    fn may_start(&self) -> bool {
        self.deadline.is_none_or(|due| Instant::now() < due)
    }

    fn read(&mut self, rung: Rung, question: &DecisionQuestion) -> Read {
        if !self.may_start() {
            return Read::NotStarted;
        }
        if rung == Rung::Rule {
            return rung_read::read_rules(&self.rules, question, self.about);
        }
        let read = self
            .seat
            .try_read(rung, question, self.about, &self.context);
        if !self.may_start() {
            let pin = match read {
                Read::Answer(a) => Some(a.pin),
                Read::TokenCap { pin } => Some(pin),
                Read::Cut { pin } | Read::Errored { pin } => pin,
                Read::NotStarted => None,
            };
            return Read::Cut { pin };
        }
        match read {
            Read::Answer(a) if !valid(rung, question, &a) => Read::Errored { pin: Some(a.pin) },
            other => other,
        }
    }
}

pub struct HomeDecisionModel {
    seat: Option<Arc<dyn DecisionSeat>>,
}

impl HomeDecisionModel {
    pub fn new(seat: Arc<dyn DecisionSeat>) -> Self {
        Self { seat: Some(seat) }
    }

    pub fn empty() -> Self {
        Self { seat: None }
    }

    pub fn from_host() -> Self {
        SEAT.get().cloned().map_or_else(Self::empty, Self::new)
    }
}

pub fn configure_ports(ports: &mut core_gate::Ports) {
    ports
        .sure_model
        .get_or_insert_with(|| Arc::new(HomeDecisionModel::from_host()));
}

impl DecisionModel for HomeDecisionModel {
    fn answer(&self, question: &TypedQuestion) -> TypedAnswer {
        let Some(seat) = self.seat.as_deref() else {
            return TypedAnswer::Abstain;
        };
        let input = TypedInput {
            asks: question.asks.as_str(),
            about: question.about,
            context: &question
                .context
                .iter()
                .map(Name::as_str)
                .collect::<Vec<_>>(),
            labels: &question.labels.iter().map(Name::as_str).collect::<Vec<_>>(),
        };
        let mut reader = WalkReader {
            seat,
            deadline: seat.deadline(),
            rules: seat.rules(),
            about: input.about,
            context: question.context.iter().map(ToString::to_string).collect(),
        };
        let (answer, _) =
            sureness::decide_typed(&input, &seat.rungs(), &seat.policy(), &mut reader);
        if let Some((chosen, chance_permille)) = answer
            && let Some(label) = question
                .labels
                .iter()
                .find(|label| label.as_str() == chosen)
        {
            TypedAnswer::Label {
                label: label.clone(),
                chance_permille,
            }
        } else {
            TypedAnswer::Abstain
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_gate::host::decision_labels::{ASK, ASK_UP, GO};
    use pack_typed_judgments::values::ProviderPin;
    use proofs_host::models::id;

    fn question() -> TypedQuestion {
        TypedQuestion {
            asks: ASK_UP,
            about: id("act"),
            context: vec![Name::new("work")],
            labels: vec![GO, ASK],
        }
    }

    struct Scorer {
        answer: RungAnswer,
        deadline: Option<Instant>,
    }

    impl DecisionSeat for Scorer {
        fn deadline(&self) -> Option<Instant> {
            self.deadline
        }

        fn takes(&self, rung: Rung, _: &DecisionQuestion) -> bool {
            rung == Rung::DecisionWire
        }

        fn try_read(&self, _: Rung, _: &DecisionQuestion, about: Id, context: &[String]) -> Read {
            assert_eq!(about, id("act"));
            assert_eq!(context, ["work"]);
            Read::Answer(self.answer.clone())
        }
    }

    fn sure() -> RungAnswer {
        RungAnswer {
            answer: DecisionAnswer::Noul(true),
            chance_permille: Some(990),
            pin: ProviderPin {
                rung: Rung::DecisionWire,
                model: "scorer".into(),
                version: "1".into(),
            },
            think_more_permille: None,
            ask_up_permille: None,
        }
    }

    #[test]
    fn b4_decision_model_configure_ports_installs_fail_closed_default_and_preserves_custom() {
        let mut ports = core_gate::Ports::default();
        configure_ports(&mut ports);
        let q = question();
        assert_eq!(
            ports.sure_model.as_ref().unwrap().answer(&q),
            TypedAnswer::Abstain
        );

        let seat = Scorer {
            answer: sure(),
            deadline: None,
        };
        ports.sure_model = Some(Arc::new(HomeDecisionModel::new(Arc::new(seat))));
        configure_ports(&mut ports);
        assert_eq!(
            ports.sure_model.unwrap().answer(&q),
            TypedAnswer::Label {
                label: GO,
                chance_permille: 990
            }
        );
    }

    #[test]
    fn b4_decision_model_rejects_bad_rung_pin_out_of_range_chance_and_expired_deadline() {
        let answer = |answer, deadline| {
            HomeDecisionModel::new(Arc::new(Scorer { answer, deadline })).answer(&question())
        };
        let mut wrong = sure();
        wrong.pin.rung = Rung::Head;
        for bad in [
            wrong,
            RungAnswer {
                chance_permille: Some(1001),
                ..sure()
            },
            RungAnswer {
                chance_permille: None,
                ..sure()
            },
            RungAnswer {
                think_more_permille: Some(1001),
                ..sure()
            },
            RungAnswer {
                ask_up_permille: Some(1001),
                ..sure()
            },
            RungAnswer {
                answer: DecisionAnswer::Choice(GO.to_string()),
                ..sure()
            },
        ] {
            assert_eq!(answer(bad, None), TypedAnswer::Abstain);
        }
        assert_eq!(answer(sure(), Some(Instant::now())), TypedAnswer::Abstain);
    }
}
