//! The context rooms `model.offers` tells a seat are the rooms its own sends are made with (row
//! `seat-offers-show-context-room`).
//!
//! One holder at one place, through the real `oneiron` program and the real home packs: the holder
//! reads `model.offers` for the role its seat asks for, then `dispatch.advance` enters the real `loop`
//! seat, whose walk hands a `SlotRequest` to the filler of each offer it attempts. Offer by offer and
//! in order, the room in the request the filler heard is the room the holder was told.
//!
//! The role is bound to what a wrong figure would trip over: a smaller model that is not ready on this
//! machine stands FIRST, two offers name one model, one model's row states no room, and one model has
//! a second row nearer the holder. The first offers attempted fail, so a later one answers.

mod seat_window_support;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Row, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use host_node::Host;
use pack_agent_dispatch::forms::{Advance, Advanced, Cause, SeatEnd, WakeArgs};
use pack_agent_dispatch::verbs as dispatch_verbs;
use pack_agent_loop::outside::MODEL_ROLE;
use pack_model_routing::forms::{
    Bind, Bound, CacheWindows, CallKind, Failure, FailureClass, Finish, Locality, Model, ModelHere,
    Offer, OffersAsked, OffersShown, OffersShownOnRoutes, OffersWithContexts, PaidBy, Part,
    PassedOver, Prices, Provider, ROUTE_NAME_PREFIX, Season, SlotAnswer, SlotDescribed,
    SlotRequestOnRoute, Terminal, Unable, names,
};
use pack_model_routing::{kinds as model_kinds, port, verbs as model_verbs};
use seat_window_support::{
    AgentSeat, DoorSession, SeatWindowVault, accepted_fact_key, count_table, scan_table, test_id,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

/// The provider of the offers that are reached at a host, and the one of this machine's own models.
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

const ROOM_SLOT: Name = Name::new("room_slot");
const DESCRIBE: Name = Name::new("room_slot.describe");
const SERVE: Name = Name::new("room_slot.serve");
const REQUEST_HEARD: Name = Name::new("room_slot.request_heard");
const UNREADABLE: Name = Name::new("room_slot.unreadable");

/// The filler of `model.slot` behind every offer here. Of each request it is handed it keeps the offer
/// the route names and the room in the request's limits; it fails at the offers it is told to.
#[derive(Clone, Default)]
struct RoomSlot {
    heard: Arc<Mutex<Vec<(String, u64)>>>,
    failing: Arc<Mutex<BTreeMap<String, FailureClass>>>,
}

impl RoomSlot {
    fn fails_at(&self, offers: &[(&str, FailureClass)]) {
        let failing = offers.iter().map(|(offer, why)| (offer.to_string(), *why));
        *self.failing.lock().expect("failing lock") = failing.collect();
    }

    /// The offers attempted since the last look, in order, each with the room its request carried.
    fn take_heard(&self) -> Vec<(String, u64)> {
        std::mem::take(&mut self.heard.lock().expect("heard lock"))
    }

    fn declaration() -> Declaration {
        let mut d = Declaration::new(ROOM_SLOT, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: REQUEST_HEARD,
            guarded: false,
        }];
        let describe = VerbDecl::read(DESCRIBE, names::NOTHING, names::SLOT_DESCRIBED)
            .filling(port::SLOT, port::DESCRIBE);
        let mut serve = VerbDecl::write(
            SERVE,
            names::SLOT_REQUEST,
            names::SLOT_ANSWER,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[REQUEST_HEARD],
        )
        .filling(port::SLOT, port::SERVE);
        // The seat's call is off the record: only a filler whose answer the Gate keeps nowhere is asked.
        serve.answer_not_kept = true;
        d.verbs = vec![describe, serve];
        d.ports_filled = vec![port::SLOT];
        d.grant_asked.powers = [DESCRIBE, SERVE].into_iter().collect();
        d.words.error_words = vec![UNREADABLE];
        d
    }
}

impl CompiledBody for RoomSlot {
    fn pin(&self) -> Pin {
        RoomSlot::declaration().pin()
    }

