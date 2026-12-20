use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use pack_talk::forms::{AskAgain, AskAgainArgs, AskHow, End, HeadMoveArgs, PartArgs, PostArgs, ReadRoomArgs, SessionCloseArgs, SessionClosed, StreamAppendArgs, StreamBeginArgs, StreamEndArgs, StreamEnded, StreamSeen, TurnPlacing};
use core_pack_api::decls::setting::Value;
use pack_talk::{body, declaration, keys, kinds, receipts, verbs, words};
use proofs_host::{Build, Vault, decode, done, holds, refused};
use serde::Serialize;

const TEST: Purpose = Purpose::new("talk.real_vault_test");
const IDLE_MS: u64 = 30_000;
const PARTS: [&str; 3] = ["The first part of a slow answer, ", "then the middle of it, ", "and its last words so far"];

/// A world of the vault where the room sits, and a second world.
fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}
fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another world"]))
}

/// A rooted vault with the pack, installed with the core's verb and one tick.
fn vault() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

fn placing() -> TurnPlacing {
    TurnPlacing { room: Id::of(TEST, &[b"room"]), thread: None, head: None, answers: None, addressed: Vec::new(), once_for: None, continues: None, regenerates: None, started_session: None }
}

/// The frame of a verb whose place is read from its input.
fn at_the_room<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput { place: Some(place), args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}
fn frame<T: Serialize>(args: &T) -> ActInput {
    ActInput { args: postcard::to_allocvec(args).expect("plain data"), ..ActInput::default() }
}

type Who = Option<core_secret::KeyHandle>;

fn begin(vault: &mut Vault, who: Who, place: Place) -> CallAnswer {
    vault.call(who, verbs::STREAM_BEGIN, at_the_room(&StreamBeginArgs { placing: placing(), quote: None }, place), place)
}
fn begun(vault: &mut Vault, who: Who) -> StreamSeen {
    decode(&done(begin(vault, who, home()), &verbs::STREAM_BEGIN).0)
}
fn append(vault: &mut Vault, who: Who, stream: Id, text: &str, place: Place) -> CallAnswer {
    vault.call(who, verbs::STREAM_APPEND, at_the_room(&StreamAppendArgs { stream, text: text.to_string() }, place), place)
}
/// `talk.stream.finish` or `talk.stream.cancel`, at the room's place its frame names.
fn end(vault: &mut Vault, who: Who, verb: core_pack_api::base::register::Name, stream: Id, place: Place) -> CallAnswer {
    vault.call(who, verb, at_the_room(&StreamEndArgs { stream }, place), place)
}
fn appended(vault: &mut Vault, who: Who, stream: Id, text: &str) -> StreamSeen {
    decode(&done(append(vault, who, stream, text, home()), &verbs::STREAM_APPEND).0)
}

/// Every stored row of the pack's tables, in key order (a scan after a close; the vault is opened again).
fn rows_of_the_pack(vault: &mut Vault) -> Vec<(RowKey, Row)> {
    let mut rows: Vec<_> = vault.stored_rows().into_iter().filter(|(key, row)| key.table.as_str().starts_with("talk.") && !row.body.is_empty()).collect();
    vault.reopen();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows
}
fn in_table<'a>(rows: &'a [(RowKey, Row)], table: &core_pack_api::base::register::Name) -> Vec<&'a (RowKey, Row)> {
    rows.iter().filter(|(key, _)| &key.table == table).collect()
}

/// A tick half a second BEFORE the deadline, which may refuse nothing (so nothing fired early), then ticks a second
/// apart: how often the stream's deadline fired. At a place with no room's roster the firing finds its writer of no
/// room and arms the same deadline again (`turn_plan::plan_hand_over`), so it refuses nothing.
fn idle_ends_at(vault: &mut Vault, deadline: Moment) -> usize {
    let wait = deadline.0 - 500 - vault.now();
    let early = vault.tick_after(wait);
    assert!(early.receipts.iter().all(|receipt| receipt.verb != verbs::STREAM_END_IDLE), "nothing fires before the deadline");
    let (receipts, refusals) = vault.ticks_and_refusals(6);
    assert!(refusals.is_empty(), "{refusals:?}");
    receipts.iter().filter(|receipt| receipt.verb == verbs::STREAM_END_IDLE && receipt.actor.kind == HolderKind::Pack).count()
}

