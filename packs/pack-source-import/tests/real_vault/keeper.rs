//! A keeper beside the import pack, writing the four conversation forms through the Gate.

use crate::fixtures::{attach, elsewhere, home, installed_with, run};
use crate::models::session_log;
use core_gate::core_body::part_a::memory::{READ_ROW, SeenRow};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::conversation::*;
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Batch, Draft, Expected, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, PlaceFrom, Undo, VerbDecl, Version,
};
use pack_source_import::forms::{Adapter, BatchNamed, Format, OkfAsked, OkfWritten, Undone};
use pack_source_import::{verbs, words};
use proofs_host::{Vault, done, refused};
use std::io::{Cursor, Read};

const INGEST: Name = Name::new("talk.session.ingest");
const ROWS: Name = Name::new("talk.rows");
const QUESTION: &str = "When is high water?";
const REPLY: &str = "High water at six.";

struct Keeper(Pin);

fn with_keeper() -> Vault {
    let mut d = Declaration::new(Name::new("talk"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_filled.push(PORT_CONVERSATION_KEEPER);
    d.effects.push(EffectDecl {
        name: ROWS,
        guarded: false,
    });
    d.verbs.push(VerbDecl {
        place: PlaceFrom::Input,
        ..VerbDecl::write(
            INGEST,
            Name::new("talk.form.ingest_session"),
            Name::new("talk.form.ingested"),
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[ROWS],
        )
    });
    let keeper = Keeper(d.pin());
    installed_with(d, keeper)
}

fn ids() -> (ConversationId, SessionId, TurnId, MessageId) {
    (
        ConversationId::of(&[b"harbour"]),
        SessionId::of(&[b"s-1"]),
        TurnId::of(&[b"question"]),
        MessageId::of(&[b"reply"]),
    )
}

impl CompiledBody for Keeper {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        _: &dyn View,
        _: &[u8],
        _: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        assert_eq!(name, &INGEST);
        let (conversation, session, turn, message) = ids();
        let at = cx.at;
        let level = level::PRIVATE;
        let thread = ConversationBody {
            person: cx.actor.id,
            at,
            level,
            within: None,
            kept: vec![],
        };
        let opened = SessionBody {
            conversation,
            at,
            anchor: None,
            seated: None,
            level,
            kept: b"keeper-only".to_vec(),
        };
        let first = TurnBody {
            conversation,
            session,
            author: cx.actor.id,
            at,
            follows: None,
            thread: None,
            text: QUESTION.into(),
            level,
            kept: vec![],
        };
        let later = MessageBody {
            conversation,
            turn,
            order: 0,
            text: REPLY.into(),
            level,
            kept: vec![],
        };
        let root = conversation_key(conversation);
        let start = session_key(conversation, session);
        let question = turn_key(conversation, turn);
        let reply = message_key(conversation, turn, message);
        let mut batch = Batch::new();
        for row in [
            Draft::in_form(root, TABLE_CONVERSATION, cx.place, &thread),
            Draft::in_form(start, TABLE_SESSION, cx.place, &opened),
            Draft::in_form(question, TABLE_TURN, cx.place, &first),
            Draft::in_form(reply, TABLE_MESSAGE, cx.place, &later),
        ] {
            let draft = row.unwrap();
            batch = batch.expect(draft.key.clone(), Expected::Absent).put(draft);
        }
        // TalkIngested on the wire: session, added, conversation, associations.
        let associations = Vec::<(String, Id, Id)>::new();
        let ingested = (session.0, 2u64, conversation.0, associations);
        Ok(Answer {
            batch,
            output: postcard::to_allocvec(&ingested).unwrap(),
            ..Answer::default()
        })
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![])
    }
}

