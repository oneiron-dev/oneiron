//! The keeper's turns: the rows `memory.turn` and `memory.message` that the pack `talk` keeps of a conversation, read
//! for the tagger.
//!
//! The text of a LIVE turn is its own (under the turn's key) and then its later messages' in their order (each under
//! its message's key). The text of an IMPORTED turn is its messages' ordered PARTS: each part with words is one
//! message of the tagger's, under the key of the record the keeper indexes that part by, with its kind and its pin
//! beside it ([`PartLabel`]). So a thought is read as `reasoning` and never as speech, and a mark points at one part.
// NAMES[talk]: this crate cannot name that pack's crate, so the forms of an imported turn are spelt here a second
// time, from its `session.rs`: what it keeps beside a turn (`TurnBody.kept`, JSON) and beside a message
// (`MessageBody.kept`, postcard), and the origin of the record it indexes a part by.

use super::{MessageSeen, TurnSeen, to_hex};
use core_pack_api::CoreCalls;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::conversation::{
    MessageBody, TABLE_MESSAGE, TABLE_TURN, TurnBody, turn_key,
};
use core_pack_api::rows::memory::{RecordBody, RecordId, Source, WriterClass, record_key};
use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey, View};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// The kind of the record the keeper indexes one part of an imported message by.
const PART: Name = Name::new("memory.conversation.part");

/// The length of a turn's key: its conversation's id and its own. A message's key goes on from it.
pub const TURN_KEY_BYTES: usize = 66;

/// What the source states of an imported turn. Nothing here is guessed: what the source leaves out stays out, and
/// the actor who ran the import is never put in a speaker's place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Stated {
    pub imported: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker_id: Option<String>,
}

/// Which part of an imported message one message of the tagger's is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PartLabel {
    /// As the source names it: `text`, `reasoning`, `tool_call` or `tool_result`.
    pub kind: String,
    pub pin: Pin,
    /// The rows that show the part: its message and, where it stands, the keeper's record of it.
    #[serde(skip)]
    pub rows: Vec<RowKey>,
}

/// The keeper's pin of a part, its keys in hex.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Pin {
    pub session: Id,
    pub turn: String,
    pub message: String,
    pub part: u64,
    pub source: Source,
}

/// The labels of the imported turns one reading shows, by the ids the tagger is sent.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Labels {
    pub turns: BTreeMap<String, Stated>,
    pub parts: BTreeMap<String, PartLabel>,
}

#[derive(Deserialize)]
struct PartPin {
    session: Id,
    turn: RowKey,
    message: RowKey,
    part: u64,
    kind: String,
    source: Source,
}

#[derive(Deserialize)]
struct Payload {
    binding: Id,
    length: u64,
    hash: BlobHash,
}

#[derive(Deserialize)]
struct ImportedMessage {
    /// The source's message as JSON; a large value of it is `{"binding", "length"}`, its bytes the row's.
    message: Vec<u8>,
    pins: Vec<PartPin>,
    payloads: Vec<Payload>,
}

/// The turn a message of the keeper's belongs to, as its stored body names it.
pub(super) fn turn_of_message(view: &dyn View, message: &RowKey) -> Option<RowKey> {
    let row = view.get(message).filter(|row| row.kind == TABLE_MESSAGE)?;
    let body: MessageBody = row.read_in_form().ok()?;
    Some(turn_key(body.conversation, body.turn))
}

/// The turn a message's key hangs on: all that a message which is gone still says of it.
pub fn turn_under(message: &RowKey) -> Option<RowKey> {
    let turn = message.key.get(..TURN_KEY_BYTES)?;
    (message.table == TABLE_MESSAGE).then(|| RowKey::new(TABLE_TURN, turn))
}

