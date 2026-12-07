//! The step of the queue with checks named, through the base host: staging in windows, a filler of the port
//! `queue.check` (the test pack `checker`), the agreement of every path, the landing that expects the head, the
//! halving of a red batch, the survivors and green. The Owner's row "reversible work never asks" stands in every
//! test here: without it the queue's nested calls are held for a person (need G10).

use crate::check_filler::{self, Checker, MARK_FOR_A_PERSON, MARK_RED, MARK_SLOW_RED, REMOVED_NAME, RUNS, SET_ACCEPTS, SET_SLOW_UNDECIDED, SET_UNDECIDED};
use crate::code_stand_in::{self, CodeStandIn, POINTER_ADVANCE, PointerAdvanceArgs, PointerAdvanced, commit_id};
use crate::{a_try, base, call_as, change, change_of, elsewhere, hold_of, home, id, owner, owner_answer, pointer, repository, run, run_and_words, status};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use pack_merge_queue::forms::{BatchState, CheckOutcome, CheckPhase, Moved, ProposalRef, ProposalState, RecheckArgs, Rechecked, Status};
use pack_merge_queue::{body, declaration, keys, kinds, verbs};
use proofs_host::{Build, Vault, done, refused};

/// A rooted vault with the stand-in of `code-history`, the filler `checker` and this pack; `fast` and `slow` are
/// the repository's two lists, set by the Owner at the vault.
fn checked_vault(fast: &[&str], slow: &[&str]) -> (Vault, Id) {
    let mut vault = Vault::open(Build::default().with_pack(code_stand_in::declaration(), CodeStandIn::new()).with_pack(check_filler::declaration(), Checker::new()).with_pack(pack_tasks::declaration(), pack_tasks::body()).with_pack(declaration(), body()));
    for pack in [code_stand_in::declaration(), check_filler::declaration(), pack_tasks::declaration(), declaration()] {
        vault.install(&pack);
    }
    vault.never_ask_for_reversible_work();
    let texts = |items: &[&str]| Value::List(items.iter().map(|item| Value::Text((*item).to_owned())).collect());
    done(vault.set(None, keys::CHECKS_FAST, texts(fast)), &keys::CHECKS_FAST);
    done(vault.set(None, keys::CHECKS_SLOW, texts(slow)), &keys::CHECKS_SLOW);
    let repository = repository(&mut vault);
    (vault, repository)
}

/// The changes of the one batch that is not ended, in the batch's order.
fn changes_in_batch_order(status: &Status, batch: usize) -> Vec<Id> {
    status.batches[batch].proposals.iter().map(|id| status.proposals.iter().find(|proposal| proposal.proposal == *id).expect("a proposal of the batch").change).collect()
}

fn runs(vault: &mut Vault) -> Vec<u32> {
    owner(vault, RUNS, &())
}

/// Sentence 1 (its receipts' words apart): two changes that touch different files enter; one batch; the head
/// advances twice, in the batch's order, each time expecting the commit before; green follows when the slow check
/// passed on the landed tree.
#[test]
fn two_changes_that_touch_different_files_enter_one_batch_the_head_advances_twice_in_order_and_green_follows_the_slow_check() {
    let (mut vault, repository) = checked_vault(&["checker"], &["checker:slow"]);
    for name in ["change one", "change two"] {
        let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, name, &[], None));
    }
    let words = run_and_words(&mut vault, 14);
    // The receipts say `staged` (the batch was formed, then its paths were staged), `landed` once and `green` once.
    let said: Vec<&str> = words.iter().map(String::as_str).filter(|word| word.starts_with("queue.")).collect();
    assert_eq!(said, vec!["queue.staged", "queue.staged", "queue.landed", "queue.green"], "the words of the queue's own receipts, in order");
    let seen = status(&mut vault, repository);
    assert_eq!(seen.batches.iter().map(|batch| (batch.state, batch.proposals.len(), batch.paths.len())).collect::<Vec<_>>(), vec![(BatchState::Green, 2, 3)], "one batch of two, three staged paths");
    assert!(seen.proposals.iter().all(|proposal| proposal.state == ProposalState::Green));
    let changes = changes_in_batch_order(&seen, 0);
    let landed = commit_id(repository, base(), &changes);
    assert_eq!(pointer(&mut vault, repository, "head"), code_stand_in::PointerRow { to: landed, moves: 3 }, "the set-up, then one move for each change");
    assert_eq!(pointer(&mut vault, repository, "green"), code_stand_in::PointerRow { to: landed, moves: 2 });
    assert_eq!((seen.head, seen.green), (Some(landed), Some(landed)));
    let fast: Vec<_> = seen.verdicts.iter().filter(|row| row.phase == CheckPhase::Fast).collect();
    let slow: Vec<_> = seen.verdicts.iter().filter(|row| row.phase == CheckPhase::Slow).collect();
    assert_eq!((fast.len(), slow.len()), (3, 1), "every staged path was checked, and the landed tree by the slow check");
    assert!(seen.verdicts.iter().all(|row| row.outcome == CheckOutcome::Pass && row.stands && row.ran_by_try.is_none() && row.log_bytes > 0));
    assert_eq!((slow[0].tree, slow[0].item.as_str()), (landed, "checker:slow"));
    assert!(runs(&mut vault).iter().all(|count| *count == 1), "no check ran twice");
    // A verdict of a green batch is owed by no batch any more: `queue.recheck` would make it stand for nothing and
    // no step would ask for it again, so it is refused and the verdict stands.
    assert_eq!(refused(owner_answer(&mut vault, verbs::RECHECK, &RecheckArgs { repository, verdict: fast[0].verdict })).word.as_str(), "queue.not_ready");
    assert!(status(&mut vault, repository).verdicts.iter().all(|row| row.stands));
}

/// Sentence 2: a batch of four with one bad change: three land, one is returned to its writer with its failing
/// verdict, and no check ran more often than the halving needs: ten checks, each once (three red paths of the
/// halving and the seven paths of the three survivors), where checking every path of both batches is twenty-two.
#[test]
fn a_batch_of_four_with_one_bad_change_three_land_one_is_returned_with_its_failing_verdict_and_no_check_ran_twice() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    // The bad change fails alone and in every path that holds it.
    let names = ["change one", "change two", "the bad change", "change four"];
    let ids: Vec<Id> = names.iter().map(|name| id(name)).collect();
    for mask in 1_u32..16 {
        let of_mask: Vec<Vec<Id>> = permutations_of(&ids.iter().enumerate().filter(|(index, _)| mask & (1 << index) != 0).map(|(_, id)| *id).collect::<Vec<_>>());
        for order in of_mask.into_iter().filter(|order| order.contains(&ids[2])) {
            let _: () = owner(&mut vault, MARK_RED, &commit_id(repository, base(), &order));
        }
    }
    for name in names {
        let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, name, &[], None));
    }
    run(&mut vault, 40);
    let seen = status(&mut vault, repository);
    let state_of = |name: &str| seen.proposals.iter().find(|proposal| proposal.change == id(name)).expect("the proposal").clone();
    for good in ["change one", "change two", "change four"] {
        assert_eq!(state_of(good).state, ProposalState::Green, "{good} landed and is green");
    }
    let bad = state_of("the bad change");
    assert_eq!(bad.state, ProposalState::Returned);
    let failing = seen.verdicts.iter().find(|row| Some(row.verdict) == bad.returned_with).expect("the failing verdict is readable");
    assert_eq!((failing.outcome, failing.tree), (CheckOutcome::Fail, commit_id(repository, base(), &[id("the bad change")])), "returned with the verdict of the bad change alone");
    let quarantined = seen.batches.iter().find(|batch| batch.quarantine.is_some()).expect("the red batch keeps its quarantine");
    assert_eq!((quarantined.quarantine.as_ref().map(|q| q.proposals.clone()), quarantined.decisions.is_empty()), (Some(vec![bad.proposal]), false), "every decision of the halving is kept with the quarantine");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 4, "the set-up and three landings");
    let ran = runs(&mut vault);
    assert!(ran.iter().all(|count| *count == 1), "no check ran twice: {ran:?}");
    assert_eq!(ran.len(), 10, "three red paths of the halving and the seven paths of the survivors");
}

/// Every order of `ids`: the stand-in's commit id depends on the order of the changes, and the batch's order is
/// the queue's to choose.
fn permutations_of(ids: &[Id]) -> Vec<Vec<Id>> {
    if ids.len() <= 1 {
        return vec![ids.to_vec()];
    }
    (0..ids.len())
        .flat_map(|first| {
            let mut rest = ids.to_vec();
            let head = rest.remove(first);
            permutations_of(&rest).into_iter().map(move |mut order| {
                order.insert(0, head);
                order
            })
        })
        .collect()
}

/// The landing, on the stored rows: only a ready batch whose every path passed lands, expecting the head, with a
/// close and a reopen between the verdict and the landing. A verdict that a recheck was asked for lands nothing; a
/// head that moved lands nothing and nothing is rebased; with the verdict standing again and the head back, the
/// batch lands once.
#[test]
fn only_a_ready_batch_whose_every_path_passed_lands_expecting_the_head_with_a_close_and_a_reopen_between_the_verdict_and_the_landing() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    done(vault.set(None, keys::REVIEW, Value::Text("held".into())), &keys::REVIEW);
    let entered: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 8);
    let ready = status(&mut vault, repository);
    assert_eq!((ready.batches[0].state, ready.proposals[0].state, ready.proposals[0].held_for.clone()), (BatchState::Ready, ProposalState::HeldForPerson, vec!["review_held".to_owned()]));
    let tree = commit_id(repository, base(), &[id("change one")]);
    assert_eq!(ready.verdicts.iter().map(|row| (row.tree, row.outcome, row.stands)).collect::<Vec<_>>(), vec![(tree, CheckOutcome::Pass, true)]);
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "nothing landed while the batch waits for a person");
    let stored_ready = vault.stored_rows().into_iter().filter(|(key, _)| key.table == kinds::VERDICT || key.table == kinds::BATCH).count();
    assert_eq!(stored_ready, 2, "the verdict and the ready batch are stored rows");
    vault.reopen();

    // A recheck was asked for: the verdict stands for nothing, and nobody's yes lands the batch.
    let of_it = ProposalRef { repository, proposal: entered.proposal };
    let logs = |vault: &mut Vault| {
        let stored = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str() == "memory.record").count();
        vault.reopen();
        stored
    };
    let logs_before = logs(&mut vault);
    let _: Rechecked = owner(&mut vault, verbs::RECHECK, &RecheckArgs { repository, verdict: ready.verdicts[0].verdict });
    assert_eq!(refused(owner_answer(&mut vault, verbs::LAND_REVIEWED, &of_it)).word.as_str(), "queue.not_ready");
    run(&mut vault, 4);
    let again = status(&mut vault, repository).verdicts.remove(0);
    assert!(again.stands, "the check was asked for again and stands");
    // The second answer's log is a record of its own, put with the earlier log as a source beside the repository
    // (Memory took the put), and the verdict's row names the later one.
    assert_eq!(logs(&mut vault), logs_before + 1, "one more log, for the one answer");
    assert!(again.log_record.is_some() && again.log_record != ready.verdicts[0].log_record, "the row names the later log");

    // The head moved under the batch: nothing lands and nothing is rebased. The batch ends, and its change says
    // that it needs a new base (the old driver's hold of that name).
    let another = id("a commit nobody queued");
    let _: PointerAdvanced = owner(&mut vault, POINTER_ADVANCE, &PointerAdvanceArgs { repository, pointer: "head".into(), expected: Some(base()), to: another });
    let waits: Moved = owner(&mut vault, verbs::LAND_REVIEWED, &of_it);
    assert_eq!((waits.state, pointer(&mut vault, repository, "head").to), (ProposalState::HeldForPerson, another));
    let moved = status(&mut vault, repository);
    assert_eq!((moved.batches[0].state, moved.proposals[0].held_for.clone()), (BatchState::Ended, vec!["needs_new_base".to_owned()]));

    // The head names the old base again: nobody's yes lands the ended batch. A fresh change is staged, checked and
    // landed once, with a close and a reopen between its verdict and its landing.
    let _: PointerAdvanced = owner(&mut vault, POINTER_ADVANCE, &PointerAdvanceArgs { repository, pointer: "head".into(), expected: Some(another), to: base() });
    assert_eq!(refused(owner_answer(&mut vault, verbs::LAND_REVIEWED, &of_it)).word.as_str(), "queue.not_ready");
    let fresh: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change two", &[], None));
    run(&mut vault, 8);
    vault.reopen();
    let fresh_tree = commit_id(repository, base(), &[id("change two")]);
    let landed: Moved = owner(&mut vault, verbs::LAND_REVIEWED, &ProposalRef { repository, proposal: fresh.proposal });
    assert_eq!((landed.state, pointer(&mut vault, repository, "head")), (ProposalState::Landed, code_stand_in::PointerRow { to: fresh_tree, moves: 4 }));
    run(&mut vault, 4);
    vault.reopen();
    run(&mut vault, 4);
    let after = status(&mut vault, repository);
    let of_fresh = after.batches.iter().find(|batch| batch.proposals == vec![fresh.proposal]).expect("the fresh change's batch");
    assert_eq!((of_fresh.state, of_fresh.landed, of_fresh.landed_through, after.head, after.green), (BatchState::Green, Some(fresh_tree), 1, Some(fresh_tree), Some(fresh_tree)));
    assert_eq!(pointer(&mut vault, repository, "head").moves, 4, "landed once");
}

