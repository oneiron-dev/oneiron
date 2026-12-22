//! Row session-out-as-redacted-messages: `oneiron session-messages SESSION`, the real program,
//! against a door on a scratch socket. The door stands in for the neighbouring service
//! `talk.read.session`: it keeps one session in memory, hands out its messages as the graph keeps
//! them (never a Messages reply) and records each call. Every secret is made when the test runs.
use host_node::door;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

const SESSION: &str = "session-tides-1";
const MARK: &str = "[redacted]";

/// What the neighbouring service keeps, and what it was asked.
struct Kept {
    /// The session's messages, by the pages they are read in.
    pages: Vec<Vec<Value>>,
    /// The payloads kept apart from their messages.
    payloads: BTreeMap<String, Vec<u8>>,
    /// The most bytes of a payload one read gives.
    chunk: usize,
    asked: Mutex<Vec<Value>>,
}

impl Kept {
    /// The answer to one request, as the host's door writes it.
    fn answer(&self, request: &Value) -> Value {
        let done = |output: Value| {
            let result = json!({"answer": "done", "output": output, "receipt": null});
            json!({"jsonrpc": "2.0", "id": request["id"], "result": result})
        };
        if request["method"] == "beat" {
            return done(Value::Null);
        }
        self.asked.lock().unwrap().push(request["params"].clone());
        self.read(request)
            .map_or_else(|| refused(&request["id"]), done)
    }

    fn read(&self, request: &Value) -> Option<Value> {
        let (params, args) = (&request["params"], &request["params"]["args"]);
        let mine = args["session"] == SESSION && params["verb"] == "talk.read.session";
        if request["method"] != "call" || !mine {
            return None;
        }
        if let Some(binding) = args.get("binding") {
            let payload = self.payloads.get(binding.as_str()?)?;
            let from = usize::try_from(args["offset"].as_u64()?).ok()?;
            let to = payload.len().min(from + self.chunk);
            let next = (to < payload.len()).then_some(to);
            return Some(json!({"bytes": payload.get(from..to)?, "next": next}));
        }
        let page = match args.get("after") {
            None => 0,
            Some(after) => after["page"].as_u64()?.try_into().ok()?,
        };
        let next = (page + 1 < self.pages.len()).then(|| json!({"page": page + 1}));
        Some(json!({"messages": self.pages.get(page)?, "next": next}))
    }
}

fn refused(id: &Value) -> Value {
    let data = json!({"word": "talk.no_session", "why": format!("no {SESSION} here")});
    let error = json!({"code": 1, "message": format!("refused: {SESSION}"), "data": data});
    json!({"jsonrpc": "2.0", "id": id, "error": error})
}

/// The recording door on its scratch socket.
struct Door {
    folder: tempfile::TempDir,
    kept: Arc<Kept>,
}

impl Door {
    fn keeping(pages: Vec<Vec<Value>>) -> Self {
        Self::with(pages, BTreeMap::new(), 1)
    }

    fn with(pages: Vec<Vec<Value>>, payloads: BTreeMap<String, Vec<u8>>, chunk: usize) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let listener = UnixListener::bind(folder.path().join("door")).unwrap();
        let asked = Mutex::default();
        let kept = Arc::new(Kept {
            pages,
            payloads,
            chunk,
            asked,
        });
        let serving = Arc::clone(&kept);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let stream = stream.unwrap();
                let mut line = String::new();
                BufReader::new(&stream).read_line(&mut line).unwrap();
                if let Ok(request) = serde_json::from_str(&line) {
                    let _ = writeln!(&stream, "{}", serving.answer(&request));
                }
            }
        });
        Self { folder, kept }
    }

    fn socket(&self) -> PathBuf {
        self.folder.path().join("door")
    }

    /// The program itself, with nothing of this machine but the door.
    fn export(&self, session: &str) -> Output {
        program(&["session-messages", session], Some(self.socket()))
    }

    /// The history that comes out, whole and alone: nothing on stderr, and the same twice.
    fn history(&self) -> Value {
        let out = self.export(SESSION);
        assert!(out.status.success(), "{out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stderr), "");
        assert_eq!(self.export(SESSION).stdout, out.stdout, "a second run");
        serde_json::from_slice(&out.stdout).expect("stdout is one JSON object")
    }

    /// The arguments of the calls so far, each checked to be a read of this session.
    fn reads(&self) -> Vec<Value> {
        let asked = self.kept.asked.lock().unwrap();
        for call in asked.iter() {
            assert_eq!(call["verb"], "talk.read.session");
            assert_eq!(call["args"]["session"], SESSION);
            assert_eq!(
                call.as_object().unwrap().len(),
                2,
                "a verb and its args: {call}"
            );
        }
        asked.iter().map(|call| call["args"].clone()).collect()
    }
}

