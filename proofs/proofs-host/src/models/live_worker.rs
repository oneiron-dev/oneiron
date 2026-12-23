//! The released build of the device worker itself, on a machine that has it: the host's own runtime starts it, by its
//! real supervisor behind its real fence, with the model of one recorded `model.load`. What the host has no call for
//! (which models the worker holds, how many calls it is at, an unload) a test asks of the same running worker, on a
//! connection of its own ([`LiveWorker::ask`]).
//!
//! ```text
//! let load = Exchange::read(&wire.join("wire_09_load_qwen35_utf8_split.json"));
//! let worker = LiveWorker::new(&program, sha256, bytes, &load, &model);
//! let answer = worker.ask("model.unload", json!({ "handle": "qwen35-utf8-split", "force": false }));
//! ```

use super::recorded_worker::Exchange;
use crate::a_folder;
use crate::program::PATIENCE;
use host_node::local_models::{
    DeviceHandle, DeviceWorker, InputEncoding, LocalModelRuntime, PoolSettings, VerifiedRuntime,
};
use serde_json::{Value, json};
use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use tempfile::TempDir;

/// A released worker with one model, under the host's runtime.
pub struct LiveWorker {
    pub runtime: Arc<LocalModelRuntime>,
    /// The pins its model is loaded by.
    pub pins: Value,
    folder: TempDir,
}

impl LiveWorker {
    /// The host's runtime ([`LocalModelRuntime::native`]) over the build at `program`, which is the one of this SHA-256
    /// and length or is not taken. The first call starts it, and the file `model` is loaded by the recorded `load`.
    pub fn new(
        program: &Path,
        sha256: &str,
        bytes: u64,
        load: &Exchange,
        model: &Path,
    ) -> LiveWorker {
        let folder = a_folder();
        let load = load.request["body"].clone();
        let pins = load["pins"].clone();
        let mut release = pins.clone();
        release["sha256"] = json!(sha256);
        release["bytes"] = json!(bytes);
        let record = folder.path().join("release.json");
        fs::write(&record, release.to_string()).expect("the record is written");
        let build = VerifiedRuntime::load(program, &record).expect("the released build");
        let settings = PoolSettings {
            run_root: Some(folder.path().join("runs")),
            ..PoolSettings::default()
        };
        let handle = DeviceHandle {
            handle: load["handle"].as_str().expect("a handle").into(),
            encoding: match load["input_encoding"].as_str() {
                Some("text_json") => InputEncoding::TextJson,
                _ => InputEncoding::ChatJson,
            },
        };
        let model = fs::read(model).expect("the model");
        let loads = move |worker: &mut DeviceWorker| {
            let loaded = worker.ask("model.load", load.clone(), Some(&model));
            loaded.map(drop)
        };
        let runtime = LocalModelRuntime::native(build, Vec::new(), settings);
        LiveWorker {
            runtime: Arc::new(runtime.with_device(vec![handle], Box::new(loads))),
            pins,
            folder,
        }
    }

    /// Asks the running worker, beside the host, one request that one frame of the same op answers: that frame's body.
    pub fn ask(&self, op: &str, body: Value) -> Value {
        let runs = fs::read_dir(self.folder.path().join("runs")).expect("a worker was started");
        let mut sockets = runs.flatten().map(|run| run.path().join("neon.sock"));
        let worker = sockets.find_map(|socket| UnixStream::connect(socket).ok());
        let mut worker = worker.expect("the worker runs");
        worker.set_read_timeout(Some(PATIENCE)).unwrap();
        let hello = json!({ "v": 1, "op": "hello", "request_id": 1, "body": {} });
        let epoch = answered(&mut worker, &hello)["epoch"].take();
        let asked = json!({ "v": 1, "op": op, "request_id": 2, "epoch": epoch, "body": body });
        let mut answer = answered(&mut worker, &asked);
        assert_eq!(answer["op"], op, "{answer}");
        answer["body"].take()
    }
}

/// Says one frame, and hears the next.
fn answered(worker: &mut UnixStream, frame: &Value) -> Value {
    let frame = frame.to_string();
    let length = (frame.len() as u64).to_be_bytes();
    worker.write_all(&length).expect("the worker hears");
    worker.write_all(frame.as_bytes()).expect("it hears whole");
    let mut length = [0; 8];
    worker.read_exact(&mut length).expect("the worker answers");
    let mut answer = vec![0; u64::from_be_bytes(length) as usize];
    worker.read_exact(&mut answer).expect("it answers whole");
    serde_json::from_slice(&answer).expect("a frame is JSON")
}
