//! Which occurrence a task's result keeps, and whose work keeps a promise, against the real pack `tasks` (a
//! dev-dependency since its landing; both packs installed by the core's verb, every task moved through `tasks`' own
//! verbs). A result is judged at the moment the result that CLOSED the task was written, never at the moment it is
//! heard; one stretch of heard changes settles from what stands after it; a task linked by the one who owes the
//! promise or the one it is owed to keeps it, whoever holds and finishes the task (the old
//! `fulfill_commitments_for_brief`).

use super::*;
use pack_tasks::forms::{NoteArgs, Outcome, TaskSeen, TaskState};

/// `promise` as owed by `who`: the id of the one who owes is the one a link is held against.
pub(super) fn owed_by(kind: PartyKind, who: Id, promise: Promise) -> Promise {
    Promise { obligor: Party { kind, entity: who }, ..promise }
}

/// A promise `who` owes someone, due once in two days, made by `who` and naming `task`: the one who owes links it.
fn names_a_task(vault: &mut Vault, who: &LetIn, task: Id) -> Made {
    let schedule = due_in(vault, 2 * DAY);
    let owed = owed_by(PartyKind::ThirdParty, who.person.into(), promise(WORDS, someone(), schedule));
    vault.done_by(Some(who.key), verbs::MAKE, &MakeArgs { task: Some(task), ..args(owed) }, home())
}

fn kept_and_state(vault: &mut Vault, promise: Id) -> (Vec<bool>, Stated) {
    (occurrences(vault, promise).iter().map(|o| o.kept).collect(), state_of(vault, promise).state)
}

/// Sentence 5 of the gate, with the real pack `tasks`. The real pack lets no one but the holder of the open try
/// finish a task (packs/pack-tasks/src/body/moves.rs, `finish`): "a result from another holder" it can write is the
/// task owner's failing of it, a result that names no try.
#[test]
fn a_result_of_a_task_that_a_promise_names_from_the_holder_whose_accept_counts_makes_the_open_occurrence_read_as_kept_and_a_result_from_another_holder_changes_nothing() {
    assert_eq!((pack_commitments::tasks::RESULT, pack_commitments::tasks::GET), (pack_tasks::kinds::RESULT, task_verbs::GET), "spelt as tasks publishes them");
    let mut vault = vault();
    let (ben, cy) = (vault.let_in("Ben", Some(home())), vault.let_in("Cy", Some(home())));
    let (ben_id, owner): (Id, Id) = (ben.person.into(), vault.owner_person().into());
    let (done_task, failed) = (a_task(&mut vault, "send the lease", Some(&ben)), a_task(&mut vault, "return the keys", Some(&ben)));
    let (kept, untouched) = (names_a_task(&mut vault, &ben, done_task), names_a_task(&mut vault, &ben, failed));
    finish(&mut vault, Some(&ben), done_task);
    // Cy holds no try of Ben's task: `tasks` lets Cy finish nothing of it; its owner fails it.
    refused(vault.call_as(&cy.key, task_verbs::FINISH, &FinishArgs { task: failed, attempt: None, result: "done by Cy".into(), behind: None, judged: None }, home()));
    let _: TaskMoved = vault.owner(task_verbs::FAIL, &NoteArgs { task: failed, text: "the keys are lost".into(), attempt: None }, home());
    vault.tick_after(1_000);
    vault.ticks(8);
    let seen: TaskSeen = vault.owner(task_verbs::GET, &TaskRef { task: done_task }, home());
    assert_eq!((seen.state, seen.result.map(|r| (r.outcome, r.by))), (TaskState::Done, Some((Outcome::Done, ben_id))), "the real task reads as done, by its holder");
    let seen: TaskSeen = vault.owner(task_verbs::GET, &TaskRef { task: failed }, home());
    assert_eq!((seen.state, seen.result.map(|r| (r.outcome, r.by))), (TaskState::Failed, Some((Outcome::Failed, owner))), "the other result is its owner's, who holds no try");
    assert_eq!(kept_and_state(&mut vault, kept.promise), (vec![true], Stated::Kept), "the done result of the holder whose accept counts keeps the open occurrence");
    assert_eq!(kept_and_state(&mut vault, untouched.promise), (vec![false], Stated::Open), "a result from another than the holder changes nothing");
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert!(due_rows(&mut vault).iter().all(|row| row.promise != kept.promise), "no deadline of the kept occurrence fires");
    nothing_left_the_store(&mut vault);
}

