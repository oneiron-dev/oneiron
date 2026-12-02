//! The sentences of the gate (the brief, section 6) as far as they hold on the core as it is, each test named as
//! what it proves, and the four every pack owes (the guide, part 6).

use crate::{create, done_as, elsewhere, home, question, rows_of_table, unit, vault};
use core_pack_api::decls::grant::pack_holder;
use pack_standing_questions::forms::{AskAsked, AskDone, Keeping, LabelsAsked, QuestionAsked, QuestionEdited, QuestionNamed, QuestionShown, QuestionState, QuestionWritten, QuestionsShown};
use pack_standing_questions::{PACK, kinds, verbs};
use proofs_host::{done, refused};

const WORDS_1: &str = "Is the heron standing in the shallows?";
const WORDS_2: &str = "Is the grey heron standing still in the shallows?";
const DAY_MS: u64 = 86_400_000;

fn ten_units() -> Vec<core_pack_api::rows::memory::EntityId> {
    (0..10).map(unit).collect()
}

/// Owed 1: installed by the core's verb and used with no step by hand: a question created, listed and read.
#[test]
fn installed_and_used_with_no_step_by_hand_a_question_is_created_listed_and_read() {
    let mut vault = vault();
    let written = create(&mut vault, &question(WORDS_1, ten_units(), Keeping::Once), home());
    assert_eq!((written.version, written.state), (1, QuestionState::Running));
    let listed: QuestionsShown = vault.owner(verbs::LIST, &(), home());
    assert_eq!(listed.questions.len(), 1);
    assert_eq!((listed.questions[0].question, listed.questions[0].words.as_str()), (written.question, WORDS_1));
    let shown: QuestionShown = vault.owner(verbs::READ, &QuestionAsked { question: written.question, version: None }, home());
    assert_eq!((shown.row.version, shown.row.asker), (1, vault.owner_person().into()));
    assert!(shown.answers.is_empty() && shown.labels.is_empty() && shown.windows.is_empty());
    let stored = rows_of_table(&mut vault, "standq.question");
    let version: pack_standing_questions::forms::QuestionRow = stored[0].1.read_in_form().expect("a version row");
    assert_eq!(version.authored.units, ten_units(), "the version keeps its ten units");
}

/// Sentence 1, the half the core lets through: one question over ten units, asked. The core offers no typed decision
/// a pack can call (need G9), so no unit is evaluated: nothing lands, no unit counts as a no, and the receipt says
/// why. (Ten decisions and ten claims: NOT PASSED, G9.)
#[test]
fn an_ask_of_ten_units_lands_nothing_and_counts_each_unit_as_not_evaluated_while_no_typed_decision_is_offered() {
    let mut vault = vault();
    let written = create(&mut vault, &question(WORDS_1, ten_units(), Keeping::Once), home());
    let (output, receipt) = done(vault.owner_answer(verbs::ASK, &AskAsked { question: written.question, units: None }, home()), &verbs::ASK);
    let asked: AskDone = proofs_host::decode(&output);
    assert_eq!((asked.landed, asked.not_evaluated, asked.unchanged), (0, 10, 0));
    assert_eq!(receipt.word.as_ref().map(|w| w.as_str()), Some("standq.not_evaluated"), "the sentence's own word");
    let stray = refused(vault.owner_answer(verbs::ASK, &AskAsked { question: written.question, units: Some(vec![unit(99)]) }, home()));
    assert_eq!(stray.word.as_str(), "standq.not_a_unit");
    let twice = refused(vault.owner_answer(verbs::ASK, &AskAsked { question: written.question, units: Some(vec![unit(3), unit(4), unit(3)]) }, home()));
    assert_eq!(twice.word.as_str(), "standq.unit_named_twice", "a unit named twice in an ask is refused");
    let claims = rows_of_table(&mut vault, "memory.claim");
    assert!(claims.iter().all(|(_, row)| row.kind != kinds::ANSWER), "no answer landed");
}

