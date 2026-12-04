//! The sentences of the gate (the brief, section 6), each test named for the part of its sentence it proves.

use crate::*;
use pack_code_workspace::forms::{AdoptArgs, AreaRef, AreaState, Dropped, Lost};
use pack_code_workspace::words;

/// The reason a kept area names.
fn kept_why(row: &AreaRow) -> Option<String> {
    match &row.state {
        AreaState::Kept { why } => Some(why.clone()),
        _ => None,
    }
}

#[test]
fn sentence_4_a_reader_who_may_not_read_the_repositorys_project_gets_no_area_from_workspace_list() {
    let mut vault = vault();
    let (repository, commit) = repository(&mut vault);
    let (task, _) = a_try(&mut vault, None, "work in an area");
    let area = open(&mut vault, None, repository, commit, task);
    // First: a member of the repository's project is given the area (the list reads it at all).
    let member = vault.let_in("a member", Some(home()));
    let seen: Vec<AreaRow> = done_as(list(&mut vault, Some(&member.key), repository, home()));
    assert_eq!(seen.iter().map(|row| row.area).collect::<Vec<_>>(), vec![area]);
    // A member of another world, with the power there, asks at their own place: no area.
    let outsider = vault.let_in("a member of another world", Some(elsewhere()));
    let theirs: Vec<AreaRow> = done_as(list(&mut vault, Some(&outsider.key), repository, elsewhere()));
    assert!(theirs.is_empty(), "a reader of another project is given no area: {theirs:?}");
    // The same outsider at the repository's project, where they hold no power: refused, nothing answered.
    assert!(matches!(list(&mut vault, Some(&outsider.key), repository, home()), CallAnswer::Refused { .. }));
    // A person with no Grant at all: refused.
    let powerless = vault.let_in("a person with no Grant", None);
    assert!(matches!(list(&mut vault, Some(&powerless.key), repository, home()), CallAnswer::Refused { .. }));
}

#[test]
fn sentence_4_a_second_try_that_calls_workspace_save_on_an_area_it_does_not_hold_gets_workspace_held_by_another() {
    let mut vault = vault();
    let (repository, commit) = repository(&mut vault);
    let member = vault.let_in("a member", Some(home()));
    let (task, _) = a_try(&mut vault, Some(&member.key), "the member's work");
    let area = open(&mut vault, Some(&member.key), repository, commit, task);
    // First: the holder's own save is let through (it is kept, because no filler can say what changed).
    let own = call(&mut vault, Some(&member.key), verbs::SAVE, &AreaRef { area }, home());
    assert!(matches!(own, CallAnswer::Done { .. }), "the holder saves: {own:?}");
    // A second person with an open try of their own (another task) is refused on this area.
    let second = vault.let_in("a second member", Some(home()));
    let _ = a_try(&mut vault, Some(&second.key), "the second member's work");
    let theirs = call(&mut vault, Some(&second.key), verbs::SAVE, &AreaRef { area }, home());
    assert_eq!(refused_word(&theirs), words::HELD_BY_ANOTHER.to_string());
    // So is the Owner, who holds no try of that task.
    assert_eq!(refused_word(&call(&mut vault, None, verbs::SAVE, &AreaRef { area }, home())), words::HELD_BY_ANOTHER.to_string());
}

#[test]
fn sentence_6_an_area_whose_save_cannot_be_done_is_kept_with_the_reason_and_no_move_of_the_packs_own_deletes_it() {
    let mut vault = vault();
    let (repository, commit) = repository(&mut vault);
    let member = vault.let_in("a member", Some(home()));
    let (task, _) = a_try(&mut vault, Some(&member.key), "work that ends");
    let area = open(&mut vault, Some(&member.key), repository, commit, task);
    vault.ticks(2);
    assert_eq!(area_of(&mut vault, repository, area).state, AreaState::Filling, "no filler laid it: it stays filling");
    give_back(&mut vault, Some(&member.key), task);
    salvage(&mut vault);
    let kept = area_of(&mut vault, repository, area);
    let why = kept_why(&kept).expect("the salvage kept the area whose save could not be done");
    assert!(why.starts_with("gate.") || why.starts_with("pack."), "the reason is the refusal's word: {why}");
    // Reopen and tick: no move of the pack's own deletes it or changes it.
    vault.reopen();
    salvage(&mut vault);
    salvage(&mut vault);
    assert_eq!(area_of(&mut vault, repository, area), kept);
}

