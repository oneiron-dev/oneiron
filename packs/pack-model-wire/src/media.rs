//! The image and video backends' calls as values (PORT of `crates/oneiron-gen/src/gemini/mod.rs` (575), the image
//! path): the request a Gemini image call sends and how its answer reads. Kept: every reference goes, in order
//! (FIX 8612); an image is kept whole however large, its room taken fallibly (FIX 8615); thought parts are not
//! shown; the images first, then the text written beside them; no image and a filtered reason is
//! `content_filtered`, no image otherwise is `empty`. The client, the lease and the release are not carried.

use crate::forms::{Failure, FailureClass, Finish, ImageContent, InputUsage, OutputUsage, Part, Served, SlotRequest, Terminal, Usage, WireRequest, WireResult};
use crate::image_request::{GeminiPreparedImage, gemini_inline_image, gemini_prepare_image};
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
