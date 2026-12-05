//! The sentences of the gate (brief code-mode, section 6) that the core carries today, each a test named for the
//! clause it proves; and the four every pack owes. PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER (`Script`).

use super::*;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordId, record_key};
use pack_code_mode::call_journal::{CallAnswer as Journalled, JournalEntry};
use pack_code_mode::forms::{ResultRead, ResultSlice, RunState, RunStatus};
use pack_code_mode::{keys, kinds, words};

const FOUR_CALLS: &str = "list\nfind heron\nput a second heron\ncall pack.switch_off";

fn journal(vault: &mut Vault) -> Vec<JournalEntry> {
    let mut entries: Vec<JournalEntry> =
        vault.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::CALL).map(|(_, row)| row.read_in_form::<JournalEntry>().expect("a call row reads in its form")).collect();
    entries.sort_by_key(|entry| entry.number);
    vault.reopen();
    entries
}

fn status(vault: &mut Vault, run: Id) -> RunStatus {
    vault.owner(verbs::STATUS, &run_named(run), home())
}

/// The install is the core's verb and one tick; the Owner's program (handed in, with the review key off) runs through
/// the runner port to its end.
#[test]
fn installed_with_no_step_by_hand_a_program_runs_through_the_runner_port_to_its_end() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let answer = answer_of(vault.owner_answer(verbs::EXECUTE, &program("list", &[notes::LIST]), home()));
    assert_eq!(script.loaded.load(Ordering::SeqCst), 1, "one guest of the staged program was started");
    assert_eq!((answer.state.clone(), answer.calls), (RunState::Finished, 1));
    assert!(text(&answer).ends_with("input marker-input-kestrel"), "the guest was handed the caller's input: {}", text(&answer));
    let seen = status(&mut vault, answer.run);
    assert_eq!((seen.state, seen.calls, seen.outside), (RunState::Finished, 1, true), "code handed in with the call is outside code, run with the key off");
}

/// G34, measured: what the Gate of today hands the program for a read and a write the CALLER may make. Each of the
/// four imports is a real nested act, judged at that call, under the pack's own Grant, which CHOICE[CMODE-2] leaves
/// empty: each is refused `grant.missing_power`, the program is handed that refusal at that call and goes on, the
/// run ends, and every call is journalled as the Gate's refusal. The write wrote nothing. (Sentence 1: NOT PASSED, G34.)
#[test]
fn today_each_nested_call_is_refused_at_that_call_under_the_packs_empty_grant_and_journalled() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let _: PutOutput = vault.owner(notes::PUT, &PutArgs { text: "a heron at the pond".into() }, home());
    let imports = [notes::LIST, notes::FIND, notes::PUT, core_pack::verbs::SWITCH_OFF];
    let answer = answer_of(vault.owner_answer(verbs::EXECUTE, &program(FOUR_CALLS, &imports), home()));
    let lines: Vec<String> = text(&answer).lines().map(str::to_owned).collect();
    assert_eq!(
        lines,
        ["list refused grant.missing_power", "find refused grant.missing_power", "put refused grant.missing_power", "call refused grant.missing_power", "input marker-input-kestrel"],
        "the program was handed the Gate's refusal at each call and ran on to its end"
    );
    assert_eq!((answer.state, answer.calls), (RunState::Finished, 4));
    let journal = journal(&mut vault);
    assert_eq!(journal.iter().map(|e| (e.number, e.verb.clone())).collect::<Vec<_>>(), imports.iter().enumerate().map(|(n, v)| (n as u64, v.as_str().to_owned())).collect::<Vec<_>>());
    assert!(journal.iter().all(|e| e.answer == Journalled::GateRefused { word: "grant.missing_power".into() }), "{journal:?}");
    let notes: Vec<NoteSeen> = vault.owner(notes::LIST, &ListArgs { count: None }, home());
    assert_eq!(notes.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(), ["a heron at the pond"], "the program's put wrote no note");
}

