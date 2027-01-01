//! The body of the pack. This build holds the declaration and the table of requests: every entry checks who asks and
//! refuses with `provider.gcp.not_built`, and nothing leaves the vault.

use crate::{PACK, declaration, guard, verbs, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin,
};

pub struct ProviderBody {
    declaration: Declaration,
}

impl ProviderBody {
    pub fn new() -> ProviderBody {
        ProviderBody {
            declaration: declaration(),
        }
    }
}

impl Default for ProviderBody {
    fn default() -> Self {
        ProviderBody::new()
    }
}

impl CompiledBody for ProviderBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let no_verb = || Refusal::new(words::NO_SUCH_ENTRY, format!("{PACK} has no verb {name}"));
        let verb = self.declaration.verbs.iter().find(|v| &v.name == name);
        if verb.ok_or_else(no_verb)?.fills.is_some() {
            guard::from_the_scheduler(core)?;
        }
        // No account can be connected in this build, so there is no subscription to collect from.
        if name == &verbs::COLLECT {
            return Ok(Answer::default());
        }
        let why = format!("{name} is declared and its body is not written yet");
        Err(Refusal::new(words::NOT_BUILT, why))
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
