//! The packs' needs CRIT-OWNER and HEALTH-OWNER-ID (a body asks who the vault's Owners are) and ADEF-NEW-2 and TRAIN-N1
//! (a body names the input forms of the core's own verbs), on the contract's side. What needs a running Gate is
//! proved through an example pack of `proofs/proofs-host`.

use super::{NoMemory, TestCore, context, id};
use crate::decls::grant::{Holder, pack_holder};
use crate::{ActContext, BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall};
use core_base::fingerprint::Id;
use core_base::register::{Name, Refusal};
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Moment, ScopeValue};
use core_rows::store::{BlobHash, ByteRange, RowKey, View};

const NOT_ASKED: Name = Name::new("test.not_asked");

/// A core that answers one question: who the Owners are.
struct OwnersAre(Vec<Id>);

impl CoreCalls for OwnersAre {
    fn call_verb(&self, _: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(Refusal::new(NOT_ASKED, "no verb in this test"))
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        None
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(Refusal::new(NOT_ASKED, "no port in this test"))
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(NOT_ASKED, "no large bytes in this test"))
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(NOT_ASKED, "no large bytes in this test"))
    }
    fn memory(&self) -> &dyn MemoryCalls {
        &NoMemory
    }
    fn owners(&self) -> Result<Vec<Id>, Refusal> {
        Ok(self.0.clone())
    }
}

fn act_of(reader: &str) -> ActContext {
    context(reader, ScopeValue::nothing(id(reader), Moment(100)))
}

/// The door: "is the proved actor an Owner" is answered from the list the core hands and from the proved actor
/// alone. An act made FOR an Owner, a machine or a pack whose id equals an Owner's, and a pack's own act are not
/// the Owner's. A core that tells of no Owners (the default body) refuses with a word: "not told" is not "no
/// Owner is in", which is `Ok` of an empty list.
#[test]
fn the_proved_actor_is_an_owner_only_as_a_person_on_the_list_the_core_hands() {
    let owners = OwnersAre(vec![id("ann"), id("cleo")])
        .owners()
        .expect("told");
    assert!(act_of("ann").actor_is_owner(&owners) && act_of("cleo").actor_is_owner(&owners));
    assert!(!act_of("bob").actor_is_owner(&owners));
    let for_the_owner = ActContext {
        for_whom: Holder::person(id("ann")),
        ..act_of("bob")
    };
    assert!(
        !for_the_owner.actor_is_owner(&owners),
        "whom the act is for is not asked"
    );
    for not_a_person in [
        Holder::machine(id("ann")),
        Holder::pack(id("ann")),
        pack_holder(&Name::new("postbox")),
    ] {
        assert!(
            !ActContext {
                actor: not_a_person,
                ..act_of("ann")
            }
            .actor_is_owner(&owners),
            "{not_a_person:?}"
        );
    }
    assert_eq!(
        TestCore::default().owners().unwrap_err().word,
        crate::words::OWNERS_NOT_TOLD
    );
    assert_eq!(
        OwnersAre(Vec::new()).owners(),
        Ok(Vec::new()),
        "no Owner is in: told, and empty"
    );
    assert!(
        !TestCore::default().called_by_a_body(),
        "the default body: the call came through the door"
    );
}
