//! Imported conversations. A snapshot is the source's ordered messages, not a
//! sequence of posts. Only the text parts contribute to what was said.
use crate::TalkBody;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::conversation::{
    ConversationId, MessageId, SessionId, TurnId, message_key, turn_key,
};
use core_pack_api::rows::memory::Source;
use core_pack_api::rows::store::{BlobHash, RowKey};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

// A caller mirrors these fields as Vec<u8> on postcard. A human-readable
// codec still sees objects and arrays, including unknown source metadata.
mod flexible {
    use serde::{Deserializer, Serialize, Serializer, de::DeserializeOwned};
    pub fn serialize<S: Serializer, T: Serialize>(v: &T, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            v.serialize(s)
        } else {
            let bytes = serde_json::to_vec(v).map_err(serde::ser::Error::custom)?;
            core_pack_api::rows::form::bytes::serialize(&bytes, s)
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>, T: DeserializeOwned>(
        d: D,
    ) -> Result<T, D::Error> {
        if d.is_human_readable() {
            T::deserialize(d)
        } else {
            let bytes = core_pack_api::rows::form::bytes::deserialize(d)?;
            serde_json::from_slice(&bytes).map_err(serde::de::Error::custom)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Parent {
    pub session: String,
    pub message_id: Option<String>,
    pub spawn_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomLink {
    pub room: Id,
    pub turn: Id,
}

/// The importer's sealed reference, never the match itself. Offsets are in
/// the original bytes. The importer masks the corresponding normalized fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SealedSpan {
    pub reference: Id,
    pub offset: u64,
    pub length: u64,
    /// JSON pointers into messages and metadata, with the exact byte spans.
    pub fields: Vec<(String, u64, u64)>,
}

/// One complete normalized snapshot. `source` names the scoped source (not
/// the path of a helper); `root` names the root thread for deeper helpers.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IngestSession {
    pub source: String,
    pub native_session: String,
    pub root: Option<String>,
    pub parent: Option<Parent>,
    pub thread: Option<Id>,
    #[serde(default)]
    pub links: Vec<RoomLink>,
    #[serde(with = "flexible")]
    pub messages: Vec<Value>,
    #[serde(with = "core_pack_api::rows::form::bytes")]
    pub raw: Vec<u8>,
    #[serde(default, with = "flexible")]
    pub metadata: Value,
    #[serde(default)]
    pub spans: Vec<SealedSpan>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Association {
    pub message_id: String,
    pub turn: Id,
    pub message: Id,
}
impl Association {
    pub fn keys(&self, conversation: ConversationId) -> (RowKey, RowKey) {
        let turn = TurnId(self.turn);
        (
            turn_key(conversation, turn),
            message_key(conversation, turn, MessageId(self.message)),
        )
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ingested {
    pub session: Id,
    pub added: u64,
    pub conversation: Id,
    pub associations: Vec<Association>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReadSessionArgs {
    pub session: Id,
    /// Returned by the previous page, or by a raw version to read its messages.
    pub after: Option<String>,
    pub binding: Option<Id>,
    pub offset: Option<u64>,
}
impl ReadSessionArgs {
    pub fn start(session: Id) -> Self {
        Self {
            session,
            after: None,
            binding: None,
            offset: None,
        }
    }
}

/// An inline page or `{bytes,next}`. Binary callers decode a single JSON byte vector.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SessionRead(#[serde(with = "flexible")] pub Value);

/// Only a nested call from Talk may commit these planned births. Each row
/// has its own stored form; every blob is staged by the committing act.
#[derive(Default, Serialize, Deserialize)]
pub(crate) struct KeepSession {
    pub rows: Vec<(RowKey, Vec<u8>)>,
    pub blobs: Vec<(RowKey, Vec<u8>)>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PayloadKind {
    #[default]
    Bytes,
    String,
    Json,
}

impl PayloadKind {
    /// Restores a split JSON field value from its stored payload bytes.
    pub fn into_value(self, bytes: Vec<u8>) -> Option<Value> {
        match self {
            Self::String => String::from_utf8(bytes).ok().map(Value::String),
            Self::Json => serde_json::from_slice(&bytes).ok(),
            Self::Bytes => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Payload {
    pub binding: Id,
    pub length: u64,
    pub hash: BlobHash,
    pub kind: PayloadKind,
}

/// Kept in the actual message so hearers and readers use identical pins.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PartPin {
    pub session: Id,
    pub turn: RowKey,
    pub message: RowKey,
    pub part: u64,
    pub kind: String,
    pub source: Source,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImportedMessage {
    #[serde(with = "flexible")]
    pub message: Value,
    pub pins: Vec<PartPin>,
    pub payloads: Vec<Payload>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImportedSession {
    pub source: String,
    pub native: String,
    pub parent: Option<Parent>,
    pub raw: Payload,
}

pub(crate) fn identify(tag: &str, parts: impl Serialize) -> Id {
    let data = postcard::to_allocvec(&parts).expect("positional identity");
    Id::of(Purpose::new("talk.import"), &[tag.as_bytes(), &data])
}

pub(crate) fn session_id(conversation: ConversationId, native: &str) -> SessionId {
    SessionId(identify("session", (conversation, native)))
}

pub(crate) fn parts(message: &Value) -> &[Value] {
    message["parts"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn readable(value: &Value) -> String {
    value
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| value.to_string())
}

pub(crate) fn searchable(part: &Value) -> Option<impl FnOnce() -> String + '_> {
    // Defer rendering: the keeper can walk the same selection to attach
    // pins without serializing a large tool result a second time.
    let kind = part["kind"].as_str()?;
    let data = match kind {
        "text" | "reasoning" if part["text"].is_string() => &part["text"],
        "tool_call" if part["name"].is_string() => part.get("input")?,
        "tool_result" => part.get("output")?,
        _ => return None,
    };
    Some(move || {
        if kind == "tool_call" {
            format!("{} {}", part["name"].as_str().unwrap(), readable(data))
        } else {
            readable(data)
        }
    })
}

fn together(a: &Value, b: &Value) -> bool {
    [
        "platformSource",
        "conversationId",
        "sessionId",
        "session",
        "nativeSession",
        "branch",
        "branchId",
        "role",
        "speakerId",
    ]
    .iter()
    .all(|&field| a[field] == b[field])
}

impl TalkBody {
    /// Build the plan on unabridged parts, before any binding replaces a value.
    pub fn session_turns(&self, messages: &[Value]) -> Vec<Value> {
        let mut turns = Vec::new();
        for group in messages.chunk_by(together) {
            let mut search = Vec::new();
            let mut ordered = Vec::new();
            for original in group {
                let mut message = original.clone();
                let mut spoken = Vec::new();
                for (ordinal, part) in parts(original).iter().enumerate() {
                    if part["kind"] == "text"
                        && let Some(text) = part["text"].as_str()
                    {
                        spoken.push(text);
                    }
                    if let Some(text) = searchable(part) {
                        search.push(json!({
                            "messageId":original["messageId"],
                            "part":ordinal,
                            "kind":part["kind"],
                            "text":text()
                        }));
                    }
                }
                if original["parts"].is_array() {
                    let speech = spoken.concat();
                    if original["content"] != spoken.join("\n") {
                        message["content"] = Value::String(speech);
                    }
                }
                ordered.push(message);
            }
            turns.push(json!({"messages":ordered,"search":search}));
        }
        turns
    }
}
