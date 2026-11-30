//! The two ports Check-in declares and works without (DESIGN.md 4.3 item 14; step 2, 4.4): the
//! model that says sure or unsure, and the notifier. And the one path of a typed decision by a
//! model (ARCH-0076), kept to the type of the question and of the answer.
//!
//! Nothing here is called below the Gate: the Gate puts the question to the model and hands the
//! answer to [`crate::decide`] as a value; the Gate drains the notices owed and hands each to the
//! notifier (step 2, 4.1 rule 3).

use crate::act::{Act, Actor};
use crate::ask::AskId;
use core_base::fingerprint::Id;
use core_people::PersonId;
use core_base::register::Name;
use serde::{Deserialize, Serialize};

/// The labels of the sureness question ("ask up?", ARCH-0076 `#ask-a-person` Q3).
pub mod labels {
    use core_base::register::Name;
    /// The declared kind of the one question Check-in puts to a model.
    pub const ASK_UP: Name = Name::new("checkin.question.ask_up");
    pub const GO: Name = Name::new("checkin.label.go");
    pub const ASK: Name = Name::new("checkin.label.ask");
}

/// A typed question to a model: its declared kind, what it is about (the digest of the frozen
/// input), and the labels it may answer with. The model reads the act through the asker's access
/// only; the question carries no content.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypedQuestion {
    pub asks: Name,
    pub about: Id,
    /// The act class, the actor and the effects reached, as names the model can weigh.
    pub context: Vec<Name>,
    pub labels: Vec<Name>,
}

/// A typed answer: one label with a calibrated chance in thousandths, or no answer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TypedAnswer {
    Label { label: Name, chance_permille: u16 },
    /// No answer, an error, a refusal: for the sureness question this is unsure, which asks.
    Abstain,
}

/// The port of a model that answers typed questions. Its empty state abstains.
pub trait DecisionModel {
    fn answer(&self, question: &TypedQuestion) -> TypedAnswer;
}

/// The empty model: no pack fills the slot, so every question is answered with no answer.
pub struct NoDecisionModel;

impl DecisionModel for NoDecisionModel {
    fn answer(&self, _: &TypedQuestion) -> TypedAnswer {
        TypedAnswer::Abstain
    }
}

/// What the model's answer means for an ask: it only chooses between go and ask; it never grants.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sureness {
    Sure,
    Unsure,
}

/// The sureness question for one act.
pub fn sureness_question(act: &Act, actor: &Actor) -> TypedQuestion {
    let mut context = vec![act.class.clone()];
    context.extend(actor.role.iter().cloned());
    context.extend(act.reaches.iter().cloned());
    TypedQuestion { asks: labels::ASK_UP, about: act.effect, context, labels: vec![labels::GO, labels::ASK] }
}

/// Reads a model's answer: sure only for the label "go" at or above the class's threshold. "Below
/// the threshold, on an error or with no answer, the check is unsure and the ask goes up"
/// (ARCH-0082 `#check-in-sureness`).
pub fn sureness(answer: &TypedAnswer, sure_at_permille: u16) -> Sureness {
    match answer {
        TypedAnswer::Label { label, chance_permille } if *label == labels::GO && *chance_permille >= sure_at_permille => {
            Sureness::Sure
        }
        _ => Sureness::Unsure,
    }
}

/// One notice of an ask to the people of its rung (a card, a message: the notifier's form).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    pub ask: AskId,
    pub to: Vec<PersonId>,
    pub rung: u32,
    pub class: Name,
    pub effect: Id,
    /// "held": the ladder was used up and the act holds; the card explains the hold.
    pub held: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Sent,
    NotSent,
}

/// The port that carries a notice to people. Its empty state sends nothing; then a host lists the
/// open asks ([`crate::open_asks`]) and takes the answer with its proof.
pub trait Notifier {
    fn send(&self, notice: &Notice) -> Delivery;
}

pub struct NoNotifier;

impl Notifier for NoNotifier {
    fn send(&self, _: &Notice) -> Delivery {
        Delivery::NotSent
    }
}
