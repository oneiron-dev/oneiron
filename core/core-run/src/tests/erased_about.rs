//! Erasing a row ends queued work about it on both machines.

use super::*;

#[test]
fn open_work_about_a_row_erased_on_another_machine_is_over_there_and_here_and_never_tried_again() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let about = [RowKey::by_id(Name::new("queue.repository"), id("repository 1"))];
    let (pack, kind) = (Name::new("queue"), Name::new("queue.step"));
    let step = || pack_step(&pack, &kind, b"open", b"repository 1");
    let work = pack_work_id(&pack, &kind, b"open");
    a.apply(enqueue_pack_work_about(&a.view(), &a.here(0), step(), &about, LEASE), 0);
    carry_queued(&a, &mut b, work, 1);
    carry(&a, &mut b, work, 1);
    b.apply(pack_work_erased(&b.view(), &b.here(2), &about), 2);
    assert!(read_pack_work(&b.view(), work).is_none(), "the erase's commit deletes the queued row where it reaches it");
    carry(&b, &mut a, work, 3);
    a.try_apply(pack_work_left_behind(&a.view(), work).unwrap(), 4).unwrap();
    assert!(read_pack_work(&a.view(), work).is_none(), "the executor keeps no key, bytes or left of it");
    assert_eq!(a.work(work).outcome(), Some(&WorkOutcome::Cancelled), "over as a give-up is");
    assert!(next_try(&a.view(), &a.here(5), work, Asker::Core).is_err(), "no next try follows");
    assert!(enqueue_pack_work_about(&a.view(), &a.here(6), step(), &about, LEASE).unwrap().is_empty(), "an enqueue again makes nothing");
}
