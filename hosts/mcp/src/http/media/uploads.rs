//! Binary artifact uploads over HTTP, as the caller's own enrolled seat:
//! - `POST /media/v1/artifacts`: one request, one whole file, kept as one version.
//! - `POST /media/v1/uploads`: opens an upload that goes on over several requests.
//! - `PATCH /media/v1/uploads/<upload_id>`: its next bytes; `DELETE` drops it.
//!
//! The head of a request is judged first, in this order: place (`Host`, `Origin`), method, form,
//! Bearer token, seat. The Gate then judges the seat's grant in a call that carries no byte of the
//! file, and only after it is the body read, [`UPLOAD_STREAM_CHUNK_BYTES`] at a time. The one
//! exception is a whole file of at most that size: it goes in one `artifacts.upload` call, so a seat
//! that holds a grant of that verb alone can send it.
//!
//! An upload whose id the caller was never told is cancelled when its request fails. One that the
//! caller knows stays open after a failed `PATCH`, and stands where its last whole piece ended.

use super::{ct_eq_32, hex_nibble_any, parse_blob_hash_value, parse_lower_hex_32, sanitize_mime};
use crate::http::access::{
    Access, AdmittedSeat, Configured, Denied, bind_seat, trim_ows, verify_token,
};
use crate::http::post::{BodyStream, skip_ows, take_quoted_string, take_token};
use crate::http::routes::{Headers, parse_bearer};
use crate::http::{ResponseBody, WireRequest, WireResponse};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64_STD};
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Where one request uploads one whole file.
pub const MEDIA_ARTIFACTS_UPLOAD_PATH: &str = "/media/v1/artifacts";

/// Where an upload that goes on over several requests is opened.
pub const MEDIA_UPLOADS_PATH: &str = "/media/v1/uploads";

/// Path prefix of one open upload: its id follows.
pub const MEDIA_UPLOADS_PREFIX: &str = "/media/v1/uploads/";

/// The most bytes one upload holds.
pub const MAX_MEDIA_UPLOAD_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// The most bytes of a body held in memory and sent in one door call: four of the store's blocks.
const UPLOAD_STREAM_CHUNK_BYTES: usize = 1024 * 1024;

const UPLOAD: &str = "artifacts.upload";
const UPLOAD_CHUNK: &str = "artifacts.upload_chunk";

/// The query keys that say what the file is and what its bytes must be.
const FILE_KEYS: &[&str] = &[
    "name",
    "media_type",
    "file",
    "fork_from",
    "expected_blake3",
    "expected_sha256",
    "expected_bytes",
];

/// Which upload route a path names. A path under [`MEDIA_UPLOADS_PREFIX`] that no upload can have
/// is [`UploadRoute::NoSuchUpload`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::http) enum UploadRoute<'a> {
    Artifact,
    NewUpload,
    Upload(&'a str),
    NoSuchUpload,
}

impl<'a> UploadRoute<'a> {
    pub(in crate::http) fn of(path: &'a str) -> Option<Self> {
        match path {
            MEDIA_ARTIFACTS_UPLOAD_PATH => Some(Self::Artifact),
            MEDIA_UPLOADS_PATH => Some(Self::NewUpload),
            _ => {
                let id = path.strip_prefix(MEDIA_UPLOADS_PREFIX)?;
                Some(if is_id_hex(id) {
                    Self::Upload(id)
                } else {
                    Self::NoSuchUpload
                })
            }
        }
    }

    pub(in crate::http) fn of_target(target: &'a str) -> Option<Self> {
        Self::of(target.split_once('?').map_or(target, |(path, _)| path))
    }

    /// Whether a request with this method and target uploads a binary body.
    pub(in crate::http) fn reads_body(method: &str, target: &str) -> bool {
        matches!(
            (method, UploadRoute::of_target(target)),
            ("POST", Some(UploadRoute::Artifact | UploadRoute::NewUpload))
                | ("PATCH", Some(UploadRoute::Upload(_)))
        )
    }
}

/// The head of one request to an upload route.
pub(in crate::http) struct UploadRequest<'a> {
    route: UploadRoute<'a>,
    method: &'a str,
    query: Option<&'a str>,
    raw_headers: &'a [(&'a str, &'a str)],
    headers: &'a Headers<'a>,
}

