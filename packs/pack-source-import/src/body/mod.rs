//! The compiled body of the import pack. A body does not write: it answers output bytes and a batch.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body. It holds its own declaration: its kinds and the defaults of its keys are read from there.
#[derive(Clone, Debug)]
pub struct ImportBody {
    declaration: Declaration,
    pin: Pin,
}

impl ImportBody {
    pub fn new() -> ImportBody {
        let declaration = declaration();
        let pin = declaration.pin();
        ImportBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }
}

impl Default for ImportBody {
    fn default() -> ImportBody {
        ImportBody::new()
    }
}

impl CompiledBody for ImportBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(no_such_entry(name))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

pub(crate) fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the import pack has no verb, job or hook {name}"))
}
