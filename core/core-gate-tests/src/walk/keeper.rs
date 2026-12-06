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
    ConversationBody, ConversationId, MessageBody, MessageId, PORT_CONVERSATION_KEEPER, SessionBody, SessionId, TABLE_MESSAGE, TABLE_TURN, TurnBody,
    TurnId, conversation_key, message_key, session_key,
};
use core_rows::memory::{NewRecord, Source, WriteContext, Writer, WriterClass};
use core_rows::scope::{Moment, Place, level};
use core_rows::store::{Batch, Draft, Expected, KindDecl, RowKey, Shape, View};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const TALKER: Name = Name::new("talker");
const BYSTANDER: Name = Name::new("bystander");

/// What every verb is handed.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Ask {
    /// The turn (or row) the verb writes.
    name: String,
    /// The turn it follows.
    follows: Option<String>,
    level: u8,
    text: String,
}

fn conversation() -> ConversationId {
    ConversationId::of(&[b"the one conversation"])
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
    d.verbs = ["begin", "say", "reply", "say_twice", "say_again", "say_astray", "message", "roster", "grant", "record", "forge_index", "summary", "reply_inner", "plan"].into_iter().map(write).collect();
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
        conversation: conversation(),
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
                let text = view.get(&turn_key(&ask.name)).and_then(|row| row.read_in_form::<TurnBody>().ok()).map(|turn| turn.text);
                return Ok(Answer { output: postcard::to_allocvec(&text).expect("text encodes"), ..Answer::default() });
            }
            // A conversation, its session and its first turn, in one batch.
            "begin" => {
                let c = ConversationBody { person: cx.actor.id, at, level: ask.level, kept: Vec::new() };
                let s = SessionBody { conversation: conversation(), at, anchor: None, seated: None, level: ask.level, kept: Vec::new() };
                let b = born(Batch::new(), conversation_key(conversation()), cx, &c);
                let b = born(b, session_key(conversation(), session()), cx, &s);
                born(b, turn_key(&ask.name), cx, &a_turn(cx, &ask))
            }
            "say" => born(Batch::new(), turn_key(&ask.name), cx, &a_turn(cx, &ask)),
            // A post planned the way a keeper plans one: a scan of the conversation's turns by its prefix through the act's
            // view, then the turn; the answer is the keys the scan was served.
            "plan" => {
                let served: Vec<RowKey> = view.scan(&TABLE_TURN, &conversation().0.to_stored()).into_iter().map(|(key, _)| RowKey::new(TABLE_TURN, key)).collect();
                let batch = born(Batch::new(), turn_key(&ask.name), cx, &a_turn(cx, &ask));
                return Ok(Answer { output: postcard::to_allocvec(&served).expect("keys encode"), batch, ..Answer::default() });
            }
            // A turn written after the turn it follows was read by an INNER call (Memory's read verb), never through the
            // act's own view: what the act was served comes back in its inner acts' sources.
            "reply_inner" => {
                let follows = turn_key(ask.follows.as_deref().ok_or_else(bad)?);
                let read = ActInput { args: postcard::to_allocvec(&follows).expect("a key encodes"), ..ActInput::default() }.encode();
                match core.call_verb(&Name::new("memory.read_row"), &read) {
                    core_pack_api::InnerCall::Done(_) => born(Batch::new(), turn_key(&ask.name), cx, &a_turn(cx, &ask)),
                    other => return Err(Refusal::new(Name::new("talker.inner_read"), format!("{other:?}"))),
                }
            }
            // A turn written after the turn it follows was read through the act's view.
            "reply" => {
                view.get(&turn_key(ask.follows.as_deref().ok_or_else(bad)?)).ok_or_else(bad)?;
                born(Batch::new(), turn_key(&ask.name), cx, &a_turn(cx, &ask))
            }
            // The turn's birth, and a second put at its key in the same batch.
            "say_twice" => {
                let other = TurnBody { text: format!("{}, twice", ask.text), ..a_turn(cx, &ask) };
                born(Batch::new(), turn_key(&ask.name), cx, &a_turn(cx, &ask)).put(Draft::in_form(turn_key(&ask.name), TABLE_TURN, cx.place, &other).expect("a form encodes"))
            }
            // A turn at a key that does not hang on its conversation's: an erase of the conversation would miss it.
            "say_astray" => born(Batch::new(), RowKey::by_id(TABLE_TURN, turn(&ask.name).0), cx, &a_turn(cx, &ask)),
            // The same turn put again over the one that stands: a rewrite.
            "say_again" => {
                let stands = view.get(&turn_key(&ask.name)).ok_or_else(bad)?;
                Batch::new().expect(turn_key(&ask.name), Expected::Version(stands.version())).put(Draft::in_form(turn_key(&ask.name), TABLE_TURN, cx.place, &a_turn(cx, &ask)).expect("a form encodes"))
            }
            "message" => {
                let m = MessageBody { conversation: conversation(), turn: turn(&ask.name), order: 0, text: ask.text.clone(), level: ask.level, kept: Vec::new() };
                born(Batch::new(), message_key(conversation(), turn(&ask.name), MessageId::of(&[ask.text.as_bytes()])), cx, &m)
            }
            // A row of the core's other notions, beside a turn of its own.
            "roster" => {
                let key = RowKey::by_id(core_scope::TABLE_ROOM, core_base::fingerprint::Id::of(core_base::fingerprint::Purpose::new("test.room"), &[b"a room"]));
                born(Batch::new(), turn_key(&ask.name), cx, &a_turn(cx, &ask)).expect(key.clone(), Expected::Absent).put(Draft::of(key, core_scope::KIND_ROOM_ROSTER, cx.place, &"a roster of nobody"))
            }
            "grant" => {
                let key = RowKey::new(core_grant::rows::TABLE_GRANT, b"a grant of its own".to_vec());
                born(Batch::new(), turn_key(&ask.name), cx, &a_turn(cx, &ask)).expect(key.clone(), Expected::Absent).put(Draft::of(key, core_grant::rows::KIND_GRANT, cx.place, &"a grant"))
            }
            // A record of Memory's own kind, nobody's to read, drafted by hand beside a turn: an invisible message.
            "record" => {
                let key = core_rows::memory::record_key(core_rows::memory::RecordId::of(&[b"an invisible message"]));
                let body = core_rows::memory::RecordBody { text: ask.text.clone(), fields: Default::default(), writer: writer(cx).writer, source: Source::UserStated, level: level::SEALED };
                born(Batch::new(), turn_key(&ask.name), cx, &a_turn(cx, &ask)).expect(key.clone(), Expected::Absent).put(Draft::of(key, core_memory::shapes::KIND_RECORD, cx.place, &body))
            }
            // A turn and a word-index entry that names it, well formed, drafted by hand.
            "forge_index" => {
                use core_memory::index as ix;
                let key = turn_key(&ask.name);
                let entry = ix::Posting { of: ix::IndexedRow { row: key.clone(), place: cx.place, written: at, level: ask.level, sources: Vec::new() }, frequency: [1, 0, 0, 0], length: [1, 0, 0, 0] };
                let posting = ix::posting_key(&ix::term_id("hello"), &ix::encode_row_key(&key));
                born(Batch::new(), key, cx, &a_turn(cx, &ask)).put(Draft::of(posting, ix::TABLE_POSTING, cx.place, &entry))
            }
            // A note of the pack's own, written from a turn (a fold's stub, a summary): its lineage names the turn.
            "summary" => {
                let new = NewRecord { place: cx.place, text: ask.text.clone(), fields: Default::default(), source: Source::UserStated, level: ask.level, written_from: vec![turn_key(&ask.name)], origin: format!("the summary of {}", ask.name).into_bytes() };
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
    Ask { name: name.into(), follows: follows.map(str::to_string), level: level::PRIVATE, text: text.into() }
}

