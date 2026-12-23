//! The sentences of the gate (the brief, section 6) as far as they hold on the core as it is, each test named as
//! what it proves, and the four every pack owes (the guide, part 6).

use crate::{create, done_as, elsewhere, home, question, rows_of_table, unit, vault};
use core_pack_api::decls::grant::pack_holder;
use pack_standing_questions::forms::{AskAsked, AskDone, Keeping, QuestionAsked, QuestionNamed, QuestionShown, QuestionState, QuestionWritten, QuestionsShown};
use pack_standing_questions::{PACK, kinds, verbs};
use proofs_host::{done, refused};

const WORDS_1: &str = "Is the heron standing in the shallows?";
const WORDS_2: &str = "Is the grey heron standing still in the shallows?";
const DAY_MS: u64 = 86_400_000;

fn ten_units() -> Vec<core_pack_api::rows::memory::EntityId> {
    (0..10).map(unit).collect()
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
    assert_eq!(rows_of_table(&mut vault, "standq.version").len(), 1);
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

// Guards: another member must not take over the owner's standing question.
#[test]
fn a_question_is_edited_paused_and_asked_by_its_own_asker_alone() {
    use pack_standing_questions::forms::QuestionEdited;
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
    assert_eq!((shown.row.version, shown.state, shown.row.authored.words.as_str()), (1, QuestionState::Running, WORDS_1), "nothing of the member's calls was written");
    let mine: QuestionWritten = done_as(vault.call_as(&member.key, verbs::CREATE, &question(WORDS_2, ten_units(), Keeping::Once), home()));
    let paused: QuestionWritten = done_as(vault.call_as(&member.key, verbs::PAUSE, &QuestionNamed { question: mine.question }, home()));
    assert_eq!(paused.state, QuestionState::Paused, "the member writes on their own question");
}
