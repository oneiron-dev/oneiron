//! The sentences of the gate (the brief's section 6), one test each, named as the sentence, and the four every
//! pack owes. Sentence 7 (money leaving through the nested judgment) is NOT PASSED: needs G83 and G9.

use crate::{a_task, at, done_as, here, home, installed, project};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::RowKey;
use pack_task_types::forms::{
    Axis, Change, Evidence, PathArgs, PathSeen, PinArgs, PlaceArgs, Placed, PlacedBy, PlacedRef, Promotion, ProposeArgs, Proposed, Scope, TreeArgs, TreeSeen,
    TypeOf, TypeRef,
};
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

fn split_solve(min_runs_of_b: u64) -> ProposeArgs {
    let evidence = |winner: &str, runs| Evidence { node: "solve".into(), axis: Axis::WinningModel, winner: winner.into(), runs, rests_on: Vec::new() };
    ProposeArgs { based_on: 1, change: Change::Split { node: "solve".into(), axis: Axis::WinningModel, evidence: vec![evidence("alpha", 5), evidence("beta", min_runs_of_b)] } }
}

/// Every stored row of the pack's two tables.
/// Every stored row of the pack's two tables, read after a close; the vault is opened again.
fn pack_rows(vault: &mut Vault) -> Vec<(RowKey, core_pack_api::rows::store::Row)> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::TREE || key.table == kinds::PLACEMENT).collect();
    vault.reopen();
    rows
}

/// The tables whose stored rows hold `value`, read after a close; the vault is opened again.
fn holding(vault: &mut Vault, value: &[u8]) -> Vec<String> {
    let tables = vault.tables_holding(value);
    vault.reopen();
    tables
}

#[test]
fn after_the_install_tree_read_answers_version_1_with_the_seven_seeded_types() {
    let mut vault = installed();
    let seen = tree_here(&mut vault, home());
    assert_eq!(seen.tree.version, 1);
    assert_eq!(seen.tree.scope, Scope::Vault);
    let under_root: Vec<&str> = seen.tree.nodes.iter().filter(|n| n.parent.as_deref() == Some("root")).map(|n| n.node.as_str()).collect();
    assert_eq!(under_root.len(), 7, "{under_root:?}");
    for seed in ["generate", "refine", "solve", "research", "judge", "build", "negotiate"] {
        assert!(under_root.contains(&seed), "{seed}");
    }
    let path: PathSeen = done_as(here(&mut vault, None, &verbs::PATH, &PathArgs { node: "judge".into(), version: None }, home()), &verbs::PATH);
    assert_eq!(path.path.iter().map(|(_, r)| r.node.as_str()).collect::<Vec<_>>(), ["judge", "root"]);
    assert_eq!(path.thin_leaf_min_receipts, 8);
}

#[test]
fn place_writes_one_placement_that_names_a_type_and_the_trees_version_and_of_answers_both() {
    let mut vault = installed();
    let garden = project("garden");
    let task = a_task(&mut vault, "the login test fails now and then", garden);
    let placed = place_it(&mut vault, &task, "Fix the flaky login test", garden);
    assert_eq!((placed.type_ref.clone(), placed.by, placed.forked), (TypeRef { node: "solve".into(), version: 1 }, PlacedBy::Rule, false));
    assert_eq!(of(&mut vault, None, &task, garden).placed, Some(placed.clone()));
    let rows = pack_rows(&mut vault);
    assert_eq!(rows.iter().filter(|(k, _)| k.table == kinds::PLACEMENT).count(), 1, "one placement");
    // The words read to place it are kept nowhere: not in a row of the pack, not in the kept answer.
    assert_eq!(holding(&mut vault, b"flaky"), Vec::<String>::new());
}

#[test]
fn an_unsure_placement_places_at_the_root() {
    let mut vault = installed();
    let task = a_task(&mut vault, "something to do", home());
    let placed = place_it(&mut vault, &task, "a thing about the weather", home());
    assert_eq!((placed.type_ref.node.as_str(), placed.by), ("root", PlacedBy::Unsure));
    assert_eq!(of(&mut vault, None, &task, home()).placed, Some(placed));
}