/// The result is heard only at a tick a day after the due moment. Which due rows stand is said: the tick's armed
/// phases and the entry that hears run in one tick, and the rows the test reads are the ones that stand after it.
#[test]
fn a_task_done_before_the_due_moment_and_heard_after_it_keeps_the_occurrence_and_a_later_tick_changes_nothing() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let task = a_task(&mut vault, "a task", Some(&ben));
    let made = names_a_task(&mut vault, &ben, task);
    let occurrence = made.occurrence.expect("its occurrence");
    finish(&mut vault, Some(&ben), task);
    assert!(due_rows(&mut vault).is_empty(), "before the late tick no due row stands");
    // No tick until a day after the due moment: the result is heard late.
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert_eq!(kept_and_state(&mut vault, made.promise), (vec![true], Stated::Kept), "written while the occurrence was open, it keeps it whenever it is heard");
    let late = phases_of(&due_rows(&mut vault), occurrence);
    assert_eq!(late, LATE_TICK_PHASES.to_vec(), "the due rows that stand after the late tick");
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert_eq!((kept_and_state(&mut vault, made.promise), phases_of(&due_rows(&mut vault), occurrence)), ((vec![true], Stated::Kept), late), "a later tick changes nothing");
}

/// The phases a late tick commits before the result of the same tick is heard: the armed phase job fires first and
/// commits all three, then the entry keeps the occurrence. It then reads kept AND names a lapsed record, and a pack
/// that hears `commitments.due` was told a lapse (disclosed in NOTES.md).
const LATE_TICK_PHASES: &[Phase] = &[Phase::ComingDue, Phase::Due, Phase::Lapsed];

#[test]
fn a_task_done_after_the_lapse_keeps_nothing_of_the_lapsed_occurrence() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let task = a_task(&mut vault, "a task", Some(&ben));
    let made = names_a_task(&mut vault, &ben, task);
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    finish(&mut vault, Some(&ben), task);
    vault.tick_after(1_000);
    vault.ticks(8);
    let seen = occurrences(&mut vault, made.promise);
    assert_eq!(seen.iter().map(|o| (o.kept, o.phases.contains(&Phase::Lapsed))).collect::<Vec<_>>(), vec![(false, true)], "it lapsed and stays lapsed");
    assert_eq!(state_of(&mut vault, made.promise).state, Stated::Open);
}

/// WHETHER the task is done is read from the task as it stands; WHEN, from the result row that closed it. Ben's
/// first try is set aside by the owner before the due moment (`tasks.redo`: the old result stays as a row), his
/// second is done after the lapse moment, and both result rows are told in one stretch.
#[test]
fn a_try_set_aside_before_the_due_moment_and_the_done_one_after_the_lapse_told_in_one_stretch_keep_nothing_of_the_lapsed_occurrence() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let task = a_task(&mut vault, "a task", Some(&ben));
    let made = names_a_task(&mut vault, &ben, task);
    finish(&mut vault, Some(&ben), task);
    let _: TaskMoved = vault.owner(task_verbs::REDO, &NoteArgs { task, text: String::new(), attempt: None }, home());
    let _: TaskMoved = vault.done_by(Some(ben.key), task_verbs::ACCEPT, &TaskRef { task }, home());
    // Past the lapse moment, with no tick since the make: both result rows are told in one stretch.
    vault.machine.later(3 * DAY);
    finish(&mut vault, Some(&ben), task);
    vault.tick_after(1_000);
    vault.ticks(8);
    let seen = occurrences(&mut vault, made.promise);
    assert_eq!(seen.iter().map(|o| (o.kept, o.phases.contains(&Phase::Lapsed))).collect::<Vec<_>>(), vec![(false, true)], "it lapsed before the work that closed the task was done");
    assert_eq!(state_of(&mut vault, made.promise).state, Stated::Open);
}

