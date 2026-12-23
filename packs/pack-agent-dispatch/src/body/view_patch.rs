//! The change of a view beside the choice of a start: the question that says one, and the answer that names every change
//! the start makes, those the chosen definitions keep with it. A start that makes none asks and is answered in the bytes
//! it always was. Nothing here is taken from the answer: the Gate reads the same one, and binds what it says.

use super::*;
use core_pack_api::definition::{ContextPatch, ForkedContext};
use forms_agentdef::{IN_CONTEXT, Patch, ResolveInput, Resolved, ResolvedInContext, VersionRef};

/// What a start asks `agentdef.resolve` for, whose call changes `context` of the view its child is given.
pub(super) fn asked(
    own: VersionRef,
    kind: String,
    template: Option<String>,
    one_shot: Option<Patch>,
    context: Option<&ContextPatch>,
) -> ResolveInput {
    match context {
        None => ResolveInput::Select {
            own,
            kind,
            template,
            one_shot,
        },
        Some(context) => ResolveInput::InContext {
            own,
            kind,
            template,
            one_shot,
            context: Box::new(context.clone()),
        },
    }
}

/// What it is answered.
pub(super) struct Selected {
    pub of: Resolved,
    context: Option<ForkedContext>,
}

impl Selected {
    pub(super) fn plain(of: Resolved) -> Selected {
        let context = None;
        Selected { of, context }
    }

    /// The digest the start is sealed with: of the whole answer.
    pub(super) fn digest(&self) -> ContentHash {
        ContentHash::of(&match &self.context {
            Some(context) => encode(&(&self.of, context)),
            None => encode(&self.of),
        })
    }
}

pub(super) fn choose(
    core: &dyn CoreCalls,
    asked: &ResolveInput,
) -> Result<Option<Selected>, Refusal> {
    let what = "agentdef.resolve";
    let answer = read_bytes(core, &outside::AGENTDEF_RESOLVE, asked)?;
    if let [IN_CONTEXT, answer @ ..] = answer.as_slice() {
        let ResolvedInContext { resolved, context } = decode_exact(answer, what)?;
        return Ok(Some(Selected {
            of: resolved,
            context: Some(context),
        }));
    }
    let resolved: Option<Resolved> = decode_exact(&answer, what)?;
    Ok(resolved.map(Selected::plain))
}
