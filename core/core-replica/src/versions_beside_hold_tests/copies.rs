use super::*;
use crate::copies::{
    BringIn, ImageForm, KeyCustody, RestoreFacts, approve_retained, bring_in, land_into_empty,
    restore_over_live, seal_image,
};
use crate::tests::Owner;
use core_secret::FileKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    Restore,
    Approve,
    Import,
    Land,
    Replace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Local {
    Settled,
    Empty,
    Sent,
}

fn companions(key: &RowKey, stamp: Stamp) -> [(RowKey, Row); 2] {
    [
        lineage(key, stamp, &Lineage::default()),
        held_by(key, stamp, "carol"),
    ]
}

/// Deliver the same version graph through live replacement, a sealed image or a signed archive.
fn transfer(
    route: Route,
    live: &mut Copy,
    incoming: Vec<Unit>,
    unsent: &BTreeSet<RowKey>,
) -> Snapshot {
    if route == Route::Replace {
        return replace(live, &Carriage::whole_vault(), &incoming, unsent);
    }
    let mut rows = Vec::new();
    for unit in incoming {
        let (key, row, with) = match unit {
            Unit::Row(c) => (c.key, c.row, c.with),
            Unit::DeleteMark(m) | Unit::EraseMark(m) => (m.key, m.mark, m.with),
            _ => panic!("unexpected version fixture"),
        };
        rows.push((key, row));
        rows.extend(with);
    }
    import(route, live, rows);
    live.view()
}

fn copy_kinds(live: &Copy) -> Vec<KindDecl> {
    let mut kinds = live.declared_kinds();
    kinds.extend(core_schedule::kinds());
    kinds.extend(core_grant::kinds());
    kinds
}

fn image(
    live: &Copy,
    rows: Vec<(RowKey, Row)>,
    route: Route,
) -> Result<crate::copies::Restored, core_base::register::Refusal> {
    let kinds = copy_kinds(live);
    let mut src = Copy::with_kinds("source", live.kinds.clone());
    if route == Route::Land {
        Owner::root(&mut src);
    }
    src.seed(rows);
    let key = FileKey::generate();
    let image = seal_image(
        &src.view(),
        ImageForm::Backup,
        &kinds,
        &key,
        None,
        Moment(40),
    )
    .unwrap();
    let facts = RestoreFacts {
        kinds: &kinds,
        custody: &KeyCustody::default(),
        now: Moment(100),
        by: id("owner"),
        zones: &core_schedule::NO_ZONE,
    };
    match route {
        Route::Restore => restore_over_live(&live.view(), &image, &key, &facts),
        Route::Land => land_into_empty(&live.view(), &image, &key, &facts),
        _ => panic!("expected an image route"),
    }
}

fn import(route: Route, live: &mut Copy, rows: Vec<(RowKey, Row)>) {
    let stamp = stamp_of("b", "owner", 45, "import");
    if matches!(route, Route::Restore | Route::Land) {
        let restored = image(live, rows, route).unwrap();
        live.handle.apply(restored.into_change(&stamp)).unwrap();
        return;
    }
    let kinds = copy_kinds(live);
    let mut src = Copy::with_kinds("source", live.kinds.clone());
    let owner = Owner::root(&mut src);
    src.seed(rows);
    let (archive, signer) = owner.export(&src, &kinds, 40);
    let mut owner_keys = BTreeSet::new();
    if route == Route::Import {
        owner_keys.insert(signer);
    }
    let cx = BringIn {
        kinds: &kinds,
        owner_keys: &owner_keys,
        now: stamp.when,
        by: id("owner"),
    };
    let brought = bring_in(&live.view(), &archive, &cx).unwrap();
    assert_eq!(brought.report.own, route == Route::Import);
    if brought.report.own {
        live.handle.apply(brought.into_change(&stamp)).unwrap();
    } else {
        live.handle
            .apply(Change::from_batch(brought.batch(), &stamp))
            .unwrap();
        let approved = approve_retained(&live.view(), brought.report.brought_back, &kinds).unwrap();
        let stamp = stamp_of("b", "owner", 46, "approval");
        live.handle.apply(approved.into_change(&stamp)).unwrap();
    }
}

