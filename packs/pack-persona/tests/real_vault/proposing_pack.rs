//! A small pack of the test set-up's kind (`proofs_host::calling_pack`) whose one job, fired at a tick, runs as the
//! pack under its own Grant and proposes one style for one person through `persona.expression.propose`: a proposal
//! made by a PACK, which Memory labels a tool's output.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version};
use core_pack_api::base::fingerprint::Id;
use pack_persona::forms::{ExpressionChange, ExpressionValue};
use std::sync::{Arc, OnceLock};
use pack_persona::verbs;

pub const PACK: Name = Name::new("proposer");
/// The pack's one verb, and its job of the same name.
pub const PROPOSE: Name = Name::new("proposer.propose");
const EFFECT: Name = Name::new("proposer.nothing_of_its_own");
pub const EVERY_MS: u64 = 60_000;

pub struct ProposingPack {
    declaration: Declaration,
    style: String,
    place: Place,
    /// The person the style is proposed for, told once she is let in; until then the job proposes nothing.
    subject: Arc<OnceLock<Id>>,
}

/// The declaration and the body of a pack that proposes `style` at `place`, and the cell the test tells its person in.
pub fn proposing(style: &str, place: Place) -> (Declaration, ProposingPack, Arc<OnceLock<Id>>) {
    let subject = Arc::new(OnceLock::new());
    let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl { name: EFFECT, guarded: false }];
    d.verbs = vec![VerbDecl::write(PROPOSE, Name::new("proposer.args"), Name::new("proposer.done"), Name::new("checkin.class.reversible_work"), Undo::Unstated, &[EFFECT])];
    d.jobs = vec![JobDecl::new(PROPOSE, When::Every { period_ms: EVERY_MS }).on_the_home_machine().may_be_taken_again()];
    d.grant_asked = GrantAsked { powers: [PROPOSE, verbs::EXPRESSION_PROPOSE].into_iter().collect() };
    (d.clone(), ProposingPack { declaration: d, style: style.to_string(), place, subject: subject.clone() }, subject)
}

impl CompiledBody for ProposingPack {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let Some(subject) = self.subject.get().copied() else { return Ok(Answer::default()) };
        let change = ExpressionChange { subject, value: ExpressionValue::Style(self.style.clone()), from: None, sources: Vec::new() };
        let args = postcard::to_allocvec(&change).expect("plain data");
        match core.call_verb(&verbs::EXPRESSION_PROPOSE, &ActInput { place: Some(self.place), args, ..ActInput::default() }.encode()) {
            InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
            InnerCall::Refused(refusal) => Err(refusal),
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(Answer::default()),
        }
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
