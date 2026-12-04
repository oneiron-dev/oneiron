//! The packs' needs CRIT-OWNER and HEALTH-OWNER-ID (a body asks who the vault's Owners are) and ADEF-NEW-2 and TRAIN-N1
//! (a body names the input forms of the core's own verbs), on the contract's side. What needs a running Gate is
//! proved through an example pack of `proofs/proofs-host`.

use super::{NoMemory, TestCore, context, id};
use crate::decls::grant::{Give, GrantId, GrantKind, Holder, Reach, pack_holder};
use crate::decls::people::{InvitationArgs, InvitationId, InviteArgs, Invited, PersonId, PersonKind};
use crate::decls::setting::{SettingPlace, SlotStanding, SlotValue, Source, Value, ValueInForce};
use crate::{ActContext, BoundEnvelope, CoreCalls, InnerCall, PortAnswer, PortCall};
use core_base::fingerprint::{Id, Purpose};
use core_base::hex;
use core_base::register::{Name, Refusal};
use core_rows::memory::MemoryCalls;
use core_rows::scope::{Moment, Place, ScopeValue};
use core_rows::store::{BlobHash, ByteRange, RowKey, View};
use std::collections::{BTreeMap, BTreeSet};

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
    fn read_blob(&self, _: &dyn View, _: &RowKey, _: &BlobHash, _: ByteRange) -> Result<Vec<u8>, Refusal> {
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
    let owners = OwnersAre(vec![id("ann"), id("cleo")]).owners().expect("told");
    assert!(act_of("ann").actor_is_owner(&owners) && act_of("cleo").actor_is_owner(&owners));
    assert!(!act_of("bob").actor_is_owner(&owners));
    let for_the_owner = ActContext { for_whom: Holder::person(id("ann")), ..act_of("bob") };
    assert!(!for_the_owner.actor_is_owner(&owners), "whom the act is for is not asked");
    for not_a_person in [Holder::machine(id("ann")), Holder::pack(id("ann")), pack_holder(&Name::new("postbox"))] {
        assert!(!ActContext { actor: not_a_person, ..act_of("ann") }.actor_is_owner(&owners), "{not_a_person:?}");
    }
    assert_eq!(TestCore::default().owners().unwrap_err().word, crate::words::OWNERS_NOT_TOLD);
    assert_eq!(OwnersAre(Vec::new()).owners(), Ok(Vec::new()), "no Owner is in: told, and empty");
    assert!(!TestCore::default().called_by_a_body(), "the default body: the call came through the door");
}

/// Reads `old`, bytes the form had BEFORE it was named in the seam (written by the Gate's own form of that day, as
/// the arguments of a call), as the form a pack names, and writes that form back.
fn reads_and_writes_as_before<T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug>(old: &str, form: T) {
    let bytes = hex::decode_vec(old).expect("hex");
    assert_eq!(postcard::from_bytes::<T>(&bytes).expect("the old bytes read as the form of the seam"), form);
    assert_eq!(hex::encode(&postcard::to_allocvec(&form).expect("it encodes")), old, "the form writes other bytes than before");
}

