//! The sentences of the pack's gate, one test each, named as the sentence: a real, rooted vault on disk, through
//! the base host and the real Gate, by install, call and tick.

use super::harness::{HOUR_MS, Tasks, hanging, hex, yes_or_no};
use core_pack_api::base::fingerprint::Id;
use core_gate::types::CallAnswer;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use pack_tasks::forms::{AnswerArgs, Answered, AskArgs, Asked, AssignArgs, CreateArgs, DefaultBranch, Fact, FactRow, FinishArgs, Outcome, ReportRow, ResultRow, Settled, TaskRef, TaskState};
use pack_tasks::{keys, kinds, verbs, words};

/// Sentence 1, PASSED IN PART. The try of a person is the pack's own Accepted fact here: the core's declared work is
/// run by the core alone (its entry is `Callers::CoreOnly`, with tries and a back-off), so it cannot carry a try a
/// PERSON holds (need G4). "The try is closed in the commit of the result" is therefore true by this pack's own
/// rule (a try is closed BECAUSE a result names it) and is not counted as passed.
#[test]
fn create_assign_accept_by_a_person_and_finish_get_reads_done_the_result_names_its_try_and_the_try_is_closed_with_the_result() {
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(super::harness::project()));
    let task = tasks.create(None, &CreateArgs::line("order the seed potatoes"));
    assert_eq!(tasks.get(None, task).state, TaskState::Open);
    assert_eq!(tasks.moved(None, verbs::ASSIGN, &AssignArgs { task, to: bea.id }).state, TaskState::Assigned);
    let accepted = tasks.moved(Some(&bea), verbs::ACCEPT, &TaskRef { task });
    let attempt = accepted.attempt.expect("an accept answers its try");
    let taken = tasks.get(None, task);
    assert_eq!((taken.state, taken.holder, taken.attempt), (TaskState::Taken, Some(bea.id), Some(attempt)));
    let finished = tasks.moved(Some(&bea), verbs::FINISH, &FinishArgs { task, attempt: Some(attempt), result: "ordered: forty kilos, delivery in March".into(), behind: None, judged: None });
    assert_eq!(finished.state, TaskState::Done);
    let done = tasks.get(None, task);
    let result = done.result.clone().expect("a done task reads its result");
    assert_eq!((done.state, result.outcome, result.attempt, result.by), (TaskState::Done, Outcome::Done, Some(attempt), bea.id), "get reads done and the result names its try");
    assert_eq!((done.holder, done.attempt), (None, None), "the try is closed by the result: nobody holds the task");
    let again = tasks.refused(Some(&bea), verbs::FINISH, &FinishArgs { task, attempt: Some(attempt), result: "again".into(), behind: None, judged: None });
    assert_eq!(again.word, words::NOT_HOLDER, "the closed try finishes nothing more: {}", again.why);
    // The STORED rows, not this pack's own read of them: one result, which names the try; the try is the Accepted
    // fact Bea's accept wrote; and no other row closes it (no give-back): what closes the try is the result's row.
    let stored = tasks.stored();
    let results: Vec<ResultRow> = hanging(&stored, &kinds::RESULT, task);
    assert_eq!(results.iter().map(|row| (row.attempt, row.by, row.outcome)).collect::<Vec<_>>(), [(Some(attempt), bea.id, Outcome::Done)], "one stored result, and it names its try");
    let tries: Vec<(Id, Id)> = hanging::<FactRow>(&stored, &kinds::FACT, task).into_iter().filter_map(|row| if let Fact::Accepted { by, attempt, .. } = row.fact { Some((by, attempt)) } else { None }).collect();
    assert_eq!(tries, [(bea.id, attempt)], "the try the result names is the one stored Accepted fact");
    assert!(hanging::<ReportRow>(&stored, &kinds::REPORT, task).is_empty(), "nothing but the result closes the try");
}

/// Sentence 2.
#[test]
fn two_members_take_one_open_task_one_holds_it_and_the_other_is_refused_and_told_who_holds_it() {
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let task = tasks.create(None, &CreateArgs { open_to_take: Some(true), ..CreateArgs::line("water the seedlings") });
    assert_eq!(tasks.moved(Some(&bea), verbs::TAKE, &TaskRef { task }).state, TaskState::Taken);
    let second = tasks.refused(Some(&cal), verbs::TAKE, &TaskRef { task });
    assert_eq!(second.word, words::NOT_HOLDER);
    assert!(second.why.contains(&hex(bea.id)), "the refusal says who holds it: {}", second.why);
    assert_eq!(tasks.get(None, task).holder, Some(bea.id), "one holds it");
}

/// `tasks.tries` reads every try of a task and how each ended: the first taker's with the reason of the give-back,
/// the second taker's open, and then with its result.
#[test]
fn the_tries_of_a_task_read_back_each_with_who_held_it_and_how_it_ended() {
    use pack_tasks::forms::{NoteArgs, TriesSeen, TryEnd};
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let task = tasks.create(None, &CreateArgs { open_to_take: Some(true), ..CreateArgs::line("turn the compost") });
    let first = tasks.moved(Some(&bea), verbs::TAKE, &TaskRef { task });
    tasks.moved(Some(&bea), verbs::GIVE_BACK, &NoteArgs { task, text: "no time this week".into(), attempt: None });
    let second = tasks.moved(Some(&cal), verbs::TAKE, &TaskRef { task });
    let ends = |seen: &TriesSeen| seen.tries.iter().map(|one| (Some(one.attempt), one.number, one.by, one.ended.as_ref().map(|end| (end.how, end.text.clone())))).collect::<Vec<_>>();
    let open: TriesSeen = tasks.done(None, verbs::TRIES, &TaskRef { task });
    assert_eq!(ends(&open), vec![(first.attempt, 1, bea.id, Some((TryEnd::GivenBack, "no time this week".to_string()))), (second.attempt, 2, cal.id, None)]);
    // Who made it and when (the add of the table's views): its maker, no taker, and not after the first take.
    assert!(open.made_by.is_some_and(|by| by != bea.id && by != cal.id) && open.made_at.is_some_and(|at| at <= open.tries[0].at), "the add: {:?} at {:?}", open.made_by, open.made_at);
    tasks.moved(Some(&cal), verbs::FINISH, &FinishArgs { task, attempt: None, result: "turned".into(), behind: None, judged: None });
    let done: TriesSeen = tasks.done(Some(&bea), verbs::TRIES, &TaskRef { task });
    assert_eq!((done.state, ends(&done)[1].3.clone()), (TaskState::Done, Some((TryEnd::Done, "turned".to_string()))));
}

