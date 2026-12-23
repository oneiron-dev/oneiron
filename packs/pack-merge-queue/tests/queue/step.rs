//! The step of the queue with checks named, through the base host: staging in windows, a filler of the port
//! `queue.check` (the test pack `checker`), the agreement of every path, the landing that expects the head, the
//! halving of a red batch, the survivors and green. The Owner's row "reversible work never asks" stands in every
//! test here: without it the queue's nested calls are held for a person (need G10).

use crate::check_filler::{self, Checker, MARK_RED, RUNS, SET_ACCEPTS, SET_UNDECIDED, SET_OVERCLAIMS};
use crate::code_stand_in::{self, CodeStandIn, POINTER_ADVANCE, PointerAdvanceArgs, PointerAdvanced, commit_id};
use crate::{a_try, base, change, hold_of, home, id, owner, owner_answer, pointer, repository, run, run_and_words, status};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::setting::Value;
use pack_merge_queue::{body, declaration, keys, verbs, words};
use proofs_host::{Build, Vault, done, refused};
use pack_merge_queue::forms::{
    BatchState, CheckOutcome, CheckPhase, DriveArgs, Driven, Moved, ProposalRef, ProposalState,
    RecheckArgs, Rechecked,
};

/// A rooted vault with the stand-in of `code-history`, the filler `checker` and this pack; `fast` and `slow` are
/// the repository's two lists, set by the Owner at the vault.
fn checked_vault(fast: &[&str], slow: &[&str]) -> (Vault, Id) {
    let mut vault = Vault::open(Build::default().with_pack(code_stand_in::declaration(), CodeStandIn::new()).with_pack(check_filler::declaration(), Checker::new()).with_pack(pack_tasks::declaration(), pack_tasks::body()).with_pack(declaration(), body()));
    for pack in [code_stand_in::declaration(), check_filler::declaration(), pack_tasks::declaration(), declaration()] {
        vault.install(&pack);
    }
    vault.never_ask_for_reversible_work();
    let texts = |items: &[&str]| Value::List(items.iter().map(|item| Value::Text((*item).to_owned())).collect());
    done(vault.set(None, keys::CHECKS_FAST, texts(fast)), &keys::CHECKS_FAST);
    done(vault.set(None, keys::CHECKS_SLOW, texts(slow)), &keys::CHECKS_SLOW);
    let repository = repository(&mut vault);
    (vault, repository)
}

fn runs(vault: &mut Vault) -> Vec<u32> {
    owner(vault, RUNS, &())
}

/// With nothing set, no check is named and a change waits for nobody: the queue's own work stages the prefixes the
/// head moves through and no other path, lands both changes and lets green follow. No person acts after the entry.
#[test]
fn with_no_check_named_every_entered_change_lands_and_green_follows_with_no_person() {
    let mut vault = crate::vault();
    vault.never_ask_for_reversible_work();
    let repository = repository(&mut vault);
    for name in ["change one", "change two"] {
        let entered = change(repository, name, &[], None);
        let _: Moved = owner(&mut vault, verbs::ENTER, &entered);
    }
    run(&mut vault, 12);
    let after = status(&mut vault, repository);
    let states: Vec<_> = after.proposals.iter().map(|row| row.state).collect();
    assert_eq!(states, [ProposalState::Green, ProposalState::Green]);
    assert_eq!(
        (after.batches.len(), after.batches[0].paths.len()),
        (1, 2),
        "the prefixes alone"
    );
    assert_eq!(
        (after.head, after.green),
        (after.batches[0].landed, after.batches[0].landed)
    );
}

/// No number in code stands above `queue.speculation.width`: an Owner who asks for windows of nine changes gets a
/// batch of nine staged on every one of its paths.
#[test]
fn a_window_is_as_wide_as_the_owner_asks() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    done(
        vault.set(None, keys::SPECULATION_WIDTH, Value::Int(9)),
        &keys::SPECULATION_WIDTH,
    );
    for n in 0..9 {
        let entered = change(repository, &format!("change {n}"), &[], None);
        let _: Moved = owner(&mut vault, verbs::ENTER, &entered);
    }
    run(&mut vault, 5);
    let batch = status(&mut vault, repository).batches.swap_remove(0);
    assert_eq!(
        (batch.proposals.len(), batch.paths.len()),
        (9, (1 << 9) - 1)
    );
}

