//! A room read that asks for exchanges gives each framed turn what that turn's own read gives; one
//! that does not ask gives the answer it always gave. Both by the types the door reads the forms
//! with, in an indexed room and in one from before the index.

use core_gate::core_body::part_a::scope::{ADD_TO_ROOM, History, MAKE_ROOM, Nothing, RoomAdd};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::{Axis, Place};
use core_pack_api::{ActInput, FormWalker};
use pack_talk::forms::{
    End, PartArgs, PostArgs, Posted, ReadRoomArgs, RoomPage, TurnPlacing, WordSource,
};
use pack_talk::{body, declaration, verbs};
use proofs_host::{Build, LetIn, Vault, decode, done};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;

type ToBytes = fn(Value) -> Vec<u8>;
type ToText = fn(&[u8]) -> String;

/// What the door does with each form, by the type registered for it: a call's JSON to bytes, an
/// answer's bytes to JSON.
#[derive(Default)]
struct Door(BTreeMap<Name, (ToBytes, ToText)>);

impl FormWalker for Door {
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
        self.0.insert(name, (to_bytes::<T>, to_text::<T>));
    }
    fn bytes(&mut self, _: Name) {}
}

fn to_bytes<T: Serialize + DeserializeOwned>(args: Value) -> Vec<u8> {
    raw(&serde_json::from_value::<T>(args).expect("the call's JSON"))
}

fn to_text<T: Serialize + DeserializeOwned>(answer: &[u8]) -> String {
    serde_json::to_string(&decode::<T>(answer)).expect("the answer in JSON")
}

fn raw(args: &impl Serialize) -> Vec<u8> {
    postcard::to_allocvec(args).unwrap()
}

fn frame(place: Option<Place>, args: Vec<u8>) -> ActInput {
    ActInput {
        place,
        args,
        ..ActInput::default()
    }
}

struct Room {
    vault: Vault,
    door: Door,
    place: Place,
    room: Id,
    head: Option<Id>,
}

impl Room {
    fn new() -> Self {
        const TEST: Purpose = Purpose::new("talk.room_read_exchanges_test");
        let mut vault = Vault::open(Build::default().with_pack(declaration(), body()));
        vault.install(&declaration());
        vault.never_ask_for_reversible_work();
        let mut door = Door::default();
        pack_talk::forms(&mut door);
        let place = Place {
            relationship: Axis::One(Id::of(TEST, &[b"room"])),
            ..Place::whole_world(Id::of(TEST, &[b"world"]))
        };
        let made = vault.owner_frame(MAKE_ROOM, frame(Some(place), raw(&Nothing)), place);
        let room = decode(&done(made, &MAKE_ROOM).0);
        Self {
            vault,
            door,
            place,
            room,
            head: None,
        }
    }

    fn member(&mut self, label: &str, history: History) -> LetIn {
        let who = self.vault.let_in(label, Some(self.place));
        let add = RoomAdd {
            room: self.room,
            who: who.person.0,
            history,
            role: None,
        };
        let input = frame(Some(self.place), raw(&add));
        let answer = self.vault.owner_frame(ADD_TO_ROOM, input, self.place);
        self.vault.done_or_confirmed(answer, &ADD_TO_ROOM);
        who
    }

    fn call(&mut self, who: Option<&LetIn>, verb: &Name, input: ActInput) -> Vec<u8> {
        let key = who.map(|w| w.key);
        let answer = self.vault.call(key, verb.clone(), input, self.place);
        done(answer, verb).0
    }

    /// A new turn of `who`, or the rest of the turn it `continues`.
    fn post(
        &mut self,
        who: Option<&LetIn>,
        parts: &[String],
        end: End,
        continues: Option<Id>,
    ) -> Id {
        let placing = TurnPlacing {
            room: self.room,
            head: self.head,
            thread: None,
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues,
            regenerates: None,
            started_session: None,
        };
        let part = |text: &String| PartArgs {
            text: text.clone(),
            quote: None,
        };
        let args = PostArgs {
            placing,
            parts: parts.iter().map(part).collect(),
            end,
            level: None,
        };
        let input = frame(Some(self.place), raw(&args));
        let posted: Posted = decode(&self.call(who, &verbs::TURN_POST, input));
        self.head = posted.head;
        posted.turn
    }

    /// A read as the door makes it: JSON in, the answer's bytes and their JSON out.
    fn read(&mut self, who: Option<&LetIn>, verb: &Name, args: Value) -> (Vec<u8>, String) {
        let declared = declaration();
        let declared = declared.verbs.iter().find(|v| v.name == *verb).unwrap();
        let (to_bytes, _) = self.door.0[&declared.input];
        let (_, to_text) = self.door.0[&declared.output];
        let answer = self.call(who, verb, frame(None, to_bytes(args)));
        let text = to_text(&answer);
        (answer, text)
    }
}

fn field(text: &str) -> String {
    format!("{}:{text}", text.len())
}

