//! A task that names who accepts its result: the result is no outcome until that one accepts it, sends it back with
//! words or hands the review on, and what happens when they do not answer is said on the task.

mod laboratory;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use laboratory::*;
use pack_tasks::forms::*;
use pack_tasks::{kinds, verbs, words};
use proofs_host::LetIn;

fn finish(t: &mut Tasks, holder: &LetIn, task: Id, attempt: Option<Id>, text: &str) {
    let finished = t.moved(Some(holder), verbs::FINISH, &result(task, attempt, text));
    assert_eq!(
        finished,
        Moved {
            task,
            state: TaskState::Blocked,
            attempt
        }
    );
}

fn hand_in(t: &mut Tasks, holder: &LetIn, task: Id, text: &str) {
    let attempt = Some(t.begin(Some(holder), verbs::ACCEPT, task));
    finish(t, holder, task, attempt, text);
}

fn submitted(t: &mut Tasks, holder: &LetIn, reviewer: &LetIn) -> Id {
    let task = t.create_reviewed(&reviewed(given("mend the fence", holder), reviewer));
    hand_in(t, holder, task, "the fence stands");
    task
}

#[track_caller]
fn waiting(t: &mut Tasks, reader: Who, task: Id) -> ReviewSeen {
    let (seen, review) = t.get_reviewed(reader, task);
    let Some(WaitSeen::Review(waits)) = review.wait else {
        panic!("no result waits: {review:?}")
    };
    assert_eq!(
        (seen.state, seen.blocked_on, seen.result),
        (TaskState::Blocked, vec![waits.reviewer], None)
    );
    assert_eq!(review.reviewer, Some(waits.reviewer));
    waits
}

fn accepted(t: &mut Tasks, task: Id) -> Vec<(Option<Id>, Option<u64>)> {
    let tries: TriesWire = t.call(None, verbs::TRIES, &of(task));
    let told = |one: &AcceptedSeen| (one.by, one.accept_after_ms);
    tries.accepted.iter().map(told).collect()
}

#[test]
fn a_reported_result_waits_for_its_reviewer_who_is_woken_once_and_only_the_reviewer_accepts() {
    let mut t = Tasks::beside_wakes();
    t.v.never_ask_for_reversible_work();
    let (bea, cal) = (t.member("Bea"), t.member("Cal"));
    let rae = t.v.let_in_agent("Rae", Some(project()));
    // On a machine that is not named for it, an agent only proposes.
    t.v.name_agent(rae.person);
    let stuck = t.create(None, &given("order the posts", &bea));
    t.moved(Some(&bea), verbs::ACCEPT, &of(stuck));
    let blocked = ReportArgs {
        task: stuck,
        text: "the yard is shut".into(),
        blocked_on: vec![id("the yard")],
    };
    t.moved(Some(&bea), verbs::REPORT, &blocked);
    let task = submitted(&mut t, &bea, &rae);
    for reader in [&bea, &rae] {
        let waits = waiting(&mut t, Some(reader), task);
        let read = (waits.reviewer, waits.by, waits.text.as_str());
        assert_eq!(read, (who(&rae), who(&bea), "the fence stands"));
    }
    let page: ListSeen = t.call(None, verbs::LIST, &ListArgs::default());
    let states: Vec<TaskState> = page.tasks.iter().map(|(_, seen)| seen.state).collect();
    assert_eq!(states, [TaskState::Blocked; 2]);
    let waits: Vec<Id> = page.waits.iter().map(|wait| wait.task).collect();
    assert_eq!(waits, [task]);
    assert!(t.stored().iter().all(|(key, _)| key.table != kinds::RESULT));

    let woken = [(who(&rae), task)];
    assert_eq!(t.wakes(), woken);
    assert_eq!(t.wakes(), woken);
    for other in [None, Some(&bea), Some(&cal)] {
        assert_eq!(t.no(other, verbs::ACCEPT, &of(task)), words::NOT_ASKED);
    }
    let done = t.moved(Some(&rae), verbs::ACCEPT, &of(task));
    assert_eq!(done.state, TaskState::Done);
    let seen = t.get(task);
    let result = seen.result.unwrap();
    assert_eq!(seen.state, TaskState::Done);
    assert_eq!(
        (result.by, result.text.as_str()),
        (who(&bea), "the fence stands")
    );
    assert_eq!(accepted(&mut t, task), [(Some(who(&rae)), None)]);
    assert_eq!(t.wakes(), woken);
}

