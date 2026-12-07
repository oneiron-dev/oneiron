//! The seat's MCP server at the door (batch read of M2, seat mcp): the tool list as the Grant sees it, the schemas
//! of the forms, the size of a tool's reply, the name a retry needs, and the protocol's error codes.
//!
//! The door here is a stand-in: a Unix socket that answers each line with the JSON-RPC answer this file hands it.
//! Nothing here needs a vault, a key, a build host or `nb`. The server is the real `host_mcp::Server`, driven through
//! `serve` exactly as a harness drives it on its standard input and output.
//!
//! The tests named with a plain sentence are contract checks: they are expected to fail on 3dc0725e7f (the finding),
//! and to pass once the row that mends it lands. The tests named `a_..._is_...` with no finding in this run are
//! closures: they pass on this head and pin the behaviour the company now gets.

use host_mcp::Server;
use host_node::forms::Forms;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Cursor, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

/// A door that answers every request with `answer(params)`, recording each request's params.
struct FakeDoor {
    at: PathBuf,
    seen: Arc<Mutex<Vec<Value>>>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl FakeDoor {
    fn new(answer: impl Fn(&Value) -> String + Send + Sync + 'static) -> FakeDoor {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let at = std::env::temp_dir().join(format!("oneiron-mcp-door-{}-{n}", std::process::id()));
        let _ = std::fs::remove_file(&at);
        let listener = UnixListener::bind(&at).expect("the stand-in door binds");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let answer: Arc<dyn Fn(&Value) -> String + Send + Sync> = Arc::new(answer);
        let thread = {
            let (seen, stop, answer) = (seen.clone(), stop.clone(), answer.clone());
            thread::spawn(move || {
                for stream in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        return;
                    }
                    let Ok(stream) = stream else { continue };
                    let _ = hold(stream, &seen, &*answer);
                }
            })
        };
        FakeDoor { at, seen, stop, thread: Some(thread) }
    }

    /// Every request's params, in the order the door got them.
    fn params(&self) -> Vec<Value> {
        self.seen.lock().expect("the stand-in's record").clone()
    }

    /// The params of every call of `verb` (`pack.list_verbs` included: it is the door's own call).
    fn calls_of(&self, verb: &str) -> Vec<Value> {
        self.params().into_iter().filter(|p| p.get("verb").and_then(Value::as_str) == Some(verb)).collect()
    }
}

impl Drop for FakeDoor {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = UnixStream::connect(&self.at);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = std::fs::remove_file(&self.at);
    }
}

/// One line in, one line out, as the door speaks.
fn hold(stream: UnixStream, seen: &Mutex<Vec<Value>>, answer: &dyn Fn(&Value) -> String) -> std::io::Result<()> {
    let mut out = stream.try_clone()?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line)?;
    let request: Value = serde_json::from_str(&line).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let params = request.get("params").cloned().unwrap_or(Value::Null);
    seen.lock().expect("the stand-in's record").push(params.clone());
    writeln!(out, "{}", answer(&params))?;
    out.flush()
}

fn done(result: Value) -> String {
    json!({"jsonrpc": "2.0", "id": 1, "result": result}).to_string()
}

fn refused(word: &str, why: &str) -> String {
    json!({"jsonrpc": "2.0", "id": 1, "error": {"code": 1, "message": format!("{word}: {why}"), "data": {"word": word, "why": why}}}).to_string()
}

fn server(door: &FakeDoor, place: Option<&str>) -> Server {
    Server { door: door.at.clone(), key: None, folder: None, place: place.map(str::to_string), forms: Forms::walked(&[]) }
}

/// Drives `serve` with `messages`, one JSON object a line, and reads the answers.
fn run(server: &Server, messages: &[Value]) -> Vec<Value> {
    let input: String = messages.iter().map(|m| format!("{m}\n")).collect();
    let mut out = Vec::new();
    server.serve(Cursor::new(input.into_bytes()), &mut out).expect("the server serves");
    String::from_utf8(out).expect("the answers are UTF-8").lines().map(|line| serde_json::from_str(line).expect("each answer is one JSON line")).collect()
}

/// The first `n` characters of a text (never a byte slice: a reply holds any script).
fn head(text: &str, n: usize) -> String {
    text.chars().take(n).collect()
}

fn list() -> Value {
    json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})
}

