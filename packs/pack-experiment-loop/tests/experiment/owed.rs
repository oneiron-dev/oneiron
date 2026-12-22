//! What every pack owes, beside its gate.

use crate::set_up::*;
use pack_experiment_loop::forms::*;
use pack_experiment_loop::{kinds, verbs};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::store::RowKey;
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

/// The erase that reaches everything: the goal's erase takes the campaign written from it, with the body off.
#[test]
fn with_the_body_switched_off_an_erase_of_the_goal_takes_the_campaign_its_candidates_and_its_verdicts() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    let _: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    assert_eq!((bed.rows_in(&kinds::CAMPAIGN), bed.rows_in(&kinds::CANDIDATE), bed.rows_in(&kinds::VERDICT)), (1, 1, 1));
    switch_the_loop(&mut bed.vault, false);
    let goal = bed.goal.clone();
    bed.vault.erase(&goal, home());
    assert_eq!((bed.rows_in(&kinds::CAMPAIGN), bed.rows_in(&kinds::CANDIDATE), bed.rows_in(&kinds::VERDICT)), (0, 0, 0), "the goal's erase reached the campaign and what goes with it");
}

/// Proposed test RLE-003 of the brief's added designs, where the mechanism exists: a case is never scored for a
/// verdict on the cohort its candidate was measured and selected on, and a measure never runs on sealed cases.
#[test]
fn a_case_is_never_scored_for_a_verdict_on_the_cohort_that_selected_its_candidate_and_a_measure_never_runs_on_sealed_cases() {
    let mut bed = bed();
    let made = bed.ready_candidate("a change");
    let on_development = ScoreArgs { candidate: made.candidate, cohort: made.development };
    let exposing = refused(bed.vault.owner_answer(verbs::EXPOSE, &on_development, home()));
    assert_eq!(exposing.word.as_str(), "experiment.cohort_not_in_state", "{exposing}");
    let confirming = refused(bed.vault.owner_answer(verbs::CONFIRM, &on_development, home()));
    assert_eq!(confirming.word.as_str(), "experiment.no_exposure", "{confirming}");
    let measuring = refused(bed.vault.owner_answer(verbs::MEASURE, &made.serving(), home()));
    assert_eq!(measuring.word.as_str(), "experiment.cohort_not_in_state", "{measuring}");
    assert_eq!(bed.runs(&made.candidate.hash, &made.sealed_cases[0]), 0, "no sealed case was run by the refused measure");
    assert_eq!(bed.rows_in(&kinds::VERDICT), 0);
}

/// What the target protects is no target: the filler refuses, and the loop passes its word on and keeps no row.
#[test]
fn a_fork_the_targets_filler_refuses_is_refused_with_the_fillers_word_and_leaves_no_candidate() {
    let mut bed = bed();
    let campaign = bed.open();
    let protected = refused(bed.vault.call_as(&bed.writer.key.clone(), verbs::FORK, &ForkArgs { campaign, parent: INCUMBENT, change: Some(change_row("the protected part")) }, home()));
    assert_eq!(protected.word.as_str(), "bench.protected", "{protected}");
    // A candidate with the incumbent's bytes is no candidate; nor is a parent the campaign does not hold.
    let same = refused(bed.vault.call_as(&bed.writer.key.clone(), verbs::FORK, &ForkArgs { campaign, parent: INCUMBENT, change: None }, home()));
    assert_eq!(same.word.as_str(), "experiment.candidate_not_new", "{same}");
    let orphan = refused(bed.vault.call_as(&bed.writer.key.clone(), verbs::FORK, &ForkArgs { campaign, parent: [9; 32], change: None }, home()));
    assert_eq!(orphan.word.as_str(), "experiment.no_such_parent", "{orphan}");
    assert_eq!(bed.rows_in(&kinds::CANDIDATE), 0);
}

