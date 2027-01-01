// SPDX-License-Identifier: Apache-2.0
//! Packed LZ4, dense and tail context on both model paths over real worker sockets.
//! A stopped reader applies backpressure while another client detaches the vault.
#![cfg(any(feature = "keepsake", feature = "qwen35"))]

#[cfg(feature = "keepsake")]
#[path = "support/fixture.rs"]
#[allow(dead_code)]
mod fixture;

#[cfg(feature = "qwen35")]
#[path = "../crates/neon-decode-qwen35-gguf/tests/support/tiny.rs"]
#[allow(dead_code)]
mod tiny;

use neon_decode::frame::Frame;
use neon_decode::index::{
    format::{SegmentHeader, CODEC_LZ4, SEG_PACKED_TEXT},
    writer::{write_tail, SegmentFiles, SegmentOptions, SegmentWriter},
};
use serde_json::{json, Value};
use std::{
    io::{ErrorKind, Read},
    time::{Duration, Instant},
};
#[path = "support/index_digest.rs"]
mod index_digest;
#[path = "support/segment.rs"]
mod layout;
#[path = "support/worker.rs"]
mod worker;
use index_digest::attach_body;
use worker::{read_answer, Worker};

#[path = "support/bindings.rs"]
mod bindings;
use bindings::{binding, word, MODE};
const PARAM_KEYS: [&str; 12] = [
    "suffix_window_bytes",
    "min_len_bytes",
    "len_ramp_bytes",
    "lookahead_bytes",
    "max_tied_hits",
    "max_hits_examined",
    "policy",
    "recency_gamma",
    "lam_max",
    "entropy_gate",
    "base",
    "uncert_scale",
];
const SCOPE_A: u64 = 0x0a;
const SCOPE_B: u64 = 0x14;
const PAGE: usize = 16384;

struct VaultFile {
    scope: u64,
    base: u64,
    kind: &'static str,
    bytes: Vec<u8>,
}

fn part(scope: u64, turns: &[(u64, &[u8])], stride: u32, codec: Option<u32>) -> Vec<VaultFile> {
    let mut options = SegmentOptions { stride, ..SegmentOptions::default() };
    if let Some(codec) = codec {
        options.flags |= SEG_PACKED_TEXT;
        options.text_codec = codec;
    }
    let used: usize = turns.iter().map(|(_, bytes)| bytes.len() + 1).sum();
    let mut writer = SegmentWriter::new(scope, 0, span_of(used) as u32, options).unwrap();
    for &(id, bytes) in turns {
        writer.push_turn(id, bytes).unwrap();
    }
    match writer.build().unwrap().write().unwrap() {
        SegmentFiles::Packed(packed) => {
            vec![VaultFile { scope, base: 0, kind: "segment", bytes: packed.file }]
        }
        SegmentFiles::Dense { segment, text } => vec![
            VaultFile { scope, base: 0, kind: "segment", bytes: segment },
            VaultFile { scope, base: 0, kind: "text", bytes: text },
        ],
    }
}

fn span_of(used: usize) -> u64 {
    used.div_ceil(PAGE).max(1) as u64 * PAGE as u64
}

fn tail(scope: u64, base: u64, turns: &[(u64, &[u8])]) -> VaultFile {
    VaultFile { scope, base, kind: "tail", bytes: write_tail(scope, base, turns).unwrap() }
}

// Keep the attachment digest valid while forcing an LZ4 offset-zero refusal on the first read.
fn corrupt_vault(turn: &[u8]) -> Vec<VaultFile> {
    let mut files = part(SCOPE_A, &[(1, turn)], 3, Some(CODEC_LZ4));
    assert_eq!(files.len(), 1);
    let data = &mut files[0].bytes;
    let h = SegmentHeader::parse(data).unwrap();
    assert!(h.is_packed());
    let layout = h.layout();
    let at = layout.packed_page_tab() as usize;
    let off = layout.packed_payload(h.n_pages) as usize + layout::le64(data, at) as usize;
    let len = layout::le32(data, at + 8) as usize;
    data[off..][..len].fill(0);
    layout::reseal(data);
    files
}

impl Worker {
    fn attach(&self, vault: &str, generation: u64, files: &[VaultFile]) -> Value {
        let regions: Vec<_> = files.iter().map(|file| self.sealed(&file.bytes)).collect();
        let mut entries: Vec<_> = files.iter().map(|f| {
            index_digest::staged(f.scope, f.base, f.kind, &f.bytes)
        }).collect();
        self.ok("index.stage", json!({"vault":vault,"files":entries}), &regions.iter().collect::<Vec<_>>());
        for item in &mut entries {
            item["carry_fd"] = json!(false);
        }
        self.ok("index.attach", attach_body(vault, generation, true, &entries), &[])
    }
}