fn call(name: &str, arguments: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": name, "arguments": arguments}})
}

// ---------------------------------------------------------------------------------------------------------------
// Closures: what the company now gets on 3dc0725e7f.
// ---------------------------------------------------------------------------------------------------------------

/// The seat's list is the granted verbs alone, each with the fields of its form and the required ones marked; a verb
/// the Grant does not give is not listed, and a verb of a pack this program did not walk keeps its form's name alone.
/// (Rows hole-seat-tools and hole-tool-fields; ja-ocr's 2026-12-07 05:10 hole 3.)
#[test]
fn a_seats_list_is_the_granted_verbs_with_the_fields_of_their_forms() {
    let verbs = json!([
        {"name": "memory.search", "owner": "memory", "input": "memory.search_query", "output": "memory.search_hits", "writes": false, "power": "memory.read", "granted": true},
        {"name": "notes.create", "owner": "notes", "input": "notes.form.create_args", "output": "notes.form.created", "writes": true, "power": "memory.write", "granted": true},
        {"name": "grant.give_role", "owner": "grant", "input": "grant.role_args", "output": "grant.grant_id", "writes": true, "power": "grant.give", "granted": false}
    ]);
    let door = FakeDoor::new(move |params: &Value| {
        if params.get("verb").and_then(Value::as_str) == Some("pack.list_verbs") {
            done(json!({"answer": "done", "output": verbs.clone(), "receipt": {}}))
        } else {
            refused("grant.missing_power", "the Grant does not give it")
        }
    });
    let answers = run(&server(&door, Some("{}")), &[list()]);
    let tools = answers[0]["result"]["tools"].as_array().expect("the tools").clone();
    let mut names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().expect("a tool's name")).collect();
    // q54: the server's own tool reply_more is listed exactly once; the rest are the granted verbs.
    assert_eq!(names.iter().filter(|name| **name == "reply_more").count(), 1, "reply_more is listed exactly once: {names:?}");
    names.retain(|name| *name != "reply_more");
    assert_eq!(names, ["memory_search", "notes_create"], "the list is the granted verbs alone: {names:?}");
    let search = tools.iter().cloned().find(|t| t["name"] == json!("memory_search")).expect("the granted read");
    assert_eq!(search["_meta"]["verb"], "memory.search");
    assert_eq!(search["annotations"]["readOnlyHint"], true);
    let args = &search["inputSchema"]["properties"]["args"];
    assert_eq!(args["properties"]["limit"]["type"], "integer", "the fields of memory.search_query: {args}");
    assert_eq!(args["required"], json!(["tables", "limit"]), "the fields the form reads without: {args}");
    let create = tools.iter().cloned().find(|t| t["name"] == json!("notes_create")).expect("the granted write");
    assert_eq!(create["annotations"]["readOnlyHint"], false);
    assert!(create["inputSchema"]["properties"]["args"].get("properties").is_none(), "a form this program did not walk: {}", create["inputSchema"]["properties"]["args"]);
}

/// A verb outside the list is still reached by its name and judged by the Gate; the refusal comes back as the tool's
/// error in the Gate's own words (the surface adds no refusal of its own).
#[test]
fn a_verb_outside_the_list_reaches_the_gate_by_its_name() {
    // The door's listing is every verb in force, each marked; `grant.give_role` is marked against the caller and is
    // therefore no tool of `tools/list`, and its name still reaches the door for the Gate to judge it.
    let verbs = json!([
        {"name": "memory.search", "owner": "memory", "input": "memory.search_query", "output": "memory.search_hits", "writes": false, "power": "memory.read", "granted": true},
        {"name": "grant.give_role", "owner": "grant", "input": "grant.role_args", "output": "grant.grant_id", "writes": true, "power": "grant.give", "granted": false}
    ]);
    let door = FakeDoor::new(move |params: &Value| {
        if params.get("verb").and_then(Value::as_str) == Some("pack.list_verbs") {
            done(json!({"answer": "done", "output": verbs.clone(), "receipt": {}}))
        } else {
            refused("grant.missing_power", "the Grant does not give grant.give")
        }
    });
    let answers = run(&server(&door, Some("{}")), &[call("grant_give_role", json!({"args": {"holder": {"kind": "Person", "id": "00"}, "role": "admin", "reach": "Vault"}, "place": {}}))]);
    let result = &answers[0]["result"];
    assert_eq!(result["isError"], true, "{result}");
    assert!(result["content"][0]["text"].as_str().is_some_and(|text| text.contains("grant.missing_power")), "{result}");
    assert_eq!(result["structuredContent"]["error"]["data"]["word"], "grant.missing_power");
    let reached = door.calls_of("grant.give_role");
    assert_eq!(reached.len(), 1, "the call reached the door as its verb: {:?}", door.params());
}

