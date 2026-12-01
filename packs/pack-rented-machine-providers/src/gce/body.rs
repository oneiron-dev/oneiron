//! The body of the GCE pack.

use super::declaration::declaration;
use super::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

pub struct GceBody {
    declaration: Declaration,
}

impl GceBody {
    pub fn new() -> GceBody {
        GceBody { declaration: declaration() }
    }
}

impl Default for GceBody {
    fn default() -> Self {
        GceBody::new()
    }
}

impl CompiledBody for GceBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the GCE pack's entry {name} is not built yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