#[test]
fn a_pin_stands_over_a_judgment_and_after_unpin_the_judgments_type_is_read_again() {
    let mut vault = installed();
    let task = a_task(&mut vault, "review the paper", home());
    let judged = place_it(&mut vault, &task, "review the paper", home());
    assert_eq!(judged.type_ref.node, "judge");
    let pinned: Placed = done_as(at(&mut vault, None, &verbs::PIN, &PinArgs { placed: task.clone(), node: "refine".into() }, home()), &verbs::PIN);
    assert_eq!(pinned.by, PlacedBy::Pin);
    assert_eq!(of(&mut vault, None, &task, home()).placed, Some(pinned));
    // A judgment made after the pin does not move it.
    place_it(&mut vault, &task, "review the paper", home());
    assert_eq!(of(&mut vault, None, &task, home()).placed.map(|p| p.type_ref.node), Some("refine".into()));
    let after: TypeOf = done_as(at(&mut vault, None, &verbs::UNPIN, &PlacedRef { placed: task.clone() }, home()), &verbs::UNPIN);
    assert_eq!(after.placed, Some(judged.clone()));
    assert_eq!(of(&mut vault, None, &task, home()).placed, Some(judged));
    // A pin names a live type of the tree in force, or it is refused.
    let unknown = refused(at(&mut vault, None, &verbs::PIN, &PinArgs { placed: task, node: "gardening".into() }, home()));
    assert_eq!(unknown.word, words::UNKNOWN_TYPE);
}

#[test]
fn after_a_new_version_old_placements_name_the_old_version_and_a_fork_names_the_version_it_left_and_a_close_reopen_and_tick_change_no_row() {
    let mut vault = installed();
    let garden = project("garden");
    let task = a_task(&mut vault, "fix the gate", garden);
    let before = place_it(&mut vault, &task, "fix the gate", garden);
    assert_eq!(before.type_ref.version, 1);
    vault.set(None, keys::SPLIT_MIN_RUNS_PER_WINNER, Value::Int(3));
    let split: Proposed = done_as(here(&mut vault, None, &verbs::PROPOSE, &split_solve(4), home()), &verbs::PROPOSE);
    assert_eq!(split.version, Some(2));
    assert_eq!(split.types.len(), 2);
    assert_eq!(tree_here(&mut vault, garden).tree.version, 2, "the vault's newest version is in force in a project with no fork");
    assert_eq!(of(&mut vault, None, &task, garden).placed, Some(before), "an old placement keeps its version");
    // The version before still reads.
    let v1: TreeSeen = done_as(here(&mut vault, None, &verbs::TREE_READ, &TreeArgs { version: Some(1) }, garden), &verbs::TREE_READ);
    assert_eq!(v1.tree.nodes.len(), 8);
    // A fork for the project names the version it left.
    let fork: Proposed = done_as(here(&mut vault, None, &verbs::PROPOSE, &ProposeArgs { based_on: 2, change: Change::Fork { seeded_at_birth: false } }, garden), &verbs::PROPOSE);
    assert_eq!(fork.version, Some(3));
    let in_garden = tree_here(&mut vault, garden).tree;
    assert_eq!(in_garden.scope, Scope::Project { forked_from_version: 2, seeded_at_birth: false });
    assert_eq!(tree_here(&mut vault, home()).tree.version, 2, "the vault's tree is not the fork");
    assert_eq!(tree_here(&mut vault, project("orchard")).tree.scope, Scope::Vault, "another project shares the vault's tree");
    let after_fork = place_it(&mut vault, &task, "fix the gate", garden);
    assert!(after_fork.forked && after_fork.type_ref.version == 3);
    // A close, a reopen and a tick change no row.
    let rows = pack_rows(&mut vault);
    vault.close();
    vault.reopen();
    vault.ticks(4);
    assert_eq!(pack_rows(&mut vault), rows);
    assert_eq!(of(&mut vault, None, &task, garden).placed, Some(after_fork));
}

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
    assert!(matches!(at(&mut vault, Some(member.key), &verbs::OF, &PlacedRef { placed: task.clone() }, garden), core_gate::CallAnswer::Refused { .. }));
    assert!(matches!(at(&mut vault, Some(stranger.key), &verbs::OF, &PlacedRef { placed: task.clone() }, garden), core_gate::CallAnswer::Refused { .. }));
    // At a place where the member holds the power, naming the other place's task: nothing.
    assert_eq!(of(&mut vault, Some(member.key), &task, orchard).placed, None);
    // The door is not shut for the member's own place: a task of the orchard reads.
    let theirs = a_task(&mut vault, "build the fence", orchard);
    let placed = place_it(&mut vault, &theirs, "build the fence", orchard);
    assert_eq!(of(&mut vault, Some(member.key), &theirs, orchard).placed, Some(placed));
    // Nor may the member place the other place's task from their own.
    let args = PlaceArgs { placed: task, label: Some("build".into()), spec_text: None, kind_hint: None };
    assert_eq!(refused(at(&mut vault, Some(member.key), &verbs::PLACE, &args, orchard)).word, words::NO_SUCH_ROW);
}

