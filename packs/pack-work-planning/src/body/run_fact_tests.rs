// Run as an external test from the run_fact module's doctest. Nothing in
// the recording path replaces the Gate, task creation or dispatch.
#[path = "../../tests/plan/dispatch_fixture.rs"]
mod dispatch_fixture;
#[path = "../../tests/plan/harness.rs"]
mod harness;

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::memory::{MemoryCalls, RecordBody, RecordId, record_key};
use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
use core_pack_api::run_evidence::{PlanFact, ProducerFact};
use core_pack_api::{
    ActContext, Answer, BoundEnvelope, CompiledBody, CoreCalls, HookOutcome, HookPoint, InnerCall,
    Pin, PortAnswer, PortCall,
};
use harness::{Plans, cut_of, definition, need, spec};
use pack_work_planning::forms::{
    ForecastArgs, ForecastSeen, LaunchArgs, LaunchRow, Launched, MarkRow, PlanRecord, PlanState,
    RefereeTerms, TeamRow, TeamStartArgs, TeamStarted,
};
use pack_work_planning::{body, declaration, forecast, kinds, leans_on, verbs, words};
use proofs_host::{Build, Vault};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Log {
    facts: Vec<(Name, Id, PlanFact)>,
    calls: Vec<Name>,
}

#[derive(Clone, Default)]
struct Recorder(Arc<Mutex<Log>>);

struct Recording<'a> {
    log: &'a Recorder,
    verb: &'a Name,
    act: Id,
    core: &'a dyn CoreCalls,
}

impl CoreCalls for Recording<'_> {
    fn memory(&self) -> &dyn MemoryCalls {
        self.core.memory()
    }
    fn calling_pack(&self) -> Option<Name> {
        self.core.calling_pack()
    }
    fn called_by_a_body(&self) -> bool {
        self.core.called_by_a_body()
    }
    fn note_run_fact(&self, fact: ProducerFact) {
        let ProducerFact::Plan(fact) = fact else {
            panic!("not a plan fact")
        };
        self.log
            .0
            .lock()
            .unwrap()
            .facts
            .push((self.verb.clone(), self.act, fact));
    }
    fn call_verb(&self, name: &Name, args: &[u8]) -> InnerCall {
        self.log.0.lock().unwrap().calls.push(name.clone());
        self.core.call_verb(name, args)
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        unreachable!()
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        unreachable!()
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        unreachable!()
    }
    fn read_blob(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
        _: ByteRange,
    ) -> Result<Vec<u8>, Refusal> {
        unreachable!()
    }
}

impl CompiledBody for Recorder {
    fn pin(&self) -> Pin {
        declaration().pin()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        body().call(
            name,
            cx,
            view,
            input,
            &Recording {
                log: self,
                verb: name,
                act: cx.act,
                core,
            },
        )
    }
    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        body().hook(name, cx, view, point)
    }
}

impl Recorder {
    fn open(&self) -> Plans {
        let build = Build::default()
            .with_pack(pack_tasks::declaration(), pack_tasks::body())
            .with_pack(
                pack_agent_definitions::declaration(),
                pack_agent_definitions::body(),
            )
            .with_pack(dispatch_fixture::declaration(), dispatch_fixture::body())
            .with_pack(declaration(), self.clone());
        let mut vault = Vault::open(build);
        vault.install(&pack_tasks::declaration());
        vault.install(&pack_agent_definitions::declaration());
        vault.install(&dispatch_fixture::declaration());
        vault.install(&declaration());
        Plans { vault }
    }

    fn take(&self, calls: &[Name]) -> Vec<(Name, Id, PlanFact)> {
        let mut log = std::mem::take(&mut *self.0.lock().unwrap());
        let mut wanted = calls.to_vec();
        log.calls.sort();
        wanted.sort();
        assert_eq!(log.calls, wanted);
        log.facts
    }
}

fn row_at(plans: &mut Plans, key: RowKey) -> core_pack_api::rows::store::Row {
    plans
        .stored()
        .into_iter()
        .find(|(k, _)| *k == key)
        .unwrap()
        .1
}

fn source_act(plans: &mut Plans, basis: Id) -> Id {
    use core_gate::types::{Receipt, ReceiptId};
    let key = core_gate::commit::receipt_key(&ReceiptId(basis));
    row_at(plans, key).read_in_form::<Receipt>().unwrap().call.0
}

fn task_fact(plan: Id, task: Id) -> PlanFact {
    PlanFact {
        plan,
        task: Some(task),
        team: None,
        expected_spend: None,
    }
}

