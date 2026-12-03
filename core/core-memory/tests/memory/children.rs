//! Need TASK-DEL: the delete or erase of an entity whose kind names its parent in a field takes the caller's pick
//! for its children: CASCADE (the whole subtree goes in the same commit) or PROMOTE (each child's parent becomes
//! the deleted one's parent, or none). A leaf goes at once; a parent with children and no pick is refused with the
//! word that names the two picks.

use super::body_moves::{Vault, human, whole};
use super::erased_with::register;
use core_base::register::Register;
use core_memory::*;
use core_rows::store::{KindDecl, RowKey, Shape, View};

const TASK: core_base::register::Name = core_base::register::Name::new("tasks.task");
const PARENT: &str = "parent";
const NOTE: core_base::register::Name = core_base::register::Name::new("tasks.note");
const ALL: &dyn Fn(&RowKey) -> bool = &|_| true;

fn kinds() -> Register<KindDecl> {
    register(core_memory::kinds().into_iter().chain([KindDecl::new(TASK, TABLE_ENTITY, Shape::Entity { document: None })]).collect())
}

/// A task whose field `parent` names `parent`'s id.
fn task(v: &mut Vault, origin: &str, parent: Option<&RowKey>) -> RowKey {
    entity(v, TASK, origin, parent)
}
/// An entity of `kind` whose field `parent` names `parent`'s id.
fn entity(v: &mut Vault, kind_name: core_base::register::Name, origin: &str, parent: Option<&RowKey>) -> RowKey {
    let kind = KindDecl::new(kind_name.clone(), TABLE_ENTITY, Shape::Entity { document: None });
    let mut body = EntityBody::new(kind_name.clone(), format!("the entity {origin}"));
    if let Some(parent) = parent {
        body.fields.insert(PARENT.to_string(), hex_of(parent));
    }
    let eid = entity_id(&kind_name, origin.as_bytes());
    let batch = put_entity(&v.view(), &kind, &human(10), eid, whole(), &body, &[]).expect("a task");
    v.apply(&human(10), batch);
    entity_key(eid)
}
fn hex_of(key: &RowKey) -> String {
    core_base::fingerprint::Id::from_stored(&key.key).expect("an entity's key is its id").to_hex()
}
fn parent_of(v: &Vault, key: &RowKey) -> Option<String> {
    v.view().get(key).and_then(|row| row.body::<EntityBody>()).and_then(|body| body.fields.get(PARENT).cloned())
}
fn gone(v: &Vault, key: &RowKey) -> bool {
    v.view().get(key).is_none()
}

/// goal ← milestone ← (task 1 ← step, task 2)
fn tree(v: &mut Vault) -> [RowKey; 5] {
    let goal = task(v, "goal", None);
    let milestone = task(v, "milestone", Some(&goal));
    let (one, two) = (task(v, "task 1", Some(&milestone)), task(v, "task 2", Some(&milestone)));
    let step = task(v, "step", Some(&one));
    [goal, milestone, one, two, step]
}

#[test]
fn a_parent_with_children_and_no_pick_is_refused_with_the_word_that_names_both_picks_and_a_leaf_goes_at_once() {
    let mut v = Vault::new();
    let [_, milestone, one, two, step] = tree(&mut v);
    assert_eq!(children_of(&v.view(), &milestone, PARENT), [one.clone(), two.clone()].into_iter().collect::<std::collections::BTreeSet<_>>().into_iter().collect::<Vec<_>>());
    let refused = delete_with_children(&v.view(), ALL, &kinds(), &human(20), &milestone, DeleteCause::Asked, PARENT, None).unwrap_err();
    assert_eq!(refused.word, words::CHILDREN_NEED_A_PICK);
    assert!(refused.why.contains("cascade") && refused.why.contains("promote"), "{}", refused.why);
    assert_eq!(erase_with_children(&v.view(), ALL, &kinds(), &human(20), &milestone, PARENT, None).unwrap_err().word, words::CHILDREN_NEED_A_PICK);
    let (_, batch) = delete_with_children(&v.view(), ALL, &kinds(), &human(20), &step, DeleteCause::Asked, PARENT, None).expect("a leaf needs no pick");
    v.apply(&human(20), batch);
    assert!(gone(&v, &step) && !gone(&v, &one));
}

