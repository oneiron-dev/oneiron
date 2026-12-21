//! What only two machines that have not met can show. Rule: the same rows give the same state on every machine,
//! nothing is decided by the order of arrival or by a machine's own clock, and what a read has shown as settled
//! or finished is not undone unsaid. Each test pairs the second machine of the one test set-up, acts on both before
//! they meet, exchanges, and reads BOTH machines.

use super::harness::{HOUR_MS, Tasks, hanging, hex, project, yes_or_no};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::scope::Moment;
use pack_tasks::forms::{AnswerArgs, Answered, AskArgs, AskSpec, Asked, AssignArgs, CreateArgs, Fact, FactRow, FinishArgs, Moved, NoteArgs, Outcome, ReportArgs, Settled, TaskRef, TaskSeen, TaskState};
use pack_tasks::{kinds, verbs, words};
use proofs_host::Vault;
use std::collections::BTreeSet;

fn get(vault: &mut Vault, who: &super::harness::Member, task: Id) -> TaskSeen {
    vault.done_by(Some(who.key), verbs::GET, &TaskRef { task }, project())
}

/// The bodies of the stored settlement rows of one ask on one machine (the vault is open again after).
fn stored_settlements(vault: &mut Vault, ask: Id) -> Vec<Vec<u8>> {
    let rows = vault.stored_rows();
    vault.reopen();
    rows.into_iter().filter(|(key, _)| key.table == kinds::SETTLEMENT && key.key.starts_with(&ask.to_stored())).map(|(_, row)| row.body).collect()
}

/// Sentence 2 on two machines, by the old fold's rule: two members take one open task on machines that have not
/// met, and one of them FINISHES before they meet. When they meet the two takes are a fork that is said on both
/// machines: the state names both, nobody is picked by a stamp, the finished work is kept and shown, and no move
/// but the owner's goes on. The owner's `tasks.assign` writes on the fork and resolves it.
#[test]
fn two_takes_on_two_machines_that_have_not_met_are_a_fork_that_names_both_the_work_one_finished_before_they_met_is_kept_and_shown_and_the_owners_assign_resolves_it() {
    let mut tasks = Tasks::open();
    let (ann, bea, cal) = (tasks.member("Ann", Some(project())), tasks.member("Bea", Some(project())), tasks.member("Cal", Some(project())));
    let task = tasks.create(Some(&ann), &CreateArgs { open_to_take: Some(true), ..CreateArgs::line("water the seedlings") });
    let mut second = tasks.vault.pair_a_second_machine();
    tasks.vault.give_a_full_copy(&mut second);
    second.reopen();
    let finish = |result: &str| FinishArgs { task, attempt: None, result: result.into(), behind: None, judged: None };
    assert_eq!(tasks.moved(Some(&bea), verbs::TAKE, &TaskRef { task }).state, TaskState::Taken);
    assert_eq!(tasks.moved(Some(&bea), verbs::FINISH, &finish("watered, both trays")).state, TaskState::Done, "the first machine reads the task as done before the machines meet");
    tasks.vault.tick_after(1_000);
    let later: Moved = second.done_by(Some(cal.key), verbs::TAKE, &TaskRef { task }, project());
    assert_eq!(later.state, TaskState::Taken, "the second machine has not met the first take");
    tasks.vault.exchange_with(&mut second);
    for machine in [&mut tasks.vault, &mut second] {
        let seen = get(machine, &ann, task);
        let fork = seen.fork.expect("two takes that met are a fork");
        assert_eq!((seen.state, seen.assignee, seen.holder, BTreeSet::from([fork.0, fork.1])), (TaskState::Forked, None, None, BTreeSet::from([bea.id, cal.id])), "the fork is said and names both; nobody is picked by a stamp");
        let kept = seen.result.expect("the work finished before the fork was seen is kept and shown");
        assert_eq!((kept.by, kept.outcome, kept.text.as_str()), (bea.id, Outcome::Done, "watered, both trays"));
        let refusal = proofs_host::refused(machine.call_as(&cal.key, verbs::FINISH, &finish("watered"), project()));
        assert!(refusal.word == words::ASSIGNMENT_FORK && refusal.why.contains(&hex(bea.id)) && refusal.why.contains(&hex(cal.id)), "a move of either names the fork and both: {}", refusal.why);
    }
    // The owner's word resolves it: `tasks.assign` writes on a fork, and what Bea finished closes the task.
    assert_eq!(tasks.moved(Some(&ann), verbs::ASSIGN, &AssignArgs { task, to: bea.id }).state, TaskState::Done);
    tasks.vault.exchange_with(&mut second);
    for machine in [&mut tasks.vault, &mut second] {
        let seen = get(machine, &ann, task);
        assert_eq!((seen.state, seen.assignee, seen.fork, seen.result.map(|result| result.by)), (TaskState::Done, Some(bea.id), None, Some(bea.id)), "resolved on both machines, with the finished work");
    }
}

