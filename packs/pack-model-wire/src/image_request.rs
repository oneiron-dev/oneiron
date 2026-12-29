// PORTED FROM crates/oneiron-gen/src/gemini/prepare.rs @ fc850abbb26
//! The image and video request builders. PORT of `crates/oneiron-gen/src/gemini/prepare.rs` (210),
//! `openai_compat/prepare.rs` (88) with `fields` and `reference_extension` from
//! `openai_compat/image.rs`, and `openrouter/wire.rs` (151). Only `ImageOpenai` carries
//! `Part::ImageMask`; [`crate::media::openai_image_request`] checks it for an edit.
//! The old `MediaRequest`'s references are the request's image parts, in order; its instruction
//! is its text parts joined by a blank line (old `MediaRequest::text`); its params are read as JSON.
//! The old FIX 8612 and FIX 8614: every reference goes, however many, none cut.

use crate::wire_common::{fail, is_limit_status, limit_failure};
use crate::forms::{CallKind, Failure, FailureClass, ImageContent, Part, SlotRequest, WireReply, WireRequest, WireResult};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

/// Old `VIDEO_REFERENCE_SLOTS`: a video takes at most its one start frame.
pub const VIDEO_REFERENCE_SLOTS: usize = 1;

/// The aspect ratios a Gemini image model draws, as `(width, height)` (old `IMAGE_RATIOS`).
const IMAGE_RATIOS: [(u32, u32); 10] = [(1, 1), (2, 3), (3, 2), (3, 4), (4, 3), (4, 5), (5, 4), (9, 16), (16, 9), (21, 9)];

/// A Gemini image call, checked (old `gemini/prepare.rs` `PreparedImage`): its instruction and its
/// `generationConfig`. Its reference images are encoded only as it is sent, never here.
#[derive(Clone, Debug, PartialEq)]
pub struct GeminiPreparedImage {
    pub prompt: String,
    pub config: Value,
}

/// An OpenAI image call, checked (old `openai_compat/prepare.rs` `PreparedImage`): the model it answers as and
/// its fields, the provider's model name among them.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenAiPreparedImage {
    pub model: String,
    pub fields: std::collections::BTreeMap<String, Value>,
}

/// An OpenAI video job, checked (old `PreparedVideo`): its fields.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenAiPreparedVideo {
    pub fields: std::collections::BTreeMap<String, Value>,
}

fn invalid(detail: &str) -> Failure {
    fail(FailureClass::InvalidRequest, detail)
}

/// Old `MediaRequest::text`: the text parts, in order, joined by a blank line.
fn instruction(request: &SlotRequest) -> String {
    request.messages.iter().flat_map(|message| &message.parts).filter_map(|part| if let Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n\n")
}

/// The references: every image part of the request, in order.
fn references(request: &SlotRequest) -> impl Iterator<Item = (&str, &ImageContent)> {
    request.messages.iter().flat_map(|message| &message.parts).filter_map(|part| if let Part::Image { media_type, image } = part { Some((media_type.as_str(), image)) } else { None })
}

/// Old `references_are_images`: every reference an image with bytes (and of a type `sendable` names).
fn references_are_images(request: &SlotRequest, sendable: fn(&str) -> bool) -> WireResult<usize> {
    let mut count = 0;
    for (media_type, image) in references(request) {
        if !matches!(image, ImageContent::Base64 { data } if !data.is_empty()) || !sendable(media_type) {
            return Err(invalid("reference"));
        }
        count += 1;
    }
    Ok(count)
}

/// The request's params, each read as JSON (the old `MediaRequest::params`).
fn params(request: &SlotRequest) -> WireResult<BTreeMap<String, Value>> {
    request.params.iter().map(|(key, text)| Ok((key.clone(), serde_json::from_str(text).map_err(|_| invalid("param"))?))).collect()
}

/// Old `image_intent`: the size from `size` (`"WxH"`) or `width`/`height` (1024x1024 by default), the other params
/// as they came.
fn image_intent(mut params: BTreeMap<String, Value>) -> WireResult<(u32, u32, BTreeMap<String, Value>)> {
    let (mut width, mut height) = (1024, 1024);
    if let Some(size) = params.remove("size") {
        (width, height) = size.as_str().and_then(|size| size.split_once('x')).and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))).ok_or_else(|| invalid("size"))?;
    }
    for (key, slot) in [("width", &mut width), ("height", &mut height)] {
        if let Some(value) = params.remove(key) {
            *slot = value.as_u64().and_then(|value| u32::try_from(value).ok()).ok_or_else(|| invalid(key))?;
        }
    }
    Ok((width, height, params))
}

