//! The compiled body: one entry per verb. It runs only after the Gate has judged the call.

use crate::{PACK, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body. It holds its own declaration: the one source of its kinds and its verbs' forms.
#[derive(Clone, Debug)]
pub struct HubsBody {
    pub(crate) declaration: Declaration,
    pin: Pin,
}

impl HubsBody {
    pub fn new() -> HubsBody {
        let declaration = crate::declaration();
        let pin = declaration.pin();
        HubsBody { declaration, pin }
    }
}

impl Default for HubsBody {
    fn default() -> HubsBody {
        HubsBody::new()
    }
}

impl CompiledBody for HubsBody {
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
    Refusal::new(words::NO_SUCH_ENTRY, format!("the pack {PACK} has no verb, job or hook {name}"))
}
