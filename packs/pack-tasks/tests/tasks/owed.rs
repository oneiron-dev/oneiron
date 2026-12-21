//! What every pack owes, beside the sentences of its gate: the same result once after a close and a reopen, and an
//! erase that reaches everything with the body switched off.

use super::harness::{Tasks, project, task_row};
use core_pack_api::base::fingerprint::Id;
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
    let rows_before = tasks.pack_rows();
    tasks.vault.close();
    tasks.vault.reopen();
    tasks.vault.ticks(2);
    let rows_after = tasks.pack_rows();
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
    assert_eq!(tasks.holding(b"kingfishers"), ["memory.entity (tasks.task)"]);
    assert_eq!(tasks.holding(b"halcyon"), ["memory.document (memory.document_edit)"], "the brief's words sit in the entity's document and nowhere else");
    assert_eq!(tasks.holding(b"osiers"), ["tasks.report (tasks.report)"]);
    assert_eq!(tasks.holding(b"upper weir"), ["tasks.result (tasks.result)"]);
    done(tasks.vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    tasks.vault.erase(&task_row(task), project());
    for words in [&b"kingfishers"[..], b"halcyon", b"osiers", b"upper weir"] {
        let holding = tasks.holding(words);
        assert!(holding.is_empty(), "rows that still hold the erased task's words: {holding:?}");
    }
    let left: Vec<String> = tasks.stored().into_iter().filter(|(key, _)| key.table.as_str().starts_with("tasks.") && key.key.starts_with(&task.to_stored())).map(|(key, row)| format!("{} ({})", key.table, row.kind)).collect();
    assert!(left.is_empty(), "rows of the pack left of the erased task: {left:?}");
}

