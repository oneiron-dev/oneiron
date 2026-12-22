//! The doors of the mend run (reading of code-mode-1): who may start a run, which code runs with no review, what a
//! call row keeps. Each test was seen to fail on the tree before its mend.

use super::*;
use core_gate::core_body::part_a::setting as setting_verbs;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::setting::Value;
use pack_code_mode::call_journal::{CallAnswer as Journalled, JournalEntry};
use pack_code_mode::{keys, kinds, words};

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
