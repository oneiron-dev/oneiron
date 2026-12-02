//! The **heal** pack (crate `pack-self-heal`): the record of what went wrong in the vault's own working
//! (diagnostics, cases, issues, and the link from each repair to what it mends), the fixed rules that notice it, and
//! which repair may go ahead with no person. It fixes the agent and does not perform the task: no verb of the pack
//! changes a task, a try or a receipt, and the act that mends is always a verb of the pack that owns the mended thing
//! (design choice 1, `// CHOICE[heal-1]`).
//!
//! A host adds the pack with two calls: [`declaration`] and [`body`]. Every name the pack declares is a constant of
//! this file; the forms of its verbs and rows are in [`forms`]. The pure rules ported from the old engine are the
//! modules [`diagnostic`], [`rules`], [`issue`], [`question`], [`residue`] and [`proof`] (`PORTED.md`).

mod body;
mod declaration;
pub mod diagnostic;
pub mod forms;
pub mod issue;
pub mod proof;
pub mod question;
pub mod residue;
pub mod rules;
pub mod tasks_forms;

#[cfg(test)]
mod tests;

pub use body::HealBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("heal");

/// Its kinds of row. `CASE` and `ISSUE` are Entities of Memory's (content); every other kind is a plain table of the
/// pack's own, named as the kind, that holds ids, numbers, typed values and states and no word of the vault.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One typed observation: no text field (the owner's ruling of 14 Oct 2026). Stays on the machine that observed
    /// it (design choice 6). Keyed by its id, or under the case it names.
    pub const DIAGNOSTIC: Name = Name::new("heal.diagnostic");
    /// One failed try: an Entity of Memory's, made from the task's entity, so it goes with the task's erase.
    pub const CASE: Name = Name::new("heal.case");
    /// A filed problem: an Entity of Memory's with a text document (the note).
    pub const ISSUE: Name = Name::new("heal.issue");
    /// The link: this act or proposal mends this case, issue or diagnostic. Keyed under what it mends.
    pub const REPAIR: Name = Name::new("heal.repair");
    /// A person's word on one finding: a real fault, or not. Keyed under the finding.
    pub const LABEL: Name = Name::new("heal.label");
    /// A finding about a person or an agent (and its close): a row under that one's id, so it goes with their erase,
    /// read by the readers of the case it is kept under, else by anyone in its place (its place's anchor).
    pub const DIAGNOSTIC_OF_ACTOR: Name = Name::new("heal.diagnostic_of_actor");
    /// One anchor row per place a finding about an actor was filed at, holding nothing: read by anyone in the place,
    /// it is the source that makes such a finding the place's.
    pub const PLACE: Name = Name::new("heal.place");
}

/// Its verbs. Each is also the power a caller's Grant must name (a power is a verb's name).
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const OBSERVE: Name = Name::new("heal.observe");
    pub const DIAGNOSTIC_CLOSE: Name = Name::new("heal.diagnostic.close");
    pub const REPORT: Name = Name::new("heal.report");
    pub const REPORT_BLOCKED: Name = Name::new("heal.report_blocked");
    pub const ISSUE_CLOSE: Name = Name::new("heal.issue.close");
    pub const ISSUE_DISMISS: Name = Name::new("heal.issue.dismiss");
    pub const CASE_NOTE: Name = Name::new("heal.case.note");
    pub const CASE_HAND: Name = Name::new("heal.case.hand");
    pub const CASE_CLOSE: Name = Name::new("heal.case.close");
    pub const CASE_REOPEN: Name = Name::new("heal.case.reopen");
    pub const REPAIR_LINK: Name = Name::new("heal.repair.link");
    pub const REPAIR_SETTLE: Name = Name::new("heal.repair.settle");
    pub const REVERT_RUN: Name = Name::new("heal.revert_run");
    pub const LABEL: Name = Name::new("heal.label");
    pub const CASE_GET: Name = Name::new("heal.case.get");
    pub const DIAGNOSTICS_LIST: Name = Name::new("heal.diagnostics.list");
    pub const ISSUES_LIST: Name = Name::new("heal.issues.list");
    pub const RESIDUE: Name = Name::new("heal.residue");
    pub const FAILURES_REVIEW: Name = Name::new("heal.failures.review");

    /// The reads: every role that holds the pack holds them.
    pub const READS: &[Name] = &[CASE_GET, DIAGNOSTICS_LIST, ISSUES_LIST, RESIDUE, FAILURES_REVIEW];
}

