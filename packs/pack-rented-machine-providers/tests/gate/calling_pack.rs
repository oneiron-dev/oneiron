//! A gpu.rent offerer for all three providers. Each vault owns its create receipts.

use std::sync::{Arc, Mutex};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::store::View;
use core_pack_api::{
    GrantAsked, ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration,
    EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl,
    PortOperation, Reach, Undo, VerbDecl, Version, read_input,
};
use pack_rented_machine_providers::rent_port::*;

pub const PACK: Name = Name::new("gpu");
pub const CALL_QUOTE: Name = Name::new("gpu.call.quote");
pub const CALL_UP: Name = Name::new("gpu.call.up");
pub const CALL_DOWN: Name = Name::new("gpu.call.down");
pub const CALL_LOOK_UP: Name = Name::new("gpu.call.look_up");
pub const UP_TOLD_ENTRY: Name = Name::new("gpu.box.up_told");
const EFFECT: Name = Name::new("gpu.call_rows");
const WORD: Name = Name::new("gpu.call_refused");

fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    d.ports_filled = vec![PORT];
    d.grant_asked = GrantAsked { powers: [UP_TOLD_ENTRY].into_iter().collect() };
    d.ports_offered = vec![PortDecl::new(PORT, FORM_UP, FORM_STATE)
        .with(PortOperation::new(QUOTE, Reach::Inside, FORM_QUOTE_ASK, FORM_TERMS))
        .with(PortOperation::new(UP, Reach::Inside, FORM_UP, FORM_STATE))
        .with(PortOperation::new(DOWN, Reach::Inside, FORM_DOWN, FORM_STATE))
        .with(PortOperation::new(LOOK_UP, Reach::Inside, FORM_LOOK_UP, FORM_STATE))
        .with(PortOperation::new(UP_TOLD, Reach::Inside, FORM_UP_TOLD, FORM_NOTHING))
        .with(PortOperation::new(REPORT, Reach::Inside, FORM_REPORT, FORM_NOTHING))];
    let write = |name, input, output| {
        VerbDecl::write(name, input, output, classes::REVERSIBLE_WORK, Undo::Unstated, &[EFFECT])
    };
    d.verbs = vec![
        VerbDecl::read(CALL_QUOTE, FORM_QUOTE_ASK, FORM_TERMS).calling(PORT, QUOTE),
        write(CALL_UP, FORM_UP, FORM_STATE).calling(PORT, UP),
        write(CALL_DOWN, FORM_DOWN, FORM_STATE).calling(PORT, DOWN),
        VerbDecl::read(CALL_LOOK_UP, FORM_LOOK_UP, FORM_STATE).calling(PORT, LOOK_UP),
        write(UP_TOLD_ENTRY, FORM_UP_TOLD, FORM_NOTHING).filling(PORT, UP_TOLD),
    ];
    d.words.error_words = vec![WORD];
    d
}

#[derive(Clone)]
pub struct CallingBody {
    pub declaration: Declaration,
    filler: Name,
    pub heard: Arc<Mutex<Vec<UpTold>>>,
}

impl CallingBody {
    pub fn new(filler: Name) -> Self {
        Self { declaration: declaration(), filler, heard: Arc::default() }
    }
}

impl CompiledBody for CallingBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self.declaration.verbs.iter().find(|verb| &verb.name == name);
        let verb = verb.ok_or_else(|| Refusal::new(WORD, "no such verb"))?;
        let args = read_input(verb, &cx.place, input)?.args;
        if name == &UP_TOLD_ENTRY {
            let told = read_whole(&args);
            let told = told.ok_or_else(|| Refusal::new(WORD, "the word does not read"))?;
            self.heard.lock().unwrap().push(told);
            return Ok(Answer::default());
        }
        let operation = verb.ports[0].operation.clone();
        match core.call_port(&PortCall::new(PORT, operation).filled_by(self.filler.clone()), &args, None) {
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            other => Ok(Answer { output: other.answered()?, ..Answer::default() }),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
