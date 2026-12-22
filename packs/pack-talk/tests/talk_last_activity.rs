//! `talk.read.last_activity` in a real, rooted vault, through the base host and the real
//! Gate (row talk-rooms-give-last-visible-turn-time): for each room asked, in the order
//! asked, the moment of the newest turn the caller is shown there, or none. Each scenario
//! runs on rooms with their index and on rooms written before it
//! (`pack_talk::writes_room_index`), which are read whole with no backfill.

use core_gate::core_body::part_a::scope::{
    ADD_TO_ROOM, History, MAKE_ROOM, Nothing, REMOVE_FROM_ROOM, RoomAdd, RoomMember,
};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Moment, Place};
use core_pack_api::{ActInput, CompiledBody};
use pack_talk::forms::{
    End, LastActivities, PartArgs, PostArgs, Posted, ReadLastActivityArgs, ReadTurnArgs,
    TurnPlacing, TurnRead,
};
use pack_talk::{body, declaration, kinds, verbs};
use proofs_host::{Build, LetIn, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;

const TEST: Purpose = Purpose::new("talk.last_activity_test");

/// The world the rooms sit in.
fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// A rooted vault with the pack, installed with the core's verb.
fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    vault
}

/// A room of the Owner's, made by Scope's verb at a place of its own.
struct Room {
    room: Id,
    place: Place,
}

fn owner_move<T: Serialize>(
    vault: &mut Vault,
    verb: Name,
    args: &T,
    place: Place,
) -> Option<Vec<u8>> {
    let args = postcard::to_allocvec(args).expect("plain data");
    let frame = ActInput {
        place: Some(place),
        args,
        ..ActInput::default()
    };
    match vault.owner_frame(verb.clone(), frame, place) {
        CallAnswer::Done { output, .. } => Some(output),
        other => {
            vault.done_or_confirmed(other, &verb);
            None
        }
    }
}

fn room(vault: &mut Vault, label: &[u8]) -> Room {
    let place = Place {
        relationship: Axis::One(Id::of(TEST, &[label])),
        ..home()
    };
    let made = owner_move(vault, MAKE_ROOM, &Nothing, place).expect("the room is made");
    Room {
        room: decode(&made),
        place,
    }
}

/// A person let in as a member across the home world, on the roster of each room given
/// (full history).
fn member(vault: &mut Vault, label: &str, rooms: &[&Room]) -> LetIn {
    let who = vault.let_in(label, Some(home()));
    for room in rooms {
        let add = RoomAdd {
            room: room.room,
            who: who.person.0,
            history: History::Full,
            role: None,
        };
        owner_move(vault, ADD_TO_ROOM, &add, room.place);
    }
    who
}

/// A turn the Owner posts on the room's trunk after `head`, at the room's place: its id.
fn post(vault: &mut Vault, room: &Room, head: Option<Id>, text: &str) -> Id {
    let placing = TurnPlacing {
        room: room.room,
        thread: None,
        head,
        answers: None,
        addressed: Vec::new(),
        once_for: None,
        continues: None,
        regenerates: None,
        started_session: None,
    };
    let parts = vec![PartArgs {
        text: text.into(),
        quote: None,
    }];
    let args = PostArgs {
        placing,
        parts,
        end: End::Complete,
        level: None,
    };
    let args = postcard::to_allocvec(&args).expect("plain data");
    let frame = ActInput {
        place: Some(room.place),
        args,
        ..ActInput::default()
    };
    let answer = vault.call(None, verbs::TURN_POST, frame, room.place);
    decode::<Posted>(&done(answer, &verbs::TURN_POST).0).turn
}

/// A read as `who` (`None`: the Owner) at `place`: the verb acts at the call's place, its
/// frame names none.
fn read<T: Serialize, O: DeserializeOwned>(
    vault: &mut Vault,
    who: Option<&LetIn>,
    verb: Name,
    args: &T,
    place: Place,
) -> O {
    let frame = ActInput {
        args: postcard::to_allocvec(args).expect("plain data"),
        ..ActInput::default()
    };
    decode(
        &done(
            vault.call(who.map(|w| w.key.clone()), verb.clone(), frame, place),
            &verb,
        )
        .0,
    )
}

