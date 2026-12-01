//! The body: one module for the relation's verbs, one for the notice's entries.

use crate::{PACK, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

pub struct TrustBody {
    declaration: Declaration,
}

impl TrustBody {
    pub fn new() -> TrustBody {
        TrustBody { declaration: crate::declaration() }
    }
}

impl Default for TrustBody {
    fn default() -> TrustBody {
        TrustBody::new()
    }
}

impl CompiledBody for TrustBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let _ = PACK;
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not built yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