impl<'a> UploadRequest<'a> {
    pub(in crate::http) fn new(
        route: UploadRoute<'a>,
        request: WireRequest<'a>,
        query: Option<&'a str>,
        headers: &'a Headers<'a>,
    ) -> Self {
        Self {
            route,
            method: request.method,
            query,
            raw_headers: request.headers,
            headers,
        }
    }
}

/// What a well-formed request asks for.
enum Operation<'a> {
    Artifact {
        file: FileDescription,
        expected_bytes: Option<u64>,
    },
    Open(Piece),
    Append {
        upload_id: &'a str,
        offset: u64,
        piece: Piece,
    },
    Cancel(&'a str),
}

/// What the body of one request is to its upload.
struct Piece {
    /// What the file is, when this request finishes the upload.
    finish: Option<FileDescription>,
    /// The length of the whole file, when the caller gave it.
    expected_bytes: Option<u64>,
    /// The length of this body, when `Content-Range` gave it.
    range_len: Option<u64>,
}

/// What the finished file is kept as, and what its bytes must be.
struct FileDescription {
    name: String,
    media_type: String,
    file: Option<String>,
    fork_from: Option<u64>,
    expected_blake3: Option<[u8; 32]>,
    expected_sha256: Option<[u8; 32]>,
}

/// Serve one request to an upload route at a checked place.
pub(in crate::http) fn route_upload(
    host: &Configured<'_>,
    request: &UploadRequest<'_>,
    body: &mut BodyStream<'_>,
    now: u64,
    access: &mut dyn Access,
) -> Result<WireResponse, Denied> {
    let operation = Operation::of(request, body.declared_len())?;
    let bearer_raw = request.headers.authorization.ok_or(Denied::Unauthorized {
        invalid_token: false,
    })?;
    let token = verify_token(host, parse_bearer(bearer_raw)?, now, access)?;
    // An upload never overrides the place selected by this bearer's consent.
    if !access.select_place(None) {
        return Err(Denied::AccessDenied);
    }
    let seat = bind_seat(host, &token, access)?;
    match operation {
        Operation::Artifact {
            file,
            expected_bytes,
        } => upload_artifact(&seat, file, expected_bytes, body),
        Operation::Open(piece) => open_upload(&seat, &piece, body),
        Operation::Append {
            upload_id,
            offset,
            piece,
        } => append_to_upload(&seat, upload_id, offset, &piece, body),
        Operation::Cancel(upload_id) => cancel_upload(&seat, upload_id),
    }
}

impl<'a> Operation<'a> {
    /// Read the whole form of the request before anybody is looked up.
    fn of(request: &UploadRequest<'a>, body_len: Option<u64>) -> Result<Self, Denied> {
        let (upload_id, allowed) = match request.route {
            UploadRoute::Artifact | UploadRoute::NewUpload => (None, "POST"),
            UploadRoute::Upload(id) => (Some(id), "PATCH, DELETE"),
            UploadRoute::NoSuchUpload => return Err(Denied::NotFound),
        };
        if !allowed.split(", ").any(|method| method == request.method) {
            return Err(Denied::MethodNotAllowed(allowed));
        }
        if let (Some(upload_id), "DELETE") = (upload_id, request.method) {
            parse_query(request.query, &[])?;
            return if body_len == Some(0) {
                Ok(Self::Cancel(upload_id))
            } else {
                Err(Denied::BadRequest)
            };
        }
        if request.headers.content_encoding.is_some() {
            return Err(Denied::UnsupportedMediaType);
        }

        let header = |name| header_once(request.raw_headers, name);
        let range = header("content-range")?
            .map(|raw| ContentRange::parse(raw).ok_or(Denied::BadRequest))
            .transpose()?;
        let Some(upload_id) = upload_id else {
            // A part of a file is not taken for the whole of it, nor for its first bytes.
            if range.is_some() {
                return Err(Denied::BadRequest);
            }
            if request.route == UploadRoute::Artifact {
                let query = parse_query(request.query, FILE_KEYS)?;
                let (file, expected_bytes) = FileDescription::of(request, &query)?;
                check_lengths(0, body_len, true, expected_bytes)?;
                return Ok(Self::Artifact {
                    file: file.ok_or(Denied::BadRequest)?,
                    expected_bytes,
                });
            }
            let query = parse_query(request.query, &[FILE_KEYS, &["finish"]].concat())?;
            let (file, expected_bytes) = FileDescription::of(request, &query)?;
            let finishes = finish_asked(&query, header("x-upload-finish")?)?.unwrap_or(false);
            check_lengths(0, body_len, finishes, expected_bytes)?;
            return Ok(Self::Open(Piece {
                finish: finishing(finishes, file)?,
                expected_bytes,
                range_len: None,
            }));
        };

        let query = parse_query(request.query, &[FILE_KEYS, &["finish", "offset"]].concat())?;
        let (file, expected_bytes) = FileDescription::of(request, &query)?;
        let offset = agreed(
            agreed(
                range.as_ref().map(|range| range.start),
                parsed(header("upload-offset")?, parse_number)?,
            )?,
            parsed(query.get("offset").map(String::as_str), parse_number)?,
        )?
        .ok_or(Denied::BadRequest)?;
        let total = range.as_ref().and_then(|range| range.total);
        let expected_bytes = agreed(expected_bytes, total)?;
        let range_len = range.as_ref().map(ContentRange::len);
        if let (Some(range_len), Some(body_len)) = (range_len, body_len)
            && range_len != body_len
        {
            return Err(Denied::BadRequest);
        }
        let ends_the_file = range.is_some_and(|range| range.total == Some(range.end + 1));
        let finishes = finish_asked(&query, header("x-upload-finish")?)?
            .unwrap_or(ends_the_file && file.is_some());
        check_lengths(offset, body_len.or(range_len), finishes, expected_bytes)?;
        Ok(Self::Append {
            upload_id,
            offset,
            piece: Piece {
                finish: finishing(finishes, file)?,
                expected_bytes,
                range_len,
            },
        })
    }
}

