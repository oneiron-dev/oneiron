//! Two packs of the tests, not packs of the engine, and the vault they make with the real `model-routing`:
//! - `dispatch`: offers the port `dispatch.seat` with agent-dispatch's published forms (CHANGED-7), and one verb that
//!   hands a try to the filler `loop` the way a try of agent-dispatch's work does (NAMES[agent-dispatch]; replaced by
//!   the real pack as a dev-dependency once it lands on this branch's base);
//! - `wire`: fills `model.slot` as an endpoint does (model-routing's test filler, as seat-endpoint's tests copy it):
//!   it answers with the reply a test scripts and counts every request it was handed in a row of its own.

use core_gate::core_body::part_a::memory::{EDIT_DOCUMENT, EditDocumentInput, PUT_ENTITY, PUT_RECORD, PutEntityInput, PutRecordInput};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::roles::MEMBER;
use core_pack_api::rows::memory::{EntityId, KIND_ARCHIVE_MARK, KIND_LINEAGE, Source, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{Batch, DocumentForm, Draft, Expected, Indexed, KindDecl, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl, HookOutcome, HookPoint, Pin, PortAnswer, PortCall, PortDecl, PortOperation, Reach, RolePreset, Undo, VerbDecl, Version};
use pack_agent_loop::forms::names as form;
use pack_agent_loop::forms::{Cause, MessageClass, RunRef, SeatEnd, SeatEnded, SeatRun, WakeCarried};
use pack_agent_loop::outside;
use pack_model_routing::forms::{CacheWindows, CallKind, Failure, FailureClass, Finish, Locality, Model, ModelHere, OfferRow, PaidBy, Part, Prices, Provider, RowsChanged, Season, SlotAnswer, SlotDescribed, SlotRequest, Terminal};
use proofs_host::{Build, Vault};
use std::collections::BTreeMap;

pub fn home() -> Place {
    Place::whole_world(Id::of(Purpose::new("loop.tests"), &[b"home"]))
}

pub fn elsewhere() -> Place {
    Place::whole_world(Id::of(Purpose::new("loop.tests"), &[b"elsewhere"]))
}

pub fn agent() -> Id {
    Id::of(Purpose::new("loop.tests"), &[b"agent"])
}

fn unreadable() -> Refusal {
    Refusal::new(Name::new("dispatch.unreadable"), "the frame does not read")
}

// ---- the stand-in of agent-dispatch's try ----

pub const TRY: Name = Name::new("dispatch.try");
/// The kind of the message that wakes a run in these tests: a record of Memory (a room's message stands in its place).
pub const MESSAGE: Name = Name::new("dispatch.tests_message");
/// A task of the stand-in's: an entity of Memory's with a text document (its brief), as the tasks pack keeps one.
pub const TASK: Name = Name::new("dispatch.tests_task");

pub fn dispatch() -> Declaration {
    let mut d = Declaration::new(Name::new("dispatch"), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl { erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK], indexed: Indexed { words: true, vector: false, graph: false }, ..KindDecl::new(MESSAGE, TABLE_RECORD, Shape::Record) }, KindDecl::new(TASK, TABLE_ENTITY, Shape::Entity { document: Some(DocumentForm::Text) })];
    d.ports_offered = vec![
        PortDecl::new(outside::DISPATCH_SEAT, form::SEAT_RUN, form::SEAT_ENDED)
            .with(PortOperation::new(outside::DISPATCH_SEAT_DESCRIBE, Reach::Inside, form::SEAT_NOTHING, form::SEAT_DESCRIBED))
            .with(PortOperation::new(outside::DISPATCH_SEAT_RUN, Reach::Inside, form::SEAT_RUN, form::SEAT_ENDED))
            .with(PortOperation::new(outside::DISPATCH_SEAT_NOTE, Reach::Inside, form::SEAT_NOTE, form::SEAT_NOTED)),
    ];
    d.effects = vec![EffectDecl { name: Name::new("dispatch.try_handed"), guarded: false }];
    let mut try_verb = VerbDecl::write(TRY, form::SEAT_RUN, form::SEAT_ENDED, REVERSIBLE_WORK, Undo::Unstated, &[Name::new("dispatch.try_handed")]).calling(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN);
    try_verb.answer_not_kept = true;
    d.verbs = vec![try_verb];
    d.words.error_words = vec![Name::new("dispatch.unreadable")];
    d.words.role_presets = vec![RolePreset { role: MEMBER, powers: vec![TRY] }];
    // Every holder on the way narrows the onward calls: the dispatcher holds the power of the seat's model call
    // (NAMES[agent-dispatch], "THE DISPATCHER HOLDS, FOR ITS SEATS": a line for its lead adds it).
    // The dispatcher holds every power of its seat's onward calls (every holder on the way narrows them).
    d.grant_asked.powers = outside::MODEL_CALL_POWERS.into_iter().chain([core_pack_api::decls::grant::powers::READ, outside::MODEL_HEAL_REPORT, outside::RECALL_ASK, outside::AGENTDEF_GET, outside::BOARD_FRAME_PEEK]).collect();
    d
}

