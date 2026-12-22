//! The model's view of a tool's reply at the public server (row mcp-shows-vault-ids-for-models): a call that asks for
//! it, or a session that has it, shows the vault's short IDs in the reply's text, its structured copy and its parts.
//!
//! The door is a stand-in on a Unix socket. It gives the model's output beside the full one to a call told with
//! `id_view`, as the door's own projection stands there, and keeps what each call told it. The server is the real one:
//! [`Server::answer`], a session of its own ([`Server::answer_within`]), and [`host_mcp::command`] in a process of its
//! own for what a command line and the environment say.

use host_door_client::OwnKey;
use host_mcp::{Replies, Server};
use host_node::forms::Forms;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// A full ID as the door writes one: its rule's byte, then 32 bytes, in hex.
fn full(byte: u8) -> String {
    format!("01{}", format!("{byte:02x}").repeat(32))
}

const NOTE: u8 = 0xa1;
const PERSON: u8 = 0xb2;

/// A path of this process's own under the system's temporary folder.
fn fresh_path() -> PathBuf {
    static TAKEN: AtomicUsize = AtomicUsize::new(0);
    let n = TAKEN.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("mcp-model-id-{}-{n}", std::process::id()))
}

/// A door that answers each call by its params, and the params of every call it was told.
struct Door {
    at: PathBuf,
    told: Arc<Mutex<Vec<Value>>>,
}

impl Door {
    fn new(answer: impl Fn(&Value) -> Value + Send + 'static) -> Door {
        let at = fresh_path();
        let _ = std::fs::remove_file(&at);
        let listener = UnixListener::bind(&at).expect("the stand-in door binds");
        let told = Arc::new(Mutex::new(Vec::new()));
        let calls = told.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.expect("a connection");
                let mut line = String::new();
                let _ = BufReader::new(&stream).read_line(&mut line);
                let Ok(request) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let mut reply = match request["method"].as_str() {
                    Some("call") => {
                        calls.lock().unwrap().push(request["params"].clone());
                        answer(&request["params"])
                    }
                    Some("challenge") => json!({"result": {"challenge": {
                        "vault": null, "machine": full(7), "nonce": vec![7; 32], "at": 1
                    }}}),
                    _ => json!({"result": {}}),
                };
                reply["jsonrpc"] = json!("2.0");
                reply["id"] = json!(1);
                let _ = writeln!(stream, "{reply}");
            }
        });
        Door { at, told }
    }

    /// The params of the calls of `verb`, oldest first.
    fn told(&self, verb: &str) -> Vec<Value> {
        let told = self.told.lock().unwrap();
        told.iter().filter(|p| p["verb"] == verb).cloned().collect()
    }

    fn server(&self, place: Option<&str>) -> Server {
        Server {
            door: self.at.clone(),
            key: None,
            folder: None,
            place: place.map(str::to_owned),
            forms: Forms::walked(&[]),
        }
    }

    /// The whole reply to one request, in a session of its own that has no view.
    fn reply(&self, request: &Value) -> Value {
        ask(&self.server(None), &Replies::new(0), request)
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.at);
    }
}

fn ask(server: &Server, replies: &Replies, request: &Value) -> Value {
    let line = server.answer_within(replies, &request.to_string());
    serde_json::from_str(&line.expect("a request is answered")).expect("a reply is JSON")
}

/// A done answer: the full output and its bytes, and the model's output beside them for a call that asks for it.
fn done(params: &Value, output: Value, model: Value) -> Value {
    let mut result = json!({
        "answer": "done", "output": output, "output_raw": "a1b2", "receipt": {"written": 0}
    });
    if params["id_view"] == "model" {
        result["model_output"] = model;
    }
    json!({ "result": result })
}

fn verb(name: &str) -> Value {
    json!({
        "name": name, "input": "notes.form.note_named", "output": "notes.form.brief",
        "writes": false, "power": "memory.read", "granted": true
    })
}

const VIEW: &str = "notes.brief.view";

/// The output of [`VIEW`]: an ID nested in a record beside its title, and one in a list.
fn brief(note: &str, person: &str) -> Value {
    json!({"note": {"note": note, "title": "Tide tables for pr12"}, "readers": [person], "open": 2})
}