#[test]
fn sentence_6_workspace_drop_is_given_by_name_and_its_receipt_names_what_would_be_lost_as_far_as_rows_can_name_it() {
    let mut vault = vault();
    let (repository, commit) = repository(&mut vault);
    let member = vault.let_in("a member", Some(home()));
    let (task, _) = a_try(&mut vault, Some(&member.key), "work that ends");
    let area = open(&mut vault, Some(&member.key), repository, commit, task);
    give_back(&mut vault, Some(&member.key), task);
    salvage(&mut vault);
    assert!(kept_why(&area_of(&mut vault, repository, area)).is_some());
    // A member holds no power to drop (it is given by name, in no preset).
    assert!(matches!(call(&mut vault, Some(&member.key), verbs::DROP, &AreaRef { area }, home()), CallAnswer::Refused { .. }));
    // The Owner's drop goes (by the shipped table his own `delete_items` is not asked); the receipt names the loss.
    let dropped = match call(&mut vault, None, verbs::DROP, &AreaRef { area }, home()) {
        CallAnswer::Done { output, .. } => decode::<Dropped>(&output),
        other => panic!("the drop: {other:?}"),
    };
    assert_eq!(dropped, Dropped { area, lost: Lost::NotKnown });
    assert_eq!(area_of(&mut vault, repository, area).state, AreaState::Dropped);
}

#[test]
fn sentence_8_workspace_adopt_a_new_try_takes_a_kept_area_and_names_the_try_it_goes_on_from_and_a_late_save_of_the_old_holder_is_refused() {
    let mut vault = vault();
    let (repository, commit) = repository(&mut vault);
    let first = vault.let_in("the first member", Some(home()));
    let second = vault.let_in("the second member", Some(home()));
    // The Owner's task, open to take; the first member takes it and opens an area, then gives the try back.
    let (task, first_try) = a_try_taken_by(&mut vault, &first.key, "work handed on");
    let area = open(&mut vault, Some(&first.key), repository, commit, task);
    give_back(&mut vault, Some(&first.key), task);
    salvage(&mut vault);
    assert!(kept_why(&area_of(&mut vault, repository, area)).is_some());
    // The task is open again; the second member takes it: a NEW try of the same task.
    let second_try = take(&mut vault, Some(&second.key), task);
    assert_ne!(second_try, first_try);
    let adopted: AreaNamed = done_as(call(&mut vault, Some(&second.key), verbs::ADOPT, &AdoptArgs { area, task }, home()));
    assert_eq!(adopted.area, area);
    let row = area_of(&mut vault, repository, area);
    assert_eq!((row.held_by_try, row.went_on_from), (second_try, Some(first_try)));
    // The late save of the old holder is refused; the new holder's is let through.
    assert_eq!(refused_word(&call(&mut vault, Some(&first.key), verbs::SAVE, &AreaRef { area }, home())), words::HELD_BY_ANOTHER.to_string());
    assert!(matches!(call(&mut vault, Some(&second.key), verbs::SAVE, &AreaRef { area }, home()), CallAnswer::Done { .. }));
}

/// A tick after the salvage's cadence: its job fires.
fn salvage(vault: &mut Vault) {
    vault.tick_after(pack_code_workspace::declaration::SALVAGE_EVERY_MS + 1);
}

fn area_of(vault: &mut Vault, repository: Id, area: Id) -> AreaRow {
    crate::area(vault, repository, area)
}

