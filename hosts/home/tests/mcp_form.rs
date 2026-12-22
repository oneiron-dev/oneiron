//! One-form elicitation for missing audited facts in MCP 2026-07-28 (row
//! `mcp-one-form-for-missing-facts`): real private vaults, real doors behind a counting Unix proxy,
//! separate proved seats, and real `oneiron --as ... mcp --full` stdio subprocesses.

use core_gate::core_body::part_b::people;
use core_pack_api::decls::grant::{Holder, Reach, powers, roles};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::RowKey;
use host_home as _;
use host_node::door::{self, OwnKey};
use host_node::hook;
use pack_tasks::forms::CreateArgs;
use proofs_host::{Build, Machine, Vault};
use serde_json::{Map, Value, json};
use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const REVISION: &str = "2026-07-28";
const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const CLIENT_KEY: &str = "io.modelcontextprotocol/clientInfo";
const LEGACY_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const CHECKIN_DECISION_VERBS: [&str; 7] = [
    "checkin.answer",
    "checkin.withdraw",
    "checkin.object",
    "checkin.handover",
    "checkin.let_go",
    "checkin.give_more_time",
    "checkin.write_mode_row",
];

fn build() -> Build {
    Build::default()
        .with_pack(
            pack_context_board::declaration(),
            pack_context_board::body(),
        )
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
}

struct SeatSpec {
    folder: PathBuf,
    person: String,
}

fn enrol_seat(
    v: &mut Vault,
    folder: &Path,
    label: &'static str,
    member_place: Option<Place>,
    vault_read: bool,
    bootstrap_place: Place,
) -> SeatSpec {
    let invite = people::InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = v.owner(people::INVITE, &invite, bootstrap_place);
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    proofs_host::done(
        v.owner_answer(people::ACCEPT, &accept, bootstrap_place),
        &people::ACCEPT,
    );
    if let Some(at) = member_place {
        v.give(
            Holder::person(invited.person),
            Some(roles::MEMBER),
            &[],
            Reach::At(at),
        );
    }
    if vault_read {
        v.give(
            Holder::person(invited.person),
            None,
            &[powers::READ],
            Reach::Vault,
        );
    }
    let vault = v.host().gate().open_report().unwrap().vault;
    let args = OwnKey::make(folder)
        .unwrap()
        .enrol_args(vault, invited.person);
    let answer = v.owner_answer(people::ENROL_KEY, &args, bootstrap_place);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
    SeatSpec {
        folder: folder.to_path_buf(),
        person: serde_json::to_value(invited.person)
            .unwrap()
            .as_str()
            .unwrap()
            .to_string(),
    }
}

/// Proxies one door Unix socket while counting `tasks.create` dispatches and recording any
/// Check-in decision verbs sent through the MCP pipe.
struct CountingProxy {
    path: PathBuf,
    tasks_create_dispatches: Arc<AtomicUsize>,
    checkin_decisions: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    _dir: tempfile::TempDir,
}

impl CountingProxy {
    fn start(real_door: PathBuf) -> CountingProxy {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("proxy-door");
        let listener = UnixListener::bind(&path).unwrap();
        let tasks_create_dispatches = Arc::new(AtomicUsize::new(0));
        let checkin_decisions = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let count_ref = tasks_create_dispatches.clone();
        let checkin_ref = checkin_decisions.clone();
        let stop_ref = stop.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                if stop_ref.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut client) = stream else { break };
                let real = real_door.clone();
                let count = count_ref.clone();
                let checkin = checkin_ref.clone();
                thread::spawn(move || {
                    let Ok(mut backend) = UnixStream::connect(&real) else {
                        return;
                    };
                    let mut client_reader = BufReader::new(client.try_clone().unwrap());
                    let mut backend_reader = BufReader::new(backend.try_clone().unwrap());
                    let mut line = String::new();
                    loop {
                        line.clear();
                        match client_reader.read_line(&mut line) {
                            Ok(0) | Err(_) => break,
                            Ok(_) => {}
                        }
                        if let Ok(req) = serde_json::from_str::<Value>(&line)
                            && req.get("method").and_then(Value::as_str) == Some("call")
                            && let Some(verb) = req
                                .get("params")
                                .and_then(|p| p.get("verb"))
                                .and_then(Value::as_str)
                        {
                            if verb == "tasks.create" {
                                count.fetch_add(1, Ordering::SeqCst);
                            }
                            if CHECKIN_DECISION_VERBS.contains(&verb) {
                                checkin.lock().unwrap().push(verb.to_string());
                            }
                        }
                        if backend.write_all(line.as_bytes()).is_err() || backend.flush().is_err() {
                            break;
                        }
                        let mut reply = String::new();
                        match backend_reader.read_line(&mut reply) {
                            Ok(0) | Err(_) => break,
                            Ok(_) => {}
                        }
                        if client.write_all(reply.as_bytes()).is_err() || client.flush().is_err() {
                            break;
                        }
                    }
                });
            }
        });
        CountingProxy {
            path,
            tasks_create_dispatches,
            checkin_decisions,
            stop,
            _dir: dir,
        }
    }

    fn dispatches(&self) -> usize {
        self.tasks_create_dispatches.load(Ordering::SeqCst)
    }

    fn checkin_calls(&self) -> Vec<String> {
        self.checkin_decisions.lock().unwrap().clone()
    }
}

impl Drop for CountingProxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.path);
    }
}

struct Harness {
    real_door: PathBuf,
    proxy: CountingProxy,
    host: Child,
    place_a: Place,
    place_b: Place,
    seat_a: SeatSpec,
    seat_b: SeatSpec,
    _machine: Machine,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = door::ask(&self.real_door, "stop", &json!({}));
        let start = Instant::now();
        while self.host.try_wait().ok().flatten().is_none() {
            if start.elapsed() >= Duration::from_secs(10) {
                let _ = self.host.kill();
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = self.host.wait();
    }
}

impl Harness {
    fn owner_call(&self, place: Place, verb: &str, args: Value) -> Value {
        let params = json!({"verb": verb, "place": place, "args": args});
        let reply = door::ask(&self.real_door, "call", &params).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{reply}");
        reply["result"]["output"].clone()
    }

    fn owner_call_confirmed(&self, place: Place, verb: &str, args: Value) -> Value {
        let params =
            json!({"verb": verb, "place": place, "args": args, "call": door::fresh_name()});
        let mut reply = door::ask(&self.real_door, "call", &params).unwrap();
        if reply["result"]["answer"] == "held" {
            let asks = self.open_asks(place);
            let ask = asks.last().expect("open checkin ask for owner");
            self.owner_call(
                place,
                "checkin.answer",
                json!({
                    "ask": ask["ask"],
                    "effect": ask["effect"],
                    "reply": "ApproveOnce",
                    "proof": "ConfirmByHand",
                }),
            );
            let started = Instant::now();
            while reply["result"]["answer"] == "held" {
                assert!(
                    started.elapsed() < Duration::from_secs(30),
                    "{verb}: {reply}"
                );
                thread::sleep(Duration::from_millis(20));
                reply = door::ask(&self.real_door, "call", &params).unwrap();
            }
        }
        assert_eq!(reply["result"]["answer"], "done", "{reply}");
        reply["result"]["output"].clone()
    }

