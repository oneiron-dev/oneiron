// SPDX-License-Identifier: Apache-2.0
//! The exact memory `csm8_cursor_mix_v2_text` end to end: the device worker started as its own process and
//! driven over its Unix socket. Each vault is written with the index's own writer (scope A: a packed part,
//! form A with LZ4, and a tail; scope B: a dense pair, form B), staged by descriptor and attached by digest.
//! A request that binds the vault (`vault_index`, wire v3) reproduces the stored continuation where the same
//! request without the binding gives the model's own tokens. Both model paths run: the keepsake
//! (`--features keepsake`) and Qwen3.5 (`--features qwen35`), each with its fixture model.
//!
//! The rounds whose detach must wait are held by the socket: a streamed answer that the test does not read
//! fills the connection's buffer, so the worker's writer blocks and the round stays in flight until the test
//! reads on.
#![cfg(any(feature = "keepsake", feature = "qwen35"))]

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
    frame::{self, Frame},
    index::{
        format::{SegmentHeader, CODEC_LZ4, SEG_PACKED_TEXT},
        writer::{write_tail, SegmentFiles, SegmentOptions, SegmentWriter},
        xxh64::Xxh64,
    },
    transport,
};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader, ErrorKind, Read},
    os::unix::{fs::DirBuilderExt, net::UnixStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

const BIN: &str = env!("CARGO_BIN_EXE_neon-decode");
const MODE: &str = "csm8_cursor_mix_v2_text";
/// The 12 keys of the rule page's table 4.2, in its order (the test's own spelling).
const PARAM_KEYS: [&str; 12] = [
    "suffix_window_bytes", "min_len_bytes", "len_ramp_bytes", "lookahead_bytes", "max_tied_hits",
    "max_hits_examined", "policy", "recency_gamma", "lam_max", "entropy_gate", "base", "uncert_scale",
];
const SCOPE_A: u64 = 0x0a;
const SCOPE_B: u64 = 0x14;
const PAGE: usize = 16384;
const REQUEST: u64 = 3;

fn word(scope: u64) -> String {
    format!("{scope:016x}")
}

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "nd-em-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// One file of a vault as the writer gives it.
struct VaultFile {
    scope: u64,
    base: u64,
    kind: &'static str,
    bytes: Vec<u8>,
}

/// One segment of `scope` at base 0 holding `turns` (ascending ids), stride `stride`: form A with `codec`, or
/// form B (the segment and its dense text) with `None`.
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
        SegmentFiles::Packed(packed) => vec![VaultFile { scope, base: 0, kind: "segment", bytes: packed.file }],
        SegmentFiles::Dense { segment, text } => vec![
            VaultFile { scope, base: 0, kind: "segment", bytes: segment },
            VaultFile { scope, base: 0, kind: "text", bytes: text },
        ],
    }
}

/// The span a part of `used` bytes of records takes: whole pages, at least one.
fn span_of(used: usize) -> u64 {
    used.div_ceil(PAGE).max(1) as u64 * PAGE as u64
}

fn tail(scope: u64, base: u64, turns: &[(u64, &[u8])]) -> VaultFile {
    VaultFile { scope, base, kind: "tail", bytes: write_tail(scope, base, turns).unwrap() }
}

/// A packed part whose page 0 does not open at read time but which passes every attach-time check: the
/// page's stored payload is zeroed (an LZ4 sequence of offset 0, which no decoder takes), and the header's
/// XXH64 digest is computed again over items 1 to 13 and 14a to 14c as the layout page says.
fn with_corrupt_first_page(mut file: Vec<u8>) -> Vec<u8> {
    let header = SegmentHeader::parse(&file).unwrap();
    assert!(header.is_packed());
    let layout = header.layout();
    let n_pages = header.n_pages as usize;
    let u64_at = |file: &[u8], at: usize| u64::from_le_bytes(file[at..at + 8].try_into().unwrap());
    let entry = layout.packed_page_tab() as usize;
    let (off, len) = (u64_at(&file, entry) as usize, u32::from_le_bytes(file[entry + 8..entry + 12].try_into().unwrap()));
    let payload_at = layout.packed_payload(header.n_pages) as usize;
    file[payload_at + off..payload_at + off + len as usize].fill(0);
    let sub = layout.v21_file_bytes as usize;
    let payload_bytes = u64_at(&file, sub + 8) as usize;
    let mut digest = Xxh64::new();
    for range in [16..24, 24..32, 12..16, 8..12, 32..112] {
        digest.update(&file[range]);
    }
    let (pages, turns, anchors, blocks) = (n_pages as u64, u64::from(header.n_turns), u64::from(header.n_anchors),
                                           u64::from(header.n_blocks));
    let mut items = vec![(Some(layout.page_tab), 16 * pages), (Some(layout.turn_tab), 16 * turns),
                         (Some(layout.anchors), 4 * anchors)];
    items.extend([(layout.blkmax, 4 * blocks), (layout.fence, 12 * blocks), (layout.head4, 4 * anchors),
                  (layout.head8, 8 * anchors), (layout.tag8, anchors)]);
    for (at, len) in items {
        if let Some(at) = at {
            digest.update(&file[at as usize..(at + len) as usize]);
        }
    }
    digest.update(&file[sub..layout.packed_page_tab() as usize + 16 * n_pages]);
    digest.update(&file[payload_at..payload_at + payload_bytes]);
    let digest = digest.finish();
    file[112..120].copy_from_slice(&digest.to_le_bytes());
    file
}