/// Sentence 3 on two machines: an ask settles ONCE. The settlement one machine wrote IS the state on the other once
/// it arrived: a word given there later is kept and changes nothing, its cutoff writes nothing, and the stored row
/// is the same bytes as before. Words that only MEET at the exchange leave the ask answered and not yet settled, the
/// same on both machines, until ONE act settles it (here the first machine's cutoff). NOT walked, because it does
/// not hold yet (need TASK-ONE-SETTLER): two machines that have not met and each settle the same ask.
#[test]
fn a_settlement_that_arrived_is_the_state_a_word_given_later_on_the_other_machine_changes_nothing_and_words_that_only_meet_leave_the_ask_answered_and_not_yet_settled_until_one_act_settles_it() {
    let mut tasks = Tasks::open();
    let (ann, bea, cal) = (tasks.member("Ann", Some(project())), tasks.member("Bea", Some(project())), tasks.member("Cal", Some(project())));
    let by_the_first = tasks.ask_first(Some(&ann), "shall the beds be dug this week?", &[bea.id, cal.id]);
    // A collection: no rule, a word of everyone asked, until one hour from now.
    let spec = AskSpec { decide: None, ..yes_or_no("shall the hedge be cut this week?", &[bea.id, cal.id], Some(Moment(tasks.vault.now() + HOUR_MS))) };
    let collected: Id = tasks.done::<_, Asked>(Some(&ann), verbs::ASK, &AskArgs { task: None, spec }).ask;
    let mut second = tasks.vault.pair_a_second_machine();
    tasks.vault.give_a_full_copy(&mut second);
    second.reopen();
    let answer = |ask: Id, option: &str| AnswerArgs { ask, option: option.into(), evidence: Vec::new(), text: None };
    // On the first machine Bea says yes to both: the first ask settles there, the collection waits for Cal.
    let settled: Answered = tasks.done(Some(&bea), verbs::ANSWER, &answer(by_the_first, "yes"));
    let waits: Answered = tasks.done(Some(&bea), verbs::ANSWER, &answer(collected, "yes"));
    assert_eq!(((settled.state, settled.counted), (waits.state, waits.counted)), ((TaskState::Settled, true), (TaskState::Asked, true)));
    tasks.vault.tick_after(1_000);
    // On the second machine, which has met neither word, Cal says no to the collection: one word of two there too.
    let apart: Answered = second.done_by(Some(cal.key), verbs::ANSWER, &answer(collected, "no"), project());
    assert_eq!((apart.state, apart.counted), (TaskState::Asked, true));
    tasks.vault.exchange_with(&mut second);
    let yes = Some(Settled::Decided { option: "yes".into() });
    let written_once = stored_settlements(&mut tasks.vault, by_the_first);
    assert_eq!(written_once.len(), 1);
    for machine in [&mut tasks.vault, &mut second] {
        let seen = get(machine, &ann, by_the_first);
        assert_eq!((seen.state, seen.ask.expect("the ask").settlement), (TaskState::Settled, yes.clone()), "the settlement that arrived is the state");
        let seen = get(machine, &ann, collected);
        let read = seen.ask.expect("the ask");
        assert_eq!((seen.state, read.settlement, read.words.iter().filter(|word| word.counted).count()), (TaskState::Asked, None, 2), "the words met and no act settled: answered and not yet settled, the same on both machines");
        assert_eq!(stored_settlements(machine, collected), Vec::<Vec<u8>>::new(), "a read writes no settlement");
    }
    // A word that comes later, on the machine that did not settle: kept, not counted, and the settlement stands.
    let later: Answered = second.done_by(Some(cal.key), verbs::ANSWER, &answer(by_the_first, "no"), project());
    assert_eq!((later.state, later.counted), (TaskState::Settled, false));
    // The first machine passes "until": its cutoff settles the collection once, with the words that stand.
    tasks.vault.tick_after(2 * HOUR_MS);
    tasks.vault.ticks(2);
    tasks.vault.exchange_with(&mut second);
    second.ticks(2);
    tasks.vault.exchange_with(&mut second);
    let mut read_on = Vec::new();
    for machine in [&mut tasks.vault, &mut second] {
        let first = get(machine, &ann, by_the_first).ask.expect("the ask");
        assert_eq!((first.settlement, first.words.len(), first.words.iter().filter(|word| word.counted).map(|word| word.by).collect::<Vec<_>>()), (yes.clone(), 2, vec![bea.id]), "the later word is kept and changed nothing");
        assert_eq!(stored_settlements(machine, by_the_first), written_once, "the one settlement row is the bytes it was written as");
        let seen = get(machine, &ann, collected);
        let settlement = seen.ask.expect("the ask").settlement;
        assert!(seen.state == TaskState::Settled && matches!(&settlement, Some(Settled::Collected { words }) if words.len() == 2), "one act settled the collection with both words: {settlement:?}");
        read_on.push((settlement, stored_settlements(machine, collected)));
    }
    assert_eq!(read_on[0], read_on[1], "both machines read and hold the same one settlement");
    assert_eq!(read_on[0].1.len(), 1);
}

