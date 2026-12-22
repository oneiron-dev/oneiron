//! The sentences of the gate (the brief's section 6) and the four doors every pack owes, each as a
//! door through the base host, named as the sentence it proves.

use super::{create_task, fixtures, home, open, put_work, review, rows_in, tables_holding, vault_place};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_critic_review::forms::{
    Anchor, GetArgs, ListArgs, OutcomeArgs, OutcomeRecorded, OwnerVerdictArgs, ReviewSeen, ReviewsSeen, Scoring, TaskOutcome, TriageArgs, Triaged,
};
use pack_critic_review::{PACK, kinds, verbs, words};
use proofs_host::{decode, done, refused};

fn triage(vault: &mut proofs_host::Vault, review: Id) -> Triaged {
    vault.owner(verbs::TRIAGE_MAKE, &TriageArgs { review }, home())
}

fn get(vault: &mut proofs_host::Vault, review: Id) -> ReviewSeen {
    vault.owner(verbs::GET, &GetArgs { review }, home())
}

/// The children the dispatch stand-in keeps, by the id each spawn answered; the vault is opened again.
fn children(vault: &mut proofs_host::Vault) -> std::collections::BTreeSet<Id> {
    let keys = vault.stored_rows().into_iter().filter(|(key, _)| key.table == fixtures::CHILD).filter_map(|(key, _)| Id::from_stored(&key.key)).collect();
    vault.reopen();
    keys
}