/// Sentence 3, PART: the order of the calls after a reopen and `codemode.diverged` (NOT PASSED: a landed write is
/// not done again after a PROCESS stop, G34 and CMODE-NESTED-ANSWER). The Owner gives the pack a Grant of the three
/// verbs with the core's own verb, so each call is answered. A run stopped by a GUEST TRAP after its third call (the
/// put among them), the vault closed, opened again and ticked, then `codemode.resume`: the three journalled calls
/// are answered from the journal in their order, each with the marker that its answer is not at hand (the rows keep
/// no answer bytes), no call is made again (one note put, not two), and the run goes on live from the first call
/// past it. A program changed to make a different second call stops with `codemode.diverged`, writing nothing.
#[test]
fn sentence_3_part_after_a_guest_trap_and_a_reopen_resume_answers_the_journal_in_order_and_a_changed_call_stops_with_codemode_diverged() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let imports = reads_and_write();
    give_the_pack(&mut vault, &imports);
    let code = "list\nfind heron\nput a heron\nstop\nlist";

    script.stopping.store(true, Ordering::SeqCst);
    let stopped = answer_of(vault.owner_answer(verbs::EXECUTE, &program(code, &imports), home()));
    assert_eq!((stopped.state.clone(), stopped.calls), (RunState::Failed { word: Name::new("test.stopped") }, 3));
    let rows_of_run = |vault: &mut Vault, run: Id| -> Vec<(Vec<u8>, Vec<u8>)> {
        let prefix = [record_key(RecordId(run)).key, b"/c/".to_vec()].concat();
        let rows = vault.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::CALL && k.key.starts_with(&prefix)).map(|(k, r)| (k.key, r.body)).collect();
        vault.reopen();
        rows
    };
    let before = rows_of_run(&mut vault, stopped.run);
    assert_eq!(before.len(), 3);
    let herons = |vault: &mut Vault| -> usize {
        let notes: Vec<NoteSeen> = vault.owner(notes::LIST, &ListArgs { count: None }, home());
        notes.iter().filter(|n| n.text == "a heron").count()
    };
    let put_before = herons(&mut vault);
    assert_eq!(put_before, 1, "the trapped run's put landed, as its own nested act");

    vault.reopen();
    vault.ticks(1);
    script.stopping.store(false, Ordering::SeqCst);
    let resumed = answer_of(vault.owner_answer(verbs::RESUME, &run_named(stopped.run), home()));
    assert_eq!((resumed.state.clone(), resumed.calls), (RunState::Finished, 4));
    let lines: Vec<String> = text(&resumed).lines().map(str::to_owned).collect();
    let withheld = runner::ANSWER_WITHHELD;
    assert_eq!(&lines[..3], [format!("list done, not at hand: {withheld}"), format!("find done, not at hand: {withheld}"), format!("put done, not at hand: {withheld}")], "{lines:?}");
    assert!(lines[3].starts_with("list "), "the call past the journal is live: {lines:?}");
    assert_eq!(herons(&mut vault), put_before, "the resume made no journalled call again");
    let after = rows_of_run(&mut vault, stopped.run);
    assert_eq!(&after[..3], &before[..], "the three journalled calls' rows are as they were");
    assert_eq!(after.len(), 4, "one new entry: the call past the journal");
    assert_eq!(word(vault.owner_answer(verbs::RESUME, &run_named(stopped.run), home())), words::RUN_ENDED, "a finished run has no next try");

    script.stopping.store(true, Ordering::SeqCst);
    let second = answer_of(vault.owner_answer(verbs::EXECUTE, &program(code, &imports), home()));
    script.stopping.store(false, Ordering::SeqCst);
    script.changed.store(true, Ordering::SeqCst);
    let journalled = rows_of_run(&mut vault, second.run);
    assert_eq!(word(vault.owner_answer(verbs::RESUME, &run_named(second.run), home())), words::DIVERGED);
    assert_eq!(rows_of_run(&mut vault, second.run), journalled, "a diverged resume writes nothing");
}