fn stored_turn(gate: &crate::Gate, name: &str) -> Option<TurnBody> {
    gate.store.snapshot().get(&turn_key(name)).and_then(|row| row.read_in_form::<TurnBody>().ok())
}

/// The keeper writes a conversation, its session and its first turn in one batch, a second turn that follows the
/// first, and a fork: a third turn that follows the first too. Each turn stores its own text and the turn it
/// follows; nothing copies a prefix; the session is seated nowhere when written; a later message lands.
#[test]
fn g50_the_keeper_writes_a_conversation_a_session_two_turns_and_a_fork() {
    let f = Folders::new();
    let mut gate = vault(&f, &[BYSTANDER, TALKER]);
    done(ask(&mut gate, "talker.begin", &said("t1", None, "hello"), 4_000));
    done(ask(&mut gate, "talker.say", &said("t2", Some("t1"), "how are you"), 4_100));
    done(ask(&mut gate, "talker.say", &said("t3", Some("t1"), "another way on"), 4_200));
    done(ask(&mut gate, "talker.message", &said("t2", None, "and a second part"), 4_300));
    let snapshot = gate.store.snapshot();
    let session: SessionBody = snapshot.get(&session_key(conversation(), session())).and_then(|row| row.read_in_form().ok()).expect("the session stands");
    assert_eq!((session.conversation, session.seated), (conversation(), None), "a session of the conversation, seated nowhere");
    assert!(snapshot.get(&conversation_key(conversation())).is_some(), "the conversation stands");
    let [t1, t2, t3] = ["t1", "t2", "t3"].map(|t| stored_turn(&gate, t).expect("the turn stands"));
    assert_eq!((t1.follows, t1.text.as_str()), (None, "hello"));
    assert_eq!((t2.follows, t2.text.as_str()), (Some(turn("t1")), "how are you"), "the second turn holds its own text alone");
    assert_eq!((t3.follows, t3.text.as_str()), (Some(turn("t1")), "another way on"), "the fork follows the same turn");
    assert_eq!(snapshot.scan(&TABLE_MESSAGE, &[]).len(), 1, "the later message stands");
}

/// No other pack writes a turn: the bystander's put of one is refused by name, a rewrite of a standing turn by the
/// keeper itself is refused (a turn is born once), and with no keeper installed a put answers that none fills the
/// port.
#[test]
fn g50_a_second_packs_turn_and_a_rewrite_are_refused_and_without_a_keeper_nothing_writes() {
    let f = Folders::new();
    let mut gate = vault(&f, &[BYSTANDER, TALKER]);
    done(ask(&mut gate, "talker.begin", &said("t1", None, "hello"), 4_000));
    let (refusal, _) = refused(ask(&mut gate, "bystander.say", &said("t2", Some("t1"), "a word not mine"), 4_100));
    assert_eq!(refusal.word, core_gate::commit::words::NOT_THE_KEEPER, "{refusal}");
    let (refusal, _) = refused(ask(&mut gate, "bystander.begin", &said("b1", None, "a conversation of my own"), 4_150));
    assert_eq!(refusal.word, core_gate::commit::words::NOT_THE_KEEPER, "{refusal}");
    let (refusal, _) = refused(ask(&mut gate, "talker.say_again", &said("t1", None, "hello, rewritten"), 4_200));
    assert_eq!(refusal.word, core_gate::commit::words::KEPT_ROW_BORN_ONCE, "{refusal}");
    let (refusal, _) = refused(ask(&mut gate, "talker.say_astray", &said("t9", Some("t1"), "a turn its conversation's erase would miss"), 4_250));
    assert_eq!(refusal.word, core_memory::words::WRONG_SHAPE, "{refusal}");
    assert_eq!(stored_turn(&gate, "t1").map(|t| t.text), Some("hello".into()), "the turn reads as it was born");
    assert!(stored_turn(&gate, "t2").is_none());

    let g = Folders::new();
    let mut alone = vault(&g, &[BYSTANDER]);
    let (refusal, _) = refused(ask(&mut alone, "bystander.say", &said("t1", None, "nobody keeps this"), 4_000));
    assert_eq!(refusal.word, core_gate::commit::words::NO_KEEPER, "{refusal}");
}

