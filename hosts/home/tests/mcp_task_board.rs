//! A reader on MCP and another actor on the same real door. Nothing in the ordinary
//! tool's answer knows about the tasks that changed while the reader was connected.
use core_gate::core_body::part_b::people;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::people::PersonKind;
use core_pack_api::rows::scope::Place;
use host_home as _;
use host_node::door::{self, OwnKey};
use pack_tasks::forms::CreateArgs;
use proofs_host::{Build, Vault};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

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
        label: "Reader".into(),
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
    let vault = v.host().gate().open_report().unwrap().vault;
    let args = OwnKey::make(folder)
        .unwrap()
        .enrol_args(vault, invited.person);
    let answer = v.owner_answer(people::ENROL_KEY, &args, place);
    v.done_or_confirmed(answer, &people::ENROL_KEY);
}

fn with_seat(test: impl FnOnce(&Seat)) {
    let mut v = Vault::open(build());
    v.install(&pack_context_board::declaration());
    v.install(&pack_tasks::declaration());
    v.never_ask_for_reversible_work();
    let place = serde_json::from_str(&door::new_world_place()).unwrap();
    let folder = v.machine.folder().join("reader");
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

impl Seat {
    fn create(&self, line: &str) -> String {
        let mut args = CreateArgs::line(line);
        args.open_to_take = Some(true);
        self.call("tasks.create", json!(args))["task"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn call(&self, verb: &str, args: Value) -> Value {
        let key = OwnKey::open(&self.folder).unwrap();
        let request = json!({"verb":verb, "place":self.place, "args":args});
        let (mut reply, _) = door::call_as(&self.socket, &key, &request.to_string()).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{reply}");
        reply["result"]["output"].take()
    }

    fn owner(&self, verb: &str, args: Value) -> Value {
        let params = json!({"verb":verb, "place":self.place, "args":args});
        let mut reply = door::ask(&self.socket, "call", &params).unwrap();
        assert_eq!(reply["result"]["answer"], "done", "{verb}: {reply}");
        reply["result"]["output"].take()
    }

    fn finish(&self, task: &str) {
        let args = json!({"task":task, "attempt":null, "result":"checked",
            "behind":null, "judged":null});
        assert_eq!(self.owner("tasks.finish", args)["state"], "Done");
    }
}

struct Mcp {
    child: Child,
    out: BufReader<ChildStdout>,
    id: u64,
}

impl Drop for Mcp {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        self.child.wait().unwrap();
    }
}

impl Mcp {
    fn start(seat: &Seat, budget: usize) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_oneiron"))
            .arg("--as")
            .arg(&seat.folder)
            .args([
                "mcp",
                "--start-at-door",
                "--place",
                &json!(seat.place).to_string(),
            ])
            .args(["--reply-budget", &budget.to_string()])
            .env(door::DOOR_VAR, &seat.socket)
            .env(host_node::hook::SESSION_VAR, "board-test")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Self { child, out, id: 0 }
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        let request = json!({"jsonrpc":"2.0", "id":self.id, "method":method, "params":params});
        writeln!(self.child.stdin.as_mut().unwrap(), "{request}").unwrap();
        let mut line = String::new();
        self.out.read_line(&mut line).unwrap();
        let mut reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], self.id);
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].take()
    }

    fn small(&mut self) -> Value {
        let params = json!({"name":"setting_read", "arguments":{"args":"vault.crypto_policy"}});
        let result = self.request("tools/call", params);
        assert_eq!(result["isError"], false, "{result}");
        result
    }
    fn joined(&mut self, mut part: Value) -> Value {
        let mut whole = String::new();
        loop {
            assert_eq!(part["isError"], false, "{part}");
            let text = part["content"][0]["text"].as_str().unwrap();
            if !text.starts_with("[reply_more:") {
                assert!(whole.is_empty());
                return serde_json::from_str(text).unwrap();
            }
            let (head, rest) = text.split_once('\n').unwrap();
            whole.push_str(rest);
            let (_, cursor) = head.split_once(", cursor ").unwrap();
            let (cursor, _) = cursor.split_once(':').unwrap();
            if cursor == "none" {
                return serde_json::from_str(&whole).unwrap();
            }
            let params = json!({"name":"reply_more", "arguments":{"cursor":cursor}});
            part = self.request("tools/call", params);
        }
    }
}

fn decoded(result: &Value) -> Value {
    let text: Value = serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap();
    let copy = &result["structuredContent"];
    assert_eq!(copy["answer"], "done", "{result}");
    assert!(copy["output"].is_object());
    assert_eq!(text["output"], copy["output"]);
    assert_eq!(text["board"], copy["board"]);
    copy["board"].clone()
}

