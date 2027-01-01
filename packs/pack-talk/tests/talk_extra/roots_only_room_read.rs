//! Trunk pages and reverse thread history through the Gate, on the same rows with
//! and without their index. A root read must not open reply messages even by id.
use crate::history::{child_room, thread_args, turn_ids};
use crate::laboratory::*;
use crate::scoped_reads::room_projection;
use crate::watch::{Access, watched};
use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN};
use pack_talk::forms::*;
use pack_talk::kept_forms::turn_row_key;
use pack_talk::{kinds, verbs::*, words};
use serde_json::json;

fn roots(room: Id, order: RoomOrder, rows: u32) -> ReadRoomInput {
    ReadRoomInput {
        rows: Some(rows),
        order: Some(order),
        roots_only: true,
        ..room_projection(room)
    }
}

fn reply(room: Id, root: Id) -> TurnPlacing {
    TurnPlacing {
        thread: Some(root),
        ..placing(room, None)
    }
}

fn moment(lab: &mut Lab, turn: Id) -> Moment {
    lab.read_turn(None, turn).turn.unwrap().row.at
}

fn history<T>(
    lab: &mut Lab,
    verb: Name,
    indexed: bool,
    unopened: Option<Id>,
    read: impl FnOnce(&mut Lab) -> T,
) -> T {
    let room = lab.room.id;
    let marker = under(kinds::ROOM_INDEX, room, "/index");
    let hidden = if indexed {
        vec![]
    } else {
        vec![(marker, None)]
    };
    let (page, looks) = watched(lab, verb, hidden, read);
    let turn_scan = looks
        .iter()
        .any(|l| l.table == TABLE_TURN && matches!(l.access, Access::Scan(_) | Access::Range));
    assert_eq!(turn_scan, !indexed);
    if let Some(id) = unopened {
        let reply = turn_row_key(room, id).key;
        for l in looks.iter().filter(|l| l.table == TABLE_MESSAGE) {
            assert!(!l.at.starts_with(&reply), "opened a reply by id");
            assert!(
                l.access == Access::Get || !reply.starts_with(&l.at),
                "scanned an unopened reply"
            );
        }
    }
    page
}

/// Each cursor names the last visible turn of this page. The summary covers the whole list.
pub(super) fn thread_pages(
    start: ReadThreadInput,
    expected: &[Id],
    latest: Moment,
    mut read: impl FnMut(ReadThreadInput) -> Vec<u8>,
) -> Vec<Vec<u8>> {
    let mut next = Some(start);
    let mut bytes = Vec::new();
    let mut chunks = expected.chunks(start.rows.unwrap() as usize).peekable();
    while let Some(chunk) = chunks.next() {
        let ask = next.expect("more turns");
        let raw = read(ask);
        let page: ThreadPage = decode(&raw);
        assert_eq!(turn_ids(&page.turns), chunk);
        assert_eq!(
            (page.count, page.last_at, page.live),
            (expected.len() as u64, Some(latest), true)
        );
        let cursor = chunks.peek().and_then(|_| chunk.last().copied());
        assert_eq!(page.next_after, cursor);
        next = ask.next_page(&page);
        assert_eq!(
            next,
            cursor.map(|id| ReadThreadInput {
                after: Some(id),
                ..start
            })
        );
        bytes.push(raw);
    }
    assert_eq!(next, None);
    bytes
}

fn newest(lab: &mut Lab, who: Who, ask: ReadThreadInput, expected: &[Id]) {
    let latest = moment(lab, expected[0]);
    let [indexed, fallback] = [true, false].map(|indexed| {
        thread_pages(ask, expected, latest, |page| {
            history(lab, READ_THREAD, indexed, None, |lab| {
                lab.output(who, READ_THREAD, &page)
            })
        })
    });
    assert_eq!(indexed, fallback);
}

