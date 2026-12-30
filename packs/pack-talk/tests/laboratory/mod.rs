//! What the tests of talk share: a rooted vault with talk and notes in force, a room of the Owner's, and the people in
//! it (a lead, a peer, a carrier, a relay), each with a key of their own. Every row is written through a verb and the
//! real Gate; [`Lab::steps`] alone changes what talk's body answers once, for a race or a row of an earlier build.
#![allow(dead_code)]

pub mod entity_writer;

use core_gate::core_body::part_a::scope::{
    ADD_TO_ROOM, History, MAKE_ROOM, Nothing, REMOVE_FROM_ROOM, RoomAdd, RoomMember,
};
use core_gate::types::CallAnswer;
pub use core_pack_api::base::fingerprint::{Id, Purpose};
pub use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{GrantKind, Holder, Reach};
use core_pack_api::decls::setting::Value as Setting;
use core_pack_api::rows::memory::Source;
pub use core_pack_api::rows::scope::{Axis, Moment, Place, level};
pub use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{ActInput, Answer, Declaration, PlaceFrom};
use core_secret::KeyHandle;
use pack_talk::forms::*;
use pack_talk::kept_forms::{turn_body, turn_row_key};
use pack_talk::{keys, kinds, powers, verbs};
use proofs_host::Steered;
pub use proofs_host::{Build, KEPT_ASIDE, LetIn, Steps, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Who calls: a person's key, or the Owner (`None`).
pub type Who = Option<KeyHandle>;

pub fn id(name: &str) -> Id {
    Id::of(Purpose::new("talk.laboratory"), &[name.as_bytes()])
}

/// A world of its own.
pub fn world(name: &str) -> Place {
    Place::whole_world(id(name))
}

/// A place inside `world`.
pub fn inside(world: Place, name: &str) -> Place {
    Place {
        relationship: Axis::One(id(name)),
        ..world
    }
}

pub fn raw<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap()
}

/// A Setting's value from plain JSON.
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

/// A verb's arguments from the JSON a door is given.
pub fn of_json<T: DeserializeOwned>(value: Value) -> T {
    serde_json::from_value(value).unwrap()
}

/// The word of a call that must be refused.
pub fn word(answer: CallAnswer) -> Name {
    proofs_host::refused(answer).word
}

pub fn texts(page: &RoomPage) -> Vec<&str> {
    let messages = page.turns.iter().flat_map(|turn| &turn.messages);
    messages.filter_map(|m| m.text.as_deref()).collect()
}

/// A placing on the trunk of `room` that names nothing else.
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

/// A finished turn of one part.
pub fn turn(placing: TurnPlacing, text: &str) -> PostArgs {
    PostArgs {
        placing,
        parts: vec![PartArgs {
            text: text.into(),
            quote: None,
        }],
        end: End::Complete,
        level: None,
    }
}

/// The same turn, not finished.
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

/// The vault, its Owner, and the room the calls are made in.
pub struct Lab {
    pub vault: Vault,
    pub owner: Id,
    pub room: Room,
    /// What talk's body does at one next call instead of its own work alone.
    pub steps: Steps,
    heads: BTreeMap<Id, Id>,
}

impl Lab {
    pub fn open() -> Lab {
        Lab::with(pack_talk::declaration(), Build::default())
    }

