use super::*;
use crate::role_table::roles;

#[test]
fn gr18_two_owners_who_remove_each_other_at_one_moment_leave_one_owner_in_both_orders() {
    let mut v = Vault::new(&["alice", "bob"]);
    let (alice, bob) = (v.holder("alice"), v.holder("bob"));
    let alices = v.part.standing_of(&alice)[0].id;
    let bobs = v.give_after("alice", bob, Some(roles::OWNER), &[], v.first.id());
    let mut take = |by, grant| v.sign_after(by, act_kinds::TAKE_BACK, payload(&TakeBack { grant }), bobs.id());
    let a_removes_b = take("alice", grant_of(&bobs));
    let b_removes_a = take("bob", alices);
    let first_in_order = if a_removes_b.id() < b_removes_a.id() { "alice" } else { "bob" };
    for (root, stays) in [(None, first_in_order), (Some("alice"), "alice"), (Some("bob"), "bob")] {
        let root_holder = root.map(|n| v.person(n));
        let orders = [[&a_removes_b, &b_removes_a], [&b_removes_a, &a_removes_b]];
        let parts = orders.map(|order| {
            let mut part = v.part.clone();
            for (i, act) in order.into_iter().enumerate() {
                let history = v.ancestry.ancestors(&act.id());
                let handed = Handed {
                    people: &v.people, role_table: &v.table, chain: &no_chain(),
                    history: &history, rooting: Rooting::None,
                };
                let actor = v.people.person_of_key(&act.body.signer).unwrap();
                let proof = SignerProves::Person { actor, by: ProvedBy::OwnKey, owner_grade: true };
                let result = fold_act_proved_rooted(&mut part, act, &proof, &handed, root_holder);
                let loses = i == 1 && actor != v.person(stays);
                assert_eq!(result.err().map(|r| r.word), loses.then_some(words::LAST_OWNER));
            }
            part
        });
        assert_eq!(parts[0], parts[1], "root {root:?}: one state in both orders");
        assert_eq!(owners(&parts[0], &v.people), vec![v.person(stays)], "root {root:?}: {stays} stays");
    }
}
