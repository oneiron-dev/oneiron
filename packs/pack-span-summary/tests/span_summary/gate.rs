//! The sentences of the gate, through the base host with the set-up of `proofs-host`.

use super::stand_ins::{self, NOTE_PUT, NotePut, TURN_POST, TurnPosted, WRITER_WORDS, note_key, turn_key};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Place, level};
use pack_span_summary::forms::{CoversShown, RequestAsked, Requested, Span, State, SummaryNamed, SummaryRead};
use pack_span_summary::{declaration, kinds, verbs};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_ENTITY, Writer, WriterClass};
use proofs_host::{Build, Vault, holds, refused};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("summary.test"), &[b"home"]))
}

fn session(name: &str) -> Id {
    Id::of(Purpose::new("summary.test"), &[name.as_bytes()])
}

/// A rooted vault with the summary pack, the test packs in the place of talk and notes, the REAL `model-routing`
/// and the stand-in outside writer behind it (with no catalogue, so no offer, unless `with_writer`); each installed
/// with the core's verb and one tick.
pub fn vault(with_writer: bool) -> (Vault, Arc<AtomicUsize>) {
    vault_whose_writer(with_writer, false)
}

/// The same vault; with `asks` the writer's call is held for an ask before it is made.
fn vault_whose_writer(offers: bool, asks: bool) -> (Vault, Arc<AtomicUsize>) {
    let (talk, talk_body) = stand_ins::talk();
    let (notes, notes_body) = stand_ins::notes();
    let (writer, calls) = stand_ins::writer::body(asks);
    let hub = pack_model_routing::declaration();
    let build = Build::default().with_pack(talk.clone(), talk_body).with_pack(notes.clone(), notes_body).with_pack(hub.clone(), pack_model_routing::body()).with_pack(stand_ins::writer::declaration(asks), writer).with_pack(declaration(), pack_span_summary::body());
    let mut vault = Vault::open(build);
    for pack in [talk, notes, hub, stand_ins::writer::declaration(asks), declaration()] {
        vault.install(&pack);
    }
    // As pack-tagging's tests do: the catalogue in both places of the tests and at the vault's level, where the
    // hub's report of what the filler serves runs.
    for place in [home(), elsewhere(), core_vault::log::log_place()].into_iter().filter(|_| offers) {
        stand_ins::writer::catalogue_at(&mut vault, place);
    }
    // A day on: the hub's job `model.here.report` asks the filler what it serves (its answer is not kept), and
    // only then does `model.generate.unkept` walk to its offer, as the hub's own tests of that verb do.
    if offers {
        let ticked = vault.tick_after(24 * 3_600_000);
        assert!(ticked.refused.is_empty(), "the hub's report ran: {:?}", ticked.refused);
    }
    (vault, calls)
}

pub fn post(vault: &mut Vault, session: Id, text: &str) -> Id {
    vault.owner(TURN_POST, &TurnPosted { session, text: text.into(), summary_reply: false, level: level::PRIVATE }, home())
}

fn request(span: Span) -> RequestAsked {
    RequestAsked { span, purpose: "recap".into() }
}

/// The ids of every summary stored, read from the stored rows.
fn summaries(vault: &mut Vault) -> Vec<Id> {
    let found = vault.stored_rows().into_iter().filter(|(key, row)| key.table == TABLE_ENTITY && row.kind == kinds::SPAN).filter_map(|(key, _)| Id::from_stored(&key.key)).collect();
    vault.reopen();
    found
}

/// The Owner's request, held at the writer's call (money leaving asks first) and confirmed by him: the summary.
fn landed(vault: &mut Vault, asked: &RequestAsked) -> Id {
    let answer = vault.owner_answer(verbs::REQUEST, asked, home());
    vault.done_or_confirmed(answer, &verbs::REQUEST);
    let found = summaries(vault);
    let [summary] = found.as_slice() else { panic!("one summary stands: {found:?}") };
    *summary
}

fn read(vault: &mut Vault, summary: Id) -> SummaryRead {
    vault.owner(verbs::READ, &SummaryNamed { summary }, home())
}

#[test]
fn summary_request_for_one_session_with_a_purpose_and_no_text_lands_a_summary_whose_covers_are_exactly_the_turns_the_body_read() {
    let (mut vault, calls) = vault(true);
    let s = session("one");
    let first = post(&mut vault, s, "The heron left the marsh at dawn.");
    let _blank = post(&mut vault, s, "   ");
    let _reply: Id = vault.owner(TURN_POST, &TurnPosted { session: s, text: "An earlier summary's reply.".into(), summary_reply: true, level: level::PRIVATE }, home());
    let second = post(&mut vault, s, "It came back with a fish.");
    let (_, receipt) = proofs_host::done(vault.owner_answer(verbs::REQUEST, &request(Span::Session { session: s }), home()), &verbs::REQUEST);
    assert_eq!(receipt.word, Some(pack_span_summary::words::LANDED), "the done request's receipt ends in summary.landed");
    let [summary] = summaries(&mut vault)[..] else { panic!("one summary stands") };
    assert_eq!(calls.load(Ordering::SeqCst), 1, "one call of the writer");
    let summary_read = read(&mut vault, summary);
    assert_eq!(summary_read.state, Some(State::Landed));
    let text = summary_read.text.expect("the summary landed with its text");
    assert!(text.contains(WRITER_WORDS), "the writer's words: {text}");
    let covers: CoversShown = vault.owner(verbs::COVERS, &SummaryNamed { summary }, home());
    let mut keys: Vec<_> = covers.covers.iter().map(|c| c.key.clone()).collect();
    keys.sort();
    let mut read_turns = vec![turn_key(first), turn_key(second)];
    read_turns.sort();
    assert_eq!(keys, read_turns, "the covers are the two turns with text; the blank turn and the earlier reply are not covers");
    assert!(covers.covers.iter().all(|c| c.stands), "each cover stands at the version read");
    // The same from the stored rows: each cover's version is the version of the turn's row as it is stored, and
    // the summary's lineage names both turns.
    let rows = vault.stored_rows();
    vault.reopen();
    for cover in &covers.covers {
        let stored = rows.iter().find(|(key, _)| key == &cover.key).map(|(_, row)| row.version());
        assert_eq!(stored, Some(cover.version), "the cover's version is the stored turn's");
    }
    let lineage: Vec<_> = rows.iter().filter(|(key, row)| row.kind == KIND_LINEAGE && holds(&key.key, &summary.to_stored())).collect();
    for turn in [first, second] {
        assert!(lineage.iter().any(|(_, row)| holds(&row.body, &turn.to_stored())), "the summary's lineage names the turn it read");
    }
}

