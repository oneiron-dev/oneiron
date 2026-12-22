//! `m3-relay-binding-sets-phone-ceiling`: the direct Owner sets, on the binding itself, the highest
//! stored band his phone may show. Each test works in a vault in this process, where every stored
//! row is read back and rows of another build can be planted, and in a vault the linked `oneiron`
//! program made, over its own door with real Grants.

use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_gate::core_body::part_b::grant as grant_verbs;
use core_gate::core_body::part_b::machine::NAME_AGENT;
use core_gate::types::{CallAnswer, ReceiptEnd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::hex;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::{Give, GrantKind, Holder, Reach};
use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN};
use core_pack_api::rows::readers::Readers;
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, Draft, Expected, Row, RowKey, View};
use core_pack_api::{
    ActContext, ActInput, Answer, CompiledBody, CoreCalls, Declaration, FormWalker, HookOutcome,
    HookPoint, Pin, Version,
};
use core_secret::KeyHandle;
use pack_talk::forms::{
    Addressed, ChoiceArgs, ChoiceOption, ChoiceRec, End, Message, PartArgs, PostArgs, Posted,
    RelayBindArgs, RelayBound, RelayItem, RelayRead, RelayReadArgs, Turn, TurnPlacing,
};
use pack_talk::kept_forms::{message_body, message_row_key, turn_body, turn_of, turn_row_key};
use pack_talk::{TalkBody, body, declaration, forms, kinds, powers, verbs};
use proofs_host::{Build, LetIn, Machine, Vault, decode, done, refused_with_receipt};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const TEST: Purpose = Purpose::new("talk.relay_binding_ceiling");
const DENIED: &str = "relay.denied";
const FORM_REFUSED: &str = "host.door_frame";
/// The Owner's line for a ceiling below Sensitive, as the row words it.
const NOTICE: &str = "Below Sensitive the phone shows nothing today: \
                      addressed turns are stored at Sensitive or higher.";
/// Every way to set a ceiling, with the band the binding then holds.
const CEILINGS: [(Option<u8>, u8); 5] = [
    (None, 2),
    (Some(0), 0),
    (Some(1), 1),
    (Some(2), 2),
    (Some(3), 3),
];

/// A binding row as every build before the ceiling stored it: these fields and nothing after them.
type OldBinding = (Id, Id, Place, Id, Id, Id, String, (Moment, Vec<Id>));

fn raw<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("plain data")
}

/// Every stored binding: the row an earlier build would have written, then what stands after it.
fn bindings_of(rows: Vec<(RowKey, Row)>) -> BTreeMap<Id, (OldBinding, Vec<u8>)> {
    rows.into_iter()
        .filter(|(key, _)| key.table == kinds::RELAY_BINDING)
        .map(|(_, row)| {
            let (old, tail) =
                postcard::take_from_bytes::<OldBinding>(&row.body).expect("a binding");
            (old.0, (old, tail.to_vec()))
        })
        .collect()
}

/// The answer of a bind that keeps `band`: the old answer's bytes, and only below Sensitive a line.
fn bind_answer(binding: Id, band: u8) -> Vec<u8> {
    let notice = if band < level::SENSITIVE {
        raw(&Some(NOTICE))
    } else {
        Vec::new()
    };
    [raw(&RelayBound { binding }), notice].concat()
}

// ---------------------------------------------------------------------------------------------
// A vault in this process
// ---------------------------------------------------------------------------------------------

/// What talk's body does at the next calls instead of its own work alone.
#[derive(Clone)]
enum Step {
    /// A post puts exactly these rows and reads none: rows no post of this build writes.
    Put(Vec<Draft>),
    /// A relay read is handed this row as one with readers of its own.
    Held(RowKey, Readers),
}

type Next = Arc<Mutex<Option<Step>>>;

/// Talk's own body under a pin of the test's, with one step of the test's in front of it.
struct Steered {
    pin: Pin,
    inner: TalkBody,
    next: Next,
}

struct HeldView<'a> {
    inner: &'a dyn View,
    held: RowKey,
    readers: Readers,
}

impl HeldView<'_> {
    fn hand(&self, table: &Name, key: &[u8], row: Row) -> Row {
        if *table == self.held.table && *key == self.held.key {
            row.with_readers(Some(self.readers.clone()))
        } else {
            row
        }
    }
}

impl View for HeldView<'_> {
    fn get(&self, key: &RowKey) -> Option<Row> {
        let row = self.inner.get(key)?;
        Some(self.hand(&key.table, &key.key, row))
    }
    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let rows = self.inner.scan(table, prefix).into_iter();
        rows.map(|(key, row)| {
            let row = self.hand(table, &key, row);
            (key, row)
        })
        .collect()
    }
    fn seq(&self) -> u64 {
        self.inner.seq()
    }
}

impl CompiledBody for Steered {
    fn pin(&self) -> Pin {
        self.pin.clone()
    }
    fn call(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let step = self.next.lock().expect("the step").clone();
        match step {
            Some(Step::Put(drafts)) if *name == verbs::TURN_POST => {
                let batch = drafts.into_iter().fold(Batch::new(), |batch, draft| {
                    batch.expect(draft.key.clone(), Expected::Absent).put(draft)
                });
                Ok(Answer {
                    batch,
                    ..Answer::default()
                })
            }
            Some(Step::Held(held, readers)) if *name == verbs::RELAY_READ => {
                let view = HeldView {
                    inner: view,
                    held,
                    readers,
                };
                self.inner.call(name, cx, &view, input, core)
            }
            _ => self.inner.call(name, cx, view, input, core),
        }
    }
    fn hook(
        &self,
        hook: &Name,
        cx: &ActContext,
        view: &dyn View,
        point: &HookPoint,
    ) -> Result<Vec<HookOutcome>, Refusal> {
        self.inner.hook(hook, cx, view, point)
    }
    fn reads_input(&self, verb: &Name, input: &[u8]) -> bool {
        self.inner.reads_input(verb, input)
    }
}

/// One mail of the lead to the Owner, in the order the room holds it.
struct Mail {
    band: u8,
    item: RelayItem,
}

/// What a mail reads as: a text where it answers the Owner, and an ask where it does not.
fn item_of(turn: Id, text: &str, reply: bool) -> RelayItem {
    let text = text.into();
    if reply {
        RelayItem::Text { turn, text }
    } else {
        RelayItem::Ask { turn, text }
    }
}

struct Bench {
    vault: Vault,
    next: Next,
    owner: Id,
    place: Place,
    room: Id,
    lead: LetIn,
    relay: LetIn,
    /// The Owner's first words, which the lead's replies answer.
    root: Posted,
    /// The lead's newest turn: what the next one follows.
    last: Posted,
    /// The highest band a turn of the room is stored at.
    high: u8,
}

