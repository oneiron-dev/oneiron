//! Read coverage (`read_coverage.rs`), the part of a served row, and the recheck of a Grant, on
//! one Store.

use super::*;
use crate::read_coverage::merged;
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

/// Old-fix property RN16: the Run seals the producers' observed read sets with the attempt and treats a missing or failed report as unknown, not empty or previously reported.
#[test]
fn the_commit_that_closes_a_try_writes_once_what_it_was_asked_to_read_and_what_its_view_served() {
    let mut a = Bench::a();
    let t = a.running(new_work("w", effect()), 0);
    // Three parts of the text at the version the plan names, one part at a later version, another row whole.
    serve(&mut a, t, &[shown(b"text", "v1", Some((0, 10))), shown(b"text", "v1", Some((40, 50)))], 1);
    serve(&mut a, t, &[shown(b"text", "v1", Some((10, 25))), shown(b"text", "v2", Some((25, 40))), shown(b"other", "v1", None)], 2);
    let ask = [asked(b"text", Some(vec![(30, 60), (0, 30)])), asked(b"other", None), asked(b"unseen", Some(vec![(0, 5)]))];
    let closing = end(&a.view(), &a.here(3), a.tr(t).reference(), &worker(ma(), "boot 1"), EndHow::Done).unwrap();
    let batch = close_read(&a.view(), t, &ask, closing).unwrap();
    let key = read_coverage_key(&source(b"text"), id("v1"), t);
    assert!(batch.expects.iter().any(|e| e.key == key && e.is == core_rows::store::Expected::Absent), "written once, never again");
    a.apply(Ok(batch), 3);
    assert_eq!(a.tr(t).closed_as(), Some(&ClosedAs::Ended(EndHow::Done)));
    // Asked is the pack's word, merged; read is what the view served of that version, each byte once.
    assert_eq!(coverage(&a, b"text"), vec![(t, Some(vec![(0, 60)]), Some(vec![(0, 25), (40, 50)]))]);
    assert_eq!(coverage(&a, b"other"), vec![(t, None, None)], "a row served whole is read whole");
    assert_eq!(coverage(&a, b"unseen"), vec![(t, Some(vec![(0, 5)]), Some(vec![]))], "asked and never served: nothing read");
    assert_eq!(coverage(&a, b"tex"), vec![], "a shorter key is another source");
    let row = a.view().get(&key).expect("the row is there");
    assert_eq!(row.kind, KIND_READ_COVERAGE);
    assert!(kinds().iter().any(|k| k.name == KIND_READ_COVERAGE && k.travels()), "it travels, as the work's row does");
    // The row outlives what it was summed from.
    let need = ServedNeed { sends_unfrozen: 0, replay_until: None };
    a.apply(drop_served(&a.view(), &a.here(4), t, need), 4);
    assert_eq!(served(&a.view(), t), vec![]);
    assert_eq!(coverage(&a, b"text").len(), 1);
}

/// Old-fix property RN16: the Run seals the producers' observed read sets with the attempt and treats a missing or failed report as unknown, not empty or previously reported.
#[test]
fn a_part_whose_served_entry_is_gone_is_not_read_and_a_try_that_lapsed_still_says_what_it_was_served() {
    let mut a = Bench::a();
    let t = a.running(new_work("w", retaken()), 0);
    serve(&mut a, t, &[shown(b"text", "v1", Some((0, 10))), shown(b"text", "v1", Some((10, 25)))], 1);
    // The record is a witness, not a claim: take one entry away and its part is no longer read.
    let gone = a
        .view()
        .scan(&TABLE_SERVED, &t.0.to_stored())
        .into_iter()
        .find(|(_, row)| row.read_in_form::<Served>().is_ok_and(|s| s.part == Some((10, 25))))
        .map(|(key, _)| RowKey::new(TABLE_SERVED, key))
        .expect("the entry of the second part");
    a.try_apply(Batch::new().delete(gone), 2).unwrap();
    let (next, closing) = lease_over(&a.view(), &a.here(LEASE + 1), t).unwrap();
    assert!(next.is_some(), "the kind may be taken again: the next try is ready");
    a.apply(close_read(&a.view(), t, &[asked(b"text", Some(vec![(0, 25)]))], closing), LEASE + 1);
    assert_eq!(a.tr(t).closed_as(), Some(&ClosedAs::Lapsed));
    assert_eq!(coverage(&a, b"text"), vec![(t, Some(vec![(0, 25)]), Some(vec![(0, 10)]))]);
}

