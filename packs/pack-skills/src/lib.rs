//! The **skills** pack: skills kept as rows of Memory, the life of each version, the load a run names by exact
//! hash, and a callable resolved for its runner. A skill gives no power: a need is a statement.
//!
//! A host adds the pack with two calls: [`declaration`] (data) and [`body`] (the compiled body). Every name the pack
//! declares is a constant of this file. One VERSION of a skill is one Entity of Memory with a text document (its
//! `SKILL.md`, never written again); where the version stands is one row of [`kinds::STATE`]; what a run was shown
//! is a Record of [`kinds::LOAD`] and the row of [`kinds::LOAD_ROW`] it is looked up by; a file beside `SKILL.md`
//! is one row of [`kinds::FILE`] with its large bytes. Each is written from its version: read by the version's
//! readers, and gone with an erase of it.
//!
//! The pure rules ported from the old code are the modules below (`PORTED.md` lists each with its old file).

pub mod admission_rules;
pub mod answer_check;
pub mod board_section;
pub mod callable;
pub mod experiment_forms;
pub mod fit_rule;
pub mod fork_identity;
pub mod needs;
pub mod site_folder;
pub mod skill_file;
pub mod talk_selection;

mod body;
mod declaration;
pub mod forms;
pub mod life;
mod training_forms;

#[cfg(test)]
mod tests;

pub use body::SkillsBody;
pub use body::content_hash;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("skills");

/// Its kinds of row.
pub use forms_skills::kinds;

/// The first recorded output of one skill version on one campaign case.
pub const KIND_TRIAL_OUTPUT: Name = Name::new("skills.trial_output");

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const GET: Name = Name::new("skills.get");
    pub const LIST: Name = Name::new("skills.list");
    pub const FIND: Name = Name::new("skills.find");
    pub const LOADS: Name = Name::new("skills.loads");
    pub const CALL: Name = Name::new("skills.call");
    /// It writes the kind of row of this name.
    pub const LOAD: Name = super::kinds::LOAD;
    pub const SAVE: Name = Name::new("skills.save");
    pub const FROM_TALK: Name = Name::new("skills.from_talk");
    pub const RECORD_OUTPUT: Name = Name::new("skills.record_output");
    pub const FORK: Name = Name::new("skills.fork");
    pub const ADMIT: Name = Name::new("skills.admit");
    pub const REJECT: Name = Name::new("skills.reject");
    pub const REVERT: Name = Name::new("skills.revert");
    pub const ARCHIVE: Name = Name::new("skills.archive");
    pub const RESTORE: Name = Name::new("skills.restore");
    pub const MARK_STALE: Name = Name::new("skills.mark_stale");
    /// The entry that fills the context board's port `board.section`: the skills a turn's message finds. Only the
    /// core calls it.
    pub const BOARD_SECTION: Name = Name::new("skills.board_section");
    /// The three entries that fill the experiment loop's port `experiment.target` for a skill.
    /// Only that loop calls them.
    pub const TARGET_MAKE: Name = Name::new("skills.target.make");
    pub const TARGET_RUN: Name = Name::new("skills.target.run");
    pub const TARGET_COMPARE: Name = Name::new("skills.target.compare");
    /// The entry that fills `hubs.taker` / `hubs.taker.take` for a fetched skill; only the core calls it.
    pub const TAKE_FETCHED: Name = Name::new("skills.take_fetched");
}

/// The port of `hubs` this pack fills, and its operation.
pub const HUB_TAKER: Name = Name::new("hubs.taker");
pub const HUB_TAKER_TAKE: Name = Name::new("hubs.taker.take");

