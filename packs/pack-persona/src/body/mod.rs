//! The compiled body: one module per group of verbs.

mod writes;

use crate::forms::board::SectionRequest;
use crate::forms::{StandingBlock, StandingCompileArgs};
use crate::{declaration, keys, kinds, standing, verbs, words};
use core_pack_api::decls::setting::Value;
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

impl PersonaBody {
    /// `persona.standing.compile`. A pair with no name set, or no room kept for it, gives no block, and that needs no
    /// claim read. A block with a name and room is compiled from the live claims of the agent at the world, which a
    /// body cannot read yet (need C1): it refuses `persona.not_built` and refuses no turn.
    fn standing_block(&self, cx: &ActContext, args: StandingCompileArgs) -> Result<Answer, Refusal> {
        let name = cx.settings.get(&keys::STANDING_NAME).and_then(Value::as_text).unwrap_or_default();
        let reserve = cx.settings.get(&keys::STANDING_RESERVE).and_then(Value::as_int).unwrap_or(0);
        let room = standing::room(reserve, args.room_tokens);
        if !standing::names_a_block(name) || room == 0 {
            return Ok(Answer { output: postcard::to_allocvec(&StandingBlock::default()).expect("plain data encodes"), ..Answer::default() });
        }
        // NEED[C1]: the live claims of `args.agent` at `cx.place`, ranked, then `standing::compile(&ranked, room)`.
        Err(Refusal::new(words::NOT_BUILT, "the standing block's claims cannot be read by a pack yet (NOTES.md, C1)"))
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
        } else if name == &verbs::STANDING_COMPILE {
            self.standing_block(cx, self.args(name, cx, input)?)
        } else if name == &verbs::BOARD_SECTION {
            // The board's request, read as `context-board` publishes it; the section is how each person in the room
            // wants to be spoken to, read from their live expression claims (need C1). A refusing filler leaves the
            // section out and the frame is still built.
            let _request: SectionRequest = self.args(name, cx, input)?;
            Err(Refusal::new(words::NOT_BUILT, "the room's expression claims cannot be read by a pack yet (NOTES.md, C1)"))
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
