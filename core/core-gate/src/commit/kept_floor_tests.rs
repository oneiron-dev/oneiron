//! Need G50, run 4, piece 1: the commit's kept floors and ABSENCE. Machine 2 holds a private thread's turn and its
//! conversation (which names the thread) before the act that starts the thread is counted there.

use super::*;
use core_base::fingerprint::Purpose;
use core_rows::conversation::{ConversationBody, ConversationId, MessageBody, MessageId, SessionBody, SessionId, TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN, TurnBody, TurnId, Within, conversation_key, message_key, session_key, turn_key};
use core_rows::scope::{Axis, Moment, level};
use core_rows::store::{Change, Expected, Stamp};
use core_scope::reader::Sources;
use core_store::{Store, WriteHandle};

const P: Purpose = Purpose::new("test.gate.kept_floor");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn place(axis: &str) -> Place {
    Place { relationship: Axis::One(id(axis)), ..Place::whole_world(id("world")) }
}
fn apply(w: &mut WriteHandle, at: u64, batch: Batch) {
    let stamp = Stamp { who: id("ana"), when: Moment(at), basis: id("act"), machine: id("machine 2") };
    w.apply(Change::from_batch(batch, &stamp)).expect("the batch applies");
}
/// A conversation held in `within`, born with its session and one turn at `at`: the batch, and the turn's key.
fn born(name: &str, within: Option<Within>, at: Place) -> (Batch, RowKey) {
    let c = ConversationId::of(&[name.as_bytes()]);
    let conversation = ConversationBody { person: id("ana"), at: Moment(1), level: level::PRIVATE, within, kept: Vec::new() };
    let turn = TurnBody { conversation: c, session: SessionId::of(&[b"s"]), author: id("ana"), at: Moment(1), follows: None, thread: None, text: format!("the words of {name}"), level: level::PRIVATE, kept: Vec::new() };
    let session = SessionBody { conversation: c, at: Moment(1), anchor: None, seated: None, level: level::PRIVATE, kept: Vec::new() };
    let key = turn_key(c, TurnId::of(&[name.as_bytes()]));
    let batch = Batch::new()
        .put(Draft::in_form(session_key(c, SessionId::of(&[b"s"])), TABLE_SESSION, at, &session).expect("a form encodes"))
        .expect(conversation_key(c), Expected::Absent)
        .put(Draft::in_form(conversation_key(c), TABLE_CONVERSATION, at, &conversation).expect("a form encodes"))
        .expect(key.clone(), Expected::Absent)
        .put(Draft::in_form(key.clone(), TABLE_TURN, at, &turn).expect("a form encodes"));
    (batch, key)
}

#[test]
fn g50_a_kept_put_whose_act_was_served_a_turn_before_its_roster_is_refused() {
    let thread = Within::Thread(id("the thread"));
    let (store, mut w) = Store::open_in_memory();
    let (arrived, turn) = born("the thread's", Some(thread), place("thread"));
    apply(&mut w, 5, arrived);
    let check = |batch: &Batch, served: &[&RowKey]| check_kept_rows_over(&store.snapshot(), batch, &[], &Sources::Proved(Vec::new()), served).map_err(|r| r.word);

    let (at_the_room, _) = born("a copy at the room", None, place("room"));
    assert_eq!(check(&at_the_room, &[&turn]), Err(KEPT_ROW_OUTSIDE_ITS_READING), "an act served the turn before its roster puts nothing");
    let (at_home, _) = born("a copy at home", None, place("home"));
    assert_eq!(check(&at_home, &[&turn]), Err(KEPT_ROW_OUTSIDE_ITS_READING), "nor at home");
    assert_eq!(check(&at_the_room, &[]), Ok(()), "the same put by an act served nothing of it lands");
    let (in_the_thread, _) = born("another in the thread", Some(thread), place("thread"));
    assert_eq!(check(&in_the_thread, &[]), Err(KEPT_ROW_OUTSIDE_ITS_READING), "a conversation that names a roster not folded here is not born");

    apply(&mut w, 6, Batch::new().put(Draft::new(core_memory::kept_readers::roster_key(thread), core_scope::KIND_THREAD_AUDIENCE, place("thread"), b"the thread's roster".to_vec())));
    assert_eq!(check(&in_the_thread, &[&turn]), Ok(()), "the roster folded: a turn of the thread at its place lands");
    // A turn that arrived without its conversation: a message of it says nowhere it belongs (a session or turn with
    // no conversation is refused first by the shape check, `memory.wrong_shape`).
    let alone = Batch::new().put(born("an orphan", None, place("home")).0.wants.into_iter().filter_map(|want| match want {
        Want::Put(d) if d.key.table == TABLE_TURN => Some(d),
        _ => None,
    }).next().expect("the turn's draft"));
    apply(&mut w, 7, alone);
    let (c, t) = (ConversationId::of(&[b"an orphan"]), TurnId::of(&[b"an orphan"]));
    let m = MessageBody { conversation: c, turn: t, order: 0, text: "more of it".into(), level: level::PRIVATE, kept: Vec::new() };
    let key = message_key(c, t, MessageId::of(&[b"m"]));
    let message = Batch::new().expect(key.clone(), Expected::Absent).put(Draft::in_form(key, TABLE_MESSAGE, place("home"), &m).expect("a form encodes"));
    assert_eq!(check(&message, &[]), Err(KEPT_ROW_OUTSIDE_ITS_READING), "a message of a turn whose conversation stands nowhere here is not born");
    let (no_roster_named, _) = born("a person's own at the thread's place", None, place("thread"));
    assert_eq!(check(&no_roster_named, &[]), Err(KEPT_ROW_OUTSIDE_ITS_READING), "a conversation at a roster's place names that roster");
}

