//! The compiled body of the correction pack. Every entry is called by the Gate after it judged the call; a body
//! answers output bytes and a batch, and judges no permission.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body; it holds its own declaration.
#[derive(Clone, Debug)]
pub struct CorrectionBody {
    declaration: Declaration,
    pin: Pin,
}

impl CorrectionBody {
    pub fn new() -> CorrectionBody {
        let declaration = declaration();
        let pin = declaration.pin();
        CorrectionBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }
}

impl Default for CorrectionBody {
    fn default() -> CorrectionBody {
        CorrectionBody::new()
    }
}

impl CompiledBody for CorrectionBody {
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

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the correction pack has no entry {name}"))
}
