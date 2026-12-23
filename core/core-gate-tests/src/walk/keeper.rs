//! Need G50 (J2's second slice, the keeper) through the entries of a rooted vault: the core declares the four kinds of
//! a conversation in Memory's band (`core_rows::conversation`) and admits ONE pack, the one that fills the keeper port
//! `memory.conversation_keeper`, as their writer. The pack `talker` fills the port; the pack `bystander` does not.
//! Both carry the same body: each verb tries one put, and the commit says which lands. Nothing here writes a row by
//! hand but the forgeries the commit must refuse.

use super::bench::*;
use core_base::register::{Name, Refusal};
use core_decls::grant::powers;
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version};
use core_rows::conversation::{
    ConversationBody, ConversationId, MessageBody, MessageId, PORT_CONVERSATION_KEEPER, SessionBody, SessionId, TABLE_TURN, TurnBody,
    TurnId, Within, conversation_key, message_key, session_key,
};
use core_rows::memory::{NewRecord, Source, WriteContext, Writer, WriterClass};
use core_rows::scope::{Moment, level};
use core_rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const TALKER: Name = Name::new("talker");

/// What every verb is handed.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Ask {
    /// The turn (or row) the verb writes.
    name: String,
    /// The turn it follows.
    follows: Option<String>,
    level: u8,
    text: String,
    /// The room or thread the conversation is held in (`None`: the Owner's own at home); each names a conversation
    /// of its own ([`conversation_in`]).
    within: Option<Within>,
}

fn conversation() -> ConversationId {
    conversation_in(None)
}

/// The conversation held in `within`: the one conversation at home, or one of each room's or thread's.
fn conversation_in(within: Option<Within>) -> ConversationId {
    match within {
        None => ConversationId::of(&[b"the one conversation"]),
        Some(Within::Room(id) | Within::Thread(id)) => ConversationId::of(&[b"the conversation of", &id.to_stored()]),
    }
}

/// The key of the turn `name` of the conversation held in `within`.
fn key_in(within: Option<Within>, name: &str) -> RowKey {
    core_rows::conversation::turn_key(conversation_in(within), turn(name))
}

fn session() -> SessionId {
    SessionId::of(&[b"the first session"])
}

fn turn(name: &str) -> TurnId {
    TurnId::of(&[name.as_bytes()])
}

fn turn_key(name: &str) -> RowKey {
    core_rows::conversation::turn_key(conversation(), turn(name))
}

/// A pack's note, a record whose words enter the shared word index (a search finds it).
fn note_kind(pack: &Name) -> KindDecl {
    let mut kind = KindDecl::new(Name::parse(&format!("{pack}.note")).expect("a kind name"), core_rows::memory::TABLE_RECORD, Shape::Record);
    kind.indexed.words = true;
    kind
}

fn declaration(pack: Name) -> Declaration {
    let mut d = Declaration::new(pack.clone(), Version::new(1, 0, 0));
    d.body = BodyForm::Compiled;
    let of = |item: &str| Name::parse(&format!("{pack}.{item}")).expect("a name of a test pack");
    d.kinds = vec![note_kind(&pack)];
    if pack == TALKER {
        d.ports_filled = vec![PORT_CONVERSATION_KEEPER];
    }
    let (form, keep) = (of("form"), of("keep"));
    d.effects = vec![EffectDecl { name: keep.clone(), guarded: false }];
    let write = |item: &str| VerbDecl::write(of(item), form.clone(), form.clone(), core_checkin::classes::REVERSIBLE_WORK, Undo::ByVerb { verb: of(item) }, std::slice::from_ref(&keep));
    d.verbs = ["begin", "say", "reply", "say_twice", "say_again", "say_astray", "message", "roster", "grant", "record", "forge_index", "summary", "reply_inner", "plan", "copy"].into_iter().map(write).collect();
    d.verbs.push(VerbDecl::read(of("read"), form.clone(), form));
    d.grant_asked.powers.insert(powers::READ);
    d.grant_asked.powers.insert(powers::WORK);
    d
}

fn writer(cx: &ActContext) -> WriteContext {
    WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at }
}

/// A put of `body` at `key` of the kind named as its table, as the row's birth.
fn born<T: Serialize>(batch: Batch, key: RowKey, cx: &ActContext, body: &T) -> Batch {
    let kind = key.table.clone();
    batch.expect(key.clone(), Expected::Absent).put(Draft::in_form(key, kind, cx.place, body).expect("a form encodes"))
}

fn a_turn(cx: &ActContext, ask: &Ask) -> TurnBody {
    TurnBody {
        conversation: conversation_in(ask.within),
        session: session(),
        author: cx.actor.id,
        at: Moment(cx.at.0),
        follows: ask.follows.as_deref().map(turn),
        thread: None,
        text: ask.text.clone(),
        level: ask.level,
        kept: Vec::new(),
    }
}

struct TalkBody(Name);

