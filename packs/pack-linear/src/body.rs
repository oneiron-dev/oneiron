//! The compiled body of the linear pack. Every entry is called by the Gate after it judged the call, with one
//! context, a narrowed view and the input's frame, and answers output bytes and a `Batch`.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body. It holds its own declaration, read for the verbs' forms and the keys' defaults.
#[derive(Clone, Debug)]
pub struct LinearBody {
    declaration: Declaration,
    pin: Pin,
}

impl LinearBody {
    pub fn new() -> LinearBody {
        let declaration = declaration();
        let pin = declaration.pin();
        LinearBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }
}

impl Default for LinearBody {
    fn default() -> Self {
        LinearBody::new()
    }
}

impl CompiledBody for LinearBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not built yet")))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the linear pack declares no hook {hook}")))
    }
}