    fn seat_call(&self, seat: &SeatSpec, place: Place, verb: &str, args: Value) -> Value {
        let key = OwnKey::open(&seat.folder).unwrap();
        let params = json!({"verb": verb, "place": place, "args": args}).to_string();
        let (reply, _) = door::call_as(&self.real_door, &key, &params).unwrap();
        reply
    }

    fn list_tasks(&self, place: Place) -> Vec<Value> {
        let output = self.owner_call(
            place,
            "tasks.list",
            json!({"asked": null, "origin": null, "role": null, "live_only": false, "count": 50}),
        );
        output["tasks"].as_array().unwrap().clone()
    }

    fn open_asks(&self, place: Place) -> Vec<Value> {
        let output = self.owner_call(place, "checkin.open_asks", Value::Null);
        output.as_array().unwrap().clone()
    }

    fn mcp(&self, seat: &SeatSpec, budget: usize, home: &Path) -> Mcp {
        Mcp::start(&self.proxy.path, &seat.folder, budget, home)
    }
}

fn with_harness(reversible_no_ask: bool, test: impl FnOnce(&Harness)) {
    let mut v = Vault::open(build());
    v.install(&pack_context_board::declaration());
    v.install(&pack_tasks::declaration());
    if reversible_no_ask {
        v.never_ask_for_reversible_work();
    }
    let place_a: Place = serde_json::from_str(&door::new_world_place()).unwrap();
    let place_b: Place = serde_json::from_str(&door::new_world_place()).unwrap();
    let folder_a = v.machine.folder().join("seat-a");
    let folder_b = v.machine.folder().join("seat-b");
    let seat_a = if reversible_no_ask {
        enrol_seat(&mut v, &folder_a, "Planner", Some(place_a), true, place_a)
    } else {
        let s = enrol_seat(&mut v, &folder_a, "Planner", None, true, place_a);
        let person: core_pack_api::base::fingerprint::Id =
            serde_json::from_value(json!(s.person)).unwrap();
        v.give(
            Holder::person(person),
            None,
            &[core_pack_api::base::register::Name::new("tasks.create")],
            Reach::At(place_a),
        );
        // The Owner's row makes this seat's work ask: a person with no role is not asked by default.
        v.always_ask_for_reversible_work_of(person);
        s
    };
    let seat_b = enrol_seat(&mut v, &folder_b, "Checker", Some(place_b), false, place_b);
    v.close();
    let machine = v.machine;
    let socket = door::door_in(&machine.keys());
    let log_path = machine.folder().join("door.stderr");
    let log_file = File::create(&log_path).unwrap();
    let mut host = Command::new(env!("CARGO_BIN_EXE_oneiron"))
        .env_clear()
        .env("HOME", machine.folder())
        .arg("run")
        .arg(machine.data())
        .arg(machine.keys())
        .args(["--code-fence", "none"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::from(log_file))
        .spawn()
        .unwrap();
    let start = Instant::now();
    while UnixStream::connect(&socket).is_err() {
        let exited = host.try_wait().unwrap();
        assert!(
            exited.is_none() && start.elapsed() < Duration::from_secs(20),
            "host exited or timed out before door answered ({exited:?}): {}",
            std::fs::read_to_string(&log_path).unwrap_or_default()
        );
        thread::sleep(Duration::from_millis(20));
    }
    let proxy = CountingProxy::start(socket.clone());
    let harness = Harness {
        real_door: socket,
        proxy,
        host,
        place_a,
        place_b,
        seat_a,
        seat_b,
        _machine: machine,
    };
    test(&harness);
}

struct Mcp {
    child: Child,
    out: BufReader<ChildStdout>,
}

impl Drop for Mcp {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

impl Mcp {
    fn start(door: &Path, seat: &Path, budget: usize, home: &Path) -> Mcp {
        let mut command = Command::new(env!("CARGO_BIN_EXE_oneiron"));
        command
            .arg("--as")
            .arg(seat)
            .args(["mcp", "--full", "--door"])
            .arg(door)
            .args(["--reply-budget", &budget.to_string()]);
        for var in [
            hook::AS_VAR,
            hook::PLACE_VAR,
            hook::ROOM_VAR,
            hook::SESSION_VAR,
            hook::TABLE_VAR,
            door::DOOR_VAR,
            host_mcp::BUDGET_VAR,
        ] {
            command.env_remove(var);
        }
        let mut child = command
            .env("HOME", home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Mcp { child, out }
    }

    fn tell(&mut self, msg: &Value) {
        let input = self.child.stdin.as_mut().unwrap();
        writeln!(input, "{msg}").unwrap();
        input.flush().unwrap();
    }

    fn ask_raw_line(&mut self, raw: &str) -> String {
        let input = self.child.stdin.as_mut().unwrap();
        writeln!(input, "{raw}").unwrap();
        input.flush().unwrap();
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        assert!(line.ends_with('\n'), "expected LF-framed line: {line:?}");
        line.pop();
        line
    }

    fn ask_raw(&mut self, msg: &Value) -> String {
        self.tell(msg);
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        assert!(line.ends_with('\n'), "expected LF-framed line: {line:?}");
        line.pop();
        line
    }

    fn ask(&mut self, msg: &Value) -> Value {
        let raw = self.ask_raw(msg);
        let value: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(value["jsonrpc"], "2.0", "{raw}");
        assert_eq!(value["id"], msg["id"], "{raw}");
        assert!(value.get("method").is_none(), "server sent method: {raw}");
        assert!(
            value.get("result").is_some() ^ value.get("error").is_some(),
            "expected result XOR error: {raw}"
        );
        value
    }
}

fn meta_with(caps: Value, client: Option<(&str, &str)>, trace: Option<&str>) -> Value {
    let mut meta = Map::new();
    meta.insert(VERSION_KEY.into(), json!(REVISION));
    meta.insert(CAPABILITIES_KEY.into(), caps);
    if let Some((name, version)) = client {
        meta.insert(CLIENT_KEY.into(), json!({"name": name, "version": version}));
    }
    if let Some(tp) = trace {
        meta.insert("traceparent".into(), json!(tp));
    }
    Value::Object(meta)
}

fn form_meta() -> Value {
    meta_with(json!({"elicitation": {"form": {}}}), None, None)
}

fn form_and_tasks_meta() -> Value {
    meta_with(
        json!({
            "elicitation": {"form": {}},
            "extensions": {"io.modelcontextprotocol/tasks": {}},
        }),
        None,
        None,
    )
}

fn partial_create_args(
    objective: &str,
    open_to_take: Option<bool>,
    keep_line: Option<&str>,
    keep_watch: Option<bool>,
) -> Map<String, Value> {
    let mut full = CreateArgs::line("placeholder");
    full.brief.objective = objective.to_string();
    full.open_to_take = open_to_take;
    let mut map = serde_json::to_value(&full)
        .unwrap()
        .as_object()
        .unwrap()
        .clone();
    match keep_line {
        Some(line) => {
            map.insert("line".into(), json!(line));
        }
        None => {
            map.remove("line");
        }
    }
    match keep_watch {
        Some(watch) => {
            map.insert("watch".into(), json!(watch));
        }
        None => {
            map.remove("watch");
        }
    }
    map
}

fn extract_single_form(reply: &Value) -> (String, String, &Value) {
    assert!(reply.get("error").is_none(), "{reply}");
    let result = &reply["result"];
    assert_eq!(result["resultType"], "input_required", "{reply}");
    let state = result["requestState"].as_str().unwrap();
    assert!(!state.is_empty(), "{reply}");
    let requests = result["inputRequests"].as_object().unwrap();
    assert_eq!(requests.len(), 1, "expected exactly one form: {reply}");
    let (key, form) = requests.iter().next().unwrap();
    assert_eq!(form["method"], "elicitation/create", "{reply}");
    assert_eq!(form["params"]["mode"], "form", "{reply}");
    assert!(
        form["params"]["message"]
            .as_str()
            .is_some_and(|m| !m.trim().is_empty()),
        "{reply}"
    );
    (state.to_string(), key.clone(), form)
}

#[test]
fn one_form_and_same_call() {
    with_harness(true, |h| {
        let home = tempfile::tempdir().unwrap();
        let mut pipe = h.mcp(&h.seat_a, 8000, home.path());

        // 1. Both holes missing (`line`, `watch`): single InputRequiredResult, 0 dispatches, no leak.
        let sentinel = "PRIVATE-OBJECTIVE-MARKER-9821";
        let both_missing = Value::Object(partial_create_args(sentinel, Some(true), None, None));
        let arguments = json!({"args": both_missing, "place": h.place_a, "call": "k-both"});
        let req1 = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "_meta": meta_with(
                    json!({"elicitation": {"form": {}}, "roots": {}}),
                    Some(("client-one", "1.0")),
                    Some("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"),
                ),
                "name": "tasks_create",
                "arguments": arguments,
            }
        });
        let ask1 = pipe.ask(&req1);
        let (state1, key1, form1) = extract_single_form(&ask1);
        let schema1 = &form1["params"]["requestedSchema"];
        assert_eq!(schema1["type"], "object");
        assert_eq!(
            schema1["properties"],
            json!({"line": {"type": "string"}, "watch": {"type": "boolean"}})
        );
        assert_eq!(schema1["required"], json!(["line", "watch"]));
        let input_requests_str = ask1["result"]["inputRequests"].to_string();
        assert!(!input_requests_str.contains(sentinel));
        assert!(!input_requests_str.contains("host.door_frame"));
        assert!(!state1.contains(sentinel));
        assert_eq!(h.proxy.dispatches(), 0);
        assert!(h.list_tasks(h.place_a).is_empty());

        // 2. Same-call retry with NEW RPC id and DIFFERENT transport metadata completes once.
        let retry1 = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "_meta": meta_with(
                    json!({"elicitation": {"form": {}}}),
                    Some(("client-two", "2.0")),
                    Some("00-11111111111111111111111111111111-2222222222222222-00"),
                ),
                "name": "tasks_create",
                "arguments": arguments,
                "requestState": state1,
                "inputResponses": {
                    key1.clone(): {
                        "action": "accept",
                        "content": {"line": "Ship form row", "watch": false}
                    }
                }
            }
        });
        let done1 = pipe.ask(&retry1);
        assert!(done1.get("error").is_none(), "{done1}");
        assert_eq!(done1["result"]["resultType"], "complete", "{done1}");
        assert_eq!(done1["result"]["isError"], false, "{done1}");
        assert_eq!(
            done1["result"]["structuredContent"]["answer"], "done",
            "{done1}"
        );
        let task_id = done1["result"]["structuredContent"]["output"]["task"]
            .as_str()
            .unwrap()
            .to_string();
        assert_eq!(h.proxy.dispatches(), 1);
        assert_eq!(h.list_tasks(h.place_a).len(), 1);