/// TEAM-05 of the team's batch read: a hand-back ends only the try it was written for. Bea takes the task (try 1);
/// the owner, out of touch with her first session, reassigns it to her and her second session accepts (try 2). The
/// hand-back the first session wrote for try 1 naming no try comes only now: it ends nothing, nor does one that names
/// try 1, and try 2 stands open and held. One that names try 2 gives it back. A taker who closed each of her earlier
/// tries herself still gives back with no try named.
#[test]
fn a_late_hand_back_of_an_earlier_try_does_not_end_the_next_try_under_the_same_key() {
    use pack_tasks::forms::{NoteArgs, TriesSeen};
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let task = tasks.create(None, &CreateArgs { open_to_take: Some(true), ..CreateArgs::line("turn the compost") });
    let first = tasks.moved(Some(&bea), verbs::TAKE, &TaskRef { task }).attempt.expect("the take answers its try");
    tasks.moved(None, verbs::REASSIGN, &AssignArgs { task, to: bea.id });
    let second = tasks.moved(Some(&bea), verbs::ACCEPT, &TaskRef { task }).attempt.expect("the accept answers its try");
    assert_ne!(first, second, "the accept after the reassign is a try of its own: the checks below can fail");
    let late = tasks.refused(Some(&bea), verbs::GIVE_BACK, &NoteArgs::new(task, "abandon first experiment"));
    assert_eq!(late.word, words::CLOSED_TRY, "a hand-back that names no try, after the owner set her try aside, ends nothing: {}", late.why);
    assert!(late.why.contains("attempt"), "the refusal says to name the try: {}", late.why);
    let named_first = tasks.refused(Some(&bea), verbs::GIVE_BACK, &NoteArgs { attempt: Some(first), ..NoteArgs::new(task, "abandon first experiment") });
    assert_eq!(named_first.word, words::CLOSED_TRY, "a hand-back that names the closed try ends nothing: {}", named_first.why);
    let held = tasks.get(None, task);
    assert_eq!((held.state, held.holder, held.attempt), (TaskState::Taken, Some(bea.id), Some(second)), "try 2 stands");
    let tries: TriesSeen = tasks.done(None, verbs::TRIES, &TaskRef { task });
    assert_eq!(tries.tries.iter().map(|one| (one.attempt, one.ended.is_some())).collect::<Vec<_>>(), vec![(first, true), (second, false)], "try 2 has not ended");
    let back = tasks.moved(Some(&bea), verbs::GIVE_BACK, &NoteArgs { attempt: Some(second), ..NoteArgs::new(task, "the second try is over") });
    assert_eq!((back.attempt, back.state), (Some(second), TaskState::Assigned), "a hand-back that names the try that stands gives it back");
    // Cal takes and gives back twice with no try named: each earlier try he closed himself.
    let other = tasks.create(None, &CreateArgs { open_to_take: Some(true), ..CreateArgs::line("sift the compost") });
    for round in ["first", "second"] {
        tasks.moved(Some(&cal), verbs::TAKE, &TaskRef { task: other });
        assert_eq!(tasks.moved(Some(&cal), verbs::GIVE_BACK, &NoteArgs::new(other, round)).state, TaskState::Open, "his {round} hand-back with no try named");
    }
}

/// The declared undo of `tasks.take` is `tasks.give_back`: a take that is given back is spent, the task reads
/// open again, and another member takes it; the first taker holds nothing of it any more.
#[test]
fn a_take_that_is_given_back_opens_the_task_again_and_another_member_takes_it() {
    use pack_tasks::forms::NoteArgs;
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let task = tasks.create(None, &CreateArgs { open_to_take: Some(true), ..CreateArgs::line("turn the compost") });
    tasks.moved(Some(&bea), verbs::TAKE, &TaskRef { task });
    assert_eq!(tasks.refused(Some(&cal), verbs::TAKE, &TaskRef { task }).word, words::NOT_HOLDER, "while it is held nobody else takes it: the take below can fail");
    assert_eq!(tasks.moved(Some(&bea), verbs::GIVE_BACK, &NoteArgs { task, text: "no time this week".into(), attempt: None }).state, TaskState::Open, "the give-back answers the state the task then reads as");
    let open = tasks.get(None, task);
    assert_eq!((open.state, open.assignee, open.holder), (TaskState::Open, None, None), "given back: open for another taker");
    assert_eq!(tasks.moved(Some(&cal), verbs::TAKE, &TaskRef { task }).state, TaskState::Taken);
    let taken = tasks.get(None, task);
    assert_eq!((taken.state, taken.assignee, taken.holder, taken.fork), (TaskState::Taken, Some(cal.id), Some(cal.id), None), "the spent take is no rival of the new one");
    let refusal = tasks.refused(Some(&bea), verbs::FINISH, &FinishArgs { task, attempt: None, result: "turned".into(), behind: None, judged: None });
    assert_eq!(refusal.word, words::NOT_HOLDER, "the one who gave it back holds nothing of it: {}", refusal.why);
}

/// Sentence 3.
#[test]
fn an_ask_to_two_people_under_first_settles_once_at_the_first_answer_a_later_word_is_kept_and_changes_nothing_and_after_a_reopen_and_a_tick_past_until_there_is_still_one_settlement() {
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let ask = tasks.ask_first(None, "shall the beds be dug this week?", &[bea.id, cal.id]);
    let first: Answered = tasks.done(Some(&bea), verbs::ANSWER, &AnswerArgs { ask, option: "yes".into(), evidence: Vec::new(), text: None });
    assert_eq!((first.state, first.counted), (TaskState::Settled, true), "the first answer settles it");
    let later: Answered = tasks.done(Some(&cal), verbs::ANSWER, &AnswerArgs { ask, option: "no".into(), evidence: Vec::new(), text: None });
    assert_eq!((later.state, later.counted), (TaskState::Settled, false), "a later word is kept and not counted");
    let decided = Some(Settled::Decided { option: "yes".into() });
    let seen = tasks.get(None, ask).ask.expect("an ask reads its form and words");
    assert_eq!((seen.settlement.clone(), seen.words.len()), (decided.clone(), 2), "the later word is kept and changes nothing");
    // The one stored settlement row, byte for byte: a count of rows at its one key could never read two.
    let written = tasks.settlement_bytes(ask);
    assert_eq!(written.len(), 1);
    tasks.vault.close();
    tasks.vault.reopen();
    tasks.vault.tick_after(2 * HOUR_MS);
    tasks.vault.ticks(2);
    assert_eq!((tasks.settlement_bytes(ask), tasks.get(None, ask).ask.expect("the ask").settlement), (written, decided), "past until, after a reopen, still the one settlement as it was written");
}

