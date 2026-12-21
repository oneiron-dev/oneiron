//! One test per sentence of the pack's gate that can pass on the core as it is, named as the sentence. Sentence 3
//! in BOTH its halves and sentence 4 are NOT PASSED (need G55, one hold for a root of work that its children draw
//! from: a launch takes no hold, because a hold of its own would be settled as spent beside every child's own
//! charge), and so is the first half of 5 (G90, a check-in class of the pack's own). They have no test here; what
//! the pack does instead of sentence 3 (its own cap, no hold) is proved in `reading.rs`.

use super::dispatch_fixture::{self, Switch};
use super::harness::{Member, Plans, cut_of, definition, need, project, spec, task_row};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{Row, RowKey};
use pack_tasks::forms::Role;
use pack_work_planning::forms::{BallotPut, BallotSort, ForecastArgs, ForecastSeen, LaunchArgs, Launched, PlanRef, PlanState, RecordArgs, Recorded, RefereeTerms, SubmitArgs, TeamRef, TeamSeen, TeamStartArgs, TeamStarted, VoteArgs};
use pack_work_planning::{caller_key_of_a_task, keys, verbs, words};
use proofs_host::refused;

/// How many stored rows are the pack's own: a row of one of its tables, or a row of Memory's of one of its kinds.
fn pack_rows(plans: &mut Plans) -> usize {
    plans.stored().into_iter().filter(|(key, row)| key.table.as_str().starts_with("plan.") || row.kind.as_str().starts_with("plan.")).count()
}

/// Sentence 1.
#[test]
fn a_cut_of_a_goal_into_five_tasks_is_applied_through_tasks_create_each_waiting_on_what_the_plan_says_and_a_ring_or_a_missing_key_is_refused_and_writes_nothing() {
    let mut plans = Plans::open();
    let goal = plans.task(None, "move the orchard", Role::Goal);
    let specs = vec![spec("ship", "plant the saplings", &["test", "docs"]), spec("test", "test the soil", &["build"]), spec("build", "dig the trenches", &[]), spec("docs", "draw the map", &[]), spec("announce", "tell the neighbours", &["ship"])];
    let plan = plans.cut(None, &cut_of("orchard relocation", Some(goal), specs.clone()));
    assert_eq!(plans.rows_of("tasks.task"), 1, "a cut stores the plan and nothing else: no task yet");
    let applied = plans.apply(None, plan);
    assert_eq!((applied.tasks.len(), applied.made), (5, 5));
    let task_of = |key: &str| applied.tasks[specs.iter().position(|spec| spec.key == key).expect("a key of the cut")];
    for (spec, task) in specs.iter().zip(&applied.tasks) {
        let seen = plans.task_seen(*task);
        let mut waits: Vec<Id> = spec.waits_on.iter().map(|key| task_of(key)).collect();
        waits.sort();
        let mut seen_waits = seen.waits_on.clone();
        seen_waits.sort();
        assert_eq!((seen.line.as_str(), seen.parent, seen_waits), (spec.line.as_str(), Some(goal), waits), "the task of {:?}", spec.key);
    }
    assert_eq!(plans.rows_of("tasks.task"), 6, "the goal and five tasks");
    // The same apply sent again makes nothing.
    let again = plans.apply(None, plan);
    assert_eq!((&again.tasks, again.made), (&applied.tasks, 0));
    assert_eq!(plans.rows_of("tasks.task"), 6);
    let seen = plans.plan(None, plan);
    assert_eq!((seen.state, &seen.tasks, &seen.specs, seen.goal), (PlanState::Applied, &applied.tasks, &specs, Some(goal)));
    // A ring and a missing key: refused in the pack's word, and NOTHING is written: every stored row but the Gate's
    // own record of the refused calls (its tables `gate.*`) stands as it stood, key for key and byte for byte.
    let snapshot = |plans: &mut Plans| -> Vec<(RowKey, Row)> { plans.stored().into_iter().filter(|(key, _)| !key.table.as_str().starts_with("gate.")).collect() };
    let before = snapshot(&mut plans);
    let ring = plans.refused(None, verbs::CUT, &cut_of("a ring", Some(goal), vec![spec("a", "one", &["b"]), spec("b", "two", &["a"])]));
    assert_eq!(ring.word, words::CYCLE, "{}", ring.why);
    let missing = plans.refused(None, verbs::CUT, &cut_of("a gap", Some(goal), vec![spec("a", "one", &["zz"])]));
    assert_eq!(missing.word, words::UNKNOWN_KEY, "{}", missing.why);
    let after = snapshot(&mut plans);
    assert_eq!(after.len(), before.len(), "a refused cut writes no row: no plan, no task, nothing else");
    assert!(after == before, "every row stands as it stood");
}

