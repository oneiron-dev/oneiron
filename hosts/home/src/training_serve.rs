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
use host_node::child::{CHILD_ENDED, ChildBudget};
use host_node::local_models::{self, PoolSettings, VerifiedRuntime, WorkerChannel, WorkerLauncher};
use pack_local_inference::exl3_frame::{IncomingFrame, SCHEMA_VERSION, decode_payload};
use pack_model_training::forms::{EvaluatorAsk, EvaluatorHeard, EvaluatorModel};
use pack_model_training::ports::{EVALUATOR, EVALUATOR_RUN};
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// The most bytes of one frame, as for the workers of `model.slot`.
const FRAME_MOST: u32 = 16 << 20;
/// How long a worker that has answered may take to say it ends.
const ENDS_WITHIN: Duration = Duration::from_secs(2);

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
                setting: Name::new("local.on"),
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
        loop {
            let said = self.channel.recv_frame(within)?;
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
