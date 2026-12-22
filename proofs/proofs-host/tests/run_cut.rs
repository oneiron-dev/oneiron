//! End-to-end base-host proofs for narrowed agent runs (`gate-cut-follows-agent-work`).
//!
//! Exercises `core_pack_api::carry::RunCut` through fresh rooted base-host vaults (`proofs-host`),
//! real pack install/Grant/door/commit/tick/reopen, explicit fixture time, and local enrolled
//! device keys — never injecting origins, run records, or judged state.

use core_gate::core_body::part_a::project as project_verbs;
use core_gate::core_body::part_b::{
    grant as grant_verbs, machine as machine_verbs, people as people_verbs,
};
use core_gate::types::{CallAnswer, CallId, CallReq, Receipt, ReceiptEnd};
use core_grant::Reach;
use core_machine::MachineId;
use core_machine::acts::AgentNamed;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::body::{AgentRun, EnqueueWork, NextMove, WorkTry};
use core_pack_api::carry::{CarryDecl, CarryLive, Narrowing, RunCut};
use core_pack_api::decls::grant::{Holder, powers, roles};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, ArmMove, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, PlaceFrom, PortAnswer,
    PortCall, PortDecl, PortOperation, Undo, VerbDecl, VerbPattern, Version, WorkDecl,
};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, PersonKind, Presented};
use core_project::{ProjectId, Revision, SignedRevision};
use core_secret::{KeyHandle, Keystore};
use proofs_host::{Build, Vault, done};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

const BRIDGE_PACK: Name = Name::new("cutbridge");
const BRIDGE_START: Name = Name::new("cutbridge.start");
const BRIDGE_HELD_START: Name = Name::new("cutbridge.held_start");
const BRIDGE_LOOKALIKE: Name = Name::new("cutbridge.lookalike");
const BRIDGE_STEP: Name = Name::new("cutbridge.step");
const BRIDGE_EFF: Name = Name::new("cutbridge.work");
const BRIDGE_NOTE_KIND: Name = Name::new("cutbridge.note");
const BRIDGE_NOTE_TABLE: Name = Name::new("cutbridge.note");

const TARGET_PACK: Name = Name::new("cuttarget");
const TARGET_ITEM_KIND: Name = Name::new("cuttarget.item");
const TARGET_ITEM_TABLE: Name = Name::new("cuttarget.item");
const TARGET_WRITE_OK: Name = Name::new("cuttarget.write_ok");
const TARGET_WRITE_BLOCKED: Name = Name::new("cuttarget.write_blocked");
const TARGET_WRITE_NO_GRANT: Name = Name::new("cuttarget.write_no_grant");
const TARGET_READ_ITEMS: Name = Name::new("cuttarget.read_items");
const TARGET_NESTED_OK: Name = Name::new("cuttarget.nested_ok");
const TARGET_NESTED_BLOCKED: Name = Name::new("cuttarget.nested_blocked");
const TARGET_CHILD_WORK: Name = Name::new("cuttarget.child_work");
const TARGET_ARM_JOB: Name = Name::new("cuttarget.arm_job");
const TARGET_PORT: Name = Name::new("cuttarget.port");
const TARGET_PORT_OP: Name = Name::new("cuttarget.port.op");
const TARGET_EFF: Name = Name::new("cuttarget.write");

const FILLER_PACK: Name = Name::new("cutfiller");
const FILLER_FILL: Name = Name::new("cutfiller.do_fill");
const FILLER_EFF: Name = Name::new("cutfiller.fill");

const GATE_RUN_NARROWED: Name = Name::new("gate.run_narrowed");
const GATE_CARRY_TARGET_REFUSED: Name = Name::new("gate.carry_target_refused");
const GATE_CARRY_ANSWER_NOT_KEPT: Name = Name::new("gate.carry_answer_not_kept");
const GATE_TARGET_REFUSED_WHY: &str =
    "the target refused the forward; its word stands on the caller's receipt";
const GATE_RUN_NARROWED_WHY: &str = "this act is outside the narrowed run";
const GRANT_MISSING_POWER: Name = Name::new("grant.missing_power");

fn world_id(label: &str) -> Id {
    Id::of(
        Purpose::new("test.proofs_host.run_cut.world"),
        &[label.as_bytes()],
    )
}

fn item_key(tag: &str) -> RowKey {
    RowKey::new(TARGET_ITEM_TABLE, tag.as_bytes().to_vec())
}

fn bridge_note_key(tag: &str) -> RowKey {
    RowKey::new(BRIDGE_NOTE_TABLE, tag.as_bytes().to_vec())
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct StepPlan {
    tag: String,
    try_again_first: bool,
    verb: String,
    args: Vec<u8>,
    place: Option<Place>,
    narrow_place: Option<Place>,
    enqueue_key: String,
    #[serde(default)]
    second_forward: bool,
    #[serde(default)]
    write_note_after_forward: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct WriteArgs {
    key: String,
    value: String,
    /// Optional explicit place stamped on the written Draft (to test overwrite-old-row checks).
    draft_place: Option<Place>,
    call_nested_ok: bool,
    call_nested_blocked: bool,
    call_fill: bool,
    enqueue_child: Option<String>,
    try_arm_job: bool,
    #[serde(default)]
    refuse_run_narrowed: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct ItemRow {
    tag: String,
    value: String,
}

#[derive(Clone, Debug, Default)]
struct Log {
    step_agent_runs: Vec<(String, u32, Option<AgentRun>)>,
    target_agent_runs: Vec<(String, Option<AgentRun>)>,
    filler_agent_runs: Vec<Option<AgentRun>>,
    child_agent_runs: Vec<(String, Option<AgentRun>)>,
    child_seen_items: Vec<(String, Vec<String>)>,
    child_nested_blocked_word: Vec<(String, Option<String>)>,
    forward_answers: BTreeMap<String, Result<Vec<u8>, (String, String)>>,
    second_forward_answers: BTreeMap<String, Result<Vec<u8>, (String, String)>>,
    nested_ok_words: Vec<(String, Result<(), String>)>,
    nested_blocked_words: Vec<(String, Result<(), String>)>,
    fill_results: Vec<(String, Result<Vec<u8>, String>)>,
}

type SharedLog = Arc<Mutex<Log>>;

struct BridgeBody {
    decl: Declaration,
    log: SharedLog,
}

fn bridge_decl() -> Declaration {
    let mut d = Declaration::new(BRIDGE_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        KindDecl::new(BRIDGE_NOTE_KIND, BRIDGE_NOTE_TABLE, Shape::Table)
            .read_by(ReaderRule::AnyoneInThePlace),
    ];
    d.effects = vec![EffectDecl {
        name: BRIDGE_EFF,
        guarded: false,
    }];
    let form = Name::new("cutbridge.form");
    let rev = core_checkin::classes::REVERSIBLE_WORK;
    let send = core_checkin::classes::OUTBOUND_SEND;
    d.verbs = vec![
        VerbDecl::write(
            BRIDGE_START,
            form.clone(),
            form.clone(),
            rev.clone(),
            Undo::Unstated,
            &[BRIDGE_EFF],
        ),
        VerbDecl::write(
            BRIDGE_HELD_START,
            form.clone(),
            form.clone(),
            send,
            Undo::OneWay,
            &[BRIDGE_EFF],
        ),
        VerbDecl::write(
            BRIDGE_LOOKALIKE,
            form.clone(),
            form.clone(),
            rev.clone(),
            Undo::Unstated,
            &[BRIDGE_EFF],
        ),
        VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(
                BRIDGE_STEP,
                form.clone(),
                form,
                core_checkin::classes::STANDING_GRANT_WORK,
                Undo::Unstated,
                &[BRIDGE_EFF],
            )
        },
    ];
    d.work = vec![WorkDecl::new(BRIDGE_STEP).may_be_taken_again(&[])];
    d.carries = vec![
        CarryDecl {
            entry: BRIDGE_START,
            targets: vec![VerbPattern::Under(TARGET_PACK)],
            reads_only: false,
            live: CarryLive::Run,
        },
        CarryDecl {
            entry: BRIDGE_HELD_START,
            targets: vec![VerbPattern::Under(TARGET_PACK)],
            reads_only: false,
            live: CarryLive::Run,
        },
    ];
    d.grant_asked = GrantAsked {
        powers: [
            BRIDGE_START,
            BRIDGE_HELD_START,
            BRIDGE_LOOKALIKE,
            BRIDGE_STEP,
        ]
        .into_iter()
        .collect(),
    };
    d
}

impl CompiledBody for BridgeBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, "bad bridge frame"))?;
        if *name == BRIDGE_START || *name == BRIDGE_HELD_START || *name == BRIDGE_LOOKALIKE {
            let plan: StepPlan = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, "bad plan"))?;
            if plan.enqueue_key.is_empty() {
                return Ok(Answer::default());
            }
            let work = vec![EnqueueWork {
                kind: BRIDGE_STEP,
                key: plan.enqueue_key.as_bytes().to_vec(),
                bytes: postcard::to_allocvec(&plan).expect("plan encodes"),
            }];
            return Ok(Answer {
                work,
                ..Answer::default()
            });
        }
        if *name == BRIDGE_STEP {
            let tr = WorkTry::read(input)?;
            let plan: StepPlan = postcard::from_bytes(&tr.bytes)
                .map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, "bad step plan"))?;
            self.log.lock().expect("log").step_agent_runs.push((
                plan.tag.clone(),
                tr.number,
                core.agent_run(),
            ));
            if plan.try_again_first && tr.left.is_none() {
                return Ok(Answer {
                    next: NextMove::TryAgainAfter {
                        after_ms: 50,
                        left: b"second-try".to_vec(),
                    },
                    ..Answer::default()
                });
            }
            let verb = Name::parse(&plan.verb).expect("valid verb name");
            let fwd_input = ActInput {
                place: plan.place,
                args: plan.args.clone(),
                ..ActInput::default()
            }
            .encode();
            let narrowing = Narrowing {
                verbs: None,
                place: plan.narrow_place,
            };
            let outcome = match core.forward(&verb, &fwd_input, &narrowing) {
                InnerCall::Done(bytes) => Ok(bytes),
                InnerCall::Refused(r) => Err((r.word.as_str().to_string(), r.why)),
                InnerCall::Held(_) => Err(("held".into(), "held".into())),
                InnerCall::DoneNotAtHand(_) => Err(("not_at_hand".into(), "not_at_hand".into())),
            };
            self.log
                .lock()
                .expect("log")
                .forward_answers
                .insert(plan.tag.clone(), outcome);
            if plan.second_forward {
                let second = match core.forward(&verb, &fwd_input, &narrowing) {
                    InnerCall::Done(bytes) => Ok(bytes),
                    InnerCall::Refused(r) => Err((r.word.as_str().to_string(), r.why)),
                    InnerCall::Held(_) => Err(("held".into(), "held".into())),
                    InnerCall::DoneNotAtHand(_) => {
                        Err(("not_at_hand".into(), "not_at_hand".into()))
                    }
                };
                self.log
                    .lock()
                    .expect("log")
                    .second_forward_answers
                    .insert(plan.tag, second);
            }
            if let Some(note_tag) = plan.write_note_after_forward {
                let batch = Batch::new().put(Draft::of(
                    bridge_note_key(&note_tag),
                    BRIDGE_NOTE_KIND,
                    cx.place,
                    &ItemRow {
                        tag: note_tag,
                        value: "leaked".into(),
                    },
                ));
                return Ok(Answer {
                    batch,
                    ..Answer::default()
                });
            }
            return Ok(Answer::default());
        }
        Err(Refusal::new(
            core_pack_api::words::INPUT_FRAME,
            "unknown bridge verb",
        ))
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
}

