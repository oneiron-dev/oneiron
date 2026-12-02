//! The four tests every pack owes (the guide, part 6), and the three task verbs against the landed `tasks` pack and
//! the landed queue (`queue_reads`): green's tree and its statement list are the real queue's.

use super::queue_reads::{RealQueue, home, with_green};
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_code_verification::forms::{CampaignArgs, FaultArgs, ListArgs, ListedEntry, Listing, RaiseArgs, Rung, Started, StatementList, TaskBrief, TaskCreateArgs, TaskCreated, TaskRole, TaskState, encode};
use pack_code_verification::{PACK, adapters, body, declaration, verbs, words};
use pack_tasks::forms::{Brief, CreateArgs, Created, TaskRef, TaskSeen};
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

/// The stored large bytes that hold `words`, each named by the tables of the rows that use them.
fn large_bytes(vault: &mut Vault, words: &[u8]) -> Vec<String> {
    let files = vault.large_bytes_holding(words);
    vault.reopen();
    files
}

/// Installed with the core's verb and one tick, nothing by hand; its verbs answer through the Gate. The list shows
/// green's statement at rung 1 with its next step, read through the REAL queue (`queue.status`, then
/// `queue.contract.output` of green's tree); a raise writes ONE task through the real `tasks.create`, at the
/// repository's project, and the task names the repository and the tree. The rung is the list's: a `from` the list
/// does not bear out, and a statement the list does not hold, start nothing.
#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut q = installed_with_tasks_and_the_queue();
    let (place, repository) = (repository_project(), q.repository);
    for args in [list_args(&q), ListArgs { tree: None, ..list_args(&q) }] {
        let listed: Listing = decode(&done(q.vault.owner_frame(verbs::LIST, at(&args, place), place), &verbs::LIST).0);
        assert_eq!(listed.tree, Some(q.green), "green's tree, as the real pointer names it");
        assert_eq!(listed.statements.iter().map(|s| (s.statement.symbol.as_str(), s.rung, s.sentence.as_str())).collect::<Vec<_>>(), vec![("tests::merge_rows_commute", Rung::Test, "not checked on this tree")]);
    }
    let wrong_rung = refused(q.vault.owner_frame(verbs::RAISE, at(&raise_args(repository, Rung::Specification), place), place));
    assert_eq!(wrong_rung.word, words::NOT_ONE_RUNG_UP, "the list holds it at rung 1, whatever the caller says: {wrong_rung:?}");
    let mut unknown = raise_args(repository, Rung::Test);
    unknown.statement.symbol = "tests::no_such_law".into();
    assert_eq!(refused(q.vault.owner_frame(verbs::RAISE, at(&unknown, place), place)).word, words::NOT_CHECKED_HERE);
    let mut lean = raise_args(repository, Rung::Specification);
    lean.statement.file = "proofs/Merge.lean".into();
    assert_eq!(refused(q.vault.owner_frame(verbs::RAISE, at(&lean, place), place)).word, words::NO_ADAPTER, "no adapter of this build reads a Lean file");
    assert!(holding(&mut q.vault, b"stand-in cap of one hour").is_empty(), "a refused raise wrote nothing");

    let (output, receipt) = done(q.vault.owner_frame(verbs::RAISE, at(&raise_args(repository, Rung::Test), place), place), &verbs::RAISE);
    assert_eq!(receipt.word, Some(words::RAISED));
    let started: Started = decode(&output);
    let task = started.task.expect("the task's id, as tasks.create answered it");
    let seen: TaskSeen = q.vault.owner(pack_tasks::verbs::GET, &TaskRef { task }, place);
    assert_eq!(seen.line, "raise one statement to a property");
    let brief: pack_tasks::forms::BriefSeen = q.vault.owner(pack_tasks::verbs::BRIEF, &pack_tasks::forms::BriefRef { task, revision: 0 }, place);
    let limits = brief.brief.limits.join("\n");
    assert!(limits.contains(&repository.to_hex()) && limits.contains(&q.green.to_hex()) && limits.contains("entry 0 "), "the task names the list's row and the entry: {limits}");
    assert!(rows_of_the_pack(&mut q.vault).is_empty(), "the task is a row of the tasks pack; this pack keeps none");
}

