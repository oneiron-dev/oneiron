//! The walk of the graph index, in a real vault with no embedder: from medium effort up a reply also holds the rows
//! linked to its seeds, over edges a pack committed (`proofs_host::linking_pack`).

use crate::set_up::*;
use core_pack_api::base::Id;
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::effort_plan::{Effort, EffortProfile};
use pack_recall_ranking::forms::{AskArgs, Read, Reply, Served, Signal, Why};
use proofs_host::linking_pack::{held_node, link, node};
use std::collections::BTreeSet;

/// A question that shares no word with any row of these vaults.
const NO_ROW: &str = "quarterly invoices";

/// `question` asked at `effort` and walked from `seeds` (none: from the word read's best rows).
fn from(seeds: &[&RowKey], question: &str, effort: Effort) -> AskArgs {
    AskArgs {
        question: question.into(),
        effort: Some(effort.name().into()),
        seeds: seeds.iter().map(|seed| (*seed).clone()).collect(),
        ..AskArgs::default()
    }
}

/// The served rows that name the walk among their parts.
fn walked(reply: &Reply) -> BTreeSet<&RowKey> {
    let by_the_walk = |row: &&Served| {
        let mut parts = row.parts.iter();
        parts.any(|part| part.signal == Signal::Walk && part.value > 0.0)
    };
    let rows = reply.rows.iter().filter(by_the_walk);
    rows.map(|row| &row.key).collect()
}

/// How many hits the walk gave, as the reply says it; `None`: the reply names no walk.
fn walk_hits(reply: &Reply) -> Option<u32> {
    let mut reads = reply.reads.iter();
    reads
        .find(|made| made.read == Read::Walk)
        .map(|made| made.hits)
}

fn id_of(entity: &RowKey) -> Id {
    Id::from_stored(&entity.key).expect("an entity's key is its id")
}

#[test]
fn a_row_one_link_from_a_seed_is_served_at_medium_from_named_seeds_and_from_the_best_rows() {
    let mut vault = opened_with_links();
    let heron = node(&mut vault, "n1", "a heron by the weir", home());
    let mill = node(&mut vault, "n2", "the old mill", home());
    link(&mut vault, &heron, &mill, home());
    let named = ask(&mut vault, &from(&[&heron], NO_ROW, Effort::Medium));
    let of_words = ask(&mut vault, &from(&[], "heron", Effort::Medium));
    for reply in [&named, &of_words] {
        assert_eq!(walked(reply), BTreeSet::from([&mill]), "{reply:?}");
        assert_eq!(walk_hits(reply), Some(1));
        let lacks = |why: &Why| matches!(why, Why::ReadNotMade { read, .. } if *read == Read::Walk);
        assert!(!reply.why.iter().any(lacks), "{:?}", reply.why);
    }
    let order: Vec<&RowKey> = of_words.rows.iter().map(|row| &row.key).collect();
    assert_eq!(
        order,
        [&heron, &mill],
        "a row only linked stands below the match"
    );
}

#[test]
fn the_step_between_a_row_and_its_entity_costs_no_link_and_a_row_with_no_entity_seeds_nothing() {
    let mut vault = opened_with_links();
    let heron = node(&mut vault, "n1", "a heron by the weir", home());
    let mill = node(&mut vault, "n2", "the old mill", home());
    link(&mut vault, &heron, &mill, home());
    let seen = claim(&mut vault, id_of(&heron), "facts.seen_by", "Ada", "c1");
    let owned = claim(&mut vault, id_of(&mill), "facts.owned_by", "Bea", "c2");
    let of_a_claim = ask(&mut vault, &from(&[&seen], NO_ROW, Effort::Medium));
    // The claim's own subject over no link, and over the one link the mill with what is said of it.
    let expected = BTreeSet::from([&heron, &mill, &owned]);
    assert_eq!(walked(&of_a_claim), expected, "{of_a_claim:?}");
    let note = record(&mut vault, "r1", "a note about nobody");
    let of_a_record = ask(&mut vault, &from(&[&note], NO_ROW, Effort::Medium));
    assert_eq!(
        (walk_hits(&of_a_record), of_a_record.rows.len()),
        (Some(0), 0)
    );
}

