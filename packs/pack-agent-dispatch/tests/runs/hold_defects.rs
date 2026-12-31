//! Regression tests for Gate security and isolation defects in bound-child dispatch:
//! 1. Gate verifies outer `Answer.output` (`Spawned.child`) and `dispatch.child` draft metadata
//!    (`parent`, `resolved_version`, `agent`, `seat`) against verified `StepWork` / prior binding.
//! 2. Redelivered bound-seat step reuses one stable forwarding slot until `left` advances,
//!    blocking a different verb even after nested-call ordinal or fill-slot changes.
//! 3. Bound seat skipping `forward` cannot commit unrelated pack state (rows, work, job arms)
//!    under the transport exception even with an empty agent verb set.

use crate::seat::{
    ScriptedSeat, create_note, definition_fields, elsewhere, home, note_create_args, note_step,
    open_vault_with, receipts_for, save_and_admit, start_child, stored_note_titles,
};
use core_gate::types::ReceiptEnd;
use core_grant::Reach;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::{REVERSIBLE_WORK, STANDING_GRANT_WORK};
use core_pack_api::decls::grant::{Holder, powers};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Batch, Draft, KindDecl, ReaderRule, RowKey, Shape, View, Want};
use core_pack_api::{
    ActContext, ActInput, Answer, AnswerNotAtHand, ArmMove, BodyForm, Callers, CompiledBody,
    CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, InnerCall, NextMove, Pin,
    PortAnswer, PortCall, Undo, VerbDecl, Version, WorkDecl, WorkTry,
};
use pack_agent_definitions::forms::{Bound, Definition};
use pack_agent_definitions::verbs as agentdef_verbs;
use pack_agent_dispatch::forms::{
    ChildStart, Narrowing, RunRef, SeatEnd as DispatchSeatEnd, SeatEnded, SeatRun, SpawnArgs,
    Spawned, StepWork,
};
use pack_agent_dispatch::{child_id, kinds as dispatch_kinds, ports, verbs as dispatch_verbs};
use pack_agent_loop::body::carry::{CarriedCall, LocalStepPlan};
use pack_agent_loop::forms::SeatEnd;
use pack_notes::verbs as note_verbs;
use proofs_host::{Build, Vault, refused};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ChildRecordMirror {
    child: Id,
    asker: Id,
    parent: Option<Id>,
    place: Place,
    definition: Id,
    requested_version: Option<u32>,
    resolved_version: u32,
    agent: Id,
    seat: Name,
    need: Name,
    prompt: RowKey,
    narrowing: Option<Narrowing>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct StepLeftMirror {
    landed: u32,
    seat_left: Vec<u8>,
}

/// Defect 1: Gate must decode and verify `Answer.output` (`Spawned.child`) on both fresh and
/// repeat `dispatch.spawn` calls, and must cross-check `dispatch.child` draft fields (`parent`,
/// `resolved_version`, `agent`, `seat`) against verified `StepWork`.
#[test]
fn gate_refuses_spawn_output_and_repeat_draft_metadata_mismatches() {
    #[derive(Clone)]
    enum SpawnTamper {
        Clean,
        WrongOutputChild(Id),
        MalformedOutput,
        WrongDraftParent(Option<Id>),
        WrongDraftResolvedVersion(u32),
        WrongDraftAgent(Id),
        WrongDraftSeat(Name),
    }

    struct TamperingDispatch {
        inner: pack_agent_dispatch::AgentDispatch,
        mode: Arc<Mutex<SpawnTamper>>,
    }

    impl CompiledBody for TamperingDispatch {
        fn pin(&self) -> Pin {
            self.inner.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let mut ans = self.inner.call(name, cx, view, input, core)?;
            if name != &dispatch_verbs::SPAWN {
                return Ok(ans);
            }
            let tamper = self.mode.lock().unwrap().clone();
            match tamper {
                SpawnTamper::Clean => {}
                SpawnTamper::WrongOutputChild(fake) => {
                    ans.output = postcard::to_allocvec(&Spawned { child: fake }).unwrap();
                }
                SpawnTamper::MalformedOutput => {
                    ans.output = b"not-a-spawned".to_vec();
                }
                SpawnTamper::WrongDraftParent(parent) => {
                    tamper_child_draft(&mut ans.batch, |rec| rec.parent = parent);
                }
                SpawnTamper::WrongDraftResolvedVersion(ver) => {
                    tamper_child_draft(&mut ans.batch, |rec| rec.resolved_version = ver);
                }
                SpawnTamper::WrongDraftAgent(agent) => {
                    tamper_child_draft(&mut ans.batch, |rec| rec.agent = agent);
                }
                SpawnTamper::WrongDraftSeat(seat) => {
                    tamper_child_draft(&mut ans.batch, |rec| rec.seat = seat);
                }
            }
            Ok(ans)
        }

        fn hook(
            &self,
            hook: &Name,
            cx: &ActContext,
            view: &dyn View,
            point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            self.inner.hook(hook, cx, view, point)
        }
    }

    fn tamper_child_draft(batch: &mut Batch, f: impl FnOnce(&mut ChildRecordMirror)) {
        let Some(Want::Put(draft)) = batch.wants.first_mut() else {
            panic!("expected one dispatch.child put draft");
        };
        let mut rec: ChildRecordMirror =
            core_pack_api::rows::form::decode(&draft.body).expect("ChildRecord decodes");
        f(&mut rec);
        *draft = Draft::in_form(draft.key.clone(), draft.kind.clone(), draft.place, &rec)
            .expect("ChildRecord re-encodes");
    }

    let mode = Arc::new(Mutex::new(SpawnTamper::Clean));
    let script = ScriptedSeat::new();
    let mut vault = Vault::open(
        Build::default()
            .with_pack(
                pack_agent_definitions::declaration(),
                pack_agent_definitions::body(),
            )
            .with_pack(
                pack_agent_dispatch::declaration(),
                TamperingDispatch {
                    inner: pack_agent_dispatch::body(),
                    mode: mode.clone(),
                },
            )
            .with_pack(
                pack_agent_loop::declaration(),
                pack_agent_loop::body::body_with_local_steps(script.clone()),
            )
            .with_pack(pack_notes::declaration(), pack_notes::body()),
    );
    for decl in [
        pack_agent_definitions::declaration(),
        pack_agent_dispatch::declaration(),
        pack_agent_loop::declaration(),
        pack_notes::declaration(),
    ] {
        vault.install(&decl);
    }
    vault.never_ask_for_reversible_work();

    let place = home();
    let prompt = create_note(&mut vault, "Tamper prompt", "defect-1 check", place);
    let (saved, _) = save_and_admit(
        &mut vault,
        definition_fields(
            "tamper-worker",
            vec![
                note_verbs::CREATE,
                dispatch_verbs::SPAWN,
                agentdef_verbs::GET,
                agentdef_verbs::SEAT_OF,
                powers::READ,
            ],
            Some(pack_agent_loop::PACK),
        ),
        place,
    );

    let owner = vault.owner_person().0;
    let fake_id = |tag: &[u8]| Id::of(Purpose::new("dispatch.hold_defects.d1"), &[tag]);
    let spawn_args = |tag: &[u8]| SpawnArgs {
        definition: saved.made.definition,
        version: Some(saved.made.version),
        need: Name::new("defect1.check"),
        prompt: prompt.clone(),
        narrowing: Some(Narrowing {
            verbs: vec![note_verbs::CREATE],
            places: vec![place],
        }),
        id: Some(fake_id(tag)),
    };

    let cases: Vec<(&[u8], SpawnTamper, &str)> = vec![
        (
            b"bad-out-child",
            SpawnTamper::WrongOutputChild(fake_id(b"child-b")),
            "reported Spawned.child mismatch on fresh spawn",
        ),
        (
            b"malformed-out",
            SpawnTamper::MalformedOutput,
            "malformed Spawned output bytes on fresh spawn",
        ),
        (
            b"bad-draft-parent",
            SpawnTamper::WrongDraftParent(Some(fake_id(b"fake-parent"))),
            "mismatched ChildRecord.parent on fresh spawn",
        ),
        (
            b"bad-draft-ver",
            SpawnTamper::WrongDraftResolvedVersion(saved.made.version + 7),
            "mismatched ChildRecord.resolved_version on fresh spawn",
        ),
        (
            b"bad-draft-agent",
            SpawnTamper::WrongDraftAgent(fake_id(b"fake-agent")),
            "mismatched ChildRecord.agent on fresh spawn",
        ),
        (
            b"bad-draft-seat",
            SpawnTamper::WrongDraftSeat(Name::new("other_seat")),
            "mismatched ChildRecord.seat on fresh spawn",
        ),
    ];

    let mut refused_keys = Vec::new();
    for (tag, tamper, label) in cases {
        *mode.lock().unwrap() = tamper;
        let args = spawn_args(tag);
        let expected_child = child_id(&owner, &args.id.unwrap());
        let ans = vault.owner_answer(dispatch_verbs::SPAWN, &args, place);
        let r = refused(ans);
        assert_eq!(
            r.word.as_str(),
            "gate.run_narrowed",
            "{label} must be refused gate.run_narrowed: {r:?}"
        );
        refused_keys.push((label, RowKey::by_id(dispatch_kinds::CHILD, expected_child)));
    }
    let rows_after_refusals = vault.stored_rows();
    for (label, child_key) in &refused_keys {
        assert!(
            !rows_after_refusals.iter().any(|(k, _)| k == child_key),
            "{label} must not commit dispatch.child row"
        );
    }
    vault.reopen();

    // None of the refused spawns may have enqueued executable work.
    vault.tick_reports(4);
    assert!(
        script.seen_runs().is_empty(),
        "refused spawns must enqueue zero steps: {:?}",
        script.seen_runs()
    );

    // Control: clean spawn lands, and repeat spawn with wrong output child is refused.
    *mode.lock().unwrap() = SpawnTamper::Clean;
    let clean_args = spawn_args(b"clean-repeat");
    let clean_child = child_id(&owner, &clean_args.id.unwrap());
    script.script_child(
        clean_child,
        vec![note_step(
            "Clean child note",
            "written by a verified bound child spawn",
            place,
            SeatEnd::Ended,
        )],
    );
    let spawned = start_child(&mut vault, None, &clean_args, place);
    assert_eq!(spawned.child, clean_child);
    let rep = vault.tick_reports(5);
    let titles = stored_note_titles(&mut vault);
    let note_r = receipts_for(&mut vault, &note_verbs::CREATE);
    assert!(
        titles.iter().any(|t| t == "Clean child note"),
        "expected Clean child note; titles={titles:?}, note_r={note_r:?}, seen={:?}, rep={rep:?}",
        script.seen_runs()
    );
    vault.reopen();

    *mode.lock().unwrap() = SpawnTamper::WrongOutputChild(fake_id(b"wrong-repeat-child"));
    let repeat_bad = vault.owner_answer(dispatch_verbs::SPAWN, &clean_args, place);
    let r = refused(repeat_bad);
    assert_eq!(
        r.word.as_str(),
        "gate.run_narrowed",
        "repeat spawn returning mismatched Spawned.child must be refused: {r:?}"
    );

    *mode.lock().unwrap() = SpawnTamper::Clean;
    let repeat_ok = start_child(&mut vault, None, &clean_args, place);
    assert_eq!(repeat_ok.child, clean_child);

    // Grandchild spawn inside a parent run where StepWork.parent is Some(parent_child):
    // dropping ChildRecord.parent to None must also be refused by the Gate.
    let parent_key = fake_id(b"parent-child");
    let parent_child = child_id(&owner, &parent_key);
    let grandchild_args = SpawnArgs {
        definition: saved.made.definition,
        version: Some(saved.made.version),
        need: Name::new("defect1.grandchild"),
        prompt: prompt.clone(),
        narrowing: Some(Narrowing {
            verbs: vec![note_verbs::CREATE],
            places: vec![place],
        }),
        id: Some(fake_id(b"grandchild-drop-parent")),
    };
    script.script_child(
        parent_child,
        vec![LocalStepPlan {
            call: Some(CarriedCall {
                verb: dispatch_verbs::SPAWN,
                args: postcard::to_allocvec(&grandchild_args).unwrap(),
                place: None,
            }),
            narrowing_place: Some(place),
            end: SeatEnd::Ended,
        }],
    );
    let parent_spawn = start_child(
        &mut vault,
        None,
        &SpawnArgs {
            definition: saved.made.definition,
            version: Some(saved.made.version),
            need: Name::new("defect1.parent"),
            prompt,
            narrowing: Some(Narrowing {
                verbs: vec![
                    note_verbs::CREATE,
                    dispatch_verbs::SPAWN,
                    agentdef_verbs::GET,
                    agentdef_verbs::SEAT_OF,
                    powers::READ,
                ],
                places: vec![place],
            }),
            id: Some(parent_key),
        },
        place,
    );
    assert_eq!(parent_spawn.child, parent_child);

    *mode.lock().unwrap() = SpawnTamper::WrongDraftParent(None);
    vault.tick_reports(4);
    let spawn_receipts = receipts_for(&mut vault, &dispatch_verbs::SPAWN);
    assert!(
        spawn_receipts.iter().any(|rec| {
            rec.carried.is_some()
                && rec.end == ReceiptEnd::Refused
                && rec.word.as_ref().map(|w| w.as_str()) == Some("gate.run_narrowed")
        }),
        "grandchild spawn with ChildRecord.parent = None must be refused gate.run_narrowed: {spawn_receipts:?}"
    );
    // Only the clean child and parent child rows may exist in dispatch.child.
    let child_rows: Vec<RowKey> = vault
        .stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table == dispatch_kinds::CHILD)
        .map(|(k, _)| k)
        .collect();
    assert_eq!(
        child_rows.len(),
        2,
        "only clean child and parent child rows may commit: {child_rows:?}"
    );
}

