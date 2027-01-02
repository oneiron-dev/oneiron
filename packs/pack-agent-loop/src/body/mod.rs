//! The body: the read of steps, the four moments, and the three entries of `dispatch.seat`.

pub mod carry;
mod facet;
mod note;
pub mod one_try;
mod program;
pub mod run;
pub mod steps;
pub(crate) mod talk;
pub mod window;

use crate::forms::*;
use crate::{verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
    read_input,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

use std::sync::Arc;

/// What `loop.window` says beside the word when it can build none.
const WINDOW_NOT_SHOWN: &str = "the view shows no text of the row the step is written from, or no \
                                version of the child's definition";

pub struct AgentLoop {
    declaration: Declaration,
    local_steps: Option<Arc<dyn carry::LocalStepSource>>,
    local_tools: Option<Arc<dyn window::LocalToolSource>>,
}

pub fn body() -> AgentLoop {
    AgentLoop {
        declaration: crate::declaration(),
        local_steps: None,
        local_tools: None,
    }
}

/// The body beside [`crate::declaration::declaration_at_the_door`].
pub fn body_at_the_door() -> AgentLoop {
    AgentLoop {
        declaration: crate::declaration::declaration_at_the_door(),
        local_steps: None,
        local_tools: None,
    }
}

/// The body with a host-installed pure local step source, used only when `loop.seat.run` is
/// invoked as a live Gate-proved `dispatch.seat.run` fill; ordinary unbound fills keep the
/// native model path.
pub fn body_with_local_steps(source: impl carry::LocalStepSource + 'static) -> AgentLoop {
    AgentLoop {
        declaration: crate::declaration(),
        local_steps: Some(Arc::new(source)),
        local_tools: None,
    }
}

impl AgentLoop {
    /// This body beside the tools a host installed on this machine, as the host describes them. A run whose recorded
    /// context chose their connectors is offered them in its request; every other run is offered none, as before.
    #[must_use]
    pub fn with_local_tools(self, source: impl window::LocalToolSource + 'static) -> AgentLoop {
        AgentLoop {
            local_tools: Some(Arc::new(source)),
            ..self
        }
    }
}

pub(crate) fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data encodes")
}

pub(crate) fn decode<T: DeserializeOwned>(bytes: &[u8], what: &str) -> Result<T, Refusal> {
    postcard::from_bytes(bytes).map_err(|_| {
        Refusal::new(
            words::UNREADABLE,
            format!("{what} does not read as its form"),
        )
    })
}

impl CompiledBody for AgentLoop {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name == &verbs::CARRY {
            // One call of a try's program, forwarded as the agent's own act (the session of its work).
            let tried = core_pack_api::WorkTry::read(input)?;
            let call: carry::CarriedCall =
                decode(&tried.bytes, "a carried call of a try's program")?;
            return carry::carried_step(core, &call);
        }
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|verb| &verb.name == name)
            .ok_or_else(|| {
                Refusal::new(words::UNREADABLE, format!("{name} is no verb of this pack"))
            })?;
        let args = read_input(verb, &cx.place, input)?.args;
        let output = if name == &verbs::SEAT_DESCRIBE {
            // Our own seat: inside the vault, its run is taken again.
            encode(&SeatDescribed { outside: false })
        } else if name == &verbs::SEAT_NOTE {
            let _: SeatNote = decode(&args, "the request of dispatch.seat.note")?;
            // NEEDS[G162]: a parked run takes no note yet; the wake waits for the agent's next run.
            encode(&SeatNoted { taken: false })
        } else if [
            verbs::MOMENT_WAKE,
            verbs::MOMENT_GENERATE,
            verbs::MOMENT_REPLY,
            verbs::MOMENT_REST,
        ]
        .contains(name)
        {
            let _: MomentAt = decode(&args, "the input of a moment")?;
            Vec::new()
        } else if name == &verbs::WINDOW {
            let asked: WindowAsked = decode(&args, "the input of loop.window")?;
            let kept = crate::steps::kept_steps(view, &asked.run.id);
            let tools = self.local_tools.as_deref();
            let built = window::build(cx, view, core, tools, &asked.run, &kept, None);
            let built = built.map_err(|word| Refusal::new(word, WINDOW_NOT_SHOWN))?;
            encode(&built.window)
        } else if name == &verbs::STEPS {
            steps::steps(cx, view, &args)?
        } else if name == &verbs::TRY {
            return one_try::entry(cx, view, core, &args);
        } else if name == &verbs::SEAT_RUN {
            if let Some(source) = &self.local_steps
                && core.carry_session().is_some()
                && core.agent_run().is_some()
            {
                return carry::run_local_step(cx, core, &args, source.as_ref());
            }
            let kind = self
                .declaration
                .kinds
                .iter()
                .find(|kind| kind.name == crate::kinds::STEP)
                .expect("the pack declares its kind");
            return run::run(cx, view, core, self.local_tools.as_deref(), kind, &args);
        } else {
            return Err(Refusal::new(
                words::UNREADABLE,
                format!("{name} has no entry in this body"),
            ));
        };
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }
}
