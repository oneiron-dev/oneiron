//! End-to-end verification of the native company Codex hook binary (`company_codex`) against a
//! real local Oneiron vault, seats door, linked `oneiron` binary, and MCP server.

use serde_json::{Value, json};
use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Output, Stdio};
use std::thread;
use tempfile::TempDir;

const COMPANY_CODEX: &str = env!("CARGO_BIN_EXE_company_codex");

const VAULT_SCRIPT: &str = r#"
umask 077
. tools/m3/move_company_in.sh
. tools/m2/seat.sh
m1_config
trap 'stop_b; stop_a' EXIT
{
    need_a && need_pack notes && need_pack talk && need_b || exit 1
    PA=$M1_PROGRAM
    DOOR_A=$T/a.keys/door
    PB=$TB/o
    DOOR_B=$TB/b.keys/door
    FA=$T
    SEAT_A=$T/a.seat
    SEAT_B=$TB/b.seat
    HARNESS=codex ONEIRON_MODEL=codex-test-model move_company_in P "$T/ws-P" || exit 2
    HARNESS=codex ONEIRON_MODEL=codex-q-model move_company_in Q "$T/ws-Q" || exit 3
} >/dev/null
printf 'ready\n'
read -r line
"#;

struct Vault {
    host: Child,
    root: TempDir,
    program: PathBuf,
}

impl Drop for Vault {
    fn drop(&mut self) {
        drop(self.host.stdin.take());
        let _ = self.host.wait();
    }
}

