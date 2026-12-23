// SPDX-License-Identifier: Apache-2.0
//! Real local AF_UNIX + SCM_RIGHTS wire recorder for Engine Design Seat Answer 11
//! (device-worker talking path: no-budget hello/stats, unloaded handle refusal,
//! two co-resident handles, streamed text_json + chat_json generate, and mid-stream
//! cancel -> cancel_ack + released/cancelled).
//!
//! Usage:
//!   record_answer11_talking_wire [NEON_DECODE_BIN] [OUT_DIR]

#[path = "../tests/support/fixture.rs"]
#[allow(dead_code)]
mod fixture;

#[path = "../crates/neon-decode-qwen35-gguf/tests/support/tiny.rs"]
#[allow(dead_code)]
mod tiny;

use neon_decode::{
    frame::{self, Frame, CHAT_JSON, TEXT_JSON},
    sha256, transport,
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

fn exchange_generate_stream(
    socket: &Path,
    dir: &Path,
    epoch: &str,
    request_id: u64,
    model_handle: &str,
    encoding: &str,
    payload: &Value,
    params: Value,
) -> (Value, Vec<Frame>) {
    let input_bytes = serde_json::to_vec(payload).unwrap();
    let input_sha = sha256(&input_bytes);
    let input_fd = transport::region(dir, &input_bytes).unwrap();
    let req = Frame::new(
        "generate",
        request_id,
        json!({
            "model": model_handle,
            "input": frame::region(request_id, input_bytes.len() as u64, encoding),
            "params": params,
            "stream": true,
        }),
    )
    .at(epoch);
    let raw_req = frame::encode(&req).unwrap();

    let stream = UnixStream::connect(socket).unwrap();
    transport::send(&stream, &req, Some(&input_fd)).unwrap();

    let mut responses = Vec::new();
    let mut frames = Vec::new();
    loop {
        let (raw_resp, resp_frame, resp_fd) = transport::recv_raw(&stream).unwrap().unwrap();
        assert!(resp_fd.is_none());
        let is_terminal = matches!(resp_frame.op.as_str(), "final" | "released" | "refused");
        responses.push(wire_record_frame(&raw_resp, &resp_frame, None));
        frames.push(resp_frame);
        if is_terminal {
            break;
        }
    }

    let req_fd_meta = json!({
        "encoding": encoding,
        "byte_length": input_bytes.len(),
        "sha256": input_sha,
        "payload_json": payload,
    });
    let rec = json!({
        "request": wire_record_frame(&raw_req, &req, Some(req_fd_meta)),
        "responses": responses,
    });
    (rec, frames)
}

fn exchange_generate_stream_cancel(
    socket: &Path,
    dir: &Path,
    epoch: &str,
    request_id: u64,
    model_handle: &str,
    encoding: &str,
    payload: &Value,
    params: Value,
) -> (Value, Vec<Frame>) {
    let input_bytes = serde_json::to_vec(payload).unwrap();
    let input_sha = sha256(&input_bytes);
    let input_fd = transport::region(dir, &input_bytes).unwrap();
    let req = Frame::new(
        "generate",
        request_id,
        json!({
            "model": model_handle,
            "input": frame::region(request_id, input_bytes.len() as u64, encoding),
            "params": params,
            "stream": true,
        }),
    )
    .at(epoch);
    let raw_req = frame::encode(&req).unwrap();

    let cancel_req = Frame::new("cancel", request_id, json!({}));
    let raw_cancel = frame::encode(&cancel_req).unwrap();

    let stream = UnixStream::connect(socket).unwrap();
    transport::send(&stream, &req, Some(&input_fd)).unwrap();

    let mut responses = Vec::new();
    let mut frames = Vec::new();
    let mut cancel_sent = false;
    let mut cancel_sent_after_response_index: Option<usize> = None;

    loop {
        let (raw_resp, resp_frame, resp_fd) = transport::recv_raw(&stream).unwrap().unwrap();
        assert!(resp_fd.is_none());
        let op = resp_frame.op.clone();
        let is_terminal = matches!(op.as_str(), "final" | "released" | "refused");
        let idx = responses.len();
        responses.push(wire_record_frame(&raw_resp, &resp_frame, None));
        frames.push(resp_frame);

        if !cancel_sent && op == "token" {
            transport::send(&stream, &cancel_req, None).unwrap();
            cancel_sent = true;
            cancel_sent_after_response_index = Some(idx);
        }
        if is_terminal {
            break;
        }
    }

    assert!(cancel_sent, "stream finished before cancel could be sent");
    let req_fd_meta = json!({
        "encoding": encoding,
        "byte_length": input_bytes.len(),
        "sha256": input_sha,
        "payload_json": payload,
    });
    let rec = json!({
        "request": wire_record_frame(&raw_req, &req, Some(req_fd_meta)),
        "cancel_request": wire_record_frame(&raw_cancel, &cancel_req, None),
        "cancel_sent_after_response_index": cancel_sent_after_response_index,
        "responses": responses,
    });
    (rec, frames)
}

fn write_exchange_md(md: &mut String, label: &str, obj: &Value, filename: &str) {
    let req = &obj["request"];
    let _ = writeln!(md, "### {label}");
    let _ = writeln!(
        md,
        "- Request wire ({} B, SHA-256 `{}`):",
        req["frame_bytes"], req["wire_sha256"]
    );
    let _ = writeln!(
        md,
        "  - `header_be_u64_hex`: `{}`",
        req["header_be_u64_hex"].as_str().unwrap()
    );
    let _ = writeln!(md, "  - `json_utf8`: `{}`", req["json_utf8"].as_str().unwrap());
    if let Some(fdm) = req.get("scm_rights_fd") {
        let _ = writeln!(md, "  - `scm_rights_fd`: `{}`", fdm);
    }
    if let Some(creq) = obj.get("cancel_request") {
        let _ = writeln!(
            md,
            "- Cancel request wire (sent after `responses[{}]`, {} B, SHA-256 `{}`):",
            obj["cancel_sent_after_response_index"], creq["frame_bytes"], creq["wire_sha256"]
        );
        let _ = writeln!(
            md,
            "  - `header_be_u64_hex`: `{}`",
            creq["header_be_u64_hex"].as_str().unwrap()
        );
        let _ = writeln!(
            md,
            "  - `json_utf8`: `{}`",
            creq["json_utf8"].as_str().unwrap()
        );
    }
    for (idx, resp) in obj["responses"].as_array().unwrap().iter().enumerate() {
        let _ = writeln!(
            md,
            "- Response[{idx}] `{}` ({} B, SHA-256 `{}`):",
            resp["parsed"]["op"].as_str().unwrap(),
            resp["frame_bytes"],
            resp["wire_sha256"]
        );
        let _ = writeln!(
            md,
            "  - `header_be_u64_hex`: `{}`",
            resp["header_be_u64_hex"].as_str().unwrap()
        );
        let raw_hex = resp["raw_hex"].as_str().unwrap();
        if raw_hex.len() <= 2048 {
            let _ = writeln!(md, "  - `raw_hex`: `{raw_hex}`");
        } else {
            let _ = writeln!(
                md,
                "  - `raw_hex` (truncated preview; full hex in `recorded_wire/{filename}`): `{}...` ({} hex chars)",
                &raw_hex[..512],
                raw_hex.len()
            );
        }
        let _ = writeln!(
            md,
            "```json\n{}\n```",
            serde_json::to_string_pretty(&resp["parsed"]).unwrap()
        );
    }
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
    assert!(
        bin.exists(),
        "neon-decode binary not found at {}",
        bin.display()
    );

    let wire_dir = out_root.join("recorded_wire");
    fs::create_dir_all(&wire_dir).unwrap();

    let run_dir = env::temp_dir().join(format!("nd-record-a11-{}", std::process::id()));
    let _ = fs::remove_dir_all(&run_dir);
    fs::DirBuilder::new().mode(0o700).create(&run_dir).unwrap();
    let socket = run_dir.join("worker.sock");

    let moon_bytes = fixture::moon();
    let moon_sha256 = sha256(&moon_bytes);
    let qwen_bytes = tiny::tiny();
    let qwen_sha256 = sha256(&qwen_bytes);

    // Start with NO gpu_budget_bytes and NO pages given (Answer 11 3d).
    let cfg_path = run_dir.join("device_no_budget.json");
    let device_cfg = json!({
        "mode": "device"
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

    // 1. (3d) hello with NO gpu_budget_bytes given
    let (rec_hello, hello_frame, hello_fd) =
        exchange_single(&socket, &Frame::new("hello", 1, json!({})), None, None);
    assert!(hello_fd.is_none());
    assert_eq!(hello_frame.op, "hello");
    assert_eq!(hello_frame.body["mode"], "device");
    assert_eq!(hello_frame.body["models"], json!([]));
    assert_eq!(hello_frame.body["stats"]["gpu_budget_configured"], false);
    assert!(hello_frame.body["stats"]["gpu_budget_bytes"].as_u64().unwrap() > 0);
    assert_eq!(hello_frame.body["stats"]["gpu_bytes"], 0);
    assert_eq!(hello_frame.body["stats"]["pages_limit"], Value::Null);
    let epoch = hello_frame.epoch.clone().unwrap();

    // 2. (3d) stats with NO gpu_budget_bytes given
    let (rec_stats, stats_frame, stats_fd) =
        exchange_single(&socket, &Frame::new("stats", 2, json!({})), None, None);
    assert!(stats_fd.is_none());
    assert_eq!(stats_frame.op, "stats");
    assert_eq!(stats_frame.body["gpu_budget_configured"], false);
    assert_eq!(
        stats_frame.body["gpu_budget_bytes"],
        hello_frame.body["stats"]["gpu_budget_bytes"]
    );
    assert_eq!(
        stats_frame.body["gpu_free_bytes"],
        stats_frame.body["gpu_budget_bytes"]
    );
    assert_eq!(stats_frame.body["loaded_models"], 0);
    assert_eq!(stats_frame.body["pages_limit"], Value::Null);

    // 3. (3c) generate naming an unloaded handle -> refused with code unknown_model
    let missing_payload = json!({"text": "moon"});
    let missing_bytes = serde_json::to_vec(&missing_payload).unwrap();
    let missing_fd = transport::region(&run_dir, &missing_bytes).unwrap();
    let (rec_unloaded, unloaded_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "generate",
            3,
            json!({
                "model": "not-loaded-handle",
                "input": frame::region(3, missing_bytes.len() as u64, TEXT_JSON),
                "params": {"max_tokens": 4},
                "stream": true,
            }),
        )
        .at(&epoch),
        Some(&missing_fd),
        Some(json!({
            "encoding": TEXT_JSON,
            "byte_length": missing_bytes.len(),
            "sha256": sha256(&missing_bytes),
            "payload_json": missing_payload,
        })),
    );
    assert_eq!(unloaded_frame.op, "refused");
    assert_eq!(unloaded_frame.body["code"], "unknown_model");

    // Observe pins for both models before loading.
    let ro_moon_obs = transport::readonly_region(&run_dir, &moon_bytes).unwrap();
    let (_, obs_moon_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "model.load",
            4,
            json!({"input_encoding": "text_json", "observe_only": true}),
        )
        .at(&epoch),
        Some(&ro_moon_obs),
        None,
    );
    assert_eq!(obs_moon_frame.op, "model.load");
    let moon_pins = obs_moon_frame.body["identity"].clone();

    let ro_qwen_obs = transport::readonly_region(&run_dir, &qwen_bytes).unwrap();
    let (_, obs_qwen_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "model.load",
            5,
            json!({"input_encoding": "chat_json", "backend": "cpu", "observe_only": true}),
        )
        .at(&epoch),
        Some(&ro_qwen_obs),
        None,
    );
    assert_eq!(obs_qwen_frame.op, "model.load");
    let qwen_pins = obs_qwen_frame.body["identity"].clone();

    // 4. (3b) Load TWO handles simultaneously + model.list + stats
    let ro_moon = transport::readonly_region(&run_dir, &moon_bytes).unwrap();
    let (rec_load_moon, load_moon_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "model.load",
            10,
            json!({
                "handle": "keepsake-moon",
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
    assert_eq!(load_moon_frame.op, "model.load");
    assert_eq!(load_moon_frame.body["handle"], "keepsake-moon");

    let ro_qwen = transport::readonly_region(&run_dir, &qwen_bytes).unwrap();
    let (rec_load_qwen, load_qwen_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "model.load",
            11,
            json!({
                "handle": "qwen35-tiny",
                "input_encoding": "chat_json",
                "backend": "cpu",
                "pins": qwen_pins
            }),
        )
        .at(&epoch),
        Some(&ro_qwen),
        Some(json!({
            "kind": "model_gguf_ro_sealed_fd",
            "byte_length": qwen_bytes.len(),
            "sha256": qwen_sha256,
        })),
    );
    assert_eq!(load_qwen_frame.op, "model.load");
    assert_eq!(load_qwen_frame.body["handle"], "qwen35-tiny");

    let (rec_list_two, list_two_frame, _) = exchange_single(
        &socket,
        &Frame::new("model.list", 12, json!({})).at(&epoch),
        None,
        None,
    );
    assert_eq!(list_two_frame.op, "model.list");
    assert_eq!(list_two_frame.body["models"].as_array().unwrap().len(), 2);

    let (rec_stats_two, stats_two_frame, _) =
        exchange_single(&socket, &Frame::new("stats", 13, json!({})), None, None);
    assert_eq!(stats_two_frame.op, "stats");
    assert_eq!(stats_two_frame.body["loaded_models"], 2);
    assert_eq!(
        stats_two_frame.body["gpu_bytes"].as_u64().unwrap(),
        (moon_bytes.len() + qwen_bytes.len()) as u64
    );

    // 5. (3a + 3b call #1) generate naming handle keepsake-moon, text_json, streamed
    let (rec_gen_text, text_frames) = exchange_generate_stream(
        &socket,
        &run_dir,
        &epoch,
        14,
        "keepsake-moon",
        TEXT_JSON,
        &json!({"text": "moon"}),
        json!({"max_tokens": 32, "return_token_ids": true}),
    );
    assert!(text_frames.iter().any(|f| f.op == "token"));
    let text_final = text_frames.last().unwrap();
    assert_eq!(text_final.op, "final");
    assert_eq!(text_final.body["outcome"], "done");
    assert_eq!(text_final.body["model"], "keepsake-moon");
    assert_eq!(
        text_final.body["message"]["content"],
        " over water.\n月夜猫。\n"
    );

    // 6. (3a + 3b call #2) generate naming handle qwen35-tiny, chat_json, streamed
    let (rec_gen_chat, chat_frames) = exchange_generate_stream(
        &socket,
        &run_dir,
        &epoch,
        15,
        "qwen35-tiny",
        CHAT_JSON,
        &json!({"messages": [{"role": "user", "content": "hi"}]}),
        json!({"max_tokens": 6, "temperature": 0.0, "return_token_ids": true}),
    );
    assert!(chat_frames.iter().any(|f| f.op == "token"));
    let chat_final = chat_frames.last().unwrap();
    assert_eq!(chat_final.op, "final");
    assert_eq!(chat_final.body["outcome"], "done");
    assert_eq!(chat_final.body["model"], "qwen35-tiny");

    // 7. (3a cancelled) generate naming handle qwen35-tiny, chat_json, streamed, cancelled mid-stream
    let (rec_gen_cancel, cancel_frames) = exchange_generate_stream_cancel(
        &socket,
        &run_dir,
        &epoch,
        16,
        "qwen35-tiny",
        CHAT_JSON,
        &json!({"messages": [{"role": "user", "content": "hi"}]}),
        json!({"max_tokens": 256, "temperature": 0.0}),
    );
    let saw_cancel_ack = cancel_frames
        .iter()
        .any(|f| f.op == "cancel_ack" && f.body["found"] == true);
    let cancel_last = cancel_frames.last().unwrap();
    assert!(
        saw_cancel_ack,
        "expected cancel_ack with found=true; got ops: {:?}",
        cancel_frames.iter().map(|f| f.op.as_str()).collect::<Vec<_>>()
    );
    assert_eq!(cancel_last.op, "released");
    assert_eq!(cancel_last.body["outcome"], "cancelled");

    // 8. Clean unload of both handles + post-unload list & stats
    let (rec_unload_moon, unload_moon_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "model.unload",
            17,
            json!({"handle": "keepsake-moon", "force": false}),
        )
        .at(&epoch),
        None,
        None,
    );
    assert_eq!(unload_moon_frame.op, "model.unload");
    assert_eq!(unload_moon_frame.body["unloaded"], true);

    let (rec_unload_qwen, unload_qwen_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "model.unload",
            18,
            json!({"handle": "qwen35-tiny", "force": false}),
        )
        .at(&epoch),
        None,
        None,
    );
    assert_eq!(unload_qwen_frame.op, "model.unload");
    assert_eq!(unload_qwen_frame.body["unloaded"], true);

    let (rec_list_empty, list_empty_frame, _) = exchange_single(
        &socket,
        &Frame::new("model.list", 19, json!({})).at(&epoch),
        None,
        None,
    );
    assert_eq!(list_empty_frame.op, "model.list");
    assert_eq!(list_empty_frame.body["models"], json!([]));

    let (_, shut_frame, _) = exchange_single(
        &socket,
        &Frame::new("shutdown", 20, json!({})).at(&epoch),
        None,
        None,
    );
    assert_eq!(shut_frame.op, "shutdown");
    guard.wait_success();

    let entries: Vec<(&str, &str, Value)> = vec![
        (
            "01_hello_no_budget.json",
            "(3d-1) hello on device start with no gpu_budget_bytes given",
            rec_hello,
        ),
        (
            "02_stats_no_budget.json",
            "(3d-2) stats on device start with no gpu_budget_bytes given",
            rec_stats,
        ),
        (
            "03_generate_unloaded_handle_refused.json",
            "(3c) generate naming an unloaded handle -> refused unknown_model",
            rec_unloaded,
        ),
        (
            "04_load_two_handles_and_list.json",
            "(3b-setup) load two co-resident handles (keepsake-moon + qwen35-tiny) + model.list + stats",
            json!({
                "load_keepsake_moon": rec_load_moon,
                "load_qwen35_tiny": rec_load_qwen,
                "model_list": rec_list_two,
                "stats": rec_stats_two,
            }),
        ),
        (
            "05_generate_text_json_streamed.json",
            "(3a+3b-1) generate naming handle keepsake-moon (text_json, streamed, while both loaded)",
            rec_gen_text,
        ),
        (
            "06_generate_chat_json_streamed.json",
            "(3a+3b-2) generate naming handle qwen35-tiny (chat_json, streamed, while both loaded)",
            rec_gen_chat,
        ),
        (
            "07_generate_chat_json_streamed_cancelled.json",
            "(3a-cancel) generate naming handle qwen35-tiny (chat_json, streamed, mid-stream cancel -> cancel_ack + released/cancelled)",
            rec_gen_cancel,
        ),
        (
            "08_model_unload_both_and_list.json",
            "(teardown) model.unload both handles + post-unload model.list",
            json!({
                "unload_keepsake_moon": rec_unload_moon,
                "unload_qwen35_tiny": rec_unload_qwen,
                "post_unload_list": rec_list_empty,
            }),
        ),
    ];

    let mut summary_items = Vec::new();
    let mut md = String::new();
    let bin_bytes = fs::read(&bin).unwrap();
    let _ = writeln!(
        md,
        "# Recorded Wire Bytes — Engine Design Seat Answer 11 (Device Worker Talking Path)"
    );
    let _ = writeln!(md);
    let _ = writeln!(
        md,
        "Recorded from live `AF_UNIX` + `SCM_RIGHTS` exchanges against `{}` (`{} B`, SHA-256 `{}`).",
        executable_name(&bin),
        bin_bytes.len(),
        sha256(&bin_bytes)
    );
    let _ = writeln!(md, "Startup config (no `gpu_budget_bytes`, no `pages`): `{}`.", device_cfg);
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
        if *filename == "04_load_two_handles_and_list.json" {
            for (sub, key) in [
                ("load keepsake-moon", "load_keepsake_moon"),
                ("load qwen35-tiny", "load_qwen35_tiny"),
                ("model.list (2 handles)", "model_list"),
                ("stats (2 handles)", "stats"),
            ] {
                write_exchange_md(&mut md, sub, &payload[key], filename);
            }
        } else if *filename == "08_model_unload_both_and_list.json" {
            for (sub, key) in [
                ("unload keepsake-moon", "unload_keepsake_moon"),
                ("unload qwen35-tiny", "unload_qwen35_tiny"),
                ("post-unload model.list", "post_unload_list"),
            ] {
                write_exchange_md(&mut md, sub, &payload[key], filename);
            }
        } else {
            write_exchange_md(&mut md, "exchange", payload, filename);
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
        "Recorded {} Answer 11 talking-path wire exchanges to RECORDED-WIRE-BYTES.md and recorded_wire/ in the output folder",
        entries.len()
    );
}
