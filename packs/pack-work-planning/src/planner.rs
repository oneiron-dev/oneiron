// PORTED FROM crates/oneiron/src/agent_dispatch/planner.rs @ fc850abbb26
//! The planner's deterministic floor: a need becomes a plan (which pattern, how wide, which seat, what budget).
//! Every candidate is quoted and ranked by expected success per unit of spend; solo comes first when it already
//! succeeds often; a field the caller pinned is never overridden, and pins that contradict each other are invalid
//! input. The budget is an input, never a refusal: the best shape that fits is fitted, with one line on what more
//! would buy, and a plan whose pins leave nothing to fit keeps its pins and states the shortfall. Width has no count
//! cap. A ladder rung may pick among the quoted candidates (`routed`), never invent one, and the solo-first gate
//! still applies. Also ported here: the need's door and pins (`crates/oneiron/src/team/spawn_need.rs`,
//! `crates/oneiron-records/src/team/spawn_override.rs`), the measured rate and the width record
//! (`agent_dispatch/planner/measured.rs`), the budget's resolution (`agent_dispatch/planner/budget_resolution.rs`),
//! the plan's own check (`agent_dispatch/planner/receipt.rs`) and a lead's need from its task
//! (`agent_dispatch/leader_planner.rs`). A digest is an argument: the core's fingerprint, handed in by the spine.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::spend::ExpectedSpend;
use crate::team_shape::{CoordinationPattern, TEAM_SHAPE_LESSONS, TeamShape};

/// The longest candidate id kept as written; a longer one is replaced by `candidate:` and its digest.
pub const CANDIDATE_TOKEN_BYTES_MAX: usize = 256;
/// The most candidates one plan quotes: a ceiling that keeps the process alive, no policy.
pub const QUOTES_MAX: usize = 1 << 16;
/// The longest need and notes the planner reads: a ceiling that keeps the process alive, no policy.
pub const NEED_TEXT_BYTES_MAX: usize = 1 << 20;
/// The most alternatives a plan keeps beside its pick.
pub const ALTERNATIVES_KEPT: usize = 3;

/// One field as the caller set it: a seed is where the planner starts, worth `weight_runs`; a pin is fixed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
pub enum CareLevel {
    Light,
    Medium,
    High,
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

/// What the vault measured for one candidate on one seat: the mean in force, its own anchored runs (0: prior
/// only), and the weight in runs of the whole estimate (own runs plus its prior).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MeasuredRate {
    pub mean: f64,
    pub own_runs: f64,
    pub weight_runs: f64,
}

impl MeasuredRate {
    /// One width's anchored record shrunk toward this estimate: `wins` and `losses` are its outcome mass,
    /// `own_runs` the part the candidate measured itself.
    #[must_use]
    pub fn pooled(self, wins: f64, losses: f64, own_runs: f64) -> Self {
        let weight = self.weight_runs.max(0.0);
        let total = wins + losses + weight;
        if total <= 0.0 {
            return self;
        }
        Self { mean: (wins + self.mean * weight) / total, own_runs, weight_runs: total }
    }
}

/// `(wins, losses)` per width and seat model.
pub type WidthRecord = BTreeMap<u32, BTreeMap<String, (f64, f64)>>;

/// One bound pattern skill the planner may run: its revision, the shape it teaches, its "works well for" line, its
/// estimate per seat model, and its anchored outcomes per width and seat, its own and those a thin project leaf
/// borrows from the vault (mass, never own runs).
#[derive(Debug, Clone, PartialEq)]
pub struct PatternCandidate {
    pub skill: String,
    pub pattern: CoordinationPattern,
    pub works_well_for: String,
    pub rates: BTreeMap<String, MeasuredRate>,
    pub widths: WidthRecord,
    pub borrowed_widths: WidthRecord,
}

impl PatternCandidate {
    /// Every width with an anchored record, own or borrowed.
    #[must_use]
    pub fn measured_widths(&self) -> BTreeSet<u32> {
        self.widths.keys().chain(self.borrowed_widths.keys()).copied().collect()
    }