        // Verify created task fields via MCP `tasks_get` (released done answer).
        let got = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "tasks_get",
                "arguments": {"args": {"task": task_id}, "place": h.place_a}
            }
        }));
        assert_eq!(got["result"]["resultType"], "complete", "{got}");
        assert_eq!(got["result"]["isError"], false, "{got}");
        assert_eq!(
            got["result"]["structuredContent"]["answer"], "done",
            "{got}"
        );
        let task_out = &got["result"]["structuredContent"]["output"];
        assert_eq!(task_out["task"], task_id);
        assert_eq!(task_out["line"], "Ship form row");
        assert_eq!(task_out["watch"], false);
        assert_eq!(task_out["role"], "Task");
        assert_eq!(task_out["open_to_take"], true);
        assert_eq!(task_out["brief"]["objective"], sentinel);

        // 3. Keyed retry idempotency: same call key + same answers -> same task id, one effect.
        let mut retry1_again = retry1.clone();
        retry1_again["id"] = json!(4);
        let again = pipe.ask(&retry1_again);
        assert_eq!(again["result"]["resultType"], "complete", "{again}");
        assert_eq!(again["result"]["isError"], false, "{again}");
        assert_eq!(
            again["result"]["structuredContent"]["answer"], "done",
            "{again}"
        );
        assert_eq!(
            again["result"]["structuredContent"]["output"]["task"],
            task_id
        );
        assert_eq!(h.list_tasks(h.place_a).len(), 1);

        // Same call key with different answer -> Gate refuses reuse, still one task.
        let mut retry1_diff = retry1.clone();
        retry1_diff["id"] = json!(5);
        retry1_diff["params"]["inputResponses"][&key1]["content"]["line"] = json!("Different line");
        let reused = pipe.ask(&retry1_diff);
        assert_eq!(reused["result"]["resultType"], "complete", "{reused}");
        assert_eq!(reused["result"]["isError"], true, "{reused}");
        assert_eq!(h.list_tasks(h.place_a).len(), 1);

        // 4. Single-hole forms: only `line` missing, then only `watch` missing (including string args).
        let line_only_args =
            Value::Object(partial_create_args("obj-line", None, None, Some(false)));
        let line_ask = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": {"args": line_only_args, "place": h.place_a, "call": "k-line"}
            }
        }));
        let (state_l, key_l, form_l) = extract_single_form(&line_ask);
        assert_eq!(
            form_l["params"]["requestedSchema"]["properties"],
            json!({"line": {"type": "string"}})
        );
        assert_eq!(
            form_l["params"]["requestedSchema"]["required"],
            json!(["line"])
        );
        let done_l = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": {"args": line_only_args, "place": h.place_a, "call": "k-line"},
                "requestState": state_l,
                "inputResponses": {key_l: {"action": "accept", "content": {"line": "Only line"}}}
            }
        }));
        assert_eq!(done_l["result"]["isError"], false, "{done_l}");
        assert_eq!(done_l["result"]["structuredContent"]["answer"], "done");
        assert_eq!(h.list_tasks(h.place_a).len(), 2);

        let watch_only_str = Value::Object(partial_create_args(
            "obj-watch",
            None,
            Some("Keep supplied line"),
            None,
        ))
        .to_string();
        let watch_ask = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": {"args": watch_only_str, "place": h.place_a, "call": "k-watch"}
            }
        }));
        let (state_w, key_w, form_w) = extract_single_form(&watch_ask);
        assert_eq!(
            form_w["params"]["requestedSchema"]["properties"],
            json!({"watch": {"type": "boolean"}})
        );
        assert_eq!(
            form_w["params"]["requestedSchema"]["required"],
            json!(["watch"])
        );
        let done_w = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": {"args": watch_only_str, "place": h.place_a, "call": "k-watch"},
                "requestState": state_w,
                "inputResponses": {key_w: {"action": "accept", "content": {"watch": false}}}
            }
        }));
        assert_eq!(done_w["result"]["isError"], false, "{done_w}");
        let watch_task = done_w["result"]["structuredContent"]["output"]["task"]
            .as_str()
            .unwrap();
        let got_w = h.seat_call(
            &h.seat_a,
            h.place_a,
            "tasks.get",
            json!({"task": watch_task}),
        );
        assert_eq!(got_w["result"]["output"]["line"], "Keep supplied line");
        assert_eq!(got_w["result"]["output"]["watch"], false);
        assert_eq!(h.list_tasks(h.place_a).len(), 3);

        // 5. Decline and cancel stop cleanly without dispatching `tasks.create` or creating asks.
        let dispatches_before = h.proxy.dispatches();
        let tasks_before = h.list_tasks(h.place_a).len();
        let dec_args = json!({"args": both_missing, "place": h.place_a, "call": "k-dec"});
        let dec_ask = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {"_meta": form_meta(), "name": "tasks_create", "arguments": dec_args}
        }));
        let (state_d, key_d, _) = extract_single_form(&dec_ask);
        let declined = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": dec_args,
                "requestState": state_d,
                "inputResponses": {key_d.clone(): {"action": "decline"}}
            }
        }));
        assert!(declined.get("error").is_none(), "{declined}");
        assert_eq!(declined["result"]["resultType"], "complete", "{declined}");
        assert_ne!(declined["result"]["structuredContent"]["answer"], "done");
        assert_eq!(h.proxy.dispatches(), dispatches_before);
        assert_eq!(h.list_tasks(h.place_a).len(), tasks_before);

        let cancelled = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": dec_args,
                "requestState": state_d,
                "inputResponses": {key_d: {"action": "cancel"}}
            }
        }));
        assert!(cancelled.get("error").is_none(), "{cancelled}");
        assert_eq!(cancelled["result"]["resultType"], "complete", "{cancelled}");
        assert_ne!(cancelled["result"]["structuredContent"]["answer"], "done");
        assert_eq!(h.proxy.dispatches(), dispatches_before);
        assert_eq!(h.list_tasks(h.place_a).len(), tasks_before);
        assert!(h.open_asks(h.place_a).is_empty());
        assert!(h.proxy.checkin_calls().is_empty());

        // 6. Capabilities change this response only, not the catalogue; dotted read still works.
        let list_plain = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "tools/list",
            "params": {"_meta": meta_with(json!({}), None, None)}
        }));
        let list_form = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "tools/list",
            "params": {"_meta": form_meta()}
        }));
        assert_eq!(list_plain["result"], list_form["result"]);

        let setting = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 15,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "setting.read",
                "arguments": {"args": "vault.crypto_policy", "place": h.place_a}
            }
        }));
        assert_eq!(setting["result"]["resultType"], "complete", "{setting}");
        assert_eq!(setting["result"]["isError"], false, "{setting}");
        assert_eq!(setting["result"]["structuredContent"]["answer"], "done");

        drop(pipe);

        // 7. Non-form-capable July requests (`{}`, `elicitation: {}`, `elicitation.url` alone)
        // take the ordinary refusal path with `resultType: "complete"`, matching legacy refusal bytes.
        let mut legacy_bytes: Option<String> = None;
        for rev in LEGACY_VERSIONS {
            let legacy_home = tempfile::tempdir().unwrap();
            let mut legacy = h.mcp(&h.seat_a, 8000, legacy_home.path());
            let init = legacy.ask(&json!({
                "jsonrpc": "2.0",
                "id": 1,
                "method": "initialize",
                "params": {
                    "protocolVersion": rev,
                    "capabilities": {},
                    "clientInfo": {"name": "legacy-client", "version": "1.0"}
                }
            }));
            assert_eq!(init["result"]["protocolVersion"], rev);
            legacy.tell(
                &json!({"jsonrpc": "2.0", "method": "notifications/initialized", "params": {}}),
            );
            let warm = legacy.ask(&json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {"name": "setting.read", "arguments": {"args": "vault.crypto_policy", "place": h.place_a}}
            }));
            assert_eq!(warm["result"]["structuredContent"]["answer"], "done");
            let raw = legacy.ask_raw(&json!({
                "jsonrpc": "2.0",
                "id": 99,
                "method": "tools/call",
                "params": {"name": "tasks_create", "arguments": {"args": both_missing, "place": h.place_a}}
            }));
            let val: Value = serde_json::from_str(&raw).unwrap();
            assert_eq!(val["result"]["isError"], true, "{raw}");
            assert!(val["result"].get("resultType").is_none(), "{raw}");
            assert_eq!(
                val["result"]["content"].as_array().unwrap().len(),
                1,
                "{raw}"
            );
            assert_eq!(
                val["result"]["content"][0]["text"],
                val["result"]["structuredContent"]["error"]["message"]
            );
            match &legacy_bytes {
                None => legacy_bytes = Some(raw),
                Some(first) => assert_eq!(&raw, first, "legacy revision {rev} bytes drifted"),
            }
        }
        let mut expected_july: Value =
            serde_json::from_str(legacy_bytes.as_deref().unwrap()).unwrap();
        expected_july["result"]["resultType"] = json!("complete");
        let expected_july_bytes = expected_july.to_string();

        for caps in [
            json!({}),
            json!({"roots": {}}),
            json!({"elicitation": {}}),
            json!({"elicitation": {"url": {}}}),
        ] {
            let july_home = tempfile::tempdir().unwrap();
            let mut july_pipe = h.mcp(&h.seat_a, 8000, july_home.path());
            let warm = july_pipe.ask(&json!({
                "jsonrpc": "2.0",
                "id": 2,
                "method": "tools/call",
                "params": {
                    "_meta": meta_with(caps.clone(), None, None),
                    "name": "setting.read",
                    "arguments": {"args": "vault.crypto_policy", "place": h.place_a}
                }
            }));
            assert_eq!(warm["result"]["structuredContent"]["answer"], "done");
            let raw = july_pipe.ask_raw(&json!({
                "jsonrpc": "2.0",
                "id": 99,
                "method": "tools/call",
                "params": {
                    "_meta": meta_with(caps.clone(), None, None),
                    "name": "tasks_create",
                    "arguments": {"args": both_missing, "place": h.place_a}
                }
            }));
            assert_eq!(raw, expected_july_bytes, "non-form caps {caps} drifted");
        }

        // 8. Tiny reply budget refuses cleanly within budget rather than exceeding it.
        let tiny_home = tempfile::tempdir().unwrap();
        let mut tiny = h.mcp(&h.seat_a, 180, tiny_home.path());
        let raw_tiny = tiny.ask_raw(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": {"args": both_missing, "place": h.place_a}
            }
        }));
        assert!(raw_tiny.len() <= 180, "exceeded budget: {}", raw_tiny.len());
    });
}

