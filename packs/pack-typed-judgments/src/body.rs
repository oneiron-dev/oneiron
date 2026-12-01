//! The compiled body of the judge pack.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body. It holds its own declaration, so the defaults of its keys are read from the one source.
#[derive(Clone, Debug)]
pub struct JudgeBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for JudgeBody {
    fn default() -> Self {
        Self::new()
    }
}

impl JudgeBody {
    pub fn new() -> JudgeBody {
        let declaration = declaration();
        let pin = declaration.pin();
        JudgeBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }
}

impl CompiledBody for JudgeBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the judge pack declares no hook {hook}")))
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the judge pack has no entry {name}")))
    }
}
