//! A signed member's read in a rooted vault, and a round trip at the live oneiron door.

use core_gate::core_body::part_a::scope::{
    ADD_TO_ROOM, History, MAKE_ROOM, Nothing, READ_ROOMS, RoomAdd, ScopeRoom,
};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Axis, Place};
use proofs_host::{Build, Machine, Vault, decode, done, output_of};
use serde_json::{Value, json};
use std::os::unix::net::UnixStream;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

fn id(name: &str) -> Id {
    Id::of(Purpose::new("test.scope_rooms"), &[name.as_bytes()])
}

fn make(vault: &mut Vault, place: Place) -> ScopeRoom {
    let frame = ActInput {
        place: Some(place),
        ..ActInput::default()
    };
    let made = vault.owner_frame(MAKE_ROOM, frame, place);
    let room = decode(&done(made, &MAKE_ROOM).0);
    ScopeRoom {
        room,
        place,
        in_now: true,
    }
}

#[test]
fn a_room_outside_the_members_rosters_changes_no_answer_byte() {
    let mut vault = Vault::open(Build::default());
    let world = Place::whole_world(id("world"));
    let at = |name| Place {
        relationship: Axis::One(id(name)),
        ..world
    };
    let member = vault.let_in("Ben", Some(world));
    let mut expected = ["A", "C"].map(|name| {
        let r = make(&mut vault, at(name));
        let add = RoomAdd {
            room: r.room,
            who: member.person.0,
            history: History::Full,
            role: None,
        };
        let frame = ActInput {
            place: Some(r.place),
            args: postcard::to_allocvec(&add).unwrap(),
            ..ActInput::default()
        };
        let answer = vault.owner_frame(ADD_TO_ROOM, frame, r.place);
        vault.done_or_confirmed(answer, &ADD_TO_ROOM);
        r
    });
    let read = |v: &mut Vault| {
        let answer = v.call_signed(&member.key, READ_ROOMS, &Nothing, world);
        done(answer, &READ_ROOMS).0
    };
    expected.sort_by_key(|r| r.room);
    let before = read(&mut vault);
    assert_eq!(decode::<Vec<ScopeRoom>>(&before), expected);
    make(&mut vault, at("B"));
    assert_eq!(read(&mut vault), before);
}

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");

struct Door {
    machine: Machine,
    host: Child,
}

impl Door {
    fn start() -> Self {
        let machine = Machine::new();
        let made = output_of(
            Command::new(PROGRAM)
                .arg("make")
                .arg(machine.data())
                .arg(machine.keys())
                .args(["--first-person", "Anne"]),
        );
        assert!(made.status.success(), "{made:?}");
        let host = Command::new(PROGRAM)
            .arg("run")
            .arg(machine.data())
            .arg(machine.keys())
            .spawn()
            .unwrap();
        let mut door = Self { machine, host };
        let start = Instant::now();
        while UnixStream::connect(door.machine.keys().join("door")).is_err() {
            assert!(door.host.try_wait().unwrap().is_none());
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(20));
        }
        door
    }

    fn client(&self, args: &[&str]) -> Value {
        let result = output_of(
            Command::new(PROGRAM)
                .env("ONEIRON_DOOR", self.machine.keys().join("door"))
                .args(args),
        );
        assert!(result.status.success(), "{args:?}: {result:?}");
        let reply: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(reply["answer"], "done", "{args:?}: {reply}");
        reply["output"].clone()
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
    }
}

#[test]
fn a_returned_place_goes_straight_back_to_talk_and_scope() {
    let door = Door::start();
    door.client(&["install", "talk"]);
    let world = Place::whole_world(id("world"));
    let whole = json!(world).to_string();
    let place = json!(Place {
        relationship: Axis::One(id("garden")),
        ..world
    });
    let room = door.client(&[
        "call",
        "scope.make_room",
        "--place",
        &place.to_string(),
        "null",
    ]);
    let post = json!({
        "placing": {
            "room": room, "thread": null, "head": null, "answers": null, "addressed": [],
            "once_for": null, "continues": null, "regenerates": null, "started_session": null
        },
        "parts": [{"text": "plant the beans", "quote": null}],
        "end": "Complete"
    });
    let posted = door.client(&[
        "call",
        "talk.turn.post",
        "--place",
        &place.to_string(),
        &post.to_string(),
    ]);

    let rooms = door.client(&["call", "scope.read_rooms", "--place", &whole]);
    assert_eq!(
        rooms,
        json!([{"room": room, "place": place, "in_now": true}])
    );
    assert_eq!(
        door.client(&["call", "scope.read_rooms", "--place", &whole, "null"]),
        rooms
    );

    let returned = rooms[0]["place"].to_string();
    let read = |verb: &str, args: Value| {
        door.client(&["call", verb, "--place", &returned, &args.to_string()])
    };
    let page = read(
        "talk.read.room",
        json!({"room": room, "after": null, "rows": null}),
    );
    let turn = &page["turns"][0];
    assert_eq!(turn["turn"], posted["turn"]);
    assert_eq!(turn["messages"][0]["text"], "plant the beans");
    let roster = read(
        "scope.read_roster",
        json!({
            "of": room, "within": {"from": null, "until": null}, "labels": false
        }),
    );
    assert_eq!(roster["of"], room);
    let members = roster["members"].as_array().unwrap();
    assert_eq!(members.len(), 1);
    assert_eq!(members[0]["in_now"], true);
    assert_eq!(members[0]["who"], turn["row"]["author"]);
}
