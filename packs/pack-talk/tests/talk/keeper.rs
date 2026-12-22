//! The keeper's write and the reads, in a room that Scope's verb made, through the base host and the real Gate.

use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, REMOVE_FROM_ROOM, RoomAdd, RoomMember};
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::conversation::{TABLE_TURN, TurnBody};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Row, RowKey};
use pack_talk::forms::{HeadMoveArgs, AskAgain, AskAgainArgs, AskHow, StreamAppendArgs, StreamBeginArgs, StreamEndArgs, StreamEnded, StreamSeen, End, OnceFor, OnceScope, PartArgs, PostArgs, Posted, QuoteArgs, ReadRoomArgs, RoomPage, TurnPlacing, RoomOrder, RoomFrom};
use pack_talk::kept_forms::turn_row_key;
use pack_talk::{body, declaration, kinds, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;

const TEST: Purpose = Purpose::new("talk.keeper_test");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

/// A room of the Owner's, made by Scope's verb, and its place.
struct Room {
    vault: Vault,
    room: Id,
    place: Place,
}

fn owner_move<T: Serialize>(vault: &mut Vault, verb: Name, args: &T, place: Place) -> Option<Vec<u8>> {
    let frame = ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() };
    match vault.owner_frame(verb.clone(), frame, place) {
        CallAnswer::Done { output, .. } => Some(output),
        other => {
            vault.done_or_confirmed(other, &verb);
            None
        }
    }
}

fn a_room() -> Room {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault.never_ask_for_reversible_work();
    let place = Place { relationship: Axis::One(Id::of(TEST, &[b"the room"])), ..home() };
    let room: Id = decode(&owner_move(&mut vault, MAKE_ROOM, &Nothing, place).expect("the room is made"));
    Room { vault, room, place }
}