/// Sentence 4, its third clause: `queue.land_reviewed` on a change with a failed verdict answers `queue.red`,
/// whoever asks; the change then goes back to its writer.
#[test]
fn queue_land_reviewed_on_a_change_with_a_failed_verdict_answers_queue_red() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    done(vault.set(None, keys::REVIEW, Value::Text("held".into())), &keys::REVIEW);
    let entered: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 8);
    let ready = status(&mut vault, repository);
    assert_eq!(ready.batches[0].state, BatchState::Ready);
    // The check is asked for again, and this time it fails.
    let _: () = owner(&mut vault, MARK_RED, &commit_id(repository, base(), &[id("change one")]));
    let _: Rechecked = owner(&mut vault, verbs::RECHECK, &RecheckArgs { repository, verdict: ready.verdicts[0].verdict });
    run(&mut vault, 1);
    assert_eq!(status(&mut vault, repository).verdicts[0].outcome, CheckOutcome::Fail);
    let of_it = ProposalRef { repository, proposal: entered.proposal };
    assert_eq!(refused(owner_answer(&mut vault, verbs::LAND_REVIEWED, &of_it)).word.as_str(), "queue.red");
    run(&mut vault, 6);
    let after = status(&mut vault, repository);
    assert_eq!((after.proposals[0].state, after.proposals[0].returned_with), (ProposalState::Returned, Some(ready.verdicts[0].verdict)));
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "the head never moved");
}

/// The width of a window is held under a ceiling in code: a window of `w` changes stages `2^w - 1` paths. With
/// `queue.speculation.width` set to 40 the step is refused with the word that names the ceiling and nothing is
/// staged; with the value back under the ceiling the same batch is staged and lands.
#[test]
fn a_speculation_width_of_40_is_refused_with_the_word_that_names_the_ceiling_and_nothing_is_staged() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    done(vault.set(None, keys::SPECULATION_WIDTH, Value::Int(40)), &keys::SPECULATION_WIDTH);
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    let (_, refusals) = vault.ticks_and_refusals(6);
    assert!(refusals.iter().any(|refusal| refusal.word.as_str() == "queue.width_over_ceiling" && refusal.why.contains("the ceiling is 8")), "{refusals:?}");
    let held_back = status(&mut vault, repository);
    assert_eq!(held_back.batches.iter().map(|batch| (batch.state, batch.paths.len())).collect::<Vec<_>>(), vec![(BatchState::Queued, 0)], "no path was staged");
    assert_eq!(refused(owner_answer(&mut vault, verbs::DRIVE, &pack_merge_queue::forms::DriveArgs { repository, roll_back_to_green: false })).word.as_str(), "queue.width_over_ceiling");

    done(vault.set(None, keys::SPECULATION_WIDTH, Value::Int(8)), &keys::SPECULATION_WIDTH);
    let _: pack_merge_queue::forms::Driven = owner(&mut vault, verbs::DRIVE, &pack_merge_queue::forms::DriveArgs { repository, roll_back_to_green: false });
    run(&mut vault, 8);
    assert_eq!(status(&mut vault, repository).proposals[0].state, ProposalState::Green);
}

/// Sentence 3, its first half, through the base host, with two REAL tries of the real pack `tasks`: each holds a
/// set of symbols, and the two sets intersect. The second try's change entered first and names a symbol the first
/// try holds, so it is staged behind the first try's change; neither is refused, and both land.
#[test]
fn two_tries_hold_symbols_that_overlap_the_second_proposal_is_staged_behind_the_first_and_neither_is_refused() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let (shared, of_the_first, of_the_second) = (id("a symbol both hold"), id("a symbol of the first try"), id("a symbol of the second try"));
    let (first_try, second_try) = (a_try(&mut vault, None, "the first task"), a_try(&mut vault, None, "the second task"));
    for (of, symbols) in [(first_try, [shared, of_the_first]), (second_try, [shared, of_the_second])] {
        let _: pack_merge_queue::forms::HoldMoved = owner(&mut vault, verbs::HOLD_DECLARE, &hold_of(repository, of, &symbols));
    }
    let second: Moved = owner(&mut vault, verbs::ENTER, &change_of(repository, "the second try's change", &[of_the_first, of_the_second], second_try));
    let first: Moved = owner(&mut vault, verbs::ENTER, &change_of(repository, "the first try's change", &[of_the_first], first_try));
    assert_eq!((first.state, second.state), (ProposalState::Queued, ProposalState::Queued), "neither is refused");
    let entered = status(&mut vault, repository);
    assert_eq!(entered.proposals.iter().filter(|row| row.made_by_try.is_some()).count(), 2, "each change's try is proved by its task and kept");
    run(&mut vault, 14);
    let seen = status(&mut vault, repository);
    assert_eq!(seen.batches.iter().map(|batch| batch.proposals.clone()).collect::<Vec<_>>(), vec![vec![first.proposal, second.proposal]], "the second proposal is ordered behind the first, though it entered before it");
    assert!(seen.proposals.iter().all(|proposal| proposal.state == ProposalState::Green), "both landed");
    assert_eq!(pointer(&mut vault, repository, "head").to, commit_id(repository, base(), &[id("the first try's change"), id("the second try's change")]));
}

/// Sentence 3, its second half: a try that ended holds nothing. A real try holds a symbol for an hour; a change
/// of nobody's try that names the symbol waits behind the hold. The holder finishes the task at the pack `tasks`;
/// the queue hears the result, reads the task at the heard row's place, and the hold of the try that is no longer
/// open ends: its row is gone, and the change behind it is staged and lands.
#[test]
fn the_hold_of_a_try_that_ended_at_the_pack_tasks_ends_when_the_queue_hears_the_result_and_the_change_behind_it_lands() {
    use pack_tasks::forms as tasks;
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let symbol = id("a held symbol");
    let holding = a_try(&mut vault, None, "the holding task");
    let _: pack_merge_queue::forms::HoldMoved = owner(&mut vault, verbs::HOLD_DECLARE, &hold_of(repository, holding, &[symbol]));
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "a change behind the hold", &[symbol], None));
    run(&mut vault, 4);
    let waiting = status(&mut vault, repository);
    assert_eq!((waiting.proposals[0].state, waiting.batches.len(), waiting.holds[0].held), (ProposalState::Queued, 0, true), "behind the hold, and not refused");
    let finish = tasks::FinishArgs { task: holding.0, attempt: Some(holding.1), result: "done".into(), behind: None, judged: None };
    let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&finish).expect("plain data"), ..core_pack_api::ActInput::default() };
    let _: tasks::Moved = crate::done_as(vault.owner_frame(pack_tasks::verbs::FINISH, frame, home()));
    run(&mut vault, 12);
    let after = status(&mut vault, repository);
    assert!(after.holds.is_empty(), "the try ended: its hold is GONE with its row, long before the moment its declarer named: {:?}", after.holds);
    assert_eq!(after.proposals[0].state, ProposalState::Green, "the order was worked out again and the change landed");
}

/// Sentence 3, a try GIVEN BACK: the holder gives the task back at the real pack `tasks`, which writes a report
/// and no result. The queue hears the report, reads the live try from `tasks.get` (none is open any more), and the
/// hold ends at the give-back, not at the far moment its declarer named: its row is gone and the change behind it
/// lands. A report of progress before it, after which the try is still open, ends nothing.
#[test]
fn the_hold_of_a_try_given_back_at_the_pack_tasks_ends_at_the_give_back_not_at_its_clock_and_the_change_behind_it_lands() {
    use pack_tasks::forms as tasks;
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let symbol = id("a held symbol");
    let holding = a_try(&mut vault, None, "the holding task");
    let _: pack_merge_queue::forms::HoldMoved = owner(&mut vault, verbs::HOLD_DECLARE, &hold_of(repository, holding, &[symbol]));
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "a change behind the hold", &[symbol], None));
    let at_tasks = |vault: &mut Vault, verb, args: Vec<u8>| -> tasks::Moved { crate::done_as(vault.owner_frame(verb, core_pack_api::ActInput { args, ..core_pack_api::ActInput::default() }, home())) };
    let progress = tasks::ReportArgs { task: holding.0, text: "half of it is written".into(), blocked_on: Vec::new() };
    at_tasks(&mut vault, pack_tasks::verbs::REPORT, postcard::to_allocvec(&progress).expect("plain data"));
    run(&mut vault, 6);
    let waiting = status(&mut vault, repository);
    assert_eq!((waiting.proposals[0].state, waiting.holds.iter().map(|hold| hold.held).collect::<Vec<_>>()), (ProposalState::Queued, vec![true]), "a report of progress ends no hold: the try is still open");

    let given_back = tasks::NoteArgs { task: holding.0, text: "another one will take it".into(), attempt: None };
    at_tasks(&mut vault, pack_tasks::verbs::GIVE_BACK, postcard::to_allocvec(&given_back).expect("plain data"));
    run(&mut vault, 12);
    let after = status(&mut vault, repository);
    assert!(after.holds.is_empty(), "the try was given back: its hold is gone at the give-back: {:?}", after.holds);
    assert_eq!(after.proposals[0].state, ProposalState::Green, "and the change behind it landed");
}

