//! An earlier refusal cannot discard a later ask that arrived before its work row.

use super::*;

fn refuse(a: &mut Bench, work: WorkId, claim_at: u64, not_before: Moment) {
    let try_id = a.work(work).open_try().unwrap();
    let holder = worker(ma(), "boot 1");
    a.claim(try_id, holder, claim_at);
    a.start(try_id, holder, claim_at + 1);
    let now = claim_at + 2;
    let refused = PackTryEnd::Refused { word: Name::new("feed.busy"), not_before };
    a.apply(pack_try_ended(&a.view(), &a.here(now), work, a.tr(try_id).reference(), &holder, refused), now);
}

#[test]
fn the_queued_row_of_an_ask_again_is_not_taken_away_by_an_older_failed_copy() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let (pack, kind) = (Name::new("feed"), Name::new("feed.step"));
    let step = |bytes: &'static [u8]| pack_step(&pack, &kind, b"account-7", bytes);
    let work = pack_work_id(&pack, &kind, b"account-7");
    a.apply(enqueue_pack_work(&a.view(), &a.here(0), step(b"first"), LEASE), 0);
    assert!(read_pack_work(&a.view(), work).is_some());
    refuse(&mut a, work, 1, Moment(50));
    carry(&a, &mut b, work, 4);
    a.apply(enqueue_pack_work(&a.view(), &a.here(60), step(b"second"), LEASE), 60);
    let renewed = Executor { machine: ma(), fence: 1, lease_end: Moment(60 + LEASE) };
    assert_eq!(a.work(work).executor(), Some(renewed));
    carry_queued(&a, &mut b, work, 61);
    assert!(pack_work_left_behind(&b.view(), work).is_none(), "the copy here is older than the ask");
    carry(&a, &mut b, work, 62);
    assert!(pack_work_left_behind(&b.view(), work).is_none(), "the asked-for try is open");
    refuse(&mut a, work, 63, Moment(500));
    carry(&a, &mut b, work, 66);
    b.try_apply(pack_work_left_behind(&b.view(), work).unwrap(), 67).unwrap();
    assert!(pack_work_queued(&b.view()).is_empty());
}
