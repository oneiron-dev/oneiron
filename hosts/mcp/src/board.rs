//! One Board run at the connection's place. The pack owns the snapshot, its budget and the
//! ordering of changes. Here we retain only the base actually handed over and its shown task IDs.

use super::{Server, door};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Clone)]
pub(super) struct Stream {
    run: String,
    delivered: Delivered,
    pending: Option<(String, Delivered)>,
}

#[derive(Clone, Default)]
struct Delivered {
    epoch: Option<String>,
    frame: Option<String>,
    tasks: BTreeSet<String>,
    none: bool,
    /// The blocks of the reader's view that stand before the talk, as they were last handed over.
    prefix: String,
}

pub(super) struct Update {
    board: Value,
    next: Delivered,
    in_text: bool,
}

impl Update {
    /// Put the same object in both projections before the reply budget is applied; in the structured
    /// copy alone where the text is no copy of it (a short Code Mode tool's text is its run's own).
    pub fn attach(&mut self, result: &mut Value) {
        self.in_text = text_is_copy(result);
        let copy = &mut result["structuredContent"];
        copy["board"] = self.board.clone();
        if self.in_text {
            let text = copy.to_string();
            result["content"][0]["text"] = Value::String(text);
        }
    }
}

fn text_is_copy(result: &Value) -> bool {
    result["content"][0]["text"] == result["structuredContent"].to_string()
}

/// The board a reply's text tells, which a cursor of that text gives again.
pub(super) fn in_text(result: &Value) -> Option<Value> {
    let board = result.pointer("/structuredContent/board")?;
    text_is_copy(result).then(|| board.clone())
}

// A stored Id is the rule byte followed by 32 bytes, all in hex at the door.
fn fresh_id() -> String {
    format!("01{}", door::fresh_name())
}

