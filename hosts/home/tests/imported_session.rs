//! End-to-end integration tests for `import-lands-and-resumes-whole-sessions`:
//! - Real `oneiron` binary, fresh vault, linked packs installed (`talk`, `import`), enrolled seat
//!   and second place reader, `call import.session --args-stdin`, append, replay, late room-turn
//!   binding, piecewise upload across a chunk boundary + JSON escape, equal-length secret revision,
//!   direct mid-match range reads under ingester/Owner/other-reader keys, restart persistence,
//!   normal secret scanning of unrelated writes, attach rights, and `ImportBody::session_delta`.
//! - In-vault tests for all 5 adapters, helpers in either order, raw-only changes, interruption
//!   between inner and outer commits, nested consumer span masking, large bound-field range reads,
//!   isolated-pack refusal/fallback, and erase/undo fences.

use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::conversation::{ConversationId, SessionId, session_key};
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, GrantAsked,
    HookOutcome, HookPoint, InnerCall, Pin, VerbDecl, Version,
};
use pack_source_import::forms::{
    Adapter, Attach, Format, Run, SessionAsked, SessionImported, UploadPut, Uploaded,
};
use pack_talk::session::{IngestSession, Ingested, ReadSessionArgs, SessionRead};
use proofs_host::{
    Build, Vault as ProofVault, decode, done as proof_done, refused as proof_refused,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::fs::File;
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");

fn synth_secret(tag: char) -> String {
    format!("sk-proj-{}", tag.to_string().repeat(40))
}

fn program(door: &Path, args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(PROGRAM)
        .args(args)
        .env("ONEIRON_DOOR", door)
        .env_remove("ONEIRON_AS")
        .env_remove("ONEIRON_SESSION")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("oneiron starts");
    let mut stdin = child.stdin.take().expect("stdin");
    let data = input.to_vec();
    let writer = std::thread::spawn(move || drop(stdin.write_all(&data)));
    let output = child.wait_with_output().expect("oneiron exits");
    writer.join().expect("stdin writer");
    output
}

fn path_str(p: &Path) -> &str {
    p.to_str().expect("utf8 path")
}

fn parse_json(out: &Output) -> Value {
    serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|e| panic!("expected JSON output ({e}), exit {:?}", out.status.code()))
}

fn call_done(door: &Path, args: &[&str], stdin: &[u8], label: &str) -> Value {
    let out = program(door, args, stdin);
    assert!(
        out.status.success(),
        "{label}: exit {:?}, stderr len {}",
        out.status.code(),
        out.stderr.len()
    );
    let val = parse_json(&out);
    assert_eq!(
        val["answer"], "done",
        "{label}: expected done, got answer={}",
        val["answer"]
    );
    val
}

fn call_refused_word(door: &Path, args: &[&str], stdin: &[u8], label: &str) -> String {
    let out = program(door, args, stdin);
    let val = parse_json(&out);
    if let Some(word) = val.pointer("/refusal/word").and_then(Value::as_str) {
        return word.to_owned();
    }
    if let Some(word) = val.pointer("/data/word").and_then(Value::as_str) {
        return word.to_owned();
    }
    panic!(
        "{label}: expected refusal word, got keys {:?}",
        val.as_object().map(|m| m.keys().collect::<Vec<_>>())
    );
}

struct LiveVault {
    dir: tempfile::TempDir,
    data: PathBuf,
    keys: PathBuf,
    seats: PathBuf,
    machine: String,
    host: Option<Child>,
}

