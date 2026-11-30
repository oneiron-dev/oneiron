//! Two authorised take-backs of one Grant at one moment (lead's word b11-3-3): each accepted end's
//! act is kept on the entry, so `ended_by` and the acts the end reaches are the same in both orders.

use super::*;
use crate::role_table::powers;

#[test]
fn t2_two_take_backs_of_one_grant_at_one_moment_keep_both_ends_and_reach_the_same_acts_in_both_orders() {
    let mut v = Log::new(&["alice", "bob", "carol"]);
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    let bobs = v.give("alice", bob, None, &[powers::GIVE, powers::INVITE], vec![v.root]);
    // Bob passes a power on; Alice takes his Grant back and Bob gives it up, neither knowing of
    // the other, and the give-up had not seen the pass either.
    let g = Give::new(carol, None, set(&[powers::INVITE]), Reach::Vault, GrantKind::Ordinary);
    let pass_on = v.sign("bob", act_kinds::GIVE, payload(&g), vec![bobs.id()]);
    v.ancestry.add(&pass_on);
    let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&bobs) }), vec![pass_on.id()]);
    let give_up = v.sign("bob", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&bobs) }), vec![bobs.id()]);
    v.ancestry.add(&take);
    v.ancestry.add(&give_up);
    let fold_in = |order: [&SignedAct; 3]| {
        let mut part = v.part.clone();
        for act in order {
            fold_act(&mut part, act, &v.people, &v.table, &no_chain(), &v.ancestry.ancestors(&act.id())).expect("each act counts");
        }
        part
    };
    // Every order that meets an act after its ancestors (the pass is the take-back's parent).
    let parts = [
        fold_in([&pass_on, &take, &give_up]),
        fold_in([&pass_on, &give_up, &take]),
        fold_in([&give_up, &pass_on, &take]),
    ];
    let first = take.id().min(give_up.id());
    for part in &parts {
        assert_eq!(part, &parts[0], "one state in every order");
        assert_eq!(part.end_of(&grant_of(&bobs)).and_then(|e| e.by), Some(first), "ended by the first end in the order of the acts' ids");
        assert!(part.standing_of(&carol).is_empty(), "the give-up, which had not seen the pass, reaches it");
    }
}

/// Card T2, GR-3: a widening made without knowing of a take-back of the Grant its giver gave under
/// counts for nothing, and the Grant as the take-back knew it stays: one state in both orders.
#[test]
fn t2_a_widening_of_the_moment_of_a_take_back_counts_for_nothing_and_leaves_one_state_in_both_orders() {
    let mut v = Log::new(&["alice", "bob", "carol"]);
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    let bobs = v.give("alice", bob, None, &[powers::GIVE, powers::INVITE, powers::READ], vec![v.root]);
    let given = v.give("bob", carol, None, &[powers::INVITE], vec![bobs.id()]);
    let mut w = Give::new(carol, None, set(&[powers::INVITE, powers::READ]), Reach::Vault, GrantKind::Ordinary);
    w.widens = Some(grant_of(&given));
    let widen = v.sign("bob", act_kinds::GIVE, payload(&w), vec![given.id()]);
    let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&bobs) }), vec![given.id()]);
    v.ancestry.add(&widen);
    v.ancestry.add(&take);
    let fold_in = |order: [&SignedAct; 2]| {
        let mut part = v.part.clone();
        for act in order {
            let _ = fold_act(&mut part, act, &v.people, &v.table, &no_chain(), &v.ancestry.ancestors(&act.id()));
        }
        part
    };
    let (end_first, widen_first) = (fold_in([&take, &widen]), fold_in([&widen, &take]));
    assert_eq!(end_first, widen_first, "one state in both orders");
    let carols = end_first.grant(&grant_of(&given)).map(|(g, s)| (g.powers.clone(), s));
    assert_eq!(carols, Some((set(&[powers::INVITE]), GrantState::Standing)), "the Grant as the take-back knew it stays");
}