/// The description of the file when the request finishes its upload: it then has to name it.
/// Non-final requests reject finish-only target/version/digest metadata (`file`, `fork_from`,
/// `expected_blake3`, `expected_sha256`) so callers never mistake unchecked metadata for applied;
/// `name`/`media_type` on a non-final chunk are ignored until the finishing request.
fn finishing(
    finishes: bool,
    file: Option<FileDescription>,
) -> Result<Option<FileDescription>, Denied> {
    match (finishes, file) {
        (false, Some(file))
            if file.file.is_some()
                || file.fork_from.is_some()
                || file.expected_blake3.is_some()
                || file.expected_sha256.is_some() =>
        {
            Err(Denied::BadRequest)
        }
        (false, _) => Ok(None),
        (true, None) => Err(Denied::BadRequest),
        (true, file) => Ok(file),
    }
}

/// Refuse, before the body is read, a length that the upload could not end with.
fn check_lengths(
    offset: u64,
    body_len: Option<u64>,
    finishes: bool,
    expected_bytes: Option<u64>,
) -> Result<(), Denied> {
    let end = offset.checked_add(body_len.unwrap_or(0));
    let end = end
        .filter(|end| *end <= MAX_MEDIA_UPLOAD_BYTES)
        .ok_or(Denied::PayloadTooLarge)?;
    match expected_bytes {
        Some(expected) if expected > MAX_MEDIA_UPLOAD_BYTES => Err(Denied::PayloadTooLarge),
        Some(expected) if end > expected => Err(Denied::BadRequest),
        Some(expected) if finishes && body_len.is_some() && end != expected => {
            Err(Denied::BadRequest)
        }
        _ => Ok(()),
    }
}

// -------------------------------------------------------------------------------------------------
// The uploads
// -------------------------------------------------------------------------------------------------

/// `POST /media/v1/artifacts`.
fn upload_artifact(
    seat: &AdmittedSeat<'_>,
    file: FileDescription,
    expected_bytes: Option<u64>,
    body: &mut BodyStream<'_>,
) -> Result<WireResponse, Denied> {
    let fits_one_call = |len| len <= UPLOAD_STREAM_CHUNK_BYTES as u64;
    let uploaded = if body.declared_len().is_some_and(fits_one_call) {
        upload_whole(seat, &file, body)?
    } else {
        let piece = Piece {
            finish: Some(file),
            expected_bytes,
            range_len: None,
        };
        stream_new_upload(seat, &piece, body)?["uploaded"].take()
    };
    let (status, uploaded, hash_hex) = uploaded_form(uploaded)?;
    let etag = ("ETag".to_string(), format!("\"{hash_hex}\""));
    Ok(json_response(status, &uploaded, [etag]))
}

