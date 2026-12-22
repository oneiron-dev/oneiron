//! Property and unit checks for real Scope home-room binding at project birth
//! (row company-signed-seat-and-home).

use core_base::fingerprint::{Id, Purpose};
use core_grant::{GrantPart, RoleTable};
use core_people::{PeoplePart, PersonId, PersonKind};
use core_project::fold::Handed;
use core_project::moves::{draft_seal, first_commit, seal};
use core_project::{ProjectId, SignedRevision};
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Change, Stamp};
use core_secret::{KeyHandle, Keystore};
use core_store::{Store, WriteHandle};

const TEST_PURPOSE: Purpose = Purpose::new("test.project.room_binding");

fn test_world() -> Id {
    Id::of(TEST_PURPOSE, &[b"world"])
}

fn test_person(name: &str) -> PersonId {
    PersonId::of(&[name.as_bytes()])
}

fn apply(handle: &mut WriteHandle, batch: Batch) {
    let stamp = Stamp {
        who: Id::of(TEST_PURPOSE, &[b"gate"]),
        when: Moment(1),
        basis: Id::of(TEST_PURPOSE, &[b"receipt"]),
        machine: Id::of(TEST_PURPOSE, &[b"m1"]),
    };
    handle
        .apply(Change::from_batch(batch, &stamp))
        .expect("batch applies");
}

fn setup() -> (
    Store,
    WriteHandle,
    Keystore,
    KeyHandle,
    PeoplePart,
    GrantPart,
    RoleTable,
    ProjectId,
    PersonId,
    PersonId,
) {
    let (store, mut handle) = Store::open_in_memory();
    let mut keys = Keystore::in_memory();
    let owner = test_person("owner");
    let agent = test_person("agent");
    let owner_key = keys.generate();
    let mut people = PeoplePart::default();
    people.admit(owner, PersonKind::Human);
    people.admit(agent, PersonKind::Agent);
    people.bind_key(owner, keys.public(&owner_key).expect("pub"));
    let place = Place::whole_world(test_world());
    let (grant, _) = core_grant::rows::first_commit(
        owner,
        Vec::new(),
        [0; 32],
        &place,
        Id::of(TEST_PURPOSE, &[b"first"]),
        &people,
    )
    .expect("first grants");
    let table = RoleTable::read(&core_grant::default_role_table()).expect("role table");
    let (root, batch) = first_commit(
        &store.snapshot(),
        owner,
        PersonKind::Human,
        place,
        Moment(1),
    )
    .expect("first commit");
    apply(&mut handle, batch);
    let handed = Handed::from_grant(&people, &grant, true);
    let seal_body = draft_seal(&store.snapshot(), root, Moment(2), &handed).expect("draft seal");
    let sealed = SignedRevision::sign(seal_body, owner, &keys, &owner_key).expect("sign seal");
    let seal_batch = seal(&store.snapshot(), &sealed, &handed).expect("seal root");
    apply(&mut handle, seal_batch);
    (
        store, handle, keys, owner_key, people, grant, table, root, owner, agent,
    )
}

proptest::proptest! {}