/// The rest of the table of moves, through the Gate: each move writes its row and the task reads the state the
/// table says; a move the state does not allow, or by the wrong person, is refused in the pack's own word.
#[test]
fn the_moves_of_a_task_read_the_states_of_the_table_and_a_move_out_of_turn_is_refused() {
    use pack_tasks::forms::{AssignArgs, CheckedIn, CheckinArgs, ListArgs, Moved, NoteArgs, Role, Streak, TasksSeen, WaitArgs};
    use pack_tasks::words;
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(project())), tasks.member("Cal", Some(project())));
    let note = |task, text: &str| NoteArgs { task, text: text.into(), attempt: None };
    // The role tree: a milestone under a goal, a task under a milestone; a task under a task is refused.
    let goal = tasks.create(None, &CreateArgs { role: Role::Goal, ..CreateArgs::line("a kitchen garden") });
    let milestone = tasks.create(None, &CreateArgs { role: Role::Milestone, parent: Some(goal), ..CreateArgs::line("beds ready by April") });
    let task = tasks.create(None, &CreateArgs { parent: Some(milestone), assignee: Some(bea.id), ..CreateArgs::line("dig the first bed") });
    assert_eq!(tasks.refused(None, verbs::CREATE, &CreateArgs { parent: Some(task), ..CreateArgs::line("a task under a task") }).word, words::ROLE_NOT_A_CHILD);
    // A task has a line, and a due time that has not passed; a give-back names its reason and a failure its cause.
    let past = core_pack_api::rows::scope::Moment(tasks.vault.now().saturating_sub(1));
    assert_eq!(tasks.refused(None, verbs::CREATE, &CreateArgs::line("  ")).word, words::INPUT_UNREADABLE);
    assert_eq!(tasks.refused(None, verbs::CREATE, &CreateArgs { due: Some(past), ..CreateArgs::line("due yesterday") }).word, words::INPUT_UNREADABLE);
    let asked_too_late = pack_tasks::forms::AskArgs { task: None, spec: super::harness::yes_or_no("was it yesterday?", &[bea.id], Some(past)) };
    assert_eq!(tasks.refused(None, verbs::ASK, &asked_too_late).word, words::ASK_MALFORMED, "an until that has passed would settle the ask before anyone read it");
    // Decline: a report, no fact; the task stays assigned. Only the assignee accepts.
    assert_eq!(tasks.moved(Some(&bea), verbs::DECLINE, &note(task, "not this week")).state, TaskState::Assigned);
    assert_eq!(tasks.refused(Some(&cal), verbs::ACCEPT, &TaskRef { task }).word, words::NOT_ASSIGNEE);
    let first = tasks.moved(Some(&bea), verbs::ACCEPT, &TaskRef { task }).attempt;
    // A block, then progress, then a give-back: the promise stands and the next try follows the first.
    assert_eq!(tasks.moved(Some(&bea), verbs::WAIT, &WaitArgs { task, on: vec![goal] }).state, TaskState::Blocked);
    assert_eq!((tasks.get(None, task).state, tasks.get(None, task).blocked_on), (TaskState::Blocked, vec![goal]));
    assert_eq!(tasks.moved(Some(&bea), verbs::REPORT, &ReportArgs { task, text: "the frost is out".into(), blocked_on: Vec::new() }).state, TaskState::Taken);
    assert_eq!(tasks.refused(Some(&cal), verbs::GIVE_BACK, &note(task, "not mine")).word, words::NOT_HOLDER);
    assert_eq!(tasks.refused(Some(&bea), verbs::GIVE_BACK, &note(task, " ")).word, words::INPUT_UNREADABLE, "a give-back names its reason");
    assert_eq!(tasks.moved(Some(&bea), verbs::GIVE_BACK, &note(task, "my back")).state, TaskState::Assigned);
    assert_eq!((tasks.get(None, task).state, tasks.get(None, task).holder), (TaskState::Assigned, None), "a try given back leaves the promise standing");
    // The owner gives it to someone else; the one replaced no longer accepts.
    assert_eq!(tasks.refused(Some(&bea), verbs::REASSIGN, &AssignArgs { task, to: cal.id }).word, words::NOT_OWNER);
    // The same assignment said again is the same fact: one row, and no refusal.
    assert_eq!(tasks.moved(None, verbs::ASSIGN, &AssignArgs { task, to: bea.id }).state, TaskState::Assigned);
    tasks.moved(None, verbs::REASSIGN, &AssignArgs { task, to: cal.id });
    assert_eq!(tasks.refused(Some(&bea), verbs::ACCEPT, &TaskRef { task }).word, words::NOT_ASSIGNEE);
    let second = tasks.moved(Some(&cal), verbs::ACCEPT, &TaskRef { task }).attempt;
    assert!(second.is_some() && second != first, "the next try is a try of its own");
    tasks.moved(Some(&cal), verbs::FINISH, &FinishArgs { task, attempt: second, result: "dug".into(), behind: None, judged: None });
    // Redo: the result is set aside and stays a row; the task is assigned again and finishes again.
    assert_eq!(tasks.moved(None, verbs::REDO, &note(task, "deeper")).state, TaskState::Assigned);
    assert_eq!((tasks.get(None, task).state, tasks.get(None, task).result), (TaskState::Assigned, None));
    let third = tasks.moved(Some(&cal), verbs::ACCEPT, &TaskRef { task }).attempt;
    tasks.moved(Some(&cal), verbs::FINISH, &FinishArgs { task, attempt: third, result: "dug two spits deep".into(), behind: None, judged: None });
    let done = tasks.get(None, task);
    assert_eq!((done.state, done.result.map(|result| (result.text, result.attempt))), (TaskState::Done, Some(("dug two spits deep".to_string(), third))));
    // Fail and cancel are the owner's; an ended task takes no further move.
    let failing = tasks.create(None, &CreateArgs { assignee: Some(bea.id), ..CreateArgs::line("order the netting") });
    assert_eq!(tasks.refused(Some(&bea), verbs::FAIL, &note(failing, "no stock")).word, words::NOT_OWNER);
    assert_eq!(tasks.refused(None, verbs::FAIL, &note(failing, "")).word, words::INPUT_UNREADABLE, "a failure names its cause");
    assert_eq!(tasks.moved(None, verbs::FAIL, &note(failing, "no stock anywhere")).state, TaskState::Failed);
    assert_eq!((tasks.get(None, failing).state, tasks.refused(Some(&bea), verbs::ACCEPT, &TaskRef { task: failing }).word), (TaskState::Failed, words::NOT_IN_THAT_STATE));
    let cancelled = tasks.create(None, &CreateArgs { assignee: Some(bea.id), ..CreateArgs::line("hire a rotavator") });
    tasks.moved(Some(&bea), verbs::ACCEPT, &TaskRef { task: cancelled });
    assert_eq!(tasks.moved(None, verbs::CANCEL, &note(cancelled, "")).state, TaskState::Cancelled);
    assert_eq!(tasks.get(None, cancelled).state, TaskState::Cancelled, "a cancel wins over the accept");
    // An ask withdrawn by its asker settles nothing after, and takes no answer.
    let ask = tasks.ask_first(None, "peat-free compost?", &[bea.id]);
    assert_eq!(tasks.refused(Some(&bea), verbs::ASK_WITHDRAW, &TaskRef { task: ask }).word, words::NOT_OWNER);
    assert_eq!(tasks.moved(None, verbs::ASK_WITHDRAW, &TaskRef { task: ask }).state, TaskState::Withdrawn);
    assert_eq!(tasks.refused(Some(&bea), verbs::ANSWER, &pack_tasks::forms::AnswerArgs { ask, option: "yes".into(), evidence: Vec::new(), text: None }).word, words::NOT_IN_THAT_STATE);
    tasks.vault.tick_after(2 * super::harness::HOUR_MS);
    assert_eq!((tasks.get(None, ask).state, tasks.settlements(ask)), (TaskState::Withdrawn, 0), "the cutoff of a withdrawn ask writes nothing");
    // A habit's check-in is a child done at once; the streak is made from the children's days.
    let habit = tasks.create(None, &CreateArgs { role: Role::Habit, ..CreateArgs::line("water the seedlings") });
    let one: CheckedIn = tasks.done(None, verbs::CHECKIN, &CheckinArgs { habit, note: String::new() });
    tasks.vault.tick_after(24 * super::harness::HOUR_MS);
    let two: CheckedIn = tasks.done(None, verbs::CHECKIN, &CheckinArgs { habit, note: "and the cuttings".into() });
    assert_eq!((one.streak, two.streak, tasks.get(None, two.checkin).state), (Streak { current: 1, longest: 1 }, Streak { current: 2, longest: 2 }, TaskState::Done));
    // Each check-in is a fact of the HABIT, read by the prefix of the habit's own key; the streak was made from all.
    let checked: Vec<Id> = super::harness::hanging::<pack_tasks::forms::FactRow>(&tasks.stored(), &pack_tasks::kinds::FACT, habit).into_iter().filter_map(|row| if let pack_tasks::forms::Fact::CheckedIn { checkin, .. } = row.fact { Some(checkin) } else { None }).collect();
    assert_eq!((std::collections::BTreeSet::from_iter(checked), one.partial, two.partial), (std::collections::BTreeSet::from([one.checkin, two.checkin]), false, false));
    // A watcher is a task with a due time: at that time the job writes its result, once, and what waits on it is ready.
    let due = core_pack_api::rows::scope::Moment(tasks.vault.now() + super::harness::HOUR_MS);
    // One with no due time would never fire, and one assigned to someone would start work nobody does: both refused.
    assert_eq!(tasks.refused(None, verbs::CREATE, &CreateArgs { watch: true, ..CreateArgs::line("a watcher with no due time") }).word, words::INPUT_UNREADABLE);
    assert_eq!(tasks.refused(None, verbs::CREATE, &CreateArgs { watch: true, due: Some(due), assignee: Some(bea.id), ..CreateArgs::line("a watcher for Bea") }).word, words::INPUT_UNREADABLE);
    let watcher = tasks.create(None, &CreateArgs { watch: true, due: Some(due), ..CreateArgs::line("the frost date has passed") });
    let waiting = tasks.create(None, &CreateArgs { waits_on: vec![watcher], ..CreateArgs::line("plant out the beans") });
    assert_eq!((tasks.get(None, watcher).state, tasks.get(None, waiting).ready), (TaskState::Open, false));
    assert_eq!(tasks.refused(None, verbs::ASSIGN, &AssignArgs { task: watcher, to: bea.id }).word, words::NOT_IN_THAT_STATE, "a watcher is assigned to no one");
    tasks.vault.tick_after(2 * super::harness::HOUR_MS);
    tasks.vault.tick_after(super::harness::HOUR_MS);
    assert_eq!((tasks.get(None, watcher).state, tasks.get(None, waiting).ready), (TaskState::Done, true));
    // The tree: each task after its parent, with its depth; the list's filters.
    // Asked in the FIRST published form of the arguments (it ends before `after`): a caller built against it still reads.
    let tree: TasksSeen = tasks.done(None, verbs::TREE, &pack_tasks::forms::TreeArgsFirst { root: Some(goal), depth: 0 });
    assert_eq!(tree.tasks.iter().map(|(depth, seen)| (*depth, seen.task)).collect::<Vec<_>>(), [(0, goal), (1, milestone), (2, task)]);
    let live: TasksSeen = tasks.done(None, verbs::LIST, &ListArgs { live_only: true, ..ListArgs::default() });
    assert!(live.tasks.iter().all(|(_, seen)| !matches!(seen.state, TaskState::Done | TaskState::Failed | TaskState::Cancelled | TaskState::Withdrawn)) && live.tasks.iter().any(|(_, seen)| seen.task == waiting));
    let open_ask = tasks.ask_first(None, "which bed first?", &[bea.id]);
    let open_task = tasks.create(None, &CreateArgs { assignee: Some(bea.id), ..CreateArgs::line("turn the compost") });
    let asked: TasksSeen = tasks.done(Some(&bea), verbs::LIST, &ListArgs { asked: Some(bea.id), ..ListArgs::default() });
    let mut open_with_bea: Vec<Id> = asked.tasks.iter().map(|(_, seen)| seen.task).collect();
    open_with_bea.sort();
    let mut expected = vec![open_ask, open_task];
    expected.sort();
    assert_eq!((open_with_bea, asked.unreadable), (expected, 0), "what is open with a person is read from the tasks: her open ask and the open task assigned to her, and no ended one");
    let _: Moved = tasks.moved(None, verbs::ASK_WITHDRAW, &TaskRef { task: open_ask });
}

