//! The read adapter of a forked child: the instructions its run was started with, in place of those its definition was
//! saved with.
//!
//! Only the instructions come from the recorded context (`agentdef.resolve`, asked for the run). The seat, the slug of
//! the approved endpoint and the persona hole stay those of the definition this seat checked, and the request says the
//! child's prompt by reference as it did. A run that is no child's is not asked for at all.

use super::{decode, done_bytes, frame};
use crate::forms::{IN_CONTEXT, ResolveInput, Resolved, ResolvedInContext, RunRef, SeatRun};
use crate::outside;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::{CoreCalls, InnerCall};

/// The instructions `run` was started with. `None`: the run is no child's or recorded no context (a start from before
/// contexts were recorded, an installation without the read), and its definition's own go as they always did. A word:
/// a context is recorded and this act is not shown it, so the try ends with that word and nothing is sent. The child
/// is the one the run's own reference names, as the dispatcher proved it.
pub(super) fn instructions(
    core: &dyn CoreCalls,
    run: &SeatRun,
) -> Result<Result<Option<String>, Name>, Refusal> {
    let child = match run.run {
        RunRef::Child { child, .. } if run.child.is_some() => child,
        _ => return Ok(Ok(None)),
    };
    let asked = frame(&ResolveInput::Run { child });
    let answer = core.call_verb(&outside::AGENTDEF_RESOLVE, &asked);
    if matches!(&answer, InnerCall::Refused(refusal) if refusal.word == outside::NO_SUCH_VERB) {
        return Ok(Ok(None));
    }
    let bytes = match done_bytes(answer)? {
        Ok(bytes) => bytes,
        Err(word) => return Ok(Err(word)),
    };
    let what = "the answer of agentdef.resolve";
    // What a start changed of the view its child is given is the board's to lay, in every frame the child asks it for.
    let recorded: Option<Resolved> = match bytes.as_slice() {
        [IN_CONTEXT, answer @ ..] => Some(decode::<ResolvedInContext>(answer, what)?.resolved),
        _ => decode(&bytes, what)?,
    };
    Ok(Ok(recorded.map(|recorded| recorded.fields.instructions)))
}
