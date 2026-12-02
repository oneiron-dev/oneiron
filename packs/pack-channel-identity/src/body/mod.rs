//! The compiled body of the identity pack. Every entry is called by the Gate with one context, a view and the
//! input's arguments, and answers with output bytes and a batch. The power was judged before it runs.

use crate::declaration::declaration;
use crate::{address_form::AddressKey, kinds, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, Answer, CompiledBody, CoreCalls, Declaration, HookOutcome, HookPoint, Pin};

const PURPOSE_ADDRESS: Purpose = Purpose::new("identity.address_id");
const PURPOSE_PASSPORT: Purpose = Purpose::new("identity.passport_key");

/// The id of an address: the fingerprint of its platform and address in their normal form. Another pack makes
/// the same id from the same two texts.
pub fn address_id(platform: &str, address: &str) -> Id {
    let key = AddressKey::of(platform, address);
    Id::of(PURPOSE_ADDRESS, &[key.platform().as_bytes(), key.address().as_bytes()])
}

/// The key of an address's row: its id.
pub fn address_key(identity: Id) -> RowKey {
    RowKey::by_id(kinds::ADDRESS, identity)
}

/// The key of a thread's passport: one row per thread, made from the thread's own key.
pub fn passport_key(thread: &RowKey) -> RowKey {
    RowKey::by_id(kinds::PASSPORT, Id::of(PURPOSE_PASSPORT, &[thread.table.as_str().as_bytes(), &thread.key]))
}

pub struct IdentityBody(Declaration);

impl IdentityBody {
    pub fn new() -> IdentityBody {
        IdentityBody(declaration())
    }
}

impl Default for IdentityBody {
    fn default() -> IdentityBody {
        IdentityBody::new()
    }
}

impl CompiledBody for IdentityBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, _input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        Err(Refusal::new(words::NO_SUCH_ENTRY, format!("the identity pack has no entry {name} yet")))
    }

    fn hook(&self, _hook: &Name, _cx: &ActContext, _view: &dyn View, _point: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}
