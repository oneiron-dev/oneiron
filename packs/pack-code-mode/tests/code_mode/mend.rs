//! The doors of the mend run (reading of code-mode-1): who may start a run, which code runs with no review, what a
//! call row keeps. Each test was seen to fail on the tree before its mend.

use super::*;
use core_gate::core_body::part_a::memory::{PUT_RECORD, PutRecordInput};
use core_gate::core_body::part_a::setting as setting_verbs;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::store::RowKey;
use pack_code_mode::call_journal::{CallAnswer as Journalled, JournalEntry};
use pack_code_mode::forms::RunState;
use pack_code_mode::typed_prepare::ProgramLanguage;
use pack_code_mode::{keys, kinds, words};

/// HIGH 2: bytes handed in with the call are outside code whatever label stands beside them. A program the caller
/// labels as the vault's own is kept unrun while the review key is on: no guest is started.
#[test]
fn bytes_labelled_as_the_vaults_own_are_kept_unrun_while_the_review_key_is_on() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    review_on(&mut vault);
    let answer = answer_of(vault.owner_answer(verbs::EXECUTE, &program("list", &[notes::LIST]), home()));
    assert_eq!((answer.state, answer.calls), (RunState::AwaitingReview, 0), "the label buys no lane");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 0, "no guest was started");
}

/// HIGH 2: a parked run stays parked after the Owner turns the key off: a change of the key bears on runs opened
/// after it and releases none (no reviewer's yes can be stored today: G171). The run can still be cancelled.
#[test]
fn a_parked_run_stays_parked_after_the_review_key_goes_off_and_can_be_cancelled() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    review_on(&mut vault);
    let mut outside = program("list", &[notes::LIST]);
    outside.source = CodeSource::Outside { origin: "https://pages.example.org/script".into() };
    let parked = answer_of(vault.owner_answer(verbs::EXECUTE, &outside, home()));
    assert_eq!(parked.state, RunState::AwaitingReview);
    proofs_host::done(vault.set(None, keys::OUTSIDE_CODE_REVIEW, Value::Bool(false)), &setting_verbs::SET);
    assert_eq!(word(vault.owner_answer(verbs::RESUME, &run_named(parked.run), home())), words::REVIEW_NEEDED);
    assert_eq!(script.loaded.load(Ordering::SeqCst), 0, "the key turned off released no parked run");
    let cancelled: pack_code_mode::forms::RunStatus = vault.owner(verbs::CANCEL, &run_named(parked.run), home());
    assert_eq!(cancelled.state, RunState::Cancelled, "a parked run is not stuck: its starter cancels it");
}

/// HIGH 2: a member who holds the power of `setting.set` (given by the Owner with the core's own `grant.give`)
/// cannot turn the RISKY review key off; the refusal names that the key is risky.
#[test]
fn a_members_change_of_the_risky_review_key_is_refused() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let member = vault.let_in("member-setter-0001", Some(home()));
    vault.give(Holder::person(member.person), None, &[setting_verbs::SET], Reach::Vault);
    let refused = word(vault.set_signed(Some(member.key), keys::OUTSIDE_CODE_REVIEW, Value::Bool(false)));
    assert_eq!(refused, Name::new("setting.risky_needs_owner"));
}