/// A redo across a tick. Ben finishes before the due moment and a tick keeps the occurrence; the owner's redo
/// (`tasks.redo`: the closing result is set aside, the task is assigned again) is heard at the next tick, and the
/// promise is open again; Ben's second finish, after the lapse moment, keeps nothing of the lapsed occurrence.
#[test]
fn a_result_the_owner_sets_aside_by_a_redo_after_a_tick_keeps_nothing_and_a_second_finish_after_the_lapse_does_not_keep_the_promise() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let task = a_task(&mut vault, "a task", Some(&ben));
    let made = names_a_task(&mut vault, &ben, task);
    finish(&mut vault, Some(&ben), task);
    vault.tick_after(1_000);
    vault.ticks(8);
    assert_eq!(kept_and_state(&mut vault, made.promise), (vec![true], Stated::Kept), "the done result keeps the open occurrence");
    let _: TaskMoved = vault.owner(task_verbs::REDO, &NoteArgs { task, text: String::new(), attempt: None }, home());
    vault.tick_after(1_000);
    vault.ticks(8);
    assert_eq!(kept_and_state(&mut vault, made.promise), (vec![false], Stated::Open), "the result set aside keeps nothing: the promise is open again");
    let _: TaskMoved = vault.done_by(Some(ben.key), task_verbs::ACCEPT, &TaskRef { task }, home());
    vault.machine.later(3 * DAY);
    finish(&mut vault, Some(&ben), task);
    vault.tick_after(1_000);
    vault.ticks(8);
    let seen = occurrences(&mut vault, made.promise);
    assert_eq!(seen.iter().map(|o| (o.kept, o.phases.contains(&Phase::Lapsed))).collect::<Vec<_>>(), vec![(false, true)], "the second finish came after the lapse: the occurrence lapsed, not kept");
    assert_eq!(state_of(&mut vault, made.promise).state, Stated::Open);
}

/// The same redo told in ONE stretch with the second finish after the lapse moment, after a tick kept the occurrence:
/// the keep is older than the result that now closes the task, so it is undone, and the late result keeps nothing.
#[test]
fn a_keep_older_than_the_result_that_now_closes_the_task_is_undone_when_the_redo_and_a_late_finish_are_told_in_one_stretch() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let task = a_task(&mut vault, "a task", Some(&ben));
    let made = names_a_task(&mut vault, &ben, task);
    finish(&mut vault, Some(&ben), task);
    vault.tick_after(1_000);
    vault.ticks(8);
    assert_eq!(kept_and_state(&mut vault, made.promise), (vec![true], Stated::Kept));
    let _: TaskMoved = vault.owner(task_verbs::REDO, &NoteArgs { task, text: String::new(), attempt: None }, home());
    let _: TaskMoved = vault.done_by(Some(ben.key), task_verbs::ACCEPT, &TaskRef { task }, home());
    vault.machine.later(3 * DAY);
    finish(&mut vault, Some(&ben), task);
    vault.tick_after(1_000);
    vault.ticks(8);
    let seen = occurrences(&mut vault, made.promise);
    assert_eq!(seen.iter().map(|o| (o.kept, o.phases.contains(&Phase::Lapsed))).collect::<Vec<_>>(), vec![(false, true)], "the keep rested on a result set aside; the one that closes came after the lapse");
    assert_eq!(state_of(&mut vault, made.promise).state, Stated::Open);
}

