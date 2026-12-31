//! The keeper commit is separate from the reads used to plan it. In particular
//! neither a room index nor a room post is a source of the imported words.
//! Indexing uses ordinary Memory moves after the Gate exposes that commit.
use super::kept::LastConversation;
use super::{Call, done, refuse};
use crate::kept_forms::{turn_row_key, turn_row_key_in};
use crate::{forms::TurnSeen, keys, kinds, session::*, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::conversation::*;
use core_pack_api::rows::form::encode;
use core_pack_api::rows::memory::{
    NewRecord, RecordId, Source, TABLE_RECORD, WriteContext, record_key,
};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{
    Batch, BlobHash, ByteRange, Draft, Expected, KindDecl, RowKey, Shape, View,
};
use core_pack_api::{ActInput, Answer, InnerCall};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn invalid() -> Refusal {
    refuse(
        words::INPUT_UNREADABLE,
        "expected a normalized session snapshot".into(),
    )
}
fn absent() -> Refusal {
    refuse(
        words::LINK_REFUSED,
        "no such session, part or continuation here".into(),
    )
}
fn wire<T: Serialize>(v: &T) -> Vec<u8> {
    postcard::to_allocvec(v).expect("positional data")
}
fn stored<T: Serialize>(v: &T) -> Result<Vec<u8>, Refusal> {
    encode(v).map_err(|_| invalid())
}

// One new family of Talk's conversation index under the kept session.
// A version reuses a prefix of the preceding membership and of its raw bytes.
#[derive(Serialize, Deserialize)]
struct Snapshot {
    prefix: usize,
    tail: Vec<Association>,
    raw: Payload,
    shared: u64,
    suffix: BlobHash,
    links: Vec<RoomLink>,
    metadata: Vec<u8>,
    spans: Vec<SealedSpan>,
    ingester: Id,
}

#[derive(Default)]
struct History {
    members: Vec<Association>,
    versions: Vec<(RowKey, Snapshot)>,
}

fn under(key: &RowKey, family: &[u8]) -> Vec<u8> {
    [key.key.as_slice(), family].concat()
}
fn membership(versions: &[(RowKey, Snapshot)]) -> Result<Vec<Association>, Refusal> {
    let mut members = Vec::new();
    for (_, version) in versions {
        if version.prefix > members.len() {
            return Err(absent());
        }
        members.truncate(version.prefix);
        members.extend_from_slice(&version.tail);
    }
    Ok(members)
}

fn history_versions(call: &Call<'_>, key: &RowKey) -> Result<Vec<(RowKey, Snapshot)>, Refusal> {
    let mut versions = Vec::new();
    for (bytes, row) in call.view.scan(&kinds::ROOM_INDEX, &under(key, b"/snap/")) {
        let version: Snapshot = row.read().ok_or_else(absent)?;
        versions.push((RowKey::new(kinds::ROOM_INDEX, bytes), version));
    }
    Ok(versions)
}

fn history(call: &Call<'_>, key: &RowKey) -> Result<History, Refusal> {
    let versions = history_versions(call, key)?;
    Ok(History {
        members: membership(&versions)?,
        versions,
    })
}

fn message(call: &Call<'_>, key: &RowKey) -> Option<ImportedMessage> {
    let body: MessageBody = call.view.get(key)?.read_in_form().ok()?;
    postcard::from_bytes(&body.kept).ok()
}

fn anchor(
    call: &Call<'_>,
    conversation: ConversationId,
    parent: &Parent,
) -> Result<Option<TurnId>, Refusal> {
    let key = session_key(conversation, session_id(conversation, &parent.session));
    if call.view.get(&key).is_none() {
        return Ok(None);
    }
    let mut found = None;
    for member in history(call, &key)?.members {
        if parent
            .message_id
            .as_ref()
            .is_some_and(|id| id != &member.message_id)
        {
            continue;
        }
        let (turn, key) = member.keys(conversation);
        let Some(kept) = message(call, &key) else {
            continue;
        };
        let spawned = |id: &str| {
            parts(&kept.message)
                .iter()
                .any(|p| p["kind"] == "tool_call" && p["id"] == id)
                || kept.message["spawnId"] == id
        };
        if parent
            .spawn_id
            .as_deref()
            .map_or(parent.message_id.is_some(), spawned)
            && call.view.get(&turn).is_some()
        {
            if found.is_some() {
                return Ok(None);
            }
            found = Some(TurnId(member.turn));
        }
    }
    Ok(found)
}

/// `scope.read_rooms`'s directory prefix. Membership is not inferred from
/// a work link (the link may name a room at a different place).
#[derive(Deserialize)]
struct ScopeRoom {
    room: Id,
    place: Place,
    in_now: bool,
}
fn roster(call: &Call<'_>, args: &IngestSession) -> Result<Option<Within>, Refusal> {
    if let Some(thread) = args.thread {
        return Ok(Some(Within::Thread(thread)));
    }
    let bytes = match call.core.call_verb(
        &Name::new("scope.read_rooms"),
        &ActInput::default().encode(),
    ) {
        InnerCall::Done(bytes) => bytes,
        InnerCall::Refused(r) => return Err(r),
        _ => return Err(absent()),
    };
    let rooms: Vec<ScopeRoom> = postcard::from_bytes(&bytes).map_err(|_| invalid())?;
    let here: Vec<Id> = rooms
        .into_iter()
        .filter(|r| r.in_now && r.place == call.cx.place)
        .map(|r| r.room)
        .collect();
    if let Some(link) = args.links.iter().find(|link| {
        here.contains(&link.room) && call.core.room_has_member(link.room, call.cx.actor.id)
    }) {
        return Ok(Some(Within::Room(link.room)));
    }
    Ok(here.into_iter().next().map(Within::Room))
}

impl KeepSession {
    fn birth(&mut self, key: RowKey, body: &impl Serialize) -> Result<(), Refusal> {
        self.rows.push((key, stored(body)?));
        Ok(())
    }
    fn payload(&mut self, key: &RowKey, kind: PayloadKind, bytes: Vec<u8>) -> Payload {
        let hash = BlobHash::of(&bytes);
        let payload = Payload {
            binding: identify("field", (key, kind, hash)),
            length: bytes.len() as u64,
            hash,
            kind,
        };
        self.blobs.push((key.clone(), bytes));
        payload
    }
}

pub(super) fn keep(call: &Call<'_>, plan: KeepSession) -> Result<Answer, Refusal> {
    let mut batch = Batch::new();
    for (key, body) in plan.rows {
        if !KEPT_TABLES.contains(&key.table) && key.table != kinds::ROOM_INDEX {
            return Err(invalid());
        }
        let row = Draft::new(key.clone(), key.table.clone(), call.cx.place, body);
        batch = batch.expect(key, Expected::Absent).put(row);
    }
    for (key, bytes) in plan.blobs {
        batch = batch.use_blob(key, call.core.stage_blob(&bytes)?)
    }
    Ok(done(&(), batch))
}

fn descriptor(payload: &Payload) -> Value {
    json!({"binding":payload.binding,"length":payload.length,"kind":payload.kind})
}

fn bind_fields(
    plan: &mut KeepSession,
    key: &RowKey,
    message: &mut Value,
    split: usize,
) -> Vec<Payload> {
    let mut payloads = Vec::new();
    let mut bind = |v: &mut Value| {
        let (kind, bytes) = match &*v {
            Value::String(s) if s.len() <= split => return,
            Value::String(s) => (PayloadKind::String, s.as_bytes().to_vec()),
            // The longest number is written in 24 bytes.
            Value::Null | Value::Bool(_) | Value::Number(_) if split >= 32 => return,
            _ => (PayloadKind::Json, v.to_string().into_bytes()),
        };
        if bytes.len() > split {
            let payload = plan.payload(key, kind, bytes);
            *v = descriptor(&payload);
            payloads.push(payload);
        }
    };
    for (field, v) in message.as_object_mut().into_iter().flatten() {
        if field == "parts" {
            for part in v.as_array_mut().into_iter().flatten() {
                for (name, value) in part.as_object_mut().into_iter().flatten() {
                    if !matches!(name.as_str(), "kind" | "id" | "is_error") {
                        bind(value)
                    }
                }
            }
        } else if !matches!(
            field.as_str(),
            "messageId" | "conversationId" | "role" | "speakerId" | "platformSource"
        ) {
            bind(v)
        }
    }
    payloads
}

fn pin(session: Id, turn: &RowKey, message: &RowKey, part: u64, kind: &str) -> PartPin {
    PartPin {
        session,
        turn: turn.clone(),
        message: message.clone(),
        part,
        kind: kind.into(),
        source: if kind == "tool_result" {
            Source::ToolOutput
        } else {
            Source::Imported
        },
    }
}

/// The sealed spans of a session, under the index of the message each lies in as its path writes it.
type MessageSpans<'a> = BTreeMap<&'a str, Vec<(Id, &'a str, u64, u64)>>;

fn message_spans(spans: &[SealedSpan]) -> MessageSpans<'_> {
    let mut out = MessageSpans::new();
    for span in spans {
        for (path, offset, length) in &span.fields {
            let of_message = path.strip_prefix("/messages/");
            if let Some((index, sub)) = of_message.and_then(|path| path.split_once('/')) {
                let lies = (span.reference, sub, *offset, *length);
                out.entry(index).or_default().push(lies);
            }
        }
    }
    for held in out.values_mut() {
        held.sort_unstable();
    }
    out
}

/// Source-local ids can recur on different branches or even twice on one.
/// A receipt time changing on a repeated parse is not a new source revision.
fn identity(
    session: Id,
    message: &Value,
    msg_spans: &[(Id, &str, u64, u64)],
    seen: &mut BTreeMap<String, u64>,
) -> (Id, Id) {
    let branch = json!([message["branch"], message["branchId"]]);
    let native = json!([branch, message["messageId"]]).to_string();
    let n = seen.entry(native.clone()).or_default();
    let local = identify("native", (session, native, *n));
    *n += 1;
    let mut source = message.clone();
    source.as_object_mut().unwrap().remove("recordedAt");
    let revision = if msg_spans.is_empty() {
        identify("revision", (local, source.to_string()))
    } else {
        identify("revision", (local, source.to_string(), msg_spans))
    };
    (local, revision)
}

struct Evidence {
    pin: PartPin,
    text: String,
    native: String,
}

fn plan_messages(
    call: &Call<'_>,
    out: &mut Ingested,
    plan: &mut KeepSession,
    messages: &[Value],
    spans: &[SealedSpan],
) -> Result<Vec<Evidence>, Refusal> {
    let conversation = ConversationId(out.conversation);
    let split = call.body.most(call.cx, &keys::MESSAGE_SPLIT_AT)?;
    let spans = message_spans(spans);
    let mut evidence = Vec::new();
    let mut seen = BTreeMap::new();
    let mut prior = BTreeMap::new();
    let mut msg_index = 0usize;
    for group in call.body.session_turns(messages) {
        let mut search = group["search"].as_array().ok_or_else(invalid)?.iter();
        let mut turn = None;
        for (order, m) in group["messages"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .enumerate()
        {
            let native = m["messageId"].as_str().ok_or_else(invalid)?.to_owned();
            let msg_spans = spans.get(msg_index.to_string().as_str());
            msg_index += 1;
            let msg_spans = msg_spans.map(Vec::as_slice).unwrap_or_default();
            let (local, revision) = identity(out.session, m, msg_spans, &mut seen);
            let turn = *turn.get_or_insert_with(|| {
                identify(
                    "turn",
                    (local, m["role"].to_string(), m["speakerId"].to_string()),
                )
            });
            let assoc = Association {
                message_id: native.clone(),
                turn,
                message: revision,
            };
            let (tk, mk) = assoc.keys(conversation);
            if order == 0 {
                let branch = json!([m["branch"], m["branchId"]]).to_string();
                let follows = prior.insert(branch, TurnId(turn));
                if call.view.get(&tk).is_none() {
                    let kept = json!({
                        "imported": true, "speakerId":m["speakerId"],
                        "role":m["role"], "occurredAt":m["occurredAt"]
                    });
                    let body = TurnBody {
                        conversation,
                        session: SessionId(out.session),
                        author: call.cx.actor.id,
                        at: Moment(m["occurredAt"].as_u64().unwrap_or(call.cx.at.0)),
                        follows,
                        thread: None,
                        text: String::new(),
                        level: level::PUBLIC,
                        kept: kept.to_string().into_bytes(),
                    };
                    plan.birth(tk.clone(), &body)?;
                }
            }
            let mut pins = Vec::new();
            for (ordinal, part) in parts(m).iter().enumerate() {
                let kind = part["kind"].as_str().ok_or_else(invalid)?;
                let p = pin(out.session, &tk, &mk, ordinal as u64, kind);
                if crate::session::searchable(part).is_some() {
                    let entry = search.next().ok_or_else(invalid)?;
                    evidence.push(Evidence {
                        pin: p.clone(),
                        native: native.clone(),
                        text: entry["text"].as_str().ok_or_else(invalid)?.to_owned(),
                    });
                }
                pins.push(p);
            }
            if call.view.get(&mk).is_none() {
                let mut message = m.clone();
                let payloads = bind_fields(plan, &mk, &mut message, split);
                let text = message["content"].as_str().unwrap_or_default().to_owned();
                let body = MessageBody {
                    conversation,
                    turn: TurnId(turn),
                    order: order.try_into().map_err(|_| invalid())?,
                    text,
                    level: level::PUBLIC,
                    kept: wire(&ImportedMessage {
                        message,
                        pins,
                        payloads,
                    }),
                };
                plan.birth(mk, &body)?;
                out.added += 1;
            }
            out.associations.push(assoc);
        }
    }
    Ok(evidence)
}

fn publish(call: &Call<'_>, out: &Ingested, evidence: Vec<Evidence>) -> Result<Batch, Refusal> {
    let memory = call.core.memory();
    let writer = WriteContext {
        writer: memory.writer().ok_or_else(absent)?,
        at: call.cx.at,
    };
    let kind = KindDecl::new(
        Name::new("memory.conversation.part"),
        TABLE_RECORD,
        Shape::Record,
    );
    let mut batch = Batch::new();
    for Evidence { pin, text, native } in evidence {
        let origin = identify("part", (&pin.message, pin.part))
            .to_stored()
            .to_vec();
        let key = record_key(RecordId::of(&[kind.name.as_str().as_bytes(), &origin]));
        if call.view.get(&key).is_some() {
            continue;
        }
        let fields = BTreeMap::from([
            ("session".into(), out.session.to_hex()),
            (
                "turn".into(),
                crate::kept_forms::own_id(&pin.turn.key)
                    .ok_or_else(absent)?
                    .to_hex(),
            ),
            (
                "message".into(),
                crate::kept_forms::own_id(&pin.message.key)
                    .ok_or_else(absent)?
                    .to_hex(),
            ),
            ("messageId".into(), native),
            ("part".into(), pin.part.to_string()),
            ("kind".into(), pin.kind.clone()),
            ("ancestry".into(), "Imported".into()),
            ("pin".into(), json!(pin).to_string()),
        ]);
        let record = NewRecord {
            place: call.cx.place,
            text,
            fields,
            level: level::PUBLIC,
            source: pin.source,
            origin,
            written_from: vec![
                session_key(ConversationId(out.conversation), SessionId(out.session)),
                pin.turn,
                pin.message,
            ],
            occurred: None,
        };
        let (_, put) = memory.put_record(call.view, &kind, &writer, record)?;
        batch = batch.and(put);
    }
    Ok(batch)
}

fn room_prefix(link: RoomLink) -> Vec<u8> {
    under(&turn_row_key(link.room, link.turn), b"/import/")
}

/// Project only a link whose destination this same reader can actually see.
pub(super) fn link(call: &Call<'_>, turn: &mut TurnSeen) {
    link_page(call, std::slice::from_mut(turn));
}

/// [`link`] of each turn of a page.
pub(super) fn link_page(call: &Call<'_>, turns: &mut [TurnSeen]) {
    let mut conversation = LastConversation::default();
    for turn in turns {
        if turn.row.started_session.is_some() {
            continue;
        }
        let of = turn_row_key_in(conversation.of(turn.row.room), turn.turn);
        turn.row.started_session = call
            .view
            .scan(&kinds::ROOM_INDEX, &under(&of, b"/import/"))
            .into_iter()
            .find_map(|(_, row)| {
                let (c, s): (ConversationId, SessionId) = row.read()?;
                call.view.get(&session_key(c, s)).map(|_| s.0)
            });
    }
}

fn mask(bytes: &mut [u8], offset: u64, length: u64) -> Result<(), Refusal> {
    let end = offset.checked_add(length).ok_or_else(invalid)?;
    bytes
        .get_mut(
            usize::try_from(offset).map_err(|_| invalid())?
                ..usize::try_from(end).map_err(|_| invalid())?,
        )
        .ok_or_else(invalid)?
        .fill(b'*');
    Ok(())
}

fn mask_matches(args: &mut IngestSession) -> Result<(), Refusal> {
    if args.spans.is_empty() {
        return Ok(());
    }
    let mut fields = json!({"messages":args.messages,"metadata":args.metadata});
    for span in &args.spans {
        mask(&mut args.raw, span.offset, span.length)?;
        for (path, offset, length) in &span.fields {
            let v = fields.pointer_mut(path).ok_or_else(invalid)?;
            let mut bytes = v.as_str().ok_or_else(invalid)?.as_bytes().to_vec();
            mask(&mut bytes, *offset, *length)?;
            *v = Value::String(String::from_utf8(bytes).map_err(|_| invalid())?);
        }
    }
    args.messages = fields["messages"]
        .take()
        .as_array_mut()
        .map(std::mem::take)
        .ok_or_else(invalid)?;
    args.metadata = fields["metadata"].take();
    Ok(())
}

fn snapshot(
    plan: &mut KeepSession,
    history: &History,
    key: &RowKey,
    ingester: Id,
    raw: Payload,
    out: &Ingested,
    args: IngestSession,
) -> Result<(), Refusal> {
    let prefix = history
        .members
        .iter()
        .zip(&out.associations)
        .take_while(|(a, b)| a == b)
        .count();
    let metadata = args.metadata.to_string().into_bytes();
    let previous = history.versions.last().map(|(_, v)| v);
    if previous.is_some_and(|v| {
        v.raw.hash == raw.hash
            && v.links == args.links
            && v.metadata == metadata
            && v.spans == args.spans
    }) && out.associations == history.members
    {
        return Ok(());
    }
    let version = history.versions.len() as u64;
    let index = RowKey::new(
        kinds::ROOM_INDEX,
        [under(key, b"/snap/"), version.to_be_bytes().to_vec()].concat(),
    );
    let shared = previous
        .map(|v| v.raw.length as usize)
        .filter(|&n| {
            args.raw
                .get(..n)
                .is_some_and(|head| Some(BlobHash::of(head)) == previous.map(|v| v.raw.hash))
        })
        .unwrap_or(0);
    let suffix = BlobHash::of(&args.raw[shared..]);
    if previous.is_none() && !args.raw.is_empty() {
        plan.blobs.push((key.clone(), args.raw));
    } else if shared < args.raw.len() {
        plan.blobs
            .push((index.clone(), args.raw[shared..].to_vec()));
    }
    let version = Snapshot {
        prefix,
        tail: out.associations[prefix..].to_vec(),
        raw,
        suffix,
        shared: shared as u64,
        links: args.links,
        metadata,
        spans: args.spans,
        ingester,
    };
    plan.rows.push((index, wire(&version)));
    Ok(())
}

pub(super) fn ingest(call: &Call<'_>, mut args: IngestSession) -> Result<Answer, Refusal> {
    if args.source.is_empty()
        || args.native_session.is_empty()
        || args
            .messages
            .iter()
            .any(|m| !m["messageId"].is_string() || !m["parts"].is_array())
    {
        return Err(invalid());
    }
    mask_matches(&mut args)?;
    let cx = call.cx;
    let root = args
        .root
        .as_ref()
        .or_else(|| args.parent.as_ref().map(|p| &p.session))
        .unwrap_or(&args.native_session);
    let c = ConversationId(identify("conversation", (cx.place, &args.source, root)));
    let s = session_id(c, &args.native_session);
    let key = session_key(c, s);
    let mut plan = KeepSession::default();
    let mut out = Ingested {
        session: s.0,
        conversation: c.0,
        added: 0,
        associations: Vec::new(),
    };
    if call.view.get(&conversation_key(c)).is_none() {
        plan.birth(
            conversation_key(c),
            &ConversationBody {
                person: cx.actor.id,
                at: cx.at,
                level: level::PUBLIC,
                within: roster(call, &args)?,
                kept: wire(&(&args.source, root)),
            },
        )?;
    }
    let hash = BlobHash::of(&args.raw);
    let raw = Payload {
        binding: if args.spans.is_empty() {
            identify("raw", (&key, hash))
        } else {
            identify("raw", (&key, hash, &args.spans))
        },
        length: args.raw.len() as u64,
        hash,
        kind: PayloadKind::Bytes,
    };
    let history = if call.view.get(&key).is_some() {
        history(call, &key)?
    } else {
        let anchor = args
            .parent
            .as_ref()
            .map(|p| anchor(call, c, p))
            .transpose()?
            .flatten();
        plan.birth(
            key.clone(),
            &SessionBody {
                conversation: c,
                at: cx.at,
                anchor,
                seated: None,
                level: level::PUBLIC,
                kept: wire(&ImportedSession {
                    source: args.source.clone(),
                    native: args.native_session.clone(),
                    parent: args.parent.clone(),
                    raw: raw.clone(),
                }),
            },
        )?;
        History::default()
    };
    let evidence = plan_messages(call, &mut out, &mut plan, &args.messages, &args.spans)?;
    let mut links = BTreeSet::new();
    for &link in &args.links {
        let reverse = RowKey::new(
            kinds::ROOM_INDEX,
            [room_prefix(link), s.0.to_stored().to_vec()].concat(),
        );
        if links.insert(reverse.clone()) && call.view.get(&reverse).is_none() {
            plan.rows.push((reverse, wire(&(c, s))))
        }
    }
    snapshot(&mut plan, &history, &key, cx.actor.id, raw, &out, args)?;
    if !plan.rows.is_empty() {
        let input = ActInput {
            place: Some(cx.place),
            args: wire(&plan),
            ..Default::default()
        };
        match call.core.call_verb(&verbs::SESSION_KEEP, &input.encode()) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::Refused(r) => return Err(r),
        }
    }
    // A retry after the inner commit still completes every missing index move.
    if call.view.get(&key).is_none() {
        return Err(absent());
    }
    Ok(done(&out, publish(call, &out, evidence)?))
}

#[allow(clippy::too_many_arguments)]
fn read_chunk(
    call: &Call<'_>,
    key: &RowKey,
    hash: &BlobHash,
    offset: u64,
    from: u64,
    length: u64,
    limit: u64,
    kind: PayloadKind,
) -> Result<Value, Refusal> {
    if offset > length {
        return Err(absent());
    }
    let len = limit.min(length - offset);
    let bytes = call
        .core
        .read_blob(call.view, key, hash, ByteRange { from, len })?;
    Ok(json!({"bytes":bytes,"next":(offset+len<length).then_some(offset+len),"kind":kind}))
}

fn raw_range(
    call: &Call<'_>,
    session: &RowKey,
    versions: &[(RowKey, Snapshot)],
    version: &Snapshot,
    offset: u64,
    limit: u64,
) -> Result<Value, Refusal> {
    if offset > version.raw.length {
        return Err(absent());
    }
    if version.raw.length == 0 {
        return Ok(json!({"bytes":[],"next":null,"kind":version.raw.kind}));
    }
    // A range stops at a chunk boundary. Offsets always refer to the
    // requested version, including when that chunk belongs to an ancestor.
    for (n, (key, v)) in versions.iter().enumerate().rev() {
        if offset >= v.shared && (v.raw.length > v.shared || n == 0) {
            let mut result = read_chunk(
                call,
                if n == 0 { session } else { key },
                &v.suffix,
                offset,
                offset - v.shared,
                v.raw.length,
                limit,
                version.raw.kind,
            )?;
            let end = offset + result["bytes"].as_array().unwrap().len() as u64;
            result["next"] = json!((end < version.raw.length).then_some(end));
            return Ok(result);
        }
        if v.shared == 0 {
            break;
        }
    }
    Err(absent())
}

fn range(
    call: &Call<'_>,
    session: &RowKey,
    c: ConversationId,
    versions: &[(RowKey, Snapshot)],
    binding: Id,
    offset: u64,
) -> Result<Value, Refusal> {
    let limit = call.body.most(call.cx, &keys::MESSAGE_SPLIT_AT)? as u64;
    if let Some((i, (_, version))) = versions
        .iter()
        .enumerate()
        .find(|(_, (_, v))| v.raw.binding == binding)
    {
        return raw_range(call, session, &versions[..=i], version, offset, limit);
    }
    let mut seen_messages = BTreeSet::new();
    for assoc in versions.iter().flat_map(|(_, v)| &v.tail) {
        if !seen_messages.insert((assoc.turn, assoc.message)) {
            continue;
        }
        let (_, key) = assoc.keys(c);
        if let Some(m) = message(call, &key)
            && let Some(p) = m.payloads.iter().find(|p| p.binding == binding)
        {
            return read_chunk(call, &key, &p.hash, offset, offset, p.length, limit, p.kind);
        }
    }
    Err(absent())
}

fn locate(call: &Call<'_>, s: Id) -> Option<(RowKey, SessionBody)> {
    let suffix = s.to_stored();
    call.view
        .scan(&TABLE_SESSION, &[])
        .into_iter()
        .find_map(|(bytes, row)| {
            if !bytes.ends_with(&suffix) || !row.place.is_inside(&call.cx.place) {
                return None;
            }
            let body: SessionBody = row.read_in_form().ok()?;
            Some((RowKey::new(TABLE_SESSION, bytes), body))
        })
}

pub(super) fn read(call: &Call<'_>, args: ReadSessionArgs) -> Result<Answer, Refusal> {
    let (key, session) = locate(call, args.session).ok_or_else(absent)?;
    let source: ImportedSession = postcard::from_bytes(&session.kept).map_err(|_| absent())?;
    let c = session.conversation;
    let versions = history_versions(call, &key)?;
    if let Some(binding) = args.binding {
        let answer = range(
            call,
            &key,
            c,
            &versions,
            binding,
            args.offset.unwrap_or_default(),
        )?;
        return Ok(done(&SessionRead(answer), Batch::new()));
    }
    // A cursor pins the snapshot as well as the position: an append or
    // correction between calls cannot change the page being continued.
    let (version, start) = match args.after {
        None => (versions.len().checked_sub(1).ok_or_else(absent)?, 0usize),
        Some(after) => {
            let (revision, start) = after.split_once(':').ok_or_else(absent)?;
            (
                revision.parse().map_err(|_| absent())?,
                start.parse().map_err(|_| absent())?,
            )
        }
    };
    let (_, latest) = versions.get(version).ok_or_else(absent)?;
    let members = membership(&versions[..=version])?;
    let mut messages = Vec::new();
    let mut next = None;
    let mut turn_visible: BTreeMap<Id, bool> = BTreeMap::new();
    let limit = call
        .body
        .page_rows(call.cx, None, &keys::READ_ROOM_PAGE_MAX)?;
    for (i, a) in members.iter().enumerate().skip(start) {
        let (tk, mk) = a.keys(c);
        let visible = *turn_visible
            .entry(a.turn)
            .or_insert_with(|| call.view.get(&tk).is_some());
        if !visible {
            continue;
        }
        let Some(m) = message(call, &mk) else {
            continue;
        };
        let mut value = m.message;
        value["turn"] = json!(a.turn);
        value["message"] = json!(a.message);
        value["pins"] = json!(m.pins);
        messages.push(value);
        if messages.len() == limit {
            next = (i + 1 < members.len()).then(|| format!("{version}:{}", i + 1));
            break;
        }
    }
    let anchor = match (&source.parent, session.anchor) {
        (Some(parent), None) => anchor(call, c, parent)?,
        (_, a) => a.filter(|t| call.view.get(&turn_key(c, *t)).is_some()),
    };
    let mut linked = BTreeSet::new();
    let links: Vec<_> = versions[..=version]
        .iter()
        .flat_map(|(_, v)| &v.links)
        .filter(|l| linked.insert((l.room, l.turn)))
        .filter(|l| call.view.get(&turn_row_key(l.room, l.turn)).is_some())
        .collect();
    let versions: Vec<_> = versions
        .iter()
        .enumerate()
        .map(|(i, (_, v))| {
            json!({
                "binding": v.raw.binding,
                "length": v.raw.length,
                "kind": v.raw.kind,
                "after": format!("{i}:0"),
            })
        })
        .collect();
    let metadata: Value = serde_json::from_slice(&latest.metadata).map_err(|_| absent())?;
    let mut result = json!({"session":args.session,"conversation":c.0,"source":source.source,"nativeSession":source.native,
        "parent":source.parent,"anchor":anchor.map(|t|t.0),"messages":messages,"next":next,"metadata":metadata,
        "raw":descriptor(&latest.raw),"versions":versions,"links":links});
    if !latest.spans.is_empty()
        && (call.cx.actor.id == latest.ingester || call.cx.actor_is_owner(&call.core.owners()?))
    {
        result["spans"] = json!(latest.spans);
    }
    Ok(done(&SessionRead(result), Batch::new()))
}