    /// `rate` pooled with the record at `width` on `model`: own outcomes count as own runs, borrowed as mass alone.
    #[must_use]
    pub fn width_rate(&self, width: u32, model: &str, rate: MeasuredRate) -> MeasuredRate {
        let own = self.widths.get(&width).and_then(|by_model| by_model.get(model));
        let borrowed = self.borrowed_widths.get(&width).and_then(|by_model| by_model.get(model));
        if own.is_none() && borrowed.is_none() {
            return rate;
        }
        let (wins, losses) = own.copied().unwrap_or_default();
        let (lent_wins, lent_losses) = borrowed.copied().unwrap_or_default();
        rate.pooled(wins + lent_wins, losses + lent_losses, wins + losses)
    }
}

/// One seat the planner may run agents on: a model, the agent definition on it, and that definition's expected
/// spend (calibrated per definition and unit, never per model).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvailableModel {
    pub model: String,
    pub agent_def: String,
    pub expected: ExpectedSpend,
}

/// The budget a plan is fitted to: the binding cap and what may be spent under it now; `None`: unmetered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanBudget {
    pub cap_units: Option<u64>,
    pub available_units: Option<u64>,
}

impl PlanBudget {
    pub const UNMETERED: Self = Self { cap_units: None, available_units: None };

    /// The most the plan may spend now; `None` when unmetered.
    #[must_use]
    pub fn spendable(self) -> Option<u64> {
        match (self.cap_units, self.available_units) {
            (Some(cap), Some(available)) => Some(cap.min(available)),
            (cap, None) => cap,
            (None, available) => available,
        }
    }

    /// This budget for a shape of `width` agents expected to spend `per_agent` each, its cap narrowed to the
    /// resolved ask; never widened.
    #[must_use]
    pub fn resolved_for(self, need: &SpawnNeed, width: u32, per_agent: ExpectedSpend) -> Self {
        match resolved_ask(need.budget_cap_units.as_ref(), width, per_agent) {
            Some(asked) => Self { cap_units: Some(self.cap_units.map_or(asked, |cap| cap.min(asked))), available_units: self.available_units },
            None => self,
        }
    }
}

/// The ask resolved for a shape: a pin's value; a seed weighed against the shape's calibrated spend, each side by
/// its weight in runs, rounded up; the seed as given with no calibrated sample.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn resolved_ask(asked: Option<&SpawnOverride<u64>>, width: u32, per_agent: ExpectedSpend) -> Option<u64> {
    let (seed, weight_runs) = match asked? {
        SpawnOverride::Pin { value } => return Some(*value),
        SpawnOverride::Seed { value, weight_runs } => (*value, *weight_runs),
    };
    let samples = match per_agent.basis {
        crate::spend::SpendBasis::Calibrated => per_agent.samples,
        crate::spend::SpendBasis::Prior => 0,
    };
    if samples == 0 {
        return Some(seed);
    }
    let weight = weight_runs.max(0.0);
    let learned = per_agent.units.saturating_mul(u64::from(width)) as f64;
    let samples = samples as f64;
    Some(((weight * seed as f64 + samples * learned) / (weight + samples)).ceil() as u64)
}

/// The cap a launch's carve narrows by: a pin's value; a seed's hard cap as its fitted plan states it, else the seed.
#[must_use]
pub fn resolved_budget_ask(asked: Option<&SpawnOverride<u64>>, plan: Option<&TeamPlan>) -> Option<u64> {
    match asked? {
        SpawnOverride::Pin { value } => Some(*value),
        SpawnOverride::Seed { value, .. } => plan.and_then(|plan| plan.envelope.hard_cap_units).or(Some(*value)),
    }
}

/// The cost every plan states before launch: the count of agents, the expected spend and the cap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CostEnvelope {
    pub agent_count: u32,
    pub expected_spend_units: u64,
    pub hard_cap_units: Option<u64>,
    pub available_units: Option<u64>,
    pub per_agent: ExpectedSpend,
}

impl CostEnvelope {
    #[must_use]
    pub fn for_shape(width: u32, per_agent: ExpectedSpend, budget: PlanBudget) -> Self {
        Self {
            agent_count: width,
            expected_spend_units: per_agent.units.saturating_mul(u64::from(width)),
            hard_cap_units: budget.cap_units,
            available_units: budget.available_units,
            per_agent,
        }
    }

