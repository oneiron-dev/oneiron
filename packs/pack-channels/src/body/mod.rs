//! The compiled body of the channels pack: one entry per verb and job.

use crate::{declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The pack's body. It holds its own declaration, to read each verb's frame by, and nothing else.
pub struct ChannelsBody {
    declaration: Declaration,
}

impl ChannelsBody {
    pub fn new() -> ChannelsBody {
        ChannelsBody { declaration: declaration() }
    }
}

impl Default for ChannelsBody {
    fn default() -> ChannelsBody {
        ChannelsBody::new()
    }
}

impl CompiledBody for ChannelsBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the channels pack has no entry for {name} yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
