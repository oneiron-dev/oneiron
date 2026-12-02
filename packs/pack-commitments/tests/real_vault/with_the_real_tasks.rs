//! Sentence 5 of the gate against the REAL pack `tasks` (a dev-dependency since its landing): both packs installed by
//! the core's verb, the task and its result written through `tasks`' own verbs, the holder as its fold reads it. The
//! entry that hears decodes the real bytes of `tasks.get` with the forms this pack spells for itself.

use super::*;
use pack_tasks::forms::{CreateArgs, Created, FinishArgs, Moved as TaskMoved, NoteArgs, Outcome, TaskRef as RealRef, TaskSeen as RealSeen, TaskState};
use pack_tasks::verbs as task_verbs;
use proofs_host::LetIn;

/// A task of the real pack, made by the Owner, assigned to `holder` and accepted by them: they hold its try.
fn held_by(vault: &mut Vault, line: &str, holder: &LetIn) -> Id {
    let created: Created = vault.owner(task_verbs::CREATE, &CreateArgs { assignee: Some(holder.person.into()), ..CreateArgs::line(line) }, home());
    let _: TaskMoved = vault.done_by(Some(holder.key), task_verbs::ACCEPT, &RealRef { task: created.task }, home());
    created.task
}

#[test]
fn with_the_real_pack_tasks_a_done_result_of_the_holder_who_owes_keeps_the_open_occurrence_and_a_failed_one_and_another_holders_change_nothing() {
    assert_eq!((pack_commitments::tasks::RESULT, pack_commitments::tasks::GET), (pack_tasks::kinds::RESULT, task_verbs::GET), "spelt as tasks publishes them");
    let build = Build::default().with_pack(pack_tasks::declaration(), pack_tasks::body()).with_pack(declaration(), pack_commitments::body());
    let mut vault = Vault::open(build);
    vault.install(&pack_tasks::declaration());
    vault.install(&declaration());
    let (ben, cy) = (vault.let_in("Ben", Some(home())), vault.let_in("Cy", Some(home())));
    let ben_id: Id = ben.person.into();
    let (done_task, failed, anothers) = (held_by(&mut vault, "send the lease", &ben), held_by(&mut vault, "return the keys", &ben), held_by(&mut vault, "pay the deposit", &cy));
    // Ben owes all three promises; the third names a task that Cy holds.
    let owed = |vault: &mut Vault, task: Id| -> Made {
        let schedule = due_in(vault, 2 * DAY);
        vault.owner(verbs::MAKE, &MakeArgs { task: Some(task), ..args(whose_result_keeps::owed_by(PartyKind::ThirdParty, ben_id, promise(WORDS, someone(), schedule))) }, home())
    };
    let (kept, untouched, by_another) = (owed(&mut vault, done_task), owed(&mut vault, failed), owed(&mut vault, anothers));
    let finish = |task: Id| FinishArgs { task, attempt: None, result: "it is done".into(), behind: None, judged: None };
    let _: TaskMoved = vault.done_by(Some(ben.key), task_verbs::FINISH, &finish(done_task), home());
    // Cy holds no try of Ben's task: `tasks` lets Cy finish nothing of it; its owner fails it.
    refused(vault.call_as(&cy.key, task_verbs::FINISH, &finish(failed), home()));
    let _: TaskMoved = vault.owner(task_verbs::FAIL, &NoteArgs { task: failed, text: "the keys are lost".into() }, home());
    let _: TaskMoved = vault.done_by(Some(cy.key), task_verbs::FINISH, &finish(anothers), home());
    vault.tick_after(1_000);
    vault.ticks(8);
    let seen: RealSeen = vault.owner(task_verbs::GET, &RealRef { task: done_task }, home());
    assert_eq!((seen.state, seen.result.map(|r| (r.outcome, r.by))), (TaskState::Done, Some((Outcome::Done, ben_id))), "the real task reads as done, by its holder");
    let read = |vault: &mut Vault, made: &Made| (occurrences(vault, made.promise).iter().map(|o| o.kept).collect::<Vec<_>>(), state_of(vault, made.promise).state);
    assert_eq!(read(&mut vault, &kept), (vec![true], Stated::Kept), "the done result of the holder who owes keeps the open occurrence");
    assert_eq!(read(&mut vault, &untouched), (vec![false], Stated::Open), "a failed result changes nothing");
    assert_eq!(read(&mut vault, &by_another), (vec![false], Stated::Open), "a done result of another holder changes nothing");
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert!(due_rows(&mut vault).iter().all(|row| row.promise != kept.promise), "no deadline of the kept occurrence fires");
    nothing_left_the_store(&mut vault);
}
