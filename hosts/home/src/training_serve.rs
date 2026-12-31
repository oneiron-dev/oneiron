//! Home's evaluator of a trained result, which fills the port `train.evaluator`. For the one call the host's supervisor
//! starts a device worker of the approved local runtime. The worker loads the two versions of a pair side by side, each
//! under the eight pins of its file and of the runtime, answers for both on the same region, unloads both and ends.
//!
//! It judges nothing. Every frame the worker wrote goes back as the exact text it wrote, a refusal like an answer: the
//! pack reads the numbers from that text, and keeps it as their evidence.

use core_gate::Ports;
use core_gate::host::LocalPort;
use core_gate::words::{INPUT_UNREADABLE, NOT_AVAILABLE_HERE};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use host_node::child::native::{
    INPUT_ENCODING_TEXT_JSON, NativeLaunchSpec, NativePins, NativeSupervisor,
};
use host_node::child::{CHILD_ENDED, CHILD_OUT_OF_BUDGET, ChildBudget};
use host_node::local_models::{self, PoolSettings, VerifiedRuntime, WorkerChannel, WorkerLauncher};
use pack_local_inference::exl3_frame::{IncomingFrame, SCHEMA_VERSION, decode_payload};
use pack_model_training::forms::{EvaluatorAsk, EvaluatorHeard, EvaluatorModel};
use pack_model_training::ports::{EVALUATOR, EVALUATOR_RUN};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The most bytes of one frame, as for the workers of `model.slot`.
const FRAME_MOST: u32 = 16 << 20;
/// How long a worker that has answered may take to say it ends.
const ENDS_WITHIN: Duration = Duration::from_secs(2);
const BUDGET_SETTING: Name = Name::new("local.on");

/// Fills the port from a resolved [`local_models::LocalModelsConfig`], including any `--local-scope` GPU lease
/// provider attached to it. When no local runtime executable and release record are configured, the port is left alone.
pub fn configure_ports_with_config(ports: &mut Ports, told: &local_models::LocalModelsConfig) {
    if let (Some(executable), Some(record)) = (&told.runtime_executable, &told.release_record) {
        let settings = PoolSettings {
            pages: told.pages,
            step_timeout: told.step_timeout,
            memory_bytes: told.memory_bytes,
            run_root: told.run_root.clone(),
            gpu_leases: told.gpu_leases.clone(),
            idle_unload_timeout: None,
        };
        let named = NamedRuntime {
            executable: executable.clone(),
            record: record.clone(),
            settings,
        };
        ports.local.insert(EVALUATOR, Arc::new(named));
    }
}

/// Fills the port on a host that is told of a local runtime, as it is for its local models: by its environment or on
/// its command line. On any other the port stays empty, and a test there ends without a score.
pub fn configure_ports(ports: &mut Ports) {
    host_node::program::install_local_models_ports(configure_ports_with_config);
    let mut told = local_models::config_from_env();
    let words: Vec<String> = std::env::args().collect();
    for pair in words.windows(2) {
        // A flag that does not read is refused by the program itself.
        let _ = local_models::apply_cli_flag(&mut told, &pair[0], &pair[1]);
    }
    configure_ports_with_config(ports, &told);
}

/// The runtime a host was told of. It is read and verified at each call: an opening costs nothing, and a file that is
/// no longer the approved one evaluates nothing.
struct NamedRuntime {
    executable: PathBuf,
    record: PathBuf,
    settings: PoolSettings,
}

impl LocalPort for NamedRuntime {
    fn call(&self, operation: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        let runtime = VerifiedRuntime::load(&self.executable, &self.record)
            .map_err(|why| Refusal::new(NOT_AVAILABLE_HERE, why))?;
        let launcher = Arc::new(NativeSupervisor::new(vec![runtime.build.clone()]));
        let evaluator = DeviceEvaluator::new(launcher, runtime, self.settings.clone());
        evaluator.call(operation, request)
    }
}

/// The evaluator over one verified runtime.
pub struct DeviceEvaluator {
    launcher: Arc<dyn WorkerLauncher>,
    runtime: VerifiedRuntime,
    settings: PoolSettings,
}

/// The texts of a region: the worker answers for all of them at once, and has a step for each.
#[derive(Deserialize)]
struct Texts {
    probes: Vec<IgnoredAny>,
    tasks: Vec<IgnoredAny>,
}

impl DeviceEvaluator {
    pub fn new(
        launcher: Arc<dyn WorkerLauncher>,
        runtime: VerifiedRuntime,
        settings: PoolSettings,
    ) -> DeviceEvaluator {
        DeviceEvaluator {
            launcher,
            runtime,
            settings,
        }
    }

