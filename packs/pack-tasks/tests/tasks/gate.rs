//! The sentences of the pack's gate, one test each, named as the sentence: a real, rooted vault on disk, through
//! the base host and the real Gate, by install, call and tick.

use super::harness::{HOUR_MS, Tasks, hex, yes_or_no};
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_tasks::forms::{AnswerArgs, Answered, AskArgs, Asked, AssignArgs, CreateArgs, DefaultBranch, FinishArgs, Outcome, Settled, TaskRef, TaskState};
use pack_tasks::{keys, verbs, words};

/// Sentence 1. The try of a person is the pack's own Accepted fact here: the core has no kind of work a person
/// does yet (need G4), so no try of Run's is claimed.
#[test]
fn create_assign_accept_by_a_person_and_finish_get_reads_done_the_result_names_its_try_and_the_try_is_closed_with_the_result() {
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(super::harness::project()));
    let task = tasks.create(None, &CreateArgs::line("order the seed potatoes"));
    assert_eq!(tasks.get(None, task).state, TaskState::Open);
    assert_eq!(tasks.moved(None, verbs::ASSIGN, &AssignArgs { task, to: bea.id }).state, TaskState::Assigned);
    let accepted = tasks.moved(Some(&bea), verbs::ACCEPT, &TaskRef { task });
    let attempt = accepted.attempt.expect("an accept answers its try");
    let taken = tasks.get(None, task);
    assert_eq!((taken.state, taken.holder, taken.attempt), (TaskState::Taken, Some(bea.id), Some(attempt)));
    let finished = tasks.moved(Some(&bea), verbs::FINISH, &FinishArgs { task, attempt: Some(attempt), result: "ordered: forty kilos, delivery in March".into(), behind: None, judged: None });
    assert_eq!(finished.state, TaskState::Done);
    let done = tasks.get(None, task);
    let result = done.result.clone().expect("a done task reads its result");
    assert_eq!((done.state, result.outcome, result.attempt, result.by), (TaskState::Done, Outcome::Done, Some(attempt), bea.id), "get reads done and the result names its try");
    assert_eq!((done.holder, done.attempt), (None, None), "the try is closed by the result: nobody holds the task");
    let again = tasks.refused(Some(&bea), verbs::FINISH, &FinishArgs { task, attempt: Some(attempt), result: "again".into(), behind: None, judged: None });
    assert_eq!(again.word, words::NOT_HOLDER, "the closed try finishes nothing more: {}", again.why);
}

/// Sentence 2.
#[test]
fn two_members_take_one_open_task_one_holds_it_and_the_other_is_refused_and_told_who_holds_it() {
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let task = tasks.create(None, &CreateArgs { open_to_take: Some(true), ..CreateArgs::line("water the seedlings") });
    assert_eq!(tasks.moved(Some(&bea), verbs::TAKE, &TaskRef { task }).state, TaskState::Taken);
    let second = tasks.refused(Some(&cal), verbs::TAKE, &TaskRef { task });
    assert_eq!(second.word, words::NOT_HOLDER);
    assert!(second.why.contains(&hex(bea.id)), "the refusal says who holds it: {}", second.why);
    assert_eq!(tasks.get(None, task).holder, Some(bea.id), "one holds it");
}

