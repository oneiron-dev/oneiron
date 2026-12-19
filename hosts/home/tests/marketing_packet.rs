//! Host integration tests for `tools/house/marketing_packet.py` against the real installed
//! `artifacts` door in `oneiron`.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::{Axis, Place};
use host_node::door;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const CLIENT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tools/house/marketing_packet.py"
);
const WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(20);

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.marketing_packet"), &[label.as_bytes()])
}

fn place_value(world: Id, channel: &str) -> Value {
    json!(Place {
        world,
        facet: Axis::Whole,
        relationship: Axis::One(id(channel)),
        project: Axis::Whole,
    })
}

fn path_str(path: &Path) -> &str {
    path.to_str().expect("UTF-8 path")
}

fn said(output: &Output) -> String {
    let take = |b: &[u8]| {
        String::from_utf8_lossy(b)
            .chars()
            .take(2000)
            .collect::<String>()
    };
    format!(
        "exit {:?}: stdout={} stderr={}",
        output.status.code(),
        take(&output.stdout),
        take(&output.stderr)
    )
}

fn run_with_stdin(cmd: &mut Command, input: &[u8]) -> Output {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn process");
    let mut stdin = child.stdin.take().expect("piped stdin");
    let bytes = input.to_vec();
    let writer = std::thread::spawn(move || drop(stdin.write_all(&bytes)));
    let output = child.wait_with_output().expect("wait process");
    writer.join().expect("write stdin");
    output
}

fn sha256_hex(bytes: &[u8]) -> String {
    let out = run_with_stdin(&mut Command::new("sha256sum"), bytes);
    assert!(out.status.success(), "sha256sum: {}", said(&out));
    String::from_utf8(out.stdout)
        .expect("UTF-8 digest")
        .split_whitespace()
        .next()
        .expect("digest token")
        .to_owned()
}

fn canonical_json(value: &Value) -> String {
    let out = run_with_stdin(
        Command::new("python3").args([
            "-I",
            "-c",
            "import json, sys; print(json.dumps(json.loads(sys.stdin.buffer.read().decode('utf-8')), ensure_ascii=False, allow_nan=False, sort_keys=True, separators=(',', ':')), end='')",
        ]),
        value.to_string().as_bytes(),
    );
    assert!(out.status.success(), "canonical_json: {}", said(&out));
    String::from_utf8(out.stdout).expect("UTF-8 canonical JSON")
}

fn row_key_of(file_hex: &str) -> Value {
    let bytes: Vec<u8> = (0..file_hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&file_hex[i..i + 2], 16).expect("hex byte"))
        .collect();
    json!({"table": "memory.entity", "key": bytes})
}

fn hex_of_bytes(value: &Value) -> String {
    value
        .as_array()
        .expect("key byte array")
        .iter()
        .map(|b| format!("{:02x}", b.as_u64().expect("byte")))
        .collect()
}

struct Seat {
    person: String,
    dir: PathBuf,
}

impl Seat {
    fn port_env(&self, program: &str, seats_sock: &Path, place: &Value, vault: &str) -> String {
        json!([
            program,
            path_str(&self.dir),
            path_str(seats_sock),
            place,
            self.person,
            vault
        ])
        .to_string()
    }
}

struct Home {
    dir: tempfile::TempDir,
    host: Option<Child>,
    door: PathBuf,
    seats: PathBuf,
    vault: String,
    machine: String,
}

