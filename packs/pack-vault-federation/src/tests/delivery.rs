use crate::delivery_ledger::*;
use core_pack_api::base::fingerprint::Id;
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

fn delivery(n: u8, pact: u8, epoch: u64, place: u8) -> Delivery<u8, Id, u8> {
    let id = Id::of(super::TEST, &[&[n]]);
    Delivery {
        pact: [pact; 32],
        epoch,
        place,
        ..super::delivered(id, 9)
    }
}

type Index = BTreeMap<Vec<u8>, Delivery<u8, Id, u8>>;

fn insert(index: &mut Index, d: Delivery<u8, Id, u8>) {
    let key = delivery_row_key_bytes(&d.pact, d.epoch, d.record);
    assert_eq!(key.len(), 73);
    assert_eq!(&key[..32], &d.pact);
    assert_eq!(&key[32..40], &d.epoch.to_be_bytes());
    assert_eq!(&key[40..], &d.record.to_stored());
    index.insert(key, d);
}

#[test]
fn indexed_ranges_respect_pact_epoch_and_optional_places() {
    let rows = [
        delivery(1, 0, 0, 10),
        delivery(2, 1, 0, 10),
        delivery(3, 1, 1, 10),
        delivery(4, 1, 2, 11),
        delivery(5, 1, 3, 10),
        delivery(6, 1, u64::MAX, 10),
        delivery(7, 2, 1, 10),
        delivery(8, 255, 0, 12),
    ];
    let records = |n: &[usize]| {
        n.iter()
            .map(|i| rows[*i - 1].record)
            .collect::<BTreeSet<_>>()
    };
    let matching =
        |end, places: Option<BTreeSet<_>>| covered_records(&rows, &[1; 32], end, places.as_ref());
    assert_eq!(matching(2, None), records(&[2, 3, 4]));
    assert_eq!(matching(3, Some([10].into())), records(&[2, 3, 5]));
    assert!(matching(3, Some(BTreeSet::new())).is_empty());

    let mut index = Index::new();
    for d in rows.iter().cloned() {
        insert(&mut index, d);
    }
    for pact in [[0; 32], [1; 32], [2; 32], [255; 32]] {
        for end in [0, 1, 2, 3, u64::MAX] {
            for at in [
                None,
                Some([10].into()),
                Some([10, 11].into()),
                Some(BTreeSet::new()),
            ] {
                let got = covered_records_indexed(&index, &pact, end, at.as_ref());
                assert_eq!(got, covered_records(&rows, &pact, end, at.as_ref()));
            }
        }
    }
    // Out-of-range keys carry in-range payloads to catch a full scan.
    for (n, pact, end) in [(90, 2, 1), (91, 1, 3)] {
        let d = delivery(n, 1, 1, 10);
        index.insert(delivery_row_key_bytes(&[pact; 32], end, d.record), d);
    }
    assert_eq!(
        covered_records_indexed(&index, &[1; 32], 2, None),
        records(&[2, 3, 4])
    );
}

#[test]
fn the_digest_binds_the_exact_committed_row() {
    let bytes = b"canonical-fed-delivered-row-v1";
    let mut d = delivery(10, 1, 1, 10);
    d.digest = committed_row_digest(bytes);
    assert_eq!(
        &d.digest,
        Id::of(PURPOSE_DELIVERED_ROW_DIGEST, &[bytes]).as_bytes()
    );
    assert!(verify_delivery_digest(&d, bytes));
    let mut altered = *bytes;
    altered[0] ^= 1;
    assert!(!verify_delivery_digest(&d, &altered));
    assert!(!verify_delivery_digest(&d, b""));
    for i in 0..d.digest.len() {
        d.digest[i] ^= 0x80;
        assert!(!verify_delivery_digest(&d, bytes));
        d.digest[i] ^= 0x80;
    }
    d.digest.fill(0);
    assert!(!verify_delivery_digest(&d, bytes));
}

fn epoch() -> impl Strategy<Value = u64> {
    prop_oneof![0u64..6, Just(u64::MAX)]
}

proptest! {
    #[test]
    fn covered_records_indexed_matches_covered_records(
        rows in prop::collection::vec((0u8..3, epoch(), 0u8..4, 0u8..10), 0..24),
        query in 0u8..3,
        cutoff in epoch(),
        places in prop::option::of(prop::collection::btree_set(0u8..4, 0..4)),
    ) {
        let mut index = Index::new();
        for (pact, epoch, place, record) in rows {
            insert(&mut index, delivery(record, pact, epoch, place));
        }
        let pact = [query; 32];
        let ledger: Vec<_> = index.values().cloned().collect();
        let expected = covered_records(&ledger, &pact, cutoff, places.as_ref());
        prop_assert_eq!(covered_records_indexed(&index, &pact, cutoff, places.as_ref()), expected);
    }
}
