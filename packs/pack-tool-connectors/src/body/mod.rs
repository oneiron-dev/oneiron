//! The body of the tools pack: one module per group of verbs.

use crate::{declaration, kinds, purposes, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

/// The compiled body: it holds the declaration it was built with, to read a verb's line by name.
pub struct ToolsBody(Declaration);

impl ToolsBody {
    pub fn new() -> ToolsBody {
        ToolsBody(declaration())
    }
}

impl Default for ToolsBody {
    fn default() -> Self {
        Self::new()
    }
}

/// A server's id: the place it was registered at and its name there. The same name at another place is another
/// server; a caller works the id out with no read.
pub fn server_id(place: &Place, name: &str) -> Id {
    let place = postcard::to_allocvec(place).expect("a place encodes");
    Id::of(purposes::SERVER, &[&place, name.as_bytes()])
}

/// The key of a server's row.
pub fn server_key(server: Id) -> RowKey {
    RowKey::by_id(kinds::SERVER, server)
}

/// The key of one tool's row: the server's stored id, `/tool/`, the hex of the name's fingerprint.
pub fn tool_key(server: Id, tool: &str) -> RowKey {
    let name = Id::of(purposes::TOOL_NAME, &[tool.as_bytes()]);
    let mut key = server.to_stored().to_vec();
    key.extend_from_slice(b"/tool/");
    key.extend(name.as_bytes().iter().flat_map(|byte| [b"0123456789abcdef"[(byte >> 4) as usize], b"0123456789abcdef"[(byte & 15) as usize]]));
    RowKey::new(kinds::TOOL, key)
}

impl CompiledBody for ToolsBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the tools pack has no verb {name}")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
