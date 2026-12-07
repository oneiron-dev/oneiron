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
fn a_member_reads_the_room_as_far_as_their_membership_sees_and_others_read_nothing() {
    let (mut vault, r) = a_room();
    let owner = vault.owner_person();
    let cat = read(&mut vault, &r.cat, r.room, Window::ALWAYS, room_place()).expect("Cat is in the room");
    let ids: Vec<Id> = cat.members.iter().map(|m| m.who).collect();
    let mut expected = vec![owner.0, r.bob.person.0, r.cat.person.0, r.dreamer.person.0, r.ana.person.0];
    expected.sort();
    assert_eq!(ids, expected, "everyone in while Cat was, ordered by id");
    assert!(!cat.private_thread);
    let bob = cat.member(&r.bob.person.0).expect("Bob was in while Cat was");
    assert!(!bob.in_now && bob.role.is_none(), "Bob is out: {bob:?}");
    let bob_until = bob.stretches.last().and_then(|w| w.until).expect("his stretch ended").0;
    assert!(r.bob_out.0 < bob_until && bob_until <= r.bob_out.1, "it ended with the put-out");
    assert!(cat.member(&r.dreamer.person.0).is_some_and(|m| m.agent && m.in_now), "the agent is told apart from a human");
    assert!(cat.member(&r.ana.person.0).is_some_and(|m| !m.agent), "a human");
    assert!(cat.member(&owner.0).is_some_and(|m| m.role.is_some()), "the maker holds a role");

    // Eve is in the vault and not in the room; Bob was put out: both are answered as for an id that names nothing.
    let nothing = read_bytes(&mut vault, &r.cat, id("no such room"), Window::ALWAYS, room_place());
    assert_eq!(decode::<Option<ScopeRoster>>(&nothing), None);
    assert_eq!(read_bytes(&mut vault, &r.eve, r.room, Window::ALWAYS, room_place()), nothing, "a non-member");
    assert_eq!(read_bytes(&mut vault, &r.bob, r.room, Window::ALWAYS, room_place()), nothing, "someone put out");
    let elsewhere = Place { relationship: Axis::One(id("another room")), ..a_world() };
    assert_eq!(read_bytes(&mut vault, &r.cat, r.room, Window::ALWAYS, elsewhere), nothing, "a room outside the act's place");
}

#[test]
fn a_join_after_the_asked_window_and_a_join_before_the_readers_sight_are_not_shown() {
    let (mut vault, r) = a_room();
    let owner = vault.owner_person();
    // Asked up to just before the agent's add: the agent and Ana, who joined after, are not listed.
    let before = read(&mut vault, &r.cat, r.room, until(r.before_dreamer + 1), room_place()).expect("Cat is in the room");
    assert!(before.member(&r.dreamer.person.0).is_none() && before.member(&r.ana.person.0).is_none(), "{before:?}");
    assert!(before.member(&r.bob.person.0).is_some(), "Bob was in then");

    // Ana sees from her own add on: Bob, out before it, is not listed, and the Owner's old join is not dated.
    let ana = read(&mut vault, &r.ana, r.room, Window::ALWAYS, room_place()).expect("Ana is in the room");
    assert!(ana.member(&r.bob.person.0).is_none(), "out before Ana's sight: {ana:?}");
    let owner_from = ana.member(&owner.0).and_then(|m| m.stretches[0].from).expect("the Owner's stretch, cut").0;
    assert!(owner_from > r.before_ana, "the Owner's join is dated no earlier than Ana's own add");

    // Probing the time before her sight learns nothing: every such window answers one and the same empty roster.
    let probes: Vec<Vec<u8>> = [1, r.bob_out.0, r.before_dreamer, r.before_ana].iter().map(|t| read_bytes(&mut vault, &r.ana, r.room, until(*t), room_place())).collect();
    let empty: Option<ScopeRoster> = decode(&probes[0]);
    assert_eq!(empty.map(|e| e.members), Some(Vec::new()));
    assert!(probes.iter().all(|p| p == &probes[0]), "every probe before her sight answers the same");
}

#[test]
fn a_private_threads_people_are_read_only_from_inside_it() {
    let (mut vault, r) = a_room();
    let owner = vault.owner_person();
    // The Owner starts a thread in the room, adds Cat and Ana, and leaves it: the Owner, the agent and Eve are not in it.
    let thread: Id = decode(&owner_move(&mut vault, START_THREAD, &r.room, thread_place()).expect("the thread is started"));
    for who in [&r.cat, &r.ana] {
        owner_move(&mut vault, ADD_TO_THREAD, &ThreadAdd { thread, who: who.person.0, history: History::FromNow }, thread_place());
    }
    owner_move(&mut vault, LEAVE_THREAD, &thread, thread_place());
    let inside = read(&mut vault, &r.ana, thread, Window::ALWAYS, thread_place()).expect("Ana is in the thread");
    assert!(inside.private_thread);
    let in_now: std::collections::BTreeSet<Id> = inside.members.iter().filter(|m| m.in_now).map(|m| m.who).collect();
    assert_eq!(in_now, [r.cat.person.0, r.ana.person.0].into(), "the thread's people, not the room's");
    assert!(inside.member(&owner.0).is_some_and(|m| !m.in_now), "the Owner, who left after Ana's add, is shown out");
    assert!(inside.member(&r.dreamer.person.0).is_none() && inside.member(&r.eve.person.0).is_none());

    let nothing = read_bytes(&mut vault, &r.dreamer, id("no such thread"), Window::ALWAYS, thread_place());
    assert_eq!(read_bytes(&mut vault, &r.dreamer, thread, Window::ALWAYS, thread_place()), nothing, "a member of the room outside the thread");
    assert_eq!(read_bytes(&mut vault, &r.eve, thread, Window::ALWAYS, thread_place()), nothing, "a non-member");
    let by_owner = vault.owner_answer(READ_ROSTER, &ScopeRosterQuery { of: thread, within: Window::ALWAYS, labels: false }, thread_place());
    assert_eq!(done(by_owner, &READ_ROSTER).0, nothing, "the vault's Owner outside the thread");
    assert!(read(&mut vault, &r.cat, r.room, Window::ALWAYS, room_place()).is_some_and(|room| room.member(&owner.0).is_some()), "the room is still read");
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

/// A person People put out of the vault is shown out of the room, with no role, though no move of the room's took them out.
#[test]
fn a_person_put_out_of_the_vault_is_shown_out_of_the_room() {
    use core_gate::core_body::part_b::people as people_verbs;
    let (mut vault, r) = a_room();
    let put_out = vault.owner_answer(people_verbs::PUT_OUT, &people_verbs::PutOutArgs { person: r.dreamer.person, how: core_people::acts::PutOutHow::Remove }, crate::vault_place());
    vault.done_or_confirmed(put_out, &people_verbs::PUT_OUT);
    let cat = read(&mut vault, &r.cat, r.room, Window::ALWAYS, room_place()).expect("Cat is in the room");
    assert!(cat.member(&r.dreamer.person.0).is_some_and(|m| !m.in_now && m.role.is_none()), "{cat:?}");
    assert!(cat.member(&r.cat.person.0).is_some_and(|m| m.in_now), "Cat is still in");
}
