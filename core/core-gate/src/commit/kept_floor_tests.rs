use super::*;
use core_base::fingerprint::Purpose;
use core_rows::conversation::{
    ConversationBody, ConversationId, MessageBody, MessageId, SessionBody, SessionId,
    TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN, TurnBody, TurnId, Within,
    conversation_key, message_key, session_key, turn_key,
};
use core_rows::scope::{Axis, Moment, level};
use core_rows::store::{Change, Expected, Stamp};
use core_scope::reader::Sources;
use core_store::{Store, WriteHandle};

const P: Purpose = Purpose::new("test.gate.kept_floor");

fn id(s: &str) -> Id {
    Id::of(P, &[s.as_bytes()])
}
fn place(axis: &str) -> Place {
    Place {
        relationship: Axis::One(id(axis)),
        ..Place::whole_world(id("world"))
    }
}
fn apply(w: &mut WriteHandle, at: u64, batch: Batch) {
    let stamp = Stamp {
        who: id("ana"),
        when: Moment(at),
        basis: id("act"),
        machine: id("machine 2"),
    };
    w.apply(Change::from_batch(batch, &stamp))
        .expect("the batch applies");
}

#[derive(Clone, Copy)]
struct Session {
    conv: ConversationId,
    session: SessionId,
    author: Id,
    place: Place,
    at: Moment,
    level: u8,
}

impl Session {
    fn conversation(self, within: Option<Within>) -> Draft {
        let body = ConversationBody {
            person: self.author,
            at: self.at,
            level: self.level,
            within,
            kept: vec![],
        };
        Draft::in_form(
            conversation_key(self.conv),
            TABLE_CONVERSATION,
            self.place,
            &body,
        )
        .unwrap()
    }

    fn session(self) -> Draft {
        let body = SessionBody {
            conversation: self.conv,
            at: self.at,
            anchor: None,
            seated: None,
            level: self.level,
            kept: vec![],
        };
        Draft::in_form(
            session_key(self.conv, self.session),
            TABLE_SESSION,
            self.place,
            &body,
        )
        .unwrap()
    }

    fn turn(
        self,
        turn: TurnId,
        text: &str,
        follows: Option<TurnId>,
        thread: Option<TurnId>,
    ) -> Draft {
        let body = TurnBody {
            conversation: self.conv,
            session: self.session,
            author: self.author,
            at: self.at,
            follows,
            thread,
            text: text.into(),
            level: self.level,
            kept: vec![],
        };
        Draft::in_form(turn_key(self.conv, turn), TABLE_TURN, self.place, &body).unwrap()
    }

    fn message(self, turn: TurnId, text: &str) -> Draft {
        let key = message_key(self.conv, turn, MessageId::of(&[b"m"]));
        let body = MessageBody {
            conversation: self.conv,
            turn,
            order: 0,
            text: text.into(),
            level: self.level,
            kept: vec![],
        };
        Draft::in_form(key, TABLE_MESSAGE, self.place, &body).unwrap()
    }
}

fn insert(drafts: impl IntoIterator<Item = Draft>) -> Batch {
    drafts.into_iter().fold(Batch::new(), |batch, draft| {
        batch.expect(draft.key.clone(), Expected::Absent).put(draft)
    })
}

fn private(name: &str, place: Place) -> Session {
    Session {
        conv: ConversationId::of(&[name.as_bytes()]),
        session: SessionId::of(&[b"s"]),
        author: id("ana"),
        place,
        at: Moment(1),
        level: level::PRIVATE,
    }
}

fn born(name: &str, within: Option<Within>, place: Place) -> (Batch, RowKey) {
    let s = private(name, place);
    let turn = s.turn(TurnId::of(&[name.as_bytes()]), name, None, None);
    let key = turn.key.clone();
    (insert([s.session(), s.conversation(within), turn]), key)
}