/// The widest window is the Owner's to say (`queue.speculation.window_max`). A width over the one that is set refuses
/// the step with a word whose reason names the key, and no path of the batch is staged; once it lets the width
/// through, the batch that waited is staged on every path.
#[test]
fn a_width_over_the_window_max_the_owner_set_is_refused_by_name_and_nothing_is_staged() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let (width, most) = (keys::SPECULATION_WIDTH, keys::SPECULATION_WINDOW_MAX);
    done(vault.set(None, width.clone(), Value::Int(3)), &width);
    done(vault.set(None, most.clone(), Value::Int(2)), &most);
    for n in 0..3 {
        let entered = change(repository, &format!("change {n}"), &[], None);
        let _: Moved = owner(&mut vault, verbs::ENTER, &entered);
    }
    let drive = DriveArgs {
        repository,
        roll_back_to_green: false,
    };
    // The first step forms the batch; the next one is to stage it.
    let _: Driven = owner(&mut vault, verbs::DRIVE, &drive);
    let refusal = refused(owner_answer(&mut vault, verbs::DRIVE, &drive));
    assert_eq!(refusal.word, words::WIDTH_OVER_CEILING);
    let why = "queue.speculation.window_max is 2";
    assert!(refusal.why.ends_with(why), "{refusal}");
    let batch = status(&mut vault, repository).batches.swap_remove(0);
    assert_eq!((batch.state, batch.paths.len()), (BatchState::Queued, 0));

    done(vault.set(None, most.clone(), Value::Int(3)), &most);
    let _: Driven = owner(&mut vault, verbs::DRIVE, &drive);
    let batch = status(&mut vault, repository).batches.swap_remove(0);
    assert_eq!(
        (batch.proposals.len(), batch.paths.len()),
        (3, (1 << 3) - 1)
    );
}

/// Sentence 4, its third clause: `queue.land_reviewed` on a change with a failed verdict answers `queue.red`,
/// whoever asks; the change then goes back to its writer.
#[test]
fn queue_land_reviewed_on_a_change_with_a_failed_verdict_answers_queue_red() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    done(vault.set(None, keys::REVIEW, Value::Text("held".into())), &keys::REVIEW);
    let entered: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 8);
    let ready = status(&mut vault, repository);
    assert_eq!(ready.batches[0].state, BatchState::Ready);
    // The check is asked for again, and this time it fails.
    let _: () = owner(&mut vault, MARK_RED, &commit_id(repository, base(), &[id("change one")]));
    let _: Rechecked = owner(&mut vault, verbs::RECHECK, &RecheckArgs { repository, verdict: ready.verdicts[0].verdict });
    run(&mut vault, 1);
    assert_eq!(status(&mut vault, repository).verdicts[0].outcome, CheckOutcome::Fail);
    let of_it = ProposalRef { repository, proposal: entered.proposal };
    assert_eq!(refused(owner_answer(&mut vault, verbs::LAND_REVIEWED, &of_it)).word.as_str(), "queue.red");
    run(&mut vault, 6);
    let after = status(&mut vault, repository);
    assert_eq!((after.proposals[0].state, after.proposals[0].returned_with), (ProposalState::Returned, Some(ready.verdicts[0].verdict)));
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "the head never moved");
}

