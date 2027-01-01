use super::*;
use crate::copies::rows::{TABLE_RETAINED, WhyRetained, retained_rows};
use crate::copies::{BringIn, approve_retained, bring_in, drop_retained};
use crate::tests::Owner;
use core_rows::store::FromOwnArchive;

const RETAINED: Name = Name::new("finance.retained_both");

fn keys(key: &RowKey) -> [RowKey; 3] {
    [key.clone(), lineage_key(key), holders_key(key)]
}

// HOLD-6. The stale delete predates both surviving versions. It still excludes
// Carol's older write. The erase on the other key must outlive the import.
#[test]
fn owner_bring_in_sanitizes_and_retains_both_stand_retained_not_live_rows() {
    let mut retained = KindDecl::new(RETAINED, RETAINED, Shape::Table).both_stand();
    retained.from_own_archive = FromOwnArchive::RetainedNotLive;
    let kinds_reg = crate::tests::registered(
        true,
        [
            ("schedule", core_schedule::kinds()),
            ("grant", core_grant::kinds()),
            ("notes", pack_kinds()),
            (
                "tasks",
                vec![KindDecl::new(BS_TASK, BS_TASK, Shape::Table).both_stand()],
            ),
            ("finance", vec![retained]),
        ],
    );
    let kept = RowKey::new(RETAINED, b"kept".to_vec());
    let erased = RowKey::new(RETAINED, b"erased".to_vec());
    let c = stamp_of("c", "carol", 10, "excluded");
    let a = stamp_of("a", "alice", 15, "erased");
    let d = stamp_of("d", "dave", 20, "delete");
    let b = stamp_of("b", "bob", 22, "beside");
    let e = stamp_of("e", "eve", 25, "kept");
    let f = stamp_of("f", "frank", 30, "concurrent");
    let mut src = Copy::with_kinds("arch-src", kinds_reg.clone());
    let kinds = src.declared_kinds();
    let owner = Owner::root(&mut src);
    let mark = deletion(&kept, d);
    let erase = super::erased(&erased, world("w1"), d);
    let (beside, bob) = version_beside_row(&kept, &version(&kept, b, "kept-beside-b22"));
    let eve = version(&kept, e, "kept-live-e25");
    let (old, stale) = version_beside_row(&kept, &version(&kept, c, "too old"));
    let other = version_beside_row(&erased, &version(&erased, c, "too old"));
    for ((key, row), holder, sealed) in [
        ((old, stale), "carol", None),
        (other, "carol", None),
        (
            (erased.clone(), version(&erased, a, "erased-a15")),
            "carol",
            None,
        ),
        ((beside.clone(), bob), "bob", None),
        (
            (kept.clone(), eve.clone()),
            "eve",
            Some(SealCause::SourceRedacted),
        ),
    ] {
        let lin = Lineage {
            sealed,
            ..Default::default()
        };
        src.seed([
            lineage(&key, row.stamp, &lin),
            held_by(&key, row.stamp, holder),
            (key, row),
        ]);
    }
    src.seed([
        clock(&erased, a, &[a, c]),
        clock(&kept, e, &[e, b, c]),
        (mark.key.clone(), mark.mark),
        (erase.key.clone(), erase.mark),
    ]);

    let (archive, signer) = owner.export(&src, &kinds, 40);
    let owners = BTreeSet::from([signer]);
    let cx = BringIn {
        kinds: &kinds,
        owner_keys: &owners,
        now: Moment(45),
        by: id("owner"),
    };
    let check_filtered = |view: &dyn View| {
        assert_absent(view, &side(&kept, c));
        assert_absent(view, &side(&erased, c));
        assert_absent(view, &erased);
        assert!(view.get(&seen_key(&erased)).is_none());
        assert!(view.get(&mark.key).is_none());
        assert!(matches!(
            view.get(&erase.key).and_then(|row| row.read::<Mark>()),
            Some(Mark::Erased { .. })
        ));
    };
    let check_unapproved = |view: &dyn View| {
        check_filtered(view);
        assert_absent(view, &kept);
        assert_absent(view, &beside);
        assert!(view.get(&seen_key(&kept)).is_none());
        assert!(read_beside(view, &kept).is_empty());
    };
    enum Decision {
        Drop,
        Approve,
        Merge,
    }
    for (name, decision) in [
        ("drop-dst", Decision::Drop),
        ("approve-empty", Decision::Approve),
        ("approve-merge", Decision::Merge),
    ] {
        let mut dst = Copy::with_kinds(name, kinds_reg.clone());
        let brought = bring_in(&dst.view(), &archive, &cx).unwrap();
        assert!(brought.report.own);
        let batch = brought.report.brought_back;
        let stamp = stamp_of(name, "owner", 45, "bring");
        dst.handle.apply(brought.into_change(&stamp)).unwrap();

        let mid = dst.view();
        check_unapproved(&mid);
        let rows = retained_rows(&mid, batch);
        let expected: BTreeSet<_> = keys(&kept)
            .into_iter()
            .chain(keys(&beside))
            .chain([seen_key(&kept)])
            .collect();
        assert_eq!(rows.len(), expected.len());
        assert_eq!(
            rows.iter()
                .map(|(_, r)| r.key.clone())
                .collect::<BTreeSet<_>>(),
            expected
        );
        for (_, r) in rows {
            assert_eq!(r.why, WhyRetained::KindRetainedNotLive);
            if r.key == seen_key(&kept) {
                let stored = Row::new(r.kind, r.place, r.stamp, r.body);
                assert_eq!(
                    stored.read_in_form::<VersionsSeen>().unwrap(),
                    history(&[e, b])
                );
            }
        }

        let stamp = stamp_of(name, "owner", 46, "decide");
        let concurrent = matches!(decision, Decision::Merge);
        let frank = version(&kept, f, "concurrent-live-f30");
        if concurrent {
            dst.seed([(kept.clone(), frank.clone())]);
        }
        let change = match decision {
            Decision::Drop => {
                Change::from_batch(drop_retained(&dst.view(), batch).unwrap(), &stamp)
            }
            _ => approve_retained(&dst.view(), batch, &kinds)
                .unwrap()
                .into_change(&stamp),
        };
        dst.handle.apply(change).unwrap();
        let after = dst.view();
        assert!(after.scan(&TABLE_RETAINED, b"").is_empty());
        if matches!(decision, Decision::Drop) {
            check_unapproved(&after);
            continue;
        }
        check_filtered(&after);
        let winner = after.get(&kept).unwrap();
        let expected = if concurrent { &frank } else { &eve };
        assert_eq!(&winner, expected);
        let siblings = read_beside(&after, &kept);
        assert_eq!(siblings.len(), 1 + usize::from(concurrent));
        let eve_key = if concurrent {
            side(&kept, e)
        } else {
            kept.clone()
        };
        for (key, stamp, sealed) in [
            (&beside, b, None),
            (&eve_key, e, Some(SealCause::SourceRedacted)),
        ] {
            if key != &kept {
                assert!(
                    siblings
                        .iter()
                        .any(|(k, _, r)| k == key && r.stamp == stamp)
                );
            }
            let owners = after
                .get(&holders_key(key))
                .unwrap()
                .body::<Holders>()
                .unwrap();
            assert_eq!(owners.named, [Holder::Person(stamp.who)]);
            assert_eq!(lineage_of(&after, key).unwrap().sealed, sealed);
        }
        let expected = if concurrent {
            history(&[e, b, f])
        } else {
            history(&[e, b])
        };
        assert_eq!(read_seen(&after, &kept), Some(expected));
    }
}
