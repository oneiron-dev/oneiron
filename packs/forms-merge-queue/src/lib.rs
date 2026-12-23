//! The forms of `queue.enter` (a change that asks to land, and the state it moved to) and of `queue.contract.output`.
//! Every other crate that sends or reads one names this crate: `pack-merge-queue` is the publisher, and no other crate
//! spells a type of it. Postcard, the fields and the cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-merge-queue` keeps are in [`kinds`]: a pack that hears or reads one names the constant. To
//! name a kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use serde::{Deserialize, Serialize};

/// The kinds of row `merge-queue` keeps. Each is a table of the pack's own, read by the readers of the repository's
/// row it was written from, and it goes with an erase of that repository.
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

/// The state of a proposal. It moves by the queue's steps and by `queue.withdraw`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ProposalState {
    /// It entered and waits for a batch.
    Queued,
    /// It is in a staged batch whose paths are being checked.
    Staged,
    /// The head names a commit that carries it.
    Landed,
    /// The green pointer names a commit that carries it.
    Green,
    /// It went back to its writer with a failing verdict (`ProposalRow::returned_with`).
    Returned,
    /// It waits for a person: a held review, a removed public name, a landing that did not go through.
    HeldForPerson,
    /// Its writer took it back before it landed.
    Withdrawn,
}

/// `queue.enter`: a change of `code-history` enters. Call it at the repository's project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnterArgs {
    pub repository: Id,
    /// The id of the `code.change`.
    pub change: Id,
    /// The commit the change was made on (the green tree it forked from).
    pub base: Id,
    /// The ids of the `code.file` entities the change touches.
    pub files: Vec<Id>,
    /// The ids of the `code.symbol` entities the change names.
    pub symbols: Vec<Id>,
    /// The try that made the change; `None` for a change no try made (a received push). It is the caller's word
    /// until `made_by_task` proves it.
    pub made_by_try: Option<Id>,
    /// The task of the pack `tasks` whose open try `made_by_try` is. The queue reads the task: the try is kept on
    /// the proposal only when the caller holds it; else the proposal names no try and no hold counts it as its own.
    pub made_by_task: Option<Id>,
}

/// What `queue.enter`, `queue.withdraw` and `queue.land_reviewed` answer: the proposal and its state after the act.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Moved {
    pub proposal: Id,
    pub state: ProposalState,
}

/// `queue.contract.output`: one named output that the last check of `tree` left under `name`. It answers
/// `Option<NamedOutput>`: `None` where the queue holds none, and where the caller is not shown the repository.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContractOutputArgs {
    pub repository: Id,
    /// The id of the `code.commit` whose tree was checked.
    pub tree: Id,
    /// The output's name, as the check's answer named it (`NamedOutput::name`).
    pub name: String,
}
