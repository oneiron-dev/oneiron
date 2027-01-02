//! Pure validation, bare ASCII host checking, strictly-typed anonymous global payload
//! and request-frame construction, and deterministic pagination cursors.

use crate::forms::{GlobalArgs, LocalArgs};
use core_pack_api::RequestFrame;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::scope::Moment;
use serde::Serialize;

/// Default Oneiron global feedback host when `feedback.global_host` is unset or empty.
pub const DEFAULT_GLOBAL_HOST: &str = "oneiron.dev";
/// Fixed HTTP path for global anonymous feedback submissions.
pub const GLOBAL_PATH: &str = "/feedback";
/// Schema identifier sent in the anonymous JSON claim.
pub const GLOBAL_SCHEMA: &str = "oneiron.feedback.v1";

pub const MAX_CATEGORY_BYTES: usize = 64;
pub const MAX_TITLE_BYTES: usize = 200;
pub const MAX_LOCAL_BODY_BYTES: usize = 32_768;
pub const MAX_GLOBAL_BODY_BYTES: usize = 8_192;
pub const MAX_TAGS: usize = 16;
pub const MAX_TAG_BYTES: usize = 64;
pub const MAX_CONTEXT_BYTES: usize = 8_192;
pub const MAX_ORIGIN_BYTES: usize = 128;
pub const MAX_CLIENT_VERSION_BYTES: usize = 64;
pub const MAX_HOST_BYTES: usize = 253;
pub const MAX_HOST_LABEL_BYTES: usize = 63;

pub const DEFAULT_LIST_LIMIT: usize = 50;
pub const MIN_LIST_LIMIT: usize = 1;
pub const MAX_LIST_LIMIT: usize = 200;

const STORED_ID_BYTES: usize = 33;

/// Validated, normalized local feedback input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckedLocal {
    pub category: String,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
    pub context: Option<String>,
    pub origin: Option<String>,
}

/// Validated, normalized global anonymous feedback input.
///
/// By type construction, carries ONLY the explicit anonymous claim fields and never any
/// vault, actor, person, place, call, machine, setting, or credential data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckedGlobal {
    pub category: String,
    pub title: String,
    pub body: String,
    pub tags: Vec<String>,
    pub client_version: Option<String>,
}

#[derive(Serialize)]
struct AnonymousGlobalPayload<'a> {
    schema: &'static str,
    category: &'a str,
    title: &'a str,
    body: &'a str,
    tags: &'a [String],
    #[serde(skip_serializing_if = "Option::is_none")]
    client_version: Option<&'a str>,
}

fn check_trimmed_required(
    raw: &str,
    max_bytes: usize,
    field: &'static str,
) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{field} must not be empty"));
    }
    if trimmed.len() > max_bytes {
        return Err(format!("{field} exceeds {max_bytes} bytes"));
    }
    Ok(trimmed.to_owned())
}

fn check_tags(raw: Vec<String>) -> Result<Vec<String>, String> {
    if raw.len() > MAX_TAGS {
        return Err(format!("tags exceeds {MAX_TAGS} items"));
    }
    let mut out = Vec::with_capacity(raw.len());
    for tag in raw {
        out.push(check_trimmed_required(&tag, MAX_TAG_BYTES, "tag")?);
    }
    Ok(out)
}

/// Validates and trims [`LocalArgs`].
pub fn validate_local_args(args: LocalArgs) -> Result<CheckedLocal, String> {
    let category = check_trimmed_required(&args.category, MAX_CATEGORY_BYTES, "category")?;
    let title = check_trimmed_required(&args.title, MAX_TITLE_BYTES, "title")?;
    let body = check_trimmed_required(&args.body, MAX_LOCAL_BODY_BYTES, "body")?;
    let tags = check_tags(args.tags)?;
    let context = match args.context {
        None => None,
        Some(ctx) => {
            if ctx.len() > MAX_CONTEXT_BYTES {
                return Err(format!("context exceeds {MAX_CONTEXT_BYTES} bytes"));
            }
            Some(ctx)
        }
    };
    let origin = match args.origin {
        None => None,
        Some(raw) => Some(check_trimmed_required(&raw, MAX_ORIGIN_BYTES, "origin")?),
    };
    Ok(CheckedLocal {
        category,
        title,
        body,
        tags,
        context,
        origin,
    })
}

/// Validates and trims [`GlobalArgs`].
pub fn validate_global_args(args: GlobalArgs) -> Result<CheckedGlobal, String> {
    let category = check_trimmed_required(&args.category, MAX_CATEGORY_BYTES, "category")?;
    let title = check_trimmed_required(&args.title, MAX_TITLE_BYTES, "title")?;
    let body = check_trimmed_required(&args.body, MAX_GLOBAL_BODY_BYTES, "body")?;
    let tags = check_tags(args.tags)?;
    let client_version = match args.client_version {
        None => None,
        Some(raw) => Some(check_trimmed_required(
            &raw,
            MAX_CLIENT_VERSION_BYTES,
            "client_version",
        )?),
    };
    Ok(CheckedGlobal {
        category,
        title,
        body,
        tags,
        client_version,
    })
}

