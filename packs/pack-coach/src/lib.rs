//! The **Coach** pack (`coach`): the Coach as data. The Coach is the base agent that watches how agents behave: it
//! reads what went wrong and what was measured, drafts a mend, and proposes it through a craft that another pack owns
//! (`self-heal`, `agent-health`, `experiment-loop`, `outcome-attribution`, `skills`, `model-routing`, `tasks`, ...).
//! Every change it makes is an act of the agent through the Gate.
//!
//! The pack has no body: no verb, no hook, and today no job. It brings the kind of the Coach's notes, the cadence of
//! each of its eight jobs and the numbers its recipes read, the Coach's definition and a recipe for each kind of wake,
//! pinned by hash. The eight jobs, their switches and the agent wait for the core (needs G30, DREAM-WAKE-CAUSE and DREAM-JOB-WAKE-FORM; J4
//! landed G22, COACH-JOB-SWITCH and COACH-LAPSE-CADENCE): their declarations are ready in
//! [`declaration::jobs_waiting_for_g30`] and
//! [`declaration::agent_waiting_for_g30`], and the declaration does not call either yet.
//!
//! A host adds it with [`declaration`] alone: a pack with no body brings no code.

pub mod declaration;

#[cfg(test)]
mod tests;

pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("coach");

/// Its one kind of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// What one wake did, in plain lines, each linked to its receipts: an entity of Memory's (table `memory.entity`)
    /// whose document is the lines. Derived: the agent writes it through Memory's verbs, citing what it read.
    pub const NOTE: Name = Name::new("coach.note");
}

/// The names of the fields of a note's entity (`NewEntity::fields`, text values). The document is the plain lines.
///
/// THE RULE FOR THE WRITER (the Coach, once it is brought: G30; the write: CORE-WRITES-PACK-ROWS): the note cites, in
/// `written_from`, the run of the wake and every receipt and row its lines speak of. Then an erase of any of them
/// reaches the note, and a reader who is not shown one of them reads no note.
pub mod fields {
    /// The job whose occurrence woke the Coach (`coach.issues`, ...), or the craft's name for a wake on a change.
    pub const JOB: &str = "job";
    /// The occurrence of the job that fired, as Schedule names it (a moment in ms, as text).
    pub const OCCURRENCE: &str = "occurrence";
    /// The path of the recipe the wake read (`recipes/issues.md`).
    pub const RECIPE: &str = "recipe";
    /// The hash of that recipe's bytes, as the declaration pins it (hex).
    pub const RECIPE_HASH: &str = "recipe_hash";
    /// The run of the wake, by its id (hex).
    pub const RUN: &str = "run";
    /// How the wake ended: one of [`ends`].
    pub const END: &str = "end";

    /// The values of [`END`]: the two words a wake's receipt ends in.
    pub mod ends {
        /// Every step of the recipe was done or handed on.
        pub const WRAPPED: &str = "wrapped";
        /// The wake stopped with work left (its wrap time, an empty line); the next occurrence goes on.
        pub const LEFT_OWED: &str = "left_owed";
    }
}

/// The words a wake's receipt ends in (`Words::receipt_words`), declared with the jobs (G22).
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const WRAPPED: Name = Name::new("coach.wrapped");
    pub const LEFT_OWED: Name = Name::new("coach.left_owed");
}

/// The eight jobs, each by its name. A job wakes the Coach with its recipe (G22: a job that names a declared verb and
/// an input); the verb it will call is [`verbs::DISPATCH_WAKE`].
pub mod jobs {
    use core_pack_api::base::register::Name;
    pub const ISSUES: Name = Name::new("coach.issues");
    pub const AUDITS: Name = Name::new("coach.audits");
    pub const IMPROVE: Name = Name::new("coach.improve");
    pub const CASES_AUTHOR: Name = Name::new("coach.cases_author");
    pub const DISTILL: Name = Name::new("coach.distill");
    pub const JUDGMENTS: Name = Name::new("coach.judgments");
    pub const SEATS: Name = Name::new("coach.seats");
    pub const TUNE: Name = Name::new("coach.tune");
}

