//! The forms of the port `queue.check`, which `code-verification` fills for the merge queue: a check asked of one tree
//! and its answer, with the fence it ran behind. Every other crate that sends or reads one names this crate:
//! `pack-code-verification` is the publisher, and no other crate spells a type of it. Postcard, the fields and the
//! cases in the order written here. `pack-code-verification` keeps no row of its own, so it has no kind to name here:
//! a run of a check is `pack-merge-queue`'s verdict.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use serde::{Deserialize, Serialize};

/// The two phases of checks. The fast ones gate the head, the slow ones the green pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CheckPhase {
    Fast,
    Slow,
}

/// How one check of one tree ended. Only `Pass` is a pass. `CouldNotRun` (the fence, the tool or the machine
/// failed) and `NoVerdict` (the check ran and could not decide, or hit its limit) are neither a pass nor a
/// failure: they land nothing and move no pointer, and they count against nobody.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CheckOutcome {
    Pass,
    Fail,
    CouldNotRun,
    NoVerdict,
}

/// Behind which fence a check ran. `proved` is false where the machine could not prove the fence held.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fence {
    pub name: String,
    pub proved: bool,
}

/// One named output of a check that a contract compares between two trees (a declared command's output).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedOutput {
    /// The contract's name of this output, as the repository's plan declares it.
    pub name: String,
    /// The command's exit status.
    pub status: i32,
    pub bytes: Vec<u8>,
}

/// The request a filler's entry of `queue.check.run` is handed, as the `args` of its frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckRequest {
    /// The repository: the id of its `code.repository` entity.
    pub repository: Id,
    /// The tree to check: the id of the staged `code.commit` that holds it.
    pub tree: Id,
    /// The commit the tree was staged on. The plan of checks is read from this commit, never from `tree`.
    pub base: Id,
    /// The commit the green pointer names; `None` while green names none.
    pub green: Option<Id>,
    /// The one canonical digest of the exact inputs of this check (`merge-queue`'s `check_inputs::digest`). The answer names it again.
    pub inputs: Id,
    pub phase: CheckPhase,
    /// What follows the first `:` of the Setting's item that named the filler; empty when the item names none.
    pub check: String,
    /// The repository's whole fast list, as the Setting `queue.checks.fast` gives it.
    pub fast: Vec<String>,
    /// The repository's whole slow list, as the Setting `queue.checks.slow` gives it.
    pub slow: Vec<String>,
    /// The value in force of `queue.check.network`: `none`, or the name of the network a command may reach.
    pub network: Name,
    /// With `queue.review` = `review`: how many independent critics must accept (`queue.review.critics`); else 0.
    pub critics: u32,
    /// The most votes one review collects before it is judged (`queue.review.votes`); `u32::MAX` while nobody set it.
    pub votes: u32,
}

/// The answer a filler's entry gives back. A verdict is bound to its tree and inputs: an answer whose `tree` or
/// `inputs` differ from the request is kept as `CouldNotRun`, whatever its outcome says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckAnswer {
    /// The request's `tree`, again.
    pub tree: Id,
    /// The request's `inputs`, again.
    pub inputs: Id,
    pub outcome: CheckOutcome,
    /// The machine the check ran on; `None` when it ran nowhere.
    pub machine: Option<Id>,
    pub fence: Fence,
    /// The check's log. The queue keeps the log of an answer that decides as a record of Memory's, which the
    /// verdict's row names; the log of a "no verdict" answer is not kept.
    pub log: Vec<u8>,
    /// The outputs a contract compares between trees; empty when the check declares none.
    pub outputs: Vec<NamedOutput>,
    /// Why a person must see this change before it lands, one token for each reason; empty: no person is needed.
    /// A reason holds the change for a person; it turns no outcome into a pass.
    pub person_sees: Vec<String>,
    /// The votes a review counted: those that accept, then all of them; 0 and 0 for a check that is no review.
    pub accepts: u32,
    pub votes: u32,
}
