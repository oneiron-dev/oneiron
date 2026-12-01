//! The compiled body of the speaker pack.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body. It holds its own declaration.
#[derive(Clone, Debug)]
pub struct SpeakerBody {
    declaration: Declaration,
    pin: Pin,
}

impl SpeakerBody {
    pub fn new() -> SpeakerBody {
        let declaration = declaration();
        let pin = declaration.pin();
        SpeakerBody { declaration, pin }
    }
}

impl Default for SpeakerBody {
    fn default() -> Self {
        SpeakerBody::new()
    }
}

impl CompiledBody for SpeakerBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let _ = (cx, view, input, core, &self.declaration);
        Err(Refusal::new(words::NO_SUCH_ENTRY, name.as_str()))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, hook.as_str()))
    }
}
