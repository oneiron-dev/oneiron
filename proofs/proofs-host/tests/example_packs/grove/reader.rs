//! The moves of `grove` through the real Gate with a reader who is NOT the Owner: a member of the home world, let in
//! the real way, who is shown what stands in that world and not what stands in another. Each test is named as the sentence it proves.

use super::*;

/// A world the member is no member of: what the Owner plants there the member is not shown.
fn elsewhere() -> core_pack_api::rows::scope::Place {
    core_pack_api::rows::scope::Place::whole_world(Id::of(
        core_pack_api::base::fingerprint::Purpose::new("proofs.grove"),
        &[b"the Owner's other world"],
    ))
}

#[test]
fn a_members_delete_of_a_parent_whose_child_they_are_not_shown_asks_the_pick_and_touches_no_child()
{
    let mut vault = vault();
    let bob = vault.let_in("Bob", Some(home()));
    let oak: Id = vault.done_by(
        Some(bob.key),
        PLANT,
        &("oak".to_string(), None::<Id>),
        home(),
    );
    let ash = vault.owner(PLANT, &("ash".to_string(), Some(oak)), elsewhere());
    let shown = |vault: &mut Vault, tree| {
        vault.done_by::<_, bool>(Some(bob.key), SHOWN, &tree_key(tree), home())
    };
    assert!(!shown(&mut vault, ash));
    assert!(shown(&mut vault, oak));
    let old_verb = proofs_host::refused(vault.call_at(
        Some(bob),
        core_gate::core_body::part_a::memory::DELETE_OWN,
        &tree_key(oak),
        home(),
    ));
    assert_eq!(
        old_verb.word,
        Name::new("memory.children_need_a_pick"),
        "{old_verb}"
    );
    let fell = |vault: &mut Vault, pick: Option<ChildPick>| {
        proofs_host::refused(vault.call_as(&bob.key, FELL, &(oak, pick), home())).word
    };
    assert_eq!(
        fell(&mut vault, None),
        Name::new("memory.children_need_a_pick")
    );
    for pick in [ChildPick::Cascade, ChildPick::Promote] {
        assert_eq!(
            fell(&mut vault, Some(pick)),
            Name::new("memory.not_shown"),
            "{pick:?}"
        );
    }
    assert!(
        stands(&mut vault, &tree_key(oak)) && stands(&mut vault, &tree_key(ash)),
        "the parent stands and the hidden child is untouched"
    );
}
