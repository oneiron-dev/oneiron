//! The declaration and the pure rules on their own. Each case of the old `#[cfg(test)]` blocks of
//! `task_type/mod.rs`, `placement.rs` and `split.rs` that a rule here keeps, and each numbered fix (FIX 2971, 9052,
//! 9053), is a case a property can produce.

use crate::declaration;
use crate::forms::{AuthoredType, Axis, PlacedBy, PlacementRow, Promotion, Scope, Seed, Tree, Version};
use crate::placement::{self, Request};
use crate::tree::{self, ROOT, Wins};
use crate::{keys, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis as PlaceAxis, Moment, Place};
use core_pack_api::rows::store::{Draft, Row, RowKey, Stamp, View};
use core_pack_api::{Access, Undo};
use proptest::prelude::*;
use std::collections::BTreeMap;

/// Counted evidence: `runs` runs under `node` won by `winner` on `axis`.
fn ev<'a>(node: &'a str, axis: Axis, winner: &'a str, runs: u64) -> (&'a str, Axis, &'a str, u64) {
    (node, axis, winner, runs)
}

/// Both of two siblings led by one winner on the pattern: the evidence two siblings merge on.
fn agreeing<'a>(a: &'a str, b: &'a str) -> Wins {
    Wins::of([ev(a, Axis::WinningPattern, "one-pattern", 3), ev(b, Axis::WinningPattern, "one-pattern", 3)])
}

/// Stored rows as a body's view gives them.
struct Rows(BTreeMap<RowKey, Row>);

impl View for Rows {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0.get(key).cloned()
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.0.iter().filter(|(key, _)| &key.table == table && key.key.starts_with(prefix)).map(|(key, row)| (key.key.clone(), row.clone())).collect()
    }
    fn seq(&self) -> u64 {
        0
    }
}

/// One version as a stored row: under the key of the tree kept at `keyed_for`, under the name `name`, sitting at
/// `at` (the three agree in a row the pack wrote; a row another machine sent is data and may say anything).
fn stored_row(keyed_for: &Place, at: Place, name: &Version, tree: &Tree) -> (RowKey, Row) {
    let stamp = stamp();
    let mut key = vec![if matches!(keyed_for.project, PlaceAxis::One(_)) { b'p' } else { b'v' }];
    key.extend(postcard::to_allocvec(keyed_for).unwrap());
    key.extend_from_slice(&(!name.number).to_be_bytes());
    key.extend_from_slice(&name.mark.to_stored());
    Draft::in_form(RowKey::new(kinds::TREE, key), kinds::TREE, at, tree).unwrap().stamped(&stamp)
}

fn stamp() -> Stamp {
    Stamp { who: Id::of(tree::TYPE_PURPOSE, &[b"who"]), when: Moment(1), basis: Id::of(tree::TYPE_PURPOSE, &[b"basis"]), machine: Id::of(tree::TYPE_PURPOSE, &[b"machine"]) }
}

fn split_solve(tree: &mut Tree, a: u64, b: u64, min: u64) -> Result<Vec<crate::forms::TypeRef>, tree::Refused> {
    tree.split("solve", Axis::WinningModel, &Wins::of([ev("solve", Axis::WinningModel, "model-a", a), ev("solve", Axis::WinningModel, "model-b", b)]), min)
}

#[test]
fn every_undo_names_a_declared_verb_and_every_word_and_key_declared_is_one_the_code_says_or_reads() {
    let d = declaration();
    for verb in &d.verbs {
        if let Access::Write { undo: Undo::ByVerb { verb: undo }, .. } = &verb.access {
            assert!(d.verbs.iter().any(|v| &v.name == undo), "{} names {} as its undo", verb.name, undo);
        }
    }
    assert_eq!(d.keys.len(), 3, "the three numbers of the old code that the code reads today, each a key");
    assert_eq!(d.words.receipt_words, [words::PLACED, words::PINNED, words::RESHAPED, words::FORKED]);
}

