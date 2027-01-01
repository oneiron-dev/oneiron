// A retention delete seals rows derived from its source. A replacement can move or
// supersede those rows in the same commit that applies the seal.
use super::*;

fn with_source(src: &RowKey) -> (Copy, Unit) {
    let mut live = copy_with_both_stand("b");
    live.seed([(src.clone(), version(src, written("a", 2), "source"))]);
    let delete = memory_delete(src, world("w1"), written("a", 22), true);
    (live, Unit::DeleteMark(delete))
}

fn sealed(src: &RowKey) -> Lineage {
    Lineage {
        sealed: Some(SealCause::SourceDropped),
        ..derived_from(src)
    }
}

#[track_caller]
fn assert_sealed(view: &dyn View, key: &RowKey) {
    assert_eq!(
        lineage_of(view, key).and_then(|lin| lin.sealed),
        Some(SealCause::SourceDropped)
    );
}

#[test]
fn retained_version_keeps_its_seal_only_while_it_stands() {
    #[derive(Clone, Copy, PartialEq)]
    enum Peer {
        WithSeal,
        WithoutSeal,
        SourceOnly,
        ReplacedWithDelete,
        OldDelete,
        ReplacedMain,
    }
    use Peer::*;
    let src = entity_key(EntityId::of(&[b"source"]));
    let key = RowKey::new(BS_TASK, b"derived".to_vec());
    let a15 = version(&key, written("a", 15), "target");
    let c10 = version(&key, written("c", 10), "derived");
    let e25 = version(&key, written("e", 25), "settled");
    let d20 = written("d", 20);
    let sibling = side(&key, c10.stamp);
    let copies = [
        version_beside_row(&key, &c10),
        held_by(&sibling, c10.stamp, "carol"),
    ];
    let seen = clock(&key, a15.stamp, &[a15.stamp, c10.stamp]);
    for peer in [
        WithSeal,
        WithoutSeal,
        SourceOnly,
        ReplacedWithDelete,
        OldDelete,
        ReplacedMain,
    ] {
        let (mut live, retention) = with_source(&src);
        if peer == OldDelete {
            let mut deleted = history(&[d20, c10.stamp]);
            deleted.deletes.insert(VersionId::of_stamp(&d20));
            let mark = deletion(&key, d20);
            live.seed([
                (mark.key, mark.mark),
                seen_draft(&key, world("w1"), &deleted).stamped(&d20),
            ]);
        } else {
            live.seed([(key.clone(), a15.clone()), seen.clone()]);
        }
        if peer == ReplacedMain {
            live.seed([lineage(&key, a15.stamp, &derived_from(&src))]);
        } else {
            live.seed(copies.clone());
            live.seed([lineage(&sibling, c10.stamp, &derived_from(&src))]);
        }
        let mut fresh = vec![retention];
        match peer {
            WithSeal | WithoutSeal => {
                let mut with = copies.to_vec();
                with.push(seen.clone());
                if peer == WithSeal {
                    with.push(lineage(&sibling, written("a", 22), &sealed(&src)));
                }
                fresh.push(carried(&key, &a15, with));
            }
            SourceOnly => {}
            ReplacedWithDelete => {
                let x8 = version(&key, written("x", 8), "stale");
                fresh.push(carried(
                    &key,
                    &e25,
                    vec![
                        version_beside_row(&key, &x8),
                        clock(&key, e25.stamp, &[x8.stamp, e25.stamp]),
                    ],
                ));
                fresh.push(Unit::DeleteMark(deletion(&key, d20)));
            }
            OldDelete | ReplacedMain => fresh.push(carried(&key, &e25, vec![])),
        }

        let after = replace(
            &mut live,
            &Carriage::whole_vault(),
            &fresh,
            &BTreeSet::new(),
        );
        assert!(after.get(&src).is_none());
        match peer {
            WithSeal | WithoutSeal | SourceOnly => {
                assert_eq!(after.get(&key).as_ref(), Some(&a15));
                assert_beside(&after, &key, &[&c10]);
                assert_sealed(&after, &sibling);
                assert_holder(&after, &sibling, "carol");
                assert_eq!(
                    read_seen(&after, &key),
                    Some(history(&[a15.stamp, c10.stamp]))
                );
            }
            ReplacedWithDelete | OldDelete | ReplacedMain => {
                assert_solo(&after, &key, Some(&e25));
                assert_absent(&after, &sibling);
                assert!(after.get(&lineage_key(&key)).is_none());
                assert!(after.get(&mark_key_in(TABLE_DELETE_MARK, &key)).is_none());
            }
        }
    }
}

