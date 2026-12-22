//! The sentences of the gate (the brief's section 6), one test each, named as the sentence, and the four every
//! pack owes. Sentence 7 (money leaving through the nested judgment) is NOT PASSED: needs G83 and G9. A fork is a
//! project's, and the Gate refuses every call at a place whose project no birth made (`project.unknown_project`);
//! the set-up starts no project (SETUP-PROJECT), so no fork is made here: its rules are proved on values and on
//! rows (`src/tests.rs`). A split, a merge and a promotion rest on the outcomes of runs, which wait for the read
//! verb of the pack that owns them (READ-RUNS): sentence 8 is proved on the rule with values handed in
//! (`src/tests.rs`), not here. So a new version is made here by an authored tree or a restore.

use crate::{a_task, at, done_as, here, home, installed, other_world, project};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use pack_task_types::forms::{
    AuthoredType, Axis, Change, Evidence, PathArgs, PathSeen, PinArgs, PlaceArgs, Placed, PlacedRef, ProposeArgs, Proposed, Seed, Tree,
    TreeArgs, TreeSeen, TypeOf,
};
use core_pack_api::base::fingerprint::Id;
use pack_task_types::{keys, kinds, verbs, words};
use proofs_host::{Vault, done, refused};

fn place_it(vault: &mut Vault, task: &RowKey, label: &str, place: core_pack_api::rows::scope::Place) -> Placed {
    let args = PlaceArgs { placed: task.clone(), label: Some(label.into()), spec_text: None, kind_hint: None };
    done_as(at(vault, None, &verbs::PLACE, &args, place), &verbs::PLACE)
}

fn of(vault: &mut Vault, who: Option<core_secret::KeyHandle>, task: &RowKey, place: core_pack_api::rows::scope::Place) -> TypeOf {
    done_as(at(vault, who, &verbs::OF, &PlacedRef { placed: task.clone() }, place), &verbs::OF)
}

fn tree_here(vault: &mut Vault, place: core_pack_api::rows::scope::Place) -> TreeSeen {
    done_as(here(vault, None, &verbs::TREE_READ, &TreeArgs::default(), place), &verbs::TREE_READ)
}

/// `count` notes of the caller's own: records put with Memory's own verb at `place`, told apart by `tag`. They are
/// rows a caller may name as evidence, and they are no run's outcome.
fn notes(vault: &mut Vault, tag: &str, count: usize, place: core_pack_api::rows::scope::Place) -> Vec<RowKey> {
    (0..count).map(|n| a_task(vault, &format!("{tag} note {n}"), place)).collect()
}

/// A person's authored tree read from `tree`: its types and one more under the root.
fn authored(tree: &Tree, one_more: &str) -> ProposeArgs {
    let mut nodes: Vec<AuthoredType> = tree.nodes.iter().map(|n| AuthoredType { node: n.node.clone(), parent: n.parent.clone(), name: n.name.clone() }).collect();
    nodes.push(AuthoredType { node: one_more.into(), parent: Some("root".into()), name: one_more.into() });
    ProposeArgs { based_on: tree.version, change: Change::Author { nodes } }
}

fn propose(vault: &mut Vault, args: &ProposeArgs, place: core_pack_api::rows::scope::Place) -> Proposed {
    done_as(here(vault, None, &verbs::PROPOSE, args, place), &verbs::PROPOSE)
}

/// Every stored row of the pack's two tables, read after a close; the vault is opened again.
fn pack_rows(vault: &mut Vault) -> Vec<(RowKey, core_pack_api::rows::store::Row)> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::TREE || key.table == kinds::PLACEMENT).collect();
    vault.reopen();
    rows
}

#[test]
fn after_a_new_version_old_placements_name_the_old_version_and_a_close_reopen_and_tick_change_no_row() {
    // Sentence 4 but its fork half: the set-up starts no project, so "a project's fork" is NOT PASSED here.
    let mut vault = installed();
    let garden = project("garden");
    let task = a_task(&mut vault, "fix the gate", garden);
    let before = place_it(&mut vault, &task, "fix the gate", garden);
    let seed = tree_here(&mut vault, home()).tree;
    assert_eq!(before.type_ref.version, seed.version);
    let (output, receipt) = done(here(&mut vault, None, &verbs::PROPOSE, &authored(&seed, "write"), home()), &verbs::PROPOSE);
    let second = proofs_host::decode::<Proposed>(&output).version.expect("a version was written");
    assert_eq!(second.number, 2);
    assert_eq!(receipt.word, Some(words::RESHAPED), "the receipt of a new version ends in its word");
    assert_eq!(tree_here(&mut vault, garden).tree.version, second, "the world's newest version is in force in a place with no fork");
    assert_eq!(of(&mut vault, None, &task, garden).placed, Some(before), "an old placement keeps its version");
    // The version before still reads under its name.
    let v1: TreeSeen = done_as(here(&mut vault, None, &verbs::TREE_READ, &TreeArgs { version: Some(seed.version) }, garden), &verbs::TREE_READ);
    assert_eq!(v1.tree, seed);
    // A close, a reopen and a tick change no row.
    let rows = pack_rows(&mut vault);
    vault.close();
    vault.reopen();
    vault.ticks(4);
    assert_eq!(pack_rows(&mut vault), rows);
}