impl Home {
    fn start() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let data = dir.path().join("data");
        let keys = dir.path().join("keys");
        let door = keys.join("door");
        let seats = dir.path().join("seats.sock");
        let made = run_with_stdin(
            Command::new(PROGRAM)
                .arg("make")
                .arg(&data)
                .arg(&keys)
                .args(["--first-person", "Ann"])
                .env_remove("ONEIRON_DOOR")
                .env_remove("ONEIRON_AS")
                .env_remove("ONEIRON_SESSION"),
            b"",
        );
        assert!(made.status.success(), "make: {}", said(&made));
        let log = |name: &str| File::create(dir.path().join(name)).expect("log file");
        let host = Command::new(PROGRAM)
            .arg("run")
            .arg(&data)
            .arg(&keys)
            .arg("--seats")
            .arg(&seats)
            .stdout(log("host.out"))
            .stderr(log("host.err"))
            .spawn()
            .expect("spawn oneiron run");
        let mut home = Self {
            dir,
            host: Some(host),
            door,
            seats,
            vault: String::new(),
            machine: String::new(),
        };
        home.wait_ready();
        let installed = home.owner_done(&["install", "artifacts"], b"");
        assert_eq!(installed["answer"], "done", "install: {installed}");
        let status = door::ask(&home.door, "status", &json!({})).expect("status");
        home.vault = status["result"]["vault"]
            .as_str()
            .expect("vault id")
            .to_owned();
        home.machine = status["result"]["machine"]
            .as_str()
            .expect("machine id")
            .to_owned();
        home
    }

    fn host_logs(&self) -> String {
        let read = |n| fs::read_to_string(self.dir.path().join(n)).unwrap_or_default();
        format!("stdout={} stderr={}", read("host.out"), read("host.err"))
    }

    fn wait_ready(&mut self) {
        let start = Instant::now();
        while UnixStream::connect(&self.door).is_err() || UnixStream::connect(&self.seats).is_err()
        {
            if let Some(status) = self
                .host
                .as_mut()
                .expect("host")
                .try_wait()
                .expect("try_wait")
            {
                panic!("host exited early ({status}): {}", self.host_logs());
            }
            assert!(start.elapsed() < WAIT, "door timeout: {}", self.host_logs());
            std::thread::sleep(POLL);
        }
    }

    fn owner_raw(&self, args: &[&str], stdin: &[u8]) -> Output {
        run_with_stdin(
            Command::new(PROGRAM)
                .args(args)
                .env("ONEIRON_DOOR", &self.door)
                .env_remove("ONEIRON_AS")
                .env_remove("ONEIRON_SESSION"),
            stdin,
        )
    }

    fn owner_done(&self, args: &[&str], stdin: &[u8]) -> Value {
        let out = self.owner_raw(args, stdin);
        assert!(out.status.success(), "{args:?}: {}", said(&out));
        let reply: Value = serde_json::from_slice(&out.stdout).expect("JSON reply");
        assert_eq!(reply["answer"], "done", "{args:?}: {reply}");
        reply
    }

    fn confirm_held(&self, held: &Value) {
        let changed = held["receipt"]["changed"]
            .as_array()
            .expect("held receipt changed");
        let asks: Vec<String> = changed
            .iter()
            .filter(|row| row["table"] == "checkin.ask")
            .map(|row| hex_of_bytes(&row["key"]))
            .collect();
        assert_eq!(asks.len(), 1, "expected one open ask: {held}");
        let open = self.owner_done(&["call", "checkin.open_asks", "null"], b"");
        let ask = open["output"]
            .as_array()
            .expect("open asks")
            .iter()
            .find(|a| a["ask"] == asks[0].as_str())
            .expect("matching open ask");
        let yes = json!({
            "ask": asks[0],
            "reply": "ApproveOnce",
            "proof": "ConfirmByHand",
            "effect": ask["effect"],
        })
        .to_string();
        self.owner_done(&["call", "checkin.answer", &yes], b"");
    }

    fn enrol_seat(&self, label: &str, role: &str, place: &Value) -> Seat {
        let invite = json!({
            "kind": "Agent",
            "label": label,
            "lasts": 86_400_000,
            "by_link": false,
            "asks_account": false,
        })
        .to_string();
        let invited = self.owner_done(&["call", "people.invite", &invite], b"");
        let person = invited["output"]["person"]
            .as_str()
            .expect("invited person")
            .to_owned();
        let accept = json!({"invitation": invited["output"]["invitation"]}).to_string();
        self.owner_done(&["call", "people.accept", &accept], b"");
        let give = json!({
            "holder": {"kind": "Person", "id": person},
            "role": role,
            "reach": {"At": place},
        })
        .to_string();
        self.owner_done(&["call", "grant.give_role", &give], b"");
        let named = json!({
            "agent": person,
            "machine": self.machine,
            "moved_from": null,
        })
        .to_string();
        self.owner_done(&["call", "machine.name_agent", &named], b"");
        let dir = self.dir.path().join(format!("seat-{label}"));
        let key_out = self.owner_raw(&["key", "new", path_str(&dir), "--person", &person], b"");
        assert!(key_out.status.success(), "key new: {}", said(&key_out));
        let key_reply: Value = serde_json::from_slice(&key_out.stdout).expect("key JSON");
        let args_raw = key_reply["args_raw"].as_str().expect("args_raw").to_owned();
        let call_name = format!("enrol-{label}");
        let enrol = [
            "call",
            "people.enrol_key",
            "--call",
            &call_name,
            "--args-raw",
            &args_raw,
        ];
        let first: Value =
            serde_json::from_slice(&self.owner_raw(&enrol, b"").stdout).expect("enrol reply");
        if first["answer"] == "held" {
            self.confirm_held(&first);
            let start = Instant::now();
            loop {
                let poll: Value = serde_json::from_slice(&self.owner_raw(&enrol, b"").stdout)
                    .expect("enrol poll");
                if poll["answer"] == "done" {
                    break;
                }
                assert!(start.elapsed() < WAIT, "enrol timeout: {poll}");
                std::thread::sleep(Duration::from_millis(100));
            }
        } else {
            assert_eq!(first["answer"], "done", "enrol: {first}");
        }
        Seat { person, dir }
    }

    fn seat_call(&self, seat: &Seat, verb: &str, place: &Value, args: &Value) -> Value {
        let out = run_with_stdin(
            Command::new(PROGRAM)
                .args([
                    "--as",
                    path_str(&seat.dir),
                    "call",
                    verb,
                    "--place",
                    &place.to_string(),
                    "--args-stdin",
                ])
                .env_clear()
                .env("ONEIRON_DOOR", &self.seats),
            args.to_string().as_bytes(),
        );
        assert!(out.status.success(), "{verb}: {}", said(&out));
        let reply: Value = serde_json::from_slice(&out.stdout).expect("seat JSON reply");
        assert_eq!(reply["answer"], "done", "{verb}: {reply}");
        reply["output"].clone()
    }

    fn stop(mut self) {
        let stopped = self.owner_raw(&["stop"], b"");
        assert!(stopped.status.success(), "stop: {}", said(&stopped));
        let host = self.host.as_mut().expect("host");
        let start = Instant::now();
        while host.try_wait().expect("try_wait").is_none() {
            assert!(start.elapsed() < WAIT, "stop timeout: {}", self.host_logs());
            std::thread::sleep(POLL);
        }
        self.host = None;
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        if let Some(host) = self.host.as_mut() {
            let _ = host.kill();
            let _ = host.wait();
        }
    }
}

