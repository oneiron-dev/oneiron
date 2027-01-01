//! The table of a task's moves, and the ask between agents.

use crate::laboratory::*;
use TaskState::{Assigned, Blocked, Cancelled, Done, Failed, Taken, Withdrawn};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_tasks::forms::*;
use pack_tasks::{keys, kinds, verbs, words};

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
    let mut dig = given("dig the bed", &bea);
    dig.parent = Some(milestone);
    let task = t.create(None, &dig);
    let child = part(Role::Task, Some(task), "a task under a task");
    assert_eq!(t.no(None, verbs::CREATE, &child), words::ROLE_NOT_A_CHILD);
    let past = Some(Moment(t.v.now() - 1));
    let due = Some(Moment(t.v.now() + HOUR));
    let mut yesterday = CreateArgs::line("due yesterday");
    yesterday.due = past;
    let mut unscheduled = CreateArgs::line("a watcher with no due time");
    unscheduled.watch = true;
    let mut assigned = given("a watcher for Bea", &bea);
    assigned.watch = true;
    assigned.due = due;
    for bad in [CreateArgs::line("  "), yesterday, unscheduled, assigned] {
        assert_eq!(t.no(None, verbs::CREATE, &bad), words::INPUT_UNREADABLE);
    }
    let spec = question(&["yes"], &[who(&bea)], None, past);
    let late = AskArgs { task: None, spec };
    assert_eq!(t.no(None, verbs::ASK, &late), words::ASK_MALFORMED);

    let decline = note(task, "not this week");
    let check_decline = |t: &mut Tasks| {
        for (reader, allowed) in [(b, true), (c, false), (None, false)] {
            let tries = t.tries(reader, task);
            let actual: Vec<_> = tries.declined.iter().map(|d| d.text.as_str()).collect();
            assert_eq!(actual, allowed.then_some(decline.text.as_str()).as_slice());
        }
    };
    assert_eq!(t.moved(b, verbs::DECLINE, &decline).state, Assigned);
    check_decline(&mut t);
    assert_eq!(t.no(c, verbs::ACCEPT, &of(task)), words::NOT_ASSIGNEE);
    let first = t.begin(b, verbs::ACCEPT, task);
    let wait = WaitArgs {
        task,
        on: vec![goal],
    };
    assert_eq!(t.moved(b, verbs::WAIT, &wait).state, Blocked);
    let report = ReportArgs {
        task,
        text: "the frost is out".into(),
        blocked_on: vec![],
    };
    assert_eq!(t.moved(b, verbs::REPORT, &report).state, Taken);
    for (reader, reason, word) in [
        (c, "not mine", words::NOT_HOLDER),
        (b, " ", words::INPUT_UNREADABLE),
    ] {
        assert_eq!(t.no(reader, verbs::GIVE_BACK, &note(task, reason)), word);
        assert_eq!(t.state(task), Taken);
    }
    let back = t.moved(b, verbs::GIVE_BACK, &note(task, "my back"));
    assert_eq!(back.state, Assigned);
    let give = |person| AssignArgs {
        task,
        to: who(person),
    };
    assert_eq!(t.no(b, verbs::REASSIGN, &give(&cal)), words::NOT_OWNER);
    t.moved(None, verbs::ASSIGN, &give(&bea));
    t.moved(None, verbs::REASSIGN, &give(&cal));
    assert_eq!(t.no(b, verbs::ACCEPT, &of(task)), words::NOT_ASSIGNEE);
    check_decline(&mut t);
    let complete = |t: &mut Tasks, text: &str| {
        let attempt = t.begin(c, verbs::ACCEPT, task);
        t.moved(c, verbs::FINISH, &result(task, Some(attempt), text));
        let shown = t.get(task).result.unwrap();
        assert_eq!((shown.text.as_str(), shown.attempt), (text, Some(attempt)));
        attempt
    };
    let second = complete(&mut t, "dug");
    let redone = t.moved(None, verbs::REDO, &note(task, "deeper"));
    assert_eq!(redone.state, Assigned);
    assert!(t.get(task).result.is_none());
    let third = complete(&mut t, "deeper");
    let attempts = std::collections::BTreeSet::from([first, second, third]);
    assert_eq!(attempts.len(), 3);
    t.v.reopen();
    check_decline(&mut t);
    let failing = t.create(None, &given("order the netting", &bea));
    let failure = note(failing, "no stock");
    assert_eq!(t.no(b, verbs::FAIL, &failure), words::NOT_OWNER);
    assert_eq!(
        t.no(None, verbs::FAIL, &note(failing, "")),
        words::INPUT_UNREADABLE
    );
    assert_eq!(t.moved(None, verbs::FAIL, &failure).state, Failed);
    assert_eq!(
        t.no(b, verbs::ACCEPT, &of(failing)),
        words::NOT_IN_THAT_STATE
    );
    let cancelled = t.create(None, &given("hire a digger", &bea));
    t.moved(b, verbs::ACCEPT, &of(cancelled));
    assert_eq!(
        t.moved(None, verbs::CANCEL, &note(cancelled, "")).state,
        Cancelled
    );

    // An ask its asker withdrew takes no answer, and its cutoff writes nothing.
    let ask = t.ask(question(&["yes"], &[who(&bea)], Some(Decide::First), due));
    assert_eq!(t.no(b, verbs::ASK_WITHDRAW, &of(ask)), words::NOT_OWNER);
    assert_eq!(
        t.moved(None, verbs::ASK_WITHDRAW, &of(ask)).state,
        Withdrawn
    );
    let yes = says(ask, "yes", vec![], None);
    assert_eq!(t.no(b, verbs::ANSWER, &yes), words::NOT_IN_THAT_STATE);
    t.v.tick_after(2 * HOUR);
    assert_eq!(t.state(ask), Withdrawn);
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
    assert_eq!(t.state(two.checkin), Done);

    // A watcher is done at its due time, by its job, and what waits on it is ready.
    let mut watch = CreateArgs::line("the frost date");
    watch.watch = true;
    watch.due = Some(Moment(t.v.now() + HOUR));
    let watcher = t.create(None, &watch);
    let mut beans = CreateArgs::line("plant the beans");
    beans.waits_on.push(watcher);
    let waiting = t.create(None, &beans);
    let give = AssignArgs {
        task: watcher,
        to: who(&bea),
    };
    assert_eq!(t.no(None, verbs::ASSIGN, &give), words::NOT_IN_THAT_STATE);
    assert!(!t.get(waiting).ready);
    t.v.tick_after(2 * HOUR);
    t.v.tick_after(HOUR);
    assert!(t.state(watcher) == Done && t.get(waiting).ready);

    // The tree, asked in the first published form of its arguments, and the list by whom something is open with.
    let root = Some(goal);
    let tree: TasksSeen = t.call(None, verbs::TREE, &TreeArgsFirst { root, depth: 0 });
    let tree: Vec<_> = tree
        .tasks
        .iter()
        .map(|(depth, seen)| (*depth, seen.task))
        .collect();
    assert_eq!(tree, [(0, goal), (1, milestone), (2, task)]);
    let live = t.list(
        None,
        &ListArgs {
            live_only: true,
            ..Default::default()
        },
    );
    assert!(live.contains(&waiting) && !live.contains(&task) && !live.contains(&failing));
    let ask = t.ask(question(&["yes"], &[who(&bea)], None, None));
    let open = t.create(None, &given("turn the compost", &bea));
    let asked = ListArgs {
        asked: Some(who(&bea)),
        ..Default::default()
    };
    let mut with_bea = t.list(b, &asked);
    let mut expected = [ask, open];
    with_bea.sort();
    expected.sort();
    assert_eq!(with_bea, expected);
}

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
    assert_eq!(taken.state, Taken);

    t.v.put_setting(keys::OPEN_TO_TAKE, Value::Bool(false));
    let turn = t.create(None, &CreateArgs::line("turn the compost"));
    assert_eq!(
        t.no(Some(&bea), verbs::TAKE, &of(turn)),
        words::NOT_ASSIGNEE
    );
}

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