    #[must_use]
    pub fn fits(&self, budget: PlanBudget) -> bool {
        budget.spendable().is_none_or(|most| self.expected_spend_units <= most)
    }
}

/// Everything one plan reads, gathered by the spine: one seat per model, solo's rate per seat model (the seat's own
/// reliability on the task type), every bound pattern skill, and the budget.
#[derive(Debug, Clone, PartialEq)]
pub struct PlannerEvidence {
    pub models: Vec<AvailableModel>,
    pub solo: BTreeMap<String, MeasuredRate>,
    pub patterns: Vec<PatternCandidate>,
    pub budget: PlanBudget,
}

/// One candidate quoted before anything commits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShapeQuote {
    /// Shape, width, model and pattern skill: no two candidates share one.
    pub candidate: String,
    pub shape: TeamShape,
    pub model: String,
    pub agent_def: String,
    /// `None` for solo.
    pub pattern_skill: Option<String>,
    pub expected_success_rate: f64,
    pub own_runs: f64,
    pub envelope: CostEnvelope,
    pub works_well_for: Option<String>,
}

/// The resolved plan: what will launch. Its reasoning effort is `care.reasoning_effort()`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamPlan {
    pub shape: TeamShape,
    pub model: String,
    pub agent_def: String,
    pub pattern_skill: Option<String>,
    pub care: CareLevel,
    pub envelope: CostEnvelope,
    pub rung: PlannerRung,
    /// The budget fitted the best shape down.
    pub fitted_to_budget: bool,
    /// Over what may be spent now and the pins left nothing to fit: stated, never refused.
    pub over_budget: bool,
    pub what_more_would_buy: Option<String>,
}

/// A plan, the alternatives beside it, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanChoice {
    pub plan: TeamPlan,
    pub alternatives: Vec<ShapeQuote>,
    pub why: Vec<String>,
}

/// The thresholds in force, from the Settings `plan.solo_floor`, `plan.solo_margin` (per mille) and
/// `plan.big_plan_width`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlannerThresholds {
    pub solo_success_floor: f64,
    pub solo_margin: f64,
    pub big_plan_width: u32,
}

impl PlannerThresholds {
    /// From the Settings' values; a big-plan width under one counts as one.
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    #[must_use]
    pub fn from_settings(solo_floor_per_mille: i64, solo_margin_per_mille: i64, big_plan_width: i64) -> Self {
        Self {
            solo_success_floor: solo_floor_per_mille as f64 / 1000.0,
            solo_margin: solo_margin_per_mille as f64 / 1000.0,
            big_plan_width: big_plan_width.clamp(1, i64::from(u32::MAX)) as u32,
        }
    }

    /// Today's seeds: 0.70, 0.05, 16.
    #[must_use]
    pub fn seeded() -> Self {
        Self::from_settings(700, 50, 16)
    }
}

/// The care in force: the caller's, else read from the need: urgency words give xhigh; a long text or "thorough"
/// or "careful" high; a short one light; else medium.
#[must_use]
pub fn resolve_care(need: &SpawnNeed) -> CareLevel {
    if let Some(care) = need.care {
        return care;
    }
    let text = format!("{} {}", need.need, need.notes.as_deref().unwrap_or("")).to_lowercase();
    if ["critical", "must not fail", "production", "irreversible", "legal"].iter().any(|word| text.contains(word)) {
        CareLevel::XHigh
    } else if text.len() > 280 || text.contains("thorough") || text.contains("careful") {
        CareLevel::High
    } else if text.len() < 40 {
        CareLevel::Light
    } else {
        CareLevel::Medium
    }
}

/// The rung that plans: xhigh or max care, or a candidate at the big width, climbs to the strong rung; high care or
/// more than three candidates to the small thinking one; else the cheap classifier.
#[must_use]
pub fn planner_rung_for(care: CareLevel, candidate_shapes: usize, widest_candidate: u32, thresholds: PlannerThresholds) -> PlannerRung {
    if care >= CareLevel::XHigh || widest_candidate >= thresholds.big_plan_width {
        PlannerRung::Strong
    } else if care >= CareLevel::High || candidate_shapes > 3 {
        PlannerRung::SmallThinking
    } else {
        PlannerRung::CheapClassifier
    }
}

