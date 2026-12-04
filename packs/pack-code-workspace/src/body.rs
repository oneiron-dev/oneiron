//! The body of the pack `workspace`.

use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

use crate::{declaration, words};

/// The purpose of an area's id: made from the act that opened or adopted it.
pub const AREA_ID: Purpose = Purpose::new("workspace.area.id");

pub fn body() -> WorkspaceBody {
    WorkspaceBody(declaration())
}

pub struct WorkspaceBody(Declaration);

impl CompiledBody for WorkspaceBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::INVALID, "the names commit: the body follows"))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