/// HIGH 2: code is the vault's own only when the call names a record of the vault that holds it: the body reads
/// those bytes through the act's view, and the run says it is the vault's own. A run's own record (whose text was
/// handed in) is no such record: a run of it says it is outside code. While the key is on, both are kept unrun (the
/// free lane is closed: ruling 2 of the third mend, CMODE-BODY-WROTE).
#[test]
fn a_program_named_by_the_owners_record_is_the_vaults_own_and_a_runs_own_record_does_not_launder_handed_code() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let put = PutRecordInput {
        kind: Name::new("memory.record"),
        text: "# list".into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: core_pack_api::rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin: b"codemode-test-program".to_vec(),
    };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&put).expect("plain data"), ..Default::default() };
    let (bytes, _) = proofs_host::done(vault.owner_frame(PUT_RECORD, frame, home()), &PUT_RECORD);
    let key: RowKey = proofs_host::decode(&bytes);
    let record = Id::from_stored(&key.key).expect("a record's key is its id");
    let named = Execute {
        code: String::new(),
        input: b"marker-input-kestrel".to_vec(),
        imports: vec![notes::LIST],
        source: CodeSource::Record { record },
        framed: Vec::new(),
        language: ProgramLanguage::Python,
    };
    let outside = |vault: &mut Vault, run: Id| {
        let (bytes, _) = proofs_host::done(vault.owner_answer(verbs::STATUS, &run_named(run), home()), &verbs::STATUS);
        forms::read::<pack_code_mode::forms::RunStatus>(&bytes).expect("a status reads").outside
    };
    let ran = answer_of(vault.owner_answer(verbs::EXECUTE, &named, home()));
    assert_eq!(ran.state, RunState::Finished, "with the key off the vault's own record runs after the screen");
    assert!(!outside(&mut vault, ran.run), "the run says it is the vault's own");
    let handed = answer_of(vault.owner_answer(verbs::EXECUTE, &program("list", &[notes::LIST]), home()));
    let laundered = Execute { source: CodeSource::Record { record: handed.run }, ..named.clone() };
    let again = answer_of(vault.owner_answer(verbs::EXECUTE, &laundered, home()));
    assert!(outside(&mut vault, again.run), "a run's record holds handed code: it is no record of the vault's own");
    let started = script.loaded.load(Ordering::SeqCst);
    review_on(&mut vault);
    assert_eq!(answer_of(vault.owner_answer(verbs::EXECUTE, &laundered, home())).state, RunState::AwaitingReview, "the key on: laundered code kept unrun");
    assert_eq!(script.loaded.load(Ordering::SeqCst), started, "no guest was started for it");
    assert_eq!(answer_of(vault.owner_answer(verbs::EXECUTE, &named, home())).state, RunState::Finished, "the key on: the Owner's own record runs");

    let both = Execute { code: "list".into(), ..named };
    assert_eq!(word(vault.owner_answer(verbs::EXECUTE, &both, home())), words::INPUT_UNREADABLE, "a named record and handed bytes at once are refused");
}

/// HIGH 1: an agent of the vault starts a run (its row's source follows the proved writer: an agent's generated
/// work), and an agent who may not see it gets `codemode.unknown_run` (sentence 5 again for an agent).
#[test]
fn an_agent_starts_a_run_and_an_agent_elsewhere_is_not_shown_it() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let agent = vault.let_in_agent("agent-runner-0001", Some(home()));
    let held = vault.call_as(&agent.key, verbs::EXECUTE, &program("list", &[notes::LIST]), home());
    assert!(matches!(held, CallAnswer::Held { .. }), "an agent's act waits on the Owner's yes first: {held:?}");
    let (receipts, refused) = vault.confirm_every_open_ask();
    assert!(refused.is_empty(), "the agent's run is not refused (memory.source_not_the_writers before the mend): {refused:?}");
    let receipt = receipts.iter().find(|r| r.verb == verbs::EXECUTE).expect("the execute ran at the yes");
    let record = receipt.changed.iter().find(|k| k.table == core_pack_api::rows::memory::TABLE_RECORD).expect("the run's record was put");
    let run = Id::from_stored(&record.key).expect("a record's key is its id");
    let (bytes, _) = proofs_host::done(vault.call_as(&agent.key, verbs::STATUS, &run_named(run), home()), &verbs::STATUS);
    let seen: pack_code_mode::forms::RunStatus = proofs_host::decode(&bytes);
    assert_eq!((seen.state, seen.calls), (RunState::Finished, 1));
    let away = vault.let_in_agent("agent-away-0001", Some(elsewhere()));
    assert_eq!(word(vault.call_as(&away.key, verbs::STATUS, &run_named(run), elsewhere())), words::UNKNOWN_RUN);
}

