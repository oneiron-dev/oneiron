//! The body of the experiment loop: one entry per verb. It reads through the view the Gate narrowed and answers
//! with a batch; it judges no permission and starts nothing.

use crate::{declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

pub struct ExperimentBody(Declaration);

impl ExperimentBody {
    pub fn new() -> ExperimentBody {
        ExperimentBody(declaration())
    }
}

impl Default for ExperimentBody {
    fn default() -> ExperimentBody {
        ExperimentBody::new()
    }
}

impl CompiledBody for ExperimentBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the experiment loop has no entry {name} yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
