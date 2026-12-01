//! The body: the verbs and the filler's entry.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};

pub struct VerificationBody {
    pin: Pin,
}

impl VerificationBody {
    pub fn new() -> VerificationBody {
        VerificationBody { pin: declaration().pin() }
    }
}

impl Default for VerificationBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for VerificationBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not built yet")))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("no hook {hook}")))
    }
}
