//! What an app reads, as the JSON of the registered forms, to show a person what is closed to them: who may set a key,
//! and the asks for an opening with the very calls that answer them.

mod laboratory;
use core_base::register::Name;
use core_decls::grant::powers;
use core_decls::setting::SetBy;
use core_gate::core_body::part_a::pack::{LIST_VERBS, Nothing};
use core_gate::core_body::part_a::setting::{LIST, MOVE_MARK, MarkMove, READ};
use core_gate::core_body::part_b::checkin::{OPEN_ASKS, OpenAskSeen};
use core_gate::core_body::part_b::vault::RECEIPTS;
use core_pack_api::forms::FormWalker;
use laboratory::*;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

struct App(Name, Vec<u8>, Option<Value>);

impl FormWalker for App {
    fn form<T: Serialize + DeserializeOwned + 'static>(&mut self, name: Name) {
        if name == self.0 {
            let value: T = decode(&self.1);
            self.2 = Some(serde_json::to_value(&value).unwrap());
        }
    }
    fn bytes(&mut self, _: Name) {}
}

/// Bytes of the answer of `verb`, as an app reads them.
fn read_as(lab: &Lab, verb: &Name, bytes: Vec<u8>) -> Value {
    let form = lab.gate.verbs.get(verb).unwrap().entry.decl.output.clone();
    let mut app = App(form, bytes, None);
    core_gate_bodies::forms::all(&mut app);
    app.2.unwrap()
}

fn seen(lab: &mut Lab, who: Option<&Device>, verb: Name, args: &impl Serialize) -> Value {
    let bytes = done(lab.call(who, verb.clone(), args)).0;
    read_as(lab, &verb, bytes)
}

#[test]
fn opening_caller_marks() {
    let mut lab = Lab::with_door(Rooting::Rooted);
    // An Owner by role whose key is not of an Owner's grade: risky mark moves and Owner-answered
    // opening asks stay closed to that key.
    let bea = lab.let_in("Bea", &[]);
    lab.make_owner(&bea);
    let eve = lab.let_in_agent("Eve", &[WRITE, powers::READ]);
    for (who, second_granted) in [(OWNER, true), (Some(&eve), false)] {
        let verbs = seen(&mut lab, who, LIST_VERBS, &Nothing);
        let verbs = verbs.as_array().unwrap();
        let receipts = verbs.iter().find(|v| v["name"] == json!(RECEIPTS)).unwrap();
        // Live `owner_open` keys are retired from `pack.list_verbs`; Grant act powers govern access.
        assert!(receipts["opening"].is_null());
        let second = verbs.iter().find(|v| v["name"] == json!(SECOND)).unwrap();
        assert!(second["opening"].is_null());
        assert_eq!(second["granted"], json!(second_granted));
    }

    // Who may set a key is on the key's own reading and in the list; bytes from before the mark read without it.
    let keys = &lab.gate.tables.keys;
    let normal = keys.iter().find(|k| k.set_by == SetBy::Normal);
    let key = normal.unwrap().name.clone();
    refused(lab.call(
        &bea,
        MOVE_MARK,
        &MarkMove {
            key: key.clone(),
            to: SetBy::Risky,
        },
    ));
    for mark in [SetBy::Normal, SetBy::Risky] {
        if mark == SetBy::Risky {
            let (key, to) = (key.clone(), SetBy::Risky);
            lab.owner(MOVE_MARK, &MarkMove { key, to });
        }
        let read = seen(&mut lab, OWNER, READ, &key);
        assert_eq!((&read["key"], &read["mark"]), (&json!(key), &json!(mark)));
        let list = seen(&mut lab, OWNER, LIST, &());
        assert!(list.as_array().unwrap().contains(&read));
    }
    let (from, settled) = (
        core_setting::Source::Default,
        core_setting::SlotStanding::Settled,
    );
    let old = (
        key.clone(),
        core_decls::setting::Value::Int(1),
        from,
        settled,
    );
    assert!(read_as(&lab, &READ, encode(&old))["mark"].is_null());

    lab.asks_opening(&eve, &WRITE, Some("one"));
    lab.asks_opening(&eve, &SECOND, None);
    assert_eq!(seen(&mut lab, Some(&eve), OPEN_ASKS, &()), json!([]));
    assert_eq!(seen(&mut lab, Some(&bea), OPEN_ASKS, &()), json!([]));
    let shown = seen(&mut lab, OWNER, OPEN_ASKS, &());
    let asks: Vec<OpenAskSeen> = serde_json::from_value(shown.clone()).unwrap();
    assert_eq!(asks.len(), 2);
    for (ask, shown) in asks.iter().zip(shown.as_array().unwrap()) {
        let asked = ask.opening.as_ref().unwrap();
        assert_eq!(shown["opening"]["requester"], json!(eve.person));
        let calls = shown["opening"]["choices"].as_array().unwrap();
        let names = calls.iter().map(|c| c["call_name"].as_str().unwrap());
        assert!(names.eq(asked.choices.iter().map(|c| c.call_name.as_str())));
    }
    // An ask with no opening beside one with it does not shift the bytes that follow.
    let mut mixed = asks;
    mixed[0].opening = None;
    assert_eq!(read_as(&lab, &OPEN_ASKS, encode(&mixed)), json!(mixed));
}