#[test]
fn a_caller_who_passes_text_with_a_request_is_refused() {
    let (mut vault, _) = vault(true);
    let s = session("text");
    post(&mut vault, s, "A turn.");
    let with_text = (Span::Session { session: s }, "recap".to_string(), "the caller's own summary".to_string());
    let refusal = refused(vault.owner_answer(verbs::REQUEST, &with_text, home()));
    assert_eq!(refusal.word.as_str(), "summary.input_unreadable");
}

#[test]
fn a_second_request_with_the_span_and_its_covers_unchanged_answers_summary_unchanged_with_the_standing_summary_and_makes_no_model_call() {
    let (mut vault, calls) = vault(true);
    let s = session("twice");
    post(&mut vault, s, "The tide turned at noon.");
    let asked = request(Span::Session { session: s });
    let summary = landed(&mut vault, &asked);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let (again, receipt) = proofs_host::done(vault.owner_answer(verbs::REQUEST, &asked, home()), &verbs::REQUEST);
    assert_eq!(proofs_host::decode::<Requested>(&again), Requested::Unchanged { summary });
    assert_eq!(receipt.word, Some(pack_span_summary::words::UNCHANGED), "the done request's receipt ends in summary.unchanged");
    vault.ticks_and_refusals(4);
    assert_eq!(calls.load(Ordering::SeqCst), 1, "no second call of the writer");
}

#[test]
fn with_no_writer_the_request_ends_with_summary_no_writer_and_no_text_is_made_up() {
    let (mut vault, calls) = vault(false);
    let s = session("nowriter");
    post(&mut vault, s, "Words no writer will read.");
    let refusal = refused(vault.owner_answer(verbs::REQUEST, &request(Span::Session { session: s }), home()));
    assert_eq!(refusal.word, pack_span_summary::words::NO_WRITER);
    assert!(refusal.why.starts_with("model.no_offer"), "the sentence begins with the word the writer's call was refused with: {}", refusal.why);
    assert_eq!(calls.load(Ordering::SeqCst), 0, "no offer binds the writer's role: the outside writer is never called");
    assert!(summaries(&mut vault).is_empty(), "no summary and no text is made up");
}

#[test]
fn a_cover_edited_after_the_landing_marks_the_summary_stale() {
    let (mut vault, _) = vault(true);
    let note: Id = vault.owner(NOTE_PUT, &NotePut { name: "garden".into(), text: "The roses need water.".into() }, home());
    let summary = landed(&mut vault, &request(Span::Notes { notes: vec![note] }));
    assert!(!read(&mut vault, summary).stale);
    let _: Id = vault.owner(NOTE_PUT, &NotePut { name: "garden".into(), text: "The roses had rain.".into() }, home());
    assert!(read(&mut vault, summary).stale, "the summary reads stale after a cover was edited");
    let covers: CoversShown = vault.owner(verbs::COVERS, &SummaryNamed { summary }, home());
    assert_eq!(covers.covers.len(), 1);
    assert_eq!(covers.covers[0].key, note_key(note));
    assert!(!covers.covers[0].stands);
}

use core_gate::core_body::part_a::memory::{self as memory_verbs, SearchHit, SearchQuery};

/// A world Bob does not reach.
fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("summary.test"), &[b"elsewhere"]))
}

/// The Owner finds a landed summary by its words through the core's search.
#[test]
fn the_owner_finds_a_landed_summary_by_its_words_and_summary_covers_shows_him_every_cover() {
    let (mut vault, _) = vault(true);
    let s = session("found");
    post(&mut vault, s, "First line.");
    post(&mut vault, s, "Second line.");
    let summary = landed(&mut vault, &request(Span::Session { session: s }));
    let covers: CoversShown = vault.owner(verbs::COVERS, &SummaryNamed { summary }, home());
    assert_eq!(covers.covers.len(), 2);
    assert!(search(&mut vault, None, "Quillfeather").iter().any(|hit| hit.key == note_key(summary)), "the summary is found by its words");
}
use pack_span_summary::forms::{Changed, EditAsked, Status};

fn search(vault: &mut Vault, who: Option<core_secret::KeyHandle>, words: &str) -> Vec<SearchHit> {
    let query = SearchQuery { words: Some(words.into()), vector: None, tables: Vec::new(), limit: 0 };
    vault.done_by(who, memory_verbs::SEARCH, &query, home())
}

#[test]
fn an_erase_of_one_covered_turn_removes_the_summarys_words_in_that_commit() {
    let (mut vault, calls) = vault(true);
    let s = session("erase");
    let first = post(&mut vault, s, "Marigold tea at four.");
    post(&mut vault, s, "Rain after six.");
    let _summary = landed(&mut vault, &request(Span::Session { session: s }));
    assert!(!vault.tables_holding(WRITER_WORDS.as_bytes()).is_empty(), "the summary's words are stored before the erase");
    assert!(!vault.tables_holding(b"Marigold").is_empty(), "the turn's words are stored before the erase");
    vault.reopen();
    // The Owner's erase, confirmed by him; it runs at the next tick.
    vault.erase_confirmed(&turn_key(first), home());
    assert!(!vault.tables_holding(b"Marigold").is_empty(), "before the erase runs, the turn stands");
    vault.reopen();
    // Tick by tick: at the first tick after which no row holds the turn's words, none holds the summary's; at
    // every tick before it, both stand.
    let mut erased = false;
    for _ in 0..8 {
        vault.ticks_and_refusals(1);
        let (turn_left, summary_left) = (vault.tables_holding(b"Marigold"), vault.tables_holding(WRITER_WORDS.as_bytes()));
        vault.reopen();
        if turn_left.is_empty() {
            assert!(summary_left.is_empty(), "the tick that erased the turn left the summary's words in: {summary_left:?}");
            erased = true;
            break;
        }
        assert!(!summary_left.is_empty(), "the summary's words are gone before the turn's");
    }
    assert!(erased, "the erase ran within eight ticks");
    // The keys of the erased summary are not used again (need SUM-ERASED-KEY): a request for the span is refused
    // BEFORE the writer is called, not after it was paid for a text that cannot land.
    let refusal = refused(vault.owner_answer(verbs::REQUEST, &request(Span::Session { session: s }), home()));
    assert_eq!(refusal.word, pack_span_summary::words::WITHHELD);
    assert!(refusal.why.starts_with("memory."), "the sentence begins with Memory's own word for the refused landing: {}", refusal.why);
    assert_eq!(calls.load(Ordering::SeqCst), 1, "the writer is not called for a summary that cannot land");
}

