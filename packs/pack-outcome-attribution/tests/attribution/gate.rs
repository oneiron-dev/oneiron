//! The sentences of the gate (the brief's section 6) and the four every pack owes, each through the base host.

use super::*;
use pack_outcome_attribution::forms::{JudgeArgs, Judged, LabelArgs, LabelArgsFirst, OutcomeState, WithdrawArgs};
use pack_outcome_attribution::labels::OutcomeLabel;
use pack_outcome_attribution::{PACK, kinds, words};
use proofs_host::refused;

/// Sentence 1 (the try's lane) and the first of the four: installed with the core's verb, used with no step by hand.
/// The end of a try is heard; after one tick there is one judgment, its shares over the six labels sum to one, and a
/// judgment held unclear changes no estimate.
#[test]
fn installed_and_used_with_no_step_by_hand_a_failed_try_is_heard_and_one_judgment_holds_shares_that_sum_to_one() {
    let mut vault = open();
    let doer = vault.let_in("Doer", Some(home()));
    a_try(&mut vault, Some(doer.key), "a try that fails", true);
    vault.ticks(2);
    let seen = outcomes(&mut vault);
    assert_eq!(seen.len(), 1, "one judgment for one ended try");
    let judged = &seen[0];
    assert!(!judged.succeeded);
    assert_eq!(judged.shares.iter().map(|(_, share)| u32::from(*share)).sum::<u32>(), 1000, "the shares sum to one");
    // No rule settles a failure whose facts are on the run's record (G15): it is held unclear (the model tier is G9).
    assert_eq!(judged.state, OutcomeState::Unclear);
    assert_eq!(reliability(&mut vault, doer.person.into()).runs, 0, "an unclear judgment changes no number");
}

/// Sentence 1, the lane of a try, on a split: a person labels a failed try with two shares; the executor's estimate
/// moves only by the share that charges the agent (a lapse, 700 of 1,000), not by the skill's share; a split whose
/// shares do not sum to one, or that names a changed preference, is refused.
#[test]
fn a_split_labelled_by_hand_moves_the_executors_estimate_only_by_the_share_that_charges_the_agent() {
    let mut vault = open();
    let doer = vault.let_in("Doer", Some(home()));
    a_try(&mut vault, Some(doer.key), "a try that fails", true);
    vault.ticks(2);
    let judgment = outcomes(&mut vault).remove(0).row;
    let split = |shares: Vec<(OutcomeLabel, u16)>| LabelArgs { judgment: judgment.clone(), label: OutcomeLabel::Unclear, shares };
    let refusal = refused(vault.owner_answer(verbs::LABEL, &split(vec![(OutcomeLabel::SkillDefect, 300), (OutcomeLabel::ExecutionLapse, 600)]), home()));
    assert_eq!(refusal.word, words::SHARES_NOT_ONE, "{}", refusal.why);
    let refusal = refused(vault.owner_answer(verbs::LABEL, &split(vec![(OutcomeLabel::PreferenceShift, 300), (OutcomeLabel::ExecutionLapse, 700)]), home()));
    assert_eq!(refusal.word, words::LABEL_OUTSIDE_LANE, "{}", refusal.why);
    let labelled: Judged = vault.owner(verbs::LABEL, &split(vec![(OutcomeLabel::ExecutionLapse, 700), (OutcomeLabel::SkillDefect, 300)]), home());
    assert_eq!(labelled.state, OutcomeState::Judged);
    let seen = outcomes(&mut vault).remove(0);
    assert_eq!(seen.shares, vec![(OutcomeLabel::SkillDefect, 300), (OutcomeLabel::ExecutionLapse, 700)], "the split, in label order");
    // The prior of an unvetted origin is (1, 1): the agent's number moves by its own share alone.
    let estimate = reliability(&mut vault, doer.person.into());
    assert_eq!((estimate.alpha_milli, estimate.beta_milli, estimate.runs), (1000, 1700, 1), "only the lapse's 700 charges the agent: {estimate:?}");
}

