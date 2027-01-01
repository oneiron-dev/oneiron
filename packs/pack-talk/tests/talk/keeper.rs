//! The keeper's write and the reads, in a room that Scope's verb made, through the base host and the real Gate.

use crate::history::{child_room, replies_args, reply_to, said_at, texts, thread_args, turn_ids};
use crate::laboratory::*;
use core_gate::core_body::part_a::memory::{READ_ROW, SeenRow};
use core_gate::core_body::part_a::scope::{History, REMOVE_FROM_THREAD, ThreadMember};
use core_pack_api::ActInput;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::conversation::{TABLE_TURN, TurnBody};
use pack_talk::forms::*;
use pack_talk::kept_forms::{message_row_key, turn_row_key};
use pack_talk::{kinds, verbs, words};
use proofs_host::refused;

const BOTH: [RoomOrder; 2] = [RoomOrder::OldestFirst, RoomOrder::NewestFirst];

fn vault_reader(lab: &mut Lab) -> LetIn {
    let auditor = lab.vault.let_in("vault-wide-reader", None);
    lab.vault.give(
        Holder::person(auditor.person),
        None,
        &[Name::new("memory.read"), verbs::READ_ROOM, verbs::READ_TURN],
        Reach::Vault,
    );
    auditor
}

fn five_unindexed(lab: &mut Lab, who: Who) -> Vec<Id> {
    pack_talk::writes_room_index(false);
    let turns = (0..5).map(|n| lab.say(who, &format!("turn {n}")).turn);
    let turns = turns.collect();
    pack_talk::writes_room_index(true);
    turns
}

fn two(lab: &mut Lab, at: Place, who: Who, order: RoomOrder, after: Option<RoomFrom>) -> RoomPage {
    let args = ReadRoomArgs {
        room: lab.room.id,
        after,
        rows: Some(2),
        order: Some(order),
        limit: None,
    };
    lab.done_at(at, who, verbs::READ_ROOM, &args)
}

fn keys(lab: &mut Lab) -> Vec<RowKey> {
    lab.vault
        .rows_and_reopen()
        .into_iter()
        .map(|(key, _)| key)
        .collect()
}

fn finish(lab: &mut Lab, stream: Id) -> Posted {
    let ended: StreamEnded = lab.done(None, verbs::STREAM_FINISH, &StreamEndArgs { stream });
    ended.posted.expect("the finish posts the turn")
}

#[test]
fn a_person_with_read_across_the_world_who_is_not_on_the_rooms_roster_reads_no_turn_of_it() {
    let (mut lab, [member]) = child_room("the room", ["member"]);
    let outsider = lab.vault.let_in("outsider", Some(world("home")));
    lab.say(None, "for the room alone");
    assert_eq!(texts(&lab.page(Some(member.key))), ["for the room alone"]);
    let page = lab.page(Some(outsider.key));
    assert!(page.turns.is_empty() && page.head.is_none(), "{page:?}");
}

#[test]
fn after_a_close_and_a_reopen_a_streams_finish_writes_its_turn_drops_its_rows_and_a_post_continues_the_turn()
 {
    let (mut lab, []) = child_room("the room", []);
    let stream = lab.begin(None, placing(lab.room.id, None));
    for part in ["the first part, ", "the middle, ", "the last words"] {
        lab.append(None, stream, part);
    }
    lab.vault.reopen();
    let posted = finish(&mut lab, stream);
    let page = lab.page(None);
    assert_eq!((page.turns.len(), page.turns[0].turn), (1, posted.turn));
    assert_eq!(texts(&page), ["the first part, the middle, the last words"]);
    for table in [kinds::STREAM, kinds::STREAM_PART] {
        assert!(lab.rows(&table).is_empty(), "{table}");
    }
    let first = half(placing(lab.room.id, Some(posted.turn)), "an answer so far");
    let first = lab.post_with(None, verbs::TURN_POST, &first);
    let more = TurnPlacing {
        continues: Some(first.turn),
        ..placing(lab.room.id, None)
    };
    assert_eq!(lab.post(None, more, " and the rest").turn, first.turn);
    let whole = lab.read_turn(None, first.turn).turn.unwrap();
    assert_eq!(whole.messages.len(), 2);
}