/// Sentence 8, the queue's side of "nothing lands as a pass": a check whose filler is not there could not run. The
/// verdict says so and its row is neither a pass nor a failure; nothing lands, nothing is returned, and the batch
/// keeps its path until the check can run.
#[test]
fn a_check_that_could_not_run_is_no_pass_and_no_failure_and_nothing_lands() {
    let (mut vault, repository) = checked_vault(&["a-pack-that-is-not-installed"], &[]);
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 8);
    let seen = status(&mut vault, repository);
    assert_eq!(seen.verdicts.iter().map(|row| (row.outcome, row.stands, row.log_bytes > 0)).collect::<Vec<_>>(), vec![(CheckOutcome::CouldNotRun, true, true)], "the verdict's log says why");
    assert_eq!((seen.batches[0].state, seen.proposals[0].state, seen.proposals[0].returned_with), (BatchState::Staged, ProposalState::Staged, None));
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "nothing landed");
}

/// A batch one of whose paths `code-history` refuses to commit is not staged and not checked: its changes wait for
/// a person and say why, and the step is not refused. (That a real overlap becomes a task is not built.)
#[test]
fn a_batch_whose_commit_is_refused_is_not_staged_and_its_changes_wait_for_a_person_with_the_reason() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let mut args = change(repository, "a change that is not there", &[], None);
    args.change = code_stand_in::missing_change();
    let _: Moved = owner(&mut vault, verbs::ENTER, &args);
    run(&mut vault, 6);
    let seen = status(&mut vault, repository);
    assert_eq!((seen.batches[0].state, seen.batches[0].paths.len(), seen.verdicts.len()), (BatchState::Ended, 0, 0));
    assert_eq!((seen.proposals[0].state, seen.proposals[0].held_for.clone()), (ProposalState::HeldForPerson, vec!["commit_refused".to_owned()]));
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1);
}

/// The port's answer says why a person must see a change: a passed check that names a removed public name leaves
/// the batch ready and its change waiting for a person with that reason; the reason turns no outcome into a pass
/// and no pass into a landing. With `queue.person_sees.removed_public_name` off, the same batch lands at the next
/// step.
#[test]
fn a_passed_check_that_names_a_removed_public_name_holds_the_change_for_a_person_while_the_setting_is_on() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let tree = commit_id(repository, base(), &[id("change one")]);
    let _: () = owner(&mut vault, MARK_FOR_A_PERSON, &tree);
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 8);
    let held = status(&mut vault, repository);
    assert_eq!((held.batches[0].state, held.proposals[0].state, held.proposals[0].held_for.clone()), (BatchState::Ready, ProposalState::HeldForPerson, vec![REMOVED_NAME.to_owned()]));
    assert_eq!((held.verdicts[0].outcome, held.verdicts[0].person_sees.clone()), (CheckOutcome::Pass, vec![REMOVED_NAME.to_owned()]));
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "nothing landed while a person must see it");

    done(vault.set(None, keys::PERSON_SEES_REMOVED_PUBLIC_NAME, Value::Bool(false)), &keys::PERSON_SEES_REMOVED_PUBLIC_NAME);
    let step: pack_merge_queue::forms::Driven = owner(&mut vault, verbs::DRIVE, &pack_merge_queue::forms::DriveArgs { repository, roll_back_to_green: false });
    assert_eq!(step.step, pack_merge_queue::forms::Step::Landed);
    assert_eq!(pointer(&mut vault, repository, "head"), code_stand_in::PointerRow { to: tree, moves: 2 });
}

/// "No verdict" is its own answer, not a failure: a filler that has not decided yet lands nothing and returns
/// nothing; the check is asked again at each step of the queue, and when the filler decides, its verdict stands and
/// the batch lands.
#[test]
fn a_check_that_gives_no_verdict_lands_nothing_returns_nothing_and_is_asked_again_until_its_filler_decides() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let tree = commit_id(repository, base(), &[id("change one")]);
    let _: () = owner(&mut vault, SET_UNDECIDED, &(tree, true));
    // The stored records of Memory's, read after a close; the vault is opened again.
    let records = |vault: &mut Vault| {
        let stored = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str() == "memory.record").count();
        vault.reopen();
        stored
    };
    let before = records(&mut vault);
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 8);
    let waiting = status(&mut vault, repository);
    assert_eq!(waiting.verdicts.iter().map(|row| (row.outcome, row.stands)).collect::<Vec<_>>(), vec![(CheckOutcome::NoVerdict, true)]);
    // The filler hands a log with every answer. An undecided check that is asked again at each step puts none.
    assert_eq!((records(&mut vault), waiting.verdicts[0].log_record, waiting.verdicts[0].log_bytes), (before, None, 0), "no record of Memory's for an answer that decides nothing");
    assert_eq!((waiting.batches[0].state, waiting.proposals[0].state, waiting.proposals[0].returned_with), (BatchState::Staged, ProposalState::Staged, None), "no verdict is no failure");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "and no pass");
    let asked = runs(&mut vault);
    assert!(asked.len() == 1 && asked[0] > 1, "the one check was asked again at later steps: {asked:?}");

    let _: () = owner(&mut vault, SET_UNDECIDED, &(tree, false));
    run(&mut vault, 6);
    let after = status(&mut vault, repository);
    assert_eq!((after.verdicts[0].outcome, after.proposals[0].state), (CheckOutcome::Pass, ProposalState::Green));
    assert_eq!(pointer(&mut vault, repository, "head"), code_stand_in::PointerRow { to: tree, moves: 2 });
    assert_eq!(records(&mut vault), before + 1, "one log, put once, for the answer that decided");
    assert!(after.verdicts[0].log_record.is_some() && after.verdicts[0].log_bytes > 0, "and the verdict's row names it");
}

/// Sentence 5, its first half, on the queue's side: the vault is closed while a check is still undecided at its
/// filler. After a reopen and ticks the verdict is still "no verdict", the head has not moved, and the queue's own
/// work goes on asking; when the filler decides, the batch lands once.
#[test]
fn closed_while_a_check_is_undecided_after_a_reopen_the_verdict_is_unknown_the_head_has_not_moved_and_the_batch_lands_once() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let tree = commit_id(repository, base(), &[id("change one")]);
    let _: () = owner(&mut vault, SET_UNDECIDED, &(tree, true));
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 5);
    let asked_before = runs(&mut vault)[0];
    vault.reopen();
    run(&mut vault, 3);
    let reopened = status(&mut vault, repository);
    assert_eq!((reopened.verdicts[0].outcome, reopened.batches[0].state), (CheckOutcome::NoVerdict, BatchState::Staged), "the verdict is unknown");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "the head has not moved");
    assert!(runs(&mut vault)[0] > asked_before, "the check is taken again after the reopen, with no step by hand");

    let _: () = owner(&mut vault, SET_UNDECIDED, &(tree, false));
    run(&mut vault, 6);
    vault.reopen();
    run(&mut vault, 3);
    assert_eq!(status(&mut vault, repository).proposals[0].state, ProposalState::Green);
    assert_eq!(pointer(&mut vault, repository, "head"), code_stand_in::PointerRow { to: tree, moves: 2 }, "landed once");
}

/// The two pointers: the head advances after the fast checks, green only after the slow ones. A change whose fast
/// check passed lands; its slow check then fails on the landed tree: green never moves, the head goes back to the
/// commit green names, the change goes back to its writer with the slow verdict, and no commit is deleted.
#[test]
fn a_failed_slow_check_never_moves_green_rolls_the_landed_head_back_and_returns_the_change_with_its_verdict() {
    let (mut vault, repository) = checked_vault(&["checker"], &["checker:slow"]);
    let tree = commit_id(repository, base(), &[id("change one")]);
    let _: () = owner(&mut vault, MARK_SLOW_RED, &tree);
    let entered: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    let words = run_and_words(&mut vault, 12);
    assert_eq!(words.iter().filter(|word| word.as_str() == "queue.landed" || word.as_str() == "queue.rolled_back").collect::<Vec<_>>(), vec!["queue.landed", "queue.rolled_back"], "the receipts say that it landed and was rolled back");
    let seen = status(&mut vault, repository);
    assert_eq!((seen.batches[0].state, seen.batches[0].landed, seen.head, seen.green), (BatchState::RolledBack, Some(tree), Some(base()), Some(base())), "the batch landed and was rolled back; the status reads the real pointers, both at the base");
    let slow = seen.verdicts.iter().find(|row| row.phase == CheckPhase::Slow).expect("the slow verdict");
    assert_eq!((slow.outcome, slow.tree), (CheckOutcome::Fail, tree));
    assert_eq!(seen.verdicts.iter().filter(|row| row.phase == CheckPhase::Fast).map(|row| row.outcome).collect::<Vec<_>>(), vec![CheckOutcome::Pass]);
    let returned = seen.proposals.iter().find(|proposal| proposal.proposal == entered.proposal).expect("the proposal");
    assert_eq!((returned.state, returned.returned_with), (ProposalState::Returned, Some(slow.verdict)));
    assert_eq!(pointer(&mut vault, repository, "head"), code_stand_in::PointerRow { to: base(), moves: 3 }, "the set-up, the landing, the roll-back");
    assert_eq!(pointer(&mut vault, repository, "green"), code_stand_in::PointerRow { to: base(), moves: 1 }, "green never moved");
    let commits = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str() == "code.commit").count();
    assert_eq!(commits, 1, "no commit was deleted");
}

/// The old driver's rule for a batch whose base moved (old `merge_queue/driver.rs`, the hold "needs a new base"):
/// a head that moved under a STAGED batch lands nothing and rebases nothing; the batch ends, its change waits for a
/// person and says that it needs a new base, and the line moves on: a change that enters afterwards is staged and
/// lands. The stored rows say where the batch stands, so a later step does not pick it again.
#[test]
fn a_head_that_moved_under_a_staged_batch_ends_the_batch_its_change_says_it_needs_a_new_base_and_the_line_moves_on() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let tree = commit_id(repository, base(), &[id("change one")]);
    let _: () = owner(&mut vault, SET_UNDECIDED, &(tree, true));
    let one: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 5);
    assert_eq!(status(&mut vault, repository).batches[0].state, BatchState::Staged);
    // Another holder of the pointer moves the head while the batch is staged.
    let another = id("a commit nobody queued");
    let _: PointerAdvanced = owner(&mut vault, POINTER_ADVANCE, &PointerAdvanceArgs { repository, pointer: "head".into(), expected: Some(base()), to: another });
    let _: () = owner(&mut vault, SET_UNDECIDED, &(tree, false));
    run(&mut vault, 5);
    let moved = status(&mut vault, repository);
    assert_eq!(moved.batches.iter().map(|batch| (batch.state, batch.landed)).collect::<Vec<_>>(), vec![(BatchState::Ended, None)], "the batch ended: no later step picks it again");
    assert_eq!((moved.proposals[0].state, moved.proposals[0].held_for.clone()), (ProposalState::HeldForPerson, vec!["needs_new_base".to_owned()]));
    assert_eq!(pointer(&mut vault, repository, "head"), code_stand_in::PointerRow { to: another, moves: 2 }, "nothing landed and nothing was rebased");

    // Nobody puts the head back: a change that enters now is staged on the head as `code-history` reads it (the
    // commit the outside move left), checked and landed there. `queue.status` reports that real head.
    assert_eq!(moved.head, Some(another), "the status reads the real pointer");
    let two: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change two", &[], None));
    run(&mut vault, 8);
    let after = status(&mut vault, repository);
    let state_of = |proposal: Id| after.proposals.iter().find(|row| row.proposal == proposal).expect("the proposal").state;
    // The line moved on: the change landed on the real head. Green does not follow: the head carries a commit the
    // queue never checked, and green advances with no gap or not at all.
    assert_eq!((state_of(one.proposal), state_of(two.proposal)), (ProposalState::HeldForPerson, ProposalState::Landed), "the ended batch's change still waits for a fresh proposal; the line moved on");
    assert_eq!(pointer(&mut vault, repository, "head").to, commit_id(repository, another, &[id("change two")]));
}