pub(crate) fn comfy_render(request: &SlotRequest) -> WireResult<crate::comfyui::ComfyRender> {
    let (width, height, params) = image_intent(params(request)?)?;
    Ok(crate::comfyui::ComfyRender {
        prompt: instruction(request),
        width,
        height,
        params,
    })
}

/// The OpenAI and OpenRouter image wires read an image's bytes from the answer itself (`b64_json`). A call that
/// asks for the answer as a link (`response_format` of any other value) would be paid for and then read as empty:
/// it is refused before it is sent. (The old OpenRouter row's `allowed_params` kept the param out; the port's
/// request carries no such row.)
fn inline_answer_only(params: &BTreeMap<String, Value>) -> WireResult<()> {
    match params.get("response_format").map(Value::as_str) {
        None | Some(Some("b64_json")) => Ok(()),
        Some(_) => Err(invalid("response_format")),
    }
}

/// Old `gemini/prepare.rs` `prepare_image`: an instruction, every reference an image with bytes (all of them),
/// and the `generationConfig` its params make.
pub fn gemini_prepare_image(request: &SlotRequest) -> WireResult<GeminiPreparedImage> {
    if request.kind != CallKind::Image {
        return Err(invalid("kind"));
    }
    let prompt = instruction(request);
    references_are_images(request, |_| true)?;
    if prompt.trim().is_empty() {
        return Err(invalid("prompt"));
    }
    let config = gemini_image_config(request)?;
    Ok(GeminiPreparedImage { prompt, config })
}

/// Old `image_config`: image output; the aspect ratio and size from a named size; Gemini's own `aspectRatio` and
/// `imageSize` params win over it; each other param as it came.
fn gemini_image_config(request: &SlotRequest) -> WireResult<Value> {
    let sized = ["size", "width", "height"].iter().any(|key| request.params.contains_key(*key));
    let (width, height, rest) = image_intent(params(request)?)?;
    let mut image = Map::new();
    if sized {
        if width == 0 || height == 0 {
            return Err(invalid("size"));
        }
        image.insert("aspectRatio".into(), json!(nearest_ratio(width, height)));
        let size = match width.max(height) {
            ..=1024 => "1K",
            ..=2048 => "2K",
            _ => "4K",
        };
        image.insert("imageSize".into(), json!(size));
    }
    let mut config = Map::new();
    config.insert("responseModalities".into(), json!(["TEXT", "IMAGE"]));
    for (key, value) in rest {
        match key.as_str() {
            "aspect_ratio" | "aspectRatio" => {
                image.insert("aspectRatio".into(), value);
            }
            "image_size" | "imageSize" => {
                image.insert("imageSize".into(), value);
            }
            "" | "responseModalities" | "imageConfig" => return Err(invalid("param")),
            _ => {
                config.insert(key, value);
            }
        }
    }
    if !image.is_empty() {
        config.insert("imageConfig".into(), Value::Object(image));
    }
    Ok(Value::Object(config))
}

/// Old `nearest_ratio`: the drawn ratio closest to `width:height`.
fn nearest_ratio(width: u32, height: u32) -> String {
    let wanted = f64::from(width) / f64::from(height);
    let off = |(w, h): (u32, u32)| (f64::from(w) / f64::from(h) / wanted).ln().abs();
    let (w, h) = IMAGE_RATIOS
        .into_iter()
        .min_by(|a, b| off(*a).total_cmp(&off(*b)))
        .expect("IMAGE_RATIOS is nonempty");
    format!("{w}:{h}")
}

/// Old `gemini/prepare.rs` `inline_image`: `None` for a part that is no image with bytes.
pub fn gemini_inline_image(media_type: &str, image: &ImageContent) -> Option<Value> {
    match image {
        ImageContent::Base64 { data } if !data.is_empty() => Some(json!({ "inlineData": { "mimeType": media_type, "data": data } })),
        _ => None,
    }
}