#[test]
fn an_arc_reads_session_summaries_and_not_its_own_earlier_text_and_does_not_land_in_part() {
    let (mut vault, _) = vault(true);
    let (a, b) = (session("arc a"), session("arc b"));
    post(&mut vault, a, "Monday: the bridge was painted.");
    post(&mut vault, b, "Tuesday: the paint dried.");
    let arc = request(Span::Arc { sessions: vec![a, b] });
    let refusal = refused(vault.owner_answer(verbs::REQUEST, &arc, home()));
    assert_eq!(refusal.word, pack_span_summary::words::SPAN_UNKNOWN, "no session summary stands: the arc does not land in part");
    let one = landed(&mut vault, &request(Span::Session { session: a }));
    let refusal = refused(vault.owner_answer(verbs::REQUEST, &arc, home()));
    assert_eq!(refusal.word, pack_span_summary::words::SPAN_UNKNOWN, "one of two session summaries stands: the arc does not land in part");
    let answer = vault.owner_answer(verbs::REQUEST, &request(Span::Session { session: b }), home());
    vault.done_or_confirmed(answer, &verbs::REQUEST);
    let answer = vault.owner_answer(verbs::REQUEST, &arc, home());
    vault.done_or_confirmed(answer, &verbs::REQUEST);
    let found = summaries(&mut vault);
    assert_eq!(found.len(), 3, "two session summaries and the arc");
    let arc_id = *found.iter().find(|id| {
        let covers: CoversShown = vault.owner(verbs::COVERS, &SummaryNamed { summary: **id }, home());
        covers.covers.iter().all(|c| c.key.table == TABLE_ENTITY)
    }).expect("the arc's covers are summaries");
    let covers: CoversShown = vault.owner(verbs::COVERS, &SummaryNamed { summary: arc_id }, home());
    assert_eq!(covers.covers.len(), 2, "the arc covers the two session summaries");
    assert!(covers.covers.iter().all(|c| c.key != note_key(arc_id)), "never its own earlier text");
    assert!(covers.covers.iter().any(|c| c.key == note_key(one)));
    // A turn added to a session: its summary no longer stands for it, and the arc is refused until it does.
    post(&mut vault, a, "Monday evening: a second coat.");
    let refusal = refused(vault.owner_answer(verbs::REQUEST, &arc, home()));
    assert_eq!(refusal.word, pack_span_summary::words::SPAN_UNKNOWN, "a session below the arc is owed its summary: the arc does not land");
    let again: Requested = vault.owner(verbs::REQUEST, &request(Span::Session { session: a }), home());
    assert_eq!(again, Requested::Landed { summary: one }, "the session's summary is made again");
    let again: Requested = vault.owner(verbs::REQUEST, &arc, home());
    assert_eq!(again, Requested::Landed { summary: arc_id }, "then the arc is made again from it");
    let arc_read = read(&mut vault, arc_id);
    assert!(arc_read.text.is_some() && !arc_read.stale, "the arc made again is read, and is not stale");
}

#[test]
fn a_persons_edit_is_a_version_stamped_as_that_person_and_a_later_composing_does_not_replace_it_and_its_text_waits_beside_the_edit_as_a_proposal() {
    let (mut vault, _) = vault(true);
    let note: Id = vault.owner(NOTE_PUT, &NotePut { name: "orchard".into(), text: "Apples ripen in the east row.".into() }, home());
    let asked = request(Span::Notes { notes: vec![note] });
    let summary = landed(&mut vault, &asked);
    let edited: Changed = vault.owner(verbs::EDIT, &EditAsked { summary, text: "My own words on the orchard.".into() }, home());
    assert_eq!(edited.summary, summary);
    let _: Id = vault.owner(NOTE_PUT, &NotePut { name: "orchard".into(), text: "Pears ripen in the west row.".into() }, home());
    let answer = vault.owner_answer(verbs::REQUEST, &asked, home());
    vault.done_or_confirmed(answer, &verbs::REQUEST);
    let first = read(&mut vault, summary).proposal.expect("summary.read gives the proposal beside the edit");
    // A cover changes again: the newest composing replaces the last proposal; one proposal stands for the summary.
    let _: Id = vault.owner(NOTE_PUT, &NotePut { name: "orchard".into(), text: "Plums ripen by the south wall in the last week of summer.".into() }, home());
    let answer = vault.owner_answer(verbs::REQUEST, &asked, home());
    vault.done_or_confirmed(answer, &verbs::REQUEST);
    let after = read(&mut vault, summary);
    let proposals: Vec<Id> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::PROPOSAL).filter_map(|(key, _)| Id::from_stored(&key.key)).collect();
    vault.reopen();
    let [proposal] = proposals[..] else { panic!("one proposal is stored for the summary: {proposals:?}") };
    assert!(after.proposal.as_deref().is_some_and(|p| p.contains(WRITER_WORDS) && p != first), "the newest composing's text waits beside the edit: {:?}", after.proposal);
    assert_eq!(after.text.as_deref(), Some("My own words on the orchard."), "the person's edit stands");
    let owner = vault.owner_person();
    let rows = vault.stored_rows();
    vault.reopen();
    let edits: Vec<core_memory::shapes::DocumentEdit> = rows.iter().filter(|(key, _)| key.table == core_memory::shapes::TABLE_DOCUMENT && key.key.starts_with(&summary.to_stored())).filter_map(|(_, row)| row.read()).collect();
    let [edit] = edits.iter().filter(|edit| edit.insert.contains("My own words")).collect::<Vec<_>>()[..] else { panic!("one edit of the summary's document holds the person's words: {edits:?}") };
    assert_eq!(edit.writer, Writer { id: owner.into(), class: WriterClass::Human }, "the edit is stamped as that person, a human");
    assert!(edits.iter().any(|composed| composed.insert.contains(WRITER_WORDS) && composed.writer == Writer { id: owner.into(), class: WriterClass::Agent }), "the text composed before the edit is an agent's, in the person's request: {edits:?}");
    let composed: Vec<core_memory::shapes::DocumentEdit> = rows.iter().filter(|(key, _)| key.table == core_memory::shapes::TABLE_DOCUMENT && key.key.starts_with(&proposal.to_stored())).filter_map(|(_, row)| row.read()).collect();
    assert!(!composed.is_empty() && composed.iter().all(|edit| edit.writer.class == WriterClass::Agent), "the composed text beside the edit is an agent's: {composed:?}");
    // An erase of the cover leaves nothing: not the person's edit, not the proposal, not an earlier text of either.
    for words in [WRITER_WORDS.as_bytes(), b"My own words", b"Plums ripen"] {
        assert!(!vault.tables_holding(words).is_empty(), "stored before the erase: {}", String::from_utf8_lossy(words));
    }
    vault.reopen();
    vault.erase_confirmed(&note_key(note), home());
    vault.ticks_and_refusals(8);
    let left: Vec<String> = [WRITER_WORDS.as_bytes(), b"My own words", b"Plums ripen"].into_iter().flat_map(|words| vault.tables_holding(words)).collect();
    vault.reopen();
    assert!(left.is_empty(), "rows that hold words of the summary, its edit, its proposal or the note after the erase of the note: {left:?}");
}