struct TargetBody {
    decl: Declaration,
    log: SharedLog,
}

fn target_decl() -> Declaration {
    let mut d = Declaration::new(TARGET_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        KindDecl::new(TARGET_ITEM_KIND, TARGET_ITEM_TABLE, Shape::Table)
            .read_by(ReaderRule::AnyoneInThePlace),
    ];
    d.effects = vec![EffectDecl {
        name: TARGET_EFF,
        guarded: false,
    }];
    let form = Name::new("cuttarget.form");
    let rev = core_checkin::classes::REVERSIBLE_WORK;
    d.ports_offered =
        vec![
            PortDecl::new(TARGET_PORT, form.clone(), form.clone()).with(PortOperation::new(
                TARGET_PORT_OP,
                core_pack_api::Reach::Inside,
                form.clone(),
                form.clone(),
            )),
        ];
    let w_input = |name: Name| VerbDecl {
        place: PlaceFrom::Input,
        ..VerbDecl::write(
            name,
            form.clone(),
            form.clone(),
            rev.clone(),
            Undo::Unstated,
            &[TARGET_EFF],
        )
    };
    let write_ok = w_input(TARGET_WRITE_OK).calling(TARGET_PORT, TARGET_PORT_OP);
    d.verbs = vec![
        write_ok,
        w_input(TARGET_WRITE_BLOCKED),
        w_input(TARGET_WRITE_NO_GRANT),
        VerbDecl {
            place: PlaceFrom::Input,
            ..VerbDecl::read(TARGET_READ_ITEMS, form.clone(), form.clone())
        },
        w_input(TARGET_NESTED_OK),
        w_input(TARGET_NESTED_BLOCKED),
        VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(
                TARGET_CHILD_WORK,
                form.clone(),
                form.clone(),
                core_checkin::classes::STANDING_GRANT_WORK,
                Undo::Unstated,
                &[TARGET_EFF],
            )
        },
        VerbDecl::write(
            TARGET_ARM_JOB,
            form.clone(),
            form,
            rev,
            Undo::Unstated,
            &[TARGET_EFF],
        ),
    ];
    d.work = vec![WorkDecl::new(TARGET_CHILD_WORK).may_be_taken_again(&[])];
    d.jobs = vec![JobDecl::new(TARGET_ARM_JOB, When::PerArming).at_its_subject()];
    d.grant_asked = GrantAsked {
        powers: [
            powers::READ,
            powers::WORK,
            TARGET_WRITE_OK,
            TARGET_WRITE_BLOCKED,
            TARGET_WRITE_NO_GRANT,
            TARGET_READ_ITEMS,
            TARGET_NESTED_OK,
            TARGET_NESTED_BLOCKED,
            TARGET_CHILD_WORK,
            TARGET_ARM_JOB,
        ]
        .into_iter()
        .collect(),
    };
    d
}

impl CompiledBody for TargetBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, "bad target frame"))?;
        if *name == TARGET_READ_ITEMS {
            let mut tags: Vec<String> = view
                .scan(&TARGET_ITEM_TABLE, b"")
                .into_iter()
                .filter_map(|(_, row)| row.read::<ItemRow>().map(|item| item.tag))
                .collect();
            tags.sort();
            return Ok(Answer {
                output: postcard::to_allocvec(&tags).expect("tags encode"),
                ..Answer::default()
            });
        }
        if *name == TARGET_NESTED_OK || *name == TARGET_NESTED_BLOCKED {
            let tag: String = postcard::from_bytes(&frame.args).unwrap_or_default();
            self.log
                .lock()
                .expect("log")
                .target_agent_runs
                .push((format!("{}:{}", name.as_str(), tag), core.agent_run()));
            let key = item_key(&format!("nested-{tag}"));
            let batch = Batch::new().put(Draft::of(
                key,
                TARGET_ITEM_KIND,
                cx.place,
                &ItemRow {
                    tag: format!("nested-{tag}"),
                    value: "ok".into(),
                },
            ));
            return Ok(Answer {
                batch,
                ..Answer::default()
            });
        }
        if *name == TARGET_CHILD_WORK {
            let tr = WorkTry::read(input)?;
            let tag = String::from_utf8(tr.bytes).unwrap_or_default();
            let seen: Vec<String> = view
                .scan(&TARGET_ITEM_TABLE, b"")
                .into_iter()
                .filter_map(|(_, row)| row.read::<ItemRow>().map(|item| item.tag))
                .collect();
            let nested = core.call_verb(
                &TARGET_NESTED_BLOCKED,
                &ActInput {
                    place: Some(cx.place),
                    args: postcard::to_allocvec(&tag).expect("tag"),
                    ..ActInput::default()
                }
                .encode(),
            );
            let blocked_word = match nested {
                InnerCall::Refused(r) => Some(r.word.as_str().to_string()),
                _ => None,
            };
            let mut g = self.log.lock().expect("log");
            g.child_agent_runs.push((tag.clone(), core.agent_run()));
            g.child_seen_items.push((tag.clone(), seen));
            g.child_nested_blocked_word.push((tag, blocked_word));
            return Ok(Answer::default());
        }
        let args: WriteArgs = postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, "bad write args"))?;
        self.log
            .lock()
            .expect("log")
            .target_agent_runs
            .push((args.key.clone(), core.agent_run()));
        if args.call_nested_ok {
            let res = match core.call_verb(
                &TARGET_NESTED_OK,
                &ActInput {
                    place: Some(cx.place),
                    args: postcard::to_allocvec(&args.key).expect("tag"),
                    ..ActInput::default()
                }
                .encode(),
            ) {
                InnerCall::Done(_) => Ok(()),
                InnerCall::Refused(r) => Err(r.word.as_str().to_string()),
                _ => Err("other".into()),
            };
            self.log
                .lock()
                .expect("log")
                .nested_ok_words
                .push((args.key.clone(), res));
        }
        if args.call_nested_blocked {
            let res = match core.call_verb(
                &TARGET_NESTED_BLOCKED,
                &ActInput {
                    place: Some(cx.place),
                    args: postcard::to_allocvec(&args.key).expect("tag"),
                    ..ActInput::default()
                }
                .encode(),
            ) {
                InnerCall::Done(_) => Ok(()),
                InnerCall::Refused(r) => Err(r.word.as_str().to_string()),
                _ => Err("other".into()),
            };
            self.log
                .lock()
                .expect("log")
                .nested_blocked_words
                .push((args.key.clone(), res));
        }
        if let Some(why) = args.refuse_run_narrowed {
            return Err(Refusal::new(GATE_RUN_NARROWED, why));
        }
        if args.call_fill {
            let call = PortCall::new(TARGET_PORT, TARGET_PORT_OP).filled_by(FILLER_PACK);
            let res = match core.call_port(&call, args.key.as_bytes(), None) {
                PortAnswer::Answered(bytes) => Ok(bytes),
                PortAnswer::Refused(r) => Err(r.word.as_str().to_string()),
                _ => Err("other".into()),
            };
            self.log
                .lock()
                .expect("log")
                .fill_results
                .push((args.key.clone(), res));
        }
        let put_place = args.draft_place.unwrap_or(cx.place);
        let key = item_key(&args.key);
        let batch = Batch::new().put(Draft::of(
            key.clone(),
            TARGET_ITEM_KIND,
            put_place,
            &ItemRow {
                tag: args.key.clone(),
                value: args.value,
            },
        ));
        let work = args
            .enqueue_child
            .map(|child_tag| {
                vec![EnqueueWork {
                    kind: TARGET_CHILD_WORK,
                    key: child_tag.as_bytes().to_vec(),
                    bytes: child_tag.into_bytes(),
                }]
            })
            .unwrap_or_default();
        let arms = if args.try_arm_job {
            vec![ArmMove::Arm {
                job: TARGET_ARM_JOB,
                about: key,
                due_at: core_pack_api::rows::scope::Moment(cx.at.0 + 100),
            }]
        } else {
            Vec::new()
        };
        Ok(Answer {
            output: args.key.into_bytes(),
            batch,
            work,
            arms,
            ..Answer::default()
        })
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
}

struct FillerBody {
    decl: Declaration,
    log: SharedLog,
}

fn filler_decl() -> Declaration {
    let mut d = Declaration::new(FILLER_PACK, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.effects = vec![EffectDecl {
        name: FILLER_EFF,
        guarded: false,
    }];
    d.ports_filled = vec![TARGET_PORT];
    let form = Name::new("cutfiller.form");
    d.verbs = vec![VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            FILLER_FILL,
            form.clone(),
            form,
            core_checkin::classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[FILLER_EFF],
        )
        .filling(TARGET_PORT, TARGET_PORT_OP)
    }];
    d.grant_asked = GrantAsked {
        powers: [FILLER_FILL, powers::READ].into_iter().collect(),
    };
    d
}

impl CompiledBody for FillerBody {
    fn pin(&self) -> Pin {
        self.decl.pin()
    }

    fn call(
        &self,
        _name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, "bad filler frame"))?;
        self.log
            .lock()
            .expect("log")
            .filler_agent_runs
            .push(core.agent_run());
        Ok(Answer {
            output: frame.args,
            ..Answer::default()
        })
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
}

