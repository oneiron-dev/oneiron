//! Audit M33 (need G4): work of a pack's own whose entry is refused once with a word its kind does not list. The
//! core makes no next try of it (RN-5: a person asks again), so it must leave nothing behind in the index of
//! queued work, on any machine, and the same kind and key enqueued again must be that ask.

use super::*;

static PACK: Name = Name::new("feed");
static STEP: Name = Name::new("feed.step");

/// An enqueue by a body's own answer in the act "write" of a person.
fn step<'a>(bytes: &'a [u8], taken_again_on: &'a [Name]) -> NewPackWork<'a> {
    NewPackWork {
        pack: &PACK,
        kind: &STEP,
        may_be_taken_again: !taken_again_on.is_empty(),
        tried_again_on: taken_again_on,
        key: b"account-7",
        bytes,
        place: place(),
        started_under: StartedUnder { act: id("write"), grant: None },
        asker: Some(Asker::Person(id("a person"))),
        started_by: None,
    }
}

/// Enqueued, claimed, started and refused with `word` on machine A; gives the work and the queued row's draft.
fn refused_once(a: &mut Bench, taken_again_on: &[Name], word: &'static str) -> (WorkId, Draft) {
    let batch = enqueue_pack_work(&a.view(), &a.here(0), step(b"first", taken_again_on), LEASE).unwrap();
    let queued = batch.wants.iter().find_map(|want| match want {
        Want::Put(draft) if draft.key.table == TABLE_PACK_WORK => Some(draft.clone()),
        _ => None,
    });
    a.apply(Ok(batch), 0);
    let work = pack_work_id(&PACK, &STEP, b"account-7");
    let try_id = a.work(work).latest().expect("try 1").id;
    let holder = worker(ma(), "boot 1");
    a.claim(try_id, holder, 1);
    a.start(try_id, holder, 2);
    let refused = PackTryEnd::Refused { word: Name::new(word), not_before: Moment(50) };
    a.apply(pack_try_ended(&a.view(), &a.here(3), work, a.tr(try_id).reference(), &holder, refused), 3);
    (work, queued.expect("the enqueue puts the queued row"))
}

/// A machine that holds an OLDER copy of the work's row, which says "failed", and gets the queued row of a later
/// ask before the work's new row: the failure the ask came after does not take that queued row away there (a
/// delete of it would not travel back). The failure of the asked-for try itself does.
#[test]
fn the_queued_row_of_an_ask_again_is_not_taken_away_by_an_older_failed_copy() {
    let mut a = Bench::a();
    let (work, _) = refused_once(&mut a, &[], "feed.busy");
    let mut b = Bench::b();
    carry(&a, &mut b, work, 4);
    a.apply(enqueue_pack_work(&a.view(), &a.here(60), step(b"second", &[]), LEASE), 60);
    let key = RowKey::by_id(TABLE_PACK_WORK, work.0);
    let asked = a.view().get(&key).expect("the ask queued the work");
    let draft = Draft::in_form(key, KIND_PACK_WORK, asked.place, &asked.read_in_form::<PackWorkRow>().unwrap()).unwrap();
    b.try_apply(Batch::new().put(draft), 61).unwrap();
    assert!(pack_work_left_behind(&b.view(), work).is_none(), "the copy here is older than the ask");
    carry(&a, &mut b, work, 62);
    assert!(pack_work_left_behind(&b.view(), work).is_none(), "the asked-for try is open");
    // Try 2 is refused for good as well: that failure is the asked-for try's own, and the row leaves here too.
    let (try_id, holder) = (a.work(work).open_try().expect("try 2"), worker(ma(), "boot 1"));
    a.claim(try_id, holder, 63);
    a.start(try_id, holder, 64);
    let refused = PackTryEnd::Refused { word: Name::new("feed.busy"), not_before: Moment(500) };
    a.apply(pack_try_ended(&a.view(), &a.here(65), work, a.tr(try_id).reference(), &holder, refused), 65);
    carry(&a, &mut b, work, 66);
    b.apply(pack_work_left_behind(&b.view(), work).ok_or_else(|| Refusal::new(words::NO_SUCH_WORK, "nothing left behind")), 67);
    assert!(pack_work_queued(&b.view()).is_empty());
}
