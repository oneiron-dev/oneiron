//! Observe the real body under the Gate, including its nested launch.open.

// The plan integration fixture imports this library as an external crate. Use the
// existing standalone dispatch.spawn fixture with the same wire forms in lib tests.
#[path = "../../../pack-critic-review/tests/critic_review/fixtures.rs"]
mod dispatch_fixture;

use super::plan::{launch_children_key, launch_key, plan_key};
use super::{PlanBody, run_fact};
use crate::forecast::{AgentNode, ForecastItem, LineTerms, UNIT_TOKENS, state_forecast};
use crate::forms::*;
use crate::spend::{ExpectedSpend, UsdUnitPrice};
use crate::{kinds, verbs, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{MemoryCalls, RecordBody};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{BlobHash, ByteRange, Row, RowKey, View};
use core_pack_api::run_evidence::{PlanFact, ProducerFact};
use core_pack_api::{
    ActContext, Answer, BoundEnvelope, CompiledBody, CoreCalls, HookOutcome, HookPoint, InnerCall,
    Pin, PortAnswer, PortCall,
};
use proofs_host::{Build, Vault, refused};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

type Notes = Arc<Mutex<Vec<(Name, Id, PlanFact)>>>;

struct Recorder<'a> {
    core: &'a dyn CoreCalls,
    notes: &'a Notes,
    verb: &'a Name,
    act: Id,
}

impl CoreCalls for Recorder<'_> {
    fn note_run_fact(&self, fact: ProducerFact) {
        let ProducerFact::Plan(plan) = fact else {
            panic!("not a plan fact: {fact:?}")
        };
        self.notes
            .lock()
            .unwrap()
            .push((self.verb.clone(), self.act, plan));
    }
    fn memory(&self) -> &dyn MemoryCalls {
        self.core.memory()
    }
    fn calling_pack(&self) -> Option<Name> {
        self.core.calling_pack()
    }
    fn called_by_a_body(&self) -> bool {
        self.core.called_by_a_body()
    }
    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        self.core.call_verb(verb, input)
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        panic!("planning has no port calls")
    }
    fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
        self.core.fill_outcome(call)
    }
    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        self.core.stage_blob(bytes)
    }
    fn read_blob(
        &self,
        view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
        range: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        self.core.read_blob(view, row, hash, range)
    }
}

struct Observed(PlanBody, Notes);

impl CompiledBody for Observed {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(
        &self,
        verb: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let recorder = Recorder {
            core,
            notes: &self.1,
            verb,
            act: cx.act,
        };
        self.0.call(verb, cx, view, input, &recorder)
    }
    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.0.hook(hook, cx, view, point)
    }
}

fn open() -> (Vault, Notes) {
    let notes = Notes::default();
    let build = Build::default()
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
        .with_pack(
            pack_agent_definitions::declaration(),
            pack_agent_definitions::body(),
        )
        .with_pack(
            dispatch_fixture::dispatch(),
            dispatch_fixture::DispatchBody::new(),
        )
        .with_pack(crate::declaration(), Observed(crate::body(), notes.clone()));
    let mut vault = Vault::open(build);
    vault.install(&pack_tasks::declaration());
    vault.install(&pack_agent_definitions::declaration());
    vault.install(&dispatch_fixture::dispatch());
    vault.install(&crate::declaration());
    (vault, notes)
}

fn id(text: &str) -> Id {
    Id::of(Purpose::new("plan.tests"), &[text.as_bytes()])
}
fn place() -> Place {
    Place::whole_world(id("project"))
}
fn need() -> Name {
    Name::new("dispatch.need.work")
}

fn spec(key: &str) -> TaskSpec {
    TaskSpec {
        key: key.into(),
        line: format!("prepare {key}"),
        objective: String::new(),
        done_means: vec![],
        read_first: vec![],
        waits_on: vec![],
        type_ref: None,
        assignee: None,
        definition: Some(id(key)),
    }
}

fn cut(vault: &mut Vault, specs: Vec<TaskSpec>, shape: &str, width: u32) -> Id {
    let args = CutArgs {
        title: "private draft".into(),
        goal: None,
        role: tasks::Role::Task,
        specs,
        choices: Choices {
            shape: shape.into(),
            models: vec![],
            width,
        },
        budget_ask: Some(934),
        written_from: vec![],
        need: Some(need()),
    };
    vault.owner::<_, Cut>(verbs::CUT, &args, place()).plan
}

fn apply(vault: &mut Vault, plan: Id) -> Applied {
    vault.owner(verbs::APPLY, &PlanRef { plan }, place())
}