#[test]
fn erasing_a_task_removes_its_placement() {
    // Also the fourth thing every pack owes: an erase reaches everything with the pack's body switched off.
    let mut vault = installed();
    let garden = project("garden");
    let task = a_task(&mut vault, "draft the zymurgy notes", garden);
    place_it(&mut vault, &task, "draft the notes", garden);
    done(at(&mut vault, None, &verbs::PIN, &PinArgs { placed: task.clone(), node: "refine".into() }, garden), &verbs::PIN);
    // First: where the placed row's key sits before the erase.
    let placement_rows = |vault: &mut Vault| pack_rows(vault).into_iter().filter(|(k, _)| k.table == kinds::PLACEMENT && k.key.windows(task.key.len()).any(|w| w == task.key.as_slice())).count();
    assert_eq!(placement_rows(&mut vault), 2, "a judgment and a pin");
    assert!(!holding(&mut vault, b"zymurgy").is_empty(), "the words sit in the task before the erase");
    // The erase is the core's alone: with the pack's body switched off by the core's own verb, it reaches all.
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_task_types::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&task, garden);
    assert_eq!(placement_rows(&mut vault), 0, "every placement of the task went with it");
    assert_eq!(holding(&mut vault, b"zymurgy"), Vec::<String>::new());
    done(vault.owner_answer(core_pack::verbs::SWITCH_ON, &pack_task_types::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_ON);
    assert_eq!(of(&mut vault, None, &task, garden).placed, None);
}

#[test]
fn a_proposed_split_with_fewer_than_3_runs_for_one_winner_is_refused_and_names_the_key_and_with_the_key_at_1_the_same_proposal_lands() {
    let mut vault = installed();
    let short = refused(here(&mut vault, None, &verbs::PROPOSE, &split_solve(2), home()));
    assert_eq!(short.word, words::CHANGE_REFUSED);
    assert!(short.why.contains(keys::SPLIT_MIN_RUNS_PER_WINNER.as_str()), "{}", short.why);
    assert_eq!(tree_here(&mut vault, home()).tree.version, 1, "nothing was written");
    done(vault.set(None, keys::SPLIT_MIN_RUNS_PER_WINNER, Value::Int(1)), &core_gate::core_body::part_a::setting::SET);
    let landed: Proposed = done_as(here(&mut vault, None, &verbs::PROPOSE, &split_solve(2), home()), &verbs::PROPOSE);
    assert_eq!(landed.version, Some(2));
    assert_eq!(tree_here(&mut vault, home()).tree.version, 2);
}

#[test]
fn a_proposal_read_from_an_old_version_is_refused_and_restore_proposes_the_version_before() {
    let mut vault = installed();
    done_as::<Proposed>(here(&mut vault, None, &verbs::PROPOSE, &split_solve(4), home()), &verbs::PROPOSE);
    assert_eq!(refused(here(&mut vault, None, &verbs::PROPOSE, &split_solve(4), home())).word, words::VERSION_MOVED);
    let back: Proposed = done_as(here(&mut vault, None, &verbs::PROPOSE, &ProposeArgs { based_on: 2, change: Change::Restore { version: 1 } }, home()), &verbs::PROPOSE);
    assert_eq!(back.version, Some(3));
    assert_eq!(tree_here(&mut vault, home()).tree.nodes.len(), 8, "the shape of version 1, as version 3");
}

#[test]
fn a_forks_leaf_that_held_up_takes_the_upstream_name_and_one_that_did_not_stays_in_the_fork() {
    let mut vault = installed();
    let garden = project("garden");
    let fork: Proposed = done_as(here(&mut vault, None, &verbs::PROPOSE, &ProposeArgs { based_on: 1, change: Change::Fork { seeded_at_birth: false } }, garden), &verbs::PROPOSE);
    assert_eq!(fork.version, Some(2));
    let split: Proposed = done_as(here(&mut vault, None, &verbs::PROPOSE, &ProposeArgs { based_on: 2, ..split_solve(4) }, garden), &verbs::PROPOSE);
    let leaf = split.types[0].node.clone();
    assert_eq!(tree_here(&mut vault, home()).tree.version, 1, "a split of the fork leaves the vault's tree");
    let promote = |runs, wins| ProposeArgs { based_on: 1, change: Change::Promote { fork: garden, node: leaf.clone(), held_out_runs: runs, held_out_wins: wins, rests_on: Vec::new() } };
    let inside: ProposeArgs = ProposeArgs { based_on: 3, ..promote(8, 8) };
    assert_eq!(refused(here(&mut vault, None, &verbs::PROPOSE, &inside, garden)).word, words::CHANGE_REFUSED, "not into the fork itself");
    let thin: Proposed = done_as(here(&mut vault, None, &verbs::PROPOSE, &promote(7, 7), home()), &verbs::PROPOSE);
    assert_eq!((thin.version, thin.promotion), (None, Some(Promotion::HeldOutInsufficient)));
    let held: Proposed = done_as(here(&mut vault, None, &verbs::PROPOSE, &promote(8, 6), home()), &verbs::PROPOSE);
    assert_eq!(held.promotion, Some(Promotion::Promoted(TypeRef { node: leaf.clone(), version: 2 })));
    assert!(tree_here(&mut vault, home()).tree.node(&leaf).is_some(), "the vault's tree has the leaf");
}
