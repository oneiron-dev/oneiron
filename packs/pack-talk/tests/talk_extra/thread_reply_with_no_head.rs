//! A reply that names its thread and no head joins the thread's end, through the real Gate: in a room read by its
//! index, where the plan is given only the turns a post names, and in a private thread, read at its own place.
use crate::laboratory::*;
use core_gate::core_body::part_a::scope::{ADD_TO_THREAD, History, START_THREAD, ThreadAdd};
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN};
use pack_talk::forms::*;
use pack_talk::kept_forms::{conversation_row_key, turn_row_key};
use pack_talk::{kinds, powers, verbs, words};
use proofs_host::{decode, done, refused};
use std::cell::RefCell;

/// A reply in the thread of `root` that answers its message.
fn reply(room: Id, root: &Posted, head: Option<Id>, text: &str) -> PostArgs {
    let place = TurnPlacing {
        thread: Some(root.turn),
        answers: root.messages.last().copied(),
        ..placing(room, head)
    };
    turn(place, text)
}

fn follows(lab: &mut Lab, turn: Id) -> Option<Id> {
    let read = lab.read_turn(None, turn);
    read.turn.expect("the turn is shown").row.follows
}

#[test]
fn a_writer_follows_up_under_its_own_root_after_the_trunk_went_on() {
    let mut lab = Lab::open();
    let (writer, peer) = (lab.lead("writer"), lab.lead("peer"));
    let room = lab.room.id;
    let root = lab.post(Some(writer.key), lab.to(&[]), "my own post");
    lab.vault.machine.later(1_000);
    let trunk = lab.post(Some(peer.key), lab.to(&[]), "the trunk goes on");

    let mut tip = root.turn;
    for (who, text) in [(writer, "one"), (peer, "two"), (writer, "three")] {
        lab.vault.machine.later(1_000);
        let args = reply(room, &root, None, text);
        let posted = lab.post_with(Some(who.key), verbs::TURN_POST, &args);
        assert_eq!(follows(&mut lab, posted.turn), Some(tip), "{text}");
        assert_eq!((posted.head, posted.head_moved), (Some(trunk.turn), false));
        tip = posted.turn;
        // Another thread's newer reply is not this one's tip.
        lab.vault.machine.later(1_000);
        let other = reply(room, &trunk, None, "elsewhere");
        lab.post_with(Some(peer.key), verbs::TURN_POST, &other);
    }
    // A reply that quotes the tip reads on the branch it lands on.
    let page = ReadThreadArgs {
        room,
        thread: root.turn,
        after: None,
        rows: None,
    };
    let page: ThreadPage = lab.done(Some(writer.key), verbs::READ_THREAD, &page);
    let last = page.turns.last().expect("three replies");
    assert_eq!((page.count, last.turn), (3, tip));
    let mut quoting = reply(room, &root, None, "as said");
    quoting.parts[0].quote = Some(QuoteArgs {
        message: last.messages[0].message,
        start: 0,
        end: 5,
    });
    lab.vault.machine.later(1_000);
    let quoted = lab.post_with(Some(writer.key), verbs::TURN_POST, &quoting);
    assert_eq!(follows(&mut lab, quoted.turn), Some(tip));

    // The root and the tip may be named; the room's head may not, and the refusal says what to do.
    let named = reply(room, &root, Some(root.turn), "under the root");
    let named = lab.post_with(Some(writer.key), verbs::TURN_POST, &named);
    assert_eq!(follows(&mut lab, named.turn), Some(root.turn));
    let named = reply(room, &root, Some(quoted.turn), "under the tip");
    lab.post_with(Some(writer.key), verbs::TURN_POST, &named);
    let off = reply(room, &root, Some(trunk.turn), "on the room's head");
    let inside = turn(
        TurnPlacing {
            thread: Some(tip),
            ..placing(room, None)
        },
        "a thread off a reply",
    );
    for (args, names) in [
        (off, "omit placing.head to append to the thread tip"),
        (inside, "placing.thread must name a trunk turn"),
    ] {
        let refusal = refused(lab.call(Some(writer.key), verbs::TURN_POST, &args));
        assert_eq!(refusal.word, words::SHAPE_REFUSED);
        let said = format!("{refusal:?}");
        assert!(
            said.contains(names) && !said.contains("reply_in_thread"),
            "{said}"
        );
    }
}

fn room_with_two_members() -> (Lab, LetIn, LetIn) {
    let mut lab = Lab::open();
    let place = inside(world("home"), "the room");
    let room = lab.make_room(place);
    lab.enter(room);
    let [a, b] = ["member-a", "member-b"].map(|label| {
        let who = lab.vault.let_in(label, Some(world("home")));
        lab.join(who);
        let talks = &[powers::POST, powers::READ];
        let reach = Reach::At(world("home"));
        lab.vault
            .give(Holder::person(who.person), None, talks, reach);
        who
    });
    (lab, a, b)
}

