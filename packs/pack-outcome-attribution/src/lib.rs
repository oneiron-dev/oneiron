//! Attribution of outcomes: to what the outcome of a piece of work, or a correction of it, is credited (six labels),
//! and what each share then updates (a skill's reliability, an agent's own lessons, a proposal for the missing piece).
//! It installs nothing: what it learns leaves as a candidate or a proposed claim in the pack that owns the thing, and
//! a score gives no power and takes none.
//!
//! The pure modules (values in, values out) were ported first (`PORTED.md`); the declaration, the forms and the body
//! sit on them.

mod body;
mod declaration;
pub mod forms;

pub mod amendment;
pub mod edit_cost_charges;
pub mod floor_fit;
pub mod labels;
pub mod lessons;
pub mod lineage_credit;
pub mod patterns;
pub mod persistent_failure;
pub mod reliability_estimate;
pub mod rule_tier;
pub mod split;
pub mod substitutions;

#[cfg(test)]
mod tests;

pub use body::AttributionBody;
pub use declaration::declaration;

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("attribution");

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> AttributionBody {
    AttributionBody::new()
}

/// Its kinds: tables of its own, derived (read by the readers of their sources).
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A run used this version of a skill, with its witness.
    pub const USE: Name = Name::new("attribution.use");
    /// For one outcome: the shares over the six labels, the state, the question while it is unclear.
    pub const JUDGMENT: Name = Name::new("attribution.judgment");
    /// A question about a weak version stands on this evidence (no second one is asked on it).
    pub const RETIRE: Name = Name::new("attribution.retire");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const WITNESS: Name = Name::new("attribution.witness");
    pub const WITNESS_RETRACT: Name = Name::new("attribution.witness.retract");
    pub const JUDGE: Name = Name::new("attribution.judge");
    pub const JUDGE_WITHDRAW: Name = Name::new("attribution.judge.withdraw");
    pub const LABEL: Name = Name::new("attribution.label");
    pub const LESSON_PROPOSE: Name = Name::new("attribution.lesson.propose");
    pub const RETIRE_PROPOSE: Name = Name::new("attribution.retire.propose");
    pub const RELIABILITY: Name = Name::new("attribution.reliability");
    pub const OUTCOMES: Name = Name::new("attribution.outcomes");
    pub const LESSONS: Name = Name::new("attribution.lessons");
    /// The entry that fills `skills.rank.score` (core only).
    pub const RANK: Name = Name::new("attribution.rank");
    /// The entry that hears (core only).
    pub const HEARD: Name = Name::new("attribution.heard");
}

/// Its Setting keys (all NORMAL, at the vault).
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Below this confidence (per mille) a judgment is held as unclear.
    pub const UNCLEAR_UNDER: Name = Name::new("attribution.unclear.under");
    /// Where an estimate starts when the origin of what it is about is not known here.
    pub const PRIOR_UNVETTED: Name = Name::new("attribution.prior.unvetted");
    /// How much an uncertain skill is preferred when skills are ranked, per mille.
    pub const PICK_EXPLORE: Name = Name::new("attribution.pick.explore");
    /// When an archive is asked for: under this lower bound (per mille), after this many outcomes (at least 1).
    pub const RETIRE_UNDER: Name = Name::new("attribution.retire.under");
    pub const RETIRE_AFTER: Name = Name::new("attribution.retire.after");
}

/// The names of other packs and of the core this pack calls, hears or fills.
pub mod others {
    use core_pack_api::base::register::Name;
    /// The port of `skills` this pack fills, and its one operation.
    pub const SKILLS_RANK: Name = Name::new("skills.rank");
    pub const SKILLS_RANK_SCORE: Name = Name::new("skills.rank.score");
    /// Heard: a run was shown a version (a Record of Memory's, shared/names/skills.md part 4).
    // NAMES[skills]: the lead's order names `skills.load`; the page names the same kind.
    pub const SKILLS_LOAD: Name = Name::new("skills.load");
    /// Heard: the end of a try (`tasks`' result of a task, read by anyone in its place).
    pub const TASKS_RESULT: Name = Name::new("tasks.result");
    pub const TASKS_ASK: Name = Name::new("tasks.ask");
    pub const TASKTYPE_OF: Name = Name::new("tasktype.of");
    pub const TASKS_GET: Name = Name::new("tasks.get");
    /// `tasks`' refusal word for a task that does not stand, or not inside the call's place (shared/names/tasks.md).
    pub const TASKS_NO_SUCH_TASK: Name = Name::new("tasks.no_such_task");
}

/// The one effect its writes reach: its own rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("attribution.rows");

/// The receipt words.
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const JUDGED: Name = Name::new("attribution.judged");
    pub const UNCLEAR: Name = Name::new("attribution.unclear");
    pub const ALL: &[Name] = &[JUDGED, UNCLEAR];
}

/// The purposes of the ids the body makes.
pub mod purposes {
    use core_pack_api::base::register::Name;
    pub const USE_ID: Name = Name::new("attribution.use.id");
    pub const JUDGMENT_ID: Name = Name::new("attribution.judgment.id");
    pub const RETIRE_ID: Name = Name::new("attribution.retire.id");
    pub const ALL: &[Name] = &[USE_ID, JUDGMENT_ID, RETIRE_ID];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The arguments do not read as the verb's form.
    pub const INPUT_UNREADABLE: Name = Name::new("attribution.input_unreadable");
    /// A list in the input past the ceiling in code (named in the refusal).
    pub const INPUT_TOO_LARGE: Name = Name::new("attribution.input_too_large");
    /// No row of that key the caller is shown at the call's place.
    pub const NO_SUCH_ROW: Name = Name::new("attribution.no_such_row");
    /// A stored row of the pack's does not read as its form.
    pub const ROW_UNREADABLE: Name = Name::new("attribution.row_unreadable");
    /// The verb leans on a call of the core or of another pack that is not there yet (the need's id in the reason).
    pub const NOT_BUILT: Name = Name::new("attribution.not_built");
    /// The body was called with a name that is none of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("attribution.no_such_entry");
    /// The doer of a try, or the one who ended it, judges, labels or withdraws the judgment of its outcome, or
    /// witnesses or retracts a use of its run.
    pub const DOER_JUDGES: Name = Name::new("attribution.doer_judges");
    /// A label for a judgment that is neither held unclear nor labelled by a person.
    pub const NOT_UNCLEAR: Name = Name::new("attribution.not_unclear");
    /// A label the lane of the judgment does not admit (a changed preference judges no try).
    pub const LABEL_OUTSIDE_LANE: Name = Name::new("attribution.label_outside_lane");
    /// The holder of a failed try cannot be read with `tasks.get` by the caller: the doer is not known, so the
    /// judgment of that try is not judged, labelled or withdrawn by hand.
    pub const DOER_UNKNOWN: Name = Name::new("attribution.doer_unknown");
    /// A split labelled by hand that names a label twice, a share of zero, or shares that do not sum to 1,000.
    pub const SHARES_NOT_ONE: Name = Name::new("attribution.shares_not_one");
    pub const ALL: &[Name] = &[
        INPUT_UNREADABLE,
        INPUT_TOO_LARGE,
        NO_SUCH_ROW,
        ROW_UNREADABLE,
        NOT_BUILT,
        NO_SUCH_ENTRY,
        DOER_JUDGES,
        NOT_UNCLEAR,
        LABEL_OUTSIDE_LANE,
        DOER_UNKNOWN,
        SHARES_NOT_ONE,
    ];
}
