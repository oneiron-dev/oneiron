//! Which occurrence a task's result keeps, and whose work keeps a promise, against the real pack `tasks` (a
//! dev-dependency since its landing; both packs installed by the core's verb, every task moved through `tasks`' own
//! verbs). A result is judged at the moment the result that CLOSED the task was written, never at the moment it is
//! heard; one stretch of heard changes settles from what stands after it; a task linked by the one who owes the
//! promise or the one it is owed to keeps it, whoever holds and finishes the task (the old
//! `fulfill_commitments_for_brief`).

use super::*;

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
