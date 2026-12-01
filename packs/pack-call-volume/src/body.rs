//! The compiled body of the call-volume pack.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

#[derive(Clone, Debug)]
pub struct VolumeBody {
    declaration: Declaration,
    pin: Pin,
}

impl VolumeBody {
    pub fn new() -> VolumeBody {
        let declaration = declaration();
        let pin = declaration.pin();
        VolumeBody { declaration, pin }
    }
}

impl Default for VolumeBody {
    fn default() -> Self {
        VolumeBody::new()
    }
}

impl CompiledBody for VolumeBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }
    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let _ = &self.declaration;
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not built yet")))
    }
    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{hook}: the pack declares no hook")))
    }
}
