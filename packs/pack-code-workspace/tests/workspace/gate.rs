//! The sentences of the gate (the brief, section 6), each test named for the part of its sentence it proves.

use crate::*;
use pack_code_workspace::forms::{AdoptArgs, AreaRef, AreaState, Dropped, HeldAreaRef, Lost, OpenArgs};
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
    let (task, held) = a_try(&mut vault, Some(&member.key), "the member's work");
    let area = open(&mut vault, Some(&member.key), repository, commit, task);
    // First: the holder's own save is let through (it is kept, because no filler can say what changed).
    let own = call(&mut vault, Some(&member.key), verbs::SAVE, &HeldAreaRef { area, acting_as: held }, home());
    assert!(matches!(own, CallAnswer::Done { .. }), "the holder saves: {own:?}");
    // A second person with an open try of their own (another task) is refused on this area, naming their try or
    // naming the holder's.
    let second = vault.let_in("a second member", Some(home()));
    let (_, theirs) = a_try(&mut vault, Some(&second.key), "the second member's work");
    for acting_as in [theirs, held] {
        let saved = call(&mut vault, Some(&second.key), verbs::SAVE, &HeldAreaRef { area, acting_as }, home());
        assert_eq!(refused_word(&saved), words::HELD_BY_ANOTHER.to_string());
    }
    // So is the Owner, who holds no try of that task.
    assert_eq!(refused_word(&call(&mut vault, None, verbs::SAVE, &HeldAreaRef { area, acting_as: held }, home())), words::HELD_BY_ANOTHER.to_string());
}

