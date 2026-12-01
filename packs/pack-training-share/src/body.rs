//! The compiled body of the share pack. Every entry is called by the Gate with one context, a view of one moment
//! and the input's arguments, and answers with output bytes and a `Batch`. The power was judged before it runs.

use crate::declaration::declaration;
use crate::forms::{Assembled, Status};
use crate::{STATUS_LINE, keys, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};
use serde::Serialize;

/// The compiled body. It holds its own declaration, so the defaults of its keys are read from the one source the
/// core carries the pack by.
#[derive(Clone, Debug)]
pub struct ShareBody {
    declaration: Declaration,
    pin: Pin,
}

impl ShareBody {
    pub fn new() -> ShareBody {
        let declaration = declaration();
        let pin = declaration.pin();
        ShareBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }

    /// A Setting from the values in force the Gate handed in; a key not handed in reads as its default, a value of
    /// another type as the key's strictest.
    fn setting(&self, cx: &ActContext, key: &Name) -> Value {
        let decl = self.declaration.keys.iter().find(|k| &k.name == key).expect("the body reads only keys it declares");
        match cx.settings.get(key) {
            Some(v) if std::mem::discriminant(v) == std::mem::discriminant(&decl.default) => v.clone(),
            Some(_) => decl.strictest.clone(),
            None => decl.default.clone(),
        }
    }

    fn on(&self, cx: &ActContext) -> bool {
        self.setting(cx, &keys::ON) == Value::Bool(true)
    }

    /// `share.assemble`: off, nothing is assembled.
    fn assemble(&self, cx: &ActContext) -> Result<Answer, Refusal> {
        if !self.on(cx) {
            return Ok(answer(&Assembled { batch: None, sources: 0, removals: 0, pieces: 0, word: words::OFF }));
        }
        Err(Refusal::new(words::NO_SUCH_ENTRY, "the assemble with share.on is not built yet"))
    }

    /// `share.status`: any person in the vault sees that training is on and what it means; no batch, no removal.
    fn status(&self, cx: &ActContext) -> Result<Answer, Refusal> {
        let on = self.on(cx);
        let member_may_leave = self.setting(cx, &keys::MEMBER_MAY_LEAVE) == Value::Bool(true);
        Ok(answer(&Status { on, line: on.then(|| STATUS_LINE.to_string()), member_may_leave }))
    }
}

fn answer<T: Serialize>(output: &T) -> Answer {
    Answer { output: postcard::to_allocvec(output).expect("a form of the pack encodes"), ..Answer::default() }
}

impl Default for ShareBody {
    fn default() -> ShareBody {
        ShareBody::new()
    }
}

impl CompiledBody for ShareBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        match name {
            n if *n == verbs::ASSEMBLE => self.assemble(cx),
            n if *n == verbs::STATUS => self.status(cx),
            _ => Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not built yet"))),
        }
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the pack declares no hook; asked {hook}")))
    }
}