/// A `tools/list` the door refuses is the tool surface's error with the Gate's word in it, not an empty list. A seat
/// whose Grant holds no `memory.read` at its place (the power `pack.list_verbs` declares) therefore sees no tools:
/// a limit of the surface, named here so that it is not mistaken for an empty vault.
#[test]
fn a_refused_list_is_an_error_naming_the_gates_words() {
    let door = FakeDoor::new(|_: &Value| refused("grant.missing_power", "the Grant does not give memory.read here"));
    let answers = run(&server(&door, Some("{}")), &[list()]);
    assert!(answers[0].get("result").is_none(), "{}", answers[0]);
    let message = answers[0]["error"]["message"].as_str().expect("the error's message");
    assert!(message.contains("pack.list_verbs") && message.contains("grant.missing_power"), "{message}");
}

/// A notification (no id) is answered by nothing, and a request for a method this surface does not have is -32601.
#[test]
fn a_notification_is_silent_and_an_unknown_method_is_32601() {
    let answers = run(&server_without_door(), &[json!({"jsonrpc": "2.0", "method": "notifications/initialized"}), json!({"jsonrpc": "2.0", "id": 7, "method": "completion/complete", "params": {}})]);
    assert_eq!(answers.len(), 1, "a notification is answered by nothing: {answers:?}");
    assert_eq!(answers[0]["id"], 7);
    assert_eq!(answers[0]["error"]["code"], -32601, "{}", answers[0]);
}

fn server_without_door() -> Server {
    Server { door: PathBuf::from("/nonexistent/oneiron-door"), key: None, folder: None, place: None, forms: Forms::walked(&[]) }
}

// ---------------------------------------------------------------------------------------------------------------
// Findings on 3dc0725e7f.
// ---------------------------------------------------------------------------------------------------------------

/// F1. A tool's reply has no budget on this head: the whole answer (300 KB here) goes out as one result, and it is
/// carried twice (in `content[0].text` and in `structuredContent`), with no page and nothing that says how to read on.
/// ja-ocr's lead hit it at 2026-12-07 09:28 (`talk_read_room` spilled to a file outside its directory at `rows=1`).
/// The contract is the row hole-reply-budget's (claimed, not landed on this head): the server holds a reply budget in
/// bytes (default 12000; 0 turns it off); a reply over it comes back as its first part with, FIRST in it, one line
/// that says how many bytes are left and names the cursor; `tools/list` names `reply_more` with its field, and
/// `reply_more {cursor}` gives the next part until none is left, the parts joined being the reply byte for byte.
/// This test holds the seat-facing shape of that contract: no part over the budget, the first line says what is left
/// and names the cursor, and the list names `reply_more`. The byte-for-byte join is the row's own live check
/// (`tools/m2/reply_budget.sh`), a different test on a different kind of data.
/// Where: hosts/mcp/src/lib.rs:318-330 (`tool_result`), :253-291 (`tools_of`: one schema per tool, no bound).
#[test]
fn a_long_tool_reply_is_one_page_and_names_how_to_read_the_rest() {
    let big = "あ".repeat(120_000); // 360_000 bytes of UTF-8: far over the 12_000 the row states
    let output = json!(big);
    let door = FakeDoor::new(move |params: &Value| {
        if params.get("verb").and_then(Value::as_str) == Some("pack.list_verbs") {
            done(json!({"answer": "done", "output": [
                {"name": "talk.read.room", "owner": "talk", "input": "talk.form.read_room_args", "output": "talk.form.room_page", "writes": false, "power": "memory.read", "granted": true}
            ], "receipt": {}}))
        } else {
            done(json!({"answer": "done", "output": output.clone(), "receipt": {"commit": 1}}))
        }
    });
    let answers = run(&server(&door, Some("{}")), &[list(), call("talk_read_room", json!({"args": {"room": "00", "after": null, "rows": 1}}))]);
    let tools = answers[0]["result"]["tools"].as_array().expect("the tools");
    let more = tools.iter().cloned().find(|t| t["name"] == json!("reply_more")).unwrap_or_else(|| panic!("tools/list names reply_more: {}", json!(tools.iter().map(|t| t["name"].clone()).collect::<Vec<_>>())));
    let properties = &more["inputSchema"]["properties"];
    let cursor = properties.get("args").and_then(|args| args.get("properties")).and_then(|fields| fields.get("cursor")).or_else(|| properties.get("cursor"));
    assert!(cursor.is_some_and(|field| field["type"] == json!("string")), "reply_more's one field is a cursor: {more}");
    let result = &answers[1]["result"];
    let text = result["content"][0]["text"].as_str().expect("the result's text");
    let budget = 12_000usize;
    if text.len() > budget {
        let first = text.lines().next().unwrap_or_default();
        let says_left = first.contains("left") || first.contains("remaining");
        let names_cursor = first.contains("cursor") || first.contains('"');
        assert!(says_left && names_cursor && first.chars().any(|c| c.is_ascii_digit()), "a reply over {budget} bytes opens with one line naming what is left and the cursor: {}", head(first, 200));
    }
    assert!(text.len() <= budget, "a tool reply is never longer than the budget the seat can read inline ({budget} bytes); this one is {} bytes in `content[0].text` and the whole of it again in `structuredContent`", text.len());
}

