//! Sentence 9 (second half) against the REAL pack `skills` (a dev-dependency: it landed): a version saved and
//! loaded through its own verbs, a run's use witnessed, and the question under the floor.

use super::skills::asks;
use super::*;
use core_pack_api::decls::setting::Value;
use pack_outcome_attribution::forms::{Judged, LabelArgsFirst, RetireArgs, RetireAsked, UseHow, WitnessArgs, Witnessed};
use pack_outcome_attribution::keys;
use pack_outcome_attribution::labels::OutcomeLabel;
use pack_skills::forms::{GetArgs, Got, LoadArgs, Loaded, SaveArgs, Saved, SkillState};

fn open_with_real_skills() -> Vault {
    let mut vault = Vault::open(
        Build::default()
            .with_pack(pack_skills::declaration(), pack_skills::body())
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(declaration(), body()),
    );
    vault.install(&pack_skills::declaration());
    vault.install(&pack_tasks::declaration());
    vault.install(&declaration());
    vault
}

/// Under the floor ONE question goes through `tasks.ask` to the Owners (the core tells a body no holder of
/// `skills.archive`), and the real version stays IN USE: this pack archives nothing.
#[test]
fn under_the_floor_one_question_goes_out_and_the_real_version_stays_in_use() {
    let mut vault = open_with_real_skills();
    let doer = vault.let_in("Doer", Some(home()));
    let file = "---\nname: weak-steps\ndescription: Steps that do not hold.\nversion: 1.0.0\n---\n# weak-steps\nDo the steps.\n";
    let saved: Saved = vault.owner(pack_skills::verbs::SAVE, &SaveArgs { file: file.into(), files: Vec::new(), protected: false, shipped_by: None }, home());
    assert_eq!(saved.state, SkillState::InUse);
    a_try_riding(&mut vault, Some(doer.key), "a try on the weak version", true, |vault, task| {
        let _: Loaded = vault.owner(pack_skills::verbs::LOAD, &LoadArgs { run: task, skill: saved.skill, hash: saved.hash.clone(), whole: true }, home());
        let load = vault.stored_rows().into_iter().find(|(_, row)| row.kind == pack_skills::kinds::LOAD).expect("the load is a record of skills.load").0;
        vault.reopen();
        let _: Witnessed = vault.owner(verbs::WITNESS, &WitnessArgs { load, how: UseHow::StepTaken }, home());
    });
    vault.ticks(2);
    let failed = outcomes(&mut vault).remove(0);
    let _: Judged = vault.owner(verbs::LABEL, &LabelArgsFirst { judgment: failed.row, label: OutcomeLabel::SkillDefect }, home());
    let set = vault.set(None, keys::RETIRE_AFTER, Value::Int(1));
    assert!(matches!(set, CallAnswer::Done { .. }), "{set:?}");
    let args = RetireArgs { skill: saved.skill, executor: doer.person.into(), work_type: None };
    let before = asks(&mut vault);
    let answer = vault.owner_answer(verbs::RETIRE_PROPOSE, &args, home());
    vault.done_or_confirmed(answer, &verbs::RETIRE_PROPOSE);
    assert_eq!(asks(&mut vault), before + 1, "one question to the Owners");
    let again: RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, home());
    assert!(!again.asked, "no second question while the first stands");
    let got: Got = vault.owner(pack_skills::verbs::GET, &GetArgs { skill: saved.skill, text: false }, home());
    assert_eq!(got.seen.state, SkillState::InUse, "the real version is not archived");
}
