//! The sentences of the gate (the brief, section 6), each test named for the part of its sentence it proves.

use crate::*;
use pack_code_workspace::forms::{AdoptArgs, HeldAreaRef};
use pack_code_workspace::words;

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

/// One person's try ends, the same person takes the task again (a NEW try) and adopts the kept area: a late save
/// that names the old try is refused. NEED[CWS-N2]: proved for an honest stale run, which names its own try.
#[test]
fn sentence_8_after_one_persons_new_try_adopts_the_area_a_late_save_naming_the_old_try_is_refused() {
    let mut vault = vault();
    let (repository, commit) = repository(&mut vault);
    let member = vault.let_in("a member", Some(home()));
    let (task, old_try) = a_try_taken_by(&mut vault, &member.key, "work taken again");
    let area = open(&mut vault, Some(&member.key), repository, commit, task);
    give_back(&mut vault, Some(&member.key), task);
    salvage(&mut vault);
    let new_try = take(&mut vault, Some(&member.key), task);
    assert_ne!(new_try, old_try);
    // An adopt that names the old try is refused; the new try's is applied.
    assert_eq!(refused_word(&call(&mut vault, Some(&member.key), verbs::ADOPT, &AdoptArgs { area, task, acting_as: old_try }, home())), words::NO_OPEN_TRY.to_string());
    let _: AreaNamed = done_as(call(&mut vault, Some(&member.key), verbs::ADOPT, &AdoptArgs { area, task, acting_as: new_try }, home()));
    assert_eq!(refused_word(&call(&mut vault, Some(&member.key), verbs::SAVE, &HeldAreaRef { area, acting_as: old_try }, home())), words::HELD_BY_ANOTHER.to_string());
    assert!(matches!(call(&mut vault, Some(&member.key), verbs::SAVE, &HeldAreaRef { area, acting_as: new_try }, home()), CallAnswer::Done { .. }));
}

/// A tick after the salvage's cadence: its job fires.
fn salvage(vault: &mut Vault) {
    vault.tick_after(pack_code_workspace::declaration::SALVAGE_EVERY_MS + 1);
}

// Loss: the same person's next try saves over the area their old try still holds, without adopting it first.
#[test]
fn a_new_try_cannot_save_an_area_still_held_by_the_old_try_before_it_adopts_it() {
    let mut vault = vault();
    let (repository, commit) = repository(&mut vault);
    let member = vault.let_in("a member", Some(home()));
    let (task, old_try) = a_try_taken_by(&mut vault, &member.key, "work taken again");
    let area = open(&mut vault, Some(&member.key), repository, commit, task);
    give_back(&mut vault, Some(&member.key), task);
    salvage(&mut vault);
    let new_try = take(&mut vault, Some(&member.key), task);
    assert_ne!(new_try, old_try);
    assert_eq!(refused_word(&call(&mut vault, Some(&member.key), verbs::SAVE, &HeldAreaRef { area, acting_as: new_try }, home())), words::HELD_BY_ANOTHER.to_string());
}
