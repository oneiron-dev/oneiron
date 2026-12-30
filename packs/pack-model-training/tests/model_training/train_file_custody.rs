//! The files of a result through the Gate, and what a take adds to the run's receipt: once the vault was opened again,
//! `train.read` shows the files of the attempt that succeeded, and what the compute told of the run. The machine here
//! and the service outside are stand-ins; a step of the test's changes what one of them tells.

use crate::base;
use crate::connector;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::form;
use core_pack_api::rows::store::{BlobHash, RowKey, Want};
use core_vault::log::log_place;
use crate::harness::{Build, Vault, done, home, notes, prepare};
use pack_gpu_jobs::declaration::retry_entry;
use pack_gpu_jobs::forms::{
    AttemptPhase, End, OrderRef, OrderSeen, OrderState, ScopeOutput, ScopeState,
};
use pack_gpu_jobs::{keys, words as ends};
use pack_model_training::formats::KeptFile;
use pack_model_training::forms::{
    Attempt, AttemptEnd, CheckpointPin, ComputeState, Controls, Evidence, FileKind, FilePin,
    Measure, ProbeCase, ProbeOutcome, ProbePlan, RunOutcome, RunRef, RunSeen, RunState, StartArgs,
    StartOutsideArgs, gpu,
};
use pack_model_training::timeline::{
    DataTimeline, ExecutedPhase, MixturePin, ParentCheckpoint, PhaseOutcome, PlannedPhase,
    TrainingBoundary,
};
use pack_model_training::{gpu as jobs, kinds, pure, verbs, words};
use proofs_host::{Steered, Steps, decode};
use serde::Serialize;
use std::collections::VecDeque;
use crate::trainer_scope::{self, FINISH, Finish};

const MODEL: &str = "model.gguf";
/// The most bytes of one part.
const PART: usize = 64 << 20;
/// The end of a model that is longer than one part.
const LAST: &[u8] = b"the last of the weights";
/// What somebody typed into a service's report.
const TYPED: &str = "my sister's letters";

