// SPDX-License-Identifier: Apache-2.0
//! Wire v3.4 of the exact index end to end: the device worker started as its own process, driven over its
//! Unix socket with sealed memory descriptors. The files are the Wonder company's layout vectors
//! (`tests/fixtures/onix/layout_20261224/`); tails are moved to other scopes by their header's scope field,
//! which no digest covers. On Linux the worker's own `/proc` entries show that no descriptor is left open
//! after a frame and that a detach has unmapped before it answers.

use neon_decode::{
    frame::Frame,
    index::writer::{write_tail, SegmentOptions, SegmentWriter},
    index_wire::{digest_word, hex16_word, index_digest, FileEntry},
    transport,
};
use serde_json::{json, Value};
use std::{
    fs::{self, File},
    process::Command,
};

#[path = "index_registry.rs"]
mod registry;
use super::vector;
#[path = "../support/worker.rs"]
mod worker;
#[path = "../support/index_digest.rs"]
mod index_digest;
use worker::{Dir, Worker, BIN};
use index_digest::{attach_body, digest_of, sha};

const EMPTY_DIGEST: &str = "9bd27289287e1b1059379b31508821e4338cc7fdf7a0a05256783991f57735e7";

#[cfg(target_os = "linux")]
impl Worker {
    fn settled_open_descriptors(&self) -> usize {
        use std::time::{Duration, Instant};
        let deadline = Instant::now() + Duration::from_secs(2);
        let pid = self.child.id();
        // With no model loaded, only the listener remains once peer threads
        // have dropped the last socket clones. Count actual descriptors then.
        let tasks = format!("/proc/{pid}/task");
        while fs::read_dir(&tasks).unwrap().count() > 1 && Instant::now() < deadline {
            std::thread::yield_now();
        }
        fs::read_dir(format!("/proc/{pid}/fd")).unwrap().count()
    }
}

/// Vector C moved to `scope`.
fn tail_of(scope: u64) -> Vec<u8> {
    let mut bytes = vector(super::TAIL);
    bytes[16..24].copy_from_slice(&scope.to_le_bytes());
    bytes
}

fn entry(scope: u64, kind: &str, bytes: &[u8], carry_fd: bool) -> Value {
    let mut file = staged_entry(scope, kind, bytes);
    file["carry_fd"] = json!(carry_fd);
    file
}

fn staged_entry(scope: u64, kind: &str, bytes: &[u8]) -> Value {
    index_digest::staged(scope, 0, kind, bytes)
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
    let index = &worker.client.hello["capabilities"]["index"];
    let codecs = if super::ZSTD { json!([0, 1, 2]) } else { json!([0, 1]) };
    assert_eq!(
        index,
        &json!({"ops": ["index.stage", "index.attach", "index.detach", "index.list"],
                "max_fds_per_frame": 64, "packed_text_codecs": codecs})
    );
    use neon_decode::index_wire::carries_index_files;
    assert!(carries_index_files("index.stage") && carries_index_files("index.attach"));
    assert!(!carries_index_files("index.detach") && !carries_index_files("model.load"));
    let list = worker.list();
    assert_eq!(list["page_cache_pages"], 64);
    assert_eq!(Worker::device().list()["page_cache_pages"], 4096);
    let configured = Worker::start(json!({"mode":"device","index":{"page_cache_pages":1024}}));
    assert_eq!(configured.list()["page_cache_pages"], 1024);
    // The library's client speaks the same operations.
    let client = &worker.client;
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
    for op in ["index.list", "index.stage", "index.attach", "index.detach"] {
        transport::send(&stream, &Frame::new(op, 3, json!({})), None).unwrap();
        let (reply, fd) = transport::recv(&stream).unwrap().unwrap();
        assert!(fd.is_none());
        assert_eq!(reply.op, "refused", "{op}");
        assert_eq!(reply.body["code"], "epoch_mismatch", "{op}");
    }

    let dir = Dir::new();
    let config = dir.config(&json!({}));
    let observed = worker::process::output(Command::new(BIN).args(["observe", "--execution"]).arg(&config));
    assert_eq!(observed.as_object().unwrap().keys().collect::<Vec<_>>(), ["identity", "execution", "capabilities"]);
    assert_eq!(&observed["capabilities"]["index"], index);
    let memory = &observed["capabilities"]["exact_memory"];
    assert_eq!(memory, &neon_decode::exact_memory_wire::capability());
    let defaults = worker::exact_memory_defaults();
    let keys: Vec<_> = defaults.as_object().unwrap().keys().collect();
    assert_eq!(keys.len(), 12);
    assert_eq!(memory, &json!({"modes": ["csm8_cursor_mix_v2_text"], "params": keys}));
    let advertised = client.hello["capabilities"].get("exact_memory");
    assert_eq!(advertised, cfg!(any(feature = "keepsake", feature = "qwen35")).then_some(memory));
    let plain = worker::process::stdout(Command::new(BIN).arg("observe").arg(&config));
    assert_eq!(plain, format!("{}\n", observed["identity"]).as_bytes());
    assert!(observed["identity"].get("capabilities").is_none());
    // The index settings belong to the device worker.
    fs::write(&config, r#"{"index": {"page_cache_pages": 64}}"#).unwrap();
    let refused = Command::new(BIN).arg("observe").arg(&config).output().unwrap();
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("mode: device"));
}

