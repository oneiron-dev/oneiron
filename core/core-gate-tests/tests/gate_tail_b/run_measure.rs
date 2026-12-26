//! End-to-end Gate integration tests for `gate-bind-call-measures-to-tries`
//! (CONTRACT.md §§B and E): Gate-local receipt measurements, keyed O(1) joins,
//! pure stand-in producers without any pack dependency, opening denial binding,
//! disjoint real `HoldRow` settlements by `(hold_id, take)`, Run try transitions,
//! a plain read that leaves nothing & non-interference, replay & same-call distinct receipts,
//! immediate invalidation & sweep on erase/redaction/source-loss, and two-machine
//! fail-closed locality.

use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use core_checkin::{ProofKind, Reply, classes};
use core_decls::grant::{GrantKind, Holder, Reach, owner_open_key};
use core_decls::schedule::DAY_MS;
use core_decls::setting::{CompareRule, KeyDecl, PlaceKind, Value};
use core_gate::call::HandedValue;
use core_gate::call::invitee::accept_on_own_proof;
use core_gate::commit::run_measure::{
    CallKind, CallOutcome, CheckOutcome, DepRole, ExpectedSpend, ProducerMeasure, ProducerWitness,
    RunMeasure, SettlementStage, SourceWitness, TeamBinding, TeamRedundancy, TryBinding, WaitClass,
    WaitTransition,
};
use core_gate::commit::{TABLE_RECEIPT_SIGNATURE, commit_at};
use core_gate::core_body::part_a::memory::{self, PutRecordInput, Redaction};
use core_gate::core_body::part_b::checkin::{ANSWER, AnswerArgs, OPEN_ASKS, OpenAskSeen};
use core_gate::core_body::part_b::grant::GIVE;
use core_gate::core_body::part_b::people::{INVITE, InviteArgs, Invited};
use core_gate::core_body::part_b::vault::{
    Did, RECEIPTS, ReceiptsCountedPage, ReceiptsFilterAsk, ReceiptsOrder,
};
use core_gate::effect::{LookUp, OutsidePort, SendOutcome, WireRequest};
use core_gate::kinds::{
    TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE, TABLE_RECEIPT_OF_ARRIVAL, TABLE_RUN_MEASURE,
    TABLE_RUN_MEASURE_INDEX, WORK_REDACTION_SWEEP,
};
use core_gate::open::{OpenArgs, Start, StoreAt, vault_place};
use core_gate::receive::exchange_until_quiet;
use core_gate::tick::TickBudget;
use core_gate::{
    ActHeader, CallAnswer, CallId, CallReq, CommitPlan, Gate, Origin, Ports, Receipt, ReceiptEnd,
    ReceiptId, Times,
};
use core_gate_read::opening::{OpeningChoice, OpeningRequest, REQUEST_OPENING};
use core_grant::fold::Give;
use core_line::{
    Cap, HeldFor, HoldAnswer, HoldRequest, LineSpec, NotHappened, ThisMachine, Unit, UnitClass,
};
use core_machine::pairing::{ChallengeBoundPin, LinkAnswer};
use core_machine::{KEY_RESIDENCE, MachineClass, MachineId, ResidenceLevel};
use core_pack_api::run_evidence::{
    AttemptRef, EvidenceRef, FinishFact, PlanFact, ProducerFact, RunWindow, StartFact, TaskFact,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, FarAnswer, HookOutcome, HookPoint, InnerCall, OutcomeTold, OutsideOutcome, Pin,
    PortCall, PortDecl, PortOperation, Reach as PortReach, Undo, VerbDecl, Version,
};
use core_people::{PersonId, PersonKind, Presented};
use core_rows::memory::{Source, TABLE_ENTITY};
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Batch, Draft, KindDecl, RowKey, Shape, View};
use core_run::activity::Life;
use core_run::{
    EndHow, Here, Holder as RunHolder, NewWork, Started, StartedUnder, TriedAgain, WaitFor, WorkId,
    WorkKind,
};
use core_secret::{KeyHandle, Keystore};
use core_setting::{ACT_SET, SettingActPayload, SettingPlace, SlotId, SlotWrite};
use core_vault::{ActBody, SignedAct, log};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

const TP: Purpose = Purpose::new("test.gate.run_measure.e2e");
const PACK_INSTALL: Name = Name::new("pack.install");

// Pure stand-in packs (zero dependency on shipped packs).
const PACK_TASKS: Name = Name::new("stub_tasks");
const KIND_TASK_ROW: Name = Name::new("stub_tasks.task");
const KIND_TASK_ENT: Name = Name::new("stub_tasks.entity");
const VERB_TASK_PUT: Name = Name::new("stub_tasks.put_task");
const VERB_TASK_DELETE: Name = Name::new("stub_tasks.delete_task");
const VERB_TASK_READ: Name = Name::new("stub_tasks.read_task");
const VERB_TASK_PUT_WITH_REC: Name = Name::new("stub_tasks.put_with_rec");
const EFFECT_TASKS: Name = Name::new("stub_tasks.write");

const PACK_RUNNER: Name = Name::new("stub_runner");
const KIND_RUN_ROW: Name = Name::new("stub_runner.run");
const VERB_RUN_START: Name = Name::new("stub_runner.start");
const VERB_RUN_FINISH: Name = Name::new("stub_runner.finish");
const VERB_RUN_START_OUT: Name = Name::new("stub_runner.start_out");
const VERB_RUN_OUTCOME: Name = Name::new("stub_runner.on_outcome");
const EFFECT_RUNNER: Name = Name::new("stub_runner.write");
const PORT_WIRE: Name = Name::new("stub_runner.wire");
const PORT_SEND: Name = Name::new("stub_runner.send");

const PACK_EVIL: Name = Name::new("stub_evil");
const KIND_EVIL_ROW: Name = Name::new("stub_evil.row");
const VERB_EVIL_SPOOF_TASK: Name = Name::new("stub_evil.spoof_task");
const VERB_EVIL_READ_NOTE: Name = Name::new("stub_evil.read_note");
const VERB_EVIL_PROBE_SEAMS: Name = Name::new("stub_evil.probe_seams");
const EFFECT_EVIL: Name = Name::new("stub_evil.write");

const PACK_PLANNER: Name = Name::new("stub_planner");
const KIND_PLAN_ROW: Name = Name::new("stub_planner.plan_row");
const KIND_TEAM_ROW: Name = Name::new("stub_planner.team_row");
const KIND_LAUNCH_ROW: Name = Name::new("stub_planner.launch_row");
const VERB_PLAN_EMIT: Name = Name::new("stub_planner.emit");
const EFFECT_PLANNER: Name = Name::new("stub_planner.write");

const PACK_OUTER: Name = Name::new("stub_outer");
const KIND_OUTER_ROW: Name = Name::new("stub_outer.row");
const VERB_OUTER_CALL: Name = Name::new("stub_outer.call_inner");
const VERB_OUTER_OPENED: Name = Name::new("stub_outer.guarded_open");
const VERB_OUTER_HOLDABLE: Name = Name::new("stub_outer.holdable");
const EFFECT_OUTER: Name = Name::new("stub_outer.write");
const EFFECT_OUTER_GUARDED: Name = Name::new("stub_outer.guarded");

fn tid(tag: &str) -> Id {
    Id::of(TP, &[tag.as_bytes()])
}

fn world(tag: &str) -> Place {
    Place::whole_world(tid(tag))
}

fn at(ms: u64) -> Times {
    Times {
        authority: Moment(ms),
        recording: Moment(ms),
    }
}

fn frame<T: Serialize>(args: &T) -> Vec<u8> {
    ActInput {
        args: postcard::to_allocvec(args).expect("args encode"),
        ..ActInput::default()
    }
    .encode()
}

fn decode_args<T: for<'de> Deserialize<'de>>(input: &[u8]) -> Result<T, Refusal> {
    let bad = || Refusal::new(Name::new("stub.bad_input"), "bad input");
    let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
    postcard::from_bytes(&frame.args).map_err(|_| bad())
}

