//! Host integration tests for `tools/house/marketing_packet.py` against the real installed
//! `artifacts` door in `oneiron`.

use core_pack_api::base::fingerprint::{Id, Purpose};
use host_node::door;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const PROGRAM: &str = env!("CARGO_BIN_EXE_oneiron");
const WAIT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(20);

fn id(label: &str) -> Id {
    Id::of(Purpose::new("test.marketing_packet"), &[label.as_bytes()])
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

impl Seat {}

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
