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
    let act = KeptAct {
        place: place("room"),
        destination: None,
        people: None,
    };
    let check = |batch: &Batch, served: &[&RowKey]| {
        check_kept_rows_over(
            &store.snapshot(),
            &act,
            batch,
            &[],
            &Sources::Proved(Vec::new()),
            served,
        )
        .map_err(|r| r.word)
    };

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
    let thread_dest = thread1.roster();
    let thread_readers = [core_gate_read::view::Reader::Everything {
        reader: id("ana"),
        at: Moment(10),
    }];
    let thread_act = KeptAct {
        place: thread_place,
        destination: Some((&thread_dest, &thread_readers)),
        people: None,
    };

    assert_eq!(
        check_kept_rows_over(
            &snap,
            &thread_act,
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
            &KeptAct {
                place: thread_place,
                destination: None,
                people: None,
            },
            &thread_post(level::SENSITIVE),
            &[anchor_shown],
            &Sources::Proved(Vec::new()),
            &[&anchor_key],
        )
        .map_err(|r| r.word),
        Err(KEPT_ROW_OUTSIDE_ITS_READING),
        "ShownTo::Caller (no bound destination audience) is refused"
    );
    assert_eq!(
        check_kept_rows_over(
            &snap,
            &KeptAct {
                place: Place::whole_world(id("world")),
                destination: Some((&thread_dest, &thread_readers)),
                people: None,
            },
            &thread_post(level::SENSITIVE),
            &[anchor_shown],
            &Sources::Proved(Vec::new()),
            &[&anchor_key],
        )
        .map_err(|r| r.word),
        Err(KEPT_ROW_OUTSIDE_ITS_READING),
        "act judged at enclosing parent place putting at thread_place is refused"
    );
    let sub_place = Place {
        project: Axis::One(id("sub-thread-1")),
        ..thread_place
    };
    let sub_post = {
        let sess = SessionBody {
            conversation: c1,
            at: Moment(10),
            anchor: None,
            seated: None,
            level: level::SENSITIVE,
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
            level: level::SENSITIVE,
            kept: Vec::new(),
        };
        Batch::new()
            .expect(session_key(c1, ts), Expected::Absent)
            .put(Draft::in_form(session_key(c1, ts), TABLE_SESSION, sub_place, &sess).unwrap())
            .expect(t1_key.clone(), Expected::Absent)
            .put(Draft::in_form(t1_key.clone(), TABLE_TURN, sub_place, &turn).unwrap())
    };
    assert_eq!(
        check_kept_rows_over(
            &snap,
            &KeptAct {
                place: sub_place,
                destination: Some((&thread_dest, &thread_readers)),
                people: None,
            },
            &sub_post,
            &[anchor_shown],
            &Sources::Proved(Vec::new()),
            &[&anchor_key],
        )
        .map_err(|r| r.word),
        Err(KEPT_ROW_OUTSIDE_ITS_READING),
        "act judged at sub-place strictly inside thread_place is refused"
    );
    assert_eq!(
        check_kept_rows_over(
            &snap,
            &thread_act,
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
                &thread_act,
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
            &thread_act,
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
            &thread_act,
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
            &KeptAct {
                place: room_place,
                destination: None,
                people: None,
            },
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

/// Real-Gate regression proof for Fix 2: `private_thread_anchor_read` binds strictly to exact
/// `judged.input.place == *thread.place()` and a bound `ShownTo::Input` destination audience.
/// When member `a` can see `anchor` in `room` while thread member `b` cannot (`History::FromNow`
/// after `anchor` in `room`, `History::Full` in private thread): at a sub-place strictly inside
/// `thread.place()`, `ShownTo::Input` narrows `anchor` out at read time via the enclosing
/// private-thread roster (`testkeeper.anchor_unseen`), while `ShownTo::Caller` at that sub-place,
/// parent-place bypasses, and exact-place `ShownTo::Caller` bypasses are refused at commit time
/// with `gate.kept_row_outside_its_reading`; exact `thread.place()` with `ShownTo::Input` narrows
/// `anchor` out for `b`, and succeeds when `b` can see `anchor2`.
#[test]
fn private_thread_anchor_read_enforces_exact_judged_place_and_bound_destination_audience() {
    use crate::Gate;
    use crate::core_body::part_a::memory::{READ_ROW, SeenRow};
    use crate::core_body::part_a::scope::{
        ADD_TO_ROOM, ADD_TO_THREAD, History, MAKE_ROOM, Nothing as ScopeNothing, RoomAdd,
        START_THREAD, ThreadAdd,
    };
    use crate::core_body::part_b::grant::GIVE;
    use crate::core_body::part_b::people::{
        ACCEPT, ENROL_KEY, EnrolKeyArgs, INVITE, InvitationArgs, InviteArgs, Invited,
    };
    use crate::open::{OpenArgs, Start, StoreAt, vault_place};
    use crate::tick::TickBudget;
    use crate::types::{CallAnswer, CallId, CallReq, Ports, Times};
    use core_decls::grant::{GrantKind, Holder, Reach};
    use core_grant::fold::Give;
    use core_pack_api::{
        ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
        HookOutcome, HookPoint, Pin, PlaceFrom, ShownTo, Undo, VerbDecl, Version,
    };
    use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
    use core_people::{PersonId, PersonKind, Presented};
    use core_rows::conversation::PORT_CONVERSATION_KEEPER;
    use core_secret::{KeyHandle, Keystore};
    use serde::{Deserialize, Serialize};
    use std::collections::{BTreeMap, BTreeSet};
    use std::sync::Arc;

    const KEEPER_PACK: Name = Name::new("testkeeper");
    const VERB_TRUNK: Name = Name::new("testkeeper.trunk");
    const VERB_THREAD: Name = Name::new("testkeeper.thread");
    const VERB_THREAD_CALLER: Name = Name::new("testkeeper.thread_caller");
    const EFFECT_ROWS: Name = Name::new("testkeeper.rows");
    const FORM_TRUNK: Name = Name::new("testkeeper.trunk_args");
    const FORM_THREAD: Name = Name::new("testkeeper.thread_args");
    const FORM_DONE: Name = Name::new("testkeeper.done");
    const ANCHOR_UNSEEN: Name = Name::new("testkeeper.anchor_unseen");

    #[derive(Serialize, Deserialize)]
    struct TrunkArgs {
        room: Id,
        conv: ConversationId,
        session: SessionId,
        turn: TurnId,
        first: bool,
        text: String,
    }

    #[derive(Serialize, Deserialize)]
    struct ThreadArgs {
        conv: ConversationId,
        anchor: TurnId,
        session: SessionId,
        turn: TurnId,
        write_place: Place,
        text: String,
    }

    let make_decl = || {
        let mut d = Declaration::new(KEEPER_PACK, Version::new(1, 0, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: EFFECT_ROWS,
            guarded: false,
        }];
        d.ports_filled = vec![PORT_CONVERSATION_KEEPER];
        d.words.error_words = vec![ANCHOR_UNSEEN];
        let write = |name, form, shows_to| VerbDecl {
            place: PlaceFrom::Input,
            shows_to,
            ..VerbDecl::write(
                name,
                form,
                FORM_DONE,
                core_checkin::classes::REVERSIBLE_WORK,
                Undo::Unstated,
                &[EFFECT_ROWS],
            )
        };
        let to_dest = ShownTo::Input {
            people: true,
            contacts: true,
        };
        d.verbs = vec![
            write(VERB_TRUNK, FORM_TRUNK, to_dest),
            write(VERB_THREAD, FORM_THREAD, to_dest),
            write(VERB_THREAD_CALLER, FORM_THREAD, ShownTo::Caller),
        ];
        d
    };

    struct KeeperBody(Pin);
    impl CompiledBody for KeeperBody {
        fn pin(&self) -> Pin {
            self.0.clone()
        }
        fn call(
            &self,
            verb: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let act_in: ActInput = postcard::from_bytes(input).expect("ActInput decodes");
            if *verb == VERB_TRUNK {
                let a: TrunkArgs = postcard::from_bytes(&act_in.args).expect("trunk args");
                let mut batch = Batch::new();
                if a.first {
                    let conv = ConversationBody {
                        person: cx.actor.id,
                        at: cx.at,
                        level: level::PUBLIC,
                        within: Some(Within::Room(a.room)),
                        kept: Vec::new(),
                    };
                    let sess = SessionBody {
                        conversation: a.conv,
                        at: cx.at,
                        anchor: None,
                        seated: None,
                        level: level::PUBLIC,
                        kept: Vec::new(),
                    };
                    batch = batch
                        .expect(conversation_key(a.conv), Expected::Absent)
                        .put(
                            Draft::in_form(
                                conversation_key(a.conv),
                                TABLE_CONVERSATION,
                                cx.place,
                                &conv,
                            )
                            .unwrap(),
                        )
                        .expect(session_key(a.conv, a.session), Expected::Absent)
                        .put(
                            Draft::in_form(
                                session_key(a.conv, a.session),
                                TABLE_SESSION,
                                cx.place,
                                &sess,
                            )
                            .unwrap(),
                        );
                }
                let turn = TurnBody {
                    conversation: a.conv,
                    session: a.session,
                    author: cx.actor.id,
                    at: cx.at,
                    follows: None,
                    thread: None,
                    text: a.text,
                    level: level::PUBLIC,
                    kept: Vec::new(),
                };
                let tkey = turn_key(a.conv, a.turn);
                batch = batch.expect(tkey.clone(), Expected::Absent).put(
                    Draft::in_form(tkey, TABLE_TURN, cx.place, &turn).unwrap(),
                );
                return Ok(Answer {
                    batch,
                    ..Answer::default()
                });
            }
            if *verb == VERB_THREAD || *verb == VERB_THREAD_CALLER {
                let a: ThreadArgs = postcard::from_bytes(&act_in.args).expect("thread args");
                let anchor_key = turn_key(a.conv, a.anchor);
                if view.get(&anchor_key).is_none() {
                    return Err(Refusal::new(
                        ANCHOR_UNSEEN,
                        "anchor turn is not visible to this act",
                    ));
                }
                let sess = SessionBody {
                    conversation: a.conv,
                    at: cx.at,
                    anchor: None,
                    seated: None,
                    level: level::PUBLIC,
                    kept: Vec::new(),
                };
                let turn = TurnBody {
                    conversation: a.conv,
                    session: a.session,
                    author: cx.actor.id,
                    at: cx.at,
                    follows: Some(a.anchor),
                    thread: Some(a.anchor),
                    text: a.text,
                    level: level::PUBLIC,
                    kept: Vec::new(),
                };
                let skey = session_key(a.conv, a.session);
                let tkey = turn_key(a.conv, a.turn);
                let batch = Batch::new()
                    .expect(skey.clone(), Expected::Absent)
                    .put(Draft::in_form(skey, TABLE_SESSION, a.write_place, &sess).unwrap())
                    .expect(tkey.clone(), Expected::Absent)
                    .put(Draft::in_form(tkey, TABLE_TURN, a.write_place, &turn).unwrap());
                return Ok(Answer {
                    batch,
                    ..Answer::default()
                });
            }
            unreachable!("unexpected verb {verb}")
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

    let decl = make_decl();
    let body: Arc<dyn CompiledBody + Send + Sync> = Arc::new(KeeperBody(decl.pin()));
    let folder = tempfile::tempdir().expect("tempdir");
    let mut seq = 2_000u64;
    let next_t = |seq: &mut u64| {
        *seq += 1_000;
        Times {
            recording: Moment(*seq),
            authority: Moment(*seq),
        }
    };
    let mut gate = Gate::open(OpenArgs {
        store: StoreAt::Folder(folder.path().join("vault")),
        keystore: Keystore::open(&folder.path().join("keys")).expect("keystore"),
        compiled: vec![decl.clone()],
        bodies: vec![body],
        ports: Ports::default(),
        start: Start::OwnersKey,
        first_person: "Owner".to_string(),
        times: Times {
            recording: Moment(1_000),
            authority: Moment(1_000),
        },
    })
    .expect("gate opens");
    let owner = gate.signing_key.expect("owner key");

    let call_raw = |gate: &mut Gate,
                    seq: &mut u64,
                    key: KeyHandle,
                    verb: Name,
                    args: Vec<u8>,
                    place: Place|
     -> CallAnswer {
        let t = next_t(seq);
        let call = CallId::of(&[verb.as_str().as_bytes(), &t.recording.0.to_le_bytes()]);
        let msg = gate.challenge_for(call, t).message();
        let presented = Presented::Key {
            key: gate.keystore.public(&key).expect("pub"),
            signature: gate
                .keystore
                .sign(&key, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                .expect("sig"),
        };
        let from_input = gate
            .tables
            .verbs
            .get(&verb)
            .is_some_and(|e| e.decl.place == PlaceFrom::Input);
        let input = ActInput {
            place: from_input.then_some(place),
            args,
            ..ActInput::default()
        }
        .encode();
        gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            },
            t,
        )
    };

    let done_bytes = |ans: CallAnswer, label: &str| -> Vec<u8> {
        match ans {
            CallAnswer::Done { output, .. } => output,
            other => panic!("{label}: expected Done, got {other:?}"),
        }
    };

    let confirm_if_held = |gate: &mut Gate, seq: &mut u64, ans: CallAnswer, label: &str| -> Vec<u8> {
        match ans {
            CallAnswer::Held { held, .. } => {
                let t = next_t(seq);
                let report = crate::walk::bench::confirm_held(gate, &held, t, |g, a, ts| {
                    let call = CallId::of(&[b"confirm", &ts.recording.0.to_le_bytes()]);
                    let msg = g.challenge_for(call, ts).message();
                    let presented = Presented::Key {
                        key: g.keystore.public(&owner).expect("owner pub"),
                        signature: g
                            .keystore
                            .sign(&owner, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                            .expect("owner sig"),
                    };
                    g.call(
                        CallReq {
                            call,
                            verb: crate::core_body::part_b::checkin::ANSWER,
                            input: ActInput {
                                args: postcard::to_allocvec(a).unwrap(),
                                ..ActInput::default()
                            }
                            .encode(),
                            presented,
                            for_whom: None,
                            place: vault_place(),
                        },
                        ts,
                    )
                });
                assert!(
                    report.refused.is_empty(),
                    "{label}: held confirm refused: {report:?}"
                );
                Vec::new()
            }
            other => done_bytes(other, label),
        }
    };

    // Install test keeper pack.
    let installed = call_raw(
        &mut gate,
        &mut seq,
        owner,
        core_pack::verbs::INSTALL,
        decl.encode(),
        vault_place(),
    );
    let _ = confirm_if_held(&mut gate, &mut seq, installed, "install");
    let t = next_t(&mut seq);
    let _ = gate.tick(t, TickBudget::default());

    let invite = |gate: &mut Gate, seq: &mut u64, label: &str| -> (PersonId, KeyHandle) {
        let out = done_bytes(
            call_raw(
                gate,
                seq,
                owner,
                INVITE,
                postcard::to_allocvec(&InviteArgs {
                    kind: PersonKind::Human,
                    label: label.to_string(),
                    lasts: 600_000,
                    by_link: false,
                    asks_account: false,
                })
                .unwrap(),
                vault_place(),
            ),
            "invite",
        );
        let invited: Invited = postcard::from_bytes(&out).unwrap();
        let _ = done_bytes(
            call_raw(
                gate,
                seq,
                owner,
                ACCEPT,
                postcard::to_allocvec(&InvitationArgs {
                    invitation: invited.invitation,
                })
                .unwrap(),
                vault_place(),
            ),
            "accept",
        );
        let key = gate.keystore.generate();
        let public = gate.keystore.public(&key).unwrap();
        let msg = possession_message(
            gate.folded.vault.vault(),
            invited.person,
            public,
            KeyClass::Device,
        );
        let sig = gate.keystore.sign(&key, PURPOSE_KEY_POSSESSION, &msg).unwrap();
        let enrol = call_raw(
            gate,
            seq,
            owner,
            ENROL_KEY,
            postcard::to_allocvec(&EnrolKeyArgs {
                person: invited.person,
                key: public,
                class: KeyClass::Device,
                possession: Some(sig),
            })
            .unwrap(),
            vault_place(),
        );
        let _ = confirm_if_held(gate, seq, enrol, "enrol");
        (invited.person, key)
    };

    let world_id = id("world-fix2");
    let parent_place = Place::whole_world(world_id);
    let room_place = Place {
        relationship: Axis::One(id("room-fix2")),
        ..parent_place
    };
    let thread_place = Place {
        relationship: Axis::One(id("thread-fix2")),
        ..parent_place
    };
    let sub_place = Place {
        facet: Axis::One(id("sub-fix2")),
        ..thread_place
    };

    let (a_person, a_key) = invite(&mut gate, &mut seq, "member-a");
    let (b_person, b_key) = invite(&mut gate, &mut seq, "member-b");

    // Grant both `a` and `b` powers at `parent_place` (enclosing `room_place`, `thread_place`,
    // and `sub_place`) so `a` can invoke verbs at any of those places.
    for person in [a_person, b_person] {
        let give = Give {
            holder: Holder::person(person),
            role: None,
            powers: BTreeSet::from([
                VERB_TRUNK,
                VERB_THREAD,
                VERB_THREAD_CALLER,
                core_decls::grant::powers::READ,
            ]),
            reach: Reach::At(parent_place),
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        let ans = call_raw(
            &mut gate,
            &mut seq,
            owner,
            GIVE,
            postcard::to_allocvec(&give).unwrap(),
            vault_place(),
        );
        let _ = confirm_if_held(&mut gate, &mut seq, ans, "give");
    }

    // Create room at `room_place`; add `a` with History::Full.
    let room_id: Id = postcard::from_bytes(&done_bytes(
        call_raw(
            &mut gate,
            &mut seq,
            owner,
            MAKE_ROOM,
            postcard::to_allocvec(&ScopeNothing).unwrap(),
            room_place,
        ),
        "make_room",
    ))
    .unwrap();
    let add_a = call_raw(
        &mut gate,
        &mut seq,
        owner,
        ADD_TO_ROOM,
        postcard::to_allocvec(&RoomAdd {
            room: room_id,
            who: a_person.0,
            history: History::Full,
            role: None,
        })
        .unwrap(),
        room_place,
    );
    let _ = confirm_if_held(&mut gate, &mut seq, add_a, "add a to room");

    // Write trunk `anchor` BEFORE `b` joins `room`.
    let conv_id = ConversationId::of(&[b"conv-fix2"]);
    let trunk_sess = SessionId::of(&[b"trunk-sess-fix2"]);
    let anchor_id = TurnId::of(&[b"anchor-fix2"]);
    let _ = done_bytes(
        call_raw(
            &mut gate,
            &mut seq,
            a_key,
            VERB_TRUNK,
            postcard::to_allocvec(&TrunkArgs {
                room: room_id,
                conv: conv_id,
                session: trunk_sess,
                turn: anchor_id,
                first: true,
                text: "secret trunk anchor before b joined".into(),
            })
            .unwrap(),
            room_place,
        ),
        "post trunk anchor",
    );

    // Now add `b` to `room` with `History::FromNow` (so `b` CANNOT see `anchor`).
    let add_b = call_raw(
        &mut gate,
        &mut seq,
        owner,
        ADD_TO_ROOM,
        postcard::to_allocvec(&RoomAdd {
            room: room_id,
            who: b_person.0,
            history: History::FromNow,
            role: None,
        })
        .unwrap(),
        room_place,
    );
    let _ = confirm_if_held(&mut gate, &mut seq, add_b, "add b to room");

    // Write `anchor2` AFTER `b` joined (so `b` CAN see `anchor2`).
    let anchor2_id = TurnId::of(&[b"anchor2-fix2"]);
    let _ = done_bytes(
        call_raw(
            &mut gate,
            &mut seq,
            a_key,
            VERB_TRUNK,
            postcard::to_allocvec(&TrunkArgs {
                room: room_id,
                conv: conv_id,
                session: trunk_sess,
                turn: anchor2_id,
                first: false,
                text: "visible trunk anchor after b joined".into(),
            })
            .unwrap(),
            room_place,
        ),
        "post trunk anchor2",
    );

    // Start private thread at `thread_place`; add both `a` and `b` with `History::Full`.
    let thread_id: Id = postcard::from_bytes(&done_bytes(
        call_raw(
            &mut gate,
            &mut seq,
            owner,
            START_THREAD,
            postcard::to_allocvec(&room_id).unwrap(),
            thread_place,
        ),
        "start_thread",
    ))
    .unwrap();
    for who in [a_person.0, b_person.0] {
        let ans = call_raw(
            &mut gate,
            &mut seq,
            owner,
            ADD_TO_THREAD,
            postcard::to_allocvec(&ThreadAdd {
                thread: thread_id,
                who,
                history: History::Full,
            })
            .unwrap(),
            thread_place,
        );
        let _ = confirm_if_held(&mut gate, &mut seq, ans, "add to thread");
    }

    let b_reads = |gate: &mut Gate, seq: &mut u64, turn_id: TurnId, read_at: Place| -> Option<SeenRow> {
        let out = done_bytes(
            call_raw(
                gate,
                seq,
                b_key,
                READ_ROW,
                postcard::to_allocvec(&turn_key(conv_id, turn_id)).unwrap(),
                read_at,
            ),
            "b reads row",
        );
        postcard::from_bytes(&out).unwrap()
    };

    // (a) Sub-place strictly inside `thread_place` with `ShownTo::Input`:
    // `destination_roster_with_people` includes enclosing private-thread rosters
    // (`place.is_inside(thread.place())`), so `NarrowedView` enforces `b`'s audience earlier at
    // read time and hides `anchor` immediately.
    let sub_turn = TurnId::of(&[b"bypass-sub"]);
    let sub_ans = call_raw(
        &mut gate,
        &mut seq,
        a_key,
        VERB_THREAD,
        postcard::to_allocvec(&ThreadArgs {
            conv: conv_id,
            anchor: anchor_id,
            session: SessionId::of(&[b"sess-sub"]),
            turn: sub_turn,
            write_place: sub_place,
            text: "sub-place bypass".into(),
        })
        .unwrap(),
        sub_place,
    );
    match sub_ans {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(
                refusal.word, ANCHOR_UNSEEN,
                "sub-place ShownTo::Input must hide anchor via enclosing thread roster: {refusal:?}"
            );
        }
        other => panic!("sub-place ShownTo::Input must be refused, got {other:?}"),
    }
    assert!(b_reads(&mut gate, &mut seq, sub_turn, sub_place).is_none());

    // (a2) Bypass attempt: `ShownTo::Caller` verb judged at `sub_place` strictly inside
    // `thread_place`, skipping read-time destination narrowing and putting a kept row at
    // `sub_place` while reading `anchor`. Must still be REFUSED at commit by `check_kept_rows_over`!
    let sub_caller_turn = TurnId::of(&[b"bypass-sub-caller"]);
    let sub_caller_ans = call_raw(
        &mut gate,
        &mut seq,
        a_key,
        VERB_THREAD_CALLER,
        postcard::to_allocvec(&ThreadArgs {
            conv: conv_id,
            anchor: anchor_id,
            session: SessionId::of(&[b"sess-sub-caller"]),
            turn: sub_caller_turn,
            write_place: sub_place,
            text: "sub-place caller-only bypass".into(),
        })
        .unwrap(),
        sub_place,
    );
    match sub_caller_ans {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(
                refusal.word, KEPT_ROW_OUTSIDE_ITS_READING,
                "sub-place ShownTo::Caller bypass must fail at check_kept_rows_over: {refusal:?}"
            );
        }
        other => panic!("sub-place ShownTo::Caller bypass must be refused, got {other:?}"),
    }
    assert!(b_reads(&mut gate, &mut seq, sub_caller_turn, sub_place).is_none());

    // (b) Bypass attempt: judged at `parent_place` strictly enclosing `thread_place`, putting kept
    // row at `thread_place` while reading `anchor`. Must be REFUSED at commit!
    let parent_turn = TurnId::of(&[b"bypass-parent"]);
    let parent_ans = call_raw(
        &mut gate,
        &mut seq,
        a_key,
        VERB_THREAD,
        postcard::to_allocvec(&ThreadArgs {
            conv: conv_id,
            anchor: anchor_id,
            session: SessionId::of(&[b"sess-parent"]),
            turn: parent_turn,
            write_place: thread_place,
            text: "parent-place bypass".into(),
        })
        .unwrap(),
        parent_place,
    );
    match parent_ans {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(
                refusal.word, KEPT_ROW_OUTSIDE_ITS_READING,
                "parent-place bypass must fail at check_kept_rows_over: {refusal:?}"
            );
        }
        other => panic!("parent-place bypass must be refused, got {other:?}"),
    }
    assert!(b_reads(&mut gate, &mut seq, parent_turn, thread_place).is_none());

    // (c) Bypass attempt: `ShownTo::Caller` verb judged at exact `thread_place` putting kept row
    // at `thread_place` while reading `anchor` without destination narrowing. Must be REFUSED!
    let caller_turn = TurnId::of(&[b"bypass-caller-only"]);
    let caller_ans = call_raw(
        &mut gate,
        &mut seq,
        a_key,
        VERB_THREAD_CALLER,
        postcard::to_allocvec(&ThreadArgs {
            conv: conv_id,
            anchor: anchor_id,
            session: SessionId::of(&[b"sess-caller"]),
            turn: caller_turn,
            write_place: thread_place,
            text: "caller-only bypass".into(),
        })
        .unwrap(),
        thread_place,
    );
    match caller_ans {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(
                refusal.word, KEPT_ROW_OUTSIDE_ITS_READING,
                "ShownTo::Caller bypass must fail at check_kept_rows_over: {refusal:?}"
            );
        }
        other => panic!("ShownTo::Caller bypass must be refused, got {other:?}"),
    }
    assert!(b_reads(&mut gate, &mut seq, caller_turn, thread_place).is_none());

    // (d) Exact `thread_place` with `ShownTo::Input` when `b` CANNOT see `anchor`: NarrowedView
    // hides `anchor` from the act (audience narrowing holds!).
    let blocked_turn = TurnId::of(&[b"blocked-anchor"]);
    let blocked_ans = call_raw(
        &mut gate,
        &mut seq,
        a_key,
        VERB_THREAD,
        postcard::to_allocvec(&ThreadArgs {
            conv: conv_id,
            anchor: anchor_id,
            session: SessionId::of(&[b"sess-blocked"]),
            turn: blocked_turn,
            write_place: thread_place,
            text: "cannot read anchor for b".into(),
        })
        .unwrap(),
        thread_place,
    );
    match blocked_ans {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(
                refusal.word, ANCHOR_UNSEEN,
                "exact thread_place narrows anchor out when b cannot see it: {refusal:?}"
            );
        }
        other => panic!("unseen anchor at exact thread_place must be refused, got {other:?}"),
    }
    assert!(b_reads(&mut gate, &mut seq, blocked_turn, thread_place).is_none());

    // (e) Legitimate post judged at exact `thread_place` off `anchor2` (which `b` CAN see) succeeds!
    let ok_turn = TurnId::of(&[b"legit-anchor2"]);
    let ok_ans = call_raw(
        &mut gate,
        &mut seq,
        a_key,
        VERB_THREAD,
        postcard::to_allocvec(&ThreadArgs {
            conv: conv_id,
            anchor: anchor2_id,
            session: SessionId::of(&[b"sess-ok"]),
            turn: ok_turn,
            write_place: thread_place,
            text: "legitimate post off anchor2".into(),
        })
        .unwrap(),
        thread_place,
    );
    let _ = done_bytes(ok_ans, "legitimate post off anchor2");
    assert!(
        b_reads(&mut gate, &mut seq, ok_turn, thread_place).is_some(),
        "b reads the legitimately committed private-thread turn"
    );
}

