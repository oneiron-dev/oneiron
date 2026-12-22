//! The sentences that lean on the pack `skills` (not on the branch): proved against a fixture of its published forms
//! (`skills_fixture.rs`); each sentence is reported NOT PASSED "waits for the pack skills" until the real pack lands.

use super::skills_fixture::{self, FIND, LoadSeen, SHOW};
use super::*;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_outcome_attribution::forms::{LabelArgsFirst, Judged, RankAnswer, RankCandidate, RankRequest, RetireArgs, UseHow, WitnessArgs, Witnessed};
use pack_outcome_attribution::keys;
use pack_outcome_attribution::labels::OutcomeLabel;

pub fn open_with_skills() -> Vault {
    let mut vault = Vault::open(
        Build::default()
            .with_pack(skills_fixture::declaration(), skills_fixture::SkillsFixture::new())
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(declaration(), body()),
    );
    vault.install(&skills_fixture::declaration());
    vault.install(&pack_tasks::declaration());
    vault.install(&declaration());
    vault
}

pub fn version(word: &[u8]) -> Id {
    Id::of(Purpose::new("attribution.tests.skill"), &[word])
}

fn hash_of(skill: &Id) -> String {
    format!("{:0>64}", skill.to_stored().iter().take(8).map(|byte| format!("{byte:02x}")).collect::<String>())
}

/// The run of `task` is shown `skill` (a `skills.load` record) and the Owner witnesses the use; the load's key.
pub fn ride(vault: &mut Vault, task: Id, skill: Id) -> RowKey {
    ride_at(vault, task, skill, home())
}

/// As [`ride`], at `place`.
fn ride_at(vault: &mut Vault, task: Id, skill: Id, place: Place) -> RowKey {
    let shown: RowKey = vault.owner(SHOW, &LoadSeen { run: task, skill, hash: hash_of(&skill), whole: true, at: Moment(0) }, place);
    let _: Witnessed = vault.owner(verbs::WITNESS, &WitnessArgs { load: shown.clone(), how: UseHow::StepTaken }, place);
    shown
}

fn ranked(answer: &RankAnswer, skill: Id) -> i64 {
    answer.scores.iter().find(|score| score.skill == skill).expect("every version handed in is scored").score
}

pub fn request(skills: &[Id]) -> RankRequest {
    RankRequest { task_type: None, found: skills.iter().map(|skill| RankCandidate { skill: *skill, name: "a-skill".into(), hash: hash_of(skill) }).collect() }
}

/// Sentence 3, against the fixture of `skills`: after a judged defect of a skill, the rank through `skills.rank` puts
/// that version lower for that executor; another executor's rank is unchanged; credit goes to the version the run
/// used (by its id: one id per hash).
#[test]
fn after_a_judged_defect_of_a_skill_the_rank_through_skills_rank_puts_that_version_lower_for_that_executor() {
    let mut vault = open_with_skills();
    let doer = vault.let_in("Doer", Some(home()));
    let (weak, sound) = (version(b"weak"), version(b"sound"));
    a_try_riding(&mut vault, Some(doer.key), "a try on the weak version", true, |vault, task| {
        ride(vault, task, weak);
    });
    a_try_riding(&mut vault, Some(doer.key), "a try on the sound version", false, |vault, task| {
        ride(vault, task, sound);
    });
    vault.ticks(2);
    let failed = outcomes(&mut vault).into_iter().find(|outcome| !outcome.succeeded).expect("the failed try is judged");
    let _: Judged = vault.owner(verbs::LABEL, &LabelArgsFirst { judgment: failed.row, label: OutcomeLabel::SkillDefect }, home());
    // A version no run used scores the prior: the weak one falls under it, the sound one rises over it.
    let unseen = version(b"unseen");
    let by_doer: RankAnswer = decoded(vault.call_as(&doer.key, FIND, &request(&[weak, unseen, sound]), home()), &FIND);
    assert!(ranked(&by_doer, weak) < ranked(&by_doer, unseen), "the defect ranks the weak version lower: {by_doer:?}");
    assert!(ranked(&by_doer, unseen) < ranked(&by_doer, sound), "the win ranks the sound version higher: {by_doer:?}");
    let by_owner: RankAnswer = vault.owner(FIND, &request(&[weak, sound]), home());
    assert_eq!(ranked(&by_owner, weak), ranked(&by_owner, sound), "another executor's rank is not moved: {by_owner:?}");
}