/// Sentence 2, its first clause: an edit writes version 2, and version 1 still reads as it was. (The answers of
/// version 1 naming version 1: NOT PASSED, G9: no answer lands.) An edit over a version that is not the current one
/// is refused, and the edit back writes one more version.
#[test]
fn standq_edit_makes_version_2_and_version_1_still_reads_as_version_1() {
    let mut vault = vault();
    let first = question(WORDS_1, ten_units(), Keeping::Once);
    let written = create(&mut vault, &first, home());
    let second = question(WORDS_2, ten_units(), Keeping::Once);
    let edited: QuestionWritten = vault.owner(verbs::EDIT, &QuestionEdited { question: written.question, from_version: 1, authored: second.clone() }, home());
    assert_eq!(edited.version, 2);
    let v1: QuestionShown = vault.owner(verbs::READ, &QuestionAsked { question: written.question, version: Some(1) }, home());
    let v2: QuestionShown = vault.owner(verbs::READ, &QuestionAsked { question: written.question, version: None }, home());
    assert_eq!((v1.row.version, v1.row.authored.words.as_str()), (1, WORDS_1));
    assert_eq!((v2.row.version, v2.row.authored.words.as_str()), (2, WORDS_2));
    let stale = refused(vault.owner_answer(verbs::EDIT, &QuestionEdited { question: written.question, from_version: 1, authored: first.clone() }, home()));
    assert_eq!(stale.word.as_str(), "standq.not_current");
    let back: QuestionWritten = vault.owner(verbs::EDIT, &QuestionEdited { question: written.question, from_version: 2, authored: first }, home());
    assert_eq!(back.version, 3);
    assert_eq!(rows_of_table(&mut vault, "standq.question").len(), 3, "one row for each version");
}

/// Sentence 2, its second clause, through the pack's own job on its cadence: a paused question is not asked, and
/// once resumed it is (every unit put to the decision; none lands while G9 is open).
#[test]
fn a_paused_question_is_not_refreshed_by_the_job_and_a_resumed_one_is() {
    let mut vault = vault();
    let standing = Keeping::Standing { on_arrival: false, every_seconds: Some(60) };
    let written = create(&mut vault, &question(WORDS_1, ten_units(), standing), home());
    let paused: QuestionWritten = vault.owner(verbs::PAUSE, &QuestionNamed { question: written.question }, home());
    assert_eq!(paused.state, QuestionState::Paused);
    let refreshes = |vault: &mut proofs_host::Vault| -> Vec<Option<String>> {
        let report = vault.tick_after(DAY_MS);
        report.receipts.iter().filter(|r| r.verb == verbs::REFRESH && r.actor == pack_holder(&PACK)).map(|r| r.word.as_ref().map(|w| w.to_string())).collect()
    };
    assert_eq!(refreshes(&mut vault), vec![None], "the job ran and asked no unit of the paused question");
    let _: QuestionWritten = vault.owner(verbs::RESUME, &QuestionNamed { question: written.question }, home());
    assert_eq!(refreshes(&mut vault), vec![Some("standq.not_evaluated".to_string())], "the job asked the resumed question's units");
}

/// Owed 2: close, reopen and tick: the question reads as it did, and one row stands for each version and the head.
#[test]
fn after_a_close_a_reopen_and_a_tick_the_question_is_as_it_was_and_one_row_stands_for_each() {
    let mut vault = vault();
    let written = create(&mut vault, &question(WORDS_1, ten_units(), Keeping::Once), home());
    let _: QuestionWritten = vault.owner(verbs::PAUSE, &QuestionNamed { question: written.question }, home());
    let again: QuestionWritten = vault.owner(verbs::PAUSE, &QuestionNamed { question: written.question }, home());
    assert_eq!(again.state, QuestionState::Paused, "a pause of a paused question changes nothing");
    vault.close();
    vault.reopen();
    vault.ticks(3);
    let shown: QuestionShown = vault.owner(verbs::READ, &QuestionAsked { question: written.question, version: None }, home());
    assert_eq!((shown.row.version, shown.state, shown.row.authored.words.as_str()), (1, QuestionState::Paused, WORDS_1));
    assert_eq!(rows_of_table(&mut vault, "standq.question").len(), 1);
    assert_eq!(rows_of_table(&mut vault, "standq.head").len(), 1);
}