/// Sentence 3, its second half: a try that ended holds nothing. A real try holds a symbol for an hour; a change
/// of nobody's try that names the symbol waits behind the hold. The holder finishes the task at the pack `tasks`;
/// the queue hears the result, reads the task at the heard row's place, and the hold of the try that is no longer
/// open ends: its row is gone, and the change behind it is staged and lands.
#[test]
fn the_hold_of_a_try_that_ended_at_the_pack_tasks_ends_when_the_queue_hears_the_result_and_the_change_behind_it_lands() {
    use pack_tasks::forms as tasks;
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let symbol = id("a held symbol");
    let holding = a_try(&mut vault, None, "the holding task");
    let _: pack_merge_queue::forms::HoldMoved = owner(&mut vault, verbs::HOLD_DECLARE, &hold_of(repository, holding, &[symbol]));
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "a change behind the hold", &[symbol], None));
    run(&mut vault, 4);
    let waiting = status(&mut vault, repository);
    assert_eq!((waiting.proposals[0].state, waiting.batches.len(), waiting.holds[0].held), (ProposalState::Queued, 0, true), "behind the hold, and not refused");
    let finish = tasks::FinishArgs { task: holding.0, attempt: Some(holding.1), result: "done".into(), behind: None, judged: None };
    let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&finish).expect("plain data"), ..core_pack_api::ActInput::default() };
    let _: tasks::Moved = crate::done_as(vault.owner_frame(pack_tasks::verbs::FINISH, frame, home()));
    run(&mut vault, 12);
    let after = status(&mut vault, repository);
    assert!(after.holds.is_empty(), "the try ended: its hold is GONE with its row, long before the moment its declarer named: {:?}", after.holds);
    assert_eq!(after.proposals[0].state, ProposalState::Green, "the order was worked out again and the change landed");
}

/// Sentence 5, its first half, on the queue's side: the vault is closed while a check is still undecided at its
/// filler. After a reopen and ticks the verdict is still "no verdict", the head has not moved, and the queue's own
/// work goes on asking; when the filler decides, the batch lands once.
#[test]
fn closed_while_a_check_is_undecided_after_a_reopen_the_verdict_is_unknown_the_head_has_not_moved_and_the_batch_lands_once() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let tree = commit_id(repository, base(), &[id("change one")]);
    let _: () = owner(&mut vault, SET_UNDECIDED, &(tree, true));
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 5);
    let asked_before = runs(&mut vault)[0];
    vault.reopen();
    run(&mut vault, 3);
    let reopened = status(&mut vault, repository);
    assert_eq!((reopened.verdicts[0].outcome, reopened.batches[0].state), (CheckOutcome::NoVerdict, BatchState::Staged), "the verdict is unknown");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "the head has not moved");
    assert!(runs(&mut vault)[0] > asked_before, "the check is taken again after the reopen, with no step by hand");

    let _: () = owner(&mut vault, SET_UNDECIDED, &(tree, false));
    run(&mut vault, 6);
    vault.reopen();
    run(&mut vault, 3);
    assert_eq!(status(&mut vault, repository).proposals[0].state, ProposalState::Green);
    assert_eq!(pointer(&mut vault, repository, "head"), code_stand_in::PointerRow { to: tree, moves: 2 }, "landed once");
}

/// Review votes come from ONE filler, the one `queue.review.filler` names (the old vault's review policy). Unset
/// (the default), a full-path verdict with enough accepts lands nothing under `review`, and the held word names the
/// key; a filler the key does not name lands nothing either; once the key names the verdict's filler, the same
/// batch lands. (Before the mend any filler's standing count landed the change.)
#[test]
fn under_review_only_the_filler_the_vaults_policy_names_gives_review_votes_and_with_none_named_the_change_waits_for_a_person() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    done(vault.set(None, keys::REVIEW, Value::Text("review".into())), &keys::REVIEW);
    let tree = commit_id(repository, base(), &[id("change one")]);
    let _: () = owner(&mut vault, SET_ACCEPTS, &(tree, 2_u32));
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 8);
    let unset = status(&mut vault, repository);
    assert_eq!((unset.verdicts[0].outcome, unset.verdicts[0].accepts), (CheckOutcome::Pass, 2));
    assert_eq!((unset.proposals[0].state, unset.proposals[0].held_for.clone()), (ProposalState::HeldForPerson, vec!["review_held".to_owned(), "review_held:queue.review.filler_unset".to_owned()]), "no filler named: no count is a vote, and the word names the key");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "nothing landed");

    done(vault.set(None, keys::REVIEW_FILLER, Value::Text("another".into())), &keys::REVIEW_FILLER);
    let _: Rechecked = owner(&mut vault, verbs::RECHECK, &RecheckArgs { repository, verdict: unset.verdicts[0].verdict });
    run(&mut vault, 6);
    let other = status(&mut vault, repository);
    assert_eq!(other.verdicts.iter().filter(|row| row.stands).map(|row| (row.outcome, row.accepts)).collect::<Vec<_>>(), vec![(CheckOutcome::Pass, 2)], "the same full-path count stands");
    assert_eq!(other.proposals[0].state, ProposalState::HeldForPerson, "a filler the key does not name gives no vote");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "nothing landed");

    done(vault.set(None, keys::REVIEW_FILLER, Value::Text("checker".into())), &keys::REVIEW_FILLER);
    let standing = other.verdicts.iter().find(|row| row.stands).map_or(other.verdicts[0].verdict, |row| row.verdict);
    let _: Rechecked = owner(&mut vault, verbs::RECHECK, &RecheckArgs { repository, verdict: standing });
    run(&mut vault, 6);
    assert_eq!(status(&mut vault, repository).proposals[0].state, ProposalState::Green);
    assert_eq!(pointer(&mut vault, repository, "head"), code_stand_in::PointerRow { to: tree, moves: 2 });
}

