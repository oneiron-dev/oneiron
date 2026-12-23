//! The keeper's write and the reads, in a room that Scope's verb made, through the base host and the real Gate.

use crate::laboratory::*;
use core_gate::core_body::part_a::scope::{ADD_TO_THREAD, History, START_THREAD, ThreadAdd};
use core_pack_api::ActInput;
use core_pack_api::rows::conversation::TurnBody;
use pack_talk::forms::*;
use pack_talk::kept_forms::turn_row_key;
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

/// A placing after `head`, and not after the head the laboratory remembers.
fn on(lab: &Lab, head: Option<Id>) -> TurnPlacing {
    placing(lab.room.id, head)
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
        placing: on(lab, None),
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
    let first = half(on(&lab, Some(posted.turn)), "an answer so far");
    let first = lab.post_with(None, verbs::TURN_POST, &first);
    let more = TurnPlacing {
        continues: Some(first.turn),
        ..on(&lab, None)
    };
    assert_eq!(lab.post(None, more, " and the rest").turn, first.turn);
    let whole = lab.read_turn(None, first.turn).turn.unwrap();
    assert_eq!(whole.messages.len(), 2);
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
        ..on(&lab, Some(asked))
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
    let mut after = |lab: &mut Lab, head, text: &str| lab.post(None, on(lab, head), text).turn;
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
    let r = lab.post(None, on(&lab, None), "r").turn;
    let a = lab.post(None, on(&lab, Some(r)), "a").turn;
    moved(&mut lab, None, Some(a), r, []);
    assert_eq!(moved(&mut lab, None, Some(r), a, [r]), [Some(a)]);
    let mut second = lab.vault.pair_a_second_machine();
    lab.vault.give_a_full_copy(&mut second);
    second.reopen();
    lab.vault.machine.later(1_000);
    let (place, mut there) = (lab.room.place, vec![a]);
    for words in ["b", "c"] {
        let args = turn(on(&lab, there.last().copied()), words);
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
    let fork = lab.post(None, on(&lab, Some(b)), "a fork at b");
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
    let held = lab.post(None, on(&lab, None), "held from the member").turn;
    let x = lab.post(None, on(&lab, Some(held)), "held too").turn;
    lab.vault.machine.later(1_000);
    let late = lab.vault.let_in("late", Some(world("home")));
    lab.join_with(late.person.0, History::FromNow);
    lab.vault.machine.later(1_000);
    moved(&mut lab, None, Some(x), held, []);
    let shown = lab.post(None, on(&lab, None), "shown").turn;
    let next = lab.post(None, on(&lab, Some(shown)), "shown too").turn;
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
        .post(member, on(&lab, Some(asked)), "a first answer")
        .turn;
    let anew = TurnPlacing {
        regenerates: Some(reply),
        ..on(&lab, Some(asked))
    };
    lab.post(member, anew.clone(), "made again before the request");
    let made = request(&mut lab, reply, AskHow::MakeAgain);
    assert_eq!(open(&mut lab, member), [made]);
    assert!(open(&mut lab, None).is_empty());
    let again = lab.post(member, anew, "made again after it").turn;
    assert!(open(&mut lab, member).is_empty());

    let part = half(on(&lab, Some(again)), "half an answer");
    let part = lab.post_with(member, verbs::TURN_POST, &part).turn;
    let go_on = request(&mut lab, part, AskHow::GoOn);
    assert_eq!(open(&mut lab, member), [go_on]);
    let more = TurnPlacing {
        continues: Some(part),
        ..on(&lab, Some(part))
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

/// At a private thread's place its two members are served no turn of the trunk, before the index and by it; the third
/// member reads the trunk. A turn of the thread itself is refused today, so it holds none to read.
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
    let within = TurnPlacing {
        thread: Some(turns[0]),
        ..on(&lab, Some(turns[0]))
    };
    let answer = lab.call_at(
        at,
        Some(b.key),
        verbs::TURN_POST,
        &turn(within, "for a and b"),
    );
    assert_eq!(word(answer), words::LINK_REFUSED);
    let nothing_there = |lab: &mut Lab| {
        for (who, order) in [a, b]
            .into_iter()
            .flat_map(|who| BOTH.map(|order| (who, order)))
        {
            let page = two(lab, at, Some(who.key), order, None);
            assert!(page.turns.is_empty() && page.head.is_none(), "{page:?}");
        }
    };
    nothing_there(&mut lab);
    assert!(lab.rows(&kinds::ROOM_BY_PLACE).is_empty());
    let before = keys(&mut lab);
    turns.push(lab.post(Some(c.key), lab.to(&[]), "turn 5").turn);
    let by_place = lab.rows(&kinds::ROOM_BY_PLACE);
    assert_eq!(
        by_place.len(),
        1 + 1 + 6 * 2,
        "its marker, the room's place, two rows a turn"
    );
    assert!(by_place.values().all(|row| row.place == room.place));
    let after = keys(&mut lab);
    assert!(
        before.iter().all(|key| after.contains(key)),
        "no row is deleted"
    );
    nothing_there(&mut lab);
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
}