/// The port `tasks.tracker`: while the Owner's risky key names no filler nobody is told; once it names one, that
/// pack is handed each changed task with what its facts say, and after an erase "gone", with no word of it.
#[test]
fn a_changed_task_is_told_to_the_one_pack_the_owners_risky_key_names_and_to_nobody_while_it_names_none() {
    use core_gate::types::CallAnswer;
    use core_pack_api::decls::setting::Value;
    use super::tracker_filler::{PACK as TRACKER, Told};
    let mut tasks = Tasks::open_with_a_tracker();
    let bea = tasks.member("Bea", Some(project()));
    let before = tasks.create(None, &CreateArgs::line("sow the early peas"));
    tasks.vault.ticks(4);
    assert_eq!(tasks.told(before), None, "no filler is named: tasks live in the vault only");
    match tasks.vault.set(None, pack_tasks::keys::TRACKER_FILLER, Value::Text(TRACKER.as_str().into())) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(tasks.vault.confirm_the_one_open_ask()),
        other => panic!("the Owner names the tracker's filler: {other:?}"),
    }
    let task = tasks.create(None, &CreateArgs { assignee: Some(bea.id), ..CreateArgs::line("net the brassicas") });
    tasks.vault.ticks(4);
    let first = tasks.told(task).expect("the filler was told of the new task");
    assert_eq!(first, Told { times: first.times, gone: false, state: Some(TaskState::Assigned), assignee: Some(bea.id), with_the_brief: true, place: Some(project()), edits: 0 }, "the changed task with what its facts say, and the place it sits at");
    tasks.moved(Some(&bea), verbs::ACCEPT, &TaskRef { task });
    tasks.moved(Some(&bea), verbs::FINISH, &FinishArgs { task, attempt: None, result: "netted".into(), behind: None, judged: None });
    tasks.vault.ticks(4);
    let done = tasks.told(task).expect("told again");
    assert!(done.state == Some(TaskState::Done) && done.times > first.times, "a fact and a result of the task tell its filler again: {done:?}");
    assert_eq!(tasks.holding(b"brassicas"), ["memory.entity (tasks.task)"], "the filler's row and the Gate's kept answers hold no word of the task");
    tasks.vault.erase(&task_row(task), project());
    tasks.vault.ticks(4);
    assert_eq!(tasks.told(task), None, "the filler was told the task is gone and dropped its row about it");
    assert!(tasks.holding(b"brassicas").is_empty(), "no row holds a word of the erased task");
    let of_the_filler: Vec<String> = tasks.holding(&task.to_stored()).into_iter().filter(|table| table.starts_with("tracker.")).collect();
    assert!(of_the_filler.is_empty(), "no row of the filler names the erased task: {of_the_filler:?}");
}

/// TASKS-FILL-AT: the filler is called AT THE TASK'S PLACE, not at the vault's level where the hearing job runs: its
/// entry writes its row about the task at the project, and at the next telling it reads that row of its own there.
#[test]
fn the_filler_is_called_at_the_tasks_place_and_reads_its_own_row_there() {
    use core_gate::types::CallAnswer;
    use core_pack_api::decls::setting::Value;
    use super::tracker_filler::{PACK as TRACKER, told_key};
    let mut tasks = Tasks::open_with_a_tracker();
    let bea = tasks.member("Bea", Some(project()));
    match tasks.vault.set(None, pack_tasks::keys::TRACKER_FILLER, Value::Text(TRACKER.as_str().into())) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(tasks.vault.confirm_the_one_open_ask()),
        other => panic!("the Owner names the tracker's filler: {other:?}"),
    }
    let task = tasks.create(None, &CreateArgs { assignee: Some(bea.id), ..CreateArgs::line("stake the beans") });
    tasks.vault.ticks(4);
    let at = |tasks: &mut Tasks| tasks.stored().into_iter().find(|(key, _)| key == &told_key(task)).map(|(_, row)| row.place);
    assert_eq!(at(&mut tasks), Some(project()), "the filler's entry ran at the task's place and wrote its row there");
    let first = tasks.told(task).expect("told of the new task").times;
    tasks.moved(Some(&bea), verbs::ACCEPT, &TaskRef { task });
    tasks.vault.ticks(4);
    let again = tasks.told(task).expect("told again");
    assert!(again.times > first && again.state == Some(TaskState::Taken), "at the task's place the entry read its own row and counted on: {again:?}");
    assert_eq!(at(&mut tasks), Some(project()), "the row stays at the task's place");
}

/// `tasks.refuse`, by the dial: with no level set it reads as voice (the kind of the vault is no value a body can
/// read yet, so the default is a work vault's): ONE objection is recorded and the task goes on; at veto the task is
/// given back; at none the move is refused and the refusal names the key.
#[test]
fn the_holders_refusal_records_one_objection_at_voice_gives_the_task_back_at_veto_and_is_refused_at_none() {
    use core_gate::types::CallAnswer;
    use core_pack_api::decls::setting::Value;
    use pack_tasks::forms::NoteArgs;
    use pack_tasks::{keys, kinds, receipts, words};
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(project()));
    let dial = |tasks: &mut Tasks, word: &str| match tasks.vault.set(None, keys::REFUSAL, Value::Text(word.into())) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(tasks.vault.confirm_the_one_open_ask()),
        other => panic!("the Owner sets the dial: {other:?}"),
    };
    let robo = tasks.agent("Robo", project());
    let held_by = |tasks: &mut Tasks, who: &super::harness::Member, line: &str| {
        let task = tasks.create(None, &CreateArgs { assignee: Some(who.id), ..CreateArgs::line(line) });
        assert_eq!(agent_act(tasks, who, verbs::ACCEPT, &TaskRef { task }), Some(receipts::ACCEPTED));
        task
    };
    let reports = |tasks: &mut Tasks, task| tasks.stored().into_iter().filter(|(key, _)| key.table == kinds::REPORT && key.key.starts_with(&pack_tasks::forms::TaskRef { task }.task.to_stored())).count();
    let refuse = |task| NoteArgs { task, text: "this is the wrong bed".into(), attempt: None };
    // The default: no level set reads as voice.
    // Only the AGENT that runs a task refuses it through the dial; a person who holds one gives it back or declines.
    let by_a_person = held_by(&mut tasks, &bea, "weed the path");
    assert_eq!(tasks.refused(Some(&bea), verbs::REFUSE, &NoteArgs { task: by_a_person, text: "  ".into(), attempt: None }).word, words::INPUT_UNREADABLE, "a refusal names its reason: a blank one is refused");
    let not_an_agent = tasks.refused(Some(&bea), verbs::REFUSE, &refuse(by_a_person));
    assert!(not_an_agent.word == words::REFUSAL_NOT_ALLOWED && not_an_agent.why.contains("agent"), "a person's no is no self-refusal: {}", not_an_agent.why);
    assert_eq!(reports(&mut tasks, by_a_person), 0, "and nothing is recorded for it");
    // The default: no level set reads as voice.
    let task = held_by(&mut tasks, &robo, "dig up the asparagus");
    assert_eq!(agent_act(&mut tasks, &robo, verbs::REFUSE, &refuse(task)), Some(receipts::OBJECTED), "at voice the objection is recorded");
    agent_act(&mut tasks, &robo, verbs::REFUSE, &refuse(task));
    let seen = tasks.get(None, task);
    assert_eq!((reports(&mut tasks, task), seen.state, seen.holder), (1, TaskState::Taken, Some(robo.id)), "ONE objection is recorded, the task goes on, and the agent still holds it");
    // A try carries one refusal: the dial turned up later does not give this try back.
    dial(&mut tasks, "veto");
    agent_act(&mut tasks, &robo, verbs::REFUSE, &refuse(task));
    assert_eq!(tasks.get(None, task).state, TaskState::Taken);
    // At veto a fresh try is given back: the try is closed, the promise stands.
    let vetoed = held_by(&mut tasks, &robo, "burn the prunings");
    assert_eq!(agent_act(&mut tasks, &robo, verbs::REFUSE, &refuse(vetoed)), Some(receipts::REFUSED));
    assert_eq!((tasks.get(None, vetoed).state, tasks.get(None, vetoed).holder), (TaskState::Assigned, None));
    // At none the holder may not refuse, and the refusal names the key that would let it.
    dial(&mut tasks, "none");
    let silent = held_by(&mut tasks, &robo, "spray the roses");
    assert_eq!(agent_act(&mut tasks, &robo, verbs::REFUSE, &refuse(silent)), Some(words::REFUSAL_NOT_ALLOWED), "at none the move is refused");
    assert_eq!((reports(&mut tasks, silent), tasks.get(None, silent).holder), (0, Some(robo.id)), "nothing is recorded and the agent still holds it");
    // Only the holder refuses.
    assert_eq!(tasks.refused(None, verbs::REFUSE, &refuse(silent)).word, words::NOT_HOLDER);
}

