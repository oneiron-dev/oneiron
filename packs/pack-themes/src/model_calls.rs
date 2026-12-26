//! Pure helpers for `themes.paint`, `themes.can_paint`, `themes.draft`, and `themes.can_draft`,
//! plus postcard wire shapes matching `pack-artifacts` (`artifacts.read` and `artifacts.upload`).

use crate::forms::{DraftKey, Look, ThemeDraft};
use crate::words;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::store::{BlobHash, RowKey};
use forms_artifacts::VersionAsked;
use forms_model_call::{Bind, CallAnswered, Finish, ImageContent, Part};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

/// Postcard wire shape of `artifacts.read`'s input (`pack-artifacts/src/forms.rs::ReadAsked`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ArtifactReadAsked {
    pub artifact: RowKey,
    pub version: Option<u64>,
    pub from: u64,
    pub len: Option<u64>,
}

/// Postcard wire shape of `artifacts.read`'s output (`pack-artifacts/src/forms.rs::BytesRead`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ArtifactBytesRead {
    pub version: u64,
    pub hash: BlobHash,
    pub total: u64,
    pub name: String,
    pub media_type: String,
    pub bytes: Vec<u8>,
}

/// Postcard wire shape of `artifacts.upload`'s input (`pack-artifacts/src/forms.rs::Upload`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ArtifactUpload {
    pub file: Option<Id>,
    pub name: String,
    pub media_type: String,
    pub bytes: Vec<u8>,
    pub fork_from: Option<u64>,
    pub made_from: Option<VersionAsked>,
}

/// Postcard wire shape of `artifacts.upload`'s output (`pack-artifacts/src/forms.rs::Uploaded`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ArtifactUploaded {
    pub file: Id,
    pub version: u64,
    pub hash: BlobHash,
    pub bytes: u64,
    pub new_version: bool,
}

/// Parses a `themes.paint.bind` or `themes.draft.bind` Setting value into a [`Bind`].
///
/// Accepts `"role:<name>"`, `"purpose:<name>"`, or a bare `"<name>"` (meaning [`Bind::Role`]).
pub(crate) fn parse_bind(raw: &str) -> Result<Bind, Refusal> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(Refusal::new(
            words::INPUT_UNREADABLE,
            "the bind Setting must name a non-empty role or purpose",
        ));
    }
    if let Some(role) = trimmed.strip_prefix("role:") {
        let role = role.trim();
        if role.is_empty() {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                "role: bind Setting must name a non-empty role",
            ));
        }
        return Ok(Bind::Role(role.to_owned()));
    }
    if let Some(purpose) = trimmed.strip_prefix("purpose:") {
        let purpose = purpose.trim();
        if purpose.is_empty() {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                "purpose: bind Setting must name a non-empty purpose",
            ));
        }
        return Ok(Bind::Purpose(purpose.to_owned()));
    }
    if trimmed.contains(':') {
        return Err(Refusal::new(
            words::INPUT_UNREADABLE,
            format!(
                "unknown bind prefix in {trimmed:?}; use role:<name>, purpose:<name> or a role name"
            ),
        ));
    }
    Ok(Bind::Role(trimmed.to_owned()))
}

/// Builds the ordered message parts for `model.image`: the theme's `style` verbatim, then the
/// caller's `words` verbatim, and optionally the reference picture as inline base64 bytes.
pub(crate) fn paint_prompt_parts(
    style: &str,
    words_in: &str,
    reference: Option<(String, Vec<u8>)>,
) -> Result<Vec<Part>, Refusal> {
    if style.trim().is_empty() && words_in.trim().is_empty() {
        return Err(Refusal::new(
            words::INPUT_UNREADABLE,
            "themes.paint requires non-empty style or words",
        ));
    }
    let mut parts = Vec::with_capacity(3);
    if !style.is_empty() {
        parts.push(Part::Text {
            text: style.to_owned(),
            signature: None,
        });
    }
    if !words_in.is_empty() {
        parts.push(Part::Text {
            text: words_in.to_owned(),
            signature: None,
        });
    }
    if let Some((media_type, bytes)) = reference {
        parts.push(Part::Image {
            media_type,
            image: ImageContent::Base64 {
                data: STANDARD.encode(&bytes),
            },
        });
    }
    Ok(parts)
}

/// Returns the normalized MIME type without parameters when it is a valid `image/*` media type.
pub(crate) fn normalized_image_media_type(media_type: &str) -> Option<String> {
    let base = media_type.split(';').next()?.trim();
    let bytes = base.as_bytes();
    if bytes.len() <= 6 || bytes.len() > 64 || !bytes[..6].eq_ignore_ascii_case(b"image/") {
        return None;
    }
    let valid = bytes[6..]
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'+'));
    valid.then(|| base.to_ascii_lowercase())
}

/// File extension chosen for a painted image's uploaded artifact file.
pub(crate) fn image_extension(media_type: &str) -> &'static str {
    match normalized_image_media_type(media_type).as_deref() {
        Some("image/png") => "png",
        Some("image/jpeg" | "image/jpg") => "jpg",
        Some("image/webp") => "webp",
        Some("image/gif") => "gif",
        Some("image/avif") => "avif",
        _ => "img",
    }
}