#[test]
fn okf_write_exports_g50_sessions_turns_and_messages() {
    let mut vault = with_keeper();
    let frame = ActInput {
        place: Some(home()),
        ..ActInput::default()
    };
    done(vault.owner_frame(INGEST, frame, home()), &INGEST);
    let (conversation, session, turn, message) = ids();
    let written: OkfWritten = vault.owner(verbs::OKF_WRITE, &OkfAsked {}, home());
    assert_eq!(written.concepts, 3);
    let mut zip = zip::ZipArchive::new(Cursor::new(written.bundle)).unwrap();
    let mut read = |path: &str| {
        let mut text = String::new();
        zip.by_name(path)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    };
    let root = read("index.md");
    let mut concept = |kind: Name, id: Id| {
        let index = format!("{kind}/index.md");
        let path = format!("{kind}/{}.md", id.to_hex());
        assert!(root.contains(&format!("(/{index})")));
        assert!(read(&index).contains(&format!("(/{path})")));
        read(&path)
    };
    let opened = concept(TABLE_SESSION, session.0);
    assert!(opened.contains(&format!("- conversation: {}", conversation.0.to_hex())));
    assert!(!opened.contains("keeper-only"));
    let first = concept(TABLE_TURN, turn.0);
    assert!(first.contains(QUESTION));
    assert!(first.contains(&format!("(/memory.session/{}.md)", session.0.to_hex())));
    let later = concept(TABLE_MESSAGE, message.0);
    assert!(later.contains(REPLY));
    assert!(later.contains(&format!("(/memory.turn/{}.md)", turn.0.to_hex())));
    let there: OkfWritten = vault.owner(verbs::OKF_WRITE, &OkfAsked {}, elsewhere());
    assert_eq!(there.concepts, 0);
}

#[test]
fn batch_undo_archives_landed_keeper_sessions() {
    let mut vault = with_keeper();
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let log = session_log(&[("user", QUESTION, None), ("assistant", REPLY, None)]);
    let ran = run(&mut vault, source, log.as_bytes(), Some("s-1"));
    let (conversation, session, _, _) = ids();
    let key = session_key(conversation, session);
    let live = |v: &mut Vault| {
        v.owner::<_, Option<SeenRow>>(READ_ROW, &key, home())
            .is_some()
    };
    assert!(live(&mut vault));
    let batch = BatchNamed { batch: ran.batch };
    let undone: Undone = vault.owner(verbs::BATCH_UNDO, &batch, home());
    assert_eq!(undone.archived, 2, "the document and the keeper session");
    assert!(!live(&mut vault));
    let again = refused(vault.owner_answer(verbs::BATCH_UNDO, &batch, home()));
    assert_eq!(again.word, words::BATCH_UNDONE_BEFORE);
}

// ---- Full secret-span custody tests for `import.upload.put` + `import.run` --------------------

use crate::fixtures::{documents_of, turns};
use core_gate::call::words::VALUE_NEVER_HELD;
use core_gate::kinds::{
    TABLE_HELD, TABLE_SESSION_BINDING, TABLE_SESSION_SPAN, TABLE_SESSION_UPLOAD,
};
use core_pack_api::InnerCall;
use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::decls::grant::{EndChoice, GrantKind, Holder, Reach, powers as grant_powers};
use core_pack_api::rows::store::{BlobHash, ByteRange, RowKey};
use pack_source_import::forms::{Attach, Ran, Run, SourceStated, UploadPut, Uploaded};
use proofs_host::decode;
use serde::{Deserialize, Serialize};