/// Nothing is formed beside a batch that waits: while a ready batch waits for a person, a change that enters stays
/// queued; when the person lands the first batch, the second change is staged on the head that batch reached and
/// lands on it. (Two batches on one base: the younger could never land.)
#[test]
fn no_batch_is_formed_beside_a_batch_that_waits_and_the_later_change_is_staged_on_the_head_the_first_reached() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    done(vault.set(None, keys::REVIEW, Value::Text("held".into())), &keys::REVIEW);
    let one: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 6);
    let two: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change two", &[], None));
    run(&mut vault, 6);
    let waiting = status(&mut vault, repository);
    assert_eq!(waiting.batches.iter().map(|batch| (batch.state, batch.proposals.clone())).collect::<Vec<_>>(), vec![(BatchState::Ready, vec![one.proposal])], "one batch: nothing was formed beside it");
    assert_eq!(waiting.proposals.iter().find(|row| row.proposal == two.proposal).expect("the second").state, ProposalState::Queued);

    let _: Moved = owner(&mut vault, verbs::LAND_REVIEWED, &ProposalRef { repository, proposal: one.proposal });
    run(&mut vault, 8);
    let first_head = commit_id(repository, base(), &[id("change one")]);
    // The second change was made on the commit green named before. It is not rebased: it waits for a person and
    // says so. Its writer withdraws it and enters it again on the commit green names now.
    let stale = status(&mut vault, repository).proposals.into_iter().find(|row| row.proposal == two.proposal).expect("the second");
    assert_eq!((stale.state, stale.held_for), (ProposalState::HeldForPerson, vec!["base_moved".to_owned()]));
    let _: Moved = owner(&mut vault, verbs::WITHDRAW, &ProposalRef { repository, proposal: two.proposal });
    let _: Moved = owner(&mut vault, verbs::ENTER, &pack_merge_queue::forms::EnterArgs { base: first_head, ..change(repository, "change two", &[], None) });
    run(&mut vault, 8);
    let second = status(&mut vault, repository).batches.into_iter().find(|batch| batch.proposals == vec![two.proposal]).expect("the second change's batch");
    assert_eq!((second.state, second.base), (BatchState::Ready, first_head), "staged on the head the first batch reached");
    let landed: Moved = owner(&mut vault, verbs::LAND_REVIEWED, &ProposalRef { repository, proposal: two.proposal });
    assert_eq!((landed.state, pointer(&mut vault, repository, "head").to), (ProposalState::Landed, commit_id(repository, first_head, &[id("change two")])));
}

/// A landing moves the head through nested acts that are applied apart from the step's own. When the move to the
/// second prefix is refused, the rows say that the head carries the first change and that the rest was refused;
/// the next step starts from there: the first prefix is not landed twice, and the second lands once.
#[test]
fn a_landing_refused_at_the_second_prefix_says_how_far_the_head_got_and_the_next_step_lands_the_rest_once() {
    use pack_merge_queue::forms::{DriveArgs, Driven, Step};
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    done(vault.set(None, keys::REVIEW, Value::Text("held".into())), &keys::REVIEW);
    for name in ["change one", "change two"] {
        let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, name, &[], None));
    }
    run(&mut vault, 10);
    let ready = status(&mut vault, repository);
    assert_eq!(ready.batches[0].state, BatchState::Ready);
    let changes = changes_in_batch_order(&ready, 0);
    let (first, full) = (commit_id(repository, base(), &changes[..1]), commit_id(repository, base(), &changes));
    // The stand-in is told to refuse the head's move to the batch's full path.
    let _: PointerAdvanced = owner(&mut vault, POINTER_ADVANCE, &PointerAdvanceArgs { repository, pointer: "refused".into(), expected: None, to: full });
    done(vault.set(None, keys::REVIEW, Value::Text("land_on_green".into())), &keys::REVIEW);
    let stopped: Driven = owner(&mut vault, verbs::DRIVE, &DriveArgs { repository, roll_back_to_green: false });
    assert_eq!(stopped.step, Step::Waiting);
    let part = status(&mut vault, repository);
    assert_eq!((part.batches[0].state, part.batches[0].landed, part.batches[0].landed_through, part.head), (BatchState::Ready, Some(first), 1, Some(first)), "the rows say the head carries the first change");
    let of_change = |status: &Status, change: Id| status.proposals.iter().find(|row| row.change == change).map(|row| (row.state, row.held_for.clone())).expect("the proposal");
    assert_eq!((of_change(&part, changes[0]), of_change(&part, changes[1])), ((ProposalState::Landed, vec![]), (ProposalState::HeldForPerson, vec!["landing_refused".to_owned()])));
    assert_eq!(pointer(&mut vault, repository, "head"), code_stand_in::PointerRow { to: first, moves: 2 });

    let _: PointerAdvanced = owner(&mut vault, POINTER_ADVANCE, &PointerAdvanceArgs { repository, pointer: "refused".into(), expected: Some(full), to: id("no commit") });
    let landed: Driven = owner(&mut vault, verbs::DRIVE, &DriveArgs { repository, roll_back_to_green: false });
    assert_eq!(landed.step, Step::Landed);
    run(&mut vault, 4);
    let after = status(&mut vault, repository);
    assert_eq!((after.batches[0].state, after.batches[0].landed, after.batches[0].landed_through), (BatchState::Green, Some(full), 2));
    assert!(after.proposals.iter().all(|row| row.state == ProposalState::Green));
    assert_eq!(pointer(&mut vault, repository, "head"), code_stand_in::PointerRow { to: full, moves: 3 }, "each prefix landed once");
}

/// `queue.review` = `review` holds what it says: a change whose checks passed lands only when a standing verdict on
/// its tree counts at least `queue.review.critics` accepting critics (2 by default); with fewer it waits for a
/// person. When the check is asked again and two critics accept, the same batch lands.
#[test]
fn under_review_a_passed_change_lands_only_when_its_verdict_counts_as_many_accepting_critics_as_the_setting_asks() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    done(vault.set(None, keys::REVIEW, Value::Text("review".into())), &keys::REVIEW);
    done(vault.set(None, keys::REVIEW_FILLER, Value::Text("checker".into())), &keys::REVIEW_FILLER);
    let tree = commit_id(repository, base(), &[id("change one")]);
    let _: () = owner(&mut vault, SET_ACCEPTS, &(tree, 1_u32));
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 8);
    let held = status(&mut vault, repository);
    assert_eq!((held.verdicts[0].outcome, held.verdicts[0].accepts), (CheckOutcome::Pass, 1));
    assert_eq!((held.batches[0].state, held.proposals[0].state, held.proposals[0].held_for.clone()), (BatchState::Ready, ProposalState::HeldForPerson, vec!["review_held".to_owned()]), "one critic of two: it waits for a person");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "nothing landed");

    let _: () = owner(&mut vault, SET_ACCEPTS, &(tree, 2_u32));
    let _: Rechecked = owner(&mut vault, verbs::RECHECK, &RecheckArgs { repository, verdict: held.verdicts[0].verdict });
    run(&mut vault, 6);
    let after = status(&mut vault, repository);
    assert_eq!((after.verdicts[0].accepts, after.proposals[0].state), (2, ProposalState::Green));
    assert_eq!(pointer(&mut vault, repository, "head"), code_stand_in::PointerRow { to: tree, moves: 2 });
}

/// Review votes come from ONE filler, the one `queue.review.filler` names (the old vault's review policy). Unset
/// (the default), a full-path verdict with enough accepts lands nothing under `review`, and the held word names the
/// key; a filler the key does not name lands nothing either; once the key names the verdict's filler, the same
/// batch lands. (Before the mend any filler's standing count landed the change.)
#[test]
fn under_review_only_the_filler_the_vaults_policy_names_gives_review_votes_and_with_none_named_the_change_waits_for_a_person() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    done(vault.set(None, keys::REVIEW, Value::Text("review".into())), &keys::REVIEW);
    let tree = commit_id(repository, base(), &[id("change one")]);
    let _: () = owner(&mut vault, SET_ACCEPTS, &(tree, 2_u32));
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 8);
    let unset = status(&mut vault, repository);
    assert_eq!((unset.verdicts[0].outcome, unset.verdicts[0].accepts), (CheckOutcome::Pass, 2));
    assert_eq!((unset.proposals[0].state, unset.proposals[0].held_for.clone()), (ProposalState::HeldForPerson, vec!["review_held".to_owned(), "review_held:queue.review.filler_unset".to_owned()]), "no filler named: no count is a vote, and the word names the key");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "nothing landed");

    done(vault.set(None, keys::REVIEW_FILLER, Value::Text("another".into())), &keys::REVIEW_FILLER);
    let _: Rechecked = owner(&mut vault, verbs::RECHECK, &RecheckArgs { repository, verdict: unset.verdicts[0].verdict });
    run(&mut vault, 6);
    let other = status(&mut vault, repository);
    assert_eq!(other.verdicts.iter().filter(|row| row.stands).map(|row| (row.outcome, row.accepts)).collect::<Vec<_>>(), vec![(CheckOutcome::Pass, 2)], "the same full-path count stands");
    assert_eq!(other.proposals[0].state, ProposalState::HeldForPerson, "a filler the key does not name gives no vote");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "nothing landed");

    done(vault.set(None, keys::REVIEW_FILLER, Value::Text("checker".into())), &keys::REVIEW_FILLER);
    let standing = other.verdicts.iter().find(|row| row.stands).map_or(other.verdicts[0].verdict, |row| row.verdict);
    let _: Rechecked = owner(&mut vault, verbs::RECHECK, &RecheckArgs { repository, verdict: standing });
    run(&mut vault, 6);
    assert_eq!(status(&mut vault, repository).proposals[0].state, ProposalState::Green);
    assert_eq!(pointer(&mut vault, repository, "head"), code_stand_in::PointerRow { to: tree, moves: 2 });
}

