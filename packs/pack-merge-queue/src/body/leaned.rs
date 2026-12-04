//! The forms of other packs' verbs this body calls, spelt here because a pack's crate names no other pack's crate.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::{ActContext, ActInput, CoreCalls, HeldAct, InnerCall};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// How the answer of a nested call is read: every byte is the form's, except for a form that says it reads the
/// start of a longer answer.
pub trait Answered: DeserializeOwned {
    fn read_answer(bytes: &[u8]) -> Result<Self, Refusal> {
        super::read(bytes, "the answer of a nested call")
    }
}
impl Answered for CommitRecorded {}
impl Answered for PointerAdvanced {}
impl Answered for Option<PointerSeen> {
    fn read_answer(bytes: &[u8]) -> Result<Self, Refusal> {
        postcard::take_from_bytes::<Option<PointerSeen>>(bytes).map(|(seen, _)| seen).map_err(|_| super::unreadable("the answer of code.pointer.read"))
    }
}
impl Answered for crate::overlap::Created {}

/// `tasks.get`: one task by its id (the names page of the pack `tasks`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRef {
    pub task: Id,
}

/// The START of what `tasks.get` answers (`TaskSeen`), as far as the open try and its holder: the fields in the
/// published order. The rest of the answer (the brief, the result, an ask) is content the queue does not read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskHeld {
    pub task: Id,
    pub line: String,
    pub role: crate::overlap::Role,
    pub state: crate::overlap::TaskState,
    pub ready: bool,
    pub parent: Option<Id>,
    pub waits_on: Vec<Id>,
    pub due: Option<core_pack_api::rows::scope::Moment>,
    pub type_ref: Option<Id>,
    pub owner: Option<Id>,
    pub assignee: Option<Id>,
    /// The holder of the open try, and the try.
    pub holder: Option<Id>,
    pub attempt: Option<Id>,
}

impl Answered for TaskHeld {
    fn read_answer(bytes: &[u8]) -> Result<Self, Refusal> {
        postcard::take_from_bytes::<TaskHeld>(bytes).map(|(held, _)| held).map_err(|_| super::unreadable("the answer of tasks.get"))
    }
}

/// The holder of the open try of `task` and that try, as the real pack `tasks` reads them now. `None`: the task
/// was not read (it is not at the place, or the act is not shown it). `Some(None)`: it was read and has no open try.
pub fn open_try(core: &dyn CoreCalls, task: Id, heard_at: Option<Place>) -> Option<Option<(Id, Id)>> {
    match call_at_the_calls_place::<_, TaskHeld>(core, &crate::leaned::TASKS_GET, &TaskRef { task }, heard_at) {
        Ok(Called::Done(seen)) => Some(seen.holder.zip(seen.attempt)),
        _ => None,
    }
}

/// The commit a pointer of a repository names, as `code-history` reads it in this act; `None` where it names none
/// or the act is not shown it.
pub fn pointer(cx: &ActContext, core: &dyn CoreCalls, repository: Id, pointer: &str) -> Option<Id> {
    match call::<_, Option<PointerSeen>>(cx, core, &crate::leaned::CODE_POINTER_READ, &PointerReadArgs { repository, pointer: pointer.to_owned() }) {
        Ok(Called::Done(seen)) => seen.map(|seen| seen.to),
        _ => None,
    }
}

// NAMES[code-history]: `code.pointer.read` answers where a pointer stands; its form is not published yet and is
// read from the brief's line on the two pointers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerReadArgs {
    pub repository: Id,
    pub pointer: String,
}

/// The START of a pointer's row: the commit it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PointerSeen {
    pub to: Id,
}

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
/// The verbs of `code-history` read their place from the frame, so the frame names the act's place.
pub fn call<A: Serialize, T: Answered>(cx: &ActContext, core: &dyn CoreCalls, verb: &Name, args: &A) -> Result<Called<T>, Refusal> {
    call_framed(core, verb, args, Some(cx.place))
}

/// Calls a verb that acts AT THE CALL'S PLACE (every verb of the pack `tasks`). For an act at the same place the
/// frame names no place: a person's act that names one is refused `pack.input_frame`. Only the pack's own entry
/// that hears names one, the place of the heard row it read in the same act.
pub fn call_at_the_calls_place<A: Serialize, T: Answered>(core: &dyn CoreCalls, verb: &Name, args: &A, heard_at: Option<Place>) -> Result<Called<T>, Refusal> {
    call_framed(core, verb, args, heard_at)
}

fn call_framed<A: Serialize, T: Answered>(core: &dyn CoreCalls, verb: &Name, args: &A, place: Option<Place>) -> Result<Called<T>, Refusal> {
    let frame = ActInput { place, args: super::encode(args), ..ActInput::default() };
    match core.call_verb(verb, &super::encode(&frame)) {
        InnerCall::Done(bytes) => T::read_answer(&bytes).map(Called::Done),
        InnerCall::Held(held) => Ok(Called::Held(held)),
        InnerCall::DoneNotAtHand(_) => Ok(Called::DoneBefore),
        InnerCall::Refused(refusal) => Err(refusal),
    }
}
