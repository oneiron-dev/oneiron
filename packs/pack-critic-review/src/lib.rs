//! The **critic** pack: one piece of finished work is reviewed by several critics. Each critic is a
//! child run started through `dispatch.spawn` with the narrowing "propose only"; it adds its findings
//! in its own run. A triage joins the doubles (one flaw at one place is one finding), ranks what is
//! left and says accept, revise or discard, naming the weight it used for each critic and where that
//! weight came from. An outcome records what became of the work, and its anchor or that it has none (refused
//! while `critic.outcome.needs_anchor` is on): agreement among critics is no anchor.
//!
//! Every row it writes is a row of a derived table of its own, written with the rows of Memory's it was
//! made from: an erase of the reviewed row reaches the review, its findings, the triage made from them
//! and the outcome of that triage, with this body switched off. (The brief names the finding, the triage
//! and the outcome as records of Memory's; the kinds are tables until CRIT-DERIVED-SOURCE is open through
//! the Gate: NOTES.md, "The kinds as records".)

mod body;
mod declaration;
pub mod forms;
pub mod rules;

#[cfg(test)]
mod tests;

pub use body::CriticBody;
pub use declaration::declaration;

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("critic");

/// Its kinds of row: each a derived table of the pack's own, read by the readers of its sources.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One review of one reviewed row: the critics asked, their lenses, the text they were told.
    pub const REVIEW: Name = Name::new("critic.review");
    /// One critic's finding on the reviewed work: what, where, how severe, how sure.
    pub const FINDING: Name = Name::new("critic.finding");
    /// The verdict, the findings it joined and ranked, the weight used for each critic and its source.
    pub const TRIAGE: Name = Name::new("critic.triage");
    /// What became of the reviewed work, with its anchor.
    pub const OUTCOME: Name = Name::new("critic.outcome");
    /// The reviews of one reviewed row: that row's fingerprint, `/`, the review's id. Ids only.
    pub const REVIEW_OF: Name = Name::new("critic.review_of");
    /// One row for each finding written for a review: the review's id, `/`, the finding's id. Ids only, written
    /// once with the finding: the count of these rows is the count of the review's findings on every machine.
    pub const FINDING_ID: Name = Name::new("critic.finding_id");
}

/// Its verbs. Each is also the power a caller's Grant must name (a power is a verb's name).
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const REVIEW_RUN: Name = Name::new("critic.review.run");
    pub const FINDING_ADD: Name = Name::new("critic.finding.add");
    pub const TRIAGE_MAKE: Name = Name::new("critic.triage.make");
    pub const OUTCOME_RECORD: Name = Name::new("critic.outcome.record");
    /// The Owner's verdict as an outcome's anchor: its power sits in no role preset, so only the Owner, or a Grant
    /// of his that names it, reaches it.
    pub const OUTCOME_OWNER_VERDICT: Name = Name::new("critic.outcome.owner_verdict");
    pub const GET: Name = Name::new("critic.get");
    pub const LIST: Name = Name::new("critic.list");
    /// The entry that hears `tasks.result`: a reviewed task that reads as done is an outcome with that anchor.
    pub const OUTCOME_HEARD: Name = Name::new("critic.outcome.heard");
}

/// Its Setting keys (all NORMAL: ruling (a) of the brief).
pub mod keys {
    use core_pack_api::base::register::Name;
    /// How often, per mille, a critic with little record is asked so that its record can grow.
    pub const EXPLORE: Name = Name::new("critic.explore");
    /// The guard of CRIT-I2: on, an outcome needs an anchor.
    pub const OUTCOME_NEEDS_ANCHOR: Name = Name::new("critic.outcome.needs_anchor");
    /// The longest reference to a candidate, to evidence or to provenance.
    pub const REF_BYTES_MAX: Name = Name::new("critic.ref_bytes_max");
    /// The longest id of an artifact or of a run named in a review.
    pub const ID_BYTES_MAX: Name = Name::new("critic.id_bytes_max");
    /// The longest name of a kind of flaw.
    pub const FLAW_KIND_BYTES_MAX: Name = Name::new("critic.flaw_kind_bytes_max");
    /// The longest id of a lens (old `MAX_ID_BYTES` of the lens catalog).
    pub const LENS_BYTES_MAX: Name = Name::new("critic.lens_bytes_max");
    /// The longest suggested edit (old `MAX_SUGGESTED_EDIT_BYTES`).
    pub const EDIT_BYTES_MAX: Name = Name::new("critic.edit_bytes_max");
}

/// The one effect its writes reach: its rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("critic.rows");

/// The verbs and kinds of other packs it leans on, spelt as their names pages give them.
pub mod others {
    use core_pack_api::base::register::Name;
    // NAMES[agent-dispatch]: published (shared names page of agent-dispatch); the pack has not landed.
    pub const DISPATCH_SPAWN: Name = Name::new("dispatch.spawn");
    /// Published by `tasks` (shared/names/tasks.md, section 4): the plain table this pack hears.
    pub const TASKS_RESULT: Name = Name::new("tasks.result");
    /// Read when `outcome-attribution` is installed; "no such verb" reads as equal weights.
    // NAMES[outcome-attribution]: built against its brief; read when installed, not waited for.
    pub const ATTRIBUTION_RELIABILITY: Name = Name::new("attribution.reliability");
    /// Read when `task-types` is installed; "no such verb" reads as no type (shared/names/task-types.md).
    pub const TASKTYPE_OF: Name = Name::new("tasktype.of");
    /// The unit a critic's paid calls are counted in (shared/names/model-routing.md).
    pub const UNIT_MICRO_USD: Name = Name::new("model.unit.micro_usd");
}