/// Sentence 2, as far as a test can stop a process: the apply meets what its first two inner acts left (the tasks
/// of two keys standing under the plan's caller keys, as the cut describes them, written from the plan), and the
/// launch is refused at its second spawn after the first landed. Each is followed by a close, a reopen and a tick,
/// and the act sent again makes only the rest.
#[test]
fn an_apply_whose_first_two_tasks_stand_and_a_launch_stopped_after_its_first_spawn_make_only_the_rest_when_sent_again_after_a_close_a_reopen_and_a_tick() {
    let mut plans = Plans::open();
    let (first, second) = (definition("first"), definition("second"));
    let mut specs = vec![spec("build", "dig the trenches", &[]), spec("docs", "draw the map", &[]), spec("test", "test the soil", &["build"]), spec("ship", "plant the saplings", &[])];
    specs[0].definition = Some(first);
    specs[3].definition = Some(second);
    let plan = plans.cut(None, &cut_of("orchard relocation", None, specs.clone()));
    // What an apply stopped after two inner acts leaves: the tasks of its first two keys, made by the planner as
    // the cut describes them and written from the plan.
    let mut left = Vec::new();
    for spec in &specs[..2] {
        let brief = pack_tasks::forms::Brief { objective: spec.objective.clone(), done_means: spec.done_means.clone(), ..pack_tasks::forms::Brief::default() };
        let args = pack_tasks::forms::CreateArgs { brief, written_from: vec![core_pack_api::rows::memory::record_key(core_pack_api::rows::memory::RecordId(plan))], caller_key: Some(caller_key_of_a_task(plan, &spec.key)), ..pack_tasks::forms::CreateArgs::line(&spec.line) };
        left.push(plans.done::<_, pack_tasks::forms::Created>(None, pack_tasks::verbs::CREATE, &args).task);
    }
    plans.vault.reopen();
    plans.vault.ticks(1);
    let applied = plans.apply(None, plan);
    assert_eq!((applied.made, &applied.tasks[..2]), (2, &left[..]), "only the missing tasks are made, and the two that stood are the plan's");
    assert_eq!(plans.rows_of("tasks.task"), 4, "no task exists twice");
    // The launch: the second child's definition is off, so the launch is refused after its first spawn landed.
    let _: () = plans.done(None, dispatch_fixture::SWITCH, &Switch { definition: second, off: true });
    let stopped = plans.refused(None, verbs::LAUNCH, &LaunchArgs { plan, need: need() });
    assert_eq!(stopped.word, dispatch_fixture::AGENT_OFF);
    assert_eq!((plans.rows_of("dispatch.run"), plans.rows_of("plan.launch_row")), (1, 1), "the launch's own row stood before the first child, which stands");
    plans.vault.reopen();
    plans.vault.ticks(1);
    let _: () = plans.done(None, dispatch_fixture::SWITCH, &Switch { definition: second, off: false });
    let launched: Launched = plans.done(None, verbs::LAUNCH, &LaunchArgs { plan, need: need() });
    assert_eq!(launched.children.iter().map(|child| child.task).collect::<Vec<_>>(), [applied.tasks[0], applied.tasks[3]]);
    assert_eq!(plans.rows_of("dispatch.run"), 2, "no child exists twice");
    let rows = plans.rows_of("plan.launch_row");
    let again: Launched = plans.done(None, verbs::LAUNCH, &LaunchArgs { plan, need: need() });
    assert_eq!((again.children, plans.rows_of("dispatch.run"), plans.rows_of("plan.launch_row")), (launched.children, 2, rows), "a launch sent again starts nothing and writes no row");
    let seen = plans.plan(None, plan);
    assert_eq!((seen.state, seen.launches.len()), (PlanState::Launched, 1), "the plan has one launch");
}

/// The Owner's yes to every open ask, until this many rows of a table stand (an ask is then still open) or no ask is open.
fn yes_until(plans: &mut Plans, table: &str, rows: usize) {
    for _ in 0..12 {
        if plans.rows_of(table) >= rows || plans.vault.open_asks().is_empty() {
            return;
        }
        plans.vault.confirm_every_open_ask();
    }
    panic!("the asks end");
}

/// An act sent again is done: at once, or held for the Owner and applied after his yes to every ask it opens,
/// with nothing refused on the way.
fn done_at_once_or_after_the_yes(plans: &mut Plans, answer: CallAnswer, verb: &Name) {
    match answer {
        CallAnswer::Done { receipt, .. } => assert_eq!(&receipt.verb, verb),
        CallAnswer::Held { .. } => {
            let mut applied = Vec::new();
            for _ in 0..12 {
                if plans.vault.open_asks().is_empty() {
                    break;
                }
                let (receipts, refusals) = plans.vault.confirm_every_open_ask();
                assert!(refusals.is_empty(), "{verb} sent again is refused after the yes: {refusals:?}");
                applied.extend(receipts);
            }
            assert!(plans.vault.open_asks().is_empty(), "the asks end");
            assert!(applied.iter().any(|receipt| &receipt.verb == verb && receipt.end == core_gate::types::ReceiptEnd::Applied), "{verb} sent again is applied after the yes: {applied:?}");
        }
        other => panic!("{verb} sent again is done, at once or after the yes: {other:?}"),
    }
}