/// One act of a member or of an AGENT. An agent's write through a pack's verb may be held for a person's yes: the
/// ask climbs its rungs until it reaches the Owner, who says yes, and the word is the one the act's receipt ends in
/// once it is applied, or the word of its refusal.
fn agent_act<T: serde::Serialize>(tasks: &mut Tasks, agent: &super::harness::Member, verb: core_pack_api::base::register::Name, args: &T) -> Option<core_pack_api::base::register::Name> {
    use core_gate::types::CallAnswer;
    match tasks.answer(Some(agent), verb.clone(), args, project()) {
        CallAnswer::Done { receipt, .. } => receipt.word,
        CallAnswer::Refused { refusal, .. } => Some(refusal.word),
        CallAnswer::Held { held, receipt } => {
            // The ask of an agent's held move reaches the Owner a day after it was opened (measured: 24 steps of an
            // hour); the clock moves on by days until he sees it.
            for _ in 0..4 {
                if !tasks.vault.open_asks().is_empty() {
                    break;
                }
                tasks.vault.tick_after(24 * super::harness::HOUR_MS);
            }
            tasks.vault.answer_the_ask_of(held);
            let (ends, refused) = tasks.vault.confirm_every_open_ask();
            refused.last().map(|refusal| refusal.word.clone()).or_else(|| ends.into_iter().filter(|end| end.call == receipt.call).next_back().and_then(|end| end.word))
        }
    }
}

/// `tasks.consult`: an ask between agents. The one asked answers with evidence, or "I cannot tell"; an answer with
/// no evidence is refused; at the asker's "until" the cutoff writes "no answer came".
#[test]
fn a_consult_is_answered_with_evidence_or_i_cannot_tell_and_at_until_the_cutoff_writes_no_answer_came() {
    use pack_tasks::forms::{AnswerArgs, Answered, Asked, ConsultArgs, Settled};
    use pack_tasks::words;
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(project())), tasks.member("Cal", Some(project())));
    let evidence = tasks.create(None, &CreateArgs::line("the soil test of March"));
    let until = |tasks: &Tasks| Some(core_pack_api::rows::scope::Moment(tasks.vault.now() + super::harness::HOUR_MS));
    let consult = |tasks: &mut Tasks, what: &str| -> Id {
        let args = ConsultArgs { task: None, what: what.into(), context: vec![evidence], who: bea.id, until: until(tasks) };
        tasks.done::<_, Asked>(None, verbs::CONSULT, &args).ask
    };
    let answer = |ask, option: &str, evidence: Vec<Id>| AnswerArgs { ask, option: option.into(), evidence, text: None };
    // The old payload's rule: a reference named twice in a consult's context is refused, never dropped in silence.
    let twice = ConsultArgs { task: None, what: "is the plot too acid for brassicas?".into(), context: vec![evidence, evidence], who: bea.id, until: until(&tasks) };
    assert_eq!(tasks.refused(None, verbs::CONSULT, &twice).word, words::ASK_MALFORMED, "a repeated reference in the context");
    let first = consult(&mut tasks, "is the plot too acid for brassicas?");
    assert_eq!(tasks.refused(Some(&cal), verbs::ANSWER, &answer(first, "answer", vec![evidence])).word, words::NOT_ASKED, "only the one asked answers");
    assert_eq!(tasks.refused(Some(&bea), verbs::ANSWER, &answer(first, "answer", Vec::new())).word, words::ASK_MALFORMED, "an answer without evidence is no answer");
    let answered: Answered = tasks.done(Some(&bea), verbs::ANSWER, &answer(first, "answer", vec![evidence]));
    assert_eq!((answered.state, answered.counted), (TaskState::Settled, true));
    let seen = tasks.get(None, first).ask.expect("the consult");
    assert_eq!((seen.settlement, seen.words[0].evidence.clone(), seen.spec.consult), (Some(Settled::Decided { option: "answer".into() }), vec![evidence], true), "the answer is evidence: references, no body");
    let second = consult(&mut tasks, "will the frost come back?");
    let _: Answered = tasks.done(Some(&bea), verbs::ANSWER, &answer(second, "cannot_tell", Vec::new()));
    assert_eq!(tasks.get(None, second).ask.expect("the consult").settlement, Some(Settled::Decided { option: "cannot_tell".into() }));
    let third = consult(&mut tasks, "which variety keeps best?");
    tasks.vault.tick_after(2 * super::harness::HOUR_MS);
    assert_eq!((tasks.get(None, third).state, tasks.get(None, third).ask.expect("the consult").settlement, tasks.settlements(third)), (TaskState::Settled, Some(Settled::NoAnswer), 1), "no answer came");
}

