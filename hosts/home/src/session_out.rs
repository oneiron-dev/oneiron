//! `oneiron session-messages SESSION` is a read-only, local export. Redact before
//! the Messages codec sees the stored content, then check the wire form again.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use host_node::door;
use host_node::session_redaction::{Clean, Redactor, distinct};
use pack_model_wire::forms::{
    CallKind, ImageContent, Message, Part, ReasoningKind, Role, Route, SlotRequest,
    limits_not_stated,
};
use pack_model_wire::messages::build_request;
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

pub fn command(args: &[String]) -> Option<ExitCode> {
    let done = match args {
        [name, session] if name == "session-messages" => export(session),
        [name, ..] if name == "session-messages" => {
            Err(Failure::usage("usage: oneiron session-messages SESSION"))
        }
        _ => return None,
    };
    Some(match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure { code, says, word }) => {
            let word = word.map(|word| format!(": {word}")).unwrap_or_default();
            eprintln!("session-messages: {says}{word}");
            ExitCode::from(code)
        }
    })
}

/// Diagnostics may only contain fixed text and a redacted refusal word.
struct Failure {
    code: u8,
    says: &'static str,
    word: Option<Clean>,
}

impl Failure {
    fn usage(says: &'static str) -> Self {
        Self {
            code: 2,
            ..Self::of(says)
        }
    }

    const fn of(says: &'static str) -> Self {
        Self {
            code: 1,
            says,
            word: None,
        }
    }
}

fn export(session: &str) -> Result<(), Failure> {
    let door = door::found_door().ok_or(Failure::usage(
        "host.no_door: set ONEIRON_DOOR to the socket that `run <data> <keys>` serves \
         (<keys>/door)",
    ))?;
    let mut stored = Stored {
        door,
        session,
        unbound: 0,
    };
    let history = history(stored.messages()?)?;
    if stored.unbound > 0 {
        eprintln!(
            "session-messages: {} value(s) of a tool look like a kept payload and are none of this \
             session's; they stand as stored",
            stored.unbound
        );
    }
    let mut out = std::io::stdout().lock();
    writeln!(out, "{history}")
        .and_then(|()| out.flush())
        .map_err(|_| Failure::of("the history could not be written out"))
}

struct Stored<'a> {
    door: PathBuf,
    session: &'a str,
    /// Values inside a tool's payload that look like a reference and that the door refused.
    unbound: usize,
}

struct Apart<'a> {
    binding: &'a Value,
    length: u64,
}

impl<'a> Apart<'a> {
    fn of(value: &'a Value, exact: bool) -> Option<Self> {
        let fields = value.as_object()?;
        let binding = fields.get("binding")?;
        let length = fields.get("length")?.as_u64()?;
        let known = |name: &String| matches!(name.as_str(), "binding" | "length" | "preview");
        (!exact || fields.keys().all(known)).then_some(Self { binding, length })
    }
}

#[derive(Clone, Copy)]
enum Field {
    Text,
    Input,
    Output,
    NestedToolValue,
}

