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
    assert!(!judge(&b, None, &held_by_a), "a reader for no person passes no named term");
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
    let room = id("room");
    let first = human(id("first"));
    let made = RoomRoster::make(room, at().place, RoomRoles::shipped(), &first, Moment(1)).unwrap().roster;
    let joined = made.add(&first, id("left"), History::Full, None, Moment(2)).unwrap().roster;
    let left = joined.remove_by(&first, VaultStanding::Other, id("left"), Moment(7)).unwrap().roster;
    for history in [History::Full, History::FromNow] {
        let bytes = left.add(&first, id("late"), history, None, Moment(8)).unwrap().roster.to_bytes();
        let on = |of, person, written| member_now_or_at(of, Some(&bytes), None, person, written);
        let admits = |of, who: &str, written| {
            let row = HeldAt { written: Moment(written), ..at() };
            row_readers_admit(&member(who, level::RESTRICTED), Some(id(who)), &Readers::roster(of), row, &on)
        };
        for who in ["first", "late", "never", "left"] {
            for when in [5, 7, 9] {
                let allowed = matches!(who, "first" | "late") || (who == "left" && when < 7);
                assert_eq!(admits(room, who, when), allowed, "{who} at {when}");
            }
        }
        assert!(!admits(id("another room"), "first", 5));
    }
    for missing in [None, Some(&[0xff][..])] {
        assert!(!member_now_or_at(room, missing, None, id("first"), Moment(5)));
    }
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

#[test]
fn row_readers_field_enforces_tier_a_never_tier_b() {
    use super::field_admits_clamped;
    use crate::disclosure::{Clamp, DisclosureProfile, DisclosureSurface, Tier};
    use core_rows::scope::Axis;

    let whole = Place::whole_world(world());
    let room = Place { relationship: Axis::One(id("room-tier-a")), ..whole };
    let family = Place { facet: Axis::One(id("family-tier-a")), ..whole };
    let private = (HeldAt { place: family, ..at() }, level::PRIVATE);
    let public = (HeldAt { place: room, ..at() }, level::PUBLIC);
    let host = owner();
    let guest = reader_scope(id("guest"), Moment(9), Proved::Sights(&[Sight {
        place: room, window: Window::ALWAYS, floor: level::PUBLIC,
    }]));
    let pair = [guest];
    let profile = DisclosureProfile::OwnerPresentTierB;
    let shared = Clamp::with_profile(&host, Some(&host), &pair, profile);
    let alone = Clamp::with_profile(&host, Some(&host), &[], profile);
    let all = Clamp::with_profile(&host, Some(&host), &pair, DisclosureProfile::MeetAllReaders);
    let peers = Clamp::with_profile(
        &member("alice", level::PRIVATE), None, &[member("bob", level::PRIVATE)], profile,
    );

    let (owner, guest, bob) = (Some(id("owner")), Some(id("guest")), Some(id("bob")));
    let both = Readers::named([id("owner"), id("guest")]);
    let owner_only = Readers::named([id("owner")]);
    let empty = Readers::named([]);
    let band = Readers::level(level::PRIVATE);
    let roster = Readers::roster(id("roster-room"));
    let room_host = |of, person, _| of == id("roster-room") && person == id("owner");
    let room_both = |of, person, _| of == id("roster-room") && [id("owner"), id("guest")].contains(&person);
    let alice = Readers::named([id("alice")]).meet(&band);
    let together = Readers::named([id("alice"), id("bob")]).meet(&band);

    for surface in [
        DisclosureSurface::RowRead, DisclosureSurface::DerivedResult,
        DisclosureSurface::ViewerRead, DisclosureSurface::StreamRevalidation,
    ] {
        let check = |scope, person, field, (held, band), on: &dyn Fn(Id, Id, Moment) -> bool| {
            let v = field_admits_clamped(scope, surface, Tier::B, person, field, held, band, on);
            (v.admitted, v.presence_notice)
        };
        assert_eq!(check(&shared, owner, None, private, &on_no_roster), (true, true));
        for (scope, who, field, at, admitted) in [
            (&shared, owner, &both, private, false),
            (&shared, guest, &both, private, false),
            (&shared, None, &both, private, false),
            (&shared, guest, &owner_only, public, false),
            (&shared, None, &owner_only, public, false),
            (&shared, owner, &empty, public, false),
            (&shared, owner, &band, public, false),
            (&all, guest, &owner_only, public, false),
            (&alone, owner, &empty, private, true),
            (&shared, guest, &both, public, true),
            (&peers, bob, &together, private, true),
            (&peers, bob, &alice, private, false),
        ] {
            let verdict = check(scope, who, Some(field), at, &on_no_roster);
            assert_eq!(verdict, (admitted, false), "{surface:?} {who:?} {field:?}");
        }
        assert_eq!(check(&shared, guest, Some(&roster), public, &room_host), (false, false));
        assert_eq!(check(&shared, guest, Some(&roster), public, &room_both), (true, false));
    }
}
