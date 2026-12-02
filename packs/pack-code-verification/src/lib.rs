//! The **code verification** pack: one sentence about the code (a statement) is held as a test, a property, a
//! specification or a proof; one action (`raise`) takes it one rung up; a checker pinned before the work is the
//! referee; the result is a sentence with its limits in it, never "bug-free"; a failure comes back as a plain test.
//!
//! It keeps no row of its own (`// CHOICE[FV-no-kind]`): a queue run is the merge queue's verdict with the verdict
//! file as a declared output; a raise, a fault trial and a campaign are tasks of the `tasks` pack; statements and
//! kept counterexamples are files of the repository. What it holds is rules: the judge of a statement list by the
//! direction of its differences ([`direction`]), the verdict file ([`verdict`]), the sentence a result prints as
//! ([`sentence`]), the tools' own audits of assumptions ([`audit`]) and one module per tool ([`adapters`]).
//!
//! A host adds it with [`declaration`] and [`body`]. Every name the pack declares is a constant here.

pub mod adapters;
pub mod audit;
mod body;
mod declaration;
pub mod direction;
pub mod forms;
pub mod sentence;
pub mod verdict;

#[cfg(test)]
mod tests;

pub use body::{ContractOutputArgs, VerificationBody};
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it. The crate is `pack-code-verification`.
pub const PACK: Name = Name::new("verification");

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// The statements of one repository at a tree, each with its rung, its last result as one sentence with the six
    /// lines of what it does not say, `bites` and `next`.
    pub const LIST: Name = Name::new("verification.list");
    /// One statement one rung up: a task with the skill of that step and the caller's cap.
    // CHOICE[FV-verb-name]: the design's `code.checks.raise` sits under `code`, the name of `code-history`.
    pub const RAISE: Name = Name::new("verification.raise");
    /// A statement tried against the parents of the commits that fixed a bug under it and against seeded faults.
    pub const TRY_FAULTS: Name = Name::new("verification.try_faults");
    /// A fuzz campaign with fresh seeds under the caller's budget, off the merge path.
    pub const CAMPAIGN: Name = Name::new("verification.campaign");
    /// The plain test the adapter's `replay` wrote, entered as a change.
    pub const KEEP_COUNTEREXAMPLE: Name = Name::new("verification.keep_counterexample");
    /// The entry that fills `queue.check` of `merge-queue`: the statement list of the candidate judged against
    /// green's by the direction of its differences.
    pub const STATEMENT_LIST: Name = Name::new("verification.statement_list");
}

/// Its Setting keys. All NORMAL (the brief's ruling (a)).
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The differences of the statement list that hold a change for a person.
    pub const PERSON_SEES: Name = Name::new("verification.person_sees");
    /// For Rust, `next` offers Kani's autoharness.
    pub const OFFER_AUTOHARNESS: Name = Name::new("verification.offer.autoharness");
    /// What a solver's limit is counted in: `solver_steps` or `seconds`.
    pub const SOLVER_LIMIT_IN: Name = Name::new("verification.solver.limit_in");
    /// How many seeded faults a fault trial tries; absent: the mutation tool's own count.
    pub const BITES_SEEDED_FAULTS: Name = Name::new("verification.bites.seeded_faults");
    /// At which rung a proof's statement is tried against faults: `one_rung_down` or `at_rung`.
    pub const BITES_PROOF_RUNG: Name = Name::new("verification.bites.proof_rung");
}

/// The values of `verification.person_sees`: the differences of a statement list that weaken it. The direction
/// of each is in [`direction`].
pub mod tokens {
    pub const STATEMENT_REMOVED: &str = "statement_removed";
    pub const STATEMENT_TEXT_CHANGED: &str = "statement_text_changed";
    pub const RUNG_LOWERED: &str = "rung_lowered";
    pub const BOUND_LOWERED: &str = "bound_lowered";
    pub const SAMPLE_COUNT_LOWERED: &str = "sample_count_lowered";
    pub const ASSUMPTION_ADDED: &str = "assumption_added";
    pub const CHECKER_PIN_MOVED: &str = "checker_pin_moved";
    /// Every weakening difference, the default of `verification.person_sees`.
    pub const WEAKENING: [&str; 7] =
        [STATEMENT_REMOVED, STATEMENT_TEXT_CHANGED, RUNG_LOWERED, BOUND_LOWERED, SAMPLE_COUNT_LOWERED, ASSUMPTION_ADDED, CHECKER_PIN_MOVED];
    /// A file of either list was not read (its count of braces, strings or comments does not close): what it
    /// proves cannot be compared, so a person is asked.
    pub const FILE_NOT_READ: &str = "file_not_read";
    /// Green's tree exists and holds no list under the check's name (a check renamed, a green whose check kept no
    /// output): not a first adoption, so a person is asked.
    pub const GREEN_HAS_NO_LIST: &str = "green_has_no_list";
    /// A Cargo file (a `Cargo.toml`, a file under `.cargo/`) differs from green's: it may turn tests off
    /// (`test = false`, `autotests = false`, `required-features`) or thin them (`[env] PROPTEST_CASES`) while the
    /// lists stay equal. The pack reads no Cargo file and decides nothing about its content: a person is asked.
    pub const CARGO_FILE_CHANGED: &str = "cargo_file_changed";
    /// Held whatever `verification.person_sees` holds, last in `person_sees`, in this order: the reader could not
    /// tell, and it never answers "equal". They are no value of the Setting.
    pub const HELD_ALWAYS: [&str; 3] = [FILE_NOT_READ, GREEN_HAS_NO_LIST, CARGO_FILE_CHANGED];
}