/// The keeper writes nothing else of the core's: beside a turn of its own, a room's roster, a Grant, a record of
/// Memory's own kind nobody is shown, and a well-formed word-index entry naming its turn are each refused, and the
/// turn does not land either; the same turn alone then lands, so the refusal was the forgery's.
#[test]
fn g50_the_keepers_roster_grant_hidden_record_and_forged_index_row_are_refused() {
    let f = Folders::new();
    let mut gate = vault(&f, &[BYSTANDER, TALKER]);
    done(ask(&mut gate, "talker.begin", &said("t0", None, "the conversation and its session"), 3_900));
    for (n, verb) in ["talker.roster", "talker.grant", "talker.record", "talker.forge_index"].into_iter().enumerate() {
        let ms = 4_000 + n as u64 * 10;
        let (refusal, _) = refused(ask(&mut gate, verb, &said(verb, None, "beside a forgery"), ms));
        assert_eq!(refusal.word, crate::words::NOT_YOUR_TABLE, "{verb}: {refusal}");
        assert!(stored_turn(&gate, verb).is_none(), "{verb}: nothing of the batch landed");
        done(ask(&mut gate, "talker.say", &said(verb, None, "beside a forgery"), ms + 5));
    }
    let snapshot = gate.store.snapshot();
    let forged = core_memory::index::encode_row_key(&turn_key("talker.forge_index"));
    assert!(snapshot.scan(&core_scope::TABLE_ROOM, &[]).is_empty(), "no roster landed");
    assert!(snapshot.scan(&core_memory::index::TABLE_POSTING, &[]).iter().all(|(key, _)| !key.ends_with(&forged)), "no index entry names the turn");
}

/// The keeper switched off: its rows stay and another pack's body still reads them through the Gate as written, its
/// verbs write nothing, and no other pack writes in its place.
#[test]
fn g50_the_keeper_switched_off_keeps_its_rows_readable_and_nothing_writes() {
    let f = Folders::new();
    let mut gate = vault(&f, &[BYSTANDER, TALKER]);
    done(ask(&mut gate, "talker.begin", &said("t1", None, "hello"), 4_000));
    let me = owner(&gate);
    done(call(&mut gate, me, "off", "pack.switch_off", &TALKER, vault_place(), at(4_100)));
    tick_quiet(&mut gate, 4_200, 8);
    assert!(ask(&mut gate, "talker.say", &said("t2", Some("t1"), "after the switch"), 4_300).is_refused(), "the keeper switched off writes nothing");
    let (refusal, _) = refused(ask(&mut gate, "bystander.say", &said("t3", Some("t1"), "in its place"), 4_400));
    assert_eq!(refusal.word, core_gate::commit::words::NOT_THE_KEEPER, "the keeper switched off still holds the port: {refusal}");
    let mut second = declaration(Name::new("zeta"));
    second.ports_filled = vec![PORT_CONVERSATION_KEEPER];
    let (refusal, _) = refused(call_raw(&mut gate, me, "a second filler while the keeper is off", "pack.install", second.encode(), vault_place(), at(4_450)));
    assert_eq!(refusal.word, core_pack::words::KEEPER_PORT_FILLED_TWICE, "{refusal}");
    let read: Option<String> = done_as(ask(&mut gate, "bystander.read", &said("t1", None, ""), 4_500));
    assert_eq!(read.as_deref(), Some("hello"), "the turn stays and reads");
    assert!(stored_turn(&gate, "t2").is_none() && stored_turn(&gate, "t3").is_none());
}

/// A turn is a lineage source at the band its keeper stamped: another pack's note written from a turn names the turn
/// among its sources, seen at the turn's band (a fold's stub, an epoch, a summary or a claim carry their turns so).
/// Before this run Memory refused a turn as a source: it was no content table.
#[test]
fn g50_a_note_written_from_a_turn_names_it_as_a_source_at_its_band() {
    let f = Folders::new();
    let mut gate = vault(&f, &[BYSTANDER, TALKER]);
    done(ask(&mut gate, "talker.begin", &Ask { level: level::RESTRICTED, ..said("t1", None, "the harbour plans") }, 4_000));
    done(ask(&mut gate, "bystander.summary", &Ask { level: level::RESTRICTED, ..said("t1", None, "a summary of the plans") }, 4_100));
    let snapshot = gate.store.snapshot();
    let note = snapshot.scan(&core_rows::memory::TABLE_RECORD, &[]).into_iter().map(|(key, _)| RowKey::new(core_rows::memory::TABLE_RECORD, key)).find(|key| snapshot.get(key).is_some_and(|row| row.kind == note_kind(&BYSTANDER).name)).expect("the note stands");
    let lineage = core_memory::lineage_of(&snapshot, &note).expect("the note has a lineage");
    let marks: Vec<_> = lineage.sources.iter().filter(|(source, _)| *source == &turn_key("t1")).map(|(_, mark)| mark.clone()).collect();
    assert!(matches!(marks.as_slice(), [core_memory::lineage::SourceMark::Seen { level: band, .. }] if *band == level::RESTRICTED), "{marks:?}");
}

/// The erase stays the core's and reaches turns: the Owner's erase of a turn takes it and the note written from it
/// (by lineage), and its key stays closed: the keeper cannot give birth to the erased turn again.
#[test]
fn g50_an_erased_turn_takes_what_was_written_from_it_and_is_never_born_again() {
    let f = Folders::new();
    let mut gate = vault(&f, &[BYSTANDER, TALKER]);
    done(ask(&mut gate, "talker.begin", &said("t1", None, "the harbour plans"), 4_000));
    done(ask(&mut gate, "bystander.summary", &said("t1", None, "a summary of the plans"), 4_100));
    let me = owner(&gate);
    let (held_id, _) = held(call(&mut gate, me, "erase t1", "memory.erase", &turn_key("t1"), home(), at(4_200)));
    confirm_own(&mut gate, me, "his own confirm", &held_id, at(4_300));
    tick_quiet(&mut gate, 4_400, 8);
    let snapshot = gate.store.snapshot();
    assert!(snapshot.get(&turn_key("t1")).is_none(), "the erase took the turn");
    let notes = snapshot.scan(&core_rows::memory::TABLE_RECORD, &[]);
    assert!(notes.iter().all(|(_, row)| row.kind != note_kind(&BYSTANDER).name), "the note written from the turn went with it");
    let (refusal, _) = refused(ask(&mut gate, "talker.say", &said("t1", None, "the harbour plans, again"), 4_500));
    assert!([core_memory::words::ROW_ERASED, core_memory::words::NOT_SHOWN].contains(&refusal.word), "the erased key is never born again: {refusal}");
    assert!(stored_turn(&gate, "t1").is_none());
}