    fn launch(&self) -> NativeLaunchSpec {
        NativeLaunchSpec {
            build: self.runtime.build.hash,
            grant: Id::of(Purpose::new("host.train_evaluator.grant"), &[]),
            budget: ChildBudget {
                step: self.settings.step_timeout,
                answer_bytes: FRAME_MOST.into(),
                frame_bytes: FRAME_MOST,
                memory_bytes: self.settings.memory_bytes,
                processes: 32,
                descriptors: 128,
                setting: BUDGET_SETTING,
            },
            pages: self.settings.pages,
            input_encoding: INPUT_ENCODING_TEXT_JSON.into(),
            run_root: self.settings.run_root.clone(),
        }
    }
}

impl LocalPort for DeviceEvaluator {
    fn call(&self, operation: &Name, request: &[u8]) -> Result<Vec<u8>, Refusal> {
        if *operation != EVALUATOR_RUN {
            let why = format!("{EVALUATOR} has no operation {operation} here");
            return Err(Refusal::new(NOT_AVAILABLE_HERE, why));
        }
        let unreadable = || Refusal::new(INPUT_UNREADABLE, "the request is no pair to evaluate");
        let ask: EvaluatorAsk = postcard::from_bytes(request).map_err(|_| unreadable())?;
        let texts: Texts = serde_json::from_str(&ask.region).map_err(|_| unreadable())?;
        let texts = (texts.probes.len() + texts.tasks.len()) as u32;
        let step = self.settings.step_timeout;
        // This one-shot worker bypasses the pool. Drop the talk before its reservation.
        let _lease = self.settings.reserve(&self.runtime)?;
        let mut talk = Talk {
            channel: self.launcher.serve_device(&self.launch())?,
            step,
            epoch: None,
            asked: 0,
            frames: Vec::new(),
        };
        match talk.evaluates(&self.runtime, &ask, step.saturating_mul(texts.max(1))) {
            Ok(()) | Err(Stop::Refused) => {}
            Err(Stop::Gone(refusal)) => return Err(refusal),
        }
        let heard = EvaluatorHeard {
            frames: talk.ends(),
        };
        Ok(postcard::to_allocvec(&heard).expect("what was heard encodes"))
    }
}

/// Why a talk goes no further.
#[derive(Debug)]
enum Stop {
    /// The worker refused what it was asked, and a frame of its own says why.
    Refused,
    /// The worker is gone, or does not keep to the codec.
    Gone(Refusal),
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Stop {
        Stop::Gone(refusal)
    }
}

fn gone(why: String) -> Refusal {
    Refusal::new(CHILD_ENDED, why)
}

fn remaining_budget(deadline: Instant, op: &str, within: Duration) -> Result<Duration, Refusal> {
    let now = Instant::now();
    if now >= deadline {
        return Err(Refusal::new(
            CHILD_OUT_OF_BUDGET,
            format!("{BUDGET_SETTING}: {op} exceeded {} ms", within.as_millis()),
        ));
    }
    Ok(deadline.saturating_duration_since(now))
}

/// One frame of the host's. Its keys, and those of every body below, stand in the order of the recorded exchanges.
#[derive(Serialize)]
struct Frame<'a, B> {
    v: u64,
    op: &'a str,
    request_id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    epoch: Option<&'a str>,
    body: B,
}

#[derive(Serialize)]
struct Load<'a> {
    handle: &'a str,
    input_encoding: &'static str,
    backend: &'static str,
    pins: Pins<'a>,
}

#[derive(Serialize)]
struct Pins<'a> {
    runtime: &'a str,
    features: &'a str,
    backend: &'a str,
    library_version: &'a str,
    kernel_sha256: &'a str,
    model: &'a str,
    tokenizer: &'a str,
    template: &'a str,
}

#[derive(Serialize)]
struct EvalRun<'a> {
    model: &'a str,
    logits: Logits<'a>,
    input: Region,
}

#[derive(Serialize)]
struct Logits<'a> {
    mode: &'static str,
    top_k: u32,
    score_ids: &'a [u32],
    dtype: &'static str,
    stage: &'static str,
}

#[derive(Serialize)]
struct Region {
    buffer_id: u64,
    fd_index: u32,
    offset: u64,
    length: usize,
    encoding: &'static str,
}

#[derive(Serialize)]
struct Unload<'a> {
    handle: &'a str,
    force: bool,
}

/// The talk with one worker, and every frame it wrote. Dropped before its end, it ends the worker.
struct Talk {
    channel: Box<dyn WorkerChannel>,
    step: Duration,
    epoch: Option<String>,
    /// The number of the last request.
    asked: u64,
    frames: Vec<String>,
}

