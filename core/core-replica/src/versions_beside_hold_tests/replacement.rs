use super::*;

// HOLD-7/8. Replacing the shared place must preserve the secret place's deletes.
// Shared deletes veto stale writes, including their siblings, without absorbing their history.
#[test]
fn replacement_respects_delete_scope_with_or_without_explicit_history() {
    let (shared, secret) = (facet("shared"), facet("secret"));
    let d20 = written("d", 20);
    let z5 = written("z", 5);
    let a10 = written("a", 10);
    let c8 = written("c", 8);
    let e25 = written("e", 25);
    let mut live = copy_with_both_stand("b");
    let mut incoming = vec![];
    let mut cases = vec![];
    for explicit in [false, true] {
        let suffix = [explicit as u8];
        let task = RowKey::new(BS_TASK, suffix.to_vec());
        let hidden = entity_key(EntityId::of(&[b"hidden", &suffix]));
        let visible = entity_key(EntityId::of(&[b"visible", &suffix]));
        for (key, place) in [(task, secret), (hidden, secret), (visible, shared)] {
            let mark = deletion_at(&key, place, d20);
            let stored = (mark.key, mark.mark);
            live.seed([stored.clone()]);
            let prior = if explicit && place == secret {
                vec![z5]
            } else {
                vec![]
            };
            let mut expected = deletion_history(d20, &prior);
            if explicit {
                live.seed([seen_draft(&key, shared, &expected).stamped(&d20)]);
            }
            let mut with = Vec::new();
            let stamp = if place == secret { e25 } else { a10 };
            let write = version_at(&key, shared, stamp, "arriving");
            if explicit && place == shared {
                let sibling = version_at(&key, shared, c8, "stale");
                let slot = side(&key, c8);
                let holders = vec![Holder::Person(id("carol"))];
                with.extend([
                    version_beside_row(&key, &sibling),
                    (
                        lineage_key(&slot),
                        lineage_row(shared, c8, &Lineage::default(), None),
                    ),
                    (holders_key(&slot), holders_row(shared, c8, holders)),
                    seen_draft(&key, shared, &history(&[a10, c8])).stamped(&a10),
                ]);
            }
            incoming.push(carried(&key, &write, with));
            if place == secret {
                expected.seen.insert(e25.machine, e25.when);
            }
            cases.push((key, stored, expected, write));
        }
    }
    let after = replace(
        &mut live,
        &Carriage::at(&[shared]),
        &incoming,
        &BTreeSet::new(),
    );
    for (key, (mark, row), expected, write) in cases {
        let survives = row.place == secret;
        assert_eq!(after.get(&mark), Some(row));
        assert_absent(&after, &key);
        assert_absent(&after, &side(&key, c8));
        let state = read_local_state(&after, &key);
        assert_eq!(state.deletes, expected.deletes);
        assert_eq!(read_seen(&after, &key), Some(expected));
        if survives {
            assert_beside(&after, &key, &[&write]);
            assert_eq!(state.versions.get(&VersionId::of_stamp(&e25)), Some(&write));
        } else {
            assert_beside(&after, &key, &[]);
            assert!(state.versions.is_empty());
        }
    }
}

#[test]
fn direct_and_cascading_deletes_preserve_versions_outside_carriage() {
    let (shared, secret) = (facet("shared"), facet("secret"));
    let (a15, d20, z5) = (written("a", 15), written("d", 20), written("z", 5));
    let direct = entity_key(EntityId::of(&[b"direct"]));
    let parent_id = EntityId::of(&[b"parent"]);
    let parent = entity_key(parent_id);
    let child = core_rows::memory::claim_key(parent_id, ClaimId::of(&[b"child"]));
    let mixed = entity_key(EntityId::of(&[b"mixed"]));
    let sealed = Lineage {
        sealed: Some(SealCause::SourceRedacted),
        ..Lineage::default()
    };
    let mut live = copy_with_both_stand("b");
    let b10 = written("b", 10);
    let child_row = Row::new(BS_CLAIM, secret, written("b", 31), b"claim".to_vec());
    live.seed([
        (parent.clone(), version_at(&parent, shared, a15, "parent")),
        (mixed.clone(), version_at(&mixed, shared, a15, "sent")),
        seen_draft(&mixed, shared, &history(&[a15, b10, z5])).stamped(&a15),
    ]);
    let cases = [
        (
            &direct,
            version_at(&direct, secret, written("b", 30), "direct"),
        ),
        (&child, child_row),
        (&mixed, version_at(&mixed, secret, b10, "private")),
    ];
    for (key, row) in &cases {
        let (slot, value) = if *key == &mixed {
            version_beside_row(key, row)
        } else {
            ((*key).clone(), row.clone())
        };
        let named = vec![Holder::Person(id("bob"))];
        live.seed([
            (
                lineage_key(&slot),
                lineage_row(secret, row.stamp, &sealed, None),
            ),
            (holders_key(&slot), holders_row(secret, row.stamp, named)),
            (slot, value),
        ]);
    }
    let units =
        [&direct, &parent, &mixed].map(|k| Unit::DeleteMark(memory_delete(k, shared, d20, false)));
    let unsent = BTreeSet::from([direct.clone()]);
    let after = replace(&mut live, &Carriage::at(&[shared]), &units, &unsent);
    assert!(after.get(&parent).is_none());
    for (key, row) in cases {
        assert_absent(&after, key);
        assert_memory_delete(&after, key);
        assert_beside(&after, key, &[&row]);
        let slot = side(key, row.stamp);
        assert_eq!(lineage_of(&after, &slot).as_ref(), Some(&sealed));
        assert_holder(&after, &slot, "bob");
        let mut expected = deletion_history(d20, &[row.stamp]);
        if key == &mixed {
            expected.seen.insert(z5.machine, z5.when);
        }
        assert_eq!(read_seen(&after, key), Some(expected));
    }
}

