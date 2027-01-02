//! The recorded context of a forked child's run, as its window takes it.
//!
//! A child's start carries an anchor (one version of a definition), never instructions. What the child was started
//! with is recorded on agent-definitions' side, and `agentdef.resolve` answers it through the act's view: the exact
//! versions, root first, the instructions rendered from them, and the models and tool connectors chosen. This pack
//! asks for the RECORDED context of the run it holds (`Run`), at every window it builds, and never for a choice
//! (`Select`): a template, a base or a dial that moved since the start reaches no step. It writes no rendered word
//! anywhere: a step keeps references and fingerprints ([`ContextMade`]).

use super::child_view::{Started, answered, change_digest};
use super::encode;
use super::offered::{LocalToolSource, Offered, offered};
use crate::forms::agentdef::{ResolveInput, Resolved, VersionRef};
use crate::forms::{Bind, ContextMade, RunRef, SeatRun, ToolSpec};
use crate::{outside, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::definition::ForkedContext;
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use core_pack_api::{ActContext, ActInput, CoreCalls, InnerCall};

const PREFIX_DIGEST: Purpose = Purpose::new("loop.prefix.digest");

/// The recorded context of a run, with the tools this step is given of the connectors it chose.
pub(super) struct Context {
    resolved: Resolved,
    /// What the start changed of the view; the board draws it.
    view: Option<ForkedContext>,
    offered: Offered,
}

/// The context `run` was started with. `Ok(None)`: it recorded none (a start from before contexts were recorded, or
/// an installation whose agent-definitions has no such read), and its definition is read as it always was. Err: a
/// context is recorded and this act is not shown all of it. No other definition takes its place: nothing is sent.
pub(super) fn recorded(
    cx: &ActContext,
    core: &dyn CoreCalls,
    tools: Option<&dyn LocalToolSource>,
    run: &SeatRun,
) -> Result<Option<Context>, Name> {
    let Some(child) = child_of(run) else {
        return Ok(None);
    };
    let asked = ActInput {
        args: encode(&ResolveInput::Run { child }),
        ..ActInput::default()
    };
    let started = match core.call_verb(&outside::AGENTDEF_RESOLVE, &asked.encode()) {
        InnerCall::Done(bytes) => answered(&bytes).ok_or(words::DEFINITION_NOT_SHOWN)?,
        InnerCall::Refused(refusal) if refusal.word == outside::NO_SUCH_VERB => None,
        _ => return Err(words::DEFINITION_NOT_SHOWN),
    };
    let context = |(resolved, view): Started| Context {
        offered: offered(cx, core, tools, &resolved.fields.connectors),
        resolved,
        view,
    };
    Ok(started.map(context))
}

/// The child whose run this is: the one the run's own reference names, as the dispatcher proved it. An id out of a
/// message, a definition or a recorded context (`from_child`) is never asked for here.
fn child_of(run: &SeatRun) -> Option<Id> {
    match run.run {
        RunRef::Child { child, .. } if run.child.is_some() => Some(child),
        _ => None,
    }
}

/// The key of a version's entity, by agent-definitions' own rule (its `version_key`).
pub(super) fn version_key(made: &VersionRef) -> RowKey {
    let origin = format!("{}/v{}", made.definition.to_hex(), made.version);
    let version = EntityId::of(&[b"agentdef.definition", origin.as_bytes()]);
    RowKey::by_id(TABLE_ENTITY, version.0)
}

impl Context {
    pub(super) fn kind(&self) -> &str {
        &self.resolved.kind
    }

    /// The effective instructions, already rendered.
    pub(super) fn rendered(&self) -> &str {
        &self.resolved.fields.instructions
    }

    /// The versions the instructions were made from, root first, by their entities.
    pub(super) fn versions(&self) -> Vec<RowKey> {
        self.resolved.chain.iter().map(version_key).collect()
    }

    /// What the program is told of the connectors chosen.
    pub(super) fn declared(&self) -> &str {
        &self.offered.declared
    }

    pub(super) fn specs(&self) -> Vec<ToolSpec> {
        self.offered.specs.clone()
    }

    /// The models the context asks for, in its order. `None`: it asks for none, and the house binds the role. A list
    /// that was asked for and came out empty is an empty list, never the house's own routing.
    fn models(&self) -> Option<&Vec<String>> {
        let change = self.resolved.delta.as_ref();
        let asked = change.is_some_and(|change| change.models.is_some());
        let models = &self.resolved.fields.models;
        (asked || !models.is_empty()).then_some(models)
    }

    pub(super) fn bind(&self) -> Bind {
        let role = outside::MODEL_ROLE.to_owned();
        match self.models() {
            Some(models) => Bind::Scoped {
                role,
                models: models.clone(),
            },
            None => Bind::Role(role),
        }
    }

    /// The evidence of a request whose system text is `system`, the text as it is sent.
    pub(super) fn made(&self, system: &str) -> ContextMade {
        ContextMade {
            kind: self.resolved.kind.clone(),
            prefix: Id::of(PREFIX_DIGEST, &[system.as_bytes()]),
            chain: self.resolved.chain.clone(),
            change: change_digest(&self.resolved, self.view.as_ref()),
            models: self.models().cloned(),
            connectors: self.resolved.fields.connectors.clone(),
            tools: self.offered.named.clone(),
        }
    }
}