/// The vault of one packed LZ4 part in scope A holding `turn`, its page 0 corrupt.
fn corrupt_vault(turn: &[u8]) -> Vec<VaultFile> {
    let mut files = part(SCOPE_A, &[(1, turn)], 3, Some(CODEC_LZ4));
    assert_eq!(files.len(), 1);
    files[0].bytes = with_corrupt_first_page(std::mem::take(&mut files[0].bytes));
    files
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn entry(file: &VaultFile) -> Value {
    json!({"scope": word(file.scope), "base": word(file.base), "kind": file.kind, "bytes": file.bytes.len(),
           "sha256": sha(&file.bytes)})
}

/// The canonical digest of a file list (answer 22, point 3), from the test's own spelling of the form.
fn digest_of(files: &[VaultFile]) -> String {
    let mut sorted: Vec<(u64, u64, u8, u64, [u8; 32])> = files
        .iter()
        .map(|file| {
            let kind = match file.kind {
                "segment" => 1,
                "text" => 2,
                _ => 3,
            };
            (file.scope, file.base, kind, file.bytes.len() as u64, Sha256::digest(&file.bytes).into())
        })
        .collect();
    sorted.sort_by_key(|file| (file.0, file.1, file.2));
    let mut hasher = Sha256::new();
    hasher.update(b"oneiron.index.attach.v1\0");
    hasher.update((files.len() as u64).to_le_bytes());
    for (scope, base, kind, bytes, raw) in sorted {
        hasher.update(scope.to_le_bytes());
        hasher.update(base.to_le_bytes());
        hasher.update([kind]);
        hasher.update(bytes.to_le_bytes());
        hasher.update(raw);
    }
    format!("{:x}", hasher.finalize())
}

struct Worker {
    child: Child,
    socket: PathBuf,
    epoch: String,
    hello: Value,
    dir: Dir,
}

impl Worker {
    fn start() -> Self {
        let dir = Dir::new();
        let config = dir.0.join("device.json");
        fs::write(&config, json!({"mode": "device"}).to_string()).unwrap();
        let socket = dir.0.join("s");
        let mut child = Command::new(BIN)
            .arg("serve")
            .arg(&config)
            .arg(&socket)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut ready = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut ready).unwrap();
        assert_eq!(ready.trim(), "ready");
        let client = Client::connect(&socket).unwrap();
        Self { child, socket, epoch: client.epoch, hello: client.hello, dir }
    }

    fn connect(&self) -> UnixStream {
        UnixStream::connect(&self.socket).unwrap()
    }

    fn sealed(&self, bytes: &[u8]) -> File {
        transport::readonly_region(&self.dir.0, bytes).unwrap()
    }

    /// Sends `op` with `body` (and `input` as its region) on a connection of its own.
    fn send(&self, op: &str, mut body: Value, input: Option<(&[u8], &str)>, files: &[&File]) -> UnixStream {
        let stream = self.connect();
        let region = input.map(|(bytes, encoding)| {
            body["input"] = frame::region(REQUEST, bytes.len() as u64, encoding);
            self.sealed(bytes)
        });
        let mut carried: Vec<&File> = region.iter().collect();
        carried.extend_from_slice(files);
        transport::send_with_descriptors(&stream, &Frame::new(op, REQUEST, body).at(&self.epoch), &carried).unwrap();
        stream
    }

    /// One request's answer: every frame up to its terminal one.
    fn exchange(&self, op: &str, body: Value, input: Option<(&[u8], &str)>) -> Vec<Frame> {
        read_answer(&self.send(op, body, input, &[]), op)
    }

    fn ok(&self, op: &str, body: Value, files: &[&File]) -> Value {
        let reply = read_answer(&self.send(op, body, None, files), op).pop().unwrap();
        assert_eq!(reply.op, op, "{op} refused: {}", reply.body);
        reply.body
    }

    fn list(&self) -> Value {
        self.ok("index.list", json!({}), &[])
    }

    /// Stages `files` by descriptor, then attaches them by digest as `generation` of `vault`.
    fn attach(&self, vault: &str, generation: u64, files: &[VaultFile]) -> Value {
        let regions: Vec<File> = files.iter().map(|file| self.sealed(&file.bytes)).collect();
        let staged: Vec<Value> = files.iter().map(entry).collect();
        self.ok("index.stage", json!({"vault": vault, "files": staged}), &regions.iter().collect::<Vec<_>>());
        let named: Vec<Value> = files
            .iter()
            .map(|file| {
                let mut item = entry(file);
                item["carry_fd"] = json!(false);
                item
            })
            .collect();
        self.ok("index.attach", json!({"vault": vault, "generation": generation, "activate": true,
                                       "format": "onix0001_v2", "index_digest": digest_of(files), "files": named}), &[])
    }

    /// Loads `bytes` as `handle` through `observe_only` and its pins.
    fn load(&self, handle: &str, encoding: &str, bytes: &[u8]) {
        let client = Client::connect(&self.socket).unwrap();
        let mut body = json!({"input_encoding": encoding, "observe_only": true});
        if encoding == "chat_json" {
            body["backend"] = json!("cpu");
        }
        let observed = client.model_load(body.clone(), bytes).unwrap();
        let load = body.as_object_mut().unwrap();
        load.remove("observe_only");
        load.insert("handle".into(), json!(handle));
        load.insert("pins".into(), observed["identity"].clone());
        client.model_load(body, bytes).unwrap();
    }

    /// The memory descriptors the worker maps now (the regions this test handed it).
    #[cfg(target_os = "linux")]
    fn mapped_regions(&self) -> usize {
        fs::read_to_string(format!("/proc/{}/maps", self.child.id()))
            .unwrap()
            .lines()
            .filter(|line| line.contains("memfd:neon-decode-region"))
            .count()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let shutdown = UnixStream::connect(&self.socket).ok().and_then(|stream| {
            transport::send(&stream, &Frame::new("shutdown", 1, json!({})), None).ok()?;
            transport::recv(&stream).ok()?
        });
        if shutdown.is_none() {
            let _ = self.child.kill();
        }
        let status = self.child.wait().unwrap();
        if !std::thread::panicking() {
            assert!(status.success());
        }
    }
}

fn read_answer(stream: &UnixStream, op: &str) -> Vec<Frame> {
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

/// The body of a `final` that is done.
fn done(frames: &[Frame]) -> &Value {
    let last = frames.last().unwrap();
    assert_eq!(last.op, "final", "{}", last.body);
    assert_eq!(last.body["outcome"], "done", "{}", last.body);
    &last.body
}

/// The body of a refusal, with its code.
fn refused<'a>(frames: &'a [Frame], code: &str) -> &'a Value {
    let last = frames.last().unwrap();
    assert_eq!((last.op.as_str(), last.body["code"].as_str()), ("refused", Some(code)), "{}", last.body);
    &last.body
}

/// Whether `stream` holds no byte to read yet. A byte read here fails the caller's check anyway.
fn silent(stream: &UnixStream) -> bool {
    stream.set_read_timeout(Some(Duration::from_millis(1))).unwrap();
    let read = (&mut &*stream).read(&mut [0u8; 1]);
    stream.set_read_timeout(None).unwrap();
    matches!(read, Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut))
}

