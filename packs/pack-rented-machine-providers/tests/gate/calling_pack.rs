//! A small pack named `gpu` that offers the port `gpu.rent` with the names and forms gpu-jobs publishes
//! (NAMES[gpu-jobs]) and calls each of its four operations with `rented.gce` named as the filler. It stands in for
//! gpu-jobs in these tests: the request bytes it is handed are the port's request, as they are.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version, read_input};
use pack_rented_machine_providers::gce::PACK as FILLER;
use pack_rented_machine_providers::rent_port::*;

pub const PACK: Name = Name::new("gpu");
pub const CALL_QUOTE: Name = Name::new("gpu.call.quote");
pub const CALL_UP: Name = Name::new("gpu.call.up");
pub const CALL_DOWN: Name = Name::new("gpu.call.down");
pub const CALL_LOOK_UP: Name = Name::new("gpu.call.look_up");
const EFFECT: Name = Name::new("gpu.call_rows");
const WORD: Name = Name::new("gpu.call_refused");

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    d.ports_offered = vec![PortDecl::new(PORT, FORM_UP, FORM_STATE)
        .with(PortOperation::new(QUOTE, Reach::Inside, FORM_QUOTE_ASK, FORM_TERMS))
        .with(PortOperation::new(UP, Reach::Inside, FORM_UP, FORM_STATE))
        .with(PortOperation::new(DOWN, Reach::Inside, FORM_DOWN, FORM_STATE))
        .with(PortOperation::new(LOOK_UP, Reach::Inside, FORM_LOOK_UP, FORM_STATE))];
    let write = |name: Name, input: Name| VerbDecl::write(name, input, FORM_STATE, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]);
    d.verbs = vec![
        VerbDecl::read(CALL_QUOTE, FORM_QUOTE_ASK, FORM_TERMS).calling(PORT, QUOTE),
        write(CALL_UP, FORM_UP).calling(PORT, UP),
        write(CALL_DOWN, FORM_DOWN).calling(PORT, DOWN),
        VerbDecl::read(CALL_LOOK_UP, FORM_LOOK_UP, FORM_STATE).calling(PORT, LOOK_UP),
    ];
    d.words.error_words = vec![WORD];
    d
}

pub struct CallingBody(Declaration);

pub fn body() -> CallingBody {
    CallingBody(declaration())
}

impl CompiledBody for CallingBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let verb = self.0.verbs.iter().find(|verb| &verb.name == name).ok_or_else(|| Refusal::new(WORD, "no such verb"))?;
        let args = read_input(verb, &cx.place, input)?.args;
        let operation = verb.ports[0].operation.clone();
        match core.call_port(&PortCall::new(PORT, operation).filled_by(FILLER), &args, None) {
            PortAnswer::Answered(output) => Ok(Answer { output, ..Answer::default() }),
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            other => Err(other.answered().err().unwrap_or_else(|| Refusal::new(WORD, "the port answered otherwise"))),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
