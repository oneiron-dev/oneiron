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

#[test]
fn t2_lowerings_of_one_moment_are_each_judged_at_their_own_parents_and_fold_to_one_state_in_every_order() {
    // Bob's Grant carries 100 on a line. At one moment, each on their own key and none knowing of
    // another: the Owner lowers it to 20 (and removes a power), Bob lowers his own to 10, and Carol,
    // who holds the power to take back, lowers it to 50 (and removes another power).
    let mut v = Log::new(&["alice", "bob", "carol"]);
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    let line = Id::of(P, &[b"a line"]);
    let carols = v.give("alice", carol, None, &[powers::TAKE_BACK], vec![v.root]);
    let g = Give::new(bob, None, set(&[powers::INVITE, powers::READ, powers::WORK]), Reach::Vault, GrantKind::Ordinary).with_line_maxima([(line, 100)].into());
    let give = v.sign("alice", act_kinds::GIVE, payload(&g), vec![carols.id()]);
    v.fold(&give).expect("the give folds");
    let grant = grant_of(&give);
    let seen_by_all = v.act_of_another_notion("bob", vec![give.id()]);
    let lower = |to: u64, removes: &[Name]| payload(&Narrow { grant, at: Reach::Vault, removes: set(removes), lower_maxima: [(line, to)].into() });
    let to_20 = v.sign("alice", act_kinds::NARROW, lower(20, &[powers::READ]), vec![seen_by_all.id()]);
    let to_10 = v.sign("bob", act_kinds::NARROW, lower(10, &[]), vec![seen_by_all.id()]);
    let to_50 = v.sign("carol", act_kinds::NARROW, lower(50, &[powers::WORK]), vec![seen_by_all.id()]);
    for act in [&to_20, &to_10, &to_50] {
        v.ancestry.add(act);
    }

    // The second reader's case, both orders of two: 20 then 10, and 10 then 20.
    let (said_a, two_a) = fold_each(&v, &[&to_20, &to_10]);
    let (said_b, two_b) = fold_each(&v, &[&to_10, &to_20]);
    assert_eq!((said_a, said_b), (vec![Ok(()), Ok(())], vec![Ok(()), Ok(())]), "each lowering counts in both orders");
    assert_eq!(two_a, two_b, "two lowerings: one state");
    assert_eq!(two_a.grant(&grant).expect("the Grant").0.line_maxima[&line], 10, "the least of the accepted");

    // Every order of three.
    let acts = [&to_20, &to_10, &to_50];
    let orders = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
    let folded: Vec<GrantPart> = orders
        .iter()
        .map(|o| {
            let (said, part) = fold_each(&v, &[acts[o[0]], acts[o[1]], acts[o[2]]]);
            assert_eq!(said, vec![Ok(()), Ok(()), Ok(())], "each lowering counts in the order {o:?}");
            part
        })
        .collect();
    for (o, part) in orders.iter().zip(&folded) {
        assert_eq!(part, &folded[0], "three lowerings: one state in the order {o:?}");
    }
    v.part = folded[0].clone();
    let (now, _) = v.part.grant(&grant).expect("the Grant");
    assert_eq!(now.line_maxima[&line], 10);
    assert_eq!(now.narrowings.len(), 2, "both removals are kept");

    // Each lowering reaches only the acts it had not seen: the use all three had seen keeps 100;
    // an act after one of them is still reached by the two others.
    let after_20 = v.act_of_another_notion("bob", vec![to_20.id()]);
    let cap = |v: &Log, act: &SignedAct| {
        let t = v.table();
        let at = crate::ends::ActAt { act: act.id(), parents: &act.body.parents, ancestry: &v.ancestry, ends: &[] };
        judge_act(&bob, &powers::INVITE, &Reach::Vault, &v.part, t.as_ref(), &v.people, &no_chain(), Moment(50), &at).into_result().expect("a yes").line_maxima[&line]
    };
    assert_eq!((cap(&v, &seen_by_all), cap(&v, &after_20)), (100, 10));

    // A later narrowing is judged at ITS parents too: one that knew of the 10 cannot set 15 (that
    // would widen), one that knew only of the 20 can, and the Grant still reads the least.
    let raise = v.sign("alice", act_kinds::NARROW, lower(15, &[]), vec![to_10.id(), to_20.id()]);
    assert_eq!(v.fold(&raise).map_err(|r| r.word), Err(words::LINE_MAXIMUM_WIDER));
    let fifteen = v.sign("carol", act_kinds::NARROW, lower(15, &[]), vec![to_20.id()]);
    v.fold(&fifteen).expect("15 lowers the 20 its signer knew");
    assert_eq!(v.part.grant(&grant).expect("the Grant").0.line_maxima[&line], 10);
}