#[test]
fn a_cascade_takes_the_whole_subtree_in_one_commit_and_names_every_row_in_the_statement() {
    for erase in [false, true] {
        let mut v = Vault::new();
        let [goal, milestone, one, two, step] = tree(&mut v);
        let (statement, batch) = if erase {
            erase_with_children(&v.view(), ALL, &kinds(), &human(20), &milestone, PARENT, Some(ChildPick::Cascade)).unwrap()
        } else {
            delete_with_children(&v.view(), ALL, &kinds(), &human(20), &milestone, DeleteCause::Asked, PARENT, Some(ChildPick::Cascade)).unwrap()
        };
        for row in [&milestone, &one, &two, &step] {
            assert!(statement.keys().contains(row), "each child is in the statement, judged as its own (erase {erase})");
        }
        v.apply(&human(20), batch);
        assert!([&milestone, &one, &two, &step].iter().all(|row| gone(&v, row)), "the subtree is gone (erase {erase})");
        assert!(!gone(&v, &goal), "the parent above stays (erase {erase})");
    }
}

#[test]
fn a_promote_hands_each_child_to_the_deleted_ones_parent_or_to_none() {
    for erase in [false, true] {
        let mut v = Vault::new();
        let [goal, milestone, one, two, step] = tree(&mut v);
        let pick = Some(ChildPick::Promote);
        let (statement, batch) = if erase {
            erase_with_children(&v.view(), ALL, &kinds(), &human(20), &milestone, PARENT, pick).unwrap()
        } else {
            delete_with_children(&v.view(), ALL, &kinds(), &human(20), &milestone, DeleteCause::Asked, PARENT, pick).unwrap()
        };
        assert!(!statement.keys().contains(&one), "a promoted child is not taken");
        v.apply(&human(20), batch);
        assert!(gone(&v, &milestone));
        assert_eq!((parent_of(&v, &one), parent_of(&v, &two)), (Some(hex_of(&goal)), Some(hex_of(&goal))), "erase {erase}");
        assert_eq!(parent_of(&v, &step), Some(hex_of(&one)), "a grandchild keeps its parent");
        // The top of the tree has no parent: its children are left with none.
        let (_, batch) = delete_with_children(&v.view(), ALL, &kinds(), &human(30), &goal, DeleteCause::Asked, PARENT, pick).unwrap();
        v.apply(&human(30), batch);
        assert_eq!((parent_of(&v, &one), parent_of(&v, &two)), (None, None));
    }
}

#[test]
fn a_promote_hands_no_child_to_a_parent_the_reader_is_not_shown_that_is_deleted_or_of_another_kind() {
    let pick = Some(ChildPick::Promote);
    let refused = |v: &Vault, shown: &dyn Fn(&RowKey) -> bool, key: &RowKey| {
        let view = v.view();
        let words = [
            delete_with_children(&view, shown, &kinds(), &human(20), key, DeleteCause::Asked, PARENT, pick).unwrap_err().word,
            erase_with_children(&view, shown, &kinds(), &human(20), key, PARENT, pick).unwrap_err().word,
            delete_of_own_kind_with_children(SideRows(&view), shown, &|kind| *kind == TASK, &kinds(), &human(20), key, PARENT, pick).unwrap_err().word,
        ];
        assert_eq!(words, [words::NOT_SHOWN; 3]);
    };
    let mut v = Vault::new();
    let [goal, milestone, ..] = tree(&mut v);
    refused(&v, &|key: &RowKey| *key != goal, &milestone);
    // The grandparent is deleted with no pick (a kind read without its field): the milestone names a gone row.
    let (_, batch) = delete_with(&v.view(), &kinds(), &human(20), &goal, DeleteCause::Asked).unwrap();
    v.apply(&human(20), batch);
    refused(&v, ALL, &milestone);
    // A row of another kind stands under the id the field names.
    let note = entity(&mut v, NOTE, "a note", None);
    let under_note = task(&mut v, "under the note", Some(&note));
    task(&mut v, "its child", Some(&under_note));
    refused(&v, ALL, &under_note);
}

