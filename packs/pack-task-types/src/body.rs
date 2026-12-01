//! The compiled body of the tasktype pack. Every entry is called by the Gate after it judged the call; the body
//! answers bytes and a batch, and writes nothing itself.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body. It holds its own declaration, so its kinds are read from the one source the core carries the
/// pack by.
#[derive(Clone, Debug)]
pub struct TaskTypesBody {
    declaration: Declaration,
    pin: Pin,
}

impl TaskTypesBody {
    pub fn new() -> TaskTypesBody {
        let declaration = declaration();
        let pin = declaration.pin();
        TaskTypesBody { declaration, pin }
    }
}

impl Default for TaskTypesBody {
    fn default() -> Self {
        TaskTypesBody::new()
    }
}

impl CompiledBody for TaskTypesBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let _ = &self.declaration;
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{} is not built yet", name.as_str())))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the pack declares no hook {}", hook.as_str())))
    }
}