#[test]
fn two_versions_of_one_number_made_on_two_machines_read_in_one_order_on_both_and_a_third_proposal_comes_into_force_on_both() {
    // Old FIX 5216, through two paired machines: no name ever stands for two structures, and nothing is numbered
    // at a read, so a version made after a clash comes into force.
    let mut first = installed();
    let mut second = first.pair_a_second_machine();
    let machine = second.this_machine();
    first.give(machine, None, &[verbs::PROPOSE, verbs::TREE_READ], core_grant::Reach::Vault);
    first.never_ask_for_reversible_work();
    first.give_a_full_copy(&mut second);
    let seed = tree_here(&mut first, home()).tree;
    assert_eq!(tree_here(&mut second, home()).tree, seed);
    // Each machine proposes its own version 2 from version 1 before they meet.
    let ours = propose(&mut first, &authored(&seed, "write"), home()).version.expect("written on the first machine");
    let theirs = propose(&mut second, &authored(&seed, "paint"), home()).version.expect("written on the second machine");
    assert_eq!((ours.number, theirs.number), (2, 2));
    assert_ne!(ours, theirs, "one number, two structures: two names");
    first.exchange_with(&mut second);
    // Both machines read the same version in force, and each name reads its own structure on both.
    let in_force = tree_here(&mut first, home()).tree;
    assert_eq!(tree_here(&mut second, home()).tree, in_force, "both machines read the same order");
    assert!([ours, theirs].contains(&in_force.version));
    let lost = if in_force.version == ours { theirs } else { ours };
    for vault in [&mut first, &mut second] {
        for (name, its_type) in [(ours, "write"), (theirs, "paint")] {
            let seen: TreeSeen = done_as(here(vault, None, &verbs::TREE_READ, &TreeArgs { version: Some(name) }, home()), &verbs::TREE_READ);
            assert!(seen.tree.version == name && seen.tree.node(its_type).is_some(), "a name keeps its structure");
        }
        // A proposal read from the version that is not in force is refused on both: read the tree again.
        let stale = ProposeArgs { based_on: lost, ..authored(&in_force, "dance") };
        assert_eq!(refused(here(vault, None, &verbs::PROPOSE, &stale, home())).word, words::VERSION_MOVED);
    }
    // A third proposal, made after the exchange from the version in force, comes into force on both machines.
    let third = propose(&mut second, &authored(&in_force, "sing"), home()).version.expect("written after the clash");
    first.exchange_with(&mut second);
    for vault in [&mut first, &mut second] {
        let now = tree_here(vault, home()).tree;
        assert_eq!((now.version, now.version.number), (third, 3), "the third version is in force");
        assert!(now.node("sing").is_some());
    }
    // And a fourth, on the other machine, after it: the versions go on.
    let now = tree_here(&mut first, home()).tree;
    let fourth = propose(&mut first, &authored(&now, "carve"), home()).version.expect("written on the first machine");
    first.exchange_with(&mut second);
    assert_eq!((tree_here(&mut second, home()).tree.version, fourth.number), (fourth, 4));
    // Every name a read has shown still reads the structure it was shown with.
    let old: TreeSeen = done_as(here(&mut second, None, &verbs::TREE_READ, &TreeArgs { version: Some(lost) }, home()), &verbs::TREE_READ);
    assert_eq!(old.tree.version, lost);
    // One version proposed on both machines apart is one version: the same name, one row on each after they meet.
    let now = tree_here(&mut first, home()).tree;
    let (here_too, there_too) = (propose(&mut first, &authored(&now, "weave"), home()).version, propose(&mut second, &authored(&now, "weave"), home()).version);
    assert_eq!(here_too, there_too);
    first.exchange_with(&mut second);
    assert_eq!((Some(tree_here(&mut first, home()).tree.version), Some(tree_here(&mut second, home()).tree.version)), (here_too, there_too));
    let tree_rows = |vault: &mut Vault| pack_rows(vault).into_iter().filter(|(key, _)| key.table == kinds::TREE).map(|(key, _)| key).collect::<Vec<_>>();
    assert_eq!(tree_rows(&mut first), tree_rows(&mut second));
    assert_eq!(tree_rows(&mut first).len(), 5, "two of number 2, then 3, 4 and 5");
}

