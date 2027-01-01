use super::*;
use super::gate::journal;
use core_pack_api::base::fingerprint::file_hash;
use pack_code_mode::call_journal::CallAnswer as Journalled;
use pack_code_mode::forms::RunState;

#[test]
fn a_call_row_holds_neither_the_answer_nor_any_hash_of_it() {
    let (mut vault, script) = scripted();
    give_the_pack(&mut vault, &[notes::LIST]);
    let answer: RunAnswer = vault.owner(verbs::EXECUTE, &program("list", &[notes::LIST]), home());
    assert_eq!(answer.state, RunState::Finished);
    let handed = script.handed.lock().expect("the handed answers").clone();
    let [handed] = handed.as_slice() else { panic!("the guest was handed one answer: {handed:?}") };
    let rows = journal(&mut vault);
    assert_eq!(rows.len(), 1, "one call row");
    assert_eq!(rows[0].answer, Journalled::AnswerWithheld, "the stored call row is the marker alone");
    let holding = vault.tables_holding(&file_hash(handed));
    assert!(holding.is_empty(), "no row holds a digest of the answer: {holding:?}");
}

#[test]
fn an_owners_record_written_from_a_row_is_parked_while_the_key_is_on() {
    let (mut vault, script) = scripted();
    set_review(&mut vault, true);
    use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    let source = vault.keep_record("words-from-a-page", home());
    let copied = PutRecordInput {
        kind: Name::new("memory.record"),
        text: "# list".into(),
        fields: Default::default(),
        source: core_pack_api::rows::memory::Source::UserStated,
        level: core_pack_api::rows::scope::level::PRIVATE,
        written_from: vec![source],
        origin: b"origin-from-page-0002".to_vec(),
        occurred: None,
    };
    let key = vault.owner_at(PUT_RECORD, &copied, home());
    let parked: RunAnswer = vault.owner(verbs::EXECUTE, &from_record(&key), home());
    assert_eq!(parked.state, RunState::AwaitingReview, "a record written from a row takes the review lane");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 0);
}