impl Talk {
    /// The whole evaluation of a pair. `within`: how long the worker may take to answer for one version.
    fn evaluates(
        &mut self,
        runtime: &VerifiedRuntime,
        ask: &EvaluatorAsk,
        within: Duration,
    ) -> Result<(), Stop> {
        let step = self.step;
        let hello = self.ask("hello", json!({}), None, step)?;
        if hello.body["mode"] != "device" || hello.epoch.is_none() {
            return Err(gone("the worker did not greet as a device worker".into()).into());
        }
        self.epoch = hello.epoch;
        for model in &ask.models {
            self.loads(model, &runtime.pins_for_model(model.hash))?;
        }
        for model in &ask.models {
            let body = EvalRun {
                model: &model.handle,
                logits: Logits {
                    mode: "top_k",
                    top_k: ask.top_k,
                    score_ids: &ask.score_ids,
                    dtype: "f32",
                    stage: "pre_sample",
                },
                input: Region {
                    buffer_id: self.asked + 1,
                    fd_index: 0,
                    offset: 0,
                    length: ask.region.len(),
                    encoding: "eval_json",
                },
            };
            self.ask("eval.run", body, Some(ask.region.as_bytes()), within)?;
        }
        for model in &ask.models {
            let body = Unload {
                handle: &model.handle,
                force: false,
            };
            self.ask("model.unload", body, None, step)?;
        }
        Ok(())
    }

    /// Loads one version under its pins, and sees that the worker holds it under the same ones.
    fn loads(&mut self, model: &EvaluatorModel, pins: &NativePins) -> Result<(), Stop> {
        let body = Load {
            handle: &model.handle,
            input_encoding: INPUT_ENCODING_TEXT_JSON,
            backend: "auto",
            pins: Pins {
                runtime: &pins.runtime,
                features: &pins.features,
                backend: &pins.backend,
                library_version: &pins.library_version,
                kernel_sha256: &pins.kernel_sha256,
                model: &pins.model,
                tokenizer: &pins.tokenizer,
                template: &pins.template,
            },
        };
        let loaded = self.ask("model.load", body, Some(&model.bytes), self.step)?;
        let (sent, holds) = (json!(pins), &loaded.body["identity"]);
        let mut sent = sent.as_object().into_iter().flatten();
        if !sent.all(|(pin, value)| holds[pin] == *value) {
            let why = format!("the worker holds {} under other pins", model.handle);
            return Err(gone(why).into());
        }
        Ok(())
    }

    /// Asks one thing, with a read-only `file` beside the request where it has one, and hears the answer to its last
    /// frame.
    fn ask(
        &mut self,
        op: &str,
        body: impl Serialize,
        file: Option<&[u8]>,
        within: Duration,
    ) -> Result<IncomingFrame, Stop> {
        self.asked += 1;
        let frame = Frame {
            v: SCHEMA_VERSION,
            op,
            request_id: self.asked,
            epoch: self.epoch.as_deref(),
            body,
        };
        let frame = serde_json::to_vec(&frame).map_err(|why| gone(format!("{op}: {why}")))?;
        match file {
            Some(bytes) => self.channel.send_frame_with_region(&frame, bytes)?,
            None => self.channel.send_frame(&frame)?,
        }
        let last = match op {
            "eval.run" => "final",
            "drain" => "drained",
            _ => op,
        };
        let deadline = Instant::now() + within;
        loop {
            let remaining = remaining_budget(deadline, op, within)?;
            let said = self.channel.recv_frame(remaining)?;
            let answer = decode_payload(&said)
                .filter(|answer| answer.request_id == self.asked)
                .filter(|answer| self.epoch.is_none() || answer.epoch == self.epoch);
            let (Some(answer), Ok(text)) = (answer, String::from_utf8(said)) else {
                return Err(gone(format!("the answer to {op} does not read")).into());
            };
            self.frames.push(text);
            if answer.op == last {
                return Ok(answer);
            }
            match answer.op.as_str() {
                "refused" => return Err(Stop::Refused),
                "accepted" | "admitted" => {}
                other => return Err(gone(format!("{op} was answered {other}")).into()),
            }
        }
    }