/// The rung one set of ranked quotes plans at.
#[must_use]
pub fn planned_rung(need: &SpawnNeed, quotes: &[ShapeQuote], thresholds: PlannerThresholds) -> PlannerRung {
    let widest = quotes.iter().map(|quote| quote.shape.width).max().unwrap_or(1);
    planner_rung_for(resolve_care(need), quotes.len(), widest, thresholds)
}

/// A seeded (not pinned) value's pull: a prior bonus worth `weight_runs` against the candidate's own runs.
fn seed_bonus<T: PartialEq>(over: Option<&SpawnOverride<T>>, candidate: &T, own_runs: f64) -> f64 {
    match over {
        Some(SpawnOverride::Seed { value, weight_runs }) if value == candidate => weight_runs / (weight_runs + own_runs + 1.0),
        _ => 0.0,
    }
}

/// A candidate's id: `shape@model`, and `#skill` for a team; past [`CANDIDATE_TOKEN_BYTES_MAX`] bytes,
/// `candidate:` and `digest` of the id.
#[must_use]
pub fn candidate_token(shape: &TeamShape, model: &str, skill: Option<&str>, digest: &dyn Fn(&[u8]) -> String) -> String {
    let mut token = format!("{}@{model}", shape.token());
    if let Some(skill) = skill {
        token.push('#');
        token.push_str(skill);
    }
    if token.len() > CANDIDATE_TOKEN_BYTES_MAX {
        return format!("candidate:{}", digest(token.as_bytes()));
    }
    token
}

/// The widths a pattern is quoted at: the pinned width alone (none if the pattern cannot run it), else its floor,
/// every width its record measured, and a seeded width it can run. No width is capped.
fn candidate_widths(need: &SpawnNeed, candidate: &PatternCandidate) -> BTreeSet<u32> {
    if let Some(width) = need.pinned_width() {
        return if candidate.pattern.admits_width(width) { BTreeSet::from([width]) } else { BTreeSet::new() };
    }
    let mut widths: BTreeSet<u32> =
        candidate.measured_widths().into_iter().filter(|width| candidate.pattern.admits_width(*width)).collect();
    widths.insert(candidate.pattern.min_width());
    if let Some(SpawnOverride::Seed { value, .. }) = &need.width
        && candidate.pattern.admits_width(*value)
    {
        widths.insert(*value);
    }
    widths
}

struct QuoteOf<'a> {
    shape: TeamShape,
    seat: &'a AvailableModel,
    skill: Option<&'a str>,
    works_well_for: Option<&'a str>,
    rate: MeasuredRate,
}

fn quote(need: &SpawnNeed, of: QuoteOf<'_>, budget: PlanBudget, digest: &dyn Fn(&[u8]) -> String) -> ShapeQuote {
    let runs = of.rate.own_runs;
    let bonus = seed_bonus(need.pattern.as_ref(), &of.shape.pattern, runs)
        + seed_bonus(need.model.as_ref(), &of.seat.model, runs)
        + seed_bonus(need.width.as_ref(), &of.shape.width, runs);
    let budget = budget.resolved_for(need, of.shape.width, of.seat.expected);
    ShapeQuote {
        candidate: candidate_token(&of.shape, &of.seat.model, of.skill, digest),
        shape: of.shape,
        model: of.seat.model.clone(),
        agent_def: of.seat.agent_def.clone(),
        pattern_skill: of.skill.map(str::to_owned),
        expected_success_rate: (of.rate.mean + bonus * 0.1).clamp(0.0, 1.0),
        own_runs: runs,
        envelope: CostEnvelope::for_shape(of.shape.width, of.seat.expected, budget),
        works_well_for: of.works_well_for.map(str::to_owned),
    }
}