impl Bench {
    /// A vault whose talk is `decl`, with a room of the Owner, a lead and a relay in it.
    fn open(decl: &Declaration) -> Bench {
        let next = Next::default();
        let steered = Steered {
            pin: decl.pin(),
            inner: body(),
            next: next.clone(),
        };
        let mut vault = Vault::open(Build::default().with_pack(decl.clone(), steered));
        vault.install(decl);
        vault.never_ask_for_reversible_work();
        let owner = vault.owner_person().0;
        let place = Place::whole_world(Id::of(TEST, &[b"world"]));
        let frame = |args: Vec<u8>| ActInput {
            place: Some(place),
            args,
            ..ActInput::default()
        };
        let made = vault.owner_frame(MAKE_ROOM, frame(raw(&Nothing)), place);
        let room: Id = decode(&done(made, &MAKE_ROOM).0);
        let lead = vault.let_in_agent("lead", Some(place));
        let relay = vault.let_in_agent("relay", None);
        let machine = vault.host().gate().machine();
        let log = core_vault::log::log_place();
        let named = vault.owner_answer(NAME_AGENT, &(lead.person.0, machine, None::<Id>), log);
        vault.done_or_confirmed(named, &NAME_AGENT);
        for who in [lead.person.0, relay.person.0] {
            let add = RoomAdd {
                room,
                who,
                history: History::Full,
                role: None,
            };
            done(
                vault.owner_frame(ADD_TO_ROOM, frame(raw(&add)), place),
                &ADD_TO_ROOM,
            );
        }
        let nobody = Posted {
            turn: room,
            messages: Vec::new(),
            session: room,
            head: None,
            head_moved: false,
            end: End::Complete,
        };
        let mut bench = Bench {
            vault,
            next,
            owner,
            place,
            room,
            lead,
            relay,
            root: nobody.clone(),
            last: nobody,
            high: level::SENSITIVE,
        };
        bench.root = decode(&bench.post(None, None, None, "What is next?", None));
        bench.last = bench.root.clone();
        bench
    }

    fn call<T: Serialize>(&mut self, who: Option<KeyHandle>, verb: Name, args: &T) -> CallAnswer {
        self.call_raw(who, verb, raw(args))
    }

    fn call_raw(&mut self, who: Option<KeyHandle>, verb: Name, args: Vec<u8>) -> CallAnswer {
        let frame = ActInput {
            place: Some(self.place),
            args,
            ..ActInput::default()
        };
        self.vault.call(who, verb, frame, self.place)
    }

    /// A Complete turn on the trunk: of the lead to the Owner, or of the Owner (`None`) to the lead.
    fn post(
        &mut self,
        who: Option<KeyHandle>,
        head: Option<Id>,
        answers: Option<Id>,
        text: &str,
        stated: Option<u8>,
    ) -> Vec<u8> {
        let to = if who.is_some() {
            self.owner
        } else {
            self.lead.person.0
        };
        let args = PostArgs {
            placing: TurnPlacing {
                room: self.room,
                thread: None,
                head,
                answers,
                addressed: vec![Addressed::Person(to)],
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
            },
            parts: vec![PartArgs {
                text: text.into(),
                quote: None,
            }],
            end: End::Complete,
            level: stated,
        };
        let answer = self.call(who, verbs::TURN_POST, &args);
        done(answer, &verbs::TURN_POST).0
    }

    /// The lead's ask, or with `reply` its answer to the Owner's first words. A lower band the author
    /// states is raised by the roster his post reads, and by the room's newest turn it reads too.
    fn mail(&mut self, text: &str, stated: u8, reply: bool) -> Mail {
        let (lead, head) = (Some(self.lead.key), Some(self.last.turn));
        let answers = reply.then(|| self.root.messages[0]);
        let posted: Posted = decode(&self.post(lead, head, answers, text, Some(stated)));
        let turn = posted.turn;
        self.last = posted;
        self.high = self.high.max(stated);
        Mail {
            band: self.high,
            item: item_of(turn, text, reply),
        }
    }

    /// The lead's choice card for the Owner, whose post reads the room's newest turn as well.
    fn card(&mut self, what: &str) -> Mail {
        let option = |id: &str, then: &str| ChoiceOption {
            id: id.into(),
            then: then.into(),
        };
        let options = vec![option("z-first", "Ship it"), option("a-second", "Wait")];
        let rec = Some(ChoiceRec {
            option: "a-second".into(),
            why: "Less risk".into(),
        });
        let args = ChoiceArgs {
            room: self.room,
            owner: self.owner,
            what: what.into(),
            options: options.clone(),
            rec: rec.clone(),
        };
        let answer = self.call(Some(self.lead.key), verbs::TURN_CHOICE, &args);
        let posted: Posted = decode(&done(answer, &verbs::TURN_CHOICE).0);
        let turn = posted.turn;
        self.last = posted;
        let what = what.into();
        Mail {
            band: self.high,
            item: RelayItem::Choice {
                turn,
                what,
                options,
                rec,
            },
        }
    }

    /// Puts rows through a post that reads nothing, so that the Gate takes them at any band.
    fn put(&mut self, drafts: Vec<Draft>) {
        *self.next.lock().expect("the step") = Some(Step::Put(drafts));
        self.post(Some(self.lead.key), None, None, "", None);
        *self.next.lock().expect("the step") = None;
    }

    /// A mail of the lead whose turn and message rows hold these bands, as no post writes them today.
    fn plant(&mut self, text: &str, [turn_band, message_band]: [u8; 2], reply: bool) -> Mail {
        let id = Id::of(TEST, &[b"turn", text.as_bytes()]);
        let answers = reply.then(|| self.root.messages[0]);
        let turn = Turn {
            room: self.room,
            session: self.last.session,
            author: self.lead.person.0,
            at: Moment(self.vault.now()),
            follows: Some(self.last.turn),
            thread: None,
            answers,
            addressed_to: vec![self.owner],
            once_for: None,
            regenerates: None,
            asks_again: None,
            started_session: None,
            end: End::Complete,
            mark: None,
        };
        let message = Message {
            turn: id,
            order: 0,
            parent: None,
            answers,
            quote: None,
            end: Some(End::Complete),
        };
        let words = Id::of(TEST, &[b"message", text.as_bytes()]);
        let turn_row = turn_body(&turn, String::new(), turn_band).expect("a turn");
        let message_row =
            message_body(self.room, &message, text.into(), message_band).expect("a message");
        let drafts = vec![
            Draft::in_form(
                turn_row_key(self.room, id),
                TABLE_TURN,
                self.place,
                &turn_row,
            )
            .expect("a turn row"),
            Draft::in_form(
                message_row_key(self.room, id, words),
                TABLE_MESSAGE,
                self.place,
                &message_row,
            )
            .expect("a message row"),
        ];
        self.put(drafts);
        Mail {
            band: turn_band.max(message_band),
            item: item_of(id, text, reply),
        }
    }

    /// One expiring Delegate Grant for the relay at the room's place.
    fn grant(&mut self) -> Id {
        let give = Give::new(
            Holder::person(self.relay.person),
            None,
            BTreeSet::from([powers::RELAY_READ, powers::RELAY_PRESS]),
            Reach::At(self.place),
            GrantKind::Delegate {
                ends: Moment(self.vault.now() + 600_000),
            },
        );
        let log = core_vault::log::log_place();
        let answer = self.vault.owner_answer(grant_verbs::GIVE, &give, log);
        let receipt = match answer {
            CallAnswer::Done { receipt, .. } => receipt,
            CallAnswer::Held { held, receipt } => {
                self.vault.answer_the_ask_of(held);
                let ticked = self.vault.ticks(8);
                let applied = |r: &core_gate::types::Receipt| {
                    r.call == receipt.call && r.end == ReceiptEnd::Applied
                };
                ticked.into_iter().find(applied).expect("the Grant stands")
            }
            other => panic!("the Grant is given: {other:?}"),
        };
        let mut changed = receipt.changed.iter();
        let key = changed.find(|key| key.table.as_str() == "grant.grant");
        Id::from_stored(&key.expect("a Grant row").key).expect("a Grant's id")
    }

