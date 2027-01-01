use super::*;
use crate::role_table::powers;

#[test]
fn t2_a_lowering_reaches_the_same_acts_across_a_widening_and_a_line_added_by_a_proved_narrowing_has_its_giver() {
    let mut v = Vault::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let (line, added) = (id("a line"), id("a line added later"));
    let g = limited(bob, &[powers::INVITE], &[(line, 100)]);
    let give = v.submit_after("alice", act_kinds::GIVE, &g, v.first.id()).unwrap();
    let grant = grant_of(&give);
    let seen = v.use_by_bob(give.id());
    let lower = Narrow { grant, at: Reach::Vault, removes: BTreeSet::new(), lower_maxima: [(line, 10)].into() };
    let narrow = v.submit_after("alice", act_kinds::NARROW, &lower, seen.id()).unwrap();
    let after = v.use_by_bob(narrow.id());
    let cap = |v: &Vault, act: &SignedAct, ends: &[ProvedEnd]| {
        let t = RoleTable::read(&v.table);
        let at = crate::ends::ActAt { act: act.id(), parents: &act.body.parents, ancestry: &v.ancestry, ends };
        let verdict = judge_act(
            &bob, &powers::INVITE, &Reach::Vault, &v.part, t.as_ref(), &v.people, &no_chain(), Moment(50), &at,
        );
        let yes = verdict.into_result().unwrap();
        let givers = yes.line_givers_at(&v.part, &at);
        (yes.line_maxima, givers)
    };
    let caps = |v: &Vault| [cap(v, &seen, &[]).0[&line], cap(v, &after, &[]).0[&line]];
    assert_eq!(caps(&v), [100, 10]);
    let wider = g.widening(grant);
    let widen = v.submit_after("alice", act_kinds::GIVE, &wider, narrow.id()).unwrap();
    assert_eq!(caps(&v), [100, 10], "neither act knew about the widening");

    // A narrowing that adds a line, proved on its branch and not folded yet.
    let adds = Narrow { grant, at: Reach::Vault, removes: BTreeSet::new(), lower_maxima: [(added, 5)].into() };
    let adding = v.sign_after("alice", act_kinds::NARROW, payload(&adds), widen.id());
    let ends = [ends::proved(&adding)];
    let (maxima, givers) = cap(&v, &after, &ends);
    assert_eq!(maxima, [(line, 10), (added, 5)].into());
    assert_eq!(givers, [line, added].map(|id| (id, Giver::Person(v.person("alice")))).into());
}