/// The erase of a conversation takes its session, its turns and their later messages: their keys hang on its key,
/// and the core's erase follows them (`KindDecl::erased_with`, by key prefix).
#[test]
fn g50_an_erased_conversation_takes_its_session_turns_and_messages() {
    let f = Folders::new();
    let mut gate = vault(&f, &[BYSTANDER, TALKER]);
    done(ask(&mut gate, "talker.begin", &said("t1", None, "hello"), 4_000));
    done(ask(&mut gate, "talker.say", &said("t2", Some("t1"), "how are you"), 4_100));
    done(ask(&mut gate, "talker.message", &said("t2", None, "and a second part"), 4_200));
    let me = owner(&gate);
    let (held_id, _) = held(call(&mut gate, me, "erase the conversation", "memory.erase", &conversation_key(conversation()), home(), at(4_300)));
    confirm_own(&mut gate, me, "his own confirm", &held_id, at(4_400));
    tick_quiet(&mut gate, 4_500, 8);
    let snapshot = gate.store.snapshot();
    for table in core_rows::conversation::KEPT_TABLES {
        assert!(snapshot.scan(&table, &[]).is_empty(), "the erase left a row of {table}");
    }
}

/// A private thread's turn is read by its roster and the Owner, by no one else (the high of the second reading of
/// c-keeper-1): the keeper writes a turn at the thread's place; a person who holds the read power over the whole vault
/// and is not in the thread is given nothing, through a pack's body (the act's view) and through Memory's own read
/// verb; the Owner reads it by both. A turn at home, no roster's place, is given to that holder by place and band.
#[test]
fn g50_a_private_threads_turn_is_given_to_no_holder_of_vault_wide_read_outside_it() {
    use core_base::fingerprint::{Id, Purpose};
    use core_rows::scope::Axis;
    let f = Folders::new();
    let mut gate = vault(&f, &[BYSTANDER, TALKER]);
    let me = owner(&gate);
    let room_place = Place { relationship: Axis::One(Id::of(Purpose::new("test.keeper"), &[b"a room"])), ..home() };
    let thread_place = Place { relationship: Axis::One(Id::of(Purpose::new("test.keeper"), &[b"a private word"])), ..home() };
    let room: Id = done_as(call(&mut gate, me, "make a room", "scope.make_room", &(), room_place, at(3_500)));
    let _thread: Id = done_as(call(&mut gate, me, "start a thread", "scope.start_thread", &room, thread_place, at(3_510)));
    done(call(&mut gate, me, "the turn in the thread", "talker.begin", &said("t1", None, "the private word"), thread_place, at(4_000)));
    done(call(&mut gate, me, "the turn at home", "talker.say", &said("t2", None, "a word at home"), home(), at(4_010)));

    use crate::core_body::part_b::people::{InviteArgs, Invited};
    let invite = InviteArgs { kind: core_people::PersonKind::Human, label: "Reader".into(), lasts: 86_400_000, by_link: true, asks_account: false };
    let handed: crate::call::HandedValue = postcard::from_bytes(&done(call(&mut gate, me, "invite", "people.invite", &invite, vault_place(), at(4_100))).0).expect("the handed value");
    let secret: [u8; 32] = handed.value.as_slice().try_into().expect("a link's secret is 32 bytes");
    let invited: Invited = postcard::from_bytes(&handed.answer).expect("the invitation");
    let mut device = core_secret::Keystore::in_memory();
    let key = device.generate();
    done(crate::call::invitee::accept_on_own_proof(&mut gate, &device, &key, invited.invitation, secret, "the reader accepts", vault_place(), at(4_110)).expect("the accept is prepared"));
    let give = core_grant::fold::Give {
        holder: core_decls::grant::Holder::person(invited.person),
        role: None,
        powers: [powers::READ, powers::WORK, Name::new("bystander.read"), Name::new("memory.read_row")].into_iter().collect(),
        reach: core_grant::Reach::Vault,
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(&mut gate, me, "read over the whole vault", "grant.give", &give, vault_place(), at(4_120)));

    let by_body = |gate: &mut crate::Gate, who: Option<(&core_secret::Keystore, &core_secret::KeyHandle)>, name: &str, place: Place, ms: u64| -> Option<String> {
        let a = said(name, None, "");
        match who {
            None => done_as(call(gate, me, &format!("read {name} at {ms}"), "bystander.read", &a, place, at(ms))),
            Some((keys, key)) => done_as(call_signed(gate, keys, key, &format!("read {name} at {ms}"), "bystander.read", &a, place, at(ms))),
        }
    };
    assert_eq!(by_body(&mut gate, None, "t1", thread_place, 4_200).as_deref(), Some("the private word"), "the Owner reads the thread's turn");
    assert_eq!(by_body(&mut gate, Some((&device, &key)), "t1", thread_place, 4_210), None, "a holder of vault-wide read outside the thread is given nothing");
    assert_eq!(by_body(&mut gate, Some((&device, &key)), "t2", home(), 4_220).as_deref(), Some("a word at home"), "a turn at no roster's place is given by place and band");
    let by_memory: Option<crate::core_body::part_a::memory::SeenRow> = done_as(call_signed(&mut gate, &device, &key, "memory's read", "memory.read_row", &turn_key("t1"), thread_place, at(4_230)));
    assert!(by_memory.is_none(), "Memory's own read verb gives the holder nothing either");
    let by_memory: Option<crate::core_body::part_a::memory::SeenRow> = done_as(call(&mut gate, me, "the owner's memory read", "memory.read_row", &turn_key("t1"), thread_place, at(4_240)));
    assert!(by_memory.is_some(), "the Owner reads it by Memory's verb");
}