#[test]
fn framed_turn_limit_keeps_cancel_available_after_reconnect() {
    let frame = |stream, sequence, text: &str, end| StreamAppendInput {
        stream,
        text: text.into(),
        frame: Some(StreamFrame {
            sequence,
            view_fragment: String::new(),
            end,
        }),
    };
    let append = |lab: &mut Lab, input: &StreamAppendInput| -> StreamProgress {
        lab.done(None, verbs::STREAM_APPEND, input)
    };
    let cancel = |lab: &mut Lab, stream, expected: &[&str]| {
        let ended: StreamEnded = lab.done(None, verbs::STREAM_CANCEL, &StreamEndArgs { stream });
        let posted = ended.posted.expect("cancel posts the saved prose");
        assert_eq!(posted.messages.len(), expected.len());
        let turn = lab.read_turn(None, posted.turn).turn.unwrap();
        let texts: Vec<_> = turn
            .messages
            .iter()
            .map(|m| m.text.as_deref().unwrap())
            .collect();
        assert_eq!(texts, expected);
        for table in [kinds::STREAM, kinds::STREAM_PART] {
            assert!(lab.rows(&table).is_empty(), "{table}");
        }
    };

    let (mut lab, []) = child_room("the room", []);
    lab.set(pack_talk::keys::TURN_PARTS_MAX, 1.into());
    let stream = lab.begin(None, placing(lab.room.id, None));
    append(&mut lab, &frame(stream, 0, "ke", false));
    let last = frame(stream, 1, "pt", true);
    append(&mut lab, &last);
    let extra = frame(stream, 2, "extra", false);
    assert_eq!(
        lab.refused(None, verbs::STREAM_APPEND, &extra),
        words::TOO_MANY
    );
    lab.vault.reopen();
    let replay = append(&mut lab, &last);
    assert_eq!((replay.parts, replay.segments.len()), (2, 1));
    cancel(&mut lab, stream, &["kept"]);
    assert_eq!(
        lab.refused(None, verbs::STREAM_APPEND, &extra),
        words::NO_SUCH_STREAM
    );

    lab.set(pack_talk::keys::TURN_PARTS_MAX, 2.into());
    let pending = |lab: &mut Lab| {
        let stream = lab.begin(None, placing(lab.room.id, None));
        append(lab, &frame(stream, 0, "kept", true));
        append(lab, &frame(stream, 1, "pend", false));
        stream
    };
    let stream = pending(&mut lab);
    let closed = append(&mut lab, &frame(stream, 2, "ing", true));
    assert_eq!(closed.segments.len(), 2);
    let over = frame(stream, 3, "over", false);
    assert_eq!(
        lab.refused(None, verbs::STREAM_APPEND, &over),
        words::TOO_MANY
    );
    assert_eq!(finish(&mut lab, stream).messages.len(), 2);

    let stream = pending(&mut lab);
    lab.vault.reopen();
    cancel(&mut lab, stream, &["kept", "pend"]);
}

#[test]
fn while_a_once_for_answer_this_act_is_not_shown_stands_a_second_is_refused_naming_no_id_and_after_its_erase_one_lands()
 {
    let (mut lab, [a, b]) = child_room("the room", ["member-a", "member-b"]);
    let asked = lab.say(None, "a question").turn;
    lab.vault.machine.later(1_000);
    lab.leave(b);
    lab.vault.machine.later(1_000);
    let scope = OnceScope::All;
    let once = TurnPlacing {
        once_for: Some(OnceFor { turn: asked, scope }),
        ..placing(lab.room.id, Some(asked))
    };
    let hidden = lab
        .post(
            Some(a.key),
            once.clone(),
            "the answer while member-b was out",
        )
        .turn;
    lab.vault.machine.later(1_000);
    lab.join_with(b.person.0, History::FromNow);
    lab.vault.machine.later(1_000);
    let page = lab.page(Some(b.key));
    assert_eq!(turn_ids(&page.turns), [asked]);
    let second = turn(once, "a second answer");
    let refusal = refused(lab.call(Some(b.key), verbs::TURN_POST, &second));
    assert_eq!(refusal.word, words::LINK_REFUSED);
    assert!(!refusal.why.contains(&hidden.to_hex()), "{refusal:?}");
    lab.vault
        .erase(&turn_row_key(lab.room.id, hidden), lab.room.place);
    lab.post_with(Some(b.key), verbs::TURN_POST, &second);
}

/// The head moved by `who`: the child this machine's line then names under each of these turns.
fn moved<const N: usize>(
    lab: &mut Lab,
    who: Who,
    from: Option<Id>,
    to: Id,
    under: [Id; N],
) -> [Option<Id>; N] {
    let room = lab.room.id;
    let _: HeadMoved = lab.done(who, verbs::HEAD_MOVE, &HeadMoveArgs { room, from, to });
    let rows = lab.rows(&kinds::LINE);
    let child = |parent| rows.get(&pack_talk::turn_plan::line_key(room, parent));
    under.map(|parent| child(parent).map(|row| decode::<Id>(&row.body)))
}