    /// The four fields of a bind, as every caller before the ceiling sends them.
    fn old_frame(&self, grant: Id, route: &str) -> Vec<u8> {
        raw(&(grant, self.room, self.lead.person.0, route))
    }

    fn bind_raw(&mut self, frame: Vec<u8>) -> CallAnswer {
        self.call_raw(None, verbs::RELAY_BIND, frame)
    }

    /// Binds a new Grant with this ceiling and checks the whole answer.
    fn bind(&mut self, route: &str, ceiling: Option<u8>, band: u8) -> Id {
        let grant = self.grant();
        let mut frame = self.old_frame(grant, route);
        frame.extend(ceiling);
        self.bound(frame, band)
    }

    fn bound(&mut self, frame: Vec<u8>, band: u8) -> Id {
        let answer = self.bind_raw(frame);
        let (output, _) = done(answer, &verbs::RELAY_BIND);
        // The answer's start is what an earlier caller reads, whatever follows it.
        let RelayBound { binding } = decode(&output);
        assert_eq!(output, bind_answer(binding, band), "band {band}");
        binding
    }

    fn read(
        &mut self,
        binding: Id,
        after: Option<&str>,
        page: Option<&str>,
        rows: u32,
    ) -> CallAnswer {
        let args = RelayReadArgs {
            binding,
            room: self.room,
            after: after.map(Into::into),
            page: page.map(Into::into),
            rows: Some(rows),
        };
        let frame = ActInput {
            args: raw(&args),
            ..ActInput::default()
        };
        let seat = Some(self.relay.key);
        self.vault.call(seat, verbs::RELAY_READ, frame, self.place)
    }

    fn page(
        &mut self,
        binding: Id,
        after: Option<&str>,
        page: Option<&str>,
        rows: u32,
    ) -> RelayRead {
        let answer = self.read(binding, after, page, rows);
        decode(&done(answer, &verbs::RELAY_READ).0)
    }

    /// Reads a binding to its end, one item to a page: a page is never empty while another follows,
    /// and the last alone gives the mark.
    fn walk(&mut self, binding: Id, after: Option<&str>) -> (Vec<RelayItem>, String) {
        let (mut items, mut next) = (Vec::new(), None::<String>);
        loop {
            let page = self.page(binding, after, next.as_deref(), 1);
            assert_eq!(page.line, None);
            assert!(page.items.len() == 1 || (items.is_empty() && page.next.is_none()));
            items.extend(page.items);
            match (page.next, page.mark) {
                (Some(on), None) => next = Some(on),
                (None, Some(mark)) => return (items, mark),
                other => panic!("a page gives one of its two cursors: {other:?}"),
            }
        }
    }

    /// The refusal every closed door of the relay gives, and that it changed no row.
    fn denied(&mut self, answer: CallAnswer) {
        let (refusal, receipt) = refused_with_receipt(answer);
        assert_eq!(refusal.word.as_str(), DENIED, "{refusal}");
        assert_eq!(refusal.why, "relay access denied");
        assert!(receipt.is_none_or(|receipt| receipt.changed.is_empty()));
    }

    fn stored(&mut self) -> Vec<(RowKey, Row)> {
        let rows = self.vault.stored_rows();
        self.vault.reopen();
        rows
    }

    /// The store holds each mail's turn at the band the test expects of it.
    fn stored_at_their_bands(&mut self, mail: &[Mail]) {
        let turns = self.stored().into_iter();
        let turns = turns.filter(|(key, _)| key.table == TABLE_TURN);
        let bands: BTreeMap<Vec<u8>, u8> = turns
            .filter_map(|(key, row)| Some((key.key, turn_of(&row)?.2)))
            .collect();
        for one in mail {
            let (RelayItem::Ask { turn, .. }
            | RelayItem::Text { turn, .. }
            | RelayItem::Choice { turn, .. }) = &one.item;
            let key = turn_row_key(self.room, *turn).key;
            assert_eq!(bands[&key], one.band, "{:?}", one.item);
        }
    }

    /// The bytes each stored binding ends with after the row an earlier build would have written.
    fn stored_caps(&mut self) -> BTreeMap<Id, Vec<u8>> {
        let bindings = bindings_of(self.stored());
        let caps = bindings.into_iter().map(|(id, (_, tail))| (id, tail));
        caps.collect()
    }
}

/// What a binding shows of `mail`: every open ask and card it may, and the texts from `since` on.
fn shown(mail: &[Mail], ceiling: u8, since: usize) -> Vec<RelayItem> {
    mail.iter()
        .enumerate()
        .filter(|(at, one)| {
            let text = matches!(one.item, RelayItem::Text { .. });
            one.band <= ceiling && (*at >= since || !text)
        })
        .map(|(_, one)| one.item.clone())
        .collect()
}

/// The forms as the pack hands them to a host: each named form's step from a call's JSON to its
/// bytes, and from an answer's bytes to the JSON a caller sees.
#[derive(Default)]
struct Walked(BTreeMap<Name, (ToBytes, ToText)>);

type ToBytes = fn(&Value) -> Result<Vec<u8>, String>;
type ToText = fn(&[u8]) -> Value;

fn to_bytes<T: Serialize + DeserializeOwned>(value: &Value) -> Result<Vec<u8>, String> {
    let typed: T = serde_json::from_str(&value.to_string()).map_err(|why| why.to_string())?;
    Ok(raw(&typed))
}

fn to_text<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Value {
    serde_json::to_value(decode::<T>(bytes)).expect("an answer in JSON")
}

impl FormWalker for Walked {
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
        self.0.insert(name, (to_bytes::<T>, to_text::<T>));
    }
    fn bytes(&mut self, _name: Name) {}
}

// ---------------------------------------------------------------------------------------------
// A vault of the linked program
// ---------------------------------------------------------------------------------------------

const OWNER: &str = "owner";
const LEAD: &str = "lead";
const RELAY: &str = "relay";
const READ: &str = "talk.relay.read";
const PRESS: &str = "talk.relay.press";

/// A folder whose vault the linked `oneiron` made and serves; every call goes through its door.
struct Linked {
    folder: Machine,
    program: PathBuf,
    node: Option<Child>,
    owner: String,
    place: Value,
    room: String,
    lead: String,
    relay: String,
    names: std::cell::Cell<u32>,
}

impl Drop for Linked {
    fn drop(&mut self) {
        self.stop();
    }
}

fn json_of(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|why| {
        let said = String::from_utf8_lossy(&output.stderr);
        panic!("the program answers in JSON ({why}): {said}")
    })
}

fn person(id: &str) -> Value {
    json!({"kind": "Person", "id": id})
}

/// The id of the one row of `table` a done call wrote.
fn row_written(reply: &Value, table: &str) -> String {
    let changed = reply["receipt"]["changed"].as_array().expect("a receipt");
    let row = changed.iter().find(|row| row["table"] == table);
    let key = &row.unwrap_or_else(|| panic!("a row of {table}: {reply}"))["key"];
    hex::encode(&serde_json::from_value::<Vec<u8>>(key.clone()).expect("a key"))
}

