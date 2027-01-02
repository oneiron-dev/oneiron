use super::*;
use super::gate::journal;
use core_gate::core_body::part_a::setting as setting_verbs;
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::setting::Value;
use pack_code_mode::call_journal::CallAnswer as Journalled;
use pack_code_mode::{keys, words};

#[test]
fn a_members_change_of_the_risky_review_key_is_refused() {
    let (mut vault, _) = scripted();
    let member = vault.let_in("member-setter-0001", Some(home()));
    vault.give(Holder::person(member.person), None, &[setting_verbs::SET], Reach::Vault);
    let refused = word(vault.set_signed(Some(member.key), keys::OUTSIDE_CODE_REVIEW, Value::Bool(false)));
    assert_eq!(refused, Name::new("setting.risky_needs_owner"));
}

#[test]
fn a_gate_refusal_is_journalled_as_the_gates_and_a_resume_stops_there() {
    let (mut vault, script) = scripted();
    vault.never_ask_for_reversible_work();
    let member = runner_with(&mut vault, &[verbs::EXECUTE, verbs::RESUME, powers::READ]);
    script.stopping.store(true, Ordering::SeqCst);
    let args = program("list\nstop\nlist", &[notes::LIST]);
    let stopped: RunAnswer = vault.done_by(Some(member.key), verbs::EXECUTE, &args, home());
    script.stopping.store(false, Ordering::SeqCst);
    let before = journal(&mut vault);
    assert_eq!(before.iter().map(|e| e.answer.clone()).collect::<Vec<_>>(), [Journalled::GateRefused { word: "grant.missing_power".into() }]);
    let replay = vault.call_as(&member.key, verbs::RESUME, &run_named(stopped.run), home());
    assert_eq!(
        word(replay),
        words::PROGRAM_FAILED,
        "the replay stops at the Gate's word"
    );
    assert_eq!(journal(&mut vault), before, "a stopped replay writes nothing");
}