#[test]
fn a_head_move_writes_the_marks_from_the_turn_it_shares_with_the_head_down_and_the_line_is_the_whole_writes()
 {
    let (mut lab, []) = child_room("the room", []);
    // Place after `head`, not after the head the laboratory remembers.
    let after =
        |lab: &mut Lab, head, text: &str| lab.post(None, placing(lab.room.id, head), text).turn;
    let r = after(&mut lab, None, "r");
    let a = after(&mut lab, Some(r), "a");
    let a1 = after(&mut lab, Some(a), "a1");
    let b = after(&mut lab, Some(r), "b");
    let line = |lab: &mut Lab, from, to| moved(lab, None, from, to, [r, a, a1]);
    assert_eq!(line(&mut lab, Some(a1), b), [Some(b), Some(a1), None]);
    let a2 = after(&mut lab, Some(a1), "a2");
    assert_eq!(line(&mut lab, Some(b), a2), [Some(a), Some(a1), Some(a2)]);
    assert_eq!(line(&mut lab, Some(a2), b), [Some(b), Some(a1), Some(a2)]);
    assert_eq!(lab.page(None).head, Some(b));
}

#[test]
fn a_head_move_after_another_machines_turns_carried_the_head_writes_the_line_whole() {
    let (mut lab, [reader]) = child_room("the room", ["member"]);
    let r = lab.post(None, placing(lab.room.id, None), "r").turn;
    let a = lab.post(None, placing(lab.room.id, Some(r)), "a").turn;
    moved(&mut lab, None, Some(a), r, []);
    assert_eq!(moved(&mut lab, None, Some(r), a, [r]), [Some(a)]);
    let mut second = lab.vault.pair_a_second_machine();
    lab.vault.give_a_full_copy(&mut second);
    second.reopen();
    lab.vault.machine.later(1_000);
    let (place, mut there) = (lab.room.place, vec![a]);
    for words in ["b", "c"] {
        let args = turn(placing(lab.room.id, there.last().copied()), words);
        let sent = second.call_at(Some(reader), verbs::TURN_POST, &args, place);
        let (bytes, _) = done(sent, &verbs::TURN_POST);
        there.push(decode::<Posted>(&bytes).turn);
    }
    lab.vault.exchange_with(&mut second);
    lab.vault.machine.later(1_000);
    let [_, b, c] = there[..] else { panic!() };
    assert_eq!(lab.page(None).head, Some(c));
    let fork = lab.post(None, placing(lab.room.id, Some(b)), "a fork at b");
    assert!(!fork.head_moved && lab.rows(&kinds::LINE).len() == 1);
    let line = |lab: &mut Lab, from, to| moved(lab, None, Some(from), to, [r, a, b]);
    let fork = fork.turn;
    assert_eq!(line(&mut lab, c, fork), [Some(a), Some(b), Some(fork)]);
    assert_eq!(line(&mut lab, fork, c), [Some(a), Some(b), Some(c)]);
}

#[test]
fn a_head_move_pays_the_mark_an_earlier_move_left_owed_under_a_turn_its_mover_is_not_shown() {
    let (mut lab, []) = child_room("the room", []);
    let held = lab
        .post(None, placing(lab.room.id, None), "held from the member")
        .turn;
    let x = lab
        .post(None, placing(lab.room.id, Some(held)), "held too")
        .turn;
    lab.vault.machine.later(1_000);
    let late = lab.vault.let_in("late", Some(world("home")));
    lab.join_with(late.person.0, History::FromNow);
    lab.vault.machine.later(1_000);
    moved(&mut lab, None, Some(x), held, []);
    let shown = lab.post(None, placing(lab.room.id, None), "shown").turn;
    let next = lab
        .post(None, placing(lab.room.id, Some(shown)), "shown too")
        .turn;
    let line = |lab: &mut Lab, who, from, to| moved(lab, who, from, to, [held, shown]);
    let stood = [Some(x), Some(next)];
    assert_eq!(line(&mut lab, None, Some(next), x), stood);
    assert_eq!(line(&mut lab, Some(late.key), None, shown), stood);
    let whole = [Some(shown), Some(next)];
    assert_eq!(line(&mut lab, None, Some(shown), next), whole);
}

#[test]
fn a_stream_begun_with_no_head_in_a_room_with_a_shown_head_is_posted_on_that_head_at_its_finish() {
    let (mut lab, []) = child_room("the room", []);
    let head = lab.say(None, "a").turn;
    let stream = lab.begin(None, placing(lab.room.id, None));
    lab.append(None, stream, "words with no head named");
    let posted = finish(&mut lab, stream);
    assert!(
        posted.head_moved && posted.head == Some(posted.turn),
        "{posted:?}"
    );
    let row = &lab.rows(&kinds::TURN)[&turn_row_key(lab.room.id, posted.turn)];
    let stored: TurnBody = row.read_in_form().unwrap();
    assert_eq!(stored.follows.map(|turn| turn.0), Some(head));
}