#[test]
fn facts_do_not_authorise() {
    with_harness(true, |h| {
        let home_a = tempfile::tempdir().unwrap();
        let home_b = tempfile::tempdir().unwrap();
        let mut pipe_a = h.mcp(&h.seat_a, 8000, home_a.path());
        let mut pipe_b = h.mcp(&h.seat_b, 8000, home_b.path());

        let base = Value::Object(partial_create_args("sec-obj", Some(false), None, None));

        // 1. Ungranted place NEVER opens a form (denial is not turned into a question).
        let ungranted = pipe_a.ask(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": {"args": base, "place": h.place_b}
            }
        }));
        assert_eq!(ungranted["result"]["resultType"], "complete", "{ungranted}");
        assert_eq!(ungranted["result"]["isError"], true, "{ungranted}");

        // 2. Missing non-audited required fields, invalid existing values, unknown fields, and
        // non-audited verbs NEVER open a form.
        let mut missing_role = partial_create_args("sec-obj", None, None, None);
        missing_role.remove("role");
        let mut missing_brief = partial_create_args("sec-obj", None, None, None);
        missing_brief.remove("brief");
        let mut bad_brief_field = partial_create_args("sec-obj", None, None, None);
        bad_brief_field["brief"]["objective"] = json!(123);
        let mut bad_role = partial_create_args("sec-obj", None, None, None);
        bad_role.insert("role".into(), json!("NotARole"));
        let mut bad_parent = partial_create_args("sec-obj", None, None, None);
        bad_parent.insert("parent".into(), json!("not-an-id"));
        let mut bad_supplied_line = partial_create_args("sec-obj", None, None, None);
        bad_supplied_line.insert("line".into(), json!(42));
        let mut bad_supplied_watch = partial_create_args("sec-obj", None, None, None);
        bad_supplied_watch.insert("watch".into(), json!("false"));
        let mut unknown_top = partial_create_args("sec-obj", None, None, None);
        unknown_top.insert("unexpected".into(), json!(true));
        let mut unknown_nested = partial_create_args("sec-obj", None, None, None);
        unknown_nested["brief"]["extra"] = json!("nope");

        for (idx, bad_args) in [
            Value::Object(missing_role),
            Value::Object(missing_brief),
            Value::Object(bad_brief_field),
            Value::Object(bad_role),
            Value::Object(bad_parent),
            Value::Object(bad_supplied_line),
            Value::Object(bad_supplied_watch),
            Value::Object(unknown_top),
            Value::Object(unknown_nested),
        ]
        .into_iter()
        .enumerate()
        {
            let reply = pipe_a.ask(&json!({
                "jsonrpc": "2.0",
                "id": 10 + idx as u64,
                "method": "tools/call",
                "params": {
                    "_meta": form_meta(),
                    "name": "tasks_create",
                    "arguments": {"args": bad_args, "place": h.place_a}
                }
            }));
            assert_eq!(
                reply["result"]["resultType"], "complete",
                "case {idx}: {reply}"
            );
            assert_eq!(reply["result"]["isError"], true, "case {idx}: {reply}");
        }

        // Non-audited verb with missing field (`tasks_get` missing `task`).
        let non_audited = pipe_a.ask(&json!({
            "jsonrpc": "2.0",
            "id": 30,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "tasks_get",
                "arguments": {"args": {}, "place": h.place_a}
            }
        }));
        assert_eq!(
            non_audited["result"]["resultType"], "complete",
            "{non_audited}"
        );
        assert_eq!(non_audited["result"]["isError"], true, "{non_audited}");

        // 3. Issue one valid form for seat A at place A, then test every rejection case with 0
        // additional `tasks.create` dispatches!
        let dispatches_before = h.proxy.dispatches();
        let valid_arguments = json!({"args": base, "place": h.place_a, "call": "k-sec"});
        let issued = pipe_a.ask(&json!({
            "jsonrpc": "2.0",
            "id": 40,
            "method": "tools/call",
            "params": {"_meta": form_meta(), "name": "tasks_create", "arguments": valid_arguments}
        }));
        let (state, key, _) = extract_single_form(&issued);
        assert_eq!(h.proxy.dispatches(), dispatches_before);

        let good_responses = json!({
            key.clone(): {"action": "accept", "content": {"line": "Allowed title", "watch": false}}
        });

        let assert_rejected_no_dispatch = |pipe: &mut Mcp, id: u64, params: Value, label: &str| {
            let reply = pipe.ask(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "tools/call",
                "params": params
            }));
            let rejected = reply.get("error").is_some()
                || (reply["result"]["resultType"] == "complete"
                    && reply["result"]["isError"] == true);
            assert!(rejected, "{label}: expected rejection, got {reply}");
            assert_eq!(
                h.proxy.dispatches(),
                dispatches_before,
                "{label}: dispatched tasks.create unexpectedly"
            );
            assert!(
                h.list_tasks(h.place_a).is_empty(),
                "{label}: created task at A"
            );
            assert!(
                h.list_tasks(h.place_b).is_empty(),
                "{label}: created task at B"
            );
        };

        // Forged requestState.
        assert_rejected_no_dispatch(
            &mut pipe_a,
            41,
            json!({
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": valid_arguments,
                "requestState": "form1.0000000000000000000000000000000000000000000000000000000000000000",
                "inputResponses": good_responses
            }),
            "forged requestState",
        );

        // Cross-seat replay (seat B replaying seat A's requestState at place A or place B).
        assert_rejected_no_dispatch(
            &mut pipe_b,
            42,
            json!({
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": {"args": base, "place": h.place_b, "call": "k-sec"},
                "requestState": state,
                "inputResponses": good_responses
            }),
            "cross-seat replay",
        );

        // Changed place (seat A replaying place A's state at place B).
        assert_rejected_no_dispatch(
            &mut pipe_a,
            43,
            json!({
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": {"args": base, "place": h.place_b, "call": "k-sec"},
                "requestState": state,
                "inputResponses": good_responses
            }),
            "changed place",
        );

        // Changed call key.
        assert_rejected_no_dispatch(
            &mut pipe_a,
            44,
            json!({
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": {"args": base, "place": h.place_a, "call": "k-other"},
                "requestState": state,
                "inputResponses": good_responses
            }),
            "changed call key",
        );

        // Changed tool name (`tasks.create` instead of `tasks_create`).
        assert_rejected_no_dispatch(
            &mut pipe_a,
            45,
            json!({
                "_meta": form_meta(),
                "name": "tasks.create",
                "arguments": valid_arguments,
                "requestState": state,
                "inputResponses": good_responses
            }),
            "changed tool name",
        );

        // Changed original supplied effect bytes (`open_to_take` flipped).
        let mutated_args = Value::Object(partial_create_args("sec-obj", Some(true), None, None));
        assert_rejected_no_dispatch(
            &mut pipe_a,
            46,
            json!({
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": {"args": mutated_args, "place": h.place_a, "call": "k-sec"},
                "requestState": state,
                "inputResponses": good_responses
            }),
            "mutated original args",
        );

        // Same JSON value with different raw supplied effect bytes (whitespace, key order, and
        // string-encoded JSON): must be rejected without dispatching or creating a task.
        let base_str = base.to_string();
        let spaced_args = base_str.replace(r#""role":"Task""#, r#""role": "Task""#);
        let reordered_args = format!(
            r#"{{"role":"Task","waits_on":[],"open_to_take":false,"brief":{},"assignee":null,"due":null,"origin":null,"parent":null,"type_ref":null,"written_from":[]}}"#,
            base["brief"]
        );
        let string_encoded_args = json!(base_str).to_string();
        for (idx, raw_args) in [spaced_args, reordered_args, string_encoded_args]
            .into_iter()
            .enumerate()
        {
            let raw_req = format!(
                r#"{{"jsonrpc":"2.0","id":{},"method":"tools/call","params":{{"_meta":{},"name":"tasks_create","arguments":{{"args":{raw_args},"place":{},"call":"k-sec"}},"requestState":{},"inputResponses":{}}}}}"#,
                146 + idx,
                form_meta(),
                json!(h.place_a),
                json!(state),
                good_responses,
            );
            let reply_str = pipe_a.ask_raw_line(&raw_req);
            let reply: Value = serde_json::from_str(&reply_str).unwrap();
            let rejected = reply.get("error").is_some()
                || (reply["result"]["resultType"] == "complete"
                    && reply["result"]["isError"] == true);
            assert!(
                rejected,
                "same JSON different bytes case {idx}: expected rejection, got {reply}"
            );
            assert_eq!(h.proxy.dispatches(), dispatches_before);
            assert!(h.list_tasks(h.place_a).is_empty());
        }

        // Partial answers (missing `watch`).
        assert_rejected_no_dispatch(
            &mut pipe_a,
            47,
            json!({
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": valid_arguments,
                "requestState": state,
                "inputResponses": {key.clone(): {"action": "accept", "content": {"line": "Only one"}}}
            }),
            "partial answers",
        );

        // Excess field trying to mutate `role`.
        assert_rejected_no_dispatch(
            &mut pipe_a,
            48,
            json!({
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": valid_arguments,
                "requestState": state,
                "inputResponses": {
                    key.clone(): {
                        "action": "accept",
                        "content": {"line": "Ok", "watch": false, "role": "Goal"}
                    }
                }
            }),
            "excess field",
        );

        // Mistyped answers (`line` integer, `watch` string).
        assert_rejected_no_dispatch(
            &mut pipe_a,
            49,
            json!({
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": valid_arguments,
                "requestState": state,
                "inputResponses": {
                    key.clone(): {"action": "accept", "content": {"line": 99, "watch": false}}
                }
            }),
            "mistyped line",
        );
        assert_rejected_no_dispatch(
            &mut pipe_a,
            50,
            json!({
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": valid_arguments,
                "requestState": state,
                "inputResponses": {
                    key.clone(): {"action": "accept", "content": {"line": "Ok", "watch": "false"}}
                }
            }),
            "mistyped watch",
        );

        // Wrong input request key and non-form-capable retry.
        assert_rejected_no_dispatch(
            &mut pipe_a,
            51,
            json!({
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": valid_arguments,
                "requestState": state,
                "inputResponses": {
                    "wrong_key": {"action": "accept", "content": {"line": "Ok", "watch": false}}
                }
            }),
            "wrong key",
        );
        assert_rejected_no_dispatch(
            &mut pipe_a,
            52,
            json!({
                "_meta": meta_with(json!({}), None, None),
                "name": "tasks_create",
                "arguments": valid_arguments,
                "requestState": state,
                "inputResponses": good_responses
            }),
            "non-form-capable retry",
        );

        // Attempting to overwrite an already-supplied field (`line` supplied, only `watch` missing).
        let line_present = Value::Object(partial_create_args(
            "keep-obj",
            None,
            Some("Immutable line"),
            None,
        ));
        let line_present_args = json!({"args": line_present, "place": h.place_a, "call": "k-imm"});
        let ask_imm = pipe_a.ask(&json!({
            "jsonrpc": "2.0",
            "id": 53,
            "method": "tools/call",
            "params": {"_meta": form_meta(), "name": "tasks_create", "arguments": line_present_args}
        }));
        let (state_imm, key_imm, _) = extract_single_form(&ask_imm);
        assert_rejected_no_dispatch(
            &mut pipe_a,
            54,
            json!({
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": line_present_args,
                "requestState": state_imm,
                "inputResponses": {
                    key_imm: {
                        "action": "accept",
                        "content": {"line": "Overwritten", "watch": false}
                    }
                }
            }),
            "overwrite supplied field",
        );

        // 4. Revoke seat A's MEMBER grant between round 1 and round 2: retry MUST be rejected
        // without dispatching `tasks.create` or creating any task.
        let shown = h.owner_call(h.place_a, "grant.show", Value::Null);
        let member_grant = shown["grants"]
            .as_array()
            .unwrap()
            .iter()
            .find(|pair| {
                pair[0]["holder"]["id"] == h.seat_a.person
                    && pair[0]["role"].as_str() == Some("member")
            })
            .expect("seat A member grant");
        h.owner_call(
            h.place_a,
            "grant.take_back",
            json!({"grant": member_grant[0]["id"]}),
        );
        assert_rejected_no_dispatch(
            &mut pipe_a,
            55,
            json!({
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": valid_arguments,
                "requestState": state,
                "inputResponses": good_responses
            }),
            "revoked grant",
        );

        // 5. Custody checks via `written_from` and `memory.erase`:
        // Create a source task at place A (as Owner, unreadable to seat B at place B) and a source
        // task at place B (readable to seat B).
        let foreign_created = h.owner_call(
            h.place_a,
            "tasks.create",
            serde_json::to_value(CreateArgs::line("Private to place A")).unwrap(),
        );
        let foreign_task = h.owner_call(
            h.place_a,
            "tasks.get",
            json!({"task": foreign_created["task"]}),
        );
        let foreign_key: RowKey = serde_json::from_value(foreign_task["key"].clone()).unwrap();

        let mut foreign_src_args = partial_create_args("custody-refused", None, None, None);
        foreign_src_args.insert(
            "written_from".into(),
            serde_json::to_value(vec![foreign_key]).unwrap(),
        );
        let foreign_env = json!({"args": Value::Object(foreign_src_args), "place": h.place_b, "call": "k-custody-no"});
        let custody_ask = pipe_b.ask(&json!({
            "jsonrpc": "2.0",
            "id": 60,
            "method": "tools/call",
            "params": {"_meta": form_meta(), "name": "tasks_create", "arguments": foreign_env}
        }));
        let (state_c, key_c, _) = extract_single_form(&custody_ask);
        let custody_refused = pipe_b.ask(&json!({
            "jsonrpc": "2.0",
            "id": 61,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": foreign_env,
                "requestState": state_c,
                "inputResponses": {
                    key_c: {"action": "accept", "content": {"line": "Blocked by custody", "watch": false}}
                }
            }
        }));
        assert_eq!(
            custody_refused["result"]["resultType"], "complete",
            "{custody_refused}"
        );
        assert_eq!(
            custody_refused["result"]["isError"], true,
            "{custody_refused}"
        );
        assert!(h.list_tasks(h.place_b).is_empty());

        // Readable source at place B succeeds and tracks custody through `memory.erase`.
        let local_created = h.owner_call(
            h.place_b,
            "tasks.create",
            serde_json::to_value(CreateArgs::line("Source at place B")).unwrap(),
        );
        let local_task = h.owner_call(
            h.place_b,
            "tasks.get",
            json!({"task": local_created["task"]}),
        );
        let local_key: RowKey = serde_json::from_value(local_task["key"].clone()).unwrap();
        let mut local_src_args = partial_create_args("custody-ok", None, None, None);
        local_src_args.insert(
            "written_from".into(),
            serde_json::to_value(vec![local_key.clone()]).unwrap(),
        );
        let local_env = json!({"args": Value::Object(local_src_args), "place": h.place_b, "call": "k-custody-ok"});
        let local_ask = pipe_b.ask(&json!({
            "jsonrpc": "2.0",
            "id": 62,
            "method": "tools/call",
            "params": {"_meta": form_meta(), "name": "tasks_create", "arguments": local_env}
        }));
        let (state_ok, key_ok, _) = extract_single_form(&local_ask);
        let local_done = pipe_b.ask(&json!({
            "jsonrpc": "2.0",
            "id": 63,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": local_env,
                "requestState": state_ok,
                "inputResponses": {
                    key_ok: {"action": "accept", "content": {"line": "Derived task", "watch": false}}
                }
            }
        }));
        assert_eq!(local_done["result"]["isError"], false, "{local_done}");
        assert_eq!(local_done["result"]["structuredContent"]["answer"], "done");
        assert_eq!(h.list_tasks(h.place_b).len(), 2);
        h.owner_call_confirmed(
            h.place_b,
            "memory.erase",
            serde_json::to_value(&local_key).unwrap(),
        );
        assert_eq!(h.list_tasks(h.place_b).len(), 0);
        assert!(h.proxy.checkin_calls().is_empty());
    });

    // 6. Held act / move gate priority: where the Owner's row makes the seat's work ask, held acts
    // are NEVER turned into forms, and completing a form still respects the Gate's hold without
    // any Check-in decision call.
    with_harness(false, |h| {
        let home = tempfile::tempdir().unwrap();
        let mut pipe = h.mcp(&h.seat_a, 8000, home.path());

        let complete = serde_json::to_value(CreateArgs::line("Complete held")).unwrap();
        let held_direct = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": {"args": complete, "place": h.place_a, "call": "k-held-direct"}
            }
        }));
        assert_eq!(
            held_direct["result"]["resultType"], "complete",
            "{held_direct}"
        );
        assert_eq!(held_direct["result"]["isError"], false, "{held_direct}");
        assert_eq!(held_direct["result"]["structuredContent"]["answer"], "held");

        let asks_before = h.open_asks(h.place_a).len();
        let partial = Value::Object(partial_create_args("held-partial", None, None, None));
        let partial_env = json!({"args": partial, "place": h.place_a, "call": "k-held-form"});
        let form_ask = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {"_meta": form_meta(), "name": "tasks_create", "arguments": partial_env}
        }));
        let (state, key, _) = extract_single_form(&form_ask);
        // No Check-in ask opened before accept!
        assert_eq!(h.open_asks(h.place_a).len(), asks_before);

        // Decline opens no Check-in ask.
        let declined = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": partial_env,
                "requestState": state,
                "inputResponses": {key.clone(): {"action": "decline"}}
            }
        }));
        assert_eq!(declined["result"]["resultType"], "complete", "{declined}");
        assert_eq!(h.open_asks(h.place_a).len(), asks_before);

        // Accept dispatches to Gate, and Gate still holds the act (move gate keeps priority).
        let held_after = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "_meta": form_meta(),
                "name": "tasks_create",
                "arguments": partial_env,
                "requestState": state,
                "inputResponses": {
                    key: {"action": "accept", "content": {"line": "Held after form", "watch": false}}
                }
            }
        }));
        assert_eq!(
            held_after["result"]["resultType"], "complete",
            "{held_after}"
        );
        assert_eq!(held_after["result"]["isError"], false, "{held_after}");
        assert_eq!(held_after["result"]["structuredContent"]["answer"], "held");
        assert_eq!(h.open_asks(h.place_a).len(), asks_before + 1);
        assert!(h.proxy.checkin_calls().is_empty());
    });
}