/// `tasks.revise`, and rule 1 of the shared page for it: after two revisions of the brief and a changed line, the
/// earlier briefs read back by their number, a member who does not own the task revises nothing, and the Owner's
/// erase of the task leaves no word of ANY revision, nor of either line, in any stored row.
#[test]
fn a_revised_brief_keeps_its_earlier_revisions_by_number_and_an_erase_of_the_task_leaves_no_word_of_any_revision() {
    use pack_tasks::forms::{BriefRef, BriefSeen, ReviseArgs, Revised};
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(project()));
    let mut create = CreateArgs::line("count the kingfishers");
    create.brief.objective = "a tally of every halcyon on the reach".into();
    let task = tasks.create(None, &create);
    assert_eq!(tasks.refused(Some(&bea), verbs::REVISE, &ReviseArgs { line: Some("count nothing".into()), ..ReviseArgs::of(task) }).word, pack_tasks::words::NOT_OWNER);
    let second: Revised = tasks.done(None, verbs::REVISE, &ReviseArgs { objective: Some("a tally of every dipper on the beck".into()), priority: Some(2), ..ReviseArgs::of(task) });
    let third: Revised = tasks.done(None, verbs::REVISE, &ReviseArgs { line: Some("count the wagtails".into()), objective: Some("a tally of every pipit on the fell".into()), limits: Some(vec!["no boat".into()]), ..ReviseArgs::of(task) });
    let same: Revised = tasks.done(None, verbs::REVISE, &ReviseArgs::of(task));
    assert_eq!((second.revision, third.revision, same.revision), (2, 3, 3), "a changed brief is a new revision; a revision that changes nothing is none");
    let seen = tasks.get(None, task);
    assert_eq!((seen.line.as_str(), seen.brief.map(|brief| brief.objective)), ("count the wagtails", Some("a tally of every pipit on the fell".into())), "the task reads its newest line and brief");
    for (revision, objective) in [(1, "a tally of every halcyon on the reach"), (2, "a tally of every dipper on the beck"), (0, "a tally of every pipit on the fell")] {
        let read: BriefSeen = tasks.done(Some(&bea), verbs::BRIEF, &BriefRef { task, revision });
        assert_eq!((read.brief.objective.as_str(), read.newest, read.priority), (objective, 3, Some(2)), "revision {revision}");
    }
    assert_eq!(tasks.refused(None, verbs::BRIEF, &BriefRef { task, revision: 4 }).word, pack_tasks::words::NO_SUCH_REVISION);
    // Where the words sit before the erase: the check below can see them. An earlier brief sits in Memory's own
    // rows of the document, an earlier line in none.
    let words: [&[u8]; 5] = [b"halcyon", b"dipper", b"pipit", b"kingfishers", b"wagtails"];
    let held: Vec<Vec<String>> = words.iter().map(|word| tasks.holding(word)).collect();
    assert!(held[..3].iter().all(|tables| !tables.is_empty() && tables.iter().all(|table| table.starts_with("memory."))), "every revision's words are in Memory's rows alone: {held:?}");
    assert!(held[3].is_empty() && !held[4].is_empty(), "the line was replaced in place: {held:?}");
    done(tasks.vault.owner_answer(core_pack::verbs::SWITCH_OFF, &PACK, core_vault::log::log_place()), &core_pack::verbs::SWITCH_OFF);
    tasks.vault.erase(&task_row(task), project());
    for word in words {
        let holding = tasks.holding(word);
        assert!(holding.is_empty(), "rows that still hold a word of a revision of the erased task: {holding:?}");
    }
}

/// A task's brief is a document, and Memory judges a document's source label against the PROVED writer: an agent
/// that makes and revises a task writes as an agent (a person's label on an agent's act is refused by Memory).
#[test]
fn an_agent_makes_a_task_with_a_brief_and_revises_it_and_the_brief_reads_back() {
    use core_gate::types::CallAnswer;
    use pack_tasks::forms::{BriefRef, BriefSeen, Created, ReviseArgs};
    let mut tasks = Tasks::open();
    let robo = tasks.agent("Robo", project());
    let mut create = CreateArgs::line("sort the seed packets");
    create.brief.objective = "by sowing month".into();
    // An agent's write may be held for the Owner's yes: either way it is applied once, and not refused.
    let task = match tasks.answer(Some(&robo), verbs::CREATE, &create, project()) {
        CallAnswer::Done { output, .. } => postcard::from_bytes::<Created>(&output).expect("the output of a create").task,
        held @ CallAnswer::Held { .. } => {
            tasks.vault.done_or_confirmed(held, &verbs::CREATE);
            tasks.list(None).tasks.first().map(|(_, seen)| seen.task).expect("the task the agent made")
        }
        other => panic!("an agent makes a task with a brief: {other:?}"),
    };
    let revise = ReviseArgs { objective: Some("by sowing month, then by bed".into()), ..ReviseArgs::of(task) };
    let answer = tasks.answer(Some(&robo), verbs::REVISE, &revise, project());
    tasks.vault.done_or_confirmed(answer, &verbs::REVISE);
    let read: BriefSeen = tasks.done(None, verbs::BRIEF, &BriefRef { task, revision: 0 });
    assert_eq!((read.newest, read.brief.objective.as_str()), (2, "by sowing month, then by bed"));
}

/// How a done call's receipt ended, and its output.
fn ends_in<T: serde::Serialize>(tasks: &mut Tasks, who: Option<&super::harness::Member>, verb: core_pack_api::base::register::Name, args: &T) -> (Option<core_pack_api::base::register::Name>, Vec<u8>) {
    match tasks.answer(who, verb.clone(), args, project()) {
        core_gate::types::CallAnswer::Done { output, receipt } => (receipt.word, output),
        other => panic!("{verb} is done: {other:?}"),
    }
}

/// The receipt of a done act ends in the pack's own word for what happened: a verb that ends in one word, and the
/// three whose word says what the act decided (a report that blocks, a refusal by the dial, an answer that settles).
#[test]
fn a_done_acts_receipt_ends_in_the_packs_word_for_what_happened() {
    use pack_tasks::forms::{AnswerArgs, Created};
    use pack_tasks::receipts;
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(project()));
    let (created, output) = ends_in(&mut tasks, None, verbs::CREATE, &CreateArgs { assignee: Some(bea.id), ..CreateArgs::line("thin the carrots") });
    let task = postcard::from_bytes::<Created>(&output).expect("a create's output").task;
    let (accepted, _) = ends_in(&mut tasks, Some(&bea), verbs::ACCEPT, &TaskRef { task });
    let (blocked, _) = ends_in(&mut tasks, Some(&bea), verbs::REPORT, &ReportArgs { task, text: "waiting for rain".into(), blocked_on: vec![task] });
    let (progress, _) = ends_in(&mut tasks, Some(&bea), verbs::REPORT, &ReportArgs { task, text: "half done".into(), blocked_on: Vec::new() });
    let (done, _) = ends_in(&mut tasks, Some(&bea), verbs::FINISH, &FinishArgs { task, attempt: None, result: "thinned".into(), behind: None, judged: None });
    let ask = tasks.ask_first(None, "again next week?", &[bea.id]);
    let (settled, _) = ends_in(&mut tasks, Some(&bea), verbs::ANSWER, &AnswerArgs { ask, option: "yes".into(), evidence: Vec::new(), text: None });
    let (later, _) = ends_in(&mut tasks, Some(&bea), verbs::ANSWER, &AnswerArgs { ask, option: "no".into(), evidence: Vec::new(), text: None });
    assert_eq!(
        [created, accepted, blocked, progress, done, settled, later],
        [Some(receipts::CREATED), Some(receipts::ACCEPTED), Some(receipts::BLOCKED), None, Some(receipts::DONE), Some(receipts::SETTLED), Some(receipts::ANSWERED)],
        "a report of progress ends in no word of its own; a word after the settlement is answered, not settled"
    );
}

