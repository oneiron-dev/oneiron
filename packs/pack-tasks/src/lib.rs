//! The **tasks** pack: a piece of work kept as a promise. One row with a role (task, goal, milestone, habit,
//! check-in, ask), the facts of who owns it, who it is assigned to and who holds it, its results, and its questions
//! to people. A task's state is READ from its facts, its results and its reports ([`state`]); it is stored nowhere.
//!
//! A host adds the pack with two calls: [`declaration`] and [`body`]. Every name the pack declares is a constant of
//! this file; the forms of its verbs, rows and port are in [`forms`].
//!
//! The pure parts, values in and values out: the fold of the facts ([`facts`]), the state as a read ([`state`]), the
//! refusal dial ([`refusal`]), the role tree and a habit's streak ([`tree`]), the ask's rule ([`ask_rule`]), the
//! guard on an ask's text ([`ask_label_guard`]) and the consult's answer ([`consult`]).

pub mod ask_label_guard;
pub mod ask_rule;
mod body;
pub mod consult;
mod declaration;
pub mod facts;
pub mod fork_choice;
pub mod forms;
pub mod refusal;
pub mod revisions;
pub mod state;
pub mod table;
pub mod tree;

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use body::checkin_days as body_checkin_days;

pub use body::TasksBody;

/// The forms of the board's port `board.section`, from the crate of the board pack's published forms (`forms-board`).
pub mod board_forms {
    pub use crate::body::section::{ActorClass, Cell, CellValue, Count, Part, SectionAnswer, SectionLayoutState, SectionRequest, TypedRow, WhoFilter};
}
pub use declaration::{VERSION, declaration};

/// Every form this pack's declaration names, once each, with its Rust type (the FormWalker seam): [`forms::walk`].
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    forms::walk(w)
}

use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("tasks");

/// The scoped peer read used by checked writes.
pub(crate) const HAND_IN_CUT: Name = Name::new("program.hand_in_cut");

/// The recorded wake of the agent-dispatch pack: how the reviewer of a result that waits is told. It starts no run.
pub(crate) const DISPATCH_WAKE: Name = Name::new("dispatch.wake");

/// Its kinds of row. `TASK` is an Entity of Memory's with a text document (the brief); every other kind is a plain
/// table of the pack's own, named as the kind, whose rows are keyed by the stored id of their task and go with it.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One task: the line, the role, the brief and what it waits on. An Entity in Memory's entity table.
    pub const TASK: Name = Name::new("tasks.task");
    /// One fact of a task: owner, assigned, accepted, cancelled, acknowledged. Ids and moments only.
    pub const FACT: Name = Name::new("tasks.fact");
    /// What a try left, or "failed" with the reason.
    pub const RESULT: Name = Name::new("tasks.result");
    /// Progress, a block, a give-back, a decline, an objection, a refusal; a result that waits for its reviewer, each
    /// hand-over of its review, and the line its time is armed about.
    pub const REPORT: Name = Name::new("tasks.report");
    /// One person's word on one ask.
    pub const ANSWER: Name = Name::new("tasks.answer");
    /// How an ask settled: written once for each ask.
    pub const SETTLEMENT: Name = Name::new("tasks.settlement");
    /// One source event retained as evidence, never folded as a task fact.
    pub const ENTRY: Name = Name::new("tasks.entry");
    /// A habit's streak, made again from its check-in children.
    pub const STREAK: Name = Name::new("tasks.streak");
}

