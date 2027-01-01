//! What an app reads, as the JSON of the registered forms, to show a person what is closed to them: who may set a key,
//! and the asks for an opening with the very calls that answer them.

use crate::laboratory::*;
use core_base::register::Name;
use core_checkin::{ProofKind, Reply};
use core_decls::grant::{Holder, powers};
use core_decls::setting::SetBy;
use core_gate::core_body::part_a::pack::{LIST_VERBS, Nothing};
use core_gate::core_body::part_a::setting::{LIST, MOVE_MARK, MarkMove, READ};
use core_gate::core_body::part_b::act_switch::{WHO_MAY, WhoMayAnswer, WhoMayArgs};
use core_gate::core_body::part_b::checkin::{OPEN_ASKS, OpenAskSeen};
use core_gate::core_body::part_b::machine::SET_NAME;
use core_gate::core_body::part_b::people::{RENAME, RenameArgs};
use core_gate::core_body::part_b::vault::{RECEIPTS, ReceiptsAsk, ReceiptsPage};
use core_gate_read::opening::{OpeningBinding, OpeningRequest, REQUEST_OPENING, normalize_reach};
use core_pack_api::forms::FormWalker;
use core_rows::scope::Moment;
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

fn check_access(lab: &mut Lab, who: Option<&Device>, owner_access: bool, read: bool) {
    let verbs = seen(lab, who, LIST_VERBS, &Nothing);
    let verbs = verbs.as_array().unwrap();
    for (name, granted) in [
        (RECEIPTS, read),
        (SECOND, owner_access),
        (SET_NAME, owner_access),
    ] {
        let verb = verbs.iter().find(|v| v["name"] == json!(name)).unwrap();
        assert!(verb["opening"].is_null(), "legacy key for {name}");
        assert_eq!(verb["granted"], json!(granted), "{name}");
    }
    let query = ReceiptsAsk {
        from: Moment(0),
        to: Moment(u64::MAX),
        after: None,
    };
    let page: ReceiptsPage = lab.read(who, RECEIPTS, &query);
    assert_eq!(!page.receipts.is_empty(), owner_access);
}

fn sees_owner(lab: &mut Lab, who: Option<&Device>) -> bool {
    let answer: WhoMayAnswer = lab.read(who, WHO_MAY, &WhoMayArgs { verb: Some(SECOND) });
    answer.acts[0]
        .holders
        .iter()
        .any(|h| h.holder == Holder::person(lab.owner))
}

