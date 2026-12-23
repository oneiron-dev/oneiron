//! What the start of a run changed of the view its model is shown, beside the rest of its recorded context.
//!
//! The board lays that change itself, from what the Gate bound to the run, and hands back why its frame is as it is; this
//! pack lays nothing and asks for no view but the run's own. Here the answer that names the change is read, and the
//! evidence of a step is made to tell a run that has one from a run that has none, or another.

use super::encode;
use crate::forms::agentdef::{IN_CONTEXT, Resolved, ResolvedInContext};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::definition::ForkedContext;

const CHANGE_DIGEST: Purpose = Purpose::new("loop.context_change.digest");

/// What a run was started with, and what of the view its start changed.
pub(super) type Started = (Resolved, Option<ForkedContext>);

/// The answer to what a recorded run was started with. `Some(None)`: nothing was recorded. `None`: it does not read.
pub(super) fn answered(bytes: &[u8]) -> Option<Option<Started>> {
    if let [IN_CONTEXT, answer @ ..] = bytes {
        let (read, rest) = postcard::take_from_bytes::<ResolvedInContext>(answer).ok()?;
        let started = (read.resolved, Some(read.context));
        return rest.is_empty().then_some(Some(started));
    }
    let resolved = postcard::from_bytes::<Option<Resolved>>(bytes).ok()?;
    Some(resolved.map(|resolved| (resolved, None)))
}

/// The digest of all that the start of a run changed: of the definition, and of the view. `None`: nothing.
pub(super) fn change_digest(resolved: &Resolved, view: Option<&ForkedContext>) -> Option<Id> {
    let delta = resolved.delta.as_ref().map(encode);
    match (delta, view) {
        (None, None) => None,
        (Some(delta), None) => Some(Id::of(CHANGE_DIGEST, &[&delta])),
        (delta, Some(view)) => {
            let delta = delta.unwrap_or_default();
            Some(Id::of(CHANGE_DIGEST, &[&delta, &encode(view)]))
        }
    }
}
