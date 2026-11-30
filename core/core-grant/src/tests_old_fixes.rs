//! Old-fix properties of brief 11 that had no test naming them: GR14 and GR18.

use super::*;
use crate::role_table::{powers, roles};

/// GR14: Grant standing is judged in the deciding snapshot with one reading of its clock, never
/// from the earlier admission. Work admitted under a Grant that ends by time is refused under that
/// exact Grant once the one `now` handed in is at its end, with the same folded part and no lapse
/// folded in between.
#[test]
fn gr14_standing_is_judged_at_the_deciding_moment_by_the_one_clock_handed_in_never_from_the_admission() {
    let mut v = Log::new(&["alice"]);
    let operator = Holder::machine(id("a machine of support"));
    let g = Give::new(operator, None, set(&[powers::READ]), Reach::Vault, GrantKind::Support { ends: Moment(5_000) });
    let give = v.sign("alice", act_kinds::GIVE, payload(&g), vec![v.root]);
    v.fold(&give).expect("an Owner gives a support Grant");
    let t = v.table();
    let under = |now: u64| judge_under(grant_of(&give), &operator, &powers::READ, &Reach::Vault, &v.part, t.as_ref(), &v.people, &no_chain(), Moment(now));
    assert!(under(4_999).is_yes(), "admitted before the end");
    assert!(!under(5_000).is_yes(), "the same part, judged again at the end: the admission does not carry over");
    assert_eq!(v.part.grant(&grant_of(&give)).map(|(_, s)| s), Some(GrantState::Standing), "no lapse was folded: the clock alone decided");
}

/// GR18: a shared vault always has a live Owner, also after two Owners remove each other on two
/// branches and the branches meet, in whichever order the fold meets the two take-backs. (WHO
/// stays is the act met first today; one answer for both orders is a line for the lead.)
#[test]
fn gr18_two_owners_who_remove_each_other_at_one_moment_leave_one_owner_in_both_orders() {
    let mut v = Log::new(&["alice", "bob"]);
    let (alice, bob) = (v.holder("alice"), v.holder("bob"));
    let alices = v.part.standing_of(&alice)[0].id;
    let bobs = v.give("alice", bob, Some(roles::OWNER), &[], vec![v.root]);
    let a_removes_b = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&bobs) }), vec![bobs.id()]);
    let b_removes_a = v.sign("bob", act_kinds::TAKE_BACK, payload(&TakeBack { grant: alices }), vec![bobs.id()]);
    v.ancestry.add(&a_removes_b);
    v.ancestry.add(&b_removes_a);
    for order in [[&a_removes_b, &b_removes_a], [&b_removes_a, &a_removes_b]] {
        let mut part = v.part.clone();
        let said: Vec<Result<(), Name>> = order
            .iter()
            .map(|act| fold_act(&mut part, act, &v.people, &v.table, &no_chain(), &v.ancestry.ancestors(&act.id())).map_err(|r| r.word))
            .collect();
        assert_eq!(said, vec![Ok(()), Err(words::LAST_OWNER)], "the removal that would leave no Owner counts for nothing");
        assert_eq!(owners(&part, &v.people).len(), 1, "one Owner stays");
    }
}
