//! The doors of the second mend run (two readings of code-mode-2): a call row keeps no digest of an answer, the
//! free lane is the Owner's own hand only, program bytes are always args, and a core word stops a replay. Each test
//! was seen to fail on the tree before its mend (`before-mend.log` of the run).

use super::*;
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_pack_api::base::fingerprint::file_hash;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::rows::memory::{RecordBody, Source, TABLE_RECORD};
use core_pack_api::rows::store::RowKey;
use pack_code_mode::call_journal::{CallAnswer as Journalled, JournalEntry};
use pack_code_mode::forms::RunState;
use pack_code_mode::{kinds, words};

/// A record of `text` put at `home()` by `who` (the Owner when `None`) with the core's own `memory.put_record`,
/// stated by its writer, written from `from`: its id.
fn record_by(vault: &mut Vault, who: Option<&proofs_host::LetIn>, origin: &str, text: &str, from: Vec<RowKey>) -> Id {
    let put = PutRecordInput {
        kind: Name::new("memory.record"),
        text: text.into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: core_pack_api::rows::scope::level::PRIVATE,
        written_from: from,
        origin: origin.as_bytes().to_vec(),
    };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&put).expect("plain data"), ..Default::default() };
    let answer = vault.call(who.map(|person| person.key), PUT_RECORD, frame, home());
    let (bytes, _) = proofs_host::done(answer, &PUT_RECORD);
    let key: RowKey = proofs_host::decode(&bytes);
    Id::from_stored(&key.key).expect("a record's key is its id")
}

fn named(record: Id) -> Execute {
    Execute { source: CodeSource::Record { record }, ..program("", &[notes::LIST]) }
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

/// Ruling 2: a member's own statement is no record of the Owner's: while the review key is on, a program it holds is
/// kept unrun, awaiting review.
#[test]
fn a_members_user_stated_record_is_parked_for_review_while_the_key_is_on() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let member = vault.let_in("member-writer-0001", Some(home()));
    vault.give(Holder::person(member.person), None, &[PUT_RECORD], Reach::Vault);
    let record = record_by(&mut vault, Some(&member), "origin-member-0001", "# list", Vec::new());
    review_on(&mut vault);
    let ran = answer_of(vault.owner_answer(verbs::EXECUTE, &named(record), home()));
    assert_eq!((ran.state, ran.calls), (RunState::AwaitingReview, 0), "a member's record takes the review lane");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 0, "no guest was started");
}

/// Ruling 2: a record the Owner wrote FROM another row (its words may be that row's, written outside the Owner's
/// hand) takes the review lane while the key is on. (Since the third mend the Owner's plain record is parked too:
/// `the_owners_plain_record_is_parked_while_the_key_is_on_and_screened_while_it_is_off`.)
#[test]
fn an_owners_record_written_from_a_row_is_parked_while_the_key_is_on() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    review_on(&mut vault);
    let outside = record_by(&mut vault, None, "origin-page-0001", "words-from-a-page", Vec::new());
    let from_outside = record_by(&mut vault, None, "origin-from-page-0002", "# list", vec![core_pack_api::rows::memory::record_key(core_pack_api::rows::memory::RecordId(outside))]);
    let parked = answer_of(vault.owner_answer(verbs::EXECUTE, &named(from_outside), home()));
    assert_eq!(parked.state, RunState::AwaitingReview, "a record written from a row takes the review lane");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 0);
}

/// Ruling 2 and the reading's LOW on the agent door: with the review key ON an agent's run of handed code waits on
/// the Owner's yes, and after the yes it is still kept unrun; the run's record is stored as the agent's generated work.
#[test]
fn an_agents_handed_code_stays_unrun_while_the_key_is_on_and_its_record_says_generated() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    review_on(&mut vault);
    let agent = vault.let_in_agent("agent-runner-0002", Some(home()));
    let held = vault.call_as(&agent.key, verbs::EXECUTE, &program("list", &[notes::LIST]), home());
    assert!(matches!(held, CallAnswer::Held { .. }), "an agent's act waits on the Owner's yes first: {held:?}");
    let (receipts, refused) = vault.confirm_every_open_ask();
    assert!(refused.is_empty(), "{refused:?}");
    let receipt = receipts.iter().find(|r| r.verb == verbs::EXECUTE).expect("the execute ran at the yes");
    let record = receipt.changed.iter().find(|k| k.table == TABLE_RECORD).expect("the run's record was put").clone();
    let body = vault.stored_rows().into_iter().find(|(k, _)| k == &record).and_then(|(_, row)| row.read::<RecordBody>()).expect("the run's record reads");
    vault.reopen();
    assert_eq!(body.source, Source::Generated, "the stored source is the agent's generated work");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 0, "handed code stays unrun while the key is on");
}