/// Owed 3, and of sentence 6's second half only what can fail today (answers, labels and windows: NOT PASSED, G9):
/// a person in the same place without the power is refused; a member at the SAME place who may not read a unit is
/// shown the question and no id of that unit (the test's units are ids no row stands for: no reader may read one);
/// a member of another place is shown no question of this one.
#[test]
fn a_reader_at_the_same_place_is_shown_no_unit_out_of_reach_and_one_elsewhere_no_question() {
    let mut vault = vault();
    let written = create(&mut vault, &question(WORDS_1, ten_units(), Keeping::Once), home());
    let no_power = vault.let_in("a person with no role", None);
    let asked = QuestionAsked { question: written.question, version: None };
    let refusal = refused(vault.call_as(&no_power.key, verbs::READ, &asked, home()));
    assert!(refusal.word.as_str().starts_with("grant."), "refused by the Gate for want of the power: {refusal:?}");
    let here = vault.let_in("a member here", Some(home()));
    let shown: QuestionShown = done_as(vault.call_as(&here.key, verbs::READ, &asked, home()));
    assert_eq!(shown.row.version, 1, "the member of the place reads the question");
    assert!(shown.row.authored.units.is_empty(), "no id of a unit the member may not read: {:?}", shown.row.authored.units);
    let member = vault.let_in("a member elsewhere", Some(elsewhere()));
    let refusal = refused(vault.call_as(&member.key, verbs::READ, &asked, elsewhere()));
    assert_eq!(refusal.word.as_str(), "standq.no_such_question", "a question out of reach answers as one that is not there");
    let listed: QuestionsShown = done_as(vault.call_as(&member.key, verbs::LIST, &(), elsewhere()));
    assert!(listed.questions.is_empty());
    let refusal = refused(vault.call_as(&member.key, verbs::READ, &asked, home()));
    assert!(refusal.word.as_str().starts_with("grant."), "the member holds no power at the question's place: {refusal:?}");
}

/// Owed 4: with the pack's body switched off, the Owner's erase of a question's first version takes every version
/// and the head, and no stored row holds the question's words.
#[test]
fn with_the_body_switched_off_an_erase_of_the_question_takes_every_version_and_its_head() {
    let mut vault = vault();
    let written = create(&mut vault, &question(WORDS_1, ten_units(), Keeping::Once), home());
    let _: QuestionWritten = vault.owner(verbs::EDIT, &QuestionEdited { question: written.question, from_version: 1, authored: question(WORDS_2, ten_units(), Keeping::Once) }, home());
    assert!(!vault.tables_holding(b"heron").is_empty(), "the check below can see the words");
    vault.reopen();
    let off = core_pack::verbs::SWITCH_OFF;
    done(vault.owner_answer(off.clone(), &PACK, core_vault::log::log_place()), &off);
    let first = core_pack_api::rows::store::RowKey::new(kinds::TABLE_QUESTION, written.question.id().to_stored().to_vec());
    vault.erase(&first, home());
    assert!(vault.tables_holding(b"heron").is_empty(), "rows that keep the question's words: {:?}", vault.tables_holding(b"heron"));
    vault.reopen();
    assert!(rows_of_table(&mut vault, "standq.question").is_empty(), "every version went with the first");
    assert!(rows_of_table(&mut vault, "standq.head").is_empty(), "the head went with the first version");
}