/// The verbs of other packs that this pack's declaration and files name. A power is a verb's own name. Copied from
/// each pack's names page; this crate names no other pack's crate. The core's own verbs a recipe calls are in
/// [`core_verbs`].
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// `agent-dispatch`: wake an agent with a cause and a recipe. The one power the pack asks for itself (G22).
    pub const DISPATCH_WAKE: Name = Name::new("dispatch.wake");
    /// `self-heal`.
    pub const HEAL_OBSERVE: Name = Name::new("heal.observe");
    pub const HEAL_REPAIR_LINK: Name = Name::new("heal.repair.link");
    /// `skills`.
    pub const SKILLS_FORK: Name = Name::new("skills.fork");
    pub const SKILLS_FROM_TALK: Name = Name::new("skills.from_talk");
    /// `skills`: the two the Coach must NOT hold (the brief's sentences 4 and 5).
    pub const SKILLS_ADMIT: Name = Name::new("skills.admit");
    pub const SKILLS_ARCHIVE: Name = Name::new("skills.archive");
    /// `experiment-loop`.
    pub const EXPERIMENT_OPEN: Name = Name::new("experiment.open");
    pub const EXPERIMENT_FORK: Name = Name::new("experiment.fork");
    pub const EXPERIMENT_WEAVE: Name = Name::new("experiment.weave");
    pub const EXPERIMENT_MEASURE: Name = Name::new("experiment.measure");
    pub const EXPERIMENT_PRUNE: Name = Name::new("experiment.prune");
    pub const EXPERIMENT_CASES_AUTHOR: Name = Name::new("experiment.cases.author");
    /// `outcome-attribution`.
    pub const ATTRIBUTION_JUDGE: Name = Name::new("attribution.judge");
    pub const ATTRIBUTION_LESSON_PROPOSE: Name = Name::new("attribution.lesson.propose");
    /// `agent-health`.
    pub const HEALTH_CHECK_COMPLETE: Name = Name::new("health.check.complete");
    /// `model-routing`.
    pub const MODEL_MODEL_PUT: Name = Name::new("model.model.put");
    /// `tasks`.
    pub const TASKS_ASK: Name = Name::new("tasks.ask");
    /// The crafts' READ verbs a recipe's step reads through (the "read" of the Grant asked for the Coach, beside
    /// `memory.read`). `tasks.get`: the agent's task a card names (`card_asked`).
    pub const TASKS_GET: Name = Name::new("tasks.get");
    pub const HEAL_ISSUES_LIST: Name = Name::new("heal.issues.list");
    pub const HEAL_DIAGNOSTICS_LIST: Name = Name::new("heal.diagnostics.list");
    pub const HEAL_CASE_GET: Name = Name::new("heal.case.get");
    pub const HEALTH_CARD_GET: Name = Name::new("health.card.get");
    pub const HEALTH_CARDS: Name = Name::new("health.cards");
    pub const SKILLS_GET: Name = Name::new("skills.get");
    pub const EXPERIMENT_CASES_GET: Name = Name::new("experiment.cases.get");
    pub const EXPERIMENT_VERDICT_GET: Name = Name::new("experiment.verdict.get");
    pub const ATTRIBUTION_RELIABILITY: Name = Name::new("attribution.reliability");
    pub const ATTRIBUTION_OUTCOMES: Name = Name::new("attribution.outcomes");
    pub const FEEDBACK_ARRIVED_LIST: Name = Name::new("feedback.arrived.list");
    pub const MODEL_OFFERS: Name = Name::new("model.offers");
}

/// The core's Memory verbs a wake calls: every wake reads its job's last `coach.note` with the two reads and writes
/// its own with the two writes (the definition's "Every wake starts the same way"); `audits` reads a seal's record by
/// its key. Their power is the core's, not their name: `memory.read` and `memory.write` today.
pub mod core_verbs {
    use core_pack_api::base::register::Name;
    pub const MEMORY_READ_BY_KIND: Name = Name::new("memory.read_by_kind");
    pub const MEMORY_READ_DOCUMENT: Name = Name::new("memory.read_document");
    pub const MEMORY_READ_ROW: Name = Name::new("memory.read_row");
    pub const MEMORY_PUT_ENTITY: Name = Name::new("memory.put_entity");
    pub const MEMORY_EDIT_DOCUMENT: Name = Name::new("memory.edit_document");
    /// Under `memory.write` too, and refused by the core to every holder that is not a person
    /// (`schedule.not_armable`): no recipe and no line of the definition offers it to the Coach.
    pub const SCHEDULE_ARM: Name = Name::new("schedule.arm");
}

