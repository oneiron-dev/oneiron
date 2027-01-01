//! The room shown by `model.offers` must match what the slot actually receives, even
//! across failed attempts, two names for one model, and a nearer row at the desk.
use core_pack_api::base::{hex, register::Name};
use core_pack_api::rows::{
    scope::{Axis, Place},
    store::Row,
};
use host_node::Host;
use pack_agent_dispatch::forms::SeatEnd;
use pack_agent_dispatch::verbs as dispatch_verbs;
use pack_agent_loop::outside::MODEL_ROLE;

use crate::seat_window_support::{
    AgentSeat, DoorSession, SEAT_PACKS, SeatWindowVault, count_table, room::Room, scan_table,
    scripted_catalogue, test_id,
};
use pack_model_routing::forms::{
    Bind, Bound, CallKind, FailureClass, Model, Offer, OffersAsked, OffersShown,
    OffersShownOnRoutes, OffersWithContexts, PaidBy, PassedOver, Provider, Season, Unable,
};
use pack_model_routing::{kinds as model_kinds, verbs as model_verbs};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
const HOSTED: &str = "rooms-hosted";
const ON_THIS_MACHINE: &str = "rooms-here";

const ATTIC: &str = "offer-attic";
const WIDE: &str = "offer-wide";
const WIDE_TOO: &str = "offer-wide-too";
const UNSTATED: &str = "offer-unstated";
const MID: &str = "offer-mid";

/// The role's offers in the order it tries them: the offer, its model, its provider.
const ROLE: [(&str, &str, &str); 5] = [
    (ATTIC, "family/attic", ON_THIS_MACHINE),
    (WIDE, "family/wide", HOSTED),
    (WIDE_TOO, "family/wide", HOSTED),
    (UNSTATED, "family/unstated", HOSTED),
    (MID, "family/mid", HOSTED),
];

/// The room each model's row states, put at the house. `family/unstated` states none.
const ROOMS: [(&str, u64); 4] = [
    ("family/attic", 8_000),
    ("family/wide", 200_000),
    ("family/unstated", 0),
    ("family/mid", 64_000),
];

/// The room of the second row of `family/mid`, put at the desk: nearer the holder, so the one in force.
const MID_AT_THE_DESK: u64 = 32_000;
/// A form read whole: no byte stands after it.
fn whole<T: DeserializeOwned>(bytes: &[u8]) -> T {
    let (form, after) = postcard::take_from_bytes(bytes).expect("the bytes read as the form");
    assert!(after.is_empty(), "{} bytes after the form", after.len());
    form
}

fn model(id: &str, room: u64) -> Model {
    Model {
        id: id.to_owned(),
        context_tokens: room,
        ..scripted_catalogue().1
    }
}
/// The catalogue, put by the Owner: everything at the house, and one model's nearer row at the desk.
fn put_the_catalogue(door: &DoorSession<'_>, house: Place, desk: Place) {
    let put = |verb: Name, place: Place, row: Value| {
        door.owner_call_done(verb.as_str(), Some(place), row);
    };
    for (name, host) in [(HOSTED, Some("rooms.invalid")), (ON_THIS_MACHINE, None)] {
        let provider = Provider {
            name: name.to_owned(),
            host: host.map(str::to_owned),
            ..scripted_catalogue().0
        };
        put(model_verbs::PROVIDER_PUT, house, json!(provider));
    }
    for (id, room) in ROOMS {
        put(model_verbs::MODEL_PUT, house, json!(model(id, room)));
    }
    let nearer = model("family/mid", MID_AT_THE_DESK);
    put(model_verbs::MODEL_PUT, desk, json!(nearer));
    for (name, model, provider) in ROLE {
        let offer = Offer {
            name: name.to_owned(),
            model: model.to_owned(),
            provider: provider.to_owned(),
            wire_model: name.to_owned(),
            kinds: vec![CallKind::Generate],
            paid: PaidBy::Free,
        };
        put(model_verbs::OFFER_PUT, house, json!(offer));
    }
    let offers = ROLE.iter().map(|(offer, ..)| offer.to_string()).collect();
    let season = Season {
        name: "latest".to_owned(),
        roles: BTreeMap::from([(MODEL_ROLE.to_owned(), offers)]),
        replaced: None,
    };
    put(model_verbs::SEASON_PUT, house, json!(season));
    put(model_verbs::HERE_REPORT, house, Value::Null);
}

/// The question a seat's own walk is bound by: its role, for Generate.
fn asked() -> OffersAsked {
    OffersAsked {
        bind: Bind::Role(MODEL_ROLE.to_owned()),
        kind: CallKind::Generate,
    }
}

/// What `model.offers` tells the holder at `place`. The answer is read whole, and every reader from
/// before the contexts still reads its own part of the same bytes, the Door's text form among them.
fn told(door: &DoorSession<'_>, holder: &AgentSeat, place: Place) -> OffersWithContexts {
    let reply = door.cli_call_raw(holder, model_verbs::OFFERS.as_str(), place, &asked());
    assert!(reply.is_done(), "model.offers failed: {reply:?}");
    let bytes = reply.output_raw_bytes();
    let told: OffersWithContexts = whole(&bytes);
    let on_routes: OffersShownOnRoutes = reply.decode_output();
    assert_eq!(on_routes, told.offers);
    let shown: OffersShown = reply.decode_output();
    assert_eq!(shown, told.offers.offers);
    let text = &reply.json.as_ref().expect("json reply")["output"];
    assert_eq!(text, &json!(shown), "the Door's text of the answer");
    told
}

