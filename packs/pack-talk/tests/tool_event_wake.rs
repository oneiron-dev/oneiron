//! Row `talk-takes-one-tool-event`: eligible typed `tools.event_wake` signals become due through
//! `talk.wake.read` and `talk.wake.take`, verified for exact place, room membership, kind, origin
//! and proved writer, paged through Memory's `newest`, consumed once per lead with a durable spent
//! mark and source-version recheck, and kept separate from room/timer priority and manual mode.

use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_gate::core_body::part_a::setting::SET;
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, Reach, pack_holder};
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::decls::setting::Value as SettingValue;
use core_pack_api::rows::memory::{
    EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass, entity_id,
};
use core_pack_api::rows::scope::{Axis, Place, level};
use core_pack_api::rows::store::{
    Batch, DocumentForm, Draft, Expected, KindDecl, Row, RowKey, Shape, View, Want,
};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version, armed_about,
};
use core_vault::log::log_place;
use pack_talk::forms::{
    End, PartArgs, PostArgs, Posted, TurnPlacing, WakeArgs, WakeLine, WakeMark,
};
use pack_talk::kept_forms::conversation_row_key;
use pack_talk::{body, declaration, keys, kinds, powers, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

const TEST: Purpose = Purpose::new("talk.tool_event_wake_test");

// ---------------------------------------------------------------------------------------------
// Fixture pack `tools`: writes real `tools.event_wake` signals from its own job (proved writer)
// and also exposes a direct-call verb to test wrong-writer rejection.
// ---------------------------------------------------------------------------------------------

const TOOLS: Name = Name::new("tools");
const EVENT_WAKE: Name = Name::new("tools.event_wake");
const TOOLS_QUEUE_KIND: Name = Name::new("tools.queued");
const TOOLS_QUEUE: Name = Name::new("tools.queue");
const TOOLS_EMIT: Name = Name::new("tools.emit");
const TOOLS_DIRECT: Name = Name::new("tools.direct_write");
const TOOLS_FORM: Name = Name::new("tools.form");
const TOOLS_ROWS: Name = Name::new("tools.rows");
const TOOLS_BAD: Name = Name::new("tools.bad");

#[derive(Clone, Serialize, Deserialize)]
struct EventSpec {
    slot: u64,
    target_place: Place,
    room: Id,
    lead: Id,
    occurrence: Id,
    label: String,
    facet_override: Option<String>,
    occurrence_override: Option<String>,
    origin_override: Option<Vec<u8>>,
    extra_field: Option<(String, String)>,
}

impl EventSpec {
    fn valid(slot: u64, place: Place, room: Id, lead: Id, occurrence: Id) -> Self {
        Self {
            slot,
            target_place: place,
            room,
            lead,
            occurrence,
            label: "external event".into(),
            facet_override: None,
            occurrence_override: None,
            origin_override: None,
            extra_field: None,
        }
    }

    fn expected_id(&self) -> Id {
        let origin = self.origin_bytes();
        entity_id(&EVENT_WAKE, &origin).0
    }

    fn origin_bytes(&self) -> Vec<u8> {
        self.origin_override.clone().unwrap_or_else(|| {
            postcard::to_allocvec(&(self.target_place, self.room, self.lead, self.occurrence))
                .expect("plain origin")
        })
    }

    fn to_new_entity(&self) -> NewEntity {
        let facet = self.facet_override.clone().unwrap_or_else(|| {
            format!("tools-event/{}/{}", self.room.to_hex(), self.lead.to_hex())
        });
        let occ = self
            .occurrence_override
            .clone()
            .unwrap_or_else(|| self.occurrence.to_hex());
        let mut fields =
            BTreeMap::from([("kind".to_owned(), facet), ("occurrence".to_owned(), occ)]);
        if let Some((k, v)) = &self.extra_field {
            fields.insert(k.clone(), v.clone());
        }
        NewEntity {
            origin: self.origin_bytes(),
            place: self.target_place,
            label: self.label.clone(),
            fields,
            level: level::PRIVATE,
            document: None,
            source: Source::ToolOutput,
            written_from: Vec::new(),
        }
    }
}

fn tools_decl() -> Declaration {
    let mut d = Declaration::new(TOOLS, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        KindDecl::new(EVENT_WAKE, TABLE_ENTITY, Shape::Entity { document: None }),
        KindDecl::new(TOOLS_QUEUE_KIND, TOOLS_QUEUE_KIND, Shape::Table),
    ];
    d.effects = vec![EffectDecl {
        name: TOOLS_ROWS,
        guarded: false,
    }];
    d.jobs = vec![
        JobDecl::new(TOOLS_EMIT, When::PerArming)
            .at_its_subject()
            .under_power(TOOLS_EMIT),
    ];
    let write = |name| {
        VerbDecl::write(
            name,
            TOOLS_FORM,
            TOOLS_FORM,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[TOOLS_ROWS],
        )
    };
    d.verbs = vec![write(TOOLS_QUEUE), write(TOOLS_EMIT), write(TOOLS_DIRECT)];
    d.grant_asked.powers = [TOOLS_EMIT, core_pack_api::decls::grant::powers::READ]
        .into_iter()
        .collect();
    d.words.error_words = vec![TOOLS_BAD];
    d
}

struct ToolsBody;

impl CompiledBody for ToolsBody {
    fn pin(&self) -> Pin {
        tools_decl().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(TOOLS_BAD, "tools fixture input unreadable");
        let decl = tools_decl();
        let event_kind = &decl.kinds[0];
        if name == &TOOLS_QUEUE {
            let args = postcard::from_bytes::<ActInput>(input)
                .map_err(|_| bad())?
                .args;
            let specs: Vec<EventSpec> = postcard::from_bytes(&args).map_err(|_| bad())?;
            let mut batch = Batch::new();
            let mut answer = Answer::default();
            for spec in specs {
                let key = RowKey::new(TOOLS_QUEUE_KIND, spec.slot.to_be_bytes());
                let place = spec.target_place;
                batch = batch.expect(key.clone(), Expected::Absent).put(Draft::of(
                    key.clone(),
                    TOOLS_QUEUE_KIND,
                    place,
                    &spec,
                ));
                answer = answer.arming(TOOLS_EMIT, key, cx.at);
            }
            answer.batch = batch;
            return Ok(answer);
        }
        if name == &TOOLS_EMIT {
            let about = armed_about(input)?;
            let row = view.get(&about).ok_or_else(bad)?;
            let spec: EventSpec = postcard::from_bytes(&row.body).map_err(|_| bad())?;
            let writer = core.memory().writer().unwrap_or(Writer {
                id: cx.actor.id,
                class: WriterClass::Outside,
            });
            let wcx = WriteContext { writer, at: cx.at };
            let (EntityId(id), batch) =
                core.memory()
                    .put_entity(view, event_kind, &wcx, spec.to_new_entity())?;
            return Ok(Answer {
                output: postcard::to_allocvec(&id).unwrap(),
                batch,
                ..Answer::default()
            });
        }
        if name == &TOOLS_DIRECT {
            let args = postcard::from_bytes::<ActInput>(input)
                .map_err(|_| bad())?
                .args;
            let spec: EventSpec = postcard::from_bytes(&args).map_err(|_| bad())?;
            let writer = Writer {
                id: cx.actor.id,
                class: WriterClass::Human,
            };
            let wcx = WriteContext { writer, at: cx.at };
            let (EntityId(id), batch) =
                core.memory()
                    .put_entity(view, event_kind, &wcx, spec.to_new_entity())?;
            return Ok(Answer {
                output: postcard::to_allocvec(&id).unwrap(),
                batch,
                ..Answer::default()
            });
        }
        Err(bad())
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(TOOLS_BAD, "no hook"))
    }
}