// HOLD-4/5. Neither stale write may consume a later delivery of a15 or return when b5 lifts d20.
fn exercise(route: Route, local: Local, explicit_delete: bool) {
    let case = format!("{route:?}/{local:?}/explicit delete={explicit_delete}");
    let w = world("w1");
    let v = Vault::of(&["a", "b"]);
    let mut live = copy_with_both_stand("b");
    let b5 = stamp_of("b", "owner", 5, "settled");
    let c10 = stamp_of("c", "carol", 10, "beside");
    let a15 = stamp_of("a", "alice", 15, "target");
    let d20 = stamp_of("d", "dave", 20, "delete");
    let e25 = stamp_of("e", "eve", 25, "survivor");
    let keys = [
        entity_key(EntityId::of(&[b"deleted"])),
        RowKey::new(BS_TASK, b"deleted".to_vec()),
    ];
    let settled = history(&[b5, d20]);
    let mut incoming = history(&[a15, c10, d20]);
    if explicit_delete {
        incoming.deletes.insert(VersionId::of_stamp(&d20));
    }
    let mut fresh = vec![];
    let mut unsent = BTreeSet::new();
    for key in &keys {
        let row = version(key, a15, "target");
        let beside = version_beside_row(key, &version(key, c10, "beside"));
        let mark = deletion(key, d20);
        let mut with = vec![];
        if local == Local::Settled {
            live.seed([
                (key.clone(), version(key, b5, "settled")),
                seen_draft(key, w, &settled).stamped(&b5),
            ]);
            unsent.insert(key.clone());
        } else {
            if local == Local::Sent {
                let old = stamp_of("a", "alice", 3, "old");
                let mut seen = history(&[old]);
                seen.seen.insert(id("x"), Moment(2));
                let mut rows = companions(key, old).to_vec();
                rows.push((key.clone(), version(key, old, "sent")));
                rows.push(seen_draft(key, w, &seen).stamped(&old));
                live.seed(rows);
            }
            with.extend(companions(key, a15));
        }
        let sibling = beside.0.clone();
        with.push(beside);
        if local != Local::Settled {
            with.extend(companions(&sibling, c10));
        }
        with.push(seen_draft(key, w, &incoming).stamped(&d20));
        fresh.push(carried(key, &row, with));
        fresh.push(Unit::DeleteMark(mark));
    }
    let partial = RowKey::new(BS_TASK, b"partial".to_vec());
    let survivor = version(&partial, e25, "survivor");
    let partial_copy = route == Route::Replace && local != Local::Settled;
    if partial_copy {
        let mut seen = incoming;
        seen.seen.insert(e25.machine, e25.when);
        let mut with = vec![];
        for row in [version(&partial, c10, "beside"), survivor.clone()] {
            let (key, outer) = version_beside_row(&partial, &row);
            let holders = holders_row(w, row.stamp, vec![Holder::Person(row.stamp.who)]);
            with.push((key.clone(), outer));
            with.push((holders_key(&key), holders));
        }
        with.push(seen_draft(&partial, w, &seen).stamped(&e25));
        let row = version(&partial, a15, "target");
        fresh.push(carried(&partial, &row, with));
        fresh.push(Unit::DeleteMark(deletion(&partial, d20)));
    }
    let after = transfer(route, &mut live, fresh, &unsent);
    let deleted = deletion_history(d20, &[]);
    if partial_copy {
        assert_absent(&after, &partial);
        assert_absent(&after, &side(&partial, c10));
        assert_beside(&after, &partial, &[&survivor]);
        assert_holder(&after, &side(&partial, e25), "eve");
        assert_eq!(
            read_seen(&after, &partial),
            Some(deletion_history(d20, &[e25])),
            "{case}"
        );
    }
    for key in keys {
        let mark = deletion(&key, d20).key;
        let settled_row = version(&key, b5, "settled");
        let case = format!("{case}/{}", key.table.as_str());
        let deliver = |live: &mut Copy, row, with| {
            let unit = carried(&key, &row, with);
            assert_eq!(
                live.take(&v, mid("a"), &unit).unwrap().0,
                Outcome::Applied,
                "{case}"
            );
        };
        if local != Local::Settled {
            assert_absent(&after, &key);
            assert_absent(&after, &side(&key, c10));
            assert!(read_beside(&after, &key).is_empty(), "{case}");
            assert!(after.get(&mark).is_some(), "{case}");
            assert_eq!(read_seen(&after, &key).as_ref(), Some(&deleted), "{case}");
            let seen = seen_draft(&key, w, &settled).stamped(&b5);
            deliver(&mut live, settled_row.clone(), vec![seen]);
        }
        let lifted = live.view();
        assert_eq!(lifted.get(&key), Some(settled_row.clone()), "{case}");
        assert!(lifted.get(&mark).is_none(), "{case}");
        assert!(read_beside(&lifted, &key).is_empty(), "{case}");
        assert_eq!(read_seen(&lifted, &key).as_ref(), Some(&settled), "{case}");
        let target = version(&key, a15, "target");
        deliver(&mut live, target.clone(), vec![]);
        let latest = live.view();
        assert_eq!(latest.get(&key), Some(target), "{case}");
        assert_beside(&latest, &key, &[&settled_row]);
        assert_eq!(
            read_seen(&latest, &key),
            Some(history(&[a15, b5, d20])),
            "{case}"
        );
    }
}

