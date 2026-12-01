//! The image and video backends' calls as values: PORT of the image paths of `crates/oneiron-gen/src/gemini/mod.rs`
//! (575) and `crates/oneiron-gen/src/openai_compat/image.rs` (283). For Gemini: the request a Gemini image call sends
//! and how its answer reads. Kept: every reference goes, in order
//! (FIX 8612); an image is kept whole however large, its room taken fallibly (FIX 8615); thought parts are not
//! shown; the images first, then the text written beside them; no image and a filtered reason is
//! `content_filtered`, no image otherwise is `empty`. The client, the lease and the release are not carried.

use crate::forms::{Failure, FailureClass, Finish, ImageContent, InputUsage, OutputUsage, Part, Served, SlotRequest, Terminal, Usage, WireRequest, WireResult};
use crate::image_request::{GeminiPreparedImage, OpenAiPreparedImage, gemini_inline_image, gemini_prepare_image, openai_prepare_image};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

/// The finish reasons that mean the provider filtered the answer (old `FILTERED`).
pub const GEMINI_FILTERED: [&str; 6] = ["SAFETY", "IMAGE_SAFETY", "PROHIBITED_CONTENT", "BLOCKLIST", "SPII", "IMAGE_PROHIBITED_CONTENT"];

/// The provider's model name as a path takes it: plain bytes only (old `wire_model`).
pub fn gemini_wire_model(model: &str) -> WireResult<&str> {
    if !model.is_empty() && model.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')) { Ok(model) } else { Err(Failure { detail: "model".into(), ..Failure::of(FailureClass::InvalidRequest) }) }
}

/// The request of a Gemini image call: the instruction, then every reference image of the request in order.
pub fn gemini_image_request(request: &SlotRequest) -> WireResult<WireRequest> {
    let wire = gemini_wire_model(&request.model)?;
    let GeminiPreparedImage { prompt, config } = gemini_prepare_image(request)?;
    let mut parts = vec![json!({ "text": prompt })];
    // Every reference goes, in order (FIX 8612): none is dropped or cut.
    for (media_type, image) in request.messages.iter().flat_map(|message| &message.parts).filter_map(|part| match part {
        Part::Image { media_type, image } => Some((media_type, image)),
        _ => None,
    }) {
        parts.push(gemini_inline_image(media_type, image).ok_or_else(|| Failure { detail: "reference".into(), ..Failure::of(FailureClass::InvalidRequest) })?);
    }
    let body = json!({ "contents": [{ "role": "user", "parts": parts }], "generationConfig": config });
    Ok(WireRequest {
        method: "POST".into(),
        path: format!("/models/{wire}:generateContent"),
        query: Vec::new(),
        headers: vec![("content-type".into(), "application/json".into())],
        body: serde_json::to_vec(&body).expect("JSON values encode"),
    })
}

/// A generateContent answer as image parts, then any text the model wrote beside them (old `image_response`).
pub fn gemini_image_answer(body: &Value) -> WireResult<Served> {
    let blocked = body.pointer("/promptFeedback/blockReason").is_some();
    let candidates = body.get("candidates").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let filtered = blocked || candidates.iter().any(|candidate| candidate.get("finishReason").and_then(Value::as_str).is_some_and(|reason| GEMINI_FILTERED.contains(&reason)));
    let (mut images, mut texts) = (Vec::new(), Vec::new());
    for part in candidates.iter().filter_map(|candidate| candidate.pointer("/content/parts")).filter_map(Value::as_array).flatten() {
        if part.get("thought").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        if let Some(inline) = part.get("inlineData").or_else(|| part.get("inline_data")) {
            let media_type = inline.get("mimeType").or_else(|| inline.get("mime_type")).and_then(Value::as_str).filter(|kind| kind.starts_with("image/"));
            if let (Some(media_type), Some(data)) = (media_type, inline.get("data").and_then(Value::as_str)) {
                // Kept whole, however large (FIX 8615): its room is taken fallibly, and only memory this machine
                // cannot give ends the call.
                let mut bytes = Vec::new();
                bytes.try_reserve_exact(data.len().div_ceil(4) * 3).map_err(|_| Failure { detail: "memory".into(), ..Failure::of(FailureClass::ServerError) })?;
                STANDARD.decode_vec(data, &mut bytes).map_err(|_| Failure { detail: "image data".into(), ..Failure::of(FailureClass::Empty) })?;
                if !bytes.is_empty() {
                    images.push(Part::Image { media_type: media_type.to_owned(), image: ImageContent::Base64 { data: data.to_owned() } });
                }
            }
        } else if let Some(text) = part.get("text").and_then(Value::as_str)
            && !text.trim().is_empty()
        {
            texts.push(Part::Text { text: text.to_owned(), signature: None });
        }
    }
    if images.is_empty() {
        return Err(Failure::of(if filtered { FailureClass::ContentFiltered } else { FailureClass::Empty }));
    }
    // The port shows no usage the provider did not report (the old code counted a missing one as 0).
    let usage = body.get("usageMetadata").map(|metadata| {
        let count = |key: &str| metadata.get(key).and_then(Value::as_u64).unwrap_or(0);
        let (text, reasoning) = (count("candidatesTokenCount"), count("thoughtsTokenCount"));
        Usage { input: InputUsage { total: count("promptTokenCount"), ..InputUsage::default() }, output: OutputUsage { total: text.saturating_add(reasoning), text, reasoning } }
    });
    let model_answered = body.get("modelVersion").and_then(Value::as_str).map(str::to_owned);
    images.extend(texts);
    Ok((images, Terminal { finish: Finish::Stop, usage, model_answered }))
}

