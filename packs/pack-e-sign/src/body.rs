//! The compiled body of the e-sign pack: the request's rows, the ceremony of a person of the vault and the seal
//! work through the port.
use crate::declaration::declaration;
use crate::words;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

pub struct EsignBody {
    declaration: Declaration,
    pin: Pin,
}

impl EsignBody {
    pub fn new() -> EsignBody {
        let declaration = declaration();
        let pin = declaration.pin();
        EsignBody { declaration, pin }
    }
}

impl Default for EsignBody {
    fn default() -> EsignBody {
        EsignBody::new()
    }
}

impl CompiledBody for EsignBody {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let _verb = self.declaration.verbs.iter().find(|verb| &verb.name == name);
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the e-sign pack has no entry {name} yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