#[test]
fn stale_versions_do_not_advance_history_or_displace_a_settlement() {
    use Local::*;
    use Route::*;
    for explicit in [false, true] {
        for (route, local) in [
            (Restore, Settled),
            (Approve, Settled),
            (Replace, Settled),
            (Approve, Empty),
            (Import, Empty),
            (Land, Empty),
            (Replace, Empty),
            (Replace, Sent),
        ] {
            exercise(route, local, explicit);
        }
    }
}

#[test]
fn landing_duplicate_side_keys_preserves_each_writes_last_lineage_and_holders() {
    let key = RowKey::new(BS_TASK, b"duplicate side keys".to_vec());
    let delete = written("d", 20);
    let write = written("e", 25);
    let survivor = version(&key, write, "survives");
    let (canonical, outer) = version_beside_row(&key, &survivor);
    let first = side(&key, written("e", 23));
    let second = side(&key, written("e", 24));
    let seal = Lineage {
        sealed: Some(SealCause::SourceRedacted),
        ..Lineage::default()
    };

    for route in [Route::Land, Route::Import] {
        let mut live = copy_with_both_stand("b");
        let mark = deletion(&key, delete);
        // All three slots in the copy carry e25, but only the last has its canonical key.
        import(
            route,
            &mut live,
            vec![
                (key.clone(), version(&key, written("a", 10), "deleted")),
                (mark.key, mark.mark),
                (first.clone(), outer.clone()),
                lineage(&first, write, &Lineage::default()),
                held_by(&first, write, "eve"),
                (second.clone(), outer.clone()),
                lineage(&second, write, &seal),
                (canonical.clone(), outer.clone()),
            ],
        );
        let after = live.view();
        for old in [&key, &first, &second] {
            assert_absent(&after, old);
        }
        assert_beside(&after, &key, &[&survivor]);
        assert_eq!(
            read_seen(&after, &key),
            Some(deletion_history(delete, &[write]))
        );
        assert_eq!(
            lineage_of(&after, &canonical).as_ref(),
            Some(&seal),
            "{route:?}"
        );
        assert_holder(&after, &canonical, "eve");
    }
}

fn open_entity_copy() -> Copy {
    let mut notes = both_stand_notes();
    notes
        .iter_mut()
        .find(|kind| kind.name == BS_ENTITY)
        .unwrap()
        .readers = ReaderRule::Undeclared;
    Copy::with_kinds("b", both_stand_kinds(notes))
}

fn restricted_lineage() -> Lineage {
    let source = RowKey::by_id(TABLE_RECORD, id("private-source"));
    Lineage {
        sealed: Some(SealCause::SourceRedacted),
        ..derived_from(&source)
    }
}

fn restricted(key: &RowKey, stamp: Stamp) -> [(RowKey, Row); 2] {
    let readers = Some(Readers::named([id("alice")]));
    let lin = lineage_row(world("w1"), stamp, &restricted_lineage(), readers);
    [(lineage_key(key), lin), held_by(key, stamp, "alice")]
}

#[track_caller]
fn assert_lineage(
    view: &dyn View,
    key: &RowKey,
    expected: &Lineage,
    readers: Option<Readers>,
    holder: &str,
) {
    let row = view.get(&lineage_key(key)).unwrap();
    assert_eq!(row.read::<Lineage>().as_ref(), Some(expected));
    assert_eq!(row.readers, readers);
    assert_holder(view, key, holder);
}

