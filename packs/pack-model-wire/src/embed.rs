// PORTED FROM crates/oneiron-llm/src/openai_compat/media/embed_shape.rs @ fc850abbb26
//! The embeddings codec. PORT of `crates/oneiron-llm/src/openai_compat/media/` (`embed_shape.rs` 246, `prepare.rs`
//! 151) and of `indexed_vectors` of `openai_compat/media.rs`: the OpenAI and the Cohere shapes of an embedding
//! request and its answer (FIX 866), with the old four shapes: `OpenAi` is the old `VllmChat` (each media part as
//! its own chat-form document), `Infinity` names each part's `modality`, `Jina` takes every part in one list of
//! objects. A call's documents are all built, and so checked whole, before the first is sent.

use crate::capabilities::parts;
use crate::wire_common::fail;
use crate::forms::{FailureClass, ImageContent, Part, SlotRequest, WireRequest, WireResult};
use serde_json::{Value, json};
use std::borrow::Cow;
use std::collections::BTreeMap;

/// Old `OPENAI_EMBEDDINGS_PATH` and `COHERE_EMBED_PATH`, after the route's base path.
pub const OPENAI_PATH: &str = "/embeddings";
pub const COHERE_PATH: &str = "/embed";
/// The `input_type` a Cohere text goes as when the call names none, by its role (old `COHERE_DOCUMENT`).
const COHERE_DOCUMENT: &str = "search_document";
const COHERE_QUERY: &str = "search_query";

/// What the texts of an embedding request are: documents, which are kept and found, or the question that is compared
/// with them. A model may be trained to embed the two apart, so each request says which it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EmbedRole {
    #[default]
    Document,
    Question,
}

impl EmbedRole {
    /// Cohere's word for the role.
    fn input_type(self) -> &'static str {
        match self {
            EmbedRole::Document => COHERE_DOCUMENT,
            EmbedRole::Question => COHERE_QUERY,
        }
    }
}

/// What goes before each text of a role on a wire with no word of its own for the role: the Owner states the two on
/// the offer (`OfferRow` of the model routes). Empty, as by default, the text goes as it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmbedPrefixes {
    pub question: String,
    pub document: String,
}

impl EmbedPrefixes {
    fn of(&self, role: EmbedRole) -> &str {
        match role {
            EmbedRole::Document => &self.document,
            EmbedRole::Question => &self.question,
        }
    }
}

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

