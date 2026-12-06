//! The door of the fourth mend run (a reading of code-mode-4): a resume reads the review key as an opening does.
//! The test was seen to fail on the tree before its mend (`before-mend.log` of the run).

use super::*;
use core_pack_api::decls::setting::Value;
use pack_code_mode::forms::{RunState, RunStatus};
use pack_code_mode::{keys, words};

/// A run opened while `codemode.outside_code.review` was off, whose guest failed, does not start again unreviewed
/// once the key is on: with the key on and no reviewer's yes stored on it (none can be given yet: G171), its resume
/// parks it for review as `codemode.execute` would (`AwaitingReview`), no guest is started, and a later resume is
/// refused naming the key, with the key on or turned off again.
#[test]
fn a_run_that_failed_with_the_key_off_is_parked_not_run_when_resumed_with_the_key_on() {
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    give_the_pack(&mut vault, &[notes::LIST]);
    script.stopping.store(true, Ordering::SeqCst);
    let failed = answer_of(vault.owner_answer(verbs::EXECUTE, &program("list\nstop\nlist", &[notes::LIST]), home()));
    assert_eq!(failed.state, RunState::Failed { word: Name::new("test.stopped") }, "opened with the key off, its guest failed");
    script.stopping.store(false, Ordering::SeqCst);
    let started = script.loaded.load(Ordering::SeqCst);
    review_on(&mut vault);
    let parked = answer_of(vault.owner_answer(verbs::RESUME, &run_named(failed.run), home()));
    assert_eq!(parked.state, RunState::AwaitingReview, "the key on: the resume parks the run for review");
    assert!(parked.output.is_empty(), "a parked run hands back no output");
    assert_eq!(script.loaded.load(Ordering::SeqCst), started, "no guest was started");
    let (bytes, _) = proofs_host::done(vault.owner_answer(verbs::STATUS, &run_named(failed.run), home()), &verbs::STATUS);
    let seen: RunStatus = proofs_host::decode(&bytes);
    assert_eq!((seen.state, seen.calls), (RunState::AwaitingReview, 1), "its status waits on a review and keeps its journal");
    assert_eq!(word(vault.owner_answer(verbs::RESUME, &run_named(failed.run), home())), words::REVIEW_NEEDED, "a parked run waits on a reviewer's yes");
    proofs_host::done(vault.set(None, keys::OUTSIDE_CODE_REVIEW, Value::Bool(false)), &Name::new("setting.set"));
    assert_eq!(word(vault.owner_answer(verbs::RESUME, &run_named(failed.run), home())), words::REVIEW_NEEDED, "the key turned off releases no parked run");
    assert_eq!(script.loaded.load(Ordering::SeqCst), started, "no guest was started at any resume");
}

/// The twin of the door above, at a narrower place: the key may be set at a project. A run opened at a project while
/// the key was off there, whose guest failed, is not run when the key is turned on at that project and the resume is
/// called at the wider place where the key is still off: the resume reads the key at the run's own place too.
#[test]
fn a_run_at_a_project_whose_key_turned_on_is_parked_when_resumed_from_the_wider_place() {
    use core_gate::core_body::part_a::setting::{SET, SlotValue};
    use core_pack_api::decls::setting::SettingPlace;
    use core_pack_api::rows::scope::Axis;
    let script = Arc::new(Script::default());
    let mut vault = vault_with(&script);
    give_the_pack(&mut vault, &[notes::LIST]);
    let at_project = vault.start_project("project-review-0001", home().world);
    let Axis::One(project) = at_project.project else { panic!("a project's place names it") };
    script.stopping.store(true, Ordering::SeqCst);
    let failed = answer_of(vault.owner_answer(verbs::EXECUTE, &program("list\nstop\nlist", &[notes::LIST]), at_project));
    assert_eq!(failed.state, RunState::Failed { word: Name::new("test.stopped") }, "opened at the project with the key off, its guest failed");
    script.stopping.store(false, Ordering::SeqCst);
    let started = script.loaded.load(Ordering::SeqCst);
    let on = SlotValue { key: keys::OUTSIDE_CODE_REVIEW, place: SettingPlace::Project(project), value: Value::Bool(true) };
    proofs_host::done(vault.owner_answer(SET, &on, at_project), &SET);
    let parked = answer_of(vault.owner_answer(verbs::RESUME, &run_named(failed.run), home()));
    assert_eq!(parked.state, RunState::AwaitingReview, "the key on at the run's own place parks it, whatever the key at the wider call place");
    assert_eq!(script.loaded.load(Ordering::SeqCst), started, "no guest was started");
}