/// The path of an OpenAI image generation, after the route's base path.
pub const OPENAI_GENERATIONS_PATH: &str = "/images/generations";

fn ends(class: FailureClass, detail: &str) -> Failure {
    Failure { detail: detail.into(), ..Failure::of(class) }
}

/// The request of an OpenAI image call (old `DirectOpenAiImageBackend::generate`): the fields as JSON. An edit
/// (reference images) is sent as a multipart form, which no request of this pack can write yet (need MW-10).
pub fn openai_image_request(request: &SlotRequest) -> WireResult<WireRequest> {
    let OpenAiPreparedImage { fields, .. } = openai_prepare_image(request, &request.model)?;
    if request.messages.iter().flat_map(|message| &message.parts).any(|part| matches!(part, Part::Image { .. })) {
        return Err(ends(FailureClass::Unsupported, "edit: multipart"));
    }
    let body = Value::Object(fields.into_iter().collect());
    Ok(WireRequest {
        method: "POST".into(),
        path: OPENAI_GENERATIONS_PATH.into(),
        query: Vec::new(),
        headers: vec![("content-type".into(), "application/json".into())],
        body: serde_json::to_vec(&body).expect("JSON values encode"),
    })
}

/// An OpenAI image answer of a status of success (old `decode_response`): exactly one item with its `b64_json`,
/// kept whole however large (FIX 8615), of the type `output_format` asked for (`png` when none). The provider's
/// other fields have no place in the port's answer and are not shown; no usage is guessed.
pub fn openai_image_answer(body: Value, fields: &std::collections::BTreeMap<String, Value>) -> WireResult<Served> {
    let empty = || ends(FailureClass::Empty, "image");
    let Value::Object(mut body) = body else { return Err(empty()) };
    let Some(Value::Array(mut data)) = body.remove("data") else { return Err(empty()) };
    if data.len() != 1 {
        return Err(empty());
    }
    let Some(Value::Object(mut item)) = data.pop() else { return Err(empty()) };
    let Some(Value::String(encoded)) = item.remove("b64_json") else { return Err(empty()) };
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(encoded.len().div_ceil(4) * 3).map_err(|_| ends(FailureClass::ServerError, "memory"))?;
    STANDARD.decode_vec(encoded.as_bytes(), &mut bytes).map_err(|_| empty())?;
    if bytes.is_empty() {
        return Err(empty());
    }
    // The direct image endpoint defaults to PNG; output_format is an explicit option.
    let media_type = match fields.get("output_format").and_then(Value::as_str).unwrap_or("png") {
        "png" => "image/png",
        "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => return Err(ends(FailureClass::InvalidRequest, "output_format")),
    };
    let parts = vec![Part::Image { media_type: media_type.into(), image: ImageContent::Base64 { data: encoded } }];
    Ok((parts, Terminal { finish: Finish::Stop, usage: None, model_answered: None }))
}

/// The width every vector of one embedding call has (old `embed_released`): the `dimensions` the call asked for,
/// else the first vector's. A call whose vectors are not all of it is `empty`.
pub fn one_width(vectors: &[Vec<f32>], dimensions: Option<&str>) -> WireResult<()> {
    let asked = dimensions.and_then(|text| serde_json::from_str::<Value>(text).ok()).and_then(|value| value.as_u64()).and_then(|width| usize::try_from(width).ok());
    let width = asked.or_else(|| vectors.first().map(Vec::len));
    if vectors.iter().any(|vector| Some(vector.len()) != width) {
        return Err(ends(FailureClass::Empty, "width"));
    }
    Ok(())
}
