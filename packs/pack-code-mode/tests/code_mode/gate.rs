//! The sentences of the gate (brief code-mode, section 6) that the core carries today, each a test named for the
//! clause it proves; and the four every pack owes. PASSED WITH THE TEST'S IN-PROGRAM INTERPRETER (`Script`).

use super::*;
use core_pack_api::decls::grant::{Holder, Reach};
use pack_code_mode::call_journal::{CallAnswer as Journalled, JournalEntry};
use pack_code_mode::forms::{ResultRead, ResultSlice, RunAnswer, RunState, RunStatus};
use pack_code_mode::{kinds, words};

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

/// Piece 5b-2: the same four-call program is judged as the caller's own.
/// `pack.switch_off` is direct-only, so every caller is refused `gate.direct_only`
/// before an inner act. The journal marks that refusal `GateRefused` (no act of its own).
/// An ungranted caller is refused `grant.missing_power` on the notes calls.
/// The pack's own Grant of those verbs widens nothing.
#[test]
fn a_callers_own_grant_judges_the_four_calls_and_the_packs_grant_widens_nothing() {
    let imports = [notes::LIST, notes::FIND, notes::PUT, core_pack::verbs::SWITCH_OFF];
    let missing = "grant.missing_power";
    let direct_only = "gate.direct_only";
    let member_lines = [
        format!("list refused {missing}"),
        format!("find refused {missing}"),
        format!("put refused {missing}"),
        format!("call refused {direct_only}"),
        "input marker-input-kestrel".to_owned(),
    ];
    let run_member = |vault: &mut Vault| {
        vault.never_ask_for_reversible_work();
        let member = vault.let_in("caller-no-notes-0001", None);
        vault.give(
            Holder::person(member.person),
            None,
            &[verbs::EXECUTE],
            Reach::At(home()),
        );
        let args = program(FOUR_CALLS, &imports);
        answer_of(vault.call_as(&member.key, verbs::EXECUTE, &args, home()))
    };
    let journal_verbs = |vault: &mut Vault| {
        journal(vault)
            .into_iter()
            .map(|e| (e.number, e.verb, e.answer))
            .collect::<Vec<_>>()
    };
    let expect_member = |vault: &mut Vault, answer: RunAnswer| {
        let lines: Vec<String> = text(&answer).lines().map(str::to_owned).collect();
        assert_eq!(
            lines, member_lines,
            "the program was handed each refusal and ran on"
        );
        assert_eq!((answer.state, answer.calls), (RunState::Finished, 4));
        let got = journal_verbs(vault);
        assert_eq!(got.len(), 4);
        for (n, verb) in imports.iter().enumerate() {
            assert_eq!((got[n].0, got[n].1.as_str()), (n as u64, verb.as_str()));
        }
        let refused = Journalled::GateRefused {
            word: missing.into(),
        };
        assert!(got[..3].iter().all(|e| e.2 == refused), "{got:?}");
        assert_eq!(
            got[3].2,
            Journalled::GateRefused {
                word: direct_only.into()
            }
        );
        let notes: Vec<NoteSeen> = vault.owner(notes::LIST, &ListArgs { count: None }, home());
        assert!(
            notes.is_empty(),
            "the program's put wrote no note: {notes:?}"
        );
    };

    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let member_answer = run_member(&mut vault);
    expect_member(&mut vault, member_answer);

    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let answer =
        answer_of(vault.owner_answer(verbs::EXECUTE, &program(FOUR_CALLS, &imports), home()));
    let lines: Vec<String> = text(&answer).lines().map(str::to_owned).collect();
    assert_eq!(lines[0], "list ", "list is answered: {lines:?}");
    assert_eq!(lines[1], "find 0", "find is answered: {lines:?}");
    assert!(lines[2].starts_with("put "), "put is answered: {lines:?}");
    assert_eq!(lines[3], format!("call refused {direct_only}"));
    assert_eq!(lines[4], "input marker-input-kestrel");
    assert_eq!(
        (answer.state.clone(), answer.calls),
        (RunState::Finished, 4)
    );
    let got = journal_verbs(&mut vault);
    let order: Vec<_> = imports
        .iter()
        .enumerate()
        .map(|(n, v)| (n as u64, v.as_str().to_owned()))
        .collect();
    let seen: Vec<_> = got.iter().map(|e| (e.0, e.1.as_str().to_owned())).collect();
    assert_eq!(seen, order);
    assert!(
        got[..3].iter().all(|e| e.2 == Journalled::AnswerWithheld),
        "{got:?}"
    );
    assert_eq!(
        got[3].2,
        Journalled::GateRefused {
            word: direct_only.into()
        }
    );
    let written: Vec<NoteSeen> = vault.owner(notes::LIST, &ListArgs { count: None }, home());
    assert_eq!(
        written.iter().map(|n| n.text.as_str()).collect::<Vec<_>>(),
        ["a second heron"]
    );

    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    give_the_pack(&mut vault, &imports[..3]);
    let member_answer = run_member(&mut vault);
    expect_member(&mut vault, member_answer);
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

/// A Python program declaring `"help"` in `imports` has no built-in JS `help(...)` function:
/// `"help"` must go through `live_import` (recorded in the journal as a Gate refusal for unknown
/// verb `"help"`) instead of hijacking into an un-journalled `pack.list_verbs` / `HelpFacts` reply.
#[test]
fn a_python_help_import_goes_through_live_import_and_does_not_call_list_verbs() {
    let list_verbs = Name::new("pack.list_verbs");

    // With `"help"` framed so `stage_guest` does not call `pack.list_verbs` for `placed_by_input`,
    // zero `pack.list_verbs` calls occur during the entire run.
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let args = Execute {
        framed: vec![runner::HELP],
        ..program("call help", &[runner::HELP])
    };
    let answer = answer_of(vault.owner_answer(verbs::EXECUTE, &args, home()));
    assert_eq!((answer.state.clone(), answer.calls), (RunState::Finished, 1));
    let lines: Vec<String> = text(&answer).lines().map(str::to_owned).collect();
    assert_eq!(
        lines,
        ["call refused gate.no_such_verb", "input marker-input-kestrel"]
    );
    assert!(
        script.handed.lock().expect("handed answers").is_empty(),
        "Python help import must not receive HelpFacts bytes"
    );
    let entries = journal(&mut vault);
    assert_eq!(entries.len(), 1);
    assert_eq!(
        (
            entries[0].number,
            entries[0].verb.as_str(),
            &entries[0].answer
        ),
        (
            0,
            "help",
            &Journalled::GateRefused {
                word: "gate.no_such_verb".into(),
            },
        )
    );
    let all_receipts = receipts(&mut vault);
    assert!(
        all_receipts.iter().any(|receipt| receipt.verb == verbs::EXECUTE),
        "expected stored receipt for codemode.execute"
    );
    let list_verbs_receipts = all_receipts
        .into_iter()
        .filter(|receipt| receipt.verb == list_verbs)
        .count();
    assert_eq!(
        list_verbs_receipts, 0,
        "Python help import must not call pack.list_verbs"
    );

    // With ordinary unframed `"help"`, `stage_guest` reads `pack.list_verbs` once for
    // `placed_by_input`, while `run_guest` still routes `"help"` through `live_import`/journal.
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    let answer = answer_of(vault.owner_answer(
        verbs::EXECUTE,
        &program("call help", &[runner::HELP]),
        home(),
    ));
    assert_eq!((answer.state.clone(), answer.calls), (RunState::Finished, 1));
    assert!(
        script.handed.lock().expect("handed answers").is_empty(),
        "unframed Python help import must not receive HelpFacts bytes"
    );
    let entries = journal(&mut vault);
    assert_eq!(entries.len(), 1);
    assert_eq!(
        (
            entries[0].number,
            entries[0].verb.as_str(),
            &entries[0].answer
        ),
        (
            0,
            "help",
            &Journalled::GateRefused {
                word: "gate.no_such_verb".into(),
            },
        )
    );
    let list_verbs_receipts = receipts(&mut vault)
        .into_iter()
        .filter(|receipt| receipt.verb == list_verbs)
        .count();
    assert_eq!(
        list_verbs_receipts, 1,
        "run_guest must not make an extra pack.list_verbs call for Python help"
    );
}

/// Resuming a Python run whose journal recorded a `"help"` import call must replay `"help"` via
/// `cursor.replay_next` (stopping on the journalled `GateRefused` entry) instead of hijacking
/// `"help"` and failing on the following import with `ReplayStop::Diverged`.
#[test]
fn resuming_a_python_run_with_help_in_its_journal_replays_without_diverging() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    script.stopping.store(true, Ordering::SeqCst);
    let stopped = answer_of(vault.owner_answer(
        verbs::EXECUTE,
        &program("call help\nstop\nlist", &[runner::HELP, notes::LIST]),
        home(),
    ));
    assert_eq!(
        (stopped.state, stopped.calls),
        (
            RunState::Failed {
                word: Name::new("test.stopped"),
            },
            1,
        )
    );
    let before = journal(&mut vault);
    assert_eq!(before.len(), 1);
    assert_eq!(
        (before[0].number, before[0].verb.as_str(), &before[0].answer),
        (
            0,
            "help",
            &Journalled::GateRefused {
                word: "gate.no_such_verb".into(),
            },
        )
    );

    script.stopping.store(false, Ordering::SeqCst);
    let replay = vault.owner_answer(verbs::RESUME, &run_named(stopped.run), home());
    let refusal = proofs_host::refused(replay);
    assert_ne!(
        refusal.word,
        words::DIVERGED,
        "resuming must replay help via cursor.replay_next instead of diverging: {refusal:?}"
    );
    assert_eq!(
        refusal.word,
        words::PROGRAM_FAILED,
        "replay stops at the journalled Gate refusal for help: {refusal:?}"
    );
    assert!(
        refusal.why.contains("GateRefused"),
        "expected ReplayStop::GateRefused at entry 0, got: {refusal:?}"
    );
    assert_eq!(journal(&mut vault), before, "stopped replay writes nothing");
    assert!(
        script.handed.lock().expect("handed answers").is_empty(),
        "Python help import must never receive HelpFacts on execute or resume"
    );
}