fn whole_brief() -> Value {
    brief(&full(NOTE), &full(PERSON))
}

fn short_brief() -> Value {
    brief("nt5", "pr12")
}

/// A door that knows the model's view.
fn brief_door() -> Door {
    Door::new(|params| match params["verb"].as_str() {
        Some(VIEW) => done(params, whole_brief(), short_brief()),
        _ => done(params, json!([verb(VIEW)]), Value::Null),
    })
}

fn call(name: &str, arguments: Value) -> Value {
    json!({
        "jsonrpc": "2.0", "id": 7, "method": "tools/call",
        "params": {"name": name, "arguments": arguments}
    })
}

/// The same request in revision 2026-07-28, which each request names.
fn current(mut request: Value) -> Value {
    request["params"]["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    request
}

/// A request in the revisions a session's `initialize` decides, and in the one each request names.
const REVISIONS: [fn(Value) -> Value; 2] = [|request| request, current];

/// The text of a reply.
fn text(reply: &Value) -> &str {
    let text = reply["result"]["content"][0]["text"].as_str();
    text.unwrap_or_else(|| panic!("no text: {reply}"))
}

/// The structured copy of an ordinary tool's reply, which its text says in JSON.
fn copy(reply: &Value) -> &Value {
    let copy = &reply["result"]["structuredContent"];
    assert_eq!(text(reply), copy.to_string(), "{reply}");
    assert_eq!(reply["result"]["isError"], false, "{reply}");
    copy
}

/// An output the door could not read keeps its bytes, and an output of nothing is no missing projection.
#[test]
fn an_unread_output_keeps_its_bytes_in_both_views() {
    let door = Door::new(|params| done(params, Value::Null, Value::Null));
    for view in ["whole", "model"] {
        let reply = door.reply(&call(VIEW, json!({ "view": view })));
        let shown = json!({
            "answer": "done", "output": null, "output_raw": "a1b2", "receipt": {"written": 0}
        });
        assert_eq!(copy(&reply), &shown, "{view}");
    }
}

/// The cursor that a part's first line names, and the slice of the reply after that line.
fn part(reply: &Value) -> (String, String) {
    let (line, slice) = text(reply).split_once('\n').expect("a part's line");
    let (_, cursor) = line.split_once(", cursor ").expect("a cursor");
    let (cursor, _) = cursor.split_once(':').expect("the cursor's end");
    (cursor.to_owned(), slice.to_owned())
}

/// Set in a process that is to be the server of a command line: its words, as JSON.
const SERVES: &str = "MODEL_ID_REPLY_SERVES";

/// Whether this process was started to be a server, which it then was, to the end of its input.
fn served() -> bool {
    let Ok(words) = std::env::var(SERVES) else {
        return false;
    };
    let words: Vec<String> = serde_json::from_str(&words).expect("the words are JSON");
    host_mcp::command(&words, Vec::new).expect("the words are the server's");
    true
}

/// What `oneiron <words>` with `env` alone in its environment answers `requests`, and what it says on its standard
/// error: this program again, at the test `name`, which asks [`served`] first.
fn serve(
    name: &str,
    door: &Door,
    words: &[&str],
    env: &[(&str, &str)],
    requests: &[Value],
) -> (Vec<Value>, String) {
    let mut server = Command::new(std::env::current_exe().expect("this program"))
        .args([name, "--exact", "--nocapture"])
        .env_clear()
        .env(SERVES, json!(words).to_string())
        .env("ONEIRON_DOOR", &door.at)
        .envs(env.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the server starts");
    let input: String = requests.iter().map(|line| format!("{line}\n")).collect();
    // A server that refuses its words has ended, and reads nothing.
    let _ = server.stdin.take().unwrap().write_all(input.as_bytes());
    let out = server.wait_with_output().expect("the server ends");
    let said = String::from_utf8(out.stdout).expect("UTF-8");
    let lines = said.lines().filter(|line| line.starts_with('{'));
    let replies = lines.map(|line| serde_json::from_str(line).expect("a reply is JSON"));
    let errors = String::from_utf8_lossy(&out.stderr).into_owned();
    (replies.collect(), errors)
}

#[test]
fn a_sessions_view_is_its_flag_then_its_environment_then_whole() {
    if served() {
        return;
    }
    let serve = |door: &Door, words: &[&str], env: &[(&str, &str)], requests: &[Value]| {
        let name = "a_sessions_view_is_its_flag_then_its_environment_then_whole";
        serve(name, door, words, env, requests)
    };
    let views = [
        json!({}),
        json!({"note": "nt5"}),
        json!({"view": "whole"}),
        json!({"view": "model"}),
    ];
    let asked = |revision: fn(Value) -> Value| views.clone().map(|view| revision(call(VIEW, view)));
    let requests = REVISIONS.map(asked).concat();
    for (flag, variable, model) in [
        (None, None, false),
        (Some("model"), None, true),
        (None, Some("model"), true),
        (Some("whole"), Some("model"), false),
        (Some("model"), Some("whole"), true),
        (None, Some("short"), false),
    ] {
        let door = brief_door();
        let mut words = vec!["mcp"];
        words.extend(flag.iter().flat_map(|flag| ["--reply-view", flag]));
        let env = variable.map(|word| ("ONEIRON_REPLY_VIEW", word));
        let (replies, errors) = serve(&door, &words, env.as_slice(), &requests);
        assert_eq!(replies.len(), requests.len(), "{errors}");
        let told = door.told(VIEW);
        assert_eq!(told.len(), requests.len());
        let views = [model, model, false, true].repeat(REVISIONS.len());
        for ((reply, params), model) in replies.iter().zip(told).zip(views) {
            let case = format!("{flag:?} {variable:?}: {reply}");
            let shown = if model { short_brief() } else { whole_brief() };
            assert_eq!(params["id_view"] == "model", model, "{case}");
            assert_eq!(
                reply["result"]["structuredContent"]["output"], shown,
                "{case}"
            );
            let said: Value = serde_json::from_str(text(reply)).expect("the text is JSON");
            assert_eq!(said["output"], shown, "{case}");
        }
    }
    for flag in [&["--reply-view", "short"][..], &["--reply-view"][..]] {
        let door = brief_door();
        let (replies, errors) = serve(&door, &[&["mcp"], flag].concat(), &[], &requests);
        assert!(replies.is_empty(), "{replies:?}");
        assert!(errors.contains("[--reply-view model|whole]"), "{errors}");
        assert!(door.told(VIEW).is_empty());
    }
}

/// The session's note of what it wrote is under the full ID, which is how the end of its turn books it.
#[test]
fn a_write_shown_short_is_noted_whole_as_its_sessions() {
    if served() {
        return;
    }
    let folder = fresh_path();
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a key folder");
    OwnKey::make(&folder).expect("a key");
    let door = Door::new(|params| {
        let created = |note: &str| json!({"note": note, "version": 1});
        done(params, created(&full(NOTE)), created("nt5"))
    });
    let key = folder.to_str().expect("UTF-8");
    let (replies, errors) = serve(
        "a_write_shown_short_is_noted_whole_as_its_sessions",
        &door,
        &["--as", key, "mcp", "--reply-view", "model"],
        &[("ONEIRON_SESSION", "s1")],
        &[call("notes.create", json!({"args": {"title": "Tides"}}))],
    );
    let [reply] = replies.as_slice() else {
        panic!("{replies:?} {errors}");
    };
    let shown = &reply["result"]["structuredContent"]["output"];
    assert_eq!(shown, &json!({"note": "nt5", "version": 1}), "{reply}");
    assert!(!reply.to_string().contains(&full(NOTE)), "{reply}");
    let told = door.told("notes.create");
    assert_eq!(told.len(), 1);
    assert_eq!(
        told[0]["id_view"], "model",
        "a call proved by a key is told the view too"
    );
    assert!(told[0]["as"].is_object(), "{}", told[0]);
    assert_eq!(noted(&folder), [full(NOTE)]);
    let _ = std::fs::remove_dir_all(&folder);
}

/// The notes that the key folder says its one session wrote.
fn noted(folder: &Path) -> Vec<String> {
    let sessions = std::fs::read_dir(folder.join(host_node::hook::SESSIONS));
    let files = sessions.expect("a session's note").flatten();
    let texts = files.map(|file| std::fs::read_to_string(file.path()).expect("its notes"));
    texts
        .flat_map(|text| text.lines().map(str::to_owned).collect::<Vec<_>>())
        .collect()
}