#[test]
fn a_request_to_make_again_or_go_on_is_an_open_ask_of_the_replys_author_until_the_reply_is_made_again_or_gone_on_with()
 {
    let (mut lab, [reader]) = child_room("the room", ["member"]);
    let member = Some(reader.key);
    let open = |lab: &mut Lab, who: Who| -> Vec<Id> {
        let asks: OpenAsks = lab.done(who, verbs::READ_ASKS, &());
        asks.asks.iter().map(|ask| ask.turn).collect()
    };
    let request = |lab: &mut Lab, turn: Id, how: AskHow| -> Id {
        let room = lab.room.id;
        let ask = AskAgain { turn, how };
        let posted: Posted = lab.done(None, verbs::TURN_ASK_AGAIN, &AskAgainArgs { room, ask });
        posted.turn
    };
    let asked = lab.say(None, "a question").turn;
    let reply = lab
        .post(member, placing(lab.room.id, Some(asked)), "a first answer")
        .turn;
    let anew = TurnPlacing {
        regenerates: Some(reply),
        ..placing(lab.room.id, Some(asked))
    };
    lab.post(member, anew.clone(), "made again before the request");
    let made = request(&mut lab, reply, AskHow::MakeAgain);
    assert_eq!(open(&mut lab, member), [made]);
    assert!(open(&mut lab, None).is_empty());
    let again = lab.post(member, anew, "made again after it").turn;
    assert!(open(&mut lab, member).is_empty());

    let part = half(placing(lab.room.id, Some(again)), "half an answer");
    let part = lab.post_with(member, verbs::TURN_POST, &part).turn;
    let go_on = request(&mut lab, part, AskHow::GoOn);
    assert_eq!(open(&mut lab, member), [go_on]);
    let more = TurnPlacing {
        continues: Some(part),
        ..placing(lab.room.id, Some(part))
    };
    assert_eq!(lab.post(member, more, " and the rest").turn, part);
    assert!(open(&mut lab, member).is_empty());
}

#[test]
fn a_room_written_before_the_index_reads_the_same_pages_in_both_orders_and_its_next_post_completes_the_index()
 {
    let (mut lab, []) = child_room("the room", []);
    let turns = five_unindexed(&mut lab, None);
    assert!(lab.rows(&kinds::ROOM_INDEX).is_empty());
    let pages = |lab: &mut Lab| -> Vec<String> {
        let at = lab.room.place;
        let after = [None, Some(RoomFrom::Turn(turns[2]))];
        let of = BOTH
            .into_iter()
            .flat_map(|order| after.map(|after| (order, after)));
        of.map(|(order, after)| texts(&two(lab, at, None, order, after)).join(", "))
            .collect()
    };
    let old = [
        "turn 0, turn 1",
        "turn 3, turn 4",
        "turn 4, turn 3",
        "turn 1, turn 0",
    ];
    assert_eq!(pages(&mut lab), old);
    let before = keys(&mut lab);
    lab.say(None, "turn 5");
    // Three markers, three entries per turn, one per message and one per parent link.
    let index = (1 + 6 * 3 + 6) + (1 + 5) + 1;
    assert_eq!(lab.rows(&kinds::ROOM_INDEX).len(), index);
    let after = keys(&mut lab);
    assert!(
        before.iter().all(|key| after.contains(key)),
        "no row is deleted"
    );
    let new = [
        "turn 0, turn 1",
        "turn 3, turn 4",
        "turn 5, turn 4",
        "turn 1, turn 0",
    ];
    assert_eq!(pages(&mut lab), new);
}