/// The door: the arguments of `people.invite`, of the accept, of `grant.give`, of `setting.set` and the answers of
/// `people.invite`, `people.accept` and `setting.read`, as they were written before these forms moved into the seam,
/// read as the forms a pack names (`core_pack_api::decls`) and are written back byte for byte. No wire form changed.
#[test]
fn the_arguments_of_the_cores_verbs_written_before_the_forms_moved_read_as_the_forms_a_pack_names() {
    let test = |part: &str| Id::of(Purpose::new("test.forms"), &[part.as_bytes()]);
    let scout = PersonId::of(&[b"scout"]);
    let invitation = InvitationId::of(&[b"an invitation"]);

    reads_and_writes_as_before("010573636f757480b899290000", InviteArgs { kind: PersonKind::Agent, label: "scout".into(), lasts: 86_400_000, by_link: false, asks_account: false });
    reads_and_writes_as_before("0003626f62e8070101", InviteArgs { kind: PersonKind::Human, label: "bob".into(), lasts: 1_000, by_link: true, asks_account: true });
    reads_and_writes_as_before(
        "2101fd856cebdcf79d553ff3eb5a292a25260d60d78f5e8f5a82b62be20cabc3ca18210107282ac65fc3ef082d5df8efd647b2fb2e27204ebbe6c14160542d66de61b509",
        Invited { invitation, person: scout },
    );
    reads_and_writes_as_before("2101fd856cebdcf79d553ff3eb5a292a25260d60d78f5e8f5a82b62be20cabc3ca18", InvitationArgs { invitation });
    reads_and_writes_as_before("210107282ac65fc3ef082d5df8efd647b2fb2e27204ebbe6c14160542d66de61b509", scout);

    let powers: BTreeSet<Name> = [Name::new("memory.read"), Name::new("memory.write")].into_iter().collect();
    reads_and_writes_as_before(
        "00210107282ac65fc3ef082d5df8efd647b2fb2e27204ebbe6c14160542d66de61b50900020b6d656d6f72792e726561640c6d656d6f72792e777269746500000000",
        Give::new(Holder::person(scout), None, powers.clone(), Reach::Vault, GrantKind::Ordinary),
    );
    let maxima: BTreeMap<Id, u64> = [(test("a line"), 500)].into_iter().collect();
    reads_and_writes_as_before(
        "00210107282ac65fc3ef082d5df8efd647b2fb2e27204ebbe6c14160542d66de61b509010864656c6567617465020b6d656d6f72792e726561640c6d656d6f72792e77726974650121010e756c178082f806e4695210b505e9fc88f7f36f97d717c4e6c3357cdbef51e500000001a846012101d3d123596673d2d976bb2efb17f7c382f6b5a2f8e26e4667d43ed7e9368ab609f4030121013caae44bca2619cc0d87b5452730cf437e1a085bcbceb777399f2191347188cc",
        Give::new(Holder::person(scout), Some(Name::new("delegate")), powers, Reach::At(Place::whole_world(test("a world"))), GrantKind::Delegate { ends: Moment(9_000) })
            .with_line_maxima(maxima)
            .widening(GrantId::of(&[b"a grant"])),
    );

    let (roles, head) = (Name::new("model.roles"), Name::new("judge.head"));
    reads_and_writes_as_before("0b6d6f64656c2e726f6c6573", roles.clone());
    reads_and_writes_as_before("0b6d6f64656c2e726f6c65730002056a75646765", SlotValue { key: roles.clone(), place: SettingPlace::Vault, value: Value::Text("judge".into()) });
    reads_and_writes_as_before(
        "0a6a756467652e6865616401210189b432ed6d0240ba3193b468e11b0332cc77b06394482a8aba05977a77b660530108",
        SlotValue { key: head.clone(), place: SettingPlace::Project(test("a project")), value: Value::Int(4) },
    );
    reads_and_writes_as_before(
        "0a6a756467652e6865616406210112f5a1ec2bf580eee271250f9c0236f1d3f83732d08c99c3665ee876c0cb443c210107282ac65fc3ef082d5df8efd647b2fb2e27204ebbe6c14160542d66de61b5090001",
        SlotValue { key: head.clone(), place: SettingPlace::PersonAtRow { row: test("a row"), person: scout.0 }, value: Value::Bool(true) },
    );
    reads_and_writes_as_before(
        "0b6d6f64656c2e726f6c657302056a75646765000001",
        ValueInForce { key: roles, value: Value::Text("judge".into()), source: Source::Row(SettingPlace::Vault), standing: SlotStanding::Settled, mark: None },
    );
    reads_and_writes_as_before("0a6a756467652e6865616401080100", ValueInForce { key: head.clone(), value: Value::Int(4), source: Source::Default, standing: SlotStanding::Empty, mark: None });
    reads_and_writes_as_before(
        "0a6a756467652e68656164010002010321018b9083d5a34e2b3fa9188f240a6576bfdcf63a7c6471b3cc4ae4488fa293972105",
        ValueInForce { key: head, value: Value::Int(0), source: Source::Unreadable(Some(SettingPlace::Machine(test("a machine")))), standing: SlotStanding::Unreadable, mark: None },
    );
}