/// Safe artifact filename for a painted avatar picture.
pub(crate) fn painted_file_name(label: &str, media_type: &str) -> String {
    let mut stem = String::new();
    let mut prev_dash = false;
    for ch in label.chars() {
        if stem.len() >= 48 {
            break;
        }
        if ch.is_ascii_alphanumeric() || ch == '_' {
            stem.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !stem.is_empty() {
            stem.push('-');
            prev_dash = true;
        }
    }
    let stem = stem.trim_end_matches('-');
    let stem = if stem.is_empty() { "avatar" } else { stem };
    format!("{stem}.{}", image_extension(media_type))
}

fn paint_unreadable(why: impl Into<String>) -> Refusal {
    Refusal::new(words::PAINT_UNREADABLE, why.into())
}

/// Extracts the single inline image's `(media_type, bytes)` from a `model.image` answer.
///
/// Refuses URL-only answers (nothing is fetched outside the route's wire pack), empty or invalid
/// base64, non-image media types, non-`Stop` finishes, partial failures, and answers carrying 0 or
/// more than 1 image part.
pub(crate) fn extract_painted_image(answered: &CallAnswered) -> Result<(String, Vec<u8>), Refusal> {
    if answered.finish != Finish::Stop {
        return Err(paint_unreadable(format!(
            "the image model did not finish normally ({:?})",
            answered.finish
        )));
    }
    if answered.partial.is_some() {
        return Err(paint_unreadable(
            "the image model reported a partial failure",
        ));
    }
    let images: Vec<(&str, &ImageContent)> = answered
        .parts
        .iter()
        .filter_map(|part| match part {
            Part::Image { media_type, image } => Some((media_type.as_str(), image)),
            _ => None,
        })
        .collect();
    let [(media_type, image)] = images.as_slice() else {
        return Err(paint_unreadable(format!(
            "one paint expects one image, and the model answered with {}",
            images.len()
        )));
    };
    let mime = normalized_image_media_type(media_type).ok_or_else(|| {
        paint_unreadable(format!(
            "the image model answered with a non-image media type ({media_type:?})"
        ))
    })?;
    let ImageContent::Base64 { data } = image else {
        return Err(paint_unreadable(
            "the image model answered with a URL; a picture is kept as inline bytes, never fetched",
        ));
    };
    let bytes = STANDARD
        .decode(data.as_bytes())
        .map_err(|_| paint_unreadable("the image model's base64 bytes could not be decoded"))?;
    if bytes.is_empty() {
        return Err(paint_unreadable(
            "the image model returned zero image bytes",
        ));
    }
    Ok((mime, bytes))
}

/// JSON Schema passed to `model.generate` for `themes.draft`, using only the keywords checked by
/// `pack-model-routing`'s `schema_fit::KEYWORDS`.
pub(crate) fn draft_reply_schema() -> String {
    json!({
        "type": "object",
        "required": ["name", "look", "style"],
        "properties": {
            "name": { "type": "string" },
            "look": {
                "type": "object",
                "additionalProperties": { "type": "string" }
            },
            "style": { "type": "string" }
        },
        "additionalProperties": false
    })
    .to_string()
}

/// Builds the user payload sent to `model.generate` for `themes.draft`.
///
/// Carries strictly `words`, `keys`, and (when starting from a readable theme) that theme's `look`
/// and `style` alone — never its id, name, maker, place, or avatars.
pub(crate) fn draft_request_json(
    words_in: &str,
    keys: &[DraftKey],
    from: Option<(&Look, &str)>,
) -> String {
    let mut obj = Map::new();
    obj.insert("words".to_owned(), Value::String(words_in.to_owned()));
    let key_entries: Vec<Value> = keys
        .iter()
        .map(|k| json!({ "key": k.key, "about": k.about }))
        .collect();
    obj.insert("keys".to_owned(), Value::Array(key_entries));
    if let Some((look, style)) = from {
        obj.insert("from".to_owned(), json!({ "look": look, "style": style }));
    }
    Value::Object(obj).to_string()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDraftReply {
    name: String,
    look: Look,
    style: String,
}

fn draft_unreadable(why: impl Into<String>) -> Refusal {
    Refusal::new(words::DRAFT_UNREADABLE, why.into())
}

/// Parses a `model.generate` answer into a [`ThemeDraft`], retaining only keys from `handed_keys`
/// and dropping any key the model invented. Refuses anything that does not strictly read as the
/// `{name, look, style}` form with `themes.draft_unreadable`; nothing is guessed.
pub(crate) fn parse_draft_reply(
    answered: &CallAnswered,
    handed_keys: &[DraftKey],
) -> Result<ThemeDraft, Refusal> {
    if answered.finish != Finish::Stop {
        return Err(draft_unreadable(format!(
            "the text model did not finish normally ({:?})",
            answered.finish
        )));
    }
    if answered.partial.is_some() {
        return Err(draft_unreadable(
            "the text model reported a partial failure",
        ));
    }
    let text: String = answered
        .parts
        .iter()
        .filter_map(|part| match part {
            Part::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let parsed: RawDraftReply = serde_json::from_str(text.trim()).map_err(|_| {
        draft_unreadable("the text model's reply did not parse as {name, look, style} JSON")
    })?;
    let allowed: BTreeSet<&str> = handed_keys.iter().map(|k| k.key.as_str()).collect();
    let look: Look = parsed
        .look
        .into_iter()
        .filter(|(k, _)| allowed.contains(k.as_str()))
        .collect();
    Ok(ThemeDraft {
        name: parsed.name,
        look,
        style: parsed.style,
    })
}
