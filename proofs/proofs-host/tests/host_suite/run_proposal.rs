//! End-to-end base-host proofs for scoped run proposals (`gate-keeps-a-run-proposal`).
//!
//! Exercises `RunCut::propose_writes`, `RunCut::propose_only` (canonical `memory.archive`),
//! immutable `FrozenOrigin::RunBound` across `gate.held` and `gate.waiting`, post-completion
//! single-use approval across `Vault::reopen()`, Check-in self-answer lineage exclusions,
//! bridge held-answer isolation, and preservation of stronger Check-in judgements.

use core_checkin::{AskRow, ProofKind, Reply};
use core_gate::core_body::part_a::memory as memory_verbs;
use core_gate::core_body::part_b::{
    checkin as checkin_verbs, grant as grant_verbs, machine as machine_verbs,
    people as people_verbs,
};
use core_gate::types::{CallAnswer, CallId, CallReq, Receipt, ReceiptEnd};
use core_grant::Reach;
use core_grant::fold::TakeBack;
use core_machine::MachineId;
use core_machine::acts::AgentNamed;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::body::{AgentRun, EnqueueWork, NextMove, WorkTry};
use core_pack_api::carry::{CarryDecl, CarryLive, Narrowing, RunCut};
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, Callers, CompiledBody, CoreCalls, Declaration,
    EffectDecl, GrantAsked, HookOutcome, HookPoint, InnerCall, Pin, PlaceFrom, Undo, VerbDecl,
    VerbPattern, Version, WorkDecl,
};
use core_people::acts::{KeyClass, PURPOSE_KEY_POSSESSION, possession_message};
use core_people::{PersonId, PersonKind, Presented};
use core_secret::{KeyHandle, Keystore};
use proofs_host::{Build, Vault, decode, done, refused};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

const BRIDGE_PACK: Name = Name::new("propbridge");
const BRIDGE_START: Name = Name::new("propbridge.start");
const BRIDGE_WAIT_START: Name = Name::new("propbridge.wait_start");
const BRIDGE_STEP: Name = Name::new("propbridge.step");
const BRIDGE_EFF: Name = Name::new("propbridge.work");
const BRIDGE_NOTE_KIND: Name = Name::new("propbridge.note");
const BRIDGE_NOTE_TABLE: Name = Name::new("propbridge.note");

const TARGET_PACK: Name = Name::new("proptarget");
const TARGET_NOTE_KIND: Name = Name::new("proptarget.note");
const TARGET_NOTE_TABLE: Name = Name::new("proptarget.note");
const TARGET_ENTITY_KIND: Name = Name::new("proptarget.doc");
const TARGET_WRITE_OK: Name = Name::new("proptarget.write_ok");
const TARGET_WRITE_SECOND: Name = Name::new("proptarget.write_second");
const TARGET_WRITE_BLOCKED: Name = Name::new("proptarget.write_blocked");
const TARGET_WRITE_ONE_WAY: Name = Name::new("proptarget.write_one_way");
const TARGET_READ_NOTE: Name = Name::new("proptarget.read_note");
const TARGET_CHILD_WORK: Name = Name::new("proptarget.child_work");
const TARGET_EFF: Name = Name::new("proptarget.write");
const TARGET_GUARDED_EFF: Name = Name::new("proptarget.guarded");

const GATE_RUN_NARROWED: Name = Name::new("gate.run_narrowed");
const GATE_CARRY_ANSWER_NOT_KEPT: Name = Name::new("gate.carry_answer_not_kept");
const GATE_CARRY_SESSION_ENDED: Name = Name::new("gate.carry_session_ended");
const GATE_ENVELOPE_CHANGED: Name = Name::new("gate.envelope_changed");

fn world_id(name: &str) -> Id {
    Id::of(
        Purpose::new("proofs.run_proposal.world"),
        &[name.as_bytes()],
    )
}

fn note_key(tag: &str) -> RowKey {
    RowKey::new(TARGET_NOTE_TABLE, tag.as_bytes().to_vec())
}

