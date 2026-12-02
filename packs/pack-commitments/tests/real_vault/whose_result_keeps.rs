//! Which occurrence a task's result keeps, and whose work keeps a promise: the rules the third reading asked for.
//! A result is judged at the moment it was WRITTEN, never at the moment it is heard; one stretch of heard changes
//! settles from what stands after it; a promise is kept by the work of the one who owes it.

use super::*;
use tasks_example::FINISH;

/// `promise` as owed by `who`: the id of the one who owes is the one a link and a task's result are held against.
pub(super) fn owed_by(kind: PartyKind, who: Id, promise: Promise) -> Promise {
    Promise { obligor: Party { kind, entity: who }, ..promise }
}

/// A promise `who` owes, due once in two days, that names `task`.
fn names_a_task(vault: &mut Vault, who: Id, task: Id) -> Made {
    let schedule = due_in(vault, 2 * DAY);
    vault.owner(verbs::MAKE, &MakeArgs { task: Some(task), ..args(owed_by(PartyKind::ThirdParty, who, promise(WORDS, someone(), schedule))) }, home())
}

fn finish(vault: &mut Vault, holder: &proofs_host::LetIn, task: Id) {
    done(vault.call_as(&holder.key, FINISH, &TaskRef { task }, home()), &FINISH);
}

fn kept_and_state(vault: &mut Vault, promise: Id) -> (Vec<bool>, Stated) {
    (occurrences(vault, promise).iter().map(|o| o.kept).collect(), state_of(vault, promise).state)
}

#[test]
fn a_task_done_before_the_due_moment_and_heard_after_it_keeps_the_occurrence_and_a_later_tick_changes_nothing() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let task = a_task(&mut vault, b"a task", ben.person.into());
    let made = names_a_task(&mut vault, ben.person.into(), task);
    finish(&mut vault, &ben, task);
    // No tick until a day after the due moment: the result is heard late.
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert_eq!(kept_and_state(&mut vault, made.promise), (vec![true], Stated::Kept), "written while the occurrence was open, it keeps it whenever it is heard");
    let rows = due_rows(&mut vault).len();
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    assert_eq!((kept_and_state(&mut vault, made.promise), due_rows(&mut vault).len()), ((vec![true], Stated::Kept), rows), "a later tick changes nothing");
}

#[test]
fn a_task_done_after_the_lapse_keeps_nothing_of_the_lapsed_occurrence() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let task = a_task(&mut vault, b"a task", ben.person.into());
    let made = names_a_task(&mut vault, ben.person.into(), task);
    vault.tick_after(3 * DAY);
    vault.ticks(8);
    finish(&mut vault, &ben, task);
    vault.tick_after(1_000);
    vault.ticks(8);
    let seen = occurrences(&mut vault, made.promise);
    assert_eq!(seen.iter().map(|o| (o.kept, o.phases.contains(&Phase::Lapsed))).collect::<Vec<_>>(), vec![(false, true)], "it lapsed and stays lapsed");
    assert_eq!(state_of(&mut vault, made.promise).state, Stated::Open);
}

#[test]
fn over_a_close_and_a_reopen_across_the_due_moment_a_result_written_before_it_keeps_and_one_written_after_the_lapse_does_not() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let ben_id: Id = ben.person.into();
    let (early, late) = (a_task(&mut vault, b"done early", ben_id), a_task(&mut vault, b"done late", ben_id));
    let (kept, lapsed) = (names_a_task(&mut vault, ben_id, early), names_a_task(&mut vault, ben_id, late));
    finish(&mut vault, &ben, early);
    vault.close();
    vault.reopen();
    // Past the lapse moment, before any tick wrote a lapsed record: the moment decides, not the record.
    vault.machine.later(3 * DAY);
    finish(&mut vault, &ben, late);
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
    let ben_id: Id = ben.person.into();
    let kept_by_hand = |vault: &mut Vault, name: &[u8], shows: &str| {
        let task = a_task(vault, name, ben_id);
        let made = names_a_task(vault, ben_id, task);
        let shown = turn(vault, shows);
        let _: Settled = vault.owner(verbs::KEEP, &KeepArgs { promise: made.promise, occurrence: made.occurrence.expect("its occurrence"), reference: Some(shown.clone()) }, home());
        (task, made.promise, shown)
    };
    let erase_first = kept_by_hand(&mut vault, b"erase first", "the lease came back signed");
    let result_first = kept_by_hand(&mut vault, b"result first", "the keys came back");
    vault.ticks(8);
    vault.erase_confirmed(&erase_first.2, home());
    finish(&mut vault, &ben, erase_first.0);
    finish(&mut vault, &ben, result_first.0);
    vault.erase_confirmed(&result_first.2, home());
    ticks_allowing_the_cores_feed_gap(&mut vault);
    for promise in [erase_first.1, result_first.1] {
        assert_eq!(kept_and_state(&mut vault, promise), (vec![true], Stated::Kept), "kept by the result, which stands");
    }
    vault.tick_after(3 * DAY);
    ticks_allowing_the_cores_feed_gap(&mut vault);
    assert!(due_rows(&mut vault).is_empty(), "a settled occurrence fires no deadline");
}