/// Local test harness around a fresh rooted base-host vault with an explicit local key device.
struct Fixture {
    vault: Vault,
    keys: Keystore,
    owner_key: KeyHandle,
    call_seq: u64,
    log: SharedLog,
    home: Place,
    proj_a: Place,
    proj_b: Place,
}

impl Fixture {
    fn new() -> Fixture {
        let log = Arc::new(Mutex::new(Log::default()));
        let b_decl = bridge_decl();
        let t_decl = target_decl();
        let f_decl = filler_decl();
        let build = Build::default()
            .with_pack(
                b_decl.clone(),
                BridgeBody {
                    decl: b_decl.clone(),
                    log: log.clone(),
                },
            )
            .with_pack(
                t_decl.clone(),
                TargetBody {
                    decl: t_decl.clone(),
                    log: log.clone(),
                },
            )
            .with_pack(
                f_decl.clone(),
                FillerBody {
                    decl: f_decl.clone(),
                    log: log.clone(),
                },
            );
        let mut vault = Vault::open(build);
        vault.never_ask_for_reversible_work();
        vault.install(&t_decl);
        vault.install(&f_decl);
        vault.install(&b_decl);

        let w = world_id("home");
        let home = Place::whole_world(w);
        let proj_a = vault.start_project("alpha", w);
        let proj_b = vault.start_project("beta", w);
        let mut keys = Keystore::in_memory();
        let owner = vault.owner_person();
        let vault_id = vault
            .host()
            .gate()
            .open_report()
            .expect("open report")
            .vault;
        let owner_key = keys.generate();
        let public = keys.public(&owner_key).expect("owner public key");
        let possession = keys
            .sign(
                &owner_key,
                PURPOSE_KEY_POSSESSION,
                &possession_message(vault_id, owner, public, KeyClass::Device),
            )
            .expect("owner possession signature");
        let enrol = vault.owner_answer(
            people_verbs::ENROL_KEY,
            &people_verbs::EnrolKeyArgs {
                person: owner,
                key: public,
                class: KeyClass::Device,
                possession: Some(possession),
            },
            core_vault::log::log_place(),
        );
        vault.done_or_confirmed(enrol, &people_verbs::ENROL_KEY);
        Fixture {
            vault,
            keys,
            owner_key,
            call_seq: 0,
            log,
            home,
            proj_a,
            proj_b,
        }
    }

    fn enroll_person(&mut self, kind: PersonKind, label: &str) -> (PersonId, KeyHandle) {
        let place = core_vault::log::log_place();
        let invited: people_verbs::Invited = self.vault.owner(
            people_verbs::INVITE,
            &people_verbs::InviteArgs {
                kind,
                label: label.into(),
                lasts: 86_400_000,
                by_link: false,
                asks_account: false,
            },
            place,
        );
        done(
            self.vault.owner_answer(
                people_verbs::ACCEPT,
                &people_verbs::InvitationArgs {
                    invitation: invited.invitation,
                },
                place,
            ),
            &people_verbs::ACCEPT,
        );
        let vault_id = self
            .vault
            .host()
            .gate()
            .open_report()
            .expect("open report")
            .vault;
        let key = self.keys.generate();
        let public = self.keys.public(&key).expect("public key");
        let possession = self
            .keys
            .sign(
                &key,
                PURPOSE_KEY_POSSESSION,
                &possession_message(vault_id, invited.person, public, KeyClass::Device),
            )
            .expect("possession signature");
        let ans = self.vault.owner_answer(
            people_verbs::ENROL_KEY,
            &people_verbs::EnrolKeyArgs {
                person: invited.person,
                key: public,
                class: KeyClass::Device,
                possession: Some(possession),
            },
            place,
        );
        self.vault.done_or_confirmed(ans, &people_verbs::ENROL_KEY);
        (invited.person, key)
    }

    fn name_agent_on_this_machine(&mut self, agent: PersonId) {
        let machine_id = self.vault.host().gate().machine();
        let ans = self.vault.owner_answer(
            machine_verbs::NAME_AGENT,
            &AgentNamed {
                agent,
                machine: MachineId(machine_id),
                moved_from: None,
            },
            core_vault::log::log_place(),
        );
        self.vault
            .done_or_confirmed(ans, &machine_verbs::NAME_AGENT);
    }

    fn reparent_project(&mut self, child: Place, new_parent: Place) {
        let Axis::One(pa_id) = new_parent.project else {
            panic!("parent project id")
        };
        let Axis::One(pb_id) = child.project else {
            panic!("child project id")
        };
        let owner = self.vault.owner_person();
        let mut rev: Revision =
            self.vault
                .owner(project_verbs::DRAFT_REVISION, &ProjectId(pb_id), child);
        rev.seats.parents = vec![ProjectId(pa_id)];
        let signed =
            SignedRevision::sign(rev, owner, &self.keys, &self.owner_key).expect("sign rev");
        let frame = ActInput {
            place: Some(child),
            args: postcard::to_allocvec(&project_verbs::Revised::Signed(signed))
                .expect("revise args"),
            ..ActInput::default()
        };
        let revise = self.vault.owner_frame(project_verbs::REVISE, frame, child);
        match revise {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held, .. } => {
                self.vault.answer_the_ask_of(held);
                self.vault.tick_after(1);
            }
            other => panic!("project.revise failed: {other:?}"),
        }
    }

    fn next_call_id(&mut self) -> CallId {
        self.vault.machine.later(10);
        self.call_seq += 1;
        CallId::of(&[b"run_cut_test_call", &self.call_seq.to_le_bytes()])
    }

    fn signed_req_with_call(
        &mut self,
        call: CallId,
        key: &KeyHandle,
        verb: Name,
        input: Vec<u8>,
        for_whom: Option<Holder>,
        place: Place,
    ) -> CallReq {
        let challenge = self.vault.host().challenge(call);
        let public = self.keys.public(key).expect("public key");
        let signature = self
            .keys
            .sign(
                key,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &challenge.message(),
            )
            .expect("sign challenge");
        CallReq {
            call,
            verb,
            input,
            presented: Presented::Key {
                key: public,
                signature,
            },
            for_whom,
            place,
        }
    }

    fn call_raw(
        &mut self,
        key: &KeyHandle,
        verb: Name,
        input: Vec<u8>,
        for_whom: Option<Holder>,
        place: Place,
    ) -> CallAnswer {
        let call = self.next_call_id();
        let challenge = self.vault.host().challenge(call);
        let public = self.keys.public(key).expect("public");
        let signature = self
            .keys
            .sign(
                key,
                core_people::proof::PURPOSE_CALLER_PROOF,
                &challenge.message(),
            )
            .expect("sign");
        self.vault.host().call(CallReq {
            call,
            verb,
            input,
            presented: Presented::Key {
                key: public,
                signature,
            },
            for_whom,
            place,
        })
    }

    fn receipts_for(&mut self, verb: &Name) -> Vec<Receipt> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        let mut out: Vec<Receipt> = rows
            .into_iter()
            .filter(|(k, _)| k.table == core_gate::kinds::TABLE_RECEIPT)
            .filter_map(|(_, row)| row.read_in_form::<Receipt>().ok())
            .filter(|r| r.verb == *verb)
            .collect();
        out.sort_by_key(|r| r.at);
        out
    }

    fn seed_item(&mut self, key: &str, value: &str, place: Place) {
        let frame = ActInput {
            place: Some(place),
            args: postcard::to_allocvec(&WriteArgs {
                key: key.into(),
                value: value.into(),
                ..WriteArgs::default()
            })
            .expect("args"),
            ..ActInput::default()
        };
        done(
            self.vault.owner_frame(TARGET_WRITE_OK, frame, place),
            &TARGET_WRITE_OK,
        );
    }

    fn grant_agent_standard(&mut self, person: PersonId, reach: Reach) {
        self.vault.give(
            Holder::person(person),
            Some(roles::MEMBER),
            &[
                powers::READ,
                powers::WORK,
                BRIDGE_START,
                BRIDGE_HELD_START,
                BRIDGE_LOOKALIKE,
                TARGET_WRITE_OK,
                TARGET_WRITE_BLOCKED,
                TARGET_READ_ITEMS,
                TARGET_NESTED_OK,
                TARGET_NESTED_BLOCKED,
                FILLER_FILL,
            ],
            reach,
        );
    }

    fn start_step(
        &mut self,
        key: &KeyHandle,
        entry_verb: Name,
        cut: Option<&RunCut>,
        plan: &StepPlan,
        place: Place,
    ) -> CallAnswer {
        let entry = ActInput {
            args: postcard::to_allocvec(plan).expect("plan"),
            ..ActInput::default()
        };
        let input = match cut {
            Some(c) => c.frame(&entry),
            None => entry.encode(),
        };
        self.call_raw(key, entry_verb, input, None, place)
    }

    fn tick_several(&mut self) {
        for _ in 0..4 {
            self.vault.tick_after(100);
        }
    }
}