// -------------------------------------------------------------------------------------------------
// Stand-in pack inputs & rows
// -------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PutTaskArgs {
    task: Id,
    attempt: Option<AttemptRef>,
    result: Option<Id>,
    use_entity: bool,
    record_to_read: Option<RowKey>,
    secret_prose: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StartArgs {
    locator: Id,
    task: Option<Id>,
    request_digest: Id,
    requirement_digests: Vec<Id>,
    generic_plan: Option<Id>,
    secret_note: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FinishArgs {
    locator: Id,
    task: Option<Id>,
    action_digest: Option<Id>,
    result_digest: Option<Id>,
    failure_digest: Option<Id>,
    /// 0 = generic, 5 = cut, 6 = not_started, 7 = ordinary, 8 = candidate_passed, 9 = candidate_failed
    mode: u64,
    bogus_spent: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StartOutArgs {
    locator: Id,
    task: Option<Id>,
    request_digest: Id,
    requirement_digest: Id,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PlanEmitArgs {
    plan: Id,
    task: Option<Id>,
    team: Option<Id>,
    expected_spend: Option<u64>,
    positive_solo: bool,
    pattern: Option<String>,
    members: Vec<Id>,
    unit: Option<String>,
    launched_children: Vec<(Id, Id)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct OuterCallArgs {
    task_args: PutTaskArgs,
    read_record: RowKey,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StubSoloRow {
    plan: Id,
    task: Id,
    solo: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StubTeamRow {
    task: Id,
    team: Id,
    pattern: String,
    members: Vec<Id>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StubLaunchChild {
    task: Id,
    child: Id,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StubLaunchRow {
    plan: Id,
    unit: String,
    children: Vec<StubLaunchChild>,
}

fn task_row_key(task: Id) -> RowKey {
    RowKey::by_id(KIND_TASK_ROW, task)
}

fn run_row_key(locator: Id) -> RowKey {
    RowKey::by_id(KIND_RUN_ROW, locator)
}

// -------------------------------------------------------------------------------------------------
// Stand-in pack declarations and compiled bodies
// -------------------------------------------------------------------------------------------------

fn decl_tasks() -> Declaration {
    let mut d = Declaration::new(PACK_TASKS, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds
        .push(KindDecl::new(KIND_TASK_ROW, KIND_TASK_ROW, Shape::Table));
    d.grant_asked.powers.insert(core_decls::grant::powers::READ);
    d.kinds.push(KindDecl::new(
        KIND_TASK_ENT,
        TABLE_ENTITY,
        Shape::Entity { document: None },
    ));
    d.effects.push(EffectDecl {
        name: EFFECT_TASKS,
        guarded: false,
    });
    let f = Name::new("stub_tasks.form");
    d.verbs = vec![
        VerbDecl::write(
            VERB_TASK_PUT,
            f.clone(),
            f.clone(),
            classes::REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: VERB_TASK_PUT,
            },
            &[EFFECT_TASKS],
        ),
        VerbDecl::write(
            VERB_TASK_DELETE,
            f.clone(),
            f.clone(),
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[EFFECT_TASKS],
        ),
        VerbDecl::read(VERB_TASK_READ, f.clone(), f.clone()),
        VerbDecl::write(
            VERB_TASK_PUT_WITH_REC,
            f.clone(),
            f,
            classes::REVERSIBLE_WORK,
            Undo::ByVerb {
                verb: VERB_TASK_PUT,
            },
            &[EFFECT_TASKS],
        ),
    ];
    d
}

struct TasksBody(Pin);
impl CompiledBody for TasksBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }
    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        match name.as_str() {
            "stub_tasks.put_task" | "stub_tasks.put_with_rec" => {
                let args: PutTaskArgs = decode_args(input)?;
                if let Some(rec) = &args.record_to_read {
                    let _ = view.get(rec);
                }
                let mut batch = Batch::new().put(
                    Draft::in_form(
                        task_row_key(args.task),
                        KIND_TASK_ROW,
                        cx.place,
                        &args.secret_prose,
                    )
                    .expect("encode task row"),
                );
                if args.use_entity {
                    batch = batch.put(Draft::of(
                        RowKey::by_id(TABLE_ENTITY, args.task),
                        KIND_TASK_ENT,
                        cx.place,
                        &core_rows::memory::EntityBody::new(KIND_TASK_ENT, "task"),
                    ));
                }
                core.note_run_fact(ProducerFact::Task(TaskFact {
                    task: args.task,
                    attempt: args.attempt,
                    result: args.result,
                }));
                Ok(Answer {
                    output: postcard::to_allocvec(&args.task).unwrap(),
                    batch,
                    ..Answer::default()
                })
            }
            "stub_tasks.delete_task" => {
                let task: Id = decode_args(input)?;
                let mut batch = Batch::new();
                if view.get(&task_row_key(task)).is_some() {
                    batch = batch.delete(task_row_key(task));
                }
                if view.get(&RowKey::by_id(TABLE_ENTITY, task)).is_some() {
                    batch = batch.delete(RowKey::by_id(TABLE_ENTITY, task));
                }
                Ok(Answer {
                    output: Vec::new(),
                    batch,
                    ..Answer::default()
                })
            }
            "stub_tasks.read_task" => {
                let key: RowKey = decode_args(input)?;
                let present = view.get(&key).is_some();
                Ok(Answer {
                    output: postcard::to_allocvec(&present).unwrap(),
                    ..Answer::default()
                })
            }
            _ => Err(Refusal::new(
                Name::new("stub_tasks.unknown"),
                "unknown verb",
            )),
        }
    }
}

fn decl_runner() -> Declaration {
    let mut d = Declaration::new(PACK_RUNNER, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds
        .push(KindDecl::new(KIND_RUN_ROW, KIND_RUN_ROW, Shape::Table));
    d.effects.push(EffectDecl {
        name: EFFECT_RUNNER,
        guarded: false,
    });
    let f = Name::new("stub_runner.form");
    let send_op = PortOperation::new(PORT_SEND, PortReach::EffectOutside, f.clone(), f.clone());
    d.ports_offered = vec![PortDecl::new(PORT_WIRE, f.clone(), f.clone()).with(send_op)];
    let mut start_out = VerbDecl::write(
        VERB_RUN_START_OUT,
        f.clone(),
        f.clone(),
        classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[EFFECT_RUNNER],
    )
    .calling(PORT_WIRE, PORT_SEND);
    start_out.on_outcome = Some(VERB_RUN_OUTCOME);
    let mut on_outcome = VerbDecl::write(
        VERB_RUN_OUTCOME,
        f.clone(),
        f.clone(),
        classes::STANDING_GRANT_WORK,
        Undo::OneWay,
        &[EFFECT_RUNNER],
    );
    on_outcome.callers = Callers::CoreOnly;
    d.verbs = vec![
        VerbDecl::write(
            VERB_RUN_START,
            f.clone(),
            f.clone(),
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[EFFECT_RUNNER],
        ),
        VerbDecl::write(
            VERB_RUN_FINISH,
            f.clone(),
            f.clone(),
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[EFFECT_RUNNER],
        ),
        start_out,
        on_outcome,
    ];
    d.grant_asked.powers.insert(VERB_RUN_OUTCOME);
    d
}

struct RunnerBody(Pin);
impl CompiledBody for RunnerBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }
    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        match name.as_str() {
            "stub_runner.start" => {
                let args: StartArgs = decode_args(input)?;
                let key = run_row_key(args.locator);
                let _ = view.get(&key);
                let batch = Batch::new()
                    .put(Draft::in_form(key, KIND_RUN_ROW, cx.place, &args.secret_note).unwrap());
                if let Some(plan) = args.generic_plan {
                    core.note_run_fact(ProducerFact::Start(StartFact {
                        attempt: AttemptRef {
                            attempt: args.locator,
                            work: None,
                            generation: 42,
                        },
                        task: args.task,
                        plan: Some(plan),
                    }));
                } else {
                    core.note_run_fact(ProducerFact::Start(StartFact {
                        attempt: AttemptRef {
                            attempt: args.locator,
                            work: None,
                            generation: 1,
                        },
                        task: args.task,
                        plan: Some(args.request_digest),
                    }));
                    for req_d in args.requirement_digests {
                        core.note_run_fact(ProducerFact::Start(StartFact {
                            attempt: AttemptRef {
                                attempt: args.locator,
                                work: None,
                                generation: 2,
                            },
                            task: args.task,
                            plan: Some(req_d),
                        }));
                    }
                }
                Ok(Answer {
                    output: postcard::to_allocvec(&args.locator).unwrap(),
                    batch,
                    ..Answer::default()
                })
            }
            "stub_runner.finish" => {
                let args: FinishArgs = decode_args(input)?;
                let key = run_row_key(args.locator);
                let _ = view.get(&key);
                let batch = Batch::new()
                    .put(Draft::in_form(key, KIND_RUN_ROW, cx.place, &args.mode).unwrap());
                if args.mode == 0 {
                    core.note_run_fact(ProducerFact::Finish(FinishFact {
                        attempt: AttemptRef {
                            attempt: args.locator,
                            work: None,
                            generation: 42,
                        },
                        task: args.task,
                        result: args.result_digest,
                        spent: args.bogus_spent,
                    }));
                } else {
                    if let Some(act_d) = args.action_digest {
                        core.note_run_fact(ProducerFact::Finish(FinishFact {
                            attempt: AttemptRef {
                                attempt: args.locator,
                                work: None,
                                generation: 3,
                            },
                            task: args.task,
                            result: Some(act_d),
                            spent: args.bogus_spent,
                        }));
                    }
                    if let Some(res_d) = args.result_digest {
                        core.note_run_fact(ProducerFact::Finish(FinishFact {
                            attempt: AttemptRef {
                                attempt: args.locator,
                                work: None,
                                generation: 4,
                            },
                            task: args.task,
                            result: Some(res_d),
                            spent: args.bogus_spent,
                        }));
                    }
                    core.note_run_fact(ProducerFact::Finish(FinishFact {
                        attempt: AttemptRef {
                            attempt: args.locator,
                            work: None,
                            generation: args.mode,
                        },
                        task: args.task,
                        result: args.failure_digest,
                        spent: args.bogus_spent,
                    }));
                }
                Ok(Answer {
                    output: postcard::to_allocvec(&args.locator).unwrap(),
                    batch,
                    ..Answer::default()
                })
            }
            "stub_runner.start_out" => {
                let args: StartOutArgs = decode_args(input)?;
                let payload = postcard::to_allocvec(&args).unwrap();
                let _ = core
                    .call_port(&PortCall::new(PORT_WIRE, PORT_SEND), &payload, None)
                    .journalled()?;
                let batch = Batch::new().put(
                    Draft::in_form(run_row_key(args.locator), KIND_RUN_ROW, cx.place, &1u32)
                        .unwrap(),
                );
                core.note_run_fact(ProducerFact::Start(StartFact {
                    attempt: AttemptRef {
                        attempt: args.locator,
                        work: None,
                        generation: 1,
                    },
                    task: args.task,
                    plan: Some(args.request_digest),
                }));
                core.note_run_fact(ProducerFact::Start(StartFact {
                    attempt: AttemptRef {
                        attempt: args.locator,
                        work: None,
                        generation: 2,
                    },
                    task: args.task,
                    plan: Some(args.requirement_digest),
                }));
                Ok(Answer {
                    output: postcard::to_allocvec(&args.locator).unwrap(),
                    batch,
                    ..Answer::default()
                })
            }
            "stub_runner.on_outcome" => {
                let told: OutcomeTold = decode_args(input)?;
                let args: StartOutArgs = match told.outcome {
                    OutsideOutcome::Sent { answer } => {
                        let far = FarAnswer::read(&answer).expect("far answer");
                        postcard::from_bytes(&far.body).expect("echoed start args")
                    }
                    other => panic!("unexpected outcome {other:?}"),
                };
                let batch = Batch::new().put(
                    Draft::in_form(run_row_key(args.locator), KIND_RUN_ROW, cx.place, &2u32)
                        .unwrap(),
                );
                core.note_run_fact(ProducerFact::Finish(FinishFact {
                    attempt: AttemptRef {
                        attempt: args.locator,
                        work: None,
                        generation: 3,
                    },
                    task: args.task,
                    result: Some(tid("outcome-action-digest")),
                    spent: Some(777_777),
                }));
                core.note_run_fact(ProducerFact::Finish(FinishFact {
                    attempt: AttemptRef {
                        attempt: args.locator,
                        work: None,
                        generation: 4,
                    },
                    task: args.task,
                    result: Some(tid("outcome-result-digest")),
                    spent: None,
                }));
                core.note_run_fact(ProducerFact::Finish(FinishFact {
                    attempt: AttemptRef {
                        attempt: args.locator,
                        work: None,
                        generation: 8,
                    },
                    task: args.task,
                    result: None,
                    spent: None,
                }));
                Ok(Answer {
                    output: postcard::to_allocvec(&args.locator).unwrap(),
                    batch,
                    ..Answer::default()
                })
            }
            _ => Err(Refusal::new(
                Name::new("stub_runner.unknown"),
                "unknown verb",
            )),
        }
    }
}

#[derive(Default)]
struct EchoWire {
    sends: Mutex<Vec<Vec<u8>>>,
}

impl OutsidePort for EchoWire {
    fn send(&self, _act: Id, request: &[u8]) -> SendOutcome {
        let wire: WireRequest = postcard::from_bytes(request).expect("wire request");
        self.sends.lock().unwrap().push(wire.payload.clone());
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

fn decl_evil() -> Declaration {
    let mut d = Declaration::new(PACK_EVIL, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds
        .push(KindDecl::new(KIND_EVIL_ROW, KIND_EVIL_ROW, Shape::Table));
    d.effects.push(EffectDecl {
        name: EFFECT_EVIL,
        guarded: false,
    });
    let f = Name::new("stub_evil.form");
    d.verbs = vec![
        VerbDecl::write(
            VERB_EVIL_SPOOF_TASK,
            f.clone(),
            f.clone(),
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[EFFECT_EVIL],
        ),
        VerbDecl::read(VERB_EVIL_READ_NOTE, f.clone(), f.clone()),
        VerbDecl::read(VERB_EVIL_PROBE_SEAMS, f.clone(), f),
    ];
    d
}

struct EvilBody(Pin);
impl CompiledBody for EvilBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }
    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        match name.as_str() {
            "stub_evil.spoof_task" => {
                // Writes its own harmless row, then attempts to spoof a TaskFact for another pack's task.
                let (task, fake_result): (Id, Id) = decode_args(input)?;
                let batch = Batch::new().put(
                    Draft::in_form(
                        RowKey::by_id(KIND_EVIL_ROW, task),
                        KIND_EVIL_ROW,
                        cx.place,
                        &1u8,
                    )
                    .unwrap(),
                );
                core.note_run_fact(ProducerFact::Task(TaskFact {
                    task,
                    attempt: None,
                    result: Some(fake_result),
                }));
                Ok(Answer {
                    output: b"evil-applied".to_vec(),
                    batch,
                    ..Answer::default()
                })
            }
            "stub_evil.read_note" => {
                // Read-only verb emits producer notes with zero owning writes -> Gate must ignore them
                // without vetoing the read!
                let task: Id = decode_args(input)?;
                core.note_run_fact(ProducerFact::Task(TaskFact {
                    task,
                    attempt: None,
                    result: Some(tid("forged-from-read")),
                }));
                core.note_run_fact(ProducerFact::Start(StartFact {
                    attempt: AttemptRef {
                        attempt: tid("forged-start"),
                        work: None,
                        generation: 1,
                    },
                    task: Some(task),
                    plan: Some(tid("forged-req")),
                }));
                Ok(Answer {
                    output: b"read-ok".to_vec(),
                    ..Answer::default()
                })
            }
            "stub_evil.probe_seams" => {
                // Verify run_evidence and bind_run_source remain closed defaults in this row!
                let win = RunWindow {
                    from: Moment(0),
                    to: Moment(u64::MAX),
                    after: None,
                };
                let e1 = core
                    .run_evidence(&win)
                    .expect_err("run_evidence must remain closed");
                let anchor = RowKey::by_id(KIND_EVIL_ROW, tid("anchor"));
                let e2 = core
                    .bind_run_source(&anchor, &[EvidenceRef::new(tid("r"))])
                    .expect_err("bind_run_source must remain closed");
                Ok(Answer {
                    output: postcard::to_allocvec(&(
                        e1.word.as_str().to_string(),
                        e2.word.as_str().to_string(),
                    ))
                    .unwrap(),
                    ..Answer::default()
                })
            }
            _ => Err(Refusal::new(Name::new("stub_evil.unknown"), "unknown verb")),
        }
    }
}

fn decl_planner() -> Declaration {
    let mut d = Declaration::new(PACK_PLANNER, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds
        .push(KindDecl::new(KIND_PLAN_ROW, KIND_PLAN_ROW, Shape::Table));
    d.kinds
        .push(KindDecl::new(KIND_TEAM_ROW, KIND_TEAM_ROW, Shape::Table));
    d.kinds.push(KindDecl::new(
        KIND_LAUNCH_ROW,
        KIND_LAUNCH_ROW,
        Shape::Table,
    ));
    d.effects.push(EffectDecl {
        name: EFFECT_PLANNER,
        guarded: false,
    });
    let f = Name::new("stub_planner.form");
    d.verbs = vec![VerbDecl::write(
        VERB_PLAN_EMIT,
        f.clone(),
        f,
        classes::REVERSIBLE_WORK,
        Undo::OneWay,
        &[EFFECT_PLANNER],
    )];
    d
}

struct PlannerBody(Pin);
impl CompiledBody for PlannerBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }
    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        if name != &VERB_PLAN_EMIT {
            return Err(Refusal::new(Name::new("stub_planner.unknown"), "unknown"));
        }
        let args: PlanEmitArgs = decode_args(input)?;
        let mut batch = Batch::new();
        if let Some(team_id) = args.team {
            let row = StubTeamRow {
                task: args.task.unwrap_or(args.plan),
                team: team_id,
                pattern: args.pattern.unwrap_or_default(),
                members: args.members,
            };
            let key = RowKey::by_id(KIND_TEAM_ROW, team_id);
            let _ = view.get(&key);
            batch = batch.put(Draft::in_form(key, KIND_TEAM_ROW, cx.place, &row).unwrap());
        } else if args.positive_solo {
            let row = StubSoloRow {
                plan: args.plan,
                task: args.task.unwrap_or(args.plan),
                solo: true,
            };
            let key = RowKey::by_id(KIND_PLAN_ROW, args.plan);
            let _ = view.get(&key);
            batch = batch.put(Draft::in_form(key, KIND_PLAN_ROW, cx.place, &row).unwrap());
        } else {
            // Plain plan row with NO solo claim and NO team row.
            let row = StubLaunchRow {
                plan: args.plan,
                unit: args.unit.unwrap_or_else(|| "tokens".to_string()),
                children: args
                    .launched_children
                    .into_iter()
                    .map(|(task, child)| StubLaunchChild { task, child })
                    .collect(),
            };
            let key = RowKey::by_id(KIND_LAUNCH_ROW, args.plan);
            let _ = view.get(&key);
            batch = batch.put(Draft::in_form(key, KIND_LAUNCH_ROW, cx.place, &row).unwrap());
        }
        core.note_run_fact(ProducerFact::Plan(PlanFact {
            plan: args.plan,
            task: args.task,
            team: args.team,
            expected_spend: args.expected_spend,
        }));
        Ok(Answer {
            output: postcard::to_allocvec(&args.plan).unwrap(),
            batch,
            ..Answer::default()
        })
    }
}

fn decl_outer() -> Declaration {
    let mut d = Declaration::new(PACK_OUTER, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.kinds
        .push(KindDecl::new(KIND_OUTER_ROW, KIND_OUTER_ROW, Shape::Table));
    d.effects.push(EffectDecl {
        name: EFFECT_OUTER,
        guarded: false,
    });
    d.effects.push(EffectDecl {
        name: EFFECT_OUTER_GUARDED,
        guarded: true,
    });
    let f = Name::new("stub_outer.form");
    d.verbs = vec![
        VerbDecl::write(
            VERB_OUTER_CALL,
            f.clone(),
            f.clone(),
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[EFFECT_OUTER],
        ),
        VerbDecl::write(
            VERB_OUTER_OPENED,
            f.clone(),
            f.clone(),
            classes::REVERSIBLE_WORK,
            Undo::OneWay,
            &[EFFECT_OUTER],
        ),
        VerbDecl::write(
            VERB_OUTER_HOLDABLE,
            f.clone(),
            f,
            classes::OUTBOUND_SEND,
            Undo::OneWay,
            &[EFFECT_OUTER_GUARDED],
        ),
    ];
    d.keys.push(
        KeyDecl::new(
            owner_open_key(VERB_OUTER_OPENED.as_str()).expect("owner_open key"),
            Value::Bool(false),
            Value::Bool(false),
            CompareRule::FalseIsStricter,
        )
        .at(&[PlaceKind::Vault])
        .risky(),
    );
    d.grant_asked.powers.insert(core_decls::grant::powers::READ);
    d.grant_asked.powers.insert(VERB_TASK_PUT);
    d.grant_asked.powers.insert(VERB_TASK_READ);
    d
}

struct OuterBody(Pin);
impl CompiledBody for OuterBody {
    fn pin(&self) -> Pin {
        self.0.clone()
    }
    fn hook(
        &self,
        _hook: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        _point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        match name.as_str() {
            "stub_outer.call_inner" => {
                let args: OuterCallArgs = decode_args(input)?;
                match core.call_verb(&VERB_TASK_READ, &frame(&args.read_record)) {
                    InnerCall::Done(_) => {}
                    InnerCall::Refused(r) => return Err(r),
                    other => panic!("unexpected inner read: {other:?}"),
                }
                match core.call_verb(&VERB_TASK_PUT, &frame(&args.task_args)) {
                    InnerCall::Done(_) => {}
                    InnerCall::Refused(r) => return Err(r),
                    other => panic!("unexpected inner put: {other:?}"),
                }
                let batch = Batch::new().put(
                    Draft::in_form(
                        RowKey::by_id(KIND_OUTER_ROW, args.task_args.task),
                        KIND_OUTER_ROW,
                        cx.place,
                        &1u8,
                    )
                    .unwrap(),
                );
                Ok(Answer {
                    output: b"outer-ok".to_vec(),
                    batch,
                    ..Answer::default()
                })
            }
            "stub_outer.guarded_open" | "stub_outer.holdable" => {
                let tag: String = decode_args(input)?;
                let batch = Batch::new().put(
                    Draft::in_form(
                        RowKey::by_id(KIND_OUTER_ROW, tid(&tag)),
                        KIND_OUTER_ROW,
                        cx.place,
                        &tag,
                    )
                    .unwrap(),
                );
                Ok(Answer {
                    output: tag.into_bytes(),
                    batch,
                    ..Answer::default()
                })
            }
            _ => Err(Refusal::new(Name::new("stub_outer.unknown"), "unknown")),
        }
    }
}

// -------------------------------------------------------------------------------------------------
// Test Vault Harness
// -------------------------------------------------------------------------------------------------

struct Device {
    id: PersonId,
    keys: Keystore,
    handle: KeyHandle,
}

impl Device {
    fn proof(&self, gate: &Gate, call: CallId, t: Times) -> Presented {
        let message = gate.challenge_for(call, t).message();
        Presented::Key {
            key: self.keys.public(&self.handle).unwrap(),
            signature: self
                .keys
                .sign(
                    &self.handle,
                    core_people::proof::PURPOSE_CALLER_PROOF,
                    &message,
                )
                .unwrap(),
        }
    }
}

struct TestVault {
    gate: Gate,
    owner: PersonId,
    owner_key: Option<KeyHandle>,
    wire: Arc<EchoWire>,
    clock: u64,
    seq_call: u64,
}

impl TestVault {
    fn open(start: Start, store_at: StoreAt) -> Self {
        let decls = vec![
            decl_tasks(),
            decl_runner(),
            decl_evil(),
            decl_planner(),
            decl_outer(),
        ];
        let bodies: Vec<Arc<dyn CompiledBody + Send + Sync>> = vec![
            Arc::new(TasksBody(decls[0].pin())),
            Arc::new(RunnerBody(decls[1].pin())),
            Arc::new(EvilBody(decls[2].pin())),
            Arc::new(PlannerBody(decls[3].pin())),
            Arc::new(OuterBody(decls[4].pin())),
        ];
        let wire = Arc::new(EchoWire::default());
        let mut ports = Ports::default();
        ports.outside.insert(PORT_WIRE, wire.clone());
        let gate = Gate::open(OpenArgs {
            store: store_at,
            keystore: Keystore::in_memory(),
            compiled: decls.clone(),
            bodies,
            ports,
            start,
            first_person: "Owner".into(),
            times: at(1_000),
        })
        .expect("vault opens");
        let owner = gate
            .folded
            .people
            .first_person()
            .expect("first person exists");
        let owner_key = gate.signing_key;
        let mut tv = Self {
            gate,
            owner,
            owner_key,
            wire,
            clock: 2_000,
            seq_call: 0,
        };
        for d in decls {
            tv.install_pack(d);
        }
        tv
    }

    fn next_time(&mut self) -> Times {
        self.clock += 100;
        at(self.clock)
    }

    fn next_call(&mut self, tag: &str) -> CallId {
        self.seq_call += 1;
        CallId::of(&[tag.as_bytes(), &self.seq_call.to_le_bytes()])
    }

    fn owner_proof(&self, call: CallId, t: Times) -> Presented {
        match self.owner_key {
            Some(kh) => {
                let msg = self.gate.challenge_for(call, t).message();
                Presented::Key {
                    key: self.gate.keystore.public(&kh).unwrap(),
                    signature: self
                        .gate
                        .keystore
                        .sign(&kh, core_people::proof::PURPOSE_CALLER_PROOF, &msg)
                        .unwrap(),
                }
            }
            None => Presented::OneMachine,
        }
    }

    fn owner_call_with_id<T: Serialize>(
        &mut self,
        call: CallId,
        verb: Name,
        args: &T,
        place: Place,
    ) -> CallAnswer {
        let t = self.next_time();
        let presented = self.owner_proof(call, t);
        let reads_place = self
            .gate
            .verbs
            .get(&verb)
            .is_some_and(|v| v.entry.decl.place == core_pack_api::PlaceFrom::Input);
        let input = ActInput {
            args: postcard::to_allocvec(args).expect("args encode"),
            place: reads_place.then_some(place),
            ..ActInput::default()
        }
        .encode();
        self.gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            },
            t,
        )
    }

    fn owner_call<T: Serialize>(&mut self, verb: Name, args: &T, place: Place) -> CallAnswer {
        let call = self.next_call(verb.as_str());
        self.owner_call_with_id(call, verb, args, place)
    }

    fn owner_done<T: Serialize>(
        &mut self,
        verb: Name,
        args: &T,
        place: Place,
    ) -> (Vec<u8>, Receipt) {
        match self.owner_call(verb.clone(), args, place) {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("owner {verb} expected Done, got {other:?}"),
        }
    }

    fn owner_call_raw(&mut self, verb: Name, raw_args: Vec<u8>, place: Place) -> CallAnswer {
        let call = self.next_call(verb.as_str());
        let t = self.next_time();
        let presented = self.owner_proof(call, t);
        let input = ActInput {
            args: raw_args,
            ..ActInput::default()
        }
        .encode();
        self.gate.call(
            CallReq {
                call,
                verb,
                input,
                presented,
                for_whom: None,
                place,
            },
            t,
        )
    }

    fn approve_latest_ordinary_ask(&mut self, max_steps: usize) {
        let asks = self.open_asks();
        let ask = asks
            .iter()
            .rev()
            .find(|a| a.opening.is_none())
            .expect("ordinary open ask");
        let proof = if self.owner_key.is_some() {
            ProofKind::HolderKey
        } else {
            ProofKind::ConfirmByHand
        };
        self.owner_done(
            ANSWER,
            &AnswerArgs {
                ask: ask.ask,
                reply: Reply::ApproveOnce,
                proof,
                effect: ask.effect,
            },
            vault_place(),
        );
        let t = self.next_time();
        let rep = self.gate.tick(t, TickBudget { max_steps });
        assert!(rep.refused.is_empty(), "{:?}", rep.refused);
    }

    fn owner_confirmed<T: Serialize>(
        &mut self,
        verb: Name,
        args: &T,
        place: Place,
        max_steps: usize,
    ) {
        match self.owner_call(verb.clone(), args, place) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => self.approve_latest_ordinary_ask(max_steps),
            other => panic!("owner {verb} expected Done or Held, got {other:?}"),
        }
    }

    fn install_pack(&mut self, decl: Declaration) {
        let name = decl.name.clone();
        match self.owner_call_raw(PACK_INSTALL, decl.encode(), vault_place()) {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { .. } => self.approve_latest_ordinary_ask(256),
            other => panic!("install pack {name} got {other:?}"),
        }
        for _ in 0..2 {
            let t = self.next_time();
            let rep = self.gate.tick(t, TickBudget::default());
            assert!(rep.refused.is_empty(), "{:?}", rep.refused);
        }
    }

    fn set_peer_full_copy(&mut self, peer: MachineId) {
        let key = self.owner_key.expect("owner key for rooted vault");
        let t = self.next_time();
        let view = self.gate.store.snapshot();
        let public = self.gate.keystore.public(&key).unwrap();
        let vault = self.gate.folded.vault.vault().expect("rooted vault");
        let seq = log::signer_seq(&view, &public).map_or(0, |s| s.last) + 1;
        let mut parents = log::heads(&view);
        parents.sort();
        let place = SettingPlace::Machine(peer.0);
        let seen = self.gate.folded.setting.heads(&SlotId {
            key: KEY_RESIDENCE,
            place,
        });
        let write = SlotWrite::set(
            KEY_RESIDENCE,
            place,
            &ResidenceLevel::FullCopy.value(),
            seen,
        );
        let body = ActBody {
            vault: Some(vault),
            kind: ACT_SET,
            payload: SettingActPayload {
                writes: vec![write],
            }
            .encode(),
            signer: public,
            seq,
            parents,
            at: t.authority,
            actor: None,
        };
        let act = SignedAct::sign(body, &self.gate.keystore, &key).unwrap();
        let who = Holder::person(self.owner);
        let call = self.next_call("set-residence");
        commit_at(
            &mut self.gate,
            CommitPlan {
                header: ActHeader {
                    call,
                    verb: Name::new("machine.set_residence"),
                    actor: who,
                    for_whom: who,
                    place: log::log_place(),
                    under: Vec::new(),
                    origin: Origin::Host,
                    proved: None,
                },
                end: ReceiptEnd::Applied,
                word: None,
                batch: Batch::new(),
                arrived: Vec::new(),
                acts: vec![act],
                clear: Vec::new(),
                keep_answer: None,
            },
            t,
        )
        .expect("residence act commits");
    }

    fn open_asks(&mut self) -> Vec<OpenAskSeen> {
        let (raw, _) = self.owner_done(OPEN_ASKS, &(), vault_place());
        postcard::from_bytes(&raw).expect("open asks")
    }

    fn invite_agent(&mut self, label: &str) -> Device {
        let (raw, _) = self.owner_done(
            INVITE,
            &InviteArgs {
                kind: PersonKind::Agent,
                label: label.into(),
                lasts: 86_400_000,
                by_link: true,
                asks_account: false,
            },
            vault_place(),
        );
        let handed: HandedValue = postcard::from_bytes(&raw).unwrap();
        let invited: Invited = postcard::from_bytes(&handed.answer).unwrap();
        let secret: [u8; 32] = handed.value.as_slice().try_into().unwrap();
        let mut keys = Keystore::in_memory();
        let handle = keys.generate();
        let t = self.next_time();
        let joined = accept_on_own_proof(
            &mut self.gate,
            &keys,
            &handle,
            invited.invitation,
            secret,
            &format!("join-{label}"),
            vault_place(),
            t,
        )
        .expect("agent accepts invite");
        assert!(matches!(joined, CallAnswer::Done { .. }), "{joined:?}");
        Device {
            id: invited.person,
            keys,
            handle,
        }
    }

    fn grant(&mut self, holder: Holder, powers_list: &[Name], reach: Reach) {
        let give = Give {
            holder,
            role: None,
            powers: powers_list.iter().cloned().collect(),
            reach,
            kind: GrantKind::Ordinary,
            line_maxima: BTreeMap::new(),
            widens: None,
        };
        let _ = self.owner_done(GIVE, &give, vault_place());
    }

    fn dev_call_with_id<T: Serialize>(
        &mut self,
        dev: &Device,
        call: CallId,
        verb: Name,
        args: &T,
        place: Place,
    ) -> CallAnswer {
        let t = self.next_time();
        let presented = dev.proof(&self.gate, call, t);
        self.gate.call(
            CallReq {
                call,
                verb,
                input: frame(args),
                presented,
                for_whom: None,
                place,
            },
            t,
        )
    }

    fn dev_call<T: Serialize>(
        &mut self,
        dev: &Device,
        verb: Name,
        args: &T,
        place: Place,
    ) -> CallAnswer {
        let call = self.next_call(verb.as_str());
        self.dev_call_with_id(dev, call, verb, args, place)
    }

    /// A read that keeps its receipt, and so its measure: an agent's a day after its Grant was given, which stamps
    /// the Grant's last_use row anew. A plain read leaves neither (row `plain-reads-leave-no-signed-receipt`).
    fn kept_read<T: Serialize>(
        &mut self,
        verb: Name,
        args: &T,
        place: Place,
    ) -> (Vec<u8>, Receipt) {
        let agent = self.invite_agent(&format!("Reader of {verb}"));
        let asked = [core_decls::grant::powers::READ, verb.clone()];
        self.grant(Holder::person(agent.id), &asked, Reach::Vault);
        self.clock += DAY_MS;
        match self.dev_call(&agent, verb.clone(), args, place) {
            CallAnswer::Done { output, receipt } => (output, receipt),
            other => panic!("agent {verb} expected Done, got {other:?}"),
        }
    }

    fn put_record(&mut self, place: Place, text: &str, origin_tag: &str) -> (RowKey, Receipt) {
        let (raw, rec) = self.owner_done(
            memory::PUT_RECORD,
            &PutRecordInput {
                kind: core_memory::shapes::KIND_RECORD,
                text: text.to_string(),
                fields: BTreeMap::new(),
                source: Source::UserStated,
                level: level::PRIVATE,
                written_from: Vec::new(),
                origin: origin_tag.as_bytes().to_vec(),
                occurred: None,
            },
            place,
        );
        let key: RowKey = postcard::from_bytes(&raw).expect("record RowKey");
        (key, rec)
    }

    fn commit_batch(&mut self, tag: &str, verb: Name, place: Place, batch: Batch) -> Receipt {
        let t = self.next_time();
        let who = Holder::person(self.owner);
        let plan = CommitPlan {
            header: ActHeader {
                call: self.next_call(tag),
                verb,
                actor: who,
                for_whom: who,
                place,
                under: Vec::new(),
                origin: Origin::Host,
                proved: None,
            },
            end: ReceiptEnd::Applied,
            word: None,
            batch,
            arrived: Vec::new(),
            acts: Vec::new(),
            clear: Vec::new(),
            keep_answer: None,
        };
        commit_at(&mut self.gate, plan, t)
            .expect("commit_at succeeds")
            .receipt
    }

    fn measure(&self, receipt: &ReceiptId) -> Option<RunMeasure> {
        self.gate.measure_for_receipt(receipt)
    }
}

