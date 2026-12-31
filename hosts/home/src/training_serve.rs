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

/// Fills the port on a host that is told of a local runtime, as it is for its local models: by its environment or on
/// its command line. On any other the port stays empty, and a test there ends without a score.
pub fn configure_ports(ports: &mut Ports) {
    let mut told = local_models::config_from_env();
    let words: Vec<String> = std::env::args().collect();
    for pair in words.windows(2) {
        // A flag that does not read is refused by the program itself.
        let _ = local_models::apply_cli_flag(&mut told, &pair[0], &pair[1]);
    }
    if let (Some(executable), Some(record)) = (told.runtime_executable, told.release_record) {
        let settings = PoolSettings {
            pages: told.pages,
            step_timeout: told.step_timeout,
            memory_bytes: told.memory_bytes,
            run_root: told.run_root,
            gpu_leases: told.gpu_leases,
            idle_unload_timeout: None,
        };
        let named = NamedRuntime {
            executable,
            record,
            settings,
        };
        ports.local.insert(EVALUATOR, Arc::new(named));
    }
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
}
