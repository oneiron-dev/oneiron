//! Card T2 and GR22/GR23: Grant's own signed acts are judged on what their signer held at the act's
//! own parents, so the fold reaches one state whichever of two acts of one moment it meets first.

use super::*;
use crate::ends::EndCause;
use crate::role_table::powers;

/// Every Grant that stands, holder by holder, with the Grant it was given under.
fn standing(part: &GrantPart, v: &Log) -> Vec<(GrantId, Option<GrantId>)> {
    ["alice", "bob", "carol"].iter().flat_map(|n| part.standing_of(&v.holder(n)).into_iter().map(|g| (g.id, g.parent))).collect()
}

/// Folds `acts` in this order on a copy of the log's part; what each fold said, and the part after.
fn fold_in(v: &Log, acts: [&SignedAct; 2]) -> (Vec<Result<(), Name>>, GrantPart) {
    let mut part = v.part.clone();
    let said = acts
        .iter()
        .map(|act| {
            let history = v.ancestry.ancestors(&act.id());
            fold_act(&mut part, act, &v.people, &v.table, &no_chain(), &history).map_err(|r| r.word)
        })
        .collect();
    (said, part)
}

#[test]
fn t2_a_give_of_the_moment_of_a_take_back_stands_on_the_same_parent_in_both_orders() {
    // Bob holds two Grants that each let him give `invite`; Alice takes one back while Bob, not
    // knowing, gives `invite` to Carol. Which of the two is taken back, and how their ids sort, is
    // varied by acts placed before them, so both arrangements are met.
    let (mut met_reached, mut met_survivor) = (false, false);
    // The keys are drawn at random, so the test runs until both arrangements were met; the bound is
    // one that chance does not reach (one arrangement 4,096 times in a row).
    for round in 0..4096u32 {
        if met_reached && met_survivor {
            break;
        }
        let before = round % 6;
        for taken in [0usize, 1] {
            let mut v = Log::new(&["alice", "bob", "carol"]);
            let (bob, carol) = (v.holder("bob"), v.holder("carol"));
            let mut at = v.root;
            for _ in 0..before {
                at = v.act_of_another_notion("alice", vec![at]).id();
            }
            let one = v.give("alice", bob, None, &[powers::GIVE, powers::INVITE], vec![at]);
            let two = v.give("alice", bob, None, &[powers::GIVE, powers::INVITE], vec![one.id()]);
            let gone = grant_of(if taken == 0 { &one } else { &two });
            let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: gone }), vec![two.id()]);
            let g = Give { holder: carol, role: None, powers: set(&[powers::INVITE]), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
            let give = v.sign("bob", act_kinds::GIVE, payload(&g), vec![two.id()]);
            v.ancestry.add(&take);
            v.ancestry.add(&give);

            let (end_said, end_first) = fold_in(&v, [&take, &give]);
            let (give_said, give_first) = fold_in(&v, [&give, &take]);
            assert_eq!(standing(&end_first, &v), standing(&give_first, &v), "the same Grants stand in both orders (before {before}, taken {taken})");
            let carols = |part: &GrantPart| part.grant(&grant_of(&give)).filter(|(_, s)| *s == GrantState::Standing).map(|(g, _)| g.parent);
            assert_eq!(carols(&end_first), carols(&give_first), "Carol's Grant, if it stands, stands on the same parent in both orders");
            assert_eq!(give_said[0], Ok(()), "met first, the give counts on what Bob held at its parents");
            match carols(&give_first) {
                Some(parent) => {
                    met_survivor = true;
                    assert_ne!(parent, Some(gone), "a Grant under the one taken back never stands");
                    assert_eq!(end_said[1], Ok(()), "met after the end, a give under the survivor counts");
                }
                None => {
                    met_reached = true;
                    // Lead's word b11-3-2: in both orders the give folds into an entry that the end
                    // reaches (ended by that take-back), and writes nothing else: one state.
                    assert_eq!(end_said[1], Ok(()), "met after the end, the give folds into an ended entry");
                    for part in [&end_first, &give_first] {
                        let reached = part.end_of(&grant_of(&give)).expect("an ended entry");
                        assert_eq!((reached.by, reached.cause), (Some(take.id()), EndCause::ReachedByEnd));
                    }
                    assert_eq!(end_first, give_first, "one state in both orders");
                    for part in [&end_first, &give_first] {
                        assert!(part.standing_of(&carol).is_empty(), "Carol holds nothing in either order");
                    }
                }
            }
        }
    }
    assert!(met_reached && met_survivor, "both arrangements were met: a give under the Grant taken back, and one under the survivor");
}