#[test]
fn opening_caller_marks() {
    let mut lab = Lab::with_door(Rooting::Rooted);
    // An Owner by role whose key is not of an Owner's grade: Owner act-power verbs, direct Owner
    // bases, risky mark moves, and Owner-answered opening asks all stay closed to that key.
    let bea = lab.let_in("Bea", &[]);
    lab.make_owner(&bea);
    let eve = lab.let_in_agent("Eve", &[WRITE, powers::READ]);
    lab.assert_needs_power(&bea, SECOND, &"by-bea");
    assert_eq!(lab.marked("by-bea"), None);
    done(lab.call(OWNER, SECOND, &"by-owner"));
    assert_eq!(lab.marked("by-owner"), Some(Holder::person(lab.owner)));

    check_access(&mut lab, OWNER, true, true);
    check_access(&mut lab, Some(&bea), false, false);
    check_access(&mut lab, Some(&eve), false, true);
    assert!(sees_owner(&mut lab, OWNER));
    assert!(!sees_owner(&mut lab, Some(&bea)));

    let rename = |label: &str| RenameArgs {
        person: eve.person,
        label: label.into(),
    };
    refused(lab.call(&bea, RENAME, &rename("EveByBea")));
    done(lab.call(OWNER, RENAME, &rename("EveByOwner")));

    // `checkin.request_opening`: `OWNER` is refused as already open, while `bea` (non-owner-grade)
    // is not treated as already open and may request an opening.
    let guarded_req = OpeningRequest {
        key: opening_of(&GUARDED).1,
        requester_reason: String::new(),
        target: None,
    };
    assert_eq!(
        refused(lab.call(OWNER, REQUEST_OPENING, &guarded_req)).word,
        core_checkin::words::OPENING_ALREADY_OPEN
    );
    let held_req = lab.call(&bea, REQUEST_OPENING, &guarded_req);
    lab.assert_held_for_power(held_req, &GUARDED);

    // Who may set a key is on the key's own reading and in the list; bytes from before the mark read without it.
    let keys = &lab.gate.tables.keys;
    let normal = keys.iter().find(|k| k.set_by == SetBy::Normal);
    let key = normal.unwrap().name.clone();
    let risky = MarkMove {
        key: key.clone(),
        to: SetBy::Risky,
    };
    refused(lab.call(&bea, MOVE_MARK, &risky));
    for mark in [SetBy::Normal, SetBy::Risky] {
        if mark == SetBy::Risky {
            lab.owner(MOVE_MARK, &risky);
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
    // `bea` on a non-owner-grade key is refused when answering an Owner opening ask directly,
    // both with the Owner's offered call id and even if she constructs her own bound call id.
    let ask_plain = asks
        .iter()
        .find(|a| a.opening.as_ref().is_some_and(|o| o.target.is_none()))
        .unwrap();
    let asked_plain = ask_plain.opening.as_ref().unwrap();
    assert_eq!(
        refused(lab.choose(&bea, asked_plain, Reply::Deny)).word,
        core_checkin::words::OTHER_EFFECT
    );
    let ask_row = lab.ask_row(ask_plain.ask);
    let held_row = lab.pending(core_gate::HeldId(ask_row.act.held_act));
    let bea_binding = OpeningBinding {
        vault: lab.gate.folded.vault.vault(),
        machine: lab.gate.machine,
        ask: ask_row.id,
        owner: bea.person,
        owner_kind: core_people::PersonKind::Human,
        requester: ask_row.asker,
        fork: ask_row.fork,
        place: held_row.place,
        reach: normalize_reach(ask_row.act.reach),
        source: asked_plain.source.clone(),
        proposal: held_row.call,
        request: OpeningRequest {
            key: asked_plain.key.clone(),
            requester_reason: asked_plain.requester_reason.clone(),
            target: None,
        },
        effect: Some(held_row.effect),
        named: Vec::new(),
    };
    let bea_call = core_gate::CallId::of(&[bea_binding
        .call_name(Reply::Deny, ProofKind::HolderKey)
        .as_bytes()]);
    let bea_args = lab.answer_to(asked_plain, Reply::Deny);
    assert_eq!(
        refused(lab.answer_by(&bea, asked_plain, &bea_args, bea_call)).word,
        core_people::words::NOT_OWNER_GRADE
    );
    done(lab.choose(OWNER, asked_plain, Reply::Deny));
    // An ask with no opening beside one with it does not shift the bytes that follow.
    let mut mixed = asks;
    mixed[0].opening = None;
    assert_eq!(read_as(&lab, &OPEN_ASKS, encode(&mixed)), json!(mixed));

    // A second Owner proved by an owner-grade key gets direct Owner access in the Rooted vault.
    let cara = lab.second_owner("Cara");
    done(lab.call(&cara, SECOND, &"by-cara"));
    assert_eq!(lab.marked("by-cara"), Some(cara.holder()));
    check_access(&mut lab, Some(&cara), true, true);
}

#[test]
fn unrooted_owner_keeps_direct_owner_access() {
    let mut lab = Lab::with_door(Rooting::Unrooted);
    done(lab.call(OWNER, SECOND, &"unrooted"));
    assert_eq!(lab.marked("unrooted"), Some(Holder::person(lab.owner)));
    check_access(&mut lab, OWNER, true, true);
    assert!(sees_owner(&mut lab, OWNER));
}