impl CompiledBody for TalkBody {
    fn pin(&self) -> Pin {
        declaration(self.0.clone()).pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("talker.bad_input"), "no ask");
        let frame: ActInput = postcard::from_bytes(input).map_err(|_| bad())?;
        let ask: Ask = postcard::from_bytes(&frame.args).map_err(|_| bad())?;
        let at = Moment(cx.at.0);
        let batch = match name.as_str().rsplit('.').next().unwrap_or_default() {
            // A turn's text as the act's view gives it to this pack's body (`None`: not given).
            "read" => {
                let text = view.get(&key_in(ask.within, &ask.name)).and_then(|row| row.read_in_form::<TurnBody>().ok()).map(|turn| turn.text);
                return Ok(Answer { output: postcard::to_allocvec(&text).expect("text encodes"), ..Answer::default() });
            }
            // A conversation, its session and its first turn, in one batch.
            "begin" => {
                let c = ConversationBody { person: cx.actor.id, at, level: ask.level, within: ask.within, kept: Vec::new() };
                let s = SessionBody { conversation: conversation_in(ask.within), at, anchor: None, seated: None, level: ask.level, kept: Vec::new() };
                let b = born(Batch::new(), conversation_key(conversation_in(ask.within)), cx, &c);
                let b = born(b, session_key(conversation_in(ask.within), session()), cx, &s);
                born(b, key_in(ask.within, &ask.name), cx, &a_turn(cx, &ask))
            }
            "say" => born(Batch::new(), key_in(ask.within, &ask.name), cx, &a_turn(cx, &ask)),
            // A post planned the way a keeper plans one: a scan of the conversation's turns by its prefix through the act's
            // view, then the turn; the answer is the keys the scan was served.
            "plan" => {
                let served: Vec<RowKey> = view.scan(&TABLE_TURN, &conversation_in(ask.within).0.to_stored()).into_iter().map(|(key, _)| RowKey::new(TABLE_TURN, key)).collect();
                let batch = born(Batch::new(), key_in(ask.within, &ask.name), cx, &a_turn(cx, &ask));
                return Ok(Answer { output: postcard::to_allocvec(&served).expect("keys encode"), batch, ..Answer::default() });
            }
            // A turn written after the turn it follows was read by an INNER call (Memory's read verb), never through the
            // act's own view: what the act was served comes back in its inner acts' sources.
            "reply_inner" => {
                let follows = key_in(ask.within, ask.follows.as_deref().ok_or_else(bad)?);
                let read = ActInput { args: postcard::to_allocvec(&follows).expect("a key encodes"), ..ActInput::default() }.encode();
                match core.call_verb(&Name::new("memory.read_row"), &read) {
                    core_pack_api::InnerCall::Done(_) => born(Batch::new(), key_in(ask.within, &ask.name), cx, &a_turn(cx, &ask)),
                    other => return Err(Refusal::new(Name::new("talker.inner_read"), format!("{other:?}"))),
                }
            }
            // A turn written after the turn it follows was read through the act's view.
            "reply" => {
                view.get(&key_in(ask.within, ask.follows.as_deref().ok_or_else(bad)?)).ok_or_else(bad)?;
                born(Batch::new(), key_in(ask.within, &ask.name), cx, &a_turn(cx, &ask))
            }
            // The turn's birth, and a second put at its key in the same batch.
            "say_twice" => {
                let other = TurnBody { text: format!("{}, twice", ask.text), ..a_turn(cx, &ask) };
                born(Batch::new(), key_in(ask.within, &ask.name), cx, &a_turn(cx, &ask)).put(Draft::in_form(key_in(ask.within, &ask.name), TABLE_TURN, cx.place, &other).expect("a form encodes"))
            }
            // A turn at a key that does not hang on its conversation's: an erase of the conversation would miss it.
            "say_astray" => born(Batch::new(), RowKey::by_id(TABLE_TURN, turn(&ask.name).0), cx, &a_turn(cx, &ask)),
            // The same turn put again over the one that stands: a rewrite.
            "say_again" => {
                let stands = view.get(&key_in(ask.within, &ask.name)).ok_or_else(bad)?;
                Batch::new().expect(key_in(ask.within, &ask.name), Expected::Version(stands.version())).put(Draft::in_form(key_in(ask.within, &ask.name), TABLE_TURN, cx.place, &a_turn(cx, &ask)).expect("a form encodes"))
            }
            "message" => {
                let m = MessageBody { conversation: conversation_in(ask.within), turn: turn(&ask.name), order: 0, text: ask.text.clone(), level: ask.level, kept: Vec::new() };
                born(Batch::new(), message_key(conversation_in(ask.within), turn(&ask.name), MessageId::of(&[ask.text.as_bytes()])), cx, &m)
            }
            // A row of the core's other notions, beside a turn of its own.
            "roster" => {
                let key = RowKey::by_id(core_scope::TABLE_ROOM, core_base::fingerprint::Id::of(core_base::fingerprint::Purpose::new("test.room"), &[b"a room"]));
                born(Batch::new(), key_in(ask.within, &ask.name), cx, &a_turn(cx, &ask)).expect(key.clone(), Expected::Absent).put(Draft::of(key, core_scope::KIND_ROOM_ROSTER, cx.place, &"a roster of nobody"))
            }
            "grant" => {
                let key = RowKey::new(core_grant::rows::TABLE_GRANT, b"a grant of its own".to_vec());
                born(Batch::new(), key_in(ask.within, &ask.name), cx, &a_turn(cx, &ask)).expect(key.clone(), Expected::Absent).put(Draft::of(key, core_grant::rows::KIND_GRANT, cx.place, &"a grant"))
            }
            // A record of Memory's own kind, nobody's to read, drafted by hand beside a turn: an invisible message.
            "record" => {
                let key = core_rows::memory::record_key(core_rows::memory::RecordId::of(&[b"an invisible message"]));
                let body = core_rows::memory::RecordBody {
                    text: ask.text.clone(),
                    fields: Default::default(),
                    writer: writer(cx).writer,
                    source: Source::UserStated,
                    level: level::SEALED,
                    occurred: None,
                };
                born(Batch::new(), key_in(ask.within, &ask.name), cx, &a_turn(cx, &ask)).expect(key.clone(), Expected::Absent).put(Draft::of(key, core_memory::shapes::KIND_RECORD, cx.place, &body))
            }
            // A turn and a word-index entry that names it, well formed, drafted by hand.
            "forge_index" => {
                use core_memory::index as ix;
                let key = key_in(ask.within, &ask.name);
                let entry = ix::Posting { of: ix::IndexedRow { row: key.clone(), place: cx.place, written: at, level: ask.level, sources: Vec::new() }, frequency: [1, 0, 0, 0], length: [1, 0, 0, 0] };
                let posting = ix::posting_key(&ix::term_id("hello"), &ix::encode_row_key(&key));
                born(Batch::new(), key, cx, &a_turn(cx, &ask)).put(Draft::of(posting, ix::TABLE_POSTING, cx.place, &entry))
            }
            // A note of the pack's own, written from a turn (a fold's stub, a summary): its lineage names the turn.
            "summary" => {
                let new = NewRecord {
                    place: cx.place,
                    text: ask.text.clone(),
                    fields: Default::default(),
                    source: Source::UserStated,
                    level: ask.level,
                    written_from: vec![key_in(ask.within, &ask.name)],
                    origin: format!("the summary of {}", ask.name).into_bytes(),
                    occurred: None,
                };
                core.memory().put_record(view, &note_kind(&self.0), &writer(cx), new)?.1
            }
            // A note of the pack's own carrying a turn's words that does NOT name the turn (`written_from` is the body's
            // own list): the served floor's case (`todays_limit_served_floor_run_5_...`).
            "copy" => {
                let text = view.get(&key_in(ask.within, &ask.name)).and_then(|row| row.read_in_form::<TurnBody>().ok()).map(|turn| turn.text).ok_or_else(bad)?;
                let new = NewRecord {
                    place: cx.place,
                    text,
                    fields: Default::default(),
                    source: Source::UserStated,
                    level: ask.level,
                    written_from: Vec::new(),
                    origin: format!("a copy of {}", ask.name).into_bytes(),
                    occurred: None,
                };
                core.memory().put_record(view, &note_kind(&self.0), &writer(cx), new)?.1
            }
            _ => return Err(bad()),
        };
        Ok(Answer { batch, ..Answer::default() })
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// The Owner's vault with `talker` and `bystander` compiled in and installed (or `bystander` alone).
fn vault(f: &Folders, packs: &[Name]) -> crate::Gate {
    let mut gate = opened(open_with(f, crate::open::Start::OwnersKey, at(1_000), |a| {
        a.compiled = packs.iter().map(|p| declaration(p.clone())).collect();
        a.bodies = packs.iter().map(|p| Arc::new(TalkBody(p.clone())) as Arc<dyn CompiledBody + Send + Sync>).collect();
    }));
    let me = owner(&gate);
    for (n, pack) in packs.iter().enumerate() {
        done(call_raw(&mut gate, me, &format!("install {pack}"), "pack.install", declaration(pack.clone()).encode(), vault_place(), at(3_300 + n as u64)));
    }
    tick_quiet(&mut gate, 3_400, 8);
    gate
}

fn ask(gate: &mut crate::Gate, verb: &str, a: &Ask, ms: u64) -> crate::types::CallAnswer {
    let me = owner(gate);
    call(gate, me, &format!("{verb} at {ms}"), verb, a, home(), at(ms))
}

fn said(name: &str, follows: Option<&str>, text: &str) -> Ask {
    Ask { name: name.into(), follows: follows.map(str::to_string), level: level::PRIVATE, text: text.into(), within: None }
}