/// Waits until `index.list` shows `in_flight` rounds on `generation` of `vault`.
fn wait_in_flight(worker: &Worker, vault: &str, generation: u64, in_flight: u64) {
    let started = Instant::now();
    loop {
        let list = worker.list();
        let seen = list["generations"].as_array().unwrap().iter().any(|g| {
            g["vault"] == vault && g["generation"] == generation && g["in_flight"] == in_flight
        });
        if seen {
            return;
        }
        assert!(started.elapsed() < Duration::from_secs(30), "no round in flight: {list}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn binding(vault: &str, scopes: &[u64], params: Value) -> Value {
    json!({"vault": vault, "scopes": scopes.iter().map(|&s| word(s)).collect::<Vec<_>>(),
           "exact_memory": {"mode": MODE, "params": params}})
}

/// Every key of the session open's echo, its 12 params in the table's order with their effective values.
#[cfg(feature = "qwen35")]
fn check_echo(echo: &Value, overrides: &Value) {
    let params = echo["exact_memory"]["params"].as_object().unwrap();
    assert_eq!(params.keys().map(String::as_str).collect::<Vec<_>>().len(), 12);
    let mut keys: Vec<&str> = params.keys().map(String::as_str).collect();
    let mut table = PARAM_KEYS.to_vec();
    keys.sort_unstable();
    table.sort_unstable();
    assert_eq!(keys, table);
    let defaults = json!({"suffix_window_bytes": 128, "min_len_bytes": 16, "len_ramp_bytes": 12.0,
        "lookahead_bytes": 64, "max_tied_hits": 16, "max_hits_examined": 256, "policy": "newest_wins",
        "recency_gamma": 0.35, "lam_max": 0.85, "entropy_gate": true, "base": 0.45, "uncert_scale": 0.55});
    for key in PARAM_KEYS {
        let expected = overrides.get(key).unwrap_or(&defaults[key]);
        assert_eq!(&params[key], expected, "{key}");
    }
    assert_eq!(echo["exact_memory"]["mode"], MODE);
}

/// The turn record of a round: it names the mode, the generation it read and the counts of the mode's work.
fn check_record(record: &Value, vault: &str, generation: u64, steps: usize, mixed: usize) {
    assert_eq!(record["vault"], vault, "{record}");
    assert_eq!(record["generation"], generation, "{record}");
    assert_eq!(record["index_digest"].as_str().unwrap().len(), 64);
    assert_eq!(record["generations_read"], json!([{"generation": generation, "handle": record["handle"],
                                                    "index_digest": record["index_digest"]}]), "{record}");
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
    let worker = Worker::start();
    assert_eq!(worker.hello["capabilities"]["exact_memory"], json!({"modes": [MODE], "params": PARAM_KEYS}));
}

/// The refusals of a binding that no vault, model or session state is needed for, over the wire.
fn check_binding_refusals(worker: &Worker, op: &str, body: &Value, input: (&[u8], &str), vault: &str) {
    let ask = |vault_index: Value| {
        let mut body = body.clone();
        body["vault_index"] = vault_index;
        worker.exchange(op, body, Some(input))
    };
    let scopes = [word(SCOPE_A)];
    let named = |frames: &[Frame], code: &str, key: &str| {
        assert_eq!(refused(frames, code)["key"], key);
    };
    named(&ask(json!({"vault": vault, "scopes": scopes})), "unsupported_mode", "mode");
    named(&ask(json!({"vault": vault, "scopes": scopes, "exact_memory": {}})), "unsupported_mode", "mode");
    named(&ask(json!({"vault": vault, "scopes": scopes, "exact_memory": {"mode": "csm8_cursor_mix_v1_text"}})),
          "unsupported_mode", "mode");
    named(&ask(json!({"vault": vault, "scopes": scopes, "ngram_copy": {"enabled": true},
                      "exact_memory": {"mode": MODE}})), "unsupported_mode", "ngram_copy");
    for key in ["scope_ids", "scopes", "agreement", "agreement_floor", "bogus"] {
        let mut params = Map::new();
        params.insert(key.into(), json!([word(SCOPE_A)]));
        named(&ask(binding(vault, &[SCOPE_A], Value::Object(params))), "unknown_param", key);
    }
    named(&ask(json!({"vault": vault, "scopes": scopes, "exact_memory": {"mode": MODE, "rule_version": 2}})),
          "invalid_request", "rule_version");
    named(&ask(binding(vault, &[SCOPE_A], json!({"min_len_bytes": 3}))), "invalid_input", "min_len_bytes");
    for bad in [json!(["000000000000000A"]), json!([10]), json!(["0a"]), json!([])] {
        let frames = ask(json!({"vault": vault, "scopes": bad, "exact_memory": {"mode": MODE}}));
        refused(&frames, "invalid_input");
    }
    let frames = ask(binding("no-such-vault", &[SCOPE_A], json!({})));
    assert_eq!(refused(&frames, "no_active_generation")["vault"], "no-such-vault");
}

// ---------------------------------------------------------------------------------------------------------
// The keepsake path.

#[cfg(feature = "keepsake")]
mod keepsake {
    use super::*;

    const MODEL: &str = "keepsake-moon";
    /// The window of a keepsake prompt is short: `min_len_bytes` 4 (the lowest the page allows, above the parts'
    /// stride 3), the ramp at its lowest so that a match of the minimum length counts whole, and no entropy
    /// gate, so that lam = lam_max = 0.85 and the memory decides every pick (0.85 > 0.15).
    fn deciding() -> Value {
        json!({"min_len_bytes": 4, "len_ramp_bytes": 1.0, "entropy_gate": false})
    }

    const STORED_A: &str = "moon is 月夜猫-4711.";
    const STORED_B: &str = "moon is 星空-0815.";
    const STORED_TAIL: &str = "the sun is 星-42.";

    fn vault_files() -> Vec<VaultFile> {
        let mut files = part(SCOPE_A, &[(1, STORED_A.as_bytes())], 3, Some(CODEC_LZ4));
        files.push(tail(SCOPE_A, PAGE as u64, &[(5, STORED_TAIL.as_bytes())]));
        files.extend(part(SCOPE_B, &[(3, STORED_B.as_bytes())], 3, None));
        files
    }

    fn generate_body(max_tokens: usize, stream: bool, vault_index: Option<Value>) -> Value {
        let mut body = json!({"model": MODEL, "stream": stream,
                              "params": {"temperature": 0, "max_tokens": max_tokens, "return_token_ids": true}});
        if let Some(vault_index) = vault_index {
            body["vault_index"] = vault_index;
        }
        body
    }

    fn input(text: &str) -> Vec<u8> {
        json!({"text": text}).to_string().into_bytes()
    }

    fn generate(worker: &Worker, text: &str, max_tokens: usize, vault_index: Option<Value>) -> Vec<Frame> {
        worker.exchange("generate", generate_body(max_tokens, false, vault_index), Some((&input(text), "text_json")))
    }

    fn content(body: &Value) -> &str {
        body["message"]["content"].as_str().unwrap()
    }

    #[test]
    fn the_table_of_the_character_tokenizer() {
        let dir = Dir::new();
        let bytes = fixture::moon();
        let model = neon_decode::keepsake::Keepsake::load_unverified(
            transport::readonly_region(&dir.0, &bytes).unwrap(), true).unwrap();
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
    fn a_keepsake_round_reproduces_the_stored_continuation_of_the_granted_scopes_only() {
        let worker = Worker::start();
        worker.load(MODEL, "text_json", &fixture::moon());
        let attached = worker.attach("moon", 1, &vault_files());
        assert_eq!(attached["generation"], 1);

        // Without the binding the model's own tokens, exactly as before.
        let plain = generate(&worker, "moon", 13, None);
        let plain = done(&plain);
        assert_eq!(content(plain), " over water.\n");
        assert!(plain.get("vault_index").is_none());

        // Scope A granted: A's continuation, 13 characters, every step mixed.
        let frames = generate(&worker, "moon", 13, Some(binding("moon", &[SCOPE_A], deciding())));
        let body = done(&frames);
        assert_eq!(content(body), " is 月夜猫-4711.");
        assert_eq!(body["finish_reason"], "length");
        check_record(&body["vault_index"], "moon", 1, 13, 13);
        assert_eq!(body["vault_index"]["handle"], attached["handle"]);
        assert_eq!(body["vault_index"]["scopes"], json!([word(SCOPE_A)]));
        assert_eq!(body["vault_index"]["exact_memory"]["params"]["min_len_bytes"], 4);
        assert!(body["vault_index"]["exact_memory"]["page_opens"].as_u64().unwrap() > 0, "{body}");

        // Scope B holds the same cue in a newer turn: read only when granted.
        let both = generate(&worker, "moon", 12, Some(binding("moon", &[SCOPE_A, SCOPE_B], deciding())));
        assert_eq!(content(done(&both)), " is 星空-0815.");
        let only_b = generate(&worker, "moon", 12, Some(binding("moon", &[SCOPE_B], deciding())));
        assert_eq!(content(done(&only_b)), " is 星空-0815.");

        // The tail of scope A.
        let from_tail = generate(&worker, "the sun", 9, Some(binding("moon", &[SCOPE_A], deciding())));
        assert_eq!(content(done(&from_tail)), " is 星-42.");

        // With the page's defaults the window of "moon" is below min_len_bytes 16: the model's own tokens,
        // bit for bit, and a record whose steps changed nothing.
        let defaults = generate(&worker, "moon", 13, Some(binding("moon", &[SCOPE_A], json!({}))));
        let defaults = done(&defaults);
        assert_eq!(defaults["token_ids"], plain["token_ids"]);
        check_record(&defaults["vault_index"], "moon", 1, 13, 0);

        let body = generate_body(1, false, None);
        check_binding_refusals(&worker, "generate", &body, (&input("moon"), "text_json"), "moon");
        // N2 against a stride-12 part of another vault.
        worker.attach("thin", 1, &part(SCOPE_A, &[(1, STORED_A.as_bytes())], 12, Some(CODEC_LZ4)));
        let frames = generate(&worker, "moon", 1, Some(binding("thin", &[SCOPE_A], json!({"min_len_bytes": 8}))));
        let n2 = refused(&frames, "invalid_input");
        assert_eq!((n2["key"].as_str(), n2["stride"].as_u64()), (Some("min_len_bytes"), Some(12)));
        assert!(n2["detail"].as_str().unwrap().contains("12"), "{n2}");
        // The stride is of the granted scopes only.
        let frames = generate(&worker, "moon", 1, Some(binding("thin", &[SCOPE_B], json!({"min_len_bytes": 8}))));
        done(&frames);

        let list = worker.list();
        assert_eq!(list["generations"].as_array().unwrap().len(), 2, "{list}");
        assert!(list["generations"].as_array().unwrap().iter().all(|g| g["in_flight"] == 0));
    }

    #[test]
    fn a_detach_without_force_waits_for_a_keepsake_round_and_answers_after_the_unmap() {
        let worker = Worker::start();
        worker.load(MODEL, "text_json", &fixture::moon());
        #[cfg(target_os = "linux")]
        let regions_before = worker.mapped_regions();
        let cycle = format!("loop{}", "abcdefghij".repeat(60));
        worker.attach("drain", 1, &[tail(SCOPE_A, 0, &[(1, cycle.as_bytes())])]);
        // 470 streamed characters: more token events than the connection's buffer holds.
        let max_tokens = 470;
        let stream = worker.send("generate", generate_body(max_tokens, true, Some(binding("drain", &[SCOPE_A], deciding()))),
                                 Some((&input("loop"), "text_json")), &[]);
        wait_in_flight(&worker, "drain", 1, 1);
        let detach = worker.send("index.detach", json!({"vault": "drain", "force": false}), None, &[]);
        std::thread::sleep(Duration::from_millis(400));
        assert!(silent(&detach), "the detach answered while its round was in flight");
        let list = worker.list();
        let draining = &list["generations"][0];
        assert_eq!((draining["generation"].as_u64(), draining["in_flight"].as_u64()), (Some(1), Some(1)), "{list}");
        // No new round starts on a detached vault.
        let late = generate(&worker, "loop", 1, Some(binding("drain", &[SCOPE_A], deciding())));
        refused(&late, "no_active_generation");

        let frames = read_answer(&stream, "generate");
        let body = done(&frames);
        assert_eq!(content(body), &cycle[4..4 + max_tokens]);
        check_record(&body["vault_index"], "drain", 1, max_tokens, max_tokens);
        let reply = read_answer(&detach, "index.detach").pop().unwrap();
        assert_eq!(reply.op, "index.detach", "{}", reply.body);
        assert_eq!(reply.body["unmapped_handles"].as_array().unwrap().len(), 1);
        #[cfg(target_os = "linux")]
        assert_eq!(worker.mapped_regions(), regions_before, "the detach answered before the unmap");
        assert_eq!(worker.list()["generations"], json!([]));
    }

    /// A page that passed every attach-time check does not open at read time: the round is refused
    /// `exact_memory_failed` naming the page (keepsake publishes nothing before its last token), and the worker
    /// serves the next round.
    #[test]
    fn a_page_that_does_not_open_ends_the_keepsake_round_with_exact_memory_failed() {
        let worker = Worker::start();
        worker.load(MODEL, "text_json", &fixture::moon());
        worker.attach("bad", 1, &corrupt_vault(STORED_A.as_bytes()));
        let frames = generate(&worker, "moon", 13, Some(binding("bad", &[SCOPE_A], deciding())));
        assert_eq!(frames.len(), 1);
        let failed = refused(&frames, "exact_memory_failed");
        assert!(failed["detail"].as_str().unwrap().contains("page 0"), "{failed}");
        assert_eq!(content(done(&generate(&worker, "moon", 13, None))), " over water.\n");
        worker.attach("moon", 1, &vault_files());
        let good = generate(&worker, "moon", 13, Some(binding("moon", &[SCOPE_A], deciding())));
        assert_eq!(content(done(&good)), " is 月夜猫-4711.");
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
        let observed = Command::new(BIN).arg("observe").arg(&config).stdin(File::open(&path).unwrap()).output().unwrap();
        assert!(observed.status.success(), "{}", String::from_utf8_lossy(&observed.stderr));
        cfg["pins"] = serde_json::from_slice(&observed.stdout).unwrap();
        fs::write(&config, cfg.to_string()).unwrap();
        let socket = dir.0.join("s");
        let mut child = Command::new(BIN).arg("serve").arg(&config).arg(&socket)
            .stdin(File::open(&path).unwrap()).stdout(Stdio::piped()).spawn().unwrap();
        let mut ready = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut ready).unwrap();
        assert_eq!(ready.trim(), "ready");
        let client = Client::connect(&socket).unwrap();
        let stream = UnixStream::connect(&socket).unwrap();
        let text = input("moon");
        let mut body = generate_body(1, false, Some(binding("moon", &[SCOPE_A], json!({}))));
        body.as_object_mut().unwrap().remove("model");
        body["input"] = frame::region(REQUEST, text.len() as u64, "text_json");
        let region = transport::readonly_region(&dir.0, &text).unwrap();
        transport::send(&stream, &Frame::new("generate", REQUEST, body).at(&client.epoch), Some(&region)).unwrap();
        let frames = read_answer(&stream, "generate");
        assert_eq!(refused(&frames, "unsupported_mode")["key"], "vault_index");
        // `session.import` with a binding is refused there as well, never imported unbound.
        let stream = UnixStream::connect(&socket).unwrap();
        let import = json!({"binding": "ab".repeat(32), "handle": "0".repeat(32), "op_id": 2, "generation": 0,
                            "vault_index": binding("moon", &[SCOPE_A], json!({}))});
        transport::send(&stream, &Frame::new("session.import", REQUEST, import).at(&client.epoch), None).unwrap();
        let frames = read_answer(&stream, "session.import");
        assert_eq!(refused(&frames, "unsupported_mode")["key"], "vault_index");
        // Without the binding the same worker answers.
        assert_eq!(client.generate(&json!({"text": "moon"}), json!({"temperature": 0, "max_tokens": 1}), None)
            .unwrap()["outcome"], "done");
        client.ask("shutdown", json!({}), None).unwrap();
        assert!(child.wait().unwrap().success());
    }
}

// ---------------------------------------------------------------------------------------------------------
// The Qwen3.5 path.

#[cfg(feature = "qwen35")]
mod qwen35 {
    use super::*;

    const MODEL: &str = "qwen35-tiny";
    const BINDING_WORD: &str = "abababababababababababababababababababababababababababababababab";

    /// The bytes the tiny model's chat template puts into the cursor for one user message: its control tokens
    /// are emptied (N3 b), the rest is byte tokens.
    fn rendered(question: &str) -> String {
        format!("user\n{question}\nassistant\n")
    }

    const MOON: &str = "What is the moon code?";
    const SUN: &str = "What is the sun code?";
    const ANSWER_A: &str = "The moon code is 4711-A.";
    const ANSWER_B: &str = "The moon code is 0815-B.";
    const ANSWER_SUN: &str = "The sun code is 42, said the archive.";

    fn deciding() -> Value {
        json!({"entropy_gate": false})
    }

    fn vault_files() -> Vec<VaultFile> {
        let a = format!("{}{ANSWER_A}", rendered(MOON));
        let b = format!("{}{ANSWER_B}", rendered(MOON));
        let sun = format!("{}{ANSWER_SUN}", rendered(SUN));
        let mut files = part(SCOPE_A, &[(1, a.as_bytes())], 3, Some(CODEC_LZ4));
        files.push(tail(SCOPE_A, PAGE as u64, &[(5, sun.as_bytes())]));
        files.extend(part(SCOPE_B, &[(3, b.as_bytes())], 3, None));
        files
    }

    fn chat(question: &str) -> Vec<u8> {
        json!({"messages": [{"role": "user", "content": question}]}).to_string().into_bytes()
    }

    fn generate_body(max_tokens: usize, stream: bool, vault_index: Option<Value>) -> Value {
        let mut body = json!({"model": MODEL, "stream": stream,
                              "params": {"temperature": 0, "max_tokens": max_tokens, "return_token_ids": true}});
        if let Some(vault_index) = vault_index {
            body["vault_index"] = vault_index;
        }
        body
    }

    fn generate(worker: &Worker, question: &str, max_tokens: usize, vault_index: Option<Value>) -> Vec<Frame> {
        worker.exchange("generate", generate_body(max_tokens, false, vault_index), Some((&chat(question), "chat_json")))
    }

    fn content(body: &Value) -> &str {
        body["message"]["content"].as_str().unwrap()
    }

    fn start() -> Worker {
        let worker = Worker::start();
        worker.load(MODEL, "chat_json", &tiny::tiny());
        worker
    }

    fn create(worker: &Worker, op_id: u64, vault_index: Value) -> Vec<Frame> {
        worker.exchange("session.create", json!({"model": MODEL, "binding": BINDING_WORD, "op_id": op_id,
                                                 "vault_index": vault_index}), None)
    }

    /// A fork of a session that has published nothing: the branch a `session.generate` claims.
    fn fork(worker: &Worker, handle: &Value, op_id: u64, question: &str) -> Value {
        let frames = worker.exchange("session.fork", json!({"model": MODEL, "binding": BINDING_WORD, "handle": handle,
            "op_id": op_id, "generation": 0, "expected": null, "canonical_messages": 0}),
            Some((&chat(question), "chat_json")));
        let reply = frames.last().unwrap();
        assert_eq!(reply.op, "session.fork", "{}", reply.body);
        reply.body["branch"].clone()
    }

    fn session_generate(worker: &Worker, handle: &Value, op_id: u64, question: &str, max_tokens: usize,
                        update: Option<Value>) -> Vec<Frame> {
        let branch = fork(worker, handle, op_id, question);
        let mut body = generate_body(max_tokens, false, update);
        body["session"] = json!({"handle": handle, "binding": BINDING_WORD, "branch": branch, "op_id": op_id + 1});
        worker.exchange("session.generate", body, Some((&chat(question), "chat_json")))
    }

    #[test]
    fn sessionless_rounds_reproduce_the_stored_continuation_of_the_granted_scopes_only() {
        let worker = start();
        let attached = worker.attach("moon", 1, &vault_files());
        let n = ANSWER_A.len();

        let plain = generate(&worker, MOON, n, None);
        let plain = done(&plain);
        assert_ne!(content(plain), ANSWER_A);
        assert!(plain.get("vault_index").is_none());
        // A JSON null binding is no binding.
        let null = generate(&worker, MOON, n, Some(Value::Null));
        assert_eq!(done(&null)["token_ids"], plain["token_ids"]);
        assert!(done(&null).get("vault_index").is_none());

        let frames = generate(&worker, MOON, n, Some(binding("moon", &[SCOPE_A], deciding())));
        assert_eq!(frames.iter().map(|f| f.op.as_str()).take(3).collect::<Vec<_>>(),
                   ["accepted", "admitted", "first_token"]);
        let body = done(&frames);
        assert_eq!(content(body), ANSWER_A);
        check_record(&body["vault_index"], "moon", 1, n, n);
        assert_eq!(body["vault_index"]["handle"], attached["handle"]);
        assert_eq!(body["vault_index"]["index_digest"], attached["index_digest"]);
        assert_eq!(body["vault_index"]["pinned"], false);
        assert!(body["vault_index"]["exact_memory"]["page_opens"].as_u64().unwrap() > 0, "{body}");

        // The page's defaults with the entropy gate decide here too: the tiny model is near uniform.
        let gated = generate(&worker, MOON, n, Some(binding("moon", &[SCOPE_A], json!({}))));
        assert_eq!(content(done(&gated)), ANSWER_A);

        let both = generate(&worker, MOON, n, Some(binding("moon", &[SCOPE_A, SCOPE_B], deciding())));
        assert_eq!(content(done(&both)), ANSWER_B);
        let only_b = generate(&worker, MOON, n, Some(binding("moon", &[SCOPE_B], deciding())));
        assert_eq!(content(done(&only_b)), ANSWER_B);
        let from_tail = generate(&worker, SUN, ANSWER_SUN.len(), Some(binding("moon", &[SCOPE_A], deciding())));
        assert_eq!(content(done(&from_tail)), ANSWER_SUN);
        // A pinned sessionless round names its generation.
        let mut pinned = binding("moon", &[SCOPE_A], deciding());
        pinned["generation"] = json!(1);
        let frames = generate(&worker, MOON, n, Some(pinned));
        assert_eq!(done(&frames)["vault_index"]["pinned"], true);
        let mut unknown = binding("moon", &[SCOPE_A], deciding());
        unknown["generation"] = json!(9);
        refused(&generate(&worker, MOON, 1, Some(unknown)), "unknown_index");

        let body = generate_body(1, false, None);
        check_binding_refusals(&worker, "generate", &body, (&chat(MOON), "chat_json"), "moon");
        // An evaluation takes no binding in this cut: refused, never run without the memory.
        let eval = json!({"probes": [{"id": "p", "input_encoding": "chat_json",
                                      "messages": [{"role": "user", "content": MOON}], "max_tokens": 1}]});
        let frames = worker.exchange("eval.run", json!({"model": MODEL, "logits": {"mode": "top_k", "top_k": 1},
            "vault_index": binding("moon", &[SCOPE_A], json!({}))}),
            Some((&serde_json::to_vec(&eval).unwrap(), "eval_json")));
        assert_eq!(refused(&frames, "unsupported_mode")["key"], "vault_index");
    }

    #[test]
    fn a_session_binds_at_its_open_and_its_params_change_by_update() {
        let worker = start();
        worker.attach("moon", 1, &vault_files());
        worker.attach("thin", 1, &part(SCOPE_A, &[(1, rendered(MOON).as_bytes())], 12, Some(CODEC_LZ4)));
        let n = ANSWER_A.len();

        // The open echoes the binding with all 12 params; a retry answers the same session.
        let opened = create(&worker, 1, binding("moon", &[SCOPE_A], deciding()));
        let reply = opened.last().unwrap();
        assert_eq!(reply.op, "session.create", "{}", reply.body);
        let echo = &reply.body["vault_index"];
        check_echo(echo, &deciding());
        assert_eq!((echo["vault"].as_str(), echo["pinned"].as_bool()), (Some("moon"), Some(false)));
        assert_eq!(echo["generation"], Value::Null);
        assert_eq!(echo["scopes"], json!([word(SCOPE_A)]));
        assert_eq!(echo["read_at_open"]["generation"], 1);
        let handle = reply.body["handle"].clone();
        let again = create(&worker, 1, binding("moon", &[SCOPE_A], deciding()));
        assert_eq!(again.last().unwrap().body["handle"], handle);

        let plain = generate(&worker, MOON, n, None);
        let plain = done(&plain);
        let first = session_generate(&worker, &handle, 10, MOON, n, None);
        let body = done(&first);
        assert_eq!(content(body), ANSWER_A);
        check_record(&body["vault_index"], "moon", 1, n, n);
        let sun = session_generate(&worker, &handle, 12, SUN, ANSWER_SUN.len(), None);
        assert_eq!(content(done(&sun)), ANSWER_SUN);

        // An update: min_len_bytes 64 is above every window of this round, so the logits stay untouched and
        // the tokens are the model's own, bit for bit. The update stays for the next round.
        let update = json!({"exact_memory": {"params": {"min_len_bytes": 64}}});
        let frames = session_generate(&worker, &handle, 14, MOON, n, Some(update));
        let body = done(&frames);
        assert_eq!(body["token_ids"], plain["token_ids"]);
        check_record(&body["vault_index"], "moon", 1, n, 0);
        assert_eq!(body["vault_index"]["exact_memory"]["params"]["min_len_bytes"], 64);
        let kept = session_generate(&worker, &handle, 16, MOON, n, None);
        assert_eq!(done(&kept)["token_ids"], plain["token_ids"]);
        let back = json!({"vault": "moon", "scopes": [word(SCOPE_A)], "exact_memory": {"mode": MODE,
                                                                                         "params": {"min_len_bytes": 16}}});
        assert_eq!(content(done(&session_generate(&worker, &handle, 18, MOON, n, Some(back)))), ANSWER_A);

        // Updates are checked as at the open; the vault, the scopes and the pin cannot change.
        let refuse = |op_id: u64, update: Value, code: &str, key: &str| {
            let frames = session_generate(&worker, &handle, op_id, MOON, 1, Some(update));
            assert_eq!(refused(&frames, code)["key"], key);
        };
        refuse(20, json!({"exact_memory": {"params": {"bogus": 1}}}), "unknown_param", "bogus");
        refuse(22, json!({"exact_memory": {"params": {"scopes": [word(SCOPE_B)]}}}), "unknown_param", "scopes");
        refuse(24, json!({"exact_memory": {"params": {"min_len_bytes": 2}}}), "invalid_input", "min_len_bytes");
        refuse(26, json!({"exact_memory": {"mode": "csm8_cursor_mix_v1_text"}}), "unsupported_mode", "mode");
        refuse(28, json!({"vault": "thin"}), "invalid_request", "vault");
        refuse(30, json!({"scopes": [word(SCOPE_A), word(SCOPE_B)]}), "invalid_request", "scopes");
        refuse(32, json!({"generation": 1}), "invalid_request", "generation");
        // A refused update leaves the params as they were.
        assert_eq!(content(done(&session_generate(&worker, &handle, 34, MOON, n, None))), ANSWER_A);

        // N2 at the open and at an update, against the stride-12 part of `thin`.
        let n2 = create(&worker, 2, binding("thin", &[SCOPE_A], json!({"min_len_bytes": 8})));
        let n2 = refused(&n2, "invalid_input");
        assert_eq!((n2["key"].as_str(), n2["stride"].as_u64()), (Some("min_len_bytes"), Some(12)));
        let thin = create(&worker, 3, binding("thin", &[SCOPE_A], json!({})));
        let thin = thin.last().unwrap().body["handle"].clone();
        let frames = session_generate(&worker, &thin, 40, MOON, 1,
                                      Some(json!({"exact_memory": {"params": {"min_len_bytes": 8}}})));
        let n2 = refused(&frames, "invalid_input");
        assert_eq!((n2["key"].as_str(), n2["stride"].as_u64()), (Some("min_len_bytes"), Some(12)));

        // The binding is made at the open: a session opened without one takes none later.
        let plain_session = worker.exchange("session.create", json!({"model": MODEL, "binding": BINDING_WORD,
                                                                     "op_id": 4}), None);
        let plain_handle = plain_session.last().unwrap().body["handle"].clone();
        assert!(plain_session.last().unwrap().body.get("vault_index").is_none());
        let frames = session_generate(&worker, &plain_handle, 42, MOON, 1,
                                      Some(json!({"exact_memory": {"params": {}}})));
        assert_eq!(refused(&frames, "invalid_request")["key"], "vault_index");
        assert_eq!(done(&session_generate(&worker, &plain_handle, 44, MOON, n, None))["token_ids"], plain["token_ids"]);

        // A following session whose vault loses its generation: the round is refused before its first
        // token; the session stays and runs again once a generation is attached.
        let detached = worker.ok("index.detach", json!({"vault": "moon"}), &[]);
        assert_eq!(detached["dropped_pinned_sessions"], 0);
        let frames = session_generate(&worker, &handle, 50, MOON, n, None);
        let none = refused(&frames, "no_active_generation");
        assert_eq!((none["vault"].as_str(), &none["session_id"]), (Some("moon"), &handle), "{none}");
        assert_eq!(frames.len(), 1);
        worker.attach("moon", 2, &vault_files());
        let body = session_generate(&worker, &handle, 52, MOON, n, None);
        let body = done(&body);
        assert_eq!(content(body), ANSWER_A);
        assert_eq!(body["vault_index"]["generation"], 2);
        // No open on a vault without an active generation.
        let frames = create(&worker, 5, binding("nowhere", &[SCOPE_A], json!({})));
        refused(&frames, "no_active_generation");
    }

    #[test]
    fn a_forced_detach_ends_a_pinned_session_with_index_detached() {
        let worker = start();
        worker.attach("pin", 1, &vault_files());
        let mut pinned = binding("pin", &[SCOPE_A], deciding());
        pinned["generation"] = json!(1);
        let opened = create(&worker, 1, pinned);
        let reply = &opened.last().unwrap().body;
        assert_eq!((reply["vault_index"]["generation"].as_u64(), reply["vault_index"]["pinned"].as_bool()),
                   (Some(1), Some(true)));
        let handle = reply["handle"].clone();
        let n = ANSWER_A.len();
        assert_eq!(content(done(&session_generate(&worker, &handle, 10, MOON, n, None))), ANSWER_A);
        assert_eq!(worker.list()["generations"][0]["pinned_sessions"], 1);

        let busy = read_answer(&worker.send("index.detach", json!({"vault": "pin", "force": false}), None, &[]),
                               "index.detach");
        let busy = refused(&busy, "index_busy");
        assert_eq!(busy["pinned_sessions"], 1, "{busy}");
        let forced = worker.ok("index.detach", json!({"vault": "pin", "force": true}), &[]);
        assert_eq!(forced["dropped_pinned_sessions"], 1);
        // The ended pin ends the session's forks and rounds by the same word.
        let frames = worker.exchange("session.fork", json!({"model": MODEL, "binding": BINDING_WORD, "handle": handle,
            "op_id": 12, "generation": 0, "expected": null, "canonical_messages": 0}), Some((&chat(MOON), "chat_json")));
        let ended = refused(&frames, "index_detached");
        assert_eq!((ended["vault"].as_str(), ended["generation"].as_u64()), (Some("pin"), Some(1)));
        let mut body = generate_body(n, false, None);
        body["session"] = json!({"handle": handle, "binding": BINDING_WORD, "branch": "0".repeat(32), "op_id": 13});
        let frames = worker.exchange("session.generate", body, Some((&chat(MOON), "chat_json")));
        refused(&frames, "index_detached");
        assert_eq!(worker.list()["generations"], json!([]));
    }

    /// A page that passed every attach-time check does not open at read time: the round ends with
    /// `exact_memory_failed` naming the page, with the turn record so far and no token; the worker serves the
    /// next rounds.
    #[test]
    fn a_page_that_does_not_open_ends_the_round_with_exact_memory_failed() {
        let worker = start();
        let turn = format!("{}{ANSWER_A}", rendered(MOON));
        worker.attach("bad", 1, &corrupt_vault(turn.as_bytes()));
        let frames = generate(&worker, MOON, ANSWER_A.len(), Some(binding("bad", &[SCOPE_A], deciding())));
        assert_eq!(frames.iter().map(|f| f.op.as_str()).collect::<Vec<_>>(), ["accepted", "admitted", "final"]);
        let last = &frames[2].body;
        assert_eq!(last["outcome"], "error", "{last}");
        assert_eq!(last["error"]["code"], "exact_memory_failed", "{last}");
        assert!(last["error"]["detail"].as_str().unwrap().contains("page 0"), "{last}");
        assert!(last.get("message").is_none() && last.get("token_ids").is_none(), "{last}");
        check_record(&last["vault_index"], "bad", 1, 0, 0);
        let plain = generate(&worker, MOON, ANSWER_A.len(), None);
        assert_ne!(content(done(&plain)), ANSWER_A);
        worker.attach("moon", 1, &vault_files());
        let good = generate(&worker, MOON, ANSWER_A.len(), Some(binding("moon", &[SCOPE_A], deciding())));
        assert_eq!(content(done(&good)), ANSWER_A);
    }

    fn session_ask(client: &Client, op: &str, handle: &Value, op_id: u64, generation: u64, mut extra: Value,
                   input: Option<&[u8]>) -> Value {
        extra["model"] = json!(MODEL);
        extra["binding"] = json!(BINDING_WORD);
        extra["handle"] = handle.clone();
        extra["op_id"] = json!(op_id);
        extra["generation"] = json!(generation);
        client.ask(op, extra, input).unwrap_or_else(|e| panic!("{op}: {e}")).0
    }

    /// The canonical transcript of one user turn, appended, committed and published as generation 1.
    fn publish_turn(client: &Client, handle: &Value, question: &str) -> Value {
        let chat = chat(question);
        let staged = session_ask(client, "session.append", handle, 2, 0, json!({"base": null, "head": "turn-one"}),
                                 Some(&chat));
        assert!(staged["staged_tokens"].as_u64().unwrap() > 0);
        let point = session_ask(client, "session.suffix_commit", handle, 3, 0, json!({}), None)["staged"].clone();
        let done = session_ask(client, "session.checkpoint", handle, 4, 0,
                               json!({"staged": point["digest"], "publish": true}), None);
        assert_eq!(done["generation"], 1);
        point
    }

    /// A snapshot carries no binding: the host restates its grant at `session.import`, which takes
    /// `vault_index` as `session.create` does; the restored session reads the vault again.
    #[test]
    fn an_imported_session_reads_the_vault_again_with_the_restated_grant() {
        let worker = start();
        worker.attach("moon", 1, &vault_files());
        let client = Client::connect(&worker.socket).unwrap();
        let first = create(&worker, 1, binding("moon", &[SCOPE_A], deciding()));
        let first = first.last().unwrap().body["handle"].clone();
        let point = publish_turn(&client, &first, MOON);
        let (receipt, payload) = client.ask("session.export", json!({"model": MODEL, "binding": BINDING_WORD,
            "handle": first, "op_id": 5, "generation": 1, "checkpoint": point}), None).unwrap();
        let payload = payload.unwrap();
        assert!(receipt.get("vault_index").is_none());
        assert!(!payload.windows(11).any(|w| w == b"vault_index") && !payload.windows(4).any(|w| w == b"moon"));

        let second = worker.exchange("session.create", json!({"model": MODEL, "binding": BINDING_WORD, "op_id": 7}),
                                     None);
        let second = second.last().unwrap().body["handle"].clone();
        let mut import = json!({"model": MODEL, "binding": BINDING_WORD, "handle": second, "op_id": 2,
                                "generation": 0, "vault_index": binding("moon", &[SCOPE_A], deciding())});
        for key in ["checkpoint", "snapshot_sha256", "snapshot_bytes"] {
            import[key] = receipt[key].clone();
        }
        // The same checks as at the open.
        let mut bad = import.clone();
        bad["vault_index"] = binding("moon", &[SCOPE_A], json!({"bogus": 1}));
        let refusal = worker.exchange("session.import", bad, Some((&payload, frame::SNAPSHOT_V1)));
        assert_eq!(refused(&refusal, "unknown_param")["key"], "bogus");
        let imported = worker.exchange("session.import", import.clone(), Some((&payload, frame::SNAPSHOT_V1)));
        let reply = imported.last().unwrap();
        assert_eq!(reply.op, "session.import", "{}", reply.body);
        assert_eq!(reply.body["staged"], point);
        check_echo(&reply.body["vault_index"], &deciding());
        // A retry answers the same, and a different grant on the now bound session is refused by name.
        let again = worker.exchange("session.import", import.clone(), Some((&payload, frame::SNAPSHOT_V1)));
        assert_eq!(again.last().unwrap().body["vault_index"], reply.body["vault_index"]);
        let mut other = import.clone();
        other["vault_index"] = binding("moon", &[SCOPE_B], deciding());
        let other = worker.exchange("session.import", other, Some((&payload, frame::SNAPSHOT_V1)));
        assert_eq!(refused(&other, "invalid_request")["key"], "scopes");

        let done = session_ask(&client, "session.checkpoint", &second, 3, 0,
                               json!({"staged": point["digest"], "publish": true}), None);
        assert_eq!(done["generation"], 1);
        let forked = worker.exchange("session.fork", json!({"model": MODEL, "binding": BINDING_WORD, "handle": second,
            "op_id": 4, "generation": 1, "expected": point, "canonical_messages": 1}),
            Some((&chat(MOON), "chat_json")));
        let forked = &forked.last().unwrap().body;
        assert_eq!(forked["frontier_tokens"], point["frontier_tokens"], "{forked}");
        assert_eq!(forked["vault_index"]["vault"], "moon");
        let mut body = generate_body(ANSWER_A.len(), false, None);
        body["session"] = json!({"handle": second, "binding": BINDING_WORD, "branch": forked["branch"], "op_id": 5});
        let frames = worker.exchange("session.generate", body, Some((&chat(MOON), "chat_json")));
        let body = done_body(&frames);
        assert_eq!(content(body), ANSWER_A);
        check_record(&body["vault_index"], "moon", 1, ANSWER_A.len(), ANSWER_A.len());
    }

    fn done_body(frames: &[Frame]) -> &Value {
        done(frames)
    }

    fn pinned_sessions(worker: &Worker) -> u64 {
        worker.list()["generations"][0]["pinned_sessions"].as_u64().unwrap()
    }

    /// The fork of a pinned session pins the same generation until its branch is claimed or replaced; the
    /// fork's reply echoes the binding; dropping the session releases every pin it holds.
    #[test]
    fn a_fork_of_a_pinned_session_holds_its_own_pin_and_a_drop_releases_every_pin() {
        let worker = start();
        worker.attach("pin", 1, &vault_files());
        let mut pinned = binding("pin", &[SCOPE_A], deciding());
        pinned["generation"] = json!(1);
        let handle = create(&worker, 1, pinned).last().unwrap().body["handle"].clone();
        assert_eq!(pinned_sessions(&worker), 1);
        let branch = fork(&worker, &handle, 10, MOON);
        assert!(branch.is_string());
        assert_eq!(pinned_sessions(&worker), 2);
        let forked = worker.exchange("session.fork", json!({"model": MODEL, "binding": BINDING_WORD, "handle": handle,
            "op_id": 12, "generation": 0, "expected": null, "canonical_messages": 0}), Some((&chat(MOON), "chat_json")));
        let echo = &forked.last().unwrap().body["vault_index"];
        assert_eq!((echo["generation"].as_u64(), echo["pinned"].as_bool()), (Some(1), Some(true)), "{echo}");
        check_echo(echo, &deciding());
        assert_eq!(pinned_sessions(&worker), 2, "a later fork replaces the earlier fork's pin");
        let mut body = generate_body(ANSWER_A.len(), false, None);
        body["session"] = json!({"handle": handle, "binding": BINDING_WORD,
                                 "branch": forked.last().unwrap().body["branch"], "op_id": 13});
        let frames = worker.exchange("session.generate", body, Some((&chat(MOON), "chat_json")));
        let body = done(&frames);
        assert_eq!(content(body), ANSWER_A);
        assert_eq!(body["vault_index"]["pinned"], true);
        assert_eq!(pinned_sessions(&worker), 1, "the claimed fork released its pin");
        fork(&worker, &handle, 14, MOON);
        assert_eq!(pinned_sessions(&worker), 2);
        let busy = read_answer(&worker.send("index.detach", json!({"vault": "pin"}), None, &[]), "index.detach");
        assert_eq!(refused(&busy, "index_busy")["pinned_sessions"], 2);
        let dropped = worker.exchange("session.drop", json!({"model": MODEL, "binding": BINDING_WORD, "handle": handle,
                                                             "op_id": 16}), None);
        assert_eq!(dropped.last().unwrap().op, "session.drop", "{}", dropped.last().unwrap().body);
        assert_eq!(pinned_sessions(&worker), 0);
        let detached = worker.ok("index.detach", json!({"vault": "pin"}), &[]);
        assert_eq!(detached["dropped_pinned_sessions"], 0);
    }

    /// A round held in flight by its unread stream: a cyclic turn makes the memory decide every one of
    /// `max_tokens` picks, each a token event of its own.
    fn held_round(worker: &Worker, vault: &str, max_tokens: usize) -> (UnixStream, String) {
        let cycle = format!("{}{}", rendered("loop"), "abcdefghij".repeat(60));
        worker.attach(vault, 1, &[tail(SCOPE_A, 0, &[(1, cycle.as_bytes())])]);
        let stream = worker.send("generate", generate_body(max_tokens, true, Some(binding(vault, &[SCOPE_A], deciding()))),
                                 Some((&chat("loop"), "chat_json")), &[]);
        wait_in_flight(worker, vault, 1, 1);
        (stream, cycle[rendered("loop").len()..].to_owned())
    }

    #[test]
    fn a_detach_without_force_waits_for_the_running_round_and_answers_after_the_unmap() {
        let worker = start();
        #[cfg(target_os = "linux")]
        let regions_before = worker.mapped_regions();
        let max_tokens = 470;
        let (stream, cycle) = held_round(&worker, "drain", max_tokens);
        let detach = worker.send("index.detach", json!({"vault": "drain", "force": false}), None, &[]);
        std::thread::sleep(Duration::from_millis(400));
        assert!(silent(&detach), "the detach answered while its round was in flight");
        let list = worker.list();
        assert_eq!(list["generations"][0]["in_flight"], 1, "{list}");
        assert_eq!(list["generations"][0]["detaching"], true, "{list}");
        refused(&generate(&worker, "loop", 1, Some(binding("drain", &[SCOPE_A], deciding()))), "no_active_generation");

        let frames = read_answer(&stream, "generate");
        let tokens = frames.iter().filter(|f| f.op == "token").count();
        let body = done(&frames);
        assert_eq!(content(body), &cycle[..max_tokens]);
        assert_eq!(tokens, max_tokens);
        check_record(&body["vault_index"], "drain", 1, max_tokens, max_tokens);
        let reply = read_answer(&detach, "index.detach").pop().unwrap();
        assert_eq!(reply.op, "index.detach", "{}", reply.body);
        assert_eq!(reply.body["cancelled_calls"], 0);
        #[cfg(target_os = "linux")]
        assert_eq!(worker.mapped_regions(), regions_before, "the detach answered before the unmap");
        assert_eq!(worker.list()["generations"], json!([]));
    }

    /// The forced detach cancels the round, which ends at its next step; the detach answers once it has
    /// ended and its files are unmapped. Whether the round was still filling its stream or already held by it
    /// when the detach came, the stream is read first, so no order between the two answers is assumed.
    #[test]
    fn a_forced_detach_cancels_the_running_round_with_index_detached() {
        let worker = start();
        #[cfg(target_os = "linux")]
        let regions_before = worker.mapped_regions();
        let max_tokens = 470;
        let (stream, cycle) = held_round(&worker, "force", max_tokens);
        let detach = worker.send("index.detach", json!({"vault": "force", "force": true}), None, &[]);
        let frames = read_answer(&stream, "generate");
        let last = frames.last().unwrap();
        assert_eq!((last.op.as_str(), last.body["outcome"].as_str()), ("final", Some("error")), "{}", last.body);
        assert_eq!(last.body["error"]["code"], "index_detached", "{}", last.body);
        let streamed: String = frames.iter().filter(|f| f.op == "token")
            .map(|f| f.body["text"].as_str().unwrap()).collect();
        assert!(streamed.len() < max_tokens && cycle.starts_with(&streamed), "{streamed}");
        // The cancel ends the round at the mode's next step, or between a step's pick and its token event
        // (the decode's own cancel check): the last step may have no token.
        let steps = last.body["vault_index"]["exact_memory"]["steps"].as_u64().unwrap() as usize;
        assert!(steps == streamed.len() || steps == streamed.len() + 1, "{steps} steps, {} tokens", streamed.len());
        let reply = read_answer(&detach, "index.detach").pop().unwrap();
        assert_eq!(reply.op, "index.detach", "{}", reply.body);
        assert_eq!(reply.body["cancelled_calls"], 1);
        #[cfg(target_os = "linux")]
        assert_eq!(worker.mapped_regions(), regions_before, "the detach answered before the unmap");
        assert_eq!(worker.list()["generations"], json!([]));
    }
}
