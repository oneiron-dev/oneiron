use crate::forms::*;
use crate::lease::*;
use crate::{declaration, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use proptest::prelude::*;
use std::collections::BTreeSet;

fn id(n: u32) -> Id {
    Id::of(Purpose::new("seatattach.tests"), &[&n.to_be_bytes()])
}

fn seat() -> AttachmentRow {
    attach(None, id(1000), id(1001), "tool".into(), Place::whole_world(id(1002)), Moment(0)).unwrap()
}

fn request(run: u32, landed: u32) -> SeatRun {
    let agent = id(1000);
    let wake = |n| {
        let kind = Name::new("notes.note");
        let cause = Cause { row: RowKey::by_id(kind.clone(), id(n)), kind };
        WakeCarried { wake: id(n), cause, class: MessageClass::FollowUp, caused_by: agent }
    };
    SeatRun {
        run: RunRef::OfAgent { agent, n: run.into() },
        id: id(2000 + run), agent, landed,
        wakes: if run == 2 { vec![wake(0), wake(1)] } else { vec![] },
        line: None, recipe: None, wrap_at: None, child: None, left: (landed > 0).then(Vec::new)
    }
}

fn hand(row: &mut AttachmentRow, run: u32, landed: u32, at: u64) -> (MarkedEnd, bool) {
    hand_over(row, request(run, landed), Moment(at), 100, kept_of(None), None).unwrap()
}

fn finish(row: &mut AttachmentRow, run: u32, at: u64) {
    assert!(result(row, &request(run, 0).id, HarnessEnd::Ended, &[], Moment(at)).unwrap());
}

const GONE: SeatEnd = SeatEnd::Failed { word: words::SEAT_GONE };

#[test]
fn a_second_person_cannot_attach_over_a_standing_attachment_of_another_person() {
    let row = seat();
    let again = |by| attach(Some(&row), row.agent, by, "new".into(), row.place, Moment(1));
    assert_eq!(again(id(1003)).unwrap_err().word, words::ATTACHED_BY_ANOTHER);
    let own = again(row.by).unwrap();
    assert_eq!((own.by, own.harness.as_str(), own.attached), (row.by, "new", true));
}

#[test]
fn a_lease_of_zero_parks_for_the_default_and_ends_one_past_it() {
    let after_ms = declaration::LEASE_MS as u64;
    let mut row = seat();
    let mut at = |landed, t| {
        hand_over(&mut row, request(1, landed), Moment(t), lease_of(0), kept_of(None), None).unwrap().0.end
    };
    let parked = SeatEnd::Parked { after_ms, left: vec![] };
    assert_eq!(at(0, 10), parked);
    assert_eq!(at(1, 10 + after_ms), parked);
    assert_eq!(at(2, 11 + after_ms), GONE);
}

#[test]
fn a_row_of_before_the_forks_reads_as_a_try_of_none() {
    let mut row = seat();
    let spec = ForkSpec::worker(id(7), HarnessWant::default());
    hand(&mut row, 1, 0, 0);
    let now = core_pack_api::rows::form::encode(&row).unwrap();
    for name in ["fork_spec", "lane_key", "stop_rev", "stop_reason"] {
        assert!(!now.windows(name.len()).any(|w| w == name.as_bytes()), "{name} is left out");
    }
    assert_eq!(core_pack_api::rows::form::decode::<AttachmentRow>(&now).unwrap(), row);

    let (asker, child) = (id(1), request(3, 0).id);
    let mut of_child = SeatRun { run: RunRef::Child { asker, child }, ..request(3, 0) };
    of_child.child = Some(ChildStart {
        definition: id(2),
        version: 1,
        need: Name::new("review"),
        prompt: RowKey::by_id(Name::new("memory.entity"), id(3)),
        narrowing: None,
        parent: None,
        fork_spec: Some(spec.clone()),
    });
    let mut row = seat();
    hand_over(&mut row, of_child, Moment(0), 100, kept_of(None), None).unwrap();
    let carried = row.carried.clone().unwrap();
    let lane = spec.lane(forms_dispatch::this_vault(), asker, child);
    assert_eq!((carried.fork_spec, carried.lane_key), (Some(spec), Some(lane)));
    let kept = core_pack_api::rows::form::encode(&row).unwrap();
    assert_eq!(core_pack_api::rows::form::decode::<AttachmentRow>(&kept).unwrap(), row);
}

#[test]
fn a_run_a_detach_ended_is_answered_with_its_kept_end_after_another_run_ended_and_never_carried_again() {
    let mut row = seat();
    hand(&mut row, 1, 0, 0);
    detach(&mut row);
    row = attach(Some(&row), row.agent, row.by, "tool".into(), row.place, Moment(1)).unwrap();
    hand(&mut row, 2, 0, 2);
    finish(&mut row, 2, 3);
    assert_eq!(hand(&mut row, 2, 1, 4).0.end, SeatEnd::Ended);
    let (late, wrote) = hand(&mut row, 1, 1, 5);
    assert_eq!(late.end, GONE);
    assert!(wrote && row.carried.is_none() && row.unanswered.is_empty());
    assert_eq!(hand(&mut row, 1, 1, 6), (late, false));
}

#[test]
fn the_row_stays_the_same_size_however_many_runs_end_on_it() {
    let mut row = seat();
    let mut sizes = BTreeSet::new();
    for n in 0..1000 {
        let run = 10 + n;
        let at = u64::from(n) * 1000;
        hand(&mut row, run, 0, at);
        if n % 2 == 0 {
            if n > 0 {
                assert_eq!(hand(&mut row, run - 1, 1, at).0.end, GONE);
            }
            finish(&mut row, run, at);
            assert_eq!(hand(&mut row, run, 1, at).0.end, SeatEnd::Ended);
            if n >= 20 {
                sizes.insert(postcard::to_allocvec(&row).unwrap().len());
            }
        }
    }
    assert_eq!(sizes.len(), 1);
}

#[test]
fn a_try_whose_result_landed_is_closed_with_its_end_when_a_try_of_another_run_comes() {
    let mut row = seat();
    hand(&mut row, 2, 0, 0);
    ack(&mut row, &request(2, 0).id, &[id(0)], Moment(1)).unwrap();
    finish(&mut row, 2, 2);
    assert!(matches!(hand(&mut row, 3, 0, 3).0.end, SeatEnd::Parked { .. }));
    let (ended, wrote) = hand(&mut row, 2, 1, 4);
    assert_eq!((ended.end, ended.undone), (SeatEnd::Ended, vec![id(1)]));
    assert!(wrote && row.carried.unwrap().id == request(3, 0).id);
}

#[test]
fn a_try_whose_run_passed_its_wrap_ends_as_seat_gone_whatever_alive_came() {
    let mut row = seat();
    let wrapped = |n| SeatRun { wrap_at: Some(Moment(50)), ..request(2, n) };
    for (n, t) in [(0, 0u64), (1, 40), (2, 50), (3, 51), (4, 60)] {
        let alive = t.checked_sub(1).map(Moment);
        let (end, _) = hand_over(&mut row, wrapped(n), Moment(t), 100, kept_of(None), alive).unwrap();
        if t > 50 {
            assert_eq!(end.end, GONE);
        } else {
            assert!(matches!(end.end, SeatEnd::Parked { .. }));
        }
    }
    // An ack and result can still land before the next hand-over observes expiry.
    for (wrap_at, late) in [(Some(Moment(50)), 49), (Some(Moment(50)), 51), (None, 500)] {
        let mut row = seat();
        let first = SeatRun { wrap_at, ..request(2, 0) };
        let run = first.id;
        hand_over(&mut row, first, Moment(0), 100, kept_of(None), None).unwrap();
        assert_eq!(ack(&mut row, &run, &[id(0)], Moment(late)).unwrap().0.marked, 1);
        finish(&mut row, 2, late);
        let (end, _) = hand(&mut row, 2, 1, 600);
        assert_eq!((end.end, end.undone), (SeatEnd::Ended, vec![id(1)]));
    }
}

#[test]
fn every_early_answer_copies_the_newest_alive_into_the_carried_try_of_another_run() {
    for answered in [true, false] {
        let mut row = seat();
        hand(&mut row, 1, 0, 0);
        if answered {
            finish(&mut row, 1, 1);
            hand(&mut row, 1, 1, 2);
        } else {
            detach(&mut row);
            row.attached = true;
        }
        hand(&mut row, 2, 0, 3);
        let (_, wrote) = hand_over(&mut row, request(1, 1), Moment(90), 100, kept_of(None), Some(Moment(80))).unwrap();
        assert!(wrote);
        assert_eq!(row.carried.as_ref().unwrap().last_call, Moment(80));
        assert!(matches!(hand(&mut row, 2, 1, 150).0.end, SeatEnd::Parked { .. }));
    }
}

#[test]
fn while_the_kept_ends_are_full_a_new_run_is_given_back_and_no_end_is_dropped() {
    assert_eq!([Some(3), Some(1), Some(0), Some(-4)].map(kept_of), [3, 1, 1, 1]);
    let mut unlimited = seat();
    for n in 1..=100 {
        assert_ne!(hand(&mut unlimited, n, 0, u64::from(n) * 1000).0.end, SeatEnd::GaveBack);
    }
    assert_eq!(unlimited.unanswered.len(), 99);

    for completed in [false, true] {
        let mut row = seat();
        let limited = |row: &mut AttachmentRow, run, n, at, alive| {
            hand_over(row, request(run, n), Moment(at), 100, 1, alive).unwrap()
        };
        limited(&mut row, 1, 0, 0, None);
        if completed {
            finish(&mut row, 1, 1);
        }
        let before = row.clone();
        let (at, alive) = if completed { (3, Some(Moment(2))) } else { (200, None) };
        assert_eq!(limited(&mut row, 3, 0, at, alive), (gave_back(), false));
        assert_eq!(row, before);
        detach(&mut row);
        row.attached = true;
        assert_eq!(limited(&mut row, 3, 0, 201, None), (gave_back(), false));
        assert_eq!(limited(&mut row, 1, 1, 202, None).0.end, if completed { SeatEnd::Ended } else { GONE });
        assert!(matches!(limited(&mut row, 3, 0, 203, None).0.end, SeatEnd::Parked { .. }));
    }
}

#[test]
fn an_ack_after_the_result_changes_no_mark() {
    let mut row = seat();
    let run = request(2, 0).id;
    hand(&mut row, 2, 0, 0);
    assert!(ack(&mut row, &run, &[], Moment(1)).unwrap().1);
    finish(&mut row, 2, 2);
    let before = row.clone();
    let (acked, wrote) = ack(&mut row, &run, &[id(0), id(1)], Moment(3)).unwrap();
    assert!(!wrote && acked.marked == 0 && row == before);
    assert_eq!(hand(&mut row, 2, 1, 4).0.undone, [id(0), id(1)]);
}

/// The try of the firing `n`, as the seat carries it from the inbox: its work, its wake, and when it was recorded.
fn fired(row: &mut AttachmentRow, n: u32, at: u64) -> (Id, Id) {
    let (work, wake) = (id(3000 + n), id(4000 + n));
    assert!(row.carried.is_none());
    row.carried = Some(occurrence(row.agent, work, wake, Moment(at)));
    (work, wake)
}

#[test]
fn a_row_that_carries_no_occurrence_is_written_as_before_them() {
    let mut row = seat();
    hand(&mut row, 1, 0, 0);
    let now = core_pack_api::rows::form::encode(&row).unwrap();
    assert!(!now.windows(10).any(|w| w == b"occurrence"), "neither field of an occurrence is written");
    assert_eq!(core_pack_api::rows::form::decode::<AttachmentRow>(&now).unwrap(), row);

    let mut row = seat();
    let (work, wake) = fired(&mut row, 1, 7);
    let carried = row.carried.clone().unwrap();
    let spec = ForkSpec::occurrence(wake, HarnessWant::default());
    let lane = spec.lane(forms_dispatch::this_vault(), row.agent, work);
    assert!(matches!(lane.lane, LaneId::Fork(_)));
    assert_eq!((carried.run, carried.id, carried.wakes.as_slice()), (None, work, &[wake][..]));
    assert_eq!((carried.fork_spec, carried.lane_key, carried.occurrence), (Some(spec), Some(lane), Some(Moment(7))));
    assert!(result(&mut row, &work, HarnessEnd::Ended, &[], Moment(8)).unwrap());
    let kept = core_pack_api::rows::form::encode(&row).unwrap();
    assert_eq!(core_pack_api::rows::form::decode::<AttachmentRow>(&kept).unwrap(), row);
}

#[test]
fn an_occurrence_is_closed_where_its_end_lands_and_no_end_of_it_is_kept() {
    let closed = |row: &AttachmentRow, wake, at| {
        assert!(row.carried.is_none() && row.unanswered.is_empty() && row.ended.is_none());
        assert_eq!(row.occurrences_to, Some(InboxPlace { at: Moment(at), wake }));
    };
    // Its result.
    let mut row = seat();
    let (work, wake) = fired(&mut row, 1, 5);
    let (acked, wrote) = ack(&mut row, &work, &[wake], Moment(6)).unwrap();
    assert!(wrote && acked.marked == 1 && row.carried.is_some());
    let left = StreamMark { label: Name::new("wood_clone.report"), blob: None, byte_len: 0, used_a_secret: false };
    assert!(result(&mut row, &work, HarnessEnd::Ended, &[left], Moment(7)).unwrap());
    closed(&row, wake, 5);
    assert_eq!(row.handed, 1);
    assert_eq!(result(&mut row, &work, HarnessEnd::Ended, &[], Moment(8)).unwrap_err().word, words::NOT_THIS_TRY);
    assert_eq!(ack(&mut row, &work, &[wake], Moment(8)).unwrap_err().word, words::NOT_THIS_TRY);
    // A cancel.
    let mut row = seat();
    let (work, wake) = fired(&mut row, 2, 5);
    let said = cancel(&mut row, &work, "stop".into(), Moment(6)).unwrap();
    assert_eq!(said, (Cancelled { run: work, first: true, stop_rev: 1 }, true));
    closed(&row, wake, 5);
    assert_eq!(cancel(&mut row, &work, "stop".into(), Moment(7)).unwrap_err().word, words::NOT_THIS_TRY);
    // A detach: it is gone, and the next attachment is not told of it again.
    let mut row = seat();
    let (work, wake) = fired(&mut row, 3, 5);
    assert_eq!(detach(&mut row), Some(work));
    closed(&row, wake, 5);
    let again = attach(Some(&row), row.agent, row.by, "tool".into(), row.place, Moment(9)).unwrap();
    closed(&again, wake, 5);
}

#[test]
fn the_seat_moves_on_past_an_occurrence_and_never_back() {
    let mut row = seat();
    let place = |n: u32, at| InboxPlace { at: Moment(at), wake: id(4000 + n) };
    assert!(!occurrence_is_behind(&row, place(1, 0)));
    let (late, ended) = fired(&mut row, 2, 20);
    assert!(result(&mut row, &late, HarnessEnd::Ended, &[], Moment(21)).unwrap());
    assert!(occurrence_is_behind(&row, place(2, 20)), "the one that ended");
    for n in 3..40 {
        assert!(occurrence_is_behind(&row, place(n, 19)), "an older one, whatever its id");
        assert!(!occurrence_is_behind(&row, place(n, 21)), "a newer one, whatever its id");
        // Those of one moment stand by their ids, as the inbox gives them.
        assert_eq!(occurrence_is_behind(&row, place(n, 20)), id(4000 + n) < ended);
    }
    // An older one that ends later (it was carried before the mark moved) moves the mark nowhere.
    let (early, _) = fired(&mut row, 1, 10);
    assert!(result(&mut row, &early, HarnessEnd::Failed { word: words::SEAT_GONE }, &[], Moment(22)).unwrap());
    assert_eq!(row.occurrences_to, Some(place(2, 20)));
    assert_eq!(row.handed, 2);
}

#[test]
fn an_occurrence_holds_the_seat_while_its_harness_lives_and_leaves_no_end_when_it_lapses() {
    for kept in [kept_of(None), 1] {
        let mut row = seat();
        let (work, wake) = fired(&mut row, 1, 0);
        ack(&mut row, &work, &[wake], Moment(10)).unwrap();
        let over = |row: &mut AttachmentRow, at, alive| hand_over(row, request(1, 0), Moment(at), 100, kept, alive);
        assert_eq!(over(&mut row, 50, None).unwrap_err().word, words::NOT_THIS_TRY, "the occurrence is live");
        assert_eq!(over(&mut row, 300, Some(Moment(250))).unwrap_err().word, words::NOT_THIS_TRY, "its harness calls in");
        assert_eq!(row.carried.as_ref().map(|c| c.id), Some(work));
        // Past its lease the next run is carried at once: nothing of the occurrence is waited for, whatever is kept.
        let (parked, wrote) = over(&mut row, 300, None).unwrap();
        assert!(wrote && matches!(parked.end, SeatEnd::Parked { .. }));
        assert_eq!(row.carried.as_ref().map(|c| c.id), Some(request(1, 0).id));
        assert!(row.unanswered.is_empty());
        assert_eq!(row.occurrences_to, Some(InboxPlace { at: Moment(0), wake }));
    }
}

#[test]
fn the_row_stays_the_same_size_however_many_occurrences_end_on_it() {
    let mut row = seat();
    let mut sizes = BTreeSet::new();
    for n in 0..1000 {
        // Moments and counts of one width: the row's bytes then differ by what it holds alone.
        let at = 1_000_000 + u64::from(n) * 1000;
        let (work, wake) = fired(&mut row, n, at);
        ack(&mut row, &work, &[wake], Moment(at + 1)).unwrap();
        match n % 3 {
            0 => assert!(result(&mut row, &work, HarnessEnd::Ended, &[], Moment(at + 2)).unwrap()),
            1 => assert!(cancel(&mut row, &work, "stop".into(), Moment(at + 2)).unwrap().1),
            _ => {
                detach(&mut row);
                row.attached = true;
            }
        }
        if n >= 200 {
            sizes.insert(postcard::to_allocvec(&row).unwrap().len());
        }
    }
    assert_eq!(sizes.len(), 1, "{sizes:?}");
    assert_eq!(row.handed, 1000);
}

proptest! {
    #[test]
    fn pages_from_the_cursor_give_every_wake_once(count in 0u32..40, page in 1i64..9, handed in 0u64..50) {
        let wakes: Vec<_> = (0..count).map(id).collect();
        let mut cursor = 0;
        for chunk in wakes.chunks(page as usize) {
            let (got, next) = page_from(handed, &wakes, cursor, page);
            prop_assert_eq!(got, chunk);
            cursor = next;
        }
        let end = handed + u64::from(count);
        prop_assert_eq!(page_from(handed, &wakes, cursor, page), (vec![], end));
        prop_assert_eq!(page_from(handed, &wakes, end + 2, page), (vec![], end + 2));
    }

    #[test]
    fn an_ack_marks_each_wake_of_the_try_once(count in 1u32..20, acks in proptest::collection::vec(0u32..30, 0..40)) {
        let wakes: Vec<_> = (0..count).map(id).collect();
        let ids: Vec<_> = acks.into_iter().map(id).collect();
        let (heard, missed): (Vec<_>, Vec<_>) = wakes.iter().copied().partition(|w| ids.contains(w));
        let mut taken = BTreeSet::new();
        prop_assert_eq!(mark(&mut taken, &wakes, &ids) as usize, heard.len());
        prop_assert_eq!(mark(&mut taken, &wakes, &ids), 0);
        prop_assert_eq!(undone(&wakes, &taken), missed);
        prop_assert_eq!(taken, heard.into_iter().collect());
    }
}

#[test]
fn only_alive_records_a_read_and_ack_claims_the_seats_own_rows() {
    use crate::{kinds, verbs};
    use core_pack_api::Access;
    use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
    let d = declaration();
    let verb = |name| d.verbs.iter().find(|v| v.name == name).unwrap();
    for entry in [verbs::SEAT_NOTE, verbs::SEAT_RUN] {
        assert!(matches!(&verb(entry).access, Access::Write { class, .. } if *class == REVERSIBLE_WORK));
    }
    for read in [verbs::SEAT_DESCRIBE, verbs::TAKE, verbs::ALIVE] {
        assert!(matches!(verb(read).access, Access::Read));
    }
    assert_eq!(verb(verbs::TAKE).logged_in, None);
    assert_eq!(verb(verbs::ALIVE).logged_in, Some(kinds::ALIVE_LOG));
    assert_eq!(verb(verbs::ACK).effects, [crate::ATTACHMENT_ROWS]);
}

#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.7.0 2f0967f0f99ea9aeeb6359f35a92fe581a2776f63615099048543bf6650b9edb",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