impl Linked {
    fn open() -> Linked {
        let program = std::env::var_os("M1_PROGRAM").map_or_else(
            || {
                let test = std::env::current_exe().expect("this test's program");
                let built = test.parent().and_then(|deps| deps.parent());
                built.expect("the target folder").join("oneiron")
            },
            PathBuf::from,
        );
        assert!(program.is_file(), "no linked {}", program.display());
        let mut v = Linked {
            folder: Machine::new(),
            program,
            node: None,
            owner: String::new(),
            place: Value::Null,
            room: String::new(),
            lead: String::new(),
            relay: String::new(),
            names: std::cell::Cell::new(0),
        };
        for who in [OWNER, LEAD, RELAY] {
            fs::create_dir(v.folder.folder().join(format!("home-{who}"))).expect("a home");
        }
        let (data, keys) = (v.folder.data(), v.folder.keys());
        let (data, keys) = (data.to_str().unwrap(), keys.to_str().unwrap());
        let made = v.run(OWNER, &["make", data, keys, "--first-person", "Owner"]);
        assert!(made.status.success(), "{made:?}");
        v.start();
        let status = json_of(&v.run(OWNER, &["status"]));
        v.owner = status["first_person"].as_str().unwrap().into();
        for pack in ["notes", "talk", "tasks"] {
            let installed = v.run(OWNER, &["install", pack]);
            assert!(installed.status.success(), "{installed:?}");
        }
        v.until(|v| {
            let listed = v.call_with(OWNER, "pack.list_verbs", false, None, &["null"]);
            let verbs = listed["output"].as_array().cloned().unwrap_or_default();
            verbs.iter().any(|verb| verb["name"] == PRESS)
        });
        v.place = json_of(&v.run(OWNER, &["id"]));
        let room = v.done(OWNER, "scope.make_room", Value::Null);
        v.room = room["output"].as_str().unwrap().into();
        let machine = status["machine"].as_str().unwrap();
        v.lead = v.agent(LEAD, machine);
        v.relay = v.agent(RELAY, machine);
        let role = json!({"holder": person(&v.lead), "role": "member", "reach": {"At": v.place}});
        v.confirmed("grant.give_role", &[&role.to_string()]);
        v
    }

    fn run(&self, who: &str, args: &[&str]) -> Output {
        let root = self.folder.folder();
        let mut program = Command::new(&self.program);
        let door = if who == OWNER { "keys/door" } else { "seats" };
        if who != OWNER {
            program.arg("--as").arg(root.join(who));
        }
        program
            .current_dir(root)
            .env_clear()
            .env("HOME", root.join(format!("home-{who}")))
            .env("M1_CONFIG", "/dev/null")
            .env("ONEIRON_DOOR", root.join(door))
            .args(args);
        program.output().expect("the linked program runs")
    }

    fn until(&self, ready: impl Fn(&Linked) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !ready(self) {
            assert!(Instant::now() < deadline, "not ready: {}", self.log());
            thread::sleep(Duration::from_millis(100));
        }
    }

    fn log(&self) -> String {
        fs::read_to_string(self.folder.folder().join("run.log")).unwrap_or_default()
    }

    fn start(&mut self) {
        let root = self.folder.folder();
        let (door, seats) = (self.folder.keys().join("door"), root.join("seats"));
        let _ = (fs::remove_file(&door), fs::remove_file(&seats));
        let mut log = fs::OpenOptions::new();
        let log = log.create(true).append(true).open(root.join("run.log"));
        let log = log.expect("the log");
        let node = Command::new(&self.program)
            .current_dir(root)
            .env_clear()
            .env("HOME", root.join("home-owner"))
            .env("M1_CONFIG", "/dev/null")
            .arg("run")
            .args([self.folder.data(), self.folder.keys()])
            .arg("--seats")
            .arg(&seats)
            .stdin(Stdio::null())
            .stdout(log.try_clone().expect("the log"))
            .stderr(log)
            .spawn()
            .expect("the linked program serves");
        self.node = Some(node);
        self.until(|v| {
            door.exists() && seats.exists() && v.run(OWNER, &["status"]).status.success()
        });
    }