#[test]
fn a_private_threads_place_is_read_by_the_index_by_place_before_and_after_the_index_and_the_third_member_reads_no_thread_turn()
 {
    let (mut lab, [a, b, c]) = child_room("the room", ["member-a", "member-b", "member-c"]);
    let mut turns = five_unindexed(&mut lab, Some(a.key));
    let (room, at) = (lab.room, inside(world("home"), "between a and b"));
    lab.private_thread(at, [a, b]);
    let reply = |parent, text| turn(reply_to(room.id, turns[0], parent), text);
    let first: Posted = lab.done_at(
        at,
        Some(b.key),
        verbs::TURN_POST,
        &reply(turns[0], "for a and b"),
    );
    lab.vault.machine.later(1_000);
    let second: Posted = lab.done_at(
        at,
        Some(a.key),
        verbs::TURN_POST,
        &reply(first.turn, "second in thread"),
    );
    let thread_turns_read = |lab: &mut Lab| {
        for who in [a, b] {
            for (order, expected) in BOTH.into_iter().zip([
                ["for a and b", "second in thread"],
                ["second in thread", "for a and b"],
            ]) {
                let page = two(lab, at, Some(who.key), order, None);
                assert!(page.head.is_none(), "{page:?}");
                assert_eq!(texts(&page), expected);
            }
        }
        let third_at_thread = two(lab, at, Some(c.key), RoomOrder::OldestFirst, None);
        assert!(
            third_at_thread.turns.is_empty() && third_at_thread.head.is_none(),
            "third member reads no thread turn: {third_at_thread:?}"
        );
    };
    thread_turns_read(&mut lab);
    let by_place_before = lab.rows(&kinds::ROOM_BY_PLACE);
    assert_eq!(
        by_place_before.len(),
        1 + 2 * 2,
        "only the private thread's place row and two rows per thread turn before the room is indexed"
    );
    assert!(by_place_before.values().all(|row| row.place == at));
    let before = keys(&mut lab);
    turns.push(lab.say(Some(c.key), "turn 5").turn);
    let by_place = lab.rows(&kinds::ROOM_BY_PLACE);
    let at_room = by_place
        .values()
        .filter(|row| row.place == room.place)
        .count();
    let at_thread = by_place.values().filter(|row| row.place == at).count();
    assert_eq!(
        at_room,
        1 + 1 + 6 * 2,
        "its marker, the room's place, two rows a turn"
    );
    assert_eq!(
        at_thread,
        1 + 2 * 2,
        "the thread's place and two thread turns"
    );
    assert_eq!(by_place.len(), at_room + at_thread);
    let after = keys(&mut lab);
    assert!(
        before.iter().all(|key| after.contains(key)),
        "no row is deleted"
    );
    thread_turns_read(&mut lab);
    for (order, texts_of) in BOTH
        .into_iter()
        .zip([["turn 0", "turn 1"], ["turn 5", "turn 4"]])
    {
        assert_eq!(
            texts(&two(&mut lab, room.place, Some(c.key), order, None)),
            texts_of
        );
    }
    let whole = lab.page(Some(c.key));
    assert_eq!(turn_ids(&whole.turns), turns);
    assert!(
        !whole
            .turns
            .iter()
            .any(|t| t.turn == first.turn || t.turn == second.turn)
    );
}

