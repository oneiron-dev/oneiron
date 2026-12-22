//! MCP 2026-07-28 beside the legacy revisions on one stdio pipe of the `oneiron mcp` server (row
//! mcp-version-on-each-request): each message decides its own revision, nothing is kept between
//! messages, a legacy message gets today's legacy answer byte for byte, and the reply budget counts
//! the line as the revision of the request sends it.
use core_gate::core_body::part_b::people;
use core_pack_api::decls::grant::{Holder, Reach, powers, roles};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use host_home as _;
use host_node::door::{self, OwnKey};
use host_node::forms::Forms;
use host_node::hook;
use pack_tasks::forms::CreateArgs;
use proofs_host::{Build, Vault};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

const REVISION: &str = "2026-07-28";

/// The discriminator a completed result of this revision carries, as it is sent.
const DISCRIMINATOR: &str = r#","resultType":"complete""#;

fn build() -> Build {
    Build::default()
        .with_pack(
            pack_context_board::declaration(),
            pack_context_board::body(),
        )
        .with_pack(pack_tasks::declaration(), pack_tasks::body())
}

struct Seat {
    folder: PathBuf,
    socket: PathBuf,
    place: Place,
}

impl Drop for Seat {
    fn drop(&mut self) {
        let _ = door::ask(&self.socket, "stop", &json!({}));
    }
}

fn enrol(v: &mut Vault, folder: &Path, place: Place) {
    let invite = people::InviteArgs {
        kind: PersonKind::Human,
        label: "Pipe".into(),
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
    v.give(
        Holder::person(invited.person),
        Some(roles::MEMBER),
        &[],
        Reach::At(place),
    );
    // its catalogue read with no place named: the verbs it may read anywhere
    v.give(
        Holder::person(invited.person),
        None,
        &[powers::READ],
        Reach::Vault,
    );
    let vault = v.host().gate().open_report().unwrap().vault;
    let args = OwnKey::make(folder)
        .unwrap()
        .enrol_args(vault, invited.person);
    let answer = v.owner_answer(people::ENROL_KEY, &args, place);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
}

/// A real door with the tasks and the board, and a seat of it with its key.
fn with_seat(test: impl FnOnce(&Seat)) {
    let mut v = Vault::open(build());
    v.install(&pack_context_board::declaration());
    v.install(&pack_tasks::declaration());
    v.never_ask_for_reversible_work();
    let place = serde_json::from_str(&door::new_world_place()).unwrap();
    let folder = v.machine.folder().join("pipe");
    enrol(&mut v, &folder, place);
    v.close();
    let machine = v.machine;
    let socket = machine.folder().join("door");
    thread::scope(|s| {
        let server = s.spawn(|| {
            let mut opening = machine.opening();
            let b = build();
            opening.compiled = b.compiled;
            opening.bodies = b.bodies;
            opening.forms = vec![pack_context_board::forms, pack_tasks::forms];
            proofs_host::open(opening).serve(&socket).unwrap();
        });
        let at = Instant::now();
        while UnixStream::connect(&socket).is_err() {
            assert!(!server.is_finished() && at.elapsed() < Duration::from_secs(20));
            thread::yield_now();
        }
        test(&Seat {
            folder,
            place,
            socket: socket.clone(),
        });
    });
}

/// A door that speaks the node's Unix JSON-RPC and nothing more: `beat`, and `call`, which gives
/// `output` for every verb (an empty listing for `pack.list_verbs`). It counts its connections.
struct FakeDoor {
    path: PathBuf,
    connections: Arc<AtomicUsize>,
    _dir: tempfile::TempDir,
}

impl FakeDoor {
    fn open(output: Value) -> FakeDoor {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("door");
        let listener = UnixListener::bind(&path).unwrap();
        let connections = Arc::new(AtomicUsize::new(0));
        let counted = connections.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { return };
                counted.fetch_add(1, Ordering::SeqCst);
                let mut line = String::new();
                if BufReader::new(&stream).read_line(&mut line).is_err() {
                    continue;
                }
                let Ok(asked) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let verb = asked["params"]["verb"].as_str().unwrap_or_default();
                let answer = match asked["method"].as_str() {
                    Some("beat") => {
                        json!({"jsonrpc": "2.0", "id": asked["id"], "result": {"beat": true}})
                    }
                    Some("call") if verb == "pack.list_verbs" => {
                        let result =
                            json!({"answer": "done", "output": [], "receipt": {"verb": verb}});
                        json!({"jsonrpc": "2.0", "id": asked["id"], "result": result})
                    }
                    Some("call") => {
                        let result =
                            json!({"answer": "done", "output": output, "receipt": {"verb": verb}});
                        json!({"jsonrpc": "2.0", "id": asked["id"], "result": result})
                    }
                    _ => {
                        let error =
                            json!({"code": -32601, "message": "no such method at this door"});
                        json!({"jsonrpc": "2.0", "id": asked["id"], "error": error})
                    }
                };
                let _ = writeln!(&stream, "{answer}");
            }
        });
        FakeDoor {
            path,
            connections,
            _dir: dir,
        }
    }
}

/// One `oneiron mcp` server on its pipe, its home a folder of the test's own.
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
    fn start(
        door: &Path,
        seat: Option<&Path>,
        budget: usize,
        place: Option<&Place>,
        home: &Path,
    ) -> Mcp {
        let mut command = Command::new(env!("CARGO_BIN_EXE_oneiron"));
        if let Some(folder) = seat {
            command.arg("--as").arg(folder);
        }
        command.args(["mcp", "--door"]).arg(door);
        command.args(["--reply-budget", &budget.to_string()]);
        if let Some(place) = place {
            command.args(["--place", &json!(place).to_string()]);
        }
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
        Mcp { child, out }
    }

    /// Writes one line: a notification, which nothing answers.
    fn tell(&mut self, line: &str) {
        let input = self.child.stdin.as_mut().unwrap();
        writeln!(input, "{line}").unwrap();
        input.flush().unwrap();
    }

    /// Writes one request; its answer as it was sent, without its LF.
    fn ask(&mut self, line: &str) -> String {
        self.tell(line);
        let mut answer = String::new();
        self.out.read_line(&mut answer).unwrap();
        assert!(answer.ends_with('\n'), "one line, its LF last: {answer:?}");
        answer.pop();
        answer
    }
}

