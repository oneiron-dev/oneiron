// PORTED FROM crates/oneiron/src/team/spawn_need.rs @ fc850abbb26
//! What a caller says when it asks for work, and the door every plan runs first: the need, its care, its notes,
//! and its seeded or pinned model, width, pattern and budget (also `crates/oneiron-records/src/team/spawn_override.rs`);
//! the refusals of the planner; and a lead's need made from its task (`crates/oneiron/src/agent_dispatch/leader_planner.rs`).

use serde::{Deserialize, Serialize};

use crate::team_shape::CoordinationPattern;

/// The longest need and notes the planner reads: a ceiling that keeps the process alive, no policy.
pub const NEED_TEXT_BYTES_MAX: usize = 1 << 20;

/// One field as the caller set it: a seed is where the planner starts, worth `weight_runs`; a pin is fixed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum SpawnOverride<T> {
    Seed { value: T, weight_runs: f64 },
    Pin { value: T },
}

impl<T> SpawnOverride<T> {
    #[must_use]
    pub const fn value(&self) -> &T {
        match self {
            Self::Seed { value, .. } | Self::Pin { value } => value,
        }
    }

    #[must_use]
    pub const fn is_pin(&self) -> bool {
        matches!(self, Self::Pin { .. })
    }

    /// The prior weight in runs; a pin is a seed of infinite weight.
    #[must_use]
    pub fn weight_runs(&self) -> f64 {
        match self {
            Self::Seed { weight_runs, .. } => *weight_runs,
            Self::Pin { .. } => f64::INFINITY,
        }
    }
}

/// How much a caller cares: the five words vendors use for reasoning effort.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CareLevel {
    Light,
    Medium,
    High,
    #[serde(rename = "xhigh")]
    XHigh,
    Max,
}

impl CareLevel {
    pub const ALL: [Self; 5] = [Self::Light, Self::Medium, Self::High, Self::XHigh, Self::Max];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
        }
    }

    /// The level a word names, case and outer blanks ignored.
    #[must_use]
    pub fn from_token(token: &str) -> Option<Self> {
        let token = token.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|care| care.as_str() == token)
    }

    /// The reasoning effort one call at this care runs: the effort ladder tops out at `xhigh`, so `max` care
    /// spends its extra care on the team's shape and budget instead.
    #[must_use]
    pub const fn reasoning_effort(self) -> &'static str {
        match self {
            Self::Light => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh | Self::Max => "xhigh",
        }
    }
}

/// One rung of the planner's ladder: cheap rungs take the easy cases; the strong one xhigh or max care and big plans.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlannerRung {
    CheapClassifier,
    SmallThinking,
    Strong,
}

impl PlannerRung {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CheapClassifier => "cheap_classifier",
            Self::SmallThinking => "small_thinking",
            Self::Strong => "strong",
        }
    }
}

/// What a caller says when it asks for work: the need, and optional care, notes and seeded or pinned model, width,
/// pattern and budget (in the line's unit), with the node of its one task type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpawnNeed {
    pub need: String,
    pub care: Option<CareLevel>,
    pub notes: Option<String>,
    /// The node of the task type placed for this need; required.
    pub type_node: String,
    pub model: Option<SpawnOverride<String>>,
    pub width: Option<SpawnOverride<u32>>,
    pub pattern: Option<SpawnOverride<CoordinationPattern>>,
    pub budget_cap_units: Option<SpawnOverride<u64>>,
}

/// Why a need or a plan was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlanRefusal {
    NeedRequired,
    NeedTooLong,
    TypeStampMissing,
    WidthZero,
    BudgetZero,
    PinnedWidthOutsidePattern,
    SeedWeightNotPositive,
    NoModels,
    ModelPinUnavailable(String),
    NoSoloRateForSeat,
    NoCardReadForSeat,
    NoShapeForPins,
    TooManyCandidates,
    PlanWidthOutsidePattern,
    TeamWithoutPatternSkill,
    EnvelopeMiscounted,
    PinOverridden,
}

impl PlanRefusal {
    /// The old refusal's words, kept for the plan's receipt.
    #[must_use]
    pub const fn reason(&self) -> &'static str {
        match self {
            Self::NeedRequired => "spawn need is required",
            Self::NeedTooLong => "spawn need and notes are longer than the planner reads",
            Self::TypeStampMissing => "spawn type stamp must name a node",
            Self::WidthZero => "spawn width must be at least 1",
            Self::BudgetZero => "a spawn budget is more than zero units",
            Self::PinnedWidthOutsidePattern => "pinned spawn width does not fit the pinned pattern",
            Self::SeedWeightNotPositive => "spawn seed weight must be positive",
            Self::NoModels => "planner has no available models",
            Self::ModelPinUnavailable(_) => "no seat carries the pinned model",
            Self::NoSoloRateForSeat => "planner evidence has no solo rate for a seat",
            Self::NoCardReadForSeat => "planner card has no read for a seat",
            Self::NoShapeForPins => "no bound pattern skill can run the pinned spawn shape",
            Self::TooManyCandidates => "more candidate shapes than the planner quotes",
            Self::PlanWidthOutsidePattern => "plan width does not fit its pattern",
            Self::TeamWithoutPatternSkill => "a team plan runs a pattern skill; solo runs none",
            Self::EnvelopeMiscounted => "plan envelope must count its agents",
            Self::PinOverridden => "a plan never overrides a pinned spawn field",
        }
    }
}

