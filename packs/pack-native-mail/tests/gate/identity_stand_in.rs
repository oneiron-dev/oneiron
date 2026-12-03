//! A pack of the test named `identity` that OFFERS `identity.provider` with exactly the forms of the names of the
//! pack `identity`, one verb that calls the filler `nativemail` through the real Gate, and the entry that fills
//! `make_told` (it takes what it is told and keeps nothing). WHY A STAND-IN: these doors ask ONE operation alone (a
//! describe with no server, a provision of a name that is not derived, an agent's held provision, a provision with the
//! server's login bound, a prove after a lost answer); the real offerer calls `provision` only from `identity.make`
//! after its own reservation, and no door of the real offerer binds and names the login yet, so no make, outcome or
//! `make_told` of the real offerer is reached here. The forms are compared with the real offerer's in `src/tests.rs` and `src/tests_body.rs`.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, BodyForm, GrantAsked, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version};
use pack_native_mail::forms::port;

pub const ASK: Name = Name::new("identity.ask");
const ASKED: Name = Name::new("identity.asked");
const ASK_FORM: Name = Name::new("identity.form.ask");
const ASK_OUT: Name = Name::new("identity.form.asked");
/// The entry that fills `make_told`.
const TOLD: Name = Name::new("identity.make_told");

/// The operation and its request, as the verb `identity.ask` takes them.
pub type Ask = (Name, Vec<u8>);

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(Name::new("identity"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let op = |name: Name, request: Name, answer: Name| PortOperation::new(name, Reach::Inside, request, answer);
    d.ports_offered = vec![
        PortDecl::new(port::PROVIDER, port::PROVISION_REQUEST, port::PROVISIONED)
            .with(op(port::DESCRIBE, port::NOTHING, port::DESCRIBED))
            .with(op(port::PROVISION, port::PROVISION_REQUEST, port::PROVISIONED))
            .with(op(port::PROVE, port::PROVE_REQUEST, port::PROVED))
            .with(op(port::RELEASE, port::RELEASE_REQUEST, port::RELEASED))
            .with(op(port::SIGNALS, port::SIGNALS_REQUEST, port::SIGNALS_SEEN))
            .with(op(port::MAKE_TOLD, port::MAKE_TOLD_FORM, port::NOTHING)),
    ];
    // The offerer fills its own `make_told`, as the real offerer does.
    d.ports_filled = vec![port::PROVIDER];
    d.grant_asked = GrantAsked { powers: [TOLD].into_iter().collect() };
    d.effects = vec![EffectDecl { name: ASKED, guarded: false }];
    let ask = VerbDecl::write(ASK, ASK_FORM, ASK_OUT, REVERSIBLE_WORK, Undo::Unstated, &[ASKED]);
    let told = VerbDecl::write(TOLD, port::MAKE_TOLD_FORM, port::NOTHING, REVERSIBLE_WORK, Undo::Unstated, &[ASKED]).filling(port::PROVIDER, port::MAKE_TOLD);
    d.verbs = vec![[port::DESCRIBE, port::PROVISION, port::PROVE, port::RELEASE, port::SIGNALS].into_iter().fold(ask, |verb, operation| verb.calling(port::PROVIDER, operation)), told];
    d
}

pub struct IdentityStandIn(Declaration);

pub fn body() -> IdentityStandIn {
    IdentityStandIn(declaration())
}

impl CompiledBody for IdentityStandIn {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, _view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &TOLD {
            return Ok(Answer::default());
        }
        let unreadable = || Refusal::new(Name::new("identity.unreadable"), "not an ask");
        // The contract's own reader of the input frame; the filler's bytes are the answer as they came.
        let (operation, request): Ask = postcard::from_bytes(&core_pack_api::read_input(&self.0.verbs[0], &cx.place, input)?.args).map_err(|_| unreadable())?;
        match core.call_port(&PortCall::new(port::PROVIDER, operation).filled_by(pack_native_mail::PACK), &request, None) {
            PortAnswer::Answered(output) => Ok(Answer { output, ..Answer::default() }),
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            other => Err(other.answered().err().unwrap_or_else(unreadable)),
        }
    }
    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
