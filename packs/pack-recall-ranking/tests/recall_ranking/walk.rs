use crate::set_up::*;
use core_pack_api::base::Id;
use core_pack_api::rows::store::RowKey;
use pack_recall_ranking::effort_plan::{Effort, EffortProfile};
use pack_recall_ranking::forms::{AskArgs, Read, Reply, Served, Signal, Why};
use proofs_host::linking_pack::{held_node, link, node};
use std::collections::BTreeSet;

const NO_ROW: &str = "quarterly invoices";

fn from(seeds: &[&RowKey], question: &str, effort: Effort) -> AskArgs {
    AskArgs {
        question: question.into(),
        effort: Some(effort.name().into()),
        seeds: seeds.iter().map(|seed| (*seed).clone()).collect(),
        ..AskArgs::default()
    }
}

fn walked(reply: &Reply) -> BTreeSet<&RowKey> {
    let by_the_walk = |row: &&Served| {
        let mut parts = row.parts.iter();
        parts.any(|part| part.signal == Signal::Walk && part.value > 0.0)
    };
    let rows = reply.rows.iter().filter(by_the_walk);
    rows.map(|row| &row.key).collect()
}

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
    let [heron, mill] = node_path(
        &mut vault,
        [("n1", "a heron by the weir"), ("n2", "the old mill")],
    );
    let named = ask(&mut vault, &from(&[&heron], NO_ROW, Effort::Medium));
    let of_words = ask(&mut vault, &from(&[], "heron", Effort::Medium));
    for reply in [&named, &of_words] {
        assert_eq!(walked(reply), BTreeSet::from([&mill]), "{reply:?}");
        assert_eq!(walk_hits(reply), Some(1));
        let lacks = |why: &Why| matches!(why, Why::ReadNotMade { read, .. } if *read == Read::Walk);
        assert!(!reply.why.iter().any(lacks), "{:?}", reply.why);
    }
    let order = served(&of_words);
    assert_eq!(
        order,
        [&heron, &mill],
        "a row only linked stands below the match"
    );
}

#[test]
fn the_step_between_a_row_and_its_entity_costs_no_link_and_a_row_with_no_entity_seeds_nothing() {
    let mut vault = opened_with_links();
    let [heron, mill] = node_path(
        &mut vault,
        [("n1", "a heron by the weir"), ("n2", "the old mill")],
    );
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

#[test]
fn the_walk_goes_as_many_links_as_the_efforts_profile_says() {
    let mut vault = opened_with_links();
    let deepest = EffortProfile::today(Effort::Max).walk_depth as usize;
    let path: Vec<_> = (0..=deepest + 1)
        .map(|n| node(&mut vault, &format!("n{n}"), "a stone of the path", home()))
        .collect();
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
        let served = served(&reply).contains(&two_links_away);
        assert_eq!(served, effort >= Effort::High, "at {}", effort.name());
    }
}

#[test]
fn a_walk_made_again_from_more_rows_goes_no_link_further() {
    let mut vault = opened_with_links();
    let [mill, _] = node_path(
        &mut vault,
        [("n1", "the old mill"), ("n2", "the orchard gate")],
    );
    for n in 0..30 {
        let heron = node(&mut vault, &format!("h{n}"), "a heron by the weir", home());
        link(&mut vault, &heron, &mill, home());
    }
    let reply = ask(&mut vault, &from(&[], "heron", Effort::Medium));
    let walks = reply.reads.iter().filter(|made| made.read == Read::Walk);
    assert_eq!(walks.count(), 2, "{:?}", reply.reads);
    assert_eq!(walked(&reply), BTreeSet::from([&mill]), "{reply:?}");
}

#[test]
fn a_withheld_row_is_not_served_not_counted_and_not_walked_across() {
    let mut between = Vec::new();
    let [hidden, clean] = [true, false].map(|withheld| {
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
        assert_eq!(walked(&replies[1]), BTreeSet::from([&mill]));
        replies
    });
    assert_eq!(hidden, clean);
}