#[track_caller]
fn assert_restricted(view: &dyn View, key: &RowKey) {
    assert_lineage(
        view,
        key,
        &restricted_lineage(),
        Some(Readers::named([id("alice")])),
        "alice",
    );
}

fn deleted_unit(key: &RowKey, stamp: Stamp) -> Unit {
    let d = deletion(key, stamp);
    let clock = seen_draft(key, world("w1"), &deletion_history(stamp, &[])).stamped(&stamp);
    Unit::DeleteMark(MarkUnit::with_beside(d.key, d.mark, vec![clock]))
}

#[test]
fn each_version_keeps_its_own_lineage_holders_and_readers_across_copies() {
    for route in [Route::Restore, Route::Approve, Route::Replace] {
        let mut live = copy_with_both_stand("b");
        let mut cases = Vec::new();
        let mut incoming = Vec::new();
        let mut unsent = BTreeSet::new();
        for (name, local, other, bare) in [
            ("local", 30, 20, false),
            ("remote", 10, 25, false),
            ("bare", 10, 25, true),
        ] {
            let key = RowKey::new(BS_TASK, name.as_bytes());
            let own = version(&key, stamp_of("b", "alice", local, "local"), "private");
            let peer = version(&key, stamp_of("a", "bob", other, "remote"), "remote");
            live.seed([(key.clone(), own.clone())]);
            live.seed(restricted(&key, own.stamp));
            unsent.insert(key.clone());
            let with = if bare {
                vec![]
            } else {
                // A later stamp on the losing version's metadata must not displace the winner's.
                let stamp = if local > other && route == Route::Replace {
                    stamp_of("a", "bob", 35, "later")
                } else {
                    peer.stamp
                };
                vec![
                    lineage(&key, stamp, &Lineage::default()),
                    held_by(&key, stamp, "bob"),
                ]
            };
            incoming.push(carried(&key, &peer, with));
            cases.push((key, own, peer, bare));
        }
        let view = transfer(route, &mut live, incoming, &unsent);
        for (key, own, peer, bare) in cases {
            let (winner, other, local_slot, remote_slot) = if own.stamp.when > peer.stamp.when {
                (&own, &peer, key.clone(), side(&key, peer.stamp))
            } else {
                (&peer, &own, side(&key, own.stamp), key.clone())
            };
            assert_eq!(view.get(&key).as_ref(), Some(winner), "{route:?}");
            assert_beside(&view, &key, &[other]);
            assert_restricted(&view, &local_slot);
            if bare {
                assert!(view.get(&lineage_key(&remote_slot)).is_none());
                assert!(view.get(&holders_key(&remote_slot)).is_none());
            } else {
                assert_lineage(&view, &remote_slot, &Lineage::default(), None, "bob");
            }
        }
    }
}

#[test]
fn a_concurrent_delete_keeps_unsent_versions_and_a_settled_one_cannot_delete_again() {
    for route in [Route::Restore, Route::Approve, Route::Replace] {
        let mut live = copy_with_both_stand("b");
        let a20 = stamp_of("a", "bob", 20, "delete");
        let mut incoming = Vec::new();
        let mut unsent = BTreeSet::new();
        let mut cases = Vec::new();
        for (key, when, settled) in [
            (entity_key(EntityId::of(&[b"concurrent"])), 30, false),
            (entity_key(EntityId::of(&[b"settled"])), 35, true),
            (RowKey::new(BS_TASK, b"older".to_vec()), 15, false),
            (RowKey::new(BS_TASK, b"newer".to_vec()), 30, false),
        ] {
            let row = version(&key, stamp_of("b", "alice", when, "unsent"), "private");
            live.seed([(key.clone(), row.clone())]);
            live.seed(restricted(&key, row.stamp));
            if settled {
                live.seed([clock(&key, row.stamp, &[a20, row.stamp])]);
            }
            unsent.insert(key.clone());
            incoming.push(deleted_unit(&key, a20));
            cases.push((key, row, settled));
        }
        let view = transfer(route, &mut live, incoming, &unsent);
        assert!(view.scan(&crate::TABLE_CONFLICT, b"").is_empty());
        for (key, row, settled) in cases {
            let mark = deletion(&key, a20).key;
            let seen = if settled {
                assert_eq!(view.get(&key).as_ref(), Some(&row), "{route:?}");
                assert_beside(&view, &key, &[]);
                assert!(view.get(&mark).is_none());
                assert_restricted(&view, &key);
                history(&[a20, row.stamp])
            } else {
                assert_absent(&view, &key);
                assert!(view.get(&mark).is_some());
                assert_beside(&view, &key, &[&row]);
                assert_restricted(&view, &side(&key, row.stamp));
                deletion_history(a20, &[row.stamp])
            };
            assert_eq!(read_seen(&view, &key), Some(seen), "{route:?}");
        }
    }
}

