//! A room's status through the signed Gate: set by whoever may set the room's roles, kept when the
//! vault is opened again and on a second machine, and changing nothing in the room but itself.

use core_gate::CallAnswer;
use core_gate::core_body::part_a::scope::*;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Place, Window};
use core_pack_api::{ActInput, READ_ROSTER, ScopeRoster, ScopeRosterQuery};
use pack_talk::forms::{End, PartArgs, PostArgs, Posted, ReadRoomArgs, RoomPage, TurnPlacing};
use pack_talk::verbs::{READ_ROOM, TURN_POST};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;
use serde_json::{Value, json};

fn id(name: &str) -> Id {
    Id::of(Purpose::new("test.scope_room_status"), &[name.as_bytes()])
}

fn world() -> Place {
    Place::whole_world(id("world"))
}

fn at<T: Serialize>(place: Place, args: &T) -> ActInput {
    ActInput {
        place: Some(place),
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
}

#[derive(Clone, Copy)]
struct Room {
    id: Id,
    place: Place,
}

/// A room the Owner makes, at a place of its own.
fn made(v: &mut Vault, name: &str, input: Value) -> Room {
    let place = Place {
        relationship: Axis::One(id(name)),
        ..world()
    };
    let forms = v.host().forms();
    let args = forms.rpc_request_bytes(&MAKE_ROOM, input).unwrap().unwrap();
    let frame = ActInput {
        place: Some(place),
        args,
        ..ActInput::default()
    };
    let answer = v.owner_frame(MAKE_ROOM, frame, place);
    Room {
        id: decode(&done(answer, &MAKE_ROOM).0),
        place,
    }
}

fn add(v: &mut Vault, room: Room, who: &LetIn, role: &'static str) {
    let add = RoomAdd {
        room: room.id,
        who: who.person.0,
        history: History::Full,
        role: Some(Name::new(role)),
    };
    let answer = v.owner_frame(ADD_TO_ROOM, at(room.place, &add), room.place);
    v.done_or_confirmed(answer, &ADD_TO_ROOM);
}

/// A move on a room that takes its id alone. A member's own key signs it; `None` is the Owner.
fn moved(v: &mut Vault, who: Option<&LetIn>, verb: Name, room: Room) -> CallAnswer {
    let frame = at(room.place, &room.id);
    match who {
        Some(who) => v.call_frame_signed(Some(who.key), verb, frame, room.place),
        None => v.owner_frame(verb, frame, room.place),
    }
}

/// `scope.read_rooms` over the world: its bytes, and the JSON the door gives for them.
fn listed(v: &mut Vault, who: Option<&LetIn>) -> (Vec<u8>, Value) {
    let answer = match who {
        Some(who) => v.call_signed(&who.key, READ_ROOMS, &Nothing, world()),
        None => v.owner_answer(READ_ROOMS, &Nothing, world()),
    };
    let bytes = done(answer, &READ_ROOMS).0;
    let json = v.host().forms().output(&READ_ROOMS, &bytes).unwrap();
    (bytes, json)
}

/// Two rooms Ben is in: the garden, whose roles he may set, and the attic, where he may not.
struct Scene {
    v: Vault,
    ben: LetIn,
    garden: Room,
    attic: Room,
}

fn scene(mut v: Vault) -> Scene {
    let ben = v.let_in("Ben", Some(world()));
    let garden = made(&mut v, "garden", json!({"kind":"group", "title":"Garden"}));
    let attic = made(&mut v, "attic", Value::Null);
    add(&mut v, garden, &ben, "scope.room_role.owner");
    add(&mut v, attic, &ben, "scope.room_role.member");
    Scene {
        v,
        ben,
        garden,
        attic,
    }
}

impl Scene {
    fn bens_list(&mut self) -> Value {
        listed(&mut self.v, Some(&self.ben)).1
    }

    /// The whole answer with these statuses: every field, in the order of the rooms' ids.
    fn list(&self, garden: Option<&str>, attic: Option<&str>) -> Value {
        let entry = |room: Room| json!({"room":room.id, "place":room.place, "in_now":true});
        let mut of_the_garden = entry(self.garden);
        of_the_garden["kind"] = json!("group");
        of_the_garden["title"] = json!("Garden");
        let mut rooms = [
            (self.garden.id, of_the_garden, garden),
            (self.attic.id, entry(self.attic), attic),
        ];
        rooms.sort_by_key(|(id, ..)| *id);
        json!(rooms.map(|(_, mut entry, status)| {
            if let Some(status) = status {
                entry["status"] = json!(status);
            }
            entry
        }))
    }
}

#[test]
fn a_member_who_sets_the_roles_archives_one_room_of_two_and_restores_it() {
    let mut s = scene(Vault::open(Build::default()));
    let before = listed(&mut s.v, Some(&s.ben));
    assert_eq!(before.1, s.list(None, None), "no room was ever archived");

    done(
        moved(&mut s.v, Some(&s.ben), ARCHIVE_ROOM, s.garden),
        &ARCHIVE_ROOM,
    );
    let one_archived = s.list(Some("archived"), Some("active"));
    assert_eq!(s.bens_list(), one_archived);
    s.v.reopen();
    let after = listed(&mut s.v, Some(&s.ben));
    assert_eq!(after.1, one_archived, "kept when the vault is opened again");
    let rooms: Vec<ScopeRoom> = decode(&after.0);
    let as_before: Vec<ScopeRoom> = decode(&before.0);
    assert_eq!(rooms, as_before, "one who knows no status reads the rooms");

    done(
        moved(&mut s.v, Some(&s.ben), RESTORE_ROOM, s.garden),
        &RESTORE_ROOM,
    );
    let both_active = s.list(Some("active"), Some("active"));
    assert_eq!(s.bens_list(), both_active);
    s.v.reopen();
    assert_eq!(s.bens_list(), both_active);
}

#[test]
fn who_may_not_set_the_roles_is_refused_and_the_vaults_owner_need_not_be_in_the_room() {
    let mut s = scene(Vault::open(Build::default()));
    let cleo = s.v.let_in("Cleo", Some(world()));
    for verb in [ARCHIVE_ROOM, RESTORE_ROOM] {
        let no_power = refused(moved(&mut s.v, Some(&s.ben), verb.clone(), s.attic));
        assert_eq!(no_power.word, Name::new("scope.role_lacks_power"));
        let not_in = refused(moved(&mut s.v, Some(&cleo), verb, s.attic));
        assert_eq!(not_in.word, Name::new("scope.not_a_member"));
    }
    assert_eq!(
        s.bens_list(),
        s.list(None, None),
        "a refusal changes nothing"
    );

    done(moved(&mut s.v, None, LEAVE_ROOM, s.attic), &LEAVE_ROOM);
    done(moved(&mut s.v, None, ARCHIVE_ROOM, s.attic), &ARCHIVE_ROOM);
    assert_eq!(s.bens_list(), s.list(Some("active"), Some("archived")));
    done(moved(&mut s.v, None, RESTORE_ROOM, s.attic), &RESTORE_ROOM);
    assert_eq!(s.bens_list(), s.list(Some("active"), Some("active")));
}

#[test]
fn an_archived_room_is_read_and_written_as_before() {
    let talk = pack_talk::declaration();
    let build = Build::default().with_pack(talk.clone(), pack_talk::body());
    let mut v = Vault::open(build);
    v.install(&talk);
    let mut s = scene(v);
    let (garden, ben) = (s.garden, Some(s.ben.key));
    let post = |v: &mut Vault, head: Option<Id>| {
        let post = PostArgs {
            placing: TurnPlacing {
                room: garden.id,
                thread: None,
                head,
                answers: None,
                addressed: Vec::new(),
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs {
                text: "the beans are up".into(),
                quote: None,
            }],
            end: End::Complete,
            level: None,
        };
        let answer = v.call(ben, TURN_POST, at(garden.place, &post), garden.place);
        decode::<Posted>(&done(answer, &TURN_POST).0).turn
    };
    let turns = |v: &mut Vault| {
        let read = ReadRoomArgs {
            room: garden.id,
            after: None,
            rows: None,
            order: None,
            limit: None,
        };
        let page: RoomPage = v.done_by(ben, READ_ROOM, &read, garden.place);
        page.turns.len()
    };
    let roster = |v: &mut Vault| {
        let query = ScopeRosterQuery {
            of: garden.id,
            within: Window::ALWAYS,
            labels: true,
        };
        v.done_by::<_, Option<ScopeRoster>>(ben, READ_ROSTER, &query, garden.place)
            .unwrap()
    };
    let first = post(&mut s.v, None);
    let people = roster(&mut s.v);

    done(
        moved(&mut s.v, Some(&s.ben), ARCHIVE_ROOM, garden),
        &ARCHIVE_ROOM,
    );
    assert_eq!(turns(&mut s.v), 1);
    assert_eq!(roster(&mut s.v), people);
    post(&mut s.v, Some(first));
    assert_eq!(turns(&mut s.v), 2);
    let cleo = s.v.let_in("Cleo", Some(world()));
    add(&mut s.v, garden, &cleo, "scope.room_role.member");
    assert_eq!(roster(&mut s.v).members.len(), people.members.len() + 1);
    // None of it made the room active again, and archiving it twice is no refusal.
    done(
        moved(&mut s.v, Some(&s.ben), ARCHIVE_ROOM, garden),
        &ARCHIVE_ROOM,
    );
    assert_eq!(s.bens_list(), s.list(Some("archived"), Some("active")));
}

#[test]
fn the_status_travels_with_the_room_and_a_room_out_of_sight_shows_nothing() {
    let mut s = scene(Vault::open(Build::default()));
    let mut other = s.v.pair_a_second_machine();
    let before = listed(&mut s.v, Some(&s.ben));
    let cellar = made(&mut s.v, "cellar", Value::Null);
    done(moved(&mut s.v, None, ARCHIVE_ROOM, cellar), &ARCHIVE_ROOM);
    let after = listed(&mut s.v, Some(&s.ben));
    assert_eq!(after, before, "Ben is not in the cellar");

    done(
        moved(&mut s.v, Some(&s.ben), ARCHIVE_ROOM, s.garden),
        &ARCHIVE_ROOM,
    );
    s.v.exchange_with(&mut other);
    let there = listed(&mut other, Some(&s.ben));
    assert_eq!(there.1, s.list(Some("archived"), Some("active")));
    assert_eq!(there, listed(&mut s.v, Some(&s.ben)));

    let restored = moved(&mut other, Some(&s.ben), RESTORE_ROOM, s.garden);
    done(restored, &RESTORE_ROOM);
    s.v.exchange_with(&mut other);
    assert_eq!(s.bens_list(), s.list(Some("active"), Some("active")));
}