pub struct Dispatch(Declaration);

impl CompiledBody for Dispatch {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, _: &Name, _: &ActContext, _: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let request = postcard::from_bytes::<ActInput>(input).map_err(|_| unreadable())?.args;
        let filled = PortCall::new(outside::DISPATCH_SEAT, outside::DISPATCH_SEAT_RUN).filled_by(pack_agent_loop::PACK);
        match core.call_port(&filled, &request, None) {
            PortAnswer::Held(held) => Ok(Answer::waiting_on(held)),
            // NAMES[agent-dispatch]: a refused run entry fails the run with the refusal's own word.
            PortAnswer::Refused(refusal) => {
                let failed = SeatEnded { end: SeatEnd::Failed { word: refusal.word }, undone: Vec::new(), streams: Vec::new() };
                Ok(Answer { output: postcard::to_allocvec(&failed).expect("plain data"), ..Answer::default() })
            }
            other => Ok(Answer { output: other.answered()?, ..Answer::default() }),
        }
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

// ---- the model: a filler of model.slot ----

pub const WIRE: &str = "wire";
pub const REQUESTS: Name = Name::new("wire.requests");
/// The text of every request the filler was handed, one row each: what the model was SENT, at the provider's side.
pub const SENT: Name = Name::new("wire.sent");
pub const SLUG: &str = "offer-wire";
pub type Script = fn() -> SlotAnswer;

/// A reply served whole, as the provider's stream ends with a stop.
pub fn replies(text: &str) -> SlotAnswer {
    SlotAnswer::Served { parts: vec![Part::Text { text: text.to_owned(), signature: None }], terminal: Terminal { finish: Finish::Stop, usage: None, model_answered: None, partial: None } }
}

pub fn wire() -> Declaration {
    let mut d = Declaration::new(Name::new(WIRE), Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(REQUESTS, REQUESTS, Shape::Table), KindDecl::new(SENT, SENT, Shape::Table)];
    d.effects = vec![EffectDecl { name: Name::new("wire.request_rows"), guarded: false }];
    let mut serve = VerbDecl::write(Name::new("wire.serve"), pack_model_routing::forms::names::SLOT_REQUEST, pack_model_routing::forms::names::SLOT_ANSWER, REVERSIBLE_WORK, Undo::Unstated, &[Name::new("wire.request_rows")])
        .filling(pack_model_routing::port::SLOT, pack_model_routing::port::SERVE);
    // An endpoint whose entry keeps no answer: the only kind `model.generate.unkept` asks.
    serve.answer_not_kept = true;
    d.verbs = vec![VerbDecl::read(Name::new("wire.describe"), pack_model_routing::forms::names::NOTHING, pack_model_routing::forms::names::SLOT_DESCRIBED).filling(pack_model_routing::port::SLOT, pack_model_routing::port::DESCRIBE), serve];
    d.ports_filled = vec![pack_model_routing::port::SLOT];
    d.grant_asked.powers = [Name::new("wire.describe"), Name::new("wire.serve")].into_iter().collect();
    d.words.error_words = vec![Name::new("wire.unreadable")];
    d
}

pub struct Wire(Declaration, Script);

impl CompiledBody for Wire {
    fn pin(&self) -> Pin {
        self.0.pin()
    }