impl Stored<'_> {
    fn read(&self, mut args: Value) -> Result<Value, Failure> {
        args["session"] = json!(self.session);
        let call = json!({"verb": "talk.read.session", "args": args});
        let mut reply = door::ask(&self.door, "call", &call)
            .map_err(|_| Failure::of("the door did not answer"))?;
        if let Some(error) = reply.get("error").filter(|error| !error.is_null()) {
            let word = error
                .pointer("/data/word")
                .cloned()
                .unwrap_or(json!("it gave no word"));
            let word = Some(Redactor::default().finish(word));
            return Err(Failure {
                word,
                ..Failure::of("the door refused the read")
            });
        }
        match reply.pointer("/result/answer").and_then(Value::as_str) {
            Some("done") => Ok(reply["result"]["output"].take()),
            Some("held") => Err(Failure::of("the door holds the read until it is approved")),
            _ => Err(Failure::of("the door's answer is none this program knows")),
        }
    }

    /// Every message in the order it is stored, each payload back in its field.
    fn messages(&mut self) -> Result<Vec<Value>, Failure> {
        let mut messages = Vec::new();
        let mut seen = HashSet::new();
        let mut page = self.read(json!({}))?;
        loop {
            let Some(Value::Array(read)) = page.get_mut("messages").map(Value::take) else {
                return Err(Failure::of("the door's answer holds no messages"));
            };
            for mut message in read {
                self.complete(&mut message)?;
                messages.push(message);
            }
            let next = page["next"].take();
            if next.is_null() {
                return Ok(messages);
            }
            let args = json!({"after": next});
            if !seen.insert(next) {
                return Err(Failure::of("the door gave one page of the session twice"));
            }
            page = self.read(args)?;
        }
    }

    fn payload(&self, apart: Apart<'_>) -> Result<Vec<u8>, Failure> {
        const BROKEN: Failure = Failure::of("a payload of the session did not come whole");
        let mut bytes: Vec<u8> = Vec::new();
        loop {
            let before = bytes.len();
            let args = json!({"binding": apart.binding, "offset": before});
            let read = self.read(args)?;
            for byte in read["bytes"].as_array().ok_or(BROKEN)? {
                let byte = byte.as_u64().and_then(|byte| u8::try_from(byte).ok());
                bytes.push(byte.ok_or(BROKEN)?);
            }
            match &read["next"] {
                Value::Null => break,
                next if bytes.len() > before && *next == json!(bytes.len()) => {}
                _ => return Err(BROKEN),
            }
        }
        if bytes.len() as u64 != apart.length {
            return Err(BROKEN);
        }
        Ok(bytes)
    }

    fn complete(&mut self, message: &mut Value) -> Result<(), Failure> {
        self.whole(message, false)?;
        if !message.is_object() {
            return Err(Failure::of(
                "the door's answer holds a message of no known form",
            ));
        }
        if let Some(content) = message.get_mut("content") {
            self.fill(content, Field::Text)?;
        }
        let Some(parts) = message.get_mut("parts") else {
            return Ok(());
        };
        self.whole(parts, false)?;
        for part in parts.as_array_mut().into_iter().flatten() {
            self.whole(part, true)?;
            for (name, field) in part.as_object_mut().into_iter().flatten() {
                let kind = match name.as_str() {
                    "input" => Field::Input,
                    "output" => Field::Output,
                    _ => Field::Text,
                };
                self.fill(field, kind)?;
            }
        }
        Ok(())
    }

    fn whole(&self, value: &mut Value, exact: bool) -> Result<(), Failure> {
        if let Some(apart) = Apart::of(value, exact) {
            *value = serde_json::from_slice(&self.payload(apart)?)
                .map_err(|_| Failure::of("a kept payload is not the JSON it stands for"))?;
        }
        Ok(())
    }

    /// Only an exact reference inside tool data may be a lookalike. If the door
    /// refuses it, keep the tool's value. A refusal at the field root is fatal.
    fn fill(&mut self, value: &mut Value, kind: Field) -> Result<(), Failure> {
        let tool = !matches!(kind, Field::Text);
        if let Some(apart) = Apart::of(value, tool) {
            let bytes = match self.payload(apart) {
                Err(failure)
                    if matches!(kind, Field::NestedToolValue) && failure.word.is_some() =>
                {
                    self.unbound += 1;
                    return Ok(());
                }
                result => result?,
            };
            *value = match kind {
                Field::Input => serde_json::from_slice(&bytes)
                    .unwrap_or_else(|_| Value::String(text_of_bytes(bytes))),
                _ => Value::String(text_of_bytes(bytes)),
            };
            return Ok(());
        }
        let child = if tool {
            Field::NestedToolValue
        } else {
            Field::Text
        };
        match value {
            Value::Array(items) => items.iter_mut().try_for_each(|item| self.fill(item, child)),
            Value::Object(fields) => fields
                .values_mut()
                .try_for_each(|field| self.fill(field, child)),
            _ => Ok(()),
        }
    }
}

fn text_of_bytes(bytes: Vec<u8>) -> String {
    match String::from_utf8(bytes) {
        Ok(text) => serde_json::from_str(&text).unwrap_or(text),
        Err(error) => STANDARD.encode(error.as_bytes()),
    }
}

