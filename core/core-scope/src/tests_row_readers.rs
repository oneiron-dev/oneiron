//! The judge of a row's readers field (D1): every term must admit the reader; a value only the Owner passes admits
//! nobody else; the Owner reads beside the judge; a reader who passes a meet passes each side; absence passes everyone.

use super::{HeldAt, field_admits, member_now_or_at, row_readers_admit, field_admits_as};
use crate::log::History;
use crate::reader::{Proved, reader_scope};
use crate::roles::RoomRoles;
use crate::room::RoomRoster;
use crate::test_values::{human, id};
use crate::{Moment, Place, ScopeValue, Sight, VaultStanding, Window, level};
use core_base::fingerprint::Id;
use core_rows::readers::{Readers, Term};
use proptest::prelude::*;

fn world() -> Id {
    id("w1")
}
fn at() -> HeldAt {
    HeldAt { place: Place::whole_world(world()), written: Moment(5) }
}
fn member(who: &str, floor: u8) -> ScopeValue {
    reader_scope(id(who), Moment(9), Proved::Sights(&[Sight { place: Place::whole_world(world()), window: Window::ALWAYS, floor }]))
}
fn owner() -> ScopeValue {
    reader_scope(id("owner"), Moment(9), Proved::Owner { worlds: &[world()] })
}
fn on_no_roster(_: Id, _: Id, _: Moment) -> bool {
    false
}

// Loss guarded: a pack reads a named-held row for a caller who is not named.
#[test]
fn a_pack_acting_for_an_unnamed_caller_is_refused_by_a_named_readers_field() {
    let pack = member("pack", level::RESTRICTED);
    let held = Readers::named([id("a")]).meet(&Readers::level(level::RESTRICTED));
    assert!(!field_admits_as(&pack, &member("b", level::RESTRICTED), Some(&held), at(), &on_no_roster), "the pack's sights pass place and band, but its caller is not named");
    assert!(field_admits_as(&pack, &member("a", level::RESTRICTED), Some(&held), at(), &on_no_roster), "the caller is named");
}

#[test]
fn every_term_must_admit_the_reader_and_the_owner_reads_beside_them() {
    let a = member("a", level::RESTRICTED);
    let b = member("b", level::RESTRICTED);
    let judge = |reader: &ScopeValue, person: Option<Id>, readers: &Readers| row_readers_admit(reader, person, readers, at(), &on_no_roster);
    let held_by_a = Readers::named([id("a")]);
    assert!(judge(&a, Some(id("a")), &held_by_a), "A is named");
    assert!(!judge(&b, Some(id("b")), &held_by_a), "B is not named");
    assert!(!judge(&b, Some(id("a")).filter(|_| false), &held_by_a), "a reader for no person passes no named term");
    assert!(judge(&member("agent of a", level::RESTRICTED), Some(id("a")), &held_by_a), "an agent passes as the person it acts for");
    assert!(!judge(&member("agent of a", level::RESTRICTED), Some(id("agent of a")), &held_by_a), "and never as itself");
    assert!(judge(&owner(), None, &held_by_a), "the Owner reads beside the judge");
    assert!(!judge(&a, Some(id("a")), &Readers::named([])), "the empty named set: nobody but the Owner");
    assert!(judge(&owner(), None, &Readers::named([])), "the Owner reads a row held by nobody");
    let sensitive = held_by_a.meet(&Readers::level(level::SENSITIVE));
    assert!(!judge(&member("a", level::PRIVATE), Some(id("a")), &sensitive), "A named, but A's sight does not reach the band");
    assert!(judge(&member("a", level::SENSITIVE), Some(id("a")), &sensitive), "A named and the sight reaches the band");
    assert!(!judge(&a, Some(id("a")), &Readers::level(level::SEALED)), "the sealed band: the Owner alone");
    assert!(!judge(&ScopeValue::nothing(id("a"), Moment(9)), Some(id("a")), &held_by_a), "a scope of no sight is shown nothing");
    let later: Readers = postcard::from_bytes(&postcard::to_allocvec(&vec![(9u32, vec![1u8])]).unwrap()).unwrap();
    assert!(matches!(later.terms(), [Term::Later { .. }]));
    assert!(!judge(&a, Some(id("a")), &later.meet(&held_by_a)) && judge(&owner(), None, &later), "a term this build does not know: the Owner alone");
}