/// The Gate's word for a caller whose Grants do not name the verb's power at the call's place.
const NO_POWER: &str = "grant.missing_power";

#[test]
fn a_reader_with_no_grant_at_the_tasks_place_gets_no_placement_of_that_task() {
    let mut vault = installed();
    let (garden, orchard) = (project("garden"), project("orchard"));
    let member = vault.let_in("a member of the orchard", Some(orchard));
    let stranger = vault.let_in("a person with no grant", None);
    let task = a_task(&mut vault, "build the shed", garden);
    let shed = place_it(&mut vault, &task, "build the shed", garden);
    assert_eq!(of(&mut vault, None, &task, garden).placed, Some(shed), "first: the placement is there for a reader who may see it");
    // At the task's place, without the power: refused.
    assert_eq!(refused(at(&mut vault, Some(member.key), &verbs::OF, &PlacedRef { placed: task.clone() }, garden)).word.as_str(), NO_POWER);
    assert_eq!(refused(at(&mut vault, Some(stranger.key), &verbs::OF, &PlacedRef { placed: task.clone() }, garden)).word.as_str(), NO_POWER);
    // At a place where the member holds the power, naming the other place's task: nothing.
    assert_eq!(of(&mut vault, Some(member.key), &task, orchard).placed, None);
    // The door is not shut for the member's own place: a task of the orchard reads.
    let theirs = a_task(&mut vault, "build the fence", orchard);
    let placed = place_it(&mut vault, &theirs, "build the fence", orchard);
    assert_eq!(of(&mut vault, Some(member.key), &theirs, orchard).placed, Some(placed));
    // Nor may the member place the other place's task from their own.
    let args = PlaceArgs { placed: task, label: Some("build".into()), spec_text: None, kind_hint: None };
    assert_eq!(refused(at(&mut vault, Some(member.key), &verbs::PLACE, &args, orchard)).word, words::NO_SUCH_ROW);
    // A reader who holds the power AT the task's place and is not shown the task (the Owner's sealed row) gets no
    // placement of it: a placement is read by the readers of the row it is about.
    let sealed = crate::a_task_at_level(&mut vault, "build the vault door", orchard, core_pack_api::rows::scope::level::SEALED);
    let placed = place_it(&mut vault, &sealed, "build the vault door", orchard);
    assert_eq!(of(&mut vault, None, &sealed, orchard).placed, Some(placed), "first: the Owner reads it");
    assert_eq!(of(&mut vault, Some(member.key), &sealed, orchard).placed, None);
}

#[test]
fn a_proposal_that_rests_on_rows_that_are_no_runs_outcome_is_refused_at_every_value_of_the_key() {
    // NOT sentence 8: that one is proved on the rule with values handed in (`src/tests.rs`) and waits, through the
    // host, for the read verb of the pack that owns the outcomes of runs. This proves what holds until then: a
    // caller's own rows are no runs, whatever the key is at. (A split with no evidence at all is refused and names
    // the key at every value of the key: that names the key and does not prove it is read.)
    let mut vault = installed();
    let seed = tree_here(&mut vault, home()).tree;
    let split = |evidence: Vec<Evidence>| ProposeArgs { based_on: seed.version, change: Change::Split { node: "solve".into(), axis: Axis::WinningModel, evidence } };
    let ev = |node: &str, winner: &str, rests_on: Vec<RowKey>| Evidence { node: node.into(), axis: Axis::WinningModel, winner: winner.into(), rests_on };
    let short = refused(here(&mut vault, None, &verbs::PROPOSE, &split(Vec::new()), home()));
    assert_eq!(short.word, words::CHANGE_REFUSED);
    assert!(short.why.contains(keys::SPLIT_MIN_RUNS_PER_WINNER.as_str()), "{}", short.why);
    // Three notes of the caller's own for each winner are no runs: the split is refused with the declared word, and
    // also with the key at 1 (the key lowers the bound; it does not make a note a run).
    let (alpha, beta) = (notes(&mut vault, "alpha", 3, home()), notes(&mut vault, "beta", 3, home()));
    let on_notes = split(vec![ev("solve", "alpha", alpha.clone()), ev("solve", "beta", beta.clone())]);
    assert_eq!(refused(here(&mut vault, None, &verbs::PROPOSE, &on_notes, home())).word, words::NOT_A_RUN);
    done(vault.set(None, keys::SPLIT_MIN_RUNS_PER_WINNER, Value::Int(1)), &core_gate::core_body::part_a::setting::SET);
    assert_eq!(refused(here(&mut vault, None, &verbs::PROPOSE, &on_notes, home())).word, words::NOT_A_RUN);
    // The same for a merge and a promotion's evidence.
    let merge = ProposeArgs { based_on: seed.version, change: Change::Merge { a: "build".into(), b: "solve".into(), evidence: vec![ev("build", "alpha", alpha.clone()), ev("solve", "alpha", beta.clone())] } };
    assert_eq!(refused(here(&mut vault, None, &verbs::PROPOSE, &merge, home())).word, words::NOT_A_RUN);
    // No row, a row that is not there and a row named twice prove nothing either.
    let empty = refused(here(&mut vault, None, &verbs::PROPOSE, &split(vec![ev("solve", "alpha", alpha.clone()), ev("solve", "beta", Vec::new())]), home()));
    assert_eq!(empty.word, words::NOT_A_RUN, "the first row named is judged first: {}", empty.why);
    let nothing = refused(here(&mut vault, None, &verbs::PROPOSE, &split(vec![ev("solve", "beta", Vec::new())]), home()));
    assert!(nothing.word == words::CHANGE_REFUSED && nothing.why.contains("an empty list proves nothing"), "{}", nothing.why);
    let missing = RowKey::new(alpha[0].table.clone(), b"no such run".to_vec());
    let not_there = refused(here(&mut vault, None, &verbs::PROPOSE, &split(vec![ev("solve", "beta", vec![missing])]), home()));
    assert_eq!(not_there.word, words::CHANGE_REFUSED);
    assert_eq!((tree_here(&mut vault, home()).tree, pack_rows(&mut vault).len()), (seed, 0), "nothing was written");
}