#[test]
fn the_seeded_tree_is_version_one_with_the_root_and_seven_types_under_it() {
    let tree = Tree::seeded();
    assert_eq!(tree.version.number, tree::SEEDED_VERSION);
    assert_eq!(tree.scope, Scope::Vault);
    assert_eq!(tree.check_whole(), Ok(()));
    assert_eq!(tree.children(ROOT).len(), 7);
    for seed in Seed::ALL {
        assert_eq!(tree.node(seed.word()).and_then(|n| n.parent.as_deref()), Some(ROOT));
    }
    assert_eq!(tree.path("judge").iter().map(|n| n.node.as_str()).collect::<Vec<_>>(), ["judge", ROOT]);
}

#[test]
fn a_split_whose_winner_has_2_runs_is_refused_with_the_key_at_3_and_names_the_key_and_lands_with_the_key_at_1() {
    // Sentence 8 on the rule, with the runs handed in as values (through the host it waits for the read verb of
    // the pack that owns the outcomes of runs). The key's default is the old constant.
    assert_eq!(crate::declaration::SPLIT_MIN_RUNS_PER_WINNER, 3);
    let mut tree = Tree::seeded();
    let refused = split_solve(&mut tree, 5, 2, 3).unwrap_err();
    assert_eq!(refused.key, Some(keys::SPLIT_MIN_RUNS_PER_WINNER.as_str()), "the refusal names the declared key, by the one name the body reads it under");
    assert_eq!(tree, Tree::seeded(), "a refused split changes nothing");
    // The same split one step along the key: at 2 the winner with 2 runs qualifies, so the key alone decided.
    assert!(split_solve(&mut tree.clone(), 5, 2, 2).is_ok());
    let made = split_solve(&mut tree, 5, 2, 1).expect("with the key at 1 the same split lands");
    assert_eq!(made.len(), 2);
    assert_eq!(tree.version.number, 2);
}

#[test]
fn a_worlds_tree_is_read_at_that_worlds_place_only_and_a_world_with_none_of_its_own_stands_on_the_seed() {
    let world = |name: &[u8]| Place::whole_world(Id::of(tree::TYPE_PURPOSE, &[name]));
    let (one, other) = (world(b"one world"), world(b"another world"));
    let mut second = Tree::seeded();
    split_solve(&mut second, 3, 3, 3).unwrap();
    let mut view = Rows(BTreeMap::from([stored_row(&one, one, &second.version, &second)]));
    let read = |view: &Rows, place: &Place, name: Option<Version>| crate::body::asked_tree(view, place, name);
    assert_eq!(read(&view, &one, None).unwrap(), second, "first: the version is in force in its own world");
    assert_eq!(read(&view, &other, None).unwrap(), Tree::seeded(), "another world's version moves nothing here");
    assert_eq!(read(&view, &other, Some(second.version)).unwrap_err().word, words::NO_SUCH_VERSION, "nor is it a version here under its name");
    // A row is data, not proof: a version under the other world's key that sits at the first world's place (only
    // another machine could send it) is no version of the other world's tree, read as newest or by its name.
    let forged = stored_row(&other, one, &second.version, &second);
    view.0.insert(forged.0, forged.1);
    assert_eq!(read(&view, &other, None).unwrap(), Tree::seeded());
    assert_eq!(read(&view, &other, Some(second.version)).unwrap_err().word, words::NO_SUCH_VERSION);
    // A place inside a world reads that world's tree.
    let inside = Place { facet: PlaceAxis::One(Id::of(tree::TYPE_PURPOSE, &[b"a facet"])), ..one };
    assert_eq!(read(&view, &inside, None).unwrap(), second);
}