/// The one-filler rule holds where a pack COMES INTO FORCE (the high of the Opus reading of c-keeper-1): two packs that
/// both fill the keeper port are installed as held candidates (neither in force, so each install passes); the first
/// verdict brings `zeta` into force as the keeper; the second filler's verdict and a lift of its hold are each refused
/// by word, so the port never changes hands by name order (`alpha` sorts first) and `alpha` stays a candidate.
#[test]
fn g50_a_second_filler_held_as_a_candidate_is_refused_as_it_comes_into_force() {
    use crate::core_body::part_a::pack::{CatalogueAnswer, RECORD_VERDICT, VerdictArgs};
    let f = Folders::new();
    let mut gate = vault(&f, &[BYSTANDER]);
    let me = owner(&gate);
    let hold = core_decls::setting::SlotValue { key: core_decls::pack::keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS, place: core_setting::SettingPlace::Vault, value: core_decls::setting::Value::Bool(true) };
    done(call(&mut gate, me, "hold code until tested", "setting.set", &hold, vault_place(), at(3_900)));
    let filler = |name: Name| {
        let mut d = declaration(name);
        d.ports_filled = vec![PORT_CONVERSATION_KEEPER];
        d
    };
    let (zeta, alpha) = (Name::new("zeta"), Name::new("alpha"));
    for (n, pack) in [&zeta, &alpha].into_iter().enumerate() {
        let installed: CatalogueAnswer = done_as(call_raw(&mut gate, me, &format!("install {pack}"), "pack.install", filler(pack.clone()).encode(), vault_place(), at(4_000 + n as u64)));
        assert_eq!(installed.row.map(|r| r.state), Some(core_pack::PackState::Candidate), "{pack} waits as a candidate");
    }
    let verdict = |pack: &Name| VerdictArgs { pack: pack.clone(), hash: filler(pack.clone()).content_hash(), passed: true };
    done(call(&mut gate, me, "zeta's verdict", RECORD_VERDICT.as_str(), &verdict(&zeta), vault_place(), at(4_100)));
    tick_quiet(&mut gate, 4_150, 8);
    assert_eq!(gate.tables.keeper_of(&PORT_CONVERSATION_KEEPER).map(|pin| pin.name.clone()), Some(zeta.clone()), "zeta keeps the port");
    let (refusal, _) = refused(call(&mut gate, me, "alpha's verdict", RECORD_VERDICT.as_str(), &verdict(&alpha), vault_place(), at(4_200)));
    assert_eq!(refusal.word, core_pack::words::KEEPER_PORT_FILLED_TWICE, "{refusal}");
    let (refusal, _) = refused(call(&mut gate, me, "alpha's hold lifted", "pack.lift_hold", &alpha, vault_place(), at(4_210)));
    assert_eq!(refusal.word, core_pack::words::KEEPER_PORT_FILLED_TWICE, "{refusal}");
    tick_quiet(&mut gate, 4_300, 8);
    assert_eq!(gate.tables.keeper_of(&PORT_CONVERSATION_KEEPER).map(|pin| pin.name.clone()), Some(zeta), "the port is still zeta's");
    let state = core_pack::read_catalogue(&gate.store.snapshot()).0.into_iter().find(|row| row.name() == &alpha).map(|row| row.state);
    assert_eq!(state, Some(core_pack::PackState::Candidate), "alpha waits, never in force");
}

/// The med of the Opus reading of c-keeper-1: an INSTALLED keeper in force keeps the port at the next open when a new
/// build compiles in another pack that fills it: the compiled filler is left out whole, with a line the Owner is shown
/// (`Gate::open_report`), and the port is not chosen by the build's order.
#[test]
fn g50_a_compiled_filler_does_not_take_the_port_from_the_installed_keeper_at_the_open() {
    let f = Folders::new();
    let zeta = Name::new("zeta");
    {
        let mut gate = vault(&f, &[BYSTANDER]);
        let me = owner(&gate);
        let mut keeper = declaration(zeta.clone());
        keeper.ports_filled = vec![PORT_CONVERSATION_KEEPER];
        done(call_raw(&mut gate, me, "install zeta", "pack.install", keeper.encode(), vault_place(), at(4_000)));
        tick_quiet(&mut gate, 4_050, 8);
        assert_eq!(gate.tables.keeper_of(&PORT_CONVERSATION_KEEPER).map(|pin| pin.name.clone()), Some(zeta.clone()), "the installed zeta keeps the port");
    }
    let gate = opened(open_with(&f, crate::open::Start::OwnersKey, at(5_000), |a| {
        a.compiled = [BYSTANDER, TALKER].map(declaration).to_vec();
        a.bodies = [BYSTANDER, TALKER].map(|p| Arc::new(TalkBody(p)) as Arc<dyn CompiledBody + Send + Sync>).to_vec();
    }));
    assert_eq!(gate.tables.keeper_of(&PORT_CONVERSATION_KEEPER).map(|pin| pin.name.clone()), Some(zeta), "the keeper recorded in the catalogue keeps the port");
    let report = gate.open_report().expect("the open report");
    let told: Vec<_> = report.left_out.iter().filter(|(pin, _)| pin.name == TALKER).map(|(_, refusal)| refusal.word.clone()).collect();
    assert_eq!(told, vec![core_pack::words::KEEPER_PORT_FILLED_TWICE], "the compiled filler is left out with its line");
}

/// A turn is never stamped lower than what the act that wrote it read (the med of the second reading of c-keeper-1):
/// the keeper reads a turn at RESTRICTED through its act's view and writes the next turn at PRIVATE: refused by word;
/// the same reply stamped RESTRICTED lands. A batch that puts one turn twice is refused as a rewrite, and a turn that
/// follows a turn its conversation does not hold, or sits in a session of no conversation, is refused by its shape.
#[test]
fn g50_a_turn_below_what_its_act_read_or_named_astray_is_refused() {
    let f = Folders::new();
    let mut gate = vault(&f, &[BYSTANDER, TALKER]);
    done(ask(&mut gate, "talker.begin", &Ask { level: level::RESTRICTED, ..said("t1", None, "the harbour plans") }, 4_000));
    let (refusal, _) = refused(ask(&mut gate, "talker.reply", &said("t2", Some("t1"), "a lower answer"), 4_100));
    assert_eq!(refusal.word, core_gate::commit::words::KEPT_ROW_BELOW_ITS_READING, "{refusal}");
    assert!(stored_turn(&gate, "t2").is_none());
    done(ask(&mut gate, "talker.reply", &Ask { level: level::RESTRICTED, ..said("t2", Some("t1"), "an answer at its band") }, 4_110));
    let (refusal, _) = refused(ask(&mut gate, "talker.say_twice", &said("t3", Some("t1"), "one turn"), 4_200));
    assert_eq!(refusal.word, core_gate::commit::words::KEPT_ROW_BORN_ONCE, "{refusal}");
    let (refusal, _) = refused(ask(&mut gate, "talker.say", &said("t4", Some("a turn nobody wrote"), "astray"), 4_300));
    assert_eq!(refusal.word, core_memory::words::WRONG_SHAPE, "{refusal}");
    let g = Folders::new();
    let mut fresh = vault(&g, &[BYSTANDER, TALKER]);
    let (refusal, _) = refused(ask(&mut fresh, "talker.say", &said("t1", None, "in a session of no conversation"), 4_000));
    assert_eq!(refusal.word, core_memory::words::WRONG_SHAPE, "{refusal}");
}

