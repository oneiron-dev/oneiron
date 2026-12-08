//! The keeper's write and the reads, in a room that Scope's verb made, through the base host and the real Gate.

use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, REMOVE_FROM_ROOM, RoomAdd, RoomMember};
use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::conversation::{TABLE_CONVERSATION, TABLE_MESSAGE, TABLE_SESSION, TABLE_TURN, TurnBody};
use core_pack_api::rows::scope::{Axis, Place, level};
use core_pack_api::rows::store::{Row, RowKey};
use pack_talk::forms::{ReadThreadArgs, ThreadPage, SessionCloseArgs, SessionClosed, StripState, HeadMoveArgs, AskAgain, AskAgainArgs, AskHow, StreamAppendArgs, StreamBeginArgs, StreamEndArgs, StreamEnded, StreamSeen, End, OnceFor, OnceScope, PartArgs, PostArgs, Posted, QuoteArgs, ReadRepliesArgs, ReadRoomArgs, ReadSpanArgs, RoomPage, RepliesPage, SpanRead, TurnPlacing, RoomOrder, RoomFrom};
use pack_talk::kept_forms::turn_row_key;
use pack_talk::{body, declaration, kinds, receipts, verbs, words};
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

// Sentence 1, and probe P1 turned: the post writes the turn and its message once, in ONE batch, under the core's
// four kinds; two posts on one head both show, in time order, and the head moved once.
#[test]
fn in_a_room_scopes_verb_made_a_member_posts_two_turns_on_one_head_reads_both_in_time_order_and_the_head_moved_once() {
    let mut room = a_room();
    let member_a = room.person("member-a", Some(History::Full));
    let first = room.posted(Some(&member_a), room.placing(None), "the first words");
    assert!(first.head_moved && first.head == Some(first.turn), "the first turn moves the head to itself");
    let one = room.posted(Some(&member_a), room.placing(Some(first.turn)), "a reply on the head");
    let two = room.posted(None, room.placing(Some(first.turn)), "a second reply on the same head");
    assert!(one.head_moved && !two.head_moved, "the head moved once: the second post on the old head is a second child");
    let page = room.room_page(Some(&member_a));
    assert_eq!(page.turns.iter().map(|t| t.turn).collect::<Vec<_>>(), [first.turn, one.turn, two.turn], "every turn shows, in time order");
    assert_eq!(texts(&page), ["the first words", "a reply on the head", "a second reply on the same head"]);
    assert_eq!(page.head, Some(one.turn));
    let counts = [TABLE_CONVERSATION, TABLE_SESSION, TABLE_TURN, TABLE_MESSAGE].map(|t| room.rows_of(&t).len());
    assert_eq!(counts, [1, 1, 3, 3], "one conversation, one session, each turn and its one message, once");
    assert_eq!(room.rows_of(&kinds::HEAD).len(), 1, "this machine's one head row");
    let holding = room.vault.tables_holding(b"the first words");
    assert_eq!(holding, ["memory.message (memory.message)"], "a turn's words sit in its one message: no fork or reply copies them");
}

// Talk.read.span reads the MAIN LINE on the trunk: after a turn, through a later one, each the one the next follows.
#[test]
fn talk_read_span_reads_the_main_line_after_a_turn_through_a_later_one_and_no_sibling_enters_it() {
    let mut room = a_room();
    let a = room.posted(None, room.placing(None), "a");
    let b = room.posted(None, room.placing(Some(a.turn)), "b");
    let _fork = room.posted(None, room.placing(Some(a.turn)), "a fork of a");
    let c = room.posted(None, room.placing(Some(b.turn)), "c");
    let span: SpanRead = room.read(None, verbs::READ_SPAN, &ReadSpanArgs { room: room.room, after: a.turn, through: c.turn, session: None, include_forks: false });
    assert_eq!(span.turns.iter().map(|t| t.turn).collect::<Vec<_>>(), [b.turn, c.turn]);
}

