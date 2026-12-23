//! The test packs in the place of `talk` and `notes`, and the OUTSIDE writer behind the real `model-routing`
//! (landed; a dev-dependency). Each answers in the form the summary pack calls: `talk.read.thread` and a turn as a
//! Record of Memory's (talk's brief, section 2); `notes.note` as an Entity with a text document (notes' brief,
//! section 2); the writer as a filler of the hub's port `model.slot`, as the hub's own tests' fillers are.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes;
use core_pack_api::rows::memory::{EntityId, Filter, NewEntity, NewRecord, RecordId, Source, TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass, record_key};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{DocumentForm, Indexed, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, RolePreset, Undo, VerbDecl, Version};
use core_pack_api::decls::grant::roles;
use serde::{Deserialize, Serialize};
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const TURN: Name = Name::new("talk.turn");
pub const TURN_POST: Name = Name::new("talk.turn.post");
pub const READ_THREAD: Name = Name::new("talk.read.thread");
pub const READ_SPAN: Name = Name::new("talk.read.span");
pub const NOTE: Name = Name::new("notes.note");
pub const NOTE_PUT: Name = Name::new("notes.create");
const FORM: Name = Name::new("test.form");

#[derive(Serialize, Deserialize)]
pub struct TurnPosted {
    pub session: Id,
    pub text: String,
    pub summary_reply: bool,
    /// The turn's band (`core_pack_api::rows::scope::level`).
    pub level: u8,
}

#[derive(Serialize, Deserialize)]
pub struct ThreadAsked {
    pub session: Id,
}

/// A branch: the conversation (here a session) and the head turn it ends at.
#[derive(Serialize, Deserialize)]
pub struct BranchAsked {
    pub conversation: Id,
    pub head: Id,
}

#[derive(Serialize, Deserialize)]
pub struct Thread {
    pub turns: Vec<RowKey>,
}

#[derive(Serialize, Deserialize)]
pub struct NotePut {
    pub name: String,
    pub text: String,
}

fn args<T: DeserializeOwned>(input: &[u8]) -> Result<T, Refusal> {
    let bad = || Refusal::new(Name::new("test.unreadable"), "unreadable");
    postcard::from_bytes(&postcard::from_bytes::<ActInput>(input).map_err(|_| bad())?.args).map_err(|_| bad())
}

fn done<T: Serialize>(out: &T, batch: core_pack_api::rows::store::Batch) -> Result<Answer, Refusal> {
    Ok(Answer { output: postcard::to_allocvec(out).unwrap(), batch, ..Answer::default() })
}

fn person(cx: &ActContext) -> WriteContext {
    WriteContext { writer: Writer { id: cx.actor.id, class: WriterClass::Human }, at: cx.at }
}

