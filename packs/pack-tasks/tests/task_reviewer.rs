//! A task that names who accepts its result: the result is no outcome until that one accepts it, sends it back with
//! words or hands the review on, and what happens when they do not answer is said on the task.

mod laboratory;

use TaskState::{Blocked, Done};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use laboratory::*;
use pack_tasks::forms::*;
use pack_tasks::{kinds, verbs, words};
use proofs_host::LetIn;

fn submitted(t: &mut Tasks, holder: &LetIn, reviewer: &LetIn) -> Id {
    let task = t.create(None, &reviewed(given("mend the fence", holder), reviewer));
    t.hand_in(holder, task, "the fence stands", Blocked);
    task
}

fn paint_gate(t: &mut Tasks, holder: &LetIn, reviewer: &LetIn) -> Id {
    let task = t.create(None, &reviewed(open("paint the gate"), reviewer));
    let attempt = t.begin(Some(holder), verbs::TAKE, task);
    t.finish(holder, task, attempt, "one coat", Blocked);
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
        (Blocked, vec![waits.reviewer], None)
    );
    assert_eq!(review.reviewer, Some(waits.reviewer));
    waits
}

fn assert_fence_done(t: &mut Tasks, task: Id, holder: &LetIn) {
    let seen = t.get(task);
    let result = seen.result.unwrap();
    assert_eq!(seen.state, Done);
    assert_eq!(
        (result.by, result.text.as_str()),
        (who(holder), "the fence stands")
    );
}

fn accepted(t: &mut Tasks, task: Id) -> Vec<(Option<Id>, Option<u64>)> {
    let tries: TriesWire = t.call(None, verbs::TRIES, &of(task));
    let told = |one: &AcceptedSeen| (one.by, one.accept_after_ms);
    tries.accepted.iter().map(told).collect()
}

#[test]
fn a_reported_result_waits_for_its_reviewer_who_is_woken_once_and_only_the_reviewer_accepts() {
    let (mut t, [bea, cal]) = Tasks::automatic_wakes().with_members(["Bea", "Cal"]);
    let rae = t.named_agent("Rae");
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
    assert_eq!(states, [Blocked; 2]);
    let waits: Vec<Id> = page.waits.iter().map(|wait| wait.task).collect();
    assert_eq!(waits, [task]);
    assert!(t.stored().iter().all(|(key, _)| key.table != kinds::RESULT));

    let woken = [(who(&rae), task)];
    assert_eq!(t.wakes(), woken);
    assert_eq!(t.wakes(), woken);
    for other in [None, Some(&bea), Some(&cal)] {
        t.refuses(other, verbs::ACCEPT, &of(task), words::NOT_ASKED);
    }
    t.moves_to(Some(&rae), verbs::ACCEPT, &of(task), Done);
    assert_fence_done(&mut t, task, &bea);
    assert_eq!(accepted(&mut t, task), [(Some(who(&rae)), None)]);
    assert_eq!(t.wakes(), woken);
}

#[test]
fn a_result_sent_back_with_words_shows_them_at_the_next_try_and_waits_again() {
    let (mut t, [bea, rae]) = Tasks::automatic_wakes().with_members(["Bea", "Rae"]);
    let (b, r) = (Some(&bea), Some(&rae));
    let task = submitted(&mut t, &bea, &rae);
    let first = waiting(&mut t, r, task);
    let blank = NoteArgs::new(task, "  ");
    t.refuses(r, verbs::REDO, &blank, words::INPUT_UNREADABLE);
    let back = NoteArgs::new(task, "the gate post is loose");
    t.refuses(None, verbs::REDO, &back, words::NOT_ASKED);
    t.moves_to(r, verbs::REDO, &back, TaskState::Assigned);

    let second = t.begin(b, verbs::ACCEPT, task);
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
    t.finish(&bea, task, second, "the gate post holds", Blocked);
    let again = waiting(&mut t, r, task);
    assert_eq!(
        (again.attempt, again.text.as_str()),
        (second, "the gate post holds")
    );
    assert_eq!(t.wakes(), [(who(&rae), task)]);
    t.moves_to(r, verbs::ACCEPT, &of(task), Done);
    assert_eq!(t.get(task).result.unwrap().text, "the gate post holds");

    let taken = paint_gate(&mut t, &bea, &rae);
    t.moved(r, verbs::REDO, &NoteArgs::new(taken, "it wants two coats"));
    let kept = t.get(taken);
    assert_eq!(
        (kept.state, kept.assignee),
        (TaskState::Assigned, Some(who(&bea)))
    );
    t.moved(b, verbs::ACCEPT, &of(taken));
    let given_back = t.moved(b, verbs::GIVE_BACK, &NoteArgs::new(taken, "no paint left"));
    assert_eq!(given_back.state, t.state(taken));
}

#[test]
fn a_reviewer_hands_the_review_to_another_person() {
    let (mut t, [bea, rae, sol]) = Tasks::automatic_wakes().with_members(["Bea", "Rae", "Sol"]);
    let task = submitted(&mut t, &bea, &rae);
    assert_eq!(t.wakes(), [(who(&rae), task)]);
    let to = |to: Id| AssignArgs { task, to };
    for (by, next, error) in [
        (&sol, who(&sol), words::NOT_OWNER),
        (&rae, who(&rae), words::INPUT_UNREADABLE),
        (&rae, who(&bea), words::INPUT_UNREADABLE),
        (&rae, id("a stranger"), words::NOT_ON_ROSTER),
    ] {
        t.refuses(Some(by), verbs::REASSIGN, &to(next), error);
    }
    t.moves_to(Some(&rae), verbs::REASSIGN, &to(who(&sol)), Blocked);
    let waits = waiting(&mut t, None, task);
    assert_eq!((waits.reviewer, waits.by), (who(&sol), who(&bea)));
    assert_eq!(t.wakes(), [(who(&rae), task), (who(&sol), task)]);
    t.refuses(Some(&rae), verbs::ACCEPT, &of(task), words::NOT_ASKED);
    t.moves_to(Some(&sol), verbs::ACCEPT, &of(task), Done);
    assert_eq!(accepted(&mut t, task), [(Some(who(&sol)), None)]);
}

