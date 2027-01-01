use super::*;
use crate::bytes::{BytesBound, BytesHere};
use crate::receive::{receive, receive_with_all_bytes};
use crate::unit::CarriedUse;
use crate::versions_beside::{TABLE_VERSION_BESIDE, TABLE_VERSIONS_SEEN};
use core_rows::store::BlobHash;

#[test]
fn a_delete_of_an_erased_entity_or_its_claim_cannot_reintroduce_metadata_or_request_blobs() {
    let v = Vault::of(&["a", "b"]);
    let mut live = copy_with_both_stand("a");
    let eid = EntityId::of(&[b"erased"]);
    let entity = entity_key(eid);
    let claim = core_rows::memory::claim_key(eid, ClaimId::of(&[b"claim"]));
    let w = world("w1");
    let erase = erased(&entity, w, written("a", 50));
    live.seed([(erase.key, erase.mark)]);
    let view = live.view();
    for (key, kind, at) in [(entity, BS_ENTITY, 10), (claim, BS_CLAIM, 12)] {
        let stamp = written("b", at);
        let ghost = if kind == BS_ENTITY {
            version(&key, stamp, "ghost")
        } else {
            Row::new(BS_CLAIM, w, stamp, b"claim".to_vec())
        };
        let deleted = written("b", at + 10);
        let mark = Mark::Deleted {
            at: deleted.when,
            by_retention: false,
            parts: vec![],
            kind: Some(kind.clone()),
        };
        let (mk, row) =
            Draft::of(mark_key_of(&key), MEM_KIND_DELETE_MARK, w, &mark).stamped(&deleted);
        let vector = deletion_history(deleted, &[stamp]);
        let slot = side(&key, stamp);
        let mut with = vec![version_beside_row(&key, &ghost)];
        if kind == BS_ENTITY {
            with.extend([
                lineage(&slot, stamp, &Lineage::default()),
                held_by(&slot, stamp, "b"),
            ]);
        }
        with.push(seen_draft(&key, w, &vector).stamped(&deleted));
        let mark = MarkUnit::with_beside(mk, row, with);
        let h = live.handed(&v, mid("b"));
        let taken = if kind == BS_ENTITY {
            let bytes = CarriedUse {
                hash: BlobHash::of(b"erased-ghost-blob"),
                len: 17,
            };
            let unit = Unit::DeleteMark(mark.using_beside(vec![(slot, vec![bytes])]));
            let encoded = crate::encode(&unit);
            assert_eq!(encoded[0], crate::unit::UNIT_FORMAT_VERSIONS_BESIDE);
            assert_eq!(crate::decode(&encoded).unwrap(), unit);
            let received = receive_with_all_bytes(
                &view,
                &unit,
                &h,
                &BytesHere {
                    used: &[],
                    gathered: &[],
                },
                &BTreeMap::new(),
                BytesBound {
                    max_bytes: 1_000_000,
                    setting: &Name::new("test.bound"),
                },
            )
            .unwrap();
            assert!(received.lacking.is_empty());
            received.taken
        } else {
            receive(&view, &Unit::DeleteMark(mark), &h).unwrap()
        };
        assert_eq!(taken.outcome, Outcome::Unchanged);
        assert!(taken.is_empty());
        live.handle
            .apply(taken.into_change(&live.stamp(60)))
            .unwrap();
    }
    let after = live.view();
    assert!(after.scan(&TABLE_VERSION_BESIDE, b"").is_empty());
    assert!(after.scan(&TABLE_VERSIONS_SEEN, b"").is_empty());
}

