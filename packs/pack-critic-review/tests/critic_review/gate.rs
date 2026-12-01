//! The sentences of the gate (the brief's section 6) and the four doors every pack owes, each as a
//! door through the base host, named as the sentence it proves.

use super::{fixtures, home, open, open_line, put_work, review, rows_in, run_review, tables_holding, vault_place};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_critic_review::forms::{
    Anchor, FindingArgs, GetArgs, ListArgs, OutcomeArgs, OutcomeRecorded, OwnerVerdictArgs, ReviewSeen, ReviewsSeen, Severity, TriageArgs, Triaged, Verdict, WeightSource,
};
use pack_critic_review::{PACK, kinds, verbs, words};
use proofs_host::{decode, done, refused};

fn triage(vault: &mut proofs_host::Vault, review: Id) -> Triaged {
    vault.owner(verbs::TRIAGE_MAKE, &TriageArgs { review }, home())
}

fn get(vault: &mut proofs_host::Vault, review: Id) -> ReviewSeen {
    vault.owner(verbs::GET, &GetArgs { review }, home())
}

#[test]
fn installed_and_used_with_no_step_by_hand_a_review_starts_one_child_for_each_critic_and_a_triage_names_equal_weights() {
    let mut vault = open();
    let work = put_work(&mut vault, "the finished work under review");
    let started = review(&mut vault, &work);
    assert_eq!(started.runs.len(), 3);
    assert_eq!(rows_in(&mut vault, &fixtures::CHILD), 3, "dispatch was asked once for each critic");
    let triaged = triage(&mut vault, started.review);
    assert_eq!(triaged.verdict, Verdict::Accept, "no finding yet: nothing to revise or discard");
    let seen = get(&mut vault, started.review);
    let weights = &seen.triages[0].1.weights;
    assert_eq!(weights.len(), 3);
    assert!(weights.iter().all(|w| w.weight == weights[0].weight && w.source == WeightSource::Equal), "outcome-attribution is not installed: {weights:?}");
    assert_eq!(seen.triages[0].1.work_type, None, "task-types is not installed: no type, and nothing fails");
}

#[test]
fn close_reopen_and_tick_give_the_same_review_once_and_no_child_starts_again() {
    let mut vault = open();
    let work = put_work(&mut vault, "work read again after a reopen");
    let started = review(&mut vault, &work);
    let before = get(&mut vault, started.review);
    vault.close();
    vault.reopen();
    vault.ticks(2);
    assert_eq!(get(&mut vault, started.review), before);
    assert_eq!(rows_in(&mut vault, &fixtures::CHILD), 3);
    assert_eq!(rows_in(&mut vault, &kinds::REVIEW), 1);
}

#[test]
fn outcome_record_with_no_anchor_is_refused_with_critic_no_anchor_and_with_an_owners_verdict_writes_one_outcome_row_a_member_being_refused_by_the_gate() {
    let mut vault = open();
    let task: Id = vault.owner(fixtures::CREATE, &"write the summary".to_string(), home());
    let subject = RowKey::by_id(TABLE_ENTITY, task);
    let started = review(&mut vault, &subject);
    let triaged = triage(&mut vault, started.review);
    let ask = |anchor| OutcomeArgs { review: started.review, triage: triaged.triage, held: true, anchor };

    let refusal = refused(vault.owner_answer(verbs::OUTCOME_RECORD, &ask(None), home()));
    assert_eq!(refusal.word, words::NO_ANCHOR);
    assert!(refusal.why.contains("critic.outcome.needs_anchor"), "the refusal names the key: {}", refusal.why);
    assert_eq!(rows_in(&mut vault, &kinds::OUTCOME), 0);

    // The Owner's verdict is the verb the Gate judged: a member of the place is refused by the Gate's word.
    let verdict = OwnerVerdictArgs { review: started.review, triage: triaged.triage, held: true };
    let member = vault.let_in("member", Some(home()));
    let refusal = refused(vault.call_as(&member.key, verbs::OUTCOME_OWNER_VERDICT, &verdict, home()));
    assert_eq!(refusal.word, core_pack_api::base::register::Name::new("grant.missing_power"), "{}", refusal.why);
    assert_eq!(rows_in(&mut vault, &kinds::OUTCOME), 0);
    // Naming the Owner's verdict in a field of `critic.outcome.record` proves nothing.
    assert_eq!(refused(vault.owner_answer(verbs::OUTCOME_RECORD, &ask(Some(Anchor::OwnerVerdict)), home())).word, words::INPUT_UNREADABLE);

    let first: OutcomeRecorded = vault.owner(verbs::OUTCOME_OWNER_VERDICT, &verdict, home());
    let again: OutcomeRecorded = vault.owner(verbs::OUTCOME_OWNER_VERDICT, &verdict, home());
    assert_eq!(first, again, "the same settlement asked again is the row that stands");
    assert!(first.anchored);
    assert_eq!(rows_in(&mut vault, &kinds::OUTCOME), 1);
    let seen = get(&mut vault, started.review);
    assert_eq!(seen.outcomes[0].1.anchor, Some(Anchor::OwnerVerdict));
    // A caller's naming of a task's result proves nothing: only the feed writes that anchor.
    let named = ask(Some(Anchor::TaskResult { task, result: task }));
    assert_eq!(refused(vault.owner_answer(verbs::OUTCOME_RECORD, &named, home())).word, words::INPUT_UNREADABLE);
    // The third part of the sentence (a task that reads as done gives one outcome row through the feed, once) is
    // NOT PASSED: see NOTES.md, need G2 (the entry that hears is not told of the fixture's `tasks.result` row).
}