/// Sentence 3.
#[test]
fn an_ask_to_two_people_under_first_settles_once_at_the_first_answer_a_later_word_is_kept_and_changes_nothing_and_after_a_reopen_and_a_tick_past_until_there_is_still_one_settlement() {
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let ask = tasks.ask_first(None, "shall the beds be dug this week?", &[bea.id, cal.id]);
    let first: Answered = tasks.done(Some(&bea), verbs::ANSWER, &AnswerArgs { ask, option: "yes".into(), evidence: Vec::new() });
    assert_eq!((first.state, first.counted), (TaskState::Settled, true), "the first answer settles it");
    let later: Answered = tasks.done(Some(&cal), verbs::ANSWER, &AnswerArgs { ask, option: "no".into(), evidence: Vec::new() });
    assert_eq!((later.state, later.counted), (TaskState::Settled, false), "a later word is kept and not counted");
    let decided = Some(Settled::Decided { option: "yes".into() });
    let seen = tasks.get(None, ask).ask.expect("an ask reads its form and words");
    assert_eq!((seen.settlement.clone(), seen.words.len()), (decided.clone(), 2), "the later word is kept and changes nothing");
    assert_eq!(tasks.settlements(ask), 1);
    tasks.vault.close();
    tasks.vault.reopen();
    tasks.vault.tick_after(2 * HOUR_MS);
    tasks.vault.ticks(2);
    assert_eq!((tasks.settlements(ask), tasks.get(None, ask).ask.expect("the ask").settlement), (1, decided), "past until, after a reopen, still one settlement and the same");
}

/// Sentence 4.
#[test]
fn an_ask_nobody_answers_settles_once_by_the_askers_default_at_the_first_tick_past_until_also_when_the_vault_was_closed_at_that_moment_and_a_second_tick_writes_nothing() {
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(super::harness::project()));
    let ask = tasks.ask_first(None, "shall the beds be dug this week?", &[bea.id]);
    assert_eq!((tasks.get(None, ask).state, tasks.settlements(ask)), (TaskState::Asked, 0));
    // The vault is closed when "until" passes.
    tasks.vault.close();
    tasks.vault.reopen();
    tasks.vault.tick_after(2 * HOUR_MS);
    let by_default = Some(Settled::ByDefault { branch: DefaultBranch::Hold });
    let seen = tasks.get(None, ask);
    assert_eq!((seen.state, seen.ask.expect("the ask").settlement, tasks.settlements(ask)), (TaskState::Settled, by_default.clone(), 1), "the first tick past until settles it by the asker's default");
    let rows_before = tasks.pack_rows();
    tasks.vault.tick_after(HOUR_MS);
    let rows_after = tasks.pack_rows();
    assert_eq!((tasks.settlements(ask), rows_before), (1, rows_after), "a second tick writes nothing");
}

/// Sentence 5, for `tasks.list`, `tasks.tree` and `tasks.get`. The rows given to `board.section` are read by the
/// same walk (`tasks_here`) through the entry's own view; that entry is reached only through the board's port.
#[test]
fn a_reader_with_no_grant_at_the_project_sees_neither_the_task_nor_its_ask_in_list_or_tree() {
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(super::harness::project()));
    let dan = tasks.member("Dan", Some(super::harness::elsewhere()));
    let eve = tasks.member("Eve", None);
    let task = tasks.create(None, &CreateArgs::line("prune the old apple tree"));
    let ask = tasks.ask_first(None, "may the big branch come down?", &[bea.id]);
    let shown: Vec<_> = tasks.list(Some(&bea)).tasks.into_iter().map(|(_, seen)| seen.task).collect();
    assert!(shown.contains(&task) && shown.contains(&ask), "a member of the project is shown both: the check below can fail");
    // In the same place without the power: refused before the body runs.
    for reader in [&dan, &eve] {
        for verb in [verbs::LIST, verbs::TREE] {
            let refusal = proofs_host::refused(tasks.answer(Some(reader), verb.clone(), &pack_tasks::forms::ListArgs::default(), super::harness::project()));
            assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "{verb} at the project by one with no Grant there");
        }
    }
    // In another place with the power: nothing of the project is given.
    let there: pack_tasks::forms::TasksSeen = tasks.vault.done_by(Some(dan.key), verbs::LIST, &pack_tasks::forms::ListArgs::default(), super::harness::elsewhere());
    let tree: pack_tasks::forms::TasksSeen = tasks.vault.done_by(Some(dan.key), verbs::TREE, &pack_tasks::forms::TreeArgs::default(), super::harness::elsewhere());
    assert!(there.tasks.is_empty() && tree.tasks.is_empty(), "the list and the tree of another place hold no task of the project");
    for id in [task, ask] {
        let refusal = proofs_host::refused(tasks.answer(Some(&dan), verbs::GET, &TaskRef { task: id }, super::harness::elsewhere()));
        assert_eq!(refusal.word, words::NO_SUCH_TASK, "a task out of reach answers as one that is not there");
    }
}