/// Sentence 2, a stop inside one act: an agent's apply waits for the Owner at each task and its launch at each
/// child, so the process is closed while the apply has made two of three tasks, and again while the launch has
/// started one of two children. After a reopen and a tick each act goes on from where it stood and makes only the
/// rest; the same acts sent again make nothing.
#[test]
fn an_apply_and_a_launch_closed_while_the_one_act_is_half_done_go_on_after_a_reopen_and_a_tick_and_make_only_the_rest() {
    let mut plans = Plans::open();
    let agent = plans.vault.let_in_agent("Planner", None);
    let powers: Vec<Name> = verbs::WRITES.iter().cloned().chain([dispatch_fixture::SPAWN]).collect();
    plans.vault.give(Holder::person(agent.person), Some(core_pack_api::decls::grant::roles::MEMBER), &powers, core_pack_api::decls::grant::Reach::At(project()));
    let planner = Member { id: agent.person.into(), key: agent.key };
    let mut cut = cut_of("orchard relocation", None, vec![spec("build", "dig the trenches", &[]), spec("docs", "draw the map", &[]), spec("ship", "plant the saplings", &[])]);
    cut.specs[0].definition = Some(definition("first"));
    cut.specs[2].definition = Some(definition("second"));
    let held = |answer: CallAnswer| assert!(matches!(answer, CallAnswer::Held { .. }), "an agent's write waits for the Owner: {answer:?}");
    held(plans.answer(Some(&planner), verbs::CUT, &cut, project()));
    plans.vault.confirm_the_one_open_ask();
    let stored: Vec<Id> = plans.stored().iter().filter(|(_, row)| row.kind.as_str() == "plan.plan").filter_map(|(key, _)| Id::from_stored(&key.key)).collect();
    let [plan] = stored.as_slice() else { panic!("one plan stands: {stored:?}") };
    let (apply, launch) = (PlanRef { plan: *plan }, LaunchArgs { plan: *plan, need: need() });
    // The apply, closed in its middle: two tasks stand and the third waits for a yes.
    held(plans.answer(Some(&planner), verbs::APPLY, &apply, project()));
    yes_until(&mut plans, "tasks.task", 2);
    plans.vault.reopen();
    plans.vault.ticks(1);
    assert_eq!((plans.rows_of("tasks.task"), plans.rows_of("plan.mark"), plans.vault.open_asks().len()), (2, 0, 1), "the apply stands half done after the reopen, and waits");
    yes_until(&mut plans, "tasks.task", usize::MAX);
    let applied = plans.plan(None, *plan);
    assert_eq!((applied.state, applied.tasks.len(), plans.rows_of("tasks.task")), (PlanState::Applied, 3, 3), "the apply went on and made the one task left");
    // The launch, closed after its first spawn: one child stands and the second waits for a yes.
    held(plans.answer(Some(&planner), verbs::LAUNCH, &launch, project()));
    yes_until(&mut plans, "dispatch.run", 1);
    plans.vault.reopen();
    plans.vault.ticks(1);
    assert_eq!((plans.rows_of("dispatch.run"), plans.vault.open_asks().len()), (1, 1), "the launch stands after its first spawn, and waits");
    yes_until(&mut plans, "dispatch.run", usize::MAX);
    let launched = plans.plan(None, *plan);
    assert_eq!((launched.launches.len(), launched.launches[0].children.iter().map(|child| child.task).collect::<Vec<_>>(), plans.rows_of("dispatch.run")), (1, vec![applied.tasks[0], applied.tasks[2]], 2), "the launch went on and started the one child left");
    // The same acts sent again make nothing.
    let rows = (plans.rows_of("tasks.task"), plans.rows_of("dispatch.run"), plans.rows_of("plan.launch_row"), plans.rows_of("plan.mark"));
    // Each is DONE, at once or after the Owner's yes: a refused act would leave every count as it was, too.
    let again = plans.answer(Some(&planner), verbs::APPLY, &apply, project());
    done_at_once_or_after_the_yes(&mut plans, again, &verbs::APPLY);
    let again = plans.answer(Some(&planner), verbs::LAUNCH, &launch, project());
    done_at_once_or_after_the_yes(&mut plans, again, &verbs::LAUNCH);
    assert_eq!((plans.rows_of("tasks.task"), plans.rows_of("dispatch.run"), plans.rows_of("plan.launch_row"), plans.rows_of("plan.mark")), rows, "no task and no child exists twice");
}

