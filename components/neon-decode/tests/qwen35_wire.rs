// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "qwen35")]

#[path = "../crates/neon-decode-qwen35-gguf/tests/support/tiny.rs"]
#[allow(dead_code)]
mod tiny;

#[path = "support/worker.rs"]
mod worker;
use neon_decode::{backend::DecodeBackend, execution::Execution, ids_sha256, qwen35::Qwen35, sha256};
use neon_decode_qwen35_gguf::{CpuPlan, Model, PACKED_BYTES_AT_MOST};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    process::Command,
};
use worker::{Dir, BIN};

fn config() -> Value {
    json!({"pages":2,"input_encoding":"chat_json","model_fd":0,"renderer":"mini","tokenizer":"lean"})
}

fn chat() -> Value {
    json!({"messages":[{"role":"user","content":"hi"}]})
}

impl Dir {
    fn model(&self) -> File {
        File::open(self.0.join("tiny.gguf")).unwrap()
    }

    fn observe(&self, args: &[&str]) -> Vec<u8> {
        worker::process::stdout(Command::new(BIN).args(args).arg(self.config(&config())).stdin(self.model()))
    }
}

// Keep the trunk and cache real. Make the head select a pair of printable
// tied maxima, or all-zero logits so the counted EOS wins at ID zero.
fn wire(eos: bool) {
    let dir = Dir::new();
    let mut data = tiny::tiny();
    let model = Model::parse(&data).unwrap();
    let head = &model.tensors["output.weight"];
    assert_eq!(head.kind, 0);
    data[head.offset..head.offset + head.len].fill(0);
    if !eos {
        for (letter, x) in [(b'A', 1f32), (b'B', -1.), (b'C', 1.), (b'D', -1.)] {
            let at = head.offset + tiny::byte_id(letter) as usize * tiny::EMBD * 4;
            data[at..at + 4].copy_from_slice(&x.to_le_bytes());
        }
    }
    fs::write(dir.0.join("tiny.gguf"), &data).unwrap();
    let mut cfg = config();
    cfg["pins"] = serde_json::from_slice(&dir.observe(&["observe"])).unwrap();
    assert_eq!(cfg["pins"]["model"], format!("sha256:{}", sha256(&data)));
    assert_eq!(cfg["pins"]["backend"], if cfg!(target_os = "macos") { "metal" } else { "cpu" });
    let path = dir.config(&cfg);
    let worker = dir.launch(Command::new(BIN).stdin(dir.model()), &path);
    let client = &worker.client;
    assert_eq!(client.hello["model"], "qwen35");
    if !eos {
        let first = worker::process::output(Command::new(BIN).arg("qualify").arg(&path).arg(&worker.socket));
        assert_eq!(first["usage"]["completion_tokens"], 1);
        assert!(first.get("token_ids").is_none());
        let mut wrong = cfg["pins"].clone();
        wrong["model"] = json!(format!("sha256:{}", "a".repeat(64)));
        assert!(client.qualify(&wrong).is_err());
    }
    let chat = chat();
    let params = json!({"temperature":0.0,"max_tokens":3,"return_token_ids":true});
    let mut prompt = vec![tiny::IM_START_ID];
    prompt.extend(tiny::byte_ids(b"user\nhi"));
    prompt.extend([tiny::IM_END_ID, tiny::byte_id(b'\n'), tiny::IM_START_ID]);
    prompt.extend(tiny::byte_ids(b"assistant\n"));
    let answer = client.generate(&chat, params.clone(), None).unwrap();
    assert_eq!(answer["prompt_ids_sha256"], ids_sha256(&prompt));
    assert_eq!(answer["usage"]["prompt_tokens"], prompt.len());
    let ids = answer["token_ids"].as_array().unwrap();
    assert_eq!(answer["usage"]["completion_tokens"], ids.len());
    if eos {
        assert_eq!(ids, &vec![json!(tiny::EOS_ID)]);
        assert_eq!(answer["finish_reason"], "stop");
        assert_eq!(answer["message"]["content"], "");
    } else {
        assert_eq!(answer["finish_reason"], "length");
        assert_eq!(ids.len(), 3);
        assert!(ids.iter().all(|v| *v == tiny::byte_id(b'A') || *v == tiny::byte_id(b'B')));
        assert_eq!(answer["top_two_gaps"], json!([0.0, 0.0, 0.0]));
    }
    let mut text = String::new();
    let streamed = client
        .generate_with(&chat, params, None, None, true, |frame| {
            if frame.op == "token" {
                text.push_str(frame.body["text"].as_str().unwrap());
            }
        })
        .unwrap();
    assert_eq!(streamed["token_ids"], answer["token_ids"]);
    assert_eq!(answer["message"]["content"], text);
    assert_eq!(streamed["message"], answer["message"]);
}