// The first of the four every pack owes, for the rows this build writes.
#[test]
fn installed_with_no_step_by_hand_a_stream_is_begun_and_each_part_is_saved_in_order_before_it_is_shown() {
    let mut vault = vault();
    let (output, receipt) = done(begin(&mut vault, None, home()), &verbs::STREAM_BEGIN);
    let stream: StreamSeen = decode(&output);
    assert_eq!((stream.parts, stream.bytes, receipt.word), (0, 0, Some(receipts::ARRIVING)));
    let mut bytes = 0;
    for (n, text) in PARTS.iter().enumerate() {
        let seen = appended(&mut vault, None, stream.stream, text);
        bytes += text.len() as u64;
        assert_eq!((seen.stream, seen.parts, seen.bytes), (stream.stream, n as u32 + 1, bytes), "the answer comes back only after the part is saved");
    }
    let rows = rows_of_the_pack(&mut vault);
    assert_eq!(in_table(&rows, &kinds::STREAM).len(), 1, "one row for the stream");
    let parts = in_table(&rows, &kinds::STREAM_PART);
    assert_eq!(parts.len(), 3);
    for (part, text) in parts.iter().zip(PARTS) {
        assert!(holds(&part.1.body, text.as_bytes()), "the parts are saved in the order they came");
    }
    assert!(rows.iter().all(|(key, _)| key.table == kinds::STREAM || key.table == kinds::STREAM_PART), "and no other row of the pack");
}

// Sentence 8 as far as the turn's write (need G50): the deadline, not the write.
#[test]
fn an_open_streams_one_deadline_is_armed_at_the_begin_moved_by_each_append_and_fires_idle_after_the_last_part() {
    let mut vault = vault();
    let started = vault.now();
    let stream = begun(&mut vault, None);
    assert!(stream.idle_at.0 >= started + IDLE_MS && stream.idle_at.0 <= vault.now() + IDLE_MS, "armed talk.stream.idle_after after the begin");
    vault.tick_after(20_000);
    let moved = appended(&mut vault, None, stream.stream, PARTS[0]);
    assert!(moved.idle_at.0 >= stream.idle_at.0 + 20_000, "the append moves the one deadline");
    vault.tick_after(20_000);
    assert!(vault.now() > stream.idle_at.0 && vault.now() < moved.idle_at.0, "past the first deadline, and nothing fired (a tick that refuses fails `tick_after`)");
    assert_eq!(idle_ends_at(&mut vault, moved.idle_at), 1, "the deadline fires once, idle_after after the last part");
    let rows = rows_of_the_pack(&mut vault);
    assert!(in_table(&rows, &kinds::STREAM_PART).iter().any(|(_, row)| holds(&row.body, PARTS[0].as_bytes())), "the saved text stands until its turn is written");
}

// What a stream's end can do before the keeper: a stream that saved no text ends with no turn. Its row is dropped
// in the commit of the end, and its deadline ends with the row.
#[test]
fn a_stream_that_saved_no_text_ends_with_no_turn_its_row_is_dropped_and_its_deadline_never_fires() {
    let mut vault = vault();
    let stream = begun(&mut vault, None);
    let kept_alive = appended(&mut vault, None, stream.stream, "");
    assert!(kept_alive.parts == 0 && kept_alive.idle_at >= stream.idle_at, "an empty part saves nothing and moves the deadline");
    assert_eq!(in_table(&rows_of_the_pack(&mut vault), &kinds::STREAM).len(), 1);
    let ended: StreamEnded = decode(&done(end(&mut vault, None, verbs::STREAM_CANCEL, stream.stream, home()), &verbs::STREAM_CANCEL).0);
    assert_eq!(ended, StreamEnded { posted: None }, "nothing arrived, so no turn is written");
    assert!(rows_of_the_pack(&mut vault).is_empty(), "the stream's row is dropped with its end");
    assert_eq!(idle_ends_at(&mut vault, kept_alive.idle_at), 0, "and no deadline fires for a stream that ended");
    let gone = end(&mut vault, None, verbs::STREAM_FINISH, stream.stream, home());
    assert_eq!(refused(gone).word, words::NO_SUCH_STREAM, "a stream ends once");
}

