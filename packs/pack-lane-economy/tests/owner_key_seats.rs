//! A seat over the lane's cap is the Owner's to give (`lane.owner_open.family.seat`), on the pinned track and on any
//! other; no opening adds room for a new idea, or money.

use core_gate::core_body::part_a::setting::{SET, SlotValue};
use core_grant::{Holder, Reach};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{owner_open_key, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::{Axis, Place};
use core_vault::log::log_place;
use pack_lane_economy::forms::*;
use pack_lane_economy::policy::Track;
use pack_lane_economy::{body, declaration, keys, verbs, words};
use proofs_host::openings::{Openings, plain};
use proofs_host::{Build, SettingPlace, Vault, refused};

const TEST: Purpose = Purpose::new("lane.owner_key_seats_test");
const PARENT_CHAIN: Name = Name::new("project.read_parent_chain");

thread_local! {
    // Openings passes the vault and call number, but not the lane, to the seat builder.
    static LANE: std::cell::Cell<Option<Place>> = const { std::cell::Cell::new(None) };
}

fn project_id(place: Place) -> Id {
    let Axis::One(project) = place.project else {
        panic!("a project: {place:?}")
    };
    project
}

/// A lane whose every demand or interest seat is over its cap.
fn lane(v: &mut Vault, allowance: i64) -> Place {
    let place = v.start_project("compute lane", Id::of(TEST, &[b"world"]));
    LANE.set(Some(place));
    let lane = project_id(place);
    for (key, value) in [
        (keys::PERIOD, Value::Int(86_400)),
        (keys::ALLOWANCE, Value::Int(allowance)),
        (
            keys::RUNGS,
            Value::List(vec![Value::Int(1_000), Value::Int(4_000)]),
        ),
        (keys::PINNED, Value::Int(250)),
        (keys::PINNED_TRACK, Value::Name(Name::new("interest"))),
        (keys::FLOOR_ARMS, Value::Int(2)),
        (keys::SEAT_CAP, Value::Int(0)),
        (keys::PINNED_SEAT_CAP, Value::Int(0)),
        (keys::RESERVE, Value::Int(0)),
        (keys::NEW_IDEA_SLOTS, Value::Int(1)),
    ] {
        let slot = SlotValue {
            key,
            place: SettingPlace::Project(lane),
            value,
        };
        let set = v.owner_answer(SET, &slot, place);
        v.done_or_confirmed(set, &SET);
    }
    place
}

fn seat(v: &mut Vault, track: Track, n: u32) -> SeatArgs {
    let lane = LANE.get().expect("the lane is set up before its seats");
    let child = v.start_child_project(&format!("family {track:?} {n}"), lane, lane.world);
    let family = project_id(child);
    SeatArgs { family, track }
}

#[test]
fn owner_key_seats() {
    for (track, closed) in [
        (Track::Interest, words::PINNED_SEAT_IS_OWNERS),
        (Track::Demand, words::NO_SEAT_FREE),
    ] {
        Openings::of(declaration(), body())
            .ordinary(&[verbs::GET, powers::READ, PARENT_CHAIN], log_place())
            .placed(|v| lane(v, 2_000_000))
            .verb(verbs::SEAT, closed, move |v, n| plain(&seat(v, track, n)))
            .hold();
    }
}

#[test]
fn an_opening_lifts_the_cap_alone() {
    let mut v = Vault::open(Build::default().with_pack(declaration(), body()));
    v.install(&declaration());
    v.never_ask_for_reversible_work();
    // a quarter of 10,000 s is pinned: one interest seat of 2,000 s is paid for, a second is not
    let lane = lane(&mut v, 10_000);
    let lead = v.let_in("Lead", None);
    let own = [verbs::SEAT, verbs::GET, powers::READ];
    v.grant(Holder::person(lead.person), None, &own, Reach::Vault);
    v.grant(
        Holder::person(lead.person),
        None,
        &[core_pack_api::act_power_name(verbs::SEAT.as_str()).unwrap()],
        Reach::Vault,
    );
    for (track, full) in [
        (Track::NewIdea, words::NO_SEAT_FREE),
        (Track::Interest, words::POLICY_REFUSED),
    ] {
        let first = seat(&mut v, track, 1);
        let _: SeatOutcome = v.done_by(Some(lead.key), verbs::SEAT, &first, lane);
        let second = seat(&mut v, track, 2);
        for who in [None, Some(lead.key)] {
            let frame = plain(&second);
            assert_eq!(refused(v.call(who, verbs::SEAT, frame, lane)).word, full);
        }
        let moved = SeatArgs {
            family: first.family,
            track: Track::Demand,
        };
        let stands = v.owner_answer(verbs::SEAT, &moved, lane);
        assert_eq!(refused(stands).word, words::SEAT_STANDS);
    }
    let nowhere = SeatArgs {
        family: Id::of(TEST, &[b"not a project"]),
        track: Track::Interest,
    };
    let missing = v.owner_answer(verbs::SEAT, &nowhere, lane);
    assert_eq!(refused(missing).word, words::FAMILY_NOT_UNDER_LANE);
}
