//! The body of a small compiled pack that a test links beside the shipped ones.

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
};

struct Stub<F>(Pin, F);

/// A body with the pin of `declaration`, which must declare no hook; `call` answers every verb and job.
pub fn stub_body<F>(declaration: &Declaration, call: F) -> impl CompiledBody + Send + Sync + use<F>
where
    F: Fn(&Name, &ActContext, &dyn View, &[u8], &dyn CoreCalls) -> Result<Answer, Refusal>
        + Send
        + Sync
        + 'static,
{
    Stub(declaration.pin(), call)
}

impl<F> CompiledBody for Stub<F>
where
    F: Fn(&Name, &ActContext, &dyn View, &[u8], &dyn CoreCalls) -> Result<Answer, Refusal>,
{
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        (self.1)(name, cx, view, input, core)
    }

    fn hook(
        &self,
        hook: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        unreachable!("the pack declares no hook: {hook}")
    }
}
