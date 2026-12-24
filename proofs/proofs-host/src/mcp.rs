//! A harness that speaks MCP to a seat's own server, `oneiron --as <key> mcp`, over its standard streams: [`Mcp`],
//! started by [`Home::mcp`]. A message is of the revision on each request when [`Mcp::meta`] holds one
//! ([`revision`]), else a legacy one.

use crate::program::{Home, Seat, text};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// The envelope of revision 2026-07-28 for a client with these capabilities.
pub fn revision(capabilities: Value) -> Value {
    json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": capabilities})
}

/// The server's process, one line each way.
pub struct Mcp {
    child: Child,
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
    id: u64,
    /// The `_meta` of every request, when it is not null.
    pub meta: Value,
}

impl Drop for Mcp {
    fn drop(&mut self) {
        drop(self.to.take());
        let _ = self.child.wait();
    }
}

impl Home {
    /// The seat's server at the home's world, no reply budget unless a flag names one.
    pub fn mcp(&self, seat: &Seat, flags: &[&str]) -> Mcp {
        self.mcp_at(seat, &self.place, flags)
    }

    pub fn mcp_at(&self, seat: &Seat, place: &Value, flags: &[&str]) -> Mcp {
        self.served(self.program(), seat, place, flags)
    }

    /// The seat's server told its room, as a resident's harness tells it: what the session opens there, it ends there.
    pub fn mcp_in(&self, seat: &Seat, room: &Value, flags: &[&str]) -> Mcp {
        let mut program = self.program();
        program.env(host_node::hook::ROOM_VAR, text(room));
        self.served(program, seat, &self.place, flags)
    }

    fn served(&self, mut program: Command, seat: &Seat, place: &Value, flags: &[&str]) -> Mcp {
        let mut child = program
            .env(host_node::door::DOOR_VAR, &self.seats)
            .arg("--as")
            .arg(&seat.folder)
            .args(["mcp", "--reply-budget", "0", "--place", &place.to_string()])
            .args(flags)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("the server starts");
        Mcp {
            to: child.stdin.take(),
            from: BufReader::new(child.stdout.take().expect("its output")),
            child,
            id: 0,
            meta: Value::Null,
        }
    }

    /// The seat's server started as a harness starts `oneiron --as <folder> mcp`:
    /// `ONEIRON_DOOR` set to the company door, `ONEIRON_PLACE` set to the home's place,
    /// `ONEIRON_AS` removed, and any extra environment variables applied.
    pub fn mcp_with_env(&self, seat: &Seat, env: &[(&str, &str)], flags: &[&str]) -> Mcp {
        let mut command = self.program();
        command
            .env(host_node::door::DOOR_VAR, &self.seats)
            .env(host_node::hook::PLACE_VAR, self.place.to_string())
            .env_remove(host_node::hook::AS_VAR)
            .envs(env.iter().copied())
            .arg("--as")
            .arg(&seat.folder)
            .arg("mcp")
            .args(flags)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let mut child = command.spawn().expect("the server starts");
        Mcp {
            to: child.stdin.take(),
            from: BufReader::new(child.stdout.take().expect("its output")),
            child,
            id: 0,
            meta: Value::Null,
        }
    }
}

impl Mcp {
    /// Writes a line that nothing answers.
    pub fn tell(&mut self, line: &str) {
        writeln!(self.to.as_mut().expect("its input"), "{line}").expect("the server hears");
    }

    /// The answer to a line, as it was sent.
    pub fn line(&mut self, line: &str) -> String {
        self.tell(line);
        let mut answer = String::new();
        self.from
            .read_line(&mut answer)
            .expect("the server answers");
        answer.trim_end().to_string()
    }

    /// The line of the next request.
    pub fn request(&mut self, method: &str, mut params: Value) -> String {
        self.id += 1;
        if !self.meta.is_null() {
            params["_meta"] = self.meta.clone();
        }
        json!({"jsonrpc": "2.0", "id": self.id, "method": method, "params": params}).to_string()
    }

    /// The whole answer to a request.
    pub fn ask(&mut self, method: &str, params: Value) -> Value {
        let request = self.request(method, params);
        let line = self.line(&request);
        let answer: Value = serde_json::from_str(&line).expect("one JSON line");
        assert_eq!(answer["id"], self.id, "{answer}");
        answer
    }

    /// The result of a request that is no error.
    pub fn result(&mut self, method: &str, params: Value) -> Value {
        let mut answer = self.ask(method, params);
        assert!(answer.get("error").is_none(), "{method}: {answer}");
        answer["result"].take()
    }

    /// The code of a request's error.
    pub fn error(&mut self, method: &str, params: Value) -> i64 {
        let answer = self.ask(method, params);
        assert!(answer.get("result").is_none(), "{method}: {answer}");
        answer["error"]["code"].as_i64().expect("a code")
    }

    /// The result of a tool's call.
    pub fn call(&mut self, tool: &str, arguments: Value) -> Value {
        self.result("tools/call", json!({"name": tool, "arguments": arguments}))
    }

    /// The output of a call that is done.
    pub fn output(&mut self, tool: &str, arguments: Value) -> Value {
        let mut result = self.call(tool, arguments);
        let copy = &mut result["structuredContent"];
        assert_eq!(
            copy["answer"],
            "done",
            "{tool}: {}",
            crate::program::shown(copy)
        );
        copy["output"].take()
    }

    /// The word of a call that is refused.
    pub fn word(&mut self, tool: &str, arguments: Value) -> String {
        let result = self.call(tool, arguments);
        assert_eq!(result["isError"], true, "{tool}: {result}");
        crate::program::word(&result["structuredContent"]).to_string()
    }

    /// The names of the tools listed, in their order.
    pub fn tools(&mut self) -> Vec<String> {
        let listed = self.result("tools/list", json!({}));
        let tools = listed["tools"].as_array().expect("the tools").iter();
        tools
            .map(|tool| crate::program::text(&tool["name"]).to_string())
            .collect()
    }

    /// The whole text of a reply that came in parts, read to its end with `reply_more`.
    pub fn whole(&mut self, first: Value) -> String {
        let (mut text, mut part) = (String::new(), first);
        loop {
            let (more, rest) = page(&part);
            text += &rest;
            let Some(cursor) = more else { return text };
            part = self.call("reply_more", json!({ "cursor": cursor }));
        }
    }
}

/// The cursor a reply's part names, unless it is the last, and its text without that line.
pub fn page(result: &Value) -> (Option<String>, String) {
    let text = crate::program::text(&result["content"][0]["text"]);
    if !text.starts_with("[reply_more: ") {
        return (None, text.to_string());
    }
    let (head, rest) = text.split_once('\n').expect("a part's first line");
    let named = head.split_once(", cursor ").expect("a cursor").1;
    let cursor = named.split_once(':').expect("its end").0;
    (
        (cursor != "none").then(|| cursor.to_string()),
        rest.to_string(),
    )
}