/// A campaign under the asking policy a new vault starts with. Wren's fork is held there by the Owner's row about her
/// work and he says yes to it; he cuts the cohorts, measures and readies; then the job is fired once.
pub(crate) fn a_ready_candidate_the_job_was_fired_for(bed: &mut Bed) -> (CandidateRef, Id, Vec<RowKey>) {
    few_families_suffice(bed, 2);
    let campaign = bed.open();
    let fork = ForkArgs { campaign, parent: INCUMBENT, change: Some(change_row("a change")) };
    let held = held_fork_naming_the_campaign(bed, &fork);
    let waits = matches!(held, core_gate::types::CallAnswer::Held { .. });
    assert!(waits, "the writer's fork asks by the Owner's row: {held:?}");
    bed.vault.confirm_the_one_open_ask();
    assert_eq!((bed.vault.open_asks().len(), bed.rows_in(&kinds::CANDIDATE)), (0, 1), "one yes covered the fork and the make it is bound with: the call named the campaign's row");
    let candidate = CandidateRef { campaign, hash: made_hash(&[INCUMBENT], &fork.change) };
    let (development, shown_cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    let (held_out, sealed_cases) = bed.cohort(CasePurpose::HeldOut, "held", 2);
    bed.passes(candidate.hash, &shown_cases);
    bed.passes(candidate.hash, &sealed_cases);
    bed.measured_and_ready(candidate, development);
    bed.vault.tick_after(HOUR_MS);
    (candidate, held_out, sealed_cases)
}

/// The asking policy a new vault starts with (the brief's need G10): the job's exposure is one-way, so it waits for
/// the Owner's yes, and his yes runs the exposure alone. The confirm of the next firing then waits once for each
/// run of a filler whose entry names no undo (two cases, two versions: four), and writes the verdict after the last.
#[test]
fn under_the_default_asking_policy_the_jobs_exposure_and_each_run_of_a_filler_that_names_no_undo_wait_for_the_owners_yes_and_the_verdict_follows_the_last() {
    let mut bed = bed_asking(true);
    let (candidate, held_out, sealed_cases) = a_ready_candidate_the_job_was_fired_for(&mut bed);
    assert_eq!((bed.vault.open_asks().len(), bed.rows_in(&kinds::EXPOSURE), bed.cohort_shown(held_out).state.servings), (1, 0, 0), "the exposure waits for one yes; nothing is served");
    bed.vault.confirm_the_one_open_ask();
    assert_eq!((bed.rows_in(&kinds::EXPOSURE), bed.runs(&candidate.hash, &sealed_cases[0]), bed.verdicts(candidate).len()), (1, 0, 0), "his yes ran the exposure alone: no case was read");
    bed.vault.tick_after(HOUR_MS);
    let mut yeses = 0;
    while bed.vault.open_asks().len() == 1 && yeses < 8 {
        assert!(bed.verdicts(candidate).is_empty(), "no verdict while a run waits");
        bed.vault.confirm_the_one_open_ask();
        yeses += 1;
    }
    assert_eq!((yeses, bed.vault.open_asks().len()), (4, 0), "one yes for each run of the filler");
    assert_eq!(bed.verdicts(candidate).iter().map(|verdict| verdict.word).collect::<Vec<_>>(), vec![VerdictWord::Better]);
    bed.vault.tick_after(HOUR_MS);
    assert_eq!((bed.rows_in(&kinds::VERDICT), bed.vault.open_asks().len()), (1, 0), "a later firing asks nothing more and writes no second verdict");
}

/// The held exposure names the rows its request is made from (`ActInput::binds`: the campaign, the candidate, the
/// cohort), so the yes covers them as they stood at the ask. A candidate measured again between the ask and the
/// yes is still ready, and the body alone would expose it: under that yes it is not exposed. The next firing asks
/// again.
#[test]
fn a_candidate_that_changed_between_the_jobs_ask_and_the_owners_yes_is_not_exposed_under_that_yes_and_the_pack_asks_again() {
    let mut bed = bed_asking(true);
    let (candidate, held_out, _) = a_ready_candidate_the_job_was_fired_for(&mut bed);
    assert_eq!(bed.vault.open_asks().len(), 1);
    let development = bed.cohort(CasePurpose::Development, "dev again", 1).0;
    let again: Measured = bed.vault.owner(verbs::MEASURE, &ScoreArgs { candidate, cohort: development }, home());
    assert_eq!(again.state, CandidateStateWord::Ready, "the candidate is still ready: only its row changed");
    let (_, refusals) = bed.vault.confirm_every_open_ask();
    assert!(refusals.is_empty(), "{refusals:?}");
    assert_eq!((bed.rows_in(&kinds::EXPOSURE), bed.cohort_shown(held_out).state.servings), (0, 0), "the changed candidate was not exposed under the yes");
    // The candidate changed, so the pack asks again (at once, when it hears the change; at the latest when it fires).
    bed.vault.tick_after(HOUR_MS);
    assert_eq!((bed.vault.open_asks().len(), bed.rows_in(&kinds::EXPOSURE)), (1, 0), "the pack asks again for the candidate as it stands now");
}

/// A later act voids one verdict and the row stays; the candidate is then served on a fresh cohort.
#[test]
fn a_voided_verdict_stays_as_a_row_and_the_candidate_is_served_again_on_a_fresh_cohort() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    let first: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    let of = VerdictRef { campaign: made.campaign, verdict: first.verdict };
    owner_confirming(&mut bed.vault, verbs::VERDICT_VOID, &of, home());
    let twice = refused(bed.vault.owner_answer(verbs::VERDICT_VOID, &of, home()));
    assert_eq!(twice.word.as_str(), "experiment.verdict_already_void", "{twice}");
    // A confirm said again for the same candidate and cohort answers the verdict that stands there: no second row.
    let again: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    assert_eq!((again.verdict, bed.rows_in(&kinds::VERDICT)), (first.verdict, 1));
    bed.vault.tick_after(1_000);
    let (fresh, fresh_cases) = bed.cohort(CasePurpose::HeldOut, "fresh", 2);
    bed.passes(made.candidate.hash, &fresh_cases);
    bed.vault.tick_after(HOUR_MS);
    let verdicts = bed.verdicts(made.candidate);
    assert_eq!(verdicts.iter().map(|verdict| (verdict.cohort, verdict.voided)).collect::<Vec<_>>(), vec![(made.held_out, true), (fresh, false)]);
}

