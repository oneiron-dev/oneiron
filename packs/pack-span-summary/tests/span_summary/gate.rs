//! The sentences of the gate, through the base host with the set-up of `proofs-host`.

use super::stand_ins::{self, NOTE_PUT, NotePut, TURN_POST, TurnPosted, WRITER_WORDS, note_key, turn_key};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_span_summary::forms::{CoversShown, RequestAsked, Requested, Span, State, SummaryNamed, SummaryRead};
use pack_span_summary::{declaration, kinds, verbs};
use core_pack_api::rows::memory::TABLE_ENTITY;
use proofs_host::{Build, Vault, refused};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("summary.test"), &[b"home"]))
}

fn session(name: &str) -> Id {
    Id::of(Purpose::new("summary.test"), &[name.as_bytes()])
}

/// A rooted vault with the summary pack and the test packs in the place of talk and notes, and the stand-in
/// writer (with no offer unless `with_writer`); each installed with the core's verb and one tick.
pub fn vault(with_writer: bool) -> (Vault, Arc<AtomicUsize>) {
    let (talk, talk_body) = stand_ins::talk();
    let (notes, notes_body) = stand_ins::notes();
    let (model, model_body, calls) = stand_ins::model(with_writer);
    let build = Build::default().with_pack(talk.clone(), talk_body).with_pack(notes.clone(), notes_body).with_pack(model.clone(), model_body).with_pack(declaration(), pack_span_summary::body());
    let mut vault = Vault::open(build);
    vault.install(&talk);
    vault.install(&notes);
    vault.install(&model);
    vault.install(&declaration());
    (vault, calls)
}

pub fn post(vault: &mut Vault, session: Id, text: &str) -> Id {
    vault.owner(TURN_POST, &TurnPosted { session, text: text.into(), summary_reply: false }, home())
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
    let _reply: Id = vault.owner(TURN_POST, &TurnPosted { session: s, text: "An earlier summary's reply.".into(), summary_reply: true }, home());
    let second = post(&mut vault, s, "It came back with a fish.");
    let summary = landed(&mut vault, &request(Span::Session { session: s }));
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
    let again: Requested = vault.owner(verbs::REQUEST, &asked, home());
    assert_eq!(again, Requested::Unchanged { summary });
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
    assert_eq!(calls.load(Ordering::SeqCst), 1, "the writer was asked once and had no offer");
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

#[test]
fn a_reader_who_may_not_read_one_cover_gets_neither_the_summary_nor_its_covers() {
    let (mut vault, _) = vault(true);
    let bob = vault.let_in("Bob", Some(home()));
    let s = session("two readers");
    let own: Id = vault.done_by(Some(bob.key), TURN_POST, &TurnPosted { session: s, text: "Bob saw the kestrel.".into(), summary_reply: false }, home());
    let hidden: Id = vault.owner(TURN_POST, &TurnPosted { session: s, text: "The Owner's line elsewhere.".into(), summary_reply: false }, elsewhere());
    let summary = landed(&mut vault, &request(Span::Session { session: s }));
    let covers: CoversShown = vault.owner(verbs::COVERS, &SummaryNamed { summary }, home());
    let mut keys: Vec<_> = covers.covers.iter().map(|c| c.key.clone()).collect();
    keys.sort();
    let mut both = vec![turn_key(own), turn_key(hidden)];
    both.sort();
    assert_eq!(keys, both, "the Owner may read both covers");
    let shown: Option<core_gate::core_body::part_a::memory::SeenRow> = vault.done_by(Some(bob.key), memory_verbs::READ_ROW, &turn_key(hidden), home());
    assert!(shown.is_none(), "Bob does not read the Owner's turn elsewhere");
    let refusal = refused(vault.call_as(&bob.key, verbs::READ, &SummaryNamed { summary }, home()));
    assert_eq!(refusal.word, pack_span_summary::words::NO_SUCH_SUMMARY, "Bob does not get the summary");
    let refusal = refused(vault.call_as(&bob.key, verbs::COVERS, &SummaryNamed { summary }, home()));
    assert_eq!(refusal.word, pack_span_summary::words::NO_SUCH_SUMMARY, "no cover is shown to Bob through a summary he may not read");
    let own_summary: SummaryRead = vault.owner(verbs::READ, &SummaryNamed { summary }, home());
    assert_eq!(own_summary.state, Some(State::Landed), "the Owner is given the summary");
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
    let (mut vault, _) = vault(true);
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
    vault.ticks_and_refusals(8);
    let summary_left = vault.tables_holding(WRITER_WORDS.as_bytes());
    let turn_left = vault.tables_holding(b"Marigold");
    assert!(turn_left.is_empty(), "the erase ran: {turn_left:?}");
    assert!(summary_left.is_empty(), "no stored row holds the summary's words once the erase of its cover ran: {summary_left:?}");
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
    let after = read(&mut vault, summary);
    let proposals: Vec<_> = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::PROPOSAL).map(|(k, _)| k).collect();
    vault.reopen();
    assert_eq!(proposals.len(), 1, "one proposal is stored");
    assert!(after.proposal.as_deref().is_some_and(|p| p.contains(WRITER_WORDS)), "summary.read gives the proposal beside the edit");
    assert_eq!(after.text.as_deref(), Some("My own words on the orchard."), "the person's edit stands");
    let held_in_a_proposal = vault.stored_rows().into_iter().any(|(_, row)| row.kind == kinds::PROPOSAL && row.body.windows(WRITER_WORDS.len()).any(|w| w == WRITER_WORDS.as_bytes()));
    vault.reopen();
    assert!(held_in_a_proposal, "the composed text waits beside the edit as a proposal");
    let stamped = vault.stored_rows().into_iter().any(|(key, row)| key.table.as_str() == "memory.document" && key.key.starts_with(&summary.to_stored()) && row.body.windows(b"My own words".len()).any(|w| w == b"My own words"));
    vault.reopen();
    assert!(stamped, "the edit is a row of the summary's document");
}

#[test]
fn data_with_no_copy_a_withdraw_archives_the_summary_and_changes_no_source_row() {
    let (mut vault, _) = vault(true);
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
    assert!(rows.iter().any(|(key, _)| key.table.as_str() == "memory.archive_mark" || key.key.ends_with(&summary.to_stored())), "the summary is archived");
    vault.reopen();
}

/// The installed pack used by a member through the role preset, with no step by hand: the request lands.
#[test]
fn a_member_with_the_preset_asks_for_the_summary_of_a_session_and_it_lands_with_one_call_of_the_writer() {
    let (mut vault, calls) = vault(true);
    let bob = vault.let_in("Bob", Some(home()));
    let s = session("member");
    let _: Id = vault.done_by(Some(bob.key), TURN_POST, &TurnPosted { session: s, text: "Bob's own turn.".into(), summary_reply: false }, home());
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
