//! Need G50: a turn of a private thread is read by the thread's roster and the Owner, by no one else, through Memory's
//! one read test (`crate::read`): the member in it, a member added later (only from the join), a member who left (what
//! was written while they were in), a holder of vault-wide read outside it, and the Owner. A turn at a place no roster
//! holds is judged by place and band only when its conversation names no room and no thread. A row written FROM such a
//! turn is read by the same roster, whether the turn stands, is gone, or has not arrived; a turn that has arrived
//! before its thread's roster is the Owner's alone until the roster is folded (absence never opens).

use crate::read::{read_row, read_row_by_one_reader, write_target};
use core_base::fingerprint::{Id, Purpose};
use core_rows::conversation::{ConversationBody, ConversationId, SessionId, TABLE_CONVERSATION, TABLE_TURN, TurnBody, TurnId, Within, conversation_key, turn_key};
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
/// The private thread every test here starts, by the id its roster row is keyed by.
fn the_thread() -> Option<Within> {
    Some(Within::Thread(id("the thread")))
}
/// A turn at `place` of the conversation held in `within` (`None`: a person's own), with that conversation's row.
fn say_in(handle: &mut WriteHandle, at: u64, within: Option<Within>, place: Place, text: &str) -> RowKey {
    let conversation = ConversationId::of(&[b"c", format!("{within:?}").as_bytes()]);
    let key = turn_key(conversation, TurnId::of(&[text.as_bytes()]));
    let body = TurnBody { conversation, session: SessionId::of(&[b"s"]), author: id("ana"), at: Moment(at), follows: None, thread: None, text: text.into(), level: level::PRIVATE, kept: Vec::new() };
    let c = ConversationBody { person: id("ana"), at: Moment(at), level: level::PRIVATE, within, kept: Vec::new() };
    let batch = Batch::new().expect(key.clone(), Expected::Absent).put(Draft::in_form(key.clone(), TABLE_TURN, place, &body).expect("a form encodes"));
    apply(handle, at, batch.put(Draft::in_form(conversation_key(conversation), TABLE_CONVERSATION, place, &c).expect("a form encodes")));
    key
}
fn say(handle: &mut WriteHandle, at: u64, place: Place, text: &str) -> RowKey {
    say_in(handle, at, the_thread(), place, text)
}
/// The value a member reads with: the sights their rosters give, as the Gate's `scope_of` makes it.
fn member(who: &str, room: &RoomRoster, thread: &PrivateThread) -> ScopeValue {
    let sights: Vec<Sight> = [room.sights_of(&id(who)), thread.sights_of(&id(who))].concat();
    reader_scope(id(who), Moment(100), Proved::Sights(&sights))
}

