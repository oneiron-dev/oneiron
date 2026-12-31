//! Trunk pages and reverse thread history through the Gate, on the same rows with
//! and without their index. A root read must not open reply messages even by id.
use crate::laboratory::*;
use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN};
use pack_talk::forms::*;
use pack_talk::kept_forms::{conversation_row_key, turn_row_key};
use pack_talk::{kinds, verbs, words};
use serde_json::json;
use std::cell::Cell;

fn roots(room: Id, order: RoomOrder, rows: u32) -> ReadRoomInput {
    ReadRoomInput {
        room,
        after: None,
        rows: Some(rows),
        order: Some(order),
        limit: None,
        exchange: false,
        speech_only: false,
        roots_only: true,
    }
}

fn reply(room: Id, root: Id) -> TurnPlacing {
    TurnPlacing {
        thread: Some(root),
        ..placing(room, None)
    }
}

fn ids(turns: &[TurnSeen]) -> Vec<Id> {
    turns.iter().map(|t| t.turn).collect()
}

fn moment(lab: &mut Lab, turn: Id) -> Moment {
    lab.read_turn(None, turn).turn.unwrap().row.at
}

struct History<'a> {
    view: &'a dyn View,
    hide: Option<RowKey>,
    scanned_turns: Cell<bool>,
    unopened: Option<Vec<u8>>,
}

impl View for History<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        if self.hide.as_ref() == Some(key) {
            return None;
        }
        if key.table == TABLE_MESSAGE
            && let Some(reply) = &self.unopened
        {
            assert!(!key.key.starts_with(reply), "opened a reply by id");
        }
        self.view.get(key)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        if *table == TABLE_TURN {
            self.scanned_turns.set(true);
        }
        if *table == TABLE_MESSAGE
            && let Some(reply) = &self.unopened
        {
            assert!(!reply.starts_with(prefix), "scanned an unopened reply");
        }
        self.view.scan(table, prefix)
    }

    fn seq(&self) -> u64 {
        self.view.seq()
    }
}

fn history(lab: &Lab, verb: Name, indexed: bool, unopened: Option<Id>) {
    let room = lab.room.id;
    let marker = [conversation_row_key(room).key.as_slice(), b"/index"].concat();
    lab.steps.next(verb, move |call| {
        let watched = History {
            view: call.view,
            hide: (!indexed).then(|| RowKey::new(kinds::ROOM_INDEX, marker)),
            scanned_turns: Cell::new(false),
            unopened: unopened.map(|id| turn_row_key(room, id).key),
        };
        let answer = call.answer_over(&watched)?;
        assert_eq!(watched.scanned_turns.get(), !indexed);
        Ok(answer)
    });
}

#[test]
fn roots_only_does_not_starve_main_feed_when_threads_have_many_replies() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let speakers: Vec<_> = (0..9)
        .map(|i| lab.person(&format!("speaker {i}")))
        .collect();
    let mut expected: Vec<_> = (0..10)
        .map(|_| lab.post(None, lab.to(&[]), "root").turn)
        .collect();
    expected.reverse();
    let mut summaries = Vec::new();
    for &root in &expected[..2] {
        let mut last = root;
        for i in 0..30 {
            let who = Some(speakers[i % speakers.len()].key);
            last = lab.post(who, reply(room, root), "reply").turn;
        }
        summaries.push(RootThreadSummary {
            root_turn: root,
            reply_count: 30,
            latest_reply_at: moment(&mut lab, last),
            participants: speakers[..8].iter().map(|s| s.person.0).collect(),
        });
    }
    let mut ask = roots(room, RoomOrder::NewestFirst, 5);
    let first: RoomPageWithFiles = lab.done(None, verbs::READ_ROOM, &ask);
    assert_eq!(ids(&first.page.page.turns), expected[..5]);
    assert!(first.page.page.turns.iter().all(|t| t.row.thread.is_none()));
    assert_eq!(first.thread_summaries, summaries);
    let cursor = first.page.page.next_after.unwrap();
    assert_eq!(cursor.turn, expected[4]);
    assert_eq!(first.page.page.read_on, Some(cursor));
    ask.after = Some(RoomFrom::Read(cursor));
    let second: RoomPageWithFiles = lab.done(None, verbs::READ_ROOM, &ask);
    assert_eq!(ids(&second.page.page.turns), expected[5..]);
    assert_eq!(second.page.page.next_after, None);
    assert_eq!(second.page.page.read_on.unwrap().turn, expected[9]);
    assert!(second.thread_summaries.is_empty());
    assert_eq!(raw(&second), raw(&second.page));
    assert!(json!(second).get("thread_summaries").is_none());
}