/// The room around a private thread, both made by the Owner's act: their places, the thread's inside home.
fn room_and_thread(gate: &mut crate::Gate) -> (Place, Place) {
    use core_base::fingerprint::{Id, Purpose};
    use core_rows::scope::Axis;
    let me = owner(gate);
    let room_place = Place { relationship: Axis::One(Id::of(Purpose::new("test.keeper"), &[b"a room"])), ..home() };
    let thread_place = Place { relationship: Axis::One(Id::of(Purpose::new("test.keeper"), &[b"a private word"])), ..home() };
    let room: core_base::fingerprint::Id = done_as(call(gate, me, "make a room", "scope.make_room", &(), room_place, at(3_500)));
    let _thread: core_base::fingerprint::Id = done_as(call(gate, me, "start a thread", "scope.start_thread", &room, thread_place, at(3_510)));
    (room_place, thread_place)
}

/// A person invited and given the read power over the whole vault, in no room and no thread: their device and key.
fn reader_outside(gate: &mut crate::Gate, ms: u64) -> (core_secret::Keystore, core_secret::KeyHandle) {
    use crate::core_body::part_b::people::{InviteArgs, Invited};
    let me = owner(gate);
    let invite = InviteArgs { kind: core_people::PersonKind::Human, label: "Reader".into(), lasts: 86_400_000, by_link: true, asks_account: false };
    let handed: crate::call::HandedValue = postcard::from_bytes(&done(call(gate, me, "invite", "people.invite", &invite, vault_place(), at(ms))).0).expect("the handed value");
    let secret: [u8; 32] = handed.value.as_slice().try_into().expect("a link's secret is 32 bytes");
    let invited: Invited = postcard::from_bytes(&handed.answer).expect("the invitation");
    let mut device = core_secret::Keystore::in_memory();
    let key = device.generate();
    done(crate::call::invitee::accept_on_own_proof(gate, &device, &key, invited.invitation, secret, "the reader accepts", vault_place(), at(ms + 10)).expect("the accept is prepared"));
    let give = core_grant::fold::Give {
        holder: core_decls::grant::Holder::person(invited.person),
        role: None,
        powers: [powers::READ, powers::WORK, Name::new("bystander.read"), Name::new("memory.read_row"), Name::new("memory.search")].into_iter().collect(),
        reach: core_grant::Reach::Vault,
        kind: core_grant::GrantKind::Ordinary,
        line_maxima: Default::default(),
        widens: None,
    };
    done(call(gate, me, "read over the whole vault", "grant.give", &give, vault_place(), at(ms + 20)));
    (device, key)
}

/// The bystander's note whose text is `text`.
fn note_of(gate: &crate::Gate, text: &str) -> RowKey {
    use core_memory::Body as _;
    let snapshot = gate.store.snapshot();
    let found = snapshot.scan(&core_rows::memory::TABLE_RECORD, &[]).into_iter().find(|(_, row)| {
        row.kind == note_kind(&BYSTANDER).name && row.body::<core_rows::memory::RecordBody>().is_some_and(|body| body.text == text)
    });
    found.map(|(key, _)| RowKey::new(core_rows::memory::TABLE_RECORD, key)).expect("the note stands")
}

/// The high of both readings of c-keeper-2: a row WRITTEN FROM a private thread's turn (a summary, a stub, a claim) is
/// given to no one the thread's roster does not admit. The Owner writes at home a note from the thread's turn and one
/// from a turn at home; a holder of vault-wide read outside the thread is given the second and not the first, by
/// Memory's read verb and by a search for a word of both: no hit names the first, and a search cut at one gives one
/// hit, as if the first were never written. The Owner is given both.
#[test]
fn g50_a_note_written_from_a_private_threads_turn_is_given_to_no_one_outside_its_roster() {
    use crate::core_body::part_a::memory::{SearchHit, SearchQuery, SeenRow};
    let f = Folders::new();
    let mut gate = vault(&f, &[BYSTANDER, TALKER]);
    let me = owner(&gate);
    let (_, thread_place) = room_and_thread(&mut gate);
    done(call(&mut gate, me, "the turn in the thread", "talker.begin", &said("t1", None, "the private word"), thread_place, at(4_000)));
    done(call(&mut gate, me, "the turn at home", "talker.say", &said("t2", None, "a word at home"), home(), at(4_010)));
    done(call(&mut gate, me, "a note of the thread's turn", "bystander.summary", &said("t1", None, "harbourword harbourword harbourword from the thread"), home(), at(4_020)));
    done(call(&mut gate, me, "a note of the turn at home", "bystander.summary", &said("t2", None, "harbourword from home"), home(), at(4_030)));
    tick_quiet(&mut gate, 4_040, 8);
    let (device, key) = reader_outside(&mut gate, 4_100);
    let (from_thread, from_home) = (note_of(&gate, "harbourword harbourword harbourword from the thread"), note_of(&gate, "harbourword from home"));

    let read = |gate: &mut crate::Gate, by_owner: bool, row: &RowKey, ms: u64| -> bool {
        let seen: Option<SeenRow> = if by_owner {
            done_as(call(gate, me, &format!("read at {ms}"), "memory.read_row", row, home(), at(ms)))
        } else {
            done_as(call_signed(gate, &device, &key, &format!("read at {ms}"), "memory.read_row", row, home(), at(ms)))
        };
        seen.is_some()
    };
    assert!(!read(&mut gate, false, &from_thread, 4_200), "the note of the thread's turn is given to no holder of vault-wide read outside it");
    assert!(read(&mut gate, false, &from_home, 4_210), "the note of a turn at home is given by place and band");
    assert!(read(&mut gate, true, &from_thread, 4_220) && read(&mut gate, true, &from_home, 4_230), "the Owner reads both");

    let search = |gate: &mut crate::Gate, by_owner: bool, limit: u32, ms: u64| -> Vec<RowKey> {
        let q = SearchQuery { words: Some("harbourword".into()), vector: None, tables: vec![core_rows::memory::TABLE_RECORD], limit };
        let hits: Vec<SearchHit> = if by_owner {
            done_as(call(gate, me, &format!("search at {ms}"), "memory.search", &q, home(), at(ms)))
        } else {
            done_as(call_signed(gate, &device, &key, &format!("search at {ms}"), "memory.search", &q, home(), at(ms)))
        };
        hits.into_iter().map(|hit| hit.key).collect()
    };
    assert_eq!(search(&mut gate, true, 0, 4_300).len(), 2, "both notes are indexed: the Owner finds both");
    assert_eq!(search(&mut gate, false, 0, 4_310), vec![from_home.clone()], "no hit names the note of the thread's turn");
    assert_eq!(search(&mut gate, false, 1, 4_320), vec![from_home], "a search cut at one gives one hit: the count is as if the note were never written");
}