/// The port this pack offers: a filler scores the skills `skills.find` found.
pub mod port {
    use core_pack_api::base::register::Name;
    pub const RANK: Name = Name::new("skills.rank");
    /// Request [`crate::forms::RankRequest`], answer [`crate::forms::RankAnswer`]; inside the vault.
    pub const SCORE: Name = Name::new("skills.rank.score");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The size, in tokens, of the one line per skill that `skills.find` (`SkillFound::line`) and the board section
    /// (`skills.board_section`) answer (`skills.list` returns `SkillSeen` without an index line).
    pub const INDEX_LINE_TOKENS: Name = Name::new("skills.load.index_line_tokens");
    /// The hook asks a person when a candidate names more needs than the version in use. Off by default.
    pub const ASK_ON_MORE_NEEDS: Name = Name::new("skills.admit.ask_on_more_needs");
    /// RISKY: lets an agent admit a protected skill. On by default.
    pub const PROTECTED_AGENT_ADMIT: Name = Name::new("skills.protected.agent_or_verdict_admit");
    /// RISKY: which fit a save runs (`skills.fit.rule_fit`, `skills.fit.owner_asked`, `skills.fit.unread`).
    pub const FIT_KIND: Name = Name::new("skills.fit.kind");
    /// RISKY, off by default: code a save brings (a `scripts/` file, a callable's program, a file a pack ships in
    /// its own job) waits as a candidate until a person admits it. Off: it comes into use at once and its kept
    /// analysis carries the core's warning `pack.code_not_tested_yet`. The pack's own copy of the core's Setting
    /// `pack.hold_code_until_its_tests_pass`, which a body cannot read (need SKILLS-READ-CORE-HOLD).
    pub const HOLD_CODE_UNTIL_ITS_TESTS_PASS: Name = Name::new("skills.hold_code_until_its_tests_pass");
    /// RISKY: a dependency advisory on taken bytes lands them as a candidate. Off by default.
    pub const FIT_ADVISORY_ASK: Name = Name::new("skills.fit.advisory_ask");
    /// Bytes of the fit's analysis kept with its decision. Not set by default: the whole of it.
    pub const FIT_ANALYSIS_BYTES: Name = Name::new("skills.fit.analysis_bytes");
    /// The pack that fills `skills.rank` for `skills.find`; [`super::NO_FILLER`] names none.
    pub const RANK_FILLER: Name = Name::new("skills.rank.filler");
}

/// The value of `skills.rank.filler` that names no filler: `find` answers in the order of the core's search.
pub const NO_FILLER: Name = Name::new("skills.rank.none");

/// The values of `skills.fit.kind`.
pub mod fit_kinds {
    use core_pack_api::base::register::Name;
    pub const RULE_FIT: Name = Name::new("skills.fit.rule_fit");
    pub const OWNER_ASKED: Name = Name::new("skills.fit.owner_asked");
    pub const UNREAD: Name = Name::new("skills.fit.unread");
}

/// The hook before `skills.admit` that asks a person when the candidate names more needs.
pub const HOOK_ASK_ON_MORE_NEEDS: Name = Name::new("skills.admit.ask_on_more_needs_hook");

/// The one effect its writes reach: rows of skills change. Unguarded.
pub const EFFECT_SKILL_ROWS: Name = Name::new("skills.skill_rows");

/// The words a done act's receipt can end in.
pub mod receipt_words {
    use core_pack_api::base::register::Name;
    /// A version came into use.
    pub const ADMITTED: Name = Name::new("skills.admitted");
    /// A save landed as a candidate with no rule hit (an agent's, a pack's own).
    pub const CANDIDATE: Name = Name::new("skills.candidate");
    /// A save landed as a candidate because the fit step found a rule hit or asks a person.
    pub const CANDIDATE_ON_HIT: Name = Name::new("skills.candidate_on_hit");
    /// A version with code came into use at once, before its tests passed: the owner's S44 with
    /// `skills.hold_code_until_its_tests_pass` off. The pack's word for the core's warning `pack.code_not_tested_yet`
    /// (a pack's words stand under its own name).
    pub const CODE_NOT_TESTED_YET: Name = Name::new("skills.code_not_tested_yet");
    /// The same bytes under the same name are already held here: nothing was written.
    pub const DUPLICATE: Name = Name::new("skills.duplicate");
    pub const STALE: Name = Name::new("skills.stale");
    pub const REVERTED: Name = Name::new("skills.reverted");
    pub const REJECTED: Name = Name::new("skills.rejected");
    pub const ARCHIVED: Name = Name::new("skills.archived");
    pub const RESTORED: Name = Name::new("skills.restored");
    pub const LOADED: Name = Name::new("skills.loaded");

    pub const OUTPUT_RECORDED: Name = Name::new("skills.output_recorded");