/// HIGH 3: a call row keeps no answer bytes of a read: the read (under a Grant the Owner gave the pack with the
/// core's own verb) is answered and handed to the guest in the act, and its call row holds the marker
/// `AnswerWithheld` alone. (Today the pack's nested list is shown none of the Owner's notes, so the answer is an
/// empty list: the note's absence from the call rows is no proof by itself; the stored form, which has no place for
/// answer bytes or a digest, is.)
#[test]
fn a_call_row_keeps_no_answer_bytes_of_a_read() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let _: PutOutput = vault.owner(notes::PUT, &PutArgs { text: "marker-note-plover".into() }, home());
    give_the_pack(&mut vault, &[notes::LIST]);
    let answer = answer_of(vault.owner_answer(verbs::EXECUTE, &program("list", &[notes::LIST]), home()));
    assert!(text(&answer).starts_with("list "), "the guest was handed the read's answer in the act: {}", text(&answer));
    let rows: Vec<JournalEntry> = vault.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::CALL).map(|(_, row)| row.read_in_form::<JournalEntry>().expect("a call row reads in its form")).collect();
    vault.reopen();
    let [entry] = rows.as_slice() else { panic!("one call row: {rows:?}") };
    assert_eq!(entry.answer, Journalled::AnswerWithheld, "the row keeps the marker alone: no answer bytes, no digest");
    let holding = vault.tables_holding(b"marker-note-plover");
    assert!(!holding.iter().any(|t| t.starts_with(kinds::CALL.as_str())), "no call row holds the note: {holding:?}");
}

/// MED 5: a call the Gate refused (`grant.missing_power`: the caller holds no
/// Grant on notes) is journalled as the Gate's word,
/// and a resume stops there, as the old cursor did, writing nothing; the run's starter may still cancel it.
#[test]
fn a_gate_refusal_is_journalled_as_the_gates_and_a_resume_stops_there() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    vault.never_ask_for_reversible_work();
    let member = vault.let_in("ungranted-notes-0001", None);
    vault.give(
        Holder::person(member.person),
        None,
        &[verbs::EXECUTE, verbs::RESUME, powers::READ],
        Reach::At(home()),
    );
    script.stopping.store(true, Ordering::SeqCst);
    let stopped = answer_of(vault.call_as(
        &member.key,
        verbs::EXECUTE,
        &program("list\nstop\nlist", &[notes::LIST]),
        home(),
    ));
    script.stopping.store(false, Ordering::SeqCst);
    let rows = |vault: &mut Vault| -> Vec<JournalEntry> {
        let rows = vault.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::CALL).map(|(_, row)| row.read_in_form::<JournalEntry>().expect("a call row reads")).collect();
        vault.reopen();
        rows
    };
    let before = rows(&mut vault);
    assert_eq!(before.iter().map(|e| e.answer.clone()).collect::<Vec<_>>(), [Journalled::GateRefused { word: "grant.missing_power".into() }]);
    let replay = vault.call_as(&member.key, verbs::RESUME, &run_named(stopped.run), home());
    assert_eq!(
        word(replay),
        words::PROGRAM_FAILED,
        "the replay stops at the Gate's word"
    );
    assert_eq!(rows(&mut vault), before, "a stopped replay writes nothing");
}

/// HIGH 3, the long output: an output longer than `codemode.result.inline_bytes` is kept as large bytes the run's end
/// row uses, and `codemode.result.read` gives a stretch of it through the READER's view: the Owner reads it, a
/// second reader who holds the powers at another place is not shown the run and reads nothing.
#[test]
fn a_kept_long_output_is_read_through_the_readers_view_or_not_at_all() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    proofs_host::done(vault.set(None, keys::RESULT_INLINE_BYTES, Value::Int(8)), &setting_verbs::SET);
    let answer = answer_of(vault.owner_answer(verbs::EXECUTE, &program("list", &[notes::LIST]), home()));
    assert!(answer.output.len() > 8, "the output is longer than the inline bytes");
    assert!(vault.tables_holding(b"marker-input-kestrel").iter().all(|t| !t.starts_with(kinds::RESULT.as_str())), "the end row keeps no inline copy");
    vault.reopen();
    let read = pack_code_mode::forms::ResultRead { run: answer.run, from: 4, len: 10 };
    let slice: pack_code_mode::forms::ResultSlice = vault.owner(verbs::RESULT_READ, &read, home());
    assert_eq!((slice.total, slice.bytes), (answer.output.len() as u64, answer.output[4..14].to_vec()), "the Owner reads the kept stretch");
    let away = vault.let_in("member-away-0003", Some(elsewhere()));
    assert_eq!(word(vault.call_as(&away.key, verbs::RESULT_READ, &read, elsewhere())), words::UNKNOWN_RUN);
}