#[test]
fn a_cascade_leaves_a_child_of_another_kind_standing_and_out_of_the_statement() {
    let mut v = Vault::new();
    let [_, milestone, ..] = tree(&mut v);
    let note = entity(&mut v, NOTE, "a note under the milestone", Some(&milestone));
    let (statement, batch) = delete_with_children(&v.view(), ALL, &kinds(), &human(20), &milestone, DeleteCause::Asked, PARENT, Some(ChildPick::Cascade)).unwrap();
    assert!(!statement.keys().contains(&note), "a child of another kind is not taken");
    v.apply(&human(20), batch);
    assert!(gone(&v, &milestone) && !gone(&v, &note));
}

#[test]
fn a_kind_that_names_no_parent_deletes_as_before() {
    let mut v = Vault::new();
    let [_, milestone, ..] = tree(&mut v);
    let (today, _) = delete_with(&v.view(), &kinds(), &human(20), &milestone, DeleteCause::Asked).unwrap();
    assert_eq!(today.keys(), [milestone.clone()], "without the declared field nothing names children");
}

#[test]
fn a_bodys_own_kind_delete_takes_no_child_its_reader_is_not_shown_and_no_child_of_another_kind() {
    let mut v = Vault::new();
    let [_, milestone, one, two, step] = tree(&mut v);
    let view = v.view();
    let own = |kind: &core_base::register::Name| *kind == TASK;
    let hidden = |key: &RowKey| *key != step;
    for pick in [ChildPick::Cascade, ChildPick::Promote] {
        let shut = |key: &RowKey| *key != two;
        let refused = delete_of_own_kind_with_children(SideRows(&view), &shut, &own, &kinds(), &human(20), &milestone, PARENT, Some(pick)).unwrap_err();
        assert_eq!(refused.word, words::NOT_SHOWN, "a child the reader is not shown ({pick:?})");
    }
    let refused = delete_of_own_kind_with_children(SideRows(&view), &hidden, &own, &kinds(), &human(20), &milestone, PARENT, Some(ChildPick::Cascade)).unwrap_err();
    assert_eq!(refused.word, words::NOT_SHOWN, "a cascade does not take a grandchild the reader is not shown");
    let not_ours = |_: &core_base::register::Name| false;
    assert_eq!(delete_of_own_kind_with_children(SideRows(&view), &|_| true, &not_ours, &kinds(), &human(20), &milestone, PARENT, Some(ChildPick::Cascade)).unwrap_err().word, words::NOT_SHOWN);
    let batch = delete_of_own_kind_with_children(SideRows(&view), &hidden, &own, &kinds(), &human(20), &milestone, PARENT, Some(ChildPick::Promote)).expect("the children it writes again are shown");
    v.apply(&human(20), batch);
    assert!(gone(&v, &milestone) && !gone(&v, &one) && !gone(&v, &step));
}

#[test]
fn a_reader_shown_a_parent_whose_children_are_hidden_learns_that_it_has_children_and_no_number() {
    let mut v = Vault::new();
    let [_, milestone, one, ..] = tree(&mut v);
    let view = v.view();
    let own = |kind: &core_base::register::Name| *kind == TASK;
    let refusal = |key: &RowKey| {
        let only = |shown: &RowKey| shown == key;
        delete_of_own_kind_with_children(SideRows(&view), &only, &own, &kinds(), &human(20), key, PARENT, None).unwrap_err()
    };
    let (two_hidden, one_hidden) = (refusal(&milestone), refusal(&one));
    assert_eq!(two_hidden.word, words::CHILDREN_NEED_A_PICK, "a delete never orphans a hidden child: the parent still needs a pick");
    assert!(two_hidden.why.contains("cascade") && two_hidden.why.contains("promote") && two_hidden.why.contains("children"), "{}", two_hidden.why);
    assert!(!two_hidden.why.chars().any(|c| c.is_ascii_digit()), "no count of hidden children: {}", two_hidden.why);
    assert_eq!((two_hidden.word, two_hidden.why), (one_hidden.word, one_hidden.why), "two hidden children and one read alike");
}
