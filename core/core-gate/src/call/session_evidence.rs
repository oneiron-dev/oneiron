//! Trusted Gate ingress and reply-boundary custody for imported session evidence.
//!
//! - On `import.session`: reassembles piecewise uploads under AEAD custody (`gate.session_upload`),
//!   scans the intact stream and decoded JSON fields with `core_secret::session_evidence`, seals
//!   ONLY matched spans into `gate.session_span` (write-once per `(place, span_id)` so replay or
//!   re-linking never changes who ingested a span), masks the stream with offset-preserving `*`
//!   bytes, and delivers an ephemeral scan-clean marker stream to `pack-source-import` so no clear
//!   secret ever enters a pack put, staged blob, held row, receipt, or work item.
//! - On nested `talk.session.ingest` inside `import.session`: atomically commits new span custody
//!   rows (`gate.session_span`) and opaque session/binding/message span maps (`gate.session_binding`)
//!   in the keeper's commit (`out.bound`).
//! - On direct (`Origin::Host`) `talk.read.session` replies: reconstructs exact original bytes and
//!   fields at the reply boundary ONLY for each span's authenticated ingester or an Owner; other
//!   place readers and nested consumers/search/models receive the usable `*`-masked view.

use super::{BodyOut, Flight, Judged, Ran, ReadState, hands, run_body_with_input, shallow_read};
use crate::Gate;
use crate::kinds::{
    KIND_SESSION_BINDING, KIND_SESSION_SPAN, KIND_SESSION_UPLOAD, TABLE_SESSION_BINDING,
    TABLE_SESSION_SPAN, TABLE_SESSION_UPLOAD,
};
use crate::types::{CallId, Origin, Times};
use core_base::fingerprint::{Id, Purpose};
use core_base::hex;
use core_base::register::{Name, Refusal};
use core_pack_api::ActInput;
use core_rows::conversation::{
    ConversationId, MessageBody, MessageId, SessionId, TABLE_SESSION, TurnId, message_key,
    session_key,
};
use core_rows::scope::Place;
use core_rows::store::{Batch, BlobHash, Draft, Expected, RowKey, View, Want};
use core_secret::WrapKeyHandle;
use core_secret::envelope::Envelope;
use core_secret::session_evidence::{
    SealedSessionSpan, build_parse_stream, locate_spans, mask_raw, open_span, open_upload_piece,
    retire_keys, seal_span, seal_upload_piece, span_id, splice_range,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const PACK_IMPORT: &str = "import";
const VERB_IMPORT_SESSION: &str = "import.session";
const PACK_TALK: &str = "talk";
const VERB_TALK_SESSION_INGEST: &str = "talk.session.ingest";
const VERB_TALK_READ_SESSION: &str = "talk.read.session";

/// Magic prefix for the Gate-delivered `import.session` envelope handed to `pack-source-import`.
const ENVELOPE_MAGIC: &[u8; 8] = b"ONEIRON\x01";

const PURPOSE_UPLOAD_PREFIX: Purpose = Purpose::new("gate.session_upload");
const PURPOSE_TALK_IMPORT: Purpose = Purpose::new("talk.import");

/// Wrapping keys minted or consumed by an in-flight session evidence act, retired cleanly on
/// commit or rollback.
#[derive(Default, Debug)]
pub(crate) struct CommitWraps {
    pub(crate) retire_on_commit: Vec<WrapKeyHandle>,
    pub(crate) retire_on_rollback: Vec<WrapKeyHandle>,
}

impl CommitWraps {
    fn is_empty(&self) -> bool {
        self.retire_on_commit.is_empty() && self.retire_on_rollback.is_empty()
    }
}

/// Active span custody records prepared by `import.session` for its nested `talk.session.ingest`.
#[derive(Debug)]
pub(crate) struct PendingSessionSpans {
    place: Place,
    span_drafts: Vec<(RowKey, Draft)>,
    spans_meta: BTreeMap<Id, SpanLengths>,
    newly_sealed_wraps: Vec<WrapKeyHandle>,
    committed_by_ingest: bool,
}

#[derive(Clone, Copy, Debug)]
struct SpanLengths {
    outer_decoded_length: Option<u64>,
}

struct Wiped(Vec<u8>);
impl Drop for Wiped {
    fn drop(&mut self) {
        self.0.fill(0);
    }
}

// ---- Mirror wire forms (zero pack crate dependency) -------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SessionAsked {
    harness: String,
    native: String,
    parent: Option<String>,
    bytes: Vec<u8>,
    room: Option<String>,
    turn: Option<String>,
    snapshot: Option<String>,
    offset: Option<u64>,
    total: Option<u64>,
    project: Option<String>,
    task: Option<String>,
    task_type_revision: Option<String>,
    attempt: Option<String>,
    actor: Option<String>,
    call: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct SessionImportedWire {
    session: Option<Id>,
    added: Option<u64>,
    next: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct GateIngressSpan {
    reference: Id,
    offset: u64,
    raw_length: u64,
    decoded_length: u64,
    outer_decoded_length: Option<u64>,
    marker: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct GateSessionEnvelope {
    args: SessionAsked,
    parse_bytes: Vec<u8>,
    spans: Vec<GateIngressSpan>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TalkParent {
    session: String,
    message_id: Option<String>,
    spawn_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct TalkRoomLink {
    room: Id,
    turn: Id,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TalkSealedSpan {
    reference: Id,
    offset: u64,
    length: u64,
    fields: Vec<(String, u64, u64)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TalkIngestSession {
    source: String,
    native_session: String,
    root: Option<String>,
    parent: Option<TalkParent>,
    thread: Option<Id>,
    links: Vec<TalkRoomLink>,
    messages_json: Vec<u8>,
    raw: Vec<u8>,
    metadata_json: Vec<u8>,
    spans: Vec<TalkSealedSpan>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TalkAssociation {
    message_id: String,
    turn: Id,
    message: Id,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TalkIngested {
    session: Id,
    added: u64,
    conversation: Id,
    associations: Vec<TalkAssociation>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TalkReadSessionArgs {
    session: Id,
    after: Option<String>,
    binding: Option<Id>,
    offset: Option<u64>,
}

// ---- Stored Gate-local rows -------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
struct UploadChunkRow {
    wrap: WrapKeyHandle,
    sealed: Envelope,
    offset: u64,
    len: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum SpanKind {
    Raw,
    Decoded,
    OuterDecoded,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct BlobSpan {
    offset: u64,
    length: u64,
    reference: Id,
    kind: SpanKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct FieldSpan {
    pointer: String,
    offset: u64,
    length: u64,
    reference: Id,
    kind: SpanKind,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct BlobBindingRow {
    place: Place,
    spans: Vec<BlobSpan>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FieldBindingRow {
    place: Place,
    fields: Vec<FieldSpan>,
}

// ---- Key construction -------------------------------------------------------------------------

fn span_key(place: Place, span_id: Id) -> RowKey {
    let place_bytes = postcard::to_allocvec(&place).expect("place encodes");
    let mut key = Vec::with_capacity(place_bytes.len() + 33);
    key.extend_from_slice(&place_bytes);
    key.extend_from_slice(&span_id.to_stored());
    RowKey::new(TABLE_SESSION_SPAN, key)
}

fn binding_key(tag: &[u8; 4], session: Id, target: Id) -> RowKey {
    let mut key = Vec::with_capacity(33 + 4 + 33);
    key.extend_from_slice(&session.to_stored());
    key.extend_from_slice(tag);
    key.extend_from_slice(&target.to_stored());
    RowKey::new(TABLE_SESSION_BINDING, key)
}

fn session_binding_prefix(session: Id) -> Vec<u8> {
    session.to_stored().to_vec()
}

fn upload_prefix(
    place: Place,
    actor: Id,
    harness: &str,
    native: &str,
    snapshot: &str,
    total: u64,
) -> Vec<u8> {
    let place_bytes = postcard::to_allocvec(&place).expect("place encodes");
    let total_bytes = total.to_be_bytes();
    let id = Id::of(
        PURPOSE_UPLOAD_PREFIX,
        &[
            &place_bytes,
            &actor.to_stored(),
            harness.as_bytes(),
            b"\0",
            native.as_bytes(),
            b"\0",
            snapshot.as_bytes(),
            &total_bytes,
        ],
    );
    id.to_stored().to_vec()
}

fn upload_chunk_key(prefix: &[u8], index: u64) -> RowKey {
    let mut key = Vec::with_capacity(prefix.len() + 8);
    key.extend_from_slice(prefix);
    key.extend_from_slice(&index.to_be_bytes());
    RowKey::new(TABLE_SESSION_UPLOAD, key)
}

fn invalid_input(why: impl Into<String>) -> Refusal {
    Refusal::new(Name::new("import.input_unreadable"), why.into())
}

fn encode_gate_envelope(env: &GateSessionEnvelope) -> Vec<u8> {
    let body = postcard::to_allocvec(env).expect("gate session envelope encodes");
    let mut out = Vec::with_capacity(ENVELOPE_MAGIC.len() + body.len());
    out.extend_from_slice(ENVELOPE_MAGIC);
    out.extend_from_slice(&body);
    out
}

fn raw_binding_id(sk: &RowKey, raw_hash: BlobHash, spans: &[TalkSealedSpan]) -> Id {
    let data = if spans.is_empty() {
        postcard::to_allocvec(&(sk, raw_hash)).expect("raw binding encodes")
    } else {
        postcard::to_allocvec(&(sk, raw_hash, spans)).expect("raw binding with spans encodes")
    };
    Id::of(PURPOSE_TALK_IMPORT, &[b"raw", &data])
}

// ---- Public Gate hooks ------------------------------------------------------------------------

/// Prevents `import.session` carrying clear Secret matches or piecewise upload bytes from being
/// stored in a `gate.held` row before custody sealing runs.
pub(super) fn forbid_hold_with_secret(judged: &Judged) -> Result<(), Refusal> {
    if judged.owner.as_str() != PACK_IMPORT || judged.verb.name.as_str() != VERB_IMPORT_SESSION {
        return Ok(());
    }
    let Ok(args) = postcard::from_bytes::<SessionAsked>(&judged.input.args) else {
        return Ok(());
    };
    if args.snapshot.is_some() || !locate_spans(&args.bytes).is_empty() {
        return Err(Refusal::new(
            super::words::VALUE_NEVER_HELD,
            "import.session carries secret evidence or piecewise bytes and is never retained in a held row",
        ));
    }
    Ok(())
}

/// Retires consumed upload keys after a commit lands.
pub(super) fn on_commit(gate: &mut Gate, call: &CallId) {
    if let Some(wraps) = gate.session_commit_wraps.remove(call) {
        let _ = retire_keys(&mut gate.keystore, &wraps.retire_on_commit);
    }
}

/// Retires newly minted wrapping keys when an act fails, rolls back, or goes stale.
pub(super) fn on_rollback(gate: &mut Gate, call: &CallId) {
    if let Some(wraps) = gate.session_commit_wraps.remove(call) {
        let _ = retire_keys(&mut gate.keystore, &wraps.retire_on_rollback);
    }
}

/// Cleans up `gate.session_binding` rows whenever `memory.erase` deletes a `memory.session` row.
pub(super) fn erased_bindings(view: &dyn View, batch: &Batch) -> Batch {
    let mut out = Batch::new();
    for want in &batch.wants {
        let Want::Delete(key) = want else {
            continue;
        };
        if key.table != TABLE_SESSION || key.key.len() < 33 {
            continue;
        }
        let Some(session_id) = Id::from_stored(&key.key[key.key.len() - 33..]) else {
            continue;
        };
        let prefix = session_binding_prefix(session_id);
        for (raw_key, _) in view.scan(&TABLE_SESSION_BINDING, &prefix) {
            out = out.delete(RowKey::new(TABLE_SESSION_BINDING, raw_key));
        }
    }
    out
}

/// Gate body-execution wrapper for `import.session` and nested `talk.session.ingest`, falling
/// through to [`relay::run_body_guarded`] for every other verb.
pub(super) fn run_body_guarded(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    times: Times,
) -> Result<Ran, Refusal> {
    if judged.owner.as_str() == PACK_IMPORT && judged.verb.name.as_str() == VERB_IMPORT_SESSION {
        return run_import_session(gate, read, f, judged, times);
    }
    if judged.owner.as_str() == PACK_TALK && judged.verb.name.as_str() == VERB_TALK_SESSION_INGEST {
        return run_talk_session_ingest(gate, read, f, judged, times);
    }
    shallow_read::run_body_or_fetch(gate, read, f, judged, times)
}

/// Reconstructs authorized Secret spans at the trusted reply boundary for direct
/// `talk.read.session` calls, and strips span metadata for nested consumers.
pub(super) fn reconstruct_reply(
    gate: &Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    output: Vec<u8>,
) -> Vec<u8> {
    if judged.owner.as_str() != PACK_TALK || judged.verb.name.as_str() != VERB_TALK_READ_SESSION {
        return output;
    }
    let Ok(args) = postcard::from_bytes::<TalkReadSessionArgs>(&judged.input.args) else {
        return output;
    };
    let Ok(json_bytes) = postcard::from_bytes::<Vec<u8>>(&output) else {
        return output;
    };
    let Ok(mut doc) = Json::parse(&json_bytes) else {
        return output;
    };

    // Nested consumers, jobs, work tries, and hearing entries ALWAYS see span-masked evidence.
    if !matches!(f.origin, Origin::Host { .. }) || f.heard.is_some() {
        if let Json::Obj(entries) = &mut doc {
            entries.retain(|(k, _)| k != "spans");
            return encode_session_read(&doc).unwrap_or(output);
        }
        return output;
    }

    let snap = gate.store.snapshot();
    let owners: BTreeSet<Id> = read.folded.owners().iter().map(|o| o.0).collect();
    let actor_id = judged.actor.holder().id;
    let actor_is_owner = owners.contains(&actor_id);
    let for_whom_id = judged.for_whom.id;
    let for_whom_is_owner = owners.contains(&for_whom_id);

    let open_authorized =
        |place: Place, reference: Id| -> Option<core_secret::session_evidence::OpenedSpan> {
            let row = snap.get(&span_key(place, reference))?;
            let sealed: SealedSessionSpan = row.read_in_form().ok()?;
            let actor_ok = actor_id == sealed.ingester || actor_is_owner;
            let for_whom_ok = for_whom_id == sealed.ingester || for_whom_is_owner;
            if !actor_ok || !for_whom_ok {
                return None;
            }
            open_span(&gate.keystore, &sealed, actor_id, actor_is_owner).ok()
        };

    if let Some(binding) = args.binding {
        let Some(row) = snap.get(&binding_key(b"blob", args.session, binding)) else {
            return output;
        };
        let Ok(bound) = row.read_in_form::<BlobBindingRow>() else {
            return output;
        };
        let Some(bytes_val) = doc.get_mut("bytes") else {
            return output;
        };
        let Some(mut bytes) = json_to_bytes(bytes_val) else {
            return output;
        };
        let range_offset = args.offset.unwrap_or(0);
        let mut changed = false;
        for bs in &bound.spans {
            let Some(opened) = open_authorized(bound.place, bs.reference) else {
                continue;
            };
            let replacement: &[u8] = match bs.kind {
                SpanKind::Raw => opened.raw.as_slice(),
                SpanKind::Decoded => opened.decoded.as_slice(),
                SpanKind::OuterDecoded => opened
                    .outer_decoded
                    .as_deref()
                    .map(Vec::as_slice)
                    .unwrap_or(opened.decoded.as_slice()),
            };
            splice_range(&mut bytes, range_offset, bs.offset, replacement);
            changed = true;
        }
        if !changed {
            return output;
        }
        *bytes_val = bytes_to_json(&bytes);
        return encode_session_read(&doc).unwrap_or(output);
    }

    // Page read: reconstruct authorized spans in messages and metadata.
    let mut any_custody = false;
    let mut opened_refs: BTreeSet<Id> = BTreeSet::new();
    let mut changed = false;

    if let Some(Json::Arr(messages)) = doc.get_mut("messages") {
        for msg in messages.iter_mut() {
            let Some(msg_rev) = msg.get("message").and_then(json_as_id) else {
                continue;
            };
            let Some(row) = snap.get(&binding_key(b"msg\0", args.session, msg_rev)) else {
                continue;
            };
            let Ok(bound) = row.read_in_form::<FieldBindingRow>() else {
                continue;
            };
            any_custody = true;
            if apply_field_spans(msg, &bound, &open_authorized, &mut opened_refs) {
                changed = true;
            }
        }
    }

    let raw_binding = doc
        .get("raw")
        .and_then(|r| r.get("binding"))
        .and_then(json_as_id);
    if let Some(raw_binding) = raw_binding {
        if let Some(row) = snap.get(&binding_key(b"blob", args.session, raw_binding))
            && let Ok(bound) = row.read_in_form::<BlobBindingRow>()
        {
            any_custody = true;
            for bs in &bound.spans {
                if open_authorized(bound.place, bs.reference).is_some() {
                    opened_refs.insert(bs.reference);
                }
            }
        }
        if let Some(row) = snap.get(&binding_key(b"meta", args.session, raw_binding))
            && let Ok(bound) = row.read_in_form::<FieldBindingRow>()
        {
            any_custody = true;
            if let Some(meta) = doc.get_mut("metadata")
                && apply_field_spans(meta, &bound, &open_authorized, &mut opened_refs)
            {
                changed = true;
            }
        }
    }

    // If this session has real Gate custody bindings, filter `spans` to only spans this caller
    // is actually authorized to open (and remove `spans` if empty). Sessions without Gate custody
    // bindings (e.g., direct `talk.session.ingest` tests) keep `pack-talk`'s reply untouched.
    if any_custody && let Json::Obj(entries) = &mut doc {
        if let Some(pos) = entries.iter().position(|(k, _)| k == "spans") {
            let keep_any = match &mut entries[pos].1 {
                Json::Arr(list) => {
                    list.retain(|item| {
                        item.get("reference")
                            .and_then(json_as_id)
                            .is_some_and(|id| opened_refs.contains(&id))
                    });
                    !list.is_empty()
                }
                _ => false,
            };
            if !keep_any {
                entries.remove(pos);
            }
            changed = true;
        }
    }

    if !changed {
        return output;
    }
    encode_session_read(&doc).unwrap_or(output)
}

fn apply_field_spans(
    target: &mut Json,
    bound: &FieldBindingRow,
    open_authorized: &impl Fn(Place, Id) -> Option<core_secret::session_evidence::OpenedSpan>,
    opened_refs: &mut BTreeSet<Id>,
) -> bool {
    let mut by_pointer: BTreeMap<&str, Vec<&FieldSpan>> = BTreeMap::new();
    for fs in &bound.fields {
        by_pointer.entry(fs.pointer.as_str()).or_default().push(fs);
    }
    let mut changed = false;
    for (ptr, mut list) in by_pointer {
        // Apply highest offset first so earlier offsets stay invariant.
        list.sort_by(|a, b| b.offset.cmp(&a.offset));
        let Some(Json::Str(s)) = target.pointer_mut(ptr) else {
            continue;
        };
        for fs in list {
            let Some(opened) = open_authorized(bound.place, fs.reference) else {
                continue;
            };
            opened_refs.insert(fs.reference);
            let replacement: &[u8] = match fs.kind {
                SpanKind::Raw => opened.raw.as_slice(),
                SpanKind::Decoded => opened.decoded.as_slice(),
                SpanKind::OuterDecoded => opened
                    .outer_decoded
                    .as_deref()
                    .map(Vec::as_slice)
                    .unwrap_or(opened.decoded.as_slice()),
            };
            let Ok(rep_str) = std::str::from_utf8(replacement) else {
                continue;
            };
            let Ok(start) = usize::try_from(fs.offset) else {
                continue;
            };
            let Ok(len) = usize::try_from(fs.length) else {
                continue;
            };
            let Some(end) = start.checked_add(len) else {
                continue;
            };
            if end <= s.len() && s.is_char_boundary(start) && s.is_char_boundary(end) {
                s.replace_range(start..end, rep_str);
                changed = true;
            }
        }
    }
    changed
}

// ---- `import.session` ingress -----------------------------------------------------------------

fn run_import_session(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    times: Times,
) -> Result<Ran, Refusal> {
    let Ok(orig_frame) = postcard::from_bytes::<ActInput>(&f.input) else {
        return run_body_with_input(gate, f, judged, times, &f.input);
    };
    let Ok(mut args) = postcard::from_bytes::<SessionAsked>(&orig_frame.args) else {
        return run_body_with_input(gate, f, judged, times, &f.input);
    };

    let place = judged.input.place;
    let ingester = judged.actor.holder().id;
    let mut upload_cleanup = Batch::new();
    let mut retire_on_commit = Vec::new();

    // 1. Reassemble piecewise uploads under keystore AEAD custody before scanning.
    let full_raw: Wiped = if let Some(snapshot) = args.snapshot.clone() {
        let Some(offset) = args.offset else {
            return Err(invalid_input("piecewise import.session requires offset"));
        };
        let Some(total) = args.total else {
            return Err(invalid_input("piecewise import.session requires total"));
        };
        let piece_len = args.bytes.len() as u64;
        let Some(piece_end) = offset.checked_add(piece_len) else {
            return Err(invalid_input("piece offset + len overflows"));
        };
        if piece_end > total {
            return Err(invalid_input("piece exceeds declared total byte count"));
        }
        let prefix = upload_prefix(
            place,
            ingester,
            &args.harness,
            &args.native,
            &snapshot,
            total,
        );
        let existing: Vec<(RowKey, UploadChunkRow)> = read
            .snapshot
            .scan(&TABLE_SESSION_UPLOAD, &prefix)
            .into_iter()
            .filter_map(|(k, r)| {
                Some((RowKey::new(TABLE_SESSION_UPLOAD, k), r.read_in_form().ok()?))
            })
            .collect();
        let received: u64 = existing.iter().map(|(_, c)| c.len).sum();
        if offset > received {
            return Err(invalid_input(format!(
                "piece offset {offset} leaves a gap after {received} received bytes"
            )));
        }

        // Duplicate or already-received prefix while more pieces remain: acknowledge `next`.
        if piece_end <= received && received < total {
            return Ok(Ran::Answered(piece_ack_out(received, Batch::new())));
        }

        let skip = (received - offset) as usize;
        let new_bytes = &args.bytes[skip..];
        let new_received = received + new_bytes.len() as u64;

        if new_received < total {
            let chunk_idx = existing.len() as u64;
            let key = upload_chunk_key(&prefix, chunk_idx);
            let (wrap, sealed) = seal_upload_piece(&mut gate.keystore, &key.key, new_bytes)?;
            let row = UploadChunkRow {
                wrap,
                sealed,
                offset: received,
                len: new_bytes.len() as u64,
            };
            let draft = Draft::in_form(key.clone(), KIND_SESSION_UPLOAD, place, &row)
                .map_err(|_| invalid_input("failed to encode upload piece"))?;
            let bound = Batch::new().expect(key, Expected::Absent).put(draft);
            gate.session_commit_wraps.insert(
                f.call,
                CommitWraps {
                    retire_on_commit: Vec::new(),
                    retire_on_rollback: vec![wrap],
                },
            );
            return Ok(Ran::Answered(piece_ack_out(new_received, bound)));
        }

        // Final piece reached: reassemble the intact byte stream in memory.
        let total_usize =
            usize::try_from(total).map_err(|_| invalid_input("total exceeds platform size"))?;
        let mut combined = Vec::with_capacity(total_usize);
        for (key, chunk) in existing {
            let plain = open_upload_piece(&gate.keystore, &chunk.wrap, &key.key, &chunk.sealed)?;
            combined.extend_from_slice(&plain);
            upload_cleanup = upload_cleanup.delete(key);
            retire_on_commit.push(chunk.wrap);
        }
        combined.extend_from_slice(new_bytes);
        if combined.len() != total_usize {
            combined.fill(0);
            return Err(invalid_input("reassembled length does not match total"));
        }
        Wiped(combined)
    } else {
        if args.offset.is_some() || args.total.is_some() {
            return Err(invalid_input("offset and total require snapshot"));
        }
        Wiped(std::mem::take(&mut args.bytes))
    };

    // Clear piece metadata before handing the intact stream to `pack-source-import`.
    args.snapshot = None;
    args.offset = None;
    args.total = None;

    // 2. Locate Secret matches on the intact byte stream and JSON-decoded fields.
    let located = locate_spans(&full_raw.0);
    let mut span_drafts = Vec::new();
    let mut spans_meta = BTreeMap::new();
    let mut newly_sealed_wraps = Vec::new();
    let mut seen_refs: BTreeMap<Id, ()> = BTreeMap::new();
    let mut ingress_spans = Vec::with_capacity(located.len());

    let delivery_input = if located.is_empty() {
        args.bytes = full_raw.0.clone();
        let mut frame = orig_frame;
        frame.args = postcard::to_allocvec(&args).expect("session args encode");
        frame.encode()
    } else {
        let masked_raw = mask_raw(&full_raw.0, &located);
        let (parse_bytes, markers) = build_parse_stream(&full_raw.0, &located, &gate.keystore)?;
        for (loc, marker) in located.iter().zip(markers.into_iter()) {
            let ref_id = span_id(
                &mut gate.keystore,
                place,
                &loc.raw_bytes,
                &loc.decoded_bytes,
                loc.outer_decoded_bytes.as_deref(),
            )?;
            let skey = span_key(place, ref_id);
            if read.snapshot.get(&skey).is_none() && seen_refs.insert(ref_id, ()).is_none() {
                match seal_span(
                    &mut gate.keystore,
                    ref_id,
                    place,
                    ingester,
                    &loc.raw_bytes,
                    &loc.decoded_bytes,
                    loc.outer_decoded_bytes.as_deref(),
                ) {
                    Ok(record) => {
                        let wrap = record.wrap;
                        let draft = Draft::in_form(skey.clone(), KIND_SESSION_SPAN, place, &record)
                            .map_err(|_| invalid_input("failed to encode sealed span"))?;
                        span_drafts.push((skey, draft));
                        newly_sealed_wraps.push(wrap);
                    }
                    Err(err) => {
                        let _ = retire_keys(&mut gate.keystore, &newly_sealed_wraps);
                        return Err(err);
                    }
                }
            }
            spans_meta.insert(
                ref_id,
                SpanLengths {
                    outer_decoded_length: loc.outer_decoded_bytes.as_ref().map(|b| b.len() as u64),
                },
            );
            ingress_spans.push(GateIngressSpan {
                reference: ref_id,
                offset: loc.start as u64,
                raw_length: loc.raw_bytes.len() as u64,
                decoded_length: loc.decoded_bytes.len() as u64,
                outer_decoded_length: loc.outer_decoded_bytes.as_ref().map(|b| b.len() as u64),
                marker,
            });
        }
        args.bytes = masked_raw;
        let env = GateSessionEnvelope {
            args,
            parse_bytes,
            spans: ingress_spans,
        };
        let mut frame = orig_frame;
        frame.args = encode_gate_envelope(&env);
        frame.encode()
    };

    // Clear plaintext from memory before entering the pack body.
    drop(full_raw);

    let prev_pending = gate.pending_session_evidence.take();
    if !located.is_empty() {
        gate.pending_session_evidence = Some(PendingSessionSpans {
            place,
            span_drafts,
            spans_meta,
            newly_sealed_wraps,
            committed_by_ingest: false,
        });
    }

    let ran = run_body_with_input(gate, f, judged, times, &delivery_input);
    let finished_pending = gate.pending_session_evidence.take();
    gate.pending_session_evidence = prev_pending;

    match ran {
        Ok(Ran::Answered(mut out)) => {
            let wraps = CommitWraps {
                retire_on_commit,
                retire_on_rollback: Vec::new(),
            };
            if let Some(pending) = finished_pending
                && !pending.committed_by_ingest
            {
                let _ = retire_keys(&mut gate.keystore, &pending.newly_sealed_wraps);
            }
            out.bound = out.bound.and(upload_cleanup);
            if !wraps.is_empty() {
                gate.session_commit_wraps.insert(f.call, wraps);
            }
            Ok(Ran::Answered(out))
        }
        Ok(Ran::WaitsOn(held, random, awaited)) => {
            if let Some(pending) = finished_pending
                && !pending.committed_by_ingest
            {
                let _ = retire_keys(&mut gate.keystore, &pending.newly_sealed_wraps);
            }
            Ok(Ran::WaitsOn(held, random, awaited))
        }
        Err(err) => {
            if let Some(pending) = finished_pending
                && !pending.committed_by_ingest
            {
                let _ = retire_keys(&mut gate.keystore, &pending.newly_sealed_wraps);
            }
            Err(err)
        }
    }
}

fn piece_ack_out(next: u64, bound: Batch) -> BodyOut {
    let output = postcard::to_allocvec(&SessionImportedWire {
        session: None,
        added: None,
        next: Some(next),
    })
    .expect("piece ack encodes");
    BodyOut {
        output,
        exact_grants: None,
        batch: Batch::new(),
        acts: Vec::new(),
        outside: Vec::new(),
        bound,
        gate_ops: Vec::new(),
        shown: Vec::new(),
        sources: core_scope::reader::Sources::Proved(Vec::new()),
        served: Vec::new(),
        read_inside: Vec::new(),
        asked: Vec::new(),
        after: hands::After::Nothing,
        staged: Default::default(),
        read_bytes: false,
        arms: Vec::new(),
        work: Vec::new(),
        work_about: Vec::new(),
        next: Default::default(),
        made: Default::default(),
        ends_in: None,
        named: Default::default(),
        paid: Default::default(),
        floor: None,
        owner_access: None,
        run_facts: Vec::new(),
        searched: false,
        partial: false,
    }
}

// ---- Nested `talk.session.ingest` span & binding commit ---------------------------------------

fn run_talk_session_ingest(
    gate: &mut Gate,
    _read: &ReadState,
    f: &Flight,
    judged: &Judged,
    times: Times,
) -> Result<Ran, Refusal> {
    let ran = run_body_with_input(gate, f, judged, times, &f.input)?;
    let Ran::Answered(mut out) = ran else {
        return Ok(ran);
    };
    let Some(pending) = gate.pending_session_evidence.as_mut() else {
        return Ok(Ran::Answered(out));
    };
    let Ok(ingest) = postcard::from_bytes::<TalkIngestSession>(&judged.input.args) else {
        return Ok(Ran::Answered(out));
    };
    if ingest.spans.is_empty() {
        return Ok(Ran::Answered(out));
    }
    let Ok(ingested) = postcard::from_bytes::<TalkIngested>(&out.output) else {
        return Ok(Ran::Answered(out));
    };

    let snap = gate.store.snapshot();
    let place = pending.place;
    let conv = ConversationId(ingested.conversation);
    let sess = SessionId(ingested.session);
    let sk = session_key(conv, sess);

    // 1. Put newly sealed `TABLE_SESSION_SPAN` rows (write-once: skip if already committed).
    let mut bound = Batch::new();
    for (key, draft) in pending.span_drafts.drain(..) {
        if snap.get(&key).is_none() {
            bound = bound.expect(key, Expected::Absent).put(draft);
        }
    }

    // 2. Bind raw snapshot bytes (`raw.binding`) to exact raw spans.
    let raw_hash = BlobHash::of(&ingest.raw);
    let raw_binding = raw_binding_id(&sk, raw_hash, &ingest.spans);
    let mut blob_bindings: BTreeMap<Id, Vec<BlobSpan>> = BTreeMap::new();
    let raw_spans: Vec<BlobSpan> = ingest
        .spans
        .iter()
        .map(|s| BlobSpan {
            offset: s.offset,
            length: s.length,
            reference: s.reference,
            kind: SpanKind::Raw,
        })
        .collect();
    blob_bindings.insert(raw_binding, raw_spans);

    // 3. Bind inline message fields, bound large message fields, and metadata fields.
    let orig_messages: Vec<Json> = Json::parse(&ingest.messages_json)
        .ok()
        .and_then(|j| match j {
            Json::Arr(items) => Some(items),
            _ => None,
        })
        .unwrap_or_default();

    let mut msg_bindings: BTreeMap<Id, Vec<FieldSpan>> = BTreeMap::new();
    let mut meta_fields: Vec<FieldSpan> = Vec::new();
    let mut stored_msg_cache: BTreeMap<usize, Option<Json>> = BTreeMap::new();

    for span in &ingest.spans {
        let outer_len = pending
            .spans_meta
            .get(&span.reference)
            .and_then(|m| m.outer_decoded_length);
        for (ptr, offset, length) in &span.fields {
            let kind = if outer_len == Some(*length) {
                SpanKind::OuterDecoded
            } else {
                SpanKind::Decoded
            };
            if let Some(sub) = ptr.strip_prefix("/metadata") {
                meta_fields.push(FieldSpan {
                    pointer: sub.to_owned(),
                    offset: *offset,
                    length: *length,
                    reference: span.reference,
                    kind,
                });
                continue;
            }
            let Some((msg_idx, sub_ptr)) = parse_message_pointer(ptr) else {
                continue;
            };
            let Some(assoc) = ingested.associations.get(msg_idx) else {
                continue;
            };
            let stored_msg = stored_msg_cache.entry(msg_idx).or_insert_with(|| {
                let mk = message_key(conv, TurnId(assoc.turn), MessageId(assoc.message));
                let row = snap.get(&mk)?;
                let body: MessageBody = row.read_in_form().ok()?;
                let (msg_json, _) = postcard::take_from_bytes::<Vec<u8>>(&body.kept).ok()?;
                Json::parse(&msg_json).ok()
            });
            let Some(stored_msg) = stored_msg.as_ref() else {
                continue;
            };
            match stored_msg.pointer(sub_ptr) {
                Some(Json::Str(_)) => {
                    msg_bindings
                        .entry(assoc.message)
                        .or_default()
                        .push(FieldSpan {
                            pointer: sub_ptr.to_owned(),
                            offset: *offset,
                            length: *length,
                            reference: span.reference,
                            kind,
                        });
                }
                Some(obj @ Json::Obj(_)) if binding_descriptor_id(obj).is_some() => {
                    let field_binding = binding_descriptor_id(obj).expect("checked");
                    blob_bindings
                        .entry(field_binding)
                        .or_default()
                        .push(BlobSpan {
                            offset: *offset,
                            length: *length,
                            reference: span.reference,
                            kind,
                        });
                }
                None => {
                    // Large non-string JSON object/array ancestor was bound into a blob by Talk.
                    if let Some((anc_ptr, field_binding, rel_ptr)) =
                        find_bound_ancestor(stored_msg, sub_ptr)
                        && let Some(orig_anc) =
                            orig_messages.get(msg_idx).and_then(|m| m.pointer(anc_ptr))
                        && let Some(blob_offset) =
                            locate_in_serialized_json(orig_anc, rel_ptr, *offset, *length)
                    {
                        blob_bindings
                            .entry(field_binding)
                            .or_default()
                            .push(BlobSpan {
                                offset: blob_offset,
                                length: *length,
                                reference: span.reference,
                                kind,
                            });
                    }
                }
                _ => {}
            }
        }
    }

    for (binding, spans) in blob_bindings {
        let key = binding_key(b"blob", ingested.session, binding);
        let row = BlobBindingRow { place, spans };
        let draft = Draft::in_form(key, KIND_SESSION_BINDING, place, &row)
            .map_err(|_| invalid_input("failed to encode blob span binding"))?;
        bound = bound.put(draft);
    }
    for (msg_rev, fields) in msg_bindings {
        let key = binding_key(b"msg\0", ingested.session, msg_rev);
        let row = FieldBindingRow { place, fields };
        let draft = Draft::in_form(key, KIND_SESSION_BINDING, place, &row)
            .map_err(|_| invalid_input("failed to encode message span binding"))?;
        bound = bound.put(draft);
    }
    if !meta_fields.is_empty() {
        let key = binding_key(b"meta", ingested.session, raw_binding);
        let row = FieldBindingRow {
            place,
            fields: meta_fields,
        };
        let draft = Draft::in_form(key, KIND_SESSION_BINDING, place, &row)
            .map_err(|_| invalid_input("failed to encode metadata span binding"))?;
        bound = bound.put(draft);
    }

    let rollback_wraps = std::mem::take(&mut pending.newly_sealed_wraps);
    pending.committed_by_ingest = true;
    if !rollback_wraps.is_empty() {
        gate.session_commit_wraps.insert(
            f.call,
            CommitWraps {
                retire_on_commit: Vec::new(),
                retire_on_rollback: rollback_wraps,
            },
        );
    }
    out.bound = out.bound.and(bound);
    Ok(Ran::Answered(out))
}

fn parse_message_pointer(ptr: &str) -> Option<(usize, &str)> {
    let rest = ptr.strip_prefix("/messages/")?;
    let slash = rest.find('/')?;
    let idx = rest[..slash].parse::<usize>().ok()?;
    Some((idx, &rest[slash..]))
}

fn binding_descriptor_id(val: &Json) -> Option<Id> {
    let Json::Obj(entries) = val else {
        return None;
    };
    let mut binding = None;
    let mut has_len = false;
    for (k, v) in entries {
        match k.as_str() {
            "binding" => binding = json_as_id(v),
            "length" => has_len = matches!(v, Json::Num(_)),
            "kind" => {
                if !matches!(v, Json::Str(_)) {
                    return None;
                }
            }
            _ => return None,
        }
    }
    has_len.then_some(binding).flatten()
}

fn find_bound_ancestor<'a>(msg: &Json, sub_ptr: &'a str) -> Option<(&'a str, Id, &'a str)> {
    let mut cut = sub_ptr.len();
    while let Some(slash) = sub_ptr[..cut].rfind('/') {
        if slash == 0 {
            break;
        }
        let anc = &sub_ptr[..slash];
        if let Some(val) = msg.pointer(anc)
            && let Some(binding) = binding_descriptor_id(val)
        {
            return Some((anc, binding, &sub_ptr[slash..]));
        }
        cut = slash;
    }
    None
}

fn locate_in_serialized_json(
    orig_anc: &Json,
    rel_ptr: &str,
    offset: u64,
    length: u64,
) -> Option<u64> {
    let mut cloned = orig_anc.clone();
    let start = usize::try_from(offset).ok()?;
    let len = usize::try_from(length).ok()?;
    let end = start.checked_add(len)?;
    let sentinel = "__ONEIRON_LOCATE_SPAN_SENTINEL_7F3A__";
    let Some(Json::Str(s)) = cloned.pointer_mut(rel_ptr) else {
        return None;
    };
    if end > s.len() || !s.is_char_boundary(start) || !s.is_char_boundary(end) {
        return None;
    }
    s.replace_range(start..end, sentinel);
    let serialized = cloned.to_json_string();
    serialized.find(sentinel).map(|pos| pos as u64)
}

fn encode_session_read(doc: &Json) -> Option<Vec<u8>> {
    let json_bytes = doc.to_json_string().into_bytes();
    postcard::to_allocvec(&json_bytes).ok()
}

fn json_as_id(val: &Json) -> Option<Id> {
    match val {
        Json::Str(s) => hex::decode::<33>(s).and_then(|bytes| Id::from_stored(&bytes)),
        _ => None,
    }
}

fn json_to_bytes(val: &Json) -> Option<Vec<u8>> {
    let Json::Arr(items) = val else {
        return None;
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Json::Num(n) = item else {
            return None;
        };
        out.push(n.parse::<u8>().ok()?);
    }
    Some(out)
}

fn bytes_to_json(bytes: &[u8]) -> Json {
    Json::Arr(bytes.iter().map(|b| Json::Num(b.to_string())).collect())
}

// ---- Minimal lossless RFC 8259 JSON value + RFC 6901 pointer (zero external crates) -----------

#[derive(Clone, Debug, PartialEq, Eq)]
enum Json {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn parse(bytes: &[u8]) -> Result<Self, ()> {
        let text = std::str::from_utf8(bytes).map_err(|_| ())?;
        let mut p = JsonParser {
            bytes: text.as_bytes(),
            pos: 0,
        };
        p.skip_ws();
        let val = p.parse_value()?;
        p.skip_ws();
        if p.pos == p.bytes.len() {
            Ok(val)
        } else {
            Err(())
        }
    }

    fn get(&self, key: &str) -> Option<&Json> {
        let Json::Obj(entries) = self else {
            return None;
        };
        entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn get_mut(&mut self, key: &str) -> Option<&mut Json> {
        let Json::Obj(entries) = self else {
            return None;
        };
        entries.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn pointer(&self, ptr: &str) -> Option<&Json> {
        if ptr.is_empty() {
            return Some(self);
        }
        let rest = ptr.strip_prefix('/')?;
        let mut cur = self;
        for token in rest.split('/') {
            let key = unescape_pointer_token(token);
            cur = match cur {
                Json::Obj(entries) => entries.iter().find(|(k, _)| k == &key).map(|(_, v)| v)?,
                Json::Arr(items) => {
                    let idx = key.parse::<usize>().ok()?;
                    items.get(idx)?
                }
                _ => return None,
            };
        }
        Some(cur)
    }

    fn pointer_mut(&mut self, ptr: &str) -> Option<&mut Json> {
        if ptr.is_empty() {
            return Some(self);
        }
        let rest = ptr.strip_prefix('/')?;
        let mut cur = self;
        for token in rest.split('/') {
            let key = unescape_pointer_token(token);
            cur = match cur {
                Json::Obj(entries) => entries
                    .iter_mut()
                    .find(|(k, _)| k == &key)
                    .map(|(_, v)| v)?,
                Json::Arr(items) => {
                    let idx = key.parse::<usize>().ok()?;
                    items.get_mut(idx)?
                }
                _ => return None,
            };
        }
        Some(cur)
    }

    fn to_json_string(&self) -> String {
        let mut out = String::new();
        self.write_json(&mut out);
        out
    }

    fn write_json(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(true) => out.push_str("true"),
            Json::Bool(false) => out.push_str("false"),
            Json::Num(n) => out.push_str(n),
            Json::Str(s) => write_json_str(s, out),
            Json::Arr(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write_json(out);
                }
                out.push(']');
            }
            Json::Obj(entries) => {
                out.push('{');
                for (i, (k, v)) in entries.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_json_str(k, out);
                    out.push(':');
                    v.write_json(out);
                }
                out.push('}');
            }
        }
    }
}

fn unescape_pointer_token(token: &str) -> String {
    if !token.contains('~') {
        return token.to_owned();
    }
    token.replace("~1", "/").replace("~0", "~")
}

fn write_json_str(s: &str, out: &mut String) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let b = c as u8;
                out.push_str(&format!("\\u00{b:02x}"));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<Json, ()> {
        self.skip_ws();
        match self.peek().ok_or(())? {
            b'n' => self.eat_lit(b"null").map(|()| Json::Null),
            b't' => self.eat_lit(b"true").map(|()| Json::Bool(true)),
            b'f' => self.eat_lit(b"false").map(|()| Json::Bool(false)),
            b'"' => self.parse_string().map(Json::Str),
            b'[' => self.parse_array(),
            b'{' => self.parse_object(),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => Err(()),
        }
    }

    fn eat_lit(&mut self, lit: &[u8]) -> Result<(), ()> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(())
        }
    }

    fn parse_number(&mut self) -> Result<Json, ()> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                self.pos += 1;
                while matches!(self.peek(), Some(b'0'..=b'9')) {
                    self.pos += 1;
                }
            }
            _ => return Err(()),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(());
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !matches!(self.peek(), Some(b'0'..=b'9')) {
                return Err(());
            }
            while matches!(self.peek(), Some(b'0'..=b'9')) {
                self.pos += 1;
            }
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| ())?;
        Ok(Json::Num(s.to_owned()))
    }

    fn parse_string(&mut self) -> Result<String, ()> {
        if self.peek() != Some(b'"') {
            return Err(());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b < 0x20 {
                return Err(());
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = self.peek().ok_or(())?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let u1 = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&u1) {
                            self.eat_lit(b"\\u")?;
                            let u2 = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&u2) {
                                return Err(());
                            }
                            let cp =
                                0x10000 + (((u1 as u32 - 0xD800) << 10) | (u2 as u32 - 0xDC00));
                            out.push(char::from_u32(cp).ok_or(())?);
                        } else {
                            out.push(char::from_u32(u1 as u32).ok_or(())?);
                        }
                    }
                    _ => return Err(()),
                }
                continue;
            }
            let rest = std::str::from_utf8(&self.bytes[self.pos..]).map_err(|_| ())?;
            let ch = rest.chars().next().ok_or(())?;
            out.push(ch);
            self.pos += ch.len_utf8();
        }
        Err(())
    }

    fn parse_hex4(&mut self) -> Result<u16, ()> {
        let slice = self.bytes.get(self.pos..self.pos + 4).ok_or(())?;
        let mut val = 0u16;
        for &b in slice {
            let d = match b {
                b'0'..=b'9' => (b - b'0') as u16,
                b'a'..=b'f' => (b - b'a' + 10) as u16,
                b'A'..=b'F' => (b - b'A' + 10) as u16,
                _ => return Err(()),
            };
            val = (val << 4) | d;
        }
        self.pos += 4;
        Ok(val)
    }

    fn parse_array(&mut self) -> Result<Json, ()> {
        self.pos += 1;
        self.skip_ws();
        let mut items = Vec::new();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(Json::Arr(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                    self.skip_ws();
                }
                Some(b']') => {
                    self.pos += 1;
                    return Ok(Json::Arr(items));
                }
                _ => return Err(()),
            }
        }
    }

    fn parse_object(&mut self) -> Result<Json, ()> {
        self.pos += 1;
        self.skip_ws();
        let mut entries = Vec::new();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(Json::Obj(entries));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(());
            }
            self.pos += 1;
            let val = self.parse_value()?;
            entries.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                    self.skip_ws();
                }
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(Json::Obj(entries));
                }
                _ => return Err(()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_parser_round_trips_escapes_unicode_surrogates_and_pointers() {
        let input = concat!(
            r#"{"a/b":"hi \"there\"\n\uD83C\uDF0A","#,
            r#""c~d":[1,-2.5,true,null,{"k":"before ***** after"}]}"#,
        )
        .as_bytes();
        let mut doc = Json::parse(input).unwrap();
        assert_eq!(
            doc.pointer("/a~1b"),
            Some(&Json::Str("hi \"there\"\n🌊".into()))
        );
        assert_eq!(
            doc.pointer("/c~0d/4/k"),
            Some(&Json::Str("before ***** after".into()))
        );
        if let Some(Json::Str(s)) = doc.pointer_mut("/c~0d/4/k") {
            s.replace_range(7..12, "HELLO");
        }
        let encoded = doc.to_json_string();
        let reparsed = Json::parse(encoded.as_bytes()).unwrap();
        assert_eq!(reparsed, doc);
        assert_eq!(
            reparsed.pointer("/c~0d/4/k"),
            Some(&Json::Str("before HELLO after".into()))
        );
    }

    #[test]
    fn locates_span_inside_bound_json_object_ancestor() {
        let orig = Json::parse(br#"{"a":"x","nested":{"k":"before ***** after"}}"#).unwrap();
        let pos = locate_in_serialized_json(&orig, "/nested/k", 7, 5).unwrap() as usize;
        let ser = orig.to_json_string();
        assert_eq!(&ser[pos..pos + 5], "*****");
    }
}
