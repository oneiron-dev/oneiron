//! The table of a task's moves, and the ask between agents.

use crate::laboratory::*;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_tasks::forms::*;
use pack_tasks::{keys, kinds, verbs, words};

/// Each move writes its row and the task reads the state the table says; a move out of turn, or by another than the
/// one whose move it is, is refused in the pack's own word.
#[test]
fn the_moves_of_a_task_read_the_states_of_the_table_and_a_move_out_of_turn_is_refused() {
    let mut t = Tasks::open();
    let (bea, cal) = (t.member("Bea"), t.member("Cal"));
    let (b, c) = (Some(&bea), Some(&cal));
    let part = |role, parent, line: &str| CreateArgs {
        role,
        parent,
        ..CreateArgs::line(line)
    };
    let goal = t.create(None, &part(Role::Goal, None, "a garden"));
    let milestone = t.create(None, &part(Role::Milestone, Some(goal), "beds by April"));
    let parent = Some(milestone);
    let task = t.create(
        None,
        &CreateArgs {
            parent,
            ..given("dig the bed", &bea)
        },
    );
    let child = part(Role::Task, Some(task), "a task under a task");
    assert_eq!(t.no(None, verbs::CREATE, &child), words::ROLE_NOT_A_CHILD);
    let past = Some(Moment(t.v.now() - 1));
    let due = Some(Moment(t.v.now() + HOUR));
    let watch = true;
    for bad in [
        CreateArgs::line("  "),
        CreateArgs {
            due: past,
            ..CreateArgs::line("due yesterday")
        },
        CreateArgs {
            watch,
            ..CreateArgs::line("a watcher with no due time")
        },
        CreateArgs {
            watch,
            due,
            ..given("a watcher for Bea", &bea)
        },
    ] {
        assert_eq!(t.no(None, verbs::CREATE, &bad), words::INPUT_UNREADABLE);
    }
    let late = question(&["yes"], &[who(&bea)], None, past);
    let late = AskArgs {
        task: None,
        spec: late,
    };
    assert_eq!(t.no(None, verbs::ASK, &late), words::ASK_MALFORMED);

    // A decline is a report its author alone reads, and the task stays assigned.
    assert_eq!(
        t.moved(b, verbs::DECLINE, &note(task, "not this week"))
            .state,
        TaskState::Assigned
    );
    let declined = |t: &mut Tasks, who| {
        t.tries(who, task)
            .declined
            .into_iter()
            .map(|one| one.text)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        (
            declined(&mut t, b),
            declined(&mut t, c),
            declined(&mut t, None)
        ),
        (vec!["not this week".to_string()], vec![], vec![])
    );
    assert_eq!(t.no(c, verbs::ACCEPT, &of(task)), words::NOT_ASSIGNEE);
    let first = t.moved(b, verbs::ACCEPT, &of(task)).attempt;
    let on = vec![goal];
    assert_eq!(
        t.moved(b, verbs::WAIT, &WaitArgs { task, on }).state,
        TaskState::Blocked
    );
    let report = ReportArgs {
        task,
        text: "the frost is out".into(),
        blocked_on: Vec::new(),
    };
    assert_eq!(t.moved(b, verbs::REPORT, &report).state, TaskState::Taken);
    assert_eq!(
        t.no(c, verbs::GIVE_BACK, &note(task, "not mine")),
        words::NOT_HOLDER
    );
    assert_eq!(
        t.no(b, verbs::GIVE_BACK, &note(task, " ")),
        words::INPUT_UNREADABLE
    );
    assert_eq!(
        t.moved(b, verbs::GIVE_BACK, &note(task, "my back")).state,
        TaskState::Assigned
    );
    let to_cal = AssignArgs {
        task,
        to: who(&cal),
    };
    assert_eq!(t.no(b, verbs::REASSIGN, &to_cal), words::NOT_OWNER);
    // The same assignment again is the same fact.
    t.moved(
        None,
        verbs::ASSIGN,
        &AssignArgs {
            task,
            to: who(&bea),
        },
    );
    t.moved(None, verbs::REASSIGN, &to_cal);
    assert_eq!(t.no(b, verbs::ACCEPT, &of(task)), words::NOT_ASSIGNEE);
    let second = t.moved(c, verbs::ACCEPT, &of(task)).attempt;
    assert!(second.is_some() && second != first);
    t.moved(c, verbs::FINISH, &result(task, second, "dug"));
    assert_eq!(
        t.moved(None, verbs::REDO, &note(task, "deeper")).state,
        TaskState::Assigned
    );
    assert_eq!(t.get(task).result, None);
    let third = t.moved(c, verbs::ACCEPT, &of(task)).attempt;
    t.moved(c, verbs::FINISH, &result(task, third, "deeper"));
    let told = t.get(task).result.unwrap();
    assert_eq!((told.text.as_str(), told.attempt), ("deeper", third));

    let failing = t.create(None, &given("order the netting", &bea));
    assert_eq!(
        t.no(b, verbs::FAIL, &note(failing, "no stock")),
        words::NOT_OWNER
    );
    assert_eq!(
        t.no(None, verbs::FAIL, &note(failing, "")),
        words::INPUT_UNREADABLE
    );
    assert_eq!(
        t.moved(None, verbs::FAIL, &note(failing, "no stock")).state,
        TaskState::Failed
    );
    assert_eq!(
        t.no(b, verbs::ACCEPT, &of(failing)),
        words::NOT_IN_THAT_STATE
    );
    let cancelled = t.create(None, &given("hire a digger", &bea));
    t.moved(b, verbs::ACCEPT, &of(cancelled));
    assert_eq!(
        t.moved(None, verbs::CANCEL, &note(cancelled, "")).state,
        TaskState::Cancelled
    );

    // An ask its asker withdrew takes no answer, and its cutoff writes nothing.
    let ask = t.ask(question(&["yes"], &[who(&bea)], Some(Decide::First), due));
    assert_eq!(t.no(b, verbs::ASK_WITHDRAW, &of(ask)), words::NOT_OWNER);
    assert_eq!(
        t.moved(None, verbs::ASK_WITHDRAW, &of(ask)).state,
        TaskState::Withdrawn
    );
    let yes = says(ask, "yes", vec![], None);
    assert_eq!(t.no(b, verbs::ANSWER, &yes), words::NOT_IN_THAT_STATE);
    t.v.tick_after(2 * HOUR);
    assert_eq!(t.state(ask), TaskState::Withdrawn);
    assert!(
        t.stored()
            .iter()
            .all(|(key, _)| key.table != kinds::SETTLEMENT)
    );

    // A habit's streak is made of its check-ins' days.
    let habit = t.create(None, &part(Role::Habit, None, "water"));
    let checkin = CheckinArgs {
        habit,
        note: String::new(),
    };
    let one: CheckedIn = t.call(None, verbs::CHECKIN, &checkin);
    t.v.tick_after(24 * HOUR);
    let two: CheckedIn = t.call(None, verbs::CHECKIN, &checkin);
    assert_eq!(
        (one.streak.current, two.streak.current, two.streak.longest),
        (1, 2, 2)
    );
    assert_eq!(t.state(two.checkin), TaskState::Done);

    // A watcher is done at its due time, by its job, and what waits on it is ready.
    let due = Some(Moment(t.v.now() + HOUR));
    let watcher = t.create(
        None,
        &CreateArgs {
            watch,
            due,
            ..CreateArgs::line("the frost date")
        },
    );
    let waits_on = vec![watcher];
    let waiting = t.create(
        None,
        &CreateArgs {
            waits_on,
            ..CreateArgs::line("plant the beans")
        },
    );
    let give = AssignArgs {
        task: watcher,
        to: who(&bea),
    };
    assert_eq!(t.no(None, verbs::ASSIGN, &give), words::NOT_IN_THAT_STATE);
    assert!(!t.get(waiting).ready);
    t.v.tick_after(2 * HOUR);
    t.v.tick_after(HOUR);
    assert!(t.state(watcher) == TaskState::Done && t.get(waiting).ready);

    // The tree, asked in the first published form of its arguments, and the list by whom something is open with.
    let root = Some(goal);
    let tree: TasksSeen = t.call(None, verbs::TREE, &TreeArgsFirst { root, depth: 0 });
    let tree: Vec<_> = tree
        .tasks
        .iter()
        .map(|(depth, seen)| (*depth, seen.task))
        .collect();
    assert_eq!(tree, [(0, goal), (1, milestone), (2, task)]);
    let live_only = true;
    let live = t.list(
        None,
        &ListArgs {
            live_only,
            ..ListArgs::default()
        },
    );
    assert!(live.contains(&waiting) && !live.contains(&task) && !live.contains(&failing));
    let ask = t.ask(question(&["yes"], &[who(&bea)], None, None));
    let open = t.create(None, &given("turn the compost", &bea));
    let asked = Some(who(&bea));
    let mut with_bea = t.list(
        b,
        &ListArgs {
            asked,
            ..ListArgs::default()
        },
    );
    let mut expected = [ask, open];
    with_bea.sort();
    expected.sort();
    assert_eq!(with_bea, expected);
}

