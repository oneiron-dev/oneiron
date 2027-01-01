// SPDX-License-Identifier: Apache-2.0
//! Drive the real executable. Use Client for normal calls and a raw stream
//! for refusals, descriptor ownership, or a deliberately blocked reader.
#![allow(dead_code)] // Each integration target uses a different subset.
use neon_decode::{
    frame::{self, Frame},
    transport,
};
use serde_json::{json, Value};
use std::{fs::File, os::unix::net::UnixStream, process::Command};
#[path = "process.rs"]
pub mod process;
pub use process::{Dir, Worker};
pub const BIN: &str = env!("CARGO_BIN_EXE_neon-decode");
pub const REQUEST: u64 = 3;

impl Worker {
    pub fn start(config: Value) -> Self {
        let dir = Dir::new();
        dir.launch(&mut Command::new(BIN), &dir.config(&config))
    }

    pub fn device() -> Self {
        Self::start(json!({"mode":"device"}))
    }

    pub fn connect(&self) -> UnixStream {
        UnixStream::connect(&self.socket).unwrap()
    }

    pub fn sealed(&self, bytes: &[u8]) -> File {
        transport::readonly_region(&self.dir.0, bytes).unwrap()
    }

    pub fn load(&self, handle: &str, encoding: &str, bytes: &[u8]) -> Value {
        let mut body = json!({"input_encoding":encoding});
        if encoding == "chat_json" {
            body["backend"] = json!("cpu");
        }
        self.pin_and_load(handle, body, bytes).1
    }

    pub fn pin_and_load(&self, handle: &str, mut body: Value, bytes: &[u8]) -> (Value, Value) {
        let mut observe = body.clone();
        observe["observe_only"] = json!(true);
        let observed = self.client.model_load(observe, bytes).unwrap();
        body["handle"] = json!(handle);
        body["pins"] = observed["identity"].clone();
        if let Some(backend) = body.get("backend").filter(|v| *v == "cpu") {
            assert_eq!(&observed["identity"]["backend"], backend);
        }
        (observed, self.client.model_load(body, bytes).unwrap())
    }

    pub fn ask_on(&self, stream: &UnixStream, op: &str, id: u64, body: Value, files: &[&File]) -> Frame {
        transport::send_with_descriptors(stream, &Frame::new(op, id, body).at(&self.client.epoch), files)
            .unwrap();
        let (reply, fd) = transport::recv(stream).unwrap().expect("a reply");
        assert!(fd.is_none());
        assert_eq!(reply.request_id, id);
        assert_eq!(reply.epoch.as_deref(), Some(self.client.epoch.as_str()));
        reply
    }

    pub fn ok(&self, op: &str, body: Value, files: &[&File]) -> Value {
        let reply = self.ask_on(&self.connect(), op, 7, body, files);
        assert_eq!(reply.op, op, "{op} refused: {}", reply.body);
        reply.body
    }

    pub fn refused(&self, op: &str, body: Value, files: &[&File]) -> Value {
        let reply = self.ask_on(&self.connect(), op, 7, body, files);
        assert_eq!(reply.op, "refused", "{op} was not refused: {}", reply.body);
        reply.body
    }

    pub fn list(&self) -> Value {
        self.ok("index.list", json!({}), &[])
    }

    pub fn send(
        &self,
        op: &str,
        mut body: Value,
        input: Option<(&[u8], &str)>,
        files: &[&File],
    ) -> UnixStream {
        let stream = self.connect();
        let region = input.map(|(bytes, encoding)| {
            body["input"] = frame::region(REQUEST, bytes.len() as u64, encoding);
            self.sealed(bytes)
        });
        let carried: Vec<_> = region.iter().chain(files.iter().copied()).collect();
        let request = Frame::new(op, REQUEST, body).at(&self.client.epoch);
        transport::send_with_descriptors(&stream, &request, &carried).unwrap();
        stream
    }

    pub fn exchange(&self, op: &str, body: Value, input: Option<(&[u8], &str)>) -> Vec<Frame> {
        read_answer(&self.send(op, body, input, &[]), op)
    }

    #[cfg(target_os = "linux")]
    pub fn mapped_regions(&self) -> usize {
        std::fs::read_to_string(format!("/proc/{}/maps", self.child.id()))
            .unwrap()
            .lines()
            .filter(|line| line.contains("memfd:neon-decode-region"))
            .count()
    }
}

pub fn read_answer(stream: &UnixStream, op: &str) -> Vec<Frame> {
    let mut frames = Vec::new();
    loop {
        let (frame, fd) = transport::recv(stream).unwrap().expect("a frame of the answer");
        assert!(fd.is_none());
        assert_eq!(frame.request_id, REQUEST);
        let end = matches!(frame.op.as_str(), "final" | "refused" | "released") || frame.op == op;
        frames.push(frame);
        if end {
            return frames;
        }
    }
}

pub fn exact_memory_defaults() -> Value {
    json!({"suffix_window_bytes":128, "min_len_bytes":16, "len_ramp_bytes":12.0,
        "lookahead_bytes":64, "max_tied_hits":16, "max_hits_examined":256, "policy":"newest_wins",
        "recency_gamma":0.35, "lam_max":0.85, "entropy_gate":true, "base":0.45, "uncert_scale":0.55})
}

#[cfg(feature = "qwen35")]
pub fn check_qwen_execution(execution: &Value, backend: &str, needed: usize, limit: usize) {
    let keys: Vec<_> = execution.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(execution["packed_bytes_needed"], needed);
    assert_eq!(execution["packed_bytes_limit"], limit);
    if backend == "auto" && execution["backend"] == "metal" {
        assert!(cfg!(target_os = "macos"));
        assert_eq!(
            keys,
            [
                "backend",
                "packed_bytes",
                "packed_bytes_needed",
                "packed_bytes_limit",
                "fallback_reason",
                "metal_device",
                "metal_family",
                "startup_check"
            ]
        );
        assert_eq!(execution["packed_bytes"], 0);
        assert_eq!(execution["fallback_reason"], Value::Null);
        assert_eq!(execution["startup_check"]["passed"], true);
    } else {
        assert_eq!(
            keys,
            [
                "backend",
                "cpu_packed",
                "packed_bytes",
                "packed_bytes_needed",
                "packed_bytes_limit",
                "fallback_reason"
            ]
        );
        assert_eq!(execution["backend"], "cpu");
        if backend == "auto" && cfg!(target_os = "macos") {
            assert!(execution["fallback_reason"].as_str().is_some_and(|reason| !reason.is_empty()));
        } else {
            assert_eq!(execution["fallback_reason"], Value::Null);
        }
        assert_eq!(execution["cpu_packed"], needed <= limit);
        assert_eq!(execution["packed_bytes"], if needed <= limit { needed } else { 0 });
    }
}