/// The rules of a cut kept from the old cohort file: the purpose is given to a whole family of sources first; a thing
/// keeps one reference cohort; a cohort that served nothing is not retired; one cut takes at most the key's count.
#[test]
fn a_family_of_sources_has_one_purpose_and_a_thing_one_reference_cohort_and_an_empty_cut_an_unserved_retirement_and_a_cut_over_the_authoring_count_are_refused() {
    let mut bed = bed();
    let family = core_pack_api::base::fingerprint::Id::of(core_pack_api::base::fingerprint::Purpose::new("experiment.family_test"), &[b"one conversation"]);
    let (first, second) = (note(&mut bed.vault, "a task of the family", home()), note(&mut bed.vault, "another task of the family", home()));
    let cut = |source: &core_pack_api::rows::store::RowKey, purpose| AuthorArgs { thing: bed.thing.clone(), purpose, cases: vec![CaseDraft { source: source.clone(), family, label: None }] };
    let (held_out, as_development, more_held_out) = (cut(&first, CasePurpose::HeldOut), cut(&second, CasePurpose::Development), cut(&second, CasePurpose::HeldOut));
    let _: CohortState = bed.vault.owner(verbs::CASES_AUTHOR, &held_out, home());
    let refusal = refused(bed.vault.owner_answer(verbs::CASES_AUTHOR, &as_development, home()));
    assert_eq!(refusal.word.as_str(), "experiment.family_has_another_purpose", "{refusal}");
    // A family is cut once, whole: a later cut does not add to it.
    let added = refused(bed.vault.owner_answer(verbs::CASES_AUTHOR, &more_held_out, home()));
    assert_eq!(added.word.as_str(), "experiment.family_already_cut", "{added}");
    // A cut names at least one case; a thing keeps one reference cohort; a cohort that served nothing is not retired.
    let empty = refused(bed.vault.owner_answer(verbs::CASES_AUTHOR, &AuthorArgs { cases: Vec::new(), ..more_held_out.clone() }, home()));
    assert_eq!(empty.word.as_str(), "experiment.no_case_to_cut", "{empty}");
    let (_, _) = bed.cohort(CasePurpose::Reference, "reference", 1);
    let third = note(&mut bed.vault, "a task for a second reference", home());
    let second_reference = AuthorArgs { thing: bed.thing.clone(), purpose: CasePurpose::Reference, cases: vec![CaseDraft { source: third, family: Id::of(core_pack_api::base::fingerprint::Purpose::new("experiment.family_test"), &[b"another family"]), label: None }] };
    let twice = refused(bed.vault.owner_answer(verbs::CASES_AUTHOR, &second_reference, home()));
    assert_eq!(twice.word.as_str(), "experiment.reference_already_cut", "{twice}");
    let (unserved, _) = bed.cohort(CasePurpose::HeldOut, "unserved", 1);
    let unserved_retired = refused(bed.vault.owner_answer(verbs::CASES_RETIRE, &CohortRef { cohort: unserved }, home()));
    assert_eq!(unserved_retired.word.as_str(), "experiment.cohort_not_in_state", "{unserved_retired}");
    owner_sets(&mut bed.vault, pack_experiment_loop::keys::CASES_AUTHORING_MAX_CANDIDATES, 1);
    let two = AuthorArgs { cases: [more_held_out.cases.clone(), held_out.cases.clone()].concat(), ..more_held_out };
    let too_many = refused(bed.vault.owner_answer(verbs::CASES_AUTHOR, &two, home()));
    assert_eq!(too_many.word.as_str(), "experiment.too_many_cases", "{too_many}");
    assert!(too_many.why.contains("experiment.cases.authoring_max_candidates"), "the refusal names the key: {too_many}");
}