/// Old `openai_compat/image.rs` `reference_extension`.
pub fn reference_extension(media_type: &str) -> Option<&'static str> {
    match media_type {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/webp" => Some("webp"),
        _ => None,
    }
}

/// Old `openai_compat/prepare.rs` `prepare_image`: every reference (however many, FIX 8614) an image of a type the
/// wire names with bytes, and the fields of old `image.rs` `fields`, with the provider's model name `wire_model`.
pub fn openai_prepare_image(request: &SlotRequest, wire_model: &str) -> WireResult<OpenAiPreparedImage> {
    if request.kind != CallKind::Image {
        return Err(invalid("kind"));
    }
    references_are_images(request, |media_type| reference_extension(media_type).is_some())?;
    let prompt = instruction(request);
    let (width, height, rest) = image_intent(params(request)?)?;
    if prompt.trim().is_empty() || width == 0 || height == 0 {
        return Err(invalid("prompt"));
    }
    inline_answer_only(&rest)?;
    let mut fields = BTreeMap::from([
        ("model".to_owned(), json!(wire_model)),
        ("prompt".to_owned(), json!(prompt)),
        ("size".to_owned(), json!(format!("{width}x{height}"))),
        ("n".to_owned(), json!(1)),
    ]);
    for (key, value) in rest {
        if fields.contains_key(&key) || key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') || !(value.is_string() || value.is_number() || value.is_boolean()) {
            return Err(invalid("param"));
        }
        if key == "output_format" && !matches!(value.as_str(), Some("png" | "jpeg" | "webp")) {
            return Err(invalid("output_format"));
        }
        fields.insert(key, value);
    }
    Ok(OpenAiPreparedImage { model: request.model.clone(), fields })
}

/// Old `openai_compat/prepare.rs` `prepare_video`: a prompt, at most its one start frame of a type the wire names
/// (more is refused, never cut), the params beside the fixed fields (one that names a fixed field is refused).
// NAMES[model-routing]: the port's kinds of call name no video: a video call arrives as an image call.
pub fn openai_prepare_video(request: &SlotRequest, wire_model: &str) -> WireResult<OpenAiPreparedVideo> {
    let prompt = instruction(request);
    if request.kind != CallKind::Image || prompt.trim().is_empty() {
        return Err(invalid("prompt"));
    }
    if references_are_images(request, |media_type| reference_extension(media_type).is_some())? > VIDEO_REFERENCE_SLOTS {
        return Err(invalid("references"));
    }
    let mut fields = BTreeMap::from([("model".to_owned(), json!(wire_model)), ("prompt".to_owned(), json!(prompt))]);
    for (key, value) in params(request)? {
        if fields.contains_key(&key) || key.is_empty() {
            return Err(invalid("param"));
        }
        fields.insert(key, value);
    }
    Ok(OpenAiPreparedVideo { fields })
}

/// The path of an OpenRouter image call after the route's base path (old `endpoint_path` `/api/v1/images`).
pub const OPENROUTER_IMAGES_PATH: &str = "/images";

/// Old `valid_media_type`: only known inline image formats, so no data-URL syntax is injected.
fn openrouter_media_type(value: &str) -> bool {
    matches!(value, "image/png" | "image/jpeg" | "image/webp" | "image/gif")
}

/// Old `openrouter/wire.rs` `build_image_request`: the whole reference set goes, in order (FIX 9322). Not carried
/// (the port's request holds no model row, MW-3): the row's `max_pixels`, `max_references`, `allowed_params`, its
/// prompt templates and its `wire_model`; the instruction is the prompt and the request's model the wire's.
pub fn openrouter_build_image_request(request: &SlotRequest) -> WireResult<WireRequest> {
    let prompt = instruction(request);
    let (width, height, rest) = image_intent(params(request)?)?;
    if prompt.trim().is_empty() || width == 0 || height == 0 {
        return Err(invalid("prompt"));
    }
    references_are_images(request, openrouter_media_type)?;
    inline_answer_only(&rest)?;
    let mut body: Map<String, Value> = rest.into_iter().collect();
    body.insert("model".into(), json!(request.model));
    body.insert("prompt".into(), json!(prompt));
    body.insert("size".into(), json!(format!("{width}x{height}")));
    body.insert("n".into(), json!(1));
    let inputs: Vec<Value> = references(request).filter_map(|(media_type, image)| if let ImageContent::Base64 { data } = image { Some(json!({ "type": "image_url", "image_url": { "url": format!("data:{media_type};base64,{data}") } })) } else { None }).collect();
    if !inputs.is_empty() {
        body.insert("input_references".into(), Value::Array(inputs));
    }
    Ok(WireRequest { method: "POST".into(), path: OPENROUTER_IMAGES_PATH.into(), query: Vec::new(), headers: vec![("content-type".into(), "application/json".into())], body: serde_json::to_vec(&Value::Object(body)).expect("JSON values encode") })
}

