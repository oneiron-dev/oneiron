// PORTED FROM crates/oneiron-server/src/models/native_exl3/wire.rs @ fc850abbb26
//! Codec v1 of the native EXL3 channel: each frame is a u64 big-endian payload length, then that many bytes of UTF-8
//! JSON, the envelope `{v, op, request_id, epoch?, body}`. Request ids are u64; the epoch is the worker's 32-hex
//! incarnation. Codec v1.1 adds the session ops inside the same envelope, v1.2 `session.export` and `session.import`
//! (a region's description names its encoding: `chat_json` or `snapshot_v1`), v1.3 the scheduling fields at the top
//! level of a `generate` body, never in its `params`.
//!
//! Kept: the frame layout, the envelope, the split of a chat request, the region description, the refusal codes and
//! the status an error stands for. Not kept: the socket and the descriptors that carry a region (the channel is
//! inside the organ, the spine's), and the reading of the clock for a deadline (the caller hands the scheduling
//! fields already made, from its moment).

use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value as JsonValue, json};

/// The codec both sides speak.
pub const SCHEMA_VERSION: u64 = 1;
/// The error code of a call's `final` whose job the worker could not release: it keeps the call's pages, place and
/// reservation charged.
pub const RELEASE_FAILED: &str = "release_failed";
/// A frame's length prefix.
pub const HEADER_BYTES: usize = 8;
/// The input encoding of a conversation: `{messages, tools?}` as UTF-8 JSON, which the worker renders itself.
pub const CHAT_JSON: &str = "chat_json";
/// A continuation's input: just the text, without a chat template.
pub const TEXT_JSON: &str = "text_json";
/// The encoding of a sealed snapshot region (codec v1.2).
pub const SNAPSHOT_V1: &str = "snapshot_v1";
/// Ceiling on one frame's payload. The old reader took any length the worker wrote; a frame carries an envelope
/// (regions ride beside it), so this is far above any frame and only keeps the process alive.
pub const FRAME_PAYLOAD_AT_MOST: u64 = 64 * 1024 * 1024;

/// The request fields that ride in the input region, not in `params`.
const CONVERSATION_FIELDS: [&str; 2] = ["messages", "tools"];
/// The HTTP route's own fields, which a native call carries in its frame instead (`stream`) or not at all.
const ROUTE_FIELDS: [&str; 2] = ["stream", "stream_options"];

/// One frame this side sends.
#[derive(Serialize)]
pub struct OutgoingFrame<'a> {
    pub v: u64,
    pub op: &'a str,
    pub request_id: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub epoch: Option<&'a str>,
    pub body: JsonValue,
}

/// One frame the worker sent.
#[derive(Debug, Deserialize, PartialEq)]
pub struct IncomingFrame {
    pub v: u64,
    pub op: String,
    pub request_id: u64,
    /// The incarnation that sent it: every frame the worker sends names it.
    #[serde(default)]
    pub epoch: Option<String>,
    #[serde(default)]
    pub body: JsonValue,
    #[serde(default)]
    pub seq: Option<u64>,
}

/// Why bytes from the worker are not a frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameRefusal {
    /// The length prefix is over [`FRAME_PAYLOAD_AT_MOST`].
    TooLong { length: u64 },
    /// The payload is not an envelope of this codec ("a frame this side cannot read").
    NotThisCodec,
}

/// `frame` as its bytes on the wire: the length prefix, then the JSON.
pub fn encode_frame(frame: &OutgoingFrame<'_>) -> serde_json::Result<Vec<u8>> {
    let payload = serde_json::to_vec(frame)?;
    let length = u64::try_from(payload.len()).unwrap_or(u64::MAX);
    let mut bytes = Vec::with_capacity(HEADER_BYTES + payload.len());
    bytes.extend_from_slice(&length.to_be_bytes());
    bytes.extend_from_slice(&payload);
    Ok(bytes)
}

/// A payload as a frame of this codec; `None` for anything else (another version, not the envelope).
pub fn decode_payload(payload: &[u8]) -> Option<IncomingFrame> {
    serde_json::from_slice::<IncomingFrame>(payload).ok().filter(|frame| frame.v == SCHEMA_VERSION)
}

/// The first whole frame at the start of `bytes` and how many bytes it took; `Ok(None)` while the prefix or the
/// payload is still short. The length is checked against its ceiling as soon as the prefix is whole.
pub fn read_frame(bytes: &[u8]) -> Result<Option<(IncomingFrame, usize)>, FrameRefusal> {
    let Some(prefix) = bytes.get(..HEADER_BYTES) else { return Ok(None) };
    let mut header = [0_u8; HEADER_BYTES];
    header.copy_from_slice(prefix);
    let length = u64::from_be_bytes(header);
    if length > FRAME_PAYLOAD_AT_MOST {
        return Err(FrameRefusal::TooLong { length });
    }
    // Bounded by the ceiling above, so it fits a usize on every target this builds for.
    let end = HEADER_BYTES + length as usize;
    let Some(payload) = bytes.get(HEADER_BYTES..end) else { return Ok(None) };
    let frame = decode_payload(payload).ok_or(FrameRefusal::NotThisCodec)?;
    Ok(Some((frame, end)))
}