/// A whole file in one `artifacts.upload` call, its bytes held against the caller's digests here:
/// that verb takes none.
fn upload_whole(
    seat: &AdmittedSeat<'_>,
    file: &FileDescription,
    body: &mut BodyStream<'_>,
) -> Result<Value, Denied> {
    let mut bytes = Vec::new();
    body.read_piece(&mut bytes, UPLOAD_STREAM_CHUNK_BYTES)?;
    if let Some(expected) = &file.expected_blake3
        && !ct_eq_32(expected, blake3::hash(&bytes).as_bytes())
    {
        return Err(Denied::BadRequest);
    }
    if let Some(expected) = &file.expected_sha256 {
        let found = ring::digest::digest(&ring::digest::SHA256, &bytes);
        let found = found
            .as_ref()
            .try_into()
            .map_err(|_| Denied::InternalError)?;
        if !ct_eq_32(expected, found) {
            return Err(Denied::BadRequest);
        }
    }
    let asked = json!({
        "file": file.file,
        "name": file.name,
        "media_type": file.media_type,
        "fork_from": file.fork_from,
        "made_from": null,
        "bytes_b64": BASE64_STD.encode(&bytes),
    });
    call_upload_verb(seat, UPLOAD, asked)
}

/// `POST /media/v1/uploads`.
fn open_upload(
    seat: &AdmittedSeat<'_>,
    piece: &Piece,
    body: &mut BodyStream<'_>,
) -> Result<WireResponse, Denied> {
    let chunked = stream_new_upload(seat, piece, body)?;
    let location = (
        "Location".to_string(),
        format!("{MEDIA_UPLOADS_PREFIX}{}", upload_id_of(&chunked)?),
    );
    upload_response(201, chunked, [location])
}

/// `PATCH /media/v1/uploads/<upload_id>`.
fn append_to_upload(
    seat: &AdmittedSeat<'_>,
    upload_id: &str,
    offset: u64,
    piece: &Piece,
    body: &mut BodyStream<'_>,
) -> Result<WireResponse, Denied> {
    let mut upload = OpenUpload {
        seat,
        id: upload_id.to_string(),
        offset,
        expected_bytes: piece.expected_bytes,
    };
    // An empty piece first: whether this seat may go on with this upload, from this offset, is
    // known before the body is read. Map only malformed upload_id framing (`host.door_frame`) to 404,
    // preserving 400 for conflicting `expected_bytes` or length mismatches.
    let proved = upload.probe_append()?;
    let chunked = upload.append_body(body, piece, proved)?;
    upload_response(200, chunked, [])
}

/// `DELETE /media/v1/uploads/<upload_id>`.
fn cancel_upload(seat: &AdmittedSeat<'_>, upload_id: &str) -> Result<WireResponse, Denied> {
    let asked = json!({ "upload_id": upload_id, "cancel": true });
    let chunked = call_upload_verb(seat, UPLOAD_CHUNK, asked).map_err(no_such_id)?;
    Ok(json_response(200, &chunked_form(chunked)?, []))
}

/// The id and the numbers beside it were judged here, so a call that carries nothing else and is no
/// form has an id of a rule the vault does not know.
fn no_such_id(denied: Denied) -> Denied {
    match denied {
        Denied::BadRequest => Denied::NotFound,
        denied => denied,
    }
}

/// Open an upload with no bytes, which proves the seat's grant, then read the body into it. The
/// caller is told its id only when all of this succeeds: on a failure it is cancelled.
fn stream_new_upload(
    seat: &AdmittedSeat<'_>,
    piece: &Piece,
    body: &mut BodyStream<'_>,
) -> Result<Value, Denied> {
    let asked = json!({
        "upload_id": null,
        "offset": 0,
        "expected_bytes": piece.expected_bytes,
    });
    let opened = call_upload_verb(seat, UPLOAD_CHUNK, asked)?;
    let mut upload = OpenUpload {
        seat,
        id: upload_id_of(&opened)?.to_string(),
        offset: 0,
        expected_bytes: piece.expected_bytes,
    };
    let streamed = upload.append_body(body, piece, opened);
    if streamed.is_err() {
        let asked = json!({ "upload_id": upload.id, "cancel": true });
        // Best effort: the vault ends an upload nobody goes on with.
        let _ = call_upload_verb(seat, UPLOAD_CHUNK, asked);
    }
    streamed
}

/// An upload the vault holds open, and how far it is.
struct OpenUpload<'s, 'a> {
    seat: &'s AdmittedSeat<'a>,
    id: String,
    offset: u64,
    expected_bytes: Option<u64>,
}

