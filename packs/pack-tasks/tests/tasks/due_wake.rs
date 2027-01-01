//! A task's due moment, beside the pack that keeps the wakes: who is woken when it comes, once, and which tasks wake
//! nobody.

use crate::laboratory::*;
use core_gate::types::ReceiptEnd;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::pack_holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::RowKey;
use forms_dispatch::{Cause, InboxArgs, InboxShown};
use pack_agent_dispatch::effects::RUN_ROWS;
use pack_agent_dispatch::verbs::INBOX;
use pack_tasks::forms::*;
use pack_tasks::{PACK, jobs, keys, kinds, verbs, words};
use proofs_host::LetIn;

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

fn garden() -> (Tasks, LetIn, LetIn) {
    let (mut t, [lee, mira]) = Tasks::beside_wakes()
        .in_project("Garden")
        .with_members(["Lee", "Mira"]);
    t.v.set_project_seats(t.place, &[mira.person], Some(lee.person));
    (t, lee, mira)
}

#[test]
fn tasks_due_wake_fires_at_due_moment_and_wakes_stored_partner_once() {
    let (mut t, lee, mira) = garden();
    let at = Moment(t.v.now() + HOUR);
    let peas = due(at, given("plant peas", &mira));
    let task = t.create(Some(&mira), &peas);
    t.v.set_project_seats(t.place, &[lee.person], Some(mira.person));
    assert!(t.wakes().is_empty());
    assert!(jobs_at(&mut t, Moment(at.0 - 1)).is_empty());
    assert_eq!(jobs_at(&mut t, at), [jobs::DUE]);

    let args = InboxArgs {
        agent: who(&lee),
        cursor: Vec::new(),
        size: None,
    };
    let inbox: InboxShown = t.call(Some(&lee), INBOX, &args);
    let inbox: Vec<(Cause, Moment)> = inbox
        .wakes
        .into_iter()
        .map(|wake| (wake.cause, wake.at))
        .collect();
    let cause = Cause {
        kind: kinds::TASK,
        row: RowKey::by_id(TABLE_ENTITY, task),
    };
    assert_eq!(inbox, [(cause, at)]);
    assert!(jobs_at(&mut t, Moment(at.0 + HOUR)).is_empty());
    assert_eq!(t.wakes(), [(who(&lee), task)]);
}

#[test]
fn tasks_due_wake_falls_back_to_assignee_when_no_partner_and_skips_watcher() {
    let (mut t, _, mira) = garden();
    t.v.put_setting(keys::PARTNER, Value::Text("none".into()));
    let watched = Moment(t.v.now() + HOUR);
    let at = Moment(watched.0 + HOUR);
    let watcher = t.create(None, &CreateArgs {
        watch: true,
        ..due(watched, CreateArgs::line("the frost is over"))
    });
    let beds = t.create(None, &due(at, given("dig the beds", &mira)));
    t.create(None, &due(at, open("turn the compost")));

    assert_eq!(jobs_at(&mut t, watched), [jobs::WATCH]);
    assert_eq!(t.state(watcher), TaskState::Done);
    assert!(t.wakes().is_empty());
    assert_eq!(jobs_at(&mut t, at), [jobs::DUE; 2]);
    assert_eq!(t.wakes(), [(who(&mira), beds)]);
}

#[test]
fn tasks_due_wake_disarms_on_finish_fail_cancel_and_rearms_on_redo() {
    let (mut t, [bea]) = Tasks::beside_wakes().with_members(["Bea"]);
    let at = Moment(t.v.now() + HOUR);
    let [finished, redone, failed, cancelled] =
        ["dig", "rake", "sow", "weed"].map(|line| t.create(None, &due(at, given(line, &bea))));
    for task in [finished, redone] {
        t.hand_in(&bea, task, "done", TaskState::Done);
    }
    t.moved(None, verbs::REDO, &NoteArgs::new(redone, "once more"));
    t.moved(None, verbs::FAIL, &NoteArgs::new(failed, "no seed"));
    t.moved(None, verbs::CANCEL, &NoteArgs::new(cancelled, ""));

    assert_eq!(jobs_at(&mut t, at), [jobs::DUE]);
    assert_eq!(t.wakes(), [(who(&bea), redone)]);
    t.moved(None, verbs::REDO, &NoteArgs::new(finished, "once more"));
    assert!(jobs_at(&mut t, Moment(at.0 + HOUR)).is_empty());
    assert_eq!(t.wakes(), [(who(&bea), redone)]);
}

#[test]
fn tasks_due_wake_refuses_direct_manual_call() {
    let (mut t, [bea]) = Tasks::automatic_wakes().with_members(["Bea"]);
    let pip = t.named_agent("Pip");
    for person in [&bea, &pip] {
        t.grant(person, jobs::DUE);
    }
    let at = Moment(t.v.now() + HOUR);
    let task = t.create(None, &due(at, given("plant peas", &bea)));
    let about = RowKey::by_id(TABLE_ENTITY, task);
    for caller in [None, Some(&bea), Some(&pip)] {
        t.refuses(caller, jobs::DUE, &about, words::NO_SUCH_ENTRY);
    }
    assert_eq!(jobs_at(&mut t, at), [jobs::DUE]);
    assert_eq!(t.wakes(), [(who(&bea), task)]);
}

#[test]
fn tasks_due_wake_stands_while_a_result_waits_and_disarms_once_it_is_accepted() {
    let (mut t, [bea, rae]) = Tasks::beside_wakes().with_members(["Bea", "Rae"]);
    let at = Moment(t.v.now() + HOUR);
    let mut handed_in = |line: &str, accept_after_ms: Option<u64>| {
        let asked = ReviewedCreateArgs {
            accept_after_ms,
            ..reviewed(due(at, given(line, &bea)), &rae)
        };
        let task = t.create(None, &asked);
        t.hand_in(&bea, task, "done", TaskState::Blocked);
        task
    };
    let waiting = handed_in("mend the fence", None);
    let sent_back = handed_in("paint the gate", None);
    let accepted = handed_in("hang the door", None);
    handed_in("oil the hinge", Some(HOUR / 2));
    let back = NoteArgs::new(sent_back, "it wants two coats");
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
