//! The body: one entry per verb. Names commit: every entry refuses until its piece is built.

use crate::{PACK, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

pub struct WebBody(Declaration);

impl WebBody {
    pub fn new() -> WebBody {
        WebBody(crate::declaration())
    }
}

impl Default for WebBody {
    fn default() -> Self {
        WebBody::new()
    }
}

impl CompiledBody for WebBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the {PACK} pack does not run {name} yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
