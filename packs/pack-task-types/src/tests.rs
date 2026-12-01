//! The declaration and the pure rules on their own. Each case of the old `#[cfg(test)]` blocks of
//! `task_type/mod.rs`, `placement.rs` and `split.rs` that a rule here keeps, and each numbered fix (FIX 2971, 9052,
//! 9053), is a case a property can produce.

use crate::declaration;
use crate::forms::{Axis, Evidence, PlacedBy, Promotion, Scope, Seed, Tree};
use crate::placement::{self, Request};
use crate::tree::{self, ROOT, Wins};
use core_pack_api::{Access, Undo};
use core_pack_api::rows::store::RowKey;
use proptest::prelude::*;

fn ev(node: &str, axis: Axis, winner: &str, runs: u64) -> Evidence {
    Evidence { node: node.into(), axis, winner: winner.into(), runs, rests_on: Vec::new() }
}

fn split_solve(tree: &mut Tree, a: u64, b: u64, min: u64) -> Result<Vec<crate::forms::TypeRef>, tree::Refused> {
    tree.split("solve", Axis::WinningModel, &Wins::of(&[ev("solve", Axis::WinningModel, "model-a", a), ev("solve", Axis::WinningModel, "model-b", b)]), min)
}

#[test]
fn the_declaration_is_stable_and_every_undo_names_a_declared_verb() {
    let d = declaration();
    assert_eq!(d.pin(), declaration().pin());
    for verb in &d.verbs {
        if let Access::Write { undo: Undo::ByVerb { verb: undo }, .. } = &verb.access {
            assert!(d.verbs.iter().any(|v| &v.name == undo), "{} names {} as its undo", verb.name, undo);
        }
    }
    assert_eq!(d.keys.len(), 4, "the four numbers of the old code, each a key");
}

#[test]
fn the_seeded_tree_is_version_one_with_the_root_and_seven_types_under_it() {
    let tree = Tree::seeded();
    assert_eq!(tree.version, tree::SEEDED_VERSION);
    assert_eq!(tree.scope, Scope::Vault);
    assert_eq!(tree.check_whole(), Ok(()));
    assert_eq!(tree.children(ROOT).len(), 7);
    for seed in Seed::ALL {
        assert_eq!(tree.node(seed.word()).and_then(|n| n.parent.as_deref()), Some(ROOT));
        assert_eq!(Seed::parse(seed.word()), Some(seed));
    }
    assert_eq!(tree.path("judge").iter().map(|n| n.node.as_str()).collect::<Vec<_>>(), ["judge", ROOT]);
}

#[test]
fn a_split_with_fewer_runs_than_the_key_is_refused_and_names_the_key() {
    let mut tree = Tree::seeded();
    let refused = split_solve(&mut tree, 5, 2, 3).unwrap_err();
    assert_eq!(refused.key, Some("tasktype.split.min_runs_per_winner"));
    assert_eq!(tree, Tree::seeded(), "a refused split changes nothing");
    let made = split_solve(&mut tree, 5, 2, 1).expect("with the key at 1 the same split lands");
    assert_eq!(made.len(), 2);
    assert_eq!(tree.version, 2);
}

#[test]
fn a_split_needs_a_disagreement_not_a_topic() {
    let mut tree = Tree::seeded();
    assert!(tree.split("solve", Axis::WinningModel, &Wins::default(), 3).is_err());
    assert!(split_solve(&mut tree, 9, 0, 3).is_err(), "one winner alone is no disagreement");
    assert!(tree.split("nowhere", Axis::WinningModel, &Wins::default(), 3).is_err());
}

#[test]
fn fix_2971_a_type_whose_children_merged_splits_again_into_fresh_children() {
    let mut tree = Tree::seeded();
    let first = split_solve(&mut tree, 4, 4, 3).unwrap();
    // The two children agree on nothing they both lead: they merge back.
    let merged = tree.merge(&first[0].node, &first[1].node, &Wins::default(), 3).unwrap();
    assert_eq!(merged.node, "solve");
    assert!(tree.resolve(&first[0].node).is_some_and(|n| n.node == "solve"), "an old placement reads through the tombstone");
    let second = split_solve(&mut tree, 4, 4, 3).unwrap();
    assert!(second.iter().all(|c| first.iter().all(|f| f.node != c.node)), "a fresh id for each generation");
    assert_eq!(tree.version, 4);
}