#[test]
fn roots_only_false_and_omitted_preserve_legacy_interleaved_behavior_and_bytes() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let first = lab.post(None, lab.to(&[]), "first");
    let middle = lab.post(None, reply(room, first.turn), "reply");
    let last = lab.post(None, lab.to(&[]), "last");
    let old = ReadRoomArgs {
        room,
        after: None,
        rows: None,
        order: None,
        limit: None,
    };
    let omitted: ReadRoomInput = of_json(json!(old));
    let mut explicit = json!(old);
    explicit["roots_only"] = json!(false);
    let explicit: ReadRoomInput = of_json(explicit);
    assert_eq!(explicit, omitted);
    let before = done(lab.call(None, verbs::READ_ROOM, &old), &verbs::READ_ROOM).0;
    for args in [omitted, explicit] {
        assert_eq!(raw(&args), raw(&old));
        let bytes = done(lab.call(None, verbs::READ_ROOM, &args), &verbs::READ_ROOM).0;
        assert_eq!(bytes, before);
        let answer: RoomPageWithFiles = decode(&bytes);
        assert_eq!(
            ids(&answer.page.page.turns),
            [first.turn, middle.turn, last.turn]
        );
        assert_eq!(bytes, raw(&answer.page));
        assert!(answer.thread_summaries.is_empty());
        assert!(json!(answer).get("thread_summaries").is_none());
    }
}

#[test]
fn roots_only_oldest_first_and_headers_limit_and_speech_only_compose_cleanly() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let mut post = turn(lab.to(&[]), "[oneiron.exchange/1]\nexternal text 5:What?");
    for part in [
        "\nlead tool_call 1:x4:read6:secret",
        "\nlead tool_result 1:x5:trace",
        "\nlead text 4:Done\nend 0:",
    ] {
        post.parts.push(PartArgs {
            text: part.into(),
            quote: None,
        });
    }
    let root = lab.post_with(None, verbs::TURN_POST, &post);
    let child = lab.post(None, reply(room, root.turn), "not in the page");
    let next = lab.post(None, lab.to(&[]), "next root");
    let mut ask = roots(room, RoomOrder::OldestFirst, 1);
    ask.speech_only = true;
    ask.exchange = true;
    let full: RoomPageWithFiles = lab.done(None, verbs::READ_ROOM, &ask);
    assert_eq!(full.page.exchanges[0].turn, root.turn);
    assert_eq!(full.page.page.turns[0].messages.len(), 2);
    assert!(!json!(full).to_string().contains("secret"));
    ask.limit = Some(BodyLimit(0));
    let headers: RoomPageWithFiles = lab.done(None, verbs::READ_ROOM, &ask);
    let page = &headers.page.page;
    assert!(headers.page.exchanges.is_empty() && page.turns.is_empty());
    assert_eq!(
        page.turn_headers,
        [TurnHeader::of(&full.page.page.turns[0], BodyLimit(0))]
    );
    assert_eq!(headers.thread_summaries, full.thread_summaries);
    assert_eq!(headers.thread_summaries[0].reply_count, 1);
    assert_eq!(
        headers.thread_summaries[0].latest_reply_at,
        moment(&mut lab, child.turn)
    );
    assert_eq!(of_json::<RoomPageWithFiles>(json!(headers)), headers);
    let cursor = page.next_after.unwrap();
    assert_eq!(cursor.turn, root.turn);
    assert_eq!(page.read_on, Some(cursor));
    ask.after = Some(RoomFrom::Turn(cursor.turn));
    let last: RoomPageWithFiles = lab.done(None, verbs::READ_ROOM, &ask);
    assert_eq!(last.page.page.turn_headers[0].turn, next.turn);
    assert_eq!(last.page.page.next_after, None);
    assert_eq!(last.page.page.read_on.unwrap().turn, next.turn);
}