/// Through the Gate and the real queue, a tree with a plain test, a property, a fuzz target and a Kani harness lists
/// them at rungs 1, 2, 2 and 3, each "not checked on this tree" with its next step: run the check (no verdict file
/// is at hand before `sandbox-runner`).
#[test]
fn the_list_shows_rungs_one_two_two_three_and_the_next_step_through_the_gate() {
    use pack_code_verification::forms::Next;
    let files = [
        ("src/merge.rs", "#[cfg(test)]\nmod tests {\n    #[test]\n    fn merge_rows_commute() {}\n}\n"),
        ("tests/props.rs", "proptest! {\n    #[test]\n    fn merge_is_total(a in 0u8..9) {\n        merge(a, a);\n    }\n}\n"),
        ("fuzz/fuzz_targets/decode.rs", "fuzz_target!(|data: &[u8]| {\n    let _ = decode(data);\n});\n"),
        ("src/proofs.rs", "#[kani::proof]\n#[kani::unwind(4)]\nfn tombstone_outlives_its_row() {}\n"),
    ];
    let list = adapters::list(&files.map(|(path, text)| (path.to_owned(), text.to_owned())), &adapters::ToolPins::default());
    let mut q = with_green(&list);
    let place = repository_project();
    let listed: Listing = decode(&done(q.vault.owner_frame(verbs::LIST, at(&list_args(&q), place), place), &verbs::LIST).0);
    let mut got: Vec<_> = listed.statements.iter().map(|s| (s.rung, s.statement.file.as_str(), s.sentence.as_str(), s.next.clone())).collect();
    got.sort_by_key(|g| (g.0, g.1));
    let unchecked = |rung, file| (rung, file, "not checked on this tree", Next::RunTheCheck);
    assert_eq!(got, [unchecked(Rung::Test, "src/merge.rs"), unchecked(Rung::Property, "fuzz/fuzz_targets/decode.rs"), unchecked(Rung::Property, "tests/props.rs"), unchecked(Rung::Specification, "src/proofs.rs")]);
}

