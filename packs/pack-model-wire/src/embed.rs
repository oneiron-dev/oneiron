// PORTED FROM crates/oneiron-llm/src/openai_compat/media/embed_shape.rs @ fc850abbb26
//! The embeddings codec. PORT of `crates/oneiron-llm/src/openai_compat/media/` (`embed_shape.rs` 246, `prepare.rs`
//! 151) and of `indexed_vectors` of `openai_compat/media.rs`: the OpenAI and the Cohere shapes of an embedding
//! request and its answer (FIX 866). The signature's two shapes stand for the old four: `OpenAi` is the old
//! `VllmChat` (each media part as its own chat-form document); Infinity's `modality` and Jina's object inputs are
//! not carried. A call's documents are all checked before its one request is built. A call of several media parts
//! was several requests (one for each part); the signature builds one, so such a call is refused (`unsupported`).

use crate::chat::fail;
use crate::forms::{FailureClass, ImageContent, InputUsage, Part, SlotRequest, Usage, WireRequest, WireResult};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Old `OPENAI_EMBEDDINGS_PATH` and `COHERE_EMBED_PATH`, after the route's base path.
pub const OPENAI_PATH: &str = "/embeddings";
pub const COHERE_PATH: &str = "/embed";
/// The `input_type` a Cohere text goes as when the call names none (old `COHERE_DOCUMENT`).
const COHERE_DOCUMENT: &str = "search_document";

/// Old `embed_shape.rs` `EmbedShape`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmbedShape {
    OpenAi,
    Cohere,
}

/// The request's parts, in every message, in order.
fn parts(request: &SlotRequest) -> impl Iterator<Item = &Part> {
    request.messages.iter().flat_map(|message| &message.parts)
}

/// Old `embeddable` and `part_input`: text as itself, an image or audio clip with bytes as a data URL; nothing else.
fn part_input(part: &Part) -> WireResult<Value> {
    match part {
        Part::Text { text, .. } => Ok(json!(text)),
        Part::Image { media_type, image: ImageContent::Base64 { data } } | Part::Audio { media_type, data } if !data.is_empty() => Ok(json!(format!("data:{media_type};base64,{data}"))),
        _ => Err(fail(FailureClass::InvalidRequest, "embed part")),
    }
}

/// Old `embed_content`: one chat-form document's part.
fn embed_content(part: &Part) -> WireResult<Value> {
    part_input(part)?;
    Ok(match part {
        Part::Image { .. } => json!({ "type": "image_url", "image_url": { "url": part_input(part)? } }),
        Part::Audio { media_type, data } => json!({ "type": "input_audio", "input_audio": { "data": data, "format": audio_extension(media_type) } }),
        Part::Text { text, .. } => json!({ "type": "text", "text": text }),
        _ => return Err(fail(FailureClass::InvalidRequest, "embed part")),
    })
}

/// Old `with_params`: the fixed fields, then each of the caller's params; one that names a fixed field, or an empty
/// key, is refused.
fn with_params(fixed: Vec<(&str, Value)>, request: &SlotRequest) -> WireResult<BTreeMap<String, Value>> {
    let mut body: BTreeMap<String, Value> = fixed.into_iter().map(|(key, value)| (key.to_owned(), value)).collect();
    for (key, text) in &request.params {
        if body.contains_key(key) || key.is_empty() {
            return Err(fail(FailureClass::InvalidRequest, "embed param"));
        }
        body.insert(key.clone(), serde_json::from_str(text).map_err(|_| fail(FailureClass::InvalidRequest, "embed param"))?);
    }
    Ok(body)
}