    fn stop(&mut self) {
        let Some(mut node) = self.node.take() else {
            return;
        };
        self.run(OWNER, &["stop"]);
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            if node.try_wait().ok().flatten().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(50));
        }
        let _ = (node.kill(), node.wait());
    }

    /// Every row the program stored, read from its closed store; then it serves again.
    fn stored(&mut self) -> Vec<(RowKey, Row)> {
        self.stop();
        let rows = self.folder.stored_rows();
        self.start();
        rows
    }

    fn call_with(
        &self,
        who: &str,
        verb: &str,
        here: bool,
        name: Option<&str>,
        args: &[&str],
    ) -> Value {
        let place = self.place.to_string();
        let mut call = vec!["call", verb];
        if here {
            call.extend(["--place", place.as_str()]);
        }
        if let Some(name) = name {
            call.extend(["--call", name]);
        }
        call.extend(args);
        json_of(&self.run(who, &call))
    }

    fn call(&self, who: &str, verb: &str, args: Value) -> Value {
        self.call_with(who, verb, true, None, &[&args.to_string()])
    }

    fn done(&self, who: &str, verb: &str, args: Value) -> Value {
        let reply = self.call(who, verb, args);
        assert_eq!(reply["answer"], "done", "{who} {verb}: {reply}");
        reply
    }

    /// The refusal of a call, by its word and its sentence.
    fn refused(&self, who: &str, verb: &str, args: Value) -> Value {
        let reply = self.call(who, verb, args);
        assert!(reply["data"]["word"].is_string(), "{who} {verb}: {reply}");
        reply["data"].clone()
    }

    /// A call of the Owner's that he confirms by hand where Check-in asks him to.
    fn confirmed(&self, verb: &str, args: &[&str]) -> Value {
        let name = self.name("confirmed");
        let ask = |verb: &str, args: &Value| {
            self.call_with(OWNER, verb, false, None, &[&args.to_string()])
        };
        let first = self.call_with(OWNER, verb, false, Some(&name), args);
        if first["answer"] == "done" {
            return first;
        }
        assert_eq!(first["answer"], "held", "{verb}: {first}");
        let held = row_written(&first, "checkin.ask");
        let asks = ask("checkin.open_asks", &Value::Null)["output"].clone();
        let open = asks
            .as_array()
            .unwrap()
            .iter()
            .find(|one| one["ask"] == held);
        let yes = json!({
            "ask": held, "effect": open.expect("the open ask")["effect"],
            "reply": "ApproveOnce", "proof": "ConfirmByHand",
        });
        assert_eq!(ask("checkin.answer", &yes)["answer"], "done");
        let again = || self.call_with(OWNER, verb, false, Some(&name), args);
        self.until(|_| again()["answer"] == "done");
        again()
    }

    /// An agent of this machine with a key of its own, in the room, who is never asked back.
    fn agent(&self, label: &str, machine: &str) -> String {
        let owner = |verb: &str, args: Value| {
            let reply = self.call_with(OWNER, verb, false, None, &[&args.to_string()]);
            assert_eq!(reply["answer"], "done", "{verb}: {reply}");
            reply["output"].clone()
        };
        let invited = owner(
            "people.invite",
            json!({"kind": "Agent", "label": label, "lasts": 3_600_000,
                "by_link": false, "asks_account": false}),
        );
        let who = invited["person"].as_str().unwrap().to_owned();
        let invitation = &invited["invitation"];
        owner("people.accept", json!({"invitation": invitation}));
        owner(
            "machine.name_agent",
            json!({"agent": who, "machine": machine, "moved_from": null}),
        );
        let key = self.folder.folder().join(label);
        let key = self.run(
            OWNER,
            &["key", "new", key.to_str().unwrap(), "--person", &who],
        );
        let enrol = json_of(&key)["args_raw"].as_str().unwrap().to_owned();
        self.confirmed("people.enrol_key", &["--args-raw", &enrol]);
        owner(
            "checkin.write_mode_row",
            json!({"Put": {"id": who, "at": "Vault", "whom": {"Person": who},
                "about": {"Class": "checkin.class.reversible_work"}, "mode": "NeverAsk",
                "author": {"PolicyHolder": self.owner}}}),
        );
        self.done(
            OWNER,
            "scope.add_to_room",
            json!({"room": self.room, "who": who, "history": "Full", "role": null}),
        );
        who
    }

    fn grant(&self, powers: &[&str]) -> String {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let ends = now.as_millis() as u64 + 3_600_000;
        let given = self.done(
            OWNER,
            "grant.give",
            json!({"holder": person(&self.relay), "role": null, "powers": powers,
                "reach": {"At": self.place}, "kind": {"Delegate": {"ends": ends}},
                "line_maxima": {}, "widens": null}),
        );
        row_written(&given, "grant.grant")
    }

    /// A bind's arguments; `ceiling` is left out where there is none.
    fn bind_args(&self, grant: &str, route: &str, ceiling: Option<Value>) -> Value {
        let mut args =
            json!({"grant": grant, "room": self.room, "lead": self.lead, "route": route});
        if let Some(ceiling) = ceiling {
            args["ceiling"] = ceiling;
        }
        args
    }

    /// Checks the whole answer of a bind that keeps `band`, as bytes and as JSON.
    fn bound(&self, reply: &Value, band: u8) -> String {
        assert_eq!(reply["answer"], "done", "{reply}");
        let binding = reply["output"]["binding"].as_str().expect("a binding");
        let bytes = hex::decode_vec_any_case(reply["output_raw"].as_str().unwrap()).unwrap();
        let RelayBound { binding: id } = decode(&bytes);
        assert_eq!(
            (id.to_hex().as_str(), bytes),
            (binding, bind_answer(id, band))
        );
        let mut said = json!({"binding": binding});
        if band < level::SENSITIVE {
            said["notice"] = json!(NOTICE);
        }
        assert_eq!(reply["output"], said);
        binding.to_owned()
    }

    fn bind(
        &self,
        powers: &[&str],
        route: &str,
        ceiling: Option<u8>,
        band: u8,
    ) -> (String, String) {
        let grant = self.grant(powers);
        let args = self.bind_args(&grant, route, ceiling.map(Value::from));
        let reply = self.done(OWNER, "talk.relay.bind", args);
        (grant, self.bound(&reply, band))
    }

    fn post(&self, who: &str, head: &Value, answers: &Value, text: &str, stated: u8) -> Value {
        let to = if who == OWNER {
            &self.lead
        } else {
            &self.owner
        };
        let placing = json!({
            "room": self.room, "thread": null, "head": head, "answers": answers,
            "addressed": [{"Person": to}], "once_for": null, "continues": null,
            "regenerates": null, "started_session": null,
        });
        let args = json!({
            "placing": placing, "parts": [{"text": text, "quote": null}],
            "end": "Complete", "level": stated,
        });
        self.done(who, "talk.turn.post", args)["output"].clone()
    }

    fn card(&self, what: &str) -> Value {
        let args = json!({
            "room": self.room, "owner": self.owner, "what": what, "rec": null,
            "options": [{"id": "z-first", "then": "Ship it"}, {"id": "a-second", "then": "Wait"}],
        });
        self.done(LEAD, "talk.turn.choice", args)["output"].clone()
    }

    fn page(&self, binding: &str, after: Option<&str>) -> Value {
        let args = json!({"binding": binding, "room": self.room, "after": after});
        self.done(RELAY, READ, args)["output"].clone()
    }

    /// The turns a binding shows, in its order.
    fn turns(&self, binding: &str) -> Vec<Value> {
        let page = self.page(binding, None);
        let items = page["items"].as_array().expect("items");
        items.iter().map(|item| item["turn"].clone()).collect()
    }

    fn name(&self, what: &str) -> String {
        self.names.set(self.names.get() + 1);
        format!("{what} {}", self.names.get())
    }

    /// A press of `ask` says no more than one of a turn that never was says to the same seat.
    fn press_denied(&self, seat: (&str, &str), ask: &Value, option: &str) {
        let press = |ask: &Value| {
            let args = self.press_args(seat, &self.name("denied"), ask, option);
            let mut said = self.refused(RELAY, PRESS, args);
            let receipt = said["receipt"].as_object_mut().expect("a receipt");
            for its_own in ["id", "call", "at"] {
                receipt.remove(its_own);
            }
            said
        };
        let never = json!(Id::of(TEST, &[b"no such turn"]).to_hex());
        let said = press(ask);
        assert_eq!(said, press(&never), "{seat:?} {option}");
        assert_eq!(said["word"], DENIED);
        assert_eq!(said["receipt"]["changed"], json!([]));
        assert!(!said.to_string().contains(ask.as_str().unwrap()));
    }

    fn press_args(&self, seat: (&str, &str), event: &str, ask: &Value, option: &str) -> Value {
        let (binding, route) = seat;
        let source = json!({"route": route, "id": event, "at": 1_700_000_000_000u64});
        json!({"binding": binding, "room": self.room, "source": source,
            "ask": ask, "option": option})
    }
}

fn rows_in(rows: &[(RowKey, Row)], table: &Name) -> usize {
    rows.iter().filter(|(key, _)| key.table == *table).count()
}

// ---------------------------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------------------------

#[test]
fn old_binding_defaults_to_sensitive() {
    the_old_forms_keep_their_bytes();
    an_old_copy_reads_sensitive();
    an_old_frame_reads_sensitive_through_the_door();
}

/// The declaration names the same verb, forms, kinds and powers. The form the pack walks takes an
/// old call to its old bytes and a ceiling to one byte after them, and nothing else for a ceiling.
fn the_old_forms_keep_their_bytes() {
    let decl = declaration();
    let relay = |names: Vec<&Name>| -> BTreeSet<String> {
        let relay = names.into_iter().map(Name::to_string);
        relay
            .filter(|name| name.starts_with("talk.relay."))
            .collect()
    };
    let verbs_named = relay(decl.verbs.iter().map(|verb| &verb.name).collect());
    let powers_named = relay(decl.verbs.iter().map(|verb| &verb.power).collect());
    let kinds_named = relay(decl.kinds.iter().map(|kind| &kind.name).collect());
    let four = ["bind", "press", "read", "say"].map(|verb| format!("talk.relay.{verb}"));
    assert_eq!(verbs_named, BTreeSet::from(four.clone()));
    assert_eq!(powers_named, BTreeSet::from(four));
    let two = ["binding", "evidence"].map(|kind| format!("talk.relay.{kind}"));
    assert_eq!(kinds_named, BTreeSet::from(two));
    let mut binds = decl
        .verbs
        .iter()
        .filter(|verb| verb.name == verbs::RELAY_BIND);
    let bind = binds.next().expect("the bind is declared");
    assert_eq!(bind.input, forms::names::RELAY_BIND_ARGS);
    assert_eq!(bind.output, forms::names::RELAY_BOUND);
    assert_eq!(bind.power, powers::RELAY_BIND);

    let mut walked = Walked::default();
    forms(&mut walked);
    let (to_bytes, _) = walked.0[&bind.input];
    let (_, to_text) = walked.0[&bind.output];
    let [grant, room, lead, binding] = [1u8, 2, 3, 4].map(|n| Id::of(TEST, &[&[n]]));
    let route = "his phone".to_string();
    let old = RelayBindArgs {
        grant,
        room,
        lead,
        route: route.clone(),
    };
    assert_eq!(raw(&old), raw(&(grant, room, lead, route)));
    let call = |ceiling: Option<Value>| {
        let mut call = serde_json::to_value(&old).expect("a call");
        if let Some(ceiling) = ceiling {
            call["ceiling"] = ceiling;
        }
        to_bytes(&call)
    };
    assert_eq!(call(None), Ok(raw(&old)));
    for band in 0..=u8::MAX {
        assert_eq!(
            call(Some(json!(band))),
            Ok([raw(&old), vec![band]].concat())
        );
    }
    for wrong in [
        Value::Null,
        json!(1.5),
        json!(2.0),
        json!(-1),
        json!(256),
        json!("2"),
        json!(true),
        json!([2]),
    ] {
        assert!(call(Some(wrong.clone())).is_err(), "{wrong} is no band");
    }
    let id = binding.to_hex();
    assert_eq!(
        to_text(&raw(&RelayBound { binding })),
        json!({"binding": id})
    );
    assert_eq!(
        to_text(&bind_answer(binding, 1)),
        json!({"binding": id, "notice": NOTICE})
    );
}