/// Sentence 7, the half one machine can make: a second, different assignment is refused before it commits, and
/// the refusal names the task and both people. Two Assigned facts that meet from two machines are the fold's.
#[test]
fn a_second_assignment_to_a_different_person_is_refused_and_the_refusal_names_the_task_and_both_assignees() {
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let task = tasks.create(None, &CreateArgs::line("mend the gate"));
    tasks.moved(None, verbs::ASSIGN, &AssignArgs { task, to: bea.id });
    let refusal = tasks.refused(None, verbs::ASSIGN, &AssignArgs { task, to: cal.id });
    assert_eq!(refusal.word, words::ASSIGNMENT_FORK);
    for named in [task, bea.id, cal.id] {
        assert!(refusal.why.contains(&hex(named)), "the refusal names the task and both assignees: {}", refusal.why);
    }
    assert_eq!(tasks.get(None, task).assignee, Some(bea.id), "the first assignment stands");
}

/// Sentence 8.
#[test]
fn with_the_key_at_its_default_an_ask_whose_text_asks_for_a_password_is_refused_and_names_the_key_a_member_cannot_switch_the_key_and_the_owner_can() {
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(super::harness::project()));
    let spec = yes_or_no("what is the password of the seed shop's account?", &[bea.id], Some(Moment(tasks.vault.now() + HOUR_MS)));
    let args = AskArgs { task: None, spec };
    let refusal = tasks.refused(None, verbs::ASK, &args);
    assert_eq!(refusal.word, words::ASK_NAMES_A_SECRET);
    assert!(refusal.why.contains(keys::ASK_SECRET_LABEL_GUARD.as_str()), "the refusal names the key that would let it through: {}", refusal.why);
    // The member is given the power to set Settings at the vault, so that what stops her below is the key's risky
    // mark and nothing else: she changes a normal key of this pack, and not the risky one.
    tasks.vault.give(Holder::person(bea.id), None, &[Name::new("setting.set")], core_grant::Reach::Vault);
    let normal = tasks.vault.set(Some(bea.key), keys::OPEN_TO_TAKE, Value::Bool(true));
    assert!(matches!(normal, CallAnswer::Done { .. } | CallAnswer::Held { .. }), "a member with the power may change a normal key (it asks the Owner first): {normal:?}");
    let risky = tasks.vault.set(Some(bea.key), keys::ASK_SECRET_LABEL_GUARD, Value::Bool(false));
    let by_member = proofs_host::refused(risky);
    assert_eq!(by_member.word.as_str(), "setting.risky_needs_owner", "the refusal is the risky mark's, not a missing power: {}", by_member.why);
    assert!(by_member.why.contains(keys::ASK_SECRET_LABEL_GUARD.as_str()), "{}", by_member.why);
    assert_eq!(tasks.refused(None, verbs::ASK, &args).word, words::ASK_NAMES_A_SECRET, "the member's try changed nothing");
    let changes_before = tasks.changes_naming(keys::ASK_SECRET_LABEL_GUARD.as_str());
    match tasks.vault.set(None, keys::ASK_SECRET_LABEL_GUARD, Value::Bool(false)) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(tasks.vault.confirm_the_one_open_ask()),
        other => panic!("the Owner changes the risky Setting: {other:?}"),
    }
    let asked: Asked = tasks.done(None, verbs::ASK, &args);
    assert_eq!(asked.state, TaskState::Asked, "with the guard switched off by the Owner the ask goes through");
    assert_eq!(tasks.changes_naming(keys::ASK_SECRET_LABEL_GUARD.as_str()), changes_before + 1, "the Owner's switch leaves one row in the list of changes");
}

