//! A task that names who accepts its result: the result is no outcome until that one accepts it, sends it back with
//! words or hands the review on, and what happens when they do not answer is said on the task.

mod laboratory;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use laboratory::*;
use pack_tasks::forms::*;
use pack_tasks::{kinds, verbs, words};
use proofs_host::LetIn;

/// The holder's result of the try it holds: the task waits.
fn finish(t: &mut Tasks, holder: &LetIn, task: Id, attempt: Option<Id>, text: &str) {
    let waits = Moved {
        task,
        state: TaskState::Blocked,
        attempt,
    };
    let finished = t.moved(Some(holder), verbs::FINISH, &result(task, attempt, text));
    assert_eq!(finished, waits);
}

/// The one it is given to accepts the task and hands in its result.
fn hand_in(t: &mut Tasks, holder: &LetIn, task: Id, text: &str) {
    let attempt = t.moved(Some(holder), verbs::ACCEPT, &of(task)).attempt;
    finish(t, holder, task, attempt, text);
}

/// The result that waits, read with its task: blocked on the reviewer, by a wait whose kind is a review, and with no
/// result of its own.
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

/// How the task's result was accepted: by whom, or by which rule.
fn accepted(t: &mut Tasks, task: Id) -> Vec<(Option<Id>, Option<u64>)> {
    let tries: TriesWire = t.call(None, verbs::TRIES, &of(task));
    let told = |one: &AcceptedSeen| (one.by, one.accept_after_ms);
    tries.accepted.iter().map(told).collect()
}

/// The holder and the reviewer read the result while it waits; a page tells the wait from a holder that is stuck; and
/// no row of a result stands, for a pack that hears one to take as the outcome.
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
    let task = t.create_reviewed(&reviewed(given("mend the fence", &bea), &rae));
    hand_in(&mut t, &bea, task, "the fence stands");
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
    let no_result = |rows: Vec<_>| {
        rows.iter()
            .all(|(key, _): &(core_pack_api::rows::store::RowKey, _)| key.table != kinds::RESULT)
    };
    assert!(no_result(t.stored()));

    // However often the machine looks again.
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

