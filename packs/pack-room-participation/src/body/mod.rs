//! The compiled body of the room pack. Every entry is called by the Gate after it judged the call; a body answers
//! output bytes and a batch, and judges no permission.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body; it holds its own declaration.
#[derive(Clone, Debug)]
pub struct RoomBody {
    declaration: Declaration,
    pin: Pin,
}

impl RoomBody {
    pub fn new() -> RoomBody {
        let declaration = declaration();
        let pin = declaration.pin();
        RoomBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }
}

impl Default for RoomBody {
    fn default() -> RoomBody {
        RoomBody::new()
    }
}

impl CompiledBody for RoomBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(no_such_entry(name))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_such_entry(hook))
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the room pack has no entry {name}"))
}
