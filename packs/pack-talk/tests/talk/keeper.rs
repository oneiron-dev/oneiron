//! The keeper's write and the reads, in a room that Scope's verb made, through the base host and the real Gate.

use crate::laboratory::*;
use core_gate::core_body::part_a::memory::{READ_ROW, SeenRow};
use core_gate::core_body::part_a::scope::{
    ADD_TO_THREAD, History, REMOVE_FROM_THREAD, START_THREAD, ThreadAdd, ThreadMember,
};
use core_pack_api::ActInput;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::conversation::{TABLE_TURN, TurnBody};
use core_secret::KeyHandle;
use pack_talk::forms::*;
use pack_talk::kept_forms::{message_row_key, turn_row_key};
use pack_talk::{kinds, verbs, words};
use proofs_host::refused;

const BOTH: [RoomOrder; 2] = [RoomOrder::OldestFirst, RoomOrder::NewestFirst];

/// A room of the Owner's at a place of its own in the home world.
fn a_room() -> Lab {
    let mut lab = Lab::open();
    let room = lab.make_room(inside(world("home"), "the room"));
    lab.enter(room);
    lab
}

/// A person let in with read across the home world, and in the room.
fn reader(lab: &mut Lab, label: &str) -> LetIn {
    let who = lab.vault.let_in(label, Some(world("home")));
    lab.join(who);
    who
}

/// Five turns written as before the room had an index.
fn five_unindexed(lab: &mut Lab, who: Who) -> Vec<Id> {
    pack_talk::writes_room_index(false);
    let turns = (0..5).map(|n| lab.post(who, lab.to(&[]), &format!("turn {n}")).turn);
    let turns = turns.collect();
    pack_talk::writes_room_index(true);
    turns
}

/// Two turns of the room read at `at`.
fn two(lab: &mut Lab, at: Place, who: Who, order: RoomOrder, after: Option<RoomFrom>) -> RoomPage {
    let args = ReadRoomArgs {
        room: lab.room.id,
        after,
        rows: Some(2),
        order: Some(order),
        limit: None,
    };
    decode(
        &done(
            lab.call_at(at, who, verbs::READ_ROOM, &args),
            &verbs::READ_ROOM,
        )
        .0,
    )
}

fn keys(lab: &mut Lab) -> Vec<RowKey> {
    lab.stored().into_iter().map(|(key, _)| key).collect()
}

fn begin(lab: &mut Lab) -> Id {
    let args = StreamBeginArgs {
        placing: placing(lab.room.id, None),
        quote: None,
    };
    let seen: StreamSeen = lab.done(None, verbs::STREAM_BEGIN, &args);
    seen.stream
}

fn append(lab: &mut Lab, stream: Id, text: &str) {
    let text = text.into();
    let _: StreamSeen = lab.done(
        None,
        verbs::STREAM_APPEND,
        &StreamAppendArgs { stream, text },
    );
}

fn finish(lab: &mut Lab, stream: Id) -> Posted {
    let ended: StreamEnded = lab.done(None, verbs::STREAM_FINISH, &StreamEndArgs { stream });
    ended.posted.expect("the finish posts the turn")
}

#[test]
fn a_person_with_read_across_the_world_who_is_not_on_the_rooms_roster_reads_no_turn_of_it() {
    let mut lab = a_room();
    let member = reader(&mut lab, "member");
    let outsider = lab.vault.let_in("outsider", Some(world("home")));
    lab.post(None, lab.to(&[]), "for the room alone");
    assert_eq!(texts(&lab.page(Some(member.key))), ["for the room alone"]);
    let page = lab.page(Some(outsider.key));
    assert!(page.turns.is_empty() && page.head.is_none(), "{page:?}");
}