/// The row an earlier build stored for a binding, and `tail` after it.
fn binding_row(b: &Bench, grant: Id, route: &str, tail: &[u8]) -> (Id, Draft) {
    let binding = Id::of(TEST, &[b"binding", route.as_bytes()]);
    let old: OldBinding = (
        binding,
        grant,
        b.place,
        b.room,
        b.lead.person.0,
        b.owner,
        route.into(),
        (Moment(b.vault.now()), Vec::new()),
    );
    let conversation = pack_talk::kept_forms::conversation_row_key(b.room).key;
    let key = [conversation.as_slice(), b"/relay/", &binding.to_stored()].concat();
    let body = [raw(&old), tail.to_vec()].concat();
    let key = RowKey::new(kinds::RELAY_BINDING, key);
    (
        binding,
        Draft::new(key, kinds::RELAY_BINDING, b.place, body),
    )
}

/// A copy of an earlier build holds a binding with no ceiling. The build that knows one takes that
/// copy up: the binding shows Sensitive and no more, before and after a restart, its row stays as it
/// was stored, and it still holds its Grant and its route. A row with any other ending is no
/// binding and no default.
fn an_old_copy_reads_sensitive() {
    let mut old = declaration();
    old.version = Version::new(0, 13, 0);
    let mut b = Bench::open(&old);
    let mut mail = vec![
        b.mail("Ship tonight?", 0, false),
        b.mail("Yesterday's sum", 1, true),
    ];
    let grant = b.grant();
    let (binding, row) = binding_row(&b, grant, "old phone", &[]);
    b.put(vec![row]);

    let new = declaration();
    let steered = Steered {
        pin: new.pin(),
        inner: body(),
        next: b.next.clone(),
    };
    b.vault.build = Build::default().with_pack(new.clone(), steered);
    b.vault.reopen();
    let accept = Name::new("pack.accept_upgrade");
    let frame = ActInput {
        args: new.encode(),
        ..ActInput::default()
    };
    let log = core_vault::log::log_place();
    let taken = b.vault.owner_frame(accept.clone(), frame, log);
    b.vault.done_or_confirmed(taken, &accept);
    // Open asks show whenever they were asked, texts only from the bind on.
    let since = mail.len();
    mail.push(b.mail("Today's sum", 1, true));
    mail.push(b.mail("Sealed bid?", 3, false));
    mail.push(b.mail("The bid's sum", 3, true));
    for _ in 0..2 {
        let items = b.page(binding, None, None, 10).items;
        assert_eq!(items, shown(&mail, 2, since));
        assert_eq!(items.len(), 2);
        b.vault.reopen();
    }
    assert_eq!(b.stored_caps(), BTreeMap::from([(binding, Vec::new())]));
    let other = b.grant();
    for (grant, route) in [(grant, "new phone"), (other, "old phone")] {
        let frame = [b.old_frame(grant, route), vec![3]].concat();
        let answer = b.bind_raw(frame);
        b.denied(answer);
    }

    let tails: [&[u8]; 6] = [&[4], &[level::SEALED], &[0, 0], &[1, 2], &[2, 0], &[2, 2]];
    for tail in tails {
        let route = format!("phone {tail:?}");
        let grant = b.grant();
        let (binding, row) = binding_row(&b, grant, &route, tail);
        b.put(vec![row]);
        let answer = b.read(binding, None, None, 10);
        b.denied(answer);
        let frame = b.old_frame(other, &route);
        let answer = b.bind_raw(frame);
        b.denied(answer);
    }
    for band in 0..=level::RESTRICTED {
        let route = format!("phone at {band}");
        let grant = b.grant();
        let (binding, row) = binding_row(&b, grant, &route, &[band]);
        b.put(vec![row]);
        let items = b.page(binding, None, None, 10).items;
        assert_eq!(items, shown(&mail, band, mail.len()));
    }
}

/// The bytes a caller from before the ceiling sends, and the same call in JSON, bind at Sensitive:
/// the old answer to the byte, the band beside the old row in the store, and the same after a restart.
fn an_old_frame_reads_sensitive_through_the_door() {
    let mut v = Linked::open();
    let schema = json_of(&v.run(OWNER, &["form-schema", "talk.form.relay_bind_args"]));
    let schema = &schema["schema"];
    assert!(schema["properties"]["ceiling"].is_object(), "{schema}");
    let required = json!(["grant", "room", "lead", "route"]);
    assert_eq!(schema["required"], required);

    let id = |text: &str| {
        let bytes = hex::decode_vec_any_case(text).expect("an id in hex");
        Id::from_stored(&bytes).expect("an id")
    };
    let (by_bytes, by_json) = (v.grant(&[READ]), v.grant(&[READ]));
    let frame = raw(&(id(&by_bytes), id(&v.room), id(&v.lead), "phone by bytes"));
    let raw_args = ["--args-raw", &hex::encode(&frame)];
    let reply = v.call_with(OWNER, "talk.relay.bind", true, None, &raw_args);
    let first = v.bound(&reply, 2);
    let args = v.bind_args(&by_json, "phone by json", None);
    let second = v.bound(&v.done(OWNER, "talk.relay.bind", args), 2);

    let ask = v.post(LEAD, &Value::Null, &Value::Null, "Ship tonight?", 0);
    v.post(LEAD, &ask["turn"], &Value::Null, "Sealed bid?", 3);
    let stored = bindings_of(v.stored());
    for (binding, grant, route) in [
        (&first, &by_bytes, "phone by bytes"),
        (&second, &by_json, "phone by json"),
    ] {
        let (old, tail) = &stored[&id(binding)];
        assert_eq!((old.1, old.6.as_str()), (id(grant), route));
        assert_eq!(*tail, [level::SENSITIVE]);
        assert_eq!(v.turns(binding), [ask["turn"].clone()]);
    }
}

#[test]
fn pages_check_the_stored_band() {
    every_ceiling_shows_what_is_stored_at_or_under_it();
    every_ceiling_binds_and_reads_through_the_door();
}