// The second of the four: close, reopen and tick. Sentence 3 as far as the turn's write (need G50).
#[test]
fn after_a_close_and_a_reopen_the_three_saved_parts_stand_and_the_streams_deadline_still_fires() {
    let mut vault = vault();
    let stream = begun(&mut vault, None);
    let last = PARTS.map(|text| appended(&mut vault, None, stream.stream, text))[2];
    vault.reopen();
    assert_eq!(idle_ends_at(&mut vault, last.idle_at), 1, "the deadline armed before the close fires once after the reopen");
    let rows = rows_of_the_pack(&mut vault);
    let parts = in_table(&rows, &kinds::STREAM_PART);
    assert_eq!((in_table(&rows, &kinds::STREAM).len(), parts.len()), (1, 3), "nothing of the stream is dropped before its turn is written");
    assert!(holds(&parts[2].1.body, PARTS[2].as_bytes()), "with the text of the last part");
    let again = appended(&mut vault, None, stream.stream, " and more");
    assert_eq!(again.parts, 4, "the stream goes on from what was saved");
}

// The third of the four: a second reader, in the same place without the power, with it, and in another place.
#[test]
fn nobody_but_its_writer_at_its_room_appends_to_or_ends_a_stream_and_a_person_without_the_power_begins_none() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let stream = begun(&mut vault, None);
    appended(&mut vault, None, stream.stream, PARTS[0]);
    let member = vault.let_in("member-a", Some(home()));
    let outsider = vault.let_in("outsider-b", None);
    let mine: StreamSeen = decode(&done(begin(&mut vault, Some(member.key), home()), &verbs::STREAM_BEGIN).0);
    assert_ne!(mine.stream, stream.stream, "a member with the power begins a stream of their own");
    for verb in [verbs::STREAM_FINISH, verbs::STREAM_CANCEL] {
        let answer = end(&mut vault, Some(member.key), verb, stream.stream, home());
        assert_eq!(refused(answer).word, words::NO_SUCH_STREAM, "another person's stream is not there for a member");
    }
    assert_eq!(refused(append(&mut vault, Some(member.key), stream.stream, "words of another", home())).word, words::NO_SUCH_STREAM);
    assert_eq!(refused(append(&mut vault, None, stream.stream, "from another place", elsewhere())).word, words::NO_SUCH_STREAM, "the writer in another place reaches no stream of the room");
    // An end is cut to the stream row's own place as well: called at a place that does not hold the row, the
    // writer's own finish and cancel are answered as if there were no stream, and the row stands (counted below).
    for verb in [verbs::STREAM_FINISH, verbs::STREAM_CANCEL] {
        let answer = end(&mut vault, None, verb, stream.stream, elsewhere());
        assert_eq!(refused(answer).word, words::NO_SUCH_STREAM, "an end from a place that does not hold the stream's row");
    }
    let neighbour = vault.let_in("neighbour-d", Some(elsewhere()));
    assert_eq!(refused(append(&mut vault, Some(neighbour.key), stream.stream, "from next door", elsewhere())).word, words::NO_SUCH_STREAM, "another person in another place, with the power there, reaches no stream of the room");
    let no_power = refused(begin(&mut vault, Some(outsider.key), home()));
    assert!(!no_power.word.as_str().starts_with("talk."), "a person with no power there is stopped by the Gate, before the body: {no_power:?}");
    // The job's verb called by hand, by the Owner himself, with the stream's own key: only the deadline's firing ends
    // an idle stream.
    let key = pack_talk::stream_text::stream_key(vault.owner_person().into(), stream.stream);
    assert_eq!(refused(vault.call(None, verbs::STREAM_END_IDLE, frame(&key), home())).word, words::NO_SUCH_STREAM);
    let rows = rows_of_the_pack(&mut vault);
    assert!(rows.iter().any(|(stored, _)| *stored == key), "the key named by hand is the stream's own, and its row stands");
    assert_eq!((in_table(&rows, &kinds::STREAM).len(), in_table(&rows, &kinds::STREAM_PART).len()), (2, 1), "two streams, and the one part its own writer saved");
}