#[test]
fn siblings_merge_only_when_they_agree() {
    let mut tree = Tree::seeded();
    let wins = Wins::of(&[ev("build", Axis::WinningModel, "m1", 5), ev("solve", Axis::WinningModel, "m2", 5)]);
    assert!(tree.merge("build", "solve", &wins, 3).is_err());
    assert!(tree.merge("build", "build", &Wins::default(), 3).is_err());
    let agree = Wins::of(&[ev("build", Axis::WinningModel, "m1", 5), ev("solve", Axis::WinningModel, "m1", 5)]);
    assert_eq!(tree.merge("build", "solve", &agree, 3).unwrap().node, ROOT);
}

#[test]
fn a_fork_names_the_version_it_left() {
    let mut vault = Tree::seeded();
    split_solve(&mut vault, 3, 3, 3).unwrap();
    let fork = vault.fork(false);
    assert_eq!(fork.scope, Scope::Project { forked_from_version: 2, seeded_at_birth: false });
    assert_eq!(fork.version, 3);
    assert_eq!(fork.nodes, vault.nodes);
}

#[test]
fn a_promotion_needs_enough_held_out_runs_that_held_up() {
    let mut fork = Tree::seeded().fork(false);
    let leaf = split_solve(&mut fork, 3, 3, 3).unwrap().remove(0).node;
    let mut upstream = Tree::seeded();
    assert_eq!(fork.promote_leaf_to(&mut upstream, &leaf, 7, 7, 8).unwrap(), (Promotion::HeldOutInsufficient, false));
    assert_eq!(fork.promote_leaf_to(&mut upstream, &leaf, 8, 4, 8).unwrap(), (Promotion::NotUsefulUpstream, false));
    assert!(fork.promote_leaf_to(&mut upstream, &leaf, 8, 9, 8).is_err(), "more wins than runs is no evidence");
    let (promoted, changed) = fork.promote_leaf_to(&mut upstream, &leaf, 8, 5, 8).unwrap();
    assert!(changed);
    assert_eq!(promoted, Promotion::Promoted(upstream.type_ref(&leaf)));
}

#[test]
fn fix_9052_a_promoted_leaf_names_the_upstream_twin_of_its_split() {
    // The fork split, merged and split again (its child is of generation 1); upstream split once (generation 0).
    let mut fork = Tree::seeded().fork(false);
    let first = split_solve(&mut fork, 3, 3, 3).unwrap();
    fork.merge(&first[0].node, &first[1].node, &Wins::default(), 3).unwrap();
    let leaf = split_solve(&mut fork, 3, 3, 3).unwrap().remove(0).node;
    let mut upstream = Tree::seeded();
    let twins = split_solve(&mut upstream, 3, 3, 3).unwrap();
    assert_ne!(leaf, twins[0].node);
    let before = upstream.clone();
    let (promoted, changed) = fork.promote_leaf_to(&mut upstream, &leaf, 8, 8, 8).unwrap();
    assert_eq!(promoted, Promotion::Promoted(upstream.type_ref(&twins[0].node)), "never a second live child for that split");
    assert!(!changed);
    assert_eq!(upstream, before);
}

