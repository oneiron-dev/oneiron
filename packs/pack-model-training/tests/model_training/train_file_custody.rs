use crate::base::{self, pin_of};
use crate::connector;
use crate::connector::timeline;
use crate::harness::{self, Vault, bytes, done, home, notes, prepare};
use crate::trainer_scope::{self, FINISH, Finish};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::form;
use core_pack_api::rows::store::{BlobHash, RowKey, Want};
use core_vault::log::log_place;
use pack_gpu_jobs::declaration::retry_entry;
use pack_gpu_jobs::forms::{AttemptPhase, End, OrderRef, OrderSeen, OrderState, ScopeOutput, ScopeState};
use pack_gpu_jobs::{keys, words as ends};
use pack_model_training::formats::KeptFile;
use pack_model_training::forms::{
    CheckpointPin, Evidence, FileKind, Measure, ProbeOutcome, ResultAsk, ResultSeen, RunOutcome, RunRef,
    RunSeen, RunState, StartArgs, gpu,
};
use pack_model_training::{gpu as jobs, kinds, pure, verbs, words};
use proofs_host::{Steered, Steps, decode};
use std::collections::VecDeque;

const MODEL: &str = "model.gguf";
const PART: usize = 64 << 20;
const LAST: &[u8] = b"the last of the weights";
const TYPED: &str = "my sister's letters";

struct Scene {
    vault: Vault,
    rows: Vec<RowKey>,
    base: CheckpointPin,
    scope: Steps,
    train: Steps,
}

fn scene() -> Scene {
    let (scope, train) = (Steps::default(), Steps::default());
    let (machine, trainer) = trainer_scope::filler();
    let (shop, trainshop) = connector::connector(connector::Reply::Measured(TYPED));
    let build = harness::with_jobs()
        .with_pack(
            pack_model_training::declaration(),
            Steered::new(pack_model_training::body(), train.clone()),
        )
        .with_pack(machine, Steered::new(trainer, scope.clone()))
        .with_pack(shop, trainshop);
    let mut vault = harness::installed(build);
    let filler = Value::Text(trainer_scope::FILLER.into());
    vault.put_setting(keys::SCOPE_FILLED_BY, filler);
    vault.put_setting(keys::MACHINE_EXECUTION, Value::Name(Name::new("on")));
    let once_more = [(ends::LOST.to_string(), retry_entry(1, 0))];
    vault.put_setting(keys::RETRY, Value::Map(once_more.into()));
    vault.never_ask_for_reversible_work();
    let rows = notes(&mut vault, 24, "rows to train on");
    let base = base::kept_base(&mut vault);
    Scene { vault, rows, base, scope, train }
}

impl Scene {
    fn prepared(&mut self) -> Id {
        prepare(&mut self.vault, self.rows.clone()).run
    }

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
                ..gpu::Request::default()
            },
            writes: vec![(FileKind::Weights, MODEL.into())],
        };
        let started: RunOutcome = self.vault.owner(verbs::START, &start, home());
        let RunState::Ordered { order } = started.state else {
            panic!("a start here is ordered: {started:?}")
        };
        (run, order)
    }

    fn order(&mut self, order: Id) -> OrderSeen {
        self.vault.owner(jobs::ORDER_READ, &OrderRef { order }, home())
    }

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
            outputs: written.map(|(name, bytes)| (name.to_string(), bytes.to_vec())).collect(),
        };
        let ended = self.vault.owner_answer(FINISH, &finish, log_place());
        done(ended, &FINISH);
        let look_up = Name::new("trainer-scope.look_up");
        self.scope.next(look_up, move |call| {
            let mut answer = call.answer()?;
            let ScopeState::Ended { mut end, mut outputs } = decode(&answer.output) else {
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

fn lost(end: &mut End, _: &mut Vec<ScopeOutput>) {
    (end.cause, end.exit) = (ends::LOST, None);
}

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

fn the_model_of_the_attempt_that_succeeded_is_kept_in_parts(scene: &mut Scene) {
    let (run, order) = scene.ordered();
    scene.ends(order, 1, &[(MODEL, b"half a model")], lost);
    let stretches = [vec![7; PART], LAST.to_vec()];
    let parts = stretches.each_ref().map(|part| BlobHash::of(part));
    let model = pin_of(MODEL, &stretches.concat());
    let (scope, whole) = (scene.scope.clone(), model.clone());
    scene.ends(order, 2, &[(MODEL, b"")], move |_, outputs| {
        outputs[0] = ScopeOutput { name: whole.name, hash: whole.hash, bytes: whole.bytes };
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
    let request = &told.row.request;
    assert_eq!((request.threads, request.memory_mib, request.disk_mib), (4, 16_000, 1_000));
    assert!(!request.whole_machine);
    let expected = crate::gpu::evidence(&told, &[(ends::LOST, None), (ends::EXITED, Some(0))]);
    assert_eq!(evidence, expected);
    assert!(evidence.attempts.iter().all(|a| a.devices == ["gpu0"]));
    assert_eq!(evidence.controls.unwrap().devices, [(Name::new("gpu"), 1, 8_000)]);

    // Read across the actual blob boundary after reopening.
    let range = ResultAsk { run, name: MODEL.into(), from: PART as u64 - 2, len: 2 + LAST.len() as u64 };
    let got: ResultSeen = scene.vault.owner(verbs::RESULT_FILE, &range, home());
    assert_eq!(got.file, model);
    assert_eq!(got.result, digest);
    assert_eq!(got.bytes, [&[7, 7][..], LAST].concat());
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

fn a_stop_asked_of_the_order_is_told(scene: &mut Scene) {
    let (run, order) = scene.ordered();
    let stop = gpu::CancelArgs { order, why: ends::STOPPED, key: None };
    let answer = scene.vault.owner_answer(jobs::ORDER_CANCEL, &stop, home());
    scene.vault.done_or_confirmed(answer, &jobs::ORDER_CANCEL);
    let told = scene.ticks_until(order, |seen| seen.state.state == OrderState::Cancelled);

    let (seen, evidence) = scene.takes(run);
    assert_eq!(seen.row.state, RunState::Cancelled);
    let asked = told.cancelled.expect("the stop stands at the order");
    let controls = evidence.controls.expect("an order has its bounds");
    assert_eq!(controls.stop, Some((asked.why, asked.at)));
}

fn what_a_service_reports_is_told_without_a_typed_word(scene: &mut Scene) {
    let run = scene.prepared();
    let mut start = crate::take::outside(run, &scene.base);
    start.probes.settings.clear();
    let sent = scene.vault.owner_answer(verbs::START_OUTSIDE, &start, home());
    scene.vault.done_or_confirmed(sent, &verbs::START_OUTSIDE);
    let measure = |name: &str, value| Measure { name: name.into(), value };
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
    let files = connector::FILES.map(|(name, data)| pin_of(name, data));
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

#[test]
fn gpu_order_state_terminal_fires_train_heard_and_triggers_take() {
    let mut scene = scene();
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

#[test]
fn train_file_custody() {
    let mut scene = scene();
    harness::confirm_rights(&mut scene.vault);
    the_model_of_the_attempt_that_succeeded_is_kept_in_parts(&mut scene);
    a_lost_attempts_model_is_not_the_runs(&mut scene);
    a_stop_asked_of_the_order_is_told(&mut scene);
    what_a_service_reports_is_told_without_a_typed_word(&mut scene);
}
