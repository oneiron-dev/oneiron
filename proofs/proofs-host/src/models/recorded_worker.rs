//! A device worker played back: a program that says the frames of an exchange, recorded or made by a test, started by
//! the host's real supervisor behind its real fence. No model answers. What the host wrote on the socket, and the file
//! that travelled beside it, is read from the worker's own folder while it runs ([`RecordedWorker::heard`]).
//!
//! ```text
//! let hello = Exchange::read(&wire.join("wire_01_hello_no_budget.json"));
//! let talk = Exchange::read(&wire.join("wire_05_generate_text_json_streamed.json"));
//! let worker = RecordedWorker::new(&hello, &[&talk]);
//! let runtime = worker.runtime(vec![DeviceHandle { handle, encoding }]);
//! ```

use super::id;
use crate::program::{said, script};
use crate::{a_folder, output_of};
use core_pack_api::ContentHash;
use host_node::child::PinnedBuild;
use host_node::child::native::NativeSupervisor;
use host_node::local_models::{
    DeviceHandle, LocalModelRuntime, PoolSettings, RuntimePins, VerifiedRuntime,
};
use serde_json::Value;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, OnceLock};
use tempfile::TempDir;

/// One exchange of the wire: a request, and what the worker says to it.
#[derive(Clone, Debug)]
pub struct Exchange {
    pub request: Value,
    /// What the record keeps of the file beside the request (`scm_rights_fd`).
    pub file: Value,
    /// The worker's frames, each as the text of the wire.
    pub said: Vec<String>,
    /// The host's cancel, and how many of the frames came before it.
    pub cancel: Option<(Value, usize)>,
}

impl Exchange {
    /// The exchange a file of the record holds.
    pub fn read(file: &Path) -> Exchange {
        let text = std::fs::read_to_string(file);
        let text = text.unwrap_or_else(|why| panic!("{}: {why}", file.display()));
        Exchange::of(&serde_json::from_str(&text).expect("the record is JSON"))
    }

    /// The same from the record's own JSON. A frame is its `json_utf8`: the `parsed` beside it is no contract.
    pub fn of(recorded: &Value) -> Exchange {
        let text = |frame: &Value| frame["json_utf8"].as_str().expect("a frame").to_string();
        let read = |frame: &Value| serde_json::from_str(&text(frame)).expect("a frame is JSON");
        let last = recorded["cancel_sent_after_response_index"].as_u64();
        let responses = recorded["responses"].as_array().expect("the answers");
        Exchange {
            request: read(&recorded["request"]),
            file: recorded["request"]["scm_rights_fd"].clone(),
            said: responses.iter().map(text).collect(),
            cancel: last.map(|last| (read(&recorded["cancel_request"]), last as usize + 1)),
        }
    }

    /// The lines of the program's script: an empty one hears the host's next frame.
    fn script(&self) -> Vec<String> {
        let mut lines = vec![String::new()];
        for (at, frame) in self.said.iter().enumerate() {
            if self
                .cancel
                .as_ref()
                .is_some_and(|(_, before)| *before == at)
            {
                lines.push(String::new());
            }
            lines.push(frame.clone());
        }
        lines
    }
}

/// The program of the played worker, compiled once in a test's process.
fn program() -> &'static [u8] {
    static PROGRAM: OnceLock<Vec<u8>> = OnceLock::new();
    PROGRAM.get_or_init(|| compiled("src/models/recorded_worker/program.rs"))
}

/// A worker's program, compiled by `rustc` alone from this source in the crate.
pub(super) fn compiled(source: &str) -> Vec<u8> {
    let folder = a_folder();
    let program = folder.path().join("worker");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join(source);
    let mut rustc = Command::new(Path::new(env!("CARGO")).with_file_name("rustc"));
    rustc.arg("--edition=2024").arg(source);
    said(output_of(rustc.arg("-o").arg(&program)));
    std::fs::read(program).expect("the program is compiled")
}

/// A worker that will say these exchanges, each to the host's next request. A second start says them from the first.
pub struct RecordedWorker {
    folder: TempDir,
    script: String,
}

impl RecordedWorker {
    pub fn new(hello: &Exchange, answers: &[&Exchange]) -> RecordedWorker {
        let exchanges = std::iter::once(&hello).chain(answers);
        let lines: Vec<String> = exchanges.flat_map(|exchange| exchange.script()).collect();
        let folder = a_folder();
        let path = script(folder.path(), "worker", "");
        std::fs::write(path, program()).expect("the program is written");
        RecordedWorker {
            folder,
            script: lines.join("\n"),
        }
    }

    /// The host's runtime over this worker, which it takes to hold these handles.
    pub fn runtime(&self, handles: Vec<DeviceHandle>) -> Arc<LocalModelRuntime> {
        let build = PinnedBuild {
            hash: ContentHash::of(program()),
            program: self.folder.path().join("worker"),
            args: Vec::new(),
        };
        let told = PinnedBuild {
            args: vec![self.script.clone()],
            ..build.clone()
        };
        let pins = RuntimePins {
            runtime: "recorded".into(),
            features: "recorded".into(),
            backend: "cpu".into(),
            library_version: "recorded".into(),
            kernel_sha256: "recorded".into(),
        };
        let settings = PoolSettings {
            run_root: Some(self.folder.path().join("runs")),
            ..PoolSettings::default()
        };
        let runtime = LocalModelRuntime::with_launcher(
            Arc::new(NativeSupervisor::new(vec![told])),
            VerifiedRuntime { build, pins },
            id("a recorded worker"),
            Vec::new(),
            settings,
        );
        Arc::new(runtime.with_device(handles, Box::new(|_| Ok(()))))
    }

    /// Every frame the running worker heard after the host's hello, with the text of the file beside it.
    pub fn heard(&self) -> Vec<(Value, String)> {
        let runs = std::fs::read_dir(self.folder.path().join("runs"));
        let runs = runs.into_iter().flatten().flatten();
        let logs = runs.filter_map(|run| std::fs::read_to_string(run.path().join("heard")).ok());
        let pairs = |log: String| {
            let lines: Vec<String> = log.lines().map(str::to_string).collect();
            let frame =
                |pair: &[String]| Some((serde_json::from_str(&pair[0]).ok()?, pair[1].clone()));
            let after_the_hello = lines.chunks_exact(2).skip(1);
            after_the_hello.filter_map(frame).collect::<Vec<_>>()
        };
        logs.flat_map(pairs).collect()
    }
}