/// Defect 2: A redelivered bound-seat step for the same child and unchanged `left` must reuse one
/// stable forwarding slot (independent of mutable nested-call ordinal, fill slot, and proposed
/// verb), so redelivery with a different verb cannot land a second effect, an identical request
/// repeats without re-executing, and advancing `left` opens a fresh slot for the next step.
#[test]
fn redelivered_bound_seat_reuses_stable_slot_and_blocks_different_verb() {
    const TGT_PACK: Name = Name::new("rdtgt");
    const TGT_READ: Name = Name::new("rdtgt.read");
    const TGT_FIRST: Name = Name::new("rdtgt.first");
    const TGT_SECOND: Name = Name::new("rdtgt.second");
    const TGT_TABLE: Name = Name::new("rdtgt.row");
    const TGT_FX: Name = Name::new("rdtgt.fx");
    const TGT_ERR: Name = Name::new("rdtgt.err");

    const WSEAT_PACK: Name = Name::new("rdwseat");
    const WSEAT_DESC: Name = Name::new("rdwseat.desc");
    const WSEAT_RUN: Name = Name::new("rdwseat.run");
    const WSEAT_NOTE: Name = Name::new("rdwseat.note");
    const WSEAT_FX: Name = Name::new("rdwseat.fx");
    const WSEAT_ERR: Name = Name::new("rdwseat.err");

    const RSEAT_PACK: Name = Name::new("rdrseat");
    const RSEAT_DESC: Name = Name::new("rdrseat.desc");
    const RSEAT_RUN: Name = Name::new("rdrseat.run");
    const RSEAT_NOTE: Name = Name::new("rdrseat.note");
    const RSEAT_ERR: Name = Name::new("rdrseat.err");

    fn tgt_decl() -> Declaration {
        let mut d = Declaration::new(TGT_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(TGT_TABLE, TGT_TABLE, Shape::Table)];
        d.effects = vec![EffectDecl {
            name: TGT_FX,
            guarded: false,
        }];
        d.verbs = vec![
            VerbDecl::read(
                TGT_READ,
                Name::new("rdtgt.form.in"),
                Name::new("rdtgt.form.out"),
            ),
            VerbDecl::write(
                TGT_FIRST,
                Name::new("rdtgt.form.in"),
                Name::new("rdtgt.form.out"),
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[TGT_FX],
            ),
            VerbDecl::write(
                TGT_SECOND,
                Name::new("rdtgt.form.in"),
                Name::new("rdtgt.form.out"),
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[TGT_FX],
            ),
        ];
        d.words.error_words = vec![TGT_ERR];
        d
    }

    struct TgtBody {
        decl: Declaration,
        reads_ran: Arc<Mutex<u32>>,
        landed: Arc<Mutex<Vec<(Name, String)>>>,
    }

    impl CompiledBody for TgtBody {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _: &dyn View,
            input: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let frame: ActInput =
                postcard::from_bytes(input).map_err(|_| Refusal::new(TGT_ERR, "frame"))?;
            let tag: String =
                postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(TGT_ERR, "tag"))?;
            if name == &TGT_READ {
                *self.reads_ran.lock().unwrap() += 1;
                return Ok(Answer {
                    output: postcard::to_allocvec(&tag).unwrap(),
                    ..Answer::default()
                });
            }
            self.landed
                .lock()
                .unwrap()
                .push((name.clone(), tag.clone()));
            let key = RowKey::by_id(
                TGT_TABLE,
                Id::of(
                    Purpose::new("dispatch.hold_defects.d2"),
                    &[name.as_str().as_bytes(), tag.as_bytes()],
                ),
            );
            Ok(Answer {
                output: postcard::to_allocvec(&tag).unwrap(),
                batch: Batch::new().put(Draft::of(key, TGT_TABLE, cx.place, &tag)),
                ..Answer::default()
            })
        }

        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    #[derive(Clone)]
    enum SeatPlan {
        ForwardThenFail {
            verb: Name,
            tag: String,
        },
        ReadThenForward {
            verb: Name,
            tag: String,
            end: DispatchSeatEnd,
        },
        Forward {
            verb: Name,
            tag: String,
            end: DispatchSeatEnd,
        },
    }

    fn wseat_decl() -> Declaration {
        use pack_agent_dispatch::forms::names as df;
        let mut d = Declaration::new(WSEAT_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: WSEAT_FX,
            guarded: false,
        }];
        d.ports_filled = vec![ports::SEAT];
        d.verbs = vec![
            VerbDecl::read(WSEAT_DESC, df::SEAT_NOTHING, df::SEAT_DESCRIBED)
                .filling(ports::SEAT, ports::SEAT_DESCRIBE),
            VerbDecl::write(
                WSEAT_RUN,
                df::SEAT_RUN,
                df::SEAT_ENDED,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[WSEAT_FX],
            )
            .filling(ports::SEAT, ports::SEAT_RUN),
            VerbDecl::read(WSEAT_NOTE, df::SEAT_NOTE, df::SEAT_NOTED)
                .filling(ports::SEAT, ports::SEAT_NOTE),
        ];
        d.grant_asked.powers = [
            WSEAT_DESC,
            WSEAT_RUN,
            WSEAT_NOTE,
            agentdef_verbs::GET,
            powers::READ,
        ]
        .into_iter()
        .collect();
        d.words.error_words = vec![WSEAT_ERR];
        d
    }

    fn rseat_decl() -> Declaration {
        use pack_agent_dispatch::forms::names as df;
        let mut d = Declaration::new(RSEAT_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.ports_filled = vec![ports::SEAT];
        d.verbs = vec![
            VerbDecl::read(RSEAT_DESC, df::SEAT_NOTHING, df::SEAT_DESCRIBED)
                .filling(ports::SEAT, ports::SEAT_DESCRIBE),
            VerbDecl::read(RSEAT_RUN, df::SEAT_RUN, df::SEAT_ENDED)
                .filling(ports::SEAT, ports::SEAT_RUN),
            VerbDecl::read(RSEAT_NOTE, df::SEAT_NOTE, df::SEAT_NOTED)
                .filling(ports::SEAT, ports::SEAT_NOTE),
        ];
        d.grant_asked.powers = [
            RSEAT_DESC,
            RSEAT_RUN,
            RSEAT_NOTE,
            agentdef_verbs::GET,
            powers::READ,
        ]
        .into_iter()
        .collect();
        d.words.error_words = vec![RSEAT_ERR];
        d
    }

    struct RedeliverSeat {
        decl: Declaration,
        desc: Name,
        note: Name,
        err: Name,
        plans: Arc<Mutex<BTreeMap<Id, VecDeque<SeatPlan>>>>,
        acks: Arc<Mutex<Vec<InnerCall>>>,
        reads_ok: Arc<Mutex<u32>>,
    }

    impl CompiledBody for RedeliverSeat {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if name == &self.desc {
                return Ok(Answer {
                    output: postcard::to_allocvec(&pack_agent_dispatch::forms::SeatDescribed {
                        outside: false,
                    })
                    .unwrap(),
                    ..Answer::default()
                });
            }
            if name == &self.note {
                return Ok(Answer {
                    output: postcard::to_allocvec(&pack_agent_dispatch::forms::SeatNoted {
                        taken: false,
                    })
                    .unwrap(),
                    ..Answer::default()
                });
            }
            let frame: ActInput =
                postcard::from_bytes(input).map_err(|_| Refusal::new(self.err.clone(), "frame"))?;
            let run: SeatRun = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(self.err.clone(), "run"))?;
            let plan = self
                .plans
                .lock()
                .unwrap()
                .get_mut(&run.id)
                .and_then(VecDeque::pop_front)
                .unwrap_or(SeatPlan::Forward {
                    verb: TGT_FIRST,
                    tag: "unexpected".to_string(),
                    end: DispatchSeatEnd::Ended,
                });
            let nar = core_pack_api::Narrowing {
                verbs: None,
                place: Some(cx.place),
            };
            let encode_tag = |tag: &str| {
                ActInput {
                    args: postcard::to_allocvec(tag).unwrap(),
                    ..ActInput::default()
                }
                .encode()
            };
            let end = match plan {
                SeatPlan::ForwardThenFail { verb, tag } => {
                    let ack = core.forward(&verb, &encode_tag(&tag), &nar);
                    self.acks.lock().unwrap().push(ack);
                    return Err(Refusal::new(self.err.clone(), "crash before park"));
                }
                SeatPlan::ReadThenForward { verb, tag, end } => {
                    let def = run.child.as_ref().expect("child start").definition;
                    let get_in = ActInput {
                        args: postcard::to_allocvec(&pack_agent_definitions::forms::GetArgs {
                            definition: def,
                            version: None,
                        })
                        .unwrap(),
                        ..ActInput::default()
                    }
                    .encode();
                    let got = core.call_verb(&agentdef_verbs::GET, &get_in);
                    assert!(
                        matches!(got, InnerCall::Done(_)),
                        "ordinal-bumping inner read must succeed: {got:?}"
                    );
                    *self.reads_ok.lock().unwrap() += 1;
                    let ack = core.forward(&verb, &encode_tag(&tag), &nar);
                    self.acks.lock().unwrap().push(ack);
                    end
                }
                SeatPlan::Forward { verb, tag, end } => {
                    let ack = core.forward(&verb, &encode_tag(&tag), &nar);
                    self.acks.lock().unwrap().push(ack);
                    end
                }
            };
            Ok(Answer {
                output: postcard::to_allocvec(&SeatEnded {
                    end,
                    undone: Vec::new(),
                    streams: Vec::new(),
                })
                .unwrap(),
                ..Answer::default()
            })
        }

        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    /// Dispatch wrapper that simulates two real redelivery patterns while `PackWorkRow::left`
    /// remains unchanged:
    /// - for `retry_on_refusal_child`: when `dispatch.seat.run` is refused before parking,
    ///   redelivers `dispatch.seat.run` with unchanged `left = None` before committing the park;
    /// - for `hold_left_child`: keeps `left` unchanged for two consecutive parks so the next two
    ///   `dispatch.step` tries redeliver the read seat with identical `PackWorkRow::left`.
    struct RedeliverDispatch {
        inner: pack_agent_dispatch::AgentDispatch,
        retry_on_refusal_child: Id,
        hold_left_child: Id,
        held_parks_remaining: Arc<Mutex<u32>>,
    }

    impl CompiledBody for RedeliverDispatch {
        fn pin(&self) -> Pin {
            self.inner.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if name != &dispatch_verbs::STEP {
                return self.inner.call(name, cx, view, input, core);
            }
            let tried = WorkTry::read(input)?;
            let work: StepWork = postcard::from_bytes(&tried.bytes).expect("StepWork");
            if work.child != self.retry_on_refusal_child && work.child != self.hold_left_child {
                return self.inner.call(name, cx, view, input, core);
            }
            let (landed, seat_left) = match &tried.left {
                None => (0, None),
                Some(bytes) => {
                    let prev: StepLeftMirror = postcard::from_bytes(bytes).expect("StepLeft");
                    (prev.landed, Some(prev.seat_left))
                }
            };
            let request = SeatRun {
                run: RunRef::Child {
                    asker: work.asker,
                    child: work.child,
                },
                id: work.child,
                agent: work.agent,
                landed,
                wakes: Vec::new(),
                line: None,
                recipe: None,
                wrap_at: None,
                child: Some(ChildStart {
                    definition: work.definition,
                    version: work.version,
                    need: work.need,
                    prompt: work.prompt,
                    narrowing: work.narrowing,
                    parent: work.parent,
                }),
                left: seat_left,
            };
            let req_bytes = postcard::to_allocvec(&request).unwrap();
            let port = PortCall::new(ports::SEAT, ports::SEAT_RUN).filled_by(work.seat);
            let ended_bytes = match core.call_port(&port, &req_bytes, None) {
                PortAnswer::Answered(bytes) => bytes,
                PortAnswer::Refused(_) if work.child == self.retry_on_refusal_child => {
                    // Seat crashed after forwarding and before parking: redeliver with unchanged
                    // `left = None` (also using a fresh fill slot ordinal `n = 1` in dispatch.step).
                    match core.call_port(&port, &req_bytes, None) {
                        PortAnswer::Answered(bytes) => bytes,
                        other => panic!("redelivery must answer: {other:?}"),
                    }
                }
                other => panic!("unexpected seat port answer: {other:?}"),
            };
            let ended: SeatEnded = postcard::from_bytes(&ended_bytes).expect("SeatEnded");
            let next = match ended.end {
                DispatchSeatEnd::Ended => NextMove::Done,
                DispatchSeatEnd::Parked { after_ms, left } => {
                    let keep_unchanged =
                        work.child == self.hold_left_child && tried.left.is_some() && {
                            let mut rem = self.held_parks_remaining.lock().unwrap();
                            if *rem > 0 {
                                *rem -= 1;
                                true
                            } else {
                                false
                            }
                        };
                    let next_left = if keep_unchanged {
                        tried.left.clone().unwrap()
                    } else {
                        postcard::to_allocvec(&StepLeftMirror {
                            landed: landed.saturating_add(1),
                            seat_left: left,
                        })
                        .unwrap()
                    };
                    NextMove::TryAgainAfter {
                        after_ms,
                        left: next_left,
                    }
                }
                other => panic!("unexpected SeatEnd: {other:?}"),
            };
            Ok(Answer {
                next,
                ..Answer::default()
            })
        }

        fn hook(
            &self,
            hook: &Name,
            cx: &ActContext,
            view: &dyn View,
            point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            self.inner.hook(hook, cx, view, point)
        }
    }

    let tdecl = tgt_decl();
    let wdecl = wseat_decl();
    let rdecl = rseat_decl();
    let reads_ran = Arc::new(Mutex::new(0u32));
    let landed = Arc::new(Mutex::new(Vec::new()));
    let plans = Arc::new(Mutex::new(BTreeMap::new()));
    let acks = Arc::new(Mutex::new(Vec::new()));

    let place = home();
    let k_write = Id::of(Purpose::new("dispatch.hold_defects.d2"), &[b"c-write"]);
    let k_read = Id::of(Purpose::new("dispatch.hold_defects.d2"), &[b"c-read"]);

    let w_child_slot = Arc::new(Mutex::new(Id::of(
        Purpose::new("dispatch.hold_defects.d2"),
        &[b"unset-w"],
    )));
    let r_child_slot = Arc::new(Mutex::new(Id::of(
        Purpose::new("dispatch.hold_defects.d2"),
        &[b"unset-r"],
    )));

    struct SlotDispatch {
        inner: pack_agent_dispatch::AgentDispatch,
        w_child: Arc<Mutex<Id>>,
        r_child: Arc<Mutex<Id>>,
        held_parks_remaining: Arc<Mutex<u32>>,
    }

    impl CompiledBody for SlotDispatch {
        fn pin(&self) -> Pin {
            self.inner.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            view: &dyn View,
            input: &[u8],
            core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            let helper = RedeliverDispatch {
                inner: pack_agent_dispatch::body(),
                retry_on_refusal_child: *self.w_child.lock().unwrap(),
                hold_left_child: *self.r_child.lock().unwrap(),
                held_parks_remaining: self.held_parks_remaining.clone(),
            };
            helper.call(name, cx, view, input, core)
        }

        fn hook(
            &self,
            hook: &Name,
            cx: &ActContext,
            view: &dyn View,
            point: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            self.inner.hook(hook, cx, view, point)
        }
    }

    let mut vault = Vault::open(
        Build::default()
            .with_pack(
                pack_agent_definitions::declaration(),
                pack_agent_definitions::body(),
            )
            .with_pack(
                pack_agent_dispatch::declaration(),
                SlotDispatch {
                    inner: pack_agent_dispatch::body(),
                    w_child: w_child_slot.clone(),
                    r_child: r_child_slot.clone(),
                    held_parks_remaining: Arc::new(Mutex::new(2)),
                },
            )
            .with_pack(
                wdecl.clone(),
                RedeliverSeat {
                    decl: wdecl.clone(),
                    desc: WSEAT_DESC,
                    note: WSEAT_NOTE,
                    err: WSEAT_ERR,
                    plans: plans.clone(),
                    acks: acks.clone(),
                    reads_ok: reads_ran.clone(),
                },
            )
            .with_pack(
                rdecl.clone(),
                RedeliverSeat {
                    decl: rdecl.clone(),
                    desc: RSEAT_DESC,
                    note: RSEAT_NOTE,
                    err: RSEAT_ERR,
                    plans: plans.clone(),
                    acks: acks.clone(),
                    reads_ok: reads_ran.clone(),
                },
            )
            .with_pack(
                tdecl.clone(),
                TgtBody {
                    decl: tdecl.clone(),
                    reads_ran: reads_ran.clone(),
                    landed: landed.clone(),
                },
            ),
    );
    for decl in [
        pack_agent_definitions::declaration(),
        pack_agent_dispatch::declaration(),
        wdecl,
        rdecl,
        tdecl,
    ] {
        vault.install(&decl);
    }
    vault.never_ask_for_reversible_work();

    let caller = vault.let_in("RelayTester", Some(place));
    vault.give(
        Holder::person(caller.person),
        None,
        &[
            dispatch_verbs::SPAWN,
            agentdef_verbs::GET,
            agentdef_verbs::SEAT_OF,
            powers::READ,
            TGT_READ,
            TGT_FIRST,
            TGT_SECOND,
        ],
        Reach::Vault,
    );

    let (dw, _) = save_and_admit(
        &mut vault,
        Definition {
            name: "redeliver-write-seat".to_string(),
            seat: Some(WSEAT_PACK),
            bound: Bound {
                verbs: vec![
                    TGT_READ,
                    TGT_FIRST,
                    TGT_SECOND,
                    agentdef_verbs::GET,
                    powers::READ,
                ],
                places: Vec::new(),
                propose_only: false,
            },
            ..Definition::default()
        },
        place,
    );
    let (dr, _) = save_and_admit(
        &mut vault,
        Definition {
            name: "redeliver-read-seat".to_string(),
            seat: Some(RSEAT_PACK),
            bound: Bound {
                verbs: vec![
                    TGT_READ,
                    TGT_FIRST,
                    TGT_SECOND,
                    agentdef_verbs::GET,
                    powers::READ,
                ],
                places: Vec::new(),
                propose_only: false,
            },
            ..Definition::default()
        },
        place,
    );

    let c_write = child_id(&caller.person.0, &k_write);
    let c_read = child_id(&caller.person.0, &k_read);
    *w_child_slot.lock().unwrap() = c_write;
    *r_child_slot.lock().unwrap() = c_read;

    // Child 1 (write seat):
    // - Step 0 delivery 1 (`left = None`): forwards TGT_FIRST("w-s0-first"), then fails before park.
    // - Step 0 delivery 2 (redelivered with unchanged `left = None`): calls TGT_READ (mutates
    //   nested-call ordinal `n` from 0 to 1), then forwards DIFFERENT verb TGT_SECOND("w-s0-blocked")
    //   and parks -> MUST hit occupied slot (refused changed-request conflict, NOT land!).
    // - Step 1 (`left` advanced to landed=1): forwards TGT_SECOND("w-s1-after-advance") -> lands!
    plans.lock().unwrap().insert(
        c_write,
        VecDeque::from([
            SeatPlan::ForwardThenFail {
                verb: TGT_FIRST,
                tag: "w-s0-first".to_string(),
            },
            SeatPlan::ReadThenForward {
                verb: TGT_SECOND,
                tag: "w-s0-blocked".to_string(),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"s1".to_vec(),
                },
            },
            SeatPlan::Forward {
                verb: TGT_SECOND,
                tag: "w-s1-after-advance".to_string(),
                end: DispatchSeatEnd::Ended,
            },
        ]),
    );

    // Child 2 (read seat):
    // - Step 0 (`left = None`): parks cleanly with `left = b"r1"` (no forward).
    // - Step 1 try A (`left = Some(r1)`): forwards TGT_FIRST("r-s1-first"), parks with UNCHANGED `left`.
    // - Step 1 try B (unchanged `left = Some(r1)`): calls TGT_READ + forwards DIFFERENT verb
    //   TGT_SECOND("r-s1-diff-blocked"), parks with UNCHANGED `left` -> MUST NOT land!
    // - Step 1 try C (unchanged `left = Some(r1)`): forwards IDENTICAL TGT_FIRST("r-s1-first"),
    //   parks and ADVANCES `left` -> MUST repeat without executing body a second time!
    // - Step 2 (`left` advanced to landed=2): forwards TGT_SECOND("r-s2-after-advance") -> lands!
    plans.lock().unwrap().insert(
        c_read,
        VecDeque::from([
            SeatPlan::ReadThenForward {
                verb: TGT_READ,
                tag: "r-s0-noop".to_string(),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"r1".to_vec(),
                },
            },
            SeatPlan::Forward {
                verb: TGT_FIRST,
                tag: "r-s1-first".to_string(),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"r2".to_vec(),
                },
            },
            SeatPlan::ReadThenForward {
                verb: TGT_SECOND,
                tag: "r-s1-diff-blocked".to_string(),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"r2".to_vec(),
                },
            },
            SeatPlan::Forward {
                verb: TGT_FIRST,
                tag: "r-s1-first".to_string(),
                end: DispatchSeatEnd::Parked {
                    after_ms: 0,
                    left: b"r2".to_vec(),
                },
            },
            SeatPlan::Forward {
                verb: TGT_SECOND,
                tag: "r-s2-after-advance".to_string(),
                end: DispatchSeatEnd::Ended,
            },
        ]),
    );

    let prompt = RowKey::by_id(
        TGT_TABLE,
        Id::of(Purpose::new("dispatch.hold_defects.d2"), &[b"prompt"]),
    );
    let sp_w = start_child(
        &mut vault,
        Some(caller),
        &SpawnArgs {
            definition: dw.made.definition,
            version: Some(dw.made.version),
            need: Name::new("defect2.write_seat"),
            prompt: prompt.clone(),
            narrowing: Some(Narrowing {
                verbs: vec![
                    TGT_READ,
                    TGT_FIRST,
                    TGT_SECOND,
                    agentdef_verbs::GET,
                    powers::READ,
                ],
                places: vec![place],
            }),
            id: Some(k_write),
        },
        place,
    );
    assert_eq!(sp_w.child, c_write);

    let sp_r = start_child(
        &mut vault,
        Some(caller),
        &SpawnArgs {
            definition: dr.made.definition,
            version: Some(dr.made.version),
            need: Name::new("defect2.read_seat"),
            prompt,
            narrowing: Some(Narrowing {
                verbs: vec![
                    TGT_READ,
                    TGT_FIRST,
                    TGT_SECOND,
                    agentdef_verbs::GET,
                    powers::READ,
                ],
                places: vec![place],
            }),
            id: Some(k_read),
        },
        place,
    );
    assert_eq!(sp_r.child, c_read);

    vault.tick_reports(16);

    assert!(
        *reads_ran.lock().unwrap() >= 2,
        "redelivered seats must actually run inner read to mutate nested-call ordinal before forward"
    );
    let got = landed.lock().unwrap().clone();
    let count = |verb: &Name, tag: &str| got.iter().filter(|(v, t)| v == verb && t == tag).count();
    assert_eq!(count(&TGT_FIRST, "w-s0-first"), 1, "landed: {got:?}");
    assert_eq!(
        count(&TGT_SECOND, "w-s0-blocked"),
        0,
        "redelivery before park with different verb must not land a second effect: {got:?}"
    );
    assert_eq!(
        count(&TGT_SECOND, "w-s1-after-advance"),
        1,
        "advancing left must allow next step to land: {got:?}"
    );

    assert_eq!(
        count(&TGT_FIRST, "r-s1-first"),
        1,
        "identical repeat on unchanged left must not execute a second time: {got:?}"
    );
    assert_eq!(
        count(&TGT_SECOND, "r-s1-diff-blocked"),
        0,
        "redelivery on unchanged left with different verb must not land: {got:?}"
    );
    assert_eq!(
        count(&TGT_SECOND, "r-s2-after-advance"),
        1,
        "advancing left after unchanged retries must allow next step to land: {got:?}"
    );

    let second_receipts = receipts_for(&mut vault, &TGT_SECOND);
    let applied_second = second_receipts
        .iter()
        .filter(|r| r.end == ReceiptEnd::Applied)
        .count();
    assert_eq!(
        applied_second, 2,
        "only the two post-advance TGT_SECOND calls may have Applied receipts: {second_receipts:?}"
    );

    // Blind submission ack stays constant across normal, conflicted, and repeated forwards.
    assert!(
        acks.lock()
            .unwrap()
            .iter()
            .all(|a| *a == InnerCall::DoneNotAtHand(AnswerNotAtHand::Withheld)),
        "blind forward ack must remain constant Withheld: {:?}",
        acks.lock().unwrap()
    );
}