fn legacy(id: u64, method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

/// The envelope of `revision` with capabilities that declare no add-on.
fn envelope(revision: &str) -> Value {
    json!({
        "io.modelcontextprotocol/protocolVersion": revision,
        "io.modelcontextprotocol/clientCapabilities": {},
    })
}

/// A request declaring `revision` in its own `_meta`, and capabilities with no add-on.
fn declaring(revision: &str, id: u64, method: &str, mut params: Value) -> String {
    params["_meta"] = envelope(revision);
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

/// A request of this revision, with a client's identity and a trace parent.
fn july(id: u64, method: &str, mut params: Value) -> String {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": REVISION,
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": {"name": "pipe-test", "version": "1.0.0"},
        "traceparent": "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
    });
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

fn read(line: &str) -> Value {
    serde_json::from_str(line).unwrap()
}

/// The cursor a page's first line names; `None` on its last page.
fn cursor(text: &str) -> Option<String> {
    let head = text.split_once('\n').map_or(text, |(head, _)| head);
    let named = head.split_once(", cursor ")?.1.split_once(':')?.0;
    (named != "none").then(|| named.to_string())
}

fn more(cursor: &str) -> Value {
    json!({"name": "reply_more", "arguments": {"cursor": cursor}})
}

/// The legacy messages of a session, the same lines in every session.
fn legacy_lines() -> Vec<String> {
    let client = json!({"name": "pipe-test", "version": "1.0.0"});
    vec![
        legacy(
            1,
            "initialize",
            json!({"protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": client}),
        ),
        legacy(2, "tools/list", json!({})),
        legacy(3, "ping", json!({})),
        legacy(4, "resources/list", json!({})),
        legacy(5, "prompts/list", json!({})),
        legacy(6, "subscriptions/listen", json!({})),
        "this line is no JSON".to_string(),
        legacy(
            7,
            "tools/call",
            json!({"name": "tasks_get", "arguments": 5}),
        ),
        legacy(
            8,
            "initialize",
            json!({"protocolVersion": REVISION, "capabilities": {}}),
        ),
    ]
}

#[test]
fn stateless_and_legacy() {
    with_seat(|seat| {
        let home = tempfile::tempdir().unwrap();
        let initialized =
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}).to_string();
        let cancel = json!({"requestId": 1, "_meta": envelope(REVISION)});
        let cancelled =
            json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": cancel});

        // TODAY'S LEGACY ANSWERS: a session that speaks no other revision
        let mut alone = Mcp::start(&seat.socket, Some(&seat.folder), 0, None, home.path());
        let mut expected = Vec::new();
        for (n, line) in legacy_lines().iter().enumerate() {
            expected.push(alone.ask(line));
            if n == 0 {
                alone.tell(&initialized);
            }
        }
        drop(alone);
        assert_eq!(
            read(&expected[0])["result"]["protocolVersion"],
            "2025-11-25"
        );
        assert_eq!(
            read(&expected[8])["result"]["protocolVersion"],
            "2025-11-25",
            "no revision read off initialize"
        );

        // THE SAME SESSION with a message of 2026-07-28 before each legacy one: discovery first, the
        // same at every turn, and each legacy answer byte for byte as today
        let mut mixed = Mcp::start(&seat.socket, Some(&seat.folder), 0, None, home.path());
        let discovered = mixed.ask(&july(100, "server/discover", json!({})));
        let found = read(&discovered);
        assert_eq!(found["id"], 100);
        let result = &found["result"];
        assert_eq!(
            result["supportedVersions"],
            json!([
                REVISION,
                "2025-11-25",
                "2025-06-18",
                "2025-03-26",
                "2024-11-05"
            ])
        );
        let server = &result["_meta"]["io.modelcontextprotocol/serverInfo"];
        assert!(
            server["name"].is_string() && server["version"].is_string(),
            "{found}"
        );
        assert!(result["capabilities"]["tools"].is_object(), "{found}");
        assert_eq!(result["resultType"], "complete");
        assert_eq!(result["cacheScope"], "public");
        assert!(result["ttlMs"].is_u64());
        for (n, line) in legacy_lines().iter().enumerate() {
            assert_eq!(
                mixed.ask(&july(100, "server/discover", json!({}))),
                discovered,
                "first or later"
            );
            assert_eq!(
                mixed.ask(line),
                expected[n],
                "today's legacy answer byte for byte: {line}"
            );
            if n == 0 {
                mixed.tell(&initialized);
                mixed.tell(&cancelled.to_string());
            }
        }
        let tasks =
            json!({"io.modelcontextprotocol/tasks": {}, "io.modelcontextprotocol/events": {}});
        let mut add_ons = read(&july(100, "server/discover", json!({})));
        add_ons["params"]["_meta"]["io.modelcontextprotocol/clientCapabilities"]["extensions"] =
            tasks;
        assert_eq!(
            mixed.ask(&add_ons.to_string()),
            discovered,
            "a declared add-on changes no discovery"
        );

        // the tools of this revision are the legacy catalogue, each with its schemas checked
        let legacy_tools = read(&expected[1])["result"]["tools"].clone();
        assert!(legacy_tools.is_array(), "{}", expected[1]);
        let listed = read(&mixed.ask(&july(101, "tools/list", json!({}))));
        let result = &listed["result"];
        assert_eq!(result["tools"], legacy_tools, "{listed}");
        assert_eq!(result["resultType"], "complete");
        assert_eq!(
            (&result["ttlMs"], &result["cacheScope"]),
            (&json!(0), &json!("private"))
        );
        let names: Vec<&str> = legacy_tools
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert!(names.windows(2).all(|pair| pair[0] < pair[1]), "{names:?}");
        assert!(
            names.contains(&"reply_more") && names.len() > 1,
            "{names:?}"
        );
        for tool in legacy_tools.as_array().unwrap() {
            assert_eq!(tool["inputSchema"]["type"], "object", "{tool}");
        }

        // refusals of this revision: none falls back to the legacy server
        let revision = declaring(
            "2025-11-25",
            102,
            "tools/call",
            json!({"name": "tasks_create", "arguments": {}}),
        );
        let refused = read(&mixed.ask(&revision));
        assert_eq!(refused["error"]["code"], -32022, "{refused}");
        assert_eq!(refused["error"]["data"]["requested"], "2025-11-25");
        let supported = refused["error"]["data"]["supported"].as_array().unwrap();
        assert!(supported.contains(&json!(REVISION)), "{refused}");
        let mut partial = envelope(REVISION);
        partial
            .as_object_mut()
            .unwrap()
            .remove("io.modelcontextprotocol/protocolVersion");
        let partial = legacy(103, "tools/list", json!({"_meta": partial}));
        assert_eq!(
            read(&mixed.ask(&partial))["error"]["code"],
            -32602,
            "{partial}"
        );
        let versionless = read(&mixed.ask(&legacy(104, "server/discover", json!({}))));
        assert!(
            versionless.get("result").is_none() && versionless["error"]["code"].is_i64(),
            "{versionless}"
        );
        for method in ["initialize", "ping", "resources/list"] {
            let gone = read(&mixed.ask(&july(
                105,
                method,
                json!({"protocolVersion": REVISION, "capabilities": {}}),
            )));
            assert_eq!(gone["error"]["code"], -32601, "{method}: {gone}");
        }
        let text_arguments = july(
            106,
            "tools/call",
            json!({"name": "setting_read", "arguments": "{}"}),
        );
        assert_eq!(read(&mixed.ask(&text_arguments))["error"]["code"], -32602);

        // the one call path: the start once, the dotted and projected names, the write's own name
        let place = json!(seat.place);
        let setting = json!({"args": "vault.crypto_policy", "place": place});
        let first = read(&mixed.ask(&legacy(
            300,
            "tools/call",
            json!({"name": "setting_read", "arguments": setting}),
        )));
        assert_eq!(first["result"]["isError"], false, "{first}");
        assert!(
            first["result"]["structuredContent"]["start_at_the_door"].is_string(),
            "{first}"
        );
        let output = first["result"]["structuredContent"]["output"].clone();
        for name in ["setting_read", "setting.read"] {
            let call = json!({"name": name, "arguments": setting});
            let answer = read(&mixed.ask(&july(301, "tools/call", call)));
            let result = &answer["result"];
            assert_eq!(
                (&result["isError"], &result["resultType"]),
                (&json!(false), &json!("complete")),
                "{answer}"
            );
            let copy = &result["structuredContent"];
            assert_eq!(
                (&copy["answer"], &copy["output"]),
                (&json!("done"), &output),
                "{answer}"
            );
            assert!(
                copy.get("start_at_the_door").is_none(),
                "the start comes once: {answer}"
            );
            let text: Value =
                serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
            assert_eq!(text["output"], output);
        }
        let mut create = CreateArgs::line("Mend the pipe");
        create.open_to_take = Some(true);
        let arguments = json!({"args": create, "place": place, "call": "pipe-create"});
        let made = read(&mixed.ask(&july(
            310,
            "tools/call",
            json!({"name": "tasks_create", "arguments": arguments}),
        )));
        assert_eq!(
            made["result"]["structuredContent"]["answer"], "done",
            "{made}"
        );
        let task = made["result"]["structuredContent"]["output"]["task"]
            .as_str()
            .unwrap()
            .to_string();
        let again = read(&mixed.ask(&july(
            311,
            "tools/call",
            json!({"name": "tasks.create", "arguments": arguments}),
        )));
        assert_eq!(
            again["result"]["structuredContent"]["output"]["task"],
            task.as_str(),
            "one write: {again}"
        );
        let told = read(&mixed.ask(&legacy(
            312,
            "tools/call",
            json!({"name": "tasks_create", "arguments": arguments}),
        )));
        assert_eq!(
            told["result"]["structuredContent"]["output"]["task"],
            task.as_str(),
            "{told}"
        );
        let get =
            json!({"name": "tasks_get", "arguments": {"args": {"task": task}, "place": place}});
        let got = read(&mixed.ask(&july(313, "tools/call", get)));
        assert_eq!(
            got["result"]["structuredContent"]["output"]["task"],
            task.as_str(),
            "{got}"
        );
        assert_eq!(got["result"]["resultType"], "complete");
        let unknown = read(&mixed.ask(&july(
            314,
            "tools/call",
            json!({"name": "no_such_tool", "arguments": {}}),
        )));
        assert_eq!(unknown["error"]["code"], -32602, "{unknown}");
        drop(mixed);

        // a session at a place: the board and the start in the first reply of this revision
        let mut placed = Mcp::start(
            &seat.socket,
            Some(&seat.folder),
            0,
            Some(&seat.place),
            home.path(),
        );
        let small = json!({"name": "setting_read", "arguments": {"args": "vault.crypto_policy"}});
        let first = read(&placed.ask(&july(400, "tools/call", small.clone())));
        let result = &first["result"];
        assert_eq!(
            (&result["isError"], &result["resultType"]),
            (&json!(false), &json!("complete")),
            "{first}"
        );
        let copy = &result["structuredContent"];
        assert!(copy["board"]["keyframe"].is_string(), "{first}");
        let text: Value =
            serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(text["board"], copy["board"]);
        assert!(copy["start_at_the_door"].is_string(), "{first}");
        assert_eq!(result["content"][1]["text"], copy["start_at_the_door"]);
        let second = read(&placed.ask(&july(401, "tools/call", small)));
        assert!(
            second["result"]["structuredContent"]
                .get("start_at_the_door")
                .is_none(),
            "{second}"
        );
        drop(placed);

        // discovery is the same at another seat's endpoint, and asks its door nothing
        let fake = FakeDoor::open(json!({}));
        let mut bare = Mcp::start(&fake.path, None, 0, None, home.path());
        assert_eq!(
            bare.ask(&july(100, "server/discover", json!({}))),
            discovered
        );
        assert_eq!(
            fake.connections.load(Ordering::SeqCst),
            0,
            "discovery calls no door"
        );
    });
}

