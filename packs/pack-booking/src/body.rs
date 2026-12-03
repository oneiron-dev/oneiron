//! The compiled body. In the names commit every entry refuses; the verbs follow piece by piece.

use crate::{declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The body of the booking pack.
pub struct BookingBody {
    declaration: Declaration,
}

impl BookingBody {
    pub fn new() -> BookingBody {
        BookingBody { declaration: declaration() }
    }
}

impl Default for BookingBody {
    fn default() -> Self {
        Self::new()
    }
}

impl CompiledBody for BookingBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(no_such_entry(name))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, &format!("the booking pack has no entry {name}"))
}
