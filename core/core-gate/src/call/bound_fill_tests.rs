//! Old held calls without rows must retain their unwrapped stored variant.
//! A bound fill and a verb under it both carry ordered rows and exact revisions.
use crate::call::{FrozenOrigin, tests::id};
use crate::types::{CallId, Fill, OnTheWay, Origin};
use core_base::{fingerprint::Id, register::Name};
use core_pack_api::PortCall;
use core_rows::store::RowKey;
use proofs_harness::proptest::{collection::vec, test_runner::TestRunner};

fn row(n: u8) -> (RowKey, Id) {
    (
        RowKey::by_id(Name::new("memory.record"), id(&format!("row {n}"))),
        id(&format!("version {n}")),
    )
}

fn stored(filling: bool, depth: u8, bound: &[u8], read: &[u8]) -> FrozenOrigin {
    let outer = CallId::of(&[b"outer"]);
    let rows = |ns: &[u8]| ns.iter().copied().map(row).collect::<Vec<_>>();
    let fills = filling.then(|| Fill {
        line: PortCall::new(
            Name::new("board.platform"),
            Name::new("board.platform.send"),
        ),
        by_pack: Name::new("board"),
        by_verb: Name::new("board.send"),
        depth: 1,
        on_the_way: OnTheWay {
            asked: vec![],
            power: Name::new("board.send"),
            reach: core_grant::Reach::Vault,
        },
    });
    let origin = Origin::Nested {
        outer,
        chain: vec![],
        fills: fills.clone(),
        in_fill: depth,
        audience: vec![],
        bound: rows(bound),
        read: rows(read),
        carried: None,
        ordinal: 0,
    };
    let frozen = FrozenOrigin::freeze(&origin);
    let bytes = postcard::to_allocvec(&frozen).unwrap();
    let saved: FrozenOrigin = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(saved.outer(), Some(outer));
    for &n in bound.iter().chain(read) {
        assert!(saved.names_row(&row(n).0));
    }
    assert!(!saved.names_row(&row(255).0));
    let thawed = saved.thaw();
    let Origin::Nested {
        bound: actual,
        read: seen,
        fills: port,
        in_fill,
        ..
    } = &thawed
    else {
        panic!("lost nested origin")
    };
    assert_eq!((actual, seen), (&rows(bound), &rows(read)));
    assert_eq!((port, *in_fill), (&fills, depth));
    assert_eq!(FrozenOrigin::freeze(&thawed), frozen);
    saved
}

#[test]
fn held_fills_preserve_their_stored_shape() {
    assert!(matches!(
        stored(true, 0, &[], &[]),
        FrozenOrigin::Fills { .. }
    ));
    assert!(matches!(
        stored(false, 0, &[], &[]),
        FrozenOrigin::Nested { .. }
    ));
    let FrozenOrigin::BoundFill {
        row: key, revision, ..
    } = stored(true, 0, &[1], &[])
    else {
        panic!("expected bound fill")
    };
    assert_eq!((key, revision), row(1));
    let FrozenOrigin::BoundFill { fill, row: key, .. } = stored(false, 2, &[1, 2], &[]) else {
        panic!("expected two bindings")
    };
    assert_eq!(key, row(2).0);
    assert!(matches!(*fill, FrozenOrigin::BoundFill { row: inner, .. } if inner == row(1).0));
    let FrozenOrigin::ReadRows { act, rows } = stored(false, 0, &[2], &[1]) else {
        panic!("expected read rows")
    };
    assert_eq!(rows, [row(1)]);
    assert!(matches!(*act, FrozenOrigin::BoundFill { row: key, .. } if key == row(2).0));
}

#[test]
fn held_rows_round_trip_in_order_with_repetition() {
    let rows = vec(0u8..8, 0..8);
    TestRunner::default()
        .run(&(rows.clone(), rows, 0u8..6), |(bound, read, depth)| {
            stored(true, 0, &bound, &read);
            stored(false, depth, &bound, &read);
            Ok(())
        })
        .unwrap();
}