#[test]
fn a_partial_replacement_cannot_discard_private_or_local_only_versions() {
    const LOCAL: Name = Name::new("local.only_item");
    let declaration = KindDecl::new(LOCAL, LOCAL, Shape::Table).stays_on_one_machine("local only");
    let kinds = crate::tests::registered(
        true,
        [
            ("notes", both_stand_notes()),
            (
                "tasks",
                vec![KindDecl::new(BS_TASK, BS_TASK, Shape::Table).both_stand()],
            ),
            ("local", vec![declaration]),
        ],
    );
    let mut live = Copy::with_kinds("b", kinds);
    let (shared, secret) = (facet("shared"), facet("private"));
    let delete = RowKey::new(BS_TASK, b"delete".to_vec());
    let win = RowKey::new(BS_TASK, b"win".to_vec());
    let beside = RowKey::new(BS_TASK, b"beside".to_vec());
    let local = RowKey::new(LOCAL, b"local".to_vec());
    let (z5, c8, b10) = (written("z", 5), written("c", 8), written("b", 10));
    let (a15, d20) = (written("a", 15), written("d", 20));
    let (e25, b30) = (written("e", 25), written("b", 30));
    let sealed = Lineage {
        sealed: Some(SealCause::SourceRedacted),
        ..Lineage::default()
    };
    let private = |key: &RowKey, stamp, name| version_at(key, secret, stamp, name);
    let late = private(&delete, b30, "private-delete");
    let winner = private(&win, b30, "private-winner");
    let sibling = private(&beside, b10, "private-sibling");
    let local_row = version_at(&local, shared, b30, "local-only");
    let shared_row = version_at(&beside, shared, a15, "shared");
    let other = version_at(&win, shared, e25, "other");
    let slot = side(&beside, b10);
    live.seed([
        (delete.clone(), late.clone()),
        seen_draft(&delete, secret, &history(&[b30, z5])).stamped(&b30),
        (win.clone(), winner.clone()),
        version_beside_row(&beside, &sibling),
        (beside.clone(), shared_row.clone()),
        seen_draft(&beside, shared, &history(&[a15, b10])).stamped(&a15),
        (local.clone(), local_row.clone()),
    ]);
    for (key, stamp) in [(&delete, b30), (&win, b30), (&slot, b10)] {
        let named = vec![Holder::Person(id("bob"))];
        live.seed([
            (lineage_key(key), lineage_row(secret, stamp, &sealed, None)),
            (holders_key(key), holders_row(secret, stamp, named)),
        ]);
    }

    let deleted = deletion_history(d20, &[a15, c8]);
    let mut fresh = Vec::new();
    for key in [&delete, &win, &beside, &local] {
        let mut with = vec![];
        if key == &delete || key == &win {
            let old = version_at(key, shared, c8, "stale");
            with.push(version_beside_row(key, &old));
        }
        if key == &win {
            with.push(seen_draft(key, shared, &history(&[e25, c8])).stamped(&e25));
            fresh.push(carried(key, &other, with));
        } else {
            with.push(seen_draft(key, shared, &deleted).stamped(&d20));
            fresh.push(carried(key, &shared_row, with));
        }
        fresh.push(Unit::DeleteMark(deletion_at(key, shared, d20)));
    }
    let unsent = BTreeSet::from([delete.clone()]);
    let after = replace(&mut live, &Carriage::at(&[shared]), &fresh, &unsent);
    for (key, row, expected) in [
        (&delete, &late, deletion_history(d20, &[b30, z5])),
        (&beside, &sibling, deletion_history(d20, &[b10])),
    ] {
        assert_absent(&after, key);
        assert_beside(&after, key, &[row]);
        assert_eq!(read_seen(&after, key), Some(expected));
        let slot = side(key, row.stamp);
        assert_eq!(lineage_of(&after, &slot).as_ref(), Some(&sealed));
        assert_holder(&after, &slot, "bob");
    }
    assert_eq!(after.get(&win), Some(winner));
    assert_eq!(lineage_of(&after, &win), Some(sealed));
    assert_holder(&after, &win, "bob");
    assert_beside(&after, &win, &[&other]);
    assert!(after.get(&mark_key_in(TABLE_DELETE_MARK, &win)).is_none());
    assert_eq!(read_seen(&after, &win), Some(history(&[e25, b30])));
    let state = read_local_state(&after, &local);
    assert_eq!(
        state.versions.get(&VersionId::of_stamp(&b30)),
        Some(&local_row)
    );
}