/// The old `owned_head` rule, carried: a member of the question's place reads it, and is told it is not there when
/// they edit, pause or ask it; only its own asker writes on it. A resume clears an old failure's hold.
#[test]
fn a_question_is_edited_paused_and_asked_by_its_own_asker_alone() {
    let mut vault = vault();
    let written = create(&mut vault, &question(WORDS_1, ten_units(), Keeping::Once), home());
    let member = vault.let_in("a member here", Some(home()));
    let shown: QuestionShown = done_as(vault.call_as(&member.key, verbs::READ, &QuestionAsked { question: written.question, version: None }, home()));
    assert_eq!(shown.row.version, 1, "a reader of the place reads it");
    let named = QuestionNamed { question: written.question };
    let edit = QuestionEdited { question: written.question, from_version: 1, authored: question(WORDS_2, ten_units(), Keeping::Once) };
    for answer in [
        vault.call_as(&member.key, verbs::EDIT, &edit, home()),
        vault.call_as(&member.key, verbs::PAUSE, &named, home()),
        vault.call_as(&member.key, verbs::ASK, &AskAsked { question: written.question, units: None }, home()),
    ] {
        assert_eq!(refused(answer).word.as_str(), "standq.no_such_question");
    }
    let shown: QuestionShown = vault.owner(verbs::READ, &QuestionAsked { question: written.question, version: None }, home());
    assert_eq!((shown.row.version, shown.state), (1, QuestionState::Running), "nothing of the member's calls was written");
    let mine: QuestionWritten = done_as(vault.call_as(&member.key, verbs::CREATE, &question(WORDS_2, ten_units(), Keeping::Once), home()));
    let paused: QuestionWritten = done_as(vault.call_as(&member.key, verbs::PAUSE, &QuestionNamed { question: mine.question }, home()));
    assert_eq!(paused.state, QuestionState::Paused, "the member writes on their own question");
}

/// The read `typed-judgments` fits on, called NESTED from another pack's act (as that pack's fit will call it): it is
/// served, and its answer reads as `typed-judgments`' own pairs of a place and a labelled answer (its crate's form).
/// No label exists while no answer can land (G9): the page is empty and ends.
#[test]
fn standq_labels_is_served_to_a_nested_call_and_reads_as_typed_judgments_pairs() {
    use pack_typed_judgments::forms::LabelledAnswer;
    use proofs_host::calling_pack::{CALL, Called, calling};
    let (caller, caller_body) = calling(verbs::LABELS);
    let mut vault = proofs_host::Vault::open(proofs_host::Build::default().with_pack(pack_standing_questions::declaration(), pack_standing_questions::body()).with_pack(caller.clone(), caller_body));
    vault.install(&pack_standing_questions::declaration());
    vault.install(&caller);
    let written = create(&mut vault, &question(WORDS_1, ten_units(), Keeping::Once), home());
    let asked = LabelsAsked { question: Some(pack_standing_questions::forms::question_name(&written.question)), version: Some(1), after: None };
    let called: Called = vault.owner(CALL, &asked, home());
    let output = called.done.unwrap_or_else(|| panic!("the nested read is served: {:?}", called.refused));
    let (pairs, next): (Vec<(core_pack_api::rows::scope::Place, Option<LabelledAnswer>)>, Option<Vec<u8>>) = proofs_host::decode(&output);
    assert!(pairs.is_empty() && next.is_none());
}

/// Piece B through the Gate: the Owner's call of `standq.close` by hand, with a window's key, is refused by the
/// body (only the pack's own job closes a window, at its end) and writes nothing.
#[test]
fn standq_close_called_by_hand_by_the_owner_is_refused_and_writes_nothing() {
    let mut vault = vault();
    let written = create(&mut vault, &question(WORDS_1, ten_units(), Keeping::Once), home());
    let key = core_pack_api::rows::store::RowKey::new(kinds::TABLE_WINDOW, written.question.id().to_stored().to_vec());
    let refusal = refused(vault.owner_answer(verbs::CLOSE, &key, home()));
    assert_eq!(refusal.word.as_str(), "standq.window_not_due");
    for table in ["standq.window", "standq.label"] {
        assert!(rows_of_table(&mut vault, table).is_empty(), "nothing was written in {table}");
    }
}