/// The Setting keys. Every key sits at the vault and is NORMAL, but [`keys::LINE_WHEN_EMPTY`], which is RISKY.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The cadence of each job: a `Trigger::Every` as Schedule reads it (`{"every_ms": n}`), one day by default.
    pub const ISSUES_EVERY: Name = Name::new("coach.issues.every");
    pub const AUDITS_EVERY: Name = Name::new("coach.audits.every");
    pub const IMPROVE_EVERY: Name = Name::new("coach.improve.every");
    pub const CASES_AUTHOR_EVERY: Name = Name::new("coach.cases_author.every");
    pub const DISTILL_EVERY: Name = Name::new("coach.distill.every");
    pub const JUDGMENTS_EVERY: Name = Name::new("coach.judgments.every");
    pub const SEATS_EVERY: Name = Name::new("coach.seats.every");
    pub const TUNE_EVERY: Name = Name::new("coach.tune.every");
    /// Each job's switch, on by default: one job off leaves the others. DECLARED WITH THE JOBS: the core arms a job
    /// only while its switch is on (COACH-JOB-SWITCH, landed with J4), and a switch no job names is a key no code
    /// reads (`declaration::jobs_waiting_for_g30`).
    pub const ISSUES_ON: Name = Name::new("coach.issues.on");
    pub const AUDITS_ON: Name = Name::new("coach.audits.on");
    pub const IMPROVE_ON: Name = Name::new("coach.improve.on");
    pub const CASES_AUTHOR_ON: Name = Name::new("coach.cases_author.on");
    pub const DISTILL_ON: Name = Name::new("coach.distill.on");
    pub const JUDGMENTS_ON: Name = Name::new("coach.judgments.on");
    pub const SEATS_ON: Name = Name::new("coach.seats.on");
    pub const TUNE_ON: Name = Name::new("coach.tune.on");
    /// Outcomes a skill needs before the Coach proposes it as a target (default 5). A reader treats a value at or
    /// below 0 as the default: the core takes no range on a pack's key (G207).
    pub const IMPROVE_MIN_OUTCOMES: Name = Name::new("coach.improve.min_outcomes");
    /// Ended sessions one distill wake reads (default 8).
    pub const DISTILL_SESSIONS: Name = Name::new("coach.distill.sessions");
    /// The step of a proposed threshold of the typed path, in thousandths (default 50).
    pub const TUNE_THRESHOLD_STEP: Name = Name::new("coach.tune.threshold_step");
    /// The floor of a proposed threshold of the typed path, in thousandths (default 500).
    pub const TUNE_THRESHOLD_FLOOR: Name = Name::new("coach.tune.threshold_floor");
    /// The records one tune pass reads (default 256).
    pub const TUNE_BATCH: Name = Name::new("coach.tune.batch");
    /// The effort a wake asks of its model: `low`, `medium` (default) or `high`, as the Dreamer's.
    pub const MODEL_EFFORT: Name = Name::new("coach.model.effort");
    /// RISKY. What a due wake does when the line that pays for it is empty: `wait` (default), `local_model` or
    /// `overdraw` (money leaves past the line, up to the cap the Owner set).
    pub const LINE_WHEN_EMPTY: Name = Name::new("coach.line.when_empty");
}

/// The values of [`keys::LINE_WHEN_EMPTY`], strictest first.
pub mod when_empty {
    pub const WAIT: &str = "wait";
    pub const LOCAL_MODEL: &str = "local_model";
    pub const OVERDRAW: &str = "overdraw";
}