/// Sentence 4.
#[test]
fn an_ask_nobody_answers_settles_once_by_the_askers_default_at_the_first_tick_past_until_also_when_the_vault_was_closed_at_that_moment_and_a_second_tick_writes_nothing() {
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(super::harness::project()));
    let ask = tasks.ask_first(None, "shall the beds be dug this week?", &[bea.id]);
    assert_eq!((tasks.get(None, ask).state, tasks.settlements(ask)), (TaskState::Asked, 0));
    // The vault is closed when "until" passes.
    tasks.vault.close();
    tasks.vault.reopen();
    tasks.vault.tick_after(2 * HOUR_MS);
    let by_default = Some(Settled::ByDefault { branch: DefaultBranch::Hold });
    let seen = tasks.get(None, ask);
    assert_eq!((seen.state, seen.ask.expect("the ask").settlement, tasks.settlements(ask)), (TaskState::Settled, by_default.clone(), 1), "the first tick past until settles it by the asker's default");
    let rows_before = tasks.pack_rows();
    tasks.vault.tick_after(HOUR_MS);
    let rows_after = tasks.pack_rows();
    assert_eq!((tasks.settlements(ask), rows_before), (1, rows_after), "a second tick writes nothing");
}

/// Sentence 5, for `tasks.list`, `tasks.tree` and `tasks.get`. The rows given to `board.section` are read by the
/// same walk (`tasks_here`) through the entry's own view; that entry is reached only through the board's port.
#[test]
fn a_reader_with_no_grant_at_the_project_sees_neither_the_task_nor_its_ask_in_list_or_tree() {
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(super::harness::project()));
    let dan = tasks.member("Dan", Some(super::harness::elsewhere()));
    let eve = tasks.member("Eve", None);
    let task = tasks.create(None, &CreateArgs::line("prune the old apple tree"));
    let ask = tasks.ask_first(None, "may the big branch come down?", &[bea.id]);
    let shown: Vec<_> = tasks.list(Some(&bea)).tasks.into_iter().map(|(_, seen)| seen.task).collect();
    assert!(shown.contains(&task) && shown.contains(&ask), "a member of the project is shown both: the check below can fail");
    // In the same place without the power: refused before the body runs.
    for reader in [&dan, &eve] {
        for verb in [verbs::LIST, verbs::TREE] {
            let refusal = proofs_host::refused(tasks.answer(Some(reader), verb.clone(), &pack_tasks::forms::ListArgs::default(), super::harness::project()));
            assert_eq!(refusal.word, core_grant::words::MISSING_POWER, "{verb} at the project by one with no Grant there");
        }
    }
    // In another place with the power: nothing of the project is given.
    let there: pack_tasks::forms::TasksSeen = tasks.vault.done_by(Some(dan.key), verbs::LIST, &pack_tasks::forms::ListArgs::default(), super::harness::elsewhere());
    let tree: pack_tasks::forms::TasksSeen = tasks.vault.done_by(Some(dan.key), verbs::TREE, &pack_tasks::forms::TreeArgs::default(), super::harness::elsewhere());
    assert!(there.tasks.is_empty() && tree.tasks.is_empty(), "the list and the tree of another place hold no task of the project");
    for id in [task, ask] {
        let refusal = proofs_host::refused(tasks.answer(Some(&dan), verbs::GET, &TaskRef { task: id }, super::harness::elsewhere()));
        assert_eq!(refusal.word, words::NO_SUCH_TASK, "a task out of reach answers as one that is not there");
    }
}

/// Sentence 7, the half one machine can make: a second, different assignment is refused before it commits, and
/// the refusal names the task and both people. Two Assigned facts that meet from two machines are the fold's.
#[test]
fn a_second_assignment_to_a_different_person_is_refused_and_the_refusal_names_the_task_and_both_assignees() {
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let task = tasks.create(None, &CreateArgs::line("mend the gate"));
    tasks.moved(None, verbs::ASSIGN, &AssignArgs { task, to: bea.id });
    let refusal = tasks.refused(None, verbs::ASSIGN, &AssignArgs { task, to: cal.id });
    assert_eq!(refusal.word, words::ASSIGNMENT_FORK);
    for named in [task, bea.id, cal.id] {
        assert!(refusal.why.contains(&hex(named)), "the refusal names the task and both assignees: {}", refusal.why);
    }
    assert_eq!(tasks.get(None, task).assignee, Some(bea.id), "the first assignment stands");
}

/// Sentence 8.
#[test]
fn with_the_key_at_its_default_an_ask_whose_text_asks_for_a_password_is_refused_and_names_the_key_a_member_cannot_switch_the_key_and_the_owner_can() {
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(super::harness::project()));
    let spec = yes_or_no("what is the password of the seed shop's account?", &[bea.id], Some(Moment(tasks.vault.now() + HOUR_MS)));
    let args = AskArgs { task: None, spec };
    let refusal = tasks.refused(None, verbs::ASK, &args);
    assert_eq!(refusal.word, words::ASK_NAMES_A_SECRET);
    assert!(refusal.why.contains(keys::ASK_SECRET_LABEL_GUARD.as_str()), "the refusal names the key that would let it through: {}", refusal.why);
    // The member is given the power to set Settings at the vault, so that what stops her below is the key's risky
    // mark and nothing else: she changes a normal key of this pack, and not the risky one.
    tasks.vault.give(Holder::person(bea.id), None, &[Name::new("setting.set")], core_grant::Reach::Vault);
    let normal = tasks.vault.set_signed(Some(bea.key), keys::OPEN_TO_TAKE, Value::Bool(true));
    let taken_up = matches!(normal, CallAnswer::Done { .. } | CallAnswer::Held { .. });
    assert!(taken_up, "a member with the power may change a normal key: {normal:?}");
    let risky = tasks.vault.set(Some(bea.key), keys::ASK_SECRET_LABEL_GUARD, Value::Bool(false));
    let by_member = proofs_host::refused(risky);
    assert_eq!(by_member.word.as_str(), "setting.risky_needs_owner", "the refusal is the risky mark's, not a missing power: {}", by_member.why);
    assert!(by_member.why.contains(keys::ASK_SECRET_LABEL_GUARD.as_str()), "{}", by_member.why);
    assert_eq!(tasks.refused(None, verbs::ASK, &args).word, words::ASK_NAMES_A_SECRET, "the member's try changed nothing");
    let changes_before = tasks.changes_naming(keys::ASK_SECRET_LABEL_GUARD.as_str());
    match tasks.vault.set(None, keys::ASK_SECRET_LABEL_GUARD, Value::Bool(false)) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(tasks.vault.confirm_the_one_open_ask()),
        other => panic!("the Owner changes the risky Setting: {other:?}"),
    }
    let asked: Asked = tasks.done(None, verbs::ASK, &args);
    assert_eq!(asked.state, TaskState::Asked, "with the guard switched off by the Owner the ask goes through");
    assert_eq!(tasks.changes_naming(keys::ASK_SECRET_LABEL_GUARD.as_str()), changes_before + 1, "the Owner's switch leaves one row in the list of changes");
}

