use core_gate::types::CallAnswer;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey};
use pack_talk::forms::{AskAgain, AskAgainArgs, AskHow, End, PartArgs, PostArgs, ReadRoomArgs, StreamAppendArgs, StreamBeginArgs, StreamEndArgs, StreamEnded, StreamSeen, TurnPlacing};
use pack_talk::{body, declaration, kinds, receipts, verbs, words};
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
    vault.call(who, verbs::STREAM_APPEND, frame(&StreamAppendArgs { stream, text: text.to_string() }), place)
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
/// apart: how often the stream's deadline fired and met the missing keeper.
fn idle_ends_at(vault: &mut Vault, deadline: Moment) -> usize {
    let wait = deadline.0 - 500 - vault.now();
    let early = vault.tick_after(wait);
    assert!(early.receipts.iter().all(|receipt| receipt.verb != verbs::STREAM_END_IDLE), "nothing fires before the deadline");
    let (_, refusals) = vault.ticks_and_refusals(6);
    assert!(refusals.iter().all(|refusal| refusal.word == words::KEEPER_MISSING), "{refusals:?}");
    refusals.len()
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
    let ended: StreamEnded = decode(&done(vault.call(None, verbs::STREAM_CANCEL, frame(&StreamEndArgs { stream: stream.stream }), home()), &verbs::STREAM_CANCEL).0);
    assert_eq!(ended, StreamEnded { posted: None }, "nothing arrived, so no turn is written");
    assert!(rows_of_the_pack(&mut vault).is_empty(), "the stream's row is dropped with its end");
    assert_eq!(idle_ends_at(&mut vault, kept_alive.idle_at), 0, "and no deadline fires for a stream that ended");
    let gone = vault.call(None, verbs::STREAM_FINISH, frame(&StreamEndArgs { stream: stream.stream }), home());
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
        let answer = vault.call(Some(member.key), verb, frame(&StreamEndArgs { stream: stream.stream }), home());
        assert_eq!(refused(answer).word, words::NO_SUCH_STREAM, "another person's stream is not there for a member");
    }
    assert_eq!(refused(append(&mut vault, Some(member.key), stream.stream, "words of another", home())).word, words::NO_SUCH_STREAM);
    assert_eq!(refused(append(&mut vault, None, stream.stream, "from another place", elsewhere())).word, words::NO_SUCH_STREAM, "the writer in another place reaches no stream of the room");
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
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()).with_pack(pack_notes::declaration(), pack_notes::body()));
    vault.install(&declaration());
    vault.install(&pack_notes::declaration());
    let mut second = vault.pair_a_second_machine();
    vault.give_a_full_copy(&mut second);
    let stream = begun(&mut vault, None);
    appended(&mut vault, None, stream.stream, SAVED);
    let _: pack_notes::forms::PutOutput = vault.owner(pack_notes::verbs::PUT, &pack_notes::forms::PutArgs { text: NOTE.to_string() }, home());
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

// Sentence 9. The declared half is whole; through the Gate the request turn is planned and not written (need G50).
#[test]
fn talk_turn_ask_again_takes_no_hold_and_makes_no_paid_call_and_no_verb_touches_a_grant_a_key_or_a_roster() {
    let d = declaration();
    assert!(d.verbs.iter().all(|verb| verb.money.is_none() && !verb.can_make_money_leave()), "no verb can make money leave");
    assert!(d.verbs.iter().all(|verb| verb.losses.is_empty()), "no verb declares a loss: none hands a kept value over, and a pasted secret meets the scan at the put");
    assert!(d.verbs.iter().all(|verb| verb.ports.is_empty() && verb.on_outcome.is_none()) && d.requests.shapes.is_empty() && d.ports_offered.is_empty(), "no verb calls a port or leaves the vault");
    assert!(d.effects.iter().all(|effect| !effect.guarded) && d.sealed_formats.is_empty() && d.keys.iter().all(|key| key.set_by != core_pack_api::decls::setting::SetBy::Risky));
    let own = |name: &str| name.starts_with("talk.");
    assert!(d.verbs.iter().all(|verb| own(verb.name.as_str()) && verb.effects.iter().all(|effect| own(effect.as_str()))) && d.kinds.iter().all(|kind| own(kind.name.as_str()) && own(kind.table.as_str())), "every verb, effect, kind and table is the pack's own: none is a Grant's, a key's or a roster's");
    assert_eq!(d.grant_asked.powers.iter().filter(|power| !own(power.as_str())).map(|power| power.as_str()).collect::<Vec<_>>(), ["memory.read"], "it asks for its own entries and the core's read");

    let mut vault = vault();
    let before = vault.stored_rows();
    vault.reopen();
    let ask = AskAgainArgs { room: placing().room, ask: AskAgain { turn: Id::of(TEST, &[b"an old turn"]), how: AskHow::MakeAgain } };
    let answer = vault.call(None, verbs::TURN_ASK_AGAIN, at_the_room(&ask, home()), home());
    assert!(!matches!(answer, CallAnswer::Held { .. }), "the act is judged and run at once: nobody is asked and nothing is reserved");
    assert_eq!(refused(answer).word, words::KEEPER_MISSING);
    let after = vault.stored_rows();
    vault.reopen();
    // The tables where a hold on a line, a held act, a journalled effect outside and owed work of a pack would sit.
    // LIMIT: no line is open in this vault, so a hold could not be taken here; that none can be is the declaration's
    // half above (no verb names a quote or a payer).
    let owed = |rows: &[(RowKey, Row)]| ["line.hold", "gate.held", "run.journal", "run.pack_work"].map(|table| rows.iter().filter(|(key, _)| key.table.as_str() == table).count());
    assert_eq!(owed(&before), owed(&after), "no hold on a line, no held act, no request to leave the vault, no work owed");
    assert!(vault.ticks(3).iter().all(|receipt| receipt.actor.kind != HolderKind::Pack), "and no work of the pack's follows it");
}

// What every caller meets until the keeper lands: the checks of the input run, then one word, and nothing is written.
#[test]
fn until_the_core_admits_the_keeper_a_post_and_a_read_run_their_own_checks_then_refuse_with_one_word_and_write_nothing() {
    let mut vault = vault();
    let part = |text: &str| PartArgs { text: text.to_string(), quote: None };
    let post = |placing: TurnPlacing, parts: Vec<PartArgs>| PostArgs { placing, parts, end: End::Complete };
    let mut call = |args: &PostArgs| refused(vault.call(None, verbs::TURN_POST, at_the_room(args, home()), home())).word;
    let two_links = TurnPlacing { continues: Some(Id::of(TEST, &[b"a"])), regenerates: Some(Id::of(TEST, &[b"b"])), ..placing() };
    assert_eq!(call(&post(two_links, vec![part("words")])), words::LINK_REFUSED);
    assert_eq!(call(&post(placing(), Vec::new())), words::NOTHING_TO_POST);
    assert_eq!(call(&post(placing(), vec![part("a turn that waits for its keeper")])), words::KEEPER_MISSING);
    let read = vault.call(None, verbs::READ_ROOM, frame(&ReadRoomArgs { room: placing().room, after: None, rows: None }), home());
    assert_eq!(refused(read).word, words::KEEPER_MISSING);
    assert!(rows_of_the_pack(&mut vault).is_empty(), "no row of the pack was written");
    assert!(vault.tables_holding(b"a turn that waits for its keeper").iter().all(|table| !table.starts_with("talk.")), "and the refused words sit in no row of the pack");
}
