//! The compiled body: one module per group of verbs.

use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

pub struct ArtifactsBody(Declaration);

impl ArtifactsBody {
    pub fn new() -> ArtifactsBody {
        ArtifactsBody(crate::declaration())
    }
}

impl Default for ArtifactsBody {
    fn default() -> Self {
        ArtifactsBody::new()
    }
}

impl CompiledBody for ArtifactsBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the artifacts pack has no entry {name}")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