/// Sentence 5: a reader who may not see a run (one who holds the powers at another place; one in the same place
/// with no Grant) gets `codemode.unknown_run` from `codemode.status` and nothing from `codemode.result.read`.
#[test]
fn sentence_5_a_reader_who_may_not_see_a_run_gets_codemode_unknown_run_and_nothing_from_result_read() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let answer = answer_of(vault.owner_answer(verbs::EXECUTE, &program("list", &[notes::LIST]), home()));
    let read = ResultRead { run: answer.run, from: 0, len: 1 << 20 };
    let slice: ResultSlice = vault.owner(verbs::RESULT_READ, &read, home());
    assert_eq!((slice.total, slice.bytes.clone()), (answer.output.len() as u64, answer.output.clone()), "the Owner reads the output");

    let away = vault.let_in("member-away-0001", Some(elsewhere()));
    assert_eq!(word(vault.call_as(&away.key, verbs::STATUS, &run_named(answer.run), elsewhere())), words::UNKNOWN_RUN);
    assert_eq!(word(vault.call_as(&away.key, verbs::RESULT_READ, &read, elsewhere())), words::UNKNOWN_RUN);
    let none = vault.let_in("member-none-0001", None);
    assert_eq!(word(vault.call_as(&none.key, verbs::STATUS, &run_named(answer.run), home())), Name::new("grant.missing_power"));
    assert_eq!(word(vault.call_as(&none.key, verbs::RESULT_READ, &read, home())), Name::new("grant.missing_power"));
    let unknown = Id::of(TEST, &[b"no such run"]);
    assert_eq!(word(vault.owner_answer(verbs::STATUS, &run_named(unknown), home())), words::UNKNOWN_RUN, "the same word as a run that is not there");
}

/// Sentence 7, the half the core carries: while `codemode.outside_code.review` is on (its default), a program from
/// outside the vault is kept and NOT run (no guest is started), its status says it waits on a review, and a resume
/// is refused naming the key; the Owner's key turned off releases no parked run (no reviewer's yes can be stored on
/// it today: G171) and bears on runs opened after it. The key is declared RISKY.
#[test]
fn sentence_7_outside_code_does_not_run_while_the_review_key_is_on_and_the_key_turned_off_releases_no_parked_run() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    review_on(&mut vault);
    let mut outside = program("list", &[notes::LIST]);
    outside.source = CodeSource::Outside { origin: "https://pages.example.org/script".into() };
    let answer = answer_of(vault.owner_answer(verbs::EXECUTE, &outside, home()));
    assert_eq!((answer.state.clone(), answer.calls), (RunState::AwaitingReview, 0));
    assert_eq!(script.loaded.load(Ordering::SeqCst), 0, "no guest was started");
    let seen = status(&mut vault, answer.run);
    assert_eq!((seen.state, seen.outside), (RunState::AwaitingReview, true));
    assert_eq!(word(vault.owner_answer(verbs::RESUME, &run_named(answer.run), home())), words::REVIEW_NEEDED);
    assert_eq!(script.loaded.load(Ordering::SeqCst), 0);

    proofs_host::done(vault.set(None, keys::OUTSIDE_CODE_REVIEW, Value::Bool(false)), &Name::new("setting.set"));
    assert_eq!(word(vault.owner_answer(verbs::RESUME, &run_named(answer.run), home())), words::REVIEW_NEEDED, "the key turned off releases no parked run");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 0);
    let opened_after = answer_of(vault.owner_answer(verbs::EXECUTE, &outside, home()));
    assert_eq!(opened_after.state, RunState::Finished, "a run opened after the key went off runs");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 1);
}