/// A cancel on a FORK is the owner's other word on it ("its owner resolves it, or cancels the task"). Two takes meet
/// as a fork and the owner cancels on one machine: after the exchange BOTH machines read the task as cancelled, the
/// owner's assign and reassign are no move from there (so no read offers them), a second cancel is refused as on
/// any cancelled task, and a taker's move is told the state.
#[test]
fn a_cancel_on_a_forked_task_reads_as_cancelled_on_both_machines_the_owners_assign_is_then_no_move_and_a_second_cancel_is_refused_as_on_any_cancelled_task() {
    let mut tasks = Tasks::open();
    let (ann, bea, cal) = (tasks.member("Ann", Some(project())), tasks.member("Bea", Some(project())), tasks.member("Cal", Some(project())));
    let task = tasks.create(Some(&ann), &CreateArgs { open_to_take: Some(true), ..CreateArgs::line("net the cherry tree") });
    let mut second = tasks.vault.pair_a_second_machine();
    tasks.vault.give_a_full_copy(&mut second);
    second.reopen();
    assert_eq!(tasks.moved(Some(&bea), verbs::TAKE, &TaskRef { task }).state, TaskState::Taken);
    tasks.vault.tick_after(1_000);
    let apart: Moved = second.done_by(Some(cal.key), verbs::TAKE, &TaskRef { task }, project());
    assert_eq!(apart.state, TaskState::Taken);
    tasks.vault.exchange_with(&mut second);
    assert_eq!((get(&mut tasks.vault, &ann, task).state, get(&mut second, &ann, task).state), (TaskState::Forked, TaskState::Forked));
    let cancel = NoteArgs { task, text: String::new(), attempt: None };
    assert_eq!(tasks.moved(Some(&ann), verbs::CANCEL, &cancel).state, TaskState::Cancelled);
    tasks.vault.exchange_with(&mut second);
    for machine in [&mut tasks.vault, &mut second] {
        let seen = get(machine, &ann, task);
        assert_eq!((seen.state, seen.assignee, seen.holder), (TaskState::Cancelled, None, None), "a cancelled fork reads as cancelled");
        for verb in [verbs::ASSIGN, verbs::REASSIGN, verbs::CANCEL] {
            let refusal = if verb == verbs::CANCEL { proofs_host::refused(machine.call_as(&ann.key, verb.clone(), &cancel, project())) } else { proofs_host::refused(machine.call_as(&ann.key, verb.clone(), &AssignArgs { task, to: bea.id }, project())) };
            assert!(refusal.word == words::NOT_IN_THAT_STATE && refusal.why.contains("cancelled"), "{verb} is no move from a cancelled fork: {} {}", refusal.word, refusal.why);
        }
        let refusal = proofs_host::refused(machine.call_as(&bea.key, verbs::FINISH, &FinishArgs { task, attempt: None, result: "netted".into(), behind: None, judged: None }, project()));
        assert!(refusal.word == words::NOT_HOLDER && refusal.why.contains("cancelled"), "a taker's move is told the state: {} {}", refusal.word, refusal.why);
    }
    // A fork with work one taker FINISHED before the takes met: the cancel does not undo a result that landed before
    // it. Its answer says so, and both machines read the task as done, with that work.
    let kept = tasks.create(Some(&ann), &CreateArgs { open_to_take: Some(true), ..CreateArgs::line("prune the plum tree") });
    tasks.vault.exchange_with(&mut second);
    tasks.moved(Some(&bea), verbs::TAKE, &TaskRef { task: kept });
    assert_eq!(tasks.moved(Some(&bea), verbs::FINISH, &FinishArgs { task: kept, attempt: None, result: "pruned".into(), behind: None, judged: None }).state, TaskState::Done);
    let _: Moved = second.done_by(Some(cal.key), verbs::TAKE, &TaskRef { task: kept }, project());
    tasks.vault.exchange_with(&mut second);
    tasks.vault.tick_after(1_000);
    assert_eq!(get(&mut tasks.vault, &ann, kept).state, TaskState::Forked);
    assert_eq!(tasks.moved(Some(&ann), verbs::CANCEL, &NoteArgs { task: kept, text: String::new(), attempt: None }).state, TaskState::Done, "the cancel answers the state the task then reads as");
    tasks.vault.exchange_with(&mut second);
    for machine in [&mut tasks.vault, &mut second] {
        let seen = get(machine, &ann, kept);
        assert_eq!((seen.state, seen.result.map(|result| (result.by, result.text))), (TaskState::Done, Some((bea.id, "pruned".to_string()))), "a result that landed before the cancel stands, on a fork too");
    }
}

