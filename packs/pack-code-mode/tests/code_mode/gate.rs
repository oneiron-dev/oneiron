use super::*;
use pack_code_mode::call_journal::{CallAnswer as Journalled, JournalEntry};
use pack_code_mode::forms::{ResultRead, ResultSlice, RunAnswer, RunState, RunStatus};
use pack_code_mode::{kinds, words};

const FOUR_CALLS: &str = "list\nfind heron\nput a second heron\ncall pack.switch_off";

pub(super) fn journal(vault: &mut Vault) -> Vec<JournalEntry> {
    let mut entries: Vec<JournalEntry> =
        vault.rows_and_reopen().into_iter()
            .filter(|(k, _)| k.table == kinds::CALL)
            .map(|(_, row)| row.read_in_form::<JournalEntry>().unwrap()).collect();
    entries.sort_by_key(|entry| entry.number);
    entries
}

fn status(vault: &mut Vault, run: Id) -> RunStatus {
    vault.owner(verbs::STATUS, &run_named(run), home())
}

fn gate_refusal(word: &str) -> Journalled {
    Journalled::GateRefused { word: word.into() }
}

#[test]
fn a_callers_own_grant_judges_the_four_calls_and_the_packs_grant_widens_nothing() {
    let imports = [notes::LIST, notes::FIND, notes::PUT, core_pack::verbs::SWITCH_OFF];
    let args = program(FOUR_CALLS, &imports);
    for (owner, granted_to_pack) in [(false, false), (true, false), (false, true)] {
        let (mut vault, _) = scripted();
        if granted_to_pack {
            give_the_pack(&mut vault, &imports[..3]);
        }
        let run: RunAnswer = if owner {
            vault.owner(verbs::EXECUTE, &args, home())
        } else {
            vault.never_ask_for_reversible_work();
            let member = runner_with(&mut vault, &[verbs::EXECUTE]);
            vault.done_by(Some(member.key), verbs::EXECUTE, &args, home())
        };
        let notes: Vec<NoteSeen> = vault.owner(notes::LIST, &ListArgs { count: None }, home());
        let prefix = if owner {
            assert_eq!(notes.len(), 1);
            assert_eq!(notes[0].text, "a second heron");
            "list \nfind 0\nput 14"
        } else {
            assert!(notes.is_empty());
            "list refused grant.missing_power\nfind refused grant.missing_power\nput refused grant.missing_power"
        };
        assert_eq!(text(&run), format!("{prefix}\ncall refused gate.direct_only\ninput marker-input-kestrel"));
        assert_eq!((run.state, run.calls), (RunState::Finished, 4));
        let entries = journal(&mut vault);
        assert_eq!(entries.len(), imports.len());
        for (i, entry) in entries.into_iter().enumerate() {
            assert_eq!(entry.number, i as u64);
            assert_eq!(entry.verb, imports[i].as_str());
            let expected = match i {
                3 => gate_refusal("gate.direct_only"),
                _ if owner => Journalled::AnswerWithheld,
                _ => gate_refusal("grant.missing_power"),
            };
            assert_eq!(entry.answer, expected, "call {i}, pack grant {granted_to_pack}");
        }
    }
}

#[test]
fn sentence_5_a_reader_who_may_not_see_a_run_gets_codemode_unknown_run_and_nothing_from_result_read() {
    let (mut vault, _) = scripted();
    let answer: RunAnswer = vault.owner(verbs::EXECUTE, &program("list", &[notes::LIST]), home());
    let read = ResultRead { run: answer.run, from: 0, len: 1 << 20 };
    let slice: ResultSlice = vault.owner(verbs::RESULT_READ, &read, home());
    assert_eq!((slice.total, slice.bytes), (answer.output.len() as u64, answer.output), "the Owner reads the output");

    let away = vault.let_in("member-away-0001", Some(elsewhere()));
    let none = vault.let_in("member-none-0001", None);
    for (reader, place, expected) in [
        (away, elsewhere(), words::UNKNOWN_RUN),
        (none, home(), Name::new("grant.missing_power")),
    ] {
        let status = vault.call_as(&reader.key, verbs::STATUS, &run_named(answer.run), place);
        assert_eq!(word(status), expected);
        assert_eq!(word(vault.call_as(&reader.key, verbs::RESULT_READ, &read, place)), expected);
    }
    let unknown = Id::of(TEST, &[b"no such run"]);
    assert_eq!(word(vault.owner_answer(verbs::STATUS, &run_named(unknown), home())), words::UNKNOWN_RUN, "the same word as a run that is not there");
}

#[test]
fn close_reopen_and_tick_give_the_same_status_once() {
    let (mut vault, script) = scripted();
    let calls = program("list\nfind heron", &[notes::LIST, notes::FIND]);
    let answer: RunAnswer = vault.owner(verbs::EXECUTE, &calls, home());
    let before = status(&mut vault, answer.run);
    let rows = vault.stored_rows().len();
    vault.reopen();
    vault.ticks(1);
    assert_eq!(status(&mut vault, answer.run), before);
    assert_eq!(script.loaded.load(Ordering::SeqCst), 1, "nothing ran again");
    assert_eq!(journal(&mut vault).len(), 2);
    assert!(vault.stored_rows().len() >= rows);
}

#[test]
fn python_help_is_an_ordinary_journalled_import_even_on_replay() {
    // Only an unframed import needs the placement metadata of pack.list_verbs.
    for (framed, stop, listings) in [(true, false, 0), (false, false, 1), (false, true, 1)] {
        let (mut vault, script) = scripted();
        script.stopping.store(stop, Ordering::SeqCst);
        let mut args = if stop {
            program("call help\nstop\nlist", &[runner::HELP, notes::LIST])
        } else {
            program("call help", &[runner::HELP])
        };
        if framed {
            args.framed.push(runner::HELP);
        }
        let ran: RunAnswer = vault.owner(verbs::EXECUTE, &args, home());
        assert_eq!(ran.calls, 1);
        let before = journal(&mut vault);
        assert_eq!(before.len(), 1);
        let entry = &before[0];
        assert_eq!((entry.number, entry.verb.as_str()), (0, "help"));
        assert_eq!(entry.answer, gate_refusal("gate.no_such_verb"));
        let all = receipts(&mut vault);
        assert!(all.iter().any(|r| r.verb == verbs::EXECUTE));
        let listed = all.iter().filter(|r| r.verb.as_str() == "pack.list_verbs").count();
        assert_eq!(listed, listings, "framed={framed}, stopped={stop}");
        if stop {
            assert_eq!(ran.state, RunState::Failed { word: Name::new("test.stopped") });
            script.stopping.store(false, Ordering::SeqCst);
            let replay = vault.owner_answer(verbs::RESUME, &run_named(ran.run), home());
            let refusal = proofs_host::refused(replay);
            assert_eq!(refusal.word, words::PROGRAM_FAILED);
            assert!(refusal.why.contains("GateRefused"), "{refusal:?}");
            assert_eq!(journal(&mut vault), before);
        } else {
            assert_eq!(ran.state, RunState::Finished);
            assert_eq!(text(&ran), "call refused gate.no_such_verb\ninput marker-input-kestrel");
        }
        assert!(script.handed.lock().unwrap().is_empty());
    }
}