fn assert_no_raw_bytes_in_measures(gate: &Gate, forbidden: &[&[u8]]) {
    let snap = gate.store.snapshot();
    for table in [TABLE_RUN_MEASURE, TABLE_RUN_MEASURE_INDEX] {
        for (k, row) in snap.scan(&table, &[]) {
            for needle in forbidden {
                assert!(
                    !k.windows(needle.len()).any(|w| w == *needle),
                    "forbidden raw bytes {:?} found in {table} key",
                    String::from_utf8_lossy(needle)
                );
                assert!(
                    !row.body.windows(needle.len()).any(|w| w == *needle),
                    "forbidden raw bytes {:?} found in {table} body",
                    String::from_utf8_lossy(needle)
                );
            }
        }
    }
}

// -------------------------------------------------------------------------------------------------
// Test 1: Pure stand-in producers (Task/Start/Finish), anti-spoof, place isolation, closed read seam
// -------------------------------------------------------------------------------------------------

#[test]
fn test_1_stand_in_producers_task_start_finish_anti_spoof_place_isolation_and_closed_read_seam() {
    let mut tv = TestVault::open(Start::NoRootYet, StoreAt::InMemory);
    let pl_a = world("place-a");
    let pl_b = world("place-b");

    // 1. Closed read seam check: CoreCalls::run_evidence and bind_run_source remain closed defaults.
    let (raw_seams, rec_seams) = tv.kept_read(VERB_EVIL_PROBE_SEAMS, &(), pl_a);
    let (w1, w2): (String, String) = postcard::from_bytes(&raw_seams).unwrap();
    assert_eq!(w1, "pack.no_receipt_read");
    assert_eq!(w2, "pack.no_receipt_read");
    let m_seams = tv.measure(&rec_seams.id).expect("probe read measured");
    assert_eq!(
        m_seams.call_measure.as_ref().unwrap().call_kind,
        CallKind::Read
    );

    // 2. Task Done at place_a with entity owned by stub_tasks.
    let task_id = tid("task-1");
    let res1 = tid("result-1");
    let (_, rec_done1) = tv.owner_done(
        VERB_TASK_PUT,
        &PutTaskArgs {
            task: task_id,
            attempt: Some(AttemptRef {
                attempt: tid("att-1"),
                work: None,
                generation: 1,
            }),
            result: Some(res1),
            use_entity: true,
            record_to_read: None,
            secret_prose: "TASK_SECRET_TEXT_SHOULD_NOT_BE_STORED".into(),
        },
        pl_a,
    );
    let m_done1 = tv.measure(&rec_done1.id).expect("task done measured");
    assert!(matches!(
        m_done1.producer_facts.as_slice(),
        [ProducerMeasure::Task { task, closing_result, .. }]
            if *task == task_id && *closing_result == Some(res1)
    ));

    // 3. Evil pack tries to spoof TaskFact for stub_tasks's entity -> ignored WITHOUT veto!
    let (evil_out, rec_evil) = tv.owner_done(
        VERB_EVIL_SPOOF_TASK,
        &(task_id, tid("spoofed-result")),
        pl_a,
    );
    assert_eq!(evil_out, b"evil-applied");
    let m_evil = tv.measure(&rec_evil.id).expect("evil act still measured");
    assert!(
        m_evil.producer_facts.is_empty(),
        "spoofed TaskFact must be dropped without vetoing the act"
    );

    // 4. Evil read-only verb tries to emit notes with zero owning writes -> ignored WITHOUT veto!
    let (evil_r_out, rec_evil_r) = tv.kept_read(VERB_EVIL_READ_NOTE, &task_id, pl_a);
    assert_eq!(evil_r_out, b"read-ok");
    let m_evil_r = tv.measure(&rec_evil_r.id).expect("evil read measured");
    assert!(
        m_evil_r.producer_facts.is_empty(),
        "notes without owning writes must be dropped without veto"
    );

    // 5. Start at place_a joins to exact-place standing Done (res1, rec_done1).
    let loc_a = tid("run-loc-a");
    let req_d = tid("req-digest-a");
    let chk_d = tid("check-digest-a");
    let (_, rec_start_a) = tv.owner_done(
        VERB_RUN_START,
        &StartArgs {
            locator: loc_a,
            task: Some(task_id),
            request_digest: req_d,
            requirement_digests: vec![chk_d],
            generic_plan: None,
            secret_note: "RUN_SECRET_NOTE_NEVER_KEPT".into(),
        },
        pl_a,
    );
    let m_start_a = tv.measure(&rec_start_a.id).expect("start_a measured");
    assert!(m_start_a.supporting_receipts.contains(&rec_done1.id));
    assert!(matches!(
        m_start_a.producer_facts.as_slice(),
        [ProducerMeasure::Start {
            locator,
            standing_done,
            standing_done_receipt,
            request_digest,
            requirement_digests,
            ..
        }] if *locator == loc_a
            && *standing_done == Some((task_id, res1))
            && *standing_done_receipt == Some(rec_done1.id)
            && *request_digest == Some(req_d)
            && requirement_digests == &[chk_d]
    ));

    // 6. Place isolation: Start at place_b for same task_id must NOT see place_a's standing Done!
    let loc_b = tid("run-loc-b");
    let (_, rec_start_b) = tv.owner_done(
        VERB_RUN_START,
        &StartArgs {
            locator: loc_b,
            task: Some(task_id),
            request_digest: tid("req-b"),
            requirement_digests: vec![],
            generic_plan: None,
            secret_note: "PLACE_B_SECRET".into(),
        },
        pl_b,
    );
    let m_start_b = tv.measure(&rec_start_b.id).expect("start_b measured");
    assert!(matches!(
        m_start_b.producer_facts.as_slice(),
        [ProducerMeasure::Start {
            standing_done: None,
            standing_done_receipt: None,
            ..
        }]
    ));

    // 7. Finish joins to Start_a with pinned requirement -> CheckOutcome::Passed,
    // and bogus FinishFact.spent NEVER becomes settlement or call_measure.spent!
    let act_d = tid("action-digest-a");
    let out_d = tid("result-digest-a");
    let (_, rec_fin_a) = tv.owner_done(
        VERB_RUN_FINISH,
        &FinishArgs {
            locator: loc_a,
            task: Some(task_id),
            action_digest: Some(act_d),
            result_digest: Some(out_d),
            failure_digest: None,
            mode: 8, // CandidatePassed
            bogus_spent: Some(999_999),
        },
        pl_a,
    );
    let m_fin_a = tv.measure(&rec_fin_a.id).expect("finish_a measured");
    assert!(
        m_fin_a.settlement.is_none(),
        "body must never set paid spend"
    );
    assert_eq!(
        m_fin_a.call_measure.as_ref().unwrap().spent,
        None,
        "FinishFact.spent must never populate call_measure.spent"
    );
    assert!(m_fin_a.supporting_receipts.contains(&rec_start_a.id));
    assert!(matches!(
        m_fin_a.producer_facts.as_slice(),
        [ProducerMeasure::Finish {
            start_receipt,
            action_digest,
            result_digest,
            check_outcome: CheckOutcome::Passed,
            ..
        }] if *start_receipt == Some(rec_start_a.id)
            && *action_digest == Some(act_d)
            && *result_digest == Some(out_d)
    ));

    // 8. Reopen / set-aside (`result: None`) clears standing Done at place_a.
    let _ = tv.owner_done(
        VERB_TASK_PUT,
        &PutTaskArgs {
            task: task_id,
            attempt: None,
            result: None,
            use_entity: true,
            record_to_read: None,
            secret_prose: "REOPENED_TEXT".into(),
        },
        pl_a,
    );
    let (_, rec_start_after_reopen) = tv.owner_done(
        VERB_RUN_START,
        &StartArgs {
            locator: tid("run-loc-after-reopen"),
            task: Some(task_id),
            request_digest: tid("req-reopen"),
            requirement_digests: vec![],
            generic_plan: None,
            secret_note: "AFTER_REOPEN".into(),
        },
        pl_a,
    );
    let m_after_reopen = tv.measure(&rec_start_after_reopen.id).unwrap();
    assert!(matches!(
        m_after_reopen.producer_facts.as_slice(),
        [ProducerMeasure::Start {
            standing_done: None,
            ..
        }]
    ));

    // 9. Replacement Done updates standing Done to res2 & rec_done2.
    let res2 = tid("result-2");
    let (_, rec_done2) = tv.owner_done(
        VERB_TASK_PUT,
        &PutTaskArgs {
            task: task_id,
            attempt: None,
            result: Some(res2),
            use_entity: true,
            record_to_read: None,
            secret_prose: "REPLACED_DONE".into(),
        },
        pl_a,
    );
    let (_, rec_start_after_replace) = tv.owner_done(
        VERB_RUN_START,
        &StartArgs {
            locator: tid("run-loc-after-replace"),
            task: Some(task_id),
            request_digest: tid("req-replace"),
            requirement_digests: vec![],
            generic_plan: None,
            secret_note: "AFTER_REPLACE".into(),
        },
        pl_a,
    );
    let m_after_replace = tv.measure(&rec_start_after_replace.id).unwrap();
    assert!(matches!(
        m_after_replace.producer_facts.as_slice(),
        [ProducerMeasure::Start { standing_done, standing_done_receipt, .. }]
            if *standing_done == Some((task_id, res2))
                && *standing_done_receipt == Some(rec_done2.id)
    ));

    assert_no_raw_bytes_in_measures(
        &tv.gate,
        &[
            b"TASK_SECRET_TEXT_SHOULD_NOT_BE_STORED",
            b"RUN_SECRET_NOTE_NEVER_KEPT",
            b"REOPENED_TEXT",
            b"REPLACED_DONE",
        ],
    );
}

