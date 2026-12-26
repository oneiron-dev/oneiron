//! The declaration and the pure parts, with properties: a harness reading page by page from its cursor takes every
//! wake of the try once and none twice; an ack marks each wake of the try once; the lease ends only after it lapsed;
//! the same hand-over twice gives one carry and one end; in any order of moves an attach can always land, a run that
//! ended on the seat unheard is answered with its kept end and never carried again, and the row stays bounded.

use crate::forms::{AttachmentRow, Cause, HarnessEnd, MessageClass, RunRef, SeatEnd, SeatRun, WakeCarried};
use crate::lease::{self, hand_over, kept_of, lease_of, mark, page_from, undone};
use crate::{ATTACHMENT_ROWS, declaration, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::Access;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use proptest::prelude::*;
use std::collections::{BTreeSet};

/// The default of `seatattach.ended_kept`: not set, so any number.
fn kept() -> usize {
    kept_of(None)
}

/// Not set, `seatattach.ended_kept` gives no new run back, however many ends wait unheard; a number holds as set, and
/// one below 1 holds as 1 (a seat that carries nothing would be no seat).
#[test]
fn no_new_run_is_given_back_while_no_number_of_kept_ends_is_set() {
    assert_eq!(
        [Some(3), Some(1), Some(0), Some(-4)].map(kept_of),
        [3, 1, 1, 1]
    );
    let mut row = a_row();
    for run in 1..=100 {
        let at = Moment(u64::from(run) * 1_000);
        let (answer, _) =
            hand_over(&mut row, a_try(0, run), at, 100, kept(), None).expect("carried");
        assert_ne!(answer.end, SeatEnd::GaveBack, "run {run}");
    }
    assert_eq!(row.unanswered.len(), 99, "every end nobody heard is kept");
}

fn id(n: u32) -> Id {
    Id::of(Purpose::new("seatattach.tests"), &[&n.to_be_bytes()])
}

fn wake(n: u32) -> WakeCarried {
    WakeCarried { wake: id(n), cause: Cause { kind: Name::new("notes.note"), row: RowKey::by_id(Name::new("notes.note"), id(n)) }, class: MessageClass::FollowUp, caused_by: id(n) }
}

#[test]
fn the_declaration_holds_two_kinds_six_verbs_three_entries_and_three_normal_keys() {
    let d = declaration::declaration();
    assert_eq!(d.kinds.iter().map(|k| k.table.clone()).collect::<Vec<_>>(), vec![crate::kinds::ATTACHMENT, crate::kinds::ALIVE_LOG], "the attachment and the log of alive calls");
    assert_eq!(d.verbs.len(), 9);
    for verb in [verbs::ATTACH, verbs::DETACH, verbs::TAKE, verbs::ALIVE, verbs::ACK, verbs::RESULT] {
        assert!(d.verbs.iter().any(|v| v.name == verb && v.fills.is_none()), "{verb}");
    }
    assert_eq!(d.verbs.iter().filter(|v| v.fills.is_some()).count(), 3, "the three entries of dispatch.seat");
    // Check the pack's own keys; the verb keys are tested separately.
    let owner_open: BTreeSet<_> = d
        .verbs
        .iter()
        .filter_map(|v| core_pack_api::decls::grant::owner_open_key(v.name.as_str()))
        .collect();
    let own_keys: Vec<_> = d
        .keys
        .iter()
        .filter(|k| !owner_open.contains(&k.name))
        .collect();
    assert_eq!(own_keys.len(), 3);
    assert!(
        own_keys
            .iter()
            .all(|k| k.set_by != core_pack_api::decls::setting::SetBy::Risky),
        "ruling (a): the keys are NORMAL"
    );
    assert_eq!(d.pin(), declaration::declaration().pin(), "the pin is stable");
}

/// The port's names: the note entry and the run entry are WRITES of reversible work, describe a READ; the ack names
/// the pack's own rows alone (the brief's `dispatch.rows` is not claimed: no wake row of the vault is marked).
#[test]
fn the_entries_are_declared_as_the_ports_names_say_and_the_ack_claims_its_own_rows_alone() {
    let d = declaration::declaration();
    let verb = |name: Name| d.verbs.iter().find(|v| v.name == name).expect("declared").clone();
    for entry in [verbs::SEAT_NOTE, verbs::SEAT_RUN] {
        let v = verb(entry.clone());
        assert!(matches!(&v.access, Access::Write { class, .. } if class == &REVERSIBLE_WORK), "{entry} is a write of reversible work: {:?}", v.access);
    }
    assert!(matches!(verb(verbs::SEAT_DESCRIBE).access, Access::Read), "describe is a read");
    assert!(matches!(verb(verbs::TAKE).access, Access::Read) && verb(verbs::TAKE).logged_in.is_none(), "a take is a plain read: it leaves no row");
    assert!(matches!(verb(verbs::ALIVE).access, Access::Read), "alive is a read");
    assert_eq!(verb(verbs::ALIVE).logged_in, Some(crate::kinds::ALIVE_LOG), "alive is RECORDED: its row renews the lease");
    assert_eq!(verb(verbs::ACK).effects, vec![ATTACHMENT_ROWS]);
}

/// The park and `gone` read ONE lease: with the key at 0 the seat parks for the default and the try is not gone
/// before it (the old code parked for 1 ms while the lease ran 5 minutes).
#[test]
fn a_lease_of_zero_parks_for_the_default_and_ends_one_past_it() {
    let default = declaration::LEASE_MS as u64;
    let mut row = a_row();
    let (parked, _) = hand_over(&mut row, a_try(0, 1), Moment(10), lease_of(0), kept(), None).expect("carried");
    assert_eq!(parked.end, SeatEnd::Parked { after_ms: default, left: Vec::new() });
    let (still, _) = hand_over(&mut row, a_try(1, 1), Moment(10 + default), lease_of(0), kept(), None).expect("answered");
    assert!(matches!(still.end, SeatEnd::Parked { .. }), "not gone at the lease's length");
    let (ended, _) = hand_over(&mut row, a_try(2, 1), Moment(11 + default), lease_of(0), kept(), None).expect("answered");
    assert_eq!(ended.end, SeatEnd::Failed { word: crate::words::SEAT_GONE });
}

/// The second reading's case: a detach ends run 1, the seat is attached again, run 2 is carried and ended; a later
/// try of run 1 is answered with the end the detach kept ("seat gone") and carried no more (before the second
/// reading's mend it was carried again as a new try; before the third's it was refused, not answered).
#[test]
fn a_run_a_detach_ended_is_answered_with_its_kept_end_after_another_run_ended_and_never_carried_again() {
    let mut row = a_row();
    hand_over(&mut row, a_try(0, 1), Moment(0), 100, kept(), None).expect("run 1 carried");
    lease::detach(&mut row);
    row = lease::attach(Some(&row), row.agent, row.by, "a tool".into(), row.place.clone(), Moment(1)).expect("attached again");
    hand_over(&mut row, a_try(0, 2), Moment(2), 100, kept(), None).expect("run 2 carried");
    assert!(lease::result(&mut row, &a_try(0, 2).id, HarnessEnd::Ended, &[], Moment(3)).expect("run 2's result"));
    hand_over(&mut row, a_try(1, 2), Moment(4), 100, kept(), None).expect("run 2 ended");
    let (late, wrote) = hand_over(&mut row, a_try(1, 1), Moment(5), 100, kept(), None).expect("run 1 is answered");
    assert_eq!(late.end, SeatEnd::Failed { word: crate::words::SEAT_GONE }, "the end the detach kept");
    assert!(wrote && row.carried.is_none() && row.unanswered.is_empty(), "no new carry; the kept end is answered now");
    assert_eq!(hand_over(&mut row, a_try(1, 1), Moment(6), 100, kept(), None).expect("a repeat").0, late, "a repeat of that try is answered the same");
}

/// The third reading's MED: the row kept the id of every run it ever ended. Now an end answered to the dispatcher
/// stays only until the next one (its record holds the run over), and an end nobody heard stays until its run's next
/// try, at most `seatattach.ended_kept` of them: a thousand runs ended either way leave the row as small as a few.
#[test]
fn the_row_stays_the_same_size_however_many_runs_end_on_it() {
    let size = |row: &AttachmentRow| postcard::to_allocvec(row).expect("plain data").len();
    let mut row = a_row();
    let mut sizes = Vec::new();
    for n in 0..1_000u32 {
        // Every other run is answered with its end; the rest lapse, are closed when the next run comes, and are heard then.
        let run = 10 + n;
        let at = Moment(u64::from(n) * 1_000);
        hand_over(&mut row, a_try(0, run), at, 100, kept(), None).expect("carried");
        if n % 2 == 0 && n > 0 {
            hand_over(&mut row, a_try(1, run - 1), at, 100, kept(), None).expect("the lapsed run is answered with its kept end");
        }
        if n % 2 == 0 {
            assert!(lease::result(&mut row, &a_try(0, run).id, HarnessEnd::Ended, &[], at).expect("result"));
            hand_over(&mut row, a_try(1, run), at, 100, kept(), None).expect("answered");
        }
        if n == 20 || n == 998 {
            sizes.push(size(&row));
        }
    }
    assert!(row.unanswered.len() <= kept(), "at most the key's ends nobody heard");
    assert_eq!(sizes[0], sizes[1], "the row after run 999 is the size of the row after run 21");
}

/// The third reading's first LOW: a carried try whose result landed meets a try of another run. It is closed with
/// its kept end first, so its own next try is answered with the harness's end and what stood undone (before the
/// mend it was dropped and that try refused `not_this_try`, a failed try for work the harness finished).
#[test]
fn a_try_whose_result_landed_is_closed_with_its_end_when_a_try_of_another_run_comes() {
    let mut row = a_row();
    let a = a_try(0, 2);
    hand_over(&mut row, a.clone(), Moment(0), 100, kept(), None).expect("run 2 carried");
    lease::ack(&mut row, &a.id, &[id(0)], Moment(1)).expect("acked");
    assert!(lease::result(&mut row, &a.id, HarnessEnd::Ended, &[], Moment(2)).expect("result"));
    let (parked, _) = hand_over(&mut row, a_try(0, 3), Moment(3), 100, kept(), None).expect("run 3 carried");
    assert!(matches!(parked.end, SeatEnd::Parked { .. }));
    let (ended, wrote) = hand_over(&mut row, a_try(1, 2), Moment(4), 100, kept(), None).expect("run 2 is answered, not refused");
    assert_eq!((ended.end, ended.undone), (SeatEnd::Ended, vec![id(1)]), "the harness's end and the wake it did not take");
    assert!(wrote && row.carried.as_ref().is_some_and(|c| c.id == a_try(0, 3).id), "run 3 stays carried");
}

/// The third reading's second LOW: `alive` had no ceiling. A try whose run passes its own end (`wrap_at`) with no
/// result ends as "seat gone" at the next hand-over though an `alive` came within the lease. The fourth reading's MED:
/// the wrap stops only what keeps the try alive; an ack and a result past it land until that hand-over, which then
/// answers the harness's end, by the same rule as after a lapsed lease with no `wrap_at`.
#[test]
fn a_try_whose_run_passed_its_wrap_ends_as_seat_gone_whatever_alive_came() {
    let wrapped = |landed: u32| SeatRun { wrap_at: Some(Moment(50)), ..a_try(landed, 2) };
    let mut row = a_row();
    hand_over(&mut row, wrapped(0), Moment(0), 100, kept(), None).expect("carried");
    let c = row.carried.clone().expect("carried");
    assert!(!lease::past_wrap(&c, Moment(50)) && lease::past_wrap(&c, Moment(51)), "one past the wrap");
    let (parked, _) = hand_over(&mut row, wrapped(1), Moment(40), 100, kept(), Some(Moment(39))).expect("answered");
    assert!(matches!(parked.end, SeatEnd::Parked { .. }), "before the wrap the try waits");
    let (gone, _) = hand_over(&mut row, wrapped(2), Moment(60), 100, kept(), Some(Moment(58))).expect("answered");
    assert_eq!(gone.end, SeatEnd::Failed { word: crate::words::SEAT_GONE }, "an alive at 58 is within the lease, but the run wrapped at 50");
    for (wrap_at, late) in [(Some(Moment(50)), Moment(49)), (Some(Moment(50)), Moment(51)), (None, Moment(500))] {
        // Before the wrap, past it, and past a lapsed lease with no wrap: the ack and the result land the same way.
        let t = |landed: u32| SeatRun { wrap_at, ..a_try(landed, 2) };
        let mut row = a_row();
        hand_over(&mut row, t(0), Moment(0), 100, kept(), None).expect("carried");
        assert_eq!(lease::ack(&mut row, &c.id, &[id(0)], late).expect("the ack lands").0.marked, 1, "{wrap_at:?} at {late:?}");
        assert!(lease::result(&mut row, &c.id, HarnessEnd::Ended, &[], late).expect("the result lands"), "{wrap_at:?} at {late:?}");
        let (end, _) = hand_over(&mut row, t(1), Moment(600), 100, kept(), None).expect("answered");
        assert_eq!((end.end, end.undone), (SeatEnd::Ended, vec![id(1)]), "the harness's end stands: {wrap_at:?} at {late:?}");
    }
}

/// The fourth reading's LOW: a hand-over answered early (a run this seat answered, or one ended unheard) deleted the
/// recorded `alive` rows of the agent before copying them into ANOTHER run's carried try. Now every answer copies first.
#[test]
fn every_early_answer_copies_the_newest_alive_into_the_carried_try_of_another_run() {
    for answered in [true, false] {
        let mut row = a_row();
        hand_over(&mut row, a_try(0, 1), Moment(0), 100, kept(), None).expect("run 1 carried");
        if answered {
            assert!(lease::result(&mut row, &a_try(0, 1).id, HarnessEnd::Ended, &[], Moment(1)).expect("result"));
            hand_over(&mut row, a_try(1, 1), Moment(2), 100, kept(), None).expect("run 1 answered");
        } else {
            lease::detach(&mut row);
            row.attached = true;
        }
        hand_over(&mut row, a_try(0, 2), Moment(3), 100, kept(), None).expect("run 2 carried");
        let (_, wrote) = hand_over(&mut row, a_try(1, 1), Moment(90), 100, kept(), Some(Moment(80))).expect("run 1 answered again");
        assert!(wrote, "the copy is a change to write (answered before: {answered})");
        assert_eq!(row.carried.as_ref().expect("run 2 carried").last_call, Moment(80), "answered before: {answered}");
        let (still, _) = hand_over(&mut row, a_try(1, 2), Moment(150), 100, kept(), None).expect("run 2 answered");
        assert!(matches!(still.end, SeatEnd::Parked { .. }), "run 2's harness kept calling: its lease runs from 80");
    }
}

/// The fourth reading's LOW, the lead's ruling: no end is ever dropped. With `seatattach.ended_kept` at 1, a run ended
/// unheard fills the kept set: the next new run is given back and nothing changes, until that end is heard.
#[test]
fn while_the_kept_ends_are_full_a_new_run_is_given_back_and_no_end_is_dropped() {
    let mut row = a_row();
    hand_over(&mut row, a_try(0, 1), Moment(0), 100, 1, None).expect("run 1 carried");
    let before = row.clone();
    assert_eq!(hand_over(&mut row, a_try(0, 3), Moment(200), 100, 1, None).expect("not now"), (lease::gave_back(), false), "run 1 lapsed but is unheard");
    assert_eq!(row, before, "a give-back changes nothing");
    lease::detach(&mut row);
    row.attached = true;
    assert_eq!(hand_over(&mut row, a_try(0, 3), Moment(201), 100, 1, None).expect("not now").0, lease::gave_back(), "run 1's end is kept");
    let (heard, _) = hand_over(&mut row, a_try(1, 1), Moment(202), 100, 1, None).expect("run 1 answered");
    assert_eq!(heard.end, SeatEnd::Failed { word: crate::words::SEAT_GONE }, "the kept end");
    assert!(matches!(hand_over(&mut row, a_try(0, 3), Moment(203), 100, 1, None).expect("carried").0.end, SeatEnd::Parked { .. }), "heard: the seat carries again");
}

#[test]
fn a_cursor_past_the_last_wake_is_not_rewound() {
    assert_eq!(page_from(3, &[id(1), id(2)], 7, 10), (vec![], 7));
}

#[test]
fn giving_back_a_new_run_leaves_the_carried_result_and_last_call_untouched() {
    let mut row = a_row();
    let carried = a_try(0, 2);
    let run = carried.id;
    hand_over(&mut row, carried, Moment(0), 100, 1, None).expect("carried");
    assert!(lease::result(&mut row, &run, HarnessEnd::Ended, &[], Moment(1)).expect("result"));
    let before = row.clone();
    let (answer, changed) =
        hand_over(&mut row, a_try(0, 3), Moment(3), 100, 1, Some(Moment(2))).expect("not now");
    assert_eq!(answer.end, SeatEnd::GaveBack);
    assert!(!changed);
    assert_eq!(row, before);
}

/// An ack after the try's result changes no mark and writes nothing (the `undone` told is what stood at the result).
#[test]
fn an_ack_after_the_result_changes_no_mark() {
    let mut row = a_row();
    let t = a_try(0, 2);
    hand_over(&mut row, t.clone(), Moment(0), 100, kept(), None).expect("carried");
    let (_, wrote) = lease::ack(&mut row, &t.id, &[], Moment(1)).expect("keep-alive");
    assert!(wrote, "an empty ack before the result is the keep-alive");
    assert!(lease::result(&mut row, &t.id, HarnessEnd::Ended, &[], Moment(2)).expect("first"));
    let before = row.clone();
    let (acked, wrote) = lease::ack(&mut row, &t.id, &[id(0), id(1)], Moment(3)).expect("answered");
    assert!(!wrote && acked.marked == 0 && row == before, "after the result an ack changes nothing");
    let (ended, _) = hand_over(&mut row, a_try(1, 2), Moment(4), 100, kept(), None).expect("answered");
    assert_eq!(ended.undone, vec![id(0), id(1)], "the dispatcher is told what stood at the result");
}

fn a_row() -> AttachmentRow {
    AttachmentRow { agent: id(1_000), by: id(1_001), harness: "a tool".into(), place: Place::whole_world(id(1_002)), attached: true, at: Moment(0), handed: 0, carried: None, ended: None, unanswered: Vec::new() }
}

/// Try `landed` of run `run` of the agent of `a_row`, with the wakes 0 to 1 when it is run 2, else none.
fn a_try(landed: u32, run: u32) -> SeatRun {
    let agent = id(1_000);
    let wakes = if run == 2 { vec![wake(0), wake(1)] } else { Vec::new() };
    SeatRun { run: RunRef::OfAgent { agent, n: run as u64 }, id: id(2_000 + run), agent, landed, wakes, line: None, recipe: None, wrap_at: None, child: None, left: (landed > 0).then(Vec::new) }
}

proptest! {
    #[test]
    fn pages_from_the_cursor_give_every_wake_once(count in 0u32..40, page in 1i64..9, handed in 0u64..50) {
        let wakes: Vec<Id> = (0..count).map(id).collect();
        let (mut cursor, mut seen) = (0u64, Vec::new());
        loop {
            let (got, next) = page_from(handed, &wakes, cursor, page);
            prop_assert!(got.len() as i64 <= page);
            if got.is_empty() { prop_assert_eq!(next, handed + count as u64); break; }
            seen.extend(got);
            cursor = next;
        }
        prop_assert_eq!(seen, wakes);
    }

    #[test]
    fn an_ack_marks_each_wake_of_the_try_once(count in 1u32..20, acks in proptest::collection::vec(0u32..30, 0..40)) {
        let wakes: Vec<Id> = (0..count).map(id).collect();
        let mut taken = BTreeSet::new();
        let ids: Vec<Id> = acks.iter().map(|n| id(*n)).collect();
        let first = mark(&mut taken, &wakes, &ids);
        let again = mark(&mut taken, &wakes, &ids);
        prop_assert_eq!(again, 0, "a repeated ack marks nothing");
        prop_assert_eq!(first as usize, taken.len());
        prop_assert!(taken.iter().all(|id| wakes.contains(id)), "only wakes of the try are marked");
        prop_assert_eq!(undone(&wakes, &taken).len() + taken.len(), wakes.len());
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.4.0 7c631d13173de53a8376918de5efeda76af849a7b1219aa647666f56fe280e15",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;

// Guards against another person silently taking over a standing attachment and its wakes.
#[test]
fn a_second_person_cannot_attach_over_a_standing_attachment_of_another_person() {
    let row = a_row();
    let refusal = lease::attach(Some(&row), row.agent, id(1002), "another tool".into(), row.place.clone(), Moment(1)).unwrap_err();
    assert_eq!(refusal.word, crate::words::ATTACHED_BY_ANOTHER, "{refusal:?}");
    // The standing attacher re-attaching (no try carried) still lands, with its own harness name.
    let again = lease::attach(Some(&row), row.agent, row.by, "a tool".into(), row.place.clone(), Moment(1)).expect("the same person's re-attach lands");
    assert_eq!((again.by, again.harness.as_str(), again.attached), (row.by, "a tool", true));
}