/// The same explicit compact signal as hook/standing.rs. The Board pack handles its
/// own epoch; a named harness can lose its copy without changing any Board rows.
fn epoch(server: &Server) -> Option<String> {
    let folder = server.local_folder()?;
    let session = std::env::var(host_node::hook::SESSION_VAR).ok()?;
    if session.is_empty()
        || session.len() > 127
        || session.starts_with(host_node::hook::DOOR_SESSION)
    {
        return None;
    }
    let name = hex(session.as_bytes());
    std::fs::read_to_string(folder.join("start-epochs").join(name)).ok()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn ask(server: &Server, verb: &str, args: Value) -> Option<Value> {
    let place: Value = serde_json::from_str(server.place.as_deref()?).ok()?;
    if place.is_null() {
        return None;
    }
    let request = json!({"verb": verb, "args": args, "place": place});
    server.ask(&request.to_string()).ok()
}

fn ask_many(server: &Server, calls: &[(&str, Value)]) -> Option<Vec<Value>> {
    if calls.is_empty() {
        return Some(Vec::new());
    }
    let place: Value = serde_json::from_str(server.place.as_deref()?).ok()?;
    if place.is_null() {
        return None;
    }
    let requests: Vec<String> = calls
        .iter()
        .map(|(verb, args)| json!({"verb": verb, "args": args, "place": &place}).to_string())
        .collect();
    server.ask_batch(&requests).ok()
}

fn output(mut reply: Value) -> Option<Value> {
    let result = reply.get_mut("result")?;
    (result["answer"] == "done").then(|| result["output"].take())
}

/// Evaluates a single `tasks.get` reply: a refusal (including a hidden or erased task) discloses
/// nothing (`Some(false)`), while an unreadable/non-done reply returns `None`.
fn completed_reply(reply: Value, id: &str) -> Option<bool> {
    if reply.get("error").is_some() {
        return Some(false);
    }
    let task = output(reply)?;
    Some(task["task"] == id && task["state"] == "Done")
}

/// Only addressed lines in the tasks section count. In particular neither a pin nor a
/// task name written inside a line of data identifies a task shown by the filler.
fn shown(sections: &[Value]) -> BTreeSet<String> {
    sections
        .iter()
        .filter(|s| s["key"] == "tasks")
        .filter_map(|s| s["lines"].as_array())
        .flatten()
        .filter_map(|line| task_id(&line["row"]))
        .collect()
}

fn task_id(row: &Value) -> Option<String> {
    if row["table"] != "memory.entity" {
        return None;
    }
    let bytes: Vec<u8> = serde_json::from_value(row["key"].clone()).ok()?;
    (bytes.len() == 33).then(|| hex(&bytes))
}

#[derive(Deserialize)]
struct Frame {
    frame: Option<String>,
    none: bool,
    state_text: String,
    sections: Vec<Value>,
    delta: Option<Value>,
    cut: Value,
    view: Option<View>,
}

/// What a board that knows its views answers beside the frame.
#[derive(Deserialize)]
struct View {
    prefix_text: String,
}

impl Stream {
    pub fn new() -> Self {
        Self {
            run: fresh_id(),
            delivered: Delivered::default(),
            pending: None,
        }
    }

    pub fn setup(&mut self, server: &Server, result: &mut Value) {
        // An explicit re-initialize forgets the old reader context, including unfinished pages.
        self.delivered = Delivered::default();
        self.pending = None;
        let Some(Update { board, next, .. }) = self.build(server) else {
            return;
        };
        let instructions = result["instructions"].as_str().unwrap_or_default();
        let text = board["keyframe"].as_str().unwrap_or_default();
        // What stays as it is from turn to turn comes first.
        let prefix = board["prefix"].as_str();
        let prefix = prefix.map_or_else(String::new, |prefix| format!("\n\n{prefix}"));
        result["instructions"] = Value::String(format!("{instructions}{prefix}\n\n{text}"));
        result["board"] = board;
        self.delivered = next;
    }

    pub fn build(&self, server: &Server) -> Option<Update> {
        let epoch = epoch(server);
        let same_context = self.delivered.epoch == epoch;
        let base = self.delivered.frame.as_ref().filter(|_| same_context);
        let args = json!({
            "run": self.run, "step": fresh_id(), "turn": null, "part": "State",
            "message": null, "budget_tokens": null, "base": base, "filler": "tasks",
            // The window of the harness's model is not told here, so a share of it is no amount.
            "view": {"select": "Turn", "call": {
                "placed": [{
                    "block": "talk", "new": true, "kind": "query",
                    "zone": "", "after": ["section"]
                }],
                "removed": [], "deleted": {},
                "said": {"talk": [
                    // The literal is the postcard encoding of Name::new("talk").
                    {"Args": [{"Literal": b"\x04talk"}]},
                    {"Read": "board.section"}
                ]}
            }}
        });
        let reply = ask(server, "board.frame.build", args)?;
        let frame: Frame = serde_json::from_value(output(reply)?).ok()?;
        let left_out = frame.cut["sections_left_out"].as_array()?;
        if (left_out.iter().any(|key| key == "tasks") && left_out.iter().any(|key| key == "talk"))
            || frame.none && self.delivered.none && same_context
        {
            return None;
        }
        let prefix = frame.view.map(|view| view.prefix_text);
        let next = Delivered {
            epoch,
            tasks: shown(&frame.sections),
            frame: frame.frame,
            none: frame.none,
            prefix: prefix.unwrap_or_default(),
        };
        let mut board = json!({"run": self.run, "frame": next.frame});
        let prefix_moved = !same_context || next.prefix != self.delivered.prefix;
        if prefix_moved && !(next.prefix.is_empty() && self.delivered.prefix.is_empty()) {
            board["prefix"] = Value::String(next.prefix.clone());
        }
        // Board gives no delta across an epoch change, fold, missing base or removed line.
        if let Some(delta) = frame.delta
            && same_context
            && self.delivered.matches(&delta, &next)
        {
            if delta["lines"].as_array()?.is_empty() && board.get("prefix").is_none() {
                return None;
            }
            board["delta"] = delta;
        } else {
            board["keyframe"] = Value::String(frame.state_text);
            board["changes"] = self.delivered.completions(server, &next)?;
        }
        Some(Update {
            board,
            next,
            in_text: false,
        })
    }

    /// The base moves only with a board handed over. Where the text does not tell it, the budget may
    /// have left it out with the structured copy: the next reply brings it.
    pub fn sent(&mut self, update: Update, reply: &Value) {
        let told = update.in_text || reply.get("structuredContent").is_some();
        if reply["isError"] == false && told {
            self.advance(update.next, reply);
        }
    }

    /// Only a contiguous chain of pages can finish an update. Re-reading an earlier page,
    /// guessing an offset or finishing a superseded reply cannot move the base.
    pub fn page(&mut self, asked: &str, reply: &Value) {
        if reply["isError"] == false
            && let Some((_, next)) = self.pending.take_if(|(cursor, _)| cursor == asked)
        {
            self.advance(next, reply);
        }
    }

    fn advance(&mut self, next: Delivered, reply: &Value) {
        // A reply with its structured copy is whole, whatever a program's own text starts with.
        let cut = reply.get("structuredContent").is_none();
        let text = reply["content"][0]["text"].as_str().filter(|_| cut);
        let cursor = text
            .unwrap_or_default()
            .strip_prefix("[reply_more: ")
            .and_then(|line| line.split_once(", cursor "))
            .and_then(|(_, rest)| rest.split_once(':'));
        match cursor {
            Some((id, _)) if id != "none" => self.pending = Some((id.to_owned(), next)),
            _ => {
                self.pending = None;
                self.delivered = next;
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn pending_cursor(&self) -> Option<&str> {
        self.pending.as_ref().map(|(cursor, _)| cursor.as_str())
    }

    #[cfg(test)]
    pub(crate) fn delivered_frame(&self) -> Option<&str> {
        self.delivered.frame.as_deref()
    }
}

impl Delivered {
    fn matches(&self, delta: &Value, next: &Delivered) -> bool {
        self.frame.is_some()
            && delta["base"].as_str() == self.frame.as_deref()
            && next.frame.is_some()
            && self.tasks.is_subset(&next.tasks)
    }

    fn completions(&self, server: &Server, next: &Delivered) -> Option<Value> {
        let missing: Vec<&String> = self.tasks.difference(&next.tasks).collect();
        if missing.is_empty() {
            return Some(Value::Array(Vec::new()));
        }
        let calls: Vec<(&str, Value)> = missing
            .iter()
            .map(|id| ("tasks.get", json!({"task": id})))
            .collect();
        let replies = ask_many(server, &calls)?;
        let mut changes = Vec::new();
        for (id, reply) in missing.into_iter().zip(replies) {
            if completed_reply(reply, id)? {
                changes.push(json!({"key": format!("tasks:{id}"), "line": "Done"}));
            }
        }
        Some(Value::Array(changes))
    }
}

/// A cursor must not bypass a loss of access since the reply was cut. Read the kept
/// snapshot through today's view (never build on a page); completions aren't in that row.
pub(super) fn readable(server: &Server, board: &Value) -> bool {
    let frame = board["frame"].as_str();
    let mut task_ids: Vec<&str> = Vec::new();
    if let Some(changes) = board["changes"].as_array() {
        for change in changes {
            let Some(id) = change["key"]
                .as_str()
                .and_then(|key| key.strip_prefix("tasks:"))
            else {
                return false;
            };
            task_ids.push(id);
        }
    }
    let mut calls: Vec<(&str, Value)> =
        Vec::with_capacity(usize::from(frame.is_some()) + task_ids.len());
    if let Some(frame) = frame {
        calls.push((
            "board.frame.read",
            json!({"run": board["run"], "frame": frame}),
        ));
    }
    for id in &task_ids {
        calls.push(("tasks.get", json!({"task": id})));
    }
    if calls.is_empty() {
        return true;
    }
    let Some(replies) = ask_many(server, &calls) else {
        return false;
    };
    let mut replies = replies.into_iter();
    if let Some(frame) = frame {
        let seen = replies.next().and_then(output);
        if !seen.is_some_and(|out| out["frame"] == frame) {
            return false;
        }
    }
    task_ids
        .into_iter()
        .zip(replies)
        .all(|(id, reply)| completed_reply(reply, id) == Some(true))
}