/// Sentence 6, the half the core carries today: Memory's delete of a task takes its facts, results and reports,
/// and of an ask its answers and its settlement. The caller's pick for the CHILDREN (cascade or promote) is not
/// in the core's delete: that half is not passed (need TASK-DEL).
#[test]
fn memorys_delete_of_a_task_removes_its_facts_results_and_reports_and_of_an_ask_its_answers_and_settlement() {
    use core_gate::core_body::part_a::memory as memory_verbs;
    use core_pack_api::ActInput;
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(super::harness::project()));
    let task = tasks.create(None, &CreateArgs { assignee: Some(bea.id), ..CreateArgs::line("lift the dahlias") });
    tasks.moved(Some(&bea), verbs::ACCEPT, &TaskRef { task });
    tasks.moved(Some(&bea), verbs::REPORT, &pack_tasks::forms::ReportArgs { task, text: "half are up".into(), blocked_on: Vec::new() });
    tasks.moved(Some(&bea), verbs::FINISH, &FinishArgs { task, attempt: None, result: "all in the shed".into(), behind: None, judged: None });
    let ask = tasks.ask_first(None, "store them dry?", &[bea.id]);
    let _: Answered = tasks.done(Some(&bea), verbs::ANSWER, &AnswerArgs { ask, option: "yes".into(), evidence: Vec::new() });
    let hanging = |tasks: &mut Tasks, on: pack_tasks::forms::TaskRef| -> Vec<String> {
        let mut tables: Vec<String> = tasks.stored().into_iter().filter(|(key, _)| key.table.as_str().starts_with("tasks.") && key.key.starts_with(&on.task.to_stored())).map(|(key, _)| key.table.to_string()).collect();
        tables.sort();
        tables.dedup();
        tables
    };
    assert_eq!(hanging(&mut tasks, TaskRef { task }), ["tasks.fact", "tasks.report", "tasks.result"], "the rows the delete must take are there");
    assert_eq!(hanging(&mut tasks, TaskRef { task: ask }), ["tasks.answer", "tasks.fact", "tasks.settlement"]);
    for row in [task, ask] {
        let key = super::harness::task_row(row);
        let frame = ActInput { place: Some(super::harness::project()), args: postcard::to_allocvec(&key).expect("plain data"), ..ActInput::default() };
        let answer = tasks.vault.owner_frame(memory_verbs::DELETE, frame, super::harness::project());
        tasks.vault.done_or_confirmed(answer, &memory_verbs::DELETE);
        tasks.vault.ticks(4);
        assert_eq!(hanging(&mut tasks, TaskRef { task: row }), Vec::<String>::new(), "nothing of the pack hangs on the deleted row");
        assert_eq!(tasks.refused(None, verbs::GET, &TaskRef { task: row }).word, words::NO_SUCH_TASK);
    }
}

/// Sentence 7, the half two machines make: the owner assigns one task to two different people on two machines
/// that have not met; when they meet, both Assigned facts stand, the task reads as closed with both named, and
/// the refusal of a move names the task and both.
#[test]
fn two_assigned_facts_that_name_different_people_close_the_task_and_the_refusal_names_the_task_and_both_assignees() {
    let mut tasks = Tasks::open();
    let here = super::harness::project;
    let (bea, cal, dan) = (tasks.member("Bea", Some(here())), tasks.member("Cal", Some(here())), tasks.member("Dan", Some(here())));
    // Bea makes the task, so she is its owner and may assign it on either machine with her own key.
    let task = tasks.create(Some(&bea), &CreateArgs::line("paint the hives"));
    let mut second = tasks.vault.pair_a_second_machine();
    tasks.vault.give_a_full_copy(&mut second);
    second.reopen();
    let _: pack_tasks::forms::Moved = tasks.done(Some(&bea), verbs::ASSIGN, &AssignArgs { task, to: cal.id });
    let _: pack_tasks::forms::Moved = second.done_by(Some(bea.key), verbs::ASSIGN, &AssignArgs { task, to: dan.id }, here());
    tasks.vault.exchange_with(&mut second);
    let seen = tasks.get(Some(&bea), task);
    let fork = seen.fork.expect("two Assigned facts that name different people");
    assert_eq!((seen.state, seen.assignee, std::collections::BTreeSet::from([fork.0, fork.1])), (TaskState::Forked, None, std::collections::BTreeSet::from([cal.id, dan.id])), "the task is closed and nobody is picked");
    for (who, verb) in [(&cal, verbs::ACCEPT), (&dan, verbs::ACCEPT)] {
        let refusal = tasks.refused(Some(who), verb, &TaskRef { task });
        assert_eq!(refusal.word, words::ASSIGNMENT_FORK);
        for named in [task, cal.id, dan.id] {
            assert!(refusal.why.contains(&hex(named)), "the refusal names the task and both assignees: {}", refusal.why);
        }
    }
}