/// The same rule for a reassign that has not met an accept: the owner assigned Bea, Bea accepts on one machine, and
/// on the other the owner, who has not met her try, reassigns to Cal. When they meet Cal stands, Bea's open try is
/// closed by the fold, and Cal's accept counts and holds on both machines.
#[test]
fn a_reassign_that_meets_the_first_assignees_accept_closes_her_open_try_and_the_new_assignee_accepts_and_holds_the_task() {
    let mut tasks = Tasks::open();
    let (ann, bea, cal) = (tasks.member("Ann", Some(project())), tasks.member("Bea", Some(project())), tasks.member("Cal", Some(project())));
    let task = tasks.create(Some(&ann), &CreateArgs { assignee: Some(bea.id), ..CreateArgs::line("clean the water butt") });
    let mut second = tasks.vault.pair_a_second_machine();
    tasks.vault.give_a_full_copy(&mut second);
    second.reopen();
    let accepted: Moved = second.done_by(Some(bea.key), verbs::ACCEPT, &TaskRef { task }, project());
    assert_eq!(accepted.state, TaskState::Taken);
    assert_eq!(tasks.moved(Some(&ann), verbs::REASSIGN, &AssignArgs { task, to: cal.id }).state, TaskState::Assigned);
    tasks.vault.exchange_with(&mut second);
    let held: Moved = tasks.moved(Some(&cal), verbs::ACCEPT, &TaskRef { task });
    tasks.vault.exchange_with(&mut second);
    for machine in [&mut tasks.vault, &mut second] {
        let seen = get(machine, &ann, task);
        assert_eq!((seen.state, seen.assignee, seen.holder, seen.attempt), (TaskState::Taken, Some(cal.id), Some(cal.id), held.attempt), "the new assignee's accept counts: the replaced one's open try does not stand in its way");
        let refusal = proofs_host::refused(machine.call_as(&bea.key, verbs::FINISH, &FinishArgs { task, attempt: None, result: "cleaned".into(), behind: None, judged: None }, project()));
        assert!(refusal.word == words::NOT_HOLDER && refusal.why.contains(&hex(cal.id)), "the replaced one is told who holds the task: {} {}", refusal.word, refusal.why);
    }
}