// The fourth of the four: an erase reaches everything. No entry of the pack runs in it (it hears nothing and
// declares no hook): the rows go with the person by their key.
#[test]
fn an_erase_of_the_person_whose_turn_arrives_takes_the_stream_and_its_saved_text() {
    const WORDS: &str = "a distinctive sentence about quince marmalade";
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let member = vault.let_in("member-c", Some(home()));
    let stream = begun(&mut vault, Some(member.key));
    appended(&mut vault, Some(member.key), stream.stream, WORDS);
    let person: Id = member.person.into();
    let rows = rows_of_the_pack(&mut vault);
    assert_eq!(rows.iter().filter(|(key, _)| key.key.starts_with(&person.to_stored())).count(), 2, "the stream and its part are keyed by the member");
    let holding = vault.tables_holding(WORDS.as_bytes());
    vault.reopen();
    assert_eq!(holding, ["talk.stream.part (talk.stream.part)"], "the words sit in the part's row and nowhere else");
    vault.erase(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, person), core_vault::log::log_place());
    let holding = vault.tables_holding(WORDS.as_bytes());
    vault.reopen();
    assert!(holding.is_empty(), "no stored row holds the words after the erase: {holding:?}");
    assert!(rows_of_the_pack(&mut vault).is_empty(), "and no row of the pack is left");
}

// Sentence 7, the half that stands today: the scan meets a part before it is stored.
#[test]
fn a_part_whose_text_holds_a_planted_secret_meets_the_cores_scan_before_it_is_stored() {
    let mut vault = vault();
    let stream = begun(&mut vault, None);
    appended(&mut vault, None, stream.stream, PARTS[0]);
    // A value of the scan's pattern for an access key id, put together here so that no file holds one.
    let planted = format!("AKIA{}", "STANDIN0".repeat(2));
    let refusal = refused(append(&mut vault, None, stream.stream, &format!("my key is {planted} and more"), home()));
    assert!(refusal.word.as_str().starts_with("secret."), "the core's scan refuses the put: {refusal:?}");
    let holding = vault.tables_holding(planted.as_bytes());
    vault.reopen();
    assert!(holding.is_empty(), "no stored row holds the planted value: {holding:?}");
    let rows = rows_of_the_pack(&mut vault);
    let parts = in_table(&rows, &kinds::STREAM_PART);
    assert!(parts.len() == 1 && holds(&parts[0].1.body, PARTS[0].as_bytes()), "the part saved before it stands, alone");
    assert_eq!(appended(&mut vault, None, stream.stream, PARTS[1]).parts, 2, "and the stream goes on");
}

// Sentences 7 and 8, the halves that stand today: the saved text of a stream is in no change that travels, and it
// exists on one machine. A note written at the same place reaches the second machine, so the check can see.
#[test]
fn the_saved_text_of_a_stream_stays_on_the_machine_that_takes_it_while_a_note_at_the_same_place_travels() {
    const SAVED: &str = "saved words about a heron on the weir";
    const NOTE: &str = "a note about the ferry timetable";
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(proofs_test_client::declaration(), proofs_test_client::body()));
    vault.install(&declaration());
    vault.install(&proofs_test_client::declaration());
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    let stream = begun(&mut vault, None);
    appended(&mut vault, None, stream.stream, SAVED);
    let _: proofs_test_client::forms::PutOutput = vault.owner(proofs_test_client::verbs::PUT, &proofs_test_client::forms::PutArgs { text: NOTE.to_string() }, home());
    vault.ticks(4);
    vault.exchange_with(&mut second);
    let holding = |vault: &mut Vault, words: &str| {
        let tables = vault.tables_holding(words.as_bytes());
        vault.reopen();
        tables
    };
    assert_eq!(holding(&mut vault, SAVED), ["talk.stream.part (talk.stream.part)"], "the saved text sits in the part's row on the machine that took it");
    assert!(!holding(&mut second, NOTE).is_empty(), "the second machine holds a full copy: the note reached it");
    assert!(holding(&mut second, SAVED).is_empty(), "and the stream's saved text did not");
    let there = second.stored_rows();
    second.reopen();
    assert!(there.iter().all(|(key, row)| !key.table.as_str().starts_with("talk.stream") || row.body.is_empty()), "no row of the stream is on the second machine");
}

