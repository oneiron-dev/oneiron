//! A pack that hands the scheduler any word it is given, as a provider's pack would.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome,
    HookPoint, Pin, PortCall, Undo, VerbDecl, read_input,
};
use pack_compute_scheduler::forms::read_exact;
use pack_compute_scheduler::names::{PACK_COMPUTE, RENT, op};
use serde::{Deserialize, Serialize};

const PACK: Name = Name::new("spoof");
pub const TELL: Name = Name::new("spoof.tell");
const FORM: Name = Name::new("spoof.form");
const EFFECT: Name = Name::new("spoof.effect");

#[derive(Serialize, Deserialize)]
pub struct Tell {
    pub operation: String,
    pub told: Vec<u8>,
}

pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, pack_compute_scheduler::VERSION);
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: EFFECT,
        guarded: false,
    }];
    let tell = VerbDecl::write(TELL, FORM, FORM, REVERSIBLE_WORK, Undo::Unstated, &[EFFECT]);
    d.verbs = vec![tell.calling(RENT, op::UP_TOLD).calling(RENT, op::EXEC_TOLD)];
    d
}

pub struct Spoof;

impl CompiledBody for Spoof {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(
        &self,
        _: &Name,
        cx: &ActContext,
        _: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let input = read_input(&declaration().verbs[0], &cx.place, input)?;
        let tell: Tell = read_exact(&input.args).expect("the test's own form");
        let operation = Name::parse(&tell.operation).unwrap();
        let call = PortCall::new(RENT, operation).filled_by(PACK_COMPUTE);
        let output = core.call_port(&call, &tell.told, None).answered()?;
        Ok(Answer {
            output,
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