/// The high of the outside reading of c-keeper-2: the band floor takes what the act was served THROUGH AN INNER CALL
/// too. The keeper reads a RESTRICTED turn by Memory's read verb, called from its body, never through its own view,
/// and writes the next turn at PRIVATE: refused by word; the same turn stamped RESTRICTED lands.
#[test]
fn g50_a_turn_below_what_an_inner_call_read_is_refused() {
    let f = Folders::new();
    let mut gate = vault(&f, &[BYSTANDER, TALKER]);
    done(ask(&mut gate, "talker.begin", &Ask { level: level::RESTRICTED, ..said("t1", None, "the harbour plans") }, 4_000));
    let (refusal, _) = refused(ask(&mut gate, "talker.reply_inner", &said("t2", Some("t1"), "a lower answer"), 4_100));
    assert_eq!(refusal.word, core_gate::commit::words::KEPT_ROW_BELOW_ITS_READING, "{refusal}");
    assert!(stored_turn(&gate, "t2").is_none());
    done(ask(&mut gate, "talker.reply_inner", &Ask { level: level::RESTRICTED, ..said("t2", Some("t1"), "an answer at its band") }, 4_110));
    assert!(stored_turn(&gate, "t2").is_some());
}

/// The med of the Opus reading of c-keeper-2: the PLACE is held as the band is. The keeper reads a private thread's
/// turn and writes the next turn at home, outside the thread's place: refused by word, so the room's members and
/// every holder of read at home are not given the thread's words; the same turn at the thread's place lands.
#[test]
fn g50_a_turn_of_a_threads_words_written_outside_the_thread_is_refused() {
    let f = Folders::new();
    let mut gate = vault(&f, &[BYSTANDER, TALKER]);
    let me = owner(&gate);
    let (room_place, thread_place) = room_and_thread(&mut gate);
    done(call(&mut gate, me, "the turn in the thread", "talker.begin", &said("t1", None, "the private word"), thread_place, at(4_000)));
    for (n, place) in [home(), room_place].into_iter().enumerate() {
        let (refusal, _) = refused(call(&mut gate, me, &format!("a reply outside {n}"), "talker.reply", &said("t2", Some("t1"), "the private word, again"), place, at(4_100 + n as u64)));
        assert_eq!(refusal.word, core_gate::commit::words::KEPT_ROW_OUTSIDE_ITS_READING, "{refusal}");
    }
    assert!(stored_turn(&gate, "t2").is_none());
    done(call(&mut gate, me, "the reply in the thread", "talker.reply", &said("t2", Some("t1"), "the private word, again"), thread_place, at(4_200)));
}

/// The high of both readings of c-keeper-2: two keepers through two machines. Machine A installs `zeta`, machine B,
/// apart, installs `alpha` (a vault of its own here: the catalogue and version rows are what the merge brings
/// together). In both arrival orders the open gives the port to the filler that came into force FIRST by the stamp of
/// its version row, never by name (`alpha` sorts first) and never by a later write of its catalogue row (a switch off
/// and on), and leaves the later one out whole with the line the Owner is shown.
#[test]
fn g50_two_keepers_installed_apart_leave_the_port_with_the_first_by_stamp_in_both_orders() {
    use core_rows::store::{Change, Row};
    // A machine's rows of one pack's install: its catalogue row and the row of each version that came into force. The
    // first filler is switched off and on again after the later one's install: its catalogue row's stamp is then the
    // later of the two, and the port still stays with it.
    let installed = |pack: &str, ms: u64, switched_later: bool| -> Vec<(RowKey, Row)> {
        let f = Folders::new();
        let mut gate = vault(&f, &[BYSTANDER]);
        let me = owner(&gate);
        let name = Name::parse(pack).expect("a pack name");
        let mut filler = declaration(name.clone());
        filler.ports_filled = vec![PORT_CONVERSATION_KEEPER];
        done(call_raw(&mut gate, me, &format!("install {pack}"), "pack.install", filler.encode(), vault_place(), at(ms)));
        if switched_later {
            done(call(&mut gate, me, "off", "pack.switch_off", &name, vault_place(), at(12_000)));
            done(call(&mut gate, me, "on", "pack.switch_on", &name, vault_place(), at(12_100)));
        }
        let snapshot = gate.store.snapshot();
        let ours = |table: &Name| snapshot.scan(table, b"").into_iter().map(|(key, row)| (RowKey::new(table.clone(), key), row)).collect::<Vec<_>>().into_iter();
        let catalogue = ours(&core_pack::TABLE_CATALOGUE).filter(|(_, row)| core_pack::catalogue::read_body(&row.body).is_some_and(|c| c.name().as_str() == pack));
        let versions = ours(&core_pack::TABLE_VERSION_HASH).filter(|(key, _)| key.key.starts_with(format!("{pack}@").as_bytes()));
        let rows: Vec<_> = catalogue.chain(versions).collect();
        assert!(rows.len() >= 2 && (!switched_later || rows[0].1.stamp.when.0 >= 12_000), "{pack}: its catalogue row and its version row, the catalogue row written again: {rows:?}");
        rows
    };
    for (first, later) in [("zeta", "alpha"), ("alpha", "zeta")] {
        let rows = [installed(first, 4_000, true), installed(later, 9_000, false)];
        for order in [[0, 1], [1, 0]] {
            let (store, mut handle) = core_store::Store::open_in_memory();
            for (key, row) in order.into_iter().flat_map(|at| rows[at].iter()) {
                let batch = Batch::new().put(Draft::new(key.clone(), row.kind.clone(), row.place, row.body.clone()));
                handle.apply(Change::from_batch(batch, &row.stamp)).expect("the row lands");
            }
            let opened = crate::tables::open_tables_from(&crate::tables::core_decl().expect("the core's declaration"), &[declaration(BYSTANDER)], &store.snapshot()).expect("the tables open");
            let keeper = opened.tables.keeper_of(&PORT_CONVERSATION_KEEPER).map(|pin| pin.name.to_string());
            assert_eq!(keeper.as_deref(), Some(first), "{first} came into force first and keeps the port ({order:?})");
            let told: Vec<_> = opened.left_out.iter().filter(|(pin, _)| pin.name.as_str() == later).map(|(_, refusal)| refusal.word.clone()).collect();
            assert_eq!(told, vec![core_pack::words::KEEPER_PORT_FILLED_TWICE], "{later} is left out with its line ({order:?})");
        }
    }
}