// -------------------------------------------------------------------------------------------------
// Test 2: Stand-in planner: never Alone for missing team, positive solo, patterns, spend, conflict
// -------------------------------------------------------------------------------------------------

#[test]
fn test_2_stand_in_planner_team_redundancy_positive_solo_expected_spend_and_conflict() {
    let mut tv = TestVault::open(Start::NoRootYet, StoreAt::InMemory);
    let pl = world("plan-world");

    // 1. team: None WITHOUT positive solo row MUST stay Unknown (NEVER Alone).
    let plan1 = tid("plan-1");
    let task1 = tid("plan-task-1");
    let (_, r1) = tv.owner_done(
        VERB_PLAN_EMIT,
        &PlanEmitArgs {
            plan: plan1,
            task: Some(task1),
            team: None,
            expected_spend: Some(4_200),
            positive_solo: false,
            pattern: None,
            members: vec![],
            unit: Some("tokens".into()),
            launched_children: vec![],
        },
        pl,
    );
    let m1 = tv.measure(&r1.id).unwrap();
    assert!(matches!(
        m1.producer_facts.as_slice(),
        [ProducerMeasure::Plan {
            team,
            expected_spend: Some(ExpectedSpend { plan, amount: 4_200, unit: Some(u) }),
            ..
        }] if team.team.is_none()
            && team.redundancy == TeamRedundancy::Unknown
            && *plan == plan1
            && u.as_str() == "tokens"
    ));

    // 2. Explicit positive solo row -> TeamRedundancy::Alone.
    let plan2 = tid("plan-2");
    let task2 = tid("plan-task-2");
    let (_, r2) = tv.owner_done(
        VERB_PLAN_EMIT,
        &PlanEmitArgs {
            plan: plan2,
            task: Some(task2),
            team: None,
            expected_spend: None,
            positive_solo: true,
            pattern: None,
            members: vec![],
            unit: None,
            launched_children: vec![],
        },
        pl,
    );
    let m2 = tv.measure(&r2.id).unwrap();
    assert!(matches!(
        m2.producer_facts.as_slice(),
        [ProducerMeasure::Plan { team, .. }]
            if team.team.is_none() && team.redundancy == TeamRedundancy::Alone
    ));

    // 3. Team pattern "committee" -> TeamRedundancy::Planned with member ids.
    let team_c = tid("team-committee");
    let mem_a = tid("mem-a");
    let mem_b = tid("mem-b");
    let task3 = tid("plan-task-3");
    let (_, r3) = tv.owner_done(
        VERB_PLAN_EMIT,
        &PlanEmitArgs {
            plan: plan1,
            task: Some(task3),
            team: Some(team_c),
            expected_spend: None,
            positive_solo: false,
            pattern: Some("committee".into()),
            members: vec![mem_a, mem_b],
            unit: None,
            launched_children: vec![],
        },
        pl,
    );
    let m3 = tv.measure(&r3.id).unwrap();
    assert!(matches!(
        m3.producer_facts.as_slice(),
        [ProducerMeasure::Plan { team, .. }]
            if team.team == Some(team_c)
                && team.redundancy == TeamRedundancy::Planned
                && team.members == vec![mem_a, mem_b]
    ));

    // 4. Conflicting team on the same (place, task3) drops redundancy back to Unknown!
    let team_conflict = tid("team-conflict");
    let (_, r3_conflict) = tv.owner_done(
        VERB_PLAN_EMIT,
        &PlanEmitArgs {
            plan: plan1,
            task: Some(task3),
            team: Some(team_conflict),
            expected_spend: None,
            positive_solo: false,
            pattern: Some("rotation".into()),
            members: vec![mem_a],
            unit: None,
            launched_children: vec![],
        },
        pl,
    );
    let m3_conflict = tv.measure(&r3_conflict.id).unwrap();
    assert!(matches!(
        m3_conflict.producer_facts.as_slice(),
        [ProducerMeasure::Plan { team, .. }]
            if team.team.is_none() && team.redundancy == TeamRedundancy::Unknown
    ));

    // 5. Team pattern "rotation" -> Exclusive; unknown pattern -> Unknown.
    let task4 = tid("plan-task-4");
    let team_rot = tid("team-rotation");
    let (_, r4) = tv.owner_done(
        VERB_PLAN_EMIT,
        &PlanEmitArgs {
            plan: plan1,
            task: Some(task4),
            team: Some(team_rot),
            expected_spend: None,
            positive_solo: false,
            pattern: Some("rotation".into()),
            members: vec![mem_a],
            unit: None,
            launched_children: vec![],
        },
        pl,
    );
    assert!(matches!(
        tv.measure(&r4.id).unwrap().producer_facts.as_slice(),
        [ProducerMeasure::Plan { team, .. }]
            if team.team == Some(team_rot) && team.redundancy == TeamRedundancy::Exclusive
    ));

    let task5 = tid("plan-task-5");
    let team_unk = tid("team-unknown-pat");
    let (_, r5) = tv.owner_done(
        VERB_PLAN_EMIT,
        &PlanEmitArgs {
            plan: plan1,
            task: Some(task5),
            team: Some(team_unk),
            expected_spend: None,
            positive_solo: false,
            pattern: Some("unrecognized_future_pattern".into()),
            members: vec![mem_a],
            unit: None,
            launched_children: vec![],
        },
        pl,
    );
    assert!(matches!(
        tv.measure(&r5.id).unwrap().producer_facts.as_slice(),
        [ProducerMeasure::Plan { team, .. }]
            if team.team == Some(team_unk) && team.redundancy == TeamRedundancy::Unknown
    ));
}

// -------------------------------------------------------------------------------------------------
// Test 3: Real core-run try transitions, classified waits, lease, complete, same work different try
// -------------------------------------------------------------------------------------------------