/// A turn as the recorder frames it, one part for each record: what was asked (`external`), then
/// the lead's work, with one tool called as `call`.
fn framed(external: &str, call: &str) -> [String; 5] {
    let id = field(call);
    let name = field("read_file");
    let input = field(r#"{"path":"a.md"}"#);
    let result = field("one line\nend 0:");
    let (first, last) = (field("I look first."), field("It holds one line."));
    let note = field("seat lead");
    [
        format!("[oneiron.exchange/1]\nexternal {external}"),
        format!("\nlead text {first}"),
        format!("\nlead tool_call {id}{name}{input}"),
        format!("\nlead tool_result {id}{result}"),
        format!("\nlead text {last}\nend {note}"),
    ]
}

/// Asked, each framed turn holds what `who` is given by that turn's own read and the plain turn
/// holds nothing. With the exchanges taken off, the page is the one `who` is given unasked.
fn asked(room: &mut Room, who: Option<&LetIn>, turns: &[(Id, Option<&str>)]) {
    let id = room.room;
    let ask = json!({"room": id, "exchange": true});
    let (_, text) = room.read(who, &verbs::READ_ROOM, ask);
    let mut page: Value = serde_json::from_str(&text).unwrap();
    let shown = page["turns"].as_array_mut().unwrap();
    assert_eq!(shown.len(), turns.len(), "{text}");
    for (shown, (turn, call)) in shown.iter_mut().zip(turns) {
        assert_eq!(shown["turn"], json!(turn));
        let ask = json!({"room": id, "turn": turn});
        let (_, own) = room.read(who, &verbs::READ_TURN, ask);
        let own: Value = serde_json::from_str(&own).unwrap();
        let exchange = shown.as_object_mut().unwrap().remove("exchange");
        let Some(call) = call else {
            assert_eq!((exchange, &own["exchange"]), (None, &Value::Null));
            continue;
        };
        let exchange = exchange.expect("a framed turn's exchange");
        assert_eq!(exchange, own["exchange"]);
        let work = &exchange[1]["parts"];
        assert_eq!(work[1]["kind"], "tool_call");
        assert_eq!(work[1]["call_id"], *call);
        assert_eq!(work[2]["kind"], "tool_result");
    }
    let (_, unasked) = room.read(who, &verbs::READ_ROOM, json!({"room": id}));
    assert_eq!(page, serde_json::from_str::<Value>(&unasked).unwrap());
}

/// Not asked, by JSON that leaves `exchange` out or says `false` or by a caller from before the
/// field, the answer is to the byte what it was: the page, then its word sources, then nothing.
fn unasked(room: &mut Room) {
    let id = room.room;
    let (bytes, text) = room.read(None, &verbs::READ_ROOM, json!({"room": id}));
    let ask = json!({"room": id, "exchange": false});
    let said_no = room.read(None, &verbs::READ_ROOM, ask);
    assert_eq!(said_no, (bytes.clone(), text.clone()));
    let before = ReadRoomArgs {
        room: id,
        after: None,
        rows: None,
        order: None,
        limit: None,
    };
    let input = frame(None, raw(&before));
    assert_eq!(room.call(None, &verbs::READ_ROOM, input), bytes);

    let (read, rest) = postcard::take_from_bytes::<(RoomPage, Vec<WordSource>)>(&bytes).unwrap();
    assert!(rest.is_empty());
    let page = serde_json::to_string(&read.0).unwrap();
    let page = page.strip_suffix('}').unwrap();
    let sources = serde_json::to_string(&read.1).unwrap();
    assert_eq!(text, format!("{page},\"word_sources\":{sources}}}"));
    assert!(!text.contains("\"exchange\":"), "{text}");
}

fn scenario(indexed: bool) {
    let mut room = Room::new();
    let lead = room.member("lead", History::Full);
    let text = |asked: &str| format!("text {}", field(asked));
    pack_talk::writes_room_index(indexed);
    let parts = framed(&text("What is in a.md?"), "call-1");
    let first = room.post(Some(&lead), &parts, End::Complete, None);
    let late = room.member("late", History::FromNow);
    // The head from before `late` is not shown to everyone in the room now.
    room.head = None;
    // A lead's turn opens with what was asked of it, and its frame names those bytes.
    let asks = "And in b.md?";
    let opening = [format!("On it.\nasked: {asks}")];
    let second = room.post(Some(&lead), &opening, End::Incomplete, None);
    let parts = framed(&format!("opened {}:", asks.len()), "call-2");
    let whole = room.post(Some(&lead), &parts, End::Complete, Some(second));
    assert_eq!(whole, second);
    let plain = ["Thank you.".to_string()];
    let plain = room.post(None, &plain, End::Complete, None);
    let parts = framed(&text("And in c.md?"), "call-3");
    let third = room.post(Some(&lead), &parts, End::Complete, None);
    pack_talk::writes_room_index(true);

    let turns = [
        (first, Some("call-1")),
        (second, Some("call-2")),
        (plain, None),
        (third, Some("call-3")),
    ];
    asked(&mut room, None, &turns);
    asked(&mut room, Some(&late), &turns[1..]);
    unasked(&mut room);
    // A limit is the most of a body a read gives, so its headers are the same asked or not.
    let headers = json!({"room": room.room, "limit": 0});
    let headers = room.read(None, &verbs::READ_ROOM, headers);
    let ask = json!({"room": room.room, "limit": 0, "exchange": true});
    assert_eq!(room.read(None, &verbs::READ_ROOM, ask), headers);
}

#[test]
fn a_room_read_gives_each_framed_turn_the_exchange_its_own_read_gives() {
    scenario(true);
    scenario(false);
}
