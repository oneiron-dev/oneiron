//! A headless reply follows the newest visible turn of its thread.
use super::roots_only_room_read::thread_pages;
use crate::history::{thread_args, turn_ids};
use crate::laboratory::*;
use crate::scoped_reads::room_with_two_members;
use crate::watch::{Access, watched};
use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN};
use pack_talk::forms::*;
use pack_talk::kept_forms::{conversation_row_key, turn_row_key};
use pack_talk::{kinds, verbs::*, words};
use proofs_host::refused;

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
    let root = lab.say(Some(writer.key), "my own post");
    lab.vault.machine.later(1_000);
    let trunk = lab.say(Some(peer.key), "the trunk goes on");

    let mut tip = root.turn;
    for (who, text) in [(writer, "one"), (peer, "two"), (writer, "three")] {
        lab.vault.machine.later(1_000);
        let args = reply(room, &root, None, text);
        let posted = lab.post_with(Some(who.key), TURN_POST, &args);
        assert_eq!(follows(&mut lab, posted.turn), Some(tip), "{text}");
        assert_eq!((posted.head, posted.head_moved), (Some(trunk.turn), false));
        tip = posted.turn;
        // Another thread's newer reply is not this one's tip.
        lab.vault.machine.later(1_000);
        let other = reply(room, &trunk, None, "elsewhere");
        lab.post_with(Some(peer.key), TURN_POST, &other);
    }
    // A reply that quotes the tip reads on the branch it lands on.
    let page = thread_args(room, root.turn);
    let page: ThreadPage = lab.done(Some(writer.key), READ_THREAD, &page);
    assert!(
        page.turns
            .iter()
            .all(|turn| turn.row.answers == Some(root.messages[0]))
    );
    let last = page.turns.last().expect("three replies");
    assert_eq!((page.count, last.turn), (3, tip));
    let mut quoting = reply(room, &root, None, "as said");
    quoting.parts[0].quote = Some(QuoteArgs {
        message: last.messages[0].message,
        start: 0,
        end: 5,
    });
    lab.vault.machine.later(1_000);
    let quoted = lab.post_with(Some(writer.key), TURN_POST, &quoting);
    assert_eq!(follows(&mut lab, quoted.turn), Some(tip));

    let key = Some(writer.key);
    let stream = lab.begin(key, reply(room, &root, None, "").placing);
    lab.append(key, stream, "the saved text");
    let finished: StreamEnded = lab.done(key, STREAM_FINISH, &StreamEndArgs { stream });
    let streamed = finished.posted.unwrap();
    assert_eq!(follows(&mut lab, streamed.turn), Some(quoted.turn));
    assert_eq!(
        (streamed.head, streamed.head_moved),
        (Some(trunk.turn), false)
    );
    for named in [root.turn, streamed.turn] {
        let args = reply(room, &root, Some(named), "under a named turn");
        let posted = lab.post_with(key, TURN_POST, &args);
        assert_eq!(follows(&mut lab, posted.turn), Some(named));
    }

    let mut rejects = |thread, head, why: &str| {
        let to = TurnPlacing {
            thread,
            ..placing(room, head)
        };
        let refusal = refused(lab.call(key, TURN_POST, &turn(to, "off the thread")));
        assert_eq!(refusal.word, words::SHAPE_REFUSED);
        assert_eq!(refusal.why, why);
    };
    rejects(
        Some(root.turn),
        Some(trunk.turn),
        "a thread reply's placing.head must be the thread root or a reply in that thread \
         (not the room head); omit placing.head to append to the thread tip",
    );
    for named in [None, Some(tip)] {
        rejects(
            Some(tip),
            named,
            "placing.thread must name a trunk turn, not a reply inside a thread",
        );
    }
    rejects(
        None,
        Some(tip),
        "a trunk turn cannot follow a turn inside a thread; set placing.thread to that thread's root",
    );
}