#[test]
fn gate_cut_follows_agent_work() {
    let mut fx = Fixture::new();
    let (agent, agent_key) = fx.enroll_person(PersonKind::Agent, "scout-agent");
    fx.name_agent_on_this_machine(agent);
    fx.grant_agent_standard(agent, Reach::At(fx.home));

    // Seed content in proj_a (same place) and proj_b (elsewhere).
    fx.seed_item("in-alpha", "alpha-secret", fx.proj_a);
    fx.seed_item("in-beta", "beta-secret", fx.proj_b);

    // 1. Direct call and lookalike work must observe `agent_run() == None`.
    let direct_frame = ActInput {
        place: Some(fx.proj_a),
        args: postcard::to_allocvec(&WriteArgs {
            key: "direct-write".into(),
            value: "direct".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        ..ActInput::default()
    };
    done(
        fx.call_raw(
            &agent_key,
            TARGET_WRITE_OK,
            direct_frame.encode(),
            None,
            fx.proj_a,
        ),
        &TARGET_WRITE_OK,
    );
    let lookalike = StepPlan {
        tag: "lookalike".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "lookalike-write".into(),
            value: "v".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "lookalike-k".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(&agent_key, BRIDGE_LOOKALIKE, None, &lookalike, fx.home),
        &BRIDGE_LOOKALIKE,
    );
    fx.tick_several();
    {
        let log = fx.log.lock().expect("log");
        assert!(
            log.target_agent_runs
                .iter()
                .any(|(k, r)| k == "direct-write" && r.is_none()),
            "direct call gets None for agent_run: {:?}",
            log.target_agent_runs
        );
        assert!(
            log.step_agent_runs
                .iter()
                .any(|(t, _, r)| t == "lookalike" && r.is_none()),
            "lookalike work enqueued by non-entry gets None for agent_run: {:?}",
            log.step_agent_runs
        );
    }

    // 2. Plain Run 1 (no RunCut): blocked verb succeeds and read sees both alpha and beta.
    let plain1_write = StepPlan {
        tag: "plain1-write".into(),
        verb: TARGET_WRITE_BLOCKED.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "plain1-blocked-ok".into(),
            value: "ok".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_b),
        enqueue_key: "plain1-w".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(&agent_key, BRIDGE_START, None, &plain1_write, fx.home),
        &BRIDGE_START,
    );
    let plain1_read = StepPlan {
        tag: "plain1-read".into(),
        verb: TARGET_READ_ITEMS.as_str().into(),
        args: Vec::new(),
        place: Some(fx.proj_a),
        enqueue_key: "plain1-r".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(&agent_key, BRIDGE_START, None, &plain1_read, fx.home),
        &BRIDGE_START,
    );
    fx.tick_several();
    {
        let log = fx.log.lock().expect("log");
        assert!(
            log.forward_answers
                .get("plain1-write")
                .is_some_and(Result::is_ok)
        );
        let bytes = log
            .forward_answers
            .get("plain1-read")
            .expect("plain1-read")
            .as_ref()
            .expect("plain1-read ok");
        let tags: Vec<String> = postcard::from_bytes(bytes).expect("tags");
        assert!(tags.contains(&"in-alpha".to_string()));
        assert!(tags.contains(&"in-beta".to_string()));
    }

    // 3. Cut Run: exact verbs + proj_a place union.
    let cut = RunCut {
        verbs: Some(BTreeSet::from([
            TARGET_WRITE_OK,
            TARGET_WRITE_NO_GRANT,
            TARGET_READ_ITEMS,
            TARGET_NESTED_OK,
            TARGET_CHILD_WORK,
            FILLER_FILL,
        ])),
        places: Some(BTreeSet::from([fx.proj_a])),
    };

    // 3a. Allowed effect + nested ok + nested blocked + fill + descendant enqueue, with TryAgainAfter across reopen!
    let cut_allowed = StepPlan {
        tag: "cut-allowed".into(),
        try_again_first: true,
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "cut-ok".into(),
            value: "allowed-in-alpha".into(),
            call_nested_ok: true,
            call_nested_blocked: true,
            call_fill: true,
            enqueue_child: Some("child-1".into()),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "cut-allowed-k".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(&agent_key, BRIDGE_START, Some(&cut), &cut_allowed, fx.home),
        &BRIDGE_START,
    );
    // First tick runs try 1 (answers TryAgainAfter).
    fx.vault.tick_after(20);
    // Reopen vault before try 2!
    fx.vault.reopen();
    // Try 2 executes the forward and enqueues child-1, then finishes parent run.
    fx.vault.tick_after(200);
    // Reopen again after parent run ended, then tick to run descendant child-1!
    fx.vault.reopen();
    fx.tick_several();

    let cut_run_id = {
        let log = fx.log.lock().expect("log");
        assert!(
            log.forward_answers
                .get("cut-allowed")
                .is_some_and(Result::is_ok),
            "allowed forward failed: {:?}",
            log.forward_answers.get("cut-allowed")
        );
        let step_try1 = log
            .step_agent_runs
            .iter()
            .find(|(t, n, _)| t == "cut-allowed" && *n == 1)
            .and_then(|(_, _, r)| r.clone())
            .expect("try 1 saw agent_run");
        let step_try2 = log
            .step_agent_runs
            .iter()
            .find(|(t, n, _)| t == "cut-allowed" && *n == 2)
            .and_then(|(_, _, r)| r.clone())
            .expect("try 2 saw agent_run across reopen");
        assert_eq!(
            step_try1, step_try2,
            "same run across TryAgainAfter and reopen"
        );
        assert_eq!(step_try1.agent, agent.0);
        assert_eq!(step_try1.parent, None);

        let target_run = log
            .target_agent_runs
            .iter()
            .find(|(k, _)| k == "cut-ok")
            .and_then(|(_, r)| r.clone())
            .expect("forwarded target saw agent_run");
        assert_eq!(target_run, step_try1);

        assert!(
            log.nested_ok_words
                .iter()
                .any(|(k, r)| k == "cut-ok" && r.is_ok()),
            "nested allowed verb succeeds: {:?}",
            log.nested_ok_words
        );
        assert!(
            log.nested_blocked_words.iter().any(|(k, r)| {
                k == "cut-ok"
                    && r.as_ref().map_err(|s| s.as_str()) == Err(GATE_RUN_NARROWED.as_str())
            }),
            "nested excluded verb refused gate.run_narrowed: {:?}",
            log.nested_blocked_words
        );
        assert!(
            log.fill_results
                .iter()
                .any(|(k, r)| k == "cut-ok" && r.is_ok()),
            "allowed port fill succeeds: {:?}",
            log.fill_results
        );
        assert_eq!(
            log.filler_agent_runs.last().cloned().flatten(),
            Some(step_try1.clone())
        );

        // Descendant child work inherited cut & parent across parent end + reopen!
        let child_run = log
            .child_agent_runs
            .iter()
            .find(|(t, _)| t == "child-1")
            .and_then(|(_, r)| r.clone())
            .expect("descendant work saw agent_run");
        assert_eq!(child_run.agent, agent.0);
        assert_eq!(child_run.parent, Some(step_try1.id));
        assert_ne!(child_run.id, step_try1.id);
        let child_items = log
            .child_seen_items
            .iter()
            .find(|(t, _)| t == "child-1")
            .map(|(_, v)| v.clone())
            .expect("child read items");
        assert!(child_items.contains(&"in-alpha".to_string()));
        assert!(
            !child_items.contains(&"in-beta".to_string()),
            "child view stays cut to alpha: {child_items:?}"
        );
        assert!(
            log.child_nested_blocked_word
                .iter()
                .any(|(t, w)| t == "child-1" && w.as_deref() == Some(GATE_RUN_NARROWED.as_str())),
            "child nested excluded verb refused gate.run_narrowed: {:?}",
            log.child_nested_blocked_word
        );
        step_try1.id
    };

    // 3b. Excluded verb -> gate.run_narrowed in BOTH answer and receipt.
    let cut_excl_verb = StepPlan {
        tag: "cut-excl-verb".into(),
        verb: TARGET_WRITE_BLOCKED.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "should-not-write-v".into(),
            value: "no".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "cut-excl-verb-k".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&cut),
            &cut_excl_verb,
            fx.home,
        ),
        &BRIDGE_START,
    );

    // 3c. Excluded place (proj_b) -> gate.run_narrowed in BOTH answer and receipt.
    let cut_excl_place = StepPlan {
        tag: "cut-excl-place".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "should-not-write-p".into(),
            value: "no".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_b),
        enqueue_key: "cut-excl-place-k".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&cut),
            &cut_excl_place,
            fx.home,
        ),
        &BRIDGE_START,
    );

    // 3d. In-envelope verb with missing live Grant -> grant.missing_power (NOT gate.run_narrowed).
    let cut_no_grant = StepPlan {
        tag: "cut-no-grant".into(),
        verb: TARGET_WRITE_NO_GRANT.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "should-not-write-g".into(),
            value: "no".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "cut-no-grant-k".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(&agent_key, BRIDGE_START, Some(&cut), &cut_no_grant, fx.home),
        &BRIDGE_START,
    );

    // 3e. Same-place vs elsewhere content read across reopen under cut.
    let cut_read = StepPlan {
        tag: "cut-read".into(),
        try_again_first: true,
        verb: TARGET_READ_ITEMS.as_str().into(),
        args: Vec::new(),
        place: Some(fx.proj_a),
        enqueue_key: "cut-read-k".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(&agent_key, BRIDGE_START, Some(&cut), &cut_read, fx.home),
        &BRIDGE_START,
    );
    fx.vault.tick_after(20);
    fx.vault.reopen();
    fx.tick_several();

    {
        let log = fx.log.lock().expect("log");
        let (word, _) = log
            .forward_answers
            .get("cut-excl-verb")
            .expect("excl verb")
            .as_ref()
            .expect_err("excl verb must fail");
        assert_eq!(word, GATE_RUN_NARROWED.as_str());

        let (word, _) = log
            .forward_answers
            .get("cut-excl-place")
            .expect("excl place")
            .as_ref()
            .expect_err("excl place must fail");
        assert_eq!(word, GATE_RUN_NARROWED.as_str());

        let (word, _) = log
            .forward_answers
            .get("cut-no-grant")
            .expect("no grant")
            .as_ref()
            .expect_err("no grant must fail");
        assert_eq!(word, GRANT_MISSING_POWER.as_str());

        let read_bytes = log
            .forward_answers
            .get("cut-read")
            .expect("cut-read")
            .as_ref()
            .expect("cut-read ok");
        let tags: Vec<String> = postcard::from_bytes(read_bytes).expect("tags");
        assert!(tags.contains(&"in-alpha".to_string()));
        assert!(tags.contains(&"cut-ok".to_string()));
        assert!(
            !tags.contains(&"in-beta".to_string()),
            "elsewhere content hidden across reopen: {tags:?}"
        );
    }

    // Check receipts for gate.run_narrowed and grant.missing_power!
    let blocked_recs = fx.receipts_for(&TARGET_WRITE_BLOCKED);
    assert!(
        blocked_recs
            .iter()
            .any(|r| r.end == ReceiptEnd::Refused && r.word == Some(GATE_RUN_NARROWED)),
        "excluded verb receipt records gate.run_narrowed: {blocked_recs:?}"
    );
    let ok_recs = fx.receipts_for(&TARGET_WRITE_OK);
    assert!(
        ok_recs
            .iter()
            .any(|r| r.end == ReceiptEnd::Refused && r.word == Some(GATE_RUN_NARROWED)),
        "excluded place receipt records gate.run_narrowed: {ok_recs:?}"
    );
    let ng_recs = fx.receipts_for(&TARGET_WRITE_NO_GRANT);
    assert!(
        ng_recs
            .iter()
            .any(|r| r.end == ReceiptEnd::Refused && r.word == Some(GRANT_MISSING_POWER)),
        "in-envelope missing grant receipt records grant.missing_power: {ng_recs:?}"
    );

    // 4. Plain Run 2 (same agent, after cut run and refusals): unrestricted again & distinct run id!
    let plain2_write = StepPlan {
        tag: "plain2-write".into(),
        verb: TARGET_WRITE_BLOCKED.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "plain2-blocked-ok".into(),
            value: "ok-again".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_b),
        enqueue_key: "plain2-w".into(),
        ..StepPlan::default()
    };
    let plain2_read = StepPlan {
        tag: "plain2-read".into(),
        verb: TARGET_READ_ITEMS.as_str().into(),
        args: Vec::new(),
        place: Some(fx.proj_a),
        enqueue_key: "plain2-r".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(&agent_key, BRIDGE_START, None, &plain2_write, fx.home),
        &BRIDGE_START,
    );
    done(
        fx.start_step(&agent_key, BRIDGE_START, None, &plain2_read, fx.home),
        &BRIDGE_START,
    );
    fx.tick_several();
    {
        let log = fx.log.lock().expect("log");
        assert!(
            log.forward_answers
                .get("plain2-write")
                .is_some_and(Result::is_ok)
        );
        let plain2_run = log
            .step_agent_runs
            .iter()
            .find(|(t, _, _)| t == "plain2-write")
            .and_then(|(_, _, r)| r.clone())
            .expect("plain2 saw agent_run");
        assert_ne!(plain2_run.id, cut_run_id);
        let bytes = log
            .forward_answers
            .get("plain2-read")
            .expect("plain2-read")
            .as_ref()
            .expect("plain2-read ok");
        let tags: Vec<String> = postcard::from_bytes(bytes).expect("tags");
        assert!(tags.contains(&"in-alpha".to_string()));
        assert!(tags.contains(&"in-beta".to_string()));
    }
}