/// An owner's assign that meets a take: the owner assigns Bea on one machine and Cal, who has not met it, takes on
/// the other. When they meet the assign stands and the fold closes Cal's try in the same reading: it is never the
/// open try, Cal's moves are refused and told who holds the task, and Bea's try follows no try of Cal's. Bea
/// accepts, works, gives back, accepts again and finishes, and both machines read her result.
#[test]
fn an_owners_assign_that_meets_a_take_closes_the_takers_try_the_assignee_accepts_works_gives_back_accepts_again_and_finishes_and_the_takers_moves_are_refused_and_told_who_holds_the_task() {
    let mut tasks = Tasks::open();
    let (ann, bea, cal) = (tasks.member("Ann", Some(project())), tasks.member("Bea", Some(project())), tasks.member("Cal", Some(project())));
    let task = tasks.create(Some(&ann), &CreateArgs { open_to_take: Some(true), ..CreateArgs::line("mend the hose") });
    let mut second = tasks.vault.pair_a_second_machine();
    tasks.vault.give_a_full_copy(&mut second);
    second.reopen();
    assert_eq!(tasks.moved(Some(&ann), verbs::ASSIGN, &AssignArgs { task, to: bea.id }).state, TaskState::Assigned);
    tasks.vault.tick_after(1_000);
    let taken: Moved = second.done_by(Some(cal.key), verbs::TAKE, &TaskRef { task }, project());
    assert_eq!(taken.state, TaskState::Taken, "the second machine has not met the assign");
    tasks.vault.exchange_with(&mut second);
    let finish = |result: &str| FinishArgs { task, attempt: None, result: result.into(), behind: None, judged: None };
    for machine in [&mut tasks.vault, &mut second] {
        let seen = get(machine, &ann, task);
        assert_eq!((seen.state, seen.assignee, seen.holder, seen.fork), (TaskState::Assigned, Some(bea.id), None, None), "the owner's assign stands over the take, and the taker's try is no open try");
        assert_eq!(proofs_host::refused(machine.call_as(&cal.key, verbs::FINISH, &finish("mended"), project())).word, words::NOT_HOLDER);
    }
    // Bea accepts on the machine the take was made on: her try is the open one, and it follows no try of Cal's.
    let first: Moved = second.done_by(Some(bea.key), verbs::ACCEPT, &TaskRef { task }, project());
    let held = get(&mut second, &ann, task);
    assert_eq!((first.state, held.state, held.holder, held.attempt), (TaskState::Taken, TaskState::Taken, Some(bea.id), first.attempt), "the assignee's accept counts: the taker's try does not stand in its way");
    let _: Moved = second.done_by(Some(bea.key), verbs::REPORT, &ReportArgs { task, text: "the split is found".into(), blocked_on: Vec::new() }, project());
    let note = NoteArgs { task, text: "it is my try".into(), attempt: None };
    let told = [
        proofs_host::refused(second.call_as(&cal.key, verbs::FINISH, &finish("mended"), project())),
        proofs_host::refused(second.call_as(&cal.key, verbs::REPORT, &ReportArgs { task, text: "half way".into(), blocked_on: Vec::new() }, project())),
        proofs_host::refused(second.call_as(&cal.key, verbs::GIVE_BACK, &note, project())),
        proofs_host::refused(second.call_as(&cal.key, verbs::TAKE, &TaskRef { task }, project())),
    ];
    for refusal in told {
        assert!(refusal.word == words::NOT_HOLDER && refusal.why.contains(&hex(bea.id)), "the taker's move is refused and told who holds the task: {} {}", refusal.word, refusal.why);
    }
    let back: Moved = second.done_by(Some(bea.key), verbs::GIVE_BACK, &NoteArgs { task, text: "the clamp is missing".into(), attempt: None }, project());
    let again: Moved = second.done_by(Some(bea.key), verbs::ACCEPT, &TaskRef { task }, project());
    assert_eq!((back.state, again.state, again.attempt != first.attempt), (TaskState::Assigned, TaskState::Taken, true));
    let done: Moved = second.done_by(Some(bea.key), verbs::FINISH, &finish("mended, with a new clamp"), project());
    assert_eq!(done.state, TaskState::Done);
    // Her tries as they are stored: the first follows nothing, the second follows her own first; none follows Cal's.
    let rows = second.stored_rows();
    second.reopen();
    let follows: BTreeSet<(Id, Option<Id>)> = hanging::<FactRow>(&rows, &kinds::FACT, task).into_iter().filter_map(|row| if let Fact::Accepted { by, attempt, after, .. } = row.fact { (by == bea.id).then_some((attempt, after)) } else { None }).collect();
    assert_eq!(follows, BTreeSet::from([(first.attempt.expect("a try"), None), (again.attempt.expect("a try"), first.attempt)]), "the assignee's try names no try of the taker's as the one it follows");
    tasks.vault.exchange_with(&mut second);
    for machine in [&mut tasks.vault, &mut second] {
        let seen = get(machine, &ann, task);
        assert_eq!((seen.state, seen.assignee, seen.result.map(|result| (result.by, result.attempt))), (TaskState::Done, Some(bea.id), Some((bea.id, again.attempt))), "both machines read the assignee's finished work");
    }
}