#[test]
fn a_private_threads_reply_with_no_head_follows_its_last_turn() {
    let (mut lab, a, b) = room_with_two_members();
    let room = lab.room.id;
    let root = lab.say(Some(a.key), "the anchor");
    let at = inside(world("home"), "between a and b");
    lab.private_thread(at, [a, b]);
    // The first follows the root, a turn of the room's place: a read at the thread's own place names no link to it.
    let mut tip = None;
    for (who, text) in [(a, "one"), (b, "two"), (a, "three")] {
        lab.vault.machine.later(1_000);
        let reply = TurnPlacing {
            thread: Some(root.turn),
            ..placing(room, None)
        };
        let key = Some(who.key);
        let posted: Posted = lab.done_at(at, key, TURN_POST, &turn(reply, text));
        let named = ReadTurnArgs {
            room,
            turn: posted.turn,
        };
        let read: RelayTurnRead = lab.done_at(at, key, READ_TURN, &named);
        let row = read.turn.expect("a member reads it").row;
        assert_eq!(row.follows, tip, "{text}");
        tip = Some(posted.turn);
    }
}

#[test]
fn thread_catchup_unified_read_merges_in_thread_and_trunk_answers_with_cursor_and_parity() {
    let mut lab = Lab::open();
    let room = lab.room.id;
    pack_talk::writes_room_index(false);
    let root = lab.say(None, "root");
    let mut parts = reply(room, &root, None, "one");
    parts.parts.push(PartArgs {
        text: "two".into(),
        quote: None,
    });
    let first = lab.post_with(None, TURN_POST, &parts);
    let trunk = lab.post(None, lab.answering(&root, &[]), "on the trunk");
    let next = lab.post_with(None, TURN_POST, &reply(room, &root, None, "next"));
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
    let _: Reacted = lab.done(None, REACTION_PUT, &mark);
    let indirect = lab.post(None, lab.answering(&trunk, &[]), "not a thread target");
    for _ in 0..40 {
        lab.say(None, "other work");
    }
    pack_talk::writes_room_index(true);
    assert!(lab.rows(&kinds::ROOM_INDEX).is_empty());
    let legacy = thread_args(room, root.turn);
    let reverse = |lab: &mut Lab, expected: &[Id]| {
        let mut args = ReadThreadInput::newest_first(room, root.turn, 1);
        args.include_answers = true;
        let bytes = thread_pages(args, expected, last_at, |ask| {
            lab.output(None, READ_THREAD, &ask)
        });
        args.after = Some(indirect.turn);
        assert_eq!(lab.refused(None, READ_THREAD, &args), words::PAGE_REFUSED);
        bytes
    };
    let pages = |lab: &mut Lab| {
        let plain: ThreadPage = lab.done(None, READ_THREAD, &legacy);
        let old = ReadThreadInput::from(legacy);
        assert_eq!(plain, lab.done::<ThreadPage>(None, READ_THREAD, &old));
        assert_eq!(turn_ids(&plain.turns), [first.turn, next.turn]);
        let mut args = ReadThreadInput {
            include_answers: true,
            rows: Some(2),
            ..old
        };
        let expected = [first.turn, trunk.turn, next.turn, tied[0], tied[1]];
        let mut bytes = thread_pages(args, &expected, last_at, |ask| {
            lab.output(None, READ_THREAD, &ask)
        });
        let first_page: ThreadPage = decode(&bytes[0]);
        assert_eq!(first_page.turns[1].reactions.len(), 1);
        for cursor in [root.turn, indirect.turn] {
            args.after = Some(cursor);
            let why = refused(lab.call(None, READ_THREAD, &args));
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
    lab.say(None, "index the room");
    assert!(!lab.rows(&kinds::ROOM_INDEX).is_empty());
    assert_eq!(pages(&mut lab), whole);

    // Once the second in-thread reply is erased, five turns remain including the root.
    // Read them through the index, then without its answer marker on the same rows.
    lab.vault
        .erase(&turn_row_key(room, next.turn), lab.room.place);
    let remaining = [tied[1], tied[0], trunk.turn, first.turn, root.turn];
    let marker = under(kinds::ROOM_INDEX, room, "/index/asks");
    assert!(lab.rows(&kinds::ROOM_INDEX).contains_key(&marker));
    let indexed = reverse(&mut lab, &remaining);
    lab.vault.erase(&marker, lab.room.place);
    assert!(!lab.rows(&kinds::ROOM_INDEX).contains_key(&marker));
    assert_eq!(reverse(&mut lab, &remaining), indexed);
}

#[test]
fn thread_catchup_unified_read_respects_visibility_and_private_thread_isolation_without_room_scan()
{
    let (mut lab, a, b) = room_with_two_members();
    let room = lab.room.id;
    let root = lab.say(Some(a.key), "anchor");
    let public = lab.post_with(
        Some(b.key),
        TURN_POST,
        &reply(room, &root, None, "in thread"),
    );
    let answer = lab.post(Some(b.key), lab.answering(&public, &[]), "on trunk");
    let erased = lab.post(Some(b.key), lab.answering(&root, &[]), "erase this");
    for _ in 0..50 {
        lab.say(Some(a.key), "not part of this thread");
    }
    lab.vault
        .erase(&turn_row_key(room, erased.turn), lab.room.place);
    let args = ReadThreadInput {
        include_answers: true,
        ..thread_args(room, root.turn).into()
    };
    let at = inside(world("home"), "only a");
    lab.private_thread(at, [a]);
    let mut private = turn(
        TurnPlacing {
            thread: Some(root.turn),
            ..placing(room, None)
        },
        "private",
    );
    let key = Some(a.key);
    let first: Posted = lab.done_at(at, key, TURN_POST, &private);
    private.placing.answers = Some(first.messages[0]);
    let second: Posted = lab.done_at(at, key, TURN_POST, &private);
    let page: ThreadPage = lab.done_at(at, key, READ_THREAD, &args);
    assert_eq!(turn_ids(&page.turns), [first.turn, second.turn]);
    assert_eq!(page.turns[1].row.answers, Some(first.messages[0]));
    assert_eq!(
        word(lab.call_at(at, Some(b.key), READ_THREAD, &args)),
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
    let read = |lab: &mut Lab| lab.done::<ThreadPage>(Some(b.key), READ_THREAD, &args);
    let (visible, looks) = watched(&mut lab, READ_THREAD, vec![], read);
    let mut scans = Vec::new();
    for scan in looks
        .into_iter()
        .filter(|l| matches!(l.access, Access::Scan(_) | Access::Range))
    {
        assert_ne!(scan.table, TABLE_TURN, "no room turn scan");
        assert_ne!(scan.table, kinds::ROOM_BY_PLACE, "no by-place history walk");
        if scan.table == TABLE_MESSAGE {
            assert!(
                prefixes.contains(&scan.at),
                "only messages of matching turns"
            );
        }
        if scan.table == kinds::ROOM_INDEX {
            scans.push(scan.at);
        }
    }
    scans.sort();
    let mut expected = [thread, to_root, to_reply];
    expected.sort();
    assert_eq!(scans, expected, "only thread and matching answer prefixes");
    assert_eq!(turn_ids(&visible.turns), [public.turn, answer.turn]);
    assert_eq!(visible.count, 2);
    assert_eq!(
        lab.done::<ThreadPage>(Some(a.key), READ_THREAD, &args),
        visible
    );

    // An absent or foreign ask marker must take the exact same visible whole-room path.
    for place in [None, Some(at)] {
        let changed = vec![(marker.clone(), place)];
        let (fallback, looks) = watched(&mut lab, READ_THREAD, changed, read);
        assert_eq!(fallback, visible);
        assert!(
            looks
                .iter()
                .any(|l| l.table == TABLE_TURN
                    && matches!(l.access, Access::Scan(_) | Access::Range))
        );
    }
}
