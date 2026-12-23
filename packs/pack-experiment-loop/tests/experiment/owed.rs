//! What every pack owes, beside its gate.

use crate::set_up::*;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{kinds, verbs};
use proofs_host::refused;

/// The second reader: without the power in the same place, and with it in another place.
#[test]
fn a_reader_without_the_power_is_refused_in_the_same_place_and_one_with_it_in_another_place_is_shown_no_campaign_no_cohort_and_no_verdict() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    let _: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    let (of_campaign, of_cohort, of_candidate) = (CampaignRef { campaign: made.campaign }, CohortRef { cohort: made.development }, VerdictAsk::OfCandidate(made.candidate));
    let at_row = VerdictAsk::AtRow(core_pack_api::rows::store::RowKey::new(kinds::VERDICT, Vec::new()));
    // Gil holds no Grant: the Gate refuses him in the place where the rows stand.
    let gil = bed.vault.let_in("Gil", None);
    for word in [refused(bed.vault.call_as(&gil.key, verbs::SELECT, &of_campaign, home())), refused(bed.vault.call_as(&gil.key, verbs::CASES_GET, &of_cohort, home())), refused(bed.vault.call_as(&gil.key, verbs::VERDICT_GET, &of_candidate, home()))] {
        assert_eq!(word.word.as_str(), "grant.missing_power", "{word}");
    }
    // Ada is a member of another world and holds the read verbs there: no row of the first world is hers to see.
    let ada = bed.vault.let_in("Ada", Some(elsewhere()));
    let none = [
        (refused(bed.vault.call_as(&ada.key, verbs::SELECT, &of_campaign, elsewhere())), "experiment.no_such_campaign"),
        (refused(bed.vault.call_as(&ada.key, verbs::CASES_GET, &of_cohort, elsewhere())), "experiment.no_such_cohort"),
        (refused(bed.vault.call_as(&ada.key, verbs::VERDICT_GET, &of_candidate, elsewhere())), "experiment.no_such_campaign"),
        (refused(bed.vault.call_as(&ada.key, verbs::VERDICT_GET, &at_row, elsewhere())), "experiment.no_such_verdict"),
    ];
    for (refusal, word) in none {
        assert_eq!(refusal.word.as_str(), word, "{refusal}");
    }
    // Wren, a member of the first world, reads the campaign and its verdict there.
    let seen: Verdicts = bed.vault.done_by(Some(bed.writer.key), verbs::VERDICT_GET, &of_candidate, home());
    assert_eq!(seen.verdicts.len(), 1);
}

/// The rules of a weave, kept from the old tree of runs: it waits for a held-out win in its campaign, and its two
/// parents are distinct, measured and neither pruned nor invalid.
#[test]
fn a_weave_waits_for_a_held_out_win_and_takes_two_distinct_measured_parents_that_are_neither_pruned_nor_invalid() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    let second = bed.fork(made.campaign, INCUMBENT, "another change");
    let wren = bed.writer.key;
    let weave = |parents: [VersionHash; 2]| WeaveArgs { campaign: made.campaign, parents, change: Some(change_row("both")) };
    let too_early = refused(bed.vault.call_as(&wren, verbs::WEAVE, &weave([made.candidate.hash, INCUMBENT]), home()));
    assert_eq!(too_early.word.as_str(), "experiment.weave_not_earned", "{too_early}");
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    let won: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    assert_eq!(won.word, VerdictWord::Better);
    for parents in [[made.candidate.hash, made.candidate.hash], [made.candidate.hash, second.hash]] {
        let invalid = refused(bed.vault.call_as(&wren, verbs::WEAVE, &weave(parents), home()));
        assert_eq!(invalid.word.as_str(), "experiment.weave_parents_invalid", "the same parent twice, and an unmeasured parent: {invalid}");
    }
    bed.measured_and_ready(second, made.development);
    let woven: CandidateState = bed.vault.done_by(Some(wren), verbs::WEAVE, &weave([made.candidate.hash, second.hash]), home());
    let _: CandidateState = bed.vault.owner(verbs::PRUNE, &CandidateMark { candidate: second, reason: MarkReason::Lost }, home());
    let pruned = refused(bed.vault.call_as(&wren, verbs::WEAVE, &WeaveArgs { change: Some(change_row("again")), ..weave([made.candidate.hash, second.hash]) }, home()));
    assert_eq!(pruned.word.as_str(), "experiment.weave_parents_invalid", "{pruned}");
    let selection: Selection = bed.vault.owner(verbs::SELECT, &CampaignRef { campaign: made.campaign }, home());
    let child = selection.candidates.iter().find(|candidate| candidate.hash == woven.candidate.hash).expect("the woven candidate");
    assert_eq!((child.state, child.parents.clone()), (CandidateStateWord::Made, vec![made.candidate.hash, second.hash]));
}
