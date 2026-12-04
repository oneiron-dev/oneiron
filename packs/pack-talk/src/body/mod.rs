//! The body: it judges no permission and writes nothing itself; it answers output bytes and a batch, inside the
//! place the Gate judged for its act.

use crate::{declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body of the pack `talk`.
pub struct TalkBody {
    decl: Declaration,
}

impl TalkBody {
    pub fn new() -> TalkBody {
        TalkBody { decl: declaration() }
    }
}

impl Default for TalkBody {
    fn default() -> Self {
        TalkBody::new()
    }
}

/// A refusal with one of the pack's words.
fn refuse(word: Name, why: String) -> Refusal {
    Refusal::new(word, why)
}

fn no_entry(name: &Name) -> Refusal {
    refuse(words::NO_SUCH_ENTRY, format!("{name} is none of this pack's entries"))
}

impl CompiledBody for TalkBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if self.decl.verbs.iter().any(|verb| verb.name == *name) {
            // NEED[G50]: the names are declared first; the bodies follow.
            Err(refuse(words::KEEPER_MISSING, format!("{name} waits for the keeper of the core's kinds of a conversation")))
        } else {
            Err(no_entry(name))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(no_entry(hook))
    }
}
