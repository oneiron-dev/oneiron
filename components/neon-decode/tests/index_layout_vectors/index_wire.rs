// SPDX-License-Identifier: Apache-2.0
//! Wire v3.4 of the exact index end to end: the device worker started as its own process, driven over its
//! Unix socket with sealed memory descriptors. The files are the Wonder company's layout vectors
//! (`tests/fixtures/onix/layout_20261224/`); tails are moved to other scopes by their header's scope field,
//! which no digest covers. On Linux the worker's own `/proc` entries show that no descriptor is left open
//! after a frame and that a detach has unmapped before it answers.

use neon_decode::{
    client::Client,
    frame::Frame,
    index::writer::{write_tail, SegmentOptions, SegmentWriter},
    index_wire::{digest_word, hex16_word, index_digest, FileEntry},
    transport,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufRead, BufReader},
    os::unix::{fs::DirBuilderExt, net::UnixStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

const BIN: &str = env!("CARGO_BIN_EXE_neon-decode");
const EMPTY_DIGEST: &str = "9bd27289287e1b1059379b31508821e4338cc7fdf7a0a05256783991f57735e7";

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "nd-ix-{}-{}",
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

struct Worker {
    child: Child,
    socket: PathBuf,
    epoch: String,
    hello: Value,
    dir: Dir,
}

impl Worker {
    fn start(config: Value) -> Self {
        let dir = Dir::new();
        let config_path = dir.0.join("device.json");
        fs::write(&config_path, config.to_string()).unwrap();
        let socket = dir.0.join("s");
        let mut child = Command::new(BIN)
            .arg("serve")
            .arg(&config_path)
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

    /// Sends one frame with `files` on `stream` and reads its one reply.
    fn ask_on(&self, stream: &UnixStream, op: &str, id: u64, body: Value, files: &[&File]) -> Frame {
        transport::send_with_descriptors(stream, &Frame::new(op, id, body).at(&self.epoch), files).unwrap();
        let (reply, fd) = transport::recv(stream).unwrap().expect("a reply");
        assert!(fd.is_none());
        assert_eq!(reply.request_id, id);
        assert_eq!(reply.epoch.as_deref(), Some(self.epoch.as_str()));
        reply
    }

    fn ask(&self, op: &str, body: Value, files: &[&File]) -> Frame {
        self.ask_on(&self.connect(), op, 7, body, files)
    }

    /// The reply body of an operation that must succeed.
    fn ok(&self, op: &str, body: Value, files: &[&File]) -> Value {
        let reply = self.ask(op, body, files);
        assert_eq!(reply.op, op, "{op} refused: {}", reply.body);
        reply.body
    }

    /// The refusal body of an operation that must be refused.
    fn refused(&self, op: &str, body: Value, files: &[&File]) -> Value {
        let reply = self.ask(op, body, files);
        assert_eq!(reply.op, "refused", "{op} was not refused: {}", reply.body);
        reply.body
    }

    fn list(&self) -> Value {
        self.ok("index.list", json!({}), &[])
    }

    fn sealed(&self, bytes: &[u8]) -> File {
        transport::readonly_region(&self.dir.0, bytes).unwrap()
    }

    /// Descriptors the worker holds open, once its connection threads have let go of closed sockets.
    #[cfg(target_os = "linux")]
    fn settled_open_descriptors(&self, expected: usize) -> usize {
        let count = || fs::read_dir(format!("/proc/{}/fd", self.child.id())).unwrap().count();
        for _ in 0..100 {
            if count() == expected {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        count()
    }

    /// Index files the worker maps now: its mappings of the memfds this test hands it.
    #[cfg(target_os = "linux")]
    fn mapped_index_files(&self) -> usize {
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

fn vector(name: &str) -> Vec<u8> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/onix/layout_20261224").join(name);
    fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Vector C moved to `scope`.
fn tail_of(scope: u64) -> Vec<u8> {
    let mut bytes = vector("vec_c_tail.onixtail");
    bytes[16..24].copy_from_slice(&scope.to_le_bytes());
    bytes
}

fn sha(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn entry(scope: u64, kind: &str, bytes: &[u8], carry_fd: bool) -> Value {
    json!({"scope": hex16_word(scope), "base": "0000000000000000", "kind": kind, "bytes": bytes.len(),
           "sha256": sha(bytes), "carry_fd": carry_fd})
}

fn staged_entry(scope: u64, kind: &str, bytes: &[u8]) -> Value {
    let mut item = entry(scope, kind, bytes, true);
    item.as_object_mut().unwrap().remove("carry_fd");
    item
}

/// The canonical digest of a file list, from the test's own spelling of the form (answer 22, point 3).
fn digest_of(files: &[Value]) -> String {
    let mut sorted: Vec<(u64, u64, u8, u64, Vec<u8>)> = files
        .iter()
        .map(|file| {
            let kind = match file["kind"].as_str().unwrap() {
                "segment" => 1,
                "text" => 2,
                "tail" => 3,
                other => panic!("{other}"),
            };
            let hex = file["sha256"].as_str().unwrap();
            let raw = (0..32).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect();
            (
                u64::from_str_radix(file["scope"].as_str().unwrap(), 16).unwrap(),
                u64::from_str_radix(file["base"].as_str().unwrap(), 16).unwrap(),
                kind,
                file["bytes"].as_u64().unwrap(),
                raw,
            )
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

fn attach_body(vault: &str, generation: u64, activate: bool, files: &[Value]) -> Value {
    json!({"vault": vault, "generation": generation, "activate": activate, "format": "onix0001_v2",
           "index_digest": digest_of(files), "files": files})
}

fn generation<'a>(list: &'a Value, vault: &str, number: u64) -> &'a Value {
    list["generations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|g| g["vault"] == vault && g["generation"] == number)
        .unwrap_or_else(|| panic!("generation {number} of {vault} is not listed: {list}"))
}

fn numbers(list: &Value, vault: &str) -> Vec<(u64, bool)> {
    list["generations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|g| g["vault"] == vault)
        .map(|g| (g["generation"].as_u64().unwrap(), g["active"].as_bool().unwrap()))
        .collect()
}

pub(super) fn hello_and_observe_advertise_the_index_capability() {
    let worker = Worker::start(json!({"mode": "device", "index": {"page_cache_pages": 64}}));
    let index = &worker.hello["capabilities"]["index"];
    let codecs = if cfg!(all(feature = "index-zstd", target_os = "linux")) { json!([0, 1, 2]) } else { json!([0, 1]) };
    assert_eq!(
        index,
        &json!({"ops": ["index.stage", "index.attach", "index.detach", "index.list"],
                "max_fds_per_frame": 64, "packed_text_codecs": codecs})
    );
    let list = worker.list();
    assert_eq!(list["page_cache_pages"], 64);
    // The library's client speaks the same operations.
    let client = Client::connect(&worker.socket).unwrap();
    assert_eq!(client.index_op("index.list", json!({}), &[]).unwrap(), list);
    let tail = tail_of(5);
    let staged = client
        .index_op("index.stage", json!({"vault": "c", "files": [staged_entry(5, "tail", &tail)]}), &[&worker.sealed(&tail)])
        .unwrap();
    assert_eq!(staged["staged_segments"], json!([sha(&tail)]));
    let refused = client.index_op("index.detach", json!({"vault": "nobody"}), &[]).unwrap_err();
    assert!(refused.contains("unknown_index"), "{refused}");
    assert_eq!(client.index_op("index.detach", json!({"vault": "c"}), &[]).unwrap()["unmapped_bytes"], json!(tail.len()));
    assert_eq!((list["generations"].clone(), list["staged"].clone(), list["mapped_bytes"].clone()),
               (json!([]), json!([]), json!(0)));
    // Every index operation needs the worker's epoch.
    let stream = worker.connect();
    transport::send(&stream, &Frame::new("index.list", 3, json!({})), None).unwrap();
    let (reply, _) = transport::recv(&stream).unwrap().unwrap();
    assert_eq!((reply.op.as_str(), reply.body["code"].as_str()), ("refused", Some("epoch_mismatch")));

    let dir = Dir::new();
    let config = dir.0.join("single.json");
    fs::write(&config, "{}").unwrap();
    let observed = Command::new(BIN).args(["observe", "--execution"]).arg(&config).output().unwrap();
    assert!(observed.status.success(), "{}", String::from_utf8_lossy(&observed.stderr));
    let observed: Value = serde_json::from_slice(&observed.stdout).unwrap();
    assert_eq!(&observed["capabilities"]["index"], index);
    let plain = Command::new(BIN).arg("observe").arg(&config).output().unwrap();
    assert!(serde_json::from_slice::<Value>(&plain.stdout).unwrap().get("capabilities").is_none());
    // The index settings belong to the device worker.
    fs::write(&config, r#"{"index": {"page_cache_pages": 64}}"#).unwrap();
    let refused = Command::new(BIN).arg("observe").arg(&config).output().unwrap();
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("mode: device"));
}

pub(super) fn sixty_four_descriptors_ride_one_frame_sixty_five_are_refused_and_the_worker_stays_usable() {
    let worker = Worker::start(json!({"mode": "device"}));
    #[cfg(target_os = "linux")]
    let open_at_start = worker.settled_open_descriptors(usize::MAX);
    let tails: Vec<Vec<u8>> = (0..66).map(|i| tail_of(0x100 + i)).collect();
    let regions: Vec<File> = tails.iter().map(|bytes| worker.sealed(bytes)).collect();
    let all: Vec<&File> = regions.iter().collect();
    let entries: Vec<Value> = tails.iter().zip(0x100..).map(|(bytes, scope)| staged_entry(scope, "tail", bytes)).collect();

    // 65 descriptors: refused whole, nothing mapped, and the same connection answers the next frame.
    let stream = worker.connect();
    let refused = worker.ask_on(&stream, "index.stage", 11, json!({"vault": "v", "files": entries[..65]}), &all[..65]);
    assert_eq!(refused.op, "refused");
    assert_eq!(refused.body["code"], "invalid_input");
    assert!(refused.body["detail"].as_str().unwrap().contains("max_fds_per_frame 64"), "{}", refused.body);
    // 66: the kernel cuts the list at the room of 65; refused the same way.
    let refused = worker.ask_on(&stream, "index.attach", 12, json!({}), &all[..66]);
    assert_eq!((refused.op.as_str(), refused.body["code"].as_str()), ("refused", Some("invalid_input")));
    let listed = worker.ask_on(&stream, "index.list", 13, json!({}), &[]);
    assert_eq!((listed.body["staged"].clone(), listed.body["mapped_bytes"].clone()), (json!([]), json!(0)));
    drop(stream);
    #[cfg(target_os = "linux")]
    {
        assert_eq!(worker.settled_open_descriptors(open_at_start), open_at_start);
        assert_eq!(worker.mapped_index_files(), 0);
    }

    // 64 descriptors in one index.stage frame.
    let staged = worker.ok("index.stage", json!({"vault": "v", "files": entries[..64]}), &all[..64]);
    assert_eq!(staged["staged_segments"].as_array().unwrap().len(), 64);
    let total: u64 = tails[..64].iter().map(|t| t.len() as u64).sum();
    assert_eq!((staged["mapped_bytes"].as_u64(), staged["staged_total_bytes"].as_u64()), (Some(total), Some(total)));
    #[cfg(target_os = "linux")]
    {
        assert_eq!(worker.settled_open_descriptors(open_at_start), open_at_start, "descriptors piled up");
        assert_eq!(worker.mapped_index_files(), 64);
    }
    assert_eq!(worker.list()["staged"].as_array().unwrap().len(), 64);

    // One generation of the 64 staged tails, no descriptor; then 64 descriptors in one index.attach frame.
    let named: Vec<Value> = tails[..64].iter().zip(0x100..).map(|(bytes, scope)| entry(scope, "tail", bytes, false)).collect();
    let attached = worker.ok("index.attach", attach_body("v", 1, true, &named), &[]);
    assert_eq!(attached["kept_segments"].as_array().unwrap().len(), 64);
    assert_eq!((attached["mapped_segments"].clone(), attached["newly_mapped_bytes"].clone()), (json!([]), json!(0)));
    let carried: Vec<Value> = tails[..64].iter().zip(0x100..).map(|(bytes, scope)| entry(scope, "tail", bytes, true)).collect();
    let fresh = worker.ok("index.attach", attach_body("w", 1, true, &carried), &all[..64]);
    assert_eq!(fresh["mapped_segments"].as_array().unwrap().len(), 64);
    assert_eq!(fresh["newly_mapped_bytes"].as_u64(), Some(total));
    let list = worker.list();
    assert_eq!(list["staged"], json!([]));
    assert_eq!(generation(&list, "v", 1)["files_count"], 64);
    assert_eq!(list["mapped_bytes"].as_u64(), Some(2 * total));
    #[cfg(target_os = "linux")]
    {
        assert_eq!(worker.settled_open_descriptors(open_at_start), open_at_start);
        assert_eq!(worker.mapped_index_files(), 128);
    }

    // A frame of another operation with two descriptors ends its connection without a reply, as before;
    // the worker serves the next connection.
    let stream = worker.connect();
    transport::send_with_descriptors(&stream, &Frame::new("hello", 14, json!({})).at(&worker.epoch), &all[..2])
        .unwrap();
    assert!(!matches!(transport::recv(&stream), Ok(Some(_))));
    // One descriptor on an index operation that takes none.
    assert_eq!(worker.refused("index.list", json!({}), &all[..1])["code"], "invalid_input");
    assert_eq!(worker.refused("index.detach", json!({"vault": "v"}), &all[..1])["code"], "invalid_input");

    let detached = worker.ok("index.detach", json!({"vault": "v"}), &[]);
    assert_eq!(detached["unmapped_segments"].as_array().unwrap().len(), 64);
    #[cfg(target_os = "linux")]
    assert_eq!(worker.mapped_index_files(), 64, "vault w keeps its 64 files; v's are unmapped before the reply");
    worker.ok("index.detach", json!({"vault": "w"}), &[]);
    #[cfg(target_os = "linux")]
    {
        assert_eq!(worker.mapped_index_files(), 0);
        assert_eq!(worker.settled_open_descriptors(open_at_start), open_at_start);
    }
    assert_eq!(worker.list()["mapped_bytes"], 0);
}

pub(super) fn stage_then_attach_by_digest_the_empty_attach_and_the_file_list_refusals() {
    let worker = Worker::start(json!({"mode": "device"}));
    let (segment, text) = (vector("vec_a_clean.derived.onx"), vector("vec_a_clean.derived.text"));
    let tail = tail_of(8);
    let (segment_fd, text_fd, tail_fd) = (worker.sealed(&segment), worker.sealed(&text), worker.sealed(&tail));

    // Form B and a tail staged, then attached with no descriptor.
    let staged = worker.ok(
        "index.stage",
        json!({"vault": "v", "files": [staged_entry(7, "segment", &segment), staged_entry(7, "text", &text),
                                       staged_entry(8, "tail", &tail)]}),
        &[&segment_fd, &text_fd, &tail_fd],
    );
    assert_eq!(staged["staged_segments"], json!([sha(&segment), sha(&text), sha(&tail)]));
    let list = worker.list();
    assert_eq!(list["staged"].as_array().unwrap().len(), 3);
    assert_eq!(list["generations"], json!([]));
    let files = [entry(7, "segment", &segment, false), entry(7, "text", &text, false), entry(8, "tail", &tail, false)];
    let attached = worker.ok("index.attach", attach_body("v", 2, true, &files), &[]);
    assert_eq!(attached["kept_segments"], json!([sha(&segment), sha(&text), sha(&tail)]));
    assert_eq!(attached["index_digest"].as_str(), Some(digest_of(&files).as_str()));
    assert_eq!((attached["active"].clone(), attached["idempotent_retry"].clone(), attached["replaced_handle"].clone()),
               (json!(true), json!(false), Value::Null));
    assert_eq!(attached["mapped_bytes"].as_u64(), Some((segment.len() + text.len() + tail.len()) as u64));
    let list = worker.list();
    assert_eq!(list["staged"], json!([]));
    let listed = generation(&list, "v", 2);
    assert_eq!((listed["handle"].clone(), listed["active"].clone(), listed["pinned_sessions"].clone(),
                listed["in_flight"].clone(), listed["files_count"].clone()),
               (attached["handle"].clone(), json!(true), json!(0), json!(0), json!(3)));
    assert_eq!(listed["segments"][0]["sha256"].as_str(), Some(sha(&segment).as_str()));
    assert_eq!(listed["segments"][0]["refcount"], 1);

    // The library's digest agrees with the test's own spelling of the form.
    let parsed: Vec<FileEntry> = Vec::new();
    assert_eq!(digest_word(&index_digest(&parsed)), EMPTY_DIGEST);
    assert_eq!(digest_of(&[]), EMPTY_DIGEST);

    // The empty attach: a valid generation that holds nothing; its digest is the vector of answer 23.
    let empty = worker.ok("index.attach", json!({"vault": "v", "generation": 3, "activate": true,
                                                  "format": "onix0001_v2", "index_digest": EMPTY_DIGEST, "files": []}), &[]);
    assert_eq!((empty["files_count"].clone(), empty["mapped_bytes"].clone()), (json!(0), json!(0)));
    assert_eq!((empty["replaced_handle"].clone(), empty["previous_unmapped"].clone()),
               (attached["handle"].clone(), json!(true)));
    let list = worker.list();
    assert_eq!(numbers(&list, "v"), [(3, true)]);
    assert_eq!(list["mapped_bytes"], 0);

    // An unknown digest without a descriptor.
    let unknown = worker.refused("index.attach", attach_body("v", 4, true, &files), &[]);
    assert_eq!(unknown["code"], "unknown_segment");
    // A wrong index_digest.
    let mut body = attach_body("v", 4, true, &[entry(8, "tail", &tail, true)]);
    body["index_digest"] = json!(EMPTY_DIGEST);
    let mismatch = worker.refused("index.attach", body, &[&tail_fd]);
    assert_eq!(mismatch["code"], "index_digest_mismatch");
    assert_eq!(mismatch["computed"].as_str(), Some(digest_of(&[entry(8, "tail", &tail, true)]).as_str()));
    // The count of carried files must be the count of descriptors.
    let mismatch = worker.refused("index.attach", attach_body("v", 4, true, &[entry(8, "tail", &tail, true)]), &[]);
    assert_eq!(mismatch["code"], "invalid_input");
    let stage_count = worker.refused("index.stage", json!({"vault": "v", "files": [staged_entry(8, "tail", &tail)]}), &[]);
    assert_eq!(stage_count["code"], "invalid_input");
    // A descriptor whose bytes are not the sha256 named.
    let lying = worker.refused("index.stage", json!({"vault": "v", "files": [staged_entry(8, "tail", &tail)]}),
                               &[&worker.sealed(&tail_of(9))]);
    assert_eq!(lying["code"], "invalid_input");
    // A file of 0 bytes, uppercase or short hex, kind 4, a duplicate part, an unknown key.
    let refusals = [
        (json!({"bytes": 0}), "invalid_input"),
        (json!({"scope": "000000000000000A"}), "invalid_input"),
        (json!({"base": "000000000000000"}), "invalid_input"),
        (json!({"scope": 8}), "invalid_input"),
        (json!({"sha256": sha(&tail).to_uppercase()}), "invalid_input"),
        (json!({"sha256": &sha(&tail)[2..]}), "invalid_input"),
        (json!({"kind": 4}), "invalid_input"),
        (json!({"kind": "packed"}), "invalid_input"),
        (json!({"role": "segment"}), "invalid_request"),
    ];
    for (change, code) in refusals {
        let mut item = entry(8, "tail", &tail, true);
        for (key, value) in change.as_object().unwrap() {
            item[key] = value.clone();
        }
        let mut body = attach_body("v", 4, true, &[]);
        body["files"] = json!([item]);
        let refusal = worker.refused("index.attach", body, &[&tail_fd]);
        assert_eq!(refusal["code"], code, "{change}: {refusal}");
    }
    let twice = [entry(8, "tail", &tail, true), entry(8, "tail", &tail, true)];
    assert_eq!(worker.refused("index.attach", attach_body("v", 4, true, &twice), &[&tail_fd, &tail_fd])["code"],
               "invalid_input");
    for (key, value) in [("activate", Value::Null), ("format", json!("csm8sto1")), ("index_digest", json!("sha256:00"))] {
        let mut body = attach_body("v", 4, true, &[]);
        if value.is_null() {
            body.as_object_mut().unwrap().remove(key);
        } else {
            body[key] = value;
        }
        let refusal = worker.refused("index.attach", body, &[]);
        assert!(matches!(refusal["code"].as_str(), Some("invalid_request" | "invalid_input")), "{key}: {refusal}");
    }
    assert_eq!(numbers(&worker.list(), "v"), [(3, true)]);
    assert_eq!(worker.list()["mapped_bytes"], 0);
}

pub(super) fn the_pairing_rule_refuses_its_three_cases_and_takes_form_a_and_form_b() {
    let worker = Worker::start(json!({"mode": "device"}));
    let packed = vector("vec_a_clean_lz4.packed.onx");
    let (segment, text) = (vector("vec_a_clean.derived.onx"), vector("vec_a_clean.derived.text"));
    let other_text = vector("vec_b_hole_canonical.derived.text");
    let fd = |bytes: &[u8]| worker.sealed(bytes);

    // 1. A packed segment (flag bit 5) has no text entry.
    let files = [entry(7, "segment", &packed, true), entry(7, "text", &text, true)];
    let refusal = worker.refused("index.attach", attach_body("v", 1, true, &files), &[&fd(&packed), &fd(&text)]);
    assert_eq!(refusal["code"], "invalid_input", "{refusal}");
    // 2. A dense segment with pages needs its text, of exactly n_pages * 16384 bytes.
    let files = [entry(7, "segment", &segment, true)];
    let refusal = worker.refused("index.attach", attach_body("v", 1, true, &files), &[&fd(&segment)]);
    assert_eq!(refusal["code"], "invalid_input", "{refusal}");
    let files = [entry(7, "segment", &segment, true), entry(7, "text", &other_text, true)];
    let refusal = worker.refused("index.attach", attach_body("v", 1, true, &files), &[&fd(&segment), &fd(&other_text)]);
    assert_eq!(refusal["code"], "invalid_input", "{refusal}");
    // 3. A text entry without its dense segment, and beside a segment with no page.
    let files = [entry(7, "text", &text, true)];
    let refusal = worker.refused("index.attach", attach_body("v", 1, true, &files), &[&fd(&text)]);
    assert_eq!(refusal["code"], "invalid_input", "{refusal}");
    let gap = SegmentWriter::new(11, 0, 16384, SegmentOptions::default()).unwrap().build().unwrap();
    let gap = gap.dense_segment().to_vec();
    assert_eq!(neon_decode::index::format::SegmentHeader::parse(&gap).unwrap().n_pages, 0);
    let page_of_text = vec![0xFF_u8; 16384];
    let files = [entry(11, "segment", &gap, true), entry(11, "text", &page_of_text, true)];
    let refusal = worker.refused("index.attach", attach_body("v", 1, true, &files), &[&fd(&gap), &fd(&page_of_text)]);
    assert_eq!(refusal["code"], "invalid_input", "{refusal}");
    let alone = worker.ok("index.attach", attach_body("g", 1, true, &[entry(11, "segment", &gap, true)]), &[&fd(&gap)]);
    assert_eq!(alone["files_count"], 1);
    worker.ok("index.detach", json!({"vault": "g"}), &[]);
    assert_eq!(worker.list()["mapped_bytes"], 0, "a refused attach left a file mapped");

    // Form A alone, and form B as a pair, each a generation of its own vault; a tail beside form A.
    let tail = tail_of(9);
    let files = [entry(7, "segment", &packed, true), entry(9, "tail", &tail, true)];
    let a = worker.ok("index.attach", attach_body("a", 1, true, &files), &[&fd(&packed), &fd(&tail)]);
    assert_eq!(a["mapped_segments"], json!([sha(&packed), sha(&tail)]));
    let files = [entry(7, "segment", &segment, true), entry(7, "text", &text, true)];
    let b = worker.ok("index.attach", attach_body("b", 1, true, &files), &[&fd(&segment), &fd(&text)]);
    assert_eq!(b["files_count"], 2);
    // The header names its scope: a segment of scope 7 named as scope 8 is refused.
    let mut misnamed = entry(7, "segment", &packed, true);
    misnamed["scope"] = json!(hex16_word(8));
    let refusal = worker.refused("index.attach", attach_body("c", 1, true, &[misnamed]), &[&fd(&packed)]);
    assert_eq!(refusal["code"], "invalid_input");

    // A packed part in a codec this build does not read: refused by name, nothing mapped.
    let zstd = vector("vec_a_clean_zstd1.packed.onx");
    let before = worker.list()["mapped_bytes"].clone();
    let staged = worker.ask("index.stage", json!({"vault": "z", "files": [staged_entry(7, "segment", &zstd)]}), &[&fd(&zstd)]);
    if cfg!(all(feature = "index-zstd", target_os = "linux")) {
        assert_eq!(staged.op, "index.stage", "{}", staged.body);
        assert_eq!(staged.body["staged_segments"], json!([sha(&zstd)]));
    } else {
        assert_eq!(staged.op, "refused");
        assert_eq!(staged.body["code"], "unsupported_codec", "{}", staged.body);
        assert_eq!(worker.list()["mapped_bytes"], before);
        let files = [entry(7, "segment", &zstd, true)];
        let refusal = worker.refused("index.attach", attach_body("z", 1, true, &files), &[&fd(&zstd)]);
        assert_eq!(refusal["code"], "unsupported_codec");
    }
}

pub(super) fn generations_move_forward_retries_answer_the_same_handle_and_detach_clears_what_it_names() {
    let worker = Worker::start(json!({"mode": "device"}));
    let (seven, eight, nine) = (tail_of(7), tail_of(8), tail_of(9));
    let fd = |bytes: &[u8]| worker.sealed(bytes);
    let g10 = worker.ok("index.attach", attach_body("v", 10, true, &[entry(7, "tail", &seven, true)]), &[&fd(&seven)]);
    let files11 = [entry(7, "tail", &seven, false), entry(8, "tail", &eight, true)];

    // generation_conflict: the same number with other files.
    let conflict = worker.refused("index.attach", attach_body("v", 10, true, &[entry(8, "tail", &eight, true)]), &[&fd(&eight)]);
    assert_eq!((conflict["code"].clone(), conflict["handle"].clone()), (json!("generation_conflict"), g10["handle"].clone()));
    // A retry answers the same handle, maps nothing and closes the redundant descriptor.
    let retry = worker.ok("index.attach", attach_body("v", 10, true, &[entry(7, "tail", &seven, true)]), &[&fd(&seven)]);
    assert_eq!((retry["handle"].clone(), retry["idempotent_retry"].clone(), retry["newly_mapped_bytes"].clone()),
               (g10["handle"].clone(), json!(true), json!(0)));

    // Installed for pins only: the active generation does not move.
    let g11 = worker.ok("index.attach", attach_body("v", 11, false, &files11), &[&fd(&eight)]);
    assert_eq!((g11["active"].clone(), g11["replaced_handle"].clone()), (json!(false), Value::Null));
    assert_eq!(g11["kept_segments"], json!([sha(&seven)]));
    assert_eq!(numbers(&worker.list(), "v"), [(10, true), (11, false)]);
    // An older generation cannot become active.
    let stale = worker.refused("index.attach", attach_body("v", 9, true, &[entry(9, "tail", &nine, true)]), &[&fd(&nine)]);
    assert_eq!(stale, json!({"code": "stale_generation", "message": "stale_generation", "vault": "v",
                             "generation": 9, "active_generation": 10}));
    // ... but it may be installed for a replay.
    let g9 = worker.ok("index.attach", attach_body("v", 9, false, &[entry(9, "tail", &nine, true)]), &[&fd(&nine)]);

    // A promotion is an activation: generation 10, read by nobody, is unmapped before the reply.
    let promoted = worker.ok("index.attach", attach_body("v", 11, true, &files11), &[&fd(&eight)]);
    assert_eq!((promoted["handle"].clone(), promoted["active"].clone(), promoted["idempotent_retry"].clone()),
               (g11["handle"].clone(), json!(true), json!(true)));
    assert_eq!((promoted["replaced_handle"].clone(), promoted["previous_unmapped"].clone(),
                promoted["previous_sessions"].clone(), promoted["previous_in_flight"].clone()),
               (g10["handle"].clone(), json!(true), json!(0), json!(0)));
    assert_eq!(numbers(&worker.list(), "v"), [(9, false), (11, true)]);
    // An attach never demotes: the active generation attached again with "activate": false stays active.
    let again = worker.ok("index.attach", attach_body("v", 11, false, &files11), &[&fd(&eight)]);
    assert_eq!((again["handle"].clone(), again["active"].clone()), (g11["handle"].clone(), json!(true)));
    let stale = worker.refused("index.attach", attach_body("v", 9, true, &[entry(9, "tail", &nine, false)]), &[]);
    assert_eq!(stale["code"], "stale_generation");

    // A staged file survives a before_generation detach unless clear_staged says otherwise.
    let ten = tail_of(10);
    worker.ok("index.stage", json!({"vault": "v", "files": [staged_entry(10, "tail", &ten)]}), &[&fd(&ten)]);
    let detached = worker.ok("index.detach", json!({"vault": "v", "before_generation": 11}), &[]);
    assert_eq!(detached, json!({"detached": true, "unmapped_handles": [g9["handle"]],
                                "unmapped_segments": [sha(&nine)], "unmapped_bytes": nine.len(),
                                "cancelled_calls": 0, "dropped_pinned_sessions": 0}));
    let list = worker.list();
    assert_eq!(numbers(&list, "v"), [(11, true)]);
    assert_eq!(list["staged"].as_array().unwrap().len(), 1);
    let nothing = worker.ok("index.detach", json!({"vault": "v", "before_generation": 11, "clear_staged": true}), &[]);
    assert_eq!((nothing["unmapped_handles"].clone(), nothing["unmapped_segments"].clone()), (json!([]), json!([sha(&ten)])));
    assert_eq!(worker.list()["staged"], json!([]));

    // By handle, then the whole vault; an unknown handle or vault is unknown_index.
    let by_handle = worker.ok("index.detach", json!({"handle": g11["handle"]}), &[]);
    assert_eq!(by_handle["unmapped_handles"], json!([g11["handle"]]));
    assert_eq!(by_handle["unmapped_bytes"].as_u64(), Some((seven.len() + eight.len()) as u64));
    assert_eq!(worker.refused("index.detach", json!({"handle": g11["handle"]}), &[])["code"], "unknown_index");
    assert_eq!(worker.refused("index.detach", json!({"vault": "v"}), &[])["code"], "unknown_index");
    assert_eq!(worker.refused("index.detach", json!({"vault": "v", "handle": "ix-0"}), &[])["code"], "invalid_request");
    assert_eq!(worker.refused("index.detach", json!({"before_generation": 3}), &[])["code"], "invalid_request");
    let list = worker.list();
    assert_eq!((list["generations"].clone(), list["mapped_bytes"].clone()), (json!([]), json!(0)));
    #[cfg(target_os = "linux")]
    assert_eq!(worker.mapped_index_files(), 0);
}

/// A refused stage leaves nothing of its request staged or mapped, and a refused stage or attach of a new vault
/// leaves no vault behind: a vault detach then answers `unknown_index`. The input: one 16384-byte ONIXTAIL
/// sent in one frame as a text file and as a tail at the same (scope, base); the text entry opens (a text file
/// has no header), the tail entry finds the digest held as text.
pub(super) fn a_refused_stage_or_attach_leaves_nothing_mapped_and_no_vault() {
    let worker = Worker::start(json!({"mode": "device"}));
    let turn = vec![b'a'; 16255];
    let tail = write_tail(7, 0, &[(1, &turn[..])]).unwrap();
    assert_eq!(tail.len(), 16384);
    let (a, b) = (worker.sealed(&tail), worker.sealed(&tail));
    let body = json!({"vault": "v", "files": [staged_entry(7, "text", &tail), staged_entry(7, "tail", &tail)]});
    let refused = worker.refused("index.stage", body, &[&a, &b]);
    assert_eq!(refused["code"], "invalid_input");
    assert!(refused["detail"].as_str().unwrap().contains("files[1]"), "{refused}");
    let list = worker.list();
    assert_eq!((list["staged"].clone(), list["mapped_bytes"].clone()), (json!([]), json!(0)), "{list}");
    #[cfg(target_os = "linux")]
    assert_eq!(worker.mapped_index_files(), 0);
    assert_eq!(worker.refused("index.detach", json!({"vault": "v"}), &[])["code"], "unknown_index");
    // An attach of a new vault refused by the pairing rule (a text file with no segment).
    let text = entry(7, "text", &tail, true);
    let refused = worker.refused("index.attach", attach_body("w", 1, true, &[text]), &[&a]);
    assert_eq!(refused["code"], "invalid_input", "{refused}");
    assert_eq!(worker.refused("index.detach", json!({"vault": "w"}), &[])["code"], "unknown_index");
    assert_eq!(worker.list()["generations"], json!([]));
}