#[test]
fn t2_an_end_signed_under_a_power_taken_back_at_its_moment_counts_in_both_orders() {
    // Card T2: an end is proved on its own branch, by its signer's standing among its own ancestors.
    // Bob holds `grant.take_back` and `invite`; Carol holds `invite` from Alice. Alice takes Bob's
    // Grant back while Bob, not knowing, narrows Carol's Grant, or takes it back. Both of Bob's ends
    // count in both orders.
    for kind in [act_kinds::NARROW, act_kinds::TAKE_BACK] {
        let mut v = Log::new(&["alice", "bob", "carol"]);
        let (bob, carol) = (v.holder("bob"), v.holder("carol"));
        let bobs = v.give("alice", bob, None, &[powers::TAKE_BACK, powers::INVITE], vec![v.root]);
        let carols = v.give("alice", carol, None, &[powers::INVITE, powers::READ], vec![bobs.id()]);
        let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&bobs) }), vec![carols.id()]);
        let bytes = if kind == act_kinds::NARROW {
            payload(&Narrow { grant: grant_of(&carols), at: Reach::Vault, removes: set(&[powers::INVITE]), lower_maxima: BTreeMap::new() })
        } else {
            payload(&TakeBack { grant: grant_of(&carols) })
        };
        let end = v.sign("bob", kind.clone(), bytes, vec![carols.id()]);
        v.ancestry.add(&take);
        v.ancestry.add(&end);
        let (end_said, end_first) = fold_in(&v, [&take, &end]);
        let (bob_said, bob_first) = fold_in(&v, [&end, &take]);
        assert_eq!((end_said[1].clone(), bob_said[0].clone()), (Ok(()), Ok(())), "{kind}: Bob's end counts in both orders");
        assert_eq!(end_first.grant(&grant_of(&carols)), bob_first.grant(&grant_of(&carols)), "{kind}: Carol's Grant is the same in both orders");
        assert_eq!(standing(&end_first, &v), standing(&bob_first, &v), "{kind}: the same Grants stand");
    }
}

#[test]
fn t2_a_delegation_under_a_grant_taken_back_at_its_moment_counts_for_nothing_in_both_orders() {
    let mut v = Log::new(&["alice", "bob", "carol"]);
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    let bobs = v.give("alice", bob, None, &[powers::GIVE, powers::INVITE], vec![v.root]);
    let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&bobs) }), vec![bobs.id()]);
    let d = Give { holder: carol, role: None, powers: set(&[powers::INVITE]), reach: Reach::Vault, kind: GrantKind::Delegate { ends: Moment(1_000) }, line_maxima: BTreeMap::new(), widens: None };
    let delegation = v.sign("bob", act_kinds::GIVE, payload(&d), vec![bobs.id()]);
    v.ancestry.add(&take);
    v.ancestry.add(&delegation);
    let (end_said, end_first) = fold_in(&v, [&take, &delegation]);
    let (give_said, give_first) = fold_in(&v, [&delegation, &take]);
    assert_eq!(end_said[1], Ok(()), "met after the end, the delegation folds into an entry the end reaches (lead's word b11-3-2)");
    assert_eq!(give_said[0], Ok(()), "met first, it counts on what Bob held at its parents");
    for part in [&end_first, &give_first] {
        assert_eq!(part.end_of(&grant_of(&delegation)).map(|e| (e.by, e.cause)), Some((Some(take.id()), EndCause::ReachedByEnd)), "the end reaches it");
    }
    assert_eq!(end_first, give_first, "one state in both orders");
    assert_eq!(standing(&end_first, &v), standing(&give_first, &v), "the same Grants stand in both orders");
}

