//! The value types of a typed question and its answer (COPY of the old engine's
//! `crates/oneiron-store/src/model_decision/types.rs`, imports changed). What the core already has is used and not
//! copied: the question Check-in puts to the port `checkin.sure_model` and its answer are the core's (need G1/G9: not
//! reachable from `core-pack-api` yet, see `CORE-CHANGE-REQUESTS.md`). Dropped with their rows: the rung of people
//! (`Human`), the owner's dial (bands are Settings), the person's changed answer and the host's rule references.

use serde::{Deserialize, Serialize};

/// A rung of the walk, in the order of the walk. The old rung of people is not carried: the pack abstains and the
/// core asks (brief section 3, DROP).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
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

impl Rung {
    pub const ALL: [Rung; 6] = [Rung::Rule, Rung::Head, Rung::DecisionWire, Rung::Precision, Rung::LabelRead, Rung::Large];

    /// The rung's name as the list `judge.rungs` spells it.
    pub fn name(self) -> &'static str {
        use crate::rungs::*;
        match self {
            Rung::Rule => RULE,
            Rung::Head => HEAD,
            Rung::DecisionWire => DECISION_WIRE,
            Rung::Precision => PRECISION,
            Rung::LabelRead => LABEL_READ,
            Rung::Large => LARGE,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DecisionClass {
    Retrieval,
    Contradiction,
    Triage,
    Judgment,
    UsefulUpstream,
    Preference,
    Provenance,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AnswerContract {
    /// Yes or no, with P(yes).
    Noul,
    /// One of `options`.
    Choice { options: Vec<String> },
    /// One number from `min` to `max` (both included, `min` below `max`).
    Score { min: f64, max: f64 },
    /// Where the target sits in an image the call carries: one box, or none when absent.
    Box,
    /// Where the target sits as one point, or none when absent.
    Point,
}

/// The most bytes of one option of a choice (old `AnswerContract::validate`).
pub const OPTION_MAX_BYTES: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invalid {
    ChoiceOptions,
    ScoreRange,
    Question,
    ProvenanceNotModelDecided,
}

impl AnswerContract {
    pub fn validate(&self) -> Result<(), Invalid> {
        match self {
            Self::Choice { options }
                if options.is_empty()
                    || options.iter().any(|s| s.is_empty() || s.len() > OPTION_MAX_BYTES)
                    || options.iter().collect::<std::collections::BTreeSet<_>>().len() != options.len() =>
            {
                Err(Invalid::ChoiceOptions)
            }
            Self::Score { min, max } if !min.is_finite() || !max.is_finite() || min >= max => Err(Invalid::ScoreRange),
            _ => Ok(()),
        }
    }

    pub fn accepts(&self, answer: &DecisionAnswer) -> bool {
        match (self, answer) {
            (_, DecisionAnswer::Abstain) | (Self::Noul, DecisionAnswer::Noul(_)) => true,
            (Self::Choice { options }, DecisionAnswer::Choice(value)) => options.contains(value),
            (Self::Score { min, max }, DecisionAnswer::Score(value)) => value.is_finite() && value >= min && value <= max,
            (Self::Box, DecisionAnswer::Box(found)) => found.is_none_or(ImageBox::is_valid),
            (Self::Point, DecisionAnswer::Point(found)) => found.is_none_or(ImagePoint::is_valid),
            _ => false,
        }
    }

    /// Whether it finds its target in an image (a Box or a Point).
    pub fn locates(&self) -> bool {
        matches!(self, Self::Box | Self::Point)
    }

    /// Its found absence: none for a Box or a Point; no other contract has one.
    pub fn absent(&self) -> Option<DecisionAnswer> {
        match self {
            Self::Box => Some(DecisionAnswer::Box(None)),
            Self::Point => Some(DecisionAnswer::Point(None)),
            Self::Noul | Self::Choice { .. } | Self::Score { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DecisionAnswer {
    Noul(bool),
    Choice(String),
    Score(f64),
    /// The target's box, or none when the target is absent: a found absence, not an abstain.
    Box(Option<ImageBox>),
    Point(Option<ImagePoint>),
    Abstain,
}

/// A box in an image, as fractions from its top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ImageBox {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

impl ImageBox {
    /// Every edge inside the image, and the edges strictly in order: a box has area.
    pub fn is_valid(self) -> bool {
        [self.top, self.bottom, self.left, self.right].iter().all(|e| e.is_finite() && (0.0..=1.0).contains(e))
            && self.top < self.bottom
            && self.left < self.right
    }

    pub fn point(self) -> ImagePoint {
        ImagePoint { x: (self.left + self.right) / 2.0, y: (self.top + self.bottom) / 2.0 }
    }
}

/// A point in an image, as fractions from its top-left corner.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ImagePoint {
    pub x: f64,
    pub y: f64,
}

impl ImagePoint {
    pub fn is_valid(self) -> bool {
        [self.x, self.y].iter().all(|c| c.is_finite() && (0.0..=1.0).contains(c))
    }
}

/// A typed question as a caller hands it: its name and version (the id is derived from them), its text, class and
/// contract. The text is bounded by `judge.question.text_max_bytes`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DecisionQuestion {
    pub name: String,
    pub version: u32,
    pub text: String,
    pub class: DecisionClass,
    pub contract: AnswerContract,
    /// Confident negative accept-type judgments require a second measurement.
    pub accept_type: bool,
}

impl DecisionQuestion {
    /// As the old `validate`, with the text bound read from its Setting.
    pub fn validate(&self, text_max_bytes: usize) -> Result<(), Invalid> {
        if self.version == 0 || self.text.trim().is_empty() || self.text.len() > text_max_bytes {
            return Err(Invalid::Question);
        }
        if self.class == DecisionClass::Provenance {
            return Err(Invalid::ProvenanceNotModelDecided);
        }
        self.contract.validate()
    }
}

/// Which rung and which model answered: every answer names it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ProviderPin {
    pub rung: Rung,
    pub model: String,
    pub version: String,
}

/// The band inside which a first answer steps up once, in thousandths (Settings hold no fraction).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionBand {
    pub low_permille: u16,
    pub high_permille: u16,
}

impl Default for DecisionBand {
    fn default() -> Self {
        Self { low_permille: 350, high_permille: 650 }
    }
}

impl DecisionBand {
    /// As the old `validate`: inside 0..=1000 and low below high.
    pub fn is_valid(self) -> bool {
        self.high_permille <= 1000 && self.low_permille < self.high_permille
    }

    pub fn contains(self, chance_permille: u16) -> bool {
        (self.low_permille..=self.high_permille).contains(&chance_permille)
    }
}

/// How a caller cut a call's state to fit `judge.state.max_bytes` (FIX 1326).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateCut {
    pub kept: u64,
    pub of: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_cut_at_bytes: Option<u64>,
}

/// What the call's deadline left on a receipt.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecisionTime {
    pub budget_ms: u64,
    pub used_ms: u64,
    pub stop: StopCause,
    /// The rung whose answer stands; none when the walk abstained.
    pub answered: Option<Rung>,
    pub reasoning: Reasoning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StopCause {
    Done,
    /// The deadline cut work the call still wanted.
    Deadline,
    ProviderFailure,
    /// The last read stopped at its provider's token cap before its answer: no answer from that read.
    TokenCap,
}

/// Whether more thinking (a stronger rung, or a second measurement) ran, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reasoning {
    NotNeeded,
    Ran(ReasoningCause),
    /// It did not start: no time was left or no rung up the list could take it.
    Skipped(ReasoningCause),
    /// It started, and the deadline or the token cap came before its answer.
    Cut(ReasoningCause),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReasoningCause {
    /// The paired "does this need more thinking?" reading reached its threshold.
    PairedHigh,
    /// The answer fell inside the band.
    SmallMargin,
    /// A confident negative on an accept-type question needs a second measurement.
    SecondMeasurement,
}

/// A yes/no reading taken with the answer ("think more?" or "ask a person?"), bound to the provider that measured it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PairedReading {
    pub provider: ProviderPin,
    pub question: String,
    pub question_version: u32,
    /// P(yes), in thousandths.
    pub chance_permille: u16,
}

impl PairedReading {
    /// Rows a rung hands in: at most one per measuring provider, each bound to one of the answer's own providers, each
    /// reading another question than the one answered, at a real version.
    pub fn rows_valid(rows: &[Self], answered: &str, providers: &[ProviderPin]) -> bool {
        rows.iter().enumerate().all(|(i, row)| {
            providers.contains(&row.provider)
                && rows[..i].iter().all(|earlier| earlier.provider != row.provider)
                && row.question != answered
                && row.question_version != 0
                && row.chance_permille <= 1000
        })
    }
}