/// One room, one lead and one relay, bound five times. Each binding's pages hold exactly the mail
/// whose stored band is at or under its own ceiling, in the room's order, and tell nothing of the
/// rest: with hidden mail in the room its pages keep their bytes.
fn every_ceiling_shows_what_is_stored_at_or_under_it() {
    let mut b = Bench::open(&declaration());

    // No byte but a band is one, and none is moved to a near one: nothing is bound by it, and the
    // Grant and the route stay free for the bind that names a band.
    let grant = b.grant();
    let frame = b.old_frame(grant, "phone");
    for band in level::RESTRICTED + 1..=u8::MAX {
        let answer = b.bind_raw([frame.as_slice(), &[band]].concat());
        b.denied(answer);
    }
    for tail in [&[0u8, 0][..], &[1, 2], &[2, 0]] {
        let answer = b.bind_raw([frame.as_slice(), tail].concat());
        b.denied(answer);
    }
    assert!(b.stored_caps().is_empty());
    let first = b.bound(frame, 2);
    assert_eq!(b.stored_caps(), BTreeMap::from([(first, vec![2])]));

    let bound = CEILINGS.map(|(ceiling, band)| {
        let binding = b.bind(&format!("phone {ceiling:?}"), ceiling, band);
        (binding, band)
    });
    let caps = bound.map(|(binding, band)| (binding, vec![band]));
    let caps = BTreeMap::from_iter(caps.into_iter().chain([(first, vec![2])]));
    assert_eq!(b.stored_caps(), caps);
    let quiet = bound.map(|(binding, _)| b.page(binding, None, None, 10));
    assert!(
        quiet
            .iter()
            .all(|page| page.items.is_empty() && page.mark.is_some())
    );

    let mut mail = vec![
        b.mail("Ship tonight?", 0, false),
        b.card("Which build?"),
        b.mail("The sum so far", 1, true),
    ];
    for at in 0..2 {
        let page = b.page(bound[at + 1].0, None, None, 10);
        assert_eq!(
            page,
            quiet[at + 1],
            "nothing shows, and nothing tells of it"
        );
    }
    let sensitive = bound.map(|(binding, _)| b.page(binding, None, None, 1));
    mail.push(b.mail("Sealed bid?", 3, false));
    mail.push(b.mail("The bid's sum", 0, true));
    mail.push(b.card("Which bidder?"));
    b.stored_at_their_bands(&mail);
    for (at, (binding, band)) in bound.into_iter().enumerate() {
        let page = b.page(binding, None, None, 10);
        assert_eq!(page.items, shown(&mail, band, 0));
        assert_eq!(b.walk(binding, None).0, page.items);
        // The first page of one item, and its hint of a next one, read as before the hidden mail.
        if band < level::RESTRICTED {
            let again = b.page(binding, None, None, 1);
            assert_eq!(again, sensitive[at]);
        }
    }

    // Bands no post stores today compare by the same rule: Public and Private mail shows under its
    // own ceiling, a turn is held to the strictest of its rows, and a sealed one shows under none.
    let sealed = level::SEALED;
    for (text, turn_band, message_band) in [
        ("A public line", 0, 0),
        ("A private line", 1, 1),
        ("A public turn of private words", 0, 1),
        ("A public turn of restricted words", 0, 3),
        ("A restricted turn of public words", 3, 0),
        ("A sealed line", sealed, sealed),
        ("A public turn of sealed words", 0, sealed),
    ] {
        mail.push(b.plant(text, [turn_band, message_band], false));
    }
    let mut marks = Vec::new();
    for (binding, band) in bound {
        let (items, mark) = b.walk(binding, None);
        assert_eq!(items, shown(&mail, band, 0), "ceiling {band}");
        assert_eq!(b.page(binding, None, None, 20).items, items);
        marks.push(mark);
    }
    let [public, private] = [bound[1], bound[2]].map(|(binding, _)| b.walk(binding, None).0.len());
    assert_eq!((public, private), (1, 3), "0 and 1 are two ceilings");

    // A row with readers of its own shows to nobody's phone, at the highest ceiling too.
    let (highest, band) = bound[4];
    let RelayItem::Ask { turn, .. } = &mail[3].item else {
        panic!("the Restricted ask");
    };
    let readers = Readers::named([b.owner, b.lead.person.0, b.relay.person.0]);
    let held = turn_row_key(b.room, *turn);
    *b.next.lock().expect("the step") = Some(Step::Held(held, readers));
    let mut others = shown(&mail, band, 0);
    others.remove(3);
    assert_eq!(b.page(highest, None, None, 20).items, others);
    *b.next.lock().expect("the step") = None;

    // After its mark a binding gives the open asks and cards again and only later texts, each held
    // to its ceiling; another binding's cursors open nothing.
    let since = mail.len();
    mail.push(b.mail("The bid tonight", 3, true));
    mail.push(b.plant("The sum tonight", [2, 2], true));
    b.stored_at_their_bands(&mail[since..]);
    for ((binding, band), mark) in bound.into_iter().zip(&marks) {
        let (items, _) = b.walk(binding, Some(mark));
        assert_eq!(items, shown(&mail, band, since), "ceiling {band}");
    }
    let paged = b.page(highest, None, None, 1).next;
    for (after, page) in [(Some(marks[4].as_str()), None), (None, paged.as_deref())] {
        let answer = b.read(bound[3].0, after, page, 10);
        b.denied(answer);
    }
    b.vault.reopen();
    for (binding, band) in bound {
        assert_eq!(
            b.walk(binding, None).0,
            shown(&mail, band, 0),
            "ceiling {band}"
        );
    }
    assert_eq!(b.stored_caps(), caps, "no read moves a ceiling");
}

/// The same five binds over the linked door: the line only below Sensitive, each cap in the closed
/// store, each page by the stored band, and no bind by a ceiling that is not a band.
fn every_ceiling_binds_and_reads_through_the_door() {
    let mut v = Linked::open();
    let grant = v.grant(&[READ]);
    for wrong in [
        Value::Null,
        json!(1.5),
        json!(-1),
        json!(256),
        json!("2"),
        json!(true),
    ] {
        let args = v.bind_args(&grant, "phone", Some(wrong));
        assert_eq!(
            v.refused(OWNER, "talk.relay.bind", args)["word"],
            FORM_REFUSED
        );
    }
    for band in [4, level::SEALED] {
        let args = v.bind_args(&grant, "phone", Some(json!(band)));
        assert_eq!(v.refused(OWNER, "talk.relay.bind", args)["word"], DENIED);
    }
    // The Grant and the route those calls named are still free.
    let args = v.bind_args(&grant, "phone", Some(json!(0)));
    let reply = v.done(OWNER, "talk.relay.bind", args);
    let mut bound = vec![(v.bound(&reply, 0), 0)];
    for (ceiling, band) in CEILINGS {
        let route = format!("phone {ceiling:?}");
        bound.push((v.bind(&[READ], &route, ceiling, band).1, band));
    }

    let ask = v.post(LEAD, &Value::Null, &Value::Null, "Ship tonight?", 0);
    let bid = v.post(LEAD, &ask["turn"], &Value::Null, "Sealed bid?", 3);
    let card = v.card("Which bidder?");
    let page_of = |band: u8| -> Vec<Value> {
        let mail = [(&ask, 2), (&bid, 3), (&card, 3)].into_iter();
        let mail = mail.filter(|(_, stored)| *stored <= band);
        mail.map(|(turn, _)| turn["turn"].clone()).collect()
    };
    let rows = v.stored();
    let caps = bindings_of(rows).into_iter();
    let caps: BTreeMap<String, Vec<u8>> = caps.map(|(id, (_, tail))| (id.to_hex(), tail)).collect();
    let set = bound
        .iter()
        .map(|(binding, band)| (binding.clone(), vec![*band]));
    assert_eq!(caps, BTreeMap::from_iter(set));
    for (binding, band) in &bound {
        assert_eq!(v.turns(binding), page_of(*band), "ceiling {band}");
        let page = v.page(binding, None);
        assert!(page["mark"].is_string() && page["next"].is_null() && page.get("line").is_none());
        let told = ["Ship tonight?", "Sealed bid?", "Which bidder?"];
        let told = told.map(|text| page.to_string().contains(text));
        assert_eq!(told, [*band >= 2, *band >= 3, *band >= 3]);
    }

    // A paused place gives an empty page at every ceiling and moves no cursor.
    let plan = |title: &str| {
        json!({"kind": "observation", "title": title, "tags": ["wake-pause"], "about": [],
            "text": "the next wake's reason: verify the totals in the ledger",
            "overrides": {"extraction": null, "level": null, "retention": null,
                "archive_after_days": null},
            "source": "Observed", "written_from": [], "origin": null})
    };
    let highest = &bound[5].0;
    let mark = v.page(highest, None)["mark"].clone();
    v.done(OWNER, "notes.create", plan("paused"));
    let paused = v.page(highest, mark.as_str());
    assert_eq!(
        paused,
        json!({"items": [], "next": null, "mark": mark, "line": "paused"})
    );
    v.done(OWNER, "notes.create", plan("resumed"));
    assert_eq!(v.turns(highest), page_of(3));
}

