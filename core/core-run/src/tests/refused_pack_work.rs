//! Audit M33 (need G4): work of a pack's own whose entry is refused once with a word its kind does not list. The
//! core makes no next try of it (RN-5: a person asks again), so it must leave nothing behind in the index of
//! queued work, on any machine, and the same kind and key enqueued again must be that ask.

use super::*;

static PACK: Name = Name::new("feed");
static STEP: Name = Name::new("feed.step");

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
    let later = 10 * LEASE;
    a.apply(enqueue_pack_work(&a.view(), &a.here(later), step(b"second", &[]), LEASE), later);
    let row = a.work(work);
    let tr = a.tr(row.open_try().expect("a next try is open"));
    assert_eq!((row.outcome(), tr.number(), tr.state()), (None, 2, TryState::Ready));
    let listed = pack_work_queued(&a.view());
    assert_eq!(listed.iter().map(|(id, _, row)| (*id, row.bytes(), row.left(), row.not_before)).collect::<Vec<_>>(), [(work, &b"second"[..], None, None)]);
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