/// The finish writes the turn with every part's text and drops the stream's rows in that commit; a post that
/// `continues` a turn adds a message to it.
#[test]
fn after_a_close_and_a_reopen_a_streams_finish_writes_its_turn_drops_its_rows_and_a_post_continues_the_turn()
 {
    let mut lab = a_room();
    let stream = begin(&mut lab);
    for part in ["the first part, ", "the middle, ", "the last words"] {
        append(&mut lab, stream, part);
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

    let mut lab = a_room();
    lab.set(pack_talk::keys::TURN_PARTS_MAX, 1.into());
    let stream = begin(&mut lab);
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
        let stream = begin(lab);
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

/// While an answer once for all stands that the writer is not shown, a second is refused with a word that names no id;
/// once that answer is erased, a second lands.
#[test]
fn while_a_once_for_answer_this_act_is_not_shown_stands_a_second_is_refused_naming_no_id_and_after_its_erase_one_lands()
 {
    let mut lab = a_room();
    let [a, b] = ["member-a", "member-b"].map(|label| reader(&mut lab, label));
    let asked = lab.post(None, lab.to(&[]), "a question").turn;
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
    let shown: Vec<Id> = page.turns.iter().map(|t| t.turn).collect();
    assert_eq!(shown, [asked]);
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

/// A move of the head writes only the marks that differ, from the first turn both lines share down, and leaves the
/// line a whole write would leave. The head goes from R, A, A1 to B beside A, to A2 under A1, and back.
#[test]
fn a_head_move_writes_the_marks_from_the_turn_it_shares_with_the_head_down_and_the_line_is_the_whole_writes()
 {
    let mut lab = a_room();
    // Place after `head`, not after the head the laboratory remembers.
    let mut after =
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

/// Turns of another machine carry the head on and leave no mark here: the next move writes the whole line to its new
/// head, above the turn the two ends share as well.
#[test]
fn a_head_move_after_another_machines_turns_carried_the_head_writes_the_line_whole() {
    let mut lab = a_room();
    let member = Some(reader(&mut lab, "member").key);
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
        let frame = ActInput {
            place: Some(place),
            args: raw(&args),
            ..ActInput::default()
        };
        let posted = done(
            second.call(member, verbs::TURN_POST, frame, place),
            &verbs::TURN_POST,
        );
        there.push(decode::<Posted>(&posted.0).turn);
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

/// A move by one who is not shown a turn of the line leaves the mark under it as it stood, and the line is owed: the
/// next move of one who is shown it writes the line whole and puts that mark right.
#[test]
fn a_head_move_pays_the_mark_an_earlier_move_left_owed_under_a_turn_its_mover_is_not_shown() {
    let mut lab = a_room();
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

/// A stream's begin reads no turn, so one begun with no head goes on from the room's head at its finish.
#[test]
fn a_stream_begun_with_no_head_in_a_room_with_a_shown_head_is_posted_on_that_head_at_its_finish() {
    let mut lab = a_room();
    let head = lab.post(None, lab.to(&[]), "a").turn;
    let stream = begin(&mut lab);
    append(&mut lab, stream, "words with no head named");
    let posted = finish(&mut lab, stream);
    assert!(
        posted.head_moved && posted.head == Some(posted.turn),
        "{posted:?}"
    );
    let row = &lab.rows(&kinds::TURN)[&turn_row_key(lab.room.id, posted.turn)];
    let stored: TurnBody = row.read_in_form().unwrap();
    assert_eq!(stored.follows.map(|turn| turn.0), Some(head));
}

/// A request to make a reply again or to go on with it is the open ask of the reply's author until that is done; a
/// reply made again before the request does not close it.
#[test]
fn a_request_to_make_again_or_go_on_is_an_open_ask_of_the_replys_author_until_the_reply_is_made_again_or_gone_on_with()
 {
    let mut lab = a_room();
    let member = Some(reader(&mut lab, "member").key);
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
    let asked = lab.post(None, lab.to(&[]), "a question").turn;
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

/// A room written before the index is read whole; its next post completes its index by adding rows alone, and the same
/// pages are read by it.
#[test]
fn a_room_written_before_the_index_reads_the_same_pages_in_both_orders_and_its_next_post_completes_the_index()
 {
    let mut lab = a_room();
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
    lab.post(None, lab.to(&[]), "turn 5");
    // Three rows a turn and one a message under the first marker; one for each turn that follows one under the
    // marker of threads and parents; and the marker of asks and answers, which has none here.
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

/// At a private thread's place its two members post and read their thread's turns (and never the
/// trunk's), before the room's index and by the index by place after it; the third member reads the
/// trunk and no thread turn.
#[test]
fn a_private_threads_place_is_read_by_the_index_by_place_before_and_after_the_index_and_the_third_member_reads_no_thread_turn()
 {
    let mut lab = a_room();
    let [a, b, c] = ["member-a", "member-b", "member-c"].map(|label| reader(&mut lab, label));
    let mut turns = five_unindexed(&mut lab, Some(a.key));
    let (room, at) = (lab.room, inside(world("home"), "between a and b"));
    let thread: Id = decode(&lab.owner_placed(START_THREAD, at, &room.id));
    for who in [a.person.0, b.person.0] {
        let history = History::Full;
        lab.owner_placed(
            ADD_TO_THREAD,
            at,
            &ThreadAdd {
                thread,
                who,
                history,
            },
        );
    }
    let first_placing = TurnPlacing {
        thread: Some(turns[0]),
        ..placing(lab.room.id, Some(turns[0]))
    };
    let first: Posted = decode(
        &done(
            lab.call_at(
                at,
                Some(b.key),
                verbs::TURN_POST,
                &turn(first_placing, "for a and b"),
            ),
            &verbs::TURN_POST,
        )
        .0,
    );
    lab.vault.machine.later(1_000);
    let second_placing = TurnPlacing {
        thread: Some(turns[0]),
        ..placing(lab.room.id, Some(first.turn))
    };
    let second: Posted = decode(
        &done(
            lab.call_at(
                at,
                Some(a.key),
                verbs::TURN_POST,
                &turn(second_placing, "second in thread"),
            ),
            &verbs::TURN_POST,
        )
        .0,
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
    turns.push(lab.post(Some(c.key), lab.to(&[]), "turn 5").turn);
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
    assert_eq!(
        whole.turns.iter().map(|t| t.turn).collect::<Vec<_>>(),
        turns
    );
    assert!(
        !whole
            .turns
            .iter()
            .any(|t| t.turn == first.turn || t.turn == second.turn)
    );
}

/// TALK-N10 items 1, 2, 3: private thread posts (first off anchor, second off first) land cleanly;
/// thread members read both turns while a non-member room member and a vault-wide reader (not
/// Owner) get the exact absent-row answer; and the post reads ONLY the anchor turn (nothing extra
/// from the room is read or exposed, including when a poster lacks sight of the anchor).
#[test]
fn private_thread_posts_land_and_stay_isolated_from_non_members_and_vault_wide_reads() {
    let mut lab = a_room();
    let [a, b, c] = ["member-a", "member-b", "member-c"].map(|label| reader(&mut lab, label));
    let auditor = lab.vault.let_in("vault-wide-reader", None);
    lab.vault.give(
        Holder::person(auditor.person),
        None,
        &[Name::new("memory.read"), verbs::READ_ROOM, verbs::READ_TURN],
        Reach::Vault,
    );

    // Anchor turn stamped PUBLIC, followed by a RESTRICTED trunk turn that the private thread post
    // must never read (and therefore must never lift the thread turn's band to RESTRICTED).
    let anchor = lab
        .post_with(
            Some(a.key),
            verbs::TURN_POST,
            &PostArgs {
                level: Some(level::PUBLIC),
                ..turn(lab.to(&[]), "public anchor")
            },
        )
        .turn;
    lab.vault.machine.later(1_000);
    let restricted_trunk = lab
        .post_with(
            Some(a.key),
            verbs::TURN_POST,
            &restricted(lab.to(&[]), "restricted trunk secret"),
        )
        .turn;
    let restricted_msg = lab
        .page(Some(a.key))
        .turns
        .into_iter()
        .find(|t| t.turn == restricted_trunk)
        .unwrap()
        .messages[0]
        .message;
    lab.vault.machine.later(1_000);

    // Late joiner enters the room with History::FromNow AFTER `anchor` and `restricted_trunk`.
    let late = lab.vault.let_in("late-member", Some(world("home")));
    lab.join_with(late.person.0, History::FromNow);
    lab.vault.machine.later(1_000);
    let newer_anchor = lab
        .post(Some(a.key), placing(lab.room.id, None), "visible to late")
        .turn;
    lab.vault.machine.later(1_000);

    let (room, at) = (lab.room, inside(world("home"), "private-ab"));
    let thread: Id = decode(&lab.owner_placed(START_THREAD, at, &room.id));
    for who in [a.person.0, b.person.0] {
        lab.owner_placed(
            ADD_TO_THREAD,
            at,
            &ThreadAdd {
                thread,
                who,
                history: History::Full,
            },
        );
    }

    // Item 1: first post off anchor, second post off first.
    let first: Posted = decode(
        &done(
            lab.call_at(
                at,
                Some(b.key),
                verbs::TURN_POST,
                &PostArgs {
                    level: Some(level::PUBLIC),
                    ..turn(
                        TurnPlacing {
                            thread: Some(anchor),
                            ..placing(lab.room.id, Some(anchor))
                        },
                        "private first",
                    )
                },
            ),
            &verbs::TURN_POST,
        )
        .0,
    );
    lab.vault.machine.later(1_000);
    let second: Posted = decode(
        &done(
            lab.call_at(
                at,
                Some(a.key),
                verbs::TURN_POST,
                &PostArgs {
                    level: Some(level::PUBLIC),
                    ..turn(
                        TurnPlacing {
                            thread: Some(anchor),
                            ..placing(lab.room.id, Some(first.turn))
                        },
                        "private second",
                    )
                },
            ),
            &verbs::TURN_POST,
        )
        .0,
    );

    // Item 3 (minimal sight): first private thread post read ONLY the PUBLIC anchor turn — never
    // `restricted_trunk` (RESTRICTED) and never `talk.head` / room markers (SENSITIVE).
    let first_stored: TurnBody = lab.rows(&TABLE_TURN)[&turn_row_key(room.id, first.turn)]
        .read_in_form()
        .expect("stored thread turn");
    assert_eq!(
        first_stored.level,
        level::PUBLIC,
        "thread post off PUBLIC anchor must not read RESTRICTED trunk turns or plain room rows"
    );

    // Trunk posts by both a non-member (c) and a thread member (a) still land cleanly afterwards.
    let trunk_by_c = lab
        .post(Some(c.key), lab.to(&[]), "trunk after thread by c")
        .turn;
    let trunk_by_a = lab
        .post(Some(a.key), lab.to(&[]), "trunk after thread by a")
        .turn;

    // Item 2: thread members read both turns via Talk and Memory; room non-member (c) and
    // vault-wide reader (auditor, not Owner) get the exact absent-row answer.
    for member in [a, b] {
        let page = two(&mut lab, at, Some(member.key), RoomOrder::OldestFirst, None);
        assert_eq!(texts(&page), ["private first", "private second"]);
        assert!(page.head.is_none());
        let tp: ThreadPage = decode(
            &done(
                lab.call_at(
                    at,
                    Some(member.key),
                    verbs::READ_THREAD,
                    &ReadThreadArgs {
                        room: room.id,
                        thread: anchor,
                        after: None,
                        rows: Some(10),
                    },
                ),
                &verbs::READ_THREAD,
            )
            .0,
        );
        assert_eq!(
            tp.turns.iter().map(|t| t.turn).collect::<Vec<_>>(),
            [first.turn, second.turn]
        );
        for tid in [first.turn, second.turn] {
            let tr: TurnRead = decode(
                &done(
                    lab.call_at(
                        at,
                        Some(member.key),
                        verbs::READ_TURN,
                        &ReadTurnArgs {
                            room: room.id,
                            turn: tid,
                        },
                    ),
                    &verbs::READ_TURN,
                )
                .0,
            );
            assert_eq!(tr.turn.map(|t| t.turn), Some(tid));
            let row: Option<SeenRow> = decode(
                &done(
                    lab.call_at(at, Some(member.key), READ_ROW, &turn_row_key(room.id, tid)),
                    &READ_ROW,
                )
                .0,
            );
            assert!(
                row.is_some(),
                "thread member reads turn via memory.read_row"
            );
        }
    }

    let absent_key = turn_row_key(room.id, id("no-such-turn"));
    let absent_bytes = done(
        lab.call_at(at, Some(auditor.key), READ_ROW, &absent_key),
        &READ_ROW,
    )
    .0;
    assert_eq!(decode::<Option<SeenRow>>(&absent_bytes), None);

    for (label, outsider) in [("room non-member", c), ("vault-wide reader", auditor)] {
        for key in [
            turn_row_key(room.id, first.turn),
            turn_row_key(room.id, second.turn),
            message_row_key(room.id, first.turn, first.messages[0]),
            message_row_key(room.id, second.turn, second.messages[0]),
        ] {
            let bytes = done(
                lab.call_at(at, Some(outsider.key), READ_ROW, &key),
                &READ_ROW,
            )
            .0;
            assert_eq!(
                bytes, absent_bytes,
                "{label} must get exact absent-row bytes for {key:?}"
            );
        }
        let page = two(
            &mut lab,
            at,
            Some(outsider.key),
            RoomOrder::OldestFirst,
            None,
        );
        assert!(
            page.turns.is_empty() && page.head.is_none(),
            "{label} reads empty room page at thread place: {page:?}"
        );
        let ans = lab.call_at(
            at,
            Some(outsider.key),
            verbs::READ_TURN,
            &ReadTurnArgs {
                room: room.id,
                turn: first.turn,
            },
        );
        assert_eq!(
            word(ans),
            words::NOT_IN_ROOM,
            "{label} refused READ_TURN at thread place"
        );
    }

    // Room trunk page for c contains trunk turns only, never private thread turns.
    let trunk_ids: Vec<Id> = lab.page(Some(c.key)).turns.iter().map(|t| t.turn).collect();
    assert!(trunk_ids.contains(&trunk_by_c) && trunk_ids.contains(&trunk_by_a));
    assert!(!trunk_ids.contains(&first.turn) && !trunk_ids.contains(&second.turn));

    // Item 3 (partial history / non-anchor protection): `late` cannot read `anchor`, so posting
    // off `anchor` in a thread where `late` is a member is refused LINK_REFUSED and writes nothing;
    // trying to quote a non-anchor trunk message in a post off `newer_anchor` is also refused.
    let late_at = inside(world("home"), "private-late");
    let late_thread: Id = decode(&lab.owner_placed(START_THREAD, late_at, &room.id));
    lab.owner_placed(
        ADD_TO_THREAD,
        late_at,
        &ThreadAdd {
            thread: late_thread,
            who: late.person.0,
            history: History::Full,
        },
    );
    let unseen_anchor_ans = lab.call_at(
        late_at,
        Some(late.key),
        verbs::TURN_POST,
        &turn(
            TurnPlacing {
                thread: Some(anchor),
                ..placing(lab.room.id, Some(anchor))
            },
            "trying to see old anchor",
        ),
    );
    assert_eq!(word(unseen_anchor_ans), words::LINK_REFUSED);

    let quote_trunk = PostArgs {
        placing: TurnPlacing {
            thread: Some(newer_anchor),
            ..placing(lab.room.id, Some(newer_anchor))
        },
        parts: vec![PartArgs {
            text: "quoting non-anchor".into(),
            quote: Some(QuoteArgs {
                message: restricted_msg,
                start: 0,
                end: 5,
            }),
        }],
        end: End::Complete,
        level: None,
    };
    let quote_ans = lab.call_at(late_at, Some(late.key), verbs::TURN_POST, &quote_trunk);
    assert_eq!(word(quote_ans), words::QUOTE_REFUSED);
    assert!(
        two(
            &mut lab,
            late_at,
            Some(late.key),
            RoomOrder::OldestFirst,
            None
        )
        .turns
        .is_empty()
    );
}

/// TALK-N10 item 4: a post by somebody not in the private thread (room non-member, vault outsider,
/// or removed thread member) is refused; and a post off an anchor that does not stand in this
/// thread's room (either under this room's id or naming the foreign room's id) or off a non-trunk
/// turn is refused.
#[test]
fn private_thread_post_refuses_non_member_and_foreign_anchor() {
    let mut lab = a_room();
    let room1 = lab.room;
    let [a, b, c] = ["member-a", "member-b", "member-c"].map(|label| reader(&mut lab, label));
    let outsider = lab.vault.let_in("outsider", Some(world("home")));
    let r1_anchor = lab.post(Some(a.key), lab.to(&[]), "room 1 trunk").turn;

    // A second room in the same world where `a` and `b` are ALSO members.
    let room2 = lab.make_room(inside(world("home"), "other room"));
    lab.enter(room2);
    lab.join(a);
    lab.join(b);
    let r2_anchor = lab.post(Some(a.key), lab.to(&[]), "room 2 trunk").turn;
    lab.enter(room1);

    let at = inside(world("home"), "private-room1-ab");
    let thread: Id = decode(&lab.owner_placed(START_THREAD, at, &room1.id));
    for who in [a.person.0, b.person.0] {
        lab.owner_placed(
            ADD_TO_THREAD,
            at,
            &ThreadAdd {
                thread,
                who,
                history: History::Full,
            },
        );
    }

    let valid_placing = TurnPlacing {
        thread: Some(r1_anchor),
        ..placing(room1.id, Some(r1_anchor))
    };

    // 1. Room member NOT in the private thread is refused.
    let by_c = lab.call_at(
        at,
        Some(c.key),
        verbs::TURN_POST,
        &turn(valid_placing.clone(), "c intrusion"),
    );
    assert_eq!(word(by_c), words::NOT_IN_ROOM);

    // 2. Outsider (not in room, not in thread) is refused.
    let by_outsider = lab.call_at(
        at,
        Some(outsider.key),
        verbs::TURN_POST,
        &turn(valid_placing.clone(), "outsider intrusion"),
    );
    assert_eq!(word(by_outsider), words::NOT_IN_ROOM);

    // 3. Foreign anchor under room1's id is refused (does not stand in room1).
    let foreign_under_r1 = lab.call_at(
        at,
        Some(b.key),
        verbs::TURN_POST,
        &turn(
            TurnPlacing {
                thread: Some(r2_anchor),
                ..placing(room1.id, Some(r2_anchor))
            },
            "foreign anchor in r1",
        ),
    );
    assert_eq!(word(foreign_under_r1), words::LINK_REFUSED);

    // 4. Foreign anchor naming room2's id at room1's thread place is refused (thread hangs in room1).
    let foreign_naming_r2 = lab.call_at(
        at,
        Some(b.key),
        verbs::TURN_POST,
        &turn(
            TurnPlacing {
                thread: Some(r2_anchor),
                ..placing(room2.id, Some(r2_anchor))
            },
            "foreign room at r1 thread",
        ),
    );
    assert_eq!(word(foreign_naming_r2), words::NOT_IN_ROOM);

    // Verify nothing landed from any refused post, then land one valid post by b.
    assert!(
        two(&mut lab, at, Some(b.key), RoomOrder::OldestFirst, None)
            .turns
            .is_empty()
    );
    let landed: Posted = decode(
        &done(
            lab.call_at(
                at,
                Some(b.key),
                verbs::TURN_POST,
                &turn(valid_placing.clone(), "valid thread post"),
            ),
            &verbs::TURN_POST,
        )
        .0,
    );

    // 5. Threading off a non-trunk turn (the thread turn itself) is refused.
    let off_thread = lab.call_at(
        at,
        Some(b.key),
        verbs::TURN_POST,
        &turn(
            TurnPlacing {
                thread: Some(landed.turn),
                ..placing(room1.id, Some(landed.turn))
            },
            "off non-trunk",
        ),
    );
    assert_eq!(word(off_thread), words::SHAPE_REFUSED);

    // 6. Once removed from the thread, b can no longer post in it.
    lab.owner_placed(
        REMOVE_FROM_THREAD,
        at,
        &ThreadMember {
            thread,
            who: b.person.0,
        },
    );
    let after_removal = lab.call_at(
        at,
        Some(b.key),
        verbs::TURN_POST,
        &turn(
            TurnPlacing {
                thread: Some(r1_anchor),
                ..placing(room1.id, Some(landed.turn))
            },
            "after removal",
        ),
    );
    assert_eq!(word(after_removal), words::NOT_IN_ROOM);
}

/// TALK-N10 item 7: a private thread turn that arrives on a second machine before the thread's
/// roster is folded is given to the Owner alone (members, non-members and vault-wide readers get
/// absent); once the thread's roster arrives and folds, the thread's members read it while
/// non-members and vault-wide readers still get absent.
#[test]
fn private_thread_turn_arriving_before_roster_stays_owner_only_then_opens_to_members() {
    let mut lab = a_room();
    let [a, b, c] = ["member-a", "member-b", "member-c"].map(|label| reader(&mut lab, label));
    let owner2 = lab.vault.let_in_owner("owner-on-both-machines");
    let auditor = lab.vault.let_in("vault-wide-reader", None);
    lab.vault.give(
        Holder::person(auditor.person),
        None,
        &[Name::new("memory.read"), verbs::READ_ROOM, verbs::READ_TURN],
        Reach::Vault,
    );
    let anchor = lab
        .post(Some(a.key), lab.to(&[]), "shared trunk anchor")
        .turn;

    // Pair Machine 2 with a full copy holding the room, people, grants, and trunk anchor — BEFORE
    // the private thread exists on Machine 1.
    let mut second = lab.vault.pair_a_second_machine();
    lab.vault.give_a_full_copy(&mut second);
    second.reopen();
    lab.vault.machine.later(1_000);

    // Create the private thread and post two turns on Machine 1 only.
    let (room, at) = (lab.room, inside(world("home"), "private-two-machines"));
    let thread: Id = decode(&lab.owner_placed(START_THREAD, at, &room.id));
    for who in [a.person.0, b.person.0] {
        lab.owner_placed(
            ADD_TO_THREAD,
            at,
            &ThreadAdd {
                thread,
                who,
                history: History::Full,
            },
        );
    }
    let first: Posted = decode(
        &done(
            lab.call_at(
                at,
                Some(b.key),
                verbs::TURN_POST,
                &turn(
                    TurnPlacing {
                        thread: Some(anchor),
                        ..placing(lab.room.id, Some(anchor))
                    },
                    "arrives before roster",
                ),
            ),
            &verbs::TURN_POST,
        )
        .0,
    );
    lab.vault.machine.later(1_000);
    let second_turn: Posted = decode(
        &done(
            lab.call_at(
                at,
                Some(a.key),
                verbs::TURN_POST,
                &turn(
                    TurnPlacing {
                        thread: Some(anchor),
                        ..placing(lab.room.id, Some(first.turn))
                    },
                    "second before roster",
                ),
            ),
            &verbs::TURN_POST,
        )
        .0,
    );

    // Deliver content rows to Machine 2 BEFORE the signed acts that fold the private thread roster.
    lab.vault.deliver_rows_before_acts(&mut second);
    let snap_before = second.host().gate().store_snapshot();
    assert!(
        snap_before.scan(&Name::new("scope.thread"), b"").is_empty(),
        "private thread roster has not folded on Machine 2 yet"
    );
    assert!(
        snap_before
            .get(&turn_row_key(room.id, first.turn))
            .is_some()
            && snap_before
                .get(&turn_row_key(room.id, second_turn.turn))
                .is_some(),
        "both private thread turns have arrived in Machine 2's store"
    );

    let read_row_on_second = |v: &mut Vault, who: KeyHandle, key: &RowKey| -> Vec<u8> {
        let frame = ActInput {
            args: raw(key),
            ..ActInput::default()
        };
        done(v.call(Some(who), READ_ROW, frame, at), &READ_ROW).0
    };
    let read_room_on_second = |v: &mut Vault, who: KeyHandle| -> RoomPage {
        let args = ReadRoomArgs {
            room: room.id,
            after: None,
            rows: Some(10),
            order: Some(RoomOrder::OldestFirst),
            limit: None,
        };
        let frame = ActInput {
            args: raw(&args),
            ..ActInput::default()
        };
        decode(
            &done(
                v.call(Some(who), verbs::READ_ROOM, frame, at),
                &verbs::READ_ROOM,
            )
            .0,
        )
    };

    let absent_bytes = read_row_on_second(
        &mut second,
        auditor.key,
        &turn_row_key(room.id, id("absent")),
    );
    assert_eq!(decode::<Option<SeenRow>>(&absent_bytes), None);

    // BEFORE roster folds: Owner reads both turns; thread members, non-member c, and vault-wide
    // auditor ALL get the absent-row answer (Owner-only rule).
    for tid in [first.turn, second_turn.turn] {
        let key = turn_row_key(room.id, tid);
        let owner_seen: Option<SeenRow> =
            decode(&read_row_on_second(&mut second, owner2.key, &key));
        assert!(
            owner_seen.is_some(),
            "Owner reads thread turn before roster folds"
        );
        for (label, who) in [
            ("thread member a", a),
            ("thread member b", b),
            ("room non-member c", c),
            ("vault-wide auditor", auditor),
        ] {
            assert_eq!(
                read_row_on_second(&mut second, who.key, &key),
                absent_bytes,
                "{label} must get absent before thread roster folds"
            );
        }
    }
    assert_eq!(
        texts(&read_room_on_second(&mut second, owner2.key)),
        ["arrives before roster", "second before roster"]
    );
    for who in [a, b, c, auditor] {
        let page = read_room_on_second(&mut second, who.key);
        assert!(page.turns.is_empty() && page.head.is_none(), "{page:?}");
    }

    // Now exchange normally so Machine 2 receives and folds the signed thread roster acts.
    lab.vault.exchange_with(&mut second);
    let snap_after = second.host().gate().store_snapshot();
    assert!(
        snap_after
            .get(&RowKey::by_id(Name::new("scope.thread"), thread))
            .is_some(),
        "private thread roster is now folded on Machine 2"
    );

    // AFTER roster folds: thread members a and b (and Owner) read both turns; non-member c and
    // vault-wide auditor STILL get the exact absent-row answer.
    for who in [a, b, owner2] {
        assert_eq!(
            texts(&read_room_on_second(&mut second, who.key)),
            ["arrives before roster", "second before roster"]
        );
        for tid in [first.turn, second_turn.turn] {
            let key = turn_row_key(room.id, tid);
            let seen: Option<SeenRow> = decode(&read_row_on_second(&mut second, who.key, &key));
            assert!(
                seen.is_some(),
                "admitted reader reads thread turn after roster folds"
            );
        }
    }
    for (label, who) in [("room non-member c", c), ("vault-wide auditor", auditor)] {
        for tid in [first.turn, second_turn.turn] {
            let key = turn_row_key(room.id, tid);
            assert_eq!(
                read_row_on_second(&mut second, who.key, &key),
                absent_bytes,
                "{label} still gets absent after thread roster folds"
            );
        }
        let page = read_room_on_second(&mut second, who.key);
        assert!(page.turns.is_empty() && page.head.is_none(), "{page:?}");
    }
}

/// Fix 3 regression: in an indexed room (`marker_key(room)` exists at `room.place`), `talk.read.room`
/// and `talk.read.turn` at a private thread's place preserve every link (`quote`, `answers`,
/// `answered`, `parent`, `started_session`) between private-thread turns/messages (matching
/// `talk.read.thread` / `talk.read.replies`); and in a room with `marker_key(room)` present but
/// `place_marker_key(room)` absent, `talk.read.room` at the private thread's place still returns
/// the private thread's turns (never empty).
#[test]
fn private_thread_reads_preserve_links_in_indexed_room_and_when_place_marker_absent() {
    use pack_talk::kept_forms::{conversation_row_key, message_body, turn_body};

    // Part 1: indexed room with trunk turns so `marker_key(room)` stands at `room.place`.
    let mut lab = a_room();
    let room = lab.room;
    let [a, b] = ["link-member-a", "link-member-b"].map(|label| reader(&mut lab, label));
    let anchor = lab
        .post(Some(a.key), lab.to(&[]), "indexed trunk anchor")
        .turn;
    assert!(
        !lab.rows(&kinds::ROOM_INDEX).is_empty(),
        "room must be indexed before private-thread reads"
    );

    let at = inside(world("home"), "private-links-indexed");
    let thread: Id = decode(&lab.owner_placed(START_THREAD, at, &room.id));
    for who in [a.person.0, b.person.0] {
        lab.owner_placed(
            ADD_TO_THREAD,
            at,
            &ThreadAdd {
                thread,
                who,
                history: History::Full,
            },
        );
    }

    // First private-thread turn with 2 parts so message[1].parent == Some(message[0]).
    let t1_args = PostArgs {
        placing: TurnPlacing {
            thread: Some(anchor),
            ..placing(lab.room.id, Some(anchor))
        },
        parts: vec![
            PartArgs {
                text: "first part of t1".into(),
                quote: None,
            },
            PartArgs {
                text: "second part of t1".into(),
                quote: None,
            },
        ],
        end: End::Complete,
        level: None,
    };
    let t1: Posted = decode(
        &done(
            lab.call_at(at, Some(a.key), verbs::TURN_POST, &t1_args),
            &verbs::TURN_POST,
        )
        .0,
    );
    assert_eq!(t1.messages.len(), 2);
    lab.vault.machine.later(1_000);

    // Plant an addressed ask turn + message inside the private thread at `at` so answering it
    // exercises `turn.answered` (`AnsweredLink`) alongside `answers`, `quote`, `parent`, and
    // `started_session`.
    let ask_turn_id = id("private-thread-ask-turn");
    let ask_msg_id = id("private-thread-ask-msg");
    let ask_turn = Turn {
        room: room.id,
        session: t1.session,
        author: a.person.0,
        at: Moment(lab.vault.now()),
        follows: Some(t1.turn),
        thread: Some(anchor),
        answers: None,
        addressed_to: vec![b.person.0],
        once_for: None,
        regenerates: None,
        asks_again: None,
        started_session: None,
        end: End::Complete,
        mark: None,
    };
    let ask_msg = Message {
        turn: ask_turn_id,
        order: 0,
        parent: None,
        answers: None,
        quote: None,
        end: Some(End::Complete),
    };
    let ask_turn_draft = Draft::in_form(
        turn_row_key(room.id, ask_turn_id),
        kinds::TURN,
        at,
        &turn_body(&ask_turn, String::new(), level::PRIVATE).unwrap(),
    )
    .unwrap();
    let ask_msg_draft = Draft::in_form(
        message_row_key(room.id, ask_turn_id, ask_msg_id),
        kinds::MESSAGE,
        at,
        &message_body(
            room.id,
            &ask_msg,
            "please answer this ask".into(),
            level::PRIVATE,
        )
        .unwrap(),
    )
    .unwrap();
    lab.enter(Room { place: at, ..room });
    lab.plant(vec![ask_turn_draft, ask_msg_draft]);
    lab.enter(room);
    lab.vault.machine.later(1_000);

    // Reply turn inside the private thread with `answers`, `quote`, `parent` (2 parts), and
    // `started_session`.
    let quote = QuoteArgs {
        message: ask_msg_id,
        start: 0,
        end: 6,
    };
    let t2_args = PostArgs {
        placing: TurnPlacing {
            thread: Some(anchor),
            answers: Some(ask_msg_id),
            started_session: Some(t1.session),
            ..placing(lab.room.id, Some(ask_turn_id))
        },
        parts: vec![
            PartArgs {
                text: "reply part zero".into(),
                quote: Some(quote),
            },
            PartArgs {
                text: "reply part one".into(),
                quote: None,
            },
        ],
        end: End::Complete,
        level: None,
    };
    let t2: Posted = decode(
        &done(
            lab.call_at(at, Some(b.key), verbs::TURN_POST, &t2_args),
            &verbs::TURN_POST,
        )
        .0,
    );
    assert_eq!(t2.messages.len(), 2);

    let expected_answered = Some(AnsweredLink {
        message: ask_msg_id,
        turn: ask_turn_id,
        author: a.person.0,
    });
    let assert_t1_links = |label: &str, seen: &TurnSeen| {
        assert_eq!(seen.messages.len(), 2, "{label}: t1 messages");
        assert_eq!(
            seen.messages[1].row.parent,
            Some(t1.messages[0]),
            "{label}: t1 message[1].parent"
        );
    };
    let assert_t2_links = |label: &str, seen: &TurnSeen| {
        assert_eq!(
            seen.row.answers,
            Some(ask_msg_id),
            "{label}: t2.row.answers"
        );
        assert_eq!(seen.answered, expected_answered, "{label}: t2.answered");
        assert_eq!(
            seen.row.started_session,
            Some(t1.session),
            "{label}: t2.row.started_session"
        );
        assert_eq!(seen.messages.len(), 2, "{label}: t2 messages");
        assert_eq!(
            seen.messages[0].row.quote,
            Some(quote),
            "{label}: t2.messages[0].row.quote"
        );
        assert_eq!(
            seen.messages[0].row.answers,
            Some(ask_msg_id),
            "{label}: t2.messages[0].row.answers"
        );
        assert_eq!(
            seen.messages[1].row.parent,
            Some(t2.messages[0]),
            "{label}: t2.messages[1].row.parent"
        );
    };

    // Read via `talk.read.room`, `talk.read.turn`, `talk.read.thread`, and `talk.read.replies`.
    let room_page: RoomPage = decode(
        &done(
            lab.call_at(
                at,
                Some(b.key),
                verbs::READ_ROOM,
                &ReadRoomArgs {
                    room: room.id,
                    after: None,
                    rows: Some(10),
                    order: Some(RoomOrder::OldestFirst),
                    limit: None,
                },
            ),
            &verbs::READ_ROOM,
        )
        .0,
    );
    let room_t1 = room_page.turns.iter().find(|t| t.turn == t1.turn).unwrap();
    let room_t2 = room_page.turns.iter().find(|t| t.turn == t2.turn).unwrap();
    assert_t1_links("talk.read.room", room_t1);
    assert_t2_links("talk.read.room", room_t2);

    let turn_t1: TurnRead = decode(
        &done(
            lab.call_at(
                at,
                Some(b.key),
                verbs::READ_TURN,
                &ReadTurnArgs {
                    room: room.id,
                    turn: t1.turn,
                },
            ),
            &verbs::READ_TURN,
        )
        .0,
    );
    let turn_t2: TurnRead = decode(
        &done(
            lab.call_at(
                at,
                Some(b.key),
                verbs::READ_TURN,
                &ReadTurnArgs {
                    room: room.id,
                    turn: t2.turn,
                },
            ),
            &verbs::READ_TURN,
        )
        .0,
    );
    let turn_t1 = turn_t1.turn.as_ref().expect("t1 shown");
    let turn_t2 = turn_t2.turn.as_ref().expect("t2 shown");

    let thread_page: ThreadPage = decode(
        &done(
            lab.call_at(
                at,
                Some(b.key),
                verbs::READ_THREAD,
                &ReadThreadArgs {
                    room: room.id,
                    thread: anchor,
                    after: None,
                    rows: Some(10),
                },
            ),
            &verbs::READ_THREAD,
        )
        .0,
    );
    let thread_t1 = thread_page
        .turns
        .iter()
        .find(|t| t.turn == t1.turn)
        .unwrap();
    let thread_t2 = thread_page
        .turns
        .iter()
        .find(|t| t.turn == t2.turn)
        .unwrap();
    assert_eq!(
        room_t1, thread_t1,
        "talk.read.room t1 matches talk.read.thread"
    );
    assert_eq!(
        turn_t1, thread_t1,
        "talk.read.turn t1 matches talk.read.thread"
    );
    assert_eq!(
        room_t2, thread_t2,
        "talk.read.room t2 matches talk.read.thread"
    );
    assert_eq!(
        turn_t2, thread_t2,
        "talk.read.turn t2 matches talk.read.thread"
    );

    let replies_page: RepliesPage = decode(
        &done(
            lab.call_at(
                at,
                Some(b.key),
                verbs::READ_REPLIES,
                &ReadRepliesArgs {
                    room: room.id,
                    turn: ask_turn_id,
                    after: None,
                    rows: Some(10),
                },
            ),
            &verbs::READ_REPLIES,
        )
        .0,
    );
    assert_eq!(replies_page.replies.len(), 1);
    assert_eq!(
        room_t2, &replies_page.replies[0],
        "talk.read.room t2 matches talk.read.replies"
    );

    // Part 2: room with `marker_key(room)` present and `place_marker_key(room)` absent ->
    // `talk.read.room` at the private thread's place must return the private thread's turns.
    let room2 = lab.make_room(inside(world("home"), "marker-only-room"));
    lab.enter(room2);
    lab.join(a);
    lab.join(b);
    pack_talk::writes_room_index(false);
    let anchor2 = lab.post(Some(a.key), lab.to(&[]), "unindexed trunk").turn;
    let at2 = inside(world("home"), "private-marker-only");
    let thread2: Id = decode(&lab.owner_placed(START_THREAD, at2, &room2.id));
    for who in [a.person.0, b.person.0] {
        lab.owner_placed(
            ADD_TO_THREAD,
            at2,
            &ThreadAdd {
                thread: thread2,
                who,
                history: History::Full,
            },
        );
    }
    let pt2: Posted = decode(
        &done(
            lab.call_at(
                at2,
                Some(b.key),
                verbs::TURN_POST,
                &turn(
                    TurnPlacing {
                        thread: Some(anchor2),
                        ..placing(room2.id, Some(anchor2))
                    },
                    "visible without place marker",
                ),
            ),
            &verbs::TURN_POST,
        )
        .0,
    );
    pack_talk::writes_room_index(true);

    // Plant ONLY `marker_key(room2)` (no `place_marker_key(room2)`).
    let marker_key = RowKey::new(
        kinds::ROOM_INDEX,
        [conversation_row_key(room2.id).key.as_slice(), b"/index"].concat(),
    );
    let place_marker_key = RowKey::new(
        kinds::ROOM_BY_PLACE,
        [conversation_row_key(room2.id).key.as_slice(), b"/by_place"].concat(),
    );
    lab.plant(vec![Draft::new(
        marker_key.clone(),
        kinds::ROOM_INDEX,
        room2.place,
        Vec::from(*b"indexed"),
    )]);
    assert!(lab.rows(&kinds::ROOM_INDEX).contains_key(&marker_key));
    assert!(
        !lab.rows(&kinds::ROOM_BY_PLACE)
            .contains_key(&place_marker_key)
    );

    let page2: RoomPage = decode(
        &done(
            lab.call_at(
                at2,
                Some(a.key),
                verbs::READ_ROOM,
                &ReadRoomArgs {
                    room: room2.id,
                    after: None,
                    rows: Some(10),
                    order: Some(RoomOrder::OldestFirst),
                    limit: None,
                },
            ),
            &verbs::READ_ROOM,
        )
        .0,
    );
    assert_eq!(
        page2.turns.iter().map(|t| t.turn).collect::<Vec<_>>(),
        [pt2.turn],
        "talk.read.room at private thread place must return turns when marker_key exists without place_marker_key"
    );
}

#[test]
fn stamping_a_repeat_author_checks_the_turn_without_reading_its_messages() {
    use core_gate::call::{Measurement, measurement_key};
    use core_gate::kinds::TABLE_MEASUREMENT;
    use pack_talk::kept_forms::TurnKept;

    let mut lab = Lab::open();
    let writer = Some(lab.person("writer").key);
    let room = lab.room.id;
    let root = lab.post(None, lab.to(&[]), "topic").turn;
    let reply = |head| TurnPlacing {
        thread: Some(root),
        ..placing(room, Some(head))
    };
    let older = lab.post(None, reply(root), "same author as the root");
    let head = lab.post(writer, reply(older.turn), "next").turn;
    let args = turn(reply(head), "following up");
    let (output, receipt) = done(lab.call(writer, verbs::TURN_POST, &args), &verbs::TURN_POST);
    let posted: Posted = decode(&output);
    let measured: Measurement = lab.rows(&TABLE_MEASUREMENT)[&measurement_key(&receipt.call)]
        .read()
        .unwrap();
    assert!(measured.served.contains(&turn_row_key(room, older.turn)));
    let message = message_row_key(room, older.turn, older.messages[0]);
    assert!(!measured.served.contains(&message));
    let body: TurnBody = lab.rows(&TABLE_TURN)[&turn_row_key(room, posted.turn)]
        .read_in_form()
        .unwrap();
    let kept: TurnKept = core_pack_api::rows::form::decode(&body.kept).unwrap();
    assert_eq!(kept.thread_participants, [lab.owner]);
}