/// Sentence 2 (the doer's own run): the doer of a try is refused at `attribution.judge` for that try, and at
/// `attribution.label`; the pack's own entry that hears judged it.
#[test]
fn the_doers_own_run_is_refused_at_judge_and_at_label_and_the_packs_own_entry_judged_it() {
    let mut vault = open();
    // The Owner holds every power by his own proof: a refusal here is the doer's rule, not a missing power.
    a_try(&mut vault, None, "the Owner's own try", false);
    vault.ticks(2);
    let seen = outcomes(&mut vault);
    assert_eq!(seen.len(), 1, "the pack's own entry judged the try");
    let outcome = seen[0].row.clone();
    let result_row = result_key_of(&mut vault, &outcome);
    let refusal = refused(vault.owner_answer(verbs::JUDGE, &JudgeArgs { outcome: result_row }, home()));
    assert_eq!(refusal.word, words::DOER_JUDGES, "{}", refusal.why);
    let refusal = refused(vault.owner_answer(verbs::LABEL, &LabelArgsFirst { judgment: outcome.clone(), label: OutcomeLabel::Environment }, home()));
    assert_eq!(refusal.word, words::DOER_JUDGES, "{}", refusal.why);
    let refusal = refused(vault.owner_answer(verbs::JUDGE_WITHDRAW, &WithdrawArgs { judgment: outcome }, home()));
    assert_eq!(refusal.word, words::DOER_JUDGES, "{}", refusal.why);
}

/// Sentence 2, the doer unknown: a failed try's result names the task's owner who failed it, not its holder. A holder
/// who may not run `tasks.get` cannot be told from another caller, so `attribution.judge` refuses him with
/// `attribution.doer_unknown` instead of taking the result's writer for the doer.
#[test]
fn a_judge_whose_caller_may_not_read_the_holder_of_a_failed_try_is_refused_as_the_doer_unknown() {
    let mut vault = open();
    let holder = vault.let_in("Holder", None);
    let powers = [pack_tasks::verbs::TAKE, verbs::JUDGE, core_pack_api::decls::grant::powers::READ];
    vault.give(core_pack_api::decls::grant::Holder::person(holder.person), None, &powers, core_grant::Reach::At(home()));
    vault.never_ask_for_reversible_work();
    let args = pack_tasks::forms::CreateArgs { open_to_take: Some(true), ..pack_tasks::forms::CreateArgs::line("a try the Owner fails") };
    let created: pack_tasks::forms::Created = vault.owner(pack_tasks::verbs::CREATE, &args, home());
    let task = created.task;
    done(vault.call_as(&holder.key, pack_tasks::verbs::TAKE, &pack_tasks::forms::TaskRef { task }, home()), &pack_tasks::verbs::TAKE);
    let failed = vault.owner_answer(pack_tasks::verbs::FAIL, &pack_tasks::forms::NoteArgs { task, text: "did not hold".into() }, home());
    vault.done_or_confirmed(failed, &pack_tasks::verbs::FAIL);
    vault.ticks(2);
    let judgment = outcomes(&mut vault).remove(0).row;
    let outcome = result_key_of(&mut vault, &judgment);
    let refusal = refused(vault.call_as(&holder.key, verbs::JUDGE, &JudgeArgs { outcome }, home()));
    assert_eq!(refusal.word, words::DOER_UNKNOWN, "{}", refusal.why);
}