impl OpenUpload<'_, '_> {
    /// Append the whole body, and finish the upload with its last bytes when `piece` says so. The
    /// answer of the last door call, `latest` when the body is empty and finishes nothing.
    fn append_body(
        &mut self,
        body: &mut BodyStream<'_>,
        piece: &Piece,
        mut latest: Value,
    ) -> Result<Value, Denied> {
        let mut bytes = Vec::new();
        let mut received = 0u64;
        loop {
            body.read_piece(&mut bytes, UPLOAD_STREAM_CHUNK_BYTES)?;
            let ends = body.is_complete();
            received += bytes.len() as u64;
            if let Some(range_len) = piece.range_len
                && (received > range_len || (ends && received != range_len))
            {
                return Err(Denied::BadRequest);
            }
            if self.offset + bytes.len() as u64 > MAX_MEDIA_UPLOAD_BYTES {
                return Err(Denied::PayloadTooLarge);
            }
            let finish = piece.finish.as_ref().filter(|_| ends);
            if !bytes.is_empty() || finish.is_some() {
                latest = self.append(&bytes, finish)?;
            }
            if ends {
                return Ok(latest);
            }
        }
    }

    /// Empty pre-flight check before streaming the body: maps a malformed `upload_id` (`host.door_frame`)
    /// to 404 Not Found while preserving 400 Bad Request for conflicting `expected_bytes`.
    fn probe_append(&mut self) -> Result<Value, Denied> {
        let asked = json!({
            "upload_id": self.id,
            "offset": self.offset,
            "expected_bytes": self.expected_bytes,
        });
        let chunked = call_upload_verb_with_id(self.seat, UPLOAD_CHUNK, asked)?;
        if chunked["offset"].as_u64() != Some(self.offset) {
            return Err(Denied::InternalError);
        }
        Ok(chunked)
    }

    /// One door call: `bytes` at the offset the upload stands at.
    fn append(&mut self, bytes: &[u8], finish: Option<&FileDescription>) -> Result<Value, Denied> {
        let mut asked = json!({
            "upload_id": self.id,
            "offset": self.offset,
            "expected_bytes": self.expected_bytes,
        });
        if !bytes.is_empty() {
            asked["bytes_b64"] = BASE64_STD.encode(bytes).into();
        }
        if let Some(file) = finish {
            asked["finish"] = true.into();
            asked["file"] = json!(file.file);
            asked["name"] = json!(file.name);
            asked["media_type"] = json!(file.media_type);
            asked["fork_from"] = json!(file.fork_from);
            asked["expected_blake3"] = json!(file.expected_blake3.as_ref().map(hex_32));
            asked["expected_sha256"] = json!(file.expected_sha256.as_ref().map(hex_32));
        }
        let chunked = call_upload_verb(self.seat, UPLOAD_CHUNK, asked)?;
        let end = self.offset + bytes.len() as u64;
        if chunked["offset"].as_u64() != Some(end) {
            return Err(Denied::InternalError);
        }
        self.offset = end;
        Ok(chunked)
    }
}

// -------------------------------------------------------------------------------------------------
// The door's answers, and what the caller is told
// -------------------------------------------------------------------------------------------------

fn call_upload_verb(seat: &AdmittedSeat<'_>, verb: &str, args: Value) -> Result<Value, Denied> {
    let answer = seat
        .call_verb(verb, args)
        .map_err(|_| Denied::InternalError)?;
    classify_upload_answer_with(answer, false)
}

fn call_upload_verb_with_id(
    seat: &AdmittedSeat<'_>,
    verb: &str,
    args: Value,
) -> Result<Value, Denied> {
    let answer = seat
        .call_verb(verb, args)
        .map_err(|_| Denied::InternalError)?;
    classify_upload_answer_with(answer, true)
}

#[cfg(test)]
fn classify_upload_answer(answer: Value) -> Result<Value, Denied> {
    classify_upload_answer_with(answer, false)
}