/// Sentence 6, the rows that hang on a task: Memory's delete of a task takes its facts, results and reports, and of
/// an ask its answers and its settlement. The children are the next test's.
#[test]
fn memorys_delete_of_a_task_removes_its_facts_results_and_reports_and_of_an_ask_its_answers_and_settlement() {
    use core_gate::core_body::part_a::memory as memory_verbs;
    use core_pack_api::ActInput;
    let mut tasks = Tasks::open();
    let bea = tasks.member("Bea", Some(super::harness::project()));
    let task = tasks.create(None, &CreateArgs { assignee: Some(bea.id), ..CreateArgs::line("lift the dahlias") });
    tasks.moved(Some(&bea), verbs::ACCEPT, &TaskRef { task });
    tasks.moved(Some(&bea), verbs::REPORT, &pack_tasks::forms::ReportArgs { task, text: "half are up".into(), blocked_on: Vec::new() });
    tasks.moved(Some(&bea), verbs::FINISH, &FinishArgs { task, attempt: None, result: "all in the shed".into(), behind: None, judged: None });
    let ask = tasks.ask_first(None, "store them dry?", &[bea.id]);
    let _: Answered = tasks.done(Some(&bea), verbs::ANSWER, &AnswerArgs { ask, option: "yes".into(), evidence: Vec::new(), text: None });
    let hanging = |tasks: &mut Tasks, on: pack_tasks::forms::TaskRef| -> Vec<String> {
        let mut tables: Vec<String> = tasks.stored().into_iter().filter(|(key, _)| key.table.as_str().starts_with("tasks.") && key.key.starts_with(&on.task.to_stored())).map(|(key, _)| key.table.to_string()).collect();
        tables.sort();
        tables.dedup();
        tables
    };
    assert_eq!(hanging(&mut tasks, TaskRef { task }), ["tasks.fact", "tasks.report", "tasks.result"], "the rows the delete must take are there");
    assert_eq!(hanging(&mut tasks, TaskRef { task: ask }), ["tasks.answer", "tasks.fact", "tasks.settlement"]);
    for row in [task, ask] {
        let key = super::harness::task_row(row);
        let frame = ActInput { place: Some(super::harness::project()), args: postcard::to_allocvec(&key).expect("plain data"), ..ActInput::default() };
        let answer = tasks.vault.owner_frame(memory_verbs::DELETE, frame, super::harness::project());
        tasks.vault.done_or_confirmed(answer, &memory_verbs::DELETE);
        tasks.vault.ticks(4);
        assert_eq!(hanging(&mut tasks, TaskRef { task: row }), Vec::<String>::new(), "nothing of the pack hangs on the deleted row");
        assert_eq!(tasks.refused(None, verbs::GET, &TaskRef { task: row }).word, words::NO_SUCH_TASK);
    }
}

/// Sentence 6, the children: a task names its parent in a declared field, so Memory's delete and erase through the
/// base host take the person's pick. A leaf goes at once with no pick and no reason asked (the owner's S36); a
/// parent asked with no pick is refused with the core's word and stands; with `promote` the children stand under the
/// deleted one's parent, or at the top, as `tasks.get` names them; with `cascade` the whole subtree goes.
#[test]
fn a_leaf_task_goes_at_once_a_parent_needs_the_pick_promote_hands_its_children_up_and_cascade_takes_the_subtree() {
    use core_gate::core_body::part_a::memory as memory_verbs;
    use core_pack_api::{ActInput, ChildPick};
    use pack_tasks::forms::Role;
    let mut tasks = Tasks::open();
    let place = super::harness::project();
    let at = |args: Vec<u8>| ActInput { place: Some(super::harness::project()), args, ..ActInput::default() };
    let plain = |row: Id| at(postcard::to_allocvec(&super::harness::task_row(row)).expect("plain data"));
    let picked = |row: Id, pick: ChildPick| at(postcard::to_allocvec(&(super::harness::task_row(row), Some(pick))).expect("plain data"));
    let under = |tasks: &mut Tasks, line: &str, role: Role, parent: Option<Id>| tasks.create(None, &CreateArgs { role, parent, ..CreateArgs::line(line) });
    let bea = tasks.member("Bea", Some(super::harness::project()));
    let gone = |tasks: &mut Tasks, row: Id| tasks.refused(None, verbs::GET, &TaskRef { task: row }).word == words::NO_SUCH_TASK;
    for (plain_verb, picked_verb) in [(memory_verbs::DELETE, memory_verbs::DELETE_PICKED), (memory_verbs::ERASE, memory_verbs::ERASE_PICKED)] {
        let act = |tasks: &mut Tasks, verb: &Name, frame: ActInput| {
            let answer = tasks.vault.owner_frame(verb.clone(), frame, place.clone());
            if *verb == memory_verbs::DELETE || *verb == memory_verbs::DELETE_PICKED {
                assert!(matches!(answer, CallAnswer::Done { .. }), "a delete is one act, done at once: {answer:?}");
            } else {
                // An erase is held for the Owner's own confirm of the erase, which asks no pick and no reason.
                tasks.vault.done_or_confirmed(answer, verb);
            }
            tasks.vault.ticks(4);
        };
        // A goal, two milestones under it, two tasks under the first, an ask under one of them: the shapes the
        // pack's own tree admits, kept so by each move below.
        let top = under(&mut tasks, "the garden", Role::Goal, None);
        let middle = under(&mut tasks, "the beds", Role::Milestone, Some(top));
        let side = under(&mut tasks, "the hedge", Role::Milestone, Some(top));
        let low = under(&mut tasks, "lift the dahlias", Role::Task, Some(middle));
        let leaf = under(&mut tasks, "set the stakes", Role::Task, Some(middle));
        let lowest = tasks.done::<_, Asked>(None, verbs::ASK, &AskArgs { task: Some(low), spec: yes_or_no("store them dry?", &[bea.id], None) }).ask;
        act(&mut tasks, &plain_verb, plain(leaf));
        assert!(gone(&mut tasks, leaf), "{plain_verb}: a leaf goes with no pick");
        let word = match tasks.vault.owner_frame(plain_verb.clone(), plain(middle), place.clone()) {
            CallAnswer::Refused { refusal, .. } => refusal.word.as_str().to_string(),
            // An erase is held for the Owner's confirm first; the pick is judged when the confirmed erase runs.
            CallAnswer::Held { held, .. } => {
                tasks.vault.answer_the_ask_of(held);
                let (_, refusals) = tasks.vault.ticks_and_refusals(8);
                let [refusal] = refusals.as_slice() else { panic!("{plain_verb}: the confirmed erase is refused once: {refusals:?}") };
                refusal.word.as_str().to_string()
            }
            other => panic!("{plain_verb}: a parent asked with no pick is refused: {other:?}"),
        };
        assert_eq!(word, "memory.children_need_a_pick", "{plain_verb}: a parent asked with no pick is refused with the core's word");
        assert_eq!(tasks.get(None, middle).parent, Some(top), "{plain_verb}: the refused parent stands");
        assert_eq!(tasks.get(None, low).parent, Some(middle), "{plain_verb}: and its child under it");
        assert_eq!(tasks.get(None, lowest).parent, Some(low), "{plain_verb}: and the subtree below");
        act(&mut tasks, &picked_verb, picked(low, ChildPick::Promote));
        assert!(gone(&mut tasks, low), "{picked_verb}: the picked task goes");
        assert_eq!(tasks.get(None, lowest).parent, Some(middle), "{picked_verb}: its child stands under its parent");
        act(&mut tasks, &picked_verb, picked(middle, ChildPick::Cascade));
        assert!(gone(&mut tasks, middle) && gone(&mut tasks, lowest), "{picked_verb}: a cascade takes the subtree");
        assert_eq!(tasks.get(None, side).parent, Some(top), "{picked_verb}: a cascade takes nothing beside it");
        act(&mut tasks, &picked_verb, picked(top, ChildPick::Promote));
        assert!(gone(&mut tasks, top));
        assert_eq!(tasks.get(None, side).parent, None, "{picked_verb}: the child of a task at the top stands at the top");
    }
}