fn done(frames: &[Frame]) -> &Value {
    let last = frames.last().unwrap();
    assert_eq!(last.op, "final", "{}", last.body);
    assert_eq!(last.body["outcome"], "done", "{}", last.body);
    &last.body
}

fn refused<'a>(frames: &'a [Frame], code: &str) -> &'a Value {
    let last = frames.last().unwrap();
    assert_eq!((last.op.as_str(), last.body["code"].as_str()), ("refused", Some(code)), "{}", last.body);
    &last.body
}

fn wait_in_flight(worker: &Worker, vault: &str) {
    let started = Instant::now();
    loop {
        let list = worker.list();
        let seen = list["generations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|g| g["vault"] == vault && g["generation"] == 1 && g["in_flight"] == 1);
        if seen {
            return;
        }
        assert!(started.elapsed() < Duration::from_secs(30), "no round in flight: {list}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[cfg(feature = "qwen35")]
fn check_echo(echo: &Value, overrides: &Value) {
    let mut defaults = json!({"suffix_window_bytes":128, "min_len_bytes":16, "len_ramp_bytes":12.0,
        "lookahead_bytes":64, "max_tied_hits":16, "max_hits_examined":256, "policy":"newest_wins",
        "recency_gamma":0.35, "lam_max":0.85, "entropy_gate":true, "base":0.45, "uncert_scale":0.55});
    for key in PARAM_KEYS {
        if let Some(value) = overrides.get(key) {
            defaults[key] = value.clone();
        }
    }
    assert_eq!(echo["exact_memory"]["params"], defaults);
    assert_eq!(echo["exact_memory"]["mode"], MODE);
}

fn check_record(record: &Value, vault: &str, generation: u64, steps: usize, mixed: usize) {
    assert_eq!(record["vault"], vault, "{record}");
    assert_eq!(record["generation"], generation, "{record}");
    assert_eq!(record["index_digest"].as_str().unwrap().len(), 64);
    assert_eq!(
        record["generations_read"],
        json!([{"generation": generation, "handle": record["handle"],
                                                    "index_digest": record["index_digest"]}]),
        "{record}"
    );
    let memory = &record["exact_memory"];
    assert_eq!(memory["mode"], MODE);
    assert_eq!(memory["logits_stage"], "post_mix");
    assert_eq!(memory["params"].as_object().unwrap().len(), 12);
    assert_eq!(memory["steps"], steps, "{record}");
    assert_eq!(memory["steps_mixed"], mixed, "{record}");
    assert!(memory["hits_examined"].as_u64().unwrap() >= mixed as u64, "{record}");
}

#[test]
fn hello_advertises_the_mode_and_its_params() {
    let worker = Worker::device();
    assert_eq!(
        worker.client.hello["capabilities"]["exact_memory"],
        json!({"modes": [MODE], "params": PARAM_KEYS})
    );
}

struct Scenario {
    handle: &'static str,
    encoding: &'static str,
    weights: fn() -> Vec<u8>,
    moon: &'static str,
    sun: &'static str,
    answers: [&'static str; 3],
}

#[cfg(feature = "keepsake")]
const TEXT: Scenario = Scenario {
    handle: "keepsake-moon",
    encoding: "text_json",
    weights: fixture::moon,
    moon: "moon",
    sun: "the sun",
    answers: [" is 月夜猫-4711.", " is 星空-0815.", " is 星-42."],
};
#[cfg(feature = "qwen35")]
const CHAT: Scenario = Scenario {
    handle: "qwen35-tiny",
    encoding: "chat_json",
    weights: tiny::tiny,
    moon: "What is the moon code?",
    sun: "What is the sun code?",
    answers: [
        "The moon code is 4711-A.",
        "The moon code is 0815-B.",
        "The sun code is 42, said the archive.",
    ],
};
fn content(body: &Value) -> &str {
    body["message"]["content"].as_str().unwrap()
}

impl Scenario {
    fn is_chat(&self) -> bool {
        self.encoding == "chat_json"
    }
    fn start(&self) -> Worker {
        let w = Worker::device();
        w.load(self.handle, self.encoding, &(self.weights)());
        w
    }

    fn rendered(&self, question: &str) -> String {
        if self.is_chat() {
            format!("user\n{question}\nassistant\n")
        } else {
            question.into()
        }
    }
    fn input(&self, question: &str) -> Vec<u8> {
        let doc = if self.is_chat() {
            json!({"messages":[{"role":"user","content":question}]})
        } else {
            json!({"text":question})
        };
        serde_json::to_vec(&doc).unwrap()
    }
    fn vault_files(&self) -> Vec<VaultFile> {
        let [a, b, sun] = self.answers;
        let packed = self.rendered(self.moon) + a;
        let dense = self.rendered(self.moon) + b;
        let extra = self.rendered(self.sun) + sun;
        let mut files = part(SCOPE_A, &[(1, packed.as_bytes())], 3, Some(CODEC_LZ4));
        files.push(tail(SCOPE_A, PAGE as u64, &[(5, extra.as_bytes())]));
        files.extend(part(SCOPE_B, &[(3, dense.as_bytes())], 3, None));
        files
    }
    fn deciding(&self) -> Value {
        if self.is_chat() {
            json!({"entropy_gate":false})
        } else {
            json!({"min_len_bytes":4,"len_ramp_bytes":1.0,"entropy_gate":false})
        }
    }
    fn body(&self, max_tokens: usize, stream: bool, index: Option<Value>) -> Value {
        let mut body = json!({"model":self.handle,"stream":stream,
                           "params":{"temperature":0,"max_tokens":max_tokens,"return_token_ids":true}});
        if let Some(index) = index {
            body["vault_index"] = index;
        }
        body
    }
    fn generate(&self, worker: &Worker, question: &str, n: usize, index: Option<Value>) -> Vec<Frame> {
        worker.exchange("generate", self.body(n, false, index), Some((&self.input(question), self.encoding)))
    }
}

fn check_grants(model: &Scenario) {
    let worker = model.start();
    let attached = worker.attach("moon", 1, &model.vault_files());
    assert_eq!(attached["generation"], 1);
    let [a, b, sun] = model.answers;
    let n = a.chars().count();
    let run = |n, index| model.generate(&worker, model.moon, n, index);
    let plain = run(n, None);
    let plain = done(&plain);
    assert_ne!(content(plain), a);
    assert!(plain.get("vault_index").is_none());
    let null = run(n, Some(Value::Null));
    assert_eq!(done(&null)["token_ids"], plain["token_ids"]);
    assert!(done(&null).get("vault_index").is_none());

    let grant = |scopes: &[u64]| binding("moon", scopes, model.deciding());
    let frames = run(n, Some(grant(&[SCOPE_A])));
    let body = done(&frames);
    assert_eq!(content(body), a);
    let record = &body["vault_index"];
    check_record(record, "moon", 1, n, n);
    assert_eq!(record["handle"], attached["handle"]);
    assert_eq!(record["index_digest"], attached["index_digest"]);
    assert_eq!(record["scopes"], json!([word(SCOPE_A)]));
    assert_eq!(record["pinned"], false);
    assert!(record["exact_memory"]["page_opens"].as_u64().unwrap() > 0);
    for scopes in [&[SCOPE_A, SCOPE_B][..], &[SCOPE_B]] {
        assert_eq!(content(done(&run(b.chars().count(), Some(grant(scopes))))), b);
    }
    let tail = model.generate(&worker, model.sun, sun.chars().count(), Some(grant(&[SCOPE_A])));
    assert_eq!(content(done(&tail)), sun);
    let defaults = run(n, Some(binding("moon", &[SCOPE_A], json!({}))));
    bindings::check_refusals(|index| {
        let frame = run(1, Some(index)).pop().unwrap();
        assert_eq!(frame.op, "refused", "{}", frame.body);
        frame.body
    });
    let absent = run(1, Some(binding("no-such-vault", &[SCOPE_A], json!({}))));
    assert_eq!(refused(&absent, "no_active_generation")["vault"], "no-such-vault");
    if model.is_chat() {
        assert_eq!(
            frames.iter().take(3).map(|f| f.op.as_str()).collect::<Vec<_>>(),
            ["accepted", "admitted", "first_token"]
        );
        assert_eq!(content(done(&defaults)), a);
        let mut pinned = grant(&[SCOPE_A]);
        pinned["generation"] = json!(1);
        assert_eq!(done(&run(n, Some(pinned.clone())))["vault_index"]["pinned"], true);
        pinned["generation"] = json!(9);
        refused(&run(1, Some(pinned)), "unknown_index");
        let eval = json!({"probes":[{"id":"p","input_encoding":"chat_json",
            "messages":[{"role":"user","content":model.moon}],"max_tokens":1}]});
        let body = json!({"model":model.handle,"logits":{"mode":"top_k","top_k":1},
                        "vault_index":binding("moon",&[SCOPE_A],json!({}))});
        let frames =
            worker.exchange("eval.run", body, Some((&serde_json::to_vec(&eval).unwrap(), "eval_json")));
        assert_eq!(refused(&frames, "unsupported_mode")["key"], "vault_index");
    } else {
        assert_eq!(content(plain), " over water.\n");
        assert_eq!(body["finish_reason"], "length");
        assert_eq!(record["exact_memory"]["params"]["min_len_bytes"], 4);
        assert_eq!(done(&defaults)["token_ids"], plain["token_ids"]);
        check_record(&done(&defaults)["vault_index"], "moon", 1, n, 0);
        let stored = model.rendered(model.moon) + a;
        worker.attach("thin", 1, &part(SCOPE_A, &[(1, stored.as_bytes())], 12, Some(CODEC_LZ4)));
        let thin = |scope| run(1, Some(binding("thin", &[scope], json!({"min_len_bytes":8}))));
        let frames = thin(SCOPE_A);
        let err = refused(&frames, "invalid_input");
        assert_eq!(err["key"], "min_len_bytes");
        assert_eq!(err["stride"], 12);
        assert!(err["detail"].as_str().unwrap().contains("12"));
        done(&thin(SCOPE_B));
        let list = worker.list();
        let generations = list["generations"].as_array().unwrap();
        assert_eq!(generations.len(), 2);
        assert!(generations.iter().all(|g| g["in_flight"] == 0));
    }
}

fn check_corrupt_page(model: &Scenario) {
    let worker = model.start();
    let answer = model.answers[0];
    let stored = model.rendered(model.moon) + answer;
    worker.attach("bad", 1, &corrupt_vault(stored.as_bytes()));
    let run = |vault: Option<&str>| {
        model.generate(
            &worker,
            model.moon,
            answer.chars().count(),
            vault.map(|v| binding(v, &[SCOPE_A], model.deciding())),
        )
    };
    let frames = run(Some("bad"));
    let error = if model.is_chat() {
        assert_eq!(
            frames.iter().map(|f| f.op.as_str()).collect::<Vec<_>>(),
            ["accepted", "admitted", "final"]
        );
        let last = &frames[2].body;
        assert_eq!(last["outcome"], "error");
        assert!(last.get("message").is_none() && last.get("token_ids").is_none());
        check_record(&last["vault_index"], "bad", 1, 0, 0);
        &last["error"]
    } else {
        assert_eq!(frames.len(), 1);
        refused(&frames, "exact_memory_failed")
    };
    assert_eq!(error["code"], "exact_memory_failed");
    assert!(error["detail"].as_str().unwrap().contains("page 0"));
    let plain = run(None);
    assert_ne!(content(done(&plain)), answer);
    if !model.is_chat() {
        assert_eq!(content(done(&plain)), " over water.\n");
    }
    worker.attach("moon", 1, &model.vault_files());
    assert_eq!(content(done(&run(Some("moon")))), answer);
}

fn check_detach(model: &Scenario, force: bool) {
    let worker = model.start();
    #[cfg(target_os = "linux")]
    let regions = worker.mapped_regions();
    let vault = if force { "force" } else { "drain" };
    let cycle = "abcdefghij".repeat(60);
    let stored = model.rendered("loop") + &cycle;
    worker.attach(vault, 1, &[tail(SCOPE_A, 0, &[(1, stored.as_bytes())])]);
    let n = 470;
    let grant = binding(vault, &[SCOPE_A], model.deciding());
    let stream = worker.send(
        "generate",
        model.body(n, true, Some(grant.clone())),
        Some((&model.input("loop"), model.encoding)),
        &[],
    );
    wait_in_flight(&worker, vault);
    let detach = worker.send("index.detach", json!({"vault":vault,"force":force}), None, &[]);
    if !force {
        detach.set_read_timeout(Some(Duration::from_millis(401))).unwrap();
        let read = (&detach).read(&mut [0]);
        assert!(
            matches!(read, Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)),
            "detach answered with its round in flight"
        );
        detach.set_read_timeout(None).unwrap();
        let list = worker.list();
        let g = &list["generations"][0];
        assert_eq!(g["generation"], 1);
        assert_eq!(g["in_flight"], 1);
        assert_eq!(g["detaching"], true);
        refused(&model.generate(&worker, "loop", 1, Some(grant)), "no_active_generation");
    }
    let frames = read_answer(&stream, "generate");
    let tokens = frames.iter().filter(|f| f.op == "token");
    if force {
        let last = frames.last().unwrap();
        assert_eq!(last.op, "final");
        assert_eq!(last.body["outcome"], "error");
        assert_eq!(last.body["error"]["code"], "index_detached");
        let streamed: String = tokens.map(|f| f.body["text"].as_str().unwrap()).collect();
        assert!(streamed.len() < n && cycle.starts_with(&streamed));
        let steps = last.body["vault_index"]["exact_memory"]["steps"].as_u64().unwrap() as usize;
        assert!((streamed.len()..=streamed.len() + 1).contains(&steps));
    } else {
        assert_eq!(content(done(&frames)), &cycle[..n]);
        if model.is_chat() {
            assert_eq!(tokens.count(), n);
        }
        check_record(&done(&frames)["vault_index"], vault, 1, n, n);
    }
    let reply = read_answer(&detach, "index.detach").pop().unwrap();
    assert_eq!(reply.op, "index.detach");
    assert_eq!(reply.body["unmapped_handles"].as_array().unwrap().len(), 1);
    assert_eq!(reply.body["cancelled_calls"], u64::from(force));
    #[cfg(target_os = "linux")]
    assert_eq!(worker.mapped_regions(), regions, "detach answered before the unmap");
    assert_eq!(worker.list()["generations"], json!([]));
}

#[cfg(feature = "keepsake")]
mod keepsake {
    use super::*;
    use neon_decode::transport;
    use std::{
        fs::{self, File},
        process::Command,
    };
    use worker::{Dir, BIN};
    #[test]
    fn a_keepsake_round_reproduces_the_stored_continuation_of_the_granted_scopes_only() {
        check_grants(&TEXT);
    }

    #[test]
    fn a_detach_without_force_waits_for_a_keepsake_round_and_answers_after_the_unmap() {
        check_detach(&TEXT, false);
    }

    #[test]
    fn a_page_that_does_not_open_ends_the_keepsake_round_with_exact_memory_failed() {
        check_corrupt_page(&TEXT);
    }

    #[test]
    fn the_table_of_the_character_tokenizer() {
        let dir = Dir::new();
        let bytes = fixture::moon();
        let model = neon_decode::keepsake::Keepsake::load_unverified(
            transport::readonly_region(&dir.0, &bytes).unwrap(),
            true,
        )
        .unwrap();
        let table = model.exact_memory_vocab().unwrap();
        assert_eq!(table.len(), model.vocab_size());
        // <unk> decodes to nothing; <s> and </s> are CONTROL: emptied (N3 b); no entry is inexact.
        assert_eq!(table.token_bytes(0), b"");
        assert_eq!(table.kind(0), neon_decode::exact_memory::EntryKind::Exact);
        assert_eq!(table.emptied_ids(), &[1, 2]);
        assert!(table.inexact_ids().is_empty());
        let ids = model.encode_text(" 月\n").unwrap();
        let entries: Vec<&[u8]> = ids[1..].iter().map(|&id| table.token_bytes(id)).collect();
        assert_eq!(entries, [b" ".as_slice(), "月".as_bytes(), b"\n"]);
        // Every byte has a BYTE token whose entry is that byte.
        for byte in 0..=255u8 {
            assert!(table.token_with_bytes(&[byte]).is_some(), "{byte}");
        }
    }

    #[test]
    fn the_single_model_worker_refuses_a_binding() {
        let dir = Dir::new();
        let bytes = fixture::moon();
        let path = dir.0.join("moon.gguf");
        fs::write(&path, &bytes).unwrap();
        let config = dir.0.join("single.json");
        let mut cfg = json!({"pages": 2, "input_encoding": "text_json", "model_fd": 0});
        fs::write(&config, cfg.to_string()).unwrap();
        let observed =
            Command::new(BIN).arg("observe").arg(&config).stdin(File::open(&path).unwrap()).output().unwrap();
        assert!(observed.status.success(), "{}", String::from_utf8_lossy(&observed.stderr));
        cfg["pins"] = serde_json::from_slice(&observed.stdout).unwrap();
        fs::write(&config, cfg.to_string()).unwrap();
        let worker = dir.launch(Command::new(BIN).stdin(File::open(&path).unwrap()), &config);
        let text = TEXT.input("moon");
        let mut body = TEXT.body(1, false, Some(binding("moon", &[SCOPE_A], json!({}))));
        body.as_object_mut().unwrap().remove("model");
        let frames = worker.exchange("generate", body, Some((&text, "text_json")));
        assert_eq!(refused(&frames, "unsupported_mode")["key"], "vault_index");
        let import = json!({"binding": "ab".repeat(32), "handle": "0".repeat(32), "op_id": 2, "generation": 0,
                            "vault_index": binding("moon", &[SCOPE_A], json!({}))});
        let frames = worker.exchange("session.import", import, None);
        assert_eq!(refused(&frames, "unsupported_mode")["key"], "vault_index");
        assert_eq!(
            worker
                .client
                .generate(&json!({"text":"moon"}), json!({"temperature":0,"max_tokens":1}), None)
                .unwrap()["outcome"],
            "done"
        );
    }
}

#[cfg(feature = "qwen35")]
mod qwen35 {
    use super::*;
    use neon_decode::frame::SNAPSHOT_V1;

    const KEY: &str = "abababababababababababababababababababababababababababababababab";
    const MOON: &str = CHAT.moon;
    const ANSWER: &str = CHAT.answers[0];
    const N: usize = ANSWER.len();

    fn create(w: &Worker, id: u64, grant: Option<Value>) -> Vec<Frame> {
        let mut body = json!({"model":CHAT.handle,"binding":KEY,"op_id":id});
        if let Some(index) = grant {
            body["vault_index"] = index;
        }
        w.exchange("session.create", body, None)
    }

    fn reply(mut events: Vec<Frame>, op: &str) -> Value {
        let frame = events.pop().unwrap();
        assert_eq!(frame.op, op, "{}", frame.body);
        frame.body
    }

    struct Session<'a> {
        worker: &'a Worker,
        handle: Value,
    }

    impl Session<'_> {
        fn fork(&self, id: u64, q: &str, point: Option<&Value>) -> Vec<Frame> {
            let n = usize::from(point.is_some());
            let body = json!({"model":CHAT.handle,"binding":KEY,"handle":self.handle,"op_id":id,
                            "generation":n,"canonical_messages":n,"expected":point});
            self.worker.exchange("session.fork", body, Some((&CHAT.input(q), "chat_json")))
        }
        fn generate(&self, id: u64, q: &str, n: usize, update: Option<Value>, branch: &Value) -> Vec<Frame> {
            let mut body = CHAT.body(n, false, update);
            body["session"] = json!({"handle":self.handle,"binding":KEY,"branch":branch,"op_id":id});
            self.worker.exchange("session.generate", body, Some((&CHAT.input(q), "chat_json")))
        }
        fn turn(&self, id: u64, q: &str, n: usize, update: Option<Value>) -> Vec<Frame> {
            let forked = reply(self.fork(id, q, None), "session.fork");
            self.generate(id + 1, q, n, update, &forked["branch"])
        }
        fn ask(&self, op: &str, id: u64, mut body: Value, input: Option<&[u8]>) -> Value {
            body["model"] = json!(CHAT.handle);
            body["binding"] = json!(KEY);
            body["handle"] = self.handle.clone();
            body["op_id"] = json!(id);
            body["generation"] = json!(0);
            self.worker.client.ask(op, body, input).unwrap().0
        }
        fn publish(&self, id: u64, point: &Value) {
            let body = json!({"staged":point["digest"],"publish":true});
            assert_eq!(self.ask("session.checkpoint", id, body, None)["generation"], 1);
        }
    }

    #[test]
    fn sessionless_rounds_reproduce_the_stored_continuation_of_the_granted_scopes_only() {
        check_grants(&CHAT);
    }

    #[test]
    fn a_page_that_does_not_open_ends_the_round_with_exact_memory_failed() {
        check_corrupt_page(&CHAT);
    }

    #[test]
    fn a_detach_without_force_waits_for_the_running_round_and_answers_after_the_unmap() {
        check_detach(&CHAT, false);
    }

    #[test]
    fn a_forced_detach_cancels_the_running_round_with_index_detached() {
        check_detach(&CHAT, true);
    }

    #[test]
    fn a_session_binds_at_its_open_and_its_params_change_by_update() {
        let w = CHAT.start();
        w.attach("moon", 1, &CHAT.vault_files());
        w.attach("thin", 1, &part(SCOPE_A, &[(1, CHAT.rendered(MOON).as_bytes())], 12, Some(CODEC_LZ4)));
        let open =
            || reply(create(&w, 1, Some(binding("moon", &[SCOPE_A], CHAT.deciding()))), "session.create");
        let first = open();
        let echo = &first["vault_index"];
        check_echo(echo, &CHAT.deciding());
        assert_eq!(echo["vault"], "moon");
        assert_eq!(echo["pinned"], false);
        assert_eq!(echo["generation"], Value::Null);
        assert_eq!(echo["scopes"], json!([word(SCOPE_A)]));
        assert_eq!(echo["read_at_open"]["generation"], 1);
        assert_eq!(open()["handle"], first["handle"]);
        let s = Session { worker: &w, handle: first["handle"].clone() };
        let baseline = CHAT.generate(&w, MOON, N, None);
        let plain = &done(&baseline)["token_ids"];
        let turn = |id, update| s.turn(id, MOON, N, update);
        let frames = turn(10, None);
        assert_eq!(content(done(&frames)), ANSWER);
        check_record(&done(&frames)["vault_index"], "moon", 1, N, N);
        let sun = s.turn(12, CHAT.sun, CHAT.answers[2].len(), None);
        assert_eq!(content(done(&sun)), CHAT.answers[2]);
        let params = |values| json!({"exact_memory":{"params":values}});
        let muted = turn(14, Some(params(json!({"min_len_bytes":64}))));
        let body = done(&muted);
        assert_eq!(&body["token_ids"], plain);
        check_record(&body["vault_index"], "moon", 1, N, 0);
        assert_eq!(body["vault_index"]["exact_memory"]["params"]["min_len_bytes"], 64);
        assert_eq!(&done(&turn(16, None))["token_ids"], plain);
        let back = binding("moon", &[SCOPE_A], json!({"min_len_bytes":16}));
        assert_eq!(content(done(&turn(18, Some(back)))), ANSWER);
        for (id, update, code, key) in [
            (20, params(json!({"bogus":1})), "unknown_param", "bogus"),
            (22, params(json!({"scopes":[word(SCOPE_B)]})), "unknown_param", "scopes"),
            (24, params(json!({"min_len_bytes":2})), "invalid_input", "min_len_bytes"),
            (26, json!({"exact_memory":{"mode":"csm8_cursor_mix_v1_text"}}), "unsupported_mode", "mode"),
            (28, json!({"vault":"thin"}), "invalid_request", "vault"),
            (30, json!({"scopes":[word(SCOPE_A),word(SCOPE_B)]}), "invalid_request", "scopes"),
            (32, json!({"generation":1}), "invalid_request", "generation"),
        ] {
            assert_eq!(refused(&s.turn(id, MOON, 1, Some(update)), code)["key"], key);
        }
        assert_eq!(content(done(&turn(34, None))), ANSWER);

        let short = json!({"min_len_bytes":8});
        let refused_open = create(&w, 2, Some(binding("thin", &[SCOPE_A], short.clone())));
        let thin = reply(create(&w, 3, Some(binding("thin", &[SCOPE_A], json!({})))), "session.create");
        let thin = Session { worker: &w, handle: thin["handle"].clone() };
        for frames in [refused_open, thin.turn(40, MOON, 1, Some(params(short)))] {
            let error = refused(&frames, "invalid_input");
            assert_eq!(error["key"], "min_len_bytes");
            assert_eq!(error["stride"], 12);
        }
        let unbound = reply(create(&w, 4, None), "session.create");
        assert!(unbound.get("vault_index").is_none());
        let unbound = Session { worker: &w, handle: unbound["handle"].clone() };
        let frames = unbound.turn(42, MOON, 1, Some(params(json!({}))));
        assert_eq!(refused(&frames, "invalid_request")["key"], "vault_index");
        assert_eq!(&done(&unbound.turn(44, MOON, N, None))["token_ids"], plain);

        // Following sessions survive detach. They can resume only on a new active generation.
        assert_eq!(w.ok("index.detach", json!({"vault":"moon"}), &[])["dropped_pinned_sessions"], 0);
        let frames = turn(50, None);
        assert_eq!(frames.len(), 1);
        let none = refused(&frames, "no_active_generation");
        assert_eq!(none["vault"], "moon");
        assert_eq!(none["session_id"], s.handle);
        w.attach("moon", 2, &CHAT.vault_files());
        let resumed = turn(52, None);
        assert_eq!(content(done(&resumed)), ANSWER);
        assert_eq!(done(&resumed)["vault_index"]["generation"], 2);
        refused(&create(&w, 5, Some(binding("nowhere", &[SCOPE_A], json!({})))), "no_active_generation");
    }

    fn pinned(worker: &Worker) -> u64 {
        worker.list()["generations"][0]["pinned_sessions"].as_u64().unwrap()
    }

    fn check_pin(echo: &Value) {
        assert_eq!(echo["generation"], 1);
        assert_eq!(echo["pinned"], true);
        check_echo(echo, &CHAT.deciding());
    }

    fn pinned_session(w: &Worker) -> Session<'_> {
        w.attach("pin", 1, &CHAT.vault_files());
        let mut grant = binding("pin", &[SCOPE_A], CHAT.deciding());
        grant["generation"] = json!(1);
        let opened = reply(create(w, 1, Some(grant)), "session.create");
        check_pin(&opened["vault_index"]);
        assert_eq!(pinned(w), 1);
        Session { worker: w, handle: opened["handle"].clone() }
    }

    #[test]
    fn a_forced_detach_ends_a_pinned_session_with_index_detached() {
        let w = CHAT.start();
        let s = pinned_session(&w);
        assert_eq!(content(done(&s.turn(10, MOON, N, None))), ANSWER);
        assert_eq!(pinned(&w), 1);
        let busy = w.refused("index.detach", json!({"vault":"pin","force":false}), &[]);
        assert_eq!(busy["pinned_sessions"], 1);
        assert_eq!(busy["code"], "index_busy");
        let detached = w.ok("index.detach", json!({"vault":"pin","force":true}), &[]);
        assert_eq!(detached["dropped_pinned_sessions"], 1);
        let fork = s.fork(12, MOON, None);
        let ended = refused(&fork, "index_detached");
        assert_eq!(ended["vault"], "pin");
        assert_eq!(ended["generation"], 1);
        refused(&s.generate(13, MOON, N, None, &json!("0".repeat(32))), "index_detached");
        assert_eq!(w.list()["generations"], json!([]));
    }

    #[test]
    fn a_fork_of_a_pinned_session_holds_its_own_pin_and_a_drop_releases_every_pin() {
        let w = CHAT.start();
        let s = pinned_session(&w);
        assert!(reply(s.fork(10, MOON, None), "session.fork")["branch"].is_string());
        assert_eq!(pinned(&w), 2);
        let next = reply(s.fork(12, MOON, None), "session.fork");
        check_pin(&next["vault_index"]);
        assert_eq!(pinned(&w), 2, "new fork replaces the previous pin");
        let frames = s.generate(13, MOON, N, None, &next["branch"]);
        assert_eq!(content(done(&frames)), ANSWER);
        assert_eq!(done(&frames)["vault_index"]["pinned"], true);
        assert_eq!(pinned(&w), 1);
        reply(s.fork(14, MOON, None), "session.fork");
        assert_eq!(pinned(&w), 2);
        let busy = w.refused("index.detach", json!({"vault":"pin"}), &[]);
        assert_eq!(busy["code"], "index_busy");
        assert_eq!(busy["pinned_sessions"], 2);
        w.ok("session.drop", json!({"model":CHAT.handle,"binding":KEY,"handle":s.handle,"op_id":16}), &[]);
        assert_eq!(pinned(&w), 0);
        assert_eq!(w.ok("index.detach", json!({"vault":"pin"}), &[])["dropped_pinned_sessions"], 0);
        assert_eq!(w.list()["generations"], json!([]));
    }

    #[test]
    fn an_imported_session_reads_the_vault_again_with_the_restated_grant() {
        let w = CHAT.start();
        w.attach("moon", 1, &CHAT.vault_files());
        let grant = || binding("moon", &[SCOPE_A], CHAT.deciding());
        let open = |id, index| Session {
            worker: &w,
            handle: reply(create(&w, id, index), "session.create")["handle"].clone(),
        };
        let first = open(1, Some(grant()));
        let staged =
            first.ask("session.append", 2, json!({"base":null,"head":"turn-one"}), Some(&CHAT.input(MOON)));
        assert!(staged["staged_tokens"].as_u64().unwrap() > 0);
        let point = first.ask("session.suffix_commit", 3, json!({}), None)["staged"].clone();
        first.publish(4, &point);
        let export = json!({"model":CHAT.handle,"binding":KEY,"handle":first.handle,"op_id":5,"generation":1,"checkpoint":point});
        let (receipt, payload) = w.client.ask("session.export", export, None).unwrap();
        let payload = payload.unwrap();
        assert!(receipt.get("vault_index").is_none());
        assert!(
            !payload.windows(11).any(|w| w == b"vault_index") && !payload.windows(4).any(|w| w == b"moon")
        );
        let second = open(7, None);
        let import = |index: Value| {
            let mut request = json!({"model":CHAT.handle,"binding":KEY,"handle":second.handle,
                                   "op_id":2,"generation":0,"vault_index":index});
            for key in ["checkpoint", "snapshot_sha256", "snapshot_bytes"] {
                request[key] = receipt[key].clone();
            }
            w.exchange("session.import", request, Some((&payload, SNAPSHOT_V1)))
        };
        let bad = import(binding("moon", &[SCOPE_A], json!({"bogus":1})));
        assert_eq!(refused(&bad, "unknown_param")["key"], "bogus");
        let imported = reply(import(grant()), "session.import");
        assert_eq!(imported["staged"], point);
        check_echo(&imported["vault_index"], &CHAT.deciding());
        assert_eq!(reply(import(grant()), "session.import")["vault_index"], imported["vault_index"]);
        let other = import(binding("moon", &[SCOPE_B], CHAT.deciding()));
        assert_eq!(refused(&other, "invalid_request")["key"], "scopes");
        second.publish(3, &point);
        let forked = reply(second.fork(4, MOON, Some(&point)), "session.fork");
        assert_eq!(forked["frontier_tokens"], point["frontier_tokens"]);
        assert_eq!(forked["vault_index"]["vault"], "moon");
        let frames = second.generate(5, MOON, N, None, &forked["branch"]);
        assert_eq!(content(done(&frames)), ANSWER);
        check_record(&done(&frames)["vault_index"], "moon", 1, N, N);
    }
}