/// TODAY'S LIMIT (a low of both readings of c-keeper-2; NEED in LEAD.md): the keeper's put is judged by its pack's NAME
/// (`check_kept_put`), not by the pin `Tables::keeper_of` holds. That stands only because the call door runs a pack's
/// body at its pin in force alone: an upgrade of the keeper installed beside it waits as a candidate and leaves the
/// port's pin where it was. When the put is judged by the pin, this test is turned into that promise.
#[test]
fn todays_limit_an_upgrade_of_the_keeper_waits_beside_it_and_the_ports_pin_stays() {
    use crate::core_body::part_a::pack::CatalogueAnswer;
    let f = Folders::new();
    let mut gate = vault(&f, &[BYSTANDER]);
    let me = owner(&gate);
    let zeta = Name::new("zeta");
    let mut keeper = declaration(zeta.clone());
    keeper.ports_filled = vec![PORT_CONVERSATION_KEEPER];
    done(call_raw(&mut gate, me, "install zeta", "pack.install", keeper.encode(), vault_place(), at(4_000)));
    tick_quiet(&mut gate, 4_050, 8);
    let in_force = gate.tables.keeper_of(&PORT_CONVERSATION_KEEPER).cloned().expect("zeta keeps the port");
    let hold = core_decls::setting::SlotValue { key: core_decls::pack::keys::HOLD_CODE_UNTIL_ITS_TESTS_PASS, place: core_setting::SettingPlace::Vault, value: core_decls::setting::Value::Bool(true) };
    done(call(&mut gate, me, "hold code until tested", "setting.set", &hold, vault_place(), at(4_100)));
    let mut upgrade = keeper.clone();
    upgrade.version = Version::new(1, 1, 0);
    let answer: CatalogueAnswer = done_as(call_raw(&mut gate, me, "upgrade zeta", "pack.upgrade", upgrade.encode(), vault_place(), at(4_200)));
    assert_eq!(answer.row.and_then(|row| row.upgrade).map(|candidate| candidate.pin), Some(upgrade.pin()), "the upgrade waits beside the pin in force");
    tick_quiet(&mut gate, 4_300, 8);
    assert_eq!(gate.tables.keeper_of(&PORT_CONVERSATION_KEEPER), Some(&in_force), "the port's pin is still the one in force");
}

/// TALK-N8 (piece 4b of the lead's answer): a pack's scan of the four kept kinds serves only rows whose place HOLDS the
/// act's place, so a member of a private thread can post on the room's trunk. Scope keeps a thread's place apart from
/// its room's (`scope.thread_place_in_room`). A post on the trunk is served the trunk's turn and none of the thread's,
/// and lands at the room's place; a post in the thread is served the thread's turn alone and lands there; a turn of the
/// thread read by its KEY (the one wider read) and then a post on the trunk is refused by the place floor's word.
#[test]
fn g50_a_scan_of_kept_rows_serves_only_rows_whose_place_holds_the_acts() {
    let f = Folders::new();
    let mut gate = vault(&f, &[BYSTANDER, TALKER]);
    let me = owner(&gate);
    let (room_place, thread_place) = room_and_thread(&mut gate);
    done(call(&mut gate, me, "the trunk's first turn", "talker.begin", &said("t1", None, "on the trunk"), room_place, at(4_000)));
    done(call(&mut gate, me, "a turn in the thread", "talker.say", &said("t2", Some("t1"), "in the thread"), thread_place, at(4_010)));

    let on_trunk: Vec<RowKey> = done_as(call(&mut gate, me, "a post on the trunk", "talker.plan", &said("t3", Some("t1"), "a trunk post"), room_place, at(4_100)));
    assert_eq!(on_trunk, vec![turn_key("t1")], "the trunk's post is served no turn of the thread");
    assert!(stored_turn(&gate, "t3").is_some(), "the trunk's post lands at the room's place");
    let in_thread: Vec<RowKey> = done_as(call(&mut gate, me, "a post in the thread", "talker.plan", &said("t4", Some("t2"), "a thread post"), thread_place, at(4_200)));
    assert_eq!(in_thread, vec![turn_key("t2")], "the thread's post is served the thread's turn alone");
    assert!(stored_turn(&gate, "t4").is_some(), "the thread's post lands at the thread's place");
    let (refusal, _) = refused(call(&mut gate, me, "the thread's words on the trunk", "talker.reply", &said("t5", Some("t2"), "the thread's words"), room_place, at(4_300)));
    assert_eq!(refusal.word, core_gate::commit::words::KEPT_ROW_OUTSIDE_ITS_READING, "{refusal}");
}