/// F2. The name a call is told under (the door's `call`, which makes a retry the same act: hosts/node/src/door.rs
/// `call_id`, and `--call <name>` on the CLI) cannot be given over MCP: the arguments are `{"args", "place"}` only,
/// and a `call` given inside them is dropped without a word (serde ignores the unknown field). Two identical calls
/// reach the door with no name at all, so each is a new act: a retried `notes.create` writes a second note.
/// Where: hosts/mcp/src/lib.rs:121-125 (`CallArguments`), :203-214 (`call_tool`); hosts/node/src/door.rs:730-740
/// (a fresh name drawn when the caller names none), :537-542 (`call_id`), :770-773 (`fresh_name`).
#[test]
fn a_caller_can_name_a_call_so_a_retry_is_the_same_act() {
    let verbs = json!([{"name": "notes.create", "owner": "notes", "input": "notes.form.create_args", "output": "notes.form.created", "writes": true, "power": "memory.write", "granted": true}]);
    let door = FakeDoor::new(move |params: &Value| {
        if params.get("verb").and_then(Value::as_str) == Some("pack.list_verbs") {
            done(json!({"answer": "done", "output": verbs.clone(), "receipt": {}}))
        } else {
            done(json!({"answer": "done", "output": {"note": "01"}, "receipt": {}}))
        }
    });
    let once = call("notes_create", json!({"call": "retry-01", "args": {"kind": "plan", "title": "t", "text": "x", "source": "Observed"}}));
    let answers = run(&server(&door, Some("{}")), &[once.clone(), once]);
    assert_eq!(answers[0]["result"]["isError"], false, "{}", answers[0]);
    let reaches = door.calls_of("notes.create");
    assert_eq!(reaches.len(), 2, "both calls reached the door: {:?}", door.params());
    for params in &reaches {
        assert_eq!(params.get("call").and_then(Value::as_str), Some("retry-01"), "the call's name the caller gave reaches the door, so a retry is one act: {params}");
    }
}

/// F4. A line that is JSON but not a JSON-RPC object is answered -32700 (parse error); JSON-RPC 2.0 gives -32700 to
/// text that is not JSON and -32600 to a value that is no request. A harness reading -32700 as "your client is
/// broken" is told the wrong thing about its own frame.
/// Where: hosts/mcp/src/lib.rs:148-151 (`answer`: every `Message` parse failure is a parse error).
#[test]
fn a_json_value_that_is_no_request_is_32600_not_a_parse_error() {
    let server = server_without_door();
    let value: Value = serde_json::from_str(&server.answer("true").expect("an answer for a request-shaped value")).expect("JSON");
    assert_eq!(value["error"]["code"], -32600, "{value}");
    let text: Value = serde_json::from_str(&server.answer("not json at all").expect("an answer for text")).expect("JSON");
    assert_eq!(text["error"]["code"], -32700, "{text}");
}