#[test]
fn over_a_close_and_a_reopen_across_the_due_moment_a_result_written_before_it_keeps_and_one_written_after_the_lapse_does_not() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let (early, late) = (a_task(&mut vault, "done early", Some(&ben)), a_task(&mut vault, "done late", Some(&ben)));
    let (kept, lapsed) = (names_a_task(&mut vault, &ben, early), names_a_task(&mut vault, &ben, late));
    finish(&mut vault, Some(&ben), early);
    vault.close();
    vault.reopen();
    // Past the lapse moment, before any tick wrote a lapsed record: the moment decides, not the record.
    vault.machine.later(3 * DAY);
    finish(&mut vault, Some(&ben), late);
    vault.close();
    vault.reopen();
    vault.tick_after(1_000);
    vault.ticks(8);
    assert_eq!(kept_and_state(&mut vault, kept.promise), (vec![true], Stated::Kept), "written before the due moment, heard after the reopen");
    assert_eq!(kept_and_state(&mut vault, lapsed.promise), (vec![false], Stated::Open), "written after the lapse moment");
}

/// One stretch tells a task's result AND the erase of the old evidence of the same occurrence, in either order.
#[test]
fn one_stretch_that_tells_a_tasks_result_and_the_erase_of_the_old_evidence_leaves_the_occurrence_kept_by_the_result_in_either_order() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let kept_by_hand = |vault: &mut Vault, line: &str, shows: &str| {
        let task = a_task(vault, line, Some(&ben));
        let made = names_a_task(vault, &ben, task);
        let shown = turn(vault, shows);
        let _: Settled = vault.owner(verbs::KEEP, &KeepArgs { promise: made.promise, occurrence: made.occurrence.expect("its occurrence"), reference: Some(shown.clone()) }, home());
        (task, made.promise, shown)
    };
    let erase_first = kept_by_hand(&mut vault, "erase first", "the lease came back signed");
    let result_first = kept_by_hand(&mut vault, "result first", "the keys came back");
    vault.ticks(8);
    vault.erase_confirmed(&erase_first.2, home());
    finish(&mut vault, Some(&ben), erase_first.0);
    finish(&mut vault, Some(&ben), result_first.0);
    vault.erase_confirmed(&result_first.2, home());
    ticks_with_no_refusal(&mut vault);
    for promise in [erase_first.1, result_first.1] {
        assert_eq!(kept_and_state(&mut vault, promise), (vec![true], Stated::Kept), "kept by the result, which stands");
    }
    vault.tick_after(3 * DAY);
    ticks_with_no_refusal(&mut vault);
    assert!(due_rows(&mut vault).is_empty(), "a settled occurrence fires no deadline");
}

/// A link names the task whose result will keep the promise: the act of the one who owes or of the one it is owed
/// to. An agent that links the Owner's promise to a task of its own, and a person who is neither, are refused with
/// the word that says so.
#[test]
fn a_link_by_one_who_neither_owes_the_promise_nor_is_owed_it_is_refused_and_the_one_who_owes_and_the_one_owed_link() {
    let mut vault = vault();
    let scout = vault.let_in_agent("Scout", Some(home()));
    let (ben, cy) = (vault.let_in("Ben", Some(home())), vault.let_in("Cy", Some(home())));
    let owner: Id = vault.owner_person().into();
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, owed_by(PartyKind::Owner, owner, promise(WORDS, ben.person.into(), schedule)), Vec::new());
    let task = assigned(&mut vault, "the agent's own task", scout.person.into());
    let link = LinkArgs { promise: made.promise, task: Some(task) };
    let answer = vault.call_as(&scout.key, verbs::LINK, &link, home());
    // The agent's call is held for a person's yes. With other members let in, its ask reaches the Owner when the
    // wait of the rung before him is over.
    vault.tick_after(DAY);
    vault.ticks(8);
    assert_eq!(agents_refusal(&mut vault, answer).word, words::NOT_A_PARTY, "an agent that neither owes it nor is owed it");
    assert_eq!(refused(vault.call_as(&cy.key, verbs::LINK, &link, home())).word, words::NOT_A_PARTY, "a person who neither owes it nor is owed it");
    assert_eq!(state_of(&mut vault, made.promise).task, None, "the promise names no task");
    done(vault.call_as(&ben.key, verbs::LINK, &link, home()), &verbs::LINK);
    assert_eq!(state_of(&mut vault, made.promise).task, Some(task), "the one it is owed to links");
    let _: Moved = vault.owner(verbs::LINK, &LinkArgs { promise: made.promise, task: None }, home());
    assert_eq!(state_of(&mut vault, made.promise).task, None, "the one who owes links");
}

