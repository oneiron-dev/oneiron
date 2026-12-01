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
    // The owner's ruling and ruling 8 of the flags (lead's word b11-3-1): the holder of the root
    // always stays; with no root holder handed, the take-back first in the order of the acts' ids
    // stands. The same part in both orders, with and without a root holder.
    let mut v = Log::new(&["alice", "bob"]);
    let (alice, bob) = (v.holder("alice"), v.holder("bob"));
    let alices = v.part.standing_of(&alice)[0].id;
    let bobs = v.give("alice", bob, Some(roles::OWNER), &[], vec![v.root]);
    let a_removes_b = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&bobs) }), vec![bobs.id()]);
    let b_removes_a = v.sign("bob", act_kinds::TAKE_BACK, payload(&TakeBack { grant: alices }), vec![bobs.id()]);
    v.ancestry.add(&a_removes_b);
    v.ancestry.add(&b_removes_a);
    let first_in_order = if a_removes_b.id() < b_removes_a.id() { "alice" } else { "bob" };
    for (root, stays) in [(None, first_in_order), (Some("alice"), "alice"), (Some("bob"), "bob")] {
        let root_holder = root.map(|n| v.person(n));
        let parts: Vec<GrantPart> = [[&a_removes_b, &b_removes_a], [&b_removes_a, &a_removes_b]]
            .iter()
            .map(|order| {
                let mut part = v.part.clone();
                for act in order {
                    let history = v.ancestry.ancestors(&act.id());
                    let handed = Handed { people: &v.people, role_table: &v.table, chain: &no_chain(), history: &history, rooting: Rooting::None };
                    let actor = v.people.person_of_key(&act.body.signer).expect("a signer who is in");
                    let proves = SignerProves::Person { actor, by: ProvedBy::OwnKey, owner_grade: true };
                    let _ = fold_act_proved_rooted(&mut part, act, &proves, &handed, root_holder);
                }
                part
            })
            .collect();
        assert_eq!(parts[0], parts[1], "root {root:?}: one state in both orders");
        assert_eq!(owners(&parts[0], &v.people), vec![v.person(stays)], "root {root:?}: {stays} stays");
    }
}