fn simple(name: &str, kinds: Vec<KindDecl>, writes: &[Name], reads: &[Name]) -> Declaration {
    let mut d = Declaration::new(Name::parse(name).unwrap(), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = kinds;
    let fx = Name::parse(&format!("{name}.rows")).unwrap();
    d.effects = vec![EffectDecl { name: fx.clone(), guarded: false }];
    d.verbs = writes.iter().map(|w| VerbDecl::write(w.clone(), FORM, FORM, classes::REVERSIBLE_WORK, Undo::Unstated, &[fx.clone()])).chain(reads.iter().map(|r| VerbDecl::read(r.clone(), FORM, FORM))).collect();
    d.words.role_presets = vec![RolePreset { role: roles::MEMBER, powers: writes.iter().chain(reads).cloned().collect() }];
    d
}

// ----- talk -----

pub fn talk() -> (Declaration, TalkBody) {
    let mut turn = KindDecl::new(TURN, TABLE_RECORD, Shape::Record);
    turn.indexed = Indexed { words: true, vector: false, graph: false };
    turn.erased_with = vec![core_pack_api::rows::memory::KIND_LINEAGE, core_pack_api::rows::memory::KIND_ARCHIVE_MARK];
    let d = simple("talk", vec![turn], &[TURN_POST], &[READ_THREAD, READ_SPAN]);
    (d.clone(), TalkBody(d))
}

pub struct TalkBody(Declaration);

impl CompiledBody for TalkBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let memory = core.memory();
        if name == &TURN_POST {
            let posted: TurnPosted = args(input)?;
            let mut fields = BTreeMap::new();
            fields.insert("session".to_string(), posted.session.to_hex());
            if posted.summary_reply {
                fields.insert("talk.summary_of".to_string(), "earlier".to_string());
            }
            let new = NewRecord {
                place: cx.place,
                text: posted.text,
                fields,
                source: Source::UserStated,
                level: posted.level,
                written_from: Vec::new(),
                origin: cx.act.to_stored().to_vec(),
                occurred: None,
            };
            let (RecordId(id), batch) = memory.put_record(view, &self.0.kinds[0], &person(cx), new)?;
            done(&id, batch)
        } else if name == &READ_SPAN {
            let asked: BranchAsked = args(input)?;
            let thread = self.session_turns(cx, view, memory, asked.conversation);
            let head = turn_key(asked.head);
            let Some(end) = thread.iter().position(|k| *k == head) else { return Err(Refusal::new(Name::new("talk.no_such_turn"), "the head is no turn of the conversation")) };
            done(&Thread { turns: thread[..=end].to_vec() }, Default::default())
        } else {
            let asked: ThreadAsked = args(input)?;
            done(&Thread { turns: self.session_turns(cx, view, memory, asked.session) }, Default::default())
        }
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

impl TalkBody {
    /// The turns of a session at the call's place, in the order they were written.
    fn session_turns(&self, cx: &ActContext, view: &dyn View, memory: &dyn core_pack_api::rows::memory::MemoryCalls, session: Id) -> Vec<RowKey> {
            let filter = Filter { kinds: vec![TURN], inside: Some(cx.place), ..Filter::default() };
            let hex = session.to_hex();
            let mut turns: Vec<_> = memory
                .read_rows(view, &TABLE_RECORD, &filter, 100_000)
                .into_iter()
                .filter(|seen| {
                    let body = seen.row.read_in_form::<core_pack_api::rows::memory::RecordBody>().ok().or_else(|| seen.row.read());
                    body.is_some_and(|b: core_pack_api::rows::memory::RecordBody| b.fields.get("session") == Some(&hex))
                })
                .map(|seen| (seen.row.stamp.when, seen.key))
                .collect();
            turns.sort();
            turns.into_iter().map(|(_, k)| k).collect()
    }
}

pub fn turn_key(id: Id) -> RowKey {
    record_key(RecordId(id))
}

// ----- notes -----

pub fn notes() -> (Declaration, NotesBody) {
    let mut note = KindDecl::new(NOTE, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) });
    note.indexed = Indexed { words: true, vector: false, graph: false };
    let d = simple("notes", vec![note], &[NOTE_PUT], &[]);
    (d.clone(), NotesBody(d))
}

pub struct NotesBody(Declaration);

impl CompiledBody for NotesBody {
    fn pin(&self) -> Pin {
        self.0.pin()
    }
    fn call(&self, _name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let put: NotePut = args(input)?;
        let new = NewEntity { origin: format!("note/{}", put.name).into_bytes(), place: cx.place, label: put.name, fields: BTreeMap::new(), level: level::PRIVATE, document: Some(put.text), source: Source::UserStated, written_from: Vec::new() };
        let (EntityId(id), batch) = core.memory().put_entity(view, &self.0.kinds[0], &person(cx), new)?;
        done(&id, batch)
    }
    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

pub fn note_key(id: Id) -> RowKey {
    RowKey::by_id(TABLE_ENTITY, id)
}

// ----- the outside writer behind the real `model-routing` -----

/// The words every line of the stand-in writer begins with: bytes no record holds, found again by a scan.
pub const WRITER_WORDS: &str = "Quillfeather recounts";

/// The OUTSIDE writer behind the real pack `model-routing`: a filler of its port `model.slot`, as the fillers of
/// that pack's own tests are. It answers one line per record shown, each citing that record's label and saying how
/// many bytes the record has (so a changed record gives a changed line), and counts the requests it was handed.
/// With `asks` its entry is a one-way send, held for an ask before it runs (as a call that makes money leave is).
/// It keeps no answer either way: `model.generate.unkept` walks only among such fillers.
pub mod writer {
    use super::*;
    use core_pack_api::decls::checkin::classes::{OUTBOUND_SEND, REVERSIBLE_WORK};
    use core_pack_api::rows::scope::Place;
    use pack_model_routing::forms::names as form;
    use pack_model_routing::forms::{CacheWindows, CallKind, Finish, Locality, Model, ModelHere, Offer, PaidBy, Part, Prices, Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, SlotRequest, Terminal};
    use pack_model_routing::{port, verbs};
    use proofs_host::Vault;

    pub const PACK: Name = Name::new("writer");
    const DESCRIBE: Name = Name::new("writer.describe");
    const SERVE: Name = Name::new("writer.serve");
    const ROWS: Name = Name::new("writer.request_rows");
    /// The model the writer serves, and its offer; the season binds the role of the purpose `consolidation` to it.
    pub const MODEL: &str = "stand-in/writer-v1";
    pub const OFFER: &str = "offer-stand-in-writer";
    const ROLE: &str = "consolidation";

