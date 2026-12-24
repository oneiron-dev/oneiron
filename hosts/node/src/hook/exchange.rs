//! The public subset shared by Claude Stop and the Antigravity adapter. Never keep
//! a transcript row or the hook object itself, even when it has no recognized fields.
use super::closing::{Broken, NO_WORDS, Transcript};
use super::live_import::SessionLog;
use super::{ASKED, Handed, completion_text, flat, one_line, session_of};
use serde_json::{Map, Value};
use std::collections::BTreeSet;

pub(super) const HEADER: &str = "[oneiron.exchange/1]";

enum Part {
    Text(String),
    Call {
        id: String,
        name: String,
        input: String,
    },
    Result {
        id: String,
        content: String,
    },
    Image(String),
}

#[derive(Default)]
pub(super) struct Work {
    images: Vec<String>,
    parts: Vec<Part>,
    calls: BTreeSet<String>,
    restricted_input: bool,
}

// Scan each original field before JSON quoting or Talk splitting can separate a
// secret from its context. The normal Gate scan still applies to the actual post.
pub(super) fn sensitive(s: &str) -> bool {
    core_secret::scan::first_pattern_in(s.as_bytes(), None).is_some()
}

fn private_input(value: &Value) -> bool {
    match value {
        Value::Array(values) => values.iter().any(private_input),
        Value::Object(fields) => fields.iter().any(|(k, v)| {
            matches!(
                k.to_ascii_lowercase().as_str(),
                "password"
                    | "api_key"
                    | "authorization"
                    | "access_token"
                    | "private_key"
                    | "thinking"
                    | "reasoning"
                    | "transcript"
                    | "transcript_path"
                    | "base64"
            ) || (k == "type" && v == "base64")
                || private_input(v)
        }),
        Value::String(s) => {
            s.trim_start()
                .to_ascii_lowercase()
                .starts_with("data:image/")
                || sensitive(s)
        }
        _ => false,
    }
}

fn nonempty(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.is_empty())
}

fn image(block: &Value) -> Option<&str> {
    let source = &block["source"];
    let reference = nonempty(&block["ref"])
        .or_else(|| nonempty(&source["url"]))
        .or_else(|| nonempty(&source["file_id"]))?;
    (!reference
        .trim_start()
        .to_ascii_lowercase()
        .starts_with("data:"))
    .then_some(reference)
}