impl SpawnNeed {
    #[must_use]
    pub fn new(need: impl Into<String>, type_node: impl Into<String>) -> Self {
        Self {
            need: need.into(),
            care: None,
            notes: None,
            type_node: type_node.into(),
            model: None,
            width: None,
            pattern: None,
            budget_cap_units: None,
        }
    }

    /// The door every plan runs first: a non-blank need within the ceiling, a type node, a width of at least one,
    /// a budget of at least one unit, pins that agree, and every seed weight a positive finite run count.
    ///
    /// # Errors
    ///
    /// The first rule broken, in that order.
    pub fn validate(&self) -> Result<(), PlanRefusal> {
        if self.need.trim().is_empty() {
            return Err(PlanRefusal::NeedRequired);
        }
        if self.need.len().saturating_add(self.notes.as_ref().map_or(0, String::len)) > NEED_TEXT_BYTES_MAX {
            return Err(PlanRefusal::NeedTooLong);
        }
        if self.type_node.is_empty() {
            return Err(PlanRefusal::TypeStampMissing);
        }
        if self.width.as_ref().is_some_and(|width| *width.value() == 0) {
            return Err(PlanRefusal::WidthZero);
        }
        if self.budget_cap_units.as_ref().is_some_and(|budget| *budget.value() == 0) {
            return Err(PlanRefusal::BudgetZero);
        }
        if let (Some(pattern), Some(width)) = (self.pinned_pattern(), self.pinned_width())
            && !pattern.admits_width(width)
        {
            return Err(PlanRefusal::PinnedWidthOutsidePattern);
        }
        let weights = [
            self.model.as_ref().map(SpawnOverride::weight_runs),
            self.width.as_ref().map(SpawnOverride::weight_runs),
            self.pattern.as_ref().map(SpawnOverride::weight_runs),
            self.budget_cap_units.as_ref().map(SpawnOverride::weight_runs),
        ];
        if weights.into_iter().flatten().any(|w| w != f64::INFINITY && (!w.is_finite() || w <= 0.0)) {
            return Err(PlanRefusal::SeedWeightNotPositive);
        }
        Ok(())
    }

    #[must_use]
    pub fn pinned_model(&self) -> Option<&String> {
        self.model.as_ref().filter(|o| o.is_pin()).map(SpawnOverride::value)
    }

    #[must_use]
    pub fn pinned_width(&self) -> Option<u32> {
        self.width.as_ref().filter(|o| o.is_pin()).map(|o| *o.value())
    }

    #[must_use]
    pub fn pinned_pattern(&self) -> Option<CoordinationPattern> {
        self.pattern.as_ref().filter(|o| o.is_pin()).map(|o| *o.value())
    }
}

/// The pins a lead's task brief may carry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeaderPins {
    pub model: Option<String>,
    pub width: Option<u32>,
    pub pattern: Option<String>,
    pub budget: Option<u64>,
}

/// What a lead's task says, as the spine read it from the task and its brief.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LeaderTask {
    pub intent_need: Option<String>,
    pub objective: Option<String>,
    pub label: Option<String>,
    pub type_node: String,
    pub care: Option<CareLevel>,
    pub notes: Vec<String>,
    pub pins: LeaderPins,
}

/// Why a lead's need could not be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeaderNeedRefusal {
    NoNeed,
    UnknownPattern,
    Need(PlanRefusal),
}

/// A lead's need from its task (`agent_dispatch/leader_planner.rs`): the brief's need, else its objective, else the
/// task's label, none blank; its care and notes (joined by `; `, kept when not blank); its pins as pins; then the
/// need's door.
///
/// # Errors
///
/// No need, a pinned pattern word that names none, or the need's door.
pub fn need_from_leader_task(task: &LeaderTask) -> Result<SpawnNeed, LeaderNeedRefusal> {
    let text = [&task.intent_need, &task.objective, &task.label]
        .into_iter()
        .flatten()
        .find(|text| !text.trim().is_empty())
        .ok_or(LeaderNeedRefusal::NoNeed)?;
    let mut need = SpawnNeed::new(text.clone(), task.type_node.clone());
    need.care = task.care;
    let notes = task.notes.join("; ");
    if !notes.trim().is_empty() {
        need.notes = Some(notes);
    }
    need.model = task.pins.model.clone().map(|value| SpawnOverride::Pin { value });
    need.width = task.pins.width.map(|value| SpawnOverride::Pin { value });
    if let Some(pattern) = &task.pins.pattern {
        let value = CoordinationPattern::from_token(pattern).ok_or(LeaderNeedRefusal::UnknownPattern)?;
        need.pattern = Some(SpawnOverride::Pin { value });
    }
    need.budget_cap_units = task.pins.budget.map(|value| SpawnOverride::Pin { value });
    need.validate().map_err(LeaderNeedRefusal::Need)?;
    Ok(need)
}