/// The forms of `tasks.create` spelled in this crate are the landed pack's own, byte for byte: one request, one
/// answer.
#[test]
fn the_forms_of_tasks_create_are_the_landed_packs_byte_for_byte() {
    let brief = |objective: &str| (objective.to_owned(), "why".to_owned(), vec!["cap: 1".to_owned()], vec!["src/merge.rs".to_owned()], vec!["holds".to_owned()], vec!["unsure".to_owned()]);
    let (objective, intent, limits, read_first, done_means, ask_when) = brief("one rung up");
    let parent = Some(Id::of(TEST, &[b"parent"]));
    let mine = TaskCreateArgs {
        line: "raise a law".into(),
        role: TaskRole::Task,
        brief: TaskBrief { objective: objective.clone(), intent: intent.clone(), limits: limits.clone(), read_first: read_first.clone(), done_means: done_means.clone(), ask_when: ask_when.clone() },
        parent,
        waits_on: vec![no_repository()],
        due: None,
        type_ref: None,
        assignee: parent,
        open_to_take: Some(true),
        watch: false,
        origin: None,
        written_from: Vec::new(),
        caller_key: None,
    };
    let theirs = CreateArgs {
        brief: Brief { objective, intent, limits, read_first, done_means, ask_when },
        parent,
        waits_on: vec![no_repository()],
        assignee: parent,
        open_to_take: Some(true),
        ..CreateArgs::line("raise a law")
    };
    assert_eq!(encode(&mine), postcard::to_allocvec(&theirs).expect("plain data"), "written_from is written, an absent caller_key is not");
    for already_stood in [false, true] {
        let answered = Created { task: no_repository(), state: pack_tasks::forms::TaskState::Open, already_stood };
        let bytes = postcard::to_allocvec(&answered).expect("plain data");
        assert_eq!(encode(&TaskCreated { task: no_repository(), state: TaskState::Open, already_stood }), bytes);
        assert_eq!(postcard::from_bytes::<TaskCreated>(&bytes).expect("the answer reads").already_stood, already_stood);
    }
    let sent = encode(&mine);
    let read: CreateArgs = postcard::from_bytes::<pack_tasks::forms::CreateArgsSecond>(&sent).expect("the tasks pack reads the request with no key as its second form").into();
    assert_eq!(read, theirs);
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

/// An erase reaches everything, with this pack's body switched off: the one row that holds the caller's words is
/// the task a raise wrote, and it is written FROM the repository's row (`written_from`): the Owner's erase of the
/// REPOSITORY takes the task and leaves the caller's cap in no stored row, and no row of this pack's stands before
/// or after.
#[test]
fn an_erase_reaches_everything_with_the_body_switched_off() {
    let mut q = installed_with_tasks_and_the_queue();
    let place = repository_project();
    let started: Started = decode(&done(q.vault.owner_frame(verbs::RAISE, at(&raise_args(q.repository, Rung::Test), place), place), &verbs::RAISE).0);
    assert!(started.task.is_some());
    // Where the words sit before the erase: the check below can see them.
    assert_eq!(holding(&mut q.vault, b"stand-in cap of one hour"), ["memory.document (memory.document_edit)"], "the cap sits in the task's brief");
    // The statement's name and its file's path sit in no row: they are in the list the queue keeps as large bytes of
    // its row, and are looked for there first.
    for words in [&b"merge_rows_commute"[..], b"src/merge.rs"] {
        let files = large_bytes(&mut q.vault, words);
        assert!(files.iter().any(|file| file.contains("queue.")), "the list's bytes sit in the large bytes of the queue's row: {files:?}");
        assert_eq!(holding(&mut q.vault, words), Vec::<String>::new(), "no row holds a word of the statement");
    }
    done(q.vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    q.vault.erase(&RowKey::by_id(TABLE_ENTITY, q.repository), place);
    for words in [&b"merge_rows_commute"[..], b"src/merge.rs"] {
        let left = large_bytes(&mut q.vault, words);
        assert!(left.is_empty(), "large bytes that still hold the erased repository's list's words: {left:?}");
    }
    let left = holding(&mut q.vault, b"stand-in cap of one hour");
    assert!(left.is_empty(), "rows that still hold the erased repository's task's words: {left:?}");
    assert!(rows_of_the_pack(&mut q.vault).is_empty());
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

/// A member who holds `verification.list` at the repository's own project lists a tree: the nested
/// `queue.contract.output` is judged under the member's audience, and the real queue's member preset holds it.
/// Green itself the member is not shown here: `queue.status` reads the pointer through `code.pointer.read` under
/// the member's sight, and the stand-in of `code-history` puts that power in no preset (its preset waits for that
/// pack); the list then says that green names no tree, and starts nothing.
#[test]
fn a_member_at_the_repositorys_own_project_lists() {
    let mut q = installed_with_tasks_and_the_queue();
    let place = repository_project();
    let member_key = q.vault.let_in("a member of the repository's project", Some(place)).key;
    let listed: Listing = decode(&done(q.vault.call(Some(member_key.clone()), verbs::LIST, at(&list_args(&q), place), place), &verbs::LIST).0);
    assert_eq!(listed.statements.iter().map(|s| s.statement.symbol.as_str()).collect::<Vec<_>>(), ["tests::merge_rows_commute"]);
    let unseen = refused(q.vault.call(Some(member_key), verbs::LIST, at(&ListArgs { tree: None, ..list_args(&q) }, place), place));
    assert_eq!((unseen.word, unseen.why.as_str()), (words::NOT_CHECKED_HERE, "green names no tree"));
}

/// The brief's places of the five keys (section 2): `verification.person_sees` at the vault or a project; the four
/// others at a project only. The Owner's value of any of the four at the vault is refused; of `person_sees`, done.
#[test]
fn four_keys_sit_at_a_project_only_and_person_sees_also_at_the_vault() {
    use core_pack_api::decls::setting::Value;
    use pack_code_verification::keys;
    let mut vault = installed();
    done(vault.set(None, keys::PERSON_SEES, Value::List(vec![Value::Text("rung_lowered".into())])), &keys::PERSON_SEES);
    for (key, value) in [(keys::OFFER_AUTOHARNESS, Value::Bool(false)), (keys::SOLVER_LIMIT_IN, Value::Name(core_pack_api::base::register::Name::new("seconds"))), (keys::BITES_SEEDED_FAULTS, Value::Int(8)), (keys::BITES_PROOF_RUNG, Value::Name(core_pack_api::base::register::Name::new("at_rung")))] {
        let at_the_vault = refused(vault.set(None, key.clone(), value));
        assert!(!at_the_vault.word.as_str().is_empty(), "{key}: refused at the vault");
    }
}