fn invoke_packet(op: &str, port_env: &str, request: &Value, hold: Option<&str>) -> Output {
    let mut cmd = Command::new("python3");
    cmd.args(["-I", CLIENT, op])
        .env("PACKET_PORT", port_env)
        .env_remove("PACKET_HOLD")
        .env_remove("ONEIRON_DOOR")
        .env_remove("ONEIRON_AS")
        .env_remove("ONEIRON_SESSION");
    if let Some(value) = hold {
        cmd.env("PACKET_HOLD", value);
    }
    run_with_stdin(&mut cmd, request.to_string().as_bytes())
}

fn packet_ok(op: &str, port_env: &str, request: &Value, hold: Option<&str>) -> Value {
    let out = invoke_packet(op, port_env, request, hold);
    assert!(out.status.success(), "{op} failed: {}", said(&out));
    let stdout = String::from_utf8(out.stdout.clone()).expect("UTF-8 stdout");
    let trimmed = stdout.strip_suffix('\n').unwrap_or(&stdout);
    let parsed: Value = serde_json::from_str(trimmed).expect("JSON output");
    assert_eq!(
        trimmed,
        canonical_json(&parsed),
        "{op} stdout must be canonical compact sorted JSON"
    );
    parsed
}

fn packet_err(op: &str, port_env: &str, request: &Value, hold: Option<&str>, why: &str) {
    let out = invoke_packet(op, port_env, request, hold);
    assert_eq!(
        out.status.code(),
        Some(1),
        "{why}: expected exit 1, got {}",
        said(&out)
    );
    assert!(
        out.stdout.is_empty(),
        "{why}: expected empty stdout on failure, got {}",
        said(&out)
    );
}

fn selection_item(slot: &str, origin: &str, bytes: &[u8], media_type: Option<&str>) -> Value {
    let mut item = json!({
        "slot": slot,
        "origin": origin,
        "sha256": sha256_hex(bytes),
    });
    if let Some(mt) = media_type {
        item["media_type"] = json!(mt);
    }
    item
}

fn write_executable(path: &Path, body: &str) {
    fs::write(path, body).expect("write script");
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("chmod +x");
}