#[test]
fn demotion_does_not_share_the_seal_with_a_new_winner() {
    let src = entity_key(EntityId::of(&[b"source"]));
    let key = RowKey::new(BS_TASK, b"derived".to_vec());
    let b10 = version(&key, written("b", 10), "unsent");
    let e25 = version(&key, written("e", 25), "fresh");
    let other = derived_from(&RowKey::by_id(TABLE_RECORD, id("other")));
    for incoming in [None, Some(&other)] {
        let (mut live, retention) = with_source(&src);
        live.seed([
            (key.clone(), b10.clone()),
            lineage(&key, b10.stamp, &derived_from(&src)),
        ]);
        let with = incoming
            .into_iter()
            .map(|lin| lineage(&key, e25.stamp, lin))
            .collect();
        let fresh = [retention, carried(&key, &e25, with)];
        let unsent = BTreeSet::from([key.clone()]);
        let after = replace(&mut live, &Carriage::whole_vault(), &fresh, &unsent);
        assert_eq!(after.get(&key).as_ref(), Some(&e25));
        assert_eq!(lineage_of(&after, &key).as_ref(), incoming);
        if incoming.is_none() {
            assert!(after.get(&lineage_key(&key)).is_none());
        }
        assert_beside(&after, &key, &[&b10]);
        assert_sealed(&after, &side(&key, b10.stamp));
    }
}

#[test]
fn unsent_versions_sealed_here_and_by_the_peer_commit_once() {
    let src = entity_key(EntityId::of(&[b"source"]));
    let main = RowKey::new(BS_TASK, b"main".to_vec());
    let key = RowKey::new(BS_TASK, b"sibling".to_vec());
    let c15 = version(&key, written("c", 15), "main");
    let b10 = version(&key, written("b", 10), "sibling");
    let sibling = side(&key, b10.stamp);
    let beside = version_beside_row(&key, &b10);
    let seen = clock(&key, c15.stamp, &[c15.stamp, b10.stamp]);
    let (mut live, retention) = with_source(&src);
    live.seed([
        (main.clone(), c15.clone()),
        lineage(&main, c15.stamp, &derived_from(&src)),
        (key.clone(), c15.clone()),
        seen.clone(),
        beside.clone(),
        lineage(&sibling, b10.stamp, &derived_from(&src)),
    ]);
    let seal = |key| lineage(key, written("a", 22), &sealed(&src));
    let fresh = [
        retention,
        carried(&main, &c15, vec![seal(&main)]),
        carried(&key, &c15, vec![beside, seal(&sibling), seen]),
    ];
    let unsent = BTreeSet::from([main.clone(), key.clone()]);
    let after = replace(&mut live, &Carriage::whole_vault(), &fresh, &unsent);
    assert_sealed(&after, &main);
    assert_sealed(&after, &sibling);
    assert_beside(&after, &key, &[&b10]);
}

#[test]
fn promotion_moves_the_seal_and_clears_the_old_slot() {
    let src = entity_key(EntityId::of(&[b"source"]));
    let key = RowKey::new(BS_TASK, b"derived".to_vec());
    let b10 = version(&key, written("b", 10), "superseded");
    let a12 = version(&key, written("a", 12), "remote");
    let c15 = version(&key, written("c", 15), "promoted");
    let sibling = side(&key, c15.stamp);
    let (mut live, retention) = with_source(&src);
    live.seed([
        (key.clone(), b10.clone()),
        lineage(&key, b10.stamp, &derived_from(&src)),
        clock(&key, b10.stamp, &[b10.stamp, c15.stamp]),
        version_beside_row(&key, &c15),
        lineage(&sibling, c15.stamp, &derived_from(&src)),
    ]);
    let with = vec![clock(&key, a12.stamp, &[b10.stamp, a12.stamp])];
    let fresh = [retention, carried(&key, &a12, with)];
    let unsent = BTreeSet::from([key.clone()]);
    let after = replace(&mut live, &Carriage::whole_vault(), &fresh, &unsent);
    assert_eq!(after.get(&key), Some(c15));
    assert_absent(&after, &sibling);
    assert_sealed(&after, &key);
    assert_beside(&after, &key, &[&a12]);
}

#[test]
fn concurrent_delete_demotes_the_sealed_write_in_both_mark_orders() {
    let mut ordered = [0, 1, 2].map(|n| entity_key(EntityId::of(&[&[n]])));
    ordered.sort();
    let [before, src, after] = ordered;
    let unsent = BTreeSet::from([before, after, RowKey::new(BS_TASK, b"task".to_vec())]);
    let (mut live, retention) = with_source(&src);
    let mut fresh = vec![retention];
    let b10 = written("b", 10);
    for key in &unsent {
        live.seed([
            (key.clone(), version(key, b10, "derived")),
            lineage(key, b10, &derived_from(&src)),
        ]);
        fresh.push(Unit::DeleteMark(deletion(key, written("d", 20))));
    }
    let view = replace(&mut live, &Carriage::whole_vault(), &fresh, &unsent);
    for key in &unsent {
        assert_absent(&view, key);
        assert_beside(&view, key, &[&version(key, b10, "derived")]);
        assert_sealed(&view, &side(key, b10));
    }
}