#[test]
fn data_with_no_copy_a_withdraw_archives_the_summary_and_changes_no_source_row_and_the_summary_stands_for_no_verb() {
    let (mut vault, calls) = vault(true);
    let s = session("withdraw");
    post(&mut vault, s, "A line that stays.");
    let summary = landed(&mut vault, &request(Span::Session { session: s }));
    let turns_before: Vec<_> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == stand_ins::TURN).collect();
    vault.reopen();
    let withdrawn: Changed = vault.owner(verbs::WITHDRAW, &SummaryNamed { summary }, home());
    assert_eq!(withdrawn.summary, summary);
    let rows = vault.stored_rows();
    let turns_after: Vec<_> = rows.iter().filter(|(_, row)| row.kind == stand_ins::TURN).cloned().collect();
    assert_eq!(turns_before, turns_after, "no source row changed");
    assert!(rows.iter().any(|(key, row)| row.kind == KIND_ARCHIVE_MARK && holds(&key.key, &summary.to_stored())), "an archive mark that names the summary is stored");
    vault.reopen();
    for verb in [verbs::READ, verbs::STATUS, verbs::COVERS] {
        let refusal = refused(vault.owner_answer(verb.clone(), &SummaryNamed { summary }, home()));
        assert_eq!(refusal.word, pack_span_summary::words::NO_SUCH_SUMMARY, "{verb} of a withdrawn summary");
    }
    // A request for the span composes nothing over the withdrawn summary and calls no writer.
    let refusal = refused(vault.owner_answer(verbs::REQUEST, &request(Span::Session { session: s }), home()));
    assert_eq!(refusal.word, pack_span_summary::words::WITHHELD);
    assert_eq!(calls.load(Ordering::SeqCst), 1, "the writer is not called for a summary nobody would read");
}

/// Through the REAL `model-routing`, the outside writer's serve asks first (a one-way send): the member's request
/// waits on the hub's held fill, ONE ask stands; after the Owner's yes the writer is called once, its answer (kept
/// nowhere) is handed once up the chain and the request lands the summary (core news 13 line 9, core news 19).
#[test]
fn a_members_request_is_held_before_the_writer_is_called_and_lands_the_summary_after_the_one_call() {
    let (mut vault, calls) = vault_whose_writer(true, true);
    let bob = vault.let_in("Bob", Some(home()));
    let s = session("held");
    let _: Id = vault.done_by(Some(bob.key), TURN_POST, &TurnPosted { session: s, text: "Bob's turn before the hold.".into(), summary_reply: false, level: level::PRIVATE }, home());
    let answer = vault.call_as(&bob.key, verbs::REQUEST, &request(Span::Session { session: s }), home());
    let core_gate::types::CallAnswer::Held { receipt: held, .. } = answer else { panic!("the member's request waits on the writer's held call: {answer:?}") };
    assert_eq!(calls.load(Ordering::SeqCst), 0, "held before the writer is called");
    let asks = vault.open_asks();
    assert_eq!(asks.len(), 1, "one ask, the writer's fill's: {asks:?}");
    vault.answer_the_one_open_ask();
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    assert_eq!(calls.load(Ordering::SeqCst), 1, "the writer is called once after the ask is answered");
    let ended: Vec<_> = receipts.iter().filter(|r| r.call == held.call && r.verb == verbs::REQUEST).map(|r| (r.end, r.word.clone())).collect();
    assert_eq!(ended, vec![(core_gate::types::ReceiptEnd::Applied, Some(pack_span_summary::words::LANDED))], "the request that waited is handed the writer's answer and lands, once: {refusals:?}");
    assert_eq!(summaries(&mut vault).len(), 1, "the summary landed");
    assert!(vault.tables_holding(WRITER_WORDS.as_bytes()).iter().all(|table| !table.starts_with("gate.")), "and the Gate keeps the writer's words on no row of its own");
    vault.reopen();
    assert!(vault.open_asks().is_empty(), "and no ask is left on the Owner's list");
}

/// The words of the one turn of the session a held request reads; no other row holds them.
const HELD_TURN_WORDS: &str = "Lanternfish";