#[test]
fn a_copy_can_lift_deletes_it_saw_and_keep_both_writes_beside_an_unseen_delete() {
    for route in [Route::Restore, Route::Approve] {
        let mut live = open_entity_copy();
        let mut incoming = vec![];
        let mut cases = vec![];
        for (key, delete, at, beside) in [
            (entity_key(EntityId::of(&[b"solo"])), 15, 30, None),
            (entity_key(EntityId::of(&[b"winner"])), 15, 30, Some(25)),
            (
                RowKey::new(BS_TASK, b"concurrent".to_vec()),
                20,
                15,
                Some(10),
            ),
        ] {
            let d = stamp_of("b", "owner", delete, "delete");
            let mark = deletion(&key, d);
            live.seed([
                (mark.key, mark.mark),
                seen_draft(&key, world("w1"), &deletion_history(d, &[])).stamped(&d),
            ]);
            let main = version(&key, stamp_of("a", "alice", at, "winner"), "main");
            let mut with = restricted(&key, main.stamp).to_vec();
            let mut seen = vec![main.stamp];
            if key.table == TABLE_ENTITY {
                seen.push(d);
            }
            let extra =
                beside.map(|time| version(&key, stamp_of("c", "carol", time, "beside"), "sibling"));
            if let Some(row) = &extra {
                let slot = side(&key, row.stamp);
                with.extend([
                    version_beside_row(&key, row),
                    lineage(&slot, row.stamp, &Lineage::default()),
                    held_by(&slot, row.stamp, "carol"),
                ]);
                seen.push(row.stamp);
            }
            with.push(clock(&key, main.stamp, &seen));
            incoming.push(carried(&key, &main, with));
            cases.push((key, d, main, extra, seen));
        }
        let view = transfer(route, &mut live, incoming, &BTreeSet::new());
        for (key, d, main, extra, seen) in cases {
            let mut siblings: Vec<_> = extra.iter().collect();
            let expected = if key.table == TABLE_ENTITY {
                assert_eq!(view.get(&key).as_ref(), Some(&main), "{route:?}");
                assert!(view.get(&mark_key_of(&key)).is_none());
                assert_restricted(&view, &key);
                history(&seen)
            } else {
                assert_absent(&view, &key);
                assert!(view.get(&mark_key_in(TABLE_DELETE_MARK, &key)).is_some());
                siblings.push(&main);
                assert_restricted(&view, &side(&key, main.stamp));
                deletion_history(d, &seen)
            };
            assert_beside(&view, &key, &siblings);
            if let Some(row) = &extra {
                assert_lineage(
                    &view,
                    &side(&key, row.stamp),
                    &Lineage::default(),
                    None,
                    "carol",
                );
            }
            assert_eq!(read_seen(&view, &key), Some(expected), "{route:?}");
        }
    }
}

