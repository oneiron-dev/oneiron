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
/// The same key enqueued by a hook's call after the act `act`.
fn from_a_hook<'a>(bytes: &'a [u8], act: &str) -> NewPackWork<'a> {
    NewPackWork { started_under: StartedUnder { act: id(act), grant: None }, asker: None, ..step(bytes, &[]) }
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

#[test]
fn work_refused_with_an_unlisted_word_leaves_the_index_and_its_key_is_enqueued_again() {
    let mut a = Bench::a();
    let (work, queued) = refused_once(&mut a, &[], "feed.busy");
    assert_eq!(a.work(work).outcome(), Some(&WorkOutcome::Failed { cause: Name::new("feed.busy") }));
    assert!(pack_work_queued(&a.view()).is_empty(), "work the core does not try again leaves the index with its key and bytes");

    // Another machine holds the queued row and gets the work's row with its end: the queued row leaves there too.
    let mut b = Bench::b();
    b.try_apply(Batch::new().put(queued), 4).unwrap();
    carry(&a, &mut b, work, 4);
    b.apply(pack_work_left_behind(&b.view(), work).ok_or_else(|| Refusal::new(words::NO_SUCH_WORK, "nothing left behind")), 5);
    assert!(pack_work_queued(&b.view()).is_empty());

    // The same kind and key enqueued again, long after the executor's lease ran out: the ask makes try 2, ready,
    // and the index holds the work with the bytes of this ask.
    // A hook's enqueued call is no ask: it enqueues nothing while the key's work stands failed.
    let later = 10 * LEASE;
    assert!(enqueue_pack_work(&a.view(), &a.here(later), from_a_hook(b"hook", "an act a hook heard"), LEASE).unwrap().is_empty());
    // A body's own answer in the later act "retry" is: try 2 under the next fence (the tick's "take again"), recorded
    // under THAT act and its Grant, and not run before the moment the refused try named.
    let retry = NewPackWork { started_under: StartedUnder { act: id("retry"), grant: Some(id("grant 2")) }, ..step(b"second", &[]) };
    a.apply(enqueue_pack_work(&a.view(), &a.here(later), retry, LEASE), later);
    let row = a.work(work);
    let tr = a.tr(row.open_try().expect("a next try is open"));
    assert_eq!((row.outcome(), tr.number(), tr.state(), tr.fence()), (None, 2, TryState::Ready, 2));
    assert_eq!((tr.record().act, tr.record().grant, row.started_under().act), (id("retry"), Some(id("grant 2")), id("retry")), "the try of an ask names the act that asked");
    let listed = pack_work_queued(&a.view());
    assert_eq!(listed.iter().map(|(id, _, row)| (*id, row.bytes(), row.left(), row.not_before)).collect::<Vec<_>>(), [(work, &b"second"[..], None, Some(Moment(50)))]);
    // While that try is open the key enqueues nothing more: one piece of work.
    assert!(enqueue_pack_work(&a.view(), &a.here(later + 1), step(b"third", &[]), LEASE).unwrap().is_empty());
    // The executor's machine claims and starts it as any try.
    let holder = worker(ma(), "boot 1");
    a.claim(tr.id(), holder, later + 2);
    a.start(tr.id(), holder, later + 3);
    a.apply(pack_try_ended(&a.view(), &a.here(later + 4), work, a.tr(tr.id()).reference(), &holder, PackTryEnd::Done), later + 4);
    assert_eq!((a.work(work).outcome(), pack_work_queued(&a.view()).len()), (Some(&WorkOutcome::Done), 0));
    // Done work is not asked again: the key enqueues nothing.
    assert!(enqueue_pack_work(&a.view(), &a.here(later + 5), step(b"fourth", &[]), LEASE).unwrap().is_empty());
}

/// The twin: a word the kind lists is tried again by the core, so the work stays in the index with its wait, and
/// the same key enqueues nothing while it waits.
#[test]
fn work_refused_with_a_word_its_kind_lists_stays_queued_for_the_cores_next_try() {
    let mut a = Bench::a();
    let listed = [Name::new("feed.busy")];
    let (work, _) = refused_once(&mut a, &listed, "feed.busy");
    assert_eq!(a.work(work).outcome(), None);
    assert_eq!(pack_work_queued(&a.view()).iter().map(|(_, _, row)| row.not_before).collect::<Vec<_>>(), [Some(Moment(50))]);
    assert!(enqueue_pack_work(&a.view(), &a.here(4), step(b"second", &listed), LEASE).unwrap().is_empty());
    assert!(next_try(&a.view(), &a.here(4), work, Asker::Core).is_ok(), "the core makes the next try");
}

