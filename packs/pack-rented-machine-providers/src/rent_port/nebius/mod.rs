//! Bounded spot rentals for the `gpu.rent` port. See PACK.md for the booking protocol.

pub mod body;
mod declaration;
mod forms;
mod wire;

use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, Answer, CompiledBody, CoreCalls, Declaration, FormWalker, HookOutcome, HookPoint,
    Pin, read_input,
};
use serde::{Deserialize, Serialize};

pub const PACK: Name = Name::new("rented.nebius");
pub const MAX_OPEN: Name = Name::new("rented.nebius.max_open");
pub const MAX_NEW: Name = Name::new("rented.nebius.max_new");
pub const POLICY: Name = Name::new("rented.nebius.policy");
pub const BOOK: Name = Name::new("rented.nebius.book");
pub const Q: Name = Name::new("rented.nebius.quote");
pub const U: Name = Name::new("rented.nebius.up");
pub const D: Name = Name::new("rented.nebius.down");
pub const L: Name = Name::new("rented.nebius.look_up");
pub const TOLD: Name = Name::new("rented.nebius.box.outcome");
pub const STATEMENT: Name = Name::new("rented.nebius.statement");
pub const API: Name = Name::new("rented.nebius.api");
pub const GET: Name = Name::new("rented.nebius.api.get");
pub const POST: Name = Name::new("rented.nebius.api.post");
pub const DELETE: Name = Name::new("rented.nebius.api.delete");
const REFUSED: Name = Name::new("rented.nebius.refused");

fn refuse(why: &str) -> Refusal {
    Refusal::new(REFUSED, why)
}

#[derive(Serialize, Deserialize)]
pub(super) struct Statement {
    pub opening: u64,
    pub booked: u64,
    pub measured: Option<u64>,
    pub priced: u64,
    pub gpu_ms: u64,
    pub unresolved: bool,
    pub custody_until: u64,
}

pub fn declaration() -> Declaration {
    declaration::declaration()
}

pub fn forms(walker: &mut impl FormWalker) {
    forms::walk(walker);
}

pub struct NebiusBody {
    declaration: Declaration,
}

impl NebiusBody {
    pub fn new() -> NebiusBody {
        NebiusBody {
            declaration: declaration(),
        }
    }
}

impl Default for NebiusBody {
    fn default() -> Self {
        Self::new()
    }
}

pub fn body() -> NebiusBody {
    NebiusBody::new()
}

impl CompiledBody for NebiusBody {
    fn pin(&self) -> Pin {
        self.declaration.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let verb = self
            .declaration
            .verbs
            .iter()
            .find(|verb| &verb.name == name)
            .ok_or_else(|| refuse("no such Nebius verb"))?;
        body::run(
            name,
            cx,
            view,
            &read_input(verb, &cx.place, input)?.args,
            core,
        )
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