const INGEST_KEEP: Name = Name::new("talk.session.ingest.keep");
const READ_SESSION: Name = Name::new("talk.read.session");
const PROBE_READ_SESSION: Name = Name::new("talk.probe.read_session");
const PURPOSE_TALK_IMPORT: Purpose = Purpose::new("talk.import");

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TalkParentWire {
    session: String,
    message_id: Option<String>,
    spawn_id: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct TalkRoomLinkWire {
    room: Id,
    turn: Id,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TalkSealedSpanWire {
    reference: Id,
    offset: u64,
    length: u64,
    fields: Vec<(String, u64, u64)>,
}

#[derive(Clone, Debug, Deserialize)]
struct TalkIngestWire {
    source: String,
    native_session: String,
    _root: Option<String>,
    _parent: Option<TalkParentWire>,
    _thread: Option<Id>,
    _links: Vec<TalkRoomLinkWire>,
    messages_json: Vec<u8>,
    raw: Vec<u8>,
    metadata_json: Vec<u8>,
    spans: Vec<TalkSealedSpanWire>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TalkAssociationWire {
    message_id: String,
    turn: Id,
    message: Id,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct TalkIngestedWire {
    session: Id,
    added: u64,
    conversation: Id,
    associations: Vec<TalkAssociationWire>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct ReadSessionArgsWire {
    session: Id,
    after: Option<String>,
    binding: Option<Id>,
    offset: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct StoredImportedMessageWire {
    message_json: Vec<u8>,
    pins: Vec<()>,
    payloads: Vec<()>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct KeptSessionMeta {
    raw_hash: BlobHash,
    raw_len: u64,
    raw_binding: Id,
    metadata_json: Vec<u8>,
    spans: Vec<TalkSealedSpanWire>,
    associations: Vec<TalkAssociationWire>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct KeepMessageRow {
    turn: Id,
    message: Id,
    text: String,
    kept: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct KeepPlanWire {
    conv: Id,
    sess: Id,
    raw: Vec<u8>,
    raw_binding: Id,
    metadata_json: Vec<u8>,
    spans: Vec<TalkSealedSpanWire>,
    associations: Vec<TalkAssociationWire>,
    messages: Vec<KeepMessageRow>,
}

fn keeper_raw_binding_id(sk: &RowKey, raw_hash: BlobHash, spans: &[TalkSealedSpanWire]) -> Id {
    let data = if spans.is_empty() {
        postcard::to_allocvec(&(sk, raw_hash)).expect("raw binding encodes")
    } else {
        postcard::to_allocvec(&(sk, raw_hash, spans)).expect("raw binding with spans encodes")
    };
    Id::of(PURPOSE_TALK_IMPORT, &[b"raw", &data])
}

fn keeper_session_ids(source: &str, native_session: &str) -> (ConversationId, SessionId) {
    (
        ConversationId::of(&[b"keeper-conv", source.as_bytes(), native_session.as_bytes()]),
        SessionId::of(&[b"keeper-sess", source.as_bytes(), native_session.as_bytes()]),
    )
}

struct SessionKeeper(Pin);

fn with_session_keeper() -> Vault {
    let mut d = Declaration::new(Name::new("talk"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.ports_filled.push(PORT_CONVERSATION_KEEPER);
    d.effects.push(EffectDecl {
        name: ROWS,
        guarded: false,
    });
    d.grant_asked.powers = [INGEST, READ_SESSION, grant_powers::READ]
        .into_iter()
        .collect();
    d.words.error_words = vec![
        Name::new("talk.bad_input"),
        Name::new("talk.no_such_session"),
        Name::new("talk.no_such_verb"),
    ];
    d.verbs.push(VerbDecl {
        place: PlaceFrom::Input,
        power: INGEST,
        ..VerbDecl::write(
            INGEST,
            Name::new("talk.form.ingest_session"),
            Name::new("talk.form.ingested"),
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[ROWS],
        )
    });
    d.verbs.push(VerbDecl {
        place: PlaceFrom::Input,
        power: INGEST,
        ..VerbDecl::write(
            INGEST_KEEP,
            Name::new("talk.form.keep_session"),
            Name::new("talk.form.nothing"),
            classes::REVERSIBLE_WORK,
            Undo::Unstated,
            &[ROWS],
        )
    });
    d.verbs.push(VerbDecl {
        power: READ_SESSION,
        ..VerbDecl::read(
            READ_SESSION,
            Name::new("talk.form.read_session_args"),
            Name::new("talk.form.session_read"),
        )
    });
    d.verbs.push(VerbDecl {
        power: READ_SESSION,
        ..VerbDecl::read(
            PROBE_READ_SESSION,
            Name::new("talk.form.read_session_args"),
            Name::new("talk.form.session_read"),
        )
    });
    let keeper = SessionKeeper(d.pin());
    installed_with(d, keeper)
}

impl CompiledBody for SessionKeeper {
    fn pin(&self) -> Pin {
        self.0.clone()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let frame: ActInput = postcard::from_bytes(input)
            .map_err(|_| Refusal::new(Name::new("talk.bad_input"), "unreadable frame"))?;
        if name == &INGEST {
            let ingest: TalkIngestWire = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(Name::new("talk.bad_input"), "unreadable ingest args"))?;
            let (conv, sess) = keeper_session_ids(&ingest.source, &ingest.native_session);
            let sk = session_key(conv, sess);
            let raw_hash = BlobHash::of(&ingest.raw);
            let raw_binding = keeper_raw_binding_id(&sk, raw_hash, &ingest.spans);
            let messages: Vec<serde_json::Value> = serde_json::from_slice(&ingest.messages_json)
                .map_err(|_| Refusal::new(Name::new("talk.bad_input"), "unreadable messages"))?;
            let mut associations = Vec::with_capacity(messages.len());
            let mut msg_rows = Vec::with_capacity(messages.len());
            for (i, msg) in messages.iter().enumerate() {
                let turn = TurnId::of(&[
                    b"keeper-turn",
                    sess.0.to_stored().as_slice(),
                    &(i as u64).to_be_bytes(),
                ]);
                let message = MessageId::of(&[
                    b"keeper-msg",
                    sess.0.to_stored().as_slice(),
                    &(i as u64).to_be_bytes(),
                ]);
                let msg_id = msg
                    .get("messageId")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("m")
                    .to_owned();
                let text = msg
                    .get("content")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let stored = StoredImportedMessageWire {
                    message_json: serde_json::to_vec(msg).unwrap(),
                    pins: Vec::new(),
                    payloads: Vec::new(),
                };
                associations.push(TalkAssociationWire {
                    message_id: msg_id,
                    turn: turn.0,
                    message: message.0,
                });
                msg_rows.push(KeepMessageRow {
                    turn: turn.0,
                    message: message.0,
                    text,
                    kept: postcard::to_allocvec(&stored).unwrap(),
                });
            }
            let plan = KeepPlanWire {
                conv: conv.0,
                sess: sess.0,
                raw: ingest.raw,
                raw_binding,
                metadata_json: ingest.metadata_json,
                spans: ingest.spans,
                associations: associations.clone(),
                messages: msg_rows,
            };
            let keep_input = ActInput {
                place: Some(cx.place),
                args: postcard::to_allocvec(&plan).unwrap(),
                ..ActInput::default()
            };
            match core.call_verb(&INGEST_KEEP, &keep_input.encode()) {
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
                InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
                InnerCall::Refused(r) => return Err(r),
            }
            let out = TalkIngestedWire {
                session: sess.0,
                added: associations.len() as u64,
                conversation: conv.0,
                associations,
            };
            return Ok(Answer {
                output: postcard::to_allocvec(&out).unwrap(),
                ..Answer::default()
            });
        }
        if name == &INGEST_KEEP {
            let plan: KeepPlanWire = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(Name::new("talk.bad_input"), "unreadable keep plan"))?;
            let conv = ConversationId(plan.conv);
            let sess = SessionId(plan.sess);
            let raw_hash = core.stage_blob(&plan.raw)?;
            let meta = KeptSessionMeta {
                raw_hash,
                raw_len: plan.raw.len() as u64,
                raw_binding: plan.raw_binding,
                metadata_json: plan.metadata_json,
                spans: plan.spans,
                associations: plan.associations,
            };
            let sk = session_key(conv, sess);
            let ck = conversation_key(conv);
            let conv_draft = Draft::in_form(
                ck.clone(),
                TABLE_CONVERSATION,
                cx.place,
                &ConversationBody {
                    person: cx.actor.id,
                    at: cx.at,
                    level: level::PUBLIC,
                    within: None,
                    kept: vec![],
                },
            )
            .unwrap();
            let sess_draft = Draft::in_form(
                sk.clone(),
                TABLE_SESSION,
                cx.place,
                &SessionBody {
                    conversation: conv,
                    at: cx.at,
                    anchor: None,
                    seated: None,
                    level: level::PUBLIC,
                    kept: postcard::to_allocvec(&meta).unwrap(),
                },
            )
            .unwrap();
            let mut batch = Batch::new()
                .expect(ck, Expected::Absent)
                .put(conv_draft)
                .expect(sk.clone(), Expected::Absent)
                .put(sess_draft)
                .use_blob(sk, raw_hash);
            for (order, m) in plan.messages.into_iter().enumerate() {
                let turn = TurnId(m.turn);
                let message = MessageId(m.message);
                let tk = turn_key(conv, turn);
                let mk = message_key(conv, turn, message);
                let turn_draft = Draft::in_form(
                    tk.clone(),
                    TABLE_TURN,
                    cx.place,
                    &TurnBody {
                        conversation: conv,
                        session: sess,
                        author: cx.actor.id,
                        at: cx.at,
                        follows: None,
                        thread: None,
                        text: m.text.clone(),
                        level: level::PUBLIC,
                        kept: vec![],
                    },
                )
                .unwrap();
                let msg_draft = Draft::in_form(
                    mk.clone(),
                    TABLE_MESSAGE,
                    cx.place,
                    &MessageBody {
                        conversation: conv,
                        turn,
                        order: order as u32,
                        text: m.text,
                        level: level::PUBLIC,
                        kept: m.kept,
                    },
                )
                .unwrap();
                batch = batch
                    .expect(tk, Expected::Absent)
                    .put(turn_draft)
                    .expect(mk, Expected::Absent)
                    .put(msg_draft);
            }
            return Ok(Answer {
                batch,
                output: postcard::to_allocvec(&()).unwrap(),
                ..Answer::default()
            });
        }
        if name == &READ_SESSION {
            let args: ReadSessionArgsWire = postcard::from_bytes(&frame.args)
                .map_err(|_| Refusal::new(Name::new("talk.bad_input"), "unreadable read args"))?;
            let found = view
                .scan(&TABLE_SESSION, &[])
                .into_iter()
                .find_map(|(bytes, row)| {
                    if !bytes.ends_with(&args.session.to_stored())
                        || !row.place.is_inside(&cx.place)
                    {
                        return None;
                    }
                    let body: SessionBody = row.read_in_form().ok()?;
                    Some((RowKey::new(TABLE_SESSION, bytes), body))
                });
            let Some((sk, session)) = found else {
                return Err(Refusal::new(
                    Name::new("talk.no_such_session"),
                    "no live session with that id",
                ));
            };
            let meta: KeptSessionMeta = postcard::from_bytes(&session.kept)
                .map_err(|_| Refusal::new(Name::new("talk.bad_input"), "unreadable meta"))?;
            let conv = session.conversation;
            if let Some(binding) = args.binding {
                if binding != meta.raw_binding {
                    return Err(Refusal::new(
                        Name::new("talk.no_such_session"),
                        "no binding with that id",
                    ));
                }
                let offset = args.offset.unwrap_or(0);
                let len = meta.raw_len.saturating_sub(offset);
                let bytes =
                    core.read_blob(view, &sk, &meta.raw_hash, ByteRange { from: offset, len })?;
                let doc = serde_json::json!({ "bytes": bytes, "next": serde_json::Value::Null });
                let encoded = postcard::to_allocvec(&serde_json::to_vec(&doc).unwrap()).unwrap();
                return Ok(Answer {
                    output: encoded,
                    ..Answer::default()
                });
            }
            let mut msgs = Vec::with_capacity(meta.associations.len());
            for assoc in &meta.associations {
                let mk = message_key(conv, TurnId(assoc.turn), MessageId(assoc.message));
                let Some(row) = view.get(&mk) else {
                    continue;
                };
                let body: MessageBody = row.read_in_form().unwrap();
                let stored: StoredImportedMessageWire = postcard::from_bytes(&body.kept).unwrap();
                let mut val: serde_json::Value =
                    serde_json::from_slice(&stored.message_json).unwrap();
                val["turn"] = serde_json::json!(assoc.turn);
                val["message"] = serde_json::json!(assoc.message);
                msgs.push(val);
            }
            let metadata: serde_json::Value = serde_json::from_slice(&meta.metadata_json).unwrap();
            let mut doc = serde_json::json!({
                "session": args.session,
                "conversation": conv.0,
                "messages": msgs,
                "metadata": metadata,
                "raw": { "binding": meta.raw_binding, "length": meta.raw_len },
            });
            if !meta.spans.is_empty() {
                doc["spans"] = serde_json::json!(meta.spans);
            }
            let encoded = postcard::to_allocvec(&serde_json::to_vec(&doc).unwrap()).unwrap();
            return Ok(Answer {
                output: encoded,
                ..Answer::default()
            });
        }
        if name == &PROBE_READ_SESSION {
            let nested = ActInput {
                args: frame.args,
                ..ActInput::default()
            };
            return match core.call_verb(&READ_SESSION, &nested.encode()) {
                InnerCall::Done(bytes) => Ok(Answer {
                    output: bytes,
                    ..Answer::default()
                }),
                InnerCall::Held(held) => Ok(Answer::waiting_on(held)),
                InnerCall::Refused(r) => Err(r),
                InnerCall::DoneNotAtHand(_) => Err(Refusal::new(
                    Name::new("talk.no_such_session"),
                    "nested read did not return bytes",
                )),
            };
        }
        Err(Refusal::new(
            Name::new("talk.no_such_verb"),
            format!("unexpected verb {name}"),
        ))
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(vec![])
    }
}

fn read_session_doc(
    vault: &mut Vault,
    signer: Option<&proofs_host::KeyHandle>,
    verb: Name,
    args: &ReadSessionArgsWire,
) -> serde_json::Value {
    let raw_bytes: Vec<u8> = match signer {
        Some(key) => decode(&done(vault.call_signed(key, verb.clone(), args, home()), &verb).0),
        None => vault.owner(verb, args, home()),
    };
    serde_json::from_slice(&raw_bytes).expect("session read JSON")
}

fn extract_raw_bytes(doc: &serde_json::Value) -> Vec<u8> {
    doc["bytes"]
        .as_array()
        .expect("raw bytes array")
        .iter()
        .map(|b| b.as_u64().expect("u8") as u8)
        .collect()
}

fn synth_api_secret(tag: char) -> String {
    format!("sk-proj-{}", tag.to_string().repeat(40))
}

fn synth_pem_secret(tag: &str) -> String {
    let dashes = "-".repeat(5);
    let label = ["RSA ", "PRIVATE ", "KEY"].concat();
    let body = format!("MIIEowIBAAKCAQEA{tag}").repeat(4);
    format!("{dashes}BEGIN {label}{dashes}\n{body}\n{dashes}END {label}{dashes}")
}

#[test]
fn import_run_seals_secret_spans_masks_non_ingester_and_reconstructs_for_owner() {
    let mut vault = with_session_keeper();
    vault.never_ask_for_reversible_work();

    let alice = vault.let_in("alice", Some(home()));
    let bob = vault.let_in("bob", Some(home()));
    let proposer = vault.let_in_agent("proposer", None);

    vault.give(
        Holder::person(alice.person),
        None,
        &[
            verbs::UPLOAD_PUT,
            verbs::SOURCE_ATTACH,
            verbs::RUN,
            verbs::READ,
            INGEST,
            READ_SESSION,
            grant_powers::READ,
        ],
        Reach::At(home()),
    );
    vault.give(
        Holder::person(bob.person),
        None,
        &[READ_SESSION, verbs::READ, grant_powers::READ],
        Reach::At(home()),
    );
    vault.give_of_kind(
        Holder::person(proposer.person),
        None,
        &[verbs::UPLOAD_PUT],
        Reach::At(home()),
        GrantKind::Proposal {
            end: EndChoice::Never,
        },
    );

    let api_secret = synth_api_secret('A');
    let pem_secret = synth_pem_secret("RUNCUSTODY01");
    let user_line = format!("Use key {api_secret} to inspect the harbour.");
    let reply_line = format!("Loaded cert:\n{pem_secret}\nDone.");
    let log = session_log(&[("user", &user_line, None), ("assistant", &reply_line, None)]);
    let raw_bytes = log.as_bytes().to_vec();

    // A secret-bearing `import.upload.put` that would hold must fail closed with VALUE_NEVER_HELD.
    let held_refusal = refused(vault.call_signed(
        &proposer.key,
        verbs::UPLOAD_PUT,
        &UploadPut {
            bytes: raw_bytes.clone(),
        },
        home(),
    ));
    assert_eq!(held_refusal.word, VALUE_NEVER_HELD);

    // Alice attaches a ClaudeCodeLog source, uploads the secret-bearing log, and runs `import.run`.
    let src: SourceStated = decode(
        &done(
            vault.call_signed(
                &alice.key,
                verbs::SOURCE_ATTACH,
                &Attach {
                    adapter: Adapter::Shipped(Format::ClaudeCodeLog),
                    standing: false,
                },
                home(),
            ),
            &verbs::SOURCE_ATTACH,
        )
        .0,
    );
    let up: Uploaded = decode(
        &done(
            vault.call_signed(
                &alice.key,
                verbs::UPLOAD_PUT,
                &UploadPut {
                    bytes: raw_bytes.clone(),
                },
                home(),
            ),
            &verbs::UPLOAD_PUT,
        )
        .0,
    );
    assert_eq!(up.len, raw_bytes.len() as u64);

    let ran: Ran = decode(
        &done(
            vault.call_signed(
                &alice.key,
                verbs::RUN,
                &Run {
                    source: src.source,
                    upload: Some(up.upload),
                    file_stem: Some("s-1".into()),
                    lose_unlanded: false,
                },
                home(),
            ),
            &verbs::RUN,
        )
        .0,
    );
    assert!(!ran.upload_kept);
    assert_eq!(ran.counts.landed, 1);

    // Verify Store hygiene, Gate custody tables, and persistence across vault reopen.
    let rows = vault.stored_rows();
    vault.reopen();
    assert!(
        !rows.iter().any(|(k, _)| k.table == TABLE_HELD),
        "no held row retained for secret-bearing upload"
    );
    assert!(
        !rows.iter().any(|(k, _)| k.table == TABLE_SESSION_UPLOAD),
        "staged upload spans row must be deleted once import.run consumes the upload"
    );
    assert!(
        rows.iter()
            .filter(|(k, _)| k.table == TABLE_SESSION_SPAN)
            .count()
            >= 2,
        "sealed spans must be committed to gate.session_span"
    );
    assert!(
        rows.iter().any(|(k, _)| k.table == TABLE_SESSION_BINDING),
        "span bindings must be committed to gate.session_binding"
    );
    let pem_marker = b"RUNCUSTODY01";
    for (k, r) in &rows {
        assert!(
            !r.body
                .windows(api_secret.len())
                .any(|w| w == api_secret.as_bytes()),
            "plaintext API secret leaked into stored row {:?}",
            k.table
        );
        assert!(
            !r.body.windows(pem_marker.len()).any(|w| w == pem_marker),
            "plaintext PEM secret leaked into stored row {:?}",
            k.table
        );
    }

    // The landed `import.document` turns must be `*`-masked and contain no clear secrets.
    let doc_id = documents_of(&mut vault, ran.batch)[0];
    let doc_turns = turns(&mut vault, doc_id).turns;
    assert_eq!(doc_turns.len(), 2);
    assert!(!doc_turns[0].text.contains(&api_secret));
    assert!(doc_turns[0].text.contains(&"*".repeat(api_secret.len())));
    assert!(!doc_turns[1].text.contains("RUNCUSTODY01"));

    let (_, sess) = keeper_session_ids("claude-code", "s-1");
    let page_req = ReadSessionArgsWire {
        session: sess.0,
        after: None,
        binding: None,
        offset: None,
    };

    // 1. Non-ingester place reader (Bob) receives usable `*`-masked messages, `*`-masked raw
    //    bytes at exact original offsets, and NO `spans` metadata.
    let bob_page = read_session_doc(&mut vault, Some(&bob.key), READ_SESSION, &page_req);
    assert!(
        bob_page.get("spans").is_none(),
        "non-ingester must not receive spans metadata"
    );
    let bob_msg0 = bob_page["messages"][0]["content"].as_str().unwrap();
    let bob_msg1 = bob_page["messages"][1]["content"].as_str().unwrap();
    assert!(!bob_msg0.contains(&api_secret));
    assert!(bob_msg0.contains(&"*".repeat(api_secret.len())));
    assert!(bob_msg0.contains("to inspect the harbour."));
    assert!(!bob_msg1.contains("RUNCUSTODY01"));
    assert!(bob_msg1.contains("Loaded cert:"));
    assert!(bob_msg1.contains("Done."));

    let raw_binding: Id = serde_json::from_value(bob_page["raw"]["binding"].clone()).unwrap();
    let raw_req = ReadSessionArgsWire {
        session: sess.0,
        after: None,
        binding: Some(raw_binding),
        offset: Some(0),
    };
    let bob_raw = extract_raw_bytes(&read_session_doc(
        &mut vault,
        Some(&bob.key),
        READ_SESSION,
        &raw_req,
    ));
    assert_eq!(
        bob_raw.len(),
        raw_bytes.len(),
        "offset-preserving raw length"
    );
    assert!(
        !bob_raw
            .windows(api_secret.len())
            .any(|w| w == api_secret.as_bytes())
    );
    assert!(!bob_raw.windows(pem_marker.len()).any(|w| w == pem_marker));
    assert!(bob_raw.windows(b"harbour".len()).any(|w| w == b"harbour"));

    // 2. Authenticated ingester (Alice) reconstructs exact original fields and raw bytes.
    let alice_page = read_session_doc(&mut vault, Some(&alice.key), READ_SESSION, &page_req);
    assert!(alice_page["spans"].as_array().is_some_and(|s| s.len() == 2));
    assert_eq!(
        alice_page["messages"][0]["content"].as_str().unwrap(),
        user_line
    );
    assert_eq!(
        alice_page["messages"][1]["content"].as_str().unwrap(),
        reply_line
    );
    let alice_raw = extract_raw_bytes(&read_session_doc(
        &mut vault,
        Some(&alice.key),
        READ_SESSION,
        &raw_req,
    ));
    assert_eq!(
        alice_raw, raw_bytes,
        "ingester must reconstruct exact raw JSONL"
    );

    // 3. Owner reconstructs exact original fields and raw bytes on direct Origin::Host reads.
    let owner_page = read_session_doc(&mut vault, None, READ_SESSION, &page_req);
    assert!(owner_page["spans"].as_array().is_some_and(|s| s.len() == 2));
    assert_eq!(
        owner_page["messages"][0]["content"].as_str().unwrap(),
        user_line
    );
    assert_eq!(
        owner_page["messages"][1]["content"].as_str().unwrap(),
        reply_line
    );
    let owner_raw = extract_raw_bytes(&read_session_doc(&mut vault, None, READ_SESSION, &raw_req));
    assert_eq!(
        owner_raw, raw_bytes,
        "Owner must reconstruct exact raw JSONL"
    );

    // 4. Nested consumer even when called by Owner stays `*`-masked and has no `spans`.
    let nested_page = read_session_doc(&mut vault, None, PROBE_READ_SESSION, &page_req);
    assert!(nested_page.get("spans").is_none());
    assert!(
        !nested_page["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains(&api_secret)
    );
    let nested_raw = extract_raw_bytes(&read_session_doc(
        &mut vault,
        None,
        PROBE_READ_SESSION,
        &raw_req,
    ));
    assert_eq!(
        nested_raw, bob_raw,
        "nested consumer must see masked raw bytes"
    );
}

#[test]
fn import_run_batch_undo_archives_keeper_session_with_sealed_spans() {
    let mut vault = with_session_keeper();
    vault.never_ask_for_reversible_work();

    let bob = vault.let_in("bob", Some(home()));
    vault.give(
        Holder::person(bob.person),
        None,
        &[READ_SESSION, grant_powers::READ],
        Reach::At(home()),
    );

    let secret = synth_api_secret('U');
    let user_line = format!("Rotate {secret} before docking.");
    let log = session_log(&[("user", &user_line, None), ("assistant", REPLY, None)]);
    let source = attach(&mut vault, Adapter::Shipped(Format::ClaudeCodeLog), false);
    let ran = run(&mut vault, source, log.as_bytes(), Some("s-1"));
    assert!(!ran.upload_kept);
    assert_eq!(ran.counts.landed, 1);

    let (conv, sess) = keeper_session_ids("claude-code", "s-1");
    let sk = session_key(conv, sess);
    let live = |v: &mut Vault| {
        v.owner::<_, Option<SeenRow>>(READ_ROW, &sk, home())
            .is_some()
    };
    assert!(
        live(&mut vault),
        "keeper session must be live after import.run"
    );

    // Verify sealed span custody is active before undo: Owner reconstructs, Bob is masked.
    let page_req = ReadSessionArgsWire {
        session: sess.0,
        after: None,
        binding: None,
        offset: None,
    };
    let owner_page = read_session_doc(&mut vault, None, READ_SESSION, &page_req);
    assert_eq!(
        owner_page["messages"][0]["content"].as_str().unwrap(),
        user_line
    );
    assert!(owner_page["spans"].as_array().is_some_and(|s| s.len() == 1));

    let bob_page = read_session_doc(&mut vault, Some(&bob.key), READ_SESSION, &page_req);
    assert!(bob_page.get("spans").is_none());
    assert!(
        !bob_page["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains(&secret)
    );

    // Undo the batch: must archive both the import.document and the keeper session.
    let batch = BatchNamed { batch: ran.batch };
    let undone: Undone = vault.owner(verbs::BATCH_UNDO, &batch, home());
    assert_eq!(
        undone.archived, 2,
        "batch undo must archive both the document and the keeper session with sealed spans"
    );
    assert!(
        !live(&mut vault),
        "keeper session must be archived after batch undo"
    );

    // Archived keeper session is no longer readable via `talk.read.session`.
    let read_after_undo = refused(vault.owner_answer(READ_SESSION, &page_req, home()));
    assert_eq!(read_after_undo.word, Name::new("talk.no_such_session"));

    let again = refused(vault.owner_answer(verbs::BATCH_UNDO, &batch, home()));
    assert_eq!(again.word, words::BATCH_UNDONE_BEFORE);

    // Confirm zero plaintext secret bytes remain anywhere in stored rows and spans table was used.
    let rows = vault.stored_rows();
    vault.reopen();
    assert!(rows.iter().any(|(k, _)| k.table == TABLE_SESSION_SPAN));
    assert!(!rows.iter().any(|(k, _)| k.table == TABLE_SESSION_UPLOAD));
    for (k, r) in &rows {
        assert!(
            !r.body.windows(secret.len()).any(|w| w == secret.as_bytes()),
            "plaintext secret leaked into stored row {:?}",
            k.table
        );
    }
}
