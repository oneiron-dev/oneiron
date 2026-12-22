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