/// Every candidate for the need, quoted and ranked: solo on each seat, and each bound pattern skill on each seat at
/// each width it can run, filtered by the pins. Ranked by expected success per 1,000 units of spend, then the
/// narrower, then the id.
///
/// # Errors
///
/// A pinned model no seat carries (before "no seats"), no seats, a seat with no solo rate or no card read, more
/// than [`QUOTES_MAX`] candidates, or pins no candidate can run.
pub fn ranked_quotes(need: &SpawnNeed, evidence: &PlannerEvidence, digest: &dyn Fn(&[u8]) -> String) -> Result<Vec<ShapeQuote>, PlanRefusal> {
    let seatable: Vec<&AvailableModel> = match need.pinned_model() {
        Some(pinned) => vec![
            evidence.models.iter().find(|model| &model.model == pinned).ok_or_else(|| PlanRefusal::ModelPinUnavailable(pinned.clone()))?,
        ],
        None => evidence.models.iter().collect(),
    };
    if evidence.models.is_empty() {
        return Err(PlanRefusal::NoModels);
    }
    let budget = evidence.budget;
    let pinned_pattern = need.pinned_pattern();
    let mut quotes = Vec::new();
    if pinned_pattern.is_none_or(|pattern| pattern == CoordinationPattern::Solo) && need.pinned_width().is_none_or(|width| width == 1) {
        for seat in &seatable {
            let rate = evidence.solo.get(&seat.model).copied().ok_or(PlanRefusal::NoSoloRateForSeat)?;
            quotes.push(quote(need, QuoteOf { shape: TeamShape::SOLO, seat, skill: None, works_well_for: None, rate }, budget, digest));
        }
    }
    for candidate in &evidence.patterns {
        if pinned_pattern.is_some_and(|pattern| pattern != candidate.pattern) {
            continue;
        }
        for seat in &seatable {
            let rate = candidate.rates.get(&seat.model).copied().ok_or(PlanRefusal::NoCardReadForSeat)?;
            for width in candidate_widths(need, candidate) {
                if quotes.len() >= QUOTES_MAX {
                    return Err(PlanRefusal::TooManyCandidates);
                }
                let of = QuoteOf {
                    shape: TeamShape { pattern: candidate.pattern, width },
                    seat,
                    skill: Some(&candidate.skill),
                    works_well_for: Some(&candidate.works_well_for),
                    rate: candidate.width_rate(width, &seat.model, rate),
                };
                quotes.push(quote(need, of, budget, digest));
            }
        }
    }
    if quotes.is_empty() {
        return Err(PlanRefusal::NoShapeForPins);
    }
    quotes.sort_by(|a, b| {
        payoff_density(b).total_cmp(&payoff_density(a)).then_with(|| a.shape.width.cmp(&b.shape.width)).then_with(|| a.candidate.cmp(&b.candidate))
    });
    Ok(quotes)
}

/// Expected success per 1,000 units of spend: how shapes compare at equal budget.
#[allow(clippy::cast_precision_loss)]
fn payoff_density(quote: &ShapeQuote) -> f64 {
    quote.expected_success_rate * 1000.0 / quote.envelope.expected_spend_units.max(1) as f64
}

/// The best `n` (at least one) candidates, before anything commits.
///
/// # Errors
///
/// As [`plan_spawn`].
pub fn top_shapes(need: &SpawnNeed, evidence: &PlannerEvidence, n: usize, digest: &dyn Fn(&[u8]) -> String) -> Result<Vec<ShapeQuote>, PlanRefusal> {
    need.validate()?;
    let mut quotes = ranked_quotes(need, evidence, digest)?;
    quotes.truncate(n.max(1));
    Ok(quotes)
}

/// Plans one need: the need's door, the ranked quotes, then [`plan_from_quotes`] with no ladder pick.
///
/// # Errors
///
/// The need's door, [`ranked_quotes`], or the plan's own check.
pub fn plan_spawn(need: &SpawnNeed, evidence: &PlannerEvidence, thresholds: PlannerThresholds, digest: &dyn Fn(&[u8]) -> String) -> Result<PlanChoice, PlanRefusal> {
    need.validate()?;
    let quotes = ranked_quotes(need, evidence, digest)?;
    plan_from_quotes(need, quotes, evidence, thresholds, None, digest)
}

