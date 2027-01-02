//! A rooted vault with Talk, Notes and the real Gate. Steps can simulate
//! a race or a previous version's rows at a single call.
#![allow(dead_code)]

use core_gate::core_body::part_a::scope::{
    ADD_TO_ROOM, History, REMOVE_FROM_ROOM, RoomAdd, RoomMember,
};
use core_gate::types::CallAnswer;
pub use core_pack_api::base::fingerprint::{Id, Purpose};
pub use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::{Holder, Reach, roles};
use core_pack_api::decls::setting::Value as Setting;
use core_pack_api::rows::memory::Source;
pub use core_pack_api::rows::scope::{Axis, Moment, Place, level};
pub use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActInput, Answer, Declaration, PlaceFrom};
use core_secret::KeyHandle;
use pack_talk::forms::*;
use pack_talk::placed::Win;
use pack_talk::{keys, powers, verbs};
use proofs_host::Steered;
pub use proofs_host::{Build, LetIn, Steps, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// Who calls: a person's key, or the Owner (`None`).
pub type Who = Option<KeyHandle>;

pub fn id(name: &str) -> Id {
    Id::of(Purpose::new("talk.laboratory"), &[name.as_bytes()])
}

pub fn world(name: &str) -> Place {
    Place::whole_world(id(name))
}

pub fn inside(world: Place, name: &str) -> Place {
    Place {
        relationship: Axis::One(id(name)),
        ..world
    }
}

pub fn raw<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

pub fn setting(value: &Value) -> Setting {
    match value {
        Value::Bool(on) => Setting::Bool(*on),
        Value::Number(n) => Setting::Int(n.as_i64().unwrap()),
        Value::String(text) => Setting::Text(text.clone()),
        Value::Array(items) => Setting::List(items.iter().map(setting).collect()),
        Value::Object(of) => {
            Setting::Map(of.iter().map(|(k, v)| (k.clone(), setting(v))).collect())
        }
        Value::Null => Setting::Absent,
    }
}

pub fn of_json<T: DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}

pub fn word(answer: CallAnswer) -> Name {
    proofs_host::refused(answer).word
}

pub fn under(table: Name, room: Id, suffix: &str) -> RowKey {
    let mut key = pack_talk::kept_forms::conversation_row_key(room).key;
    key.extend_from_slice(suffix.as_bytes());
    RowKey::new(table, key)
}

pub fn placing(room: Id, head: Option<Id>) -> TurnPlacing {
    TurnPlacing {
        room,
        thread: None,
        head,
        answers: None,
        addressed: Vec::new(),
        once_for: None,
        continues: None,
        regenerates: None,
        started_session: None,
    }
}

pub fn continuing(placing: TurnPlacing, turn: Id) -> TurnPlacing {
    TurnPlacing {
        continues: Some(turn),
        ..placing
    }
}

pub fn make_again(room: Id, turn: Id) -> AskAgainArgs {
    AskAgainArgs {
        room,
        ask: AskAgain {
            turn,
            how: AskHow::MakeAgain,
        },
    }
}

pub fn room_args(room: Id) -> ReadRoomArgs {
    ReadRoomArgs {
        room,
        after: None,
        rows: None,
        order: None,
        limit: None,
    }
}

pub fn turn_args(room: Id, turn: Id) -> ReadTurnArgs {
    ReadTurnArgs { room, turn }
}

pub fn head_move_args(room: Id, from: Option<Id>, to: Id) -> HeadMoveArgs {
    HeadMoveArgs { room, from, to }
}

pub fn quote_of(message: Id, start: u32, end: u32) -> QuoteArgs {
    QuoteArgs {
        message,
        start,
        end,
    }
}

pub fn carry_args(room: Id, ask: Id, text: &str) -> CarryArgs {
    CarryArgs {
        room,
        ask,
        text: text.into(),
    }
}

pub fn turn(placing: TurnPlacing, text: &str) -> PostArgs {
    multipart(placing, &[text])
}

