//! The compiled body of the GPU jobs pack: the verbs and the two loops. A body does not write: it answers
//! output bytes and a batch, and the Gate applies the batch whole or refuses it.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body. It holds its own declaration: the one source of its verbs and its keys' defaults.
#[derive(Clone, Debug)]
pub struct GpuBody {
    declaration: Declaration,
}

impl GpuBody {
    pub fn new() -> GpuBody {
        GpuBody { declaration: declaration() }
    }
}

impl Default for GpuBody {
    fn default() -> GpuBody {
        GpuBody::new()
    }
}

impl CompiledBody for GpuBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the GPU jobs pack has no entry {name} yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