/// The asks of `tasks` stored in the vault (entities of `tasks.task` whose role is an ask).
pub fn asks(vault: &mut Vault) -> usize {
    let count = vault
        .stored_rows()
        .into_iter()
        .filter(|(key, row)| key.table == core_pack_api::rows::memory::TABLE_ENTITY && row.kind == Name::new("tasks.task"))
        .filter(|(_, row)| row.read::<core_pack_api::rows::memory::EntityBody>().is_some_and(|entity| entity.fields.get("role").map(String::as_str) == Some("ask")))
        .count();
    vault.reopen();
    count
}

/// Two failed tries on `weak` by `doer`, each labelled a skill defect by the Owner; the tasks, in order.
pub fn two_judged_defects(vault: &mut Vault, doer: &KeyHandle, weak: Id) -> Vec<Id> {
    two_judged_defects_at(vault, doer, weak, home())
}

/// As [`two_judged_defects`], with both tries at `place`.
fn two_judged_defects_at(vault: &mut Vault, doer: &KeyHandle, weak: Id, place: Place) -> Vec<Id> {
    let mut tasks = Vec::new();
    for line in ["a first try on the weak version", "a second try on the weak version"] {
        tasks.push(a_try_riding_at(vault, Some(doer.clone()), line, true, place, |vault, task| {
            ride_at(vault, task, weak, place);
        }));
        vault.ticks(2);
        let unclear = outcomes(vault).into_iter().find(|outcome| outcome.state == pack_outcome_attribution::forms::OutcomeState::Unclear).expect("the failure is held unclear");
        let _: Judged = vault.owner(verbs::LABEL, &LabelArgsFirst { judgment: unclear.row, label: OutcomeLabel::SkillDefect }, home());
    }
    tasks
}

/// The third reading's HIGH (retire.rs 75): an ask that is GONE is not one that stands. Once the Owner withdrew the
/// stored ask and then archived or erased it, `tasks.get` gives it to nobody; the Owner (an answerer of every such ask)
/// proposes again and the question goes out again.
fn after_the_stored_ask_is_withdrawn_and_gone_the_owner_asks_again(take_away: fn(&mut Vault, Id)) {
    let mut vault = open_with_skills();
    let doer = vault.let_in("Doer", Some(home()));
    let weak = version(b"weak");
    two_judged_defects(&mut vault, &doer.key, weak);
    let set = vault.set(None, keys::RETIRE_AFTER, Value::Int(1));
    assert!(matches!(set, CallAnswer::Done { .. }), "{set:?}");
    let args = RetireArgs { skill: weak, executor: doer.person.into(), work_type: None };
    let first: pack_outcome_attribution::forms::RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, home());
    assert!(first.asked);
    let ask = stored_question(&mut vault).ask.expect("the question's row names its ask");
    let withdrawn = vault.owner_answer(pack_tasks::verbs::ASK_WITHDRAW, &pack_tasks::forms::TaskRef { task: ask }, home());
    vault.done_or_confirmed(withdrawn, &pack_tasks::verbs::ASK_WITHDRAW);
    take_away(&mut vault, ask);
    let asks_before = asks(&mut vault);
    let again: pack_outcome_attribution::forms::RetireAsked = vault.owner(verbs::RETIRE_PROPOSE, &args, home());
    assert!(again.asked, "the Owner's propose asks again once the stored ask is gone");
    assert_eq!(asks(&mut vault), asks_before + 1, "tasks stored the new question");
    assert!(a_row_names_a_new_ask(&mut vault, ask), "a row names the new ask");
}

#[test]
fn after_the_stored_ask_is_withdrawn_and_erased_the_owners_propose_asks_again() {
    after_the_stored_ask_is_withdrawn_and_gone_the_owner_asks_again(|vault, ask| {
        vault.erase(&key_of_task(ask), home());
    });
}

/// The one question's row.
fn stored_question(vault: &mut Vault) -> pack_outcome_attribution::forms::RetireRow {
    let [row] = stored_questions(vault).try_into().expect("one question's row");
    row
}

/// Every question's row of the pack.
fn stored_questions(vault: &mut Vault) -> Vec<pack_outcome_attribution::forms::RetireRow> {
    let rows: Vec<_> = vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_outcome_attribution::kinds::RETIRE).collect();
    vault.reopen();
    rows.into_iter().map(|(_, row)| row.read_in_form().expect("the question's row reads")).collect()
}

/// Whether a question's row names an ask other than `old`.
fn a_row_names_a_new_ask(vault: &mut Vault, old: Id) -> bool {
    stored_questions(vault).iter().any(|row| row.ask.is_some_and(|ask| ask != old))
}
