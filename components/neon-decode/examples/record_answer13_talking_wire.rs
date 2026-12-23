// SPDX-License-Identifier: Apache-2.0
//! Real local AF_UNIX + SCM_RIGHTS wire recorder for Engine Design Seat Answer 13
//! (updated Section i talking path: every `final` carries `message` for both
//! `text_json` and `chat_json`, plus live-wire proof of 3-byte UTF-8 holding
//! across byte-level tokens without U+FFFD and `stream: false` parity).
//!
//! Usage:
//!   record_answer13_talking_wire [NEON_DECODE_BIN] [OUT_DIR]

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
use neon_decode_qwen35_gguf::{forward, CpuCache, Model};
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

#[allow(clippy::too_many_arguments)]
fn exchange_generate(
    socket: &Path,
    dir: &Path,
    epoch: &str,
    request_id: u64,
    model_handle: &str,
    encoding: &str,
    payload: &Value,
    params: Value,
    stream_flag: bool,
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
            "stream": stream_flag,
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

#[allow(clippy::too_many_arguments)]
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

fn build_utf8_split_qwen35_gguf(target_ids: &[u32]) -> Vec<u8> {
    let n = target_ids.len();
    assert!(n > 0 && n <= tiny::EMBD);
    let mut data = tiny::tiny();
    let model = Model::parse(&data).unwrap();
    let head = &model.tensors["output.weight"];
    assert_eq!(head.kind, 0);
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

    let run_dir = env::temp_dir().join(format!("nd-record-a13-{}", std::process::id()));
    let _ = fs::remove_dir_all(&run_dir);
    fs::DirBuilder::new().mode(0o700).create(&run_dir).unwrap();
    let socket = run_dir.join("worker.sock");

    let moon_bytes = fixture::moon();
    let moon_sha256 = sha256(&moon_bytes);
    let qwen_bytes = tiny::tiny();
    let qwen_sha256 = sha256(&qwen_bytes);
    let split_target = [
        tiny::byte_id(0xE6),
        tiny::byte_id(0x9C),
        tiny::byte_id(0x88),
        tiny::byte_id(b'\n'),
        tiny::EOS_ID,
    ];
    let split_bytes = build_utf8_split_qwen35_gguf(&split_target);
    let split_sha256 = sha256(&split_bytes);

    let cfg_path = run_dir.join("device_no_budget.json");
    let device_cfg = json!({"mode": "device"});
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

    // 1. hello with NO gpu_budget_bytes given
    let (rec_hello, hello_frame, hello_fd) =
        exchange_single(&socket, &Frame::new("hello", 1, json!({})), None, None);
    assert!(hello_fd.is_none());
    assert_eq!(hello_frame.op, "hello");
    assert_eq!(hello_frame.body["mode"], "device");
    assert_eq!(hello_frame.body["stats"]["gpu_budget_configured"], false);
    let startup_budget = hello_frame.body["stats"]["gpu_budget_bytes"].as_u64().unwrap();
    assert!(startup_budget > 0);
    let epoch = hello_frame.epoch.clone().unwrap();

    // 2. stats with NO gpu_budget_bytes given
    let (rec_stats, stats_frame, stats_fd) =
        exchange_single(&socket, &Frame::new("stats", 2, json!({})), None, None);
    assert!(stats_fd.is_none());
    assert_eq!(stats_frame.op, "stats");
    assert_eq!(stats_frame.body["gpu_budget_bytes"], startup_budget);
    assert_eq!(stats_frame.body["gpu_free_bytes"], startup_budget);
    assert_eq!(stats_frame.body["gpu_budget_configured"], false);

    // 3. generate naming an unloaded handle -> refused unknown_model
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

    // Observe pins for all three models.
    let ro_moon_obs = transport::readonly_region(&run_dir, &moon_bytes).unwrap();
    let (_, obs_moon_frame, _) = exchange_single(
        &socket,
        &Frame::new("model.load", 4, json!({"input_encoding": "text_json", "observe_only": true}))
            .at(&epoch),
        Some(&ro_moon_obs),
        None,
    );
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
    let qwen_pins = obs_qwen_frame.body["identity"].clone();

    let ro_split_obs = transport::readonly_region(&run_dir, &split_bytes).unwrap();
    let (_, obs_split_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "model.load",
            6,
            json!({"input_encoding": "chat_json", "backend": "cpu", "observe_only": true}),
        )
        .at(&epoch),
        Some(&ro_split_obs),
        None,
    );
    let split_pins = obs_split_frame.body["identity"].clone();

    // 4. Load TWO handles simultaneously + model.list + stats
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

    let (rec_list_two, list_two_frame, _) = exchange_single(
        &socket,
        &Frame::new("model.list", 12, json!({})).at(&epoch),
        None,
        None,
    );
    assert_eq!(list_two_frame.body["models"].as_array().unwrap().len(), 2);

    let (rec_stats_two, stats_two_frame, _) =
        exchange_single(&socket, &Frame::new("stats", 13, json!({})), None, None);
    assert_eq!(stats_two_frame.body["loaded_models"], 2);

    // 5. generate keepsake-moon (text_json, streamed)
    let (rec_gen_text, text_frames) = exchange_generate(
        &socket,
        &run_dir,
        &epoch,
        14,
        "keepsake-moon",
        TEXT_JSON,
        &json!({"text": "moon"}),
        json!({"max_tokens": 32, "return_token_ids": true}),
        true,
    );
    let text_joined: String = text_frames
        .iter()
        .filter(|f| f.op == "token")
        .map(|f| f.body["text"].as_str().unwrap())
        .collect();
    let text_final = text_frames.last().unwrap();
    assert_eq!(text_final.op, "final");
    assert_eq!(
        text_final.body["message"],
        json!({"role": "assistant", "content": " over water.\n月夜猫。\n"})
    );
    assert_eq!(text_final.body["message"]["content"], text_joined);

    // 6. generate qwen35-tiny (chat_json, streamed) -> NOW carries final.message!
    let (rec_gen_chat, chat_frames) = exchange_generate(
        &socket,
        &run_dir,
        &epoch,
        15,
        "qwen35-tiny",
        CHAT_JSON,
        &json!({"messages": [{"role": "user", "content": "hi"}]}),
        json!({"max_tokens": 6, "temperature": 0.0, "return_token_ids": true}),
        true,
    );
    let chat_joined: String = chat_frames
        .iter()
        .filter(|f| f.op == "token")
        .map(|f| f.body["text"].as_str().unwrap())
        .collect();
    let chat_final = chat_frames.last().unwrap();
    assert_eq!(chat_final.op, "final");
    assert_eq!(
        chat_final.body["token_ids"],
        json!([221, 96, 83, 209, 36, 169])
    );
    assert_eq!(
        chat_final.body["message"],
        json!({"role": "assistant", "content": "\u{FFFD}\\O\u{FFFD} \u{FFFD}"})
    );
    assert_eq!(chat_final.body["message"]["content"], chat_joined);

    // 7. generate qwen35-tiny (chat_json, streamed, cancelled mid-stream)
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
    assert!(cancel_frames
        .iter()
        .any(|f| f.op == "cancel_ack" && f.body["found"] == true));
    assert_eq!(cancel_frames.last().unwrap().op, "released");
    assert_eq!(cancel_frames.last().unwrap().body["outcome"], "cancelled");

    // 8. Unload both handles + post-unload model.list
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
    assert_eq!(unload_qwen_frame.body["unloaded"], true);

    let (rec_list_empty, list_empty_frame, _) = exchange_single(
        &socket,
        &Frame::new("model.list", 19, json!({})).at(&epoch),
        None,
        None,
    );
    assert_eq!(list_empty_frame.body["models"], json!([]));

    // 9. Load qwen35-utf8-split (deterministic 3-byte UTF-8 "月\n" split across byte tokens)
    let ro_split = transport::readonly_region(&run_dir, &split_bytes).unwrap();
    let (rec_load_split, load_split_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "model.load",
            20,
            json!({
                "handle": "qwen35-utf8-split",
                "input_encoding": "chat_json",
                "backend": "cpu",
                "pins": split_pins
            }),
        )
        .at(&epoch),
        Some(&ro_split),
        Some(json!({
            "kind": "model_gguf_ro_sealed_fd",
            "byte_length": split_bytes.len(),
            "sha256": split_sha256,
        })),
    );
    assert_eq!(load_split_frame.op, "model.load");

    // 10. Streamed chat_json over 3-byte UTF-8 split ([0xE6, 0x9C, 0x88, 0x0A, EOS] -> "月", "\n", 0 U+FFFD)
    let (rec_split_stream, split_stream_frames) = exchange_generate(
        &socket,
        &run_dir,
        &epoch,
        21,
        "qwen35-utf8-split",
        CHAT_JSON,
        &json!({"messages": [{"role": "user", "content": "hi"}]}),
        json!({"max_tokens": 8, "temperature": 0.0, "return_token_ids": true}),
        true,
    );
    let split_tokens: Vec<&str> = split_stream_frames
        .iter()
        .filter(|f| f.op == "token")
        .map(|f| f.body["text"].as_str().unwrap())
        .collect();
    assert_eq!(split_tokens, vec!["月", "\n"]);
    let split_stream_final = split_stream_frames.last().unwrap();
    assert_eq!(split_stream_final.op, "final");
    assert_eq!(split_stream_final.body["token_ids"], json!(split_target));
    assert_eq!(
        split_stream_final.body["message"],
        json!({"role": "assistant", "content": "月\n"})
    );

    // 11. Non-streamed chat_json parity (stream: false -> 0 token frames, identical final.message)
    let (rec_split_whole, split_whole_frames) = exchange_generate(
        &socket,
        &run_dir,
        &epoch,
        22,
        "qwen35-utf8-split",
        CHAT_JSON,
        &json!({"messages": [{"role": "user", "content": "hi"}]}),
        json!({"max_tokens": 8, "temperature": 0.0, "return_token_ids": true}),
        false,
    );
    assert!(!split_whole_frames.iter().any(|f| f.op == "token"));
    let split_whole_final = split_whole_frames.last().unwrap();
    assert_eq!(split_whole_final.op, "final");
    assert_eq!(
        split_whole_final.body["message"],
        split_stream_final.body["message"]
    );

    // 12. Clean unload of qwen35-utf8-split
    let (rec_unload_split, unload_split_frame, _) = exchange_single(
        &socket,
        &Frame::new(
            "model.unload",
            23,
            json!({"handle": "qwen35-utf8-split", "force": false}),
        )
        .at(&epoch),
        None,
        None,
    );
    assert_eq!(unload_split_frame.body["unloaded"], true);

    let (_, shut_frame, _) = exchange_single(
        &socket,
        &Frame::new("shutdown", 24, json!({})).at(&epoch),
        None,
        None,
    );
    assert_eq!(shut_frame.op, "shutdown");
    guard.wait_success();

    let entries: Vec<(&str, &str, Value)> = vec![
        (
            "01_hello_no_budget.json",
            "(i-1) hello on device start with no gpu_budget_bytes given",
            rec_hello,
        ),
        (
            "02_stats_no_budget.json",
            "(i-2) stats on device start with no gpu_budget_bytes given",
            rec_stats,
        ),
        (
            "03_generate_unloaded_handle_refused.json",
            "(i-3) generate naming an unloaded handle -> refused unknown_model",
            rec_unloaded,
        ),
        (
            "04_load_two_handles_and_list.json",
            "(i-4) load two co-resident handles (keepsake-moon + qwen35-tiny) + model.list + stats",
            json!({
                "load_keepsake_moon": rec_load_moon,
                "load_qwen35_tiny": rec_load_qwen,
                "model_list": rec_list_two,
                "stats": rec_stats_two,
            }),
        ),
        (
            "05_generate_text_json_streamed.json",
            "(i-5) generate keepsake-moon (text_json, streamed) -> final carries message",
            rec_gen_text,
        ),
        (
            "06_generate_chat_json_streamed.json",
            "(i-6) generate qwen35-tiny (chat_json, streamed) -> final NOW carries message matching decoded token_ids",
            rec_gen_chat,
        ),
        (
            "07_generate_chat_json_streamed_cancelled.json",
            "(i-7) generate qwen35-tiny (chat_json, streamed, mid-stream cancel -> cancel_ack + released/cancelled)",
            rec_gen_cancel,
        ),
        (
            "08_model_unload_both_and_list.json",
            "(i-8) model.unload both handles + post-unload model.list",
            json!({
                "unload_keepsake_moon": rec_unload_moon,
                "unload_qwen35_tiny": rec_unload_qwen,
                "post_unload_list": rec_list_empty,
            }),
        ),
        (
            "09_load_qwen35_utf8_split.json",
            "(a13-utf8-1) load qwen35-utf8-split (chat_json, cpu, deterministic 3-byte UTF-8 sequence [0xE6,0x9C,0x88,0x0A,EOS])",
            rec_load_split,
        ),
        (
            "10_generate_chat_json_utf8_split_streamed.json",
            "(a13-utf8-2) generate qwen35-utf8-split (chat_json, stream:true) -> 5 tokens, 2 frames ('月','\\n'), 0 U+FFFD, final.message='月\\n'",
            rec_split_stream,
        ),
        (
            "11_generate_chat_json_utf8_split_non_streamed.json",
            "(a13-utf8-3) generate qwen35-utf8-split (chat_json, stream:false) -> 0 token frames, identical final.message='月\\n'",
            rec_split_whole,
        ),
        (
            "12_unload_qwen35_utf8_split.json",
            "(a13-utf8-4) model.unload qwen35-utf8-split",
            rec_unload_split,
        ),
    ];

    let mut summary_items = Vec::new();
    let mut md = String::new();
    let bin_bytes = fs::read(&bin).unwrap();
    let _ = writeln!(
        md,
        "# Recorded Wire Bytes — Engine Design Seat Answer 13 (Device Worker Talking Path + UTF-8 Split + stream=false)"
    );
    let _ = writeln!(md);
    let _ = writeln!(
        md,
        "Recorded from live `AF_UNIX` + `SCM_RIGHTS` exchanges against `{}` (`{} B`, SHA-256 `{}`).",
        executable_name(&bin),
        bin_bytes.len(),
        sha256(&bin_bytes)
    );
    let _ = writeln!(
        md,
        "Startup config (no `gpu_budget_bytes`, no `pages`): `{}` (`startup gpu_budget_bytes = {}`, `gpu_budget_configured = false`).",
        device_cfg, startup_budget
    );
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
        "startup_gpu_budget_bytes": startup_budget,
        "exchanges": summary_items,
    });
    fs::write(
        wire_dir.join("SUMMARY.json"),
        serde_json::to_string_pretty(&summary).unwrap(),
    )
    .unwrap();
    fs::write(out_root.join("RECORDED-WIRE-BYTES.md"), &md).unwrap();
    println!(
        "Recorded {} Answer 13 wire exchanges (startup_gpu_budget_bytes={}) to RECORDED-WIRE-BYTES.md and recorded_wire/ in the output folder",
        entries.len(),
        startup_budget
    );
}
