//! Binary media derivative HTTP endpoint (`GET` / `HEAD /media/v1/artifacts/<blob_hash_hex>`):
//! - Streams raw binary image/artifact bytes directly to the socket (zero JSON integer-array
//!   encoding, zero base64 JSON bloat on cache hits).
//! - Enforces fresh per-request Bearer introspection, issuer-qualified enrolled seat binding, AND
//!   live Gate authorization (`artifacts.read` with `encoding = "media_ref"`, verifying constant-time
//!   BLAKE3 content-hash match) BEFORE returning `304 Not Modified` or streaming cached bytes.
//! - Supports RFC 9110 `Accept` content negotiation (`image/avif`, `image/webp`, original fallback),
//!   explicit query overrides (`variant`, `format`, `w`, `h`, `q`, `artifact`, `version`), strong
//!   immutable `ETag`, `If-None-Match` -> `304 Not Modified`, `Vary: Accept, Authorization`,
//!   `X-Content-Type-Options: nosniff`, and `Cache-Control: private, max-age=31536000, immutable`.
//!
//! Binary uploads (`POST /media/v1/artifacts`, `/media/v1/uploads`) are in [`uploads`].

mod uploads;

pub use uploads::{
    MAX_MEDIA_UPLOAD_BYTES, MEDIA_ARTIFACTS_UPLOAD_PATH, MEDIA_UPLOADS_PATH, MEDIA_UPLOADS_PREFIX,
};
pub(super) use uploads::{UploadRequest, UploadRoute, route_upload};

use super::access::{Access, AdmittedSeat, Configured, Denied, bind_seat, trim_ows, verify_token};
use super::routes::{Headers, parse_bearer, parse_quality};
use super::{ResponseBody, WireRequest, WireResponse};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STD};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Path prefix for content-addressed binary artifact media delivery.
pub const MEDIA_ARTIFACTS_PREFIX: &str = "/media/v1/artifacts/";

/// Derivative cache version used by the default media resolver.
pub const DEFAULT_MEDIA_CACHE_VERSION: u32 = 2;

const MAX_DIM_QUERY: u32 = 8_192;
const MAX_SOURCE_BLOB_BYTES: u64 = 32 * 1024 * 1024;
const SOURCE_READ_CHUNK_BYTES: u64 = 4 * 1024 * 1024;
const LIST_SCAN_LIMIT: u32 = 256;

/// Target wire format for a media derivative.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MediaFormat {
    Webp,
    Avif,
    Original,
}

impl MediaFormat {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Webp => "webp",
            Self::Avif => "avif",
            Self::Original => "original",
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Webp => "webp",
            Self::Avif => "avif",
            Self::Original => "bin",
        }
    }

    pub fn mime_type(self, original_mime: &str) -> &str {
        match self {
            Self::Webp => "image/webp",
            Self::Avif => "image/avif",
            Self::Original => original_mime,
        }
    }
}

/// Target size variant for a media derivative.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MediaVariant {
    Thumb,
    Preview,
    Full,
}

impl MediaVariant {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Thumb => "thumb",
            Self::Preview => "preview",
            Self::Full => "full",
        }
    }

    pub const fn default_max_width(self) -> Option<u32> {
        match self {
            Self::Thumb => Some(320),
            Self::Preview => Some(1280),
            Self::Full => None,
        }
    }

    pub const fn default_max_height(self) -> Option<u32> {
        match self {
            Self::Thumb => Some(320),
            Self::Preview => Some(1280),
            Self::Full => None,
        }
    }

    pub const fn default_quality(self) -> u8 {
        match self {
            Self::Thumb => 75,
            Self::Preview => 82,
            Self::Full => 90,
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        if raw.eq_ignore_ascii_case("thumb") {
            Some(Self::Thumb)
        } else if raw.eq_ignore_ascii_case("preview") {
            Some(Self::Preview)
        } else if raw.eq_ignore_ascii_case("full") {
            Some(Self::Full)
        } else {
            None
        }
    }
}

/// Parameters for resolving one Gate-authorized binary media derivative.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaRequest {
    pub blob_hash: [u8; 32],
    pub blob_hash_hex: String,
    pub source_mime: String,
    pub variant: MediaVariant,
    pub format: MediaFormat,
    /// True when the caller explicitly passed `?format=webp|avif|original` instead of `auto`.
    pub explicit_format: bool,
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
    pub quality: u8,
    pub accept_webp: bool,
    pub accept_avif: bool,
    pub accept_original: bool,
}

/// One resolved binary media derivative ready for raw HTTP streaming.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedMedia {
    pub bytes: Vec<u8>,
    pub content_type: String,
    pub etag: String,
    pub format: MediaFormat,
    pub cache_hit: bool,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// Errors returned by [`MediaResolver`] or source loading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaError {
    UnsupportedFormat,
    InvalidMedia(String),
    SourceTooLarge(u64),
    AccessDenied,
    NotFound,
    Io(String),
}

/// Host-supplied server-side media transcoder and content-addressed binary derivative cache.
///
/// SECURITY INVARIANT: [`MediaResolver`] is called ONLY AFTER [`route_media`] has verified:
/// 1. Fresh Bearer token introspection (`verify_token`);
/// 2. Issuer-qualified enrolled keyed seat binding (`bind_seat`);
/// 3. Live Gate read visibility for this exact `blob_hash` as that seat (`artifacts.read`).
pub trait MediaResolver: Send + Sync {
    /// Resolve (or transcode + cache) the derivative for `req`. On a cache miss, `fetch_source`
    /// loads the Gate-authorized original blob bytes and verifies their BLAKE3 content hash.
    fn resolve(
        &self,
        req: &MediaRequest,
        fetch_source: &mut dyn FnMut() -> Result<Vec<u8>, MediaError>,
    ) -> Result<ResolvedMedia, MediaError>;