#[test]
fn g50_a_kept_put_whose_act_was_served_a_turn_before_its_roster_is_refused() {
    let thread = Within::Thread(id("the thread"));
    let (store, mut w) = Store::open_in_memory();
    let (arrived, turn) = born("arrival", Some(thread), place("thread"));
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
            &Sources::Proved(vec![]),
            served,
        )
        .map_err(|r| r.word)
    };
    let outside = Err(KEPT_ROW_OUTSIDE_ITS_READING);
    let room = born("room copy", None, place("room")).0;
    let home = born("home copy", None, place("home")).0;
    let next = born("next", Some(thread), place("thread")).0;
    assert_eq!(check(&room, &[&turn]), outside);
    assert_eq!(check(&home, &[&turn]), outside);
    assert_eq!(check(&room, &[]), Ok(()));
    assert_eq!(check(&next, &[]), outside);

    let roster = Draft::new(
        core_memory::kept_readers::roster_key(thread),
        core_scope::KIND_THREAD_AUDIENCE,
        place("thread"),
        b"roster".to_vec(),
    );
    apply(&mut w, 6, Batch::new().put(roster));
    assert_eq!(check(&next, &[&turn]), Ok(()));
    let unnamed = born("no roster", None, place("thread")).0;
    assert_eq!(check(&unnamed, &[]), outside);

    let orphan = private("orphan", place("home"));
    let turn = TurnId::of(&[b"orphan"]);
    apply(
        &mut w,
        7,
        Batch::new().put(orphan.turn(turn, "orphan", None, None)),
    );
    assert_eq!(check(&insert([orphan.message(turn, "more")]), &[]), outside);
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

    let (store, mut w) = Store::open_in_memory();
    let mut room = |at, ms| {
        let roster = RoomRoster::make_at(at, RoomRoles::shipped(), &ana, Moment(ms))
            .unwrap()
            .roster;
        let row = Draft::new(
            RowKey::by_id(TABLE_ROOM, roster.room()),
            KIND_ROOM_ROSTER,
            at,
            roster.to_bytes(),
        );
        apply(&mut w, 4, Batch::new().put(row));
        roster
    };
    let room1 = room(room_place, 1);
    let room2 = room(other_room_place, 2);
    let thread =
        PrivateThread::start_in(&room1, thread_place, &ana, VaultStanding::Other, Moment(3))
            .unwrap()
            .roster;
    let row = Draft::new(
        RowKey::by_id(TABLE_THREAD, thread.thread()),
        KIND_THREAD_AUDIENCE,
        thread_place,
        thread.to_bytes(),
    );
    apply(&mut w, 4, Batch::new().put(row));

    let trunk = Session {
        conv: ConversationId::of(&[b"c1"]),
        session: SessionId::of(&[b"s1"]),
        author: ana.who,
        place: room_place,
        at: Moment(5),
        level: level::PUBLIC,
    };
    let sensitive = Session {
        level: level::SENSITIVE,
        ..trunk
    };
    let anchor = TurnId::of(&[b"anchor"]);
    let anchor_key = turn_key(trunk.conv, anchor);
    let sibling = Session {
        at: Moment(6),
        ..trunk
    }
    .turn(TurnId::of(&[b"sibling"]), "", Some(anchor), None);
    let message = sensitive.message(anchor, "trunk");
    let extra = [
        sibling.key.clone(),
        message.key.clone(),
        conversation_key(trunk.conv),
    ];
    apply(
        &mut w,
        6,
        insert([
            trunk.conversation(Some(Within::Room(room1.room()))),
            trunk.session(),
            sensitive.turn(anchor, "", None, None),
            sibling,
            message,
        ]),
    );
    let foreign = Session {
        conv: ConversationId::of(&[b"c2"]),
        session: SessionId::of(&[b"s2"]),
        at: Moment(7),
        place: other_room_place,
        ..trunk
    };
    let foreign_anchor = TurnId::of(&[b"foreign"]);
    let foreign_key = turn_key(foreign.conv, foreign_anchor);
    apply(
        &mut w,
        7,
        insert([
            foreign.conversation(Some(Within::Room(room2.room()))),
            foreign.session(),
            foreign.turn(foreign_anchor, "", None, None),
        ]),
    );

    let post = Session {
        place: thread_place,
        session: SessionId::of(&[b"ts"]),
        at: Moment(10),
        ..sensitive
    };
    let reply = TurnId::of(&[b"reply"]);
    let thread_post = |s: Session| {
        insert([
            s.session(),
            s.turn(reply, "", Some(anchor), Some(anchor)),
            s.message(reply, "private"),
        ])
    };
    let shown = |s: Session, key: &RowKey| Shown {
        row: crate::view::shown_id(key),
        place: s.place,
        written: s.at,
        level: s.level,
    };
    let anchor_shown = shown(sensitive, &anchor_key);
    let audience = thread.roster();
    let readers = [core_gate_read::view::Reader::Everything {
        reader: ana.who,
        at: post.at,
    }];
    let judged = |place, bound: bool| KeptAct {
        place,
        destination: bound.then_some((&audience, readers.as_slice())),
        people: None,
    };
    let act = judged(thread_place, true);
    let check = |act: &KeptAct,
                 batch: &Batch,
                 shown: &[Shown],
                 sources: Vec<Source>,
                 served: &[&RowKey]| {
        check_kept_rows_over(
            &store.snapshot(),
            act,
            batch,
            shown,
            &Sources::Proved(sources),
            served,
        )
        .map_err(|r| r.word)
    };
    let outside = Err(KEPT_ROW_OUTSIDE_ITS_READING);
    let batch = thread_post(post);
    let only_anchor =
        |act: &KeptAct, batch: &Batch| check(act, batch, &[anchor_shown], vec![], &[&anchor_key]);
    assert_eq!(only_anchor(&act, &batch), Ok(()));
    assert_eq!(only_anchor(&judged(thread_place, false), &batch), outside);
    assert_eq!(
        only_anchor(&judged(Place::whole_world(id("world")), true), &batch),
        outside
    );
    let sub = Session {
        place: Place {
            project: Axis::One(id("sub-thread-1")),
            ..thread_place
        },
        ..post
    };
    let sub_post = insert([
        sub.session(),
        sub.turn(reply, "", Some(anchor), Some(anchor)),
    ]);
    assert_eq!(only_anchor(&judged(sub.place, true), &sub_post), outside);
    let low = thread_post(Session {
        level: level::PUBLIC,
        ..post
    });
    assert_eq!(only_anchor(&act, &low), Err(KEPT_ROW_BELOW_ITS_READING));
    for key in extra {
        assert_eq!(
            check(
                &act,
                &batch,
                &[anchor_shown, shown(trunk, &key)],
                vec![],
                &[&anchor_key, &key]
            ),
            outside,
            "{key:?}"
        );
    }
    let inner = Source {
        shown: anchor_shown,
        to: None,
    };
    assert_eq!(
        check(&act, &batch, &[], vec![inner], &[&anchor_key]),
        outside
    );
    let other = Session {
        session: SessionId::of(&[b"fts"]),
        at: Moment(11),
        place: thread_place,
        ..foreign
    };
    let foreign_post = insert([
        other.session(),
        other.turn(reply, "", Some(foreign_anchor), Some(foreign_anchor)),
    ]);
    assert_eq!(
        check(
            &act,
            &foreign_post,
            &[shown(foreign, &foreign_key)],
            vec![],
            &[&foreign_key]
        ),
        outside
    );

    apply(&mut w, 10, batch);
    let to_room = Session {
        at: Moment(12),
        level: level::RESTRICTED,
        ..trunk
    };
    let leak = insert([to_room.turn(TurnId::of(&[b"leak"]), "", Some(anchor), None)]);
    let thread_key = turn_key(post.conv, reply);
    assert_eq!(
        check(
            &judged(room_place, false),
            &leak,
            &[shown(post, &thread_key)],
            vec![],
            &[&thread_key]
        ),
        outside
    );
}