/// Its verbs. Each is also the power a caller's Grant must name (a power is a verb's name).
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const CREATE: Name = Name::new("tasks.create");
    pub const ASSIGN: Name = Name::new("tasks.assign");
    pub const REASSIGN: Name = Name::new("tasks.reassign");
    pub const ACCEPT: Name = Name::new("tasks.accept");
    pub const TAKE: Name = Name::new("tasks.take");
    pub const DECLINE: Name = Name::new("tasks.decline");
    pub const REPORT: Name = Name::new("tasks.report");
    pub const GIVE_BACK: Name = Name::new("tasks.give_back");
    pub const PAUSE: Name = Name::new("tasks.pause");
    /// Atomically releases one standing handed-in try and pauses admission by a non-holder adapter.
    /// Sits in NO role preset and grants no steering, resume, or dispatch power.
    pub const PAUSE_HANDED_IN: Name = Name::new("tasks.pause_handed_in");
    pub const REFUSE: Name = Name::new("tasks.refuse");
    pub const FINISH: Name = Name::new("tasks.finish");
    pub const REDO: Name = Name::new("tasks.redo");
    pub const FAIL: Name = Name::new("tasks.fail");
    pub const CANCEL: Name = Name::new("tasks.cancel");
    /// The cancel of a task by one who is not its owner. It is in NO role preset: the vault's Owner holds it (he
    /// holds every power), and whoever he gives it to by name.
    pub const CANCEL_FORCE: Name = Name::new("tasks.cancel.force");
    /// THE GIVING OF A TABLE'S ROWS (row m3-dispatch-many-by-a-seat): several tasks given to several people in ONE
    /// act, by one who need not own them. It is in NO role preset: the vault's Owner holds it, and whoever he gives it
    /// to by name (`grant.give` of this power at the table's place); anyone else is refused `grant.missing_power`.
    pub const DISPATCH: Name = Name::new("tasks.dispatch");
    /// THE STEERING OF A TABLE (row m3-steer-table-inside): one act on the rows at the call's place by one who need
    /// not own them: add a row, change its line, piece, done command or wiring, put it first, last, before or after
    /// another, close it with a reason, reopen it with what is left. Its power is `tasks.dispatch`, the ONE grant of
    /// the table's steering (no second): whoever does not hold it is refused `grant.missing_power` by the Gate.
    pub const STEER: Name = Name::new("tasks.steer");
    pub const ASK: Name = Name::new("tasks.ask");
    pub const CONSULT: Name = Name::new("tasks.consult");
    pub const ASK_WITHDRAW: Name = Name::new("tasks.ask.withdraw");
    pub const ANSWER: Name = Name::new("tasks.answer");
    pub const WAIT: Name = Name::new("tasks.wait");
    pub const CHECKIN: Name = Name::new("tasks.checkin");
    pub const GET: Name = Name::new("tasks.get");
    pub const LIST: Name = Name::new("tasks.list");
    pub const TREE: Name = Name::new("tasks.tree");
    /// A change of a task's line, its brief, its priority or its wiring (what it waits on, whether it is open to take)
    /// after `tasks.create`: by the task's owner, at the
    /// task's place. A changed brief is a new revision; the earlier ones are read by `tasks.brief`.
    pub const REVISE: Name = Name::new("tasks.revise");
    /// One revision of a task's brief (0: the newest), with how many there are and the task's priority.
    pub const BRIEF: Name = Name::new("tasks.brief");
    /// Every try of a task (who, from when, its number) and how each ended, with the words its holder left: the
    /// result, or the reason of the give-back.
    pub const TRIES: Name = Name::new("tasks.tries");
    /// THE QUESTIONS AT A TABLE (row m3-question-rows-inside): the asks at the call's place, each with the row it is
    /// about, the question in full, its asker and its answer (the text, who answered and when). The steering one
    /// answers a question with `tasks.steer`'s Answer.
    pub const QUESTIONS: Name = Name::new("tasks.questions");
    /// The tasks made from a thread or a message (`CreateArgs::origin`) at the call's place, and at each further place
    /// the call names as its reader is shown it: ids and moments, no word of a task. Its power is `tasks.list`, whose
    /// holder is told as much and more: no Grant and no role preset names it.
    pub const BY_ORIGIN: Name = Name::new("tasks.by_origin");
    /// The entry that fills `board.section` with the TASKS section: a read only the core calls.
    pub const BOARD_SECTION: Name = Name::new("tasks.board_section");

    /// The writes a member makes, the reads, and the two verbs only the pack's own jobs run.
    pub const WRITES: &[Name] = &[CREATE, ASSIGN, REASSIGN, ACCEPT, TAKE, DECLINE, REPORT, GIVE_BACK, REFUSE, FINISH, REDO, FAIL, CANCEL, ASK, CONSULT, ASK_WITHDRAW, ANSWER, WAIT, CHECKIN, REVISE];
    pub const READS: &[Name] = &[GET, LIST, TREE, BRIEF, TRIES, QUESTIONS];
}

/// Its jobs; each is also a verb of the same name, run as the pack's own act.
pub mod jobs {
    use core_pack_api::base::register::Name;
    /// Armed for one ask at its "until": settles it by the asker's default, once.
    pub const ASK_CUTOFF: Name = Name::new("tasks.ask.cutoff");
    /// Armed for one watcher task at its due time: writes the watcher's result. Armed beside a result that waits for
    /// its reviewer, at the time the task names: accepts it when no word came.
    pub const WATCH: Name = Name::new("tasks.watch");
    /// Armed for one task that is no watcher, at its due moment: while the task has not ended, wakes the partner the
    /// task keeps, or with none the one it is assigned to.
    pub const DUE: Name = Name::new("tasks.due");
    /// Hears the pack's own kinds: wakes the reviewer a result was put to, and tells the tracker's filler of each
    /// changed task.
    pub const TRACKER_TELL: Name = Name::new("tasks.tracker.tell");
}