#[track_caller]
fn expect(notes: &Notes, verb: Name, plan: Id, tasks: &[Id], team: Option<Id>) -> Id {
    let entries = std::mem::take(&mut *notes.lock().unwrap());
    let act = entries.first().expect("expected an actual observation").1;
    let mut actual: Vec<_> = entries
        .into_iter()
        .map(|(name, source, fact)| {
            assert_eq!((&name, source), (&verb, act));
            fact
        })
        .collect();
    let mut wanted: Vec<_> = tasks
        .iter()
        .map(|&task| PlanFact {
            plan,
            task: Some(task),
            team,
            expected_spend: None,
        })
        .collect();
    actual.sort();
    wanted.sort();
    assert_eq!(actual, wanted);
    act
}

fn rows(vault: &mut Vault) -> BTreeMap<RowKey, Row> {
    let rows = vault.stored_rows().into_iter().collect();
    vault.reopen();
    rows
}

#[test]
fn applied_tasks_point_to_the_cut_and_mark_not_a_proposal_or_replay() {
    let (mut vault, notes) = open();
    let plan = cut(&mut vault, vec![spec("front"), spec("back")], "solo", 1);
    let quote: ForecastSeen = vault.owner(
        verbs::FORECAST,
        &ForecastArgs {
            plan,
            unit: UNIT_TOKENS.into(),
            cap: Some(81),
            left: Some(33),
        },
        place(),
    );
    assert_eq!((quote.runs, quote.unpriced), (2, 2));
    assert!(notes.lock().unwrap().is_empty());
    let made = apply(&mut vault, plan);
    assert_eq!(made.made, 2);
    expect(&notes, verbs::APPLY, plan, &made.tasks, None);
    let stored = rows(&mut vault);
    let key = RowKey::new(
        kinds::MARK,
        [plan.to_stored().as_slice(), b"/applied"].concat(),
    );
    let mark: MarkRow = stored[&key].read_in_form().unwrap();
    assert_eq!(
        (mark.plan, mark.state, mark.tasks),
        (plan, PlanState::Applied, made.tasks)
    );
    let record = stored[&plan_key(plan)].read::<RecordBody>().unwrap();
    let cut_bytes = hex::decode_vec(&record.fields["cut"]).unwrap();
    let pinned: PlanRecord = postcard::from_bytes(&cut_bytes).unwrap();
    assert_eq!(pinned.choices.shape, "solo");
    assert_eq!(apply(&mut vault, plan).made, 0);
    let other = PlanRef {
        plan: cut(&mut vault, vec![spec("draft")], "solo", 1),
    };
    let _: Withdrawn = vault.owner(verbs::WITHDRAW, &other, place());
    assert_eq!(
        refused(vault.owner_answer(verbs::APPLY, &other, place())).word,
        words::PLAN_WITHDRAWN
    );
    assert!(notes.lock().unwrap().is_empty());
}

#[test]
fn a_team_points_at_the_real_roster_not_a_claimed_run_or_pool() {
    let (mut vault, notes) = open();
    let plan = cut(&mut vault, vec![spec("contest")], "market:2", 2);
    let task = apply(&mut vault, plan).tasks[0];
    expect(&notes, verbs::APPLY, plan, &[task], None);
    let mut args = TeamStartArgs {
        task,
        pattern: "market".into(),
        lead_run: Some(id("claimed")),
        members: vec![id("east"), id("west")],
        referee: Some(RefereeTerms {
            kind: Name::new("test.suite"),
            rule: "test rule".into(),
            digest: "test digest".into(),
            referee: id("judge"),
            pool: 402,
        }),
    };
    assert_eq!(
        refused(vault.owner_answer(verbs::TEAM_START, &args, place())).word,
        words::LEAD_RUN_NOT_PROVED
    );
    assert!(notes.lock().unwrap().is_empty());
    args.lead_run = None;
    let started: TeamStarted = vault.owner(verbs::TEAM_START, &args, place());
    let team = started.team;
    expect(&notes, verbs::TEAM_START, plan, &[task], Some(team));
    let key = RowKey::new(
        kinds::TEAM,
        [task.to_stored().as_slice(), b"/", &team.to_stored()].concat(),
    );
    let row: TeamRow = rows(&mut vault)[&key].read_in_form().unwrap();
    assert_eq!((row.task, row.team, row.lead_run), (task, team, None));
    assert_eq!(row.pattern, args.pattern);
    assert_eq!(row.members, args.members);
    assert!(
        vault
            .owner::<_, TeamStarted>(verbs::TEAM_START, &args, place())
            .already_stood
    );
    let ordinary: pack_tasks::forms::Created = vault.owner(
        pack_tasks::verbs::CREATE,
        &pack_tasks::forms::CreateArgs::line("unrelated task"),
        place(),
    );
    args.task = ordinary.task;
    assert!(
        !vault
            .owner::<_, TeamStarted>(verbs::TEAM_START, &args, place())
            .already_stood
    );
    assert!(notes.lock().unwrap().is_empty());
}