    /// Ends the worker, and gives back all it wrote. It has told what it was asked for: a fault here changes nothing.
    fn ends(mut self) -> Vec<String> {
        let ended = ["drain", "shutdown"]
            .into_iter()
            .all(|op| self.ask(op, json!({}), None, ENDS_WITHIN).is_ok());
        if ended {
            let _ = self.channel.reap();
        }
        self.frames
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::Mutex;
    use std::thread;

    #[test]
    fn cuda_evaluation_cannot_bypass_admission_by_launching_outside_the_pool() {
        use proofs_host::models::decision_worker::{DecisionWorker, Refuses};

        let worker = DecisionWorker::new(Refuses::Nothing);
        let mut runtime = worker.runtime();
        runtime.pins.backend = "cuda".into();
        let evaluator = DeviceEvaluator::new(worker.launcher(), runtime, worker.settings());
        let ask = EvaluatorAsk {
            models: Vec::new(),
            top_k: 1,
            score_ids: Vec::new(),
            region: json!({"probes": [], "tasks": []}).to_string(),
        };
        let request = postcard::to_allocvec(&ask).unwrap();
        let error = evaluator.call(&EVALUATOR_RUN, &request).unwrap_err();
        assert_eq!(error.word, host_node::child::CHILD_NOT_STARTED);
    }

    struct StepFrame {
        op: &'static str,
        delay: Duration,
        enforce_timeout: bool,
    }

    struct ScriptedChannel {
        steps: VecDeque<StepFrame>,
        timeouts: Arc<Mutex<Vec<Duration>>>,
        epoch: &'static str,
        request_id: u64,
    }

    impl WorkerChannel for ScriptedChannel {
        fn send_frame(&mut self, _payload: &[u8]) -> Result<(), Refusal> {
            Ok(())
        }

        fn send_frame_with_region(
            &mut self,
            _payload: &[u8],
            _region_bytes: &[u8],
        ) -> Result<(), Refusal> {
            Ok(())
        }

        fn recv_frame(&mut self, timeout: Duration) -> Result<Vec<u8>, Refusal> {
            self.timeouts.lock().unwrap().push(timeout);
            let Some(step) = self.steps.pop_front() else {
                return Err(Refusal::new(CHILD_ENDED, "no more scripted frames"));
            };
            if step.enforce_timeout && timeout < step.delay {
                thread::sleep(timeout);
                return Err(Refusal::new(
                    CHILD_OUT_OF_BUDGET,
                    format!("mock recv_frame exceeded {} ms", timeout.as_millis()),
                ));
            }
            if !step.delay.is_zero() {
                thread::sleep(step.delay);
            }
            let payload = json!({
                "v": SCHEMA_VERSION,
                "op": step.op,
                "request_id": self.request_id,
                "epoch": self.epoch,
                "body": {},
            });
            Ok(serde_json::to_vec(&payload).expect("encode scripted frame"))
        }

        fn is_alive(&self) -> bool {
            true
        }

        fn process_id(&self) -> u32 {
            1
        }

        fn guest_id(&self) -> Option<u32> {
            None
        }

        fn reap(self: Box<Self>) -> Result<(), Refusal> {
            Ok(())
        }
    }

    fn new_talk(steps: Vec<StepFrame>) -> (Talk, Arc<Mutex<Vec<Duration>>>) {
        let timeouts = Arc::new(Mutex::new(Vec::new()));
        let channel = ScriptedChannel {
            steps: steps.into(),
            timeouts: Arc::clone(&timeouts),
            epoch: "epoch-1",
            request_id: 1,
        };
        let talk = Talk {
            channel: Box::new(channel),
            step: Duration::from_secs(1),
            epoch: Some("epoch-1".into()),
            asked: 0,
            frames: Vec::new(),
        };
        (talk, timeouts)
    }

    #[test]
    fn ask_deducts_elapsed_budget_across_intermediate_frames() {
        // 1. Elapsed wall time on an intermediate frame is deducted from the remaining budget
        //    passed to the next `recv_frame` call rather than resetting it to `within`.
        let generous = Duration::from_secs(5);
        let pause = Duration::from_millis(20);
        let (mut talk, timeouts) = new_talk(vec![
            StepFrame {
                op: "accepted",
                delay: pause,
                enforce_timeout: true,
            },
            StepFrame {
                op: "final",
                delay: Duration::ZERO,
                enforce_timeout: true,
            },
        ]);
        let final_frame = talk
            .ask("eval.run", json!({}), None, generous)
            .expect("completes within generous budget");
        assert_eq!(final_frame.op, "final");
        let seen = timeouts.lock().unwrap().clone();
        assert_eq!(seen.len(), 2);
        assert!(seen[0] <= generous);
        assert!(
            seen[0].saturating_sub(seen[1]) >= Duration::from_millis(15),
            "expected remaining budget to deduct elapsed time, got {seen:?}"
        );

        // 2. Repeated intermediate `accepted`/`admitted` frames exhaust the single `within`
        //    deadline instead of resetting it on each frame.
        let within = Duration::from_millis(60);
        let per_frame = Duration::from_millis(20);
        let mut steps: Vec<StepFrame> = (0..8)
            .map(|i| StepFrame {
                op: if i % 2 == 0 { "accepted" } else { "admitted" },
                delay: per_frame,
                enforce_timeout: true,
            })
            .collect();
        steps.push(StepFrame {
            op: "final",
            delay: Duration::ZERO,
            enforce_timeout: true,
        });
        let (mut talk, timeouts) = new_talk(steps);
        let err = match talk.ask("eval.run", json!({}), None, within) {
            Ok(frame) => panic!(
                "expected deadline exhaustion across intermediate frames, got {}",
                frame.op
            ),
            Err(Stop::Refused) => panic!("expected timeout refusal, got Stop::Refused"),
            Err(Stop::Gone(refusal)) => refusal,
        };
        assert_eq!(err.word, CHILD_OUT_OF_BUDGET);
        let seen = timeouts.lock().unwrap().clone();
        assert!(!seen.is_empty());
        assert!(seen[0] <= within);
        assert!(
            seen.windows(2).all(|pair| pair[1] < pair[0]),
            "expected strictly decreasing remaining budgets, got {seen:?}"
        );

        // 3. Once the deadline has already elapsed at the top of the loop, `ask` returns a timeout
        //    refusal immediately without calling `recv_frame` again.
        let short_within = Duration::from_millis(20);
        let (mut talk, timeouts) = new_talk(vec![
            StepFrame {
                op: "accepted",
                delay: Duration::from_millis(35),
                enforce_timeout: false,
            },
            StepFrame {
                op: "final",
                delay: Duration::ZERO,
                enforce_timeout: true,
            },
        ]);
        let err = match talk.ask("eval.run", json!({}), None, short_within) {
            Ok(frame) => panic!(
                "expected immediate timeout once deadline elapsed, got {}",
                frame.op
            ),
            Err(Stop::Refused) => panic!("expected timeout refusal, got Stop::Refused"),
            Err(Stop::Gone(refusal)) => refusal,
        };
        assert_eq!(err.word, CHILD_OUT_OF_BUDGET);
        assert_eq!(
            timeouts.lock().unwrap().len(),
            1,
            "must not invoke recv_frame again after deadline has elapsed"
        );
    }

    struct ExclusiveLeaseProvider {
        busy: Arc<std::sync::atomic::AtomicBool>,
        attempts: std::sync::atomic::AtomicUsize,
        acquired: std::sync::atomic::AtomicUsize,
        released: Arc<std::sync::atomic::AtomicUsize>,
    }

    struct HeldLease {
        busy: Arc<std::sync::atomic::AtomicBool>,
        released: Arc<std::sync::atomic::AtomicUsize>,
    }

    impl Drop for HeldLease {
        fn drop(&mut self) {
            use std::sync::atomic::Ordering;
            assert!(
                self.busy.swap(false, Ordering::SeqCst),
                "GPU lease dropped without being held"
            );
            self.released.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl ExclusiveLeaseProvider {
        fn new() -> Arc<Self> {
            Arc::new(Self {
                busy: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                attempts: std::sync::atomic::AtomicUsize::new(0),
                acquired: std::sync::atomic::AtomicUsize::new(0),
                released: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            })
        }
    }

    impl host_node::local_models::GpuLeases for ExclusiveLeaseProvider {
        fn acquire(
            &self,
            _memory_bytes: u64,
        ) -> Result<host_node::local_models::GpuLease, Refusal> {
            use std::sync::atomic::Ordering;
            self.attempts.fetch_add(1, Ordering::SeqCst);
            if self.busy.swap(true, Ordering::SeqCst) {
                return Err(Refusal::new(
                    pack_gpu_jobs::words::DEVICE_BUSY,
                    "GPU lease already held",
                ));
            }
            self.acquired.fetch_add(1, Ordering::SeqCst);
            Ok(Box::new(HeldLease {
                busy: Arc::clone(&self.busy),
                released: Arc::clone(&self.released),
            }))
        }
    }

    #[test]
    fn wave5a_fix_hold_cuda_evaluator_with_lease_provider_runs_holds_and_releases_lease() {
        use core_pack_api::ContentHash;
        use core_pack_api::rows::store::BlobHash;
        use host_node::child::PinnedBuild;
        use host_node::local_models::{GpuLeases, RuntimePins};
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use std::sync::mpsc;

        let leases = ExclusiveLeaseProvider::new();
        let model_bytes = b"mock-model-weights".to_vec();
        let model_hash = BlobHash::of(&model_bytes);
        let runtime = VerifiedRuntime {
            build: PinnedBuild {
                hash: ContentHash::of(b"fake-cuda-eval-worker"),
                program: PathBuf::from("/fake/cuda-eval-worker"),
                args: Vec::new(),
            },
            pins: RuntimePins {
                runtime: "neon-decode/0.1.0/cuda".into(),
                features: "eval".into(),
                backend: "cuda".into(),
                library_version: "cuda/1".into(),
                kernel_sha256: "a".repeat(64),
            },
        };
        let expected_pins = serde_json::to_value(runtime.pins_for_model(model_hash)).unwrap();

        struct PendingReply {
            payload: Vec<u8>,
            wait_for_gate: bool,
        }

        struct HoldingDeviceChannel {
            leases: Arc<ExclusiveLeaseProvider>,
            expected_pins: serde_json::Value,
            pending: VecDeque<PendingReply>,
            entered_tx: Option<mpsc::Sender<()>>,
            proceed_rx: Option<mpsc::Receiver<()>>,
            reaped: Arc<AtomicBool>,
            reaped_while_held: Arc<AtomicBool>,
        }

        impl HoldingDeviceChannel {
            fn handle_outgoing(&mut self, payload: &[u8]) {
                let frame: serde_json::Value =
                    serde_json::from_slice(payload).expect("outgoing frame is JSON");
                let op = frame["op"].as_str().expect("outgoing frame has op");
                let request_id = frame["request_id"]
                    .as_u64()
                    .expect("outgoing frame has request_id");
                let (reply_op, body, wait_for_gate) = match op {
                    "hello" => ("hello", json!({ "mode": "device" }), false),
                    "model.load" => (
                        "model.load",
                        json!({ "identity": self.expected_pins }),
                        false,
                    ),
                    "eval.run" => ("final", json!({ "outcome": "done" }), true),
                    "model.unload" => ("model.unload", json!({}), false),
                    "drain" => ("drained", json!({}), false),
                    "shutdown" => ("shutdown", json!({}), false),
                    other => panic!("unexpected evaluator op: {other}"),
                };
                let reply = json!({
                    "v": SCHEMA_VERSION,
                    "op": reply_op,
                    "request_id": request_id,
                    "epoch": "eval-epoch-1",
                    "body": body,
                });
                self.pending.push_back(PendingReply {
                    payload: serde_json::to_vec(&reply).unwrap(),
                    wait_for_gate,
                });
            }
        }

        impl WorkerChannel for HoldingDeviceChannel {
            fn send_frame(&mut self, payload: &[u8]) -> Result<(), Refusal> {
                self.handle_outgoing(payload);
                Ok(())
            }

            fn send_frame_with_region(
                &mut self,
                payload: &[u8],
                _region_bytes: &[u8],
            ) -> Result<(), Refusal> {
                self.handle_outgoing(payload);
                Ok(())
            }

            fn recv_frame(&mut self, _timeout: Duration) -> Result<Vec<u8>, Refusal> {
                let next = self
                    .pending
                    .pop_front()
                    .ok_or_else(|| Refusal::new(CHILD_ENDED, "no pending frame"))?;
                if next.wait_for_gate {
                    if let Some(tx) = self.entered_tx.take() {
                        let _ = tx.send(());
                    }
                    if let Some(rx) = self.proceed_rx.take() {
                        rx.recv().expect("gate released by test thread");
                    }
                }
                Ok(next.payload)
            }

            fn is_alive(&self) -> bool {
                true
            }

            fn process_id(&self) -> u32 {
                42
            }

            fn guest_id(&self) -> Option<u32> {
                None
            }

            fn reap(self: Box<Self>) -> Result<(), Refusal> {
                self.reaped_while_held
                    .store(self.leases.busy.load(Ordering::SeqCst), Ordering::SeqCst);
                self.reaped.store(true, Ordering::SeqCst);
                Ok(())
            }
        }

        struct HoldingDeviceLauncher {
            leases: Arc<ExclusiveLeaseProvider>,
            expected_pins: serde_json::Value,
            launches: Arc<AtomicUsize>,
            launched_while_held: Arc<AtomicBool>,
            reaped: Arc<AtomicBool>,
            reaped_while_held: Arc<AtomicBool>,
            entered_tx: Mutex<Option<mpsc::Sender<()>>>,
            proceed_rx: Mutex<Option<mpsc::Receiver<()>>>,
        }

        impl WorkerLauncher for HoldingDeviceLauncher {
            fn serve(
                &self,
                _spec: &NativeLaunchSpec,
                _pins: &NativePins,
                _model_bytes: &[u8],
            ) -> Result<Box<dyn WorkerChannel>, Refusal> {
                unreachable!("DeviceEvaluator uses serve_device")
            }

            fn serve_device(
                &self,
                _spec: &NativeLaunchSpec,
            ) -> Result<Box<dyn WorkerChannel>, Refusal> {
                self.launches.fetch_add(1, Ordering::SeqCst);
                self.launched_while_held
                    .store(self.leases.busy.load(Ordering::SeqCst), Ordering::SeqCst);
                Ok(Box::new(HoldingDeviceChannel {
                    leases: Arc::clone(&self.leases),
                    expected_pins: self.expected_pins.clone(),
                    pending: VecDeque::new(),
                    entered_tx: self.entered_tx.lock().unwrap().take(),
                    proceed_rx: self.proceed_rx.lock().unwrap().take(),
                    reaped: Arc::clone(&self.reaped),
                    reaped_while_held: Arc::clone(&self.reaped_while_held),
                }))
            }

            fn revoke(&self, _grant: &Id) -> usize {
                0
            }
        }

        let (entered_tx, entered_rx) = mpsc::channel();
        let (proceed_tx, proceed_rx) = mpsc::channel();
        let launches = Arc::new(AtomicUsize::new(0));
        let launched_while_held = Arc::new(AtomicBool::new(false));
        let reaped = Arc::new(AtomicBool::new(false));
        let reaped_while_held = Arc::new(AtomicBool::new(false));
        let launcher = Arc::new(HoldingDeviceLauncher {
            leases: Arc::clone(&leases),
            expected_pins,
            launches: Arc::clone(&launches),
            launched_while_held: Arc::clone(&launched_while_held),
            reaped: Arc::clone(&reaped),
            reaped_while_held: Arc::clone(&reaped_while_held),
            entered_tx: Mutex::new(Some(entered_tx)),
            proceed_rx: Mutex::new(Some(proceed_rx)),
        });
        let settings = PoolSettings {
            gpu_leases: Some(Arc::clone(&leases) as Arc<dyn GpuLeases>),
            ..PoolSettings::default()
        };
        let evaluator = DeviceEvaluator::new(launcher, runtime, settings.clone());
        let ask = EvaluatorAsk {
            models: vec![EvaluatorModel {
                handle: "candidate".into(),
                hash: model_hash,
                bytes: model_bytes,
            }],
            top_k: 2,
            score_ids: vec![1, 2],
            region: json!({"probes": [{"x": 0.5}], "tasks": []}).to_string(),
        };
        let request = postcard::to_allocvec(&ask).unwrap();

        let outcome = thread::scope(|scope| {
            let worker = scope.spawn(|| evaluator.call(&EVALUATOR_RUN, &request));
            entered_rx
                .recv_timeout(Duration::from_secs(5))
                .expect("worker entered eval.run");

            assert_eq!(launches.load(Ordering::SeqCst), 1);
            assert!(
                launched_while_held.load(Ordering::SeqCst),
                "GPU lease must be reserved before launching CUDA worker"
            );
            assert_eq!(leases.acquired.load(Ordering::SeqCst), 1);
            assert_eq!(leases.released.load(Ordering::SeqCst), 0);

            // While the evaluator worker is running, both direct and evaluator reservations are refused.
            let busy = leases
                .acquire(settings.memory_bytes)
                .err()
                .expect("second concurrent GPU reservation must be refused while evaluator runs");
            assert_eq!(busy.word, pack_gpu_jobs::words::DEVICE_BUSY);

            let second_call = evaluator
                .call(&EVALUATOR_RUN, &request)
                .expect_err("second concurrent CUDA evaluation must be refused");
            assert_eq!(second_call.word, pack_gpu_jobs::words::DEVICE_BUSY);
            assert_eq!(
                launches.load(Ordering::SeqCst),
                1,
                "refused concurrent call must not launch a second worker"
            );

            proceed_tx.send(()).unwrap();
            worker.join().expect("evaluator thread finished cleanly")
        })
        .expect("CUDA evaluation succeeds with a GPU lease provider");

        let heard: EvaluatorHeard = postcard::from_bytes(&outcome).unwrap();
        assert_eq!(heard.frames.len(), 6);
        assert!(heard.frames.iter().any(|f| f.contains(r#""op":"final""#)));
        assert!(reaped.load(Ordering::SeqCst));
        assert!(
            reaped_while_held.load(Ordering::SeqCst),
            "worker channel must be reaped before releasing the GPU lease"
        );
        assert_eq!(leases.acquired.load(Ordering::SeqCst), 1);
        assert_eq!(leases.released.load(Ordering::SeqCst), 1);
        assert!(!leases.busy.load(Ordering::SeqCst));

        // After the evaluator ends, a subsequent reservation succeeds cleanly.
        let follow_up = leases
            .acquire(settings.memory_bytes)
            .expect("GPU lease must be available again after evaluator ends");
        assert_eq!(leases.acquired.load(Ordering::SeqCst), 2);
        drop(follow_up);
        assert_eq!(leases.released.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn wave5a_fix_hold_program_wires_local_scope_leases_into_evaluator_port() {
        use core_pack_api::rows::scope::Place;
        use host_node::Opening;
        use host_node::child::CHILD_NOT_STARTED;
        use host_node::local_models::{GpuLeases, LocalModelsConfig};
        use host_node::outside::local_scope::{
            LocalScope, install_measured_with_leases, measure::Node,
        };
        use pack_local_inference::leans_on::MODEL_SLOT;
        use std::sync::atomic::Ordering;

        let machine = proofs_host::Machine::new();
        let exe_bytes = b"fake-cuda-runtime-binary";
        let exe_path = machine.folder().join("neon-decode");
        std::fs::write(&exe_path, exe_bytes).unwrap();
        let sha = proofs_host::kit::sha256(exe_bytes);
        let record_path = machine.folder().join("RELEASE-RECORD.json");
        let record = json!({
            "executable": "neon-decode",
            "target": "x86_64-unknown-linux-gnu",
            "sha256": sha,
            "bytes": exe_bytes.len(),
            "version": "0.1.0",
            "features": "eval",
            "kernel_sha256": sha,
            "library_version": "cuda/1",
            "runtime": "neon-decode/0.1.0/cuda",
            "backend": "cuda",
        });
        std::fs::write(&record_path, serde_json::to_vec(&record).unwrap()).unwrap();

        let ask = EvaluatorAsk {
            models: Vec::new(),
            top_k: 1,
            score_ids: Vec::new(),
            region: json!({"probes": [], "tasks": []}).to_string(),
        };
        let request = postcard::to_allocvec(&ask).unwrap();

        let mut opening = Opening::on_this_machine(machine.data(), machine.keys());
        // Register configure_ports_with_config via configure_ports (and idempotently directly).
        configure_ports(&mut opening.ports);
        host_node::program::install_local_models_ports(configure_ports_with_config);

        let config_without_leases = LocalModelsConfig {
            runtime_executable: Some(exe_path.clone()),
            release_record: Some(record_path.clone()),
            ..LocalModelsConfig::default()
        };

        // 1. Pre-local-scope configure leaves gpu_leases == None -> CUDA evaluation fails closed.
        configure_ports_with_config(&mut opening.ports, &config_without_leases);
        let no_lease_err = opening
            .ports
            .local
            .get(&EVALUATOR)
            .expect("EVALUATOR port installed")
            .call(&EVALUATOR_RUN, &request)
            .expect_err("CUDA evaluation without leases must fail closed");
        assert_eq!(no_lease_err.word, CHILD_NOT_STARTED);
        assert!(no_lease_err.why.contains("GPU lease provider"));

        // 2. Applying LocalModelsConfig carrying a lease provider through Program::run's hook path
        //    replaces EVALUATOR with a NamedRuntime backed by that exact provider.
        let provider = ExclusiveLeaseProvider::new();
        let config_with_provider = LocalModelsConfig {
            gpu_leases: Some(Arc::clone(&provider) as Arc<dyn GpuLeases>),
            ..config_without_leases.clone()
        };
        assert!(host_node::program::apply_local_models_on_opening(
            &mut opening,
            &config_with_provider,
        ));
        assert!(opening.ports.local.contains_key(&MODEL_SLOT));
        let held = provider.acquire(config_with_provider.memory_bytes).unwrap();
        let busy_err = opening
            .ports
            .local
            .get(&EVALUATOR)
            .expect("EVALUATOR port updated by hook")
            .call(&EVALUATOR_RUN, &request)
            .expect_err("EVALUATOR must call the wired lease provider");
        assert_eq!(busy_err.word, pack_gpu_jobs::words::DEVICE_BUSY);
        assert_eq!(provider.attempts.load(Ordering::SeqCst), 2);
        drop(held);

        // 3. Without --local-scope (gpu_leases: None), Program::run's hook preserves fail-closed refusal.
        assert!(!host_node::program::apply_local_models_on_opening(
            &mut opening,
            &config_without_leases,
        ));
        assert!(!opening.ports.local.contains_key(&MODEL_SLOT));
        let still_refused = opening
            .ports
            .local
            .get(&EVALUATOR)
            .expect("EVALUATOR port still present")
            .call(&EVALUATOR_RUN, &request)
            .expect_err("absent --local-scope must keep CUDA evaluator fail-closed");
        assert_eq!(still_refused.word, CHILD_NOT_STARTED);

        // 4. End-to-end with install_measured_with_leases (exact Program::run lines 718-731 flow):
        //    EVALUATOR receives the LocalScopePort lease provider and reaches LocalScopePort::acquire.
        let mirror = machine.folder().join("scope-mirror");
        let state = machine.folder().join("scope-state");
        let scratch = machine.folder().join("scope-scratch");
        std::fs::create_dir_all(&mirror).unwrap();
        std::fs::create_dir_all(&state).unwrap();
        std::fs::create_dir_all(&scratch).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o700)).unwrap();
            std::fs::set_permissions(&scratch, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        let scope = LocalScope {
            machine: Id::of(Purpose::new("test.wave5a.machine"), &[b"m"]),
            place: Place::whole_world(Id::of(Purpose::new("test.wave5a.world"), &[b"w"])),
            room: Id::of(Purpose::new("test.wave5a.room"), &[b"r"]),
            lead: Id::of(Purpose::new("test.wave5a.lead"), &[b"l"]),
            mirror,
            state,
            scratch,
            account: "worker".into(),
            line: Id::of(Purpose::new("test.wave5a.line"), &[b"n"]),
            unit: Name::new("oneiron-worker.service"),
        };
        let leases = install_measured_with_leases(
            &mut opening,
            scope,
            Arc::new(host_job_unit::Linux::new()),
            Node::proc(),
        )
        .expect("measured local scope installs with leases");
        let mut config_with_scope = config_without_leases;
        config_with_scope.gpu_leases = Some(leases);
        assert!(host_node::program::apply_local_models_on_opening(
            &mut opening,
            &config_with_scope,
        ));
        let scope_err = opening
            .ports
            .local
            .get(&EVALUATOR)
            .expect("EVALUATOR port wired with local-scope leases")
            .call(&EVALUATOR_RUN, &request)
            .expect_err("unbound local scope refuses inside LocalScopePort::acquire");
        assert_ne!(
            scope_err.word, CHILD_NOT_STARTED,
            "EVALUATOR must not fail with missing GPU lease provider once --local-scope is wired"
        );
        assert_eq!(scope_err.word, Name::new("host.local_scope_invalid"));
        assert!(scope_err.why.contains("local scope is not bound"));
    }
}