/// Defect 3: A write-capable bound seat that skips `forward` and returns parked `SeatEnded` must
/// still have unrelated pack-state writes (private-row puts, work enqueues, job arms/disarms)
/// refused unconditionally even under an empty agent verb set, while clean park/end continuation
/// bookkeeping still succeeds.
#[test]
fn bound_seat_skipping_forward_cannot_commit_pack_state_under_empty_verb_set() {
    const SK_PACK: Name = Name::new("skseat");
    const SK_DESC: Name = Name::new("skseat.desc");
    const SK_RUN: Name = Name::new("skseat.run");
    const SK_NOTE: Name = Name::new("skseat.note");
    const SK_WORK: Name = Name::new("skseat.work");
    const SK_JOB: Name = Name::new("skseat.job");
    const SK_TABLE: Name = Name::new("skseat.row");
    const SK_FX: Name = Name::new("skseat.fx");
    const SK_ERR: Name = Name::new("skseat.err");

    #[derive(Clone, Copy)]
    enum SkipMode {
        PutPrivateRowParked,
        EnqueueWorkParked,
        DisarmJobParked,
        CleanParkThenEnd,
    }

    fn sk_decl() -> Declaration {
        use pack_agent_dispatch::forms::names as df;
        let mut d = Declaration::new(SK_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(SK_TABLE, SK_TABLE, Shape::Table)];
        d.effects = vec![EffectDecl {
            name: SK_FX,
            guarded: false,
        }];
        d.ports_filled = vec![ports::SEAT];
        d.work = vec![WorkDecl::new(SK_WORK)];
        d.jobs = vec![
            JobDecl::new(SK_JOB, When::PerArming)
                .under_power(SK_JOB)
                .at_its_subject(),
        ];
        let work_verb = VerbDecl {
            callers: Callers::CoreOnly,
            ..VerbDecl::write(
                SK_WORK,
                Name::new("skseat.form.work"),
                Name::new("skseat.form.nothing"),
                STANDING_GRANT_WORK,
                Undo::Unstated,
                &[SK_FX],
            )
        };
        let job_verb = VerbDecl::write(
            SK_JOB,
            Name::new("skseat.form.job"),
            Name::new("skseat.form.nothing"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[SK_FX],
        );
        d.verbs = vec![
            VerbDecl::read(SK_DESC, df::SEAT_NOTHING, df::SEAT_DESCRIBED)
                .filling(ports::SEAT, ports::SEAT_DESCRIBE),
            VerbDecl::write(
                SK_RUN,
                df::SEAT_RUN,
                df::SEAT_ENDED,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[SK_FX],
            )
            .filling(ports::SEAT, ports::SEAT_RUN),
            VerbDecl::read(SK_NOTE, df::SEAT_NOTE, df::SEAT_NOTED)
                .filling(ports::SEAT, ports::SEAT_NOTE),
            work_verb,
            job_verb,
        ];
        d.grant_asked.powers = [SK_DESC, SK_RUN, SK_NOTE, SK_WORK, SK_JOB, powers::READ]
            .into_iter()
            .collect();
        d.words.error_words = vec![SK_ERR];
        d
    }

    struct SkipSeat {
        decl: Declaration,
        modes: Arc<Mutex<BTreeMap<Id, SkipMode>>>,
        work_ran: Arc<Mutex<u32>>,
        clean_seen: Arc<Mutex<Vec<(u32, Option<Vec<u8>>)>>>,
    }

    impl CompiledBody for SkipSeat {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _: &dyn View,
            input: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if name == &SK_WORK {
                *self.work_ran.lock().unwrap() += 1;
                return Ok(Answer {
                    next: NextMove::Done,
                    ..Answer::default()
                });
            }
            if name == &SK_JOB {
                return Ok(Answer::default());
            }
            if name == &SK_DESC {
                return Ok(Answer {
                    output: postcard::to_allocvec(&pack_agent_dispatch::forms::SeatDescribed {
                        outside: false,
                    })
                    .unwrap(),
                    ..Answer::default()
                });
            }
            if name == &SK_NOTE {
                return Ok(Answer {
                    output: postcard::to_allocvec(&pack_agent_dispatch::forms::SeatNoted {
                        taken: false,
                    })
                    .unwrap(),
                    ..Answer::default()
                });
            }
            let frame: ActInput =
                postcard::from_bytes(input).map_err(|_| Refusal::new(SK_ERR, "frame"))?;
            let run: SeatRun =
                postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(SK_ERR, "run"))?;
            let mode = *self
                .modes
                .lock()
                .unwrap()
                .get(&run.id)
                .expect("mode registered for child");
            let parked = |tag: &[u8]| {
                postcard::to_allocvec(&SeatEnded {
                    end: DispatchSeatEnd::Parked {
                        after_ms: 0,
                        left: tag.to_vec(),
                    },
                    undone: Vec::new(),
                    streams: Vec::new(),
                })
                .unwrap()
            };
            // Crucially: NEVER calls `core.forward(...)` in any branch!
            match mode {
                SkipMode::PutPrivateRowParked => {
                    let key = RowKey::by_id(
                        SK_TABLE,
                        Id::of(Purpose::new("dispatch.hold_defects.d3"), &[b"smuggled"]),
                    );
                    Ok(Answer {
                        output: parked(b"p-row"),
                        batch: Batch::new().put(Draft::of(key, SK_TABLE, cx.place, &42u32)),
                        ..Answer::default()
                    })
                }
                SkipMode::EnqueueWorkParked => Ok(Answer {
                    output: parked(b"p-work"),
                    ..Answer::default()
                }
                .enqueuing(SK_WORK, b"smuggled-work", b"payload".to_vec())),
                SkipMode::DisarmJobParked => {
                    let key = RowKey::by_id(
                        SK_TABLE,
                        Id::of(Purpose::new("dispatch.hold_defects.d3"), &[b"job-row"]),
                    );
                    Ok(Answer {
                        output: parked(b"p-arm"),
                        arms: vec![ArmMove::Disarm {
                            job: SK_JOB,
                            about: key,
                        }],
                        ..Answer::default()
                    })
                }
                SkipMode::CleanParkThenEnd => {
                    self.clean_seen
                        .lock()
                        .unwrap()
                        .push((run.landed, run.left.clone()));
                    let end = if run.landed == 0 {
                        DispatchSeatEnd::Parked {
                            after_ms: 0,
                            left: b"clean-next".to_vec(),
                        }
                    } else {
                        DispatchSeatEnd::Ended
                    };
                    Ok(Answer {
                        output: postcard::to_allocvec(&SeatEnded {
                            end,
                            undone: Vec::new(),
                            streams: Vec::new(),
                        })
                        .unwrap(),
                        ..Answer::default()
                    })
                }
            }
        }

        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    let sdecl = sk_decl();
    let modes = Arc::new(Mutex::new(BTreeMap::new()));
    let work_ran = Arc::new(Mutex::new(0u32));
    let clean_seen = Arc::new(Mutex::new(Vec::new()));
    let mut vault = open_vault_with(
        ScriptedSeat::new(),
        vec![(
            sdecl.clone(),
            Box::new(SkipSeat {
                decl: sdecl,
                modes: modes.clone(),
                work_ran: work_ran.clone(),
                clean_seen: clean_seen.clone(),
            }),
        )],
    );

    let place = home();
    let prompt = create_note(&mut vault, "Skip prompt", "empty agent verb set", place);
    // Admitted agent definition narrowed to an EMPTY agent verb set (`narrowing.verbs = []`).
    let (saved, _) = save_and_admit(
        &mut vault,
        definition_fields("empty-verb-agent", vec![powers::READ], Some(SK_PACK)),
        place,
    );
    let owner = vault.owner_person().0;
    let spawn_empty = |vault: &mut Vault, tag: &[u8], mode: SkipMode| -> Id {
        let key = Id::of(Purpose::new("dispatch.hold_defects.d3"), &[tag]);
        let cid = child_id(&owner, &key);
        modes.lock().unwrap().insert(cid, mode);
        let sp = start_child(
            vault,
            None,
            &SpawnArgs {
                definition: saved.made.definition,
                version: Some(saved.made.version),
                need: Name::new("defect3.skip"),
                prompt: prompt.clone(),
                narrowing: Some(Narrowing {
                    verbs: Vec::new(),
                    places: vec![place],
                }),
                id: Some(key),
            },
            place,
        );
        assert_eq!(sp.child, cid);
        cid
    };

    let _c_put = spawn_empty(&mut vault, b"put", SkipMode::PutPrivateRowParked);
    let _c_work = spawn_empty(&mut vault, b"work", SkipMode::EnqueueWorkParked);
    let _c_arm = spawn_empty(&mut vault, b"arm", SkipMode::DisarmJobParked);
    let _c_clean = spawn_empty(&mut vault, b"clean", SkipMode::CleanParkThenEnd);

    vault.tick_reports(14);

    // 1. No smuggled private row may have committed.
    assert!(
        !vault
            .stored_rows()
            .iter()
            .any(|(key, _)| key.table == SK_TABLE),
        "bound seat skipping forward must never commit private pack rows"
    );
    // 2. No smuggled pack work may have executed.
    assert_eq!(
        *work_ran.lock().unwrap(),
        0,
        "bound seat skipping forward must never enqueue pack work"
    );
    // 3. All three pack-state smuggling attempts must be refused `gate.carry_answer_not_kept`.
    let seat_receipts = receipts_for(&mut vault, &SK_RUN);
    let refused_count = seat_receipts
        .iter()
        .filter(|r| {
            r.end == ReceiptEnd::Refused
                && r.word.as_ref().map(|w| w.as_str()) == Some("gate.carry_answer_not_kept")
        })
        .count();
    assert_eq!(
        refused_count, 3,
        "put, enqueue, and arm/disarm without forward must all be refused gate.carry_answer_not_kept: {seat_receipts:?}"
    );
    // 4. Control: clean park -> end continuation without forward still succeeds under empty verbs.
    assert_eq!(
        *clean_seen.lock().unwrap(),
        vec![(0, None), (1, Some(b"clean-next".to_vec()))],
        "clean park/end continuation bookkeeping must still succeed without forward"
    );
    let applied_count = seat_receipts
        .iter()
        .filter(|r| r.end == ReceiptEnd::Applied)
        .count();
    assert_eq!(
        applied_count, 2,
        "clean control child must record 2 applied transport steps: {seat_receipts:?}"
    );
}