fn bytes(value: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

fn pin_of(name: &str, bytes: &[u8]) -> FilePin {
    FilePin {
        name: name.into(),
        bytes: bytes.len() as u64,
        hash: BlobHash::of(bytes),
    }
}

/// The vault every part of the test goes on in, what its runs are made of, and the test's step before the next call of
/// the trainer's scope, of the service and of the pack itself.
struct Scene {
    vault: Vault,
    rows: Vec<RowKey>,
    base: CheckpointPin,
    scope: Steps,
    service: Steps,
    train: Steps,
}

/// The scene, where an attempt whose machine is lost is tried once more.
fn scene() -> Scene {
    let mut scene = unconfirmed_scene();
    crate::harness::confirm_rights(&mut scene.vault);
    scene
}

fn unconfirmed_scene() -> Scene {
    let [scope, service, train] = [(); 3].map(|()| Steps::default());
    let (machine, trainer) = trainer_scope::filler();
    let (shop, trainshop) = connector::connector(connector::Faults::default());
    let build = Build::default()
        .with_pack(
            proofs_test_client::declaration(),
            proofs_test_client::body(),
        )
        .with_pack(pack_gpu_jobs::declaration(), pack_gpu_jobs::body())
        .with_pack(
            pack_model_training::declaration(),
            Steered::new(pack_model_training::body(), train.clone()),
        )
        .with_pack(machine.clone(), Steered::new(trainer, scope.clone()))
        .with_pack(shop.clone(), Steered::new(trainshop, service.clone()));
    let mut vault = Vault::open(build);
    for pack in [
        proofs_test_client::declaration(),
        pack_gpu_jobs::declaration(),
        pack_model_training::declaration(),
        machine,
        shop,
    ] {
        vault.install(&pack);
    }
    let filler = Value::Text(trainer_scope::FILLER.into());
    vault.put_setting(keys::SCOPE_FILLED_BY, filler);
    vault.put_setting(keys::MACHINE_EXECUTION, Value::Name(Name::new("on")));
    let once_more = [(ends::LOST.to_string(), retry_entry(1, 0))];
    vault.put_setting(keys::RETRY, Value::Map(once_more.into()));
    vault.never_ask_for_reversible_work();
    let rows = notes(&mut vault, 24, "rows to train on");
    let base = base::kept_base(&mut vault);
    Scene {
        vault,
        rows,
        base,
        scope,
        service,
        train,
    }
}

impl Scene {
    fn prepared(&mut self) -> Id {
        prepare(&mut self.vault, self.rows.clone()).run
    }

    /// The Owner starts a run here whose recipe writes the one file `model.gguf`: the run and its order.
    fn ordered(&mut self) -> (Id, Id) {
        let run = self.prepared();
        let device = gpu::DeviceClaim {
            kind: Name::new("gpu"),
            count: 1,
            memory_mib: 8_000,
            features: Vec::new(),
            sharing: gpu::Sharing::Exclusive,
        };
        let start = StartArgs {
            run,
            base: self.base.clone(),
            recipe: "lora-small".into(),
            request: gpu::Request {
                threads: 4,
                memory_mib: 16_000,
                disk_mib: 1_000,
                devices: vec![device],
                tools: Vec::new(),
                whole_machine: false,
            },
            writes: vec![(FileKind::Weights, MODEL.into())],
        };
        let started: RunOutcome = self.vault.owner(verbs::START, &start, home());
        let RunState::Ordered { order } = started.state else {
            panic!("a start here is ordered: {started:?}")
        };
        (run, order)
    }

    /// The order as `gpu-jobs` answers it. The pack spells that answer again with the same bytes.
    fn order(&mut self, order: Id) -> OrderSeen {
        let read = OrderRef { order };
        let answer = self.vault.owner_answer(jobs::ORDER_READ, &read, home());
        let (told, _) = done(answer, &jobs::ORDER_READ);
        assert_eq!(bytes(&decode::<gpu::OrderSeen>(&told)), told);
        decode(&told)
    }

    /// Ticks until the order got there.
    fn ticks_until(&mut self, order: Id, there: impl Fn(&OrderSeen) -> bool) -> OrderSeen {
        for _ in 0..8 {
            let seen = self.order(order);
            if there(&seen) {
                return seen;
            }
            self.vault.tick_after(31_000);
        }
        panic!("the order did not get there: {:?}", self.order(order))
    }

    /// The trainer of the order's attempt `n` leaves with these files written, and the scope tells that end as `tell`
    /// changes it.
    fn ends(
        &mut self,
        order: Id,
        n: u16,
        written: &[(&str, &[u8])],
        tell: impl FnOnce(&mut End, &mut Vec<ScopeOutput>) + Send + 'static,
    ) {
        let seen = self.ticks_until(order, |seen| {
            let mut attempts = seen.attempts.iter();
            attempts.any(|(of, attempt)| *of == n && attempt.phase == AttemptPhase::Running)
        });
        let written = written.iter();
        let finish = Finish {
            key: seen.attempts[usize::from(n) - 1].1.key,
            outputs: written
                .map(|(name, bytes)| (name.to_string(), bytes.to_vec()))
                .collect(),
        };
        let ended = self.vault.owner_answer(FINISH, &finish, log_place());
        done(ended, &FINISH);
        let look_up = Name::new("trainer-scope.look_up");
        self.scope.next(look_up, move |call| {
            let mut answer = call.answer()?;
            let ScopeState::Ended {
                mut end,
                mut outputs,
            } = decode(&answer.output)
            else {
                panic!("the trainer left")
            };
            tell(&mut end, &mut outputs);
            answer.output = bytes(&ScopeState::Ended { end, outputs });
            Ok(answer)
        });
        self.ticks_until(order, |seen| {
            let mut attempts = seen.attempts.iter();
            attempts.any(|(of, attempt)| *of == n && attempt.end.is_some())
        });
    }

    /// The Owner takes the run, and reads it once the vault was opened again: the reading, and what its take was told.
    fn takes(&mut self, run: Id) -> (RunSeen, Evidence) {
        let taken: RunOutcome = self.vault.owner(verbs::TAKE, &RunRef { run }, home());
        self.vault.reopen();
        let seen: RunSeen = self.vault.owner(verbs::READ, &RunRef { run }, home());
        assert_eq!(seen.row.state, taken.state);
        let receipt = seen.row.receipt.as_ref().expect("the run has a receipt");
        let evidence = receipt.take.evidence.clone();
        (seen, evidence.expect("the run was over at its take"))
    }
}

/// The attempt's machine was lost.
fn lost(end: &mut End, _: &mut Vec<ScopeOutput>) {
    (end.cause, end.exit) = (ends::LOST, None);
}

/// The scope answers the next stretches of an output with these, one after another.
fn serves(scope: &Steps, mut stretches: VecDeque<Vec<u8>>) {
    let Some(stretch) = stretches.pop_front() else {
        return;
    };
    let after = scope.clone();
    scope.next(Name::new("trainer-scope.output"), move |call| {
        let mut answer = call.answer()?;
        answer.output = stretch;
        serves(&after, stretches);
        Ok(answer)
    });
}

/// The first attempt is lost after it wrote some of the model; the second succeeds with a model longer than one part.
/// The run's file is the second one's, whole, and the receipt has both attempts.
fn the_model_of_the_attempt_that_succeeded_is_kept_in_parts(scene: &mut Scene) {
    let (run, order) = scene.ordered();
    scene.ends(order, 1, &[(MODEL, b"half a model")], lost);
    let stretches = [vec![7; PART], LAST.to_vec()];
    let parts = stretches.each_ref().map(|part| BlobHash::of(part));
    let model = pin_of(MODEL, &stretches.concat());
    let (scope, whole) = (scene.scope.clone(), model.clone());
    scene.ends(order, 2, &[(MODEL, b"")], move |_, outputs| {
        outputs[0] = ScopeOutput {
            name: whole.name,
            hash: whole.hash,
            bytes: whole.bytes,
        };
        serves(&scope, stretches.into());
    });
    let told = scene.ticks_until(order, |seen| seen.state.state == OrderState::Done);

    let (seen, evidence) = scene.takes(run);
    let digest = pure::checkpoint_digest(&CheckpointPin {
        model: scene.base.model.clone(),
        files: vec![model.clone()],
    });
    assert_eq!(seen.row.state, RunState::KeptUnproved);
    assert_eq!(seen.row.checkpoint, Some(digest));
    assert_eq!(seen.files, [model.clone()]);
    let receipt = seen.row.receipt.expect("the run has a receipt");
    assert_eq!(receipt.launch.order, Some(order));
    assert_eq!(receipt.take.result, Some(digest));
    let attempt = |n: u16, cause: Name, exit: Option<i32>| {
        let at = usize::from(n) - 1;
        Attempt {
            n,
            machine: told.placements[at].1.machine,
            devices: vec!["gpu0".into()],
            box_id: None,
            hold: None,
            started_at: told.attempts[at].1.started_at,
            end: Some(AttemptEnd {
                cause,
                exit,
                occupied_ms: 1_000,
                checkpoint: None,
            }),
        }
    };
    let controls = Controls {
        threads: 4,
        memory_mib: 16_000,
        disk_mib: 1_000,
        whole_machine: false,
        devices: vec![(Name::new("gpu"), 1, 8_000)],
        cutoff_ms: told.row.cutoff_ms,
        network: told.row.network.clone(),
        retry_on: Vec::new(),
        stop: None,
    };
    let expected = Evidence {
        controls: Some(controls),
        attempts: vec![
            attempt(1, ends::LOST, None),
            attempt(2, ends::EXITED, Some(0)),
        ],
        succeeded: Some(2),
        ..Evidence::default()
    };
    assert_eq!(evidence, expected);

    let key = [run.to_stored().as_slice(), b"/result/model.gguf"].concat();
    let key = RowKey::new(kinds::TABLE_RUN, key);
    let rows = scene.vault.stored_rows();
    let row = rows.iter().find(|(at, _)| *at == key);
    let (_, row) = row.expect("the file has a row beside the run");
    let kept = KeptFile(FileKind::Weights, model, parts.to_vec());
    assert_eq!(row.read_in_form(), Ok(kept));
    let held = scene.vault.large_bytes_holding(LAST);
    assert!(held.iter().any(|by| by.contains("train.run")), "{held:?}");
    scene.vault.reopen();
}

/// The lost attempt left a model and the one that succeeded left none: the lost one's is not taken for the run's.
fn a_lost_attempts_model_is_not_the_runs(scene: &mut Scene) {
    let (run, order) = scene.ordered();
    scene.ends(order, 1, &[(MODEL, b"half a model")], lost);
    scene.ends(order, 2, &[], |_, _| {});
    scene.ticks_until(order, |seen| seen.state.state == OrderState::Done);

    let (seen, evidence) = scene.takes(run);
    let word = words::CUSTODY_FAILED;
    assert_eq!(seen.row.state, RunState::CustodyFailed { word });
    assert_eq!((seen.files, seen.row.checkpoint), (Vec::new(), None));
    let told = (evidence.attempts.len(), evidence.succeeded);
    assert_eq!(told, (2, Some(2)));
}

/// An order that is stopped at `gpu-jobs` leaves nothing, and the receipt names the stop.
fn a_stop_asked_of_the_order_is_told(scene: &mut Scene) {
    let (run, order) = scene.ordered();
    let stop = gpu::CancelArgs {
        order,
        why: ends::STOPPED,
        key: None,
    };
    let answer = scene.vault.owner_answer(jobs::ORDER_CANCEL, &stop, home());
    scene.vault.done_or_confirmed(answer, &jobs::ORDER_CANCEL);
    let told = scene.ticks_until(order, |seen| seen.state.state == OrderState::Cancelled);

    let (seen, evidence) = scene.takes(run);
    assert_eq!(seen.row.state, RunState::Cancelled);
    let asked = told.cancelled.expect("the stop stands at the order");
    let controls = evidence.controls.expect("an order has its bounds");
    assert_eq!(controls.stop, Some((asked.why, asked.at)));
}

/// A run that failed and went on from an earlier checkpoint; the source of its data and the reason are `text`.
fn timeline(text: &str) -> DataTimeline {
    let at = |step| TrainingBoundary {
        step,
        tokens: 100 * step,
    };
    let mixture = MixturePin {
        definition: [1; 32],
        weights: [(text.to_string(), 1.0)].into(),
    };
    let planned = PlannedPhase {
        from: at(0),
        mixture: mixture.clone(),
    };
    let failed = ExecutedPhase {
        from: at(0),
        to: at(10),
        mixture: mixture.clone(),
        parent: None,
        outcome: PhaseOutcome::Failed,
    };
    let went_on = ExecutedPhase {
        from: at(5),
        to: at(20),
        mixture,
        parent: Some(ParentCheckpoint {
            step: 5,
            hash: [2; 32],
            reason: text.into(),
        }),
        outcome: PhaseOutcome::Completed,
    };
    DataTimeline {
        planned: vec![planned],
        executed: vec![failed, went_on],
    }
}

/// A service outside reports its measures, its probes and its phases: the receipt has them, and no row has a text that
/// was typed into them. Its files read back from rows as they were before a result was kept by kind and in parts.
fn what_a_service_reports_is_told_without_a_typed_word(scene: &mut Scene) {
    let run = scene.prepared();
    let case = ProbeCase {
        id: "probe-1".into(),
        input: BlobHash::of(b"the probe's tokens"),
    };
    let start = StartOutsideArgs {
        run,
        base: scene.base.clone(),
        recipe: "lora-small".into(),
        filler: connector::PACK,
        probes: ProbePlan {
            harness: "harness/eval@7".into(),
            settings: Vec::new(),
            cases: vec![case],
        },
        writes: vec![
            (FileKind::Weights, "model.safetensors".into()),
            (FileKind::Tokenizer, "tokenizer.json".into()),
        ],
    };
    let sent = scene
        .vault
        .owner_answer(verbs::START_OUTSIDE, &start, home());
    scene.vault.done_or_confirmed(sent, &verbs::START_OUTSIDE);
    let measure = |name: &str, value| Measure {
        name: name.into(),
        value,
    };
    let poll = Name::new("trainshop.poll");
    scene.service.next(poll, move |call| {
        let mut answer = call.answer()?;
        let ComputeState::Ended {
            files,
            mut measures,
            key,
            spec,
            probes,
            ..
        } = decode(&answer.output)
        else {
            panic!("the service ended the run")
        };
        measures.push(measure(TYPED, 0.5));
        answer.output = bytes(&ComputeState::Ended {
            files,
            measures,
            timeline: Some(timeline(TYPED)),
            key,
            spec,
            probes,
        });
        Ok(answer)
    });
    scene.train.next(verbs::TAKE, |call| {
        let mut answer = call.answer()?;
        for want in &mut answer.batch.wants {
            if let Want::Put(row) = want
                && row.kind == kinds::RESULT
            {
                let KeptFile(_, pin, _) = form::decode(&row.body).expect("a kept file");
                row.body = form::encode(&pin).expect("a pin encodes");
            }
        }
        Ok(answer)
    });

    let (seen, evidence) = scene.takes(run);
    assert_eq!(seen.row.state, RunState::KeptUnproved);
    let files = connector::files();
    let files: Vec<FilePin> = files
        .iter()
        .map(|(name, bytes)| pin_of(name, bytes))
        .collect();
    assert_eq!(seen.files, files);
    let typed = BlobHash::of(TYPED.as_bytes()).to_hex();
    let probe = ProbeOutcome {
        probe: "probe-1".into(),
        training_argmax: 3,
        export_argmax: 3,
        max_logit_difference: 0.001,
    };
    let expected = Evidence {
        measures: vec![measure("loss", 0.25), measure(&typed, 0.5)],
        probes: vec![probe],
        phases: Some(timeline(&typed)),
        ..Evidence::default()
    };
    assert_eq!(evidence, expected);
    let holding = scene.vault.tables_holding(TYPED.as_bytes());
    assert!(holding.is_empty(), "{holding:?}");
}

/// No caller takes the result: the order's end must be enough, including
/// when the vault is opened again before the next tick.
#[test]
fn gpu_order_state_terminal_fires_train_heard_and_triggers_take() {
    let mut scene = unconfirmed_scene();
    let (run, order) = scene.ordered();
    let (sent, taken) = std::sync::mpsc::channel();
    let train = scene.train.clone();
    scene.train.next(verbs::HEARD, move |hearing| {
        let kind = pack_gpu_jobs::kinds::ORDER_TERMINAL;
        let key = RowKey::new(kind.clone(), [order.to_stored().as_slice(), b"/"].concat());
        let notice = hearing.view.get(&key).expect("the order's terminal notice");
        assert_eq!(notice.kind, kind);
        assert_eq!(notice.place, home());
        let end = notice.read_in_form::<pack_gpu_jobs::forms::OrderStateRow>().unwrap();
        assert_eq!(end.state, OrderState::Done);
        train.next(verbs::TAKE, move |take| {
            let answer = take.answer()?;
            sent.send(decode::<RunOutcome>(&answer.output)).unwrap();
            Ok(answer)
        });
        hearing.answer()
    });
    let weights = b"the completed model";
    scene.ends(order, 1, &[(MODEL, weights)], |_, _| {});
    scene.ticks_until(order, |seen| seen.state.state == OrderState::Done);
    scene.vault.reopen();
    scene.vault.ticks(8);
    let outcome = taken.try_recv().expect("train.heard called train.take");
    assert_eq!(outcome.run, run);
    assert_eq!(outcome.state, RunState::KeptUnproved);
    let seen: RunSeen = scene.vault.owner(verbs::READ, &RunRef { run }, home());
    assert_eq!(seen.row.state, RunState::KeptUnproved);
    assert_eq!(seen.files, [pin_of(MODEL, weights)]);
}

/// A catalogue that serves the named role from the real signed slot. The
/// question-to-role mapping belongs to the judge, not the training pack.
fn seat_settings(vault: &mut Vault) -> Steps {
    use core_pack_api::decls::setting::{CompareRule, KeyDecl};
    use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
    use core_pack_api::{
        BodyForm, Declaration, EffectDecl, PortDecl, PortOperation, Reach, Undo, VerbDecl, Version,
    };
    use pack_gpu_jobs::ports;
    use pack_model_training::{models, seat_keys};

    let empty = Value::Map(Default::default());
    let map = |key| {
        KeyDecl::new(
            key,
            empty.clone(),
            empty.clone(),
            CompareRule::NotComparable,
        )
    };
    let mut judge = Declaration::new(Name::new("judge"), Version::new(0, 1, 0));
    judge.keys.push(map(seat_keys::JUDGE_HEAD));
    let mut model = Declaration::new(Name::new("model"), Version::new(0, 1, 0));
    model.keys.push(map(seat_keys::MODEL_ROLES));
    model.body = BodyForm::Compiled;
    // GPU jobs references this port when the model pack is in the build.
    let ask = Name::new("model.form.catalogue_for_lead_ask");
    let reply = Name::new("model.form.catalogue_for_lead_answer");
    let operation = PortOperation::new(
        ports::MODEL_CATALOGUE_FOR_LEAD,
        Reach::Inside,
        ask.clone(),
        reply.clone(),
    );
    model
        .ports_offered
        .push(PortDecl::new(ports::MODEL_CATALOGUE, ask, reply).with(operation));
    model.verbs.push(VerbDecl::read(
        models::OFFERS,
        Name::new("model.form.offers_asked"),
        Name::new("model.form.offers_shown"),
    ));
    // Training's grant also names the two catalogue writes made for a score.
    let rows = Name::new("model.rows");
    model.effects.push(EffectDecl {
        name: rows.clone(),
        guarded: false,
    });
    for (verb, input) in [
        (models::MODEL_PUT, Name::new("model.form.model")),
        (models::OFFER_PUT, Name::new("model.form.offer")),
    ] {
        model.verbs.push(VerbDecl::write(
            verb,
            input,
            Name::new("model.form.rows_changed"),
            REVERSIBLE_WORK,
            Undo::Unstated,
            std::slice::from_ref(&rows),
        ));
    }
    let offers = Steps::default();
    let (_, body) = proofs_host::calling_pack::calling(models::OFFERS);
    let router = Steered::pinned(model.pin(), body, offers.clone());
    vault.build = vault
        .build
        .clone()
        .with_declaration(judge.clone())
        .with_pack(model.clone(), router);
    vault.reopen();
    vault.install(&judge);
    vault.install(&model);
    let heads = [("question".into(), Value::Text("judge.rung.head".into()))];
    vault.put_setting(seat_keys::JUDGE_HEAD, Value::Map(heads.into()));
    offers
}

#[test]
fn train_bind_supports_head_and_drafter_seats_and_enforces_data_rights() {
    use core_pack_api::decls::checkin::classes::OUTBOUND_SEND;
    use core_pack_api::decls::setting::{SettingPlace, Slot, SlotRevision, VERB_READ_SLOT};
    use forms_model_call::{Locality, OfferAble, OffersShown, PaidBy};
    use pack_model_training::forms::{BindArgs, PrepareArgs, Prepared, RunRow, Seat, SeatOutcome};
    use pack_model_training::{models, seat_keys};

    let mut scene = unconfirmed_scene();
    let v = &mut scene.vault;
    let offers = seat_settings(v);
    v.never_ask_for(OUTBOUND_SEND);
    let role = |name: &str| Seat::Role {
        role: name.to_owned(),
    };
    let head = "judge.rung.head";
    let seats = [
        (role(seat_keys::DECISION_ROLE), seat_keys::DECISION_ROLE),
        (role(head), head),
        (
            Seat::Question {
                question: "question".into(),
            },
            head,
        ),
        (role("drafter"), "drafter"),
    ];
    for (seat, expected) in seats {
        let prepare = PrepareArgs {
            seat,
            rows: scene.rows.clone(),
            held_out_permille: 300,
        };
        let Prepared { run, .. } = v.owner(verbs::PREPARE, &prepare, home());
        let start = StartOutsideArgs {
            run,
            base: scene.base.clone(),
            recipe: "lora-small".into(),
            filler: connector::PACK,
            probes: crate::take::probes(),
            writes: crate::take::service_writes(),
        };
        if expected == seat_keys::DECISION_ROLE {
            let stopped = v.owner_answer(verbs::START_OUTSIDE, &start, home());
            assert_eq!(proofs_host::refused(stopped).word, words::WRONG_STATE);
            let seen: RunSeen = v.owner(verbs::READ, &RunRef { run }, home());
            assert_eq!(seen.row.state, RunState::Prepared);
            crate::harness::confirm_rights(v);
        }
        let _: RunOutcome = v.owner(verbs::START_OUTSIDE, &start, home());
        // Stand in for the evaluator only: score the files the real take kept.
        scene.train.next(verbs::TAKE, |call| {
            use core_pack_api::rows::store::Draft;
            use pack_model_training::forms::Score;
            let mut answer = call.answer()?;
            let found = answer.batch.wants.iter_mut().find_map(|want| match want {
                Want::Put(row) if row.kind == kinds::RUN => Some(row),
                _ => None,
            });
            let row = found.expect("a run was taken");
            let mut body: RunRow = form::decode(&row.body).unwrap();
            assert_eq!(body.state, RunState::KeptUnproved);
            let score = Score {
                checkpoint: body.checkpoint.unwrap(),
                held_out: body.held_out.hash,
                cases: body.held_out.rows.into(),
                result: vec![Measure {
                    name: "accuracy".into(),
                    value: 1.0,
                }],
                replaced: Vec::new(),
                probes: 1,
                probes_matched: 1,
                passed: true,
                harness: crate::take::probes().harness,
            };
            body.state = RunState::Scored { better: true };
            row.body = form::encode(&body).unwrap();
            let key = RowKey::new(
                kinds::TABLE_RUN,
                [row.key.key.as_slice(), b"/score"].concat(),
            );
            let scored = Draft::in_form(key, kinds::SCORE, row.place, &score).unwrap();
            answer.batch.wants.push(Want::Put(scored));
            Ok(answer)
        });
        let _: RunOutcome = v.owner(verbs::TAKE, &RunRef { run }, home());
        let seen: RunSeen = v.owner(verbs::READ, &RunRef { run }, home());
        let checkpoint = seen.row.checkpoint.unwrap();
        offers.next(models::OFFERS, move |call| {
            let roles = call.cx.settings[&seat_keys::MODEL_ROLES].as_map().unwrap();
            let names = roles[expected].as_list().unwrap();
            let offer = names[0].as_text().unwrap().to_owned();
            let able = OfferAble {
                model: offer.clone(),
                offer,
                provider: models::THIS_MACHINE.into(),
                locality: Locality::OnDevice,
                paid: PaidBy::Free,
            };
            let route = OffersShown {
                role: expected.into(),
                able: vec![able],
                unable: vec![],
            };
            Ok(core_pack_api::Answer {
                output: bytes(&route),
                ..Default::default()
            })
        });
        let bind = BindArgs {
            run,
            checkpoint,
            against_the_score: false,
        };
        if expected == "drafter" {
            let deadline = pack_model_training::keys::DRAFTER_READY_DEADLINE_SECS;
            v.put_setting(deadline.clone(), Value::Int(0));
            let late = v.owner_answer(verbs::BIND, &bind, home());
            assert_eq!(proofs_host::refused(late).word, words::NOT_SERVED);
            v.clear_setting(deadline);
        }
        let bound: SeatOutcome = v.owner(verbs::BIND, &bind, home());
        assert_eq!(bound.state, RunState::Bound);
        assert_eq!(bound.binding.role, expected);
        let slot = Slot {
            key: seat_keys::MODEL_ROLES,
            place: SettingPlace::Vault,
        };
        let read: SlotRevision = v.owner(VERB_READ_SLOT, &slot, home());
        let value = Value::List(vec![Value::Text(pure::offer_of(checkpoint))]);
        assert_eq!(read.value.unwrap().as_map().unwrap()[expected], value);
        let undone: SeatOutcome = v.owner(verbs::UNBIND, &RunRef { run }, home());
        assert_eq!(undone.state, RunState::Unbound);
    }
}

#[test]
fn train_file_custody() {
    let mut scene = scene();
    the_model_of_the_attempt_that_succeeded_is_kept_in_parts(&mut scene);
    a_lost_attempts_model_is_not_the_runs(&mut scene);
    a_stop_asked_of_the_order_is_told(&mut scene);
    what_a_service_reports_is_told_without_a_typed_word(&mut scene);
}