/// Sentence 5, its second half, and the mark a launch above the key carries (the check itself waits for G90).
#[test]
fn a_members_write_of_plan_wide_above_is_refused_and_the_owners_lands_and_a_launch_above_it_is_marked_wide() {
    let mut plans = Plans::open();
    let bea = plans.member("Bea", Some(project()));
    let mut specs = vec![spec("build", "dig the trenches", &[]), spec("test", "test the soil", &["build"])];
    specs[0].definition = Some(definition("first"));
    specs[1].definition = Some(definition("second"));
    let plan = plans.cut(None, &cut_of("orchard relocation", None, specs));
    let forecast = |plans: &mut Plans| -> ForecastSeen { plans.done(None, verbs::FORECAST, &ForecastArgs { plan, unit: "tokens".into(), cap: Some(20_000), left: Some(10_000) }) };
    let quote = forecast(&mut plans);
    assert_eq!((quote.runs, quote.tasks, quote.expected_units, quote.from_prior, quote.wide, quote.short), (2, 2, 16_000, 2, false, true), "two runs at the prior, more than what is left: said, and nothing is refused");
    // The member is given the power to set Settings, so that what stops her is the key's risky mark alone.
    plans.vault.give(Holder::person(bea.id), None, &[Name::new("setting.set")], core_grant::Reach::Vault);
    let by_member = refused(plans.vault.set(Some(bea.key), keys::WIDE_ABOVE, Value::Int(1_000_000)));
    assert_eq!(by_member.word.as_str(), "setting.risky_needs_owner", "{}", by_member.why);
    assert!(by_member.why.contains(keys::WIDE_ABOVE.as_str()), "{}", by_member.why);
    assert!(!forecast(&mut plans).wide, "the member's try changed nothing");
    match plans.vault.set(None, keys::WIDE_ABOVE, Value::Int(1)) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(plans.vault.confirm_the_one_open_ask()),
        other => panic!("the Owner changes the risky Setting: {other:?}"),
    }
    assert!(forecast(&mut plans).wide, "the Owner's write landed: two tasks are above one");
    plans.apply(None, plan);
    let launched: Launched = plans.done(None, verbs::LAUNCH, &LaunchArgs { plan, need: need() });
    assert!(launched.wide && plans.plan(None, plan).launches[0].wide);
}

fn team_of(plans: &mut Plans, task: Id, pattern: &str, members: &[&Member], referee: Option<RefereeTerms>) -> TeamStarted {
    plans.done(None, verbs::TEAM_START, &TeamStartArgs { task, pattern: pattern.into(), lead_run: None, members: members.iter().map(|member| member.id).collect(), referee })
}

fn submit(plans: &mut Plans, member: &Member, task: Id, team: Id, what: &str) -> Id {
    plans.done::<_, BallotPut>(Some(member), verbs::TEAM_SUBMIT, &SubmitArgs { task, team, result: what.into(), harness: String::new(), model: String::new(), bid: None }).ballot
}

fn team_seen(plans: &mut Plans, task: Id, team: Id) -> TeamSeen {
    plans.done(None, verbs::TEAM_GET, &TeamRef { task, team })
}

