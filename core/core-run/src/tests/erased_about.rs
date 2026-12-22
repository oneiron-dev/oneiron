//! Need MQ-N2 (an erase leaves nothing of the row): a pack's work that names the row it is about, once ended,
//! keeps no key, bytes or left-over of its input in Run's index after that row's erase; it stays a bare fact.
//! Open work about it is not tried again: the erase ends it, and its entry is never handed that input again.

use super::*;

static PACK: Name = Name::new("queue");
static STEP: Name = Name::new("queue.step");

fn about(n: u8) -> RowKey {
    RowKey::by_id(Name::new("queue.repository"), id(&format!("repository {n}")))
}

fn step<'a>(key: &'a [u8]) -> NewPackWork<'a> {
    NewPackWork {
        pack: &PACK,
        kind: &STEP,
        may_be_taken_again: false,
        tried_again_on: &[],
        key,
        bytes: b"repository 1",
        place: place(),
        started_under: StartedUnder { act: id("write"), grant: None },
        asker: Some(Asker::Person(id("a person"))),
        started_by: None,
    }
}

/// Enqueued on machine A about `about(1)`; gives the work and the queued row's draft, as another machine gets it.
fn enqueued_on_a(a: &mut Bench) -> (WorkId, Draft) {
    let batch = enqueue_pack_work_about(&a.view(), &a.here(0), step(b"open"), &[about(1)], LEASE).unwrap();
    let queued = batch.wants.iter().find_map(|want| match want {
        Want::Put(draft) if draft.key.table == TABLE_PACK_WORK => Some(draft.clone()),
        _ => None,
    });
    a.apply(Ok(batch), 0);
    (pack_work_id(&PACK, &STEP, b"open"), queued.expect("the enqueue puts the queued row"))
}

#[test]
fn open_work_about_a_row_erased_on_another_machine_is_over_there_and_here_and_never_tried_again() {
    let (mut a, mut b) = (Bench::a(), Bench::b());
    let (work, queued) = enqueued_on_a(&mut a);
    b.try_apply(Batch::new().put(queued), 1).unwrap();
    carry(&a, &mut b, work, 1);
    b.apply(pack_work_erased(&b.view(), &b.here(2), &[about(1)]), 2);
    assert!(read_pack_work(&b.view(), work).is_none(), "the erase's commit deletes the queued row where it reaches it");
    carry(&b, &mut a, work, 3);
    a.apply(pack_work_left_behind(&a.view(), work).ok_or_else(|| Refusal::new(words::NO_SUCH_WORK, "nothing left behind")), 4);
    assert!(read_pack_work(&a.view(), work).is_none(), "the executor keeps no key, bytes or left of it");
    assert_eq!(a.work(work).outcome(), Some(&WorkOutcome::Cancelled), "over as a give-up is");
    assert!(next_try(&a.view(), &a.here(5), work, Asker::Core).is_err(), "no next try follows");
    assert!(enqueue_pack_work_about(&a.view(), &a.here(6), step(b"open"), &[about(1)], LEASE).unwrap().is_empty(), "an enqueue again makes nothing");
}