/// A close ends a campaign; an open that names it takes the work up again; a prune is taken back by `ready`.
#[test]
fn a_closed_campaign_takes_no_fork_and_an_open_that_names_it_is_a_new_campaign_and_ready_takes_a_prune_back() {
    let mut bed = bed();
    let campaign = bed.open();
    let candidate = bed.fork(campaign, INCUMBENT, "a change");
    // A prune of a candidate that was never measured is taken back to what it was: made.
    let _: CandidateState = bed.vault.owner(verbs::PRUNE, &CandidateMark { candidate, reason: MarkReason::Withdrawn }, home());
    let back: CandidateState = bed.vault.owner(verbs::READY, &candidate, home());
    assert_eq!(back.state, CandidateStateWord::Made);
    let not_measured = refused(bed.vault.owner_answer(verbs::READY, &candidate, home()));
    assert_eq!(not_measured.word.as_str(), "experiment.candidate_not_in_state", "{not_measured}");
    let closed: CampaignState = bed.vault.owner(verbs::CLOSE, &CampaignRef { campaign }, home());
    assert_eq!(closed.state, CampaignStateWord::Closed);
    let fork = ForkArgs { campaign, parent: INCUMBENT, change: Some(change_row("too late")) };
    let refusal = refused(bed.vault.call_as(&bed.writer.key.clone(), verbs::FORK, &fork, home()));
    assert_eq!(refusal.word.as_str(), "experiment.campaign_closed", "{refusal}");
    let same_again = refused(bed.vault.owner_answer(verbs::OPEN, &bed.open_args(quality(), None), home()));
    assert_eq!(same_again.word.as_str(), "experiment.campaign_closed", "{same_again}");
    let reopened: CampaignState = bed.vault.owner(verbs::OPEN, &OpenArgs { replaces: Some(campaign), ..bed.open_args(quality(), None) }, home());
    assert!(reopened.campaign != campaign && reopened.state == CampaignStateWord::Running);
    // A goal with no primary axis, and an axis from a filler with no filler named, are refused.
    let no_primary = vec![GoalAxis { name: SPEED.into(), kind: AxisKind::Cost, from: AxisFrom::Run }];
    let from_nobody = vec![GoalAxis { name: QUALITY.into(), kind: AxisKind::Primary, from: AxisFrom::Filler }];
    for axes in [no_primary, from_nobody] {
        let invalid = refused(bed.vault.owner_answer(verbs::OPEN, &bed.open_args(axes, None), home()));
        assert_eq!(invalid.word.as_str(), "experiment.goal_axes_invalid", "{invalid}");
    }
}