fn history(messages: Vec<Value>) -> Result<Clean, Failure> {
    let mut redactor = Redactor::default();
    let parts = placed(messages);
    let stored: Vec<_> = parts.iter().map(call_id).collect();
    let mut copy = Value::Array(parts);
    redactor.redact(&mut copy);
    let Value::Array(mut parts) = copy else {
        unreachable!("a list stays a list")
    };
    link(&mut parts, stored);

    let request = request(&parts);
    let unshaped = || Failure::of("the session does not fit the Messages form");
    // Only the history is exported. The codec requires a reply cap even for a local copy.
    let wire = build_request(&request, &request.limits, 1, false).map_err(|_| unshaped())?;
    let mut wire: Map<String, Value> =
        serde_json::from_slice(&wire.body).map_err(|_| unshaped())?;
    wire.retain(|name, _| matches!(name.as_str(), "messages" | "system"));
    let mut history = Value::Object(wire);

    // The codec states an error bit for every result; one the source left out is left out.
    let blocks = history["messages"].as_array_mut().into_iter().flatten();
    let blocks = blocks.flat_map(|message| message["content"].as_array_mut().into_iter().flatten());
    let results = parts.iter().filter(|part| part["kind"] == "tool_result");
    for (block, part) in blocks
        .filter(|block| block["type"] == "tool_result")
        .zip(results)
    {
        if let (false, Some(block)) = (part["is_error"].is_boolean(), block.as_object_mut()) {
            block.remove("is_error");
        }
    }
    Ok(redactor.finish(history))
}

/// Preserve unrecognized parts as text, including malformed images.
fn placed(messages: Vec<Value>) -> Vec<Value> {
    let mut placed = Vec::new();
    for (index, mut message) in messages.into_iter().enumerate() {
        let parts = match message["parts"].take() {
            Value::Array(parts) if !parts.is_empty() => parts,
            Value::Null | Value::Array(_) => {
                vec![json!({"kind": "text", "text": message["content"].take()})]
            }
            other => vec![other],
        };
        for part in parts {
            let known = match part["kind"].as_str() {
                Some("text" | "reasoning" | "tool_call" | "tool_result") => true,
                Some("image") => image_source(&part).is_some(),
                _ => false,
            };
            let mut part = if known {
                part
            } else {
                json!({"kind": "text", "text": part})
            };
            let role = match (part["kind"].as_str(), message["role"].as_str()) {
                (Some("tool_call" | "reasoning"), _) => "assistant",
                (Some("tool_result"), _) => "user",
                (_, Some("assistant" | "ai" | "model")) => "assistant",
                (Some("text"), Some("system" | "developer")) => "system",
                _ => "user",
            };
            part["role"] = json!(role);
            part["message"] = json!(index);
            placed.push(part);
        }
    }
    placed
}

fn call_id(part: &Value) -> Option<String> {
    if !matches!(part["kind"].as_str(), Some("tool_call" | "tool_result")) {
        return None;
    }
    match &part["id"] {
        Value::String(id) => Some(id.clone()).filter(|id| !id.is_empty()),
        Value::Number(id) => Some(id.to_string()),
        _ => None,
    }
}

/// Link calls to results by their original IDs. Redaction may collapse distinct IDs
/// onto the same text. Reserve unchanged IDs before assigning unique replacements.
fn link(parts: &mut [Value], stored: Vec<Option<String>>) {
    let left = parts.iter().map(call_id).zip(&stored);
    let whole = left
        .filter(|(left, stored)| left == *stored)
        .filter_map(|(id, _)| id);
    let mut taken: BTreeSet<String> = whole.collect();
    let mut shown: BTreeMap<String, String> =
        taken.iter().map(|id| (id.clone(), id.clone())).collect();
    for (part, stored) in parts.iter_mut().zip(stored) {
        let free = |name: String| distinct(name, |name| taken.contains(name));
        let id = match (part["kind"].as_str(), stored) {
            (_, Some(stored)) => {
                let left = call_id(part).unwrap_or_default();
                shown.entry(stored).or_insert_with(|| free(left)).clone()
            }
            (Some("tool_call"), None) => free("local_call".into()),
            (Some("tool_result"), None) => free("local_result".into()),
            _ => continue,
        };
        taken.insert(id.clone());
        part["id"] = json!(id);
    }
}