fn program(args: &[&str], socket: Option<PathBuf>) -> Output {
    let mut program = Command::new(env!("CARGO_BIN_EXE_oneiron"));
    program.env_clear().args(args);
    if let Some(socket) = socket {
        program.env(door::DOOR_VAR, socket);
    }
    program.output().unwrap()
}

/// A key of a provider's shape: none is or was anyone's.
fn key(letters: &str) -> String {
    format!("sk-{}", letters.repeat(48 / letters.len()))
}

/// One message as the graph keeps it: the parsed message's fields, its parts in order and the
/// model that was stated.
fn message(id: &str, role: &str, parts: Value) -> Value {
    let texts = parts
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part["kind"] == "text");
    let spoken: String = texts.filter_map(|part| part["text"].as_str()).collect();
    json!({
        "messageId": id,
        "conversationId": "thread-1",
        "platformSource": "claude-code",
        "role": role,
        "speakerId": null,
        "content": spoken,
        "occurredAt": 1_766_400_000_000_i64,
        "recordedAt": 1_766_400_100_000_i64,
        "parts": parts,
        "model": "stand-in-model-a",
        "cwd": "/work",
        "branch": "main",
    })
}

fn text(text: &str) -> Value {
    json!({"kind": "text", "text": text})
}

fn call(id: &str, name: &str, input: Value) -> Value {
    json!({"kind": "tool_call", "id": id, "name": name, "input": input})
}

fn result(id: &str, output: Value) -> Value {
    json!({"kind": "tool_result", "id": id, "output": output, "is_error": false})
}

/// The blocks of the wire that a text, a call and a result come out as.
fn block(text: &str) -> Value {
    json!({"type": "text", "text": text})
}

fn used(id: &str, name: &str, input: Value) -> Value {
    json!({"type": "tool_use", "id": id, "name": name, "input": input})
}

fn done(id: &str, content: &str) -> Value {
    json!({"type": "tool_result", "tool_use_id": id, "content": content, "is_error": false})
}

/// The case of the row: a user asks, the assistant calls a tool, the tool answers with an error
/// that holds a secret.
#[test]
fn a_stored_session_comes_out_as_messages_with_its_secret_replaced() {
    let key = key("Ab37");
    let input = json!({"path": "tide.env", "range": {"from": 1, "lines": [2, 3]}, "raw": false});
    let stored = vec![
        message(
            "m-1",
            "user",
            json!([text("Which port has the tide service?")]),
        ),
        message(
            "m-2",
            "assistant",
            json!([
                {"kind": "reasoning", "text": "The settings say.", "signature": "c2lnbmVk"},
                text("I will read the settings."),
                {"kind": "tool_call", "id": "toolu_01", "name": "read_file", "input": input},
            ]),
        ),
        message(
            "m-3",
            "tool",
            json!([{
                "kind": "tool_result",
                "id": "toolu_01",
                "output": format!("line 1 opens with {key} and line 2 does not parse"),
                "is_error": true,
            }]),
        ),
    ];
    let door = Door::keeping(vec![stored.clone()]);

    let out = door.export(SESSION);
    assert!(out.status.success(), "{out:?}");
    let history: Value = serde_json::from_slice(&out.stdout).expect("one JSON object");
    let told = json!({"messages": [
        {"role": "user", "content": [block("Which port has the tide service?")]},
        {"role": "assistant", "content": [
            {"type": "thinking", "thinking": "The settings say.", "signature": "c2lnbmVk"},
            block("I will read the settings."),
            {"type": "tool_use", "id": "toolu_01", "name": "read_file", "input": input},
        ]},
        {"role": "user", "content": [{
            "type": "tool_result",
            "tool_use_id": "toolu_01",
            "content": format!("line 1 opens with {MARK} and line 2 does not parse"),
            "is_error": true,
        }]},
    ]});
    assert_eq!(history, told);
    for (name, bytes) in [("stdout", &out.stdout), ("stderr", &out.stderr)] {
        assert!(
            !String::from_utf8_lossy(bytes).contains(&key),
            "the secret is on {name}"
        );
    }
    assert_eq!(door.history(), told);
    // Three runs, three reads of the session, and nothing else was asked of the door.
    assert_eq!(door.reads(), vec![json!({"session": SESSION}); 3]);

    let call = json!({"verb": "talk.read.session", "args": {"session": SESSION}});
    let fresh = door::ask(&door.socket(), "call", &call).unwrap();
    assert_eq!(fresh["result"]["output"]["messages"], Value::Array(stored));
    assert!(
        fresh.to_string().contains(&key),
        "the original still holds what was said"
    );
}

