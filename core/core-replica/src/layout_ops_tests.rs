//! Need G48: the layout operations of a document, made apart on two machines, meet through `receive` as ordinary
//! rows, and both machines read one layout by Memory's ONE fold: cells set apart both stand, and a child moved on
//! one machine and taken out on the other is not brought back.

use crate::behind::units_for_peer;
use crate::tests::*;
use crate::unit::Unit;
use core_memory::layout_ops::{edit_layout, layout_op_of_key, read_layout};
use core_memory::{DocumentChange, edit_document, put_entity};
use core_rows::document::{DocumentId, Version};
use core_rows::layout::{CellValue, ChildPlace, ContainerId, DocumentLayout, LayoutChange};
use core_rows::memory::{EntityBody, EntityId, Source};
use core_rows::store::KindDecl;

fn send(from: &Copy, to: &mut Copy, v: &Vault) {
    let units = units_for_peer(&from.view(), &v.machines, &v.full(to.me), None);
    to.take_all(v, from.me, &units);
}

fn deck() -> KindDecl {
    page_kind().laid_out_as(DocumentLayout::MovableList)
}

#[test]
fn layout_operations_made_apart_meet_through_receive_and_fold_alike() {
    let v = Vault::of(&["a", "b"]);
    let (mut a, mut b) = (Copy::new("a", true, true), Copy::new("b", true, true));
    let e = EntityId::of(&[b"deck one"]);
    a.write(10, put_entity(&a.view(), &deck(), &a.cx(10), e, world("w1"), &EntityBody::new(PAGE, "a deck"), &[]).expect("the entity"));
    let first = DocumentChange { offset: 0, remove: 0, insert: "deck".into(), source: Source::UserStated, written_from: vec![] };
    a.write(11, edit_document(&a.view(), &deck(), &a.cx(11), e, first).expect("the first text"));
    let doc = DocumentId::head(e);
    let root = ContainerId::root(e);
    let put = |at| LayoutChange::Insert { at: ChildPlace { parent: root, after: at } };
    let (v1, b1) = edit_layout(&a.view(), &deck(), &a.cx(12), doc, &Version::default(), vec![put(None)], Source::UserStated, &[]).expect("slide one");
    a.write(12, b1);
    let (v2, b2) = edit_layout(&a.view(), &deck(), &a.cx(13), doc, &v1, vec![put(Some(v1.heads[0]))], Source::UserStated, &[]).expect("slide two");
    a.write(13, b2);
    send(&a, &mut b, &v);
    let [one, two] = [v1.heads[0], v2.heads[0]].map(ContainerId::made_by);
    assert_eq!(read_layout(&b.view(), &deck(), doc, None, None).expect("B reads").containers[&root].children, vec![one, two]);

    // Apart: A moves slide one after slide two and titles it; B takes slide one out and titles slide two.
    let moved = vec![LayoutChange::Move { child: one, at: ChildPlace { parent: root, after: Some(v2.heads[0]) } }, LayoutChange::Set { map: one, name: "title".into(), value: Some(CellValue::Value("kept?".into())) }];
    a.write(20, edit_layout(&a.view(), &deck(), &a.cx(20), doc, &v2, moved, Source::UserStated, &[]).expect("A's move").1);
    let removed = vec![LayoutChange::Remove { child: one }, LayoutChange::Set { map: two, name: "title".into(), value: Some(CellValue::Value("the end".into())) }];
    b.write(21, edit_layout(&b.view(), &deck(), &b.cx(21), doc, &v2, removed, Source::UserStated, &[]).expect("B's remove").1);

    let units = units_for_peer(&a.view(), &v.machines, &v.full(b.me), None);
    assert!(units.iter().any(|u| matches!(u, Unit::Row(r) if layout_op_of_key(&r.key).is_some())), "a layout operation travels as a row");
    send(&a, &mut b, &v);
    send(&b, &mut a, &v);
    let (here, there) = (read_layout(&a.view(), &deck(), doc, None, None).expect("A reads"), read_layout(&b.view(), &deck(), doc, None, None).expect("B reads"));
    assert_eq!(here, there, "the same rows, the same fold");
    assert_eq!(here.containers[&root].children, vec![two], "the child taken out is not brought back by the move");
    assert!(!here.containers.contains_key(&one), "nor its title");
    assert_eq!(here.containers[&two].cells.get("title"), Some(&CellValue::Value("the end".into())));
}