/// A chat request body split for the native call: the conversation the input region carries (`messages`, and
/// `tools` when the call names them), and every other field as the HTTP route takes it, less the route's own.
pub fn split_chat_request(body: &JsonValue) -> (JsonValue, JsonValue) {
    let mut conversation = Map::new();
    let mut params = Map::new();
    if let Some(fields) = body.as_object() {
        for (key, value) in fields {
            if CONVERSATION_FIELDS.contains(&key.as_str()) {
                conversation.insert(key.clone(), value.clone());
            } else if !ROUTE_FIELDS.contains(&key.as_str()) {
                params.insert(key.clone(), value.clone());
            }
        }
    }
    (JsonValue::Object(conversation), JsonValue::Object(params))
}

/// The `generate` body: the input region's description, the call's fields, and the scheduling fields (codec v1.3,
/// made by the caller from its moment: the deadline as the microseconds left then) at the top level.
pub fn generate_body(
    buffer_id: u64,
    length: u64,
    params: JsonValue,
    stream: bool,
    schedule_fields: Option<Map<String, JsonValue>>,
) -> JsonValue {
    let mut body = json!({
        "input": chat_input_region(buffer_id, length),
        "params": params,
        "stream": stream,
    });
    if let (Some(schedule), Some(fields)) = (schedule_fields, body.as_object_mut()) {
        fields.extend(schedule);
    }
    body
}

#[derive(Serialize)]
struct TextInput {
    text: String,
}

// Read the original object: deserializing into a JSON value first would lose repeated keys.
struct TextRequest<'a> {
    wire_model: &'a str,
}

impl<'de> Visitor<'de> for TextRequest<'_> {
    type Value = (TextInput, Map<String, JsonValue>);

    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("one text request object")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut fields = Map::new();
        while let Some((key, value)) = map.next_entry::<String, JsonValue>()? {
            let valid = match key.as_str() {
                "text" => value.as_str().is_some_and(|text| !text.contains('▁')),
                "model" => value.as_str() == Some(self.wire_model),
                "temperature" => value.as_f64().is_some_and(|t| t.is_finite() && t >= 0.0),
                "top_k" => value.as_u64().is_some_and(|k| u32::try_from(k).is_ok()),
                "top_p" => value.as_f64().is_some_and(|p| p > 0.0 && p <= 1.0),
                "max_tokens" => value.as_u64().is_some_and(|n| n >= 1),
                "seed" => value.is_u64(),
                "return_token_ids" => value.is_boolean(),
                "min_p" => value.as_f64() == Some(0.0),
                _ => false,
            };
            if !valid || fields.insert(key, value).is_some() {
                return Err(A::Error::custom("invalid or repeated text request field"));
            }
        }
        let Some(JsonValue::String(text)) = fields.remove("text") else {
            return Err(A::Error::missing_field("text"));
        };
        // A zero min_p disables this filter; it is not a wire parameter.
        fields.remove("min_p");
        Ok((TextInput { text }, fields))
    }
}

/// Split a flat text request into the exact input bytes and a non-streaming `generate` body.
pub fn text_generate(
    request: &[u8],
    wire_model: &str,
    buffer_id: u64,
    schedule_fields: Option<Map<String, JsonValue>>,
) -> Option<(Vec<u8>, JsonValue)> {
    let mut decoder = serde_json::Deserializer::from_slice(request);
    let (input, params) = decoder.deserialize_map(TextRequest { wire_model }).ok()?;
    decoder.end().ok()?;
    let bytes = serde_json::to_vec(&input).ok()?;
    let mut body = schedule_fields.unwrap_or_default();
    if body.contains_key("n") {
        return None;
    }
    body.insert("input".into(), text_input_region(buffer_id, bytes.len() as u64));
    body.insert("params".into(), JsonValue::Object(params));
    body.insert("stream".into(), JsonValue::Bool(false));
    Some((bytes, JsonValue::Object(body)))
}

/// An input region's description: one `chat_json` region, the first descriptor of its frame, whole.
pub fn chat_input_region(buffer_id: u64, length: u64) -> JsonValue {
    region(buffer_id, length, CHAT_JSON)
}

/// The whole first descriptor holds one `text_json` region.
pub fn text_input_region(buffer_id: u64, length: u64) -> JsonValue {
    region(buffer_id, length, TEXT_JSON)
}

/// A region's description: one region in `encoding`, the first descriptor of its frame, whole. `buffer_id` names it
/// on its connection.
pub fn region(buffer_id: u64, length: u64, encoding: &str) -> JsonValue {
    json!({ "buffer_id": buffer_id, "fd_index": 0, "offset": 0, "length": length, "encoding": encoding })
}

