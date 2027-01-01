//! The one-shot evaluator loads both versions under their pins and scores the same
//! region with each. The pack keeps every worker frame verbatim, including refusals.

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
        let identity = loaded
            .body
            .get("identity")
            .filter(|value| value.is_object())
            .and_then(|value| NativePins::deserialize(value).ok());
        if identity.as_ref() != Some(pins) {
            let why = format!("the worker holds {} under other pins", model.handle);
            return Err(gone(why).into());
        }
        Ok(())
    }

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
    use core_pack_api::rows::store::BlobHash;
    use host_node::child::CHILD_NOT_STARTED;
    use host_node::local_models::{GpuLease, GpuLeases, LocalModelsConfig};
    use pack_gpu_jobs::words::DEVICE_BUSY;
    use proofs_host::Machine;
    use serde_json::Value;
    use std::fs;
    use std::sync::{Mutex, mpsc};
    use std::thread;

    fn empty_request() -> Vec<u8> {
        postcard::to_allocvec(&EvaluatorAsk {
            models: vec![],
            top_k: 1,
            score_ids: vec![],
            region: json!({"probes":[],"tasks":[]}).to_string(),
        })
        .unwrap()
    }

    fn missing_lease(error: Refusal) {
        assert_eq!(error.word, CHILD_NOT_STARTED);
        assert_eq!(error.why, "CUDA workers need a GPU lease provider");
    }

    #[test]
    fn cuda_evaluation_cannot_bypass_admission_by_launching_outside_the_pool() {
        use proofs_host::models::decision_worker::{DecisionWorker, Refuses};
        let worker = DecisionWorker::new(Refuses::Nothing);
        let mut runtime = worker.runtime();
        runtime.pins.backend = "cuda".into();
        let root = worker.settings().run_root.unwrap();
        let evaluator = DeviceEvaluator::new(worker.launcher(), runtime, worker.settings());
        missing_lease(
            evaluator
                .call(&EVALUATOR_RUN, &empty_request())
                .unwrap_err(),
        );
        assert!(!root.try_exists().unwrap());
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Event {
        Acquired,
        Launched,
        Busy,
        Reaped,
        Released,
    }
    use Event::*;

    #[derive(Clone, Default)]
    struct Device(Arc<Mutex<Vec<Event>>>);

    impl Device {
        fn record(&self, event: Event) {
            self.0.lock().unwrap().push(event);
        }
        fn events(&self) -> Vec<Event> {
            self.0.lock().unwrap().clone()
        }
    }

    struct Held(Device);
    impl Drop for Held {
        fn drop(&mut self) {
            self.0.record(Released);
        }
    }

    impl GpuLeases for Device {
        fn acquire(&self, _: u64) -> Result<GpuLease, Refusal> {
            let mut events = self.0.lock().unwrap();
            if !matches!(events.last(), None | Some(Released)) {
                events.push(Busy);
                return Err(Refusal::new(DEVICE_BUSY, "GPU lease already held"));
            }
            events.push(Acquired);
            Ok(Box::new(Held(self.clone())))
        }
    }

    // One request may produce many frames. The worker script decides when each arrives.
    struct Channel<F> {
        device: Device,
        sent: Value,
        next: F,
    }
    impl<F> WorkerChannel for Channel<F>
    where
        F: FnMut(&Value, Duration) -> Result<(&'static str, Value), Refusal> + Send,
    {
        fn send_frame(&mut self, payload: &[u8]) -> Result<(), Refusal> {
            self.sent = serde_json::from_slice(payload).unwrap();
            Ok(())
        }
        fn send_frame_with_region(&mut self, payload: &[u8], _: &[u8]) -> Result<(), Refusal> {
            self.send_frame(payload)
        }
        fn recv_frame(&mut self, timeout: Duration) -> Result<Vec<u8>, Refusal> {
            let (op, body) = (self.next)(&self.sent, timeout)?;
            let reply = json!({
                "v":SCHEMA_VERSION,"op":op,"request_id":self.sent["request_id"],
                "epoch":"epoch-1","body":body,
            });
            Ok(serde_json::to_vec(&reply).unwrap())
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
            self.device.record(Reaped);
            Ok(())
        }
    }

    #[test]
    fn ask_deducts_elapsed_budget_across_intermediate_frames() {
        let ask = |within_ms, frames, delay_ms, honors_timeout| {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let timeouts = seen.clone();
            let delay = Duration::from_millis(delay_ms);
            let next = move |_: &Value, timeout: Duration| {
                let mut seen = timeouts.lock().unwrap();
                seen.push(timeout);
                if seen.len() > frames {
                    return Ok(("final", json!({})));
                }
                if honors_timeout && delay > timeout {
                    thread::sleep(timeout);
                    return Err(Refusal::new(CHILD_OUT_OF_BUDGET, "receive timed out"));
                }
                thread::sleep(delay);
                let op = if seen.len() % 2 == 1 {
                    "accepted"
                } else {
                    "admitted"
                };
                Ok((op, json!({})))
            };
            let channel = Channel {
                sent: Value::Null,
                next,
                device: Device::default(),
            };
            let within = Duration::from_millis(within_ms);
            let mut talk = Talk {
                channel: Box::new(channel),
                step: Duration::from_secs(1),
                epoch: Some("epoch-1".into()),
                asked: 0,
                frames: vec![],
            };
            let result = talk.ask("eval.run", json!({}), None, within);
            let timeouts = seen.lock().unwrap().clone();
            assert!(timeouts[0] <= within);
            assert!(timeouts.windows(2).all(|p| p[1] < p[0]), "{timeouts:?}");
            (result, timeouts)
        };
        let (done, seen) = ask(5_000, 1, 20, true);
        assert_eq!(done.unwrap().op, "final");
        assert_eq!(seen.len(), 2);
        assert!(seen[0] - seen[1] >= Duration::from_millis(15), "{seen:?}");
        for (budget, frames, delay, honors_timeout) in [(60, 8, 20, true), (20, 1, 35, false)] {
            let (result, seen) = ask(budget, frames, delay, honors_timeout);
            let Err(Stop::Gone(error)) = result else {
                panic!("expected timeout after {seen:?}")
            };
            assert_eq!(error.word, CHILD_OUT_OF_BUDGET);
            if !honors_timeout {
                assert_eq!(seen.len(), 1, "no second receive after the deadline");
            }
        }
    }

    struct Launcher {
        device: Device,
        channel: Mutex<Option<Box<dyn WorkerChannel>>>,
    }

    impl WorkerLauncher for Launcher {
        fn serve(
            &self,
            _: &NativeLaunchSpec,
            _: &NativePins,
            _: &[u8],
        ) -> Result<Box<dyn WorkerChannel>, Refusal> {
            panic!("evaluator needs a device worker")
        }

        fn serve_device(&self, _: &NativeLaunchSpec) -> Result<Box<dyn WorkerChannel>, Refusal> {
            self.device.record(Launched);
            Ok(self.channel.lock().unwrap().take().expect("one launch"))
        }
        fn revoke(&self, _: &Id) -> usize {
            0
        }
    }

    fn configured(machine: &Machine) -> LocalModelsConfig {
        let executable = machine.folder().join("neon-decode");
        let release = machine.folder().join("RELEASE-RECORD.json");
        let bytes = b"fake-cuda-runtime-binary";
        fs::write(&executable, bytes).unwrap();
        let sha = proofs_host::kit::sha256(bytes);
        let record = json!({
            "executable":"neon-decode","target":"x86_64-unknown-linux-gnu",
            "sha256":sha,"bytes":bytes.len(),"version":"0.1.0","features":"eval",
            "kernel_sha256":sha,"library_version":"cuda/1",
            "runtime":"neon-decode/0.1.0/cuda","backend":"cuda",
        });
        fs::write(&release, record.to_string()).unwrap();
        LocalModelsConfig {
            runtime_executable: Some(executable),
            release_record: Some(release),
            ..LocalModelsConfig::default()
        }
    }

    #[test]
    fn wave5a_fix_hold_cuda_evaluator_with_lease_provider_runs_holds_and_releases_lease() {
        let machine = Machine::new();
        let config = configured(&machine);
        let runtime = VerifiedRuntime::load(
            &config.runtime_executable.unwrap(),
            &config.release_record.unwrap(),
        )
        .unwrap();
        let device = Device::default();
        let bytes = b"mock-model-weights".to_vec();
        let hash = BlobHash::of(&bytes);
        let pins = runtime.pins_for_model(hash);
        let (entered, waiting) = mpsc::channel();
        let (resume, go) = mpsc::channel();
        let next = move |sent: &Value, _: Duration| {
            let reply = match sent["op"].as_str().unwrap() {
                "hello" => ("hello", json!({"mode":"device"})),
                "model.load" => ("model.load", json!({"identity":pins})),
                "eval.run" => {
                    entered.send(()).unwrap();
                    go.recv_timeout(Duration::from_secs(5))
                        .expect("test released evaluation");
                    ("final", json!({"outcome":"done"}))
                }
                "model.unload" => ("model.unload", json!({})),
                "drain" => ("drained", json!({})),
                "shutdown" => ("shutdown", json!({})),
                op => panic!("unexpected evaluator operation {op}"),
            };
            Ok(reply)
        };
        let channel = Channel {
            device: device.clone(),
            sent: Value::Null,
            next,
        };
        let launcher = Launcher {
            device: device.clone(),
            channel: Mutex::new(Some(Box::new(channel))),
        };
        let settings = PoolSettings {
            gpu_leases: Some(Arc::new(device.clone())),
            ..PoolSettings::default()
        };
        let memory = settings.memory_bytes;
        let evaluator = DeviceEvaluator::new(Arc::new(launcher), runtime, settings);
        let request = postcard::to_allocvec(&EvaluatorAsk {
            models: vec![EvaluatorModel {
                handle: "candidate".into(),
                hash,
                bytes,
            }],
            top_k: 2,
            score_ids: vec![1, 2],
            region: json!({"probes":[{"x":0.5}],"tasks":[]}).to_string(),
        })
        .unwrap();
        let evaluate = || evaluator.call(&EVALUATOR_RUN, &request);
        let outcome = thread::scope(|scope| {
            let worker = scope.spawn(&evaluate);
            waiting
                .recv_timeout(Duration::from_secs(5))
                .expect("worker entered eval.run");
            assert_eq!(device.events(), [Acquired, Launched]);
            let busy = device
                .acquire(memory)
                .err()
                .expect("second GPU reservation refused");
            assert_eq!(busy.word, DEVICE_BUSY);
            assert_eq!(evaluate().unwrap_err().word, DEVICE_BUSY);
            assert_eq!(device.events(), [Acquired, Launched, Busy, Busy]);
            resume.send(()).unwrap();
            worker.join().unwrap().unwrap()
        });
        let heard: EvaluatorHeard = postcard::from_bytes(&outcome).unwrap();
        let ops: Vec<_> = heard
            .frames
            .iter()
            .map(|frame| serde_json::from_str::<Value>(frame).unwrap()["op"].take())
            .collect();
        assert_eq!(
            ops,
            [
                "hello",
                "model.load",
                "final",
                "model.unload",
                "drained",
                "shutdown"
            ]
        );
        assert_eq!(
            device.events(),
            [Acquired, Launched, Busy, Busy, Reaped, Released]
        );
        let next = device.acquire(memory).unwrap();
        assert_eq!(device.events().last(), Some(&Acquired));
        drop(next);
        assert_eq!(&device.events()[6..], &[Acquired, Released]);
    }

    #[test]
    fn wave5a_fix_hold_program_wires_local_scope_leases_into_evaluator_port() {
        use core_pack_api::rows::scope::Place;
        use host_node::Opening;
        use host_node::outside::local_scope::{
            LocalScope, install_measured_with_leases, measure::Node,
        };
        use host_node::program::apply_local_models_on_opening as install;
        use pack_local_inference::leans_on::MODEL_SLOT;
        use std::os::unix::fs::DirBuilderExt;

        let machine = Machine::new();
        let mut opening = Opening::on_this_machine(machine.data(), machine.keys());
        configure_ports(&mut opening.ports);
        let mut config = configured(&machine);
        let request = empty_request();
        let refusal = |opening: &Opening| {
            opening.ports.local[&EVALUATOR]
                .call(&EVALUATOR_RUN, &request)
                .unwrap_err()
        };
        configure_ports_with_config(&mut opening.ports, &config);
        missing_lease(refusal(&opening));

        let device = Device::default();
        config.gpu_leases = Some(Arc::new(device.clone()));
        assert!(install(&mut opening, &config));
        assert!(opening.ports.local.contains_key(&MODEL_SLOT));
        let held = device.acquire(config.memory_bytes).unwrap();
        assert_eq!(refusal(&opening).word, DEVICE_BUSY);
        assert_eq!(device.events(), [Acquired, Busy]);
        drop(held);

        config.gpu_leases = None;
        assert!(!install(&mut opening, &config));
        assert!(!opening.ports.local.contains_key(&MODEL_SLOT));
        missing_lease(refusal(&opening));

        let folder = |name: &str| {
            let path = machine.folder().join(name);
            fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
            path
        };
        let scope = LocalScope {
            machine: Id::of(Purpose::new("test.wave5a.machine"), &[b"m"]),
            place: Place::whole_world(Id::of(Purpose::new("test.wave5a.world"), &[b"w"])),
            room: Id::of(Purpose::new("test.wave5a.room"), &[b"r"]),
            lead: Id::of(Purpose::new("test.wave5a.lead"), &[b"l"]),
            mirror: folder("scope-mirror"),
            state: folder("scope-state"),
            scratch: folder("scope-scratch"),
            account: "worker".into(),
            line: Id::of(Purpose::new("test.wave5a.line"), &[b"n"]),
            unit: Name::new("oneiron-worker.service"),
        };
        let unit = Arc::new(host_job_unit::Linux::new());
        config.gpu_leases =
            Some(install_measured_with_leases(&mut opening, scope, unit, Node::proc()).unwrap());
        assert!(install(&mut opening, &config));
        let error = refusal(&opening);
        assert_eq!(error.word, Name::new("host.local_scope_invalid"));
        assert!(error.why.contains("local scope is not bound"));
    }
}