// ---------------------------------------------------------------------------------------------
// Fixture pack `spoof`: a different pack writing under the exact same facet via its own job
// ---------------------------------------------------------------------------------------------

const SPOOF: Name = Name::new("spoof");
const SPOOF_WAKE: Name = Name::new("spoof.event_wake");
const SPOOF_QUEUE_KIND: Name = Name::new("spoof.queued");
const SPOOF_QUEUE: Name = Name::new("spoof.queue");
const SPOOF_EMIT: Name = Name::new("spoof.emit");
const SPOOF_FORM: Name = Name::new("spoof.form");
const SPOOF_ROWS: Name = Name::new("spoof.rows");
const SPOOF_BAD: Name = Name::new("spoof.bad");

fn spoof_decl() -> Declaration {
    let mut d = Declaration::new(SPOOF, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![
        KindDecl::new(SPOOF_WAKE, TABLE_ENTITY, Shape::Entity { document: None }),
        KindDecl::new(SPOOF_QUEUE_KIND, SPOOF_QUEUE_KIND, Shape::Table),
    ];
    d.effects = vec![EffectDecl {
        name: SPOOF_ROWS,
        guarded: false,
    }];
    d.jobs = vec![
        JobDecl::new(SPOOF_EMIT, When::PerArming)
            .at_its_subject()
            .under_power(SPOOF_EMIT),
    ];
    let write = |name| {
        VerbDecl::write(
            name,
            SPOOF_FORM,
            SPOOF_FORM,
            REVERSIBLE_WORK,
            Undo::Unstated,
            &[SPOOF_ROWS],
        )
    };
    d.verbs = vec![write(SPOOF_QUEUE), write(SPOOF_EMIT)];
    d.grant_asked.powers = [SPOOF_EMIT].into_iter().collect();
    d.words.error_words = vec![SPOOF_BAD];
    d
}

struct SpoofBody;

impl CompiledBody for SpoofBody {
    fn pin(&self) -> Pin {
        spoof_decl().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(SPOOF_BAD, "spoof fixture input unreadable");
        let decl = spoof_decl();
        let kind = &decl.kinds[0];
        if name == &SPOOF_QUEUE {
            let args = postcard::from_bytes::<ActInput>(input)
                .map_err(|_| bad())?
                .args;
            let spec: EventSpec = postcard::from_bytes(&args).map_err(|_| bad())?;
            let key = RowKey::new(SPOOF_QUEUE_KIND, spec.slot.to_be_bytes());
            let place = spec.target_place;
            let batch = Batch::new()
                .expect(key.clone(), Expected::Absent)
                .put(Draft::of(key.clone(), SPOOF_QUEUE_KIND, place, &spec));
            return Ok(Answer {
                batch,
                ..Answer::default()
            }
            .arming(SPOOF_EMIT, key, cx.at));
        }
        if name == &SPOOF_EMIT {
            let about = armed_about(input)?;
            let row = view.get(&about).ok_or_else(bad)?;
            let spec: EventSpec = postcard::from_bytes(&row.body).map_err(|_| bad())?;
            let writer = core.memory().writer().unwrap_or(Writer {
                id: cx.actor.id,
                class: WriterClass::Outside,
            });
            let wcx = WriteContext { writer, at: cx.at };
            let (EntityId(id), batch) =
                core.memory()
                    .put_entity(view, kind, &wcx, spec.to_new_entity())?;
            return Ok(Answer {
                output: postcard::to_allocvec(&id).unwrap(),
                batch,
                ..Answer::default()
            });
        }
        Err(bad())
    }

    fn hook(
        &self,
        _: &Name,
        _: &ActContext,
        _: &dyn View,
        _: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        Err(Refusal::new(SPOOF_BAD, "no hook"))
    }
}

// ---------------------------------------------------------------------------------------------
// Fixture pack `notes`: stores `notes.note` entities for wake-pause, wake timers, and noise
// ---------------------------------------------------------------------------------------------

const NOTES: Name = Name::new("notes");
const NOTE_KIND: Name = Name::new("notes.note");
const NOTE_PUT: Name = Name::new("notes.put");
const NOTE_FORM: Name = Name::new("notes.form");
const NOTE_ROWS: Name = Name::new("notes.rows");
const NOTE_BAD: Name = Name::new("notes.bad");

#[derive(Serialize, Deserialize)]
struct NoteArgs {
    origin: String,
    title: String,
    tags: Vec<String>,
    text: String,
    kind_field: Option<String>,
}

fn notes_decl() -> Declaration {
    let mut d = Declaration::new(NOTES, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    d.kinds = vec![KindDecl::new(
        NOTE_KIND,
        TABLE_ENTITY,
        Shape::Entity {
            document: Some(DocumentForm::Text),
        },
    )];
    d.effects = vec![EffectDecl {
        name: NOTE_ROWS,
        guarded: false,
    }];
    d.verbs = vec![VerbDecl::write(
        NOTE_PUT,
        NOTE_FORM,
        NOTE_FORM,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[NOTE_ROWS],
    )];
    d.words.error_words = vec![NOTE_BAD];
    d
}

struct NotesBody;

impl CompiledBody for NotesBody {
    fn pin(&self) -> Pin {
        notes_decl().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let bad = || Refusal::new(NOTE_BAD, "notes fixture input unreadable");
        if name != &NOTE_PUT {
            return Err(bad());
        }
        let args = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| bad())?
            .args;
        let note: NoteArgs = postcard::from_bytes(&args).map_err(|_| bad())?;
        let mut fields = BTreeMap::from([("tags".to_owned(), note.tags.join("\n"))]);
        if let Some(kind_field) = note.kind_field {
            fields.insert("kind".to_owned(), kind_field);
        }
        let new = NewEntity {
            origin: format!("note:{}", note.origin).into_bytes(),
            place: cx.place,
            label: note.title,
            fields,
            level: level::PRIVATE,
            document: Some(note.text),
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let writer = Writer {
            id: cx.actor.id,
            class: WriterClass::Human,
        };
        let wcx = WriteContext { writer, at: cx.at };
        let (EntityId(id), batch) =
            core.memory()
                .put_entity(view, &notes_decl().kinds[0], &wcx, new)?;
        Ok(Answer {
            output: postcard::to_allocvec(&id).unwrap(),
            batch,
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
        Err(Refusal::new(NOTE_BAD, "no hook"))
    }
}

// ---------------------------------------------------------------------------------------------
// Talk wrapper for race / source-version recheck and legacy room-wide mark seeding
// ---------------------------------------------------------------------------------------------

#[derive(Clone)]
enum Mode {
    Normal,
    HoldNextTake,
    CommitHeldTake { read_source: Option<RowKey> },
    SeedLegacyMark,
}

#[derive(Clone)]
struct TalkWrapper(Arc<Mutex<(Mode, Option<Answer>)>>);

impl TalkWrapper {
    fn new() -> Self {
        Self(Arc::new(Mutex::new((Mode::Normal, None))))
    }

    fn set(&self, mode: Mode) {
        self.0.lock().unwrap().0 = mode;
    }

    fn held_batch(&self) -> Option<Batch> {
        self.0.lock().unwrap().1.as_ref().map(|a| a.batch.clone())
    }
}

impl CompiledBody for TalkWrapper {
    fn pin(&self) -> Pin {
        body().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let mode = std::mem::replace(&mut self.0.lock().unwrap().0, Mode::Normal);
        match mode {
            Mode::HoldNextTake if name == &verbs::WAKE_TAKE => {
                let answer = body().call(name, cx, view, input, core)?;
                self.0.lock().unwrap().1 = Some(answer);
                Err(Refusal::new(words::NOT_BUILT, "held take for race test"))
            }
            Mode::CommitHeldTake { read_source } if name == &verbs::WAKE_TAKE => {
                if let Some(key) = read_source {
                    let _ = core.memory().read_row(view, &key);
                }
                Ok(self.0.lock().unwrap().1.take().expect("held take present"))
            }
            Mode::SeedLegacyMark if name == &verbs::WAKE_TAKE => {
                let mut answer = body().call(name, cx, view, input, core)?;
                let args: WakeArgs = decode(&decode::<ActInput>(input).args);
                let [Want::Put(draft)] = answer.batch.wants.as_slice() else {
                    panic!("expected single lead mark put during legacy seed");
                };
                let mark: WakeMark = decode(&draft.body);
                let legacy = old_mark_key(args.room);
                answer.batch = Batch::new()
                    .expect(legacy.clone(), Expected::Absent)
                    .put(Draft::of(legacy, kinds::WAKE_MARK, cx.place, &mark));
                Ok(answer)
            }
            _ => {
                self.set(mode);
                body().call(name, cx, view, input, core)
            }
        }
    }

    fn hook(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        body().hook(name, cx, view, point)
    }

    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        body().reads_input(verb, input)
    }
}

// ---------------------------------------------------------------------------------------------
// Test harness helpers
// ---------------------------------------------------------------------------------------------

fn at(place: Place, args: impl Serialize) -> ActInput {
    ActInput {
        place: Some(place),
        args: postcard::to_allocvec(&args).unwrap(),
        ..ActInput::default()
    }
}

fn old_mark_key(room: Id) -> RowKey {
    let mut key = conversation_row_key(room).key;
    key.extend_from_slice(b"/wake");
    RowKey::new(kinds::WAKE_MARK, key)
}

fn lead_mark_key(room: Id, lead: Id) -> RowKey {
    let mut key = old_mark_key(room).key;
    key.push(b'/');
    key.extend_from_slice(&lead.to_stored());
    RowKey::new(kinds::WAKE_MARK, key)
}

fn spent_event_key(room: Id, lead: Id, event_id: Id) -> RowKey {
    let mut key = lead_mark_key(room, lead).key;
    key.extend_from_slice(b"/event/");
    key.extend_from_slice(&event_id.to_stored());
    RowKey::new(kinds::WAKE_MARK, key)
}

fn clock_setting(world: Id) -> SettingValue {
    let limits = BTreeMap::from([
        ("gap_s".to_owned(), SettingValue::Int(30)),
        ("per_hour".to_owned(), SettingValue::Int(20)),
        ("deadline_s".to_owned(), SettingValue::Int(300)),
    ]);
    SettingValue::Map(BTreeMap::from([(
        world.to_hex(),
        SettingValue::Map(limits),
    )]))
}

struct Fixture {
    vault: Vault,
    wrapper: TalkWrapper,
    place: Place,
    room: Id,
    carrier: LetIn,
    outsider_carrier: LetIn,
    seat_a: LetIn,
    seat_b: LetIn,
    outsider_seat: LetIn,
    head: Option<Id>,
    slot: u64,
    note_seq: u64,
}

impl Fixture {
    fn open(seed_legacy: bool) -> Self {
        let wrapper = TalkWrapper::new();
        let build = Build::default()
            .with_pack(declaration(), wrapper.clone())
            .with_pack(tools_decl(), ToolsBody)
            .with_pack(notes_decl(), NotesBody)
            .with_pack(spoof_decl(), SpoofBody);
        let mut vault = Vault::open(build);
        vault.install(&declaration());
        vault.install(&tools_decl());
        vault.install(&notes_decl());
        vault.install(&spoof_decl());
        vault.never_ask_for_reversible_work();

        let world = Id::of(TEST, &[b"world-alpha"]);
        let place = Place::whole_world(world);
        let made = vault.owner_frame(MAKE_ROOM, at(place, Nothing), place);
        let room: Id = decode(&done(made, &MAKE_ROOM).0);

        // Pack jobs act under their own pack holders.
        vault.give(
            pack_holder(&TOOLS),
            None,
            &[TOOLS_EMIT, core_pack_api::decls::grant::powers::READ],
            Reach::Vault,
        );
        vault.give(pack_holder(&SPOOF), None, &[SPOOF_EMIT], Reach::Vault);

        let carrier = vault.let_in_agent("carrier-alpha", None);
        let outsider_carrier = vault.let_in_agent("carrier-outsider", None);
        for agent in [carrier, outsider_carrier] {
            vault.give(
                Holder::person(agent.person),
                None,
                &[powers::WAKE_READ, powers::WAKE_TAKE],
                Reach::At(place),
            );
            let named = (agent.person, vault.this_machine().id, None::<Id>);
            let ans = vault.owner_answer(NAME_AGENT, &named, log_place());
            vault.done_or_confirmed(ans, &NAME_AGENT);
        }

        let seat_a = vault.let_in("seat-alpha", Some(place));
        let seat_b = vault.let_in("seat-beta", Some(place));
        let outsider_seat = vault.let_in("seat-outsider", None);

        let mut fx = Self {
            vault,
            wrapper,
            place,
            room,
            carrier,
            outsider_carrier,
            seat_a,
            seat_b,
            outsider_seat,
            head: None,
            slot: 1,
            note_seq: 1,
        };
        fx.join(carrier.person.0);
        fx.join(seat_a.person.0);
        fx.join(seat_b.person.0);

        if seed_legacy {
            fx.post(None, "before upgrade", End::Complete);
            fx.wrapper.set(Mode::SeedLegacyMark);
            let took = fx.wake(verbs::WAKE_TAKE, seat_a.person.0);
            assert!(took.taken);
            fx.vault.reopen();
        }
        fx
    }

    fn join(&mut self, who: Id) {
        let add = RoomAdd {
            room: self.room,
            who,
            history: History::Full,
            role: None,
        };
        let ans = self
            .vault
            .owner_frame(ADD_TO_ROOM, at(self.place, add), self.place);
        self.vault.done_or_confirmed(ans, &ADD_TO_ROOM);
    }

    fn enroll(&mut self) {
        let ans = self
            .vault
            .set(None, keys::WAKE_CLOCK, clock_setting(self.place.world));
        self.vault.done_or_confirmed(ans, &SET);
    }

    fn clear_enrolment(&mut self) {
        let ans = self
            .vault
            .set(None, keys::WAKE_CLOCK, SettingValue::Map(BTreeMap::new()));
        self.vault.done_or_confirmed(ans, &SET);
    }

    fn note(&mut self, title: &str, tags: &[&str], text: &str, kind_field: Option<String>) -> Id {
        let origin = format!("n-{}", self.note_seq);
        self.note_seq += 1;
        let args = NoteArgs {
            origin,
            title: title.into(),
            tags: tags.iter().map(|s| (*s).to_owned()).collect(),
            text: text.into(),
            kind_field,
        };
        let ans = self.vault.owner_answer(NOTE_PUT, &args, self.place);
        decode(&done(ans, &NOTE_PUT).0)
    }

    fn resume(&mut self) -> Id {
        self.vault.machine.later(1_000);
        self.note("resumed", &["wake-pause"], "resumed by owner", None)
    }

    fn pause(&mut self) -> Id {
        self.vault.machine.later(1_000);
        self.note("paused", &["wake-pause"], "paused by owner", None)
    }

    fn post(&mut self, who: Option<LetIn>, text: &str, end: End) -> Id {
        let placing = TurnPlacing {
            room: self.room,
            thread: None,
            head: self.head,
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        };
        let args = PostArgs {
            placing,
            parts: vec![PartArgs {
                text: text.into(),
                quote: None,
            }],
            end,
            level: None,
        };
        let ans = self.vault.call(
            who.map(|w| w.key),
            verbs::TURN_POST,
            at(self.place, args),
            self.place,
        );
        let posted: Posted = decode(&done(ans, &verbs::TURN_POST).0);
        self.head = posted.head;
        posted.turn
    }

    fn next_slot(&mut self) -> u64 {
        let s = self.slot;
        self.slot += 1;
        s
    }

    /// Emit one or more events through the `tools` pack's own job; multiple specs in one call
    /// fire in the same tick at the exact same timestamp (for tie-break testing).
    fn emit_tools_batch(&mut self, specs: Vec<EventSpec>) -> Vec<Id> {
        let ids: Vec<Id> = specs.iter().map(EventSpec::expected_id).collect();
        let place = specs[0].target_place;
        let ans = self.vault.owner_answer(TOOLS_QUEUE, &specs, place);
        done(ans, &TOOLS_QUEUE);
        let receipts = self.vault.ticks(8);
        assert!(
            !receipts.is_empty(),
            "tools job must fire and write event entity"
        );
        ids
    }

    fn emit_valid(&mut self, lead: Id, tag: &[u8]) -> Id {
        self.vault.machine.later(1_000);
        let slot = self.next_slot();
        let occ = Id::of(TEST, &[b"occ", tag, &slot.to_be_bytes()]);
        let spec = EventSpec::valid(slot, self.place, self.room, lead, occ);
        self.emit_tools_batch(vec![spec])[0]
    }

    fn emit_spec(&mut self, spec: EventSpec) -> Id {
        self.vault.machine.later(1_000);
        self.emit_tools_batch(vec![spec])[0]
    }

    fn emit_direct_wrong_writer(&mut self, spec: EventSpec) -> Id {
        self.vault.machine.later(1_000);
        let place = spec.target_place;
        let ans = self.vault.owner_answer(TOOLS_DIRECT, &spec, place);
        decode(&done(ans, &TOOLS_DIRECT).0)
    }

    fn emit_spoof_job(&mut self, spec: EventSpec) {
        self.vault.machine.later(1_000);
        let place = spec.target_place;
        let ans = self.vault.owner_answer(SPOOF_QUEUE, &spec, place);
        done(ans, &SPOOF_QUEUE);
        let receipts = self.vault.ticks(8);
        assert!(!receipts.is_empty(), "spoof job must fire");
    }

    fn call_wake(&mut self, caller: &LetIn, verb: Name, lead: Id, page: Option<u32>) -> CallAnswer {
        let args = WakeArgs {
            room: self.room,
            lead,
            page,
            expect_entry: None,
        };
        self.vault.call_signed(&caller.key, verb, &args, self.place)
    }

    fn wake(&mut self, verb: Name, lead: Id) -> WakeLine {
        let ans = self.call_wake(&self.carrier.clone(), verb.clone(), lead, None);
        decode(&done(ans, &verb).0)
    }

    fn wake_marks(&mut self) -> BTreeMap<RowKey, Row> {
        let rows = self
            .vault
            .stored_rows()
            .into_iter()
            .filter(|(k, _)| k.table == kinds::WAKE_MARK)
            .collect();
        self.vault.reopen();
        rows
    }

    fn side_effect_rows(&mut self) -> BTreeMap<RowKey, Row> {
        let rows = self
            .vault
            .stored_rows()
            .into_iter()
            .filter(|(k, _)| {
                k.table == TABLE_ENTITY
                    || k.table.as_str().starts_with("conversation.")
                    || k.table.as_str() == "grant.grant"
                    || k.table.as_str().starts_with("run.")
                    || k.table.as_str().starts_with("schedule.")
            })
            .collect();
        self.vault.reopen();
        rows
    }
}

#[test]
fn piece() {
    let mut fx = Fixture::open(true);
    let a = fx.seat_a.person.0;
    let b = fx.seat_b.person.0;
    let legacy_key = old_mark_key(fx.room);
    let legacy_before = fx.wake_marks()[&legacy_key].clone();

    // 1. Unenrolled (manual) behavior: a tool event must NOT become due or be taken,
    //    while manual room posts still work normally.
    let ev_before_enroll = fx.emit_valid(a, b"before-enroll");
    let manual_read = fx.wake(verbs::WAKE_READ, a);
    assert_eq!(manual_read.line, "nothing due");
    assert!(!manual_read.taken);
    assert!(manual_read.clock.is_none());
    let manual_take = fx.wake(verbs::WAKE_TAKE, a);
    assert_eq!(manual_take.line, "nothing due");
    assert!(!manual_take.taken);
    assert!(manual_take.clock.is_none());
    assert!(
        !fx.wake_marks()
            .contains_key(&spent_event_key(fx.room, a, ev_before_enroll))
    );

    // Manual room post still wakes and takes on an unenrolled place without consuming the event.
    let manual_turn = fx.post(None, "manual room message", End::Complete);
    let manual_room_take = fx.wake(verbs::WAKE_TAKE, a);
    assert!(manual_room_take.taken);
    assert_eq!(manual_room_take.line, "taken: an answer in the room");
    assert!(manual_room_take.clock.is_none());
    assert!(
        !fx.wake_marks()
            .contains_key(&spent_event_key(fx.room, a, ev_before_enroll))
    );
    let mark_a_after_manual: WakeMark = decode(&fx.wake_marks()[&lead_mark_key(fx.room, a)].body);
    assert_eq!(mark_a_after_manual.read_on.unwrap().turn, manual_turn);

    // 2. Enroll place: paused until Owner writes `resumed` wake-pause note.
    fx.enroll();
    for verb in [verbs::WAKE_READ, verbs::WAKE_TAKE] {
        let ans = fx.wake(verb, a);
        assert_eq!(ans.line, "paused");
        assert!(!ans.taken);
        assert!(ans.clock.is_none());
    }

    // Resume enrolled place: now the unconsumed event for seat A is due!
    fx.resume();
    let ev_b1 = fx.emit_valid(b, b"seat-b-first");

    // Seat A reads its event: fixed reason + local opaque id, stable due token, clock Some.
    let read_a1 = fx.wake(verbs::WAKE_READ, a);
    let expected_reason_a1 = format!("external event {}", ev_before_enroll.to_hex());
    assert_eq!(read_a1.line, format!("due now: {expected_reason_a1}"));
    assert!(!read_a1.taken);
    let token_a1 = read_a1
        .clock
        .as_ref()
        .expect("clock present on enrolled place")
        .due_token
        .clone()
        .expect("due_token present for event");
    assert_ne!(token_a1, ev_before_enroll.to_hex());
    // Stable across repeated reads.
    let read_a1_again = fx.wake(verbs::WAKE_READ, a);
    assert_eq!(read_a1_again.line, read_a1.line);
    assert_eq!(read_a1_again.clock, read_a1.clock);

    // Seat B still has the earlier room message unread: room priority wins without consuming ev_b1.
    let room_first_b = fx.wake(verbs::WAKE_TAKE, b);
    assert!(room_first_b.taken);
    assert_eq!(room_first_b.line, "taken: an answer in the room");
    assert!(
        !fx.wake_marks()
            .contains_key(&spent_event_key(fx.room, b, ev_b1))
    );

    // Now seat B reads its own distinct signal and distinct due token.
    let read_b1 = fx.wake(verbs::WAKE_READ, b);
    let expected_reason_b1 = format!("external event {}", ev_b1.to_hex());
    assert_eq!(read_b1.line, format!("due now: {expected_reason_b1}"));
    let token_b1 = read_b1
        .clock
        .as_ref()
        .expect("clock present")
        .due_token
        .clone()
        .expect("due_token present");
    assert_ne!(token_a1, token_b1);

    // 3. Before taking A's event, post an incomplete turn and a future timer so we prove
    //    the event take does NOT jump the room cursor or overwrite timer state.
    let _incomplete = fx.post(None, "still streaming", End::Incomplete);
    let future_s = fx.vault.now() / 1_000 + 3_600;
    let future_note = fx.note(
        &format!("wake at {future_s}"),
        &["wake"],
        "the next wake's reason: future timer",
        None,
    );
    let _ = future_note;

    // Snapshot non-wake-mark rows before take to prove NO note, room post, grant, or dispatch.
    let rows_before = fx.side_effect_rows();

    // Winning take for seat A.
    let take_a1 = fx.wake(verbs::WAKE_TAKE, a);
    assert!(take_a1.taken);
    assert!(take_a1.line.starts_with("taken: "));
    assert!(take_a1.line.contains("external event"));
    assert_eq!(take_a1.line, format!("taken: {expected_reason_a1}"));
    assert_eq!(take_a1.takes, read_a1.takes + 1);
    assert_eq!(take_a1.clock, read_a1.clock);

    // Side-effect boundary: no note, room post, grant, run or schedule row changed.
    let rows_after = fx.side_effect_rows();
    assert_eq!(rows_before, rows_after);

    // Verify lead mark, spent mark, preserved cursor/timer, and untouched legacy mark.
    let marks = fx.wake_marks();
    assert_eq!(
        marks[&legacy_key], legacy_before,
        "legacy room-wide mark left byte-equal"
    );
    let lead_row_a: WakeMark = decode(&marks[&lead_mark_key(fx.room, a)].body);
    assert_eq!(lead_row_a.takes, take_a1.takes);
    assert_eq!(lead_row_a.took, vec![ev_before_enroll]);
    assert_eq!(
        lead_row_a.read_on, mark_a_after_manual.read_on,
        "room cursor not jumped"
    );
    assert_eq!(
        lead_row_a.wake, mark_a_after_manual.wake,
        "timer state not overwritten"
    );
    let spent_row_a = marks
        .get(&spent_event_key(fx.room, a, ev_before_enroll))
        .expect("spent mark written under lead key + /event/ + stored entity id");
    assert_eq!(spent_row_a.kind, kinds::WAKE_MARK);
    let spent_decoded: WakeMark = decode(&spent_row_a.body);
    assert_eq!(spent_decoded.took, vec![ev_before_enroll]);

    // 4. Reopen vault and prove separate takes per seat: A's event is spent (future timer shows),
    //    while B's event is still due and taken cleanly after reopen!
    fx.vault.reopen();
    let after_reopen_a = fx.wake(verbs::WAKE_READ, a);
    assert!(!after_reopen_a.taken);
    assert!(after_reopen_a.line.starts_with("not before "));
    assert!(after_reopen_a.clock.as_ref().unwrap().due_token.is_none());

    let take_b1 = fx.wake(verbs::WAKE_TAKE, b);
    assert!(take_b1.taken);
    assert_eq!(take_b1.line, format!("taken: {expected_reason_b1}"));
    assert_eq!(take_b1.takes, read_b1.takes + 1);
    assert_eq!(take_b1.clock, read_b1.clock);

    // Reopen again: B's event stays spent on both read and take.
    fx.vault.reopen();
    let after_reopen_b_read = fx.wake(verbs::WAKE_READ, b);
    assert!(!after_reopen_b_read.taken);
    assert!(after_reopen_b_read.line.starts_with("not before "));
    let after_reopen_b_take = fx.wake(verbs::WAKE_TAKE, b);
    assert!(!after_reopen_b_take.taken);
    assert_eq!(after_reopen_b_take.takes, take_b1.takes);

    // 5. Rotate short summary (`mark.took`) by taking the now-due timer and a room turn,
    //    then reopen and confirm spent events stay spent!
    fx.vault.machine.later(3_700_000);
    let timer_take_a = fx.wake(verbs::WAKE_TAKE, a);
    assert!(timer_take_a.taken);
    assert!(
        timer_take_a
            .line
            .starts_with("taken: the wake the lead set:")
    );
    let timer_mark_a: WakeMark = decode(&fx.wake_marks()[&lead_mark_key(fx.room, a)].body);
    assert!(timer_mark_a.wake.is_some());
    assert!(!timer_mark_a.took.contains(&ev_before_enroll));

    // Also take a room turn so summary rotates again.
    fx.post(None, "rotate summary", End::Complete);
    let turn_take_a = fx.wake(verbs::WAKE_TAKE, a);
    assert!(turn_take_a.taken);
    assert_eq!(turn_take_a.line, "taken: an answer in the room");
    fx.vault.reopen();
    let rotated_read_a = fx.wake(verbs::WAKE_READ, a);
    assert_eq!(rotated_read_a.line, "nothing due");
    let rotated_take_a = fx.wake(verbs::WAKE_TAKE, a);
    assert_eq!(rotated_take_a.line, "nothing due");
    assert!(!rotated_take_a.taken);

    // Take another event after timer was already taken: `mark.wake` stays preserved!
    let ev_a2 = fx.emit_valid(a, b"preserve-taken-timer");
    let take_a2 = fx.wake(verbs::WAKE_TAKE, a);
    assert!(take_a2.taken);
    assert_eq!(
        take_a2.line,
        format!("taken: external event {}", ev_a2.to_hex())
    );
    let mark_a2: WakeMark = decode(&fx.wake_marks()[&lead_mark_key(fx.room, a)].body);
    assert_eq!(mark_a2.wake, timer_mark_a.wake, "taken timer id preserved");
    assert_eq!(fx.wake(verbs::WAKE_READ, a).line, "nothing due");
}

#[test]
fn priority_ordering_tiebreak_and_paging() {
    let mut fx = Fixture::open(false);
    fx.enroll();
    fx.resume();
    let a = fx.seat_a.person.0;

    // Clear any initial state; add 40 unrelated noise notes to prove no all-vault scan.
    for i in 0..40 {
        fx.note(&format!("noise {i}"), &["misc"], "unrelated", None);
    }

    // 1. Room turn priority: room turn wins and does NOT consume the waiting event.
    let ev_prio_room = fx.emit_valid(a, b"prio-room");
    fx.post(None, "room answer first", End::Complete);
    let t1 = fx.wake(verbs::WAKE_TAKE, a);
    assert!(t1.taken);
    assert_eq!(t1.line, "taken: an answer in the room");
    assert!(
        !fx.wake_marks()
            .contains_key(&spent_event_key(fx.room, a, ev_prio_room))
    );
    let t2 = fx.wake(verbs::WAKE_TAKE, a);
    assert!(t2.taken);
    assert_eq!(
        t2.line,
        format!("taken: external event {}", ev_prio_room.to_hex())
    );

    // 2. Ordinary wake timer priority: due wake note wins and does NOT consume the event.
    let ev_prio_timer = fx.emit_valid(a, b"prio-timer");
    let past_s = fx.vault.now() / 1_000 - 10;
    fx.note(
        &format!("wake at {past_s}"),
        &["wake"],
        "the next wake's reason: due timer first",
        None,
    );
    let t3 = fx.wake(verbs::WAKE_TAKE, a);
    assert!(t3.taken);
    assert_eq!(t3.line, "taken: the wake the lead set: due timer first");
    assert!(
        !fx.wake_marks()
            .contains_key(&spent_event_key(fx.room, a, ev_prio_timer))
    );
    let t4 = fx.wake(verbs::WAKE_TAKE, a);
    assert!(t4.taken);
    assert_eq!(
        t4.line,
        format!("taken: external event {}", ev_prio_timer.to_hex())
    );

    // 3. Newest first across distinct timestamps, and paging past already-consumed entries.
    let ev_old = fx.emit_valid(a, b"order-old");
    let ev_mid = fx.emit_valid(a, b"order-mid");
    let ev_new = fx.emit_valid(a, b"order-new");
    let read_top = fx.wake(verbs::WAKE_READ, a);
    assert_eq!(
        read_top.line,
        format!("due now: external event {}", ev_new.to_hex())
    );
    // Bounded row read: never scanned the 40 unrelated noise notes!
    assert!(
        read_top.rows < 15,
        "expected facet read, got {} rows",
        read_top.rows
    );

    for expected in [ev_new, ev_mid, ev_old] {
        let taken = fx.wake(verbs::WAKE_TAKE, a);
        assert!(taken.taken);
        assert_eq!(
            taken.line,
            format!("taken: external event {}", expected.to_hex())
        );
    }
    assert_eq!(fx.wake(verbs::WAKE_READ, a).line, "nothing due");

    // 4. Same-timestamp tie-break: smaller indexed key (EntityId) wins first, then larger.
    fx.vault.machine.later(5_000);
    let s1 = fx.next_slot();
    let s2 = fx.next_slot();
    let spec1 = EventSpec::valid(s1, fx.place, fx.room, a, Id::of(TEST, &[b"tie-1"]));
    let spec2 = EventSpec::valid(s2, fx.place, fx.room, a, Id::of(TEST, &[b"tie-2"]));
    let ids = fx.emit_tools_batch(vec![spec1, spec2]);
    let (smaller, larger) = if ids[0] < ids[1] {
        (ids[0], ids[1])
    } else {
        (ids[1], ids[0])
    };
    let tie1 = fx.wake(verbs::WAKE_TAKE, a);
    assert!(tie1.taken);
    assert_eq!(
        tie1.line,
        format!("taken: external event {}", smaller.to_hex())
    );
    let tie2 = fx.wake(verbs::WAKE_TAKE, a);
    assert!(tie2.taken);
    assert_eq!(
        tie2.line,
        format!("taken: external event {}", larger.to_hex())
    );
    assert_eq!(fx.wake(verbs::WAKE_READ, a).line, "nothing due");

    // 5. Paging past many already-consumed events to reach one older unconsumed event.
    let older_unconsumed = fx.emit_valid(a, b"deep-unconsumed");
    for i in 0..10u64 {
        let newer = fx.emit_valid(a, &format!("consumed-top-{i}").into_bytes());
        let took = fx.wake(verbs::WAKE_TAKE, a);
        assert!(took.taken);
        assert_eq!(
            took.line,
            format!("taken: external event {}", newer.to_hex())
        );
    }
    let deep_read: WakeLine = decode(
        &done(
            fx.call_wake(&fx.carrier.clone(), verbs::WAKE_READ, a, Some(1)),
            &verbs::WAKE_READ,
        )
        .0,
    );
    assert_eq!(
        deep_read.line,
        format!("due now: external event {}", older_unconsumed.to_hex())
    );
    let deep_take: WakeLine = decode(
        &done(
            fx.call_wake(&fx.carrier.clone(), verbs::WAKE_TAKE, a, Some(1)),
            &verbs::WAKE_TAKE,
        )
        .0,
    );
    assert!(deep_take.taken);
    assert_eq!(
        deep_take.line,
        format!("taken: external event {}", older_unconsumed.to_hex())
    );
    assert_eq!(fx.wake(verbs::WAKE_READ, a).line, "nothing due");
}

#[test]
fn verification_rejections_pause_and_payload_isolation() {
    let mut fx = Fixture::open(false);
    fx.enroll();
    fx.resume();
    let a = fx.seat_a.person.0;
    let outsider = fx.outsider_seat.person.0;
    let facet_a = format!("tools-event/{}/{}", fx.room.to_hex(), a.to_hex());

    // 1. Non-member seat: valid event for `outsider` is ignored.
    fx.emit_valid(outsider, b"non-member-lead");
    assert_eq!(fx.wake(verbs::WAKE_READ, outsider).line, "nothing due");
    assert!(!fx.wake(verbs::WAKE_TAKE, outsider).taken);

    // 2. Wrong place (narrower place inside enrolled world): ignored!
    let narrow_place = Place {
        relationship: Axis::One(Id::of(TEST, &[b"narrow-rel"])),
        ..fx.place
    };
    let slot = fx.next_slot();
    let occ_narrow = Id::of(TEST, &[b"narrow-occ"]);
    fx.emit_spec(EventSpec::valid(slot, narrow_place, fx.room, a, occ_narrow));
    assert_eq!(fx.wake(verbs::WAKE_READ, a).line, "nothing due");

    // 3. Wrong kind (note entity filed in the same facet): ignored!
    fx.note("spoofed note", &[], "secret payload", Some(facet_a.clone()));
    assert_eq!(fx.wake(verbs::WAKE_READ, a).line, "nothing due");

    // 4. Wrong kind & pack (`spoof` pack job writing `spoof.event_wake` in the same facet): ignored!
    let slot = fx.next_slot();
    fx.emit_spoof_job(EventSpec::valid(
        slot,
        fx.place,
        fx.room,
        a,
        Id::of(TEST, &[b"spoof-occ"]),
    ));
    assert_eq!(fx.wake(verbs::WAKE_READ, a).line, "nothing due");

    // 5. Wrong writer (Owner calls `tools.direct_write` -> `stamp.who` is Owner, not `tools` pack): ignored!
    let slot = fx.next_slot();
    fx.emit_direct_wrong_writer(EventSpec::valid(
        slot,
        fx.place,
        fx.room,
        a,
        Id::of(TEST, &[b"owner-direct"]),
    ));
    assert_eq!(fx.wake(verbs::WAKE_READ, a).line, "nothing due");

    // 6. Forged origin (origin bytes do not match `(place, room, lead, occurrence)`): ignored!
    let slot = fx.next_slot();
    let mut bad_origin = EventSpec::valid(slot, fx.place, fx.room, a, Id::of(TEST, &[b"bad-orig"]));
    bad_origin.origin_override = Some(
        postcard::to_allocvec(&(fx.place, fx.room, fx.seat_b.person.0, bad_origin.occurrence))
            .unwrap(),
    );
    fx.emit_spec(bad_origin);
    assert_eq!(fx.wake(verbs::WAKE_READ, a).line, "nothing due");

    // 7. Non-canonical uppercase occurrence hex: ignored!
    let slot = fx.next_slot();
    let occ_upper = Id::of(TEST, &[b"upper-occ"]);
    let mut bad_hex = EventSpec::valid(slot, fx.place, fx.room, a, occ_upper);
    bad_hex.occurrence_override = Some(occ_upper.to_hex().to_ascii_uppercase());
    fx.emit_spec(bad_hex);
    assert_eq!(fx.wake(verbs::WAKE_READ, a).line, "nothing due");

    // 8. Eligible signal with untrusted label/extra field: accepted with ONLY fixed reason + local
    //    opaque id (never untrusted text, occurrence, room, or lead).
    let slot = fx.next_slot();
    let valid_occ = Id::of(TEST, &[b"valid-after-rejects"]);
    let mut custom = EventSpec::valid(slot, fx.place, fx.room, a, valid_occ);
    custom.label = "UNTRUSTED_LABEL_MUST_NOT_LEAK".into();
    custom.extra_field = Some(("payload".into(), "UNTRUSTED_FIELD_MUST_NOT_LEAK".into()));
    let valid_id = fx.emit_spec(custom);

    // A carrier with no room or place sight cannot see the private resume note and stays paused.
    let outsider_read: WakeLine = decode(
        &done(
            fx.call_wake(&fx.outsider_carrier.clone(), verbs::WAKE_READ, a, None),
            &verbs::WAKE_READ,
        )
        .0,
    );
    assert_eq!(outsider_read.line, "paused");

    // 10. Pause blocks read and take without consuming the event; resume restores it.
    fx.pause();
    let paused_read = fx.wake(verbs::WAKE_READ, a);
    assert_eq!(paused_read.line, "paused");
    assert!(!paused_read.taken);
    let paused_take = fx.wake(verbs::WAKE_TAKE, a);
    assert_eq!(paused_take.line, "paused");
    assert!(!paused_take.taken);

    fx.resume();
    let read = fx.wake(verbs::WAKE_READ, a);
    assert_eq!(
        read.line,
        format!("due now: external event {}", valid_id.to_hex())
    );
    assert!(!read.line.contains(&valid_occ.to_hex()));
    assert!(!read.line.contains("UNTRUSTED"));
    let take = fx.wake(verbs::WAKE_TAKE, a);
    assert!(take.taken);
    assert_eq!(
        take.line,
        format!("taken: external event {}", valid_id.to_hex())
    );
    assert!(!take.line.contains(&valid_occ.to_hex()));
    assert!(!take.line.contains("UNTRUSTED"));

    // 11. Clearing enrolment returns to manual mode: new tool event is ignored.
    fx.clear_enrolment();
    fx.emit_valid(a, b"after-unenroll");
    let un_read = fx.wake(verbs::WAKE_READ, a);
    assert_eq!(un_read.line, "nothing due");
    assert!(un_read.clock.is_none());
    let un_take = fx.wake(verbs::WAKE_TAKE, a);
    assert_eq!(un_take.line, "nothing due");
    assert!(!un_take.taken);
}

#[test]
fn concurrent_take_and_source_version_recheck() {
    let mut fx = Fixture::open(false);
    fx.enroll();
    fx.resume();
    let a = fx.seat_a.person.0;

    // 1. Concurrent double-take race: hold first take, commit second take, replay held take -> refused!
    let ev1 = fx.emit_valid(a, b"race-double-take");
    let ev1_key = RowKey::by_id(TABLE_ENTITY, ev1);
    fx.wrapper.set(Mode::HoldNextTake);
    let held = fx.call_wake(&fx.carrier.clone(), verbs::WAKE_TAKE, a, None);
    assert!(
        matches!(held, CallAnswer::Refused { ref refusal, .. } if refusal.word == words::NOT_BUILT),
        "expected held refusal, got {held:?}"
    );
    // Inspect batch expectations on the held take: lead mark, spent mark (Absent), and source version!
    let batch = fx.wrapper.held_batch().expect("held batch");
    assert!(
        batch
            .expects
            .iter()
            .any(|e| { e.key == spent_event_key(fx.room, a, ev1) && e.is == Expected::Absent })
    );
    assert!(
        batch
            .expects
            .iter()
            .any(|e| { e.key == ev1_key && matches!(e.is, Expected::Version(_)) })
    );

    let winner = fx.wake(verbs::WAKE_TAKE, a);
    assert!(winner.taken);
    assert_eq!(winner.takes, 1);

    fx.wrapper.set(Mode::CommitHeldTake {
        read_source: Some(ev1_key.clone()),
    });
    let loser = fx.call_wake(&fx.carrier.clone(), verbs::WAKE_TAKE, a, None);
    assert!(
        matches!(loser, CallAnswer::Refused { .. }),
        "stale racing take must be refused, got {loser:?}"
    );
    assert_eq!(fx.wake(verbs::WAKE_READ, a).takes, 1);

    // 2. Source version changed between read and commit: rewrite same entity via `tools` job,
    //    then replay held take -> refused, and fresh take succeeds!
    let slot_v1 = fx.next_slot();
    let occ_ver = Id::of(TEST, &[b"source-version-occ"]);
    let spec_v1 = EventSpec::valid(slot_v1, fx.place, fx.room, a, occ_ver);
    let ev2 = fx.emit_spec(spec_v1);
    let ev2_key = RowKey::by_id(TABLE_ENTITY, ev2);

    fx.wrapper.set(Mode::HoldNextTake);
    let held_v1 = fx.call_wake(&fx.carrier.clone(), verbs::WAKE_TAKE, a, None);
    assert!(matches!(
        held_v1,
        CallAnswer::Refused { ref refusal, .. } if refusal.word == words::NOT_BUILT
    ));

    // Rewrite the same entity (same origin -> same EntityId, new row version!) via `tools` job.
    let slot_v2 = fx.next_slot();
    let spec_v2 = EventSpec::valid(slot_v2, fx.place, fx.room, a, occ_ver);
    let ev2_rewritten = fx.emit_spec(spec_v2);
    assert_eq!(ev2_rewritten, ev2, "same origin rewrites same entity row");

    // Replaying the take built against v1 must fail because the source row version changed!
    fx.wrapper.set(Mode::CommitHeldTake {
        read_source: Some(ev2_key),
    });
    let stale_source = fx.call_wake(&fx.carrier.clone(), verbs::WAKE_TAKE, a, None);
    assert!(
        matches!(stale_source, CallAnswer::Refused { .. }),
        "take against stale source version must be refused, got {stale_source:?}"
    );
    assert!(
        !fx.wake_marks()
            .contains_key(&spent_event_key(fx.room, a, ev2))
    );
    assert_eq!(fx.wake(verbs::WAKE_READ, a).takes, 1);

    // Fresh take against v2 succeeds cleanly!
    let fresh = fx.wake(verbs::WAKE_TAKE, a);
    assert!(fresh.taken);
    assert_eq!(
        fresh.line,
        format!("taken: external event {}", ev2.to_hex())
    );
    assert_eq!(fresh.takes, 2);
}
