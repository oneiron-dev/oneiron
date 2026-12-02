//! The compiled body of the pack `browser`.

use crate::{declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};

pub struct BrowserBody {
    pin: Pin,
}

impl BrowserBody {
    pub fn new() -> BrowserBody {
        BrowserBody { pin: declaration().pin() }
    }
}

impl Default for BrowserBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for BrowserBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the pack browser has no entry {name}")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