/// Sentence 4 and the second of the four: after a close and a reopen a tick judges no outcome twice; an unclear
/// judgment's label by a person settles it, with the answerer as its source, and the estimate then counts it.
#[test]
fn after_a_close_and_a_reopen_a_tick_judges_no_outcome_twice_and_a_persons_label_settles_the_unclear_judgment() {
    let mut vault = open();
    let doer = vault.let_in("Doer", Some(home()));
    a_try(&mut vault, Some(doer.key), "a try that fails", true);
    vault.ticks(2);
    let before = outcomes(&mut vault);
    vault.reopen();
    vault.ticks(3);
    assert_eq!(outcomes(&mut vault), before, "the same judgment, once, after a close and a reopen");
    assert_eq!(rows_in(&mut vault, &kinds::JUDGMENT), 1);

    let judgment = before[0].row.clone();
    let labelled: Judged = vault.owner(verbs::LABEL, &LabelArgsFirst { judgment: judgment.clone(), label: OutcomeLabel::ExecutionLapse }, home());
    assert_eq!(labelled.state, OutcomeState::Judged);
    let after = outcomes(&mut vault);
    assert_eq!(after[0].shares, vec![(OutcomeLabel::ExecutionLapse, 1000)]);
    // The answerer is the label's source: the row was written by the Owner's act.
    let owner = vault.owner_person();
    let stored = vault.stored_rows().into_iter().find(|(key, _)| key == &judgment).expect("the judgment is stored").1;
    vault.reopen();
    assert_eq!(stored.stamp.who, Id::from(owner), "the label's row is the answerer's write");
    let estimate = reliability(&mut vault, doer.person.into());
    assert_eq!(estimate.runs, 1, "the settled judgment counts");
    assert!(estimate.beta_milli > estimate.alpha_milli, "a lapse charges the agent: {estimate:?}");
    // A changed preference judges no try: refused in this lane.
    let refusal = refused(vault.owner_answer(verbs::LABEL, &LabelArgsFirst { judgment, label: OutcomeLabel::PreferenceShift }, home()));
    assert_eq!(refusal.word, words::LABEL_OUTSIDE_LANE, "{}", refusal.why);
}

/// An archive is not an erase: the Owner's archive of a judged try's task (the judgment's source; a `tasks.result`
/// row is archived only by its own pack's verbs, `gate.row_of_a_packs_kind`, and `tasks` has none) leaves the
/// judgment standing and the reads pass it over; after the restore a person's label on it is read as it was.
#[test]
fn an_archive_of_a_judged_try_keeps_its_judgment_and_a_persons_label_outlives_the_restore() {
    let mut vault = open();
    let doer = vault.let_in("Doer", Some(home()));
    let task = a_try(&mut vault, Some(doer.key), "a try that fails", true);
    vault.ticks(2);
    let judgment = outcomes(&mut vault).remove(0).row;
    let labelled: Judged = vault.owner(verbs::LABEL, &LabelArgsFirst { judgment: judgment.clone(), label: OutcomeLabel::ExecutionLapse }, home());
    assert_eq!(labelled.state, OutcomeState::Judged);
    let archived = vault.call(None, Name::new("memory.archive"), placed_frame(&key_of_task(task)), home());
    vault.done_or_confirmed(archived, &Name::new("memory.archive"));
    vault.ticks(2);
    assert!(outcomes(&mut vault).is_empty(), "the reads pass over the judgment of an archived try");
    assert_eq!(reliability(&mut vault, doer.person.into()).runs, 0, "an archived try counts in no estimate");
    assert_eq!(rows_in(&mut vault, &kinds::JUDGMENT), 1, "the judgment stands through the archive");
    let restored = vault.call(None, Name::new("memory.restore"), placed_frame(&key_of_task(task)), home());
    vault.done_or_confirmed(restored, &Name::new("memory.restore"));
    vault.ticks(2);
    let after = outcomes(&mut vault);
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].shares, vec![(OutcomeLabel::ExecutionLapse, 1000)], "the person's label outlives the archive");
}