/// A review collects every vote its filler has, until the Owner sets how many it collects (`queue.review.votes`): with
/// one, the two critics who must accept are never there and the change waits for a person.
#[test]
fn a_review_collects_every_vote_until_the_owner_sets_how_many() {
    for (most, collected, state) in [
        (None, 100, ProposalState::Green),
        (Some(1), 1, ProposalState::HeldForPerson),
    ] {
        let (mut vault, repository) = checked_vault(&["checker"], &[]);
        let text = |value: &str| Value::Text(value.to_owned());
        let review = [
            (keys::REVIEW, text("review")),
            (keys::REVIEW_FILLER, text("checker")),
        ];
        let votes = most.map(|most| (keys::REVIEW_VOTES, Value::Int(most)));
        for (key, value) in review.into_iter().chain(votes) {
            done(vault.set(None, key.clone(), value), &key);
        }
        let tree = commit_id(repository, base(), &[id("change one")]);
        let _: () = owner(&mut vault, SET_ACCEPTS, &(tree, 100_u32));
        let entered = change(repository, "change one", &[], None);
        let _: Moved = owner(&mut vault, verbs::ENTER, &entered);
        run(&mut vault, 12);
        let after = status(&mut vault, repository);
        assert_eq!(after.verdicts[0].accepts, collected);
        assert_eq!(after.proposals[0].state, state, "{most:?}");
    }
}

// Guards against a review landing on votes nobody asked for.
#[test]
fn a_fillers_answer_with_more_votes_than_the_request_asked_for_is_could_not_run_and_lands_nothing_under_review() {
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    done(vault.set(None, keys::REVIEW, Value::Text("review".into())), &keys::REVIEW);
    done(vault.set(None, keys::REVIEW_FILLER, Value::Text("checker".into())), &keys::REVIEW_FILLER);
    done(vault.set(None, keys::REVIEW_VOTES, Value::Int(2)), &keys::REVIEW_VOTES);
    let tree = commit_id(repository, base(), &[id("change one")]);
    // The request asks for two votes; this filler answers three accepting votes of three.
    let _: () = owner(&mut vault, SET_OVERCLAIMS, &(tree, 3_u32));
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 8);
    let seen = status(&mut vault, repository);
    assert_eq!(seen.verdicts.iter().map(|row| (row.outcome, row.accepts)).collect::<Vec<_>>(), vec![(CheckOutcome::CouldNotRun, 0)], "the answer is not taken: could not run, and none of its count is kept");
    assert_eq!((seen.batches[0].state, seen.proposals[0].state), (BatchState::Staged, ProposalState::Staged), "nothing lands and nothing goes back");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 1, "the head did not move");
}