#[test]
fn a_forks_versions_are_read_inside_its_project_only_in_their_own_counting_and_the_worlds_tree_moves_nothing_there() {
    // On rows as a body's view gives them: through the host a fork waits for a set-up that starts a project.
    let id = |name: &[u8]| Id::of(tree::TYPE_PURPOSE, &[name]);
    let home = Place::whole_world(id(b"a world"));
    let (project, other_project) = (Place { project: PlaceAxis::One(id(b"a project")), ..home }, Place { project: PlaceAxis::One(id(b"another project")), ..home });
    let inside = Place { facet: PlaceAxis::One(id(b"a facet")), ..project };
    let read = |view: &Rows, place: &Place, name: Option<Version>| crate::body::asked_tree(view, place, name);
    // The fork left the seed (for both values of the flag: the current shape, the next number, the version left).
    let fork = Tree::seeded().fork(false);
    assert_eq!(Tree::seeded().fork(true).scope, Scope::Project { forked_from_version: Tree::seeded().version, seeded_at_birth: true });
    assert_eq!((Tree::seeded().fork(true).version.number, Tree::seeded().fork(true).nodes), (fork.version.number, fork.nodes.clone()));
    let mut next = fork.clone();
    split_solve(&mut next, 3, 3, 3).unwrap();
    // The world's tree moved on its own to a number above the fork's.
    let t = |node: &str, parent: Option<&str>| AuthoredType { node: node.into(), parent: parent.map(Into::into), name: node.into() };
    let mut worlds = Tree::seeded();
    for one_more in ["write", "paint", "carve", "weave"] {
        let mut nodes: Vec<AuthoredType> = worlds.nodes.iter().map(|n| t(&n.node, n.parent.as_deref())).collect();
        nodes.push(t(one_more, Some(ROOT)));
        worlds = worlds.authored(&nodes).unwrap();
    }
    assert!(worlds.version.number > next.version.number);
    let mut view = Rows(BTreeMap::from([stored_row(&project, project, &fork.version, &fork), stored_row(&project, project, &next.version, &next), stored_row(&home, home, &worlds.version, &worlds)]));
    assert_eq!((read(&view, &project, None).unwrap(), read(&view, &inside, None).unwrap()), (next.clone(), next.clone()), "the fork's newest version is in force in its project");
    assert_eq!(read(&view, &inside, Some(fork.version)).unwrap(), fork, "its earlier version reads under its name there");
    assert_eq!(read(&view, &inside, Some(worlds.version)).unwrap_err().word, words::NO_SUCH_VERSION, "a version of the world's tree is none of the fork's");
    assert_eq!((read(&view, &home, None).unwrap(), read(&view, &other_project, None).unwrap()), (worlds.clone(), worlds.clone()), "outside the project the world's tree stands");
    assert_eq!(read(&view, &home, Some(next.version)).unwrap_err().word, words::NO_SUCH_VERSION);
    // A row is data, not proof: a fork's version under another project's key that sits at the first project's
    // place is no version of the other project's fork.
    let forged = stored_row(&other_project, project, &next.version, &next);
    view.0.insert(forged.0, forged.1);
    assert_eq!(read(&view, &other_project, None).unwrap(), worlds);
}

#[test]
fn the_children_of_one_split_in_two_worlds_trees_have_two_ids_and_the_root_and_the_seven_seeded_types_one_each() {
    let world = |name: &[u8]| Id::of(tree::TYPE_PURPOSE, &[name]);
    let (one, other) = (world(b"one world"), world(b"another world"));
    let (mut in_one, mut in_other) = (Tree::seeded(), Tree::seeded());
    let children = split_solve(&mut in_one, 3, 3, 3).unwrap();
    assert_eq!(split_solve(&mut in_other, 3, 3, 3).unwrap(), children, "the same split spells the same children");
    for child in &children {
        assert_ne!(tree::type_id(one, &child.node), tree::type_id(other, &child.node));
    }
    let seeded: Vec<&str> = in_one.nodes.iter().map(|n| n.node.as_str()).filter(|node| tree::is_seeded(node)).collect();
    assert_eq!(seeded.len(), 8, "the root and the seven");
    assert!(seeded.iter().all(|node| tree::type_id(one, node) == tree::type_id(other, node)));
}