/// The port the pack offers: a tracker outside the vault mirrors tasks. ONE pack fills it (`keys::TRACKER_FILLER`).
pub mod ports {
    use core_pack_api::base::register::Name;
    pub const TRACKER: Name = Name::new("tasks.tracker");
    /// A task changed: request `forms::TrackerChanged`, answer `forms::TrackerTold`. Inside the vault.
    pub const TRACKER_CHANGED: Name = Name::new("tasks.tracker.changed");
    /// The port of the pack `board` this pack fills with the TASKS section, its one operation and its forms.
    // The board pack's own names; its crate is a dev-dependency of the tests, which build a frame through it.
    pub const BOARD_SECTION: Name = Name::new("board.section");
    pub const BOARD_SECTION_FILL: Name = Name::new("board.section.fill");
    pub const BOARD_FORM_REQUEST: Name = Name::new("board.form.section_request");
    pub const BOARD_FORM_ANSWER: Name = Name::new("board.form.section_answer");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Definition names, independently selected by fork kind.
    pub const FORK_TEMPLATE: Name = Name::new("tasks.fork_template");
    /// A new task may be taken by a member without an assign. On by default.
    pub const OPEN_TO_TAKE: Name = Name::new("tasks.open_to_take");
    /// The partner written at create and assign for a task a person leads: `companion`, `lead` or `none`.
    pub const PARTNER: Name = Name::new("tasks.partner");
    /// The refusal dial of an agent: `by_vault_kind` (the default), `none`, `voice`, `veto` or `full`.
    pub const REFUSAL: Name = Name::new("tasks.refusal");
    /// After how many milliseconds a person asked is reminded; 0: no reminder. A reminder closes no ask.
    pub const ASK_REMIND_AFTER: Name = Name::new("tasks.ask.remind_after");
    /// What a lapsed consult offers its asker.
    pub const CONSULT_EXPIRY_RECOVERY: Name = Name::new("tasks.consult.expiry_recovery");
    /// RISKY. On: an ask whose text names a key, password, token or payment credential is refused.
    pub const ASK_SECRET_LABEL_GUARD: Name = Name::new("tasks.ask.secret_label_guard");
    /// RISKY. How many other words may stand between the words of a secret's name for the guard to match.
    pub const ASK_SECRET_LABEL_QUALIFIER_WORDS: Name = Name::new("tasks.ask.secret_label_qualifier_words");
    /// RISKY. The pack that fills `tasks.tracker`, by its name; empty: tasks live in the vault only.
    pub const TRACKER_FILLER: Name = Name::new("tasks.tracker.filler");
    /// The page size for `tasks.list` when the caller sets `count` to 0.
    pub const LIST_DEFAULT_COUNT: Name = Name::new("tasks.list.default_count");
}

/// The one effect its writes reach: the pack's rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("tasks.rows");

/// The purposes of the ids the pack makes.
pub mod purposes {
    use super::Purpose;
    /// A task's origin: who made it and by which act.
    pub const TASK: Purpose = Purpose::new("tasks.task");
    /// A fact's own part of its key: the task, the fact's sort and what it names.
    pub const FACT: Purpose = Purpose::new("tasks.fact");
    /// A result's, a report's and an answer's own part of its key: the act that wrote it.
    pub const ROW: Purpose = Purpose::new("tasks.row");
    pub const ALL: &[Purpose] = &[TASK, FACT, ROW];
}

