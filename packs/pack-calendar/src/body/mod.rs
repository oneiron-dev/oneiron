//! The body of the calendar pack: one module per group of verbs.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body. It holds the declaration it was built with and nothing else.
pub struct CalendarBody(pub(crate) Declaration);

impl CalendarBody {
    pub fn new() -> CalendarBody {
        CalendarBody(declaration())
    }
}

impl Default for CalendarBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for CalendarBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the calendar pack has no entry {name} yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