/// A member takes a new task whose maker said nothing about it, and a watcher's work stays its own job's. With the key
/// off, a task made then waits for an assign.
#[test]
fn a_new_task_is_open_to_take_until_the_owner_turns_the_key_off_and_a_watcher_never_is() {
    let mut t = Tasks::open();
    let bea = t.member("Bea");
    let dig = t.create(None, &CreateArgs::line("dig the bed"));
    let watcher = CreateArgs {
        watch: true,
        due: Some(Moment(t.v.now() + HOUR)),
        ..CreateArgs::line("the frost is over")
    };
    let watcher = t.create(None, &watcher);
    assert!(!t.get(watcher).open_to_take);
    let taken = t.moved(Some(&bea), verbs::TAKE, &of(dig));
    assert_eq!(taken.state, TaskState::Taken);

    t.v.put_setting(keys::OPEN_TO_TAKE, Value::Bool(false));
    let turn = t.create(None, &CreateArgs::line("turn the compost"));
    assert_eq!(
        t.no(Some(&bea), verbs::TAKE, &of(turn)),
        words::NOT_ASSIGNEE
    );
}

/// A consult is an ask between agents: answered with evidence, or with "I cannot tell"; at its cutoff no answer came.
#[test]
fn a_consult_is_answered_with_evidence_or_i_cannot_tell_and_at_until_the_cutoff_writes_no_answer_came()
 {
    let mut t = Tasks::open();
    let (bea, cal) = (t.member("Bea"), t.member("Cal"));
    let test = t.create(None, &CreateArgs::line("the soil test"));
    let until = Some(Moment(t.v.now() + HOUR));
    let consult = |context: &[_]| ConsultArgs {
        task: None,
        what: "is it too acid?".into(),
        context: context.to_vec(),
        who: who(&bea),
        until,
    };
    assert_eq!(
        t.no(None, verbs::CONSULT, &consult(&[test, test])),
        words::ASK_MALFORMED
    );
    let [first, second, third] = [(); 3].map(|()| {
        let asked: Asked = t.call(None, verbs::CONSULT, &consult(&[test]));
        asked.ask
    });
    let answer = says(first, "answer", vec![test], None);
    assert_eq!(t.no(Some(&cal), verbs::ANSWER, &answer), words::NOT_ASKED);
    let bare = says(first, "answer", vec![], None);
    assert_eq!(t.no(Some(&bea), verbs::ANSWER, &bare), words::ASK_MALFORMED);
    for answer in [answer, says(second, "cannot_tell", vec![], None)] {
        let told: Answered = t.call(Some(&bea), verbs::ANSWER, &answer);
        assert!(told.counted);
        let option = answer.option;
        let settled = t.get(answer.ask).ask.unwrap().settlement;
        assert_eq!(settled, Some(Settled::Decided { option }));
    }
    t.v.tick_after(2 * HOUR);
    assert_eq!(
        t.get(third).ask.unwrap().settlement,
        Some(Settled::NoAnswer)
    );
}
