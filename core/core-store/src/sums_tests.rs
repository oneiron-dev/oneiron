//! In-memory word sums must follow the same writes live, from an image and on replay.
use crate::word_rows::{Mark, encoded};
use crate::tests::*;
use crate::{Batch, Draft, RowKey, View};
use core_base::fingerprint::Id;
use core_rows::scope::Moment;
use core_rows::words::{TABLE_DOCUMENT, TABLE_POSTING, partition_key};
use proofs_harness::proptest::prelude::*;
use std::collections::BTreeMap;

fn term() -> Id {
    Id::of(P, &[b"word"])
}

fn update(k: u8, n: u32) -> Batch {
    let row = key(&k.to_string());
    let mut posting = term().to_stored().to_vec();
    posting.extend(T.as_str().as_bytes());
    posting.push(0);
    posting.extend(&row.key);
    let posting = RowKey::new(TABLE_POSTING, posting);
    let seen = vec![Mark::Seen {
        place: other_place(),
        written: Moment(k.into()),
        level: 1,
    }];
    // The key Memory gives a word document: what its header says, then the row. Under another it reads as none.
    let sources = postcard::to_allocvec(&seen).unwrap();
    let mut doc = partition_key(&row.table, &place(), 0, Some(&sources));
    doc.extend(encoded(&row));
    let doc = RowKey::new(TABLE_DOCUMENT, doc);
    if n == 0 {
        return Batch::new().delete(doc).delete(posting);
    }
    let of = (row, place(), Moment(n.into()), 0u8, seen);
    let length = [n, 0, 1, 0];
    let frequency = [1u32, 0, 0, 0];
    Batch::new()
        .put(Draft::of(doc, TABLE_DOCUMENT, place(), &(&of, length)))
        .put(Draft::of(
            posting,
            TABLE_POSTING,
            place(),
            &(of, frequency, length),
        ))
}

fn check(view: &dyn View, documents: u64, length: u64) {
    let index = view.word_index().unwrap();
    let mut groups = index.facets();
    if documents == 0 {
        assert!(groups.next().is_none());
        return;
    }
    let (facet, counts) = groups.next().unwrap();
    assert!(
        groups.next().is_none(),
        "source moments do not split a facet"
    );
    assert_eq!(facet.sources, [(other_place(), 1)].into());
    assert_eq!(counts.corpus().documents, documents);
    assert_eq!(counts.corpus().length, [length, 0, documents, 0]);
    assert_eq!(counts.corpus().with, [documents, 0, documents, 0]);
    assert_eq!(counts.frequency(&term()), documents);
    let filed: usize = counts
        .runs(&term())
        .into_iter()
        .map(|r| r.rows.count())
        .sum();
    assert_eq!(filed as u64, documents);
}

proptest! {
    #[test]
    fn counts_follow_every_replacement(steps in prop::collection::vec((0u8..5, 0u32..6), 1..30)) {
        let (store, mut writer) = crate::Store::open_in_memory();
        let mut lengths = BTreeMap::new();
        for (k, n) in steps {
            commit(&mut writer, update(k, n));
            lengths.insert(k, n);
            let live = lengths.values().filter(|&&n| n != 0).count();
            check(&store.snapshot(), live as u64, lengths.values().copied().map(u64::from).sum());
        }
    }
}
