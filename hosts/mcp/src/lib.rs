//! The door over MCP (M2 step 2; canon ARCH-0028, the MCP surface for an outside agent): a harness (Claude Code,
//! Antigravity) starts `oneiron --as <key folder> mcp` with the door's path in `ONEIRON_DOOR`, and speaks MCP to it on
//! the standard input and output, one JSON-RPC message a line. It answers `initialize`, `ping`, `tools/list` and
//! `tools/call` by asking the door, each call proved by the key in that folder: the harness speaks as that key's
//! person, and as nobody else.
//!
//! The tools are the door's own verbs: `tools/list` is the door's `pack.list_verbs`, asked as that person, so a verb
//! linked or installed later is a tool with no change here. A tool's name is its verb's with each `.` written `_`
//! (harnesses take no dot in a tool's name); its arguments are `{"args": <the verb's input form as JSON>, "place":
//! <a place as JSON>}`. A done call comes back as its answer, output and receipt; a held one as its hold; a refused
//! one as the tool's error in the Gate's own words. The surface keeps no list, session or rule of its own and adds no
//! refusal, confirm or cap: every refusal is the Gate's (or the door's, for arguments that are not the verb's form).

use host_node::door::{self, OwnKey};
use host_node::hook::{AS_VAR, PLACE_VAR};
use serde::Deserialize;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The MCP revisions this server speaks, newest first; `initialize` answers the one the client asks for when it is
/// here, else the newest. Every one is served alike: tools alone, no batch, no stream.
pub const PROTOCOL_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// The verb whose answer is the list of tools: every verb in force at the door, as the caller is told it.
pub const LIST_VERBS: &str = "pack.list_verbs";

/// `<program> [--as <folder>] mcp [--place <json>] [--door <path>]`, when the command line is that; `None` for any
/// other command line, which is the host program's. The key folder is `--as`, else `ONEIRON_AS` (as the hooks read
/// it); with neither, each call is proved by this machine's key, on the Owner's side of the door, as `call` is. The
/// place is the one a tool call takes when it names none (also `ONEIRON_PLACE`); the door is `ONEIRON_DOOR` unless
/// `--door` names it.
pub fn command(args: &[String]) -> Option<ExitCode> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let (folder, rest) = match words.as_slice() {
        ["mcp", rest @ ..] => (None, rest),
        ["--as", folder, "mcp", rest @ ..] => (Some(*folder), rest),
        _ => return None,
    };
    let from_env = std::env::var(AS_VAR).ok().filter(|f| !f.trim().is_empty());
    let folder = folder.map(str::to_string).or(from_env);
    let mut place = std::env::var(PLACE_VAR).ok().filter(|p| !p.trim().is_empty());
    let mut at = door::found_door();
    for pair in rest.chunks(2) {
        match pair {
            ["--place", text] => place = Some((*text).to_string()),
            ["--door", path] => at = Some(PathBuf::from(path)),
            _ => {
                eprintln!("usage: [--as <key folder>] mcp [--place <json>] [--door <path>] (the door is {} unless --door names it)", door::DOOR_VAR);
                return Some(ExitCode::from(2));
            }
        }
    }
    if let Some(text) = &place
        && let Err(e) = serde_json::from_str::<&RawValue>(text)
    {
        eprintln!("the place is no JSON: {e}");
        return Some(ExitCode::from(2));
    }
    let Some(at) = at else {
        eprintln!("host.no_door: set {} to the socket of the door (or name it with --door)", door::DOOR_VAR);
        return Some(ExitCode::from(2));
    };
    let key = match folder.map(|f| OwnKey::open(Path::new(&f))).transpose() {
        Ok(key) => key,
        Err(e) => {
            eprintln!("{e}");
            return Some(ExitCode::from(1));
        }
    };
    let server = Server { door: at, key, place };
    let stdin = io::stdin();
    match server.serve(stdin.lock(), io::stdout().lock()) {
        Ok(()) => Some(ExitCode::SUCCESS),
        Err(e) => {
            eprintln!("host.mcp: {e}");
            Some(ExitCode::from(1))
        }
    }
}