/// The output of a call that was done, or the refusal the caller is told: never the door's own
/// words, which may quote what was sent. A word unknown here, and a call held for the Owner's yes,
/// is an access refusal.
fn classify_upload_answer_with(
    mut answer: Value,
    bad_frame_is_not_found: bool,
) -> Result<Value, Denied> {
    if answer.pointer("/result/answer").and_then(Value::as_str) == Some("done") {
        let output = answer.pointer_mut("/result/output").map(Value::take);
        return output.ok_or(Denied::InternalError);
    }
    let refusal = answer.pointer("/error/data").or(answer.get("result"));
    let text = |field: &str| {
        let text = refusal.and_then(|refusal| refusal.get(field));
        text.and_then(Value::as_str).unwrap_or_default()
    };
    Err(match text("word") {
        "artifacts.no_such_artifact" | "artifacts.no_such_version" | "gate.no_such_large_bytes" => {
            Denied::NotFound
        }
        "host.door_frame" if bad_frame_is_not_found => Denied::NotFound,
        "artifacts.form_refused"
        | "artifacts.invalid_encoding"
        | "artifacts.version_refused"
        | "artifacts.unreadable"
        | "host.door_frame" => Denied::BadRequest,
        "gate.large_bytes_over_bound" | "artifacts.over_ceiling" => Denied::PayloadTooLarge,
        "store.staging_not_written" if text("why").contains("stands at byte") => Denied::Conflict,
        "store.staging_not_written" => Denied::InternalError,
        // `grant.missing_power`, `gate.not_granted`, `secret.content_holds_a_secret`, and the rest.
        _ => Denied::AccessDenied,
    })
}

fn upload_id_of(chunked: &Value) -> Result<&str, Denied> {
    let id = chunked["upload_id"].as_str().filter(|id| is_id_hex(id));
    id.ok_or(Denied::InternalError)
}

/// An `Uploaded` with the path its bytes are read at, the status it is told with, and its hash.
fn uploaded_form(mut uploaded: Value) -> Result<(u16, Value, String), Denied> {
    let hash = parse_blob_hash_value(&uploaded["hash"]).ok_or(Denied::InternalError)?;
    let hash_hex = hex_32(&hash);
    uploaded["hash"] = json!(hash_hex);
    uploaded["media_url"] = json!(format!("{MEDIA_ARTIFACTS_UPLOAD_PATH}/{hash_hex}"));
    let is_new = uploaded["new_version"]
        .as_bool()
        .ok_or(Denied::InternalError)?;
    Ok((if is_new { 201 } else { 200 }, uploaded, hash_hex))
}

/// An `UploadChunked` with the path of its upload.
fn chunked_form(mut chunked: Value) -> Result<Value, Denied> {
    let upload_url = format!("{MEDIA_UPLOADS_PREFIX}{}", upload_id_of(&chunked)?);
    chunked["upload_url"] = json!(upload_url);
    Ok(chunked)
}

/// What an upload is told that goes on (`open_status`) or is finished.
fn upload_response(
    open_status: u16,
    mut chunked: Value,
    more_headers: impl IntoIterator<Item = (String, String)>,
) -> Result<WireResponse, Denied> {
    let mut status = open_status;
    if !chunked["uploaded"].is_null() {
        let (uploaded_status, uploaded, _) = uploaded_form(chunked["uploaded"].take())?;
        status = uploaded_status;
        chunked["uploaded"] = uploaded;
    }
    let offset = chunked["offset"].as_u64().ok_or(Denied::InternalError)?;
    let offset = ("Upload-Offset".to_string(), offset.to_string());
    let headers = std::iter::once(offset).chain(more_headers);
    Ok(json_response(status, &chunked_form(chunked)?, headers))
}

fn json_response(
    status: u16,
    body: &Value,
    more_headers: impl IntoIterator<Item = (String, String)>,
) -> WireResponse {
    let body = body.to_string();
    let mut headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("Content-Length".to_string(), body.len().to_string()),
        ("Cache-Control".to_string(), "no-store".to_string()),
    ];
    headers.extend(more_headers);
    WireResponse {
        status,
        headers,
        body: ResponseBody::Text(body),
    }
}

fn hex_32(bytes: &[u8; 32]) -> String {
    blake3::Hash::from_bytes(*bytes).to_hex().to_string()
}

// -------------------------------------------------------------------------------------------------
// The form of a request
// -------------------------------------------------------------------------------------------------

type Query = BTreeMap<String, String>;