#[test]
fn mcp_task_board() {
    with_seat(|seat| {
        let task = seat.create("Inspect the sails");
        let cancelled = seat.create("Check the mast");
        seat.owner("tasks.take", json!({"task":task}));
        let mut mcp = Mcp::start(seat, host_mcp::DEFAULT_BUDGET);
        let init = mcp.request("initialize", json!({}));
        let first = &init["board"];
        assert!(first["frame"].is_string(), "{init}");
        assert!(
            first["keyframe"]
                .as_str()
                .unwrap()
                .contains("Inspect the sails")
        );
        assert!(
            init["instructions"]
                .as_str()
                .unwrap()
                .contains("Inspect the sails")
        );

        assert!(
            first["keyframe"]
                .as_str()
                .unwrap()
                .contains("Check the mast")
        );
        seat.call(
            "tasks.cancel",
            json!({"task":cancelled, "text":"not needed"}),
        );
        seat.finish(&task);
        let result = mcp.small();
        let board = decoded(&result);
        assert_eq!(board["run"], first["run"]);
        assert_eq!(board["keyframe"], "");
        assert_eq!(
            board["changes"],
            json!([{"key":format!("tasks:{task}"),"line":"Done"}])
        );
        assert!(!board.to_string().contains("Inspect the sails"));
        assert!(result["structuredContent"][host_mcp::START_FIELD].is_string());
        assert_eq!(
            result["structuredContent"][host_mcp::START_FIELD],
            result["content"][1]["text"]
        );
        let same = mcp.small();
        assert!(decoded(&same).is_null(), "{same}");
        assert!(
            same["structuredContent"]
                .get(host_mcp::START_FIELD)
                .is_none()
        );
    });
}

#[test]
fn a_partial_delta_does_not_advance_the_base() {
    with_seat(|seat| {
        let task = seat.create(&"海".repeat(300));
        let mut mcp = Mcp::start(seat, 950);
        let init = mcp.request("initialize", json!({}));
        let first = &init["board"]["frame"];
        assert!(first.is_string());
        seat.owner("tasks.take", json!({"task":task}));
        let partial = mcp.small();
        assert!(
            partial["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("[reply_more:")
        );
        let retry = mcp.small();
        let seen = mcp.joined(retry);
        let delta = &seen["board"]["delta"];
        assert_eq!(delta["base"], *first, "{seen}");
        let lines = delta["lines"].as_array().unwrap();
        assert_eq!(lines.len(), 1);
        assert!(lines[0]["line"].as_str().unwrap().contains("taken"));
        assert_ne!(seen["board"]["frame"], *first);
        assert_eq!(mcp.joined(partial)["board"]["delta"], *delta);
        let same = mcp.small();
        assert!(mcp.joined(same).get("board").is_none());

        let compact = Command::new(env!("CARGO_BIN_EXE_oneiron"))
            .arg("--as")
            .arg(&seat.folder)
            .args(["hook", "compact", "--session", "board-test"])
            .status()
            .unwrap();
        assert!(compact.success());
        let after = mcp.small();
        let fresh = mcp.joined(after);
        assert!(
            fresh["board"]["keyframe"]
                .as_str()
                .unwrap()
                .contains("taken")
        );
        assert!(fresh["board"].get("delta").is_none());

        seat.finish(&task);
        let changed = mcp.small();
        let reset = mcp.joined(changed);
        assert_eq!(reset["board"]["changes"][0]["key"], format!("tasks:{task}"));
    });
}

#[test]
fn failed_line_does_not_consume_the_completion() {
    with_seat(|seat| {
        let task = seat.create("Check the compass");
        seat.owner("tasks.take", json!({"task":task}));
        let server = host_mcp::Server {
            door: seat.socket.clone(),
            folder: Some(seat.folder.clone()),
            key: Some(OwnKey::open(&seat.folder).unwrap()),
            place: Some(json!(seat.place).to_string()),
            forms: host_node::forms::Forms::walked(&[pack_context_board::forms, pack_tasks::forms]),
        };
        let replies = host_mcp::Replies::new(host_mcp::DEFAULT_BUDGET);
        let init = json!({"id":1, "method":"initialize"});
        let setup = server.answer_within(&replies, &init.to_string()).unwrap();
        assert!(setup.contains("Check the compass"));
        seat.finish(&task);
        let request = json!({"id":2, "method":"tools/call", "params":{
            "name":"setting_read", "arguments":{"args":"vault.crypto_policy"}
        }})
        .to_string();
        let mut short = [0_u8; 16];
        let failed = server.serve_within(&replies, request.as_bytes(), &mut short[..]);
        assert!(failed.is_err());
        let mut sent = Vec::new();
        server
            .serve_within(&replies, request.as_bytes(), &mut sent)
            .unwrap();
        let retry: Value = serde_json::from_slice(&sent).unwrap();
        let reset = decoded(&retry["result"]);
        assert_eq!(reset["changes"][0]["key"], format!("tasks:{task}"));
    });
}