fn bridge_note_key(tag: &str) -> RowKey {
    RowKey::new(BRIDGE_NOTE_TABLE, tag.as_bytes().to_vec())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct NoteRow {
    tag: String,
    value: String,
    run_id: Option<Id>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct WriteArgs {
    key: String,
    value: String,
    #[serde(default)]
    call_nested_second: Option<String>,
    #[serde(default)]
    wait_on_nested_second: Option<String>,
    #[serde(default)]
    call_nested_blocked: bool,
    #[serde(default)]
    try_fresh_forward: bool,
    #[serde(default)]
    enqueue_child_key: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct StepPlan {
    tag: String,
    enqueue_key: String,
    verb: String,
    args: Vec<u8>,
    #[serde(default)]
    binds: Vec<RowKey>,
    #[serde(default)]
    place: Option<Place>,
    #[serde(default)]
    second_forward: bool,
    #[serde(default)]
    write_note_after_forward: Option<String>,
    #[serde(default)]
    wait_inner_key: Option<String>,
}

#[derive(Default)]
struct Log {
    forward_answers: BTreeMap<String, Result<Vec<u8>, (String, String)>>,
    second_forward_answers: BTreeMap<String, Result<Vec<u8>, (String, String)>>,
    target_agent_runs: BTreeMap<String, Option<AgentRun>>,
    nested_results: BTreeMap<String, String>,
    fresh_forward_results: BTreeMap<String, String>,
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
    let form = Name::new("propbridge.form");
    let start = VerbDecl::write(
        BRIDGE_START,
        form.clone(),
        form.clone(),
        core_checkin::classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[BRIDGE_EFF],
    );
    let wait_start = VerbDecl::write(
        BRIDGE_WAIT_START,
        form.clone(),
        form.clone(),
        core_checkin::classes::REVERSIBLE_WORK,
        Undo::Unstated,
        &[BRIDGE_EFF],
    );
    let step = VerbDecl {
        callers: Callers::CoreOnly,
        ..VerbDecl::write(
            BRIDGE_STEP,
            form.clone(),
            form,
            core_checkin::classes::STANDING_GRANT_WORK,
            Undo::Unstated,
            &[BRIDGE_EFF],
        )
    };
    d.verbs = vec![start, wait_start, step];
    d.work = vec![WorkDecl::new(BRIDGE_STEP).may_be_taken_again(&[])];
    d.carries = vec![
        CarryDecl {
            entry: BRIDGE_START,
            targets: vec![
                VerbPattern::Under(TARGET_PACK),
                VerbPattern::Exact(memory_verbs::ARCHIVE),
            ],
            live: CarryLive::Run,
            reads_only: false,
        },
        CarryDecl {
            entry: BRIDGE_WAIT_START,
            targets: vec![
                VerbPattern::Under(TARGET_PACK),
                VerbPattern::Exact(memory_verbs::ARCHIVE),
            ],
            live: CarryLive::Run,
            reads_only: false,
        },
    ];
    d.grant_asked = GrantAsked {
        powers: [
            powers::READ,
            powers::WORK,
            BRIDGE_START,
            BRIDGE_WAIT_START,
            BRIDGE_STEP,
            TARGET_WRITE_ONE_WAY,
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
        if *name == BRIDGE_START {
            let plan: StepPlan = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, "bad plan"))?;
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
        if *name == BRIDGE_WAIT_START {
            let plan: StepPlan = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, "bad wait plan"))?;
            if let Some(wait_key) = &plan.wait_inner_key {
                let inner_frame = ActInput {
                    place: plan.place,
                    args: postcard::to_allocvec(&WriteArgs {
                        key: wait_key.clone(),
                        value: "pre-launch-wait".into(),
                        ..WriteArgs::default()
                    })
                    .expect("wait args"),
                    ..ActInput::default()
                }
                .encode();
                match core.call_verb(&TARGET_WRITE_ONE_WAY, &inner_frame) {
                    InnerCall::Held(held) => {
                        return Ok(Answer {
                            waits_on: Some(held),
                            ..Answer::default()
                        });
                    }
                    InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
                    InnerCall::Refused(r) => return Err(r),
                }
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
            let verb = Name::parse(&plan.verb).expect("valid verb name");
            let fwd_input = ActInput {
                place: plan.place,
                args: plan.args.clone(),
                binds: plan.binds.clone(),
                ..ActInput::default()
            }
            .encode();
            let narrowing = Narrowing {
                verbs: None,
                place: plan.place,
            };
            let outcome = match core.forward(&verb, &fwd_input, &narrowing) {
                InnerCall::Done(bytes) => Ok(bytes),
                InnerCall::Refused(r) => Err((r.word.as_str().to_string(), r.why)),
                InnerCall::Held(h) => Err(("held".into(), format!("{}", h.0))),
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
                    InnerCall::Held(h) => Err(("held".into(), format!("{}", h.0))),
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
                    &NoteRow {
                        tag: note_tag,
                        value: "leaked-held".into(),
                        run_id: None,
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
        KindDecl::new(TARGET_NOTE_KIND, TARGET_NOTE_TABLE, Shape::Table)
            .read_by(ReaderRule::AnyoneInThePlace),
        KindDecl::new(
            TARGET_ENTITY_KIND,
            TABLE_ENTITY,
            Shape::Entity { document: None },
        ),
    ];
    d.effects = vec![
        EffectDecl {
            name: TARGET_EFF,
            guarded: false,
        },
        EffectDecl {
            name: TARGET_GUARDED_EFF,
            guarded: true,
        },
    ];
    let form = Name::new("proptarget.form");
    let rev = core_checkin::classes::REVERSIBLE_WORK;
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
    let one_way = VerbDecl {
        place: PlaceFrom::Input,
        ..VerbDecl::write(
            TARGET_WRITE_ONE_WAY,
            form.clone(),
            form.clone(),
            core_checkin::classes::OUTBOUND_SEND,
            Undo::OneWay,
            &[TARGET_GUARDED_EFF],
        )
    };
    d.verbs = vec![
        w_input(TARGET_WRITE_OK),
        w_input(TARGET_WRITE_SECOND),
        w_input(TARGET_WRITE_BLOCKED),
        one_way,
        VerbDecl {
            place: PlaceFrom::Input,
            ..VerbDecl::read(TARGET_READ_NOTE, form.clone(), form.clone())
        },
        VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(
                TARGET_CHILD_WORK,
                form.clone(),
                form,
                core_checkin::classes::STANDING_GRANT_WORK,
                Undo::Unstated,
                &[TARGET_EFF],
            )
        },
    ];
    d.work = vec![WorkDecl::new(TARGET_CHILD_WORK).may_be_taken_again(&[])];
    d.grant_asked = GrantAsked {
        powers: [
            powers::READ,
            powers::WORK,
            TARGET_WRITE_OK,
            TARGET_WRITE_SECOND,
            TARGET_WRITE_BLOCKED,
            TARGET_WRITE_ONE_WAY,
            TARGET_READ_NOTE,
            TARGET_CHILD_WORK,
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
        if *name == TARGET_CHILD_WORK {
            let tr = WorkTry::read(input)?;
            let tag = String::from_utf8(tr.bytes).expect("child tag");
            let row = NoteRow {
                tag: tag.clone(),
                value: "child-work-wrote".into(),
                run_id: core.agent_run().map(|r| r.id),
            };
            return Ok(Answer {
                batch: Batch::new().put(Draft::of(
                    note_key(&tag),
                    TARGET_NOTE_KIND,
                    cx.place,
                    &row,
                )),
                next: NextMove::Done,
                ..Answer::default()
            });
        }
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, "bad target frame"))?;
        if *name == TARGET_READ_NOTE {
            let tag: String = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, "bad read key"))?;
            let found = view
                .get(&note_key(&tag))
                .and_then(|row| row.read::<NoteRow>())
                .map(|r| r.value);
            return Ok(Answer {
                output: postcard::to_allocvec(&found).expect("encodes"),
                ..Answer::default()
            });
        }
        let args: WriteArgs = postcard::from_bytes(&frame.args)
            .map_err(|_| Refusal::new(core_pack_api::words::INPUT_FRAME, "bad write args"))?;
        let agent_run = core.agent_run();
        self.log
            .lock()
            .expect("log")
            .target_agent_runs
            .insert(args.key.clone(), agent_run.clone());

        if args.call_nested_blocked {
            let nested_in = ActInput {
                place: Some(cx.place),
                args: postcard::to_allocvec(&WriteArgs {
                    key: format!("{}-blocked", args.key),
                    value: "blocked".into(),
                    ..WriteArgs::default()
                })
                .expect("args"),
                ..ActInput::default()
            }
            .encode();
            let res = core.call_verb(&TARGET_WRITE_BLOCKED, &nested_in);
            let label = match res {
                InnerCall::Done(_) => "done".into(),
                InnerCall::Held(_) => "held".into(),
                InnerCall::Refused(r) => r.word.as_str().to_string(),
                InnerCall::DoneNotAtHand(_) => "not_at_hand".into(),
            };
            self.log
                .lock()
                .expect("log")
                .nested_results
                .insert(args.key.clone(), label);
        }

        if let Some(nested_key) = &args.call_nested_second {
            let nested_in = ActInput {
                place: Some(cx.place),
                args: postcard::to_allocvec(&WriteArgs {
                    key: nested_key.clone(),
                    value: "nested-second".into(),
                    ..WriteArgs::default()
                })
                .expect("args"),
                ..ActInput::default()
            }
            .encode();
            let res = core.call_verb(&TARGET_WRITE_SECOND, &nested_in);
            let label = match res {
                InnerCall::Done(_) => "done".into(),
                InnerCall::Held(_) => "held".into(),
                InnerCall::Refused(r) => r.word.as_str().to_string(),
                InnerCall::DoneNotAtHand(_) => "not_at_hand".into(),
            };
            self.log
                .lock()
                .expect("log")
                .nested_results
                .insert(nested_key.clone(), label);
        }

        if let Some(wait_key) = &args.wait_on_nested_second {
            let nested_in = ActInput {
                place: Some(cx.place),
                args: postcard::to_allocvec(&WriteArgs {
                    key: wait_key.clone(),
                    value: "waited-second".into(),
                    ..WriteArgs::default()
                })
                .expect("args"),
                ..ActInput::default()
            }
            .encode();
            match core.call_verb(&TARGET_WRITE_SECOND, &nested_in) {
                InnerCall::Held(held) => {
                    return Ok(Answer {
                        waits_on: Some(held),
                        ..Answer::default()
                    });
                }
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
                InnerCall::Refused(r) => return Err(r),
            }
        }

        if args.try_fresh_forward {
            let fwd_in = ActInput {
                place: Some(cx.place),
                args: postcard::to_allocvec(&WriteArgs {
                    key: format!("{}-fresh-fwd", args.key),
                    value: "should-not-forward".into(),
                    ..WriteArgs::default()
                })
                .expect("args"),
                ..ActInput::default()
            }
            .encode();
            let res = core.forward(&TARGET_WRITE_SECOND, &fwd_in, &Narrowing::default());
            let label = match res {
                InnerCall::Done(_) => "done".into(),
                InnerCall::Held(_) => "held".into(),
                InnerCall::Refused(r) => r.word.as_str().to_string(),
                InnerCall::DoneNotAtHand(_) => "not_at_hand".into(),
            };
            self.log
                .lock()
                .expect("log")
                .fresh_forward_results
                .insert(args.key.clone(), label);
        }

        let row = NoteRow {
            tag: args.key.clone(),
            value: args.value,
            run_id: agent_run.map(|r| r.id),
        };
        let work = args
            .enqueue_child_key
            .map(|k| {
                vec![EnqueueWork {
                    kind: TARGET_CHILD_WORK,
                    key: k.as_bytes().to_vec(),
                    bytes: k.into_bytes(),
                }]
            })
            .unwrap_or_default();
        Ok(Answer {
            output: postcard::to_allocvec(&row).expect("row encodes"),
            batch: Batch::new().put(Draft::of(
                note_key(&args.key),
                TARGET_NOTE_KIND,
                cx.place,
                &row,
            )),
            work,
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

struct Fixture {
    vault: Vault,
    keys: Keystore,
    owner_key: KeyHandle,
    call_seq: u64,
    log: SharedLog,
    home: Place,
    proj_a: Place,
    proj_b: Place,
    bridge_pin: Pin,
}

impl Fixture {
    fn new() -> Fixture {
        let log = Arc::new(Mutex::new(Log::default()));
        let b_decl = bridge_decl();
        let t_decl = target_decl();
        let bridge_pin = b_decl.pin();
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
            );
        let mut vault = Vault::open(build);
        vault.never_ask_for_reversible_work();
        vault.install(&t_decl);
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
            bridge_pin,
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

    fn next_call_id(&mut self) -> CallId {
        self.vault.machine.later(10);
        self.call_seq += 1;
        CallId::of(&[b"run_proposal_test_call", &self.call_seq.to_le_bytes()])
    }

    fn call_raw(
        &mut self,
        key: &KeyHandle,
        verb: Name,
        input: Vec<u8>,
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
            for_whom: None,
            place,
        })
    }

    fn start_step(
        &mut self,
        key: &KeyHandle,
        entry: Name,
        cut: Option<&RunCut>,
        plan: &StepPlan,
        place: Place,
    ) -> CallAnswer {
        let act_input = ActInput {
            args: postcard::to_allocvec(plan).expect("plan encodes"),
            ..ActInput::default()
        };
        let bytes = match cut {
            Some(c) => c.frame(&act_input),
            None => act_input.encode(),
        };
        self.call_raw(key, entry, bytes, place)
    }

    fn put_doc(&mut self, origin: &str, label: &str, place: Place) -> RowKey {
        let frame = ActInput {
            place: Some(place),
            args: postcard::to_allocvec(&memory_verbs::PutEntityInput {
                kind: TARGET_ENTITY_KIND,
                origin: origin.as_bytes().to_vec(),
                label: label.into(),
                fields: BTreeMap::new(),
                level: 0,
                written_from: Vec::new(),
            })
            .expect("entity input"),
            ..ActInput::default()
        };
        let (bytes, _) = done(
            self.vault
                .owner_frame(memory_verbs::PUT_ENTITY, frame, place),
            &memory_verbs::PUT_ENTITY,
        );
        decode(&bytes)
    }

    fn doc_visible(&mut self, key: &RowKey, place: Place) -> Option<Id> {
        let frame = ActInput {
            args: postcard::to_allocvec(key).expect("key"),
            ..ActInput::default()
        };
        let (bytes, _) = done(
            self.vault.owner_frame(memory_verbs::READ_ROW, frame, place),
            &memory_verbs::READ_ROW,
        );
        let seen: Option<memory_verbs::SeenRow> = decode(&bytes);
        seen.map(|s| s.row.version())
    }

    fn open_asks_for(&mut self, key: &KeyHandle) -> Vec<checkin_verbs::OpenAskSeen> {
        let input = ActInput::default().encode();
        let (bytes, _) = done(
            self.call_raw(key, checkin_verbs::OPEN_ASKS, input, self.home),
            &checkin_verbs::OPEN_ASKS,
        );
        decode(&bytes)
    }

    fn answer_ask(
        &mut self,
        key: &KeyHandle,
        ask: core_checkin::AskId,
        reply: Reply,
        effect: Id,
    ) -> CallAnswer {
        let input = ActInput {
            args: postcard::to_allocvec(&checkin_verbs::AnswerArgs {
                ask,
                reply,
                proof: ProofKind::ConfirmByHand,
                effect,
            })
            .expect("answer args"),
            ..ActInput::default()
        }
        .encode();
        self.call_raw(key, checkin_verbs::ANSWER, input, self.home)
    }

    fn tick_several(&mut self) -> (Vec<Receipt>, Vec<Refusal>) {
        self.vault.ticks_and_refusals(8)
    }

    fn read_note(&mut self, tag: &str) -> Option<NoteRow> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        rows.into_iter()
            .find(|(k, _)| *k == note_key(tag))
            .and_then(|(_, row)| row.read::<NoteRow>())
    }

    fn read_bridge_note(&mut self, tag: &str) -> Option<NoteRow> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        rows.into_iter()
            .find(|(k, _)| *k == bridge_note_key(tag))
            .and_then(|(_, row)| row.read::<NoteRow>())
    }

    fn stored_asks(&mut self) -> Vec<AskRow> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        rows.into_iter()
            .filter(|(k, _)| k.table == core_checkin::TABLE_ASK)
            .filter_map(|(_, row)| row.read::<AskRow>())
            .collect()
    }

    fn held_count(&mut self) -> usize {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        rows.into_iter()
            .filter(|(k, _)| k.table == core_gate::kinds::TABLE_HELD)
            .count()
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

    fn grant_agent(&mut self, agent: PersonId, extra_powers: &[Name], reach: Reach) {
        let mut all = vec![
            powers::READ,
            powers::WORK,
            BRIDGE_START,
            BRIDGE_WAIT_START,
            TARGET_WRITE_OK,
            TARGET_WRITE_SECOND,
            TARGET_WRITE_ONE_WAY,
            TARGET_READ_NOTE,
            TARGET_CHILD_WORK,
            checkin_verbs::ANSWER,
        ];
        all.extend_from_slice(extra_powers);
        self.vault.give(Holder::person(agent), None, &all, reach);
    }

    fn revoke_all_grants_of(&mut self, person: PersonId) {
        let shown: grant_verbs::Shown =
            self.vault
                .owner(grant_verbs::SHOW, &(), core_vault::log::log_place());
        let holder = Holder::person(person);
        for (grant, state) in shown.grants {
            if grant.holder == holder && state == core_grant::GrantState::Standing {
                let ans = self.vault.owner_answer(
                    grant_verbs::TAKE_BACK,
                    &TakeBack { grant: grant.id },
                    core_vault::log::log_place(),
                );
                self.vault.done_or_confirmed(ans, &grant_verbs::TAKE_BACK);
            }
        }
    }
}

#[test]
fn one_proposal_under_the_same_run() {
    let mut fx = Fixture::new();
    let (agent, agent_key) = fx.enroll_person(PersonKind::Agent, "proposer-agent");
    fx.name_agent_on_this_machine(agent);
    fx.grant_agent(agent, &[powers::ARCHIVE], Reach::At(fx.home));

    let doc_ctrl = fx.put_doc("doc-ctrl", "control", fx.proj_a);
    let doc_a = fx.put_doc("doc-a", "subject-a", fx.proj_a);
    let doc_a_ver = fx
        .doc_visible(&doc_a, fx.proj_a)
        .expect("doc_a stands before proposal");

    // 0. Unrestricted control: without `RunCut::proposals`, `memory.archive` applies directly.
    let ctrl_plan = StepPlan {
        tag: "ctrl-archive".into(),
        enqueue_key: "ctrl-archive-w".into(),
        verb: memory_verbs::ARCHIVE.as_str().into(),
        args: postcard::to_allocvec(&doc_ctrl).expect("key"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(&agent_key, BRIDGE_START, None, &ctrl_plan, fx.home),
        &BRIDGE_START,
    );
    fx.tick_several();
    assert!(
        fx.doc_visible(&doc_ctrl, fx.proj_a).is_none(),
        "control archive applied immediately without a proposal cut"
    );
    assert!(fx.open_asks_for(&fx.owner_key.clone()).is_empty());

    // 1. Row-bound proposal write (`propose_only(memory.archive, doc_a)`) beside an ordinary write
    //    and a read: ordinary write & read run immediately; `memory.archive(doc_a)` waits as one
    //    genuine Held proposal with one open ask naming `doc_a` at its frozen version.
    let mixed_cut = RunCut {
        verbs: Some(BTreeSet::from([
            TARGET_WRITE_OK,
            TARGET_READ_NOTE,
            memory_verbs::ARCHIVE,
        ])),
        places: Some(BTreeSet::from([fx.proj_a])),
        ..RunCut::default()
    }
    .propose_only(memory_verbs::ARCHIVE, doc_a.clone());

    let ord_plan = StepPlan {
        tag: "ordinary-beside".into(),
        enqueue_key: "ordinary-beside-w".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "ordinary-beside-row".into(),
            value: "written-now".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&mixed_cut),
            &ord_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    assert_eq!(
        fx.read_note("ordinary-beside-row").map(|r| r.value),
        Some("written-now".into()),
        "ordinary write beside propose_only applies immediately"
    );
    assert!(fx.open_asks_for(&fx.owner_key.clone()).is_empty());

    let read_plan = StepPlan {
        tag: "read-beside".into(),
        enqueue_key: "read-beside-w".into(),
        verb: TARGET_READ_NOTE.as_str().into(),
        args: postcard::to_allocvec(&"ordinary-beside-row".to_string()).expect("args"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&mixed_cut),
            &read_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    let read_bytes = fx
        .log
        .lock()
        .expect("log")
        .forward_answers
        .get("read-beside")
        .expect("read ran")
        .as_ref()
        .expect("read succeeded")
        .clone();
    assert_eq!(
        decode::<Option<String>>(&read_bytes),
        Some("written-now".into())
    );

    // 2. Propose `memory.archive(doc_a)` -> held, step completes normally, survives reopen,
    //    holder inspects open ask and DECLINES -> dropped, doc_a remains unarchived!
    let decline_plan = StepPlan {
        tag: "archive-decline".into(),
        enqueue_key: "archive-decline-w".into(),
        verb: memory_verbs::ARCHIVE.as_str().into(),
        args: postcard::to_allocvec(&doc_a).expect("key"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&mixed_cut),
            &decline_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    fx.vault.reopen();
    assert_eq!(
        fx.doc_visible(&doc_a, fx.proj_a),
        Some(doc_a_ver),
        "doc_a must not be archived while the proposal waits"
    );
    assert_eq!(fx.held_count(), 1, "exactly one held act stands");
    let owner_key = fx.owner_key.clone();
    let asks = fx.open_asks_for(&owner_key);
    assert_eq!(asks.len(), 1, "holder sees exactly one open ask");
    let ask = &asks[0];
    assert_eq!(ask.verb, Some(memory_verbs::ARCHIVE));
    assert_eq!(ask.asker, agent);
    assert!(
        ask.named
            .iter()
            .any(|n| n.key == doc_a && n.shown == Some(doc_a_ver)),
        "open ask shows frozen subject row and version: {:?}",
        ask.named
    );
    let archive_receipts = fx.receipts_for(&memory_verbs::ARCHIVE);
    assert!(
        archive_receipts.iter().any(|r| {
            r.end == ReceiptEnd::Held
                && r.actor == Holder::person(agent)
                && r.carried
                    .as_ref()
                    .is_some_and(|c| c.bridge == BRIDGE_PACK && c.pin == fx.bridge_pin)
        }),
        "genuine Held receipt carries actor, bridge, and pin"
    );

    // Agent cannot answer its own ask (CK-2); wrong effect is rejected (CK-4).
    let wrong_effect = Id::of(Purpose::new("proofs.run_proposal.wrong"), &[b"other"]);
    let bad_eff = refused(fx.answer_ask(&owner_key, ask.ask, Reply::ApproveOnce, wrong_effect));
    assert_eq!(bad_eff.word, core_checkin::words::OTHER_EFFECT);
    let self_ans = refused(fx.answer_ask(&agent_key, ask.ask, Reply::ApproveOnce, ask.effect));
    assert_eq!(self_ans.word, core_checkin::words::OWN_ASK);

    // Holder declines the ask -> after tick and reopen, doc_a is still unarchived and held row gone.
    done(
        fx.answer_ask(&owner_key, ask.ask, Reply::Deny, ask.effect),
        &checkin_verbs::ANSWER,
    );
    fx.tick_several();
    fx.vault.reopen();
    assert_eq!(fx.held_count(), 0, "declined proposal leaves gate.held");
    assert!(fx.open_asks_for(&owner_key).is_empty());
    assert_eq!(
        fx.doc_visible(&doc_a, fx.proj_a),
        Some(doc_a_ver),
        "declining the proposal leaves doc_a untouched"
    );
    let dropped_receipts = fx.receipts_for(&memory_verbs::ARCHIVE);
    assert!(
        dropped_receipts
            .iter()
            .any(|r| r.end == ReceiptEnd::Dropped && r.actor == Holder::person(agent)),
        "declined proposal records a Dropped receipt"
    );

    // 3. Separate run: holder gives matched independent yes, vault REOPENS before tick,
    //    tick applies ONLY the frozen act ONCE!
    let approve_plan = StepPlan {
        tag: "archive-approve".into(),
        enqueue_key: "archive-approve-w".into(),
        verb: memory_verbs::ARCHIVE.as_str().into(),
        args: postcard::to_allocvec(&doc_a).expect("key"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&mixed_cut),
            &approve_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    fx.vault.reopen();
    assert_eq!(fx.doc_visible(&doc_a, fx.proj_a), Some(doc_a_ver));
    let asks = fx.open_asks_for(&owner_key);
    assert_eq!(asks.len(), 1);
    let ask = &asks[0];

    // Verify real run id is bound in AskRow.run and AskRow.never_answers.
    let stored_ask = fx
        .stored_asks()
        .into_iter()
        .find(|a| a.id == ask.ask)
        .expect("stored ask");
    let run_id = stored_ask.run.expect("real run id bound on ask");
    assert!(stored_ask.never_answers.contains(&run_id));
    assert!(stored_ask.never_answers.contains(&agent.0));
    assert!(
        !stored_ask
            .never_answers
            .contains(&fx.vault.owner_person().0)
    );

    done(
        fx.answer_ask(&owner_key, ask.ask, Reply::ApproveOnce, ask.effect),
        &checkin_verbs::ANSWER,
    );
    // Reopen AFTER independent approval and BEFORE execution!
    fx.vault.reopen();
    let applied_before = fx
        .receipts_for(&memory_verbs::ARCHIVE)
        .into_iter()
        .filter(|r| r.end == ReceiptEnd::Applied)
        .count();
    fx.tick_several();
    fx.vault.reopen();
    assert!(
        fx.doc_visible(&doc_a, fx.proj_a).is_none(),
        "approved proposal applied memory.archive across reopen"
    );
    assert_eq!(fx.held_count(), 0);
    let applied_after: Vec<Receipt> = fx
        .receipts_for(&memory_verbs::ARCHIVE)
        .into_iter()
        .filter(|r| r.end == ReceiptEnd::Applied)
        .collect();
    assert_eq!(
        applied_after.len(),
        applied_before + 1,
        "approved proposal applied exactly once"
    );
    assert!(
        applied_after.last().is_some_and(|r| {
            r.actor == Holder::person(agent)
                && r.carried
                    .as_ref()
                    .is_some_and(|c| c.bridge == BRIDGE_PACK && c.pin == fx.bridge_pin)
        }),
        "applied receipt preserves frozen actor and carriage"
    );
    // Single-use: a conflicting answer on the settled ask is refused ALREADY_SETTLED, and
    // replaying the same yes + restoring doc_a + ticking across reopen never re-applies it.
    let conflict = refused(fx.answer_ask(&owner_key, ask.ask, Reply::Deny, ask.effect));
    assert_eq!(conflict.word, core_checkin::words::ALREADY_SETTLED);
    let restore_frame = ActInput {
        place: Some(fx.proj_a),
        args: postcard::to_allocvec(&doc_a).expect("key"),
        ..ActInput::default()
    };
    done(
        fx.vault
            .owner_frame(memory_verbs::RESTORE, restore_frame, fx.proj_a),
        &memory_verbs::RESTORE,
    );
    done(
        fx.answer_ask(&owner_key, ask.ask, Reply::ApproveOnce, ask.effect),
        &checkin_verbs::ANSWER,
    );
    fx.vault.reopen();
    fx.tick_several();
    assert!(
        fx.doc_visible(&doc_a, fx.proj_a).is_some(),
        "spent proposal must never re-apply after restore and reopen"
    );
    let applied_still = fx
        .receipts_for(&memory_verbs::ARCHIVE)
        .into_iter()
        .filter(|r| r.end == ReceiptEnd::Applied)
        .count();
    assert_eq!(applied_still, applied_after.len());

    // 4. All-writes floor (`RunCut::propose_writes()`): reads stay reads, ordinary writes wait!
    let all_writes_cut = RunCut {
        verbs: Some(BTreeSet::from([TARGET_WRITE_OK, TARGET_READ_NOTE])),
        places: Some(BTreeSet::from([fx.proj_a])),
        ..RunCut::default()
    }
    .propose_writes();

    let floor_read = StepPlan {
        tag: "floor-read".into(),
        enqueue_key: "floor-read-w".into(),
        verb: TARGET_READ_NOTE.as_str().into(),
        args: postcard::to_allocvec(&"ordinary-beside-row".to_string()).expect("args"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&all_writes_cut),
            &floor_read,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    assert!(fx.open_asks_for(&owner_key).is_empty(), "read never waits");

    let floor_write = StepPlan {
        tag: "floor-write".into(),
        enqueue_key: "floor-write-w".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "floor-write-row".into(),
            value: "proposed-floor".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&all_writes_cut),
            &floor_write,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    fx.vault.reopen();
    assert!(
        fx.read_note("floor-write-row").is_none(),
        "propose_writes holds ordinary write before mutation"
    );
    let asks = fx.open_asks_for(&owner_key);
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].verb, Some(TARGET_WRITE_OK));
    done(
        fx.answer_ask(&owner_key, asks[0].ask, Reply::ApproveOnce, asks[0].effect),
        &checkin_verbs::ANSWER,
    );
    fx.vault.reopen();
    fx.tick_several();
    assert_eq!(
        fx.read_note("floor-write-row").map(|r| r.value),
        Some("proposed-floor".into()),
        "approved propose_writes act applies across reopen"
    );
}

#[test]
fn exclusion_absent_authority_and_unsupported_shapes_give_no_ask() {
    let mut fx = Fixture::new();
    let (agent, agent_key) = fx.enroll_person(PersonKind::Agent, "excl-agent");
    fx.name_agent_on_this_machine(agent);
    fx.grant_agent(agent, &[powers::ARCHIVE], Reach::At(fx.home));

    let doc_a = fx.put_doc("excl-a", "a", fx.proj_a);
    let doc_b = fx.put_doc("excl-b", "b", fx.proj_a);
    let owner_key = fx.owner_key.clone();

    // 1. Wrong target row (even with forged `ActInput::binds` naming doc_a!) -> gate.run_narrowed, no ask.
    let only_a = RunCut {
        verbs: Some(BTreeSet::from([memory_verbs::ARCHIVE])),
        places: Some(BTreeSet::from([fx.proj_a])),
        ..RunCut::default()
    }
    .propose_only(memory_verbs::ARCHIVE, doc_a.clone());
    let wrong_target = StepPlan {
        tag: "wrong-target".into(),
        enqueue_key: "wrong-target-w".into(),
        verb: memory_verbs::ARCHIVE.as_str().into(),
        args: postcard::to_allocvec(&doc_b).expect("doc_b"),
        binds: vec![doc_a.clone()],
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&only_a),
            &wrong_target,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    assert_eq!(
        fx.log
            .lock()
            .expect("log")
            .forward_answers
            .get("wrong-target")
            .and_then(|r| r.as_ref().err())
            .map(|(w, _)| w.as_str()),
        Some(GATE_RUN_NARROWED.as_str()),
        "propose_only decodes true args, not binds, and refuses wrong row"
    );
    assert!(fx.open_asks_for(&owner_key).is_empty());
    assert!(fx.doc_visible(&doc_b, fx.proj_a).is_some());

    // 2. propose_only never adds a verb excluded by `cut.verbs` -> gate.run_narrowed, no ask.
    let excluded_verb = RunCut {
        verbs: Some(BTreeSet::from([TARGET_WRITE_OK])),
        places: Some(BTreeSet::from([fx.proj_a])),
        ..RunCut::default()
    }
    .propose_only(memory_verbs::ARCHIVE, doc_a.clone());
    let excl_plan = StepPlan {
        tag: "verb-excluded".into(),
        enqueue_key: "verb-excluded-w".into(),
        verb: memory_verbs::ARCHIVE.as_str().into(),
        args: postcard::to_allocvec(&doc_a).expect("doc_a"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&excluded_verb),
            &excl_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    assert_eq!(
        fx.log
            .lock()
            .expect("log")
            .forward_answers
            .get("verb-excluded")
            .and_then(|r| r.as_ref().err())
            .map(|(w, _)| w.as_str()),
        Some(GATE_RUN_NARROWED.as_str())
    );
    assert!(fx.open_asks_for(&owner_key).is_empty());

    // 3. Disjoint `propose_only` meet (`ProposalTarget::Empty`) -> gate.run_narrowed, no ask.
    let disjoint = only_a
        .clone()
        .propose_only(memory_verbs::ARCHIVE, doc_b.clone());
    let disjoint_plan = StepPlan {
        tag: "disjoint-target".into(),
        enqueue_key: "disjoint-target-w".into(),
        verb: memory_verbs::ARCHIVE.as_str().into(),
        args: postcard::to_allocvec(&doc_a).expect("doc_a"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&disjoint),
            &disjoint_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    assert_eq!(
        fx.log
            .lock()
            .expect("log")
            .forward_answers
            .get("disjoint-target")
            .and_then(|r| r.as_ref().err())
            .map(|(w, _)| w.as_str()),
        Some(GATE_RUN_NARROWED.as_str())
    );
    assert!(fx.open_asks_for(&owner_key).is_empty());

    // 4. Unsupported `propose_only` verb shape -> refused `pack.input_frame` at launch, no ask.
    let unsupported = RunCut {
        verbs: Some(BTreeSet::from([TARGET_WRITE_OK])),
        places: Some(BTreeSet::from([fx.proj_a])),
        ..RunCut::default()
    }
    .propose_only(TARGET_WRITE_OK, doc_a.clone());
    let bad_shape = refused(fx.start_step(
        &agent_key,
        BRIDGE_START,
        Some(&unsupported),
        &excl_plan,
        fx.home,
    ));
    assert_eq!(bad_shape.word, core_pack_api::words::INPUT_FRAME);
    assert!(fx.open_asks_for(&owner_key).is_empty());

    // 5. Absent authority (agent lacks `memory.archive` power) -> `grant.missing_power`, no ask.
    let (unpowered, unpowered_key) = fx.enroll_person(PersonKind::Agent, "no-archive-agent");
    fx.name_agent_on_this_machine(unpowered);
    fx.grant_agent(unpowered, &[], Reach::At(fx.home));
    let no_auth_plan = StepPlan {
        tag: "no-archive-auth".into(),
        enqueue_key: "no-archive-auth-w".into(),
        verb: memory_verbs::ARCHIVE.as_str().into(),
        args: postcard::to_allocvec(&doc_a).expect("doc_a"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &unpowered_key,
            BRIDGE_START,
            Some(&only_a),
            &no_auth_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    assert_eq!(
        fx.log
            .lock()
            .expect("log")
            .forward_answers
            .get("no-archive-auth")
            .and_then(|r| r.as_ref().err())
            .map(|(w, _)| w.as_str()),
        Some(core_grant::words::MISSING_POWER.as_str())
    );
    assert!(fx.open_asks_for(&owner_key).is_empty());
}

#[test]
fn stale_subject_revoked_grant_bridge_isolation_and_resumed_nested_rules() {
    let mut fx = Fixture::new();
    let (agent, agent_key) = fx.enroll_person(PersonKind::Agent, "stale-agent");
    fx.name_agent_on_this_machine(agent);
    fx.grant_agent(agent, &[powers::ARCHIVE], Reach::At(fx.home));
    let owner_key = fx.owner_key.clone();

    // 1. Changed subject version before yes -> dropped with `gate.envelope_changed`, not archived.
    let doc_stale = fx.put_doc("doc-stale", "v1", fx.proj_a);
    let only_stale = RunCut {
        verbs: Some(BTreeSet::from([memory_verbs::ARCHIVE])),
        places: Some(BTreeSet::from([fx.proj_a])),
        ..RunCut::default()
    }
    .propose_only(memory_verbs::ARCHIVE, doc_stale.clone());
    let stale_plan = StepPlan {
        tag: "stale-subj".into(),
        enqueue_key: "stale-subj-w".into(),
        verb: memory_verbs::ARCHIVE.as_str().into(),
        args: postcard::to_allocvec(&doc_stale).expect("key"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&only_stale),
            &stale_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    let asks = fx.open_asks_for(&owner_key);
    assert_eq!(asks.len(), 1);
    // Mutate subject between hold and yes!
    let _ = fx.put_doc("doc-stale", "v2-changed", fx.proj_a);
    done(
        fx.answer_ask(&owner_key, asks[0].ask, Reply::ApproveOnce, asks[0].effect),
        &checkin_verbs::ANSWER,
    );
    fx.tick_several();
    assert!(
        fx.doc_visible(&doc_stale, fx.proj_a).is_some(),
        "stale subject version prevents archive on yes"
    );
    assert!(
        fx.receipts_for(&memory_verbs::ARCHIVE)
            .iter()
            .any(|r| r.end == ReceiptEnd::Dropped && r.word == Some(GATE_ENVELOPE_CHANGED)),
        "stale subject drops with gate.envelope_changed"
    );

    // 2. Erased subject while proposal waits -> erase sweep drops held act and withdraws ask.
    let doc_erase = fx.put_doc("doc-erase", "ephemeral", fx.proj_a);
    let only_erase = RunCut {
        verbs: Some(BTreeSet::from([memory_verbs::ARCHIVE])),
        places: Some(BTreeSet::from([fx.proj_a])),
        ..RunCut::default()
    }
    .propose_only(memory_verbs::ARCHIVE, doc_erase.clone());
    let erase_plan = StepPlan {
        tag: "erase-subj".into(),
        enqueue_key: "erase-subj-w".into(),
        verb: memory_verbs::ARCHIVE.as_str().into(),
        args: postcard::to_allocvec(&doc_erase).expect("key"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&only_erase),
            &erase_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    assert_eq!(fx.open_asks_for(&owner_key).len(), 1);
    fx.vault.erase_confirmed(&doc_erase, fx.proj_a);
    fx.tick_several();
    assert_eq!(fx.held_count(), 0, "erase sweep drops held proposal");
    assert!(fx.open_asks_for(&owner_key).is_empty());

    // 3. Bridge cannot keep a held answer (writing a bridge row OR forwarding a second call
    //    after `InnerCall::Held` is refused `gate.carry_answer_not_kept`).
    let all_w = RunCut {
        verbs: Some(BTreeSet::from([
            TARGET_WRITE_OK,
            TARGET_WRITE_SECOND,
            TARGET_CHILD_WORK,
        ])),
        places: Some(BTreeSet::from([fx.proj_a])),
        ..RunCut::default()
    }
    .propose_writes();
    let leak_plan = StepPlan {
        tag: "bridge-leak".into(),
        enqueue_key: "bridge-leak-w".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "leak-target".into(),
            value: "v".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        second_forward: true,
        write_note_after_forward: Some("leaked-row".into()),
        ..StepPlan::default()
    };
    done(
        fx.start_step(&agent_key, BRIDGE_START, Some(&all_w), &leak_plan, fx.home),
        &BRIDGE_START,
    );
    fx.tick_several();
    assert_eq!(
        fx.log
            .lock()
            .expect("log")
            .second_forward_answers
            .get("bridge-leak")
            .and_then(|r| r.as_ref().err())
            .map(|(w, _)| w.as_str()),
        Some(GATE_CARRY_ANSWER_NOT_KEPT.as_str()),
        "second forward after Held is refused carry_answer_not_kept"
    );
    assert!(
        fx.read_bridge_note("leaked-row").is_none(),
        "bridge cannot write rows after receiving a Held answer"
    );
    assert!(
        fx.receipts_for(&BRIDGE_STEP)
            .iter()
            .any(|r| r.end == ReceiptEnd::Refused && r.word == Some(GATE_CARRY_ANSWER_NOT_KEPT)),
        "leaky bridge step fails with carry_answer_not_kept"
    );
    assert_eq!(
        fx.held_count(),
        0,
        "held inner act of refused leaky step is cleaned up"
    );

    // 4. Resumed proposal applies under the SAME cut for nested calls, cannot start a fresh
    //    forward without a live try, does NOT auto-cover nested writes under `propose_writes`,
    //    and descendant `PackWork` cannot bypass `propose_writes` via StandingGrant!
    let nested_plan = StepPlan {
        tag: "resumed-nested".into(),
        enqueue_key: "resumed-nested-w".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "resumed-outer".into(),
            value: "outer-ok".into(),
            call_nested_blocked: true,
            call_nested_second: Some("nested-under-resumed".into()),
            try_fresh_forward: true,
            enqueue_child_key: Some("desc-child-blocked".into()),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&all_w),
            &nested_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    let asks = fx.open_asks_for(&owner_key);
    assert_eq!(asks.len(), 1);
    done(
        fx.answer_ask(&owner_key, asks[0].ask, Reply::ApproveOnce, asks[0].effect),
        &checkin_verbs::ANSWER,
    );
    fx.vault.reopen();
    fx.tick_several();
    assert_eq!(
        fx.read_note("resumed-outer").map(|r| r.value),
        Some("outer-ok".into())
    );
    {
        let log = fx.log.lock().expect("log");
        assert!(
            log.target_agent_runs
                .get("resumed-outer")
                .and_then(|r| r.as_ref())
                .is_some_and(|r| r.agent == agent.0),
            "resumed proposal keeps its real AgentRun"
        );
        assert_eq!(
            log.nested_results.get("resumed-outer").map(String::as_str),
            Some(GATE_RUN_NARROWED.as_str()),
            "verb exclusion is NOT forgiven for nested calls on yes"
        );
        assert_eq!(
            log.nested_results
                .get("nested-under-resumed")
                .map(String::as_str),
            Some("held"),
            "yes to outer proposal does NOT cover a new nested write under propose_writes"
        );
        assert!(
            matches!(
                log.fresh_forward_results
                    .get("resumed-outer")
                    .map(String::as_str),
                Some(w) if w == GATE_CARRY_SESSION_ENDED.as_str()
                    || w == core_pack_api::words::NOT_A_CARRY_ENTRY.as_str()
            ),
            "resumed proposal cannot start a fresh forward without a live try: {:?}",
            log.fresh_forward_results.get("resumed-outer")
        );
    }
    assert!(
        fx.read_note("desc-child-blocked").is_none(),
        "descendant PackWork under propose_writes cannot bypass proposals via StandingGrant"
    );
    // Clean up the pending nested write ask by declining it.
    let nested_asks = fx.open_asks_for(&owner_key);
    assert_eq!(nested_asks.len(), 1);
    assert_eq!(nested_asks[0].verb, Some(TARGET_WRITE_SECOND));
    done(
        fx.answer_ask(
            &owner_key,
            nested_asks[0].ask,
            Reply::Deny,
            nested_asks[0].effect,
        ),
        &checkin_verbs::ANSWER,
    );
    fx.tick_several();

    // 5. Revoked Grant before yes -> refused `grant.missing_power`, zero write applied.
    let revoke_plan = StepPlan {
        tag: "revoked-before-yes".into(),
        enqueue_key: "revoked-before-yes-w".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "revoked-write-row".into(),
            value: "must-not-land".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&all_w),
            &revoke_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    let asks = fx.open_asks_for(&owner_key);
    assert_eq!(asks.len(), 1);
    fx.revoke_all_grants_of(agent);
    done(
        fx.answer_ask(&owner_key, asks[0].ask, Reply::ApproveOnce, asks[0].effect),
        &checkin_verbs::ANSWER,
    );
    fx.tick_several();
    assert!(
        fx.read_note("revoked-write-row").is_none(),
        "revoked grant before yes applies nothing"
    );
    assert_eq!(fx.held_count(), 0);
}

#[test]
fn waiting_link_scoped_launch_wait_and_stronger_checkin_preserved() {
    let mut fx = Fixture::new();
    let (agent, agent_key) = fx.enroll_person(PersonKind::Agent, "wait-agent");
    fx.name_agent_on_this_machine(agent);
    fx.grant_agent(agent, &[], Reach::At(fx.home));
    let owner_key = fx.owner_key.clone();

    // 1. FrozenOrigin::RunBound through BOTH `gate.held` AND `gate.waiting`:
    //    `TARGET_WRITE_OK` (under `propose_writes`) is approved, then its body calls
    //    `TARGET_WRITE_SECOND` which waits -> outer parks in `gate.waiting` with `RunBound`,
    //    inner is approved -> outer resumes via `run_again` under the same cut and lands!
    let all_w = RunCut {
        verbs: Some(BTreeSet::from([TARGET_WRITE_OK, TARGET_WRITE_SECOND])),
        places: Some(BTreeSet::from([fx.proj_a])),
        ..RunCut::default()
    }
    .propose_writes();

    let wait_inner_plan = StepPlan {
        tag: "outer-waits-on-inner".into(),
        enqueue_key: "outer-waits-on-inner-w".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "outer-after-wait".into(),
            value: "outer-done".into(),
            wait_on_nested_second: Some("inner-waited-row".into()),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&all_w),
            &wait_inner_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    // Approve outer proposal.
    let asks = fx.open_asks_for(&owner_key);
    assert_eq!(asks.len(), 1);
    assert_eq!(asks[0].verb, Some(TARGET_WRITE_OK));
    done(
        fx.answer_ask(&owner_key, asks[0].ask, Reply::ApproveOnce, asks[0].effect),
        &checkin_verbs::ANSWER,
    );
    fx.tick_several();
    fx.vault.reopen();
    // Outer ran, called inner `TARGET_WRITE_SECOND` which was held as a proposal, and outer parked in `gate.waiting`!
    assert!(fx.read_note("outer-after-wait").is_none());
    assert!(fx.read_note("inner-waited-row").is_none());
    let inner_asks = fx.open_asks_for(&owner_key);
    assert_eq!(inner_asks.len(), 1);
    assert_eq!(inner_asks[0].verb, Some(TARGET_WRITE_SECOND));
    done(
        fx.answer_ask(
            &owner_key,
            inner_asks[0].ask,
            Reply::ApproveOnce,
            inner_asks[0].effect,
        ),
        &checkin_verbs::ANSWER,
    );
    fx.vault.reopen();
    fx.tick_several();
    assert_eq!(
        fx.read_note("inner-waited-row").map(|r| r.value),
        Some("waited-second".into()),
        "inner held proposal applied"
    );
    assert_eq!(
        fx.read_note("outer-after-wait").map(|r| r.value),
        Some("outer-done".into()),
        "waiting outer act resumed via run_again with RunBound intact"
    );

    // 2. Scoped launch waiting on an inner held act (`waiting::keep` + `PendingLaunchCut` + `run_again`):
    //    `BRIDGE_WAIT_START` carries a `RunCut` frame, waits on guarded `TARGET_WRITE_ONE_WAY`,
    //    and after approval enqueues `BRIDGE_STEP` STILL bound by that `RunCut` (proving `PendingLaunchCut`
    //    survives `gate.waiting` and is never resumed bare!).
    let scoped_wait_plan = StepPlan {
        tag: "scoped-launch-wait".into(),
        enqueue_key: "scoped-launch-wait-w".into(),
        verb: TARGET_WRITE_OK.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "after-scoped-launch-wait".into(),
            value: "cut-preserved".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        wait_inner_key: Some("pre-launch-guarded".into()),
        ..StepPlan::default()
    };
    let launch_ans = fx.start_step(
        &agent_key,
        BRIDGE_WAIT_START,
        Some(&all_w),
        &scoped_wait_plan,
        fx.home,
    );
    assert!(
        matches!(launch_ans, CallAnswer::Held { .. }),
        "scoped launch parks in gate.waiting instead of carry_would_hold: {launch_ans:?}"
    );
    fx.vault.reopen();
    let launch_asks = fx.open_asks_for(&owner_key);
    assert_eq!(launch_asks.len(), 1);
    assert_eq!(launch_asks[0].verb, Some(TARGET_WRITE_ONE_WAY));
    done(
        fx.answer_ask(
            &owner_key,
            launch_asks[0].ask,
            Reply::ApproveOnce,
            launch_asks[0].effect,
        ),
        &checkin_verbs::ANSWER,
    );
    fx.vault.reopen();
    fx.tick_several();
    // `BRIDGE_WAIT_START` resumed via `run_again`, enqueued `BRIDGE_STEP` WITH `all_w` still attached,
    // so `TARGET_WRITE_OK` MUST wait as a proposal (never resumed bare)!
    assert!(
        fx.read_note("after-scoped-launch-wait").is_none(),
        "RunCut survived scoped launch waiting and still forced proposal wait"
    );
    let prop_asks = fx.open_asks_for(&owner_key);
    assert_eq!(prop_asks.len(), 1);
    assert_eq!(prop_asks[0].verb, Some(TARGET_WRITE_OK));
    done(
        fx.answer_ask(
            &owner_key,
            prop_asks[0].ask,
            Reply::ApproveOnce,
            prop_asks[0].effect,
        ),
        &checkin_verbs::ANSWER,
    );
    fx.tick_several();
    assert_eq!(
        fx.read_note("after-scoped-launch-wait").map(|r| r.value),
        Some("cut-preserved".into())
    );

    // 3. Stronger Check-in judgements preserved: guarded one-way write under `propose_writes()`
    //    keeps `ONE_WAY_OUTBOUND` class and requires `ConfirmByHand` (rejects `HolderKey` alone
    //    or preserves Check-in's stronger proof set).
    let guarded_cut = RunCut {
        verbs: Some(BTreeSet::from([TARGET_WRITE_ONE_WAY])),
        places: Some(BTreeSet::from([fx.proj_a])),
        ..RunCut::default()
    }
    .propose_writes();
    let guarded_plan = StepPlan {
        tag: "guarded-stronger".into(),
        enqueue_key: "guarded-stronger-w".into(),
        verb: TARGET_WRITE_ONE_WAY.as_str().into(),
        args: postcard::to_allocvec(&WriteArgs {
            key: "guarded-row".into(),
            value: "needs-hand".into(),
            ..WriteArgs::default()
        })
        .expect("args"),
        place: Some(fx.proj_a),
        ..StepPlan::default()
    };
    done(
        fx.start_step(
            &agent_key,
            BRIDGE_START,
            Some(&guarded_cut),
            &guarded_plan,
            fx.home,
        ),
        &BRIDGE_START,
    );
    fx.tick_several();
    let g_asks = fx.open_asks_for(&owner_key);
    assert_eq!(g_asks.len(), 1);
    assert_eq!(g_asks[0].class, core_checkin::classes::OUTBOUND_SEND);
    assert!(g_asks[0].answer_kinds.contains(&ProofKind::ConfirmByHand));
    done(
        fx.answer_ask(
            &owner_key,
            g_asks[0].ask,
            Reply::ApproveOnce,
            g_asks[0].effect,
        ),
        &checkin_verbs::ANSWER,
    );
    fx.tick_several();
    assert_eq!(
        fx.read_note("guarded-row").map(|r| r.value),
        Some("needs-hand".into())
    );
}