/// A `refused` body's code.
pub fn refusal_code(body: &JsonValue) -> &str {
    body.get("code").and_then(JsonValue::as_str).unwrap_or("")
}

/// Whether a refusal says the request itself is wrong, which no retry mends; any other refusal (another
/// incarnation, a drain) is the worker's state, and the call ran nowhere.
pub fn refusal_is_request(code: &str) -> bool {
    matches!(code, "invalid_request" | "invalid_input" | "unsupported_encoding")
}

/// The HTTP status a worker's error stands for: 400 for a request the worker refused as invalid, 500 otherwise.
pub fn error_status(error: &JsonValue) -> u16 {
    if error.get("type").and_then(JsonValue::as_str) == Some("invalid_request_error") { 400 } else { 500 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn worker_frame(payload: &JsonValue) -> Vec<u8> {
        let payload = serde_json::to_vec(payload).unwrap();
        let mut bytes = (payload.len() as u64).to_be_bytes().to_vec();
        bytes.extend_from_slice(&payload);
        bytes
    }

    #[test]
    fn a_frame_is_a_big_endian_length_then_the_json_envelope() {
        let frame = OutgoingFrame { v: SCHEMA_VERSION, op: "hello", request_id: 7, epoch: None, body: json!({}) };
        let bytes = encode_frame(&frame).unwrap();
        let length = u64::from_be_bytes(bytes[..8].try_into().unwrap()) as usize;
        assert_eq!(length, bytes.len() - HEADER_BYTES);
        let envelope: JsonValue = serde_json::from_slice(&bytes[8..]).unwrap();
        assert_eq!(envelope, json!({"v": 1, "op": "hello", "request_id": 7, "body": {}}));
    }

    #[test]
    fn a_frame_of_another_version_is_not_read() {
        assert_eq!(decode_payload(br#"{"v":2,"op":"final","request_id":1}"#), None);
        let read = decode_payload(br#"{"v":1,"op":"final","request_id":1,"epoch":"ab"}"#).unwrap();
        assert_eq!((read.op.as_str(), read.epoch.as_deref()), ("final", Some("ab")));
    }

    #[test]
    fn a_short_frame_waits_and_a_long_prefix_is_refused_before_its_payload() {
        let bytes = worker_frame(&json!({"v": 1, "op": "token", "request_id": 3, "body": {"t": "x"}}));
        assert_eq!(read_frame(&bytes[..5]), Ok(None));
        assert_eq!(read_frame(&bytes[..bytes.len() - 1]), Ok(None));
        let (frame, used) = read_frame(&bytes).unwrap().unwrap();
        assert_eq!((frame.request_id, used), (3, bytes.len()));
        let huge = (FRAME_PAYLOAD_AT_MOST + 1).to_be_bytes();
        assert_eq!(read_frame(&huge), Err(FrameRefusal::TooLong { length: FRAME_PAYLOAD_AT_MOST + 1 }));
        let junk = worker_frame(&json!(["not", "an", "envelope"]));
        assert_eq!(read_frame(&junk), Err(FrameRefusal::NotThisCodec));
    }

    #[test]
    fn a_chat_request_splits_into_the_conversation_and_params_less_the_route_fields() {
        let (conversation, params) = split_chat_request(&json!({
            "messages": [{"role": "user", "content": "hi"}], "tools": [], "stream": true,
            "stream_options": {}, "temperature": 0.2
        }));
        assert_eq!(conversation, json!({"messages": [{"role": "user", "content": "hi"}], "tools": []}));
        assert_eq!(params, json!({"temperature": 0.2}));
    }

    #[test]
    fn codec_1_3_puts_scheduling_at_the_top_level_never_in_params() {
        let mut schedule = Map::new();
        schedule.insert("work_class".into(), json!("live"));
        let body = generate_body(4, 10, json!({"temperature": 0.2}), true, Some(schedule));
        assert_eq!(body["work_class"], json!("live"));
        assert_eq!(body["params"], json!({"temperature": 0.2}));
        assert_eq!(body["input"]["encoding"], json!(CHAT_JSON));
        assert!(generate_body(4, 10, json!({}), false, None).get("work_class").is_none());
    }

    #[test]
    fn only_a_wrong_request_is_a_refusal_no_retry_mends() {
        for code in ["invalid_request", "invalid_input", "unsupported_encoding"] {
            assert!(refusal_is_request(code));
        }
        assert!(!refusal_is_request("draining"));
        assert_eq!(refusal_code(&json!({"code": "draining"})), "draining");
        assert_eq!(error_status(&json!({"type": "invalid_request_error"})), 400);
        assert_eq!(error_status(&json!({"type": "server_error"})), 500);
    }

    proptest! {
        #[test]
        fn any_bytes_read_as_a_frame_or_a_refusal_and_never_more_than_given(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
            if let Ok(Some((_, used))) = read_frame(&bytes) {
                prop_assert!(used <= bytes.len());
            }
        }
    }
}