/// Sentence 7, the half two machines make: the owner assigns one task to two different people on two machines
/// that have not met; when they meet, both Assigned facts stand, the task reads as closed with both named, and
/// the refusal of a move names the task and both.
#[test]
fn two_assigned_facts_that_name_different_people_close_the_task_and_the_refusal_names_the_task_and_both_assignees() {
    let mut tasks = Tasks::open();
    let here = super::harness::project;
    let (bea, cal, dan) = (tasks.member("Bea", Some(here())), tasks.member("Cal", Some(here())), tasks.member("Dan", Some(here())));
    // Bea makes the task, so she is its owner and may assign it on either machine with her own key.
    let task = tasks.create(Some(&bea), &CreateArgs::line("paint the hives"));
    let mut second = tasks.vault.pair_a_second_machine();
    tasks.vault.give_a_full_copy(&mut second);
    second.reopen();
    let _: pack_tasks::forms::Moved = tasks.done(Some(&bea), verbs::ASSIGN, &AssignArgs { task, to: cal.id });
    let _: pack_tasks::forms::Moved = second.done_by(Some(bea.key), verbs::ASSIGN, &AssignArgs { task, to: dan.id }, here());
    tasks.vault.exchange_with(&mut second);
    let seen = tasks.get(Some(&bea), task);
    let fork = seen.fork.expect("two Assigned facts that name different people");
    assert_eq!((seen.state, seen.assignee, std::collections::BTreeSet::from([fork.0, fork.1])), (TaskState::Forked, None, std::collections::BTreeSet::from([cal.id, dan.id])), "the task is closed and nobody is picked");
    for (who, verb) in [(&cal, verbs::ACCEPT), (&dan, verbs::ACCEPT)] {
        let refusal = tasks.refused(Some(who), verb, &TaskRef { task });
        assert_eq!(refusal.word, words::ASSIGNMENT_FORK);
        for named in [task, cal.id, dan.id] {
            assert!(refusal.why.contains(&hex(named)), "the refusal names the task and both assignees: {}", refusal.why);
        }
    }
    // The owner resolves the fork: `tasks.reassign` writes on it, in the place of the forked facts.
    assert_eq!(tasks.moved(Some(&bea), verbs::REASSIGN, &AssignArgs { task, to: dan.id }).state, TaskState::Assigned);
    let seen = tasks.get(Some(&bea), task);
    assert_eq!((seen.state, seen.assignee, seen.fork), (TaskState::Assigned, Some(dan.id), None), "the owner's word stands in place of the fork");
    assert_eq!(tasks.moved(Some(&dan), verbs::ACCEPT, &TaskRef { task }).state, TaskState::Taken, "and the one named goes on");
}

