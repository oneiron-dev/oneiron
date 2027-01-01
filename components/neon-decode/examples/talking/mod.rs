// SPDX-License-Identifier: Apache-2.0
//! Talking-path transcripts for the device and streaming wire checks.
use crate::{
    fixture,
    recording::{exchange_single, executable_name, wire_record_frame, Recording},
    tiny,
};
use neon_decode::{
    frame::{self, Frame, CHAT_JSON, TEXT_JSON},
    sha256, transport,
};
use serde_json::{json, Value};
use std::{fmt::Write, fs, os::unix::net::UnixStream};

pub struct Split {
    pub bytes: Vec<u8>,
    pub target: [u32; 5],
}

struct Session {
    recording: Recording,
    epoch: String,
}

struct Model<'a> {
    bytes: &'a [u8],
    handle: &'static str,
    encoding: &'static str,
    pins: Value,
}

#[derive(PartialEq)]
enum Delivery {
    Stream,
    Whole,
    CancelAfterToken,
}

impl Session {
    fn observe<'a>(
        &self,
        id: u64,
        handle: &'static str,
        encoding: &'static str,
        bytes: &'a [u8],
    ) -> Model<'a> {
        let file = transport::readonly_region(&self.recording.run_dir, bytes).unwrap();
        let mut body = json!({"input_encoding":encoding, "observe_only":true});
        if encoding == CHAT_JSON {
            body["backend"] = json!("cpu");
        }
        let request = Frame::new("model.load", id, body).at(&self.epoch);
        let (_, response, fd) = exchange_single(&self.recording.socket, &request, Some(&file), None);
        assert!(fd.is_none());
        assert_eq!(response.op, "model.load");
        Model { bytes, handle, encoding, pins: response.body["identity"].clone() }
    }

    fn load(&self, id: u64, model: &Model<'_>) -> Value {
        let file = transport::readonly_region(&self.recording.run_dir, model.bytes).unwrap();
        let request = Frame::new(
            "model.load",
            id,
            json!({
                "handle":model.handle, "input_encoding": model.encoding,
                "backend": if model.encoding == CHAT_JSON { "cpu" } else { "auto" }, "pins":model.pins,
            }),
        )
        .at(&self.epoch);
        let meta = json!({
            "kind":"model_gguf_ro_sealed_fd", "byte_length":model.bytes.len(), "sha256":sha256(model.bytes),
        });
        let (record, response, fd) =
            exchange_single(&self.recording.socket, &request, Some(&file), Some(meta));
        assert!(fd.is_none());
        assert_eq!(response.op, "model.load");
        assert_eq!(response.body["handle"], model.handle);
        record
    }

    fn unload(&self, id: u64, model: &Model<'_>) -> Value {
        let request =
            Frame::new("model.unload", id, json!({"handle":model.handle,"force":false})).at(&self.epoch);
        let (record, response, fd) = exchange_single(&self.recording.socket, &request, None, None);
        assert!(fd.is_none());
        assert_eq!(response.op, "model.unload");
        assert_eq!(response.body["unloaded"], true);
        record
    }

    fn generate(
        &self,
        id: u64,
        handle: &str,
        encoding: &str,
        payload: &Value,
        params: Value,
        delivery: Delivery,
    ) -> (Value, Vec<Frame>) {
        let bytes = serde_json::to_vec(payload).unwrap();
        let file = transport::region(&self.recording.run_dir, &bytes).unwrap();
        let request = Frame::new(
            "generate",
            id,
            json!({
                "model":handle, "input":frame::region(id, bytes.len() as u64, encoding),
                "params":params, "stream":delivery != Delivery::Whole,
            }),
        )
        .at(&self.epoch);
        let meta = json!({"encoding":encoding,"byte_length":bytes.len(),"sha256":sha256(&bytes),"payload_json":payload});
        let mut record =
            json!({"request":wire_record_frame(&frame::encode(&request).unwrap(),&request,Some(meta))});
        let stream = UnixStream::connect(&self.recording.socket).unwrap();
        transport::send(&stream, &request, Some(&file)).unwrap();
        let mut responses = Vec::new();
        let mut frames = Vec::new();
        loop {
            let (raw, frame, fd) = transport::recv_raw(&stream).unwrap().unwrap();
            assert!(fd.is_none());
            let terminal = matches!(frame.op.as_str(), "final" | "released" | "refused");
            responses.push(wire_record_frame(&raw, &frame, None));
            if delivery == Delivery::CancelAfterToken
                && frame.op == "token"
                && record.get("cancel_request").is_none()
            {
                let cancel = Frame::new("cancel", id, json!({}));
                transport::send(&stream, &cancel, None).unwrap();
                record["cancel_request"] = wire_record_frame(&frame::encode(&cancel).unwrap(), &cancel, None);
                record["cancel_sent_after_response_index"] = json!(frames.len());
            }
            frames.push(frame);
            if terminal {
                break;
            }
        }
        if delivery == Delivery::CancelAfterToken {
            assert!(record.get("cancel_request").is_some(), "stream finished before cancel could be sent");
        }
        record["responses"] = Value::Array(responses);
        (record, frames)
    }

    fn list(&self, id: u64, count: usize) -> Value {
        let request = Frame::new("model.list", id, json!({})).at(&self.epoch);
        let (record, response, fd) = exchange_single(&self.recording.socket, &request, None, None);
        assert!(fd.is_none());
        assert_eq!(response.op, "model.list");
        assert_eq!(response.body["models"].as_array().unwrap().len(), count);
        record
    }
}

