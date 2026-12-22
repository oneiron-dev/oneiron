//! End-to-end tests for MCP `io.modelcontextprotocol/tasks` wrapping one durable `program.run`
//! against the real linked `oneiron` binary and Gate door in disposable homes.

use core_gate::core_body::part_b::people;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::decls::grant::{Holder, Reach, powers, roles};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use host_home as _;
use host_node::door::{self, OwnKey};
use host_node::hook;
use host_node::outside::{HttpPort, Network};
use pack_program::forms::{ProcessAnswer, ProcessRequest};
use proofs_host::{Build, Reached, Vault};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const REVISION: &str = "2026-07-28";
const TASKS_EXT: &str = "io.modelcontextprotocol/tasks";

enum ScriptedReply {
    Immediate {
        status: u16,
        body: Vec<u8>,
    },
    Gated {
        arrived: mpsc::Sender<ProcessRequest>,
        release: mpsc::Receiver<(u16, Vec<u8>)>,
    },
}

struct ProcessPortServer {
    addr: SocketAddr,
    queue: Arc<Mutex<VecDeque<ScriptedReply>>>,
    requests: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl ProcessPortServer {
    fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let queue = Arc::new(Mutex::new(VecDeque::<ScriptedReply>::new()));
        let requests = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let q = queue.clone();
        let count = requests.clone();
        let stopped = stop.clone();
        thread::spawn(move || {
            while !stopped.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let q = q.clone();
                        let count = count.clone();
                        thread::spawn(move || handle_http(stream, q, count));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        Self {
            addr,
            queue,
            requests,
            stop,
        }
    }

    fn push_answer(&self, answer: ProcessAnswer) {
        let body = serde_json::to_vec(&answer).unwrap();
        self.queue
            .lock()
            .unwrap()
            .push_back(ScriptedReply::Immediate { status: 200, body });
    }

    fn push_status(&self, status: u16, body: &[u8]) {
        self.queue
            .lock()
            .unwrap()
            .push_back(ScriptedReply::Immediate {
                status,
                body: body.to_vec(),
            });
    }

    fn push_gated(&self) -> (mpsc::Receiver<ProcessRequest>, mpsc::Sender<(u16, Vec<u8>)>) {
        let (arrived_tx, arrived_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        self.queue.lock().unwrap().push_back(ScriptedReply::Gated {
            arrived: arrived_tx,
            release: release_rx,
        });
        (arrived_rx, release_tx)
    }

    fn request_count(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

impl Drop for ProcessPortServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn handle_http(
    mut stream: TcpStream,
    queue: Arc<Mutex<VecDeque<ScriptedReply>>>,
    count: Arc<AtomicUsize>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut buf = Vec::new();
    let mut header_end = None;
    let mut chunk = [0u8; 4096];
    while header_end.is_none() {
        let Ok(n) = stream.read(&mut chunk) else {
            return;
        };
        if n == 0 {
            return;
        }
        buf.extend_from_slice(&chunk[..n]);
        header_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
    }
    let head_end = header_end.unwrap();
    let head = String::from_utf8_lossy(&buf[..head_end]);
    let content_len: usize = head
        .lines()
        .find_map(|line| {
            let (name, val) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| val.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    while buf.len() < head_end + content_len {
        let Ok(n) = stream.read(&mut chunk) else {
            return;
        };
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body = &buf[head_end..buf.len().min(head_end + content_len)];
    let req: ProcessRequest = serde_json::from_slice(body).unwrap();
    count.fetch_add(1, Ordering::SeqCst);

    let next = queue.lock().unwrap().pop_front();
    let (status, reply_body) = match next {
        Some(ScriptedReply::Immediate { status, body }) => (status, body),
        Some(ScriptedReply::Gated { arrived, release }) => {
            let _ = arrived.send(req);
            match release.recv_timeout(Duration::from_secs(30)) {
                Ok(pair) => pair,
                Err(_) => (500, b"gate timeout".to_vec()),
            }
        }
        None => (500, b"unexpected request".to_vec()),
    };
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        _ => "Internal Server Error",
    };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        reply_body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.write_all(&reply_body);
    let _ = stream.flush();
}

fn build() -> Build {
    Build::default()
        .with_pack(pack_program::declaration(), pack_program::body())
        .with_pack(pack_talk::declaration(), pack_talk::body())
}

struct SeatKey {
    folder: PathBuf,
    person: Id,
}

fn enrol_member(v: &mut Vault, folder: &Path, label: &str, place: Place) -> SeatKey {
    let person = invite_and_accept(v, label, place);
    v.give(
        Holder::person(person),
        Some(roles::MEMBER),
        &[],
        Reach::At(place),
    );
    v.give(
        Holder::person(person),
        None,
        &[powers::READ],
        Reach::At(place),
    );
    enrol_key(v, folder, person, place);
    SeatKey {
        folder: folder.to_path_buf(),
        person,
    }
}

fn enrol_run_only(v: &mut Vault, folder: &Path, label: &str, place: Place) -> SeatKey {
    let person = invite_and_accept(v, label, place);
    v.give(
        Holder::person(person),
        None,
        &[powers::READ, pack_program::verbs::RUN],
        Reach::At(place),
    );
    enrol_key(v, folder, person, place);
    SeatKey {
        folder: folder.to_path_buf(),
        person,
    }
}

fn enrol_roleless_runner(v: &mut Vault, folder: &Path, label: &str, place: Place) -> SeatKey {
    let person = invite_and_accept(v, label, place);
    v.give(
        Holder::person(person),
        None,
        &[
            powers::READ,
            pack_program::verbs::RUN,
            pack_program::verbs::RECEIPTS,
        ],
        Reach::At(place),
    );
    enrol_key(v, folder, person, place);
    SeatKey {
        folder: folder.to_path_buf(),
        person,
    }
}

fn invite_and_accept(v: &mut Vault, label: &str, place: Place) -> Id {
    let invite = people::InviteArgs {
        kind: PersonKind::Human,
        label: label.into(),
        lasts: 86_400_000,
        by_link: false,
        asks_account: false,
    };
    let invited: people::Invited = v.owner(people::INVITE, &invite, place);
    let accept = people::InvitationArgs {
        invitation: invited.invitation,
    };
    proofs_host::done(
        v.owner_answer(people::ACCEPT, &accept, place),
        &people::ACCEPT,
    );
    invited.person.0
}

fn enrol_key(v: &mut Vault, folder: &Path, person: Id, place: Place) {
    let vault = v.host().gate().open_report().unwrap().vault;
    let args = OwnKey::make(folder)
        .unwrap()
        .enrol_args(vault, core_pack_api::decls::people::PersonId(person));
    let answer = v.owner_answer(people::ENROL_KEY, &args, place);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
}

struct Lab<'a> {
    socket: PathBuf,
    place: Place,
    other_place: Place,
    alice: SeatKey,
    bob: SeatKey,
    carol_run_only: SeatKey,
    dave_roleless: SeatKey,
    port: ProcessPortServer,
    machine: &'a proofs_host::Machine,
}

fn with_lab(never_ask: bool, test: impl FnOnce(&Lab<'_>)) {
    let port = ProcessPortServer::start();
    let mut v = Vault::open(build());
    v.install(&pack_program::declaration());
    v.install(&pack_talk::declaration());
    if never_ask {
        v.never_ask_for_reversible_work();
    }
    let place: Place = serde_json::from_str(&door::new_world_place()).unwrap();
    let other_place: Place = serde_json::from_str(&door::new_world_place()).unwrap();
    let root = v.machine.folder().to_path_buf();
    let alice = enrol_member(&mut v, &root.join("alice"), "Alice", place);
    let bob = enrol_member(&mut v, &root.join("bob"), "Bob", place);
    let carol_run_only = enrol_run_only(&mut v, &root.join("carol"), "Carol", place);
    let dave_roleless = enrol_roleless_runner(&mut v, &root.join("dave"), "Dave", place);
    v.give(
        Holder::person(alice.person),
        Some(roles::MEMBER),
        &[],
        Reach::At(other_place),
    );
    v.give(
        Holder::person(alice.person),
        None,
        &[powers::READ],
        Reach::At(other_place),
    );
    v.close();

    let machine = v.machine;
    let socket = machine.folder().join("door");
    let port_addr = port.addr;
    thread::scope(|scope| {
        let server = scope.spawn(|| {
            let mut opening = machine.opening();
            let b = build();
            opening.compiled = b.compiled;
            opening.bodies = b.bodies;
            opening.forms = vec![pack_program::forms, pack_talk::forms];
            opening.network = Network {
                leads_to: [(
                    pack_program::HOST.to_string(),
                    Reached {
                        address: port_addr.into(),
                        look_up: None,
                        over_tls: false,
                        leaves_in_the_clear_beyond_this_machine: false,
                    },
                )]
                .into(),
                deadline: Duration::from_secs(10),
                largest_answer: 64 * 1024,
                ..Network::reaching_nothing()
            };
            opening.ports.outside.insert(
                pack_program::PORT,
                Arc::new(HttpPort::new(opening.network.clone())),
            );
            opening.beside = vec![pack_program::PORT];
            proofs_host::open(opening).serve(&socket).unwrap();
        });
        let started = Instant::now();
        while UnixStream::connect(&socket).is_err() {
            assert!(!server.is_finished() && started.elapsed() < Duration::from_secs(20));
            thread::sleep(Duration::from_millis(10));
        }
        struct StopDoor(PathBuf);
        impl Drop for StopDoor {
            fn drop(&mut self) {
                let _ = door::ask(&self.0, "stop", &json!({}));
            }
        }
        let _stop_door = StopDoor(socket.clone());
        let lab = Lab {
            socket: socket.clone(),
            place,
            other_place,
            alice,
            bob,
            carol_run_only,
            dave_roleless,
            port,
            machine: &machine,
        };
        test(&lab);
    });
}

fn owner_call(socket: &Path, place: &Place, verb: &str, args: Value) -> Value {
    let params = json!({
        "verb": verb,
        "args": args,
        "place": place,
        "call": door::fresh_name(),
    });
    let mut reply = door::ask(socket, "call", &params).unwrap();
    if reply["result"]["answer"] == "held" {
        let open = door::ask(
            socket,
            "call",
            &json!({"verb": "checkin.open_asks", "args": null, "place": place}),
        )
        .unwrap();
        let asks = open["result"]["output"].as_array().unwrap();
        for ask in asks {
            let _ = door::ask(
                socket,
                "call",
                &json!({
                    "verb": "checkin.answer",
                    "place": place,
                    "call": door::fresh_name(),
                    "args": {
                        "ask": ask["ask"],
                        "effect": ask["effect"],
                        "reply": "ApproveOnce",
                        "proof": "ConfirmByHand",
                    }
                }),
            )
            .unwrap();
        }
        let began = Instant::now();
        while reply["result"]["answer"] == "held" {
            assert!(began.elapsed() < Duration::from_secs(20), "{verb}: {reply}");
            thread::sleep(Duration::from_millis(50));
            reply = door::ask(socket, "call", &params).unwrap();
        }
    }
    assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
    reply["result"]["output"].clone()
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
    fn start(door: &Path, seat: &Path, place: &Place, home: &Path) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_oneiron"));
        command
            .arg("--as")
            .arg(seat)
            .args(["mcp", "--door"])
            .arg(door)
            .args(["--place", &json!(place).to_string()]);
        for var in [
            hook::AS_VAR,
            hook::PLACE_VAR,
            hook::SESSION_VAR,
            hook::ROOM_VAR,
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
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Self { child, out }
    }

    fn ask(&mut self, request: &Value) -> Value {
        let stdin = self.child.stdin.as_mut().unwrap();
        writeln!(stdin, "{request}").unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        assert!(line.ends_with('\n'), "expected JSON line, got {line:?}");
        serde_json::from_str(line.trim_end()).unwrap()
    }
}

fn july(id: u64, method: &str, mut params: Value, with_tasks: bool) -> Value {
    let caps = if with_tasks {
        json!({"extensions": {TASKS_EXT: {}}})
    } else {
        json!({})
    };
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": REVISION,
        "io.modelcontextprotocol/clientCapabilities": caps,
    });
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

fn program_run_params(work: &str, command: &str, expect: &str, call: Option<&str>) -> Value {
    let mut arguments = json!({
        "args": {
            "work": work,
            "worktree": "/disposable/secret/worktree/path",
            "command": command,
            "expect": expect,
            "env": [["TOP_SECRET_ENV", "BEARER_TOKEN_XYZ"]],
        }
    });
    if let Some(name) = call {
        arguments["call"] = json!(name);
    }
    json!({"name": "program_run", "arguments": arguments})
}

fn assert_working_has_no_result_keys(task: &Value) {
    assert_eq!(task["status"], "working", "{task}");
    for forbidden in [
        "result",
        "error",
        "content",
        "structuredContent",
        "isError",
        "outcome",
    ] {
        assert!(
            task.get(forbidden).is_none(),
            "working answer must not carry {forbidden}: {task}"
        );
    }
}

fn poll_until_terminal(mcp: &mut Mcp, task_id: &str) -> Value {
    let began = Instant::now();
    let mut req_id = 500;
    loop {
        let reply = mcp.ask(&july(req_id, "tasks/get", json!({"taskId": task_id}), true));
        req_id += 1;
        let status = reply["result"]["status"].as_str().unwrap_or_default();
        if status != "working" {
            return reply;
        }
        assert_working_has_no_result_keys(&reply["result"]);
        assert!(
            began.elapsed() < Duration::from_secs(15),
            "timed out waiting for terminal task state: {reply}"
        );
        thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn program_ticket_survives_restart() {
    with_lab(true, |lab| {
        let home = tempfile::tempdir().unwrap();
        let mut mcp = Mcp::start(&lab.socket, &lab.alice.folder, &lab.place, home.path());

        // Static discovery lists io.modelcontextprotocol/tasks: {} identically for every caller.
        let disc_without = mcp.ask(&july(1, "server/discover", json!({}), false));
        let disc_with = mcp.ask(&july(2, "server/discover", json!({}), true));
        assert_eq!(disc_without["result"], disc_with["result"]);
        assert_eq!(
            disc_without["result"]["capabilities"]["extensions"],
            json!({
                TASKS_EXT: {},
                "io.modelcontextprotocol/events": {},
            })
        );

        // Unsupported task methods return -32601 even with the add-on declared.
        for (id, method) in [(3, "tasks/list"), (4, "tasks/result")] {
            let unsupported = mcp.ask(&july(id, method, json!({}), true));
            assert_eq!(
                unsupported["error"]["code"], -32601,
                "{method}: {unsupported}"
            );
        }

        // Default catalogue cadence (talk.lead.defaults mcp.poll_ms == 5000) is read live as seat.
        let (arrived_default, release_default) = lab.port.push_gated();
        let default_created = mcp.ask(&july(
            10,
            "tools/call",
            program_run_params("work-default", "echo default", "OK", Some("call-default")),
            true,
        ));
        assert_eq!(
            default_created["result"]["pollIntervalMs"], 5_000,
            "{default_created}"
        );
        assert_eq!(
            default_created["result"]["ttlMs"],
            Value::Null,
            "{default_created}"
        );
        assert_working_has_no_result_keys(&default_created["result"]);
        let _ = arrived_default
            .recv_timeout(Duration::from_secs(10))
            .unwrap();
        release_default
            .send((
                200,
                serde_json::to_vec(&ProcessAnswer {
                    exit: Some(0),
                    millis: 15,
                    out: vec!["OK".into()],
                    err: vec![],
                    tree: None,
                    fence: None,
                    refused: None,
                    admitted: None,
                })
                .unwrap(),
            ))
            .unwrap();
        let default_done = poll_until_terminal(
            &mut mcp,
            default_created["result"]["taskId"].as_str().unwrap(),
        );
        assert_eq!(
            default_done["result"]["status"], "completed",
            "{default_done}"
        );
        assert_eq!(default_done["result"]["result"]["isError"], false);

        // Owner overrides talk.lead.defaults mcp.poll_ms -> honoured on create and poll as advice.
        let mut defaults = owner_call(
            &lab.socket,
            &lab.place,
            "setting.read",
            json!("talk.lead.defaults"),
        )["value"]
            .clone();
        defaults["Map"]["mcp"]["Map"]["poll_ms"] = json!({"Int": 2_500});
        owner_call(
            &lab.socket,
            &lab.place,
            "setting.set",
            json!({"key": "talk.lead.defaults", "place": "Vault", "value": defaults}),
        );

        let before_count = lab.port.request_count();
        let (arrived, release) = lab.port.push_gated();
        let run_req = program_run_params(
            "work-restart",
            "run-secret-cmd --flag",
            "ALL_PASSED",
            Some("call-restart"),
        );
        let created = mcp.ask(&july(20, "tools/call", run_req.clone(), true));
        let task = &created["result"];
        let task_id = task["taskId"].as_str().unwrap().to_string();
        assert_working_has_no_result_keys(task);
        assert_eq!(task["ttlMs"], Value::Null, "{task}");
        assert_eq!(task["pollIntervalMs"], 2_500, "{task}");
        assert!(task["createdAt"].as_str().is_some_and(|s| s.ends_with('Z')));
        assert!(
            task["lastUpdatedAt"]
                .as_str()
                .is_some_and(|s| s.ends_with('Z'))
        );
        for forbidden in [
            "/disposable/secret/worktree/path",
            "run-secret-cmd",
            "BEARER_TOKEN_XYZ",
            "TOP_SECRET_ENV",
        ] {
            assert!(
                !task_id.contains(forbidden),
                "taskId leaked {forbidden}: {task_id}"
            );
        }

        // Wait until the single outside process request arrives.
        let seen_req = arrived.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(seen_req.command, "run-secret-cmd --flag");
        assert_eq!(lab.port.request_count(), before_count + 1);

        // Replaying the same named call + same args returns the same taskId and dispatches no second act.
        let replayed = mcp.ask(&july(21, "tools/call", run_req, true));
        assert_eq!(replayed["result"]["taskId"], task_id, "{replayed}");
        assert_eq!(lab.port.request_count(), before_count + 1);

        // Rapid polling faster than pollIntervalMs succeeds (advice, never a door rate limit).
        for id in 22..=24 {
            let polled = mcp.ask(&july(id, "tasks/get", json!({"taskId": task_id}), true));
            assert_working_has_no_result_keys(&polled["result"]);
            assert_eq!(polled["result"]["pollIntervalMs"], 2_500);
            assert_eq!(polled["result"]["ttlMs"], Value::Null);
        }

        // tasks/update as verified owner rejects unsolicited input without writing anything.
        let updated = mcp.ask(&july(
            25,
            "tasks/update",
            json!({"taskId": task_id, "inputResponses": {"k": {"action": "accept"}}}),
            true,
        ));
        assert_eq!(updated["error"]["code"], -32602, "{updated}");
        assert_ne!(updated["error"]["message"], "Task not found", "{updated}");

        // tasks/cancel acknowledges cooperatively with NO pretend stop: status stays working.
        let cancelled = mcp.ask(&july(26, "tasks/cancel", json!({"taskId": task_id}), true));
        assert_eq!(
            cancelled["result"],
            json!({"resultType": "complete"}),
            "{cancelled}"
        );
        let after_cancel = mcp.ask(&july(27, "tasks/get", json!({"taskId": task_id}), true));
        assert_working_has_no_result_keys(&after_cancel["result"]);

        // Full MCP server process restart: kill old server, spawn fresh process, continue polling!
        drop(mcp);
        let mut restarted = Mcp::start(&lab.socket, &lab.alice.folder, &lab.place, home.path());
        let still_working = restarted.ask(&july(30, "tasks/get", json!({"taskId": task_id}), true));
        assert_working_has_no_result_keys(&still_working["result"]);
        assert_eq!(still_working["result"]["pollIntervalMs"], 2_500);

        // Release the process with secret stdout/stderr and expected output -> completed!
        release
            .send((
                200,
                serde_json::to_vec(&ProcessAnswer {
                    exit: Some(0),
                    millis: 42,
                    out: vec!["LEAKY_STDOUT_SECRET".into(), "ALL_PASSED".into()],
                    err: vec!["LEAKY_STDERR_SECRET".into()],
                    tree: None,
                    fence: None,
                    refused: None,
                    admitted: None,
                })
                .unwrap(),
            ))
            .unwrap();

        let completed = poll_until_terminal(&mut restarted, &task_id);
        let done_task = &completed["result"];
        assert_eq!(done_task["status"], "completed", "{completed}");
        assert_eq!(done_task["ttlMs"], Value::Null);
        assert_eq!(done_task["result"]["isError"], false, "{completed}");
        let structured = &done_task["result"]["structuredContent"];
        assert_eq!(structured["work"], "work-restart");
        assert_eq!(structured["exit"], 0);
        assert_eq!(structured["passed"], true);
        assert_eq!(structured["reads"], "done command passed");
        assert!(structured["receipt"].is_string());
        let serialized = completed.to_string();
        for secret in [
            "LEAKY_STDOUT_SECRET",
            "LEAKY_STDERR_SECRET",
            "BEARER_TOKEN_XYZ",
            "/disposable/secret/worktree/path",
            "run-secret-cmd",
        ] {
            assert!(
                !serialized.contains(secret),
                "leaked {secret}: {serialized}"
            );
        }

        // Non-zero exit Ended -> status: completed with result.isError == true and exit code.
        lab.port.push_answer(ProcessAnswer {
            exit: Some(7),
            millis: 19,
            out: vec!["FAIL_STDOUT_SECRET".into()],
            err: vec!["FAIL_STDERR_SECRET".into()],
            tree: None,
            fence: None,
            refused: None,
            admitted: None,
        });
        let nonzero = restarted.ask(&july(
            40,
            "tools/call",
            program_run_params("work-nonzero", "false", "OK", Some("call-nonzero")),
            true,
        ));
        let nonzero_id = nonzero["result"]["taskId"].as_str().unwrap().to_string();
        let nonzero_done = poll_until_terminal(&mut restarted, &nonzero_id);
        assert_eq!(
            nonzero_done["result"]["status"], "completed",
            "{nonzero_done}"
        );
        assert_eq!(nonzero_done["result"]["result"]["isError"], true);
        assert_eq!(
            nonzero_done["result"]["result"]["structuredContent"]["exit"],
            7
        );
        assert_eq!(
            nonzero_done["result"]["result"]["structuredContent"]["reads"],
            "exited 7"
        );
        assert!(!nonzero_done.to_string().contains("FAIL_STDOUT_SECRET"));
        assert!(!nonzero_done.to_string().contains("FAIL_STDERR_SECRET"));

        // Cut (HTTP 500) -> status: failed, never completed, never automatically resent.
        let before_cut = lab.port.request_count();
        lab.port.push_status(500, b"boom");
        let cut_created = restarted.ask(&july(
            41,
            "tools/call",
            program_run_params("work-cut", "echo cut", "OK", Some("call-cut")),
            true,
        ));
        let cut_id = cut_created["result"]["taskId"]
            .as_str()
            .unwrap()
            .to_string();
        let cut_done = poll_until_terminal(&mut restarted, &cut_id);
        assert_eq!(cut_done["result"]["status"], "failed", "{cut_done}");
        assert!(cut_done["result"]["error"]["code"].is_i64());
        assert!(cut_done["result"].get("result").is_none());
        assert_eq!(lab.port.request_count(), before_cut + 1);

        // Terminal transport failure (HTTP 400 -> gate.send_failed) -> status: failed, never resent.
        let before_400 = lab.port.request_count();
        lab.port.push_status(400, b"bad");
        let bad_created = restarted.ask(&july(
            42,
            "tools/call",
            program_run_params("work-send-fail", "echo fail", "OK", Some("call-send-fail")),
            true,
        ));
        let bad_id = bad_created["result"]["taskId"]
            .as_str()
            .unwrap()
            .to_string();
        let bad_done = poll_until_terminal(&mut restarted, &bad_id);
        assert_eq!(bad_done["result"]["status"], "failed", "{bad_done}");
        assert!(bad_done["result"]["error"]["code"].is_i64());
        assert!(bad_done["result"].get("result").is_none());
        assert_eq!(lab.port.request_count(), before_400 + 1);
    });
}

#[test]
fn receipt_not_latest_and_not_authority() {
    with_lab(true, |lab| {
        let home = tempfile::tempdir().unwrap();
        let mut alice = Mcp::start(&lab.socket, &lab.alice.folder, &lab.place, home.path());
        let mut bob = Mcp::start(&lab.socket, &lab.bob.folder, &lab.place, home.path());

        // Two runs under the SAME work id: run 1 fails (exit 7), run 2 passes (exit 0).
        lab.port.push_answer(ProcessAnswer {
            exit: Some(7),
            millis: 10,
            out: vec!["TRY_ONE_STDOUT".into()],
            err: vec![],
            tree: None,
            fence: None,
            refused: None,
            admitted: None,
        });
        let run1 = alice.ask(&july(
            1,
            "tools/call",
            program_run_params("shared-work", "try-1", "PASS", Some("call-try-1")),
            true,
        ));
        let tid1 = run1["result"]["taskId"].as_str().unwrap().to_string();
        let done1 = poll_until_terminal(&mut alice, &tid1);
        assert_eq!(done1["result"]["status"], "completed", "{done1}");

        lab.port.push_answer(ProcessAnswer {
            exit: Some(0),
            millis: 12,
            out: vec!["TRY_TWO_STDOUT".into(), "PASS".into()],
            err: vec![],
            tree: None,
            fence: None,
            refused: None,
            admitted: None,
        });
        let run2 = alice.ask(&july(
            2,
            "tools/call",
            program_run_params("shared-work", "try-2", "PASS", Some("call-try-2")),
            true,
        ));
        let tid2 = run2["result"]["taskId"].as_str().unwrap().to_string();
        assert_ne!(tid1, tid2);
        let done2 = poll_until_terminal(&mut alice, &tid2);
        assert_eq!(done2["result"]["status"], "completed", "{done2}");

        // Polling tid1 AFTER run 2 still returns run 1 (exit 7, number 1), NEVER latest (run 2)!
        let poll1 = alice.ask(&july(3, "tasks/get", json!({"taskId": tid1}), true));
        let poll2 = alice.ask(&july(4, "tasks/get", json!({"taskId": tid2}), true));
        assert_eq!(poll1["result"]["result"]["isError"], true, "{poll1}");
        assert_eq!(poll1["result"]["result"]["structuredContent"]["exit"], 7);
        assert_eq!(poll1["result"]["result"]["structuredContent"]["number"], 1);
        assert_eq!(poll2["result"]["result"]["isError"], false, "{poll2}");
        assert_eq!(poll2["result"]["result"]["structuredContent"]["exit"], 0);
        assert_eq!(poll2["result"]["result"]["structuredContent"]["number"], 2);
        assert_ne!(
            poll1["result"]["result"]["structuredContent"]["receipt"],
            poll2["result"]["result"]["structuredContent"]["receipt"]
        );
        for leaked in ["TRY_ONE_STDOUT", "TRY_TWO_STDOUT"] {
            assert!(!poll1.to_string().contains(leaked));
            assert!(!poll2.to_string().contains(leaked));
        }

        // Bob also creates a task of his own (for the non-declaring -32021 cross-seat check).
        lab.port.push_answer(ProcessAnswer {
            exit: Some(0),
            millis: 5,
            out: vec!["PASS".into()],
            err: vec![],
            tree: None,
            fence: None,
            refused: None,
            admitted: None,
        });
        let bob_run = bob.ask(&july(
            5,
            "tools/call",
            program_run_params("bob-work", "bob-cmd", "PASS", Some("bob-call-1")),
            true,
        ));
        let bob_tid = bob_run["result"]["taskId"].as_str().unwrap().to_string();
        let _ = poll_until_terminal(&mut bob, &bob_tid);

        // Design 18:52 must-show (a): non-declaring 2026-07-28 requests to tasks/get, tasks/update,
        // tasks/cancel get identical -32021 naming io.modelcontextprotocol/tasks for own, other, bogus.
        for (method, extra) in [
            ("tasks/get", json!({})),
            (
                "tasks/update",
                json!({"inputResponses": {"k": {"action": "accept"}}}),
            ),
            ("tasks/cancel", json!({})),
        ] {
            let mut results = Vec::new();
            for (idx, id) in [tid1.as_str(), bob_tid.as_str(), "bogus-id"]
                .iter()
                .enumerate()
            {
                let mut params = extra.clone();
                params["taskId"] = json!(id);
                let reply = alice.ask(&july(10 + idx as u64, method, params, false));
                assert_eq!(reply["error"]["code"], -32021, "{method} {id}: {reply}");
                assert_eq!(
                    reply["error"]["data"]["requiredCapabilities"]["extensions"][TASKS_EXT],
                    json!({})
                );
                assert!(
                    reply["error"]["message"]
                        .as_str()
                        .is_some_and(|m| m.contains(TASKS_EXT)),
                    "{reply}"
                );
                results.push(reply["error"].clone());
            }
            assert_eq!(results[0], results[1], "{method}: own vs other seat");
            assert_eq!(results[0], results[2], "{method}: own vs bogus");
        }

        // Design 18:52 must-show (b): envelope-less tasks/get, tasks/update, tasks/cancel stay legacy.
        for (idx, method) in ["tasks/get", "tasks/update", "tasks/cancel"]
            .iter()
            .enumerate()
        {
            let legacy = json!({
                "jsonrpc": "2.0",
                "id": 20 + idx as u64,
                "method": method,
                "params": {"taskId": tid1},
            });
            let reply = alice.ask(&legacy);
            assert_eq!(reply["error"]["code"], -32601, "{method}: {reply}");
            assert_eq!(
                reply["error"]["message"],
                format!(
                    "no method {method} here: this server answers initialize, ping, tools/list and tools/call"
                )
            );
        }

        // Bob holds program.receipts at the SAME place (verify directly!) yet gets the exact same
        // missing-task error for Alice's tid1 as for a bogus id on get, update, and cancel!
        let bob_can_read = bob.ask(&july(
            30,
            "tools/call",
            json!({"name": "program_receipts", "arguments": {"args": "shared-work"}}),
            true,
        ));
        assert_eq!(bob_can_read["result"]["isError"], false, "{bob_can_read}");
        assert!(
            bob_can_read["result"]["structuredContent"]["output"]
                .as_array()
                .is_some_and(|rows| rows.len() >= 2),
            "Bob really holds program.receipts at the same place: {bob_can_read}"
        );
        for (method, extra) in [
            ("tasks/get", json!({})),
            (
                "tasks/update",
                json!({"inputResponses": {"k": {"action": "accept"}}}),
            ),
            ("tasks/cancel", json!({})),
        ] {
            let mut p_alice = extra.clone();
            p_alice["taskId"] = json!(tid1);
            let mut p_bogus = extra.clone();
            p_bogus["taskId"] = json!("totally-missing");
            let r_alice = bob.ask(&july(31, method, p_alice, true));
            let r_bogus = bob.ask(&july(32, method, p_bogus, true));
            assert_eq!(r_alice["error"]["code"], -32602, "{method}: {r_alice}");
            assert_eq!(
                r_alice["error"], r_bogus["error"],
                "{method}: cross-seat vs bogus"
            );
        }

        // Tampered taskId and wrong --place return the exact same missing-task error.
        let bogus_err =
            alice.ask(&july(40, "tasks/get", json!({"taskId": "bogus"}), true))["error"].clone();
        let mut tampered = tid1.clone();
        let last = tampered.pop().unwrap();
        tampered.push(if last == '0' { '1' } else { '0' });
        let tampered_err =
            alice.ask(&july(41, "tasks/get", json!({"taskId": tampered}), true))["error"].clone();
        assert_eq!(tampered_err, bogus_err);

        let mut alice_other_place = Mcp::start(
            &lab.socket,
            &lab.alice.folder,
            &lab.other_place,
            home.path(),
        );
        let wrong_place_err =
            alice_other_place.ask(&july(42, "tasks/get", json!({"taskId": tid1}), true))["error"]
                .clone();
        assert_eq!(wrong_place_err, bogus_err);
        drop(alice_other_place);

        // Ineligible calls keep ordinary handles unchanged:
        // (1) Unnegotiated (no tasks extension declared)
        lab.port.push_answer(ProcessAnswer {
            exit: Some(0),
            millis: 5,
            out: vec!["OK".into()],
            err: vec![],
            tree: None,
            fence: None,
            refused: None,
            admitted: None,
        });
        let unneg = alice.ask(&july(
            50,
            "tools/call",
            program_run_params("work-unneg", "echo unneg", "OK", Some("call-unneg")),
            false,
        ));
        assert!(unneg["result"].get("taskId").is_none(), "{unneg}");
        assert_eq!(
            unneg["result"]["structuredContent"]["output"]["work"],
            "work-unneg"
        );

        // (2) Keyless / unnamed call (no `call` field) even with add-on declared
        lab.port.push_answer(ProcessAnswer {
            exit: Some(0),
            millis: 5,
            out: vec!["OK".into()],
            err: vec![],
            tree: None,
            fence: None,
            refused: None,
            admitted: None,
        });
        let keyless = alice.ask(&july(
            51,
            "tools/call",
            program_run_params("work-keyless", "echo keyless", "OK", None),
            true,
        ));
        assert!(keyless["result"].get("taskId").is_none(), "{keyless}");
        assert_eq!(
            keyless["result"]["structuredContent"]["output"]["work"],
            "work-keyless"
        );

        // (3) Seat without program.receipts read support (Carol holds program.run + READ only)
        let mut carol = Mcp::start(
            &lab.socket,
            &lab.carol_run_only.folder,
            &lab.place,
            home.path(),
        );
        lab.port.push_answer(ProcessAnswer {
            exit: Some(0),
            millis: 5,
            out: vec!["OK".into()],
            err: vec![],
            tree: None,
            fence: None,
            refused: None,
            admitted: None,
        });
        let no_read = carol.ask(&july(
            52,
            "tools/call",
            program_run_params("work-no-read", "echo carol", "OK", Some("call-carol")),
            true,
        ));
        assert!(no_read["result"].get("taskId").is_none(), "{no_read}");
        assert_eq!(
            no_read["result"]["structuredContent"]["output"]["work"],
            "work-no-read"
        );
        drop(carol);

        // (4) Explicit place override different from server's fixed --place
        lab.port.push_answer(ProcessAnswer {
            exit: Some(0),
            millis: 5,
            out: vec!["OK".into()],
            err: vec![],
            tree: None,
            fence: None,
            refused: None,
            admitted: None,
        });
        let mut overridden_place = program_run_params(
            "work-other-place",
            "echo other-place",
            "OK",
            Some("call-other-place"),
        );
        overridden_place["arguments"]["place"] = json!(lab.other_place);
        let not_fixed = alice.ask(&july(53, "tools/call", overridden_place, true));
        assert!(not_fixed["result"].get("taskId").is_none(), "{not_fixed}");
        assert_eq!(
            not_fixed["result"]["structuredContent"]["output"]["work"],
            "work-other-place"
        );

        // (5) Accepted write whose follow-up program.receipts read fails is NOT dispatched again!
        // Wait for the 7 earlier runs in this test to reach the mock process port first.
        let settle = Instant::now();
        while lab.port.request_count() < 7 {
            assert!(settle.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(10));
        }
        let before_proxy = lab.port.request_count();
        lab.port.push_answer(ProcessAnswer {
            exit: Some(0),
            millis: 5,
            out: vec!["OK".into()],
            err: vec![],
            tree: None,
            fence: None,
            refused: None,
            admitted: None,
        });
        let proxy_dir = tempfile::tempdir().unwrap();
        let proxy_socket = proxy_dir.path().join("proxy-door");
        let proxy_stop = Arc::new(AtomicBool::new(false));
        let proxy_run_calls = Arc::new(AtomicUsize::new(0));
        let real_socket = lab.socket.clone();
        let p_socket = proxy_socket.clone();
        let p_stop = proxy_stop.clone();
        let p_runs = proxy_run_calls.clone();
        let proxy_thread = thread::spawn(move || {
            let listener = UnixListener::bind(&p_socket).unwrap();
            listener.set_nonblocking(true).unwrap();
            while !p_stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut client, _)) => {
                        let _ = client.set_read_timeout(Some(Duration::from_secs(5)));
                        let _ = client.set_write_timeout(Some(Duration::from_secs(5)));
                        let mut line = String::new();
                        if BufReader::new(&client)
                            .read_line(&mut line)
                            .ok()
                            .filter(|&n| n > 0)
                            .is_none()
                            || line.trim().is_empty()
                        {
                            continue;
                        }
                        let parsed: Value = serde_json::from_str(&line).unwrap_or(Value::Null);
                        if parsed["method"] == "call" && parsed["params"]["verb"] == "program.run" {
                            p_runs.fetch_add(1, Ordering::SeqCst);
                        }
                        if parsed["method"] == "call"
                            && parsed["params"]["verb"] == "program.receipts"
                        {
                            let err = json!({
                                "jsonrpc": "2.0",
                                "id": parsed["id"],
                                "error": {"code": -32000, "message": "simulated follow-up read failure"}
                            });
                            let _ = writeln!(client, "{err}");
                            let _ = client.flush();
                            continue;
                        }
                        if let Ok(mut upstream) = UnixStream::connect(&real_socket) {
                            let _ = upstream.set_read_timeout(Some(Duration::from_secs(5)));
                            let _ = upstream.set_write_timeout(Some(Duration::from_secs(5)));
                            let _ = upstream.write_all(line.as_bytes());
                            let _ = upstream.flush();
                            let mut reply = String::new();
                            if BufReader::new(&upstream).read_line(&mut reply).is_ok() {
                                let _ = client.write_all(reply.as_bytes());
                                let _ = client.flush();
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });
        let mut proxied = Mcp::start(&proxy_socket, &lab.alice.folder, &lab.place, home.path());
        let accepted_no_wrap = proxied.ask(&july(
            54,
            "tools/call",
            program_run_params("work-followup-fail", "echo once", "OK", Some("call-once")),
            true,
        ));
        drop(proxied);
        proxy_stop.store(true, Ordering::SeqCst);
        let _ = proxy_thread.join();
        assert!(
            accepted_no_wrap["result"].get("taskId").is_none(),
            "failed follow-up read must not emit unresolvable taskId: {accepted_no_wrap}"
        );
        assert_eq!(
            accepted_no_wrap["result"]["structuredContent"]["answer"], "done",
            "{accepted_no_wrap}"
        );
        assert_eq!(
            accepted_no_wrap["result"]["structuredContent"]["output"]["work"],
            "work-followup-fail"
        );
        // Wait briefly for the single outside HTTP request to settle and assert it ran once only.
        let wait_start = Instant::now();
        while lab.port.request_count() < before_proxy + 1 {
            assert!(wait_start.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(100));
        assert_eq!(
            proxy_run_calls.load(Ordering::SeqCst),
            1,
            "program.run must be dispatched once even when follow-up read fails"
        );
        assert_eq!(
            lab.port.request_count(),
            before_proxy + 1,
            "accepted write must never be dispatched again"
        );

        // (6) Owner removes `mcp` from talk.lead.defaults -> no hard-coded 5000, stays ordinary handle!
        let saved_defaults = owner_call(
            &lab.socket,
            &lab.place,
            "setting.read",
            json!("talk.lead.defaults"),
        )["value"]
            .clone();
        let mut without_mcp = saved_defaults.clone();
        without_mcp["Map"].as_object_mut().unwrap().remove("mcp");
        owner_call(
            &lab.socket,
            &lab.place,
            "setting.set",
            json!({"key": "talk.lead.defaults", "place": "Vault", "value": without_mcp}),
        );
        lab.port.push_answer(ProcessAnswer {
            exit: Some(0),
            millis: 5,
            out: vec!["OK".into()],
            err: vec![],
            tree: None,
            fence: None,
            refused: None,
            admitted: None,
        });
        let no_cadence = alice.ask(&july(
            55,
            "tools/call",
            program_run_params(
                "work-no-cadence",
                "echo no-cadence",
                "OK",
                Some("call-no-cadence"),
            ),
            true,
        ));
        assert!(no_cadence["result"].get("taskId").is_none(), "{no_cadence}");
        assert_eq!(
            no_cadence["result"]["structuredContent"]["output"]["work"],
            "work-no-cadence"
        );
        owner_call(
            &lab.socket,
            &lab.place,
            "setting.set",
            json!({"key": "talk.lead.defaults", "place": "Vault", "value": saved_defaults}),
        );

        // Revoking Alice's standing grants cuts off live release immediately with identical missing-task error!
        let shown = owner_call(&lab.socket, &lab.place, "grant.show", Value::Null);
        let alice_hex = lab.alice.person.to_hex();
        for pair in shown["grants"].as_array().unwrap() {
            if pair[0]["holder"]["id"] == alice_hex && pair[1] == "Standing" {
                owner_call(
                    &lab.socket,
                    &lab.place,
                    "grant.take_back",
                    json!({"grant": pair[0]["id"]}),
                );
            }
        }
        for (method, extra) in [
            ("tasks/get", json!({})),
            (
                "tasks/update",
                json!({"inputResponses": {"k": {"action": "accept"}}}),
            ),
            ("tasks/cancel", json!({})),
        ] {
            let mut params = extra.clone();
            params["taskId"] = json!(tid1);
            let revoked = alice.ask(&july(60, method, params, true));
            assert_eq!(
                revoked["error"], bogus_err,
                "{method}: revoked grant must match missing-task answer"
            );
        }
    });

    // Held act is NEVER wrapped as a task: roleless runner holds RUN+RECEIPTS+READ, so pre-dispatch
    // eligibility passes, the Gate holds program.run, and the MCP server returns the ordinary held answer.
    with_lab(false, |lab| {
        let home = tempfile::tempdir().unwrap();
        let mut dave = Mcp::start(
            &lab.socket,
            &lab.dave_roleless.folder,
            &lab.place,
            home.path(),
        );
        let held = dave.ask(&july(
            70,
            "tools/call",
            program_run_params("work-held", "echo held", "OK", Some("call-held")),
            true,
        ));
        assert!(held["result"].get("taskId").is_none(), "{held}");
        assert_eq!(held["result"]["isError"], false, "{held}");
        assert_eq!(
            held["result"]["structuredContent"]["answer"], "held",
            "{held}"
        );
        assert_eq!(lab.port.request_count(), 0);
    });
}

fn assert_task_timestamps(reply: &Value, status: &str, created: &str, updated: &str) {
    assert!(reply.get("error").is_none(), "unexpected error: {reply}");
    assert_eq!(reply["result"]["status"], status, "{reply}");
    assert_eq!(reply["result"]["createdAt"], created, "{reply}");
    assert_eq!(reply["result"]["lastUpdatedAt"], updated, "{reply}");
}

fn assert_uniform_missing(reply: &Value, expected_error: &Value, context: &str) {
    assert!(
        reply.get("result").is_none(),
        "{context}: error reply must carry no result: {reply}"
    );
    assert_eq!(reply["error"]["code"], -32602, "{context}: {reply}");
    assert_eq!(reply["error"], *expected_error, "{context}: {reply}");
}

fn tamper_locator_variants(task_id: &str) -> Vec<String> {
    let parts: Vec<&str> = task_id.split('.').collect();
    let mut variants = Vec::new();
    for idx in 0..parts.len() {
        let mut mutated = parts.clone();
        let mut seg = mutated[idx].to_string();
        if let Some(last) = seg.pop() {
            seg.push(if last == '0' { '1' } else { '0' });
        }
        mutated[idx] = &seg;
        variants.push(mutated.join("."));
    }
    if let Some((prefix, _)) = task_id.rsplit_once('.') {
        variants.push(prefix.to_string());
    }
    variants.push(format!("{task_id}.00"));
    variants
}

fn assert_cut_timestamps_stable(lab: &Lab<'_>, home: &Path, mcp: &mut Mcp) {
    let (arrived, release) = lab.port.push_gated();
    let cut_req = program_run_params(
        "work-cut-time",
        "echo cut-time",
        "OK",
        Some("call-cut-time"),
    );
    let created = mcp.ask(&july(200, "tools/call", cut_req, true));
    let task = &created["result"];
    assert_working_has_no_result_keys(task);
    let cut_id = task["taskId"].as_str().unwrap().to_string();
    let cut_created = task["createdAt"].as_str().unwrap().to_string();
    let cut_working_updated = task["lastUpdatedAt"].as_str().unwrap().to_string();
    assert_eq!(cut_working_updated, cut_created, "{created}");

    let _ = arrived.recv_timeout(Duration::from_secs(10)).unwrap();
    lab.machine.later(5_000);
    let working_poll = mcp.ask(&july(201, "tasks/get", json!({"taskId": cut_id}), true));
    assert_task_timestamps(&working_poll, "working", &cut_created, &cut_working_updated);

    release.send((500, b"boom".to_vec())).unwrap();
    let failed = poll_until_terminal(mcp, &cut_id);
    assert_eq!(failed["result"]["status"], "failed", "{failed}");
    let failed_updated = failed["result"]["lastUpdatedAt"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(failed["result"]["createdAt"], cut_created, "{failed}");
    assert!(
        failed_updated.as_str() >= cut_working_updated.as_str(),
        "failed lastUpdatedAt must not precede working: {failed}"
    );

    lab.machine.later(20_000);
    let failed_poll = mcp.ask(&july(202, "tasks/get", json!({"taskId": cut_id}), true));
    assert_task_timestamps(&failed_poll, "failed", &cut_created, &failed_updated);

    let mut restarted = Mcp::start(&lab.socket, &lab.alice.folder, &lab.place, home);
    lab.machine.later(20_000);
    let failed_after_restart =
        restarted.ask(&july(203, "tasks/get", json!({"taskId": cut_id}), true));
    assert_task_timestamps(
        &failed_after_restart,
        "failed",
        &cut_created,
        &failed_updated,
    );
}

fn assert_tampered_locators_refused(lab: &Lab<'_>, home: &Path, alice: &mut Mcp, task_id: &str) {
    let bogus = alice.ask(&july(300, "tasks/get", json!({"taskId": "bogus"}), true));
    assert!(bogus.get("result").is_none(), "{bogus}");
    assert_eq!(bogus["error"]["code"], -32602, "{bogus}");
    let bogus_err = bogus["error"].clone();

    let variants = tamper_locator_variants(task_id);
    for (idx, tampered) in variants.iter().enumerate() {
        let reply = alice.ask(&july(
            310 + idx as u64,
            "tasks/get",
            json!({"taskId": tampered}),
            true,
        ));
        assert_uniform_missing(&reply, &bogus_err, &format!("tampered[{idx}]"));
    }

    let mut bob = Mcp::start(&lab.socket, &lab.bob.folder, &lab.place, home);
    let bob_valid = bob.ask(&july(350, "tasks/get", json!({"taskId": task_id}), true));
    assert_uniform_missing(&bob_valid, &bogus_err, "cross-seat valid");
    let bob_tampered = bob.ask(&july(
        351,
        "tasks/get",
        json!({"taskId": variants[0]}),
        true,
    ));
    assert_uniform_missing(&bob_tampered, &bogus_err, "cross-seat tampered");

    let mut other = Mcp::start(&lab.socket, &lab.alice.folder, &lab.other_place, home);
    let wrong_place = other.ask(&july(360, "tasks/get", json!({"taskId": task_id}), true));
    assert_uniform_missing(&wrong_place, &bogus_err, "wrong-place valid");
}

#[test]
fn task_timestamps_stay_stable_across_polls_and_restart() {
    with_lab(true, |lab| {
        let home = tempfile::tempdir().unwrap();
        let mut mcp = Mcp::start(&lab.socket, &lab.alice.folder, &lab.place, home.path());

        let before_count = lab.port.request_count();
        let (arrived, release) = lab.port.push_gated();
        let run_req = program_run_params(
            "work-timestamps",
            "echo timestamps",
            "OK",
            Some("call-timestamps"),
        );
        let created = mcp.ask(&july(1, "tools/call", run_req.clone(), true));
        let task = &created["result"];
        assert_working_has_no_result_keys(task);
        let task_id = task["taskId"].as_str().unwrap().to_string();
        let created_at = task["createdAt"].as_str().unwrap().to_string();
        let working_updated = task["lastUpdatedAt"].as_str().unwrap().to_string();
        assert!(created_at.ends_with('Z'), "{created}");
        assert_eq!(working_updated, created_at, "{created}");

        let _ = arrived.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(lab.port.request_count(), before_count + 1);

        // Polls while still working after door clock advances keep both timestamps byte-identical.
        lab.machine.later(5_000);
        let working_poll_1 = mcp.ask(&july(2, "tasks/get", json!({"taskId": task_id}), true));
        assert_task_timestamps(&working_poll_1, "working", &created_at, &working_updated);

        lab.machine.later(7_500);
        let working_poll_2 = mcp.ask(&july(3, "tasks/get", json!({"taskId": task_id}), true));
        assert_task_timestamps(&working_poll_2, "working", &created_at, &working_updated);

        // Restarting the MCP server process preserves exact working timestamps across clock ticks.
        drop(mcp);
        let mut mcp = Mcp::start(&lab.socket, &lab.alice.folder, &lab.place, home.path());
        lab.machine.later(12_000);
        let working_after_restart =
            mcp.ask(&july(4, "tasks/get", json!({"taskId": task_id}), true));
        assert_task_timestamps(
            &working_after_restart,
            "working",
            &created_at,
            &working_updated,
        );

        // Replaying the same named call after clock progression keeps the same taskId & timestamps.
        let replayed = mcp.ask(&july(5, "tools/call", run_req, true));
        assert_eq!(replayed["result"]["taskId"], task_id, "{replayed}");
        assert_task_timestamps(&replayed, "working", &created_at, &working_updated);
        assert_eq!(lab.port.request_count(), before_count + 1);

        // Transition to completed: createdAt stays exact, lastUpdatedAt advances once and freezes.
        release
            .send((
                200,
                serde_json::to_vec(&ProcessAnswer {
                    exit: Some(0),
                    millis: 42,
                    out: vec!["OK".into()],
                    err: vec![],
                    tree: None,
                    fence: None,
                    refused: None,
                    admitted: None,
                })
                .unwrap(),
            ))
            .unwrap();
        let completed = poll_until_terminal(&mut mcp, &task_id);
        assert_eq!(completed["result"]["status"], "completed", "{completed}");
        assert_eq!(completed["result"]["createdAt"], created_at, "{completed}");
        let completed_updated = completed["result"]["lastUpdatedAt"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            completed_updated.as_str() >= working_updated.as_str(),
            "completed lastUpdatedAt must not precede working: {completed}"
        );
        assert_ne!(
            completed_updated, working_updated,
            "nonzero run millis should advance lastUpdatedAt on completion: {completed}"
        );

        lab.machine.later(15_000);
        let done_poll_1 = mcp.ask(&july(6, "tasks/get", json!({"taskId": task_id}), true));
        assert_task_timestamps(&done_poll_1, "completed", &created_at, &completed_updated);

        lab.machine.later(25_000);
        let done_poll_2 = mcp.ask(&july(7, "tasks/get", json!({"taskId": task_id}), true));
        assert_task_timestamps(&done_poll_2, "completed", &created_at, &completed_updated);

        drop(mcp);
        let mut mcp = Mcp::start(&lab.socket, &lab.alice.folder, &lab.place, home.path());
        lab.machine.later(30_000);
        let done_after_restart = mcp.ask(&july(8, "tasks/get", json!({"taskId": task_id}), true));
        assert_task_timestamps(
            &done_after_restart,
            "completed",
            &created_at,
            &completed_updated,
        );

        assert_cut_timestamps_stable(lab, home.path(), &mut mcp);
        assert_tampered_locators_refused(lab, home.path(), &mut mcp, &task_id);
    });
}