/// Sentence 5, for the rows given to `board.section`, against the board pack itself: its `board.frame.build`, with
/// this pack named as the filler, calls this pack's entry through the port at the project, for a reader who is NAMED
/// on both rows, so that this pack's own cuts (the call's place, "the reader's own tasks") pass both and only the
/// Gate's view can hide them. The reader holds the board's power to peek at a frame, GIVEN BY HAND, and no Grant that
/// reads at the project: `board.frame.peek` is the build's own assembly with nothing kept (a kept frame is a write,
/// which the Gate holds for the Owner's word when its writer has no role at the place), and his frame holds no line,
/// no count and no word of the task or its ask. The control is the same reader once he is a member of the project:
/// the same peek shows him both rows. The member who owns both rows is shown them by `board.frame.build`.
#[test]
fn a_reader_with_no_grant_at_the_project_is_given_no_row_of_the_task_or_its_ask_by_the_boards_section() {
    use core_pack_api::base::fingerprint::Purpose;
    use core_pack_api::decls::grant::roles;
    use pack_context_board::forms::{BuildArgs, Frame, LayoutEdit, LayoutEdits, LayoutStaged, Part, WhoFilter};
    use pack_context_board::verbs::{FRAME_BUILD, FRAME_PEEK, LAYOUT_SET};
    let here = super::harness::project;
    let mut tasks = Tasks::open_with_the_board();
    let bea = tasks.member("Bea", Some(here()));
    let dan = tasks.member("Dan", None);
    tasks.vault.give(Holder::person(dan.id), None, &[FRAME_PEEK], core_grant::Reach::Vault);
    let task = tasks.create(Some(&bea), &CreateArgs { assignee: Some(dan.id), ..CreateArgs::line("prune the old apple tree") });
    let ask = tasks.ask_first(Some(&bea), "may the big branch come down?", &[bea.id, dan.id]);
    let step = |name: &str, part: Part| {
        let of = |words: &[&[u8]]| Id::of(Purpose::new("tasks.tests"), words);
        BuildArgs { run: of(&[b"run"]), step: of(&[b"step", name.as_bytes()]), turn: None, part, message: (part == Part::Query).then(|| "apple".to_string()), budget_tokens: None, base: None, filler: Some(pack_tasks::PACK) }
    };
    let both = [super::harness::task_row(task), super::harness::task_row(ask)];
    let ours = |frame: &Frame| frame.sections.iter().filter(|section| section.key == pack_tasks::PACK.as_str()).cloned().collect::<Vec<_>>();
    let rows_of = |frame: &Frame| both.iter().filter(|key| ours(frame).iter().flat_map(|section| &section.lines).any(|line| line.row.as_ref() == Some(*key))).count();
    let total = |frame: &Frame| ours(frame).iter().map(|section| section.total).sum::<u64>();
    // He holds the power to peek at a frame and is named on both rows; the Gate's view gives his act neither.
    let hidden: Frame = tasks.vault.done_by(Some(dan.key), FRAME_PEEK, &step("hidden", Part::State), here());
    assert!(ours(&hidden).is_empty() && hidden.cut.sections_left_out.is_empty(), "no section of this pack, and none left out: the filler answered him nothing: {hidden:?}");
    assert!(!hidden.state_text.contains("apple") && !hidden.state_text.contains("branch"), "no word of either row: {}", hidden.state_text);
    // The owner of both rows, a member of the project, is shown both.
    let owners: Frame = tasks.vault.done_by(Some(bea.key), FRAME_BUILD, &step("owner", Part::State), here());
    assert_eq!((rows_of(&owners), total(&owners)), (2, 2), "the member is shown her task and her ask: {owners:?}");
    assert!(owners.state_text.contains("apple") && owners.state_text.contains("branch"), "{}", owners.state_text);
    // THE CONTROL: the same reader with a member's Grant at the project is shown both rows by the same peek.
    tasks.vault.give(Holder::person(dan.id), Some(roles::MEMBER), &[], core_grant::Reach::At(here()));
    let shown: Frame = tasks.vault.done_by(Some(dan.key), FRAME_PEEK, &step("shown", Part::State), here());
    assert_eq!((rows_of(&shown), total(&shown)), (2, 2), "with the Grant he is shown the task assigned to him and the ask that names him: {shown:?}");
    let line = ours(&shown).into_iter().flat_map(|section| section.lines).find(|line| line.row.as_ref() == Some(&both[0])).expect("the task's line");
    assert!(line.text.contains("state=\"assigned\"") && line.verbs.contains(&verbs::ACCEPT), "a typed row with its state and the verbs he may call: {line:?}");
    // The query part of the frame holds no task: only the state part shows this pack's section.
    let query: Frame = tasks.vault.done_by(Some(bea.key), FRAME_BUILD, &step("query", Part::Query), here());
    assert!(ours(&query).iter().all(|section| section.part == Part::State) && rows_of(&query) == 2, "{query:?}");
    // A filter of the board this pack does not read is refused, never read as "everyone": the board leaves the
    // section out and says so.
    let staged: LayoutStaged = tasks.vault.done_by(Some(bea.key), LAYOUT_SET, &LayoutEdits { edits: vec![LayoutEdit::Filter { section: pack_tasks::PACK.as_str().to_owned(), who: Some(WhoFilter::Group(task)), status: Vec::new() }] }, here());
    assert_eq!(staged.staged, 1);
    let by_group: Frame = tasks.vault.done_by(Some(bea.key), FRAME_BUILD, &step("by-group", Part::State), here());
    assert!(ours(&by_group).is_empty() && by_group.cut.sections_left_out == vec![pack_tasks::PACK.as_str().to_owned()], "{by_group:?}");
}

