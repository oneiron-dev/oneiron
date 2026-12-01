//! The compiled body of the clipboard pack.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body; it holds its own declaration.
#[derive(Clone, Debug)]
pub struct ClipboardBody {
    declaration: Declaration,
    pin: Pin,
}

impl ClipboardBody {
    pub fn new() -> ClipboardBody {
        let declaration = declaration();
        let pin = declaration.pin();
        ClipboardBody { declaration, pin }
    }
}

impl Default for ClipboardBody {
    fn default() -> ClipboardBody {
        ClipboardBody::new()
    }
}

impl CompiledBody for ClipboardBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let _ = &self.declaration;
        Err(no_such_entry(name))
    }

    /// The pack declares no hook.
    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the clipboard pack has no verb, job or hook {name}"))
}
