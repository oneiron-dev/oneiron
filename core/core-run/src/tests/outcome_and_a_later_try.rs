//! Audit M23: an outcome follows the try it was written after. One that a person may clear (failed, written off)
//! is outranked by a later try when two copies of the work's row settle; a cancel and a done are never lost.

use super::*;

// Loss guarded: a clock-ahead older copy wins and a third try runs beside the second.
#[test]
fn a_copy_that_knows_a_later_try_stands_under_an_earlier_stamp() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let work = WorkId::of(&[b"w"]);
    let t1 = a.running(new_work("w", effect()), 0);
    let holder = worker(ma(), "boot 1");
    a.apply(
        end(
            &a.view(),
            &a.here(1),
            a.tr(t1).reference(),
            &holder,
            EndHow::Failed {
                cause: Name::new("test.refused"),
            },
        ),
        1,
    );
    carry(&a, &mut b, work, 50);
    let (t2, batch) = next_try(&a.view(), &a.here(3), work, Asker::Person(id("ann"))).unwrap();
    a.apply(Ok(batch), 3);
    let (row_a, row_b) = (
        a.view().get(&work_key(work)).unwrap(),
        b.view().get(&work_key(work)).unwrap(),
    );
    assert!(
        row_b.stamp.when > row_a.stamp.when,
        "the older copy is stamped later"
    );
    for settled in [
        settle(&row_b, &row_a, Moment(60)).unwrap(),
        settle(&row_a, &row_b, Moment(60)).unwrap(),
    ] {
        assert_eq!(
            (
                settled.outcome(),
                settled.open_try(),
                settled.latest().map(|latest| latest.number)
            ),
            (None, Some(t2), Some(2))
        );
    }
}