/// Its jobs and its entry that hears; each is also a verb of the same name, run as the pack's own act.
pub mod jobs {
    use core_pack_api::base::register::Name;
    /// The fixed rules over one window, written as tier 1 (and the typed question where its key is on, G9).
    pub const DETECT: Name = Name::new("heal.detect");
    /// For each applied repair of a tier 1 finding: clean windows, then "proved".
    pub const PROVE: Name = Name::new("heal.prove");
    /// The entry that hears `tasks.result`: a try that ended failed opens one case.
    pub const CASE_OPEN: Name = Name::new("heal.case.open");
}

/// The kinds of another pack this pack hears, as that pack's names file spells them.
pub mod heard {
    use core_pack_api::base::register::Name;
    // NAMES[tasks]: `tasks.result`, a plain table: what a try left, or "failed" with the reason.
    pub const TASKS_RESULT: Name = Name::new("tasks.result");
    // NAMES[tasks]: the task's entity, the source a case is made from.
    pub const TASKS_TASK: Name = Name::new("tasks.task");
}

/// The verbs of other packs this pack calls, as their names files spell them.
pub mod calls {
    use core_pack_api::base::register::Name;
    // NAMES[tasks]: a case handed to a person.
    pub const TASKS_ASK: Name = Name::new("tasks.ask");
    // NAMES[tasks]: the read of one task, at its place (the heard result's task).
    pub const TASKS_GET: Name = Name::new("tasks.get");
    // NAMES[agent-dispatch]: the wake of a diagnoser.
    pub const DISPATCH_WAKE: Name = Name::new("dispatch.wake");
}

/// Its Setting keys. Every one NORMAL but `AUTO`.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The cadence of the jobs `heal.detect` and `heal.prove`: Schedule reads it. The brief's twelve other keys are
    /// published and NOT declared until the code that reads them lands (the lead's word, HEAL-UNREAD-KEYS): the
    /// names page lists each with the need it waits for.
    pub const DETECT_EVERY: Name = Name::new("heal.detect.every");
}

/// The one effect its writes reach: the pack's own rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("heal.rows");

/// The words a done act's receipt ends in.
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const OBSERVED: Name = Name::new("heal.observed");
    pub const CASE_OPENED: Name = Name::new("heal.case_opened");
    pub const REPAIR_PROVED: Name = Name::new("heal.repair_proved");
    pub const REVERTED: Name = Name::new("heal.reverted");
    pub const ALL: &[Name] = &[OBSERVED, CASE_OPENED, REPAIR_PROVED, REVERTED];
}

