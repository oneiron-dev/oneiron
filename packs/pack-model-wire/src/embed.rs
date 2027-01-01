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
    use crate::tests::codec_request;
    use crate::forms::{CallKind, Message, Role};
    use crate::test_slot::text;
    use EmbedRole::{Document, Question};
    use EmbedShape::{Cohere, Infinity, Jina, OpenAi};

    const MODEL: &str = "embed-wire-name";

    fn ask(parts: Vec<Part>) -> SlotRequest {
        let messages = vec![Message { role: Role::User, parts }];
        codec_request(CallKind::Embed, "embed-stand-in", "stand-in", "openai.embed", messages)
    }

    fn mixed() -> SlotRequest {
        ask(vec![
            text("one"),
            Part::Image { media_type: "image/png".into(), image: ImageContent::Base64 { data: "AQID".into() } },
        ])
    }

    fn documents(rows: &[EmbedDocument]) -> Vec<(usize, Value)> {
        rows.iter().map(|d| (d.count, serde_json::from_slice(&d.request.body).unwrap())).collect()
    }

    fn prefixes(question: &str, document: &str) -> EmbedPrefixes {
        EmbedPrefixes { question: question.into(), document: document.into() }
    }

    #[test]
    fn text_batches_keep_their_bytes_and_apply_only_the_selected_roles_prefix_and_fields() {
        let plain = ask(vec![text("one"), text("two")]);
        let both = prefixes("query: ", "passage: ");
        for shape in [OpenAi, Infinity, Jina] {
            let batch = |prefix: &str| {
                format!(
                    r#"{{"encoding_format":"float","input":["{prefix}one","{prefix}two"],"model":"embed-wire-name"}}"#
                )
                .into_bytes()
            };
            let old = shape.documents(&plain, MODEL).unwrap();
            assert_eq!((old.len(), old[0].count, &old[0].request.body), (1, 2, &batch("")));
            for (role, word, prefix, other) in [
                (Question, "query", "query: ", prefixes("", "passage: ")),
                (Document, "passage", "passage: ", prefixes("query: ", "")),
            ] {
                let send = |r: &SlotRequest, p: &EmbedPrefixes| shape.documents_as(r, MODEL, role, p);
                for (p, expected) in [(prefixes("", ""), ""), (other, ""), (both.clone(), prefix)] {
                    let rows = send(&plain, &p).unwrap();
                    assert_eq!((rows.len(), rows[0].count, &rows[0].request.body), (1, 2, &batch(expected)));
                }
                let mut named = ask(vec![text("one")]);
                named.params.insert("input_type".into(), json!(word).to_string());
                named.params.insert("truncate".into(), "true".into());
                for (p, prefix) in [(prefixes("", ""), ""), (both.clone(), prefix)] {
                    let body = json!({
                        "model":MODEL, "input":[format!("{prefix}one")], "encoding_format":"float",
                        "input_type":word, "truncate":true,
                    });
                    assert_eq!(documents(&send(&named, &p).unwrap()), [(1, body)], "{shape:?}");
                }
                for fixed in ["model", "input"] {
                    named.params.insert(fixed.into(), "[]".into());
                    assert_eq!(send(&named, &both).unwrap_err().class, FailureClass::InvalidRequest);
                    named.params.remove(fixed);
                }
            }
        }
    }

    #[test]
    fn cohere_uses_native_roles_and_allows_an_override_only_for_text() {
        let texts = ask(vec![text("one"), text("two")]);
        assert_eq!(
            documents(&Cohere.documents(&texts, MODEL).unwrap()),
            [(
                2,
                json!({
                    "model":MODEL, "texts":["one","two"], "input_type":"search_document", "embedding_types":["float"]
                })
            )]
        );
        for (role, word) in [(Question, "search_query"), (Document, "search_document")] {
            let send = |r: &SlotRequest| Cohere.documents_as(r, MODEL, role, &prefixes("query: ", "passage: "));
            for mut r in [ask(vec![text("one")]), mixed()] {
                let rows = documents(&send(&r).unwrap());
                assert_eq!(rows[0].1["texts"], json!(["one"]));
                assert_eq!(rows[0].1["input_type"], word);
                r.params.insert("input_type".into(), r#""clustering""#.into());
                if r.messages[0].parts.len() == 1 {
                    assert_eq!(documents(&send(&r).unwrap())[0].1["input_type"], "clustering");
                } else {
                    assert_eq!(rows.len(), 2);
                    assert_eq!(rows[1].1["images"], json!(["data:image/png;base64,AQID"]));
                    assert!(send(&r).is_err());
                }
            }
        }
    }

    #[test]
    fn fix_866_media_batching_and_fixed_fields_belong_to_the_shape() {
        let mut r = mixed();
        for shape in [OpenAi, Infinity, Jina] {
            let rows = documents(&shape.documents(&r, MODEL).unwrap());
            let prefixed = shape.documents_as(&r, MODEL, Question, &prefixes("query: ", "passage: ")).unwrap();
            let text = if shape == Jina { "one" } else { "query: one" };
            for ((_, body), (_, sent)) in rows.iter().zip(documents(&prefixed)) {
                assert_eq!(sent.to_string(), body.to_string().replace(r#""one""#, &json!(text).to_string()));
            }
            assert_eq!(rows.len(), prefixed.len());
        }
        assert_eq!(
            documents(&Infinity.documents(&r, MODEL).unwrap()),
            [
                (1, json!({"model":MODEL,"input":["one"],"modality":"text","encoding_format":"float"})),
                (
                    1,
                    json!({"model":MODEL,"input":["data:image/png;base64,AQID"],"modality":"image","encoding_format":"float"})
                ),
            ]
        );
        assert_eq!(
            documents(&Jina.documents(&r, MODEL).unwrap()),
            [(
                2,
                json!({
                    "model":MODEL, "input":[{"text":"one"},{"image":"AQID"}], "encoding_format":"float"
                })
            )]
        );

        r.params.insert("modality".into(), r#""image""#.into());
        assert!(Infinity.documents(&r, MODEL).is_err());
        let audio = |mime: &str| ask(vec![Part::Audio { media_type: mime.into(), data: "BAUG".into() }]);
        let mp3 = documents(&OpenAi.documents(&audio("audio/mpeg"), MODEL).unwrap());
        assert_eq!(mp3[0].1["messages"][0]["content"][0]["input_audio"]["format"], "mp3");
        let wav = audio("audio/wav");
        assert_eq!(documents(&Infinity.documents(&wav, MODEL).unwrap())[0].1["modality"], "audio");
        for shape in [Jina, Cohere] {
            assert!(shape.documents(&wav, MODEL).is_err());
        }
        r.params.clear();
        r.messages[0].parts.remove(0);
        r.messages[0].parts.push(Part::Image {
            media_type: "image/png".into(),
            image: ImageContent::Url { url: "https://example.com/a.png".into() },
        });
        assert!(OpenAi.documents(&r, MODEL).is_err());
        for (shape, extra) in [(OpenAi, Some("messages")), (Infinity, Some("modality")), (Jina, None)] {
            let stated = |name| ["a_task", name, "z_task"].map(|k| (k.to_string(), "1".into())).into();
            for name in ["input", "model"].into_iter().chain(extra) {
                assert_eq!(shape.fixed_field(&stated(name)), Some(name), "{shape:?}");
            }
            assert_eq!(shape.fixed_field(&stated("input_type")), None, "{shape:?}");
        }
        assert_eq!(EmbedShape::of_codec("infinity.embed"), Some(Infinity));
        assert_eq!(EmbedShape::of_codec("jina.embed"), Some(Jina));
        assert_eq!(EmbedShape::of_codec("openai.chat"), None);
    }

    #[test]
    fn a_batch_requires_exactly_one_nonempty_finite_vector_per_index() {
        let reply = json!({
            "data": [{"index":1,"embedding":[2.0]}, {"index":0,"embedding":[1.0]}],
            "usage":{"total_tokens":4}
        });
        assert_eq!(OpenAi.vectors(&reply, 2), Some(vec![vec![1.0], vec![2.0]]));
        assert_eq!(OpenAi.tokens(&reply), Some(4));
        assert_eq!(OpenAi.vectors(&reply, 3), None);
        let mut duplicate = reply;
        duplicate["data"][0]["index"] = json!(0);
        assert_eq!(OpenAi.vectors(&duplicate, 2), None);
        assert_eq!(OpenAi.vectors(&json!({"data":[{"index":0,"embedding":[1e50]}]}), 1), None);
        assert_eq!(Cohere.vectors(&json!({"embeddings":{"float":[[]]}}), 1), None);
        assert_eq!(Cohere.tokens(&json!({})), None);
    }
}