/// The blind side of the held-out cases: a cohort never serves a candidate whose writer cut it. She chose its
/// cases, its purpose and its labels; the Owner's exposure on it is refused and the job passes it over.
#[test]
fn a_cohort_cut_by_a_candidates_writer_never_serves_that_candidate_and_the_job_serves_it_on_another() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let campaign = bed.open();
    let candidate = bed.fork(campaign, INCUMBENT, "a change");
    let (development, shown_cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    bed.passes(candidate.hash, &shown_cases);
    bed.measured_and_ready(candidate, development);
    let (hers, her_cases) = bed.cohort_cut_by(true, CasePurpose::HeldOut, "hers", 2);
    bed.passes(candidate.hash, &her_cases);
    let refusal = refused(bed.vault.owner_answer(verbs::EXPOSE, &ScoreArgs { candidate, cohort: hers }, home()));
    assert_eq!(refusal.word.as_str(), "experiment.writer_may_not_score", "{refusal}");
    bed.vault.tick_after(HOUR_MS);
    assert_eq!((bed.rows_in(&kinds::EXPOSURE), bed.rows_in(&kinds::VERDICT)), (0, 0), "the job did not serve her candidate on her cohort");
    // An older cohort of the Owner's would do; here he cuts one, and the next firing serves the candidate on it.
    let (his, his_cases) = bed.cohort(CasePurpose::HeldOut, "his", 2);
    bed.passes(candidate.hash, &his_cases);
    bed.vault.tick_after(HOUR_MS);
    assert_eq!(bed.verdicts(candidate).iter().map(|verdict| (verdict.cohort, verdict.word)).collect::<Vec<_>>(), vec![(his, VerdictWord::Better)]);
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

/// The trade-off is the pack's own act: the job's firing after a verdict "trade-off" asks the Owners, once.
#[test]
fn the_job_takes_a_verdict_tradeoff_with_no_pick_to_the_ladder_and_the_owners_are_asked_once() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let axes = vec![GoalAxis { name: QUALITY.into(), kind: AxisKind::Primary, from: AxisFrom::Cases }, GoalAxis { name: SPEED.into(), kind: AxisKind::Cost, from: AxisFrom::Run }];
    let opened: CampaignState = bed.vault.owner(verbs::OPEN, &bed.open_args(axes, None), home());
    let candidate = bed.fork(opened.campaign, INCUMBENT, "slower and better");
    let (development, shown_cases) = bed.cohort(CasePurpose::Development, "dev", 2);
    let (held_out, sealed_cases) = bed.cohort(CasePurpose::HeldOut, "held", 2);
    let every_case = [shown_cases, sealed_cases].concat();
    bed.teaches(INCUMBENT, &every_case, false, 800_000);
    bed.teaches(candidate.hash, &every_case, true, 600_000);
    bed.measured_and_ready(candidate, development);
    // The job exposes, confirms (a trade-off) and takes it to the ladder: the verdict names the ask it made. A
    // later firing makes no second ask, and the Owner's own call of the trade-off answers the same one.
    bed.vault.tick_after(HOUR_MS);
    bed.vault.tick_after(HOUR_MS);
    let [verdict] = bed.verdicts(candidate).try_into().expect("one verdict");
    assert_eq!((verdict.word, verdict.cohort), (VerdictWord::Tradeoff, held_out));
    let ask = verdict.asked.expect("the job asked the Owners");
    bed.vault.tick_after(HOUR_MS);
    assert_eq!(bed.verdicts(candidate)[0].asked, Some(ask), "a later firing asks nothing more");
    let settled: TradeoffSettled = bed.vault.owner(verbs::TRADEOFF, &VerdictRef { campaign: opened.campaign, verdict: verdict.verdict }, home());
    assert_eq!(settled, TradeoffSettled::Asked { ask }, "the ask the job made stands");
}

/// A step of the job that waits for the Owner's yes is asked once: later firings open no second ask for it while
/// the candidate stands as it is, for the exposure and for the confirm alike.
#[test]
fn under_the_default_asking_policy_later_firings_open_no_second_ask_for_a_step_that_waits() {
    let mut bed = bed_asking(true);
    let (candidate, _, _) = a_ready_candidate_the_job_was_fired_for(&mut bed);
    let asks_after_a_firing = |bed: &mut Bed| {
        bed.vault.tick_after(HOUR_MS);
        bed.vault.open_asks().len()
    };
    assert_eq!((bed.vault.open_asks().len(), asks_after_a_firing(&mut bed), asks_after_a_firing(&mut bed)), (1, 1, 1), "one ask for the exposure, whatever fires");
    bed.vault.confirm_the_one_open_ask();
    assert_eq!((asks_after_a_firing(&mut bed), asks_after_a_firing(&mut bed)), (1, 1), "one ask for the confirm's first run, whatever fires");
    assert_eq!((bed.rows_in(&kinds::EXPOSURE), bed.rows_in(&kinds::VERDICT)), (1, 0));
    for _ in 0..4 {
        bed.vault.confirm_the_one_open_ask();
    }
    assert_eq!((bed.verdicts(candidate).len(), bed.vault.open_asks().len()), (1, 0), "the held confirm ran to its verdict under the four yeses");
}