#[test]
fn a_private_threads_reply_with_no_head_follows_its_last_turn() {
    let (mut lab, a, b) = room_with_two_members();
    let room = lab.room.id;
    let root = lab.post(Some(a.key), lab.to(&[]), "the anchor");
    let at = inside(world("home"), "between a and b");
    let thread: Id = decode(&lab.owner_placed(START_THREAD, at, &room));
    for who in [a.person.0, b.person.0] {
        let history = History::Full;
        let add = ThreadAdd {
            thread,
            who,
            history,
        };
        lab.owner_placed(ADD_TO_THREAD, at, &add);
    }
    // The first follows the root, a turn of the room's place: a read at the thread's own place names no link to it.
    let mut tip = None;
    for (who, text) in [(a, "one"), (b, "two"), (a, "three")] {
        lab.vault.machine.later(1_000);
        let reply = TurnPlacing {
            thread: Some(root.turn),
            ..placing(room, None)
        };
        let answer = lab.call_at(at, Some(who.key), verbs::TURN_POST, &turn(reply, text));
        let posted: Posted = decode(&done(answer, &verbs::TURN_POST).0);
        let named = ReadTurnArgs {
            room,
            turn: posted.turn,
        };
        let answer = lab.call_at(at, Some(who.key), verbs::READ_TURN, &named);
        let read: RelayTurnRead = decode(&done(answer, &verbs::READ_TURN).0);
        let row = read.turn.expect("a member reads it").row;
        assert_eq!(row.follows, tip, "{text}");
        tip = Some(posted.turn);
    }
}

#[test]
fn thread_catchup_read_thread_input_postcard_and_json_compat() {
    let old = ReadThreadArgs {
        room: id("room"),
        thread: id("root"),
        after: Some(id("cursor")),
        rows: Some(2),
    };
    let plain = ReadThreadInput::from(old);
    assert!(!plain.include_answers);
    assert_eq!(raw(&plain), raw(&old));
    assert_eq!(decode::<ReadThreadInput>(&raw(&old)), plain);
    assert_eq!(of_json::<ReadThreadInput>(serde_json::json!(old)), plain);
    let all = ReadThreadInput {
        include_answers: true,
        ..plain
    };
    assert_eq!(decode::<ReadThreadInput>(&raw(&all)), all);
    for input in [plain, all] {
        let json = serde_json::json!(input);
        assert_eq!(json["include_answers"], input.include_answers);
        assert_eq!(of_json::<ReadThreadInput>(json), input);
    }
}

fn ids(page: &ThreadPage) -> Vec<Id> {
    page.turns.iter().map(|t| t.turn).collect()
}

