//! The compiled body of the code mode pack.

use crate::{PACK, declaration, kinds, words};
use core_pack_api::base::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{RecordId, record_key};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The key of a run's call `number`: the run's record key, `/c/`, the number big-endian (a18: the run and the
/// call's number).
pub fn call_key(run: Id, number: u64) -> RowKey {
    RowKey::new(kinds::CALL, [record_key(RecordId(run)).key, b"/c/".to_vec(), number.to_be_bytes().to_vec()].concat())
}

/// The key of a run's end.
pub fn end_key(run: Id) -> RowKey {
    RowKey::new(kinds::RESULT, [record_key(RecordId(run)).key, b"/end".to_vec()].concat())
}

pub struct CodeModeBody {
    #[allow(dead_code)]
    declaration: Declaration,
    pin: Pin,
}

impl CodeModeBody {
    pub fn new() -> CodeModeBody {
        let declaration = declaration();
        CodeModeBody { pin: declaration.pin(), declaration }
    }
}

impl Default for CodeModeBody {
    fn default() -> CodeModeBody {
        CodeModeBody::new()
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the {PACK} pack has no verb, job or hook {name}"))
}

impl CompiledBody for CodeModeBody {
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