/// A review's count is bound: a filler's answer that counts more votes than the request asked for is no verdict
/// of a review. It is kept as "could not run": nothing lands and nothing goes back, though its count would have
/// passed the critics' threshold. (Without the bound the answer stood as a pass with 65 accepting votes and the
/// change landed under `review`.)
#[test]
fn a_fillers_answer_with_more_votes_than_the_request_asked_for_is_could_not_run_and_lands_nothing_under_review() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    done(vault.set(None, keys::REVIEW, Value::Text("review".into())), &keys::REVIEW);
    let tree = commit_id(repository, base(), &[id("change one")]);
    // The request asks for at most `queue.review.votes` votes (64, the default); this filler answers 65 of 65.
    let _: () = owner(&mut vault, SET_ACCEPTS, &(tree, 65_u32));
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 8);
    let seen = status(&mut vault, repository);
    assert_eq!(seen.verdicts.iter().map(|row| (row.outcome, row.accepts)).collect::<Vec<_>>(), vec![(CheckOutcome::CouldNotRun, 0)], "the answer is not taken: could not run, and none of its count is kept");
    assert_eq!((seen.batches[0].state, seen.proposals[0].state), (BatchState::Staged, ProposalState::Staged), "nothing lands and nothing goes back");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "the head did not move");
}

/// The read a filler of the port leans on: the named output a check of one tree left is kept for that tree and
/// read back with its status and bytes by `queue.contract.output`. A reader in another place who holds the power
/// is refused (the repository is not that place's); a name the queue does not hold reads `None`. The Member's
/// preset gives the read: a member of the repository's own project reads the output with no power given by name.
#[test]
fn a_checks_named_output_is_kept_for_its_tree_and_read_back_only_by_a_caller_who_is_shown_the_repository() {
    use crate::check_filler::{OUTPUT, OUTPUT_NAME};
    use pack_merge_queue::forms::{ContractOutputArgs, NamedOutput};
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 8);
    let tree = commit_id(repository, base(), &[id("change one")]);
    let read = |name: &str| ContractOutputArgs { repository, tree, name: name.into() };
    let kept: Option<NamedOutput> = owner(&mut vault, verbs::CONTRACT_OUTPUT, &read(OUTPUT_NAME));
    assert_eq!(kept, Some(NamedOutput { name: OUTPUT_NAME.into(), status: 0, bytes: [OUTPUT, tree.short().as_bytes()].concat() }));
    assert_eq!(owner::<_, Option<NamedOutput>>(&mut vault, verbs::CONTRACT_OUTPUT, &read("a name no check left")), None);
    assert_eq!(owner::<_, Option<NamedOutput>>(&mut vault, verbs::CONTRACT_OUTPUT, &ContractOutputArgs { tree: base(), ..read(OUTPUT_NAME) }), None, "a tree the queue never checked");

    let outsider = vault.let_in("a member of another world", Some(elsewhere()));
    vault.give(core_pack_api::decls::grant::Holder::person(outsider.person), None, &[verbs::CONTRACT_OUTPUT], core_grant::Reach::At(elsewhere()));
    // Judged at the act's place: a repository that is not that place's is refused with the queue's declared word,
    // for a holder of the power there and for the Owner alike, and it reads the same as a repository that is not.
    assert_eq!(refused(call_as(&mut vault, &outsider.key, verbs::CONTRACT_OUTPUT, &read(OUTPUT_NAME), elsewhere())).word.as_str(), "queue.no_such_row", "another place's repository");
    assert_eq!(refused(vault.owner_frame(verbs::CONTRACT_OUTPUT, crate::frame(&read(OUTPUT_NAME), elsewhere()), elsewhere())).word.as_str(), "queue.no_such_row", "the Owner at another place");
    assert_eq!(refused(owner_answer(&mut vault, verbs::CONTRACT_OUTPUT, &ContractOutputArgs { repository: id("no repository"), ..read(OUTPUT_NAME) })).word.as_str(), "queue.no_such_row");
    let member = vault.let_in("a member", Some(home()));
    let theirs: Option<NamedOutput> = crate::done_as(call_as(&mut vault, &member.key, verbs::CONTRACT_OUTPUT, &read(OUTPUT_NAME), home()));
    assert_eq!(theirs, kept, "a member of the repository's own project reads it under the preset");
}

/// A twin of the moved head: the GREEN pointer moved under a landed batch. Green waits (it follows in the order of
/// commits, with no gap) and the batch stays landed; the step is not refused, so the line goes on: a change that
/// enters afterwards is staged on the landed head and lands.
#[test]
fn a_green_pointer_that_moved_under_a_landed_batch_holds_green_and_the_line_still_lands_the_next_change() {
    let (mut vault, repository) = checked_vault(&["checker"], &["checker:slow"]);
    let first_tree = commit_id(repository, base(), &[id("change one")]);
    let one: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    // Another holder of the pointer moves green before the queue's own advance.
    let another = id("a commit nobody queued");
    let _: PointerAdvanced = owner(&mut vault, POINTER_ADVANCE, &PointerAdvanceArgs { repository, pointer: "green".into(), expected: Some(base()), to: another });
    let (_, refusals) = vault.ticks_and_refusals(12);
    assert_eq!(refusals, vec![], "no step of the queue is refused");
    let held = status(&mut vault, repository);
    assert_eq!((held.batches[0].state, held.head, held.green), (BatchState::Landed, Some(first_tree), Some(another)), "the head carries the change; the queue's green did not follow, and the status reads the pointer where the other holder left it");
    assert_eq!(pointer(&mut vault, repository, "green").to, another);

    let two: Moved = owner(&mut vault, verbs::ENTER, &pack_merge_queue::forms::EnterArgs { base: first_tree, ..change(repository, "change two", &[], None) });
    run(&mut vault, 10);
    let after = status(&mut vault, repository);
    let state_of = |proposal: Id| after.proposals.iter().find(|row| row.proposal == proposal).expect("the proposal").state;
    assert_eq!((state_of(one.proposal), state_of(two.proposal)), (ProposalState::Landed, ProposalState::Landed));
    assert_eq!(pointer(&mut vault, repository, "head").to, commit_id(repository, first_tree, &[id("change two")]));
}

/// Sentence 7, with a check's rows: with the pack's body switched off, the Owner's erase of the repository takes
/// the verdicts of the queue's own checks and the named outputs kept for their trees (`queue.contract`), beside
/// the proposals and the batches. Every stored row is scanned.
#[test]
fn an_erase_of_the_repository_takes_the_verdicts_of_its_checks_and_their_named_outputs_with_the_body_switched_off() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 8);
    let tables = [kinds::PROPOSAL, kinds::BATCH, kinds::VERDICT, kinds::HOLD, kinds::CONTRACT];
    let of_the_queue = |vault: &mut Vault| -> Vec<String> {
        let rows = vault.stored_rows().into_iter().filter(|(key, _)| tables.contains(&key.table)).map(|(key, _)| key.table.to_string()).collect();
        vault.reopen();
        rows
    };
    let before = of_the_queue(&mut vault);
    for table in [kinds::PROPOSAL, kinds::BATCH, kinds::VERDICT, kinds::CONTRACT] {
        assert!(before.contains(&table.to_string()), "a row of {table} is stored before the erase: {before:?}");
    }
    // The log's words are content: before the erase a record of Memory's holds them, and no row of the queue's.
    let holding_the_log = vault.tables_holding(check_filler::LOG);
    vault.reopen();
    assert!(!holding_the_log.is_empty() && holding_the_log.iter().all(|table| table.starts_with("memory.")), "{holding_the_log:?}");
    // A named output's bytes are large bytes of its `queue.contract` row: stored before the erase.
    let holding_the_output = vault.large_bytes_holding(check_filler::OUTPUT);
    vault.reopen();
    assert!(!holding_the_output.is_empty(), "the named output's bytes are stored large bytes before the erase");
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &pack_merge_queue::PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    // The Owner's erase is confirmed and no tick has run: the erase is taken on by the ticks that follow, so every
    // row still stands. Then ONE tick, and the scans: the first moment the test set-up lets a test look. What this
    // proves is "gone after the first tick that follows the confirm"; that the purge is ONE commit is not proved
    // here (the set-up cannot look inside a tick: the pack's notes, sentence 7, and its need of a helper).
    vault.erase_confirmed(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, repository), home());
    assert_eq!(of_the_queue(&mut vault), before, "confirmed and not yet taken on: every row of the queue still stands");
    vault.tick_after(1_000);
    // The scan of the large bytes proves an erase at the first open after it: it comes before every other scan.
    let output_left = vault.large_bytes_holding(check_filler::OUTPUT);
    vault.reopen();
    assert_eq!(output_left, Vec::<String>::new(), "no stored large bytes hold the named output after the erase");
    assert_eq!(of_the_queue(&mut vault), Vec::<String>::new(), "no row of the queue is left");
    let still_holding = vault.tables_holding(check_filler::LOG);
    assert_eq!(still_holding, Vec::<String>::new(), "no stored row holds a word of the log after the erase");
}