/// Sentence 6.
#[test]
fn a_vote_by_three_members_gives_three_ballots_one_count_and_one_pick_and_the_losers_submissions_are_archived_and_still_read() {
    let mut plans = Plans::open();
    let (ann, bo, cy) = (plans.team_member("Ann"), plans.team_member("Bo"), plans.team_member("Cy"));
    let task = plans.task(None, "name the new variety", Role::Task);
    let team = team_of(&mut plans, task, "vote", &[&ann, &bo, &cy], None).team;
    // A member's later submission stands in place of the one before, which is archived and kept.
    for (member, what) in [(&ann, "the name ochre"), (&ann, "the name amber"), (&bo, "the name russet"), (&cy, "the name pippin")] {
        submit(&mut plans, member, task, team, what);
    }
    for (voter, choice) in [(&ann, &bo), (&bo, &bo)] {
        let _: BallotPut = plans.done(Some(voter), verbs::TEAM_VOTE, &VoteArgs { task, team, choice: choice.id });
    }
    // While a member has not voted the tally is unknown, never a count of what came in so far.
    assert_eq!(team_seen(&mut plans, task, team).count, None);
    assert_eq!(plans.refused(None, verbs::TEAM_RECORD, &RecordArgs { task, team, pick: None, score: None, charged: None, digest: None, candidate: None, run: None }).word, words::NOTHING_TO_PICK);
    let _: BallotPut = plans.done(Some(&cy), verbs::TEAM_VOTE, &VoteArgs { task, team, choice: ann.id });
    let open = team_seen(&mut plans, task, team);
    let votes: Vec<(Id, Id)> = open.ballots.iter().filter(|ballot| ballot.sort == BallotSort::Vote).map(|ballot| (ballot.by, ballot.member)).collect();
    assert_eq!(votes.len(), 3, "three members, three ballots");
    for pair in [(ann.id, bo.id), (bo.id, bo.id), (cy.id, ann.id)] {
        assert!(votes.contains(&pair), "each ballot is its voter's: {votes:?}");
    }
    let mut count = vec![(ann.id, 1u32), (bo.id, 2u32)];
    count.sort();
    assert_eq!((open.count.clone(), open.pick), (Some(count), None), "one count, read from the ballots; no pick yet");
    let outsider = plans.team_member("Dee");
    assert_eq!(plans.refused(Some(&outsider), verbs::TEAM_VOTE, &VoteArgs { task, team, choice: bo.id }).word, words::NOT_OF_THE_TEAM);
    let another_lead = plans.lead("Lee");
    assert_eq!(plans.refused(Some(&another_lead), verbs::TEAM_RECORD, &RecordArgs { task, team, pick: Some(ann.id), score: None, charged: None, digest: None, candidate: None, run: None }).word, words::NOT_OF_THE_TEAM, "only the team's own lead records the pick");
    // The lead holds the task: the pick is written as the task's result by the tasks pack's own move.
    plans.held_by(task, None);
    let recorded: Recorded = plans.done(None, verbs::TEAM_RECORD, &RecordArgs { task, team, pick: None, score: None, charged: None, digest: None, candidate: None, run: None });
    assert_eq!((recorded.pick, recorded.votes, recorded.archived), (Some(bo.id), 2, 2));
    assert!(plans.task_seen(task).result.is_some(), "the pick is the task's result");
    let closed = team_seen(&mut plans, task, team);
    assert_eq!((closed.pick, closed.ballots.iter().filter(|ballot| ballot.sort == BallotSort::Pick).count()), (Some(bo.id), 1), "one pick");
    // Data with no copy: the losers' submissions are archived, and still read with their results.
    let mut submissions: Vec<(Id, Option<&str>, bool)> = closed.ballots.iter().filter(|ballot| ballot.sort == BallotSort::Submission).map(|ballot| (ballot.member, ballot.result.as_deref(), ballot.archived)).collect();
    submissions.sort();
    let mut expected = vec![(ann.id, Some("the name amber"), true), (bo.id, Some("the name russet"), false), (cy.id, Some("the name pippin"), true)];
    expected.sort();
    assert_eq!(submissions, expected, "the losers' results are archived and still read; the pick's stands");
    assert_eq!((plans.rows_of("plan.ballot"), plans.rows_of("plan.submission")), (7, 4), "three votes, three submissions and one pick, and every result ever handed in: nothing was destroyed");
    // Data with no copy: each result's words stand in its one submission record and in no other table.
    for words in [&b"the name ochre"[..], b"the name amber", b"the name pippin", b"the name russet"] {
        assert_eq!(plans.holding(words), ["memory.record (plan.submission)".to_owned()], "the words of a result, set aside or archived or picked, stand once");
    }
    // The pick is written once.
    assert_eq!(plans.refused(None, verbs::TEAM_RECORD, &RecordArgs { task, team, pick: Some(ann.id), score: None, charged: None, digest: None, candidate: None, run: None }).word, words::TEAM_FINISHED);
    assert_eq!(plans.refused(Some(&cy), verbs::TEAM_VOTE, &VoteArgs { task, team, choice: ann.id }).word, words::TEAM_FINISHED);
}