/// `tasks.tree` with a root AND a cursor: a later part of a rooted tree gives the part's tasks under that root, each
/// at its depth under the root and after its parent, and no task outside it. One part holds 65,536 tasks, so the
/// later part is asked by its cursor: for EVERY task of the place as `after`, the answer is the whole rooted tree's
/// rows behind that cursor; with the root itself as the cursor the part does not hold the root and is not empty.
#[test]
fn a_later_part_of_a_rooted_tree_gives_the_tasks_under_the_root_behind_the_cursor_each_at_its_depth_and_none_outside_it() {
    use pack_tasks::forms::{Role, TasksSeen, TreeArgs};
    use std::collections::BTreeSet;
    let mut tasks = Tasks::open();
    let under = |tasks: &mut Tasks, role: Role, parent: Option<Id>, line: &str| tasks.create(None, &CreateArgs { role, parent, ..CreateArgs::line(line) });
    // A goal with a milestone whose key is BEHIND the goal's: the pairs made before it are trees beside the root.
    let mut pair = None;
    for _ in 0..24 {
        let goal = under(&mut tasks, Role::Goal, None, "a kitchen garden");
        let milestone = under(&mut tasks, Role::Milestone, Some(goal), "beds dug");
        if milestone.to_stored() > goal.to_stored() {
            pair = Some((goal, milestone));
            break;
        }
    }
    let (goal, milestone) = pair.expect("of 24 goals one has a milestone whose key is behind its own");
    let other = under(&mut tasks, Role::Milestone, Some(goal), "seeds sown");
    for (parent, line) in [(milestone, "dig the first bed"), (milestone, "dig the second bed"), (other, "sow the carrots")] {
        under(&mut tasks, Role::Task, Some(parent), line);
    }
    under(&mut tasks, Role::Task, None, "a task under no goal");
    let rows = |seen: &TasksSeen| seen.tasks.iter().map(|(depth, task)| (*depth, task.task)).collect::<Vec<_>>();
    let whole: TasksSeen = tasks.done(None, verbs::TREE, &TreeArgs { root: Some(goal), depth: 0, after: None });
    let whole = rows(&whole);
    assert_eq!((whole.len(), whole[0], whole.iter().filter(|(depth, _)| *depth == 2).count()), (6, (0, goal), 3));
    let place: TasksSeen = tasks.done(None, verbs::TREE, &TreeArgs::default());
    for (_, cursor) in rows(&place) {
        let part: TasksSeen = tasks.done(None, verbs::TREE, &TreeArgs { root: Some(goal), depth: 0, after: Some(cursor) });
        let behind: BTreeSet<(u32, Id)> = whole.iter().copied().filter(|(_, task)| task.to_stored() > cursor.to_stored()).collect();
        assert_eq!(rows(&part).into_iter().collect::<BTreeSet<_>>(), behind, "the part behind a cursor is the rooted tree's rows behind it, at their depths under the root");
        assert_eq!(part.tasks.len(), behind.len(), "no task is given twice");
        for (at, (_, seen)) in part.tasks.iter().enumerate() {
            let parent_at = part.tasks.iter().position(|(_, parent)| Some(parent.task) == seen.parent);
            assert!(parent_at.is_none_or(|parent_at| parent_at < at), "each task comes after its parent");
        }
        assert!(cursor != goal || behind.contains(&(1, milestone)), "behind the root itself the part holds no root and is not empty");
    }
}

/// `tasks.report` AS A KIND OTHERS HEAR (asked by the pack `merge-queue`): a pack that keeps something for a try
/// hears `tasks.report`, is told the key alone, and reads the live try with `tasks.get` at the heard row's place:
/// told of a progress report it reads the open try, told of the give-back it reads that no try stands.
#[test]
fn a_pack_that_hears_tasks_report_learns_of_a_give_back_and_reads_the_live_try_with_tasks_get() {
    use super::report_hearer::{Kept, kept_key};
    use pack_tasks::forms::NoteArgs;
    let mut tasks = Tasks::open_with_a_report_hearer();
    let bea = tasks.member("Bea", Some(project()));
    let task = tasks.create(None, &CreateArgs { assignee: Some(bea.id), ..CreateArgs::line("prune the pear tree") });
    tasks.moved(Some(&bea), verbs::ACCEPT, &TaskRef { task });
    let attempt = tasks.get(Some(&bea), task).attempt;
    assert!(attempt.is_some(), "the accept opened a try");
    tasks.moved(Some(&bea), verbs::REPORT, &ReportArgs { task, text: "half done".into(), blocked_on: Vec::new() });
    tasks.vault.ticks(4);
    let kept = |tasks: &mut Tasks| tasks.stored().into_iter().find(|(key, _)| key == &kept_key(task)).map(|(_, row)| (row.place, row.read::<Kept>().expect("a kept row reads")));
    let (at, told) = kept(&mut tasks).expect("the hearer was told of the report");
    assert_eq!((at, told.attempt, told.state), (project(), attempt, TaskState::Taken), "told of progress, it read the open try at the task's place");
    tasks.moved(Some(&bea), verbs::GIVE_BACK, &NoteArgs { task, text: "out of time".into(), attempt: None });
    tasks.vault.ticks(4);
    let (_, after) = kept(&mut tasks).expect("still kept");
    assert_eq!((after.attempt, after.state), (None, TaskState::Assigned), "told of the give-back, it read that no try stands: {after:?}");
    assert!(after.times > told.times, "the give-back was told");
}