/// The brief's PORT row "a real overlap becomes a task", with the REAL pack `tasks` in the vault. Two changes
/// name one file and `code-history` (its stand-in) will not commit them together; a third change touches nothing
/// of it. The refused path does not end the batch in silence: the step's receipt says `queue.held`, the two
/// overlapping changes wait for a person and name ONE task, made by `tasks.create` and read back by `tasks.get`;
/// the third change is queued again and lands. More steps make no second task. The request the queue encodes is,
/// byte for byte, the real pack's own form, and so is the answer it reads.
#[test]
fn a_real_overlap_is_handed_off_once_as_one_task_of_the_pack_tasks_and_the_change_outside_it_is_queued_again_and_lands() {
    use pack_merge_queue::overlap;
    use pack_tasks::forms as tasks;
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    // The stored entities of Memory's (a task is one), read after a close; the vault is opened again.
    let entities = |vault: &mut Vault| {
        let stored = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str() == "memory.entity").count();
        vault.reopen();
        stored
    };
    let before = entities(&mut vault);
    let [one, two] = code_stand_in::overlapping_changes();
    let shared = id("a file two changes change");
    for (name, change_id, files) in [("overlap one", Some(one), vec![shared]), ("a change that overlaps nothing", None, vec![id("its own file")]), ("overlap two", Some(two), vec![shared, id("a second file")])] {
        let mut args = change(repository, name, &[], None);
        args.files = files;
        args.change = change_id.unwrap_or(args.change);
        let _: Moved = owner(&mut vault, verbs::ENTER, &args);
    }
    let words = run_and_words(&mut vault, 10);
    assert!(words.iter().any(|word| word == "queue.held"), "the refused path is said, not ended in silence: {words:?}");
    let seen = status(&mut vault, repository);
    let of = |change: Id| seen.proposals.iter().find(|proposal| proposal.change == change).expect("the change's proposal").clone();
    let (held_one, held_two, free) = (of(one), of(two), of(id("a change that overlaps nothing")));
    assert_eq!((held_one.state, held_two.state), (ProposalState::HeldForPerson, ProposalState::HeldForPerson), "neither is refused: both wait");
    assert_eq!(held_one.held_for, held_two.held_for, "one task for one overlap");
    assert_eq!((held_one.held_for.len(), held_one.held_for[0].as_str()), (2, overlap::HELD_OVERLAP));
    assert_eq!(free.state, ProposalState::Green, "the change outside the refused path was queued again and landed");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 2, "the head moved once, for that change");
    assert_eq!(entities(&mut vault), before + 1, "one task was made");

    // The task, read through the real pack's own verb at the repository's project.
    let hex = held_one.held_for[1].strip_prefix(overlap::HELD_OVERLAP_TASK).expect("the token names the task");
    let task = Id::from_stored(&core_pack_api::base::hex::decode_vec(hex).expect("hex")).expect("an id");
    // A verb of `tasks` acts at the call's place: its frame names none.
    let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&tasks::TaskRef { task }).expect("plain data"), ..core_pack_api::ActInput::default() };
    let read: tasks::TaskSeen = crate::done_as(vault.owner_frame(pack_tasks::verbs::GET, frame, home()));
    let asked = overlap::task_for(repository, &[held_one.clone(), held_two.clone()]);
    assert_eq!((read.line.as_str(), read.state, read.assignee), (asked.line.as_str(), pack_tasks::state::TaskState::Assigned, Some(held_two.entered_by)), "held for the one who entered the later change");
    let brief = read.brief.expect("tasks.get gives the brief");
    assert_eq!((brief.objective.clone(), brief.read_first.len()), (asked.brief.objective.clone(), 3), "the repository and the two changes, by the keys of the queue's rows");
    // The task holds no copied fact: its line is one fixed sentence, and no word of it or of its brief names a
    // file, a symbol or a change of the repository (the keys it names are the queue's own).
    assert_eq!(read.line, "Reconcile changes that overlap in the merge queue");
    let said = format!("{} {brief:?}", read.line);
    for content in [shared, id("a second file"), one, two] {
        assert!(!said.contains(&content.to_hex()), "the task names no file and no change: {said}");
    }

    // One request and one answer, byte for byte against the real pack's forms.
    let real = tasks::CreateArgs {
        brief: tasks::Brief { objective: asked.brief.objective.clone(), intent: asked.brief.intent.clone(), limits: asked.brief.limits.clone(), read_first: asked.brief.read_first.clone(), done_means: asked.brief.done_means.clone(), ask_when: Vec::new() },
        assignee: asked.assignee,
        written_from: vec![core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, repository)],
        ..tasks::CreateArgs::line(&asked.line)
    };
    assert_eq!(postcard::to_allocvec(&asked).expect("plain data"), postcard::to_allocvec(&real).expect("plain data"));
    let answered = postcard::to_allocvec(&tasks::Created { task, state: pack_tasks::state::TaskState::Assigned, already_stood: false }).expect("plain data");
    assert_eq!(postcard::from_bytes::<overlap::Created>(&answered).expect("the queue reads the real answer"), overlap::Created { task, state: overlap::TaskState::Assigned, already_stood: false });

    // Handed off once: more steps make no second task and change nothing of the two.
    run(&mut vault, 6);
    let later = status(&mut vault, repository);
    assert_eq!(entities(&mut vault), before + 1);
    assert_eq!(later.proposals.iter().find(|proposal| proposal.change == one).map(|proposal| proposal.held_for.clone()), Some(held_one.held_for));
}

/// The lead's ruling on a hold's end (the old lease expired by its own clock): a hold ends at the moment its
/// declarer names, by the job armed for its row. Until then a change of another try that names a held symbol
/// waits behind it; from then on the hold orders nobody, the change is staged and lands, and the hold's row keeps
/// the declared symbols and says that it holds no longer. A moment that has passed is refused.
#[test]
fn a_hold_ends_at_the_moment_its_declarer_names_keeps_its_symbols_and_the_change_behind_it_lands() {
    use core_pack_api::rows::scope::Moment;
    use pack_merge_queue::forms::{HoldArgs, HoldMoved};
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let symbol = id("a held symbol");
    let holding = a_try(&mut vault, None, "the holding task");
    let hold = |until: u64| HoldArgs { repository, task: holding.0, held_by_try: holding.1, symbols: vec![symbol], until: Some(Moment(until)) };
    assert_eq!(refused(owner_answer(&mut vault, verbs::HOLD_DECLARE, &hold(1))).word.as_str(), "queue.input_unreadable", "an end that has passed");
    let ends = vault.now() + 6_000;
    let _: HoldMoved = owner(&mut vault, verbs::HOLD_DECLARE, &hold(ends));
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "a change of nobody's try", &[symbol], None));
    run(&mut vault, 2);
    let waiting = status(&mut vault, repository);
    assert_eq!((waiting.proposals[0].state, waiting.batches.len(), waiting.holds[0].held), (ProposalState::Queued, 0, true), "behind the hold, and not refused");
    run(&mut vault, 10);
    let after = status(&mut vault, repository);
    assert_eq!((after.holds[0].held, after.holds[0].symbols.clone(), after.holds[0].ends_at), (false, vec![symbol], Moment(ends)), "ended, the declared symbols kept");
    assert_eq!(after.proposals[0].state, ProposalState::Green, "the order was worked out again and the change landed");
}

/// What a batch owes is pinned when it is staged (the old plan was frozen with the base): the Owner empties the
/// fast list AFTER the staging, and the staged batch is still judged by the list it was staged under. Its one
/// change fails that check and goes back to its writer with the failing verdict; nothing lands. (Read from the
/// live Setting, the emptied list would owe nothing, and a batch that owes nothing must never read as a pass.)
#[test]
fn a_fast_list_emptied_after_the_staging_turns_no_red_batch_green_the_batch_is_judged_by_the_list_it_was_staged_under() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let _: () = owner(&mut vault, MARK_RED, &commit_id(repository, base(), &[id("a bad change")]));
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "a bad change", &[], None));
    run(&mut vault, 2);
    let staged = status(&mut vault, repository);
    assert_eq!((staged.batches[0].state, staged.batches[0].owes.fast.clone(), staged.batches[0].owes.width), (BatchState::Staged, vec!["checker".to_owned()], 6), "the list and the width are written with the staging");
    done(vault.set(None, keys::CHECKS_FAST, Value::List(Vec::new())), &keys::CHECKS_FAST);
    run(&mut vault, 10);
    let after = status(&mut vault, repository);
    assert_eq!(after.proposals[0].state, ProposalState::Returned, "a red stays red");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "nothing landed");
    assert_eq!(after.verdicts.iter().map(|row| row.outcome).collect::<Vec<_>>(), vec![CheckOutcome::Fail], "the pinned check ran");
}

/// The width is pinned with the staging too: two changes are staged at the width of 6 (three paths); the Owner
/// sets the width to 1 before a check ran; the batch is checked on the three paths it was staged with and lands.
#[test]
fn a_width_changed_after_the_staging_changes_nothing_for_the_staged_batch_which_lands_on_the_paths_it_was_staged_with() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    for name in ["change one", "change two"] {
        let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, name, &[], None));
    }
    run(&mut vault, 2);
    assert_eq!(status(&mut vault, repository).batches[0].paths.len(), 3);
    done(vault.set(None, keys::SPECULATION_WIDTH, Value::Int(1)), &keys::SPECULATION_WIDTH);
    run(&mut vault, 12);
    let after = status(&mut vault, repository);
    assert!(after.proposals.iter().all(|row| row.state == ProposalState::Green), "both landed: {:?}", after.proposals.iter().map(|row| row.state).collect::<Vec<_>>());
    assert_eq!(after.verdicts.len(), 3, "the three staged paths were checked, each once");
}

/// The doors: a write names a `code.repository` row AT the act's place. The Owner, who is shown every row, is
/// refused `queue.no_such_row` at another project, at the vault's level (a place that holds the repository's), and
/// for a row that is no repository (a task); nothing is written, and the same change enters at the repository's
/// own project.
#[test]
fn a_change_a_hold_and_a_step_are_refused_where_the_repository_is_not_a_code_repository_row_at_the_acts_place() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let a_task = a_try(&mut vault, None, "a task that is no repository");
    let entering = change(repository, "change one", &[], None);
    for place in [elsewhere(), core_vault::log::log_place()] {
        assert_eq!(refused(vault.owner_frame(verbs::ENTER, crate::frame(&entering, place), place)).word.as_str(), "queue.no_such_row", "entered at {place:?}");
        let drive = pack_merge_queue::forms::DriveArgs { repository, roll_back_to_green: false };
        assert_eq!(refused(vault.owner_frame(verbs::DRIVE, crate::frame(&drive, place), place)).word.as_str(), "queue.no_such_row");
        let hold = hold_of(repository, a_task, &[]);
        assert_eq!(refused(vault.owner_frame(verbs::HOLD_DECLARE, crate::frame(&hold, place), place)).word.as_str(), "queue.no_such_row");
    }
    assert_eq!(refused(owner_answer(&mut vault, verbs::ENTER, &change(a_task.0, "change one", &[], None))).word.as_str(), "queue.no_such_row", "a task is no repository");
    assert_eq!(status(&mut vault, repository).proposals.len(), 0, "nothing was written");
    let entered: Moved = owner(&mut vault, verbs::ENTER, &entering);
    assert_eq!(entered.state, ProposalState::Queued);
}

/// The door by hand, against the real pack `tasks`: a person's own `queue.drive` meets a real overlap and hands
/// it off as one task. `tasks.create` acts at the call's place, so the queue's frame names none (a person's act
/// that names a place is refused `pack.input_frame`). No tick runs: every step here is the Owner's own call.
#[test]
fn a_persons_own_queue_drive_hands_a_real_overlap_off_as_one_task_of_the_real_pack_tasks() {
    use pack_merge_queue::forms::{DriveArgs, Driven};
    use pack_merge_queue::overlap;
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let [one, two] = code_stand_in::overlapping_changes();
    for (name, change_id) in [("overlap one", one), ("overlap two", two)] {
        let mut args = change(repository, name, &[], None);
        (args.files, args.change) = (vec![id("a file two changes change")], change_id);
        let _: Moved = owner(&mut vault, verbs::ENTER, &args);
    }
    for _ in 0..2 {
        let _: Driven = owner(&mut vault, verbs::DRIVE, &DriveArgs { repository, roll_back_to_green: false });
    }
    let seen = status(&mut vault, repository);
    assert!(seen.proposals.iter().all(|row| row.state == ProposalState::HeldForPerson && row.held_for.len() == 2 && row.held_for[1].starts_with(overlap::HELD_OVERLAP_TASK)), "both wait and name the one task: {:?}", seen.proposals.iter().map(|row| row.held_for.clone()).collect::<Vec<_>>());
    assert_eq!(seen.proposals[0].held_for, seen.proposals[1].held_for);

    // The task is made FROM the repository's row: the Owner erases the repository, and a scan of every stored row
    // finds no row of the task (its entity, its facts), where one stood before the erase.
    let hex = seen.proposals[0].held_for[1].strip_prefix(overlap::HELD_OVERLAP_TASK).expect("the token names the task");
    let task = core_pack_api::base::hex::decode_vec(hex).expect("hex");
    let rows_of_the_task = |vault: &mut Vault| {
        let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.key.starts_with(&task)).map(|(key, _)| key.table.to_string()).collect::<Vec<_>>();
        vault.reopen();
        rows
    };
    assert!(rows_of_the_task(&mut vault).iter().any(|table| table == "memory.entity"), "the task's entity is stored before the erase");
    vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, repository), home());
    assert_eq!(rows_of_the_task(&mut vault), Vec::<String>::new(), "the erase of the repository took the task");
}