fn private_reply(lab: &mut Lab, member: LetIn, root: Id) -> Posted {
    let at = inside(world("home"), "private");
    lab.private_thread(at, member);
    let post = turn(reply(lab.room.id, root), "private");
    let answer = lab.call_at(at, Some(member.key), verbs::TURN_POST, &post);
    decode(&done(answer, &verbs::TURN_POST).0)
}

#[test]
fn roots_only_thread_summaries_respect_private_thread_and_erased_reply_visibility() {
    let mut lab = Lab::open();
    let trunk = lab.make_room(inside(lab.room.place, "trunk"));
    lab.enter(trunk);
    let member = lab.vault.let_in("member", Some(world("home")));
    lab.join(member);
    let reader = lab.person("reader");
    let who = Some(reader.key);
    let room = trunk.id;
    let root = lab.post(None, lab.to(&[]), "public").turn;
    let visible = lab.post(who, reply(room, root), "shown");
    let expected = RootThreadSummary {
        root_turn: root,
        reply_count: 1,
        latest_reply_at: moment(&mut lab, visible.turn),
        participants: vec![reader.person.0],
    };
    let erased = lab.post(None, reply(room, root), "gone");
    let private = private_reply(&mut lab, member, root);
    lab.vault
        .erase(&turn_row_key(room, erased.turn), trunk.place);
    let ask = roots(room, RoomOrder::NewestFirst, 10);
    for indexed in [true, false] {
        history(&lab, verbs::READ_ROOM, indexed, Some(visible.turn));
        let page: RoomPageWithFiles = lab.done(who, verbs::READ_ROOM, &ask);
        assert_eq!(ids(&page.page.page.turns), [root]);
        assert_eq!(
            page.thread_summaries.as_slice(),
            std::slice::from_ref(&expected)
        );
        assert!(!json!(page).to_string().contains(&private.turn.to_string()));
    }
    lab.vault
        .erase(&turn_row_key(room, visible.turn), trunk.place);
    let empty: RoomPageWithFiles = lab.done(who, verbs::READ_ROOM, &ask);
    assert!(empty.thread_summaries.is_empty());
    assert_eq!(raw(&empty), raw(&empty.page));
}

#[test]
fn roots_only_indexed_and_fallback_paths_agree() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let root = lab.post(None, lab.to(&[]), "root");
    let hidden = lab.post(None, reply(room, root.turn), "unopened");
    let other = lab.post(None, lab.answering(&hidden, &[]), "on the trunk");
    lab.post(None, reply(room, other.turn), "other thread");
    lab.post(None, reply(room, root.turn), "more");
    for order in [RoomOrder::NewestFirst, RoomOrder::OldestFirst] {
        let mut ask = roots(room, order, 1);
        for _ in 0..2 {
            let [indexed, fallback] = [true, false].map(|indexed| {
                history(&lab, verbs::READ_ROOM, indexed, Some(hidden.turn));
                done(lab.call(None, verbs::READ_ROOM, &ask), &verbs::READ_ROOM).0
            });
            assert_eq!(indexed, fallback);
            let page: RoomPageWithFiles = decode(&indexed);
            let seen = page.page.page.turns[0].turn;
            assert_eq!(page.thread_summaries.len(), 1);
            assert_eq!(page.thread_summaries[0].root_turn, seen);
            assert_eq!(
                page.thread_summaries[0].reply_count,
                if seen == root.turn { 2 } else { 1 }
            );
            ask.after = page.page.page.next_after.map(RoomFrom::Read);
        }
        assert!(ask.after.is_none());
        ask.after = Some(RoomFrom::Turn(hidden.turn));
        for indexed in [true, false] {
            history(&lab, verbs::READ_ROOM, indexed, Some(hidden.turn));
            assert_eq!(
                lab.refused(None, verbs::READ_ROOM, &ask),
                words::PAGE_REFUSED
            );
        }
    }
}

