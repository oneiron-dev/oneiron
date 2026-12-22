//! What every pack owes, beside the sentences of its gate: the same result once after a close and a reopen, and an
//! erase that reaches everything with the body switched off.

use super::harness::{Tasks, project};
use core_pack_api::base::fingerprint::Id;
use pack_tasks::forms::{CreateArgs, FinishArgs, ReportArgs, TaskRef, TaskState};
use pack_tasks::{verbs};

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

/// How a done call's receipt ended, and its output.
fn ends_in<T: serde::Serialize>(tasks: &mut Tasks, who: Option<&super::harness::Member>, verb: core_pack_api::base::register::Name, args: &T) -> (Option<core_pack_api::base::register::Name>, Vec<u8>) {
    match tasks.answer(who, verb.clone(), args, project()) {
        core_gate::types::CallAnswer::Done { output, receipt } => (receipt.word, output),
        other => panic!("{verb} is done: {other:?}"),
    }
}