#[test]
fn a_fork_that_does_not_read_answers_tasktype_of_with_the_refusal_of_that_read_and_not_as_no_fork() {
    // On rows: through the host a fork waits for a set-up that starts a project (SETUP-PROJECT).
    let id = |name: &[u8]| Id::of(tree::TYPE_PURPOSE, &[name]);
    let home = Place::whole_world(id(b"a world"));
    let project = Place { project: PlaceAxis::One(id(b"a project")), ..home };
    let placed = RowKey::new(Name::new("memory.record"), b"a task".to_vec());
    let judged = Tree::seeded().type_ref("solve");
    let key = [placed.table.as_str().as_bytes(), &[0u8], &placed.key, b"/judged/", &judged.version.number.to_be_bytes(), b"v", &id(b"an act").to_stored()].concat();
    let row = PlacementRow { placed: placed.clone(), type_ref: Some(judged), forked: false, by: PlacedBy::Rule };
    let mut view = Rows(BTreeMap::from([Draft::in_form(RowKey::new(kinds::PLACEMENT, key), kinds::PLACEMENT, project, &row).unwrap().stamped(&stamp())]));
    assert_eq!(crate::body::type_of(&view, &project, &placed).unwrap().map(|p| p.type_ref.node), Some("solve".to_owned()), "first: the judgment reads");
    // As many rows as a read passes over stand first under the project's fork's keys, and none is a version of it
    // (each sits outside the project, under a name its tree does not bear): the fork does not read.
    let fork = Tree::seeded().fork(false);
    for n in 0..crate::body::MAX_PASSED_OVER as u64 {
        let (key, row) = stored_row(&project, home, &Version { number: 1000 + n, mark: fork.version.mark }, &fork);
        view.0.insert(key, row);
    }
    assert_eq!(crate::body::asked_tree(&view, &project, None).unwrap_err().word, words::ROW_UNREADABLE);
    let read = crate::body::type_of(&view, &project, &placed);
    assert_eq!(read.map_err(|refusal| refusal.word), Err(words::ROW_UNREADABLE), "the read's own refusal, not the judgment read as if no fork held the place");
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
    // The two children are led by one winner on another decision: they merge back.
    let merged = tree.merge(&first[0].node, &first[1].node, &agreeing(&first[0].node, &first[1].node), 3).unwrap();
    assert_eq!(merged.node, "solve");
    assert!(tree.resolve(&first[0].node).is_some_and(|n| n.node == "solve"), "an old placement reads through the tombstone");
    let second = split_solve(&mut tree, 4, 4, 3).unwrap();
    assert!(second.iter().all(|c| first.iter().all(|f| f.node != c.node)), "a fresh id for each generation");
    assert_eq!(tree.version.number, 4);
}

#[test]
fn siblings_merge_only_when_they_agree() {
    let mut tree = Tree::seeded();
    let wins = Wins::of([ev("build", Axis::WinningModel, "m1", 5), ev("solve", Axis::WinningModel, "m2", 5)]);
    assert!(tree.merge("build", "solve", &wins, 3).is_err());
    assert!(tree.merge("build", "build", &Wins::default(), 3).is_err());
    assert!(tree.merge("build", "solve", &Wins::default(), 3).is_err(), "no evidence is no agreement: two seeds do not merge on nothing");
    let thin = Wins::of([ev("build", Axis::WinningModel, "m1", 2), ev("solve", Axis::WinningModel, "m1", 2)]);
    assert!(tree.merge("build", "solve", &thin, 3).is_err(), "a winner below the bound is no clear winner");
    let agree = Wins::of([ev("build", Axis::WinningModel, "m1", 5), ev("solve", Axis::WinningModel, "m1", 5)]);
    assert_eq!(tree.merge("build", "solve", &agree, 3).unwrap().node, ROOT);
}

#[test]
fn a_fork_names_the_version_it_left() {
    let mut worlds_tree = Tree::seeded();
    split_solve(&mut worlds_tree, 3, 3, 3).unwrap();
    let fork = worlds_tree.fork(false);
    assert_eq!(fork.scope, Scope::Project { forked_from_version: worlds_tree.version, seeded_at_birth: false });
    assert_eq!((worlds_tree.version.number, fork.version.number), (2, 3));
    assert_eq!(fork.nodes, worlds_tree.nodes);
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
    fork.merge(&first[0].node, &first[1].node, &agreeing(&first[0].node, &first[1].node), 3).unwrap();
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
    // Words inside words do not count.
    assert_eq!(read("prefixing and unbuilding", None), None);
}