/// The brief's PORT row "a real overlap becomes a task", with the REAL pack `tasks` in the vault. Two changes
/// name one file and `code-history` (its stand-in) will not commit them together; a third change touches nothing
/// of it. The refused path does not end the batch in silence: the step's receipt says `queue.held`, the two
/// overlapping changes wait for a person and name ONE task, made by `tasks.create` and read back by `tasks.get`;
/// the third change is queued again and lands. More steps make no second task. The request holds the fixed line and
/// brief, the one the task is for and the repository's row it is made from, and nothing else.
#[test]
fn a_real_overlap_is_handed_off_once_as_one_task_of_the_pack_tasks_and_the_change_outside_it_is_queued_again_and_lands() {
    use pack_merge_queue::overlap;
    use pack_tasks::forms as tasks;
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    // The stored entities of Memory's (a task is one), read after a close; the vault is opened again.
    let entities = |vault: &mut Vault| {
        let stored = vault.stored_rows().into_iter().filter(|(key, _)| key.table.as_str() == "memory.entity").count();
        vault.reopen();
        stored
    };
    let before = entities(&mut vault);
    let [one, two] = code_stand_in::overlapping_changes();
    let shared = id("a file two changes change");
    for (name, change_id, files) in [("overlap one", Some(one), vec![shared]), ("a change that overlaps nothing", None, vec![id("its own file")]), ("overlap two", Some(two), vec![shared, id("a second file")])] {
        let mut args = change(repository, name, &[], None);
        args.files = files;
        args.change = change_id.unwrap_or(args.change);
        let _: Moved = owner(&mut vault, verbs::ENTER, &args);
    }
    let words = run_and_words(&mut vault, 10);
    assert!(words.iter().any(|word| word == "queue.held"), "the refused path is said, not ended in silence: {words:?}");
    let seen = status(&mut vault, repository);
    let of = |change: Id| seen.proposals.iter().find(|proposal| proposal.change == change).expect("the change's proposal").clone();
    let (held_one, held_two, free) = (of(one), of(two), of(id("a change that overlaps nothing")));
    assert_eq!((held_one.state, held_two.state), (ProposalState::HeldForPerson, ProposalState::HeldForPerson), "neither is refused: both wait");
    assert_eq!(held_one.held_for, held_two.held_for, "one task for one overlap");
    assert_eq!((held_one.held_for.len(), held_one.held_for[0].as_str()), (2, overlap::HELD_OVERLAP));
    assert_eq!(free.state, ProposalState::Green, "the change outside the refused path was queued again and landed");
    assert_eq!(pointer(&mut vault, repository, "head").moves, 2, "the head moved once, for that change");
    assert_eq!(entities(&mut vault), before + 1, "one task was made");

    // The task, read through the real pack's own verb at the repository's project.
    let hex = held_one.held_for[1].strip_prefix(overlap::HELD_OVERLAP_TASK).expect("the token names the task");
    let task = Id::from_stored(&core_pack_api::base::hex::decode_vec(hex).expect("hex")).expect("an id");
    // A verb of `tasks` acts at the call's place: its frame names none.
    let frame = core_pack_api::ActInput { args: postcard::to_allocvec(&tasks::TaskRef { task }).expect("plain data"), ..core_pack_api::ActInput::default() };
    let read: tasks::TaskSeen = crate::done_as(vault.owner_frame(pack_tasks::verbs::GET, frame, home()));
    let asked = overlap::task_for(repository, &[held_one.clone(), held_two.clone()]);
    assert_eq!((read.line.as_str(), read.state, read.assignee), (asked.line.as_str(), pack_tasks::state::TaskState::Assigned, Some(held_two.entered_by)), "held for the one who entered the later change");
    let brief = read.brief.expect("tasks.get gives the brief");
    assert_eq!((brief.objective.clone(), brief.read_first.len()), (asked.brief.objective.clone(), 3), "the repository and the two changes, by the keys of the queue's rows");
    // The task holds no copied fact: its line is one fixed sentence, and no word of it or of its brief names a
    // file, a symbol or a change of the repository (the keys it names are the queue's own).
    assert_eq!(read.line, "Reconcile changes that overlap in the merge queue");
    let said = format!("{} {brief:?}", read.line);
    for content in [shared, id("a second file"), one, two] {
        assert!(!said.contains(&content.to_hex()), "the task names no file and no change: {said}");
    }

    // The request, field for field: every part this test does not name is that of a task of one line.
    let real = tasks::CreateArgs {
        brief: tasks::Brief { ask_when: Vec::new(), ..asked.brief.clone() },
        assignee: asked.assignee,
        written_from: vec![core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, repository)],
        ..tasks::CreateArgs::line(&asked.line)
    };
    assert_eq!(asked, real);

    // Handed off once: more steps make no second task and change nothing of the two.
    run(&mut vault, 6);
    let later = status(&mut vault, repository);
    assert_eq!(entities(&mut vault), before + 1);
    assert_eq!(later.proposals.iter().find(|proposal| proposal.change == one).map(|proposal| proposal.held_for.clone()), Some(held_one.held_for));
}