/// Two agents' seats over one room and one lead: a press settles only a card its own binding shows.
#[test]
fn press_obeys_the_binding() {
    let mut v = Linked::open();
    let both = [READ, PRESS];
    let (_, plain) = v.bind(&both, "plain", None, 2);
    let (_, low) = v.bind(&both, "low", Some(0), 0);
    let (high_grant, high) = v.bind(&both, "high", Some(3), 3);
    let (_, reader) = v.bind(&[READ], "reader", Some(3), 3);
    let caps = [(&plain, 2u8), (&low, 0), (&high, 3), (&reader, 3)];
    let caps = BTreeMap::from(caps.map(|(binding, band)| (binding.clone(), vec![band])));
    let (plain, low) = ((plain.as_str(), "plain"), (low.as_str(), "low"));
    let (high, reader) = ((high.as_str(), "high"), (reader.as_str(), "reader"));

    let open = v.card("Which build?");
    let bid = v.post(LEAD, &open["turn"], &Value::Null, "Sealed bid?", 3);
    let bidder = v.card("Which bidder?");
    let bank = v.card("Which bank?");
    let all = [&open, &bid, &bidder, &bank].map(|posted| posted["turn"].clone());
    let [open_turn, _, bidder_turn, bank_turn] = &all;
    assert_eq!(v.turns(high.0), all);
    assert_eq!(v.turns(plain.0), all[..1]);
    assert!(v.turns(low.0).is_empty());

    // A card above the ceiling answers a press as a turn that never was, whatever the option, and
    // leaves no answer, winner, evidence or wake behind.
    let wake = |v: &Linked| {
        let args = json!({"room": v.room, "lead": v.lead});
        v.done(OWNER, "talk.wake.read", args)["output"]["line"].clone()
    };
    let before = v.stored();
    assert_eq!(wake(&v), "nothing due");
    v.press_denied(plain, bidder_turn, "z-first");
    v.press_denied(plain, bidder_turn, "no such option");
    v.press_denied(low, bidder_turn, "z-first");
    v.press_denied(low, open_turn, "z-first");
    v.press_denied(low, open_turn, "no such option");
    v.press_denied(reader, bidder_turn, "z-first");
    assert_eq!(wake(&v), "nothing due");
    assert_eq!(v.turns(high.0), all);
    let after = v.stored();
    for table in [
        TABLE_TURN,
        TABLE_MESSAGE,
        kinds::CHOICE_WINNER,
        kinds::RELAY_EVIDENCE,
    ] {
        assert_eq!(rows_in(&before, &table), rows_in(&after, &table), "{table}");
    }

    // Under its ceiling the same card is there to the seat: its options are, and one press wins it.
    let word = |v: &Linked, seat, ask: &Value, option: &str| {
        let args = v.press_args(seat, &v.name("press"), ask, option);
        v.refused(RELAY, PRESS, args)["word"].clone()
    };
    assert_eq!(
        word(&v, high, bidder_turn, "no such option"),
        "relay.bad_option"
    );
    let args = v
        .press_args(high, "the press", bidder_turn, "a-second")
        .to_string();
    let press = |v: &Linked| {
        let reply = v.call_with(RELAY, PRESS, true, Some("the press"), &[&args]);
        assert_eq!(reply["answer"], "done", "{reply}");
        reply["output"]["turn"].clone()
    };
    let answer = press(&v);
    let read = json!({"room": v.room, "turn": answer});
    let read = v.done(OWNER, "talk.read.turn", read)["output"].clone();
    assert_eq!(read["turn"]["row"]["author"], v.relay, "{read}");
    assert_eq!(read["turn"]["relay"]["ask"], *bidder_turn);
    assert_eq!(read["turn"]["relay"]["option"], "a-second");
    assert!(wake(&v).as_str().unwrap().starts_with("due now"));
    assert_eq!(word(&v, high, bidder_turn, "z-first"), "relay.closed");
    v.press_denied(plain, bidder_turn, "z-first");

    // The Owner's own answer in the app wins a card the same way, and closes it to every press.
    v.post(OWNER, &answer, &bank["messages"][0], "Wait", 1);
    assert_eq!(word(&v, high, bank_turn, "z-first"), "relay.closed");
    v.press_denied(plain, bank_turn, "z-first");
    // The card at Sensitive opens to the binding that names no ceiling, by the same check.
    let args = v.press_args(plain, "the open card", open_turn, "z-first");
    v.done(RELAY, PRESS, args);
    assert_eq!(v.turns(high.0), all[1..2]);
    assert!(v.turns(plain.0).is_empty());

    // A repeat of the winning press gives its first answer, after a restart too; one answer a card,
    // and no press moved a ceiling.
    assert_eq!(press(&v), answer);
    let rows = v.stored();
    assert_eq!(press(&v), answer);
    assert_eq!(rows_in(&rows, &kinds::CHOICE_WINNER), 3);
    assert_eq!(rows_in(&rows, &kinds::RELAY_EVIDENCE), 2);
    let stored = bindings_of(rows).into_iter();
    let stored = stored.map(|(id, (_, tail))| (id.to_hex(), tail));
    assert_eq!(BTreeMap::from_iter(stored), caps);

    // Another ceiling is another bind, once the first is taken back; its cards close at once.
    let last = v.card("Which day?");
    let args = json!({"grant": high_grant}).to_string();
    v.confirmed("grant.take_back", &[&args]);
    let args = json!({"binding": high.0, "room": v.room});
    let gone = [json!(DENIED), json!("grant.missing_power")];
    assert!(gone.contains(&v.refused(RELAY, READ, args)["word"]));
    assert!(gone.contains(&word(&v, high, &last["turn"], "z-first")));
    let (_, anew) = v.bind(&both, "high", None, 2);
    assert!(v.turns(&anew).is_empty());
    v.press_denied((anew.as_str(), "high"), &last["turn"], "z-first");
}