/// One server: the door it asks, the key its calls are proved by (none: this machine's), and the place a call takes
/// when it names none.
pub struct Server {
    pub door: PathBuf,
    pub key: Option<OwnKey>,
    pub place: Option<String>,
}

/// One message from the client.
#[derive(Deserialize)]
struct Message {
    id: Option<Value>,
    method: Option<String>,
    params: Option<Box<RawValue>>,
}

#[derive(Deserialize, Default)]
struct InitializeParams {
    #[serde(rename = "protocolVersion")]
    protocol_version: Option<String>,
}

#[derive(Deserialize)]
struct CallParams {
    name: String,
    arguments: Option<Box<RawValue>>,
}

#[derive(Deserialize, Default)]
struct CallArguments {
    args: Option<Box<RawValue>>,
    place: Option<Box<RawValue>>,
}

/// A JSON-RPC error: its code and message.
type Failed = (i64, String);

impl Server {
    /// Answers every line of `input` on `output` until the input ends.
    pub fn serve(&self, input: impl BufRead, mut output: impl Write) -> io::Result<()> {
        for line in input.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            if let Some(answer) = self.answer(&line) {
                writeln!(output, "{answer}")?;
                output.flush()?;
            }
        }
        Ok(())
    }

    /// The answer to one line; `None` for a notification (a message without an id), which is answered by nothing.
    pub fn answer(&self, line: &str) -> Option<String> {
        let message: Message = match serde_json::from_str(line) {
            Ok(message) => message,
            Err(e) => return Some(error(Value::Null, (-32700, format!("the line is no JSON-RPC message: {e}")))),
        };
        let id = message.id?;
        let params = message.params.as_deref().map(RawValue::get).unwrap_or("{}");
        let answered = match message.method.as_deref() {
            Some("initialize") => Ok(initialized(serde_json::from_str::<InitializeParams>(params).unwrap_or_default().protocol_version.as_deref())),
            Some("ping") => Ok(json!({})),
            Some("tools/list") => self.tools().map(|tools| json!({"tools": tools.into_values().collect::<Vec<_>>()})),
            Some("tools/call") => match serde_json::from_str::<CallParams>(params) {
                Ok(call) => self.call_tool(&call),
                Err(e) => Err((-32602, format!("the params of tools/call do not read: {e}"))),
            },
            Some("resources/list") => Ok(json!({"resources": []})),
            Some("prompts/list") => Ok(json!({"prompts": []})),
            Some(other) => Err((-32601, format!("no method {other} here: this server answers initialize, ping, tools/list and tools/call"))),
            None => Err((-32600, "the message names no method".into())),
        };
        Some(match answered {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string(),
            Err(failed) => error(id, failed),
        })
    }

    /// One call through the door, proved by this server's key; the door's answer as it came (`result` or `error`).
    fn ask(&self, request: &str) -> io::Result<Value> {
        match &self.key {
            Some(key) => door::call_as(&self.door, key, request).map(|(answer, _signed)| answer),
            None => door::ask_raw(&self.door, "call", request),
        }
    }

    /// Every tool, by its name: the verbs in force the door lists to this server's person.
    fn tools(&self) -> Result<BTreeMap<String, Value>, Failed> {
        let request = match &self.place {
            Some(place) => format!("{{\"verb\":{},\"place\":{place},\"args\":null}}", json!(LIST_VERBS)),
            None => format!("{{\"verb\":{},\"args\":null}}", json!(LIST_VERBS)),
        };
        let answer = self.ask(&request).map_err(|e| (-32603, format!("host.door: {e}")))?;
        if let Some(error) = answer.get("error") {
            let message = error.get("message").and_then(Value::as_str).unwrap_or("the door gave no answer");
            return Err((-32603, format!("{LIST_VERBS}, which lists the tools, was refused: {message}")));
        }
        let verbs = answer.pointer("/result/output").and_then(Value::as_array).cloned().unwrap_or_default();
        Ok(tools_of(&verbs))
    }

    fn call_tool(&self, call: &CallParams) -> Result<Value, Failed> {
        let verb = if call.name.contains('.') {
            call.name.clone()
        } else {
            let tools = self.tools()?;
            let tool = tools.get(&call.name).ok_or_else(|| (-32602, format!("no tool {}: tools/list names the verbs in force at the door", call.name)))?;
            tool.pointer("/_meta/verb").and_then(Value::as_str).unwrap_or(&call.name).to_string()
        };
        let arguments: CallArguments = match call.arguments.as_deref() {
            Some(raw) if raw.get().trim() != "null" => serde_json::from_str(raw.get()).map_err(|e| (-32602, format!("the arguments of {} are {{\"args\": <the verb's input>, \"place\": <a place>}}: {e}", call.name)))?,
            _ => CallArguments::default(),
        };
        let mut request = format!("{{\"verb\":{}", json!(verb));
        if let Some(place) = arguments.place.as_deref().map(RawValue::get).or(self.place.as_deref()) {
            request.push_str(&format!(",\"place\":{place}"));
        }
        if let Some(args) = arguments.args.as_deref() {
            request.push_str(&format!(",\"args\":{}", args_text(args.get())));
        }
        request.push('}');
        Ok(match self.ask(&request) {
            Ok(answer) => tool_result(answer),
            Err(e) => refused_result(&format!("host.door: {e}"), json!({"message": format!("host.door: {e}")})),
        })
    }
}

