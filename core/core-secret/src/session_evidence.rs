//! Custody for matched Secret spans inside imported session streams.
//!
//! Only the matched spans are sealed under custody; every surrounding byte and field keeps
//! ordinary place access. Raw byte offsets stay invariant (one mask byte `*` per matched raw
//! byte), while decoded field spellings (including JSON escapes and nested JSON strings) map
//! losslessly back to exact raw byte ranges and reconstruct verbatim for the authenticated
//! ingester and the Owner.

use crate::envelope::Envelope;
use crate::keystore::Keystore;
use crate::scan::{SCAN_WINDOW_BYTES, SCAN_WINDOW_OVERLAP_BYTES};
use crate::{WrapKeyHandle, words};
use core_base::fingerprint::{Id, Purpose};
use core_base::hex;
use core_base::register::Refusal;
use core_rows::scope::Place;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::ops::Range;
use zeroize::Zeroizing;

/// Keyed identifier for a matched session span within a place.
pub const PURPOSE_SESSION_SPAN_ID: Purpose = Purpose::new("secret.session_span_id");
/// AEAD seal purpose for a matched session span's exact raw and decoded bytes.
pub const PURPOSE_SESSION_SPAN_SEAL: Purpose = Purpose::new("secret.session_span_seal");
/// AEAD seal purpose for an in-flight chunk of a piecewise session upload.
pub const PURPOSE_SESSION_UPLOAD_SEAL: Purpose = Purpose::new("secret.session_upload_seal");
/// Keyed prefix identifier for in-flight piecewise session uploads (L4: never unkeyed over `snapshot`).
pub const PURPOSE_SESSION_UPLOAD_PREFIX: Purpose = Purpose::new("secret.session_upload_prefix");
/// Keyed tag for the newest landed piecewise version of a carried session log (L4).
pub const PURPOSE_SESSION_KEPT_SNAPSHOT: Purpose = Purpose::new("secret.session_kept_snapshot");

/// Maximum recursion depth for scanning nested JSON string literals (e.g. tool arguments).
const MAX_JSON_NESTING: usize = 4;

/// One non-overlapping Secret match located on an intact session byte stream.
#[derive(Clone, PartialEq, Eq)]
pub struct LocatedSpan {
    /// Start byte offset in the original raw byte stream.
    pub start: usize,
    /// Exclusive end byte offset in the original raw byte stream.
    pub end: usize,
    /// Exact original raw bytes (`&raw[start..end]`).
    pub raw_bytes: Vec<u8>,
    /// Exact decoded UTF-8 bytes as they appear in parsed JSON fields (equals `raw_bytes` when
    /// the span is not inside a JSON string escape).
    pub decoded_bytes: Vec<u8>,
    /// Depth-0 decoded bytes when the match lies inside a nested JSON string and differs from
    /// `decoded_bytes` (for example `\n` inside JSON-encoded tool arguments).
    pub outer_decoded_bytes: Option<Vec<u8>>,
}

impl fmt::Debug for LocatedSpan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocatedSpan")
            .field("start", &self.start)
            .field("end", &self.end)
            .field("raw_len", &self.raw_bytes.len())
            .field("decoded_len", &self.decoded_bytes.len())
            .field(
                "outer_decoded_len",
                &self.outer_decoded_bytes.as_ref().map(Vec::len),
            )
            .finish()
    }
}

/// Sealed custody record for one matched span inside imported session evidence.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedSessionSpan {
    /// Opaque keyed reference id (`SealedSpan.reference`). Identical values at the same place
    /// produce the same id across replay/append; distinct values of equal length produce distinct ids.
    pub id: Id,
    /// The place where this span was ingested.
    pub place: Place,
    /// The first authenticated ingester who ingested this span at `place`. Never overwritten by a
    /// later link, copy, or replay.
    pub ingester: Id,
    /// Byte length of the exact raw bytes (`raw_bytes.len()`).
    pub raw_length: u64,
    /// Byte length of the decoded UTF-8 bytes (`decoded_bytes.len()`).
    pub decoded_length: u64,
    /// Byte length of the depth-0 decoded bytes when distinct from `decoded_length`.
    #[serde(default)]
    pub outer_decoded_length: Option<u64>,
    /// Wrapping key handle held in this machine's keystore.
    pub wrap: WrapKeyHandle,
    /// AEAD envelope sealing `SpanPlaintext` bound to `(id, place, ingester, wrap)`.
    pub sealed: Envelope,
}

/// Opened plaintext of a [`SealedSessionSpan`], wiped on drop.
pub struct OpenedSpan {
    pub raw: Zeroizing<Vec<u8>>,
    pub decoded: Zeroizing<Vec<u8>>,
    pub outer_decoded: Option<Zeroizing<Vec<u8>>>,
}

impl fmt::Debug for OpenedSpan {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenedSpan")
            .field("raw_len", &self.raw.len())
            .field("decoded_len", &self.decoded.len())
            .field(
                "outer_decoded_len",
                &self.outer_decoded.as_ref().map(|bytes| bytes.len()),
            )
            .finish()
    }
}

