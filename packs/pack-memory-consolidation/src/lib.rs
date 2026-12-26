//! The **consolidate** pack (slug `memory-consolidation`): it takes candidates and the claims they touch and decides
//! what the vault should now believe: a new claim, more support, a replacement, an open conflict, or nothing yet; and
//! how a claim loses standing. The pack decides and Memory writes; nothing is deleted.
//!
//! A host adds it with [`declaration`] and [`body`]. Every name it declares is a constant here.
//!
//! The pure rules (values in, values out; `PORTED.md` names each module's old file): [`lanes`], [`heads`], [`trust`],
//! [`evidence`], [`quote`], [`preference`], [`strength`], [`cohort`], [`demotion`], [`selection`], [`retry_close`],
//! and [`plan`], the round planned on values up to the list of derived items it would hand to Memory.

pub mod body;
pub mod cohort;
mod declaration;
pub mod demotion;
pub mod evidence;
pub mod forms;
pub mod lanes;
pub mod paging;
pub mod plan;
pub mod preference;
pub mod quote;
pub mod retry_close;
pub mod selection;
pub mod strength;
pub mod trust;

#[cfg(test)]
mod tests;

pub use body::ConsolidateBody;
pub use declaration::{VERSION, declaration, defaults};

/// Every form this pack's declaration names, once each, with its Rust type (the FormWalker seam): [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("consolidate");

/// Its kinds of row and the tables of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One round: the verb that made it, the id of Memory's record of that write, and for each item the cohort, the
    /// head it supported or replaced, the verdict and its basis. No claim text. Read by the readers of its sources.
    pub const ROUND: Name = Name::new("consolidate.round");
    pub const TABLE_ROUND: Name = Name::new("consolidate.round");
    /// A marker at the place of its members: the claims that disagree on one question. A claim in Memory's claim
    /// table, written from its members, so only a reader of every member reads it and an erase of one takes it.
    pub const CONFLICT_OPEN: Name = Name::new("consolidate.conflict.open");
    /// The answer to one marker (keep one, keep both, dismissed, left to a person): appended, the marker stays.
    pub const CONFLICT_RESOLVED: Name = Name::new("consolidate.conflict.resolved");
    /// For one claim: counts of distinct sources and of (sitting, speaker), the last activity, the end of a fresh
    /// quiet window after a restore. Numbers only. Written from its claim and every source it counted; it stays on
    /// the machine that counted it.
    pub const STRENGTH: Name = Name::new("consolidate.strength");
    pub const TABLE_STRENGTH: Name = Name::new("consolidate.strength");
    /// The upkeep's cursor at one place: the moment up to which claims were counted. Numbers only.
    pub const CURSOR: Name = Name::new("consolidate.cursor");
    pub const TABLE_CURSOR: Name = Name::new("consolidate.cursor");
    /// The mark that a claim was restored, until the next run of the upkeep folds it into the claim's strength row
    /// as a fresh quiet window (or drops it when the claim is gone). A moment only; its key hangs on the claim's.
    pub const RESTORED: Name = Name::new("consolidate.restored");
    pub const TABLE_RESTORED: Name = Name::new("consolidate.restored");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Claims the caller may read about one subject, grouped by exact key, then by likeness. No verdict.
    pub const COHORTS: Name = Name::new("consolidate.cohorts");
    /// The round: candidates in, for each what the vault now believes.
    pub const SETTLE: Name = Name::new("consolidate.settle");
    /// One item of a round, or the whole round, taken back.
    pub const REVERT: Name = Name::new("consolidate.revert");
    /// The open markers the caller may read.
    pub const CONFLICT_PAGE: Name = Name::new("consolidate.conflict.page");
    /// The answer to one marker, appended.
    pub const CONFLICT_SETTLE: Name = Name::new("consolidate.conflict.settle");
    /// The least lever that fits, on one claim.
    pub const DEMOTE: Name = Name::new("consolidate.demote");
    /// Memory's archive, for the caller's own generated claim that is live, approved, with nothing pending.
    pub const ARCHIVE: Name = Name::new("consolidate.archive");
    /// Memory's restore; it starts a fresh quiet window.
    pub const RESTORE: Name = Name::new("consolidate.restore");
    /// The strength rows the caller may read, for ordering work.
    pub const STRENGTH_PAGE: Name = Name::new("consolidate.strength.page");
    /// Counts by age and by dispute.
    pub const HEALTH: Name = Name::new("consolidate.health");
    /// The job's own verb: it keeps the strength rows and opens a marker where one claim has two live replacements.
    pub const UPKEEP: Name = Name::new("consolidate.upkeep");
    /// The entry that hears claims and their evidence edges (only the core calls it): the upkeep's pass, sooner than
    /// its cadence. What it is handed only wakes it: the pass reads by written time from the job's one cursor.
    pub const UPKEEP_HEARD: Name = Name::new("consolidate.upkeep.heard");
}

/// The job that keeps the strength rows; also the verb [`verbs::UPKEEP`].
pub const JOB_UPKEEP: Name = verbs::UPKEEP;

/// What a round, a settlement, a demotion, an archive and a restore change: what the vault believes. Unguarded.
pub const EFFECT_BELIEF: Name = Name::new("consolidate.belief");
/// What the upkeep changes: the rows of `consolidate.strength` and its cursor. Unguarded.
pub const EFFECT_STRENGTH_ROWS: Name = Name::new("consolidate.strength_rows");