impl Room {
    /// A person let in with read across the home world, and added to the room with `history` (`None`: not added).
    fn person(&mut self, label: &str, history: Option<History>) -> LetIn {
        let who = self.vault.let_in(label, Some(home()));
        if let Some(history) = history {
            owner_move(&mut self.vault, ADD_TO_ROOM, &RoomAdd { room: self.room, who: who.person.0, history, role: None }, self.place);
        }
        who
    }
    fn placing(&self, head: Option<Id>) -> TurnPlacing {
        TurnPlacing { room: self.room, thread: None, head, answers: None, addressed: Vec::new(), once_for: None, continues: None, regenerates: None, started_session: None }
    }
    fn frame<T: Serialize>(&self, args: &T) -> ActInput {
        ActInput { place: Some(self.place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
    }
    fn post_as(&mut self, who: Option<&LetIn>, placing: TurnPlacing, text: &str, quote: Option<QuoteArgs>, stated: Option<u8>) -> CallAnswer {
        let args = PostArgs { placing, parts: vec![PartArgs { text: text.into(), quote }], end: End::Complete, level: stated };
        let frame = self.frame(&args);
        self.vault.call(who.map(|w| w.key.clone()), verbs::TURN_POST, frame, self.place)
    }
    fn posted(&mut self, who: Option<&LetIn>, placing: TurnPlacing, text: &str) -> Posted {
        decode(&done(self.post_as(who, placing, text, None, None), &verbs::TURN_POST).0)
    }
    fn read<T: Serialize, O: serde::de::DeserializeOwned>(&mut self, who: Option<&LetIn>, verb: Name, args: &T) -> O {
        let frame = ActInput { args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() };
        decode(&done(self.vault.call(who.map(|w| w.key.clone()), verb.clone(), frame, self.place), &verb).0)
    }
    /// A private thread (Scope's, at a place of its own) with `member` on its roster, and its place.
    fn private_thread(&mut self, label: &[u8], member: &LetIn) -> Place {
        use core_gate::core_body::part_a::scope::{ADD_TO_THREAD, START_THREAD, ThreadAdd};
        let thread_place = Place { relationship: Axis::One(Id::of(TEST, &[label])), ..home() };
        let thread: Id = decode(&owner_move(&mut self.vault, START_THREAD, &self.room, thread_place).expect("the thread is started"));
        owner_move(&mut self.vault, ADD_TO_THREAD, &ThreadAdd { thread, who: member.person.0, history: History::Full }, thread_place);
        thread_place
    }
    /// A post in a private thread, at the thread's place.
    fn post_in_thread(&mut self, who: &LetIn, thread_place: Place, placing: TurnPlacing, text: &str) -> CallAnswer {
        let args = PostArgs { placing, parts: vec![PartArgs { text: text.into(), quote: None }], end: End::Complete, level: None };
        let frame = ActInput { place: Some(thread_place), args: postcard::to_allocvec(&args).expect("plain data"), ..ActInput::default() };
        self.vault.call(Some(who.key.clone()), verbs::TURN_POST, frame, thread_place)
    }
    fn room_page(&mut self, who: Option<&LetIn>) -> RoomPage {
        let args = ReadRoomArgs { room: self.room, after: None, rows: None, order: None, limit: None };
        self.read(who, verbs::READ_ROOM, &args)
    }
    fn rows_of(&mut self, table: &Name) -> Vec<(RowKey, Row)> {
        let rows: Vec<_> = self.vault.stored_rows().into_iter().filter(|(key, row)| &key.table == table && !row.body.is_empty()).collect();
        self.vault.reopen();
        rows
    }
}

fn texts(page: &RoomPage) -> Vec<String> {
    page.turns.iter().flat_map(|t| t.messages.iter().filter_map(|m| m.text.clone())).collect()
}

// Sentence 5, its second half, and the keeper's line (2): a person with read across the whole world who is not on
// the room's roster reads no turn of it; a member does.
#[test]
fn a_person_with_read_across_the_world_who_is_not_on_the_rooms_roster_reads_no_turn_of_it() {
    let mut room = a_room();
    let member_a = room.person("member-a", Some(History::Full));
    let person_e = room.person("person-e", None);
    room.posted(None, room.placing(None), "for the room alone");
    assert_eq!(texts(&room.room_page(Some(&member_a))), ["for the room alone"]);
    let page = room.room_page(Some(&person_e));
    assert!(page.turns.is_empty() && page.head.is_none(), "{page:?}");
}

fn begin_in(room: &mut Room) -> StreamSeen {
    let args = StreamBeginArgs { placing: room.placing(None), quote: None };
    let frame = room.frame(&args);
    decode(&done(room.vault.call(None, verbs::STREAM_BEGIN, frame, room.place), &verbs::STREAM_BEGIN).0)
}
fn append_in(room: &mut Room, stream: Id, text: &str) -> StreamSeen {
    let frame = room.frame(&StreamAppendArgs { stream, text: text.into() });
    decode(&done(room.vault.call(None, verbs::STREAM_APPEND, frame, room.place), &verbs::STREAM_APPEND).0)
}

fn three_parts_then_a_reopen(room: &mut Room) -> StreamSeen {
    let stream = begin_in(room);
    let mut last = stream;
    for part in ["the first part, ", "the middle, ", "the last words"] {
        last = append_in(room, stream.stream, part);
    }
    room.vault.reopen();
    last
}

// Sentence 3, by its writer's end: a stream's three parts, a close and a reopen, then its writer's finish writes the
// turn with every part's text and drops the stream's rows in that commit; a post that `continues` the turn adds a
// message to the same turn.
#[test]
fn after_a_close_and_a_reopen_a_streams_finish_writes_its_turn_drops_its_rows_and_a_post_continues_the_turn() {
    let mut room = a_room();
    let last = three_parts_then_a_reopen(&mut room);
    let frame = room.frame(&StreamEndArgs { stream: last.stream });
    let ended: StreamEnded = decode(&done(room.vault.call(None, verbs::STREAM_FINISH, frame, room.place), &verbs::STREAM_FINISH).0);
    let posted = ended.posted.expect("the finish posts the turn");
    let page = room.room_page(None);
    assert_eq!(page.turns.iter().map(|t| t.turn).collect::<Vec<_>>(), [posted.turn]);
    assert_eq!(texts(&page), ["the first part, the middle, the last words"]);
    assert!(room.rows_of(&kinds::STREAM).is_empty() && room.rows_of(&kinds::STREAM_PART).is_empty(), "the stream's rows went in the turn's commit");
    let first = PostArgs { placing: room.placing(Some(posted.turn)), parts: vec![PartArgs { text: "an answer so far".into(), quote: None }], end: End::Incomplete, level: None };
    let frame = room.frame(&first);
    let half: Posted = decode(&done(room.vault.call(None, verbs::TURN_POST, frame, room.place), &verbs::TURN_POST).0);
    let on = TurnPlacing { continues: Some(half.turn), ..room.placing(None) };
    let more: Posted = decode(&done(room.post_as(None, on, " and the rest", None, None), &verbs::TURN_POST).0);
    assert_eq!(more.turn, half.turn, "the same turn");
    let page = room.room_page(None);
    assert_eq!(page.turns.iter().find(|t| t.turn == half.turn).map(|t| t.messages.len()), Some(2), "one turn, two messages");
}

// The once-for guard hangs on the ANSWER: while an answer stands that this act is not shown (written while its
// writer was out of the room), a second answer is refused with the one word, naming no id; once that answer is
// erased, a second answer lands. (Before page 52 the hidden answer sat in a private thread; a post there is refused
// today, TALK-N10, so the window of a member who left and came back hides it.)
#[test]
fn while_a_once_for_answer_this_act_is_not_shown_stands_a_second_is_refused_naming_no_id_and_after_its_erase_one_lands() {
    let mut room = a_room();
    let member_a = room.person("member-a", Some(History::Full));
    let member_b = room.person("member-b", Some(History::Full));
    let asked = room.posted(None, room.placing(None), "a question");
    room.vault.machine.later(1_000);
    owner_move(&mut room.vault, REMOVE_FROM_ROOM, &RoomMember { room: room.room, who: member_b.person.0 }, room.place);
    room.vault.machine.later(1_000);
    let once = Some(OnceFor { turn: asked.turn, scope: OnceScope::All });
    let hidden = room.posted(Some(&member_a), TurnPlacing { once_for: once, ..room.placing(Some(asked.turn)) }, "the answer while member-b was out");
    room.vault.machine.later(1_000);
    owner_move(&mut room.vault, ADD_TO_ROOM, &RoomAdd { room: room.room, who: member_b.person.0, history: History::FromNow, role: None }, room.place);
    room.vault.machine.later(1_000);
    let page = room.room_page(Some(&member_b));
    assert!(page.turns.iter().any(|t| t.turn == asked.turn) && page.turns.iter().all(|t| t.turn != hidden.turn), "member-b reads the question and not the answer: {page:?}");
    let second = TurnPlacing { once_for: once, ..room.placing(Some(asked.turn)) };
    let refusal = refused(room.post_as(Some(&member_b), second.clone(), "a second answer", None, None));
    assert!(refusal.word == words::LINK_REFUSED && !refusal.why.contains(&hidden.turn.to_hex()), "{refusal:?}");
    room.vault.erase(&turn_row_key(room.room, hidden.turn), room.place);
    let again = room.posted(Some(&member_b), second, "a second answer");
    assert_ne!(again.turn, hidden.turn, "the guard went with its answer's erase");
}

fn line_under(room: &mut Room, parent: Id) -> Option<Id> {
    let key = pack_talk::turn_plan::line_key(room.room, parent);
    room.rows_of(&kinds::LINE).into_iter().find(|(k, _)| *k == key).map(|(_, row)| postcard::from_bytes(&row.body).expect("the line names a turn"))
}

// q117 (a) of row m3-talk-other-verbs-flat-in-old-vault: a move writes only the marks that differ, from the first turn the
// head and `to` share down, and leaves the line rows the whole write leaves. The head went down R to A to A1, then to
// B, a sibling of A: R names B and A still names A1. A move from B to a new turn A2 under A1 meets the head's line at R,
// so R names A again (the stop at "A names A1" would have left R naming B).
#[test]
fn a_head_move_writes_the_marks_from_the_turn_it_shares_with_the_head_down_and_the_line_is_the_whole_writes() {
    let mut room = a_room();
    let r = room.posted(None, room.placing(None), "r");
    let a = room.posted(None, room.placing(Some(r.turn)), "a");
    let a1 = room.posted(None, room.placing(Some(a.turn)), "a1");
    let b = room.posted(None, room.placing(Some(r.turn)), "b, a sibling of a");
    assert!(a1.head_moved && !b.head_moved);
    let moves = |room: &mut Room, from: Id, to: Id| {
        let frame = room.frame(&HeadMoveArgs { room: room.room, from: Some(from), to });
        done(room.vault.call(None, verbs::HEAD_MOVE, frame, room.place), &verbs::HEAD_MOVE);
    };
    moves(&mut room, a1.turn, b.turn);
    assert_eq!((line_under(&mut room, r.turn), line_under(&mut room, a.turn)), (Some(b.turn), Some(a1.turn)), "R names B, A still names A1");
    let a2 = room.posted(None, room.placing(Some(a1.turn)), "a2, under a1");
    assert!(!a2.head_moved);
    moves(&mut room, b.turn, a2.turn);
    assert_eq!([r.turn, a.turn, a1.turn].map(|parent| line_under(&mut room, parent)), [Some(a.turn), Some(a1.turn), Some(a2.turn)], "the main line to a2, as the whole write leaves it");
    moves(&mut room, a2.turn, b.turn);
    assert_eq!([r.turn, a.turn, a1.turn].map(|parent| line_under(&mut room, parent)), [Some(b.turn), Some(a1.turn), Some(a2.turn)], "and back: R names B, the marks below A stay");
    assert_eq!(room.room_page(None).head, Some(b.turn));
}

// A stream's begin reads no turn, so a stream begun with no head goes on from this machine's head at its hand-over,
// shown or not: in a room whose head is shown its finish posts on that head (it was refused at both ends, "nonempty
// conversation requires a Parent", and so stuck for ever).
#[test]
fn a_stream_begun_with_no_head_in_a_room_with_a_shown_head_is_posted_on_that_head_at_its_finish() {
    let mut room = a_room();
    let a = room.posted(None, room.placing(None), "a");
    let stream = begin_in(&mut room);
    append_in(&mut room, stream.stream, "words with no head named");
    let ends = room.frame(&StreamEndArgs { stream: stream.stream });
    let ended: StreamEnded = decode(&done(room.vault.call(None, verbs::STREAM_FINISH, ends, room.place), &verbs::STREAM_FINISH).0);
    let posted = ended.posted.expect("the finish posts the turn");
    assert!(posted.head_moved && posted.head == Some(posted.turn), "{posted:?}");
    let stored = room.rows_of(&TABLE_TURN).into_iter().find(|(key, _)| *key == turn_row_key(room.room, posted.turn)).expect("the turn is stored");
    assert_eq!(stored.1.read_in_form::<TurnBody>().expect("its form").follows.map(|t| t.0), Some(a.turn), "it follows the head");
}

// F27: a request of `talk.turn.ask_again` holds no message, so no answer can name one. It is listed as the open ask
// of the reply's author until the reply is made again (a turn that regenerates it) or gone on with (a message after
// the one the request answers); a reply made again BEFORE the request does not close it.
#[test]
fn a_request_to_make_again_or_go_on_is_an_open_ask_of_the_replys_author_until_the_reply_is_made_again_or_gone_on_with() {
    use pack_talk::forms::OpenAsks;
    let mut room = a_room();
    let member_a = room.person("member-a", Some(History::Full));
    let asks = |room: &mut Room, who: Option<&LetIn>| -> OpenAsks { room.read(who, verbs::READ_ASKS, &()) };
    let ask_again = |room: &mut Room, turn: Id, how: AskHow| -> Posted {
        let frame = room.frame(&AskAgainArgs { room: room.room, ask: AskAgain { turn, how } });
        decode(&done(room.vault.call(None, verbs::TURN_ASK_AGAIN, frame, room.place), &verbs::TURN_ASK_AGAIN).0)
    };
    // Made again: listed, still listed after a retry that came before it, closed by the retry after it.
    let asked = room.posted(None, room.placing(None), "a question");
    let reply = room.posted(Some(&member_a), room.placing(Some(asked.turn)), "a first answer");
    let early = room.posted(Some(&member_a), TurnPlacing { regenerates: Some(reply.turn), ..room.placing(Some(asked.turn)) }, "an early second answer");
    let request = ask_again(&mut room, reply.turn, AskHow::MakeAgain);
    let open = asks(&mut room, Some(&member_a));
    assert_eq!(open.asks.iter().map(|ask| (ask.turn, ask.messages.len())).collect::<Vec<_>>(), [(request.turn, 0)], "the request is the author's open ask: {open:?}");
    assert!(asks(&mut room, None).asks.is_empty(), "the request is not addressed to the one who asked");
    let again = room.posted(Some(&member_a), TurnPlacing { regenerates: Some(reply.turn), ..room.placing(Some(asked.turn)) }, "a third answer");
    assert_ne!(again.turn, early.turn);
    assert!(asks(&mut room, Some(&member_a)).asks.is_empty(), "the reply made again after the request closes it");
    // Gone on with: listed until a message of the reply follows the one the request answers.
    let args = PostArgs { placing: room.placing(Some(again.turn)), parts: vec![PartArgs { text: "half an answer".into(), quote: None }], end: End::Incomplete, level: None };
    let frame = room.frame(&args);
    let half: Posted = decode(&done(room.vault.call(Some(member_a.key.clone()), verbs::TURN_POST, frame, room.place), &verbs::TURN_POST).0);
    let go_on = ask_again(&mut room, half.turn, AskHow::GoOn);
    let open = asks(&mut room, Some(&member_a));
    assert_eq!(open.asks.iter().map(|ask| ask.turn).collect::<Vec<_>>(), [go_on.turn], "{open:?}");
    let more = room.posted(Some(&member_a), TurnPlacing { continues: Some(half.turn), ..room.placing(Some(half.turn)) }, " and the rest");
    assert_eq!(more.turn, half.turn, "the same turn, gone on with");
    assert!(asks(&mut room, Some(&member_a)).asks.is_empty(), "the reply gone on with closes the request");
}

// Row hole-room-read-flat: a room written before the index (its posts wrote no row of it) is read whole, the same
// pages in both orders; its next post completes its index by adding rows only, and the same pages are read by it.
#[test]
fn a_room_written_before_the_index_reads_the_same_pages_in_both_orders_and_its_next_post_completes_the_index() {
    let mut room = a_room();
    pack_talk::writes_room_index(false);
    let mut turns = Vec::new();
    for i in 0..5 {
        let head = turns.last().copied();
        turns.push(room.posted(None, room.placing(head), &format!("turn {i}")).turn);
    }
    pack_talk::writes_room_index(true);
    assert!(room.rows_of(&kinds::ROOM_INDEX).is_empty(), "a room written before the index holds no row of it");
    let middle = turns[2];
    let pages = |room: &mut Room| -> Vec<Vec<String>> {
        let mut out = Vec::new();
        for order in [RoomOrder::OldestFirst, RoomOrder::NewestFirst] {
            for after in [None, Some(RoomFrom::Turn(middle))] {
                let args = ReadRoomArgs { room: room.room, after, rows: Some(2), order: Some(order), limit: None };
                let page: RoomPage = room.read(None, verbs::READ_ROOM, &args);
                out.push(texts(&page));
            }
        }
        out
    };
    let s = |v: &[&str]| v.iter().map(|t| t.to_string()).collect::<Vec<String>>();
    assert_eq!(pages(&mut room), vec![s(&["turn 0", "turn 1"]), s(&["turn 3", "turn 4"]), s(&["turn 4", "turn 3"]), s(&["turn 1", "turn 0"])], "the old read: the same pages in both orders");
    let rows_before: Vec<RowKey> = room.vault.stored_rows().into_iter().map(|(key, _)| key).collect();
    room.vault.reopen();
    let head = turns.last().copied();
    turns.push(room.posted(None, room.placing(head), "turn 5").turn);
    let index = room.rows_of(&kinds::ROOM_INDEX);
    // The marker, three rows for each of the six turns and one for each of their six messages; and the marker of the
    // families by thread and by parent with one row for each of the five turns that follow one (row
    // m3-talk-other-verbs-flat-in-old-vault); and the marker of the families by ask and by answered message, which hold
    // no row here: no turn is addressed and no message answers one (row m3-place-asks-read-by-its-ask-index).
    assert_eq!(index.len(), 1 + 6 * 3 + 6 + 1 + 5 + 1, "one post completes the index");
    let rows_after: Vec<RowKey> = room.vault.stored_rows().into_iter().map(|(key, _)| key).collect();
    room.vault.reopen();
    assert!(rows_before.iter().all(|key| rows_after.contains(key)), "no row of the vault is deleted");
    assert_eq!(pages(&mut room), vec![s(&["turn 0", "turn 1"]), s(&["turn 3", "turn 4"]), s(&["turn 5", "turn 4"]), s(&["turn 1", "turn 0"])], "the index's read: the same pages in both orders");
}

// Row thread-read-flat: a private thread's place (Scope's, two of the room's three members) is read by the index by
// place, at the cost of the turns at the places that hold it, and never steps over the trunk's. A room written before
// the index is read whole there as before (no trunk turn, no head); its next post completes both indexes by adding
// rows only (the by-place index: its marker, the row naming the room's place, two rows for each turn), and the
// thread's place then reads the same: no trunk turn and no head, by either order. The third member, outside the
// thread, reads the room's trunk and no thread turn. A thread's own turn cannot be written today (TALK-N10, pinned
// above): its post is refused before the commit, so the thread holds none to read.
#[test]
fn a_private_threads_place_is_read_by_the_index_by_place_before_and_after_the_index_and_the_third_member_reads_no_thread_turn() {
    use core_gate::core_body::part_a::scope::{ADD_TO_THREAD, START_THREAD, ThreadAdd};
    let mut room = a_room();
    let member_a = room.person("member-a", Some(History::Full));
    let member_b = room.person("member-b", Some(History::Full));
    let member_c = room.person("member-c", Some(History::Full));
    pack_talk::writes_room_index(false);
    let mut turns = Vec::new();
    for i in 0..5 {
        let head = turns.last().copied();
        turns.push(room.posted(Some(&member_a), room.placing(head), &format!("turn {i}")).turn);
    }
    pack_talk::writes_room_index(true);
    let thread_place = Place { relationship: Axis::One(Id::of(TEST, &[b"between a and b"])), ..home() };
    let thread: Id = decode(&owner_move(&mut room.vault, START_THREAD, &room.room, thread_place).expect("the thread is started"));
    for who in [&member_a, &member_b] {
        owner_move(&mut room.vault, ADD_TO_THREAD, &ThreadAdd { thread, who: who.person.0, history: History::Full }, thread_place);
    }
    let in_thread = TurnPlacing { thread: Some(turns[0]), ..room.placing(Some(turns[0])) };
    let refusal = refused(room.post_in_thread(&member_b, thread_place, in_thread, "for a and b alone"));
    assert_eq!(refusal.word, words::LINK_REFUSED, "a thread's turn is refused today (TALK-N10): {refusal:?}");
    let at_the_thread = |room: &mut Room, who: &LetIn| -> Vec<RoomPage> {
        [RoomOrder::OldestFirst, RoomOrder::NewestFirst].into_iter().map(|order| {
            let args = ReadRoomArgs { room: room.room, after: None, rows: Some(2), order: Some(order), limit: None };
            let frame = ActInput { args: postcard::to_allocvec(&args).expect("plain data"), ..ActInput::default() };
            decode(&done(room.vault.call(Some(who.key.clone()), verbs::READ_ROOM, frame, thread_place), &verbs::READ_ROOM).0)
        }).collect()
    };
    for who in [&member_a, &member_b] {
        for page in at_the_thread(&mut room, who) {
            assert!(page.turns.is_empty() && page.head.is_none(), "before the index the thread's place is served no trunk turn: {page:?}");
        }
    }
    assert!(room.rows_of(&kinds::ROOM_BY_PLACE).is_empty(), "a room written before the index holds no row of it by place");
    let rows_before: Vec<RowKey> = room.vault.stored_rows().into_iter().map(|(key, _)| key).collect();
    room.vault.reopen();
    let head = turns.last().copied();
    turns.push(room.posted(Some(&member_c), room.placing(head), "turn 5").turn);
    let by_place = room.rows_of(&kinds::ROOM_BY_PLACE);
    assert_eq!(by_place.len(), 1 + 1 + 6 * 2, "one post completes the index by place: {by_place:?}");
    assert!(by_place.iter().all(|(_, row)| row.place == room.place), "every row stands at its turn's place, the room's");
    let rows_after: Vec<RowKey> = room.vault.stored_rows().into_iter().map(|(key, _)| key).collect();
    room.vault.reopen();
    assert!(rows_before.iter().all(|key| rows_after.contains(key)), "no row of the vault is deleted");
    for who in [&member_a, &member_b] {
        for page in at_the_thread(&mut room, who) {
            assert!(page.turns.is_empty() && page.head.is_none(), "by the index the thread's place is served no trunk turn: {page:?}");
        }
    }
    let s = |v: &[&str]| v.iter().map(|t| t.to_string()).collect::<Vec<String>>();
    for order in [RoomOrder::OldestFirst, RoomOrder::NewestFirst] {
        let args = ReadRoomArgs { room: room.room, after: None, rows: Some(2), order: Some(order), limit: None };
        let page: RoomPage = room.read(Some(&member_c), verbs::READ_ROOM, &args);
        let want = if order == RoomOrder::OldestFirst { s(&["turn 0", "turn 1"]) } else { s(&["turn 5", "turn 4"]) };
        assert_eq!(texts(&page), want, "the third member reads the trunk by the index by place");
        assert!(page.turns.iter().all(|t| t.row.thread.is_none()), "and no thread turn: {page:?}");
    }
    let whole: RoomPage = room.read(Some(&member_c), verbs::READ_ROOM, &ReadRoomArgs { room: room.room, after: None, rows: None, order: None, limit: None });
    assert_eq!(whole.turns.iter().map(|t| t.turn).collect::<Vec<_>>(), turns, "the third member's pages hold the trunk's turns alone");
}

// Row m3-head-move-marks-equal-a-whole-write (q117 (b) and q124 (2) of row m3-talk-other-verbs-flat-in-old-vault): a head's
// move that writes only the marks that differ leaves the talk.line rows a whole write of the same head leaves. The
// oracle is today's whole write (q117: `main_line_to` kept as the tests' oracle): the marks before the move with every
// mark of the main line to the new head put, that line read up from the head by the stored turn rows, under each parent
// the mover is shown. Each move prints one line (tools/m3/head_move_marks.sh runs these tests alone). A post by the
// Owner that names a turn a member is not shown is refused (the post's audience is the room's roster), so a turn under
// a parent held from the late member is posted with no head, on the head the Owner moved there.