/// A threshold that does not fit a count is refused where it is read, and the refusal names the key: under
/// `queue.review` = `review` with `queue.review.critics` set to 4,294,967,296 (which would wrap to zero), a change
/// whose review counted NO accepting critic does not land. The step fails closed.
#[test]
fn a_review_threshold_that_does_not_fit_a_count_refuses_the_step_names_its_key_and_nothing_lands() {
    use pack_merge_queue::forms::DriveArgs;
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    done(vault.set(None, keys::REVIEW, Value::Text("review".into())), &keys::REVIEW);
    done(vault.set(None, keys::REVIEW_CRITICS, Value::Int(4_294_967_296)), &keys::REVIEW_CRITICS);
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    let (_, refusals) = vault.ticks_and_refusals(10);
    assert!(refusals.iter().any(|refusal| refusal.word.as_str() == "queue.setting_out_of_range"), "the queue's own step is refused: {refusals:?}");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "nothing landed");
    assert_eq!(status(&mut vault, repository).proposals[0].state, ProposalState::Staged);
    let refusal = refused(owner_answer(&mut vault, verbs::DRIVE, &DriveArgs { repository, roll_back_to_green: false }));
    assert_eq!(refusal.word.as_str(), "queue.setting_out_of_range");
    assert!(refusal.why.contains("queue.review.critics"), "the refusal names the key: {}", refusal.why);
}

/// Under the queue's OWN scheduled check, a filler reads a named output through `queue.contract.output`: the
/// nested read is judged under every holder on the way, the queue's own Grant too, and that Grant names the read.
/// The filler of this test reads the base's list before it answers and fails its check when the read is refused;
/// no test gives a power. Where no list is kept yet the read answers `None`, and the check passes and lands.
#[test]
fn a_filler_reads_a_named_output_through_the_queues_read_verb_inside_the_queues_own_scheduled_check() {
    let (mut vault, repository) = checked_vault(&["checker:reads_the_list"], &[]);
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 8);
    let seen = status(&mut vault, repository);
    assert_eq!(seen.verdicts.iter().map(|row| (row.item.as_str(), row.outcome, row.person_sees.clone())).collect::<Vec<_>>(), vec![("checker:reads_the_list", CheckOutcome::Pass, Vec::new())], "the filler's nested read was done");
    assert_eq!(seen.proposals[0].state, ProposalState::Green);
}

/// The window between a nested move of the head and the step's own rows, as the next step meets it: the head
/// names the commit of the batch's first prefix and no row of the queue says so (a stop after the move and before
/// the step's commit leaves exactly this; so does a person's yes to a held move). The step reads the real head
/// through `code-history` before it asks for anything: the first prefix is settled from the pointer, no move is
/// asked for it again, and the second prefix lands once. (Without the read the move expects the base, is refused
/// `code.pointer_moved`, and the batch ends.) The host itself cannot be stopped inside one call from a pack's test.
#[test]
fn a_head_that_already_carries_a_prefix_the_rows_do_not_know_is_settled_from_the_pointer_and_the_rest_lands_once() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let (first, full) = (commit_id(repository, base(), &[id("change one")]), commit_id(repository, base(), &[id("change one"), id("change two")]));
    let _: () = owner(&mut vault, SET_UNDECIDED, &(full, true));
    for name in ["change one", "change two"] {
        let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, name, &[], None));
    }
    run(&mut vault, 8);
    let staged = status(&mut vault, repository);
    assert_eq!((staged.batches[0].state, staged.batches[0].landed_through, staged.head), (BatchState::Staged, 0, Some(base())));
    let _: PointerAdvanced = owner(&mut vault, POINTER_ADVANCE, &PointerAdvanceArgs { repository, pointer: "head".into(), expected: Some(base()), to: first });
    let _: () = owner(&mut vault, SET_UNDECIDED, &(full, false));
    run(&mut vault, 10);
    let after = status(&mut vault, repository);
    assert_eq!(after.batches.iter().map(|batch| (batch.state, batch.landed, batch.landed_through)).collect::<Vec<_>>(), vec![(BatchState::Green, Some(full), 2)], "settled from the pointer, then landed");
    assert!(after.proposals.iter().all(|row| row.state == ProposalState::Green));
    assert_eq!(pointer(&mut vault, repository, "head"), code_stand_in::PointerRow { to: full, moves: 3 }, "the set-up, the move the rows did not know, the second prefix: no prefix moved twice");
}

/// The twin of the test above on the second pointer. Green's move is a nested act that is applied apart from the
/// step's rows: after a stop between the two, or a person's yes to a held move, green already names the landed
/// commit and the rows do not know. The step reads the real green first and settles from it once the slow check
/// passed: the batch turns green and no second move is asked for. (Before, that move was refused
/// `code.pointer_moved` at every step and the batch stayed landed for good, with every later batch behind it.)
#[test]
fn a_green_pointer_that_already_names_the_landed_commit_is_settled_from_the_pointer_and_green_moves_no_second_time() {
    let (mut vault, repository) = checked_vault(&["checker"], &["checker:slow"]);
    let tree = commit_id(repository, base(), &[id("change one")]);
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    // The move the rows do not know: green names the commit the batch is about to land.
    let _: PointerAdvanced = owner(&mut vault, POINTER_ADVANCE, &PointerAdvanceArgs { repository, pointer: "green".into(), expected: Some(base()), to: tree });
    let words = run_and_words(&mut vault, 12);
    assert_eq!(words.iter().filter(|word| word.as_str() == "queue.landed" || word.as_str() == "queue.green").collect::<Vec<_>>(), vec!["queue.landed", "queue.green"], "the receipts say that it landed and turned green, once each");
    let after = status(&mut vault, repository);
    assert_eq!((after.batches[0].state, after.batches[0].landed, after.head, after.green), (BatchState::Green, Some(tree), Some(tree), Some(tree)), "settled from the pointer");
    assert!(after.proposals.iter().all(|row| row.state == ProposalState::Green));
    assert_eq!(after.verdicts.iter().filter(|row| row.phase == CheckPhase::Slow).map(|row| row.outcome).collect::<Vec<_>>(), vec![CheckOutcome::Pass], "the pointer's word alone turned nothing green: the slow check passed first");
    assert_eq!(pointer(&mut vault, repository, "green"), code_stand_in::PointerRow { to: tree, moves: 2 }, "the set-up and the move the rows did not know: the queue asked for no second move");
}

/// The old rule of the contract review (old `merge_queue/contract_review.rs`, fix 4365): a red batch is held
/// BEFORE its diagnosis while a removed public name on one of its paths waits for a person. The queue's own work
/// returns nothing: the change waits for a person and says which name was removed. A person's own step is the
/// decision that lets the diagnosis run; it turns no verdict: the bad change goes back to its writer with its
/// failing verdict AND with the reason, the verdict stays red, and nothing lands.
#[test]
fn a_removed_public_name_on_a_red_verdict_is_asked_of_a_person_before_the_diagnosis_whose_step_releases_it_and_the_verdict_stays_red() {
    use pack_merge_queue::forms::{DriveArgs, Driven, Step};
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let tree = commit_id(repository, base(), &[id("a bad change")]);
    let _: () = owner(&mut vault, MARK_RED, &tree);
    let _: () = owner(&mut vault, MARK_FOR_A_PERSON, &tree);
    let entered: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "a bad change", &[], None));
    run(&mut vault, 10);
    let asked = status(&mut vault, repository);
    assert_eq!((asked.proposals[0].state, asked.proposals[0].held_for.clone(), asked.proposals[0].returned_with), (ProposalState::HeldForPerson, vec![REMOVED_NAME.to_owned()], None), "asked of a person before any diagnosis: nothing is returned by the queue's own work");
    assert_eq!((asked.batches[0].state, asked.batches[0].quarantine.is_some()), (BatchState::Staged, false), "the red batch is not diagnosed");
    // No yes turns the red verdict: the person's landing is refused.
    assert_eq!(refused(owner_answer(&mut vault, verbs::LAND_REVIEWED, &ProposalRef { repository, proposal: entered.proposal })).word.as_str(), "queue.not_ready");

    let released: Driven = owner(&mut vault, verbs::DRIVE, &DriveArgs { repository, roll_back_to_green: false });
    assert_eq!(released.step, Step::Diagnosed, "the person's own step lets the diagnosis run");
    let seen = status(&mut vault, repository);
    let returned = &seen.proposals[0];
    assert_eq!((returned.state, returned.held_for.clone(), returned.returned_with.is_some()), (ProposalState::Returned, vec![REMOVED_NAME.to_owned()], true));
    assert_eq!(seen.verdicts.iter().map(|row| row.outcome).collect::<Vec<_>>(), vec![CheckOutcome::Fail], "the verdict stays red");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "nothing landed");
}

/// The pace (`queue.drive.every`): the next step of a repository is taken not before the key's value has passed.
/// Two changes entered inside one wait make ONE step, not two; a check whose filler answers "no verdict" is asked
/// once inside one wait, whatever the number of ticks, and a second time after it.
#[test]
fn inside_one_wait_of_queue_drive_every_a_repository_takes_one_step_and_an_undecided_check_is_asked_once_and_after_it_twice() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    done(vault.set(None, keys::DRIVE_EVERY, Value::Int(60_000)), &keys::DRIVE_EVERY);
    let tree = commit_id(repository, base(), &[id("change one")]);
    let _: () = owner(&mut vault, SET_UNDECIDED, &(tree, true));
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change two", &[], None));
    run(&mut vault, 4);
    assert!(status(&mut vault, repository).batches.is_empty(), "no step is taken before the wait has passed");
    vault.tick_after(61_000);
    run(&mut vault, 4);
    assert_eq!(status(&mut vault, repository).batches.iter().map(|batch| batch.state).collect::<Vec<_>>(), vec![BatchState::Queued], "two acts of intake, one step: the batch is formed and not staged yet");
    // The second step stages the batch, the third asks for the check of its first path.
    vault.tick_after(61_000);
    vault.tick_after(61_000);
    run(&mut vault, 6);
    assert_eq!(runs(&mut vault).iter().sum::<u32>(), 1, "inside one wait the filler is called once, at whatever number of ticks");
    vault.tick_after(61_000);
    run(&mut vault, 6);
    assert_eq!(runs(&mut vault).iter().sum::<u32>(), 2, "and a second time after the wait");
    // The undecided check itself is asked again at that pace too, once the other paths were asked for.
    vault.tick_after(61_000);
    vault.tick_after(61_000);
    run(&mut vault, 6);
    assert_eq!(runs(&mut vault).iter().sum::<u32>(), 4, "one call for each wait that passed, the undecided check's second among them");
}

