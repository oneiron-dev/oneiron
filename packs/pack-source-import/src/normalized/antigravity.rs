//! Antigravity CLI's full step log (`transcript_full.jsonl`) as sourced evidence: one message for
//! each step, its parts in the log's order. The text is handed in; no CLI runs and no session is
//! followed. For `Format::AntigravityLog`, `body/adapters.rs` reads the turns and `body/run.rs`
//! routes the full messages to Talk's keeper through `body/session.rs`.
//!
//! A line is one step: `{step_index, source, type, status, created_at, content, thinking,
//! tool_calls, …}`. The client names the conversation ([`HistoryFile::stem`]), since the file is
//! `transcript_full` for every one. What the person, the system or the model said is a `text`
//! part, and only those make a message's `content`. Thinking, calls and returns are parts of their
//! own kinds, so a projection for search can take the tools and leave the `reasoning` out.
//!
//! A return is linked to its call by the id the log states. Where a run states none, a call is
//! known by its step and its place in it, and the returns of a complete run (a `GENERIC` step for
//! each call, right after the planner's step in step order: the return of call `o` of step `P` is
//! step `P + 1 + o`, wherever the log wrote it) are matched by position and say so (`association:
//! "ordinal"`). Those steps alone decide it, so a log that grows moves no link. Any other return
//! keeps `id: null`: what it answers is not known, and nothing here guesses it.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

use super::parsed::{ParsedImport, ParsedMessage};
use super::{
    IngestError, IngestResult, IngestSource, NormalizedIngestBatch, NormalizedIngestRecord,
};
use crate::history::{DELEGATING_AGENT, HistoryFile};

pub const ANTIGRAVITY_SOURCE_ID: &str = "antigravity";

/// The log of the conversation the file names, as one of this module's sources.
#[derive(Debug, Clone)]
pub struct AntigravitySource(pub HistoryFile);

impl IngestSource for AntigravitySource {
    fn normalize(&self, input: &str) -> IngestResult<NormalizedIngestBatch> {
        Ok(self.parse_import(input, 0)?.normalized)
    }

    /// Every step is a message; the records are the messages that hold spoken words.
    fn parse_import(&self, input: &str, recorded_at: u64) -> IngestResult<ParsedImport> {
        let steps = read(&self.0, input)?;
        let messages: Vec<ParsedMessage> = steps
            .iter()
            .map(|step| step.message(&self.0, recorded_at))
            .collect();
        Ok(ParsedImport {
            normalized: NormalizedIngestBatch {
                source_id: ANTIGRAVITY_SOURCE_ID,
                records: messages.iter().filter_map(record).collect(),
                claims: Vec::new(),
                entities: Vec::new(),
                note_fallback: None,
            },
            messages,
            resource_uris: Vec::new(),
        })
    }
}

impl HistoryFile {
    /// An Antigravity CLI step log as one message for each step, in the log's order:
    /// [`ParsedMessage`]'s fields, the ordered `parts`, and what else the log states of the step
    /// (`step_index`, `source`, `type`, `status`, `created_at`, `model`, the token counts) under
    /// the log's own names. `stem` is the conversation's id as the client gives it. A step with no
    /// spoken words is a message all the same, with empty `content`.
    ///
    /// # Errors
    ///
    /// [`IngestError`] with the line that is not the log's layout. A last line cut short is no
    /// error: the CLI is still writing it, and the next read has it whole.
    pub fn antigravity_messages(&self, input: &str, recorded_at: u64) -> IngestResult<Vec<Value>> {
        let steps = read(self, input)?;
        Ok(steps
            .into_iter()
            .map(|step| step.envelope(self, recorded_at))
            .collect())
    }
}

/// The spoken words of a message, by who the log says spoke, else by its role.
fn record(message: &ParsedMessage) -> Option<NormalizedIngestRecord> {
    let speaker = message.speaker_id.as_ref().unwrap_or(&message.role);
    let spoken = !message.content.trim().is_empty();
    spoken.then(|| NormalizedIngestRecord {
        speaker: Some(speaker.clone()),
        ..message.record()
    })
}

