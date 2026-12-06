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

#[test]
fn an_erase_of_the_row_takes_the_input_of_ended_work_about_it_ends_open_work_and_leaves_other_rows_whole() {
    let mut a = Bench::a();
    a.apply(enqueue_pack_work_about(&a.view(), &a.here(0), step(b"ended"), &[about(1)], LEASE), 0);
    a.apply(enqueue_pack_work_about(&a.view(), &a.here(0), step(b"open"), &[about(1)], LEASE), 0);
    a.apply(enqueue_pack_work_about(&a.view(), &a.here(0), step(b"other"), &[about(2)], LEASE), 0);
    // Each try lands and asks for more; the kind is not taken again, so the work ends and keeps its row.
    for key in [&b"ended"[..], b"other"] {
        let work = pack_work_id(&PACK, &STEP, key);
        let (try_id, holder) = (a.work(work).latest().expect("try 1").id, worker(ma(), "boot 1"));
        a.claim(try_id, holder, 1);
        a.start(try_id, holder, 2);
        let more = PackTryEnd::TryAgain { not_before: Moment(50), left: b"page 2".to_vec() };
        a.apply(pack_try_ended(&a.view(), &a.here(3), work, a.tr(try_id).reference(), &holder, more), 3);
    }
    a.apply(pack_work_erased(&a.view(), &a.here(4), &[about(1)]), 4);
    let rows = pack_work_queued(&a.view()).into_iter().map(|(work, _, row)| (work, (row.key().to_vec(), row.bytes().to_vec(), row.left().map(<[u8]>::to_vec)))).collect::<BTreeMap<_, _>>();
    assert_eq!(rows[&pack_work_id(&PACK, &STEP, b"ended")], (vec![], vec![], None), "nothing of the input stays");
    let open = pack_work_id(&PACK, &STEP, b"open");
    assert!(!rows.contains_key(&open) && a.work(open).outcome() == Some(&WorkOutcome::Cancelled), "open work is over, its queued row gone");
    assert_eq!(rows[&pack_work_id(&PACK, &STEP, b"other")].2, Some(b"page 2".to_vec()), "work about another row is untouched");
    assert!(pack_work_erased(&a.view(), &a.here(5), &[about(1)]).unwrap().is_empty(), "a second erase writes nothing");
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

#[test]
fn a_machine_that_holds_no_row_of_the_work_marks_its_queued_row_bare_and_the_next_try_ends_it() {
    let (mut a, mut c) = (Bench::a(), Bench::b());
    let (work, queued) = enqueued_on_a(&mut a);
    c.try_apply(Batch::new().put(queued), 1).unwrap();
    let marked = pack_work_erased(&c.view(), &c.here(2), &[about(1)]).unwrap();
    let draft = marked.wants.iter().find_map(|want| match want {
        Want::Put(draft) if draft.key.table == TABLE_PACK_WORK => Some(draft.clone()),
        _ => None,
    });
    c.apply(Ok(marked), 2);
    let row = read_pack_work(&c.view(), work).expect("the marked row stands");
    assert!(row.erased() && row.key().is_empty() && row.bytes().is_empty() && row.left().is_none(), "the mark holds nothing of the input");
    // The marked row arrives at the executor: its next try ends the work before the entry is handed anything.
    a.try_apply(Batch::new().put(draft.expect("the mark is written")), 3).unwrap();
    let here = read_pack_work(&a.view(), work).expect("the marked row arrived");
    assert!(here.erased() && here.bytes().is_empty());
    a.apply(pack_work_ended(&a.view(), &a.here(4), work), 4);
    assert!(read_pack_work(&a.view(), work).is_none() && a.work(work).outcome() == Some(&WorkOutcome::Cancelled));
}