fn tokens(frames: &[Frame]) -> Vec<&str> {
    frames.iter().filter(|f| f.op == "token").map(|f| f.body["text"].as_str().unwrap()).collect()
}

fn final_message<'a>(frames: &'a [Frame], handle: &str, text: &str) -> &'a Value {
    let last = frames.last().unwrap();
    assert_eq!(last.op, "final");
    assert_eq!(last.body["outcome"], "done");
    assert_eq!(last.body["model"], handle);
    assert_eq!(last.body["message"], json!({"role":"assistant","content":text}));
    &last.body
}

pub fn record(titles: &[&str], split: Option<Split>) {
    let device_cfg = json!({"mode": "device"});
    let answer = if split.is_some() { 13 } else { 11 };
    let recording = Recording::start(answer, "device_no_budget.json", &device_cfg);
    let (hello, frame, fd) =
        exchange_single(&recording.socket, &Frame::new("hello", 1, json!({})), None, None);
    assert!(fd.is_none());
    assert_eq!(frame.op, "hello");
    assert_eq!(frame.body["mode"], "device");
    assert_eq!(frame.body["models"], json!([]));
    let boot = &frame.body["stats"];
    assert_eq!(boot["gpu_budget_configured"], false);
    assert_eq!(boot["gpu_bytes"], 0);
    assert_eq!(boot["pages_limit"], Value::Null);
    let startup_budget = boot["gpu_budget_bytes"].as_u64().unwrap();
    assert!(startup_budget > 0);
    let mut session = Session { recording, epoch: frame.epoch.unwrap() };

    let stats = |id| {
        let request = Frame::new("stats", id, json!({}));
        let (record, response, fd) = exchange_single(&session.recording.socket, &request, None, None);
        assert!(fd.is_none());
        assert_eq!(response.op, "stats");
        (record, response.body)
    };
    let (initial, body) = stats(2);
    assert_eq!(body["gpu_budget_bytes"], startup_budget);
    assert_eq!(body["gpu_free_bytes"], startup_budget);
    assert_eq!(body["gpu_budget_configured"], false);
    assert_eq!(body["loaded_models"], 0);
    assert_eq!(body["pages_limit"], Value::Null);

    let text = json!({"text":"moon"});
    let chat = json!({"messages":[{"role":"user","content":"hi"}]});
    let (unloaded, refused) =
        session.generate(3, "not-loaded-handle", TEXT_JSON, &text, json!({"max_tokens":4}), Delivery::Stream);
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].op, "refused");
    assert_eq!(refused[0].body["code"], "unknown_model");

    let moon_bytes = fixture::moon();
    let qwen_bytes = tiny::tiny();
    let moon = session.observe(4, "keepsake-moon", TEXT_JSON, &moon_bytes);
    let qwen = session.observe(5, "qwen35-tiny", CHAT_JSON, &qwen_bytes);
    let extra = split
        .as_ref()
        .map(|split| (session.observe(6, "qwen35-utf8-split", CHAT_JSON, &split.bytes), split.target));

    let load_moon = session.load(10, &moon);
    let load_qwen = session.load(11, &qwen);
    let list = session.list(12, 2);
    let (stats_two, body) = stats(13);
    assert_eq!(body["loaded_models"], 2);
    assert_eq!(body["gpu_bytes"].as_u64().unwrap(), (moon_bytes.len() + qwen_bytes.len()) as u64);

    let (text_record, frames) = session.generate(
        14,
        moon.handle,
        moon.encoding,
        &text,
        json!({"max_tokens":32,"return_token_ids":true}),
        Delivery::Stream,
    );
    let body = final_message(&frames, moon.handle, " over water.\n月夜猫。\n");
    assert_eq!(body["message"]["content"], tokens(&frames).concat());

    let params = |n| json!({"max_tokens":n,"temperature":0.0,"return_token_ids":true});
    let (chat_record, frames) =
        session.generate(15, qwen.handle, qwen.encoding, &chat, params(6), Delivery::Stream);
    let body = final_message(&frames, qwen.handle, "\u{FFFD}\\O\u{FFFD} \u{FFFD}");
    assert_eq!(body["token_ids"], json!([221, 96, 83, 209, 36, 169]));
    assert_eq!(body["message"]["content"], tokens(&frames).concat());

    let (cancel_record, frames) = session.generate(
        16,
        qwen.handle,
        qwen.encoding,
        &chat,
        json!({"max_tokens":256,"temperature":0.0}),
        Delivery::CancelAfterToken,
    );
    assert!(
        frames.iter().any(|f| f.op == "cancel_ack" && f.body["found"] == true),
        "expected cancel_ack with found=true; got ops: {:?}",
        frames.iter().map(|f| f.op.as_str()).collect::<Vec<_>>()
    );
    let last = frames.last().unwrap();
    assert_eq!(last.op, "released");
    assert_eq!(last.body["outcome"], "cancelled");
    let unload_moon = session.unload(17, &moon);
    let unload_qwen = session.unload(18, &qwen);

    let mut entries = vec![
        ("01_hello_no_budget.json", hello),
        ("02_stats_no_budget.json", initial),
        ("03_generate_unloaded_handle_refused.json", unloaded),
        (
            "04_load_two_handles_and_list.json",
            json!({
                "load_keepsake_moon":load_moon, "load_qwen35_tiny":load_qwen, "model_list":list, "stats":stats_two,
            }),
        ),
        ("05_generate_text_json_streamed.json", text_record),
        ("06_generate_chat_json_streamed.json", chat_record),
        ("07_generate_chat_json_streamed_cancelled.json", cancel_record),
        (
            "08_model_unload_both_and_list.json",
            json!({
                "unload_keepsake_moon":unload_moon, "unload_qwen35_tiny":unload_qwen, "post_unload_list":session.list(19,0),
            }),
        ),
    ];
    if let Some((model, target)) = extra {
        let load = session.load(20, &model);
        let (stream, pieces) =
            session.generate(21, model.handle, model.encoding, &chat, params(8), Delivery::Stream);
        let (whole, silent) =
            session.generate(22, model.handle, model.encoding, &chat, params(8), Delivery::Whole);
        assert_eq!(tokens(&pieces), ["月", "\n"]);
        assert!(tokens(&silent).is_empty());
        for frames in [&pieces, &silent] {
            let body = final_message(frames, model.handle, "月\n");
            assert_eq!(body["token_ids"], json!(target));
        }
        entries.extend([
            ("09_load_qwen35_utf8_split.json", load),
            ("10_generate_chat_json_utf8_split_streamed.json", stream),
            ("11_generate_chat_json_utf8_split_non_streamed.json", whole),
            ("12_unload_qwen35_utf8_split.json", session.unload(23, &model)),
        ]);
    }
    let Session { ref mut recording, epoch } = session;
    recording.shutdown(&epoch, if split.is_some() { 24 } else { 20 });
    assert_eq!(titles.len(), entries.len());
    let bin = &recording.bin;
    let out_root = &recording.out_root;
    let wire_dir = &recording.wire_dir;
    let mut summary_items = Vec::new();
    let mut md = String::new();
    let bin_bytes = fs::read(bin).unwrap();
    let suffix = if split.is_some() { " + UTF-8 Split + stream=false" } else { "" };
    let _ = writeln!(
        md,
        "# Recorded Wire Bytes — Engine Design Seat Answer {answer} (Device Worker Talking Path{suffix})"
    );
    let _ = writeln!(md);
    let _ = writeln!(
        md,
        "Recorded from live `AF_UNIX` + `SCM_RIGHTS` exchanges against `{}` (`{} B`, SHA-256 `{}`).",
        executable_name(bin),
        bin_bytes.len(),
        sha256(&bin_bytes)
    );
    let budget = if split.is_some() {
        format!(" (`startup gpu_budget_bytes = {startup_budget}`, `gpu_budget_configured = false`)")
    } else {
        String::new()
    };
    let _ = writeln!(md, "Startup config (no `gpu_budget_bytes`, no `pages`): `{device_cfg}`{budget}.");
    let _ = writeln!(md);

    for ((filename, payload), title) in entries.iter().zip(titles) {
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

    let mut summary = json!({
        "binary": executable_name(bin),
        "binary_bytes": bin_bytes.len(),
        "binary_sha256": sha256(&bin_bytes),
        "epoch": epoch,
    });
    if split.is_some() {
        summary["startup_gpu_budget_bytes"] = json!(startup_budget);
    }
    summary["exchanges"] = Value::Array(summary_items);
    fs::write(wire_dir.join("SUMMARY.json"), serde_json::to_string_pretty(&summary).unwrap()).unwrap();
    fs::write(out_root.join("RECORDED-WIRE-BYTES.md"), &md).unwrap();
    if split.is_some() {
        println!(
        "Recorded {} Answer 13 wire exchanges (startup_gpu_budget_bytes={}) to RECORDED-WIRE-BYTES.md and recorded_wire/ in the output folder",
        entries.len(),
        startup_budget
    );
    } else {
        println!(
        "Recorded {} Answer 11 talking-path wire exchanges to RECORDED-WIRE-BYTES.md and recorded_wire/ in the output folder",
        entries.len()
    );
    }
}