// TALK-N10. The private post can inherit a band only from its visible anchor.
#[test]
fn private_thread_posts_land_and_stay_isolated_from_non_members_and_vault_wide_reads() {
    let (mut lab, [a, b, c]) = child_room("the room", ["member-a", "member-b", "member-c"]);
    let auditor = vault_reader(&mut lab);
    let room = lab.room.id;
    let public = |at, text| PostArgs {
        level: Some(level::PUBLIC),
        ..turn(at, text)
    };
    let anchor = lab
        .post_with(
            Some(a.key),
            verbs::TURN_POST,
            &public(lab.to(&[]), "public anchor"),
        )
        .turn;
    lab.vault.machine.later(1_000);
    let restricted_trunk = lab.post_with(
        Some(a.key),
        verbs::TURN_POST,
        &restricted(lab.to(&[]), "restricted trunk secret"),
    );
    let restricted_msg = restricted_trunk.messages[0];
    let trunk = lab
        .read_turn(Some(a.key), restricted_trunk.turn)
        .turn
        .unwrap();
    assert_eq!(trunk.messages[0].message, restricted_msg);
    lab.vault.machine.later(1_000);
    let late = lab.vault.let_in("late-member", Some(world("home")));
    lab.join_with(late.person.0, History::FromNow);
    lab.vault.machine.later(1_000);
    let newer = lab
        .post(Some(a.key), placing(room, None), "visible to late")
        .turn;
    lab.vault.machine.later(1_000);

    let at = inside(world("home"), "private-ab");
    lab.private_thread(at, [a, b]);
    let post = |parent, text| public(reply_to(room, anchor, parent), text);
    let first: Posted = lab.done_at(
        at,
        Some(b.key),
        verbs::TURN_POST,
        &post(anchor, "private first"),
    );
    lab.vault.machine.later(1_000);
    let second: Posted = lab.done_at(
        at,
        Some(a.key),
        verbs::TURN_POST,
        &post(first.turn, "private second"),
    );
    let body: TurnBody = lab.rows(&TABLE_TURN)[&turn_row_key(room, first.turn)]
        .read_in_form()
        .unwrap();
    assert_eq!(body.level, level::PUBLIC);
    let trunk = [c, a].map(|writer| lab.say(Some(writer.key), "trunk after thread").turn);

    let private = [first.turn, second.turn];
    let read = |turn| ReadTurnArgs { room, turn };
    for who in [a, b] {
        let key = Some(who.key);
        let page = two(&mut lab, at, key, RoomOrder::OldestFirst, None);
        assert_eq!(texts(&page), ["private first", "private second"]);
        assert!(page.head.is_none());
        let args = ReadThreadArgs {
            rows: Some(10),
            ..thread_args(room, anchor)
        };
        let thread: ThreadPage = lab.done_at(at, key, verbs::READ_THREAD, &args);
        assert_eq!(turn_ids(&thread.turns), private);
        for id in private {
            let shown: TurnRead = lab.done_at(at, key, verbs::READ_TURN, &read(id));
            assert_eq!(shown.turn.unwrap().turn, id);
            let row: Option<SeenRow> = lab.done_at(at, key, READ_ROW, &turn_row_key(room, id));
            assert!(row.is_some());
        }
    }
    let memory = |lab: &mut Lab, who: LetIn, key: &RowKey| {
        done(lab.call_at(at, Some(who.key), READ_ROW, key), &READ_ROW).0
    };
    let absent = memory(&mut lab, auditor, &turn_row_key(room, id("no-such-turn")));
    assert_eq!(decode::<Option<SeenRow>>(&absent), None);
    for outsider in [c, auditor] {
        for post in [&first, &second] {
            for key in [
                turn_row_key(room, post.turn),
                message_row_key(room, post.turn, post.messages[0]),
            ] {
                assert_eq!(
                    memory(&mut lab, outsider, &key),
                    absent,
                    "private row {key:?}"
                );
            }
        }
        let key = Some(outsider.key);
        let page = two(&mut lab, at, key, RoomOrder::OldestFirst, None);
        assert!(page.turns.is_empty() && page.head.is_none());
        for turn in private {
            assert_eq!(
                word(lab.call_at(at, key, verbs::READ_TURN, &read(turn))),
                words::NOT_IN_ROOM
            );
        }
    }
    let visible = turn_ids(&lab.page(Some(c.key)).turns);
    assert!(trunk.iter().all(|t| visible.contains(t)));
    assert!(private.iter().all(|t| !visible.contains(t)));

    let at = inside(world("home"), "private-late");
    lab.private_thread(at, [late]);
    let off = |root| turn(reply_to(room, root, root), "reply");
    let mut quote = off(newer);
    quote.parts[0].quote = Some(QuoteArgs {
        message: restricted_msg,
        start: 0,
        end: 5,
    });
    let key = Some(late.key);
    for (post, reason) in [
        (off(anchor), words::LINK_REFUSED),
        (quote, words::QUOTE_REFUSED),
    ] {
        assert_eq!(word(lab.call_at(at, key, verbs::TURN_POST, &post)), reason);
    }
    assert!(
        two(&mut lab, at, key, RoomOrder::OldestFirst, None)
            .turns
            .is_empty()
    );
}

#[test]
fn private_thread_post_refuses_non_member_and_foreign_anchor() {
    let (mut lab, [a, b, c]) = child_room("the room", ["member-a", "member-b", "member-c"]);
    let room = lab.room;
    let outsider = lab.vault.let_in("outsider", Some(world("home")));
    let root = lab.say(Some(a.key), "trunk").turn;
    let other = lab.make_room(inside(world("home"), "other room"));
    lab.enter(other);
    lab.join(a);
    lab.join(b);
    let foreign = lab.say(Some(a.key), "foreign").turn;
    lab.enter(room);

    let at = inside(world("home"), "private-room1-ab");
    let thread = lab.private_thread(at, [a, b]);
    let post = |room: Room, anchor, head| turn(reply_to(room.id, anchor, head), "reply");
    let refusal = |lab: &mut Lab, who: LetIn, args| {
        word(lab.call_at(at, Some(who.key), verbs::TURN_POST, &args))
    };
    for (who, target, anchor, reason) in [
        (c, room, root, words::NOT_IN_ROOM),
        (outsider, room, root, words::NOT_IN_ROOM),
        (b, room, foreign, words::LINK_REFUSED),
        (b, other, foreign, words::NOT_IN_ROOM),
    ] {
        assert_eq!(refusal(&mut lab, who, post(target, anchor, anchor)), reason);
    }
    assert!(
        two(&mut lab, at, Some(b.key), RoomOrder::OldestFirst, None)
            .turns
            .is_empty()
    );
    let landed: Posted = lab.done_at(at, Some(b.key), verbs::TURN_POST, &post(room, root, root));
    let nested = post(room, landed.turn, landed.turn);
    assert_eq!(refusal(&mut lab, b, nested), words::SHAPE_REFUSED);
    let remove = ThreadMember {
        thread,
        who: b.person.0,
    };
    lab.owner_placed(REMOVE_FROM_THREAD, at, &remove);
    assert_eq!(
        refusal(&mut lab, b, post(room, root, landed.turn)),
        words::NOT_IN_ROOM
    );
}

