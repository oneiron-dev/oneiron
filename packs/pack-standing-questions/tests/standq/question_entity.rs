//! Piece D (the lead's ruling SQ2-1 a): what a person wrote of a question is an entity of Memory's for each version
//! (its label the words, its answer type, options and criteria claims about it); the ids, selectors, states and
//! moments stay in rows of the pack's own tables written from that entity in the same batch.

use crate::{create, home, rows_of_table, unit, vault};
use core_pack_api::rows::memory::{EntityId, TABLE_ENTITY};
use core_pack_api::rows::store::RowKey;
use pack_standing_questions::criteria::QuestionCriteria;
use pack_standing_questions::forms::{AnswerType, Keeping, QuestionAsked, QuestionAuthored, QuestionEdited, QuestionShown, QuestionWritten, QuestionsShown};
use pack_standing_questions::{kinds, verbs};

/// Every word below is one no other row of the test holds.
const WORDS_1: &str = "Is the bittern hiding among the reeds?";
const WORDS_2: &str = "Is the bittern booming from the reedbed?";

fn authored(words: &str) -> QuestionAuthored {
    let criteria = QuestionCriteria { yes_if_all: vec!["egrets nearby".into()], no_if_any: vec!["spoonbill seen".into()], not_a_reason_to_say_no: vec!["plover calls".into()] };
    QuestionAuthored {
        words: words.into(),
        answer_type: AnswerType::Choice { options: vec!["crouching".into(), "wading".into()] },
        criteria,
        units: (0..3).map(unit).collect(),
        joins: Vec::new(),
        keeping: Keeping::Once,
        binding: None,
    }
}

/// The question as `standq.read` shows it to the Owner: the test's units are ids no row stands for, which no reader
/// may read, so no id of one is shown.
fn as_shown(words: &str) -> QuestionAuthored {
    QuestionAuthored { units: Vec::new(), ..authored(words) }
}

fn entity_key(question: EntityId) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, question.0)
}

/// (2) Version 2 and version 1 read as they did: each version is an entity of its own, and `standq.read` gives
/// each whole, in the form a caller has always read.
#[test]
fn each_version_is_an_entity_of_its_own_and_both_read_whole_as_written() {
    let mut vault = vault();
    let written = create(&mut vault, &authored(WORDS_1), home());
    let edited: QuestionWritten = vault.owner(verbs::EDIT, &QuestionEdited { question: written.question, from_version: 1, authored: authored(WORDS_2) }, home());
    assert_eq!(edited.version, 2);
    let v1: QuestionShown = vault.owner(verbs::READ, &QuestionAsked { question: written.question, version: Some(1) }, home());
    let v2: QuestionShown = vault.owner(verbs::READ, &QuestionAsked { question: written.question, version: None }, home());
    assert_eq!((v1.row.version, &v1.row.authored), (1, &as_shown(WORDS_1)));
    assert_eq!((v2.row.version, &v2.row.authored), (2, &as_shown(WORDS_2)));
    let listed: QuestionsShown = vault.owner(verbs::LIST, &(), home());
    assert_eq!(listed.questions.iter().map(|q| (q.version, q.words.as_str())).collect::<Vec<_>>(), [(2, WORDS_2)]);
    let entities = rows_of_table(&mut vault, TABLE_ENTITY.as_str());
    assert_eq!(entities.iter().filter(|(_, row)| row.kind == kinds::QUESTION).count(), 2, "one entity for each version");
    assert_eq!(rows_of_table(&mut vault, "standq.version").len(), 2, "one row of ids for each version");
}