/// The door by hand, against the real pack `tasks`: a person's own `queue.drive` meets a real overlap and hands
/// it off as one task. `tasks.create` acts at the call's place, so the queue's frame names none (a person's act
/// that names a place is refused `pack.input_frame`). No tick runs: every step here is the Owner's own call.
#[test]
fn a_persons_own_queue_drive_hands_a_real_overlap_off_as_one_task_of_the_real_pack_tasks() {
    use pack_merge_queue::forms::{DriveArgs, Driven};
    use pack_merge_queue::overlap;
    let (mut vault, repository) = checked_vault(&["checker"], &[]);
    let [one, two] = code_stand_in::overlapping_changes();
    for (name, change_id) in [("overlap one", one), ("overlap two", two)] {
        let mut args = change(repository, name, &[], None);
        (args.files, args.change) = (vec![id("a file two changes change")], change_id);
        let _: Moved = owner(&mut vault, verbs::ENTER, &args);
    }
    for _ in 0..2 {
        let _: Driven = owner(&mut vault, verbs::DRIVE, &DriveArgs { repository, roll_back_to_green: false });
    }
    let seen = status(&mut vault, repository);
    assert!(seen.proposals.iter().all(|row| row.state == ProposalState::HeldForPerson && row.held_for.len() == 2 && row.held_for[1].starts_with(overlap::HELD_OVERLAP_TASK)), "both wait and name the one task: {:?}", seen.proposals.iter().map(|row| row.held_for.clone()).collect::<Vec<_>>());
    assert_eq!(seen.proposals[0].held_for, seen.proposals[1].held_for);

    // The task is made FROM the repository's row: the Owner erases the repository, and a scan of every stored row
    // finds no row of the task (its entity, its facts), where one stood before the erase.
    let hex = seen.proposals[0].held_for[1].strip_prefix(overlap::HELD_OVERLAP_TASK).expect("the token names the task");
    let task = core_pack_api::base::hex::decode_vec(hex).expect("hex");
    let rows_of_the_task = |vault: &mut Vault| {
        let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.key.starts_with(&task)).map(|(key, _)| key.table.to_string()).collect::<Vec<_>>();
        vault.reopen();
        rows
    };
    assert!(rows_of_the_task(&mut vault).iter().any(|table| table == "memory.entity"), "the task's entity is stored before the erase");
    vault.erase(&core_pack_api::rows::store::RowKey::by_id(core_pack_api::rows::memory::TABLE_ENTITY, repository), home());
    assert_eq!(rows_of_the_task(&mut vault), Vec::<String>::new(), "the erase of the repository took the task");
}

