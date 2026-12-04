// PORTED FROM crates/oneiron-skill-attribution/src/types.rs @ fc850abbb26
//! The six labels an outcome's share is credited to, the two lanes that judge, one hunk's answer, the split a
//! judgment carries, and the routing facts of an attempt. Values only: the stored rows are the spine's.

use serde::{Deserialize, Serialize};

/// The six labels (design, "Attribution of outcomes", section 1). One taxonomy for both lanes: a failed try and an
/// amended piece of work ask the same question about different evidence.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeLabel {
    /// The skill's content was wrong.
    SkillDefect,
    /// The agent did not do what the skill said.
    ExecutionLapse,
    /// The skill lacked the content the work needed.
    Discovery,
    /// A fact outside the work moved under it.
    Environment,
    /// The work was not wrong; the person wanted it otherwise. Only an amendment can show it.
    PreferenceShift,
    /// No label fits, or none is held with enough confidence.
    Unclear,
}

impl OutcomeLabel {
    /// Every label, in the order a split lists its shares.
    pub const ALL: [Self; 6] = [
        Self::SkillDefect,
        Self::ExecutionLapse,
        Self::Discovery,
        Self::Environment,
        Self::PreferenceShift,
        Self::Unclear,
    ];

    /// The label's word, as stored and as the judge's options name it.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::SkillDefect => "skill_defect",
            Self::ExecutionLapse => "execution_lapse",
            Self::Discovery => "discovery",
            Self::Environment => "environment",
            Self::PreferenceShift => "preference_shift",
            Self::Unclear => "unclear",
        }
    }

    /// The label a word names; `None` for any other word.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|label| label.word() == word)
    }

    /// Whether `lane` admits this label: a failed try is wrong by construction, so it never shows a preference.
    #[must_use]
    pub const fn admitted_in(self, lane: JudgedLane) -> bool {
        !matches!((self, lane), (Self::PreferenceShift, JudgedLane::Attempt))
    }

    /// Whether a share of this label proposes the missing piece of a skill.
    #[must_use]
    pub const fn proposes_skill_edit(self) -> bool {
        matches!(self, Self::Discovery)
    }

    /// The position of this label in [`OutcomeLabel::ALL`].
    #[must_use]
    pub const fn slot(self) -> usize {
        match self {
            Self::SkillDefect => 0,
            Self::ExecutionLapse => 1,
            Self::Discovery => 2,
            Self::Environment => 3,
            Self::PreferenceShift => 4,
            Self::Unclear => 5,
        }
    }

    /// Who a share of this label charges. Three labels charge nobody: the surroundings blame no one, an unclear
    /// share waits for a person, and a changed preference becomes a proposal, not a charge.
    #[must_use]
    pub const fn charged(self) -> Charged {
        match self {
            Self::ExecutionLapse => Charged::Agent,
            Self::SkillDefect | Self::Discovery => Charged::Skill,
            Self::Environment | Self::PreferenceShift | Self::Unclear => Charged::Nobody,
        }
    }

    /// Whether a share of this label charges an edit cost to its subject: the agent for a lapse, the skill for a
    /// defect. A discovery charges nothing: the skill never claimed the missing content, and its consequence is the
    /// proposal of an edit.
    #[must_use]
    pub const fn charges_edit_cost(self) -> bool {
        matches!(self, Self::ExecutionLapse | Self::SkillDefect)
    }
}

/// Who a label's share charges.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Charged {
    /// The agent whose work it was.
    Agent,
    /// The skill the work rode, when it rode one.
    Skill,
    /// No one.
    Nobody,
}

/// The two lanes that judge through the one split path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JudgedLane {
    /// A try that ended.
    Attempt,
    /// A piece of work a person amended or rejected.
    Amendment,
}

impl JudgedLane {
    /// The lane's word.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Attempt => "attempt",
            Self::Amendment => "amendment",
        }
    }

    /// The lane a word names.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        match word {
            "attempt" => Some(Self::Attempt),
            "amendment" => Some(Self::Amendment),
            _ => None,
        }
    }
}

/// One changed region as the judge answered it: a label, the judge's confidence in `0..=1`, and why, which a doubt
/// must say.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HunkAnswer {
    pub label: OutcomeLabel,
    pub confidence: f32,
    pub note: Option<String>,
}

impl HunkAnswer {
    /// A label held with full confidence: a settled cause, or the rule tier.
    #[must_use]
    pub const fn certain(label: OutcomeLabel) -> Self {
        Self { label, confidence: 1.0, note: None }
    }

    /// A label held with `confidence`.
    #[must_use]
    pub const fn with_confidence(label: OutcomeLabel, confidence: f32) -> Self {
        Self { label, confidence, note: None }
    }