// An append that brings a stream's saved text past `talk.message.split_at` flushes: the text so far is posted to
// the room. At a place that is no room of Scope's there is no roster, so the writer is of no room: the append is
// refused `talk.not_in_room` and changes nothing; the stream goes on below the split. (The flush in a room: keeper.rs.)
#[test]
fn an_append_past_the_split_at_a_place_with_no_rooms_roster_is_refused_not_in_room_and_changes_nothing() {
    let mut vault = vault();
    done(vault.set(None, keys::MESSAGE_SPLIT_AT, Value::Int(48)), &core_pack_api::base::register::Name::new("setting.set"));
    let stream = begun(&mut vault, None);
    let saved = appended(&mut vault, None, stream.stream, "thirty bytes of a slow answer, ");
    assert_eq!((saved.parts, saved.bytes), (1, 31));
    assert_eq!(refused(append(&mut vault, None, stream.stream, "and thirty more that pass it.", home())).word, words::NOT_IN_ROOM);
    let rows = rows_of_the_pack(&mut vault);
    assert_eq!((in_table(&rows, &kinds::STREAM).len(), in_table(&rows, &kinds::STREAM_PART).len()), (1, 1), "the refused append saved no part and dropped none");
    let on: StreamSeen = appended(&mut vault, None, stream.stream, "it goes on.");
    assert_eq!((on.parts, on.bytes), (2, 42), "the stream goes on from what was saved, below the split");
}

// A ceiling is smaller-is-stricter: a value of 0 or below reads as 1 at the door, never as the loosest value.
#[test]
fn a_ceiling_set_below_one_lets_a_stream_save_one_part_and_refuses_the_second_by_the_keys_name() {
    let mut vault = vault();
    let set = vault.set(None, keys::STREAM_PARTS_MAX, Value::Int(-5));
    done(set, &core_pack_api::base::register::Name::new("setting.set"));
    let stream = begun(&mut vault, None);
    appended(&mut vault, None, stream.stream, "the one part");
    let second = refused(append(&mut vault, None, stream.stream, "a second part", home()));
    assert!(second.word == words::TOO_MANY && second.why.contains("talk.stream.parts_max") && second.why.contains("at most 1"), "{second:?}");
}

// The door of an agent's own stream: an agent let in the real way, as the proved actor of its own act, begins a
// stream (its write is held for a person's confirm, as every write of an agent's is), and the row is kept under the
// agent, so an erase of that agent takes it. A machine's and a pack's own act begin none (NEED[G34] in the body).
#[test]
fn an_agent_that_is_the_proved_actor_of_its_own_act_begins_a_stream_and_its_row_is_kept_under_the_agent() {
    let mut vault = vault();
    let scout = vault.let_in_agent("agent-scout", Some(home()));
    let answer = begin(&mut vault, Some(scout.key), home());
    assert!(matches!(answer, CallAnswer::Held { .. }), "today's core holds an agent's write for a person's yes: {answer:?}");
    assert!(rows_of_the_pack(&mut vault).is_empty(), "nothing is written while the act is held");
    let (receipts, refusals) = vault.confirm_every_open_ask();
    assert!(refusals.is_empty() && receipts.iter().any(|receipt| receipt.verb == verbs::STREAM_BEGIN), "after the yes the agent's begin runs: {refusals:?}");
    let agent: Id = scout.person.into();
    let rows = rows_of_the_pack(&mut vault);
    let streams = in_table(&rows, &kinds::STREAM);
    assert_eq!(streams.len(), 1, "one stream is open");
    assert!(streams[0].0.key.starts_with(&agent.to_stored()), "and it is keyed under the agent that began it");
}

