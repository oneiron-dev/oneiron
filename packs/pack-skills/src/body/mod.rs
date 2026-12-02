//! The compiled body of the skills pack: it runs a verb by name, after the Gate judged the call.

use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The body, with the declaration it was compiled with (its pin is the declaration's).
pub struct SkillsBody(Declaration);

impl SkillsBody {
    pub fn new() -> SkillsBody {
        SkillsBody(crate::declaration())
    }
}

impl Default for SkillsBody {
    fn default() -> SkillsBody {
        SkillsBody::new()
    }
}

impl CompiledBody for SkillsBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the skills pack has no entry {name} yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![HookOutcome::Continue])
    }
}