/// Sentence 7, IN PART. The referee is fixed in the team's own row at its start, by the proved caller; a score that
/// no sealed run of that referee proves does not count (today none is proved: nothing hands a body a sealed run's
/// score and metered units, so every verdict is refused and the caller's numbers are never taken); an override is
/// logged and moves no award. NOT proved: "before any member is spawned" (the spawn is the pack `agent-dispatch`'s)
/// and "a member whose share is spent is refused" (it needs a verdict that counts).
#[test]
fn a_markets_referee_is_fixed_at_the_start_a_score_no_sealed_run_of_that_referee_proves_does_not_count_and_an_override_is_logged_and_moves_no_award() {
    let mut plans = Plans::open();
    let (ann, bo, referee) = (plans.member_with("Ann", &[verbs::TEAM_SUBMIT, verbs::TEAM_RECORD]), plans.team_member("Bo"), plans.member_with("Ref", &[verbs::TEAM_RECORD]));
    let owner: Id = plans.vault.owner_person().into();
    let task = plans.task(None, "breed the hardier stock", Role::Task);
    // A pool of 1,000 with the bounty share at its default of 200 per mille: 800 for two members, 400 each.
    let terms = RefereeTerms { kind: Name::new("referee.test_suite"), rule: "suite/hardiness".into(), digest: "stand-in-digest-0001".into(), referee: referee.id, pool: 1_000 };
    assert_eq!(plans.refused(None, verbs::TEAM_START, &TeamStartArgs { task, pattern: "market".into(), lead_run: None, members: vec![ann.id, bo.id], referee: None }).word, words::TEAM_MALFORMED, "a market names its referee at the start");
    let started = team_of(&mut plans, task, "market", &[&ann, &bo], Some(terms.clone()));
    let team = started.team;
    let fixed = team_seen(&mut plans, task, team);
    assert_eq!((fixed.referee.clone(), fixed.started_by, fixed.ballots.len()), (Some(terms.clone()), owner, 0), "the referee stands, set by the proved caller, before any ballot");
    assert_eq!((fixed.share, fixed.bounty), (400, 200), "the shares are cut at the start");
    // A later change of the bounty key moves no share of a market that stands.
    match plans.vault.set(None, keys::MARKET_BOUNTY_SHARE, Value::Int(900)) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => drop(plans.vault.confirm_the_one_open_ask()),
        other => panic!("the Owner changes the key: {other:?}"),
    }
    // The same terms keep the first record; other terms at the lead's slot are refused and leave the referee as it was fixed.
    let same = team_of(&mut plans, task, "market", &[&ann, &bo], Some(terms.clone()));
    assert_eq!((same.team, same.already_stood), (team, true));
    let other = TeamStartArgs { task, pattern: "market".into(), lead_run: None, members: vec![ann.id, bo.id], referee: Some(RefereeTerms { rule: "suite/yield".into(), ..terms.clone() }) };
    assert_eq!(plans.refused(None, verbs::TEAM_START, &other).word, words::TEAM_TERMS_CHANGED, "the referee is not changed after the start");
    assert_eq!(team_seen(&mut plans, task, team).referee, Some(terms.clone()));
    let of_ann = submit(&mut plans, &ann, task, team, "the stock from the north slope");
    let of_bo = submit(&mut plans, &bo, task, team, "the stock from the river field");
    let verdict = |digest: &str, candidate: Id| RecordArgs { task, team, pick: Some(bo.id), score: Some(700), charged: Some(100), digest: Some(digest.into()), candidate: Some(candidate), run: Some(definition("a run of the referee")) };
    // A verdict checked against another contract than the one fixed at the start does not count, the referee's own included.
    assert_eq!(plans.refused(Some(&referee), verbs::TEAM_RECORD, &verdict("stand-in-digest-0002", of_bo)).word, words::TEAM_MALFORMED);
    // A verdict names the exact candidate it scored: another member's submission is not bo's.
    assert_eq!(plans.refused(Some(&referee), verbs::TEAM_RECORD, &verdict(&terms.digest, of_ann)).word, words::NOTHING_TO_PICK);
    // The referee's verdict on bo's own candidate under the fixed digest: its score and its charge are the caller's
    // word, and nothing hands the body what the referee's sealed run proved. It does not count; nothing is written.
    let before = plans.rows_of("plan.ballot");
    let unproved = plans.refused(Some(&referee), verbs::TEAM_RECORD, &verdict(&terms.digest, of_bo));
    assert_eq!(unproved.word, words::VERDICT_NOT_PROVED, "{}", unproved.why);
    assert_eq!((plans.rows_of("plan.ballot"), team_seen(&mut plans, task, team).pick), (before, None), "no score was taken on the caller's word");
    // A score from the lead is an override: logged beside the referee's result, with no score, and the award does not move.
    let overridden: Recorded = plans.done(None, verbs::TEAM_RECORD, &RecordArgs { task, team, pick: Some(ann.id), score: Some(999), charged: None, digest: None, candidate: None, run: None });
    assert_eq!((overridden.pick, overridden.closed), (None, false), "the award follows the referee, who scored nobody");
    let seen = team_seen(&mut plans, task, team);
    let logged: Vec<_> = seen.ballots.iter().filter(|ballot| ballot.sort == BallotSort::Override).collect();
    assert_eq!((logged.len(), logged[0].by, logged[0].member, logged[0].score), (1, owner, ann.id, None));
    assert_eq!((seen.pick, seen.ballots.iter().filter(|ballot| ballot.sort == BallotSort::Pick).count()), (None, 0));
    // One who may record and is neither the referee nor the lead scores nothing.
    assert_eq!(plans.refused(Some(&ann), verbs::TEAM_RECORD, &RecordArgs { task, team, pick: Some(ann.id), score: Some(1_000), charged: None, digest: None, candidate: None, run: None }).word, core_gate::words::OPENING_REQUIRED);
}