pub(super) fn sixty_four_descriptors_ride_one_frame_sixty_five_are_refused_and_the_worker_stays_usable() {
    let worker = Worker::device();
    #[cfg(target_os = "linux")]
    let open_at_start = worker.settled_open_descriptors();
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
        assert_eq!(worker.settled_open_descriptors(), open_at_start);
        assert_eq!(worker.mapped_regions(), 0);
    }

    // 64 descriptors in one index.stage frame.
    let staged = worker.ok("index.stage", json!({"vault": "v", "files": entries[..64]}), &all[..64]);
    assert_eq!(staged["staged_segments"].as_array().unwrap().len(), 64);
    let total: u64 = tails[..64].iter().map(|t| t.len() as u64).sum();
    assert_eq!((staged["mapped_bytes"].as_u64(), staged["staged_total_bytes"].as_u64()), (Some(total), Some(total)));
    #[cfg(target_os = "linux")]
    {
        assert_eq!(worker.settled_open_descriptors(), open_at_start, "descriptors piled up");
        assert_eq!(worker.mapped_regions(), 64);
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
        assert_eq!(worker.settled_open_descriptors(), open_at_start);
        assert_eq!(worker.mapped_regions(), 128);
    }

    // A frame of another operation with two descriptors ends its connection without a reply, as before;
    // the worker serves the next connection.
    let stream = worker.connect();
    transport::send_with_descriptors(&stream, &Frame::new("hello", 14, json!({})).at(&worker.client.epoch), &all[..2])
        .unwrap();
    assert!(!matches!(transport::recv(&stream), Ok(Some(_))));
    // One descriptor on an index operation that takes none.
    assert_eq!(worker.refused("index.list", json!({}), &all[..1])["code"], "invalid_input");
    assert_eq!(worker.refused("index.detach", json!({"vault": "v"}), &all[..1])["code"], "invalid_input");

    let detached = worker.ok("index.detach", json!({"vault": "v"}), &[]);
    assert_eq!(detached["unmapped_segments"].as_array().unwrap().len(), 64);
    #[cfg(target_os = "linux")]
    assert_eq!(worker.mapped_regions(), 64, "vault w keeps its 64 files; v's are unmapped before the reply");
    worker.ok("index.detach", json!({"vault": "w"}), &[]);
    #[cfg(target_os = "linux")]
    {
        assert_eq!(worker.mapped_regions(), 0);
        assert_eq!(worker.settled_open_descriptors(), open_at_start);
    }
    assert_eq!(worker.list()["mapped_bytes"], 0);
}

