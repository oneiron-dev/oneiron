// SPDX-License-Identifier: Apache-2.0
//! Real local AF_UNIX + SCM_RIGHTS wire recorder for Engine Design Seat Answer 10.
//!
//! Launches the compiled `neon-decode` binary in `mode: "device"` over a real
//! Unix domain socket with real sealed memfds (Linux) / private unlinked
//! read-only files (Darwin), executes every Answer 10 exchange, verifies every
//! response and FD SHA-256, and writes the EXACT raw framed bytes + pretty JSON
//! + FD digests to `recorded_wire/*.json` and `RECORDED-WIRE-BYTES.md`.
//!
//! Usage:
//!   record_answer10_wire [NEON_DECODE_BIN] [OUT_DIR]

#[path = "../tests/support/fixture.rs"]
#[allow(dead_code)]
mod fixture;

use neon_decode::{
    frame::{self, Frame, EVAL_JSON, LOGITS_F32},
    ids_sha256, sha256, transport,
};
use serde_json::{json, Value};
use std::{
    env,
    fmt::Write as FmtWrite,
    fs::{self, File},
    io::{BufRead, BufReader},
    os::unix::{fs::DirBuilderExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
};

struct ChildGuard {
    child: Option<Child>,
    run_dir: PathBuf,
}

impl ChildGuard {
    fn new(child: Child, run_dir: PathBuf) -> Self {
        Self {
            child: Some(child),
            run_dir,
        }
    }

    fn take_stdout(&mut self) -> std::process::ChildStdout {
        self.child
            .as_mut()
            .expect("child already reaped")
            .stdout
            .take()
            .expect("child stdout already taken")
    }

    fn wait_success(&mut self) {
        if let Some(mut child) = self.child.take() {
            assert!(child.wait().unwrap().success());
        }
        let _ = fs::remove_dir_all(&self.run_dir);
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_dir_all(&self.run_dir);
    }
}

/// The executable named by its file name only: its full path would name the folder (and the
/// home directory) it was built in. The size and SHA-256 identify it.
fn executable_name(path: &Path) -> String {
    path.file_name().expect("the executable path names a file").to_string_lossy().into_owned()
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        let _ = write!(&mut s, "{b:02x}");
    }
    s
}

fn wire_record_frame(raw: &[u8], frame: &Frame, fd_meta: Option<Value>) -> Value {
    let payload_len = u64::from_be_bytes(raw[..8].try_into().unwrap());
    assert_eq!(payload_len as usize, raw.len() - 8);
    let mut rec = json!({
        "frame_bytes": raw.len(),
        "header_be_u64_hex": hex_encode(&raw[..8]),
        "payload_bytes": payload_len,
        "wire_sha256": sha256(raw),
        "raw_hex": hex_encode(raw),
        "json_utf8": std::str::from_utf8(&raw[8..]).unwrap(),
        "parsed": frame,
    });
    if let Some(meta) = fd_meta {
        rec["scm_rights_fd"] = meta;
    }
    rec
}

fn exchange_single(
    socket: &Path,
    req: &Frame,
    req_fd: Option<&File>,
    req_fd_meta: Option<Value>,
) -> (Value, Frame, Option<File>) {
    let raw_req = frame::encode(req).unwrap();
    let stream = UnixStream::connect(socket).unwrap();
    transport::send(&stream, req, req_fd).unwrap();
    let (raw_resp, resp_frame, resp_fd) = transport::recv_raw(&stream).unwrap().unwrap();
    let rec = json!({
        "request": wire_record_frame(&raw_req, req, req_fd_meta),
        "responses": [wire_record_frame(&raw_resp, &resp_frame, None)],
    });
    (rec, resp_frame, resp_fd)
}