#[derive(Serialize, Deserialize)]
struct SpanPlaintext {
    raw: Vec<u8>,
    decoded: Vec<u8>,
    #[serde(default)]
    outer_decoded: Option<Vec<u8>>,
}

/// Computes the deterministic, secret-keyed reference id for a span at `place`.
pub fn span_id(
    keystore: &mut Keystore,
    place: Place,
    raw_bytes: &[u8],
    decoded_bytes: &[u8],
    outer_decoded_bytes: Option<&[u8]>,
) -> Result<Id, Refusal> {
    let outer = outer_decoded_bytes.unwrap_or_default();
    save_keyed_id(
        keystore,
        PURPOSE_SESSION_SPAN_ID,
        &[
            &postcard::to_allocvec(&place).expect("place encodes"),
            &(raw_bytes.len() as u64).to_be_bytes(),
            raw_bytes,
            &(decoded_bytes.len() as u64).to_be_bytes(),
            decoded_bytes,
            &[u8::from(outer_decoded_bytes.is_some())],
            &(outer.len() as u64).to_be_bytes(),
            outer,
        ],
    )
}

fn save_keyed_id(
    keystore: &mut Keystore,
    purpose: Purpose,
    parts: &[&[u8]],
) -> Result<Id, Refusal> {
    let id = keystore
        .keyed_id_from(purpose, parts, &mut crate::envelope::hedge::os_source())
        .ok_or_else(no_random_bytes)?;
    keystore.save_changes()?;
    Ok(id)
}

/// Seals a matched span's exact raw and decoded bytes under custody in `keystore`.
pub fn seal_span(
    keystore: &mut Keystore,
    id: Id,
    place: Place,
    ingester: Id,
    raw_bytes: &[u8],
    decoded_bytes: &[u8],
    outer_decoded_bytes: Option<&[u8]>,
) -> Result<SealedSessionSpan, Refusal> {
    if raw_bytes.is_empty() {
        return Err(Refusal::new(
            words::EMPTY_VALUE,
            "an empty session span cannot be sealed",
        ));
    }
    let plain = Zeroizing::new(
        postcard::to_allocvec(&SpanPlaintext {
            raw: raw_bytes.to_vec(),
            decoded: decoded_bytes.to_vec(),
            outer_decoded: outer_decoded_bytes.map(ToOwned::to_owned),
        })
        .expect("span plaintext encodes"),
    );
    let (wrap, sealed) = seal_session(
        keystore,
        PURPOSE_SESSION_SPAN_SEAL,
        |wrap| span_seal_binding(&id, &place, &ingester, wrap),
        &plain,
    )?;
    Ok(SealedSessionSpan {
        id,
        place,
        ingester,
        raw_length: raw_bytes.len() as u64,
        decoded_length: decoded_bytes.len() as u64,
        outer_decoded_length: outer_decoded_bytes.map(|b| b.len() as u64),
        wrap,
        sealed,
    })
}

/// Opens a sealed session span ONLY for its authenticated ingester or an Owner.
pub fn open_span(
    keystore: &Keystore,
    record: &SealedSessionSpan,
    caller: Id,
    caller_is_owner: bool,
) -> Result<OpenedSpan, Refusal> {
    if caller != record.ingester && !caller_is_owner {
        return Err(Refusal::new(
            words::REVEAL_WITHOUT_BASIS,
            "only the authenticated ingester or an Owner may open a sealed session span",
        ));
    }
    let binding = span_seal_binding(&record.id, &record.place, &record.ingester, &record.wrap);
    let plain = Zeroizing::new(
        keystore
            .open_under(
                &record.wrap,
                PURPOSE_SESSION_SPAN_SEAL,
                &binding,
                &record.sealed,
            )
            .ok_or_else(|| {
                Refusal::new(
                    words::CANNOT_OPEN,
                    "the session span wrapping key is retired or absent on this machine",
                )
            })?,
    );
    let decoded: SpanPlaintext = postcard::from_bytes(&plain).map_err(|_| {
        Refusal::new(
            words::CANNOT_OPEN,
            "the opened session span payload is unreadable",
        )
    })?;
    Ok(OpenedSpan {
        raw: Zeroizing::new(decoded.raw),
        decoded: Zeroizing::new(decoded.decoded),
        outer_decoded: decoded.outer_decoded.map(Zeroizing::new),
    })
}

/// Seals one chunk of an in-flight piecewise session upload under a fresh wrapping key.
pub fn seal_upload_piece(
    keystore: &mut Keystore,
    binding: &[u8],
    piece: &[u8],
) -> Result<(WrapKeyHandle, Envelope), Refusal> {
    seal_session(keystore, PURPOSE_SESSION_UPLOAD_SEAL, |_| binding, piece)
}