/// A session longer than one page, with payloads the door keeps apart and hands out in pieces
/// that cut through letters and through a secret.
#[test]
fn pages_and_payloads_are_read_whole_before_they_are_told() {
    let key = key("Cd46");
    let long = "Der Zähler läuft: \u{1f30a} höchster Stand.\n".repeat(400);
    let output = format!("{long}then {key} and the last line");
    let input = json!({"files": [{"name": "a.txt", "text": "ä".repeat(300)}], "dry": true});
    let nested = "über alles ".repeat(50);
    let payloads = BTreeMap::from([
        ("content-1".to_owned(), long.clone().into_bytes()),
        ("input-1".to_owned(), input.to_string().into_bytes()),
        ("output-1".to_owned(), output.clone().into_bytes()),
        (
            "output-2".to_owned(),
            json!(output).to_string().into_bytes(),
        ),
        ("nested-1".to_owned(), nested.clone().into_bytes()),
        ("image-1".to_owned(), vec![0x89, b'P', b'N', b'G', 0xff]),
        (
            "parts-1".to_owned(),
            json!([text(&long), text("And?")]).to_string().into_bytes(),
        ),
    ]);
    let apart = |binding: &str| json!({"binding": binding, "length": payloads[binding].len()});
    let mut previewed = apart("output-1");
    previewed["preview"] = json!("Der Zähler");
    let mut said = message("m-1", "user", Value::Null);
    said["content"] = apart("content-1");
    let picture = |data: Value| json!({"type": "base64", "media_type": "image/png", "data": data});
    let own = json!({"binding": "Ctrl+K", "length": 2, "to": "menu"});
    let tools = json!([
        call("c-1", "write", apart("input-1")),
        call("c-2", "note", json!({"of": [apart("nested-1")]})),
        call("c-3", "bind", own.clone()),
    ]);
    let results = json!([
        result("c-1", previewed),
        result("c-2", apart("output-2")),
        {"kind": "image", "source": picture(apart("image-1"))},
    ]);
    let mut last = message("m-4", "user", Value::Null);
    last["parts"] = apart("parts-1");
    let pages = vec![
        vec![said],
        vec![message("m-2", "assistant", tools)],
        vec![message("m-3", "tool", results), last],
    ];
    let door = Door::with(pages, payloads.clone(), 1021);

    let kept = format!("{long}then {MARK} and the last line");
    let told = json!({"messages": [
        {"role": "user", "content": [block(&long)]},
        {"role": "assistant", "content": [
            used("c-1", "write", input),
            used("c-2", "note", json!({"of": [nested]})),
            used("c-3", "bind", own),
        ]},
        {"role": "user", "content": [
            done("c-1", &kept),
            done("c-2", &kept),
            {"type": "image", "source": picture(json!("iVBOR/8="))},
        ]},
        {"role": "user", "content": [block(&long), block("And?")]},
    ]});
    assert_eq!(door.history(), told);
    let reads = door.reads();
    let pages: Vec<_> = reads
        .iter()
        .filter(|args| args.get("binding").is_none())
        .collect();
    let after = |page: u64| json!({"session": SESSION, "after": {"page": page}});
    assert_eq!(
        pages[..3],
        [&json!({"session": SESSION}), &after(1), &after(2)]
    );
}