#[test]
fn repeated_turn_reads_follow_the_exact_roster_of_each_snapshot() {
    let (store, mut handle) = Store::open_in_memory();
    let here = place("room");
    let ana = human("ana");
    let room = RoomRoster::make_at(here, RoomRoles::shipped(), &ana, Moment(1))
        .unwrap()
        .roster;
    let put = |room: &RoomRoster| {
        Batch::new().put(Draft::new(
            RowKey::by_id(TABLE_ROOM, room.room()),
            KIND_ROOM_ROSTER,
            here,
            room.to_bytes(),
        ))
    };
    apply(&mut handle, 1, put(&room));
    let turn = say_in(&mut handle, 2, Some(Within::Room(room.room())), here, "tea");
    let before = store.snapshot();
    let sight = Sight {
        place: here,
        window: Window::ALWAYS,
        floor: level::PRIVATE,
    };
    let reader = reader_scope(id("bea"), Moment(5), Proved::Sights(&[sight]));
    let joined = room
        .add(&ana, reader.reader, History::Full, None, Moment(3))
        .unwrap()
        .roster;
    apply(&mut handle, 3, put(&joined));
    let after = store.snapshot();
    for _ in 0..3 {
        assert!(read_row_by_one_reader(&before, &reader, &turn).is_none());
        assert!(read_row_by_one_reader(&after, &reader, &turn).is_some());
    }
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
    let body = RecordBody {
        text: "a summary of the private word".into(),
        fields: Default::default(),
        writer: Writer {
            id: id("ana"),
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        level: level::PRIVATE,
        occurred: None,
    };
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
        let body = RecordBody {
            text: format!("link {n}"),
            fields: Default::default(),
            writer: Writer {
                id: id("ana"),
                class: WriterClass::Human,
            },
            source: Source::UserStated,
            level: level::PRIVATE,
            occurred: None,
        };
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

#[test]
fn root_house_room_does_not_leak_absent_child_derived_row() {
    use crate::kept_readers::{given_to_the_owner_alone, roster_admits_row};
    use crate::read::{count_rows, read_rows};
    use core_rows::memory::{Filter, RecordBody, RecordId, Source, Writer, WriterClass, record_key};

    let root = Place::whole_world(world());
    let child_place = place("other-company");
    let thread_place = place("private-thread");
    let ana = human("ana");

    // Machine 1 produces a child-company turn, a private-thread turn, and derived summaries.
    let (src_store, mut src_handle) = Store::open_in_memory();
    let mut child = RoomRoster::make_at(child_place, RoomRoles::shipped(), &ana, Moment(1))
        .expect("child room")
        .roster;
    child = child
        .add(&ana, id("child-agent"), History::Full, None, Moment(2))
        .expect("child agent")
        .roster;
    let mut thread =
        PrivateThread::start_in(&child, thread_place, &ana, VaultStanding::Other, Moment(3))
            .expect("private thread")
            .roster;
    thread = thread
        .add(&ana, id("thread-agent"), History::Full, Moment(4))
        .expect("thread agent")
        .roster;
    let child_id = child.room();
    let thread_id = id("absent-private-thread");

    let child_turn = say_in(
        &mut src_handle,
        10,
        Some(Within::Room(child_id)),
        child_place,
        "other company secret",
    );
    let thread_turn = say_in(
        &mut src_handle,
        11,
        Some(Within::Thread(thread_id)),
        thread_place,
        "private thread secret",
    );

    let child_summary = record_key(RecordId::of(&[b"absent-child-summary"]));
    let thread_summary = record_key(RecordId::of(&[b"absent-thread-summary"]));
    let child_lineage =
        crate::lineage::lineage_for(&src_store.snapshot(), std::slice::from_ref(&child_turn))
            .expect("child lineage");
    let thread_lineage =
        crate::lineage::lineage_for(&src_store.snapshot(), std::slice::from_ref(&thread_turn))
            .expect("thread lineage");
    let mk_summary = |text: &str| RecordBody {
        text: text.into(),
        fields: Default::default(),
        writer: Writer {
            id: id("ana"),
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        level: level::PRIVATE,
        occurred: None,
    };
    let derived_batch = Batch::new()
        .put(Draft::of(
            child_summary.clone(),
            crate::shapes::KIND_RECORD,
            root,
            &mk_summary("derived child summary"),
        ))
        .put(crate::lineage::lineage_draft(
            &child_summary,
            root,
            &child_lineage,
        ))
        .put(Draft::of(
            thread_summary.clone(),
            crate::shapes::KIND_RECORD,
            root,
            &mk_summary("derived thread summary"),
        ))
        .put(crate::lineage::lineage_draft(
            &thread_summary,
            root,
            &thread_lineage,
        ));

    // Machine 2 holds ONLY root house room H (with house_agent seated History::Full)
    // and receives the derived rows BEFORE the turns or child/thread rosters arrive.
    let (dst_store, mut dst_handle) = Store::open_in_memory();
    let mut house = RoomRoster::make_at(root, RoomRoles::shipped(), &ana, Moment(1))
        .expect("house room")
        .roster;
    house = house
        .add(&ana, id("house-agent"), History::Full, None, Moment(2))
        .expect("house agent")
        .roster;
    let house_id = house.room();
    apply(
        &mut dst_handle,
        5,
        Batch::new().put(Draft::new(
            RowKey::by_id(TABLE_ROOM, house_id),
            KIND_ROOM_ROSTER,
            root,
            house.to_bytes(),
        )),
    );
    apply(&mut dst_handle, 12, derived_batch);

    let owner = reader_scope(
        id("owner"),
        Moment(100),
        Proved::Owner { worlds: &[world()] },
    );
    let house_agent = reader_scope(
        id("house-agent"),
        Moment(100),
        Proved::Sights(&house.sights_of(&id("house-agent"))),
    );
    let admin = reader_scope(
        id("eve"),
        Moment(100),
        Proved::Sights(&[Sight {
            place: root,
            window: Window::ALWAYS,
            floor: level::RESTRICTED,
        }]),
    );
    let child_agent = reader_scope(
        id("child-agent"),
        Moment(100),
        Proved::Sights(&[Sight {
            place: root,
            window: Window::ALWAYS,
            floor: level::RESTRICTED,
        }]),
    );
    let thread_agent = reader_scope(
        id("thread-agent"),
        Moment(100),
        Proved::Sights(&[Sight {
            place: root,
            window: Window::ALWAYS,
            floor: level::RESTRICTED,
        }]),
    );

    let given = |view: &dyn core_rows::store::View, scope: &ScopeValue, key: &RowKey| {
        let one = read_row_by_one_reader(view, scope, key).is_some();
        assert_eq!(one, read_row(view, scope, key).is_some());
        assert_eq!(one, write_target(view, scope, key, false).is_ok());
        let scanned = read_rows(view, scope, &key.table, &Filter::default(), 0)
            .iter()
            .any(|seen| seen.key == *key);
        assert_eq!(one, scanned);
        one
    };

    let before = dst_store.snapshot();
    for key in [&child_summary, &thread_summary] {
        assert!(
            !given(&before, &house_agent, key) && !roster_admits_row(&before, &house_agent, key),
            "root house room must never open absent child/thread derived row {key:?}"
        );
        assert!(
            !given(&before, &admin, key) && !roster_admits_row(&before, &admin, key),
            "vault-wide non-Owner must not read absent child/thread derived row {key:?}"
        );
        assert!(given(&before, &owner, key), "Owner reads {key:?}");
        assert!(
            given_to_the_owner_alone(&before, key),
            "given_to_the_owner_alone must be true while child/thread roster is absent"
        );
    }
    assert_eq!(
        count_rows(
            &before,
            &house_agent,
            &child_summary.table,
            &Filter::default()
        ),
        0
    );

    // Once the child room and private thread rosters arrive, only their own members read them.
    let rosters_batch = Batch::new()
        .put(Draft::new(
            RowKey::by_id(TABLE_ROOM, child_id),
            KIND_ROOM_ROSTER,
            child_place,
            child.to_bytes(),
        ))
        .put(Draft::new(
            RowKey::by_id(TABLE_THREAD, thread_id),
            KIND_THREAD_AUDIENCE,
            thread_place,
            thread.to_bytes(),
        ));
    apply(&mut dst_handle, 15, rosters_batch);

    let after = dst_store.snapshot();
    assert!(given(&after, &child_agent, &child_summary));
    assert!(!given(&after, &house_agent, &child_summary));
    assert!(!given_to_the_owner_alone(&after, &child_summary));

    assert!(given(&after, &thread_agent, &thread_summary));
    assert!(!given(&after, &house_agent, &thread_summary));
    assert!(!given_to_the_owner_alone(&after, &thread_summary));
}

#[test]
fn root_house_room_does_not_block_child_subplace_derived_row() {
    use crate::kept_readers::{given_to_the_owner_alone, roster_admits_row};
    use core_rows::memory::{RecordBody, RecordId, Source, Writer, WriterClass, record_key};

    let (store, mut handle) = Store::open_in_memory();
    let root = Place::whole_world(world());
    let company_place = place("child-company");
    let sub_place = Place {
        relationship: Axis::One(id("child-company")),
        project: Axis::One(id("sub-project")),
        ..root
    };
    let ana = human("ana");

    let mut house = RoomRoster::make_at(root, RoomRoles::shipped(), &ana, Moment(1))
        .expect("house room")
        .roster;
    house = house
        .add(&ana, id("house-agent"), History::Full, None, Moment(2))
        .expect("house agent")
        .roster;

    let mut child = RoomRoster::make_at(company_place, RoomRoles::shipped(), &ana, Moment(1))
        .expect("child room")
        .roster;
    child = child
        .add(&ana, id("child-agent"), History::Full, None, Moment(2))
        .expect("child agent")
        .roster;

    let house_id = house.room();
    let child_id = child.room();
    let batch = Batch::new()
        .put(Draft::new(
            RowKey::by_id(TABLE_ROOM, house_id),
            KIND_ROOM_ROSTER,
            root,
            house.to_bytes(),
        ))
        .put(Draft::new(
            RowKey::by_id(TABLE_ROOM, child_id),
            KIND_ROOM_ROSTER,
            company_place,
            child.to_bytes(),
        ));
    apply(&mut handle, 5, batch);

    let sub_turn = say_in(
        &mut handle,
        10,
        Some(Within::Room(child_id)),
        sub_place,
        "child room turn at narrower sub-place",
    );
    let sub_summary = record_key(RecordId::of(&[b"child-subplace-summary"]));
    let sub_lineage =
        crate::lineage::lineage_for(&store.snapshot(), std::slice::from_ref(&sub_turn))
            .expect("subplace lineage");
    let summary_body = RecordBody {
        text: "summary of child sub-place turn".into(),
        fields: Default::default(),
        writer: Writer {
            id: id("ana"),
            class: WriterClass::Human,
        },
        source: Source::UserStated,
        level: level::PRIVATE,
        occurred: None,
    };
    apply(
        &mut handle,
        11,
        Batch::new()
            .put(Draft::of(
                sub_summary.clone(),
                crate::shapes::KIND_RECORD,
                sub_place,
                &summary_body,
            ))
            .put(crate::lineage::lineage_draft(
                &sub_summary,
                sub_place,
                &sub_lineage,
            )),
    );

    let owner = reader_scope(
        id("owner"),
        Moment(100),
        Proved::Owner { worlds: &[world()] },
    );
    let house_agent = reader_scope(
        id("house-agent"),
        Moment(100),
        Proved::Sights(&house.sights_of(&id("house-agent"))),
    );
    let child_agent = reader_scope(
        id("child-agent"),
        Moment(100),
        Proved::Sights(&child.sights_of(&id("child-agent"))),
    );

    let sees = |view: &dyn core_rows::store::View, scope: &ScopeValue, key: &RowKey| {
        let one = read_row_by_one_reader(view, scope, key).is_some();
        assert_eq!(one, read_row(view, scope, key).is_some());
        assert_eq!(one, write_target(view, scope, key, false).is_ok());
        one
    };

    let view = store.snapshot();
    for key in [&sub_turn, &sub_summary] {
        assert!(
            sees(&view, &child_agent, key) && roster_admits_row(&view, &child_agent, key),
            "child member not in root house room must read {key:?}"
        );
        assert!(
            !sees(&view, &house_agent, key) && !roster_admits_row(&view, &house_agent, key),
            "house member outside child room must not read {key:?}"
        );
        assert!(sees(&view, &owner, key));
        assert!(!given_to_the_owner_alone(&view, key));
    }

    // Even after the sub-place turn is deleted (conversation still stands), child_agent still reads.
    apply(&mut handle, 15, Batch::new().delete(sub_turn));
    let gone = store.snapshot();
    assert!(sees(&gone, &child_agent, &sub_summary));
    assert!(!sees(&gone, &house_agent, &sub_summary));
    assert!(sees(&gone, &owner, &sub_summary));
    assert!(!given_to_the_owner_alone(&gone, &sub_summary));
}

#[test]
fn root_house_room_preserves_belongs_home_reads() {
    use crate::kept_readers::{given_to_the_owner_alone, roster_admits_row};
    use core_rows::memory::{RecordBody, RecordId, Source, Writer, WriterClass, record_key};

    let (store, mut handle) = Store::open_in_memory();
    let root = Place::whole_world(world());
    let child_place = place("elsewhere");
    let founder = human("founder");

    // House room stands at root = Place::whole_world(W); neither ana nor eve is in it.
    let mut house = RoomRoster::make_at(root, RoomRoles::shipped(), &founder, Moment(1))
        .expect("house room")
        .roster;
    house = house
        .add(&founder, id("house-agent"), History::Full, None, Moment(2))
        .expect("house agent")
        .roster;
    let house_id = house.room();
    apply(
        &mut handle,
        5,
        Batch::new().put(Draft::new(
            RowKey::by_id(TABLE_ROOM, house_id),
            KIND_ROOM_ROSTER,
            root,
            house.to_bytes(),
        )),
    );

    let say_home = |handle: &mut WriteHandle, at: u64, tag: &[u8], at_place: Place, text: &str| {
        let conversation = ConversationId::of(&[b"home-conv", tag]);
        let key = turn_key(conversation, TurnId::of(&[tag, text.as_bytes()]));
        let body = TurnBody {
            conversation,
            session: SessionId::of(&[b"s"]),
            author: id("ana"),
            at: Moment(at),
            follows: None,
            thread: None,
            text: text.into(),
            level: level::PRIVATE,
            kept: Vec::new(),
        };
        let c = ConversationBody {
            person: id("ana"),
            at: Moment(at),
            level: level::PRIVATE,
            within: None,
            kept: Vec::new(),
        };
        let batch = Batch::new()
            .expect(key.clone(), Expected::Absent)
            .put(Draft::in_form(key.clone(), TABLE_TURN, at_place, &body).expect("turn encodes"))
            .put(
                Draft::in_form(
                    conversation_key(conversation),
                    TABLE_CONVERSATION,
                    at_place,
                    &c,
                )
                .expect("conversation encodes"),
            );
        apply(handle, at, batch);
        key
    };

    let child_home = say_home(&mut handle, 10, b"child", child_place, "home at child");
    let root_home = say_home(&mut handle, 11, b"root", root, "home at root");

    let mk_derived = |handle: &mut WriteHandle,
                      at: u64,
                      rec_tag: &[u8],
                      src: &RowKey,
                      at_place: Place| {
        let key = record_key(RecordId::of(&[rec_tag]));
        let lineage = crate::lineage::lineage_for(&store.snapshot(), std::slice::from_ref(src))
            .expect("home lineage");
        let body = RecordBody {
            text: "derived from home turn".into(),
            fields: Default::default(),
            writer: Writer {
                id: id("ana"),
                class: WriterClass::Human,
            },
            source: Source::UserStated,
            level: level::PRIVATE,
            occurred: None,
        };
        apply(
            handle,
            at,
            Batch::new()
                .put(Draft::of(
                    key.clone(),
                    crate::shapes::KIND_RECORD,
                    at_place,
                    &body,
                ))
                .put(crate::lineage::lineage_draft(&key, at_place, &lineage)),
        );
        key
    };

    let child_home_summary = mk_derived(
        &mut handle,
        12,
        b"child-home-summary",
        &child_home,
        child_place,
    );
    let root_home_summary = mk_derived(&mut handle, 13, b"root-home-summary", &root_home, root);

    let owner = reader_scope(
        id("owner"),
        Moment(100),
        Proved::Owner { worlds: &[world()] },
    );
    let admin = reader_scope(
        id("eve"),
        Moment(100),
        Proved::Sights(&[Sight {
            place: root,
            window: Window::ALWAYS,
            floor: level::RESTRICTED,
        }]),
    );
    let ana_reader = reader_scope(
        id("ana"),
        Moment(100),
        Proved::Sights(&[Sight {
            place: root,
            window: Window::ALWAYS,
            floor: level::RESTRICTED,
        }]),
    );
    let house_agent = reader_scope(
        id("house-agent"),
        Moment(100),
        Proved::Sights(&house.sights_of(&id("house-agent"))),
    );

    let sees = |view: &dyn core_rows::store::View, scope: &ScopeValue, key: &RowKey| {
        let one = read_row_by_one_reader(view, scope, key).is_some();
        assert_eq!(one, read_row(view, scope, key).is_some());
        assert_eq!(one, write_target(view, scope, key, false).is_ok());
        one
    };

    let view = store.snapshot();
    // At child place with no room/thread, authorized non-Owners read Belongs::Home turn & derived row.
    for key in [&child_home, &child_home_summary] {
        assert!(
            sees(&view, &admin, key) && roster_admits_row(&view, &admin, key),
            "non-Owner admin with sight must read Belongs::Home {key:?} at child place"
        );
        assert!(sees(&view, &ana_reader, key));
        assert!(sees(&view, &owner, key));
        assert!(!given_to_the_owner_alone(&view, key));
    }

    // At root where house room stands, the conversation's non-Owner person reads her own
    // Belongs::Home turn & derived row, while an unrelated house-room member does not.
    for key in [&root_home, &root_home_summary] {
        assert!(
            sees(&view, &ana_reader, key) && roster_admits_row(&view, &ana_reader, key),
            "conversation person (non-Owner with sight) must read Belongs::Home {key:?} at root"
        );
        assert!(
            !sees(&view, &house_agent, key),
            "unrelated house-room member must not read another person's Belongs::Home {key:?} at root"
        );
        assert!(sees(&view, &owner, key));
        assert!(!given_to_the_owner_alone(&view, key));
    }
}

/// A pack's own Grant on the way of a person's act (`read_row_for_its_caller` and
/// `plain_row_shown_to_with_packs`) judges room/thread roster membership against the proved
/// non-pack caller while keeping the pack's own Grant reach and band ceiling enforced, and never
/// opens access for an outsider, a `FromNow` pre-join turn, or a pack acting on its own.
#[test]
fn pack_on_way_reads_room_turn_and_derived_plain_row_only_for_admitted_caller() {
    use crate::lineage::plain_row_shown_to_with_packs;
    use crate::read::{read_row_acting_for_its_holder, read_row_for_its_caller};
    use core_base::register::Name;
    use core_rows::store::{KindDecl, ReaderRule, Shape, View};

    let (store, mut handle) = Store::open_in_memory();
    let ana = human("ana");
    let room_place = place("room-pack-way");
    let mut room = RoomRoster::make_at(room_place, RoomRoles::shipped(), &ana, Moment(1))
        .expect("room")
        .roster;
    let room_id = room.room();
    room = room
        .add(&ana, id("seat-full"), History::Full, None, Moment(2))
        .expect("add full")
        .roster;
    let t_before = say_in(&mut handle, 5, Some(Within::Room(room_id)), room_place, "before join");
    room = room
        .add(&ana, id("seat-from-now"), History::FromNow, None, Moment(10))
        .expect("add from_now")
        .roster;
    let t_after = say_in(&mut handle, 15, Some(Within::Room(room_id)), room_place, "after join");
    // Sealed turn inside the room (band above pack's RESTRICTED ceiling).
    let sealed_tag = format!("{:?}", Some(Within::Room(room_id)));
    let sealed_conv = ConversationId::of(&[b"c", sealed_tag.as_bytes()]);
    let t_sealed = turn_key(sealed_conv, TurnId::of(&[b"sealed"]));
    let sealed_body = TurnBody {
        conversation: sealed_conv,
        session: SessionId::of(&[b"s"]),
        author: id("ana"),
        at: Moment(16),
        follows: None,
        thread: None,
        text: "sealed".into(),
        level: level::SEALED,
        kept: Vec::new(),
    };
    apply(
        &mut handle,
        16,
        Batch::new()
            .expect(t_sealed.clone(), Expected::Absent)
            .put(
                Draft::in_form(t_sealed.clone(), TABLE_TURN, room_place, &sealed_body)
                    .expect("enc"),
            ),
    );
    apply(
        &mut handle,
        17,
        Batch::new().put(Draft::new(
            RowKey::by_id(TABLE_ROOM, room_id),
            KIND_ROOM_ROSTER,
            room_place,
            room.to_bytes(),
        )),
    );

    // Derived plain row (like `dispatch.cursor` / `loop.step`) with `ReaderRule::ReadersOfSources`.
    let plain_kind_name = Name::new("dispatch.cursor");
    let plain_kind =
        KindDecl::new(plain_kind_name.clone(), plain_kind_name.clone(), Shape::Table)
            .read_by(ReaderRule::ReadersOfSources);
    let plain_key = RowKey::by_id(plain_kind_name.clone(), id("cursor-after"));
    let lin = crate::lineage::lineage_for(&store.snapshot(), std::slice::from_ref(&t_after))
        .expect("lineage");
    apply(
        &mut handle,
        18,
        Batch::new()
            .put(Draft::new(plain_key.clone(), plain_kind_name, room_place, b"cur".to_vec()))
            .put(crate::lineage::lineage_draft(&plain_key, room_place, &lin)),
    );

    let view = store.snapshot();
    let pack = reader_scope(
        id("dispatch-pack"),
        Moment(100),
        Proved::Sights(&[Sight {
            place: Place::whole_world(world()),
            window: Window::ALWAYS,
            floor: level::RESTRICTED,
        }]),
    );
    let seat_full = reader_scope(
        id("seat-full"),
        Moment(100),
        Proved::Sights(&room.sights_of(&id("seat-full"))),
    );
    let seat_from_now = reader_scope(
        id("seat-from-now"),
        Moment(100),
        Proved::Sights(&room.sights_of(&id("seat-from-now"))),
    );
    let outsider = reader_scope(
        id("outsider"),
        Moment(100),
        Proved::Sights(&[Sight {
            place: Place::whole_world(world()),
            window: Window::ALWAYS,
            floor: level::RESTRICTED,
        }]),
    );
    let owner = reader_scope(id("owner"), Moment(100), Proved::Owner { worlds: &[world()] });

    // Pack acting on behalf of admitted room members sees their visible turns.
    assert!(read_row_for_its_caller(&view, &pack, &seat_full, &t_before).is_some());
    assert!(read_row_for_its_caller(&view, &pack, &seat_full, &t_after).is_some());
    assert!(read_row_for_its_caller(&view, &pack, &seat_from_now, &t_after).is_some());
    assert!(read_row_for_its_caller(&view, &pack, &owner, &t_after).is_some());

    // Pack STILL refuses pre-join turns, outsiders, sealed rows, and acting alone.
    assert!(read_row_for_its_caller(&view, &pack, &seat_from_now, &t_before).is_none());
    assert!(read_row_for_its_caller(&view, &pack, &outsider, &t_after).is_none());
    assert!(read_row_for_its_caller(&view, &pack, &owner, &t_sealed).is_none());
    assert!(read_row_by_one_reader(&view, &pack, &t_after).is_none());
    assert!(read_row_acting_for_its_holder(&view, &pack, &t_after).is_none());

    // Derived plain row with `ReadersOfSources` follows the same rule for `[caller, pack]`.
    let plain_row = view.get(&plain_key).expect("plain row stands");
    assert!(plain_row_shown_to_with_packs(
        &view,
        &plain_kind,
        &plain_key,
        &plain_row,
        &[&seat_full, &pack],
        &[false, true],
    ));
    assert!(plain_row_shown_to_with_packs(
        &view,
        &plain_kind,
        &plain_key,
        &plain_row,
        &[&seat_from_now, &pack],
        &[false, true],
    ));
    assert!(!plain_row_shown_to_with_packs(
        &view,
        &plain_kind,
        &plain_key,
        &plain_row,
        &[&outsider, &pack],
        &[false, true],
    ));
    assert!(!plain_row_shown_to_with_packs(
        &view,
        &plain_kind,
        &plain_key,
        &plain_row,
        &[&pack],
        &[true],
    ));
    // Outsider in audience (`packs[2] == false`) still blocks reading.
    assert!(!plain_row_shown_to_with_packs(
        &view,
        &plain_kind,
        &plain_key,
        &plain_row,
        &[&seat_full, &pack, &outsider],
        &[false, true, false],
    ));
}

// Absence must not open a private turn to a vault-wide reader.
#[test]
fn a_threads_turn_before_its_roster_is_folded_is_the_owners_alone() {
    use crate::kept_readers::{given_to_the_owner_alone, roster_admits_row};
    let (store, mut handle) = Store::open_in_memory();
    let turn = say(&mut handle, 5, place("thread"), "the private word");
    let orphan = turn_key(ConversationId::of(&[b"not here"]), TurnId::of(&[b"an orphan"]));
    let body = TurnBody { conversation: ConversationId::of(&[b"not here"]), session: SessionId::of(&[b"s"]), author: id("ana"), at: Moment(6), follows: None, thread: None, text: "an orphan".into(), level: level::PRIVATE, kept: Vec::new() };
    apply(&mut handle, 6, Batch::new().put(Draft::in_form(orphan.clone(), TABLE_TURN, place("elsewhere"), &body).expect("a form encodes")));
    let view = store.snapshot();
    let owner = reader_scope(id("owner"), Moment(100), Proved::Owner { worlds: &[world()] });
    let admin = reader_scope(id("eve"), Moment(100), Proved::Sights(&[Sight { place: Place::whole_world(world()), window: Window::ALWAYS, floor: level::RESTRICTED }]));
    for key in [&turn, &orphan] {
        assert!(read_row_by_one_reader(&view, &owner, key).is_some(), "the Owner reads {key:?}");
        assert!(read_row_by_one_reader(&view, &admin, key).is_none(), "a vault-wide reader is given nothing of {key:?}");
        assert!(!roster_admits_row(&view, &admin, key), "the roster judge admits no vault-wide reader to {key:?}");
        assert!(given_to_the_owner_alone(&view, key), "{key:?} is the Owner's alone");
    }
}