#[test]
fn a_second_reader_with_no_grant_at_the_place_of_the_reviewed_row_gets_no_finding_no_triage_and_no_outcome_from_critic_get_or_critic_list() {
    let mut vault = open();
    let work = put_work(&mut vault, "work only the owner may read");
    let started = review(&mut vault, &work);
    let triaged = triage(&mut vault, started.review);
    let _: OutcomeRecorded = vault.owner(verbs::OUTCOME_OWNER_VERDICT, &OwnerVerdictArgs { review: started.review, triage: triaged.triage, held: true }, home());
    let elsewhere = core_pack_api::rows::scope::Place::whole_world(Id::of(Purpose::new("critic.tests"), &[b"elsewhere"]));
    let outsider = vault.let_in("outsider", Some(elsewhere));
    // In the reviewed row's place, with no Grant there.
    let answer = vault.call_as(&outsider.key, verbs::GET, &GetArgs { review: started.review }, home());
    assert!(matches!(answer, core_gate::CallAnswer::Refused { .. }), "no Grant at that place: {answer:?}");
    // In his own place, with the power: nothing of the review.
    let answer = vault.call_as(&outsider.key, verbs::GET, &GetArgs { review: started.review }, elsewhere);
    assert_eq!(refused(answer).word, words::NO_SUCH_REVIEW);
    let listed: ReviewsSeen = decode(&done(vault.call_as(&outsider.key, verbs::LIST, &ListArgs::default(), elsewhere), &verbs::LIST).0);
    assert!(listed.reviews.is_empty());
}

#[test]
fn erasing_the_reviewed_row_erases_its_findings_the_triage_made_from_them_and_the_outcome_of_that_triage() {
    let mut vault = open();
    let work = put_work(&mut vault, "work that will be erased");
    let started = review(&mut vault, &work);
    let triaged = triage(&mut vault, started.review);
    let _: OutcomeRecorded = vault.owner(verbs::OUTCOME_RECORD, &OutcomeArgs { review: started.review, triage: triaged.triage, held: false, anchor: Some(Anchor::World { reference: "world-reference-0001".into() }) }, home());
    let ours = [kinds::REVIEW, kinds::TRIAGE, kinds::OUTCOME];
    for table in &ours {
        assert_eq!(rows_in(&mut vault, table), 1, "{table} is there before the erase");
    }
    for words in [&b"world-reference-0001"[..], b"prompt-artifact-0001"] {
        assert!(!tables_holding(&mut vault, words).is_empty(), "{:?} sits in a stored row before the erase", String::from_utf8_lossy(words));
    }
    // With the pack switched off: the erase is the core's and needs no body of ours.
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, vault_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&work, home());
    for table in ours.iter().chain([&kinds::FINDING]) {
        assert_eq!(rows_in(&mut vault, table), 0, "{table} is gone with the reviewed row");
    }
    for words in [&b"world-reference-0001"[..], b"prompt-artifact-0001"] {
        let left = tables_holding(&mut vault, words);
        assert!(left.is_empty(), "no stored row of the vault keeps {:?}: {left:?}", String::from_utf8_lossy(words));
    }
}

#[test]
fn money_leaving_a_review_on_a_line_that_cannot_hold_the_quoted_maximum_is_refused_whole_and_no_critic_starts() {
    let mut vault = open();
    let work = put_work(&mut vault, "work reviewed on no line");
    let no_line = Id::of(Purpose::new("critic.tests"), &[b"a line that is not there"]);
    let answer = run_review(&mut vault, &work, no_line, 1_000);
    assert!(matches!(answer, core_gate::CallAnswer::Refused { .. }), "{answer:?}");
    assert_eq!(rows_in(&mut vault, &fixtures::CHILD), 0, "no critic started");
    assert_eq!(rows_in(&mut vault, &kinds::REVIEW), 0);
    let line = open_line(&mut vault);
    assert!(matches!(run_review(&mut vault, &work, line, 1_000), core_gate::CallAnswer::Done { .. }), "on a line the review goes");
}

#[test]
fn a_finding_from_anyone_but_a_critics_run_of_the_review_is_refused() {
    let mut vault = open();
    let work = put_work(&mut vault, "work no person may add findings to");
    let started = review(&mut vault, &work);
    let args = FindingArgs { review: started.review, flaw: None, verdict: Verdict::Discard, severity: Severity::High, hard_check_passed: None, out_of_scope: false, evidence: vec![], suggested_edit: None };
    assert_eq!(refused(vault.owner_answer(verbs::FINDING_ADD, &args, home())).word, words::NOT_A_CRITIC_HERE);
    assert_eq!(rows_in(&mut vault, &kinds::FINDING), 0);
}

#[test]
fn after_a_verdict_the_reviewed_row_is_still_there_and_reads_as_before() {
    let mut vault = open();
    let work = put_work(&mut vault, "work that a verdict leaves as it was");
    let before = vault.stored_rows().into_iter().find(|(key, _)| key == &work).expect("the work is stored");
    vault.reopen();
    let started = review(&mut vault, &work);
    let _ = triage(&mut vault, started.review);
    let after = vault.stored_rows().into_iter().find(|(key, _)| key == &work).expect("the work is still stored");
    assert_eq!(before.1.body, after.1.body);
}
