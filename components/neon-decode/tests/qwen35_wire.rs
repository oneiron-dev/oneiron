// SPDX-License-Identifier: Apache-2.0
#![cfg(feature = "qwen35")]

#[path = "../crates/neon-decode-qwen35-gguf/tests/support/tiny.rs"]
#[allow(dead_code)]
mod tiny;

use neon_decode::{client::Client, ids_sha256, sha256};
use neon_decode_qwen35_gguf::Model;
use serde_json::{json, Value};
use std::{fs::{self, File}, io::{BufRead, BufReader}, os::unix::fs::DirBuilderExt,
          path::PathBuf, process::{Child, Command, Stdio}};

const BIN: &str = env!("CARGO_BIN_EXE_neon-decode");
struct Worker { dir: PathBuf, child: Option<Child> }
impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(c) = &mut self.child { let _ = c.kill(); let _ = c.wait(); }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

// Keep the trunk and cache real. Make the head select a pair of printable
// tied maxima, or all-zero logits so the counted EOS wins at ID zero.
fn wire(eos: bool) {
    let dir = std::env::temp_dir().join(format!("qg{}-{}", std::process::id(), u8::from(eos)));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let socket = dir.join("s");
    let path = dir.join("tiny.gguf");
    let config = dir.join("q.json");
    let mut worker = Worker { dir, child: None };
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
    fs::write(&path, &data).unwrap();
    let mut cfg = json!({"pages":2, "input_encoding":"chat_json", "model_fd":0,
                         "renderer":"mini", "tokenizer":"lean"});
    fs::write(&config, cfg.to_string()).unwrap();
    let observe = Command::new(BIN).arg("observe").arg(&config)
        .stdin(File::open(&path).unwrap()).output().unwrap();
    assert!(observe.status.success(), "{}", String::from_utf8_lossy(&observe.stderr));
    cfg["pins"] = serde_json::from_slice(&observe.stdout).unwrap();
    assert_eq!(cfg["pins"]["model"], format!("sha256:{}", sha256(&data)));
    assert_eq!(cfg["pins"]["backend"], if cfg!(target_os="macos") { "metal" } else { "cpu" });
    fs::write(&config, cfg.to_string()).unwrap();
    let child = worker.child.insert(Command::new(BIN).arg("serve").arg(&config).arg(&socket)
        .stdin(File::open(&path).unwrap()).stdout(Stdio::piped()).spawn().unwrap());
    let mut ready = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut ready).unwrap();
    assert_eq!(ready.trim(), "ready");
    let client = Client::connect(&socket).unwrap();
    assert_eq!(client.hello["model"], "qwen35");
    if !eos {
        let q = Command::new(BIN).arg("qualify").arg(&config).arg(&socket).output().unwrap();
        assert!(q.status.success(), "{}", String::from_utf8_lossy(&q.stderr));
        let first: Value = serde_json::from_slice(&q.stdout).unwrap();
        assert_eq!(first["usage"]["completion_tokens"], 1);
        assert!(first.get("token_ids").is_none());
        let mut wrong = cfg["pins"].clone();
        wrong["model"] = json!(format!("sha256:{}", "a".repeat(64)));
        assert!(client.qualify(&wrong).is_err());
    }
    let chat = json!({"messages":[{"role":"user","content":"hi"}]});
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
        assert_eq!(answer["top_two_gaps"], json!([0.0,0.0,0.0]));
    }
    let mut text = String::new();
    let streamed = client.generate_with(&chat, params, None, None, true, |frame| {
        if frame.op == "token" { text.push_str(frame.body["text"].as_str().unwrap()); }
    }).unwrap();
    assert_eq!(streamed["token_ids"], answer["token_ids"]);
    assert_eq!(answer["message"]["content"], text);
    assert_eq!(streamed["message"], answer["message"]);
    client.ask("shutdown", json!({}), None).unwrap();
    assert!(worker.child.take().unwrap().wait().unwrap().success());
}

#[test]
fn observe_serve_qualify_greedy_and_counted_eos() {
    wire(false);
    wire(true);
}

