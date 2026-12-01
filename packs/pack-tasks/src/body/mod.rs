//! The pack's compiled body: one entry per verb and job, by name.

use crate::{declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

pub struct TasksBody {
    declaration: Declaration,
}

impl TasksBody {
    pub fn new() -> TasksBody {
        TasksBody { declaration: declaration() }
    }
}

impl Default for TasksBody {
    fn default() -> Self {
        TasksBody::new()
    }
}

impl CompiledBody for TasksBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if self.declaration.verbs.iter().any(|verb| &verb.name == name) {
            return Err(Refusal::new(words::NOT_BUILT, format!("the verb {name} is declared and not built yet")));
        }
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the tasks pack has no verb {name}")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