#[test]
fn placement_by_keywords_hint_and_nothing() {
    let tree = Tree::seeded();
    let options = placement::options(&tree);
    let read = |label: &str, hint: Option<Seed>| placement::rule_read(&tree, &Request { label: Some(label), spec_text: None, kind_hint: hint }, &options);
    let fix = read("Fix the flaky login test", None).unwrap();
    assert_eq!((fix.node.as_str(), fix.evidence), ("solve", true));
    assert_eq!(placement::place_by_rule(&tree, Some(&fix)), (tree.type_ref("solve"), PlacedBy::Rule));
    // A tie between seeds reads nothing; nothing is unsure; unsure is the root.
    assert_eq!(read("review and fix", None), None);
    assert_eq!(placement::place_by_rule(&tree, None), (tree.root_ref(), PlacedBy::Unsure));
    // A hint alone is a weak prior: unsure, so the root, when the rule reads alone.
    let hint = read("something", Some(Seed::Build)).unwrap();
    assert!(!hint.evidence);
    assert_eq!(placement::place_by_rule(&tree, Some(&hint)), (tree.root_ref(), PlacedBy::Unsure));
    assert_eq!(placement::rule_chance_permille(&hint, 500), 500);
    assert_eq!(placement::rule_chance_permille(&fix, 500), 1000);
    // Words inside words do not count.
    assert_eq!(read("prefixing and unbuilding", None), None);
}

#[test]
fn placement_descends_into_the_split_child_the_text_names() {
    let mut tree = Tree::seeded();
    let wins = Wins::of(&[ev("solve", Axis::WinningModel, "alpha", 3), ev("solve", Axis::WinningModel, "beta", 3)]);
    let children = tree.split("solve", Axis::WinningModel, &wins, 3).unwrap();
    let options = placement::options(&tree);
    let read = |label: &str| placement::rule_read(&tree, &Request { label: Some(label), spec_text: None, kind_hint: None }, &options).unwrap().node;
    let beta = tree.nodes.iter().find(|n| n.split_winner.as_deref() == Some("beta")).unwrap();
    assert!(children.iter().any(|c| c.node == beta.node));
    assert_eq!(read("fix it with Beta"), beta.node);
    // As in the old reader, a winner is matched as one whole word: `model-b` is two words and never matches.
    assert_eq!(read("fix it"), "solve");
}

#[test]
fn the_answer_of_the_judgment_places_or_the_root_stands() {
    let tree = Tree::seeded();
    let options = placement::options(&tree);
    let judge = placement::label_of("judge").unwrap();
    assert_eq!(placement::place_from_answer(&tree, &options, Some(&judge)), (tree.type_ref("judge"), PlacedBy::Judgment));
    assert_eq!(placement::place_from_answer(&tree, &options, None), (tree.root_ref(), PlacedBy::Unsure), "an abstention is the root");
    let stranger = placement::label_of("nowhere").unwrap();
    assert_eq!(placement::place_from_answer(&tree, &options, Some(&stranger)), (tree.root_ref(), PlacedBy::Unsure));
    let question = placement::question(&tree, &RowKey::new(crate::kinds::PLACEMENT, b"t".to_vec()), &options);
    assert_eq!(question.labels.len(), options.len());
    assert_eq!(question.labels.first().and_then(placement::node_of_label), Some(ROOT));
}

#[test]
fn fix_9566_a_tree_that_is_not_whole_is_refused() {
    let whole = Tree::seeded();
    let with = |change: &dyn Fn(&mut Tree)| {
        let mut t = whole.clone();
        change(&mut t);
        t.check_whole()
    };
    assert!(with(&|t| t.version = 0).is_err(), "a version starts at 1");
    assert!(with(&|t| t.nodes.retain(|n| n.node != ROOT)).is_err(), "a root");
    assert!(with(&|t| t.nodes.iter_mut().for_each(|n| if n.node == ROOT { n.parent = Some("judge".into()) })).is_err(), "a root with no parent");
    assert!(with(&|t| t.nodes.iter_mut().for_each(|n| if n.node == "judge" { n.parent = Some("nowhere".into()) })).is_err(), "a stored parent");
    assert!(with(&|t| t.nodes.iter_mut().for_each(|n| if n.node == "judge" || n.node == "build" { n.parent = Some(if n.node == "judge" { "build" } else { "judge" }.into()) })).is_err(), "a parent cycle");
    assert!(with(&|t| t.nodes.iter_mut().for_each(|n| if n.node == "judge" { n.merged_into = Some("judge".into()) })).is_err(), "a merge onto itself");
    assert!(with(&|t| t.nodes.iter_mut().for_each(|n| if n.node == "judge" { n.merged_into = Some("nowhere".into()) })).is_err(), "a merge into a stored type");
    assert!(with(&|t| t.nodes.push(t.nodes[0].clone())).is_err(), "each type once");
}