/// A member's request waits on the writer's held call; then the Owner erases (or redacts) the one turn it read,
/// BEFORE the hand-over. The waiting request ends refused, the writer is never called, nothing lands, no ask is
/// left on the Owner's list, and the Gate keeps the turn's words on no row of its own (core news 13, lines 10, 11, 20).
fn a_held_request_whose_cover_is_taken_before_the_hand_over(take: fn(&mut Vault, Id)) {
    let (mut vault, calls) = vault_whose_writer(true, true);
    let bob = vault.let_in("Bob", Some(home()));
    let s = session("taken");
    let turn: Id = vault.done_by(Some(bob.key), TURN_POST, &TurnPosted { session: s, text: format!("{HELD_TURN_WORDS} at the pier."), summary_reply: false, level: level::PRIVATE }, home());
    let answer = vault.call_as(&bob.key, verbs::REQUEST, &request(Span::Session { session: s }), home());
    let core_gate::types::CallAnswer::Held { receipt: held, .. } = answer else { panic!("the member's request waits on the writer's held call: {answer:?}") };
    assert_eq!(vault.open_asks().len(), 1, "one ask, the writer's call's");
    take(&mut vault, turn);
    let (receipts, refusals) = vault.ticks_and_refusals(8);
    let ended: Vec<_> = receipts.iter().filter(|r| r.call == held.call && r.verb == verbs::REQUEST).map(|r| r.end).collect();
    assert_eq!(ended, vec![core_gate::types::ReceiptEnd::Refused], "the waiting request ends refused, once: {refusals:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 0, "the writer is never called: no money leaves for nothing");
    assert!(vault.open_asks().is_empty(), "no ask is left on the Owner's list");
    assert!(summaries(&mut vault).is_empty(), "nothing lands");
    let kept: Vec<String> = vault.tables_holding(HELD_TURN_WORDS.as_bytes()).into_iter().filter(|table| table.starts_with("gate.")).collect();
    assert!(kept.is_empty(), "the Gate keeps the turn's words on no row of its own: {kept:?}");
    vault.reopen();
}

#[test]
fn a_held_request_whose_cover_is_erased_before_the_hand_over_ends_refused_and_nothing_lands_and_no_ask_stays() {
    a_held_request_whose_cover_is_taken_before_the_hand_over(|vault, turn| vault.erase_confirmed(&turn_key(turn), home()));
}

#[test]
fn a_held_request_whose_cover_is_redacted_before_the_hand_over_ends_refused_and_nothing_lands_and_no_ask_stays() {
    a_held_request_whose_cover_is_taken_before_the_hand_over(|vault, turn| {
        use core_gate::core_body::part_a::memory::{REDACT, Redaction};
        let redaction = Redaction { key: turn_key(turn), text: "taken back".into() };
        let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&redaction).expect("plain data"), ..core_pack_api::ActInput::default() };
        let redacted = vault.owner_frame(REDACT, frame, home());
        vault.done_or_confirmed(redacted, &REDACT);
    });
}

/// A summary is made again when a cover changed (no person's edit stands): the new text is read, and not stale.
#[test]
fn a_request_after_a_cover_changed_makes_the_summary_again_and_it_reads_the_new_text_and_is_not_stale() {
    let (mut vault, calls) = vault(true);
    let note: Id = vault.owner(NOTE_PUT, &NotePut { name: "pond".into(), text: "The pond froze.".into() }, home());
    let asked = request(Span::Notes { notes: vec![note] });
    let summary = landed(&mut vault, &asked);
    let first = read(&mut vault, summary).text.expect("the first text");
    let _: Id = vault.owner(NOTE_PUT, &NotePut { name: "pond".into(), text: "The pond thawed by the first week of spring.".into() }, home());
    let again: Requested = vault.owner(verbs::REQUEST, &asked, home());
    assert_eq!(again, Requested::Landed { summary });
    assert_eq!(calls.load(Ordering::SeqCst), 2, "the writer is called again for the changed cover");
    let after = read(&mut vault, summary);
    let text = after.text.expect("the summary made again is read");
    assert!(text != first && text.contains(WRITER_WORDS), "the new text: {text}");
    assert!(!after.stale && after.proposal.is_none(), "not stale, and no proposal: no person's edit stood");
    let covers: CoversShown = vault.owner(verbs::COVERS, &SummaryNamed { summary }, home());
    assert!(covers.covers.len() == 1 && covers.covers[0].stands, "its one cover stands at the version read again");
    assert!(search(&mut vault, None, "Quillfeather").iter().any(|hit| hit.key == note_key(summary)), "and it is found by its words");
}

/// The installed pack used by a member through the role preset, with no step by hand: the request lands.
#[test]
fn a_member_with_the_preset_asks_for_the_summary_of_a_session_and_it_lands_with_one_call_of_the_writer() {
    let (mut vault, calls) = vault(true);
    let bob = vault.let_in("Bob", Some(home()));
    let s = session("member");
    let _: Id = vault.done_by(Some(bob.key), TURN_POST, &TurnPosted { session: s, text: "Bob's own turn.".into(), summary_reply: false, level: level::PRIVATE }, home());
    let answer = vault.call_as(&bob.key, verbs::REQUEST, &request(Span::Session { session: s }), home());
    assert!(matches!(answer, core_gate::types::CallAnswer::Done { .. }), "the member's request is done: {answer:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 1, "one call of the writer");
    assert_eq!(summaries(&mut vault).len(), 1);
}

#[test]
fn after_a_close_a_reopen_and_a_tick_one_summary_stands_for_the_span() {
    let (mut vault, calls) = vault(true);
    let s = session("reopen");
    post(&mut vault, s, "Before the close.");
    let asked = request(Span::Session { session: s });
    let summary = landed(&mut vault, &asked);
    vault.close();
    vault.reopen();
    vault.ticks_and_refusals(4);
    let again: Requested = vault.owner(verbs::REQUEST, &asked, home());
    assert_eq!(again, Requested::Unchanged { summary });
    assert_eq!(summaries(&mut vault), vec![summary], "one summary stands for the span");
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let status: Status = vault.owner(verbs::STATUS, &SummaryNamed { summary }, home());
    assert_eq!(status.state, Some(State::Landed));
}

/// What every pack owes: with its body switched off, the core's own search finds a summary by its words, and the
/// core's erase of a cover reaches the summary and every row of it.
#[test]
fn with_the_pack_switched_off_the_core_finds_a_summary_and_an_erase_of_a_cover_reaches_every_row_of_it() {
    let (mut vault, _) = vault(true);
    let s = session("switched off");
    let first = post(&mut vault, s, "Juniper smoke at the pass.");
    let summary = landed(&mut vault, &request(Span::Session { session: s }));
    let off = vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_span_summary::PACK, core_vault::log::log_place());
    assert!(matches!(off, core_gate::types::CallAnswer::Done { .. }), "the pack is switched off: {off:?}");
    assert_eq!(refused(vault.owner_answer(verbs::READ, &SummaryNamed { summary }, home())).word.as_str(), "gate.no_such_verb", "switched off, the pack's verbs are gone");
    assert!(search(&mut vault, None, "Quillfeather").iter().any(|hit| hit.key == note_key(summary)), "the core's own search finds the summary");
    vault.erase_confirmed(&turn_key(first), home());
    vault.ticks_and_refusals(8);
    assert!(search(&mut vault, None, "Quillfeather").is_empty(), "after the erase the core's search finds nothing");
    let holding = vault.tables_holding(WRITER_WORDS.as_bytes());
    assert!(holding.is_empty(), "rows that still hold the summary's words: {holding:?}");
    let naming: Vec<String> = vault.stored_rows().into_iter().filter(|(key, row)| (key.table.as_str().starts_with("memory.") || key.table == kinds::COVER_LIST) && row.kind.as_str() != "memory.erase_mark" && (proofs_host::holds(&key.key, &summary.to_stored()) || proofs_host::holds(&row.body, &summary.to_stored()))).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    assert!(naming.is_empty(), "rows left of the erased summary: {naming:?}");
}

