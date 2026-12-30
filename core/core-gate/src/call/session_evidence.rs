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
    KIND_SESSION_BINDING, KIND_SESSION_KEPT, KIND_SESSION_SPAN, KIND_SESSION_UPLOAD,
    TABLE_SESSION_BINDING, TABLE_SESSION_KEPT, TABLE_SESSION_SPAN, TABLE_SESSION_UPLOAD,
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
use core_rows::store::{Batch, BlobHash, ByteRange, Draft, Expected, RowKey, View, Want};
use core_secret::WrapKeyHandle;
use core_secret::envelope::Envelope;
use core_secret::session_evidence::{
    SealedSessionSpan, build_parse_stream, kept_snapshot_tag, locate_spans, mask_raw, open_span,
    open_upload_piece, retire_keys, seal_span, seal_upload_piece, span_id, splice_range,
    try_kept_snapshot_tag, try_upload_prefix_id, upload_prefix_id,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const PACK_IMPORT: &str = "import";
const VERB_IMPORT_SESSION: &str = "import.session";
const VERB_IMPORT_UPLOAD_PUT: &str = "import.upload.put";
const VERB_IMPORT_RUN: &str = "import.run";
const PACK_TALK: &str = "talk";
const VERB_TALK_SESSION_INGEST: &str = "talk.session.ingest";
const VERB_TALK_READ_SESSION: &str = "talk.read.session";

/// Magic prefix for the Gate-delivered `import.session` envelope handed to `pack-source-import`.
const ENVELOPE_MAGIC: &[u8; 8] = b"ONEIRON\x01";
/// Magic prefix for the Gate-delivered `import.run` upload-span envelope handed to `pack-source-import`.
const RUN_ENVELOPE_MAGIC: &[u8; 8] = b"ONEIRON\x02";

const PURPOSE_SESSION_KEPT: Purpose = Purpose::new("gate.session_kept");
const PURPOSE_TALK_IMPORT: Purpose = Purpose::new("talk.import");

/// Wrapping keys minted or consumed by an in-flight session evidence act, retired cleanly on
/// commit or rollback.
#[derive(Default, Debug)]
pub(crate) struct CommitWraps {
    pub(crate) retire_on_commit: Vec<WrapKeyHandle>,
    pub(crate) retire_on_rollback: Vec<WrapKeyHandle>,
    pub(crate) cleanup_on_refusal: Batch,
    pub(crate) retire_after_refusal_cleanup: Vec<WrapKeyHandle>,
}

impl CommitWraps {
    fn is_empty(&self) -> bool {
        self.retire_on_commit.is_empty()
            && self.retire_on_rollback.is_empty()
            && self.cleanup_on_refusal.is_empty()
            && self.retire_after_refusal_cleanup.is_empty()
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
    ingested_session: Option<(Id, Id)>,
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
struct UploadPutWire {
    bytes: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct UploadedWire {
    upload: Id,
    len: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct RunWire {
    source: Id,
    upload: Option<Id>,
    file_stem: Option<String>,
    lose_unlanded: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct GateRunEnvelope {
    args: RunWire,
    upload: Id,
    masked_hash: BlobHash,
    raw_len: u64,
    spans: Vec<GateIngressSpan>,
}

#[derive(Serialize, Deserialize)]
struct StagedUploadSpan {
    start: u64,
    raw_bytes: Vec<u8>,
    decoded_bytes: Vec<u8>,
    #[serde(default)]
    outer_decoded_bytes: Option<Vec<u8>>,
}

impl Drop for StagedUploadSpan {
    fn drop(&mut self) {
        self.raw_bytes.fill(0);
        self.decoded_bytes.fill(0);
        if let Some(outer) = &mut self.outer_decoded_bytes {
            outer.fill(0);
        }
    }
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

#[derive(Clone, Debug, Deserialize)]
struct StoredPartPin {
    _session: Id,
    _turn: RowKey,
    _message: RowKey,
    _part: u64,
    _kind: String,
    _source: core_rows::memory::Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
enum StoredPayloadKind {
    Bytes,
    String,
    Json,
}

#[derive(Clone, Debug, Deserialize)]
struct StoredPayload {
    binding: Id,
    _length: u64,
    hash: BlobHash,
    kind: StoredPayloadKind,
}

#[derive(Clone, Debug, Deserialize)]
struct StoredImportedMessage {
    message_json: Vec<u8>,
    _pins: Vec<StoredPartPin>,
    payloads: Vec<StoredPayload>,
}

struct CachedStoredMessage {
    json: Json,
    payloads: BTreeMap<Id, (BlobHash, StoredPayloadKind)>,
}

// ---- Stored Gate-local rows -------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
struct UploadChunkRow {
    wrap: WrapKeyHandle,
    sealed: Envelope,
    offset: u64,
    len: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct UploadSpansRow {
    place: Place,
    ingester: Id,
    masked_hash: BlobHash,
    raw_len: u64,
    nonce: [u8; 16],
    wrap: WrapKeyHandle,
    sealed: Envelope,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum SpanKind {
    Raw,
    Decoded,
    OuterDecoded,
    JsonStringDecoded,
    JsonStringOuterDecoded,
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
    #[serde(default)]
    blob_hash: Option<BlobHash>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FieldBindingRow {
    place: Place,
    fields: Vec<FieldSpan>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct KeptTurn {
    room: Id,
    turn: Id,
}

/// One small record per carried log `(place, ingester, harness, native)` holding the newest
/// piecewise version that landed, its session, and the turns bound by its landing calls.
/// Holds only a keystore-keyed `snapshot_tag`, never the raw snapshot or an unkeyed digest (L4).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct KeptVersionRow {
    snapshot_tag: Id,
    total: u64,
    session: Id,
    conversation: Id,
    #[serde(default)]
    turns: Vec<KeptTurn>,
}

impl KeptVersionRow {
    fn covers(&self, snapshot_tag: Id, total: u64, turn: Option<KeptTurn>) -> bool {
        self.snapshot_tag == snapshot_tag
            && self.total == total
            && turn.is_none_or(|t| self.turns.contains(&t))
    }

    fn record_landing(
        prev: Option<Self>,
        snapshot_tag: Id,
        total: u64,
        session: Id,
        conversation: Id,
        turn: Option<KeptTurn>,
    ) -> Self {
        let mut turns = match prev {
            Some(old)
                if old.snapshot_tag == snapshot_tag
                    && old.total == total
                    && old.session == session
                    && old.conversation == conversation =>
            {
                old.turns
            }
            _ => Vec::new(),
        };
        if let Some(t) = turn
            && !turns.contains(&t)
        {
            turns.push(t);
        }
        Self {
            snapshot_tag,
            total,
            session,
            conversation,
            turns,
        }
    }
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

fn kept_log_key(place: Place, ingester: Id, harness: &str, native: &str) -> RowKey {
    let place_bytes = postcard::to_allocvec(&place).expect("place encodes");
    let harness_len = (harness.len() as u64).to_be_bytes();
    let native_len = (native.len() as u64).to_be_bytes();
    let id = Id::of(
        PURPOSE_SESSION_KEPT,
        &[
            &place_bytes,
            &ingester.to_stored(),
            &harness_len,
            harness.as_bytes(),
            &native_len,
            native.as_bytes(),
        ],
    );
    RowKey::new(TABLE_SESSION_KEPT, id.to_stored().to_vec())
}

fn parse_hex_id(text: &str) -> Result<Id, Refusal> {
    hex::decode::<33>(text)
        .and_then(|bytes| Id::from_stored(&bytes))
        .ok_or_else(|| invalid_input("the supplied link id is not a valid 66-hex id"))
}

fn parse_optional_turn(
    room: Option<&str>,
    turn: Option<&str>,
) -> Result<Option<KeptTurn>, Refusal> {
    match (room, turn) {
        (Some(r), Some(t)) => Ok(Some(KeptTurn {
            room: parse_hex_id(r)?,
            turn: parse_hex_id(t)?,
        })),
        (None, None) => Ok(None),
        _ => Err(invalid_input(
            "link target ids must be supplied together or both omitted",
        )),
    }
}

fn upload_chunk_key(prefix: &[u8], index: u64) -> RowKey {
    let mut key = Vec::with_capacity(prefix.len() + 8);
    key.extend_from_slice(prefix);
    key.extend_from_slice(&index.to_be_bytes());
    RowKey::new(TABLE_SESSION_UPLOAD, key)
}

fn upload_spans_key(upload: Id) -> RowKey {
    let mut key = Vec::with_capacity(4 + 33);
    key.extend_from_slice(b"up\0\0");
    key.extend_from_slice(&upload.to_stored());
    RowKey::new(TABLE_SESSION_UPLOAD, key)
}

fn upload_spans_aad(
    place: Place,
    ingester: Id,
    masked_hash: BlobHash,
    raw_len: u64,
    nonce: &[u8; 16],
) -> Vec<u8> {
    let place_bytes = postcard::to_allocvec(&place).expect("place encodes");
    let mut out = Vec::with_capacity(4 + place_bytes.len() + 33 + 32 + 8 + 16);
    out.extend_from_slice(b"up\0\0");
    out.extend_from_slice(&place_bytes);
    out.extend_from_slice(&ingester.to_stored());
    out.extend_from_slice(&masked_hash.0);
    out.extend_from_slice(&raw_len.to_be_bytes());
    out.extend_from_slice(nonce);
    out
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

fn encode_gate_run_envelope(env: &GateRunEnvelope) -> Vec<u8> {
    let body = postcard::to_allocvec(env).expect("gate run envelope encodes");
    let mut out = Vec::with_capacity(RUN_ENVELOPE_MAGIC.len() + body.len());
    out.extend_from_slice(RUN_ENVELOPE_MAGIC);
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

/// Prevents `import.session` carrying clear Secret matches or piecewise upload bytes — and any
/// nested act running beneath such an `import.session` — from being held in `gate.held` or parked
/// in `gate.waiting` with unmasked raw bytes or orphaned custody spans.
pub(super) fn forbid_hold_with_secret(gate: &Gate, judged: &Judged) -> Result<(), Refusal> {
    if gate.pending_session_evidence.is_some() {
        return Err(Refusal::new(
            super::words::VALUE_NEVER_HELD,
            "a nested act under a secret-bearing or piecewise session import is never held",
        ));
    }
    if judged.owner.as_str() != PACK_IMPORT {
        return Ok(());
    }
    if judged.verb.name.as_str() == VERB_IMPORT_SESSION {
        let Ok(args) = postcard::from_bytes::<SessionAsked>(&judged.input.args) else {
            return Err(Refusal::new(
            super::words::VALUE_NEVER_HELD,
            "import.session arguments could not be read and are never retained in a held row",
        ));
        };
        if args.snapshot.is_some() || !locate_spans(&args.bytes).is_empty() {
            return Err(Refusal::new(
                super::words::VALUE_NEVER_HELD,
                "import.session carries secret evidence or piecewise bytes and is never retained in a held row",
            ));
        }
        return Ok(());
    }
    if judged.verb.name.as_str() == VERB_IMPORT_UPLOAD_PUT {
        let Ok(args) = postcard::from_bytes::<UploadPutWire>(&judged.input.args) else {
            return Ok(());
        };
        if !locate_spans(&args.bytes).is_empty() {
            return Err(Refusal::new(
                super::words::VALUE_NEVER_HELD,
                "import.upload.put carries secret evidence and is never retained in a held row",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(super) fn encode_session_asked_for_test(bytes: Vec<u8>) -> Vec<u8> {
    let args = SessionAsked {
        harness: "test".into(),
        native: "sess-1".into(),
        parent: None,
        bytes,
        room: None,
        turn: None,
        snapshot: None,
        offset: None,
        total: None,
        project: None,
        task: None,
        task_type_revision: None,
        attempt: None,
        actor: None,
        call: None,
    };
    postcard::to_allocvec(&args).expect("SessionAsked encodes")
}

/// Retires consumed upload keys after a commit lands.
pub(super) fn on_commit(gate: &mut Gate, call: &CallId) {
    if let Some(wraps) = gate.session_commit_wraps.remove(call) {
        let _ = retire_keys(&mut gate.keystore, &wraps.retire_on_commit);
    }
}

/// Retires newly minted wrapping keys when an act fails, rolls back, or goes stale, returning any
/// refusal cleanup batch (for staged piecewise upload deletion) and wrapping keys to retire once
/// that refusal commit lands.
pub(super) fn on_rollback(gate: &mut Gate, call: &CallId) -> (Batch, Vec<WrapKeyHandle>) {
    if let Some(wraps) = gate.session_commit_wraps.remove(call) {
        let _ = retire_keys(&mut gate.keystore, &wraps.retire_on_rollback);
        return (wraps.cleanup_on_refusal, wraps.retire_after_refusal_cleanup);
    }
    (Batch::new(), Vec::new())
}

/// Retires upload wrapping keys after their refusal cleanup batch has committed.
pub(super) fn retire_after_cleanup(gate: &mut Gate, wraps: &[WrapKeyHandle]) {
    let _ = retire_keys(&mut gate.keystore, wraps);
}

/// Cleans up `gate.session_binding` and `gate.session_kept` rows whenever `memory.erase` deletes
/// a `memory.session` row.
pub(crate) fn erased_bindings(view: &dyn View, batch: &Batch) -> Batch {
    let mut out = Batch::new();
    let mut erased_sessions = BTreeSet::new();
    for want in &batch.wants {
        let Want::Delete(key) = want else {
            continue;
        };
        if key.key.len() == 33
            && let Some(upload_id) = Id::from_stored(&key.key)
        {
            let ukey = upload_spans_key(upload_id);
            if view.get(&ukey).is_some() {
                out = out.delete(ukey);
            }
        }
        if key.table != TABLE_SESSION || key.key.len() < 33 {
            continue;
        }
        let Some(session_id) = Id::from_stored(&key.key[key.key.len() - 33..]) else {
            continue;
        };
        erased_sessions.insert(session_id);
        let prefix = session_binding_prefix(session_id);
        for (raw_key, _) in view.scan(&TABLE_SESSION_BINDING, &prefix) {
            out = out.delete(RowKey::new(TABLE_SESSION_BINDING, raw_key));
        }
    }
    if !erased_sessions.is_empty() {
        for (raw_key, row) in view.scan(&TABLE_SESSION_KEPT, b"") {
            if let Ok(kept) = row.read_in_form::<KeptVersionRow>()
                && erased_sessions.contains(&kept.session)
            {
                out = out.delete(RowKey::new(TABLE_SESSION_KEPT, raw_key));
            }
        }
    }
    out
}

/// Gate body-execution wrapper for `import.session` and nested `talk.session.ingest`, falling
/// through to [`shallow_read::run_body_or_fetch`] for every other verb (which routes eligible
/// shallow reads to peer fetch/forwarding and non-eligible or local calls to
/// [`super::room_seat::run_body_guarded`]).
pub(super) fn run_body_guarded(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    times: Times,
) -> Result<Ran, Refusal> {
    if judged.owner.as_str() == PACK_IMPORT {
        if judged.verb.name.as_str() == VERB_IMPORT_SESSION {
            return run_import_session(gate, read, f, judged, times);
        }
        if judged.verb.name.as_str() == VERB_IMPORT_UPLOAD_PUT {
            return run_import_upload_put(gate, read, f, judged, times);
        }
        if judged.verb.name.as_str() == VERB_IMPORT_RUN {
            return run_import_run(gate, read, f, judged, times);
        }
        let ran = shallow_read::run_body_or_fetch(gate, read, f, judged, times)?;
        if let Ran::Answered(mut out) = ran {
            cleanup_deleted_upload_spans(gate, read, f, &mut out);
            return Ok(Ran::Answered(out));
        }
        return Ok(ran);
    }
    if judged.owner.as_str() == PACK_TALK && judged.verb.name.as_str() == VERB_TALK_SESSION_INGEST {
        return run_talk_session_ingest(gate, read, f, judged, times);
    }
    shallow_read::run_body_or_fetch(gate, read, f, judged, times)
}

/// These replies need the Gate's keystore or must have span metadata removed.
pub(super) fn needs_reply_reconstruction(owner: &Name, verb: &Name) -> bool {
    owner.as_str() == PACK_TALK && verb.as_str() == VERB_TALK_READ_SESSION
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
    if !needs_reply_reconstruction(&judged.owner, &judged.verb.name) {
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
        let next_offset = match doc.get("next") {
            Some(Json::Num(next_s)) => next_s.parse::<usize>().ok(),
            _ => None,
        };
        let Some(bytes_val) = doc.get_mut("bytes") else {
            return output;
        };
        let range_offset = args.offset.unwrap_or(0);
        let has_json_escaped = bound.spans.iter().any(|bs| {
            matches!(
                bs.kind,
                SpanKind::JsonStringDecoded | SpanKind::JsonStringOuterDecoded
            )
        });
        if has_json_escaped && let Some(blob_hash) = bound.blob_hash {
            let Some(slice) = reconstruct_json_blob_slice(
                gate,
                &bound,
                blob_hash,
                range_offset,
                next_offset,
                &open_authorized,
            ) else {
                return output;
            };
            *bytes_val = bytes_to_json(&slice.0);
            return encode_session_read(&doc).unwrap_or(output);
        }
        let Some(mut bytes) = json_to_bytes(bytes_val) else {
            return output;
        };
        let mut changed = false;
        for bs in &bound.spans {
            let Some(opened) = open_authorized(bound.place, bs.reference) else {
                continue;
            };
            let escaped_buf: Option<Wiped>;
            let replacement: &[u8] = match bs.kind {
                SpanKind::Raw => opened.raw.as_slice(),
                SpanKind::Decoded => opened.decoded.as_slice(),
                SpanKind::OuterDecoded => opened
                    .outer_decoded
                    .as_deref()
                    .map(Vec::as_slice)
                    .unwrap_or(opened.decoded.as_slice()),
                SpanKind::JsonStringDecoded => {
                    let Some(esc) = json_escape_inner(&opened.decoded) else {
                        continue;
                    };
                    escaped_buf = Some(Wiped(esc));
                    escaped_buf.as_ref().expect("set").0.as_slice()
                }
                SpanKind::JsonStringOuterDecoded => {
                    let src = opened
                        .outer_decoded
                        .as_deref()
                        .map(Vec::as_slice)
                        .unwrap_or(opened.decoded.as_slice());
                    let Some(esc) = json_escape_inner(src) else {
                        continue;
                    };
                    escaped_buf = Some(Wiped(esc));
                    escaped_buf.as_ref().expect("set").0.as_slice()
                }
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
            if adjust_bound_descriptors(
                msg,
                args.session,
                &snap,
                &open_authorized,
                &mut opened_refs,
                &mut any_custody,
            ) {
                changed = true;
            }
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

fn reconstruct_json_blob_slice(
    gate: &Gate,
    bound: &BlobBindingRow,
    blob_hash: BlobHash,
    range_offset: u64,
    next_offset: Option<usize>,
    open_authorized: &impl Fn(Place, Id) -> Option<core_secret::session_evidence::OpenedSpan>,
) -> Option<Wiped> {
    let mut edits: Vec<(usize, usize, Wiped)> = Vec::new();
    for bs in &bound.spans {
        let Some(opened) = open_authorized(bound.place, bs.reference) else {
            continue;
        };
        let replacement = match bs.kind {
            SpanKind::Raw => Wiped(opened.raw.to_vec()),
            SpanKind::Decoded => Wiped(opened.decoded.to_vec()),
            SpanKind::OuterDecoded => Wiped(
                opened
                    .outer_decoded
                    .as_deref()
                    .cloned()
                    .unwrap_or_else(|| opened.decoded.to_vec()),
            ),
            SpanKind::JsonStringDecoded => Wiped(json_escape_inner(&opened.decoded)?),
            SpanKind::JsonStringOuterDecoded => {
                let src = opened
                    .outer_decoded
                    .as_deref()
                    .map(Vec::as_slice)
                    .unwrap_or(opened.decoded.as_slice());
                Wiped(json_escape_inner(src)?)
            }
        };
        let start = usize::try_from(bs.offset).ok()?;
        let len = usize::try_from(bs.length).ok()?;
        let end = start.checked_add(len)?;
        edits.push((start, end, replacement));
    }
    if edits.is_empty() {
        return None;
    }
    let total_masked_len = gate.store.blob_len(&blob_hash).ok().flatten()?;
    let full_bytes = gate
        .store
        .blob_range(
            &blob_hash,
            ByteRange {
                from: 0,
                len: total_masked_len,
            },
        )
        .ok()
        .flatten()?;
    let mut full = Wiped(full_bytes);
    // Apply from highest offset downward so earlier offsets stay invariant.
    edits.sort_by(|a, b| b.0.cmp(&a.0));
    let mut prev_start = full.0.len();
    let mut changed = false;
    for (start, end, rep) in edits {
        if end <= prev_start {
            full.0.splice(start..end, rep.0.iter().copied());
            prev_start = start;
            changed = true;
        }
    }
    if !changed {
        return None;
    }
    let slice_start = usize::try_from(range_offset).ok()?;
    let slice_end = next_offset
        .map(|n| n.min(full.0.len()))
        .unwrap_or(full.0.len());
    if slice_start > slice_end || slice_end > full.0.len() {
        return None;
    }
    Some(Wiped(full.0[slice_start..slice_end].to_vec()))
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
                SpanKind::Decoded | SpanKind::JsonStringDecoded => opened.decoded.as_slice(),
                SpanKind::OuterDecoded | SpanKind::JsonStringOuterDecoded => opened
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

fn adjust_bound_descriptors(
    val: &mut Json,
    session: Id,
    snap: &dyn View,
    open_authorized: &impl Fn(Place, Id) -> Option<core_secret::session_evidence::OpenedSpan>,
    opened_refs: &mut BTreeSet<Id>,
    any_custody: &mut bool,
) -> bool {
    if let Some(binding_id) = binding_descriptor_id(val) {
        let Some(row) = snap.get(&binding_key(b"blob", session, binding_id)) else {
            return false;
        };
        let Ok(bound) = row.read_in_form::<BlobBindingRow>() else {
            return false;
        };
        *any_custody = true;
        let mut delta: i64 = 0;
        for bs in &bound.spans {
            let Some(opened) = open_authorized(bound.place, bs.reference) else {
                continue;
            };
            opened_refs.insert(bs.reference);
            if matches!(
                bs.kind,
                SpanKind::JsonStringDecoded | SpanKind::JsonStringOuterDecoded
            ) {
                let src: &[u8] = match bs.kind {
                    SpanKind::JsonStringOuterDecoded => opened
                        .outer_decoded
                        .as_deref()
                        .map(Vec::as_slice)
                        .unwrap_or(opened.decoded.as_slice()),
                    _ => opened.decoded.as_slice(),
                };
                if let Some(escaped) = json_escape_inner(src) {
                    let escaped = Wiped(escaped);
                    delta += escaped.0.len() as i64 - bs.length as i64;
                }
            }
        }
        if delta != 0
            && let Some(Json::Num(len_str)) = val.get_mut("length")
            && let Ok(old_len) = len_str.parse::<u64>()
            && let Some(new_len) = old_len.checked_add_signed(delta)
        {
            *len_str = new_len.to_string();
            return true;
        }
        return false;
    }
    let mut changed = false;
    match val {
        Json::Arr(items) => {
            for item in items {
                if adjust_bound_descriptors(
                    item,
                    session,
                    snap,
                    open_authorized,
                    opened_refs,
                    any_custody,
                ) {
                    changed = true;
                }
            }
        }
        Json::Obj(entries) => {
            for (_, v) in entries {
                if adjust_bound_descriptors(
                    v,
                    session,
                    snap,
                    open_authorized,
                    opened_refs,
                    any_custody,
                ) {
                    changed = true;
                }
            }
        }
        _ => {}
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
    let orig_harness = args.harness.clone();
    let orig_native = args.native.clone();
    let orig_room = args.room.clone();
    let orig_turn = args.turn.clone();
    let piece_version: Option<(String, u64)> = args.snapshot.clone().zip(args.total);
    let was_piecewise = args.snapshot.is_some();
    let mut upload_cleanup = Batch::new();
    let mut retire_on_commit = Vec::new();

    // 1. Answer a carried-log ask before running the body, or reassemble piecewise uploads under
    //    keystore AEAD custody before scanning.
    let full_raw: Wiped = if let Some(snapshot) = args.snapshot.clone() {
        let Some(total) = args.total else {
            return Err(invalid_input("piecewise import.session requires total"));
        };
        let Some(offset) = args.offset else {
            return answer_session_ask(gate, read, place, ingester, &args, &snapshot, total);
        };
        let piece_len = args.bytes.len() as u64;
        let Some(piece_end) = offset.checked_add(piece_len) else {
            return Err(invalid_input("piece offset + len overflows"));
        };
        if piece_end > total {
            return Err(invalid_input("piece exceeds declared total byte count"));
        }
        let prefix = upload_prefix_id(
            &mut gate.keystore,
            place,
            ingester,
            &args.harness,
            &args.native,
            &snapshot,
            total,
        )?
        .to_stored()
        .to_vec();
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
                    cleanup_on_refusal: Batch::new(),
                    retire_after_refusal_cleanup: Vec::new(),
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

    let forbid_wait = !located.is_empty() || was_piecewise;
    let prev_pending = gate.pending_session_evidence.take();
    if forbid_wait {
        gate.pending_session_evidence = Some(PendingSessionSpans {
            place,
            span_drafts,
            spans_meta,
            newly_sealed_wraps,
            committed_by_ingest: false,
            ingested_session: None,
        });
    }

    let ran = run_body_with_input(gate, f, judged, times, &delivery_input);
    let finished_pending = gate.pending_session_evidence.take();
    gate.pending_session_evidence = prev_pending;

    let schedule_refusal_cleanup =
        |gate: &mut Gate, upload_cleanup: Batch, retire_on_commit: Vec<WrapKeyHandle>| {
            if !upload_cleanup.is_empty() || !retire_on_commit.is_empty() {
                gate.session_commit_wraps.insert(
                    f.call,
                    CommitWraps {
                        retire_on_commit: Vec::new(),
                        retire_on_rollback: Vec::new(),
                        cleanup_on_refusal: upload_cleanup,
                        retire_after_refusal_cleanup: retire_on_commit,
                    },
                );
            }
        };

    match ran {
        Ok(Ran::Answered(mut out)) => {
            let wraps = CommitWraps {
                retire_on_commit,
                retire_on_rollback: Vec::new(),
                cleanup_on_refusal: Batch::new(),
                retire_after_refusal_cleanup: Vec::new(),
            };
            let ingested_session = finished_pending.as_ref().and_then(|p| p.ingested_session);
            if let Some(pending) = finished_pending
                && !pending.committed_by_ingest
            {
                let _ = retire_keys(&mut gate.keystore, &pending.newly_sealed_wraps);
            }
            if let Some((snapshot, total)) = piece_version
                && let Ok(imported) = postcard::from_bytes::<SessionImportedWire>(&out.output)
                && let Some(session_id) = imported.session
            {
                let post_snap = gate.store.snapshot();
                let kkey = kept_log_key(place, ingester, &orig_harness, &orig_native);
                let prev_kept: Option<KeptVersionRow> =
                    post_snap.get(&kkey).and_then(|r| r.read_in_form().ok());
                if let Some(conversation) = resolve_live_session_conversation(
                    &post_snap,
                    session_id,
                    ingested_session,
                    prev_kept.as_ref(),
                ) {
                    let requested_turn =
                        parse_optional_turn(orig_room.as_deref(), orig_turn.as_deref())
                            .ok()
                            .flatten();
                    let tag = kept_snapshot_tag(
                        &mut gate.keystore,
                        place,
                        ingester,
                        &orig_harness,
                        &orig_native,
                        &snapshot,
                        total,
                    )?;
                    let updated = KeptVersionRow::record_landing(
                        prev_kept,
                        tag,
                        total,
                        session_id,
                        conversation,
                        requested_turn,
                    );
                    let draft = Draft::in_form(kkey, KIND_SESSION_KEPT, place, &updated)
                        .map_err(|_| invalid_input("failed to encode kept session record"))?;
                    out.bound = out.bound.put(draft);
                }
            }
            out.bound = out.bound.and(upload_cleanup);
            if !wraps.is_empty() {
                gate.session_commit_wraps.insert(f.call, wraps);
            }
            Ok(Ran::Answered(out))
        }
        Ok(Ran::WaitsOn(held, random, awaited, program_answer)) => {
            if let Some(pending) = finished_pending
                && !pending.committed_by_ingest
            {
                let _ = retire_keys(&mut gate.keystore, &pending.newly_sealed_wraps);
            }
            if forbid_wait {
                schedule_refusal_cleanup(gate, upload_cleanup, retire_on_commit);
                return Err(Refusal::new(
                    super::words::VALUE_NEVER_HELD,
                    "import.session carries secret evidence or piecewise bytes and cannot wait on a held inner act",
                ));
            }
            Ok(Ran::WaitsOn(held, random, awaited, program_answer))
        }
        Err(err) => {
            if let Some(pending) = finished_pending
                && !pending.committed_by_ingest
            {
                let _ = retire_keys(&mut gate.keystore, &pending.newly_sealed_wraps);
            }
            if err.word == super::words::VALUE_NEVER_HELD {
                schedule_refusal_cleanup(gate, upload_cleanup, retire_on_commit);
            }
            Err(err)
        }
    }
}

fn answer_session_ask(
    gate: &Gate,
    read: &ReadState,
    place: Place,
    ingester: Id,
    args: &SessionAsked,
    snapshot: &str,
    total: u64,
) -> Result<Ran, Refusal> {
    if !args.bytes.is_empty() {
        return Err(invalid_input("piecewise import.session requires offset"));
    }
    if snapshot.is_empty() || total == 0 || args.harness.is_empty() || args.native.is_empty() {
        return Err(invalid_input(
            "import.session ask requires non-empty harness, native, snapshot, and total",
        ));
    }
    let requested_turn = parse_optional_turn(args.room.as_deref(), args.turn.as_deref())?;

    if let Some(tag) = try_kept_snapshot_tag(
        &gate.keystore,
        place,
        ingester,
        &args.harness,
        &args.native,
        snapshot,
        total,
    ) {
        let kkey = kept_log_key(place, ingester, &args.harness, &args.native);
        if let Some(row) = read.snapshot.get(&kkey)
            && let Ok(kept) = row.read_in_form::<KeptVersionRow>()
            && kept.covers(tag, total, requested_turn)
        {
            let sk = session_key(ConversationId(kept.conversation), SessionId(kept.session));
            if read.snapshot.get(&sk).is_some() {
                return Ok(Ran::Answered(kept_ack_out(kept.session)));
            }
        }
    }

    let received: u64 = try_upload_prefix_id(
        &gate.keystore,
        place,
        ingester,
        &args.harness,
        &args.native,
        snapshot,
        total,
    )
    .map(|prefix_id| {
        let prefix = prefix_id.to_stored();
        read.snapshot
            .scan(&TABLE_SESSION_UPLOAD, &prefix)
            .into_iter()
            .filter_map(|(_, r)| r.read_in_form::<UploadChunkRow>().ok())
            .map(|c| c.len)
            .sum()
    })
    .unwrap_or(0);
    Ok(Ran::Answered(piece_ack_out(received, Batch::new())))
}

fn resolve_live_session_conversation(
    snap: &dyn View,
    session_id: Id,
    ingested_session: Option<(Id, Id)>,
    prev_kept: Option<&KeptVersionRow>,
) -> Option<Id> {
    if let Some((conv, sess)) = ingested_session
        && sess == session_id
        && snap
            .get(&session_key(ConversationId(conv), SessionId(session_id)))
            .is_some()
    {
        return Some(conv);
    }
    if let Some(prev) = prev_kept
        && prev.session == session_id
        && snap
            .get(&session_key(
                ConversationId(prev.conversation),
                SessionId(session_id),
            ))
            .is_some()
    {
        return Some(prev.conversation);
    }
    let stored = session_id.to_stored();
    snap.scan(&TABLE_SESSION, b"")
        .into_iter()
        .find_map(|(k, _)| {
            (k.len() == 66 && k[33..66] == stored)
                .then(|| Id::from_stored(&k[..33]))
                .flatten()
        })
}

fn kept_ack_out(session: Id) -> BodyOut {
    let output = postcard::to_allocvec(&SessionImportedWire {
        session: Some(session),
        added: Some(0),
        next: None,
    })
    .expect("kept ack encodes");
    BodyOut {
        output,
        ..piece_ack_out(0, Batch::new())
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
        weighed: Default::default(),
        read_inside: Vec::new(),
        asked: Vec::new(),
        after: hands::After::Nothing,
        staged: Default::default(),
        read_bytes: false,
        arms: Vec::new(),
        work: Vec::new(),
        work_about: Vec::new(),
        logged_from: Vec::new(),
        next: Default::default(),
        made: Default::default(),
        ends_in: None,
        named: Default::default(),
        paid: Default::default(),
        floor: None,
        held_from_helper: false,
        run_facts: Vec::new(),
        searched: false,
        partial: false,
    }
}

// ---- `import.upload.put` and `import.run` selective span custody ------------------------------

fn run_import_upload_put(
    gate: &mut Gate,
    _read: &ReadState,
    f: &Flight,
    judged: &Judged,
    times: Times,
) -> Result<Ran, Refusal> {
    let Ok(mut orig_frame) = postcard::from_bytes::<ActInput>(&f.input) else {
        return run_body_with_input(gate, f, judged, times, &f.input);
    };
    let Ok(mut args) = postcard::from_bytes::<UploadPutWire>(&orig_frame.args) else {
        return run_body_with_input(gate, f, judged, times, &f.input);
    };
    let located = locate_spans(&args.bytes);
    if located.is_empty() {
        return run_body_with_input(gate, f, judged, times, &f.input);
    }

    let full_raw = Wiped(std::mem::take(&mut args.bytes));
    orig_frame.args.fill(0);

    let place = judged.input.place;
    let ingester = judged.actor.holder().id;
    let masked_raw = mask_raw(&full_raw.0, &located);
    let masked_hash = BlobHash::of(&masked_raw);
    let raw_len = full_raw.0.len() as u64;

    let staged_spans: Vec<StagedUploadSpan> = located
        .into_iter()
        .map(|loc| StagedUploadSpan {
            start: loc.start as u64,
            raw_bytes: loc.raw_bytes,
            decoded_bytes: loc.decoded_bytes,
            outer_decoded_bytes: loc.outer_decoded_bytes,
        })
        .collect();
    let plain_spans = Wiped(
        postcard::to_allocvec(&staged_spans)
            .map_err(|_| invalid_input("failed to encode staged upload spans"))?,
    );
    let nonce: [u8; 16] = core_secret::Keystore::random(16)
        .try_into()
        .expect("16 random bytes");
    let aad = upload_spans_aad(place, ingester, masked_hash, raw_len, &nonce);
    let (wrap, sealed) = seal_upload_piece(&mut gate.keystore, &aad, &plain_spans.0)?;

    // Wipe plaintext spans and raw upload bytes before entering the pack body.
    drop(plain_spans);
    drop(staged_spans);
    drop(full_raw);

    args.bytes = masked_raw;
    orig_frame.args = postcard::to_allocvec(&args).expect("upload_put args encode");
    let delivery_input = orig_frame.encode();

    match run_body_with_input(gate, f, judged, times, &delivery_input) {
        Ok(Ran::Answered(mut out)) => {
            let Ok(uploaded) = postcard::from_bytes::<UploadedWire>(&out.output) else {
                let _ = retire_keys(&mut gate.keystore, &[wrap]);
                return Err(invalid_input("upload put answered an unreadable form"));
            };
            if uploaded.len != raw_len {
                let _ = retire_keys(&mut gate.keystore, &[wrap]);
                return Err(invalid_input(
                    "upload put length did not match raw upload length",
                ));
            }
            let ukey = upload_spans_key(uploaded.upload);
            let row = UploadSpansRow {
                place,
                ingester,
                masked_hash,
                raw_len,
                nonce,
                wrap,
                sealed,
            };
            let draft = match Draft::in_form(ukey.clone(), KIND_SESSION_UPLOAD, place, &row) {
                Ok(draft) => draft,
                Err(_) => {
                    let _ = retire_keys(&mut gate.keystore, &[wrap]);
                    return Err(invalid_input("failed to encode staged upload spans row"));
                }
            };
            out.bound = out.bound.expect(ukey, Expected::Absent).put(draft);
            gate.session_commit_wraps.insert(
                f.call,
                CommitWraps {
                    retire_on_commit: Vec::new(),
                    retire_on_rollback: vec![wrap],
                    cleanup_on_refusal: Batch::new(),
                    retire_after_refusal_cleanup: Vec::new(),
                },
            );
            Ok(Ran::Answered(out))
        }
        Ok(Ran::WaitsOn(..)) => {
            let _ = retire_keys(&mut gate.keystore, &[wrap]);
            Err(Refusal::new(
                super::words::VALUE_NEVER_HELD,
                "import.upload.put carries secret evidence and cannot wait on a held inner act",
            ))
        }
        Err(err) => {
            let _ = retire_keys(&mut gate.keystore, &[wrap]);
            Err(err)
        }
    }
}

fn run_import_run(
    gate: &mut Gate,
    read: &ReadState,
    f: &Flight,
    judged: &Judged,
    times: Times,
) -> Result<Ran, Refusal> {
    let Ok(orig_frame) = postcard::from_bytes::<ActInput>(&f.input) else {
        return run_body_with_input(gate, f, judged, times, &f.input);
    };
    let Ok(args) = postcard::from_bytes::<RunWire>(&orig_frame.args) else {
        return run_body_with_input(gate, f, judged, times, &f.input);
    };
    let Some(upload_id) = args.upload else {
        return run_body_with_input(gate, f, judged, times, &f.input);
    };
    let ukey = upload_spans_key(upload_id);
    let Some(urow) = read.snapshot.get(&ukey) else {
        return run_body_with_input(gate, f, judged, times, &f.input);
    };
    let staged: UploadSpansRow = urow
        .read_in_form()
        .map_err(|_| invalid_input("staged upload spans row is unreadable"))?;
    if !staged.place.is_inside(&judged.input.place) {
        return run_body_with_input(gate, f, judged, times, &f.input);
    }

    let aad = upload_spans_aad(
        staged.place,
        staged.ingester,
        staged.masked_hash,
        staged.raw_len,
        &staged.nonce,
    );
    let plain_spans = open_upload_piece(&gate.keystore, &staged.wrap, &aad, &staged.sealed)?;
    let located: Vec<StagedUploadSpan> = postcard::from_bytes(&plain_spans)
        .map_err(|_| invalid_input("staged upload spans failed to decode"))?;
    drop(plain_spans);

    let place = staged.place;
    let ingester = staged.ingester;
    let marker_prefix = format!("~os~{}~", hex::encode(&core_secret::Keystore::random(16)));

    let mut span_drafts = Vec::new();
    let mut spans_meta = BTreeMap::new();
    let mut newly_sealed_wraps = Vec::new();
    let mut seen_refs: BTreeMap<Id, ()> = BTreeMap::new();
    let mut ingress_spans = Vec::with_capacity(located.len());

    for (idx, loc) in located.iter().enumerate() {
        let ref_id = match span_id(
            &mut gate.keystore,
            place,
            &loc.raw_bytes,
            &loc.decoded_bytes,
            loc.outer_decoded_bytes.as_deref(),
        ) {
            Ok(id) => id,
            Err(err) => {
                let _ = retire_keys(&mut gate.keystore, &newly_sealed_wraps);
                return Err(err);
            }
        };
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
                    let draft =
                        match Draft::in_form(skey.clone(), KIND_SESSION_SPAN, place, &record) {
                            Ok(draft) => draft,
                            Err(_) => {
                                let _ = retire_keys(&mut gate.keystore, &[wrap]);
                                let _ = retire_keys(&mut gate.keystore, &newly_sealed_wraps);
                                return Err(invalid_input("failed to encode sealed span"));
                            }
                        };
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
            offset: loc.start,
            raw_length: loc.raw_bytes.len() as u64,
            decoded_length: loc.decoded_bytes.len() as u64,
            outer_decoded_length: loc.outer_decoded_bytes.as_ref().map(|b| b.len() as u64),
            marker: format!("{marker_prefix}{idx}~"),
        });
    }

    // Wipe plaintext span records before entering the pack body.
    drop(located);

    let env = GateRunEnvelope {
        args,
        upload: upload_id,
        masked_hash: staged.masked_hash,
        raw_len: staged.raw_len,
        spans: ingress_spans,
    };
    let mut frame = orig_frame;
    frame.args = encode_gate_run_envelope(&env);
    let delivery_input = frame.encode();

    let prev_pending = gate.pending_session_evidence.take();
    gate.pending_session_evidence = Some(PendingSessionSpans {
        place,
        span_drafts,
        spans_meta,
        newly_sealed_wraps,
        committed_by_ingest: false,
        ingested_session: None,
    });

    let ran = run_body_with_input(gate, f, judged, times, &delivery_input);
    let finished_pending = gate.pending_session_evidence.take();
    gate.pending_session_evidence = prev_pending;

    match ran {
        Ok(Ran::Answered(mut out)) => {
            if let Some(pending) = finished_pending
                && !pending.committed_by_ingest
            {
                let _ = retire_keys(&mut gate.keystore, &pending.newly_sealed_wraps);
            }
            let upload_stored = upload_id.to_stored();
            let deleted = out
                .batch
                .wants
                .iter()
                .any(|w| matches!(w, Want::Delete(k) if k.key.as_slice() == upload_stored));
            if deleted {
                out.bound = std::mem::replace(&mut out.bound, Batch::new()).delete(ukey);
                gate.session_commit_wraps.insert(
                    f.call,
                    CommitWraps {
                        retire_on_commit: vec![staged.wrap],
                        retire_on_rollback: Vec::new(),
                        cleanup_on_refusal: Batch::new(),
                        retire_after_refusal_cleanup: Vec::new(),
                    },
                );
            }
            Ok(Ran::Answered(out))
        }
        Ok(Ran::WaitsOn(..)) => {
            if let Some(pending) = finished_pending
                && !pending.committed_by_ingest
            {
                let _ = retire_keys(&mut gate.keystore, &pending.newly_sealed_wraps);
            }
            Err(Refusal::new(
                super::words::VALUE_NEVER_HELD,
                "import.run carries secret evidence and cannot wait on a held inner act",
            ))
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

fn cleanup_deleted_upload_spans(gate: &mut Gate, read: &ReadState, f: &Flight, out: &mut BodyOut) {
    let mut retire_on_commit = Vec::new();
    for want in &out.batch.wants {
        let Want::Delete(k) = want else {
            continue;
        };
        if k.key.len() != 33 {
            continue;
        }
        let Some(upload_id) = Id::from_stored(&k.key) else {
            continue;
        };
        let ukey = upload_spans_key(upload_id);
        let Some(row) = read.snapshot.get(&ukey) else {
            continue;
        };
        if let Ok(staged) = row.read_in_form::<UploadSpansRow>() {
            out.bound = std::mem::replace(&mut out.bound, Batch::new()).delete(ukey);
            retire_on_commit.push(staged.wrap);
        }
    }
    if !retire_on_commit.is_empty() {
        gate.session_commit_wraps
            .entry(f.call)
            .or_default()
            .retire_on_commit
            .extend(retire_on_commit);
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
    let Ok(ingested) = postcard::from_bytes::<TalkIngested>(&out.output) else {
        return Ok(Ran::Answered(out));
    };
    pending.ingested_session = Some((ingested.conversation, ingested.session));
    if ingest.spans.is_empty() {
        return Ok(Ran::Answered(out));
    }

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

    let mut blob_hashes: BTreeMap<Id, BlobHash> = BTreeMap::new();
    let mut msg_bindings: BTreeMap<Id, Vec<FieldSpan>> = BTreeMap::new();
    let mut meta_fields: Vec<FieldSpan> = Vec::new();
    let mut stored_msg_cache: BTreeMap<usize, Option<CachedStoredMessage>> = BTreeMap::new();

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
                let decoded: StoredImportedMessage = postcard::from_bytes(&body.kept).ok()?;
                let json = Json::parse(&decoded.message_json).ok()?;
                let payloads = decoded
                    .payloads
                    .into_iter()
                    .map(|p| (p.binding, (p.hash, p.kind)))
                    .collect();
                Some(CachedStoredMessage { json, payloads })
            });
            let Some(stored_msg) = stored_msg.as_ref() else {
                continue;
            };
            match stored_msg.json.pointer(sub_ptr) {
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
                    // Large non-string JSON object/array ancestor was bound into a `PayloadKind::Json` blob by Talk.
                    if let Some((anc_ptr, field_binding, rel_ptr)) =
                        find_bound_ancestor(&stored_msg.json, sub_ptr)
                        && let Some(&(blob_hash, StoredPayloadKind::Json)) =
                            stored_msg.payloads.get(&field_binding)
                        && let Some(orig_anc) =
                            orig_messages.get(msg_idx).and_then(|m| m.pointer(anc_ptr))
                        && let Some(blob_offset) =
                            locate_in_serialized_json(orig_anc, rel_ptr, *offset, *length)
                        && gate
                            .store
                            .blob_range(
                                &blob_hash,
                                ByteRange {
                                    from: blob_offset,
                                    len: *length,
                                },
                            )
                            .ok()
                            .flatten()
                            .is_some_and(|slice| {
                                slice.len() == *length as usize && slice.iter().all(|&b| b == b'*')
                            })
                    {
                        let json_kind = match kind {
                            SpanKind::OuterDecoded => SpanKind::JsonStringOuterDecoded,
                            _ => SpanKind::JsonStringDecoded,
                        };
                        blob_hashes.insert(field_binding, blob_hash);
                        blob_bindings
                            .entry(field_binding)
                            .or_default()
                            .push(BlobSpan {
                                offset: blob_offset,
                                length: *length,
                                reference: span.reference,
                                kind: json_kind,
                            });
                    }
                }
                _ => {}
            }
        }
    }

    for (binding, spans) in blob_bindings {
        let key = binding_key(b"blob", ingested.session, binding);
        let row = BlobBindingRow {
            place,
            spans,
            blob_hash: blob_hashes.get(&binding).copied(),
        };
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
                cleanup_on_refusal: Batch::new(),
                retire_after_refusal_cleanup: Vec::new(),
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
    let orig_serialized = cloned.to_canonical_json_string();
    let mut sentinel = "__ONEIRON_LOCATE_SPAN_SENTINEL_7F3A__".to_owned();
    let mut attempt = 0u32;
    while orig_serialized.contains(&sentinel) {
        attempt += 1;
        sentinel = format!("__ONEIRON_LOCATE_SPAN_SENTINEL_7F3A_{attempt}__");
    }
    let Some(Json::Str(s)) = cloned.pointer_mut(rel_ptr) else {
        return None;
    };
    if end > s.len() || !s.is_char_boundary(start) || !s.is_char_boundary(end) {
        return None;
    }
    s.replace_range(start..end, &sentinel);
    let serialized = cloned.to_canonical_json_string();
    let pos = serialized.find(&sentinel)?;
    let masked = orig_serialized.as_bytes().get(pos..pos + len)?;
    if !masked.iter().all(|&b| b == b'*') {
        return None;
    }
    Some(pos as u64)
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

    /// Serializes with object keys sorted lexicographically, matching `serde_json::Value::to_string()`.
    fn to_canonical_json_string(&self) -> String {
        let mut out = String::new();
        self.write_canonical_json(&mut out);
        out
    }

    fn write_canonical_json(&self, out: &mut String) {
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
                    item.write_canonical_json(out);
                }
                out.push(']');
            }
            Json::Obj(entries) => {
                out.push('{');
                let mut sorted: Vec<(&str, &Json)> =
                    entries.iter().map(|(k, v)| (k.as_str(), v)).collect();
                sorted.sort_by(|a, b| a.0.cmp(b.0));
                for (i, (k, v)) in sorted.into_iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_json_str(k, out);
                    out.push(':');
                    v.write_canonical_json(out);
                }
                out.push('}');
            }
        }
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

fn write_json_str_inner(s: &str, out: &mut String) {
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
}

fn json_escape_inner(bytes: &[u8]) -> Option<Vec<u8>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut out = String::with_capacity(text.len() + 8);
    write_json_str_inner(text, &mut out);
    Some(out.into_bytes())
}

fn write_json_str(s: &str, out: &mut String) {
    out.push('"');
    write_json_str_inner(s, out);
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
        let orig =
            Json::parse(br#"{"z":"line1\n\"q\"","nested":{"k":"before ***** after"}}"#).unwrap();
        let pos = locate_in_serialized_json(&orig, "/nested/k", 7, 5).unwrap() as usize;
        let ser = orig.to_canonical_json_string();
        assert_eq!(&ser[pos..pos + 5], "*****");
    }

    #[test]
    fn json_escape_inner_produces_valid_json_string_for_newlines_quotes_backslashes_and_controls() {
        let secret = "line1\n\"quoted\"\\path\t\r\u{0007}end";
        let escaped = json_escape_inner(secret.as_bytes()).unwrap();
        let wrapped = format!("\"{}\"", std::str::from_utf8(&escaped).unwrap());
        let parsed = Json::parse(wrapped.as_bytes()).unwrap();
        assert_eq!(parsed, Json::Str(secret.to_owned()));
    }

    #[test]
    fn kept_version_row_merges_turns_for_same_version_and_replaces_on_newer_version() {
        let p = Purpose::new("test.session_kept");
        let v1 = Id::of(p, &[b"v1"]);
        let v2 = Id::of(p, &[b"v2"]);
        let sess = Id::of(p, &[b"s1"]);
        let conv = Id::of(p, &[b"c1"]);
        let room = Id::of(p, &[b"r1"]);
        let t1 = KeptTurn {
            room,
            turn: Id::of(p, &[b"t1"]),
        };
        let t2 = KeptTurn {
            room,
            turn: Id::of(p, &[b"t2"]),
        };
        let t3 = KeptTurn {
            room,
            turn: Id::of(p, &[b"t3"]),
        };

        let r1 = KeptVersionRow::record_landing(None, v1, 100, sess, conv, Some(t1));
        assert!(r1.covers(v1, 100, None));
        assert!(r1.covers(v1, 100, Some(t1)));
        assert!(!r1.covers(v1, 100, Some(t2)));
        assert!(!r1.covers(v1, 101, Some(t1)));

        let r1_more = KeptVersionRow::record_landing(Some(r1), v1, 100, sess, conv, Some(t2));
        assert!(r1_more.covers(v1, 100, Some(t1)));
        assert!(r1_more.covers(v1, 100, Some(t2)));
        assert_eq!(r1_more.turns.len(), 2);

        let r2 = KeptVersionRow::record_landing(Some(r1_more), v2, 200, sess, conv, Some(t3));
        assert!(!r2.covers(v1, 100, Some(t1)));
        assert!(r2.covers(v2, 200, Some(t3)));
        assert!(!r2.covers(v2, 200, Some(t1)));
    }

    #[test]
    fn kept_log_key_isolates_place_and_ingester() {
        let p = Purpose::new("test.session_kept_key");
        let p1 = Place::whole_world(Id::of(p, &[b"w1"]));
        let p2 = Place::whole_world(Id::of(p, &[b"w2"]));
        let a = Id::of(p, &[b"alice"]);
        let b = Id::of(p, &[b"bob"]);
        let k_a1 = kept_log_key(p1, a, "claude-code", "s1");
        let k_b1 = kept_log_key(p1, b, "claude-code", "s1");
        let k_a2 = kept_log_key(p2, a, "claude-code", "s1");
        assert_ne!(k_a1, k_b1);
        assert_ne!(k_a1, k_a2);
        assert_ne!(k_b1, k_a2);
    }

    #[test]
    fn upload_spans_key_is_disjoint_from_piecewise_upload_chunk_keys() {
        let p = Purpose::new("test.upload_spans_key");
        let id = Id::of(p, &[b"u1"]);
        let spans_k = upload_spans_key(id);
        let chunk_k = upload_chunk_key(&id.to_stored(), 0);
        assert_eq!(spans_k.table, TABLE_SESSION_UPLOAD);
        assert_ne!(spans_k, chunk_k);
        assert!(!spans_k.key.starts_with(&id.to_stored()));
    }
}
