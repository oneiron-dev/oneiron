//! Recovery and the live import list at the Gate, using this suite's Script fence.

use super::*;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use pack_code_mode::call_journal::CallAnswer as Journalled;
use pack_code_mode::forms::{Block, RunState, SourceState, ViewArgs, ViewSource, Viewed};
use pack_code_mode::words;

#[test]
fn cm6_codemode_resume_replays_read_live_and_never_reexecutes_write() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    script.stopping.store(true, Ordering::SeqCst);
    let args = program("list\nput heron\nfuel", &[]);
    let stopped: RunAnswer = vault.owner(verbs::EXECUTE, &args, home());
    assert_eq!(
        stopped.state,
        RunState::Failed {
            word: Name::new("proofs.runner_step_budget")
        }
    );
    assert_eq!(stopped.calls, 2);
    let before = gate::journal(&mut vault);
    assert_eq!(before[0].answer, Journalled::AnswerWithheld);
    let original: PutOutput = proofs_host::decode(&script.handed.lock().unwrap()[1]);

    script.stopping.store(false, Ordering::SeqCst);
    let resumed: RunAnswer = vault.owner(verbs::RESUME, &run_named(stopped.run), home());
    assert_eq!(resumed.state, RunState::Finished);
    assert_eq!(resumed.calls, 2);
    assert_eq!(gate::journal(&mut vault), before);
    let handed = script.handed.lock().unwrap();
    assert_eq!(handed.len(), 4);
    assert!(proofs_host::decode::<Vec<NoteSeen>>(&handed[0]).is_empty());
    let live: Vec<NoteSeen> = proofs_host::decode(&handed[2]);
    let rows: Vec<NoteSeen> = vault.owner(notes::LIST, &ListArgs { count: None }, home());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].note, original.note);
    assert_eq!(live, rows);
    assert_eq!(proofs_host::decode::<PutOutput>(&handed[3]), original);
}

#[test]
fn cm6_codemode_empty_imports_binds_all_granted_and_nonempty_still_narrows() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    vault.never_ask_for_reversible_work();
    let member = vault.let_in("named-imports-0001", None);
    let powers = [
        verbs::EXECUTE,
        verbs::VIEW,
        powers::READ,
        notes::LIST,
        notes::FIND,
    ];
    vault.give(
        Holder::person(member.person),
        None,
        &powers,
        Reach::At(home()),
    );
    give_the_pack(&mut vault, &[notes::PUT]);
    let who = Some(member.key);
    let allowed = program("list\nfind heron", &[]);
    let run: RunAnswer = vault.done_by(who, verbs::EXECUTE, &allowed, home());
    assert_eq!(run.state, RunState::Finished);
    assert!(text(&run).starts_with("list \nfind 0\n"));
    let block = Block {
        handle: "granted".into(),
        code: allowed.code,
        input: allowed.input,
        imports: vec![],
        source: allowed.source,
        language: allowed.language,
        model_ids: false,
    };
    let args = ViewArgs {
        sources: vec![ViewSource::Code(block)],
    };
    let view: Viewed = vault.done_by(who, verbs::VIEW, &args, home());
    assert_eq!(
        view.sources[0].state,
        SourceState::Ran {
            state: RunState::Finished,
            output: run.output
        }
    );

    for args in [
        program("put forbidden", &[]),
        program("find heron", &[notes::LIST]),
    ] {
        let denied: RunAnswer = vault.done_by(who, verbs::EXECUTE, &args, home());
        assert_eq!(
            denied.state,
            RunState::Failed {
                word: runner::IMPORT_NOT_NAMED
            }
        );
        assert_eq!(denied.calls, 0);
    }
    // Even naming it explicitly cannot lend the guest the pack's power.
    let named = program("put forbidden", &[notes::PUT]);
    let refused: RunAnswer = vault.done_by(who, verbs::EXECUTE, &named, home());
    assert!(text(&refused).starts_with("put refused grant.missing_power\n"));
    let rows: Vec<NoteSeen> = vault.owner(notes::LIST, &ListArgs { count: None }, home());
    assert!(rows.is_empty());
}

#[test]
fn cm6_codemode_rechecks_a_read_after_its_grant_is_taken_back() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    vault.never_ask_for_reversible_work();
    let member = vault.let_in("resume-reader-0001", None);
    let holder = Holder::person(member.person);
    let at = Reach::At(home());
    vault.give(
        holder,
        None,
        &[verbs::EXECUTE, verbs::RESUME, powers::READ],
        at,
    );
    let grant = vault.grant(holder, None, &[notes::LIST], at);
    script.stopping.store(true, Ordering::SeqCst);
    let args = program("list\nstop", &[notes::LIST]);
    let who = Some(member.key);
    let run: RunAnswer = vault.done_by(who, verbs::EXECUTE, &args, home());
    assert_eq!(script.handed.lock().unwrap().len(), 1);
    vault.take_back(grant);
    script.stopping.store(false, Ordering::SeqCst);
    let resumed: RunAnswer = vault.done_by(who, verbs::RESUME, &run_named(run.run), home());
    assert!(text(&resumed).starts_with("list refused grant.missing_power\n"));
    assert_eq!(script.handed.lock().unwrap().len(), 1);
    assert_eq!(
        gate::journal(&mut vault)[0].answer,
        Journalled::AnswerWithheld
    );
}

#[test]
fn cm6_codemode_divergence_stops_before_a_new_write() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    script.stopping.store(true, Ordering::SeqCst);
    let args = program("list\nput first\nstop\nput later", &reads_and_write());
    let run: RunAnswer = vault.owner(verbs::EXECUTE, &args, home());
    let before = gate::journal(&mut vault);
    script.stopping.store(false, Ordering::SeqCst);
    script.changed.store(true, Ordering::SeqCst);
    let refused = vault.owner_answer(verbs::RESUME, &run_named(run.run), home());
    assert_eq!(word(refused), words::DIVERGED);
    assert_eq!(gate::journal(&mut vault), before);
    let rows: Vec<NoteSeen> = vault.owner(notes::LIST, &ListArgs { count: None }, home());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].text, "first");
}