/// The other side of audit M33 (the second reading's HIGH line): a kind that is NOT taken again whose entry
/// answered "try again after". That try's batch LANDED, so the work is not safe to repeat: it keeps its queued row
/// with what the try left, on every machine, and its key enqueues nothing. A body's ask is NOT refused (the act that
/// carries it goes on): the batch is empty, and the reason is a value, `run.not_safe_to_repeat`.
#[test]
fn work_not_taken_again_whose_try_landed_and_asked_for_more_keeps_its_row_and_is_not_asked_again() {
    let mut a = Bench::a();
    let enqueued = enqueue_pack_work(&a.view(), &a.here(0), step(b"first", &[]), LEASE).unwrap();
    let queued = enqueued.wants.iter().find_map(|want| match want {
        Want::Put(draft) if draft.key.table == TABLE_PACK_WORK => Some(draft.clone()),
        _ => None,
    });
    a.apply(Ok(enqueued), 0);
    let work = pack_work_id(&PACK, &STEP, b"account-7");
    let (try_id, holder) = (a.work(work).latest().expect("try 1").id, worker(ma(), "boot 1"));
    a.claim(try_id, holder, 1);
    a.start(try_id, holder, 2);
    let more = PackTryEnd::TryAgain { not_before: Moment(50), left: b"page 2".to_vec() };
    a.apply(pack_try_ended(&a.view(), &a.here(3), work, a.tr(try_id).reference(), &holder, more), 3);
    assert_eq!(a.work(work).outcome(), Some(&WorkOutcome::Failed { cause: CAUSE_TRY_AGAIN }));
    let kept = |bench: &Bench| pack_work_queued(&bench.view()).iter().map(|(_, _, row)| (row.bytes().to_vec(), row.left().map(<[u8]>::to_vec))).collect::<Vec<_>>();
    assert_eq!(kept(&a), [(b"first".to_vec(), Some(b"page 2".to_vec()))], "what the landed try left stays");
    assert!(pack_work_left_behind(&a.view(), work).is_none());
    // Another machine that holds the queued row and gets the work's row keeps its row too.
    let mut b = Bench::b();
    b.try_apply(Batch::new().put(queued.expect("the enqueue puts the queued row")), 4).unwrap();
    carry(&a, &mut b, work, 4);
    assert!(pack_work_left_behind(&b.view(), work).is_none());
    // Nobody makes a next try: not the core, not a body's ask (an empty batch and the reason, here and there), not
    // a hook.
    let later = 10 * LEASE;
    assert_eq!(next_try(&a.view(), &a.here(4), work, Asker::Core).unwrap_err().word, words::NEEDS_A_PERSON);
    for bench in [&a, &b] {
        assert!(enqueue_pack_work(&bench.view(), &bench.here(later), step(b"second", &[]), LEASE).unwrap().is_empty());
        assert_eq!(pack_work_not_asked_again(&bench.view(), &bench.here(later), work), Some(words::NOT_SAFE_TO_REPEAT));
        assert!(enqueue_pack_work(&bench.view(), &bench.here(later), from_a_hook(b"hook", "an act"), LEASE).unwrap().is_empty());
    }
    assert_eq!((kept(&a).len(), a.work(work).tries()), (1, 1));
}

/// RN-13: failed work is asked again on its executor's machine. On any other machine a body's ask makes nothing,
/// while the executor's lease runs and after it ran out, and is not refused (a refusal would end the person's whole
/// act there for as long as the work stands failed): the batch is empty, and the reason is a value,
/// `run.not_the_executor`. No reason is given where nothing stands in the way: for a key with no work, on the
/// executor before its ask, and while the asked-for try is open.
/// On the executor, while its lease runs, the ask is the next try under the same fence.
#[test]
fn an_ask_again_on_a_machine_that_is_not_the_works_executor_enqueues_nothing_and_the_reason_is_a_value() {
    let mut a = Bench::a();
    assert_eq!(pack_work_not_asked_again(&a.view(), &a.here(0), pack_work_id(&PACK, &STEP, b"account-7")), None);
    let (work, _) = refused_once(&mut a, &[], "feed.busy");
    let mut b = Bench::b();
    carry(&a, &mut b, work, 4);
    for now in [5, 10 * LEASE] {
        assert!(enqueue_pack_work(&b.view(), &b.here(now), step(b"second", &[]), LEASE).unwrap().is_empty());
        assert_eq!(pack_work_not_asked_again(&b.view(), &b.here(now), work), Some(words::NOT_THE_EXECUTOR));
        assert!(enqueue_pack_work(&b.view(), &b.here(now), from_a_hook(b"hook", "an act"), LEASE).unwrap().is_empty());
        assert_eq!(pack_work_not_asked_again(&a.view(), &a.here(now), work), None, "the executor's machine may ask");
    }
    a.apply(enqueue_pack_work(&a.view(), &a.here(5), step(b"second", &[]), LEASE), 5);
    carry(&a, &mut b, work, 6);
    assert_eq!([&a, &b].map(|bench| pack_work_not_asked_again(&bench.view(), &bench.here(6), work)), [None, None], "a try is open: one piece of work");
    let tr = a.tr(a.work(work).open_try().expect("a next try is open"));
    assert_eq!((tr.number(), tr.fence(), tr.state()), (2, 1, TryState::Ready));
    // The executor's lease covers the wait the ask keeps (the refused try named 50), so that try is the one that runs.
    assert_eq!(a.work(work).executor().map(|e| e.lease_end), Some(Moment(50 + LEASE)));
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
