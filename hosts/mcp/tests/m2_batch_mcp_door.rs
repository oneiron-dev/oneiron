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

fn server_without_door() -> Server {
    Server { door: PathBuf::from("/nonexistent/oneiron-door"), key: None, folder: None, place: None, forms: Forms::walked(&[]) }
}

// ---------------------------------------------------------------------------------------------------------------
// Findings on 3dc0725e7f.
// ---------------------------------------------------------------------------------------------------------------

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