/// What every pack owes: a reader who holds the power in another place is not given a summary of this one by its id.
#[test]
fn a_member_with_the_power_in_another_place_is_not_given_a_summary_of_this_place_by_its_id() {
    let (mut vault, _) = vault(true);
    let s = session("other place");
    post(&mut vault, s, "A line at home.");
    let summary = landed(&mut vault, &request(Span::Session { session: s }));
    let carol = vault.let_in("Carol", Some(elsewhere()));
    for verb in [verbs::READ, verbs::STATUS, verbs::COVERS] {
        let refusal = refused(vault.call_as(&carol.key, verb.clone(), &SummaryNamed { summary }, elsewhere()));
        assert_eq!(refusal.word, pack_span_summary::words::NO_SUCH_SUMMARY, "{verb} at another place");
    }
    let refusal = refused(vault.call_as(&carol.key, verbs::READ, &SummaryNamed { summary }, home()));
    assert_ne!(refusal.word, pack_span_summary::words::NO_SUCH_SUMMARY, "at this place Carol holds no power: refused before the body runs ({})", refusal.word);
}

/// A period is read from the standing arcs written in it, and from nothing else (the level below, `summary.level`).
#[test]
fn a_period_reads_the_standing_arcs_written_in_it_and_nothing_else() {
    use core_pack_api::rows::scope::Moment;
    let (mut vault, _) = vault(true);
    let (a, b) = (session("period a"), session("period b"));
    post(&mut vault, a, "Wednesday: the ferry ran late.");
    post(&mut vault, b, "Thursday: the ferry ran early.");
    let empty = request(Span::Period { from: Moment(0), until: Moment(u64::MAX) });
    assert_eq!(refused(vault.owner_answer(verbs::REQUEST, &empty, home())).word, pack_span_summary::words::SPAN_UNKNOWN, "no arc stands: nothing to read");
    for s in [a, b] {
        let answer = vault.owner_answer(verbs::REQUEST, &request(Span::Session { session: s }), home());
        vault.done_or_confirmed(answer, &verbs::REQUEST);
    }
    let answer = vault.owner_answer(verbs::REQUEST, &request(Span::Arc { sessions: vec![a, b] }), home());
    vault.done_or_confirmed(answer, &verbs::REQUEST);
    let before_any = request(Span::Period { from: Moment(0), until: Moment(1) });
    assert_eq!(refused(vault.owner_answer(verbs::REQUEST, &before_any, home())).word, pack_span_summary::words::SPAN_UNKNOWN, "no arc was written in that period");
    let answer = vault.owner_answer(verbs::REQUEST, &empty, home());
    vault.done_or_confirmed(answer, &verbs::REQUEST);
    let found = summaries(&mut vault);
    assert_eq!(found.len(), 4, "two session summaries, the arc and the period");
    let period = found.iter().copied().find(|id| {
        let covers: CoversShown = vault.owner(verbs::COVERS, &SummaryNamed { summary: *id }, home());
        covers.covers.len() == 1 && covers.covers[0].key.table == TABLE_ENTITY
    });
    let period = period.expect("the period covers one summary: the arc");
    let covers: CoversShown = vault.owner(verbs::COVERS, &SummaryNamed { summary: period }, home());
    let arc = Id::from_stored(&covers.covers[0].key.key).expect("an entity's key");
    let arc_covers: CoversShown = vault.owner(verbs::COVERS, &SummaryNamed { summary: arc }, home());
    assert_eq!(arc_covers.covers.len(), 2, "the period's one cover is the arc of the two sessions");
}

/// A branch is read up to its head turn, through talk's read of a span, and no further.
#[test]
fn a_branch_is_read_up_to_its_head_turn_and_no_further() {
    let (mut vault, _) = vault(true);
    let s = session("branch");
    let first = post(&mut vault, s, "The first step.");
    let head = post(&mut vault, s, "The second step.");
    let _after = post(&mut vault, s, "A step after the head.");
    let summary = landed(&mut vault, &request(Span::Branch { conversation: s, head }));
    let covers: CoversShown = vault.owner(verbs::COVERS, &SummaryNamed { summary }, home());
    let mut keys: Vec<_> = covers.covers.iter().map(|c| c.key.clone()).collect();
    keys.sort();
    let mut up_to_head = vec![turn_key(first), turn_key(head)];
    up_to_head.sort();
    assert_eq!(keys, up_to_head, "the covers are the turns up to the head");
}

/// The one set-up tried for sentence 5 (a reader who may not read one cover): a SEALED turn of the Owner's. No
/// request reads a sealed turn, the Owner's own included, so it is no cover and its words reach no writer; the
/// summary is written from the open turn alone, and a member reads it. Sentence 5 itself stays NOT PROVED: no
/// summary is composed over a row one of its readers may not read.
#[test]
fn a_sealed_turn_of_the_owners_is_no_cover_of_a_summary_and_only_the_open_turn_is_shown_to_the_writer() {
    let (mut vault, calls) = vault(true);
    let bob = vault.let_in("Bob", Some(home()));
    let s = session("sealed");
    let open = post(&mut vault, s, "An open turn about larkspur.");
    let _sealed: Id = vault.owner(TURN_POST, &TurnPosted { session: s, text: "A sealed turn about foxglove.".into(), summary_reply: false, level: level::SEALED }, home());
    let summary = landed(&mut vault, &request(Span::Session { session: s }));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    let covers: CoversShown = vault.owner(verbs::COVERS, &SummaryNamed { summary }, home());
    assert_eq!(covers.covers.iter().map(|c| c.key.clone()).collect::<Vec<_>>(), vec![turn_key(open)], "the Owner's own request covers the open turn alone");
    let bobs: SummaryRead = vault.done_by(Some(bob.key), verbs::READ, &SummaryNamed { summary }, home());
    assert_eq!(bobs.text.map(|text| text.lines().count()), Some(1), "the writer was shown one record, and the member reads its one line");
}

