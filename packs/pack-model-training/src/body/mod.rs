//! The compiled body of the train pack.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body. It holds its own declaration.
#[derive(Clone, Debug)]
pub struct TrainBody {
    declaration: Declaration,
    pin: Pin,
}

impl TrainBody {
    pub fn new() -> TrainBody {
        let declaration = declaration();
        let pin = declaration.pin();
        TrainBody { declaration, pin }
    }
}

impl Default for TrainBody {
    fn default() -> Self {
        TrainBody::new()
    }
}

impl CompiledBody for TrainBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let _ = &self.declaration;
        Err(Refusal::new(words::NO_SUCH_ENTRY, "not built yet"))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, "the pack declares no hook"))
    }
}
