use core_base::register::{Name, Refusal};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};
use core_rows::store::View;

pub(crate) struct Call<'a> {
    pub(crate) verb: &'a Name,
    pub(crate) context: &'a ActContext,
    pub(crate) view: &'a dyn View,
    pub(crate) input: &'a [u8],
    pub(crate) core: &'a dyn CoreCalls,
}

pub(crate) fn verbs(
    pin: Pin,
    run: impl Fn(Call<'_>) -> Result<Answer, Refusal> + Send + Sync + 'static,
) -> Verbs {
    Verbs {
        pin,
        run: Box::new(run),
        hook: Box::new(|_, _, _, _| Ok(Vec::new())),
    }
}

type Run = dyn Fn(Call<'_>) -> Result<Answer, Refusal> + Send + Sync;
type Hook = dyn Fn(&Name, &ActContext, &dyn View, &HookPoint) -> Result<Vec<HookOutcome>, Refusal>
    + Send
    + Sync;

pub(crate) struct Verbs {
    pin: Pin,
    run: Box<Run>,
    hook: Box<Hook>,
}

impl Verbs {
    pub(crate) fn with_hook(
        mut self,
        hook: impl Fn(&Name, &ActContext, &dyn View, &HookPoint) -> Result<Vec<HookOutcome>, Refusal>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        self.hook = Box::new(hook);
        self
    }
}

impl CompiledBody for Verbs {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(
        &self,
        verb: &Name,
        context: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        (self.run)(Call {
            verb,
            context,
            view,
            input,
            core,
        })
    }

    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        (self.hook)(name, cx, view, point)
    }
}
