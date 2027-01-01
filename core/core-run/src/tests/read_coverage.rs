//! Read coverage (`read_coverage.rs`), the part of a served row, and the recheck of a Grant, on
//! one Store.

use super::*;
use proptest::prelude::*;

fn source(k: &[u8]) -> RowKey {
    RowKey::new(Name::new("memory.row"), k.to_vec())
}
fn shown(k: &[u8], version: &str, part: Option<(u64, u64)>) -> Served {
    Served { key: source(k), version: id(version), place: place(), part }
}
fn asked(k: &[u8], parts: Parts) -> Asked {
    Asked { source: source(k), version: id("v1"), parts }
}
fn serve(a: &mut Bench, t: TryId, rows: &[Served], now: u64) {
    a.apply(record_served(&a.view(), &a.here(now), a.tr(t).reference(), rows), now);
}
fn coverage(a: &Bench, k: &[u8]) -> Vec<(TryId, Parts, Parts)> {
    read_coverage_of(&a.view(), &source(k)).into_iter().map(|(t, row)| (t, row.asked, row.read)).collect()
}

#[test]
fn a_served_entry_written_before_the_part_existed_still_reads_and_a_whole_row_is_written_as_before() {
    #[derive(serde::Serialize, serde::Deserialize)]
    struct ServedBefore {
        key: RowKey,
        version: Id,
        place: Place,
    }
    let before = core_rows::form::encode(&ServedBefore { key: source(b"a"), version: id("v"), place: place() }).unwrap();
    assert_eq!(core_rows::form::decode::<Served>(&before), Ok(shown(b"a", "v", None)));
    assert_eq!(core_rows::form::encode(&shown(b"a", "v", None)).unwrap(), before);
    let part = core_rows::form::encode(&shown(b"a", "v", Some((3, 9)))).unwrap();
    assert_eq!(core_rows::form::decode::<Served>(&part), Ok(shown(b"a", "v", Some((3, 9)))));
}

proptest! {
    #[test]
    fn merged_ranges_hold_each_served_unit_exactly_once(
        spans in prop::collection::vec((0u64..32, 0u64..32), 0..24),
    ) {
        let (mut a, at, holder) = running_effect();
        let rows: Vec<_> = spans.iter().map(|&span| shown(b"text", "v1", Some(span))).collect();
        serve(&mut a, at.try_id, &rows, 1);
        let parts = vec![(5, 7), (2, 4), (0, 2), (6, 9), (3, 3), (12, 13)];
        let close = end(&a.view(), &a.here(2), at, &holder, EndHow::Done).unwrap();
        let requests = [asked(b"text", Some(parts))];
        a.apply(close_read(&a.view(), at.try_id, &requests, close), 2);
        let mut recorded = coverage(&a, b"text");
        prop_assert_eq!(recorded.len(), 1);
        let (t, requested, read) = recorded.pop().unwrap();
        prop_assert_eq!(t, at.try_id);
        prop_assert_eq!(requested, Some(vec![(0, 4), (5, 9), (12, 13)]));
        let read = read.unwrap();
        prop_assert!(read.iter().all(|&(lo, hi)| lo < hi && hi <= 32));
        prop_assert!(read.windows(2).all(|pair| pair[0].1 < pair[1].0));
        let expected: BTreeSet<_> = spans.into_iter().flat_map(|(lo, hi)| lo..hi).collect();
        let actual: Vec<_> = read.into_iter().flat_map(|(lo, hi)| lo..hi).collect();
        prop_assert_eq!(actual, expected.into_iter().collect::<Vec<_>>());
    }
}

#[test]
fn the_same_part_served_at_two_versions_is_two_witnesses_and_each_version_keeps_what_was_read_of_it() {
    let (mut a, at, holder) = running_effect();
    let t = at.try_id;
    serve(&mut a, t, &[shown(b"text", "v1", Some((0, 10))), shown(b"whole", "v1", None)], 1);
    serve(&mut a, t, &[shown(b"text", "v2", Some((0, 10))), shown(b"whole", "v2", None)], 2);
    assert_eq!(served(&a.view(), t).len(), 4, "the later version did not write over the earlier witness");
    let closing = end(&a.view(), &a.here(3), at, &holder, EndHow::Done);
    let ask = [asked(b"text", Some(vec![(0, 10)])), asked(b"whole", None)];
    a.apply(close_read(&a.view(), t, &ask, closing.unwrap()), 3);
    assert_eq!(coverage(&a, b"text"), vec![(t, Some(vec![(0, 10)]), Some(vec![(0, 10)]))], "v1 was read, though v2 came after");
    assert_eq!(coverage(&a, b"whole"), vec![(t, None, None)]);
}
