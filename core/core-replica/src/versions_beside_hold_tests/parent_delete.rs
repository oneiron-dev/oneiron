use super::*;
use core_rows::memory::claim_key;
const PLAIN: Name = Name::new("notes.entity_plain");
const DEPENDENT: Name = Name::new("notes.erased_with");

fn family(plain_parts: &[Name]) -> Copy {
    let mut plain = KindDecl::new(PLAIN, TABLE_ENTITY, Shape::Entity { document: None });
    plain.erased_with.extend_from_slice(plain_parts);
    let mut notes = both_stand_notes();
    let entity = notes.iter_mut().find(|d| d.name == BS_ENTITY).unwrap();
    entity.erased_with.push(DEPENDENT);
    notes.push(plain);
    notes.push(KindDecl::new(DEPENDENT, DEPENDENT, Shape::Table).both_stand());
    Copy::with_kinds("b", both_stand_kinds(notes))
}

fn parent(key: &RowKey, stamp: Stamp) -> (RowKey, Row) {
    Draft::of(
        key.clone(),
        PLAIN,
        world("w1"),
        &EntityBody::new(PLAIN, "parent"),
    )
    .stamped(&stamp)
}

fn delete(key: &RowKey, kind: Name, stamp: Stamp, parts: Vec<RowKey>) -> Unit {
    let mark = Mark::Deleted {
        at: stamp.when,
        by_retention: !parts.is_empty(),
        parts,
        kind: Some(kind),
    };
    let (key, row) =
        Draft::of(mark_key_of(key), MEM_KIND_DELETE_MARK, world("w1"), &mark).stamped(&stamp);
    Unit::DeleteMark(MarkUnit::new(key, row))
}

fn restricted(key: &RowKey, stamp: Stamp, lin: &Lineage) -> (RowKey, Row) {
    let readers = Some(Readers::named([id("alice")]));
    (
        lineage_key(key),
        lineage_row(world("w1"), stamp, lin, readers),
    )
}

fn secret() -> Lineage {
    let source = RowKey::by_id(TABLE_RECORD, id("private"));
    Lineage {
        sealed: Some(SealCause::SourceRedacted),
        ..derived_from(&source)
    }
}

fn local(at: u64) -> Stamp {
    stamp_of("b", "alice", at, "unsent")
}

#[test]
fn unsent_children_follow_only_the_parent_delete_that_stands() {
    let mut live = family(&[DEPENDENT]);
    let w = world("w1");
    let a20 = stamp_of("a", "bob", 20, "delete");
    let mut expected = vec![];
    let mut fresh = vec![];
    let sent_id = EntityId::of(&[b"sent"]);
    let sent = entity_key(sent_id);
    live.seed([parent(&sent, written("a", 10))]);
    fresh.push(delete(&sent, PLAIN, a20, vec![]));

    for (eid, at, lifted) in [
        (sent_id, 29, false),
        (EntityId::of(&[b"unsent"]), 33, false),
        (EntityId::of(&[b"lifted"]), 36, true),
    ] {
        let key = entity_key(eid);
        if eid != sent_id {
            let row = version(&key, local(at), "unsent");
            expected.push((key.clone(), row, secret(), lifted));
            if lifted {
                live.seed([clock(&key, local(at), &[a20, local(at)])]);
            }
            let mark = deletion(&key, a20);
            let seen = seen_draft(&key, w, &deletion_history(a20, &[])).stamped(&a20);
            fresh.push(Unit::DeleteMark(MarkUnit::with_beside(
                mark.key,
                mark.mark,
                vec![seen],
            )));
        }
        let claim = claim_key(eid, ClaimId::of(&[b"child"]));
        let child = Row::new(BS_CLAIM, w, local(at + 1), b"claim".to_vec());
        expected.push((claim, child, secret(), lifted));
        let dependent = RowKey::new(DEPENDENT, key.key.clone());
        let row = version(&dependent, local(at + 2), "dependent");
        let mut lin = secret();
        lin.written_from.insert(key.clone());
        lin.sources.insert(key, SourceMark::Unknown);
        expected.push((dependent, row, lin, lifted));
    }

    // This child also has an older sibling and a concurrent remote write.
    let rich = claim_key(sent_id, ClaimId::of(&[b"rich"]));
    let b32 = local(32);
    expected.push((
        rich.clone(),
        Row::new(BS_CLAIM, w, b32, b"main".to_vec()),
        secret(),
        false,
    ));
    let c10 = stamp_of("c", "carol", 10, "beside");
    let d28 = stamp_of("d", "dave", 28, "fresh");
    let a25 = written("a", 25);
    let old = Row::new(BS_CLAIM, w, c10, b"beside".to_vec());
    let arrived = Row::new(BS_CLAIM, w, d28, b"fresh".to_vec());
    let slot = side(&rich, c10);
    live.seed([
        clock(&rich, b32, &[a25, b32, c10]),
        version_beside_row(&rich, &old),
        lineage(&slot, c10, &Lineage::default()),
        held_by(&slot, c10, "carol"),
    ]);
    fresh.push(carried(
        &rich,
        &arrived,
        vec![
            lineage(&rich, d28, &Lineage::default()),
            held_by(&rich, d28, "dave"),
        ],
    ));
    let mut unsent = BTreeSet::new();
    for (key, row, lin, _) in &expected {
        live.seed([
            (key.clone(), row.clone()),
            restricted(key, row.stamp, lin),
            held_by(key, row.stamp, "alice"),
        ]);
        unsent.insert(key.clone());
    }
    let view = replace(&mut live, &Carriage::whole_vault(), &fresh, &unsent);
    assert!(view.scan(&crate::TABLE_CONFLICT, b"").is_empty());
    assert!(view.get(&sent).is_none());
    assert_memory_delete(&view, &sent);
    for (key, row, lin, lifted) in expected {
        let slot = if lifted {
            assert_eq!(view.get(&key).as_ref(), Some(&row));
            assert!(view.get(&mark_key_of(&key)).is_none());
            assert_beside(&view, &key, &[]);
            key
        } else {
            assert_absent(&view, &key);
            assert_memory_delete(&view, &key);
            let history = if key == rich {
                assert_beside(&view, &key, &[&row, &old, &arrived]);
                assert_holder(&view, &side(&key, c10), "carol");
                assert_holder(&view, &side(&key, d28), "dave");
                deletion_history(a20, &[a25, b32, c10, d28])
            } else {
                assert_beside(&view, &key, &[&row]);
                deletion_history(a20, &[row.stamp])
            };
            assert_eq!(read_seen(&view, &key), Some(history));
            side(&key, row.stamp)
        };
        let companion = view.get(&lineage_key(&slot)).unwrap();
        assert_eq!(companion.read::<Lineage>(), Some(lin));
        assert_eq!(companion.readers, Some(Readers::named([id("alice")])));
        assert_holder(&view, &slot, "alice");
    }
}