#[test]
fn budget_includes_current_envelope() {
    let long: String = (0..40)
        .map(|n| format!("line {n} of the answer: \"quoted\" é 雪 \\ and a tab\there\n"))
        .collect();
    let door = FakeDoor::open(json!({"text": long}));
    let home = tempfile::tempdir().unwrap();
    let call = json!({"name": "notes.find", "arguments": {"args": {"words": "pipe"}}});
    // each session's first ordinary reply carries the start at the door: one call first
    let session = |budget: usize| {
        let mut mcp = Mcp::start(&door.path, None, budget, None, home.path());
        mcp.ask(&legacy(1, "tools/call", call.clone()));
        mcp
    };

    // WHOLE: the same reply, its discriminator added and nothing else
    let mut open = session(0);
    let legacy_whole = open.ask(&legacy(5, "tools/call", call.clone()));
    let july_whole = open.ask(&july(5, "tools/call", call.clone()));
    assert_eq!(july_whole.len(), legacy_whole.len() + DISCRIMINATOR.len());
    assert_eq!(july_whole.replacen(DISCRIMINATOR, "", 1), legacy_whole);
    let whole = read(&legacy_whole);
    let text = whole["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(whole["result"]["structuredContent"].is_object());
    drop(open);

    // a budget the legacy line fills exactly: legacy whole; this revision's line is over it by its
    // discriminator, so it comes without its structured copy
    let mut tight = session(legacy_whole.len());
    assert_eq!(
        tight.ask(&legacy(5, "tools/call", call.clone())),
        legacy_whole
    );
    let copyless = tight.ask(&july(5, "tools/call", call.clone()));
    assert!(copyless.len() <= legacy_whole.len(), "{copyless}");
    let reply = read(&copyless);
    assert!(
        reply["result"].get("structuredContent").is_none(),
        "{copyless}"
    );
    assert_eq!(reply["result"]["content"][0]["text"], text.as_str());
    assert_eq!(reply["result"]["resultType"], "complete");
    drop(tight);

    // a budget one byte under that line: the legacy text still comes whole; this one in pages, each
    // line within the budget, the pages joined the text byte for byte
    let budget = copyless.len() - 1;
    let mut paged = session(budget);
    let legacy_text = paged.ask(&legacy(5, "tools/call", call.clone()));
    assert_eq!(
        legacy_text.len() + DISCRIMINATOR.len(),
        copyless.len(),
        "{legacy_text}"
    );
    let mut sent = paged.ask(&july(5, "tools/call", call.clone()));
    let mut joined = String::new();
    let mut id = 10;
    loop {
        assert!(sent.len() <= budget, "{} > {budget}: {sent}", sent.len());
        let page = read(&sent);
        let result = &page["result"];
        assert_eq!(
            (&result["isError"], &result["resultType"]),
            (&json!(false), &json!("complete")),
            "{page}"
        );
        let part = result["content"][0]["text"].as_str().unwrap();
        assert!(part.starts_with("[reply_more: "), "{part}");
        joined.push_str(part.split_once('\n').unwrap().1);
        let Some(next) = cursor(part) else { break };
        sent = paged.ask(&july(id, "tools/call", more(&next)));
        id += 1;
    }
    assert_eq!(joined, text);
    drop(paged);

    // the legacy cursors and the pages of this revision are held apart
    let mut both = session(600);
    let legacy_first = read(&both.ask(&legacy(5, "tools/call", call.clone())));
    let legacy_cursor = cursor(
        legacy_first["result"]["content"][0]["text"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let july_first = read(&both.ask(&july(5, "tools/call", call.clone())));
    let july_cursor = cursor(july_first["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_ne!(legacy_cursor, july_cursor);
    let crossed = read(&both.ask(&legacy(6, "tools/call", more(&july_cursor))));
    assert_eq!(crossed["result"]["isError"], true, "{crossed}");
    assert!(crossed["result"].get("resultType").is_none());
    let crossed = read(&both.ask(&july(7, "tools/call", more(&legacy_cursor))));
    assert_eq!(
        (
            &crossed["result"]["isError"],
            &crossed["result"]["resultType"]
        ),
        (&json!(true), &json!("complete"))
    );
    let legacy_next = read(&both.ask(&legacy(8, "tools/call", more(&legacy_cursor))));
    assert_eq!(legacy_next["result"]["isError"], false, "{legacy_next}");
    assert!(legacy_next["result"].get("resultType").is_none());
    let july_next = read(&both.ask(&july(9, "tools/call", more(&july_cursor))));
    assert_eq!(
        (
            &july_next["result"]["isError"],
            &july_next["result"]["resultType"]
        ),
        (&json!(false), &json!("complete"))
    );
    drop(both);

    // one message at a time through the library: a page goes to the reader it was cut for alone
    let reader = |place: &str| host_mcp::Server {
        door: door.path.clone(),
        key: None,
        folder: None,
        place: Some(place.to_string()),
        forms: Forms::walked(&[]),
    };
    let (here, there) = (reader(r#"{"room":"here"}"#), reader(r#"{"room":"there"}"#));
    let replies = host_mcp::Replies::new(600);
    let first = here
        .answer_within(&replies, &july(1, "tools/call", call.clone()))
        .unwrap();
    assert!(first.len() <= 600, "{first}");
    let first = read(&first);
    let part = first["result"]["content"][0]["text"].as_str().unwrap();
    let handle = cursor(part).unwrap();
    let refused = read(
        &there
            .answer_within(&replies, &july(2, "tools/call", more(&handle)))
            .unwrap(),
    );
    assert_eq!(
        (
            &refused["result"]["isError"],
            &refused["result"]["resultType"]
        ),
        (&json!(true), &json!("complete"))
    );
    let said = refused["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        said.starts_with("reply_more.refused") && !said.contains("line 3 of"),
        "{said}"
    );
    let mut joined = part.split_once('\n').unwrap().1.to_string();
    let mut next = Some(handle);
    let mut id = 3;
    while let Some(handle) = next {
        let sent = here
            .answer_within(&replies, &july(id, "tools/call", more(&handle)))
            .unwrap();
        assert!(sent.len() <= 600, "{sent}");
        let page = read(&sent);
        assert_eq!(page["result"]["resultType"], "complete");
        let part = page["result"]["content"][0]["text"].as_str().unwrap();
        joined.push_str(part.split_once('\n').unwrap().1);
        next = cursor(part);
        id += 1;
    }
    assert_eq!(joined, text);
}

fn board_door(
    payload: Value,
) -> (
    PathBuf,
    Arc<std::sync::Mutex<Vec<Option<String>>>>,
    tempfile::TempDir,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("door");
    let listener = UnixListener::bind(&path).unwrap();
    let bases = Arc::new(std::sync::Mutex::new(Vec::new()));
    let recorded = bases.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_err() {
                continue;
            }
            let Ok(asked) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let verb = asked["params"]["verb"].as_str().unwrap_or_default();
            let output = match verb {
                "board.frame.build" => {
                    let base = asked["params"]["args"]["base"].as_str().map(str::to_string);
                    recorded.lock().unwrap().push(base);
                    json!({
                        "frame": "frame-1",
                        "none": false,
                        "state_text": "KEYFRAME-BOARD-1",
                        "sections": [],
                        "delta": null,
                        "cut": {"sections_left_out": []},
                    })
                }
                "board.frame.read" => {
                    json!({"frame": asked["params"]["args"]["frame"]})
                }
                "pack.list_verbs" => json!([]),
                _ => payload.clone(),
            };
            let result = json!({"answer": "done", "output": output, "receipt": {"verb": verb}});
            let answer = json!({"jsonrpc": "2.0", "id": asked["id"], "result": result});
            let _ = writeln!(&stream, "{answer}");
        }
    });
    (path, bases, dir)
}

fn keyed_door_answer(
    asked: &Value,
    payload: &Value,
    recorded: &std::sync::Mutex<Vec<Option<String>>>,
) -> Value {
    match asked["method"].as_str() {
        Some("challenge") => json!({
            "jsonrpc": "2.0",
            "id": asked["id"],
            "result": {
                "challenge": {
                    "vault": null,
                    "machine": format!("01{}", "0".repeat(64)),
                    "nonce": vec![0u8; 32],
                    "at": 0,
                }
            }
        }),
        Some("call") => keyed_door_call(asked, payload, recorded),
        _ => json!({"jsonrpc": "2.0", "id": asked["id"], "result": {"beat": true}}),
    }
}

fn keyed_door_call(
    asked: &Value,
    payload: &Value,
    recorded: &std::sync::Mutex<Vec<Option<String>>>,
) -> Value {
    if asked["params"].pointer("/as/signature").is_none() {
        return json!({
            "jsonrpc": "2.0",
            "id": asked["id"],
            "error": {"code": -32602, "message": "keyed call requires proof"},
        });
    }
    let verb = asked["params"]["verb"].as_str().unwrap_or_default();
    let output = match verb {
        "board.frame.build" => {
            let base = asked["params"]["args"]["base"].as_str().map(str::to_string);
            recorded.lock().unwrap().push(base);
            json!({
                "frame": "frame-1",
                "none": false,
                "state_text": "KEYFRAME-BOARD-1",
                "sections": [],
                "delta": null,
                "cut": {"sections_left_out": []},
            })
        }
        "board.frame.read" => json!({"frame": asked["params"]["args"]["frame"]}),
        "pack.list_verbs" => json!([]),
        _ => payload.clone(),
    };
    let result = json!({"answer": "done", "output": output, "receipt": {"verb": verb}});
    json!({"jsonrpc": "2.0", "id": asked["id"], "result": result})
}

fn keyed_board_door(
    payload: Value,
) -> (
    PathBuf,
    Arc<std::sync::Mutex<Vec<Option<String>>>>,
    tempfile::TempDir,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("door");
    let listener = UnixListener::bind(&path).unwrap();
    let bases = Arc::new(std::sync::Mutex::new(Vec::new()));
    let recorded = bases.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_err() {
                continue;
            }
            let Ok(asked) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let answer = keyed_door_answer(&asked, &payload, &recorded);
            let _ = writeln!(&stream, "{answer}");
        }
    });
    (path, bases, dir)
}

fn verbs_door(verbs: Value) -> (PathBuf, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("door");
    let listener = UnixListener::bind(&path).unwrap();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { return };
            let mut line = String::new();
            if BufReader::new(&stream).read_line(&mut line).is_err() {
                continue;
            }
            let Ok(asked) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let verb = asked["params"]["verb"].as_str().unwrap_or_default();
            let output = if verb == "pack.list_verbs" {
                verbs.clone()
            } else {
                json!({})
            };
            let result = json!({"answer": "done", "output": output, "receipt": {"verb": verb}});
            let answer = json!({"jsonrpc": "2.0", "id": asked["id"], "result": result});
            let _ = writeln!(&stream, "{answer}");
        }
    });
    (path, dir)
}