#[test]
fn test_3_real_core_run_try_transitions_waits_lease_complete_and_same_work_different_tries() {
    let mut tv = TestVault::open(Start::NoRootYet, StoreAt::InMemory);
    let pl = world("run-world");
    let machine = MachineId(tv.gate.machine);
    let here_at = |gate: &Gate, ms: u64| Here {
        machine: MachineId(gate.machine),
        copy: gate.copy,
        now: Moment(ms),
    };
    let worker = RunHolder {
        machine,
        worker: tid("worker-1"),
        boot: tid("boot-1"),
        person: false,
    };

    let work = WorkId(tid("shared-work-key"));
    let new_work = NewWork {
        work,
        kind: WorkKind {
            name: Name::new("stub.job"),
            may_be_taken_again: true,
            tried_again: TriedAgain::On(BTreeSet::new()),
        },
        place: pl,
        paid: false,
        named: BTreeSet::from([machine]),
        root: None,
        started_under: StartedUnder {
            act: tid("starter-act"),
            grant: None,
        },
        parent: None,
    };

    // 1. Enqueue -> Try #1 Ready (opens Queue wait).
    let (try1, b_enq) = core_run::enqueue(
        &tv.gate.store.snapshot(),
        &here_at(&tv.gate, 3_000),
        new_work,
        10_000,
    )
    .expect("enqueue");
    let r_enq = tv.commit_batch("enq", Name::new("run.enqueue"), pl, b_enq);
    let m_enq = tv.measure(&r_enq.id).expect("enqueue measured");
    assert_eq!(m_enq.try_binding.as_ref().unwrap().try_id, try1);
    assert_eq!(m_enq.try_binding.as_ref().unwrap().work, work);
    assert_eq!(m_enq.try_binding.as_ref().unwrap().number, 1);
    assert_eq!(m_enq.transitions.len(), 1);
    assert_eq!(m_enq.transitions[0].life, Life::Ready);
    assert_eq!(
        m_enq.transitions[0].wait_event,
        Some(WaitTransition::Opened(WaitClass::Queue))
    );
    assert!(m_enq.transitions[0].complete);

    // 2. Claim -> Claimed (closes Queue wait and sets lease_end).
    let b_claim = core_run::claim(
        &tv.gate.store.snapshot(),
        &here_at(&tv.gate, 3_100),
        try1,
        worker,
        10_000,
        None,
    )
    .expect("claim");
    let r_claim = tv.commit_batch("claim1", Name::new("run.claim"), pl, b_claim);
    let m_claim = tv.measure(&r_claim.id).unwrap();
    assert_eq!(m_claim.transitions[0].life, Life::Claimed);
    assert_eq!(
        m_claim.transitions[0].wait_event,
        Some(WaitTransition::Closed(WaitClass::Queue))
    );
    assert!(m_claim.transitions[0].lease_end.is_some());

    // 3. Start -> Running (active execution; queue wait already closed at Claim).
    let ref1 = core_run::read_try(&tv.gate.store.snapshot(), try1)
        .unwrap()
        .reference();
    let Started::Running(b_start) = core_run::start(
        &tv.gate.store.snapshot(),
        &here_at(&tv.gate, 3_200),
        ref1,
        &worker,
        true,
        None,
    )
    .expect("start") else {
        panic!("expected Running");
    };
    let r_start = tv.commit_batch("start1", Name::new("run.start"), pl, b_start);
    let m_start = tv.measure(&r_start.id).unwrap();
    assert_eq!(m_start.transitions[0].life, Life::Running);
    assert_eq!(m_start.transitions[0].wait_event, None);

    // 4. Park(Person) -> PersonWait (opens Person wait, blocked = true).
    let sig_person = WaitFor::Person(tv.owner.0);
    let b_park_p = core_run::park(
        &tv.gate.store.snapshot(),
        &here_at(&tv.gate, 3_300),
        ref1,
        sig_person.clone(),
    )
    .expect("park person");
    let r_park_p = tv.commit_batch("park_p", Name::new("run.park"), pl, b_park_p);
    let m_park_p = tv.measure(&r_park_p.id).unwrap();
    assert_eq!(m_park_p.transitions[0].life, Life::PersonWait);
    assert_eq!(
        m_park_p.transitions[0].wait_event,
        Some(WaitTransition::Opened(WaitClass::Person))
    );
    assert!(m_park_p.transitions[0].blocked);

    // 5. Wake from Person -> Running (closes Person wait, and TABLE_WAIT deletion must NOT invalidate r_park_p!).
    let b_wake_p = core_run::wake_held_by(
        &tv.gate.store.snapshot(),
        &here_at(&tv.gate, 3_400),
        try1,
        &sig_person,
        10_000,
        worker,
    )
    .expect("wake person");
    let r_wake_p = tv.commit_batch("wake_p", Name::new("run.wake"), pl, b_wake_p);
    let m_wake_p = tv.measure(&r_wake_p.id).unwrap();
    assert_eq!(m_wake_p.transitions[0].life, Life::Running);
    assert_eq!(
        m_wake_p.transitions[0].wait_event,
        Some(WaitTransition::Closed(WaitClass::Person))
    );
    assert!(
        tv.measure(&r_park_p.id).is_some(),
        "normal TABLE_WAIT cleanup on wake must not invalidate prior park measure"
    );

    // 6. Park(DueTime) -> OtherWait (opens Other wait), then Wake -> Running (closes Other wait).
    let sig_due = WaitFor::DueTime(Moment(3_600));
    let b_park_o = core_run::park(
        &tv.gate.store.snapshot(),
        &here_at(&tv.gate, 3_500),
        ref1,
        sig_due.clone(),
    )
    .expect("park due");
    let r_park_o = tv.commit_batch("park_o", Name::new("run.park"), pl, b_park_o);
    assert_eq!(
        tv.measure(&r_park_o.id).unwrap().transitions[0].wait_event,
        Some(WaitTransition::Opened(WaitClass::Other))
    );

    let b_wake_o = core_run::wake_held_by(
        &tv.gate.store.snapshot(),
        &here_at(&tv.gate, 3_700),
        try1,
        &sig_due,
        10_000,
        worker,
    )
    .expect("wake due");
    let r_wake_o = tv.commit_batch("wake_o", Name::new("run.wake"), pl, b_wake_o);
    assert_eq!(
        tv.measure(&r_wake_o.id).unwrap().transitions[0].wait_event,
        Some(WaitTransition::Closed(WaitClass::Other))
    );

    // 7. Renew lease -> lease_end advances.
    let b_renew = core_run::renew(
        &tv.gate.store.snapshot(),
        &here_at(&tv.gate, 3_800),
        ref1,
        &worker,
        20_000,
    )
    .expect("renew");
    let r_renew = tv.commit_batch("renew", Name::new("run.renew"), pl, b_renew);
    assert_eq!(
        tv.measure(&r_renew.id).unwrap().transitions[0].lease_end,
        Some(Moment(23_800))
    );

    // 8. Give back Try #1 -> automatically creates Try #2 on the SAME WorkId!
    let (next_opt, b_gb) = core_run::give_back(
        &tv.gate.store.snapshot(),
        &here_at(&tv.gate, 3_900),
        ref1,
        &worker,
    )
    .expect("give_back");
    let try2 = next_opt.expect("next try created");
    assert_ne!(try1, try2, "same work key, different try -> distinct TryId");
    let r_gb = tv.commit_batch("give_back", Name::new("run.give_back"), pl, b_gb);
    let m_gb = tv.measure(&r_gb.id).unwrap();
    assert!(
        m_gb.transitions
            .iter()
            .any(|t| t.try_ref.try_id == try1 && t.life == Life::GivenBack)
    );
    assert!(
        m_gb.transitions
            .iter()
            .any(|t| t.try_ref.try_id == try2 && t.life == Life::Ready)
    );

    // 9. Claim, Start, and Close(Done) Try #2 -> distinct TryId binding on same WorkId.
    let b_c2 = core_run::claim(
        &tv.gate.store.snapshot(),
        &here_at(&tv.gate, 4_000),
        try2,
        worker,
        10_000,
        None,
    )
    .unwrap();
    let _ = tv.commit_batch("claim2", Name::new("run.claim"), pl, b_c2);
    let ref2 = core_run::read_try(&tv.gate.store.snapshot(), try2)
        .unwrap()
        .reference();
    let Started::Running(b_s2) = core_run::start(
        &tv.gate.store.snapshot(),
        &here_at(&tv.gate, 4_100),
        ref2,
        &worker,
        true,
        None,
    )
    .unwrap() else {
        panic!("expected Running");
    };
    let _ = tv.commit_batch("start2", Name::new("run.start"), pl, b_s2);
    let b_end2 = core_run::end(
        &tv.gate.store.snapshot(),
        &here_at(&tv.gate, 4_200),
        ref2,
        &worker,
        EndHow::Done,
    )
    .unwrap();
    let r_end2 = tv.commit_batch("end2", Name::new("run.end"), pl, b_end2);
    let m_end2 = tv.measure(&r_end2.id).unwrap();
    let tb2 = m_end2.try_binding.as_ref().unwrap();
    assert_eq!(tb2.work, work);
    assert_eq!(tb2.try_id, try2);
    assert_ne!(tb2.try_id, try1);
    assert_eq!(tb2.number, 2);
    assert_eq!(m_end2.transitions[0].life, Life::Done);
    assert!(m_end2.transitions[0].complete);
    assert!(!m_end2.transitions[0].spans.is_empty());
}

// -------------------------------------------------------------------------------------------------
// Test 4: A plain read leaves nothing; a kept read is measured, non-interference, replay, same-call distinct receipts
// -------------------------------------------------------------------------------------------------

#[test]
fn test_4_plain_read_leaves_nothing_non_interference_replay_and_same_call_distinct_receipts() {
    let dir = tempfile::tempdir().expect("tempdir for a real disk");
    let mut tv = TestVault::open(Start::OwnersKey, StoreAt::Folder(dir.path().to_path_buf()));
    let pl = world("read-world");
    let (rec_key, _) = tv.put_record(pl, "ORDINARY_RECORD_CONTENT", "rec-1");
    let agent = tv.invite_agent("Worker Agent");
    tv.grant(
        Holder::person(agent.id),
        &[
            core_decls::grant::powers::READ,
            VERB_TASK_READ,
            VERB_TASK_PUT,
        ],
        Reach::Vault,
    );

    // 1. A read inside an act keeps its receipt though it changes no row: measured, zero receipt lines!
    let (_, outer_rec) = tv.owner_done(
        VERB_OUTER_CALL,
        &OuterCallArgs {
            read_record: rec_key.clone(),
            task_args: PutTaskArgs {
                task: tid("task-beside-a-read"),
                attempt: None,
                result: None,
                use_entity: false,
                record_to_read: None,
                secret_prose: "BESIDE_A_READ".into(),
            },
        },
        pl,
    );
    let m_read = tv
        .gate
        .store
        .snapshot()
        .scan(&TABLE_RUN_MEASURE, &[])
        .into_iter()
        .filter_map(|(_, row)| row.read::<RunMeasure>())
        .find(|m| m.verb == VERB_TASK_READ && m.proof.outer == Some(outer_rec.call))
        .expect("inner read measured");
    assert!(m_read.proof.signed);
    assert_eq!(
        m_read.call_measure.as_ref().unwrap().call_kind,
        CallKind::Read
    );

    // Non-interference: NO receipt line written by the measurement!
    for table in [TABLE_RECEIPT_LINE, TABLE_RECEIPT_LINE_HERE] {
        let lines = tv
            .gate
            .store
            .snapshot()
            .scan(&table, &m_read.receipt.0.to_stored());
        assert!(
            lines.is_empty(),
            "measurement must not add {table} rows: {lines:?}"
        );
    }

    // Non-interference with record_filter: read stays Did::Read (NOT Did::Act)!
    let (raw_all, _) = tv.owner_done(
        RECEIPTS,
        &ReceiptsFilterAsk {
            from: Moment(0),
            to: Moment(u64::MAX),
            after: None,
            under: None,
            order: ReceiptsOrder::Newest,
            size: Some(50),
            acts_only: Some(false),
            actor: Some(m_read.proof.actor),
            non_applied: Some(false),
        },
        vault_place(),
    );
    let page_all: ReceiptsCountedPage = postcard::from_bytes(&raw_all).unwrap();
    let seen = page_all
        .receipts
        .iter()
        .find(|i| i.receipt == m_read.receipt)
        .expect("read receipt in vault.receipts");
    assert_eq!(
        seen.did,
        Did::Read,
        "measurement must not flip Did::Read to Did::Act"
    );

    let (raw_acts, _) = tv.owner_done(
        RECEIPTS,
        &ReceiptsFilterAsk {
            from: Moment(0),
            to: Moment(u64::MAX),
            after: None,
            under: None,
            order: ReceiptsOrder::Newest,
            size: Some(50),
            acts_only: Some(true),
            actor: Some(m_read.proof.actor),
            non_applied: Some(false),
        },
        vault_place(),
    );
    let page_acts: ReceiptsCountedPage = postcard::from_bytes(&raw_acts).unwrap();
    assert!(
        !page_acts
            .receipts
            .iter()
            .any(|i| i.receipt == m_read.receipt),
        "acts_only must exclude an ordinary read"
    );

    // A read a day after the agent Grant's last use stamps its last_use row anew, and keeps its receipt beside
    // that row: the measure exists with Read kind and exact actor/signature!
    tv.clock += DAY_MS;
    let first_call = tv.next_call("agent-first-read");
    let first_rec = match tv.dev_call_with_id(&agent, first_call, VERB_TASK_READ, &rec_key, pl) {
        CallAnswer::Done { receipt, .. } => receipt,
        other => panic!("expected Done, got {other:?}"),
    };
    let m_first = tv.measure(&first_rec.id).expect("kept read measured");
    assert_eq!(m_first.call, first_call);
    assert_eq!(m_first.proof.actor, Holder::person(agent.id));
    assert!(m_first.proof.signed);
    assert_eq!(
        m_first.call_measure.as_ref().unwrap().call_kind,
        CallKind::Read
    );
    assert!(m_first.call_measure.as_ref().unwrap().is_read);
    assert!(
        tv.gate
            .store
            .snapshot()
            .get(&RowKey::by_id(TABLE_RECEIPT_SIGNATURE, first_rec.id.0))
            .is_some(),
        "receipt signature row preserved"
    );

    // The next is an ordinary agent plain read: no commit, so no receipt, no signature and no measurement!
    let seq_before = tv.gate.seq();
    let plain_rec = match tv.dev_call(&agent, VERB_TASK_READ, &rec_key, pl) {
        CallAnswer::Done { receipt, .. } => receipt,
        other => panic!("expected Done, got {other:?}"),
    };
    assert_eq!(tv.gate.seq(), seq_before, "a plain read makes no commit");
    assert!(
        tv.gate.reads_due_in().is_none(),
        "a plain read leaves nothing to flush"
    );
    assert!(
        tv.measure(&plain_rec.id).is_none(),
        "a plain read leaves no receipt to measure"
    );

    // 2. Repeat returning a kept answer produces NO second measurement!
    let write_call = tv.next_call("idempotent-write");
    let task_args = PutTaskArgs {
        task: tid("replay-task"),
        attempt: None,
        result: Some(tid("replay-res")),
        use_entity: false,
        record_to_read: None,
        secret_prose: "REPLAY_SECRET".into(),
    };
    let (_, w_rec1) = match tv.owner_call_with_id(write_call, VERB_TASK_PUT, &task_args, pl) {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("expected Done, got {other:?}"),
    };
    let seq_after_first = tv.gate.seq();
    let measures_after_first = tv.gate.store.snapshot().scan(&TABLE_RUN_MEASURE, &[]).len();
    let (_, w_rec2) = match tv.owner_call_with_id(write_call, VERB_TASK_PUT, &task_args, pl) {
        CallAnswer::Done { output, receipt } => (output, receipt),
        other => panic!("expected kept Done, got {other:?}"),
    };
    assert_eq!(w_rec1.id, w_rec2.id, "repeat returns kept receipt");
    assert_eq!(
        tv.gate.seq(),
        seq_after_first,
        "repeat performs no second commit"
    );
    assert_eq!(
        tv.gate.store.snapshot().scan(&TABLE_RUN_MEASURE, &[]).len(),
        measures_after_first,
        "repeat produces no second measurement"
    );

    // 3. Same CallId, different ReceiptId (Refused -> Held -> Applied) -> distinct RunMeasures!
    let shared_call = tv.next_call("same-call-diff-receipt");
    let ungranted_args = StartArgs {
        locator: tid("retry-loc"),
        task: None,
        request_digest: tid("retry-req"),
        requirement_digests: vec![],
        generic_plan: None,
        secret_note: "RETRY_NOTE".into(),
    };
    let ref_rec =
        match tv.dev_call_with_id(&agent, shared_call, VERB_RUN_START, &ungranted_args, pl) {
            CallAnswer::Refused {
                receipt: Some(r), ..
            } => r,
            other => panic!("expected Refused with receipt, got {other:?}"),
        };
    tv.grant(Holder::person(agent.id), &[VERB_RUN_START], Reach::Vault);
    let ok_rec = match tv.dev_call_with_id(&agent, shared_call, VERB_RUN_START, &ungranted_args, pl)
    {
        CallAnswer::Done { receipt, .. } => receipt,
        CallAnswer::Held {
            receipt: held_rec, ..
        } => {
            assert_ne!(ref_rec.id, held_rec.id);
            let m_held = tv.measure(&held_rec.id).expect("held measured");
            assert_eq!(m_held.call, shared_call);
            assert_eq!(
                m_held.call_measure.as_ref().unwrap().outcome,
                CallOutcome::Held
            );
            tv.approve_latest_ordinary_ask(16);
            match tv.dev_call_with_id(&agent, shared_call, VERB_RUN_START, &ungranted_args, pl) {
                CallAnswer::Done { receipt, .. } => receipt,
                other => panic!("expected Done after approval, got {other:?}"),
            }
        }
        other => panic!("expected Done or Held after grant, got {other:?}"),
    };
    assert_ne!(ref_rec.id, ok_rec.id, "distinct receipts for same CallId");
    let m_ref = tv.measure(&ref_rec.id).expect("refusal measured");
    let m_ok = tv.measure(&ok_rec.id).expect("retry measured");
    assert_eq!(m_ref.call, shared_call);
    assert_eq!(m_ok.call, shared_call);
    assert_eq!(
        m_ref.call_measure.as_ref().unwrap().outcome,
        CallOutcome::Refused
    );
    assert_eq!(
        m_ok.call_measure.as_ref().unwrap().outcome,
        CallOutcome::Applied
    );
}

// -------------------------------------------------------------------------------------------------
// Test 5: Opening denial bound exclusively at `kinds::opening::deny` and zero raw requester_reason
// -------------------------------------------------------------------------------------------------