#[test]
fn read_coverage_is_joined_only_to_a_batch_that_leaves_its_try_closed_and_nothing_asked_writes_no_row() {
    let mut a = Bench::a();
    let t = a.running(new_work("w", effect()), 0);
    let holder = worker(ma(), "boot 1");
    let renewal = renew(&a.view(), &a.here(1), a.tr(t).reference(), &holder, LEASE).unwrap();
    assert_eq!(word(close_read(&a.view(), t, &[asked(b"text", None)], renewal)), words::NOT_A_CLOSE);
    assert_eq!(word(close_read(&a.view(), t, &[asked(b"text", None)], Batch::new())), words::NOT_A_CLOSE);
    let closing = end(&a.view(), &a.here(2), a.tr(t).reference(), &holder, EndHow::Done).unwrap();
    assert_eq!(close_read(&a.view(), t, &[], closing.clone()), Ok(closing), "a try that reads no named source writes no row");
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

#[test]
fn rn_10_a_grant_taken_back_ends_a_claimed_try_and_a_running_try_and_a_grant_that_stands_changes_nothing() {
    let mut a = Bench::a();
    // A reserved job: claimed, not started.
    let claimed = a.enqueue(new_work("reserved", effect()), 0);
    a.claim(claimed, worker(ma(), "boot 1"), 0);
    assert_eq!(grant_rechecked(&a.view(), &a.here(1), claimed, true), Ok(Batch::new()));
    let batch = grant_rechecked(&a.view(), &a.here(1), claimed, false).unwrap();
    assert!(!batch.wants.iter().any(|w| matches!(w, Want::Owe { .. })), "nothing runs: no stop is asked for");
    a.apply(Ok(batch), 1);
    assert_eq!(a.tr(claimed).closed_as(), Some(&ClosedAs::Revoked));
    assert!(!a.tr(claimed).started(), "it never starts");
    assert_eq!(a.work(a.tr(claimed).work()).open_try(), None);
    // A running job: closed as revoked, a stop asked of its holder, and its result lands nowhere.
    let running = a.running(new_work("running", effect()), 2);
    assert_eq!(grant_rechecked(&a.view(), &a.here(3), running, true), Ok(Batch::new()));
    let batch = grant_rechecked(&a.view(), &a.here(3), running, false).unwrap();
    assert!(batch.wants.iter().any(|w| matches!(w, Want::Owe { work, .. } if *work == WORK_ASK_STOP)));
    a.apply(Ok(batch), 3);
    assert_eq!(a.tr(running).closed_as(), Some(&ClosedAs::Revoked));
    assert_eq!(result_lands(&a.tr(running), GrantNow::TakenBack), Ok(Landing::Nothing));
    assert_eq!(word(grant_rechecked(&a.view(), &a.here(4), running, false)), TRY_LIFE.go(TryState::Closed, TryMove::Stop, TryState::Closed).unwrap_err().word);
}

proptest! {
    /// Every unit that was served is counted once: the merged ranges are in order, do not touch,
    /// and hold exactly the units of the ranges they were made from.
    #[test]
    fn merged_ranges_hold_each_served_unit_exactly_once(ranges in proptest::collection::vec((0u64..64, 0u64..64), 0..12)) {
        let out = merged(ranges.clone());
        prop_assert!(out.iter().all(|(from, up_to)| from < up_to));
        prop_assert!(out.windows(2).all(|pair| pair[0].1 < pair[1].0));
        for unit in 0u64..64 {
            let inside = |set: &[(u64, u64)]| set.iter().any(|(from, up_to)| *from <= unit && unit < *up_to);
            prop_assert_eq!(inside(&out), inside(&ranges));
        }
    }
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

#[test]
fn read_coverage_is_refused_for_a_batch_whose_last_change_to_the_try_does_not_leave_it_closed() {
    let mut a = Bench::a();
    let t = a.running(new_work("w", effect()), 0);
    let ask = [asked(b"text", None)];
    let closing = end(&a.view(), &a.here(1), a.tr(t).reference(), &worker(ma(), "boot 1"), EndHow::Done).unwrap();
    // The close, and after it the try's row removed, or put again as it was (running): the Store keeps the last.
    let removed = closing.clone().delete(try_key(t));
    assert_eq!(word(close_read(&a.view(), t, &ask, removed)), words::NOT_A_CLOSE);
    let running_again = closing.clone().put(crate::rows::try_draft(place(), &a.tr(t)).unwrap());
    assert_eq!(word(close_read(&a.view(), t, &ask, running_again)), words::NOT_A_CLOSE);
    assert!(close_read(&a.view(), t, &ask, closing).is_ok());
}
