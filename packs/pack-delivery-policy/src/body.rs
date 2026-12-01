//! The body: the hook before a send and the read verb `delivery.judge`.

use crate::{HOOK_BEFORE_SEND, PACK, VERB_JUDGE, VERSION, declaration, words};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, HookOutcome, HookPoint, Pin};

/// The compiled body of the delivery pack. It keeps no state.
pub struct DeliveryBody;

impl CompiledBody for DeliveryBody {
    fn pin(&self) -> Pin {
        declaration().pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        if name == &VERB_JUDGE {
            return Err(Refusal::new(words::NO_SUCH_ENTRY, "delivery.judge is not built yet"));
        }
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{PACK} has no entry {name}")))
    }

    fn hook(&self, hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        if hook != &HOOK_BEFORE_SEND {
            return Err(Refusal::new(words::NO_SUCH_ENTRY, format!("{PACK} has no hook {hook}")));
        }
        let _ = VERSION;
        Ok(vec![HookOutcome::Continue])
    }
}