/// A link names the task whose result will keep the promise: the act of the one who owes or of the one it is owed
/// to. An agent that links the Owner's promise to a task of its own, and a person who is neither, are refused.
#[test]
fn a_link_by_one_who_neither_owes_the_promise_nor_is_owed_it_is_refused_and_the_one_who_owes_and_the_one_owed_link() {
    let mut vault = vault();
    let scout = vault.let_in_agent("Scout", Some(home()));
    let (ben, cy) = (vault.let_in("Ben", Some(home())), vault.let_in("Cy", Some(home())));
    let owner: Id = vault.owner_person().into();
    let schedule = due_in(&vault, 2 * DAY);
    let made = make(&mut vault, owed_by(PartyKind::Owner, owner, promise(WORDS, ben.person.into(), schedule)), Vec::new());
    let task = a_task(&mut vault, b"the agent's own task", scout.person.into());
    let link = LinkArgs { promise: made.promise, task: Some(task) };
    let answer = vault.call_as(&scout.key, verbs::LINK, &link, home());
    // The agent's call is held for a person's yes. With other members let in, its ask reaches the Owner when the
    // wait of the rung before him is over.
    vault.tick_after(DAY);
    vault.ticks(8);
    assert_eq!(agents_refusal(&mut vault, answer).word, words::NO_EVIDENCE, "an agent that neither owes it nor is owed it");
    assert_eq!(refused(vault.call_as(&cy.key, verbs::LINK, &link, home())).word, words::NO_EVIDENCE, "a person who neither owes it nor is owed it");
    assert_eq!(state_of(&mut vault, made.promise).task, None, "the promise names no task");
    done(vault.call_as(&ben.key, verbs::LINK, &link, home()), &verbs::LINK);
    assert_eq!(state_of(&mut vault, made.promise).task, Some(task), "the one it is owed to links");
    let _: Moved = vault.owner(verbs::LINK, &LinkArgs { promise: made.promise, task: None }, home());
    assert_eq!(state_of(&mut vault, made.promise).task, None, "the one who owes links");
}

/// A promise is kept by the work of the one who OWES it: a task held by another settles nothing.
#[test]
fn a_done_result_of_a_task_held_by_another_than_the_one_who_owes_the_promise_keeps_nothing() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let owner: Id = vault.owner_person().into();
    let (bens, owners) = (a_task(&mut vault, b"held by Ben", ben.person.into()), a_task(&mut vault, b"held by the Owner", owner));
    let schedule = due_in(&vault, 2 * DAY);
    let owed = |task: Id| MakeArgs { task: Some(task), ..args(owed_by(PartyKind::Owner, owner, promise(WORDS, ben.person.into(), schedule.clone()))) };
    let by_another: Made = vault.owner(verbs::MAKE, &owed(bens), home());
    let by_the_one_who_owes: Made = vault.owner(verbs::MAKE, &owed(owners), home());
    finish(&mut vault, &ben, bens);
    done(vault.owner_answer(FINISH, &TaskRef { task: owners }, home()), &FINISH);
    vault.tick_after(1_000);
    vault.ticks(8);
    assert_eq!(kept_and_state(&mut vault, by_another.promise), (vec![false], Stated::Open), "the holder is not the one who owes");
    assert_eq!(kept_and_state(&mut vault, by_the_one_who_owes.promise), (vec![true], Stated::Kept), "the holder is the one who owes");
}

/// The evidence of a heard result rests on the task: an erase of the task takes it, and the occurrence is open
/// again with its deadlines armed, as after the erase of the row a keep by hand rested on.
#[test]
fn an_erase_of_the_task_whose_result_kept_an_occurrence_leaves_it_open_again_and_it_comes_due_and_lapses() {
    let mut vault = vault();
    let ben = vault.let_in("Ben", Some(home()));
    let task = a_task(&mut vault, b"a task", ben.person.into());
    let made = names_a_task(&mut vault, ben.person.into(), task);
    finish(&mut vault, &ben, task);
    vault.tick_after(1_000);
    vault.ticks(8);
    assert_eq!(kept_and_state(&mut vault, made.promise), (vec![true], Stated::Kept));
    vault.erase_confirmed(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, task), home());
    ticks_allowing_the_cores_feed_gap(&mut vault);
    assert_eq!(kept_and_state(&mut vault, made.promise), (vec![false], Stated::Open), "the evidence went with the task");
    vault.tick_after(3 * DAY);
    ticks_allowing_the_cores_feed_gap(&mut vault);
    assert_eq!(phases_of(&due_rows(&mut vault), made.occurrence.expect("its occurrence")), vec![Phase::ComingDue, Phase::Due, Phase::Lapsed], "open again, it comes due and lapses");
}
