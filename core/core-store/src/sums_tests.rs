//! In-memory word sums must follow the same writes live, from an image and on replay.
use crate::sums::Mark;
use crate::tests::*;
use crate::{Batch, Draft, RowKey, View};
use core_base::fingerprint::Id;
use core_rows::scope::Moment;
use core_rows::words::{TABLE_DOCUMENT, TABLE_POSTING};
use core_secret::FileKey;
use proofs_harness::proptest::prelude::*;
use std::collections::BTreeMap;
use std::sync::Arc;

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
    let doc = RowKey::new(TABLE_DOCUMENT, row.key.clone());
    if n == 0 {
        return Batch::new().delete(doc).delete(posting);
    }
    let seen = Mark::Seen {
        place: other_place(),
        written: Moment(k.into()),
        level: 1,
    };
    let of = (row, place(), Moment(n.into()), 0u8, vec![seen]);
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

#[test]
fn overwrites_and_deletes_match_reopen_and_replay() {
    let fk = Arc::new(FileKey::generate());
    for disk in disks() {
        let dir = tempfile::tempdir().unwrap();
        {
            let (store, mut writer) = disk.open(dir.path(), &fk);
            commit(&mut writer, update(0, 3).and(update(1, 5)));
            let before = store.snapshot();
            writer.compact().unwrap();
            commit(&mut writer, update(0, 7).and(update(1, 0)));
            check(&before, 2, 8);
            check(&store.snapshot(), 1, 7);
        }
        {
            let (store, mut writer) = disk.open(dir.path(), &fk);
            check(&store.snapshot(), 1, 7);
            writer.compact().unwrap();
        }
        let (store, _) = disk.open(dir.path(), &fk);
        check(&store.snapshot(), 1, 7);
    }
}
