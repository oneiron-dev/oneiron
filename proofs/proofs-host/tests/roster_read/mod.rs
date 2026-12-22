//! The core's roster read (`scope.read_roster`, need Roster) through the base host's door on a rooted vault: a member
//! reads who is in a room and when, as far as their own membership lets them see; a non-member, someone out, a room's
//! member outside a private thread and the vault's Owner outside a thread are answered exactly as for an id that names
//! nothing; a join before the reader's sight is never dated; the same read again and after a close and an open gives
//! the same answer.

use crate::a_world;
use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, ADD_TO_THREAD, History, LEAVE_THREAD, MAKE_ROOM, Nothing, REMOVE_FROM_ROOM, RoomAdd, RoomMember, START_THREAD, ThreadAdd};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Axis, Moment, Place, Window};
use core_pack_api::base::register::Name;
use core_pack_api::{ActInput, READ_ROSTER, ScopeRoster, ScopeRosterQuery};

use proofs_host::{Build, LetIn, Vault, decode, done};
use serde::Serialize;

fn id(what: &str) -> Id {
    Id::of(Purpose::new("proofs.host_test"), &[what.as_bytes()])
}

fn room_place() -> Place {
    Place { relationship: Axis::One(id("the kitchen room")), ..a_world() }
}

fn thread_place() -> Place {
    Place { relationship: Axis::One(id("a private word")), ..a_world() }
}

/// The output bytes of a read by `reader`: the Gate's answer must be done, whatever the roster.
fn read_bytes(vault: &mut Vault, reader: &LetIn, of: Id, within: Window, place: Place) -> Vec<u8> {
    done(vault.call_signed(&reader.key, READ_ROSTER, &ScopeRosterQuery { of, within, labels: false }, place), &READ_ROSTER).0
}

fn read(vault: &mut Vault, reader: &LetIn, of: Id, within: Window, place: Place) -> Option<ScopeRoster> {
    decode(&read_bytes(vault, reader, of, within, place))
}

/// A move of the Owner on a roster, at the place its frame names (Scope's moves read their place from the input): its
/// output when done at once, `None` when it was held and the Owner answered the ask.
fn owner_move<T: Serialize>(vault: &mut Vault, verb: Name, args: &T, place: Place) -> Option<Vec<u8>> {
    let frame = ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() };
    match vault.owner_frame(verb.clone(), frame, place) {
        CallAnswer::Done { output, .. } => Some(output),
        other => {
            vault.done_or_confirmed(other, &verb);
            None
        }
    }
}

fn until(ms: u64) -> Window {
    Window { from: None, until: Some(Moment(ms)) }
}

/// A room of the Owner's: Bob in with the full history, Cat from now on, Bob put out, then the agent with the full
/// history (so what it may SEE starts before its join) and Ana from now on.
struct Room {
    room: Id,
    bob: LetIn,
    cat: LetIn,
    ana: LetIn,
    dreamer: LetIn,
    eve: LetIn,
    /// The clock just before Bob was put out, and just after.
    bob_out: (u64, u64),
    /// The clock just before the agent was added.
    before_dreamer: u64,
    /// The clock just before Ana was added.
    before_ana: u64,
}

fn a_room() -> (Vault, Room) {
    let mut vault = Vault::open(Build::default());
    let [bob, cat, ana, eve] = ["Bob", "Cat", "Ana", "Eve"].map(|name| vault.let_in(name, Some(a_world())));
    let dreamer = vault.let_in_agent("Dreamer", Some(a_world()));
    let room: Id = decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, room_place()).expect("the room is made"));
    let add = |vault: &mut Vault, who: &LetIn, history| {
        owner_move(vault, ADD_TO_ROOM, &RoomAdd { room, who: who.person.0, history, role: None }, room_place());
    };
    add(&mut vault, &bob, History::Full);
    add(&mut vault, &cat, History::FromNow);
    let before = vault.now();
    owner_move(&mut vault, REMOVE_FROM_ROOM, &RoomMember { room, who: bob.person.0 }, room_place());
    let bob_out = (before, vault.now());
    let before_dreamer = vault.now();
    add(&mut vault, &dreamer, History::Full);
    let before_ana = vault.now();
    add(&mut vault, &ana, History::FromNow);
    (vault, Room { room, bob, cat, ana, dreamer, eve, bob_out, before_dreamer, before_ana })
}

#[test]
fn the_same_read_again_and_after_a_close_and_an_open_gives_the_same_answer() {
    let (mut vault, r) = a_room();
    let first = read_bytes(&mut vault, &r.cat, r.room, Window::ALWAYS, room_place());
    assert_eq!(read_bytes(&mut vault, &r.cat, r.room, Window::ALWAYS, room_place()), first, "the same read again");
    let hidden = read_bytes(&mut vault, &r.eve, r.room, Window::ALWAYS, room_place());
    vault.reopen();
    assert_eq!(read_bytes(&mut vault, &r.cat, r.room, Window::ALWAYS, room_place()), first, "after a close and an open");
    assert_eq!(read_bytes(&mut vault, &r.eve, r.room, Window::ALWAYS, room_place()), hidden, "still nothing for Eve");
}