/// The words stand where a start reads what an earlier try left: with the result they were said of, by whom. The one
/// who took a task keeps it, as one it was given to does.
#[test]
fn a_result_sent_back_with_words_shows_them_at_the_next_try_and_waits_again() {
    let mut t = Tasks::beside_wakes();
    t.v.never_ask_for_reversible_work();
    let (bea, rae) = (t.member("Bea"), t.member("Rae"));
    let (b, r) = (Some(&bea), Some(&rae));
    let task = t.create_reviewed(&reviewed(given("mend the fence", &bea), &rae));
    hand_in(&mut t, &bea, task, "the fence stands");
    let first = waiting(&mut t, r, task);
    assert_eq!(
        t.no(r, verbs::REDO, &note(task, "  ")),
        words::INPUT_UNREADABLE
    );
    let back = note(task, "the gate post is loose");
    assert_eq!(t.no(None, verbs::REDO, &back), words::NOT_ASKED);
    assert_eq!(t.moved(r, verbs::REDO, &back).state, TaskState::Assigned);

    let second = t.moved(b, verbs::ACCEPT, &of(task)).attempt;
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
    let attempt = t.moved(b, verbs::TAKE, &of(taken)).attempt;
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
    let task = t.create_reviewed(&reviewed(given("mend the fence", &bea), &rae));
    hand_in(&mut t, &bea, task, "the fence stands");
    assert_eq!(t.wakes(), [(who(&rae), task)]);
    let to = |to: Id| AssignArgs { task, to };
    let hands_on = |t: &mut Tasks, by, on| t.no(Some(by), verbs::REASSIGN, &to(on));
    assert_eq!(hands_on(&mut t, &sol, who(&sol)), words::NOT_OWNER);
    assert_eq!(hands_on(&mut t, &rae, who(&rae)), words::INPUT_UNREADABLE);
    assert_eq!(hands_on(&mut t, &rae, who(&bea)), words::INPUT_UNREADABLE);
    assert_eq!(
        hands_on(&mut t, &rae, id("a stranger")),
        words::NOT_ON_ROSTER
    );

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

/// The Owner named her on both tasks. The first he gave her; the second she took, so nobody gave it to her with that
/// name on it, and he accepts it himself: also after he sent one of its results back, which gives it to her anew. No
/// installed pack keeps wakes here: a result waits all the same.
#[test]
fn the_holder_accepts_its_own_result_only_when_the_giver_named_it_reviewer() {
    let mut t = Tasks::open();
    let bea = t.member("Bea");
    let owner: Id = t.v.owner_person().into();
    let b = Some(&bea);
    let hers = t.create_reviewed(&reviewed(given("mend the fence", &bea), &bea));
    hand_in(&mut t, &bea, hers, "the fence stands");
    assert_eq!(t.moved(b, verbs::ACCEPT, &of(hers)).state, TaskState::Done);

    let taken = t.create_reviewed(&reviewed(open("paint the gate"), &bea));
    let attempt = t.moved(b, verbs::TAKE, &of(taken)).attempt;
    finish(&mut t, &bea, taken, attempt, "one coat");
    assert_eq!(waiting(&mut t, b, taken).reviewer, owner);
    assert_eq!(t.no(b, verbs::ACCEPT, &of(taken)), words::NOT_ASKED);
    t.moved(None, verbs::REDO, &note(taken, "it wants two coats"));
    hand_in(&mut t, &bea, taken, "two coats");
    assert_eq!(waiting(&mut t, b, taken).reviewer, owner);
    assert_eq!(t.no(b, verbs::ACCEPT, &of(taken)), words::NOT_ASKED);
    assert_eq!(
        t.moved(None, verbs::ACCEPT, &of(taken)).state,
        TaskState::Done
    );
}

/// In a vault as made, with no mode row, a report that puts a result to a reviewer wakes that reviewer once and
/// opens no ask.
#[test]
fn in_a_vault_as_made_a_report_that_puts_a_result_to_a_reviewer_wakes_it_and_opens_no_ask() {
    let mut t = Tasks::beside_wakes();
    let (bea, rae) = (t.member("Bea"), t.member("Rae"));
    let task = t.create_reviewed(&reviewed(given("mend the fence", &bea), &rae));
    let ask_table = Name::new("checkin.ask");
    let asks_before =
        t.v.rows_and_reopen()
            .into_iter()
            .filter(|(key, _)| key.table == ask_table)
            .count();

    hand_in(&mut t, &bea, task, "the fence stands");
    assert_eq!(t.wakes(), [(who(&rae), task)]);
    assert_eq!(t.wakes(), [(who(&rae), task)]);
    assert!(t.asks_of(None).is_empty());
    assert!(t.asks_of(Some(&bea)).is_empty());
    assert!(t.asks_of(Some(&rae)).is_empty());
    let asks_after =
        t.v.rows_and_reopen()
            .into_iter()
            .filter(|(key, _)| key.table == ask_table)
            .count();
    assert_eq!(asks_after, asks_before, "waking the reviewer opens no ask");
    let done = t.moved(Some(&rae), verbs::ACCEPT, &of(task));
    assert_eq!(done.state, TaskState::Done);
}

/// Under an Owner's row that holds the wake, it is asked of the members who hold the power before the Owner, and none
/// of them answers either: the time does not wait for it.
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

/// Under an Owner's row that asks for the pack's reversible work, the held wake is not lost. It is asked of the
/// members who hold the power first, and one yes of theirs runs it; left to them past their rung's wait, it climbs
/// to the Owner, and his yes runs it alone. A time is the reviewer's, so one with no reviewer is refused, as one of
/// nothing is, and as a reviewer who is no person of the vault.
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