#[test]
fn observe_serve_qualify_greedy_and_counted_eos() {
    wire(false);
    wire(true);
}

#[test]
fn single_model_packed_bytes_at_most_option_matches_default() {
    let dir = Dir::new();
    let data = tiny::tiny();
    fs::write(dir.0.join("tiny.gguf"), &data).unwrap();
    let load = |limit| Qwen35::load_with_options(dir.model(), "cpu", limit).unwrap().0;
    let default = load(PACKED_BYTES_AT_MOST);
    let needed = default.packed_bytes_needed();
    assert!(needed > 0 && default.cpu_packed());
    assert_eq!(default.packed_bytes(), needed);
    for limit in [0, needed - 1, needed, PACKED_BYTES_AT_MOST] {
        let device = load(limit);
        let packed = if limit < needed { 0 } else { needed };
        assert_eq!(device.resident_bytes(), default.resident_bytes());
        assert_eq!(device.cpu_packed(), limit >= needed);
        assert_eq!(device.execution()["cpu_packed"], limit >= needed);
        assert_eq!((device.packed_bytes(), device.packed_bytes_limit()), (packed, limit));
        assert_eq!(device.packed_bytes_needed(), needed);
        assert_eq!(
            device.execution_report(),
            Execution::Cpu {
                packed_bytes: packed as u64,
                packed_bytes_needed: needed as u64,
                packed_bytes_limit: limit as u64,
                fallback_reason: None,
            }
        );
    }
    let mut cfg = config();
    cfg["pins"] = serde_json::from_slice(&dir.observe(&["--packed-bytes-at-most=0", "observe"])).unwrap();
    let run = |extra: &[&str]| {
        let worker = dir.launch(Command::new(BIN).args(extra).stdin(dir.model()), &dir.config(&cfg));
        let params = json!({"temperature":0.0,"max_tokens":6,"return_token_ids":true});
        let answer = worker.client.generate(&chat(), params, None).unwrap();
        ["token_ids", "top_two_gaps", "message", "prompt_ids_sha256"].map(|key| answer[key].clone())
    };
    assert_eq!(run(&[]), run(&["--packed-bytes-at-most", "0"]));
}

#[test]
fn observe_execution_option_keeps_the_pins_byte_for_byte() {
    let dir = Dir::new();
    let data = tiny::tiny();
    fs::write(dir.0.join("tiny.gguf"), &data).unwrap();
    let needed = CpuPlan::new(&Model::parse(&data).unwrap(), &data).unwrap().packed_bytes_needed();
    let plain = dir.observe(&["observe"]);
    let pins: Value = serde_json::from_slice(&plain).unwrap();
    assert!(pins.get("execution").is_none() && pins.get("identity").is_none());
    assert_eq!(dir.observe(&["observe", "--packed-bytes-at-most=0"]), plain);
    for (args, limit) in [
        (&["observe", "--execution"][..], PACKED_BYTES_AT_MOST),
        (&["--execution", "observe"], PACKED_BYTES_AT_MOST),
        (&["observe", "--execution", "--packed-bytes-at-most=0"], 0),
    ] {
        let with: Value = serde_json::from_slice(&dir.observe(args)).unwrap();
        assert_eq!(
            with.as_object().unwrap().keys().collect::<Vec<_>>(),
            ["identity", "execution", "capabilities"]
        );
        assert_eq!(format!("{}\n", with["identity"]).as_bytes(), &plain[..], "{args:?}");
        let exec = &with["execution"];
        assert_eq!(exec["packed_bytes_needed"], needed);
        assert_eq!(exec["packed_bytes_limit"], limit);
        if cfg!(not(target_os = "macos")) {
            assert_eq!(exec["backend"], "cpu");
            assert_eq!(exec["fallback_reason"], Value::Null);
        }
        if exec["backend"] == "cpu" {
            assert_eq!(exec["cpu_packed"], limit >= needed);
            assert_eq!(exec["packed_bytes"], if limit >= needed { needed } else { 0 });
        } else {
            assert_eq!(exec["backend"], "metal");
            assert_eq!(exec["packed_bytes"], 0);
        }
    }
    for args in [["serve", "--execution"], ["--execution", "qualify"]] {
        let reason = dir.reject_before_bind(Command::new(BIN).args(args).stdin(dir.model()), &config());
        assert!(reason.contains("--execution is only valid for observe"), "{args:?}: {reason}");
    }
}

include!("support/cases.rs");

cases!(
    exact_memory_gguf,
    "qwen35_wire/exact_memory_gguf.rs",
    gguf_control_and_user_defined_tokens_are_emptied,
    gguf_prompt_gives_the_same_table,
);

cases!(
    qwen35_gguf,
    "qwen35_wire/qwen35_gguf.rs",
    #[ignore = "requires NEON_QWEN35_GGUF from the pinned S7 fetch"]
    real_gguf_prompt_gate,
);