#[test]
fn an_authored_tree_is_the_next_version_when_it_is_whole() {
    use crate::forms::AuthoredType;
    let t = |node: &str, parent: Option<&str>| AuthoredType { node: node.into(), parent: parent.map(Into::into), name: node.into() };
    let tree = Tree::seeded();
    let authored = tree.authored(&[t(ROOT, None), t("write", Some(ROOT)), t("poems", Some("write"))]).unwrap();
    assert_eq!((authored.version, authored.nodes.len()), (2, 3));
    assert!(tree.authored(&[t("write", Some(ROOT))]).is_err(), "no root");
    assert!(tree.authored(&[t(ROOT, None), t("write", None)]).is_err(), "only the root has no parent");
    assert!(tree.authored(&[t(ROOT, None), t("write", Some("nowhere"))]).is_err(), "a parent is authored");
    assert!(tree.authored(&[t(ROOT, None), t("a", Some("b")), t("b", Some("a"))]).is_err(), "a loop never reaches the root");
    assert!(tree.authored(&[t(ROOT, None), t("", Some(ROOT))]).is_err(), "an empty id");
    assert!(tree.authored(&[t(ROOT, None), t("a", Some(ROOT)), t("a", Some(ROOT))]).is_err(), "twice");
}

proptest! {
    /// FIX 9053: depth does not lengthen a split child's id, and two winners are never one spelling.
    #[test]
    fn a_split_childs_id_has_one_length_and_keeps_winners_apart(parent in "[a-z0-9]{1,200}", a in ".{0,40}", b in ".{0,40}", generation in 0u64..1000) {
        let one = tree::split_child_id(&parent, Axis::TrustedCritic, &a, generation);
        prop_assert_eq!(one.len(), 66);
        prop_assert!(placement::label_of(&one).is_some(), "a child's id is a label of the question");
        if a != b {
            prop_assert_ne!(one, tree::split_child_id(&parent, Axis::TrustedCritic, &b, generation));
        }
    }

    /// The same evidence in any order gives the same clear winner; a tie gives none.
    #[test]
    fn the_clear_winner_does_not_hang_on_the_order(runs in proptest::collection::vec(0u64..10, 1..6), min in 1u64..5) {
        let mut evidence: Vec<Evidence> = runs.iter().enumerate().map(|(i, r)| ev("solve", Axis::WinningPattern, &format!("w{i}"), *r)).collect();
        let forward = Wins::of(&evidence).clear_winner("solve", Axis::WinningPattern, min).map(str::to_owned);
        evidence.reverse();
        let backward = Wins::of(&evidence).clear_winner("solve", Axis::WinningPattern, min).map(str::to_owned);
        prop_assert_eq!(&forward, &backward);
        let top = runs.iter().max().copied().unwrap_or(0);
        let leaders = runs.iter().filter(|r| **r == top).count();
        prop_assert_eq!(forward.is_some(), leaders == 1 && top >= min);
    }

    /// The options: the root first, each type after its parent, at most 64, each once.
    #[test]
    fn the_options_are_bounded_and_each_follows_its_parent(splits in proptest::collection::vec((0usize..7, 0u8..3), 0..40)) {
        let mut tree = Tree::seeded();
        for (seed, winner) in splits {
            let node = Seed::ALL[seed].word();
            let wins = Wins::of(&[ev(node, Axis::WinningModel, &format!("x{winner}"), 3), ev(node, Axis::WinningModel, &format!("y{winner}"), 3)]);
            let _ = tree.split(node, Axis::WinningModel, &wins, 3);
        }
        let options = placement::options(&tree);
        prop_assert!(options.len() <= placement::MAX_OPTIONS);
        prop_assert_eq!(options[0].as_str(), ROOT);
        for (i, option) in options.iter().enumerate().skip(1) {
            let parent = tree.node(option).and_then(|n| n.parent.clone()).unwrap();
            prop_assert!(options[..i].contains(&parent));
            prop_assert!(!options[..i].contains(option));
        }
    }
}