impl FileDescription {
    /// What a request says of the file, none when it gives no name, and the length it says the
    /// file has. A value may come as a query key or as a header; given in both, they have to agree.
    fn of(
        request: &UploadRequest<'_>,
        query: &Query,
    ) -> Result<(Option<Self>, Option<u64>), Denied> {
        let asked = |key: &str| query.get(key).map(String::as_str);
        let header = |name: &str| header_once(request.raw_headers, name);

        let disposition = header("content-disposition")?;
        let name = agreed(
            agreed(
                asked("name").map(str::to_string),
                parsed(header("x-artifact-name")?, percent_decode)?,
            )?,
            disposition.map(disposition_filename).transpose()?.flatten(),
        )?;
        if name.as_ref().is_some_and(String::is_empty) {
            return Err(Denied::BadRequest);
        }
        let file = agreed(
            parsed(asked("file"), parse_id)?,
            parsed(header("x-artifact-file")?, parse_id)?,
        )?;
        let fork_from = agreed(
            parsed(asked("fork_from"), parse_version)?,
            parsed(header("x-artifact-fork-from")?, parse_version)?,
        )?;
        let expected_blake3 = agreed(
            parsed(asked("expected_blake3"), parse_digest)?,
            parsed(header("x-expected-blake3")?, parse_digest)?,
        )?;
        let expected_sha256 = agreed(
            parsed(asked("expected_sha256"), parse_digest)?,
            parsed(header("x-expected-sha256")?, parse_digest)?,
        )?;
        let expected_bytes = agreed(
            parsed(asked("expected_bytes"), parse_number)?,
            parsed(header("x-expected-bytes")?, parse_number)?,
        )?;
        // Many clients send a `Content-Type` of their own, so the query's word goes before it.
        let media_type = asked("media_type").or(request.headers.content_type);
        if name.is_none()
            && (file.is_some()
                || fork_from.is_some()
                || expected_blake3.is_some()
                || expected_sha256.is_some())
        {
            return Err(Denied::BadRequest);
        }
        let description = name.map(|name| Self {
            name,
            media_type: sanitize_mime(media_type.unwrap_or_default()),
            file,
            fork_from,
            expected_blake3,
            expected_sha256,
        });
        Ok((description, expected_bytes))
    }
}

/// The query's keys, each of `allowed`, once, and with a value. A bearer token in a query is refused
/// with every other unknown key.
fn parse_query(query: Option<&str>, allowed: &[&str]) -> Result<Query, Denied> {
    let mut values = Query::new();
    let Some(raw) = query.filter(|raw| !raw.is_empty()) else {
        return Ok(values);
    };
    for pair in raw.split('&') {
        let (key, value) = pair.split_once('=').ok_or(Denied::BadRequest)?;
        let key = percent_decode(key).ok_or(Denied::BadRequest)?;
        let value = percent_decode(value).ok_or(Denied::BadRequest)?;
        if value.is_empty()
            || !allowed.contains(&key.as_str())
            || values.insert(key, value).is_some()
        {
            return Err(Denied::BadRequest);
        }
    }
    Ok(values)
}

fn header_once<'a>(headers: &[(&'a str, &'a str)], name: &str) -> Result<Option<&'a str>, Denied> {
    let mut named = headers
        .iter()
        .filter(|(header, _)| header.eq_ignore_ascii_case(name));
    let found = named.next().map(|(_, value)| trim_ows(value));
    if named.next().is_some() {
        return Err(Denied::BadRequest);
    }
    Ok(found)
}

fn parsed<T>(raw: Option<&str>, parse: impl Fn(&str) -> Option<T>) -> Result<Option<T>, Denied> {
    raw.map(|raw| parse(raw).ok_or(Denied::BadRequest))
        .transpose()
}

/// The value two sources give: refused when they give different ones.
fn agreed<T: PartialEq>(one: Option<T>, other: Option<T>) -> Result<Option<T>, Denied> {
    match (one, other) {
        (Some(one), Some(other)) if one != other => Err(Denied::BadRequest),
        (one, other) => Ok(one.or(other)),
    }
}

fn finish_asked(query: &Query, header: Option<&str>) -> Result<Option<bool>, Denied> {
    let parse_switch = |raw: &str| match raw {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    };
    agreed(
        parsed(query.get("finish").map(String::as_str), parse_switch)?,
        parsed(header, parse_switch)?,
    )
}

fn parse_number(raw: &str) -> Option<u64> {
    let is_plain = !raw.is_empty() && raw.bytes().all(|b| b.is_ascii_digit());
    is_plain.then(|| raw.parse().ok()).flatten()
}

fn parse_version(raw: &str) -> Option<u64> {
    parse_number(raw).filter(|number| *number >= 1)
}

