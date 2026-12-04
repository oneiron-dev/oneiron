//! The compiled body of the notes pack. Every entry is called by the Gate with one context, a view of one moment
//! and the input's frame, and answers with output bytes and a batch. The power was judged before the body runs.

use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body. It holds its own declaration, so its kinds and its verbs are read from the one source the
/// core carries the pack by.
#[derive(Clone, Debug)]
pub struct NotesBody {
    declaration: Declaration,
    pin: Pin,
}

impl NotesBody {
    pub fn new() -> NotesBody {
        let declaration = declaration();
        let pin = declaration.pin();
        NotesBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }
}

impl Default for NotesBody {
    fn default() -> NotesBody {
        NotesBody::new()
    }
}

impl CompiledBody for NotesBody {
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

pub(crate) fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the notes pack has no verb, job or hook {name}"))
}
