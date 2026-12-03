//! Need MQ-N2 (an erase leaves nothing of the row): a pack's work that names the row it is about, once ended,
//! keeps no key, bytes or left-over of its input in Run's index after that row's erase; it stays a bare fact.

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
fn an_erase_of_the_row_takes_the_input_of_ended_work_about_it_and_leaves_open_work_and_other_rows_whole() {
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
    a.apply(pack_work_erased(&a.view(), &[about(1)]), 4);
    let rows = pack_work_queued(&a.view()).into_iter().map(|(work, _, row)| (work, (row.key().to_vec(), row.bytes().to_vec(), row.left().map(<[u8]>::to_vec)))).collect::<BTreeMap<_, _>>();
    assert_eq!(rows[&pack_work_id(&PACK, &STEP, b"ended")], (vec![], vec![], None), "nothing of the input stays");
    assert_eq!(rows[&pack_work_id(&PACK, &STEP, b"open")].1, b"repository 1", "open work keeps what its next try is handed");
    assert_eq!(rows[&pack_work_id(&PACK, &STEP, b"other")].2, Some(b"page 2".to_vec()), "work about another row is untouched");
    assert!(pack_work_erased(&a.view(), &[about(1)]).unwrap().is_empty(), "a second erase writes nothing");
}

#[test]
fn open_work_about_an_erased_row_keeps_nothing_of_its_input_once_it_ends() {
    let mut a = Bench::a();
    a.apply(enqueue_pack_work_about(&a.view(), &a.here(0), step(b"open"), &[about(1)], LEASE), 0);
    let work = pack_work_id(&PACK, &STEP, b"open");
    a.apply(pack_work_erased(&a.view(), &[about(1)]), 1);
    let row = read_pack_work(&a.view(), work).expect("open work keeps its row");
    assert_eq!(row.bytes(), b"repository 1", "its next try is handed its bytes");
    assert!(pack_work_erased(&a.view(), &[about(1)]).unwrap().is_empty(), "the mark names no row: a second erase writes nothing");
    // The try lands and asks for more; the kind is not taken again, so the work ends and keeps its row.
    let (try_id, holder) = (a.work(work).latest().expect("try 1").id, worker(ma(), "boot 1"));
    a.claim(try_id, holder, 2);
    a.start(try_id, holder, 3);
    let more = PackTryEnd::TryAgain { not_before: Moment(50), left: b"page 2".to_vec() };
    a.apply(pack_try_ended(&a.view(), &a.here(4), work, a.tr(try_id).reference(), &holder, more), 4);
    let row = read_pack_work(&a.view(), work).expect("work not safe to repeat keeps its row");
    assert_eq!((row.key(), row.bytes(), row.left()), (&b""[..], &b""[..], None), "nothing of the input stays once it ends");
    assert!(pack_work_left_behind(&a.view(), work).is_none(), "nothing is left to take on the arrival of its end");
}
