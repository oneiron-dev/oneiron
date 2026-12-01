//! The compiled body: one module per group of verbs.

mod writes;

use crate::{declaration, kinds, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{KindDecl, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin, read_input};
use serde::de::DeserializeOwned;
use writes::ClaimWrite;

/// The persona pack's body.
pub struct PersonaBody {
    declaration: Declaration,
    pin: Pin,
}

impl PersonaBody {
    pub fn new() -> PersonaBody {
        let declaration = declaration();
        let pin = declaration.pin();
        PersonaBody { declaration, pin }
    }

    fn kind(&self, name: &Name) -> &KindDecl {
        self.declaration.kinds.iter().find(|k| &k.name == name).expect("a kind this pack declares")
    }

    /// The verb's own form, read off the core's frame as its declaration says.
    fn args<T: DeserializeOwned>(&self, name: &Name, cx: &ActContext, input: &[u8]) -> Result<T, Refusal> {
        let verb = self.declaration.verbs.iter().find(|v| &v.name == name).expect("a verb this pack declares");
        let frame = read_input(verb, &cx.place, input)?;
        postcard::from_bytes(&frame.args).map_err(|e| Refusal::new(words::INPUT_UNREADABLE, format!("{name}: {e}")))
    }
}

impl Default for PersonaBody {
    fn default() -> PersonaBody {
        PersonaBody::new()
    }
}

impl CompiledBody for PersonaBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let write = ClaimWrite { cx, view, memory: core.memory(), subject_kind: self.kind(&kinds::SUBJECT) };
        if name == &verbs::STANDING_PROPOSE || name == &verbs::STANDING_SET {
            write.standing(name, self.kind(&kinds::STANDING), self.args(name, cx, input)?)
        } else if name == &verbs::EXPRESSION_SET || name == &verbs::EXPRESSION_PROPOSE {
            write.expression(name, self.kind(&kinds::EXPRESSION), self.args(name, cx, input)?)
        } else if self.declaration.verbs.iter().any(|v| &v.name == name) {
            // NEED[C1]: every read of this pack decodes a claim, which a body cannot; NEED[R1]: the retract.
            Err(Refusal::new(words::NOT_BUILT, format!("{name} is declared and its body waits for the core (NOTES.md)")))
        } else {
            Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the persona pack has no entry {name}")))
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the persona pack declares no hook {hook}")))
    }
}