/// What `initialize` answers.
fn initialized(asked: Option<&str>) -> Value {
    let version = PROTOCOL_VERSIONS.iter().copied().find(|v| Some(*v) == asked).unwrap_or(PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": {"name": "oneiron", "version": env!("CARGO_PKG_VERSION")},
        "instructions": "The vault's door. Each tool is a verb of the vault, called as the person whose key this server holds; its arguments are {\"args\": <the verb's input form as JSON>, \"place\": <a place as JSON>}. Every refusal is the Gate's, in its own words.",
    })
}

/// A verb's tool name: its name with each `.` written `_`.
pub fn tool_name(verb: &str) -> String {
    verb.replace('.', "_")
}

/// The tools of the verbs `pack.list_verbs` answered, by name. Two verbs whose names would meet keep their own
/// dotted names.
pub fn tools_of(verbs: &[Value]) -> BTreeMap<String, Value> {
    let names: Vec<&str> = verbs.iter().filter_map(|v| v.get("name").and_then(Value::as_str)).collect();
    let mut tools = BTreeMap::new();
    for verb in verbs {
        let Some(name) = verb.get("name").and_then(Value::as_str) else { continue };
        let short = tool_name(name);
        let tool = if names.iter().filter(|n| tool_name(n) == short).count() > 1 { name.to_string() } else { short };
        let text = |field: &str| verb.get(field).and_then(Value::as_str).unwrap_or("-").to_string();
        let writes = verb.get("writes").and_then(Value::as_bool).unwrap_or(false);
        let description = format!(
            "The verb {name} of {} ({}; power {}): args is the JSON of its input form {}; a done call gives its output form {} and the receipt.",
            text("owner"),
            if writes { "writes" } else { "reads" },
            text("power"),
            text("input"),
            text("output"),
        );
        tools.insert(tool.clone(), json!({
            "name": tool,
            "description": description,
            "inputSchema": {
                "type": "object",
                "properties": {
                    "args": {"description": format!("the input of {name}: the JSON of the form {}", text("input"))},
                    "place": {"type": "object", "description": "the place the call is made at, as the door's `id` prints it (default: the server's)"},
                },
            },
            "annotations": {"readOnlyHint": !writes},
            "_meta": {"verb": name},
        }));
    }
    tools
}

