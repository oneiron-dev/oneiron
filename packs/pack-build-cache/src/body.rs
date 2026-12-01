//! The body: four verbs. Built piece by piece after the names.

use crate::{declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body of the build cache. It holds its own declaration and keeps no state.
#[derive(Clone, Debug)]
pub struct BuildCacheBody {
    declaration: Declaration,
    pin: Pin,
}

impl BuildCacheBody {
    pub fn new() -> BuildCacheBody {
        let declaration = declaration();
        let pin = declaration.pin();
        BuildCacheBody { declaration, pin }
    }
}

impl Default for BuildCacheBody {
    fn default() -> Self {
        Self::new()
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not an entry of the build cache"))
}

impl CompiledBody for BuildCacheBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let _ = &self.declaration;
        Err(no_such_entry(name))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}