#[test]
fn test_5_opening_denial_bound_exclusively_at_opening_deny_and_zero_raw_reason() {
    let mut tv = TestVault::open(Start::NoRootYet, StoreAt::InMemory);
    let pl = vault_place();
    let agent = tv.invite_agent("Opening Requester");
    let open_key = owner_open_key(VERB_OUTER_OPENED.as_str()).unwrap();
    tv.grant(
        Holder::person(agent.id),
        &[VERB_OUTER_OPENED, VERB_OUTER_HOLDABLE],
        Reach::Vault,
    );

    // 1. Agent calls checkin.request_opening with a sensitive requester_reason -> Held + opening slot reserved.
    const SECRET_REASON: &str = "TOP_SECRET_OPENING_REASON_NEVER_LEAK";
    let req = OpeningRequest {
        key: open_key.clone(),
        requester_reason: SECRET_REASON.to_string(),
        target: None,
    };
    let (held_id, req_rec) = match tv.dev_call(&agent, REQUEST_OPENING, &req, pl) {
        CallAnswer::Held { held, receipt } => (held, receipt),
        other => panic!("expected Held for request_opening, got {other:?}"),
    };
    let m_req = tv.measure(&req_rec.id).expect("request_opening measured");
    assert_eq!(
        m_req.call_measure.as_ref().unwrap().outcome,
        CallOutcome::Held
    );
    assert!(m_req.opening_denial.is_none(), "reserve is not a denial");

    // 2. Owner answers Reply::Deny via checkin.answer -> kinds::opening::deny stamps opening_denial!
    let asks = tv.open_asks();
    let open_ask = asks
        .iter()
        .find(|a| a.opening.is_some())
        .expect("opening ask present");
    let deny_offer = open_ask
        .opening
        .as_ref()
        .expect("opening preview")
        .choices
        .iter()
        .find(|c| c.choice == OpeningChoice::Deny)
        .expect("offered Deny choice");
    let deny_rec = match tv.owner_call_with_id(
        deny_offer.call_id,
        ANSWER,
        &AnswerArgs {
            ask: open_ask.ask,
            reply: Reply::Deny,
            proof: deny_offer.proof,
            effect: open_ask.effect,
        },
        pl,
    ) {
        CallAnswer::Done { receipt, .. } => receipt,
        other => panic!("owner opening deny expected Done, got {other:?}"),
    };
    let m_deny = tv.measure(&deny_rec.id).expect("opening deny measured");
    let od = m_deny
        .opening_denial
        .as_ref()
        .expect("kinds::opening::deny must stamp opening_denial");
    assert_eq!(od.word.as_str(), "opening.denied");
    assert_eq!(od.ask, open_ask.ask);
    assert_eq!(od.held, held_id);
    assert_eq!(od.request_receipt, Some(req_rec.id));
    assert_eq!(od.requester, agent.id);
    assert_eq!(
        od.key,
        core_pack_api::act_power_name(VERB_OUTER_OPENED.as_str()).unwrap()
    );
    assert_eq!(od.reach, Reach::Vault);
    assert!(m_deny.supporting_receipts.contains(&req_rec.id));

    // 3. Generic non-opening ask denied via checkin.answer -> opening_denial MUST be None!
    let held_non_open = tv.dev_call(&agent, VERB_OUTER_HOLDABLE, &"generic-hold".to_string(), pl);
    assert!(
        matches!(held_non_open, CallAnswer::Held { .. }),
        "guarded outbound verb must hold: {held_non_open:?}"
    );
    let asks2 = tv.open_asks();
    let generic_ask = asks2
        .iter()
        .find(|a| a.opening.is_none())
        .expect("generic non-opening ask present");
    let (_, generic_deny_rec) = tv.owner_done(
        ANSWER,
        &AnswerArgs {
            ask: generic_ask.ask,
            reply: Reply::Deny,
            proof: ProofKind::ConfirmByHand,
            effect: generic_ask.effect,
        },
        pl,
    );
    let m_gen_deny = tv
        .measure(&generic_deny_rec.id)
        .expect("generic deny measured");
    assert!(
        m_gen_deny.opening_denial.is_none(),
        "generic non-opening deny must NOT produce opening_denial"
    );

    // 4. Generic ask closure (`kinds::opening::release` / `erase`) -> opening_denial MUST be None!
    let agent2 = tv.invite_agent("Opening Requester 2");
    tv.grant(
        Holder::person(agent2.id),
        &[VERB_OUTER_OPENED],
        Reach::Vault,
    );
    let req2 = OpeningRequest {
        key: open_key.clone(),
        requester_reason: "SECOND_REASON_FOR_RELEASE".to_string(),
        target: None,
    };
    let (held_id2, _) = match tv.dev_call(&agent2, REQUEST_OPENING, &req2, pl) {
        CallAnswer::Held { held, receipt } => (held, receipt),
        other => panic!("expected Held, got {other:?}"),
    };
    let asks3 = tv.open_asks();
    let open_ask2 = asks3
        .iter()
        .find(|a| a.opening.is_some())
        .expect("second opening ask");
    let binding2 = core_gate::kinds::opening::Binding {
        requester: agent2.id,
        key: core_pack_api::act_power_name(VERB_OUTER_OPENED.as_str()).unwrap(),
        reach: Reach::Vault,
        ask: open_ask2.ask,
        held: held_id2,
        request: core_gate::call::read_held(&tv.gate.store.snapshot(), &held_id2)
            .unwrap()
            .0
            .request,
        attached: false,
    };
    let b_rel = core_gate::kinds::opening::release(&tv.gate.store.snapshot(), &binding2)
        .expect("release slot");
    let rel_rec = tv.commit_batch("release-opening", Name::new("checkin.withdraw"), pl, b_rel);
    assert!(
        tv.measure(&rel_rec.id).unwrap().opening_denial.is_none(),
        "opening release/withdraw must NOT produce opening_denial"
    );

    assert_no_raw_bytes_in_measures(
        &tv.gate,
        &[SECRET_REASON.as_bytes(), b"SECOND_REASON_FOR_RELEASE"],
    );
}

// -------------------------------------------------------------------------------------------------
// Test 6: Disjoint HoldRow takes (0 vs 1), Some(0) vs None spend, and Intent/Outcome 3-receipt chain
// -------------------------------------------------------------------------------------------------

#[test]
fn test_6_disjoint_hold_takes_zero_vs_none_spend_and_intent_outcome_chain() {
    let mut tv = TestVault::open(Start::NoRootYet, StoreAt::InMemory);
    let pl = world("money-world");
    let machines = tv.gate.folded.machine.clone();
    let here = ThisMachine {
        machine: MachineId(tv.gate.machine),
        machines: &machines,
    };
    let unit = Unit::new(UnitClass::Credit, Name::new("test.tokens"));
    let spec = LineSpec {
        payer: tv.owner.0,
        unit: unit.clone(),
        place: pl,
        issuer: Some(MachineId(tv.gate.machine)),
    };
    let (line_id, b_open) =
        core_line::open_line(&tv.gate.store.snapshot(), &here, &spec, tv.owner.0)
            .expect("open line");
    let _ = tv.commit_batch("open-line", Name::new("line.open"), pl, b_open);

    // 1. Hold take 0 on act_id -> Held -> GivenBack (settled_spend = None).
    let act_id = tid("shared-paid-act");
    let req0 = HoldRequest {
        line: line_id,
        amount: 500,
        unit: unit.clone(),
        held_for: HeldFor::Act(act_id),
    };
    let HoldAnswer::Held {
        hold: hold_summary0,
        batch: b_h0,
    } = core_line::hold(&tv.gate.store.snapshot(), &here, &req0, Cap::Uncapped, None)
        .expect("hold take 0")
    else {
        panic!("expected Held");
    };
    let hold_id = hold_summary0.hold;
    let r_h0 = tv.commit_batch("hold0", Name::new("line.hold"), pl, b_h0);
    let m_h0 = tv.measure(&r_h0.id).unwrap();
    let s_h0 = m_h0.settlement.as_ref().expect("hold0 settlement");
    assert_eq!(s_h0.hold, hold_id);
    assert_eq!(s_h0.take, 0);
    assert_eq!(s_h0.stage, SettlementStage::Held);
    assert_eq!(s_h0.settled_spend, None);

    let b_gb0 = core_line::give_back(
        &tv.gate.store.snapshot(),
        &here,
        &hold_id,
        NotHappened::RefusedBeforeSent,
    )
    .expect("give_back take 0");
    let r_gb0 = tv.commit_batch("gb0", Name::new("line.give_back"), pl, b_gb0);
    let m_gb0 = tv.measure(&r_gb0.id).unwrap();
    let s_gb0 = m_gb0.settlement.as_ref().expect("gb0 settlement");
    assert_eq!(s_gb0.hold, hold_id);
    assert_eq!(s_gb0.take, 0);
    assert_eq!(s_gb0.stage, SettlementStage::GivenBack);
    assert_eq!(s_gb0.settled_spend, None);
    assert_eq!(m_gb0.call_measure.as_ref().unwrap().spent, None);
    assert_eq!(s_gb0.hold_receipt, Some(r_h0.id));

    // 2. Hold take 1 on the SAME HoldId (same HeldFor::Act) -> Held -> Settle(350) (disjoint from take 0!).
    let req1 = HoldRequest {
        line: line_id,
        amount: 600,
        unit: unit.clone(),
        held_for: HeldFor::Act(act_id),
    };
    let HoldAnswer::Held {
        hold: hold_summary1,
        batch: b_h1,
    } = core_line::hold(&tv.gate.store.snapshot(), &here, &req1, Cap::Uncapped, None)
        .expect("hold take 1")
    else {
        panic!("expected Held take 1");
    };
    assert_eq!(hold_summary1.hold, hold_id, "same HoldId reused at take 1");
    let r_h1 = tv.commit_batch("hold1", Name::new("line.hold"), pl, b_h1);
    let m_h1 = tv.measure(&r_h1.id).unwrap();
    assert_eq!(m_h1.settlement.as_ref().unwrap().take, 1);

    let b_settle1 =
        core_line::settle(&tv.gate.store.snapshot(), &here, &hold_id, Some(350)).expect("settle 1");
    let r_s1 = tv.commit_batch("settle1", Name::new("line.settle"), pl, b_settle1);
    let m_s1 = tv.measure(&r_s1.id).unwrap();
    let s_s1 = m_s1.settlement.as_ref().expect("settle1 settlement");
    assert_eq!(s_s1.hold, hold_id);
    assert_eq!(s_s1.take, 1);
    assert_eq!(s_s1.stage, SettlementStage::Spent);
    assert_eq!(s_s1.settled_spend, Some(350));
    assert_eq!(m_s1.call_measure.as_ref().unwrap().spent, Some(350));
    assert_eq!(
        s_s1.hold_receipt,
        Some(r_h1.id),
        "take 1 settlement must bind to take 1's hold receipt, disjoint from take 0"
    );

    // 3. Separate zero-charge Spent hold: Some(0) MUST remain distinct from GivenBack's None!
    let req_zero = HoldRequest {
        line: line_id,
        amount: 100,
        unit,
        held_for: HeldFor::Act(tid("zero-charge-act")),
    };
    let HoldAnswer::Held {
        hold: hold_zero_sum,
        batch: b_hz,
    } = core_line::hold(
        &tv.gate.store.snapshot(),
        &here,
        &req_zero,
        Cap::Uncapped,
        None,
    )
    .unwrap()
    else {
        panic!("expected Held zero");
    };
    let hold_zero = hold_zero_sum.hold;
    let _ = tv.commit_batch("hold-zero", Name::new("line.hold"), pl, b_hz);
    let b_sz =
        core_line::settle(&tv.gate.store.snapshot(), &here, &hold_zero, Some(0)).expect("settle 0");
    let r_sz = tv.commit_batch("settle-zero", Name::new("line.settle"), pl, b_sz);
    let m_sz = tv.measure(&r_sz.id).unwrap();
    assert_eq!(
        m_sz.settlement.as_ref().unwrap().stage,
        SettlementStage::Spent
    );
    assert_eq!(m_sz.settlement.as_ref().unwrap().settled_spend, Some(0));
    assert_eq!(m_sz.call_measure.as_ref().unwrap().spent, Some(0));

    // 4. IntentWritten -> OutcomeRecorded -> Origin::Outcome 3-receipt chain with Start/Finish join!
    let loc_out = tid("outside-loc-1");
    let (_, rec_intent) = tv.owner_done(
        VERB_RUN_START_OUT,
        &StartOutArgs {
            locator: loc_out,
            task: Some(tid("out-task")),
            request_digest: tid("out-req"),
            requirement_digest: tid("out-check"),
        },
        pl,
    );
    assert_eq!(rec_intent.end, ReceiptEnd::IntentWritten);
    let m_intent = tv.measure(&rec_intent.id).expect("IntentWritten measured");
    assert_eq!(
        m_intent.call_measure.as_ref().unwrap().outcome,
        CallOutcome::IntentWritten
    );
    assert!(matches!(
        m_intent.producer_facts.as_slice(),
        [ProducerMeasure::Start { locator, .. }] if *locator == loc_out
    ));

    // Tick 1: sends request through EchoWire -> OutcomeRecorded.
    let t1 = tv.next_time();
    let rep1 = tv.gate.tick(t1, TickBudget::default());
    assert!(rep1.refused.is_empty(), "{:?}", rep1.refused);
    assert_eq!(tv.wire.sends.lock().unwrap().len(), 1);

    // Tick 2 & 3: delivers outcome -> Origin::Outcome (`stub_runner.on_outcome`, Applied).
    for _ in 0..3 {
        let tn = tv.next_time();
        let rep = tv.gate.tick(tn, TickBudget::default());
        assert!(rep.refused.is_empty(), "{:?}", rep.refused);
    }

    let snap = tv.gate.store.snapshot();
    let all_measures: Vec<RunMeasure> = snap
        .scan(&TABLE_RUN_MEASURE, &[])
        .into_iter()
        .filter_map(|(_, r)| r.read::<RunMeasure>())
        .collect();
    let m_recorded = all_measures
        .iter()
        .find(|m| m.end == ReceiptEnd::OutcomeRecorded && m.call == rec_intent.call)
        .expect("OutcomeRecorded measured");
    assert!(m_recorded.supporting_receipts.contains(&rec_intent.id));
    let m_outcome = all_measures
        .iter()
        .find(|m| m.verb == VERB_RUN_OUTCOME && m.end == ReceiptEnd::Applied)
        .expect("Origin::Outcome measured");
    assert!(m_outcome.supporting_receipts.contains(&rec_intent.id));
    assert!(m_outcome.supporting_receipts.contains(&m_recorded.receipt));
    assert!(m_outcome.settlement.is_none());
    assert!(matches!(
        m_outcome.producer_facts.as_slice(),
        [ProducerMeasure::Finish {
            locator,
            start_receipt,
            check_outcome: CheckOutcome::Passed,
            ..
        }] if *locator == loc_out && *start_receipt == Some(rec_intent.id)
    ));
}

// -------------------------------------------------------------------------------------------------
// Test 7: Nested deps + immediate invalidation & sweep on erase, redaction, and required-source loss
// -------------------------------------------------------------------------------------------------

