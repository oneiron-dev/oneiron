//! `import.session` verb handler and shared keeper routing for shipped agent histories.
//!
//! Talks to `talk.session.ingest` over the mirrored postcard wire form (zero Rust dependency on
//! `pack-talk`) and keeps content-free hashes and ids in `import.session_ledger`.

use super::adapters::PATH_BYTES_CEILING;
use super::{Act, encode, refuse};
use crate::forms::{Format, Run, SessionAsked, SessionImported};
use crate::session::{
    self, CollectedSpan, IngressSpanInfo, detect_format_harness, extract_session_metadata,
    history_file_of, message_evidence_hash, message_key_hashes,
    parse_session_messages_with_reparsed, replace_markers_and_collect_fields_with_reparsed,
    resolve_identity, write_canonical_json,
};
use crate::{kinds, purposes, receipts, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::conversation::{ConversationId, SessionId, TurnId, session_key, turn_key};
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::rows::store::{Batch, BlobHash, RowKey};
use core_pack_api::{ActInput, Answer, ContentHash, HeldAct, InnerCall, read_input};
use forms_task_types::kinds as task_types;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

/// Magic prefix of the Gate-delivered `import.session` envelope (matches `core-gate`).
const ENVELOPE_MAGIC: &[u8; 8] = b"ONEIRON\x01";
/// Magic prefix of the Gate-delivered `import.run` upload-span envelope (matches `core-gate`).
const RUN_ENVELOPE_MAGIC: &[u8; 8] = b"ONEIRON\x02";

const TALK_SESSION_INGEST: Name = Name::new("talk.session.ingest");
const PURPOSE_TALK_CONVERSATION: Purpose = Purpose::new("talk.conversation");

const KEEPER_ABSENT_WORDS: [&str; 4] = [
    "gate.no_such_verb",
    "gate.not_available_here",
    "pack.not_installed",
    "pack.route_halted",
];

// ---- Mirror wire forms of `talk.session.ingest` (zero dependency on `pack-talk`) --------------

mod flexible {
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::DeserializeOwned};

    pub fn serialize<S: Serializer, T: Serialize>(v: &T, s: S) -> Result<S::Ok, S::Error> {
        if s.is_human_readable() {
            v.serialize(s)
        } else {
            serde_json::to_vec(v)
                .map_err(serde::ser::Error::custom)?
                .serialize(s)
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: DeserializeOwned>(
        d: D,
    ) -> Result<T, D::Error> {
        if d.is_human_readable() {
            T::deserialize(d)
        } else {
            serde_json::from_slice(&Vec::<u8>::deserialize(d)?).map_err(serde::de::Error::custom)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TalkParent {
    session: String,
    message_id: Option<String>,
    spawn_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct TalkRoomLink {
    room: Id,
    turn: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TalkSealedSpan {
    reference: Id,
    offset: u64,
    length: u64,
    fields: Vec<(String, u64, u64)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TalkIngestSession {
    source: String,
    native_session: String,
    root: Option<String>,
    parent: Option<TalkParent>,
    thread: Option<Id>,
    links: Vec<TalkRoomLink>,
    #[serde(with = "flexible")]
    messages: Vec<Value>,
    raw: Vec<u8>,
    #[serde(with = "flexible")]
    metadata: Value,
    spans: Vec<TalkSealedSpan>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TalkAssociation {
    message_id: String,
    turn: Id,
    message: Id,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct TalkIngested {
    pub session: Id,
    pub added: u64,
    pub conversation: Id,
    associations: Vec<TalkAssociation>,
}

// ---- Gate ingress envelope mirror (matches `core-gate/src/call/session_evidence.rs`) ----------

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
struct GateRunEnvelope {
    args: Run,
    upload: Id,
    masked_hash: BlobHash,
    raw_len: u64,
    spans: Vec<GateIngressSpan>,
}

/// Gate-delivered span custody descriptors for an uploaded session log consumed by `import.run`.
pub(crate) struct RunUploadEvidence {
    pub upload: Id,
    pub masked_hash: BlobHash,
    pub raw_len: u64,
    pub spans: Vec<IngressSpanInfo>,
}

// ---- Content-free persistent session ledger row -----------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct LedgerMessage {
    primary_key: ContentHash,
    alias_keys: Vec<ContentHash>,
    evidence: ContentHash,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct SessionLedgerRow {
    session: Id,
    conversation: Id,
    raw_hash: ContentHash,
    spans_hash: ContentHash,
    metadata_hash: ContentHash,
    links: Vec<(Id, Id)>,
    messages: Vec<LedgerMessage>,
}

pub(crate) fn session_ledger_key(place: Place, source: &str, native_session: &str) -> RowKey {
    let place_bytes = postcard::to_allocvec(&place).expect("place encodes");
    let place_len = (place_bytes.len() as u64).to_be_bytes();
    let source_len = (source.len() as u64).to_be_bytes();
    let native_len = (native_session.len() as u64).to_be_bytes();
    let id = Id::of(
        purposes::SESSION_KEY,
        &[
            &place_len,
            &place_bytes,
            &source_len,
            source.as_bytes(),
            &native_len,
            native_session.as_bytes(),
        ],
    );
    RowKey::by_id(kinds::SESSION_LEDGER, id)
}

fn room_conversation_of(room: Id) -> ConversationId {
    ConversationId(Id::of(
        PURPOSE_TALK_CONVERSATION,
        &[room.to_stored().as_slice()],
    ))
}

fn parse_id(text: &str, field: &str) -> Result<Id, Refusal> {
    hex::decode::<33>(text)
        .and_then(|bytes| Id::from_stored(&bytes))
        .ok_or_else(|| {
            Refusal::new(
                words::INPUT_UNREADABLE,
                format!("the field `{field}` is not a valid 66-hex id"),
            )
        })
}

fn hash_spans(spans: &[TalkSealedSpan]) -> ContentHash {
    let bytes = postcard::to_allocvec(spans).expect("spans encode");
    ContentHash::of(&bytes)
}

fn hash_json(val: &Value) -> ContentHash {
    let mut buf = Vec::new();
    write_canonical_json(val, &mut buf);
    ContentHash::of(&buf)
}

fn ledger_messages_of(messages: &[Value], spans: &[TalkSealedSpan]) -> Vec<LedgerMessage> {
    messages
        .iter()
        .enumerate()
        .map(|(idx, msg)| {
            let prefix = format!("/messages/{idx}/");
            let mut msg_spans: Vec<(Id, String, u64, u64)> = Vec::new();
            for s in spans {
                for (ptr, off, len) in &s.fields {
                    if let Some(sub) = ptr.strip_prefix(&prefix) {
                        msg_spans.push((s.reference, sub.to_owned(), *off, *len));
                    }
                }
            }
            msg_spans.sort_unstable();
            let (primary_key, alias_keys) = message_key_hashes(msg);
            let evidence = message_evidence_hash(msg, &msg_spans);
            LedgerMessage {
                primary_key,
                alias_keys,
                evidence,
            }
        })
        .collect()
}

#[derive(Deserialize)]
struct ScopeRoomSeen {
    room: Id,
    place: Place,
    in_now: bool,
}

fn caller_in_room(act: &Act<'_>, room: Id) -> Result<bool, Refusal> {
    let bytes = match act.core.call_verb(
        &Name::new("scope.read_rooms"),
        &ActInput::default().encode(),
    ) {
        InnerCall::Done(bytes) => bytes,
        InnerCall::Refused(r) => return Err(r),
        _ => return Ok(false),
    };
    let rooms: Vec<ScopeRoomSeen> = postcard::from_bytes(&bytes).map_err(|_| {
        Refusal::new(
            words::EXPORT_UNREADABLE,
            "scope.read_rooms answered an unreadable form",
        )
    })?;
    Ok(rooms
        .into_iter()
        .any(|r| r.room == room && r.in_now && act.cx.place.is_inside(&r.place)))
}

/// Validates supplied `(room, turn)` and trusted work ids (`project`, `task`,
/// `task_type_revision`, `attempt`, `actor`, `call`) against the authenticated caller and view.
fn validate_links_and_work(
    act: &Act<'_>,
    args: &SessionAsked,
) -> Result<(Vec<TalkRoomLink>, Option<Value>), Refusal> {
    let mut room_links = Vec::new();
    match (&args.room, &args.turn) {
        (Some(room_s), Some(turn_s)) => {
            let room = parse_id(room_s, "room")?;
            let turn = parse_id(turn_s, "turn")?;
            let tk = turn_key(room_conversation_of(room), TurnId(turn));
            if act.view.get(&tk).is_none() {
                return refuse(
                    words::ATTACH_REFUSED,
                    "the supplied room turn does not exist or is not visible to this caller",
                );
            }
            let is_owner = act
                .core
                .owners()
                .map(|owners| act.cx.actor_is_owner(&owners))
                .unwrap_or(false);
            if !is_owner && !caller_in_room(act, room)? {
                return refuse(
                    words::ATTACH_REFUSED,
                    "the caller is not a member of the supplied room",
                );
            }
            room_links.push(TalkRoomLink { room, turn });
        }
        (None, None) => {}
        _ => {
            return refuse(
                words::INPUT_UNREADABLE,
                "`room` and `turn` must be supplied together or both omitted",
            );
        }
    }

    let mut work = Map::new();
    if let Some(actor_s) = &args.actor {
        let actor = parse_id(actor_s, "actor")?;
        if actor != act.cx.actor.id && actor != act.cx.for_whom.id {
            return refuse(
                words::ATTACH_REFUSED,
                "the supplied `actor` does not match the authenticated caller",
            );
        }
        work.insert("actor".into(), json!(actor.to_hex()));
    }
    if let Some(call_s) = &args.call {
        let call = parse_id(call_s, "call")?;
        let receipt_exists = act
            .view
            .get(&RowKey::by_id(Name::new("gate.receipt"), call))
            .is_some();
        if call != act.cx.act && !receipt_exists {
            return refuse(
                words::ATTACH_REFUSED,
                "the supplied `call` does not match this act or a visible receipt",
            );
        }
        work.insert("call".into(), json!(call.to_hex()));
    }
    if let Some(project_s) = &args.project {
        let project = parse_id(project_s, "project")?;
        let ok = match act.cx.place.project {
            Axis::One(p) => p == project,
            Axis::Whole => {
                act.view
                    .get(&RowKey::by_id(TABLE_ENTITY, project))
                    .is_some_and(|row| row.kind == Name::new("project.project"))
                    || act
                        .view
                        .get(&RowKey::by_id(Name::new("project.root"), project))
                        .is_some()
            }
        };
        if !ok {
            return refuse(
                words::ATTACH_REFUSED,
                "the supplied `project` does not match the caller's place or a visible project",
            );
        }
        work.insert("project".into(), json!(project.to_hex()));
    }
    if let Some(task_s) = &args.task {
        let task = parse_id(task_s, "task")?;
        let ok = act
            .view
            .get(&RowKey::by_id(TABLE_ENTITY, task))
            .is_some_and(|row| row.kind == Name::new("tasks.task"));
        if !ok {
            return refuse(
                words::ATTACH_REFUSED,
                "the supplied `task` does not name a visible task",
            );
        }
        work.insert("task".into(), json!(task.to_hex()));
    }
    if let Some(rev_s) = &args.task_type_revision {
        let rev = parse_id(rev_s, "task_type_revision")?;
        let ok = act
            .view
            .get(&RowKey::by_id(task_types::TREE, rev))
            .is_some()
            || act
                .view
                .get(&RowKey::by_id(task_types::PLACEMENT, rev))
                .is_some();
        if !ok {
            return refuse(
                words::ATTACH_REFUSED,
                "the supplied `task_type_revision` does not name a visible task-type revision",
            );
        }
        work.insert("task_type_revision".into(), json!(rev.to_hex()));
    }
    if let Some(attempt_s) = &args.attempt {
        let attempt = parse_id(attempt_s, "attempt")?;
        let ok = act
            .view
            .get(&RowKey::by_id(Name::new("run.try"), attempt))
            .is_some()
            || act
                .view
                .get(&RowKey::by_id(Name::new("run.work"), attempt))
                .is_some()
            || act
                .view
                .get(&RowKey::by_id(Name::new("run.spawn"), attempt))
                .is_some();
        if !ok {
            return refuse(
                words::ATTACH_REFUSED,
                "the supplied `attempt` does not name a visible run attempt",
            );
        }
        work.insert("attempt".into(), json!(attempt.to_hex()));
    }

    let work_val = (!work.is_empty()).then_some(Value::Object(work));
    Ok((room_links, work_val))
}

fn decode_session_input(
    act: &Act<'_>,
    input: &[u8],
) -> Result<(SessionAsked, Option<Vec<u8>>, Vec<IngressSpanInfo>), Refusal> {
    let decl = act
        .decl
        .verbs
        .iter()
        .find(|v| v.name == crate::verbs::SESSION)
        .ok_or_else(|| super::no_such_entry(&crate::verbs::SESSION))?;
    let frame = read_input(decl, &act.cx.place, input)?;
    if let Some(rest) = frame.args.strip_prefix(ENVELOPE_MAGIC) {
        let env: GateSessionEnvelope = postcard::from_bytes(rest).or_else(|_| {
            refuse(
                words::INPUT_UNREADABLE,
                "the Gate session envelope does not decode",
            )
        })?;
        let spans = env
            .spans
            .into_iter()
            .map(|s| IngressSpanInfo {
                reference: s.reference,
                offset: s.offset,
                raw_length: s.raw_length,
                decoded_length: s.decoded_length,
                outer_decoded_length: s.outer_decoded_length,
                marker: s.marker,
            })
            .collect();
        return Ok((env.args, Some(env.parse_bytes), spans));
    }
    let args: SessionAsked = postcard::from_bytes(&frame.args).or_else(|_| {
        refuse(
            words::INPUT_UNREADABLE,
            "the arguments of import.session do not read as its input form",
        )
    })?;
    Ok((args, None, Vec::new()))
}

/// Entry point for the `import.session` verb.
pub(crate) fn import_session(act: &Act<'_>, input: &[u8]) -> Result<Answer, Refusal> {
    let (args, parse_bytes, ingress_spans) = decode_session_input(act, input)?;
    if args.snapshot.is_some() || args.offset.is_some() || args.total.is_some() {
        return refuse(
            words::INPUT_UNREADABLE,
            "piecewise uploads must be reassembled by the Gate before reaching the pack body",
        );
    }
    if !session::HARNESSES.contains(&args.harness.as_str()) {
        return refuse(
            words::EXPORT_UNREADABLE,
            format!(
                "unknown harness `{}`; expected one of {}",
                args.harness,
                session::HARNESSES.join(", ")
            ),
        );
    }
    if args.native.is_empty() || args.native.len() > PATH_BYTES_CEILING {
        return refuse(
            words::INPUT_UNREADABLE,
            "import.session requires a non-empty native session id",
        );
    }
    if args
        .parent
        .as_deref()
        .is_some_and(|p| p.is_empty() || p.len() > PATH_BYTES_CEILING)
    {
        return refuse(
            words::INPUT_UNREADABLE,
            "import.session parent id must be non-empty when present",
        );
    }

    let (room_links, work_meta) = validate_links_and_work(act, &args)?;
    let file = history_file_of(&args.native, args.parent.as_deref());
    let parse_slice: &[u8] = parse_bytes.as_deref().unwrap_or(&args.bytes);
    let parse_text = std::str::from_utf8(parse_slice).or_else(|_| {
        refuse(
            words::EXPORT_UNREADABLE,
            "the session stream is not valid UTF-8",
        )
    })?;

    let (mut messages, reparsed_prefixes) =
        parse_session_messages_with_reparsed(&args.harness, &file, parse_text, act.cx.at.0)
            .map_err(|err| {
                Refusal::new(
                    words::EXPORT_UNREADABLE,
                    format!("session log did not decode as {}: {err}", args.harness),
                )
            })?;
    let resolved = resolve_identity(&args.harness, &file, parse_text, &messages);
    let mut metadata = extract_session_metadata(&args.harness, parse_text, &messages);
    if let Some(work_val) = work_meta
        && let Some(obj) = metadata.as_object_mut()
    {
        obj.insert("work".into(), work_val);
    }

    let collected: Vec<CollectedSpan> = replace_markers_and_collect_fields_with_reparsed(
        &mut messages,
        &mut metadata,
        &ingress_spans,
        &reparsed_prefixes,
    );
    let talk_spans: Vec<TalkSealedSpan> = collected
        .into_iter()
        .map(|s| TalkSealedSpan {
            reference: s.reference,
            offset: s.offset,
            length: s.length,
            fields: s.fields,
        })
        .collect();

    let ledger_key = session_ledger_key(act.place, &resolved.source, &resolved.native_session);
    let existing: Option<SessionLedgerRow> = act.own(&ledger_key);
    let raw_hash = ContentHash::of(&args.bytes);
    let spans_hash = hash_spans(&talk_spans);
    let metadata_hash = hash_json(&metadata);
    let ledger_msgs = ledger_messages_of(&messages, &talk_spans);
    let requested_pairs: Vec<(Id, Id)> = room_links.iter().map(|l| (l.room, l.turn)).collect();

    if let Some(prev) = &existing {
        let sk = session_key(ConversationId(prev.conversation), SessionId(prev.session));
        // Erase fence: once the session row has been erased, never re-land it.
        if act.view.get(&sk).is_none() {
            return Ok(Answer {
                output: encode(&SessionImported::landed(prev.session, 0)),
                batch: Batch::new(),
                ..Answer::default()
            }
            .ending_in(receipts::KNOWN));
        }
        let links_covered = requested_pairs.iter().all(|pair| prev.links.contains(pair));
        if prev.raw_hash == raw_hash
            && prev.spans_hash == spans_hash
            && prev.metadata_hash == metadata_hash
            && prev.messages == ledger_msgs
            && links_covered
        {
            return Ok(Answer {
                output: encode(&SessionImported::landed(prev.session, 0)),
                batch: Batch::new(),
                ..Answer::default()
            }
            .ending_in(receipts::KNOWN));
        }
    }

    let mut all_links_set: BTreeSet<(Id, Id)> = existing
        .as_ref()
        .map(|prev| prev.links.iter().copied().collect())
        .unwrap_or_default();
    all_links_set.extend(requested_pairs);
    let all_links: Vec<(Id, Id)> = all_links_set.into_iter().collect();
    let talk_links: Vec<TalkRoomLink> = all_links
        .iter()
        .map(|&(room, turn)| TalkRoomLink { room, turn })
        .collect();

    let ingest = TalkIngestSession {
        source: resolved.source,
        native_session: resolved.native_session,
        root: resolved.root,
        parent: resolved.parent_session.map(|session| TalkParent {
            session,
            message_id: resolved.parent_message_id,
            spawn_id: resolved.parent_spawn_id,
        }),
        thread: None,
        links: talk_links,
        messages,
        raw: args.bytes,
        metadata,
        spans: talk_spans,
    };

    let ingested = match call_talk_ingest(act, &ingest)? {
        KeeperCall::Done(ingested) => ingested,
        KeeperCall::Held(held) => return Ok(Answer::waiting_on(held)),
        KeeperCall::Absent => {
            return refuse(
                words::KEEPER_UNAVAILABLE,
                "talk.session.ingest is not installed or available; a document alone is never reported as a successful session import",
            );
        }
    };

    let updated = SessionLedgerRow {
        session: ingested.session,
        conversation: ingested.conversation,
        raw_hash,
        spans_hash,
        metadata_hash,
        links: all_links,
        messages: ledger_msgs,
    };
    let batch = Batch::new().put(act.row(ledger_key, kinds::SESSION_LEDGER, &updated)?);
    let word = if ingested.added > 0 {
        receipts::LANDED
    } else {
        receipts::KNOWN
    };
    Ok(Answer {
        output: encode(&SessionImported::landed(ingested.session, ingested.added)),
        batch,
        ..Answer::default()
    }
    .ending_in(word))
}

/// Outcome of trying to route a shipped agent history upload through Talk's keeper during `import.run`.
pub(crate) enum RunKeeperOutcome {
    /// Keeper is installed and ingested the rich session; returns the batch updating the session ledger.
    Landed(TalkIngested, Batch),
    /// Keeper is not installed (isolated pack): fall back to legacy document-only behavior.
    KeeperAbsent,
    /// Keeper held the nested act.
    Held(HeldAct),
}

/// Decodes `import.run` input, unwrapping the Gate-delivered selective span custody envelope when
/// the referenced upload carried sealed Secret spans.
pub(crate) fn decode_run_input(
    act: &Act<'_>,
    input: &[u8],
) -> Result<(Run, Option<RunUploadEvidence>), Refusal> {
    let decl = act
        .decl
        .verbs
        .iter()
        .find(|v| v.name == crate::verbs::RUN)
        .ok_or_else(|| super::no_such_entry(&crate::verbs::RUN))?;
    let frame = read_input(decl, &act.cx.place, input)?;
    if let Some(rest) = frame.args.strip_prefix(RUN_ENVELOPE_MAGIC) {
        let env: GateRunEnvelope = postcard::from_bytes(rest).or_else(|_| {
            refuse(
                words::INPUT_UNREADABLE,
                "the Gate run envelope does not decode",
            )
        })?;
        let spans = env
            .spans
            .into_iter()
            .map(|s| IngressSpanInfo {
                reference: s.reference,
                offset: s.offset,
                raw_length: s.raw_length,
                decoded_length: s.decoded_length,
                outer_decoded_length: s.outer_decoded_length,
                marker: s.marker,
            })
            .collect();
        return Ok((
            env.args,
            Some(RunUploadEvidence {
                upload: env.upload,
                masked_hash: env.masked_hash,
                raw_len: env.raw_len,
                spans,
            }),
        ));
    }
    let args: Run = postcard::from_bytes(&frame.args).or_else(|_| {
        refuse(
            words::INPUT_UNREADABLE,
            "the arguments of import.run do not read as its input form",
        )
    })?;
    Ok((args, None))
}

fn build_parse_bytes_from_masked(
    masked: &[u8],
    spans: &[IngressSpanInfo],
) -> Result<Vec<u8>, Refusal> {
    let mut out = Vec::with_capacity(masked.len() + spans.len() * 48);
    let mut cursor = 0usize;
    for span in spans {
        let start = usize::try_from(span.offset)
            .or_else(|_| refuse(words::INPUT_UNREADABLE, "span offset exceeds platform size"))?;
        let len = usize::try_from(span.raw_length)
            .or_else(|_| refuse(words::INPUT_UNREADABLE, "span length exceeds platform size"))?;
        let end = start
            .checked_add(len)
            .ok_or_else(|| Refusal::new(words::INPUT_UNREADABLE, "span range overflows"))?;
        if start < cursor || end > masked.len() {
            return refuse(
                words::INPUT_UNREADABLE,
                "span range is out of order or out of bounds for upload bytes",
            );
        }
        if !masked[start..end].iter().all(|&b| b == b'*') {
            return refuse(
                words::INPUT_UNREADABLE,
                "upload bytes do not match the masked span range",
            );
        }
        out.extend_from_slice(&masked[cursor..start]);
        out.extend_from_slice(span.marker.as_bytes());
        cursor = end;
    }
    out.extend_from_slice(&masked[cursor..]);
    Ok(out)
}

/// Routes a shipped agent format (`ClaudeCodeLog`, `CodexRollout`, `HookTranscript`,
/// `AntigravityLog`) uploaded via `import.run` through the same rich adapters and Talk's keeper
/// when Talk is installed. Returns `KeeperAbsent` when running as an isolated pack without Talk.
pub(crate) fn ingest_from_run(
    act: &Act<'_>,
    format: Format,
    bytes: &[u8],
    file_stem: Option<&str>,
    evidence: Option<&RunUploadEvidence>,
) -> Result<RunKeeperOutcome, Refusal> {
    let parse_bytes = if let Some(ev) = evidence
        && !ev.spans.is_empty()
    {
        if ev.masked_hash != BlobHash::of(bytes) || ev.raw_len != bytes.len() as u64 {
            return refuse(
                words::INPUT_UNREADABLE,
                "Gate upload span evidence does not match the upload bytes",
            );
        }
        Some(build_parse_bytes_from_masked(bytes, &ev.spans)?)
    } else {
        None
    };
    let ingress_spans: &[IngressSpanInfo] = evidence.map_or(&[], |ev| ev.spans.as_slice());
    let parse_slice: &[u8] = parse_bytes.as_deref().unwrap_or(bytes);
    let Ok(parse_text) = std::str::from_utf8(parse_slice) else {
        return Ok(RunKeeperOutcome::KeeperAbsent);
    };
    let Some(harness) = detect_format_harness(format, parse_text) else {
        return Ok(RunKeeperOutcome::KeeperAbsent);
    };
    let stem = file_stem.expect("stem validated by gather");
    let file = history_file_of(stem, None);
    let Ok((mut messages, reparsed_prefixes)) =
        parse_session_messages_with_reparsed(harness, &file, parse_text, act.cx.at.0)
    else {
        return Ok(RunKeeperOutcome::KeeperAbsent);
    };
    let resolved = resolve_identity(harness, &file, parse_text, &messages);
    let mut metadata = extract_session_metadata(harness, parse_text, &messages);
    let collected: Vec<CollectedSpan> = replace_markers_and_collect_fields_with_reparsed(
        &mut messages,
        &mut metadata,
        ingress_spans,
        &reparsed_prefixes,
    );
    let talk_spans: Vec<TalkSealedSpan> = collected
        .into_iter()
        .map(|s| TalkSealedSpan {
            reference: s.reference,
            offset: s.offset,
            length: s.length,
            fields: s.fields,
        })
        .collect();
    let ledger_key = session_ledger_key(act.place, &resolved.source, &resolved.native_session);
    let existing: Option<SessionLedgerRow> = act.own(&ledger_key);
    let raw_hash = ContentHash::of(bytes);
    let spans_hash = hash_spans(&talk_spans);
    let metadata_hash = hash_json(&metadata);
    let ledger_msgs = ledger_messages_of(&messages, &talk_spans);

    if let Some(prev) = &existing {
        let sk = session_key(ConversationId(prev.conversation), SessionId(prev.session));
        if act.view.get(&sk).is_none()
            || (prev.raw_hash == raw_hash
                && prev.spans_hash == spans_hash
                && prev.metadata_hash == metadata_hash
                && prev.messages == ledger_msgs)
        {
            return Ok(RunKeeperOutcome::Landed(
                TalkIngested {
                    session: prev.session,
                    added: 0,
                    conversation: prev.conversation,
                    associations: Vec::new(),
                },
                Batch::new(),
            ));
        }
    }

    let existing_links = existing
        .as_ref()
        .map(|prev| prev.links.clone())
        .unwrap_or_default();
    let talk_links = existing_links
        .iter()
        .map(|&(room, turn)| TalkRoomLink { room, turn })
        .collect();

    let ingest = TalkIngestSession {
        source: resolved.source,
        native_session: resolved.native_session,
        root: resolved.root,
        parent: resolved.parent_session.map(|session| TalkParent {
            session,
            message_id: resolved.parent_message_id,
            spawn_id: resolved.parent_spawn_id,
        }),
        thread: None,
        links: talk_links,
        messages,
        raw: bytes.to_vec(),
        metadata,
        spans: talk_spans,
    };

    match call_talk_ingest(act, &ingest)? {
        KeeperCall::Absent => Ok(RunKeeperOutcome::KeeperAbsent),
        KeeperCall::Held(held) => Ok(RunKeeperOutcome::Held(held)),
        KeeperCall::Done(ingested) => {
            let updated = SessionLedgerRow {
                session: ingested.session,
                conversation: ingested.conversation,
                raw_hash,
                spans_hash,
                metadata_hash,
                links: existing_links,
                messages: ledger_msgs,
            };
            let batch = Batch::new().put(act.row(ledger_key, kinds::SESSION_LEDGER, &updated)?);
            Ok(RunKeeperOutcome::Landed(ingested, batch))
        }
    }
}

enum KeeperCall {
    Done(TalkIngested),
    Held(HeldAct),
    Absent,
}

fn call_talk_ingest(act: &Act<'_>, ingest: &TalkIngestSession) -> Result<KeeperCall, Refusal> {
    let input = ActInput {
        place: Some(act.place),
        args: encode(ingest),
        ..Default::default()
    };
    match act.core.call_verb(&TALK_SESSION_INGEST, &input.encode()) {
        InnerCall::Done(bytes) => {
            let ingested: TalkIngested = postcard::from_bytes(&bytes).or_else(|_| {
                refuse(
                    words::EXPORT_UNREADABLE,
                    "talk.session.ingest answered an unreadable form",
                )
            })?;
            Ok(KeeperCall::Done(ingested))
        }
        InnerCall::Held(held) => Ok(KeeperCall::Held(held)),
        InnerCall::Refused(r) if KEEPER_ABSENT_WORDS.contains(&r.word.as_str()) => {
            Ok(KeeperCall::Absent)
        }
        InnerCall::Refused(r) => Err(r),
        InnerCall::DoneNotAtHand(_) => refuse(
            words::KEEPER_UNAVAILABLE,
            "talk.session.ingest did not return its answer",
        ),
    }
}