#[test]
fn private_thread_anchor_read_enforces_exact_judged_place_and_bound_destination_audience() {
    use crate::core_body::part_a::memory::{READ_ROW, SeenRow};
    use crate::core_body::part_a::scope::{
        ADD_TO_ROOM, ADD_TO_THREAD, History, MAKE_ROOM, Nothing as ScopeNothing, RoomAdd,
        START_THREAD, ThreadAdd,
    };

    use crate::call::tests::rooted::{Vault, open_args};
    use crate::commit::tests::members::{applied, done, refused};
    use crate::open::vault_place;
    use crate::walk::verbs::{Call, verbs};
    use core_decls::grant::{GrantKind, Holder, Reach};
    use core_grant::fold::Give;
    use core_pack_api::{
        ActInput, Answer, BodyForm, Declaration, EffectDecl, PlaceFrom, ShownTo, Undo, VerbDecl,
        Version,
    };
    use core_rows::conversation::PORT_CONVERSATION_KEEPER;
    use serde::{Deserialize, Serialize};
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

    let body = verbs(
        d.pin(),
        |Call {
             context: cx,
             input,
             view,
             verb,
             ..
         }| {
            let frame: ActInput = postcard::from_bytes(input).unwrap();
            let session = |conv, session, place| Session {
                conv,
                session,
                place,
                author: cx.actor.id,
                at: cx.at,
                level: level::PUBLIC,
            };
            let batch = if *verb == VERB_TRUNK {
                let post: TrunkArgs = postcard::from_bytes(&frame.args).unwrap();
                let s = session(post.conv, post.session, cx.place);
                let turn = s.turn(post.turn, &post.text, None, None);
                if post.first {
                    insert([
                        s.conversation(Some(Within::Room(post.room))),
                        s.session(),
                        turn,
                    ])
                } else {
                    insert([turn])
                }
            } else {
                let post: ThreadArgs = postcard::from_bytes(&frame.args).unwrap();
                if view.get(&turn_key(post.conv, post.anchor)).is_none() {
                    return Err(Refusal::new(
                        ANCHOR_UNSEEN,
                        "anchor turn is not visible to this act",
                    ));
                }
                let s = session(post.conv, post.session, post.write_place);
                insert([
                    s.session(),
                    s.turn(post.turn, &post.text, Some(post.anchor), Some(post.anchor)),
                ])
            };
            Ok(Answer {
                batch,
                ..Default::default()
            })
        },
    );
    let input = ActInput {
        args: d.encode(),
        ..Default::default()
    };
    let mut b = Vault::open(open_args(vec![d], vec![Arc::new(body)]));
    let install = b.call_at(core_pack::verbs::INSTALL, input, vault_place());
    b.approve(install);
    b.tick();
    let parent = Place::whole_world(id("world"));
    let room = place("room");
    let thread = place("thread");
    let child = Place {
        facet: Axis::One(id("child")),
        ..thread
    };
    let (alice, a_key) = b.invite_device("Alice");
    let (bob, b_key) = b.invite_device("Bob");
    for person in [alice, bob] {
        b.issue_grant(Give::new(
            Holder::person(person),
            None,
            [
                VERB_TRUNK,
                VERB_THREAD,
                VERB_THREAD_CALLER,
                core_decls::grant::powers::READ,
            ]
            .into(),
            Reach::At(parent),
            GrantKind::Ordinary,
        ));
    }

    let owner = b.owner_key();
    let room_id: Id = done(b.by(owner, MAKE_ROOM, &ScopeNothing, room));
    let conv = ConversationId::of(&[b"conversation"]);
    let before = TurnId::of(&[b"before"]);
    let after = TurnId::of(&[b"after"]);
    for (member, history, turn, first, text) in [
        (alice, History::Full, before, true, "before Bob joined"),
        (bob, History::FromNow, after, false, "after Bob joined"),
    ] {
        let add = b.by(
            owner,
            ADD_TO_ROOM,
            &RoomAdd {
                room: room_id,
                who: member.0,
                history,
                role: None,
            },
            room,
        );
        b.approve(add);
        let post = TrunkArgs {
            room: room_id,
            conv,
            session: SessionId::of(&[b"trunk"]),
            turn,
            first,
            text: text.into(),
        };
        applied(b.by(a_key, VERB_TRUNK, &post, room));
    }
    let thread_id: Id = done(b.by(owner, START_THREAD, &room_id, thread));
    for who in [alice.0, bob.0] {
        let add = b.by(
            owner,
            ADD_TO_THREAD,
            &ThreadAdd {
                thread: thread_id,
                who,
                history: History::Full,
            },
            thread,
        );
        b.approve(add);
    }
    let outside = KEPT_ROW_OUTSIDE_ITS_READING;
    for (label, verb, judged, write_place, anchor, word) in [
        (
            "child",
            VERB_THREAD,
            child,
            child,
            before,
            Some(ANCHOR_UNSEEN),
        ),
        (
            "child caller",
            VERB_THREAD_CALLER,
            child,
            child,
            before,
            Some(outside.clone()),
        ),
        (
            "parent",
            VERB_THREAD,
            parent,
            thread,
            before,
            Some(outside.clone()),
        ),
        (
            "caller",
            VERB_THREAD_CALLER,
            thread,
            thread,
            before,
            Some(outside),
        ),
        (
            "before",
            VERB_THREAD,
            thread,
            thread,
            before,
            Some(ANCHOR_UNSEEN),
        ),
        ("after", VERB_THREAD, thread, thread, after, None),
    ] {
        let turn = TurnId::of(&[b"reply", label.as_bytes()]);
        let post = ThreadArgs {
            conv,
            anchor,
            session: SessionId::of(&[b"thread", label.as_bytes()]),
            turn,
            write_place,
            text: label.into(),
        };
        let ans = b.by(a_key, verb, &post, judged);
        let lands = word.is_none();
        if let Some(word) = word {
            refused(ans, word);
        } else {
            applied(ans);
        }
        let seen: Option<SeenRow> = done(b.by(b_key, READ_ROW, &turn_key(conv, turn), write_place));
        assert_eq!(seen.is_some(), lands, "{label}");
    }
}

#[test]
fn a_kept_row_below_the_strictest_band_its_act_read_is_refused() {
    use core_scope::audience::Shown;
    let (store, _w) = Store::open_in_memory();
    let home = place("home");
    let (batch, _) = born("own", None, home);
    let act = KeptAct {
        place: home,
        destination: None,
        people: None,
    };
    let shown = |level| Shown {
        row: id("source"),
        place: home,
        written: Moment(1),
        level,
    };
    let check = |visible: &[Shown], inner| {
        check_kept_rows_over(
            &store.snapshot(),
            &act,
            &batch,
            visible,
            &Sources::Proved(inner),
            &[],
        )
        .map_err(|r| r.word)
    };
    assert_eq!(check(&[shown(level::PRIVATE)], vec![]), Ok(()));
    let below = Err(KEPT_ROW_BELOW_ITS_READING);
    assert_eq!(check(&[shown(level::RESTRICTED)], vec![]), below);
    let inner = core_scope::reader::Source {
        shown: shown(level::SEALED),
        to: None,
    };
    assert_eq!(check(&[], vec![inner]), below);
}
