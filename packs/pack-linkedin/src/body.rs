//! The entries of the pack. Names commit: the body refuses every entry until it is built.

use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};

/// The word of a direct message in an open conversation (the old manifest's `send_dm`, the channels pack's `send`).
pub const WORD_MESSAGE: &str = "send";
/// The word of a request to connect (the old manifest's `connect_request`).
pub const WORD_CONNECT: &str = "connect";

pub struct LinkedInBody {
    pin: Pin,
}

impl LinkedInBody {
    pub fn new() -> LinkedInBody {
        LinkedInBody { pin: crate::declaration().pin() }
    }
}

impl Default for LinkedInBody {
    fn default() -> Self {
        LinkedInBody::new()
    }
}

impl CompiledBody for LinkedInBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not built yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