#[test]
fn a_result_sent_back_with_words_shows_them_at_the_next_try_and_waits_again() {
    let mut t = Tasks::beside_wakes();
    t.v.never_ask_for_reversible_work();
    let (bea, rae) = (t.member("Bea"), t.member("Rae"));
    let (b, r) = (Some(&bea), Some(&rae));
    let task = submitted(&mut t, &bea, &rae);
    let first = waiting(&mut t, r, task);
    assert_eq!(
        t.no(r, verbs::REDO, &note(task, "  ")),
        words::INPUT_UNREADABLE
    );
    let back = note(task, "the gate post is loose");
    assert_eq!(t.no(None, verbs::REDO, &back), words::NOT_ASKED);
    assert_eq!(t.moved(r, verbs::REDO, &back).state, TaskState::Assigned);

    let second = Some(t.begin(b, verbs::ACCEPT, task));
    let start = t.tries(b, task);
    assert_eq!(start.state, TaskState::Taken);
    assert_eq!(
        start.prior_check.map(|check| check.result),
        Some(first.result)
    );
    let kept = &start.results[0];
    let words_of = kept.set_aside.as_ref().map(|said| (said.by, &said.why));
    assert_eq!(
        (kept.result, &kept.text, words_of),
        (first.result, &first.text, Some((who(&rae), &back.text)))
    );
    finish(&mut t, &bea, task, second, "the gate post holds");
    let again = waiting(&mut t, r, task);
    assert_eq!(
        (Some(again.attempt), again.text.as_str()),
        (second, "the gate post holds")
    );
    assert_eq!(t.wakes(), [(who(&rae), task)]);
    assert_eq!(t.moved(r, verbs::ACCEPT, &of(task)).state, TaskState::Done);
    assert_eq!(t.get(task).result.unwrap().text, "the gate post holds");

    let taken = t.create_reviewed(&reviewed(open("paint the gate"), &rae));
    let attempt = Some(t.begin(b, verbs::TAKE, taken));
    finish(&mut t, &bea, taken, attempt, "one coat");
    t.moved(r, verbs::REDO, &note(taken, "it wants two coats"));
    let kept = t.get(taken);
    assert_eq!(
        (kept.state, kept.assignee),
        (TaskState::Assigned, Some(who(&bea)))
    );
    t.moved(b, verbs::ACCEPT, &of(taken));
    let given_back = t.moved(b, verbs::GIVE_BACK, &note(taken, "no paint left"));
    assert_eq!(given_back.state, t.state(taken));
}

#[test]
fn a_reviewer_hands_the_review_to_another_person() {
    let mut t = Tasks::beside_wakes();
    t.v.never_ask_for_reversible_work();
    let (bea, rae, sol) = (t.member("Bea"), t.member("Rae"), t.member("Sol"));
    let task = submitted(&mut t, &bea, &rae);
    assert_eq!(t.wakes(), [(who(&rae), task)]);
    let to = |to: Id| AssignArgs { task, to };
    for (by, next, error) in [
        (&sol, who(&sol), words::NOT_OWNER),
        (&rae, who(&rae), words::INPUT_UNREADABLE),
        (&rae, who(&bea), words::INPUT_UNREADABLE),
        (&rae, id("a stranger"), words::NOT_ON_ROSTER),
    ] {
        assert_eq!(t.no(Some(by), verbs::REASSIGN, &to(next)), error);
    }
    let handed = t.moved(Some(&rae), verbs::REASSIGN, &to(who(&sol)));
    assert_eq!(handed.state, TaskState::Blocked);
    let waits = waiting(&mut t, None, task);
    assert_eq!((waits.reviewer, waits.by), (who(&sol), who(&bea)));
    assert_eq!(t.wakes(), [(who(&rae), task), (who(&sol), task)]);
    assert_eq!(t.no(Some(&rae), verbs::ACCEPT, &of(task)), words::NOT_ASKED);
    let done = t.moved(Some(&sol), verbs::ACCEPT, &of(task));
    assert_eq!(done.state, TaskState::Done);
    assert_eq!(accepted(&mut t, task), [(Some(who(&sol)), None)]);
}

#[test]
fn the_holder_accepts_its_own_result_only_when_the_giver_named_it_reviewer() {
    let mut t = Tasks::open();
    let bea = t.member("Bea");
    let owner: Id = t.v.owner_person().into();
    let b = Some(&bea);
    let hers = submitted(&mut t, &bea, &bea);
    assert_eq!(t.moved(b, verbs::ACCEPT, &of(hers)).state, TaskState::Done);

    let taken = t.create_reviewed(&reviewed(open("paint the gate"), &bea));
    let attempt = Some(t.begin(b, verbs::TAKE, taken));
    finish(&mut t, &bea, taken, attempt, "one coat");
    let owner_reviews = |t: &mut Tasks| {
        assert_eq!(waiting(t, b, taken).reviewer, owner);
        assert_eq!(t.no(b, verbs::ACCEPT, &of(taken)), words::NOT_ASKED);
    };
    owner_reviews(&mut t);
    t.moved(None, verbs::REDO, &note(taken, "it wants two coats"));
    hand_in(&mut t, &bea, taken, "two coats");
    owner_reviews(&mut t);
    assert_eq!(
        t.moved(None, verbs::ACCEPT, &of(taken)).state,
        TaskState::Done
    );
}