#[test]
fn a_sibling_and_its_sources_can_only_name_their_writer_as_holder() {
    let v = Vault::of(&["a", "b"]);
    let mut live = copy_with_both_stand("a");
    let w = world("w1");
    let key = entity_key(EntityId::of(&[b"held"]));
    let source = RowKey::by_id(TABLE_RECORD, id("source"));
    let by = |n| stamp_of("b", "writer", n, "act");
    let src = stamp_of("b", "source-writer", 5, "source");
    let old = version(&key, by(10), "old");
    let sibling = side(&key, old.stamp);
    let outer = version_beside_row(&key, &old);
    let lin = lineage(&sibling, old.stamp, &derived_from(&source));
    let delete = |mut with: Vec<(RowKey, Row)>| {
        let mark = deletion(&key, by(20));
        let seen = deletion_history(by(20), &[old.stamp]);
        with.push(seen_draft(&key, w, &seen).stamped(&by(20)));
        Unit::DeleteMark(MarkUnit::with_beside(mark.key, mark.mark, with))
    };
    let forged = |key: &RowKey, stamp: Stamp| {
        let people = vec![Holder::Person(stamp.who), Holder::Person(id("attacker"))];
        (holders_key(key), holders_row(w, stamp, people))
    };
    let own = delete(vec![outer.clone(), forged(&sibling, by(10))]);
    let invalid = vec![outer.clone(), lin.clone(), forged(&source, src)];
    let incoming = carried(&key, &version(&key, by(30), "new"), invalid.clone());
    for unit in [own, delete(invalid), incoming] {
        let err = live.take(&v, mid("b"), &unit).unwrap_err();
        assert_eq!(err.word, words::HOLDERS_NOT_AS_MEMORY_MADE);
    }
    let holder = held_by(&source, src, "source-writer");
    let valid = delete(vec![
        outer,
        lin,
        held_by(&sibling, by(10), "writer"),
        holder.clone(),
    ]);
    assert_eq!(live.take(&v, mid("b"), &valid).unwrap().0, Outcome::Applied);
    assert_eq!(live.view().get(&holder.0), Some(holder.1));
    assert_holder(&live.view(), &sibling, "writer");

    let key = entity_key(EntityId::of(&[b"same-write"]));
    let row = version(&key, by(40), "original");
    live.take(
        &v,
        mid("b"),
        &carried(&key, &row, vec![held_by(&key, by(40), "writer")]),
    )
    .unwrap();
    let altered = (holders_key(&key), holders_row(w, by(45), vec![]));
    let err = live
        .take(&v, mid("b"), &carried(&key, &row, vec![altered]))
        .unwrap_err();
    assert_eq!(err.word, words::HOLDERS_NOT_AS_MEMORY_MADE);
    assert_holder(&live.view(), &key, "writer");
}

#[test]
fn a_newer_local_clock_suppresses_an_old_sibling_even_when_it_sorts_first() {
    let mut live = copy_with_both_stand("b");
    let key = RowKey::new(BS_TASK, b"task".to_vec());
    assert!(seen_key(&key) < key);
    let b30 = version(&key, written("b", 30), "local");
    let c10 = version(&key, written("c", 10), "old");
    let a20 = version(&key, written("a", 20), "home");
    live.seed([
        (key.clone(), b30.clone()),
        clock(&key, written("b", 50), &[b30.stamp, c10.stamp]),
    ]);
    let with = vec![
        version_beside_row(&key, &c10),
        clock(&key, a20.stamp, &[a20.stamp, c10.stamp]),
    ];
    let pending = BTreeSet::from([key.clone(), seen_key(&key)]);
    let after = replace(
        &mut live,
        &Carriage::whole_vault(),
        &[carried(&key, &a20, with)],
        &pending,
    );
    assert_eq!(after.get(&key).as_ref(), Some(&b30));
    assert_beside(&after, &key, &[&a20]);
    assert_absent(&after, &side(&key, c10.stamp));
    assert_eq!(
        read_seen(&after, &key),
        Some(history(&[a20.stamp, b30.stamp, c10.stamp]))
    );
}

#[test]
fn peer_history_never_exposes_an_unadmitted_stamp_or_place() {
    let mut v = Vault::of(&["a", "b"]);
    let mut live = copy_with_both_stand("a");
    let (shared, secret) = (facet("shared"), facet("secret"));
    v.carries.insert(mid("b"), Carriage::at(&[shared]));
    let key = RowKey::new(BS_NOTE, b"shared".to_vec());
    let erased = RowKey::new(BS_NOTE, b"deleted".to_vec());
    let private = stamp_of("a", "secret-user", 30, "private");
    let a10 = stamp_of("a", "shared-user", 10, "shared1");
    let b15 = stamp_of("b", "shared-user", 15, "shared2");
    let d40 = stamp_of("a", "deleter", 40, "delete");
    let hidden = version_at(&key, secret, private, "secret");
    let first = version_at(&key, shared, a10, "shared-1");
    let second = version_at(&key, shared, b15, "shared-2");
    let delete = deletion(&erased, d40);
    live.seed([
        (key.clone(), hidden),
        version_beside_row(&key, &first),
        version_beside_row(&key, &second),
        seen_draft(&key, secret, &history(&[private, b15])).stamped(&private),
        (delete.key.clone(), delete.mark),
        version_beside_row(&erased, &first),
        seen_draft(&erased, secret, &deletion_history(d40, &[])).stamped(&private),
    ]);
    let sent = units_for_peer(&live.view(), &v.machines, &v.full(mid("b")), None);
    let Unit::Row(promoted) = crate::tests::unit_of(&sent, &key) else {
        unreachable!()
    };
    assert_eq!(promoted.row, second);
    let mark = sent
        .iter()
        .find_map(|unit| match unit {
            Unit::DeleteMark(mark) if mark.key == delete.key => Some(mark),
            _ => None,
        })
        .expect("the admitted delete also travels");
    for (target, with, place, stamp, expected) in [
        (&key, &promoted.with, shared, b15, history(&[a10, b15])),
        (
            &erased,
            &mark.with,
            world("w1"),
            d40,
            deletion_history(d40, &[]),
        ),
    ] {
        let (_, row) = with.iter().find(|(k, _)| *k == seen_key(target)).unwrap();
        assert_eq!(row.place, place);
        assert_eq!(row.stamp, stamp);
        assert_eq!(row.read_in_form::<VersionsSeen>().unwrap(), expected);
    }
}