/// The words a done act's receipt of this pack ends in (the brief's `reviewing`, `found`, `triaged`, `anchored`).
pub mod receipts {
    use core_pack_api::base::register::Name;
    /// `critic.review.run`: the critics are started.
    pub const REVIEWING: Name = Name::new("critic.reviewing");
    /// `critic.finding.add`: a finding was written.
    pub const FOUND: Name = Name::new("critic.found");
    /// `critic.triage.make`: a triage was written.
    pub const TRIAGED: Name = Name::new("critic.triaged");
    /// An outcome WITH an anchor stands (by a verb or by the entry that hears).
    pub const ANCHORED: Name = Name::new("critic.anchored");
    pub const ALL: &[Name] = &[REVIEWING, FOUND, TRIAGED, ANCHORED];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// An outcome with no anchor while `critic.outcome.needs_anchor` is on.
    pub const NO_ANCHOR: Name = Name::new("critic.no_anchor");
    /// The input's arguments do not decode as the verb's input form, or break a shape rule.
    pub const INPUT_UNREADABLE: Name = Name::new("critic.input_unreadable");
    /// A text, a reference, an id or a list over its bound.
    pub const INPUT_TOO_LARGE: Name = Name::new("critic.input_too_large");
    /// No review (or triage) with that id at the call's place.
    pub const NO_SUCH_REVIEW: Name = Name::new("critic.no_such_review");
    /// The reviewed row is not at hand at the call's place.
    pub const NO_SUCH_SUBJECT: Name = Name::new("critic.no_such_subject");
    /// The caller of `critic.finding.add` is not proved to be a critic's run of that review: every caller today, as
    /// the core hands a body no run of its act (G76, G31).
    pub const NOT_A_CRITIC_HERE: Name = Name::new("critic.not_a_critic_here");
    /// `critic.outcome.owner_verdict` from an actor that is no human person.
    pub const NOT_A_PERSON: Name = Name::new("critic.not_a_person");
    /// `critic.outcome.owner_verdict` from a person who is not an Owner, or inside another pack's act.
    pub const NOT_THE_OWNER: Name = Name::new("critic.not_the_owner");
    /// A served row a finding names is no record or entity of Memory's at hand at the call's place.
    pub const NO_SUCH_SERVED_ROW: Name = Name::new("critic.no_such_served_row");
    /// The caller of `critic.triage.make` is shown fewer findings than the review's count of findings written.
    pub const TRIAGE_NOT_WHOLE: Name = Name::new("critic.triage.not_whole");
    /// A read of another pack (`attribution.reliability`, `tasktype.of`) was held for a person, or done with no
    /// answer at hand: the triage is not made on a weight or a type it could not read.
    pub const READ_NOT_AT_HAND: Name = Name::new("critic.read_not_at_hand");
    /// A held-out run or an audit named as an anchor is no row of Memory's at hand at the call's place.
    pub const NO_SUCH_ANCHOR: Name = Name::new("critic.no_such_anchor");
    /// A stored row of this pack does not read in its form.
    pub const ROW_UNREADABLE: Name = Name::new("critic.row_unreadable");
    /// The body was called with a name that is not one of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("critic.no_such_entry");

    pub const ERRORS: &[Name] =
        &[
            NO_ANCHOR,
            INPUT_UNREADABLE,
            INPUT_TOO_LARGE,
            NO_SUCH_REVIEW,
            NO_SUCH_SUBJECT,
            NOT_A_CRITIC_HERE,
            NOT_A_PERSON,
            NOT_THE_OWNER,
            NO_SUCH_ANCHOR,
            NO_SUCH_SERVED_ROW,
            TRIAGE_NOT_WHOLE,
            READ_NOT_AT_HAND,
            ROW_UNREADABLE,
            NO_SUCH_ENTRY,
        ];
}

/// The purposes its fingerprints are made for (an id is made from who named the thing and by what).
pub mod purposes {
    use core_pack_api::base::register::Name;
    /// The repeat key of a critic's spawn: from the review and the critic (CRIT-I5). Not the child's id: the review
    /// keeps the child `dispatch.spawn` answered.
    pub const CRITIC_RUN: Name = Name::new("critic.run.id");
    /// A flaw's identity: the reviewed row, the flaw's kind and its place in the work.
    pub const FLAW: Name = Name::new("critic.flaw.id");
    /// The ids of the rows an act writes, each from the act (`cx.act`): a repeat of the act names the same row.
    pub const REVIEW: Name = Name::new("critic.review.id");
    pub const FINDING: Name = Name::new("critic.finding.id");
    pub const TRIAGE: Name = Name::new("critic.triage.id");
    pub const OUTCOME: Name = Name::new("critic.outcome.id");
    /// A reviewed row's fingerprint: the first part of a key of `critic.review_of`.
    pub const SUBJECT: Name = Name::new("critic.subject.id");
    pub const ALL: &[Name] = &[CRITIC_RUN, FLAW, REVIEW, FINDING, TRIAGE, OUTCOME, SUBJECT];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> CriticBody {
    CriticBody::new()
}