#[test]
fn thread_catchup_unified_read_merges_in_thread_and_trunk_answers_with_cursor_and_parity() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    pack_talk::writes_room_index(false);
    let root = lab.post(None, lab.to(&[]), "root");
    let mut parts = reply(room, &root, None, "one");
    parts.parts.push(PartArgs {
        text: "two".into(),
        quote: None,
    });
    let first = lab.post_with(None, verbs::TURN_POST, &parts);
    let trunk = lab.post(None, lab.answering(&root, &[]), "on the trunk");
    let next = lab.post_with(None, verbs::TURN_POST, &reply(room, &root, None, "next"));
    assert_eq!(follows(&mut lab, first.turn), Some(root.turn));
    assert_eq!(follows(&mut lab, next.turn), Some(first.turn));
    // Two answers at one moment, one to each message of the first reply.
    let at = lab.vault.now();
    let mut tied = [0, 1].map(|i| {
        lab.vault.machine.at(at);
        let to = TurnPlacing {
            answers: Some(first.messages[i]),
            ..lab.to(&[])
        };
        lab.post(None, to, "answered").turn
    });
    tied.sort();
    let last_at = lab.read_turn(None, tied[1]).turn.unwrap().row.at;
    let mark = ReactionArgs {
        room,
        turn: trunk.turn,
        message: None,
        mark: "👍".into(),
    };
    let _: Reacted = lab.done(None, verbs::REACTION_PUT, &mark);
    let indirect = lab.post(None, lab.answering(&trunk, &[]), "not a thread target");
    for _ in 0..40 {
        lab.post(None, lab.to(&[]), "other work");
    }
    pack_talk::writes_room_index(true);
    assert!(lab.rows(&kinds::ROOM_INDEX).is_empty());
    let legacy = ReadThreadArgs {
        room,
        thread: root.turn,
        after: None,
        rows: None,
    };
    let reverse = |lab: &mut Lab, expected: &[Id]| {
        let mut args = ReadThreadInput::newest_first(room, root.turn, 1);
        args.include_answers = true;
        let mut request = Some(args);
        let mut bytes = Vec::new();
        for &turn in expected {
            let ask = request.expect("older turns remain");
            let call = lab.call(None, verbs::READ_THREAD, &ask);
            let raw_page = done(call, &verbs::READ_THREAD).0;
            let page: ThreadPage = decode(&raw_page);
            assert_eq!(ids(&page), [turn]);
            assert_eq!(page.next_after, (turn != root.turn).then_some(turn));
            assert_eq!(
                (page.count, page.last_at),
                (expected.len() as u64, Some(last_at))
            );
            request = ask.next_page(&page);
            bytes.push(raw_page);
        }
        assert!(request.is_none());
        args.after = Some(indirect.turn);
        assert_eq!(
            lab.refused(None, verbs::READ_THREAD, &args),
            words::PAGE_REFUSED
        );
        bytes
    };
    let pages = |lab: &mut Lab| {
        let plain: ThreadPage = lab.done(None, verbs::READ_THREAD, &legacy);
        let old = ReadThreadInput::from(legacy);
        assert_eq!(
            plain,
            lab.done::<_, ThreadPage>(None, verbs::READ_THREAD, &old)
        );
        assert_eq!(ids(&plain), [first.turn, next.turn]);
        let mut args = ReadThreadInput {
            include_answers: true,
            rows: Some(2),
            ..old
        };
        let mut bytes = Vec::new();
        for (expected, cursor) in [
            (vec![first.turn, trunk.turn], Some(trunk.turn)),
            (vec![next.turn, tied[0]], Some(tied[0])),
            (vec![tied[1]], None),
        ] {
            let raw_page = done(
                lab.call(None, verbs::READ_THREAD, &args),
                &verbs::READ_THREAD,
            )
            .0;
            let page: ThreadPage = decode(&raw_page);
            assert_eq!(ids(&page), expected);
            assert_eq!(page.next_after, cursor);
            assert_eq!(
                (page.count, page.last_at, page.live),
                (5, Some(last_at), true)
            );
            if args.after.is_none() {
                assert_eq!(page.turns[1].reactions.len(), 1);
            }
            args.after = page.next_after;
            bytes.push(raw_page);
        }
        for cursor in [root.turn, indirect.turn] {
            args.after = Some(cursor);
            let why = refused(lab.call(None, verbs::READ_THREAD, &args));
            assert_eq!(why.word, words::PAGE_REFUSED);
            assert_eq!(why.why, "cursor is not a row of this list");
        }
        // All five forward turns, then the root.
        let all = [
            tied[1], tied[0], next.turn, trunk.turn, first.turn, root.turn,
        ];
        bytes.extend(reverse(lab, &all));
        bytes
    };
    let whole = pages(&mut lab);
    // The first post with indexing enabled completes the families for these same turns.
    lab.post(None, lab.to(&[]), "index the room");
    assert!(!lab.rows(&kinds::ROOM_INDEX).is_empty());
    assert_eq!(pages(&mut lab), whole);

    // Once the second in-thread reply is erased, five turns remain including the root.
    // Read them through the index, then without its answer marker on the same rows.
    lab.vault
        .erase(&turn_row_key(room, next.turn), lab.room.place);
    let remaining = [tied[1], tied[0], trunk.turn, first.turn, root.turn];
    let key = [conversation_row_key(room).key.as_slice(), b"/index/asks"].concat();
    let marker = RowKey::new(kinds::ROOM_INDEX, key);
    assert!(lab.rows(&kinds::ROOM_INDEX).contains_key(&marker));
    let indexed = reverse(&mut lab, &remaining);
    lab.vault.erase(&marker, lab.room.place);
    assert!(!lab.rows(&kinds::ROOM_INDEX).contains_key(&marker));
    assert_eq!(reverse(&mut lab, &remaining), indexed);
}

/// Record the actual scan prefixes, not just the rows that happen to be returned.
/// The default `scan_range` on View also goes through `scan`.
struct ThreadScans<'a> {
    view: &'a dyn View,
    scans: RefCell<Vec<RowKey>>,
    marker: Option<(RowKey, Option<Place>)>,
}

impl View for ThreadScans<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let mut row = self.view.get(key)?;
        if let Some((marker, place)) = &self.marker
            && key == marker
        {
            row.place = (*place)?;
        }
        Some(row)
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        self.scans
            .borrow_mut()
            .push(RowKey::new(table.clone(), prefix.to_vec()));
        self.view.scan(table, prefix)
    }

    fn seq(&self) -> u64 {
        self.view.seq()
    }
}

