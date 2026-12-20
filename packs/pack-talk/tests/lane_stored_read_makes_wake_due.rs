//! Row lane-stored-read-makes-wake-due, as one piece. A watch rule of the Owner's Setting
//! `talk.watch.rules` makes a lead's wake due only by attested samples of its stored read, made by
//! the rule's reader through `talk.watch.sample` (here by the client `tools/lane/day_watch.py`):
//! the normal `talk.wake.read` and `talk.wake.take` name its hits in `watch_ids`, checked again.
//! A stand-in of the pack `notes` keeps the notes as Memory's entities of the kind `notes.note` and
//! serves the typed saved read `notes.note.count`; a stand-in of talk's body can keep one take
//! aside, read but not committed, to commit it after another take.

use core_gate::core_body::part_a::scope::{self, History, Nothing, RoomAdd, RoomMember};
use core_gate::core_body::part_a::setting;
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::types::CallAnswer;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::checkin::classes::REVERSIBLE_WORK;
use core_pack_api::decls::grant::{Holder, Reach};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{EntityBody, EntityId, Filter, NewEntity, Source, TABLE_ENTITY};
use core_pack_api::rows::memory::{WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::{Axis, Place, Window, level};
use core_pack_api::rows::store::{Batch, DocumentForm, KindDecl, Row, RowKey, Shape, View};
use core_pack_api::{ActContext, ActInput, Answer, BodyForm, CompiledBody, CoreCalls};
use core_pack_api::{
    Declaration, EffectDecl, HookOutcome, HookPoint, Pin, Undo, VerbDecl, Version,
};
use pack_talk::forms::{End, PartArgs, PostArgs, Posted, Sample, Sampled, TurnPlacing};
use pack_talk::forms::{WakeArgs, WakeLine};
use pack_talk::{body, declaration, keys, kinds, powers, verbs, words};
use proofs_host::{Build, LetIn, Vault, decode, done, refused};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

const TEST: Purpose = Purpose::new("talk.lane_stored_read_makes_wake_due");
const MEMORY_READ: Name = core_pack_api::decls::grant::powers::READ;

// ---------------------------------------------------------------------------------------------
// The stand-in of the pack `notes`: its notes, and the saved read a rule names
// ---------------------------------------------------------------------------------------------

const NOTES: Name = Name::new("notes");
const NOTE: Name = Name::new("notes.note");
/// Write: a note at the call's place; the same origin writes the same note again.
const NOTE_PUT: Name = Name::new("notes.stand_in.put");
/// Read: the typed saved read of a watch rule, each note at the call's exact place with its count.
const COUNT: Name = Name::new("notes.note.count");
const FORM: Name = Name::new("notes.stand_in.form");
const ROWS: Name = Name::new("notes.stand_in.rows");
const UNREADABLE: Name = Name::new("notes.stand_in.unreadable");

#[derive(Serialize, Deserialize)]
struct Note {
    origin: String,
    title: String,
    tags: Vec<String>,
    text: String,
    count: i64,
}

/// One row of `notes.note.count`: the note, the version it was read at, its count, and the cut:
/// the vault time of the read, in milliseconds.
#[derive(Clone, Serialize, Deserialize)]
struct Counted {
    id: Id,
    version: Id,
    count: i64,
    cut: u64,
}

fn notes() -> Declaration {
    let mut d = Declaration::new(NOTES, Version::new(0, 1, 0));
    d.body = BodyForm::Compiled;
    let text = Shape::Entity {
        document: Some(DocumentForm::Text),
    };
    d.kinds = vec![KindDecl::new(NOTE, TABLE_ENTITY, text)];
    d.effects = vec![EffectDecl {
        name: ROWS,
        guarded: false,
    }];
    let put = VerbDecl::write(
        NOTE_PUT,
        FORM,
        FORM,
        REVERSIBLE_WORK,
        Undo::Unstated,
        &[ROWS],
    );
    d.verbs = vec![put, VerbDecl::read(COUNT, FORM, FORM)];
    d.words.error_words = vec![UNREADABLE];
    d
}

struct Notes;

impl CompiledBody for Notes {
    fn pin(&self) -> Pin {
        notes().pin()
    }

    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let unreadable = || Refusal::new(UNREADABLE, "the input does not read");
        let args = postcard::from_bytes::<ActInput>(input)
            .map_err(|_| unreadable())?
            .args;
        let memory = core.memory();
        if name == &NOTE_PUT {
            let note: Note = postcard::from_bytes(&args).map_err(|_| unreadable())?;
            let fields = BTreeMap::from([
                ("tags".to_string(), note.tags.join("\n")),
                ("count".to_string(), note.count.to_string()),
            ]);
            let new = NewEntity {
                // Not the content itself: a note tagged `wake` may be named `wake`.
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
            let at = WriteContext { writer, at: cx.at };
            let (EntityId(id), batch) = memory.put_entity(view, &notes().kinds[0], &at, new)?;
            return Ok(answer(&id, batch));
        }
        let filter = Filter {
            kinds: vec![NOTE],
            inside: Some(cx.place),
            written: Window::ALWAYS,
        };
        let counted: Vec<Counted> = memory
            .read_rows(view, &TABLE_ENTITY, &filter, 0)
            .into_iter()
            .filter(|seen| seen.row.place == cx.place)
            .filter_map(|seen| {
                let count = seen
                    .row
                    .read::<EntityBody>()?
                    .fields
                    .get("count")?
                    .parse()
                    .ok()?;
                let id = Id::from_stored(&seen.key.key)?;
                Some(Counted {
                    id,
                    version: seen.row.version(),
                    count,
                    cut: cx.at.0,
                })
            })
            .collect();
        Ok(answer(&counted, Batch::new()))
    }

    fn hook(&self, hook: &Name, _: &ActContext, _: &dyn View, _: &HookPoint) -> HookAnswer {
        Err(Refusal::new(
            UNREADABLE,
            format!("{hook} is no hook of the stand-in"),
        ))
    }
}

type HookAnswer = Result<Vec<HookOutcome>, Refusal>;

fn answer<T: Serialize>(output: &T, batch: Batch) -> Answer {
    Answer {
        output: postcard::to_allocvec(output).unwrap(),
        batch,
        ..Answer::default()
    }
}

// ---------------------------------------------------------------------------------------------
// Talk's body, with one take kept aside to commit after another
// ---------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Race {
    /// Every call is talk's own.
    Off,
    /// The next take is read now and kept aside, not committed: that call is refused.
    Hold,
    /// The next take commits the take kept aside, as it was read.
    Commit,
}

