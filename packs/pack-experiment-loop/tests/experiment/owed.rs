//! What every pack owes, beside its gate.

use crate::set_up::*;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{kinds, verbs};
use core_pack_api::base::fingerprint::Id;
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

/// The copy of the tasks pack's ask forms in this crate has the bytes of the real pack: one request, one answer.
#[test]
fn the_copy_of_the_ask_forms_has_the_bytes_of_the_real_tasks_pack() {
    use pack_experiment_loop::tasks_forms as mine;
    use pack_tasks::forms as theirs;
    let who = Id::of(core_pack_api::base::fingerprint::Purpose::new("experiment.bytes_test"), &[b"an owner"]);
    let (what, id, then) = ("a question".to_string(), "candidate".to_string(), "record the pick".to_string());
    let my_ask = mine::AskArgs { task: None, spec: mine::AskSpec { what: what.clone(), options: vec![mine::AskOption { id: id.clone(), then: then.clone() }], rec: None, who: vec![who], need: 0, decide: Some(mine::Decide::First), until: None, default: mine::DefaultBranch::Hold, consult: false, about: None } };
    let their_ask = theirs::AskArgs { task: None, spec: theirs::AskSpec { what, options: vec![theirs::AskOption { id, then }], rec: None, who: vec![who], need: 0, decide: Some(theirs::Decide::First), until: None, default: theirs::DefaultBranch::Hold, consult: false, about: None } };
    assert_eq!(postcard::to_allocvec(&my_ask).unwrap(), postcard::to_allocvec(&their_ask).unwrap(), "the request of tasks.ask");
    let their_answer = theirs::Asked { ask: who, state: theirs::TaskState::Asked };
    let read: mine::Asked = postcard::from_bytes(&postcard::to_allocvec(&their_answer).unwrap()).expect("the answer of tasks.ask reads as the copy");
    assert_eq!((read.ask, read.state), (who, mine::TaskState::Asked));
    assert_eq!(mine::ASK, pack_tasks::verbs::ASK);
    // The keyed ask, as the pack sends it for a trade-off, and the whole answer: with a key and without one.
    for caller_key in [Some(mine::tradeoff_ask_key(who, who)), None] {
        let mine_keyed = mine::KeyedAskArgs { ask: my_ask.clone(), caller_key: caller_key.clone() };
        let theirs_keyed = theirs::KeyedAskArgs { ask: their_ask.clone(), caller_key };
        let sent = postcard::to_allocvec(&mine_keyed).unwrap();
        assert_eq!(sent, postcard::to_allocvec(&theirs_keyed).unwrap(), "the keyed request of tasks.ask");
        assert_eq!(postcard::from_bytes::<theirs::KeyedAskArgs>(&sent).expect("tasks.ask reads the keyed request"), theirs_keyed);
    }
    let their_keyed_answer = theirs::KeyedAsked { asked: their_answer, already_stood: true };
    let read: mine::KeyedAsked = postcard::from_bytes(&postcard::to_allocvec(&their_keyed_answer).unwrap()).expect("the whole answer of tasks.ask reads as the copy");
    assert_eq!((read.asked.ask, read.asked.state, read.already_stood), (who, mine::TaskState::Asked, true));
}