/// The words a done act's receipt of its verbs ends in. Each is said by code (`Answer::ending_in`); the brief's
/// `tasks.proposed` is not declared: a proposal is the core's, and no code of this pack says it.
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const CREATED: Name = Name::new("tasks.created");
    pub const ASSIGNED: Name = Name::new("tasks.assigned");
    pub const ACCEPTED: Name = Name::new("tasks.accepted");
    pub const DECLINED: Name = Name::new("tasks.declined");
    pub const BLOCKED: Name = Name::new("tasks.blocked");
    pub const GIVEN_BACK: Name = Name::new("tasks.given_back");
    pub const DONE: Name = Name::new("tasks.done");
    pub const FAILED: Name = Name::new("tasks.failed");
    pub const CANCELLED: Name = Name::new("tasks.cancelled");
    pub const OBJECTED: Name = Name::new("tasks.objected");
    pub const REFUSED: Name = Name::new("tasks.refused");
    pub const ASKED: Name = Name::new("tasks.asked");
    pub const ANSWERED: Name = Name::new("tasks.answered");
    pub const SETTLED: Name = Name::new("tasks.settled");
    pub const ALL: &[Name] = &[CREATED, ASSIGNED, ACCEPTED, DECLINED, BLOCKED, GIVEN_BACK, DONE, FAILED, CANCELLED, OBJECTED, REFUSED, ASKED, ANSWERED, SETTLED];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The caller does not hold the task: only the holder of its open try makes this move.
    pub const NOT_HOLDER: Name = Name::new("tasks.not_holder");
    /// The try named is closed, or is not the try that stands.
    pub const CLOSED_TRY: Name = Name::new("tasks.closed_try");
    /// Two Assigned facts name different people: nobody is picked and no move but the owner's goes on (his
    /// `tasks.assign` or `tasks.reassign` resolves it). The refusal names the task and both.
    pub const ASSIGNMENT_FORK: Name = Name::new("tasks.assignment_fork");
    /// The person named is not on the project's roster; as a reviewer: is no person of the vault who may accept there.
    pub const NOT_ON_ROSTER: Name = Name::new("tasks.not_on_roster");
    /// The caller is not the task's owner (nor the project's lead).
    pub const NOT_OWNER: Name = Name::new("tasks.not_owner");
    /// The caller is not one of those the ask names, nor the reviewer the result waits for.
    pub const NOT_ASKED: Name = Name::new("tasks.not_asked");
    /// The caller is not the one the task is assigned to.
    pub const NOT_ASSIGNEE: Name = Name::new("tasks.not_assignee");
    /// No task with that id at the call's place (also a task the caller is not shown).
    pub const NO_SUCH_TASK: Name = Name::new("tasks.no_such_task");
    /// The move is not one the task's state allows; the refusal names the state.
    pub const NOT_IN_THAT_STATE: Name = Name::new("tasks.not_in_that_state");
    /// The role may not be a child of the parent's role.
    pub const ROLE_NOT_A_CHILD: Name = Name::new("tasks.role_not_a_child");
    /// The ask's form does not hold together (an option named twice, a default no option, no one asked).
    pub const ASK_MALFORMED: Name = Name::new("tasks.ask_malformed");
    /// The ask's text names a secret; the refusal names the key `tasks.ask.secret_label_guard`.
    pub const ASK_NAMES_A_SECRET: Name = Name::new("tasks.ask_names_a_secret");
    /// The answer names an option the ask does not have.
    pub const NO_SUCH_OPTION: Name = Name::new("tasks.no_such_option");
    /// The refusal dial of the caller does not allow the move.
    pub const REFUSAL_NOT_ALLOWED: Name = Name::new("tasks.refusal_not_allowed");
    /// A text, a list or a tree in the input is over its ceiling.
    pub const INPUT_TOO_LARGE: Name = Name::new("tasks.input_too_large");
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("tasks.input_unreadable");
    /// A stored row of the pack does not read as its form.
    pub const ROW_UNREADABLE: Name = Name::new("tasks.row_unreadable");
    /// The body was called with a name that is not one of its verbs or jobs.
    pub const NO_SUCH_ENTRY: Name = Name::new("tasks.no_such_entry");
    /// The move is declared and not built yet in this version.
    pub const NOT_BUILT: Name = Name::new("tasks.not_built");
    /// The task's brief has no revision of that number.
    pub const NO_SUCH_REVISION: Name = Name::new("tasks.no_such_revision");
    /// The tracker's revise named an edit number the task has moved past (or none): its reason names the number it
    /// expected and the number found; nothing is written (old `task_verb/linear_store.rs`, `Conflict`).
    pub const MOVED_SINCE_READ: Name = Name::new("tasks.moved_since_read");

    pub const ALL: &[Name] = &[
        NOT_HOLDER, CLOSED_TRY, ASSIGNMENT_FORK, NOT_ON_ROSTER, NOT_OWNER, NOT_ASKED, NOT_ASSIGNEE, NO_SUCH_TASK, NOT_IN_THAT_STATE, ROLE_NOT_A_CHILD, ASK_MALFORMED,
        ASK_NAMES_A_SECRET, NO_SUCH_OPTION, REFUSAL_NOT_ALLOWED, INPUT_TOO_LARGE, INPUT_UNREADABLE, ROW_UNREADABLE, NO_SUCH_ENTRY, NOT_BUILT, NO_SUCH_REVISION,
        MOVED_SINCE_READ,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> TasksBody {
    TasksBody::new()
}
