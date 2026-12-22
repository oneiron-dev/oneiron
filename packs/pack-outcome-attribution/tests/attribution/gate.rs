//! The sentences of the gate (the brief's section 6) and the four every pack owes, each through the base host.

use super::*;
use pack_outcome_attribution::forms::{JudgeArgs, Judged, LabelArgs, LabelArgsFirst, OutcomeState, WithdrawArgs};
use pack_outcome_attribution::labels::OutcomeLabel;
use pack_outcome_attribution::{words};
use proofs_host::refused;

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

/// The key of the outcome row a judgment was written from, read from the store.
fn result_key_of(vault: &mut Vault, judgment: &RowKey) -> RowKey {
    let stored = vault.stored_rows().into_iter().find(|(key, _)| key == judgment).expect("the judgment is stored").1;
    vault.reopen();
    stored.read_in_form::<pack_outcome_attribution::forms::JudgmentRow>().expect("a judgment reads").outcome
}