/// Ruling 3: program bytes are always the args of the call: seven zero bytes (which postcard reads as an empty input
/// frame) reach the verb as its args and are answered, never judged as an empty frame.
#[test]
fn seven_zero_bytes_reach_the_verb_as_args_never_as_an_empty_frame() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    give_the_pack(&mut vault, &[notes::LIST]);
    let answer = answer_of(vault.owner_answer(verbs::EXECUTE, &program("zeros", &[notes::LIST]), home()));
    let first = text(&answer).lines().next().unwrap_or_default().to_owned();
    assert!(first.starts_with("zeros answered"), "the verb read the seven bytes as its args: {first}");
}

/// Ruling 4: a core word is the Gate's whatever the called verb's prefix: `gate.direct_only` on
/// `grant.give` (direct-only, before any Grant) is journalled `GateRefused`, so is the core's word
/// on `pack.switch_off`, and a resume
/// stops at the first. (`pack.input_frame` on a `pack.*` verb, and every other core notion, is the unit test
/// `a_core_word_is_the_gates_whatever_verb_was_called`: the base host does not reach that word on a pack verb.)
#[test]
fn a_core_word_on_a_core_verb_is_journalled_as_the_gates_and_stops_a_replay() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    script.stopping.store(true, Ordering::SeqCst);
    let imports = [Name::new("grant.give"), Name::new("pack.switch_off"), notes::LIST];
    let stopped = answer_of(vault.owner_answer(verbs::EXECUTE, &program("call grant.give\ncall pack.switch_off\nstop\nlist", &imports), home()));
    script.stopping.store(false, Ordering::SeqCst);
    let rows = journal(&mut vault);
    let answers: Vec<Journalled> = rows.iter().map(|e| e.answer.clone()).collect();
    assert_eq!(answers.len(), 2, "two calls journalled: {answers:?}");
    assert_eq!(
        answers[0],
        Journalled::GateRefused {
            word: "gate.direct_only".into(),
        },
        "grant.* on grant.give is the Gate's",
    );
    match &answers[1] {
        Journalled::GateRefused { word } => assert!(core_pack_api::rows::store::CORE_PREFIXES.iter().any(|p| Name::parse(word).is_ok_and(|w| w.is_under(p))), "a core word: {word}"),
        other => panic!("the call of pack.switch_off is the Gate's refusal, not {other:?}"),
    }
    assert_eq!(word(vault.owner_answer(verbs::RESUME, &run_named(stopped.run), home())), words::PROGRAM_FAILED, "the replay stops at the core's word");
    assert_eq!(journal(&mut vault), rows, "a stopped replay writes nothing");
}

/// Ruling 5: every guest is screened as Python before it starts (old `script_policy.rs`), whatever the review key: a
/// handed script that calls `exec` by its plain name is refused, no run is written and no guest is started, with the
/// key off and with the key on (where it is refused, not parked). The cookie that hides `exec` in a comment is the
/// third mend's door `a_coding_cookie_hiding_exec_in_a_comment_is_refused_with_no_run_and_no_guest_key_on_and_off`.
#[test]
fn a_handed_script_with_a_literal_exec_call_is_refused_before_start_with_the_key_on_and_off() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let foreign = Execute { code: "exec(\"x = 1\")\n".into(), source: CodeSource::Outside { origin: "https://pages.example.org/script".into() }, ..program("", &[notes::LIST]) };
    let refused = Name::new("codemode.script_refused");
    assert_eq!(word(vault.owner_answer(verbs::EXECUTE, &foreign, home())), refused, "refused with the key off");
    review_on(&mut vault);
    assert_eq!(word(vault.owner_answer(verbs::EXECUTE, &foreign, home())), refused, "refused, not parked, with the key on");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 0, "no guest was started");
    let runs = vault.stored_rows().into_iter().filter(|(_, row)| row.kind == kinds::RUN).count();
    vault.reopen();
    assert_eq!(runs, 0, "no run was written");
}