pub(super) fn stage_then_attach_by_digest_the_empty_attach_and_the_file_list_refusals() {
    let worker = Worker::device();
    let (segment, text) = (vector(super::VECTORS[0].segment), vector(super::VECTORS[0].text));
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
    assert_eq!(digest_word(&index_digest(&[])), EMPTY_DIGEST);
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
    let carried = [entry(8, "tail", &tail, true)];
    let mut body = attach_body("v", 4, true, &carried);
    body["index_digest"] = json!(EMPTY_DIGEST);
    let mismatch = worker.refused("index.attach", body, &[&tail_fd]);
    assert_eq!(mismatch["code"], "index_digest_mismatch");
    assert_eq!(mismatch["computed"].as_str(), Some(digest_of(&carried).as_str()));
    // The count of carried files must be the count of descriptors.
    let mismatch = worker.refused("index.attach", attach_body("v", 4, true, &carried), &[]);
    assert_eq!(mismatch["code"], "invalid_input");
    let stage_count = worker.refused("index.stage", json!({"vault": "v", "files": [staged_entry(8, "tail", &tail)]}), &[]);
    assert_eq!(stage_count["code"], "invalid_input");
    // A descriptor whose bytes are not the sha256 named.
    let lying = worker.refused("index.stage", json!({"vault": "v", "files": [staged_entry(8, "tail", &tail)]}),
                               &[&worker.sealed(&tail_of(9))]);
    assert_eq!(lying["code"], "invalid_input");
    for (key, value) in [
        ("bytes", json!(0)),
        ("scope", json!("000000000000000A")),
        ("base", json!("000000000000000")),
        ("scope", json!(8)),
        ("sha256", json!(sha(&tail).to_uppercase())),
        ("sha256", json!(&sha(&tail)[2..])),
        ("kind", json!(4)),
        ("kind", json!("packed")),
        ("kind", json!("Segment")),
        ("kind", json!("")),
        ("role", json!("segment")),
        ("carry_fd", Value::Null),
    ] {
        let mut item = staged_entry(8, "tail", &tail);
        let mut body = attach_body("v", 4, true, &[]);
        if key != "carry_fd" {
            item["carry_fd"] = json!(true);
            item[key] = value;
        }
        body["files"] = json!([item]);
        let refusal = worker.refused("index.attach", body, &[&tail_fd]);
        let code = if matches!(key, "carry_fd" | "role") { "invalid_request" } else { "invalid_input" };
        assert_eq!(refusal["code"], code, "{item}: {refusal}");
    }
    let stage = json!({"vault":"v", "files":[entry(8, "tail", &tail, false)]});
    assert_eq!(worker.refused("index.stage", stage, &[&tail_fd])["code"], "invalid_request");
    for kind in ["tail", "text"] {
        let twice = [entry(8, kind, &tail, true), entry(8, kind, &tail, true)];
        let refused = worker.refused("index.attach", attach_body("v", 4, true, &twice), &[&tail_fd, &tail_fd]);
        assert_eq!(refused["code"], "invalid_input");
        assert!(refused["detail"].as_str().unwrap().contains("repeats"));
    }
    for (key, value) in [
        ("activate", None),
        ("files", None),
        ("format", Some("csm8sto1")),
        ("index_digest", Some("sha256:00")),
    ] {
        let mut body = attach_body("v", 4, true, &[]);
        let code = if let Some(word) = value {
            body[key] = json!(word);
            "invalid_input"
        } else {
            body.as_object_mut().unwrap().remove(key);
            "invalid_request"
        };
        let refusal = worker.refused("index.attach", body, &[]);
        assert_eq!(refusal["code"], code, "{key}: {refusal}");
    }
    assert_eq!(numbers(&worker.list(), "v"), [(3, true)]);
    assert_eq!(worker.list()["mapped_bytes"], 0);
}