/// The words of its receipts and refusals.
pub mod words {
    use core_pack_api::base::register::Name;
    pub const RAISED: Name = Name::new("verification.raised");
    // The brief's `verification.raise_blocked` is not declared: no act of this pack ends in it. What blocked a raise
    // is the result of the raise's task, which the `tasks` pack keeps.
    /// A fault trial was STARTED as a task (the trial's count, `bites`, is the run's, read from its verdict file):
    /// the word says the start, never that faults were tried.
    pub const FAULT_TRIAL_STARTED: Name = Name::new("verification.fault_trial_started");
    pub const CAMPAIGN_STARTED: Name = Name::new("verification.campaign_started");
    pub const COUNTEREXAMPLE_KEPT: Name = Name::new("verification.counterexample_kept");
    /// The change was opened by this act before and its id is not at hand: it is opened, NOT entered; whoever holds
    /// it (`code-history`'s row) enters it with `queue.enter`.
    pub const CHANGE_OPENED_NOT_ENTERED: Name = Name::new("verification.change_opened_not_entered");
    /// The finding's task already stands and has not ended: nothing starts, and the act answers the standing task
    /// and its state.
    pub const FINDING_ALREADY_WORKED: Name = Name::new("verification.finding_already_worked");
    pub const RECEIPT_ALL: &[Name] = &[RAISED, FAULT_TRIAL_STARTED, CAMPAIGN_STARTED, COUNTEREXAMPLE_KEPT, CHANGE_OPENED_NOT_ENTERED, FINDING_ALREADY_WORKED];

    /// No adapter of this build reads the statement's file: a raise, a fault trial or a campaign of it could not be
    /// judged by the queue.
    pub const NO_ADAPTER: Name = Name::new("verification.no_adapter");
    /// No check ran on this tree, or this host has no checker.
    pub const NOT_CHECKED_HERE: Name = Name::new("verification.not_checked_here");
    /// The arguments do not read as the verb's input form, or a stored list does not read.
    pub const INPUT_UNREADABLE: Name = Name::new("verification.input_unreadable");
    /// A raise asked for a rung that is not one step up from where the statement stands.
    pub const NOT_ONE_RUNG_UP: Name = Name::new("verification.not_one_rung_up");
    /// The body was called with a name that is none of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("verification.no_such_entry");
    /// A kept counterexample's `test_path` names no file a tree can hold: empty, absolute, with a `..` step or a
    /// backslash, or not a Rust file. Whether it names a file of the tree `found_on` waits for `code-history`.
    pub const TEST_PATH_NOT_IN_TREE: Name = Name::new("verification.test_path_not_in_tree");
    /// The finding's task ended and was taken again once (the brief's section 6, sentence 6), and that task ended
    /// too: a changed statement, or another rung, is another finding.
    pub const TAKEN_AGAIN_ONCE: Name = Name::new("verification.taken_again_once");
    pub const ERROR_ALL: &[Name] = &[NO_ADAPTER, NOT_CHECKED_HERE, INPUT_UNREADABLE, NOT_ONE_RUNG_UP, NO_SUCH_ENTRY, TEST_PATH_NOT_IN_TREE, TAKEN_AGAIN_ONCE];
}

/// Names of other packs this pack reaches: ports and verbs, spelled from their published names.
pub mod leaned {
    use core_pack_api::base::register::Name;
    /// `merge-queue`'s port and its one operation (`shared/names/merge-queue.md`, section 1).
    pub const PORT_QUEUE_CHECK: Name = Name::new("queue.check");
    pub const OP_QUEUE_CHECK_RUN: Name = Name::new("queue.check.run");
    /// `merge-queue`'s verbs (section 2).
    pub const QUEUE_ENTER: Name = Name::new("queue.enter");
    pub const QUEUE_STATUS: Name = Name::new("queue.status");
    /// The read of a tree's named contract output (section 0b, point 1): the pack's Grant asks it.
    pub const QUEUE_CONTRACT_OUTPUT: Name = Name::new("queue.contract.output");
    /// The queue's refusal of a repository that is not the act's place's (section 0, point 3): read as "not this
    /// place's repository", never as "no earlier list".
    pub const QUEUE_NO_SUCH_ROW: Name = Name::new("queue.no_such_row");
    /// `tasks`' verbs (`shared/names/tasks.md`, section 2).
    pub const TASKS_CREATE: Name = Name::new("tasks.create");
    // NAMES[code-history]: not published yet; the brief's section 2.
    pub const CODE_CHANGE_OPEN: Name = Name::new("code.change.open");
    /// The read of a repository's pointer, as `merge-queue` calls it (its names, section 0, point 4): `queue.status`
    /// reads green through it under every holder on the way, so the pack's Grant asks it, or green reads `None`.
    pub const CODE_POINTER_READ: Name = Name::new("code.pointer.read");
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> VerificationBody {
    VerificationBody::new()
}