#[test]
fn frozen_ceiling_blocks_post_launch_grant_and_reparenting_while_loss_counts_immediately() {
    let mut fx = Fixture::new();
    let (agent, agent_key) = fx.enroll_person(PersonKind::Agent, "ceiling-agent");
    fx.name_agent_on_this_machine(agent);
    // Give agent powers ONLY at proj_a (NOT proj_b) and WITHOUT TARGET_WRITE_NO_GRANT.
    fx.grant_agent_standard(agent, Reach::At(fx.proj_a));
    // Also give BRIDGE_START at home so we can launch at home with cut places = None!
    fx.vault.give(
        Holder::person(agent),
        None,
        &[BRIDGE_START],
        Reach::At(fx.home),
    );

    // Launch two cut runs with TryAgainAfter so we can widen grants & reparent proj_b under proj_a AFTER launch.
    let cut_wide = RunCut {
        verbs: None,
        places: None,
    };
    let new_grant_plan = StepPlan {
        tag: "post-grant".into(),
        try_again_first: true,
        verb: TARGET_WRITE_NO_GRANT.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "post-grant-k".into(),
            value: "v".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "post-grant-w".into(),
        ..StepPlan::default()
    };
    let reparent_plan = StepPlan {
        tag: "post-reparent".into(),
        try_again_first: true,
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "post-reparent-k".into(),
            value: "v".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_b),
        enqueue_key: "post-reparent-w".into(),
        ..StepPlan::default()
    };
    let revoke_plan = StepPlan {
        tag: "post-revoke".into(),
        try_again_first: true,
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "post-revoke-k".into(),
            value: "v".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "post-revoke-w".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&cut_wide),
            &new_grant_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&cut_wide),
            &reparent_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&cut_wide),
            &revoke_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );

    // Tick try 1 (all three pause on TryAgainAfter).
    fx.vault.tick_after(20);

    // AFTER launch:
    // (a) Give a NEW Grant for TARGET_WRITE_NO_GRANT at proj_a.
    fx.vault.give(
        Holder::person(agent),
        None,
        &[TARGET_WRITE_NO_GRANT],
        Reach::At(fx.proj_a),
    );

    // (b) Reparent proj_b under proj_a so proj_a's Grant would newly reach proj_b!
    fx.reparent_project(fx.proj_b, fx.proj_a);

    // Tick try 2 for post-grant and post-reparent: BOTH must fail with gate.run_narrowed!
    // (And post-revoke still succeeds before we revoke? Let's test revocation on a 4th run cleanly below.)
    fx.tick_several();
    {
        let log = fx.log.lock().expect("log");
        let (w1, _) = log
            .forward_answers
            .get("post-grant")
            .expect("post-grant")
            .as_ref()
            .expect_err("post-launch grant must be blocked by frozen ceiling");
        assert_eq!(w1, GATE_RUN_NARROWED.as_str());

        let (w2, _) = log
            .forward_answers
            .get("post-reparent")
            .expect("post-reparent")
            .as_ref()
            .expect_err("post-launch project reparenting must be blocked by frozen ceiling");
        assert_eq!(w2, GATE_RUN_NARROWED.as_str());

        assert!(
            log.forward_answers
                .get("post-revoke")
                .is_some_and(Result::is_ok)
        );
    }

    // Now test later LOSS: launch while agent holds grant, then revoke BEFORE try 2 -> grant.missing_power!
    let loss_plan = StepPlan {
        tag: "later-loss".into(),
        try_again_first: true,
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "later-loss-k".into(),
            value: "v".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "later-loss-w".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&cut_wide),
            &loss_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.vault.tick_after(20);

    // Take back every live Grant of agent that holds TARGET_WRITE_OK.
    let shown: grant_verbs::Shown = fx.vault.owner(grant_verbs::SHOW, &(), fx.home);
    let grants: Vec<core_grant::Grant> = shown
        .grants
        .into_iter()
        .filter(|(g, st)| {
            *st == core_grant::GrantState::Standing
                && g.holder == Holder::person(agent)
                && g.powers.contains(&TARGET_WRITE_OK)
        })
        .map(|(g, _)| g)
        .collect();
    assert!(
        !grants.is_empty(),
        "expected at least one grant for TARGET_WRITE_OK to revoke"
    );
    for g in grants {
        let take = fx.vault.owner_answer(
            grant_verbs::TAKE_BACK,
            &core_grant::fold::TakeBack { grant: g.id },
            fx.home,
        );
        match take {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held, .. } => {
                fx.vault.answer_the_ask_of(held);
                fx.vault.tick_after(1);
            }
            other => panic!("grant.take_back failed: {other:?}"),
        }
    }
    fx.tick_several();
    let log = fx.log.lock().expect("log");
    let (w, _) = log
        .forward_answers
        .get("later-loss")
        .expect("later-loss")
        .as_ref()
        .expect_err("revoked grant must fail immediately");
    assert_eq!(w, GRANT_MISSING_POWER.as_str());
}

#[test]
fn frozen_ceiling_blocks_post_launch_machine_naming() {
    let mut fx = Fixture::new();
    // Agent is NOT named on this machine at launch -> AgentReach::Proposes!
    let (agent, agent_key) = fx.enroll_person(PersonKind::Agent, "unnamed-agent");
    fx.grant_agent_standard(agent, Reach::At(fx.home));

    let cut = RunCut {
        verbs: Some(BTreeSet::from([TARGET_WRITE_OK])),
        places: Some(BTreeSet::from([fx.proj_a])),
    };
    let plan = StepPlan {
        tag: "after-naming".into(),
        try_again_first: true,
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "named-later".into(),
            value: "v".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "after-naming-w".into(),
        ..StepPlan::default()
    };
    // BRIDGE_START itself is held because agent is Proposes on this machine; Owner confirms launch!
    let launch = fx.start_step(&agent_key, BRIDGE_START, Some(&cut), &plan, fx.home);
    let CallAnswer::Held { held, .. } = launch else {
        panic!("unnamed agent launch must be held for Owner confirmation: {launch:?}");
    };
    fx.vault.answer_the_ask_of(held);
    // One tick resumes BRIDGE_START (freezing agent_reach = Proposes) and runs try 1 (which
    // answers TryAgainAfter { after_ms: 50 }). Try 2 has NOT run yet!
    fx.vault.tick_after(1);
    fx.vault.tick_after(1);
    assert!(
        !fx.log
            .lock()
            .expect("log")
            .forward_answers
            .contains_key("after-naming"),
        "try 2 must not have run before post-launch machine naming"
    );

    // AFTER launch: name the machine for the agent!
    fx.name_agent_on_this_machine(agent);
    fx.tick_several();

    let log = fx.log.lock().expect("log");
    let (word, _) = log
        .forward_answers
        .get("after-naming")
        .expect("after-naming")
        .as_ref()
        .expect_err("post-launch machine naming cannot widen Proposes to Acts");
    assert_eq!(word, GATE_RUN_NARROWED.as_str());
}

