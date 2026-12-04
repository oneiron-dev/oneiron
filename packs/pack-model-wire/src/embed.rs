// PORTED FROM crates/oneiron-llm/src/openai_compat/media/embed_shape.rs @ fc850abbb26
//! The embeddings codec. PORT of `crates/oneiron-llm/src/openai_compat/media/` (`embed_shape.rs` 246, `prepare.rs`
//! 151) and of `indexed_vectors` of `openai_compat/media.rs`: the OpenAI and the Cohere shapes of an embedding
//! request and its answer (FIX 866), with the old four shapes: `OpenAi` is the old `VllmChat` (each media part as
//! its own chat-form document), `Infinity` names each part's `modality`, `Jina` takes every part in one list of
//! objects. A call's documents are all built, and so checked whole, before the first is sent.

use crate::wire_common::fail;
use crate::forms::{FailureClass, ImageContent, Part, SlotRequest, WireRequest, WireResult};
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
    /// Each part as its own `input`, its kind named by `modality` (`text`, `image`, `audio`), media as a data URL.
    Infinity,
    /// Every part in one `input` list of objects, `{text}` or `{image}` as bare base64. Jina takes no audio.
    Jina,
}

/// Old `modality`: the kind Infinity is told a part is.
fn modality(part: &Part) -> &'static str {
    match part {
        Part::Image { .. } => "image",
        Part::Audio { .. } => "audio",
        _ => "text",
    }
}

/// Old `jina_input`: a part as one of Jina's object inputs.
fn jina_input(part: &Part) -> WireResult<Value> {
    match part {
        Part::Text { text, .. } => Ok(json!({ "text": text })),
        Part::Image { image: ImageContent::Base64 { data }, .. } if !data.is_empty() => Ok(json!({ "image": data })),
        _ => Err(fail(FailureClass::InvalidRequest, "embed part")),
    }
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
pub(crate) fn with_params(fixed: Vec<(&str, Value)>, request: &SlotRequest) -> WireResult<BTreeMap<String, Value>> {
    let mut body: BTreeMap<String, Value> = fixed.into_iter().map(|(key, value)| (key.to_owned(), value)).collect();
    for (key, text) in &request.params {
        if body.contains_key(key) || key.is_empty() {
            return Err(fail(FailureClass::InvalidRequest, "param"));
        }
        body.insert(key.clone(), serde_json::from_str(text).map_err(|_| fail(FailureClass::InvalidRequest, "param"))?);
    }
    Ok(body)
}

/// One request of an embedding call and how many vectors its answer holds (old `EmbedDocument`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmbedDocument {
    pub count: usize,
    pub request: WireRequest,
}