fn request(parts: &[Value]) -> SlotRequest {
    let mut messages: Vec<Message> = Vec::new();
    let mut last = None;
    for part in parts {
        let shapes = shapes(part);
        if shapes.is_empty() {
            continue;
        }
        let place = Some((&part["message"], &part["role"]));
        if place == last
            && let Some(message) = messages.last_mut()
        {
            message.parts.extend(shapes);
            continue;
        }
        let role = match part["role"].as_str() {
            Some("assistant") => Role::Assistant,
            Some("system") => Role::System,
            _ => Role::User,
        };
        messages.push(Message {
            role,
            parts: shapes,
        });
        last = place;
    }
    SlotRequest {
        kind: CallKind::Generate,
        model: String::new(),
        route: Route {
            provider: "anthropic".into(),
            codec: "anthropic.messages".into(),
            host: None,
            base_path: String::new(),
            login: None,
        },
        messages,
        tools: Vec::new(),
        params: BTreeMap::new(),
        provider_options: BTreeMap::new(),
        schema: None,
        deadline: None,
        limits: limits_not_stated(),
        voice: None,
        raw_controls: Vec::new(),
    }
}

/// One stored part as the codec's: none for an empty one, two for thinking that is both legible
/// and opaque.
fn shapes(part: &Value) -> Vec<Part> {
    let words = |name: &str| match part.get(name) {
        None => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    };
    match part["kind"].as_str() {
        Some("reasoning") => {
            let signature = part["signature"].as_str().map(str::to_owned);
            let text = words("text");
            let legible = (!text.is_empty() || signature.is_some()).then_some(Part::Reasoning {
                text,
                signature,
                kind: ReasoningKind::Full,
                data: None,
            });
            let opaque = under(part, &["data", "encrypted_content"]).map(|data| Part::Reasoning {
                text: String::new(),
                signature: None,
                kind: ReasoningKind::Encrypted,
                data: Some(data.to_owned()),
            });
            legible.into_iter().chain(opaque).collect()
        }
        Some("tool_call") => {
            // The wire takes an object: anything else stands whole under one name.
            let input = match part.get("input") {
                None => "{}".to_owned(),
                Some(input @ Value::Object(_)) => input.to_string(),
                Some(other) => json!({ "input": other }).to_string(),
            };
            vec![Part::ToolCall {
                call_id: words("id"),
                name: words("name"),
                input,
                signature: None,
            }]
        }
        Some("tool_result") => vec![Part::ToolResult {
            call_id: words("id"),
            output: words("output"),
            is_error: part["is_error"] == true,
        }],
        Some("image") => image(part).into_iter().collect(),
        _ if part["text"].is_null() => Vec::new(),
        _ => match words("text") {
            text if text.is_empty() => Vec::new(),
            text => vec![Part::Text {
                text,
                signature: None,
            }],
        },
    }
}

enum Image<'a> {
    Base64(&'a str),
    Url(&'a str),
}

fn image_source(part: &Value) -> Option<Image<'_>> {
    under(part, &["data"])
        .map(Image::Base64)
        .or_else(|| under(part, &["url", "image_url"]).map(Image::Url))
}

fn image(part: &Value) -> Option<Part> {
    let mut media_type =
        under(part, &["media_type", "mime_type", "mimeType"]).unwrap_or("application/octet-stream");
    let image = match image_source(part)? {
        Image::Base64(data) => ImageContent::Base64 {
            data: data.to_owned(),
        },
        Image::Url(url) => match url
            .strip_prefix("data:")
            .and_then(|v| v.split_once(";base64,"))
        {
            Some((mime, data)) => {
                media_type = mime;
                ImageContent::Base64 {
                    data: data.to_owned(),
                }
            }
            None => ImageContent::Url {
                url: url.to_owned(),
            },
        },
    };
    Some(Part::Image {
        media_type: media_type.to_owned(),
        image,
    })
}

/// The first string in `value` that stands under one of `names`, the nearest first.
fn under<'a>(value: &'a Value, names: &[&str]) -> Option<&'a str> {
    let fields = value.as_object()?;
    let here = names.iter().find_map(|name| fields.get(*name)?.as_str());
    here.or_else(|| fields.values().find_map(|field| under(field, names)))
}