    /// With talk as `talk` declares it (an earlier version) and the packs of `more` beside it: a pack `notes` of
    /// `more` stands in for the real one.
    pub fn with(talk: Declaration, more: Build) -> Lab {
        let settles = talk
            .keys
            .iter()
            .any(|key| key.name == keys::WAKE_DEBOUNCE_MS);
        let steps = Steps::default();
        let steered = Steered::pinned(talk.pin(), pack_talk::body(), steps.clone());
        let mut build = more.with_pack(talk, steered);
        let notes = pack_notes::declaration();
        if build.compiled.iter().all(|pack| pack.name != notes.name) {
            build = build.with_pack(notes, pack_notes::body());
        }
        let compiled = build.compiled.clone();
        let mut vault = Vault::open(build);
        // Talk first: another pack may ask for its powers.
        let (talk, others): (Vec<_>, Vec<_>) = compiled
            .iter()
            .partition(|pack| pack.name == pack_talk::PACK);
        for pack in talk.into_iter().chain(others) {
            vault.install(pack);
        }
        vault.never_ask_for_reversible_work();
        let owner = vault.owner_person().0;
        let nowhere = Room {
            id: owner,
            place: world("home"),
        };
        let mut lab = Lab {
            vault,
            owner,
            room: nowhere,
            steps,
            heads: BTreeMap::new(),
        };
        lab.room = lab.make_room(nowhere.place);
        // A burst's settle debounce (`talk.wake.debounce_ms`) would hold each wake a few seconds of the laboratory's
        // clock: the laboratory wakes at the first turn, and a test of the debounce sets it again.
        if settles {
            lab.set(keys::WAKE_DEBOUNCE_MS, json!(0));
        }
        lab
    }

    /// The build changes to the talk of today, which the Owner takes up.
    pub fn upgrade(&mut self) {
        let talk = pack_talk::declaration();
        let at = |d: &Declaration| d.name == talk.name;
        let compiled = &mut self.vault.build.compiled;
        *compiled.iter_mut().find(|d| at(d)).unwrap() = talk.clone();
        let steered = Steered::pinned(talk.pin(), pack_talk::body(), self.steps.clone());
        let bodies = &mut self.vault.build.bodies;
        let old = bodies.iter_mut().find(|b| b.pin().name == talk.name);
        *old.unwrap() = Arc::new(steered);
        self.vault.reopen();
        self.vault.accept_upgrade(&talk);
        self.vault.reopen();
    }

    /// Reopens the vault linking today's compiled Talk and Notes declarations WITHOUT accepting an
    /// upgrade (keeping the existing bodies so an unguarded call would still run).
    pub fn reopen_linking_today(&mut self) {
        let talk = pack_talk::declaration();
        let notes = pack_notes::declaration();
        for decl in [talk, notes] {
            if let Some(slot) = self
                .vault
                .build
                .compiled
                .iter_mut()
                .find(|d| d.name == decl.name)
            {
                *slot = decl;
            }
        }
        self.vault.reopen();
    }

