//! The compiled body: one module per group of entries, and the parts they share.

use crate::{declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The body of the meetings pack.
pub struct MeetingsBody {
    declaration: Declaration,
}

impl MeetingsBody {
    pub fn new() -> MeetingsBody {
        MeetingsBody { declaration: declaration() }
    }
}

impl Default for MeetingsBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for MeetingsBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not built yet")))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the meetings pack declares no hook {hook}")))
    }
}
