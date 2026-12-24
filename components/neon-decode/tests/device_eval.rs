// SPDX-License-Identifier: Apache-2.0
//! End-to-end integration tests for Engine Design Seat Answer 10:
//! - Device-mode startup (`mode: "device"`, optional `pages` and `gpu_budget_bytes`,
//!   zero inherited `model_fd`, `hello.capabilities.models`, `hello.models == []`).
//! - Dynamic `model.load` (read-only sealed FD, `observe_only`, pin check before
//!   publication, `pin_mismatch` cleanup, `insufficient_memory` refusal carrying
//!   `asked`, `free`, and `loaded_handles` with zero silent eviction, per-model
//!   backend selection).
//! - Dynamic `model.unload` (`force=false` refuses `model_busy` on in-flight calls
//!   or live sessions; `force=true` cancels in-flight calls, drops sessions, frees
//!   memory and pages cleanly).
//! - Multi-handle concurrent residency and explicit `"model"` routing.
//! - `eval.run` in both `top_k` (arbitrary `k` up to `vocab_size`, `score_ids`,
//!   `lse`, `teacher_force_ids`, `tasks`, `prompt_ids_sha256`, verbatim `worker`)
//!   and `full` (`SCM_RIGHTS` binary `logits_f32` FD with exact SHA-256 verification).

#[cfg(feature = "keepsake")]
#[path = "support/fixture.rs"]
#[allow(dead_code)]
mod fixture;

#[cfg(feature = "qwen35")]
#[path = "../crates/neon-decode-qwen35-gguf/tests/support/tiny.rs"]
#[allow(dead_code)]
mod tiny;