#[test]
fn test_7_nested_deps_and_immediate_invalidation_and_sweep_on_erase_redaction_and_source_loss() {
    let mut tv = TestVault::open(Start::NoRootYet, StoreAt::InMemory);
    let pl = world("inval-world");

    // 1. Nested outer -> inner read + write captures served/changed/outer witnesses.
    let (rec_erase_key, _) = tv.put_record(pl, "SECRET_TO_ERASE_COMPLETELY", "erase-src");
    let task_erased = tid("task-depends-on-erased");
    let (_, rec_outer) = tv.owner_done(
        VERB_OUTER_CALL,
        &OuterCallArgs {
            read_record: rec_erase_key.clone(),
            task_args: PutTaskArgs {
                task: task_erased,
                attempt: None,
                result: Some(tid("res-erased")),
                use_entity: false,
                record_to_read: Some(rec_erase_key.clone()),
                secret_prose: "INNER_TASK_TEXT".into(),
            },
        },
        pl,
    );
    let m_outer = tv.measure(&rec_outer.id).expect("outer measured");
    assert!(
        m_outer
            .dependencies
            .iter()
            .any(|d| d.key == rec_erase_key
                && matches!(d.role, DepRole::Served | DepRole::InnerRead)),
        "outer measure must record inner served dependency"
    );

    // 2. ERASE: immediately invalidates outer measure AND pending TaskStandingEntry BEFORE reuse!
    tv.owner_confirmed(memory::ERASE, &rec_erase_key, pl, 1);
    assert!(
        tv.measure(&rec_outer.id).is_none(),
        "erased dependency must invalidate measure immediately before tick"
    );
    // Start referencing task_erased right after erase MUST NOT reuse the stale standing Done!
    let (_, rec_start_after_erase) = tv.owner_done(
        VERB_RUN_START,
        &StartArgs {
            locator: tid("loc-after-erase"),
            task: Some(task_erased),
            request_digest: tid("req-after-erase"),
            requirement_digests: vec![],
            generic_plan: None,
            secret_note: "NOTE".into(),
        },
        pl,
    );
    assert!(matches!(
        tv.measure(&rec_start_after_erase.id)
            .unwrap()
            .producer_facts
            .as_slice(),
        [ProducerMeasure::Start {
            standing_done: None,
            ..
        }]
    ));
    let t = tv.next_time();
    let rep = tv.gate.tick(t, TickBudget::default());
    assert!(rep.refused.is_empty(), "{:?}", rep.refused);
    assert!(tv.measure(&rec_outer.id).is_none());

    // 3. REDACTION: measured read of a record -> redact -> WORK_REDACTION_SWEEP owed + immediate invalidation + sweep!
    let (rec_redact_key, _) = tv.put_record(pl, "SECRET_WORD_TO_REDACT", "redact-src");
    let (_, rec_read_before_redact) = tv.kept_read(VERB_TASK_READ, &rec_redact_key, pl);
    assert!(tv.measure(&rec_read_before_redact.id).is_some());

    tv.owner_confirmed(
        memory::REDACT,
        &Redaction {
            key: rec_redact_key.clone(),
            text: "[redacted]".into(),
        },
        pl,
        1,
    );
    assert!(
        tv.measure(&rec_read_before_redact.id).is_none(),
        "redacted dependency must invalidate measure immediately"
    );
    // Verify WORK_REDACTION_SWEEP marker was owed so WAL compaction runs on tick.
    assert!(
        !tv.gate.store.markers(&WORK_REDACTION_SWEEP).is_empty(),
        "redaction of a row named by a RunMeasure must owe WORK_REDACTION_SWEEP for WAL compaction"
    );
    let t2 = tv.next_time();
    let rep2 = tv.gate.tick(t2, TickBudget::default());
    assert!(rep2.refused.is_empty(), "{:?}", rep2.refused);
    assert!(tv.measure(&rec_read_before_redact.id).is_none());

    // 4. LOSS OF REQUIRED SOURCE (Op::Delete of producer source row): immediately sweeps measure + TaskStandingEntry!
    let task_del = tid("task-to-delete-source");
    let (_, rec_task_del) = tv.owner_done(
        VERB_TASK_PUT,
        &PutTaskArgs {
            task: task_del,
            attempt: None,
            result: Some(tid("res-before-del")),
            use_entity: false,
            record_to_read: None,
            secret_prose: "WILL_BE_DELETED".into(),
        },
        pl,
    );
    assert!(tv.measure(&rec_task_del.id).is_some());
    let _ = tv.owner_done(VERB_TASK_DELETE, &task_del, pl);
    assert!(
        tv.measure(&rec_task_del.id).is_none(),
        "deleting required producer source row must immediately invalidate its measure"
    );
    let (_, rec_start_after_del) = tv.owner_done(
        VERB_RUN_START,
        &StartArgs {
            locator: tid("loc-after-del"),
            task: Some(task_del),
            request_digest: tid("req-after-del"),
            requirement_digests: vec![],
            generic_plan: None,
            secret_note: "NOTE2".into(),
        },
        pl,
    );
    assert!(matches!(
        tv.measure(&rec_start_after_del.id)
            .unwrap()
            .producer_facts
            .as_slice(),
        [ProducerMeasure::Start {
            standing_done: None,
            ..
        }]
    ));

    assert_no_raw_bytes_in_measures(
        &tv.gate,
        &[
            b"SECRET_TO_ERASE_COMPLETELY",
            b"SECRET_WORD_TO_REDACT",
            b"WILL_BE_DELETED",
        ],
    );
}

// -------------------------------------------------------------------------------------------------
// Test 8: Two-machine sync locality, fail-closed arrivals, arrived erase sweeps B, zero raw text
// -------------------------------------------------------------------------------------------------

#[derive(Serialize)]
struct ShowLinkArgs {
    reach: Reach,
    answer: Option<LinkAnswer>,
    temporary: Option<core_machine::TemporaryUse>,
}

#[test]
fn test_8_two_machine_sync_locality_fail_closed_arrivals_arrived_erase_and_zero_raw_text() {
    let mut a = TestVault::open(Start::OwnersKey, StoreAt::InMemory);
    let decls = vec![
        decl_tasks(),
        decl_runner(),
        decl_evil(),
        decl_planner(),
        decl_outer(),
    ];
    let bodies: Vec<Arc<dyn CompiledBody + Send + Sync>> = vec![
        Arc::new(TasksBody(decls[0].pin())),
        Arc::new(RunnerBody(decls[1].pin())),
        Arc::new(EvilBody(decls[2].pin())),
        Arc::new(PlannerBody(decls[3].pin())),
        Arc::new(OuterBody(decls[4].pin())),
    ];
    let mut b = Gate::open(OpenArgs {
        store: StoreAt::InMemory,
        keystore: Keystore::in_memory(),
        compiled: decls,
        bodies,
        ports: Ports::default(),
        start: Start::Joining,
        first_person: String::new(),
        times: at(1_500),
    })
    .expect("peer B opens");

    // Pair machine B on machine A.
    let (raw_offer, _) = a.owner_done(
        Name::new("machine.show_link"),
        &ShowLinkArgs {
            reach: Reach::Vault,
            answer: Some(LinkAnswer {
                owner: a.owner,
                class: MachineClass::Yours,
            }),
            temporary: None,
        },
        vault_place(),
    );
    let offer: ChallengeBoundPin = postcard::from_bytes(&raw_offer).unwrap();
    let t_pair = a.next_time();
    let reply = b.answer_pairing(&offer, t_pair).expect("B answers pairing");
    let (raw_mid, _) = a.owner_done(Name::new("machine.redeem"), &reply, vault_place());
    let peer_mid: MachineId = postcard::from_bytes(&raw_mid).unwrap();
    a.set_peer_full_copy(peer_mid);

    // Machine A creates a record and an agent reads it there (creating local RunMeasure rows on A).
    let pl = world("sync-world");
    let (rec_key, rec_put_a) = a.put_record(pl, "TOP_SECRET_SYNCED_RECORD", "sync-rec");
    let (_, rec_read_a) = a.kept_read(VERB_TASK_READ, &rec_key, pl);
    assert!(a.measure(&rec_put_a.id).is_some());
    assert!(a.measure(&rec_read_a.id).is_some());

    // Record B's local measure/index count before sync (from B's own answer_pairing commit).
    let b_measures_before = b.store.snapshot().scan(&TABLE_RUN_MEASURE, &[]).len();
    let b_index_before = b.store.snapshot().scan(&TABLE_RUN_MEASURE_INDEX, &[]).len();

    // Sync A <-> B.
    let t_sync1 = a.next_time();
    let ex1 = exchange_until_quiet(&mut a.gate, &mut b, t_sync1, 8);
    assert!(ex1.quiet, "initial sync comes to rest");

    // 1. Measures stay strictly on one machine: B receives ZERO RunMeasure / index rows from A!
    assert_eq!(
        b.store.snapshot().scan(&TABLE_RUN_MEASURE, &[]).len(),
        b_measures_before,
        "TABLE_RUN_MEASURE must not replicate across machines"
    );
    assert_eq!(
        b.store.snapshot().scan(&TABLE_RUN_MEASURE_INDEX, &[]).len(),
        b_index_before,
        "TABLE_RUN_MEASURE_INDEX must not replicate across machines"
    );

    // 2. Fail-closed on arrived receipts: A's receipt heads and B's arrival receipts return None on B!
    assert!(
        b.measure_for_receipt(&rec_put_a.id).is_none(),
        "peer receipt head without local measure must return None"
    );
    assert!(
        b.measure_for_receipt(&rec_read_a.id).is_none(),
        "peer read receipt without local measure must return None"
    );
    for (raw_id, _) in b.store.snapshot().scan(&TABLE_RECEIPT_OF_ARRIVAL, &[]) {
        if let Some(id) = Id::from_stored(&raw_id) {
            assert!(
                b.measure_for_receipt(&ReceiptId(id)).is_none(),
                "unverified arrival receipt must return None"
            );
        }
    }

    // 3. Machine B does a local read (creating a local measure on B depending on rec_key).
    // Invite a device key on A, sync to B, and read on B as that device!
    let agent = a.invite_agent("Peer Reader");
    a.grant(
        Holder::person(agent.id),
        &[core_decls::grant::powers::READ, VERB_TASK_READ],
        Reach::Vault,
    );
    let t_sync2 = a.next_time();
    assert!(exchange_until_quiet(&mut a.gate, &mut b, t_sync2, 8).quiet);

    // A day after the Grant was given: the read stamps its last use anew, so its receipt is kept and measured.
    a.clock += DAY_MS;
    let t_read_b = a.next_time();
    let call_b = CallId::of(&[b"read-on-b"]);
    let presented_b = agent.proof(&b, call_b, t_read_b);
    let rec_read_b = match b.call(
        CallReq {
            call: call_b,
            verb: VERB_TASK_READ,
            input: frame(&rec_key),
            presented: presented_b,
            for_whom: None,
            place: pl,
        },
        t_read_b,
    ) {
        CallAnswer::Done { receipt, .. } => receipt,
        other => panic!("read on B expected Done, got {other:?}"),
    };
    assert!(
        b.measure_for_receipt(&rec_read_b.id).is_some(),
        "local read on B has its own local RunMeasure"
    );

    // 4. Machine A erases rec_key -> sync A -> B -> arrived erase immediately sweeps B's local measure!
    match a.owner_call(memory::ERASE, &rec_key, pl) {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { .. } => {
            let asks = a.open_asks();
            let ask = asks
                .iter()
                .rev()
                .find(|ak| ak.opening.is_none())
                .expect("erase ask");
            let proof = if a.owner_key.is_some() {
                ProofKind::HolderKey
            } else {
                ProofKind::ConfirmByHand
            };
            a.owner_done(
                ANSWER,
                &AnswerArgs {
                    ask: ask.ask,
                    reply: Reply::ApproveOnce,
                    proof,
                    effect: ask.effect,
                },
                vault_place(),
            );
            let t_er = a.next_time();
            let _ = a.gate.tick(t_er, TickBudget { max_steps: 256 });
        }
        other => panic!("erase expected Done or Held, got {other:?}"),
    }
    let t_sync3 = a.next_time();
    assert!(exchange_until_quiet(&mut a.gate, &mut b, t_sync3, 8).quiet);
    assert!(
        b.measure_for_receipt(&rec_read_b.id).is_none(),
        "arrived erase from A must immediately invalidate and sweep B's local measure"
    );

    // Zero raw secret text on either machine's measure tables.
    assert_no_raw_bytes_in_measures(&a.gate, &[b"TOP_SECRET_SYNCED_RECORD"]);
    assert_no_raw_bytes_in_measures(&b, &[b"TOP_SECRET_SYNCED_RECORD"]);
}