#[test]
fn same_write_seals_follow_promotion_demotion_and_delete() {
    let v = Vault::of(&["a", "b"]);
    let key = RowKey::new(BS_NOTE, b"version".to_vec());
    let old = version(&key, written("a", 10), "old");
    let new = version(&key, written("b", 20), "independent");
    let slot = side(&key, old.stamp);
    let unsealed = derived_from(&RowKey::by_id(TABLE_RECORD, id("secret")));
    let sealed = Lineage {
        sealed: Some(SealCause::SourceRedacted),
        ..unsealed.clone()
    };
    let readers = Some(Readers::named([id("only-alice")]));
    let mut live = copy_with_both_stand("a");
    live.seed([
        (key.clone(), old.clone()),
        (
            lineage_key(&key),
            lineage_row(world("w1"), old.stamp, &sealed, readers.clone()),
        ),
    ]);
    let independent = carried(
        &key,
        &new,
        vec![lineage(&key, new.stamp, &Lineage::default())],
    );
    live.take(&v, mid("b"), &independent).unwrap();
    let view = live.view();
    assert_eq!(view.get(&key).as_ref(), Some(&new));
    let clean = view.get(&lineage_key(&key)).unwrap();
    assert_eq!(clean.read::<Lineage>(), Some(Lineage::default()));
    assert_eq!(clean.readers, None);
    let moved = view.get(&lineage_key(&slot)).unwrap();
    assert_eq!(moved.read::<Lineage>().as_ref(), Some(&sealed));
    assert_eq!(moved.readers, readers);

    let beside = version_beside_row(&key, &old);
    let seal = lineage(&slot, written("a", 15), &sealed);
    let demote = carried(
        &key,
        &new,
        vec![
            beside.clone(),
            seal.clone(),
            clock(&key, new.stamp, &[old.stamp, new.stamp]),
        ],
    );
    let Unit::Row(write) = &demote else {
        unreachable!()
    };
    let bytes = CarriedUse {
        hash: BlobHash::of(b"payload"),
        len: 7,
    };
    let unit = Unit::Row(
        write
            .clone()
            .using_beside(vec![(slot.clone(), vec![bytes])]),
    );
    let encoded = crate::encode(&unit);
    assert_eq!(encoded[0], crate::unit::UNIT_FORMAT_VERSIONS_BESIDE);
    assert_eq!(crate::decode(&encoded).unwrap(), unit);

    let a35 = written("a", 35);
    let mark = deletion(&key, a35);
    let seen = seen_draft(&key, world("w1"), &deletion_history(a35, &[old.stamp])).stamped(&a35);
    let delete = Unit::DeleteMark(MarkUnit::with_beside(
        mark.key,
        mark.mark,
        vec![beside.clone(), seal, seen],
    ));
    for unit in [demote, delete] {
        let mut live = copy_with_both_stand("b");
        live.seed([
            (key.clone(), old.clone()),
            lineage(&key, old.stamp, &unsealed),
        ]);
        live.take(&v, mid("a"), &unit).unwrap();
        let after = live.view();
        assert_beside(&after, &key, &[&old]);
        assert_eq!(lineage_of(&after, &slot).as_ref(), Some(&sealed));
    }

    let mut live = copy_with_both_stand("b");
    let temp = version(&key, written("b", 25), "temporary");
    let seen = [old.stamp, temp.stamp];
    live.seed([
        (key.clone(), temp.clone()),
        clock(&key, temp.stamp, &seen),
        beside,
        lineage(&slot, old.stamp, &unsealed),
    ]);
    let settled = carried(
        &key,
        &old,
        vec![
            lineage(&key, written("a", 15), &sealed),
            clock(&key, written("a", 30), &seen),
        ],
    );
    live.take(&v, mid("a"), &settled).unwrap();
    let after = live.view();
    assert_eq!(after.get(&key), Some(old));
    assert_absent(&after, &slot);
    assert_eq!(lineage_of(&after, &key), Some(sealed));
}
