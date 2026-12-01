//! The body: one module per group of verbs.

use crate::PACK;
use crate::declaration::declaration;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};

/// The compiled body of the summary pack.
pub struct SummaryBody {
    pin: Pin,
}

impl SummaryBody {
    pub fn new() -> SummaryBody {
        SummaryBody { pin: declaration().pin() }
    }
}

impl Default for SummaryBody {
    fn default() -> Self {
        SummaryBody::new()
    }
}

impl CompiledBody for SummaryBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(crate::words::NO_SUCH_ENTRY, format!("{PACK} has no entry {name} yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