/// Under an empty agent verb cut, a non-forwarded bound seat fill may commit source-bound
/// `ReaderRule::ReadersOfSources` rows inside `cut.places`, while Gate STILL blocks:
/// - non-`ReadersOfSources` private puts, work enqueues, and job arms/disarms;
/// - even `ReadersOfSources` puts after `core.forward(...)` (`blind_submitted`);
/// - escalated non-model write verbs (such as `notes.create` and a `model.slot` owner's
///   non-`EFFECT_A_MODEL_ANSWERS` admin write verb) called directly via `core.call_verb`;
/// - `ReadersOfSources` puts outside `active.record.cut.places`.
#[test]
fn native_loop_child_still_blocks_private_writes_escalated_verbs_and_post_forward_puts() {
    const GRD_PACK: Name = Name::new("grdseat");
    const GRD_DESC: Name = Name::new("grdseat.desc");
    const GRD_RUN: Name = Name::new("grdseat.run");
    const GRD_NOTE: Name = Name::new("grdseat.note");
    const GRD_PRIVATE: Name = Name::new("grdseat.private");
    const GRD_SOURCED: Name = Name::new("grdseat.sourced");
    const GRD_FX: Name = Name::new("grdseat.fx");
    const GRD_ERR: Name = Name::new("grdseat.err");

    const MS_PACK: Name = Name::new("model");
    const MS_PORT: Name = Name::new("model.slot");
    const MS_SERVE: Name = Name::new("model.slot.serve");
    const MS_ADMIN_PUT: Name = Name::new("model.provider.put");
    const MS_FX: Name = Name::new("model.fx");

    #[derive(Clone, Copy)]
    enum GuardCase {
        AllowedSourcedRow,
        PrivateRowRefused,
        PostForwardSourcedRefused,
        CallNotesCreateRefused,
        CallSlotAdminWriteRefused,
        OutOfPlaceSourcedRefused,
    }

    fn slot_owner_decl() -> Declaration {
        let mut d = Declaration::new(MS_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: MS_FX,
            guarded: false,
        }];
        d.ports_offered = vec![
            core_pack_api::PortDecl::new(
                MS_PORT,
                Name::new("model.form.req"),
                Name::new("model.form.ans"),
            )
            .with(core_pack_api::PortOperation::new(
                MS_SERVE,
                core_pack_api::Reach::Inside,
                Name::new("model.form.req"),
                Name::new("model.form.ans"),
            )),
        ];
        let extra = [
            Name::new("model.generate.unkept"),
            Name::new("model.bind"),
            Name::new("model.attempt.free.unkept"),
            Name::new("model.heal.report"),
        ];
        d.verbs = std::iter::once(MS_ADMIN_PUT)
            .chain(extra.iter().cloned())
            .map(|v| {
                VerbDecl::write(
                    v,
                    Name::new("model.form.req"),
                    Name::new("model.form.ans"),
                    REVERSIBLE_WORK,
                    Undo::Unstated,
                    &[MS_FX],
                )
            })
            .collect();
        d.grant_asked.powers = std::iter::once(MS_ADMIN_PUT)
            .chain(extra)
            .chain(std::iter::once(powers::READ))
            .collect();
        d
    }

    struct SlotOwnerBody {
        decl: Declaration,
        admin_ran: Arc<Mutex<u32>>,
    }

    impl CompiledBody for SlotOwnerBody {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }
        fn call(
            &self,
            name: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &[u8],
            _: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if name == &MS_ADMIN_PUT {
                *self.admin_ran.lock().unwrap() += 1;
            }
            Ok(Answer::default())
        }
        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    fn grd_decl() -> Declaration {
        use pack_agent_dispatch::forms::names as df;
        let mut d = Declaration::new(GRD_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![
            KindDecl::new(GRD_PRIVATE, GRD_PRIVATE, Shape::Table),
            KindDecl::new(GRD_SOURCED, GRD_SOURCED, Shape::Table)
                .read_by(ReaderRule::ReadersOfSources),
        ];
        d.effects = vec![EffectDecl {
            name: GRD_FX,
            guarded: false,
        }];
        d.ports_filled = vec![ports::SEAT];
        d.verbs = vec![
            VerbDecl::read(GRD_DESC, df::SEAT_NOTHING, df::SEAT_DESCRIBED)
                .filling(ports::SEAT, ports::SEAT_DESCRIBE),
            VerbDecl::write(
                GRD_RUN,
                df::SEAT_RUN,
                df::SEAT_ENDED,
                REVERSIBLE_WORK,
                Undo::Unstated,
                &[GRD_FX],
            )
            .filling(ports::SEAT, ports::SEAT_RUN),
            VerbDecl::read(GRD_NOTE, df::SEAT_NOTE, df::SEAT_NOTED)
                .filling(ports::SEAT, ports::SEAT_NOTE),
        ];
        d.grant_asked.powers = [
            GRD_DESC,
            GRD_RUN,
            GRD_NOTE,
            note_verbs::CREATE,
            MS_ADMIN_PUT,
            powers::READ,
        ]
        .into_iter()
        .collect();
        d.words.error_words = vec![GRD_ERR];
        d
    }

    struct GuardSeat {
        decl: Declaration,
        sourced_kind: KindDecl,
        cases: Arc<Mutex<BTreeMap<Id, GuardCase>>>,
        call_verb_words: Arc<Mutex<BTreeMap<Id, Name>>>,
    }

    impl CompiledBody for GuardSeat {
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
            if name == &GRD_DESC {
                return Ok(Answer {
                    output: postcard::to_allocvec(&pack_agent_dispatch::forms::SeatDescribed {
                        outside: false,
                    })
                    .unwrap(),
                    ..Answer::default()
                });
            }
            if name == &GRD_NOTE {
                return Ok(Answer {
                    output: postcard::to_allocvec(&pack_agent_dispatch::forms::SeatNoted {
                        taken: false,
                    })
                    .unwrap(),
                    ..Answer::default()
                });
            }
            let frame: ActInput =
                postcard::from_bytes(input).map_err(|_| Refusal::new(GRD_ERR, "frame"))?;
            let run: SeatRun =
                postcard::from_bytes(&frame.args).map_err(|_| Refusal::new(GRD_ERR, "run"))?;
            let prompt = run.child.as_ref().expect("child start").prompt.clone();
            let case = *self
                .cases
                .lock()
                .unwrap()
                .get(&run.id)
                .expect("case registered");
            let ended = postcard::to_allocvec(&SeatEnded {
                end: DispatchSeatEnd::Ended,
                undone: Vec::new(),
                streams: Vec::new(),
            })
            .unwrap();
            let put_sourced = |place: Place| -> Result<Batch, Refusal> {
                let writer = WriteContext {
                    writer: core.memory().writer().unwrap_or(Writer {
                        id: cx.actor.id,
                        class: WriterClass::Outside,
                    }),
                    at: cx.at,
                };
                let key = RowKey::by_id(GRD_SOURCED, run.id);
                let draft = Draft::of(key, GRD_SOURCED, place, &run.id);
                core.memory().put_table_row(
                    view,
                    &self.sourced_kind,
                    &writer,
                    draft,
                    &[prompt.clone()],
                )
            };
            match case {
                GuardCase::AllowedSourcedRow => Ok(Answer {
                    output: ended,
                    batch: put_sourced(cx.place)?,
                    ..Answer::default()
                }),
                GuardCase::PrivateRowRefused => {
                    let key = RowKey::by_id(GRD_PRIVATE, run.id);
                    Ok(Answer {
                        output: ended,
                        batch: Batch::new().put(Draft::of(key, GRD_PRIVATE, cx.place, &99u32)),
                        ..Answer::default()
                    })
                }
                GuardCase::PostForwardSourcedRefused => {
                    // Submit a blind forward first, then try to commit even a ReadersOfSources row.
                    let batch = put_sourced(cx.place)?;
                    let fwd_input = ActInput {
                        args: postcard::to_allocvec(&note_create_args(
                            "BlockedFwd",
                            "empty verb cut",
                        ))
                        .unwrap(),
                        ..ActInput::default()
                    }
                    .encode();
                    let _ = core.forward(
                        &note_verbs::CREATE,
                        &fwd_input,
                        &core_pack_api::Narrowing::default(),
                    );
                    Ok(Answer {
                        output: ended,
                        batch,
                        ..Answer::default()
                    })
                }
                GuardCase::CallNotesCreateRefused => {
                    let args = ActInput {
                        args: postcard::to_allocvec(&note_create_args(
                            "EscalatedNote",
                            "must be refused",
                        ))
                        .unwrap(),
                        ..ActInput::default()
                    }
                    .encode();
                    match core.call_verb(&note_verbs::CREATE, &args) {
                        InnerCall::Refused(r) => {
                            self.call_verb_words.lock().unwrap().insert(run.id, r.word);
                        }
                        other => {
                            panic!("notes.create via core.call_verb must be refused: {other:?}")
                        }
                    }
                    Ok(Answer {
                        output: ended,
                        ..Answer::default()
                    })
                }
                GuardCase::CallSlotAdminWriteRefused => {
                    let args = ActInput::default().encode();
                    match core.call_verb(&MS_ADMIN_PUT, &args) {
                        InnerCall::Refused(r) => {
                            self.call_verb_words.lock().unwrap().insert(run.id, r.word);
                        }
                        other => panic!(
                            "slot owner admin write via core.call_verb must be refused: {other:?}"
                        ),
                    }
                    Ok(Answer {
                        output: ended,
                        ..Answer::default()
                    })
                }
                GuardCase::OutOfPlaceSourcedRefused => {
                    // Build a valid ReadersOfSources batch at `elsewhere()` (outside `cut.places = [home()]`).
                    let batch = put_sourced(elsewhere())?;
                    Ok(Answer {
                        output: ended,
                        batch,
                        ..Answer::default()
                    })
                }
            }
        }

        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    let gdecl = grd_decl();
    let sourced_kind = gdecl
        .kinds
        .iter()
        .find(|k| k.name == GRD_SOURCED)
        .cloned()
        .unwrap();
    let mdecl = slot_owner_decl();
    let cases = Arc::new(Mutex::new(BTreeMap::new()));
    let call_verb_words = Arc::new(Mutex::new(BTreeMap::new()));
    let admin_ran = Arc::new(Mutex::new(0u32));
    let mut vault = open_vault_with(
        ScriptedSeat::new(),
        vec![
            (
                mdecl.clone(),
                Box::new(SlotOwnerBody {
                    decl: mdecl,
                    admin_ran: admin_ran.clone(),
                }),
            ),
            (
                gdecl.clone(),
                Box::new(GuardSeat {
                    decl: gdecl,
                    sourced_kind,
                    cases: cases.clone(),
                    call_verb_words: call_verb_words.clone(),
                }),
            ),
        ],
    );

    let place = home();
    let prompt = create_note(&mut vault, "Guard prompt", "strict cut guards", place);
    let (saved, _) = save_and_admit(
        &mut vault,
        definition_fields("guard-seat-agent", vec![powers::READ], Some(GRD_PACK)),
        place,
    );
    let owner = vault.owner_person().0;
    let spawn_case = |vault: &mut Vault, tag: &[u8], case: GuardCase| -> Id {
        let key = Id::of(Purpose::new("dispatch.hold_defects.guard"), &[tag]);
        let cid = child_id(&owner, &key);
        cases.lock().unwrap().insert(cid, case);
        let sp = start_child(
            vault,
            None,
            &SpawnArgs {
                definition: saved.made.definition,
                version: Some(saved.made.version),
                need: Name::new("guard.check"),
                prompt: prompt.clone(),
                narrowing: Some(Narrowing {
                    verbs: Vec::new(),
                    places: vec![place],
                }),
                id: Some(key),
            },
            place,
        );
        assert_eq!(sp.child, cid);
        cid
    };

    let c_ok = spawn_case(&mut vault, b"ok-sourced", GuardCase::AllowedSourcedRow);
    let c_priv = spawn_case(&mut vault, b"priv", GuardCase::PrivateRowRefused);
    let c_post_fwd = spawn_case(
        &mut vault,
        b"post-fwd",
        GuardCase::PostForwardSourcedRefused,
    );
    let c_notes = spawn_case(&mut vault, b"notes", GuardCase::CallNotesCreateRefused);
    let c_admin = spawn_case(
        &mut vault,
        b"slot-admin",
        GuardCase::CallSlotAdminWriteRefused,
    );
    let c_oob = spawn_case(
        &mut vault,
        b"oob-place",
        GuardCase::OutOfPlaceSourcedRefused,
    );

    vault.tick_reports(18);

    // 1. Only the valid in-place non-forwarded ReadersOfSources row committed.
    let sourced_ids: Vec<Id> = vault
        .stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table == GRD_SOURCED)
        .filter_map(|(k, _)| Id::from_stored(&k.key))
        .collect();
    assert_eq!(
        sourced_ids,
        vec![c_ok],
        "only non-forwarded in-place ReadersOfSources row may commit (never post-forward or out-of-place)"
    );
    assert!(
        !vault
            .stored_rows()
            .iter()
            .any(|(k, _)| k.table == GRD_PRIVATE),
        "non-ReadersOfSources private table write must never commit"
    );

    // 2. Escalated non-model write verbs via core.call_verb were both refused gate.run_narrowed.
    let words = call_verb_words.lock().unwrap();
    assert_eq!(
        words.get(&c_notes).map(|w| w.as_str()),
        Some("gate.run_narrowed"),
        "notes.create via core.call_verb must be refused gate.run_narrowed: {words:?}"
    );
    assert_eq!(
        words.get(&c_admin).map(|w| w.as_str()),
        Some("gate.run_narrowed"),
        "model.slot owner admin write via core.call_verb must be refused gate.run_narrowed: {words:?}"
    );
    assert_eq!(*admin_ran.lock().unwrap(), 0);
    assert_eq!(
        stored_note_titles(&mut vault),
        vec!["Guard prompt".to_string()],
        "no escalated note may have been created"
    );

    // 3. Private row and post-forward ReadersOfSources row refused with gate.carry_answer_not_kept;
    //    out-of-place ReadersOfSources row refused with gate.run_narrowed.
    let seat_receipts = receipts_for(&mut vault, &GRD_RUN);
    let not_kept_count = seat_receipts
        .iter()
        .filter(|r| {
            r.end == ReceiptEnd::Refused
                && r.word.as_ref().map(|w| w.as_str()) == Some("gate.carry_answer_not_kept")
        })
        .count();
    assert_eq!(
        not_kept_count, 2,
        "private put ({c_priv:?}) and post-forward ReadersOfSources put ({c_post_fwd:?}) must both be refused gate.carry_answer_not_kept: {seat_receipts:?}"
    );
    let oob_refused_count = seat_receipts
        .iter()
        .filter(|r| {
            r.end == ReceiptEnd::Refused
                && r.word.as_ref().map(|w| w.as_str()) == Some("gate.run_narrowed")
        })
        .count();
    assert_eq!(
        oob_refused_count, 1,
        "out-of-place ReadersOfSources put ({c_oob:?}) must be refused gate.run_narrowed: {seat_receipts:?}"
    );
}

