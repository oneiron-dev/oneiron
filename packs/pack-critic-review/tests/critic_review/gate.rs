//! The sentences of the gate (the brief's section 6) and the four doors every pack owes, each as a
//! door through the base host, named as the sentence it proves.

use super::{create_task, fixtures, home, open, open_line, put_work, review, rows_in, run_review, run_review_of, tables_holding, three_critics, vault_place};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use pack_critic_review::forms::{
    Anchor, FindingArgs, GetArgs, ListArgs, OutcomeArgs, OutcomeRecorded, OwnerVerdictArgs, ReviewSeen, ReviewStarted, ReviewsSeen, Scoring, Severity, TaskOutcome, TriageArgs, Triaged,
    Verdict, WeightSource,
};
use pack_critic_review::{PACK, kinds, receipts, verbs, words};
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
fn installed_and_used_with_no_step_by_hand_a_review_starts_one_child_for_each_critic_and_a_triage_names_equal_weights() {
    let mut vault = open();
    let work = put_work(&mut vault, "the finished work under review");
    let started = review(&mut vault, &work);
    assert_eq!(started.runs.len(), 3);
    assert_eq!(rows_in(&mut vault, &fixtures::CHILD), 3, "dispatch was asked once for each critic");
    // The review keeps the child each spawn answered, and no id of its own making.
    assert_eq!(children(&mut vault), started.runs.iter().copied().collect(), "the runs are the children dispatch answered");
    assert_eq!(get(&mut vault, started.review).body.runs, started.runs.iter().copied().map(Some).collect::<Vec<_>>());
    let triaged = triage(&mut vault, started.review);
    assert_eq!(triaged.verdict, Verdict::Accept, "no finding yet: nothing to revise or discard");
    let seen = get(&mut vault, started.review);
    let weights = &seen.triages[0].1.weights;
    assert_eq!(weights.len(), 3);
    assert!(weights.iter().all(|w| w.weight == weights[0].weight && w.source == WeightSource::Equal), "outcome-attribution is not installed: {weights:?}");
    assert_eq!(seen.triages[0].1.work_type, None, "task-types is not installed: no type, and nothing fails");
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
fn outcome_record_with_no_anchor_is_refused_with_critic_no_anchor_and_with_an_owners_verdict_writes_one_outcome_row_a_member_being_refused_by_the_gate() {
    let mut vault = open();
    let task = create_task(&mut vault, "write the summary");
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
    // A person who holds the power by a Grant of the Owner's is no Owner: the old rule's "an active human owner".
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[verbs::OUTCOME_OWNER_VERDICT], core_grant::Reach::At(home()));
    let answer = vault.call_as(&member.key, verbs::OUTCOME_OWNER_VERDICT, &verdict, home());
    let refusals = match answer {
        core_gate::CallAnswer::Refused { .. } => vec![refused(answer)],
        _ => vault.confirm_every_open_ask().1,
    };
    assert!(refusals.iter().any(|refusal| refusal.word == words::NOT_THE_OWNER), "{refusals:?}");
    assert_eq!(rows_in(&mut vault, &kinds::OUTCOME), 0);
    // Naming the Owner's verdict in a field of `critic.outcome.record` proves nothing.
    let owner = vault.owner_person().0;
    assert_eq!(refused(vault.owner_answer(verbs::OUTCOME_RECORD, &ask(Some(Anchor::OwnerVerdict { by: owner })), home())).word, words::INPUT_UNREADABLE);
    // A held-out run or an audit named by an id that is no row at hand anchors nothing.
    let made_up = RowKey::by_id(core_pack_api::rows::memory::TABLE_RECORD, Id::of(Purpose::new("critic.tests"), &[b"no such row"]));
    for anchor in [Anchor::HeldOutRun { run: made_up.clone() }, Anchor::Audit { audit: made_up.clone() }, Anchor::Audit { audit: RowKey::by_id(kinds::REVIEW, started.review) }] {
        assert_eq!(refused(vault.owner_answer(verbs::OUTCOME_RECORD, &ask(Some(anchor)), home())).word, words::NO_SUCH_ANCHOR);
    }
    assert_eq!(rows_in(&mut vault, &kinds::OUTCOME), 0);
    // An agent that holds the power by a Grant of the Owner's gives no verdict called the Owner's.
    let agent = vault.let_in_agent("Scout", Some(home()));
    vault.give(core_pack_api::decls::grant::Holder::person(agent.person), None, &[verbs::OUTCOME_OWNER_VERDICT], core_grant::Reach::At(home()));
    let answer = vault.call_signed(&agent.key, verbs::OUTCOME_OWNER_VERDICT, &verdict, home());
    let refusals = match answer {
        core_gate::CallAnswer::Refused { .. } => vec![refused(answer)],
        _ => vault.confirm_every_open_ask().1,
    };
    assert!(refusals.iter().any(|refusal| refusal.word == words::NOT_A_PERSON), "{refusals:?}");
    assert_eq!(rows_in(&mut vault, &kinds::OUTCOME), 0);

    let (first, receipt) = done(vault.owner_answer(verbs::OUTCOME_OWNER_VERDICT, &verdict, home()), &verbs::OUTCOME_OWNER_VERDICT);
    assert_eq!(receipt.word, Some(receipts::ANCHORED));
    let first: OutcomeRecorded = decode(&first);
    assert_eq!(done(vault.owner_answer(verbs::TRIAGE_MAKE, &TriageArgs { review: started.review }, home()), &verbs::TRIAGE_MAKE).1.word, Some(receipts::TRIAGED));
    let again: OutcomeRecorded = vault.owner(verbs::OUTCOME_OWNER_VERDICT, &verdict, home());
    assert_eq!(first, again, "the same settlement asked again is the row that stands");
    assert!(first.anchored);
    assert_eq!(rows_in(&mut vault, &kinds::OUTCOME), 1);
    let seen = get(&mut vault, started.review);
    assert_eq!(seen.outcomes[0].1.anchor, Some(Anchor::OwnerVerdict { by: owner }), "the anchor names the person who gave it");
    assert_eq!(seen.outcomes[0].1.scoring, Scoring::Scores, "the Owner's verdict scores");
    // A row of Memory's at hand anchors an audit only as the caller's statement: it proves nothing of its kind and
    // scores none.
    let audit = put_work(&mut vault, "the audit of the summary");
    let audited: OutcomeRecorded = vault.owner(verbs::OUTCOME_RECORD, &ask(Some(Anchor::Audit { audit })), home());
    assert!(audited.anchored);
    let stated = get(&mut vault, started.review).outcomes.into_iter().find(|(id, _)| id == &audited.outcome).expect("the audit's outcome is stored").1;
    assert_eq!((stated.scoring, stated.by), (Scoring::StatedScoresNone, owner), "stated by the caller, scoring none");
    // A caller's naming of a task's result proves nothing: only the feed writes that anchor.
    let named = ask(Some(Anchor::TaskResult { task, result: task, outcome: TaskOutcome::Done, by: owner, judged: None }));
    assert_eq!(refused(vault.owner_answer(verbs::OUTCOME_RECORD, &named, home())).word, words::INPUT_UNREADABLE);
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
fn erasing_the_reviewed_row_erases_the_review_the_triage_made_in_it_and_the_outcome_of_that_triage() {
    // The first clause of the sentence ("erases its findings") is NOT proved here: no finding can exist in a test
    // until a critic's run is an actor (the pack agent-dispatch). A scan of rows that never held one proves nothing.
    let mut vault = open();
    let work = put_work(&mut vault, "work that will be erased");
    let started = review(&mut vault, &work);
    let triaged = triage(&mut vault, started.review);
    let _: OutcomeRecorded = vault.owner(verbs::OUTCOME_RECORD, &OutcomeArgs { review: started.review, triage: triaged.triage, held: false, anchor: Some(Anchor::World { reference: "world-reference-0001".into() }) }, home());
    let ours = [kinds::REVIEW, kinds::REVIEW_OF, kinds::TRIAGE, kinds::OUTCOME];
    for table in &ours {
        assert_eq!(rows_in(&mut vault, table), 1, "{table} is there before the erase");
    }
    for words in [&b"world-reference-0001"[..], b"prompt-artifact-0001"] {
        assert!(!tables_holding(&mut vault, words).is_empty(), "{:?} sits in a stored row before the erase", String::from_utf8_lossy(words));
    }
    // With the pack switched off: the erase is the core's and needs no body of ours.
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, vault_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&work, home());
    for table in &ours {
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
    let work = put_work(&mut vault, "work reviewed on a line with too little room");
    let owner = vault.owner_person();
    let unit = || proofs_host::Unit::new(proofs_host::UnitClass::Credit, pack_critic_review::others::UNIT_MICRO_USD);
    // The Owner's line with room for 999: the quoted maximum of 1,000 does not fit.
    let narrow = vault.open_line_with_cap(owner, unit(), home(), 999);
    let refusal = refused(run_review(&mut vault, &work, narrow.0, 1_000));
    assert_eq!(refusal.word, core_line::words::OVER_CAP, "{}", refusal.why);
    assert_eq!(rows_in(&mut vault, &fixtures::CHILD), 0, "no critic started");
    assert_eq!(rows_in(&mut vault, &kinds::REVIEW), 0);
    assert_eq!(holds_on(&mut vault, narrow.0), Vec::<u64>::new(), "nothing is held on the line that refused");
    // A payer that names no line is refused as well.
    let no_line = Id::of(Purpose::new("critic.tests"), &[b"a line that is not there"]);
    assert_eq!(refused(run_review(&mut vault, &work, no_line, 1_000)).word, core_pack_api::base::register::Name::new("gate.line_unknown"));
    // With room for it, the hold for the quoted maximum stands on the payer's line, one hold for the whole review.
    let wide = vault.open_line_with_cap(owner, unit(), home(), 1_000);
    let (_, receipt) = done(run_review(&mut vault, &work, wide.0, 1_000), &verbs::REVIEW_RUN);
    assert_eq!(receipt.word, Some(receipts::REVIEWING), "the done review's receipt says so");
    assert_eq!(holds_on(&mut vault, wide.0), vec![1_000]);
    assert_eq!(rows_in(&mut vault, &fixtures::CHILD), 3);
}

/// The amounts of the holds stored on one line, read after a close; the vault is opened again.
fn holds_on(vault: &mut proofs_host::Vault, line: Id) -> Vec<u64> {
    let holds = vault.stored_rows().into_iter().filter_map(|(_, row)| core_line::hold_row_of(&row)).filter(|hold| hold.line.0 == line).map(|hold| hold.amount).collect();
    vault.reopen();
    holds
}

#[test]
fn a_spawn_refused_for_the_second_critic_ends_in_a_review_that_names_the_critics_that_run_and_the_one_that_does_not() {
    let mut vault = open();
    let work = put_work(&mut vault, "work whose second critic cannot start");
    let line = open_line(&mut vault);
    let mut critics = three_critics();
    critics[1].definition = fixtures::unknown_definition();
    let started: ReviewStarted = decode(&done(run_review_of(&mut vault, &work, critics.clone(), line, 1_000), &verbs::REVIEW_RUN).0);
    assert_eq!((started.runs.len(), started.refused, started.waiting), (2, 1, 0));
    assert_eq!(rows_in(&mut vault, &fixtures::CHILD), 2, "the first and the third critic run");
    assert_eq!(rows_in(&mut vault, &kinds::REVIEW), 1, "the runs that started have their review");
    let seen = get(&mut vault, started.review);
    assert_eq!(seen.body.not_started, vec![1], "the review names the critic that does not run");
    assert_eq!(seen.body.runs, vec![Some(started.runs[0]), None, Some(started.runs[1])], "the children dispatch answered, none for the refused one");
    // A refusal before any critic started refuses the act whole: nothing was paid, and nothing is written.
    critics.swap(0, 1);
    let refusal = refused(run_review_of(&mut vault, &work, critics, line, 1_000));
    assert_eq!(refusal.word, fixtures::AGENT_OFF);
    assert_eq!(rows_in(&mut vault, &fixtures::CHILD), 2);
    assert_eq!(rows_in(&mut vault, &kinds::REVIEW), 1);
}

#[test]
fn a_finding_from_a_caller_not_proved_to_be_a_critics_run_of_the_review_is_refused() {
    let mut vault = open();
    let work = put_work(&mut vault, "work no person may add findings to");
    let started = review(&mut vault, &work);
    let args = FindingArgs { review: started.review, flaw: None, verdict: Verdict::Discard, severity: Severity::High, hard_check_passed: None, out_of_scope: false, evidence: vec![], suggested_edit: None, served: vec![] };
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