/// Sentence 8, at PROJECTS: two sibling projects in one world. The plan, its launch, the team, its ballot and a
/// workflow stand at the first. A reader whose only Grant is at the second, and one with no Grant, get none of
/// them from any read of the pack: where the reader holds the read (the sibling project) every read answers as
/// if the row were not there; at the project itself, and at the world around both, the Gate refuses for the
/// missing Grant before the body runs. A member of the first project reads them all.
#[test]
fn a_second_reader_with_no_grant_at_the_project_gets_no_plan_launch_team_or_ballot_from_any_read_of_the_pack() {
    let mut plans = Plans::open();
    let (orchard, vineyard) = (plans.vault.start_project("the orchard", project().world), plans.vault.start_project("the vineyard", project().world));
    assert!(orchard != vineyard && orchard.is_inside(&project()) && vineyard.is_inside(&project()) && !orchard.is_inside(&vineyard), "two sibling projects of one world");
    let (ann, bo, cy) = (plans.team_member("Ann"), plans.team_member("Bo"), plans.team_member("Cy"));
    let mut specs = vec![spec("build", "dig the trenches", &[])];
    specs[0].definition = Some(definition("first"));
    let plan = plans.vault.owner::<_, pack_work_planning::forms::Cut>(verbs::CUT, &cut_of("orchard relocation", None, specs), orchard).plan;
    let _: pack_work_planning::forms::Applied = plans.vault.owner(verbs::APPLY, &PlanRef { plan }, orchard);
    let _: Launched = proofs_host::decode(&proofs_host::done(plans.answer(None, verbs::LAUNCH, &LaunchArgs { plan, need: need() }, orchard), &verbs::LAUNCH).0);
    let task = plans.vault.owner::<_, pack_tasks::forms::Created>(pack_tasks::verbs::CREATE, &pack_tasks::forms::CreateArgs::line("name the new variety"), orchard).task;
    let team = plans.vault.owner::<_, TeamStarted>(verbs::TEAM_START, &TeamStartArgs { task, pattern: "vote".into(), lead_run: None, members: vec![ann.id, bo.id, cy.id], referee: None }, orchard).team;
    let _: BallotPut = proofs_host::decode(&proofs_host::done(plans.answer(Some(&ann), verbs::TEAM_VOTE, &VoteArgs { task, team, choice: bo.id }, orchard), &verbs::TEAM_VOTE).0);
    let draft = plans.saved_definition_at("Drafter", orchard);
    let workflow = plans.vault.owner::<_, pack_work_planning::forms::WorkflowSaved>(verbs::WORKFLOW_SAVE, &pack_work_planning::forms::WorkflowSaveArgs { workflow: None, expected_revision: 0, name: "the almanac chain".into(), definitions: vec![draft], forked_from: None }, orchard).workflow;
    let forecast = ForecastArgs { plan, unit: "tokens".into(), cap: None, left: None };
    let workflow_ref = pack_work_planning::forms::WorkflowRef { workflow, revision: 0 };
    // The rows are there for a member of the project: the authorized reads.
    let seen: pack_work_planning::forms::PlanSeen = proofs_host::decode(&proofs_host::done(plans.answer(Some(&ann), verbs::GET, &PlanRef { plan }, orchard), &verbs::GET).0);
    let team_read: TeamSeen = proofs_host::decode(&proofs_host::done(plans.answer(Some(&ann), verbs::TEAM_GET, &TeamRef { task, team }, orchard), &verbs::TEAM_GET).0);
    let quote: ForecastSeen = proofs_host::decode(&proofs_host::done(plans.answer(Some(&ann), verbs::FORECAST, &forecast, orchard), &verbs::FORECAST).0);
    let chain: pack_work_planning::forms::WorkflowSeen = proofs_host::decode(&proofs_host::done(plans.answer(Some(&ann), verbs::WORKFLOW_GET, &workflow_ref, orchard), &verbs::WORKFLOW_GET).0);
    assert_eq!((seen.launches.len(), seen.launches[0].children.len(), team_read.ballots.len(), quote.runs, chain.name.as_str()), (1, 1, 1, 1, "the almanac chain"));
    // The second reader: a member of the sibling project, and of nothing else. And one with no Grant at all.
    let sibling_reader = plans.member("Eve", Some(vineyard));
    let no_grant = plans.member("Fay", None);
    // Where she holds the pack's reads, at her own project, every read answers as if the row were not there.
    assert_eq!(refused(plans.answer(Some(&sibling_reader), verbs::GET, &PlanRef { plan }, vineyard)).word, words::NO_SUCH_PLAN);
    assert_eq!(refused(plans.answer(Some(&sibling_reader), verbs::FORECAST, &forecast, vineyard)).word, words::NO_SUCH_PLAN);
    assert_eq!(refused(plans.answer(Some(&sibling_reader), verbs::TEAM_GET, &TeamRef { task, team }, vineyard)).word, words::NO_SUCH_TEAM);
    assert_eq!(refused(plans.answer(Some(&sibling_reader), verbs::WORKFLOW_GET, &workflow_ref, vineyard)).word, words::NO_SUCH_WORKFLOW);
    // At the project itself and at the world around both: no Grant gives the read there, and the Gate says so.
    for reader in [&sibling_reader, &no_grant] {
        for place in [orchard, project()] {
            for answer in [plans.answer(Some(reader), verbs::GET, &PlanRef { plan }, place), plans.answer(Some(reader), verbs::FORECAST, &forecast, place), plans.answer(Some(reader), verbs::TEAM_GET, &TeamRef { task, team }, place), plans.answer(Some(reader), verbs::WORKFLOW_GET, &workflow_ref, place)] {
                let refusal = refused(answer);
                assert_eq!(refusal.word.as_str(), "grant.missing_power", "refused by the Gate for the missing Grant, not answered by the body: {}", refusal.why);
            }
        }
    }
}

