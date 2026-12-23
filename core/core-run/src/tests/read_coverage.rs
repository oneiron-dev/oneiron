//! Read coverage (`read_coverage.rs`), the part of a served row, and the recheck of a Grant, on
//! one Store.

use super::*;
use crate::read_coverage::merged;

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

/// Every unit that was served is counted once: the merged ranges are in order and do not touch.
#[test]
fn merged_ranges_hold_each_served_unit_exactly_once() {
    assert_eq!(merged(vec![(5, 7), (2, 4), (0, 2), (6, 9), (3, 3), (12, 13)]), [(0, 4), (5, 9), (12, 13)]);
}

#[test]
fn the_same_part_served_at_two_versions_is_two_witnesses_and_each_version_keeps_what_was_read_of_it() {
    let mut a = Bench::a();
    let t = a.running(new_work("w", effect()), 0);
    serve(&mut a, t, &[shown(b"text", "v1", Some((0, 10))), shown(b"whole", "v1", None)], 1);
    serve(&mut a, t, &[shown(b"text", "v2", Some((0, 10))), shown(b"whole", "v2", None)], 2);
    assert_eq!(served(&a.view(), t).len(), 4, "the later version did not write over the earlier witness");
    let closing = end(&a.view(), &a.here(3), a.tr(t).reference(), &worker(ma(), "boot 1"), EndHow::Done);
    let ask = [asked(b"text", Some(vec![(0, 10)])), asked(b"whole", None)];
    a.apply(close_read(&a.view(), t, &ask, closing.unwrap()), 3);
    assert_eq!(coverage(&a, b"text"), vec![(t, Some(vec![(0, 10)]), Some(vec![(0, 10)]))], "v1 was read, though v2 came after");
    assert_eq!(coverage(&a, b"whole"), vec![(t, None, None)]);
}
