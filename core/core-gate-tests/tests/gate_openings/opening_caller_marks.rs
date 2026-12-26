//! What an app reads, as the JSON of the registered forms, to show a person what is closed to them: who may set a key,
//! and the asks for an opening with the very calls that answer them.

#[path = "../laboratory/mod.rs"]
mod laboratory;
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

fn all_receipts() -> ReceiptsAsk {
    ReceiptsAsk {
        from: Moment(0),
        to: Moment(u64::MAX),
        after: None,
    }
}

#[test]
fn opening_caller_marks() {
    let mut lab = Lab::with_door(Rooting::Rooted);
    // An Owner by role whose key is not of an Owner's grade: Owner act-power verbs, direct Owner
    // bases, risky mark moves, and Owner-answered opening asks all stay closed to that key.
    let bea = lab.let_in("Bea", &[]);
    lab.make_owner(&bea);
    let eve = lab.let_in_agent("Eve", &[WRITE, powers::READ]);
    for (who, owner_verbs_granted, receipts_granted) in [
        (OWNER, true, true),
        (Some(&bea), false, false),
        (Some(&eve), false, true),
    ] {
        let verbs = seen(&mut lab, who, LIST_VERBS, &Nothing);
        let verbs = verbs.as_array().unwrap();
        let receipts = verbs.iter().find(|v| v["name"] == json!(RECEIPTS)).unwrap();
        // Live `owner_open` keys are retired from `pack.list_verbs`; Grant act powers govern access.
        assert!(receipts["opening"].is_null());
        assert_eq!(receipts["granted"], json!(receipts_granted));
        let second = verbs.iter().find(|v| v["name"] == json!(SECOND)).unwrap();
        assert!(second["opening"].is_null());
        assert_eq!(second["granted"], json!(owner_verbs_granted));
        let set_name = verbs.iter().find(|v| v["name"] == json!(SET_NAME)).unwrap();
        assert!(set_name["opening"].is_null());
        assert_eq!(set_name["granted"], json!(owner_verbs_granted));
    }

    // Direct runtime calls: `bea` (non-owner-grade key) never receives `GrantBasis::Owner` on
    // Owner act-power verbs (`SECOND`, `vault.receipts`) or `direct_owner_basis` verbs
    // (`grant.who_may`, `people.rename`, `checkin.answer`), while `OWNER` succeeds.
    let held_second = lab.call(&bea, SECOND, &"by-bea");
    lab.assert_held_for_power(held_second, &SECOND);
    assert_eq!(lab.marked("by-bea"), None);
    done(lab.call(OWNER, SECOND, &"by-owner"));
    assert_eq!(lab.marked("by-owner"), Some(Holder::person(lab.owner)));

    let owner_receipts: ReceiptsPage = decode(&done(lab.call(OWNER, RECEIPTS, &all_receipts())).0);
    assert!(!owner_receipts.receipts.is_empty());
    let bea_receipts: ReceiptsPage = decode(&done(lab.call(&bea, RECEIPTS, &all_receipts())).0);
    assert!(bea_receipts.receipts.is_empty());
    let eve_receipts: ReceiptsPage = decode(&done(lab.call(&eve, RECEIPTS, &all_receipts())).0);
    assert!(eve_receipts.receipts.is_empty());

    let who_second = WhoMayArgs { verb: Some(SECOND) };
    let owner_who: WhoMayAnswer = decode(&done(lab.call(OWNER, WHO_MAY, &who_second)).0);
    assert!(
        owner_who.acts[0]
            .holders
            .iter()
            .any(|h| h.holder == Holder::person(lab.owner))
    );
    let bea_who: WhoMayAnswer = decode(&done(lab.call(&bea, WHO_MAY, &who_second)).0);
    assert!(
        !bea_who.acts[0]
            .holders
            .iter()
            .any(|h| h.holder == Holder::person(lab.owner))
    );

    refused(lab.call(
        &bea,
        RENAME,
        &RenameArgs {
            person: eve.person,
            label: "EveByBea".into(),
        },
    ));
    done(lab.call(
        OWNER,
        RENAME,
        &RenameArgs {
            person: eve.person,
            label: "EveByOwner".into(),
        },
    ));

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
    let (ask_row, _) = core_checkin::read_ask(&lab.rows(), ask_plain.ask).unwrap();
    let (held_row, _) =
        core_gate::call::read_held(&lab.rows(), &core_gate::HeldId(ask_row.act.held_act)).unwrap();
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
    let verbs = seen(&mut lab, Some(&cara), LIST_VERBS, &Nothing);
    let verbs = verbs.as_array().unwrap();
    let second = verbs.iter().find(|v| v["name"] == json!(SECOND)).unwrap();
    let receipts = verbs.iter().find(|v| v["name"] == json!(RECEIPTS)).unwrap();
    assert_eq!(second["granted"], json!(true));
    assert_eq!(receipts["granted"], json!(true));
    done(lab.call(&cara, SECOND, &"by-cara"));
    assert_eq!(lab.marked("by-cara"), Some(cara.holder()));
    let cara_receipts: ReceiptsPage = decode(&done(lab.call(&cara, RECEIPTS, &all_receipts())).0);
    assert!(!cara_receipts.receipts.is_empty());
}

#[test]
fn unrooted_owner_keeps_direct_owner_access() {
    let mut lab = Lab::with_door(Rooting::Unrooted);
    let verbs = seen(&mut lab, OWNER, LIST_VERBS, &Nothing);
    let verbs = verbs.as_array().unwrap();
    let second = verbs.iter().find(|v| v["name"] == json!(SECOND)).unwrap();
    let receipts = verbs.iter().find(|v| v["name"] == json!(RECEIPTS)).unwrap();
    assert_eq!(second["granted"], json!(true));
    assert_eq!(receipts["granted"], json!(true));
    done(lab.call(OWNER, SECOND, &"unrooted"));
    assert_eq!(lab.marked("unrooted"), Some(Holder::person(lab.owner)));
    let page: ReceiptsPage = decode(&done(lab.call(OWNER, RECEIPTS, &all_receipts())).0);
    assert!(!page.receipts.is_empty());
    let who: WhoMayAnswer =
        decode(&done(lab.call(OWNER, WHO_MAY, &WhoMayArgs { verb: Some(SECOND) })).0);
    assert!(
        who.acts[0]
            .holders
            .iter()
            .any(|h| h.holder == Holder::person(lab.owner))
    );
}
