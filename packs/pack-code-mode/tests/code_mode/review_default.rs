//! The review of outside code is off until the Owner turns it on (row codemode-runs-handed-programs-by-default). Each
//! vault here starts with `codemode.outside_code.review` never set: a handed program runs, and the key turned on, at
//! the vault or at one project, parks it.

use super::*;
use core_gate::core_body::part_a::setting::{self as setting_verbs, SlotValue, ValueInForce};
use core_pack_api::decls::grant::{Holder, Reach, powers};
use core_pack_api::decls::setting::{CompareRule, KeyDecl, PlaceKind, SettingPlace, Source, Value};
use core_pack_api::rows::scope::Axis;
use pack_code_mode::forms::RunState::{AwaitingReview, Failed, Finished};
use pack_code_mode::{keys, words};

/// The vault [`vault_with`] makes, but for the review key: here nobody ever set it.
fn vault_with_the_key_never_set(script: &Arc<Script>) -> Vault {
    let build = Build::default()
        .with_pack(
            proofs_test_client::declaration(),
            proofs_test_client::body(),
        )
        .with_pack(pack_code_mode::declaration(), pack_code_mode::body())
        .with_in_program_runner(runner::FENCE_IN_PROGRAM, script.clone());
    let mut vault = Vault::open(build);
    vault.install(&proofs_test_client::declaration());
    vault.install(&pack_code_mode::declaration());
    vault
}

/// The Owner sets the review key at the project `at` names.
fn review_at(vault: &mut Vault, at: Place, on: bool) {
    let Axis::One(project) = at.project else {
        panic!("a project's place names it")
    };
    let slot = SlotValue {
        key: keys::OUTSIDE_CODE_REVIEW,
        place: SettingPlace::Project(project),
        value: Value::Bool(on),
    };
    let set = vault.owner_answer(setting_verbs::SET, &slot, at);
    proofs_host::done(set, &setting_verbs::SET);
}

/// The key keeps its mark, its places, its strictest value and its order; off is its default, and `setting.list` of a
/// vault that never set it shows that default in force.
#[test]
fn the_review_key_is_off_by_default_and_on_is_still_its_strictest() {
    let expected = KeyDecl::new(
        keys::OUTSIDE_CODE_REVIEW,
        Value::Bool(false),
        Value::Bool(true),
        CompareRule::TrueIsStricter,
    )
    .at(&[PlaceKind::Vault, PlaceKind::Project])
    .risky();
    let mut declared = pack_code_mode::declaration().keys;
    declared.retain(|key| key.name == keys::OUTSIDE_CODE_REVIEW);
    assert_eq!(declared, [expected]);

    let mut vault = vault_with_the_key_never_set(&Arc::new(Script::default()));
    let mut listed: Vec<ValueInForce> =
        vault.owner(setting_verbs::LIST, &setting_verbs::Nothing, home());
    listed.retain(|seen| seen.key == keys::OUTSIDE_CODE_REVIEW);
    let [seen] = listed.as_slice() else {
        panic!("the key is listed once: {listed:?}")
    };
    assert_eq!(
        (&seen.value, &seen.source),
        (&Value::Bool(false), &Source::Default)
    );
}

/// The call that ran while the key was never set is parked once the Owner turned the key on at the vault, and so is the
/// resume of a run opened before: no guest is started, and a parked run waits on a reviewer.
#[test]
fn the_key_turned_on_at_the_vault_parks_the_same_execute_and_a_resume() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with_the_key_never_set(&script);
    vault.never_ask_for_reversible_work();
    let member = vault.let_in("member-review-default-0001", None);
    let run_verbs = [verbs::EXECUTE, verbs::RESUME, powers::READ];
    let granted = [&run_verbs[..], &[notes::LIST, notes::PUT]].concat();
    let holder = Holder::person(member.person);
    vault.give(holder, None, &granted, Reach::At(home()));
    let execute = |vault: &mut Vault, code: &str| {
        let handed = program(code, &[notes::LIST, notes::PUT]);
        answer_of(vault.call_as(&member.key, verbs::EXECUTE, &handed, home()))
    };
    let reads_and_writes = "list\nput a heron";
    let ran = execute(&mut vault, reads_and_writes);
    assert_eq!((ran.state, ran.calls), (Finished, 2), "the key never set");
    script.stopping.store(true, Ordering::SeqCst);
    let stopped = execute(&mut vault, "list\nstop\nlist");
    script.stopping.store(false, Ordering::SeqCst);
    assert!(matches!(stopped.state, Failed { .. }), "{stopped:?}");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 2);

    review_on(&mut vault);
    let parked = execute(&mut vault, reads_and_writes);
    assert_eq!((parked.state, parked.calls), (AwaitingReview, 0));
    let resume = |vault: &mut Vault, run: Id| {
        vault.call_as(&member.key, verbs::RESUME, &run_named(run), home())
    };
    let resumed = answer_of(resume(&mut vault, stopped.run));
    assert_eq!(resumed.state, AwaitingReview, "a resume is parked too");
    for run in [parked.run, stopped.run] {
        assert_eq!(word(resume(&mut vault, run)), words::REVIEW_NEEDED);
    }
    let started = script.loaded.load(Ordering::SeqCst);
    assert_eq!(started, 2, "no guest was started with the key on");
    let kept: Vec<NoteSeen> = vault.owner(notes::LIST, &ListArgs { count: None }, home());
    assert_eq!(kept.len(), 1, "the parked program wrote no note: {kept:?}");
}

/// The key on at a project alone parks that project's runs and no other place's, whether the vault's own key was never
/// set or set off; and a project's off loosens no vault's on, for the stricter of the two places holds.
#[test]
fn the_key_turned_on_at_a_project_parks_its_runs_and_the_stricter_place_holds() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with_the_key_never_set(&script);
    let on_here = vault.start_project("project-review-on-0001", home().world);
    let off_here = vault.start_project("project-review-off-0001", home().world);
    review_at(&mut vault, on_here, true);
    review_at(&mut vault, off_here, false);
    let states = |vault: &mut Vault| {
        [on_here, off_here, home()].map(|place| {
            let handed = program("list", &[notes::LIST]);
            answer_of(vault.owner_answer(verbs::EXECUTE, &handed, place)).state
        })
    };
    let one_parks = [AwaitingReview, Finished, Finished];
    assert_eq!(states(&mut vault), one_parks, "never set at the vault");
    let off = vault.set(None, keys::OUTSIDE_CODE_REVIEW, Value::Bool(false));
    proofs_host::done(off, &setting_verbs::SET);
    assert_eq!(states(&mut vault), one_parks, "set off at the vault");
    review_on(&mut vault);
    let all_park = [AwaitingReview, AwaitingReview, AwaitingReview];
    assert_eq!(states(&mut vault), all_park, "on at the vault");
    let started = script.loaded.load(Ordering::SeqCst);
    assert_eq!(
        started, 4,
        "a guest was started for the finished runs alone"
    );
}