pub(super) fn the_pairing_rule_refuses_its_three_cases_and_takes_form_a_and_form_b() {
    let worker = Worker::device();
    let packed = vector(&super::VECTORS[0].packed("lz4"));
    let (segment, text) = (vector(super::VECTORS[0].segment), vector(super::VECTORS[0].text));
    let other_text = vector(super::VECTORS[1].text);
    let fd = |bytes: &[u8]| worker.sealed(bytes);

    let gap = SegmentWriter::new(11, 0, 16384, SegmentOptions::default()).unwrap().build().unwrap();
    let gap = gap.dense_segment();
    assert_eq!(neon_decode::index::format::SegmentHeader::parse(gap).unwrap().n_pages, 0);
    let page_of_text = vec![0xFF_u8; 16384];
    // A dense segment with live pages needs exactly its own text. Packed
    // and empty segments reject any text, and text cannot stand alone.
    let rejected = |scope, files: &[(&str, &[u8])]| {
        let list: Vec<_> = files.iter().map(|(kind, bytes)| entry(scope, kind, bytes, true)).collect();
        let regions: Vec<_> = files.iter().map(|(_, bytes)| fd(bytes)).collect();
        let body = attach_body("v", 1, true, &list);
        let refusal = worker.refused("index.attach", body, &regions.iter().collect::<Vec<_>>());
        assert_eq!(refusal["code"], "invalid_input", "{list:?}: {refusal}");
    };
    rejected(7, &[("segment", &packed), ("text", &text)]);
    rejected(7, &[("segment", &segment)]);
    rejected(7, &[("segment", &segment), ("text", &other_text)]);
    rejected(7, &[("text", &text)]);
    rejected(11, &[("segment", gap), ("text", &page_of_text)]);
    let alone = worker.ok("index.attach", attach_body("g", 1, true, &[entry(11, "segment", gap, true)]), &[&fd(gap)]);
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
    let misnamed = entry(8, "segment", &packed, true);
    let refusal = worker.refused("index.attach", attach_body("c", 1, true, &[misnamed]), &[&fd(&packed)]);
    assert_eq!(refusal["code"], "invalid_input");

    // A packed part in a codec this build does not read: refused by name, nothing mapped.
    let zstd = vector(&super::VECTORS[0].packed("zstd1"));
    let before = worker.list()["mapped_bytes"].clone();
    let body = json!({"vault": "z", "files": [staged_entry(7, "segment", &zstd)]});
    let staged = worker.ask_on(&worker.connect(), "index.stage", 7, body, &[&fd(&zstd)]);
    if super::ZSTD {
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
    let worker = Worker::device();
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
    assert_eq!(worker.mapped_regions(), 0);
}

/// A refused stage leaves nothing of its request staged or mapped, and a refused stage or attach of a new vault
/// leaves no vault behind: a vault detach then answers `unknown_index`. The input: one 16384-byte ONIXTAIL
/// sent in one frame as a text file and as a tail at the same (scope, base); the text entry opens (a text file
/// has no header), the tail entry finds the digest held as text.
pub(super) fn a_refused_stage_or_attach_leaves_nothing_mapped_and_no_vault() {
    let worker = Worker::device();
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
    assert_eq!(worker.mapped_regions(), 0);
    assert_eq!(worker.refused("index.detach", json!({"vault": "v"}), &[])["code"], "unknown_index");
    // An attach of a new vault refused by the pairing rule (a text file with no segment).
    let text = entry(7, "text", &tail, true);
    let refused = worker.refused("index.attach", attach_body("w", 1, true, &[text]), &[&a]);
    assert_eq!(refused["code"], "invalid_input", "{refused}");
    assert_eq!(worker.refused("index.detach", json!({"vault": "w"}), &[])["code"], "unknown_index");
    assert_eq!(worker.list()["generations"], json!([]));
}

#[test]
fn mapping_budget_accounts_once_per_digest_until_unmap() {
    let worker = Worker::start(json!({"mode":"device","index":{"page_cache_pages":16, "map_bytes_at_most":40_000}}));
    let stage = |scope| {
        let bytes = tail_of(scope);
        let body = json!({"vault":"v", "files":[staged_entry(scope, "tail", &bytes)]});
        worker.ask_on(&worker.connect(), "index.stage", 7, body, &[&worker.sealed(&bytes)])
    };
    let seven = tail_of(7);
    let first = stage(7);
    assert_eq!(first.op, "index.stage");
    assert_eq!(first.body["staged_segments"], json!([sha(&seven)]));
    assert_eq!(first.body["staged_total_bytes"], seven.len());
    let again = stage(7);
    assert_eq!(again.op, "index.stage");
    assert_eq!(again.body["already_held_segments"], json!([sha(&seven)]));
    assert_eq!(again.body["mapped_bytes"], 0);
    let refused = stage(8);
    assert_eq!(refused.op, "refused");
    assert_eq!(refused.body, json!({"code":"insufficient_memory", "message":"insufficient_memory",
                                    "asked":tail_of(8).len(), "free":40_000 - seven.len(), "budget":40_000,
                                    "used":seven.len()}));
    assert_eq!(worker.list()["mapped_bytes"], seven.len());
    let reply = worker.ok("index.detach", json!({"vault":"v"}), &[]);
    assert_eq!(reply["unmapped_segments"], json!([sha(&seven)]));
    assert_eq!(worker.list()["mapped_bytes"], 0);
    assert_eq!(stage(8).op, "index.stage");
}