#[test]
fn a_lifted_delete_and_an_erase_in_the_same_copy_have_independent_effects() {
    let a15 = written("a", 15);
    let c8 = written("c", 8);
    let b10 = written("b", 10);
    let e = entity_key(EntityId::of(&[b"erased"]));
    let sibling = version(&e, c8, "sibling");
    let slot = side(&e, c8);
    let cases = [
        (entity_key(EntityId::of(&[b"settled"])), written("b", 30)),
        (RowKey::new(BS_TASK, b"settled".to_vec()), written("b", 12)),
    ];
    for route in [Route::Restore, Route::Approve] {
        let mut live = open_entity_copy();
        live.seed([
            (e.clone(), version(&e, b10, "old")),
            clock(&e, b10, &[b10, c8]),
            version_beside_row(&e, &sibling),
            lineage(&slot, c8, &Lineage::default()),
            held_by(&slot, c8, "owner"),
        ]);
        let mut fresh = vec![];
        for (key, stamp) in &cases {
            live.seed([
                (key.clone(), version(key, *stamp, "settled")),
                clock(key, *stamp, &[a15, *stamp]),
            ]);
            fresh.push(deleted_unit(key, a15));
        }
        fresh.push(Unit::EraseMark(erased(&e, world("w1"), written("a", 40))));
        let after = transfer(route, &mut live, fresh, &BTreeSet::new());
        for (key, stamp) in &cases {
            assert_eq!(after.get(key), Some(version(key, *stamp, "settled")));
            assert!(after.get(&deletion(key, a15).key).is_none());
            assert_eq!(read_seen(&after, key), Some(history(&[a15, *stamp])));
        }
        assert_solo(&after, &e, None);
        assert_absent(&after, &slot);
        assert!(matches!(
            after.get(&mark_key_of(&e)).unwrap().read::<Mark>(),
            Some(Mark::Erased { .. })
        ));
    }
}

#[test]
fn identical_bodies_deduplicate_only_when_their_readers_also_agree() {
    let a10 = stamp_of("a", "alice", 10, "older");
    let b20 = stamp_of("b", "bob", 20, "newer");
    let alice = Some(Readers::named([id("alice")]));
    let bob = Some(Readers::named([id("bob")]));
    for route in [Route::Restore, Route::Approve] {
        let mut live = copy_with_both_stand("b");
        let mut cases = vec![];
        let mut fresh = vec![];
        for (name, old_readers, new_readers) in [
            ("readers", None, bob.clone()),
            ("stamp", alice.clone(), alice.clone()),
        ] {
            let key = RowKey::new(BS_TASK, name.as_bytes());
            let old = version(&key, a10, "same").with_readers(old_readers);
            let new = version(&key, b20, "same").with_readers(new_readers.clone());
            live.seed([
                (key.clone(), old.clone()),
                lineage(&key, a10, &Lineage::default()),
                held_by(&key, a10, "alice"),
            ]);
            let lin = lineage_row(world("w1"), b20, &restricted_lineage(), new_readers);
            fresh.push(carried(
                &key,
                &new,
                vec![(lineage_key(&key), lin), held_by(&key, b20, "bob")],
            ));
            cases.push((key, old, new));
        }
        let after = transfer(route, &mut live, fresh, &BTreeSet::new());
        for (key, old, new) in cases {
            assert_eq!(after.get(&key).as_ref(), Some(&new));
            assert_lineage(
                &after,
                &key,
                &restricted_lineage(),
                new.readers.clone(),
                "bob",
            );
            assert_eq!(read_seen(&after, &key), Some(history(&[a10, b20])));
            if old.readers == new.readers {
                assert_beside(&after, &key, &[]);
            } else {
                assert_beside(&after, &key, &[&old]);
                let slot = side(&key, a10);
                assert_eq!(after.get(&slot).unwrap().readers, old.readers);
                assert_lineage(&after, &slot, &Lineage::default(), None, "alice");
            }
        }
    }
}