#[test]
fn placement_descends_into_the_split_child_the_text_names() {
    let mut tree = Tree::seeded();
    let wins = Wins::of([ev("solve", Axis::WinningModel, "alpha", 3), ev("solve", Axis::WinningModel, "beta", 3)]);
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
fn fix_9566_a_tree_that_is_not_whole_is_refused() {
    let whole = Tree::seeded();
    let with = |change: &dyn Fn(&mut Tree)| {
        let mut t = whole.clone();
        change(&mut t);
        t.check_whole()
    };
    assert!(with(&|t| *t = Tree::sealed(0, t.scope, t.nodes.clone())).is_err(), "a version starts at 1");
    assert!(with(&|t| t.version.number = 2).is_err(), "a name that is not the mark of what the tree is");
    assert!(with(&|t| t.nodes.iter_mut().for_each(|n| if n.node == "judge" { n.name = "another structure".into() })).is_err(), "one name, one structure");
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
    let t = |node: &str, parent: Option<&str>| AuthoredType { node: node.into(), parent: parent.map(Into::into), name: node.into() };
    let tree = Tree::seeded();
    let authored = tree.authored(&[t(ROOT, None), t("write", Some(ROOT)), t("poems", Some("write"))]).unwrap();
    assert_eq!((authored.version.number, authored.nodes.len()), (2, 3));
    assert!(tree.authored(&[t("write", Some(ROOT))]).is_err(), "no root");
    assert!(tree.authored(&[t(ROOT, None), t("write", None)]).is_err(), "only the root has no parent");
    assert!(tree.authored(&[t(ROOT, None), t("write", Some("nowhere"))]).is_err(), "a parent is authored");
    assert!(tree.authored(&[t(ROOT, None), t("a", Some("b")), t("b", Some("a"))]).is_err(), "a loop never reaches the root");
    assert!(tree.authored(&[t(ROOT, None), t("", Some(ROOT))]).is_err(), "an empty id");
    assert!(tree.authored(&[t(ROOT, None), t("a", Some(ROOT)), t("a", Some(ROOT))]).is_err(), "twice");
    assert!(tree.authored(&[t(ROOT, None), t("Write Poems", Some(ROOT))]).is_err(), "an id is spelled as a name");
}

#[test]
fn the_whole_check_walks_the_longest_chain_with_visited_sets_and_finds_a_cycle_at_its_end() {
    // One chain of the most types a tree holds: each is walked once (a set, not a list searched at each step).
    let id = |n: usize| if n == 0 { ROOT.to_owned() } else { format!("t{n:04}") };
    let chain: Vec<AuthoredType> = (0..tree::MAX_NODES).map(|n| AuthoredType { node: id(n), parent: n.checked_sub(1).map(id), name: id(n) }).collect();
    let mut long = Tree::seeded().authored(&chain).expect("a chain of the most types is whole");
    assert_eq!(long.path(&id(tree::MAX_NODES - 1)).len(), tree::MAX_NODES);
    let last = id(tree::MAX_NODES - 1);
    long.nodes.iter_mut().find(|n| n.node == "t0001").unwrap().parent = Some(last);
    let long = Tree::sealed(long.version.number, long.scope, long.nodes);
    assert_eq!(long.check_whole(), Err("a type's parent chain comes back on itself"));
    assert!(long.path("t0002").len() < tree::MAX_NODES, "a walk of a chain that loops ends");
}

#[test]
fn fix_5216_two_versions_of_one_number_are_two_names_that_each_keep_their_structure_whatever_is_written_later() {
    // Two machines each proposed a version 2 from version 1, and then they met.
    let home = Place::whole_world(Id::of(tree::TYPE_PURPOSE, &[b"a world"]));
    let mut ours = Tree::seeded();
    split_solve(&mut ours, 3, 3, 3).unwrap();
    let mut theirs = Tree::seeded();
    theirs.split("build", Axis::WinningModel, &Wins::of([ev("build", Axis::WinningModel, "x", 3), ev("build", Axis::WinningModel, "y", 3)]), 3).unwrap();
    assert_eq!((ours.version.number, theirs.version.number), (2, 2));
    assert_ne!(ours.version, theirs.version, "one number, two structures: two names");
    let keyed = |name: &Version, tree: &Tree| stored_row(&home, home, name, tree);
    let stored = |tree: &Tree| keyed(&tree.version, tree);
    let mut view = Rows(BTreeMap::from([stored(&ours), stored(&theirs)]));
    let read = |view: &Rows, name: Option<Version>| crate::body::asked_tree(view, &home, name);
    // Which of the two is in force is fixed by what they are: the one whose mark sorts first.
    let first = if ours.version.mark < theirs.version.mark { ours.clone() } else { theirs.clone() };
    assert_eq!(read(&view, None).unwrap(), first);
    // A row is data, not proof: a structure stored under another version's name is no version, and is passed over.
    let forged = keyed(&Version { number: 9, mark: ours.version.mark }, &theirs);
    view.0.insert(forged.0, forged.1);
    assert_eq!(read(&view, None).unwrap(), first);
    // A version made from the one in force comes into force, and every name still reads the structure it was
    // shown with: nothing is numbered at a read.
    let mut next = first.clone();
    next.split("judge", Axis::WinningModel, &Wins::of([ev("judge", Axis::WinningModel, "x", 3), ev("judge", Axis::WinningModel, "y", 3)]), 3).unwrap();
    let row = stored(&next);
    view.0.insert(row.0, row.1);
    assert_eq!(read(&view, None).unwrap(), next);
    assert_eq!((read(&view, Some(ours.version)).unwrap(), read(&view, Some(theirs.version)).unwrap()), (ours.clone(), theirs.clone()));
    assert_eq!(read(&view, Some(Tree::seeded().version)).unwrap(), Tree::seeded(), "the seed is version 1");
    let no_such = Version { number: 2, mark: next.version.mark };
    assert_eq!(read(&view, Some(no_such)).unwrap_err().word, words::NO_SUCH_VERSION, "a number alone names no version");
}

proptest! {
    /// FIX 9053: depth does not lengthen a split child's id, and two winners are never one spelling.
    #[test]
    fn a_split_childs_id_has_one_length_and_keeps_winners_apart(parent in "[a-z0-9]{1,200}", a in ".{0,40}", b in ".{0,40}", generation in 0u64..1000) {
        let one = tree::split_child_id(&parent, Axis::TrustedCritic, &a, generation);
        prop_assert_eq!(one.len(), 66);
        prop_assert!(Name::parse(&one).is_ok(), "a child's id is spelled as a name, as an authored type's is");
        if a != b {
            prop_assert_ne!(one, tree::split_child_id(&parent, Axis::TrustedCritic, &b, generation));
        }
    }

    /// The same evidence in any order gives the same clear winner; a tie gives none.
    #[test]
    fn the_clear_winner_does_not_hang_on_the_order(runs in proptest::collection::vec(0u64..10, 1..6), min in 1u64..5) {
        let winners: Vec<String> = (0..runs.len()).map(|i| format!("w{i}")).collect();
        let mut evidence: Vec<_> = runs.iter().zip(&winners).map(|(r, winner)| ev("solve", Axis::WinningPattern, winner, *r)).collect();
        let forward = Wins::of(evidence.clone()).clear_winner("solve", Axis::WinningPattern, min).map(str::to_owned);
        evidence.reverse();
        let backward = Wins::of(evidence).clear_winner("solve", Axis::WinningPattern, min).map(str::to_owned);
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
            let (x, y) = (format!("x{winner}"), format!("y{winner}"));
            let wins = Wins::of([ev(node, Axis::WinningModel, &x, 3), ev(node, Axis::WinningModel, &y, 3)]);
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

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(&[crate::declaration()], "0.1.0 3787dd6a6be44926eb35925b2106b88ff0f4584d266570dd0bc2d6d29f55f6f1");
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
