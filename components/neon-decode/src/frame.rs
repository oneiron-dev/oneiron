//! Envelope layout follows exl3_frame.rs. The optional event sequence is last,
//! as in exl3_ipc.py. A host request has no sequence number.
use crate::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

pub const SCHEMA_VERSION: u64 = 1;
pub const HEADER_BYTES: usize = 8;
pub const FRAME_PAYLOAD_AT_MOST: usize = 64 * 1024 * 1024;
pub const CHAT_JSON: &str = "chat_json";
pub const TEXT_JSON: &str = "text_json";
pub const EVAL_JSON: &str = "eval_json";
pub const LOGITS_F32: &str = "logits_f32";
pub const SNAPSHOT_V1: &str = "snapshot_v1";
pub const RELEASE_FAILED: &str = "release_failed";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Frame {
    pub v: u64,
    pub op: String,
    pub request_id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub epoch: Option<String>,
    #[serde(default)]
    pub body: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
}

impl Frame {
    pub fn new(op: &str, request_id: u64, body: Value) -> Self {
        Self { v: SCHEMA_VERSION, op: op.into(), request_id, epoch: None, body, seq: None }
    }
    pub fn at(mut self, epoch: &str) -> Self {
        self.epoch = Some(epoch.into());
        self
    }
}

pub fn encode(frame: &Frame) -> Result<Vec<u8>> {
    if frame.v != SCHEMA_VERSION { return Err("unsupported_version".into()); }
    let mut bytes = vec![0; HEADER_BYTES];
    serde_json::to_writer(&mut bytes, frame).map_err(|e| e.to_string())?;
    let n = bytes.len() - HEADER_BYTES;
    if n > FRAME_PAYLOAD_AT_MOST { return Err("frame too large".into()); }
    bytes[..HEADER_BYTES].copy_from_slice(&(n as u64).to_be_bytes());
    Ok(bytes)
}

pub fn decode_payload(bytes: &[u8]) -> Result<Frame> {
    if bytes.len() > FRAME_PAYLOAD_AT_MOST { return Err("frame too large".into()); }
    let f: Frame = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if f.v != SCHEMA_VERSION { return Err("unsupported_version".into()); }
    Ok(f)
}

pub fn read_frame(bytes: &[u8]) -> Result<Option<(Frame, usize)>> {
    let Some(header) = bytes.get(..HEADER_BYTES) else { return Ok(None) };
    let n = u64::from_be_bytes(header.try_into().unwrap());
    if n > FRAME_PAYLOAD_AT_MOST as u64 { return Err("frame too large".into()); }
    let end = HEADER_BYTES + n as usize;
    let Some(body) = bytes.get(HEADER_BYTES..end) else { return Ok(None) };
    Ok(Some((decode_payload(body)?, end)))
}

pub fn split_chat_request(body: &Value) -> (Value, Value) {
    let (mut chat, mut params) = (Map::new(), Map::new());
    if let Some(obj) = body.as_object() {
        for (key, value) in obj {
            match key.as_str() {
                "stream" | "stream_options" => continue,
                "messages" | "tools" => chat.insert(key.clone(), value.clone()),
                _ => params.insert(key.clone(), value.clone()),
            };
        }
    }
    (Value::Object(chat), Value::Object(params))
}

pub fn region(id: u64, length: u64, encoding: &str) -> Value {
    json!({"buffer_id":id,"fd_index":0,"offset":0,"length":length,"encoding":encoding})
}

pub fn generate_body(id: u64, len: u64, params: Value, stream: bool,
                     schedule: Option<Map<String, Value>>) -> Value {
    let mut body = json!({"input":region(id,len,CHAT_JSON),"params":params,"stream":stream});
    if let Some(s) = schedule { body.as_object_mut().unwrap().extend(s); }
    body
}

pub fn region_len_any(desc: &Value, encoding: &str) -> Result<usize> {
    if desc["buffer_id"].as_u64().is_none() || desc["fd_index"].as_u64() != Some(0)
        || desc["offset"].as_u64() != Some(0) { return Err("invalid_input".into()); }
    if desc["encoding"] != encoding { return Err("unsupported_encoding".into()); }
    desc["length"].as_u64().and_then(|n| usize::try_from(n).ok())
        .ok_or_else(|| "invalid_input".into())
}

pub fn region_len(desc: &Value, encoding: &str) -> Result<usize> {
    let n = region_len_any(desc, encoding)?;
    if n == 0 { return Err("invalid_input".into()); }
    Ok(n)
}

pub fn refusal_code(body: &Value) -> &str { body["code"].as_str().unwrap_or("") }

pub fn error_status(error: &Value) -> u16 {
    if error["type"] == "invalid_request_error" { 400 } else { 500 }
}

pub fn refusal_is_request(code: &str) -> bool {
    matches!(code, "invalid_request" | "invalid_input" | "unsupported_encoding")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_bytes_and_fragmentation() {
        let f = Frame::new("hello", 7, json!({}));
        let bytes = encode(&f).unwrap();
        let raw = br#"{"v":1,"op":"hello","request_id":7,"body":{}}"#;
        assert_eq!(&bytes[8..], raw);
        assert_eq!(&bytes[..8], &(raw.len() as u64).to_be_bytes());
        for end in 0..bytes.len() { assert!(read_frame(&bytes[..end]).unwrap().is_none()); }
        let pair = [bytes.as_slice(), bytes.as_slice()].concat();
        assert_eq!(read_frame(&pair).unwrap(), Some((f, bytes.len())));
        assert!(read_frame(&((FRAME_PAYLOAD_AT_MOST as u64)+1).to_be_bytes()).is_err());
        assert!(decode_payload(br#"{"v":2,"op":"hello","request_id":7}"#).is_err());
        assert!(decode_payload(br#"{"v":1,"op":"hello","request_id":"7"}"#).is_err());
        assert!(decode_payload(&[0xff]).is_err());
    }
    #[test]
    fn house_encoder_golden() {
        let gold = include_bytes!("../tests/fixtures/generate.frame");
        let body = generate_body(7,52,json!({"return_token_ids":true}),false,None);
        let expected = Frame::new("generate",u64::MAX,body).at(&"ab".repeat(16));
        assert_eq!(encode(&expected).unwrap().as_slice(),gold);
        assert_eq!(read_frame(gold).unwrap(),Some((expected,gold.len())));
    }
    #[test]
    fn split_and_region() {
        let (chat, params) = split_chat_request(&json!({"messages":[],"tools":[],"n":1,"stream":true}));
        assert_eq!(chat, json!({"messages":[],"tools":[]}));
        let b = generate_body(1, 10, params, true, Some(Map::from_iter([("priority".into(),json!(1))])));
        assert_eq!(b["params"], json!({"n":1}));
        assert_eq!(b["priority"], 1);
        assert_eq!(region_len(&b["input"], CHAT_JSON).unwrap(), 10);
        assert!(region_len(&b["input"], SNAPSHOT_V1).is_err());
    }
}
