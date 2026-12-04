//! The declaration and the pure parts, with properties: a harness reading page by page from its cursor takes every
//! wake of the try once and none twice; an ack marks each wake of the try once; the lease ends only after it lapsed;
//! the same hand-over twice gives one carry and one end.

use crate::forms::{AttachmentRow, Cause, HarnessEnd, MessageClass, RunRef, SeatEnd, SeatRun, StreamMark, WakeCarried};
use crate::lease::{gone, hand_over, mark, page_from, undone};
use crate::{ATTACHMENT_ROWS, declaration, verbs};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::Access;
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use proptest::prelude::*;
use std::collections::BTreeSet;

fn id(n: u32) -> Id {
    Id::of(Purpose::new("seatattach.tests"), &[&n.to_be_bytes()])
}

fn wake(n: u32) -> WakeCarried {
    WakeCarried { wake: id(n), cause: Cause { kind: Name::new("notes.note"), row: RowKey::by_id(Name::new("notes.note"), id(n)) }, class: MessageClass::FollowUp, caused_by: id(n) }
}

#[test]
fn the_declaration_holds_one_kind_five_verbs_three_entries_and_two_normal_keys() {
    let d = declaration::declaration();
    assert_eq!(d.kinds.len(), 1);
    assert_eq!(d.verbs.len(), 8);
    for verb in [verbs::ATTACH, verbs::DETACH, verbs::TAKE, verbs::ACK, verbs::RESULT] {
        assert!(d.verbs.iter().any(|v| v.name == verb && v.fills.is_none()), "{verb}");
    }
    assert_eq!(d.verbs.iter().filter(|v| v.fills.is_some()).count(), 3, "the three entries of dispatch.seat");
    assert_eq!(d.keys.len(), 2);
    assert!(d.keys.iter().all(|k| k.set_by != core_pack_api::decls::setting::SetBy::Risky), "ruling (a): the keys are NORMAL");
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
    assert!(matches!(verb(verbs::TAKE).access, Access::Read), "a take is a read: it renews no lease");
    assert_eq!(verb(verbs::ACK).effects, vec![ATTACHMENT_ROWS]);
}

/// Fixed cases, not the formula again: a lease of 0 or below reads as the default; a gap equal to the lease is not
/// gone, one past it is.
#[test]
fn the_lease_ends_one_past_its_length_and_a_lease_of_zero_reads_as_the_default() {
    let default = declaration::LEASE_MS as u64;
    assert!(!gone(Moment(1_000), Moment(1_000 + 500), 500));
    assert!(gone(Moment(1_000), Moment(1_000 + 501), 500));
    assert!(!gone(Moment(0), Moment(default), 0));
    assert!(gone(Moment(0), Moment(default + 1), 0));
    assert!(!gone(Moment(0), Moment(default), -5));
    assert!(!gone(Moment(u64::MAX - 1), Moment(u64::MAX), 1), "no overflow at the end of the clock");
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
        let mut row = AttachmentRow { agent, by: id(1_001), harness: "a tool".into(), place: Place::whole_world(id(1_002)), attached: true, at: Moment(0), handed: 7, carried: None, ended: None };
        let first = SeatRun { run: RunRef::OfAgent { agent, n: 1 }, id: id(1_003), agent, landed: 0, wakes: (0..count).map(wake).collect(), line: None, recipe: None, wrap_at: None, child: None, left: None };
        let (parked, wrote) = hand_over(&mut row, first.clone(), Moment(10), 0).expect("carried");
        prop_assert!(wrote && matches!(parked.end, SeatEnd::Parked { .. }), "a new try is carried and parked");
        let carried = row.clone();
        prop_assert_eq!(hand_over(&mut row, first.clone(), Moment(10), 0).expect("again"), (parked, false), "one carry");
        prop_assert_eq!(&row, &carried);
        let c = row.carried.as_mut().expect("carried");
        mark(&mut c.taken, &c.wakes, &acks.iter().map(|n| id(*n)).collect::<Vec<_>>());
        match result { 0 => {}, 1 => { c.end = Some(HarnessEnd::Ended); c.streams = vec![StreamMark { used_a_secret: false }]; }, _ => c.end = Some(HarnessEnd::Failed { word: Name::new("seatattach.tests_failed") }) }
        row.attached = attached;
        let next = SeatRun { landed: 1, left: Some(Vec::new()), ..first };
        let at = Moment(10 + gap);
        let once = hand_over(&mut row, next.clone(), at, 0).expect("answered");
        let after_once = row.clone();
        let twice = hand_over(&mut row, next, at, 0).expect("answered again");
        prop_assert_eq!(&twice.0, &once.0, "the same answer");
        prop_assert!(!twice.1, "the repeat writes nothing");
        prop_assert_eq!(&row, &after_once);
        if !matches!(once.0.end, SeatEnd::Parked { .. }) {
            prop_assert_eq!(row.handed, 7 + count as u64, "the wakes enter the cursor's base once");
            prop_assert!(row.carried.is_none() && row.ended.is_some(), "one end");
        }
    }
}