fn check_applied(plans: &mut Plans, recorder: &Recorder, plan: Id) -> Vec<Id> {
    let applied = plans.apply(None, plan);
    let notes = recorder.take(&[leans_on::TASKS_CREATE, leans_on::TASKS_CREATE]);
    let key = RowKey::new(
        kinds::MARK,
        [plan.to_stored().as_slice(), b"/applied"].concat(),
    );
    let stored = row_at(plans, key);
    let mark = stored.read_in_form::<MarkRow>().unwrap();
    assert_eq!(mark.state, PlanState::Applied);
    assert_eq!(mark.tasks, applied.tasks);
    assert_eq!(notes.len(), mark.tasks.len());
    let act = source_act(plans, stored.stamp.basis);
    for &task in &mark.tasks {
        assert!(notes.contains(&(verbs::APPLY, act, task_fact(mark.plan, task))));
    }
    let record = row_at(plans, record_key(RecordId(mark.plan)))
        .read::<RecordBody>()
        .unwrap();
    let bytes = core_pack_api::base::hex::decode_vec(&record.fields["cut"]).unwrap();
    let pinned: PlanRecord = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(pinned.choices.shape, "solo");
    assert_eq!(plans.apply(None, plan).made, 0);
    assert!(recorder.take(&[]).is_empty());
    mark.tasks
}

fn check_team(plans: &mut Plans, recorder: &Recorder, plan: Id, task: Id) {
    let lead = plans.lead("captain");
    let mut args = TeamStartArgs {
        task,
        pattern: "market".into(),
        members: vec![plans.team_member("iris").id, plans.team_member("sage").id],
        lead_run: Some(definition("unproved")),
        referee: Some(RefereeTerms {
            kind: Name::new("test.score"),
            referee: lead.id,
            rule: "private rule".into(),
            digest: "private digest".into(),
            pool: 415,
        }),
    };
    assert_eq!(
        plans.refused(Some(&lead), verbs::TEAM_START, &args).word,
        words::LEAD_RUN_NOT_PROVED
    );
    assert!(recorder.take(&[]).is_empty());
    args.lead_run = None;
    let started: TeamStarted = plans.done(Some(&lead), verbs::TEAM_START, &args);
    let notes = recorder.take(&[leans_on::TASKS_GET]);
    let key = RowKey::new(
        kinds::TEAM,
        [task.to_stored().as_slice(), b"/", &started.team.to_stored()].concat(),
    );
    let stored = row_at(plans, key);
    let team = stored.read_in_form::<TeamRow>().unwrap();
    assert_eq!(team.members, args.members);
    assert_eq!(team.pattern, "market");
    assert_eq!(team.lead_run, None);
    let fact = PlanFact {
        team: Some(team.team),
        ..task_fact(plan, team.task)
    };
    assert_eq!(
        notes,
        [(
            verbs::TEAM_START,
            source_act(plans, stored.stamp.basis),
            fact
        )]
    );
    let again: TeamStarted = plans.done(Some(&lead), verbs::TEAM_START, &args);
    assert!(again.already_stood);
    assert!(recorder.take(&[leans_on::TASKS_GET]).is_empty());
}

fn check_child(plans: &mut Plans, recorder: &Recorder, plan: Id, task: Id) -> Launched {
    let launched: Launched = plans.done(None, verbs::LAUNCH, &LaunchArgs { plan, need: need() });
    let notes = recorder.take(&[
        verbs::LAUNCH_OPEN,
        leans_on::TASKS_GET,
        leans_on::DISPATCH_SPAWN,
    ]);
    let [(verb, act, fact)] = notes.as_slice() else {
        panic!("expected one new child: {notes:?}")
    };
    assert_eq!(*verb, verbs::LAUNCH);
    assert_eq!(*fact, task_fact(plan, task));
    let key = RowKey::new(
        kinds::LAUNCH,
        [
            fact.plan.to_stored().as_slice(),
            b"/",
            &launched.launch.to_stored(),
            b"/",
            &act.to_stored(),
        ]
        .concat(),
    );
    let stored = row_at(plans, key);
    let row = stored.read_in_form::<LaunchRow>().unwrap();
    assert_eq!(
        row.children,
        [*launched.children.iter().find(|c| c.task == task).unwrap()]
    );
    launched
}

fn observations_follow_the_rows() {
    let recorder = Recorder::default();
    let mut plans = recorder.open();
    let mut first = spec("draft", "private draft", &[]);
    first.definition = Some(definition("first"));
    let mut second = spec("revise", "private revision", &["draft"]);
    second.definition = Some(definition("second"));
    let mut args = cut_of("private title", None, vec![second, first]);
    args.budget_ask = Some(271);
    let plan = plans.cut(None, &args);
    assert!(recorder.take(&[]).is_empty());
    let quote: ForecastSeen = plans.done(
        None,
        verbs::FORECAST,
        &ForecastArgs {
            plan,
            unit: forecast::UNIT_TOKENS.into(),
            cap: None,
            left: None,
        },
    );
    assert_eq!((quote.runs, quote.unpriced), (2, 2));
    assert!(recorder.take(&[]).is_empty());
    let tasks = check_applied(&mut plans, &recorder, plan);
    let first = check_child(&mut plans, &recorder, plan, tasks[1]);
    assert_eq!(first.waiting, 1);
    plans.finish(tasks[1]);
    let both = check_child(&mut plans, &recorder, plan, tasks[0]);
    assert_eq!(both.children.len(), 2);
    assert!(both.children.contains(&first.children[0]));
    let again: Launched = plans.done(None, verbs::LAUNCH, &LaunchArgs { plan, need: need() });
    assert_eq!(again, both);
    assert!(recorder.take(&[verbs::LAUNCH_OPEN]).is_empty());
    check_team(&mut plans, &recorder, plan, tasks[0]);
}