#[test]
fn thread_catchup_unified_read_respects_visibility_and_private_thread_isolation_without_room_scan()
{
    let (mut lab, a, b) = room_with_two_members();
    let room = lab.room.id;
    let root = lab.post(Some(a.key), lab.to(&[]), "anchor");
    let public = lab.post_with(
        Some(b.key),
        verbs::TURN_POST,
        &reply(room, &root, None, "in thread"),
    );
    let answer = lab.post(Some(b.key), lab.answering(&public, &[]), "on trunk");
    let erased = lab.post(Some(b.key), lab.answering(&root, &[]), "erase this");
    for _ in 0..50 {
        lab.post(Some(a.key), lab.to(&[]), "not part of this thread");
    }
    lab.vault
        .erase(&turn_row_key(room, erased.turn), lab.room.place);
    let args = ReadThreadInput {
        room,
        thread: root.turn,
        after: None,
        rows: None,
        include_answers: true,
        order: None,
    };
    let at = inside(world("home"), "only a");
    lab.private_thread(at, a);
    let mut private = turn(
        TurnPlacing {
            thread: Some(root.turn),
            ..placing(room, None)
        },
        "private",
    );
    let send = |lab: &mut Lab, post: &PostArgs| -> Posted {
        let call = lab.call_at(at, Some(a.key), verbs::TURN_POST, post);
        decode(&done(call, &verbs::TURN_POST).0)
    };
    let first = send(&mut lab, &private);
    private.placing.answers = Some(first.messages[0]);
    let second = send(&mut lab, &private);
    let read = lab.call_at(at, Some(a.key), verbs::READ_THREAD, &args);
    let page: ThreadPage = decode(&done(read, &verbs::READ_THREAD).0);
    assert_eq!(ids(&page), [first.turn, second.turn]);
    assert_eq!(page.turns[1].row.answers, Some(first.messages[0]));
    assert_eq!(
        word(lab.call_at(at, Some(b.key), verbs::READ_THREAD, &args)),
        words::NOT_IN_ROOM
    );

    let base = conversation_row_key(room).key;
    let index = |suffix: &[u8]| [base.as_slice(), b"/index/", suffix].concat();
    let marker = RowKey::new(kinds::ROOM_INDEX, index(b"asks"));
    let thread = [index(b"t/"), root.turn.to_stored().to_vec()].concat();
    let answers = |message: Id| [index(b"n/"), message.to_stored().to_vec()].concat();
    let to_root = answers(root.messages[0]);
    let to_reply = answers(public.messages[0]);
    let stale = [to_root.as_slice(), &erased.turn.to_stored()].concat();
    assert!(
        lab.rows(&kinds::ROOM_INDEX)
            .contains_key(&RowKey::new(kinds::ROOM_INDEX, stale))
    );
    let prefixes = [root.turn, public.turn, answer.turn].map(|id| turn_row_key(room, id).key);
    lab.steps.next(verbs::READ_THREAD, move |call| {
        let watched = ThreadScans {
            view: call.view,
            scans: RefCell::default(),
            marker: None,
        };
        let result = call.answer_over(&watched)?;
        let mut scans = Vec::new();
        for scan in watched.scans.into_inner() {
            assert_ne!(scan.table, TABLE_TURN, "no room turn scan");
            assert_ne!(scan.table, kinds::ROOM_BY_PLACE, "no by-place history walk");
            if scan.table == TABLE_MESSAGE {
                assert!(
                    prefixes.contains(&scan.key),
                    "only messages of matching turns"
                );
            }
            if scan.table == kinds::ROOM_INDEX {
                scans.push(scan.key);
            }
        }
        // Exact prefixes only: no /a/ or /d/ scan, even for a recent page.
        scans.sort();
        let mut expected = [thread, to_root, to_reply];
        expected.sort();
        assert_eq!(scans, expected);
        Ok(result)
    });
    let visible: ThreadPage = lab.done(Some(b.key), verbs::READ_THREAD, &args);
    assert_eq!(ids(&visible), [public.turn, answer.turn]);
    assert_eq!(visible.count, 2);
    assert_eq!(
        lab.done::<_, ThreadPage>(Some(a.key), verbs::READ_THREAD, &args),
        visible
    );

    // An absent or foreign ask marker must take the exact same visible whole-room path.
    for place in [None, Some(at)] {
        let marker = Some((marker.clone(), place));
        lab.steps.next(verbs::READ_THREAD, move |call| {
            let watched = ThreadScans {
                view: call.view,
                scans: RefCell::default(),
                marker,
            };
            let result = call.answer_over(&watched)?;
            assert!(
                watched
                    .scans
                    .borrow()
                    .iter()
                    .any(|scan| scan.table == TABLE_TURN)
            );
            Ok(result)
        });
        assert_eq!(
            lab.done::<_, ThreadPage>(Some(b.key), verbs::READ_THREAD, &args),
            visible
        );
    }
}
