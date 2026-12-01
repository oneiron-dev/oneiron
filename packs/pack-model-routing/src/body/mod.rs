//! The compiled body: one entry for every verb and job the declaration names.

use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};

/// The body of the model routing pack. It holds its own declaration and nothing else: no state of the process.
pub struct ModelBody {
    declaration: Declaration,
}

impl ModelBody {
    pub fn new() -> ModelBody {
        ModelBody { declaration: crate::declaration() }
    }
}

impl Default for ModelBody {
    fn default() -> ModelBody {
        ModelBody::new()
    }
}

impl CompiledBody for ModelBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let no_such_verb = || Refusal::new(words::NO_SUCH_VERB, format!("the model pack has no verb {name}"));
        let verb = self.declaration.verbs.iter().find(|verb| &verb.name == name).ok_or_else(no_such_verb)?;
        let _args = read_input(verb, &cx.place, input)?.args;
        Err(no_such_verb())
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
