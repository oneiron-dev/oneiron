//! The compiled body of the pack `consolidate`.

use crate::declaration::declaration;
use crate::{cohort, evidence, words};
use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The purposes of the ids this pack makes.
pub const PURPOSES: &[Purpose] = &[cohort::COHORT_PURPOSE, evidence::BUCKET_PURPOSE];

/// The compiled body. It holds its own declaration, so the defaults of its keys are read from the one source.
#[derive(Clone, Debug)]
pub struct ConsolidateBody {
    declaration: Declaration,
    pin: Pin,
}

impl Default for ConsolidateBody {
    fn default() -> Self {
        Self::new()
    }
}

impl ConsolidateBody {
    pub fn new() -> ConsolidateBody {
        let declaration = declaration();
        let pin = declaration.pin();
        ConsolidateBody { declaration, pin }
    }

    pub fn declaration(&self) -> &Declaration {
        &self.declaration
    }
}

impl CompiledBody for ConsolidateBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if self.declaration.verbs.iter().any(|v| &v.name == name) {
            return Err(Refusal::new(words::NOT_BUILT, format!("{name} is declared and its body is not built yet")));
        }
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{name} is not a verb or a job of this pack")))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{hook} is not a hook of this pack")))
    }
}
