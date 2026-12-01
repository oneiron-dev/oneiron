//! The body: one entry per verb and job. Every row is written through Memory's moves or as a draft of the pack's own
//! table; the body answers a batch and the Gate applies it whole.

use crate::{declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body of the pack.
pub struct SavedQueryBody {
    declaration: Declaration,
}

impl SavedQueryBody {
    pub fn new() -> SavedQueryBody {
        SavedQueryBody { declaration: declaration() }
    }
}

impl Default for SavedQueryBody {
    fn default() -> Self {
        SavedQueryBody::new()
    }
}

impl CompiledBody for SavedQueryBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{} is not built yet", name.as_str())))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