/// MED 6 and ruling 3 of the second mend: an import the run names in `framed` hands the whole frame the program wrote
/// to the Gate unread and unchanged: the Gate judges it as the same frame called directly (here a list that names a
/// place while the verb acts at the call's place). The same bytes from an import NOT so named are its args.
#[test]
fn a_whole_frame_the_program_wrote_is_judged_as_the_same_frame_called_directly() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    give_the_pack(&mut vault, &[notes::LIST]);
    let frame = core_pack_api::ActInput { place: Some(elsewhere()), args: postcard::to_allocvec(&ListArgs { count: None }).expect("plain data"), ..Default::default() };
    let direct = word(vault.owner_frame(notes::LIST, frame, home()));
    let framed = Execute { framed: vec![notes::LIST], ..program("framed", &[notes::LIST]) };
    let answer = answer_of(vault.owner_answer(verbs::EXECUTE, &framed, home()));
    assert_eq!(text(&answer).lines().next(), Some(format!("framed refused {direct}").as_str()), "the same word as the direct call");
    let unmarked = answer_of(vault.owner_answer(verbs::EXECUTE, &program("framed", &[notes::LIST]), home()));
    assert_ne!(text(&unmarked).lines().next(), Some(format!("framed refused {direct}").as_str()), "unmarked bytes are args, not a frame");
    let stray = Execute { framed: vec![notes::FIND], ..program("framed", &[notes::LIST]) };
    assert_eq!(word(vault.owner_answer(verbs::EXECUTE, &stray, home())), words::INPUT_UNREADABLE, "a framed import must be an import");
}

/// Own reading of the mend run: a program read from a record is written from it, so an erase of that record (the
/// Owner's, confirmed, with this pack's body switched off) takes the program's words from the run's copy as well.
#[test]
fn an_erase_of_the_program_record_reaches_the_runs_copy_of_its_text() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let put = PutRecordInput {
        kind: Name::new("memory.record"),
        text: "# find marker-program-avocet".into(),
        fields: Default::default(),
        source: Source::UserStated,
        level: core_pack_api::rows::scope::level::PRIVATE,
        written_from: Vec::new(),
        origin: b"codemode-test-erased-program".to_vec(),
    };
    let frame = core_pack_api::ActInput { place: Some(home()), args: postcard::to_allocvec(&put).expect("plain data"), ..Default::default() };
    let (bytes, _) = proofs_host::done(vault.owner_frame(PUT_RECORD, frame, home()), &PUT_RECORD);
    let key: RowKey = proofs_host::decode(&bytes);
    let record = Id::from_stored(&key.key).expect("a record's key is its id");
    let named = Execute {
        code: String::new(),
        input: b"marker-input-kestrel".to_vec(),
        imports: vec![notes::FIND],
        source: CodeSource::Record { record },
        framed: Vec::new(),
        language: ProgramLanguage::Python,
    };
    let ran = answer_of(vault.owner_answer(verbs::EXECUTE, &named, home()));
    assert_eq!(ran.state, RunState::Finished);
    let holding = vault.tables_holding(b"marker-program-avocet");
    assert!(holding.len() >= 2, "the record and the run's copy hold the words: {holding:?}");
    vault.reopen();
    let off = core_pack::verbs::SWITCH_OFF;
    proofs_host::done(vault.owner_answer(off.clone(), &pack_code_mode::PACK, core_vault::log::log_place()), &off);
    vault.erase(&key, home());
    assert!(vault.tables_holding(b"marker-program-avocet").is_empty(), "{:?}", vault.tables_holding(b"marker-program-avocet"));
}