/// An edit by an actor that is not a person is stamped as what the actor is, and does not set the mark that keeps
/// a later composing from replacing the text: that mark is a person's (ruling SUM-4).
#[test]
fn an_edit_and_a_keep_line_by_a_machine_are_stamped_as_the_machines_and_set_no_mark_of_a_persons_edit() {
    let (mut vault, _) = vault(true);
    let note: Id = vault.owner(NOTE_PUT, &NotePut { name: "shed".into(), text: "The shed door sticks.".into() }, home());
    let summary = landed(&mut vault, &request(Span::Notes { notes: vec![note] }));
    vault.never_ask_for_reversible_work();
    let mut second = vault.pair_a_second_machine();
    let machine = second.this_machine();
    vault.give(machine, None, &[verbs::EDIT, verbs::KEEP, core_pack_api::decls::grant::powers::READ], core_grant::Reach::Vault);
    vault.give_a_full_copy(&mut second);
    let edited = second.as_this_machine(verbs::EDIT, &EditAsked { summary, text: "A machine's words on the shed.".into() }, home());
    assert!(matches!(edited, core_gate::types::CallAnswer::Done { .. }), "the machine's edit is done: {edited:?}");
    let rows = second.stored_rows();
    second.reopen();
    let edits: Vec<core_memory::shapes::DocumentEdit> = rows.iter().filter(|(key, _)| key.table == core_memory::shapes::TABLE_DOCUMENT && key.key.starts_with(&summary.to_stored())).filter_map(|(_, row)| row.read()).collect();
    let [edit] = edits.iter().filter(|edit| edit.insert.contains("A machine's words")).collect::<Vec<_>>()[..] else { panic!("one edit holds the machine's words: {edits:?}") };
    assert_eq!(edit.writer, Writer { id: machine.id, class: WriterClass::Machine }, "the edit is stamped as the machine's, not as a person's");
    let entity: core_pack_api::rows::memory::EntityBody = rows.iter().find(|(key, _)| key == &note_key(summary)).and_then(|(_, row)| row.read()).expect("the summary's entity");
    assert!(!entity.fields.contains_key("edited"), "no mark of a person's edit: the next composing replaces the text");
    // A keep line by the machine: the summary of the span is found by its id (named as the machine states it) and kept.
    let kept = second.as_this_machine(verbs::KEEP, &pack_span_summary::forms::KeepAsked { span: Span::Notes { notes: vec![note] }, purpose: "recap".into(), keep: "the hinge".into() }, home());
    let (kept, _) = proofs_host::done(kept, &verbs::KEEP);
    assert_eq!(proofs_host::decode::<Changed>(&kept), Changed { summary }, "the machine's keep line is set on the same summary");
}

/// A person's edit stands against every actor that is no human: a machine's edit over it is refused with a word of
/// its own, and the person's words are still the summary's text (ruling SUM-4).
#[test]
fn an_edit_by_a_machine_is_refused_with_summary_persons_edit_stands_while_a_persons_edit_stands_and_the_persons_words_stay() {
    let (mut vault, _) = vault(true);
    let note: Id = vault.owner(NOTE_PUT, &NotePut { name: "gate".into(), text: "The garden gate squeaks.".into() }, home());
    let summary = landed(&mut vault, &request(Span::Notes { notes: vec![note] }));
    let _: Changed = vault.owner(verbs::EDIT, &EditAsked { summary, text: "My own words on the gate.".into() }, home());
    vault.never_ask_for_reversible_work();
    let mut second = vault.pair_a_second_machine();
    let machine = second.this_machine();
    vault.give(machine, None, &[verbs::EDIT, verbs::READ, core_pack_api::decls::grant::powers::READ], core_grant::Reach::Vault);
    vault.give_a_full_copy(&mut second);
    let refusal = refused(second.as_this_machine(verbs::EDIT, &EditAsked { summary, text: "A machine's words on the gate.".into() }, home()));
    assert_eq!(refusal.word, pack_span_summary::words::PERSONS_EDIT_STANDS, "the machine's edit over a person's edit: {}", refusal.why);
    let (shown, _) = proofs_host::done(second.as_this_machine(verbs::READ, &SummaryNamed { summary }, home()), &verbs::READ);
    assert_eq!(proofs_host::decode::<SummaryRead>(&shown).text.as_deref(), Some("My own words on the gate."), "the person's words stand");
    assert!(second.tables_holding(b"A machine's words").is_empty(), "and the machine's words are stored nowhere");
    second.reopen();
}

/// An AGENT of the vault is a person by its holder's kind and no human: its edit is stamped as an agent's and sets no
/// mark of a person's edit, and over a person's edit it is refused like a machine's.
#[test]
fn an_edit_by_an_agent_of_the_vault_is_stamped_as_an_agents_and_sets_no_mark_and_is_refused_while_a_persons_edit_stands() {
    use core_gate::types::{CallAnswer, ReceiptEnd};
    let (mut vault, _) = vault(true);
    let note: Id = vault.owner(NOTE_PUT, &NotePut { name: "well".into(), text: "The well is deep.".into() }, home());
    let summary = landed(&mut vault, &request(Span::Notes { notes: vec![note] }));
    let scout = vault.let_in_agent("Scout", Some(home()));
    // The agent's edit: done at once, or held for a person's confirm and then run; how it ended, with its word.
    let agents_edit = |vault: &mut Vault, text: &str| match vault.call_as(&scout.key, verbs::EDIT, &EditAsked { summary, text: text.into() }, home()) {
        CallAnswer::Done { receipt, .. } => (receipt.end, receipt.word),
        CallAnswer::Refused { refusal, .. } => (ReceiptEnd::Refused, Some(refusal.word)),
        CallAnswer::Held { held, receipt } => {
            vault.answer_the_ask_of(held);
            let (receipts, refusals) = vault.ticks_and_refusals(8);
            let ended = receipts.iter().find(|r| r.call == receipt.call && r.verb == verbs::EDIT);
            ended.map(|r| (r.end, r.word.clone())).unwrap_or_else(|| panic!("the held edit ended: {receipts:?} {refusals:?}"))
        }
    };
    assert_eq!(agents_edit(&mut vault, "An agent's words on the well."), (ReceiptEnd::Applied, None), "the agent's edit of a composed text is taken");
    let rows = vault.stored_rows();
    vault.reopen();
    let edits: Vec<core_memory::shapes::DocumentEdit> = rows.iter().filter(|(key, _)| key.table == core_memory::shapes::TABLE_DOCUMENT && key.key.starts_with(&summary.to_stored())).filter_map(|(_, row)| row.read()).collect();
    let [edit] = edits.iter().filter(|edit| edit.insert.contains("An agent's words")).collect::<Vec<_>>()[..] else { panic!("one edit holds the agent's words: {edits:?}") };
    assert_eq!(edit.writer, Writer { id: scout.person.into(), class: WriterClass::Agent }, "the edit is stamped as the agent's");
    let entity: core_pack_api::rows::memory::EntityBody = rows.iter().find(|(key, _)| key == &note_key(summary)).and_then(|(_, row)| row.read()).expect("the summary's entity");
    assert!(!entity.fields.contains_key("edited"), "an agent's edit sets no mark of a person's edit");
    let _: Changed = vault.owner(verbs::EDIT, &EditAsked { summary, text: "My own words on the well.".into() }, home());
    assert_eq!(agents_edit(&mut vault, "The agent's second words."), (ReceiptEnd::Refused, Some(pack_span_summary::words::PERSONS_EDIT_STANDS)), "over a person's edit the agent's edit is refused");
    assert_eq!(read(&mut vault, summary).text.as_deref(), Some("My own words on the well."), "the person's words stand");
}