    /// The same answer, with why.
    #[must_use]
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = Some(note.into());
        self
    }
}

/// One label's share of an outcome, in `0..=1`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LabelShare {
    pub label: OutcomeLabel,
    pub share: f32,
}

/// Why a region landed `unclear`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UnclearReason {
    /// The judge said no label fits.
    NoLabelFits,
    /// The judge's confidence was under the floor, or not a number.
    BelowFloor,
    /// The judge named a label its lane does not admit.
    OutsideLane,
}

impl UnclearReason {
    /// The reason's word.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::NoLabelFits => "no_label_fits",
            Self::BelowFloor => "below_floor",
            Self::OutsideLane => "outside_lane",
        }
    }

    /// The reason a word names.
    #[must_use]
    pub fn from_word(word: &str) -> Option<Self> {
        [Self::NoLabelFits, Self::BelowFloor, Self::OutsideLane]
            .into_iter()
            .find(|reason| reason.word() == word)
    }
}

/// One region held as unclear: why, the label the judge leaned to, its confidence, the region's share and the note.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnclearNote {
    pub reason: UnclearReason,
    pub leaning: Option<OutcomeLabel>,
    pub confidence: f32,
    pub share: f32,
    pub note: Option<String>,
}

/// One outcome's split: the shares over the labels (only labels with a share, in [`OutcomeLabel::ALL`] order,
/// summing to one), a note for each region held unclear, and each region's label in text order.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct LabelSplit {
    pub shares: Vec<LabelShare>,
    pub unclear: Vec<UnclearNote>,
    pub regions: Vec<OutcomeLabel>,
}

impl LabelSplit {
    /// The share `label` holds, `0` when it holds none.
    #[must_use]
    pub fn share_of(&self, label: OutcomeLabel) -> f32 {
        self.shares.iter().find(|share| share.label == label).map_or(0.0, |share| share.share)
    }

    /// The one label, when a single label holds the whole outcome.
    #[must_use]
    pub fn sole(&self) -> Option<OutcomeLabel> {
        match self.shares.as_slice() {
            [only] => Some(only.label),
            _ => None,
        }
    }

    /// Whether every share is `unclear`: nothing of this outcome may be acted on until a person answers.
    #[must_use]
    pub fn held(&self) -> bool {
        self.shares.iter().all(|share| share.label == OutcomeLabel::Unclear)
    }
}

/// How a try ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TryEnded {
    Succeeded,
    Failed,
}

/// Whether the agent followed the skill it loaded, as the stored sources show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FollowedState {
    Followed,
    Partly,
    Ignored,
    /// It departed from the skill and said why; the cause, when one is resolved.
    DeviatedWithReason { reason: String, cause: Option<DeviationCause> },
}

/// The resolved cause of a departure from a skill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviationCause {
    IncorrectInstruction,
    MissingInstruction,
    ExecutorError,
}

/// The facts of one ended try the rule tier routes on. Every `None` is unsettled: the rule tier abstains on it
/// rather than guess.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RoutingFacts {
    pub ended: Option<TryEnded>,
    pub has_skill: bool,
    pub followed_skill: Option<bool>,
    pub followed_state: Option<FollowedState>,
    pub skill_covered_step: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The stored words are the old ones, each label reads back from its word, and each label charges only its own
    /// target: a changed preference, the surroundings and an unclear share charge no one.
    #[test]
    fn each_label_reads_back_from_its_word_and_charges_only_its_own_target() {
        let words: Vec<&str> = OutcomeLabel::ALL.iter().map(|l| l.word()).collect();
        assert_eq!(words, ["skill_defect", "execution_lapse", "discovery", "environment", "preference_shift", "unclear"]);
        for (slot, label) in OutcomeLabel::ALL.into_iter().enumerate() {
            assert_eq!(OutcomeLabel::from_word(label.word()), Some(label));
            assert_eq!(label.slot(), slot);
        }
        assert_eq!(OutcomeLabel::PreferenceShift.charged(), Charged::Nobody);
        assert_eq!(OutcomeLabel::ExecutionLapse.charged(), Charged::Agent);
        assert_eq!(OutcomeLabel::Discovery.charged(), Charged::Skill);
        assert!(!OutcomeLabel::Discovery.charges_edit_cost() && OutcomeLabel::Discovery.proposes_skill_edit());
        assert!(!OutcomeLabel::PreferenceShift.admitted_in(JudgedLane::Attempt));
        assert_eq!(UnclearReason::from_word("outside_lane"), Some(UnclearReason::OutsideLane));
        assert_eq!(JudgedLane::from_word("amendment"), Some(JudgedLane::Amendment));
    }
}