/// The keeper's turn at `key`; `None` for a row that is gone, not shown, or no turn. The labels of an imported turn
/// go to `labels`. A turn that names more than `at_most` texts is answered with none of them read; with 0 its
/// messages are not looked for at all, which is enough to know that it stands, where, and what it follows.
pub fn read(
    view: &dyn View,
    core: &dyn CoreCalls,
    key: &RowKey,
    at_most: usize,
    labels: &mut Labels,
) -> Option<TurnSeen> {
    let row = view.get(key).filter(|row| row.kind == TABLE_TURN)?;
    let body: TurnBody = row.read_in_form().ok()?;
    let stated = stated(&body);
    // The Gate proves the writer's class, not the side of someone they quote.
    let side = if stated.is_none() && row.stamp.who == body.author {
        match core.row_writer_class(view, key) {
            Some(WriterClass::Human) => Some("A".to_string()),
            Some(WriterClass::Agent) => Some("B".to_string()),
            _ => None,
        }
    } else {
        None
    };
    let mut seen = TurnSeen {
        key: key.clone(),
        place: row.place,
        follows: body.follows.map(|turn| turn_key(body.conversation, turn)),
        side,
        level: body.level,
        named: 0,
        messages: Vec::new(),
    };
    if at_most == 0 {
        return Some(seen);
    }
    let own = Text {
        key: key.clone(),
        said: Said::Plain(body.text.clone()),
        level: body.level,
    };
    let texts: Vec<Text> = std::iter::once(own)
        .chain(messages(view, key).into_iter().flat_map(texts_of))
        .filter(|text| !matches!(&text.said, Said::Plain(plain) if plain.is_empty()))
        .collect();
    seen.named = texts.len();
    if texts.len() <= at_most {
        for text in texts {
            seen.level = seen.level.max(text.level);
            seen.messages.extend(text.read(view, core, labels));
        }
    }
    if let Some(stated) = stated {
        labels.turns.insert(to_hex(&key.key), stated);
    }
    Some(seen)
}

/// What the source states of the turn; `None` for a live turn, which keeps another form there.
fn stated(body: &TurnBody) -> Option<Stated> {
    let kept: Value = serde_json::from_slice(&body.kept).ok()?;
    let says = |field: &str| kept[field].as_str().map(str::to_owned);
    (kept["imported"] == true).then(|| Stated {
        imported: true,
        role: says("role"),
        speaker_id: says("speakerId"),
    })
}

struct Kept {
    key: RowKey,
    body: MessageBody,
    imported: Option<(Value, ImportedMessage)>,
}

/// The messages of the turn at `turn`, in their order. A source that corrected a message leaves the older revision's
/// row under the same place and the same id of its own: the newest one is read.
fn messages(view: &dyn View, turn: &RowKey) -> Vec<Kept> {
    let mut rows: Vec<_> = view
        .scan(&TABLE_MESSAGE, &turn.key)
        .into_iter()
        .filter_map(|(key, row)| Some((row.stamp.when, key, row.read_in_form().ok()?)))
        .collect();
    rows.sort_by(|(a_at, a_key, a), (b_at, b_key, b): &(_, _, MessageBody)| {
        (a.order, a_at, a_key).cmp(&(b.order, b_at, b_key))
    });
    let mut kept: Vec<Kept> = Vec::new();
    for (_, key, body) in rows {
        let next = Kept {
            key: RowKey::new(TABLE_MESSAGE, key),
            imported: imported(&body),
            body,
        };
        let native = |of: &Kept| of.imported.as_ref().map(|(says, _)| native(says));
        kept.retain(|older| {
            older.body.order != next.body.order
                || native(older).is_none()
                || native(older) != native(&next)
        });
        kept.push(next);
    }
    kept
}

fn imported(body: &MessageBody) -> Option<(Value, ImportedMessage)> {
    let kept: ImportedMessage = postcard::from_bytes(&body.kept).ok()?;
    let says: Value = serde_json::from_slice(&kept.message).ok()?;
    says["parts"].is_array().then_some((says, kept))
}

/// The id the source gave a message, on its branch.
fn native(message: &Value) -> String {
    json!([message["branch"], message["branchId"], message["messageId"]]).to_string()
}

/// One text of a turn, before it is read.
struct Text {
    key: RowKey,
    said: Said,
    level: u8,
}

enum Said {
    Plain(String),
    Part(Box<Part>),
}

struct Part {
    says: Value,
    label: PartLabel,
    /// The message's row, and the large values that went behind a binding there.
    message: RowKey,
    payloads: std::rc::Rc<Vec<Payload>>,
}