/// Sentence 9: the erase. Its last clause (no verb leaves the Store, no project is minted, no Grant is given) is
/// read from the declaration in the pack's own tests.
#[test]
fn erasing_the_goals_task_erases_the_plan_and_its_launch_rows_and_erasing_a_task_erases_its_team_with_its_ballots() {
    let mut plans = Plans::open();
    let goal = plans.task(None, "move the orchard", Role::Goal);
    let mut specs = vec![spec("graft", "graft the medlar scions", &[])];
    specs[0].definition = Some(definition("first"));
    let plan = plans.cut(None, &cut_of("quince relocation", Some(goal), specs));
    plans.apply(None, plan);
    let _: Launched = plans.done(None, verbs::LAUNCH, &LaunchArgs { plan, need: need() });
    // Where the words and the rows sit before the erase: the check below can see them.
    assert!(plans.holding(b"quince relocation").contains(&"memory.record (plan.plan)".to_owned()));
    assert!(plans.holding(b"medlar").contains(&"memory.record (plan.plan)".to_owned()));
    assert_eq!((plans.rows_of("plan.mark"), plans.rows_of("plan.launch_row")), (1, 2), "the mark, and the launch's own row and the row of its one child");
    // The goal's task is a parent (the plan's tasks stand under it): since tasks declares its parent field, its erase
    // names the pick, here `cascade` (the whole subtree goes with it).
    let erase_picked = core_gate::core_body::part_a::memory::ERASE_PICKED;
    let args = postcard::to_allocvec(&(task_row(goal), Some(core_pack_api::ChildPick::Cascade))).expect("plain data");
    let frame = core_pack_api::ActInput { place: Some(project()), args, ..core_pack_api::ActInput::default() };
    let answer = plans.vault.owner_frame(erase_picked.clone(), frame, project());
    plans.vault.done_or_confirmed(answer, &erase_picked);
    plans.vault.ticks(8);
    for words in [&b"quince"[..], b"medlar"] {
        let holding = plans.holding(words);
        assert!(holding.is_empty(), "rows that still hold the erased plan's words: {holding:?}");
    }
    assert_eq!(pack_rows(&mut plans), 0, "no plan, no mark and no launch row is left");

    // A team and its ballots go with their task.
    let (ann, bo, cy) = (plans.team_member("Ann"), plans.team_member("Bo"), plans.team_member("Cy"));
    let task = plans.task(None, "name the new variety", Role::Task);
    let team = team_of(&mut plans, task, "vote", &[&ann, &bo, &cy], None).team;
    submit(&mut plans, &ann, task, team, "the name amber");
    let _: BallotPut = plans.done(Some(&bo), verbs::TEAM_VOTE, &VoteArgs { task, team, choice: ann.id });
    // The lead of a vote may vote too.
    let _: BallotPut = plans.done(None, verbs::TEAM_VOTE, &VoteArgs { task, team, choice: ann.id });
    let _: Recorded = plans.done(None, verbs::TEAM_RECORD, &RecordArgs { task, team, pick: Some(bo.id), score: None, charged: None, digest: None, candidate: None, run: None });
    assert_eq!((plans.rows_of("plan.team"), plans.rows_of("plan.ballot"), plans.rows_of("plan.submission")), (1, 4, 1), "a team, a submission (archived), two votes and a pick");
    assert!(plans.holding(b"the name amber").contains(&"memory.record (plan.submission)".to_owned()));
    plans.vault.erase(&task_row(task), project());
    assert!(plans.holding(b"the name amber").is_empty(), "the archived submission's words went with the task");
    assert_eq!(pack_rows(&mut plans), 0, "no team, no ballot and no submission is left, the archived one included");
}