#[test]
fn a_roster_term_admits_a_member_now_and_one_who_was_in_at_the_rows_moment() {
    let first = human(id("first"));
    let room = id("room");
    let r = RoomRoster::make(room, Place::whole_world(world()), RoomRoles::shipped(), &first, Moment(1)).unwrap().roster;
    let r = r.add(&first, id("left"), History::Full, None, Moment(2)).unwrap().roster;
    let r = r.add(&first, id("late"), History::Full, None, Moment(8)).unwrap().roster;
    let r = r.remove_by(&first, VaultStanding::Other, id("left"), Moment(7)).unwrap().roster;
    let bytes = r.to_bytes();
    let on = |of: Id, person: Id, written: Moment| member_now_or_at(of, Some(&bytes), None, person, written);
    let judge = |who: &str| row_readers_admit(&member(who, level::RESTRICTED), Some(id(who)), &Readers::roster(room), at(), &on);
    assert!(judge("first"), "in now and then");
    assert!(judge("left"), "one who left keeps what was written while in");
    assert!(judge("late"), "a member now");
    assert!(!judge("never"), "never in");
    assert!(!row_readers_admit(&member("first", level::RESTRICTED), Some(id("first")), &Readers::roster(id("another room")), at(), &on), "a term whose id is not this room's");
    assert!(!member_now_or_at(room, None, None, id("first"), Moment(5)), "no roster row admits no one");
}

// Guards against a pack handing a room-only row to a caller outside the room.
#[test]
fn a_roster_term_as_a_caller_admits_only_a_caller_on_the_roster_or_the_owner() {
    let room_only = Readers::roster(id("room"));
    let on = |_: Id, person: Id, _: Moment| person == id("insider");
    let reader = member("reader", level::RESTRICTED);
    assert!(field_admits_as(&reader, &member("insider", level::RESTRICTED), Some(&room_only), at(), &on), "the caller on the roster passes the roster term");
    assert!(field_admits_as(&reader, &owner(), Some(&room_only), at(), &on), "the Owner caller passes the roster term");
    assert!(!field_admits_as(&reader, &member("outsider", level::RESTRICTED), Some(&room_only), at(), &on), "a caller off the roster passes no roster term");
}

// Guards SP-3: a former member must not read a roster row written after their removal.
#[test]
fn a_roster_term_does_not_admit_a_former_member_for_a_row_written_after_their_removal() {
    let first = human(id("first"));
    let room = id("room");
    let r = RoomRoster::make(room, Place::whole_world(world()), RoomRoles::shipped(), &first, Moment(1)).unwrap().roster;
    let r = r.add(&first, id("left"), History::Full, None, Moment(2)).unwrap().roster;
    let r = r.remove_by(&first, VaultStanding::Other, id("left"), Moment(7)).unwrap().roster;
    let bytes = r.to_bytes();
    let on = |of: Id, person: Id, written: Moment| member_now_or_at(of, Some(&bytes), None, person, written);
    let judge = |who: &str, written: Moment| row_readers_admit(&member(who, level::RESTRICTED), Some(id(who)), &Readers::roster(room), HeldAt { written, ..at() }, &on);
    assert!(judge("left", Moment(5)), "written while in");
    assert!(!judge("left", Moment(9)), "written after removal");
    assert!(judge("first", Moment(9)), "still in now");
}

fn readers() -> impl Strategy<Value = Readers> {
    let person = (0..4u8).prop_map(|n| id(&format!("p{n}")));
    let term = prop_oneof![
        proptest::collection::vec(person.clone(), 0..3).prop_map(Readers::named),
        (0..2u8).prop_map(|n| Readers::roster(id(&format!("room{n}")))),
        prop_oneof![0..=level::RESTRICTED, Just(level::SEALED)].prop_map(Readers::level),
    ];
    proptest::collection::vec(term, 1..4).prop_map(|terms| terms.iter().skip(1).fold(terms[0].clone(), |a, b| a.meet(b)))
}

proptest! {
    #[test]
    fn a_reader_who_passes_a_meet_passes_each_side(a in readers(), b in readers(), who in 0..5u8, floor in 0..=level::RESTRICTED, rostered in proptest::collection::vec(0..4u8, 0..4)) {
        let person = (who < 4).then(|| id(&format!("p{who}")));
        let reader = member(&format!("p{who}"), floor);
        let on = |of: Id, p: Id, _: Moment| rostered.iter().any(|n| id(&format!("p{n}")) == p) && of == id("room0");
        let passes = |r: &Readers| row_readers_admit(&reader, person, r, at(), &on);
        if passes(&a.meet(&b)) {
            prop_assert!(passes(&a) && passes(&b));
        }
        prop_assert!(row_readers_admit(&owner(), None, &a.meet(&b), at(), &on), "the Owner passes every value");
        prop_assert!(field_admits(&reader, person, None, at(), &on), "absence passes everyone the place and band pass");
    }
}