fn blocks(content: &Value) -> &[Value] {
    content.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn public_text(block: &Value) -> Option<&str> {
    if block["type"] != "text" {
        return None;
    }
    block["text"].as_str().or_else(|| block["content"].as_str())
}

/// The text of what a user's row holds, when it holds any.
fn user_text(content: &Value) -> Option<String> {
    let texts: Vec<_> = blocks(content).iter().filter_map(public_text).collect();
    let joined = (!texts.is_empty()).then(|| texts.join("\n"));
    content.as_str().map(str::to_owned).or(joined)
}

fn tool_result(content: &Value) -> bool {
    blocks(content).iter().any(|b| b["type"] == "tool_result")
}

/// What a row of a transcript asks: a user's words, where they are no tool's result.
pub(super) fn asks(row: &[u8]) -> Option<String> {
    let row: Value = serde_json::from_slice(row).ok()?;
    let content = &row["message"]["content"];
    let asks = row["type"] == "user" && row["isMeta"] != true && !tool_result(content);
    user_text(content).filter(|_| asks)
}

impl Work {
    pub(super) fn text(&mut self, s: &str) {
        self.parts.push(Part::Text(s.to_owned()));
    }

    pub(super) fn spoken(&self) -> String {
        self.parts
            .iter()
            .filter_map(|part| match part {
                Part::Text(s) => Some(s.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn block(&mut self, block: &Value) {
        match block["type"].as_str() {
            Some("text") => {
                if let Some(s) = public_text(block) {
                    self.text(s);
                }
            }
            Some("tool_use" | "tool_call") => self.call(block),
            Some("tool_result") => self.result(block),
            Some("image" | "image_ref") => {
                if let Some(r) = image(block) {
                    self.parts.push(Part::Image(r.to_owned()));
                }
            }
            _ => {}
        }
    }

    fn call(&mut self, block: &Value) {
        let (Some(id), Some(name), Some(input)) = (
            nonempty(&block["id"]),
            nonempty(&block["name"]),
            block.get("input"),
        ) else {
            return;
        };
        self.restricted_input |= private_input(input);
        self.calls.insert(id.to_owned());
        self.parts.push(Part::Call {
            id: id.to_owned(),
            name: name.to_owned(),
            input: input.to_string(),
        });
    }

    fn result(&mut self, block: &Value) {
        let id = nonempty(&block["tool_use_id"]).or_else(|| nonempty(&block["tool_call_id"]));
        let Some(id) = id.filter(|id| self.calls.contains(*id)) else {
            return;
        };
        let result = |text: &str| Part::Result {
            id: id.to_owned(),
            content: text.to_owned(),
        };
        let content = &block["content"];
        if let Some(s) = content.as_str() {
            self.parts.push(result(s));
        }
        for item in blocks(content) {
            if let Some(s) = public_text(item) {
                self.parts.push(result(s));
            } else if matches!(item["type"].as_str(), Some("image" | "image_ref")) {
                self.block(item);
            }
        }
    }
}

impl Handed {
    pub(super) fn event(o: Map<String, Value>) -> Self {
        use base64::Engine;
        let log = SessionLog::of(&o);
        if log.invalid() {
            return Self::rejected("the carried session log is incomplete or malformed");
        }
        let session_exchange = match o.get("session_exchange") {
            None | Some(Value::Null) => None,
            Some(Value::String(encoded)) => {
                let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(encoded) else {
                    return Self::rejected(
                        "the carried session exchange is incomplete or malformed",
                    );
                };
                Some(bytes)
            }
            Some(_) => {
                return Self::rejected("the carried session exchange is incomplete or malformed");
            }
        };
        let field = |key: &str| o.get(key).and_then(Value::as_str);
        let mut end = Self {
            session: session_of(&o),
            asked: field("asked")
                .or_else(|| field("prompt"))
                .map(str::to_owned),
            unread: field("unread")
                .map(|why| one_line(why, 600))
                .filter(|why| !why.is_empty()),
            broken: Broken::told(&o),
            log,
            ..Self::default()
        };
        let said = field("said")
            .or_else(|| field("response"))
            .or_else(|| field("last_assistant_message"));
        // The adapter's word that the turn ended and said nothing: no answer is missing then.
        let silent = o.get("no_words") == Some(&Value::Bool(true));
        let died = end.broken.is_some();
        if died {
            // What its log holds last may be an earlier turn's: the open turn's mark tells which part is its own.
            end.transcript = field("transcript_path").and_then(Transcript::now);
        }
        if let Some(path) = field("transcript_path").filter(|_| !died) {
            end.transcript(path, said.is_some() || silent);
        } else if let Some(parts) = o.get("exchange_parts") {
            let Some(parts) = parts.as_array() else {
                end.unread = Some("exchange_parts is not an array".into());
                return end;
            };
            for part in parts {
                end.work.block(part);
            }
        } else if said.is_none() && !died && !end.log.alone() {
            match session_exchange.map(String::from_utf8) {
                Some(Ok(exchange)) => end.lines(&exchange),
                // It came whole: the log itself is no text there, as `transcript` says of one that lies here.
                Some(Err(_)) => {
                    end.unread = Some("the transcript could not be read: it is not UTF-8".into());
                }
                None => {
                    if let Some(log) = end.log.carried() {
                        end.lines(&log);
                    }
                }
            }
        }
        // The adapter also supplies a joined summary, empty for tool-only work.
        if let Some(s) = said
            && (!s.is_empty() || end.work.parts.is_empty())
            && !end.work.parts.iter().any(|p| matches!(p, Part::Text(_)))
        {
            end.work.text(s);
        }
        // Words that are given all the same are the turn's answer.
        let answered = said.is_some_and(|said| !said.trim().is_empty());
        end.no_words = silent && !answered && end.unread.is_none();
        end
    }

    fn transcript(&mut self, path: &str, fallback: bool) {
        let log = match std::fs::read_to_string(path) {
            Ok(log) => log,
            Err(_) if fallback => return,
            Err(e) => {
                self.unread = Some(format!("the transcript {path} could not be read: {e}"));
                return;
            }
        };
        self.lines(&log);
    }

    pub(super) fn lines(&mut self, log: &str) {
        for line in log.lines().filter(|l| !l.trim().is_empty()) {
            let Ok(Value::Object(entry)) = serde_json::from_str(line) else {
                // A turn that was broken off may leave a line half written: the others stand.
                if self.broken.is_some() {
                    continue;
                }
                self.unread = Some("the transcript could not be read as JSON lines".into());
                return;
            };
            if entry.get("isMeta") == Some(&Value::Bool(true)) {
                continue;
            }
            let Some(message) = entry.get("message") else {
                continue;
            };
            let content = &message["content"];
            match entry.get("type").and_then(Value::as_str) {
                Some("user") => self.user(content),
                Some("assistant") => {
                    if let Some(s) = content.as_str() {
                        self.work.text(s);
                    }
                    for block in blocks(content) {
                        self.work.block(block);
                    }
                }
                _ => {}
            }
        }
    }

    // A user-role result is part of the lead's work, not a change of speaker.
    fn user(&mut self, content: &Value) {
        let items = blocks(content);
        if tool_result(content) {
            for block in items {
                self.work.block(block);
            }
            return;
        }
        // The rows of a turn that was broken off are its own part of the transcript: none of them begins another.
        if self.broken.is_some() {
            return;
        }
        let text = user_text(content);
        let images: Vec<_> = items
            .iter()
            .filter(|b| matches!(b["type"].as_str(), Some("image" | "image_ref")))
            .filter_map(image)
            .map(str::to_owned)
            .collect();
        if text.is_some() || !images.is_empty() {
            self.asked = Some(text.unwrap_or_default());
            self.work = Work {
                images,
                ..Work::default()
            };
        }
    }
}

// Counts are of bytes, before Talk splits each PartArgs on character boundaries.
// Only these counts delimit fields: even a literal complete frame is just payload.
fn field(value: &str) -> String {
    format!("{}:{value}", value.len())
}

impl Part {
    fn restricted(&self) -> bool {
        match self {
            Part::Text(s) | Part::Image(s) => sensitive(s),
            Part::Call { id, name, input } => sensitive(id) || sensitive(name) || sensitive(input),
            Part::Result { id, content } => sensitive(id) || sensitive(content),
        }
    }

    fn record(&self) -> String {
        match self {
            Part::Text(s) => format!("\nlead text {}", field(s)),
            Part::Image(r) => format!("\nlead image_ref {}", field(r)),
            Part::Call { id, name, input } => format!(
                "\nlead tool_call {}{}{}",
                field(id),
                field(name),
                field(input)
            ),
            Part::Result { id, content } => {
                format!("\nlead tool_result {}{}", field(id), field(content))
            }
        }
    }
}

impl Handed {
    pub(super) fn restricted(&self) -> bool {
        self.work.restricted_input
            || self.asked.as_deref().is_some_and(sensitive)
            || self.unread.as_deref().is_some_and(sensitive)
            || matches!(&self.broken, Some(Broken::Died(why)) if sensitive(why))
            || sensitive(&self.plain)
            || self.work.images.iter().any(|image| sensitive(image))
            || self.work.parts.iter().any(Part::restricted)
    }

    pub(super) fn empty(&self) -> bool {
        self.asked.is_none()
            && self.work.parts.is_empty()
            && self.plain.is_empty()
            && self.unread.is_none()
            && self.broken.is_none()
            && !self.no_words
    }

    pub(super) fn recording(&self, opened: Option<&str>, wrote: &str, seat: &str) -> Vec<String> {
        let wrote = &self.log.named(wrote);
        if self.unread.is_some()
            || self.broken.is_some()
            || (opened.is_none() && !self.plain.is_empty())
        {
            let text = opened.map_or_else(|| self.whole(), |o| self.going_on(o));
            return vec![completion_text(text, wrote, seat)];
        }
        let mut parts = vec![self.source(opened)];
        parts.extend(self.work.parts.iter().map(Part::record));
        if self.work.parts.is_empty() {
            parts.push(format!("\nlead text {}", field(&self.plain)));
        }
        let silent = self.no_words.then(|| format!("\n{NO_WORDS}"));
        let trailer = completion_text(silent.unwrap_or_default(), wrote, seat);
        parts
            .last_mut()
            .unwrap()
            .push_str(&format!("\nend {}", field(&trailer)));
        parts
    }

    fn source(&self, opened: Option<&str>) -> String {
        let previous = opened
            .and_then(|o| o.split_once(&format!("\n{ASKED}")))
            .map(|(_, s)| s);
        let mut source = match previous {
            Some(s)
                if self
                    .asked
                    .as_ref()
                    .is_none_or(|asked| flat(asked) == flat(s)) =>
            {
                format!("{HEADER}\nexternal opened {}:", s.len())
            }
            _ => format!(
                "{HEADER}\nexternal text {}",
                field(self.asked.as_deref().unwrap_or_default())
            ),
        };
        for image in &self.work.images {
            source.push_str(&format!("\nexternal image_ref {}", field(image)));
        }
        source
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tool_only_stop_neither_invents_a_result_nor_speaks_the_summary() {
        let event = json!({"asked": "read", "said": "", "exchange_parts": [
            {"type":"tool_call", "id":"one", "name":"read", "input":{}},
            {"type":"tool_result", "tool_call_id":"two", "content":"unrelated"},
            {"type":"tool_result", "tool_call_id":"one"}
        ]});
        let end = Handed::of(&event.to_string());
        assert!(matches!(end.work.parts.as_slice(), [Part::Call {id,..}] if id=="one"));
        assert!(!end.restricted());
    }

    #[test]
    fn private_input_refuses_the_whole_recording() {
        let event = json!({"asked":"read", "said":"done", "exchange_parts":[
            {"type":"tool_call", "id":"one", "name":"read", "input":{"nested":[{"password":"private"}]}}
        ]});
        assert!(Handed::of(&event.to_string()).restricted());
    }
}