type Fields = Map<String, Value>;

/// The log's steps in its order. A step it states again (its status moved on, or a resumed session
/// wrote it a second time) stands as it was stated last, in the place it took first.
fn read(file: &HistoryFile, input: &str) -> IngestResult<Vec<Step>> {
    let source_id = ANTIGRAVITY_SOURCE_ID;
    let mut steps: Vec<Step> = Vec::new();
    let mut places: BTreeMap<String, usize> = BTreeMap::new();
    let mut lines = (1..)
        .zip(input.lines())
        .filter(|(_, text)| !text.trim().is_empty())
        .peekable();
    while let Some((line, text)) = lines.next() {
        let fields = match serde_json::from_str(text) {
            Ok(Value::Object(fields)) => fields,
            Ok(_) => return Err(IngestError::JsonLineNotObject { source_id, line }),
            Err(error) if error.is_eof() && lines.peek().is_none() => break,
            Err(error) => {
                let message = error.to_string();
                return Err(IngestError::InvalidJson {
                    source_id,
                    line,
                    message,
                });
            }
        };
        let step = Step::read(&file.stem, line, fields)?;
        match places.get(&step.id) {
            Some(&place) => steps[place] = step,
            None => {
                places.insert(step.id.clone(), steps.len());
                steps.push(step);
            }
        }
    }
    link(&mut steps);
    Ok(steps)
}

/// Matches the returns of every complete run by position to the batch right before it in step
/// order: the return of call `o` of the planner's step `P` is step `P + 1 + o`, wherever the log
/// wrote it (a block is at times written out of place). A planner's step that states no
/// `step_index` keeps its line: its run is the steps right after it in the log. No step past the
/// run is looked at, so a return is never carried to another batch, whatever comes later.
fn link(steps: &mut [Step]) {
    let indexed: BTreeMap<u64, usize> = steps
        .iter()
        .enumerate()
        .filter_map(|(place, step)| Some((step.index?, place)))
        .collect();
    for at in 0..steps.len() {
        let (calls, index) = (steps[at].batch(), steps[at].index);
        // The places of the run's steps: the return of call `o` is the `1 + o`-th step after.
        let run: Option<Vec<usize>> = (1..=calls.len())
            .map(|after| match index {
                Some(index) => {
                    let step = index.checked_add(u64::try_from(after).ok()?)?;
                    indexed.get(&step).copied()
                }
                None => Some(at + after).filter(|place| *place < steps.len()),
            })
            .collect();
        let run = run.filter(|run| run.iter().all(|place| steps[*place].open_link().is_some()));
        for (place, call) in run.into_iter().flatten().zip(calls) {
            if let Some(link) = steps[place].open_link() {
                *link = Link::Ordinal(call);
            }
        }
    }
}

/// One step: its parts, and what else the log states of it.
struct Step {
    id: String,
    /// The `step_index` the log states, where it states one.
    index: Option<u64>,
    role: &'static str,
    parts: Vec<Part>,
    stated: Fields,
}

impl Step {
    fn read(conversation: &str, line: usize, mut fields: Fields) -> IngestResult<Self> {
        // `step_index` counts within one conversation. A step that states none is known by its
        // line, which a log that grows keeps.
        let index = fields.get("step_index").and_then(Value::as_u64);
        let id = match index {
            Some(index) => format!("{conversation}:{index}"),
            None => format!("{conversation}:L{line}"),
        };
        let kind = fields.get("type").and_then(Value::as_str);
        let (role, parts) = match kind.unwrap_or_default().to_owned().as_str() {
            "USER_INPUT" => ("user", Vec::from_iter(said(&mut fields, line)?)),
            "SYSTEM_MESSAGE" => ("system", Vec::from_iter(said(&mut fields, line)?)),
            "PLANNER_RESPONSE" => ("assistant", planned(&mut fields, &id, line)?),
            "TOOL_CALL" => {
                let call = taken(&mut fields, &["id", "name", "args", "input", "content"]);
                ("assistant", vec![called(call, format!("{id}/0"))])
            }
            "IMAGE_REF" => {
                let image = taken(&mut fields, &["ref", "content"]);
                ("assistant", vec![Part::Image(image)])
            }
            // What a tool gave back, though a `GENERIC` step says `source: MODEL`. A type this
            // reader does not know is kept the same way: nothing says that it was spoken.
            _ => ("tool", vec![returned(&mut fields)]),
        };
        Ok(Self {
            id,
            index,
            role,
            parts,
            stated: fields,
        })
    }