#[derive(Clone)]
struct Racer(Arc<Mutex<(Race, Option<Answer>)>>);

impl Racer {
    fn set(&self, race: Race) {
        self.0.lock().unwrap().0 = race;
    }
}

impl CompiledBody for Racer {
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
        let race = std::mem::replace(&mut self.0.lock().unwrap().0, Race::Off);
        match race {
            Race::Hold if name == &verbs::WAKE_TAKE => {
                let read = body().call(name, cx, view, input, core)?;
                self.0.lock().unwrap().1 = Some(read);
                Err(Refusal::new(words::NOT_BUILT, "this take is kept aside"))
            }
            Race::Commit if name == &verbs::WAKE_TAKE => {
                Ok(self.0.lock().unwrap().1.take().expect("a take kept aside"))
            }
            _ => {
                self.set(race);
                body().call(name, cx, view, input, core)
            }
        }
    }

    fn hook(&self, hook: &Name, cx: &ActContext, view: &dyn View, at: &HookPoint) -> HookAnswer {
        body().hook(hook, cx, view, at)
    }

    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        body().reads_input(verb, input)
    }
}

// ---------------------------------------------------------------------------------------------
// A watch rule, as the Owner's Setting holds it and as the client reads it
// ---------------------------------------------------------------------------------------------

#[derive(Clone)]
struct Rule {
    name: &'static str,
    place: Place,
    room: Id,
    lead: Id,
    reader: Id,
    revision: i64,
    threshold: i64,
    duration_ms: i64,
    slot_ms: i64,
}

fn axis(axis: Axis) -> String {
    match axis {
        Axis::Whole => "*".into(),
        Axis::One(id) => id.to_hex(),
    }
}

