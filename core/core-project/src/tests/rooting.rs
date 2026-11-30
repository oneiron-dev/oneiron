//! The root seal's proof (`CHOICE[rooting-proof]` at `fold::root_seals_for_owner`): People's first
//! admission, a value that a hand-over of the home never changes.

use super::*;
use crate::fold::{in_force, signer_of};
use core_people::{FirstAdmission, Rooting};

/// Start B: ann holds no key; our host's key (a fixture key unbound from its person) signed the
/// first admission. Returns the vault, the machine with the root project, the root, and the keys.
fn start_b() -> (Vault, Machine, ProjectId, FirstAdmission, KeyHandle) {
    let mut v = Vault::new();
    let ann = person("ann");
    let ann_key = v.keys.public(&v.handles[&ann]).expect("ann's key");
    v.people.unbind_key(&ann_key);
    let host = v.handles[&person("nia")].clone();
    let host_key = v.keys.public(&host).expect("our host's key");
    v.people.unbind_key(&host_key);
    let first = FirstAdmission { act: core_vault::ActId::of(&[b"the rooting"]), root: host_key, person: ann };
    let mut m = Machine::new("one");
    let (root, batch) = first_commit(&m.view(), ann, PersonKind::Human, vault_place(), Moment(1)).expect("the first commit");
    m.apply(batch);
    (v, m, root, first, host)
}

/// After a hand-over of the home the custody key is another machine's; the first admission is the
/// same value. The rooting's seal still counts, and a seal by the new custody key for the same
/// person does not, in the move and in a fold of the history from nothing.
#[test]
fn rooting_proof_after_a_hand_over_of_the_home_the_first_seal_counts_and_the_new_custody_keys_does_not() {
    let (mut v, mut m, root, first, host) = start_b();
    let handed = v.handed().with_rooting(Rooting::Hosted { host: first.root }, Some(first));
    let body = draft_seal(&m.view(), root, Moment(2), &handed).expect("a seal's draft");
    let by_root = SignedRevision::sign(body.clone(), first.person, &v.keys, &host).expect("our host's key signs");
    m.apply(seal(&m.view(), &by_root, &handed).expect("the rooting's seal counts"));

    // The hand-over: the new home's key is now the custody key; it speaks for nobody.
    let new_home = v.handles[&person("eve")].clone();
    let new_home_key = v.keys.public(&new_home).expect("the new home's key");
    v.people.unbind_key(&new_home_key);
    let after = v.handed().with_rooting(Rooting::Hosted { host: new_home_key }, Some(first));
    m.apply(refresh(&m.view(), root, &after).expect("folded again after the hand-over"));
    assert!(read_in_force(&m.view(), root).is_some_and(|f| f.seats.board.contains(&first.person)), "the first seal still counts");

    let by_new_home = SignedRevision::sign(body, first.person, &v.keys, &new_home).expect("the new home's key signs");
    assert_eq!(signer_of(&by_new_home, &after).expect_err("the custody key plays no part").word, words::KEY_NOT_SIGNERS);
    assert_eq!(seal(&m.view(), &by_new_home, &after).expect_err("the new home cannot seal").word, words::KEY_NOT_SIGNERS);
    assert!(in_force(root, std::slice::from_ref(&by_new_home), &after).is_none(), "a history sealed only by the new home has nothing in force");
    assert!(in_force(root, &[by_new_home, by_root], &after).is_some_and(|f| f.seats.board.contains(&first.person)));
}

/// The key that signed the first admission seals for the person it admitted and for nobody else,
/// also not for another Owner.
#[test]
fn rooting_proof_a_seal_by_the_first_key_for_another_owner_does_not_count() {
    let (v, m, root, first, host) = start_b();
    let bob = person("bob");
    let mut handed = v.handed().with_rooting(Rooting::Hosted { host: first.root }, Some(first));
    handed.owners.persons.insert(bob);
    let body = draft_seal(&m.view(), root, Moment(2), &handed).expect("a seal's draft");
    let for_bob = SignedRevision::sign(body, bob, &v.keys, &host).expect("our host's key signs");
    assert_eq!(seal(&m.view(), &for_bob, &handed).expect_err("bob is an Owner the rooting did not admit").word, words::KEY_NOT_SIGNERS);
    assert!(in_force(root, &[for_bob], &handed).is_none());
}