// The person's window, line B: a turn quoting a SENSITIVE turn reads SENSITIVE, and one quoting a RESTRICTED turn
// reads RESTRICTED, whatever its author stated: the act read the quoted turn, and a turn is stamped no lower than
// what its act read. (The second case is the one only that rule proves: every turn after a
// room's first reads at least SENSITIVE today, TALK-N6.)
#[test]
fn a_turn_whose_act_read_the_sensitive_or_restricted_turn_it_quotes_is_stamped_at_that_band_though_its_author_stated_public() {
    let mut room = a_room();
    let quoting_at = |room: &mut Room, band: u8, head: Option<Id>| -> (Posted, u8) {
        let quoted: Posted = decode(&done(room.post_as(None, room.placing(head), "a guarded line", None, Some(band)), &verbs::TURN_POST).0);
        let quote = QuoteArgs { message: quoted.messages[0], start: 0, end: 3 };
        let quoting: Posted = decode(&done(room.post_as(None, room.placing(Some(quoted.turn)), "as it said", Some(quote), Some(level::PUBLIC)), &verbs::TURN_POST).0);
        let stored = room.rows_of(&TABLE_TURN).into_iter().find(|(key, _)| *key == turn_row_key(room.room, quoting.turn)).expect("the quoting turn is stored");
        (quoting, stored.1.read_in_form::<TurnBody>().expect("its form").level)
    };
    let (first, sensitive) = quoting_at(&mut room, level::SENSITIVE, None);
    assert_eq!(sensitive, level::SENSITIVE);
    let (_, restricted) = quoting_at(&mut room, level::RESTRICTED, Some(first.turn));
    assert_eq!(restricted, level::RESTRICTED);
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

// Sentence 5, its first half, as today's core gives it: a member who joined later reads a new turn and not the older
// one. A post is shown to the room, so the Gate narrows its view to what every member may read: the older message is
// not quotable once a member who cannot read it is in (talk.quote_refused), which is stricter than the brief; and
// the older head is not shown to the post either, so the Owner posts with no head and goes on from it.
#[test]
fn a_member_who_joined_later_reads_a_new_turn_and_not_the_older_one_and_no_post_quotes_to_them_what_they_cannot_read() {
    let mut room = a_room();
    let old: Posted = room.posted(None, room.placing(None), "before member-c came");
    let member_c = room.person("member-c", Some(History::FromNow));
    let quote = QuoteArgs { message: old.messages[0], start: 0, end: 6 };
    assert_eq!(refused(room.post_as(None, room.placing(None), "after member-c came", Some(quote), None)).word, words::QUOTE_REFUSED);
    let on = room.posted(None, room.placing(None), "after member-c came");
    assert!(on.head_moved, "it goes on from the head no member's view holds");
    assert_eq!(texts(&room.room_page(Some(&member_c))), ["after member-c came"]);
}

// Sentence 5, the member who LEFT (the keeper's third run, its line "who reads a turn"): they read every turn written
// while they were in, and none written after they left; the room's head, on a turn after, is not named to them.
#[test]
fn a_member_who_left_reads_every_turn_written_while_they_were_in_and_none_written_after() {
    let mut room = a_room();
    let member_a = room.person("member-a", Some(History::Full));
    let while_in = room.posted(None, room.placing(None), "while member-a was in");
    room.vault.machine.later(1_000);
    owner_move(&mut room.vault, REMOVE_FROM_ROOM, &RoomMember { room: room.room, who: member_a.person.0 }, room.place);
    room.vault.machine.later(1_000);
    let after = room.posted(None, room.placing(Some(while_in.turn)), "after member-a left");
    let page = room.room_page(Some(&member_a));
    assert_eq!(page.turns.iter().map(|t| t.turn).collect::<Vec<_>>(), [while_in.turn], "{page:?}");
    assert_eq!(texts(&page), ["while member-a was in"]);
    assert!(page.head.is_none() && page.turns.iter().all(|t| t.turn != after.turn), "nothing after the leave is named: {page:?}");
}

// The band floor counts the inner calls (the keeper's third run, its line BAND): a room's first turn stated PUBLIC or
// PRIVATE lands at that band; one whose act read the room's roster (an inner call: to address a member, or a stream's
// writer at its finish) lands at the unstamped floor that read is counted at, higher than stated, never refused (it
// was refused gate.kept_row_below_its_reading, and a stream's finish in a new room so for ever).
#[test]
fn a_rooms_first_turn_lands_at_its_stated_band_and_at_the_unstamped_floor_when_its_act_read_the_roster() {
    let band = |room: &mut Room, turn: Id| room.rows_of(&TABLE_TURN).into_iter().find(|(key, _)| *key == turn_row_key(room.room, turn)).and_then(|(_, row)| row.read_in_form::<TurnBody>().ok()).map(|body| body.level);
    for stated in [level::PUBLIC, level::PRIVATE] {
        let mut room = a_room();
        let first: Posted = decode(&done(room.post_as(None, room.placing(None), "plain words", None, Some(stated)), &verbs::TURN_POST).0);
        assert_eq!(band(&mut room, first.turn), Some(stated), "stated {stated}, no roster read");
        let mut room = a_room();
        let member_a = room.person("member-a", Some(History::Full));
        let placing = TurnPlacing { addressed: vec![pack_talk::forms::Addressed::Person(member_a.person.0)], ..room.placing(None) };
        let first: Posted = decode(&done(room.post_as(None, placing, "to member-a", None, Some(stated)), &verbs::TURN_POST).0);
        assert_eq!(band(&mut room, first.turn), Some(level::UNSTAMPED), "stated {stated}, the roster read");
    }
    let mut room = a_room();
    let stream = begin_in(&mut room);
    append_in(&mut room, stream.stream, "a stream's first words");
    let ends = room.frame(&StreamEndArgs { stream: stream.stream });
    let ended: StreamEnded = decode(&done(room.vault.call(None, verbs::STREAM_FINISH, ends, room.place), &verbs::STREAM_FINISH).0);
    let posted = ended.posted.expect("the finish posts the room's first turn");
    assert_eq!(band(&mut room, posted.turn), Some(level::UNSTAMPED), "the finish read the roster for the stream's writer");
}

// Sentence 2: once_for by author, then for all.
#[test]
fn a_second_answer_with_once_for_is_refused_already_answered_naming_the_first_by_author_and_for_all() {
    let mut room = a_room();
    let member_a = room.person("member-a", Some(History::Full));
    let member_b = room.person("member-b", Some(History::Full));
    let asked = room.posted(None, room.placing(None), "a question");
    let on = room.placing(Some(asked.turn));
    let once = |scope| TurnPlacing { once_for: Some(OnceFor { turn: asked.turn, scope }), ..on.clone() };
    let first = room.posted(Some(&member_a), once(OnceScope::Author), "member-a's answer");
    let again = refused(room.post_as(Some(&member_a), once(OnceScope::Author), "member-a again", None, None));
    assert!(again.word == words::ALREADY_ANSWERED && again.why.ends_with(&first.turn.to_hex()), "{again:?}");
    let all = room.posted(Some(&member_b), once(OnceScope::All), "member-b for all");
    let late = refused(room.post_as(None, once(OnceScope::All), "the Owner for all", None, None));
    assert!(late.word == words::ALREADY_ANSWERED && late.why.ends_with(&all.turn.to_hex()), "{late:?}");
}

// Sentence 4: a turn that regenerates another leaves the old turn readable, and the replies of their parent give both.
#[test]
fn a_turn_that_regenerates_another_leaves_the_old_one_readable_and_the_replies_of_their_parent_give_both() {
    let mut room = a_room();
    let asked = room.posted(None, room.placing(None), "a question");
    let old = room.posted(None, room.placing(Some(asked.turn)), "a first answer");
    let again = room.posted(None, TurnPlacing { regenerates: Some(old.turn), ..room.placing(Some(asked.turn)) }, "a second answer");
    let replies: RepliesPage = room.read(None, verbs::READ_REPLIES, &ReadRepliesArgs { room: room.room, turn: asked.turn, after: None, rows: None });
    assert_eq!(replies.replies.iter().map(|t| t.turn).collect::<Vec<_>>(), [old.turn, again.turn]);
}

// Sentence 6, as far as today's erase: erasing a turn through the core's erase takes its message and the pack's
// rows under it; its words stay in no stored row.
#[test]
fn erasing_a_turn_takes_its_messages_and_the_packs_rows_under_it_and_its_words_stay_nowhere() {
    let mut room = a_room();
    let asked = room.posted(None, room.placing(None), "a question");
    let answer = room.posted(None, TurnPlacing { once_for: Some(OnceFor { turn: asked.turn, scope: OnceScope::All }), ..room.placing(Some(asked.turn)) }, "words to be erased");
    let quote = QuoteArgs { message: answer.messages[0], start: 0, end: 5 };
    let on_answer: Posted = decode(&done(room.post_as(None, room.placing(Some(answer.turn)), "a reply to the answer", Some(quote), None), &verbs::TURN_POST).0);
    let strips = |room: &mut Room| -> Vec<(StripState, Option<String>)> {
        let page: RepliesPage = room.read(None, verbs::READ_REPLIES, &ReadRepliesArgs { room: room.room, turn: answer.turn, after: None, rows: None });
        page.strips.into_iter().map(|strip| (strip.state, strip.text)).collect()
    };
    assert_eq!(strips(&mut room), [(StripState::Fresh, Some("words".to_string()))], "the reply's strip shows the quoted words");
    let answer_key = turn_row_key(room.room, answer.turn).key;
    let under = |rows: Vec<(RowKey, Row)>| rows.iter().filter(|(key, _)| key.key.starts_with(&answer_key)).count();
    assert_eq!(under(room.rows_of(&kinds::LINE)), 1, "the answer's main-child row stands under it");
    room.vault.erase(&turn_row_key(room.room, answer.turn), room.place);
    assert!(room.vault.tables_holding(b"words to be erased").is_empty(), "the words are in no stored row");
    assert_eq!((under(room.rows_of(&kinds::LINE)), under(room.rows_of(&TABLE_MESSAGE))), (0, 0), "its line row and its message went with it");
    assert!(room.rows_of(&TABLE_TURN).iter().any(|(key, _)| *key == turn_row_key(room.room, on_answer.turn)), "a reply that follows it stands: its own words");
    // The erased turn names nothing now: no reply and no strip of it is read, and the reply that quoted it is served
    // with no quote and no follows naming it.
    assert!(strips(&mut room).is_empty(), "no strip of the erased turn is read");
    let reply: pack_talk::forms::TurnRead = room.read(None, verbs::READ_TURN, &pack_talk::forms::ReadTurnArgs { room: room.room, turn: on_answer.turn });
    let reply = reply.turn.expect("the reply stands");
    assert!(reply.row.follows.is_none() && reply.messages.iter().all(|m| m.row.quote.is_none()), "{reply:?}");
    assert!(room.rows_of(&TABLE_TURN).iter().all(|(key, _)| *key != turn_row_key(room.room, answer.turn)));
    let again = room.posted(None, TurnPlacing { once_for: Some(OnceFor { turn: asked.turn, scope: OnceScope::All }), ..room.placing(Some(asked.turn)) }, "a new answer");
    assert_ne!(again.turn, answer.turn, "an erased answer shuts no once-for for ever");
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

// Sentences 3 and 8 by the deadline: the core's limit today. The deadline's firing is the pack's own act, and the
// core's roster read answers no roster to it, so the firing finds the writer of no room and arms the same deadline
// again: the text stays saved under its writer (need TALK-N5).
#[test]
fn todays_limit_the_deadlines_firing_reads_no_roster_in_the_packs_own_act_so_the_text_waits_saved() {
    let mut room = a_room();
    let last = three_parts_then_a_reopen(&mut room);
    let wait = last.idle_at.0 + 1_000 - room.vault.now();
    room.vault.tick_after(wait);
    room.vault.ticks(2);
    assert!(room.room_page(None).turns.is_empty(), "no turn is written by the firing");
    assert_eq!((room.rows_of(&kinds::STREAM).len(), room.rows_of(&kinds::STREAM_PART).len()), (1, 3), "the stream and its three parts stand");
}

// Sentence 9, the written half: a request turn of talk.turn.ask_again is written, holds no text, takes no hold and
// is followed by no work of the pack's.
#[test]
fn a_request_turn_of_ask_again_is_written_with_no_text_takes_no_hold_and_starts_no_work() {
    let mut room = a_room();
    let member_a = room.person("member-a", Some(History::Full));
    let asked = room.posted(None, room.placing(None), "a question");
    let answer = PostArgs { placing: room.placing(Some(asked.turn)), parts: vec![PartArgs { text: "half an answer".into(), quote: None }], end: End::Incomplete, level: None };
    let frame = room.frame(&answer);
    let half: Posted = decode(&done(room.vault.call(Some(member_a.key.clone()), verbs::TURN_POST, frame, room.place), &verbs::TURN_POST).0);
    let owed = |rows: &[(RowKey, Row)]| ["line.hold", "gate.held", "run.journal", "run.pack_work"].map(|table| rows.iter().filter(|(key, _)| key.table.as_str() == table).count());
    let before = room.vault.stored_rows();
    room.vault.reopen();
    let ask = AskAgainArgs { room: room.room, ask: AskAgain { turn: half.turn, how: AskHow::GoOn } };
    let frame = room.frame(&ask);
    let request: Posted = decode(&done(room.vault.call(None, verbs::TURN_ASK_AGAIN, frame, room.place), &verbs::TURN_ASK_AGAIN).0);
    let after = room.vault.stored_rows();
    room.vault.reopen();
    assert_eq!(owed(&before), owed(&after), "no hold, no held act, no journalled effect, no work of the pack's");
    let page = room.room_page(None);
    let seen = page.turns.iter().find(|t| t.turn == request.turn).expect("the request turn is written");
    assert!(seen.messages.is_empty() && seen.row.asks_again.is_some() && seen.row.addressed_to == [member_a.person.0], "{seen:?}");
    assert!(room.vault.ticks(3).iter().all(|receipt| receipt.actor.kind != core_pack_api::decls::grant::HolderKind::Pack), "no work of the pack's follows");
}

// Sentence 7 for a posted turn: a turn whose text holds a planted secret meets the core's write-time scan before it
// is stored, and nothing of the post is written.
#[test]
fn a_turn_whose_text_holds_a_planted_secret_meets_the_cores_scan_and_nothing_of_the_post_is_stored() {
    let mut room = a_room();
    // A value of the scan's pattern for an access key id, put together here so that no file holds one.
    let planted = format!("AKIA{}", "STANDIN0".repeat(2));
    let refusal = refused(room.post_as(None, room.placing(None), &format!("my key is {planted}"), None, None));
    assert!(refusal.word.as_str().starts_with("secret."), "the core's scan refuses the put: {refusal:?}");
    assert!(room.vault.tables_holding(planted.as_bytes()).is_empty(), "no stored row holds the planted value");
    assert!(room.rows_of(&TABLE_TURN).is_empty() && room.rows_of(&TABLE_CONVERSATION).is_empty(), "no row of the post was written");
}

// The refusal that leaves no caller stuck, and the head's id told to nobody it is not shown to (the second reading's
// HIGH line): a member shown no turn reads NO head id, posts with none (the plan takes this machine's head) and goes
// on with the line; when the head's turn is erased, a member reads no head id either, moves the head from none onto a
// turn shown to them, and posts on the line again.
#[test]
fn a_member_reads_the_heads_id_only_when_its_turn_is_shown_and_with_none_posts_on_the_line_and_moves_the_head_off_an_erased_one() {
    let mut room = a_room();
    let a = room.posted(None, room.placing(None), "a");
    let member = room.person("member-a", Some(History::FromNow));
    let first = room.room_page(Some(&member));
    assert!(first.turns.is_empty() && first.head.is_none(), "a member shown no turn reads no head id: {first:?}");
    let own = room.posted(Some(&member), room.placing(None), "the first words of member-a");
    assert!(own.head_moved && own.head == Some(own.turn), "posted with none, on this machine's head, and the head moved: {own:?}");
    let stored = room.rows_of(&TABLE_TURN).into_iter().find(|(key, _)| *key == turn_row_key(room.room, own.turn)).expect("the turn is stored");
    assert_eq!(stored.1.read_in_form::<TurnBody>().expect("its form").follows.map(|t| t.0), Some(a.turn), "it follows the head it was not shown");
    let b = room.posted(None, room.placing(Some(own.turn)), "b");
    assert_eq!(room.room_page(Some(&member)).head, Some(b.turn), "a head whose turn is shown is named");
    room.vault.erase(&turn_row_key(room.room, b.turn), room.place);
    let page = room.room_page(Some(&member));
    assert!(page.head.is_none(), "the head's turn erased: no head id is read: {page:?}");
    let frame = room.frame(&HeadMoveArgs { room: room.room, from: None, to: own.turn });
    done(room.vault.call(Some(member.key.clone()), verbs::HEAD_MOVE, frame, room.place), &verbs::HEAD_MOVE);
    assert_eq!(room.room_page(Some(&member)).head, Some(own.turn), "the head moved off the erased turn");
    let c = room.posted(Some(&member), room.placing(Some(own.turn)), "c");
    assert!(c.head_moved, "and the line goes on from the turn that stands");
}

// An id this act was not shown (it stands unseen, it was erased, or it never was) is refused BEFORE the commit with
// ONE word and one text for all three, whichever way it is named: a post's parent, a once-for turn, a thread's
// anchor, ask_again's turn, a head move's target.
#[test]
fn a_turn_this_act_is_not_shown_is_refused_before_the_commit_with_one_word_for_unseen_erased_and_unknown_alike() {
    let mut room = a_room();
    let a = room.posted(None, room.placing(None), "a");
    let unseen = room.posted(None, TurnPlacing { ..room.placing(Some(a.turn)) }, "written before member-a came");
    let member = room.person("member-a", Some(History::FromNow));
    let shown = room.posted(None, room.placing(None), "written after member-a came");
    let erased = room.posted(None, room.placing(Some(shown.turn)), "to be erased");
    room.vault.erase(&turn_row_key(room.room, erased.turn), room.place);
    let unknown = Id::of(TEST, &[b"no turn at all"]);
    let three = [unseen.turn, erased.turn, unknown];
    let post_way = |room: &mut Room, placing: TurnPlacing| (verbs::TURN_POST, room.frame(&PostArgs { placing, parts: vec![PartArgs { text: "words".into(), quote: None }], end: End::Complete, level: None }));
    let ways: Vec<Box<dyn Fn(&mut Room, Id) -> (Name, ActInput)>> = vec![
        Box::new(move |room: &mut Room, id: Id| post_way(room, room.placing(Some(id)))),
        Box::new(move |room: &mut Room, id: Id| post_way(room, TurnPlacing { once_for: Some(OnceFor { turn: id, scope: OnceScope::Author }), ..room.placing(Some(shown.turn)) })),
        Box::new(move |room: &mut Room, id: Id| post_way(room, TurnPlacing { thread: Some(id), ..room.placing(Some(id)) })),
        Box::new(|room: &mut Room, id: Id| (verbs::TURN_ASK_AGAIN, room.frame(&AskAgainArgs { room: room.room, ask: AskAgain { turn: id, how: AskHow::MakeAgain } }))),
        Box::new(|room: &mut Room, id: Id| (verbs::HEAD_MOVE, room.frame(&HeadMoveArgs { room: room.room, from: None, to: id }))),
    ];
    for (n, way) in ways.iter().enumerate() {
        let answers: Vec<(Name, String)> = three
            .iter()
            .map(|id| {
                let (verb, frame) = way(&mut room, *id);
                let refusal = refused(room.vault.call(Some(member.key.clone()), verb, frame, room.place));
                (refusal.word, refusal.why)
            })
            .collect();
        assert!(answers.iter().all(|answer| *answer == answers[0]) && answers[0].0 == words::LINK_REFUSED, "way {n}: {answers:?}");
        assert!(three.iter().all(|id| !answers[0].1.contains(&id.to_hex())), "way {n} names no id: {answers:?}");
    }
    // The twin for a MESSAGE id: a post's `answers` names a message this act is shown, or meets the same one refusal.
    let unknown_message = Id::of(TEST, &[b"no message at all"]);
    let answers: Vec<(Name, String)> = [unseen.messages[0], erased.messages[0], unknown_message]
        .iter()
        .map(|id| refused(room.post_as(Some(&member), TurnPlacing { answers: Some(*id), ..room.placing(Some(shown.turn)) }, "words", None, None)))
        .map(|refusal| (refusal.word, refusal.why))
        .collect();
    assert!(answers.iter().all(|answer| *answer == answers[0]) && answers[0].0 == words::LINK_REFUSED, "answers: {answers:?}");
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

// talk.head goes with the conversation: after the conversation's erase no head stands and no head id is read. The
// conversation's key stays shut by the core's erase (an erased key stays shut), so a post after it is refused by the
// core and names no turn of what was erased.
#[test]
fn after_the_conversations_erase_no_head_stands_and_a_post_meets_the_cores_shut_key() {
    let mut room = a_room();
    let a = room.posted(None, room.placing(None), "a");
    let b = room.posted(None, room.placing(Some(a.turn)), "b");
    room.vault.erase(&pack_talk::kept_forms::conversation_row_key(room.room), room.place);
    assert!(room.rows_of(&kinds::HEAD).is_empty(), "the head went with the conversation");
    assert!(room.room_page(None).head.is_none());
    let refusal = refused(room.post_as(None, room.placing(None), "a new first turn", None, None));
    assert!(refusal.word.as_str() == "memory.row_erased" && [a.turn, b.turn].iter().all(|t| !refusal.why.contains(&t.to_hex())), "{refusal:?}");
}

// The core's limit today (TALK-N6, the served floor's run 2): the act of every turn after a room's first reads the
// pack's head row, a plain row served at the unstamped floor, so the turn is stamped at least SENSITIVE though its
// author stated PUBLIC. It fails closed: higher than stated, never lower.
#[test]
fn todays_limit_every_turn_after_a_rooms_first_is_stamped_at_least_sensitive_because_its_act_read_the_head_row() {
    let mut room = a_room();
    let public = |room: &mut Room, head: Option<Id>| -> Posted { decode(&done(room.post_as(None, room.placing(head), "plain words", None, Some(level::PUBLIC)), &verbs::TURN_POST).0) };
    let first = public(&mut room, None);
    let second = public(&mut room, Some(first.turn));
    let band = |room: &mut Room, turn: Id| room.rows_of(&TABLE_TURN).into_iter().find(|(key, _)| *key == turn_row_key(room.room, turn)).and_then(|(_, row)| row.read_in_form::<TurnBody>().ok()).map(|body| body.level);
    assert_eq!((band(&mut room, first.turn), band(&mut room, second.turn)), (Some(level::PUBLIC), Some(level::UNSTAMPED)));
}

// talk.session.close: the room's open session ends (a row of its own under the session's key: a session row is born
// once); the next turn opens a new session.
#[test]
fn a_closed_session_takes_no_more_turns_and_the_next_turn_opens_a_new_session() {
    let mut room = a_room();
    let a = room.posted(None, room.placing(None), "in the first session");
    let frame = room.frame(&SessionCloseArgs { room: room.room });
    let closed: SessionClosed = decode(&done(room.vault.call(None, verbs::SESSION_CLOSE, frame, room.place), &verbs::SESSION_CLOSE).0);
    assert_eq!(closed.session, Some(a.session));
    let b = room.posted(None, room.placing(Some(a.turn)), "in a new session");
    assert_ne!(b.session, a.session);
    assert_eq!(room.rows_of(&TABLE_SESSION).len(), 2, "two sessions, each born once");
}

// A member of a private thread (Scope's, at a place of its own, off a trunk turn), at the ROOM's place, posts on the
// trunk and reads the trunk: the post lands at the room's place and every member reads it. This turns the pin of
// talk-5 (TALK-N8) that such a member's room page holds the thread's turns, so a trunk post of theirs would be refused
// at the room's place: the core serves a kept row only to an act whose place its place holds (the keeper's third
// run, THE PLAN'S READ), and the plan reads with no filter of its own. At the thread's place the trunk is served to
// no act (a read of the thread answers as for no turn). No thread turn can be written today to show from the other
// side (TALK-N10, pinned below). A post at the thread's place that names no thread is refused the same way: its act
// is shown no trunk turn and no head, so it writes no trunk turn at the thread's place and moves no head there.
#[test]
fn a_member_of_a_private_thread_posts_on_the_trunk_and_reads_it_at_the_rooms_place_and_the_threads_place_is_served_no_trunk_turn() {
    let mut room = a_room();
    let member_a = room.person("member-a", Some(History::Full));
    let member_b = room.person("member-b", Some(History::Full));
    let anchor = room.posted(None, room.placing(None), "the trunk turn");
    let thread_place = room.private_thread(b"a private word", &member_a);
    let trunk = room.posted(Some(&member_a), room.placing(Some(anchor.turn)), "on the trunk");
    let stored = room.rows_of(&TABLE_TURN).into_iter().find(|(key, _)| *key == turn_row_key(room.room, trunk.turn)).expect("the trunk post is stored");
    assert_eq!(stored.1.place, room.place, "the trunk post lands at the room's place");
    for who in [&member_a, &member_b] {
        let page = room.room_page(Some(who));
        assert_eq!(page.turns.iter().map(|t| t.turn).collect::<Vec<_>>(), [anchor.turn, trunk.turn], "{page:?}");
    }
    let frame = ActInput { args: postcard::to_allocvec(&ReadRoomArgs { room: room.room, after: None, rows: None, order: None, limit: None }).expect("plain data"), ..ActInput::default() };
    let at_the_thread: RoomPage = decode(&done(room.vault.call(Some(member_a.key.clone()), verbs::READ_ROOM, frame, thread_place), &verbs::READ_ROOM).0);
    assert!(at_the_thread.turns.is_empty() && at_the_thread.head.is_none(), "the room read at the thread's place is served no trunk turn: {at_the_thread:?}");
    let no_thread = room.post_in_thread(&member_a, thread_place, room.placing(None), "a trunk turn at the thread's place");
    let turns_at_the_thread = room.rows_of(&TABLE_TURN).into_iter().filter(|(_, row)| row.place == thread_place).count();
    assert_eq!(turns_at_the_thread, 0, "no trunk turn is written at the thread's place: {no_thread:?}");
    assert_eq!(room.room_page(Some(&member_b)).head, Some(trunk.turn), "the room's head stays on the trunk");
}

// The core's limit today (the keeper's third run, LIMITS): a post in a private thread off a turn written at the ROOM's
// place is refused before the commit. Its act, at the thread's place, is served no turn of the room's place, so the
// plan reads no anchor: the head and thread it names are "no turn this act is shown" (talk.link_refused). The plan
// cannot do without that read for a thread's first post (no row of the thread names the anchor yet, and only it
// tells a trunk turn of this room from an id the writer was not shown); a read by key would meet the place floor
// (gate.kept_row_outside_its_reading). Need TALK-N10.
#[test]
fn todays_limit_a_post_in_a_private_thread_off_a_turn_at_the_rooms_place_is_refused_before_the_commit() {
    let mut room = a_room();
    let member_a = room.person("member-a", Some(History::Full));
    let anchor = room.posted(None, room.placing(None), "the trunk turn");
    let thread_place = room.private_thread(b"a private word", &member_a);
    let in_thread = TurnPlacing { thread: Some(anchor.turn), ..room.placing(Some(anchor.turn)) };
    let refusal = refused(room.post_in_thread(&member_a, thread_place, in_thread, "for the thread alone"));
    assert!(refusal.word == words::LINK_REFUSED && !refusal.why.contains(&anchor.turn.to_hex()), "{refusal:?}");
    assert_eq!(room.rows_of(&TABLE_TURN).len(), 1, "nothing of the post is written");
}

// A post's answer names this machine's head only when its turn is shown to the act: a writer who goes on with their
// own turn while the head stands on a turn they are not shown reads no head id in the answer.
#[test]
fn a_posts_answer_names_no_head_whose_turn_the_writer_is_not_shown() {
    let mut room = a_room();
    let a = room.posted(None, room.placing(None), "a");
    let member = room.person("member-a", Some(History::FromNow));
    let args = PostArgs { placing: room.placing(None), parts: vec![PartArgs { text: "so far".into(), quote: None }], end: End::Incomplete, level: None };
    let frame = room.frame(&args);
    let own: Posted = decode(&done(room.vault.call(Some(member.key.clone()), verbs::TURN_POST, frame, room.place), &verbs::TURN_POST).0);
    let frame = room.frame(&HeadMoveArgs { room: room.room, from: Some(own.turn), to: a.turn });
    done(room.vault.call(None, verbs::HEAD_MOVE, frame, room.place), &verbs::HEAD_MOVE);
    let more = room.posted(Some(&member), TurnPlacing { continues: Some(own.turn), ..room.placing(Some(own.turn)) }, " and the rest");
    assert!(more.turn == own.turn && more.head.is_none(), "the head's turn is not shown to member-a: {more:?}");
}

// A stream's begin reads no turn, so the head it names is judged when its text is handed over: a head this act is not
// shown (here one that never was) tells nothing; the text goes on from this machine's head.
#[test]
fn a_streams_text_whose_named_head_is_not_shown_goes_on_from_this_machines_head_and_tells_nothing_of_that_id() {
    let mut room = a_room();
    let a = room.posted(None, room.placing(None), "a");
    let unknown = Id::of(TEST, &[b"no turn at all"]);
    let args = StreamBeginArgs { placing: room.placing(Some(unknown)), quote: None };
    let frame = room.frame(&args);
    let stream: StreamSeen = decode(&done(room.vault.call(None, verbs::STREAM_BEGIN, frame, room.place), &verbs::STREAM_BEGIN).0);
    append_in(&mut room, stream.stream, "the streamed words");
    let frame = room.frame(&StreamEndArgs { stream: stream.stream });
    let ended: StreamEnded = decode(&done(room.vault.call(None, verbs::STREAM_FINISH, frame, room.place), &verbs::STREAM_FINISH).0);
    let posted = ended.posted.expect("the finish posts the turn");
    let stored = room.rows_of(&TABLE_TURN).into_iter().find(|(key, _)| *key == turn_row_key(room.room, posted.turn)).expect("the turn is stored");
    assert_eq!(stored.1.read_in_form::<TurnBody>().expect("its form").follows.map(|t| t.0), Some(a.turn), "it follows this machine's head");
}

// Every id a served row names is one the reader is shown: a turn's follows, thread, answers, regenerates, once_for,
// asks_again and started_session, and a message's parent, answers and quote. A member not shown the head posts with
// none (the act is shown no turn of the trunk, so the post goes on from this machine's head), reads the room, and
// learns neither that head's id nor that it stood: their own turn is served following nothing.
#[test]
fn a_member_not_shown_the_head_posts_and_reads_no_id_of_a_turn_they_are_not_shown_in_any_link_of_a_row() {
    let mut room = a_room();
    let a = room.posted(None, room.placing(None), "a");
    let member = room.person("member-a", Some(History::FromNow));
    let own = room.posted(Some(&member), room.placing(None), "the first words of member-a");
    assert!(own.head == Some(own.turn) && own.messages.iter().all(|m| *m != a.messages[0]), "{own:?}");
    let page = room.room_page(Some(&member));
    assert_eq!(page.head, Some(own.turn));
    let turns: std::collections::BTreeSet<Id> = page.turns.iter().map(|t| t.turn).collect();
    let messages: std::collections::BTreeSet<Id> = page.turns.iter().flat_map(|t| t.messages.iter().map(|m| m.message)).collect();
    for seen in &page.turns {
        let row = &seen.row;
        let named_turns = [row.follows, row.thread, row.regenerates, row.once_for.map(|o| o.turn), row.asks_again.map(|a| a.turn)];
        assert!(named_turns.iter().flatten().all(|id| turns.contains(id)), "a turn's link names a turn not shown: {row:?}");
        assert!(row.answers.iter().all(|id| messages.contains(id)), "{row:?}");
        for message in &seen.messages {
            let named = [message.row.parent, message.row.answers, message.row.quote.map(|q| q.message)];
            assert!(named.iter().flatten().all(|id| messages.contains(id)), "a message's link names a message not shown: {message:?}");
        }
    }
    assert!(page.turns.iter().all(|t| t.row.follows != Some(a.turn)), "the hidden head's id is served nowhere");
}

// A post that is not shown this machine's head, by an act that is shown a turn of the trunk, is refused BEFORE the
// commit with the one word and one text, whether that head stands unseen or was erased (so the commit never tells
// which), and the text names the way off: talk.head.move from none onto a turn the writer is shown. A stream's text
// whose named head is not shown, while this machine's head is not shown either, is refused the same at its finish.
#[test]
fn a_post_not_shown_the_head_while_shown_a_trunk_turn_is_refused_before_the_commit_alike_for_a_hidden_and_an_erased_head() {
    let mut room = a_room();
    let old = room.posted(None, room.placing(None), "before member-a came");
    let member = room.person("member-a", Some(History::FromNow));
    let shown = room.posted(None, room.placing(None), "after member-a came");
    let owner_moves = |room: &mut Room, from: Id, to: Id| {
        let frame = room.frame(&HeadMoveArgs { room: room.room, from: Some(from), to });
        done(room.vault.call(None, verbs::HEAD_MOVE, frame, room.place), &verbs::HEAD_MOVE);
    };
    owner_moves(&mut room, shown.turn, old.turn);
    let hidden = refused(room.post_as(Some(&member), room.placing(None), "on a hidden head", None, None));
    let unknown = Id::of(TEST, &[b"no turn at all"]);
    let frame = room.frame(&StreamBeginArgs { placing: room.placing(Some(unknown)), quote: None });
    let stream: StreamSeen = decode(&done(room.vault.call(Some(member.key.clone()), verbs::STREAM_BEGIN, frame, room.place), &verbs::STREAM_BEGIN).0);
    let frame = room.frame(&StreamAppendArgs { stream: stream.stream, text: "streamed words".into() });
    done(room.vault.call(Some(member.key.clone()), verbs::STREAM_APPEND, frame, room.place), &verbs::STREAM_APPEND);
    let frame = room.frame(&StreamEndArgs { stream: stream.stream });
    let streamed = refused(room.vault.call(Some(member.key.clone()), verbs::STREAM_FINISH, frame, room.place));
    owner_moves(&mut room, old.turn, shown.turn);
    let erased = room.posted(None, room.placing(Some(shown.turn)), "to be erased");
    room.vault.erase(&turn_row_key(room.room, erased.turn), room.place);
    let gone = refused(room.post_as(Some(&member), room.placing(None), "on an erased head", None, None));
    assert_eq!(hidden.word, words::LINK_REFUSED, "{hidden:?}");
    assert!((hidden.word.clone(), hidden.why.clone()) == (gone.word.clone(), gone.why.clone()) && (streamed.word.clone(), streamed.why.clone()) == (gone.word.clone(), gone.why.clone()), "{hidden:?} {gone:?} {streamed:?}");
    assert!(hidden.why.contains("talk.head.move") && [old.turn, erased.turn].iter().all(|t| !hidden.why.contains(&t.to_hex())), "{hidden:?}");
    let frame = room.frame(&HeadMoveArgs { room: room.room, from: None, to: shown.turn });
    done(room.vault.call(Some(member.key.clone()), verbs::HEAD_MOVE, frame, room.place), &verbs::HEAD_MOVE);
    assert_eq!(room.room_page(Some(&member)).head, Some(shown.turn), "the head is read again");
    let on = room.posted(Some(&member), room.placing(Some(shown.turn)), "on the head moved off");
    assert!(on.head_moved && on.head == Some(on.turn), "the way off works: {on:?}");
}

// talk.session.idle_after is in SECONDS: two posts 2 s apart sit in one session, and a post after more than its
// 1,200 s of quiet opens a new one.
#[test]
fn two_posts_two_seconds_apart_sit_in_one_session_and_a_post_after_the_quiet_of_talk_session_idle_after_opens_a_new_one() {
    let mut room = a_room();
    let a = room.posted(None, room.placing(None), "a");
    room.vault.machine.later(2_000);
    let b = room.posted(None, room.placing(Some(a.turn)), "b, two seconds later");
    assert_eq!(b.session, a.session, "2 s of quiet is no new session");
    // The key's default, 1,200 s (the brief's section 2), in the clock's milliseconds.
    room.vault.machine.later(1_200_000 + 1_000);
    let c = room.posted(None, room.placing(Some(b.turn)), "c, after the quiet");
    assert_ne!(c.session, b.session, "after the quiet a new session opens");
}

// talk.thread.fresh_for (604,800 s) is read where the brief uses it: a thread whose last turn is younger than it reads
// as live, and after that quiet it reads as not live.
#[test]
fn a_thread_reads_as_live_until_its_last_turn_is_older_than_talk_thread_fresh_for() {
    let mut room = a_room();
    let anchor = room.posted(None, room.placing(None), "the trunk turn");
    room.posted(None, TurnPlacing { thread: Some(anchor.turn), ..room.placing(Some(anchor.turn)) }, "in the thread");
    let thread = |room: &mut Room| -> ThreadPage { room.read(None, verbs::READ_THREAD, &ReadThreadArgs { room: room.room, thread: anchor.turn, after: None, rows: None }) };
    let fresh = thread(&mut room);
    assert!(fresh.live && fresh.count == 1, "{fresh:?}");
    // The key's default, 604,800 s, in the clock's milliseconds.
    room.vault.machine.later(604_800_000 + 1_000);
    assert!(!thread(&mut room).live, "after the quiet the thread is no longer live");
}

// A read whose subject is a turn this act is not shown answers as for an id that never was: the replies of a hidden
// turn are none (so no read tells that a shown turn follows it), and a span from it is refused as from no turn.
#[test]
fn a_read_whose_subject_is_a_turn_this_act_is_not_shown_answers_as_for_an_id_that_never_was() {
    let mut room = a_room();
    let a = room.posted(None, room.placing(None), "a");
    let member = room.person("member-a", Some(History::FromNow));
    let own = room.posted(Some(&member), room.placing(None), "the first words of member-a");
    let unknown = Id::of(TEST, &[b"no turn at all"]);
    let replies = |room: &mut Room, turn: Id| -> Vec<Id> {
        let page: RepliesPage = room.read(Some(&member), verbs::READ_REPLIES, &ReadRepliesArgs { room: room.room, turn, after: None, rows: None });
        page.replies.iter().map(|t| t.turn).collect()
    };
    assert_eq!((replies(&mut room, a.turn), replies(&mut room, unknown)), (Vec::new(), Vec::new()), "no reply of a turn not shown is named");
    let span = |room: &mut Room, after: Id| {
        let frame = ActInput { args: postcard::to_allocvec(&ReadSpanArgs { room: room.room, after, through: own.turn, session: None, include_forks: false }).expect("plain data"), ..ActInput::default() };
        let refusal = refused(room.vault.call(Some(member.key.clone()), verbs::READ_SPAN, frame, room.place));
        (refusal.word, refusal.why)
    };
    assert_eq!(span(&mut room, a.turn), span(&mut room, unknown), "a span from a hidden turn is refused as from no turn");
}

// A head move marks the line only under parents this act is shown: the line is the act's own view. A move from none
// onto a shown turn writes no talk.line row under a turn the mover is not shown (that row stays as another reader's
// view left it, not even put again), and the move lands alike whether that turn stands unseen or was erased.
#[test]
fn a_head_move_from_none_writes_no_line_row_under_a_turn_the_mover_is_not_shown_and_lands_alike_for_a_hidden_and_an_erased_one() {
    let mut room = a_room();
    let old = room.posted(None, room.placing(None), "before member-a came");
    let member = room.person("member-a", Some(History::FromNow));
    let shown = room.posted(None, room.placing(None), "after member-a came");
    let owner_moves = |room: &mut Room, from: Id, to: Id| {
        let frame = room.frame(&HeadMoveArgs { room: room.room, from: Some(from), to });
        done(room.vault.call(None, verbs::HEAD_MOVE, frame, room.place), &verbs::HEAD_MOVE);
    };
    let line_under_old = |room: &mut Room| -> Option<(Id, Id)> {
        let key = pack_talk::turn_plan::line_key(room.room, old.turn);
        room.rows_of(&kinds::LINE).into_iter().find(|(k, _)| *k == key).map(|(_, row)| (postcard::from_bytes(&row.body).expect("the line names a turn"), row.version()))
    };
    owner_moves(&mut room, shown.turn, old.turn);
    let before = line_under_old(&mut room);
    assert_eq!(before.map(|(child, _)| child), Some(shown.turn), "the owner's post marked the line under the old turn");
    let member_moves = |room: &mut Room| {
        let frame = room.frame(&HeadMoveArgs { room: room.room, from: None, to: shown.turn });
        room.vault.call(Some(member.key.clone()), verbs::HEAD_MOVE, frame, room.place)
    };
    done(member_moves(&mut room), &verbs::HEAD_MOVE);
    assert_eq!(room.room_page(Some(&member)).head, Some(shown.turn), "the head moved off the hidden turn");
    assert_eq!(line_under_old(&mut room), before, "no line row is written under a turn the mover is not shown");
    owner_moves(&mut room, shown.turn, old.turn);
    room.vault.erase(&turn_row_key(room.room, old.turn), room.place);
    done(member_moves(&mut room), &verbs::HEAD_MOVE);
    assert_eq!(room.room_page(Some(&member)).head, Some(shown.turn), "the move off an erased turn lands as off a hidden one");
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

// A cancel whose text meets a head its writer is not shown refuses and KEEPS the text, as a finish does: the writer
// moves the head off with talk.head.move and the finish then posts the text whole.
#[test]
fn a_streams_cancel_on_a_head_its_writer_is_not_shown_keeps_the_text_and_after_a_head_move_the_finish_posts_it() {
    let mut room = a_room();
    let old = room.posted(None, room.placing(None), "before member-a came");
    let member = room.person("member-a", Some(History::FromNow));
    let shown = room.posted(None, room.placing(None), "after member-a came");
    let frame = room.frame(&HeadMoveArgs { room: room.room, from: Some(shown.turn), to: old.turn });
    done(room.vault.call(None, verbs::HEAD_MOVE, frame, room.place), &verbs::HEAD_MOVE);
    let unknown = Id::of(TEST, &[b"no turn at all"]);
    let frame = room.frame(&StreamBeginArgs { placing: room.placing(Some(unknown)), quote: None });
    let stream: StreamSeen = decode(&done(room.vault.call(Some(member.key.clone()), verbs::STREAM_BEGIN, frame, room.place), &verbs::STREAM_BEGIN).0);
    let frame = room.frame(&StreamAppendArgs { stream: stream.stream, text: "the words a cancel keeps".into() });
    done(room.vault.call(Some(member.key.clone()), verbs::STREAM_APPEND, frame, room.place), &verbs::STREAM_APPEND);
    let ends = room.frame(&StreamEndArgs { stream: stream.stream });
    let cancel = refused(room.vault.call(Some(member.key.clone()), verbs::STREAM_CANCEL, ends.clone(), room.place));
    assert!(cancel.word == words::LINK_REFUSED && cancel.why.contains("talk.head.move"), "{cancel:?}");
    let frame = room.frame(&HeadMoveArgs { room: room.room, from: None, to: shown.turn });
    done(room.vault.call(Some(member.key.clone()), verbs::HEAD_MOVE, frame, room.place), &verbs::HEAD_MOVE);
    let ended: StreamEnded = decode(&done(room.vault.call(Some(member.key.clone()), verbs::STREAM_FINISH, ends, room.place), &verbs::STREAM_FINISH).0);
    assert!(ended.posted.is_some(), "the text was kept and the finish posts it");
    assert!(texts(&room.room_page(Some(&member))).iter().any(|t| t == "the words a cancel keeps"));
}

// A stream's text whose quoted message is gone from its writer's view (erased here; one hidden meets the same word)
// can never be posted: its finish is refused and the text stays; its cancel drops it and says so in its answer's
// word, so no writer is left with a text that neither end will take.
#[test]
fn a_streams_cancel_drops_a_text_whose_quoted_message_is_gone_and_its_answer_ends_in_talk_dropped() {
    let mut room = a_room();
    let a = room.posted(None, room.placing(None), "the quoted words");
    let q = room.posted(None, room.placing(Some(a.turn)), "the head");
    let quote = QuoteArgs { message: a.messages[0], start: 0, end: 3 };
    let frame = room.frame(&StreamBeginArgs { placing: room.placing(Some(q.turn)), quote: Some(quote) });
    let stream: StreamSeen = decode(&done(room.vault.call(None, verbs::STREAM_BEGIN, frame, room.place), &verbs::STREAM_BEGIN).0);
    append_in(&mut room, stream.stream, "words that quote an erased turn");
    room.vault.erase(&turn_row_key(room.room, a.turn), room.place);
    let ends = room.frame(&StreamEndArgs { stream: stream.stream });
    assert_eq!(refused(room.vault.call(None, verbs::STREAM_FINISH, ends.clone(), room.place)).word, words::QUOTE_REFUSED, "a finish is refused and the text stays saved");
    let (output, receipt) = done(room.vault.call(None, verbs::STREAM_CANCEL, ends, room.place), &verbs::STREAM_CANCEL);
    assert_eq!((decode::<StreamEnded>(&output), receipt.word), (StreamEnded { posted: None }, Some(receipts::DROPPED)));
    assert!(room.rows_of(&kinds::STREAM).is_empty() && room.rows_of(&kinds::STREAM_PART).is_empty(), "every row of the stream is gone");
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

// `talk.read.asks`: a turn addressed to a person is listed as that person's open ask, in full (its text, its room,
// its asker), and to nobody else; once a turn answers one of its messages it is no longer listed. The asker reads the
// answer in the ask's thread.
#[test]
fn an_ask_addressed_to_a_member_is_listed_in_full_as_its_open_ask_until_an_answer_names_its_message() {
    use pack_talk::forms::{Addressed, OpenAsks};
    let mut room = a_room();
    let lead = room.person("lead", Some(History::Full));
    let owner = room.person("owner", Some(History::Full));
    let asks = |room: &mut Room, who: &LetIn| -> OpenAsks { room.read(Some(who), verbs::READ_ASKS, &()) };
    let first = room.posted(Some(&lead), room.placing(None), "the lead's first words");
    let addressed = TurnPlacing { addressed: vec![Addressed::Person(owner.person.0)], ..room.placing(Some(first.turn)) };
    let ask = room.posted(Some(&lead), addressed, "which pages first");
    let open = asks(&mut room, &owner);
    assert_eq!(open.asks.len(), 1, "{open:?}");
    let listed = &open.asks[0];
    assert_eq!((listed.turn, listed.room, listed.asker, listed.thread, listed.text.as_str(), listed.messages.clone()), (ask.turn, room.room, lead.person.0, None, "which pages first", ask.messages.clone()));
    assert!(asks(&mut room, &lead).asks.is_empty(), "the ask is not addressed to the lead");
    let reply = TurnPlacing { thread: Some(ask.turn), head: Some(ask.turn), answers: Some(ask.messages[0]), ..room.placing(None) };
    let answer = room.posted(Some(&owner), reply, "the receipts first");
    assert!(asks(&mut room, &owner).asks.is_empty(), "the answered ask is no longer open");
    let thread: ThreadPage = room.read(Some(&lead), verbs::READ_THREAD, &ReadThreadArgs { room: room.room, thread: ask.turn, after: None, rows: None });
    assert_eq!(thread.turns.iter().map(|t| t.turn).collect::<Vec<_>>(), [answer.turn]);
    assert_eq!(thread.turns[0].messages[0].text.as_deref(), Some("the receipts first"));
}

// M2-18: the room kit's answer (tools/m2/attach.sh, M2_ANSWER) names the ask's message AND addresses the asker. It
// closes the ask and is no open ask of the asker: an answer is not a question. A turn that addresses the asker and
// answers nothing is still its open ask.
#[test]
fn an_answer_addressed_to_the_asker_closes_the_ask_and_opens_none() {
    use pack_talk::forms::{Addressed, OpenAsks};
    let mut room = a_room();
    let lead = room.person("lead", Some(History::Full));
    let owner = room.person("owner", Some(History::Full));
    let asks = |room: &mut Room, who: &LetIn| -> OpenAsks { room.read(Some(who), verbs::READ_ASKS, &()) };
    let first = room.posted(Some(&lead), room.placing(None), "the lead's first words");
    let addressed = TurnPlacing { addressed: vec![Addressed::Person(owner.person.0)], ..room.placing(Some(first.turn)) };
    let ask = room.posted(Some(&lead), addressed, "how many receipt pages should one turn read?");
    assert_eq!(asks(&mut room, &owner).asks.iter().map(|a| a.turn).collect::<Vec<_>>(), [ask.turn]);
    let reply = TurnPlacing { thread: Some(ask.turn), head: Some(ask.turn), answers: Some(ask.messages[0]), addressed: vec![Addressed::Person(lead.person.0)], ..room.placing(None) };
    room.posted(Some(&owner), reply, "8 at a time");
    assert!(asks(&mut room, &owner).asks.is_empty(), "the answered ask is no longer open");
    let open = asks(&mut room, &lead);
    assert!(open.asks.is_empty(), "the answer addressed to the asker is no ask of the asker: {open:?}");
    let question = TurnPlacing { addressed: vec![Addressed::Person(lead.person.0)], ..room.placing(Some(ask.turn)) };
    let back = room.posted(Some(&owner), question, "and which model reads them?");
    assert_eq!(asks(&mut room, &lead).asks.iter().map(|a| a.turn).collect::<Vec<_>>(), [back.turn], "a turn that answers nothing is an ask");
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

// Row hole-room-newest-door: headers alone, newest first, name the turn each follows, so the room is walked back from
// the page's head; rows 0 stays refused in its own words and names the headers' argument after them.
#[test]
fn headers_newest_first_name_the_turn_each_follows_and_rows_zero_names_the_headers_read() {
    use pack_talk::forms::{BodyLimit, TurnHeader};
    let mut room = a_room();
    let mut turns = Vec::new();
    for i in 0..4 {
        let head = turns.last().copied();
        turns.push(room.posted(None, room.placing(head), &format!("turn {i}\nits second line")).turn);
    }
    let args = ReadRoomArgs { room: room.room, after: None, rows: Some(3), order: Some(RoomOrder::NewestFirst), limit: Some(BodyLimit(0)) };
    let page: RoomPage = room.read(None, verbs::READ_ROOM, &args);
    let headers: &[TurnHeader] = &page.turn_headers;
    assert!(page.turns.is_empty());
    assert_eq!(headers.iter().map(|h| h.turn).collect::<Vec<_>>(), [turns[3], turns[2], turns[1]], "the newest first");
    assert_eq!(headers.iter().map(|h| h.follows).collect::<Vec<_>>(), [Some(turns[2]), Some(turns[1]), Some(turns[0])], "each names the turn it follows");
    assert_eq!(page.head, Some(turns[3]), "the head is the newest turn, where the walk back starts");
    assert_eq!(headers[0].messages[0].text.as_deref(), Some("turn 3"));
    let older: RoomPage = room.read(None, verbs::READ_ROOM, &ReadRoomArgs { after: page.next_after.map(RoomFrom::Read), ..args });
    assert_eq!(older.turn_headers.iter().map(|h| (h.turn, h.follows)).collect::<Vec<_>>(), [(turns[0], None)], "next_after pages toward the older turns");
    let frame = ActInput { args: postcard::to_allocvec(&ReadRoomArgs { rows: Some(0), ..args }).expect("plain data"), ..ActInput::default() };
    let refusal = refused(room.vault.call(None, verbs::READ_ROOM, frame, room.place));
    assert_eq!(refusal.word, words::PAGE_REFUSED);
    assert!(refusal.why.starts_with("page limit must be positive") && refusal.why.contains("`limit` 0"), "{}", refusal.why);
}

/// A page of the room as `who` reads it on `vault` (either machine of the room's vault).
fn page_on(vault: &mut Vault, who: &LetIn, (room, place): (Id, Place)) -> RoomPage {
    let args = ReadRoomArgs { room, after: None, rows: None, order: None, limit: None };
    let frame = ActInput { args: postcard::to_allocvec(&args).expect("plain data"), ..ActInput::default() };
    decode(&done(vault.call(Some(who.key.clone()), verbs::READ_ROOM, frame, place), &verbs::READ_ROOM).0)
}

/// A post by `who` on `vault` after `head`, as the hook posts after the head its read named.
fn posted_on(vault: &mut Vault, who: &LetIn, (room, place): (Id, Place), head: Option<Id>, text: &str) -> Posted {
    let placing = TurnPlacing { room, thread: None, head, answers: None, addressed: Vec::new(), once_for: None, continues: None, regenerates: None, started_session: None };
    let args = PostArgs { placing, parts: vec![PartArgs { text: text.into(), quote: None }], end: End::Complete, level: None };
    decode(&done(vault.call(Some(who.key.clone()), verbs::TURN_POST, ActInput { place: Some(place), args: postcard::to_allocvec(&args).expect("plain data"), ..ActInput::default() }, place), &verbs::TURN_POST).0)
}

/// The turn a stored turn row follows, on `vault`.
fn follows_on(vault: &mut Vault, (room, _): (Id, Place), turn: Id) -> Option<Id> {
    let rows = vault.stored_rows();
    vault.reopen();
    let key = turn_row_key(room, turn);
    let row = rows.into_iter().find(|(k, _)| *k == key).map(|(_, row)| row).expect("the turn's row stands");
    row.read_in_form::<TurnBody>().expect("its form").follows.map(|t| t.0)
}

// Row talk-head-on-b (q45): a member of the room is shown the room's head on every machine that holds the room's
// rows. The head row is each machine's own and does not travel: a machine with the room's turns and no head row of
// its own reads the newest turn of the trunk as its head, so its member's post names its Parent (no "nonempty
// conversation requires a Parent"); a turn the other machine wrote on this machine's line carries this machine's head
// on, so the first machine's next post follows it. An outsider still reads no turn and no head there (q46).
#[test]
fn a_member_on_a_second_machine_reads_the_head_the_first_machine_wrote_posts_after_it_and_the_first_machine_then_posts_after_that_turn() {
    let mut room = a_room();
    let member = room.person("member", Some(History::Full));
    let outsider = room.person("outsider", None);
    let kept = room.posted(Some(&member), room.placing(None), "a kept turn on the first machine");
    let open = room.posted(Some(&member), room.placing(Some(kept.turn)), "an open turn on the first machine");
    let at = (room.room, room.place);
    let mut second = room.vault.pair_a_second_machine();
    room.vault.give_a_full_copy(&mut second);
    second.reopen();
    room.vault.machine.later(1_000);
    let there = page_on(&mut second, &member, at);
    assert_eq!(there.turns.iter().map(|t| t.turn).collect::<Vec<_>>(), [kept.turn, open.turn], "the second machine holds the room's turns");
    assert_eq!(there.head, Some(open.turn), "the member is shown the head the first machine wrote, on the second machine");
    let from_b = posted_on(&mut second, &member, at, there.head, "a turn on the second machine");
    assert!(from_b.head_moved && from_b.head == Some(from_b.turn), "the post names its Parent and moves the second machine's head: {from_b:?}");
    assert_eq!(follows_on(&mut second, at, from_b.turn), Some(open.turn), "it follows the first machine's head");
    let outside = page_on(&mut second, &outsider, at);
    assert!(outside.turns.is_empty() && outside.head.is_none(), "an outsider reads no turn and no head on the second machine: {outside:?}");
    room.vault.exchange_with(&mut second);
    room.vault.machine.later(1_000);
    let here = page_on(&mut room.vault, &member, at);
    assert_eq!(here.turns.iter().map(|t| t.turn).collect::<Vec<_>>(), [kept.turn, open.turn, from_b.turn], "the first machine reads the turns in that order");
    assert_eq!(here.head, Some(from_b.turn), "the second machine's turn on the first machine's line carries its head on");
    let from_a = posted_on(&mut room.vault, &member, at, here.head, "a turn on the first machine after the second's");
    assert!(from_a.head_moved, "it moves the first machine's head: {from_a:?}");
    assert_eq!(follows_on(&mut room.vault, at, from_a.turn), Some(from_b.turn), "a turn on the first machine follows the second machine's");
    let outside = page_on(&mut room.vault, &outsider, at);
    assert!(outside.turns.is_empty() && outside.head.is_none(), "an outsider reads no turn and no head on the first machine: {outside:?}");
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

/// The turns of one room by the names the test gave them, and what one machine's Store holds of their line.
struct Line {
    room: Id,
    place: Place,
    names: Vec<(String, Id)>,
}

/// One machine's talk.line rows of the room: under each parent, the child its mark names and the row's version.
type Marks = std::collections::BTreeMap<Id, (Id, Id)>;

impl Line {
    fn of(room: &Room) -> Line {
        Line { room: room.room, place: room.place, names: Vec::new() }
    }
    fn named(&mut self, name: &str, turn: Id) -> Id {
        self.names.push((name.into(), turn));
        turn
    }
    fn name(&self, id: Id) -> String {
        self.names.iter().find(|(_, turn)| *turn == id).map_or_else(|| id.to_hex()[..8].to_string(), |(name, _)| name.clone())
    }
    /// The marks this machine holds under the named turns, and the turn each named turn follows, from its Store.
    fn read(&self, vault: &mut Vault) -> (Marks, std::collections::BTreeMap<Id, Option<Id>>) {
        let rows = vault.stored_rows();
        vault.reopen();
        let (mut marks, mut follows) = (Marks::new(), std::collections::BTreeMap::new());
        for (_, turn) in &self.names {
            let line = pack_talk::turn_plan::line_key(self.room, *turn);
            if let Some((_, row)) = rows.iter().find(|(key, row)| *key == line && !row.body.is_empty()) {
                marks.insert(*turn, (postcard::from_bytes(&row.body).expect("the line names a turn"), row.version()));
            }
            let key = turn_row_key(self.room, *turn);
            let body = rows.iter().find(|(k, _)| *k == key).and_then(|(_, row)| row.read_in_form::<TurnBody>().ok()).expect("the turn's row stands");
            follows.insert(*turn, body.follows.map(|t| t.0));
        }
        (marks, follows)
    }
    fn children(&self, vault: &mut Vault) -> std::collections::BTreeMap<Id, Id> {
        self.read(vault).0.into_iter().map(|(parent, (child, _))| (parent, child)).collect()
    }
    /// This machine's word on its line (`whole`, `owed`, or `none` before any move), as its Store holds it.
    fn state(&self, vault: &mut Vault) -> String {
        let rows = vault.stored_rows();
        vault.reopen();
        rows.into_iter().find(|(key, row)| key.table == kinds::HEAD && key.key.ends_with(b"/head/line") && !row.body.is_empty()).map_or("none".into(), |(_, row)| String::from_utf8_lossy(&row.body).into_owned())
    }
    fn under(&self, vault: &mut Vault, parent: Id) -> Option<Id> {
        self.children(vault).get(&parent).copied()
    }
    fn show(&self, marks: &std::collections::BTreeMap<Id, Id>) -> String {
        let mut shown: Vec<String> = marks.iter().map(|(parent, child)| format!("{}>{}", self.name(*parent), self.name(*child))).collect();
        shown.sort();
        shown.join(" ")
    }
    /// The head this machine's Owner reads.
    fn head(&self, vault: &mut Vault) -> Option<Id> {
        let args = ReadRoomArgs { room: self.room, after: None, rows: None, order: None, limit: None };
        let frame = ActInput { args: postcard::to_allocvec(&args).expect("plain data"), ..ActInput::default() };
        let page: RoomPage = decode(&done(vault.call(None, verbs::READ_ROOM, frame, self.place), &verbs::READ_ROOM).0);
        page.head
    }
    fn head_move(&self, vault: &mut Vault, who: Option<&LetIn>, from: Option<Id>, to: Id) {
        let args = HeadMoveArgs { room: self.room, from, to };
        let frame = ActInput { place: Some(self.place), args: postcard::to_allocvec(&args).expect("plain data"), ..ActInput::default() };
        done(vault.call(who.map(|w| w.key.clone()), verbs::HEAD_MOVE, frame, self.place), &verbs::HEAD_MOVE);
    }
    /// talk.head.move by `who` (`None`: the Owner) on `vault` from `from` to `to`, checked against the whole write: the
    /// marks after it are the marks before it with the main line to `to` put under each parent `shown` holds. One line
    /// printed: the case, the move, how many marks it put (a new row or a new version) of the main line's, the marks
    /// and the line's word. Those two counts.
    fn moved(&self, vault: &mut Vault, who: Option<&LetIn>, from: Option<Id>, to: Id, shown: &dyn Fn(Id) -> bool, case: &str) -> (usize, usize) {
        let (before, follows) = self.read(vault);
        self.head_move(vault, who, from, to);
        let (after, _) = self.read(vault);
        let (mut path, mut cursor) = (vec![to], to);
        while let Some(Some(parent)) = follows.get(&cursor) {
            assert!(!path.contains(parent) && path.len() <= self.names.len(), "{case}: the turns' parents make no loop");
            path.push(*parent);
            cursor = *parent;
        }
        let line: Vec<(Id, Id)> = path.windows(2).map(|pair| (pair[1], pair[0])).collect();
        let mut want: std::collections::BTreeMap<Id, Id> = before.iter().map(|(parent, (child, _))| (*parent, *child)).collect();
        for (parent, child) in line.iter().filter(|(parent, _)| shown(*parent)) {
            want.insert(*parent, *child);
        }
        let got: std::collections::BTreeMap<Id, Id> = after.iter().map(|(parent, (child, _))| (*parent, *child)).collect();
        let put = after.iter().filter(|(parent, mark)| before.get(*parent) != Some(*mark)).count();
        let from_name = from.map_or("none".to_string(), |from| self.name(from));
        let state = self.state(vault);
        println!("{case}: {from_name} -> {}: {put} of the main line's {} marks put; marks {}; line {state}", self.name(to), line.len(), self.show(&got));
        assert_eq!(self.show(&got), self.show(&want), "{case}: after the move from {from_name} to {} the marks are a whole write's", self.name(to));
        if who.is_none() {
            assert_eq!(self.head(vault), Some(to), "{case}: the head stands on {}", self.name(to));
        }
        (put, line.len())
    }
    /// The product's own whole write of the same head by the Owner changes no mark: the move from the head to itself
    /// with the room's index off on this thread (`pack_talk::writes_room_index`), so it reads the room and writes the
    /// line whole, as before row m3-talk-other-verbs-flat-in-old-vault; then the index is on again.
    fn whole_again(&self, vault: &mut Vault, head: Id, case: &str) {
        let before = self.children(vault);
        pack_talk::writes_room_index(false);
        self.head_move(vault, None, Some(head), head);
        pack_talk::writes_room_index(true);
        let after = self.children(vault);
        println!("{case}: the whole write of {} leaves marks {}", self.name(head), self.show(&after));
        assert_eq!(self.show(&after), self.show(&before), "{case}: a whole write of the same head changes no mark");
    }
}

// Runs of moves forward and back by the Owner, who is shown every head, in a room with a thread, a member who joined
// late and a parent held from them (`hp`, and `r`, `a`, `b`, `b1` and `c`, written before they joined): after EVERY
// move the marks are a whole write's, and at each run's end the product's own whole write of the same head changes
// none. A post on the head between the runs marks its own step; the last run is the member's moves among the turns
// they are shown, under the held parent.
#[test]
fn head_move_marks_after_every_move_of_runs_forward_and_back_equal_a_whole_writes() {
    let mut room = a_room();
    let mut line = Line::of(&room);
    let r = line.named("r", room.posted(None, room.placing(None), "r").turn);
    let a = line.named("a", room.posted(None, room.placing(Some(r)), "a").turn);
    let hp = line.named("hp", room.posted(None, room.placing(Some(a)), "hp, held from the member").turn);
    let c = line.named("c", room.posted(None, room.placing(Some(a)), "c, a fork at a").turn);
    let b = line.named("b", room.posted(None, room.placing(Some(r)), "b, a fork at r").turn);
    let b1 = line.named("b1", room.posted(None, room.placing(Some(b)), "b1, under b").turn);
    let member = room.person("member", Some(History::FromNow));
    let h1 = room.posted(None, room.placing(None), "h1, on the head: under the held parent");
    assert!(h1.head_moved, "{h1:?}");
    let h1 = line.named("h1", h1.turn);
    let m1 = room.posted(Some(&member), room.placing(Some(h1)), "m1, the member's");
    assert!(m1.head_moved, "the member posts on the head they are shown: {m1:?}");
    let m1 = line.named("m1", m1.turn);
    let t1 = line.named("t1", room.posted(None, TurnPlacing { thread: Some(h1), ..room.placing(Some(h1)) }, "t1, in h1's thread").turn);
    line.named("t2", room.posted(Some(&member), TurnPlacing { thread: Some(h1), ..room.placing(Some(t1)) }, "t2, the member's in the thread").turn);
    assert_eq!(line.head(&mut room.vault), Some(m1), "no fork and no thread turn moved the head");
    let d = line.named("d", room.posted(None, room.placing(Some(h1)), "d, a fork at h1 the member is shown").turn);
    assert_eq!(line.head(&mut room.vault), Some(m1), "no fork moved the head");
    let owner = |_: Id| true;
    let mut head = m1;
    let runs = [("runs, run 1 (forward and back on one line)", vec![r, a, hp, h1, m1, hp, r, m1, m1]), ("runs, run 2 (across the forks)", vec![b1, c, m1, b, hp, d, b1, a, d, m1])];
    for (case, targets) in runs {
        for (i, to) in targets.into_iter().enumerate() {
            line.moved(&mut room.vault, None, Some(head), to, &owner, &format!("{case}, move {}", i + 1));
            head = to;
        }
        line.whole_again(&mut room.vault, head, case);
    }
    let m2 = room.posted(None, room.placing(Some(head)), "m2, a post on the head");
    assert!(m2.head_moved, "{m2:?}");
    let m2 = line.named("m2", m2.turn);
    head = m2;
    let trunk = [r, a, hp, h1, m1, b, b1, c, d, m2];
    let mut seed: u64 = 0x5eed;
    for i in 0..24 {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let to = trunk[usize::try_from(seed >> 33).expect("small") % trunk.len()];
        line.moved(&mut room.vault, None, Some(head), to, &owner, &format!("runs, run 3 (a walk over the trunk), move {}", i + 1));
        head = to;
    }
    line.whole_again(&mut room.vault, head, "runs, run 3 (a walk over the trunk)");
    line.moved(&mut room.vault, None, Some(head), m2, &owner, "runs, run 4 (the member's), the Owner's move to m2");
    let member_shown = |id: Id| ![r, a, hp, b, b1, c].contains(&id);
    let mut head = m2;
    for (i, to) in [m1, d, m2, h1, m2].into_iter().enumerate() {
        line.moved(&mut room.vault, Some(&member), Some(head), to, &member_shown, &format!("runs, run 4 (the member's), move {}", i + 1));
        head = to;
    }
    line.whole_again(&mut room.vault, m2, "runs, run 4 (the member's)");
}

// The line owed: the late member's move from none (the head `x` is held from them) onto `shown` leaves the mark under
// its parent `old`, held from them, as it stood (`old` still names `x`) and the line says owed. The Owner's NEXT move,
// from `shown` to `s2` under it, writes the line whole: it puts every mark of the main line, and the one under `old`,
// above the turn the move's two ends share, is put right (a write of only the differing marks from `shown` down would
// put none and leave `old` naming `x`); the line says whole again and the move after it writes only what differs.
#[test]
fn head_move_marks_after_a_move_that_left_a_mark_unwritten_under_a_held_parent_the_next_move_writes_whole() {
    let mut room = a_room();
    let mut line = Line::of(&room);
    let old = line.named("old", room.posted(None, room.placing(None), "old, held from the member").turn);
    let x = line.named("x", room.posted(None, room.placing(Some(old)), "x, held from the member too").turn);
    let member = room.person("member", Some(History::FromNow));
    let owner = |_: Id| true;
    line.moved(&mut room.vault, None, Some(x), old, &owner, "owed, the Owner's move 1");
    let shown = room.posted(None, room.placing(None), "shown, on the head: under old");
    assert!(shown.head_moved, "{shown:?}");
    let shown = line.named("shown", shown.turn);
    let s2 = line.named("s2", room.posted(None, room.placing(Some(shown)), "s2, under shown").turn);
    line.moved(&mut room.vault, None, Some(s2), x, &owner, "owed, the Owner's move 2");
    assert_eq!((line.state(&mut room.vault), line.under(&mut room.vault, old)), ("whole".to_string(), Some(x)), "the Owner's moves leave the line whole, old naming x");
    let member_shown = |id: Id| id != old && id != x;
    line.moved(&mut room.vault, Some(&member), None, shown, &member_shown, "owed, the member's move from none");
    assert_eq!(line.state(&mut room.vault), "owed", "the move that left a mark unwritten says so");
    assert_eq!(line.under(&mut room.vault, old), Some(x), "the mark under the held parent is left as it stood");
    println!("owed: the line is owed: old still names x, the mark the member's move left unwritten under the held parent");
    let (put, of) = line.moved(&mut room.vault, None, Some(shown), s2, &owner, "owed, the Owner's next move");
    assert_eq!(put, of, "the next move wrote the line whole: every mark of its main line put");
    assert_eq!(line.under(&mut room.vault, old), Some(shown), "old names shown");
    assert_eq!(line.state(&mut room.vault), "whole", "and the line says whole again");
    println!("owed: the next move wrote the line whole ({put} of {of} marks put): old names shown, the line whole again");
    let (put, _) = line.moved(&mut room.vault, None, Some(s2), shown, &owner, "owed, the move after it");
    assert_eq!(put, 0, "the move after it writes only what differs: nothing");
    line.whole_again(&mut room.vault, shown, "owed");
}

// The head carried by another machine's turns: the member's two turns on the second machine follow the first
// machine's head, and after the exchange they carry it on there, while the first machine holds no mark under them
// (the line rows travel nowhere). The first machine's next move, from the carried head `p2` to `p1x`, a fork at `p1`,
// writes the line whole: every mark of its main line is put and `a1` names `p1` (a write of only the differing marks
// from `p1` down would leave none there); the moves after it are a whole write's each.
#[test]
fn head_move_marks_after_another_machines_turns_carried_the_head_the_next_move_writes_whole() {
    let mut room = a_room();
    let member = room.person("member", Some(History::Full));
    let mut line = Line::of(&room);
    let r = line.named("r", room.posted(None, room.placing(None), "r").turn);
    let a = line.named("a", room.posted(None, room.placing(Some(r)), "a").turn);
    let a1 = line.named("a1", room.posted(None, room.placing(Some(a)), "a1").turn);
    let owner = |_: Id| true;
    line.moved(&mut room.vault, None, Some(a1), a, &owner, "carried, the first machine's move 1");
    line.moved(&mut room.vault, None, Some(a), a1, &owner, "carried, the first machine's move 2");
    let at = (room.room, room.place);
    let mut second = room.vault.pair_a_second_machine();
    room.vault.give_a_full_copy(&mut second);
    second.reopen();
    room.vault.machine.later(1_000);
    assert_eq!(page_on(&mut second, &member, at).head, Some(a1), "the second machine reads the first machine's head");
    let p1 = line.named("p1", posted_on(&mut second, &member, at, Some(a1), "p1, on the second machine").turn);
    let p2 = line.named("p2", posted_on(&mut second, &member, at, Some(p1), "p2, on the second machine").turn);
    room.vault.exchange_with(&mut second);
    room.vault.machine.later(1_000);
    assert_eq!(line.head(&mut room.vault), Some(p2), "the second machine's turns carried the first machine's head on");
    let p1x = room.posted(None, room.placing(Some(p1)), "p1x, a fork at p1 on the first machine");
    assert!(!p1x.head_moved, "{p1x:?}");
    let p1x = line.named("p1x", p1x.turn);
    assert_eq!((line.under(&mut room.vault, a1), line.under(&mut room.vault, p1)), (None, None), "the first machine holds no mark under the carried turns");
    println!("carried: the head stands on p2 by the second machine's turns; the first machine holds no mark under a1 or p1");
    let (put, of) = line.moved(&mut room.vault, None, Some(p2), p1x, &owner, "carried, the first move after the carry");
    assert_eq!(put, of, "the move from the carried head wrote the line whole: every mark of its main line put");
    assert_eq!(line.under(&mut room.vault, a1), Some(p1), "a1 names p1");
    println!("carried: the move from the carried head wrote the line whole ({put} of {of} marks put): a1 names p1");
    let mut head = p1x;
    for (i, to) in [a, p2, r, p1x, p1].into_iter().enumerate() {
        line.moved(&mut room.vault, None, Some(head), to, &owner, &format!("carried, move {}", i + 1));
        head = to;
    }
    line.whole_again(&mut room.vault, head, "carried");
}