/// The twin of the test above on the second pointer. Green's move is a nested act that is applied apart from the
/// step's rows: after a stop between the two, or a person's yes to a held move, green already names the landed
/// commit and the rows do not know. The step reads the real green first and settles from it once the slow check
/// passed: the batch turns green and no second move is asked for. (Before, that move was refused
/// `code.pointer_moved` at every step and the batch stayed landed for good, with every later batch behind it.)
#[test]
fn a_green_pointer_that_already_names_the_landed_commit_is_settled_from_the_pointer_and_green_moves_no_second_time() {
    let (mut vault, repository) = checked_vault(&["checker"], &["checker:slow"]);
    let tree = commit_id(repository, base(), &[id("change one")]);
    let _: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    // The move the rows do not know: green names the commit the batch is about to land.
    let _: PointerAdvanced = owner(&mut vault, POINTER_ADVANCE, &PointerAdvanceArgs { repository, pointer: "green".into(), expected: Some(base()), to: tree });
    let words = run_and_words(&mut vault, 12);
    assert_eq!(words.iter().filter(|word| word.as_str() == "queue.landed" || word.as_str() == "queue.green").collect::<Vec<_>>(), vec!["queue.landed", "queue.green"], "the receipts say that it landed and turned green, once each");
    let after = status(&mut vault, repository);
    assert_eq!((after.batches[0].state, after.batches[0].landed, after.head, after.green), (BatchState::Green, Some(tree), Some(tree), Some(tree)), "settled from the pointer");
    assert!(after.proposals.iter().all(|row| row.state == ProposalState::Green));
    assert_eq!(after.verdicts.iter().filter(|row| row.phase == CheckPhase::Slow).map(|row| row.outcome).collect::<Vec<_>>(), vec![CheckOutcome::Pass], "the pointer's word alone turned nothing green: the slow check passed first");
    assert_eq!(pointer(&mut vault, repository, "green"), code_stand_in::PointerRow { to: tree, moves: 2 }, "the set-up and the move the rows did not know: the queue asked for no second move");
}

/// The pointer first, for a roll-back: its move of the head is a nested act applied apart from the queue's rows.
/// Here the head already names the commit green names (the roll-back's move landed) and the rows still call the
/// batch landed. A roll-back then compares the live head, settles the suffix ONCE and asks for no move that
/// expects the abandoned head; the queue's own later steps turn nothing of that suffix green. (Before, the move
/// expected the head the rows named and was refused `code.pointer_moved`: the suffix could not be settled.)
#[test]
fn a_roll_back_whose_move_of_the_head_landed_while_the_rows_did_not_is_settled_once_from_the_live_pointers_with_no_second_move() {
    use pack_merge_queue::forms::{DriveArgs, Driven, Step};
    // The slow check names a filler that is not installed: it could not run, so the landed batch waits for green.
    let (mut vault, repository) = checked_vault(&["checker"], &["absent:slow"]);
    let entered: Moved = owner(&mut vault, verbs::ENTER, &change(repository, "change one", &[], None));
    run(&mut vault, 12);
    let tree = commit_id(repository, base(), &[id("change one")]);
    assert_eq!((status(&mut vault, repository).batches[0].state, pointer(&mut vault, repository, "head")), (BatchState::Landed, code_stand_in::PointerRow { to: tree, moves: 2 }));
    // The move of a roll-back, with no row of the queue's written.
    let _: PointerAdvanced = owner(&mut vault, POINTER_ADVANCE, &PointerAdvanceArgs { repository, pointer: "head".into(), expected: Some(tree), to: base() });

    let settled: Driven = owner(&mut vault, verbs::DRIVE, &DriveArgs { repository, roll_back_to_green: true });
    let after = status(&mut vault, repository);
    let change_one = after.proposals.iter().find(|row| row.proposal == entered.proposal).expect("the change");
    assert_eq!((settled.step, after.batches[0].state, change_one.state), (Step::RolledBack, BatchState::RolledBack, ProposalState::Queued), "settled from the live head: the batch is rolled back and its change is queued again");
    assert_eq!((pointer(&mut vault, repository, "head"), pointer(&mut vault, repository, "green")), (code_stand_in::PointerRow { to: base(), moves: 3 }, code_stand_in::PointerRow { to: base(), moves: 1 }), "no second move of the head, and green never moved");
    let again: Driven = owner(&mut vault, verbs::DRIVE, &DriveArgs { repository, roll_back_to_green: true });
    assert_eq!((again.step, pointer(&mut vault, repository, "head").moves), (Step::Idle, 3), "settled once: a second roll-back finds nothing to do");
}