/// The plan from ranked quotes. `routed` is the candidate a ladder rung chose, when one ran: it picks only among
/// the quotes, and the solo-first gate still applies (a pinned pattern or width skips the gate). Then the pick is
/// fitted to the budget; three alternatives are kept.
///
/// # Errors
///
/// No quote, or the plan's own check.
pub fn plan_from_quotes(
    need: &SpawnNeed,
    quotes: Vec<ShapeQuote>,
    evidence: &PlannerEvidence,
    thresholds: PlannerThresholds,
    routed: Option<&str>,
    digest: &dyn Fn(&[u8]) -> String,
) -> Result<PlanChoice, PlanRefusal> {
    let care = resolve_care(need);
    let rung = planned_rung(need, &quotes, thresholds);
    let mut why = vec![format!("planner rung {} for care {}", rung.as_str(), care.as_str())];
    let solo = quotes.iter().find(|quote| quote.shape.pattern == CoordinationPattern::Solo);
    let mut chosen = quotes.first().ok_or(PlanRefusal::NoShapeForPins)?.clone();
    if let Some(pick) = routed
        && let Some(picked) = quotes.iter().find(|quote| quote.candidate == pick)
    {
        chosen = picked.clone();
        why.push(format!("ladder rung picked {pick}"));
    }
    let gate_holds = need.pinned_pattern().is_none() && need.pinned_width().is_none();
    if gate_holds
        && chosen.shape.pattern.is_team()
        && let Some(solo) = solo
        && solo.expected_success_rate >= thresholds.solo_success_floor
        && chosen.expected_success_rate < solo.expected_success_rate + thresholds.solo_margin
    {
        why.push(TEAM_SHAPE_LESSONS[0].to_owned());
        chosen = solo.clone();
    }
    if need.pinned_pattern().is_some() || need.pinned_width().is_some() || need.pinned_model().is_some() {
        why.push("pinned spawn fields honoured exactly".to_owned());
    }
    let (plan, fit_why) = fit_to_budget(&chosen, need, evidence, care, rung);
    why.extend(fit_why);
    check_plan(need, &plan)?;
    let resolved = candidate_token(&plan.shape, &plan.model, plan.pattern_skill.as_deref(), digest);
    let alternatives = quotes.into_iter().filter(|quote| quote.candidate != resolved).take(ALTERNATIVES_KEPT).collect();
    Ok(PlanChoice { plan, alternatives, why })
}

/// The plan's own check: its width fits its pattern, a team runs a pattern skill and solo none, the envelope
/// counts its agents, and no pin is overridden.
///
/// # Errors
///
/// The first rule broken.
pub fn check_plan(need: &SpawnNeed, plan: &TeamPlan) -> Result<(), PlanRefusal> {
    need.validate()?;
    if !plan.shape.pattern.admits_width(plan.shape.width) {
        return Err(PlanRefusal::PlanWidthOutsidePattern);
    }
    if plan.shape.pattern.is_team() != plan.pattern_skill.is_some() {
        return Err(PlanRefusal::TeamWithoutPatternSkill);
    }
    if plan.envelope.agent_count != plan.shape.width {
        return Err(PlanRefusal::EnvelopeMiscounted);
    }
    if need.pinned_pattern().is_some_and(|pattern| pattern != plan.shape.pattern)
        || need.pinned_width().is_some_and(|width| width != plan.shape.width)
        || need.pinned_model().is_some_and(|model| *model != plan.model)
    {
        return Err(PlanRefusal::PinOverridden);
    }
    Ok(())
}