impl EmbedShape {
    /// Old `prepare_embed` with `EmbedDocument::check` and `documents`: one request for every text part, in order.
    pub fn build_request(self, request: &SlotRequest) -> WireResult<WireRequest> {
        let all: Vec<&Part> = parts(request).collect();
        if all.is_empty() {
            return Err(fail(FailureClass::InvalidRequest, "embed parts"));
        }
        let texts = only_text(request);
        // Old `check`: a param that names a fixed field, or audio to Cohere, is refused before anything is built.
        let fixed: &[&str] = match (self, texts) {
            (Self::Cohere, _) => &["texts", "images", "input_type", "embedding_types"],
            (Self::OpenAi, false) => &["messages"],
            (Self::OpenAi, true) => &["input"],
        };
        let audio = all.iter().any(|part| matches!(part, Part::Audio { .. }));
        if fixed.iter().any(|field| request.params.contains_key(*field)) || (audio && self == Self::Cohere) {
            return Err(fail(FailureClass::InvalidRequest, "embed fields"));
        }
        for part in &all {
            part_input(part)?;
        }
        let model = json!(request.model);
        let (field, input, kind) = if texts {
            let words: Vec<&str> = all.iter().filter_map(|part| if let Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect();
            match self {
                Self::Cohere => ("texts", json!(words), json!(COHERE_DOCUMENT)),
                Self::OpenAi => ("input", json!(words), Value::Null),
            }
        } else {
            let [part] = all.as_slice() else { return Err(fail(FailureClass::Unsupported, "embed: one request for each media part")) };
            match (self, part) {
                (Self::Cohere, Part::Text { text, .. }) => ("texts", json!([text]), json!(COHERE_DOCUMENT)),
                (Self::Cohere, _) => ("images", json!([part_input(part)?]), json!("image")),
                (Self::OpenAi, _) => ("messages", json!([{ "role": "user", "content": [embed_content(part)?] }]), Value::Null),
            }
        };
        let mut body = with_params(vec![("model", model), (field, input)], request)?;
        let path = match self {
            Self::Cohere => {
                body.entry("embedding_types".into()).or_insert_with(|| json!(["float"]));
                body.entry("input_type".into()).or_insert(kind);
                COHERE_PATH
            }
            Self::OpenAi => {
                body.entry("encoding_format".into()).or_insert_with(|| json!("float"));
                OPENAI_PATH
            }
        };
        let body = Value::Object(body.into_iter().collect());
        Ok(WireRequest { method: "POST".into(), path: path.into(), query: Vec::new(), headers: vec![("content-type".into(), "application/json".into())], body: serde_json::to_vec(&body).expect("JSON values encode") })
    }
    /// Old `vectors`: `count` vectors in order, as `Part::Vector`s, or none when the answer does not hold them all
    /// (a row count apart from `count`, an index twice or past the end, an empty or unreadable vector).
    pub fn vectors(self, reply: &Value, count: usize) -> WireResult<Vec<Part>> {
        let read = |row: &Value| -> Option<Vec<f32>> {
            let vector = row.as_array()?.iter().map(|value| value.as_f64().map(|value| value as f32)).collect::<Option<Vec<f32>>>()?;
            (!vector.is_empty()).then_some(vector)
        };
        let vectors: Option<Vec<Vec<f32>>> = match self {
            Self::Cohere => reply.get("embeddings").and_then(|embeddings| embeddings.get("float")).and_then(Value::as_array).filter(|rows| rows.len() == count).and_then(|rows| rows.iter().map(read).collect()),
            Self::OpenAi => (|| {
                let rows = reply.get("data")?.as_array()?;
                if rows.len() != count {
                    return None;
                }
                let mut vectors = vec![None; count];
                for row in rows {
                    let index = usize::try_from(row.get("index")?.as_u64()?).ok()?;
                    let vector = read(row.get("embedding")?)?;
                    if vectors.get(index)?.is_some() {
                        return None;
                    }
                    vectors[index] = Some(vector);
                }
                vectors.into_iter().collect()
            })(),
        };
        vectors.map(|vectors| vectors.into_iter().map(|values| Part::Vector { values }).collect()).ok_or_else(|| fail(FailureClass::Empty, "vectors"))
    }
    /// Old `take_usage` and `tokens`: OpenAI's `usage` (`prompt_tokens`, else `total_tokens`), or Cohere's
    /// `meta.billed_units.input_tokens`, as input; none when the reply reports none.
    pub fn usage(self, reply: &Value) -> Option<Usage> {
        let counted = match self {
            Self::Cohere => reply.get("meta")?.get("billed_units")?.get("input_tokens"),
            Self::OpenAi => {
                let usage = reply.get("usage")?;
                usage.get("prompt_tokens").or_else(|| usage.get("total_tokens"))
            }
        };
        let total = counted.and_then(Value::as_u64).unwrap_or(0);
        Some(Usage { input: InputUsage { total, ..InputUsage::default() }, ..Usage::default() })
    }
}

/// Old `prepare.rs` `only_text`: no part but text.
pub fn only_text(request: &SlotRequest) -> bool {
    parts(request).all(|part| matches!(part, Part::Text { .. }))
}

/// Old `prepare.rs` `form_fields`: a string as itself, any other value as its JSON text.
pub fn form_fields(fields: &std::collections::BTreeMap<String, Value>) -> std::collections::BTreeMap<String, String> {
    fields.iter().map(|(key, value)| (key.clone(), value.as_str().map_or_else(|| value.to_string(), str::to_owned))).collect()
}

/// Old `prepare.rs` `audio_extension`.
pub fn audio_extension(media_type: &str) -> &'static str {
    match media_type {
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/mp4" | "audio/m4a" | "audio/x-m4a" => "m4a",
        "audio/webm" => "webm",
        "audio/ogg" | "audio/opus" => "ogg",
        "audio/flac" => "flac",
        _ => "wav",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{CallKind, Message, Role, Route};

    fn request(parts: Vec<Part>) -> SlotRequest {
        SlotRequest { kind: CallKind::Embed, model: "embed-stand-in".into(), route: Route { provider: "stand-in".into(), codec: "openai.embed".into(), host: None, base_path: "/v1".into(), login: None }, messages: vec![Message { role: Role::User, parts }], tools: Vec::new(), params: BTreeMap::new(), provider_options: BTreeMap::new(), schema: None, deadline: None }
    }

    fn text(words: &str) -> Part {
        Part::Text { text: words.into(), signature: None }
    }

    /// FIX 866: texts go as one batch (`input`, or Cohere's `texts` as documents with float vectors); a param that
    /// names a fixed field is refused; audio to Cohere is refused; several media parts are one request each.
    #[test]
    fn fix_866_each_shape_sends_its_own_fields() {
        let body = |shape: EmbedShape, request: &SlotRequest| -> Value { serde_json::from_slice(&shape.build_request(request).expect("builds").body).expect("JSON") };
        let mut texts = request(vec![text("one"), text("two")]);
        assert_eq!(body(EmbedShape::OpenAi, &texts), json!({ "model": "embed-stand-in", "input": ["one", "two"], "encoding_format": "float" }));
        assert_eq!(body(EmbedShape::Cohere, &texts), json!({ "model": "embed-stand-in", "texts": ["one", "two"], "input_type": "search_document", "embedding_types": ["float"] }));
        texts.params.insert("input".into(), "[]".into());
        assert!(EmbedShape::OpenAi.build_request(&texts).is_err());
        let audio = request(vec![Part::Audio { media_type: "audio/mpeg".into(), data: "AAAA".into() }]);
        assert!(EmbedShape::Cohere.build_request(&audio).is_err());
        assert_eq!(body(EmbedShape::OpenAi, &audio)["messages"][0]["content"][0]["input_audio"]["format"], json!("mp3"));
        let image = Part::Image { media_type: "image/png".into(), image: ImageContent::Base64 { data: "AAAA".into() } };
        assert_eq!(EmbedShape::OpenAi.build_request(&request(vec![image.clone(), image])).unwrap_err().class, FailureClass::Unsupported);
        assert!(EmbedShape::OpenAi.build_request(&request(vec![Part::Image { media_type: "image/png".into(), image: ImageContent::Url { url: "https://example.com/a.png".into() } }])).is_err());
    }

    /// The vectors come in request order by index; a count apart, an index twice or an empty vector is no answer.
    #[test]
    fn the_vectors_are_whole_and_in_order_or_none() {
        let reply = json!({ "data": [{ "index": 1, "embedding": [2.0] }, { "index": 0, "embedding": [1.0] }], "usage": { "total_tokens": 4 } });
        assert_eq!(EmbedShape::OpenAi.vectors(&reply, 2).expect("whole"), vec![Part::Vector { values: vec![1.0] }, Part::Vector { values: vec![2.0] }]);
        assert_eq!(EmbedShape::OpenAi.usage(&reply).expect("usage").input.total, 4);
        assert!(EmbedShape::OpenAi.vectors(&reply, 3).is_err());
        assert!(EmbedShape::OpenAi.vectors(&json!({ "data": [{ "index": 0, "embedding": [1.0] }, { "index": 0, "embedding": [2.0] }] }), 2).is_err());
        assert!(EmbedShape::Cohere.vectors(&json!({ "embeddings": { "float": [[]] } }), 1).is_err());
        assert!(EmbedShape::Cohere.usage(&json!({})).is_none());
    }
}
