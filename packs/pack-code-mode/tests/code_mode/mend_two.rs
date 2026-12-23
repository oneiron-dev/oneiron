//! The doors of the second mend run (two readings of code-mode-2): a call row keeps no digest of an answer, the
//! free lane is the Owner's own hand only, program bytes are always args, and a core word stops a replay. Each test
//! was seen to fail on the tree before its mend (`before-mend.log` of the run).

use super::*;
use core_pack_api::base::fingerprint::file_hash;
use pack_code_mode::call_journal::{CallAnswer as Journalled, JournalEntry};
use pack_code_mode::forms::RunState;
use pack_code_mode::{kinds};

fn named(record: Id) -> Execute {
    Execute { source: CodeSource::Record { record }, ..program("", &[notes::LIST]) }
}

/// The Owner's record of `text`, stated by him and written from `from`: its id.
fn record_by(vault: &mut Vault, origin: &str, text: &str, from: Vec<core_pack_api::rows::store::RowKey>) -> Id {
    use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
    use core_pack_api::rows::memory::Source;
    use core_pack_api::rows::store::RowKey;
    let put = PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: core_pack_api::rows::scope::level::PRIVATE,
        written_from: from,
        origin: origin.as_bytes().to_vec(),
        occurred: None,
    };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&put).expect("plain data"), ..Default::default() };
    let (bytes, _) = proofs_host::done(vault.call(None, PUT_RECORD, frame, home()), &PUT_RECORD);
    let key: RowKey = proofs_host::decode(&bytes);
    Id::from_stored(&key.key).expect("a record's key is its id")
}

fn journal(vault: &mut Vault) -> Vec<JournalEntry> {
    let rows = vault.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::CALL).map(|(_, row)| row.read_in_form::<JournalEntry>().expect("a call row reads")).collect();
    vault.reopen();
    rows
}

/// Ruling 1: a call row keeps no digest of the answer a read gave: no table holds the plain BLAKE3 of the bytes the
/// guest was handed (a reader of the run could test a guess against it), nor those bytes.
#[test]
fn a_call_row_holds_neither_the_answer_nor_any_hash_of_it() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    give_the_pack(&mut vault, &[notes::LIST]);
    let answer = answer_of(vault.owner_answer(verbs::EXECUTE, &program("list", &[notes::LIST]), home()));
    assert_eq!(answer.state, RunState::Finished);
    let handed = script.handed.lock().expect("the handed answers").clone();
    let [handed] = handed.as_slice() else { panic!("the guest was handed one answer: {handed:?}") };
    let rows = journal(&mut vault);
    assert_eq!(rows.len(), 1, "one call row");
    assert_eq!(rows[0].answer, Journalled::AnswerWithheld, "the stored call row is the marker alone");
    let holding = vault.tables_holding(&file_hash(handed));
    assert!(holding.is_empty(), "no row holds a digest of the answer: {holding:?}");
}

// Loss guarded: code copied from a row runs with no review under the free lane.
#[test]
fn an_owners_record_written_from_a_row_is_parked_while_the_key_is_on() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    review_on(&mut vault);
    let outside = record_by(&mut vault, "origin-page-0001", "words-from-a-page", Vec::new());
    let written_from = vec![core_pack_api::rows::memory::record_key(core_pack_api::rows::memory::RecordId(outside))];
    let from_outside = record_by(&mut vault, "origin-from-page-0002", "# list", written_from);
    let parked = answer_of(vault.owner_answer(verbs::EXECUTE, &named(from_outside), home()));
    assert_eq!(parked.state, RunState::AwaitingReview, "a record written from a row takes the review lane");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 0);
}

