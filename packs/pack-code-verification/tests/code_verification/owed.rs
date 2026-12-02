//! The four tests every pack owes (the guide, part 6), and the three task verbs against the landed `tasks` pack.

use super::queue_reads;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use pack_code_verification::forms::{CampaignArgs, FaultArgs, ListArgs, ListedEntry, Listing, RaiseArgs, Rung, Started, StatementList, TaskBrief, TaskCreateArgs, TaskCreated, TaskRole, TaskState, encode};
use pack_code_verification::{PACK, adapters, body, declaration, verbs, words};
use pack_tasks::forms::{Brief, CreateArgs, Created, TaskRef, TaskSeen};
use proofs_host::{Build, Vault, done, refused};
use serde::Serialize;

const TEST: Purpose = Purpose::new("pack_code_verification.tests");

fn repository_project() -> Place {
    Place::whole_world(Id::of(TEST, &[b"a repository's project"]))
}

fn elsewhere() -> Place {
    Place::whole_world(Id::of(TEST, &[b"another project"]))
}

fn repository() -> Id {
    Id::of(TEST, &[b"repository"])
}

fn green() -> Id {
    Id::of(TEST, &[b"green's tree"])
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

/// The pack with the landed `tasks` pack and the queue's two read verbs: installed by the core's verb, one tick each.
fn installed_with_tasks_and_the_queues_reads() -> Vault {
    installed_with_reads(queue_reads::body(repository(), repository_project(), green(), vec![(green(), encode(&green_list()))]))
}

fn installed_with_reads(reads: queue_reads::QueueReads) -> Vault {
    let build = Build::default().with_pack(pack_tasks::declaration(), pack_tasks::body()).with_pack(queue_reads::declaration(), reads).with_pack(declaration(), body());
    let mut vault = Vault::open(build);
    vault.install(&pack_tasks::declaration());
    vault.install(&queue_reads::declaration());
    vault.install(&declaration());
    vault
}

/// Every verb of this pack reads its place from the input's frame: the frame names the repository's project.
fn at<T: Serialize>(args: &T, place: Place) -> ActInput {
    ActInput { place: Some(place), args: encode(args), ..ActInput::default() }
}

fn list_args() -> ListArgs {
    ListArgs { repository: repository(), tree: Some(green()) }
}

fn raise_args(from: Rung) -> RaiseArgs {
    RaiseArgs { repository: repository(), statement: the_statement().statement, from, cap: "stand-in cap of one hour".into() }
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

/// Installed with the core's verb and one tick, nothing by hand; its verbs answer through the Gate. The list shows
/// green's statement at rung 1 with its next step; a raise writes ONE task through the real `tasks.create`, at the
/// repository's project, and the task names the repository and the tree. The rung is the list's: a `from` the list
/// does not bear out, and a statement the list does not hold, start nothing.
#[test]
fn installed_and_used_with_no_step_by_hand() {
    let mut vault = installed_with_tasks_and_the_queues_reads();
    let place = repository_project();
    let listed: Listing = postcard::from_bytes(&done(vault.owner_frame(verbs::LIST, at(&list_args(), place), place), &verbs::LIST).0).expect("the listing's form");
    assert_eq!(listed.statements.iter().map(|s| (s.statement.symbol.as_str(), s.rung, s.sentence.as_str())).collect::<Vec<_>>(), vec![("tests::merge_rows_commute", Rung::Test, "not checked on this tree")]);
    let wrong_rung = refused(vault.owner_frame(verbs::RAISE, at(&raise_args(Rung::Specification), place), place));
    assert_eq!(wrong_rung.word, words::NOT_ONE_RUNG_UP, "the list holds it at rung 1, whatever the caller says: {wrong_rung:?}");
    let mut unknown = raise_args(Rung::Test);
    unknown.statement.symbol = "tests::no_such_law".into();
    assert_eq!(refused(vault.owner_frame(verbs::RAISE, at(&unknown, place), place)).word, words::NOT_CHECKED_HERE);
    let mut lean = raise_args(Rung::Specification);
    lean.statement.file = "proofs/Merge.lean".into();
    assert_eq!(refused(vault.owner_frame(verbs::RAISE, at(&lean, place), place)).word, words::NO_ADAPTER, "no adapter of this build reads a Lean file");
    assert!(holding(&mut vault, b"merge_rows_commute").is_empty(), "a refused raise wrote nothing");

    let (output, receipt) = done(vault.owner_frame(verbs::RAISE, at(&raise_args(Rung::Test), place), place), &verbs::RAISE);
    assert_eq!(receipt.word, Some(words::RAISED));
    let started: Started = postcard::from_bytes(&output).expect("the form of a started task");
    let task = started.task.expect("the task's id, as tasks.create answered it");
    let seen: TaskSeen = vault.owner(pack_tasks::verbs::GET, &TaskRef { task }, place);
    assert_eq!(seen.line, "raise one statement to a property");
    let brief: pack_tasks::forms::BriefSeen = vault.owner(pack_tasks::verbs::BRIEF, &pack_tasks::forms::BriefRef { task, revision: 0 }, place);
    let limits = brief.brief.limits.join("\n");
    assert!(limits.contains(&repository().to_hex()) && limits.contains(&green().to_hex()) && limits.contains("entry 0 "), "the task names the list's row and the entry: {limits}");
    assert!(rows_of_the_pack(&mut vault).is_empty(), "the task is a row of the tasks pack; this pack keeps none");
}

/// Through the Gate, a tree with a plain test, a property, a fuzz target and a Kani harness lists them at rungs 1, 2,
/// 2 and 3, each "not checked on this tree" with its next step: run the check (no verdict file is at hand before
/// `sandbox-runner`).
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
    let mut vault = installed_with_reads(queue_reads::body(repository(), repository_project(), green(), vec![(green(), encode(&list))]));
    let place = repository_project();
    let listed: Listing = postcard::from_bytes(&done(vault.owner_frame(verbs::LIST, at(&list_args(), place), place), &verbs::LIST).0).expect("the listing's form");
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
        waits_on: vec![green()],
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
        waits_on: vec![green()],
        assignee: parent,
        open_to_take: Some(true),
        ..CreateArgs::line("raise a law")
    };
    assert_eq!(encode(&mine), postcard::to_allocvec(&theirs).expect("plain data"), "written_from is written, an absent caller_key is not");
    for already_stood in [false, true] {
        let answered = Created { task: green(), state: pack_tasks::forms::TaskState::Open, already_stood };
        let bytes = postcard::to_allocvec(&answered).expect("plain data");
        assert_eq!(encode(&TaskCreated { task: green(), state: TaskState::Open, already_stood }), bytes);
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
    let mut vault = installed_with_tasks_and_the_queues_reads();
    let place = repository_project();
    let before = done(vault.owner_frame(verbs::LIST, at(&list_args(), place), place), &verbs::LIST).0;
    let started: Started = postcard::from_bytes(&done(vault.owner_frame(verbs::RAISE, at(&raise_args(Rung::Test), place), place), &verbs::RAISE).0).expect("the form");
    let tasks_before = holding(&mut vault, b"merge_rows_commute");
    vault.reopen();
    let receipts = vault.ticks(3);
    assert!(receipts.iter().all(|r| !r.verb.as_str().starts_with("verification.")), "nothing of the pack runs by itself: {receipts:?}");
    let after = done(vault.owner_frame(verbs::LIST, at(&list_args(), place), place), &verbs::LIST).0;
    assert_eq!(before, after);
    assert_eq!(holding(&mut vault, b"merge_rows_commute"), tasks_before, "the one task, once");
    let seen: TaskSeen = vault.owner(pack_tasks::verbs::GET, &TaskRef { task: started.task.expect("an id") }, place);
    assert_eq!(seen.task, started.task.expect("an id"));
    assert!(rows_of_the_pack(&mut vault).is_empty());
}

/// A person with no Grant is refused at the repository's project; a member whose reach is another project, who holds
/// the pack's powers there, is refused at the repository's project. Neither gets a word of a statement.
#[test]
fn a_second_reader_who_must_not_see_does_not_see() {
    let mut vault = installed();
    let place = repository_project();
    let gus = vault.let_in("Gus", None).key;
    let no_grant = refused(vault.call(Some(gus), verbs::LIST, at(&list_args(), place), place));
    assert_eq!(no_grant.word, core_grant::words::MISSING_POWER);
    let mia = vault.let_in("Mia", Some(elsewhere())).key;
    let other_place = refused(vault.call(Some(mia), verbs::LIST, at(&list_args(), place), place));
    assert_eq!(other_place.word, core_grant::words::MISSING_POWER, "her reach is not the repository's project");
    let raise = refused(vault.call(Some(mia), verbs::RAISE, at(&raise_args(Rung::Test), place), place));
    assert_eq!(raise.word, core_grant::words::MISSING_POWER);
}

/// An erase reaches everything, with this pack's body switched off: the one row that holds the caller's words is
/// the task a raise wrote (it holds no word of the repository: `a_task_holds_no_statement_name_and_no_path_of_the_repository`);
/// the Owner's erase of it leaves the caller's cap in no stored row, and no row of this pack's stands before or after.
#[test]
fn an_erase_reaches_everything_with_the_body_switched_off() {
    let mut vault = installed_with_tasks_and_the_queues_reads();
    let place = repository_project();
    let started: Started = postcard::from_bytes(&done(vault.owner_frame(verbs::RAISE, at(&raise_args(Rung::Test), place), place), &verbs::RAISE).0).expect("the form");
    let task = started.task.expect("the task's id");
    // Where the words sit before the erase: the check below can see them.
    assert_eq!(holding(&mut vault, b"stand-in cap of one hour"), ["memory.document (memory.document_edit)"], "the cap sits in the task's brief");
    done(vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    vault.erase(&RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, task), place);
    for words in [&b"merge_rows_commute"[..], b"stand-in cap of one hour", b"src/merge.rs"] {
        let left = holding(&mut vault, words);
        assert!(left.is_empty(), "rows that still hold the erased task's words: {left:?}");
    }
    assert!(rows_of_the_pack(&mut vault).is_empty());
}

/// The three verbs that start a task put no word of the repository into it: the task names the list's row by its
/// key (the repository, the tree, the list's name, the entry and its digest) and says in one fixed sentence what to
/// do; whoever takes it reads the statement through `verification.list` under their own sight. So a repository's
/// erase has no word of it to reach in a task: after a raise, a fault trial and a campaign, no stored row holds the
/// statement's name or its file's path (this fixture keeps no repository row to erase; the scan is over every
/// stored row, which is what such an erase would have to leave clean).
#[test]
fn a_task_holds_no_statement_name_and_no_path_of_the_repository() {
    let mut vault = installed_with_tasks_and_the_queues_reads();
    let place = repository_project();
    let statement = the_statement().statement;
    let fault = FaultArgs { repository: repository(), statement: statement.clone(), rung: Rung::Test, fixing_commits: Vec::new() };
    let campaign = CampaignArgs { repository: repository(), statement, budget: "stand-in budget of one hour".into() };
    done(vault.owner_frame(verbs::RAISE, at(&raise_args(Rung::Test), place), place), &verbs::RAISE);
    done(vault.owner_frame(verbs::TRY_FAULTS, at(&fault, place), place), &verbs::TRY_FAULTS);
    done(vault.owner_frame(verbs::CAMPAIGN, at(&campaign, place), place), &verbs::CAMPAIGN);
    assert_eq!(holding(&mut vault, b"stand-in cap of one hour"), ["memory.document (memory.document_edit)"], "the tasks were written");
    for words in [&b"merge_rows_commute"[..], b"src/merge.rs", b"merge.rs"] {
        let left = holding(&mut vault, words);
        assert!(left.is_empty(), "rows that hold a word of the repository: {left:?}");
    }
}

/// What a caller hands is data, not proof. A member who holds `verification.list` at one project and names a
/// repository of another project is refused: the nested read is judged at the act's place, and the queue's read
/// refuses the repository there (`queue.no_such_row`, read as "not this place's repository", never as "no earlier
/// list"). The Owner, who holds every power at that place, is refused the same way. No row of the queue is read in
/// either case; the Owner at the repository's project reads it.
#[test]
fn a_repository_of_another_project_is_refused_with_no_row_read() {
    let reads = queue_reads::body(repository(), repository_project(), green(), vec![(green(), encode(&green_list()))]);
    let rows_read = std::sync::Arc::clone(&reads.rows_read);
    let mut vault = installed_with_reads(reads);
    let mia = vault.let_in("Mia", Some(elsewhere())).key;
    for args in [list_args(), ListArgs { tree: None, ..list_args() }] {
        let member = refused(vault.call(Some(mia), verbs::LIST, at(&args, elsewhere()), elsewhere()));
        assert_eq!(member.word, words::NOT_CHECKED_HERE, "{member:?}");
        assert!(member.why.contains(queue_reads::NO_SUCH_ROW.as_str()), "the nested read is judged at her place: {member:?}");
        assert!(member.why.contains("the repository is not this place's"), "never \"no earlier list\": {member:?}");
        let owner = refused(vault.owner_frame(verbs::LIST, at(&args, elsewhere()), elsewhere()));
        assert_eq!(owner.word, words::NOT_CHECKED_HERE, "{owner:?}");
        assert!(owner.why.contains(queue_reads::NO_SUCH_ROW.as_str()), "refused by the queue's read: {owner:?}");
    }
    assert_eq!(rows_read.load(std::sync::atomic::Ordering::SeqCst), 0, "no row of the queue was read");
    let place = repository_project();
    done(vault.owner_frame(verbs::LIST, at(&list_args(), place), place), &verbs::LIST);
    assert_eq!(rows_read.load(std::sync::atomic::Ordering::SeqCst), 1, "the repository's own project reads it");
}

/// A member who holds `verification.list` at the repository's own project lists: the nested
/// `queue.contract.output` is judged under her audience, and the queue's member preset holds it (the lead's ruling
/// for merge-queue's next run; the stand-in holds it now). One row of the queue is read.
#[test]
fn a_member_at_the_repositorys_own_project_lists() {
    let reads = queue_reads::body(repository(), repository_project(), green(), vec![(green(), encode(&green_list()))]);
    let rows_read = std::sync::Arc::clone(&reads.rows_read);
    let mut vault = installed_with_reads(reads);
    let place = repository_project();
    let ned = vault.let_in("Ned", Some(place)).key;
    let listed: Listing = postcard::from_bytes(&done(vault.call(Some(ned), verbs::LIST, at(&list_args(), place), place), &verbs::LIST).0).expect("the listing's form");
    assert_eq!(listed.statements.iter().map(|s| s.statement.symbol.as_str()).collect::<Vec<_>>(), ["tests::merge_rows_commute"]);
    assert_eq!(rows_read.load(std::sync::atomic::Ordering::SeqCst), 1);
}

fn candidate() -> Id {
    Id::of(TEST, &[b"a candidate's tree"])
}

/// The filler's entry `verification.statement_list`, run through the base host with the queue's fixture as the
/// port's caller (merge-queue's forms of `queue.check`, // NAMES[merge-queue]): a candidate that removes green's
/// statement is held under `statement_removed`, one that only adds a statement holds nothing, the Setting
/// `verification.person_sees` is read (narrowed, the removal passes unheld), and a request whose frame does not
/// read is refused. What passes today is this half: the real queue, its Setting naming the filler and its
/// check's run, waits for `merge-queue`.
#[test]
fn the_fillers_entry_judges_through_the_port() {
    use pack_code_verification::forms::{CheckAnswer, CheckOutcome, CheckPhase, CheckRequest};
    const NETWORK: core_pack_api::base::register::Name = core_pack_api::base::register::Name::new("queue.network.none");
    use pack_code_verification::{keys, tokens};
    let added = format!("{}#[test]\nfn merge_is_total() {{\n    merge(0, 0);\n}}\n", "#[cfg(test)]\nmod tests {\n    #[test]\n    fn merge_rows_commute() {\n        assert_eq!(merge(1, 2), merge(2, 1));\n    }\n}\n");
    let more = adapters::list(&[("src/merge.rs".to_owned(), added)], &adapters::ToolPins::default());
    let removed = Id::of(TEST, &[b"a tree with nothing"]);
    let lists = vec![(green(), encode(&green_list())), (candidate(), encode(&more)), (removed, encode(&StatementList::default()))];
    let mut vault = installed_with_reads(queue_reads::body(repository(), repository_project(), green(), lists));
    let place = repository_project();
    let request = |tree: Id| CheckRequest { repository: repository(), tree, base: green(), green: Some(green()), inputs: green(), phase: CheckPhase::Slow, check: String::new(), fast: Vec::new(), slow: Vec::new(), network: NETWORK, critics: 0, votes: 0 };
    let judge = |vault: &mut Vault, tree: Id| -> CheckAnswer {
        let (output, _) = done(vault.owner_frame(queue_reads::CHECK_BY_HAND, at(&request(tree), place), place), &queue_reads::CHECK_BY_HAND);
        postcard::from_bytes(&output).expect("the answer's form")
    };
    let gone = judge(&mut vault, removed);
    assert_eq!((gone.outcome, gone.person_sees.clone()), (CheckOutcome::Pass, vec![tokens::STATEMENT_REMOVED.to_owned()]), "{}", String::from_utf8_lossy(&gone.log));
    let grown = judge(&mut vault, candidate());
    assert_eq!((grown.outcome, grown.person_sees.clone()), (CheckOutcome::Pass, Vec::<String>::new()), "an added statement holds nothing");
    let narrowed = core_pack_api::decls::setting::Value::List(vec![core_pack_api::decls::setting::Value::Text(tokens::RUNG_LOWERED.to_owned())]);
    done(vault.set_signed(None, keys::PERSON_SEES, narrowed), &core_pack_api::base::register::Name::new("setting.set"));
    assert_eq!(judge(&mut vault, removed).person_sees, Vec::<String>::new(), "the Setting is read: a removal it does not list passes unheld");
    let garbage = ActInput { place: Some(place), args: vec![0xff; 3], ..ActInput::default() };
    let refusal = refused(vault.owner_frame(queue_reads::CHECK_BY_HAND, garbage, place));
    assert_eq!(refusal.word, words::INPUT_UNREADABLE, "the request does not read: {refusal:?}");
}