fn july_with_id_and_meta(id: Value, method: &str, mut params: Value, meta: Value) -> String {
    params["_meta"] = meta;
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

fn reassemble_pages(
    server: &host_mcp::Server,
    replies: &host_mcp::Replies,
    first_part: &str,
    budget: usize,
    meta: &Value,
) -> String {
    let mut joined = first_part.split_once('\n').unwrap().1.to_string();
    let mut next = cursor(first_part);
    let mut id = 100u64;
    while let Some(handle) = next {
        let req = july_with_id_and_meta(json!(id), "tools/call", more(&handle), meta.clone());
        let sent = server.answer_within(replies, &req).unwrap();
        assert!(sent.len() <= budget, "{} > {budget}: {sent}", sent.len());
        let page = read(&sent);
        assert_eq!(
            (&page["result"]["isError"], &page["result"]["resultType"]),
            (&json!(false), &json!("complete")),
            "{page}"
        );
        let part = page["result"]["content"][0]["text"].as_str().unwrap();
        joined.push_str(part.split_once('\n').unwrap().1);
        next = cursor(part);
        id += 1;
    }
    joined
}

#[test]
fn keyless_cursor_binds_reader_source() {
    let folder_a = tempfile::tempdir().unwrap();
    let folder_b = tempfile::tempdir().unwrap();
    let map: String = (0..60)
        .map(|n| format!("alpha-map-line {n}: secret-slice-{n} \"quoted\"\n"))
        .collect();
    std::fs::write(folder_a.path().join(hook::START_MAP), &map).unwrap();
    std::fs::write(folder_b.path().join(hook::START_MAP), "beta-map-only\n").unwrap();

    let payload: String = (0..40)
        .map(|n| format!("board-payload-line {n}: visible-to-owner-only\n"))
        .collect();
    let (door_a, bases, _door_a_dir) = board_door(json!({"text": payload}));
    let other_door = FakeDoor::open(json!({"text": "other"}));

    let same_place = Some(r#"{"room":"shared"}"#.to_string());
    let reader_a = host_mcp::Server {
        door: door_a.clone(),
        key: None,
        folder: Some(folder_a.path().to_path_buf()),
        place: same_place.clone(),
        forms: Forms::default(),
    };
    let reader_no_folder = host_mcp::Server {
        door: door_a.clone(),
        key: None,
        folder: None,
        place: same_place.clone(),
        forms: Forms::default(),
    };
    let reader_other_folder = host_mcp::Server {
        door: door_a.clone(),
        key: None,
        folder: Some(folder_b.path().to_path_buf()),
        place: same_place.clone(),
        forms: Forms::default(),
    };
    let reader_other_door = host_mcp::Server {
        door: other_door.path.clone(),
        key: None,
        folder: Some(folder_a.path().to_path_buf()),
        place: same_place,
        forms: Forms::default(),
    };

    let budget = 600;
    let replies = host_mcp::Replies::new(budget);
    let first = reader_a
        .answer_within(
            &replies,
            &july(1, "tools/call", json!({"name": "start_map"})),
        )
        .unwrap();
    assert!(first.len() <= budget, "{} > {budget}: {first}", first.len());
    let first_val = read(&first);
    assert_eq!(first_val["result"]["isError"], false, "{first_val}");
    let first_part = first_val["result"]["content"][0]["text"].as_str().unwrap();
    let map_handle = cursor(first_part).expect("long start_map must page");

    for other in [&reader_no_folder, &reader_other_folder, &reader_other_door] {
        let sent = other
            .answer_within(&replies, &july(2, "tools/call", more(&map_handle)))
            .unwrap();
        assert!(sent.len() <= budget, "{} > {budget}: {sent}", sent.len());
        let refused = read(&sent);
        assert_eq!(
            (
                &refused["result"]["isError"],
                &refused["result"]["resultType"]
            ),
            (&json!(true), &json!("complete")),
            "{refused}"
        );
        let msg = refused["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            !msg.is_empty() && !msg.contains("secret-slice-"),
            "changed keyless reader must not receive any slice: {msg}"
        );
    }

    // Client metadata changes do not affect the trusted reader scope.
    let changed_meta = json!({
        "io.modelcontextprotocol/protocolVersion": REVISION,
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": {"name": "other-client", "version": "9.0.0"},
    });
    let joined_map = reassemble_pages(&reader_a, &replies, first_part, budget, &changed_meta);
    assert_eq!(joined_map, map);

    // Refusing a changed keyless reader on a paged tool reply must not advance the board.
    let call = json!({"name": "notes.find", "arguments": {"args": {"words": "alpha"}}});
    let first_find = reader_a
        .answer_within(&replies, &july(10, "tools/call", call.clone()))
        .unwrap();
    assert!(first_find.len() <= budget, "{first_find}");
    let first_find_part = read(&first_find)["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_string();
    let find_handle = cursor(&first_find_part).expect("long notes.find must page");
    assert_eq!(*bases.lock().unwrap(), vec![None]);

    let refused = read(
        &reader_no_folder
            .answer_within(&replies, &july(11, "tools/call", more(&find_handle)))
            .unwrap(),
    );
    assert_eq!(refused["result"]["isError"], true, "{refused}");
    let joined_find =
        reassemble_pages(&reader_a, &replies, &first_find_part, budget, &changed_meta);
    let parsed_find: Value = serde_json::from_str(&joined_find).unwrap();
    assert_eq!(parsed_find["board"]["keyframe"], "KEYFRAME-BOARD-1");

    // Only after the legitimate reader finished paging does the next call see base = frame-1.
    let _ = reader_a
        .answer_within(&replies, &july(20, "tools/call", call))
        .unwrap();
    assert_eq!(
        *bases.lock().unwrap(),
        vec![None, Some("frame-1".to_string())]
    );
}

#[test]
fn keyed_continuation_ignores_unrelated_folder() {
    let key_dir = tempfile::tempdir().unwrap();
    let other_key_dir = tempfile::tempdir().unwrap();
    let folder_a = tempfile::tempdir().unwrap();
    let folder_b = tempfile::tempdir().unwrap();
    std::fs::write(folder_a.path().join(hook::START_MAP), "map-a\n").unwrap();
    std::fs::write(folder_b.path().join(hook::START_MAP), "map-b\n").unwrap();

    let payload: String = (0..40)
        .map(|n| format!("keyed-find-line {n}: authenticated-continuation-body\n"))
        .collect();
    let (door_path, bases, _door_dir) = keyed_board_door(json!({"text": payload}));
    let place = Some(r#"{"room":"keyed"}"#.to_string());

    let mut reader = host_mcp::Server {
        door: door_path.clone(),
        key: Some(OwnKey::make(key_dir.path()).unwrap()),
        folder: Some(folder_a.path().to_path_buf()),
        place: place.clone(),
        forms: Forms::default(),
    };
    let budget = 600;
    let replies = host_mcp::Replies::new(budget);
    let call = json!({"name": "notes.find", "arguments": {"args": {"words": "keyed"}}});

    let first = reader
        .answer_within(&replies, &july(1, "tools/call", call.clone()))
        .unwrap();
    assert!(first.len() <= budget, "{} > {budget}: {first}", first.len());
    let first_val = read(&first);
    assert_eq!(first_val["result"]["isError"], false, "{first_val}");
    let first_part = first_val["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_string();
    let handle = cursor(&first_part).expect("long keyed notes.find must page");
    assert_eq!(*bases.lock().unwrap(), vec![None]);

    // A different authenticated key or place is still refused on the same Replies.
    let other_key_reader = host_mcp::Server {
        door: door_path.clone(),
        key: Some(OwnKey::make(other_key_dir.path()).unwrap()),
        folder: Some(folder_a.path().to_path_buf()),
        place: place.clone(),
        forms: Forms::default(),
    };
    let other_place_reader = host_mcp::Server {
        door: door_path,
        key: Some(OwnKey::open(key_dir.path()).unwrap()),
        folder: Some(folder_a.path().to_path_buf()),
        place: Some(r#"{"room":"elsewhere"}"#.to_string()),
        forms: Forms::default(),
    };
    for intruder in [&other_key_reader, &other_place_reader] {
        let refused = read(
            &intruder
                .answer_within(&replies, &july(2, "tools/call", more(&handle)))
                .unwrap(),
        );
        assert_eq!(refused["result"]["isError"], true, "{refused}");
    }

    // Omitting the unrelated local map folder must NOT break keyed continuation.
    reader.folder = None;
    let joined = reassemble_pages(&reader, &replies, &first_part, budget, &envelope(REVISION));
    let parsed: Value = serde_json::from_str(&joined).unwrap();
    assert_eq!(parsed["output"]["text"], payload);
    assert_eq!(parsed["board"]["keyframe"], "KEYFRAME-BOARD-1");

    // Switching from absent to another folder also preserves keyed continuation.
    let second = reader
        .answer_within(&replies, &july(3, "tools/call", call))
        .unwrap();
    assert!(second.len() <= budget, "{second}");
    assert_eq!(
        *bases.lock().unwrap(),
        vec![None, Some("frame-1".to_string())]
    );
    let second_part = read(&second)["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(cursor(&second_part).is_some());
    reader.folder = Some(folder_b.path().to_path_buf());
    let joined_second =
        reassemble_pages(&reader, &replies, &second_part, budget, &envelope(REVISION));
    let parsed_second: Value = serde_json::from_str(&joined_second).unwrap();
    assert_eq!(parsed_second["output"]["text"], payload);
}

#[test]
fn reply_more_refusal_obeys_budget() {
    let payload: String = (0..40)
        .map(|n| format!("budget-refusal-line {n}: body text for paging\n"))
        .collect();
    let (door_path, bases, _door_dir) = board_door(json!({"text": payload}));
    let reader = host_mcp::Server {
        door: door_path,
        key: None,
        folder: None,
        place: Some(r#"{"room":"budget"}"#.to_string()),
        forms: Forms::default(),
    };
    let budget = 600;
    let replies = host_mcp::Replies::new(budget);
    let call = json!({"name": "notes.find", "arguments": {"args": {"words": "budget"}}});
    let first = reader
        .answer_within(&replies, &july(1, "tools/call", call.clone()))
        .unwrap();
    assert!(first.len() <= budget, "{} > {budget}: {first}", first.len());
    let first_part = read(&first)["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .to_string();
    let handle = cursor(&first_part).expect("long reply must page");

    // Wrong-scope refusal with a long ASCII letter ID exceeds 600 bytes if structuredContent stays,
    // but fits when the structured copy is dropped.
    let long_id = "a".repeat(300);
    let req = july_with_id_and_meta(
        json!(long_id),
        "tools/call",
        more("x@0"),
        envelope(REVISION),
    );
    let sent = reader.answer_within(&replies, &req).unwrap();
    assert!(sent.len() <= budget, "{} > {budget}: {sent}", sent.len());
    let refused = read(&sent);
    assert_eq!(refused["id"], long_id);
    assert_eq!(
        (
            &refused["result"]["isError"],
            &refused["result"]["resultType"]
        ),
        (&json!(true), &json!("complete")),
        "{refused}"
    );
    assert!(
        refused["result"].get("structuredContent").is_none(),
        "structured copy must be dropped to stay within budget: {refused}"
    );
    let text = refused["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.starts_with("reply_more.refused:"), "{text}");

    // Even when a cursor is oversized so text-only exceeds the budget, the refusal still obeys it.
    let oversized_cursor = format!("{}@0", "z".repeat(450));
    let tight = reader
        .answer_within(&replies, &july(2, "tools/call", more(&oversized_cursor)))
        .unwrap();
    assert!(tight.len() <= budget, "{} > {budget}: {tight}", tight.len());
    let tight_val = read(&tight);
    assert_eq!(tight_val["result"]["isError"], true, "{tight_val}");
    assert_eq!(tight_val["result"]["resultType"], "complete");
    assert!(tight_val["result"].get("structuredContent").is_none());
    assert!(
        !tight_val["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .is_empty()
    );

    // Zero-room case: 487-letter ASCII ID consumes all 600 bytes of the compact tool-error
    // envelope with empty primary text; refusal must emit a shorter compliant JSON-RPC error
    // frame strictly <= 600 bytes (never 601 bytes, never empty primary text).
    let tight_id = "b".repeat(487);
    let zero_room_req = july_with_id_and_meta(
        json!(tight_id),
        "tools/call",
        more("x@0"),
        envelope(REVISION),
    );
    let zero_room_sent = reader.answer_within(&replies, &zero_room_req).unwrap();
    assert!(
        zero_room_sent.len() <= budget,
        "{} > {budget}: {zero_room_sent}",
        zero_room_sent.len()
    );
    let zero_room = read(&zero_room_sent);
    assert_eq!(zero_room["jsonrpc"], "2.0");
    assert_eq!(zero_room["id"], tight_id);
    assert!(zero_room.get("result").is_none(), "{zero_room}");
    assert_eq!(zero_room["error"]["code"], -32602, "{zero_room}");
    let zero_room_msg = zero_room["error"]["message"].as_str().unwrap();
    assert!(
        zero_room_msg.starts_with("reply_more.refused:"),
        "{zero_room}"
    );

    // None of the refusals advanced the held reply or the pending board frame.
    let joined = reassemble_pages(&reader, &replies, &first_part, budget, &envelope(REVISION));
    let parsed: Value = serde_json::from_str(&joined).unwrap();
    assert_eq!(parsed["board"]["keyframe"], "KEYFRAME-BOARD-1");
    let _ = reader
        .answer_within(&replies, &july(3, "tools/call", call))
        .unwrap();
    assert_eq!(
        *bases.lock().unwrap(),
        vec![None, Some("frame-1".to_string())]
    );
}

#[test]
fn july_catalogue_rejects_invalid_schemas() {
    use core_pack_api::forms::FormWalker;
    use serde::{Deserialize, Serialize};

    #[derive(Serialize, Deserialize)]
    struct DuplicateResume {
        run: String,
        run_ref: String,
    }

    #[derive(Serialize, Deserialize)]
    struct ValidArgs {
        query: String,
        limit: Option<u64>,
        labels: std::collections::BTreeMap<String, String>,
    }

    // Case 1: non-object root inputSchema (String -> {"type": "string"}) rejected in July, kept in legacy.
    let mut non_object_forms = Forms::default();
    non_object_forms.form::<String>(host_node::forms::form_name("bad.scalar").unwrap());
    let (door_scalar, _dir_scalar) = verbs_door(json!([{
        "name": "codemode.execute",
        "owner": "codemode",
        "power": "act",
        "writes": true,
        "input": "bad.scalar",
        "output": "bad.scalar",
        "granted": true,
    }]));
    let server_scalar = host_mcp::Server {
        door: door_scalar,
        key: None,
        folder: None,
        place: None,
        forms: non_object_forms,
    };
    let replies = host_mcp::Replies::new(0);
    let legacy_scalar = read(
        &server_scalar
            .answer_within(&replies, &legacy(1, "tools/list", json!({})))
            .unwrap(),
    );
    assert!(
        legacy_scalar["result"]["tools"]
            .as_array()
            .is_some_and(|tools| tools.iter().any(|t| t["name"] == "execute")),
        "legacy catalogue stays untouched: {legacy_scalar}"
    );
    let july_scalar = read(
        &server_scalar
            .answer_within(&replies, &july(2, "tools/list", json!({})))
            .unwrap(),
    );
    assert!(
        july_scalar.get("result").is_none() && july_scalar["error"]["code"] == -32603,
        "July catalogue must reject non-object inputSchema: {july_scalar}"
    );

    // Case 2: invalid 2020-12 keyword (duplicate required entry after run -> run_ref rename).
    let mut dup_forms = Forms::default();
    dup_forms.form::<DuplicateResume>(host_node::forms::form_name("bad.dup").unwrap());
    let (door_dup, _dir_dup) = verbs_door(json!([{
        "name": "codemode.resume",
        "owner": "codemode",
        "power": "act",
        "writes": true,
        "input": "bad.dup",
        "output": "bad.dup",
        "granted": true,
    }]));
    let server_dup = host_mcp::Server {
        door: door_dup,
        key: None,
        folder: None,
        place: None,
        forms: dup_forms,
    };
    let legacy_dup = read(
        &server_dup
            .answer_within(&replies, &legacy(3, "tools/list", json!({})))
            .unwrap(),
    );
    assert!(
        legacy_dup["result"]["tools"]
            .as_array()
            .is_some_and(|tools| tools.iter().any(|t| t["name"] == "resume")),
        "legacy catalogue stays untouched: {legacy_dup}"
    );
    let july_dup = read(
        &server_dup
            .answer_within(&replies, &july(4, "tools/list", json!({})))
            .unwrap(),
    );
    assert!(
        july_dup.get("result").is_none() && july_dup["error"]["code"] == -32603,
        "July catalogue must reject invalid 2020-12 required list: {july_dup}"
    );

    // Case 3: valid 2020-12 catalogue passes both legacy and July tools/list identically.
    let mut valid_forms = Forms::default();
    valid_forms.form::<ValidArgs>(host_node::forms::form_name("good.args").unwrap());
    let (door_valid, _dir_valid) = verbs_door(json!([{
        "name": "notes.find",
        "owner": "notes",
        "power": "read",
        "writes": false,
        "input": "good.args",
        "output": "good.args",
        "granted": true,
    }]));
    let server_valid = host_mcp::Server {
        door: door_valid,
        key: None,
        folder: None,
        place: None,
        forms: valid_forms,
    };
    let legacy_valid = read(
        &server_valid
            .answer_within(&replies, &legacy(5, "tools/list", json!({})))
            .unwrap(),
    );
    let july_valid = read(
        &server_valid
            .answer_within(&replies, &july(6, "tools/list", json!({})))
            .unwrap(),
    );
    assert_eq!(july_valid["result"]["resultType"], "complete");
    assert_eq!(
        july_valid["result"]["tools"],
        legacy_valid["result"]["tools"]
    );

    // Case 4: direct 2020-12 catalogue schema validator coverage (genuinely fails if reverted).
    for invalid_tool in [
        json!({
            "name": "bad_content_schema",
            "description": "numeric contentSchema",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "args": {
                        "type": "string",
                        "contentMediaType": "application/json",
                        "contentSchema": 1
                    }
                }
            }
        }),
        json!({
            "name": "bad_anchor",
            "description": "malformed $anchor",
            "inputSchema": {"type": "object", "$anchor": "bad anchor", "properties": {}}
        }),
        json!({
            "name": "bool_output_false",
            "description": "boolean outputSchema false",
            "inputSchema": {"type": "object", "properties": {}},
            "outputSchema": false
        }),
        json!({
            "name": "bool_output_true",
            "description": "boolean outputSchema true",
            "inputSchema": {"type": "object", "properties": {}},
            "outputSchema": true
        }),
        json!({
            "name": "bad_vocab_port",
            "description": "invalid $vocabulary URI port",
            "inputSchema": {
                "type": "object",
                "$vocabulary": {"https://example.com:bad/vocab": true},
                "properties": {}
            }
        }),
        json!({
            "name": "bad_ref_port",
            "description": "invalid $ref URI port",
            "inputSchema": {
                "type": "object",
                "properties": {"item": {"$ref": "https://example.com:bad/vocab"}}
            }
        }),
        serde_json::from_str(
            r#"{"name":"bad_neg_float","description":"negative float minItems","inputSchema":{"type":"object","properties":{"payload":{"type":"string","contentMediaType":"application/json","contentSchema":{"type":"array","minItems":-1.0}}}}}"#,
        )
        .unwrap(),
        serde_json::from_str(
            r#"{"name":"bad_frac_float","description":"fractional minItems","inputSchema":{"type":"object","properties":{"payload":{"type":"string","contentMediaType":"application/json","contentSchema":{"type":"array","minItems":1.5}}}}}"#,
        )
        .unwrap(),
    ] {
        assert!(
            host_mcp::Server::tool_schema_fault(&invalid_tool).is_some(),
            "2020-12 catalogue validation must reject: {invalid_tool}"
        );
    }

    let valid_float_min_items: Value = serde_json::from_str(
        r#"{
            "name": "valid_content_schema_float_int",
            "description": "integer-valued float minItems in contentSchema",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "payload": {
                        "type": "string",
                        "contentMediaType": "application/json",
                        "contentSchema": {"type": "array", "minItems": 1.0}
                    }
                }
            }
        }"#,
    )
    .unwrap();
    assert!(
        !valid_float_min_items["inputSchema"]["properties"]["payload"]["contentSchema"]["minItems"]
            .is_u64()
    );
    assert_eq!(
        host_mcp::Server::tool_schema_fault(&valid_float_min_items),
        None,
        "integer-valued float minItems 1.0 in contentSchema must be accepted"
    );
}