pub fn multipart(placing: TurnPlacing, texts: &[&str]) -> PostArgs {
    let parts = texts
        .iter()
        .map(|text| PartArgs {
            text: (*text).into(),
            quote: None,
        })
        .collect();
    PostArgs {
        placing,
        parts,
        end: End::Complete,
        level: None,
    }
}

pub fn half(placing: TurnPlacing, text: &str) -> PostArgs {
    PostArgs {
        end: End::Incomplete,
        ..turn(placing, text)
    }
}

/// The same turn, stored as restricted, as every later turn of its room then is.
pub fn restricted(placing: TurnPlacing, text: &str) -> PostArgs {
    PostArgs {
        level: Some(level::RESTRICTED),
        ..turn(placing, text)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    pub id: Id,
    pub place: Place,
}

pub struct Lab {
    pub vault: Vault,
    pub owner: Id,
    pub room: Room,

    pub steps: Steps,
    heads: BTreeMap<Id, Id>,
}

impl Lab {
    pub fn open() -> Lab {
        Lab::with(pack_talk::declaration(), Build::default())
    }

    /// Tests may supply older declarations or replace Notes.
    pub fn with(talk: Declaration, more: Build) -> Lab {
        let steps = Steps::default();
        let steered = Steered::pinned(talk.pin(), pack_talk::body(), steps.clone());
        let mut build = more.with_pack(talk, steered);
        let notes = pack_notes::declaration();
        if build.compiled.iter().all(|pack| pack.name != notes.name) {
            build = build.with_pack(notes, pack_notes::body());
        }
        let mut compiled = build.compiled.clone();
        let mut vault = Vault::open(build);
        // Other packs can request Talk powers during installation.
        compiled.sort_by_key(|pack| pack.name != pack_talk::PACK);
        for pack in &compiled {
            vault.install(pack);
        }
        vault.never_ask_for_reversible_work();
        let owner = vault.owner_person().0;
        let place = world("home");
        let room = Room {
            id: vault.make_room(place, &[]),
            place,
        };
        Lab {
            vault,
            owner,
            room,
            steps,
            heads: BTreeMap::new(),
        }
    }

    /// Replace the compiled declaration only. Until acceptance the installed body stays pinned.
    pub fn link(&mut self, decl: Declaration) {
        let slot = self
            .vault
            .build
            .compiled
            .iter_mut()
            .find(|old| old.name == decl.name)
            .expect("installed pack");
        *slot = decl;
    }

    /// New rows that no verb of this build writes, put by a post of the Owner's.
    pub fn plant(&mut self, rows: Vec<Draft>) {
        let new =
            |batch: Batch, row: Draft| batch.expect(row.key.clone(), Expected::Absent).put(row);
        let batch = rows.into_iter().fold(Batch::new(), new);
        self.steps.next(verbs::TURN_POST, move |_| {
            Ok(Answer {
                batch,
                ..Answer::default()
            })
        });
        let post = turn(placing(self.room.id, None), "");
        done(self.call(None, verbs::TURN_POST, &post), &verbs::TURN_POST);
    }

    pub fn call<T: Serialize>(&mut self, who: Who, verb: Name, args: &T) -> CallAnswer {
        self.call_at(self.room.place, who, verb, args)
    }

    pub fn call_at<T: Serialize>(
        &mut self,
        at: Place,
        who: Who,
        verb: Name,
        args: &T,
    ) -> CallAnswer {
        self.call_raw(at, who, verb, raw(args))
    }

    /// A call with its arguments' bytes: the frame names the place when the verb reads it there.
    pub fn call_raw(&mut self, at: Place, who: Who, verb: Name, args: Vec<u8>) -> CallAnswer {
        let mut declared = self.vault.build.compiled.iter().flat_map(|d| &d.verbs);
        let placed = declared.any(|v| v.name == verb && v.place == PlaceFrom::Input);
        let frame = ActInput {
            place: placed.then_some(at),
            args,
            ..ActInput::default()
        };
        self.vault.call(who, verb, frame, at)
    }

    pub fn through_pack(&mut self, verb: Name, args: &impl Serialize) -> Vec<u8> {
        use proofs_host::{
            calling_pack::{CALL, args_for},
            openings::at,
        };
        let place = self.room.place;
        let request = args_for(&verb, &at(place, args));
        done(self.call_raw(place, None, CALL, request), &CALL).0
    }

    pub fn done<O: DeserializeOwned>(&mut self, who: Who, verb: Name, args: &impl Serialize) -> O {
        self.done_at(self.room.place, who, verb, args)
    }

    pub fn done_at<O: DeserializeOwned>(
        &mut self,
        at: Place,
        who: Who,
        verb: Name,
        args: &impl Serialize,
    ) -> O {
        decode(&done(self.call_at(at, who, verb.clone(), args), &verb).0)
    }

    pub fn refused<T: Serialize>(&mut self, who: Who, verb: Name, args: &T) -> Name {
        word(self.call(who, verb, args))
    }

    #[track_caller]
    pub fn assert_refused(&mut self, who: Who, verb: Name, args: &impl Serialize, expected: Name) {
        let refusal = proofs_host::refused(self.call(who, verb.clone(), args));
        assert_eq!(refusal.word, expected, "{verb}: {refusal}");
    }

    /// Settle any confirmation prompted by a place-bound core verb.
    pub fn owner_placed(&mut self, verb: Name, at: Place, args: &impl Serialize) -> Vec<u8> {
        let answer = self.vault.call_at(None, verb, args, at);
        self.vault.settled(answer).unwrap().0
    }

    pub fn make_room(&mut self, place: Place) -> Room {
        let id = self.vault.make_room(place, &[]);
        Room { id, place }
    }

    pub fn enter(&mut self, room: Room) -> Room {
        std::mem::replace(&mut self.room, room)
    }

    pub fn join_with(&mut self, who: Id, history: History) {
        let room = self.room;
        let add = RoomAdd {
            room: room.id,
            who,
            history,
            role: None,
        };
        self.owner_placed(ADD_TO_ROOM, room.place, &add);
    }

    pub fn join(&mut self, who: LetIn) {
        self.join_with(who.person.0, History::Full);
    }

    pub fn leave(&mut self, who: LetIn) {
        let room = self.room;
        let out = RoomMember {
            room: room.id,
            who: who.person.0,
        };
        self.owner_placed(REMOVE_FROM_ROOM, room.place, &out);
    }

    /// An agent named on this machine, a member at the room's place and in the room.
    pub fn lead(&mut self, label: &str) -> LetIn {
        let lead = self.vault.let_in_agent(label, Some(self.room.place));
        self.vault.name_agent(lead.person);
        self.join(lead);
        lead
    }

    /// An agent with no role, named on this machine and in the room, with these powers at its place.
    pub fn agent(&mut self, label: &str, powers: &[Name]) -> LetIn {
        let agent = self.vault.agent(label);
        self.join(agent);
        self.allow(agent, powers);
        agent
    }

    /// An agent that carries the room: it reads and takes the wake, reads the asks and carries answers.
    pub fn carrier(&mut self, label: &str) -> LetIn {
        use powers::*;
        self.agent(
            label,
            &[WAKE_READ, WAKE_TAKE, PLACE_ASKS, JOB_END, CARRY_ANSWER],
        )
    }

    pub fn person(&mut self, label: &str) -> LetIn {
        let person = self.vault.let_in(label, Some(self.room.place));
        self.join(person);
        person
    }

    pub fn grant_membership(&mut self, who: LetIn, at: Place) {
        self.vault.give(
            Holder::person(who.person),
            Some(roles::MEMBER),
            &[],
            Reach::At(at),
        );
    }

    pub fn grant(&mut self, who: LetIn, powers: &[Name], reach: Reach) {
        self.vault
            .give(Holder::person(who.person), None, powers, reach);
    }

    pub fn allow(&mut self, who: LetIn, powers: &[Name]) {
        if !powers.is_empty() {
            self.grant(who, powers, Reach::At(self.room.place));
        }
    }

    pub fn set(&mut self, key: Name, value: Value) {
        self.vault.put_setting(key, setting(&value));
    }

    pub fn head(&self) -> Option<Id> {
        self.heads.get(&self.room.id).copied()
    }

    pub fn to(&self, people: &[Id]) -> TurnPlacing {
        TurnPlacing {
            addressed: people.iter().copied().map(Addressed::Person).collect(),
            ..placing(self.room.id, self.head())
        }
    }

    pub fn answering(&self, asked: &Posted, people: &[Id]) -> TurnPlacing {
        TurnPlacing {
            answers: asked.messages.last().copied(),
            ..self.to(people)
        }
    }

    pub fn say(&mut self, who: Who, text: &str) -> Posted {
        self.post(who, self.to(&[]), text)
    }

    pub fn post(&mut self, who: Who, placing: TurnPlacing, text: &str) -> Posted {
        self.post_with(who, verbs::TURN_POST, &turn(placing, text))
    }

    pub fn post_with(&mut self, who: Who, verb: Name, args: &impl Serialize) -> Posted {
        let posted: Posted = self.done(who, verb, args);
        if let Some(head) = posted.head {
            self.heads.insert(self.room.id, head);
        }
        posted
    }

    pub fn job_end(&mut self, who: Who, text: &str) -> Posted {
        let args = turn(placing(self.room.id, None), text);
        self.post_with(who, verbs::TURN_JOB_END, &args)
    }

    pub fn page(&mut self, who: Who) -> RoomPage {
        self.done(who, verbs::READ_ROOM, &room_args(self.room.id))
    }

    pub fn erase_turn(&mut self, turn: Id) {
        let key = pack_talk::kept_forms::turn_row_key(self.room.id, turn);
        self.vault.erase(&key, self.room.place);
    }

    pub fn read_turn(&mut self, who: Who, turn: Id) -> RelayTurnRead {
        let room = self.room.id;
        self.done(who, verbs::READ_TURN, &turn_args(room, turn))
    }

    pub fn note(&mut self, who: Who, title: &str, tags: &[&str], text: &str) -> Id {
        let args = pack_notes::forms::CreateArgs {
            kind: "observation".into(),
            title: title.into(),
            text: text.into(),
            tags: tags.iter().map(|tag| tag.to_string()).collect(),
            about: Vec::new(),
            overrides: Default::default(),
            source: Some(Source::Observed),
            written_from: Vec::new(),
            origin: None,
        };
        let made: pack_notes::forms::Created = self.done(who, pack_notes::verbs::CREATE, &args);
        made.note
    }

    /// The Owner's word `paused` or `resumed` on the wakes of the place; anyone else's is a lookalike.
    pub fn say_wakes(&mut self, who: Who, title: &str) -> Id {
        self.vault.machine.later(1_000);
        self.note(who, title, &["wake-pause"], "his word on the wakes")
    }

    pub fn enrol(&mut self, gap_s: u64, per_hour: u64) {
        let world = self.room.place.world.to_hex();
        let limits = json!({"gap_s": gap_s, "per_hour": per_hour, "deadline_s": 300});
        self.set(keys::WAKE_CLOCK, json!({ (world): limits }));
    }

    pub fn wake_args(&self, lead: Id) -> WakeArgs {
        WakeArgs {
            room: self.room.id,
            lead,
            page: None,
            expect_entry: None,
            filter: None,
        }
    }

    pub fn wake(&mut self, who: Who, lead: Id) -> WakeLine {
        self.done(who, verbs::WAKE_READ, &self.wake_args(lead))
    }

    pub fn take(&mut self, who: Who, lead: Id) -> WakeLine {
        self.done(who, verbs::WAKE_TAKE, &self.wake_args(lead))
    }

    pub fn mail_args(
        &self,
        binding: Id,
        after: Option<&str>,
        page: Option<&str>,
        rows: u32,
    ) -> RelayReadArgs {
        RelayReadArgs {
            binding,
            room: self.room.id,
            after: after.map(Into::into),
            page: page.map(Into::into),
            rows: Some(rows),
        }
    }

    pub fn mail(&mut self, relay: LetIn, binding: Id, after: Option<&str>) -> RelayRead {
        let args = self.mail_args(binding, after, None, 32);
        self.done(Some(relay.key), verbs::RELAY_READ, &args)
    }

    pub fn mail_texts(&mut self, relay: LetIn, binding: Id) -> Vec<String> {
        let page = self.mail(relay, binding, None);
        said(&page)
            .into_iter()
            .map(|(_, text)| text.to_owned())
            .collect()
    }

    /// What the relay's words, press and stop share: the binding, the room and the event they carry (`more` beside it).
    pub fn event(&self, binding: Id, route: &str, event: &str, more: Value) -> Value {
        let source = json!({"route": route, "id": event, "at": 123});
        let mut args = json!({"binding": binding, "room": self.room.id, "source": source});
        let fields = args.as_object_mut().unwrap();
        fields.extend(more.as_object().unwrap().clone());
        args
    }

    pub fn press(
        &mut self,
        relay: LetIn,
        seat: (Id, &str),
        event: &str,
        ask: &Posted,
        option: &str,
    ) -> CallAnswer {
        let more = json!({"ask": ask.turn, "option": option});
        let args: RelayPressArgs = of_json(self.event(seat.0, seat.1, event, more));
        self.call(Some(relay.key), verbs::RELAY_PRESS, &args)
    }

    /// The lead's card of two options, `blue` and `r-2`, for `owner`.
    pub fn card(&mut self, lead: LetIn, owner: Id, what: &str) -> Posted {
        let args = card_args(self.room.id, owner, what);
        self.post_with_choice(lead, &args)
    }

    pub fn post_with_choice(&mut self, lead: LetIn, args: &ChoiceArgs) -> Posted {
        let posted: Posted = self.done(Some(lead.key), verbs::TURN_CHOICE, args);
        self.heads.insert(self.room.id, posted.turn);
        posted
    }

    pub fn rows(&mut self, table: &Name) -> BTreeMap<RowKey, Row> {
        let mut rows = self.vault.host().gate().store_snapshot().scan(table, &[]);
        rows.retain(|(_, row)| !row.body.is_empty());
        let keyed = |(key, row)| (RowKey::new(table.clone(), key), row);
        rows.into_iter().map(keyed).collect()
    }
}

pub fn card_args(room: Id, owner: Id, what: &str) -> ChoiceArgs {
    let option = |id: &str, then: &str| ChoiceOption {
        id: id.into(),
        then: then.into(),
    };
    ChoiceArgs {
        room,
        owner,
        what: what.into(),
        options: vec![option("blue", "Hold"), option("r-2", "Ship r-2 tonight")],
        rec: Some(ChoiceRec {
            option: "blue".into(),
            why: "Less risk".into(),
        }),
    }
}

pub fn said(page: &RelayRead) -> Vec<(&str, &str)> {
    let item = |item| match item {
        &RelayItem::Ask { ref text, .. } => ("ask", text.as_str()),
        RelayItem::Text { text, .. } => ("text", text.as_str()),
        RelayItem::Choice { what, .. } => ("card", what.as_str()),
    };
    page.items.iter().map(item).collect()
}

pub fn filter(gate: WakeGate, admit: &[Id]) -> WakeFilter {
    WakeFilter {
        gate,
        admit: admit.to_vec(),
    }
}

pub fn win(name: impl std::fmt::Display) -> Win {
    let [order, key, machine, generation, session] =
        ["order", "key", "machine", "generation", "session"].map(|of| id(&format!("{name} {of}")));
    Win {
        order,
        key,
        machine,
        generation,
        session,
    }
}