/// THE TRACKER'S MOVES (TRACKER-MOVES, asked by the pack `linear`; the core's `calling_pack`; old
/// `task_verb/linear_store.rs`): the BODY of the one pack the risky key `tasks.tracker.filler` names revises THE LINE
/// of a task it does not own (the old `apply_issue_fields` set the label alone and kept the tracker's description,
/// priority and status as mirror fields), naming the edit number the port's request gave it: without one, or with
/// one the task has moved past (the owner edited in between), it is refused `tasks.moved_since_read` and the owner's
/// edit stands; with the number the request told after the owner's edit it lands and bumps the number. An objective,
/// a priority or another part of the brief from the tracker is refused `tasks.not_owner`, naming the mirror fields.
/// It ASSIGNS, REASSIGNS, REDOES, ASKS AND WITHDRAWS NOTHING, even on a task or an ask its actor owns (one allow-list
/// in the body: revise and the reads). It ENDS NOTHING: a task, a habit, a goal and an ask are refused at `tasks.cancel` and at `tasks.cancel.force`
/// (its Grant holds that power), and `tasks.finish` of a task its actor holds is refused. With the key not set, or
/// naming another pack, that same body is refused; through the door a caller who is not the task's owner is refused
/// as before; the owner's revise in the first form of `ReviseArgs` (before `expected`) still calls.
#[test]
fn the_body_of_the_pack_the_filler_key_names_revises_the_line_at_the_number_the_port_told_and_ends_nothing() {
    use core_gate::types::CallAnswer;
    use core_pack_api::decls::setting::Value;
    use pack_tasks::forms::{AskArgs, Asked, FinishArgs, NoteArgs, ReviseArgs, Revised, Role};
    use super::harness::yes_or_no;
    use pack_tasks::words;
    use pack_tasks::forms::AssignArgs;
    use super::tracker_filler::{ASK_TASK, ASSIGN_TASK, CANCEL_FORCE_TASK, CANCEL_TASK, FINISH_TASK, PACK as TRACKER, REASSIGN_TASK, REDO_TASK, REVISE_TASK, WITHDRAW_ASK};
    /// A caller's copy of `ReviseArgs` as first published, ending at `priority`.
    #[derive(serde::Serialize)]
    struct ReviseArgsBefore {
        task: Id,
        line: Option<String>,
        objective: Option<String>,
        intent: Option<String>,
        limits: Option<Vec<String>>,
        read_first: Option<Vec<String>>,
        done_means: Option<Vec<String>>,
        ask_when: Option<Vec<String>>,
        priority: Option<u8>,
    }
    let mut tasks = Tasks::open_with_a_tracker();
    let bea = tasks.member("Bea", Some(project()));
    let task = tasks.create(Some(&bea), &CreateArgs::line("mirror the roadmap"));
    let cancel = |task| NoteArgs { task, text: "closed in the tracker".into(), attempt: None };
    let revise = |expected| ReviseArgs { line: Some("mirror the roadmap, second draft".into()), expected, ..ReviseArgs::of(task) };
    let name_the_filler = |tasks: &mut Tasks, name: &str| match tasks.vault.set(None, pack_tasks::keys::TRACKER_FILLER, Value::Text(name.into())) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(tasks.vault.confirm_the_one_open_ask()),
        other => panic!("the Owner names the tracker's filler: {other:?}"),
    };
    let not_owner = |tasks: &mut Tasks, verb: core_pack_api::base::register::Name, cancelling: bool| {
        let refusal = if cancelling { tasks.refused(None, verb.clone(), &cancel(task)) } else { tasks.refused(None, verb.clone(), &revise(Some(0))) };
        assert_eq!(refusal.word, words::NOT_OWNER, "{verb}: {}", refusal.why);
    };
    // The key names no pack: the tracker's body is taken for no one.
    not_owner(&mut tasks, CANCEL_TASK, true);
    not_owner(&mut tasks, REVISE_TASK, false);
    // A Member cannot name the tracker: the key is risky, and the tracker's body is still taken for no one.
    let by_member = proofs_host::refused(tasks.vault.set(Some(bea.key), pack_tasks::keys::TRACKER_FILLER, Value::Text(TRACKER.as_str().into())));
    assert!(!by_member.word.as_str().is_empty(), "a member's naming of the tracker is refused: {}", by_member.why);
    not_owner(&mut tasks, REVISE_TASK, false);
    // The key names another pack: the tracker's body is that of a pack the key does not name.
    name_the_filler(&mut tasks, "linear");
    not_owner(&mut tasks, CANCEL_TASK, true);
    not_owner(&mut tasks, REVISE_TASK, false);
    name_the_filler(&mut tasks, TRACKER.as_str());
    // Through the door the Owner of the vault, who is not the task's owner, is refused as before.
    not_owner(&mut tasks, pack_tasks::verbs::CANCEL, true);
    not_owner(&mut tasks, pack_tasks::verbs::REVISE, false);
    // The tell job fills the port: the request gives the edit number, 0 before any edit.
    tasks.vault.ticks(4);
    assert_eq!(tasks.told(task).expect("the tracker is told of the task").edits, 0);
    // The tracker's body names no number: refused, nothing written. Then the owner edits, and the tell job tells it.
    let moved = tasks.refused(None, REVISE_TASK, &revise(None));
    assert_eq!(moved.word, words::MOVED_SINCE_READ, "{}", moved.why);
    let owners: Revised = tasks.done(Some(&bea), pack_tasks::verbs::REVISE, &ReviseArgs { line: Some("mirror the roadmap, Bea's words".into()), ..ReviseArgs::of(task) });
    assert_eq!(owners.edits, 1, "the owner's revise bumps the edit number");
    tasks.vault.ticks(4);
    let told = tasks.told(task).expect("told again after the owner's edit").edits;
    assert_eq!(told, 1, "the port's request gives the number after the owner's edit");
    // With the number from before the owner's edit: refused, and the owner's edit stands.
    let stale = tasks.refused(None, REVISE_TASK, &revise(Some(0)));
    assert_eq!(stale.word, words::MOVED_SINCE_READ, "{}", stale.why);
    assert!(stale.why.contains("edit 0") && stale.why.contains("edit 1"), "the refusal names the number read and the number found: {}", stale.why);
    assert_eq!(tasks.get(None, task).line, "mirror the roadmap, Bea's words", "the owner's edit stands");
    // The tracker revises the line only: an objective, a priority or another part of the brief is refused, naming
    // the mirror fields the tracker keeps in its own rows.
    for beyond in [ReviseArgs { objective: Some("the tracker's description".into()), ..revise(Some(told)) }, ReviseArgs { priority: Some(2), ..revise(Some(told)) }, ReviseArgs { limits: Some(vec!["no boat".into()]), ..revise(Some(told)) }] {
        let refusal = tasks.refused(None, REVISE_TASK, &beyond);
        assert_eq!(refusal.word, words::NOT_OWNER, "{}", refusal.why);
        assert!(refusal.why.contains("mirror fields"), "the reason names the mirror fields: {}", refusal.why);
    }
    // With the number the port's request gave, the tracker's revise lands and bumps it.
    let revised: Revised = tasks.done(None, REVISE_TASK, &revise(Some(told)));
    assert_eq!((revised.task, revised.edits), (task, 2));
    assert_eq!(tasks.get(None, task).line, "mirror the roadmap, second draft");
    // The owner's revise in the form from before `expected` still calls, and is not bound to a number.
    let first = ReviseArgsBefore { task, line: Some("mirror the roadmap, third draft".into()), objective: None, intent: None, limits: None, read_first: None, done_means: None, ask_when: None, priority: None };
    let again: Revised = tasks.done(Some(&bea), pack_tasks::verbs::REVISE, &first);
    assert_eq!(again.edits, 3);
    // The tracker's body ends nothing: a task, a habit, a goal and an ask (its own, made by its owner Bea), by
    // `tasks.cancel` and by `tasks.cancel.force`, which its Grant holds.
    let habit = tasks.create(Some(&bea), &CreateArgs { role: Role::Habit, ..CreateArgs::line("tidy the board") });
    let goal = tasks.create(Some(&bea), &CreateArgs { role: Role::Goal, ..CreateArgs::line("a clear roadmap") });
    let ask = tasks.done::<_, Asked>(Some(&bea), verbs::ASK, &AskArgs { task: None, spec: yes_or_no("is the roadmap clear", &[bea.id], None) }).ask;
    for ended in [task, habit, goal, ask] {
        for by in [CANCEL_TASK, CANCEL_FORCE_TASK] {
            let refusal = tasks.refused(None, by.clone(), &cancel(ended));
            assert_eq!(refusal.word, words::NOT_OWNER, "{by}: {}", refusal.why);
            assert!(refusal.why.contains("ends no task"), "{by}: the reason says a tracker's status ends no task: {}", refusal.why);
        }
    }
    assert_ne!(tasks.get(None, task).state, TaskState::Cancelled);
    // The tracker's body does only what the old tracker did, revise the line and read, even on a task or an ask its
    // actor (the vault's Owner) owns, whatever its Grant holds: an assignee from the tracker is a mirror field it keeps
    // in its own rows (old `task_verb/linear_store.rs`, "Preserve ... every engine field"); it assigns, reassigns,
    // redoes, asks and withdraws nothing.
    let owned = tasks.create(None, &CreateArgs { assignee: Some(bea.id), ..CreateArgs::line("the Owner's roadmap") });
    let owners_ask = tasks.done::<_, Asked>(None, verbs::ASK, &AskArgs { task: None, spec: yes_or_no("is the Owner's roadmap clear", &[bea.id], None) }).ask;
    let owner: Id = tasks.vault.owner_person().into();
    for (by, refusal) in [
        (ASSIGN_TASK, tasks.refused(None, ASSIGN_TASK, &AssignArgs { task: owned, to: owner })),
        (REASSIGN_TASK, tasks.refused(None, REASSIGN_TASK, &AssignArgs { task: owned, to: owner })),
        (REDO_TASK, tasks.refused(None, REDO_TASK, &NoteArgs { task: owned, text: "reopened in the tracker".into(), attempt: None })),
        (WITHDRAW_ASK, tasks.refused(None, WITHDRAW_ASK, &TaskRef { task: owners_ask })),
        (ASK_TASK, tasks.refused(None, ASK_TASK, &AskArgs { task: None, spec: yes_or_no("is the tracker's board clear", &[bea.id], None) })),
    ] {
        assert_eq!(refusal.word, words::NOT_OWNER, "{by}: {}", refusal.why);
    }
    assert_eq!(tasks.get(None, owned).assignee, Some(bea.id), "the assignee the Owner gave stands");
    assert_eq!(tasks.get(None, owners_ask).state, TaskState::Asked, "the Owner's ask stands");
    // `tasks.finish` of a task the tracker's actor (the vault's Owner) holds: refused, the try stays open.
    let held = tasks.create(None, &CreateArgs { assignee: Some(owner), ..CreateArgs::line("the Owner's own task") });
    tasks.moved(None, verbs::ACCEPT, &TaskRef { task: held });
    let refusal = tasks.refused(None, FINISH_TASK, &FinishArgs { task: held, attempt: None, result: "done in the tracker".into(), behind: None, judged: None });
    assert_eq!(refusal.word, words::NOT_OWNER, "{}", refusal.why);
    assert!(refusal.why.contains("ends no task"), "{}", refusal.why);
    assert_eq!(tasks.get(None, held).state, TaskState::Taken, "the task the Owner holds is not finished by the tracker");
}