/// The files of the pack, each by its path inside the pack's folder and pinned by the hash of its bytes.
pub mod files {
    /// The Coach's definition: who it is, its powers, and the recipe for each kind of cause.
    pub const AGENT: &str = "agents/coach.md";
    /// The eight jobs' recipes.
    pub const ISSUES: &str = "recipes/issues.md";
    pub const AUDITS: &str = "recipes/audits.md";
    pub const IMPROVE: &str = "recipes/improve.md";
    pub const CASES_AUTHOR: &str = "recipes/cases_author.md";
    pub const DISTILL: &str = "recipes/distill.md";
    pub const JUDGMENTS: &str = "recipes/judgments.md";
    pub const SEATS: &str = "recipes/seats.md";
    pub const TUNE: &str = "recipes/tune.md";
    /// The recipes of a wake on a change, made by the craft that owns the changed row: a heal case (`self-heal`), a
    /// health card that asks (`agent-health`), feedback that arrived (`maker-feedback`).
    pub const CASES: &str = "recipes/cases.md";
    pub const CARD_ASKED: &str = "recipes/card_asked.md";
    pub const TRIAGE: &str = "recipes/triage.md";
    /// The four drafts of a heal (old `coach_heal.rs`, the author's four drafts), read by `cases` and `issues`.
    pub const HEAL_DRAFT_SKILL: &str = "recipes/heal/draft_skill.md";
    pub const HEAL_DRAFT_PROMPT: &str = "recipes/heal/draft_prompt.md";
    pub const HEAL_DRAFT_PRODUCER_FIX: &str = "recipes/heal/draft_producer_fix.md";
    pub const HEAL_DRAFT_ENVIRONMENT: &str = "recipes/heal/draft_environment.md";
}

/// One job of the Coach: its name, its two keys and its recipe. The one table the keys, the jobs and the recipes are
/// made from.
pub struct CoachJob {
    pub name: Name,
    pub every: Name,
    pub on: Name,
    pub recipe: &'static str,
    /// Late, it lapses after one cadence (the brief: `coach.tune`); every other job runs late once.
    pub lapses_after_one_cadence: bool,
    /// The default of its switch: off when a craft verb its recipe calls is not built or not published yet (the brief,
    /// section 8; a step marked `// NAMES[<pack>]` in the recipe).
    pub on_by_default: bool,
}

/// The eight jobs, in the brief's order. Four ship switched off, each for a read or a call its recipe needs that is
/// not there: `coach.distill` (the ended sessions and `skills.from_talk` wait for the pack `talk`,
/// `attribution.lesson.propose` is withdrawn until G99); `coach.judgments` and `coach.tune` (their steps that read and
/// settle the typed path's picks and records name no verb `typed-judgments` publishes: `// NAMES[typed-judgments]`);
/// `coach.audits` (a check is filed only on the model read on a receipt after its calls, and no verb reads a receipt
/// for an agent: `// NEED[G15]`).
pub const JOBS: [CoachJob; 8] = [
    CoachJob { name: jobs::ISSUES, every: keys::ISSUES_EVERY, on: keys::ISSUES_ON, recipe: files::ISSUES, lapses_after_one_cadence: false, on_by_default: true },
    CoachJob { name: jobs::AUDITS, every: keys::AUDITS_EVERY, on: keys::AUDITS_ON, recipe: files::AUDITS, lapses_after_one_cadence: false, on_by_default: false },
    CoachJob { name: jobs::IMPROVE, every: keys::IMPROVE_EVERY, on: keys::IMPROVE_ON, recipe: files::IMPROVE, lapses_after_one_cadence: false, on_by_default: true },
    CoachJob { name: jobs::CASES_AUTHOR, every: keys::CASES_AUTHOR_EVERY, on: keys::CASES_AUTHOR_ON, recipe: files::CASES_AUTHOR, lapses_after_one_cadence: false, on_by_default: true },
    CoachJob { name: jobs::DISTILL, every: keys::DISTILL_EVERY, on: keys::DISTILL_ON, recipe: files::DISTILL, lapses_after_one_cadence: false, on_by_default: false },
    CoachJob { name: jobs::JUDGMENTS, every: keys::JUDGMENTS_EVERY, on: keys::JUDGMENTS_ON, recipe: files::JUDGMENTS, lapses_after_one_cadence: false, on_by_default: false },
    CoachJob { name: jobs::SEATS, every: keys::SEATS_EVERY, on: keys::SEATS_ON, recipe: files::SEATS, lapses_after_one_cadence: false, on_by_default: true },
    CoachJob { name: jobs::TUNE, every: keys::TUNE_EVERY, on: keys::TUNE_ON, recipe: files::TUNE, lapses_after_one_cadence: true, on_by_default: false },
];