// TALK-N10 item 7. A missing roster leaves private rows visible only to the Owner.
#[test]
fn private_thread_turn_arriving_before_roster_stays_owner_only_then_opens_to_members() {
    let (mut lab, [a, b, c]) = child_room("the room", ["member-a", "member-b", "member-c"]);
    let owner = lab.vault.let_in_owner("owner-on-both-machines");
    let auditor = vault_reader(&mut lab);
    let room = lab.room.id;
    let anchor = lab.say(Some(a.key), "shared trunk anchor").turn;
    let mut second = lab.vault.pair_a_second_machine();
    lab.vault.give_a_full_copy(&mut second);
    second.reopen();
    lab.vault.machine.later(1_000);
    let at = inside(world("home"), "private-two-machines");
    let thread = lab.private_thread(at, [a, b]);
    let text = ["arrives before roster", "second before roster"];
    let post = |parent, n: usize| turn(reply_to(room, anchor, parent), text[n]);
    let first: Posted = lab.done_at(at, Some(b.key), verbs::TURN_POST, &post(anchor, 0));
    lab.vault.machine.later(1_000);
    let next: Posted = lab.done_at(at, Some(a.key), verbs::TURN_POST, &post(first.turn, 1));
    lab.vault.deliver_rows_before_acts(&mut second);

    let roster = Name::new("scope.thread");
    let turns = [first.turn, next.turn].map(|turn| turn_row_key(room, turn));
    let before = second.host().gate().store_snapshot();
    assert!(before.scan(&roster, b"").is_empty());
    assert!(turns.iter().all(|key| before.get(key).is_some()));

    let call = |v: &mut Vault, who: LetIn, verb: Name, args| {
        let frame = ActInput {
            args,
            ..ActInput::default()
        };
        done(v.call(Some(who.key), verb.clone(), frame, at), &verb).0
    };
    let absent = call(
        &mut second,
        auditor,
        READ_ROW,
        raw(&turn_row_key(room, id("absent"))),
    );
    assert_eq!(decode::<Option<SeenRow>>(&absent), None);
    let args = ReadRoomArgs {
        rows: Some(10),
        order: Some(RoomOrder::OldestFirst),
        ..room_args(room)
    };
    for folded in [false, true] {
        if folded {
            lab.vault.exchange_with(&mut second);
            let snapshot = second.host().gate().store_snapshot();
            assert!(
                snapshot
                    .get(&RowKey::by_id(roster.clone(), thread))
                    .is_some()
            );
        }
        for (who, visible) in [
            (owner, true),
            (a, folded),
            (b, folded),
            (c, false),
            (auditor, false),
        ] {
            for key in &turns {
                let row = call(&mut second, who, READ_ROW, raw(key));
                if visible {
                    assert!(decode::<Option<SeenRow>>(&row).is_some());
                } else {
                    assert_eq!(row, absent, "reader {:?}, folded={folded}", who.person);
                }
            }
            let page: RoomPage = decode(&call(&mut second, who, verbs::READ_ROOM, raw(&args)));
            if visible {
                assert_eq!(texts(&page), text);
            } else {
                assert!(page.turns.is_empty() && page.head.is_none());
            }
        }
    }
}