// Both spans and staged uploads must be recoverable before their sealed
// bytes leave this process. Roll back the fresh key on either failure.
fn seal_session<B: AsRef<[u8]>>(
    keystore: &mut Keystore,
    purpose: Purpose,
    binding: impl FnOnce(&WrapKeyHandle) -> B,
    plaintext: &[u8],
) -> Result<(WrapKeyHandle, Envelope), Refusal> {
    let wrap = keystore
        .make_wrapping_key_from(&mut crate::envelope::hedge::os_source())
        .map_err(|why| match why {
            crate::keystore::NoWrappingKey::DrawGaveNoBytes => no_random_bytes(),
            crate::keystore::NoWrappingKey::HandleOccupied => Refusal::new(
                words::WRAPPING_HANDLE_OCCUPIED,
                "the draw repeated an occupied wrapping key handle",
            ),
        })?;
    let Some(sealed) = keystore.seal_under_from(
        &wrap,
        purpose,
        binding(&wrap).as_ref(),
        plaintext,
        &mut crate::envelope::hedge::os_source(),
    ) else {
        keystore.retire(&wrap);
        return Err(no_random_bytes());
    };
    if let Err(refused) = keystore.save_changes() {
        keystore.retire(&wrap);
        return Err(refused);
    }
    Ok((wrap, sealed))
}

/// Opens a previously sealed chunk of a piecewise session upload.
pub fn open_upload_piece(
    keystore: &Keystore,
    wrap: &WrapKeyHandle,
    binding: &[u8],
    sealed: &Envelope,
) -> Result<Zeroizing<Vec<u8>>, Refusal> {
    keystore
        .open_under(wrap, PURPOSE_SESSION_UPLOAD_SEAL, binding, sealed)
        .map(Zeroizing::new)
        .ok_or_else(|| {
            Refusal::new(
                words::CANNOT_OPEN,
                "the staged upload piece cannot be opened on this machine",
            )
        })
}

// Keep the same sequence of length-framed parts for lookup and creation.
// The purpose distinguishes a pending upload from a landed snapshot.
fn with_version_parts<T>(
    place: Place,
    ingester: Id,
    harness: &str,
    native: &str,
    snapshot: &str,
    total: u64,
    compute: impl FnOnce(&[&[u8]]) -> T,
) -> T {
    compute(&[
        &postcard::to_allocvec(&place).expect("place encodes"),
        &ingester.to_stored(),
        &(harness.len() as u64).to_be_bytes(),
        harness.as_bytes(),
        &(native.len() as u64).to_be_bytes(),
        native.as_bytes(),
        &(snapshot.len() as u64).to_be_bytes(),
        snapshot.as_bytes(),
        &total.to_be_bytes(),
    ])
}

/// Computes the keystore-keyed prefix id for an in-flight piecewise upload.
pub fn upload_prefix_id(
    keystore: &mut Keystore,
    place: Place,
    ingester: Id,
    harness: &str,
    native: &str,
    snapshot: &str,
    total: u64,
) -> Result<Id, Refusal> {
    with_version_parts(place, ingester, harness, native, snapshot, total, |parts| {
        save_keyed_id(keystore, PURPOSE_SESSION_UPLOAD_PREFIX, parts)
    })
}

/// Read-only lookup variant of [`upload_prefix_id`]; returns `None` when no index key exists yet.
pub fn try_upload_prefix_id(
    keystore: &Keystore,
    place: Place,
    ingester: Id,
    harness: &str,
    native: &str,
    snapshot: &str,
    total: u64,
) -> Option<Id> {
    with_version_parts(place, ingester, harness, native, snapshot, total, |parts| {
        keystore.try_keyed_id(PURPOSE_SESSION_UPLOAD_PREFIX, parts)
    })
}

/// Computes the keystore-keyed version tag stored in the Gate's landed-version record.
pub fn kept_snapshot_tag(
    keystore: &mut Keystore,
    place: Place,
    ingester: Id,
    harness: &str,
    native: &str,
    snapshot: &str,
    total: u64,
) -> Result<Id, Refusal> {
    with_version_parts(place, ingester, harness, native, snapshot, total, |parts| {
        save_keyed_id(keystore, PURPOSE_SESSION_KEPT_SNAPSHOT, parts)
    })
}

/// Read-only lookup variant of [`kept_snapshot_tag`]; returns `None` when no index key exists yet.
pub fn try_kept_snapshot_tag(
    keystore: &Keystore,
    place: Place,
    ingester: Id,
    harness: &str,
    native: &str,
    snapshot: &str,
    total: u64,
) -> Option<Id> {
    with_version_parts(place, ingester, harness, native, snapshot, total, |parts| {
        keystore.try_keyed_id(PURPOSE_SESSION_KEPT_SNAPSHOT, parts)
    })
}

/// Retires wrapping keys for completed upload chunks or rolled-back span seals.
pub fn retire_keys(keystore: &mut Keystore, wraps: &[WrapKeyHandle]) -> Result<(), Refusal> {
    if wraps.is_empty() {
        return Ok(());
    }
    for wrap in wraps {
        keystore.retire(wrap);
    }
    keystore.save_changes()
}