    fn call(&self, name: &Name, cx: &ActContext, view: &dyn View, input: &[u8], _: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(Name::new("wire.unreadable"), "the request does not read as the port's form");
        let args = postcard::from_bytes::<ActInput>(input).map_err(|_| bad())?.args;
        if name.as_str() == "wire.describe" {
            let here = SlotDescribed { models: vec![ModelHere { model: "wire-model".to_string(), ready: true, kinds: vec![CallKind::Generate] }], serve_keeps_no_answer: true };
            return Ok(Answer { output: postcard::to_allocvec(&here).expect("plain data"), ..Answer::default() });
        }
        // One row counts the requests handed: "one model call" is counted here, at the provider's side.
        let key = RowKey::new(REQUESTS, postcard::to_allocvec(&cx.place).expect("plain data"));
        let before = view.get(&key);
        let count = before.as_ref().and_then(|row| row.read::<u64>()).unwrap_or(0) + 1;
        let expected = before.map_or(Expected::Absent, |row| Expected::Version(row.version()));
        let request = postcard::from_bytes::<SlotRequest>(&args).map_err(|_| bad())?;
        let text: String = request.messages.iter().flat_map(|message| message.parts.iter()).filter_map(|part| if let Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n");
        let sent = RowKey::new(SENT, count.to_be_bytes().to_vec());
        let batch = Batch::new().expect(key.clone(), expected).put(Draft::of(key, REQUESTS, cx.place, &count)).expect(sent.clone(), Expected::Absent).put(Draft::of(sent, SENT, cx.place, &text));
        Ok(Answer { output: postcard::to_allocvec(&(self.1)()).expect("plain data"), batch, ..Answer::default() })
    }

    fn hook(&self, _: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> Result<Vec<HookOutcome>, Refusal> {
        Ok(Vec::new())
    }
}

/// A rooted vault with model-routing, the model's filler, the stand-in of the dispatcher and this pack, each
/// installed with the core's verb and a tick; the model put by the Owner through model-routing's verbs and bound to
/// the role our own agents' turns use.
pub fn vault(script: Script) -> Vault {
    vault_of(script, PaidBy::Free, &[])
}

/// The vault with its one offer paid as `paid`.
pub fn vault_paid_by(script: Script, paid: PaidBy) -> Vault {
    vault_of(script, paid, &[])
}

/// A real pack installed beside the others, read by the window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Beside {
    /// `recall-ranking`: the window's MEMORIES are asked of it.
    Recall,
    /// `agent-definitions`: a child's instructions are read there.
    Definitions,
    /// `context-board`: the window's board is peeked there.
    Board,
}

/// The vault with the real packs `beside` installed beside the others.
pub fn vault_with(script: Script, beside: &[Beside]) -> Vault {
    vault_of(script, PaidBy::Free, beside)
}

fn vault_of(script: Script, paid: PaidBy, beside: &[Beside]) -> Vault {
    let mut build = Build::default()
        .with_pack(pack_model_routing::declaration(), pack_model_routing::body())
        .with_pack(wire(), Wire(wire(), script))
        .with_pack(dispatch(), Dispatch(dispatch()))
        .with_pack(pack_agent_loop::declaration(), pack_agent_loop::body());
    let mut declarations = vec![pack_model_routing::declaration(), wire(), dispatch(), pack_agent_loop::declaration()];
    for pack in beside {
        build = match pack {
            Beside::Recall => build.with_pack(pack_recall_ranking::declaration(), pack_recall_ranking::body()),
            Beside::Definitions => build.with_pack(pack_agent_definitions::declaration(), pack_agent_definitions::body()),
            Beside::Board => build.with_pack(pack_context_board::declaration(), pack_context_board::body()),
        };
        declarations.push(match pack {
            Beside::Recall => pack_recall_ranking::declaration(),
            Beside::Definitions => pack_agent_definitions::declaration(),
            Beside::Board => pack_context_board::declaration(),
        });
    }
    let mut vault = Vault::open(build);
    for declaration in declarations {
        vault.install(&declaration);
    }
    let provider = Provider {
        name: WIRE.to_string(),
        filler: Name::new(WIRE),
        locality: Locality::ThirdParty,
        host: Some("model.example.com".to_string()),
        base_path: "/v1".to_string(),
        login: None,
        codecs: BTreeMap::from([(CallKind::Generate, "openai.chat".to_string())]),
        requests_a_minute: 0,
        cache: CacheWindows::default(),
        prepaid: false,
        sends_output_cap: false,
        max_output_tokens: 0,
    };
    let model = Model { id: "family/wire".to_string(), kinds: vec![CallKind::Generate], takes_images: false, takes_audio: false, context_tokens: 100_000, max_output_tokens: 1_000, prices: Prices::default(), descriptions: ["a model".to_string(), String::new(), String::new(), String::new()], scores: Vec::new(), retires_at: None, abilities: Vec::new() };
    let offer = OfferRow { name: SLUG.to_string(), model: model.id.clone(), provider: WIRE.to_string(), wire_model: "wire-model".to_string(), kinds: vec![CallKind::Generate], paid, outside_agent: false };
    let season = Season { name: "latest".to_string(), roles: BTreeMap::from([(outside::MODEL_ROLE.to_string(), vec![SLUG.to_string()])]), replaced: None };
    put(&mut vault, pack_model_routing::verbs::PROVIDER_PUT, &provider);
    put(&mut vault, pack_model_routing::verbs::MODEL_PUT, &model);
    put(&mut vault, pack_model_routing::verbs::OFFER_PUT, &offer);
    put(&mut vault, pack_model_routing::verbs::SEASON_PUT, &season);
    let _: RowsChanged = vault.owner(pack_model_routing::verbs::HERE_REPORT, &(), home());
    vault
}

fn put<T: serde::Serialize>(vault: &mut Vault, verb: Name, row: &T) {
    let changed: RowsChanged = vault.owner(verb, row, home());
    assert_eq!(changed, RowsChanged { put: 1, removed: 0 });
}

/// The message that wakes the run: a record of Memory the Owner puts at `place` with the core's own verb, its words
/// `words`. Its key is the wake's cause.
pub fn message(vault: &mut Vault, words: &str, place: Place) -> RowKey {
    message_from(vault, words, place, b"stand-in room message 0001")
}

/// A message as [`message`] puts it, its id made from `origin` (a second message needs an origin of its own).
pub fn message_from(vault: &mut Vault, words: &str, place: Place, origin: &[u8]) -> RowKey {
    let input = PutRecordInput { kind: MESSAGE, text: words.to_owned(), fields: BTreeMap::new(), source: Source::UserStated, level: level::PRIVATE, written_from: Vec::new(), origin: origin.to_vec() };
    let frame = ActInput { place: Some(place.clone()), args: postcard::to_allocvec(&input).expect("plain data"), ..ActInput::default() };
    let answer = vault.owner_frame(PUT_RECORD, frame, place);
    postcard::from_bytes(&proofs_host::done(answer, &PUT_RECORD).0).expect("the record's key")
}

/// One try of the agent's run, woken by `cause`.
pub fn the_try(cause: &RowKey) -> SeatRun {
    let wake = WakeCarried { wake: Id::of(Purpose::new("loop.tests"), &[b"wake"]), cause: Cause { kind: MESSAGE, row: cause.clone() }, class: MessageClass::FollowUp, caused_by: agent() };
    SeatRun { run: RunRef::OfAgent { agent: agent(), n: 1 }, id: Id::of(Purpose::new("loop.tests"), &[b"run"]), agent: agent(), landed: 0, wakes: vec![wake], line: None, recipe: None, wrap_at: None, child: None, left: None }
}

/// How many requests the model's filler was handed, read from its stored rows; the vault is opened again.
pub fn requests(vault: &mut Vault) -> u64 {
    let count = vault.rows_of::<u64>(&REQUESTS).into_iter().sum();
    vault.reopen();
    count
}

/// The texts of the requests the model's filler was handed, in order; the vault is opened again.
pub fn sent(vault: &mut Vault) -> Vec<String> {
    let texts = vault.rows_of::<String>(&SENT);
    vault.reopen();
    texts
}

/// The model's filler answers with a failure of `class` (as a provider's failure reaches model-routing's walk).
pub fn fails(class: FailureClass) -> SlotAnswer {
    SlotAnswer::Failed(Failure { class, retry_after_secs: None, resets_at: Vec::new(), spent: None, detail: "stand-in".to_string() })
}

/// The tries of one run as the dispatcher hands them: the next try comes at once after a park with no wait
/// (`landed` one more, handed what the try before left), and stops at any other end. The last end, and the run as
/// its next try would be handed.
pub fn drive(vault: &mut Vault, mut run: SeatRun) -> (SeatEnded, SeatRun) {
    for _ in 0..6 {
        let ended: SeatEnded = vault.owner(TRY, &run, home());
        run = SeatRun { landed: run.landed + 1, left: if let SeatEnd::Parked { left, .. } = &ended.end { Some(left.clone()) } else { run.left.clone() }, ..run };
        if !matches!(ended.end, SeatEnd::Parked { after_ms: 0, .. }) {
            return (ended, run);
        }
    }
    panic!("the run neither ended nor waited after six tries");
}

/// The stored rows of `loop.step`, read as their form; the vault is opened again.
pub fn step_rows(vault: &mut Vault) -> Vec<pack_agent_loop::forms::StepRow> {
    let rows = vault.stored_rows().into_iter().filter(|(key, _)| key.table == pack_agent_loop::kinds::STEP).filter_map(|(_, row)| row.read_in_form().ok()).collect();
    vault.reopen();
    rows
}

/// A task the Owner puts at home: an entity labelled `label`, its id made from `origin`, with `brief` as its text
/// document when given.
pub fn task(vault: &mut Vault, origin: &[u8], label: &str, brief: Option<&str>) -> EntityId {
    let put = PutEntityInput { kind: TASK, origin: origin.to_vec(), label: label.to_owned(), fields: BTreeMap::new(), level: level::PRIVATE, written_from: Vec::new() };
    let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&put).expect("plain data"), ..ActInput::default() };
    let key: RowKey = postcard::from_bytes(&proofs_host::done(vault.owner_frame(PUT_ENTITY, frame, home()), &PUT_ENTITY).0).expect("the entity's key");
    let entity = EntityId(Id::from_stored(&key.key).expect("an entity's key is its id"));
    if let Some(brief) = brief {
        let edit = EditDocumentInput { entity, offset: 0, remove: 0, insert: brief.to_owned(), source: Source::UserStated, written_from: Vec::new() };
        let frame = ActInput { place: Some(home()), args: postcard::to_allocvec(&edit).expect("plain data"), ..ActInput::default() };
        proofs_host::done(vault.owner_frame(EDIT_DOCUMENT, frame, home()), &EDIT_DOCUMENT);
    }
    entity
}

/// One try of a run woken by a fact of `task` (the cause's key starts with the task's id, as the tasks pack keys a
/// fact), its run named by `run`.
pub fn task_try(task: EntityId, run: &[u8]) -> SeatRun {
    let mut key = task.id().to_stored().to_vec();
    key.extend_from_slice(b"fact 0001");
    let cause = Cause { kind: outside::TASKS_FACT, row: RowKey::new(outside::TASKS_FACT, key) };
    let wake = WakeCarried { wake: Id::of(Purpose::new("loop.tests"), &[b"wake", run]), cause, class: MessageClass::FollowUp, caused_by: agent() };
    SeatRun { run: RunRef::OfAgent { agent: agent(), n: 1 }, id: Id::of(Purpose::new("loop.tests"), &[run]), agent: agent(), landed: 0, wakes: vec![wake], line: None, recipe: None, wrap_at: None, child: None, left: None }
}