use neon_decode::{
    client::Client,
    frame::{self, Frame, EVAL_JSON, LOGITS_F32},
    ids_sha256,
    prompt::Config,
    sha256, transport,
};
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader},
    os::unix::{fs::DirBuilderExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const BIN: &str = env!("CARGO_BIN_EXE_neon-decode");
/// The `execution` object of a model with one exact CPU path (a keepsake).
#[cfg(feature = "keepsake")]
const KEEPSAKE_EXECUTION: &str = r#"{"backend":"cpu","fallback_reason":null}"#;

struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "nd-a10-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        Self(dir)
    }
    fn write_config(&self, name: &str, cfg: &Value) -> PathBuf {
        let p = self.0.join(name);
        fs::write(&p, cfg.to_string()).unwrap();
        p
    }
    fn socket(&self) -> PathBuf {
        self.0.join("s")
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Worker {
    child: Child,
    client: Client,
    socket: PathBuf,
}
impl Worker {
    fn start(cfg_path: &Path, socket: &Path) -> Self {
        Self::start_with(cfg_path, socket, &[])
    }
    fn start_with(cfg_path: &Path, socket: &Path, options: &[&str]) -> Self {
        let mut child = Command::new(BIN)
            .args(options)
            .arg("serve")
            .arg(cfg_path)
            .arg(socket)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut ready = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        assert_eq!(ready.trim(), "ready");
        let client = Client::connect(socket).unwrap();
        Self {
            child,
            client,
            socket: socket.to_path_buf(),
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        if self.client.ask("shutdown", json!({}), None).is_err() {
            let _ = self.child.kill();
        }
        let status = self.child.wait().unwrap();
        if !std::thread::panicking() {
            assert!(status.success());
        }
    }
}

fn raw_ask(
    socket: &Path,
    epoch: &str,
    op: &str,
    id: u64,
    body: Value,
    fd: Option<&fs::File>,
) -> (Frame, Option<fs::File>) {
    let s = UnixStream::connect(socket).unwrap();
    transport::send(&s, &Frame::new(op, id, body).at(epoch), fd).unwrap();
    transport::recv(&s).unwrap().unwrap()
}

#[test]
fn bare_device_mode_boot_hello_list_and_single_eval() {
    // Config validation for mode: device and optional pages/gpu_budget_bytes.
    for bad in [
        json!({"mode": "device", "model_fd": 0}),
        json!({"mode": "device", "pages": 0}),
        json!({"mode": "device", "pins": {"model": "x"}}),
        json!({"mode": "device", "input_encoding": "text_json"}),
        json!({"mode": "bogus"}),
    ] {
        let parsed: std::result::Result<Config, _> = serde_json::from_value(bad);
        if let Ok(cfg) = parsed {
            assert!(cfg.is_device_mode().is_err());
        }
    }
    let ok_dev: Config = serde_json::from_value(json!({"mode": "device"})).unwrap();
    assert!(ok_dev.is_device_mode().unwrap());
    assert!(ok_dev.pages.is_none());
    assert!(ok_dev.gpu_budget_bytes.is_none());

    // Start real worker in mode: device with NO pages, NO gpu_budget_bytes, NO model_fd.
    let dir = Dir::new();
    let cfg_path = dir.write_config("device.json", &json!({"mode": "device"}));
    let w = Worker::start(&cfg_path, &dir.socket());
    let hello = &w.client.hello;
    assert_eq!(hello["mode"], "device");
    assert_eq!(hello["models"], json!([]));
    assert_eq!(
        hello["capabilities"]["models"],
        json!({"dynamic": true, "ops": ["model.load", "model.unload", "model.list"]})
    );
    assert_eq!(hello["capabilities"]["eval"]["op"], "eval.run");
    assert_eq!(hello["capabilities"]["eval"]["top_k_max"], Value::Null);
    assert_eq!(hello["capabilities"]["eval"]["teacher_force_ids"], true);
    assert_eq!(hello["stats"]["gpu_bytes"], 0);
    assert!(hello["stats"]["gpu_budget_bytes"].as_u64().unwrap() > 0);
    assert_eq!(hello["stats"]["pages_limit"], Value::Null);

    let list = w.client.model_list().unwrap();
    assert_eq!(list["models"], json!([]));

    let (ref_unload, _) = raw_ask(
        &w.socket,
        &w.client.epoch,
        "model.unload",
        10,
        json!({"handle": "missing", "force": false}),
        None,
    );
    assert_eq!(ref_unload.op, "refused");
    assert_eq!(ref_unload.body["code"], "unknown_model");

    let eval_bytes = serde_json::to_vec(&json!({"probes": [], "tasks": []})).unwrap();
    let eval_fd = transport::region(&dir.0, &eval_bytes).unwrap();
    let (ref_eval, _) = raw_ask(
        &w.socket,
        &w.client.epoch,
        "eval.run",
        11,
        json!({"input": frame::region(11, eval_bytes.len() as u64, EVAL_JSON)}),
        Some(&eval_fd),
    );
    assert_eq!(ref_eval.op, "refused");
    assert_eq!(ref_eval.body["code"], "no_model_loaded");
    drop(w);

    // Single-model Reference startup with optional pages omitted, plus eval.run
    // in BOTH top_k (k == vocab_size == 26) and full (SCM_RIGHTS FD) modes.
    let sdir = Dir::new();
    let scfg_path = sdir.write_config("single.json", &json!({}));
    let obs = Command::new(BIN)
        .arg("observe")
        .arg(&scfg_path)
        .output()
        .unwrap();
    assert!(obs.status.success(), "{}", String::from_utf8_lossy(&obs.stderr));
    let pins: Value = serde_json::from_slice(&obs.stdout).unwrap();
    // `observe --execution`: the same pins, byte for byte, beside the execution object.
    let with = Command::new(BIN)
        .args(["observe", "--execution"])
        .arg(&scfg_path)
        .output()
        .unwrap();
    assert!(with.status.success(), "{}", String::from_utf8_lossy(&with.stderr));
    let both: Value = serde_json::from_slice(&with.stdout).unwrap();
    assert_eq!(format!("{}\n", both["identity"]).as_bytes(), &obs.stdout[..]);
    assert_eq!(both["execution"].to_string(), r#"{"backend":"ref-stub","fallback_reason":null}"#);
    assert_eq!(both.as_object().unwrap().keys().collect::<Vec<_>>(), ["identity", "execution", "capabilities"]);
    let scfg_path = sdir.write_config("single.json", &json!({"pins": pins}));
    let sw = Worker::start(&scfg_path, &sdir.socket());
    assert_eq!(sw.client.hello["capabilities"]["eval"]["op"], "eval.run");

    let eval_doc = json!({
        "probes": [
            {
                "id": "ref-free",
                "input_encoding": "token_ids",
                "tokens": [1, 2, 3],
                "max_tokens": 3,
                "score_ids": [0, 25]
            },
            {
                "id": "ref-tf",
                "input_encoding": "token_ids",
                "tokens": [1, 2, 3],
                "teacher_force_ids": [5, 6],
                "score_ids": [5, 6]
            }
        ],
        "tasks": [
            {
                "id": "ref-task",
                "input_encoding": "chat_json",
                "messages": [{"role": "user", "content": "hi"}],
                "max_tokens": 4
            }
        ]
    });
    let (topk_resp, topk_fd) = sw
        .client
        .eval_run(
            json!({"logits": {"mode": "top_k", "top_k": 26, "score_ids": [7], "dtype": "f32", "stage": "pre_sample"}}),
            &eval_doc,
        )
        .unwrap();
    assert!(topk_fd.is_none());
    assert_eq!(topk_resp["worker"], sw.client.hello["worker"]);
    assert_eq!(topk_resp["probes"][0]["prompt_ids_sha256"], ids_sha256(&[1, 2, 3]));
    assert_eq!(
        topk_resp["probes"][0]["logits"][0]["top_k"].as_array().unwrap().len(),
        26
    );
    assert_eq!(topk_resp["probes"][1]["teacher_forced"], true);
    assert_eq!(topk_resp["probes"][1]["token_ids"], json!([5, 6]));
    assert_eq!(topk_resp["tasks"][0]["token_ids"].as_array().unwrap().len(), 4);
    assert_eq!(
        topk_resp["tasks"][0]["prompt_ids_sha256"].as_str().unwrap().len(),
        64
    );

    let (full_resp, full_fd) = sw
        .client
        .eval_run(
            json!({"logits": {"mode": "full", "dtype": "f32", "stage": "pre_sample"}}),
            &eval_doc,
        )
        .unwrap();
    let full_bytes = full_fd.unwrap();
    assert_eq!(full_bytes.len(), (3 + 2) * 26 * 4);
    assert_eq!(full_resp["output"]["encoding"], LOGITS_F32);
    assert_eq!(full_resp["logits_sha256"], sha256(&full_bytes));
    assert_eq!(full_resp["worker"], sw.client.hello["worker"]);
    let p0_end = 3 * 26 * 4;
    assert_eq!(full_resp["probes"][0]["logits"]["offset_rows"], 0);
    assert_eq!(full_resp["probes"][0]["logits"]["rows"], 3);
    assert_eq!(full_resp["probes"][0]["logits"]["vocab_size"], 26);
    assert_eq!(full_resp["probes"][0]["logits"]["sha256"], sha256(&full_bytes[..p0_end]));
    assert_eq!(full_resp["probes"][1]["logits"]["offset_rows"], 3);
    assert_eq!(full_resp["probes"][1]["logits"]["rows"], 2);
    assert_eq!(full_resp["probes"][1]["logits"]["sha256"], sha256(&full_bytes[p0_end..]));
}

#[cfg(feature = "keepsake")]
#[test]
fn keepsake_device_lifecycle_pins_memory_and_multi_handle() {
    let moon_bytes = fixture::moon();
    let eos_bytes = fixture::constant(2);
    let tight_budget = (moon_bytes.len() as u64) + 512 * 1024; // fits 1 keepsake, not 2

    let dir = Dir::new();
    let cfg_path = dir.write_config(
        "device_tight.json",
        &json!({"mode": "device", "gpu_budget_bytes": tight_budget}),
    );
    let w = Worker::start(&cfg_path, &dir.socket());
    assert_eq!(w.client.hello["stats"]["gpu_budget_bytes"], tight_budget);

    // Observe pins over the wire with observe_only: true (never retains weights).
    let obs_moon = w
        .client
        .model_load(
            json!({"input_encoding": "text_json", "observe_only": true}),
            &moon_bytes,
        )
        .unwrap();
    assert_eq!(obs_moon["observe_only"], true);
    let moon_pins = obs_moon["identity"].clone();
    assert_eq!(moon_pins["backend"], "cpu");
    // A keepsake has no packed form: the short execution object, no packed keys.
    assert_eq!(obs_moon["execution"].to_string(), KEEPSAKE_EXECUTION);
    let obs_eos = w
        .client
        .model_load(
            json!({"input_encoding": "text_json", "observe_only": true}),
            &eos_bytes,
        )
        .unwrap();
    let eos_pins = obs_eos["identity"].clone();
    assert_eq!(w.client.model_list().unwrap()["models"], json!([]));

    // Pin mismatch must refuse with pin_mismatch and free everything cleanly.
    let mut bad_pins = moon_pins.clone();
    bad_pins["model"] = json!(format!("blake3:{}", "0".repeat(64)));
    let ro_moon = transport::readonly_region(&dir.0, &moon_bytes).unwrap();
    let (pin_refusal, _) = raw_ask(
        &w.socket,
        &w.client.epoch,
        "model.load",
        20,
        json!({"handle": "bad", "input_encoding": "text_json", "backend": "auto", "pins": bad_pins}),
        Some(&ro_moon),
    );
    assert_eq!(pin_refusal.op, "refused");
    assert_eq!(pin_refusal.body["code"], "pin_mismatch");
    assert_eq!(w.client.model_list().unwrap()["models"], json!([]));
    assert_eq!(w.client.ask("stats", json!({}), None).unwrap().0["gpu_bytes"], 0);

    // Writable regular file must be rejected as invalid_input.
    let rw_path = dir.0.join("rw.gguf");
    fs::write(&rw_path, &moon_bytes).unwrap();
    let rw_file = fs::File::options().read(true).write(true).open(&rw_path).unwrap();
    let (rw_refusal, _) = raw_ask(
        &w.socket,
        &w.client.epoch,
        "model.load",
        21,
        json!({"handle": "rw", "input_encoding": "text_json", "pins": moon_pins}),
        Some(&rw_file),
    );
    assert_eq!(rw_refusal.op, "refused");
    assert_eq!(rw_refusal.body["code"], "invalid_input");

    // Unsupported backend refusal (cuda and metal on keepsake), each with its reason.
    // A build without Metal refuses `metal` before the file is read, so it
    // cannot know the file is a keepsake; a build with Metal names the keepsake.
    let metal_detail = if cfg!(target_os = "macos") {
        neon_decode::execution::KEEPSAKE_CPU_ONLY
    } else {
        neon_decode::execution::METAL_NOT_COMPILED
    };
    for (bad_backend, detail) in [
        ("cuda", neon_decode::execution::CUDA_UNSUPPORTED),
        ("metal", metal_detail),
    ] {
        let ro = transport::readonly_region(&dir.0, &moon_bytes).unwrap();
        let (r, _) = raw_ask(
            &w.socket,
            &w.client.epoch,
            "model.load",
            22,
            json!({"handle": "bad-be", "input_encoding": "text_json", "backend": bad_backend, "pins": moon_pins}),
            Some(&ro),
        );
        assert_eq!(r.op, "refused");
        assert_eq!(r.body, json!({"code": "unsupported_backend", "message": "unsupported_backend", "detail": detail}));
    }

    // Successful load of "moon".
    let loaded = w
        .client
        .model_load(
            json!({"handle": "moon", "input_encoding": "text_json", "backend": "auto", "pins": moon_pins}),
            &moon_bytes,
        )
        .unwrap();
    assert_eq!(loaded["handle"], "moon");
    assert_eq!(loaded["identity"]["backend"], "cpu");
    assert_eq!(loaded["execution"].to_string(), KEEPSAKE_EXECUTION);
    assert_eq!(loaded["input_encodings"], json!(["text_json"]));
    assert_eq!(loaded["gpu_bytes"], moon_bytes.len() as u64);

    // Second model exceeds tight_budget -> insufficient_memory with exact asked/free/loaded_handles
    // and ZERO silent eviction of "moon".
    let ro_eos = transport::readonly_region(&dir.0, &eos_bytes).unwrap();
    let (oom, _) = raw_ask(
        &w.socket,
        &w.client.epoch,
        "model.load",
        23,
        json!({"handle": "eos", "input_encoding": "text_json", "pins": eos_pins}),
        Some(&ro_eos),
    );
    assert_eq!(oom.op, "refused");
    assert_eq!(oom.body["code"], "insufficient_memory");
    assert_eq!(oom.body["asked"], eos_bytes.len() as u64);
    assert_eq!(oom.body["free"], tight_budget - (moon_bytes.len() as u64));
    assert_eq!(oom.body["budget"], tight_budget);
    assert_eq!(oom.body["used"], moon_bytes.len() as u64);
    assert_eq!(
        oom.body["loaded_handles"],
        json!([{"handle": "moon", "gpu_bytes": moon_bytes.len() as u64, "cache_pages": 0}])
    );

    // Verify "moon" is STILL resident and serves generate cleanly.
    let list = w.client.model_list().unwrap();
    assert_eq!(list["models"].as_array().unwrap().len(), 1);
    assert_eq!(list["models"][0]["handle"], "moon");
    assert_eq!(list["models"][0]["execution"].to_string(), KEEPSAKE_EXECUTION);
    let gen = w
        .client
        .generate_for(
            None,
            "text_json",
            &json!({"text": "moon"}),
            json!({"temperature": 0, "max_tokens": 32, "return_token_ids": true}),
            None,
            false,
            |_| (),
        )
        .unwrap();
    assert_eq!(gen["message"]["content"], " over water.\n月夜猫。\n");
    assert_eq!(gen["model"], "moon");

    // Unload "moon", confirm budget freed, then load "eos".
    let unloaded = w.client.model_unload("moon", false).unwrap();
    assert_eq!(unloaded["handle"], "moon");
    assert_eq!(unloaded["unloaded"], true);
    assert_eq!(unloaded["stats"]["gpu_bytes"], 0);
    assert_eq!(w.client.model_list().unwrap()["models"], json!([]));
    let loaded_eos = w
        .client
        .model_load(
            json!({"handle": "eos", "input_encoding": "text_json", "pins": eos_pins}),
            &eos_bytes,
        )
        .unwrap();
    assert_eq!(loaded_eos["handle"], "eos");
    drop(w);

    // Multi-handle concurrent residency (default device memory, no budget cap).
    let mdir = Dir::new();
    let mcfg = mdir.write_config("device_open.json", &json!({"mode": "device"}));
    let mw = Worker::start(&mcfg, &mdir.socket());
    mw.client
        .model_load(
            json!({"handle": "moon", "input_encoding": "text_json", "pins": moon_pins}),
            &moon_bytes,
        )
        .unwrap();
    mw.client
        .model_load(
            json!({"handle": "eos", "input_encoding": "text_json", "pins": eos_pins}),
            &eos_bytes,
        )
        .unwrap();
    let mlist = mw.client.model_list().unwrap();
    assert_eq!(mlist["models"].as_array().unwrap().len(), 2);
    assert_eq!(mlist["models"][0]["handle"], "eos");
    assert_eq!(mlist["models"][1]["handle"], "moon");

    // Omitting "model" when >= 2 handles are loaded must fail with model_required.
    let err = mw
        .client
        .generate_for(
            None,
            "text_json",
            &json!({"text": "moon"}),
            json!({"max_tokens": 4}),
            None,
            false,
            |_| (),
        )
        .unwrap_err();
    assert!(err.contains("model_required"), "{err}");

    // Explicit routing selects each handle cleanly.
    let r_moon = mw
        .client
        .generate_for(
            Some("moon"),
            "text_json",
            &json!({"text": "moon"}),
            json!({"max_tokens": 32, "return_token_ids": true}),
            None,
            false,
            |_| (),
        )
        .unwrap();
    assert_eq!(r_moon["message"]["content"], " over water.\n月夜猫。\n");
    let r_eos = mw
        .client
        .generate_for(
            Some("eos"),
            "text_json",
            &json!({"text": ""}),
            json!({"max_tokens": 4, "return_token_ids": true}),
            None,
            false,
            |_| (),
        )
        .unwrap();
    assert_eq!(r_eos["token_ids"], json!([2]));
    assert_eq!(r_eos["finish_reason"], "stop");
}

#[cfg(feature = "keepsake")]
#[test]
fn keepsake_eval_run_topk_teacher_force_full_vocab_and_full_fd() {
    let moon_bytes = fixture::moon();
    let dir = Dir::new();
    let cfg_path = dir.write_config("device.json", &json!({"mode": "device"}));
    let w = Worker::start(&cfg_path, &dir.socket());

    let obs = w
        .client
        .model_load(
            json!({"input_encoding": "text_json", "observe_only": true}),
            &moon_bytes,
        )
        .unwrap();
    let loaded = w
        .client
        .model_load(
            json!({"handle": "moon", "input_encoding": "text_json", "pins": obs["identity"]}),
            &moon_bytes,
        )
        .unwrap();

    let moon_prompt: Vec<u32> = vec![1, 336, 338, 338, 337];
    let eval_doc = json!({
        "probes": [
            {
                "id": "moon-free",
                "input_encoding": "text_json",
                "text": "moon",
                "max_tokens": 4,
                "temperature": 0.0,
                "seed": 0,
                "score_ids": [2, 259, 338]
            },
            {
                "id": "moon-tf",
                "input_encoding": "token_ids",
                "tokens": moon_prompt,
                "teacher_force_ids": [259, 338, 345],
                "score_ids": [259, 338, 345]
            }
        ],
        "tasks": [
            {
                "id": "moon-task",
                "input_encoding": "text_json",
                "text": "moon",
                "max_tokens": 32,
                "temperature": 0.0,
                "seed": 0
            }
        ]
    });

    // 1. Default top_k + score_ids + lse + teacher_force_ids + task.
    let (topk_resp, topk_fd) = w
        .client
        .eval_run(
            json!({
                "model": "moon",
                "logits": {"mode": "top_k", "top_k": 16, "score_ids": [0, 1], "dtype": "f32", "stage": "pre_sample"}
            }),
            &eval_doc,
        )
        .unwrap();
    assert!(topk_fd.is_none());
    assert_eq!(topk_resp["worker"], loaded["worker"]);
    assert_eq!(topk_resp["probes"][0]["prompt_ids_sha256"], ids_sha256(&moon_prompt));
    assert_eq!(topk_resp["probes"][1]["prompt_ids_sha256"], ids_sha256(&moon_prompt));
    assert_eq!(topk_resp["tasks"][0]["prompt_ids_sha256"], ids_sha256(&moon_prompt));
    assert_eq!(topk_resp["probes"][0]["token_ids"], json!([259, 338, 345, 328]));
    assert_eq!(topk_resp["probes"][1]["teacher_forced"], true);
    assert_eq!(topk_resp["probes"][1]["token_ids"], json!([259, 338, 345]));
    assert_eq!(topk_resp["probes"][1]["finish_reason"], "teacher_forced");
    assert_eq!(topk_resp["tasks"][0]["answer"], " over water.\n月夜猫。\n");
    assert_eq!(topk_resp["tasks"][0]["finish_reason"], "stop");

    // Verify free-gen pos 0..3 matches teacher-forced pos 0..3 identically.
    for pos in 0..3 {
        assert_eq!(
            topk_resp["probes"][0]["logits"][pos]["top_k"],
            topk_resp["probes"][1]["logits"][pos]["top_k"]
        );
        assert_eq!(
            topk_resp["probes"][0]["logits"][pos]["lse"],
            topk_resp["probes"][1]["logits"][pos]["lse"]
        );
    }

    // 2. top_k == vocab_size (360) in JSON: proves no fixed upper cap on top_k.
    let (all_resp, _) = w
        .client
        .eval_run(
            json!({
                "model": "moon",
                "logits": {"mode": "top_k", "top_k": 360, "dtype": "f32", "stage": "pre_sample"}
            }),
            &eval_doc,
        )
        .unwrap();
    let row0_all = all_resp["probes"][0]["logits"][0]["top_k"].as_array().unwrap();
    assert_eq!(row0_all.len(), 360);

    // 3. full mode via SCM_RIGHTS binary FD + exact f32 & SHA-256 verification.
    let (full_resp, full_fd) = w
        .client
        .eval_run(
            json!({
                "model": "moon",
                "logits": {"mode": "full", "dtype": "f32", "stage": "pre_sample"}
            }),
            &eval_doc,
        )
        .unwrap();
    let full_bytes = full_fd.unwrap();
    assert_eq!(full_bytes.len(), (4 + 3) * 360 * 4);
    assert_eq!(full_resp["logits_sha256"], sha256(&full_bytes));
    assert_eq!(full_resp["worker"], loaded["worker"]);
    let p0_bytes = 4 * 360 * 4;
    assert_eq!(full_resp["probes"][0]["logits"]["offset_rows"], 0);
    assert_eq!(full_resp["probes"][0]["logits"]["rows"], 4);
    assert_eq!(full_resp["probes"][0]["logits"]["vocab_size"], 360);
    assert_eq!(full_resp["probes"][0]["logits"]["sha256"], sha256(&full_bytes[..p0_bytes]));
    assert_eq!(full_resp["probes"][1]["logits"]["offset_rows"], 4);
    assert_eq!(full_resp["probes"][1]["logits"]["rows"], 3);
    assert_eq!(full_resp["probes"][1]["logits"]["sha256"], sha256(&full_bytes[p0_bytes..]));

    // Cross-check every f32 in row 0 from full FD against JSON top_k == 360.
    let mut row0_f32 = Vec::with_capacity(360);
    for i in 0..360 {
        let off = i * 4;
        row0_f32.push(f32::from_le_bytes(
            full_bytes[off..off + 4].try_into().unwrap(),
        ));
    }
    for pair in row0_all {
        let tid = pair[0].as_u64().unwrap() as usize;
        let val = pair[1].as_f64().unwrap() as f32;
        assert_eq!(row0_f32[tid], val);
    }
}

#[cfg(feature = "keepsake")]
#[test]
fn keepsake_unload_force_false_busy_vs_force_true_cancel() {
    let moon_bytes = fixture::moon();
    let dir = Dir::new();
    let cfg_path = dir.write_config("device.json", &json!({"mode": "device"}));
    let w = Worker::start(&cfg_path, &dir.socket());

    let obs = w
        .client
        .model_load(
            json!({"input_encoding": "text_json", "observe_only": true}),
            &moon_bytes,
        )
        .unwrap();
    w.client
        .model_load(
            json!({"handle": "moon", "input_encoding": "text_json", "pins": obs["identity"]}),
            &moon_bytes,
        )
        .unwrap();

    // Queue a long multi-probe eval.run so it stays in-flight while we test unload.
    let probes: Vec<Value> = (0..600)
        .map(|i| {
            json!({
                "id": format!("p-{i}"),
                "input_encoding": "text_json",
                "text": "moon",
                "max_tokens": 24
            })
        })
        .collect();
    let eval_bytes = serde_json::to_vec(&json!({"probes": probes})).unwrap();
    let eval_fd = transport::region(&dir.0, &eval_bytes).unwrap();
    let eval_stream = UnixStream::connect(&w.socket).unwrap();
    transport::send(
        &eval_stream,
        &Frame::new(
            "eval.run",
            99,
            json!({
                "model": "moon",
                "input": frame::region(99, eval_bytes.len() as u64, EVAL_JSON),
                "logits": {"mode": "top_k", "top_k": 4}
            }),
        )
        .at(&w.client.epoch),
        Some(&eval_fd),
    )
    .unwrap();

    // Wait for accepted + admitted so the handle is guaranteed active in-flight.
    let (f0, _) = transport::recv(&eval_stream).unwrap().unwrap();
    assert_eq!(f0.op, "accepted");
    let (f1, _) = transport::recv(&eval_stream).unwrap().unwrap();
    assert_eq!(f1.op, "admitted");

    // force=false must refuse model_busy without unloading.
    let (busy, _) = raw_ask(
        &w.socket,
        &w.client.epoch,
        "model.unload",
        100,
        json!({"handle": "moon", "force": false}),
        None,
    );
    assert_eq!(busy.op, "refused");
    assert_eq!(busy.body["code"], "model_busy");
    assert!(busy.body["in_flight"].as_u64().unwrap() >= 1);

    // force=true must cancel the in-flight call, release buffers, and unload cleanly.
    let forced = w.client.model_unload("moon", true).unwrap();
    assert_eq!(forced["handle"], "moon");
    assert_eq!(forced["unloaded"], true);
    assert_eq!(forced["forced"], true);
    assert_eq!(forced["stats"]["gpu_bytes"], 0);
    assert_eq!(forced["stats"]["cache_pages"], 0);

    // The in-flight eval.run must terminate with released/cancelled.
    let (term, _) = transport::recv(&eval_stream).unwrap().unwrap();
    assert_eq!(term.op, "released");
    assert_eq!(term.body["outcome"], "cancelled");
    assert_eq!(w.client.model_list().unwrap()["models"], json!([]));
}

#[cfg(all(feature = "keepsake", feature = "qwen35"))]
#[test]
fn qwen35_and_keepsake_co_residency_and_chat_eval_and_session_unload() {
    let moon_bytes = fixture::moon();
    let qwen_bytes = tiny::tiny();
    let dir = Dir::new();
    let cfg_path = dir.write_config("device.json", &json!({"mode": "device"}));
    let w = Worker::start(&cfg_path, &dir.socket());

    let obs_moon = w
        .client
        .model_load(
            json!({"input_encoding": "text_json", "observe_only": true}),
            &moon_bytes,
        )
        .unwrap();
    let obs_qwen = w
        .client
        .model_load(
            json!({"input_encoding": "chat_json", "backend": "cpu", "observe_only": true}),
            &qwen_bytes,
        )
        .unwrap();
    assert_eq!(obs_qwen["identity"]["backend"], "cpu");

    w.client
        .model_load(
            json!({"handle": "keepsake-31m-sim", "input_encoding": "text_json", "pins": obs_moon["identity"]}),
            &moon_bytes,
        )
        .unwrap();
    let loaded_qwen = w
        .client
        .model_load(
            json!({"handle": "qwen35-tiny", "input_encoding": "chat_json", "backend": "cpu", "pins": obs_qwen["identity"]}),
            &qwen_bytes,
        )
        .unwrap();
    assert_eq!(loaded_qwen["identity"]["backend"], "cpu");

    let list = w.client.model_list().unwrap();
    assert_eq!(list["models"].as_array().unwrap().len(), 2);

    // eval.run on qwen35 handle with chat_json + token_ids teacher_force_ids + full FD.
    let eval_doc = json!({
        "probes": [
            {
                "id": "q-chat",
                "input_encoding": "chat_json",
                "messages": [{"role": "user", "content": "hi"}],
                "max_tokens": 2,
                "score_ids": [0, 1]
            },
            {
                "id": "q-tf",
                "input_encoding": "token_ids",
                "tokens": [tiny::IM_START_ID, tiny::byte_id(b'a')],
                "teacher_force_ids": [tiny::byte_id(b'b'), tiny::byte_id(b'c')]
            }
        ],
        "tasks": [
            {
                "id": "q-task",
                "input_encoding": "chat_json",
                "messages": [{"role": "user", "content": "hi"}],
                "max_tokens": 2
            }
        ]
    });
    let (resp_all, _) = w
        .client
        .eval_run(
            json!({"model": "qwen35-tiny", "logits": {"mode": "top_k", "top_k": tiny::VOCAB}}),
            &eval_doc,
        )
        .unwrap();
    assert_eq!(resp_all["worker"], loaded_qwen["worker"]);
    assert_eq!(
        resp_all["probes"][0]["logits"][0]["top_k"].as_array().unwrap().len(),
        tiny::VOCAB
    );
    let (resp_full, full_fd) = w
        .client
        .eval_run(
            json!({"model": "qwen35-tiny", "logits": {"mode": "full"}}),
            &eval_doc,
        )
        .unwrap();
    let full_bytes = full_fd.unwrap();
    let p0_rows = resp_full["probes"][0]["token_ids"].as_array().unwrap().len();
    assert!((1..=2).contains(&p0_rows));
    assert_eq!(resp_full["probes"][0]["logits"]["offset_rows"], 0);
    assert_eq!(resp_full["probes"][0]["logits"]["rows"], p0_rows);
    assert_eq!(resp_full["probes"][1]["logits"]["offset_rows"], p0_rows);
    assert_eq!(resp_full["probes"][1]["logits"]["rows"], 2);
    assert_eq!(full_bytes.len(), (p0_rows + 2) * tiny::VOCAB * 4);
    assert_eq!(resp_full["logits_sha256"], sha256(&full_bytes));

    // Live session blocks force=false unload, cleared by force=true.
    let binding = "cd".repeat(32);
    let (sess, _) = w
        .client
        .ask(
            "session.create",
            json!({"model": "qwen35-tiny", "binding": binding, "op_id": 1}),
            None,
        )
        .unwrap();
    assert!(sess["handle"].as_str().unwrap().len() == 32);

    let (busy, _) = raw_ask(
        &w.socket,
        &w.client.epoch,
        "model.unload",
        200,
        json!({"handle": "qwen35-tiny", "force": false}),
        None,
    );
    assert_eq!(busy.op, "refused");
    assert_eq!(busy.body["code"], "model_busy");
    assert_eq!(busy.body["sessions"], 1);

    let forced = w.client.model_unload("qwen35-tiny", true).unwrap();
    assert_eq!(forced["unloaded"], true);
    assert_eq!(forced["dropped_sessions"], 1);
    assert_eq!(w.client.model_list().unwrap()["models"].as_array().unwrap().len(), 1);
}

#[cfg(feature = "qwen35")]
fn build_utf8_split_qwen35_gguf(target_ids: &[u32]) -> Vec<u8> {
    use neon_decode_qwen35_gguf::{forward, CpuCache, Model};
    let n = target_ids.len();
    assert!(n > 0 && n <= tiny::EMBD);
    let mut data = tiny::tiny();
    let model = Model::parse(&data).unwrap();
    let head = &model.tensors["output.weight"];
    assert_eq!(head.kind, 0);
    // Probe exact final-norm hidden states h[0..n] by setting output.weight rows 0..EMBD = I.
    data[head.offset..head.offset + head.len].fill(0);
    for d in 0..tiny::EMBD {
        let idx = head.offset + (d * tiny::EMBD + d) * 4;
        data[idx..idx + 4].copy_from_slice(&1.0f32.to_le_bytes());
    }
    let mut prompt = vec![tiny::IM_START_ID];
    prompt.extend(tiny::byte_ids(b"user\nhi"));
    prompt.extend([tiny::IM_END_ID, tiny::byte_id(b'\n'), tiny::IM_START_ID]);
    prompt.extend(tiny::byte_ids(b"assistant\n"));

    let mut cache = CpuCache::default();
    let mut hs: Vec<Vec<f64>> = Vec::with_capacity(n);
    let l0 = forward(&model, &data, &mut cache, &prompt).unwrap();
    hs.push(l0[..tiny::EMBD].iter().map(|&x| f64::from(x)).collect());
    for &tid in &target_ids[..n - 1] {
        let lt = forward(&model, &data, &mut cache, &[tid]).unwrap();
        hs.push(lt[..tiny::EMBD].iter().map(|&x| f64::from(x)).collect());
    }

    // Solve G * C = I where G[i][j] = dot(h[i], h[j]) via Gauss-Jordan in f64.
    let mut aug = vec![vec![0.0f64; 2 * n]; n];
    for i in 0..n {
        for j in 0..n {
            aug[i][j] = hs[i].iter().zip(&hs[j]).map(|(a, b)| a * b).sum();
        }
        aug[i][n + i] = 1.0;
    }
    for col in 0..n {
        let mut piv = col;
        for row in (col + 1)..n {
            if aug[row][col].abs() > aug[piv][col].abs() {
                piv = row;
            }
        }
        aug.swap(col, piv);
        let d = aug[col][col];
        assert!(d.abs() > 1e-9, "singular hidden-state Gram matrix");
        for cell in &mut aug[col] {
            *cell /= d;
        }
        for row in 0..n {
            if row == col {
                continue;
            }
            let f = aug[row][col];
            for k in 0..(2 * n) {
                aug[row][k] -= f * aug[col][k];
            }
        }
    }

    // Write dual vectors scaled by 10.0 into each target token's output row.
    data[head.offset..head.offset + head.len].fill(0);
    for (k, &tid) in target_ids.iter().enumerate() {
        let row_off = head.offset + (tid as usize) * tiny::EMBD * 4;
        for d in 0..tiny::EMBD {
            let mut w = 0.0f64;
            for j in 0..n {
                w += aug[k][n + j] * hs[j][d];
            }
            let val = (w * 10.0) as f32;
            data[row_off + d * 4..row_off + d * 4 + 4].copy_from_slice(&val.to_le_bytes());
        }
    }
    data
}

#[cfg(feature = "qwen35")]
#[test]
fn device_chat_json_streamed_final_message_and_utf8_split() {
    let dir = Dir::new();
    let cfg_path = dir.write_config("device.json", &json!({"mode": "device"}));
    let w = Worker::start(&cfg_path, &dir.socket());

    // 1. Default tiny() random-weight model: streamed final MUST carry message matching joined tokens and stream=false.
    let qwen_bytes = tiny::tiny();
    let obs_q = w
        .client
        .model_load(
            json!({"input_encoding": "chat_json", "backend": "cpu", "observe_only": true}),
            &qwen_bytes,
        )
        .unwrap();
    w.client
        .model_load(
            json!({"handle": "qwen35-tiny", "input_encoding": "chat_json", "backend": "cpu", "pins": obs_q["identity"]}),
            &qwen_bytes,
        )
        .unwrap();
    let chat = json!({"messages": [{"role": "user", "content": "hi"}]});
    let params = json!({"max_tokens": 6, "temperature": 0.0, "return_token_ids": true});
    let mut joined_tiny = String::new();
    let mut frames_tiny = 0usize;
    let tiny_streamed = w
        .client
        .generate_for(Some("qwen35-tiny"), "chat_json", &chat, params.clone(), None, true, |f| {
            if f.op == "token" {
                frames_tiny += 1;
                joined_tiny.push_str(f.body["text"].as_str().unwrap());
            }
        })
        .unwrap();
    let tiny_whole = w
        .client
        .generate_for(Some("qwen35-tiny"), "chat_json", &chat, params, None, false, |_| ())
        .unwrap();
    assert_eq!(frames_tiny, 4);
    assert_eq!(tiny_streamed["token_ids"], json!([221, 96, 83, 209, 36, 169]));
    assert_eq!(tiny_streamed["message"], json!({"role": "assistant", "content": "\u{FFFD}\\O\u{FFFD} \u{FFFD}"}));
    assert_eq!(tiny_streamed["message"]["content"], joined_tiny);
    assert_eq!(tiny_streamed["message"], tiny_whole["message"]);

    // 2. Real 3-byte UTF-8 character "月" ([0xE6, 0x9C, 0x88]) split across 3 separate byte-level tokens + '\n' + EOS.
    let target = [
        tiny::byte_id(0xE6),
        tiny::byte_id(0x9C),
        tiny::byte_id(0x88),
        tiny::byte_id(b'\n'),
        tiny::EOS_ID,
    ];
    let split_bytes = build_utf8_split_qwen35_gguf(&target);
    let obs_s = w
        .client
        .model_load(
            json!({"input_encoding": "chat_json", "backend": "cpu", "observe_only": true}),
            &split_bytes,
        )
        .unwrap();
    w.client
        .model_load(
            json!({"handle": "qwen35-utf8-split", "input_encoding": "chat_json", "backend": "cpu", "pins": obs_s["identity"]}),
            &split_bytes,
        )
        .unwrap();
    let mut split_pieces: Vec<String> = Vec::new();
    let split_params = json!({"max_tokens": 8, "temperature": 0.0, "return_token_ids": true});
    let split_streamed = w
        .client
        .generate_for(
            Some("qwen35-utf8-split"),
            "chat_json",
            &chat,
            split_params.clone(),
            None,
            true,
            |f| {
                if f.op == "token" {
                    split_pieces.push(f.body["text"].as_str().unwrap().to_owned());
                }
            },
        )
        .unwrap();
    let split_whole = w
        .client
        .generate_for(
            Some("qwen35-utf8-split"),
            "chat_json",
            &chat,
            split_params,
            None,
            false,
            |_| (),
        )
        .unwrap();
    assert_eq!(split_streamed["token_ids"], json!(target));
    assert_eq!(split_streamed["finish_reason"], "stop");
    assert_eq!(split_pieces, vec!["月".to_owned(), "\n".to_owned()]);
    assert!(!split_pieces.concat().contains('\u{FFFD}'));
    assert_eq!(split_streamed["message"], json!({"role": "assistant", "content": "月\n"}));
    assert_eq!(split_streamed["message"], split_whole["message"]);
}

#[cfg(feature = "qwen35")]
#[test]
fn packed_bytes_at_most_cli_option_and_unchanged_wire() {
    // 1. Config JSON validation: default 64 MiB, 0 allowed, negative/string rejected.
    let def_cfg: Config = serde_json::from_value(json!({"mode": "device"})).unwrap();
    assert_eq!(
        def_cfg.packed_bytes_at_most().unwrap(),
        neon_decode::prompt::DEFAULT_PACKED_BYTES_AT_MOST
    );
    assert_eq!(def_cfg.packed_bytes_at_most().unwrap(), 67_108_864);
    let zero_cfg: Config =
        serde_json::from_value(json!({"mode": "device", "packed_bytes_at_most": 0})).unwrap();
    assert!(zero_cfg.is_device_mode().unwrap());
    assert_eq!(zero_cfg.packed_bytes_at_most().unwrap(), 0);
    assert!(serde_json::from_value::<Config>(json!({"mode": "device", "packed_bytes_at_most": -1})).is_err());
    assert!(serde_json::from_value::<Config>(json!({"mode": "device", "packed_bytes_at_most": "64M"})).is_err());

    // 2. Invalid CLI flags fail cleanly BEFORE binding the socket.
    let dir = Dir::new();
    let cfg_path = dir.write_config("device.json", &json!({"mode": "device"}));
    let bad_sock = dir.0.join("never-bound.sock");
    for bad_args in [
        vec!["--packed-bytes-at-most=-1", "serve"],
        vec!["--packed-bytes-at-most=abc", "serve"],
        vec!["--packed-bytes-at-most", "serve"],
        vec!["--unknown-flag", "serve"],
    ] {
        let out = Command::new(BIN)
            .args(&bad_args)
            .arg(&cfg_path)
            .arg(&bad_sock)
            .output()
            .unwrap();
        assert!(!out.status.success(), "expected failure for {bad_args:?}");
        assert!(!bad_sock.exists(), "socket must not bind on invalid CLI args");
    }

    // 3. Compare default (64 MiB, packs tiny) vs --packed-bytes-at-most 0 (unpacked)
    //    vs --packed-bytes-at-most=1048576 (1 MiB < tiny's ~7 MiB -> unpacked).
    let tiny_bytes = tiny::tiny();
    let chat = json!({"messages": [{"role": "user", "content": "hi"}]});
    let gen_params = json!({"max_tokens": 8, "temperature": 0.0, "return_token_ids": true});
    let eval_payload = json!({
        "probes": [{
            "id": "p0",
            "input_encoding": "token_ids",
            "tokens": [1, 10, 20, 30, 40],
            "teacher_force_ids": [50, 51, 52, 53]
        }],
        "tasks": []
    });

    let mut results = Vec::new();
    for (idx, extra) in [
        vec![],
        vec!["--packed-bytes-at-most", "0"],
        vec!["--packed-bytes-at-most=1048576"],
    ]
    .into_iter()
    .enumerate()
    {
        let sock = dir.0.join(format!("pack-{idx}.sock"));
        let mut child = Command::new(BIN)
            .args(&extra)
            .arg("serve")
            .arg(&cfg_path)
            .arg(&sock)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut ready = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        assert_eq!(ready.trim(), "ready");
        let client = Client::connect(&sock).unwrap();

        // Wire lock check: NO packed_bytes field added to hello or stats.
        let hello_keys: Vec<&str> = client.hello["stats"]
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert!(!hello_keys.contains(&"packed_bytes"), "wire must stay locked");

        let obs = client
            .model_load(
                json!({"input_encoding": "chat_json", "backend": "cpu", "observe_only": true}),
                &tiny_bytes,
            )
            .unwrap();
        let loaded = client
            .model_load(
                json!({"handle": "q", "input_encoding": "chat_json", "backend": "cpu", "pins": obs["identity"]}),
                &tiny_bytes,
            )
            .unwrap();
        assert_eq!(loaded["gpu_bytes"], json!(tiny_bytes.len() as u64));
        assert!(loaded.get("packed_bytes").is_none());

        let gen = client
            .generate_for(Some("q"), "chat_json", &chat, gen_params.clone(), None, true, |_| ())
            .unwrap();
        let (ev, full_bytes) = client
            .eval_run(json!({"model": "q", "logits": {"mode": "full"}}), &eval_payload)
            .unwrap();
        assert!(full_bytes.is_some());
        let stats = client.ask("stats", json!({}), None).unwrap().0;
        assert_eq!(stats["gpu_bytes"], json!(tiny_bytes.len() as u64));
        assert!(stats.get("packed_bytes").is_none());

        client.ask("shutdown", json!({}), None).unwrap();
        assert!(child.wait().unwrap().success());

        results.push((
            obs["identity"].clone(),
            gen["token_ids"].clone(),
            gen["top_two_gaps"].clone(),
            gen["message"].clone(),
            ev["logits_sha256"].clone(),
        ));
    }
    assert_eq!(results[0], results[1], "default vs --packed-bytes-at-most 0 must match bit-for-bit");
    assert_eq!(results[0], results[2], "default vs --packed-bytes-at-most=1048576 must match bit-for-bit");
}

#[cfg(feature = "qwen35")]
fn without_epoch(identity: &Value) -> Value {
    let mut identity = identity.clone();
    identity.as_object_mut().unwrap().remove("backend_epoch");
    identity
}

/// `execution` of a Qwen3.5 model loaded with `backend`. `limit` is the
/// worker's packing limit, `unpacked` whether the model is above it.
#[cfg(feature = "qwen35")]
fn check_qwen_execution(execution: &Value, backend: &str, unpacked: bool, needed: usize, limit: usize) {
    let keys: Vec<&str> = execution.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(execution["packed_bytes_needed"], json!(needed), "{execution}");
    assert_eq!(execution["packed_bytes_limit"], json!(limit), "{execution}");
    // `auto` takes Metal where it is built and its device passes its checks.
    if backend == "auto" && execution["backend"] == "metal" {
        assert!(cfg!(target_os = "macos"), "{execution}");
        assert_eq!(keys, ["backend", "packed_bytes", "packed_bytes_needed", "packed_bytes_limit",
                          "fallback_reason", "metal_device", "metal_family", "startup_check"]);
        assert_eq!(execution["packed_bytes"], 0);
        assert_eq!(execution["fallback_reason"], Value::Null);
        assert_eq!(execution["startup_check"]["passed"], true);
        return;
    }
    assert_eq!(keys, ["backend", "cpu_packed", "packed_bytes", "packed_bytes_needed",
                      "packed_bytes_limit", "fallback_reason"]);
    assert_eq!(execution["backend"], "cpu", "{execution}");
    if backend == "cpu" || !cfg!(target_os = "macos") {
        // Nothing was attempted, so nothing fell back.
        assert_eq!(execution["fallback_reason"], Value::Null, "{execution}");
    } else {
        // A Mac whose Metal device failed its checks: the reason is named.
        assert!(execution["fallback_reason"].as_str().is_some_and(|r| !r.is_empty()), "{execution}");
    }
    if unpacked {
        assert_eq!(execution["cpu_packed"], false, "{execution}");
        assert_eq!(execution["packed_bytes"], 0, "{execution}");
        assert!(needed > limit, "{execution}");
    } else {
        assert_eq!(execution["cpu_packed"], true, "{execution}");
        assert_eq!(execution["packed_bytes"], json!(needed), "{execution}");
    }
}

#[cfg(feature = "qwen35")]
#[test]
fn execution_reports_the_packed_and_the_unpacked_cpu_path() {
    use neon_decode_qwen35_gguf::{CpuPlan, Model, PACKED_BYTES_AT_MOST};
    let tiny_bytes = tiny::tiny();
    let needed = CpuPlan::new(&Model::parse(&tiny_bytes).unwrap(), &tiny_bytes)
        .unwrap()
        .packed_bytes_needed();
    assert!(needed > 0 && needed <= PACKED_BYTES_AT_MOST);
    let dir = Dir::new();
    let cfg_path = dir.write_config("device.json", &json!({"mode": "device"}));

    // One worker one byte below what the tiny model needs, one at the default limit.
    let mut identities = Vec::new();
    for (index, limit) in [Some(needed - 1), None].into_iter().enumerate() {
        let option = limit.map(|bytes| format!("--packed-bytes-at-most={bytes}"));
        let options: Vec<&str> = option.as_deref().into_iter().collect();
        let socket = dir.0.join(format!("execution-{index}.sock"));
        let w = Worker::start_with(&cfg_path, &socket, &options);
        let (unpacked, limit) = (limit.is_some(), limit.unwrap_or(PACKED_BYTES_AT_MOST));
        let mut worker_identities = Vec::new();
        for backend in ["cpu", "auto"] {
            let observed = w
                .client
                .model_load(
                    json!({"input_encoding": "chat_json", "backend": backend, "observe_only": true}),
                    &tiny_bytes,
                )
                .unwrap();
            let handle = format!("q-{backend}");
            let live = w
                .client
                .model_load(
                    json!({"handle": handle, "input_encoding": "chat_json", "backend": backend,
                           "pins": observed["identity"]}),
                    &tiny_bytes,
                )
                .unwrap();
            check_qwen_execution(&observed["execution"], backend, unpacked, needed, limit);
            check_qwen_execution(&live["execution"], backend, unpacked, needed, limit);
            assert_eq!(observed["execution"], live["execution"]);
            println!("limit {limit} backend {backend}: \"execution\": {}", live["execution"]);
            // The per-load nonce stays where it was: live identity and worker, not observe_only.
            assert!(observed["identity"].get("backend_epoch").is_none());
            assert!(live["identity"]["backend_epoch"].as_str().is_some_and(|e| e.len() == 32));
            assert_eq!(live["worker"]["identity"], live["identity"]);
            assert_eq!(without_epoch(&live["identity"]), observed["identity"]);
            assert!(live.get("packed_bytes").is_none() && live.get("cpu_packed").is_none());
            worker_identities.push((handle, live["identity"].clone()));
        }
        let list = w.client.model_list().unwrap();
        let models = list["models"].as_array().unwrap();
        assert_eq!(models.len(), 2);
        for (handle, live_identity) in &worker_identities {
            let entry = models.iter().find(|m| m["handle"] == handle.as_str()).unwrap();
            let backend = handle.strip_prefix("q-").unwrap();
            check_qwen_execution(&entry["execution"], backend, unpacked, needed, limit);
            assert_eq!(&entry["identity"], live_identity);
        }
        // `hello.models` carries the same entries.
        let hello = Client::connect(&socket).unwrap().hello;
        for (entry, listed) in hello["models"].as_array().unwrap().iter().zip(models) {
            assert_eq!(entry["execution"], listed["execution"]);
        }
        identities.push(worker_identities.iter().map(|(_, id)| without_epoch(id)).collect::<Vec<_>>());
        drop(w);
    }
    // Packed and unpacked CPU give the same pins, key for key.
    for (unpacked, packed) in identities[0].iter().zip(&identities[1]) {
        let keys = |v: &Value| v.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!(keys(unpacked), keys(packed));
        for key in keys(packed) {
            assert_eq!(unpacked[&key], packed[&key], "identity key {key}");
        }
    }

    // `metal` where this build has no Metal: refused with the reason before
    // the file is read, so a valid file, a truncated one and none at all get
    // the same answer.
    #[cfg(not(target_os = "macos"))]
    {
        let w = Worker::start(&cfg_path, &dir.socket());
        let whole = transport::readonly_region(&dir.0, &tiny_bytes).unwrap();
        let truncated = transport::readonly_region(&dir.0, &tiny_bytes[..tiny_bytes.len() / 2]).unwrap();
        for (id, fd) in [(30, Some(&whole)), (31, Some(&truncated)), (32, None)] {
            let (refusal, _) = raw_ask(
                &w.socket,
                &w.client.epoch,
                "model.load",
                id,
                json!({"input_encoding": "chat_json", "backend": "metal", "observe_only": true}),
                fd,
            );
            assert_eq!(refusal.op, "refused");
            assert_eq!(
                refusal.body,
                json!({"code": "unsupported_backend", "message": "unsupported_backend",
                       "detail": neon_decode::execution::METAL_NOT_COMPILED})
            );
        }
        assert_eq!(w.client.model_list().unwrap()["models"], json!([]));
    }
}

#[cfg(feature = "keepsake")]
#[test]
fn keepsake_observe_execution_option() {
    let dir = Dir::new();
    let model = dir.0.join("moon.gguf");
    fs::write(&model, fixture::moon()).unwrap();
    let cfg_path = dir.write_config("k.json", &json!({"pages": 2, "model_fd": 0, "input_encoding": "text_json"}));
    let run = |options: &[&str]| {
        let out = Command::new(BIN)
            .args(options)
            .arg(&cfg_path)
            .stdin(fs::File::open(&model).unwrap())
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        out.stdout
    };
    let plain = run(&["observe"]);
    let both: Value = serde_json::from_slice(&run(&["observe", "--execution"])).unwrap();
    assert_eq!(format!("{}\n", both["identity"]).as_bytes(), &plain[..]);
    assert_eq!(both["execution"].to_string(), KEEPSAKE_EXECUTION);
    println!("keepsake observe --execution: {}", both["execution"]);
}