#[test]
fn in_a_vault_as_made_a_report_that_puts_a_result_to_a_reviewer_wakes_it_and_opens_no_ask() {
    let mut t = Tasks::beside_wakes();
    let (bea, rae) = (t.member("Bea"), t.member("Rae"));
    let task = t.create_reviewed(&reviewed(given("mend the fence", &bea), &rae));
    let ask_count = |t: &mut Tasks| {
        t.v.rows_and_reopen()
            .iter()
            .filter(|(key, _)| key.table == Name::new("checkin.ask"))
            .count()
    };
    let before = ask_count(&mut t);
    hand_in(&mut t, &bea, task, "the fence stands");
    assert_eq!(t.wakes(), [(who(&rae), task)]);
    assert_eq!(t.wakes(), [(who(&rae), task)]);
    for person in [None, Some(&bea), Some(&rae)] {
        assert!(t.asks_of(person).is_empty());
    }
    assert_eq!(ask_count(&mut t), before);
    let done = t.moved(Some(&rae), verbs::ACCEPT, &of(task));
    assert_eq!(done.state, TaskState::Done);
}

#[test]
fn accept_after_a_time_closes_the_task_and_its_history_names_the_rule() {
    let mut t = Tasks::beside_wakes();
    t.v.always_ask_for_effect_of(
        pack_agent_dispatch::effects::RUN_ROWS,
        core_gate::judge::pack_holder(&pack_tasks::PACK).id,
    );
    let (bea, rae) = (t.member("Bea"), t.member("Rae"));
    let timed = ReviewedCreateArgs {
        accept_after_ms: Some(HOUR),
        ..reviewed(given("mend the fence", &bea), &rae)
    };
    let task = t.create_reviewed(&timed);
    hand_in(&mut t, &bea, task, "the fence stands");
    let due = waiting(&mut t, None, task).at.0 + HOUR;
    let (_, review) = t.get_reviewed(None, task);
    assert_eq!(review.accept_after_ms, Some(HOUR));
    assert!(t.wakes().is_empty());
    let before = due - t.v.now() - 1;
    t.v.tick_after(before);
    waiting(&mut t, None, task);
    t.v.tick_after(1);
    let seen = t.get(task);
    let result = seen.result.unwrap();
    assert_eq!(seen.state, TaskState::Done);
    assert_eq!(
        (result.by, result.text.as_str()),
        (who(&bea), "the fence stands")
    );
    assert_eq!(accepted(&mut t, task), [(None, Some(HOUR))]);
}

#[test]
fn with_no_time_named_an_unanswered_review_waits() {
    let mut t = Tasks::beside_wakes();
    t.v.always_ask_for_reversible_work_of(core_gate::judge::pack_holder(&pack_tasks::PACK).id);
    let (bea, rae) = (t.member("Bea"), t.member("Rae"));
    for member in [&bea, &rae] {
        t.v.give(
            core_pack_api::decls::grant::Holder::person(member.person),
            None,
            &[pack_agent_dispatch::verbs::WAKE],
            core_grant::Reach::At(project()),
        );
    }
    let asked = reviewed(given("mend the fence", &bea), &rae);
    let after = |reviewer: Option<Id>, accept_after_ms: Option<u64>| ReviewedCreateArgs {
        reviewer,
        accept_after_ms,
        ..asked.clone()
    };
    for (bad, word) in [
        (after(None, Some(HOUR)), words::INPUT_UNREADABLE),
        (after(asked.reviewer, Some(0)), words::INPUT_UNREADABLE),
        (after(Some(id("a stranger")), None), words::NOT_ON_ROSTER),
    ] {
        assert_eq!(t.no(None, verbs::CREATE, &bad), word);
    }
    let task = t.create_reviewed(&asked);
    hand_in(&mut t, &bea, task, "the fence stands");
    assert!(t.wakes().is_empty());
    let held = t.asks_of(Some(&bea));
    assert_eq!(held.len(), 1);
    assert_eq!(
        (
            t.asks_of(Some(&rae)),
            t.v.open_asks()
                .iter()
                .map(|a| (a.ask.id(), a.reached))
                .collect::<Vec<_>>()
        ),
        (held.clone(), vec![(held[0], false)])
    );
    t.v.answer_the_one_open_ask_at(&bea.key, project());
    assert_eq!(t.wakes(), [(who(&rae), task)]);
    t.v.tick_after(1_000 * HOUR);
    t.v.ticks(9);
    assert_eq!(waiting(&mut t, None, task).reviewer, who(&rae));
    let (_, review) = t.get_reviewed(None, task);
    assert_eq!(review.accept_after_ms, None);
    let done = t.moved(Some(&rae), verbs::ACCEPT, &of(task));
    assert_eq!(done.state, TaskState::Done);

    // The members leave the next one past their rung's wait (`checkin.rung_wait_ms`: a day, where a person stands on
    // the rung), and it climbs to the Owner.
    let later = t.create_reviewed(&reviewed(given("paint the gate", &bea), &rae));
    hand_in(&mut t, &bea, later, "one coat");
    assert_eq!(t.wakes(), [(who(&rae), task)]);
    t.v.tick_after(24 * HOUR);
    t.v.ticks(9);
    t.v.answer_the_one_open_ask();
    assert_eq!(t.wakes(), [(who(&rae), task), (who(&rae), later)]);
}