#[test]
fn settled_snapshot_delete_and_excluded_sibling_do_not_travel_to_a_peer() {
    let v = Vault::of(&["a", "b", "c"]);
    let mut live = copy_with_both_stand("b");
    let mut peer = copy_with_both_stand("c");
    let (c10, d20, e25) = (written("c", 10), written("d", 20), written("e", 25));
    let mut fresh = vec![];
    let mut cases = vec![];
    for (label, has_sibling) in [("with sibling", true), ("solo", false)] {
        let key = RowKey::new(BS_TASK, label.as_bytes().to_vec());
        let mark = deletion(&key, d20);
        live.seed([
            (mark.key, mark.mark),
            seen_draft(&key, world("w1"), &deletion_history(d20, &[])).stamped(&d20),
        ]);
        let winner = version(&key, e25, label);
        let mut with = vec![];
        if has_sibling {
            with.push(version_beside_row(&key, &version(&key, c10, "stale")));
            with.push(clock(&key, e25, &[e25, c10]));
        }
        fresh.push(carried(&key, &winner, with));
        cases.push((key, winner));
    }
    let after = replace(&mut live, &v.carries[&mid("b")], &fresh, &BTreeSet::new());
    let units = units_for_peer(&after, &v.machines, &v.full(mid("c")), None);
    for (key, winner) in cases {
        assert!(
            !units
                .iter()
                .any(|u| matches!(u, Unit::DeleteMark(m) if m.marked().as_ref() == Some(&key)))
        );
        for unit in units
            .iter()
            .filter(|u| matches!(u,Unit::Row(c) if c.key == key))
        {
            assert_eq!(peer.take(&v, mid("b"), unit).unwrap().0, Outcome::Applied);
        }
        for view in [&after, &peer.view()] {
            assert_solo(view, &key, Some(&winner));
            assert!(view.get(&mark_key_in(TABLE_DELETE_MARK, &key)).is_none());
        }
    }
}

#[test]
fn fresh_erase_excludes_payload_and_delete_history_even_without_a_local_row() {
    let (c10, a15, d20) = (written("c", 10), written("a", 15), written("d", 20));
    for with_payload in [true, false] {
        let mut live = copy_with_both_stand("b");
        let key = RowKey::new(BS_TASK, vec![with_payload as u8]);
        let clock =
            seen_draft(&key, world("w1"), &deletion_history(d20, &[a15, c10])).stamped(&d20);
        let stale = if with_payload {
            let with = vec![
                version_beside_row(&key, &version(&key, c10, "sibling")),
                clock,
            ];
            carried(&key, &version(&key, a15, "target"), with)
        } else {
            let d = deletion(&key, d20);
            Unit::DeleteMark(MarkUnit::with_beside(d.key, d.mark, vec![clock]))
        };
        let fresh = [
            Unit::EraseMark(erased(&key, world("w1"), written("a", 30))),
            stale,
        ];
        let after = replace(
            &mut live,
            &Carriage::whole_vault(),
            &fresh,
            &BTreeSet::new(),
        );
        assert!(matches!(
            after.get(&mark_key_of(&key)).and_then(|r| r.read::<Mark>()),
            Some(Mark::Erased { .. })
        ));
        assert_solo(&after, &key, None);
        assert!(after.get(&mark_key_in(TABLE_DELETE_MARK, &key)).is_none());
    }
}