    fn is(&self, kind: &str) -> bool {
        self.stated.get("type").is_some_and(|stated| stated == kind)
    }

    /// The ids of the calls a planner's step makes, in order.
    fn batch(&self) -> Vec<Value> {
        let calls = self.parts.iter().filter_map(|part| match part {
            Part::Call { id, .. } if self.is("PLANNER_RESPONSE") => Some(id.clone()),
            _ => None,
        });
        calls.collect()
    }

    /// The link of a `GENERIC` return that names no call.
    fn open_link(&mut self) -> Option<&mut Link> {
        let generic = self.is("GENERIC");
        match self.parts.as_mut_slice() {
            [Part::Return { link, .. }] if generic && matches!(link, Link::Unknown) => Some(link),
            _ => None,
        }
    }

    /// The step in the import's own shape. Only a subagent's prompts have a speaker the log's
    /// client can name: the agent that delegated the task, never a person.
    fn message(&self, file: &HistoryFile, recorded_at: u64) -> ParsedMessage {
        let delegated = self.role == "user" && file.parent.is_some();
        ParsedMessage {
            message_id: self.id.clone(),
            conversation_id: file.stem.clone(),
            platform_source: ANTIGRAVITY_SOURCE_ID.to_owned(),
            role: self.role.to_owned(),
            content: self.parts.iter().filter_map(Part::spoken).collect(),
            speaker_id: delegated.then(|| DELEGATING_AGENT.to_owned()),
            occurred_at: self.occurred_at(),
            recorded_at,
            character_card: None,
            is_group_chat: false,
        }
    }

    /// The time the log states for the step, in Unix milliseconds.
    fn occurred_at(&self) -> Option<u64> {
        let stated = self.stated.get("created_at")?.as_str()?;
        let time = chrono::DateTime::parse_from_rfc3339(stated).ok()?;
        u64::try_from(time.timestamp_millis()).ok()
    }

    fn envelope(self, file: &HistoryFile, recorded_at: u64) -> Value {
        let mut own = json!(self.message(file, recorded_at));
        if let Some(parent) = &file.parent {
            own["parent"] = json!(parent);
        }
        own["parts"] = self.parts.into_iter().map(Part::json).collect();
        beside(own, self.stated)
    }
}

/// One part of a step. `Fields` are what the log states of a part beside the contract's names.
enum Part {
    Text(String),
    Reasoning(String, Fields),
    Call {
        id: Value,
        name: Value,
        input: Value,
        stated: Fields,
    },
    Return {
        link: Link,
        output: Value,
        /// `None` where the log does not say whether it failed.
        is_error: Option<bool>,
    },
    Image(Fields),
}

/// The call a return answers.
enum Link {
    Unknown,
    /// The log names it.
    Stated(Value),
    /// The one at the return's own place in its run: derived, and marked so.
    Ordinal(Value),
}

