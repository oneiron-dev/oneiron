//! The **merge queue** pack (`queue`): in which order and on which evidence a repository's two pointers advance.
//! The head advances after the fast checks, the green pointer after the slow ones. A batch is checked together, a
//! red batch is cut in halves until the bad change is found, and a person's yes does not turn a failed check into
//! a pass.
//!
//! A host adds the pack with two calls: [`declaration`] and [`body`]. EVERY name the pack declares is a constant
//! of this file. The forms of its verbs and of the port `queue.check` are in [`forms`].
//!
//! The modules of rules over values (no row, no view, no clock, no Setting inside: a value is handed in):
//! [`staging`], [`composition`], [`batch_split`], [`diagnosis`], [`survivors`] (staging in windows and finding the
//! bad change); [`check_inputs`], [`plan`], [`checks`], [`contract_review`], [`contract_oracle`] (a verdict bound
//! to its tree and inputs, and the contract check).

mod body;
pub mod declaration;
pub mod forms;

pub mod batch_split;
pub mod check_inputs;
pub mod checks;
pub mod composition;
pub mod contract_oracle;
pub mod contract_review;
pub mod diagnosis;
pub mod overlap;
pub mod plan;
pub mod staging;
pub mod survivors;

#[cfg(test)]
mod tests;

pub use body::QueueBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("queue");

/// Its kinds of row. Each is a table of the pack's own, read by the readers of the repository's row it was written
/// from, and it goes with an erase of that repository.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A change that entered: who entered it, the files and symbols it names, its state.
    pub const PROPOSAL: Name = Name::new("queue.proposal");
    /// The base a batch was staged on, its proposals in order, its staged paths, every decision of the halving.
    pub const BATCH: Name = Name::new("queue.batch");
    /// One check of one tree: the check's name, the digest of its inputs, its outcome, where it ran, its log.
    pub const VERDICT: Name = Name::new("queue.verdict");
    /// The log of one check: content. A record of Memory's, written from the repository's row.
    pub const VERDICT_LOG: Name = Name::new("queue.verdict_log");
    /// A repository and the symbols one try will touch.
    pub const HOLD: Name = Name::new("queue.hold");
    /// At one tree: the outputs of the declared commands, as the checks of that tree named them. (The public
    /// names and the schemas at a tree wait for `code-history`: nothing reads a tree's files yet.)
    pub const CONTRACT: Name = Name::new("queue.contract");
    /// The queue's own row of one repository: the moment its next step is due (`queue.drive.every`).
    pub const PACE: Name = Name::new("queue.pace");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const ENTER: Name = Name::new("queue.enter");
    pub const WITHDRAW: Name = Name::new("queue.withdraw");
    pub const HOLD_DECLARE: Name = Name::new("queue.hold.declare");
    pub const HOLD_RELEASE: Name = Name::new("queue.hold.release");
    /// Releases a hold whoever declared it. In no preset: the Owner's, or a Grant's.
    pub const HOLD_CLEAR: Name = Name::new("queue.hold.clear");
    pub const STATUS: Name = Name::new("queue.status");
    /// One step of one repository, called by hand.
    pub const DRIVE: Name = Name::new("queue.drive");
    pub const LAND_REVIEWED: Name = Name::new("queue.land_reviewed");
    pub const RECHECK: Name = Name::new("queue.recheck");
    pub const CHECK_RECORD: Name = Name::new("queue.check.record");
    pub const CHECK_REUSE: Name = Name::new("queue.check.reuse");
    /// A read: one named output that a check of one tree left, as far as the queue holds it. In the Member's
    /// preset, and in the Grant the pack asks for itself (a filler reads it inside the queue's own check).
    pub const CONTRACT_OUTPUT: Name = Name::new("queue.contract.output");
    /// The entry of the pack's own work [`super::WORK_STEP`]: only the core calls it.
    pub const STEP: Name = Name::new("queue.step");
    /// The entry of the work that moves ONE pointer once: only the core calls it.
    pub const MOVE: Name = Name::new("queue.move");
}

/// The work of the pack's own: one piece for each proposal that entered; each try is one step of its repository.
pub const WORK_STEP: Name = verbs::STEP;
/// The kind of work that is one guarded move of one pointer: its key is the repository, the batch, the pointer and
/// the commit it moves to, the same at every try.
pub const WORK_MOVE: Name = verbs::MOVE;