    pub const ALL: &[Name] = &[
        ADMITTED,
        CODE_NOT_TESTED_YET,
        CANDIDATE,
        CANDIDATE_ON_HIT,
        DUPLICATE,
        STALE,
        REVERTED,
        REJECTED,
        ARCHIVED,
        RESTORED,
        LOADED,
        OUTPUT_RECORDED,
    ];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("skills.input_unreadable");
    /// The body was called with a name that is not one of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("skills.no_such_entry");
    /// No version with that id is shown to the caller at the call's place.
    pub const NO_SUCH_SKILL: Name = Name::new("skills.no_such_skill");
    /// The `SKILL.md` does not read as the form of a skill file; the reason names the field or the bound.
    pub const FILE_UNREADABLE: Name = Name::new("skills.file_unreadable");
    /// A size, a count or a depth of what was handed in is past a ceiling of the form; the reason names it.
    pub const PAST_CEILING: Name = Name::new("skills.past_ceiling");
    /// The move asked is not in the life table from the state the version is in.
    pub const NOT_IN_LIFE: Name = Name::new("skills.not_in_life");
    /// A load of a version that is not in use (and that this run did not load while it was).
    pub const NOT_IN_USE: Name = Name::new("skills.not_in_use");
    /// The hash the caller named is not the hash of the version named.
    pub const HASH_MOVED: Name = Name::new("skills.hash_moved");
    /// A source the version was made from is gone: it is stale and does not load.
    pub const SOURCE_GONE: Name = Name::new("skills.source_gone");
    /// An admit by the writer of the candidate, or by an act its writer started.
    pub const WRITER_ADMITS: Name = Name::new("skills.writer_admits");
    /// A protected skill admitted by an agent while `skills.protected.agent_or_verdict_admit` is off.
    pub const PROTECTED: Name = Name::new("skills.protected");
    /// The version named is no callable.
    pub const NOT_CALLABLE: Name = Name::new("skills.not_callable");
    /// The arguments of a call do not fit the callable's declared shape.
    pub const ARGUMENTS_UNFIT: Name = Name::new("skills.arguments_unfit");
    /// A revert of a version that replaced none.
    pub const NOTHING_EARLIER: Name = Name::new("skills.nothing_earlier");
    /// A fork under its parent's name: a fork takes a name of its own and the parent keeps its name.
    pub const FORK_KEEPS_NAME: Name = Name::new("skills.fork_keeps_name");
    /// Changed bytes under the version label of the version in use: a changed skill carries a new version.
    pub const VERSION_KEPT: Name = Name::new("skills.version_kept");
    /// A run's load of a version whose earlier load by that run was erased: the erase closed its key for good.
    pub const LOAD_ERASED: Name = Name::new("skills.load_erased");
    /// The change a campaign names for a candidate is no fork of the parent it names.
    pub const NOT_A_FORK: Name = Name::new("skills.not_a_fork");
    /// No test of the campaign that the caller is shown holds an answer of that version to that case.
    pub const NOT_MEASURED: Name = Name::new("skills.not_measured");
    /// This campaign already holds the first output for the skill and case occurrence.
    pub const ALREADY_MEASURED: Name = Name::new("skills.already_measured");
    /// The campaign's tests asked one case by more than one plan.
    pub const SEVERAL_PLANS: Name = Name::new("skills.several_plans");

    pub const ALL: &[Name] = &[
        INPUT_UNREADABLE,
        NO_SUCH_ENTRY,
        NO_SUCH_SKILL,
        FILE_UNREADABLE,
        PAST_CEILING,
        NOT_IN_LIFE,
        NOT_IN_USE,
        HASH_MOVED,
        SOURCE_GONE,
        WRITER_ADMITS,
        PROTECTED,
        NOT_CALLABLE,
        ARGUMENTS_UNFIT,
        NOTHING_EARLIER,
        FORK_KEEPS_NAME,
        VERSION_KEPT,
        LOAD_ERASED,
        NOT_A_FORK,
        NOT_MEASURED,
        ALREADY_MEASURED,
        SEVERAL_PLANS,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> SkillsBody {
    SkillsBody::new()
}