#[test]
fn roots_only_does_not_starve_main_feed_when_threads_have_many_replies() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let speakers: Vec<_> = (0..9)
        .map(|i| lab.person(&format!("speaker {i}")))
        .collect();
    let mut expected: Vec<_> = (0..10).map(|_| lab.say(None, "root").turn).collect();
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
    let first: RoomPageWithFiles = lab.done(None, READ_ROOM, &ask);
    assert_eq!(turn_ids(&first.page.page.turns), expected[..5]);
    assert!(first.page.page.turns.iter().all(|t| t.row.thread.is_none()));
    assert_eq!(first.thread_summaries, summaries);
    let cursor = first.page.page.next_after.unwrap();
    assert_eq!(cursor.turn, expected[4]);
    assert_eq!(first.page.page.read_on, Some(cursor));
    ask.after = Some(RoomFrom::Read(cursor));
    let second: RoomPageWithFiles = lab.done(None, READ_ROOM, &ask);
    assert_eq!(turn_ids(&second.page.page.turns), expected[5..]);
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
    let first = lab.say(None, "first");
    let middle = lab.post(None, reply(room, first.turn), "reply");
    let last = lab.say(None, "last");
    let old = room_args(room);
    let omitted: ReadRoomInput = of_json(json!(old));
    let mut explicit = json!(old);
    explicit["roots_only"] = json!(false);
    let explicit: ReadRoomInput = of_json(explicit);
    assert_eq!(explicit, omitted);
    let before = lab.output(None, READ_ROOM, &old);
    for args in [omitted, explicit] {
        assert_eq!(raw(&args), raw(&old));
        let bytes = lab.output(None, READ_ROOM, &args);
        assert_eq!(bytes, before);
        let answer: RoomPageWithFiles = decode(&bytes);
        assert_eq!(
            turn_ids(&answer.page.page.turns),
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
    let root = lab.post_with(None, TURN_POST, &post);
    let child = lab.post(None, reply(room, root.turn), "not in the page");
    let next = lab.say(None, "next root");
    let mut ask = roots(room, RoomOrder::OldestFirst, 1);
    ask.speech_only = true;
    ask.exchange = true;
    let full: RoomPageWithFiles = lab.done(None, READ_ROOM, &ask);
    assert_eq!(full.page.exchanges[0].turn, root.turn);
    assert_eq!(full.page.page.turns[0].messages.len(), 2);
    assert!(!json!(full).to_string().contains("secret"));
    ask.limit = Some(BodyLimit(0));
    let headers: RoomPageWithFiles = lab.done(None, READ_ROOM, &ask);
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
    let last: RoomPageWithFiles = lab.done(None, READ_ROOM, &ask);
    assert_eq!(last.page.page.turn_headers[0].turn, next.turn);
    assert_eq!(last.page.page.next_after, None);
    assert_eq!(last.page.page.read_on.unwrap().turn, next.turn);
}

fn private_reply(lab: &mut Lab, member: LetIn, root: Id) -> Posted {
    let at = inside(world("home"), "private");
    lab.private_thread(at, [member]);
    let post = turn(reply(lab.room.id, root), "private");
    lab.done_at(at, Some(member.key), TURN_POST, &post)
}

#[test]
fn roots_only_thread_summaries_respect_private_thread_and_erased_reply_visibility() {
    let (mut lab, [member]) = child_room("trunk", ["member"]);
    let trunk = lab.room;
    let reader = lab.person("reader");
    let who = Some(reader.key);
    let room = trunk.id;
    let root = lab.say(None, "public").turn;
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
        let page: RoomPageWithFiles =
            history(&mut lab, READ_ROOM, indexed, Some(visible.turn), |l| {
                l.done(who, READ_ROOM, &ask)
            });
        assert_eq!(turn_ids(&page.page.page.turns), [root]);
        assert_eq!(
            page.thread_summaries.as_slice(),
            std::slice::from_ref(&expected)
        );
        assert!(!json!(page).to_string().contains(&private.turn.to_string()));
    }
    lab.vault
        .erase(&turn_row_key(room, visible.turn), trunk.place);
    let empty: RoomPageWithFiles = lab.done(who, READ_ROOM, &ask);
    assert!(empty.thread_summaries.is_empty());
    assert_eq!(raw(&empty), raw(&empty.page));
}

