//! Need G50: a turn of a private thread is read by the thread's roster and the Owner, by no one else, through Memory's
//! one read test (`crate::read`): the member in it, a member added later (only from the join), a member who left (what
//! was written while they were in), a holder of vault-wide read outside it, and the Owner. A turn at a place no roster
//! holds is judged by place and band. A row written FROM such a turn is read by the same roster, whether the turn
//! stands, is gone, or has not arrived.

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
    assert!(given(&dee_with_old_sights, &early) && !given(&dee_with_old_sights, &late), "a member who left reads what was written while they were in, nothing after (SP-3)");
    assert!(!given(&admin, &early) && !given(&admin, &late), "a holder of vault-wide read outside the thread is given nothing");
    assert!(!given(&in_room_only, &early), "a member of the room outside the thread is given nothing");
    assert!(given(&owner, &early) && given(&owner, &late), "the Owner reads them");
    assert!(given(&admin, &plain), "a turn at no roster's place is judged by place and band alone");
}

/// A record written from a private thread's turn (a summary, a stub) is read as the turn is: by the thread's roster
/// and the Owner. A holder of vault-wide read outside the thread is given nothing while the turn stands, after the
/// turn is gone (judged by its lineage mark against the thread's roster), and on a machine where neither the turn nor
/// the thread's roster has arrived (absence never opens: the Owner alone). The thread's member is given it while the
/// turn stands and after it is gone, and not on that machine until it can be judged.
#[test]
fn g50_a_record_written_from_a_private_threads_turn_is_read_by_its_roster_standing_or_gone() {
    use core_rows::memory::{RecordBody, RecordId, Source, Writer, WriterClass, record_key};
    let (store, mut handle) = Store::open_in_memory();
    let ana = human("ana");
    let mut room = RoomRoster::make_at(place("room"), RoomRoles::shipped(), &ana, Moment(1)).expect("a room").roster;
    room = room.add(&ana, id("eve"), History::Full, None, Moment(2)).expect("in the room").roster;
    let thread = PrivateThread::start_in(&room, place("thread"), &ana, VaultStanding::Other, Moment(3)).expect("a thread").roster;
    let turn = say(&mut handle, 5, place("thread"), "the private word");
    let rows = |b: Batch, table, kind: &core_base::register::Name, p: Place, body: Vec<u8>, key: Id| b.put(Draft::new(RowKey::by_id(table, key), kind.clone(), p, body));
    let batch = rows(Batch::new(), TABLE_ROOM, &KIND_ROOM_ROSTER, place("room"), room.to_bytes(), id("the room"));
    apply(&mut handle, 6, rows(batch, TABLE_THREAD, &KIND_THREAD_AUDIENCE, place("thread"), thread.to_bytes(), id("the thread")));
    let summary = record_key(RecordId::of(&[b"a summary"]));
    let lineage = crate::lineage::lineage_for(&store.snapshot(), std::slice::from_ref(&turn)).expect("the turn is a source");
    let body = RecordBody { text: "a summary of the private word".into(), fields: Default::default(), writer: Writer { id: id("ana"), class: WriterClass::Human }, source: Source::UserStated, level: level::PRIVATE };
    let written = Batch::new().put(Draft::of(summary.clone(), crate::shapes::KIND_RECORD, place("room"), &body)).put(crate::lineage::lineage_draft(&summary, place("room"), &lineage));
    apply(&mut handle, 7, written.clone());

    let owner = reader_scope(id("owner"), Moment(100), Proved::Owner { worlds: &[world()] });
    let admin = reader_scope(id("eve"), Moment(100), Proved::Sights(&[Sight { place: Place::whole_world(world()), window: Window::ALWAYS, floor: level::RESTRICTED }]));
    let in_thread = member("ana", &room, &thread);
    let given = |view: &dyn core_rows::store::View, scope: &ScopeValue| {
        let one = read_row_by_one_reader(view, scope, &summary).is_some();
        assert_eq!(one, read_row(view, scope, &summary).is_some(), "every read path answers alike");
        assert_eq!(one, write_target(view, scope, &summary, false).is_ok(), "a write's target as its read");
        one
    };
    let standing = store.snapshot();
    assert!(!given(&standing, &admin), "a holder of vault-wide read outside the thread is given nothing");
    let stub = RowKey::new(core_base::register::Name::new("test.stub"), b"a stub".to_vec());
    let kind = core_rows::store::KindDecl::new(core_base::register::Name::new("test.stub"), stub.table.clone(), core_rows::store::Shape::Table);
    apply(&mut handle, 7, Batch::new().put(Draft::new(stub.clone(), kind.name.clone(), place("room"), b"a stub of the private word".to_vec())).put(crate::lineage::lineage_draft(&stub, place("room"), &lineage)));
    let stub_shown = |scope: &ScopeValue| {
        let view = store.snapshot();
        let row = core_rows::store::View::get(&view, &stub).expect("the stub stands");
        crate::lineage::plain_row_shown_to(&view, &kind, &stub, &row, [scope])
    };
    assert!(!stub_shown(&admin) && stub_shown(&in_thread) && stub_shown(&owner), "a pack's plain row written from the turn is read as the turn is");
    assert!(given(&standing, &in_thread) && given(&standing, &owner), "the thread's member and the Owner are given it");

    apply(&mut handle, 8, Batch::new().delete(turn.clone()));
    let gone = store.snapshot();
    assert!(core_rows::store::View::get(&gone, &turn).is_none(), "the turn is gone");
    assert!(!given(&gone, &admin), "the turn gone: its mark is judged by the thread's roster, and the outsider is given nothing");
    assert!(given(&gone, &in_thread) && given(&gone, &owner), "the turn gone: its member and the Owner still read the summary");

    let (elsewhere, mut other) = Store::open_in_memory();
    apply(&mut other, 7, written);
    let not_arrived = elsewhere.snapshot();
    assert!(!given(&not_arrived, &admin) && !given(&not_arrived, &in_thread), "neither the turn nor its roster here: nothing until it can be judged");
    assert!(given(&not_arrived, &owner), "the Owner alone reads it there");
}