/// THE TRACKER'S REVISE IS ITS OWN BODY'S ONLY: while the key names the tracker, the body of ANOTHER pack (the
/// proofs host's calling pack, which asks to read and to call `tasks.revise`) REACHES the owner's check and is
/// refused `tasks.not_owner`, and so is a THIRD pack called inside the tracker's act: the core gives `calling_pack`
/// as the pack whose body made the call (the third pack's), never the chain's first pack.
#[test]
fn while_the_key_names_the_tracker_another_packs_body_and_a_third_pack_inside_the_trackers_act_revise_nothing() {
    use core_gate::types::CallAnswer;
    use core_pack_api::decls::setting::Value;
    use pack_tasks::forms::ReviseArgs;
    use proofs_host::calling_pack::{CALL, Called};
    use super::tracker_filler::{PACK as TRACKER, REVISE_THROUGH_A_THIRD};
    let mut tasks = Tasks::open_with_a_tracker_and_a_caller();
    let bea = tasks.member("Bea", Some(project()));
    let task = tasks.create(Some(&bea), &CreateArgs::line("mirror the roadmap"));
    match tasks.vault.set(None, pack_tasks::keys::TRACKER_FILLER, Value::Text(TRACKER.as_str().into())) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(tasks.vault.confirm_the_one_open_ask()),
        other => panic!("the Owner names the tracker's filler: {other:?}"),
    }
    let revise = ReviseArgs { line: Some("a line from elsewhere".into()), expected: Some(0), ..ReviseArgs::of(task) };
    let other: Called = tasks.done(None, CALL, &revise);
    assert_eq!(other.refused.as_deref(), Some("tasks.not_owner"), "another pack's body: {other:?}");
    let third = tasks.answer(None, REVISE_THROUGH_A_THIRD, &revise, project());
    let CallAnswer::Done { output, .. } = third else { panic!("the tracker's act ends: {third:?}") };
    let called: Called = postcard::from_bytes(&output).expect("the third pack's answer reads");
    assert_eq!(called.refused.as_deref(), Some("tasks.not_owner"), "a third pack inside the tracker's act: {called:?}");
    assert_eq!(tasks.get(None, task).line, "mirror the roadmap", "nothing was revised");
}

/// THE KEYED ASK'S ID names the calling pack: the Owner through the door and the tracker's body acting for the Owner
/// with one key put two asks and do not meet each other's; each one said again is answered with its own.
#[test]
fn two_packs_acting_for_one_person_with_one_key_do_not_meet_each_others_ask() {
    use pack_tasks::forms::{AskArgs, KeyedAskArgs, KeyedAsked};
    use super::harness::yes_or_no;
    use super::tracker_filler::ASK_TASK;
    let mut tasks = Tasks::open_with_a_tracker();
    let bea = tasks.member("Bea", Some(project()));
    let keyed = |what: &str| KeyedAskArgs { ask: AskArgs { task: None, spec: yes_or_no(what, &[bea.id], None) }, caller_key: Some(b"one key".to_vec()) };
    let by_the_door: KeyedAsked = tasks.done(None, verbs::ASK, &keyed("is the roadmap clear"));
    let by_the_tracker: KeyedAsked = tasks.done(None, ASK_TASK, &keyed("is the tracker's board clear"));
    assert!(by_the_tracker.asked.ask != by_the_door.asked.ask && !by_the_tracker.already_stood, "the tracker's ask is its own: {by_the_tracker:?}");
    let again: KeyedAsked = tasks.done(None, ASK_TASK, &keyed("is the tracker's board clear"));
    assert_eq!((again.asked.ask, again.already_stood), (by_the_tracker.asked.ask, true));
}