/// Sentence 5 (first half) and the third of the four: a reader who may not read an outcome reads no judgment of it.
/// In the same place without the power he is refused; in another place with the power he is shown nothing.
#[test]
fn a_reader_who_may_not_read_an_outcomes_row_reads_no_judgment_of_it() {
    let mut vault = open();
    a_try(&mut vault, None, "a try at home", false);
    vault.ticks(2);
    assert_eq!(outcomes(&mut vault).len(), 1, "the Owner reads it");
    let stranger = vault.let_in("Stranger", None);
    let asked = OutcomesAsked { type_id: None, rows: Vec::new(), count: 0 };
    let refusal = refused(vault.call_as(&stranger.key, verbs::OUTCOMES, &asked, home()));
    assert!(refusal.word.as_str().starts_with("grant."), "{}: {}", refusal.word, refusal.why);
    let elsewhere_member = vault.let_in("Elsewhere", Some(elsewhere()));
    let seen: OutcomesSeen = decoded(vault.call_as(&elsewhere_member.key, verbs::OUTCOMES, &asked, elsewhere()), &verbs::OUTCOMES);
    assert!(seen.outcomes.is_empty() && !seen.more, "nothing of home is shown elsewhere: {seen:?}");
}

/// Sentence 5 (first half), by sources: a member AT HOME who holds `attribution.outcomes` (the Member preset) and may
/// not read the task a judgment is written from (its entity is written from a row at another place) is shown nothing
/// of that try by `outcomes`, `reliability` or the rank through `skills.rank`; the Owner, who reads the task, is.
#[test]
fn a_home_member_who_holds_the_read_and_may_not_read_the_task_is_shown_nothing_of_its_try() {
    let mut vault = super::skills::open_with_skills();
    let member = vault.let_in("Member", Some(home()));
    // The doer reads both places; the Owner, who is not the doer, witnesses the use.
    let doer = vault.let_in("Doer", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(doer.person), Some(core_pack_api::decls::grant::roles::MEMBER), &[], core_grant::Reach::At(elsewhere()));
    let away: pack_tasks::forms::Created = vault.owner(pack_tasks::verbs::CREATE, &pack_tasks::forms::CreateArgs::line("a task at another place"), elsewhere());
    let args = pack_tasks::forms::CreateArgs { open_to_take: Some(true), written_from: vec![key_of_task(away.task)], ..pack_tasks::forms::CreateArgs::line("a try from a row at another place") };
    let created: pack_tasks::forms::Created = vault.owner(pack_tasks::verbs::CREATE, &args, home());
    let task = created.task;
    let used = super::skills::version(b"used");
    done(vault.call_as(&doer.key, pack_tasks::verbs::TAKE, &pack_tasks::forms::TaskRef { task }, home()), &pack_tasks::verbs::TAKE);
    super::skills::ride(&mut vault, task, used);
    let args = pack_tasks::forms::FinishArgs { task, attempt: None, result: "done".into(), behind: None, judged: None };
    done(vault.call_as(&doer.key, pack_tasks::verbs::FINISH, &args, home()), &pack_tasks::verbs::FINISH);
    vault.ticks(2);
    let executor: Id = doer.person.into();
    assert_eq!(outcomes(&mut vault).len(), 1, "the Owner reads the try");
    assert_eq!(reliability(&mut vault, executor).runs, 1, "the Owner's estimate counts it");
    let read = vault.call_as(&member.key, pack_tasks::verbs::GET, &pack_tasks::forms::TaskRef { task }, home());
    assert!(!matches!(read, CallAnswer::Done { .. }), "the member may not read the task: {read:?}");
    let asked = OutcomesAsked { type_id: None, rows: Vec::new(), count: 0 };
    let seen: OutcomesSeen = decoded(vault.call_as(&member.key, verbs::OUTCOMES, &asked, home()), &verbs::OUTCOMES);
    assert!(seen.outcomes.is_empty() && !seen.more, "the member is shown no judgment of a task he may not read: {seen:?}");
    let estimate: ReliabilityAnswer = decoded(vault.call_as(&member.key, verbs::RELIABILITY, &ReliabilityAsked { executor, work_type: None }, home()), &verbs::RELIABILITY);
    assert_eq!(estimate.runs, 0, "the member's estimate of the doer counts nothing of it: {estimate:?}");
    let unseen = super::skills::version(b"unseen");
    let ranked: pack_outcome_attribution::forms::RankAnswer =
        decoded(vault.call_as(&member.key, super::skills_fixture::FIND, &super::skills::request(&[used, unseen]), home()), &super::skills_fixture::FIND);
    assert_eq!(ranked.scores[0].score, ranked.scores[1].score, "the rank moves nothing for the member: {ranked:?}");
}