    fn call(
        &self,
        name: &Name,
        _: &ActContext,
        _: &dyn View,
        input: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let unreadable = |_| Refusal::new(UNREADABLE, "the input is not the port's form");
        let args = postcard::from_bytes::<ActInput>(input)
            .map_err(unreadable)?
            .args;
        if name == &DESCRIBE {
            // The one model of this machine's own is known here and not loaded.
            let attic = ModelHere {
                model: ATTIC.to_owned(),
                ready: false,
                kinds: vec![CallKind::Generate],
            };
            return Ok(answered(&SlotDescribed {
                models: vec![attic],
                serve_keeps_no_answer: true,
            }));
        }
        let SlotRequestOnRoute {
            request,
            route_name,
        } = postcard::from_bytes(&args).map_err(unreadable)?;
        let offer = route_name
            .strip_prefix(ROUTE_NAME_PREFIX)
            .expect("the route names its offer");
        let fails = self
            .failing
            .lock()
            .expect("failing lock")
            .get(offer)
            .copied();
        let heard = (offer.to_owned(), request.limits.context_tokens);
        self.heard.lock().expect("heard lock").push(heard);
        let served = || SlotAnswer::Served {
            // No program is in it: the step closes unreadable and the run parks for its next step.
            parts: vec![Part::Text {
                text: "```".to_owned(),
                signature: None,
            }],
            terminal: Terminal {
                finish: Finish::Stop,
                usage: None,
                model_answered: None,
                partial: None,
            },
        };
        let answer = fails.map_or_else(served, |why| SlotAnswer::Failed(Failure::of(why)));
        Ok(answered(&answer))
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

fn answered(form: &impl Serialize) -> Answer {
    Answer {
        output: postcard::to_allocvec(form).expect("plain data"),
        ..Answer::default()
    }
}

/// A form read whole: no byte stands after it.
fn whole<T: DeserializeOwned>(bytes: &[u8]) -> T {
    let (form, after) = postcard::take_from_bytes(bytes).expect("the bytes read as the form");
    assert!(after.is_empty(), "{} bytes after the form", after.len());
    form
}

fn model(id: &str, room: u64) -> Model {
    Model {
        id: id.to_owned(),
        kinds: vec![CallKind::Generate],
        takes_images: false,
        takes_audio: false,
        context_tokens: room,
        max_output_tokens: 1_000,
        prices: Prices::default(),
        descriptions: [
            "a model".to_owned(),
            String::new(),
            String::new(),
            String::new(),
        ],
        scores: Vec::new(),
        retires_at: None,
        abilities: Vec::new(),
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
            filler: ROOM_SLOT,
            locality: Locality::ThirdParty,
            host: host.map(str::to_owned),
            base_path: "/v1".to_owned(),
            login: None,
            codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_owned())]),
            requests_a_minute: 0,
            cache: CacheWindows::default(),
            prepaid: false,
            sends_output_cap: false,
            max_output_tokens: 0,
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
    let slot = RoomSlot::default();
    let mut opening = vault.build_opening();
    opening.compiled.push(RoomSlot::declaration());
    opening.bodies.push(Arc::new(slot.clone()));
    let mut host = proofs_host::open(opening);

    let (holder, task, attempt) = vault.serve(&mut host, |door| {
        door.install_objective_28_packs();
        door.install_pack(ROOM_SLOT.as_str());
        put_the_catalogue(door, house, desk);
        let powers = [dispatch_verbs::WAKE, dispatch_verbs::ADVANCE];
        let holder = door.enrol_agent("offered-rooms", house, &powers);
        let made = door.owner_call_done("scope.make_room", Some(desk), Value::Null);
        let room: Id = serde_json::from_value(made["output"].clone()).expect("room id");
        door.owner_call_done(
            "scope.add_to_room",
            Some(desk),
            json!({"room": room, "who": holder.person, "history": "Full", "role": null}),
        );
        let task = door.create_and_assign_task(desk, "Measure", "Fit the room.", holder.person);
        let taken = door.agent_take_task(&holder, desk, task);
        (holder, task, taken.attempt.expect("the first attempt"))
    });
    let cause = Cause {
        kind: Name::new("tasks.fact"),
        row: accepted_fact_key(&host, task, attempt),
    };
    let advance = |door: &DoorSession<'_>, expected: u64| -> Advanced {
        let args = Advance {
            cause: cause.clone(),
            expected,
        };
        let call = format!("offered-rooms-{expected}");
        let reply = door.cli_advance_stdin(&holder, desk, &args, Some(&call));
        assert!(reply.is_done(), "advance {expected} failed: {reply:?}");
        reply.decode_output()
    };

    // The holder's run opens its first step. Nothing was sent.
    vault.serve(&mut host, |door| {
        let wake = WakeArgs {
            agent: holder.person,
            cause: cause.clone(),
            line: None,
            class: None,
            job: None,
            from: None,
        };
        let woken = door.cli_wake_raw(&holder, desk, &wake);
        assert!(woken.is_done(), "dispatch.wake failed: {woken:?}");
        advance(door, 0);
    });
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