/// The second reader's MED on `fold.rs:980`: the target of a narrowing or of a take-back is
/// resolved at the act's own parents, so an end of a Grant its signer had not seen given counts for
/// nothing whether the give is folded before it or not.
#[test]
fn t2_an_end_of_a_grant_its_signer_had_not_seen_given_counts_for_nothing_in_both_orders() {
    let mut v = Log::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let before = v.act_of_another_notion("alice", vec![v.root]);
    let give = v.give("alice", bob, None, &[powers::INVITE], vec![before.id()]);
    let grant = grant_of(&give);
    for (kind, bytes) in [
        (act_kinds::TAKE_BACK, payload(&TakeBack { grant })),
        (act_kinds::NARROW, payload(&Narrow { grant, at: Reach::Vault, removes: set(&[powers::INVITE]), lower_maxima: BTreeMap::new() })),
    ] {
        let end = v.sign("alice", kind, bytes, vec![before.id()]);
        v.ancestry.add(&end);
        let (said, part) = fold_each(&v, &[&end]);
        assert_eq!(said, vec![Err(words::UNKNOWN_GRANT)], "the give is folded, but the end's parents do not hold it");
        assert_eq!(part, v.part, "and the part is unchanged");
    }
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

/// GR3, GR22, card T2: a widening made without knowing of a narrowing of the same Grant does not
/// undo it. Met in either order, the widened Grant lacks the removed power and carries the lowered
/// maximum, and holds what the widening added.
#[test]
fn t2_a_widening_made_without_knowing_of_a_narrowing_does_not_undo_it_in_either_order() {
    let mut v = Log::new(&["alice", "bob", "carol"]);
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    let line = Id::of(P, &[b"a line"]);
    let carols = v.give("alice", carol, None, &[powers::TAKE_BACK], vec![v.root]);
    let g = Give::new(bob, None, set(&[powers::INVITE, powers::READ]), Reach::Vault, GrantKind::Ordinary).with_line_maxima([(line, 100)].into());
    let give = v.sign("alice", act_kinds::GIVE, payload(&g), vec![carols.id()]);
    v.fold(&give).expect("the give folds");
    let grant = grant_of(&give);
    let wider = Give::new(bob, None, set(&[powers::INVITE, powers::READ, powers::WORK]), Reach::Vault, GrantKind::Ordinary).with_line_maxima([(line, 100)].into()).widening(grant);
    let widen = v.sign("alice", act_kinds::GIVE, payload(&wider), vec![give.id()]);
    let less = Narrow { grant, at: Reach::Vault, removes: set(&[powers::READ]), lower_maxima: [(line, 10)].into() };
    let narrow = v.sign("carol", act_kinds::NARROW, payload(&less), vec![give.id()]);
    v.ancestry.add(&widen);
    v.ancestry.add(&narrow);
    let holds = |part: &GrantPart, power: &Name| judge(&bob, power, &Reach::Vault, part, &v.table, &v.people, &no_chain(), Moment(50)).into_result().map(|yes| yes.line_maxima.get(&line).copied());
    let mut seen = Vec::new();
    for order in [[&widen, &narrow], [&narrow, &widen]] {
        let (said, part) = fold_each(&v, &order);
        assert_eq!(said, vec![Ok(()), Ok(())], "both count");
        assert!(holds(&part, &powers::READ).is_err(), "the removed power stays removed");
        assert_eq!(holds(&part, &powers::WORK).ok(), Some(Some(10)), "the widening counts, under the lowered maximum");
        seen.push(part.grant(&grant).map(|(g, s)| (g.clone(), s)));
    }
    assert_eq!(seen[0], seen[1], "the Grant reads the same in both orders");
}