/// Its Setting keys. Two are RISKY ([`keys::FANOUT_TAINTED`], [`keys::MAY_LIFT_RESTRICTION`]); every other is NORMAL.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Thousandths: the likeness two claims need to share a cohort. It shapes a proposal only.
    pub const COHORT_FLOOR: Name = Name::new("consolidate.cohort.floor");
    pub const SINGLE_VALUED_PREDICATES: Name =
        Name::new("consolidate.single_valued_predicates");
    pub const NORMALIZED_TEXT_PREDICATES: Name =
        Name::new("consolidate.normalized_text_predicates");
    pub const ACCESS_RESTRICTING_PREDICATES: Name =
        Name::new("consolidate.access_restricting_predicates");
    /// A candidate with fewer distinct sources is held and named; its span stays owed.
    pub const MIN_SOURCES: Name = Name::new("consolidate.min_sources");
    /// A candidate younger than this many milliseconds is held and named.
    pub const SOAK_MS: Name = Name::new("consolidate.soak_ms");
    /// Map of thousandths: `type`, `frequency`, `recency`, `variety`. It orders work only.
    pub const STRENGTH_W: Name = Name::new("consolidate.strength.w");
    /// Thousandths of a support: what an opposing source weighs.
    pub const STANCE_OPPOSE: Name = Name::new("consolidate.stance.oppose");
    /// Thousandths: a claim whose strength is below it is offered to the archive pass.
    pub const ARCHIVE_BELOW: Name = Name::new("consolidate.archive.below");
    /// Milliseconds of quiet before a weak claim is offered to the archive pass.
    pub const ARCHIVE_QUIET_MS: Name = Name::new("consolidate.archive.quiet_ms");
    /// Observations before an Observed preference claim is minted.
    pub const OBSERVED_MIN_OBSERVATIONS: Name = Name::new("consolidate.observed.min_observations");
    /// Sittings those observations must span.
    pub const OBSERVED_MIN_SESSIONS: Name = Name::new("consolidate.observed.min_sessions");
    /// Width of parallel work on clean content.
    pub const FANOUT_CLEAN: Name = Name::new("consolidate.fanout.clean");
    /// RISKY. Width of parallel work on content from tools, imports or unknown ancestry; smaller is stricter.
    pub const FANOUT_TAINTED: Name = Name::new("consolidate.fanout.tainted");
    /// RISKY. Whether a settlement may lift a restriction on someone's access; false is stricter.
    pub const MAY_LIFT_RESTRICTION: Name = Name::new("consolidate.conflict.may_lift_restriction");
    /// The cadence of the job [`super::JOB_UPKEEP`]; a change arms it again.
    pub const UPKEEP_EVERY: Name = Name::new("consolidate.upkeep.every");
}

/// The words of this pack.
pub mod words {
    use core_pack_api::base::register::Name;
    /// Receipt: a candidate equal to a head added support.
    pub const SUPPORTED: Name = Name::new("consolidate.supported");
    /// Receipt: a head was replaced.
    pub const REPLACED: Name = Name::new("consolidate.replaced");
    /// Receipt: a marker was opened, or stays open.
    pub const CONFLICT_OPEN: Name = Name::new("consolidate.conflict_open");
    /// Receipt: a candidate was held and named.
    pub const HELD: Name = Name::new("consolidate.held");
    /// Receipt: an item or a round was taken back.
    pub const REVERTED: Name = Name::new("consolidate.reverted");

    /// The pinned source is not at the version the candidate names.
    pub const SOURCE_MOVED: Name = Name::new("consolidate.source_moved");
    /// The quote is not at its span in the pinned source.
    pub const QUOTE_NOT_FOUND: Name = Name::new("consolidate.quote_not_found");
    /// A candidate lies outside the one place of the call.
    pub const NOT_ONE_PLACE: Name = Name::new("consolidate.not_one_place");
    /// The row is no longer as the caller saw it.
    pub const CHANGED_SINCE: Name = Name::new("consolidate.changed_since");
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("consolidate.input_unreadable");
    /// The body was called with a name that is not one of its verbs or jobs.
    pub const NO_SUCH_ENTRY: Name = Name::new("consolidate.no_such_entry");
    /// No such claim, marker or round stands where the caller is shown it.
    pub const NOT_SHOWN: Name = Name::new("consolidate.not_shown");
    /// The archive is only for the caller's own generated claim that is live, approved, with nothing pending.
    pub const NOT_ARCHIVABLE: Name = Name::new("consolidate.not_archivable");
    /// More rows than one call takes (a ceiling in code that keeps the process alive).
    pub const OVER_CEILING: Name = Name::new("consolidate.over_ceiling");
    /// A value of a Setting of this pack does not read as its type.
    pub const SETTING_UNREADABLE: Name = Name::new("consolidate.setting_unreadable");
    /// The part of the verb that was asked for waits for a write the core does not offer yet; nothing was changed.
    pub const NOT_BUILT: Name = Name::new("consolidate.not_built");

    pub const RECEIPTS: &[Name] = &[SUPPORTED, REPLACED, CONFLICT_OPEN, HELD, REVERTED];
    pub const ERRORS: &[Name] =
        &[SOURCE_MOVED, QUOTE_NOT_FOUND, NOT_ONE_PLACE, CHANGED_SINCE, INPUT_UNREADABLE, NO_SUCH_ENTRY, NOT_SHOWN, NOT_ARCHIVABLE, OVER_CEILING, SETTING_UNREADABLE, NOT_BUILT];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> ConsolidateBody {
    ConsolidateBody::new()
}