/// The landing of run 3, its mend: the judge of a row's sources ends on every graph its lineage rows can draw, and
/// answers as the thread's roster says. Three shapes, all at a private thread's place: a turn whose lineage names
/// itself, two turns whose lineages name each other, and a chain of 64 records (each written from
/// the one before, the first from a turn). The judge reads a row's sources ONE level deep: a lineage carries its
/// sources' own marks flat (`lineage_for`), so no read walks from a source to its sources, and the end of the chain
/// still names the turn. A holder of vault-wide read outside the thread is given none of them, through Memory's
/// read and through the index's own judge (`roster_admits_row`), also after the turn is gone; the thread's member
/// and the Owner are given each.
#[test]
fn g50_the_source_judge_ends_on_a_row_naming_itself_two_rows_naming_each_other_and_a_chain_of_sixty_four_records() {
    use core_rows::memory::{RecordBody, RecordId, Source, Writer, WriterClass, record_key};
    let (store, mut handle) = Store::open_in_memory();
    let ana = human("ana");
    let mut room = RoomRoster::make_at(place("room"), RoomRoles::shipped(), &ana, Moment(1)).expect("a room").roster;
    room = room.add(&ana, id("eve"), History::Full, None, Moment(2)).expect("in the room").roster;
    let thread = PrivateThread::start_in(&room, place("thread"), &ana, VaultStanding::Other, Moment(3)).expect("a thread").roster;
    let rows = |b: Batch, table, kind: &core_base::register::Name, p: Place, body: Vec<u8>, key: Id| b.put(Draft::new(RowKey::by_id(table, key), kind.clone(), p, body));
    let batch = rows(Batch::new(), TABLE_ROOM, &KIND_ROOM_ROSTER, place("room"), room.to_bytes(), id("the room"));
    apply(&mut handle, 4, rows(batch, TABLE_THREAD, &KIND_THREAD_AUDIENCE, place("thread"), thread.to_bytes(), id("the thread")));
    let name_sources = |handle: &mut WriteHandle, at: u64, row: &RowKey, sources: &[RowKey]| {
        let lineage = crate::lineage::lineage_for(&store.snapshot(), sources).expect("the sources stand");
        apply(handle, at, Batch::new().put(crate::lineage::lineage_draft(row, place("thread"), &lineage)));
    };

    let itself = say(&mut handle, 5, place("thread"), "a turn written from itself");
    name_sources(&mut handle, 6, &itself, std::slice::from_ref(&itself));
    let first = say(&mut handle, 7, place("thread"), "the first of two");
    let second = say(&mut handle, 8, place("thread"), "the second of two");
    name_sources(&mut handle, 9, &first, std::slice::from_ref(&second));
    name_sources(&mut handle, 10, &second, std::slice::from_ref(&first));
    let start = say(&mut handle, 11, place("thread"), "the start of a chain");
    let mut chain = vec![start.clone()];
    for n in 0..64u64 {
        let key = record_key(RecordId::of(&[n.to_le_bytes().as_slice()]));
        let body = RecordBody { text: format!("link {n}"), fields: Default::default(), writer: Writer { id: id("ana"), class: WriterClass::Human }, source: Source::UserStated, level: level::PRIVATE };
        let lineage = crate::lineage::lineage_for(&store.snapshot(), &chain[chain.len() - 1..]).expect("the link before stands");
        apply(&mut handle, 12 + n, Batch::new().put(Draft::of(key.clone(), crate::shapes::KIND_RECORD, place("thread"), &body)).put(crate::lineage::lineage_draft(&key, place("thread"), &lineage)));
        chain.push(key);
    }
    let end = chain.last().expect("a chain").clone();

    let owner = reader_scope(id("owner"), Moment(100), Proved::Owner { worlds: &[world()] });
    let admin = reader_scope(id("eve"), Moment(100), Proved::Sights(&[Sight { place: Place::whole_world(world()), window: Window::ALWAYS, floor: level::RESTRICTED }]));
    let in_thread = member("ana", &room, &thread);
    let judged = |view: &dyn core_rows::store::View, scope: &ScopeValue, key: &RowKey| {
        let one = read_row_by_one_reader(view, scope, key).is_some();
        assert_eq!(one, read_row(view, scope, key).is_some(), "every read path answers alike");
        assert!(!one || crate::kept_readers::roster_admits_row(view, scope, key), "where the read gives the row, the index's judge admits it");
        one
    };
    let standing = store.snapshot();
    for key in [&itself, &first, &second, &end] {
        assert!(judged(&standing, &in_thread, key) && judged(&standing, &owner, key), "the thread's member and the Owner are given {key:?}");
        assert!(!judged(&standing, &admin, key), "a holder of vault-wide read outside the thread is given nothing of {key:?}");
        assert!(!crate::kept_readers::roster_admits_row(&standing, &admin, key), "nor does the index's judge admit {key:?}");
    }
    assert!(crate::lineage::lineage_of(&standing, &end).is_some_and(|l| l.sources.contains_key(&start)), "the end of the chain still names the turn it began from");

    apply(&mut handle, 200, Batch::new().delete(start.clone()).delete(itself.clone()));
    let gone = store.snapshot();
    assert!(!judged(&gone, &admin, &end) && !crate::kept_readers::roster_admits_row(&gone, &admin, &end), "the turn gone: the end of the chain is judged by its mark, and the outsider is given nothing");
    assert!(judged(&gone, &in_thread, &end) && judged(&gone, &owner, &end), "the turn gone: its member and the Owner still read the end of the chain");
}