#[test]
fn wrappers_write_place_bounds_arming_and_launch_approval() {
    let mut fx = Fixture::new();
    let (human, human_key) = fx.enroll_person(PersonKind::Human, "member-human");
    fx.grant_agent_standard(human, Reach::At(fx.home));
    fx.seed_item("beta-existing", "original", fx.proj_b);

    // 1. Misapplied wrapper on a non-Run verb is rejected (never retried as legacy).
    let cut = RunCut {
        verbs: Some(BTreeSet::from([TARGET_WRITE_OK])),
        places: Some(BTreeSet::from([fx.proj_a])),
    };
    let bad_entry = ActInput {
        place: Some(fx.proj_a),
        args: postcard::to_allocvec(&WriteArgs {
            key: "misapplied".into(),
            value: "v".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        ..ActInput::default()
    };
    let misapplied = fx.call_raw(
        &human_key,
        TARGET_WRITE_OK,
        cut.frame(&bad_entry),
        None,
        fx.proj_a,
    );
    assert!(
        matches!(misapplied, CallAnswer::Refused { .. }),
        "misapplied wrapper refused: {misapplied:?}"
    );

    // 2. Malformed/trailing wrapper on declared Run entry is rejected.
    let mut trailing = cut.frame(&ActInput::default());
    trailing.push(0xAA);
    let tr_ans = fx.call_raw(&human_key, BRIDGE_START, trailing, None, fx.home);
    assert!(
        matches!(tr_ans, CallAnswer::Refused { .. }),
        "trailing wrapper refused: {tr_ans:?}"
    );

    // 3. Wrapper with `for_whom` is rejected.
    let owner_id = fx.vault.owner_person();
    let fw_ans = fx.call_raw(
        &human_key,
        BRIDGE_START,
        cut.frame(&ActInput::default()),
        Some(Holder::person(owner_id)),
        fx.home,
    );
    assert!(
        matches!(fw_ans, CallAnswer::Refused { .. }),
        "for_whom with wrapper refused: {fw_ans:?}"
    );

    // 4. Launch approval: BRIDGE_HELD_START (OUTBOUND_SEND) holds for Owner confirmation, and cut survives!
    let held_plan = StepPlan {
        tag: "held-launch-blocked".into(),
        verb: TARGET_WRITE_BLOCKED.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "after-approval".into(),
            value: "v".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "held-launch-w".into(),
        ..StepPlan::default()
    };
    let held = fx.start_step(
        &human_key,
        BRIDGE_HELD_START,
        Some(&cut),
        &held_plan,
        fx.home,
    );
    assert!(
        matches!(held, CallAnswer::Held { .. }),
        "expected held launch: {held:?}"
    );
    fx.vault.confirm_the_one_open_ask();
    fx.tick_several();
    {
        let log = fx.log.lock().expect("log");
        let (word, _) = log
            .forward_answers
            .get("held-launch-blocked")
            .expect("held launch ran")
            .as_ref()
            .expect_err("cut survived launch approval and blocked excluded verb");
        assert_eq!(word, GATE_RUN_NARROWED.as_str());
    }

    // 5. Overwriting an existing row at proj_b by stamping draft_place = proj_a is refused gate.run_narrowed!
    let overwrite_plan = StepPlan {
        tag: "overwrite-old-row".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "beta-existing".into(),
            value: "clobbered".into(),
            draft_place: Some(fx.proj_a),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "overwrite-w".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &human_key,
            BRIDGE_START,
            Some(&cut),
            &overwrite_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );

    // 6. Arming a job surrogate inside a cut run is refused gate.run_narrowed!
    let arm_plan = StepPlan {
        tag: "arm-surrogate".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "arm-item".into(),
            value: "v".into(),
            try_arm_job: true,
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "arm-w".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(&human_key, BRIDGE_START, Some(&cut), &arm_plan, fx.home),
        &BRIDGE_START,
    );

    // 7. Explicit empty verb set allows nothing!
    let empty_cut = RunCut {
        verbs: Some(BTreeSet::new()),
        places: None,
    };
    let empty_plan = StepPlan {
        tag: "empty-cut".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "empty-item".into(),
            value: "v".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "empty-w".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &human_key,
            BRIDGE_START,
            Some(&empty_cut),
            &empty_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();

    // Verify beta-existing was NOT overwritten, arming failed with gate.run_narrowed, and empty cut failed!
    let items: Vec<ItemRow> = fx.vault.rows_of::<ItemRow>(&TARGET_ITEM_TABLE);
    fx.vault.reopen();
    let beta = items
        .iter()
        .find(|i| i.tag == "beta-existing")
        .expect("beta-existing stands");
    assert_eq!(
        beta.value, "original",
        "old row at proj_b was not clobbered"
    );
    assert!(
        !items.iter().any(|i| i.tag == "arm-item"),
        "armed write did not land"
    );
    assert!(
        !items.iter().any(|i| i.tag == "empty-item"),
        "empty cut write did not land"
    );

    let ok_recs = fx.receipts_for(&TARGET_WRITE_OK);
    let narrowed_count = ok_recs
        .iter()
        .filter(|r| r.end == ReceiptEnd::Refused && r.word == Some(GATE_RUN_NARROWED))
        .count();
    assert!(
        narrowed_count >= 3,
        "expected >= 3 gate.run_narrowed receipts (overwrite, arm, empty cut), got {narrowed_count}: {ok_recs:?}"
    );
}

#[test]
fn role_widening_fill_exclusion_multiaxis_and_request_binding() {
    let mut fx = Fixture::new();
    let (member, member_key) = fx.enroll_person(PersonKind::Human, "role-member");
    fx.vault.give(
        Holder::person(member),
        Some(roles::MEMBER),
        &[BRIDGE_START, TARGET_WRITE_OK, TARGET_READ_ITEMS],
        Reach::At(fx.home),
    );

    // 1. Empty enqueue is NOT a start (creates zero RunCutRecord rows).
    let empty_plan = StepPlan {
        tag: "empty-enq".into(),
        enqueue_key: String::new(),
        ..StepPlan::default()
    };
    let wide_cut = RunCut {
        verbs: None,
        places: None,
    };
    done(
        fx.start_step(
            &member_key,
            BRIDGE_START,
            Some(&wide_cut),
            &empty_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    let rows_after_empty = fx.vault.stored_rows();
    fx.vault.reopen();
    let cut_rows = rows_after_empty
        .iter()
        .filter(|(k, _)| k.table == core_gate::kinds::TABLE_RUN_CUT)
        .count();
    assert_eq!(
        cut_rows, 0,
        "empty enqueue must not create any RunCutRecord"
    );

    // 2. Full-byte request binding: replaying the SAME CallId with a different RunCut or unwrapped
    //    must fail with gate.other_request!
    let replay_call = fx.next_call_id();
    let replay_entry = ActInput {
        place: None,
        args: postcard::to_allocvec(&empty_plan).expect("plan"),
        ..ActInput::default()
    };
    let cut_a = RunCut {
        verbs: Some(BTreeSet::from([TARGET_WRITE_OK])),
        places: Some(BTreeSet::from([fx.proj_a])),
    };
    let cut_b = RunCut {
        verbs: Some(BTreeSet::from([TARGET_WRITE_BLOCKED])),
        places: Some(BTreeSet::from([fx.proj_a])),
    };
    let req_a = fx.signed_req_with_call(
        replay_call,
        &member_key,
        BRIDGE_START,
        cut_a.frame(&replay_entry),
        None,
        fx.home,
    );
    done(fx.vault.host().call(req_a), &BRIDGE_START);
    let req_b = fx.signed_req_with_call(
        replay_call,
        &member_key,
        BRIDGE_START,
        cut_b.frame(&replay_entry),
        None,
        fx.home,
    );
    match fx.vault.host().call(req_b) {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(
                refusal.word,
                core_gate::words::CALL_ID_REUSED,
                "different cut on same CallId must refuse gate.other_request"
            );
        }
        other => panic!("expected OTHER_REQUEST for altered cut replay, got {other:?}"),
    }
    let req_plain = fx.signed_req_with_call(
        replay_call,
        &member_key,
        BRIDGE_START,
        replay_entry.encode(),
        None,
        fx.home,
    );
    match fx.vault.host().call(req_plain) {
        CallAnswer::Refused { refusal, .. } => {
            assert_eq!(
                refusal.word,
                core_gate::words::CALL_ID_REUSED,
                "unwrapped replay on same CallId must refuse gate.other_request"
            );
        }
        other => panic!("expected OTHER_REQUEST for unwrapped replay, got {other:?}"),
    }

    // 3. Post-launch role-table widening (`grant.role_scope` adding TARGET_WRITE_NO_GRANT to
    //    roles::MEMBER after launch) must be blocked by the frozen ceiling with gate.run_narrowed!
    let role_plan = StepPlan {
        tag: "post-role-widen".into(),
        try_again_first: true,
        verb: TARGET_WRITE_NO_GRANT.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "role-widened-k".into(),
            value: "v".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "post-role-widen-w".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &member_key,
            BRIDGE_START,
            Some(&wide_cut),
            &role_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.vault.tick_after(20);

    // Widen roles::MEMBER in `grant.role_scope` AFTER launch!
    let mut role_map = match core_grant::default_role_table() {
        core_pack_api::decls::setting::Value::Map(m) => m,
        _ => panic!("default role table is a map"),
    };
    let member_list = role_map
        .entry(roles::MEMBER.as_str().to_string())
        .or_insert_with(|| core_pack_api::decls::setting::Value::List(Vec::new()));
    if let core_pack_api::decls::setting::Value::List(list) = member_list {
        list.push(core_pack_api::decls::setting::Value::Name(
            TARGET_WRITE_NO_GRANT,
        ));
    }
    let set_ans = fx.vault.set(
        None,
        core_grant::KEY_ROLE_TABLE,
        core_pack_api::decls::setting::Value::Map(role_map),
    );
    match set_ans {
        CallAnswer::Done { .. } => {}
        CallAnswer::Held { held, .. } => {
            fx.vault.answer_the_ask_of(held);
            fx.vault.tick_after(1);
        }
        other => panic!("setting role table failed: {other:?}"),
    }
    fx.tick_several();
    {
        let log = fx.log.lock().expect("log");
        let (w, _) = log
            .forward_answers
            .get("post-role-widen")
            .expect("post-role-widen")
            .as_ref()
            .expect_err("post-launch role table widening must be refused gate.run_narrowed");
        assert_eq!(w, GATE_RUN_NARROWED.as_str());
    }

    // 4. Fill whose target verb (`FILLER_FILL`) is NOT in `cut.verbs` must fail with gate.run_narrowed!
    let cut_no_filler = RunCut {
        verbs: Some(BTreeSet::from([TARGET_WRITE_OK])),
        places: Some(BTreeSet::from([fx.proj_a])),
    };
    let fill_excl_plan = StepPlan {
        tag: "fill-excluded".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "fill-excl-k".into(),
            value: "v".into(),
            call_fill: true,
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "fill-excl-w".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &member_key,
            BRIDGE_START,
            Some(&cut_no_filler),
            &fill_excl_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );

    // 5. Multi-axis Place::is_inside (different facet inside the SAME proj_a!) -> gate.run_narrowed!
    let facet_1 = Id::of(Purpose::new("test.run_cut.facet"), &[b"f1"]);
    let facet_2 = Id::of(Purpose::new("test.run_cut.facet"), &[b"f2"]);
    let proj_a_f1 = Place {
        facet: Axis::One(facet_1),
        ..fx.proj_a
    };
    let proj_a_f2 = Place {
        facet: Axis::One(facet_2),
        ..fx.proj_a
    };
    let cut_f1 = RunCut {
        verbs: Some(BTreeSet::from([TARGET_WRITE_OK])),
        places: Some(BTreeSet::from([proj_a_f1])),
    };
    let facet_mismatch_plan = StepPlan {
        tag: "facet-mismatch".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "facet-bad-k".into(),
            value: "v".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(proj_a_f2),
        enqueue_key: "facet-mismatch-w".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &member_key,
            BRIDGE_START,
            Some(&cut_f1),
            &facet_mismatch_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );

    // 6. Explicit empty place set `places: Some(BTreeSet::new())` refuses everything gate.run_narrowed!
    let cut_empty_places = RunCut {
        verbs: None,
        places: Some(BTreeSet::new()),
    };
    let empty_place_plan = StepPlan {
        tag: "empty-places".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "empty-places-k".into(),
            value: "v".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "empty-places-w".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &member_key,
            BRIDGE_START,
            Some(&cut_empty_places),
            &empty_place_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );

    fx.tick_several();
    let log = fx.log.lock().expect("log");
    assert!(
        log.fill_results.iter().any(|(k, r)| k == "fill-excl-k"
            && r.as_ref().map_err(|s| s.as_str()) == Err(GATE_RUN_NARROWED.as_str())),
        "fill with excluded target verb must refuse gate.run_narrowed: {:?}",
        log.fill_results
    );
    let (wf, _) = log
        .forward_answers
        .get("facet-mismatch")
        .expect("facet-mismatch")
        .as_ref()
        .expect_err("different facet in same project must refuse gate.run_narrowed");
    assert_eq!(wf, GATE_RUN_NARROWED.as_str());
    let (we, _) = log
        .forward_answers
        .get("empty-places")
        .expect("empty-places")
        .as_ref()
        .expect_err("explicit empty places must refuse gate.run_narrowed");
    assert_eq!(we, GATE_RUN_NARROWED.as_str());
}

#[test]
fn post_launch_extra_grants_session_place_cut_and_checkin_widening() {
    // Part A: Bug #1 (multi-grant ordering + revoke original), Bug #2 (session at proj_a, forward at proj_b -> gate.run_narrowed),
    // and Bug #5 (body-stage gate.run_narrowed not masked as gate.carry_target_refused).
    {
        let mut fx = Fixture::new();
        let (member, member_key) = fx.enroll_person(PersonKind::Human, "multi-grant-member");
        fx.vault.give(
            Holder::person(member),
            Some(roles::MEMBER),
            &[BRIDGE_START, TARGET_WRITE_OK],
            Reach::At(fx.home),
        );
        fx.seed_item("beta-guard", "keep", fx.proj_b);

        let wide_cut = RunCut {
            verbs: None,
            places: None,
        };
        let keep_ok_plan = StepPlan {
            tag: "keep-ok-after-extra-grants".into(),
            try_again_first: true,
            verb: TARGET_WRITE_OK.as_str().into(),
            args: postcard::to_allocvec(&WriteArgs {
                key: "keep-ok-k".into(),
                value: "ok".into(),
                ..WriteArgs::default()
            })
            .expect("args"),
            place: Some(fx.proj_a),
            enqueue_key: "keep-ok-w".into(),
            ..StepPlan::default()
        };
        let extra_blocked_plan = StepPlan {
            tag: "extra-blocked".into(),
            try_again_first: true,
            verb: TARGET_WRITE_NO_GRANT.as_str().into(),
            args: postcard::to_allocvec(&WriteArgs {
                key: "extra-blocked-k".into(),
                value: "no".into(),
                ..WriteArgs::default()
            })
            .expect("args"),
            place: Some(fx.proj_a),
            enqueue_key: "extra-blocked-w".into(),
            ..StepPlan::default()
        };
        done(
            fx.start_step(
                &member_key,
                BRIDGE_START,
                Some(&wide_cut),
                &keep_ok_plan,
                fx.home,
            ),
            &BRIDGE_START,
        );
        done(
            fx.start_step(
                &member_key,
                BRIDGE_START,
                Some(&wide_cut),
                &extra_blocked_plan,
                fx.home,
            ),
            &BRIDGE_START,
        );
        fx.vault.tick_after(20);

        // Remember launch-time Grant id(s) before adding post-launch Grants.
        let shown_before: grant_verbs::Shown = fx.vault.owner(grant_verbs::SHOW, &(), fx.home);
        let launch_grants: Vec<core_grant::GrantId> = shown_before
            .grants
            .into_iter()
            .filter(|(g, st)| {
                *st == core_grant::GrantState::Standing
                    && g.holder == Holder::person(member)
                    && g.powers.contains(&TARGET_WRITE_OK)
            })
            .map(|(g, _)| g.id)
            .collect();
        assert_eq!(launch_grants.len(), 1);

        // Add 8 post-launch Grants that include BOTH TARGET_WRITE_OK and TARGET_WRITE_NO_GRANT
        // (with ~99.6% probability at least one sorts before the launch GrantId in BTreeMap).
        for _ in 0..8 {
            fx.vault.give(
                Holder::person(member),
                None,
                &[TARGET_WRITE_OK, TARGET_WRITE_NO_GRANT],
                Reach::At(fx.home),
            );
        }
        fx.tick_several();
        {
            let log = fx.log.lock().expect("log");
            assert!(
                log.forward_answers
                    .get("keep-ok-after-extra-grants")
                    .is_some_and(Result::is_ok),
                "originally-granted verb must still succeed even when newer Grants exist: {:?}",
                log.forward_answers.get("keep-ok-after-extra-grants")
            );
            let (w, _) = log
                .forward_answers
                .get("extra-blocked")
                .expect("extra-blocked")
                .as_ref()
                .expect_err("newly granted verb must refuse gate.run_narrowed");
            assert_eq!(w, GATE_RUN_NARROWED.as_str());
        }

        // Now test revoke-original + keep-newer: launch a cut with original G1 + post-launch Grants,
        // wait no — start fresh with ONLY G1 at launch, add G2 after launch, revoke G1 -> gate.run_narrowed!
        let (m2, m2_key) = fx.enroll_person(PersonKind::Human, "revoke-replace-member");
        fx.vault.give(
            Holder::person(m2),
            Some(roles::MEMBER),
            &[BRIDGE_START, TARGET_WRITE_OK],
            Reach::At(fx.home),
        );
        let m2_shown: grant_verbs::Shown = fx.vault.owner(grant_verbs::SHOW, &(), fx.home);
        let m2_launch_gid = m2_shown
            .grants
            .into_iter()
            .find(|(g, st)| {
                *st == core_grant::GrantState::Standing
                    && g.holder == Holder::person(m2)
                    && g.powers.contains(&TARGET_WRITE_OK)
            })
            .expect("m2 launch grant")
            .0
            .id;
        let rep_plan = StepPlan {
            tag: "revoked-and-replaced".into(),
            try_again_first: true,
            verb: TARGET_WRITE_OK.as_str().into(),
            args: postcard::to_allocvec(&WriteArgs {
                key: "rep-k".into(),
                value: "no".into(),
                ..WriteArgs::default()
            })
            .expect("args"),
            place: Some(fx.proj_a),
            enqueue_key: "revoked-and-replaced-w".into(),
            ..StepPlan::default()
        };
        done(
            fx.start_step(&m2_key, BRIDGE_START, Some(&wide_cut), &rep_plan, fx.home),
            &BRIDGE_START,
        );
        fx.vault.tick_after(20);
        // Give replacement Grant AFTER launch, then revoke original launch Grant!
        fx.vault.give(
            Holder::person(m2),
            None,
            &[TARGET_WRITE_OK],
            Reach::At(fx.home),
        );
        let take = fx.vault.owner_answer(
            grant_verbs::TAKE_BACK,
            &core_grant::fold::TakeBack {
                grant: m2_launch_gid,
            },
            fx.home,
        );
        match take {
            CallAnswer::Done { .. } => {}
            CallAnswer::Held { held, .. } => {
                fx.vault.answer_the_ask_of(held);
                fx.vault.tick_after(1);
            }
            other => panic!("take_back failed: {other:?}"),
        }
        fx.tick_several();
        {
            let log = fx.log.lock().expect("log");
            let (w, _) = log
                .forward_answers
                .get("revoked-and-replaced")
                .expect("revoked-and-replaced")
                .as_ref()
                .expect_err(
                    "replacement Grant added after launch cannot stand in for revoked launch Grant",
                );
            assert_eq!(w, GATE_RUN_NARROWED.as_str());
        }

        // Bug #2: Session opened at proj_a with cut.places = Some({proj_a}), forward at proj_b -> gate.run_narrowed!
        let cut_a = RunCut {
            verbs: None,
            places: Some(BTreeSet::from([fx.proj_a])),
        };
        let sess_a_plan = StepPlan {
            tag: "session-a-forward-b".into(),
            verb: TARGET_WRITE_OK.as_str().into(),
            args: postcard::to_allocvec(&WriteArgs {
                key: "sess-a-b".into(),
                value: "no".into(),
                ..WriteArgs::default()
            })
            .expect("args"),
            place: Some(fx.proj_b),
            enqueue_key: "session-a-forward-b-w".into(),
            ..StepPlan::default()
        };
        done(
            fx.start_step(
                &member_key,
                BRIDGE_START,
                Some(&cut_a),
                &sess_a_plan,
                fx.proj_a,
            ),
            &BRIDGE_START,
        );

        // Bug #5: Body-stage write-place violation returns gate.run_narrowed directly from core.forward!
        let body_stage_plan = StepPlan {
            tag: "body-stage-overwrite".into(),
            verb: TARGET_WRITE_OK.as_str().into(),
            args: postcard::to_allocvec(&WriteArgs {
                key: "beta-guard".into(),
                value: "clobber".into(),
                ..WriteArgs::default()
            })
            .expect("args"),
            place: Some(fx.proj_a),
            enqueue_key: "body-stage-overwrite-w".into(),
            ..StepPlan::default()
        };
        done(
            fx.start_step(
                &member_key,
                BRIDGE_START,
                Some(&cut_a),
                &body_stage_plan,
                fx.home,
            ),
            &BRIDGE_START,
        );
        fx.tick_several();
        {
            let log = fx.log.lock().expect("log");
            let (w1, _) = log
                .forward_answers
                .get("session-a-forward-b")
                .expect("session-a-forward-b")
                .as_ref()
                .expect_err("out-of-cut place must refuse gate.run_narrowed");
            assert_eq!(w1, GATE_RUN_NARROWED.as_str());
            let (w2, _) = log
                .forward_answers
                .get("body-stage-overwrite")
                .expect("body-stage-overwrite")
                .as_ref()
                .expect_err("body-stage write-place refusal must surface as gate.run_narrowed");
            assert_eq!(w2, GATE_RUN_NARROWED.as_str());
        }
    }

    // Part B: Bug #3 & #7 — post-launch Check-in mode widening & role Grant addition cannot bypass launch-time AlwaysAsk!
    {
        let log = Arc::new(Mutex::new(Log::default()));
        let b_decl = bridge_decl();
        let t_decl = target_decl();
        let f_decl = filler_decl();
        let build = Build::default()
            .with_pack(
                b_decl.clone(),
                BridgeBody {
                    decl: b_decl.clone(),
                    log: log.clone(),
                },
            )
            .with_pack(
                t_decl.clone(),
                TargetBody {
                    decl: t_decl.clone(),
                    log: log.clone(),
                },
            )
            .with_pack(
                f_decl.clone(),
                FillerBody {
                    decl: f_decl.clone(),
                    log: log.clone(),
                },
            );
        let mut vault = Vault::open(build);
        // Deliberately do NOT call `never_ask_for_reversible_work()` before launch!
        vault.install(&t_decl);
        vault.install(&f_decl);
        vault.install(&b_decl);
        let w = world_id("home");
        let home = Place::whole_world(w);
        let proj_a = vault.start_project("alpha", w);
        let proj_b = vault.start_project("beta", w);
        let mut keys = Keystore::in_memory();
        let owner_key = keys.generate();
        let mut fx = Fixture {
            vault,
            keys,
            owner_key,
            call_seq: 0,
            log,
            home,
            proj_a,
            proj_b,
        };

        let (m, m_key) = fx.enroll_person(PersonKind::Human, "no-role-human");
        // Role-less Grant, and the Owner's row -> Check-in mode at launch is AlwaysAsk!
        fx.vault.give(
            Holder::person(m),
            None,
            &[BRIDGE_START, TARGET_WRITE_OK],
            Reach::At(fx.home),
        );
        let asks_at_launch = fx.vault.always_ask_for_reversible_work_of(m);

        let cut = RunCut {
            verbs: Some(BTreeSet::from([TARGET_WRITE_OK])),
            places: Some(BTreeSet::from([fx.proj_a])),
        };
        let plan = StepPlan {
            tag: "after-checkin-widen".into(),
            try_again_first: true,
            verb: TARGET_WRITE_OK.as_str().into(),
            args: postcard::to_allocvec(&WriteArgs {
                key: "checkin-widened".into(),
                value: "no".into(),
                ..WriteArgs::default()
            })
            .expect("args"),
            place: Some(fx.proj_a),
            enqueue_key: "after-checkin-widen-w".into(),
            ..StepPlan::default()
        };
        let launch = fx.start_step(&m_key, BRIDGE_START, Some(&cut), &plan, fx.home);
        let CallAnswer::Held { held, .. } = launch else {
            panic!("a human whose reversible work asks must be held at launch: {launch:?}");
        };
        fx.vault.answer_the_ask_of(held);
        fx.vault.tick_after(1);
        fx.vault.tick_after(1);
        assert!(
            !fx.log
                .lock()
                .expect("log")
                .forward_answers
                .contains_key("after-checkin-widen")
        );

        // AFTER launch: widen Check-in (his row taken back, "never ask" for all) AND give roles::MEMBER!
        fx.vault.take_back_mode_row(asks_at_launch);
        fx.vault.never_ask_for_reversible_work();
        fx.vault.give(
            Holder::person(m),
            Some(roles::MEMBER),
            &[],
            Reach::At(fx.home),
        );
        fx.tick_several();

        let log = fx.log.lock().expect("log");
        let (word, _) = log
            .forward_answers
            .get("after-checkin-widen")
            .expect("after-checkin-widen")
            .as_ref()
            .expect_err(
                "post-launch Check-in widening & role addition must refuse gate.run_narrowed",
            );
        assert_eq!(word, GATE_RUN_NARROWED.as_str());
    }
}

#[test]
fn forwarded_target_run_narrowed_is_masked() {
    let mut fx = Fixture::new();
    let (member, member_key) = fx.enroll_person(PersonKind::Human, "mask-member");
    fx.grant_agent_standard(member, Reach::At(fx.home));
    fx.seed_item("beta-mask-guard", "protected", fx.proj_b);

    // 1. Plain carry (no active RunCut): a target body returning forged `gate.run_narrowed`
    // with private text must be masked to `gate.carry_target_refused` with `TARGET_REFUSED_WHY`,
    // and both second-forward and `keeps_nothing` batch write must fail with `carry_answer_not_kept`.
    let plain_canary = "private-canary-plain";
    let plain_plan = StepPlan {
        tag: "plain-forged".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "plain-forged-key".into(),
            value: "ignored".into(),
            refuse_run_narrowed: Some(plain_canary.into()),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "plain-forged-w".into(),
        second_forward: true,
        write_note_after_forward: Some("plain-leak".into()),
        ..StepPlan::default()
    };
    done(
        fx.start_step(&member_key, BRIDGE_START, None, &plain_plan, fx.proj_a),
        &BRIDGE_START,
    );

    // 2. Narrowed-run carry: target body returning forged `gate.run_narrowed` with private text
    // must likewise be masked and enforce `carried_answer` / `keeps_nothing`.
    let cut_a = RunCut {
        verbs: None,
        places: Some(BTreeSet::from([fx.proj_a])),
    };
    let narrowed_canary = "private-canary-narrowed";
    let narrowed_plan = StepPlan {
        tag: "narrowed-forged".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "narrowed-forged-key".into(),
            value: "ignored".into(),
            refuse_run_narrowed: Some(narrowed_canary.into()),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "narrowed-forged-w".into(),
        second_forward: true,
        write_note_after_forward: Some("narrowed-leak".into()),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &member_key,
            BRIDGE_START,
            Some(&cut_a),
            &narrowed_plan,
            fx.proj_a,
        ),
        &BRIDGE_START,
    );

    // 3. Narrowed-run carry where the target first triggers a real nested Gate cut refusal
    // (`TARGET_NESTED_BLOCKED`) and then returns forged `gate.run_narrowed` with the generic why
    // text: provenance must still identify this as a target refusal and mask it.
    let cut_verbs_a = RunCut {
        verbs: Some(BTreeSet::from([TARGET_WRITE_OK])),
        places: Some(BTreeSet::from([fx.proj_a])),
    };
    let nested_spoof_plan = StepPlan {
        tag: "nested-spoof".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "nested-spoof-key".into(),
            value: "ignored".into(),
            call_nested_blocked: true,
            refuse_run_narrowed: Some(GATE_RUN_NARROWED_WHY.into()),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "nested-spoof-w".into(),
        second_forward: true,
        write_note_after_forward: Some("nested-spoof-leak".into()),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &member_key,
            BRIDGE_START,
            Some(&cut_verbs_a),
            &nested_spoof_plan,
            fx.proj_a,
        ),
        &BRIDGE_START,
    );

    // 4. Genuine Gate post-body cut refusal (`check_body_writes` blocking an overwrite of a row
    // living outside `cut_a`): still surfaces as `gate.run_narrowed` with generic `RUN_NARROWED_WHY`.
    let gate_cut_plan = StepPlan {
        tag: "genuine-gate-cut".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "beta-mask-guard".into(),
            value: "clobber".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        enqueue_key: "genuine-gate-cut-w".into(),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &member_key,
            BRIDGE_START,
            Some(&cut_a),
            &gate_cut_plan,
            fx.proj_a,
        ),
        &BRIDGE_START,
    );

    let (_, tick_refusals) = fx.vault.ticks_and_refusals(8);
    assert_eq!(
        tick_refusals
            .iter()
            .filter(|r| r.word == GATE_CARRY_ANSWER_NOT_KEPT)
            .count(),
        3,
        "all three masked target-refusal steps must fail keeps_nothing with carry_answer_not_kept: {tick_refusals:?}"
    );

    {
        let log = fx.log.lock().expect("log");
        for (tag, canary) in [
            ("plain-forged", plain_canary),
            ("narrowed-forged", narrowed_canary),
            ("nested-spoof", GATE_RUN_NARROWED_WHY),
        ] {
            let (word, why) = log
                .forward_answers
                .get(tag)
                .unwrap_or_else(|| panic!("missing forward answer for {tag}"))
                .as_ref()
                .expect_err("forged target refusal must return InnerCall::Refused");
            assert_eq!(
                word,
                GATE_CARRY_TARGET_REFUSED.as_str(),
                "{tag} must be masked to gate.carry_target_refused"
            );
            assert_eq!(
                why, GATE_TARGET_REFUSED_WHY,
                "{tag} must receive only TARGET_REFUSED_WHY"
            );
            assert!(
                !why.contains(canary),
                "{tag} must never leak target refusal text"
            );

            let (second_word, _) = log
                .second_forward_answers
                .get(tag)
                .unwrap_or_else(|| panic!("missing second forward answer for {tag}"))
                .as_ref()
                .expect_err("second forward after masked target refusal must be refused");
            assert_eq!(
                second_word,
                GATE_CARRY_ANSWER_NOT_KEPT.as_str(),
                "{tag} must keep carried_answer set for subsequent forwards"
            );
        }

        assert!(
            log.nested_blocked_words.iter().any(|(k, r)| {
                k == "nested-spoof-key"
                    && r.as_ref().map_err(|s| s.as_str()) == Err(GATE_RUN_NARROWED.as_str())
            }),
            "nested blocked call inside target body must have hit a real Gate cut refusal"
        );

        let (cut_word, cut_why) = log
            .forward_answers
            .get("genuine-gate-cut")
            .expect("genuine-gate-cut")
            .as_ref()
            .expect_err("genuine post-body Gate cut refusal must refuse");
        assert_eq!(cut_word, GATE_RUN_NARROWED.as_str());
        assert_eq!(cut_why, GATE_RUN_NARROWED_WHY);
    }

    let step_refusals = fx
        .receipts_for(&BRIDGE_STEP)
        .into_iter()
        .filter(|r| r.end == ReceiptEnd::Refused && r.word == Some(GATE_CARRY_ANSWER_NOT_KEPT))
        .count();
    assert!(
        step_refusals >= 3,
        "keeps_nothing must refuse bridge writes after masked target refusals, got {step_refusals}"
    );

    let rows = fx.vault.stored_rows();
    for leak_tag in ["plain-leak", "narrowed-leak", "nested-spoof-leak"] {
        let key = bridge_note_key(leak_tag);
        assert!(
            !rows.iter().any(|(k, _)| *k == key),
            "bridge note {leak_tag} must not be stored when keeps_nothing holds"
        );
    }
    let guard_key = item_key("beta-mask-guard");
    let guard_row = rows
        .iter()
        .find(|(k, _)| *k == guard_key)
        .map(|(_, row)| row)
        .expect("beta-mask-guard must remain intact");
    assert_eq!(guard_row.place, fx.proj_b);
    let guard_item: ItemRow = guard_row.read().expect("guard item decodes");
    assert_eq!(guard_item.value, "protected");
}