/// The job on its period, and sooner on what it hears: a candidate a person marked ready is served at the next
/// tick, an hour before the job's period.
#[test]
fn a_candidate_heard_ready_is_served_at_the_next_tick_without_waiting_for_the_jobs_period() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);
    let made = bed.ready_candidate("a change");
    bed.vault.tick_after(1_000);
    assert_eq!(bed.verdicts(made.candidate).iter().map(|verdict| (verdict.cohort, verdict.word)).collect::<Vec<_>>(), vec![(made.held_out, VerdictWord::Better)]);
}

/// The near-copy audit every cut commits with: it flags a pair for review, changes no membership, keeps counts and
/// refs and no text, lists a pair with a sealed case to nobody, and a flag goes with either source.
#[test]
fn a_cut_commits_with_its_near_copy_audit_which_flags_pairs_for_review_changes_no_membership_and_lists_no_pair_with_a_sealed_case() {
    let mut bed = bed();
    let family = |tag: &[u8]| Id::of(core_pack_api::base::fingerprint::Purpose::new("experiment.audit_test"), &[tag]);
    let case = |source: &RowKey, tag: &[u8]| CaseDraft { source: source.clone(), family: family(tag), label: None };
    let cut = |bed: &mut Bed, purpose, cases: Vec<CaseDraft>| -> CohortState { bed.vault.owner(verbs::CASES_AUTHOR, &AuthorArgs { thing: bed.thing.clone(), purpose, cases }, home()) };
    const SHOWN: &str = "summarise the meeting notes of the roadmap review for the whole team today";
    let shown = note(&mut bed.vault, SHOWN, home());
    let unrelated = note(&mut bed.vault, "translate this short poem about the sea into plain modern english", home());
    let nearly = note(&mut bed.vault, "summarise the meeting notes of the roadmap review for the whole team now", home());
    let other = note(&mut bed.vault, "write a polite reply that declines the invitation to the dinner", home());
    let development = cut(&mut bed, CasePurpose::Development, vec![case(&shown, b"a"), case(&unrelated, b"b")]);
    let held_out = cut(&mut bed, CasePurpose::HeldOut, vec![case(&nearly, b"c"), case(&other, b"d")]);
    // Each of the two near texts has nine shingles of five tokens and eight are shared: 8 of 10, at the threshold.
    assert_eq!(held_out.cases, 2, "a flag changes no membership");
    let sealed = bed.cohort_shown(held_out.cohort);
    let audit_of = |bed: &mut Bed, cohort| -> CutAuditShown { bed.vault.owner(verbs::CASES_AUDIT, &CohortRef { cohort }, home()) };
    assert_eq!(audit_of(&mut bed, held_out.cohort).audit, CutAudit { comparisons: 4, flagged: 1, gaps: 0, shingle_size: 5, threshold_per_mille: 800 });
    assert!(sealed.flags.is_empty() && sealed.cases.is_empty(), "of a held-out cohort the state is shown, no pair and no case");
    assert_eq!(audit_of(&mut bed, development.cohort).audit.comparisons, 0, "the first cut had no case of another purpose to meet");
    // A later development cut meets the held-out case: flagged and counted, and the pair is listed to nobody.
    let again = note(&mut bed.vault, SHOWN, home());
    let later = cut(&mut bed, CasePurpose::Development, vec![case(&again, b"e")]);
    let listed = bed.cohort_shown(later.cohort);
    assert_eq!((listed.audit.flagged, listed.flags.len(), listed.cases.len()), (0, 0, 1), "a pair with a sealed case is listed to no reader of the cohort, and not counted for one");
    let assessed: CutAuditShown = bed.vault.owner(verbs::CASES_AUDIT, &CohortRef { cohort: later.cohort }, home());
    assert_eq!((assessed.audit.flagged, assessed.flags.len()), (1, 1), "the assessor's read counts and lists it");
    // No row of the pack's holds a word of a case; a flag goes with the erase of either source.
    assert_eq!((tables_of_the_pack_holding(&mut bed.vault, b"roadmap review"), bed.rows_in(&kinds::FLAG)), (Vec::<String>::new(), 2));
    switch_the_loop(&mut bed.vault, false);
    bed.vault.erase(&nearly, home());
    assert_eq!((bed.rows_in(&kinds::FLAG), tables_of_the_pack_holding(&mut bed.vault, &nearly.key)), (0, Vec::<String>::new()), "both flags named the erased source and went with it");
}