#[test]
fn only_new_children_of_this_launch_act_are_matched() {
    let (mut vault, notes) = open();
    let mut last = spec("bind");
    last.waits_on.push("print".into());
    let plan = cut(&mut vault, vec![spec("print"), last], "solo", 1);
    let tasks = apply(&mut vault, plan).tasks;
    expect(&notes, verbs::APPLY, plan, &tasks, None);
    let launch = || LaunchArgs { plan, need: need() };
    let first: Launched = vault.owner(verbs::LAUNCH, &launch(), place());
    assert_eq!((first.children.len(), first.waiting), (1, 1));
    let act = expect(&notes, verbs::LAUNCH, plan, &tasks[..1], None);
    let stored = rows(&mut vault);
    let opening: LaunchRow = stored[&launch_key(plan, first.launch)]
        .read_in_form()
        .unwrap();
    assert!(opening.expected_units > 0);
    let row: LaunchRow = stored[&launch_children_key(plan, first.launch, act)]
        .read_in_form()
        .unwrap();
    assert_eq!(row.children, first.children);
    assert_eq!(row.children[0].task, tasks[0]);
    assert!(stored.contains_key(&RowKey::by_id(
        dispatch_fixture::CHILD,
        row.children[0].child
    )));
    let _: Launched = vault.owner(verbs::LAUNCH, &launch(), place());
    assert!(notes.lock().unwrap().is_empty());
    finish(&mut vault, tasks[0]);
    let second: Launched = vault.owner(verbs::LAUNCH, &launch(), place());
    assert_eq!(second.children.len(), 2);
    assert_eq!(second.children[0], first.children[0]);
    let act = expect(&notes, verbs::LAUNCH, plan, &tasks[1..], None);
    let row: LaunchRow = rows(&mut vault)[&launch_children_key(plan, second.launch, act)]
        .read_in_form()
        .unwrap();
    assert_eq!(row.children, second.children[1..]);
}

fn finish(vault: &mut Vault, task: Id) {
    use pack_tasks::forms::{AssignArgs, FinishArgs, Moved, TaskRef};
    let to = vault.owner_person().into();
    let _: Moved = vault.owner(pack_tasks::verbs::ASSIGN, &AssignArgs { task, to }, place());
    let _: Moved = vault.owner(pack_tasks::verbs::ACCEPT, &TaskRef { task }, place());
    let _: Moved = vault.owner(
        pack_tasks::verbs::FINISH,
        &FinishArgs {
            task,
            attempt: None,
            result: "printed".into(),
            behind: None,
            judged: None,
        },
        place(),
    );
}

#[test]
fn a_failed_spawn_leaves_no_match_and_a_single_unpriced_child_has_no_amount() {
    let (mut vault, notes) = open();
    let mut off = spec("off");
    off.definition = Some(dispatch_fixture::unknown_definition());
    let plan = cut(&mut vault, vec![spec("first"), off], "solo", 1);
    let tasks = apply(&mut vault, plan).tasks;
    expect(&notes, verbs::APPLY, plan, &tasks, None);
    assert_eq!(
        refused(vault.owner_answer(verbs::LAUNCH, &LaunchArgs { plan, need: need() }, place()))
            .word,
        dispatch_fixture::AGENT_OFF
    );
    assert!(notes.lock().unwrap().is_empty());
    let plan = cut(&mut vault, vec![spec("proof")], "solo", 1);
    let tasks = apply(&mut vault, plan).tasks;
    expect(&notes, verbs::APPLY, plan, &tasks, None);
    let single: Launched = vault.owner(verbs::LAUNCH, &LaunchArgs { plan, need: need() }, place());
    assert_eq!(single.children.len(), 1);
    expect(&notes, verbs::LAUNCH, plan, &tasks, None);
}

#[test]
fn a_complete_single_price_in_launch_units_is_attributable_but_a_total_is_not() {
    let price = UsdUnitPrice {
        usd_micros: 7,
        per_units: 1000,
    };
    let item = ForecastItem::Agent {
        nodes: vec![AgentNode {
            definition_ref: "one".into(),
            leaf: None,
            expected: ExpectedSpend::prior().priced(Some(price)),
        }],
    };
    let terms = LineTerms {
        cap: None,
        spendable: None,
    };
    let forecast =
        |count, unit| state_forecast(&vec![item.clone(); count], unit, &terms, 2, 0).unwrap();
    let one = forecast(1, UNIT_TOKENS);
    assert_eq!(
        run_fact::single_child_tokens(&one),
        Some(one.expected.units)
    );
    assert_eq!(
        run_fact::single_child_tokens(&forecast(2, UNIT_TOKENS)),
        None
    );
    assert_eq!(run_fact::single_child_tokens(&forecast(1, "")), None);
}