#[test]
fn the_holder_accepts_its_own_result_only_when_the_giver_named_it_reviewer() {
    let (mut t, [bea]) = Tasks::open().with_members(["Bea"]);
    let owner: Id = t.v.owner_person().into();
    let b = Some(&bea);
    let hers = submitted(&mut t, &bea, &bea);
    t.moves_to(b, verbs::ACCEPT, &of(hers), Done);

    let taken = paint_gate(&mut t, &bea, &bea);
    let owner_reviews = |t: &mut Tasks| {
        assert_eq!(waiting(t, b, taken).reviewer, owner);
        t.refuses(b, verbs::ACCEPT, &of(taken), words::NOT_ASKED);
    };
    owner_reviews(&mut t);
    let redo = NoteArgs::new(taken, "it wants two coats");
    t.moved(None, verbs::REDO, &redo);
    t.hand_in(&bea, taken, "two coats", Blocked);
    owner_reviews(&mut t);
    t.moves_to(None, verbs::ACCEPT, &of(taken), Done);
}

#[test]
fn in_a_vault_as_made_a_report_that_puts_a_result_to_a_reviewer_wakes_it_and_opens_no_ask() {
    let (mut t, [bea, rae]) = Tasks::beside_wakes().with_members(["Bea", "Rae"]);
    let task = t.create(None, &reviewed(given("mend the fence", &bea), &rae));
    let ask_count = |t: &mut Tasks| {
        t.v.rows_and_reopen()
            .iter()
            .filter(|(key, _)| key.table == Name::new("checkin.ask"))
            .count()
    };
    let before = ask_count(&mut t);
    t.hand_in(&bea, task, "the fence stands", Blocked);
    assert_eq!(t.wakes(), [(who(&rae), task)]);
    assert_eq!(t.wakes(), [(who(&rae), task)]);
    for person in [None, Some(&bea), Some(&rae)] {
        assert!(t.asks_of(person).is_empty());
    }
    assert_eq!(ask_count(&mut t), before);
    t.moves_to(Some(&rae), verbs::ACCEPT, &of(task), Done);
}

#[test]
fn accept_after_a_time_closes_the_task_and_its_history_names_the_rule() {
    let mut t = Tasks::beside_wakes();
    t.v.always_ask_for_effect_of(
        pack_agent_dispatch::effects::RUN_ROWS,
        core_gate::judge::pack_holder(&pack_tasks::PACK).id,
    );
    let (mut t, [bea, rae]) = t.with_members(["Bea", "Rae"]);
    let timed = ReviewedCreateArgs {
        accept_after_ms: Some(HOUR),
        ..reviewed(given("mend the fence", &bea), &rae)
    };
    let task = t.create(None, &timed);
    t.hand_in(&bea, task, "the fence stands", Blocked);
    let due = waiting(&mut t, None, task).at.0 + HOUR;
    let (_, review) = t.get_reviewed(None, task);
    assert_eq!(review.accept_after_ms, Some(HOUR));
    assert!(t.wakes().is_empty());
    let before = due - t.v.now() - 1;
    t.v.tick_after(before);
    waiting(&mut t, None, task);
    t.v.tick_after(1);
    assert_fence_done(&mut t, task, &bea);
    assert_eq!(accepted(&mut t, task), [(None, Some(HOUR))]);
}

#[test]
fn with_no_time_named_an_unanswered_review_waits() {
    let mut t = Tasks::beside_wakes();
    t.v.always_ask_for_reversible_work_of(core_gate::judge::pack_holder(&pack_tasks::PACK).id);
    let (mut t, [bea, rae]) = t.with_members(["Bea", "Rae"]);
    for member in [&bea, &rae] {
        t.grant(member, pack_agent_dispatch::verbs::WAKE);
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
        t.refuses(None, verbs::CREATE, &bad, word);
    }
    let task = t.create(None, &asked);
    t.hand_in(&bea, task, "the fence stands", Blocked);
    assert!(t.wakes().is_empty());
    let held = t.asks_of(Some(&bea));
    assert_eq!(held.len(), 1);
    assert_eq!(t.asks_of(Some(&rae)), held);
    let open = t.v.open_asks();
    assert_eq!(open.len(), 1);
    assert_eq!((open[0].ask.id(), open[0].reached), (held[0], false));
    t.v.answer_the_one_open_ask_at(&bea.key, project());
    assert_eq!(t.wakes(), [(who(&rae), task)]);
    t.v.tick_after(1_000 * HOUR);
    t.v.ticks(9);
    assert_eq!(waiting(&mut t, None, task).reviewer, who(&rae));
    let (_, review) = t.get_reviewed(None, task);
    assert_eq!(review.accept_after_ms, None);
    t.moves_to(Some(&rae), verbs::ACCEPT, &of(task), Done);

    // The members leave the next one past their rung's wait (`checkin.rung_wait_ms`: a day, where a person stands on
    // the rung), and it climbs to the Owner.
    let later = t.create(None, &reviewed(given("paint the gate", &bea), &rae));
    t.hand_in(&bea, later, "one coat", Blocked);
    assert_eq!(t.wakes(), [(who(&rae), task)]);
    t.v.tick_after(24 * HOUR);
    t.v.ticks(9);
    t.v.answer_the_one_open_ask();
    assert_eq!(t.wakes(), [(who(&rae), task), (who(&rae), later)]);
}