impl Part {
    /// The words of a part that was said: a text, and nothing else.
    fn spoken(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    fn json(self) -> Value {
        match self {
            Self::Text(text) => json!({"kind": "text", "text": text}),
            Self::Reasoning(text, stated) => {
                beside(json!({"kind": "reasoning", "text": text}), stated)
            }
            Self::Call {
                id,
                name,
                input,
                stated,
            } => {
                let call = json!({"kind": "tool_call", "id": id, "name": name, "input": input});
                beside(call, stated)
            }
            Self::Return {
                link,
                output,
                is_error,
            } => {
                let mut part =
                    json!({"kind": "tool_result", "output": output, "is_error": is_error});
                part["id"] = match link {
                    Link::Unknown => Value::Null,
                    Link::Stated(call) => call,
                    Link::Ordinal(call) => {
                        part["association"] = json!("ordinal");
                        call
                    }
                };
                part
            }
            Self::Image(stated) => beside(json!({"kind": "image"}), stated),
        }
    }
}

/// `own` with what the log states beside it. A name `own` holds is never the log's to set: source
/// data does not speak for the import.
fn beside(mut own: Value, stated: Fields) -> Value {
    if let Value::Object(own) = &mut own {
        for (name, value) in stated {
            own.entry(name).or_insert(value);
        }
    }
    own
}

/// What was said in a step, exactly as stated.
fn said(fields: &mut Fields, line: usize) -> IngestResult<Option<Part>> {
    let words = field::<String>(fields, "content", line)?;
    Ok(words.filter(|words| !words.is_empty()).map(Part::Text))
}

/// A planner's step: its thinking, its words, then its calls in order.
fn planned(fields: &mut Fields, id: &str, line: usize) -> IngestResult<Vec<Part>> {
    let mut parts = Vec::new();
    let thinking = field::<String>(fields, "thinking", line)?;
    if let Some(thinking) = thinking.filter(|thinking| !thinking.is_empty()) {
        parts.push(Part::Reasoning(thinking, taken(fields, &["signature"])));
    }
    parts.extend(said(fields, line)?);
    let calls = field::<Vec<Fields>>(fields, "tool_calls", line)?.unwrap_or_default();
    for (place, call) in calls.into_iter().enumerate() {
        parts.push(called(call, format!("{id}/{place}")));
    }
    Ok(parts)
}

/// A call by the id the log states, else by `place`: its step and its place in it.
fn called(mut call: Fields, place: String) -> Part {
    let input = call.remove("args").or_else(|| call.remove("input"));
    Part::Call {
        id: call_id(call.remove("id")).unwrap_or(Value::String(place)),
        name: call.remove("name").unwrap_or_default(),
        input: input.unwrap_or_default(),
        stated: call,
    }
}

/// What came back from a tool. It failed when the log says so, by its flag or else by the step's
/// status; a status that is neither done nor an error leaves that unknown, never a success.
fn returned(fields: &mut Fields) -> Part {
    let flag = fields.get("is_error").and_then(Value::as_bool);
    let status = fields.get("status").and_then(Value::as_str);
    let is_error = flag.or(match status {
        Some("DONE") => Some(false),
        Some("ERROR") => Some(true),
        _ => None,
    });
    Part::Return {
        link: call_id(fields.remove("tool_call_id")).map_or(Link::Unknown, Link::Stated),
        output: fields.remove("content").unwrap_or_default(),
        is_error,
    }
}

/// An id the log states; an empty one names nothing.
fn call_id(stated: Option<Value>) -> Option<Value> {
    stated.filter(|id| !id.is_null() && id != "")
}

/// The fields of these names, moved out of the step.
fn taken(fields: &mut Fields, names: &[&str]) -> Fields {
    let taken = names.iter().filter_map(|name| fields.remove_entry(*name));
    taken.collect()
}

/// A field of the log's layout, moved out of the step; `None` where it states none.
fn field<T: DeserializeOwned>(
    fields: &mut Fields,
    name: &str,
    line: usize,
) -> IngestResult<Option<T>> {
    let stated = fields.remove(name).unwrap_or_default();
    serde_json::from_value(stated).map_err(|_| IngestError::InvalidDocumentField {
        source_id: ANTIGRAVITY_SOURCE_ID,
        path: format!("line {line}: {name}"),
    })
}