/// The reading's line on the walk: a list goes on after its cursor, so a live task is never hidden behind ended
/// ones, and a caller built against the first form of the arguments (which ends before the cursor) still reads.
#[test]
fn a_list_goes_on_after_the_cursor_it_answered_until_every_task_was_given_once_and_the_first_form_of_its_arguments_still_reads() {
    use pack_tasks::forms::{ListArgs, ListArgsFirst, NoteArgs, TasksSeen};
    let mut tasks = Tasks::open();
    let made: Vec<_> = ["dig the bed", "rake the bed", "sow the bed"].iter().map(|line| tasks.create(None, &CreateArgs::line(line))).collect();
    let mut in_key_order = made.clone();
    in_key_order.sort_by_key(|task| task.to_stored());
    // The two tasks first in the order of the walk have ended; the live one is behind them.
    for ended in &in_key_order[..2] {
        tasks.moved(None, verbs::CANCEL, &NoteArgs { task: *ended, text: String::new(), attempt: None });
    }
    let (mut after, mut given, mut live) = (None, Vec::new(), Vec::new());
    for _ in 0..4 {
        let page: TasksSeen = tasks.done(None, verbs::LIST, &ListArgs { count: 1, after, ..ListArgs::default() });
        assert!(page.tasks.len() <= 1 && page.more == page.next.is_some(), "one at a time, and `more` comes with where to go on: {page:?}");
        given.extend(page.tasks.iter().map(|(_, seen)| seen.task));
        live.extend(page.tasks.iter().filter(|(_, seen)| !seen.state.is_end()).map(|(_, seen)| seen.task));
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    assert_eq!((given, live), (in_key_order.clone(), vec![in_key_order[2]]), "every task once, in the order of the keys, the live one behind the ended ones included");
    let only_live: TasksSeen = tasks.done(None, verbs::LIST, &ListArgs { live_only: true, count: 1, ..ListArgs::default() });
    assert_eq!(only_live.tasks.iter().map(|(_, seen)| seen.task).collect::<Vec<_>>(), [in_key_order[2]], "the ended tasks before it do not use up the count");
    let first_form: TasksSeen = tasks.done(None, verbs::LIST, &ListArgsFirst::default());
    assert_eq!((first_form.tasks.len(), first_form.more), (3, false), "the first published form of the arguments still reads");
}

/// The old rule of `task_verb/cancel_settlement.rs` (FIX 11105): the vault's Owner may force the cancel of a task he
/// did not make. The power is the verb `tasks.cancel.force`, in no role preset; everyone else stays with the owner's
/// own cancel.
#[test]
fn the_vaults_owner_may_force_the_cancel_of_a_task_he_did_not_make_and_a_member_who_did_not_make_it_may_not() {
    use pack_tasks::forms::NoteArgs;
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let task = tasks.create(Some(&bea), &CreateArgs::line("clear the old shed"));
    let args = NoteArgs { task, text: String::new(), attempt: None };
    assert_eq!(tasks.refused(Some(&cal), verbs::CANCEL, &args).word, words::NOT_OWNER, "a member who did not make it does not cancel it");
    assert_eq!(tasks.refused(Some(&cal), verbs::CANCEL_FORCE, &args).word, core_grant::words::MISSING_POWER, "and no role holds the power to force it");
    assert_eq!(tasks.refused(None, verbs::CANCEL, &args).word, words::NOT_OWNER, "the plain cancel stays the task's owner's, also for the vault's Owner");
    assert_eq!(tasks.moved(None, verbs::CANCEL_FORCE, &args).state, TaskState::Cancelled, "the vault's Owner forces it");
    assert_eq!(tasks.get(Some(&bea), task).state, TaskState::Cancelled);
}

/// Row m3-dispatch-many-by-a-seat: THE GIVING OF A TABLE'S ROWS. `tasks.dispatch` is in no role preset: a member is
/// refused it by the Gate; the vault's Owner, who made none of the tasks, gives two of Bea's tasks to two people in
/// one act; each then reads Assigned to its one and is taken by that one alone. A task named twice is refused whole.
#[test]
fn a_dispatch_gives_several_tasks_to_several_people_in_one_act_and_a_member_without_its_power_is_refused() {
    use pack_tasks::forms::{DispatchArgs, Dispatched};
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let (one, two) = (tasks.create(Some(&bea), &CreateArgs::line("dig the beds")), tasks.create(Some(&bea), &CreateArgs::line("mend the gate")));
    let gives = DispatchArgs { gives: vec![AssignArgs { task: one, to: bea.id }, AssignArgs { task: two, to: cal.id }] };
    assert_eq!(tasks.refused(Some(&cal), verbs::DISPATCH, &gives).word, core_grant::words::MISSING_POWER, "no role holds the giving");
    let twice = DispatchArgs { gives: vec![AssignArgs { task: one, to: bea.id }, AssignArgs { task: one, to: cal.id }] };
    assert_eq!(tasks.refused(None, verbs::DISPATCH, &twice).word, words::INPUT_UNREADABLE, "a task named twice is refused whole");
    assert_eq!(tasks.get(Some(&bea), one).state, TaskState::Open, "the refused acts wrote nothing");
    let given: Dispatched = tasks.done(None, verbs::DISPATCH, &gives);
    assert_eq!(given.moved.iter().map(|m| (m.task, m.state)).collect::<Vec<_>>(), [(one, TaskState::Assigned), (two, TaskState::Assigned)]);
    assert_eq!((tasks.get(Some(&bea), one).assignee, tasks.get(Some(&bea), two).assignee), (Some(bea.id), Some(cal.id)));
    assert_eq!(tasks.refused(Some(&bea), verbs::TAKE, &TaskRef { task: two }).word, words::NOT_ASSIGNEE, "given to Cal by name");
    assert_eq!(tasks.moved(Some(&cal), verbs::TAKE, &TaskRef { task: two }).state, TaskState::Taken, "Cal takes the one given to him");
    let again = DispatchArgs { gives: vec![AssignArgs { task: one, to: cal.id }] };
    assert_eq!(tasks.refused(None, verbs::DISPATCH, &again).word, words::ASSIGNMENT_FORK, "a task given to another is a fork, refused by name");
}

/// Row m3-steer-table-inside: THE STEERING OF A TABLE. `tasks.steer` goes under the giving power `tasks.dispatch`
/// (in no role preset): a member is refused it by the Gate on every act; the vault's Owner, who made none of Bea's
/// rows, adds a row, puts it first, changes the done command of a row he did not make, closes it with a reason and
/// reopens it with what is left; the ready list follows the new order; the close's reason is the result under his
/// name; Bea's own revise of a row she does not own stays refused.
#[test]
fn a_steering_act_adds_orders_changes_closes_and_reopens_rows_and_a_member_without_the_giving_power_is_refused() {
    use pack_tasks::forms::{Brief, ListArgs, Placing, ReviseArgs, SteerArgs, SteerChange, SteerRow, Steered, TasksSeen};
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let open = |line: &str| CreateArgs { open_to_take: Some(true), ..CreateArgs::line(line) };
    let (one, two) = (tasks.create(Some(&bea), &open("dig the beds")), tasks.create(Some(&bea), &open("mend the gate")));
    let ready = |tasks: &mut Tasks| tasks.done::<_, TasksSeen>(Some(&cal), verbs::LIST, &ListArgs { ready_only: true, ..ListArgs::default() }).tasks.iter().map(|(_, seen)| seen.task).collect::<Vec<_>>();
    let add = SteerArgs::Add(SteerRow { line: "plant the leeks".into(), brief: Brief { done_means: vec!["true".into()], ..Brief::default() }, waits_on: Vec::new(), open_to_take: true });
    let refused = tasks.refused(Some(&cal), verbs::STEER, &add);
    assert_eq!(refused.word, core_grant::words::MISSING_POWER, "no role holds the steering: {}", refused.why);
    for act in [SteerArgs::Order { task: two, to: Placing::First }, SteerArgs::Close { task: one, reason: "not needed".into() }] {
        assert_eq!(tasks.refused(Some(&bea), verbs::STEER, &act).word, core_grant::words::MISSING_POWER, "the maker of the rows does not steer them either");
    }
    let added: Steered = tasks.done(None, verbs::STEER, &add);
    let seen = tasks.get(None, added.task);
    assert_eq!((seen.state, seen.owner.is_some(), seen.open_to_take), (TaskState::Open, true, true), "the added row stands open to take");
    let first: Steered = tasks.done(None, verbs::STEER, &SteerArgs::Order { task: added.task, to: Placing::First });
    assert_eq!(first.ordered.first(), Some(&(added.task, Some(1))), "the added row is put first: {:?}", first.ordered);
    let _: Steered = tasks.done(None, verbs::STEER, &SteerArgs::Order { task: one, to: Placing::After(two) });
    assert_eq!(ready(&mut tasks), [added.task, two, one], "the ready list follows the steered order");
    let changed: Steered = tasks.done(None, verbs::STEER, &SteerArgs::Change(SteerChange { task: one, line: None, objective: None, done_means: Some(vec!["bash dig.sh".into()]), waits_on: None, open_to_take: None }));
    assert_eq!(changed.task, one);
    assert_eq!(tasks.get(None, one).brief.map(|brief| brief.done_means), Some(vec!["bash dig.sh".to_string()]), "a row Bea made has the Owner's done command");
    let mut own = ReviseArgs::of(two);
    own.objective = Some("not hers to change".into());
    assert_eq!(tasks.refused(Some(&cal), verbs::REVISE, &own).word, words::NOT_OWNER, "tasks.revise stands as it was");
    let closed: Steered = tasks.done(None, verbs::STEER, &SteerArgs::Close { task: two, reason: "the gate was mended by hand".into() });
    assert_eq!(closed.state, TaskState::Done);
    let seen = tasks.get(Some(&cal), two);
    let result = seen.result.expect("a closed row reads its reason");
    assert_eq!((seen.state, result.text.as_str(), result.attempt), (TaskState::Done, "the gate was mended by hand", None));
    assert_eq!(ready(&mut tasks), [added.task, one]);
    assert_eq!(tasks.refused(None, verbs::STEER, &SteerArgs::Close { task: two, reason: "again".into() }).word, words::NOT_IN_THAT_STATE);
    let reopened: Steered = tasks.done(None, verbs::STEER, &SteerArgs::Reopen { task: two, left: "the hinge is left".into() });
    assert_eq!(reopened.state, TaskState::Open, "a reopened row reads open again");
    assert_eq!(tasks.get(Some(&cal), two).state, TaskState::Open);
    assert_eq!(ready(&mut tasks), [added.task, two, one], "the reopened row keeps its place in the order");
    assert_eq!(tasks.moved(Some(&cal), verbs::TAKE, &TaskRef { task: two }).state, TaskState::Taken, "a builder takes the reopened row as it stands");
}

/// Sentence 9, by what the pack's OWN READS answer: `tasks.get` and the ask's read on the restored vault give the
/// state, the settlement, how it settled and both words with their writers and which of them counted, the same as
/// before the archive. (What a read answers is made from the rows' stamps too, so this fails where a restore
/// changed a writer.)
#[test]
fn a_whole_vault_archive_and_restore_brings_back_a_settled_ask_with_its_answers_and_its_settlement() {
    use pack_tasks::forms::TaskSeen;
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let ask = tasks.ask_first(None, "shall the beds be dug this week?", &[bea.id, cal.id]);
    let _: Answered = tasks.done(Some(&bea), verbs::ANSWER, &AnswerArgs { ask, option: "yes".into(), evidence: Vec::new(), text: None });
    let _: Answered = tasks.done(Some(&cal), verbs::ANSWER, &AnswerArgs { ask, option: "no".into(), evidence: Vec::new(), text: None });
    let read = |vault: &mut proofs_host::Vault| {
        // Read by a member with her own key on the device: the restored copy's keystore keeps no key of the Owner's.
        let seen: TaskSeen = vault.done_by(Some(bea.key), verbs::GET, &TaskRef { task: ask }, super::harness::project());
        let asked = seen.ask.expect("an ask reads its form, its words and its settlement");
        let mut said: Vec<(Id, String, bool)> = asked.words.iter().map(|word| (word.by, word.option.clone(), word.counted)).collect();
        said.sort();
        (seen.state, seen.owner, asked.asker, asked.spec, asked.settlement, said)
    };
    let before = read(&mut tasks.vault);
    let mut both_words = vec![(bea.id, "yes".to_string(), true), (cal.id, "no".to_string(), false)];
    both_words.sort();
    assert_eq!((before.0, before.4.clone(), before.5.clone()), (TaskState::Settled, Some(Settled::Decided { option: "yes".into() }), both_words), "what the restore must bring back is read");
    let files = tasks.vault.archive();
    let mut restored = tasks.vault.restore_on_a_new_machine(files);
    assert_eq!(read(&mut restored), before, "the restored vault's own reads answer the settled ask as before: its state, its asker, its form, how it settled, and both words with their writers");
    let listed: pack_tasks::forms::TasksSeen = restored.done_by(Some(cal.key), verbs::LIST, &pack_tasks::forms::ListArgs::default(), super::harness::project());
    assert_eq!(listed.tasks.iter().map(|(_, seen)| (seen.task, seen.state)).collect::<Vec<_>>(), [(ask, TaskState::Settled)], "and the list gives it as settled");
}

/// A task given by name (row m3-dispatch-to-seat): the owner assigns an open-to-take task to Bea; Cal's take is
/// refused by name (`tasks.not_assignee`, naming Bea), and Bea's take is her accept: she holds it and finishes it.
#[test]
fn a_task_given_by_name_is_refused_to_anothers_take_and_its_assignee_takes_it_as_her_accept() {
    let mut tasks = Tasks::open();
    let (bea, cal) = (tasks.member("Bea", Some(super::harness::project())), tasks.member("Cal", Some(super::harness::project())));
    let task = tasks.create(None, &CreateArgs { open_to_take: Some(true), ..CreateArgs::line("sharpen the scythe") });
    assert_eq!(tasks.moved(None, verbs::ASSIGN, &AssignArgs { task, to: bea.id }).state, TaskState::Assigned);
    let refusal = tasks.refused(Some(&cal), verbs::TAKE, &TaskRef { task });
    assert!(refusal.word == words::NOT_ASSIGNEE && refusal.why.contains(&hex(bea.id)), "another's take is refused by name: {} {}", refusal.word, refusal.why);
    let taken = tasks.moved(Some(&bea), verbs::TAKE, &TaskRef { task });
    assert_eq!(taken.state, TaskState::Taken);
    let seen = tasks.get(None, task);
    assert_eq!((seen.state, seen.assignee, seen.holder), (TaskState::Taken, Some(bea.id), Some(bea.id)));
    let finished = tasks.moved(Some(&bea), verbs::FINISH, &FinishArgs { task, attempt: None, result: "sharp".into(), behind: None, judged: None });
    assert_eq!(finished.state, TaskState::Done);
}