/// The fingerprint purposes of the pack's ids (the six pure modules' and the spine's).
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// A case's id: from the try's id alone, so the same failed try is one case.
    pub const CASE: Purpose = Purpose::new("heal.case.id");
    /// A repair's id: from what it mends and the act or proposal that mends it.
    pub const REPAIR: Purpose = Purpose::new("heal.repair.id");
    pub const ALL: &[Purpose] = &[
        crate::diagnostic::DIAGNOSTIC_ID_PURPOSE,
        crate::rules::WINDOW_HASH_PURPOSE,
        crate::rules::QUEUE_DEPTH_HASH_PURPOSE,
        crate::rules::CENTROID_CORPUS_PURPOSE,
        crate::issue::REPORT_ISSUE_PURPOSE,
        crate::issue::FINDING_ISSUE_PURPOSE,
        crate::issue::RECURRENCE_PURPOSE,
        crate::question::RECIPE_PURPOSE,
        crate::question::WINDOW_EVIDENCE_PURPOSE,
        crate::proof::OBSERVED_WINDOW_PURPOSE,
        crate::proof::OBSERVED_RUN_PURPOSE,
        CASE,
        REPAIR,
    ];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("heal.input_unreadable");
    /// The body was called with a name that is not one of its verbs or jobs.
    pub const NO_SUCH_ENTRY: Name = Name::new("heal.no_such_entry");
    /// A diagnostic's draft broke one of the old encoder's checks (the message says which).
    pub const DRAFT_REFUSED: Name = Name::new("heal.draft_refused");
    /// A class word outside the pack's closed list (another pack's own class waits for G215).
    pub const CLASS_UNKNOWN: Name = Name::new("heal.class_unknown");
    /// A report's subject, note or references broke the old report's checks (the message says which).
    pub const REPORT_REFUSED: Name = Name::new("heal.report_refused");
    pub const NO_SUCH_DIAGNOSTIC: Name = Name::new("heal.no_such_diagnostic");
    pub const NO_SUCH_CASE: Name = Name::new("heal.no_such_case");
    pub const NO_SUCH_ISSUE: Name = Name::new("heal.no_such_issue");
    pub const NO_SUCH_REPAIR: Name = Name::new("heal.no_such_repair");
    /// A diagnostic already closed.
    pub const ALREADY_CLOSED: Name = Name::new("heal.already_closed");
    /// The writer of a finding closes it, or the proposer of a repair settles it (G76: its lineage too).
    pub const NOT_BY_THE_WRITER: Name = Name::new("heal.not_by_the_writer");
    /// Only the reporter withdraws an issue (a diagnoser closes it as no fault).
    pub const NOT_THE_REPORTER: Name = Name::new("heal.not_the_reporter");
    /// A move a case, an issue or a repair in its state does not take (the message names the state).
    pub const WRONG_STATE: Name = Name::new("heal.wrong_state");
    /// What the verb needs is the record of a run or the Gate's receipts (G15).
    pub const RUN_RECORD_UNREAD: Name = Name::new("heal.run_record_unread");
    /// An inner call of another pack ended refused (the message names it and its word).
    pub const INNER_REFUSED: Name = Name::new("heal.inner_refused");
    /// `heal.report_blocked`: the task is not there, not shown to the caller, or the try named is not its live try
    /// held by the caller: one word for all, so the refusal tells nothing of a task the caller is not shown.
    pub const NO_SUCH_TRY: Name = Name::new("heal.no_such_try");

    pub const ALL: &[Name] = &[
        INPUT_UNREADABLE,
        NO_SUCH_ENTRY,
        DRAFT_REFUSED,
        CLASS_UNKNOWN,
        REPORT_REFUSED,
        NO_SUCH_DIAGNOSTIC,
        NO_SUCH_CASE,
        NO_SUCH_ISSUE,
        NO_SUCH_REPAIR,
        ALREADY_CLOSED,
        NOT_BY_THE_WRITER,
        NOT_THE_REPORTER,
        WRONG_STATE,
        RUN_RECORD_UNREAD,
        INNER_REFUSED,
        NO_SUCH_TRY,
    ];
}

/// The id of the case of one failed try: the entity `heal.case.open` makes from the try's id.
pub fn case_of_try(try_id: core_pack_api::base::fingerprint::Id) -> core_pack_api::base::fingerprint::Id {
    body::case_of_try(try_id)
}

/// The id of the record of a finding about NO actor filed at `place` (its id, the case it is kept under; `actor`: None):
/// the record `heal.observe` writes. A finding about an actor is a row of `heal.diagnostic_of_actor`. Memory's rule for a record's id, spelt again (NEED HEAL-ENTITY-ID).
pub fn diagnostic_record_of(diagnostic: core_pack_api::base::fingerprint::Id, case: Option<core_pack_api::base::fingerprint::Id>, actor: Option<core_pack_api::base::fingerprint::Id>, place: &core_pack_api::rows::scope::Place) -> core_pack_api::base::fingerprint::Id {
    body::diagnostic_record_of(diagnostic, case, actor, place)
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> HealBody {
    HealBody::new()
}
