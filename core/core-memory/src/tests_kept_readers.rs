//! Need G50: a turn of a private thread is read by the thread's roster and the Owner, by no one else, through Memory's
//! one read test (`crate::read`): the member in it, a member added later (only from the join), a member who left, a
//! holder of vault-wide read outside it, and the Owner. A turn at a place no roster holds is judged by place and band.

use crate::read::{read_row, read_row_by_one_reader, write_target};
use core_base::fingerprint::{Id, Purpose};
use core_rows::conversation::{ConversationId, SessionId, TABLE_TURN, TurnBody, TurnId, turn_key};
use core_rows::scope::{Axis, Moment, Place, Sight, Window, level};
use core_rows::store::{Batch, Change, Draft, Expected, RowKey, Stamp};
use core_scope::log::History;
use core_scope::reader::{Proved, reader_scope};
use core_scope::room::RoomRoster;
use core_scope::roles::RoomRoles;
use core_scope::thread::PrivateThread;
use core_scope::{Actor, ActorKind, KIND_ROOM_ROSTER, KIND_THREAD_AUDIENCE, ScopeValue, TABLE_ROOM, TABLE_THREAD, VaultStanding};
use core_store::{Store, WriteHandle};

const P: Purpose = Purpose::new("test.memory.kept_readers");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn human(who: &str) -> Actor {
    Actor { who: id(who), kind: ActorKind::Human }
}
fn world() -> Id {
    id("world")
}
fn place(axis: &str) -> Place {
    Place { relationship: Axis::One(id(axis)), ..Place::whole_world(world()) }
}
fn apply(handle: &mut WriteHandle, at: u64, batch: Batch) {
    let stamp = Stamp { who: id("ana"), when: Moment(at), basis: id("act"), machine: id("m") };
    handle.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
}
fn say(handle: &mut WriteHandle, at: u64, place: Place, text: &str) -> RowKey {
    let conversation = ConversationId::of(&[b"c"]);
    let key = turn_key(conversation, TurnId::of(&[text.as_bytes()]));
    let body = TurnBody { conversation, session: SessionId::of(&[b"s"]), author: id("ana"), at: Moment(at), follows: None, thread: None, text: text.into(), level: level::PRIVATE, kept: Vec::new() };
    apply(handle, at, Batch::new().expect(key.clone(), Expected::Absent).put(Draft::in_form(key.clone(), TABLE_TURN, place, &body).expect("a form encodes")));
    key
}
/// The value a member reads with: the sights their rosters give, as the Gate's `scope_of` makes it.
fn member(who: &str, room: &RoomRoster, thread: &PrivateThread) -> ScopeValue {
    let sights: Vec<Sight> = [room.sights_of(&id(who)), thread.sights_of(&id(who))].concat();
    reader_scope(id(who), Moment(100), Proved::Sights(&sights))
}

#[test]
fn g50_a_private_threads_turn_is_read_by_its_roster_and_the_owner_alone() {
    let (store, mut handle) = Store::open_in_memory();
    let ana = human("ana");
    let mut room = RoomRoster::make_at(place("room"), RoomRoles::shipped(), &ana, Moment(1)).expect("a room").roster;
    for who in ["cy", "dee", "eve"] {
        room = room.add(&ana, id(who), History::Full, None, Moment(2)).expect("in the room").roster;
    }
    let mut thread = PrivateThread::start_in(&room, place("thread"), &ana, VaultStanding::Other, Moment(3)).expect("a thread").roster;
    thread = thread.add(&ana, id("dee"), History::Full, Moment(4)).expect("dee in the thread").roster;
    let early = say(&mut handle, 5, place("thread"), "before cy came");
    thread = thread.leave(&human("dee"), Moment(8)).expect("dee leaves").roster;
    thread = thread.add(&ana, id("cy"), History::FromNow, Moment(10)).expect("cy added later").roster;
    let late = say(&mut handle, 12, place("thread"), "after cy came");
    let plain = say(&mut handle, 13, place("elsewhere"), "at no roster's place");
    let rows = |b: Batch, table, kind: &core_base::register::Name, p: Place, body: Vec<u8>, key: Id| b.put(Draft::new(RowKey::by_id(table, key), kind.clone(), p, body));
    let batch = rows(Batch::new(), TABLE_ROOM, &KIND_ROOM_ROSTER, place("room"), room.to_bytes(), id("the room"));
    apply(&mut handle, 14, rows(batch, TABLE_THREAD, &KIND_THREAD_AUDIENCE, place("thread"), thread.to_bytes(), id("the thread")));

    let view = store.snapshot();
    let given = |scope: &ScopeValue, key: &RowKey| {
        let one = read_row_by_one_reader(&view, scope, key).is_some();
        assert_eq!(one, read_row(&view, scope, key).is_some(), "every read path answers alike");
        assert_eq!(one, write_target(&view, scope, key, false).is_ok(), "a write's target as its read");
        one
    };
    let owner = reader_scope(id("owner"), Moment(100), Proved::Owner { worlds: &[world()] });
    let admin = reader_scope(id("eve"), Moment(100), Proved::Sights(&[Sight { place: Place::whole_world(world()), window: Window::ALWAYS, floor: level::RESTRICTED }]));
    let in_room_only = member("eve", &room, &thread);
    assert!(given(&member("ana", &room, &thread), &early) && given(&member("ana", &room, &thread), &late), "the member in it reads both turns");
    assert!(!given(&member("cy", &room, &thread), &early) && given(&member("cy", &room, &thread), &late), "a member added later reads from the join on");
    let dee_with_old_sights = reader_scope(id("dee"), Moment(100), Proved::Sights(&[Sight { place: place("thread"), window: Window { from: Some(Moment(4)), until: Some(Moment(8)) }, floor: level::RESTRICTED }]));
    assert!(!given(&dee_with_old_sights, &early) && !given(&dee_with_old_sights, &late), "a member who left reads none of it");
    assert!(!given(&admin, &early) && !given(&admin, &late), "a holder of vault-wide read outside the thread is given nothing");
    assert!(!given(&in_room_only, &early), "a member of the room outside the thread is given nothing");
    assert!(given(&owner, &early) && given(&owner, &late), "the Owner reads them");
    assert!(given(&admin, &plain), "a turn at no roster's place is judged by place and band alone");
}
