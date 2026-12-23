//! Property and unit checks for real Scope home-room binding at project birth
//! (row company-signed-seat-and-home).

use core_base::fingerprint::{Id, Purpose};
use core_grant::{GrantPart, RoleTable};
use core_people::{PeoplePart, PersonId, PersonKind};
use core_project::fold::Handed;
use core_project::moves::{
    NewCard, StartValues, birth_of_with_home_room, card, confirm, draft_seal, first_commit, propose, seal,
};
use core_project::{CardId, ProjectId, SignedRevision, Slice, words};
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

fn propose_child(
    store: &Store,
    handle: &mut WriteHandle,
    people: &PeoplePart,
    root: ProjectId,
    owner: PersonId,
    agent: PersonId,
    name: &str,
) -> CardId {
    let proposed = NewCard {
        name: name.into(),
        goal: None,
        lead: Some(agent),
        board: vec![owner],
        members: vec![owner, agent],
        parents: vec![root],
        world: test_world(),
        slice: Slice::default(),
    };
    let (card_id, batch) = propose(
        &store.snapshot(),
        proposed,
        owner,
        owner,
        false,
        people,
        Moment(10),
    )
    .expect("propose");
    apply(handle, batch);
    card_id
}

/// A home room that is neither the project's own nor Scope's room of the card is refused at the confirm.
#[test]
fn another_home_room_than_the_cards_is_refused() {
    let (store, mut handle, keys, owner_key, people, grant, table, root, owner, agent) = setup();
    let card_id = propose_child(&store, &mut handle, &people, root, owner, agent, "sub");
    let row = card(&store.snapshot(), card_id).unwrap();
    let another = Id::of(TEST_PURPOSE, &[b"another room"]);
    let birth = SignedRevision::sign(birth_of_with_home_room(&row, another), owner, &keys, &owner_key).unwrap();
    let values = StartValues { grant: &grant, role_table: Ok(&table), now: Moment(20) };
    let refused = confirm(&store.snapshot(), card_id, &birth, &values, &Handed::from_grant(&people, &grant, true)).unwrap_err();
    assert_eq!(refused.word, words::BIRTH_NOT_CARD);
}