#[test]
fn talk_n10_place_floor_holds_a_private_threads_place_inside_its_rooms_for_its_anchor_turn_alone() {
    use core_scope::audience::Shown;
    use core_scope::reader::Source;
    use core_scope::roles::RoomRoles;
    use core_scope::room::RoomRoster;
    use core_scope::thread::PrivateThread;
    use core_scope::{
        Actor, ActorKind, KIND_ROOM_ROSTER, KIND_THREAD_AUDIENCE, TABLE_ROOM, TABLE_THREAD,
        VaultStanding,
    };

    let ana = Actor {
        who: id("ana"),
        kind: ActorKind::Human,
    };
    let room_place = place("room-1");
    let other_room_place = place("room-2");
    let thread_place = place("thread-1");
    let room1 = RoomRoster::make_at(room_place, RoomRoles::shipped(), &ana, Moment(1))
        .expect("room 1")
        .roster;
    let room2 = RoomRoster::make_at(other_room_place, RoomRoles::shipped(), &ana, Moment(2))
        .expect("room 2")
        .roster;
    let thread1 =
        PrivateThread::start_in(&room1, thread_place, &ana, VaultStanding::Other, Moment(3))
            .expect("thread 1")
            .roster;

    let (store, mut w) = Store::open_in_memory();
    apply(
        &mut w,
        4,
        Batch::new()
            .put(Draft::new(
                RowKey::by_id(TABLE_ROOM, room1.room()),
                KIND_ROOM_ROSTER,
                room_place,
                room1.to_bytes(),
            ))
            .put(Draft::new(
                RowKey::by_id(TABLE_ROOM, room2.room()),
                KIND_ROOM_ROSTER,
                other_room_place,
                room2.to_bytes(),
            ))
            .put(Draft::new(
                RowKey::by_id(TABLE_THREAD, thread1.thread()),
                KIND_THREAD_AUDIENCE,
                thread_place,
                thread1.to_bytes(),
            )),
    );

    let c1 = ConversationId::of(&[b"c1"]);
    let s1 = SessionId::of(&[b"s1"]);
    let anchor_id = TurnId::of(&[b"anchor"]);
    let sibling_id = TurnId::of(&[b"sibling"]);
    let anchor_key = turn_key(c1, anchor_id);
    let sibling_key = turn_key(c1, sibling_id);
    let anchor_msg_key = message_key(c1, anchor_id, MessageId::of(&[b"am0"]));
    let conv1 = ConversationBody {
        person: id("ana"),
        at: Moment(5),
        level: level::PUBLIC,
        within: Some(Within::Room(room1.room())),
        kept: Vec::new(),
    };
    let sess1 = SessionBody {
        conversation: c1,
        at: Moment(5),
        anchor: None,
        seated: None,
        level: level::PUBLIC,
        kept: Vec::new(),
    };
    let anchor_body = TurnBody {
        conversation: c1,
        session: s1,
        author: id("ana"),
        at: Moment(5),
        follows: None,
        thread: None,
        text: String::new(),
        level: level::SENSITIVE,
        kept: Vec::new(),
    };
    let sibling_body = TurnBody {
        conversation: c1,
        session: s1,
        author: id("ana"),
        at: Moment(6),
        follows: Some(anchor_id),
        thread: None,
        text: String::new(),
        level: level::PUBLIC,
        kept: Vec::new(),
    };
    let anchor_msg = MessageBody {
        conversation: c1,
        turn: anchor_id,
        order: 0,
        text: "trunk".into(),
        level: level::SENSITIVE,
        kept: Vec::new(),
    };
    apply(
        &mut w,
        6,
        Batch::new()
            .put(
                Draft::in_form(conversation_key(c1), TABLE_CONVERSATION, room_place, &conv1)
                    .unwrap(),
            )
            .put(Draft::in_form(session_key(c1, s1), TABLE_SESSION, room_place, &sess1).unwrap())
            .put(Draft::in_form(anchor_key.clone(), TABLE_TURN, room_place, &anchor_body).unwrap())
            .put(
                Draft::in_form(sibling_key.clone(), TABLE_TURN, room_place, &sibling_body).unwrap(),
            )
            .put(
                Draft::in_form(anchor_msg_key.clone(), TABLE_MESSAGE, room_place, &anchor_msg)
                    .unwrap(),
            ),
    );

    let c2 = ConversationId::of(&[b"c2"]);
    let s2 = SessionId::of(&[b"s2"]);
    let foreign_anchor_id = TurnId::of(&[b"foreign-anchor"]);
    let foreign_anchor_key = turn_key(c2, foreign_anchor_id);
    let conv2 = ConversationBody {
        person: id("ana"),
        at: Moment(7),
        level: level::PUBLIC,
        within: Some(Within::Room(room2.room())),
        kept: Vec::new(),
    };
    let sess2 = SessionBody {
        conversation: c2,
        at: Moment(7),
        anchor: None,
        seated: None,
        level: level::PUBLIC,
        kept: Vec::new(),
    };
    let foreign_anchor_body = TurnBody {
        conversation: c2,
        session: s2,
        author: id("ana"),
        at: Moment(7),
        follows: None,
        thread: None,
        text: String::new(),
        level: level::PUBLIC,
        kept: Vec::new(),
    };
    apply(
        &mut w,
        7,
        Batch::new()
            .put(
                Draft::in_form(
                    conversation_key(c2),
                    TABLE_CONVERSATION,
                    other_room_place,
                    &conv2,
                )
                .unwrap(),
            )
            .put(
                Draft::in_form(session_key(c2, s2), TABLE_SESSION, other_room_place, &sess2)
                    .unwrap(),
            )
            .put(
                Draft::in_form(
                    foreign_anchor_key.clone(),
                    TABLE_TURN,
                    other_room_place,
                    &foreign_anchor_body,
                )
                .unwrap(),
            ),
    );

    let ts = SessionId::of(&[b"ts"]);
    let t1_id = TurnId::of(&[b"t1"]);
    let t1_key = turn_key(c1, t1_id);
    let tm1_key = message_key(c1, t1_id, MessageId::of(&[b"tm1"]));
    let thread_post = |band: u8| {
        let sess = SessionBody {
            conversation: c1,
            at: Moment(10),
            anchor: None,
            seated: None,
            level: band,
            kept: Vec::new(),
        };
        let turn = TurnBody {
            conversation: c1,
            session: ts,
            author: id("ana"),
            at: Moment(10),
            follows: Some(anchor_id),
            thread: Some(anchor_id),
            text: String::new(),
            level: band,
            kept: Vec::new(),
        };
        let msg = MessageBody {
            conversation: c1,
            turn: t1_id,
            order: 0,
            text: "private".into(),
            level: band,
            kept: Vec::new(),
        };
        Batch::new()
            .expect(session_key(c1, ts), Expected::Absent)
            .put(Draft::in_form(session_key(c1, ts), TABLE_SESSION, thread_place, &sess).unwrap())
            .expect(t1_key.clone(), Expected::Absent)
            .put(Draft::in_form(t1_key.clone(), TABLE_TURN, thread_place, &turn).unwrap())
            .expect(tm1_key.clone(), Expected::Absent)
            .put(Draft::in_form(tm1_key.clone(), TABLE_MESSAGE, thread_place, &msg).unwrap())
    };
    let anchor_shown = Shown {
        row: crate::view::shown_id(&anchor_key),
        place: room_place,
        written: Moment(5),
        level: level::SENSITIVE,
    };
    let snap = store.snapshot();

    assert_eq!(
        check_kept_rows_over(
            &snap,
            &thread_post(level::SENSITIVE),
            &[anchor_shown],
            &Sources::Proved(Vec::new()),
            &[&anchor_key],
        )
        .map_err(|r| r.word),
        Ok(()),
        "reading only the thread's own trunk anchor turn passes"
    );
    assert_eq!(
        check_kept_rows_over(
            &snap,
            &thread_post(level::PUBLIC),
            &[anchor_shown],
            &Sources::Proved(Vec::new()),
            &[&anchor_key],
        )
        .map_err(|r| r.word),
        Err(KEPT_ROW_BELOW_ITS_READING),
        "band floor over the anchor turn stays enforced"
    );
    for (label, extra_key) in [
        ("sibling turn", &sibling_key),
        ("anchor message", &anchor_msg_key),
        ("conversation", &conversation_key(c1)),
    ] {
        let extra = Shown {
            row: crate::view::shown_id(extra_key),
            place: room_place,
            written: Moment(5),
            level: level::PUBLIC,
        };
        assert_eq!(
            check_kept_rows_over(
                &snap,
                &thread_post(level::SENSITIVE),
                &[anchor_shown, extra],
                &Sources::Proved(Vec::new()),
                &[&anchor_key, extra_key],
            )
            .map_err(|r| r.word),
            Err(KEPT_ROW_OUTSIDE_ITS_READING),
            "reading {label} beside the anchor is refused"
        );
    }
    assert_eq!(
        check_kept_rows_over(
            &snap,
            &thread_post(level::SENSITIVE),
            &[],
            &Sources::Proved(vec![Source {
                shown: anchor_shown,
                to: None,
            }]),
            &[&anchor_key],
        )
        .map_err(|r| r.word),
        Err(KEPT_ROW_OUTSIDE_ITS_READING),
        "anchor from an inner call is refused"
    );
    let foreign_ts = SessionId::of(&[b"fts"]);
    let foreign_t_id = TurnId::of(&[b"ft1"]);
    let foreign_sess = SessionBody {
        conversation: c2,
        at: Moment(11),
        anchor: None,
        seated: None,
        level: level::PUBLIC,
        kept: Vec::new(),
    };
    let foreign_turn = TurnBody {
        conversation: c2,
        session: foreign_ts,
        author: id("ana"),
        at: Moment(11),
        follows: Some(foreign_anchor_id),
        thread: Some(foreign_anchor_id),
        text: String::new(),
        level: level::PUBLIC,
        kept: Vec::new(),
    };
    let foreign_post = Batch::new()
        .expect(session_key(c2, foreign_ts), Expected::Absent)
        .put(
            Draft::in_form(
                session_key(c2, foreign_ts),
                TABLE_SESSION,
                thread_place,
                &foreign_sess,
            )
            .unwrap(),
        )
        .expect(turn_key(c2, foreign_t_id), Expected::Absent)
        .put(
            Draft::in_form(
                turn_key(c2, foreign_t_id),
                TABLE_TURN,
                thread_place,
                &foreign_turn,
            )
            .unwrap(),
        );
    let foreign_shown = Shown {
        row: crate::view::shown_id(&foreign_anchor_key),
        place: other_room_place,
        written: Moment(7),
        level: level::PUBLIC,
    };
    assert_eq!(
        check_kept_rows_over(
            &snap,
            &foreign_post,
            &[foreign_shown],
            &Sources::Proved(Vec::new()),
            &[&foreign_anchor_key],
        )
        .map_err(|r| r.word),
        Err(KEPT_ROW_OUTSIDE_ITS_READING),
        "a foreign room's anchor never passes at another room's thread place"
    );
    apply(&mut w, 10, thread_post(level::SENSITIVE));
    let snap2 = store.snapshot();
    let leak_id = TurnId::of(&[b"leak"]);
    let leak_turn = TurnBody {
        conversation: c1,
        session: s1,
        author: id("ana"),
        at: Moment(12),
        follows: Some(anchor_id),
        thread: None,
        text: String::new(),
        level: level::RESTRICTED,
        kept: Vec::new(),
    };
    let leak_batch = Batch::new()
        .expect(turn_key(c1, leak_id), Expected::Absent)
        .put(Draft::in_form(turn_key(c1, leak_id), TABLE_TURN, room_place, &leak_turn).unwrap());
    let thread_shown = Shown {
        row: crate::view::shown_id(&t1_key),
        place: thread_place,
        written: Moment(10),
        level: level::SENSITIVE,
    };
    assert_eq!(
        check_kept_rows_over(
            &snap2,
            &leak_batch,
            &[thread_shown],
            &Sources::Proved(Vec::new()),
            &[&t1_key],
        )
        .map_err(|r| r.word),
        Err(KEPT_ROW_OUTSIDE_ITS_READING),
        "reverse leak from private thread to room stays refused"
    );
}