/// The old `fulfill_commitments_for_brief` (`commitment_lifecycle.rs`): a finished brief discharges every open
/// promise linked to it, WHOEVER finished it; the Owner's promise handed to another as a task is kept by their
/// work. What guards it is the link: a make that names a task is a link, and both are the act of the one who owes
/// or of the one it is owed to. The Owner's promise names him by kind Owner and by an id that is not his own
/// (the old ledger allowed it): he is the one who owes it all the same.
#[test]
fn a_task_linked_by_the_one_who_owes_and_finished_by_another_keeps_and_a_task_nobody_of_the_two_linked_keeps_nothing() {
    let mut vault = vault();
    let (ben, cy) = (vault.let_in("Ben", Some(home())), vault.let_in("Cy", Some(home())));
    let (handed_on, cys_own) = (a_task(&mut vault, "handed to Cy", Some(&cy)), a_task(&mut vault, "Cy's own", Some(&cy)));
    let schedule = due_in(&vault, 2 * DAY);
    let owed = || promise(WORDS, ben.person.into(), schedule.clone());
    let kept: Made = vault.owner(verbs::MAKE, &MakeArgs { task: Some(handed_on), ..args(owed()) }, home());
    let not_linked = make(&mut vault, owed(), Vec::new());
    // Cy neither owes the second promise nor is owed it: Cy links nothing to it, by a link or by a make.
    assert_eq!(refused(vault.call_as(&cy.key, verbs::LINK, &LinkArgs { promise: not_linked.promise, task: Some(cys_own) }, home())).word, words::NOT_A_PARTY);
    assert_eq!(refused(vault.call_as(&cy.key, verbs::MAKE, &MakeArgs { task: Some(cys_own), ..args(owed()) }, home())).word, words::NOT_A_PARTY, "a make that names a task is a link");
    finish(&mut vault, Some(&cy), handed_on);
    finish(&mut vault, Some(&cy), cys_own);
    vault.tick_after(1_000);
    vault.ticks(8);
    assert_eq!(kept_and_state(&mut vault, kept.promise), (vec![true], Stated::Kept), "linked by the one who owes, done by the one who holds the task");
    assert_eq!(kept_and_state(&mut vault, not_linked.promise), (vec![false], Stated::Open), "a task nobody of the two linked keeps nothing");
}

/// The evidence of a heard result rests on the task: an erase of the task takes it, and the occurrence is open
/// again with its deadlines armed, as after the erase of the row a keep by hand rested on.
#[test]
fn an_erase_of_the_task_whose_result_kept_an_occurrence_leaves_it_open_again_and_it_comes_due_and_lapses() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let task = a_task(&mut vault, "a task", Some(&ben));
    let made = names_a_task(&mut vault, &ben, task);
    finish(&mut vault, Some(&ben), task);
    vault.tick_after(1_000);
    vault.ticks(8);
    assert_eq!(kept_and_state(&mut vault, made.promise), (vec![true], Stated::Kept));
    vault.erase_confirmed(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, task), home());
    ticks_with_no_refusal(&mut vault);
    assert_eq!(kept_and_state(&mut vault, made.promise), (vec![false], Stated::Open), "the evidence went with the task");
    vault.tick_after(3 * DAY);
    ticks_with_no_refusal(&mut vault);
    assert_eq!(phases_of(&due_rows(&mut vault), made.occurrence.expect("its occurrence")), vec![Phase::ComingDue, Phase::Due, Phase::Lapsed], "open again, it comes due and lapses");
}