// Every verb that can hand a stream's text to the room is declared as `talk.turn.post` is: judged at the room's
// place its frame names, and shown to the people of the room. What today's Gate does with that, in a room with a
// second member: it binds the room's roster itself and takes a person the frame names; the writer's own append,
// cancel and finish still find the stream; a frame that names no place is refused before the body; and a verb that
// shows only to its caller still refuses an audience.
#[test]
fn the_gate_judges_an_append_and_both_ends_at_the_room_their_frame_names_and_binds_the_rooms_audience() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let reader: Id = vault.let_in("member-d", Some(home())).person.into();
    let audience = vec![core_pack_api::Audience::Person(reader)];
    let named = ActInput { audience: audience.clone(), ..at_the_room(&StreamBeginArgs { placing: placing(), quote: None }, home()) };
    let seen: StreamSeen = decode(&done(vault.call(None, verbs::STREAM_BEGIN, named, home()), &verbs::STREAM_BEGIN).0);
    let part = StreamAppendArgs { stream: seen.stream, text: "a part".into() };
    let saved: StreamSeen = decode(&done(vault.call(None, verbs::STREAM_APPEND, ActInput { audience: audience.clone(), ..at_the_room(&part, home()) }, home()), &verbs::STREAM_APPEND).0);
    assert_eq!((saved.parts, saved.bytes), (1, 6), "the writer's append is done with the room's audience bound and a member named");
    assert_eq!(refused(vault.call(None, verbs::STREAM_APPEND, frame(&part), home())).word.as_str(), "pack.input_frame", "an append names the room's place in its frame");
    let ends = StreamEndArgs { stream: seen.stream };
    for verb in [verbs::STREAM_FINISH, verbs::STREAM_CANCEL] {
        assert_eq!(refused(vault.call(None, verb.clone(), frame(&ends), home())).word.as_str(), "pack.input_frame", "an end names the room's place in its frame");
    }
    // At a place with no room's roster the writer is of no room: a finish is refused and the text stays saved; a
    // cancel drops the stream and posts nothing.
    let finish = vault.call(None, verbs::STREAM_FINISH, ActInput { audience: audience.clone(), ..at_the_room(&ends, home()) }, home());
    assert_eq!(refused(finish).word, words::NOT_IN_ROOM, "the finish finds the stream and plans its post");
    let rows = rows_of_the_pack(&mut vault);
    assert_eq!((in_table(&rows, &kinds::STREAM).len(), in_table(&rows, &kinds::STREAM_PART).len()), (1, 1), "the stream and its one part stand");
    let cancel = vault.call(None, verbs::STREAM_CANCEL, ActInput { audience: audience.clone(), ..at_the_room(&ends, home()) }, home());
    let (output, receipt) = done(cancel, &verbs::STREAM_CANCEL);
    assert_eq!((decode::<StreamEnded>(&output), receipt.word), (StreamEnded { posted: None }, Some(receipts::DROPPED)), "the answer's word says the text was dropped");
    let read = ActInput { audience, ..frame(&ReadRoomArgs { room: placing().room, after: None, rows: None, order: None, limit: None }) };
    assert_eq!(refused(vault.call(None, verbs::READ_ROOM, read, home())).word.as_str(), "pack.input_frame", "a read shows only to its caller");
    assert!(rows_of_the_pack(&mut vault).is_empty(), "the cancel dropped every row of the stream");
}

// `talk.session.close` and `talk.head.move` are judged at the ROOM's place their frame names, as a post is: a
// person with the power at another place, who names the room's place, is stopped by the Gate before the body.
#[test]
fn a_rooms_session_is_closed_and_its_head_moved_only_by_an_act_judged_at_the_rooms_own_place() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let neighbour = vault.let_in("neighbour-e", Some(elsewhere()));
    let close = SessionCloseArgs { room: placing().room };
    let moved = HeadMoveArgs { room: placing().room, from: None, to: Id::of(TEST, &[b"a turn"]) };
    let calls: [(core_pack_api::base::register::Name, Vec<u8>); 2] = [(verbs::SESSION_CLOSE, postcard::to_allocvec(&close).expect("plain data")), (verbs::HEAD_MOVE, postcard::to_allocvec(&moved).expect("plain data"))];
    for (verb, args) in calls {
        // In the body: a close of a room with no session closes none (done, `session: None`); a move to a turn that
        // is not there is refused with the one word for a turn this act is not shown.
        let in_the_body = |answer: CallAnswer| match answer {
            CallAnswer::Done { output, .. } => verb == verbs::SESSION_CLOSE && decode::<SessionClosed>(&output).session.is_none(),
            other => refused(other).word == words::LINK_REFUSED,
        };
        let at = |place: Option<Place>| ActInput { place, args: args.clone(), ..ActInput::default() };
        assert_eq!(refused(vault.call(None, verb.clone(), at(None), home())).word.as_str(), "pack.input_frame", "{verb}: the frame names the room's place");
        assert!(in_the_body(vault.call(None, verb.clone(), at(Some(home())), home())), "{verb}: judged at the room, it reaches the body");
        let from_next_door = refused(vault.call(Some(neighbour.key), verb.clone(), at(Some(home())), elsewhere()));
        assert!(!from_next_door.word.as_str().starts_with("talk."), "{verb}: a person with the power elsewhere is stopped by the Gate at the room's place: {from_next_door:?}");
        assert!(in_the_body(vault.call(Some(neighbour.key), verb.clone(), at(Some(elsewhere())), elsewhere())), "{verb}: at their own place they reach the body, which reads only what that place holds");
    }
}

