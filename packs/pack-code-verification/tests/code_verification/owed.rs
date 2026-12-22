//! The four tests every pack owes (the guide, part 6), and the three task verbs against the landed `tasks` pack and
//! the landed queue (`queue_reads`): green's tree and its statement list are the real queue's.

use super::queue_reads::{RealQueue, home, with_green};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_code_verification::forms::{CampaignArgs, FaultArgs, ListArgs, ListedEntry, RaiseArgs, Rung, Started, StatementList, encode};
use pack_code_verification::{adapters, body, declaration, verbs, words};
use pack_tasks::forms::{TaskRef, TaskSeen};
use proofs_host::{Build, Vault, decode, done, refused};
use serde::Serialize;

const TEST: Purpose = Purpose::new("pack_code_verification.tests");

fn repository_project() -> Place {
    home()
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another project"]))
}

/// A repository no vault of these tests holds: for the tests of the pack alone.
fn no_repository() -> Id {
    Id::of(TEST, &[b"repository"])
}

/// The statement list of green's tree: one plain test, as the adapter's `list` reads it from the file.
fn green_list() -> StatementList {
    let file = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn merge_rows_commute() {\n        assert_eq!(merge(1, 2), merge(2, 1));\n    }\n}\n";
    adapters::list(&[("src/merge.rs".to_owned(), file.to_owned())], &adapters::ToolPins::default())
}

fn the_statement() -> ListedEntry {
    green_list().entries.remove(0)
}

/// The pack alone: no `tasks`, no queue in the build.
fn installed() -> Vault {
    let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
    vault.install(&declaration());
    vault
}

/// The pack with the landed `tasks` and the landed queue, green naming a tree whose list is [`green_list`].
fn installed_with_tasks_and_the_queue() -> RealQueue {
    with_green(&green_list())
}

/// Every verb of this pack reads its place from the input's frame: the frame names the repository's project.
fn at<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput { place: Some(place), args: encode(args), ..ActInput::default() }
}

fn list_args(q: &RealQueue) -> ListArgs {
    ListArgs { repository: q.repository, tree: Some(q.green) }
}

fn raise_args(repository: Id, from: Rung) -> RaiseArgs {
    RaiseArgs { repository, statement: the_statement().statement, from, cap: "stand-in cap of one hour".into() }
}

/// Rows of this pack's own in the store: none, ever (it keeps no kind).
fn rows_of_the_pack(vault: &mut Vault) -> Vec<String> {
    let rows = vault.stored_rows().into_iter().filter(|(key, row)| key.table.as_str().starts_with("verification.") || row.kind.as_str().starts_with("verification.")).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    vault.reopen();
    rows
}

fn holding(vault: &mut Vault, words: &[u8]) -> Vec<String> {
    let tables = vault.tables_holding(words);
    vault.reopen();
    tables
}

/// Closed, reopened and ticked: the same answers, once, and no row of the pack's own. Nothing of the pack runs by
/// itself, and the raise's task is one task before and after.
#[test]
fn close_reopen_and_tick_give_the_same_answers_once() {
    let mut q = installed_with_tasks_and_the_queue();
    let place = repository_project();
    let before = done(q.vault.owner_frame(verbs::LIST, at(&list_args(&q), place), place), &verbs::LIST).0;
    let started: Started = decode(&done(q.vault.owner_frame(verbs::RAISE, at(&raise_args(q.repository, Rung::Test), place), place), &verbs::RAISE).0);
    let tasks_before = holding(&mut q.vault, b"stand-in cap of one hour");
    q.vault.reopen();
    let receipts = q.vault.ticks(3);
    assert!(receipts.iter().all(|r| !r.verb.as_str().starts_with("verification.")), "nothing of the pack runs by itself: {receipts:?}");
    let after = done(q.vault.owner_frame(verbs::LIST, at(&list_args(&q), place), place), &verbs::LIST).0;
    assert_eq!(before, after);
    assert_eq!(holding(&mut q.vault, b"stand-in cap of one hour"), tasks_before, "the one task, once");
    let seen: TaskSeen = q.vault.owner(pack_tasks::verbs::GET, &TaskRef { task: started.task.expect("an id") }, place);
    assert_eq!(seen.task, started.task.expect("an id"));
    assert!(rows_of_the_pack(&mut q.vault).is_empty());
}

