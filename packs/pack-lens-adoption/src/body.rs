//! The body: select, clear, the intent, the regeneration, the reads and the filler of `lens.live`.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

pub struct LensAdoptionBody(Declaration);

impl LensAdoptionBody {
    pub fn new() -> LensAdoptionBody {
        LensAdoptionBody(declaration())
    }
}

impl Default for LensAdoptionBody {
    fn default() -> Self {
        LensAdoptionBody::new()
    }
}

impl CompiledBody for LensAdoptionBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the lens-adoption pack has no entry {name} yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