#[test]
fn restore_obeys_each_kinds_policy_for_the_whole_version_group() {
    use core_rows::store::OverLive;
    const REFUSE: Name = Name::new("notes.refuse");
    const LIVE: Name = Name::new("notes.keep_live");
    const SKIP: Name = Name::new("notes.not_imaged");
    const UNKNOWN: Name = Name::new("notes.unknown");
    let mut notes = both_stand_notes();
    for (name, rule) in [
        (REFUSE, OverLive::Refuse),
        (LIVE, OverLive::Live),
        (SKIP, OverLive::NotImaged),
    ] {
        let mut kind = KindDecl::new(name.clone(), name, Shape::Table).both_stand();
        kind.over_live = rule;
        notes.push(kind);
    }
    let fresh = || Copy::with_kinds("b", both_stand_kinds(notes.clone()));
    let a10 = written("a", 10);
    let b20 = written("b", 20);
    let c5 = written("c", 5);
    let k = RowKey::new(REFUSE, b"refused".to_vec());
    let mut live = fresh();
    live.seed([(k.clone(), version(&k, b20, "here"))]);
    let rows = vec![(k.clone(), version(&k, a10, "there"))];
    assert_eq!(
        image(&live, rows, Route::Restore).unwrap_err().word,
        crate::copies::words::RESTORE_REFUSED
    );

    for table in [REFUSE, UNKNOWN] {
        let key = RowKey::new(table, b"unknown".to_vec());
        let rows = delete_rows(&key, written("a", 15), None);
        assert_eq!(
            image(&fresh(), rows, Route::Restore).unwrap_err().word,
            crate::copies::words::RESTORE_REFUSED
        );
    }

    let mut live = fresh();
    let keep = RowKey::new(LIVE, b"live".to_vec());
    let skip = RowKey::new(SKIP, b"not-imaged".to_vec());
    live.seed([&keep, &skip].map(|key| (key.clone(), version(key, b20, "here"))));
    let extra = version(&keep, c5, "beside");
    let (slot, mut outer) = version_beside_row(&keep, &extra);
    outer.stamp = a10;
    let rows = vec![
        (keep.clone(), version(&keep, a10, "there")),
        (slot.clone(), outer),
        clock(&keep, a10, &[a10, c5]),
        (skip.clone(), version(&skip, a10, "there")),
    ];
    let restored = image(&live, rows, Route::Restore).unwrap();
    assert!(restored.report.made_again[&SKIP] >= 1);
    live.handle
        .apply(restored.into_change(&live.stamp(50)))
        .unwrap();
    let after = live.view();
    for key in [&keep, &skip] {
        assert_solo(&after, key, Some(&version(key, b20, "here")));
    }
    assert_absent(&after, &slot);
}

fn delete_rows(key: &RowKey, stamp: Stamp, kind: Option<Name>) -> Vec<(RowKey, Row)> {
    let w = world("w1");
    let mark = if key.table == TABLE_ENTITY {
        let mark = Mark::Deleted {
            at: stamp.when,
            by_retention: false,
            parts: vec![],
            kind,
        };
        Draft::of(mark_key_of(key), MEM_KIND_DELETE_MARK, w, &mark).stamped(&stamp)
    } else {
        let d = deletion(key, stamp);
        (d.key, d.mark)
    };
    vec![
        mark,
        seen_draft(key, w, &deletion_history(stamp, &[])).stamped(&stamp),
    ]
}

#[test]
fn restore_finds_the_policy_even_when_only_marks_and_clocks_survive() {
    let key = RowKey::new(BS_TASK, b"deleted".to_vec());
    let a15 = written("a", 15);
    let b20 = written("b", 20);
    for (here, there) in [(Some(a15), None), (None, Some(a15)), (Some(b20), Some(a15))] {
        let mut live = open_entity_copy();
        if let Some(stamp) = here {
            live.seed(delete_rows(&key, stamp, None));
        }
        let rows = there.map_or_else(Vec::new, |stamp| delete_rows(&key, stamp, None));
        import(Route::Restore, &mut live, rows);
        let view = live.view();
        assert_absent(&view, &key);
        assert!(view.get(&mark_key_in(TABLE_DELETE_MARK, &key)).is_some());
        let stamps: Vec<_> = here.into_iter().chain(there).collect();
        let mut expected = history(&stamps);
        expected.deletes = stamps.iter().map(VersionId::of_stamp).collect();
        assert_eq!(read_seen(&view, &key), Some(expected));
    }
    let mut live = open_entity_copy();
    let key = entity_key(EntityId::of(&[b"legacy"]));
    let a18 = written("a", 18);
    import(Route::Restore, &mut live, delete_rows(&key, a18, None));
    let view = live.view();
    assert_absent(&view, &key);
    assert_memory_delete(&view, &key);
    assert_eq!(read_seen(&view, &key), Some(deletion_history(a18, &[])));
}

