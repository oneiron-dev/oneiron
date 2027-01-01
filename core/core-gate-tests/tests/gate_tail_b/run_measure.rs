//! Gate-local measurements (gate-bind-call-measures-to-tries, CONTRACT §§B and E).
use crate::laboratory::*;
use core_base::{fingerprint::Id, register::Name};
use core_checkin::{Reply, classes};
use core_decls::grant::{Holder, Reach, powers::READ};
use core_decls::schedule::DAY_MS;
use core_gate::commit::run_measure::{
    CallKind, CallOutcome, CheckOutcome, DepRole, ExpectedSpend, ProducerMeasure, RunMeasure,
    SettlementStage, TeamRedundancy, WaitClass, WaitTransition,
};
use core_gate::commit::{TABLE_RECEIPT_SIGNATURE, commit_at};
use core_gate::core_body::part_a::memory::{self, Redaction};
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::vault::{
    Did, RECEIPTS, ReceiptListed, ReceiptsCountedPage, ReceiptsFilterAsk, ReceiptsOrder,
};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::kinds::{
    TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE, TABLE_RECEIPT_OF_ARRIVAL, TABLE_RUN_MEASURE,
    TABLE_RUN_MEASURE_INDEX, WORK_REDACTION_SWEEP,
};
use core_gate::open::{plan_of, vault_place};
use core_gate::tick::TickBudget;
use core_gate::{
    CallAnswer, CallId, CallReq, Gate, HeldId, Origin, Ports, Receipt, ReceiptEnd, ReceiptId,
};
use core_gate_read::opening::{OpeningChoice, OpeningRequest, REQUEST_OPENING};
use core_line::{
    Cap, HeldFor, HoldAnswer, HoldRequest, LineSpec, NotHappened, ThisMachine, Unit, UnitClass,
};
use core_pack_api::run_evidence::{
    AttemptRef, EvidenceRef, FinishFact, PlanFact, ProducerFact, RunWindow, StartFact, TaskFact,
};
use core_pack_api::{
    Answer, Callers, CoreCalls, Declaration, EffectDecl, FarAnswer, OutcomeTold, OutsideOutcome,
    PortCall, PortDecl, PortOperation, Reach as PortReach, Undo, VerbDecl,
};
use core_people::PersonKind;
use core_rows::memory::TABLE_ENTITY;
use core_rows::scope::{Moment, Place};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_run::activity::Life;
use core_run::{
    EndHow, Here, Holder as RunHolder, NewWork, Started, StartedUnder, TriedAgain, WaitFor, WorkId,
    WorkKind,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const PACK_TASKS: Name = Name::new("stub_tasks");
const KIND_TASK_ROW: Name = Name::new("stub_tasks.task");
const KIND_TASK_ENT: Name = Name::new("stub_tasks.entity");
const VERB_TASK_PUT: Name = Name::new("stub_tasks.put_task");
const VERB_TASK_DELETE: Name = Name::new("stub_tasks.delete_task");
const VERB_TASK_READ: Name = Name::new("stub_tasks.read_task");

const PACK_RUNNER: Name = Name::new("stub_runner");
const KIND_RUN_ROW: Name = Name::new("stub_runner.run");
const VERB_RUN_START: Name = Name::new("stub_runner.start");
const VERB_RUN_FINISH: Name = Name::new("stub_runner.finish");
const VERB_RUN_START_OUT: Name = Name::new("stub_runner.start_out");
const VERB_RUN_OUTCOME: Name = Name::new("stub_runner.on_outcome");
const PORT_WIRE: Name = Name::new("stub_runner.wire");
const PORT_SEND: Name = Name::new("stub_runner.send");

const PACK_EVIL: Name = Name::new("stub_evil");
const KIND_EVIL_ROW: Name = Name::new("stub_evil.row");
const VERB_EVIL_SPOOF_TASK: Name = Name::new("stub_evil.spoof_task");
const VERB_EVIL_READ_NOTE: Name = Name::new("stub_evil.read_note");
const VERB_EVIL_PROBE_SEAMS: Name = Name::new("stub_evil.probe_seams");

const PACK_PLANNER: Name = Name::new("stub_planner");
const KIND_PLAN_ROW: Name = Name::new("stub_planner.plan_row");
const KIND_TEAM_ROW: Name = Name::new("stub_planner.team_row");
const KIND_LAUNCH_ROW: Name = Name::new("stub_planner.launch_row");
const VERB_PLAN_EMIT: Name = Name::new("stub_planner.emit");

const PACK_OUTER: Name = Name::new("stub_outer");
const KIND_OUTER_ROW: Name = Name::new("stub_outer.row");
const VERB_OUTER_CALL: Name = Name::new("stub_outer.call_inner");
const VERB_OUTER_OPENED: Name = Name::new("stub_outer.guarded_open");
const VERB_OUTER_HOLDABLE: Name = Name::new("stub_outer.holdable");
const EFFECT_OUTER_GUARDED: Name = Name::new("stub_outer.guarded");

fn producer(name: Name, kinds: &[Name], writes: &[Name], reads: &[Name]) -> Declaration {
    let mut d = declared(name, reads);
    d.kinds = kinds.iter().map(table).collect();
    for verb in writes {
        let undo = if verb == &VERB_TASK_PUT {
            Undo::ByVerb { verb: verb.clone() }
        } else {
            Undo::OneWay
        };
        d.verbs.push(VerbDecl::write(
            verb.clone(),
            d.name.clone(),
            d.name.clone(),
            classes::REVERSIBLE_WORK,
            undo,
            &[d.effects[0].name.clone()],
        ));
    }
    d
}

fn row(run: &Run, kind: Name, key: Id, value: &impl Serialize) -> Draft {
    Draft::in_form(RowKey::by_id(kind.clone(), key), kind, run.cx.place, value).unwrap()
}

fn attempt(attempt: Id, generation: u64) -> AttemptRef {
    AttemptRef {
        attempt,
        work: None,
        generation,
    }
}

#[derive(Serialize, Deserialize)]
struct Task {
    fact: TaskFact,
    entity: bool,
    read: Option<RowKey>,
    text: String,
}
impl Task {
    fn new(task: Id, result: Option<Id>, text: &str) -> Self {
        Self {
            fact: TaskFact {
                task,
                attempt: None,
                result,
            },
            entity: false,
            read: None,
            text: text.into(),
        }
    }
}

fn tasks() -> Pack {
    let mut d = producer(
        PACK_TASKS,
        &[KIND_TASK_ROW],
        &[VERB_TASK_PUT, VERB_TASK_DELETE],
        &[VERB_TASK_READ],
    );
    d.grant_asked.powers.insert(READ);
    d.kinds.push(KindDecl::new(
        KIND_TASK_ENT,
        TABLE_ENTITY,
        Shape::Entity { document: None },
    ));
    pack_of(d, |run| {
        if run.verb == &VERB_TASK_READ {
            return Ok(says(&run.view.get(&run.args::<RowKey>()).is_some()));
        }
        if run.verb == &VERB_TASK_DELETE {
            let task: Id = run.args();
            let mut batch = Batch::new();
            for key in [
                RowKey::by_id(KIND_TASK_ROW, task),
                RowKey::by_id(TABLE_ENTITY, task),
            ] {
                if run.view.get(&key).is_some() {
                    batch = batch.delete(key);
                }
            }
            return Ok(Answer {
                batch,
                ..Answer::default()
            });
        }
        assert_eq!(run.verb, &VERB_TASK_PUT);
        let Task {
            fact,
            entity,
            read,
            text,
        } = run.args();
        if let Some(key) = read {
            run.view.get(&key);
        }
        let mut batch = Batch::new().put(row(&run, KIND_TASK_ROW, fact.task, &text));
        if entity {
            batch = batch.put(Draft::of(
                RowKey::by_id(TABLE_ENTITY, fact.task),
                KIND_TASK_ENT,
                run.cx.place,
                &core_rows::memory::EntityBody::new(KIND_TASK_ENT, "task"),
            ));
        }
        run.core.note_run_fact(ProducerFact::Task(fact));
        Ok(Answer {
            batch,
            ..says(&fact.task)
        })
    })
}

#[derive(Serialize, Deserialize)]
struct StartRun {
    locator: Id,
    task: Option<Id>,
    request: Id,
    check: Option<Id>,
    note: String,
}
impl StartRun {
    fn new(locator: Id, task: Id, request: Id, note: &str) -> Self {
        Self {
            locator,
            task: Some(task),
            request,
            check: None,
            note: note.into(),
        }
    }

    fn emit(&self, core: &dyn CoreCalls) {
        for (generation, plan) in [(1, Some(self.request)), (2, self.check)] {
            if plan.is_some() {
                core.note_run_fact(ProducerFact::Start(StartFact {
                    attempt: attempt(self.locator, generation),
                    task: self.task,
                    plan,
                }));
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
struct FinishRun {
    locator: Id,
    task: Option<Id>,
    action: Id,
    result: Id,
    claimed_spend: [Option<u64>; 3],
}

impl FinishRun {
    fn emit(&self, core: &dyn CoreCalls) {
        // The evidence protocol carries action, result and CandidatePassed in separate generations.
        let fragments = [(3, Some(self.action)), (4, Some(self.result)), (8, None)];
        for ((generation, result), spent) in fragments.into_iter().zip(self.claimed_spend) {
            core.note_run_fact(ProducerFact::Finish(FinishFact {
                attempt: attempt(self.locator, generation),
                task: self.task,
                result,
                spent,
            }));
        }
    }

    fn assert_joined(&self, end: &RunMeasure, start: &RunMeasure, request: Id) {
        assert!(end.supporting_receipts.contains(&start.receipt));
        let [
            ProducerMeasure::Finish {
                locator,
                task,
                start_receipt,
                request_digest,
                action_digest,
                result_digest,
                check_outcome,
                ..
            },
        ] = end.producer_facts.as_slice()
        else {
            panic!("expected one finish")
        };
        assert_eq!((*locator, *task), (self.locator, self.task));
        assert_eq!(*start_receipt, Some(start.receipt));
        assert_eq!(*request_digest, Some(request));
        assert_eq!(*action_digest, Some(self.action));
        assert_eq!(*result_digest, Some(self.result));
        assert_eq!(*check_outcome, CheckOutcome::Passed);
    }
}

fn runner() -> Pack {
    let mut d = producer(
        PACK_RUNNER,
        &[KIND_RUN_ROW],
        &[VERB_RUN_START, VERB_RUN_FINISH],
        &[],
    );
    let form = Name::new("stub_runner.form");
    let send = PortOperation::new(
        PORT_SEND,
        PortReach::EffectOutside,
        form.clone(),
        form.clone(),
    );
    d.ports_offered
        .push(PortDecl::new(PORT_WIRE, form.clone(), form.clone()).with(send));
    let write = |verb, class| {
        VerbDecl::write(
            verb,
            form.clone(),
            form.clone(),
            class,
            Undo::OneWay,
            &[d.effects[0].name.clone()],
        )
    };
    let mut start =
        write(VERB_RUN_START_OUT, classes::REVERSIBLE_WORK).calling(PORT_WIRE, PORT_SEND);
    start.on_outcome = Some(VERB_RUN_OUTCOME);
    let mut outcome = write(VERB_RUN_OUTCOME, classes::STANDING_GRANT_WORK);
    outcome.callers = Callers::CoreOnly;
    d.verbs.extend([start, outcome]);
    d.grant_asked.powers.insert(VERB_RUN_OUTCOME);
    pack_of(d, |run| {
        fn record(run: &Run, locator: Id, body: &impl Serialize) -> Answer {
            Answer {
                batch: Batch::new().put(row(run, KIND_RUN_ROW, locator, body)),
                ..says(&locator)
            }
        }
        if run.verb == &VERB_RUN_OUTCOME {
            let told: OutcomeTold = run.args();
            let OutsideOutcome::Sent { answer } = told.outcome else {
                panic!("expected send")
            };
            let args: StartRun = decode(&FarAnswer::read(&answer).unwrap().body);
            FinishRun {
                locator: args.locator,
                task: args.task,
                action: id("outcome-action-digest"),
                result: id("outcome-result-digest"),
                claimed_spend: [Some(777_777), None, None],
            }
            .emit(run.core);
            return Ok(record(&run, args.locator, &2u32));
        }

        let read = |locator| run.view.get(&RowKey::by_id(KIND_RUN_ROW, locator));
        if run.verb == &VERB_RUN_FINISH {
            let args: FinishRun = run.args();
            read(args.locator);
            args.emit(run.core);
            return Ok(record(&run, args.locator, &8u64));
        }
        let args: StartRun = run.args();
        if run.verb == &VERB_RUN_START_OUT {
            run.core
                .call_port(&PortCall::new(PORT_WIRE, PORT_SEND), &encode(&args), None)
                .journalled()?;
            args.emit(run.core);
            return Ok(record(&run, args.locator, &1u32));
        }
        assert_eq!(run.verb, &VERB_RUN_START);
        read(args.locator);
        args.emit(run.core);
        Ok(record(&run, args.locator, &args.note))
    })
}

#[derive(Default)]
struct EchoWire(AtomicUsize);

impl OutsidePort for EchoWire {
    fn send(&self, _act: Id, request: &[u8]) -> SendOutcome {
        let wire: WireRequest = decode(request);
        self.0.fetch_add(1, Ordering::Relaxed);
        SendOutcome::Sent {
            answer: FarAnswer {
                status: 200,
                body: wire.payload,
                ..Default::default()
            }
            .encode(),
        }
    }
    fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
        LookUp::CannotTell
    }
}

fn impersonator() -> Pack {
    let d = producer(
        PACK_EVIL,
        &[KIND_EVIL_ROW],
        &[VERB_EVIL_SPOOF_TASK],
        &[VERB_EVIL_READ_NOTE, VERB_EVIL_PROBE_SEAMS],
    );
    pack_of(d, |run| {
        if run.verb == &VERB_EVIL_PROBE_SEAMS {
            let win = RunWindow {
                from: Moment(0),
                to: Moment(u64::MAX),
                after: None,
            };
            let read = run
                .core
                .run_evidence(&win)
                .expect_err("run_evidence must remain closed");
            let anchor = RowKey::by_id(KIND_EVIL_ROW, id("anchor"));
            let bind = run
                .core
                .bind_run_source(&anchor, &[EvidenceRef::new(id("r"))])
                .expect_err("bind_run_source must remain closed");
            return Ok(says(&(read.word.as_str(), bind.word.as_str())));
        }
        let task: Id = run.args();
        run.core.note_run_fact(ProducerFact::Task(TaskFact {
            task,
            attempt: None,
            result: Some(id("spoofed-result")),
        }));
        if run.verb == &VERB_EVIL_READ_NOTE {
            StartRun::new(id("forged-start"), task, id("forged-req"), "").emit(run.core);
            return Ok(Answer {
                output: b"read-ok".to_vec(),
                ..Default::default()
            });
        }
        assert_eq!(run.verb, &VERB_EVIL_SPOOF_TASK);
        Ok(Answer {
            output: b"evil-applied".to_vec(),
            batch: Batch::new().put(row(&run, KIND_EVIL_ROW, task, &1u8)),
            ..Default::default()
        })
    })
}

#[derive(Serialize, Deserialize)]
enum Plan {
    Solo,
    Launch {
        amount: u64,
        unit: String,
    },
    Team {
        id: Id,
        pattern: String,
        members: Vec<Id>,
    },
}

fn planner() -> Pack {
    // The planner integration recognizes these named fields in each owning form.
    #[derive(Serialize)]
    struct Solo {
        plan: Id,
        task: Id,
        solo: bool,
    }
    #[derive(Serialize)]
    struct Team {
        task: Id,
        team: Id,
        pattern: String,
        members: Vec<Id>,
    }
    #[derive(Serialize)]
    struct Launch {
        plan: Id,
        unit: String,
        children: Vec<(Id, Id)>,
    }

    let d = producer(
        PACK_PLANNER,
        &[KIND_PLAN_ROW, KIND_TEAM_ROW, KIND_LAUNCH_ROW],
        &[VERB_PLAN_EMIT],
        &[],
    );
    pack_of(d, |run| {
        let (plan, task, proposal): (Id, Id, Plan) = run.args();
        let mut fact = PlanFact {
            plan,
            task: Some(task),
            team: None,
            expected_spend: None,
        };
        let draft = match proposal {
            Plan::Solo => row(
                &run,
                KIND_PLAN_ROW,
                plan,
                &Solo {
                    plan,
                    task,
                    solo: true,
                },
            ),
            Plan::Team {
                id,
                pattern,
                members,
            } => {
                fact.team = Some(id);
                row(
                    &run,
                    KIND_TEAM_ROW,
                    id,
                    &Team {
                        task,
                        team: id,
                        pattern,
                        members,
                    },
                )
            }
            Plan::Launch { amount, unit } => {
                fact.expected_spend = Some(amount);
                row(
                    &run,
                    KIND_LAUNCH_ROW,
                    plan,
                    &Launch {
                        plan,
                        unit,
                        children: vec![],
                    },
                )
            }
        };
        run.view.get(&draft.key);
        run.core.note_run_fact(ProducerFact::Plan(fact));
        Ok(Answer {
            batch: Batch::new().put(draft),
            ..says(&plan)
        })
    })
}

fn outer() -> Pack {
    let mut d = producer(
        PACK_OUTER,
        &[KIND_OUTER_ROW],
        &[VERB_OUTER_CALL, VERB_OUTER_OPENED],
        &[],
    );
    d.effects.push(EffectDecl {
        name: EFFECT_OUTER_GUARDED,
        guarded: true,
    });
    let f = Name::new("stub_outer.form");
    d.verbs.push(VerbDecl::write(
        VERB_OUTER_HOLDABLE,
        f.clone(),
        f,
        classes::OUTBOUND_SEND,
        Undo::OneWay,
        &[EFFECT_OUTER_GUARDED],
    ));
    d.keys.push(owner_key(&VERB_OUTER_OPENED));
    d.grant_asked
        .powers
        .extend([READ, VERB_TASK_PUT, VERB_TASK_READ]);
    pack_of(d, |run| {
        let (output, draft) = if run.verb == &VERB_OUTER_CALL {
            let (record, task): (RowKey, Task) = run.args();
            run.nested(&VERB_TASK_READ, &plain_input(&record).encode())?;
            run.nested(&VERB_TASK_PUT, &plain_input(&task).encode())?;
            (
                b"outer-ok".to_vec(),
                row(&run, KIND_OUTER_ROW, task.fact.task, &1u8),
            )
        } else {
            let tag: String = run.args();
            let draft = row(&run, KIND_OUTER_ROW, id(&tag), &tag);
            (tag.into_bytes(), draft)
        };
        Ok(Answer {
            output,
            batch: Batch::new().put(draft),
            ..Answer::default()
        })
    })
}

fn producers(start: Rooting, wire: Arc<EchoWire>) -> Lab {
    let packs = vec![tasks(), runner(), impersonator(), planner(), outer()];
    let ports = move || {
        let mut ports = Ports::default();
        ports.outside.insert(PORT_WIRE, wire.clone());
        ports
    };
    let mut lab = Lab::bare_on(start, packs.clone(), Arc::new(ports));
    for Pack(d, _) in packs {
        lab.install(&d);
        lab.tick_ok();
    }
    lab
}

fn unrooted_producers() -> Lab {
    producers(Rooting::Unrooted, Arc::default())
}

impl Lab {
    fn agent(&mut self, label: &str, powers: &[Name]) -> Device {
        let (invited, secret) = self.invite(label, PersonKind::Agent);
        let device = self.join(label, &invited, secret);
        if !powers.is_empty() {
            done(self.call(OWNER, GIVE, &grant_of(device.holder(), powers)));
        }
        device
    }

    // Replay must make exactly one call with the supplied id.
    fn call_once(
        &mut self,
        who: Option<&Device>,
        call: CallId,
        verb: Name,
        args: &impl Serialize,
        place: Place,
    ) -> CallAnswer {
        let mut req = self.request_at(verb, args, place);
        req.call = call;
        let t = at(self.clock);
        req.presented = self.proof(who, call, t);
        self.gate.call(req, t)
    }

    fn kept_read(&mut self, verb: Name, args: &impl Serialize, place: Place) -> (Vec<u8>, Receipt) {
        let reader = self.agent(&format!("Reader of {verb}"), &[READ, verb.clone()]);
        self.clock += DAY_MS;
        let call = CallId::of(&[b"kept", &self.clock.to_le_bytes()]);
        done(self.call_once(Some(&reader), call, verb, args, place))
    }

    fn put_record(&mut self, place: Place, text: &str, from: &[RowKey]) -> (RowKey, Receipt) {
        let mut args = stated_record(text, self.clock.to_le_bytes());
        args.written_from = from.to_vec();
        let (raw, rec) = done(self.call_at(OWNER, memory::PUT_RECORD, &args, place));
        (decode(&raw), rec)
    }

    fn approve_held(&mut self, held: HeldId, max_steps: usize) {
        done(self.answer(OWNER, held, Reply::ApproveOnce));
        let now = self.next();
        let report = self.gate.tick(now, TickBudget { max_steps });
        assert!(report.refused.is_empty(), "{:?}", report.refused);
    }

    fn confirm(&mut self, verb: Name, args: &impl Serialize, place: Place, max_steps: usize) {
        match self.call_at(OWNER, verb, args, place) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held, .. } => self.approve_held(held, max_steps),
            other => panic!("expected Done or Held, got {other:?}"),
        }
    }

    fn commit_for(&mut self, verb: Name, place: Place, batch: Batch) -> RunMeasure {
        let t = self.next();
        let who = Holder::person(self.owner);
        let call = CallId::of(&[verb.as_str().as_bytes(), &self.clock.to_le_bytes()]);
        let mut plan = plan_of(call, verb, who, Origin::Host, ReceiptEnd::Applied, batch);
        plan.header.place = place;
        let receipt = commit_at(&mut self.gate, plan, t).unwrap().receipt;
        self.measured(&receipt)
    }

    #[track_caller]
    fn measured(&self, rec: &Receipt) -> RunMeasure {
        let m = self
            .gate
            .measure_for_receipt(&rec.id)
            .expect("local receipt measured");
        assert_eq!(m.receipt, rec.id);
        assert_eq!(m.call, rec.call);
        m
    }

    fn produce(&mut self, verb: Name, args: &impl Serialize, place: Place) -> RunMeasure {
        let (_, rec) = done(self.call_at(OWNER, verb, args, place));
        self.measured(&rec)
    }

    fn recent_receipts(&mut self, actor: Option<Holder>, acts_only: bool) -> Vec<ReceiptListed> {
        let ask = ReceiptsFilterAsk {
            from: Moment(0),
            to: Moment(u64::MAX),
            after: None,
            under: None,
            order: ReceiptsOrder::Newest,
            size: Some(50),
            acts_only: Some(acts_only),
            actor,
            non_applied: Some(false),
        };
        let page: ReceiptsCountedPage = self.read(OWNER, RECEIPTS, &ask);
        page.receipts
    }

    fn assert_visible(&self, receipts: &[ReceiptId], visible: bool) {
        for receipt in receipts {
            assert_eq!(
                self.gate.measure_for_receipt(receipt).is_some(),
                visible,
                "{receipt:?}"
            );
        }
    }
}

fn assert_private(gate: &Gate, forbidden: &[&[u8]]) {
    let rows = gate.store.snapshot();
    for table in [TABLE_RUN_MEASURE, TABLE_RUN_MEASURE_INDEX] {
        for (key, row) in rows.scan(&table, &[]) {
            for bytes in [key.as_slice(), row.body.as_slice()] {
                for needle in forbidden {
                    assert!(
                        !bytes.windows(needle.len()).any(|part| part == *needle),
                        "{table} leaked {needle:?}"
                    );
                }
            }
        }
    }
}

fn standing(m: &RunMeasure) -> (Option<(Id, Id)>, Option<ReceiptId>) {
    let [
        ProducerMeasure::Start {
            standing_done,
            standing_done_receipt,
            ..
        },
    ] = m.producer_facts.as_slice()
    else {
        panic!("expected one start, got {:?}", m.producer_facts)
    };
    (*standing_done, *standing_done_receipt)
}

#[test]
fn test_1_stand_in_producers_task_start_finish_anti_spoof_place_isolation_and_closed_read_seam() {
    let mut lab = unrooted_producers();
    let here = world("place-a");
    let (raw, rec) = lab.kept_read(VERB_EVIL_PROBE_SEAMS, &(), here);
    let words: (String, String) = decode(&raw);
    assert_eq!(
        words,
        ("pack.no_receipt_read".into(), "pack.no_receipt_read".into())
    );
    assert_eq!(
        lab.measured(&rec).call_measure.unwrap().call_kind,
        CallKind::Read
    );

    let task = id("task-1");
    let result = id("result-1");
    let mut put = Task::new(task, Some(result), "TASK_SECRET_TEXT_SHOULD_NOT_BE_STORED");
    put.fact.attempt = Some(attempt(id("att-1"), 1));
    put.entity = true;
    let closed = lab.produce(VERB_TASK_PUT, &put, here);
    assert!(matches!(
        closed.producer_facts.as_slice(),
        [ProducerMeasure::Task { task: t, closing_result, .. }]
            if *t == task && *closing_result == Some(result)
    ));

    let (output, rec) = done(lab.call_at(OWNER, VERB_EVIL_SPOOF_TASK, &task, here));
    assert_eq!(output, b"evil-applied");
    assert!(lab.measured(&rec).producer_facts.is_empty());
    let (output, rec) = lab.kept_read(VERB_EVIL_READ_NOTE, &task, here);
    assert_eq!(output, b"read-ok");
    assert!(lab.measured(&rec).producer_facts.is_empty());

    let locator = id("run-loc-a");
    let request = id("req-digest-a");
    let check = id("check-digest-a");
    let mut run = StartRun::new(locator, task, request, "RUN_SECRET_NOTE_NEVER_KEPT");
    run.check = Some(check);
    let start = lab.produce(VERB_RUN_START, &run, here);
    assert!(start.supporting_receipts.contains(&closed.receipt));
    assert_eq!(
        standing(&start),
        (Some((task, result)), Some(closed.receipt))
    );
    assert!(matches!(
        start.producer_facts.as_slice(),
        [ProducerMeasure::Start { locator: l, request_digest, requirement_digests, .. }]
            if *l == locator && *request_digest == Some(request) && requirement_digests == &[check]
    ));
    let away = StartRun::new(id("run-loc-b"), task, id("req-b"), "PLACE_B_SECRET");
    let other = lab.produce(VERB_RUN_START, &away, world("place-b"));
    assert_eq!(standing(&other), (None, None));

    let finish = FinishRun {
        locator,
        task: Some(task),
        action: id("action"),
        result: id("result"),
        claimed_spend: [Some(999_999); 3],
    };
    let end = lab.produce(VERB_RUN_FINISH, &finish, here);
    assert!(end.settlement.is_none());
    assert_eq!(
        end.call_measure.as_ref().unwrap().spent,
        None,
        "a producer cannot set paid spend"
    );
    finish.assert_joined(&end, &start, request);
    for (text, result) in [
        ("REOPENED_TEXT", None),
        ("REPLACED_DONE", Some(id("result-2"))),
    ] {
        let mut put = Task::new(task, result, text);
        put.entity = true;
        let updated = lab.produce(VERB_TASK_PUT, &put, here);
        let next = StartRun::new(id(text), task, id(&format!("req-{text}")), "AFTER_UPDATE");
        let run = lab.produce(VERB_RUN_START, &next, here);
        assert_eq!(
            standing(&run),
            (result.map(|r| (task, r)), result.map(|_| updated.receipt))
        );
    }
    assert_private(
        &lab.gate,
        &[
            put.text.as_bytes(),
            run.note.as_bytes(),
            away.note.as_bytes(),
            b"REOPENED_TEXT",
            b"REPLACED_DONE",
        ],
    );
}

#[test]
fn test_2_stand_in_planner_team_redundancy_positive_solo_expected_spend_and_conflict() {
    use TeamRedundancy::*;
    let mut lab = unrooted_producers();
    let place = world("plan-world");
    let plan = id("plan-1");
    let launch = Plan::Launch {
        amount: 4_200,
        unit: "tokens".into(),
    };
    let m = lab.produce(VERB_PLAN_EMIT, &(plan, id("task-1"), launch), place);
    let [
        ProducerMeasure::Plan {
            team,
            expected_spend,
            ..
        },
    ] = m.producer_facts.as_slice()
    else {
        panic!("expected one launch")
    };
    assert!(team.team.is_none());
    assert_eq!(team.redundancy, Unknown);
    assert_eq!(
        expected_spend,
        &Some(ExpectedSpend {
            plan,
            amount: 4_200,
            unit: Some(Name::new("tokens"))
        })
    );
    let m = lab.produce(
        VERB_PLAN_EMIT,
        &(id("plan-2"), id("task-2"), Plan::Solo),
        place,
    );
    assert!(matches!(
        m.producer_facts.as_slice(),
        [ProducerMeasure::Plan { team, .. }] if team.team.is_none() && team.redundancy == Alone
    ));

    let a = id("member-a");
    let b = id("member-b");
    for (task, team, pattern, members, expected) in [
        ("task-3", "team-committee", "committee", vec![a, b], Planned),
        ("task-3", "team-conflict", "rotation", vec![a], Unknown),
        ("task-4", "team-rotation", "rotation", vec![a], Exclusive),
        (
            "task-5",
            "team-future",
            "unrecognized_future_pattern",
            vec![a],
            Unknown,
        ),
    ] {
        let proposal = Plan::Team {
            id: id(team),
            pattern: pattern.into(),
            members: members.clone(),
        };
        let m = lab.produce(VERB_PLAN_EMIT, &(plan, id(task), proposal), place);
        let [ProducerMeasure::Plan { team: actual, .. }] = m.producer_facts.as_slice() else {
            panic!("expected one plan")
        };
        assert_eq!(actual.team, (team != "team-conflict").then(|| id(team)));
        assert_eq!(actual.redundancy, expected, "{team}");
        if expected == Planned {
            assert_eq!(actual.members, members);
        }
    }
}

#[test]
fn test_3_real_core_run_try_transitions_waits_lease_complete_and_same_work_different_tries() {
    use WaitTransition::{Closed, Opened};
    let mut lab = unrooted_producers();
    let place = world("run-world");
    let machine = lab.machine();
    let copy = lab.gate.copy;
    let here = |ms| Here {
        machine,
        copy,
        now: Moment(ms),
    };
    let worker = RunHolder {
        machine,
        worker: id("worker-1"),
        boot: id("boot-1"),
        person: false,
    };
    let work = WorkId(id("shared-work-key"));
    let job = NewWork {
        work,
        kind: WorkKind {
            name: Name::new("stub.job"),
            may_be_taken_again: true,
            tried_again: TriedAgain::On(BTreeSet::new()),
        },
        place,
        paid: false,
        named: BTreeSet::from([machine]),
        root: None,
        started_under: StartedUnder {
            act: id("starter-act"),
            grant: None,
        },
        parent: None,
    };
    let (first, batch) = core_run::enqueue(&lab.rows(), &here(3000), job, 10_000).unwrap();
    let enqueued = lab.commit_for(Name::new("run.enqueue"), place, batch);
    let binding = enqueued.try_binding.unwrap();
    assert_eq!(
        (binding.try_id, binding.work, binding.number),
        (first, work, 1)
    );
    let [ready] = enqueued.transitions.as_slice() else {
        panic!("expected one ready try")
    };
    assert_eq!(ready.life, Life::Ready);
    assert_eq!(ready.wait_event, Some(Opened(WaitClass::Queue)));
    assert!(ready.complete);

    let start = |lab: &mut Lab, try_id, ms| {
        let batch = core_run::claim(&lab.rows(), &here(ms), try_id, worker, 10_000, None).unwrap();
        let claimed = lab.commit_for(Name::new("run.claim"), place, batch);
        let claim = &claimed.transitions[0];
        assert_eq!(claim.life, Life::Claimed);
        assert_eq!(claim.wait_event, Some(Closed(WaitClass::Queue)));
        assert!(claim.lease_end.is_some());
        let attempt = core_run::read_try(&lab.rows(), try_id).unwrap().reference();
        let Started::Running(batch) =
            core_run::start(&lab.rows(), &here(ms + 100), attempt, &worker, true, None).unwrap()
        else {
            panic!("expected Running")
        };
        let started = lab.commit_for(Name::new("run.start"), place, batch);
        assert_eq!(started.transitions[0].life, Life::Running);
        assert_eq!(started.transitions[0].wait_event, None);
        attempt
    };

    let current = start(&mut lab, first, 3100);
    for (signal, class, park, wake) in [
        (WaitFor::Person(lab.owner.0), WaitClass::Person, 3300, 3400),
        (WaitFor::DueTime(Moment(3600)), WaitClass::Other, 3500, 3700),
    ] {
        let batch = core_run::park(&lab.rows(), &here(park), current, signal.clone()).unwrap();
        let waiting = lab.commit_for(Name::new("run.park"), place, batch);
        let transition = &waiting.transitions[0];
        assert_eq!(transition.wait_event, Some(Opened(class)));
        if class == WaitClass::Person {
            assert_eq!(transition.life, Life::PersonWait);
            assert!(transition.blocked);
        }
        let batch =
            core_run::wake_held_by(&lab.rows(), &here(wake), first, &signal, 10_000, worker)
                .unwrap();
        let resumed = lab.commit_for(Name::new("run.wake"), place, batch);
        assert_eq!(resumed.transitions[0].life, Life::Running);
        assert_eq!(resumed.transitions[0].wait_event, Some(Closed(class)));
        lab.assert_visible(&[waiting.receipt], true);
    }
    let batch = core_run::renew(&lab.rows(), &here(3800), current, &worker, 20_000).unwrap();
    let renewed = lab.commit_for(Name::new("run.renew"), place, batch);
    assert_eq!(renewed.transitions[0].lease_end, Some(Moment(23_800)));

    let (next, batch) = core_run::give_back(&lab.rows(), &here(3900), current, &worker).unwrap();
    let second = next.unwrap();
    assert_ne!(first, second);
    let given_back = lab.commit_for(Name::new("run.give_back"), place, batch);
    for (try_id, life) in [(first, Life::GivenBack), (second, Life::Ready)] {
        assert!(
            given_back
                .transitions
                .iter()
                .any(|t| t.try_ref.try_id == try_id && t.life == life)
        );
    }
    let current = start(&mut lab, second, 4000);
    let batch = core_run::end(&lab.rows(), &here(4200), current, &worker, EndHow::Done).unwrap();
    let ended = lab.commit_for(Name::new("run.end"), place, batch);
    let binding = ended.try_binding.unwrap();
    assert_eq!(
        (binding.try_id, binding.work, binding.number),
        (second, work, 2)
    );
    let end = &ended.transitions[0];
    assert_eq!(end.life, Life::Done);
    assert!(end.complete);
    assert!(!end.spans.is_empty());
}

#[track_caller]
fn refusal_receipt(answer: CallAnswer) -> Receipt {
    let CallAnswer::Refused {
        receipt: Some(rec), ..
    } = answer
    else {
        panic!("expected refusal with receipt, got {answer:?}")
    };
    assert_eq!(rec.end, ReceiptEnd::Refused);
    rec
}

#[test]
fn test_4_plain_read_leaves_nothing_non_interference_replay_and_same_call_distinct_receipts() {
    let mut lab = producers(Rooting::Rooted, Arc::default());
    let place = world("read-world");
    let (record, _) = lab.put_record(place, "ORDINARY_RECORD_CONTENT", &[]);
    let agent = lab.agent("Worker Agent", &[READ, VERB_TASK_READ, VERB_TASK_PUT]);
    let task = Task::new(id("task-beside-a-read"), None, "BESIDE_A_READ");
    let (_, outer) = done(lab.call_at(OWNER, VERB_OUTER_CALL, &(&record, task), place));
    let inner = lab
        .recent_receipts(None, false)
        .into_iter()
        .find(|r| r.verb == VERB_TASK_READ && r.outer == Some(outer.call))
        .expect("inner read listed");
    let read = lab
        .gate
        .measure_for_receipt(&inner.receipt)
        .expect("inner read measured");
    assert_eq!(read.receipt, inner.receipt);
    assert_eq!(read.proof.outer, Some(outer.call));
    assert_eq!(read.proof.actor, inner.actor);
    assert_eq!(read.verb, VERB_TASK_READ);
    assert!(read.proof.signed);
    assert_eq!(read.call_measure.unwrap().call_kind, CallKind::Read);
    for table in [TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE] {
        assert!(
            lab.rows()
                .scan(&table, &read.receipt.0.to_stored())
                .is_empty(),
            "read added {table}"
        );
    }
    for acts_only in [false, true] {
        let seen = lab
            .recent_receipts(Some(read.proof.actor), acts_only)
            .into_iter()
            .find(|r| r.receipt == read.receipt);
        assert_eq!(seen.map(|r| r.did), (!acts_only).then_some(Did::Read));
    }

    lab.clock += DAY_MS;
    let first = CallId::of(&[b"agent-first-read"]);
    let (_, rec) = done(lab.call_once(Some(&agent), first, VERB_TASK_READ, &record, place));
    let m = lab.measured(&rec);
    assert_eq!(m.call, first);
    assert_eq!(m.proof.actor, agent.holder());
    assert!(m.proof.signed);
    let cm = m.call_measure.unwrap();
    assert_eq!(cm.call_kind, CallKind::Read);
    assert!(cm.is_read);
    assert!(
        lab.rows()
            .get(&RowKey::by_id(TABLE_RECEIPT_SIGNATURE, rec.id.0))
            .is_some()
    );

    let seq = lab.gate.seq();
    let plain = CallId::of(&[b"agent-second-read"]);
    let (_, rec) = done(lab.call_once(Some(&agent), plain, VERB_TASK_READ, &record, place));
    assert_eq!(lab.gate.seq(), seq);
    assert!(lab.gate.reads_due_in().is_none());
    lab.assert_visible(&[rec.id], false);

    let call = CallId::of(&[b"idempotent-write"]);
    let task = Task::new(id("replay-task"), Some(id("replay-res")), "REPLAY_SECRET");
    let write = |lab: &mut Lab| {
        done(lab.call_once(OWNER, call, VERB_TASK_PUT, &task, place))
            .1
            .id
    };
    let footprint = |lab: &Lab| {
        (
            lab.gate.seq(),
            lab.rows().scan(&TABLE_RUN_MEASURE, &[]).len(),
        )
    };
    let receipt = write(&mut lab);
    let after_first = footprint(&lab);
    assert_eq!(write(&mut lab), receipt);
    assert_eq!(footprint(&lab), after_first);

    let call = CallId::of(&[b"same-call-diff-receipt"]);
    let run = StartRun {
        locator: id("retry-loc"),
        task: None,
        request: id("retry-req"),
        check: None,
        note: "RETRY_NOTE".into(),
    };
    let retry = |lab: &mut Lab| lab.call_once(Some(&agent), call, VERB_RUN_START, &run, place);
    let denied = refusal_receipt(retry(&mut lab));
    done(lab.call(OWNER, GIVE, &grant_of(agent.holder(), &[VERB_RUN_START])));
    lab.asks_first(agent.person, true);
    let (hold, waiting) = held(retry(&mut lab));
    lab.approve_held(hold, 16);
    let accepted = done(retry(&mut lab)).1;
    assert_ne!(denied.id, waiting.id);
    assert_ne!(waiting.id, accepted.id);
    assert_ne!(denied.id, accepted.id);
    for (receipt, expected) in [
        (denied, CallOutcome::Refused),
        (waiting, CallOutcome::Held),
        (accepted, CallOutcome::Applied),
    ] {
        let m = lab.measured(&receipt);
        assert_eq!(m.call, call);
        assert_eq!(m.call_measure.unwrap().outcome, expected);
    }
}

#[test]
fn test_5_opening_denial_bound_exclusively_at_opening_deny_and_zero_raw_reason() {
    let mut lab = unrooted_producers();
    let place = vault_place();
    let (key, power) = opening_of(&VERB_OUTER_OPENED);
    let request = |lab: &mut Lab, agent: &Device, reason: &str| {
        let args = OpeningRequest {
            key: key.clone(),
            requester_reason: reason.into(),
            target: None,
        };
        let call = CallId::of(&[reason.as_bytes()]);
        let (held, receipt) = held(lab.call_once(Some(agent), call, REQUEST_OPENING, &args, place));
        let m = lab.measured(&receipt);
        assert_eq!(m.call_measure.unwrap().outcome, CallOutcome::Held);
        assert!(m.opening_denial.is_none());
        (held, receipt, lab.asked(&VERB_OUTER_OPENED))
    };
    const REASON: &str = "TOP_SECRET_OPENING_REASON_NEVER_LEAK";
    const OTHER: &str = "SECOND_REASON_FOR_RELEASE";
    let agent = lab.agent(
        "Opening Requester",
        &[VERB_OUTER_OPENED, VERB_OUTER_HOLDABLE],
    );
    let (held_id, receipt, ask) = request(&mut lab, &agent, REASON);
    let (_, denied) = done(lab.choose(OWNER, &ask, OpeningChoice::Deny));
    let m = lab.measured(&denied);
    let denial = m.opening_denial.unwrap();
    assert_eq!(denial.word.as_str(), "opening.denied");
    assert_eq!(denial.ask, ask.ask);
    assert_eq!(denial.held, held_id);
    assert_eq!(denial.request_receipt, Some(receipt.id));
    assert_eq!(denial.requester, agent.person);
    assert_eq!(denial.key, power);
    assert_eq!(denial.reach, Reach::Vault);
    assert!(m.supporting_receipts.contains(&receipt.id));

    let call = CallId::of(&[b"generic-hold"]);
    let (ordinary, _) = held(lab.call_once(
        Some(&agent),
        call,
        VERB_OUTER_HOLDABLE,
        &"generic-hold",
        place,
    ));
    let (_, denied) = done(lab.answer(OWNER, ordinary, Reply::Deny));
    assert!(lab.measured(&denied).opening_denial.is_none());

    let other = lab.agent("Opening Requester 2", &[VERB_OUTER_OPENED]);
    let (held, _, ask) = request(&mut lab, &other, OTHER);
    let binding = core_gate::kinds::opening::Binding {
        requester: other.person,
        key: power,
        reach: Reach::Vault,
        ask: ask.ask,
        held,
        request: core_gate::call::read_held(&lab.rows(), &held)
            .unwrap()
            .0
            .request,
        attached: false,
    };
    let batch = core_gate::kinds::opening::release(&lab.rows(), &binding).unwrap();
    let released = lab.commit_for(Name::new("checkin.withdraw"), place, batch);
    assert!(released.opening_denial.is_none());
    assert_private(&lab.gate, &[REASON.as_bytes(), OTHER.as_bytes()]);
}

#[test]
fn test_6_disjoint_hold_takes_zero_vs_none_spend_and_intent_outcome_chain() {
    use SettlementStage::{GivenBack, Held, Spent};
    let wire = Arc::<EchoWire>::default();
    let mut lab = producers(Rooting::Unrooted, wire.clone());
    let place = world("money-world");
    let machines = lab.gate.folded.machine.clone();
    let here = ThisMachine {
        machine: lab.machine(),
        machines: &machines,
    };
    let unit = Unit::new(UnitClass::Credit, Name::new("test.tokens"));
    let spec = LineSpec {
        payer: lab.owner.0,
        unit: unit.clone(),
        place,
        issuer: Some(lab.machine()),
    };
    let (line, batch) = core_line::open_line(&lab.rows(), &here, &spec, lab.owner.0).unwrap();
    lab.commit_for(Name::new("line.open"), place, batch);
    let shared = id("shared-paid-act");
    let mut first = None;
    for (act, amount, take, spend) in [
        (shared, 500, 0, None),
        (shared, 600, 1, Some(350)),
        (id("zero-charge-act"), 100, 0, Some(0)),
    ] {
        let req = HoldRequest {
            line,
            amount,
            unit: unit.clone(),
            held_for: HeldFor::Act(act),
        };
        let HoldAnswer::Held { hold, batch } =
            core_line::hold(&lab.rows(), &here, &req, Cap::Uncapped, None).unwrap()
        else {
            panic!("expected Held")
        };
        let held = lab.commit_for(Name::new("line.hold"), place, batch);
        let hold_id = hold.hold;
        if act == shared {
            assert_eq!(*first.get_or_insert(hold_id), hold_id);
        }
        let staged = held.settlement.unwrap();
        assert_eq!((staged.hold, staged.take), (hold_id, take));
        assert_eq!((staged.stage, staged.settled_spend), (Held, None));

        let (verb, batch, stage) = if spend.is_some() {
            let batch = core_line::settle(&lab.rows(), &here, &hold_id, spend).unwrap();
            (Name::new("line.settle"), batch, Spent)
        } else {
            let batch =
                core_line::give_back(&lab.rows(), &here, &hold_id, NotHappened::RefusedBeforeSent)
                    .unwrap();
            (Name::new("line.give_back"), batch, GivenBack)
        };
        let end = lab.commit_for(verb, place, batch);
        let settlement = end.settlement.unwrap();
        assert_eq!((settlement.hold, settlement.take), (hold_id, take));
        assert_eq!(settlement.hold_receipt, Some(held.receipt));
        assert_eq!((settlement.stage, settlement.settled_spend), (stage, spend));
        assert_eq!(end.call_measure.unwrap().spent, spend);
    }

    let locator = id("outside-loc-1");
    let mut run = StartRun::new(locator, id("out-task"), id("out-req"), "");
    run.check = Some(id("out-check"));
    let (_, receipt) = done(lab.call_at(OWNER, VERB_RUN_START_OUT, &run, place));
    assert_eq!(receipt.end, ReceiptEnd::IntentWritten);
    let intent = lab.measured(&receipt);
    assert_eq!(
        intent.call_measure.unwrap().outcome,
        CallOutcome::IntentWritten
    );
    assert!(matches!(
        intent.producer_facts.as_slice(),
        [ProducerMeasure::Start { locator: l, .. }] if *l == locator
    ));
    let mut receipts = lab.tick_ok().receipts;
    assert_eq!(wire.0.load(Ordering::Relaxed), 1);
    for _ in 0..3 {
        receipts.extend(lab.tick_ok().receipts);
    }
    assert_eq!(wire.0.load(Ordering::Relaxed), 1);
    let mut recorded = receipts
        .iter()
        .filter(|r| r.end == ReceiptEnd::OutcomeRecorded && r.call == receipt.call);
    let mut outcomes = receipts
        .iter()
        .filter(|r| r.verb == VERB_RUN_OUTCOME && r.end == ReceiptEnd::Applied);
    let recorded_measure = lab.measured(recorded.next().expect("one outcome recorded"));
    let outcome = lab.measured(outcomes.next().expect("outcome applied"));
    assert!(recorded.next().is_none() && outcomes.next().is_none());
    assert_eq!(recorded_measure.end, ReceiptEnd::OutcomeRecorded);
    assert_eq!(outcome.verb, VERB_RUN_OUTCOME);
    assert_eq!(outcome.end, ReceiptEnd::Applied);
    assert!(recorded_measure.supporting_receipts.contains(&receipt.id));
    assert!(outcome.supporting_receipts.contains(&receipt.id));
    assert!(
        outcome
            .supporting_receipts
            .contains(&recorded_measure.receipt)
    );
    assert!(outcome.settlement.is_none());
    assert!(matches!(
        outcome.producer_facts.as_slice(),
        [ProducerMeasure::Finish {
            locator: l, start_receipt, check_outcome: CheckOutcome::Passed, ..
        }] if *l == locator && *start_receipt == Some(receipt.id)
    ));
}

fn assert_redaction(lab: &mut Lab, place: Place, text: &str) {
    let (key, put) = lab.put_record(place, text, &[]);
    let (_, read) = lab.kept_read(VERB_TASK_READ, &key, place);
    let receipts = [put.id, read.id];
    lab.assert_visible(&receipts, true);
    let args = Redaction {
        key: key.clone(),
        text: "[redacted]".into(),
    };
    lab.confirm(memory::REDACT, &args, place, 1);
    assert!(!lab.gate.store.markers(&WORK_REDACTION_SWEEP).is_empty());
    lab.assert_visible(&receipts, false);
    assert_private(&lab.gate, &[&key.key, text.as_bytes()]);
    lab.tick_ok();
    lab.assert_visible(&receipts, false);
    assert_private(&lab.gate, &[&key.key, text.as_bytes()]);
}

#[test]
fn test_7_nested_deps_and_immediate_invalidation_and_sweep_on_erase_redaction_and_source_loss() {
    let mut lab = unrooted_producers();
    let place = world("inval-world");
    let (key, _) = lab.put_record(place, "SECRET_TO_ERASE_COMPLETELY", &[]);
    let task = id("task-depends-on-erased");
    let mut put = Task::new(task, Some(id("res-erased")), "INNER_TASK_TEXT");
    put.read = Some(key.clone());
    let outer = lab.produce(VERB_OUTER_CALL, &(&key, put), place);
    assert!(
        outer
            .dependencies
            .iter()
            .any(|d| d.key == key && matches!(d.role, DepRole::Served | DepRole::InnerRead))
    );
    lab.confirm(memory::ERASE, &key, place, 1);
    lab.assert_visible(&[outer.receipt], false);
    let start = StartRun::new(id("after-erase"), task, id("req-after-erase"), "NOTE");
    assert_eq!(
        standing(&lab.produce(VERB_RUN_START, &start, place)),
        (None, None)
    );
    lab.tick_ok();
    lab.assert_visible(&[outer.receipt], false);

    assert_redaction(&mut lab, place, "SECRET_WORD_TO_REDACT");

    let task = id("task-to-delete-source");
    let put = Task::new(task, Some(id("res-before-del")), "WILL_BE_DELETED");
    let written = lab.produce(VERB_TASK_PUT, &put, place);
    done(lab.call_at(OWNER, VERB_TASK_DELETE, &task, place));
    lab.assert_visible(&[written.receipt], false);
    let start = StartRun::new(id("after-del"), task, id("req-after-del"), "NOTE2");
    assert_eq!(
        standing(&lab.produce(VERB_RUN_START, &start, place)),
        (None, None)
    );
    assert_private(
        &lab.gate,
        &[
            b"SECRET_TO_ERASE_COMPLETELY",
            b"SECRET_WORD_TO_REDACT",
            put.text.as_bytes(),
        ],
    );
}

#[test]
fn test_8_two_machine_sync_locality_fail_closed_arrivals_arrived_erase_and_zero_raw_text() {
    let mut a = producers(Rooting::Rooted, Arc::default());
    let mut b = a.pair_in_full_with_ports(Ports::default());
    let place = world("sync-world");
    let (key, put) = a.put_record(place, "TOP_SECRET_SYNCED_RECORD", &[]);
    let (_, read) = a.kept_read(VERB_TASK_READ, &key, place);
    a.assert_visible(&[put.id, read.id], true);
    let counts = |gate: &Gate| {
        [TABLE_RUN_MEASURE, TABLE_RUN_MEASURE_INDEX]
            .map(|table| gate.store.snapshot().scan(&table, &[]).len())
    };
    let before = counts(&b);
    a.exchange(&mut b);
    assert_eq!(counts(&b), before);
    for receipt in [put.id, read.id] {
        assert!(b.measure_for_receipt(&receipt).is_none());
    }
    let arrivals = b.store.snapshot().scan(&TABLE_RECEIPT_OF_ARRIVAL, &[]);
    assert!(!arrivals.is_empty());
    for (raw, _) in arrivals {
        let receipt = ReceiptId(Id::from_stored(&raw).unwrap());
        assert!(b.measure_for_receipt(&receipt).is_none());
    }

    let agent = a.agent("Peer Reader", &[READ, VERB_TASK_READ]);
    a.exchange(&mut b);
    let now = a.later(DAY_MS + 100);
    let call = CallId::of(&[b"read-on-b"]);
    let req = CallReq {
        call,
        verb: VERB_TASK_READ,
        input: plain_input(&key).encode(),
        presented: agent.present(&b, call, now),
        for_whom: None,
        place,
    };
    let (raw, local) = done(b.call(req, now));
    assert!(decode::<bool>(&raw));
    assert!(b.measure_for_receipt(&local.id).is_some());
    let erase = a.call_at(OWNER, memory::ERASE, &key, place);
    a.applied_offline(erase);
    a.exchange(&mut b);
    assert!(b.measure_for_receipt(&local.id).is_none());
    for gate in [&a.gate, &b] {
        assert_private(gate, &[b"TOP_SECRET_SYNCED_RECORD"]);
    }
}

fn assert_post_write(lab: &Lab, m: &RunMeasure, key: &RowKey, old: Id) {
    let current = lab.rows().get(key).unwrap().version();
    assert_ne!(current, old);
    let sources = match m.producer_facts.as_slice() {
        [ProducerMeasure::Task { sources, .. }] if m.verb == VERB_TASK_PUT => sources,
        [ProducerMeasure::Start { sources, .. }] if m.verb == VERB_RUN_START => sources,
        [ProducerMeasure::Finish { sources, .. }] if m.verb == VERB_RUN_FINISH => sources,
        [ProducerMeasure::Plan { sources, .. }] if m.verb == VERB_PLAN_EMIT => sources,
        facts => panic!("unexpected facts for {}: {facts:?}", m.verb),
    };
    for witnesses in [&m.dependencies, sources] {
        let mut matching = witnesses.iter().filter(|w| w.key == *key);
        let witness = matching.next().expect("live producer source");
        assert_eq!(witness.version, current);
        assert_eq!(witness.role, DepRole::ProducerSource);
        assert!(witness.required_live);
        assert!(matching.next().is_none(), "duplicate witness for {key:?}");
    }
}

#[test]
fn test_9_rmw_producer_acts_record_post_write_versions_and_refused_reads_keep_call_kind_read() {
    let mut lab = unrooted_producers();
    let place = world("rmw-world");
    let task = id("rmw-task");
    let key = RowKey::by_id(KIND_TASK_ROW, task);
    lab.produce(VERB_TASK_PUT, &Task::new(task, None, "TASK_V1"), place);
    let old = lab.rows().get(&key).unwrap().version();
    let result = id("rmw-task-res");
    let mut update = Task::new(task, Some(result), "TASK_V2");
    update.read = Some(key.clone());
    let closed = lab.produce(VERB_TASK_PUT, &update, place);
    assert_post_write(&lab, &closed, &key, old);

    let locator = id("rmw-locator");
    let run_key = RowKey::by_id(KIND_RUN_ROW, locator);
    let mut run = StartRun::new(locator, task, id("rmw-req-1"), "RUN_V1");
    run.check = Some(id("rmw-cond-1"));
    let first = lab.produce(VERB_RUN_START, &run, place);
    assert_eq!(
        standing(&first),
        (Some((task, result)), Some(closed.receipt))
    );
    let old = lab.rows().get(&run_key).unwrap().version();
    run.request = id("rmw-req-2");
    run.check = Some(id("rmw-cond-2"));
    run.note = "RUN_V2".into();
    let started = lab.produce(VERB_RUN_START, &run, place);
    assert_post_write(&lab, &started, &run_key, old);
    assert!(matches!(
        started.producer_facts.as_slice(),
        [ProducerMeasure::Start { requirement_digests, .. }]
            if requirement_digests == &[id("rmw-cond-2")]
    ));

    let old = lab.rows().get(&run_key).unwrap().version();
    let finish = FinishRun {
        locator,
        task: Some(task),
        action: id("rmw-act"),
        result: id("rmw-out"),
        claimed_spend: [None; 3],
    };
    let finished = lab.produce(VERB_RUN_FINISH, &finish, place);
    assert_post_write(&lab, &finished, &run_key, old);
    finish.assert_joined(&finished, &started, run.request);

    let plan = id("rmw-plan");
    let plan_task = id("rmw-plan-task");
    let plan_key = RowKey::by_id(KIND_LAUNCH_ROW, plan);
    let launch = |amount, unit: &str| {
        (
            plan,
            plan_task,
            Plan::Launch {
                amount,
                unit: unit.into(),
            },
        )
    };
    lab.produce(VERB_PLAN_EMIT, &launch(500, "tokens"), place);
    let old = lab.rows().get(&plan_key).unwrap().version();
    let updated = lab.produce(VERB_PLAN_EMIT, &launch(900, "credits"), place);
    assert_post_write(&lab, &updated, &plan_key, old);
    let joined = lab.produce(VERB_PLAN_EMIT, &(plan, plan_task, Plan::Solo), place);
    assert!(matches!(
        joined.producer_facts.as_slice(),
        [ProducerMeasure::Plan { expected_spend: Some(ExpectedSpend { amount: 900, unit: Some(unit), .. }), .. }]
            if unit.as_str() == "credits"
    ));

    // A lost source must invalidate the stored evidence and the next join before any tick.
    lab.plant(Batch::new().delete(run_key));
    lab.assert_visible(&[started.receipt, finished.receipt], false);
    lab.assert_visible(&[closed.receipt, updated.receipt], true);
    let detached = lab.produce(VERB_RUN_FINISH, &finish, place);
    assert!(matches!(
        detached.producer_facts.as_slice(),
        [ProducerMeasure::Finish {
            start_receipt: None,
            request_digest: None,
            ..
        }]
    ));
    lab.plant(Batch::new().delete(plan_key));
    lab.assert_visible(&[updated.receipt], false);
    lab.assert_visible(&[closed.receipt], true);
    let fresh = lab.produce(
        VERB_PLAN_EMIT,
        &(id("new-plan"), plan_task, Plan::Solo),
        place,
    );
    assert!(matches!(
        fresh.producer_facts.as_slice(),
        [ProducerMeasure::Plan {
            expected_spend: None,
            ..
        }]
    ));

    let reader = lab.agent("No Read Grant", &[]);
    let call = CallId::of(&[b"unauthorized-read"]);
    let denied = refusal_receipt(lab.call_once(Some(&reader), call, VERB_TASK_READ, &key, place));
    let cm = lab.measured(&denied).call_measure.unwrap();
    assert_eq!(cm.outcome, CallOutcome::Refused);
    assert_eq!(cm.call_kind, CallKind::Read);
    assert!(cm.is_read);
}

#[test]
fn test_10_erase_and_redaction_sweep_erased_marks_and_derived_keys_without_rerecording() {
    let mut lab = unrooted_producers();
    let place = world("erase-sweep-world");
    let (source, put) = lab.put_record(place, "SOURCE_RECORD_FOR_ERASE", &[]);
    let (derived, copy) = lab.put_record(
        place,
        "DERIVED_RECORD_FOR_ERASE",
        std::slice::from_ref(&source),
    );
    let (_, read) = lab.kept_read(VERB_TASK_READ, &derived, place);
    let mut put_task = Task::new(
        id("task-derived"),
        Some(id("res-derived")),
        "TASK_READ_DERIVED",
    );
    put_task.read = Some(derived.clone());
    let task = lab.produce(VERB_TASK_PUT, &put_task, place);
    let receipts = [put.id, copy.id, read.id, task.receipt];
    lab.assert_visible(&receipts, true);
    lab.confirm(memory::ERASE, &source, place, 1);
    lab.assert_visible(&receipts, false);
    assert_private(&lab.gate, &[&source.key, &derived.key]);
    for _ in 0..6 {
        lab.tick_ok();
    }
    lab.assert_visible(&receipts, false);
    assert_private(&lab.gate, &[&source.key, &derived.key]);
    assert_redaction(&mut lab, place, "REDACT_TARGET_BODY");
}