/// Each able offer with the room told for it, in the order a walk tries them.
fn rooms(told: &OffersWithContexts) -> Vec<(String, u64)> {
    let able = &told.offers.offers.able;
    assert_eq!(told.contexts.len(), able.len(), "one room an able offer");
    let names = able.iter().map(|able| able.offer.clone());
    names.zip(told.contexts.iter().copied()).collect()
}

fn pairs(of: &[(&str, u64)]) -> Vec<(String, u64)> {
    of.iter()
        .map(|(offer, room)| (offer.to_string(), *room))
        .collect()
}

/// Every row the model pack keeps, of every kind it declares.
fn kept(host: &Host) -> Vec<(Name, Vec<u8>, Row)> {
    let mut kept = Vec::new();
    for kind in pack_model_routing::declaration().kinds {
        for (key, row) in scan_table(host, &kind.name) {
            kept.push((kind.name.clone(), key, row));
        }
    }
    kept
}

#[test]
fn offered_rooms_match_the_real_attempts() {
    let vault = SeatWindowVault::new("world-offered-rooms", 500_000);
    let house = vault.place;
    let desk = Place {
        relationship: Axis::One(test_id("offered-rooms-desk")),
        ..house
    };

    let slot = &vault.slot;
    slot.offline(ATTIC);
    slot.push_text_reply("```");
    slot.push_text_reply("```");
    let mut host = vault.open();
    let (holder, task, attempt) = vault.serve(&mut host, |door| {
        door.install(SEAT_PACKS);
        put_the_catalogue(door, house, desk);
        let powers = [dispatch_verbs::WAKE, dispatch_verbs::ADVANCE];
        let holder = door.enrol_agent("offered-rooms", house, &powers);
        Room::new(door, desk).add(door, &holder, "Full");
        let task = door.create_and_assign_task(desk, "Measure", "Fit the room.", holder.person);
        let taken = door.agent_take_task(&holder, desk, task);
        (holder, task, taken.attempt.expect("the first attempt"))
    });
    let cause = vault.wake_task(&mut host, &holder, desk, task, attempt);
    let advance = |door: &DoorSession<'_>, expected| {
        let name = format!("offered-rooms-{expected}");
        door.advance_task(&holder, desk, &cause, expected, &name)
    };
    vault.serve(&mut host, |door| advance(door, 0));
    assert_eq!(slot.take_heard(), []);

    // Told before the send: a room for each offer that can be tried and none for the small one that
    // cannot, though it stands first. The read writes nothing, the place's fill turn included.
    let before = kept(&host);
    let first = vault.serve(&mut host, |door| told(door, &holder, desk));
    assert!(kept(&host) == before, "model.offers wrote a row");
    assert_eq!(count_table(&host, &model_kinds::FILL), 0);
    let not_ready = PassedOver {
        offer: ATTIC.to_owned(),
        why: Unable::NotReadyHere,
    };
    assert_eq!(first.offers.offers.unable, [not_ready]);
    let every_able = [
        (WIDE, 200_000),
        (WIDE_TOO, 200_000),
        (UNSTATED, 0),
        (MID, MID_AT_THE_DESK),
    ];
    assert_eq!(rooms(&first), pairs(&every_able));

    // The real send: three offers fail and the fourth answers. Each request carried the room told.
    slot.fails_at(&[
        (WIDE, FailureClass::RateLimited),
        (WIDE_TOO, FailureClass::Auth),
        (UNSTATED, FailureClass::Auth),
    ]);
    let sent = vault.serve(&mut host, |door| advance(door, 1));
    assert_eq!(slot.take_heard(), rooms(&first));

    // The next step of the same run. The rate limited offer rests now, so the rooms told are those of
    // the offers left, and the walk answers at the second of them: the last is told and not attempted.
    let SeatEnd::Parked { after_ms, .. } = sent.seat.end else {
        panic!("an unreadable reply parks the run: {:?}", sent.seat);
    };
    vault.machine.later(after_ms);
    vault.serve(&mut host, |door| advance(door, 2));
    slot.fails_at(&[(WIDE_TOO, FailureClass::Auth)]);
    let second = vault.serve(&mut host, |door| told(door, &holder, desk));
    assert_eq!(rooms(&second), pairs(&every_able[1..]));
    vault.serve(&mut host, |door| advance(door, 3));
    assert_eq!(slot.take_heard(), rooms(&second)[..2]);

    // The room is the resolved model's: at the house, where the nearer row is not in force, the house's.
    let at_the_house = vault.serve(&mut host, |door| {
        door.owner_call_done(model_verbs::OFFERS.as_str(), Some(house), json!(asked()))
    });
    let raw = at_the_house["output_raw"].as_str().expect("output_raw");
    let at_the_house: OffersWithContexts = whole(&hex::decode_vec(raw).expect("hex"));
    assert_eq!(rooms(&at_the_house).last(), pairs(&[(MID, 64_000)]).last());

    // `model.bind` answers what it did: the same offers, with no route and no room, and it is the one
    // that keeps the place's fill turn, which the walks above were bound under.
    assert_eq!(count_table(&host, &model_kinds::FILL), 1);
    let bound = vault.serve(&mut host, |door| {
        door.cli_call_raw(&holder, model_verbs::BIND.as_str(), desk, &asked())
    });
    assert!(bound.is_done(), "model.bind failed: {bound:?}");
    let bound: Bound = whole(&bound.output_raw_bytes());
    assert_eq!(bound.offers, second.offers.offers);
    host.close();
}