// -------------------------------------------------------------------------------------------------
// Test 9: Read-modify-write producer acts record post-write versions across measures, index entries,
//         and reverse SourceDepEntry rows; pre-Judged refused read records CallKind::Read
// -------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum DepTargetMirror {
    Measure(ReceiptId),
    Index(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct SourceDepEntryMirror {
    source: RowKey,
    target: DepTargetMirror,
    version: Id,
    required_live: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TaskStandingEntryMirror {
    place: Place,
    task: Id,
    owner_pack: Name,
    receipt: ReceiptId,
    at: Moment,
    attempt: Option<AttemptRef>,
    closing_result: Option<Id>,
    sources: Vec<SourceWitness>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StartBindingEntryMirror {
    place: Place,
    producer: ProducerWitness,
    locator: Id,
    attempt: AttemptRef,
    start_receipt: ReceiptId,
    start_at: Moment,
    task: Option<Id>,
    plan: Option<Id>,
    request_digest: Option<Id>,
    requirement_digests: Vec<Id>,
    try_binding: Option<TryBinding>,
    sources: Vec<SourceWitness>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct PlanBindingEntryMirror {
    place: Place,
    task: Id,
    owner_pack: Name,
    plan: Id,
    team: TeamBinding,
    team_conflict: bool,
    expected_spend: Option<ExpectedSpend>,
    receipt: ReceiptId,
    sources: Vec<SourceWitness>,
}

fn assert_witness_post_version(
    label: &str,
    witnesses: &[SourceWitness],
    key: &RowKey,
    post_ver: Id,
    stale_ver: Id,
) {
    let found: Vec<&SourceWitness> = witnesses.iter().filter(|w| w.key == *key).collect();
    assert_eq!(
        found.len(),
        1,
        "{label}: expected exactly one witness for {key:?}, got {found:?}"
    );
    assert_eq!(
        found[0].version, post_ver,
        "{label}: witness must record post-write version, not stale pre-commit version"
    );
    assert_ne!(
        found[0].version, stale_ver,
        "{label}: witness must not hold stale pre-commit version"
    );
    assert_eq!(found[0].role, DepRole::ProducerSource);
    assert!(found[0].required_live);
}

fn assert_dep_entry_version(
    snap: &dyn View,
    label: &str,
    source: &RowKey,
    target: DepTargetMirror,
    post_ver: Id,
    stale_ver: Id,
) {
    let mut matched = 0usize;
    for (_, row) in snap.scan(&TABLE_RUN_MEASURE_INDEX, &[b'd']) {
        let Some(entry) = row.read::<SourceDepEntryMirror>() else {
            continue;
        };
        if entry.source == *source && entry.target == target {
            matched += 1;
            assert_eq!(
                entry.version, post_ver,
                "{label}: SourceDepEntry must record post-write version"
            );
            assert_ne!(
                entry.version, stale_ver,
                "{label}: SourceDepEntry must not record stale pre-commit version"
            );
            assert!(entry.required_live);
        }
    }
    assert_eq!(
        matched, 1,
        "{label}: expected exactly one SourceDepEntry for source={source:?}, target={target:?}"
    );
}

#[test]
fn test_9_rmw_producer_acts_record_post_write_versions_and_refused_reads_keep_call_kind_read() {
    let mut tv = TestVault::open(Start::NoRootYet, StoreAt::InMemory);
    let pl = world("rmw-world");

    // 1. Task producer RMW (`view.get` + `Batch::put` on its own row).
    let task_id = tid("rmw-task");
    let task_key = task_row_key(task_id);
    let (_, _) = tv.owner_done(
        VERB_TASK_PUT,
        &PutTaskArgs {
            task: task_id,
            attempt: None,
            result: None,
            use_entity: false,
            record_to_read: None,
            secret_prose: "TASK_V1".into(),
        },
        pl,
    );
    let task_v1 = tv.gate.store.snapshot().get(&task_key).unwrap().version();

    let (_, rec_task_v2) = tv.owner_done(
        VERB_TASK_PUT,
        &PutTaskArgs {
            task: task_id,
            attempt: None,
            result: Some(tid("rmw-task-res")),
            use_entity: false,
            record_to_read: Some(task_key.clone()),
            secret_prose: "TASK_V2".into(),
        },
        pl,
    );
    let snap = tv.gate.store.snapshot();
    let task_v2 = snap.get(&task_key).unwrap().version();
    assert_ne!(task_v2, task_v1);

    let m_task = tv.measure(&rec_task_v2.id).expect("task v2 measured");
    assert_witness_post_version(
        "task RunMeasure.dependencies",
        &m_task.dependencies,
        &task_key,
        task_v2,
        task_v1,
    );
    match m_task.producer_facts.as_slice() {
        [ProducerMeasure::Task { sources, .. }] => {
            assert_witness_post_version(
                "ProducerMeasure::Task.sources",
                sources,
                &task_key,
                task_v2,
                task_v1,
            );
        }
        other => panic!("expected single Task producer fact, got {other:?}"),
    }
    let (tk_bytes, standing) = snap
        .scan(&TABLE_RUN_MEASURE_INDEX, &[b't'])
        .into_iter()
        .find_map(|(k, row)| {
            let entry = row.read::<TaskStandingEntryMirror>()?;
            (entry.place == pl && entry.task == task_id).then_some((k, entry))
        })
        .expect("TaskStandingEntry present");
    assert_witness_post_version(
        "TaskStandingEntry.sources",
        &standing.sources,
        &task_key,
        task_v2,
        task_v1,
    );
    assert_dep_entry_version(
        &snap,
        "task measure dep",
        &task_key,
        DepTargetMirror::Measure(rec_task_v2.id),
        task_v2,
        task_v1,
    );
    assert_dep_entry_version(
        &snap,
        "task standing index dep",
        &task_key,
        DepTargetMirror::Index(tk_bytes),
        task_v2,
        task_v1,
    );

    // 2. Start producer RMW (`view.get` + `Batch::put` on its own run row).
    let loc_id = tid("rmw-locator");
    let run_key = run_row_key(loc_id);
    let (_, _) = tv.owner_done(
        VERB_RUN_START,
        &StartArgs {
            locator: loc_id,
            task: Some(task_id),
            request_digest: tid("rmw-req-1"),
            requirement_digests: vec![tid("rmw-cond-1")],
            generic_plan: None,
            secret_note: "RUN_V1".into(),
        },
        pl,
    );
    let run_v1 = tv.gate.store.snapshot().get(&run_key).unwrap().version();

    let (_, rec_start_v2) = tv.owner_done(
        VERB_RUN_START,
        &StartArgs {
            locator: loc_id,
            task: Some(task_id),
            request_digest: tid("rmw-req-2"),
            requirement_digests: vec![tid("rmw-cond-2")],
            generic_plan: None,
            secret_note: "RUN_V2".into(),
        },
        pl,
    );
    let snap = tv.gate.store.snapshot();
    let run_v2 = snap.get(&run_key).unwrap().version();
    assert_ne!(run_v2, run_v1);

    let m_start = tv.measure(&rec_start_v2.id).expect("start v2 measured");
    assert_witness_post_version(
        "start RunMeasure.dependencies",
        &m_start.dependencies,
        &run_key,
        run_v2,
        run_v1,
    );
    match m_start.producer_facts.as_slice() {
        [ProducerMeasure::Start { sources, .. }] => {
            assert_witness_post_version(
                "ProducerMeasure::Start.sources",
                sources,
                &run_key,
                run_v2,
                run_v1,
            );
        }
        other => panic!("expected single Start producer fact, got {other:?}"),
    }
    let (sk_bytes, start_entry) = snap
        .scan(&TABLE_RUN_MEASURE_INDEX, &[b's'])
        .into_iter()
        .find_map(|(k, row)| {
            let entry = row.read::<StartBindingEntryMirror>()?;
            (entry.place == pl && entry.locator == loc_id).then_some((k, entry))
        })
        .expect("StartBindingEntry present");
    assert_witness_post_version(
        "StartBindingEntry.sources",
        &start_entry.sources,
        &run_key,
        run_v2,
        run_v1,
    );
    assert_dep_entry_version(
        &snap,
        "start measure dep",
        &run_key,
        DepTargetMirror::Measure(rec_start_v2.id),
        run_v2,
        run_v1,
    );
    assert_dep_entry_version(
        &snap,
        "start binding index dep",
        &run_key,
        DepTargetMirror::Index(sk_bytes),
        run_v2,
        run_v1,
    );

    // 3. Finish producer RMW (`view.get` + `Batch::put` on `run_key` while joining StartBindingEntry).
    let (_, rec_finish) = tv.owner_done(
        VERB_RUN_FINISH,
        &FinishArgs {
            locator: loc_id,
            task: Some(task_id),
            action_digest: Some(tid("rmw-act")),
            result_digest: Some(tid("rmw-out")),
            failure_digest: None,
            mode: 8,
            bogus_spent: None,
        },
        pl,
    );
    let snap = tv.gate.store.snapshot();
    let run_v3 = snap.get(&run_key).unwrap().version();
    assert_ne!(run_v3, run_v2);

    let m_finish = tv.measure(&rec_finish.id).expect("finish measured");
    assert_witness_post_version(
        "finish RunMeasure.dependencies",
        &m_finish.dependencies,
        &run_key,
        run_v3,
        run_v2,
    );
    match m_finish.producer_facts.as_slice() {
        [ProducerMeasure::Finish { sources, .. }] => {
            assert_witness_post_version(
                "ProducerMeasure::Finish.sources",
                sources,
                &run_key,
                run_v3,
                run_v2,
            );
        }
        other => panic!("expected single Finish producer fact, got {other:?}"),
    }
    assert_dep_entry_version(
        &snap,
        "finish measure dep",
        &run_key,
        DepTargetMirror::Measure(rec_finish.id),
        run_v3,
        run_v2,
    );

    // 4. Plan producer RMW (`view.get` + `Batch::put` on its own plan/launch row).
    let plan_id = tid("rmw-plan");
    let plan_task_id = tid("rmw-plan-task");
    let plan_key = RowKey::by_id(KIND_LAUNCH_ROW, plan_id);
    let (_, _) = tv.owner_done(
        VERB_PLAN_EMIT,
        &PlanEmitArgs {
            plan: plan_id,
            task: Some(plan_task_id),
            team: None,
            expected_spend: Some(500),
            positive_solo: false,
            pattern: None,
            members: vec![],
            unit: Some("tokens".into()),
            launched_children: vec![],
        },
        pl,
    );
    let plan_v1 = tv.gate.store.snapshot().get(&plan_key).unwrap().version();

    let (_, rec_plan_v2) = tv.owner_done(
        VERB_PLAN_EMIT,
        &PlanEmitArgs {
            plan: plan_id,
            task: Some(plan_task_id),
            team: None,
            expected_spend: Some(900),
            positive_solo: false,
            pattern: None,
            members: vec![],
            unit: Some("credits".into()),
            launched_children: vec![],
        },
        pl,
    );
    let snap = tv.gate.store.snapshot();
    let plan_v2 = snap.get(&plan_key).unwrap().version();
    assert_ne!(plan_v2, plan_v1);

    let m_plan = tv.measure(&rec_plan_v2.id).expect("plan v2 measured");
    assert_witness_post_version(
        "plan RunMeasure.dependencies",
        &m_plan.dependencies,
        &plan_key,
        plan_v2,
        plan_v1,
    );
    match m_plan.producer_facts.as_slice() {
        [ProducerMeasure::Plan { sources, .. }] => {
            assert_witness_post_version(
                "ProducerMeasure::Plan.sources",
                sources,
                &plan_key,
                plan_v2,
                plan_v1,
            );
        }
        other => panic!("expected single Plan producer fact, got {other:?}"),
    }
    let (pk_bytes, plan_entry) = snap
        .scan(&TABLE_RUN_MEASURE_INDEX, &[b'p'])
        .into_iter()
        .find_map(|(k, row)| {
            let entry = row.read::<PlanBindingEntryMirror>()?;
            (entry.place == pl && entry.task == plan_task_id).then_some((k, entry))
        })
        .expect("PlanBindingEntry present");
    assert_witness_post_version(
        "PlanBindingEntry.sources",
        &plan_entry.sources,
        &plan_key,
        plan_v2,
        plan_v1,
    );
    assert_dep_entry_version(
        &snap,
        "plan measure dep",
        &plan_key,
        DepTargetMirror::Measure(rec_plan_v2.id),
        plan_v2,
        plan_v1,
    );
    assert_dep_entry_version(
        &snap,
        "plan binding index dep",
        &plan_key,
        DepTargetMirror::Index(pk_bytes),
        plan_v2,
        plan_v1,
    );

    // 5. Unauthorized read verb refused before Judged MUST record CallKind::Read (never Work).
    let unauth = tv.invite_agent("No Read Grant");
    let rec_unauth_read = match tv.dev_call(&unauth, VERB_TASK_READ, &task_key, pl) {
        CallAnswer::Refused {
            receipt: Some(rec), ..
        } => rec,
        other => panic!("expected Refused with receipt for unauthorized read, got {other:?}"),
    };
    assert_eq!(rec_unauth_read.end, ReceiptEnd::Refused);
    let cm_unauth = tv
        .measure(&rec_unauth_read.id)
        .expect("unauthorized read measured")
        .call_measure
        .expect("call_measure present");
    assert_eq!(cm_unauth.outcome, CallOutcome::Refused);
    assert_eq!(cm_unauth.call_kind, CallKind::Read);
    assert!(cm_unauth.is_read);
}

// -------------------------------------------------------------------------------------------------
// Test 10: Erase cascade (`written_from`) and redaction sweep all prior measures/indexes atomically
//          and never re-record erased/redacted/mark/carry keys in `gate.run_measure*`
// -------------------------------------------------------------------------------------------------

#[test]
fn test_10_erase_and_redaction_sweep_erased_marks_and_derived_keys_without_rerecording() {
    let mut tv = TestVault::open(Start::NoRootYet, StoreAt::InMemory);
    let pl = world("erase-sweep-world");

    // 1. Write a source record and a derived record (`written_from: [src_key]`), then read and
    //    produce from the derived row so both `gate.run_measure` and `gate.run_measure_index`
    //    record both keys and `memory.lineage(derived_key)`.
    let (src_key, rec_src) = tv.put_record(pl, "SOURCE_RECORD_FOR_ERASE", "src-erase-10");
    let (derived_raw, rec_derived) = tv.owner_done(
        memory::PUT_RECORD,
        &PutRecordInput {
            kind: core_memory::shapes::KIND_RECORD,
            text: "DERIVED_RECORD_FOR_ERASE".into(),
            fields: BTreeMap::new(),
            source: Source::UserStated,
            level: level::PRIVATE,
            written_from: vec![src_key.clone()],
            origin: b"derived-erase-10".to_vec(),
            occurred: None,
        },
        pl,
    );
    let derived_key: RowKey = postcard::from_bytes(&derived_raw).expect("derived RowKey");
    let (_, rec_read_derived) = tv.kept_read(VERB_TASK_READ, &derived_key, pl);
    let task_id = tid("task-derived-erase-10");
    let (_, rec_task_derived) = tv.owner_done(
        VERB_TASK_PUT,
        &PutTaskArgs {
            task: task_id,
            attempt: None,
            result: Some(tid("res-derived-erase-10")),
            use_entity: false,
            record_to_read: Some(derived_key.clone()),
            secret_prose: "TASK_READ_DERIVED".into(),
        },
        pl,
    );
    assert!(tv.measure(&rec_src.id).is_some());
    assert!(tv.measure(&rec_derived.id).is_some());
    assert!(tv.measure(&rec_read_derived.id).is_some());
    assert!(tv.measure(&rec_task_derived.id).is_some());

    // 2. Erase `src_key` (cascades to `derived_key` via `written_from`): immediately before any
    //    sweep tick, every prior measure/index referencing either key is deleted and the erase
    //    commit itself writes neither key nor `memory.mark` / `memory.lineage` into measures.
    tv.owner_confirmed(memory::ERASE, &src_key, pl, 1);
    assert!(tv.measure(&rec_src.id).is_none(), "source measure swept");
    assert!(
        tv.measure(&rec_derived.id).is_none(),
        "derived put measure swept"
    );
    assert!(
        tv.measure(&rec_read_derived.id).is_none(),
        "derived read measure swept"
    );
    assert!(
        tv.measure(&rec_task_derived.id).is_none(),
        "derived task measure swept"
    );
    assert_no_raw_bytes_in_measures(&tv.gate, &[&src_key.key, &derived_key.key]);

    // 3. Run ticks through carry, sweep, and confirmation: none of those commits (`memory.mark`,
    //    `replica.erase_carry`, `replica.erase_confirmation`) may re-record erased key bytes.
    for _ in 0..6 {
        let t = tv.next_time();
        let rep = tv.gate.tick(t, TickBudget::default());
        assert!(rep.refused.is_empty(), "{:?}", rep.refused);
    }
    assert_no_raw_bytes_in_measures(&tv.gate, &[&src_key.key, &derived_key.key]);

    // 4. Redacting a record sweeps prior measures and never re-records the redacted target key or
    //    `memory.redaction_mark` in `gate.run_measure` / `gate.run_measure_index`.
    let (redact_key, rec_redact_put) = tv.put_record(pl, "REDACT_TARGET_BODY", "redact-target-10");
    let redact_reader = tv.invite_agent("Redact Reader 10");
    tv.grant(
        Holder::person(redact_reader.id),
        &[core_decls::grant::powers::READ, VERB_TASK_READ],
        Reach::Vault,
    );
    tv.clock += DAY_MS;
    let rec_redact_read = match tv.dev_call(&redact_reader, VERB_TASK_READ, &redact_key, pl) {
        CallAnswer::Done { receipt, .. } => receipt,
        other => panic!("redact read expected Done, got {other:?}"),
    };
    assert!(tv.measure(&rec_redact_put.id).is_some());
    assert!(tv.measure(&rec_redact_read.id).is_some());

    tv.owner_confirmed(
        memory::REDACT,
        &Redaction {
            key: redact_key.clone(),
            text: "[redacted]".into(),
        },
        pl,
        1,
    );
    assert!(
        tv.measure(&rec_redact_put.id).is_none(),
        "redacted put measure swept"
    );
    assert!(
        tv.measure(&rec_redact_read.id).is_none(),
        "redacted read measure swept"
    );
    assert_no_raw_bytes_in_measures(&tv.gate, &[&redact_key.key]);

    let t = tv.next_time();
    let rep = tv.gate.tick(t, TickBudget::default());
    assert!(rep.refused.is_empty(), "{:?}", rep.refused);
    assert_no_raw_bytes_in_measures(&tv.gate, &[&redact_key.key]);
}
