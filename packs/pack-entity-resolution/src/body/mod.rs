//! The compiled body: one module per group of entries.

use crate::{verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};

pub struct ResolveBody {
    pin: Pin,
}

impl ResolveBody {
    pub fn new() -> ResolveBody {
        ResolveBody { pin: crate::declaration().pin() }
    }
}

impl Default for ResolveBody {
    fn default() -> Self {
        ResolveBody::new()
    }
}

impl CompiledBody for ResolveBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let _ = verbs::READ;
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not built yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
