//! Compare room and turn exchanges through the JSON codecs registered at the door.
use crate::laboratory::*;
use core_gate::core_body::part_a::scope::History;
use core_pack_api::FormWalker;
use pack_talk::forms::*;
use pack_talk::{declaration, verbs};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::collections::BTreeMap;

type ToBytes = fn(Value) -> Vec<u8>;
type ToText = fn(&[u8]) -> String;

/// Exercise the codecs registered for the door's form names.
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

struct ExchangeRoom {
    lab: Lab,
    door: Door,
}

impl ExchangeRoom {
    fn read(&mut self, who: Who, verb: &Name, args: Value) -> (Vec<u8>, String) {
        let declared = declaration();
        let declared = declared.verbs.iter().find(|v| v.name == *verb).unwrap();
        let (encode, _) = self.door.0[&declared.input];
        let (_, to_text) = self.door.0[&declared.output];
        let answer = self
            .lab
            .call_raw(self.lab.room.place, who, verb.clone(), encode(args));
        let bytes = done(answer, verb).0;
        let text = to_text(&bytes);
        (bytes, text)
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
fn asked(room: &mut ExchangeRoom, who: Who, turns: &[(Id, Option<&str>)]) {
    let id = room.lab.room.id;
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
fn unasked(room: &mut ExchangeRoom) {
    let id = room.lab.room.id;
    let (bytes, text) = room.read(None, &verbs::READ_ROOM, json!({"room": id}));
    let ask = json!({"room": id, "exchange": false});
    let said_no = room.read(None, &verbs::READ_ROOM, ask);
    assert_eq!(said_no, (bytes.clone(), text.clone()));
    assert_eq!(
        room.lab.output(None, verbs::READ_ROOM, &room_args(id)),
        bytes
    );
    let (read, rest) = postcard::take_from_bytes::<(RoomPage, Vec<WordSource>)>(&bytes).unwrap();
    assert!(rest.is_empty());
    let page = serde_json::to_string(&read.0).unwrap();
    let page = page.strip_suffix('}').unwrap();
    let sources = serde_json::to_string(&read.1).unwrap();
    assert_eq!(text, format!("{page},\"word_sources\":{sources}}}"));
    assert!(!text.contains("\"exchange\":"), "{text}");
}

fn scenario(indexed: bool) {
    let mut lab = Lab::open();
    let child = lab.make_room(inside(lab.room.place, "exchanges"));
    lab.enter(child);
    let lead = Some(lab.person("lead").key);
    let post = |lab: &mut Lab, external: &str, call: &str, continues| {
        let placing = TurnPlacing {
            continues,
            ..lab.to(&[])
        };
        let parts = framed(external, call)
            .map(|text| PartArgs { text, quote: None })
            .into();
        let post = PostArgs {
            placing,
            parts,
            end: End::Complete,
            level: None,
        };
        lab.post_with(lead, verbs::TURN_POST, &post).turn
    };
    let text = |asked: &str| format!("text {}", field(asked));
    pack_talk::writes_room_index(indexed);
    let first = post(&mut lab, &text("What is in a.md?"), "call-1", None);
    let late = lab.vault.let_in("late", Some(child.place));
    lab.join_with(late.person.0, History::FromNow);
    // A late reader cannot see the old head. The next frame references its opening by byte count.
    let asks = "And in b.md?";
    let opening = half(placing(child.id, None), &format!("On it.\nasked: {asks}"));
    let second = lab.post_with(lead, verbs::TURN_POST, &opening).turn;
    let whole = post(
        &mut lab,
        &format!("opened {}:", asks.len()),
        "call-2",
        Some(second),
    );
    assert_eq!(whole, second);
    let plain = lab.say(None, "Thank you.").turn;
    let third = post(&mut lab, &text("And in c.md?"), "call-3", None);
    pack_talk::writes_room_index(true);
    let mut door = Door::default();
    pack_talk::forms(&mut door);
    let mut room = ExchangeRoom { lab, door };
    let turns = [
        (first, Some("call-1")),
        (second, Some("call-2")),
        (plain, None),
        (third, Some("call-3")),
    ];
    asked(&mut room, None, &turns);
    asked(&mut room, Some(late.key), &turns[1..]);
    unasked(&mut room);
    // A limit is the most of a body a read gives, so its headers are the same asked or not.
    let headers = json!({"room": child.id, "limit": 0});
    let headers = room.read(None, &verbs::READ_ROOM, headers);
    let ask = json!({"room": child.id, "limit": 0, "exchange": true});
    assert_eq!(room.read(None, &verbs::READ_ROOM, ask), headers);
}

#[test]
fn a_room_read_gives_each_framed_turn_the_exchange_its_own_read_gives() {
    scenario(true);
    scenario(false);
}