/// Secrets in every kind of field, some cut in two by a chunk or a message, some told only by the
/// name of their field: none comes out and every word around them does.
#[test]
fn no_field_lets_a_secret_out_and_the_words_around_it_stay() {
    let (key, other) = (key("Ab37"), key("Ef58"));
    let word = "hunter".repeat(2) + "42";
    let (head, tail) = key.split_at(20);
    let label = ["PRIVATE", "KEY"].join(" ");
    let pem = format!(
        "-----BEGIN {label}-----\n{0}\n{0}\n-----END {label}-----",
        "MIIEvAbc09+/".repeat(5)
    );
    let account = |key: &str| json!({"client": "tide", "private_key": key, "scopes": ["read"]});
    let stored = vec![
        message(
            "m-1",
            "system",
            json!([text(&format!("Never print {key}."))]),
        ),
        message("m-2", "developer", json!([text("Answer in one line.")])),
        message(
            "m-3",
            "user",
            json!([text(&format!("My first half is {head}"))]),
        ),
        message(
            "m-4",
            "user",
            json!([text(&format!("{tail} and that was all of it."))]),
        ),
        message(
            "m-5",
            "assistant",
            json!([
                {"kind": "reasoning", "text": format!("They gave {head}"), "signature": "s-1"},
                {"kind": "reasoning", "text": format!("{tail} in two."), "signature": other},
                {"kind": "reasoning", "text": "", "data": format!("opaque {other}")},
                call("c-1", "sign_in", json!({"with": [{"user": "ann", "password": word}, 7]})),
            ]),
        ),
        message(
            "m-6",
            "tool",
            json!([
                result("c-1", json!(format!("ann is in\nwith {word}\tas asked"))),
                result("c-1", json!(account(&pem).to_string())),
                result("c-1", account(&pem)),
                {"kind": "image", "url": format!("https://tide.example/{key}/map.png")},
            ]),
        ),
    ];
    let door = Door::keeping(vec![stored]);

    let out = door.export(SESSION);
    for bytes in [&out.stdout, &out.stderr] {
        let bytes = String::from_utf8_lossy(bytes);
        for secret in [&key, &other, &word, head, tail, "MIIEvAbc09"] {
            assert!(!bytes.contains(secret), "{bytes}");
        }
    }
    let account = account(MARK).to_string();
    let told = json!({
        "system": format!("Never print {MARK}.\n\nAnswer in one line."),
        "messages": [
            {"role": "user", "content": [block(&format!("My first half is {MARK}"))]},
            {"role": "user", "content": [block(&format!("{MARK} and that was all of it."))]},
            {"role": "assistant", "content": [
                {"type": "thinking", "thinking": format!("They gave {MARK}"), "signature": "s-1"},
                {"type": "thinking", "thinking": format!("{MARK} in two."), "signature": MARK},
                {"type": "redacted_thinking", "data": format!("opaque {MARK}")},
                used("c-1", "sign_in", json!({"with": [{"user": "ann", "password": MARK}, 7]})),
            ]},
            {"role": "user", "content": [
                done("c-1", &format!("ann is in\nwith {MARK}\tas asked")),
                done("c-1", &account),
                done("c-1", &account),
                {"type": "image", "source": {
                    "type": "url",
                    "url": format!("https://tide.example/{MARK}/map.png"),
                }},
            ]},
        ],
    });
    assert_eq!(door.history(), told);
}

/// Two calls whose ids hold secrets stay two, each with its own result; an id the source left out
/// links nothing, and an error bit it left out is not made up.
#[test]
fn calls_and_results_stay_linked_when_their_ids_are_redacted() {
    let (first, second) = (
        format!("call_{}", key("Ab37")),
        format!("call_{}", key("Cd46")),
    );
    let mut unsaid = result("", json!("found"));
    unsaid
        .as_object_mut()
        .unwrap()
        .retain(|name, _| name != "is_error" && name != "id");
    let parts = |parts: Value| message("m", "assistant", parts);
    let stored = vec![
        parts(json!([
            call(&first, "look", json!({})),
            call(&second, "look", json!({}))
        ])),
        parts(json!([
            result(&second, json!("two")),
            result(&first, json!("one"))
        ])),
        parts(json!([
            call("c-3", "look", json!({})),
            call("", "look", json!({}))
        ])),
        parts(json!([unsaid, result("c-3", json!("three"))])),
    ];
    let door = Door::keeping(vec![stored]);

    let (first, second) = (format!("call_{MARK}"), format!("call_{MARK}-2"));
    let look = |id: &str| used(id, "look", json!({}));
    let unsaid = json!({"type": "tool_result", "tool_use_id": "local_result", "content": "found"});
    let told = json!({"messages": [
        {"role": "assistant", "content": [look(&first), look(&second)]},
        {"role": "user", "content": [done(&second, "two"), done(&first, "one")]},
        {"role": "assistant", "content": [look("c-3"), look("local_call")]},
        {"role": "user", "content": [unsaid, done("c-3", "three")]},
    ]});
    assert_eq!(door.history(), told);
}

