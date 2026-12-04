//! The compiled body: one module for the verbs of the app pack.

use crate::{PACK, declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};

/// The prefix of every row of one app: the artifact's row key, encoded (self-delimiting, so no app's prefix is
/// another's).
pub fn app_prefix(artifact: &RowKey) -> Vec<u8> {
    crate::forms::encode(artifact)
}

pub struct AppBody {
    pin: Pin,
}

impl AppBody {
    pub fn new() -> AppBody {
        AppBody { pin: declaration().pin() }
    }
}

impl Default for AppBody {
    fn default() -> AppBody {
        AppBody::new()
    }
}

fn no_such_entry(name: &Name) -> Refusal {
    Refusal::new(words::NO_SUCH_ENTRY, format!("the {PACK} pack has no verb, job or hook {name}"))
}

impl CompiledBody for AppBody {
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
