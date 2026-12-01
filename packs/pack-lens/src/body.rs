//! The body: one entry per verb. It writes nothing itself: it answers output bytes and a batch.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};

/// The compiled body of the lens pack.
pub struct LensBody {
    pin: Pin,
}

impl LensBody {
    pub fn new() -> LensBody {
        LensBody { pin: declaration().pin() }
    }
}

impl Default for LensBody {
    fn default() -> LensBody {
        LensBody::new()
    }
}

impl CompiledBody for LensBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NOT_BUILT, format!("{name} is declared and not built yet")))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{hook} is no hook of this pack")))
    }
}