/// A period does not land over an arc that no longer stands for its sessions: while a session below an arc changed,
/// and while that session's summary was made again and the arc was not, the period is refused; made again in
/// order (session, arc), the period is made again from the new arc.
#[test]
fn a_period_is_refused_while_an_arc_in_it_is_stale_and_is_made_again_once_the_session_and_the_arc_were_made_again() {
    use core_pack_api::rows::scope::Moment;
    let (mut vault, calls) = vault(true);
    let (a, b) = (session("stale a"), session("stale b"));
    post(&mut vault, a, "Friday: the kiln was lit.");
    post(&mut vault, b, "Saturday: the kiln cooled.");
    let (arc, period) = (request(Span::Arc { sessions: vec![a, b] }), request(Span::Period { from: Moment(0), until: Moment(u64::MAX) }));
    for asked in [request(Span::Session { session: a }), request(Span::Session { session: b }), arc.clone(), period.clone()] {
        let answer = vault.owner_answer(verbs::REQUEST, &asked, home());
        vault.done_or_confirmed(answer, &verbs::REQUEST);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 4, "two sessions, the arc and the period were composed");
    // A turn added to a session: the arc above it is owed, and the period is refused before any writer is called.
    post(&mut vault, a, "Friday night: a pot cracked.");
    let refusal = refused(vault.owner_answer(verbs::REQUEST, &period, home()));
    assert_eq!(refusal.word, pack_span_summary::words::SPAN_UNKNOWN, "a session below an arc of the period changed: {}", refusal.why);
    // The session's summary is made again: the arc was written from the summary as it was, so it is stale.
    let answer = vault.owner_answer(verbs::REQUEST, &request(Span::Session { session: a }), home());
    vault.done_or_confirmed(answer, &verbs::REQUEST);
    let refusal = refused(vault.owner_answer(verbs::REQUEST, &period, home()));
    assert_eq!(refusal.word, pack_span_summary::words::SPAN_UNKNOWN, "an arc of the period is stale: {}", refusal.why);
    assert_eq!(calls.load(Ordering::SeqCst), 5, "no writer was called for a refused period");
    let answer = vault.owner_answer(verbs::REQUEST, &arc, home());
    vault.done_or_confirmed(answer, &verbs::REQUEST);
    let again: Requested = vault.owner(verbs::REQUEST, &period, home());
    assert!(matches!(again, Requested::Landed { .. }), "the period is made again from the arc made again: {again:?}");
    assert_eq!(calls.load(Ordering::SeqCst), 7);
}




/// A caller HELD FIRST (`model-routing`'s names, section 0a; the Gate's cover names its rows, landing 61): a person
/// let in with no role, given the powers of a request, whose reversible work asks by the Owner's row, calls
/// `summary.request` directly; the call is held for its own ask. The Owner's yes covers only this pack's own verbs below it (the Gate's rule R1), so the request's call of
/// the hub is held for ONE ask of its own. That call names the place's fill turn, so its yes carries the hub's walk,
/// its attempt and the writer's fill below it: no third ask, the writer called once, the summary landed. (A writer
/// whose serve is a one-way send asks for itself under any yes, a stricter class: the door of the member's held
/// request proves that ask.)
#[test]
fn a_request_held_first_asks_for_itself_and_for_the_hubs_call_and_that_yes_carries_the_walk_and_the_one_call_of_the_writer() {
    use core_pack_api::decls::grant::{Holder, Reach};
    use pack_span_summary::calls;
    let (mut vault, calls_made) = vault_whose_writer(true, false);
    let guest = vault.let_in("guest-a", None);
    let mut powers = vec![verbs::REQUEST, TURN_POST, calls::TALK_READ_THREAD, calls::MEMORY_READ, calls::MODEL_GENERATE];
    powers.extend(calls::MODEL_INSIDE_GENERATE);
    vault.give(Holder::person(guest.person), None, &powers, Reach::At(home()));
    vault.always_ask_for_reversible_work_of(guest.person);
    let s = session("held-first");
    let posted = vault.call_as(&guest.key, TURN_POST, &TurnPosted { session: s, text: "The guest's turn.".into(), summary_reply: false, level: level::PRIVATE }, home());
    if matches!(posted, core_gate::types::CallAnswer::Held { .. }) {
        vault.answer_the_one_open_ask();
        let (_, refusals) = vault.ticks_and_refusals(4);
        assert!(refusals.is_empty(), "the guest's turn is posted: {refusals:?}");
    }
    let answer = vault.call_as(&guest.key, verbs::REQUEST, &request(Span::Session { session: s }), home());
    assert!(matches!(answer, core_gate::types::CallAnswer::Held { .. }), "the guest's request waits for its own ask: {answer:?}");
    let mut asked = 0;
    while !vault.open_asks().is_empty() && asked < 4 {
        asked += 1;
        assert_eq!(calls_made.load(Ordering::SeqCst), 0, "the writer is not called before the last yes");
        vault.answer_the_one_open_ask();
        let (_, refusals) = vault.ticks_and_refusals(8);
        assert!(refusals.is_empty(), "nothing refused: {refusals:?}");
    }
    assert_eq!(asked, 2, "two asks: the request's own, then its call of the hub's; the walk, its attempt and the fill below that call ask nothing more");
    assert_eq!(calls_made.load(Ordering::SeqCst), 1, "the writer is called once");
    assert_eq!(summaries(&mut vault).len(), 1, "the summary landed");
}
