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
    for before in 0..6u8 {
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
                    assert_eq!(end_said[1], Err(words::CONCURRENT_TAKE_BACK), "met after the end, a give under the Grant taken back counts for nothing");
                    assert_eq!(give_first.end_of(&grant_of(&give)).map(|e| e.cause), Some(EndCause::ReachedByEnd));
                }
            }
        }
    }
    assert!(met_reached && met_survivor, "both arrangements were met: a give under the Grant taken back, and one under the survivor");
}