impl EmbedShape {
    /// The shape a codec's name stands for; none for a name that is no embedding codec of this wire.
    pub fn of_codec(codec: &str) -> Option<EmbedShape> {
        match codec {
            "openai.embed" => Some(Self::OpenAi),
            "cohere.embed" => Some(Self::Cohere),
            "infinity.embed" => Some(Self::Infinity),
            "jina.embed" => Some(Self::Jina),
            _ => None,
        }
    }
    /// Old `prepare_embed` with `EmbedDocument::check` and `documents`: the whole call is checked before its first
    /// document is sent; texts go as one batch, a call with an image or audio part goes in its provider's own shape,
    /// one vector per part, in order (FIX 866).
    pub fn documents(self, request: &SlotRequest, wire_model: &str) -> WireResult<Vec<EmbedDocument>> {
        let all: Vec<&Part> = parts(request).collect();
        if request.kind != crate::forms::CallKind::Embed || all.is_empty() {
            return Err(fail(FailureClass::InvalidRequest, "embed parts"));
        }
        let texts = only_text(request);
        // The provider's own endpoint takes `input` only. The chat-form body of a media part (`messages`) is the
        // dialect of the model servers that speak this path: it is not sent to the provider's own host.
        if self == Self::OpenAi && !texts && request.route.host.as_deref() == Some(crate::requests::hosts::OPENAI) {
            return Err(fail(FailureClass::Unsupported, "embed media"));
        }
        // Old `check`: a param that names a fixed field, or audio to Cohere, is refused before anything is built.
        let fixed: &[&str] = match (self, texts) {
            (Self::Cohere, _) => &["texts", "images", "input_type", "embedding_types"],
            (Self::OpenAi, false) => &["messages"],
            (Self::Infinity, false) => &["input", "modality"],
            _ => &["input"],
        };
        let audio = all.iter().any(|part| matches!(part, Part::Audio { .. }));
        if fixed.iter().any(|field| request.params.contains_key(*field)) || (audio && matches!(self, Self::Jina | Self::Cohere)) {
            return Err(fail(FailureClass::InvalidRequest, "embed fields"));
        }
        for part in &all {
            part_input(part)?;
        }
        if texts {
            let words: Vec<&str> = all.iter().filter_map(|part| if let Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect();
            let (field, kind) = match self {
                Self::Cohere => ("texts", json!(COHERE_DOCUMENT)),
                _ => ("input", Value::Null),
            };
            return Ok(vec![self.document(request, wire_model, words.len(), field, json!(words), kind)?]);
        }
        if self == Self::Jina {
            let inputs = all.iter().map(|part| jina_input(part)).collect::<WireResult<Vec<Value>>>()?;
            return Ok(vec![self.document(request, wire_model, inputs.len(), "input", json!(inputs), Value::Null)?]);
        }
        all.iter()
            .map(|part| {
                let (field, input, kind) = match (self, part) {
                    (Self::Cohere, Part::Text { text, .. }) => ("texts", json!([text]), json!(COHERE_DOCUMENT)),
                    (Self::Cohere, _) => ("images", json!([part_input(part)?]), json!("image")),
                    (Self::Infinity, _) => ("input", json!([part_input(part)?]), json!(modality(part))),
                    (Self::OpenAi | Self::Jina, _) => ("messages", json!([{ "role": "user", "content": [embed_content(part)?] }]), Value::Null),
                };
                self.document(request, wire_model, 1, field, input, kind)
            })
            .collect()
    }
    /// Old `document`: `model` and `field`, the caller's params, then the shape's own defaults where the caller
    /// named none (the float encoding; Cohere's `input_type`).
    fn document(self, request: &SlotRequest, wire_model: &str, count: usize, field: &str, input: Value, kind: Value) -> WireResult<EmbedDocument> {
        let mut body = with_params(vec![("model", json!(wire_model)), (field, input)], request)?;
        let path = match self {
            Self::Cohere => {
                body.entry("embedding_types".into()).or_insert_with(|| json!(["float"]));
                body.entry("input_type".into()).or_insert(kind);
                COHERE_PATH
            }
            Self::OpenAi | Self::Infinity | Self::Jina => {
                if self == Self::Infinity && !kind.is_null() {
                    body.entry("modality".into()).or_insert(kind);
                }
                body.entry("encoding_format".into()).or_insert_with(|| json!("float"));
                OPENAI_PATH
            }
        };
        let body = Value::Object(body.into_iter().collect());
        let request = WireRequest { method: "POST".into(), path: path.into(), query: Vec::new(), headers: vec![("content-type".into(), "application/json".into())], body: serde_json::to_vec(&body).expect("JSON values encode") };
        Ok(EmbedDocument { count, request })
    }
    /// Old `vectors` (with `indexed_vectors` of `openai_compat/media.rs` lines 407 to 427 for the OpenAI shape):
    /// `count` vectors in order, or none when the answer does not hold them all (a row count apart from `count`, an
    /// index twice or past the end, an empty or unreadable vector).
    pub fn vectors(self, reply: &Value, count: usize) -> Option<Vec<Vec<f32>>> {
        let read = |row: &Value| -> Option<Vec<f32>> {
            let vector = row.as_array()?.iter().map(|value| value.as_f64().map(|value| value as f32)).collect::<Option<Vec<f32>>>()?;
            (!vector.is_empty()).then_some(vector)
        };
        match self {
            Self::Cohere => {
                let rows = reply.get("embeddings")?.get("float")?.as_array()?;
                if rows.len() != count {
                    return None;
                }
                rows.iter().map(read).collect()
            }
            Self::OpenAi | Self::Infinity | Self::Jina => {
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
            }
        }
    }
    /// Old `take_usage` and `tokens`: OpenAI's `usage` (`prompt_tokens`, else `total_tokens`), or Cohere's
    /// `meta.billed_units.input_tokens`; none when the answer reports no usage or a usage that counts no tokens
    /// (the old code counted both as 0; the port reports no usage the provider did not).
    pub fn tokens(self, reply: &Value) -> Option<u64> {
        let counted = match self {
            Self::Cohere => reply.get("meta")?.get("billed_units")?.get("input_tokens"),
            Self::OpenAi | Self::Infinity | Self::Jina => {
                let usage = reply.get("usage")?;
                usage.get("prompt_tokens").or_else(|| usage.get("total_tokens"))
            }
        };
        counted.and_then(Value::as_u64)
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
        SlotRequest { kind: CallKind::Embed, model: "embed-stand-in".into(), route: Route { provider: "stand-in".into(), codec: "openai.embed".into(), host: None, base_path: "/v1".into(), login: None }, messages: vec![Message { role: Role::User, parts }], tools: Vec::new(), params: BTreeMap::new(), provider_options: BTreeMap::new(), schema: None, deadline: None, limits: crate::forms::ModelLimits::not_stated(), voice: None, raw_controls: Vec::new() }
    }

    fn text(words: &str) -> Part {
        Part::Text { text: words.into(), signature: None }
    }

    fn bodies(shape: EmbedShape, request: &SlotRequest) -> Vec<(usize, Value)> {
        shape.documents(request, "embed-wire-name").expect("builds").into_iter().map(|document| (document.count, serde_json::from_slice(&document.request.body).expect("JSON"))).collect()
    }

    /// FIX 866: texts go as one batch (`input`, or Cohere's `texts` as documents with float vectors); each media part
    /// is its own document; a param that names a fixed field is refused; audio to Cohere is refused; an image with
    /// no bytes is refused before any document is built.
    #[test]
    fn fix_866_each_shape_sends_its_own_fields() {
        let mut texts = request(vec![text("one"), text("two")]);
        assert_eq!(bodies(EmbedShape::OpenAi, &texts), vec![(2, json!({ "model": "embed-wire-name", "input": ["one", "two"], "encoding_format": "float" }))]);
        assert_eq!(bodies(EmbedShape::Cohere, &texts), vec![(2, json!({ "model": "embed-wire-name", "texts": ["one", "two"], "input_type": "search_document", "embedding_types": ["float"] }))]);
        texts.params.insert("input".into(), "[]".into());
        assert!(EmbedShape::OpenAi.documents(&texts, "w").is_err());
        let audio = request(vec![Part::Audio { media_type: "audio/mpeg".into(), data: "AAAA".into() }]);
        assert!(EmbedShape::Cohere.documents(&audio, "w").is_err());
        assert_eq!(bodies(EmbedShape::OpenAi, &audio)[0].1["messages"][0]["content"][0]["input_audio"]["format"], json!("mp3"));
        let image = Part::Image { media_type: "image/png".into(), image: ImageContent::Base64 { data: "AAAA".into() } };
        let mixed = bodies(EmbedShape::Cohere, &request(vec![text("one"), image.clone()]));
        assert_eq!((mixed.len(), mixed[0].1["texts"].clone(), mixed[1].1["images"].clone()), (2, json!(["one"]), json!(["data:image/png;base64,AAAA"])));
        let url = Part::Image { media_type: "image/png".into(), image: ImageContent::Url { url: "https://example.com/a.png".into() } };
        assert!(EmbedShape::OpenAi.documents(&request(vec![image, url]), "w").is_err());
    }

    /// The vectors come in request order by index; a count apart, an index twice or an empty vector is no answer.
    #[test]
    fn the_vectors_are_whole_and_in_order_or_none() {
        let reply = json!({ "data": [{ "index": 1, "embedding": [2.0] }, { "index": 0, "embedding": [1.0] }], "usage": { "total_tokens": 4 } });
        assert_eq!(EmbedShape::OpenAi.vectors(&reply, 2), Some(vec![vec![1.0], vec![2.0]]));
        assert_eq!(EmbedShape::OpenAi.tokens(&reply), Some(4));
        assert_eq!(EmbedShape::OpenAi.vectors(&reply, 3), None);
        assert_eq!(EmbedShape::OpenAi.vectors(&json!({ "data": [{ "index": 0, "embedding": [1.0] }, { "index": 0, "embedding": [2.0] }] }), 2), None);
        assert_eq!(EmbedShape::Cohere.vectors(&json!({ "embeddings": { "float": [[]] } }), 1), None);
        assert_eq!(EmbedShape::Cohere.tokens(&json!({})), None);
    }

    /// The port reports no usage the provider did not: a usage object that counts no tokens is unknown, not zero;
    /// a zero the provider wrote is zero.
    #[test]
    fn a_usage_that_counts_no_tokens_is_unknown_and_a_zero_the_provider_wrote_is_zero() {
        assert_eq!(EmbedShape::OpenAi.tokens(&json!({ "usage": {} })), None);
        assert_eq!(EmbedShape::OpenAi.tokens(&json!({ "usage": { "prompt_tokens": 0 } })), Some(0));
        assert_eq!(EmbedShape::OpenAi.tokens(&json!({ "usage": { "total_tokens": 7 } })), Some(7));
        assert_eq!(EmbedShape::Cohere.tokens(&json!({ "meta": { "billed_units": { "images": 1 } } })), None);
        assert_eq!(EmbedShape::Cohere.tokens(&json!({ "meta": { "billed_units": { "input_tokens": 0 } } })), Some(0));
    }

    /// The provider's own embeddings endpoint takes `input` only: the chat-form body of a media part (`messages`,
    /// the dialect of the model servers that speak this path) is refused for it before anything is sent.
    #[test]
    fn a_media_part_is_refused_for_the_providers_own_embeddings_endpoint_and_built_for_a_model_server() {
        let image = Part::Image { media_type: "image/png".into(), image: ImageContent::Base64 { data: "AAAA".into() } };
        let mut media = request(vec![image]);
        assert!(bodies(EmbedShape::OpenAi, &media)[0].1.get("messages").is_some(), "a model server's dialect");
        media.route.host = Some(crate::requests::hosts::OPENAI.into());
        assert_eq!(EmbedShape::OpenAi.documents(&media, "w").unwrap_err().class, FailureClass::Unsupported);
        let mut words = request(vec![text("one")]);
        words.route.host = Some(crate::requests::hosts::OPENAI.into());
        assert_eq!(bodies(EmbedShape::OpenAi, &words)[0].1["input"], json!(["one"]));
    }

    /// Old `EmbedShape::Infinity` and `Jina` (`embed_shape.rs`, FIX 866): Infinity takes each part as its own
    /// `input` and is told its `modality`; Jina takes every part of a mixed call in ONE list of objects, an image
    /// as bare base64, and no audio; texts alone are one plain batch in both; a param that names a fixed field is
    /// refused.
    #[test]
    fn infinity_names_each_parts_modality_and_jina_takes_every_part_as_one_list_of_objects() {
        let image = Part::Image { media_type: "image/png".into(), image: ImageContent::Base64 { data: "AQID".into() } };
        let audio = Part::Audio { media_type: "audio/wav".into(), data: "BAUG".into() };
        let mixed = request(vec![text("one"), image]);
        assert_eq!(
            bodies(EmbedShape::Infinity, &mixed),
            vec![
                (1, json!({ "model": "embed-wire-name", "input": ["one"], "modality": "text", "encoding_format": "float" })),
                (1, json!({ "model": "embed-wire-name", "input": ["data:image/png;base64,AQID"], "modality": "image", "encoding_format": "float" })),
            ]
        );
        assert_eq!(bodies(EmbedShape::Infinity, &request(vec![audio.clone()]))[0].1["modality"], "audio");
        assert_eq!(bodies(EmbedShape::Jina, &mixed), vec![(2, json!({ "model": "embed-wire-name", "input": [{ "text": "one" }, { "image": "AQID" }], "encoding_format": "float" }))]);
        let texts = request(vec![text("one"), text("two")]);
        for shape in [EmbedShape::Infinity, EmbedShape::Jina] {
            assert_eq!(bodies(shape, &texts), vec![(2, json!({ "model": "embed-wire-name", "input": ["one", "two"], "encoding_format": "float" }))]);
        }
        assert!(EmbedShape::Jina.documents(&request(vec![audio]), "m").is_err(), "Jina takes no audio");
        let mut named = mixed.clone();
        named.params.insert("modality".into(), "\"image\"".into());
        assert!(EmbedShape::Infinity.documents(&named, "m").is_err(), "a param that names a fixed field");
        assert_eq!((EmbedShape::of_codec("infinity.embed"), EmbedShape::of_codec("jina.embed"), EmbedShape::of_codec("openai.chat")), (Some(EmbedShape::Infinity), Some(EmbedShape::Jina), None));
    }
}