#[test]
fn a_stale_child_mark_sorted_before_the_parent_cannot_override_the_cascade() {
    let mut live = family(&[DEPENDENT, BS_ENTITY]);
    let eid = EntityId::of(&[b"plain"]);
    let plain = entity_key(eid);
    let claim = claim_key(eid, ClaimId::of(&[b"first"]));
    let dependent = RowKey::new(DEPENDENT, b"dependent".to_vec());
    let independent = RowKey::new(BS_TASK, b"independent".to_vec());
    assert!(mark_key_of(&claim) < mark_key_of(&plain));
    let mut pair = [EntityId::of(&[b"left"]), EntityId::of(&[b"right"])];
    pair.sort_by_key(|id| mark_key_of(&entity_key(*id)));
    let [child_id, parent_id] = pair;
    let child = entity_key(child_id);
    let root = entity_key(parent_id);
    let grandchild = claim_key(child_id, ClaimId::of(&[b"grandchild"]));
    assert!(mark_key_of(&child) < mark_key_of(&root));

    let w = world("w1");
    let x10 = written("x", 10);
    let a20 = written("a", 20);
    let claim_row = Row::new(BS_CLAIM, w, local(30), b"child".to_vec());
    let task = version(&independent, local(31), "survivor");
    let dependent_row = version(&dependent, local(32), "dependent");
    let child_row = version(&child, local(33), "child");
    let grandchild_row = Row::new(BS_CLAIM, w, local(34), b"grandchild".to_vec());
    live.seed([
        parent(&plain, written("a", 5)),
        parent(&root, written("a", 5)),
        (independent.clone(), task.clone()),
        lineage(&independent, task.stamp, &derived_from(&claim)),
        (grandchild.clone(), grandchild_row.clone()),
        restricted(&claim, claim_row.stamp, &secret()),
        held_by(&claim, claim_row.stamp, "alice"),
        lineage(&dependent, dependent_row.stamp, &derived_from(&plain)),
        lineage(&child, child_row.stamp, &derived_from(&root)),
    ]);
    let mut unsent = BTreeSet::from([grandchild.clone(), independent.clone()]);
    for (key, row) in [
        (&claim, &claim_row),
        (&dependent, &dependent_row),
        (&child, &child_row),
    ] {
        live.seed([
            (key.clone(), row.clone()),
            clock(key, row.stamp, &[x10, row.stamp]),
        ]);
        unsent.insert(key.clone());
    }
    let incoming = [
        delete(&plain, PLAIN, a20, vec![]),
        delete(&claim, BS_CLAIM, x10, vec![independent.clone()]),
        delete(&dependent, DEPENDENT, x10, vec![]),
        Unit::DeleteMark(deletion(&dependent, x10)),
        delete(&root, PLAIN, a20, vec![]),
        delete(&child, BS_ENTITY, x10, vec![]),
    ];
    let view = replace(&mut live, &Carriage::whole_vault(), &incoming, &unsent);
    for (key, row) in [
        (&claim, &claim_row),
        (&dependent, &dependent_row),
        (&child, &child_row),
        (&grandchild, &grandchild_row),
    ] {
        assert!(view.get(key).is_none());
        let mark = view.get(&mark_key_of(key)).unwrap();
        assert_ne!(mark.stamp, x10);
        assert!(matches!(
            mark.read::<Mark>(),
            Some(Mark::Deleted {
                at: Moment(20),
                by_retention: false,
                ..
            })
        ));
        assert_eq!(
            read_seen(&view, key).unwrap().deletes,
            BTreeSet::from([VersionId::of_stamp(&a20)])
        );
        assert_beside(&view, key, &[row]);
    }
    let moved = side(&claim, claim_row.stamp);
    assert_eq!(
        view.get(&lineage_key(&moved)).unwrap().read::<Lineage>(),
        Some(secret())
    );
    assert_holder(&view, &moved, "alice");
    assert_eq!(view.get(&independent), Some(task));
    assert!(view.get(&mark_key_of(&independent)).is_none());
    assert_beside(&view, &independent, &[]);
    assert_eq!(lineage_of(&view, &independent).unwrap().sealed, None);
    assert!(
        view.get(&mark_key_in(TABLE_DELETE_MARK, &dependent))
            .is_none()
    );
}
