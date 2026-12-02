//! The body of the ranked search. It runs only after the Gate judged the call.

use crate::{PACK, declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};

/// The compiled body.
pub struct RecallBody;

impl CompiledBody for RecallBody {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::INPUT_REFUSED, format!("{name}: the body of {PACK} is not built yet")))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(words::INPUT_REFUSED, format!("{PACK} declares no hook {hook}")))
    }
}