fn write_exchange_md(md: &mut String, label: &str, obj: &Value, filename: &str) {
    let req = &obj["request"];
    let _ = writeln!(md, "### {label}");
    let _ = writeln!(md, "- Request wire ({} B, SHA-256 `{}`):", req["frame_bytes"], req["wire_sha256"]);
    let _ = writeln!(md, "  - `header_be_u64_hex`: `{}`", req["header_be_u64_hex"].as_str().unwrap());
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
        let _ = writeln!(md, "  - `header_be_u64_hex`: `{}`", creq["header_be_u64_hex"].as_str().unwrap());
        let _ = writeln!(md, "  - `json_utf8`: `{}`", creq["json_utf8"].as_str().unwrap());
    }
    for (idx, resp) in obj["responses"].as_array().unwrap().iter().enumerate() {
        let _ = writeln!(
            md,
            "- Response[{idx}] `{}` ({} B, SHA-256 `{}`):",
            resp["parsed"]["op"].as_str().unwrap(),
            resp["frame_bytes"],
            resp["wire_sha256"]
        );
        let _ = writeln!(md, "  - `header_be_u64_hex`: `{}`", resp["header_be_u64_hex"].as_str().unwrap());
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
        let _ = writeln!(md, "```json\n{}\n```", serde_json::to_string_pretty(&resp["parsed"]).unwrap());
    }
}