/// The texts of one message: its parts that carry words, or its own text when the keeper kept no parts of it.
fn texts_of(message: Kept) -> Vec<Text> {
    let level = message.body.level;
    let Some((says, kept)) = message.imported else {
        let said = Said::Plain(message.body.text);
        return vec![Text {
            key: message.key,
            said,
            level,
        }];
    };
    let payloads = std::rc::Rc::new(kept.payloads);
    let parts = says["parts"].as_array().cloned().unwrap_or_default();
    let read = parts.into_iter().zip(kept.pins);
    let worded = read.filter(|(part, _)| field_of(part).is_some());
    worded
        .map(|(says, pin)| {
            let label = PartLabel {
                kind: pin.kind,
                pin: Pin {
                    session: pin.session,
                    turn: to_hex(&pin.turn.key),
                    message: to_hex(&pin.message.key),
                    part: pin.part,
                    source: pin.source,
                },
                rows: vec![message.key.clone()],
            };
            Text {
                key: record_of(&pin.message, pin.part),
                level,
                said: Said::Part(Box::new(Part {
                    says,
                    label,
                    message: message.key.clone(),
                    payloads: payloads.clone(),
                })),
            }
        })
        .collect()
}

/// The field of a part that holds its words, by its kind; `None` for a part with none (an image, an unknown kind).
fn field_of(part: &Value) -> Option<&Value> {
    match part["kind"].as_str()? {
        "text" | "reasoning" => part.get("text"),
        "tool_call" => part.get("name").and(part.get("input")),
        "tool_result" => part.get("output"),
        _ => None,
    }
}

/// The key of the record the keeper indexes the part at `part` of `message` by: this part and no other, whatever
/// it says.
pub fn record_of(message: &RowKey, part: u64) -> RowKey {
    let data = postcard::to_allocvec(&(message, part)).expect("plain data");
    let origin = Id::of(Purpose::new("talk.import"), &[b"part", &data]);
    record_key(RecordId::of(&[
        PART.as_str().as_bytes(),
        &origin.to_stored(),
    ]))
}

impl Text {
    /// The text as the tagger reads it, its label in `labels`; `None` when it has no words.
    fn read(
        self,
        view: &dyn View,
        core: &dyn CoreCalls,
        labels: &mut Labels,
    ) -> Option<MessageSeen> {
        let text = match self.said {
            Said::Plain(text) => text,
            Said::Part(mut part) => {
                // The keeper's record holds the whole of the part's words, also of a value that went behind a
                // binding; where the record is not shown the message's own row says them.
                let record = view.get(&self.key).filter(|row| row.kind == PART);
                let text = match record.and_then(|row| row.read::<RecordBody>()) {
                    Some(record) => {
                        part.label.rows.push(self.key.clone());
                        record.text
                    }
                    None => part.words(view, core)?,
                };
                labels.parts.insert(to_hex(&self.key.key), part.label);
                text
            }
        };
        (!text.is_empty()).then_some(MessageSeen {
            key: self.key,
            text,
        })
    }
}

impl Part {
    /// The part's words as the keeper indexes them: a call's name goes before its input.
    fn words(&self, view: &dyn View, core: &dyn CoreCalls) -> Option<String> {
        let words = self.whole(field_of(&self.says)?, view, core)?;
        if self.label.kind == "tool_call" {
            return Some(format!(
                "{} {words}",
                self.whole(&self.says["name"], view, core)?
            ));
        }
        Some(words)
    }

    /// A value of the part: a text as it is, any other value as JSON, a bound one read back whole.
    fn whole(&self, value: &Value, view: &dyn View, core: &dyn CoreCalls) -> Option<String> {
        let bound = |payload: &&Payload| {
            *value == json!({"binding": payload.binding, "length": payload.length})
        };
        let Some(payload) = self.payloads.iter().find(bound) else {
            return Some(
                value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned),
            );
        };
        let whole = ByteRange {
            from: 0,
            len: payload.length,
        };
        let bytes = core.read_blob(view, &self.message, &payload.hash, whole);
        String::from_utf8(bytes.ok()?).ok()
    }
}