#[test]
fn t2_an_end_never_reaches_itself() {
    // Vault's rule (`Ancestry::reaches`): judged with its own end proved, a give-up still stands on
    // the Grant it gives up, as the act that ends it.
    let mut v = Log::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let give = v.give("alice", bob, None, &[powers::INVITE], vec![v.root]);
    let up = v.sign("bob", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&give) }), vec![give.id()]);
    v.fold(&up).expect("a holder gives up its own Grant");
    let ends = [ProvedEnd { act: up.id(), ends: crate::ends::ends_of(&up.body.kind, &up.body.payload).expect("an end") }];
    let at = crate::ends::ActAt { act: up.id(), parents: &up.body.parents, ancestry: &v.ancestry, ends: &ends };
    assert!(stands_for(&v.part, &grant_of(&give), &at), "the end does not reach itself");
    let after = v.act_of_another_notion("bob", vec![up.id()]);
    let at = crate::ends::ActAt { act: after.id(), parents: &after.body.parents, ancestry: &v.ancestry, ends: &ends };
    assert!(!stands_for(&v.part, &grant_of(&give), &at), "and it reaches every act after it");
}

#[test]
fn t2_a_lowered_maximum_reaches_only_the_acts_it_had_not_seen_before_and_after_it_is_folded() {
    // The second reader's case: a use the lowering had seen keeps its cap whether the lowering is
    // handed in proved or folded already; an act after the lowering gets the lower cap.
    let mut v = Log::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let line = Id::of(P, &[b"a line"]);
    let g = Give::new(bob, None, set(&[powers::INVITE]), Reach::Vault, GrantKind::Ordinary).with_line_maxima([(line, 100)].into());
    let give = v.sign("alice", act_kinds::GIVE, payload(&g), vec![v.root]);
    v.fold(&give).expect("the give folds");
    let use_ = v.act_of_another_notion("bob", vec![give.id()]);
    let lower = Narrow { grant: grant_of(&give), at: Reach::Vault, removes: BTreeSet::new(), lower_maxima: [(line, 10)].into() };
    let narrow = v.sign("alice", act_kinds::NARROW, payload(&lower), vec![use_.id()]);
    v.ancestry.add(&narrow);
    let after = v.act_of_another_notion("bob", vec![narrow.id()]);
    let ends = [ProvedEnd { act: narrow.id(), ends: crate::ends::ends_of(&narrow.body.kind, &narrow.body.payload).expect("an end") }];
    let cap = |v: &Log, act: &SignedAct| {
        let t = v.table();
        let at = crate::ends::ActAt { act: act.id(), parents: &act.body.parents, ancestry: &v.ancestry, ends: &ends };
        judge_act(&bob, &powers::INVITE, &Reach::Vault, &v.part, t.as_ref(), &v.people, &no_chain(), Moment(50), &at).into_result().expect("a yes").line_maxima[&line]
    };
    assert_eq!((cap(&v, &use_), cap(&v, &after)), (100, 10), "handed in proved");
    v.fold(&narrow).expect("the narrowing folds");
    assert_eq!((cap(&v, &use_), cap(&v, &after)), (100, 10), "folded: the same caps");
}

#[test]
fn t2_a_narrowing_and_a_take_back_of_one_grant_at_one_moment_fold_to_one_state_in_both_orders() {
    // Two acts of one moment on two keys, each the next act of its own key, on the same parent:
    // the holder gives its Grant up while the giver, not knowing, narrows it.
    let mut v = Log::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let give = v.give("alice", bob, None, &[powers::INVITE, powers::READ], vec![v.root]);
    let take = v.sign("bob", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&give) }), vec![give.id()]);
    let lower = Narrow { grant: grant_of(&give), at: Reach::Vault, removes: set(&[powers::INVITE]), lower_maxima: BTreeMap::new() };
    let narrow = v.sign("alice", act_kinds::NARROW, payload(&lower), vec![give.id()]);
    v.ancestry.add(&take);
    v.ancestry.add(&narrow);
    let (end_said, end_first) = fold_in(&v, [&take, &narrow]);
    let (narrow_said, narrow_first) = fold_in(&v, [&narrow, &take]);
    assert_eq!((end_said[1].clone(), narrow_said[0].clone()), (Ok(()), Ok(())), "the narrowing counts in both orders");
    assert_eq!(end_first, narrow_first, "one state whichever the fold met first");
}