/// Builds an ephemeral, scan-clean parse stream where every located span is replaced by a unique
/// JSON-safe ASCII marker `~os~<nonce>~<idx>~`, so the import adapter can locate exact JSON
/// pointers and byte offsets for every decoded field without ever seeing a clear secret byte.
pub fn build_parse_stream(
    raw: &[u8],
    spans: &[LocatedSpan],
    _keystore: &Keystore,
) -> Result<(Vec<u8>, Vec<String>), Refusal> {
    let mut prefix = String::new();
    for _ in 0..8 {
        let bytes = Keystore::random(16);
        let candidate = format!("~os~{}~", hex::encode(&bytes));
        if !contains_subslice(raw, candidate.as_bytes()) {
            prefix = candidate;
            break;
        }
    }
    if prefix.is_empty() {
        return Err(no_random_bytes());
    }
    let mut out = Vec::with_capacity(raw.len() + spans.len() * 48);
    let mut markers = Vec::with_capacity(spans.len());
    let mut cursor = 0usize;
    for (idx, span) in spans.iter().enumerate() {
        out.extend_from_slice(&raw[cursor..span.start]);
        let marker = format!("{prefix}{idx}~");
        out.extend_from_slice(marker.as_bytes());
        markers.push(marker);
        cursor = span.end;
    }
    out.extend_from_slice(&raw[cursor..]);
    Ok((out, markers))
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

/// Splices the overlapping portion of `replacement` (located at `span_offset`) into `buf`
/// (which represents `[range_offset .. range_offset + buf.len()]`), preserving exact offsets
/// even when `range_offset` starts or ends inside the span.
pub fn splice_range(buf: &mut [u8], range_offset: u64, span_offset: u64, replacement: &[u8]) {
    let range_end = range_offset.saturating_add(buf.len() as u64);
    let span_end = span_offset.saturating_add(replacement.len() as u64);
    let ov_start = range_offset.max(span_offset);
    let ov_end = range_end.min(span_end);
    if ov_start < ov_end {
        let dst_start = (ov_start - range_offset) as usize;
        let dst_end = (ov_end - range_offset) as usize;
        let src_start = (ov_start - span_offset) as usize;
        let src_end = (ov_end - span_offset) as usize;
        buf[dst_start..dst_end].copy_from_slice(&replacement[src_start..src_end]);
    }
}

/// Locates every Secret match on an intact byte stream and its JSON-decoded fields (including
/// escaped spellings and nested JSON string payloads), mapping every match back to exact
/// non-overlapping raw byte ranges.
pub fn locate_spans(raw: &[u8]) -> Vec<LocatedSpan> {
    if raw.is_empty() {
        return Vec::new();
    }
    let mut candidates = Vec::new();
    let json_literals = collect_json_literals(raw);
    scan_raw_bytes(raw, &mut candidates);
    scan_json_literals(&json_literals, 0, &mut candidates);

    // Fixpoint guard: if masking all located candidates still leaves a scan match (for instance
    // an overlapping pattern revealed after partial masking), run another pass on the masked stream.
    let mut merged = merge_candidates(raw, &json_literals, candidates);
    for _ in 0..3 {
        let masked = mask_raw(raw, &merged);
        if crate::scan::first_pattern_in(&masked, None).is_none() {
            break;
        }
        let mut extra = Vec::new();
        scan_raw_bytes(&masked, &mut extra);
        let extra_lits = collect_json_literals(&masked);
        scan_json_literals(&extra_lits, 0, &mut extra);
        if extra.is_empty() {
            break;
        }
        let mut combined: Vec<Candidate> = merged
            .into_iter()
            .map(|s| {
                let depth = if s.outer_decoded_bytes.is_some() {
                    MAX_JSON_NESTING + 2
                } else {
                    1
                };
                Candidate {
                    start: s.start,
                    end: s.end,
                    decoded: Some(s.decoded_bytes),
                    outer_decoded: s.outer_decoded_bytes,
                    depth,
                }
            })
            .collect();
        combined.extend(extra);
        merged = merge_candidates(raw, &json_literals, combined);
    }
    merged
}

/// Masks every located span in `raw` with `b'*'` (one mask byte per matched raw byte), keeping
/// `masked.len() == raw.len()` and every non-matched byte intact.
pub fn mask_raw(raw: &[u8], spans: &[LocatedSpan]) -> Vec<u8> {
    let mut out = raw.to_vec();
    for span in spans {
        if let Some(slice) = out.get_mut(span.start..span.end) {
            slice.fill(b'*');
        }
    }
    out
}

fn span_seal_binding(id: &Id, place: &Place, ingester: &Id, wrap: &WrapKeyHandle) -> Vec<u8> {
    let place_bytes = postcard::to_allocvec(place).expect("place encodes");
    [
        id.to_stored().as_slice(),
        &place_bytes,
        ingester.to_stored().as_slice(),
        wrap.0.to_stored().as_slice(),
    ]
    .concat()
}

fn no_random_bytes() -> Refusal {
    Refusal::new(
        words::DRAW_GAVE_NO_BYTES,
        "random bytes were unavailable for session span custody",
    )
}

struct Candidate {
    start: usize,
    end: usize,
    decoded: Option<Vec<u8>>,
    outer_decoded: Option<Vec<u8>>,
    depth: usize,
}

// Only escapes and multibyte characters need a map. Between them each
// decoded byte corresponds to a single ASCII byte in the original stream.
struct CharUnit {
    raw: Range<usize>,
    decoded: Range<usize>,
}

struct JsonLiteral {
    content: Range<usize>,
    decoded: String,
    units: Vec<CharUnit>,
    key_index: Option<usize>,
}

impl JsonLiteral {
    fn map_decoded_range(&self, start: usize, end: usize) -> Option<Range<usize>> {
        let end = end.min(self.decoded.len());
        (start < end).then(|| self.map_range(start..end, |unit| (&unit.decoded, &unit.raw)))
    }

    fn decode_raw_slice(&self, start: usize, end: usize) -> Option<Vec<u8>> {
        if start < self.content.start || end > self.content.end || start >= end {
            return None;
        }
        let decoded = self.map_range(start..end, |unit| (&unit.raw, &unit.decoded));
        Some(self.decoded.as_bytes()[decoded].to_vec())
    }

    // A match touching any part of an escape or scalar covers all its bytes.
    fn map_range(
        &self,
        range: Range<usize>,
        direction: impl Fn(&CharUnit) -> (&Range<usize>, &Range<usize>),
    ) -> Range<usize> {
        let map_byte = |pos| {
            let next = self
                .units
                .partition_point(|unit| direction(unit).0.end <= pos);
            let (source, target) = direction(&self.units[next]);
            if source.contains(&pos) {
                target.clone()
            } else {
                let byte = target.start - (source.start - pos);
                byte..byte + 1
            }
        };
        map_byte(range.start).start..map_byte(range.end - 1).end
    }
}

fn raw_candidate(found: crate::scan::Found, base: usize) -> Candidate {
    Candidate {
        start: base + found.start,
        end: base + found.end,
        decoded: None,
        outer_decoded: None,
        depth: 0,
    }
}

fn scan_raw_bytes(raw: &[u8], out: &mut Vec<Candidate>) {
    let mut pos = 0;
    let mut had_invalid_utf8 = false;
    while pos < raw.len() {
        match std::str::from_utf8(&raw[pos..]) {
            Ok(valid) => {
                scan_utf8_windowed(valid, pos, out);
                break;
            }
            Err(err) => {
                let good = err.valid_up_to();
                if good > 0 {
                    let valid = std::str::from_utf8(&raw[pos..pos + good]).expect("valid prefix");
                    scan_utf8_windowed(valid, pos, out);
                }
                pos += good + err.error_len().unwrap_or(1);
                had_invalid_utf8 = true;
            }
        }
    }
    if had_invalid_utf8 {
        out.extend(
            crate::scan::find_bytes(raw)
                .into_iter()
                .map(|found| raw_candidate(found, 0)),
        );
    }
}

fn scan_utf8_windowed(text: &str, base: usize, out: &mut Vec<Candidate>) {
    let step = SCAN_WINDOW_BYTES - SCAN_WINDOW_OVERLAP_BYTES;
    let mut start = 0;
    while start < text.len() {
        let end = text.floor_char_boundary(start + SCAN_WINDOW_BYTES);
        out.extend(
            crate::scan::find(&text[start..end])
                .into_iter()
                .map(|found| raw_candidate(found, base + start)),
        );
        if end == text.len() {
            break;
        }
        start = text.ceil_char_boundary(start + step);
    }
}

fn collect_json_literals(raw: &[u8]) -> Vec<JsonLiteral> {
    let mut literals: Vec<JsonLiteral> = Vec::new();
    let mut i = 0;
    let mut pending_key: Option<usize> = None;
    while i < raw.len() {
        match raw[i] {
            b'"' => {
                if let Some(mut lit) = parse_json_literal(raw, i) {
                    let after_quote = lit.content.end + 1;
                    lit.key_index = pending_key.take();
                    let mut j = after_quote;
                    while j < raw.len() && matches!(raw[j], b' ' | b'\t' | b'\r' | b'\n') {
                        j += 1;
                    }
                    if j < raw.len() && raw[j] == b':' {
                        pending_key = Some(literals.len());
                    }
                    literals.push(lit);
                    i = after_quote;
                } else {
                    pending_key = None;
                    i += 1;
                }
            }
            b' ' | b'\t' | b'\r' | b'\n' | b':' => {
                i += 1;
            }
            _ => {
                pending_key = None;
                i += 1;
            }
        }
    }
    literals
}

fn parse_json_literal(raw: &[u8], open_quote: usize) -> Option<JsonLiteral> {
    let mut i = open_quote + 1;
    let mut decoded = String::new();
    let mut units = Vec::new();
    while *raw.get(i)? != b'"' {
        let (ch, width) = json_char(&raw[i..])?;
        let start = decoded.len();
        decoded.push(ch);
        if width > 1 {
            units.push(CharUnit {
                raw: i..i + width,
                decoded: start..decoded.len(),
            });
        }
        i += width;
    }
    // Anchor the final run of ASCII even when the string had no escapes.
    units.push(CharUnit {
        raw: i..i,
        decoded: decoded.len()..decoded.len(),
    });
    Some(JsonLiteral {
        content: open_quote + 1..i,
        decoded,
        units,
        key_index: None,
    })
}

fn json_char(input: &[u8]) -> Option<(char, usize)> {
    match input[0] {
        0..=0x1f => None,
        b'\\' => {
            let ch = match *input.get(1)? {
                b @ (b'"' | b'\\' | b'/') => char::from(b),
                b'b' => '\u{8}',
                b'f' => '\u{c}',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'u' => {
                    let first = parse_hex4(input.get(2..6)?)?;
                    if let Some(ch) = char::from_u32(u32::from(first)) {
                        return Some((ch, 6));
                    }
                    if input.get(6..8)? != b"\\u" {
                        return None;
                    }
                    let second = parse_hex4(input.get(8..12)?)?;
                    let ch = char::decode_utf16([first, second]).next()?.ok()?;
                    return Some((ch, 12));
                }
                _ => return None,
            };
            Some((ch, 2))
        }
        b if b.is_ascii() => Some((char::from(b), 1)),
        _ => {
            // Bytes following this scalar may belong to a non-UTF-8 stream.
            let prefix = &input[..input.len().min(4)];
            let ch = prefix.utf8_chunks().next()?.valid().chars().next()?;
            Some((ch, ch.len_utf8()))
        }
    }
}

fn parse_hex4(bytes: &[u8]) -> Option<u16> {
    hex::decode_any_case(std::str::from_utf8(bytes).ok()?).map(u16::from_be_bytes)
}

fn scan_json_literals(literals: &[JsonLiteral], depth: usize, out: &mut Vec<Candidate>) {
    for lit in literals {
        if lit.decoded.is_empty() {
            continue;
        }
        let mut record = |start, end| {
            if let Some(raw) = lit.map_decoded_range(start, end) {
                out.push(Candidate {
                    start: raw.start,
                    end: raw.end,
                    decoded: Some(lit.decoded.as_bytes()[start..end].to_vec()),
                    outer_decoded: None,
                    depth: depth + 1,
                });
            }
        };
        for found in crate::scan::find(&lit.decoded) {
            record(found.start, found.end);
        }
        // Some patterns only match in an assignment. Keep the value's
        // bytes and discard any match extending into the synthetic key.
        if let Some(key) = lit.key_index.map(|idx| &literals[idx].decoded)
            && !key.is_empty()
            && !key.contains(['\n', '\r', '=', ':', '"'])
        {
            let prefix = format!("{key}=\"");
            let assignment = format!("{prefix}{}\"", lit.decoded);
            let start = prefix.len();
            let end = start + lit.decoded.len();
            for found in crate::scan::find(&assignment) {
                if found.start >= start && found.end <= end {
                    record(found.start - start, found.end - start);
                }
            }
        }
        if depth >= MAX_JSON_NESTING || !lit.decoded.contains('"') {
            continue;
        }
        let nested = collect_json_literals(lit.decoded.as_bytes());
        let mut inner = Vec::new();
        scan_json_literals(&nested, depth + 1, &mut inner);
        for candidate in inner {
            if let Some(raw) = lit.map_decoded_range(candidate.start, candidate.end) {
                let outer = &lit.decoded.as_bytes()[candidate.start..candidate.end];
                let outer_decoded = (depth == 0 && candidate.decoded.as_deref() != Some(outer))
                    .then(|| outer.to_vec());
                out.push(Candidate {
                    start: raw.start,
                    end: raw.end,
                    outer_decoded,
                    ..candidate
                });
            }
        }
    }
}

fn merge_candidates(
    raw: &[u8],
    literals: &[JsonLiteral],
    mut candidates: Vec<Candidate>,
) -> Vec<LocatedSpan> {
    candidates.retain(|c| c.start < c.end && c.end <= raw.len());
    candidates.sort_by(|a, b| {
        a.start
            .cmp(&b.start)
            .then_with(|| b.end.cmp(&a.end))
            .then_with(|| b.depth.cmp(&a.depth))
    });
    let mut merged: Vec<Candidate> = Vec::new();
    for cand in candidates {
        if let Some(last) = merged.last_mut()
            && cand.start < last.end
        {
            if cand.end > last.end {
                last.end = cand.end;
                last.decoded = None;
                last.outer_decoded = None;
            } else if cand.start == last.start && cand.end == last.end {
                if last.decoded.is_none() {
                    last.decoded = cand.decoded;
                }
                if last.outer_decoded.is_none() {
                    last.outer_decoded = cand.outer_decoded;
                }
            }
            continue;
        }
        merged.push(cand);
    }
    merged
        .into_iter()
        .map(|c| {
            let raw_bytes = raw[c.start..c.end].to_vec();
            let decoded_bytes = c
                .decoded
                .or_else(|| {
                    literals
                        .iter()
                        .find_map(|lit| lit.decode_raw_slice(c.start, c.end))
                })
                .unwrap_or_else(|| raw_bytes.clone());
            let outer_decoded_bytes = c.outer_decoded.filter(|od| od != &decoded_bytes);
            LocatedSpan {
                start: c.start,
                end: c.end,
                raw_bytes,
                decoded_bytes,
                outer_decoded_bytes,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;

    fn test_id(tag: &str) -> Id {
        Id::of(Purpose::new("test.session_evidence"), &[tag.as_bytes()])
    }

    fn synth_key(body: &str) -> String {
        format!("sk-proj-{body}")
    }

    #[test]
    fn locates_plain_escaped_pem_and_nested_json_matches_with_exact_raw_offsets() {
        let key = synth_key(&"A".repeat(40));
        let escaped_key = format!("sk-proj-\\u0041{}", "A".repeat(39));
        let dashes = "-".repeat(5);
        let pem_label = ["RSA ", "PRIVATE ", "KEY"].concat();
        let pem_escaped = format!(
            "{dashes}BEGIN {pem_label}{dashes}\\n{}\\n{dashes}END {pem_label}{dashes}",
            "MIIEowIBAAKCAQEA".repeat(3)
        );
        let pem_decoded = pem_escaped.replace("\\n", "\n");
        let nested_key = synth_key(&"B".repeat(40));
        let nested_escaped = format!("sk-proj-\\\\u0042{}", "B".repeat(39));
        let raw = format!(
            "{{\"msg\":\"before {escaped_key} after\",\"pem\":\"{pem_escaped}\",\"arguments\":\"{{\\\"token\\\":\\\"{nested_escaped}\\\"}}\",\"plain\":\"{key}\"}}\n"
        );
        let spans = locate_spans(raw.as_bytes());
        assert_eq!(spans.len(), 4, "spans: {spans:?}");

        assert_eq!(spans[0].raw_bytes, escaped_key.as_bytes());
        assert_eq!(spans[0].decoded_bytes, key.as_bytes());
        assert_eq!(spans[1].raw_bytes, pem_escaped.as_bytes());
        assert_eq!(spans[1].decoded_bytes, pem_decoded.as_bytes());
        assert_eq!(spans[2].raw_bytes, nested_escaped.as_bytes());
        assert_eq!(spans[2].decoded_bytes, nested_key.as_bytes());
        assert!(spans[2].outer_decoded_bytes.is_some());
        assert_eq!(spans[3].raw_bytes, key.as_bytes());
        assert_eq!(spans[3].decoded_bytes, key.as_bytes());

        let masked = mask_raw(raw.as_bytes(), &spans);
        assert_eq!(masked.len(), raw.len());
        assert!(crate::scan::first_pattern_in(&masked, None).is_none());
        assert!(masked.starts_with(b"{\"msg\":\"before "));
        assert!(String::from_utf8_lossy(&masked).contains(" after\",\"pem\":\""));

        let ks = Keystore::in_memory();
        let (parse_stream, markers) = build_parse_stream(raw.as_bytes(), &spans, &ks).unwrap();
        assert_eq!(markers.len(), 4);
        assert!(crate::scan::first_pattern_in(&parse_stream, None).is_none());
    }

    #[test]
    fn custody_opens_only_for_ingester_and_owner_and_distinguishes_equal_length_values() {
        let mut ks = Keystore::in_memory();
        let place = Place::whole_world(test_id("world"));
        let ingester = test_id("seat");
        let other = test_id("reader");
        let owner = test_id("owner");
        let a = synth_key(&"A".repeat(40));
        let b = synth_key(&"B".repeat(40));
        assert_eq!(a.len(), b.len());

        let id_a1 = span_id(&mut ks, place, a.as_bytes(), a.as_bytes(), None).unwrap();
        let id_a2 = span_id(&mut ks, place, a.as_bytes(), a.as_bytes(), None).unwrap();
        let id_b = span_id(&mut ks, place, b.as_bytes(), b.as_bytes(), None).unwrap();
        assert_eq!(id_a1, id_a2, "identical value reuses stable reference");
        assert_ne!(
            id_a1, id_b,
            "equal-length distinct values get distinct references"
        );

        let sealed = seal_span(
            &mut ks,
            id_a1,
            place,
            ingester,
            a.as_bytes(),
            a.as_bytes(),
            None,
        )
        .unwrap();
        assert_eq!(
            open_span(&ks, &sealed, ingester, false)
                .unwrap()
                .raw
                .as_slice(),
            a.as_bytes()
        );
        assert_eq!(
            open_span(&ks, &sealed, owner, true).unwrap().raw.as_slice(),
            a.as_bytes()
        );
        assert_eq!(
            open_span(&ks, &sealed, other, false).unwrap_err().word,
            words::REVEAL_WITHOUT_BASIS
        );
    }

    #[test]
    fn subrange_reconstruction_is_exact_at_every_offset_including_mid_match() {
        for escape_first in [false, true] {
            let body = "AaBbCcDdEeFfGgHh0123456789ZzYyXxWwVvUuTt";
            let decoded_secret = format!("sk-proj-{body}");
            let raw_secret = if escape_first {
                format!("sk-proj-\\u0041{}", &body[1..])
            } else {
                decoded_secret.clone()
            };
            let raw = format!("{{\"output\":\"before {raw_secret} after\"}}");
            let raw_bytes = raw.as_bytes();
            let spans = locate_spans(raw_bytes);
            assert_eq!(spans.len(), 1);
            assert_eq!(spans[0].raw_bytes, raw_secret.as_bytes());
            assert_eq!(spans[0].decoded_bytes, decoded_secret.as_bytes());

            let masked = mask_raw(raw_bytes, &spans);
            assert_eq!(masked.len(), raw_bytes.len());
            assert!(crate::scan::first_pattern_in(&masked, None).is_none());

            for start in 0..=raw_bytes.len() {
                for len in [0usize, 1, 5, 17, 40, raw_bytes.len()] {
                    let end = raw_bytes.len().min(start + len);
                    let mut buf = masked[start..end].to_vec();
                    splice_range(
                        &mut buf,
                        start as u64,
                        spans[0].start as u64,
                        &spans[0].raw_bytes,
                    );
                    assert_eq!(&buf[..], &raw_bytes[start..end]);
                }
            }
        }
    }

    #[test]
    fn of_two_secrets_that_overlap_both_are_covered_to_their_last_byte() {
        let candidate = |start, end| Candidate {
            start,
            end,
            decoded: None,
            outer_decoded: None,
            depth: 0,
        };
        let spans = merge_candidates(b"0123456789", &[], vec![candidate(1, 5), candidate(3, 9)]);
        assert_eq!(
            spans.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>(),
            [(1, 9)]
        );
    }

    #[test]
    fn located_and_opened_span_debug_redacts_secret_bytes() {
        let raw_secret = "sk-raw-secret-0123456789-alpha";
        let decoded_secret = "sk-dec-secret-9876543210-beta";
        let outer_secret = "sk-out-secret-1122334455-gamma";
        let located = LocatedSpan {
            start: 12,
            end: 42,
            raw_bytes: raw_secret.as_bytes().to_vec(),
            decoded_bytes: decoded_secret.as_bytes().to_vec(),
            outer_decoded_bytes: Some(outer_secret.as_bytes().to_vec()),
        };
        let mut ks = Keystore::in_memory();
        let place = Place::whole_world(test_id("world-debug"));
        let ingester = test_id("seat-debug");
        let id = span_id(
            &mut ks,
            place,
            raw_secret.as_bytes(),
            decoded_secret.as_bytes(),
            Some(outer_secret.as_bytes()),
        )
        .unwrap();
        let sealed = seal_span(
            &mut ks,
            id,
            place,
            ingester,
            raw_secret.as_bytes(),
            decoded_secret.as_bytes(),
            Some(outer_secret.as_bytes()),
        )
        .unwrap();
        let opened = open_span(&ks, &sealed, ingester, false).unwrap();

        let located_dbg = format!("{located:?}");
        let opened_dbg = format!("{opened:?}");
        let byte_list = |value: &str| {
            format!("{:?}", value.as_bytes())
                .trim_matches(['[', ']'])
                .to_owned()
        };
        for secret in [raw_secret, decoded_secret, outer_secret] {
            let bytes = byte_list(secret);
            assert!(
                !located_dbg.contains(secret) && !located_dbg.contains(&bytes),
                "LocatedSpan Debug leaked secret bytes: {located_dbg}"
            );
            assert!(
                !opened_dbg.contains(secret) && !opened_dbg.contains(&bytes),
                "OpenedSpan Debug leaked secret bytes: {opened_dbg}"
            );
        }
        assert!(located_dbg.contains("LocatedSpan"));
        assert!(located_dbg.contains("start: 12"));
        assert!(located_dbg.contains("end: 42"));
        assert!(located_dbg.contains(&format!("raw_len: {}", raw_secret.len())));
        assert!(located_dbg.contains(&format!("decoded_len: {}", decoded_secret.len())));
        assert!(located_dbg.contains(&format!("outer_decoded_len: Some({})", outer_secret.len())));
        assert!(opened_dbg.contains("OpenedSpan"));
        assert!(opened_dbg.contains(&format!("raw_len: {}", raw_secret.len())));
        assert!(opened_dbg.contains(&format!("decoded_len: {}", decoded_secret.len())));
        assert!(opened_dbg.contains(&format!("outer_decoded_len: Some({})", outer_secret.len())));
    }
}
