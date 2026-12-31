//! A task's due moment, beside the pack that keeps the wakes: who is woken when it comes, once, and which tasks wake
//! nobody.

use crate::laboratory::*;
use core_gate::types::ReceiptEnd;
use core_grant::Reach;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, pack_holder};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::RowKey;
use forms_dispatch::{Cause, InboxArgs, InboxShown};
use pack_agent_dispatch::effects::RUN_ROWS;
use pack_agent_dispatch::verbs::INBOX;
use pack_tasks::forms::*;
use pack_tasks::{PACK, jobs, keys, kinds, verbs, words};
use proofs_host::LetIn;

/// The same task, due at `at`.
fn due(at: Moment, create: CreateArgs) -> CreateArgs {
    let due = Some(at);
    CreateArgs { due, ..create }
}

/// One tick at this very moment: each job armed for a task that ran in it and was done. A firing is ONE act of the
/// pack's own; the machine's commits of its start and its end bear the job's name too, and are none. (Every call moves
/// the clock, so two of these a millisecond apart have none between them.)
fn jobs_at(t: &mut Tasks, at: Moment) -> Vec<Name> {
    let wait = at.0 - t.v.now();
    let (own, armed) = (pack_holder(&PACK), [jobs::DUE, jobs::WATCH]);
    let receipts = t.v.tick_after(wait).receipts.into_iter();
    receipts
        .filter(|receipt| receipt.actor == own && receipt.end == ReceiptEnd::Applied)
        .map(|receipt| receipt.verb)
        .filter(|verb| armed.contains(verb))
        .collect()
}

/// A project that Lee leads and Mira works in.
fn garden() -> (Tasks, Place, LetIn, LetIn) {
    let mut t = Tasks::beside_wakes();
    let place = t.v.start_project("Garden", id("world"));
    let [lee, mira] = ["Lee", "Mira"].map(|label| t.v.let_in(label, Some(place)));
    t.v.set_project_seats(place, &[mira.person], Some(lee.person));
    (t, place, lee, mira)
}

/// The partner kept with the task is woken, though by then the one it is assigned to leads the project: at the due
/// moment and not before, and never again.
#[test]
fn tasks_due_wake_fires_at_due_moment_and_wakes_stored_partner_once() {
    let (mut t, place, lee, mira) = garden();
    let at = Moment(t.v.now() + HOUR);
    let peas = due(at, given("plant peas", &mira));
    let made: Created = t.v.done_by(Some(mira.key), verbs::CREATE, &peas, place);
    t.v.set_project_seats(place, &[lee.person], Some(mira.person));
    assert!(t.wakes().is_empty());
    assert!(jobs_at(&mut t, Moment(at.0 - 1)).is_empty());
    assert_eq!(jobs_at(&mut t, at), [jobs::DUE]);

    let args = InboxArgs {
        agent: who(&lee),
        cursor: Vec::new(),
        size: None,
    };
    let inbox: InboxShown = t.v.done_by(Some(lee.key), INBOX, &args, place);
    let inbox: Vec<(Cause, Moment)> = inbox
        .wakes
        .into_iter()
        .map(|wake| (wake.cause, wake.at))
        .collect();
    let cause = Cause {
        kind: kinds::TASK,
        row: RowKey::by_id(TABLE_ENTITY, made.task),
    };
    assert_eq!(inbox, [(cause, at)]);
    assert!(jobs_at(&mut t, Moment(at.0 + HOUR)).is_empty());
    assert_eq!(t.wakes(), [(who(&lee), made.task)]);
}

/// With no partner kept, though the project has a lead, the one it is assigned to is woken, and for a task that has
/// neither, nobody. A watcher's due moment stays the job's that writes its result, and wakes nobody.
#[test]
fn tasks_due_wake_falls_back_to_assignee_when_no_partner_and_skips_watcher() {
    let (mut t, place, _, mira) = garden();
    t.v.put_setting(keys::PARTNER, Value::Text("none".into()));
    let watched = Moment(t.v.now() + HOUR);
    let at = Moment(watched.0 + HOUR);
    let mut create = |args: CreateArgs| -> Id {
        let made: Created = t.v.owner(verbs::CREATE, &args, place);
        made.task
    };
    let watcher = create(CreateArgs {
        watch: true,
        ..due(watched, CreateArgs::line("the frost is over"))
    });
    let beds = create(due(at, given("dig the beds", &mira)));
    create(due(at, open("turn the compost")));

    assert_eq!(jobs_at(&mut t, watched), [jobs::WATCH]);
    let seen: TaskSeen = t.v.owner(verbs::GET, &of(watcher), place);
    assert_eq!(seen.state, TaskState::Done);
    assert!(t.wakes().is_empty());
    assert_eq!(jobs_at(&mut t, at), [jobs::DUE; 2]);
    assert_eq!(t.wakes(), [(who(&mira), beds)]);
}