/// A person with no Grant is refused at the repository's project; a member whose reach is another project, who holds
/// the pack's powers there, is refused at the repository's project. Neither gets a word of a statement.
#[test]
fn a_second_reader_who_must_not_see_does_not_see() {
    let mut vault = installed();
    let place = repository_project();
    let args = ListArgs { repository: no_repository(), tree: None };
    let stranger = vault.let_in("a person with no Grant", None).key;
    let no_grant = refused(vault.call(Some(stranger), verbs::LIST, at(&args, place), place));
    assert_eq!(no_grant.word, core_grant::words::MISSING_POWER);
    let outsider = vault.let_in("a member of another project", Some(elsewhere())).key;
    let other_place = refused(vault.call(Some(outsider.clone()), verbs::LIST, at(&args, place), place));
    assert_eq!(other_place.word, core_grant::words::MISSING_POWER, "the member's reach is not the repository's project");
    let raise = refused(vault.call(Some(outsider), verbs::RAISE, at(&raise_args(no_repository(), Rung::Test), place), place));
    assert_eq!(raise.word, core_grant::words::MISSING_POWER);
}

/// The three verbs that start a task put no word of the repository into it: the task names the list's row by its
/// key (the repository, the tree, the list's name, the entry and its digest) and says in one fixed sentence what to
/// do; whoever takes it reads the statement through `verification.list` under their own sight. After a raise, a
/// fault trial and a campaign, no stored row holds the statement's name or its file's path, and the Owner's erase
/// of the repository takes the three tasks (each is written from the repository's row).
#[test]
fn a_task_holds_no_statement_name_and_no_path_of_the_repository() {
    let mut q = installed_with_tasks_and_the_queue();
    let (place, repository) = (repository_project(), q.repository);
    let statement = the_statement().statement;
    let fault = FaultArgs { repository, statement: statement.clone(), rung: Rung::Test, fixing_commits: Vec::new() };
    let campaign = CampaignArgs { repository, statement, budget: "stand-in budget of one hour".into() };
    done(q.vault.owner_frame(verbs::RAISE, at(&raise_args(repository, Rung::Test), place), place), &verbs::RAISE);
    let (_, trial) = done(q.vault.owner_frame(verbs::TRY_FAULTS, at(&fault, place), place), &verbs::TRY_FAULTS);
    assert_eq!(trial.word, Some(words::FAULT_TRIAL_STARTED), "the receipt says the trial started, not that faults were tried");
    done(q.vault.owner_frame(verbs::CAMPAIGN, at(&campaign, place), place), &verbs::CAMPAIGN);
    assert_eq!(holding(&mut q.vault, b"stand-in cap of one hour"), ["memory.document (memory.document_edit)"], "the tasks were written");
    for words in [&b"merge_rows_commute"[..], b"src/merge.rs", b"merge.rs"] {
        let left = holding(&mut q.vault, words);
        assert!(left.is_empty(), "rows that hold a word of the repository: {left:?}");
    }
    q.vault.erase(&RowKey::by_id(TABLE_ENTITY, repository), place);
    for words in [&b"stand-in cap of one hour"[..], b"stand-in budget of one hour"] {
        assert!(holding(&mut q.vault, words).is_empty(), "the erase of the repository took the three tasks");
    }
}

/// What a caller hands is data, not proof. A member who holds `verification.list` at one project and names a
/// repository of another project is refused: the nested read is judged at the act's place, and the REAL queue's
/// read refuses the repository there (`queue.no_such_row`, read as "not this place's repository", never as "no
/// earlier list"). The Owner, who holds every power at that place, is refused the same way; the Owner at the
/// repository's project reads it.
#[test]
fn a_repository_of_another_project_is_refused_with_no_row_read() {
    let mut q = installed_with_tasks_and_the_queue();
    let outsider = q.vault.let_in("a member of another project", Some(elsewhere())).key;
    // Naming the tree: the queue's read refuses the repository (`queue.no_such_row`). Naming none: the queue's
    // status answers the empty status to a caller whose view does not give the repository's row at the act's place,
    // so green names no tree there. Neither reads as "no earlier list".
    for (args, why) in [(list_args(&q), "the repository is not this place's (queue.no_such_row)"), (ListArgs { tree: None, ..list_args(&q) }, "green names no tree")] {
        let member = refused(q.vault.call(Some(outsider.clone()), verbs::LIST, at(&args, elsewhere()), elsewhere()));
        assert_eq!((member.word.clone(), member.why.contains(why)), (words::NOT_CHECKED_HERE, true), "judged at the member's place: {member:?}");
        let owner = refused(q.vault.owner_frame(verbs::LIST, at(&args, elsewhere()), elsewhere()));
        assert_eq!((owner.word.clone(), owner.why.contains(why)), (words::NOT_CHECKED_HERE, true), "{owner:?}");
    }
    let place = repository_project();
    done(q.vault.owner_frame(verbs::LIST, at(&list_args(&q), place), place), &verbs::LIST);
}
