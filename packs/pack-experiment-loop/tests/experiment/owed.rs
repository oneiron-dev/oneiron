use crate::set_up::*;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{kinds, verbs};
use proofs_host::refused;

#[test]
fn a_reader_without_the_power_is_refused_in_the_same_place_and_one_with_it_in_another_place_is_shown_no_campaign_no_cohort_and_no_verdict()
 {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    expose_and_confirm(&mut bed.vault, made.serving());
    let campaign = CampaignRef { campaign: made.campaign };
    let cohort = CohortRef { cohort: made.development };
    let candidate = VerdictAsk::OfCandidate(made.candidate);
    let row = VerdictAsk::AtRow(core_pack_api::rows::store::RowKey::new(kinds::VERDICT, Vec::new()));
    let v = &mut bed.vault;
    let gil = v.let_in("Gil", None);
    let ada = v.let_in("Ada", Some(elsewhere()));
    for refusal in [
        refused(v.call_as(&gil.key, verbs::SELECT, &campaign, home())),
        refused(v.call_as(&gil.key, verbs::CASES_GET, &cohort, home())),
        refused(v.call_as(&gil.key, verbs::VERDICT_GET, &candidate, home())),
    ] {
        assert_eq!(refusal.word.as_str(), "grant.missing_power", "{refusal}");
    }
    for (answer, word) in [
        (v.call_as(&ada.key, verbs::SELECT, &campaign, elsewhere()), "experiment.no_such_campaign"),
        (v.call_as(&ada.key, verbs::CASES_GET, &cohort, elsewhere()), "experiment.no_such_cohort"),
        (v.call_as(&ada.key, verbs::VERDICT_GET, &candidate, elsewhere()), "experiment.no_such_campaign"),
        (v.call_as(&ada.key, verbs::VERDICT_GET, &row, elsewhere()), "experiment.no_such_verdict"),
    ] {
        let refusal = refused(answer);
        assert_eq!(refusal.word.as_str(), word, "{refusal}");
    }
    let seen: Verdicts = v.done_by(Some(bed.writer.key), verbs::VERDICT_GET, &candidate, home());
    assert_eq!(seen.verdicts.len(), 1);
}

#[test]
fn a_weave_waits_for_a_held_out_win_and_takes_two_distinct_measured_parents_that_are_neither_pruned_nor_invalid()
 {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    let second = bed.fork(made.campaign, INCUMBENT, "another change");
    let wren = bed.writer.key;
    let first = made.candidate.hash;
    let weave = |other, label| WeaveArgs {
        campaign: made.campaign,
        parents: [first, other],
        change: Some(change_row(label)),
    };
    let fail = |bed: &mut Bed, args: WeaveArgs, word: &str| {
        let no = refused(bed.vault.call_as(&wren, verbs::WEAVE, &args, home()));
        assert_eq!(no.word.as_str(), word, "{no}");
    };
    fail(&mut bed, weave(INCUMBENT, "both"), "experiment.weave_not_earned");
    let won = expose_and_confirm(&mut bed.vault, made.serving());
    assert_eq!(won.word, VerdictWord::Better);
    for other in [first, second.hash] {
        fail(&mut bed, weave(other, "both"), "experiment.weave_parents_invalid");
    }
    bed.measured_and_ready(second, made.development);
    let both = weave(second.hash, "both");
    let woven: CandidateState = bed.vault.done_by(Some(wren), verbs::WEAVE, &both, home());
    let prune = CandidateMark { candidate: second, reason: MarkReason::Lost };
    let _: CandidateState = bed.vault.owner(verbs::PRUNE, &prune, home());
    fail(&mut bed, weave(second.hash, "again"), "experiment.weave_parents_invalid");
    let of = CampaignRef { campaign: made.campaign };
    let selection: Selection = bed.vault.owner(verbs::SELECT, &of, home());
    let child = selection.candidates.iter().find(|candidate| candidate.hash == woven.candidate.hash).unwrap();
    assert_eq!(child.state, CandidateStateWord::Made);
    assert_eq!(child.parents, both.parents);
}