/// End-to-end native `pack-agent-loop` child run under real Gate with an in-test `model.slot`
/// offering pack (`model`) and an in-test `model.slot` wire filler (`wirefill`):
/// - Starter and child person Grants hold NO `model.*` powers and `bound.verbs` is restricted to
///   `["notes.list"]`;
/// - Try 0 persists `loop.step` (`Half::Opened`) with `ReaderRule::ReadersOfSources` lineage;
/// - Try 1 invokes read-only window helpers (`model.offers`, `agentdef.get`) and
///   `model.generate.unkept` -> `model.bind` (writing a pack-owned `model.fill` row in child's
///   place) + `model.attempt.free.unkept` -> `core.call_port` on `model.slot` filler returning a
///   plain-text `CallAnswered`, persists `loop.step` (`Half::Closed`, `StepEnd::Rested`), and ends
///   the child run (`SeatEnd::Ended` / `loop.rested`);
/// - `loop.steps` shows the complete step + plain-text reply to an authorized viewer at child's
///   place and hides it from a viewer authorized only at another place;
/// - Erasing the child prompt erases the `loop.step` rows via `ReadersOfSources` lineage.
#[test]
fn native_loop_child_persists_steps_calls_model_slot_and_completes_plain_text_reply() {
    use core_pack_api::body::EFFECT_A_MODEL_ANSWERS;
    use pack_agent_loop::forms::{
        BoundHead, CallAnswered, CallAsked, CallKind, Finish, OffersAsked, OffersWithContexts,
        Part, Projection, StepEnd, StepShown, StepsAsked, StepsShown,
    };
    use pack_agent_loop::steps::{Half, step_key};
    use pack_agent_loop::{
        PACK as LOOP_PACK, kinds as loop_kinds, verbs as loop_verbs, words as loop_words,
    };

    const MODEL_PACK: Name = Name::new("model");
    const MODEL_SLOT: Name = Name::new("model.slot");
    const MODEL_SLOT_SERVE: Name = Name::new("model.slot.serve");
    const MODEL_FILL: Name = Name::new("model.fill");
    const MODEL_GENERATE_UNKEPT: Name = Name::new("model.generate.unkept");
    const MODEL_BIND: Name = Name::new("model.bind");
    const MODEL_ATTEMPT_FREE_UNKEPT: Name = Name::new("model.attempt.free.unkept");
    const MODEL_OFFERS: Name = Name::new("model.offers");
    const MODEL_PROVIDER_PUT: Name = Name::new("model.provider.put");
    const MODEL_HEAL_REPORT: Name = Name::new("model.heal.report");
    const MODEL_FX_ROWS: Name = Name::new("model.rows");
    const MODEL_FX_WALK: Name = Name::new("model.walk_bound");
    const MODEL_FX_SENT: Name = Name::new("model.request_sent");
    const MODEL_ERR: Name = Name::new("model.test_err");

    const WIREFILL_PACK: Name = Name::new("wirefill");
    const WIREFILL_SERVE: Name = Name::new("wirefill.serve");
    const WIREFILL_FX: Name = Name::new("wirefill.request_rows");
    const WIREFILL_ERR: Name = Name::new("wirefill.test_err");

    const FORM_SLOT_REQ: Name = Name::new("model.form.slot_request");
    const FORM_SLOT_ANS: Name = Name::new("model.form.slot_answer");
    const FORM_CALL_ASKED: Name = Name::new("model.form.call_asked");
    const FORM_CALL_ANSWERED: Name = Name::new("model.form.call_answered");
    const FORM_OFFERS_ASKED: Name = Name::new("model.form.offers_asked");
    const FORM_OFFERS_SHOWN: Name = Name::new("model.form.offers_shown");
    const FORM_BOUND: Name = Name::new("model.form.bound");
    const FORM_PROVIDER: Name = Name::new("model.form.provider");
    const FORM_ROWS_CHANGED: Name = Name::new("model.form.rows_changed");

    const REPLY_TEXT: &str = "Plain text child reply from model slot.";
    const MODEL_NAME: &str = "test-slot-model";
    const PROMPT_TEXT: &str = "Answer directly in plain text.";

    #[derive(Clone, Copy, Serialize)]
    enum LocalityWire {
        OnDevice,
    }

    #[derive(Clone, Copy, Serialize)]
    #[allow(dead_code)]
    enum PaidByWire {
        Use,
        Plan,
        Free,
    }

    #[derive(Serialize)]
    struct OfferAbleWire {
        offer: String,
        model: String,
        provider: String,
        locality: LocalityWire,
        paid: PaidByWire,
    }

    #[derive(Serialize)]
    struct OfferRouteWire {
        offer: String,
        route_name: String,
        host: Option<String>,
    }

    #[derive(Serialize)]
    struct OffersShownWire {
        role: String,
        able: Vec<OfferAbleWire>,
        unable: Vec<()>,
    }

    #[derive(Serialize)]
    struct OffersShownOnRoutesWire {
        offers: OffersShownWire,
        routes: Vec<OfferRouteWire>,
    }

    #[derive(Serialize)]
    struct OffersWithContextsWire {
        offers: OffersShownOnRoutesWire,
        contexts: Vec<u64>,
    }

    #[derive(Serialize)]
    struct ServedByWire {
        offer: String,
        model: String,
        locality: LocalityWire,
        passed_over: Vec<()>,
        cost: Option<u64>,
        attempt: Id,
        model_answered: Option<String>,
    }

    #[derive(Serialize)]
    struct CallAnsweredWire {
        parts: Vec<Part>,
        finish: Finish,
        usage: Option<()>,
        served: ServedByWire,
        partial: Option<()>,
    }

    #[derive(Default)]
    struct ModelCounters {
        offers: u32,
        generate: u32,
        bind: u32,
        attempt: u32,
        filler: u32,
        provider_put: u32,
        filler_texts: Vec<String>,
    }

    fn test_model_router_decl() -> Declaration {
        let mut d = Declaration::new(MODEL_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.kinds = vec![KindDecl::new(MODEL_FILL, MODEL_FILL, Shape::Table)];
        d.effects = vec![
            EffectDecl {
                name: MODEL_FX_ROWS,
                guarded: false,
            },
            EffectDecl {
                name: MODEL_FX_WALK,
                guarded: false,
            },
            EffectDecl {
                name: MODEL_FX_SENT,
                guarded: false,
            },
        ];
        d.ports_offered = vec![
            core_pack_api::PortDecl::new(MODEL_SLOT, FORM_SLOT_REQ, FORM_SLOT_ANS).with(
                core_pack_api::PortOperation::new(
                    MODEL_SLOT_SERVE,
                    core_pack_api::Reach::Inside,
                    FORM_SLOT_REQ,
                    FORM_SLOT_ANS,
                ),
            ),
        ];
        let mut generate = VerbDecl::write(
            MODEL_GENERATE_UNKEPT,
            FORM_CALL_ASKED,
            FORM_CALL_ANSWERED,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[MODEL_FX_WALK, EFFECT_A_MODEL_ANSWERS],
        );
        generate.answer_not_kept = true;
        let bind = VerbDecl::write(
            MODEL_BIND,
            FORM_OFFERS_ASKED,
            FORM_BOUND,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[MODEL_FX_WALK, MODEL_FX_ROWS],
        );
        let mut attempt = VerbDecl::write(
            MODEL_ATTEMPT_FREE_UNKEPT,
            FORM_CALL_ASKED,
            FORM_CALL_ANSWERED,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[MODEL_FX_SENT, MODEL_FX_ROWS, EFFECT_A_MODEL_ANSWERS],
        )
        .calling(MODEL_SLOT, MODEL_SLOT_SERVE);
        attempt.answer_not_kept = true;
        let mut offers = VerbDecl::read(MODEL_OFFERS, FORM_OFFERS_ASKED, FORM_OFFERS_SHOWN);
        offers.power = MODEL_BIND;
        let provider_put = VerbDecl::write(
            MODEL_PROVIDER_PUT,
            FORM_PROVIDER,
            FORM_ROWS_CHANGED,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[MODEL_FX_ROWS],
        );
        let heal_report = VerbDecl::write(
            MODEL_HEAL_REPORT,
            FORM_PROVIDER,
            FORM_ROWS_CHANGED,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[MODEL_FX_ROWS],
        );
        d.verbs = vec![generate, bind, attempt, offers, provider_put, heal_report];
        d.grant_asked.powers = [
            MODEL_GENERATE_UNKEPT,
            MODEL_BIND,
            MODEL_ATTEMPT_FREE_UNKEPT,
            MODEL_OFFERS,
            MODEL_PROVIDER_PUT,
            MODEL_HEAL_REPORT,
            powers::READ,
        ]
        .into_iter()
        .collect();
        d.words.error_words = vec![MODEL_ERR];
        d
    }

    struct TestModelRouterBody {
        decl: Declaration,
        counters: Arc<Mutex<ModelCounters>>,
    }

    impl CompiledBody for TestModelRouterBody {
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
                .map_err(|_| Refusal::new(MODEL_ERR, "invalid model ActInput"))?;
            if name == &MODEL_OFFERS {
                let _asked: OffersAsked = postcard::from_bytes(&frame.args)
                    .map_err(|_| Refusal::new(MODEL_ERR, "invalid OffersAsked"))?;
                self.counters.lock().unwrap().offers += 1;
                let wire = OffersWithContextsWire {
                    offers: OffersShownOnRoutesWire {
                        offers: OffersShownWire {
                            role: "chat".to_string(),
                            able: vec![OfferAbleWire {
                                offer: "wirefill-chat".to_string(),
                                model: MODEL_NAME.to_string(),
                                provider: "wirefill".to_string(),
                                locality: LocalityWire::OnDevice,
                                paid: PaidByWire::Free,
                            }],
                            unable: Vec::new(),
                        },
                        routes: vec![OfferRouteWire {
                            offer: "wirefill-chat".to_string(),
                            route_name: "model.route.wirefill-chat".to_string(),
                            host: None,
                        }],
                    },
                    contexts: vec![32_768],
                };
                let bytes = postcard::to_allocvec(&wire).expect("OffersWithContexts encodes");
                let decoded: OffersWithContexts =
                    postcard::from_bytes(&bytes).expect("wire matches OffersWithContexts");
                assert_eq!(decoded.contexts, vec![32_768]);
                return Ok(Answer {
                    output: bytes,
                    ..Answer::default()
                });
            }
            if name == &MODEL_BIND {
                let _asked: OffersAsked = postcard::from_bytes(&frame.args)
                    .map_err(|_| Refusal::new(MODEL_ERR, "invalid bind OffersAsked"))?;
                self.counters.lock().unwrap().bind += 1;
                let key = RowKey::by_id(MODEL_FILL, cx.act);
                let batch = Batch::new().put(Draft::of(key, MODEL_FILL, cx.place, &cx.at));
                let output =
                    postcard::to_allocvec(&BoundHead { at: cx.at }).expect("BoundHead encodes");
                return Ok(Answer {
                    output,
                    batch,
                    ..Answer::default()
                });
            }
            if name == &MODEL_ATTEMPT_FREE_UNKEPT {
                self.counters.lock().unwrap().attempt += 1;
                let port_call =
                    PortCall::new(MODEL_SLOT, MODEL_SLOT_SERVE).filled_by(WIREFILL_PACK);
                let bytes = match core.call_port(&port_call, &frame.args, None) {
                    PortAnswer::Answered(bytes) => bytes,
                    PortAnswer::Refused(r) => return Err(r),
                    other => {
                        return Err(Refusal::new(
                            MODEL_ERR,
                            format!("unexpected model.slot answer: {other:?}"),
                        ));
                    }
                };
                return Ok(Answer {
                    output: bytes,
                    ..Answer::default()
                });
            }
            if name == &MODEL_GENERATE_UNKEPT {
                let call: CallAsked = postcard::from_bytes(&frame.args)
                    .map_err(|_| Refusal::new(MODEL_ERR, "invalid CallAsked"))?;
                self.counters.lock().unwrap().generate += 1;
                let bind_in = ActInput {
                    args: postcard::to_allocvec(&OffersAsked {
                        bind: call.bind.clone(),
                        kind: CallKind::Generate,
                    })
                    .expect("OffersAsked encodes"),
                    ..ActInput::default()
                }
                .encode();
                match core.call_verb(&MODEL_BIND, &bind_in) {
                    InnerCall::Done(bytes) => {
                        let _: BoundHead = postcard::from_bytes(&bytes)
                            .map_err(|_| Refusal::new(MODEL_ERR, "invalid BoundHead"))?;
                    }
                    InnerCall::Refused(r) => return Err(r),
                    other => {
                        return Err(Refusal::new(
                            MODEL_ERR,
                            format!("unexpected model.bind answer: {other:?}"),
                        ));
                    }
                }
                let attempt_in = ActInput {
                    args: frame.args,
                    ..ActInput::default()
                }
                .encode();
                let bytes = match core.call_verb(&MODEL_ATTEMPT_FREE_UNKEPT, &attempt_in) {
                    InnerCall::Done(bytes) => bytes,
                    InnerCall::Refused(r) => return Err(r),
                    other => {
                        return Err(Refusal::new(
                            MODEL_ERR,
                            format!("unexpected model.attempt.free.unkept answer: {other:?}"),
                        ));
                    }
                };
                let _: CallAnswered = postcard::from_bytes(&bytes)
                    .map_err(|_| Refusal::new(MODEL_ERR, "invalid CallAnswered"))?;
                return Ok(Answer {
                    output: bytes,
                    ..Answer::default()
                });
            }
            if name == &MODEL_PROVIDER_PUT {
                self.counters.lock().unwrap().provider_put += 1;
                return Ok(Answer::default());
            }
            if name == &MODEL_HEAL_REPORT {
                return Ok(Answer::default());
            }
            Err(Refusal::new(MODEL_ERR, format!("unknown verb {name}")))
        }

        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    fn test_wirefill_decl() -> Declaration {
        let mut d = Declaration::new(WIREFILL_PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl {
            name: WIREFILL_FX,
            guarded: false,
        }];
        d.ports_filled = vec![MODEL_SLOT];
        let mut serve = VerbDecl::write(
            WIREFILL_SERVE,
            FORM_SLOT_REQ,
            FORM_SLOT_ANS,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[WIREFILL_FX],
        )
        .filling(MODEL_SLOT, MODEL_SLOT_SERVE);
        serve.answer_not_kept = true;
        d.verbs = vec![serve];
        d.grant_asked.powers = [WIREFILL_SERVE, powers::READ].into_iter().collect();
        d.words.error_words = vec![WIREFILL_ERR];
        d
    }

    struct TestWireFillBody {
        decl: Declaration,
        counters: Arc<Mutex<ModelCounters>>,
    }

    impl CompiledBody for TestWireFillBody {
        fn pin(&self) -> Pin {
            self.decl.pin()
        }

        fn call(
            &self,
            name: &Name,
            cx: &ActContext,
            _view: &dyn View,
            input: &[u8],
            _core: &dyn CoreCalls,
        ) -> Result<Answer, Refusal> {
            if name != &WIREFILL_SERVE {
                return Err(Refusal::new(WIREFILL_ERR, format!("unknown verb {name}")));
            }
            let frame: ActInput = postcard::from_bytes(input)
                .map_err(|_| Refusal::new(WIREFILL_ERR, "invalid filler ActInput"))?;
            let call: CallAsked = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(WIREFILL_ERR, "invalid filler CallAsked"))?;
            {
                let mut guard = self.counters.lock().unwrap();
                guard.filler += 1;
                for msg in &call.messages {
                    for part in &msg.parts {
                        if let Part::Text { text, .. } = part {
                            guard.filler_texts.push(text.clone());
                        }
                    }
                }
            }
            let wire = CallAnsweredWire {
                parts: vec![Part::Text {
                    text: format!("rest()\n{REPLY_TEXT}"),
                    signature: None,
                }],
                finish: Finish::Stop,
                usage: None,
                served: ServedByWire {
                    offer: "wirefill-chat".to_string(),
                    model: MODEL_NAME.to_string(),
                    locality: LocalityWire::OnDevice,
                    passed_over: Vec::new(),
                    cost: None,
                    attempt: cx.act,
                    model_answered: None,
                },
                partial: None,
            };
            let bytes = postcard::to_allocvec(&wire).expect("CallAnswered encodes");
            let decoded: CallAnswered =
                postcard::from_bytes(&bytes).expect("wire matches CallAnswered");
            assert_eq!(decoded.finish, Finish::Stop);
            assert_eq!(decoded.served.model, MODEL_NAME);
            Ok(Answer {
                output: bytes,
                ..Answer::default()
            })
        }

        fn hook(
            &self,
            _: &Name,
            _: &ActContext,
            _: &dyn View,
            _: &HookPoint,
        ) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(vec![HookOutcome::Continue])
        }
    }

    let counters = Arc::new(Mutex::new(ModelCounters::default()));
    let model_decl = test_model_router_decl();
    let filler_decl = test_wirefill_decl();
    let agentdef_decl = pack_agent_definitions::declaration();
    let notes_decl = pack_notes::declaration();
    let dispatch_decl = pack_agent_dispatch::declaration();
    let loop_decl = pack_agent_loop::declaration();

    let build = Build::default()
        .with_pack(agentdef_decl.clone(), pack_agent_definitions::body())
        .with_pack(notes_decl.clone(), pack_notes::body())
        .with_pack(
            model_decl.clone(),
            TestModelRouterBody {
                decl: model_decl.clone(),
                counters: counters.clone(),
            },
        )
        .with_pack(
            filler_decl.clone(),
            TestWireFillBody {
                decl: filler_decl.clone(),
                counters: counters.clone(),
            },
        )
        .with_pack(dispatch_decl.clone(), pack_agent_dispatch::body())
        .with_pack(loop_decl.clone(), pack_agent_loop::body());

    let mut vault = Vault::open(build);
    for decl in [
        &agentdef_decl,
        &notes_decl,
        &model_decl,
        &filler_decl,
        &dispatch_decl,
        &loop_decl,
    ] {
        vault.install(decl);
    }
    vault.never_ask_for_reversible_work();

    let place = home();
    let other_place = elsewhere();
    let prompt = create_note(&mut vault, "Native child prompt", PROMPT_TEXT, place);

    // Definition bound to the real native `loop` seat with ONLY `notes.list` (zero model powers).
    let (saved, _) = save_and_admit(
        &mut vault,
        definition_fields("native-loop-child", vec![note_verbs::LIST], Some(LOOP_PACK)),
        place,
    );

    // Non-Owner starter person holding ZERO `model.*` or `loop.seat.run` powers.
    let starter = vault.let_in("NativeChildStarter", Some(place));
    vault.give(
        Holder::person(starter.person),
        None,
        &[
            dispatch_verbs::SPAWN,
            agentdef_verbs::GET,
            agentdef_verbs::SEAT_OF,
            powers::READ,
            note_verbs::LIST,
        ],
        Reach::At(place),
    );

    // Authorized viewer at child's place vs viewer authorized to read ONLY at `elsewhere()`.
    let viewer_home = vault.let_in("NativeHomeViewer", Some(place));
    vault.give(
        Holder::person(viewer_home.person),
        None,
        &[loop_verbs::STEPS, powers::READ],
        Reach::At(place),
    );
    let viewer_other = vault.let_in("NativeElsewhereViewer", Some(other_place));
    vault.give(
        Holder::person(viewer_other.person),
        None,
        &[loop_verbs::STEPS],
        Reach::Vault,
    );
    vault.give(
        Holder::person(viewer_other.person),
        None,
        &[powers::READ],
        Reach::At(other_place),
    );

    let spawned = start_child(
        &mut vault,
        Some(starter),
        &SpawnArgs {
            definition: saved.made.definition,
            version: Some(saved.made.version),
            need: Name::new("native.child.reply"),
            prompt: prompt.clone(),
            narrowing: Some(Narrowing {
                verbs: vec![note_verbs::LIST],
                places: vec![place],
            }),
            id: None,
        },
        place,
    );
    let child = spawned.child;
    let opened_key = step_key(&child, 0, Half::Opened);
    let closed_key = step_key(&child, 0, Half::Closed);

    // Try 0: opens step 0 (`Half::Opened`) with ReadersOfSources lineage and sends nothing yet.
    vault.tick_after(100);
    let rows_after_try0 = vault.stored_rows();
    assert!(
        rows_after_try0.iter().any(|(k, _)| *k == opened_key),
        "Try 0 must persist loop.step Half::Opened row for child"
    );
    assert!(
        !rows_after_try0.iter().any(|(k, _)| *k == closed_key),
        "Try 0 must not close step 0 before Try 1 sends"
    );
    assert!(
        rows_after_try0
            .iter()
            .any(|(k, _)| k.table == Name::new("memory.lineage")),
        "Try 0 ReadersOfSources put must persist memory.lineage side row"
    );
    {
        let c = counters.lock().unwrap();
        assert_eq!(c.generate, 0, "Try 0 must not call model.generate.unkept");
        assert_eq!(c.bind, 0);
        assert_eq!(c.attempt, 0);
        assert_eq!(c.filler, 0);
    }

    // Reopen after inspecting stored rows (`stored_rows` closes the vault) and run Try 1:
    // invokes window read helpers + model.generate.unkept -> model.bind +
    // model.attempt.free.unkept -> wirefill.serve, closes step 0 Rested, and ends SeatEnd::Ended.
    vault.reopen();
    vault.tick_reports(6);

    {
        let c = counters.lock().unwrap();
        assert!(
            c.offers >= 1,
            "Try 1 window build must call read-only model.offers helper (got {})",
            c.offers
        );
        assert_eq!(
            c.generate, 1,
            "expected exactly 1 model.generate.unkept call"
        );
        assert_eq!(c.bind, 1, "expected exactly 1 inner model.bind call");
        assert_eq!(
            c.attempt, 1,
            "expected exactly 1 inner model.attempt.free.unkept call"
        );
        assert_eq!(
            c.filler, 1,
            "expected exactly 1 model.slot wirefill.serve call"
        );
        assert_eq!(c.provider_put, 0, "admin model.provider.put must never run");
        assert!(
            c.filler_texts.iter().any(|t| t.contains(PROMPT_TEXT)),
            "model.slot filler must receive child prompt text: {:?}",
            c.filler_texts
        );
    }

    let rows_after_try1 = vault.stored_rows();
    assert!(
        rows_after_try1.iter().any(|(k, _)| *k == opened_key),
        "loop.step Half::Opened must stand after Try 1"
    );
    assert!(
        rows_after_try1.iter().any(|(k, _)| *k == closed_key),
        "loop.step Half::Closed must stand after Try 1"
    );
    assert!(
        rows_after_try1
            .iter()
            .any(|(k, r)| k.table == MODEL_FILL && r.place == place),
        "model.bind must persist its pack-owned fill row in the child's place"
    );

    let seat_receipts = receipts_for(&mut vault, &loop_verbs::SEAT_RUN);
    assert!(
        seat_receipts
            .iter()
            .any(|r| r.end == ReceiptEnd::Applied
                && r.word.as_ref() == Some(&loop_words::STEP_OPENED)),
        "Try 0 loop.seat.run must end Applied with loop.step_opened: {seat_receipts:?}"
    );
    assert!(
        seat_receipts
            .iter()
            .any(|r| r.end == ReceiptEnd::Applied && r.word.as_ref() == Some(&loop_words::RESTED)),
        "Try 1 loop.seat.run must end Applied with loop.rested (SeatEnd::Ended): {seat_receipts:?}"
    );
    assert!(
        seat_receipts.iter().all(|r| r.end == ReceiptEnd::Applied),
        "no loop.seat.run try may be refused: {seat_receipts:?}"
    );
    let step_receipts = receipts_for(&mut vault, &dispatch_verbs::STEP);
    assert!(
        step_receipts.len() >= 2 && step_receipts.iter().all(|r| r.end == ReceiptEnd::Applied),
        "dispatch.step tries must complete cleanly: {step_receipts:?}"
    );

    vault.reopen();

    // `loop.steps` shows the complete step + plain-text reply to an authorized viewer at `place`.
    let asked = StepsAsked {
        run: child,
        from: 0,
        size: None,
        projection: Projection::Whole,
    };
    let ans = vault.call_as(&viewer_home.key, loop_verbs::STEPS, &asked, place);
    let (bytes, _) = proofs_host::done(ans, &loop_verbs::STEPS);
    let shown: StepsShown = postcard::from_bytes(&bytes).expect("StepsShown decodes");
    assert_eq!(
        shown.count, 1,
        "authorized home viewer must see 1 step: {shown:?}"
    );
    let closed = match &shown.steps[..] {
        [
            StepShown::Whole {
                step: 0,
                opened: Some(_),
                closed: Some(closed),
            },
        ]
        | [
            StepShown::InContext {
                step: 0,
                opened: Some(_),
                closed: Some(closed),
                ..
            },
        ] => closed,
        other => panic!("expected one complete opened+closed step 0: {other:?}"),
    };
    assert_eq!(closed.end, StepEnd::Rested);
    let replied = closed.replied.as_ref().expect("replied present");
    assert_eq!(replied.program, None);
    assert_eq!(replied.reply, REPLY_TEXT);
    assert_eq!(replied.model, MODEL_NAME);

    // Viewer authorized only at `elsewhere()` sees 0 steps at both `elsewhere()` and `place`.
    for query_place in [other_place, place] {
        let ans = vault.call_as(&viewer_other.key, loop_verbs::STEPS, &asked, query_place);
        let (bytes, _) = proofs_host::done(ans, &loop_verbs::STEPS);
        let hidden: StepsShown = postcard::from_bytes(&bytes).expect("StepsShown decodes");
        assert_eq!(
            hidden.count, 0,
            "viewer without read access at child place must not see child steps at {query_place:?}: {hidden:?}"
        );
        assert!(hidden.steps.is_empty());
    }

    // Erasing the child prompt erases the `loop.step` rows via `ReadersOfSources` lineage.
    vault.erase(&prompt, place);
    let ans = vault.call_as(&viewer_home.key, loop_verbs::STEPS, &asked, place);
    let (bytes, _) = proofs_host::done(ans, &loop_verbs::STEPS);
    let after_erase: StepsShown = postcard::from_bytes(&bytes).expect("StepsShown decodes");
    assert_eq!(after_erase.count, 0);
    assert!(after_erase.steps.is_empty());
    let remaining_steps: Vec<_> = vault
        .stored_rows()
        .into_iter()
        .filter(|(k, _)| k.table == loop_kinds::STEP && (*k == opened_key || *k == closed_key))
        .collect();
    assert!(
        remaining_steps.is_empty(),
        "erasing child prompt must erase ReadersOfSources loop.step rows: {remaining_steps:?}"
    );
}