/// The pack's two jobs. Each is also a verb of its name, run by the core alone.
pub mod jobs {
    use core_pack_api::base::register::Name;
    /// Armed for one hold at the moment it ends: the hold orders nobody from then on and keeps its symbols.
    pub const HOLD_ENDS: Name = Name::new("queue.hold.ends");
    /// The entry that hears a result of the pack `tasks`: the hold of a try that is no longer its task's open try
    /// ends now.
    pub const TRY_ENDS: Name = Name::new("queue.try.ends");
    /// Armed for the queue's own row of one repository, at the moment its next step is due: its firing enqueues
    /// that step.
    pub const STEP_DUE: Name = Name::new("queue.step.due");
}

/// The port other packs fill, its one operation and its two forms.
pub mod port {
    use core_pack_api::base::register::Name;
    pub const CHECK: Name = Name::new("queue.check");
    /// One check of one tree: request [`crate::forms::CheckRequest`], answer [`crate::forms::CheckAnswer`].
    pub const RUN: Name = Name::new("queue.check.run");
    pub const FORM_REQUEST: Name = Name::new("queue.form.check_request");
    pub const FORM_ANSWER: Name = Name::new("queue.form.check_answer");
    /// The filler names the pack answers itself, inside its body (no call of the port).
    pub const OWN_CONTRACT: &str = "contract";
    pub const OWN_COMMAND: &str = "command";
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    pub const CHECKS_FAST: Name = Name::new("queue.checks.fast");
    pub const CHECKS_SLOW: Name = Name::new("queue.checks.slow");
    pub const SPECULATION_WIDTH: Name = Name::new("queue.speculation.width");
    /// The widest window the width may ask for. Not set by default: a width of any number is taken.
    pub const SPECULATION_WINDOW_MAX: Name = Name::new("queue.speculation.window_max");
    pub const CHECKS_AT_ONCE: Name = Name::new("queue.checks_at_once");
    pub const CHECK_NETWORK: Name = Name::new("queue.check.network");
    pub const CONTRACT_FAILS_ON: Name = Name::new("queue.contract.fails_on");
    pub const PERSON_SEES_REMOVED_PUBLIC_NAME: Name = Name::new("queue.person_sees.removed_public_name");
    pub const REVIEW: Name = Name::new("queue.review");
    pub const REVIEW_CRITICS: Name = Name::new("queue.review.critics");
    pub const REVIEW_VOTES: Name = Name::new("queue.review.votes");
    /// The one filler of `queue.check` whose verdicts are review votes. Unset (the default): no filler's count is a vote.
    pub const REVIEW_FILLER: Name = Name::new("queue.review.filler");
    pub const REUSE_WORLD_CHECKS: Name = Name::new("queue.reuse.world_checks");
    pub const REUSE_PEER_CHECKS: Name = Name::new("queue.reuse.peer_checks");
    pub const BLAME_AFTER: Name = Name::new("queue.blame.after");
    pub const DRIVE_EVERY: Name = Name::new("queue.drive.every");
}

/// The one effect its writes reach: the queue's rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("queue.rows");

/// The names of other packs this pack leans on, as their briefs give them.
pub mod leaned {
    use core_pack_api::base::register::Name;
    // NAMES[code-history]: the two verbs of the pack `code` the queue's step calls, from its brief's declaration.
    // The power of each is its own name: a build declares no power `code.head.advance`.
    pub const CODE_COMMIT_RECORD: Name = Name::new("code.commit.record");
    pub const CODE_POINTER_ADVANCE: Name = Name::new("code.pointer.advance");
    /// A pointer's read verb, and the kind of a repository's row.
    pub const CODE_POINTER_READ: Name = Name::new("code.pointer.read");
    pub const CODE_REPOSITORY: Name = Name::new("code.repository");
    /// The verb of the pack `tasks` the step hands a real overlap off with (its published names page).
    pub const TASKS_CREATE: Name = Name::new("tasks.create");
    /// The read by which a hold's try is proved, and the kind whose rows say that a try ended.
    pub const TASKS_GET: Name = Name::new("tasks.get");
    pub const TASKS_RESULT: Name = Name::new("tasks.result");
    /// The table kind of the reports of the pack `tasks`: a give-back of a try is one (its published names).
    pub const TASKS_REPORT: Name = Name::new("tasks.report");
}