#[test]
fn a_type_a_world_authored_has_an_id_of_that_world_and_the_root_and_each_seeded_type_have_one_id_in_every_world() {
    let mut vault = installed();
    let seed = Tree::seeded();
    // The same child of the same split of `solve`, spelled as a split spells it, in each world's tree. A split itself
    // waits for the outcomes of runs (READ-RUNS), so a person authors it; the id reads the node and the tree's world.
    let child = pack_task_types::tree::split_child_id("solve", Axis::WinningModel, "a model", 0);
    let mut nodes: Vec<AuthoredType> = seed.nodes.iter().map(|n| AuthoredType { node: n.node.clone(), parent: n.parent.clone(), name: n.name.clone() }).collect();
    nodes.push(AuthoredType { node: child.clone(), parent: Some("solve".into()), name: "solve where winning_model is a model".into() });
    let with_child = ProposeArgs { based_on: seed.version, change: Change::Author { nodes } };
    let mut seen = Vec::new();
    for (n, world) in [home(), other_world()].into_iter().enumerate() {
        propose(&mut vault, &with_child, world);
        let (pinned, judged) = (a_task(&mut vault, &format!("the pinned task {n}"), world), a_task(&mut vault, &format!("research the market {n}"), world));
        done(at(&mut vault, None, &verbs::PIN, &PinArgs { placed: pinned.clone(), node: child.clone() }, world), &verbs::PIN);
        place_it(&mut vault, &judged, "research the market", world);
        let (pinned, judged) = (of(&mut vault, None, &pinned, world).placed.expect("pinned"), of(&mut vault, None, &judged, world).placed.expect("placed"));
        let mut path_ids = |node: &str| -> Vec<Id> {
            let seen: PathSeen = done_as(here(&mut vault, None, &verbs::PATH, &PathArgs { node: node.into(), version: None }, world), &verbs::PATH);
            seen.path.into_iter().map(|(id, _)| id).collect()
        };
        let child_path = path_ids(&child);
        let seeded: Vec<Vec<Id>> = Seed::ALL.iter().map(|s| path_ids(s.word())).collect();
        // `tasktype.of` answers the id of the type in the tree the placement was made in: the id `tasktype.path`
        // gives for it in that world.
        assert_eq!(pinned.type_id, child_path[0]);
        seen.push((pinned, judged, child_path, seeded));
    }
    let [(pin_one, judged_one, path_one, seeded_one), (pin_other, judged_other, path_other, seeded_other)] = <[_; 2]>::try_from(seen).expect("two worlds");
    assert_eq!(pin_one.type_ref.node, pin_other.type_ref.node, "one node id in both trees");
    assert_ne!(pin_one.type_id, pin_other.type_id, "the same child of the same split in two worlds' trees: two types, two ids");
    assert_eq!(path_one[1..], path_other[1..], "its parent and the root: one id each in every world");
    assert_eq!(seeded_one, seeded_other, "the seven seeded types and the root: one id each in every world");
    assert_eq!((&judged_one.type_ref.node, judged_one.type_id), (&judged_other.type_ref.node, judged_other.type_id), "a seeded type placed by the rule");
}
