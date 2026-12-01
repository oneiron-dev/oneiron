//! The body: one module per group of verbs.

use crate::{declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body of the affect pack.
pub struct AffectBody {
    decl: Declaration,
}

impl AffectBody {
    pub fn new() -> AffectBody {
        AffectBody { decl: declaration() }
    }
}

impl Default for AffectBody {
    fn default() -> Self {
        AffectBody::new()
    }
}

impl CompiledBody for AffectBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not built yet")))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{hook} is no hook of this pack")))
    }
}