#[test]
fn a_legacy_or_conflicting_image_mark_cannot_mask_an_explicit_live_kind() {
    use core_rows::store::OverLive;
    const REFUSE: Name = Name::new("notes.refuse");
    const UNKNOWN: Name = Name::new("notes.unknown");
    const REFUSE_BOTH: Name = Name::new("notes.refuse_both");
    const OTHER: Name = Name::new("notes.other");
    let entity = |name| KindDecl::new(name, TABLE_ENTITY, Shape::Entity { document: None });
    let key = entity_key(EntityId::of(&[b"masked"]));
    for (here, there) in [
        (REFUSE, None),
        (UNKNOWN, None),
        (REFUSE_BOTH, None),
        (OTHER, Some(BS_ENTITY)),
    ] {
        let mut notes = both_stand_notes();
        let mut refused = entity(REFUSE);
        refused.over_live = OverLive::Refuse;
        notes.push(refused);
        if here == REFUSE_BOTH {
            let mut denied = entity(REFUSE_BOTH).both_stand();
            denied.over_live = OverLive::Refuse;
            notes.push(denied);
        } else if here == OTHER {
            notes.push(entity(OTHER).both_stand());
        }
        let mut live = Copy::with_kinds("b", both_stand_kinds(notes));
        let mark = delete_rows(&key, written("b", 20), Some(here.clone())).remove(0);
        live.seed([mark.clone()]);
        let rows = delete_rows(&key, written("a", 15), there);
        let err = image(&live, rows, Route::Restore).unwrap_err();
        assert_eq!(err.word, crate::copies::words::RESTORE_REFUSED, "{here:?}");
        assert_eq!(live.view().get(&mark.0), Some(mark.1));
    }
}

#[test]
fn copy_join_discards_only_superseded_writes_and_preserves_unseen_ones() {
    let (c5, a10, b20, b25) = (
        written("c", 5),
        written("a", 10),
        written("b", 20),
        written("b", 25),
    );
    let (c10, d15, a20, b30) = (
        written("c", 10),
        written("d", 15),
        written("a", 20),
        written("b", 30),
    );
    let a15 = written("a", 15);
    let b12 = written("b", 12);
    let settled = RowKey::new(BS_TASK, b"superseded".to_vec());
    let removed = RowKey::new(BS_TASK, b"removed".to_vec());
    let join = RowKey::new(BS_TASK, b"concurrent".to_vec());
    let partial = RowKey::new(BS_TASK, b"sibling only".to_vec());
    let winner = version(&settled, b20, "settled");
    let stale = version(&settled, c5, "superseded");
    let old_slot = side(&settled, c5);
    let local = version(&join, b30, "local");
    let incoming = version(&join, a20, "incoming");
    let remote = version(&join, d15, "unseen");
    let unseen = version(&partial, b12, "unseen");
    for route in [Route::Restore, Route::Approve] {
        let mut live = copy_with_both_stand("b");
        let mark = deletion(&partial, a15);
        live.seed([
            (settled.clone(), version(&settled, a10, "old")),
            clock(&settled, a10, &[c5, a10]),
            version_beside_row(&settled, &stale),
            lineage(&old_slot, c5, &Lineage::default()),
            held_by(&old_slot, c5, "owner"),
            (removed.clone(), version(&removed, a10, "removed")),
            (join.clone(), local.clone()),
            clock(&join, b30, &[b30, c10]),
            (mark.key.clone(), mark.mark),
        ]);
        let gone = deletion(&removed, b25);
        let rows = vec![
            (settled.clone(), winner.clone()),
            clock(&settled, b20, &[c5, a10, b20]),
            (gone.key, gone.mark),
            seen_draft(&removed, world("w1"), &deletion_history(b25, &[a10])).stamped(&b25),
            (join.clone(), incoming.clone()),
            clock(&join, a20, &[a20, c10, d15]),
            version_beside_row(&join, &version(&join, c10, "old")),
            version_beside_row(&join, &remote),
            version_beside_row(&partial, &unseen),
        ];
        import(route, &mut live, rows);
        let view = live.view();
        assert_eq!(view.get(&settled).as_ref(), Some(&winner));
        assert_absent(&view, &old_slot);
        assert_absent(&view, &removed);
        assert_eq!(view.get(&join).as_ref(), Some(&local));
        assert_beside(&view, &join, &[&incoming, &remote]);
        assert_absent(&view, &side(&join, c10));
        assert_eq!(
            read_seen(&view, &join),
            Some(history(&[a20, b30, c10, d15]))
        );
        assert_absent(&view, &partial);
        assert_beside(&view, &partial, &[&unseen]);
        assert_eq!(
            read_seen(&view, &partial),
            Some(deletion_history(a15, &[b12]))
        );
    }
}
