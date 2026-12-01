//! What only two machines that have not met can show. Rule: the same rows give the same state on every machine,
//! and nothing is decided by the order of arrival. Each test pairs the second machine of the one test set-up, acts
//! on both before they meet, exchanges, and reads BOTH machines.

use super::harness::{HOUR_MS, Tasks, hanging, hex, project};
use core_pack_api::base::fingerprint::Id;
use pack_tasks::forms::{AnswerArgs, Answered, AssignArgs, CreateArgs, DefaultBranch, FinishArgs, Moved, Settled, SettlementRow, TaskRef, TaskSeen, TaskState};
use pack_tasks::{kinds, verbs, words};
use proofs_host::Vault;

fn get(vault: &mut Vault, who: &super::harness::Member, task: Id) -> TaskSeen {
    vault.done_by(Some(who.key), verbs::GET, &TaskRef { task }, project())
}

/// Sentence 2 on two machines: two members take one open task on machines that have not met. When they meet, the
/// first take by the Gate's stamp holds on both machines, the other reads "held by", nobody is closed out by a
/// fork, and the owner's Assigned stands over the take.
#[test]
fn two_takes_on_two_machines_that_have_not_met_are_told_apart_by_the_stamp_one_holds_the_other_reads_held_by_and_the_owners_assigned_stands_over_a_take() {
    let mut tasks = Tasks::open();
    let (ann, bea, cal, dan) = (tasks.member("Ann", Some(project())), tasks.member("Bea", Some(project())), tasks.member("Cal", Some(project())), tasks.member("Dan", Some(project())));
    let task = tasks.create(Some(&ann), &CreateArgs { open_to_take: Some(true), ..CreateArgs::line("water the seedlings") });
    let mut second = tasks.vault.pair_a_second_machine();
    tasks.vault.give_a_full_copy(&mut second);
    second.reopen();
    assert_eq!(tasks.moved(Some(&bea), verbs::TAKE, &TaskRef { task }).state, TaskState::Taken);
    // The clock both machines read moves on: Cal's take is the later one.
    tasks.vault.tick_after(1_000);
    let later: Moved = second.done_by(Some(cal.key), verbs::TAKE, &TaskRef { task }, project());
    assert_eq!(later.state, TaskState::Taken, "the second machine has not met the first take");
    tasks.vault.exchange_with(&mut second);
    for machine in [&mut tasks.vault, &mut second] {
        let seen = get(machine, &ann, task);
        assert_eq!((seen.state, seen.holder, seen.assignee, seen.fork), (TaskState::Taken, Some(bea.id), Some(bea.id), None), "the first take by the stamp holds on both machines, and nothing forks");
        let refusal = proofs_host::refused(machine.call_as(&cal.key, verbs::FINISH, &FinishArgs { task, attempt: None, result: "watered".into(), behind: None, judged: None }, project()));
        assert!(refusal.word == words::NOT_HOLDER && refusal.why.contains(&hex(bea.id)), "the other reads held by the first: {}", refusal.why);
    }
    // The owner's Assigned stands over a take: `tasks.assign` is not refused, and the taker holds it no more.
    assert_eq!(tasks.moved(Some(&ann), verbs::ASSIGN, &AssignArgs { task, to: dan.id }).state, TaskState::Assigned);
    tasks.vault.exchange_with(&mut second);
    for machine in [&mut tasks.vault, &mut second] {
        let seen = get(machine, &ann, task);
        assert_eq!((seen.state, seen.assignee, seen.holder, seen.fork), (TaskState::Assigned, Some(dan.id), None, None));
    }
}

/// Sentence 3 on two machines: one ask is settled on each of two machines that have not met, with different
/// bodies (two answers; an answer here and the cutoff there). When they meet, both machines read ONE settlement,
/// the one the stamped words give, and each holds one settlement row, the same on both.
#[test]
fn an_ask_settled_apart_on_two_machines_reads_one_settlement_of_one_body_on_both_once_they_have_exchanged() {
    let mut tasks = Tasks::open();
    let (ann, bea, cal) = (tasks.member("Ann", Some(project())), tasks.member("Bea", Some(project())), tasks.member("Cal", Some(project())));
    let two_words = tasks.ask_first(Some(&ann), "shall the beds be dug this week?", &[bea.id, cal.id]);
    let word_and_cutoff = tasks.ask_first(Some(&ann), "shall the hedge be cut this week?", &[bea.id, cal.id]);
    let mut second = tasks.vault.pair_a_second_machine();
    tasks.vault.give_a_full_copy(&mut second);
    second.reopen();
    let answer = |ask: Id, option: &str| AnswerArgs { ask, option: option.into(), evidence: Vec::new() };
    // On the first machine Bea says yes to both; a moment later, on the second, Cal says no to the first ask.
    for ask in [two_words, word_and_cutoff] {
        let here: Answered = tasks.done(Some(&bea), verbs::ANSWER, &answer(ask, "yes"));
        assert_eq!((here.state, here.counted), (TaskState::Settled, true));
    }
    tasks.vault.tick_after(1_000);
    let there: Answered = second.done_by(Some(cal.key), verbs::ANSWER, &answer(two_words, "no"), project());
    assert_eq!((there.state, there.counted), (TaskState::Settled, true), "the second machine has not met the first answer: it settles by its own");
    // The second machine passes "until" of the other ask with no answer: it settles there by the asker's default.
    second.tick_after(2 * HOUR_MS);
    second.ticks(2);
    let apart = get(&mut second, &ann, word_and_cutoff).ask.expect("the ask").settlement;
    assert_eq!(apart, Some(Settled::ByDefault { branch: DefaultBranch::Hold }), "apart, the second machine reads the default");
    tasks.vault.exchange_with(&mut second);
    let yes = Some(Settled::Decided { option: "yes".into() });
    let mut stored_on = Vec::new();
    for machine in [&mut tasks.vault, &mut second] {
        for ask in [two_words, word_and_cutoff] {
            let seen = get(machine, &ann, ask);
            let read = seen.ask.expect("the ask");
            assert_eq!((seen.state, read.settlement.clone()), (TaskState::Settled, yes.clone()), "both machines read the settlement the earliest stamped word gives");
            assert_eq!(read.words.iter().filter(|word| word.counted).map(|word| word.by).collect::<Vec<_>>(), [bea.id], "and one word settled it");
        }
        let rows = machine.stored_rows();
        machine.reopen();
        let settlements: Vec<Vec<SettlementRow>> = [two_words, word_and_cutoff].iter().map(|ask| hanging(&rows, &kinds::SETTLEMENT, *ask)).collect();
        assert_eq!(settlements.iter().map(Vec::len).collect::<Vec<_>>(), [1, 1], "one settlement row for each ask on each machine");
        stored_on.push(settlements);
    }
    assert_eq!(stored_on[0], stored_on[1], "the two machines hold the same settlement rows");
}