/// 64 hex digits of either case, as `artifacts.upload_chunk` takes them.
fn parse_digest(raw: &str) -> Option<[u8; 32]> {
    parse_lower_hex_32(&raw.to_ascii_lowercase())
}

fn parse_id(raw: &str) -> Option<String> {
    is_id_hex(raw).then(|| raw.to_string())
}

/// The text form of the core's `Id`: the byte of its rule and 32 bytes of hash, in lowercase hex.
fn is_id_hex(raw: &str) -> bool {
    raw.len() == 66 && raw.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Percent-decoded UTF-8 text with no control character. A `+` stands for itself.
fn percent_decode(raw: &str) -> Option<String> {
    let mut bytes = raw.bytes();
    let mut decoded = Vec::with_capacity(raw.len());
    while let Some(byte) = bytes.next() {
        decoded.push(if byte == b'%' {
            (hex_nibble_any(bytes.next()?)? << 4) | hex_nibble_any(bytes.next()?)?
        } else {
            byte
        });
    }
    let text = String::from_utf8(decoded).ok()?;
    (!text.chars().any(char::is_control)).then_some(text)
}

/// The file name a `Content-Disposition` gives, if it gives one: `filename*` (RFC 8187, in UTF-8)
/// before `filename`, each percent-decoded, since clients write both so.
fn disposition_filename(raw: &str) -> Result<Option<String>, Denied> {
    let after = |rest: &[u8]| raw.len() - rest.len();
    let mut rest = take_token(raw.as_bytes()).ok_or(Denied::BadRequest)?;
    let (mut plain, mut extended) = (None, None);
    loop {
        rest = skip_ows(rest);
        if rest.is_empty() {
            return Ok(extended.or(plain));
        }
        let name_part = skip_ows(rest.strip_prefix(b";").ok_or(Denied::BadRequest)?);
        let after_name = take_token(name_part).ok_or(Denied::BadRequest)?;
        let name = &raw[after(name_part)..after(after_name)];
        let value_part = skip_ows(after_name)
            .strip_prefix(b"=")
            .ok_or(Denied::BadRequest)?;
        let value_part = skip_ows(value_part);
        rest = take_token(value_part)
            .or_else(|| take_quoted_string(value_part))
            .ok_or(Denied::BadRequest)?;
        let value = &raw[after(value_part)..after(rest)];
        let (slot, encoded) = if name.eq_ignore_ascii_case("filename") {
            (&mut plain, unquoted(value))
        } else if name.eq_ignore_ascii_case("filename*") {
            let (charset, tail) = value.split_once('\'').ok_or(Denied::BadRequest)?;
            let (_language, text) = tail.split_once('\'').ok_or(Denied::BadRequest)?;
            if !charset.eq_ignore_ascii_case("utf-8") {
                return Err(Denied::BadRequest);
            }
            (&mut extended, text.to_string())
        } else {
            continue;
        };
        let decoded = percent_decode(&encoded).ok_or(Denied::BadRequest)?;
        if slot.replace(decoded).is_some() {
            return Err(Denied::BadRequest);
        }
    }
}

/// The text of a token or of a whole quoted string.
fn unquoted(value: &str) -> String {
    let Some(quoted) = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
        return value.to_string();
    };
    let mut chars = quoted.chars();
    let mut text = String::with_capacity(quoted.len());
    while let Some(c) = chars.next() {
        text.extend(if c == '\\' { chars.next() } else { Some(c) });
    }
    text
}

/// `Content-Range: bytes <start>-<end>/<total|*>` (RFC 9110 §14.4), both ends inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ContentRange {
    start: u64,
    end: u64,
    total: Option<u64>,
}

impl ContentRange {
    fn parse(raw: &str) -> Option<Self> {
        let (unit, range) = raw.split_once(' ')?;
        let (ends, total) = range.split_once('/')?;
        let (start, end) = ends.split_once('-')?;
        let (start, end) = (parse_number(start)?, parse_number(end)?);
        let total = match total {
            "*" => None,
            total => Some(parse_number(total)?),
        };
        let is_range = unit.eq_ignore_ascii_case("bytes")
            && start <= end
            && end < u64::MAX
            && total.is_none_or(|total| end < total);
        is_range.then_some(Self { start, end, total })
    }

    fn len(&self) -> u64 {
        self.end - self.start + 1
    }
}

#[cfg(test)]
#[path = "uploads/tests.rs"]
mod upload_tests;
