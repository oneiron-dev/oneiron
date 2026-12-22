//! Ruling R1 of the Gate's chain for a caller who is HELD FIRST (the lead's finding on landing 44): a person let in
//! with no role and given the hub's three powers calls `model.generate`; the call is held for its one ask, and the
//! Owner's yes carries the hub's own walk below it (`model.bind`, `model.attempt.free`, the fill): no second ask.
//! The call names the place's fill turn, the row the attempt's fill is bound to (`ActInput::binds`, need
//! BOUND-KEYS): a row bound that the ask did not carry asks again.

use pack_model_routing::verbs;

/// A pack that calls the hub from a verb of its own, as a pack that asks a model does: `caller.ask` calls
/// `model.generate` with the call it was handed and hands back the hub's answer as it is.
mod caller {
    use super::verbs;
    use core_pack_api::base::register::{Name, Refusal};
    use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
    use core_pack_api::rows::store::View;
    use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, InnerCall, Pin, Undo, VerbDecl, Version};

    pub const ASK: Name = Name::new("caller.ask");
    const NOT_AT_HAND: Name = Name::new("caller.not_at_hand");

    pub struct Pack(Declaration);

    pub fn pack() -> (Declaration, Pack) {
        use pack_model_routing::forms::names as form;
        let mut d = Declaration::new(Name::new("caller"), Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        let effect = Name::new("caller.asked");
        d.effects = vec![EffectDecl { name: effect.clone(), guarded: false }];
        d.verbs = vec![VerbDecl::write(ASK, form::CALL_ASKED, form::CALL_ANSWERED, REVERSIBLE_WORK, Undo::Unstated, &[effect])];
        d.grant_asked.powers = [ASK, verbs::GENERATE, verbs::BIND, verbs::ATTEMPT_FREE].into_iter().collect();
        d.words.error_words = vec![NOT_AT_HAND];
        (d.clone(), Pack(d))
    }

    impl CompiledBody for Pack {
        fn pin(&self) -> Pin {
            self.0.pin()
        }

        fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
            let frame: ActInput = postcard::from_bytes(input).expect("the frame the Gate hands");
            let inner = ActInput { args: frame.args, binds: frame.binds, ..ActInput::default() };
            match core.call_verb(&verbs::GENERATE, &inner.encode()) {
                InnerCall::Done(output) => Ok(Answer { output, ..Answer::default() }),
                InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
                InnerCall::DoneNotAtHand(why) => Err(Refusal::new(NOT_AT_HAND, format!("model.generate was done before and its answer is not at hand ({why:?})"))),
                InnerCall::Refused(refusal) => Err(refusal),
            }
        }

        fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }
}