/// Old `sniff_media_type`.
pub(crate) fn sniff_media_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else {
        None
    }
}

/// Old `openrouter/wire.rs` `parse_image_response`: exactly one image (a paid-for second is never discarded: the
/// answer is refused), its bytes decoded whole (room taken fallibly, FIX 8615), its type sniffed from them and
/// equal to any type the answer declares. The answer's other fields have no place in the port's answer.
pub fn openrouter_parse_image_response(body: &Value, wire_model: &str) -> WireResult<Vec<Part>> {
    let _ = wire_model;
    let data = body.get("data").and_then(Value::as_array).ok_or_else(|| fail(FailureClass::Empty, "data"))?;
    let [image] = data.as_slice() else { return Err(invalid("images")) };
    let encoded = image.get("b64_json").and_then(Value::as_str).ok_or_else(|| fail(FailureClass::Empty, "b64_json"))?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(encoded.len().div_ceil(4) * 3).map_err(|_| fail(FailureClass::ServerError, "memory"))?;
    STANDARD.decode_vec(encoded, &mut bytes).map_err(|_| invalid("image data"))?;
    if bytes.is_empty() {
        return Err(fail(FailureClass::Empty, "image"));
    }
    let detected = sniff_media_type(&bytes).ok_or_else(|| invalid("image type"))?;
    if image.get("media_type").is_some_and(|declared| declared.as_str() != Some(detected)) {
        return Err(invalid("image type"));
    }
    Ok(vec![Part::Image { media_type: detected.into(), image: ImageContent::Base64 { data: encoded.to_owned() } }])
}