impl LiveVault {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let data = dir.path().join("vault");
        let keys = dir.path().join("keys");
        let seats = dir.path().join("seats");
        let door = keys.join("door");
        let made = program(
            &door,
            &[
                "make",
                path_str(&data),
                path_str(&keys),
                "--first-person",
                "Ann",
            ],
            b"",
        );
        assert!(
            made.status.success(),
            "make failed: {:?}",
            made.status.code()
        );
        let printed = String::from_utf8_lossy(&made.stdout);
        let machine = printed
            .split_whitespace()
            .skip_while(|w| *w != "machine")
            .nth(1)
            .expect("machine id")
            .trim_end_matches(',')
            .to_owned();
        let mut live = Self {
            dir,
            data,
            keys,
            seats,
            machine,
            host: None,
        };
        live.start();
        live
    }

    fn owner_door(&self) -> PathBuf {
        self.keys.join("door")
    }

    fn start(&mut self) {
        let out = File::create(self.dir.path().join("host.out")).expect("log");
        let err = File::create(self.dir.path().join("host.err")).expect("log");
        let child = Command::new(PROGRAM)
            .arg("run")
            .arg(&self.data)
            .arg(&self.keys)
            .arg("--seats")
            .arg(&self.seats)
            .stdout(out)
            .stderr(err)
            .spawn()
            .expect("spawn host");
        self.host = Some(child);
        let start = Instant::now();
        while UnixStream::connect(self.owner_door()).is_err()
            || UnixStream::connect(&self.seats).is_err()
        {
            if let Some(status) = self.host.as_mut().unwrap().try_wait().expect("try_wait") {
                panic!("host exited early: {status}");
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "host door did not open in 30s"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.host.take() {
            let _ = program(&self.owner_door(), &["stop"], b"");
            let start = Instant::now();
            while child.try_wait().ok().flatten().is_none() {
                if start.elapsed() > Duration::from_secs(10) {
                    let _ = child.kill();
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = child.wait();
        }
        let _ = std::fs::remove_file(self.owner_door());
        let _ = std::fs::remove_file(&self.seats);
    }

    fn owner_act(&self, args: &[&str], stdin: &[u8], label: &str) -> Value {
        call_done(&self.owner_door(), args, stdin, label)
    }

    fn confirm_open_asks(&self) {
        let opened = self.owner_act(
            &["call", "checkin.open_asks", "null"],
            b"",
            "checkin.open_asks",
        );
        let asks = opened["output"].as_array().expect("open asks array");
        assert!(!asks.is_empty(), "expected at least one open ask");
        for ask in asks {
            let reply = json!({
                "ask": ask["ask"],
                "effect": ask["effect"],
                "reply": "ApproveOnce",
                "proof": "ConfirmByHand",
            });
            self.owner_act(
                &["call", "checkin.answer", &reply.to_string()],
                b"",
                "checkin.answer",
            );
        }
    }

    fn enrol_person(&self, kind: &str, label: &str, name_agent: bool) -> (String, PathBuf) {
        let invite = json!({
            "kind": kind,
            "label": label,
            "lasts": 86_400_000,
            "by_link": false,
            "asks_account": false,
        });
        let invited = self.owner_act(
            &["call", "people.invite", &invite.to_string()],
            b"",
            "people.invite",
        );
        let person = invited["output"]["person"]
            .as_str()
            .expect("person")
            .to_owned();
        let accept = json!({"invitation": invited["output"]["invitation"]});
        self.owner_act(
            &["call", "people.accept", &accept.to_string()],
            b"",
            "people.accept",
        );
        let role = json!({
            "holder": {"kind": "Person", "id": person},
            "role": "member",
            "reach": "Vault"
        });
        self.owner_act(
            &["call", "grant.give_role", &role.to_string()],
            b"",
            "grant.give_role",
        );
        if name_agent {
            let named = json!({
                "agent": person,
                "machine": self.machine,
                "moved_from": null
            });
            self.owner_act(
                &["call", "machine.name_agent", &named.to_string()],
                b"",
                "machine.name_agent",
            );
        }
        let folder = self.dir.path().join(format!("key-{label}"));
        let made = program(
            &self.owner_door(),
            &["key", "new", path_str(&folder), "--person", &person],
            b"",
        );
        assert!(made.status.success(), "key new failed");
        let enrol_args = parse_json(&made)["args_raw"]
            .as_str()
            .expect("args_raw")
            .to_owned();
        let call_name = format!("enrol-{label}");
        let enrol = [
            "call",
            "people.enrol_key",
            "--call",
            &call_name,
            "--args-raw",
            &enrol_args,
        ];
        let enrolled = parse_json(&program(&self.owner_door(), &enrol, b""));
        if enrolled["answer"] == "held" {
            self.confirm_open_asks();
            let start = Instant::now();
            while parse_json(&program(&self.owner_door(), &enrol, b""))["answer"] != "done" {
                assert!(start.elapsed() < Duration::from_secs(30), "enrol timeout");
                std::thread::sleep(Duration::from_millis(100));
            }
        } else {
            assert_eq!(enrolled["answer"], "done", "people.enrol_key");
        }
        (person, folder)
    }

    fn call_as(
        &self,
        key: Option<&Path>,
        place: &str,
        verb: &str,
        args_json: &Value,
        label: &str,
    ) -> Value {
        let stdin = serde_json::to_vec(args_json).expect("args json");
        match key {
            Some(folder) => call_done(
                &self.seats,
                &[
                    "--as",
                    path_str(folder),
                    "call",
                    verb,
                    "--place",
                    place,
                    "--args-stdin",
                ],
                &stdin,
                label,
            ),
            None => call_done(
                &self.owner_door(),
                &["call", verb, "--place", place, "--args-stdin"],
                &stdin,
                label,
            ),
        }
    }

    fn call_refused(
        &self,
        key: Option<&Path>,
        place: &str,
        verb: &str,
        args_json: &Value,
        label: &str,
    ) -> String {
        let stdin = serde_json::to_vec(args_json).expect("args json");
        match key {
            Some(folder) => call_refused_word(
                &self.seats,
                &[
                    "--as",
                    path_str(folder),
                    "call",
                    verb,
                    "--place",
                    place,
                    "--args-stdin",
                ],
                &stdin,
                label,
            ),
            None => call_refused_word(
                &self.owner_door(),
                &["call", verb, "--place", place, "--args-stdin"],
                &stdin,
                label,
            ),
        }
    }
}

impl Drop for LiveVault {
    fn drop(&mut self) {
        self.stop();
    }
}

fn read_all_bytes(
    vault: &LiveVault,
    key: Option<&Path>,
    place: &str,
    session: &str,
    binding: &str,
    start_offset: u64,
) -> Vec<u8> {
    let mut out = Vec::new();
    let mut offset = start_offset;
    loop {
        let res = vault.call_as(
            key,
            place,
            "talk.read.session",
            &json!({
                "session": session,
                "after": null,
                "binding": binding,
                "offset": offset
            }),
            "talk.read.session range",
        );
        let chunk: Vec<u8> = res["output"]["bytes"]
            .as_array()
            .expect("bytes array")
            .iter()
            .map(|b| b.as_u64().expect("byte") as u8)
            .collect();
        out.extend_from_slice(&chunk);
        match res["output"]["next"].as_u64() {
            Some(next) => offset = next,
            None => break,
        }
    }
    out
}

fn claude_session_v1(secret: &str) -> String {
    let lines = [
        json!({
            "type": "user",
            "uuid": "u-1",
            "timestamp": "2026-10-01T10:00:00Z",
            "message": {"role": "user", "content": "check the status file"}
        }),
        json!({
            "type": "assistant",
            "uuid": "a-1",
            "parentUuid": "u-1",
            "timestamp": "2026-10-01T10:00:01Z",
            "message": {
                "role": "assistant",
                "model": "claude-sonnet-4",
                "content": [
                    {"type": "thinking", "thinking": "Inspecting the vault status carefully.", "signature": "sig-1"},
                    {"type": "tool_use", "id": "toolu_1", "name": "read_file", "input": {"path": "status.txt"}}
                ]
            }
        }),
        json!({
            "type": "user",
            "uuid": "tr-1",
            "parentUuid": "a-1",
            "timestamp": "2026-10-01T10:00:02Z",
            "message": {
                "role": "user",
                "content": [
                    {
                        "type": "tool_result",
                        "tool_use_id": "toolu_1",
                        "content": format!("prefix-words {secret} suffix-words"),
                        "is_error": false
                    }
                ]
            }
        }),
        json!({
            "type": "assistant",
            "uuid": "a-2",
            "parentUuid": "tr-1",
            "timestamp": "2026-10-01T10:00:03Z",
            "message": {
                "role": "assistant",
                "model": "claude-sonnet-4",
                "content": [{"type": "text", "text": "Status checked and logged."}]
            }
        }),
    ];
    lines
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

fn claude_session_v2(v1: &str) -> String {
    let extra = [
        json!({
            "type": "user",
            "uuid": "u-2",
            "parentUuid": "a-2",
            "timestamp": "2026-10-01T10:01:00Z",
            "message": {"role": "user", "content": "summarize next steps"}
        }),
        json!({
            "type": "assistant",
            "uuid": "a-3",
            "parentUuid": "u-2",
            "timestamp": "2026-10-01T10:01:02Z",
            "message": {
                "role": "assistant",
                "model": "claude-sonnet-4",
                "content": [{"type": "text", "text": "Proceed with deployment."}]
            }
        }),
    ];
    format!(
        "{v1}{}\n",
        extra
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    )
}

#[test]
fn resumes_growing_session_and_masks_only_matched_spans_through_real_door() {
    let mut vault = LiveVault::new();
    let id_out = program(&vault.owner_door(), &["id"], b"");
    assert!(id_out.status.success());
    let place = String::from_utf8_lossy(&id_out.stdout).trim().to_owned();

    // Inactive linked pack stays inert before install.
    let before = vault.call_refused(
        None,
        &place,
        "import.session",
        &json!({"harness": "claude-code", "native": "inert", "bytes": b"{}".to_vec()}),
        "inert import.session",
    );
    assert_eq!(before, "gate.no_such_verb");

    // Install linked packs (`talk` then `import`).
    vault.owner_act(&["install", "talk"], b"", "install talk");
    vault.owner_act(&["install", "import"], b"", "install import");

    // Create a room at `place`, enroll an actual Agent seat (role `member` ONLY — no Owner key
    // and no manual `talk.session.ingest` grant!) and a second place reader (`member`).
    let room = vault.call_as(None, &place, "scope.make_room", &Value::Null, "make_room")["output"]
        .as_str()
        .expect("room id")
        .to_owned();
    let (seat_person, seat_key) = vault.enrol_person("Agent", "seat", true);
    let (reader_person, reader_key) = vault.enrol_person("Human", "reader", false);
    for person in [&seat_person, &reader_person] {
        vault.call_as(
            None,
            &place,
            "scope.add_to_room",
            &json!({"room": room, "who": person, "history": "Full", "role": null}),
            "add_to_room",
        );
    }

    // Post two ordinary room turns (to verify multi-turn binding without copying raw content).
    let post_turn = |head: Option<&str>, text: &str| {
        vault.call_as(
            Some(&seat_key),
            &place,
            "talk.turn.post",
            &json!({
                "placing": {
                    "room": room, "thread": null, "head": head, "answers": null, "addressed": [],
                    "once_for": null, "continues": null, "regenerates": null, "started_session": null
                },
                "parts": [{"text": text, "quote": null}],
                "end": "Complete"
            }),
            "talk.turn.post",
        )["output"]["turn"]
            .as_str()
            .expect("turn id")
            .to_owned()
    };
    let turn1 = post_turn(None, "Seat stopped at checkpoint 1.");
    let turn2 = post_turn(Some(&turn1), "Seat stopped at checkpoint 2.");

    // Build growing session v1 with a tool call, its result with ordinary words on both sides of
    // a synthetic Secret match, and a labelled thought.
    let secret_a = synth_secret('A');
    let masked_a = "*".repeat(secret_a.len());
    let v1_text = claude_session_v1(&secret_a);
    let v1_bytes = v1_text.as_bytes().to_vec();

    // 1. Enrolled seat ingests v1 via `call import.session --args-stdin` (no Owner key, no prompt).
    let first = vault.call_as(
        Some(&seat_key),
        &place,
        "import.session",
        &json!({
            "harness": "claude-code",
            "native": "sess-grow-1",
            "parent": null,
            "bytes": v1_bytes,
            "actor": seat_person,
        }),
        "seat import v1",
    );
    let session_id = first["output"]["session"]
        .as_str()
        .expect("session id")
        .to_owned();
    assert_eq!(first["output"]["added"].as_u64(), Some(4));

    // Identical retry adds zero and returns the same stable session id.
    let retry1 = vault.call_as(
        Some(&seat_key),
        &place,
        "import.session",
        &json!({
            "harness": "claude-code",
            "native": "sess-grow-1",
            "bytes": v1_bytes,
        }),
        "seat replay v1",
    );
    assert_eq!(
        retry1["output"]["session"].as_str(),
        Some(session_id.as_str())
    );
    assert_eq!(retry1["output"]["added"].as_u64(), Some(0));

    // 2. Append two messages to the same growing file -> lands ONLY the 2 new messages.
    let v2_text = claude_session_v2(&v1_text);
    let v2_bytes = v2_text.as_bytes().to_vec();
    let grown = vault.call_as(
        Some(&seat_key),
        &place,
        "import.session",
        &json!({
            "harness": "claude-code",
            "native": "sess-grow-1",
            "bytes": v2_bytes,
        }),
        "seat import v2",
    );
    assert_eq!(
        grown["output"]["session"].as_str(),
        Some(session_id.as_str())
    );
    assert_eq!(grown["output"]["added"].as_u64(), Some(2));

    // Identical retry of v2 adds zero.
    let retry2 = vault.call_as(
        Some(&seat_key),
        &place,
        "import.session",
        &json!({
            "harness": "claude-code",
            "native": "sess-grow-1",
            "bytes": v2_bytes,
        }),
        "seat replay v2",
    );
    assert_eq!(retry2["output"]["added"].as_u64(), Some(0));

    // 3. Bind room turns later by resubmitting with the real `(room, turn)` pairs: adds 0 messages.
    for turn in [&turn1, &turn2] {
        let linked = vault.call_as(
            Some(&seat_key),
            &place,
            "import.session",
            &json!({
                "harness": "claude-code",
                "native": "sess-grow-1",
                "bytes": v2_bytes,
                "room": room,
                "turn": turn,
            }),
            "late link turn",
        );
        assert_eq!(
            linked["output"]["session"].as_str(),
            Some(session_id.as_str())
        );
        assert_eq!(linked["output"]["added"].as_u64(), Some(0));
    }

    // Owner walk converging on the same source in the same place adds zero and keeps seat as ingester.
    let owner_replay = vault.call_as(
        None,
        &place,
        "import.session",
        &json!({
            "harness": "claude-code",
            "native": "sess-grow-1",
            "bytes": v2_bytes,
        }),
        "owner replay v2",
    );
    assert_eq!(
        owner_replay["output"]["session"].as_str(),
        Some(session_id.as_str())
    );
    assert_eq!(owner_replay["output"]["added"].as_u64(), Some(0));

    // 4. Other place reader follows room turn link -> opens the evidence itself with ONLY match masked.
    let room_page = vault.call_as(
        Some(&reader_key),
        &place,
        "talk.read.room",
        &json!({"room": room, "after": null, "rows": null}),
        "reader talk.read.room",
    );
    let room_turns = room_page["output"]["turns"].as_array().expect("room turns");
    assert_eq!(room_turns.len(), 2);
    for rt in room_turns {
        assert_eq!(
            rt["row"]["started_session"].as_str(),
            Some(session_id.as_str())
        );
        // Raw session file was NOT pasted into the room turn.
        let body_text = rt["messages"][0]["text"].as_str().unwrap_or("");
        assert!(!body_text.contains("prefix-words"));
    }

    let read_args = json!({"session": session_id, "after": null, "binding": null, "offset": null});
    let reader_view = vault.call_as(
        Some(&reader_key),
        &place,
        "talk.read.session",
        &read_args,
        "reader talk.read.session",
    )["output"]
        .clone();
    let seat_view = vault.call_as(
        Some(&seat_key),
        &place,
        "talk.read.session",
        &read_args,
        "seat talk.read.session",
    )["output"]
        .clone();
    let owner_view = vault.call_as(
        None,
        &place,
        "talk.read.session",
        &read_args,
        "owner talk.read.session",
    )["output"]
        .clone();

    // Compare originals and masked copies in memory ONLY (never print secrets in diagnostics).
    let expected_masked_result = format!("prefix-words {masked_a} suffix-words");
    let expected_orig_result = format!("prefix-words {secret_a} suffix-words");
    let reader_msgs = reader_view["messages"].as_array().expect("reader messages");
    let seat_msgs = seat_view["messages"].as_array().expect("seat messages");
    let owner_msgs = owner_view["messages"].as_array().expect("owner messages");
    assert_eq!(reader_msgs.len(), 6);
    assert_eq!(seat_msgs.len(), 6);
    assert_eq!(owner_msgs.len(), 6);
    // Labelled thought and tool call intact on message 1.
    assert_eq!(reader_msgs[1]["parts"][0]["kind"], "reasoning");
    assert_eq!(
        reader_msgs[1]["parts"][0]["text"],
        "Inspecting the vault status carefully."
    );
    assert_eq!(reader_msgs[1]["parts"][1]["kind"], "tool_call");
    assert_eq!(reader_msgs[1]["parts"][1]["name"], "read_file");
    // Tool result on message 2: masked for reader, exact original for seat and Owner.
    let reader_result_str = reader_msgs[2]["parts"][0]["output"].as_str().expect("str");
    let seat_result_str = seat_msgs[2]["parts"][0]["output"].as_str().expect("str");
    let owner_result_str = owner_msgs[2]["parts"][0]["output"].as_str().expect("str");
    assert!(
        reader_result_str == expected_masked_result,
        "reader must see exact masked span"
    );
    assert!(
        !reader_view.to_string().contains(&secret_a),
        "reader view must not contain secret"
    );
    assert!(
        seat_result_str == expected_orig_result,
        "ingester must recover exact original"
    );
    assert!(
        owner_result_str == expected_orig_result,
        "owner must recover exact original"
    );
    // Both room turns are linked on the session.
    assert_eq!(reader_view["links"].as_array().expect("links").len(), 2);

    // Raw range reads (full + direct subrange starting right inside the synthetic match!).
    let raw_binding = reader_view["raw"]["binding"]
        .as_str()
        .expect("raw binding")
        .to_owned();
    let secret_pos = v2_text.find(&secret_a).expect("secret offset in raw") as u64;
    let mid_offset = secret_pos + 10;
    let expected_masked_raw = v2_text.replace(&secret_a, &masked_a).into_bytes();

    let reader_raw = read_all_bytes(
        &vault,
        Some(&reader_key),
        &place,
        &session_id,
        &raw_binding,
        0,
    );
    let seat_raw = read_all_bytes(
        &vault,
        Some(&seat_key),
        &place,
        &session_id,
        &raw_binding,
        0,
    );
    let owner_raw = read_all_bytes(&vault, None, &place, &session_id, &raw_binding, 0);
    assert!(
        reader_raw == expected_masked_raw,
        "reader raw bytes must match offset-preserving mask"
    );
    assert!(
        seat_raw == v2_bytes,
        "ingester raw bytes must equal exact original"
    );
    assert!(
        owner_raw == v2_bytes,
        "owner raw bytes must equal exact original"
    );

    let reader_mid = read_all_bytes(
        &vault,
        Some(&reader_key),
        &place,
        &session_id,
        &raw_binding,
        mid_offset,
    );
    let seat_mid = read_all_bytes(
        &vault,
        Some(&seat_key),
        &place,
        &session_id,
        &raw_binding,
        mid_offset,
    );
    let owner_mid = read_all_bytes(&vault, None, &place, &session_id, &raw_binding, mid_offset);
    assert!(
        reader_mid == expected_masked_raw[mid_offset as usize..],
        "reader mid-match subrange must preserve offsets and mask"
    );
    assert!(
        seat_mid == v2_bytes[mid_offset as usize..],
        "ingester mid-match subrange must recover exact tail"
    );
    assert!(
        owner_mid == v2_bytes[mid_offset as usize..],
        "owner mid-match subrange must recover exact tail"
    );

    // 5. Equal-length secret edit: distinct secret of exact same byte length lands as revision (+1)!
    let secret_b = synth_secret('B');
    assert_eq!(secret_a.len(), secret_b.len());
    let v3_text = v2_text.replace(&secret_a, &secret_b);
    let v3_bytes = v3_text.as_bytes().to_vec();
    let revised = vault.call_as(
        Some(&seat_key),
        &place,
        "import.session",
        &json!({
            "harness": "claude-code",
            "native": "sess-grow-1",
            "bytes": v3_bytes,
        }),
        "equal-length secret edit",
    );
    assert_eq!(revised["output"]["added"].as_u64(), Some(1));
    let owner_v3 = vault.call_as(
        None,
        &place,
        "talk.read.session",
        &read_args,
        "owner read v3",
    )["output"]
        .clone();
    let v3_binding = owner_v3["raw"]["binding"].as_str().expect("v3 binding");
    assert_ne!(
        v3_binding, raw_binding,
        "equal-length secret change must get a new raw binding"
    );
    assert!(
        owner_v3["messages"][2]["parts"][0]["output"].as_str()
            == Some(format!("prefix-words {secret_b} suffix-words").as_str()),
        "owner must reconstruct revised secret"
    );

    // 6. Piecewise upload splitting a JSON-escaped secret (`\u0043`) right across a chunk boundary!
    let secret_c = synth_secret('C');
    let escaped_c = format!("sk-proj-\\u0043{}", "C".repeat(39));
    let esc_raw_line = format!(
        "{{\"type\":\"user\",\"uuid\":\"eu-1\",\"timestamp\":\"2026-10-01T11:00:00Z\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"tool_result\",\"tool_use_id\":\"t1\",\"content\":\"left {escaped_c} right\",\"is_error\":false}}]}}}}\n"
    );
    let esc_bytes = esc_raw_line.as_bytes();
    let split_at = esc_raw_line.find("sk-proj-").expect("esc start") + 10;
    let ack = vault.call_as(
        Some(&seat_key),
        &place,
        "import.session",
        &json!({
            "harness": "claude-code",
            "native": "sess-chunked-esc",
            "bytes": esc_bytes[..split_at].to_vec(),
            "snapshot": "snap-v1",
            "offset": 0,
            "total": esc_bytes.len() as u64,
        }),
        "piece 1",
    );
    assert_eq!(ack["output"]["next"].as_u64(), Some(split_at as u64));
    assert!(ack["output"].get("session").is_none());

    let done_chunk = vault.call_as(
        Some(&seat_key),
        &place,
        "import.session",
        &json!({
            "harness": "claude-code",
            "native": "sess-chunked-esc",
            "bytes": esc_bytes[split_at..].to_vec(),
            "snapshot": "snap-v1",
            "offset": split_at as u64,
            "total": esc_bytes.len() as u64,
        }),
        "piece 2",
    );
    let chunk_sid = done_chunk["output"]["session"]
        .as_str()
        .expect("chunked session id")
        .to_owned();
    assert_eq!(done_chunk["output"]["added"].as_u64(), Some(1));

    let esc_read = json!({"session": chunk_sid, "after": null, "binding": null, "offset": null});
    let esc_reader = vault.call_as(
        Some(&reader_key),
        &place,
        "talk.read.session",
        &esc_read,
        "esc reader",
    )["output"]
        .clone();
    let esc_seat = vault.call_as(
        Some(&seat_key),
        &place,
        "talk.read.session",
        &esc_read,
        "esc seat",
    )["output"]
        .clone();
    let esc_owner =
        vault.call_as(None, &place, "talk.read.session", &esc_read, "esc owner")["output"].clone();
    let esc_binding = esc_reader["raw"]["binding"]
        .as_str()
        .expect("esc raw binding");
    assert!(
        esc_reader["messages"][0]["parts"][0]["output"].as_str()
            == Some(format!("left {} right", "*".repeat(secret_c.len())).as_str()),
        "reader must see decoded-length masked field"
    );
    assert!(
        esc_seat["messages"][0]["parts"][0]["output"].as_str()
            == Some(format!("left {secret_c} right").as_str()),
        "seat must recover decoded escaped secret"
    );
    assert!(
        esc_owner["messages"][0]["parts"][0]["output"].as_str()
            == Some(format!("left {secret_c} right").as_str()),
        "owner must recover decoded escaped secret"
    );
    // Raw bytes preserve the exact `\u0043` escape spelling for ingester/Owner and raw-length `*` for reader.
    let esc_seat_raw = read_all_bytes(&vault, Some(&seat_key), &place, &chunk_sid, esc_binding, 0);
    let esc_reader_raw = read_all_bytes(
        &vault,
        Some(&reader_key),
        &place,
        &chunk_sid,
        esc_binding,
        0,
    );
    assert!(
        esc_seat_raw == esc_bytes,
        "seat must recover exact escaped raw bytes"
    );
    assert_eq!(esc_reader_raw.len(), esc_bytes.len());
    assert!(
        esc_reader_raw
            == esc_raw_line
                .replace(&escaped_c, &"*".repeat(escaped_c.len()))
                .into_bytes(),
        "reader must see raw-length mask preserving exact byte offsets"
    );

    // 7. Normal Secret scanning of unrelated writes stays strictly enforced (no scan waiver!).
    let post_secret_word = vault.call_refused(
        Some(&seat_key),
        &place,
        "talk.turn.post",
        &json!({
            "placing": {
                "room": room, "thread": null, "head": turn2, "answers": null, "addressed": [],
                "once_for": null, "continues": null, "regenerates": null, "started_session": null
            },
            "parts": [{"text": format!("leak {secret_a}"), "quote": null}],
            "end": "Complete"
        }),
        "unrelated write secret scan",
    );
    assert_eq!(post_secret_word, "secret.content_holds_a_secret");

    // 8. Attach rights: forged `actor` and forged `task` are refused.
    let forged_actor = vault.call_refused(
        Some(&seat_key),
        &place,
        "import.session",
        &json!({
            "harness": "claude-code",
            "native": "sess-forged",
            "bytes": v1_bytes,
            "actor": reader_person,
        }),
        "forged actor",
    );
    assert_eq!(forged_actor, "import.attach_refused");

    let bogus_id = Id::of(Purpose::new("test.bogus"), &[b"not-a-task"]).to_hex();
    let forged_task = vault.call_refused(
        Some(&seat_key),
        &place,
        "import.session",
        &json!({
            "harness": "claude-code",
            "native": "sess-forged-task",
            "bytes": v1_bytes,
            "task": bogus_id,
        }),
        "forged task",
    );
    assert_eq!(forged_task, "import.attach_refused");

    // 9. Restart persistence: stop and restart `oneiron run`; replay adds 0 and originals still open!
    vault.stop();
    vault.start();
    let after_restart = vault.call_as(
        Some(&seat_key),
        &place,
        "import.session",
        &json!({
            "harness": "claude-code",
            "native": "sess-grow-1",
            "bytes": v3_bytes,
        }),
        "replay after restart",
    );
    assert_eq!(after_restart["output"]["added"].as_u64(), Some(0));
    let seat_after = vault.call_as(
        Some(&seat_key),
        &place,
        "talk.read.session",
        &read_args,
        "seat read after restart",
    )["output"]
        .clone();
    assert!(
        seat_after["messages"][2]["parts"][0]["output"].as_str()
            == Some(format!("prefix-words {secret_b} suffix-words").as_str()),
        "ingester must still recover original after restart"
    );

    // 10. Exercise production `ImportBody::session_delta` as the ledger step of this case.
    let body = pack_source_import::body();
    let known_msgs: Vec<Value> = owner_view["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .take(4)
        .cloned()
        .collect();

    // Copied id with new conversationId/file and new occurredAt/recordedAt -> reused (skipped).
    let mut copied = known_msgs[0].clone();
    copied["conversationId"] = json!("forked-file-99");
    copied["occurredAt"] = json!(9_999_999_999u64);
    copied["recordedAt"] = json!(9_999_999_999u64);

    // Result-only edit on message 2 -> landed as revision.
    let mut result_edit = known_msgs[2].clone();
    result_edit["parts"][0]["output"] = json!("prefix-words updated-result suffix-words");

    // Reasoning-only edit on message 1 -> landed as revision.
    let mut reasoning_edit = known_msgs[1].clone();
    reasoning_edit["parts"][0]["text"] = json!("Revised reasoning step.");

    // Equal words under a new id -> landed as new.
    let mut new_id_same_words = known_msgs[3].clone();
    new_id_same_words["messageId"] = json!("a-2-copy-new-id");

    let incoming = vec![
        copied,
        result_edit.clone(),
        reasoning_edit.clone(),
        new_id_same_words.clone(),
    ];
    assert_eq!(body.session_delta(&known_msgs, &incoming), vec![1, 2, 3]);
    let settled = vec![result_edit, reasoning_edit, new_id_same_words];
    assert_eq!(body.session_delta(&settled, &settled), Vec::<usize>::new());
}

// ---- In-vault builder tests (all 5 adapters, helpers in either order, raw-only changes,
//      interruption between inner & outer commits, nested consumer masking, bound-field subrange,
//      isolated pack behavior, undo/erase fences) -----------------------------------------------

const PROBE_PACK: Name = Name::new("sessionprobe");
const PROBE_READ: Name = Name::new("sessionprobe.read");
const PROBE_IN: Name = Name::new("sessionprobe.in");
const PROBE_OUT: Name = Name::new("sessionprobe.out");

fn probe_decl() -> Declaration {
    let mut d = Declaration::new(PROBE_PACK, Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    d.verbs = vec![VerbDecl::read(PROBE_READ, PROBE_IN, PROBE_OUT)];
    d.grant_asked = GrantAsked {
        powers: [
            pack_talk::powers::READ,
            core_pack_api::decls::grant::powers::READ,
        ]
        .into_iter()
        .collect(),
    };
    d
}

struct ProbeBody(Declaration);
impl CompiledBody for ProbeBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(
        &self,
        _name: &Name,
        _cx: &ActContext,
        _view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, core_pack_api::base::register::Refusal> {
        let frame: ActInput = postcard::from_bytes(input).expect("frame");
        let args: ReadSessionArgs = postcard::from_bytes(&frame.args).expect("args");
        let inner = ActInput {
            args: postcard::to_allocvec(&args).expect("encode"),
            ..Default::default()
        };
        match core.call_verb(&pack_talk::verbs::READ_SESSION, &inner.encode()) {
            InnerCall::Done(bytes) => Ok(Answer {
                output: bytes,
                ..Answer::default()
            }),
            InnerCall::Refused(r) => Err(r),
            other => panic!("unexpected inner call: {other:?}"),
        }
    }
    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, core_pack_api::base::register::Refusal> {
        Ok(Vec::new())
    }
}

fn frame<T: Serialize>(place: Place, args: &T) -> ActInput {
    ActInput {
        place: Some(place),
        args: postcard::to_allocvec(args).expect("encode"),
        ..Default::default()
    }
}

fn plain_frame<T: Serialize>(args: &T) -> ActInput {
    ActInput {
        args: postcard::to_allocvec(args).expect("encode"),
        ..Default::default()
    }
}

fn session_asked(
    harness: &str,
    native: &str,
    parent: Option<&str>,
    bytes: Vec<u8>,
) -> SessionAsked {
    SessionAsked {
        harness: harness.to_owned(),
        native: native.to_owned(),
        parent: parent.map(str::to_owned),
        bytes,
        room: None,
        turn: None,
        snapshot: None,
        offset: None,
        total: None,
        project: None,
        task: None,
        task_type_revision: None,
        attempt: None,
        actor: None,
        call: None,
    }
}

fn test_id(tag: &str) -> Id {
    Id::of(Purpose::new("test.imported_session"), &[tag.as_bytes()])
}

#[test]
fn adapters_helpers_raw_only_interruption_nested_mask_bound_range_and_erase_fences() {
    let probe = probe_decl();
    let build = Build::default()
        .with_pack(pack_talk::declaration(), pack_talk::body())
        .with_pack(
            pack_source_import::declaration(),
            pack_source_import::body(),
        )
        .with_pack(probe.clone(), ProbeBody(probe.clone()));
    let mut v = ProofVault::open(build);
    v.install(&pack_talk::declaration());
    v.install(&pack_source_import::declaration());
    v.install(&probe);
    v.never_ask_for_reversible_work();

    let place = Place {
        relationship: Axis::One(test_id("study")),
        ..Place::whole_world(test_id("world"))
    };
    let room: Id = decode(
        &proof_done(
            v.owner_frame(MAKE_ROOM, frame(place, &Nothing), place),
            &MAKE_ROOM,
        )
        .0,
    );
    let seat = v.let_in_agent("seat", Some(place));
    let log_place = Place::whole_world(Id::of(Purpose::new("vault.log_place"), &[]));
    let named = (seat.person, v.this_machine().id, None::<Id>);
    let ans = v.owner_answer(NAME_AGENT, &named, log_place);
    v.done_or_confirmed(ans, &NAME_AGENT);
    let reader = v.let_in("reader", Some(place));
    for who in [seat.person.0, reader.person.0] {
        let add = RoomAdd {
            room,
            who,
            history: History::Full,
            role: None,
        };
        let ans = v.owner_frame(ADD_TO_ROOM, frame(place, &add), place);
        v.done_or_confirmed(ans, &ADD_TO_ROOM);
    }

    let ingest_as = |v: &mut ProofVault, key, req: &SessionAsked| -> SessionImported {
        let bytes = proof_done(
            v.call(
                key,
                pack_source_import::verbs::SESSION,
                plain_frame(req),
                place,
            ),
            &pack_source_import::verbs::SESSION,
        )
        .0;
        decode(&bytes)
    };
    let read_as = |v: &mut ProofVault, key, req: &ReadSessionArgs| -> Value {
        let bytes = proof_done(
            v.call(key, pack_talk::verbs::READ_SESSION, plain_frame(req), place),
            &pack_talk::verbs::READ_SESSION,
        )
        .0;
        decode::<SessionRead>(&bytes).0
    };

    // 1. All five adapters through `import.session`.
    let claude = claude_session_v1("safe-token");
    let codex = [
        json!({"type":"session_meta","payload":{"id":"codex-sess-1","cwd":"/repo"}}),
        json!({"type":"response_item","payload":{"type":"message","id":"cm-1","role":"user","content":[{"type":"input_text","text":"codex hello"}]}}),
        json!({"type":"response_item","payload":{"type":"message","id":"cm-2","role":"assistant","content":[{"type":"output_text","text":"codex reply"}]}}),
    ]
    .iter()
    .map(Value::to_string)
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";
    let cursor = [
        json!({"role":"user","message":{"content":[{"type":"text","text":"cursor hello"}]}}),
        json!({"role":"assistant","message":{"content":[{"type":"text","text":"cursor reply"}]}}),
    ]
    .iter()
    .map(Value::to_string)
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";
    let copilot = [
        json!({"type":"session.start","id":"e0","timestamp":"2026-10-01T10:00:00Z","data":{"sessionId":"cop-1"}}),
        json!({"type":"user.message","id":"e1","timestamp":"2026-10-01T10:00:01Z","data":{"content":"copilot hello"}}),
        json!({"type":"assistant.message","id":"e2","parentId":"e1","timestamp":"2026-10-01T10:00:02Z","data":{"content":"copilot reply"}}),
    ]
    .iter()
    .map(Value::to_string)
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";
    let antigravity = [
        json!({"step_index":0,"source":"user","type":"USER_INPUT","status":"DONE","created_at":"2026-10-01T10:00:00Z","content":"ag hello"}),
        json!({"step_index":1,"source":"model","type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-10-01T10:00:01Z","thinking":"ag thought","content":"ag reply"}),
    ]
    .iter()
    .map(Value::to_string)
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";

    for (harness, native, raw, expected_min) in [
        ("claude-code", "all-claude", claude.as_bytes(), 4u64),
        ("codex", "rollout-2026-10-01", codex.as_bytes(), 2),
        ("cursor", "all-cursor", cursor.as_bytes(), 2),
        ("copilot", "events", copilot.as_bytes(), 2),
        ("antigravity", "brain-all-1", antigravity.as_bytes(), 2),
    ] {
        let res = ingest_as(
            &mut v,
            Some(seat.key.clone()),
            &session_asked(harness, native, None, raw.to_vec()),
        );
        let sid = res.session.expect("session id");
        assert!(res.added.unwrap() >= expected_min, "harness {harness}");
        let seen = read_as(
            &mut v,
            Some(reader.key.clone()),
            &ReadSessionArgs::start(sid),
        );
        assert!(seen["messages"].as_array().unwrap().len() as u64 >= expected_min);
    }

    // Codex live (verified session id) converges with Codex batch (rollout stem)!
    let codex_live = ingest_as(
        &mut v,
        Some(seat.key.clone()),
        &session_asked("codex", "codex-sess-1", None, codex.as_bytes().to_vec()),
    );
    assert_eq!(
        codex_live.added,
        Some(0),
        "batch rollout stem and live verified id converge"
    );

    // 2. Helpers in EITHER order (helper before parent AND parent before helper).
    let parent_log = [
        json!({"type":"user","uuid":"p-u1","timestamp":"2026-10-01T10:00:00Z","message":{"role":"user","content":"spawn helper"}}),
        json!({"type":"assistant","uuid":"p-a1","parentUuid":"p-u1","timestamp":"2026-10-01T10:00:01Z","message":{"role":"assistant","content":[{"type":"tool_use","id":"spawn-42","name":"Agent","input":{"task":"help"}}]}}),
    ]
    .iter()
    .map(Value::to_string)
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";
    let helper_log = [
        json!({"type":"user","uuid":"h-u1","parentToolUseID":"spawn-42","timestamp":"2026-10-01T10:00:02Z","message":{"role":"user","content":"do helper work"}}),
        json!({"type":"assistant","uuid":"h-a1","parentUuid":"h-u1","timestamp":"2026-10-01T10:00:03Z","message":{"role":"assistant","content":[{"type":"text","text":"helper done"}]}}),
    ]
    .iter()
    .map(Value::to_string)
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";

    // Order A: helper BEFORE parent
    let h_first = ingest_as(
        &mut v,
        Some(seat.key.clone()),
        &session_asked(
            "claude-code",
            "agent-early",
            Some("parent-a"),
            helper_log.as_bytes().to_vec(),
        ),
    );
    let p_after = ingest_as(
        &mut v,
        Some(seat.key.clone()),
        &session_asked(
            "claude-code",
            "parent-a",
            None,
            parent_log.as_bytes().to_vec(),
        ),
    );
    let h_first_read = read_as(
        &mut v,
        Some(reader.key.clone()),
        &ReadSessionArgs::start(h_first.session.unwrap()),
    );
    let p_after_read = read_as(
        &mut v,
        Some(reader.key.clone()),
        &ReadSessionArgs::start(p_after.session.unwrap()),
    );
    assert_eq!(h_first_read["conversation"], p_after_read["conversation"]);
    assert!(
        !h_first_read["anchor"].is_null(),
        "helper before parent must resolve anchor once parent arrives"
    );

    // Order B: parent BEFORE helper
    let p_first = ingest_as(
        &mut v,
        Some(seat.key.clone()),
        &session_asked(
            "claude-code",
            "parent-b",
            None,
            parent_log.as_bytes().to_vec(),
        ),
    );
    let h_after = ingest_as(
        &mut v,
        Some(seat.key.clone()),
        &session_asked(
            "claude-code",
            "agent-late",
            Some("parent-b"),
            helper_log.as_bytes().to_vec(),
        ),
    );
    let h_after_read = read_as(
        &mut v,
        Some(reader.key.clone()),
        &ReadSessionArgs::start(h_after.session.unwrap()),
    );
    let p_first_read = read_as(
        &mut v,
        Some(reader.key.clone()),
        &ReadSessionArgs::start(p_first.session.unwrap()),
    );
    assert_eq!(h_after_read["conversation"], p_first_read["conversation"]);
    assert!(
        !h_after_read["anchor"].is_null(),
        "parent before helper must bind anchor"
    );

    // 3. Raw-only change adds a new version without duplicating speech (`added == 0`).
    let raw_v1 = format!(
        "{}\n",
        json!({"role":"user","message":{"content":[{"type":"text","text":"steady words"}]}})
    );
    let raw_v2 = format!("{raw_v1}\n"); // trailing newline raw-only change
    let r1 = ingest_as(
        &mut v,
        Some(seat.key.clone()),
        &session_asked("cursor", "raw-only", None, raw_v1.into_bytes()),
    );
    let r2 = ingest_as(
        &mut v,
        Some(seat.key.clone()),
        &session_asked("cursor", "raw-only", None, raw_v2.into_bytes()),
    );
    assert_eq!(r1.added, Some(1));
    assert_eq!(r2.added, Some(0));
    let r_view = read_as(
        &mut v,
        Some(reader.key.clone()),
        &ReadSessionArgs::start(r1.session.unwrap()),
    );
    assert_eq!(r_view["versions"].as_array().unwrap().len(), 2);
    assert_eq!(r_view["messages"].as_array().unwrap().len(), 1);

    // 4. Interruption between inner (`talk.session.ingest`) and outer (`import.session`) commits.
    let inter_raw = format!(
        "{}\n",
        json!({"step_index":0,"source":"user","type":"USER_INPUT","status":"DONE","created_at":"2026-10-01T10:00:00Z","content":"interrupted hello"})
    );
    let pre_msgs = pack_source_import::history::HistoryFile {
        stem: "inter-1".into(),
        parent: None,
    }
    .antigravity_messages(&inter_raw, 100)
    .unwrap();
    let inner_req = IngestSession {
        source: "antigravity".into(),
        native_session: "inter-1".into(),
        root: None,
        parent: None,
        thread: None,
        links: Vec::new(),
        messages: pre_msgs,
        raw: inter_raw.as_bytes().to_vec(),
        metadata: json!({}),
        spans: Vec::new(),
    };
    let inner_done: Ingested = decode(
        &proof_done(
            v.call(
                Some(seat.key.clone()),
                pack_talk::verbs::SESSION_INGEST,
                frame(place, &inner_req),
                place,
            ),
            &pack_talk::verbs::SESSION_INGEST,
        )
        .0,
    );
    assert_eq!(inner_done.added, 1);
    // Now outer `import.session` runs after the simulated crash: reconciles cleanly, adds 0.
    let reconciled = ingest_as(
        &mut v,
        Some(seat.key.clone()),
        &session_asked("antigravity", "inter-1", None, inter_raw.into_bytes()),
    );
    assert_eq!(reconciled.session, Some(inner_done.session));
    assert_eq!(reconciled.added, Some(0));

    // 5. Large bound field + nested consumer masking!
    let set = v.set(
        None,
        pack_talk::keys::MESSAGE_SPLIT_AT,
        SettingValue::Int(256),
    );
    v.done_or_confirmed(set, &Name::new("setting.set"));
    let secret_d = synth_secret('D');
    let big_pad = "x".repeat(400);
    let big_raw = format!(
        "{{\"type\":\"user\",\"uuid\":\"big-1\",\"timestamp\":\"2026-10-01T10:00:00Z\",\"message\":{{\"role\":\"user\",\"content\":[{{\"type\":\"tool_result\",\"tool_use_id\":\"bt1\",\"content\":\"{big_pad} {secret_d} tail\",\"is_error\":false}}]}}}}\n"
    );
    let big_res = ingest_as(
        &mut v,
        Some(seat.key.clone()),
        &session_asked("claude-code", "big-bound", None, big_raw.into_bytes()),
    );
    let big_sid = big_res.session.unwrap();
    let big_page = read_as(&mut v, None, &ReadSessionArgs::start(big_sid));
    let field_binding: Id =
        serde_json::from_value(big_page["messages"][0]["parts"][0]["output"]["binding"].clone())
            .expect("large output bound");
    let field_secret_off = (big_pad.len() + 1 + 8) as u64;
    let range_req = ReadSessionArgs {
        session: big_sid,
        after: None,
        binding: Some(field_binding),
        offset: Some(field_secret_off),
    };
    let owner_field_tail = read_as(&mut v, None, &range_req);
    let reader_field_tail = read_as(&mut v, Some(reader.key.clone()), &range_req);
    let owner_tail_bytes: Vec<u8> = owner_field_tail["bytes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b.as_u64().unwrap() as u8)
        .collect();
    let reader_tail_bytes: Vec<u8> = reader_field_tail["bytes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b.as_u64().unwrap() as u8)
        .collect();
    let expected_field = format!("{big_pad} {secret_d} tail");
    let expected_masked_field = format!("{big_pad} {} tail", "*".repeat(secret_d.len()));
    assert!(owner_tail_bytes == expected_field.as_bytes()[field_secret_off as usize..]);
    assert!(reader_tail_bytes == expected_masked_field.as_bytes()[field_secret_off as usize..]);

    // Nested consumer (called by Owner!) MUST see span-masked evidence, never plaintext.
    let nested_raw_req = ReadSessionArgs {
        session: big_sid,
        after: None,
        binding: Some(field_binding),
        offset: Some(field_secret_off),
    };
    let nested_bytes = proof_done(
        v.call(None, PROBE_READ, plain_frame(&nested_raw_req), place),
        &PROBE_READ,
    )
    .0;
    let nested_val = decode::<SessionRead>(&nested_bytes).0;
    let nested_tail: Vec<u8> = nested_val["bytes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b.as_u64().unwrap() as u8)
        .collect();
    assert!(
        nested_tail == expected_masked_field.as_bytes()[field_secret_off as usize..],
        "nested consumer must see masked span even when called by Owner"
    );

    // 6. `import.run` with shipped agent format routes through rich adapters + Talk when installed.
    let up: Uploaded = v.owner(
        pack_source_import::verbs::UPLOAD_PUT,
        &UploadPut {
            bytes: claude.as_bytes().to_vec(),
        },
        place,
    );
    let src_stated: pack_source_import::forms::SourceStated = v.owner(
        pack_source_import::verbs::SOURCE_ATTACH,
        &Attach {
            adapter: Adapter::Shipped(Format::ClaudeCodeLog),
            standing: false,
        },
        place,
    );
    let ran: pack_source_import::forms::Ran = v.owner(
        pack_source_import::verbs::RUN,
        &Run {
            source: src_stated.source,
            upload: Some(up.upload),
            file_stem: Some("via-run-1".into()),
            lose_unlanded: false,
        },
        place,
    );
    assert!(
        !ran.upload_kept,
        "upload taken cleanly without lose_unlanded when Talk keeps all parts"
    );
    assert_eq!(ran.counts.landed, 1);

    // 7. Erase fence: erasing a session prevents re-landing it.
    let erase_target = ingest_as(
        &mut v,
        Some(seat.key.clone()),
        &session_asked("cursor", "to-erase", None, cursor.as_bytes().to_vec()),
    );
    let erase_sid = erase_target.session.unwrap();
    let erase_read = read_as(&mut v, None, &ReadSessionArgs::start(erase_sid));
    let erase_conv: Id = serde_json::from_value(erase_read["conversation"].clone()).unwrap();
    v.erase(
        &session_key(ConversationId(erase_conv), SessionId(erase_sid)),
        place,
    );
    let after_erase = ingest_as(
        &mut v,
        Some(seat.key.clone()),
        &session_asked("cursor", "to-erase", None, cursor.as_bytes().to_vec()),
    );
    assert_eq!(
        after_erase.added,
        Some(0),
        "erased session must not re-land"
    );
    proof_refused(v.call(
        None,
        pack_talk::verbs::READ_SESSION,
        plain_frame(&ReadSessionArgs::start(erase_sid)),
        place,
    ));

    // 8. Isolated pack WITHOUT Talk: `import.session` refuses `import.keeper_unavailable`;
    //    `import.run` keeps legacy document-only behavior.
    let mut isolated = ProofVault::open(Build::default().with_pack(
        pack_source_import::declaration(),
        pack_source_import::body(),
    ));
    isolated.install(&pack_source_import::declaration());
    isolated.never_ask_for_reversible_work();
    let iso_refused = proof_refused(isolated.call(
        None,
        pack_source_import::verbs::SESSION,
        plain_frame(&session_asked(
            "cursor",
            "iso-1",
            None,
            cursor.as_bytes().to_vec(),
        )),
        place,
    ));
    assert_eq!(
        iso_refused.word,
        pack_source_import::words::KEEPER_UNAVAILABLE
    );

    let iso_up: Uploaded = isolated.owner(
        pack_source_import::verbs::UPLOAD_PUT,
        &UploadPut {
            bytes: cursor.as_bytes().to_vec(),
        },
        place,
    );
    let iso_src: pack_source_import::forms::SourceStated = isolated.owner(
        pack_source_import::verbs::SOURCE_ATTACH,
        &Attach {
            adapter: Adapter::Shipped(Format::HookTranscript),
            standing: false,
        },
        place,
    );
    let iso_ran: pack_source_import::forms::Ran = isolated.owner(
        pack_source_import::verbs::RUN,
        &Run {
            source: iso_src.source,
            upload: Some(iso_up.upload),
            file_stem: Some("iso-doc".into()),
            lose_unlanded: false,
        },
        place,
    );
    assert_eq!(
        iso_ran.counts.landed, 1,
        "isolated pack keeps legacy document-only import.run"
    );
}