#[test]
fn roots_only_indexed_and_fallback_paths_agree() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let root = lab.say(None, "root");
    let hidden = lab.post(None, reply(room, root.turn), "unopened");
    let other = lab.post(None, lab.answering(&hidden, &[]), "on the trunk");
    lab.post(None, reply(room, other.turn), "other thread");
    lab.post(None, reply(room, root.turn), "more");
    for order in [RoomOrder::NewestFirst, RoomOrder::OldestFirst] {
        let mut ask = roots(room, order, 1);
        for _ in 0..2 {
            let [indexed, fallback] = [true, false].map(|indexed| {
                history(&mut lab, READ_ROOM, indexed, Some(hidden.turn), |l| {
                    l.output(None, READ_ROOM, &ask)
                })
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
            let why = history(&mut lab, READ_ROOM, indexed, Some(hidden.turn), |l| {
                l.refused(None, READ_ROOM, &ask)
            });
            assert_eq!(why, words::PAGE_REFUSED);
        }
    }
}

#[test]
fn read_thread_newest_first_paginates_newest_to_oldest_across_indexed_and_fallback() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let thread = lab.say(None, "start").turn;
    let mut expected = vec![thread];
    for _ in 0..25 {
        expected.push(lab.post(None, reply(room, thread), "next").turn);
    }
    expected.reverse();
    let mut ask = ReadThreadInput::newest_first(room, thread, 8);
    newest(&mut lab, None, ask, &expected);
    ask.order = Some(RoomOrder::OldestFirst);
    let forward: ThreadPage = lab.done(None, READ_THREAD, &ask);
    ask.order = None;
    assert_eq!(lab.done::<ThreadPage>(None, READ_THREAD, &ask), forward);
    assert_eq!(
        turn_ids(&forward.turns),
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
    let (mut lab, [member]) = child_room("trunk", ["member"]);
    let trunk = lab.room;
    let room = trunk.id;
    let who = Some(lab.person("reader").key);
    let root = lab.say(None, "root");
    let first = lab.post(who, reply(room, root.turn), "thread");
    let at = lab.vault.now();
    let mut tied = [&root, &first].map(|target| {
        lab.vault.machine.at(at);
        lab.post(None, lab.answering(target, &[]), "trunk answer")
            .turn
    });
    tied.sort();
    let last = lab.post(who, reply(room, root.turn), "newest visible");
    let erased = lab.post(None, lab.answering(&first, &[]), "erased answer");
    lab.vault
        .erase(&turn_row_key(room, erased.turn), trunk.place);
    private_reply(&mut lab, member, root.turn);
    let mut ask = ReadThreadInput::newest_first(room, root.turn, 2);
    ask.include_answers = true;
    let expected = [last.turn, tied[1], tied[0], first.turn, root.turn];
    newest(&mut lab, who, ask, &expected);
}

#[test]
fn legacy_and_ordered_threads_keep_their_postcard_and_json_forms() {
    let (room, thread) = (id("room"), id("thread"));
    let empty = thread_args(room, thread);
    let null_order = json!({"room":room,"thread":thread,"order":null});
    assert_eq!(
        of_json::<ReadThreadInput>(null_order),
        ReadThreadInput::from(empty)
    );
    let cursor = ReadThreadArgs {
        after: Some(id("cursor")),
        rows: Some(2),
        ..empty
    };
    for old in [empty, cursor] {
        let plain = ReadThreadInput::from(old);
        assert!(!plain.include_answers);
        assert_eq!(of_json::<ReadThreadInput>(json!(old)), plain);
        for order in [
            None,
            Some(RoomOrder::OldestFirst),
            Some(RoomOrder::NewestFirst),
        ] {
            for include_answers in [false, true] {
                let input = ReadThreadInput {
                    order,
                    include_answers,
                    ..plain
                };
                let bytes = match (order, include_answers) {
                    (None, false) => raw(&old),
                    (None, true) => raw(&(old, true)),
                    (Some(_), _) => raw(&(old, include_answers, order)),
                };
                assert_eq!(raw(&input), bytes);
                assert_eq!(decode::<ReadThreadInput>(&bytes), input);
                let text = json!(input);
                assert_eq!(text["include_answers"], include_answers);
                assert_eq!(of_json::<ReadThreadInput>(text), input);
            }
        }
    }
}

fn assert_key_order(json: &str, keys: &[&str]) {
    let at = |name: &str| json.find(&format!(r#""{name}":"#)).unwrap();
    assert!(keys.windows(2).all(|w| at(w[0]) < at(w[1])), "{json}");
}

#[test]
fn roots_and_file_parts_have_unambiguous_page_tails() {
    use pack_talk::turn_files::{FilePartSeen, FileState, TurnFiles};
    let mut lab = Lab::open();
    let room = lab.room.id;
    let thread = lab.say(None, "root").turn;
    let child = lab.post(None, reply(room, thread), "reply");
    let roots: ReadRoomInput = of_json(json!({"room":room,"roots_only":true}));
    let mut page: RoomPageWithFiles = lab.done(None, READ_ROOM, &roots);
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
    let extended = serde_json::to_string(&page).unwrap();
    assert_key_order(
        &extended,
        &[
            "read_on",
            "turns",
            "word_sources",
            "turn_files",
            "thread_summaries",
        ],
    );
    page.thread_summaries[0].root_turn = child.turn;
    assert!(postcard::from_bytes::<RoomPageWithFiles>(&raw(&page)).is_err());
    assert!(serde_json::from_value::<RoomPageWithFiles>(json!(page)).is_err());
}

#[test]
fn a_new_answer_updates_the_count_without_restarting_the_cursor() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    let root = lab.say(None, "root").turn;
    let first = lab.post(None, reply(room, root), "first");
    let second = lab.post(None, reply(room, root), "second");
    let mut ask = ReadThreadInput::newest_first(room, root, 1);
    ask.include_answers = true;
    let page: ThreadPage = lab.done(None, READ_THREAD, &ask);
    assert_eq!((turn_ids(&page.turns), page.count), (vec![second.turn], 3));
    let late = lab.post(None, lab.answering(&second, &[]), "arrives later");
    lab.post(None, lab.answering(&late, &[]), "second hop");
    let latest = moment(&mut lab, late.turn);
    let mut next = ask.next_page(&page);
    for id in [first.turn, root] {
        let ask = next.unwrap();
        let page: ThreadPage = lab.done(None, READ_THREAD, &ask);
        assert_eq!(turn_ids(&page.turns), [id]);
        assert_eq!((page.count, page.last_at), (4, Some(latest)));
        next = ask.next_page(&page);
    }
    assert!(next.is_none());
}

#[test]
fn room_cursors_precede_bodies_and_header_limits_respect_utf8_boundaries() {
    let mut lab = Lab::open();
    let first = lab.say(None, "x");
    let line = "日本語の本文、".repeat(40);
    let body = format!("{line}\nthe second line");
    lab.say(None, &body);

    let room = lab.room.id;
    let mut args: ReadRoomArgs = of_json(json!({"room":room,"after":null,"rows":1}));
    assert_eq!(args.limit, None);
    let page: RoomPage = lab.done(None, READ_ROOM, &args);
    assert_eq!(page.turns.len(), 1);
    assert_eq!(page.turns[0].turn, first.turn);
    let after = page.next_after.unwrap();
    assert_eq!(page.read_on, Some(after));
    let json = serde_json::to_string(&page).unwrap();
    assert!(json.starts_with(&format!(
        r#"{{"after":{}"#,
        serde_json::to_string(&after).unwrap()
    )));
    let keys = ["after", "head", "more", "next_after", "read_on", "turns"];
    assert_key_order(&json, &keys);
    assert!(!json.contains(r#""turn_headers""#));
    assert!(json.contains(r#""more":true"#));
    assert_eq!(decode::<RoomPage>(&raw(&page)), page);
    assert_eq!(serde_json::from_str::<RoomPage>(&json).unwrap(), page);

    let full = lab.page(None);
    assert!(
        serde_json::from_value::<ReadRoomArgs>(
            json!({"room":room,"after":null,"rows":3,"limit":-1})
        )
        .is_err()
    );
    for (limit, bytes) in [(0, 180), (100, 99)] {
        args = of_json(json!({"room":room,"after":null,"rows":3,"limit":limit}));
        assert_eq!(args.limit, Some(BodyLimit(limit)));
        assert_eq!(decode::<ReadRoomArgs>(&raw(&args)), args);
        let page: RoomPage = lab.done(None, READ_ROOM, &args);
        assert!(page.turns.is_empty());
        let headers = &page.turn_headers;
        assert_eq!(headers.len(), 2);
        assert_eq!(headers[0].follows, None);
        assert_eq!(headers[1].follows, Some(first.turn));
        for (header, turn) in headers.iter().zip(&full.turns) {
            assert_eq!(header, &TurnHeader::of(turn, BodyLimit(limit)));
        }
        let shown = &headers[1].messages[0];
        assert_eq!(shown.bytes, Some(body.len() as u64));
        assert_eq!(shown.shown, Some(bytes as u64));
        assert_eq!(shown.text.as_deref(), Some(&line[..bytes]));
        if limit == 0 {
            assert_eq!(line[..bytes].chars().count(), HEADER_CHARS);
        }
        assert_eq!(decode::<RoomPage>(&raw(&page)), page);
        let text = serde_json::to_string(&page).unwrap();
        assert!(text.contains(&format!(r#""follows":"{}""#, first.turn.to_hex())));
        assert_key_order(&text, &["read_on", "turn_headers", "turns"]);
    }
}