/// A part as it goes behind a role's prefix: a text begins with it; any other part, and a text with none, is itself.
fn behind<'a>(prefix: &str, part: &'a Part) -> Cow<'a, Part> {
    match part {
        Part::Text { text, signature } if !prefix.is_empty() => Cow::Owned(Part::Text {
            text: format!("{prefix}{text}"),
            signature: signature.clone(),
        }),
        _ => Cow::Borrowed(part),
    }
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
    /// The fields this shape writes itself beside `model`, in a call of texts alone or in one with another part. A
    /// caller of texts alone may name Cohere's `input_type`, which stands before the role's; beside an image it would
    /// name the image's as well.
    fn fixed(self, texts: bool) -> &'static [&'static str] {
        match (self, texts) {
            (Self::Cohere, true) => &["texts", "images", "embedding_types"],
            (Self::Cohere, false) => &["texts", "images", "input_type", "embedding_types"],
            (Self::OpenAi, false) => &["messages"],
            (Self::Infinity, false) => &["input", "modality"],
            _ => &["input"],
        }
    }
    /// The first of the fields an offer states that names one this shape writes itself, in whichever call. An offer's
    /// fields go into every request of their role, so who takes an offer asks once, before anything is sent. A param of
    /// one call is judged with that call ([`EmbedShape::documents_as`]).
    pub fn fixed_field(self, stated: &BTreeMap<String, String>) -> Option<&str> {
        let fixed = |name: &str| {
            let of_a_call = |texts| self.fixed(texts).contains(&name);
            name == "model" || of_a_call(true) || of_a_call(false)
        };
        stated.keys().map(String::as_str).find(|name| fixed(name))
    }
    /// The documents of a call that says no role, as `model.embed` has no field for one: its texts are documents and
    /// go as they are ([`EmbedShape::documents_as`]).
    pub fn documents(self, request: &SlotRequest, wire_model: &str) -> WireResult<Vec<EmbedDocument>> {
        self.documents_as(
            request,
            wire_model,
            EmbedRole::Document,
            &EmbedPrefixes::default(),
        )
    }
    /// Old `prepare_embed` with `EmbedDocument::check` and `documents`: the whole call is checked before its first
    /// document is sent; texts go as one batch, a call with an image or audio part goes in its provider's own shape,
    /// one vector per part, in order (FIX 866). `role` says what the texts are: to Cohere by its own word, to any other
    /// wire by the role's prefix before each text. Jina is given a prefix in a call of texts alone. The body fields an
    /// offer states for the role come as the request's `params`, as any caller's do, and stand beside the prefix.
    pub fn documents_as(
        self,
        request: &SlotRequest,
        wire_model: &str,
        role: EmbedRole,
        prefixes: &EmbedPrefixes,
    ) -> WireResult<Vec<EmbedDocument>> {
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
        let fixed = self.fixed(texts);
        let audio = all.iter().any(|part| matches!(part, Part::Audio { .. }));
        if fixed.iter().any(|field| request.params.contains_key(*field)) || (audio && matches!(self, Self::Jina | Self::Cohere)) {
            return Err(fail(FailureClass::InvalidRequest, "embed fields"));
        }
        for part in &all {
            part_input(part)?;
        }
        // Cohere has a word for the role. Any other wire is told by the prefix before each text.
        let prefix = match self {
            Self::Cohere => "",
            Self::Jina if !texts => "",
            _ => prefixes.of(role),
        };
        let all: Vec<Cow<'_, Part>> = all.into_iter().map(|part| behind(prefix, part)).collect();
        let all: Vec<&Part> = all.iter().map(|part| part.as_ref()).collect();
        if texts {
            let words: Vec<&str> = all.iter().filter_map(|part| if let Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect();
            let (field, kind) = match self {
                Self::Cohere => ("texts", json!(role.input_type())),
                _ => ("input", Value::Null),
            };
            return Ok(vec![self.document(request, wire_model, words.len(), field, json!(words), kind)?]);
        }
        // Cohere's images and Infinity's inputs each share a single modality per
        // request. Batch all documents of that modality in the same awaited send.
        if matches!(self, Self::Cohere | Self::Infinity)
            && all.iter().all(|part| modality(part) == modality(all[0]))
        {
            let field = if self == Self::Cohere { "images" } else { "input" };
            let inputs = all.iter().map(|part| part_input(part)).collect::<WireResult<Vec<_>>>()?;
            let document = self.document(
                request,
                wire_model,
                inputs.len(),
                field,
                Value::Array(inputs),
                json!(modality(all[0])),
            )?;
            return Ok(vec![document]);
        }
        if self == Self::Jina {
            let inputs = all.iter().map(|part| jina_input(part)).collect::<WireResult<Vec<Value>>>()?;
            return Ok(vec![self.document(request, wire_model, inputs.len(), "input", json!(inputs), Value::Null)?]);
        }
        all.iter()
            .map(|part| {
                let (field, input, kind) = match (self, part) {
                    (Self::Cohere, Part::Text { text, .. }) => ("texts", json!([text]), json!(role.input_type())),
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
            let vector = row
                .as_array()?
                .iter()
                .map(|value| {
                    let value = value.as_f64()? as f32;
                    value.is_finite().then_some(value)
                })
                .collect::<Option<Vec<f32>>>()?;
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
    use crate::forms::{CallKind, Message, Role, Route, limits_not_stated};

    fn request(parts: Vec<Part>) -> SlotRequest {
        SlotRequest { kind: CallKind::Embed, model: "embed-stand-in".into(), route: Route { provider: "stand-in".into(), codec: "openai.embed".into(), host: None, base_path: "/v1".into(), login: None }, messages: vec![Message { role: Role::User, parts }], tools: Vec::new(), params: BTreeMap::new(), provider_options: BTreeMap::new(), schema: None, deadline: None, limits: limits_not_stated(), voice: None, raw_controls: Vec::new() }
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

    /// Each request says whether its texts are a question or documents. A wire with no word for it has the role's own
    /// prefix, whole, before each text and nothing else changed; for a role with no prefix, and for a call that says
    /// no role, the bytes are the ones that were sent before there was a role.
    #[test]
    fn a_role_puts_its_own_prefix_before_every_text_and_with_none_the_bytes_are_as_before() {
        let sent = |shape: EmbedShape, request: &SlotRequest, role, question: &str, document: &str| {
            let prefixes = EmbedPrefixes {
                question: question.into(),
                document: document.into(),
            };
            let built = shape.documents_as(request, "embed-wire-name", role, &prefixes);
            let bodies = built.expect("builds").into_iter();
            bodies
                .map(|document| String::from_utf8(document.request.body).expect("JSON"))
                .collect::<Vec<_>>()
        };
        let batch = |one: &str, two: &str| {
            format!(
                r#"{{"encoding_format":"float","input":["{one}","{two}"],"model":"embed-wire-name"}}"#
            )
        };
        let (document, question) = (EmbedRole::Document, EmbedRole::Question);
        let texts = request(vec![text("one"), text("two")]);
        for shape in [EmbedShape::OpenAi, EmbedShape::Infinity, EmbedShape::Jina] {
            let as_before = [batch("one", "two")];
            assert_eq!(sent(shape, &texts, document, "", ""), as_before);
            assert_eq!(sent(shape, &texts, question, "", ""), as_before);
            let roleless = shape.documents(&texts, "embed-wire-name").expect("builds");
            assert_eq!(roleless[0].request.body, as_before[0].as_bytes());
            // Each role takes its own prefix, and never the other's.
            assert_eq!(sent(shape, &texts, document, "query: ", ""), as_before);
            assert_eq!(sent(shape, &texts, question, "", "passage: "), as_before);
            assert_eq!(
                sent(shape, &texts, document, "query: ", "passage: "),
                [batch("passage: one", "passage: two")]
            );
            assert_eq!(
                sent(shape, &texts, question, "query: ", "passage: "),
                [batch("query: one", "query: two")]
            );
        }

        // Beside an image the text alone has the prefix; Jina's one list of a mixed call has none.
        let image = Part::Image {
            media_type: "image/png".into(),
            image: ImageContent::Base64 {
                data: "AQID".into(),
            },
        };
        let mixed = request(vec![text("one"), image]);
        for (shape, prefixed) in [
            (EmbedShape::OpenAi, "query: one"),
            (EmbedShape::Infinity, "query: one"),
            (EmbedShape::Jina, "one"),
        ] {
            let plain = sent(shape, &mixed, question, "", "").concat();
            assert_eq!(
                sent(shape, &mixed, question, "query: ", "passage: ").concat(),
                plain.replace("\"one\"", &format!("\"{prefixed}\""))
            );
        }
    }

    /// Cohere has a word for each role and is sent no prefix. The word a caller of texts names stands before the
    /// role's; beside an image it is refused, since it would name the image's as well.
    #[test]
    fn cohere_is_told_the_role_by_its_own_word_unless_a_caller_of_texts_names_one() {
        let prefixes = EmbedPrefixes {
            question: "query: ".into(),
            document: "passage: ".into(),
        };
        let built = |request: &SlotRequest, role| {
            EmbedShape::Cohere.documents_as(request, "embed-wire-name", role, &prefixes)
        };
        let body = |request: &SlotRequest, role| {
            let document = built(request, role).expect("builds").remove(0);
            serde_json::from_slice::<Value>(&document.request.body).expect("JSON")
        };
        let mut texts = request(vec![text("one")]);
        let mut mixed = request(vec![
            text("one"),
            Part::Image {
                media_type: "image/png".into(),
                image: ImageContent::Base64 {
                    data: "AQID".into(),
                },
            },
        ]);
        for (role, word) in [
            (EmbedRole::Question, "search_query"),
            (EmbedRole::Document, "search_document"),
        ] {
            for request in [&texts, &mixed] {
                let body = body(request, role);
                assert_eq!((&body["input_type"], &body["texts"]), (&json!(word), &json!(["one"])));
            }
        }
        let named = ("input_type".to_string(), "\"clustering\"".to_string());
        texts.params.extend([named.clone()]);
        mixed.params.extend([named]);
        for role in [EmbedRole::Question, EmbedRole::Document] {
            assert_eq!(body(&texts, role)["input_type"], "clustering");
            assert!(built(&mixed, role).is_err());
        }
    }

    /// A wire with no word for the role can be told it by a field of the body: the fields of a role ride as the
    /// request's params and stand there as JSON, alone or beside the role's prefix. A name the shape writes itself is
    /// refused, whatever the role.
    #[test]
    fn the_fields_of_a_role_stand_in_the_body_with_its_prefix_or_alone_and_none_takes_a_fixed_ones_place() {
        let prefixes = EmbedPrefixes {
            question: "query: ".into(),
            document: "passage: ".into(),
        };
        for shape in [EmbedShape::OpenAi, EmbedShape::Infinity, EmbedShape::Jina] {
            for (role, word, prefixed) in [
                (EmbedRole::Question, "query", "query: one"),
                (EmbedRole::Document, "passage", "passage: one"),
            ] {
                let mut asked = request(vec![text("one")]);
                asked.params = BTreeMap::from([
                    ("input_type".to_string(), json!(word).to_string()),
                    ("truncate".to_string(), "true".to_string()),
                ]);
                let built = |asked: &SlotRequest, prefixes: &EmbedPrefixes| -> WireResult<Value> {
                    let documents = shape.documents_as(asked, "embed-wire-name", role, prefixes)?;
                    let body = &documents[0].request.body;
                    Ok(serde_json::from_slice::<Value>(body).expect("JSON"))
                };
                for (prefixes, text) in [(&EmbedPrefixes::default(), "one"), (&prefixes, prefixed)] {
                    let body = json!({
                        "model": "embed-wire-name",
                        "input": [text],
                        "input_type": word,
                        "truncate": true,
                        "encoding_format": "float",
                    });
                    assert_eq!(built(&asked, prefixes), Ok(body), "{shape:?}");
                }
                for fixed in ["input", "model"] {
                    let mut named = asked.clone();
                    named.params.insert(fixed.into(), "\"other\"".into());
                    let refused = built(&named, &prefixes).expect_err(fixed);
                    assert_eq!(refused.class, FailureClass::InvalidRequest);
                }
            }
        }
    }

    /// What an offer states goes into every request of a role, so a name is found that the shape writes in any call,
    /// also one it writes only beside an image.
    #[test]
    fn a_field_an_offer_states_is_found_by_its_name_when_the_shape_writes_it_itself() {
        let stated = |name: &str| {
            let fields = ["a_task", name, "z_task"].map(|name| (name.to_string(), "1".to_string()));
            BTreeMap::from(fields)
        };
        for (shape, fixed) in [
            (EmbedShape::OpenAi, vec!["input", "model", "messages"]),
            (EmbedShape::Infinity, vec!["input", "model", "modality"]),
            (EmbedShape::Jina, vec!["input", "model"]),
        ] {
            for name in fixed {
                assert_eq!(shape.fixed_field(&stated(name)), Some(name), "{shape:?}");
            }
            assert_eq!(shape.fixed_field(&stated("input_type")), None, "{shape:?}");
        }
    }

    #[test]
    fn a_finite_embedding_value_that_overflows_f32_invalidates_the_vector() {
        let reply = json!({ "data": [{ "index": 0, "embedding": [1e50] }] });
        assert_eq!(EmbedShape::OpenAi.vectors(&reply, 1), None);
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