impl Rule {
    fn texts(&self) -> [(&'static str, String); 9] {
        let p = self.place;
        [
            ("rule", self.name.to_string()),
            ("read", COUNT.as_str().to_string()),
            ("world", p.world.to_hex()),
            ("facet", axis(p.facet)),
            ("relationship", axis(p.relationship)),
            ("project", axis(p.project)),
            ("room", self.room.to_hex()),
            ("lead", self.lead.to_hex()),
            ("reader", self.reader.to_hex()),
        ]
    }

    fn ints(&self) -> [(&'static str, i64); 4] {
        [
            ("revision", self.revision),
            ("threshold", self.threshold),
            ("duration_ms", self.duration_ms),
            ("slot_ms", self.slot_ms),
        ]
    }

    fn setting(&self) -> Value {
        let texts = self.texts().map(|(k, v)| (k.to_string(), Value::Text(v)));
        let ints = self.ints().map(|(k, v)| (k.to_string(), Value::Int(v)));
        Value::Map(texts.into_iter().chain(ints).collect())
    }

    fn json(&self) -> serde_json::Value {
        let texts = self.texts().map(|(k, v)| (k.to_string(), json!(v)));
        let ints = self.ints().map(|(k, v)| (k.to_string(), json!(v)));
        serde_json::Value::Object(texts.into_iter().chain(ints).collect())
    }
}

// ---------------------------------------------------------------------------------------------
// The lane: one room, its carrier, the rules' reader and three leads
// ---------------------------------------------------------------------------------------------

/// The client, as a lane's tool calls it: its read and its calls are asked of this test, one JSON
/// line each, and made in the vault as the rule's reader.
const CLIENT: &str = r#"
import json, sys
sys.path.insert(0, sys.argv[1])
import day_watch

def ask(message):
    print(json.dumps(message), flush=True)
    return json.loads(sys.stdin.readline())

rule = json.loads(sys.stdin.readline())
read = lambda name, target: ask({"read": name, "target": target})
call = lambda verb, args: ask({"call": verb, "args": args})
print(json.dumps({"answers": day_watch.refresh(rule, read, call)}), flush=True)
"#;

fn at(place: Place, args: impl Serialize) -> ActInput {
    ActInput {
        place: Some(place),
        args: postcard::to_allocvec(&args).unwrap(),
        ..ActInput::default()
    }
}

struct Lane {
    vault: Vault,
    racer: Racer,
    place: Place,
    room: Id,
    carrier: LetIn,
    /// A carrier as `tools/m3/carrier.sh` grants it: the wake's powers alone, no power to read.
    plain: LetIn,
    reader: LetIn,
    lead: Id,
    second: Id,
    third: Id,
    head: Option<Id>,
}

impl Lane {
    fn open() -> Self {
        let racer = Racer(Arc::new(Mutex::new((Race::Off, None))));
        let build = Build::default()
            .with_pack(declaration(), racer.clone())
            .with_pack(notes(), Notes);
        let mut vault = Vault::open(build);
        vault.install(&declaration());
        vault.install(&notes());
        vault.never_ask_for_reversible_work();
        let place = Place {
            relationship: Axis::One(Id::of(TEST, &[b"room"])),
            ..Place::whole_world(Id::of(TEST, &[b"home"]))
        };
        let made = vault.owner_frame(scope::MAKE_ROOM, at(place, Nothing), place);
        let room = decode(&done(made, &scope::MAKE_ROOM).0);
        let carrier = vault.let_in_agent("carrier", None);
        let plain = vault.let_in_agent("plain carrier", None);
        let reader = vault.let_in_agent("reader", None);
        let [lead, second, third] =
            ["lead", "second lead", "third lead"].map(|who| vault.let_in(who, None));
        let mut lane = Lane {
            vault,
            racer,
            place,
            room,
            carrier,
            plain,
            reader,
            lead: lead.person.0,
            second: second.person.0,
            third: third.person.0,
            head: None,
        };
        // The carrier's two powers, and the power to read, under which the core's roster read
        // answers it; the plain carrier holds the two alone, and the core's check of the room's
        // roster answers for it.
        let carried = [powers::WAKE_READ, powers::WAKE_TAKE, MEMORY_READ];
        lane.agent(carrier, &carried);
        lane.agent(plain, &[powers::WAKE_READ, powers::WAKE_TAKE]);
        lane.agent(reader, &[powers::WATCH_SAMPLE, COUNT, MEMORY_READ]);
        for who in [lead, second, third] {
            lane.join(who.person.0);
        }
        lane
    }

    /// An agent of the lane: its Grant at the room's place alone, named to this machine, in the
    /// room.
    fn agent(&mut self, who: LetIn, powers: &[Name]) {
        self.vault.give(
            Holder::person(who.person),
            None,
            powers,
            Reach::At(self.place),
        );
        let machine = self.vault.this_machine().id;
        let named = self
            .vault
            .owner_answer(NAME_AGENT, &(who.person, machine, None::<Id>), log());
        self.vault.done_or_confirmed(named, &NAME_AGENT);
        self.join(who.person.0);
    }

    fn join(&mut self, who: Id) {
        let add = RoomAdd {
            room: self.room,
            who,
            history: History::Full,
            role: None,
        };
        let added = self
            .vault
            .owner_frame(scope::ADD_TO_ROOM, at(self.place, add), self.place);
        self.vault.done_or_confirmed(added, &scope::ADD_TO_ROOM);
    }

    fn remove(&mut self, who: Id) {
        let out = RoomMember {
            room: self.room,
            who,
        };
        let removed =
            self.vault
                .owner_frame(scope::REMOVE_FROM_ROOM, at(self.place, out), self.place);
        self.vault
            .done_or_confirmed(removed, &scope::REMOVE_FROM_ROOM);
    }

    /// A turn of the Owner's in the room: an answer every lead's wake sees.
    fn post(&mut self, text: &str) {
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
        let part = PartArgs {
            text: text.into(),
            quote: None,
        };
        let post = PostArgs {
            placing,
            parts: vec![part],
            end: End::Complete,
            level: None,
        };
        let answer = self
            .vault
            .call(None, verbs::TURN_POST, at(self.place, post), self.place);
        let posted: Posted = decode(&done(answer, &verbs::TURN_POST).0);
        self.head = posted.head;
    }

    /// A note of the Owner's at the room's place; the same origin writes it again.
    fn note(&mut self, origin: &str, title: &str, tag: &str, count: i64) -> Id {
        let note = Note {
            origin: origin.into(),
            title: title.into(),
            tags: [tag]
                .into_iter()
                .filter(|tag| !tag.is_empty())
                .map(str::to_owned)
                .collect(),
            text: format!("the next wake's reason: {title}"),
            count,
        };
        decode(
            &done(
                self.vault.owner_answer(NOTE_PUT, &note, self.place),
                &NOTE_PUT,
            )
            .0,
        )
    }

    fn rules(&mut self, rules: &[&Rule]) {
        let value = Value::List(rules.iter().map(|rule| rule.setting()).collect());
        let set = self.vault.set(None, keys::WATCH_RULES, value);
        self.vault.done_or_confirmed(set, &setting::SET);
    }

    fn rule(&self, name: &'static str, lead: Id, threshold: i64) -> Rule {
        let (place, room, reader) = (self.place, self.room, self.reader.person.0);
        let (revision, duration_ms, slot_ms) = (1, 0, 0);
        Rule {
            name,
            place,
            room,
            lead,
            reader,
            revision,
            threshold,
            duration_ms,
            slot_ms,
        }
    }

    fn call_wake(&mut self, verb: &Name, lead: Id) -> CallAnswer {
        let args = WakeArgs {
            room: self.room,
            lead,
            page: None,
            expect_entry: None,
        };
        self.vault
            .call_signed(&self.carrier.key, verb.clone(), &args, self.place)
    }

    fn wake(&mut self, verb: &Name, lead: Id) -> WakeLine {
        let answer = self.call_wake(verb, lead);
        decode(&done(answer, verb).0)
    }

    fn read(&mut self, lead: Id) -> WakeLine {
        self.wake(&verbs::WAKE_READ, lead)
    }

    /// The hits `talk.wake.read` names to the plain carrier.
    fn plain_ids(&mut self, lead: Id) -> Vec<Id> {
        let args = WakeArgs {
            room: self.room,
            lead,
            page: None,
            expect_entry: None,
        };
        let read = verbs::WAKE_READ;
        let answer = self
            .vault
            .call_signed(&self.plain.key, read.clone(), &args, self.place);
        decode::<WakeLine>(&done(answer, &read).0).watch_ids
    }

    fn take(&mut self, lead: Id) -> WakeLine {
        self.wake(&verbs::WAKE_TAKE, lead)
    }

    /// A sample made by `who` at the room's place.
    fn sample_by(&mut self, who: LetIn, sample: &Sample) -> Sampled {
        self.sample_at(who, sample, self.place)
    }

    /// A sample made by `who` at `place`, which its frame names.
    fn sample_at(&mut self, who: LetIn, sample: &Sample, place: Place) -> Sampled {
        let frame = at(place, sample);
        let answer = self
            .vault
            .call(Some(who.key), verbs::WATCH_SAMPLE, frame, place);
        decode(&done(answer, &verbs::WATCH_SAMPLE).0)
    }

    /// The rule's read, as its reader reads it at the room's place.
    fn counted(&mut self) -> Vec<Counted> {
        let answer = self
            .vault
            .call_signed(&self.reader.key, COUNT, &(), self.place);
        decode(&done(answer, &COUNT).0)
    }

    /// `day_watch.refresh` of `rule`: its read and its calls are made here as the rule's reader.
    /// The read gives, beside the reader's rows, a row read by another, which the client must skip.
    fn refresh(&mut self, rule: &Rule) -> Vec<Sampled> {
        let lane = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/lane");
        let mut client = Command::new("python3")
            .args(["-I", "-B", "-c", CLIENT])
            .arg(lane)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("python3 runs the client");
        let mut to = client.stdin.take().unwrap();
        let mut from = BufReader::new(client.stdout.take().unwrap());
        writeln!(to, "{}", rule.json()).unwrap();
        let answers = loop {
            let mut line = String::new();
            from.read_line(&mut line).unwrap();
            let asked: serde_json::Value = serde_json::from_str(&line).expect("the client's line");
            let reply = if let Some(name) = asked.get("read") {
                assert_eq!(name, COUNT.as_str());
                let target = &asked["target"];
                let wanted = rule.json();
                let axes = ["world", "facet", "project", "relationship", "room", "lead"];
                let axes = axes.map(|k| (k.to_string(), wanted[k].clone()));
                assert_eq!(
                    target,
                    &json!(BTreeMap::from(axes)),
                    "the rule's exact target"
                );
                let (reader, other) = (self.reader.person.0, self.lead);
                let rows = self.counted();
                let row = |c: &Counted, by: Id| {
                    json!({
                        "id": c.id,
                        "version": c.version,
                        "count": c.count,
                        "cut": c.cut,
                        "target": target,
                        "reader": by
                    })
                };
                let mut sent: Vec<_> = rows.iter().map(|c| row(c, reader)).collect();
                sent.extend(rows.first().map(|c| row(c, other)));
                json!(sent)
            } else if let Some(verb) = asked.get("call") {
                assert_eq!(verb, verbs::WATCH_SAMPLE.as_str());
                let sample: Sample = serde_json::from_value(asked["args"].clone()).unwrap();
                json!(self.sample_by(self.reader, &sample))
            } else {
                break asked["answers"].clone();
            };
            writeln!(to, "{reply}").unwrap();
        };
        drop(to);
        assert!(client.wait().unwrap().success(), "the client ends well");
        serde_json::from_value(answers).unwrap()
    }

    /// The rows of `talk.watch.hit` as they are stored, after a close; the vault opens again.
    fn watch_rows(&mut self) -> Vec<(RowKey, Row)> {
        let rows = self
            .vault
            .stored_rows()
            .into_iter()
            .filter(|(key, _)| key.table == kinds::WATCH_HIT);
        let rows = rows.collect();
        self.vault.reopen();
        rows
    }
}

fn log() -> Place {
    core_vault::log::log_place()
}

fn accepted(answers: &[Sampled]) -> Vec<bool> {
    answers.iter().map(|answer| answer.accepted).collect()
}

/// The stored hits (`/hit/` rows) and last samples (`/seen` rows).
fn counts(rows: &[(RowKey, Row)]) -> (usize, usize) {
    let has = |key: &RowKey, part: &[u8]| key.key.windows(part.len()).any(|w| w == part);
    let hits = rows.iter().filter(|(key, _)| has(key, b"/hit/")).count();
    let seen = rows.iter().filter(|(key, _)| has(key, b"/seen")).count();
    (hits, seen)
}

/// The stored hits of one subject, of every rule.
fn hits_of(rows: &[(RowKey, Row)], subject: Id) -> usize {
    let tail = [subject.to_stored().as_slice(), b"/hit/"].concat();
    let has = |key: &RowKey| key.key.windows(tail.len()).any(|w| w == tail);
    rows.iter().filter(|(key, _)| has(key)).count()
}

fn sorted(mut ids: Vec<Id>) -> Vec<Id> {
    ids.sort();
    ids
}

fn nothing_due(line: &WakeLine) -> bool {
    line.line == "nothing due" && line.watch_ids.is_empty() && !line.taken
}

// ---------------------------------------------------------------------------------------------
// The piece
// ---------------------------------------------------------------------------------------------

#[test]
fn lane_piece() {
    let mut lane = Lane::open();
    unconfigured(&mut lane);
    let inbox = lane.rule("inbox", lane.lead, 3);
    sampled_by_the_client(&mut lane, &inbox);
    refused_samples(&mut lane, &inbox);
    let retargeted = suppressed(&mut lane, &inbox);
    let slow = Rule {
        duration_ms: 60_000,
        ..lane.rule("slow", lane.second, 100)
    };
    held_for_its_duration(&mut lane, &[&retargeted, &slow]);
    spent_once(&mut lane);
    let daily = Rule {
        slot_ms: 60_000,
        ..lane.rule("daily", lane.lead, 1_000)
    };
    paused_across_the_threshold(&mut lane, &[&retargeted, &slow, &daily]);
}

/// No rule: the wake reads and takes as before, with no watch id, and a sample is taken nowhere.
fn unconfigured(lane: &mut Lane) {
    lane.post("a first answer");
    let read = lane.read(lane.lead);
    assert_eq!(
        (read.line.as_str(), read.taken, read.takes),
        ("due now: an answer in the room", false, 0)
    );
    assert!(read.watch_ids.is_empty());
    let take = lane.take(lane.lead);
    assert_eq!(
        (take.line.as_str(), take.taken, take.takes),
        ("taken: an answer in the room", true, 1)
    );
    assert!(take.watch_ids.is_empty());
    assert!(nothing_due(&lane.read(lane.lead)));
    // An answer of before the watch reads as it did: no watch id.
    let old = json!({"line": "nothing due", "taken": false, "rows": 0, "takes": 1});
    assert!(
        serde_json::from_value::<WakeLine>(old)
            .unwrap()
            .watch_ids
            .is_empty()
    );
    let note = lane.note("unwatched", "inbox", "", 9);
    let [row] = lane.counted().try_into().ok().unwrap();
    assert_eq!(row.id, note);
    let bare = Sample {
        rule: "inbox".into(),
        revision: 1,
        cut: row.cut,
        subject: note,
        values: BTreeMap::from([("count".to_string(), 9)]),
        versions: vec![row.version],
    };
    let sampled = lane.sample_by(lane.reader, &bare);
    assert!(!sampled.accepted, "no rule: no sample is taken");
    assert_eq!(sampled.current, 0, "no such rule: no revision");
    assert!(lane.watch_rows().is_empty());
    // The note is one of the rule's subjects from now on: below its threshold.
    lane.note("unwatched", "inbox", "", 1);
}

/// The reader's client samples every row of the read; two notes of the same title are two
/// subjects, and their two hits and a timed wake all come in one take. Sampled again, the same
/// episode makes no hit again.
fn sampled_by_the_client(lane: &mut Lane, inbox: &Rule) {
    lane.note("a", "inbox", "inbox", 5);
    lane.note("b", "inbox", "inbox", 7);
    lane.rules(&[inbox]);
    assert_eq!(
        accepted(&lane.refresh(inbox)),
        [true; 3],
        "one sample a row, by the reader alone"
    );
    let read = lane.read(lane.lead);
    assert_eq!(read.line, "due now: the watch inbox came due");
    assert_eq!(
        read.watch_ids.len(),
        2,
        "two notes of one title are two subjects"
    );
    assert_eq!(
        lane.plain_ids(lane.lead),
        read.watch_ids,
        "a carrier with no power to read is named the same hits"
    );
    lane.note("wake", "wake not before 1", "wake", 0);
    let read = lane.read(lane.lead);
    assert_eq!(
        read.line,
        "due now: the wake the lead set: wake not before 1"
    );
    let hits = sorted(read.watch_ids);
    assert_eq!(hits.len(), 2);
    let take = lane.take(lane.lead);
    assert!(take.taken);
    assert_eq!(take.line, "taken: the wake the lead set: wake not before 1");
    assert_eq!(
        sorted(take.watch_ids),
        hits,
        "both hits and the timed wake in one take"
    );
    assert!(nothing_due(&lane.read(lane.lead)));
    assert_eq!(accepted(&lane.refresh(inbox)), [true; 4]);
    assert!(
        nothing_due(&lane.read(lane.lead)),
        "the same episode is not due again"
    );
    assert_eq!(
        counts(&lane.watch_rows()),
        (2, 4),
        "one hit per subject and episode"
    );
}

/// A sample of the wrong reader, at the wrong place, at a bad cut, of a count or a note the place
/// does not hold, or of a stale version or revision is not taken, and writes nothing: each is
/// refused on that ground alone, as the same sample made right is taken. Every answer names the
/// rule's revision.
fn refused_samples(lane: &mut Lane, inbox: &Rule) {
    let wide = Rule {
        name: "wide",
        place: Place::whole_world(lane.place.world),
        ..inbox.clone()
    };
    lane.rules(&[inbox, &wide]);
    let intruder = lane.vault.let_in_agent("intruder", None);
    lane.agent(intruder, &[powers::WATCH_SAMPLE, COUNT, MEMORY_READ]);
    let before_the_write = lane.vault.now();
    let a = lane.note("a", "inbox", "inbox", 9);
    let row = lane.counted().into_iter().find(|row| row.id == a).unwrap();
    let good = Sample {
        rule: "inbox".into(),
        revision: 1,
        cut: row.cut,
        subject: a,
        values: BTreeMap::from([("count".to_string(), 9)]),
        versions: vec![row.version],
    };
    let before = lane.watch_rows();
    let reader = lane.reader;
    let ahead = Sample {
        cut: row.cut + 1_000_000,
        ..good.clone()
    };
    let early = Sample {
        cut: before_the_write,
        ..good.clone()
    };
    let other_count = Sample {
        values: BTreeMap::from([("count".into(), 8)]),
        ..good.clone()
    };
    let no_note = Sample {
        subject: Id::of(TEST, &[b"no note"]),
        ..good.clone()
    };
    let other_revision = Sample {
        revision: 2,
        ..good.clone()
    };
    let wide_rule = Sample {
        rule: "wide".into(),
        ..good.clone()
    };
    let bare = Sample {
        versions: Vec::new(),
        ..good.clone()
    };
    let two_values = Sample {
        values: BTreeMap::from([("count".into(), 9), ("more".into(), 1)]),
        ..good.clone()
    };
    for (who, sample, why) in [
        (intruder, &good, "another reader"),
        (reader, &ahead, "a cut later than the call"),
        (
            reader,
            &early,
            "a cut before the note's version was written",
        ),
        (reader, &other_revision, "another revision"),
        (
            reader,
            &wide_rule,
            "made at a place that is not the rule's own",
        ),
        (reader, &bare, "no version"),
        (reader, &two_values, "not the read's typed values"),
        (reader, &other_count, "a count the note does not hold"),
        (reader, &no_note, "no live note"),
    ] {
        let sampled = lane.sample_by(who, sample);
        assert_eq!((sampled.accepted, sampled.current), (false, 1), "{why}");
    }
    // At a place inside the rule's, where the reader holds its power too: not the rule's place.
    let inner = Place {
        facet: Axis::One(Id::of(TEST, &[b"inner"])),
        ..lane.place
    };
    let inside = lane.sample_at(reader, &good, inner);
    assert!(!inside.accepted, "a place inside the rule's");
    assert_eq!(lane.watch_rows(), before, "nothing refused was written");
    let taken = lane.sample_by(reader, &good);
    assert_eq!(
        (taken.accepted, taken.current),
        (true, 1),
        "made right, it is taken"
    );
    let (hits, _) = counts(&lane.watch_rows());
    let again = lane.sample_by(reader, &good);
    assert!(
        again.accepted,
        "made again, it still reads the note as it stands"
    );
    assert_eq!(
        counts(&lane.watch_rows()).0,
        hits,
        "and its episode keeps its one hit"
    );
    lane.note("a", "inbox", "inbox", 10);
    let row = lane.counted().into_iter().find(|row| row.id == a).unwrap();
    let stale = Sample {
        cut: row.cut,
        ..good.clone()
    };
    let snapshot = lane.watch_rows();
    assert!(
        !lane.sample_by(reader, &stale).accepted,
        "a version the note no longer has"
    );
    assert_eq!(lane.watch_rows(), snapshot, "nothing refused was written");
    lane.remove(intruder.person.0);
}

/// A reader out of the room hides its hits until it is back; a rule retargeted to another lead
/// takes nothing it watched with it. Returns the rule retargeted.
fn suppressed(lane: &mut Lane, inbox: &Rule) -> Rule {
    lane.note("a", "inbox", "inbox", 1);
    lane.refresh(inbox);
    lane.note("a", "inbox", "inbox", 6);
    assert!(accepted(&lane.refresh(inbox)).iter().all(|taken| *taken));
    let read = lane.read(lane.lead);
    assert_eq!(
        read.watch_ids.len(),
        1,
        "a new episode of one note: {read:?}"
    );
    lane.remove(lane.reader.person.0);
    assert!(
        nothing_due(&lane.read(lane.lead)),
        "its reader is out of the room"
    );
    assert!(
        lane.plain_ids(lane.lead).is_empty(),
        "by the core's check of the room too"
    );
    assert!(accepted(&lane.refresh(inbox)).iter().all(|taken| !*taken));
    lane.join(lane.reader.person.0);
    assert_eq!(
        lane.read(lane.lead).watch_ids,
        read.watch_ids,
        "hidden, not lost"
    );
    assert_eq!(lane.plain_ids(lane.lead), read.watch_ids);
    let retargeted = Rule {
        lead: lane.third,
        ..inbox.clone()
    };
    lane.rules(&[&retargeted]);
    assert!(
        nothing_due(&lane.read(lane.lead)),
        "the rule names another lead"
    );
    let third = lane.read(lane.third);
    assert!(
        third.watch_ids.is_empty(),
        "nothing it watched for the lead before"
    );
    retargeted
}

/// A count must hold the threshold for the rule's duration in vault time before a hit is due, as
/// the wake reads it, with no other sample; and a sample below the threshold ends the episode.
fn held_for_its_duration(lane: &mut Lane, rules: &[&Rule]) {
    let slow = rules[1];
    lane.rules(rules);
    assert!(
        lane.take(lane.second).taken,
        "the room's answers and timed wake, taken before"
    );
    assert!(nothing_due(&lane.read(lane.second)));
    lane.note("d", "queue", "", 150);
    lane.refresh(slow);
    assert!(nothing_due(&lane.read(lane.second)), "held for no time yet");
    lane.vault.machine.later(30_000);
    lane.refresh(slow);
    assert!(
        nothing_due(&lane.read(lane.second)),
        "held for half the duration"
    );
    lane.vault.machine.later(31_000);
    let read = lane.read(lane.second);
    assert_eq!(
        (read.line.as_str(), read.watch_ids.len()),
        ("due now: the watch slow came due", 1),
        "held for the duration in vault time, due with no other sample"
    );
    assert_eq!(lane.plain_ids(lane.second), read.watch_ids);
    lane.refresh(slow);
    assert_eq!(
        lane.read(lane.second).watch_ids,
        read.watch_ids,
        "the sample keeps the same hit"
    );
    lane.note("d", "queue", "", 50);
    lane.refresh(slow);
    assert!(
        nothing_due(&lane.read(lane.second)),
        "the episode ended below the threshold"
    );
    lane.note("d", "queue", "", 150);
    lane.refresh(slow);
    assert!(
        nothing_due(&lane.read(lane.second)),
        "a new episode holds for no time yet"
    );
}

/// Two takes read at once, of a hit due in vault time that no sample has written yet: one commits,
/// the other is refused, and the hit is spent once.
fn spent_once(lane: &mut Lane) {
    lane.vault.machine.later(61_000);
    let read = lane.read(lane.second);
    let [hit] = read.watch_ids.clone().try_into().ok().unwrap();
    lane.racer.set(Race::Hold);
    let kept = lane.call_wake(&verbs::WAKE_TAKE, lane.second);
    assert_eq!(
        refused(kept).word,
        words::NOT_BUILT,
        "the first take is kept aside"
    );
    let take = lane.take(lane.second);
    assert_eq!(
        (take.taken, take.watch_ids, take.takes),
        (true, vec![hit], read.takes + 1)
    );
    lane.racer.set(Race::Commit);
    let late = lane.call_wake(&verbs::WAKE_TAKE, lane.second);
    assert_eq!(
        refused(late).word,
        core_gate::words::STALE,
        "the take kept aside is stale"
    );
    let after = lane.read(lane.second);
    assert!(nothing_due(&after), "the hit was spent once: {after:?}");
    assert_eq!(after.takes, read.takes + 1, "and counted once");
}

/// Paused across the threshold, through many civil slots and a reopen: after the resume, one
/// present hit is due, not one for each slot missed.
fn paused_across_the_threshold(lane: &mut Lane, rules: &[&Rule]) {
    let daily = rules[2];
    lane.rules(rules);
    lane.note("e", "backlog", "", 0);
    lane.note("pause", "paused", "wake-pause", 0);
    let read = lane.read(lane.lead);
    assert_eq!((read.line.as_str(), read.watch_ids.len()), ("paused", 0));
    assert!(accepted(&lane.refresh(daily)).iter().all(|taken| *taken));
    let e = lane.note("e", "backlog", "", 2_000);
    for _ in 0..3 {
        lane.refresh(daily);
        let read = lane.read(lane.lead);
        assert_eq!((read.line.as_str(), read.watch_ids.len()), ("paused", 0));
        lane.vault.machine.later(60_000);
    }
    // Closed and opened again while paused: the note keeps one hit, not one for each slot.
    assert_eq!(hits_of(&lane.watch_rows(), e), 1);
    lane.note("resume", "resumed", "wake-pause", 0);
    let read = lane.read(lane.lead);
    assert_eq!(read.line, "due now: the watch daily came due");
    let [present] = read.watch_ids.try_into().ok().unwrap();
    let take = lane.take(lane.lead);
    assert_eq!((take.taken, take.watch_ids), (true, vec![present]));
    assert!(nothing_due(&lane.read(lane.lead)));
}