#[test]
fn erased_sibling_never_returns_or_advances_the_clock_outside_carriage() {
    let (shared, secret) = (facet("shared"), facet("secret"));
    let src = entity_key(EntityId::of(&[b"source"]));
    let key = RowKey::new(BS_TASK, b"derived".to_vec());
    let c10 = version_at(&key, secret, written("c", 10), "erased");
    let sibling = side(&key, c10.stamp);
    let erase = erased(&src, shared, written("a", 30));
    let local = written("a", 15);
    for (place, unsent, fresh_write) in [
        (shared, false, None),
        (shared, false, Some(written("x", 5))),
        (shared, false, Some(written("e", 25))),
        (shared, true, None),
        (secret, false, None),
    ] {
        let mut live = copy_with_both_stand("b");
        let old = version_at(&key, place, local, "old");
        live.seed([
            (
                src.clone(),
                version_at(&src, shared, written("a", 2), "source"),
            ),
            (key.clone(), old.clone()),
            seen_draft(&key, place, &history(&[local, c10.stamp])).stamped(&local),
            version_beside_row(&key, &c10),
            (
                lineage_key(&sibling),
                lineage_row(secret, c10.stamp, &derived_from(&src), None),
            ),
            (
                holders_key(&sibling),
                holders_row(secret, c10.stamp, vec![Holder::Person(id("carol"))]),
            ),
        ]);
        let mut fresh = vec![Unit::EraseMark(erase.clone())];
        let incoming = fresh_write.map(|s| version_at(&key, shared, s, "replacement"));
        if let Some(row) = &incoming {
            fresh.push(carried(&key, row, vec![]));
        }
        let expected = if unsent || place == secret {
            Some(&old)
        } else {
            incoming.as_ref()
        };
        let pending = unsent.then(|| key.clone()).into_iter().collect();
        let after = replace(&mut live, &Carriage::at(&[shared]), &fresh, &pending);
        assert!(after.get(&src).is_none());
        assert!(matches!(
            after.get(&erase.key).and_then(|r| r.read::<Mark>()),
            Some(Mark::Erased { .. })
        ));
        assert_absent(&after, &sibling);
        assert_solo(&after, &key, expected);
    }
}

#[test]
fn retention_seals_the_derived_main_and_keeps_its_independent_sibling() {
    let src = entity_key(EntityId::of(&[b"source"]));
    let key = RowKey::new(BS_TASK, b"derived".to_vec());
    let a15 = version(&key, written("a", 15), "derived");
    let c10 = version(&key, written("c", 10), "independent");
    let sibling = side(&key, c10.stamp);
    let with = vec![
        lineage(&key, a15.stamp, &derived_from(&src)),
        version_beside_row(&key, &c10),
        lineage(&sibling, c10.stamp, &Lineage::default()),
        held_by(&sibling, c10.stamp, "carol"),
        clock(&key, a15.stamp, &[a15.stamp, c10.stamp]),
    ];
    let mut live = copy_with_both_stand("b");
    live.seed([
        (src.clone(), version(&src, written("a", 5), "source")),
        (key.clone(), a15.clone()),
    ]);
    live.seed(with.clone());
    let fresh = [
        Unit::DeleteMark(memory_delete(&src, world("w1"), written("a", 20), true)),
        carried(&key, &a15, with),
    ];
    let after = replace(
        &mut live,
        &Carriage::whole_vault(),
        &fresh,
        &BTreeSet::new(),
    );
    assert!(after.get(&src).is_none());
    assert!(matches!(
        after.get(&mark_key_of(&src)).and_then(|r| r.read::<Mark>()),
        Some(Mark::Deleted {
            by_retention: true,
            ..
        })
    ));
    assert_eq!(after.get(&key).as_ref(), Some(&a15));
    assert_eq!(
        lineage_of(&after, &key).unwrap().sealed,
        Some(SealCause::SourceDropped)
    );
    assert_beside(&after, &key, &[&c10]);
    assert_eq!(lineage_of(&after, &sibling), Some(Lineage::default()));
    assert_holder(&after, &sibling, "carol");
    assert_eq!(
        read_seen(&after, &key),
        Some(history(&[a15.stamp, c10.stamp]))
    );
}