    /// Removes an installed pack as the Owner and ticks until the verb table rebuilds.
    pub fn remove_pack(&mut self, pack: Name) {
        let place = core_vault::log::log_place();
        let ans = self
            .vault
            .owner_answer(core_pack::verbs::REMOVE, &pack, place);
        self.vault.done_or_confirmed(ans, &core_pack::verbs::REMOVE);
        self.vault.ticks(8);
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

    /// The row of a finished turn that follows `after`, at `place` and in a band no post writes, for [`Lab::plant`].
    pub fn turn_row(
        &self,
        turn: Id,
        author: Id,
        after: &Posted,
        to: &[Id],
        place: Place,
        band: u8,
    ) -> Draft {
        let row = Turn {
            room: self.room.id,
            session: after.session,
            author,
            at: Moment(self.vault.now()),
            follows: Some(after.turn),
            thread: None,
            answers: None,
            addressed_to: to.to_vec(),
            once_for: None,
            regenerates: None,
            asks_again: None,
            started_session: None,
            end: End::Complete,
            mark: None,
        };
        let body = turn_body(&row, String::new(), band).unwrap();
        Draft::in_form(turn_row_key(self.room.id, turn), kinds::TURN, place, &body).unwrap()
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

    pub fn done<T: Serialize, O: DeserializeOwned>(&mut self, who: Who, verb: Name, args: &T) -> O {
        decode(&done(self.call(who, verb.clone(), args), &verb).0)
    }

    /// The word a call is refused with.
    pub fn refused<T: Serialize>(&mut self, who: Who, verb: Name, args: &T) -> Name {
        word(self.call(who, verb, args))
    }

    /// A verb of the core's that reads its place from the input, by the Owner: its output, empty when it was held for
    /// his confirm.
    pub fn owner_placed<T: Serialize>(&mut self, verb: Name, at: Place, args: &T) -> Vec<u8> {
        let frame = ActInput {
            place: Some(at),
            args: raw(args),
            ..ActInput::default()
        };
        let answer = self.vault.owner_frame(verb, frame, at);
        self.vault.settled(answer).unwrap().0
    }

    // The room and the people in it.

    pub fn make_room(&mut self, place: Place) -> Room {
        let id = decode(&self.owner_placed(MAKE_ROOM, place, &Nothing));
        Room { id, place }
    }

    /// A thread of the current room at its own place, read in full by `member`.
    pub fn private_thread(&mut self, place: Place, member: LetIn) {
        use core_gate::core_body::part_a::scope::{ADD_TO_THREAD, START_THREAD, ThreadAdd};

        let room = self.room.id;
        let thread = decode(&self.owner_placed(START_THREAD, place, &room));
        let add = ThreadAdd {
            thread,
            who: member.person.0,
            history: History::Full,
        };
        self.owner_placed(ADD_TO_THREAD, place, &add);
    }

    /// Goes on in `room`; gives the room it leaves.
    pub fn enter(&mut self, room: Room) -> Room {
        std::mem::replace(&mut self.room, room)
    }

    pub fn join_with(&mut self, who: Id, history: History) {
        let room = self.room;
        let role = None;
        let add = RoomAdd {
            room: room.id,
            who,
            history,
            role,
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
        let agent = self.vault.let_in_agent(label, None);
        self.vault.name_agent(agent.person);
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

    /// A person who is a member at the room's place and in the room.
    pub fn person(&mut self, label: &str) -> LetIn {
        let person = self.vault.let_in(label, Some(self.room.place));
        self.join(person);
        person
    }

    /// An ordinary Grant of these powers at the room's place.
    pub fn allow(&mut self, who: LetIn, powers: &[Name]) {
        if !powers.is_empty() {
            let reach = Reach::At(self.room.place);
            self.vault
                .give(Holder::person(who.person), None, powers, reach);
        }
    }

    pub fn set(&mut self, key: Name, value: Value) {
        let set = self.vault.set_signed(None, key, setting(&value));
        self.vault.done_or_confirmed(set, &Name::new("setting.set"));
    }

    // Turns. The laboratory remembers each room's head, and a post follows it.

    pub fn head(&self) -> Option<Id> {
        self.heads.get(&self.room.id).copied()
    }

    /// A placing in the room after its head, addressed to these people.
    pub fn to(&self, people: &[Id]) -> TurnPlacing {
        TurnPlacing {
            addressed: people.iter().copied().map(Addressed::Person).collect(),
            ..placing(self.room.id, self.head())
        }
    }

    /// The same, as the answer to what `asked` posted.
    pub fn answering(&self, asked: &Posted, people: &[Id]) -> TurnPlacing {
        TurnPlacing {
            answers: asked.messages.last().copied(),
            ..self.to(people)
        }
    }

    pub fn post(&mut self, who: Who, placing: TurnPlacing, text: &str) -> Posted {
        self.post_with(who, verbs::TURN_POST, &turn(placing, text))
    }

    pub fn post_with(&mut self, who: Who, verb: Name, args: &PostArgs) -> Posted {
        let posted: Posted = self.done(who, verb, args);
        if let Some(head) = posted.head {
            self.heads.insert(self.room.id, head);
        }
        posted
    }

    /// The job's end the carrier (or the Owner) tells the room.
    pub fn job_end(&mut self, who: Who, text: &str) -> Posted {
        let args = turn(placing(self.room.id, None), text);
        self.post_with(who, verbs::TURN_JOB_END, &args)
    }

    pub fn page(&mut self, who: Who) -> RoomPage {
        let args = ReadRoomArgs {
            room: self.room.id,
            after: None,
            rows: None,
            order: None,
            limit: None,
        };
        self.done(who, verbs::READ_ROOM, &args)
    }

    pub fn read_turn(&mut self, who: Who, turn: Id) -> RelayTurnRead {
        let room = self.room.id;
        self.done(who, verbs::READ_TURN, &ReadTurnArgs { room, turn })
    }

    // Notes and the wake.

    /// An observation at the room's place.
    pub fn note(&mut self, who: Who, title: &str, tags: &[&str], text: &str) -> Id {
        let args = pack_notes::forms::CreateArgs {
            kind: "observation".into(),
            title: title.into(),
            text: text.into(),
            tags: tags.iter().map(|tag| tag.to_string()).collect(),
            about: Vec::new(),
            overrides: Default::default(),
            source: Source::Observed,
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

    /// The Owner enrols the world of the room for wakes by the clock.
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

    // The relay: a seat that carries the Owner's words and his mail.

    /// A Delegate's Grant of these powers at the room's place for ten minutes.
    pub fn delegate(&mut self, relay: LetIn, powers: &[Name]) -> Id {
        self.delegate_for(relay, powers, 600_000)
    }

    pub fn delegate_for(&mut self, relay: LetIn, powers: &[Name], ms: u64) -> Id {
        let ends = Moment(self.vault.now() + ms);
        let reach = Reach::At(self.room.place);
        let kind = GrantKind::Delegate { ends };
        self.vault
            .give_of_kind(Holder::person(relay.person), None, powers, reach, kind)
            .0
    }

    pub fn take_back(&mut self, grant: Id) {
        self.vault.take_back(proofs_host::GrantId(grant));
    }

    pub fn bind_args(&self, grant: Id, lead: LetIn, route: &str) -> RelayBindArgs {
        RelayBindArgs {
            grant,
            room: self.room.id,
            lead: lead.person.0,
            route: route.into(),
        }
    }

    pub fn bind(&mut self, grant: Id, lead: LetIn, route: &str) -> Id {
        let args = self.bind_args(grant, lead, route);
        let bound: RelayBound = self.done(None, verbs::RELAY_BIND, &args);
        bound.binding
    }

    /// A page of the Owner's mail as the relay reads it.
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

    /// What the relay's words, press and stop share: the binding, the room and the event they carry (`more` beside it).
    pub fn event(&self, binding: Id, route: &str, event: &str, more: Value) -> Value {
        let source = json!({"route": route, "id": event, "at": 123});
        let mut args = json!({"binding": binding, "room": self.room.id, "source": source});
        let fields = args.as_object_mut().unwrap();
        fields.extend(more.as_object().unwrap().clone());
        args
    }

    /// A press of `option` on the card `ask`, as the event `event` of the binding's route.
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

    // Stored rows.

    /// Every row as it is stored; the vault closes for it and opens again.
    pub fn stored(&mut self) -> Vec<(RowKey, Row)> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        rows
    }

    /// The live rows of one table, in the open vault.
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

/// What a page of mail says: each item's sort and its words.
pub fn said(page: &RelayRead) -> Vec<(&str, &str)> {
    let item = |item| match item {
        &RelayItem::Ask { ref text, .. } => ("ask", text.as_str()),
        RelayItem::Text { text, .. } => ("text", text.as_str()),
        RelayItem::Choice { what, .. } => ("card", what.as_str()),
    };
    page.items.iter().map(item).collect()
}

/// The refusal every closed door of the relay gives: it tells nothing and changes no row.
pub fn denied(answer: CallAnswer) {
    let (refusal, receipt) = proofs_host::refused_with_receipt(answer);
    let told = (refusal.word, refusal.why.as_str());
    assert_eq!(
        told,
        (pack_talk::words::RELAY_DENIED, "relay access denied")
    );
    assert!(receipt.is_none_or(|receipt| receipt.changed.is_empty()));
}

/// The key of the mark of a lead's wakes, and of the room-wide mark of before (`None`).
pub fn mark_key(room: Id, lead: Option<Id>) -> RowKey {
    let mut key = pack_talk::kept_forms::conversation_row_key(room).key;
    key.extend_from_slice(b"/wake");
    if let Some(lead) = lead {
        key.push(b'/');
        key.extend_from_slice(&lead.to_stored());
    }
    RowKey::new(kinds::WAKE_MARK, key)
}