#[test]
fn read_thread_newest_first_paginates_newest_to_oldest_across_indexed_and_fallback() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let thread = lab.post(None, lab.to(&[]), "start").turn;
    let mut expected = vec![thread];
    for _ in 0..25 {
        expected.push(lab.post(None, reply(room, thread), "next").turn);
    }
    expected.reverse();
    let last_at = moment(&mut lab, expected[0]);
    let mut ask = ReadThreadInput {
        room,
        thread,
        after: None,
        rows: Some(8),
        include_answers: false,
        order: Some(RoomOrder::NewestFirst),
    };
    for chunk in expected.chunks(8) {
        let [indexed, fallback] = [true, false].map(|indexed| {
            history(&lab, verbs::READ_THREAD, indexed, None);
            lab.done::<_, ThreadPage>(None, verbs::READ_THREAD, &ask)
        });
        assert_eq!(indexed, fallback);
        assert_eq!(ids(&indexed.turns), chunk);
        assert_eq!(
            (indexed.count, indexed.last_at, indexed.live),
            (26, Some(last_at), true)
        );
        assert_eq!(
            indexed.next_after,
            chunk.last().copied().filter(|id| *id != thread)
        );
        ask.after = indexed.next_after;
    }
    assert_eq!(ask.after, None);
    ask.order = Some(RoomOrder::OldestFirst);
    let forward: ThreadPage = lab.done(None, verbs::READ_THREAD, &ask);
    ask.order = None;
    assert_eq!(
        lab.done::<_, ThreadPage>(None, verbs::READ_THREAD, &ask),
        forward
    );
    assert_eq!(
        ids(&forward.turns),
        expected
            .iter()
            .rev()
            .skip(1)
            .take(8)
            .copied()
            .collect::<Vec<_>>()
    );
}

#[test]
fn read_thread_newest_first_with_include_answers_and_private_visibility() {
    let mut lab = Lab::open();
    let trunk = lab.make_room(inside(lab.room.place, "trunk"));
    lab.enter(trunk);
    let room = trunk.id;
    let member = lab.vault.let_in("member", Some(world("home")));
    lab.join(member);
    let who = Some(lab.person("reader").key);
    let root = lab.post(None, lab.to(&[]), "root");
    let first = lab.post(who, reply(room, root.turn), "thread");
    let at = lab.vault.now();
    let mut tied = [&root, &first].map(|target| {
        lab.vault.machine.at(at);
        lab.post(None, lab.answering(target, &[]), "trunk answer")
            .turn
    });
    tied.sort();
    let newest = lab.post(who, reply(room, root.turn), "newest visible");
    let latest = moment(&mut lab, newest.turn);
    let erased = lab.post(None, lab.answering(&first, &[]), "erased answer");
    lab.vault
        .erase(&turn_row_key(room, erased.turn), trunk.place);
    private_reply(&mut lab, member, root.turn);
    let mut ask = ReadThreadInput {
        room,
        thread: root.turn,
        after: None,
        rows: Some(2),
        include_answers: true,
        order: Some(RoomOrder::NewestFirst),
    };
    for indexed in [true, false] {
        let expected = [newest.turn, tied[1], tied[0], first.turn, root.turn];
        for chunk in expected.chunks(2) {
            history(&lab, verbs::READ_THREAD, indexed, None);
            let page: ThreadPage = lab.done(who, verbs::READ_THREAD, &ask);
            assert_eq!(ids(&page.turns), chunk);
            assert_eq!(
                (page.count, page.last_at, page.live),
                (5, Some(latest), true)
            );
            ask.after = page.next_after;
        }
        assert!(ask.after.is_none());
    }
}