// Replication can deliver a room marker before the by-place index.
#[test]
fn private_thread_reads_preserve_links_in_indexed_room_and_when_place_marker_absent() {
    let (mut lab, [a, b]) = child_room("the room", ["link-member-a", "link-member-b"]);
    let room = lab.room;
    let anchor = lab.say(Some(a.key), "indexed trunk anchor").turn;
    assert!(!lab.rows(&kinds::ROOM_INDEX).is_empty());
    let at = inside(world("home"), "private-links-indexed");
    lab.private_thread(at, [a, b]);
    let pair = |head| {
        multipart(
            reply_to(room.id, anchor, head),
            &["first part", "second part"],
        )
    };
    let first: Posted = lab.done_at(at, Some(a.key), verbs::TURN_POST, &pair(anchor));
    assert_eq!(first.messages.len(), 2);
    lab.vault.machine.later(1_000);
    let people = [a.person.0, b.person.0];
    let (rows, ask, message) = said_at(
        &lab,
        at,
        people,
        &first,
        anchor,
        None,
        "please answer this ask",
    );
    lab.plant_at(at, rows);
    lab.vault.machine.later(1_000);

    let quote = QuoteArgs {
        message,
        start: 0,
        end: 6,
    };
    let mut args = pair(ask);
    args.placing.answers = Some(message);
    args.placing.started_session = Some(first.session);
    args.parts[0].quote = Some(quote);
    let key = Some(b.key);
    let reply: Posted = lab.done_at(at, key, verbs::TURN_POST, &args);
    assert_eq!(reply.messages.len(), 2);
    let page_args = |room| ReadRoomArgs {
        rows: Some(10),
        order: Some(RoomOrder::OldestFirst),
        ..room_args(room)
    };
    let page: RoomPage = lab.done_at(at, key, verbs::READ_ROOM, &page_args(room.id));
    let thread_args = ReadThreadArgs {
        rows: Some(10),
        ..thread_args(room.id, anchor)
    };
    let thread: ThreadPage = lab.done_at(at, key, verbs::READ_THREAD, &thread_args);
    for posted in [&first, &reply] {
        let turn = posted.turn;
        let seen = page.turns.iter().find(|t| t.turn == turn).unwrap();
        let args = ReadTurnArgs {
            room: room.id,
            turn,
        };
        let one: TurnRead = lab.done_at(at, key, verbs::READ_TURN, &args);
        assert_eq!(one.turn.as_ref(), Some(seen));
        assert_eq!(thread.turns.iter().find(|t| t.turn == turn), Some(seen));
        assert_eq!(seen.messages.len(), 2);
        assert_eq!(seen.messages[1].row.parent, Some(posted.messages[0]));
        if turn == reply.turn {
            assert_eq!(seen.row.answers, Some(message));
            assert_eq!(
                seen.answered,
                Some(AnsweredLink {
                    message,
                    turn: ask,
                    author: a.person.0
                })
            );
            assert_eq!(seen.row.started_session, Some(first.session));
            assert_eq!(seen.messages[0].row.quote, Some(quote));
            assert_eq!(seen.messages[0].row.answers, Some(message));
            let args = ReadRepliesArgs {
                rows: Some(10),
                ..replies_args(room.id, ask)
            };
            let replies: RepliesPage = lab.done_at(at, key, verbs::READ_REPLIES, &args);
            assert_eq!(replies.replies, std::slice::from_ref(seen));
        }
    }

    let room = lab.make_room(inside(world("home"), "marker-only-room"));
    lab.enter(room);
    lab.join(a);
    lab.join(b);
    pack_talk::writes_room_index(false);
    let root = lab.say(Some(a.key), "unindexed trunk").turn;
    let at = inside(world("home"), "private-marker-only");
    lab.private_thread(at, [a, b]);
    let args = turn(
        reply_to(room.id, root, root),
        "visible without place marker",
    );
    let post: Posted = lab.done_at(at, key, verbs::TURN_POST, &args);
    pack_talk::writes_room_index(true);
    let marker = under(kinds::ROOM_INDEX, room.id, "/index");
    let by_place = under(kinds::ROOM_BY_PLACE, room.id, "/by_place");
    lab.plant_room_marker(room);
    assert!(lab.rows(&kinds::ROOM_INDEX).contains_key(&marker));
    assert!(!lab.rows(&kinds::ROOM_BY_PLACE).contains_key(&by_place));
    let page: RoomPage = lab.done_at(at, Some(a.key), verbs::READ_ROOM, &page_args(room.id));
    assert_eq!(turn_ids(&page.turns), [post.turn]);
}

#[test]
fn stamping_a_repeat_author_checks_the_turn_without_reading_its_messages() {
    use pack_talk::kept_forms::TurnKept;

    let mut lab = Lab::open();
    let writer = Some(lab.person("writer").key);
    let room = lab.room.id;
    let root = lab.say(None, "topic").turn;
    let reply = |head| reply_to(room, root, head);
    let older = lab.post(None, reply(root), "same author as the root");
    let head = lab.post(writer, reply(older.turn), "next").turn;
    let args = turn(reply(head), "following up");
    let (output, receipt) = done(lab.call(writer, verbs::TURN_POST, &args), &verbs::TURN_POST);
    let posted: Posted = decode(&output);
    let served = lab.served(&receipt);
    assert!(served.contains(&turn_row_key(room, older.turn)));
    let message = message_row_key(room, older.turn, older.messages[0]);
    assert!(!served.contains(&message));
    let body: TurnBody = lab.rows(&TABLE_TURN)[&turn_row_key(room, posted.turn)]
        .read_in_form()
        .unwrap();
    let kept: TurnKept = core_pack_api::rows::form::decode(&body.kept).unwrap();
    assert_eq!(kept.thread_participants, [lab.owner]);
}
