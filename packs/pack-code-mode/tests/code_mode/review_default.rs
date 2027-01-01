use super::*;
use core_gate::core_body::part_a::setting::{self as setting_verbs, SlotValue, ValueInForce};
use core_pack_api::decls::grant::powers;
use core_pack_api::decls::setting::{
    CompareRule, KeyDecl, PlaceKind, SetBy, SettingPlace, Source, Value,
};
use core_pack_api::rows::scope::Axis;
use pack_code_mode::forms::RunState::{AwaitingReview, Failed, Finished};
use pack_code_mode::{keys, words};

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
    let pack = pack_code_mode::declaration();
    let openings: std::collections::BTreeSet<_> = pack
        .verbs
        .iter()
        .filter_map(|verb| core_pack_api::decls::grant::owner_open_key(verb.name.as_str()))
        .collect();
    let mut own = pack.keys;
    own.retain(|key| !openings.contains(&key.name));
    assert_eq!(own.len(), 6);
    own.retain(|key| key.set_by == SetBy::Risky || key.name == keys::OUTSIDE_CODE_REVIEW);
    assert_eq!(own, [expected]);

    let mut vault = vault_with_the_key_never_set(Arc::new(Script::default()));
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

#[test]
fn the_key_turned_on_at_the_vault_parks_the_same_execute_and_a_resume() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with_the_key_never_set(script.clone());
    vault.never_ask_for_reversible_work();
    let powers = [verbs::EXECUTE, verbs::RESUME, powers::READ, notes::LIST, notes::PUT];
    let member = runner_with(&mut vault, &powers);
    let execute = |vault: &mut Vault, code: &str| {
        let handed = program(code, &[notes::LIST, notes::PUT]);
        vault.done_by::<_, RunAnswer>(Some(member.key), verbs::EXECUTE, &handed, home())
    };
    let reads_and_writes = "list\nput a heron";
    let ran = execute(&mut vault, reads_and_writes);
    assert_eq!((ran.state, ran.calls), (Finished, 2), "the key never set");
    script.stopping.store(true, Ordering::SeqCst);
    let stopped = execute(&mut vault, "list\nstop\nlist");
    script.stopping.store(false, Ordering::SeqCst);
    assert!(matches!(stopped.state, Failed { .. }), "{stopped:?}");
    assert_eq!(script.loaded.load(Ordering::SeqCst), 2);

    set_review(&mut vault, true);
    let parked = execute(&mut vault, reads_and_writes);
    assert_eq!((parked.state, parked.calls), (AwaitingReview, 0));
    let resume = |vault: &mut Vault, run: Id| {
        vault.call_as(&member.key, verbs::RESUME, &run_named(run), home())
    };
    let resumed: RunAnswer = vault.done_by(Some(member.key), verbs::RESUME, &run_named(stopped.run), home());
    assert_eq!(resumed.state, AwaitingReview, "a resume is parked too");
    for run in [parked.run, stopped.run] {
        assert_eq!(word(resume(&mut vault, run)), words::REVIEW_NEEDED);
    }
    let started = script.loaded.load(Ordering::SeqCst);
    assert_eq!(started, 2, "no guest was started with the key on");
    let kept: Vec<NoteSeen> = vault.owner(notes::LIST, &ListArgs { count: None }, home());
    assert_eq!(kept.len(), 1, "the parked program wrote no note: {kept:?}");
}

#[test]
fn the_key_turned_on_at_a_project_parks_its_runs_and_the_stricter_place_holds() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with_the_key_never_set(script.clone());
    let on_here = vault.start_project("project-review-on-0001", home().world);
    let off_here = vault.start_project("project-review-off-0001", home().world);
    review_at(&mut vault, on_here, true);
    review_at(&mut vault, off_here, false);
    let states = |vault: &mut Vault| {
        [on_here, off_here, home()].map(|place| {
            let handed = program("list", &[notes::LIST]);
            vault.owner::<_, RunAnswer>(verbs::EXECUTE, &handed, place).state
        })
    };
    let one_parks = [AwaitingReview, Finished, Finished];
    assert_eq!(states(&mut vault), one_parks, "never set at the vault");
    let off = vault.set(None, keys::OUTSIDE_CODE_REVIEW, Value::Bool(false));
    proofs_host::done(off, &setting_verbs::SET);
    assert_eq!(states(&mut vault), one_parks, "set off at the vault");
    set_review(&mut vault, true);
    let all_park = [AwaitingReview, AwaitingReview, AwaitingReview];
    assert_eq!(states(&mut vault), all_park, "on at the vault");
    let started = script.loaded.load(Ordering::SeqCst);
    assert_eq!(
        started, 4,
        "a guest was started for the finished runs alone"
    );
}