/// A row two links away is served at high and not at medium; at every effort the walk is as deep as its profile says.
#[test]
fn the_walk_goes_as_many_links_as_the_efforts_profile_says() {
    let mut vault = opened_with_links();
    let deepest = EffortProfile::today(Effort::Max).walk_depth as usize;
    let mut path = Vec::new();
    for n in 0..=deepest + 1 {
        path.push(node(
            &mut vault,
            &format!("n{n}"),
            "a stone of the path",
            home(),
        ));
    }
    for ends in path.windows(2) {
        link(&mut vault, &ends[0], &ends[1], home());
    }
    let two_links_away = &path[2];
    for effort in Effort::ALL {
        let reply = ask(&mut vault, &from(&[&path[0]], NO_ROW, effort));
        let links = EffortProfile::today(effort).walk_depth as usize;
        let within: BTreeSet<&RowKey> = path[1..=links].iter().collect();
        assert_eq!(walked(&reply), within, "at {}", effort.name());
        assert_eq!(walk_hits(&reply), (links > 0).then_some(links as u32));
        let served = reply.rows.iter().any(|row| row.key == *two_links_away);
        assert_eq!(served, effort >= Effort::High, "at {}", effort.name());
    }
}

/// Thirty rows match and leave the reader's budget room, so the walk, which started from the best twenty, is made again from
/// all of them. It goes no link further: not from the row it came to first.
#[test]
fn a_walk_made_again_from_more_rows_goes_no_link_further() {
    let mut vault = opened_with_links();
    let mill = node(&mut vault, "n1", "the old mill", home());
    let orchard = node(&mut vault, "n2", "the orchard gate", home());
    link(&mut vault, &mill, &orchard, home());
    for n in 0..30 {
        let heron = node(&mut vault, &format!("h{n}"), "a heron by the weir", home());
        link(&mut vault, &heron, &mill, home());
    }
    let reply = ask(&mut vault, &from(&[], "heron", Effort::Medium));
    let walks = reply.reads.iter().filter(|made| made.read == Read::Walk);
    assert_eq!(walks.count(), 2, "{:?}", reply.reads);
    assert_eq!(walked(&reply), BTreeSet::from([&mill]), "{reply:?}");
}

/// Two ways lead from the heron to the orchard, each across a row the second reader is not given: one of another
/// world, one that its holders alone read. Her replies are those of a vault that holds neither.
#[test]
fn a_withheld_row_is_not_served_not_counted_and_not_walked_across() {
    let (mut between, mut told) = (Vec::new(), Vec::new());
    for withheld in [true, false] {
        let mut vault = opened_with_links();
        let heron = node(&mut vault, "n1", "a heron by the weir", home());
        let mill = node(&mut vault, "n2", "the old mill", home());
        let orchard = node(&mut vault, "n3", "the orchard gate", home());
        link(&mut vault, &heron, &mill, home());
        let member = vault.let_in("member-d", Some(home()));
        if withheld {
            between.push(node(&mut vault, "n4", "the far pier", elsewhere()));
            between.push(held_node(&mut vault, "n5", "the locked shed", home()));
            for hidden in &between {
                link(&mut vault, &heron, hidden, home());
                link(&mut vault, hidden, &orchard, home());
            }
            let owners = ask(&mut vault, &from(&[], "heron", Effort::High));
            let all = BTreeSet::from([&mill, &orchard, &between[0], &between[1]]);
            assert_eq!(
                walked(&owners),
                all,
                "the Owner walks both ways: {owners:?}"
            );
        }
        // One moment for both vaults: a row's recency is read from it.
        vault.machine.at(1_000_000);
        let mut asked = vec![
            from(&[], "heron", Effort::Medium),
            from(&[], "heron", Effort::High),
            from(&[&heron], NO_ROW, Effort::Max),
        ];
        asked.extend(
            between
                .iter()
                .map(|hidden| from(&[hidden], "heron", Effort::High)),
        );
        let mut replies = Vec::new();
        for args in &asked {
            let mut reply = ask_by(&mut vault, Some(member.key), args);
            // A version is of the act that wrote the row, and no act is in two vaults.
            reply
                .rows
                .iter_mut()
                .for_each(|row| row.version = id_of(&heron));
            replies.push(reply);
        }
        assert_eq!(
            walked(&replies[1]),
            BTreeSet::from([&mill]),
            "{:?}",
            replies[1]
        );
        told.push(replies);
    }
    assert_eq!(told[0], told[1]);
}
