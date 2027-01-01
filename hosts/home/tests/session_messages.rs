//! Session export must fetch every page and binding before it can redact across message boundaries.
use proofs_host::program::program;
use proofs_host::seats::at_a_door;
use proofs_host::shows;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::process::{Command, Output};

type Payloads = BTreeMap<&'static str, Vec<u8>>;

const SESSION: &str = "session-tides-1";
const MARK: &str = "[redacted]";
/// The most bytes of a payload one read gives: it cuts through letters and through a secret.
const CHUNK: usize = 1021;

fn export(session: &str, pages: &[Value], payloads: &Payloads) -> Output {
    let read = |args: &Value| -> Option<Value> {
        if args["session"] != SESSION {
            return None;
        }
        if let Some(binding) = args.get("binding") {
            let payload = payloads.get(binding.as_str()?)?;
            let from = args["offset"].as_u64()? as usize;
            let to = payload.len().min(from + CHUNK);
            let next = (to < payload.len()).then_some(to);
            return Some(json!({"bytes": payload[from..to], "next": next}));
        }
        let after = args.get("after").and_then(|after| after["page"].as_u64());
        let page = after.unwrap_or(0) as usize;
        let next = (page + 1 < pages.len()).then(|| json!({"page": page + 1}));
        Some(json!({"messages": pages[page], "next": next}))
    };
    let answer = |request: &Value| {
        let refused = json!({"error": {"code": 1, "message": "refused", "data": {"word": "talk.no_session", "why": "session-other"}}});
        let done =
            |output| json!({"result": {"answer": "done", "output": output, "receipt": null}});
        Some(read(&request["params"]["args"]).map_or(refused, done))
    };
    let folder = tempfile::tempdir().unwrap();
    at_a_door(folder.path(), answer, |door| {
        let mut command = Command::new(program());
        command.env_clear().env("ONEIRON_DOOR", door);
        command.args(["session-messages", session]);
        command.output().unwrap()
    })
}

fn history(out: Output) -> Value {
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    serde_json::from_slice(&out.stdout).unwrap()
}

/// A key of a provider's shape: none is or was anyone's.
fn key(letters: &str) -> String {
    format!("sk-{}", letters.repeat(48 / letters.len()))
}

fn message(role: &str, parts: Value) -> Value {
    json!({"messageId": "m", "conversationId": "c", "platformSource": "claude-code", "role": role, "speakerId": null, "content": "", "occurredAt": 1, "recordedAt": 2, "parts": parts, "model": "m", "cwd": "/work", "branch": "main"})
}

fn text(text: &str) -> Value {
    json!({"kind": "text", "text": text})
}

fn call(id: &str, input: Value) -> Value {
    json!({"kind": "tool_call", "id": id, "name": "look", "input": input})
}

fn result(id: &str, output: Value) -> Value {
    json!({"kind": "tool_result", "id": id, "output": output, "is_error": false})
}

/// The blocks of the wire a text, a call and a result come out as.
fn block(text: &str) -> Value {
    json!({"type": "text", "text": text})
}

fn used(id: &str, input: Value) -> Value {
    json!({"type": "tool_use", "id": id, "name": "look", "input": input})
}

fn told(id: &str, content: &str) -> Value {
    json!({"type": "tool_result", "tool_use_id": id, "content": content, "is_error": false})
}

#[test]
fn pages_and_payloads_are_read_whole_before_they_are_told() {
    let long = "Der Zähler läuft: \u{1f30a} höchster Stand.\n".repeat(100);
    let output = format!("{long}then {} and the last line", key("Cd46"));
    let input = json!({"files": ["ä".repeat(600)], "dry": true});
    let payloads = Payloads::from([
        ("output", output.into_bytes()),
        ("input", serde_json::to_vec(&input).unwrap()),
    ]);
    let apart = |binding: &str| json!({"binding": binding, "length": payloads[binding].len()});
    let pages = [
        json!([message("user", json!([text("Only said.")]))]),
        json!([message(
            "assistant",
            json!([
                call("c-1", apart("input")),
                call("c-2", json!("ls -la")),
                call("c-3", Value::Null)
            ])
        )]),
        json!([message(
            "tool",
            json!([
                result("c-1", apart("output")),
                result("c-2", json!([1.5, null]))
            ])
        )]),
    ];
    let kept = format!("{long}then {MARK} and the last line");
    shows!(history(export(SESSION, &pages, &payloads)), {"messages": [
        {"role": "user", "content": [block("Only said.")]},
        {"role": "assistant", "content": [used("c-1", input), used("c-2", json!({"input": "ls -la"})), used("c-3", json!({"input": null}))]},
        {"role": "user", "content": [told("c-1", &kept), told("c-2", "[1.5,null]")]}
    ]});
    // One payload short of its length, one that is gone, another session: nothing on stdout, no name on stderr.
    let mut short = apart("output");
    short["length"] = json!(payloads["output"].len() + 1);
    let gone = json!({"binding": "gone", "length": 9});
    for (session, part) in [
        (SESSION, short),
        (SESSION, gone),
        ("session-other", json!("x")),
    ] {
        let page = json!([message("tool", json!([result("c", part)]))]);
        let out = export(session, &[page], &payloads);
        assert_eq!((out.status.code(), out.stdout.len()), (Some(1), 0));
        let why = String::from_utf8_lossy(&out.stderr);
        assert!(!why.contains("session-other"), "{why}");
    }
}