impl Vault {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        for dir in ["owner", "ws-P", "ws-Q", "custom-codex", "transcripts"] {
            fs::create_dir(root.path().join(dir)).unwrap();
        }
        let program = env::var_os("M1_PROGRAM")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_BIN_EXE_host-node")).with_file_name("oneiron")
            });
        assert!(
            program.is_file(),
            "linked oneiron binary not found at {}",
            program.display()
        );
        let mut host = Command::new("/bin/bash")
            .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .args(["-c", VAULT_SCRIPT])
            .env_clear()
            .env("M1_PROGRAM", &program)
            .env("M1_CONFIG", "/dev/null")
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", root.path().join("owner"))
            .env("T", root.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut ready = String::new();
        BufReader::new(host.stdout.take().unwrap())
            .read_line(&mut ready)
            .unwrap();
        assert_eq!(ready, "ready\n", "local vault failed to start");
        Self {
            host,
            root,
            program,
        }
    }

    fn field(&self, company: &str, key: &str) -> String {
        let made = self.root.path().join(format!("lead-{company}.made"));
        fs::read_to_string(made)
            .unwrap()
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{key}=")))
            .unwrap()
            .to_owned()
    }

    fn binding_path(&self, company: &str) -> PathBuf {
        self.root
            .path()
            .join(format!("ws-{company}/.oneiron/kit.txt"))
    }

    fn seat_call(&self, company: &str, verb: &str, args: &Value) -> Value {
        let out = Command::new(&self.program)
            .current_dir(self.root.path())
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("ONEIRON_DOOR", self.root.path().join("a.seat"))
            .arg("--as")
            .arg(self.root.path().join(format!("lead-{company}")))
            .args([
                "call",
                verb,
                "--place",
                &self.field(company, "place"),
                &args.to_string(),
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "seat call {verb} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).expect("door JSON answer")
    }

    fn room_turns(&self, company: &str) -> Vec<Value> {
        let args = json!({
            "room": self.field(company, "room"),
            "after": null,
            "rows": 64,
            "order": "OldestFirst"
        });
        let ans = self.seat_call(company, "talk.read.room", &args);
        assert_eq!(ans["answer"], "done", "talk.read.room: {ans}");
        ans["output"]["turns"].as_array().unwrap().clone()
    }

    fn create_plan(&self, company: &str, title: &str, text: &str) -> String {
        let args = json!({
            "kind": "plan",
            "title": title,
            "text": text,
            "tags": [],
            "about": [],
            "overrides": {
                "extraction": null,
                "level": null,
                "retention": null,
                "archive_after_days": null
            },
            "source": "Observed",
            "written_from": [],
            "origin": null
        });
        let ans = self.seat_call(company, "notes.create", &args);
        assert_eq!(ans["answer"], "done", "notes.create: {ans}");
        ans["output"]["note"].as_str().unwrap().to_string()
    }
}

struct McpClient {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl Drop for McpClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl McpClient {
    fn start_from_kit(v: &Vault, company: &str) -> Self {
        let kit = fs::read_to_string(v.binding_path(company)).unwrap();
        let seat_line = kit
            .lines()
            .find_map(|l| l.trim().strip_prefix("SEAT = "))
            .expect("codex kit SEAT line");
        let seat: Value = serde_json::from_str(seat_line).unwrap();
        let program = seat["program"].as_str().unwrap();
        let env_map = seat["env"].as_object().unwrap();
        let key_dir = env_map["ONEIRON_AS"].as_str().unwrap();
        let mut cmd = Command::new(program);
        cmd.env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("ONEIRON_DOOR", env_map["ONEIRON_DOOR"].as_str().unwrap())
            .env("ONEIRON_PLACE", env_map["ONEIRON_PLACE"].as_str().unwrap())
            .env("ONEIRON_ROOM", env_map["ONEIRON_ROOM"].as_str().unwrap())
            .env("ONEIRON_REPLY_BUDGET", "8000")
            .args(["--as", key_dir, "mcp"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = cmd.spawn().expect("spawn MCP server");
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut client = Self {
            child,
            stdin,
            stdout,
            next_id: 1,
        };
        let init = client.request(
            "initialize",
            json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": {"name": "codex-test", "version": "1.0"}
            }),
        );
        assert!(init.get("result").is_some(), "MCP initialize: {init}");
        client.notify("notifications/initialized", json!({}));
        client
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        serde_json::from_str(line.trim()).expect("MCP JSON-RPC reply")
    }

    fn notify(&mut self, method: &str, params: Value) {
        let msg = json!({"jsonrpc": "2.0", "method": method, "params": params});
        writeln!(self.stdin, "{msg}").unwrap();
        self.stdin.flush().unwrap();
    }

    fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
        let reply = self.request("tools/call", json!({"name": name, "arguments": arguments}));
        assert_eq!(
            reply.pointer("/result/isError").and_then(Value::as_bool),
            Some(false),
            "MCP tool {name} failed: {reply}"
        );
        let text = reply
            .pointer("/result/content/0/text")
            .and_then(Value::as_str)
            .expect("MCP tool text");
        serde_json::from_str(text).expect("MCP tool JSON output")
    }
}

fn split_no_shell_command(cmd: &str) -> Vec<String> {
    assert!(
        !cmd.contains("sh -c") && !cmd.contains("bash -c") && !cmd.contains("eval "),
        "emitted hook command must not invoke a shell: {cmd}"
    );
    let mut out = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    for c in cmd.chars() {
        match c {
            '\'' => in_single = !in_single,
            ' ' if !in_single => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(c),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

fn managed_command(hooks_json: &Value, event: &str) -> Vec<String> {
    let groups = hooks_json["hooks"][event]
        .as_array()
        .expect("event hook array");
    let matching: Vec<&str> = groups
        .iter()
        .flat_map(|g| g["hooks"].as_array().into_iter().flatten())
        .filter_map(|h| h["command"].as_str())
        .filter(|c| c.contains("company_codex"))
        .collect();
    assert_eq!(
        matching.len(),
        1,
        "expected exactly one company_codex command for {event}, got {matching:?}"
    );
    split_no_shell_command(matching[0])
}

fn run_hook_with_hostile_env(v: &Vault, argv: &[String], event_payload: &Value) -> Output {
    let mut polluted = event_payload.clone();
    let obj = polluted.as_object_mut().unwrap();
    obj.insert(
        "ONEIRON_DOOR".into(),
        json!(v.root.path().join("a.keys/door")),
    );
    obj.insert("ONEIRON_AS".into(), json!(v.root.path().join("lead-Q")));
    obj.insert("ONEIRON_PLACE".into(), json!(v.field("Q", "place")));
    obj.insert("ONEIRON_ROOM".into(), json!(v.field("Q", "room")));
    obj.insert("door".into(), json!(v.root.path().join("a.keys/door")));
    obj.insert("room".into(), json!(v.field("Q", "room")));
    obj.insert("place".into(), json!(v.field("Q", "place")));
    obj.insert("binding".into(), json!(v.binding_path("Q")));
    obj.insert("program".into(), json!("/bin/false"));
    obj.insert(
        "env".into(),
        json!({"ONEIRON_DOOR": v.root.path().join("a.keys/door")}),
    );

    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("ONEIRON_DOOR", v.root.path().join("a.keys/door"))
        .env("ONEIRON_AS", v.root.path().join("lead-Q"))
        .env("ONEIRON_PLACE", v.field("Q", "place"))
        .env("ONEIRON_ROOM", v.field("Q", "room"))
        .env("ONEIRON_TABLE", "not-valid-json")
        .env("ONEIRON_SESSION", "spoofed-env-session")
        .env("ONEIRON_PROGRAM", "/bin/false")
        .env("ONEIRON_HARNESS", "spoofed-harness")
        .env("ONEIRON_MODEL", "spoofed-model")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn emitted hook command");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(polluted.to_string().as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

fn write_codex_rollout(path: &Path, session_id: &str, exchanges: &[(&str, &str)]) {
    let mut lines = vec![
        json!({
            "timestamp": "2026-12-18T20:00:00Z",
            "type": "session_meta",
            "payload": {"id": session_id, "cwd": "/tmp"}
        })
        .to_string(),
    ];
    for (asked, said) in exchanges {
        lines.push(
            json!({
                "timestamp": "2026-12-18T20:00:01Z",
                "type": "response_item",
                "payload": {
                    "type": "message",
                    "role": "user",
                    "content": [{"type": "input_text", "text": format!("<environment_context>ok</environment_context>\n{asked}")}]
                }
            })
            .to_string(),
        );
        lines.push(
            json!({
                "timestamp": "2026-12-18T20:00:02Z",
                "type": "event_msg",
                "payload": {"type": "user_message", "message": asked}
            })
            .to_string(),
        );
        lines.push(
            json!({
                "timestamp": "2026-12-18T20:00:03Z",
                "type": "event_msg",
                "payload": {"type": "agent_message", "message": said}
            })
            .to_string(),
        );
        lines.push(
            json!({
                "timestamp": "2026-12-18T20:00:04Z",
                "type": "response_item",
                "payload": {
                    "type": "message",
                    "role": "assistant",
                    "content": [{"type": "output_text", "text": said}]
                }
            })
            .to_string(),
        );
    }
    fs::write(path, lines.join("\n") + "\n").unwrap();
}

fn turn_text(turn: &Value) -> String {
    turn["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

fn write_private_binding(dir: &Path, name: &str, content: &str) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
    let path = dir.join(name);
    fs::write(&path, content).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    path
}

fn check_emit_and_validation(v: &Vault) -> Value {
    let ws_p = v.root.path().join("ws-P");
    let codex_dir = ws_p.join(".codex");
    fs::create_dir_all(&codex_dir).unwrap();
    let sentinel_toml = "model = \"gpt-5\"\n# unrelated config preserved\n";
    fs::write(codex_dir.join("config.toml"), sentinel_toml).unwrap();
    let prior_hooks = json!({
        "unrelatedTopLevel": {"flag": true},
        "hooks": {
            "PreToolUse": [{"matcher": "Bash", "hooks": [{"type": "command", "command": "/usr/bin/keep-me"}]}],
            "Stop": [{"hooks": [{"type": "command", "command": "/usr/bin/unrelated-stop"}]}]
        }
    });
    fs::write(
        codex_dir.join("hooks.json"),
        serde_json::to_string_pretty(&prior_hooks).unwrap(),
    )
    .unwrap();

    // Default --binding (<cwd>/.oneiron/kit.txt) and default workspace .codex dir.
    let emit1 = Command::new(COMPANY_CODEX)
        .current_dir(&ws_p)
        .arg("emit")
        .output()
        .unwrap();
    assert!(
        emit1.status.success(),
        "emit failed: {}",
        String::from_utf8_lossy(&emit1.stderr)
    );
    // Second run must be idempotent and preserve unrelated entries.
    let emit2 = Command::new(COMPANY_CODEX)
        .arg("emit")
        .arg("--binding")
        .arg(v.binding_path("P"))
        .output()
        .unwrap();
    assert!(
        emit2.status.success(),
        "second emit failed: {}",
        String::from_utf8_lossy(&emit2.stderr)
    );
    assert_eq!(
        fs::read_to_string(codex_dir.join("config.toml")).unwrap(),
        sentinel_toml
    );

    let hooks_raw = fs::read_to_string(codex_dir.join("hooks.json")).unwrap();
    assert!(!hooks_raw.contains("a.keys/door"));
    assert!(!hooks_raw.contains("ONEIRON_DOOR"));
    assert!(!hooks_raw.contains("ONEIRON_AS"));
    assert!(!hooks_raw.contains("sh -c"));
    assert!(!hooks_raw.contains("bash -c"));

    let hooks: Value = serde_json::from_str(&hooks_raw).unwrap();
    assert_eq!(hooks["unrelatedTopLevel"]["flag"], true);
    assert_eq!(
        hooks["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
        "/usr/bin/keep-me"
    );
    assert_eq!(
        hooks["hooks"]["Stop"][0]["hooks"][0]["command"],
        "/usr/bin/unrelated-stop"
    );
    for event in ["SessionStart", "UserPromptSubmit", "Stop", "SessionEnd"] {
        let cmd = managed_command(&hooks, event);
        assert_eq!(cmd[1], "hook");
        assert_eq!(cmd[2], event);
        assert_eq!(cmd[3], "--binding");
    }

    // Explicit --codex-dir emits into the requested folder.
    let custom = v.root.path().join("custom-codex");
    let emit_custom = Command::new(COMPANY_CODEX)
        .args(["emit", "--binding"])
        .arg(v.binding_path("P"))
        .args(["--codex-dir"])
        .arg(&custom)
        .output()
        .unwrap();
    assert!(emit_custom.status.success());
    assert!(custom.join("hooks.json").is_file());

    // Optional ONEIRON_TABLE + ONEIRON_HARNESS + ONEIRON_MODEL JSON binding validates cleanly.
    let table_binding = write_private_binding(
        &v.root.path().join("table-bind"),
        "binding.json",
        &json!({
            "program": v.program,
            "env": {
                "ONEIRON_DOOR": v.root.path().join("a.seat"),
                "ONEIRON_AS": v.root.path().join("lead-P"),
                "ONEIRON_PLACE": v.field("P", "place"),
                "ONEIRON_ROOM": v.field("P", "room"),
                "ONEIRON_TABLE": v.field("P", "place"),
                "ONEIRON_HARNESS": "codex",
                "ONEIRON_MODEL": "codex-custom-model"
            }
        })
        .to_string(),
    );
    let emit_table = Command::new(COMPANY_CODEX)
        .args(["emit", "--binding"])
        .arg(&table_binding)
        .args(["--codex-dir"])
        .arg(v.root.path().join("table-codex"))
        .output()
        .unwrap();
    assert!(
        emit_table.status.success(),
        "optional ONEIRON_TABLE binding rejected: {}",
        String::from_utf8_lossy(&emit_table.stderr)
    );

    check_negative_validations(v);
    hooks
}

fn check_negative_validations(v: &Vault) {
    let bad_dir = v.root.path().join("bad-bindings");
    let base_env = |door: &Path, key: &Path, place: &str, room: &str| {
        json!({
            "program": v.program,
            "env": {
                "ONEIRON_DOOR": door,
                "ONEIRON_AS": key,
                "ONEIRON_PLACE": place,
                "ONEIRON_ROOM": room
            }
        })
        .to_string()
    };
    let seat_door = v.root.path().join("a.seat");
    let owner_door = v.root.path().join("a.keys/door");
    let lead_p = v.root.path().join("lead-P");
    let place_p = v.field("P", "place");
    let room_p = v.field("P", "room");

    let symlink_owner_door = v.root.path().join("sneaky.seat");
    symlink(&owner_door, &symlink_owner_door).unwrap();
    let plain_file_door = v.root.path().join("not-a-socket.seat");
    fs::write(&plain_file_door, b"not a socket").unwrap();

    // Disguised owner-like socket outside any keys folder: answers -32602 instead of seats refusal.
    let disguised_door = v.root.path().join("disguised.seat");
    let listener = UnixListener::bind(&disguised_door).unwrap();
    let responder = thread::spawn(move || {
        if let Ok((mut stream, _)) = listener.accept() {
            let mut line = String::new();
            let _ = BufReader::new(&stream).read_line(&mut line);
            let _ = writeln!(
                stream,
                r#"{{"jsonrpc":"2.0","id":1,"error":{{"code":-32602,"message":"the line names no row"}}}}"#
            );
        }
    });

    let cases: [(&str, String); 10] = [
        (
            "owner_door.json",
            base_env(&owner_door, &lead_p, &place_p, &room_p),
        ),
        (
            "symlink_door.json",
            base_env(&symlink_owner_door, &lead_p, &place_p, &room_p),
        ),
        (
            "file_door.json",
            base_env(&plain_file_door, &lead_p, &place_p, &room_p),
        ),
        (
            "disguised_owner.json",
            base_env(&disguised_door, &lead_p, &place_p, &room_p),
        ),
        (
            "bad_place.json",
            base_env(&seat_door, &lead_p, "{not-place}", &room_p),
        ),
        (
            "bad_table.json",
            json!({
                "program": v.program,
                "env": {
                    "ONEIRON_DOOR": seat_door,
                    "ONEIRON_AS": lead_p,
                    "ONEIRON_PLACE": place_p,
                    "ONEIRON_ROOM": room_p,
                    "ONEIRON_TABLE": "{\"not\":\"a-place\"}"
                }
            })
            .to_string(),
        ),
        (
            "bad_key.json",
            base_env(&seat_door, &v.root.path().join("ws-P"), &place_p, &room_p),
        ),
        (
            "owner_key.json",
            base_env(&seat_door, &v.root.path().join("a.keys"), &place_p, &room_p),
        ),
        (
            "missing_door.json",
            base_env(&v.root.path().join("no.seat"), &lead_p, &place_p, &room_p),
        ),
        (
            "ssh_kit.json",
            json!({
                "program": v.program,
                "host": "remote-vault",
                "env": {
                    "ONEIRON_DOOR": seat_door,
                    "ONEIRON_AS": lead_p,
                    "ONEIRON_PLACE": place_p,
                    "ONEIRON_ROOM": room_p
                }
            })
            .to_string(),
        ),
    ];
    for (name, body) in cases {
        let path = write_private_binding(&bad_dir, name, &body);
        let out = Command::new(COMPANY_CODEX)
            .args(["emit", "--binding"])
            .arg(&path)
            .output()
            .unwrap();
        assert!(
            !out.status.success(),
            "emit unexpectedly accepted invalid binding {name}"
        );
    }
    responder.join().unwrap();

    // World-readable binding file, symlink binding, and unprotected parent dir must be rejected.
    let loose = write_private_binding(
        &bad_dir,
        "loose.json",
        &base_env(&seat_door, &lead_p, &place_p, &room_p),
    );
    fs::set_permissions(&loose, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(
        !Command::new(COMPANY_CODEX)
            .args(["emit", "--binding"])
            .arg(&loose)
            .output()
            .unwrap()
            .status
            .success(),
        "must reject 0644 binding"
    );

    let symlink_binding = bad_dir.join("link-kit.txt");
    symlink(v.binding_path("P"), &symlink_binding).unwrap();
    assert!(
        !Command::new(COMPANY_CODEX)
            .args(["emit", "--binding"])
            .arg(&symlink_binding)
            .output()
            .unwrap()
            .status
            .success(),
        "must reject symlink binding"
    );

    let open_dir = v.root.path().join("open-dir");
    let open_bind = write_private_binding(
        &open_dir,
        "bind.json",
        &base_env(&seat_door, &lead_p, &place_p, &room_p),
    );
    fs::set_permissions(&open_dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        !Command::new(COMPANY_CODEX)
            .args(["emit", "--binding"])
            .arg(&open_bind)
            .output()
            .unwrap()
            .status
            .success(),
        "must reject binding in 0755 directory"
    );

    // Hook invocation without --binding (attempting config in event JSON) must be rejected.
    let mut child = Command::new(COMPANY_CODEX)
        .args(["hook", "UserPromptSubmit"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            json!({
                "session_id": "no-bind",
                "prompt": "hi",
                "ONEIRON_DOOR": seat_door,
                "ONEIRON_AS": lead_p,
                "ONEIRON_PLACE": place_p,
                "ONEIRON_ROOM": room_p
            })
            .to_string()
            .as_bytes(),
        )
        .unwrap();
    assert!(!child.wait_with_output().unwrap().status.success());
}

fn check_happy_path_and_mcp_identity(v: &Vault, hooks: &Value) {
    let plan_note = v.create_plan(
        "P",
        "amber-quince-plan",
        "The amber-quince-plan requires checking all seven ledgers before shipping.",
    );
    let sid = "codex-session-happy";
    let state_dir = v.root.path().join("ws-P/.oneiron/company-codex-sessions");
    let state_file = state_dir.join(format!("{}.json", hex_encode(sid.as_bytes())));
    let transcript = v.root.path().join("transcripts/happy.jsonl");

    // 1. SessionStart establishes protected 0700 per-session state bound to transcript path without opening a turn.
    let start_out = run_hook_with_hostile_env(
        v,
        &managed_command(hooks, "SessionStart"),
        &json!({
            "session_id": sid,
            "hook_event_name": "SessionStart",
            "source": "startup",
            "transcript_path": transcript
        }),
    );
    assert!(
        start_out.status.success(),
        "SessionStart failed: {}",
        String::from_utf8_lossy(&start_out.stderr)
    );
    assert_eq!(fs::metadata(&state_dir).unwrap().mode() & 0o777, 0o700);
    assert_eq!(fs::metadata(&state_file).unwrap().mode() & 0o777, 0o600);
    assert!(
        v.room_turns("P").is_empty(),
        "SessionStart must not open a turn"
    );

    // 2. Start P's real MCP server at session start (initialize + tools/list before work).
    let mut mcp = McpClient::start_from_kit(v, "P");
    let tools = mcp.request("tools/list", json!({}));
    assert!(
        tools
            .pointer("/result/tools")
            .and_then(Value::as_array)
            .is_some_and(|t| !t.is_empty())
    );
    assert!(
        v.room_turns("P").is_empty(),
        "MCP initialize/tools/list must not open a turn"
    );

    // 3. Turn 1 UserPromptSubmit opens a fresh turn via actual hook start and returns current recall.
    let prompt1 = "audit the amber-quince-plan status";
    let ups_out = run_hook_with_hostile_env(
        v,
        &managed_command(hooks, "UserPromptSubmit"),
        &json!({
            "session_id": sid,
            "hook_event_name": "UserPromptSubmit",
            "prompt": prompt1
        }),
    );
    assert!(
        ups_out.status.success(),
        "UserPromptSubmit failed: {}",
        String::from_utf8_lossy(&ups_out.stderr)
    );
    let ups_json: Value = serde_json::from_slice(&ups_out.stdout).expect("UserPromptSubmit JSON");
    assert_eq!(ups_json["continue"], true);
    let recall = ups_json["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .expect("additionalContext recall");
    assert!(
        recall.contains(&plan_note) && recall.contains("amber-quince-plan"),
        "recall missing plan note {plan_note}: {recall}"
    );

    let turns_open = v.room_turns("P");
    assert_eq!(
        turns_open.len(),
        1,
        "expected 1 open turn after UserPromptSubmit"
    );
    let opened_turn_id = turns_open[0]["turn"].as_str().unwrap().to_string();
    assert_eq!(turns_open[0]["end"], "Incomplete");
    let lead_p = v.field("P", "person");
    assert_eq!(turns_open[0]["row"]["author"], lead_p);

    // 4. Call MCP tools during the open turn: same seat identity and same open session (no 2nd turn).
    let who = mcp.call_tool("people_read", json!({"args": null}));
    let mcp_actor = who["receipt"]["actor"]["id"].as_str().unwrap().to_string();
    assert_eq!(mcp_actor, lead_p);
    let written = mcp.call_tool(
        "notes_create",
        json!({
            "args": {
                "kind": "result",
                "title": "amber-quince audit result",
                "text": "All seven amber-quince ledgers verified with zero discrepancies.",
                "tags": [],
                "about": [],
                "overrides": {
                    "extraction": null,
                    "level": null,
                    "retention": null,
                    "archive_after_days": null
                },
                "source": "Observed",
                "written_from": [],
                "origin": null
            }
        }),
    );
    let result_note = written["output"]["note"].as_str().unwrap().to_string();
    assert_eq!(written["receipt"]["actor"]["id"], mcp_actor);
    assert_eq!(
        v.room_turns("P").len(),
        1,
        "MCP write must join the hook's open turn without opening a duplicate door turn"
    );

    // 5. Stop reads the session-bound transcript and completes that exact opening with MCP write booked.
    let reply1 = "Completed amber-quince-plan audit and recorded the result note.";
    write_codex_rollout(&transcript, sid, &[(prompt1, reply1)]);
    let stop_out = run_hook_with_hostile_env(
        v,
        &managed_command(hooks, "Stop"),
        &json!({
            "session_id": sid,
            "hook_event_name": "Stop",
            "transcript_path": transcript,
            "last_assistant_message": "must-not-use-fallback"
        }),
    );
    assert!(
        stop_out.status.success(),
        "Stop failed: {}",
        String::from_utf8_lossy(&stop_out.stderr)
    );
    let turns_done = v.room_turns("P");
    assert_eq!(
        turns_done.len(),
        1,
        "Stop must complete the exact opening, not post a second turn"
    );
    assert_eq!(turns_done[0]["turn"], opened_turn_id);
    assert_eq!(turns_done[0]["end"], "Complete");
    let full = turn_text(&turns_done[0]);
    assert!(full.contains(reply1), "missing transcript reply: {full}");
    assert!(!full.contains("must-not-use-fallback"));
    assert!(
        full.contains(&format!("wrote: result {result_note}")),
        "completed turn must book MCP write {result_note}: {full}"
    );

    // 6. Multi-turn: Turn 2 in the same session recalls the MCP result note and completes cleanly.
    let prompt2 = "summarize the second amber-quince check";
    let ups2 = run_hook_with_hostile_env(
        v,
        &managed_command(hooks, "UserPromptSubmit"),
        &json!({
            "session_id": sid,
            "hook_event_name": "UserPromptSubmit",
            "prompt": prompt2
        }),
    );
    assert!(ups2.status.success());
    let ups2_json: Value = serde_json::from_slice(&ups2.stdout).unwrap();
    let recall2 = ups2_json["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(
        recall2.contains(&result_note),
        "second turn recall must include Turn 1 MCP result {result_note}: {recall2}"
    );
    let reply2 = "Second amber-quince check passed cleanly.";
    write_codex_rollout(&transcript, sid, &[(prompt1, reply1), (prompt2, reply2)]);
    let stop2 = run_hook_with_hostile_env(
        v,
        &managed_command(hooks, "Stop"),
        &json!({
            "session_id": sid,
            "hook_event_name": "Stop",
            "transcript_path": transcript
        }),
    );
    assert!(stop2.status.success());
    let turns_two = v.room_turns("P");
    assert_eq!(turns_two.len(), 2);
    assert_eq!(turns_two[0]["end"], "Complete");
    assert_eq!(turns_two[1]["end"], "Complete");
    assert!(turn_text(&turns_two[1]).contains(reply2));
    let msg_count_t2 = turns_two[1]["messages"].as_array().unwrap().len();

    // 7. Turn 3 with a path-swapped transcript (different file even with same session_id) is rejected.
    let prompt3 = "third check with swapped path";
    assert!(
        run_hook_with_hostile_env(
            v,
            &managed_command(hooks, "UserPromptSubmit"),
            &json!({
                "session_id": sid,
                "hook_event_name": "UserPromptSubmit",
                "prompt": prompt3
            }),
        )
        .status
        .success()
    );
    let swapped = v.root.path().join("transcripts/swapped-same-sid.jsonl");
    write_codex_rollout(
        &swapped,
        sid,
        &[
            (prompt1, reply1),
            (prompt2, reply2),
            (prompt3, "SWAPPED-FILE-REPLY"),
        ],
    );
    let stop3 = run_hook_with_hostile_env(
        v,
        &managed_command(hooks, "Stop"),
        &json!({
            "session_id": sid,
            "hook_event_name": "Stop",
            "transcript_path": swapped
        }),
    );
    assert!(stop3.status.success());
    let turns_three = v.room_turns("P");
    assert_eq!(turns_three.len(), 3);
    assert_eq!(turns_three[2]["end"], "Incomplete");
    assert!(!turn_text(&turns_three[2]).contains("SWAPPED-FILE-REPLY"));
    assert_eq!(
        turns_three[1]["messages"].as_array().unwrap().len(),
        msg_count_t2
    );

    // 8. SessionEnd releases session state and never double-closes already closed turns.
    let end_out = run_hook_with_hostile_env(
        v,
        &managed_command(hooks, "SessionEnd"),
        &json!({"session_id": sid, "hook_event_name": "SessionEnd"}),
    );
    assert!(end_out.status.success());
    assert!(!state_file.exists(), "SessionEnd must forget session state");
    let turns_after_end = v.room_turns("P");
    assert_eq!(turns_after_end.len(), 3);
    assert_eq!(turns_after_end[0]["end"], "Complete");
    assert_eq!(turns_after_end[1]["end"], "Complete");
    assert_eq!(turns_after_end[2]["end"], "Incomplete");

    // Repeating SessionEnd after release is a clean no-op.
    let end_again = run_hook_with_hostile_env(
        v,
        &managed_command(hooks, "SessionEnd"),
        &json!({"session_id": sid, "hook_event_name": "SessionEnd"}),
    );
    assert!(end_again.status.success());
    assert_eq!(v.room_turns("P").len(), 3);
}

fn check_foreign_missing_malformed_and_open_end(v: &Vault, hooks: &Value) {
    // A. Foreign transcript must be rejected and closed as explicit Incomplete without foreign text.
    let sid_foreign = "codex-session-foreign-test";
    assert!(
        run_hook_with_hostile_env(
            v,
            &managed_command(hooks, "SessionStart"),
            &json!({"session_id": sid_foreign, "hook_event_name": "SessionStart"})
        )
        .status
        .success()
    );
    let prompt_a = "verify foreign transcript rejection";
    assert!(
        run_hook_with_hostile_env(
            v,
            &managed_command(hooks, "UserPromptSubmit"),
            &json!({"session_id": sid_foreign, "hook_event_name": "UserPromptSubmit", "prompt": prompt_a})
        )
        .status
        .success()
    );
    let foreign_log = v.root.path().join("transcripts/foreign.jsonl");
    write_codex_rollout(
        &foreign_log,
        "other-foreign-session-999",
        &[(prompt_a, "FOREIGN-LEAK-DO-NOT-TRUST")],
    );
    let stop_foreign = run_hook_with_hostile_env(
        v,
        &managed_command(hooks, "Stop"),
        &json!({
            "session_id": sid_foreign,
            "hook_event_name": "Stop",
            "transcript_path": foreign_log,
            "last_assistant_message": "FAKE-FALLBACK-TEXT"
        }),
    );
    assert!(stop_foreign.status.success());
    let stderr_foreign = String::from_utf8_lossy(&stop_foreign.stderr);
    assert!(
        stderr_foreign.contains("rejected foreign transcript")
            && stderr_foreign.contains("hook.transcript_unread"),
        "expected foreign rejection diagnostic, got: {stderr_foreign}"
    );
    let turns = v.room_turns("P");
    let t_foreign = turns.last().unwrap();
    assert_eq!(
        t_foreign["end"], "Incomplete",
        "foreign transcript must never close Complete"
    );
    let text_foreign = turn_text(t_foreign);
    assert!(!text_foreign.contains("FOREIGN-LEAK-DO-NOT-TRUST"));
    assert!(!text_foreign.contains("FAKE-FALLBACK-TEXT"));
    assert!(text_foreign.contains("the end of this turn is not kept:"));
    assert!(
        run_hook_with_hostile_env(
            v,
            &managed_command(hooks, "SessionEnd"),
            &json!({"session_id": sid_foreign, "hook_event_name": "SessionEnd"})
        )
        .status
        .success()
    );
    assert_eq!(
        v.room_turns("P").len(),
        turns.len(),
        "SessionEnd after Incomplete Stop must not double-close"
    );

    // B. Missing transcript and malformed transcript must both close explicit Incomplete (never fake Complete).
    let sid_unreadable = "codex-session-unreadable";
    assert!(
        run_hook_with_hostile_env(
            v,
            &managed_command(hooks, "SessionStart"),
            &json!({"session_id": sid_unreadable, "hook_event_name": "SessionStart"})
        )
        .status
        .success()
    );
    assert!(
        run_hook_with_hostile_env(
            v,
            &managed_command(hooks, "UserPromptSubmit"),
            &json!({"session_id": sid_unreadable, "hook_event_name": "UserPromptSubmit", "prompt": "turn with missing transcript"})
        )
        .status
        .success()
    );
    let stop_missing = run_hook_with_hostile_env(
        v,
        &managed_command(hooks, "Stop"),
        &json!({
            "session_id": sid_unreadable,
            "hook_event_name": "Stop",
            "transcript_path": v.root.path().join("transcripts/does-not-exist.jsonl"),
            "last_assistant_message": "NEVER-FAKE-COMPLETE"
        }),
    );
    assert!(stop_missing.status.success());
    let t_missing = v.room_turns("P").pop().unwrap();
    assert_eq!(t_missing["end"], "Incomplete");
    assert!(!turn_text(&t_missing).contains("NEVER-FAKE-COMPLETE"));
    assert!(turn_text(&t_missing).contains("the end of this turn is not kept:"));

    // Next turn in same session has malformed JSONL transcript.
    let ups_bad = run_hook_with_hostile_env(
        v,
        &managed_command(hooks, "UserPromptSubmit"),
        &json!({"session_id": sid_unreadable, "hook_event_name": "UserPromptSubmit", "prompt": "turn with malformed transcript"}),
    );
    assert!(ups_bad.status.success());
    let bad_log = v.root.path().join("transcripts/malformed.jsonl");
    fs::write(
        &bad_log,
        format!(
            "{}\n{{\"broken\": \n",
            json!({"type": "session_meta", "payload": {"id": sid_unreadable}})
        ),
    )
    .unwrap();
    let stop_bad = run_hook_with_hostile_env(
        v,
        &managed_command(hooks, "Stop"),
        &json!({
            "session_id": sid_unreadable,
            "hook_event_name": "Stop",
            "transcript_path": bad_log,
            "last_assistant_message": "NEVER-FAKE-COMPLETE-2"
        }),
    );
    assert!(stop_bad.status.success());
    let t_bad = v.room_turns("P").pop().unwrap();
    assert_eq!(t_bad["end"], "Incomplete");
    assert!(!turn_text(&t_bad).contains("NEVER-FAKE-COMPLETE-2"));
    assert!(
        run_hook_with_hostile_env(
            v,
            &managed_command(hooks, "SessionEnd"),
            &json!({"session_id": sid_unreadable, "hook_event_name": "SessionEnd"})
        )
        .status
        .success()
    );

    // C. SessionEnd while a turn is still open closes it explicitly as Incomplete and forgets session.
    let sid_open = "codex-session-unstopped";
    let state_file_open = v
        .root
        .path()
        .join("ws-P/.oneiron/company-codex-sessions")
        .join(format!("{}.json", hex_encode(sid_open.as_bytes())));
    assert!(
        run_hook_with_hostile_env(
            v,
            &managed_command(hooks, "SessionStart"),
            &json!({"session_id": sid_open, "hook_event_name": "SessionStart"})
        )
        .status
        .success()
    );
    assert!(
        run_hook_with_hostile_env(
            v,
            &managed_command(hooks, "UserPromptSubmit"),
            &json!({"session_id": sid_open, "hook_event_name": "UserPromptSubmit", "prompt": "abandoned turn before stop"})
        )
        .status
        .success()
    );
    let count_before_end = v.room_turns("P").len();
    let end_open = run_hook_with_hostile_env(
        v,
        &managed_command(hooks, "SessionEnd"),
        &json!({"session_id": sid_open, "hook_event_name": "SessionEnd"}),
    );
    assert!(end_open.status.success());
    assert!(!state_file_open.exists(), "SessionEnd must forget session");
    let turns_after = v.room_turns("P");
    assert_eq!(turns_after.len(), count_before_end);
    let t_open = turns_after.last().unwrap();
    assert_eq!(t_open["end"], "Incomplete");
    assert!(turn_text(t_open).contains("the end of this turn is not kept:"));

    // Repeating SessionEnd or Stop after forgetting must not add or alter any turn.
    assert!(
        run_hook_with_hostile_env(
            v,
            &managed_command(hooks, "SessionEnd"),
            &json!({"session_id": sid_open, "hook_event_name": "SessionEnd"})
        )
        .status
        .success()
    );
    assert!(
        run_hook_with_hostile_env(
            v,
            &managed_command(hooks, "Stop"),
            &json!({"session_id": sid_open, "hook_event_name": "Stop"})
        )
        .status
        .success()
    );
    assert_eq!(v.room_turns("P").len(), count_before_end);
}

#[test]
fn company_codex_hooks() {
    let vault = Vault::new();
    assert_ne!(vault.field("P", "place"), vault.field("Q", "place"));
    let q_before = vault.room_turns("Q");

    let hooks = check_emit_and_validation(&vault);
    check_happy_path_and_mcp_identity(&vault, &hooks);
    check_foreign_missing_malformed_and_open_end(&vault, &hooks);

    // Company Q must remain completely untouched despite hostile env & event JSON overrides.
    assert_eq!(vault.room_turns("Q"), q_before);
    // Existing printed wrapper script remains intact.
    assert!(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tools/m2/attach.sh")
            .is_file()
    );
}

// ---- Regressions (row company-codex-fix-hooks): seat variables on one `export` line each or after
// an earlier `export` line, an uppercase hex ONEIRON_ROOM, and a bare `--binding kit.txt`. One
// vault holds the three checks, as one holds the checks above: the file runs two vaults at most.

/// Company P's seat variables as a kit's `export` line writes them (`NAME='value'`): the four the
/// hooks need, then the seat program, so that no default program is assumed.
fn seat_assignments(v: &Vault) -> Vec<String> {
    let path = |name: &str| v.root.path().join(name).to_str().unwrap().to_string();
    [
        ("ONEIRON_DOOR", path("a.seat")),
        ("ONEIRON_AS", path("lead-P")),
        ("ONEIRON_PLACE", v.field("P", "place")),
        ("ONEIRON_ROOM", v.field("P", "room")),
        ("ONEIRON_PROGRAM", v.program.to_str().unwrap().to_string()),
    ]
    .into_iter()
    .map(|(name, value)| {
        assert!(
            !value.contains('\''),
            "{name} holds a single quote: {value}"
        );
        format!("{name}='{value}'")
    })
    .collect()
}

/// `company_codex emit` of `binding` into `codex_dir` succeeds and every managed hook it writes
/// names the binding by its canonical path; the hooks.json it wrote.
fn emit_ok(binding: &Path, codex_dir: &Path) -> Value {
    let out = Command::new(COMPANY_CODEX)
        .args(["emit", "--binding"])
        .arg(binding)
        .arg("--codex-dir")
        .arg(codex_dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "emit --binding {} failed: {}",
        binding.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    let hooks: Value =
        serde_json::from_str(&fs::read_to_string(codex_dir.join("hooks.json")).unwrap()).unwrap();
    let canonical = fs::canonicalize(binding).unwrap();
    for event in ["SessionStart", "UserPromptSubmit", "Stop", "SessionEnd"] {
        assert_eq!(
            managed_command(&hooks, event)[4],
            canonical.to_str().unwrap()
        );
    }
    hooks
}

/// The session state `company_codex` keeps for `sid` beside the binding in `binding_dir`, if any.
fn session_state(binding_dir: &Path, sid: &str) -> Option<Value> {
    let file = binding_dir
        .join("company-codex-sessions")
        .join(format!("{}.json", hex_encode(sid.as_bytes())));
    let text = fs::read_to_string(file).ok()?;
    Some(serde_json::from_str(&text).unwrap())
}

/// One emitted hook, run with hostile overrides around it, must succeed.
fn hook_ok(v: &Vault, hooks: &Value, event: &str, payload: &Value) {
    let out = run_hook_with_hostile_env(v, &managed_command(hooks, event), payload);
    assert!(
        out.status.success(),
        "{event} failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// `company_codex <args>` run in `dir` with `input` on its standard input.
fn company_codex_in(dir: &Path, args: &[&str], input: &str) -> Output {
    let mut child = Command::new(COMPANY_CODEX)
        .current_dir(dir)
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // A refused binding ends the command before it reads its input: a closed pipe is no failure.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

/// Seat variables one `export` line each, or after an earlier `export` line (with or without an
/// mcpServers line), bind every hook to P's seat; the refusals stay, whatever line they are on.
fn check_every_export_line(v: &Vault) {
    let room = v.field("P", "room");
    let lead = v.field("P", "person");
    let before = v.room_turns("P").len();
    let vars = seat_assignments(v);
    let one_a_line: String = vars.iter().map(|a| format!("export {a}\n")).collect();
    let all_on_one = format!("export {}\n", vars.join(" "));
    let mcp_line = json!({"mcpServers": {"oneiron": {"command": v.program, "args": ["mcp"]}}});
    let kit_prose = "the hooks' four variables:\n";
    let builder = "export M2_TABLE_EXPORT=/srv/table-export\n";

    // Still refused, whichever line the seat variables are on (each ends before any hook).
    let ssh = json!({"mcpServers": {"oneiron": {"command": "ssh", "args": ["vault-host", "mcp"]}}});
    let without_as: String = one_a_line
        .lines()
        .filter(|line| !line.starts_with("export ONEIRON_AS="))
        .map(|line| format!("{line}\n"))
        .collect();
    let q_room = v.field("Q", "room");
    let bad = [
        (
            "ssh-mcp",
            format!("{kit_prose}{ssh}\n{one_a_line}"),
            "remote SSH mcpServers entry",
        ),
        (
            "shell-meta",
            format!("{one_a_line}export ONEIRON_TABLE=$(id)\n"),
            "shell metacharacter",
        ),
        (
            "malformed",
            format!("{one_a_line}export ONEIRON_TABLE\n"),
            "invalid binding assignment",
        ),
        (
            "unknown",
            format!("{one_a_line}export ONEIRON_EVIL=1\n"),
            "unexpected variable 'ONEIRON_EVIL'",
        ),
        (
            "conflict",
            format!("{one_a_line}export ONEIRON_ROOM={q_room}\n"),
            "conflicting values for ONEIRON_ROOM",
        ),
        (
            "stranger-on-seat-line",
            format!("{one_a_line}export M2_TABLE_EXPORT=/srv/x ONEIRON_HARNESS=codex\n"),
            "unexpected variable 'M2_TABLE_EXPORT'",
        ),
        ("missing-as", without_as, "binding is missing ONEIRON_AS"),
    ];
    for (name, text, why) in bad {
        let binding = write_private_binding(
            &v.root.path().join("bad-exports"),
            &format!("{name}.txt"),
            &text,
        );
        let out = Command::new(COMPANY_CODEX)
            .args(["emit", "--binding"])
            .arg(&binding)
            .arg("--codex-dir")
            .arg(v.root.path().join("bad-exports-codex"))
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "emit accepted the {name} binding");
        assert!(
            stderr.contains(why),
            "the {name} binding was refused for another reason: {stderr}"
        );
    }

    // Each of these binds every hook to P's seat.
    let good = [
        ("export-a-line", one_a_line.clone()),
        (
            "earlier-export",
            format!("export ONEIRON_HARNESS=codex\n{all_on_one}"),
        ),
        (
            "earlier-export-kit",
            format!("{kit_prose}export ONEIRON_HARNESS=codex\n{all_on_one}hook line 1:\n{builder}"),
        ),
        (
            "earlier-export-mcp",
            format!("export ONEIRON_HARNESS=codex\n{mcp_line}\n{all_on_one}"),
        ),
    ];
    for (round, (name, text)) in good.iter().enumerate() {
        let dir = v.root.path().join(name);
        let binding = write_private_binding(&dir, "kit.txt", text);
        let hooks = emit_ok(&binding, &v.root.path().join(format!("{name}-codex")));
        let sid = format!("codex-session-{name}");
        let event = |kind: &str| json!({"session_id": sid, "hook_event_name": kind});
        hook_ok(v, &hooks, "SessionStart", &event("SessionStart"));
        let state = session_state(&dir, &sid).expect("SessionStart keeps the session state");
        assert_eq!(
            state["room"], room,
            "{name}: the ONEIRON_ROOM of a later line was dropped"
        );
        let mut submit = event("UserPromptSubmit");
        submit["prompt"] = json!(format!("check the {name} binding"));
        hook_ok(v, &hooks, "UserPromptSubmit", &submit);
        hook_ok(v, &hooks, "SessionEnd", &event("SessionEnd"));
        assert!(
            session_state(&dir, &sid).is_none(),
            "{name}: SessionEnd must release the session"
        );
        let turns = v.room_turns("P");
        assert_eq!(
            turns.len(),
            before + round + 1,
            "{name}: one turn in P's room for each binding"
        );
        let turn = turns.last().unwrap();
        assert_eq!(turn["row"]["author"], lead);
        assert_eq!(turn["end"], "Incomplete");
        assert!(turn_text(turn).contains("the end of this turn is not kept:"));
    }
    assert_eq!(v.room_turns("P").len(), before + good.len());
}

/// An uppercase hex ONEIRON_ROOM: Stop completes the turn and SessionEnd closes the next one,
/// each confirmed on the canonical lowercase room `oneiron hook end` names; no open turn is left.
fn check_uppercase_room(v: &Vault) {
    let room = v.field("P", "room");
    let upper = room.to_uppercase();
    assert_ne!(upper, room, "the room id holds no hex letter to uppercase");
    let before = v.room_turns("P").len();
    let dir = v.root.path().join("upper-room");
    let binding = write_private_binding(
        &dir,
        "binding.json",
        &json!({
            "program": v.program,
            "env": {
                "ONEIRON_DOOR": v.root.path().join("a.seat"),
                "ONEIRON_AS": v.root.path().join("lead-P"),
                "ONEIRON_PLACE": v.field("P", "place"),
                "ONEIRON_ROOM": upper
            }
        })
        .to_string(),
    );
    let hooks = emit_ok(&binding, &v.root.path().join("upper-room-codex"));
    let sid = "codex-session-upper-room";
    let event = |kind: &str| json!({"session_id": sid, "hook_event_name": kind});
    let transcript = v.root.path().join("transcripts/upper-room.jsonl");
    let mut start = event("SessionStart");
    start["transcript_path"] = json!(transcript);
    hook_ok(v, &hooks, "SessionStart", &start);

    // Turn 1: Stop completes it, confirmed on the lowercase room `oneiron hook end` names.
    let prompt = "audit the copper-heron ledger";
    let mut submit = event("UserPromptSubmit");
    submit["prompt"] = json!(prompt);
    hook_ok(v, &hooks, "UserPromptSubmit", &submit);
    let opened = v.room_turns("P");
    assert_eq!(opened.len(), before + 1);
    let reply = "Copper-heron ledger audited: every row accounted for.";
    write_codex_rollout(&transcript, sid, &[(prompt, reply)]);
    let mut stop = event("Stop");
    stop["transcript_path"] = json!(transcript);
    hook_ok(v, &hooks, "Stop", &stop);
    let completed = v.room_turns("P");
    assert_eq!(completed.len(), before + 1);
    assert_eq!(completed[before]["turn"], opened[before]["turn"]);
    assert_eq!(completed[before]["end"], "Complete");
    assert!(turn_text(&completed[before]).contains(reply));
    let state = session_state(&dir, sid).expect("the session state outlives Stop");
    assert_eq!(
        state["room"], room,
        "the state must hold the canonical lowercase room"
    );
    assert!(
        state["open_turn"].is_null(),
        "Stop must clear the open turn: {state}"
    );

    // Turn 2, left open: SessionEnd closes it Incomplete, and a second SessionEnd closes nothing.
    submit["prompt"] = json!("start the copper-heron recount");
    hook_ok(v, &hooks, "UserPromptSubmit", &submit);
    assert_eq!(v.room_turns("P").len(), before + 2);
    hook_ok(v, &hooks, "SessionEnd", &event("SessionEnd"));
    assert!(
        session_state(&dir, sid).is_none(),
        "SessionEnd must release the session"
    );
    let ended = v.room_turns("P");
    assert_eq!(ended.len(), before + 2);
    assert_eq!(ended[before]["end"], "Complete");
    assert_eq!(ended[before + 1]["end"], "Incomplete");
    assert!(turn_text(&ended[before + 1]).contains("the end of this turn is not kept:"));
    hook_ok(v, &hooks, "SessionEnd", &event("SessionEnd"));
    assert_eq!(v.room_turns("P"), ended);
}

/// A bare `--binding kit.txt` run in its 0700 binding folder: emit and SessionStart name the
/// binding by its canonical path; in a 0755 folder, or with kit.txt a symlink, both are refused.
fn check_bare_relative_binding(v: &Vault) {
    let kit = fs::read_to_string(v.binding_path("P")).unwrap();
    let sid = "codex-session-bare-binding";
    let start = json!({"session_id": sid, "hook_event_name": "SessionStart"}).to_string();
    let end = json!({"session_id": sid, "hook_event_name": "SessionEnd"}).to_string();
    let emit_args = ["emit", "--binding", "kit.txt"];
    let start_args = ["hook", "SessionStart", "--binding", "kit.txt"];

    // In a 0700 binding folder holding a 0600 kit.txt, both name the binding by its canonical path.
    let home = v.root.path().join("bare-ws/.oneiron");
    write_private_binding(&home, "kit.txt", &kit);
    let canonical_home = fs::canonicalize(&home).unwrap();
    let canonical = canonical_home.join("kit.txt");
    let emitted = company_codex_in(&home, &emit_args, "");
    assert!(
        emitted.status.success(),
        "emit --binding kit.txt failed: {}",
        String::from_utf8_lossy(&emitted.stderr)
    );
    let hooks_file = v.root.path().join("bare-ws/.codex/hooks.json");
    let hooks: Value = serde_json::from_str(&fs::read_to_string(hooks_file).unwrap()).unwrap();
    for event in ["SessionStart", "UserPromptSubmit", "Stop", "SessionEnd"] {
        assert_eq!(
            managed_command(&hooks, event)[4],
            canonical.to_str().unwrap()
        );
    }
    let started = company_codex_in(&home, &start_args, &start);
    assert!(
        started.status.success(),
        "hook SessionStart --binding kit.txt failed: {}",
        String::from_utf8_lossy(&started.stderr)
    );
    assert!(
        session_state(&canonical_home, sid).is_some(),
        "no state beside the canonical binding"
    );
    let ended = company_codex_in(&home, &["hook", "SessionEnd", "--binding", "kit.txt"], &end);
    assert!(ended.status.success());
    assert!(session_state(&canonical_home, sid).is_none());

    // In a 0755 folder, or with kit.txt a symlink, a bare --binding kit.txt is refused cleanly.
    let open = v.root.path().join("bare-open");
    write_private_binding(&open, "kit.txt", &kit);
    fs::set_permissions(&open, fs::Permissions::from_mode(0o755)).unwrap();
    let linked = v.root.path().join("bare-link");
    fs::create_dir(&linked).unwrap();
    fs::set_permissions(&linked, fs::Permissions::from_mode(0o700)).unwrap();
    symlink(home.join("kit.txt"), linked.join("kit.txt")).unwrap();
    for (dir, why) in [
        (&open, "must be mode 0700"),
        (&linked, "must be a regular file (not a symlink)"),
    ] {
        for args in [&emit_args[..], &start_args[..]] {
            let out = company_codex_in(dir, args, &start);
            let stderr = String::from_utf8_lossy(&out.stderr);
            assert_eq!(
                out.status.code(),
                Some(1),
                "{args:?} in {}: {stderr}",
                dir.display()
            );
            assert!(
                stderr.starts_with("company_codex: ") && stderr.contains(why),
                "{args:?} in {} was not refused as it should be: {stderr}",
                dir.display()
            );
        }
        assert!(
            !dir.join(".codex").exists(),
            "a refused binding emits no hooks"
        );
    }
}

#[test]
fn company_codex_export_lines_uppercase_room_and_bare_binding() {
    let vault = Vault::new();
    check_bare_relative_binding(&vault);
    check_every_export_line(&vault);
    check_uppercase_room(&vault);
}