/// The verified chain: every landed batch's base is a commit the queue's rows know. After green names G, the head
/// is moved from outside to a commit X that no check of the queue saw. A change that enters then is NOT staged on
/// X: it waits for a person and says that the base moved; no batch is formed, and green goes on naming G. (Before,
/// the change was staged on X and landed, and green was moved to X's descendant on the change's passes alone.)
#[test]
fn after_green_names_a_commit_a_head_moved_from_outside_is_no_base_of_a_batch_the_change_waits_and_green_names_no_descendant_of_it() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 12);
    let green = commit_id(repository, base(), &[id("change one")]);
    assert_eq!((status(&mut vault, repository).batches[0].state, pointer(&mut vault, repository, "green").to), (BatchState::Green, green));
    let outside = id("a commit moved in from outside");
    let _: PointerAdvanced = owner(&mut vault, POINTER_ADVANCE, &PointerAdvanceArgs { repository, pointer: "head".into(), expected: Some(green), to: outside });

    let two: Moved = owner(&mut vault, verbs::ENTER, &pack_merge_queue::forms::EnterArgs { base: green, ..change(repository, "change two", &[], None) });
    run(&mut vault, 12);
    let after = status(&mut vault, repository);
    let waiting = after.proposals.iter().find(|row| row.proposal == two.proposal).expect("the second change");
    assert_eq!((waiting.state, waiting.held_for.clone(), after.batches.len()), (ProposalState::HeldForPerson, vec!["base_moved".to_owned()], 1), "the change waits for a person; no batch was formed on the outside commit");
    assert_eq!((pointer(&mut vault, repository, "head").to, pointer(&mut vault, repository, "green").to), (outside, green), "nothing landed on the outside commit, and green names the commit the checks saw");
}

/// The pointer first, for a roll-back: its move of the head is a nested act applied apart from the queue's rows.
/// Here the head already names the commit green names (the roll-back's move landed) and the rows still call the
/// batch landed. A roll-back then compares the live head, settles the suffix ONCE and asks for no move that
/// expects the abandoned head; the queue's own later steps turn nothing of that suffix green. (Before, the move
/// expected the head the rows named and was refused `code.pointer_moved`: the suffix could not be settled.)
#[test]
fn a_roll_back_whose_move_of_the_head_landed_while_the_rows_did_not_is_settled_once_from_the_live_pointers_with_no_second_move() {
    use pack_merge_queue::forms::{DriveArgs, Driven, Step};
    // The slow check names a filler that is not installed: it could not run, so the landed batch waits for green.
    let (mut vault, repository) = checked_vault(&["checker"], &["absent:slow"]);
    let entered: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 12);
    let tree = commit_id(repository, base(), &[id("change one")]);
    assert_eq!((status(&mut vault, repository).batches[0].state, pointer(&mut vault, repository, "head")), (BatchState::Landed, code_stand_in::PointerRow { to: tree, moves: 2 }));
    // The move of a roll-back, with no row of the queue's written.
    let _: PointerAdvanced = owner(&mut vault, POINTER_ADVANCE, &PointerAdvanceArgs { repository, pointer: "head".into(), expected: Some(tree), to: base() });

    let settled: Driven = owner(&mut vault, verbs::DRIVE, &DriveArgs { repository, roll_back_to_green: true });
    let after = status(&mut vault, repository);
    let change_one = after.proposals.iter().find(|row| row.proposal == entered.proposal).expect("the change");
    assert_eq!((settled.step, after.batches[0].state, change_one.state), (Step::RolledBack, BatchState::RolledBack, ProposalState::Queued), "settled from the live head: the batch is rolled back and its change is queued again");
    assert_eq!((pointer(&mut vault, repository, "head"), pointer(&mut vault, repository, "green")), (code_stand_in::PointerRow { to: base(), moves: 3 }, code_stand_in::PointerRow { to: base(), moves: 1 }), "no second move of the head, and green never moved");
    let again: Driven = owner(&mut vault, verbs::DRIVE, &DriveArgs { repository, roll_back_to_green: true });
    assert_eq!((again.step, pointer(&mut vault, repository, "head").moves), (Step::Idle, 3), "settled once: a second roll-back finds nothing to do");
}

/// An undecided slow check is parked: it holds green and nothing else. The first change lands and its slow check
/// has not decided; a second change that enters then is formed, staged, checked and LANDS while green still waits
/// and the slow check is still asked again at the pace. When the filler decides, green follows both in order.
/// (Before, every step ended on asking the undecided slow check again, and no later change was ever taken.)
#[test]
fn while_green_waits_for_a_slow_check_that_has_not_decided_a_second_change_is_checked_and_lands() {
    let (mut vault, repository) = checked_vault(&["checker"], &["checker:slow"]);
    let first = commit_id(repository, base(), &[id("change one")]);
    let _: () = owner(&mut vault, SET_SLOW_UNDECIDED, &(first, true));
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 12);
    assert_eq!((status(&mut vault, repository).batches[0].state, pointer(&mut vault, repository, "head").to, pointer(&mut vault, repository, "green").to), (BatchState::Landed, first, base()), "the first change landed and green waits for its slow check");

    let two: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change two", &[], None));
    run(&mut vault, 14);
    let second = commit_id(repository, first, &[id("change two")]);
    let waiting = status(&mut vault, repository);
    assert_eq!(waiting.proposals.iter().find(|row| row.proposal == two.proposal).expect("the second change").state, ProposalState::Landed, "the second change landed while green waits");
    assert_eq!((pointer(&mut vault, repository, "head"), pointer(&mut vault, repository, "green")), (code_stand_in::PointerRow { to: second, moves: 3 }, code_stand_in::PointerRow { to: base(), moves: 1 }), "the head carries both changes; green has not moved");
    let slow = waiting.verdicts.iter().find(|row| row.phase == CheckPhase::Slow).expect("the slow verdict");
    assert_eq!((slow.outcome, slow.tree), (CheckOutcome::NoVerdict, first), "the slow check is still undecided");

    let _: () = owner(&mut vault, SET_SLOW_UNDECIDED, &(first, false));
    run(&mut vault, 14);
    let green = status(&mut vault, repository);
    assert!(green.batches.iter().all(|batch| batch.state == BatchState::Green), "green follows both, in the order of commits: {:?}", green.batches.iter().map(|batch| batch.state).collect::<Vec<_>>());
    assert_eq!(pointer(&mut vault, repository, "green"), code_stand_in::PointerRow { to: second, moves: 3 });
}

/// A red first group of a split request. Sixty-four changes are one request of two groups (a mask is 63 wide); the
/// last change of the first group is bad. It goes back to its writer; the survivors of the first group take that
/// group's place in the line, are staged before the group that follows, and land; then the following group is
/// staged on the head the survivors reached, and lands. (Before, the following group, formed earlier than the
/// survivors' batch, was taken first, waited for the survivors, and the survivors were never staged.)
#[test]
fn a_red_first_group_of_a_split_request_its_survivors_take_its_place_in_the_line_and_the_group_that_follows_lands() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    for (key, value) in [(keys::SPECULATION_WIDTH, 1), (keys::CHECKS_AT_ONCE, 64)] {
        done(vault.set(None, key.clone(), Value::Int(value)), &key);
    }
    for n in 0..64 {
        let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, &format!("change {n}"), &[], None));
    }
    run(&mut vault, 1);
    let formed = status(&mut vault, repository);
    let first_group = formed.batches.iter().position(|batch| batch.follows.is_none()).expect("the first group");
    assert_eq!((formed.batches.len(), formed.batches[first_group].proposals.len()), (2, 63), "one request, two groups");
    let (in_order, follower) = (changes_in_batch_order(&formed, first_group), changes_in_batch_order(&formed, 1 - first_group));
    let _: () = owner(&mut vault, MARK_RED, &commit_id(repository, base(), &in_order));

    run(&mut vault, 160);
    let after = status(&mut vault, repository);
    let state_of = |change: Id| after.proposals.iter().find(|row| row.change == change).expect("the proposal").state;
    assert_eq!(state_of(in_order[62]), ProposalState::Returned, "the bad change went back to its writer");
    assert!(in_order[..62].iter().all(|change| state_of(*change) == ProposalState::Green), "the survivors of the first group landed");
    assert_eq!(state_of(follower[0]), ProposalState::Green, "and the group that followed it landed after them");
    let survivors_head = commit_id(repository, base(), &in_order[..62]);
    assert_eq!(pointer(&mut vault, repository, "head").to, commit_id(repository, survivors_head, &follower), "the following group was staged on the head the survivors reached");
}

/// A filler's word that its fence was proved is data: the verdict's row of a scheduled check keeps the fence's
/// name and says "not proved", as the row of a recorded check does. (The test filler claims a proved fence with
/// every answer; nothing authenticates a fence until the runner is built.)
#[test]
fn a_fillers_claim_that_its_fence_was_proved_is_kept_as_a_name_and_recorded_as_not_proved() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 6);
    let seen = status(&mut vault, repository);
    assert_eq!(seen.verdicts.iter().map(|row| (row.outcome, row.fence.clone())).collect::<Vec<_>>(), vec![(CheckOutcome::Pass, pack_merge_queue::forms::Fence { name: "a-test-fence".into(), proved: false })]);
}

/// A verdict stands for the request it was asked for (the old inputs named their candidate's batch): it is found
/// again for no other request's landing, though the tree is the same. A change lands on its fast check's pass; the
/// landing is rolled back by hand; the change is formed into a batch of a NEW request on the same base, with the
/// same tree. Its check is asked for again, and the earlier request's pass lands nothing by itself. (Before, the
/// earlier row was found again by its tree and inputs and the change landed with no check of its own.)
#[test]
fn a_verdict_asked_for_one_request_is_not_found_again_for_the_landing_of_another_request_on_the_same_tree() {
    use pack_merge_queue::forms::{DriveArgs, Driven, Step};
    // The slow check names a filler that is not installed: the landed batch waits for green and can be rolled back.
    let (mut vault, repository) = checked_vault(&["checker"], &["absent:slow"]);
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 12);
    let tree = commit_id(repository, base(), &[id("change one")]);
    assert_eq!((status(&mut vault, repository).batches[0].state, runs(&mut vault)), (BatchState::Landed, vec![1]), "landed on one fast check");
    let back: Driven = owner(&mut vault, verbs::DRIVE, &DriveArgs { repository, roll_back_to_green: true });
    assert_eq!(back.step, Step::RolledBack);

    run(&mut vault, 12);
    let after = status(&mut vault, repository);
    assert_eq!(after.batches.iter().filter(|batch| batch.state == BatchState::Landed).count(), 1, "the change landed again, in a batch of a new request: {:?}", after.batches.iter().map(|batch| batch.state).collect::<Vec<_>>());
    assert_eq!(runs(&mut vault), vec![2], "the fast check of the same tree was asked for again, for the new request");
    let passes: Vec<Id> = after.verdicts.iter().filter(|row| row.phase == CheckPhase::Fast && row.outcome == CheckOutcome::Pass && row.tree == tree).map(|row| row.inputs).collect();
    assert!(passes.len() == 2 && passes[0] != passes[1], "one verdict for each request, each bound to its own inputs: {passes:?}");
    assert_eq!(pointer(&mut vault, repository, "head"), code_stand_in::PointerRow { to: tree, moves: 4 }, "the set-up, the landing, the roll-back, the second landing");
}
