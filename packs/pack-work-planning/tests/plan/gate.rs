//! One test per sentence of the pack's gate that can pass on the core as it is, named as the sentence. Sentence 3
//! in BOTH its halves and sentence 4 are NOT PASSED (need G55, one hold for a root of work that its children draw
//! from: a launch takes no hold, because a hold of its own would be settled as spent beside every child's own
//! charge), and so is the first half of 5 (G90, a check-in class of the pack's own). They have no test here; what
//! the pack does instead of sentence 3 (its own cap, no hold) is proved in `reading.rs`.

use super::dispatch_fixture::{self};
use super::harness::{Member, Plans, cut_of, definition, need, project, spec};
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use pack_work_planning::forms::{BallotPut, ForecastArgs, ForecastSeen, LaunchArgs, Launched, PlanRef, PlanState, SubmitArgs, TeamRef, TeamSeen, TeamStartArgs, TeamStarted, VoteArgs};
use pack_work_planning::{verbs, words};
use proofs_host::refused;

/// How many stored rows are the pack's own: a row of one of its tables, or a row of Memory's of one of its kinds.
fn pack_rows(plans: &mut Plans) -> usize {
    plans.stored().into_iter().filter(|(key, row)| key.table.as_str().starts_with("plan.") || row.kind.as_str().starts_with("plan.")).count()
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

fn submit(plans: &mut Plans, member: &Member, task: Id, team: Id, what: &str) -> Id {
    plans.done::<_, BallotPut>(Some(member), verbs::TEAM_SUBMIT, &SubmitArgs { task, team, result: what.into(), harness: String::new(), model: String::new(), bid: None }).ballot
}

fn team_seen(plans: &mut Plans, task: Id, team: Id) -> TeamSeen {
    plans.done(None, verbs::TEAM_GET, &TeamRef { task, team })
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
