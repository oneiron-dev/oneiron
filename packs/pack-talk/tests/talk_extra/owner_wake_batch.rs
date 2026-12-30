//! Row `m3-take-owner-words-first`: the one take of a mixed room is for the Owner's words to its lead.
//! Every step goes through the Gate, two turns a page; the carrier holds the wake's two powers alone.

use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::{SettingPlace, Value};
use core_pack_api::rows::memory::{
    EntityId, NewEntity, Source, TABLE_ENTITY, WriteContext, Writer, WriterClass,
};
use core_pack_api::rows::scope::{Place, level};
use core_pack_api::rows::store::{DocumentForm, KindDecl, RowKey, Shape, View};
use core_pack_api::{
    ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls, Declaration, EffectDecl,
    HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use core_vault::log::log_place;
use pack_talk::forms::{
    Addressed, End, PartArgs, PostArgs, Posted, ReadRoomArgs, RoomFrom, RoomPage, TurnPlacing,
    WakeArgs, WakeLine, WakeMark, names,
};
use pack_talk::kept_forms::conversation_row_key;
use pack_talk::placed::{Action, Claim, GuardedWake, Win, encode_read_args, encode_take_args};
use pack_talk::{body, declaration, keys, kinds, powers, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::Serialize;
use std::collections::BTreeMap;

const TEST: Purpose = Purpose::new("talk.owner_wake_batch_test");
const OWNERS: &str = "the Owner's words in the room";
const ANSWER: &str = "an answer in the room";
const JOB_END: &str = "a job's end in the room";
const TIMER: &str = "the wake the lead set: count the pages";
const FAR: &str = "wake not before 4102444800";

const NOTES: Name = Name::new("notes");
const NOTE_PUT: Name = Name::new("notes.put");
const NOTE_FORM: Name = Name::new("notes.form");
const NOTE_ROWS: Name = Name::new("notes.rows");

/// The least of the pack `notes` that a wake reads: a titled, tagged note at the place.
fn notes() -> Declaration {
    let mut d = Declaration::new(NOTES, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let document = Some(DocumentForm::Text);
    d.kinds = vec![KindDecl::new(
        Name::new("notes.note"),
        TABLE_ENTITY,
        Shape::Entity { document },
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
    d
}

struct Notes;

impl CompiledBody for Notes {
    fn pin(&self) -> Pin {
        notes().pin()
    }

    fn call(
        &self,
        _: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let (title, tags, text): (String, String, String) = decode(&decode::<ActInput>(input).args);
        let note = NewEntity {
            origin: cx.act.to_stored().to_vec(),
            place: cx.place,
            label: title,
            fields: BTreeMap::from([("tags".to_owned(), tags)]),
            level: level::PRIVATE,
            document: Some(text),
            source: Source::UserStated,
            written_from: Vec::new(),
        };
        let writer = Writer {
            id: cx.actor.id,
            class: WriterClass::Human,
        };
        let by = WriteContext { writer, at: cx.at };
        let (EntityId(id), batch) = core
            .memory()
            .put_entity(view, &notes().kinds[0], &by, note)?;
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
        Ok(Vec::new())
    }
}

fn at(place: Option<Place>, args: &impl Serialize) -> ActInput {
    ActInput {
        place,
        args: postcard::to_allocvec(args).unwrap(),
        ..ActInput::default()
    }
}

fn token(wake: &WakeLine) -> &str {
    let clock = wake.clock.as_ref().expect("the clock runs");
    clock.due_token.as_deref().expect("work is due")
}

struct House {
    vault: Vault,
    place: Place,
    room: Id,
    lead: LetIn,
    peer: LetIn,
    carrier: LetIn,
    head: Option<Id>,
}

impl House {
    fn open() -> Self {
        let build = Build::default()
            .with_pack(declaration(), body())
            .with_pack(notes(), Notes);
        let mut vault = Vault::open(build);
        vault.install(&declaration());
        vault.install(&notes());
        vault.never_ask_for_reversible_work();
        let place = Place::whole_world(Id::of(TEST, &[b"world"]));
        let made = vault.owner_frame(MAKE_ROOM, at(Some(place), &Nothing), place);
        let room = decode(&done(made, &MAKE_ROOM).0);
        let lead = vault.let_in("lead", Some(place));
        let peer = vault.let_in("peer", Some(place));
        let carrier = vault.let_in_agent("carrier", None);
        vault.give(
            Holder::person(carrier.person),
            None,
            &[powers::WAKE_READ, powers::WAKE_TAKE],
            Reach::At(place),
        );
        let named = (carrier.person, vault.this_machine().id, None::<Id>);
        let answer = vault.owner_answer(NAME_AGENT, &named, log_place());
        vault.done_or_confirmed(answer, &NAME_AGENT);
        for who in [lead, peer, carrier] {
            let add = RoomAdd {
                room,
                who: who.person.0,
                history: History::Full,
                role: None,
            };
            let answer = vault.owner_frame(ADD_TO_ROOM, at(Some(place), &add), place);
            vault.done_or_confirmed(answer, &ADD_TO_ROOM);
        }
        let mut house = Self {
            vault,
            place,
            room,
            lead,
            peer,
            carrier,
            head: None,
        };
        // The clock runs, so each answer also tells the token of the work it saw.
        let limits = [("gap_s", 30), ("per_hour", 20), ("deadline_s", 300)];
        house.set(
            keys::WAKE_CLOCK,
            limits.map(|(key, n)| (key, Value::Int(n))),
        );
        house.note("resumed", "wake-pause");
        // Each read here asks what is due at once: no burst settles (`talk.wake.debounce_ms` 0).
        let answer = house.vault.set_signed_at(
            None,
            keys::WAKE_DEBOUNCE_MS,
            SettingPlace::Vault,
            Value::Int(0),
        );
        done(answer, &Name::new("setting.set"));
        house
    }

    /// One world's entry of a Setting that is kept by world.
    fn set<const N: usize>(&mut self, key: Name, fields: [(&str, Value); N]) {
        let entry = fields.map(|(name, value)| (name.to_owned(), value));
        let world = (self.place.world.to_hex(), Value::Map(entry.into()));
        let value = Value::Map([world].into());
        let answer = self
            .vault
            .set_signed_at(None, key, SettingPlace::Vault, value);
        done(answer, &Name::new("setting.set"));
    }

    fn note(&mut self, title: &str, tags: &str) -> Id {
        self.vault.machine.later(1_000);
        let args = (title, tags, "the next wake's reason: count the pages");
        let answer = self.vault.owner_answer(NOTE_PUT, &args, self.place);
        decode(&done(answer, &NOTE_PUT).0)
    }

    fn post(&mut self, who: Option<LetIn>, verb: Name, to: &[LetIn], end: End) -> Id {
        let placing = TurnPlacing {
            room: self.room,
            thread: None,
            head: self.head,
            answers: None,
            addressed: to.iter().map(|p| Addressed::Person(p.person.0)).collect(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        };
        let parts = vec![PartArgs {
            text: "the same words, whoever writes them".into(),
            quote: None,
        }];
        let args = PostArgs {
            placing,
            parts,
            end,
            level: None,
        };
        let frame = at(Some(self.place), &args);
        let answer = self
            .vault
            .call(who.map(|w| w.key), verb.clone(), frame, self.place);
        let posted: Posted = decode(&done(answer, &verb).0);
        self.head = posted.head;
        posted.turn
    }

    fn owner(&mut self, to: &[LetIn]) -> Id {
        self.post(None, verbs::TURN_POST, to, End::Complete)
    }

    fn by(&mut self, who: LetIn) -> Id {
        self.post(Some(who), verbs::TURN_POST, &[], End::Complete)
    }

    /// Written with the Owner's key: the mark, not the writer, says that it is no word of his.
    fn job_end(&mut self) -> Id {
        self.post(None, verbs::TURN_JOB_END, &[], End::Complete)
    }

    fn wake(&mut self, verb: Name, lead: LetIn, expect_entry: Option<String>) -> WakeLine {
        let args = WakeArgs {
            room: self.room,
            lead: lead.person.0,
            page: Some(2),
            expect_entry,
            filter: None,
        };
        let answer = self
            .vault
            .call_signed(&self.carrier.key, verb.clone(), &args, self.place);
        decode(&done(answer, &verb).0)
    }

    fn read(&mut self, lead: LetIn) -> WakeLine {
        self.wake(verbs::WAKE_READ, lead, None)
    }

    /// The read, the take it predicts, and the mark the take left in the closed vault.
    fn take(&mut self, lead: LetIn, reason: &str) -> (WakeLine, WakeMark) {
        let read = self.read(lead);
        assert_eq!(
            (read.line, read.taken),
            (format!("due now: {reason}"), false)
        );
        let taken = self.wake(verbs::WAKE_TAKE, lead, read.entry.clone());
        assert_eq!(
            (taken.line.as_str(), taken.taken),
            (format!("taken: {reason}").as_str(), true)
        );
        assert_eq!(taken.takes, read.takes + 1);
        assert_eq!(
            (taken.rows, &taken.clock, &taken.entry),
            (read.rows, &read.clock, &read.entry)
        );
        let mark = self.mark(lead);
        assert_eq!(
            (mark.takes, mark.by),
            (taken.takes, self.carrier.person.0),
            "one take, the carrier's"
        );
        (taken, mark)
    }

    /// The lead's mark as stored, in the form it always had. The vault is closed and opened for it.
    fn mark(&mut self, lead: LetIn) -> WakeMark {
        let mut key = conversation_row_key(self.room).key;
        key.extend_from_slice(b"/wake/");
        key.extend_from_slice(&lead.person.0.to_stored());
        let key = RowKey::new(kinds::WAKE_MARK, key);
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        let (_, row) = rows.into_iter().find(|(k, _)| *k == key).expect("a mark");
        let mark: WakeMark = decode(&row.body);
        let form = (
            mark.read_on,
            mark.wake,
            &mark.took,
            mark.by,
            mark.at,
            mark.takes,
        );
        assert_eq!(row.body, postcard::to_allocvec(&form).unwrap());
        mark
    }

    /// Nothing is due again, and a take of nothing leaves the last take's record as it stands.
    fn quiet(&mut self, lead: LetIn, line: &str, mark: &WakeMark) {
        for verb in [verbs::WAKE_READ, verbs::WAKE_TAKE] {
            let got = self.wake(verb, lead, None);
            assert_eq!(
                (got.line.as_str(), got.taken, got.takes),
                (line, false, mark.takes)
            );
        }
        assert_eq!(self.mark(lead), *mark);
    }

    /// The room as the lead reads it, whole: the turns that hold their words.
    fn room_of(&mut self, lead: LetIn) -> Vec<Id> {
        let (mut turns, mut after) = (Vec::new(), None);
        loop {
            let args = ReadRoomArgs {
                room: self.room,
                after,
                rows: None,
                order: None,
                limit: None,
            };
            let frame = at(None, &args);
            let answer = self
                .vault
                .call(Some(lead.key), verbs::READ_ROOM, frame, self.place);
            let page: RoomPage = postcard::take_from_bytes(&done(answer, &verbs::READ_ROOM).0)
                .unwrap()
                .0;
            let whole = page
                .turns
                .iter()
                .filter(|t| t.messages.iter().any(|m| m.text.is_some()));
            turns.extend(whole.map(|t| t.turn));
            let Some(next) = page.next_after else {
                return turns;
            };
            after = Some(RoomFrom::Read(next));
        }
    }
}

/// The oldest turn, the newest and the timer each have a reason of their own. What the Owner says to
/// one lead alone is an ordinary turn of the other's batch, and the carrier is addressed by none of it.
fn mixed(house: &mut House) {
    let (lead, peer) = (house.lead, house.peer);
    let plain = house.by(peer);
    let to_peer = house.owner(&[peer]);
    let own = house.by(lead);
    let before = house.read(lead);
    assert_eq!(before.line, format!("due now: {ANSWER}"));

    // His words come behind turns that were due already: a new reason, and new work to the clock.
    let to_lead = house.owner(&[lead]);
    let after = house.read(lead);
    assert_eq!(after.line, format!("due now: {OWNERS}"));
    assert_ne!(token(&after), token(&before));

    let to_all = house.owner(&[]);
    house.post(None, verbs::TURN_POST, &[lead], End::Incomplete);
    let job = house.job_end();
    let timer = house.note("wake not before 1", "wake\nwake-entry:plan");

    let (taken, mark) = house.take(lead, OWNERS);
    assert_eq!(taken.entry.as_deref(), Some("plan"));
    assert_eq!(taken.rows, 9, "seven turns, the resume and the timer");
    assert_eq!(mark.took, [to_lead, to_all, plain, to_peer, job, timer]);
    assert_eq!(mark.read_on.unwrap().turn, job);
    assert_eq!((mark.wake, mark.takes), (Some(timer), 1));
    house.quiet(lead, "nothing due", &mark);

    let (_, other) = house.take(peer, OWNERS);
    assert_eq!(other.took, [to_peer, to_all, own, to_lead, job, timer]);
    house.quiet(peer, "nothing due", &other);
    assert_eq!(house.mark(lead), mark, "the peer's take is not the lead's");
}

/// With one kind of room turn, or none, the reason is the one it was before there was a choice.
fn no_choice(house: &mut House) {
    let (lead, peer) = (house.lead, house.peer);
    let (job, plain) = (house.job_end(), house.by(peer));
    let timer = house.note("wake not before 1", "wake");
    assert_eq!(house.take(lead, ANSWER).1.took, [job, plain, timer]);
    let (plain, job) = (house.by(peer), house.job_end());
    assert_eq!(house.take(lead, JOB_END).1.took, [plain, job]);

    let (one, two) = (house.owner(&[]), house.owner(&[lead]));
    let timer = house.note("wake not before 1", "wake");
    assert_eq!(house.take(lead, ANSWER).1.took, [one, two, timer]);
    let timer = house.note("wake not before 1", "wake");
    let (_, spent) = house.take(lead, TIMER);
    assert_eq!(spent.took, [timer]);

    // A pause hides the choice and takes nothing. A timer still to come outlives the take.
    house.note(FAR, "wake");
    let (plain, his) = (house.by(peer), house.owner(&[]));
    house.note("paused", "wake-pause");
    house.quiet(lead, "paused", &spent);
    house.note("resumed", "wake-pause");
    let (_, mark) = house.take(lead, OWNERS);
    assert_eq!(mark.took, [his, plain]);
    assert_eq!(mark.wake, Some(timer));
    house.quiet(lead, "not before 4102444800: count the pages", &mark);
}

/// His words lead the summary from behind more turns than it holds. The turns it leaves out are part
/// of the same take: they stay in the room for the lead to read, and wake him no second time.
fn beyond_the_summary(house: &mut House) {
    let (lead, peer) = (house.lead, house.peer);
    let plain: Vec<Id> = (0..66).map(|_| house.by(peer)).collect();
    let his = house.owner(&[lead]);
    let (_, mark) = house.take(lead, OWNERS);
    assert_eq!(mark.took, [&[his], &plain[..63]].concat());
    assert_eq!(mark.read_on.unwrap().turn, his);
    house.quiet(lead, "not before 4102444800: count the pages", &mark);
    let room = house.room_of(lead);
    assert!(room.ends_with(&[&plain[..], &[his]].concat()));
}

/// A placed world's claim stores the same choice, and one made before his words came is not theirs.
fn placed(house: &mut House) {
    let (lead, peer) = (house.lead, house.peer);
    let id = |tag: &[u8]| Id::of(TEST, &[tag]);
    let bound = [
        ("room", house.room),
        ("lead", lead.person.0),
        ("carrier", house.carrier.person.0),
        ("workload", id(b"workload")),
        ("authority", id(b"authority")),
    ];
    house.set(
        keys::WAKE_PLACEMENT,
        bound.map(|(key, id)| (key, Value::Text(id.to_hex()))),
    );
    let args = WakeArgs {
        room: house.room,
        lead: lead.person.0,
        page: Some(2),
        expect_entry: None,
        filter: None,
    };
    let read = |house: &mut House| {
        let answer = guarded(house, verbs::WAKE_READ, encode_read_args(&args));
        let read: GuardedWake = decode(&done(answer, &verbs::WAKE_READ).0);
        let claim = Claim {
            place: house.place,
            prior: read.line.takes,
            token: token(&read.line).to_owned(),
            entry: None,
            control: read.line.clock.unwrap().stop_revision,
            revision: read.revision,
            win: Win {
                order: id(b"order"),
                key: id(b"key"),
                machine: id(b"machine"),
                generation: id(b"generation"),
                session: id(b"session"),
            },
        };
        encode_take_args(&args, &Action::Claim(claim))
    };
    let plain = house.by(peer);
    let early = read(house);
    let his = house.owner(&[lead]);
    let late = guarded(house, verbs::WAKE_TAKE, early);
    assert_eq!(refused(late).word, words::SHAPE_REFUSED);

    let claim = read(house);
    let answer = guarded(house, verbs::WAKE_TAKE, claim);
    let won: GuardedWake = decode(&done(answer, &verbs::WAKE_TAKE).0);
    assert_eq!(won.line.line, format!("taken: {OWNERS}"));
    assert_eq!(house.mark(lead).took, [his, plain]);
}

fn guarded(house: &mut House, verb: Name, args: Vec<u8>) -> CallAnswer {
    let frame = ActInput {
        args,
        ..ActInput::default()
    };
    house
        .vault
        .call(Some(house.carrier.key), verb, frame, house.place)
}

#[test]
fn owner_wake_batch() {
    let talk = declaration();
    core_pack::validate(&talk).unwrap();
    for (name, power, writes) in [
        (verbs::WAKE_READ, powers::WAKE_READ, false),
        (verbs::WAKE_TAKE, powers::WAKE_TAKE, true),
    ] {
        let verb = talk.verbs.iter().find(|v| v.name == name).unwrap();
        assert_eq!(
            (&verb.input, &verb.output),
            (&names::WAKE_ARGS, &names::WAKE_LINE)
        );
        assert_eq!((&verb.power, verb.is_write()), (&power, writes));
    }
    let mut house = House::open();
    mixed(&mut house);
    no_choice(&mut house);
    beyond_the_summary(&mut house);
    placed(&mut house);
}