/// The job of a task that ended before its due moment is gone, not idle: at that moment only the one runs whose result
/// the owner set aside while it was ahead. A result set aside after it arms nothing.
#[test]
fn tasks_due_wake_disarms_on_finish_fail_cancel_and_rearms_on_redo() {
    let mut t = Tasks::beside_wakes();
    let bea = t.member("Bea");
    let at = Moment(t.v.now() + HOUR);
    let [finished, redone, failed, cancelled] =
        ["dig", "rake", "sow", "weed"].map(|line| t.create(None, &due(at, given(line, &bea))));
    for task in [finished, redone] {
        let attempt = t.moved(Some(&bea), verbs::ACCEPT, &of(task)).attempt;
        t.moved(Some(&bea), verbs::FINISH, &result(task, attempt, "done"));
    }
    t.moved(None, verbs::REDO, &note(redone, "once more"));
    t.moved(None, verbs::FAIL, &note(failed, "no seed"));
    t.moved(None, verbs::CANCEL, &note(cancelled, ""));

    assert_eq!(jobs_at(&mut t, at), [jobs::DUE]);
    assert_eq!(t.wakes(), [(who(&bea), redone)]);
    t.moved(None, verbs::REDO, &note(finished, "once more"));
    assert!(jobs_at(&mut t, Moment(at.0 + HOUR)).is_empty());
    assert_eq!(t.wakes(), [(who(&bea), redone)]);
}

/// The pack's own armed job alone runs `tasks.due`: the Owner is refused, and so are a member and an agent who were
/// given its power by name. The armed one still wakes.
#[test]
fn tasks_due_wake_refuses_direct_manual_call() {
    let mut t = Tasks::beside_wakes();
    t.v.never_ask_for_reversible_work();
    let bea = t.member("Bea");
    let pip = t.v.let_in_agent("Pip", Some(project()));
    t.v.name_agent(pip.person);
    for person in [bea.person, pip.person] {
        let holder = Holder::person(person);
        t.v.give(holder, None, &[jobs::DUE], Reach::At(project()));
    }
    let at = Moment(t.v.now() + HOUR);
    let task = t.create(None, &due(at, given("plant peas", &bea)));
    let about = RowKey::by_id(TABLE_ENTITY, task);
    for caller in [None, Some(&bea), Some(&pip)] {
        assert_eq!(t.no(caller, jobs::DUE, &about), words::NO_SUCH_ENTRY);
    }
    assert_eq!(jobs_at(&mut t, at), [jobs::DUE]);
    assert_eq!(t.wakes(), [(who(&bea), task)]);
}

/// A result that waits for its reviewer has ended nothing: its holder is woken at the due moment, sent back or not. One
/// that was accepted before it, by the reviewer or by the rule the task names, wakes nobody.
#[test]
fn tasks_due_wake_stands_while_a_result_waits_and_disarms_once_it_is_accepted() {
    let mut t = Tasks::beside_wakes();
    let (bea, rae) = (t.member("Bea"), t.member("Rae"));
    let at = Moment(t.v.now() + HOUR);
    let mut handed_in = |line: &str, accept_after_ms: Option<u64>| {
        let asked = ReviewedCreateArgs {
            accept_after_ms,
            ..reviewed(due(at, given(line, &bea)), &rae)
        };
        let task = t.create_reviewed(&asked);
        let attempt = t.moved(Some(&bea), verbs::ACCEPT, &of(task)).attempt;
        t.moved(Some(&bea), verbs::FINISH, &result(task, attempt, "done"));
        task
    };
    let waiting = handed_in("mend the fence", None);
    let sent_back = handed_in("paint the gate", None);
    let accepted = handed_in("hang the door", None);
    handed_in("oil the hinge", Some(HOUR / 2));
    let back = note(sent_back, "it wants two coats");
    t.moved(Some(&rae), verbs::REDO, &back);
    t.moved(Some(&rae), verbs::ACCEPT, &of(accepted));

    // The machine hears of the results that wait, and arms the rule's time.
    t.v.ticks(9);
    let ruled = Moment(at.0 - HOUR / 4);
    assert_eq!(jobs_at(&mut t, ruled), [jobs::WATCH]);
    assert_eq!(jobs_at(&mut t, at), [jobs::DUE; 2]);
    let mut woken = t.wakes();
    woken.retain(|(person, _)| *person == who(&bea));
    let mut expected = [waiting, sent_back].map(|task| (who(&bea), task));
    woken.sort();
    expected.sort();
    assert_eq!(woken, expected);
}

/// The job is done, once, where no installed pack keeps wakes, and where an Owner's row holds the wake: that one waits
/// for a yes, which runs it.
#[test]
fn tasks_due_wake_is_done_once_when_the_wake_is_refused_or_held() {
    let due_in_an_hour = |t: &mut Tasks| {
        let bea = t.member("Bea");
        let at = Moment(t.v.now() + HOUR);
        let task = t.create(None, &due(at, given("dig the bed", &bea)));
        (bea, at, task)
    };
    let mut t = Tasks::open();
    let (_, at, _) = due_in_an_hour(&mut t);
    assert_eq!(jobs_at(&mut t, at), [jobs::DUE]);
    assert!(jobs_at(&mut t, Moment(at.0 + HOUR)).is_empty());

    let mut t = Tasks::beside_wakes();
    t.v.always_ask_for_effect_of(RUN_ROWS, pack_holder(&PACK).id);
    let (bea, at, task) = due_in_an_hour(&mut t);
    assert_eq!(jobs_at(&mut t, at), [jobs::DUE]);
    assert!(t.wakes().is_empty());
    t.v.answer_the_one_open_ask_at(&bea.key, project());
    assert_eq!(t.wakes(), [(who(&bea), task)]);
}