    pub fn declaration(asks: bool) -> Declaration {
        let mut d = Declaration::new(PACK, Version::new(0, 1, 0));
        d.body = BodyForm::Compiled;
        d.effects = vec![EffectDecl { name: ROWS, guarded: false }];
        let (class, undo) = if asks { (OUTBOUND_SEND, Undo::OneWay) } else { (REVERSIBLE_WORK, Undo::Unstated) };
        let mut serve = VerbDecl::write(SERVE, form::SLOT_REQUEST, form::SLOT_ANSWER, class, undo, &[ROWS]).filling(port::SLOT, port::SERVE);
        serve.answer_not_kept = true;
        d.verbs = vec![VerbDecl::read(DESCRIBE, form::NOTHING, form::SLOT_DESCRIBED).filling(port::SLOT, port::DESCRIBE), serve];
        d.ports_filled = vec![port::SLOT];
        d.grant_asked.powers = [DESCRIBE, SERVE].into_iter().collect();
        d.words.error_words = vec![Name::new("writer.unreadable")];
        d
    }

    pub fn body(asks: bool) -> (WriterBody, Arc<AtomicUsize>) {
        let calls = Arc::new(AtomicUsize::new(0));
        (WriterBody(declaration(asks), calls.clone()), calls)
    }

    /// The catalogue of the real hub, put by the Owner at `place` through that pack's own verbs: one provider (this
    /// filler), one model, one free offer, and the season that binds the role of the writer's purpose to it.
    pub fn catalogue_at(vault: &mut Vault, place: Place) {
        fn put<T: Serialize>(vault: &mut Vault, verb: Name, row: &T, place: Place) {
            let changed: RowsChanged = vault.owner(verb, row, place);
            assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
        }
        let provider = Provider {
            name: "writer".into(),
            filler: PACK,
            locality: Locality::ThirdParty,
            host: Some("writer.example.com".into()),
            base_path: "/v1".into(),
            login: None,
            codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]),
            requests_a_minute: 0,
            cache: CacheWindows::default(),
            prepaid: false,
            sends_output_cap: false,
            max_output_tokens: 0,
        };
        put(vault, verbs::PROVIDER_PUT, &provider, place);
        let model = Model { id: MODEL.into(), kinds: vec![CallKind::Generate], takes_images: false, takes_audio: false, context_tokens: 100_000, max_output_tokens: 4_000, prices: Prices::default(), descriptions: ["a writer".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
        put(vault, verbs::MODEL_PUT, &model, place);
        put(vault, verbs::OFFER_PUT, &Offer { name: OFFER.into(), model: MODEL.into(), provider: "writer".into(), wire_model: MODEL.into(), kinds: vec![CallKind::Generate], paid: PaidBy::Free }, place);
        put(vault, verbs::SEASON_PUT, &Season { name: "latest".into(), roles: BTreeMap::from([(ROLE.to_string(), vec![OFFER.to_string()])]), replaced: None }, place);
    }

    pub struct WriterBody(Declaration, Arc<AtomicUsize>);

    impl CompiledBody for WriterBody {
        fn pin(&self) -> Pin {
            self.0.pin()
        }
        fn call(&self, name: &Name, _cx: &ActContext, _view: &dyn View, input: &[u8], _core: &dyn CoreCalls) -> Result<Answer, Refusal> {
            let unreadable = || Refusal::new(Name::new("writer.unreadable"), "the request does not read as the port's form");
            let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
            if *name == DESCRIBE {
                let here = SlotDescribed { models: vec![ModelHere { model: MODEL.into(), ready: true, kinds: vec![CallKind::Generate] }], serve_keeps_no_answer: true };
                return Ok(Answer { output: postcard::to_allocvec(&here).expect("plain data"), ..Answer::default() });
            }
            let request: SlotRequest = postcard::from_bytes(&request).map_err(|_| unreadable())?;
            self.1.fetch_add(1, Ordering::SeqCst);
            let user: String = request.messages.iter().flat_map(|m| &m.parts).filter_map(|p| if let Part::Text { text, .. } = p { Some(text.clone()) } else { None }).collect();
            // Each record is shown as `\n[T<n>] <words>\n`: the label is cited, never written in the line's words.
            let shown = user.split("\n[T").skip(1).filter_map(|rest| rest.split_once("] "));
            let lines: Vec<serde_json::Value> = shown.map(|(n, words)| serde_json::json!({"text": format!("{WRITER_WORDS} a record of {} bytes.", words.trim_end().len()), "turn_refs": [format!("T{n}")]})).collect();
            let reply = serde_json::json!({"lines": lines, "keep": ""}).to_string();
            let answered = SlotAnswer::Served { parts: vec![Part::Text { text: reply, signature: None }], terminal: Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None } };
            Ok(Answer { output: postcard::to_allocvec(&answered).expect("plain data"), ..Answer::default() })
        }
        fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
            Ok(Vec::new())
        }
    }
}