/// Fits the pick to the budget, changing only what the need left unpinned: narrow an unpinned width toward the
/// pattern's floor, then move an unpinned model to the cheapest seat, then fall back to solo when neither pattern
/// nor width is pinned. Never a refusal: when the pins leave nothing that fits, the narrowest plan they allow is
/// kept and stated over budget, with what more would buy. The narrowing is one division, not a walk down the widths.
fn fit_to_budget(chosen: &ShapeQuote, need: &SpawnNeed, evidence: &PlannerEvidence, care: CareLevel, rung: PlannerRung) -> (TeamPlan, Vec<String>) {
    let budget = evidence.budget.resolved_for(need, chosen.shape.width, chosen.envelope.per_agent);
    let mut why = Vec::new();
    let plan = |shape: TeamShape, seat: (&String, &String, ExpectedSpend), skill: Option<String>, fitted: bool, over: bool, more: Option<String>| TeamPlan {
        shape,
        model: seat.0.clone(),
        agent_def: seat.1.clone(),
        pattern_skill: skill,
        care,
        envelope: CostEnvelope::for_shape(shape.width, seat.2, budget),
        rung,
        fitted_to_budget: fitted,
        over_budget: over,
        what_more_would_buy: more,
    };
    let chosen_seat = (&chosen.model, &chosen.agent_def, chosen.envelope.per_agent);
    if chosen.envelope.fits(budget) {
        return (plan(chosen.shape, chosen_seat, chosen.pattern_skill.clone(), false, false, None), why);
    }
    let most = budget.spendable().unwrap_or(0);
    let fits = |width: u32, per_agent: ExpectedSpend| CostEnvelope::for_shape(width, per_agent, budget).fits(budget);
    let per_agent = chosen.envelope.per_agent;
    let dollars = ExpectedSpend {
        units: chosen.envelope.expected_spend_units,
        expected_usd_micros: per_agent.expected_usd_micros.and_then(|micros| micros.checked_mul(u64::from(chosen.shape.width))),
        ..per_agent
    }
    .dollar_clause();
    let more = Some(format!(
        "raise the available cap by {} lease units for {}{dollars} (expected success {:.2})",
        chosen.envelope.expected_spend_units.saturating_sub(most),
        chosen.candidate,
        chosen.expected_success_rate
    ));
    let width_free = need.pinned_width().is_none();
    let model_free = need.pinned_model().is_none();
    let pattern_free = need.pinned_pattern().is_none();
    let pattern = chosen.shape.pattern;
    let floor = pattern.min_width();
    let mut width = chosen.shape.width;
    if width_free {
        width = widest_fitting(width, floor, per_agent.units, most);
        if fits(width, per_agent) {
            why.push(format!("fitted {} to width {width} under the {most}-unit budget", pattern.as_str()));
            return (plan(TeamShape { pattern, width }, chosen_seat, chosen.pattern_skill.clone(), true, false, more), why);
        }
    }
    let cheapest = evidence
        .models
        .iter()
        .min_by(|a, b| a.expected.units.cmp(&b.expected.units).then_with(|| a.model.cmp(&b.model)))
        .map(|seat| (&seat.model, &seat.agent_def, seat.expected));
    let seat = match cheapest {
        Some(cheap) if model_free => cheap,
        _ => chosen_seat,
    };
    if model_free && seat.0 != chosen_seat.0 && fits(width, seat.2) {
        why.push(format!("fitted {} to {} at width {width} under the {most}-unit budget", pattern.as_str(), seat.0));
        return (plan(TeamShape { pattern, width }, seat, chosen.pattern_skill.clone(), true, false, more), why);
    }
    if pattern_free && width_free {
        let fits_solo = fits(1, seat.2);
        why.push(if fits_solo {
            format!("budget fits only solo on {} under the {most}-unit budget", seat.0)
        } else {
            format!("solo on {} is the narrowest plan and still exceeds the {most}-unit budget", seat.0)
        });
        return (plan(TeamShape::SOLO, seat, None, true, !fits_solo, more), why);
    }
    why.push(format!("pinned spawn fields keep the plan over the {most}-unit budget"));
    let fitted = width != chosen.shape.width || seat.0 != chosen_seat.0;
    (plan(TeamShape { pattern, width }, seat, chosen.pattern_skill.clone(), fitted, true, more), why)
}

/// The widest width from `width` down to `floor` whose spend (`per_agent` each) is at most `most`; `floor` when
/// none is. The old code walked down one width at a time; this is the same answer in one division.
#[must_use]
pub fn widest_fitting(width: u32, floor: u32, per_agent: u64, most: u64) -> u32 {
    if width <= floor || per_agent == 0 {
        return width;
    }
    let by_budget = u32::try_from(most / per_agent).unwrap_or(u32::MAX);
    by_budget.min(width).max(floor)
}

/// The cap a planned launch runs under: a pinned ask's value, or the cap a seeded ask resolved to when its plan was
/// fitted (the seed where that plan states none).
#[must_use]
pub fn launch_budget(need: &SpawnNeed, plan: &TeamPlan) -> Option<u64> {
    match need.budget_cap_units.as_ref()? {
        SpawnOverride::Pin { value } => Some(*value),
        SpawnOverride::Seed { value, .. } => plan.envelope.hard_cap_units.or(Some(*value)),
    }
}

#[cfg(test)]
#[path = "planner_tests.rs"]
mod tests;
