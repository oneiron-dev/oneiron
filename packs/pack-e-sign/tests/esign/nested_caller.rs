//! A test pack whose one verb calls a verb of the e-sign pack that its caller names, with the arguments its caller
//! hands in: a call "by another body, in a person's name". It asks at install for the e-sign verbs it calls and for
//! the core's read power, so that its view gives the request's events (records of Memory's). Each call keeps what
//! the called verb answered in one row of the pack's own, keyed by the moment of the act.
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::powers::READ;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version};
use pack_e_sign::verbs;
use serde::{Deserialize, Serialize};

pub const CALL: Name = Name::new("nested-caller.call");
pub const TABLE_CALLED: Name = Name::new("nested-caller.called");
const EFFECT_ROWS: Name = Name::new("nested-caller.rows");

/// The verb to call and its arguments, as the called verb reads them.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NestedCall {
    pub verb: Name,
    pub args: Vec<u8>,
}

/// What the called verb answered: its output when it was done, or the word it was refused with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Called {
    pub done: Option<Vec<u8>>,
    pub refused: Option<String>,
}

pub struct NestedCaller(Declaration);

pub fn nested_caller() -> (Declaration, NestedCaller) {
    let mut d = Declaration::new(Name::new("nested-caller"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(TABLE_CALLED, TABLE_CALLED, Shape::Table)];
    d.effects = vec![EffectDecl { name: EFFECT_ROWS, guarded: false }];
    d.verbs = vec![VerbDecl::write(CALL, Name::new("nested-caller.args"), Name::new("nested-caller.called"), Name::new("checkin.class.reversible_work"), Undo::Unstated, &[EFFECT_ROWS])];
    d.grant_asked = GrantAsked { powers: [CALL, READ, verbs::READ, verbs::SIGN, verbs::SIGNATURE_PUT, verbs::SEND, verbs::EXTEND, verbs::VOID].into_iter().collect() };
    (d.clone(), NestedCaller(d))
}

impl CompiledBody for NestedCaller {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let frame = postcard::from_bytes::<ActInput>(input).map_err(|_| Refusal::new(Name::new("nested-caller.unreadable"), "the call does not read".to_string()))?;
        let asked: NestedCall = postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(Name::new("nested-caller.unreadable"), "the call does not read".to_string()))?;
        let called = match core.call_verb(&asked.verb, &ActInput { args: asked.args, ..ActInput::default() }.encode()) {
            InnerCall::Done(output) => Called { done: Some(output), refused: None },
            InnerCall::DoneNotAtHand(_) => Called { done: Some(Vec::new()), refused: None },
            InnerCall::Refused(refusal) => Called { done: None, refused: Some(refusal.word.as_str().to_string()) },
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        };
        let key = RowKey::new(TABLE_CALLED, cx.at.0.to_be_bytes().to_vec());
        Ok(Answer { output: postcard::to_allocvec(&called).expect("plain data"), batch: Batch::new().put(Draft::of(key, TABLE_CALLED, cx.place, &called)), ..Answer::default() })
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
