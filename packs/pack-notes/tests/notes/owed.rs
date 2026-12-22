//! The four every pack owes.

use crate::set_up::{create, home, vault};
use pack_notes::forms::{ListArgs, NoteSeen};
use pack_notes::verbs;

#[test]
fn the_pack_is_installed_and_a_note_is_written_and_listed_with_no_step_by_hand() {
    let mut vault = vault();
    let note = create(&mut vault, "observation", "Garden", "the heirloom tomatoes ripen in august", home());
    let listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    assert_eq!(listed.iter().map(|n| n.note).collect::<Vec<_>>(), vec![note]);
}

use crate::set_up::{
    a_note, done_as, holding, locked, log_the_vault, note_key, rows_in, switch_notes_off,
};
use core_pack_api::decls::grant::{Holder, Reach};
use pack_notes::forms::{BriefView, Created, CreateArgs, DiaryRead, DiaryReadArgs, FindArgs, NoteFound, NoteNamed, NoteState, ReviewArgs, Verdict};
use pack_notes::kinds;

#[test]
fn after_a_close_a_reopen_and_a_tick_the_notes_stand_once_and_a_landing_named_again_writes_no_second_note() {
    let mut vault = vault();
    let landing = CreateArgs { origin: Some(b"transcript-0001".to_vec()), ..a_note("observation", "Call", "minutes of the call about irrigation") };
    let first: Created = vault.owner(verbs::CREATE, &landing, home());
    vault.reopen();
    vault.ticks(1);
    let again: Created = vault.owner(verbs::CREATE, &landing, home());
    assert_eq!(first.note, again.note, "the same origin is the same note");
    let listed: Vec<NoteSeen> = vault.owner(verbs::LIST, &ListArgs::default(), home());
    assert_eq!(listed.iter().map(|n| n.note).collect::<Vec<_>>(), vec![first.note], "one note after the reopen and the second landing");
}

const WORDS: &str = "quince marmalade ledger";
const TITLE: &str = "Pantry inventory";
const REASON: &str = "auditing the pantry notes";
// A locked reflection is put for its writer alone: its row is of the held kind (F02).
const NOTE_TABLE: &str = "memory.entity (notes.private_note)";

/// Sentence 8 as far as rows exist today, and the erase every pack owes, with the body switched off: the seal and
/// the review go in the erase's commit; no kept answer holds the note's words. The Gate's own row of a recorded
/// read stays where `notes.locked_access_log` was on: it holds the note's id and the reader's reason, no word of the
/// note (need NOTE-N5).
#[test]
fn with_the_body_switched_off_an_erase_of_a_note_takes_its_words_its_seal_and_its_review_from_every_stored_row_and_no_kept_answer_of_a_read_holds_its_words() {
    let mut vault = vault();
    vault.never_ask_for_reversible_work();
    let bea = vault.let_in("Bea", Some(home()));
    let cal = vault.let_in("Cal", Some(home()));
    vault.give(Holder::person(cal.person), None, &[verbs::DIARY_READ], Reach::At(home()));
    log_the_vault(&mut vault, true);
    let reflection = locked(a_note("reflection", TITLE, WORDS));
    let created: Created = done_as(&mut vault, &bea, verbs::CREATE, &reflection, home());
    let note = created.note;
    let _: NoteState = done_as(&mut vault, &bea, verbs::SEAL, &NoteNamed { note }, home());
    // The Owner's review hands him her sealed reflection's text: a RECORDED read (the lead's ruling), not a silent one.
    let owed: Vec<pack_notes::forms::NoteForReview> = vault.owner(verbs::REVIEW_NEXT, &pack_notes::forms::ReviewNextArgs::default(), home());
    let text_read = owed.iter().find(|review| review.note == note).expect("the sealed reflection is owed a review").text_read;
    let _: NoteNamed = vault.owner(verbs::REVIEW_RECORD, &ReviewArgs { note, text_read, verdict: Verdict::Skip, importance: 1, topic: None }, home());
    // Reads whose answers held the words: none is kept.
    let view: BriefView = done_as(&mut vault, &bea, verbs::BRIEF_VIEW, &NoteNamed { note }, home());
    let found: Vec<NoteFound> = done_as(&mut vault, &bea, verbs::FIND, &FindArgs { words: "marmalade".into(), kind: None, count: None }, home());
    // A member granted `notes.diary.read` is not the writer: a locked note is given to nobody but its writer and the
    // Owner (F02; q39's default), so his read is refused and records nothing. The Owner's read is recorded: the log is on.
    let not_his = proofs_host::refused(vault.call_as(&cal.key, verbs::DIARY_READ, &DiaryReadArgs { note, reason: REASON.into() }, home()));
    assert_eq!(not_his.word, pack_notes::words::NO_SUCH_NOTE, "{not_his}");
    let read: DiaryRead = vault.owner(verbs::DIARY_READ, &DiaryReadArgs { note, reason: REASON.into() }, home());
    assert_eq!((view.text.as_str(), found.len(), read.text.as_str()), (WORDS, 1, WORDS));

    // Where the bytes sit before the erase.
    let words_in = holding(&mut vault, WORDS.as_bytes());
    assert!(!words_in.is_empty() && words_in.iter().all(|table| table.starts_with("memory.")), "the words sit in Memory's rows alone, in no row of the pack's or the Gate's: {words_in:?}");
    assert_eq!(holding(&mut vault, TITLE.as_bytes()), vec![NOTE_TABLE.to_string()], "the title sits in the note's row");
    // Two recorded reads: the Owner's review of her sealed reflection (a locked note handed to another) and his read.
    assert_eq!((rows_in(&mut vault, &kinds::SEAL), rows_in(&mut vault, &kinds::REVIEW), rows_in(&mut vault, &kinds::READ_RECORD)), (1, 1, 2));

    switch_notes_off(&mut vault);
    vault.erase(&note_key(note), home());
    assert!(holding(&mut vault, WORDS.as_bytes()).is_empty(), "no stored row holds the note's words after the erase");
    assert!(holding(&mut vault, TITLE.as_bytes()).is_empty(), "nor its title");
    assert_eq!((rows_in(&mut vault, &kinds::SEAL), rows_in(&mut vault, &kinds::REVIEW)), (0, 0), "the seal and the review went with their note");
    // What stays: the Gate's row of the recorded read, with the reader's own reason and the note's id.
    assert_eq!(holding(&mut vault, REASON.as_bytes()), vec!["notes.read_record (notes.read_record)".to_string()], "the recorded read stays, with the reader's reason");
}