/// Old `openrouter/wire.rs` `classify_image_status`.
pub fn openrouter_classify_image_status(reply: WireReply<'_>) -> Failure {
    let body: Value = serde_json::from_slice(reply.body).unwrap_or(Value::Null);
    let code = body.get("error").and_then(|error| error.get("code").or_else(|| error.get("type"))).and_then(Value::as_str);
    if reply.status == 451 || matches!(code, Some("content_filter" | "content_filtered")) {
        return Failure::of(FailureClass::ContentFiltered);
    }
    if is_limit_status(reply.status, &body) {
        return limit_failure(reply.status, reply.headers, &body);
    }
    Failure::of(match reply.status {
        408 | 504 => FailureClass::Timeout,
        500..=599 => FailureClass::ServerError,
        401 | 403 => FailureClass::Auth,
        _ => FailureClass::InvalidRequest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{Message, Role, Route, limits_not_stated};

    fn request(parts: Vec<Part>, params: &[(&str, &str)]) -> SlotRequest {
        SlotRequest { kind: CallKind::Image, model: "image-stand-in".into(), route: Route { provider: "stand-in".into(), codec: "gemini.image".into(), host: None, base_path: "/v1".into(), login: None }, messages: vec![Message { role: Role::User, parts }], tools: Vec::new(), params: params.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), provider_options: BTreeMap::new(), schema: None, deadline: None, limits: limits_not_stated(), voice: None, raw_controls: Vec::new() }
    }

    fn text(words: &str) -> Part {
        Part::Text { text: words.into(), signature: None }
    }

    fn png() -> Part {
        Part::Image { media_type: "image/png".into(), image: ImageContent::Base64 { data: STANDARD.encode(b"\x89PNG\r\n\x1a\n0000") } }
    }

    /// FIX 8612 and FIX 8614: every reference is checked, however many; a named size is a drawn ratio and a
    /// size class; Gemini's own params win.
    #[test]
    fn fix_8612_every_reference_is_checked_and_a_size_is_drawn() {
        let config = gemini_prepare_image(&request(vec![text("a cat"), png(), png(), png()], &[("size", "\"1920x1080\"")])).expect("prepares").config;
        assert_eq!(config["imageConfig"], json!({ "aspectRatio": "16:9", "imageSize": "2K" }));
        let own = gemini_prepare_image(&request(vec![text("a cat")], &[("size", "\"1920x1080\""), ("aspectRatio", "\"1:1\"")])).expect("prepares").config;
        assert_eq!(own["imageConfig"]["aspectRatio"], json!("1:1"));
        let url = Part::Image { media_type: "image/png".into(), image: ImageContent::Url { url: "https://example.com/a.png".into() } };
        assert!(gemini_prepare_image(&request(vec![text("a cat"), png(), url], &[])).is_err());
        assert!(gemini_prepare_image(&request(vec![text("  ")], &[])).is_err());
    }

    /// The OpenAI fields: the wire's model name, the size, one image; a param that names a fixed field, is no
    /// scalar or names an unknown output format is refused; a reference of a type the wire cannot name is refused.
    /// A video takes at most its one start frame, never cut.
    #[test]
    fn the_openai_fields_are_checked_as_the_old_image_wire_checked_them() {
        let prepared = openai_prepare_image(&request(vec![text("a cat")], &[("quality", "\"high\"")]), "image-wire-name").expect("prepares");
        assert_eq!(prepared.fields["model"], json!("image-wire-name"));
        assert_eq!((prepared.fields["size"].clone(), prepared.fields["n"].clone()), (json!("1024x1024"), json!(1)));
        for params in [[("prompt", "\"other\"")], [("style", "{}")], [("output_format", "\"bmp\"")]] {
            assert!(openai_prepare_image(&request(vec![text("a cat")], &params), "w").is_err());
        }
        let gif = Part::Image { media_type: "image/gif".into(), image: ImageContent::Base64 { data: "AAAA".into() } };
        assert!(openai_prepare_image(&request(vec![text("a cat"), gif], &[]), "w").is_err());
        assert!(openai_prepare_video(&request(vec![text("a cat")], &[("model", "\"x\"")]), "w").is_err());
        let two_frames = request(vec![text("a cat"), png(), png()], &[]);
        assert!(openai_prepare_video(&two_frames, "w").is_err());
    }

    /// The OpenAI and OpenRouter image wires read the image's bytes from the answer itself: a call that asks for
    /// its image as a link would be paid for and then read as empty, so it is refused before it is sent.
    #[test]
    fn a_call_that_asks_for_its_image_as_a_link_is_refused_before_it_is_sent() {
        let linked = request(vec![text("a cat")], &[("response_format", "\"url\"")]);
        let inline = request(vec![text("a cat")], &[("response_format", "\"b64_json\"")]);
        assert_eq!(openrouter_build_image_request(&linked).unwrap_err().class, FailureClass::InvalidRequest);
        assert_eq!(openai_prepare_image(&linked, "w").unwrap_err().class, FailureClass::InvalidRequest);
        assert!(openrouter_build_image_request(&inline).is_ok() && openai_prepare_image(&inline, "w").is_ok());
    }

    /// The OpenRouter answer: exactly one image, its type sniffed and equal to a declared one; the whole reference
    /// set goes, in order (FIX 9322).
    #[test]
    fn fix_9322_an_openrouter_call_sends_every_reference_and_reads_one_image() {
        let built = openrouter_build_image_request(&request(vec![text("a cat"), png(), png()], &[])).expect("builds");
        let body: Value = serde_json::from_slice(&built.body).expect("JSON");
        assert_eq!(body["input_references"].as_array().map(Vec::len), Some(2));
        let one = STANDARD.encode(b"\x89PNG\r\n\x1a\n0000");
        assert!(openrouter_parse_image_response(&json!({ "data": [{ "b64_json": one }] }), "w").is_ok());
        assert!(openrouter_parse_image_response(&json!({ "data": [{ "b64_json": one }, { "b64_json": one }] }), "w").is_err());
        assert!(openrouter_parse_image_response(&json!({ "data": [{ "b64_json": one, "media_type": "image/jpeg" }] }), "w").is_err());
        assert_eq!(openrouter_classify_image_status(WireReply { status: 451, headers: &[], body: b"{}" }).class, FailureClass::ContentFiltered);
    }
}