    /// Fast metadata-only ETag computation matching what [`Self::resolve`] would produce, enabling
    /// instant `304 Not Modified` responses without loading cached bytes from disk or RAM.
    fn peek_etag(&self, req: &MediaRequest) -> Option<String> {
        Some(canonical_etag(req))
    }
}

/// Compute the strong immutable ETag matching `forms_artifacts::MediaDerivativeSpec::etag`.
pub fn canonical_etag(req: &MediaRequest) -> String {
    canonical_etag_parts(
        &req.blob_hash_hex,
        req.variant,
        req.format,
        req.max_width,
        req.max_height,
        req.quality,
    )
}

/// Format a strong immutable ETag from explicit derivative parameters.
pub fn canonical_etag_parts(
    blob_hash_hex: &str,
    variant: MediaVariant,
    format: MediaFormat,
    max_width: Option<u32>,
    max_height: Option<u32>,
    quality: u8,
) -> String {
    canonical_etag_parts_versioned(
        blob_hash_hex,
        variant,
        format,
        max_width,
        max_height,
        quality,
        DEFAULT_MEDIA_CACHE_VERSION,
    )
}

/// Derivatives vary by encoder version. Unmodified originals do not.
pub fn canonical_etag_parts_versioned(
    blob_hash_hex: &str,
    variant: MediaVariant,
    format: MediaFormat,
    max_width: Option<u32>,
    max_height: Option<u32>,
    quality: u8,
    cache_version: u32,
) -> String {
    if variant == MediaVariant::Full
        && format == MediaFormat::Original
        && max_width.is_none()
        && max_height.is_none()
    {
        format!("\"blake3:{blob_hash_hex}:full:original\"")
    } else {
        let w = max_width.unwrap_or(0);
        let h = max_height.unwrap_or(0);
        format!(
            "\"blake3:{blob_hash_hex}:{}:{}:w{w}:h{h}:q{quality}:v{cache_version}\"",
            variant.as_str(),
            format.as_str(),
        )
    }
}