// Sentence 9, its declaration half: no verb names money, a port, a loss or a guarded effect; a request turn about a
// turn that is not there is refused and leaves no row. The request turn that IS written takes no hold: keeper.rs.
#[test]
fn no_verb_declares_money_a_port_a_loss_or_a_guarded_effect_and_ask_again_about_no_turn_leaves_no_row() {
    let d = declaration();
    assert!(d.verbs.iter().all(|verb| verb.money.is_none() && !verb.can_make_money_leave()), "no verb can make money leave");
    assert!(d.verbs.iter().all(|verb| verb.losses.is_empty()), "no verb declares a loss: none hands a kept value over, and a pasted secret meets the scan at the put");
    assert!(d.verbs.iter().all(|verb| verb.ports.is_empty() && verb.on_outcome.is_none()) && d.requests.shapes.is_empty() && d.ports_offered.is_empty(), "no verb calls a port or leaves the vault");
    assert!(d.effects.iter().all(|effect| !effect.guarded) && d.sealed_formats.is_empty());
    assert!(d.keys.iter().all(|key| {
        (key.set_by == core_pack_api::decls::setting::SetBy::Risky)
            == [
                keys::WAKE_CLOCK,
                keys::LEAD_DEFAULTS,
                keys::LEAD_PLACES,
                keys::CARRY,
                keys::WATCH_RULES,
                keys::WAKE_PLACEMENT,
            ]
            .contains(&key.name)
    }));
    let own = |name: &str| name.starts_with("talk.");
    assert!(d.verbs.iter().all(|verb| own(verb.name.as_str()) && verb.effects.iter().all(|effect| own(effect.as_str()))) && d.kinds.iter().all(|kind| own(kind.name.as_str()) && own(kind.table.as_str())), "every verb, effect, kind and table is the pack's own: none is a Grant's, a key's or a roster's");
    assert_eq!(d.grant_asked.powers.iter().filter(|power| !own(power.as_str())).map(|power| power.as_str()).collect::<Vec<_>>(), ["gpu.result.delivery", "memory.read"], "it asks for its own entries, bound delivery read, and the core's read");

    let mut vault = vault();
    let before = vault.stored_rows();
    vault.reopen();
    let ask = AskAgainArgs { room: placing().room, ask: AskAgain { turn: Id::of(TEST, &[b"an old turn"]), how: AskHow::MakeAgain } };
    let answer = vault.call(None, verbs::TURN_ASK_AGAIN, at_the_room(&ask, home()), home());
    assert_eq!(refused(answer).word, words::LINK_REFUSED);
    let after = vault.stored_rows();
    vault.reopen();
    // The refused act left no row in these tables.
    let owed = |rows: &[(RowKey, Row)]| ["line.hold", "gate.held", "run.journal", "run.pack_work"].map(|table| rows.iter().filter(|(key, _)| key.table.as_str() == table).count());
    assert_eq!(owed(&before), owed(&after), "a refused act leaves no row in these tables");
    assert!(vault.ticks(3).iter().all(|receipt| receipt.actor.kind != HolderKind::Pack), "and no work of the pack's follows the refusal");
}

// A post runs the checks of its input before it reads a row, and a refused post writes nothing.
#[test]
fn a_post_runs_the_checks_of_its_input_first_and_a_refused_post_writes_nothing() {
    let mut vault = vault();
    let part = |text: &str| PartArgs { text: text.to_string(), quote: None };
    let post = |placing: TurnPlacing, parts: Vec<PartArgs>| PostArgs { placing, parts, end: End::Complete, level: None };
    let mut call = |args: &PostArgs| refused(vault.call(None, verbs::TURN_POST, at_the_room(args, home()), home())).word;
    let two_links = TurnPlacing { continues: Some(Id::of(TEST, &[b"a"])), regenerates: Some(Id::of(TEST, &[b"b"])), ..placing() };
    assert_eq!(call(&post(two_links, vec![part("words of a refused post")])), words::LINK_REFUSED);
    assert_eq!(call(&post(placing(), Vec::new())), words::NOTHING_TO_POST);
    assert!(rows_of_the_pack(&mut vault).is_empty(), "no row of the pack was written");
    assert!(vault.tables_holding(b"words of a refused post").iter().all(|table| !table.starts_with("talk.") && !table.starts_with("memory.")), "and the refused words sit in no row of the pack or of a conversation");
}
