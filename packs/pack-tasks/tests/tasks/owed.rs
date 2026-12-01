//! What every pack owes, beside the sentences of its gate: the same result once after a close and a reopen, and an
//! erase that reaches everything with the body switched off.

use super::harness::{Tasks, project, task_row};
use pack_tasks::forms::{CreateArgs, FinishArgs, ReportArgs, TaskRef, TaskState};
use pack_tasks::{PACK, verbs};
use proofs_host::done;

#[test]
fn after_a_close_a_reopen_and_a_tick_a_task_reads_the_same_state_and_holds_the_same_rows() {
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(project()));
    let task = tasks.create(None, &CreateArgs { assignee: Some(bea.id), ..CreateArgs::line("stake the beans") });
    tasks.moved(Some(&bea), verbs::ACCEPT, &TaskRef { task });
    let before = tasks.get(None, task);
    let rows_before = tasks.vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("tasks.")).count();
    tasks.vault.close();
    tasks.vault.reopen();
    tasks.vault.ticks(2);
    let rows_after = tasks.vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("tasks.")).count();
    assert_eq!((tasks.get(None, task), rows_after), (before.clone(), rows_before));
    assert_eq!(before.state, TaskState::Taken);
}

#[test]
fn the_owners_erase_of_a_task_leaves_no_word_of_it_in_any_stored_row_with_the_packs_body_switched_off() {
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(project()));
    let mut create = CreateArgs { assignee: Some(bea.id), ..CreateArgs::line("count the kingfishers") };
    create.brief.objective = "a tally of every halcyon on the reach".into();
    let task = tasks.create(None, &create);
    tasks.moved(Some(&bea), verbs::ACCEPT, &TaskRef { task });
    tasks.moved(Some(&bea), verbs::REPORT, &ReportArgs { task, text: "seen two by the osiers".into(), blocked_on: Vec::new() });
    tasks.moved(Some(&bea), verbs::FINISH, &FinishArgs { task, attempt: None, result: "eleven birds on the upper weir".into(), behind: None, judged: None });
    // Where the words sit before the erase: the check below can see them.
    assert_eq!(tasks.vault.tables_holding(b"kingfishers"), ["memory.entity (tasks.task)"]);
    assert_eq!(tasks.vault.tables_holding(b"halcyon"), ["memory.entity (tasks.task)"]);
    assert_eq!(tasks.vault.tables_holding(b"osiers"), ["tasks.report (tasks.report)"]);
    assert_eq!(tasks.vault.tables_holding(b"upper weir"), ["tasks.result (tasks.result)"]);
    done(tasks.vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    tasks.vault.erase(&task_row(task), project());
    for words in [&b"kingfishers"[..], b"halcyon", b"osiers", b"upper weir"] {
        let holding = tasks.vault.tables_holding(words);
        assert!(holding.is_empty(), "rows that still hold the erased task's words: {holding:?}");
    }
    let left: Vec<String> = tasks.vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str().starts_with("tasks.") && key.key.starts_with(&task.to_stored())).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    assert!(left.is_empty(), "rows of the pack left of the erased task: {left:?}");
}