/// Extract `<blob_hash_hex>` if `path` matches `/media/v1/artifacts/<segment>`.
pub(super) fn strip_media_artifact_path(path: &str) -> Option<&str> {
    let tail = path.strip_prefix(MEDIA_ARTIFACTS_PREFIX)?;
    if tail.is_empty() || tail.contains('/') {
        return None;
    }
    Some(tail)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FormatOverride {
    Auto,
    Explicit(MediaFormat),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ArtifactSelector {
    table: String,
    key: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MediaQuery {
    variant: MediaVariant,
    format: FormatOverride,
    max_width: Option<u32>,
    max_height: Option<u32>,
    quality: Option<u8>,
    artifact: Option<ArtifactSelector>,
    version: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Negotiated {
    format: MediaFormat,
    explicit: bool,
    accept_webp: bool,
    accept_avif: bool,
    accept_original: bool,
}

struct AuthorizedArtifact {
    artifact_json: Value,
    version: u64,
    blob_hash: [u8; 32],
    source_mime: String,
    total_bytes: u64,
}

/// Route and serve `GET` / `HEAD /media/v1/artifacts/<blob_hash_hex>`.
pub(super) fn route_media(
    host: &Configured<'_>,
    request: WireRequest<'_>,
    blob_hex: &str,
    query: Option<&str>,
    headers: &Headers<'_>,
    now: u64,
    access: &mut dyn Access,
) -> Result<WireResponse, Denied> {
    let is_head = match request.method {
        "GET" => false,
        "HEAD" => true,
        _ => return Err(Denied::MethodNotAllowed("GET, HEAD")),
    };
    if !request.body.is_empty() {
        return Err(Denied::BadRequest);
    }
    let blob_hash = parse_lower_hex_32(blob_hex).ok_or(Denied::BadRequest)?;
    let params = parse_media_query(query)?;

    let bearer_raw = headers.authorization.ok_or(Denied::Unauthorized {
        invalid_token: false,
    })?;
    let bearer = parse_bearer(bearer_raw)?;
    let token = verify_token(host, bearer, now, access)?;
    // Media URLs never override the place selected by this bearer’s consent.
    if !access.select_place(None) {
        return Err(Denied::AccessDenied);
    }

    // Acquire the optional shared MediaResolver BEFORE mutably borrowing `access` for seat binding.
    let resolver = access.media_resolver();
    let seat = bind_seat(host, &token, access)?;

    // SECURITY INVARIANT: ALWAYS perform live Gate authorization for this authenticated seat and
    // exact BLAKE3 content hash BEFORE touching the cache or answering `304 Not Modified`.
    let verified =
        authorize_seat_for_blob(&seat, blob_hash, params.artifact.as_ref(), params.version)?;

    if verified.total_bytes > MAX_SOURCE_BLOB_BYTES {
        return Err(Denied::PayloadTooLarge);
    }
    let source_mime = sanitize_mime(&verified.source_mime);
    let negotiated = negotiate_format(params.format, &headers.accept, &source_mime)?;
    let max_width = params
        .max_width
        .or_else(|| params.variant.default_max_width());
    let max_height = params
        .max_height
        .or_else(|| params.variant.default_max_height());
    let quality = params
        .quality
        .unwrap_or_else(|| params.variant.default_quality());

    let media_req = MediaRequest {
        blob_hash,
        blob_hash_hex: blob_hex.to_string(),
        source_mime,
        variant: params.variant,
        format: negotiated.format,
        explicit_format: negotiated.explicit,
        max_width,
        max_height,
        quality,
        accept_webp: negotiated.accept_webp,
        accept_avif: negotiated.accept_avif,
        accept_original: negotiated.accept_original,
    };

    let mut fetch_source = || fetch_authorized_blob_bytes(&seat, &verified);
    let resolved = if let Some(resolver) = resolver {
        if !headers.if_none_match.is_empty()
            && let Some(etag) = resolver.peek_etag(&media_req)
            && if_none_match_matches(&headers.if_none_match, &etag)
        {
            return Ok(not_modified_response(&etag));
        }
        resolver
            .resolve(&media_req, &mut fetch_source)
            .map_err(map_media_error)?
    } else {
        let mut original = passthrough_metadata(&media_req)?;
        if if_none_match_matches(&headers.if_none_match, &original.etag) {
            return Ok(not_modified_response(&original.etag));
        }
        original.bytes = fetch_source().map_err(map_media_error)?;
        original
    };

    // The actual derivative can differ from the requested one in auto mode.
    if if_none_match_matches(&headers.if_none_match, &resolved.etag) {
        return Ok(not_modified_response(&resolved.etag));
    }
    Ok(binary_media_response(
        resolved,
        media_req.source_mime,
        is_head,
    ))
}

fn passthrough_metadata(req: &MediaRequest) -> Result<ResolvedMedia, Denied> {
    if !req.accept_original {
        return Err(Denied::NotAcceptable);
    }
    let format = if req.format.mime_type(&req.source_mime) == req.source_mime {
        req.format
    } else if req.explicit_format {
        return Err(Denied::NotAcceptable);
    } else {
        MediaFormat::Original
    };
    let etag = canonical_etag_parts(
        &req.blob_hash_hex,
        MediaVariant::Full,
        format,
        None,
        None,
        req.quality,
    );
    Ok(ResolvedMedia {
        bytes: Vec::new(),
        content_type: req.source_mime.clone(),
        etag,
        format,
        cache_hit: false,
        width: None,
        height: None,
    })
}

fn map_media_error(err: MediaError) -> Denied {
    match err {
        MediaError::UnsupportedFormat => Denied::NotAcceptable,
        MediaError::InvalidMedia(_) => Denied::UnsupportedMediaType,
        MediaError::SourceTooLarge(_) => Denied::PayloadTooLarge,
        MediaError::AccessDenied => Denied::AccessDenied,
        MediaError::NotFound => Denied::NotFound,
        MediaError::Io(_) => Denied::InternalError,
    }
}

fn binary_media_response(
    resolved: ResolvedMedia,
    source_mime: String,
    is_head: bool,
) -> WireResponse {
    let content_len = resolved.bytes.len();
    // Original bytes always carry this artifact's sanitized label, not a shared resolver's guess.
    let content_type = if resolved.format == MediaFormat::Original {
        source_mime
    } else {
        sanitize_mime(&resolved.content_type)
    };
    let headers = vec![
        ("Content-Type".to_string(), content_type),
        ("Content-Length".to_string(), content_len.to_string()),
        ("ETag".to_string(), resolved.etag),
        (
            "Cache-Control".to_string(),
            "private, max-age=31536000, immutable".to_string(),
        ),
        ("Vary".to_string(), "Accept, Authorization".to_string()),
        ("X-Content-Type-Options".to_string(), "nosniff".to_string()),
        (
            "Content-Security-Policy".to_string(),
            "default-src 'none'; sandbox".to_string(),
        ),
        (
            "X-Media-Cache".to_string(),
            if resolved.cache_hit { "HIT" } else { "MISS" }.to_string(),
        ),
    ];
    let body = if is_head {
        ResponseBody::Bytes(Vec::new())
    } else {
        ResponseBody::Bytes(resolved.bytes)
    };
    WireResponse {
        status: 200,
        headers,
        body,
    }
}

fn not_modified_response(etag: &str) -> WireResponse {
    WireResponse {
        status: 304,
        headers: vec![
            ("ETag".to_string(), etag.to_string()),
            (
                "Cache-Control".to_string(),
                "private, max-age=31536000, immutable".to_string(),
            ),
            ("Vary".to_string(), "Accept, Authorization".to_string()),
            ("X-Content-Type-Options".to_string(), "nosniff".to_string()),
        ],
        body: ResponseBody::Bytes(Vec::new()),
    }
}

/// Live Gate authorization via the seat's enrolled key at its bound place.
fn authorize_seat_for_blob(
    seat: &AdmittedSeat<'_>,
    requested_hash: [u8; 32],
    selector: Option<&ArtifactSelector>,
    version: Option<u64>,
) -> Result<AuthorizedArtifact, Denied> {
    authorize_seat_for_blob_paged(seat, requested_hash, selector, version, LIST_SCAN_LIMIT)
}

fn authorize_seat_for_blob_paged(
    seat: &AdmittedSeat<'_>,
    requested_hash: [u8; 32],
    selector: Option<&ArtifactSelector>,
    version: Option<u64>,
    page_size: u32,
) -> Result<AuthorizedArtifact, Denied> {
    if let Some(artifact_sel) = selector {
        let artifact_json = json!({
            "table": artifact_sel.table.as_str(),
            "key": artifact_sel.key.as_slice(),
        });
        return verify_artifact_via_gate(seat, artifact_json, version, requested_hash);
    }

    let mut after = Value::Null;
    loop {
        let list_raw = seat
            .call_verb(
                "artifacts.list",
                json!({ "after": after, "count": page_size }),
            )
            .map_err(|_| Denied::InternalError)?;
        let list_out = classify_door_answer(list_raw)?;
        let files = list_out.as_array().ok_or(Denied::NotFound)?;
        let mut last_file = None;
        for entry in files {
            let Some(file) = entry.get("file").and_then(Value::as_str) else {
                continue;
            };
            let Some(key) = decode_lower_hex_vec(file) else {
                continue;
            };
            // Even a page of entirely archived files moves the list cursor forward.
            last_file = Some(file);
            if entry.get("head") == Some(&Value::Null) {
                continue;
            }
            let artifact = json!({ "table": "memory.entity", "key": key });
            if let Some(verified) =
                authorize_matching_version(seat, artifact, version, requested_hash)?
            {
                return Ok(verified);
            }
        }
        let Some(next_after) = last_file else { break };
        if files.len() < page_size as usize || after == next_after {
            break;
        }
        after = Value::String(next_after.to_owned());
    }
    Err(Denied::NotFound)
}

fn authorize_matching_version(
    seat: &AdmittedSeat<'_>,
    artifact: Value,
    version: Option<u64>,
    requested_hash: [u8; 32],
) -> Result<Option<AuthorizedArtifact>, Denied> {
    let raw = seat
        .call_verb("artifacts.versions", json!({ "artifact": &artifact }))
        .map_err(|_| Denied::InternalError)?;
    let Ok(Value::Array(versions)) = classify_door_answer(raw) else {
        return Ok(None);
    };
    for ver in versions.iter().rev() {
        let Some(number) = ver.get("number").and_then(Value::as_u64) else {
            continue;
        };
        if ver.get("archived").and_then(Value::as_bool) == Some(true)
            || version.is_some_and(|want| want != number)
        {
            continue;
        }
        let Some(hash) = ver.get("hash").and_then(parse_blob_hash_value) else {
            continue;
        };
        if ct_eq_32(&hash, &requested_hash) {
            // A matching list entry is not a read grant. Recheck this exact version live.
            match verify_artifact_via_gate(seat, artifact.clone(), Some(number), requested_hash) {
                Ok(verified) => return Ok(Some(verified)),
                Err(Denied::NotFound | Denied::AccessDenied) => continue,
                Err(err) => return Err(err),
            }
        }
    }
    Ok(None)
}

fn verify_artifact_via_gate(
    seat: &AdmittedSeat<'_>,
    artifact_json: Value,
    version: Option<u64>,
    requested_hash: [u8; 32],
) -> Result<AuthorizedArtifact, Denied> {
    let raw = seat
        .call_verb(
            "artifacts.read",
            json!({
                "artifact": &artifact_json,
                "version": version,
                "from": 0,
                "len": 0,
                "encoding": "media_ref",
            }),
        )
        .map_err(|_| Denied::InternalError)?;
    let output = classify_door_answer(raw)?;
    let actual_hash = output
        .get("hash")
        .and_then(parse_blob_hash_value)
        .or_else(|| {
            output
                .pointer("/media_ref/blob_hash")
                .and_then(parse_blob_hash_value)
        })
        .ok_or(Denied::InternalError)?;
    if !ct_eq_32(&actual_hash, &requested_hash) {
        return Err(Denied::NotFound);
    }
    let resolved_version = output
        .get("version")
        .and_then(Value::as_u64)
        .ok_or(Denied::InternalError)?;
    if version.is_some_and(|v| v != resolved_version) {
        return Err(Denied::NotFound);
    }
    let total_bytes = output
        .get("total")
        .and_then(Value::as_u64)
        .ok_or(Denied::InternalError)?;
    let source_mime = output
        .pointer("/media_ref/mime")
        .and_then(Value::as_str)
        .or_else(|| output.get("media_type").and_then(Value::as_str))
        .unwrap_or("application/octet-stream")
        .to_string();
    Ok(AuthorizedArtifact {
        artifact_json,
        version: resolved_version,
        blob_hash: actual_hash,
        source_mime,
        total_bytes,
    })
}

/// Fetch original artifact bytes on a cache miss through the SAME Gate-admitted seat using
/// `encoding: "base64"` (avoiding 3.57x JSON integer arrays) in bounded chunks and verifying the
/// full BLAKE3 content hash in constant time.
fn fetch_authorized_blob_bytes(
    seat: &AdmittedSeat<'_>,
    verified: &AuthorizedArtifact,
) -> Result<Vec<u8>, MediaError> {
    let total = verified.total_bytes as usize;
    let mut out = Vec::with_capacity(total);
    let mut offset = 0u64;
    loop {
        let want = (verified.total_bytes - offset).min(SOURCE_READ_CHUNK_BYTES);
        let raw = seat
            .call_verb(
                "artifacts.read",
                json!({
                    "artifact": &verified.artifact_json,
                    "version": verified.version,
                    "from": offset,
                    "len": want,
                    "encoding": "base64",
                }),
            )
            .map_err(|e| MediaError::Io(e.to_string()))?;
        let output = classify_door_answer(raw).map_err(|denied| match denied {
            Denied::AccessDenied => MediaError::AccessDenied,
            Denied::NotFound => MediaError::NotFound,
            _ => MediaError::Io("gate refused source read".into()),
        })?;
        let chunk = if let Some(b64) = output.get("bytes_b64").and_then(Value::as_str) {
            BASE64_STD
                .decode(b64)
                .map_err(|e| MediaError::Io(format!("invalid base64 from door: {e}")))?
        } else if let Some(arr) = output.get("bytes").and_then(Value::as_array) {
            let mut buf = Vec::with_capacity(arr.len());
            for v in arr {
                let b = v
                    .as_u64()
                    .and_then(|n| u8::try_from(n).ok())
                    .ok_or_else(|| MediaError::Io("invalid byte entry from door".into()))?;
                buf.push(b);
            }
            buf
        } else {
            return Err(MediaError::Io(
                "door returned neither bytes_b64 nor bytes".into(),
            ));
        };
        let got = chunk.len() as u64;
        out.extend_from_slice(&chunk);
        offset += got;
        if offset >= verified.total_bytes || got == 0 {
            break;
        }
    }
    if out.len() as u64 != verified.total_bytes {
        return Err(MediaError::Io("truncated blob read from door".into()));
    }
    let digest = blake3::hash(&out);
    if !ct_eq_32(digest.as_bytes(), &verified.blob_hash) {
        return Err(MediaError::NotFound);
    }
    Ok(out)
}

fn classify_door_answer(mut answer: Value) -> Result<Value, Denied> {
    if let Some(error) = answer.get("error") {
        let word = error.pointer("/data/word").and_then(Value::as_str);
        return Err(match word {
            Some("gate.not_granted") => Denied::AccessDenied,
            Some("artifacts.no_such_artifact" | "artifacts.no_such_version") => Denied::NotFound,
            _ => Denied::AccessDenied,
        });
    }
    let status = answer.pointer("/result/answer").and_then(Value::as_str);
    match status {
        Some("done") => answer
            .pointer_mut("/result/output")
            .map(Value::take)
            .ok_or(Denied::InternalError),
        Some("refused") => {
            let word = answer.pointer("/result/word").and_then(Value::as_str);
            Err(match word {
                Some("gate.not_granted") => Denied::AccessDenied,
                Some("artifacts.no_such_artifact" | "artifacts.no_such_version") => {
                    Denied::NotFound
                }
                _ => Denied::AccessDenied,
            })
        }
        _ => Err(Denied::AccessDenied),
    }
}

fn parse_media_query(query: Option<&str>) -> Result<MediaQuery, Denied> {
    let mut variant = MediaVariant::Full;
    let mut format = FormatOverride::Auto;
    let mut max_width: Option<u32> = None;
    let mut max_height: Option<u32> = None;
    let mut quality: Option<u8> = None;
    let mut artifact: Option<ArtifactSelector> = None;
    let mut version: Option<u64> = None;
    let mut seen_keys = BTreeSet::new();

    let Some(raw) = query else {
        return Ok(MediaQuery {
            variant,
            format,
            max_width,
            max_height,
            quality,
            artifact,
            version,
        });
    };
    if raw.is_empty() {
        return Ok(MediaQuery {
            variant,
            format,
            max_width,
            max_height,
            quality,
            artifact,
            version,
        });
    }

    for pair in raw.split('&') {
        if pair.is_empty() {
            return Err(Denied::BadRequest);
        }
        let (raw_k, raw_v) = pair.split_once('=').ok_or(Denied::BadRequest)?;
        let key = percent_decode_ascii(raw_k).ok_or(Denied::BadRequest)?;
        let val = percent_decode_ascii(raw_v).ok_or(Denied::BadRequest)?;
        if key.is_empty() || val.is_empty() || !seen_keys.insert(key.clone()) {
            return Err(Denied::BadRequest);
        }
        match key.as_str() {
            "variant" => {
                variant = MediaVariant::parse(&val).ok_or(Denied::BadRequest)?;
            }
            "format" => {
                format = if val.eq_ignore_ascii_case("auto") {
                    FormatOverride::Auto
                } else if val.eq_ignore_ascii_case("webp") {
                    FormatOverride::Explicit(MediaFormat::Webp)
                } else if val.eq_ignore_ascii_case("avif") {
                    FormatOverride::Explicit(MediaFormat::Avif)
                } else if val.eq_ignore_ascii_case("original") {
                    FormatOverride::Explicit(MediaFormat::Original)
                } else {
                    return Err(Denied::BadRequest);
                };
            }
            "w" => {
                let w = val.parse::<u32>().map_err(|_| Denied::BadRequest)?;
                if w == 0 || w > MAX_DIM_QUERY {
                    return Err(Denied::BadRequest);
                }
                max_width = Some(w);
            }
            "h" => {
                let h = val.parse::<u32>().map_err(|_| Denied::BadRequest)?;
                if h == 0 || h > MAX_DIM_QUERY {
                    return Err(Denied::BadRequest);
                }
                max_height = Some(h);
            }
            "q" => {
                let q = val.parse::<u8>().map_err(|_| Denied::BadRequest)?;
                if q == 0 || q > 100 {
                    return Err(Denied::BadRequest);
                }
                quality = Some(q);
            }
            "artifact" => {
                artifact = Some(parse_artifact_selector(&val).ok_or(Denied::BadRequest)?);
            }
            "version" => {
                let v = val.parse::<u64>().map_err(|_| Denied::BadRequest)?;
                if v == 0 {
                    return Err(Denied::BadRequest);
                }
                version = Some(v);
            }
            // Reject unknown query keys (including `access_token`: bearer credentials MUST never
            // travel in query strings!).
            _ => return Err(Denied::BadRequest),
        }
    }

    Ok(MediaQuery {
        variant,
        format,
        max_width,
        max_height,
        quality,
        artifact,
        version,
    })
}

fn parse_artifact_selector(raw: &str) -> Option<ArtifactSelector> {
    let (table, key_hex) = raw.split_once(':')?;
    if table.is_empty()
        || table.len() > 128
        || !table
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    {
        return None;
    }
    let key = decode_lower_hex_vec(key_hex)?;
    if key.is_empty() || key.len() > 512 {
        return None;
    }
    Some(ArtifactSelector {
        table: table.to_string(),
        key,
    })
}

fn negotiate_format(
    override_fmt: FormatOverride,
    accept_headers: &[&str],
    source_mime: &str,
) -> Result<Negotiated, Denied> {
    let raster = is_raster_mime(source_mime);
    let q_avif = accept_quality(accept_headers, "image/avif");
    let q_webp = accept_quality(accept_headers, "image/webp");
    let q_orig = accept_quality(accept_headers, source_mime);
    let explicit_avif = accept_mentions_exact(accept_headers, "image/avif");

    match override_fmt {
        FormatOverride::Explicit(MediaFormat::Webp) => {
            if !accept_headers.is_empty() && q_webp <= 0.0 {
                return Err(Denied::NotAcceptable);
            }
            Ok(Negotiated {
                format: MediaFormat::Webp,
                explicit: true,
                accept_webp: true,
                accept_avif: q_avif > 0.0,
                accept_original: q_orig > 0.0,
            })
        }
        FormatOverride::Explicit(MediaFormat::Avif) => {
            if !accept_headers.is_empty() && q_avif <= 0.0 {
                return Err(Denied::NotAcceptable);
            }
            Ok(Negotiated {
                format: MediaFormat::Avif,
                explicit: true,
                accept_webp: q_webp > 0.0,
                accept_avif: true,
                accept_original: q_orig > 0.0,
            })
        }
        FormatOverride::Explicit(MediaFormat::Original) => {
            if !accept_headers.is_empty() && q_orig <= 0.0 {
                return Err(Denied::NotAcceptable);
            }
            Ok(Negotiated {
                format: MediaFormat::Original,
                explicit: true,
                accept_webp: q_webp > 0.0,
                accept_avif: q_avif > 0.0,
                accept_original: true,
            })
        }
        FormatOverride::Auto => {
            if accept_headers.is_empty() {
                let format = if raster {
                    if source_mime.eq_ignore_ascii_case("image/avif") {
                        MediaFormat::Avif
                    } else {
                        MediaFormat::Webp
                    }
                } else {
                    MediaFormat::Original
                };
                return Ok(Negotiated {
                    format,
                    explicit: false,
                    accept_webp: raster,
                    accept_avif: source_mime.eq_ignore_ascii_case("image/avif"),
                    accept_original: true,
                });
            }
            if !raster {
                if q_orig <= 0.0 {
                    return Err(Denied::NotAcceptable);
                }
                return Ok(Negotiated {
                    format: MediaFormat::Original,
                    explicit: false,
                    accept_webp: false,
                    accept_avif: false,
                    accept_original: true,
                });
            }
            if q_avif <= 0.0 && q_webp <= 0.0 && q_orig <= 0.0 {
                return Err(Denied::NotAcceptable);
            }
            let format = if explicit_avif && q_avif > 0.0 && q_avif >= q_webp && q_avif >= q_orig {
                MediaFormat::Avif
            } else if q_webp > 0.0 && q_webp >= q_orig {
                MediaFormat::Webp
            } else if q_orig > 0.0 {
                MediaFormat::Original
            } else if q_webp > 0.0 {
                MediaFormat::Webp
            } else {
                MediaFormat::Avif
            };
            Ok(Negotiated {
                format,
                explicit: false,
                accept_webp: q_webp > 0.0,
                accept_avif: q_avif > 0.0,
                accept_original: q_orig > 0.0,
            })
        }
    }
}

fn accept_mentions_exact(headers: &[&str], target: &str) -> bool {
    for header in headers {
        for item in header.split(',') {
            let mut parts = item.split(';');
            let Some(media) = parts.next().map(trim_ows) else {
                continue;
            };
            if media.eq_ignore_ascii_case(target) && parse_quality(parts).is_some_and(|q| q > 0.0) {
                return true;
            }
        }
    }
    false
}

/// RFC 9110 §12.5.1 specificity-ordered Accept quality score for `target` (`type/subtype`).
fn accept_quality(headers: &[&str], target: &str) -> f32 {
    if headers.is_empty() {
        return 1.0;
    }
    let Some((target_type, _)) = target.split_once('/') else {
        return 0.0;
    };
    let mut exact: Option<f32> = None;
    let mut group: Option<f32> = None;
    let mut any: Option<f32> = None;
    for header in headers {
        for item in header.split(',') {
            let mut parts = item.split(';');
            let Some(media) = parts.next().map(trim_ows) else {
                continue;
            };
            let Some(q) = parse_quality(parts) else {
                continue;
            };
            if media.eq_ignore_ascii_case(target) {
                exact = Some(exact.map_or(q, |prev| prev.max(q)));
            } else if let Some(prefix) = media.strip_suffix("/*")
                && prefix.eq_ignore_ascii_case(target_type)
            {
                group = Some(group.map_or(q, |prev| prev.max(q)));
            } else if media == "*/*" {
                any = Some(any.map_or(q, |prev| prev.max(q)));
            }
        }
    }
    exact.or(group).or(any).unwrap_or(0.0)
}

/// RFC 9110 §13.1.2 `If-None-Match` evaluation using weak comparison.
pub(crate) fn if_none_match_matches(headers: &[&str], current_etag: &str) -> bool {
    let target = strip_weak_prefix(trim_ows(current_etag));
    for header in headers {
        let mut rest = trim_ows(header);
        if rest == "*" {
            return true;
        }
        while !rest.is_empty() {
            rest = trim_ows(rest);
            if rest.is_empty() {
                break;
            }
            if let Some(after_star) = rest.strip_prefix('*') {
                let after = trim_ows(after_star);
                if after.is_empty() || after.starts_with(',') {
                    return true;
                }
            }
            let (tag, next) = split_next_etag(rest);
            if !tag.is_empty() && strip_weak_prefix(tag) == target {
                return true;
            }
            rest = next;
        }
    }
    false
}

fn strip_weak_prefix(tag: &str) -> &str {
    tag.strip_prefix("W/").unwrap_or(tag)
}

fn split_next_etag(input: &str) -> (&str, &str) {
    let bytes = input.as_bytes();
    let mut in_quotes = false;
    let mut escaped = false;
    for (idx, &b) in bytes.iter().enumerate() {
        if in_quotes {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_quotes = false;
            }
        } else if b == b'"' {
            in_quotes = true;
        } else if b == b',' {
            return (trim_ows(&input[..idx]), &input[idx + 1..]);
        }
    }
    (trim_ows(input), "")
}

fn is_raster_mime(mime: &str) -> bool {
    mime.eq_ignore_ascii_case("image/png")
        || mime.eq_ignore_ascii_case("image/jpeg")
        || mime.eq_ignore_ascii_case("image/jpg")
        || mime.eq_ignore_ascii_case("image/webp")
        || mime.eq_ignore_ascii_case("image/avif")
        || mime.eq_ignore_ascii_case("image/gif")
        || mime.eq_ignore_ascii_case("image/bmp")
}

/// Sanitize a stored artifact media type into a safe `type/subtype` token for HTTP headers.
fn sanitize_mime(raw: &str) -> String {
    let base = raw.split(';').next().unwrap_or(raw).trim();
    if let Some((ty, sub)) = base.split_once('/')
        && is_mime_token(ty)
        && is_mime_token(sub)
    {
        return format!("{}/{}", ty.to_ascii_lowercase(), sub.to_ascii_lowercase());
    }
    "application/octet-stream".to_string()
}

fn is_mime_token(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 64
        && part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'+' | b'.' | b'_'))
}

fn percent_decode_ascii(raw: &str) -> Option<String> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hi = hex_nibble_any(bytes[i + 1])?;
            let lo = hex_nibble_any(bytes[i + 2])?;
            let decoded = (hi << 4) | lo;
            if !(0x20..0x7f).contains(&decoded) {
                return None;
            }
            out.push(decoded);
            i += 3;
        } else {
            if !(0x20..0x7f).contains(&b) {
                return None;
            }
            out.push(b);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn hex_nibble_any(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn lower_hex_nibble(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        _ => None,
    }
}

pub(crate) fn parse_lower_hex_32(raw: &str) -> Option<[u8; 32]> {
    let bytes = raw.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, chunk) in bytes.chunks_exact(2).enumerate() {
        let hi = lower_hex_nibble(chunk[0])?;
        let lo = lower_hex_nibble(chunk[1])?;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

fn decode_lower_hex_vec(raw: &str) -> Option<Vec<u8>> {
    let bytes = raw.as_bytes();
    if bytes.is_empty() || !bytes.len().is_multiple_of(2) {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.chunks_exact(2) {
        let hi = lower_hex_nibble(chunk[0])?;
        let lo = lower_hex_nibble(chunk[1])?;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn parse_blob_hash_value(val: &Value) -> Option<[u8; 32]> {
    if let Some(hex) = val.as_str() {
        return parse_lower_hex_32(hex);
    }
    let arr = val.as_array()?;
    if arr.len() != 32 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, item) in arr.iter().enumerate() {
        out[i] = u8::try_from(item.as_u64()?).ok()?;
    }
    Some(out)
}

fn ct_eq_32(a: &[u8; 32], b: &[u8; 32]) -> bool {
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_only_walks_three_pages_including_an_archived_page() {
        use super::super::tests::{media_reader, upload_media};

        let home = proofs_host::program::Home::with(&["artifacts"]);
        let (host, _, mut access) = media_reader(&home);
        let mut files = Vec::new();
        for byte in 1..=5u8 {
            let uploaded = upload_media(&home, &format!("{byte}.bin"), &[byte]);
            files.push((uploaded["file"].clone(), *blake3::hash(&[byte]).as_bytes()));
        }
        files.sort_by(|a, b| a.0.as_str().cmp(&b.0.as_str()));
        // The entire second page has no live head, including its final cursor.
        for (file, _) in &files[2..4] {
            home.owner(
                "artifacts.version.archive",
                json!({"file": file, "version": 1}),
            );
        }

        let configured = Configured::parse(&host).unwrap();
        let token = verify_token(&configured, "reader", 0, &mut access).unwrap();
        assert!(access.select_place(None));
        let seat = bind_seat(&configured, &token, &mut access).unwrap();
        let (last, hash) = &files[4];
        let verified = authorize_seat_for_blob_paged(&seat, *hash, None, None, 2).unwrap();
        assert_eq!(verified.artifact_json, proofs_host::kit::artifact(last));
        assert_eq!(verified.blob_hash, *hash);
        assert!(matches!(
            authorize_seat_for_blob_paged(&seat, [0; 32], None, None, 2),
            Err(Denied::NotFound)
        ));
    }

    #[test]
    fn strip_media_path_requires_single_segment() {
        let hex = "a".repeat(64);
        assert_eq!(
            strip_media_artifact_path(&format!("/media/v1/artifacts/{hex}")),
            Some(hex.as_str())
        );
        assert_eq!(strip_media_artifact_path("/media/v1/artifacts/"), None);
        assert_eq!(
            strip_media_artifact_path(&format!("/media/v1/artifacts/{hex}/extra")),
            None
        );
        assert_eq!(strip_media_artifact_path("/mcp"), None);
    }

    #[test]
    fn query_parser_validates_bounds_and_rejects_access_token_or_unknown() {
        let parsed = parse_media_query(Some(
            "variant=thumb&format=webp&w=320&h=240&q=80&artifact=memory.entity%3A01ab&version=3",
        ))
        .unwrap();
        assert_eq!(parsed.variant, MediaVariant::Thumb);
        assert_eq!(parsed.format, FormatOverride::Explicit(MediaFormat::Webp));
        assert_eq!(parsed.max_width, Some(320));
        assert_eq!(parsed.max_height, Some(240));
        assert_eq!(parsed.quality, Some(80));
        assert_eq!(parsed.version, Some(3));
        let artifact_sel = parsed.artifact.unwrap();
        assert_eq!(artifact_sel.table, "memory.entity");
        assert_eq!(artifact_sel.key, vec![0x01, 0xab]);

        for bad in [
            "access_token=secret",
            "variant=gigantic",
            "format=bmp",
            "w=0",
            "w=99999",
            "q=0",
            "q=101",
            "version=0",
            "w=100&w=200",
            "unknown=1",
            "artifact=bad:ZZ",
        ] {
            assert_eq!(
                parse_media_query(Some(bad)),
                Err(Denied::BadRequest),
                "{bad}"
            );
        }
    }

    #[test]
    fn accept_negotiation_prefers_avif_then_webp_then_original_and_rejects_unacceptable() {
        let avif_first = negotiate_format(
            FormatOverride::Auto,
            &["image/avif, image/webp, image/png;q=0.9, */*;q=0.5"],
            "image/png",
        )
        .unwrap();
        assert_eq!(avif_first.format, MediaFormat::Avif);
        assert!(avif_first.accept_avif && avif_first.accept_webp && avif_first.accept_original);

        let webp_only = negotiate_format(
            FormatOverride::Auto,
            &["image/webp, image/png;q=0.8"],
            "image/png",
        )
        .unwrap();
        assert_eq!(webp_only.format, MediaFormat::Webp);

        let curl_wildcard = negotiate_format(FormatOverride::Auto, &["*/*"], "image/png").unwrap();
        assert_eq!(curl_wildcard.format, MediaFormat::Webp);

        let png_only = negotiate_format(FormatOverride::Auto, &["image/png"], "image/png").unwrap();
        assert_eq!(png_only.format, MediaFormat::Original);

        assert_eq!(
            negotiate_format(FormatOverride::Auto, &["application/json"], "image/png"),
            Err(Denied::NotAcceptable)
        );
        assert_eq!(
            negotiate_format(
                FormatOverride::Explicit(MediaFormat::Webp),
                &["image/png"],
                "image/png",
            ),
            Err(Denied::NotAcceptable)
        );
    }

    #[test]
    fn if_none_match_handles_strong_weak_lists_and_wildcard() {
        let tag = "\"blake3:abcd:thumb:webp:w320:h320:q75\"";
        assert!(if_none_match_matches(&[tag], tag));
        assert!(if_none_match_matches(&[&format!("W/{tag}")], tag));
        assert!(if_none_match_matches(&[&format!("\"other\", {tag}")], tag));
        assert!(if_none_match_matches(&["*"], tag));
        assert!(!if_none_match_matches(&["\"other\""], tag));
        assert!(!if_none_match_matches(&[], tag));
    }

    #[test]
    fn canonical_etag_matches_forms_artifacts_format() {
        let hex = "01".repeat(32);
        assert_eq!(
            canonical_etag_parts(
                &hex,
                MediaVariant::Full,
                MediaFormat::Original,
                None,
                None,
                90
            ),
            format!("\"blake3:{hex}:full:original\"")
        );
        assert_eq!(
            canonical_etag_parts(
                &hex,
                MediaVariant::Thumb,
                MediaFormat::Webp,
                Some(320),
                Some(320),
                75,
            ),
            format!("\"blake3:{hex}:thumb:webp:w320:h320:q75:v2\"")
        );
    }

    #[test]
    fn pre_version_derivative_validators_cannot_return_not_modified() {
        let hex = "01".repeat(32);
        let variant = MediaVariant::Thumb;
        let format = MediaFormat::Webp;
        let current =
            canonical_etag_parts_versioned(&hex, variant, format, Some(320), Some(320), 75, 2);
        assert_eq!(
            current,
            canonical_etag_parts(&hex, variant, format, Some(320), Some(320), 75)
        );
        let stale = format!("\"blake3:{hex}:thumb:webp:w320:h320:q75\"");
        assert!(!if_none_match_matches(&[&stale], &current));
        assert!(!if_none_match_matches(&[&format!("W/{stale}")], &current));
        assert!(if_none_match_matches(&[&current], &current));
        assert_eq!(
            canonical_etag_parts_versioned(
                &hex,
                MediaVariant::Full,
                MediaFormat::Original,
                None,
                None,
                90,
                2
            ),
            format!("\"blake3:{hex}:full:original\"")
        );
    }
}