#[test]
fn receiving_seat_recovers_exact_private_edition_without_workspace_or_later_edits() {
    let home = Home::start();
    let world = id("world-1");
    let marketing = place_value(world, "marketing-private");
    let other_place = place_value(world, "other-private");

    let writer = home.enrol_seat("writer", "member", &marketing);
    let receiver = home.enrol_seat("receiver", "guest", &marketing);
    let editor = home.enrol_seat("editor", "member", &marketing);
    let outsider = home.enrol_seat("outsider", "member", &other_place);

    let workspace = tempfile::tempdir().expect("job workspace");
    let brief_bytes = "Launch brief — café λ\nline 2\n".as_bytes();
    let hero_bytes: &[u8] = &[0x00, 0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0xff, 0xfe, 0x00];
    let empty_bytes: &[u8] = b"";
    fs::write(workspace.path().join("brief-1.md"), brief_bytes).expect("write brief");
    fs::write(workspace.path().join("hero.bin"), hero_bytes).expect("write hero");
    fs::write(workspace.path().join("empty.txt"), empty_bytes).expect("write empty");

    let part_brief = fs::read(workspace.path().join("brief-1.md")).unwrap();
    let part_hero = fs::read(workspace.path().join("hero.bin")).unwrap();
    let part_empty = fs::read(workspace.path().join("empty.txt")).unwrap();

    let binding = json!({
        "vault": home.vault,
        "place": marketing,
        "writer": writer.person,
        "handoff": "mkt-launch-01",
        "revision": 1,
        "note": "café",
    });
    let selection = json!([
        selection_item(
            "brief-1.md",
            "job:run-1.step_1",
            &part_brief,
            Some("text/markdown")
        ),
        selection_item("hero.bin", "job:run-1.step_2", &part_hero, None),
        selection_item(
            "empty.txt",
            "job:run-1.step_3",
            &part_empty,
            Some("text/plain")
        ),
    ]);
    let put_req = json!({
        "binding": binding,
        "selection": selection,
        "parts": [part_brief, part_hero, part_empty],
        "accepted": "fresh",
    });

    let writer_port = writer.port_env(PROGRAM, &home.seats, &marketing, &home.vault);
    let pin = packet_ok("put", &writer_port, &put_req, None);
    assert_eq!(pin["place"], marketing);
    assert_eq!(pin["version"], 1);

    // Dispose the job workspace completely before any receiving read.
    let workspace_path = workspace.path().to_path_buf();
    workspace.close().expect("remove workspace");
    assert!(!workspace_path.exists());

    // Make later edits in the vault: overwrite brief-1.md with v2 and add an unrelated artifact.
    let index_read = home.seat_call(
        &editor,
        "artifacts.read",
        &marketing,
        &json!({
            "artifact": row_key_of(pin["file"].as_str().unwrap()),
            "version": 1,
            "from": 0,
            "len": null,
        }),
    );
    let index_bytes: Vec<u8> = index_read["bytes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b.as_u64().unwrap() as u8)
        .collect();
    let manifest: Value = serde_json::from_slice(&index_bytes).unwrap();
    let brief_file = manifest["items"][0]["pin"]["file"].as_str().unwrap();
    let later = home.seat_call(
        &editor,
        "artifacts.upload",
        &marketing,
        &json!({
            "file": brief_file,
            "name": "brief-1.md",
            "media_type": "text/markdown",
            "bytes": b"LATER EDIT AFTER HANDOFF".to_vec(),
            "fork_from": null,
            "made_from": null,
        }),
    );
    assert_eq!(later["version"], 2);
    home.seat_call(
        &editor,
        "artifacts.upload",
        &marketing,
        &json!({
            "file": null,
            "name": "unrelated.txt",
            "media_type": "text/plain",
            "bytes": b"noise".to_vec(),
            "fork_from": null,
            "made_from": null,
        }),
    );

    // Receiving seat (read-only guest) recovers the exact edition without workspace or later edits.
    let receiver_port = receiver.port_env(PROGRAM, &home.seats, &marketing, &home.vault);
    let get_req = json!({
        "binding": binding,
        "selection": selection,
        "pin": pin,
    });
    let recovered = packet_ok("get", &receiver_port, &get_req, None);
    let expected = json!([
        {
            "slot": "brief-1.md",
            "origin": "job:run-1.step_1",
            "sha256": sha256_hex(brief_bytes),
            "media_type": "text/markdown",
            "bytes": brief_bytes.to_vec(),
        },
        {
            "slot": "hero.bin",
            "origin": "job:run-1.step_2",
            "sha256": sha256_hex(hero_bytes),
            "bytes": hero_bytes.to_vec(),
        },
        {
            "slot": "empty.txt",
            "origin": "job:run-1.step_3",
            "sha256": sha256_hex(empty_bytes),
            "media_type": "text/plain",
            "bytes": empty_bytes.to_vec(),
        },
    ]);
    assert_eq!(recovered, expected);

    // Outsider seat (member of another place only) is denied both by place check and by Gate.
    let outsider_other_port = outsider.port_env(PROGRAM, &home.seats, &other_place, &home.vault);
    packet_err(
        "get",
        &outsider_other_port,
        &get_req,
        None,
        "outsider at other place",
    );
    let outsider_mkt_port = outsider.port_env(PROGRAM, &home.seats, &marketing, &home.vault);
    packet_err(
        "get",
        &outsider_mkt_port,
        &get_req,
        None,
        "outsider claiming marketing place",
    );

    // Read-only guest cannot put even when binding.writer names itself.
    let mut guest_binding = binding.clone();
    guest_binding["writer"] = json!(receiver.person);
    let guest_put = json!({
        "binding": guest_binding,
        "selection": selection,
        "parts": [brief_bytes.to_vec(), hero_bytes.to_vec(), empty_bytes.to_vec()],
        "accepted": "fresh",
    });
    packet_err(
        "put",
        &receiver_port,
        &guest_put,
        None,
        "guest seat cannot upload",
    );

    // Wrong pin.place is rejected before reading.
    let mut wrong_pin = pin.clone();
    wrong_pin["place"] = other_place;
    packet_err(
        "get",
        &receiver_port,
        &json!({"binding": binding, "selection": selection, "pin": wrong_pin}),
        None,
        "pin.place mismatch",
    );

    home.stop();
}

#[test]
fn chained_editions_replay_hold_and_wire_contract() {
    let home = Home::start();
    let world = id("world-2");
    let marketing = place_value(world, "marketing-chain");
    let writer = home.enrol_seat("writer", "member", &marketing);
    let receiver = home.enrol_seat("receiver", "guest", &marketing);

    // Recording wrapper verifies exact argv and exact env == {"ONEIRON_DOOR": door_socket}.
    let log_path = home.dir.path().join("wire.jsonl");
    let wrapper_path = home.dir.path().join("record_oneiron.py");
    let wrapper_script = format!(
        r#"#!/usr/bin/python3
import json, subprocess, sys
raw = open("/proc/self/environ", "rb").read().split(b"\0")
env = dict(pair.decode("utf-8").split("=", 1) for pair in raw if pair)
with open({log:?}, "a", encoding="utf-8") as handle:
    handle.write(json.dumps({{
        "argv": sys.argv[1:],
        "env_keys": sorted(env.keys()),
        "door": env.get("ONEIRON_DOOR"),
    }}) + "\n")
data = sys.stdin.buffer.read()
proc = subprocess.run([{program:?}, *sys.argv[1:]], input=data, env=env)
raise SystemExit(proc.returncode)
"#,
        log = path_str(&log_path),
        program = PROGRAM,
    );
    write_executable(&wrapper_path, &wrapper_script);

    let writer_port = writer.port_env(
        path_str(&wrapper_path),
        &home.seats,
        &marketing,
        &home.vault,
    );
    let receiver_port = receiver.port_env(PROGRAM, &home.seats, &marketing, &home.vault);

    let copy_v1 = b"Edition 1 headline".to_vec();
    let asset_same = b"\x01\x02\x03binary-asset".to_vec();
    let binding1 = json!({
        "vault": home.vault,
        "place": marketing,
        "writer": writer.person,
        "campaign": "spring-2026",
        "revision": "rev-1",
    });
    let selection1 = json!([
        selection_item("copy.md", "job:1.copy", &copy_v1, Some("text/markdown")),
        selection_item("asset.bin", "job:1.asset", &asset_same, None),
    ]);
    let put1_req = json!({
        "binding": binding1,
        "selection": selection1,
        "parts": [copy_v1, asset_same],
        "accepted": "fresh",
    });
    let pin1 = packet_ok("put", &writer_port, &put1_req, None);

    // Check every recorded door invocation matches the frozen wire contract exactly.
    let expected_place = canonical_json(&marketing);
    let entries: Vec<Value> = fs::read_to_string(&log_path)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(!entries.is_empty());
    for entry in &entries {
        assert_eq!(entry["env_keys"], json!(["ONEIRON_DOOR"]));
        assert_eq!(entry["door"], json!(path_str(&home.seats)));
        let argv = entry["argv"].as_array().unwrap();
        assert_eq!(argv.len(), 7, "argv: {argv:?}");
        assert_eq!(argv[0], "--as");
        assert_eq!(argv[1], path_str(&writer.dir));
        assert_eq!(argv[2], "call");
        assert_eq!(argv[4], "--place");
        assert_eq!(argv[5], expected_place);
        assert_eq!(argv[6], "--args-stdin");
    }

    // Edition 2 chains cleanly from previous: reuses copy.md (v2), asset.bin (v1), index.json (v2),
    // and adds new slot cta.txt (v1).
    let copy_v2 = b"Edition 2 updated headline".to_vec();
    let cta_v1 = b"Sign up now".to_vec();
    let binding2 = json!({
        "vault": home.vault,
        "place": marketing,
        "writer": writer.person,
        "campaign": "spring-2026",
        "revision": "rev-2",
    });
    let selection2 = json!([
        selection_item("copy.md", "job:2.copy", &copy_v2, Some("text/markdown")),
        selection_item("asset.bin", "job:2.asset", &asset_same, None),
        selection_item("cta.txt", "job:2.cta", &cta_v1, Some("text/plain")),
    ]);
    let put2_req = json!({
        "binding": binding2,
        "selection": selection2,
        "parts": [copy_v2, asset_same, cta_v1],
        "accepted": "fresh",
        "previous": {"binding": binding1, "pin": pin1},
    });
    let pin2 = packet_ok("put", &writer_port, &put2_req, None);
    assert_eq!(pin2["file"], pin1["file"], "index file ID must be reused");
    assert_eq!(pin2["version"], 2, "index version must advance to 2");

    // Inspect both manifests directly to confirm per-slot file ID reuse.
    let read_manifest = |ver: u64| -> Value {
        let out = home.seat_call(
            &writer,
            "artifacts.read",
            &marketing,
            &json!({
                "artifact": row_key_of(pin1["file"].as_str().unwrap()),
                "version": ver,
                "from": 0,
                "len": null,
            }),
        );
        let raw: Vec<u8> = out["bytes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| b.as_u64().unwrap() as u8)
            .collect();
        serde_json::from_slice(&raw).unwrap()
    };
    let m1 = read_manifest(1);
    let m2 = read_manifest(2);
    assert_eq!(m2["items"][0]["pin"]["file"], m1["items"][0]["pin"]["file"]);
    assert_eq!(m2["items"][0]["pin"]["version"], 2);
    assert_eq!(m2["items"][1]["pin"]["file"], m1["items"][1]["pin"]["file"]);
    assert_eq!(m2["items"][1]["pin"]["version"], 1);
    assert_ne!(m2["items"][2]["pin"]["file"], m1["items"][0]["pin"]["file"]);
    assert_eq!(m2["items"][2]["pin"]["version"], 1);

    // Receiver recovers both editions cleanly.
    let got1 = packet_ok(
        "get",
        &receiver_port,
        &json!({"binding": binding1, "selection": selection1, "pin": pin1}),
        None,
    );
    assert_eq!(got1[0]["bytes"], json!(copy_v1));
    assert_eq!(got1[1]["bytes"], json!(asset_same));
    let got2 = packet_ok(
        "get",
        &receiver_port,
        &json!({"binding": binding2, "selection": selection2, "pin": pin2}),
        None,
    );
    assert_eq!(got2[0]["bytes"], json!(copy_v2));
    assert_eq!(got2[1]["bytes"], json!(asset_same));
    assert_eq!(got2[2]["bytes"], json!(cta_v1));

    // Negative previous checks: identical revision or mismatched non-revision binding field.
    let same_rev = json!({
        "binding": binding1,
        "selection": selection1,
        "parts": [copy_v1, asset_same],
        "accepted": "fresh",
        "previous": {"binding": binding1, "pin": pin1},
    });
    packet_err("put", &writer_port, &same_rev, None, "same revision");
    let mut diff_campaign = binding2.clone();
    diff_campaign["campaign"] = json!("autumn-2026");
    let bad_chain = json!({
        "binding": diff_campaign,
        "selection": selection2,
        "parts": [copy_v2, asset_same, cta_v1],
        "accepted": "fresh",
        "previous": {"binding": binding1, "pin": pin1},
    });
    packet_err(
        "put",
        &writer_port,
        &bad_chain,
        None,
        "previous binding differs outside revision",
    );

    // Replay with committed verifies via get() and returns committed with zero artifacts.upload calls.
    fs::write(&log_path, "").unwrap();
    let replay1 = json!({
        "binding": binding1,
        "selection": selection1,
        "parts": [copy_v1, asset_same],
        "accepted": "replay",
        "committed": pin1,
    });
    let replayed = packet_ok("put", &writer_port, &replay1, None);
    assert_eq!(replayed, pin1);
    let replay_verbs: Vec<String> = fs::read_to_string(&log_path)
        .unwrap()
        .lines()
        .map(|l| {
            serde_json::from_str::<Value>(l).unwrap()["argv"][3]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert!(
        !replay_verbs.iter().any(|v| v == "artifacts.upload"),
        "replay must not upload: {replay_verbs:?}"
    );

    // Chained replay with both previous and committed also verifies without uploading,
    // and parts may be passed as a slot-keyed object.
    fs::write(&log_path, "").unwrap();
    let replay2 = json!({
        "binding": binding2,
        "selection": selection2,
        "parts": {
            "copy.md": copy_v2,
            "asset.bin": asset_same,
            "cta.txt": cta_v1,
        },
        "accepted": "replay",
        "previous": {"binding": binding1, "pin": pin1},
        "committed": pin2,
    });
    let replayed2 = packet_ok("put", &writer_port, &replay2, None);
    assert_eq!(replayed2, pin2);
    let replay2_verbs: Vec<String> = fs::read_to_string(&log_path)
        .unwrap()
        .lines()
        .map(|l| {
            serde_json::from_str::<Value>(l).unwrap()["argv"][3]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert!(
        !replay2_verbs.iter().any(|v| v == "artifacts.upload"),
        "chained replay must not upload: {replay2_verbs:?}"
    );

    // Replay with mismatched committed pin fails, and non-fresh put without committed fails.
    let bad_replay = json!({
        "binding": binding1,
        "selection": selection1,
        "parts": [copy_v1, asset_same],
        "accepted": "replay",
        "committed": pin2,
    });
    packet_err(
        "put",
        &writer_port,
        &bad_replay,
        None,
        "mismatched committed",
    );
    let non_fresh = json!({
        "binding": binding1,
        "selection": selection1,
        "parts": [copy_v1, asset_same],
        "accepted": "stale",
    });
    packet_err("put", &writer_port, &non_fresh, None, "accepted != fresh");

    // PACKET_HOLD=paused blocks put with zero door calls, while get still succeeds.
    fs::write(&log_path, "").unwrap();
    packet_err(
        "put",
        &writer_port,
        &put1_req,
        Some("paused"),
        "PACKET_HOLD=paused blocks put",
    );
    assert!(
        fs::read_to_string(&log_path).unwrap().is_empty(),
        "paused put must not call the door"
    );
    let got_while_paused = packet_ok(
        "get",
        &receiver_port,
        &json!({"binding": binding1, "selection": selection1, "pin": pin1}),
        Some("paused"),
    );
    assert_eq!(got_while_paused, got1);

    home.stop();
}

#[test]
fn validation_forgery_archive_and_same_size_byte_flip_rejection() {
    let home = Home::start();
    let world = id("world-3");
    let marketing = place_value(world, "marketing-integrity");
    let other_place = place_value(world, "other-integrity");
    let writer = home.enrol_seat("writer", "member", &marketing);
    let receiver = home.enrol_seat("receiver", "guest", &marketing);
    let impostor = home.enrol_seat("impostor", "member", &marketing);

    let writer_port = writer.port_env(PROGRAM, &home.seats, &marketing, &home.vault);
    let receiver_port = receiver.port_env(PROGRAM, &home.seats, &marketing, &home.vault);

    let body = b"Exact marketing payload 12345".to_vec();
    let binding = json!({
        "vault": home.vault,
        "place": marketing,
        "writer": writer.person,
        "revision": 1,
    });
    let selection = json!([selection_item(
        "deck.txt",
        "job:7.deck",
        &body,
        Some("text/plain")
    )]);
    let put_req = json!({
        "binding": binding,
        "selection": selection,
        "parts": [body],
        "accepted": "fresh",
    });
    let pin = packet_ok("put", &writer_port, &put_req, None);

    // Common & put validation rejections.
    let mut bad_vault = put_req.clone();
    bad_vault["binding"]["vault"] = json!("wrong-vault");
    packet_err("put", &writer_port, &bad_vault, None, "wrong vault");

    let mut bad_place = put_req.clone();
    bad_place["binding"]["place"] = other_place;
    packet_err("put", &writer_port, &bad_place, None, "wrong place");

    let mut bad_writer = put_req.clone();
    bad_writer["binding"]["writer"] = json!(impostor.person);
    packet_err("put", &writer_port, &bad_writer, None, "writer != person");

    let mut empty_sel = put_req.clone();
    empty_sel["selection"] = json!([]);
    empty_sel["parts"] = json!([]);
    packet_err("put", &writer_port, &empty_sel, None, "empty selection");

    let dup_sel = json!({
        "binding": binding,
        "selection": [
            selection_item("dup.txt", "job:1", &body, None),
            selection_item("dup.txt", "job:2", &body, None),
        ],
        "parts": [body, body],
        "accepted": "fresh",
    });
    packet_err("put", &writer_port, &dup_sel, None, "duplicate slot");

    for bad_slot in ["", "-lead", ".dot", "dir/file", "slot:colon"] {
        let req = json!({
            "binding": binding,
            "selection": [selection_item(bad_slot, "job:1", &body, None)],
            "parts": [body],
            "accepted": "fresh",
        });
        packet_err(
            "put",
            &writer_port,
            &req,
            None,
            &format!("bad slot {bad_slot:?}"),
        );
    }
    for bad_origin in ["", "-lead", "bad/slash", "bad space"] {
        let req = json!({
            "binding": binding,
            "selection": [selection_item("ok.txt", bad_origin, &body, None)],
            "parts": [body],
            "accepted": "fresh",
        });
        packet_err(
            "put",
            &writer_port,
            &req,
            None,
            &format!("bad origin {bad_origin:?}"),
        );
    }

    let mut bad_parts_len = put_req.clone();
    bad_parts_len["parts"] = json!([body, body]);
    packet_err(
        "put",
        &writer_port,
        &bad_parts_len,
        None,
        "parts length mismatch",
    );

    let mut bad_sha = put_req.clone();
    bad_sha["parts"] = json!([b"Exact marketing payload 12346".to_vec()]);
    packet_err("put", &writer_port, &bad_sha, None, "part sha256 mismatch");

    // Read the canonical manifest bytes stored for `pin`.
    let index_read = home.seat_call(
        &writer,
        "artifacts.read",
        &marketing,
        &json!({
            "artifact": row_key_of(pin["file"].as_str().unwrap()),
            "version": 1,
            "from": 0,
            "len": null,
        }),
    );
    let raw_index: Vec<u8> = index_read["bytes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b.as_u64().unwrap() as u8)
        .collect();
    let manifest_val: Value = serde_json::from_slice(&raw_index).unwrap();
    let part_file = manifest_val["items"][0]["pin"]["file"]
        .as_str()
        .unwrap()
        .to_owned();

    // Forged writer: impostor uploads the exact same canonical manifest bytes claiming writer.person.
    let forged_up = home.seat_call(
        &impostor,
        "artifacts.upload",
        &marketing,
        &json!({
            "file": null,
            "name": "index.json",
            "media_type": "application/json",
            "bytes": raw_index,
            "fork_from": null,
            "made_from": null,
        }),
    );
    let forged_pin = json!({
        "file": forged_up["file"],
        "version": forged_up["version"],
        "hash": forged_up["hash"],
        "bytes": forged_up["bytes"],
        "place": marketing,
    });
    packet_err(
        "get",
        &receiver_port,
        &json!({"binding": binding, "selection": selection, "pin": forged_pin}),
        None,
        "forged writer must fail artifacts.versions check",
    );

    // Non-canonical index.json uploaded directly by writer is rejected.
    let pretty_index = serde_json::to_vec_pretty(&manifest_val).unwrap();
    assert_ne!(pretty_index, raw_index);
    let noncanon_up = home.seat_call(
        &writer,
        "artifacts.upload",
        &marketing,
        &json!({
            "file": null,
            "name": "index.json",
            "media_type": "application/json",
            "bytes": pretty_index,
            "fork_from": null,
            "made_from": null,
        }),
    );
    let noncanon_pin = json!({
        "file": noncanon_up["file"],
        "version": noncanon_up["version"],
        "hash": noncanon_up["hash"],
        "bytes": noncanon_up["bytes"],
        "place": marketing,
    });
    packet_err(
        "get",
        &receiver_port,
        &json!({"binding": binding, "selection": selection, "pin": noncanon_pin}),
        None,
        "non-canonical index.json must be rejected",
    );

    // Selection mismatch on get is rejected.
    packet_err(
        "get",
        &receiver_port,
        &json!({
            "binding": binding,
            "selection": [selection_item("deck.txt", "job:7.other", &body, Some("text/plain"))],
            "pin": pin,
        }),
        None,
        "selection mismatch on get",
    );

    // Archiving manifest version or part version rejects get; restoring makes get succeed again.
    let get_req = json!({"binding": binding, "selection": selection, "pin": pin});
    home.seat_call(
        &writer,
        "artifacts.version.archive",
        &marketing,
        &json!({"file": pin["file"], "version": 1}),
    );
    packet_err("get", &receiver_port, &get_req, None, "archived manifest");
    home.seat_call(
        &writer,
        "artifacts.version.restore",
        &marketing,
        &json!({"file": pin["file"], "version": 1}),
    );
    packet_ok("get", &receiver_port, &get_req, None);

    home.seat_call(
        &writer,
        "artifacts.version.archive",
        &marketing,
        &json!({"file": part_file, "version": 1}),
    );
    packet_err("get", &receiver_port, &get_req, None, "archived part");
    home.seat_call(
        &writer,
        "artifacts.version.restore",
        &marketing,
        &json!({"file": part_file, "version": 1}),
    );
    packet_ok("get", &receiver_port, &get_req, None);

    // Same-size byte flip in artifacts.read (leaving hash/total/version intact) is caught by sha256!
    let flip_get_proxy = home.dir.path().join("flip_get.py");
    let flip_get_script = format!(
        r#"#!/usr/bin/python3
import json, os, subprocess, sys
data = sys.stdin.buffer.read()
proc = subprocess.run([{program:?}, *sys.argv[1:]], input=data, env=dict(os.environ), capture_output=True)
if proc.returncode == 0 and len(sys.argv) >= 5 and sys.argv[4] == "artifacts.read":
    req = json.loads(data.decode("utf-8"))
    if req.get("artifact", {{}}).get("key") == list(bytes.fromhex({target:?})):
        reply = json.loads(proc.stdout.decode("utf-8"))
        reply["output"]["bytes"][0] ^= 1
        sys.stdout.buffer.write(json.dumps(reply).encode("utf-8"))
        raise SystemExit(0)
sys.stdout.buffer.write(proc.stdout)
sys.stderr.buffer.write(proc.stderr)
raise SystemExit(proc.returncode)
"#,
        program = PROGRAM,
        target = part_file,
    );
    write_executable(&flip_get_proxy, &flip_get_script);
    let flipped_receiver_port = receiver.port_env(
        path_str(&flip_get_proxy),
        &home.seats,
        &marketing,
        &home.vault,
    );
    packet_err(
        "get",
        &flipped_receiver_port,
        &get_req,
        None,
        "same-size byte flip on get must be caught by sha256",
    );

    // Same-size byte flip during put's read-back verification is also caught.
    let flip_put_proxy = home.dir.path().join("flip_put.py");
    let flip_put_script = format!(
        r#"#!/usr/bin/python3
import json, os, subprocess, sys
data = sys.stdin.buffer.read()
proc = subprocess.run([{program:?}, *sys.argv[1:]], input=data, env=dict(os.environ), capture_output=True)
if proc.returncode == 0 and len(sys.argv) >= 5 and sys.argv[4] == "artifacts.read":
    reply = json.loads(proc.stdout.decode("utf-8"))
    reply["output"]["bytes"][0] ^= 1
    sys.stdout.buffer.write(json.dumps(reply).encode("utf-8"))
    raise SystemExit(0)
sys.stdout.buffer.write(proc.stdout)
sys.stderr.buffer.write(proc.stderr)
raise SystemExit(proc.returncode)
"#,
        program = PROGRAM,
    );
    write_executable(&flip_put_proxy, &flip_put_script);
    let flipped_writer_port = writer.port_env(
        path_str(&flip_put_proxy),
        &home.seats,
        &marketing,
        &home.vault,
    );
    let mut put_req_rev2 = put_req.clone();
    put_req_rev2["binding"]["revision"] = json!(2);
    packet_err(
        "put",
        &flipped_writer_port,
        &put_req_rev2,
        None,
        "same-size byte flip on put read-back must be caught",
    );

    // Seat key mismatch: PACKET_PORT names writer.person, but seat_dir holds impostor key.
    let spoofed_port = json!([
        PROGRAM,
        path_str(&impostor.dir),
        path_str(&home.seats),
        marketing,
        writer.person,
        home.vault
    ])
    .to_string();
    let mut put_req_rev3 = put_req.clone();
    put_req_rev3["binding"]["revision"] = json!(3);
    packet_err(
        "put",
        &spoofed_port,
        &put_req_rev3,
        None,
        "spoofed seat key must fail receipt actor check on put",
    );
    packet_err(
        "get",
        &spoofed_port,
        &get_req,
        None,
        "spoofed seat key must fail receipt actor check on get",
    );

    // Selection items may carry integer byte length, and get accepts pins with new_version or without bytes.
    let mut sized_item = selection_item("deck.txt", "job:7.sized", &body, Some("text/plain"));
    sized_item["bytes"] = json!(body.len());
    let mut sized_binding = binding.clone();
    sized_binding["revision"] = json!(4);
    let sized_sel = json!([sized_item]);
    let sized_put = json!({
        "binding": sized_binding,
        "selection": sized_sel,
        "parts": [{"slot": "deck.txt", "bytes": body}],
        "accepted": "fresh",
    });
    let sized_pin = packet_ok("put", &writer_port, &sized_put, None);
    let mut pin_with_flag = sized_pin.clone();
    pin_with_flag["new_version"] = json!(true);
    let got_flag = packet_ok(
        "get",
        &receiver_port,
        &json!({"binding": sized_binding, "selection": sized_sel, "pin": pin_with_flag}),
        None,
    );
    assert_eq!(got_flag[0]["bytes"], json!(body));
    let mut pin_without_bytes = sized_pin.clone();
    pin_without_bytes.as_object_mut().unwrap().remove("bytes");
    let got_no_bytes = packet_ok(
        "get",
        &receiver_port,
        &json!({"binding": sized_binding, "selection": sized_sel, "pin": pin_without_bytes}),
        None,
    );
    assert_eq!(got_no_bytes[0]["bytes"], json!(body));

    // Invalid CLI subcommand and invalid JSON input exit 1 with empty stdout.
    packet_err("badop", &writer_port, &put_req, None, "unknown subcommand");
    let bad_json = run_with_stdin(
        Command::new("python3")
            .args(["-I", CLIENT, "get"])
            .env("PACKET_PORT", &receiver_port),
        b"{not valid json",
    );
    assert_eq!(
        bad_json.status.code(),
        Some(1),
        "bad json: {}",
        said(&bad_json)
    );
    assert!(bad_json.stdout.is_empty());

    let deep_json = format!("{}{}", "[".repeat(2000), "]".repeat(2000));
    let nested = run_with_stdin(
        Command::new("python3")
            .args(["-I", CLIENT, "get"])
            .env("PACKET_PORT", &receiver_port),
        deep_json.as_bytes(),
    );
    assert_eq!(
        nested.status.code(),
        Some(1),
        "deeply nested json: {}",
        said(&nested)
    );
    assert!(nested.stdout.is_empty());

    home.stop();
}
