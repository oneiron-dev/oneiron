//! The compiled body. In the names commit every entry refuses; the verbs follow piece by piece.

use crate::{declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};

/// The body of the lane economy.
pub struct LaneBody;

impl CompiledBody for LaneBody {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the lane economy has no verb or job {name}")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
