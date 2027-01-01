//! The body of the compute pack. This build holds the declaration alone: every entry checks who calls it and refuses
//! with `compute.not_built`, so an installed pack answers nothing it does not know and places, rents and pays nothing.
//! While `compute.enabled` is off its loops find nothing to do, and say nothing.

use crate::names::{key, op, verb as verbs, words};
use crate::{PACK, declaration};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
};

pub struct ComputeBody {
    declaration: Declaration,
}

impl ComputeBody {
    pub fn new() -> ComputeBody {
        ComputeBody {
            declaration: declaration(),
        }
    }
}

impl Default for ComputeBody {
    fn default() -> Self {
        ComputeBody::new()
    }
}

impl CompiledBody for ComputeBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let no_verb = || Refusal::new(words::NOT_FOUND, format!("{PACK} has no verb {name}"));
        let verb = self.declaration.verbs.iter().find(|v| &v.name == name);
        let verb = verb.ok_or_else(no_verb)?;
        if self.declaration.jobs.iter().any(|job| &job.name == name) {
            own_act(cx, core)?;
        }
        // No order and no lease stands in a vault of this build: a loop has work only once the Owner lets the pack in.
        let loops = [verbs::LOOP_PLACE, verbs::LOOP_METER, verbs::LOOP_SWEEP];
        let on = cx.settings.get(&key::ENABLED).and_then(Value::as_bool);
        if loops.contains(name) && on != Some(true) {
            return Ok(Answer::default());
        }
        if verb.fills.is_some() {
            told_by_a_provider(cx, core)?;
        }
        Err(Refusal::new(
            words::NOT_BUILT,
            format!("{name} is declared and its body is not written yet"),
        ))
    }

    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A job runs by the pack's own firing: its verb called by hand, or by another body, does nothing.
fn own_act(cx: &ActContext, core: &dyn CoreCalls) -> Result<(), Refusal> {
    if cx.is_own_act_of(&PACK) && !core.called_by_a_body() {
        return Ok(());
    }
    let why = format!("a job of {PACK} runs by its own firing alone");
    Err(Refusal::new(words::NOT_OWN_ACT, why))
}

/// A word on a create or a command is a provider's, said in that provider's own act. Which provider was asked is in
/// the attempt's row, which the entry compares once it is built.
fn told_by_a_provider(cx: &ActContext, core: &dyn CoreCalls) -> Result<Name, Refusal> {
    let told = core.calling_pack().filter(|pack| cx.is_own_act_of(pack));
    told.ok_or_else(|| {
        let why = format!(
            "{} and {} are said by a provider's pack, in its own act",
            op::UP_TOLD,
            op::EXEC_TOLD
        );
        Refusal::new(words::NOT_THE_PROVIDER, why)
    })
}