/// Strictly validates a bare ASCII hostname:
/// - length `1..=253`
/// - characters restricted to `[a-z0-9.-]` (no scheme, port, `/`, `@`, whitespace, uppercase, or non-ASCII)
/// - no leading/trailing `.` or `-`, no `..`
/// - each `.`-separated label non-empty, `<= 63` bytes, no leading/trailing `-`
pub fn validate_bare_host(host: &str) -> Result<String, &'static str> {
    if host.is_empty() || host.len() > MAX_HOST_BYTES {
        return Err("feedback.global_host must be 1..=253 bytes");
    }
    if host.starts_with('.')
        || host.ends_with('.')
        || host.starts_with('-')
        || host.ends_with('-')
        || host.contains("..")
    {
        return Err("feedback.global_host has invalid leading/trailing punctuation or '..'");
    }
    if !host
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-')
    {
        return Err(
            "feedback.global_host must contain only bare ASCII hostname characters [a-z0-9.-]",
        );
    }
    for label in host.split('.') {
        if label.is_empty()
            || label.len() > MAX_HOST_LABEL_BYTES
            || label.starts_with('-')
            || label.ends_with('-')
        {
            return Err("feedback.global_host has an invalid hostname label");
        }
    }
    Ok(host.to_owned())
}

/// Resolves the outbound host from `feedback.global_host`.
///
/// Unset, absent, or empty `""` routes to [`DEFAULT_GLOBAL_HOST`]. Any non-empty text is
/// trimmed and validated by [`validate_bare_host`].
pub fn resolve_global_host(setting: Option<&Value>) -> Result<String, &'static str> {
    match setting {
        None | Some(Value::Absent) => Ok(DEFAULT_GLOBAL_HOST.to_owned()),
        Some(Value::Text(raw)) if raw.is_empty() => Ok(DEFAULT_GLOBAL_HOST.to_owned()),
        Some(Value::Text(raw)) => validate_bare_host(raw.trim()),
        Some(_) => Err("feedback.global_host must be a text setting"),
    }
}

/// Encodes the strict anonymous JSON claim for `POST /feedback`.
///
/// Contains ONLY `schema`, `category`, `title`, `body`, `tags`, and optional `client_version`.
pub fn build_anonymous_payload(checked: &CheckedGlobal) -> Vec<u8> {
    let payload = AnonymousGlobalPayload {
        schema: GLOBAL_SCHEMA,
        category: &checked.category,
        title: &checked.title,
        body: &checked.body,
        tags: &checked.tags,
        client_version: checked.client_version.as_deref(),
    };
    serde_json::to_vec(&payload).expect("anonymous feedback payload serializes to JSON")
}

/// Builds the exact anonymous [`RequestFrame`] for `POST /feedback`.
///
/// Sets `login: None`, `look_up: None`, empty `query`, and only `content-type` / `accept`
/// JSON headers — never any credential or vault/actor/place/machine identity metadata.
pub fn build_global_request_frame(host: String, checked: &CheckedGlobal) -> RequestFrame {
    RequestFrame {
        host,
        method: "POST".to_owned(),
        path: GLOBAL_PATH.to_owned(),
        query: Vec::new(),
        headers: vec![
            ("content-type".to_owned(), "application/json".to_owned()),
            ("accept".to_owned(), "application/json".to_owned()),
        ],
        body: build_anonymous_payload(checked),
        login: None,
        look_up: None,
    }
}

/// Clamps `ListArgs::limit` to `1..=200` with default `50`.
pub fn clamp_limit(limit: Option<u32>) -> usize {
    match limit {
        None => DEFAULT_LIST_LIMIT,
        Some(n) => (n as usize).clamp(MIN_LIST_LIMIT, MAX_LIST_LIMIT),
    }
}

/// Encodes a deterministic pagination cursor for `(created_at, item)`.
pub fn encode_cursor(created_at: Moment, item: Id) -> String {
    format!("{}:{}", created_at.0, item.to_hex())
}

/// Decodes a cursor produced by [`encode_cursor`].
pub fn decode_cursor(raw: &str) -> Option<(Moment, Id)> {
    let (ms, hex_id) = raw.split_once(':')?;
    let moment = Moment(ms.parse::<u64>().ok()?);
    let bytes = hex::decode::<STORED_ID_BYTES>(hex_id)?;
    let id = Id::from_stored(&bytes)?;
    Some((moment, id))
}
