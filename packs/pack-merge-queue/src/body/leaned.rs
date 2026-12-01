//! The forms of other packs' verbs this body calls, spelt here because a pack's crate names no other pack's crate.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::{ActContext, ActInput, CoreCalls, HeldAct, InnerCall};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

// NAMES[code-history]: the forms of `code.commit.record` and `code.pointer.advance` are not published yet. These
// are read from its brief's one line each ("the evidence that the tree was tested is handed in by the caller";
// "expects the old value; else `code.pointer_moved`").

/// `code.commit.record`: a commit whose tree is `parent`'s with `changes` applied in order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitRecordArgs {
    pub repository: Id,
    pub parent: Id,
    pub changes: Vec<Id>,
    /// The verdicts that say the tree was tested: ids of `queue.verdict` rows.
    pub evidence: Vec<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitRecorded {
    pub commit: Id,
}

/// The two pointers of a repository the queue advances.
pub const POINTER_HEAD: &str = "head";
pub const POINTER_GREEN: &str = "green";

/// `code.pointer.advance`: the pointer moves from `expected` to `to`, or the call is refused `code.pointer_moved`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerAdvanceArgs {
    pub repository: Id,
    pub pointer: String,
    pub expected: Option<Id>,
    pub to: Id,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerAdvanced {
    pub to: Id,
}

/// How a nested call of another pack's verb ended.
pub enum Called<T> {
    Done(T),
    /// The inner act waits for a person.
    Held(HeldAct),
    /// The inner act was applied before (this act ran again): done once, its answer not at hand.
    DoneBefore,
}

/// Calls a verb of another pack at THIS act's place: a place taken from an input would be a wish of the caller.
pub fn call<A: Serialize, T: DeserializeOwned>(cx: &ActContext, core: &dyn CoreCalls, verb: &Name, args: &A) -> Result<Called<T>, Refusal> {
    let frame = ActInput { place: Some(cx.place), args: super::encode(args), ..ActInput::default() };
    match core.call_verb(verb, &super::encode(&frame)) {
        InnerCall::Done(bytes) => super::read(&bytes, "the answer of a nested call").map(Called::Done),
        InnerCall::Held(held) => Ok(Called::Held(held)),
        InnerCall::DoneNotAtHand(_) => Ok(Called::DoneBefore),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}