// A kept row must not carry words read at a stricter band at a wider band.
#[test]
fn a_kept_row_below_the_strictest_band_its_act_read_is_refused() {
    let (store, _w) = Store::open_in_memory();
    let (batch, _) = born("a person's own", None, place("home"));
    let shown = |band| core_scope::audience::Shown { row: id("a source"), place: place("home"), written: Moment(1), level: band };
    let check = |shown: &[core_scope::audience::Shown], sources: &Sources| check_kept_rows_over(&store.snapshot(), &KeptAct { place: place("home"), destination: None, people: None }, &batch, shown, sources, &[]).map_err(|r| r.word);
    assert_eq!(check(&[shown(level::PRIVATE)], &Sources::Proved(Vec::new())), Ok(()), "stamped at the band it read, a kept put lands");
    assert_eq!(check(&[shown(level::RESTRICTED)], &Sources::Proved(Vec::new())), Err(KEPT_ROW_BELOW_ITS_READING), "stamped below a row it was shown, a kept put is refused");
    let inner = Sources::Proved(vec![core_scope::reader::Source { shown: shown(level::SEALED), to: None }]);
    assert_eq!(check(&[], &inner), Err(KEPT_ROW_BELOW_ITS_READING), "stamped below a source an inner act handed back, a kept put is refused");
}
