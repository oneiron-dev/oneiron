//! Property and unit checks for real Scope home-room binding at project birth
//! (row company-signed-seat-and-home).

use core_base::fingerprint::{Id, Purpose};
use core_grant::{GrantPart, RoleTable};
use core_people::{PeoplePart, PersonId, PersonKind};
use core_project::fold::Handed;
use core_project::moves::{
    NewCard, StartValues, birth_of, birth_of_with_home_room, card, confirm, draft_seal,
    first_commit, project_of_card, propose, scope_home_room_of, seal,
};
use core_project::revision::home_room_of;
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

#[test]
fn confirm_binds_scope_room_and_repeat_is_idempotent() {
    let (store, mut handle, keys, owner_key, people, grant, table, root, owner, agent) = setup();
    let card_id = propose_child(&store, &mut handle, &people, root, owner, agent, "acme");
    let row = card(&store.snapshot(), card_id).expect("card");
    let scoped = scope_home_room_of(&row, owner);
    assert_ne!(scoped, home_room_of(project_of_card(card_id)));

    let birth = SignedRevision::sign(
        birth_of_with_home_room(&row, scoped),
        owner,
        &keys,
        &owner_key,
    )
    .expect("sign");
    let values = StartValues {
        grant: &grant,
        role_table: Ok(&table),
        now: Moment(20),
    };
    let handed = Handed::from_grant(&people, &grant, true);

    let confirmed = confirm(&store.snapshot(), card_id, &birth, &values, &handed).expect("confirm");
    assert_eq!(confirmed.home_room, scoped);
    assert!(!confirmed.batch.is_empty());
    apply(&mut handle, confirmed.batch);

    let again = confirm(&store.snapshot(), card_id, &birth, &values, &handed).expect("repeat");
    assert_eq!(again.project, confirmed.project);
    assert_eq!(again.home_room, scoped);
    assert!(again.batch.is_empty());

    let legacy = SignedRevision::sign(birth_of(&row), owner, &keys, &owner_key).expect("sign");
    let err = confirm(&store.snapshot(), card_id, &legacy, &values, &handed)
        .expect_err("legacy repeat on scoped project refused");
    assert_eq!(err.word, words::HOME_ROOM_FIXED);
}

proptest::proptest! {
    /// Any home room id other than the legacy derivation or Scope's deterministic room id
    /// for the card is refused at confirm.
    #[test]
    fn wrong_room_substitution_is_always_refused(
        seed in proptest::collection::vec(proptest::num::u8::ANY, 1..64),
    ) {
        let (
            store, mut handle, keys, owner_key, people, grant, table, root, owner, agent,
        ) = setup();
        let card_id = propose_child(&store, &mut handle, &people, root, owner, agent, "sub");
        let row = card(&store.snapshot(), card_id).expect("card");
        let bogus_room = Id::of(Purpose::new("test.project.room_binding.bogus"), &[&seed]);
        let legacy = home_room_of(project_of_card(card_id));
        let scoped = scope_home_room_of(&row, owner);
        proptest::prop_assume!(bogus_room != legacy && bogus_room != scoped);
        let birth = SignedRevision::sign(
            birth_of_with_home_room(&row, bogus_room),
            owner,
            &keys,
            &owner_key,
        )
        .expect("sign");
        let values = StartValues { grant: &grant, role_table: Ok(&table), now: Moment(20) };
        let handed = Handed::from_grant(&people, &grant, true);
        let err = confirm(&store.snapshot(), card_id, &birth, &values, &handed)
            .expect_err("bogus room refused");
        proptest::prop_assert_eq!(err.word, words::BIRTH_NOT_CARD);
    }
}