#[test]
fn binary_tool_outputs_keep_their_bytes_in_standard_base64() {
    let parts = (1..=3)
        .map(|n| {
            result(
                &n.to_string(),
                json!({"binding": n.to_string(), "length": n}),
            )
        })
        .collect();
    let page = json!([message("tool", Value::Array(parts))]);
    let payloads = Payloads::from([
        ("1", vec![255]),
        ("2", vec![255, 238]),
        ("3", vec![255, 238, 0]),
    ]);
    shows!(history(export(SESSION, &[page], &payloads)), {"messages": [
        {"role": "user", "content": [told("1", "/w=="), told("2", "/+4="), told("3", "/+4A")]}
    ]});
}

#[test]
fn no_field_lets_a_secret_out_and_the_words_around_it_stay() {
    let (key, other, password) = (key("Ab37"), key("Ef58"), "hunter".repeat(2) + "42");
    let (head, tail) = key.split_at(20);
    let label = ["PRIVATE", "KEY"].join(" ");
    let pem = format!(
        "-----BEGIN {label}-----\n{0}\n{0}\n-----END {label}-----",
        "MIIEvAbc09+/".repeat(5)
    );
    let [first, second] = [&key, &other].map(|key| format!("call_{key}"));
    let sign_in = |password: &str| json!({"with": [{"user": "ann", "password": password}, 7]});
    let page = json!([
        message("system", json!([text(&format!("Never print {key}."))])),
        // One key in two halves, over two messages.
        message("user", json!([text(&format!("My first half is {head}"))])),
        message(
            "user",
            json!([text(&format!("{tail} and that was all of it."))])
        ),
        message(
            "assistant",
            json!([{"kind": "reasoning", "text": format!("They gave {key}"), "signature": other}, call(&first, sign_in(&password)), call(&second, json!({}))])
        ),
        message(
            "tool",
            json!([result(&second, json!({"private_key": pem, "scopes": ["read"]})), result(&first, json!(format!("ann is in\nwith {password}\tas asked"))), {"kind": "image", "url": format!("https://tide.example/{key}/map.png")}])
        ),
    ]);
    let out = export(SESSION, &[page], &Payloads::new());
    for bytes in [&out.stdout, &out.stderr] {
        let bytes = String::from_utf8_lossy(bytes);
        for secret in [&key, &other, &password, head, tail, "MIIEvAbc09"] {
            assert!(!bytes.contains(secret), "{bytes}");
        }
    }
    let [first, second] = ["", "-2"].map(|n| format!("call_{MARK}{n}"));
    let account = json!({"private_key": MARK, "scopes": ["read"]}).to_string();
    shows!(history(out), {"system": format!("Never print {MARK}."), "messages": [
        {"role": "user", "content": [block(&format!("My first half is {MARK}"))]},
        {"role": "user", "content": [block(&format!("{MARK} and that was all of it."))]},
        {"role": "assistant", "content": [{"type": "thinking", "thinking": format!("They gave {MARK}"), "signature": MARK}, used(&first, sign_in(MARK)), used(&second, json!({}))]},
        {"role": "user", "content": [told(&second, &account), told(&first, &format!("ann is in\nwith {MARK}\tas asked")), {"type": "image", "source": {"type": "url", "url": format!("https://tide.example/{MARK}/map.png")}}]}
    ]});
}