/// The moment a turn was written at, as the Owner reads it at its room's place.
fn at(vault: &mut Vault, room: &Room, turn: Id) -> Moment {
    let args = ReadTurnArgs {
        room: room.room,
        turn,
    };
    let seen: TurnRead = read(vault, None, verbs::READ_TURN, &args, room.place);
    seen.turn.expect("the Owner reads the turn").row.at
}

/// `talk.read.last_activity` as `who` at `place`: each entry's room and moment, in the
/// answer's order.
fn last_activity(
    vault: &mut Vault,
    who: &LetIn,
    rooms: &[&Room],
    place: Place,
) -> Vec<(Id, Option<Moment>)> {
    let args = ReadLastActivityArgs {
        rooms: rooms.iter().map(|room| room.room).collect(),
    };
    let answer: LastActivities = read(vault, Some(who), verbs::READ_LAST_ACTIVITY, &args, place);
    answer
        .rooms
        .into_iter()
        .map(|entry| (entry.room, entry.last_activity_at))
        .collect()
}

/// How many rows of `talk.room.index` the store holds: the vault is closed for it and
/// opened again from the same store.
fn index_rows_after_a_reopen(vault: &mut Vault) -> usize {
    let rows = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, _)| key.table == kinds::ROOM_INDEX)
        .count();
    vault.reopen();
    rows
}

/// Member Y leaves room A, and a newer turn is written there that Y is not shown: Y is given
/// the moment of the newest turn written while it was in, never the newer one, and member X,
/// still in, the newer one. Room C, whose roster Y is not on, gives Y none beside room A, and
/// none at room C's own place, where X, on its roster, is given its turn. At room A's place
/// room C gives X none too: a read is cut at the call's place, by the index as by the scan,
/// and room C's turn sits at its own place.
#[test]
fn a_turn_the_caller_is_not_shown_never_gives_its_moment_and_a_room_it_cannot_read_gives_none() {
    for indexed in [true, false] {
        let mut vault = vault();
        let (a, c) = (room(&mut vault, b"room a"), room(&mut vault, b"room c"));
        let x = member(&mut vault, "member-x", &[&a, &c]);
        let y = member(&mut vault, "member-y", &[&a]);
        pack_talk::writes_room_index(indexed);
        let first = post(&mut vault, &a, None, "while member-y is in");
        let second = post(&mut vault, &a, Some(first), "still while member-y is in");
        vault.machine.later(1_000);
        let leaves = RoomMember {
            room: a.room,
            who: y.person.0,
        };
        owner_move(&mut vault, REMOVE_FROM_ROOM, &leaves, a.place);
        vault.machine.later(1_000);
        let third = post(&mut vault, &a, Some(second), "after member-y left");
        let fourth = post(&mut vault, &c, None, "for room c alone");
        pack_talk::writes_room_index(true);
        let (t2, t3) = (at(&mut vault, &a, second), at(&mut vault, &a, third));
        let t4 = at(&mut vault, &c, fourth);
        assert!(t2 < t3, "the newer turn is later: {t2:?}, {t3:?}");
        let y_in_a = last_activity(&mut vault, &y, &[&a], a.place);
        assert_eq!(
            y_in_a,
            [(a.room, Some(t2))],
            "Y: never the turn after it left, indexed {indexed}"
        );
        let x_in_a = last_activity(&mut vault, &x, &[&a], a.place);
        assert_eq!(
            x_in_a,
            [(a.room, Some(t3))],
            "X, still in, is given the newer turn"
        );
        let y_both = last_activity(&mut vault, &y, &[&a, &c], a.place);
        assert_eq!(
            y_both,
            [(a.room, Some(t2)), (c.room, None)],
            "room C is not Y's"
        );
        let x_both = last_activity(&mut vault, &x, &[&a, &c], a.place);
        assert_eq!(
            x_both,
            [(a.room, Some(t3)), (c.room, None)],
            "cut at the call's place"
        );
        let y_at_c = last_activity(&mut vault, &y, &[&c], c.place);
        assert_eq!(
            y_at_c,
            [(c.room, None)],
            "at room C's place the roster keeps its turn from Y"
        );
        let x_at_c = last_activity(&mut vault, &x, &[&c], c.place);
        assert_eq!(
            x_at_c,
            [(c.room, Some(t4))],
            "a member of room C is given its turn"
        );
        assert_eq!(
            index_rows_after_a_reopen(&mut vault) > 0,
            indexed,
            "the index as written"
        );
    }
}