/// What the wire has no form for is told whole all the same: an input that is no object, an
/// output that is no text, a part of an unknown kind, a message without parts.
#[test]
fn payloads_of_any_form_come_out_whole() {
    let listed = json!([{"type": "text", "text": "a \"b\""}, {"blob": "sha256:00ff"}, 1.5, null]);
    let mut spoken = message("m-1", "user", json!([text("Only said.")]));
    spoken["parts"] = Value::Null;
    let odd = json!({"kind": "handoff", "to": "gardener", "at": [1, 2]});
    let unsaid = json!({"kind": "tool_call", "id": "c-4", "name": "now"});
    let stored = vec![
        spoken,
        message(
            "m-2",
            "assistant",
            json!([
                call("c-1", "shell", json!("ls -la \"$HOME\"")),
                call("c-2", "pick", json!([1, "two"])),
                call("c-3", "none", Value::Null),
                unsaid,
                odd,
            ]),
        ),
        message(
            "m-3",
            "tool",
            json!([
                result("c-1", listed.clone()),
                result("c-2", json!(7)),
                result("c-3", Value::Null),
            ]),
        ),
        message("m-4", "assistant", json!([])),
    ];
    let told = json!({"messages": [
        {"role": "user", "content": [block("Only said.")]},
        {"role": "assistant", "content": [
            used("c-1", "shell", json!({"input": "ls -la \"$HOME\""})),
            used("c-2", "pick", json!({"input": [1, "two"]})),
            used("c-3", "none", json!({"input": null})),
            used("c-4", "now", json!({})),
            block(&odd.to_string()),
        ]},
        {"role": "user", "content": [
            done("c-1", &listed.to_string()),
            done("c-2", "7"),
            done("c-3", "null"),
        ]},
    ]});
    assert_eq!(Door::keeping(vec![stored]).history(), told);
}

/// A read that fails leaves stdout empty, and says so without a word of the session or its name.
#[test]
fn a_session_that_cannot_be_read_whole_gives_nothing() {
    let output = format!("opens with {}", key("Ab37"));
    let short = json!({"binding": "output-1", "length": output.len() + 1});
    let gone = json!({"binding": "output-2", "length": 9});
    let payloads = BTreeMap::from([("output-1".to_owned(), output.into_bytes())]);
    let door = |part: Value| {
        Door::with(
            vec![vec![message("m-1", "tool", json!([part]))]],
            payloads.clone(),
            8,
        )
    };
    let refused = "session-messages: the door refused the read: \"talk.no_session\"\n";
    let broken = "session-messages: a payload of the session did not come whole\n";
    for (out, code, says) in [
        (door(text("hello")).export("session-other"), 1, refused),
        (door(result("c-1", gone)).export(SESSION), 1, refused),
        (door(result("c-1", short)).export(SESSION), 1, broken),
        (
            program(&["session-messages"], None),
            2,
            "usage: oneiron session-messages SESSION\n",
        ),
        (
            program(&["session-messages", SESSION], None),
            2,
            "host.no_door",
        ),
    ] {
        assert_eq!(out.status.code(), Some(code), "{out:?}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(says),
            "{out:?}"
        );
        assert!(
            !String::from_utf8_lossy(&out.stderr).contains("session-other"),
            "{out:?}"
        );
    }
}

/// A tool may have handled a value of its own that looks like a kept payload, one of another
/// session say. The door knows none by that name, so it stays as stored, and stderr says so.
#[test]
fn a_tools_own_value_that_looks_like_a_kept_payload_stays() {
    let output = json!({"messages": [{"content": {"binding": "of-another", "length": 70_000}}]});
    let door = Door::keeping(vec![vec![message(
        "m-1",
        "tool",
        json!([result("c-1", output.clone())]),
    )]]);
    let out = door.export(SESSION);
    assert!(out.status.success(), "{out:?}");
    let history: Value = serde_json::from_slice(&out.stdout).unwrap();
    let told = json!([{"role": "user", "content": [done("c-1", &output.to_string())]}]);
    assert_eq!(history, json!({"messages": told}));
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(
        said.contains("1 value(s) of a tool") && !said.contains("of-another"),
        "{said}"
    );
}
