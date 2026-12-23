//! The forms of a labelled answer: how a judgment was returned and by which rung, the label a fact gave it, and
//! `standq.labels`, the read of labels the fit of a judgment asks `standing-questions`. Every other crate that sends
//! or reads one names this crate: `pack-typed-judgments` is the publisher, and no other crate spells a type of it.
//! Postcard, the fields and the cases in the order written here. `standq.labels` is `pack-standing-questions`': that
//! pack publishes its forms here, beside the pack that asks for them.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-typed-judgments` keeps are in [`kinds`]: a pack that hears or reads one names the constant.
//! To name a kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Place;
use serde::{Deserialize, Serialize};

/// The kind of row `typed-judgments` keeps, and the table of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A fitted map from raw chance to fitted chance for one question, version, answer route, model and policy
    /// revision. Derived from labelled answers; it keeps numbers only (no label's text, no answer's words, no key
    /// of a row it was fitted on).
    pub const FIT: Name = Name::new("judge.fit");
    pub const TABLE_FIT: Name = FIT;
}

/// A rung of the walk, in the order of the walk. The old rung of people is not carried: the pack abstains and the
/// core asks (brief section 3, DROP).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Rung {
    /// A rule row answers by question name and version.
    Rule,
    /// A head trained for the question (`judge.head`).
    Head,
    /// The decision model on its wire (old `SystemOne`).
    DecisionWire,
    /// A served typed-decision model a unit in the band moves to.
    Precision,
    /// The house model in decision-read mode (old `Escalation`).
    LabelRead,
    /// The large model (old `Big`).
    Large,
}

/// How an answer was returned (old `DecisionRoute`, the people's routes dropped).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum AnswerRoute {
    /// The first answer stood.
    Direct { rung: Rung },
    /// The answer of the one step up stood.
    SteppedUp { rung: Rung },
    /// The step up did not finish; the first answer stood.
    StepUnfinished { rung: Rung },
    /// A wide choice answered by a tournament.
    Selection { rung: Rung },
    /// The rule rung answered.
    Rule,
}

/// One answer labelled by one fact, or by silence: the row of `standq.label` that `standing-questions` keeps, and what
/// the fit reads of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelledAnswer {
    /// The question's name (a standing question's: `standq.question.<id>`).
    pub question: String,
    pub version: u32,
    /// The answer's row (the case the split joins on); never stored in a fit.
    pub answer: Id,
    /// The fact that labelled it; the answer itself when labelled by silence.
    pub fact: Id,
    /// The label: the answer held (or, for yes/no, the outcome was yes).
    pub label: bool,
    /// The label's weight in thousandths.
    pub weight_permille: u16,
    /// The raw chance the answer was given at, in thousandths, and how it was returned.
    pub chance_permille: u16,
    pub route: AnswerRoute,
    /// The fingerprint of the model pins that answered.
    pub model: Id,
    /// The decision policy's revision.
    pub policy: u32,
    /// The answer as given (yes/no: P(yes) is the chance; any other answer: the chance it holds).
    pub yes_no: Option<bool>,
}

/// `standq.labels`: the labelled answers of one question (and one version, or every version), after a cursor. `question`
/// `None`: every question the caller may read, as the fit asks page by page.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelsAsked {
    pub question: Option<String>,
    pub version: Option<u32>,
    /// The `next` of the page before; `None` for the first page.
    pub after: Option<Vec<u8>>,
}

/// One label row with the place it sits at; `None` for a row that did not read as its form.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlacedLabel {
    pub place: Place,
    pub label: Option<LabelledAnswer>,
}

/// `standq.labels`' answer: one page, in key order; `next` is the cursor of the page after, `None` at the end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LabelsShown {
    pub labels: Vec<PlacedLabel>,
    pub next: Option<Vec<u8>>,
}

/// The names of the rungs, as the values of the list `judge.rungs` spell them.
pub mod rungs {
    pub const RULE: &str = "judge.rung.rule";
    pub const HEAD: &str = "judge.rung.head";
    pub const DECISION_WIRE: &str = "judge.rung.decision_wire";
    pub const PRECISION: &str = "judge.rung.precision";
    pub const LABEL_READ: &str = "judge.rung.label_read";
    pub const LARGE: &str = "judge.rung.large";
}

impl Rung {
    pub const ALL: [Rung; 6] = [
        Rung::Rule,
        Rung::Head,
        Rung::DecisionWire,
        Rung::Precision,
        Rung::LabelRead,
        Rung::Large,
    ];

    /// The rung's name as the list `judge.rungs` spells it.
    pub fn name(self) -> &'static str {
        match self {
            Rung::Rule => rungs::RULE,
            Rung::Head => rungs::HEAD,
            Rung::DecisionWire => rungs::DECISION_WIRE,
            Rung::Precision => rungs::PRECISION,
            Rung::LabelRead => rungs::LABEL_READ,
            Rung::Large => rungs::LARGE,
        }
    }

    pub fn from_name(name: &str) -> Option<Rung> {
        Rung::ALL.into_iter().find(|r| r.name() == name)
    }

    /// Whether it is a model rung (all but the rule).
    pub fn is_model(self) -> bool {
        self != Rung::Rule
    }
}
