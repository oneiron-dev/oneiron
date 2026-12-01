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