fn exchange_eval(
    socket: &Path,
    dir: &Path,
    epoch: &str,
    request_id: u64,
    mut body: Value,
    eval_doc: &Value,
) -> (Value, Value, Option<Vec<u8>>) {
    let eval_bytes = serde_json::to_vec(eval_doc).unwrap();
    let eval_sha = sha256(&eval_bytes);
    let eval_fd = transport::region(dir, &eval_bytes).unwrap();
    body["input"] = frame::region(request_id, eval_bytes.len() as u64, EVAL_JSON);
    let req = Frame::new("eval.run", request_id, body).at(epoch);
    let raw_req = frame::encode(&req).unwrap();

    let stream = UnixStream::connect(socket).unwrap();
    transport::send(&stream, &req, Some(&eval_fd)).unwrap();

    let mut responses = Vec::new();
    let mut final_body = Value::Null;
    let mut full_logits_bytes = None;
    loop {
        let (raw_resp, resp_frame, resp_fd) = transport::recv_raw(&stream).unwrap().unwrap();
        let mut resp_fd_meta = None;
        let is_terminal = matches!(resp_frame.op.as_str(), "final" | "released" | "refused");
        if resp_frame.op == "final" {
            final_body = resp_frame.body.clone();
            if let Some(output) = resp_frame.body.get("output").filter(|v| !v.is_null()) {
                let n = frame::region_len_any(output, LOGITS_F32).unwrap();
                let file = resp_fd.expect("expected SCM_RIGHTS logits FD");
                let bytes = transport::read_region(file, n, usize::MAX).unwrap();
                let digest = sha256(&bytes);
                assert_eq!(resp_frame.body["logits_sha256"], digest);
                resp_fd_meta = Some(json!({
                    "encoding": LOGITS_F32,
                    "byte_length": bytes.len(),
                    "sha256": digest,
                    "first_16_bytes_hex": hex_encode(&bytes[..bytes.len().min(16)]),
                }));
                full_logits_bytes = Some(bytes);
            } else {
                assert!(resp_fd.is_none());
            }
        } else {
            assert!(resp_fd.is_none());
        }
        responses.push(wire_record_frame(&raw_resp, &resp_frame, resp_fd_meta));
        if is_terminal {
            break;
        }
    }

    let req_fd_meta = json!({
        "encoding": EVAL_JSON,
        "byte_length": eval_bytes.len(),
        "sha256": eval_sha,
        "payload_json": eval_doc,
    });
    let rec = json!({
        "request": wire_record_frame(&raw_req, &req, Some(req_fd_meta)),
        "responses": responses,
    });
    (rec, final_body, full_logits_bytes)
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let bin = args
        .first()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/release/neon-decode"));
    let out_root = args
        .get(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    assert!(bin.exists(), "neon-decode binary not found at {}", bin.display());

    let wire_dir = out_root.join("recorded_wire");
    fs::create_dir_all(&wire_dir).unwrap();

    let run_dir = env::temp_dir().join(format!("nd-record-a10-{}", std::process::id()));
    let _ = fs::remove_dir_all(&run_dir);
    fs::DirBuilder::new().mode(0o700).create(&run_dir).unwrap();
    let socket = run_dir.join("worker.sock");

    let moon_bytes = fixture::moon();
    let moon_sha256 = sha256(&moon_bytes);
    let eos_bytes = fixture::constant(2);
    let eos_sha256 = sha256(&eos_bytes);
    let budget_bytes = (moon_bytes.len() as u64) + 512 * 1024;

    let cfg_path = run_dir.join("device_config.json");
    let device_cfg = json!({
        "mode": "device",
        "gpu_budget_bytes": budget_bytes
    });
    fs::write(&cfg_path, serde_json::to_vec_pretty(&device_cfg).unwrap()).unwrap();

    let child = Command::new(&bin)
        .arg("serve")
        .arg(&cfg_path)
        .arg(&socket)
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let mut guard = ChildGuard::new(child, run_dir.clone());
    let mut ready = String::new();
    BufReader::new(guard.take_stdout())
        .read_line(&mut ready)
        .unwrap();
    assert_eq!(ready.trim(), "ready");

    // (a) hello with capabilities.models and models == []
    let (rec_hello, hello_frame, hello_fd) =
        exchange_single(&socket, &Frame::new("hello", 1, json!({})), None, None);
    assert!(hello_fd.is_none());
    assert_eq!(hello_frame.op, "hello");
    assert_eq!(hello_frame.body["mode"], "device");
    assert_eq!(hello_frame.body["models"], json!([]));
    assert_eq!(
        hello_frame.body["capabilities"]["models"],
        json!({"dynamic": true, "ops": ["model.load", "model.unload", "model.list"]})
    );
    let epoch = hello_frame.epoch.clone().unwrap();

    // Observe pins for moon and eos via observe_only: true (does not publish handle).
    let ro_moon_obs = transport::readonly_region(&run_dir, &moon_bytes).unwrap();
    let (_, obs_moon_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "model.load",
            2,
            json!({"input_encoding": "text_json", "observe_only": true}),
        )
        .at(&epoch),
        Some(&ro_moon_obs),
        None,
    );
    assert_eq!(obs_moon_frame.op, "model.load");
    let moon_pins = obs_moon_frame.body["identity"].clone();

    let ro_eos_obs = transport::readonly_region(&run_dir, &eos_bytes).unwrap();
    let (_, obs_eos_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "model.load",
            3,
            json!({"input_encoding": "text_json", "observe_only": true}),
        )
        .at(&epoch),
        Some(&ro_eos_obs),
        None,
    );
    let eos_pins = obs_eos_frame.body["identity"].clone();

    // (b1) refused model.load (pin_mismatch) — recorded while budget is free so
    // device.rs completes load+hash and exercises the pin check rather than
    // failing fast on insufficient_memory.
    let mut bad_pins = eos_pins.clone();
    bad_pins["model"] = json!(format!("blake3:{}", "0".repeat(64)));
    let ro_bad = transport::readonly_region(&run_dir, &eos_bytes).unwrap();
    let (rec_pin_refusal, pin_refusal_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "model.load",
            10,
            json!({
                "handle": "bad-pin-model",
                "input_encoding": "text_json",
                "backend": "auto",
                "pins": bad_pins
            }),
        )
        .at(&epoch),
        Some(&ro_bad),
        Some(json!({
            "kind": "model_gguf_ro_sealed_fd",
            "byte_length": eos_bytes.len(),
            "sha256": eos_sha256,
        })),
    );
    assert_eq!(pin_refusal_frame.op, "refused");
    assert_eq!(pin_refusal_frame.body["code"], "pin_mismatch");

    // (b2) successful model.load
    let ro_moon = transport::readonly_region(&run_dir, &moon_bytes).unwrap();
    let (rec_load_ok, load_ok_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "model.load",
            11,
            json!({
                "handle": "moon-keepsake",
                "input_encoding": "text_json",
                "backend": "auto",
                "pins": moon_pins
            }),
        )
        .at(&epoch),
        Some(&ro_moon),
        Some(json!({
            "kind": "model_gguf_ro_sealed_fd",
            "byte_length": moon_bytes.len(),
            "sha256": moon_sha256,
        })),
    );
    assert_eq!(load_ok_frame.op, "model.load");
    assert_eq!(load_ok_frame.body["handle"], "moon-keepsake");
    let loaded_worker = load_ok_frame.body["worker"].clone();

    // (c2) refused model.load (insufficient_memory with asked, free, loaded_handles)
    let ro_oom = transport::readonly_region(&run_dir, &eos_bytes).unwrap();
    let (rec_oom_refusal, oom_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "model.load",
            12,
            json!({
                "handle": "eos-overflow",
                "input_encoding": "text_json",
                "backend": "auto",
                "pins": eos_pins
            }),
        )
        .at(&epoch),
        Some(&ro_oom),
        Some(json!({
            "kind": "model_gguf_ro_sealed_fd",
            "byte_length": eos_bytes.len(),
            "sha256": eos_sha256,
        })),
    );
    assert_eq!(oom_frame.op, "refused");
    assert_eq!(oom_frame.body["code"], "insufficient_memory");
    assert_eq!(oom_frame.body["asked"], eos_bytes.len() as u64);

    // (d) model.list
    let (rec_list_loaded, list_frame, _) = exchange_single(
        &socket,
        &Frame::new("model.list", 13, json!({})).at(&epoch),
        None,
        None,
    );
    assert_eq!(list_frame.op, "model.list");
    assert_eq!(list_frame.body["models"].as_array().unwrap().len(), 1);

    // Shared eval_json payload for (e) top_k and (f) full FD
    let moon_prompt: Vec<u32> = vec![1, 336, 338, 338, 337];
    let eval_doc = json!({
        "probes": [
            {
                "id": "probe-moon-free",
                "input_encoding": "text_json",
                "text": "moon",
                "max_tokens": 4,
                "temperature": 0.0,
                "seed": 0,
                "score_ids": [2, 259, 338]
            },
            {
                "id": "probe-moon-tf",
                "input_encoding": "token_ids",
                "tokens": moon_prompt,
                "teacher_force_ids": [259, 338, 345],
                "score_ids": [259, 338, 345]
            }
        ],
        "tasks": [
            {
                "id": "task-moon-complete",
                "input_encoding": "text_json",
                "text": "moon",
                "max_tokens": 32,
                "temperature": 0.0,
                "seed": 0
            }
        ]
    });

    // (e) eval.run (top_k + score_ids + lse + teacher_force_ids + task)
    let (rec_eval_topk, eval_topk_body, topk_fd) = exchange_eval(
        &socket,
        &run_dir,
        &epoch,
        14,
        json!({
            "model": "moon-keepsake",
            "logits": {
                "mode": "top_k",
                "top_k": 8,
                "score_ids": [0, 1],
                "dtype": "f32",
                "stage": "pre_sample"
            }
        }),
        &eval_doc,
    );
    assert!(topk_fd.is_none());
    assert_eq!(eval_topk_body["worker"], loaded_worker);
    assert_eq!(
        eval_topk_body["probes"][0]["prompt_ids_sha256"],
        ids_sha256(&moon_prompt)
    );
    assert_eq!(eval_topk_body["tasks"][0]["answer"], " over water.\n月夜猫。\n");

    // (f) eval.run (full via SCM_RIGHTS FD)
    let (rec_eval_full, eval_full_body, full_fd_bytes) = exchange_eval(
        &socket,
        &run_dir,
        &epoch,
        15,
        json!({
            "model": "moon-keepsake",
            "logits": {
                "mode": "full",
                "dtype": "f32",
                "stage": "pre_sample"
            }
        }),
        &eval_doc,
    );
    let full_bytes = full_fd_bytes.unwrap();
    assert_eq!(full_bytes.len(), (4 + 3) * 360 * 4);
    assert_eq!(eval_full_body["worker"], loaded_worker);
    assert_eq!(eval_full_body["logits_sha256"], sha256(&full_bytes));

    // (g) model.unload + post-unload model.list
    let (rec_unload, unload_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "model.unload",
            16,
            json!({"handle": "moon-keepsake", "force": false}),
        )
        .at(&epoch),
        None,
        None,
    );
    assert_eq!(unload_frame.op, "model.unload");
    assert_eq!(unload_frame.body["unloaded"], true);

    let (rec_list_after, list_after_frame, _) = exchange_single(
        &socket,
        &Frame::new("model.list", 17, json!({})).at(&epoch),
        None,
        None,
    );
    assert_eq!(list_after_frame.op, "model.list");
    assert_eq!(list_after_frame.body["models"], json!([]));

    // Clean shutdown
    let (_, shut_frame, _) = exchange_single(
        &socket,
        &Frame::new("shutdown", 18, json!({})).at(&epoch),
        None,
        None,
    );
    assert_eq!(shut_frame.op, "shutdown");
    guard.wait_success();

    let entries: Vec<(&str, &str, Value)> = vec![
        ("01_hello.json", "(a) hello with capabilities.models", rec_hello),
        ("02_model_load_pin_mismatch.json", "(b) refused model.load (pin_mismatch)", rec_pin_refusal),
        ("03_model_load_ok.json", "(c) successful model.load (SCM_RIGHTS sealed RO FD)", rec_load_ok),
        ("04_model_load_insufficient_memory.json", "(c2) refused model.load (insufficient_memory)", rec_oom_refusal),
        ("05_model_list_loaded.json", "(d) model.list (active handle)", rec_list_loaded),
        ("06_eval_run_top_k.json", "(e) eval.run (top_k + score_ids + lse + teacher_force_ids + task)", rec_eval_topk),
        ("07_eval_run_full_fd.json", "(f) eval.run (full via SCM_RIGHTS logits_f32 FD)", rec_eval_full),
        (
            "08_model_unload_and_list.json",
            "(g) model.unload + post-unload model.list",
            json!({"unload": rec_unload, "post_unload_list": rec_list_after}),
        ),
    ];

    let mut summary_items = Vec::new();
    let mut md = String::new();
    let bin_bytes = fs::read(&bin).unwrap();
    let _ = writeln!(md, "# Recorded Wire Bytes — Engine Design Seat Answer 10 (`mode: device` + `eval.run`)");
    let _ = writeln!(md);
    let _ = writeln!(md, "Recorded from live `AF_UNIX` + `SCM_RIGHTS` exchanges against `{}` (`{} B`, SHA-256 `{}`).", executable_name(&bin), bin_bytes.len(), sha256(&bin_bytes));
    let _ = writeln!(md, "Startup config: `{}`.", device_cfg);
    let _ = writeln!(md);

    for (filename, title, payload) in &entries {
        let p = wire_dir.join(filename);
        let text = serde_json::to_string_pretty(payload).unwrap();
        fs::write(&p, &text).unwrap();
        let file_sha = sha256(text.as_bytes());
        summary_items.push(json!({
            "file": format!("recorded_wire/{filename}"),
            "title": title,
            "sha256": file_sha,
            "bytes": text.len(),
        }));

        let _ = writeln!(md, "## {title}");
        let _ = writeln!(md, "- File: `recorded_wire/{filename}` (SHA-256 `{file_sha}`)");
        if *filename == "08_model_unload_and_list.json" {
            for (sub, obj) in [("unload", &payload["unload"]), ("post_unload_list", &payload["post_unload_list"])] {
                let _ = writeln!(md, "### {sub}");
                let _ = writeln!(md, "- Request wire ({} B, SHA-256 `{}`): `{}`", obj["request"]["frame_bytes"], obj["request"]["wire_sha256"], obj["request"]["raw_hex"]);
                let resp = &obj["responses"][0];
                let _ = writeln!(md, "- Response wire ({} B, SHA-256 `{}`): `{}`", resp["frame_bytes"], resp["wire_sha256"], resp["raw_hex"]);
                let _ = writeln!(md, "```json\n{}\n```", serde_json::to_string_pretty(&resp["parsed"]).unwrap());
            }
        } else {
            let req = &payload["request"];
            let _ = writeln!(md, "- Request wire ({} B, SHA-256 `{}`):", req["frame_bytes"], req["wire_sha256"]);
            let _ = writeln!(md, "  - `header_be_u64_hex`: `{}`", req["header_be_u64_hex"].as_str().unwrap());
            let _ = writeln!(md, "  - `json_utf8`: `{}`", req["json_utf8"].as_str().unwrap());
            if let Some(fdm) = req.get("scm_rights_fd") {
                let _ = writeln!(md, "  - `scm_rights_fd`: `{}`", fdm);
            }
            for (idx, resp) in payload["responses"].as_array().unwrap().iter().enumerate() {
                let _ = writeln!(md, "- Response[{idx}] `{}` ({} B, SHA-256 `{}`):", resp["parsed"]["op"].as_str().unwrap(), resp["frame_bytes"], resp["wire_sha256"]);
                let _ = writeln!(md, "  - `header_be_u64_hex`: `{}`", resp["header_be_u64_hex"].as_str().unwrap());
                let raw_hex = resp["raw_hex"].as_str().unwrap();
                if raw_hex.len() <= 2048 {
                    let _ = writeln!(md, "  - `raw_hex`: `{raw_hex}`");
                } else {
                    let _ = writeln!(md, "  - `raw_hex` (truncated preview; full hex in `recorded_wire/{filename}`): `{}...` ({} hex chars)", &raw_hex[..512], raw_hex.len());
                }
                if let Some(fdm) = resp.get("scm_rights_fd") {
                    let _ = writeln!(md, "  - `scm_rights_fd`: `{}`", fdm);
                }
                let _ = writeln!(md, "```json\n{}\n```", serde_json::to_string_pretty(&resp["parsed"]).unwrap());
            }
        }
        let _ = writeln!(md);
    }

    let summary = json!({
        "binary": executable_name(&bin),
        "binary_bytes": bin_bytes.len(),
        "binary_sha256": sha256(&bin_bytes),
        "epoch": epoch,
        "exchanges": summary_items,
    });
    fs::write(
        wire_dir.join("SUMMARY.json"),
        serde_json::to_string_pretty(&summary).unwrap(),
    )
    .unwrap();
    fs::write(out_root.join("RECORDED-WIRE-BYTES.md"), &md).unwrap();
    println!(
        "Recorded {} Answer 10 wire exchanges to RECORDED-WIRE-BYTES.md and recorded_wire/ in the output folder",
        entries.len()
    );
}