/// The purposes of the ids the pack makes.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// A proposal: the repository and the change.
    pub const PROPOSAL: Purpose = Purpose::new("queue.proposal");
    /// A batch: the repository, the base and its proposals in order.
    pub const BATCH: Purpose = Purpose::new("queue.batch");
    /// A verdict: the repository, the tree, the check's item, the phase and the digest of the inputs.
    pub const VERDICT: Purpose = Purpose::new("queue.verdict");
    /// The one canonical digest of a check's exact inputs.
    pub const CHECK_INPUTS: Purpose = Purpose::new("queue.check_inputs");
    /// A named output of a contract: the tree and the output's name.
    pub const CONTRACT: Purpose = Purpose::new("queue.contract");
    pub const ALL: &[Purpose] = &[PROPOSAL, BATCH, VERDICT, CHECK_INPUTS, CONTRACT];
}

/// The words of its receipts and of its refusals.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const ENTERED: Name = Name::new("queue.entered");
    pub const STAGED: Name = Name::new("queue.staged");
    pub const LANDED: Name = Name::new("queue.landed");
    pub const RETURNED: Name = Name::new("queue.returned");
    pub const HELD: Name = Name::new("queue.held");
    pub const GREEN: Name = Name::new("queue.green");
    pub const ROLLED_BACK: Name = Name::new("queue.rolled_back");
    pub const WITHDRAWN: Name = Name::new("queue.withdrawn");
    pub const NO_CHECK: Name = Name::new("queue.no_check");
    pub const REUSED: Name = Name::new("queue.reused");
    pub const RECEIPTS: &[Name] = &[ENTERED, STAGED, LANDED, RETURNED, HELD, GREEN, ROLLED_BACK, WITHDRAWN, NO_CHECK, REUSED];

    /// The change is not in a state the verb moves it from (not ready, already landed, withdrawn).
    pub const NOT_READY: Name = Name::new("queue.not_ready");
    /// A check ended with no pass and no fail: it could not run, or it gave no verdict.
    pub const CHECK_COULD_NOT_RUN: Name = Name::new("queue.check_could_not_run");
    /// A verdict on the change's tree failed: nobody's yes lands it.
    pub const RED: Name = Name::new("queue.red");
    /// The input's arguments do not decode as the verb's input form, or break one of its bounds.
    pub const INPUT_UNREADABLE: Name = Name::new("queue.input_unreadable");
    /// No such proposal, batch, verdict or hold at the call's place.
    pub const NO_SUCH_ROW: Name = Name::new("queue.no_such_row");
    /// The body was called with a name that is not one of its verbs.
    pub const NO_SUCH_ENTRY: Name = Name::new("queue.no_such_entry");
    /// The value of `queue.speculation.width` is over `queue.speculation.window_max`, where that key is set, or it
    /// stages a batch on more paths than this machine has memory for: a window of `w` changes stages `2^w - 1`
    /// paths. No number in code stands above the Setting.
    pub const WIDTH_OVER_CEILING: Name = Name::new("queue.width_over_ceiling");
    /// The caller does not hold the open try of the task a hold names.
    pub const TRY_NOT_HELD: Name = Name::new("queue.try_not_held");
    /// A hold names no moment it ends at: the caller hands the time, and there is no default.
    pub const HOLD_NAMES_NO_END: Name = Name::new("queue.hold_names_no_end");
    /// The value of a Setting that is a count does not fit one (`queue.review.critics`, `queue.review.votes`): the
    /// step is refused and names the key.
    pub const SETTING_OUT_OF_RANGE: Name = Name::new("queue.setting_out_of_range");
    /// `queue.recheck` of a check that a move of a pointer was judged on, while that move waits for its work or
    /// for a person: the check is asked again after the move ended.
    pub const MOVE_WAITS: Name = Name::new("queue.move_waits");
    pub const ERRORS: &[Name] = &[NOT_READY, CHECK_COULD_NOT_RUN, RED, INPUT_UNREADABLE, NO_SUCH_ROW, NO_SUCH_ENTRY, WIDTH_OVER_CEILING, TRY_NOT_HELD, HOLD_NAMES_NO_END, SETTING_OUT_OF_RANGE, MOVE_WAITS];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> QueueBody {
    QueueBody::new()
}