/// Close, reopen and tick: the run's status is the same, once. (`stored_rows` closes the vault.)
#[test]
fn close_reopen_and_tick_give_the_same_status_once() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let answer = answer_of(vault.owner_answer(verbs::EXECUTE, &program("list\nfind heron", &[notes::LIST, notes::FIND]), home()));
    let before = status(&mut vault, answer.run);
    let rows = vault.stored_rows().len();
    vault.reopen();
    vault.ticks(1);
    assert_eq!(status(&mut vault, answer.run), before);
    assert_eq!(script.loaded.load(Ordering::SeqCst), 1, "nothing ran again");
    assert_eq!(journal(&mut vault).len(), 2);
    assert!(vault.stored_rows().len() >= rows);
}

/// An erase of the run's record, with this pack's body switched off, takes every row the pack wrote for it: the
/// record (the program's words and its input), its calls and its end (the output). Where the bytes sit is
/// asserted first.
#[test]
fn an_erase_with_the_body_switched_off_takes_the_run_its_calls_and_its_end() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let answer = answer_of(vault.owner_answer(verbs::EXECUTE, &program("find marker-word-osprey\nlist", &[notes::LIST, notes::FIND]), home()));
    let input_hex: String = b"marker-input-kestrel".iter().map(|b| format!("{b:02x}")).collect();
    assert!(vault.tables_holding(b"marker-word-osprey").iter().any(|t| t.starts_with("memory.record")), "{:?}", vault.tables_holding(b"marker-word-osprey"));
    assert!(vault.tables_holding(input_hex.as_bytes()).iter().any(|t| t.starts_with("memory.record")));
    assert!(vault.tables_holding(b"marker-input-kestrel").iter().any(|t| t.starts_with("codemode.result")), "{:?}", vault.tables_holding(b"marker-input-kestrel"));
    assert_eq!(journal(&mut vault).len(), 2);

    vault.reopen();
    let off = core_pack::verbs::SWITCH_OFF;
    proofs_host::done(vault.owner_answer(off.clone(), &pack_code_mode::PACK, core_vault::log::log_place()), &off);
    vault.erase(&record_key(RecordId(answer.run)), home());
    assert!(vault.tables_holding(b"marker-word-osprey").is_empty(), "{:?}", vault.tables_holding(b"marker-word-osprey"));
    assert!(vault.tables_holding(input_hex.as_bytes()).is_empty());
    assert!(vault.tables_holding(b"marker-input-kestrel").is_empty(), "{:?}", vault.tables_holding(b"marker-input-kestrel"));
    let left: Vec<String> = vault.stored_rows().into_iter().filter(|(k, _)| k.table == kinds::CALL || k.table == kinds::RESULT).map(|(k, _)| k.table.as_str().to_owned()).collect();
    assert!(left.is_empty(), "no call or end row stays: {left:?}");
    assert!(vault.large_bytes_holding(b"marker-word-osprey").is_empty(), "the staged program is kept as no large bytes");
}

/// A cancelled run has no next try: cancel by its starter ends a stopped run, a resume and a second cancel are
/// refused `codemode.run_ended`; another person's cancel of a run they are not shown is `codemode.unknown_run`.
#[test]
fn a_cancelled_run_has_no_next_try() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    script.stopping.store(true, Ordering::SeqCst);
    let stopped = answer_of(vault.owner_answer(verbs::EXECUTE, &program("list\nstop\nlist", &[notes::LIST]), home()));
    script.stopping.store(false, Ordering::SeqCst);
    let away = vault.let_in("member-away-0002", Some(elsewhere()));
    assert_eq!(word(vault.call_as(&away.key, verbs::CANCEL, &run_named(stopped.run), elsewhere())), words::UNKNOWN_RUN);
    let cancelled: RunStatus = vault.owner(verbs::CANCEL, &run_named(stopped.run), home());
    assert_eq!((cancelled.state, cancelled.calls), (RunState::Cancelled, 1));
    assert_eq!(word(vault.owner_answer(verbs::RESUME, &run_named(stopped.run), home())), words::RUN_ENDED);
    assert_eq!(word(vault.owner_answer(verbs::CANCEL, &run_named(stopped.run), home())), words::RUN_ENDED);
    assert_eq!(script.loaded.load(Ordering::SeqCst), 1, "nothing ran after the cancel");
}