#[test]
fn after_a_close_a_reopen_and_two_ticks_the_review_reads_the_same_and_no_child_starts_again() {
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
fn a_reviewed_task_that_reads_as_done_gives_one_outcome_row_through_the_feed_once_and_the_erase_of_the_result_takes_it() {
    use pack_tasks::forms::{FinishArgs, Moved, TaskRef};
    let mut vault = open();
    let task = create_task(&mut vault, "write the summary");
    let started = review(&mut vault, &RowKey::by_id(TABLE_ENTITY, task));
    let triaged = triage(&mut vault, started.review);
    // The real pack's own verbs settle the task: the Owner takes it and finishes it.
    let _: Moved = vault.owner(pack_tasks::verbs::TAKE, &TaskRef { task }, home());
    let _: Moved = vault.owner(pack_tasks::verbs::FINISH, &FinishArgs { task, attempt: None, result: "the summary is written".into(), behind: None, judged: None }, home());
    assert_eq!(rows_in(&mut vault, &kinds::OUTCOME), 0, "nothing before the feed is heard");
    vault.ticks(3);
    assert_eq!(rows_in(&mut vault, &kinds::OUTCOME), 1, "the heard result is one outcome");
    let seen = get(&mut vault, started.review);
    let outcome = &seen.outcomes[0].1;
    assert_eq!((outcome.triage, outcome.held), (triaged.triage, true));
    // The anchor carries what the result says (its state, who wrote it, against what it was judged), and the
    // holder's own finish scores none (old `critic/review/team_outcome.rs`).
    let finisher = vault.owner_person().0;
    assert!(
        matches!(outcome.anchor, Some(Anchor::TaskResult { task: named, outcome: TaskOutcome::Done, by, judged: None, .. }) if named == task && by == finisher),
        "{:?}",
        outcome.anchor
    );
    assert_eq!(outcome.scoring, Scoring::ScoresNone);
    vault.close();
    vault.reopen();
    vault.ticks(3);
    assert_eq!(rows_in(&mut vault, &kinds::OUTCOME), 1, "heard again, it is the row that stands");
    // The erase of the result alone is told, and the outcome it anchored goes with it.
    let result = vault.stored_rows().into_iter().map(|(key, _)| key).find(|key| key.table == pack_tasks::kinds::RESULT).expect("the result is stored");
    vault.reopen();
    vault.erase(&result, home());
    assert_eq!(rows_in(&mut vault, &kinds::OUTCOME), 0, "the outcome of an erased result is gone");
}

/// The form this pack reads a row of `tasks.result` in is the real pack's stored form, byte for byte.
#[test]
fn the_form_a_heard_result_is_read_in_is_the_tasks_packs_own_stored_form() {
    use core_pack_api::rows::store::Draft;
    use pack_critic_review::forms::{TaskJudged, TaskOutcome, TaskResultRow};
    use pack_tasks::forms::{Judged, Outcome, ResultRow};
    let id = |n: u8| Id::of(Purpose::new("critic.tests"), &[&[n]]);
    for (judged, behind) in [(false, None), (true, Some(id(4)))] {
        let theirs = ResultRow { task: id(1), attempt: Some(id(2)), outcome: Outcome::Failed, text: "words".into(), by: id(3), behind, judged: judged.then(|| Judged { brief_revision: 7, by: id(5) }) };
        let ours = TaskResultRow { task: id(1), attempt: Some(id(2)), outcome: TaskOutcome::Failed, text: "words".into(), by: id(3), behind, judged: judged.then(|| TaskJudged { brief_revision: 7, by: id(5) }) };
        let key = RowKey::by_id(pack_tasks::kinds::RESULT, id(6));
        let theirs = Draft::in_form(key.clone(), pack_tasks::kinds::RESULT, home(), &theirs).expect("it encodes").body;
        let ours = Draft::in_form(key, pack_tasks::kinds::RESULT, home(), &ours).expect("it encodes").body;
        assert_eq!(theirs, ours);
    }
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
    assert_eq!(refused(answer).word, core_pack_api::base::register::Name::new("grant.missing_power"), "no Grant at that place");
    // In his own place, with the power: nothing of the review.
    let answer = vault.call_as(&outsider.key, verbs::GET, &GetArgs { review: started.review }, elsewhere);
    assert_eq!(refused(answer).word, words::NO_SUCH_REVIEW);
    let listed: ReviewsSeen = decode(&done(vault.call_as(&outsider.key, verbs::LIST, &ListArgs::default(), elsewhere), &verbs::LIST).0);
    assert!(listed.reviews.is_empty());
    let of_the_work = ListArgs { subject: Some(work.clone()), count: 0 };
    let listed: ReviewsSeen = decode(&done(vault.call_as(&outsider.key, verbs::LIST, &of_the_work, elsewhere), &verbs::LIST).0);
    assert!(listed.reviews.is_empty(), "asked by the reviewed row, still nothing");
    // The Owner, at the row's place, lists the one review of that row and none of another row.
    let listed: ReviewsSeen = vault.owner(verbs::LIST, &of_the_work, home());
    assert_eq!(listed.reviews.iter().map(|listed| listed.review).collect::<Vec<_>>(), vec![started.review]);
    let other = put_work(&mut vault, "work nobody reviewed");
    let listed: ReviewsSeen = vault.owner(verbs::LIST, &ListArgs { subject: Some(other), count: 0 }, home());
    assert!(listed.reviews.is_empty());
    // One page has a ceiling in code, and its refusal names it.
    let refusal = refused(vault.owner_answer(verbs::LIST, &ListArgs { subject: None, count: 1_001 }, home()));
    assert_eq!(refusal.word, words::INPUT_TOO_LARGE);
    assert!(refusal.why.contains("1000"), "the refusal names the ceiling: {}", refusal.why);
}

#[test]
fn an_outcome_is_written_from_its_triage_and_the_erase_of_the_triage_takes_it_with_the_pack_switched_off() {
    // CRIT-DERIVED-SOURCE (landed with the core's page 14): the outcome names the triage it settles as a source the
    // same move writes from, so an erase of the triage alone takes the outcome with no body of ours.
    let mut vault = open();
    let work = put_work(&mut vault, "work whose triage will be erased");
    let started = review(&mut vault, &work);
    let triaged = triage(&mut vault, started.review);
    let settled = OutcomeArgs { review: started.review, triage: triaged.triage, held: false, anchor: Some(Anchor::World { reference: "world-reference-0002".into() }) };
    let _: OutcomeRecorded = vault.owner(verbs::OUTCOME_RECORD, &settled, home());
    assert_eq!(rows_in(&mut vault, &kinds::OUTCOME), 1, "the outcome is there before the erase");
    let triage_row = vault.stored_rows().into_iter().map(|(key, _)| key).find(|key| key.table == kinds::TRIAGE).expect("the triage is stored");
    vault.reopen();
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, vault_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&triage_row, home());
    assert_eq!(rows_in(&mut vault, &kinds::TRIAGE), 0, "the triage is erased");
    assert_eq!(rows_in(&mut vault, &kinds::OUTCOME), 0, "the outcome written from the triage went with it");
    let left = tables_holding(&mut vault, b"world-reference-0002");
    assert!(left.is_empty(), "no stored row of the vault keeps the outcome's reference: {left:?}");
    assert_eq!(rows_in(&mut vault, &kinds::REVIEW), 1, "the review, written from the reviewed row only, stands");
}
