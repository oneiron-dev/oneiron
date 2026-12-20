//! The declaration and the pure parts, with properties: a harness reading page by page from its cursor takes every
//! wake of the try once and none twice; an ack marks each wake of the try once; the lease ends only after it lapsed;
//! the same hand-over twice gives one carry and one end; in any order of moves an attach can always land, a run that
//! ended on the seat unheard is answered with its kept end and never carried again, and the row stays bounded.

use crate::forms::{AttachmentRow, Cause, HarnessEnd, MessageClass, RunRef, SeatEnd, SeatEnded, SeatRun, StreamMark, WakeCarried};
use crate::lease::{self, gone, hand_over, kept_of, lease_of, mark, page_from, undone};
use crate::{ATTACHMENT_ROWS, declaration, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::Access;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// The default of `seatattach.ended_kept`.
fn kept() -> usize {
    kept_of(0)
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

/// Fixed cases, not the formula again: a lease of 0 or below reads as the default; a gap equal to the lease is not
/// gone, one past it is.
#[test]
fn the_lease_ends_one_past_its_length_and_a_lease_of_zero_reads_as_the_default() {
    let default = declaration::LEASE_MS as u64;
    assert_eq!((lease_of(500), lease_of(0), lease_of(-5)), (500, default, default));
    assert!(!gone(Moment(1_000), Moment(1_000 + 500), 500));
    assert!(gone(Moment(1_000), Moment(1_000 + 501), 500));
    assert!(!gone(Moment(u64::MAX - 1), Moment(u64::MAX), 1), "no overflow at the end of the clock");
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

/// A recorded `alive` renews the lease as an ack does; one older than the last call changes nothing.
#[test]
fn a_recorded_alive_renews_the_lease_at_the_hand_over() {
    let mut row = a_row();
    hand_over(&mut row, a_try(0, 1), Moment(0), 100, kept(), None).expect("carried");
    let (renewed, wrote) = hand_over(&mut row, a_try(1, 1), Moment(150), 100, kept(), Some(Moment(90))).expect("answered");
    assert!(matches!(renewed.end, SeatEnd::Parked { .. }) && wrote, "the alive at 90 renewed the lease and is copied into the row");
    let (again, wrote) = hand_over(&mut row, a_try(2, 1), Moment(180), 100, kept(), Some(Moment(90))).expect("answered");
    assert!(matches!(again.end, SeatEnd::Parked { .. }) && !wrote, "the same alive again changes nothing");
    let (gone, _) = hand_over(&mut row, a_try(3, 1), Moment(191), 100, kept(), Some(Moment(90))).expect("answered");
    assert_eq!(gone.end, SeatEnd::Failed { word: crate::words::SEAT_GONE }, "no alive since: gone one past the lease");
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

/// One move of the property below.
#[derive(Clone, Debug)]
enum Move {
    Attach(bool),
    Hand(u32, u32),
    Ack(u32, u32),
    Result(u32, bool),
    Detach,
    Gap(u64),
}

fn a_move() -> impl Strategy<Value = Move> {
    prop_oneof![
        any::<bool>().prop_map(Move::Attach),
        (0u32..6, 0u32..4).prop_map(|(run, landed)| Move::Hand(run, landed)),
        (0u32..6, 0u32..3).prop_map(|(run, w)| Move::Ack(run, w)),
        (0u32..6, any::<bool>()).prop_map(|(run, ok)| Move::Result(run, ok)),
        Just(Move::Detach),
        (0u64..400).prop_map(Move::Gap),
    ]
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

    /// The entry's commit landed and the try's own was lost: the dispatcher hands the same try again. Whatever the
    /// harness did in between, the same hand-over twice gives one carry and one end: the same answer, the row
    /// unchanged by the repeat, the wakes counted into the cursor's base once.
    #[test]
    fn the_same_hand_over_twice_gives_one_carry_and_one_end(count in 0u32..6, acks in proptest::collection::vec(0u32..8, 0..8), result in 0u8..3, attached in any::<bool>(), gap in 0u64..700_000) {
        let agent = id(1_000);
        let mut row = AttachmentRow { agent, by: id(1_001), harness: "a tool".into(), place: Place::whole_world(id(1_002)), attached: true, at: Moment(0), handed: 7, carried: None, ended: None, unanswered: Vec::new() };
        let first = SeatRun { run: RunRef::OfAgent { agent, n: 1 }, id: id(1_003), agent, landed: 0, wakes: (0..count).map(wake).collect(), line: None, recipe: None, wrap_at: None, child: None, left: None };
        let (parked, wrote) = hand_over(&mut row, first.clone(), Moment(10), lease_of(0), kept(), None).expect("carried");
        prop_assert!(wrote && matches!(parked.end, SeatEnd::Parked { .. }), "a new try is carried and parked");
        let carried = row.clone();
        prop_assert_eq!(hand_over(&mut row, first.clone(), Moment(10), lease_of(0), kept(), None).expect("again"), (parked, false), "one carry");
        prop_assert_eq!(&row, &carried);
        let c = row.carried.as_mut().expect("carried");
        mark(&mut c.taken, &c.wakes, &acks.iter().map(|n| id(*n)).collect::<Vec<_>>());
        match result { 0 => {}, 1 => { c.end = Some(HarnessEnd::Ended); c.streams = vec![StreamMark { used_a_secret: false }]; }, _ => c.end = Some(HarnessEnd::Failed { word: Name::new("seatattach.tests_failed") }) }
        row.attached = attached;
        let next = SeatRun { landed: 1, left: Some(Vec::new()), ..first };
        let at = Moment(10 + gap);
        let once = hand_over(&mut row, next.clone(), at, lease_of(0), kept(), None).expect("answered");
        let after_once = row.clone();
        let twice = hand_over(&mut row, next, at, lease_of(0), kept(), None).expect("answered again");
        prop_assert_eq!(&twice.0, &once.0, "the same answer");
        prop_assert!(!twice.1, "the repeat writes nothing");
        prop_assert_eq!(&row, &after_once);
        if !matches!(once.0.end, SeatEnd::Parked { .. }) {
            prop_assert_eq!(row.handed, 7 + count as u64, "the wakes enter the cursor's base once");
            prop_assert!(row.carried.is_none() && row.ended.is_some(), "one end");
        }
    }

    /// Any order of attach (by the attacher or another person), hand-over, ack, result, detach and gaps reaches no
    /// state from which no attach can land: a detached attachment carries no try, and after a detach (when one stands)
    /// an attach by whoever may attach lands. The dispatcher of the property keeps its own record: it hands no new try
    /// of a run it was answered an end for or refused (that run is over). Every try of a run that ended on the seat
    /// unheard (a detach ended it, or a try of another run came) is answered with its kept end: never refused, never
    /// carried again. No end is dropped: six runs against a kept set of 1 to 3 reach the bound, where a new run is
    /// given back (nothing changes, its run may come again), and the kept ends with the carried try stay within it.
    #[test]
    fn no_order_of_moves_reaches_a_state_from_which_no_attach_lands(moves in proptest::collection::vec(a_move(), 0..60), kept in 1usize..4) {
        let (owner, other) = (id(1_001), id(1_009));
        let mut row = a_row();
        let mut at = 0u64;
        let mut over: BTreeSet<Id> = BTreeSet::new();
        let mut unheard: BTreeMap<Id, SeatEnded> = BTreeMap::new();
        for m in moves {
            match m {
                Move::Attach(by_owner) => if let Ok(next) = lease::attach(Some(&row), row.agent, if by_owner { owner } else { other }, "a tool".into(), row.place.clone(), Moment(at)) { row = next },
                Move::Hand(run, landed) => {
                    let request = a_try(landed, run);
                    if !over.contains(&request.id) {
                        let kept_end = unheard.remove(&request.id);
                        let carried_before = row.carried.clone();
                        let before = row.clone();
                        match hand_over(&mut row, request.clone(), Moment(at), 100, kept, None) {
                            Ok((answer, _)) if answer.end == SeatEnd::GaveBack => {
                                prop_assert!(kept_end.is_none(), "a run kept with its end is answered with it");
                                prop_assert_eq!(&row, &before, "a give-back changes nothing");
                                prop_assert!(row.unanswered.len() + usize::from(row.carried.is_some()) >= kept, "given back only at the bound");
                            }
                            Ok((answer, _)) => {
                                if let Some(end) = kept_end.as_ref() {
                                    prop_assert_eq!(&answer, end, "the kept end of a run that ended unheard");
                                    prop_assert_eq!(&row.carried, &carried_before, "a run that ended once is never carried again");
                                }
                                if !matches!(answer.end, SeatEnd::Parked { .. }) { over.insert(request.id); }
                            }
                            Err(refusal) => {
                                prop_assert!(kept_end.is_none(), "a run kept with its end is answered, not refused: {:?}", refusal);
                                over.insert(request.id);
                            }
                        }
                    }
                }
                Move::Ack(run, w) => { let _ = lease::ack(&mut row, &a_try(0, run).id, &[id(w)], Moment(at)); }
                Move::Result(run, ok) => { let end = if ok { HarnessEnd::Ended } else { HarnessEnd::Failed { word: Name::new("seatattach.tests_failed") } }; let _ = lease::result(&mut row, &a_try(0, run).id, end, &[], Moment(at)); }
                Move::Detach => if row.attached {
                    lease::detach(&mut row);
                    prop_assert!(row.carried.is_none(), "a detach clears the carry in its own write");
                },
                Move::Gap(ms) => at += ms,
            }
            prop_assert!(row.attached || row.carried.is_none(), "a detached attachment carries no try");
            prop_assert!(row.unanswered.len() + usize::from(row.carried.is_some()) <= kept, "the kept ends and the carried try stay within the key");
            // Every end the row keeps unheard is the end that run's next try is answered with.
            for e in &row.unanswered {
                unheard.entry(e.id).or_insert_with(|| e.answer.clone());
            }
            let mut probe = row.clone();
            if probe.attached { lease::detach(&mut probe); }
            for by in [owner, other] {
                prop_assert!(lease::attach(Some(&probe), probe.agent, by, "a tool".into(), probe.place.clone(), Moment(at)).is_ok(), "after a detach an attach lands");
            }
        }
    }
}

/// The declaration as the Gate compares it at `pack.accept_upgrade`, pinned with its VERSION (row pack-declaration-pin).
/// A changed declaration fails here: raise VERSION, then pin again.
#[test]
fn declaration_pin() {
    declaration_pin::holds(
        &[crate::declaration()],
        "0.2.0 756640d2f17fd3b35090477cc0fb54ae6e6e6b3b2e45ffd719b3d4936aedfdd1",
    );
}

#[path = "../../declaration_pin.rs"]
mod declaration_pin;