/// Sentence 5, for the rows given to `board.section`: the entry is reached through the port, filled by this pack,
/// at the reader's place and for the reader. The caller of the port is a fixture of the tests (`board_caller`).
#[test]
fn a_reader_with_no_grant_at_the_project_is_given_no_row_of_the_task_or_its_ask_by_the_boards_section() {
    use super::board_caller::PEEK;
    use pack_tasks::board_forms::{CellValue, Part, SectionAnswer, SectionLayoutState, SectionRequest};
    let (here, there) = (super::harness::project, super::harness::elsewhere);
    let mut tasks = Tasks::open_with_the_board();
    let bea = tasks.member("Bea", Some(here()));
    let dan = tasks.member("Dan", Some(there()));
    let task = tasks.create(None, &CreateArgs { assignee: Some(bea.id), ..CreateArgs::line("prune the old apple tree") });
    let ask = tasks.ask_first(None, "may the big branch come down?", &[bea.id]);
    let request = SectionRequest { part: Part::State, message: None, budget_tokens: 400, rows_max: 50, after: None, layout: SectionLayoutState { folded: false, keep: Vec::new(), who: None, status: Vec::new() } };
    // The member of the project is given both rows, typed: the check below can fail.
    let section: SectionAnswer = tasks.vault.done_by(Some(bea.key), PEEK, &request, here());
    let keys: Vec<_> = section.rows.iter().map(|row| row.key.clone()).collect();
    assert_eq!((section.total, keys.contains(&super::harness::task_row(task)), keys.contains(&super::harness::task_row(ask))), (2, true, true), "her task and the ask that names her: {section:?}");
    let row = section.rows.iter().find(|row| row.key == super::harness::task_row(task)).expect("the task's row");
    assert!(row.cells.iter().any(|cell| cell.label == "state" && cell.value == CellValue::Text("assigned".into())) && row.verbs.contains(&verbs::ACCEPT), "a typed row with its state and the verbs she may call: {row:?}");
    assert!(row.verbs.iter().all(|verb| verb.is_under(&pack_tasks::PACK)) && row.cells.len() <= 16 && row.verbs.len() <= 8, "inside the board's check of an answer");
    // In the same place without the power he is refused; in another place with it he is given nothing.
    assert_eq!(proofs_host::refused(tasks.vault.call_as(&dan.key, PEEK, &request, here())).word, core_grant::words::MISSING_POWER);
    let elsewhere: SectionAnswer = tasks.vault.done_by(Some(dan.key), PEEK, &request, there());
    assert_eq!((elsewhere.rows.len(), elsewhere.total, elsewhere.counts.len()), (0, 0, 0), "no row, no count of the project's task or ask: {elsewhere:?}");
    // The other part of the frame holds no task.
    let query: SectionAnswer = tasks.vault.done_by(Some(bea.key), PEEK, &SectionRequest { part: Part::Query, message: Some("apple".into()), ..request }, here());
    assert_eq!((query.rows.len(), query.total), (0, 0));
}