/// One person holds two tries (of two tasks); the second try's save that names itself is refused. NEED[CWS-N2]:
/// the try is the caller's word, so this proves the honest run of one person, not one that names the other try.
#[test]
fn sentence_4_one_person_with_two_tries_whose_second_try_saves_naming_itself_gets_workspace_held_by_another() {
    let mut vault = vault();
    let (repository, commit) = repository(&mut vault);
    let member = vault.let_in("a member", Some(home()));
    let (task, first_try) = a_try(&mut vault, Some(&member.key), "the first work");
    let (_, second_try) = a_try(&mut vault, Some(&member.key), "the second work");
    let area = open(&mut vault, Some(&member.key), repository, commit, task);
    let second = call(&mut vault, Some(&member.key), verbs::SAVE, &HeldAreaRef { area, acting_as: second_try }, home());
    assert_eq!(refused_word(&second), words::HELD_BY_ANOTHER.to_string());
    let closed = call(&mut vault, Some(&member.key), verbs::CLOSE, &HeldAreaRef { area, acting_as: second_try }, home());
    assert_eq!(refused_word(&closed), words::HELD_BY_ANOTHER.to_string());
    // The first try's own save is let through.
    assert!(matches!(call(&mut vault, Some(&member.key), verbs::SAVE, &HeldAreaRef { area, acting_as: first_try }, home()), CallAnswer::Done { .. }));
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
    let adopted: AreaNamed = done_as(call(&mut vault, Some(&second.key), verbs::ADOPT, &AdoptArgs { area, task, acting_as: second_try }, home()));
    assert_eq!(adopted.area, area);
    let row = area_of(&mut vault, repository, area);
    assert_eq!((row.held_by_try, row.went_on_from), (second_try, Some(first_try)));
    // The late save of the old holder is refused; the new holder's is let through.
    assert_eq!(refused_word(&call(&mut vault, Some(&first.key), verbs::SAVE, &HeldAreaRef { area, acting_as: first_try }, home())), words::HELD_BY_ANOTHER.to_string());
    assert!(matches!(call(&mut vault, Some(&second.key), verbs::SAVE, &HeldAreaRef { area, acting_as: second_try }, home()), CallAnswer::Done { .. }));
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

/// A member given `workspace.drop` by name: their drop is held for Check-in's ask of the class `delete_items`; after
/// the Owner's no the area stays kept, after his yes it is dropped.
#[test]
fn sentence_6_a_members_workspace_drop_asks_and_the_area_goes_only_after_the_yes() {
    let mut vault = vault();
    let (repository, commit) = repository(&mut vault);
    let member = vault.let_in("a member", Some(home()));
    let (task, _) = a_try(&mut vault, Some(&member.key), "work that ends");
    let area = open(&mut vault, Some(&member.key), repository, commit, task);
    give_back(&mut vault, Some(&member.key), task);
    salvage(&mut vault);
    let kept = area_of(&mut vault, repository, area);
    assert!(kept_why(&kept).is_some());
    vault.give(core_pack_api::decls::grant::Holder::person(member.person), None, &[verbs::DROP], core_grant::Reach::At(home()));
    let drop_held = |vault: &mut Vault| match call(vault, Some(&member.key), verbs::DROP, &AreaRef { area }, home()) {
        CallAnswer::Held { held, .. } => held,
        other => panic!("a member's drop is held for the ask: {other:?}"),
    };
    // The no: the area stays kept, as it was.
    let held = drop_held(&mut vault);
    let asks = vault.open_asks();
    let [ask] = asks.as_slice() else { panic!("the drop opened one ask: {asks:?}") };
    assert_eq!(ask.ask, core_checkin::AskId::of(&[&held.0.to_stored(), &ask.effect.to_stored()]), "the ask is the held drop's");
    assert_eq!(ask.class, core_pack_api::decls::checkin::classes::DELETE_ITEMS, "Check-in asks for the class delete_items");
    let deny = core_gate::core_body::part_b::checkin::AnswerArgs { ask: ask.ask, reply: core_checkin::Reply::Deny, proof: core_checkin::ProofKind::ConfirmByHand, effect: ask.effect };
    assert!(matches!(vault.owner_answer(core_gate::core_body::part_b::checkin::ANSWER, &deny, core_vault::log::log_place()), CallAnswer::Done { .. }));
    vault.ticks(8);
    assert_eq!(area_of(&mut vault, repository, area), kept, "after the no the area stays kept");
    // The yes: the area is dropped.
    let held = drop_held(&mut vault);
    vault.answer_the_ask_of(held);
    vault.ticks(8);
    assert_eq!(area_of(&mut vault, repository, area).state, AreaState::Dropped, "after the yes the area is dropped");
}

/// A tick after the salvage's cadence: its job fires.
fn salvage(vault: &mut Vault) {
    vault.tick_after(pack_code_workspace::declaration::SALVAGE_EVERY_MS + 1);
}

fn area_of(vault: &mut Vault, repository: Id, area: Id) -> AreaRow {
    crate::area(vault, repository, area)
}


/// The repository sits in a started project. An open at the whole world (where a task outside the project is
/// shown) is refused with its word and writes no row; an area opened in the project for a task there is not kept
/// by the job while its try is open, and `workspace.drop` cannot reach it.
#[test]
fn sentence_6_an_area_whose_task_is_outside_the_repositorys_project_is_never_opened_and_a_live_area_is_not_kept() {
    use pack_code_history::forms::{CommitRecordArgs, CommitRecorded, FileBytes, Kept, RegisterArgs, RepositoryNamed, TreeHanded};
    use pack_tasks::forms as tasks;
    let mut vault = vault();
    let project = vault.start_project("a project of code", home().world);
    let named: RepositoryNamed = done_as(call(&mut vault, None, pack_code_history::verbs::REPO_REGISTER, &RegisterArgs { name: "a repository".into(), kept: Kept::InVault, came_from: String::new() }, project));
    let files = vec![FileBytes { path: "README.md".into(), mode: 0o100644, bytes: b"the bytes\n".to_vec() }];
    let recorded: CommitRecorded = done_as(call(&mut vault, None, pack_code_history::verbs::COMMIT_RECORD, &CommitRecordArgs { repository: named.repository, parent: None, message: "first".into(), tree: TreeHanded::Files(files), evidence: Vec::new() }, project));
    let (outside, _) = a_try(&mut vault, None, "work at the whole world");
    let refused = call(&mut vault, None, verbs::OPEN, &OpenArgs { repository: named.repository, commit: recorded.commit, task: outside }, home());
    assert_eq!(refused_word(&refused), words::OUTSIDE_THE_REPOSITORY.to_string());
    let none: Vec<AreaRow> = done_as(list(&mut vault, None, named.repository, home()));
    assert!(none.is_empty(), "the refused open wrote no area: {none:?}");
    // A task in the project, taken there: the area opened there stays live through the job's runs.
    let in_project = |vault: &mut Vault, verb, args: Vec<u8>| vault.call(None, verb, core_pack_api::ActInput { args, ..core_pack_api::ActInput::default() }, project);
    let create = tasks::CreateArgs { open_to_take: Some(true), ..tasks::CreateArgs::line("work in the project") };
    let created: tasks::Created = done_as(in_project(&mut vault, pack_tasks::verbs::CREATE, postcard::to_allocvec(&create).unwrap()));
    let _: tasks::Moved = done_as(in_project(&mut vault, pack_tasks::verbs::TAKE, postcard::to_allocvec(&tasks::TaskRef { task: created.task }).unwrap()));
    let named_area: AreaNamed = done_as(call(&mut vault, None, verbs::OPEN, &OpenArgs { repository: named.repository, commit: recorded.commit, task: created.task }, project));
    salvage(&mut vault);
    salvage(&mut vault);
    let row = area_of(&mut vault, named.repository, named_area.area);
    assert_eq!(kept_why(&row), None, "the job read the open try and did not keep the area: {row:?}");
    assert_eq!(refused_word(&call(&mut vault, None, verbs::DROP, &AreaRef { area: named_area.area }, project)), words::INVALID.to_string());
}

/// THE GAP of CWS-N2, recorded: one person holds two tries, and a run of the SECOND try names the FIRST try in
/// `acting_as`. The act's context names no try, so its save is let through today. NEED[CWS-N2]: when the core names
/// the caller's try, this save is refused `workspace.held_by_another` and this test turns round.
#[test]
fn need_cws_n2_one_persons_second_try_that_names_the_first_try_in_acting_as_saves_today() {
    let mut vault = vault();
    let (repository, commit) = repository(&mut vault);
    let member = vault.let_in("a member", Some(home()));
    let (task, first_try) = a_try(&mut vault, Some(&member.key), "the first work");
    let (_, _second_try) = a_try(&mut vault, Some(&member.key), "the second work");
    let area = open(&mut vault, Some(&member.key), repository, commit, task);
    // The second try's run: the same key, the first try's id as its word.
    assert!(matches!(call(&mut vault, Some(&member.key), verbs::SAVE, &HeldAreaRef { area, acting_as: first_try }, home()), CallAnswer::Done { .. }));
}

/// A holder names a commit of ANOTHER repository that they CAN read: `code` refuses a commit of another repository,
/// so the open is `workspace.not_there` and writes no area (the view alone does not refuse it).
#[test]
fn sentence_4_an_open_that_names_a_commit_of_another_repository_the_holder_can_read_is_refused_and_writes_no_area() {
    use pack_code_history::forms::{At, CommitRecordArgs, CommitRecorded, FileBytes, Kept, ReadArgs, ReadWhat, RegisterArgs, RepositoryNamed, TreeHanded};
    let mut vault = vault();
    let (repository, _) = repository(&mut vault);
    let other: RepositoryNamed = owner(&mut vault, pack_code_history::verbs::REPO_REGISTER, &RegisterArgs { name: "another repository".into(), kept: Kept::InVault, came_from: String::new() });
    let files = vec![FileBytes { path: "other.md".into(), mode: 0o100644, bytes: b"of the other repository\n".to_vec() }];
    let theirs: CommitRecorded = owner(&mut vault, pack_code_history::verbs::COMMIT_RECORD, &CommitRecordArgs { repository: other.repository, parent: None, message: "other".into(), tree: TreeHanded::Files(files), evidence: Vec::new() });
    let member = vault.let_in("a member", Some(home()));
    // The member CAN read that commit in its own repository.
    let read = call(&mut vault, Some(&member.key), pack_code_history::verbs::READ, &ReadArgs { repository: other.repository, at: At::Commit(theirs.commit), what: ReadWhat::Tree }, home());
    assert!(matches!(read, CallAnswer::Done { .. }), "the member reads the other repository's commit: {read:?}");
    let (task, _) = a_try(&mut vault, Some(&member.key), "the member's work");
    let refused = call(&mut vault, Some(&member.key), verbs::OPEN, &OpenArgs { repository, commit: theirs.commit, task }, home());
    assert_eq!(refused_word(&refused), words::NOT_THERE.to_string());
    let none: Vec<AreaRow> = done_as(list(&mut vault, None, repository, home()));
    assert!(none.is_empty(), "the refused open wrote no area: {none:?}");
}

/// A holder who may read the repository names a commit of a repository they may not read: the open is refused and
/// writes no area.
#[test]
fn sentence_4_an_open_that_names_a_commit_of_a_repository_the_holder_may_not_read_is_refused_and_writes_no_area() {
    use pack_code_history::forms::{CommitRecordArgs, CommitRecorded, FileBytes, Kept, RegisterArgs, RepositoryNamed, TreeHanded};
    let mut vault = vault();
    let (repository, _) = repository(&mut vault);
    let hidden: RepositoryNamed = done_as(call(&mut vault, None, pack_code_history::verbs::REPO_REGISTER, &RegisterArgs { name: "a hidden repository".into(), kept: Kept::InVault, came_from: String::new() }, elsewhere()));
    let files = vec![FileBytes { path: "secret.md".into(), mode: 0o100644, bytes: b"not for the member\n".to_vec() }];
    let theirs: CommitRecorded = done_as(call(&mut vault, None, pack_code_history::verbs::COMMIT_RECORD, &CommitRecordArgs { repository: hidden.repository, parent: None, message: "hidden".into(), tree: TreeHanded::Files(files), evidence: Vec::new() }, elsewhere()));
    let member = vault.let_in("a member", Some(home()));
    let (task, _) = a_try(&mut vault, Some(&member.key), "the member's work");
    let refused = call(&mut vault, Some(&member.key), verbs::OPEN, &OpenArgs { repository, commit: theirs.commit, task }, home());
    assert_eq!(refused_word(&refused), words::NOT_THERE.to_string());
    let none: Vec<AreaRow> = done_as(list(&mut vault, None, repository, home()));
    assert!(none.is_empty(), "the refused open wrote no area: {none:?}");
}