/// The arguments' text as the door reads them: a text that holds an object or a list (a harness that sends its
/// arguments as text) is that object or list; anything else as it came.
fn args_text(raw: &str) -> String {
    if let Ok(Value::String(inner)) = serde_json::from_str::<Value>(raw)
        && let Ok(held) = serde_json::from_str::<&RawValue>(&inner)
        && matches!(held.get().trim_start().as_bytes().first(), Some(b'{' | b'['))
    {
        return held.get().to_string();
    }
    raw.to_string()
}

/// The door's answer to a call as a tool's result.
fn tool_result(answer: Value) -> Value {
    if let Some(mut result) = answer.get("result").cloned() {
        if let Some(fields) = result.as_object_mut()
            && fields.get("output").is_some_and(|o| !o.is_null())
        {
            fields.remove("output_raw");
        }
        return json!({"content": [{"type": "text", "text": result.to_string()}], "structuredContent": result, "isError": false});
    }
    let error = answer.get("error").cloned().unwrap_or(Value::Null);
    let message = error.get("message").and_then(Value::as_str).unwrap_or("the door gave no answer").to_string();
    refused_result(&message, error)
}

fn refused_result(message: &str, error: Value) -> Value {
    json!({"content": [{"type": "text", "text": message}], "structuredContent": {"error": error}, "isError": true})
}

fn error(id: Value, (code, message): Failed) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server() -> Server {
        Server { door: PathBuf::from("/nonexistent/door"), key: None, place: None }
    }

    #[test]
    fn initialize_answers_the_asked_revision_or_the_newest() {
        let s = server();
        let a: Value = serde_json::from_str(&s.answer(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{}}}"#).unwrap()).unwrap();
        assert_eq!(a["result"]["protocolVersion"], "2025-06-18");
        assert!(a["result"]["capabilities"]["tools"].is_object());
        let a: Value = serde_json::from_str(&s.answer(r#"{"jsonrpc":"2.0","id":2,"method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#).unwrap()).unwrap();
        assert_eq!(a["result"]["protocolVersion"], PROTOCOL_VERSIONS[0]);
        assert!(s.answer(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none(), "a notification is answered by nothing");
    }

    #[test]
    fn a_tool_is_a_verb_of_the_listing_named_without_dots() {
        let verbs = vec![
            json!({"name": "notes.create", "owner": "notes", "input": "notes.form.create_args", "output": "notes.form.created", "writes": true, "power": "memory.write"}),
            json!({"name": "a.b_c", "owner": "a"}),
            json!({"name": "a_b.c", "owner": "a"}),
        ];
        let tools = tools_of(&verbs);
        assert_eq!(tools["notes_create"]["_meta"]["verb"], "notes.create");
        assert_eq!(tools["notes_create"]["annotations"]["readOnlyHint"], false);
        assert!(tools.contains_key("a.b_c") && tools.contains_key("a_b.c"), "verbs whose names would meet keep their own: {:?}", tools.keys());
    }

    #[test]
    fn arguments_sent_as_text_are_read_as_the_object_they_hold() {
        assert_eq!(args_text(r#""{\"words\":\"lane\"}""#), r#"{"words":"lane"}"#);
        assert_eq!(args_text(r#""vault.crypto_policy""#), r#""vault.crypto_policy""#);
        assert_eq!(args_text(r#"{"z":1,"a":2}"#), r#"{"z":1,"a":2}"#, "the order of the fields is kept");
    }

    #[test]
    fn a_door_that_does_not_answer_is_the_tools_error_and_no_list() {
        let s = server();
        let a: Value = serde_json::from_str(&s.answer(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"notes.create","arguments":{"args":{}}}}"#).unwrap()).unwrap();
        assert_eq!(a["result"]["isError"], true);
        let a: Value = serde_json::from_str(&s.answer(r#"{"jsonrpc":"2.0","id":4,"method":"tools/list"}"#).unwrap()).unwrap();
        assert!(a["error"]["message"].as_str().unwrap().contains("host.door"));
    }
}