#[test]
fn roots_only_and_thread_order_wire_roundtrip_backward_compat() {
    use pack_talk::turn_files::{FilePartSeen, FileState, TurnFiles};
    let mut lab = Lab::open();
    let room = lab.room.id;
    let thread = lab.post(None, lab.to(&[]), "root").turn;
    let child = lab.post(None, reply(room, thread), "reply");
    let old = ReadRoomArgs {
        room,
        after: None,
        rows: None,
        order: None,
        limit: None,
    };
    let plain: ReadRoomInput = decode(&raw(&old));
    assert_eq!(raw(&plain), raw(&old));
    assert_eq!(json!(plain), json!(old));
    assert_eq!(
        of_json::<ReadRoomInput>(json!({"room":room, "roots_only":null})),
        plain
    );
    let roots = ReadRoomInput {
        roots_only: true,
        ..plain
    };
    let mut bytes = raw(&old);
    bytes.extend([0, 0, 1]);
    assert_eq!(raw(&roots), bytes);
    assert_eq!(decode::<ReadRoomInput>(&bytes), roots);
    assert_eq!(of_json::<ReadRoomInput>(json!(roots)), roots);

    let legacy = ReadThreadArgs {
        room,
        thread,
        after: None,
        rows: None,
    };
    let default = ReadThreadInput::from(legacy);
    assert_eq!(raw(&default), raw(&legacy));
    assert_eq!(decode::<ReadThreadInput>(&raw(&legacy)), default);
    assert_eq!(
        of_json::<ReadThreadInput>(json!({"room":room,"thread":thread,"order":null})),
        default
    );
    for order in [RoomOrder::OldestFirst, RoomOrder::NewestFirst] {
        for include_answers in [false, true] {
            let input = ReadThreadInput {
                order: Some(order),
                include_answers,
                ..default
            };
            assert_eq!(raw(&input), raw(&(legacy, include_answers, Some(order))));
            assert_eq!(decode::<ReadThreadInput>(&raw(&input)), input);
            assert_eq!(of_json::<ReadThreadInput>(json!(input)), input);
        }
    }
    let mut page: RoomPageWithFiles = lab.done(None, verbs::READ_ROOM, &roots);
    let before: RoomPageWithFiles = decode(&raw(&page.page));
    assert_eq!(before.page, page.page);
    assert!(before.thread_summaries.is_empty());
    assert_eq!(raw(&before), raw(&page.page));
    assert_eq!(
        json!(page)["thread_summaries"][0]["root_turn"],
        json!(thread)
    );
    assert_eq!(of_json::<RoomPageWithFiles>(json!(page)), page);
    // The optional presentations vector inside the file tail must not eat the summaries.
    let parts = vec![FilePartSeen {
        part: id("file"),
        order: 0,
        file: FileState::Withheld,
    }];
    let old_bytes = raw(&(
        &page.page.page,
        &page.page.word_sources,
        &page.page.exchanges,
        vec![(thread, &parts)],
    ));
    let with_files: RoomPageWithFiles = decode(&old_bytes);
    assert_eq!(raw(&with_files), old_bytes);
    page.turn_files = vec![TurnFiles {
        turn: thread,
        parts,
        views: vec![],
        comments: vec![],
    }];
    assert_eq!(decode::<RoomPageWithFiles>(&raw(&page)), page);
    assert_eq!(of_json::<RoomPageWithFiles>(json!(page)), page);
    page.thread_summaries[0].root_turn = child.turn;
    assert!(postcard::from_bytes::<RoomPageWithFiles>(&raw(&page)).is_err());
    assert!(serde_json::from_value::<RoomPageWithFiles>(json!(page)).is_err());
}