#[test]
fn single_model_packed_bytes_at_most_option_matches_default() {
    let dir = std::env::temp_dir().join(format!("qg-pack-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let _guard = Worker { dir: dir.clone(), child: None };
    let path = dir.join("tiny.gguf");
    let data = tiny::tiny();
    fs::write(&path, &data).unwrap();

    // Direct API check: default packs, 0 disables packing.
    let (dev_default, _) = neon_decode::qwen35::Qwen35::load_with_options(
        File::open(&path).unwrap(),
        "cpu",
        neon_decode_qwen35_gguf::PACKED_BYTES_AT_MOST,
    )
    .unwrap();
    let (dev_zero, _) = neon_decode::qwen35::Qwen35::load_with_options(
        File::open(&path).unwrap(),
        "cpu",
        0,
    )
    .unwrap();
    assert!(dev_default.packed_bytes() > 0);
    assert_eq!(dev_zero.packed_bytes(), 0);
    assert_eq!(dev_default.resident_bytes(), dev_zero.resident_bytes());

    // Live single-model CLI serve with --packed-bytes-at-most=0 vs default.
    let cfg_path = dir.join("q.json");
    let mut cfg = json!({"pages":2, "input_encoding":"chat_json", "model_fd":0,
                         "renderer":"mini", "tokenizer":"lean"});
    fs::write(&cfg_path, cfg.to_string()).unwrap();
    let obs = Command::new(BIN)
        .args(["--packed-bytes-at-most=0", "observe"])
        .arg(&cfg_path)
        .stdin(File::open(&path).unwrap())
        .output()
        .unwrap();
    assert!(obs.status.success(), "{}", String::from_utf8_lossy(&obs.stderr));
    cfg["pins"] = serde_json::from_slice(&obs.stdout).unwrap();
    fs::write(&cfg_path, cfg.to_string()).unwrap();

    let chat = json!({"messages":[{"role":"user","content":"hi"}]});
    let params = json!({"temperature":0.0,"max_tokens":6,"return_token_ids":true});
    let mut answers = Vec::new();
    for (idx, extra) in [vec![], vec!["--packed-bytes-at-most", "0"]].into_iter().enumerate() {
        let sock = dir.join(format!("s{idx}"));
        let mut cmd = Command::new(BIN);
        cmd.args(extra)
            .arg("serve")
            .arg(&cfg_path)
            .arg(&sock)
            .stdin(File::open(&path).unwrap())
            .stdout(Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        let mut ready = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut ready).unwrap();
        assert_eq!(ready.trim(), "ready");
        let client = Client::connect(&sock).unwrap();
        let ans = client.generate(&chat, params.clone(), None).unwrap();
        client.ask("shutdown", json!({}), None).unwrap();
        assert!(child.wait().unwrap().success());
        answers.push((
            ans["token_ids"].clone(),
            ans["top_two_gaps"].clone(),
            ans["message"].clone(),
            ans["prompt_ids_sha256"].clone(),
        ));
    }
    assert_eq!(answers[0], answers[1]);
}

#[test]
fn observe_execution_option_keeps_the_pins_byte_for_byte() {
    let dir = std::env::temp_dir().join(format!("qg-exec-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let _guard = Worker { dir: dir.clone(), child: None };
    let path = dir.join("tiny.gguf");
    let data = tiny::tiny();
    fs::write(&path, &data).unwrap();
    let needed = neon_decode_qwen35_gguf::CpuPlan::new(&Model::parse(&data).unwrap(), &data)
        .unwrap()
        .packed_bytes_needed();
    let config = dir.join("q.json");
    fs::write(&config, json!({"pages":2, "input_encoding":"chat_json", "model_fd":0,
                              "renderer":"mini", "tokenizer":"lean"}).to_string()).unwrap();
    let run = |args: &[&str]| {
        let out = Command::new(BIN).args(args).arg(&config)
            .stdin(File::open(&path).unwrap()).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        out.stdout
    };

    // Without the option the output is the pins object alone, as before.
    let plain = run(&["observe"]);
    let pins: Value = serde_json::from_slice(&plain).unwrap();
    assert!(pins.get("execution").is_none() && pins.get("identity").is_none());
    for args in [&["observe", "--execution"][..], &["--execution", "observe"][..]] {
        let with: Value = serde_json::from_slice(&run(args)).unwrap();
        assert_eq!(with.as_object().unwrap().keys().collect::<Vec<_>>(), ["identity", "execution", "capabilities"]);
        assert_eq!(format!("{}\n", with["identity"]).as_bytes(), &plain[..], "{args:?}");
        let execution = &with["execution"];
        if execution["backend"] == "cpu" {
            assert_eq!(execution["cpu_packed"], true, "{execution}");
            assert_eq!(execution["packed_bytes"], json!(needed));
        }
        assert_eq!(execution["packed_bytes_needed"], json!(needed));
        assert_eq!(execution["packed_bytes_limit"], json!(neon_decode_qwen35_gguf::PACKED_BYTES_AT_MOST));
    }

    // `--packed-bytes-at-most=0`: the same pins, the unpacked CPU path.
    let zero_plain = run(&["observe", "--packed-bytes-at-most=0"]);
    assert_eq!(zero_plain, plain);
    let zero: Value = serde_json::from_slice(&run(&["observe", "--execution", "--packed-bytes-at-most=0"])).unwrap();
    assert_eq!(format!("{}\n", zero["identity"]).as_bytes(), &plain[..]);
    let execution = &zero["execution"];
    println!("observe --execution --packed-bytes-at-most=0: {execution}");
    assert_eq!(execution["packed_bytes_limit"], 0);
    assert_eq!(execution["packed_bytes_needed"], json!(needed));
    assert_eq!(execution["packed_bytes"], 0);
    if cfg!(not(target_os = "macos")) || execution["backend"] == "cpu" {
        assert_eq!(execution["backend"], "cpu");
        assert_eq!(execution["cpu_packed"], false);
        if cfg!(not(target_os = "macos")) {
            assert_eq!(execution["fallback_reason"], Value::Null);
        }
    }

    // The option belongs to observe alone.
    let socket = dir.join("never");
    for args in [&["serve", "--execution"][..], &["--execution", "qualify"][..]] {
        let out = Command::new(BIN).args(args).arg(&config).arg(&socket)
            .stdin(File::open(&path).unwrap()).output().unwrap();
        assert!(!out.status.success(), "{args:?}");
        assert!(String::from_utf8_lossy(&out.stderr).contains("--execution is only valid for observe"));
        assert!(!socket.exists());
    }
}

include!("support/cases.rs");

cases!(
    exact_memory_gguf, "qwen35_wire/exact_memory_gguf.rs",
    gguf_control_and_user_defined_tokens_are_emptied,
    gguf_prompt_gives_the_same_table,
);

cases!(
    qwen35_gguf, "qwen35_wire/qwen35_gguf.rs",
    #[ignore = "requires NEON_QWEN35_GGUF from the pinned S7 fetch"]
    real_gguf_prompt_gate,
);
