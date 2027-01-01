#[path = "lane/setup.rs"]
mod setup;
use core_grant::{Holder, Reach};
use core_pack_api::{
    base::register::Name,
    decls::{grant::powers, setting::Value},
    rows::scope::Place,
};
use pack_lane_economy::{
    body, declaration,
    forms::{SeatArgs, SeatOutcome},
    keys,
    policy::Track,
    verbs, words,
};
use proofs_host::{
    Vault,
    models::id,
    openings::{Openings, plain},
    refused,
};
use setup::*;
use std::{cell::OnceCell, rc::Rc};

fn capped(v: &mut Vault, allowance: i64) -> Place {
    let lane = v.start_project("compute lane", id("world"));
    configure(v, lane, allowance, 0, 0);
    set(v, lane, keys::PINNED_TRACK, Value::Name(Name::new("interest")));
    set(v, lane, keys::PINNED_SEAT_CAP, Value::Int(0));
    set(v, lane, keys::NEW_IDEA_SLOTS, Value::Int(1));
    lane
}

fn seat(v: &mut Vault, lane: Place, track: Track, n: u32) -> SeatArgs {
    let child = v.start_child_project(&format!("family {track:?} {n}"), lane, lane.world);
    SeatArgs { family: project(child), track }
}

#[test]
fn owner_key_seats() {
    for (track, closed) in [(Track::Interest, words::PINNED_SEAT_IS_OWNERS), (Track::Demand, words::NO_SEAT_FREE)]
    {
        let lane = Rc::new(OnceCell::new());
        let place = move |v: &mut Vault| *lane.get_or_init(|| capped(v, 2_000_000));
        let ordinary = [verbs::GET, powers::READ, Name::new("project.read_parent_chain")];
        Openings::of(declaration(), body())
            .ordinary(&ordinary, core_vault::log::log_place())
            .placed(place.clone())
            .verb(verbs::SEAT, closed, move |v, n| {
                let at_lane = place(v);
                plain(&seat(v, at_lane, track, n))
            })
            .hold();
    }
}

#[test]
fn an_opening_lifts_the_cap_alone() {
    let mut v = installed();
    v.never_ask_for_reversible_work();
    // One 2,000-second floor fits into the 2,500 pinned seconds.
    let lane = capped(&mut v, 10_000);
    let lead = v.let_in("Lead", None);
    let person = Holder::person(lead.person);
    v.grant(person, None, &[verbs::SEAT, verbs::GET, powers::READ], Reach::Vault);
    let power = core_pack_api::act_power_name(verbs::SEAT.as_str()).unwrap();
    v.grant(person, None, &[power], Reach::Vault);
    for (track, full) in [(Track::NewIdea, words::NO_SEAT_FREE), (Track::Interest, words::POLICY_REFUSED)] {
        let first = seat(&mut v, lane, track, 1);
        let _: SeatOutcome = v.done_by(Some(lead.key), verbs::SEAT, &first, lane);
        let second = seat(&mut v, lane, track, 2);
        for who in [None, Some(lead.key)] {
            assert_eq!(refused(v.call(who, verbs::SEAT, plain(&second), lane)).word, full);
        }
        let moved = SeatArgs { track: Track::Demand, ..first };
        assert_eq!(refused(v.owner_answer(verbs::SEAT, &moved, lane)).word, words::SEAT_STANDS);
    }
    let missing = SeatArgs { family: id("not a project"), track: Track::Interest };
    assert_eq!(refused(v.owner_answer(verbs::SEAT, &missing, lane)).word, words::FAMILY_NOT_UNDER_LANE);
}