#[test]
fn form_dispatch_with_tasks_extension_uses_ordinary_path() {
    // 1. Delivered path: declaring both `elicitation.form` and `extensions["io.modelcontextprotocol/tasks"]`
    // routes one-form retry (`Decision::Dispatch`) through the exact same ordinary `tasks::prepare ->
    // call_tool -> tasks::wrap -> delivered` path as `Decision::Ordinary`.
    with_harness(true, |h| {
        let home = tempfile::tempdir().unwrap();
        let mut pipe = h.mcp(&h.seat_a, 8000, home.path());

        let direct_args =
            serde_json::to_value(CreateArgs::line("Ordinary with tasks ext")).unwrap();
        let ordinary = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "_meta": form_and_tasks_meta(),
                "name": "tasks_create",
                "arguments": {
                    "args": direct_args,
                    "place": h.place_a,
                    "call": "k-both-ext-ordinary"
                }
            }
        }));
        assert!(ordinary.get("error").is_none(), "{ordinary}");
        assert_eq!(ordinary["result"]["resultType"], "complete", "{ordinary}");
        assert_eq!(ordinary["result"]["isError"], false, "{ordinary}");
        assert!(
            ordinary["result"]["content"]
                .as_array()
                .is_some_and(|items| !items.is_empty()),
            "{ordinary}"
        );
        assert_eq!(
            ordinary["result"]["structuredContent"]["answer"], "done",
            "{ordinary}"
        );
        assert_eq!(
            ordinary["result"]["structuredContent"]["receipt"]["verb"], "tasks.create",
            "{ordinary}"
        );
        assert!(ordinary["result"].get("taskId").is_none(), "{ordinary}");
        assert!(ordinary["result"].get("status").is_none(), "{ordinary}");
        assert_eq!(h.proxy.dispatches(), 1);

        let partial = Value::Object(partial_create_args(
            "form-with-tasks-ext",
            Some(true),
            None,
            None,
        ));
        let partial_env = json!({
            "args": partial,
            "place": h.place_a,
            "call": "k-both-ext-dispatch"
        });
        let form_ask = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "_meta": form_and_tasks_meta(),
                "name": "tasks_create",
                "arguments": partial_env
            }
        }));
        let (state, key, _) = extract_single_form(&form_ask);
        assert_eq!(h.proxy.dispatches(), 1);

        // Decline and cancel still return `Decision::Reply` with zero dispatch under both capabilities.
        for (rpc_id, action, expected_word) in [
            (3, "decline", "mcp.form.declined"),
            (4, "cancel", "mcp.form.cancelled"),
        ] {
            let stopped = pipe.ask(&json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "method": "tools/call",
                "params": {
                    "_meta": form_and_tasks_meta(),
                    "name": "tasks_create",
                    "arguments": partial_env,
                    "requestState": state,
                    "inputResponses": {key.clone(): {"action": action}}
                }
            }));
            assert_eq!(stopped["result"]["resultType"], "complete", "{stopped}");
            assert_eq!(stopped["result"]["isError"], true, "{stopped}");
            assert_eq!(
                stopped["result"]["structuredContent"]["error"]["word"], expected_word,
                "{stopped}"
            );
            assert_eq!(h.proxy.dispatches(), 1);
        }

        // Accept retry (`Decision::Dispatch`) produces the same delivered shape as `Decision::Ordinary`.
        let dispatched = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "_meta": form_and_tasks_meta(),
                "name": "tasks_create",
                "arguments": partial_env,
                "requestState": state,
                "inputResponses": {
                    key: {
                        "action": "accept",
                        "content": {"line": "Dispatched with tasks ext", "watch": false}
                    }
                }
            }
        }));
        assert!(dispatched.get("error").is_none(), "{dispatched}");
        assert_eq!(
            dispatched["result"]["resultType"], "complete",
            "{dispatched}"
        );
        assert_eq!(dispatched["result"]["isError"], false, "{dispatched}");
        assert!(
            dispatched["result"]["content"]
                .as_array()
                .is_some_and(|items| !items.is_empty()),
            "{dispatched}"
        );
        assert_eq!(
            dispatched["result"]["structuredContent"]["answer"], "done",
            "{dispatched}"
        );
        assert_eq!(
            dispatched["result"]["structuredContent"]["receipt"]["verb"], "tasks.create",
            "{dispatched}"
        );
        assert!(dispatched["result"].get("taskId").is_none(), "{dispatched}");
        assert!(dispatched["result"].get("status").is_none(), "{dispatched}");
        assert_eq!(h.proxy.dispatches(), 2);

        let created_id = dispatched["result"]["structuredContent"]["output"]["task"]
            .as_str()
            .unwrap()
            .to_string();
        let read_back = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "_meta": form_and_tasks_meta(),
                "name": "tasks_get",
                "arguments": {"args": {"task": created_id}, "place": h.place_a}
            }
        }));
        assert_eq!(read_back["result"]["isError"], false, "{read_back}");
        let out = &read_back["result"]["structuredContent"]["output"];
        assert_eq!(out["line"], "Dispatched with tasks ext");
        assert_eq!(out["watch"], false);
        assert_eq!(out["role"], "Task");
        assert_eq!(out["open_to_take"], true);
        assert_eq!(out["brief"]["objective"], "form-with-tasks-ext");

        // Dotted `tasks.create` retry under both capabilities also flows cleanly through the unified path.
        let dotted_partial = Value::Object(partial_create_args(
            "dotted-with-tasks-ext",
            None,
            Some("Dotted line preset"),
            None,
        ));
        let dotted_env = json!({
            "args": dotted_partial,
            "place": h.place_a,
            "call": "k-both-ext-dotted"
        });
        let dotted_ask = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {
                "_meta": form_and_tasks_meta(),
                "name": "tasks.create",
                "arguments": dotted_env
            }
        }));
        let (dotted_state, dotted_key, _) = extract_single_form(&dotted_ask);
        let dotted_done = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": {
                "_meta": form_and_tasks_meta(),
                "name": "tasks.create",
                "arguments": dotted_env,
                "requestState": dotted_state,
                "inputResponses": {
                    dotted_key: {"action": "accept", "content": {"watch": false}}
                }
            }
        }));
        assert_eq!(
            dotted_done["result"]["resultType"], "complete",
            "{dotted_done}"
        );
        assert_eq!(dotted_done["result"]["isError"], false, "{dotted_done}");
        assert_eq!(
            dotted_done["result"]["structuredContent"]["answer"], "done",
            "{dotted_done}"
        );
        assert_eq!(
            dotted_done["result"]["structuredContent"]["receipt"]["verb"], "tasks.create",
            "{dotted_done}"
        );
        assert!(
            dotted_done["result"].get("taskId").is_none(),
            "{dotted_done}"
        );
        assert!(
            dotted_done["result"].get("status").is_none(),
            "{dotted_done}"
        );
        assert_eq!(h.proxy.dispatches(), 3);
        assert_eq!(h.list_tasks(h.place_a).len(), 3);
    });

    // 2. Held-act path: with both capabilities declared, `Decision::Dispatch` matches
    // `Decision::Ordinary` on held Gate acts without bypassing task preparation or Check-in.
    with_harness(false, |h| {
        let home = tempfile::tempdir().unwrap();
        let mut pipe = h.mcp(&h.seat_a, 8000, home.path());

        let complete = serde_json::to_value(CreateArgs::line("Held ordinary both ext")).unwrap();
        let held_ordinary = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "_meta": form_and_tasks_meta(),
                "name": "tasks_create",
                "arguments": {
                    "args": complete,
                    "place": h.place_a,
                    "call": "k-both-ext-held-ordinary"
                }
            }
        }));
        assert_eq!(
            held_ordinary["result"]["resultType"], "complete",
            "{held_ordinary}"
        );
        assert_eq!(held_ordinary["result"]["isError"], false, "{held_ordinary}");
        assert_eq!(
            held_ordinary["result"]["structuredContent"]["answer"], "held",
            "{held_ordinary}"
        );
        assert!(
            held_ordinary["result"].get("taskId").is_none(),
            "{held_ordinary}"
        );
        assert!(
            held_ordinary["result"].get("status").is_none(),
            "{held_ordinary}"
        );

        let asks_before = h.open_asks(h.place_a).len();
        let partial = Value::Object(partial_create_args("held-both-ext", None, None, None));
        let partial_env = json!({
            "args": partial,
            "place": h.place_a,
            "call": "k-both-ext-held-form"
        });
        let form_ask = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "_meta": form_and_tasks_meta(),
                "name": "tasks_create",
                "arguments": partial_env
            }
        }));
        let (state, key, _) = extract_single_form(&form_ask);
        assert_eq!(h.open_asks(h.place_a).len(), asks_before);

        let held_dispatched = pipe.ask(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "_meta": form_and_tasks_meta(),
                "name": "tasks_create",
                "arguments": partial_env,
                "requestState": state,
                "inputResponses": {
                    key: {
                        "action": "accept",
                        "content": {"line": "Held dispatched both ext", "watch": false}
                    }
                }
            }
        }));
        assert_eq!(
            held_dispatched["result"]["resultType"], "complete",
            "{held_dispatched}"
        );
        assert_eq!(
            held_dispatched["result"]["isError"], false,
            "{held_dispatched}"
        );
        assert_eq!(
            held_dispatched["result"]["structuredContent"]["answer"], "held",
            "{held_dispatched}"
        );
        assert!(
            held_dispatched["result"].get("taskId").is_none(),
            "{held_dispatched}"
        );
        assert!(
            held_dispatched["result"].get("status").is_none(),
            "{held_dispatched}"
        );
        assert_eq!(h.open_asks(h.place_a).len(), asks_before + 1);
        assert!(h.proxy.checkin_calls().is_empty());
    });
}
