//! Card T2, GR24, GR9: lowerings of a line's maximum made at one moment are each judged on the
//! Grant as it stood at their own parents, and the accepted ones meet by the minimum, so the fold
//! reaches one state in every order.

use super::*;
use crate::role_table::powers;

/// Folds `acts` in this order on a copy of the log's part; what each fold said, and the part after.
fn fold_each(v: &Log, acts: &[&SignedAct]) -> (Vec<Result<(), Name>>, GrantPart) {
    let mut part = v.part.clone();
    let said = acts
        .iter()
        .map(|act| fold_act(&mut part, act, &v.people, &v.table, &no_chain(), &v.ancestry.ancestors(&act.id())).map_err(|r| r.word))
        .collect();
    (said, part)
}

/// The second reader's MEDs on `judge.rs:173` and `judge.rs:105` (GR24, GR9): a use that a lowering
/// had seen keeps its cap after a later widening of the Grant it had not seen; and a line that a
/// proved narrowing not folded yet added is attributed to the giver of the Grant it was added to.
#[test]
fn t2_a_lowering_reaches_the_same_acts_across_a_widening_and_a_line_added_by_a_proved_narrowing_has_its_giver() {
    let mut v = Log::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let (line, added) = (Id::of(P, &[b"a line"]), Id::of(P, &[b"a line added later"]));
    let g = Give::new(bob, None, set(&[powers::INVITE]), Reach::Vault, GrantKind::Ordinary).with_line_maxima([(line, 100)].into());
    let give = v.sign("alice", act_kinds::GIVE, payload(&g), vec![v.root]);
    v.fold(&give).expect("the give folds");
    let grant = grant_of(&give);
    let use_ = v.act_of_another_notion("bob", vec![give.id()]);
    let lower = Narrow { grant, at: Reach::Vault, removes: BTreeSet::new(), lower_maxima: [(line, 10)].into() };
    let narrow = v.sign("alice", act_kinds::NARROW, payload(&lower), vec![use_.id()]);
    v.fold(&narrow).expect("the lowering folds");
    let after = v.act_of_another_notion("bob", vec![narrow.id()]);
    let cap = |v: &Log, act: &SignedAct, ends: &[ProvedEnd]| {
        let t = v.table();
        let at = crate::ends::ActAt { act: act.id(), parents: &act.body.parents, ancestry: &v.ancestry, ends };
        let yes = judge_act(&bob, &powers::INVITE, &Reach::Vault, &v.part, t.as_ref(), &v.people, &no_chain(), Moment(50), &at).into_result().expect("a yes");
        (yes.line_maxima.clone(), yes.line_givers_at(&v.part, &at))
    };
    assert_eq!((cap(&v, &use_, &[]).0[&line], cap(&v, &after, &[]).0[&line]), (100, 10));
    let wider = g.clone().with_line_maxima([(line, 100)].into()).widening(grant);
    let widen = v.sign("alice", act_kinds::GIVE, payload(&wider), vec![narrow.id()]);
    v.fold(&widen).expect("the widening folds");
    assert_eq!((cap(&v, &use_, &[]).0[&line], cap(&v, &after, &[]).0[&line]), (100, 10), "the same caps once a widening neither had seen is folded");

    // A narrowing that adds a line, proved on its branch and not folded yet.
    let adds = Narrow { grant, at: Reach::Vault, removes: BTreeSet::new(), lower_maxima: [(added, 5)].into() };
    let adding = v.sign("alice", act_kinds::NARROW, payload(&adds), vec![widen.id()]);
    v.ancestry.add(&adding);
    let ends = [ProvedEnd { act: adding.id(), ends: crate::ends::ends_of(&adding.body.kind, &adding.body.payload).expect("an end") }];
    let (maxima, givers) = cap(&v, &after, &ends);
    assert_eq!(maxima.get(&added), Some(&5), "the proved narrowing caps the act it had not seen");
    assert_eq!(givers.get(&added), Some(&Giver::Person(v.person("alice"))), "and the line is its Grant's giver's");
}