/// Sentence 6 (first half) and the fourth of the four: an erase of a judged outcome, with this pack switched off,
/// takes its judgment; the estimate is read again without it.
#[test]
fn an_erase_of_the_judged_outcome_takes_its_judgment_with_the_body_switched_off_and_the_estimate_is_read_again_without_it() {
    let mut vault = open();
    let doer = vault.let_in("Doer", Some(home()));
    let task = a_try(&mut vault, Some(doer.key), "a try that will be erased", false);
    vault.ticks(2);
    assert_eq!(reliability(&mut vault, doer.person.into()).runs, 1, "the win counts before the erase");
    assert_eq!(rows_in(&mut vault, &kinds::JUDGMENT), 1, "the judgment is stored before the erase");
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, vault_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&key_of_task(task), home());
    assert_eq!(rows_in(&mut vault, &kinds::JUDGMENT), 0, "the judgment went with the outcome it judged");
    done(vault.owner_answer(core_pack::verbs::SWITCH_ON, &PACK, vault_place()), &core_pack::verbs::SWITCH_ON);
    vault.ticks(2);
    assert_eq!(reliability(&mut vault, doer.person.into()).runs, 0, "the estimate is read again without it");
}

/// The frame of a core verb that reads its place from its input: at home.
fn placed_frame<T: serde::Serialize>(args: &T) -> core_pack_api::ActInput {
    core_pack_api::ActInput { place: Some(home()), ..frame(args) }
}

/// The key of the outcome row a judgment was written from, read from the store.
fn result_key_of(vault: &mut Vault, judgment: &RowKey) -> RowKey {
    let stored = vault.stored_rows().into_iter().find(|(key, _)| key == judgment).expect("the judgment is stored").1;
    vault.reopen();
    stored.read_in_form::<pack_outcome_attribution::forms::JudgmentRow>().expect("a judgment reads").outcome
}

/// The second reading's MED at judge.rs 186: with the real pack `task-types` installed and the task placed, the
/// judgment of its try carries the task's type, and `attribution.outcomes` by that type answers it.
#[test]
fn a_judgment_carries_the_type_task_types_placed_its_task_at_and_outcomes_by_that_type_answer_it() {
    let mut vault = Vault::open(
        Build::default()
            .with_pack(pack_task_types::declaration(), pack_task_types::body())
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(declaration(), body()),
    );
    vault.install(&pack_task_types::declaration());
    vault.install(&pack_tasks::declaration());
    vault.install(&declaration());
    let doer = vault.let_in("Doer", Some(home()));
    let mut placed = None;
    a_try_riding(&mut vault, Some(doer.key), "write the release notes", true, |vault, task| {
        let args = pack_task_types::forms::PlaceArgs { placed: key_of_task(task), label: Some("write the release notes".into()), spec_text: None, kind_hint: None };
        let answer = vault.call(None, pack_task_types::verbs::PLACE, placed_frame(&args), home());
        placed = Some(decoded::<pack_task_types::forms::Placed>(answer, &pack_task_types::verbs::PLACE).type_id);
    });
    vault.ticks(2);
    let type_id = placed.expect("the task was placed");
    let judged = outcomes(&mut vault).remove(0);
    assert_eq!(judged.type_id, Some(type_id), "the judgment carries the task's type");
    let by_type: OutcomesSeen = vault.owner(verbs::OUTCOMES, &OutcomesAsked { type_id: Some(type_id), rows: Vec::new(), count: 0 }, home());
    assert_eq!(by_type.outcomes.iter().map(|seen| seen.row.clone()).collect::<Vec<_>>(), vec![judged.row], "outcomes by type answer it");
}
