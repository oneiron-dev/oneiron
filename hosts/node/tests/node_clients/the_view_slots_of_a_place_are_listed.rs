//! Listing the view slots of a place (`lens.slots`) at the WebSocket door: each standing slot with
//! its pack, view and newest standing version (newest first), isolation by place and Grant power,
//! cursor pagination (`after`, `count`, `more`), and zero writes (L2).

use core_pack_api::base::register::Name;
use host_node::door::ws_client::Wire;
use host_node::program::Linked;
use pack_lens::forms::{LensFile, Slot};
use pack_lens::verbs;
use pack_lens::wire::atom::{
    LensAtom, LensNode, LensText, LensTextSpan, SectionAtom, TextBlockAtom,
};
use pack_lens::wire::generated_ui::GeneratedLens;
use pack_lens::wire::wire_ids::LensAtomId;
use proofs_host::program::{Seat, output, program_is, word, world};
use proofs_host::seats::Served;
use serde_json::{Value, json};
use std::net::TcpStream;
use std::sync::Arc;

const MINUTE: u64 = 60_000;

/// One caller connected to the loopback WebSocket door.
struct Client {
    seat: Seat,
    wire: Wire<TcpStream>,
    asked: u64,
}

impl Client {
    fn open(home: &Served, seat: Seat) -> Client {
        let wire = home.connect_ws(&seat, &home.ws_door(), Some("https://app.example"));
        Client {
            seat,
            wire,
            asked: 0,
        }
    }

    fn call_reply(&mut self, home: &Served, place: &Value, verb: Name, args: Value) -> Value {
        home.machine.later(MINUTE);
        self.asked += 1;
        let call = json!({"verb": verb, "args": args, "place": place}).to_string();
        let raw = self
            .wire
            .call_reply(&self.seat.key(), self.asked, call.as_bytes())
            .expect("the WebSocket door answers");
        serde_json::from_slice(&raw).expect("a line of JSON")
    }

    #[track_caller]
    fn call(&mut self, home: &Served, place: &Value, verb: Name, args: Value) -> Value {
        output(self.call_reply(home, place, verb, args))
    }

    #[track_caller]
    fn propose(
        &mut self,
        home: &Served,
        place: &Value,
        pack: &str,
        view: &str,
        words: &str,
    ) -> Value {
        self.call(home, place, verbs::PROPOSE, lens_file(pack, view, words))["version"].take()
    }

    #[track_caller]
    fn withdraw(&mut self, home: &Served, place: &Value, version: &Value) {
        self.call(home, place, verbs::WITHDRAW, json!({"version": version}));
    }

    #[track_caller]
    fn slots(
        &mut self,
        home: &Served,
        place: &Value,
        after: Option<&Value>,
        count: Option<u32>,
    ) -> Value {
        self.call(
            home,
            place,
            verbs::SLOTS,
            json!({"after": after, "count": count}),
        )
    }
}

fn served_with_lens() -> Served {
    program_is(env!("CARGO_BIN_EXE_host-node"));
    let home = Served::changed(Linked::default, "", |opening| {
        opening.compiled.push(pack_lens::declaration());
        opening.bodies.push(Arc::new(pack_lens::body()));
        opening.forms.push(pack_lens::forms);
    });
    home.install("lens");
    home
}

fn lens_file(pack: &str, view: &str, words: &str) -> Value {
    let text = |s: &str| LensText::new(s).expect("a text");
    let leaf = LensNode::with_fallback_text(
        LensAtomId::new("leaf").expect("an id"),
        LensAtom::TextBlock(TextBlockAtom {
            spans: vec![LensTextSpan::Literal(text(words))],
        }),
        text(words),
    );
    let mut root = LensNode::with_fallback_text(
        LensAtomId::new("root").expect("an id"),
        LensAtom::DossierSection(SectionAtom {
            title: text(view),
            lines: Vec::new(),
        }),
        text(view),
    );
    root.children.push(leaf);
    let tree = serde_json::to_string(&GeneratedLens::new(root).expect("a tree")).expect("tree");
    let file = LensFile {
        slot: Slot {
            pack: Name::parse(pack).expect("pack name"),
            view: view.into(),
        },
        tree,
        reads: Vec::new(),
        actions: Vec::new(),
        intent: String::new(),
    };
    serde_json::to_value(&file).expect("lens file json")
}

#[test]
fn two_slots_proposed_at_a_place_and_one_withdrawn_list_the_other_with_its_names_and_newest_version()
 {
    let home = served_with_lens();
    let owner = home.owner_key("owner");
    let alice = home.person("alice");
    let bob = home.person("bob");
    home.member(&alice);
    home.member(&bob);
    // The Gate binds no key on a connection that was asked for no later than enrolment.
    home.machine.later(MINUTE);

    let mut owner = Client::open(&home, owner);
    let mut alice = Client::open(&home, alice);
    let mut bob = Client::open(&home, bob);
    let place = home.place.clone();

    let _a1 = alice.propose(&home, &place, "notes", "ledger", "alice v1");
    let b1 = bob.propose(&home, &place, "tasks", "board", "bob v1");
    let a2 = alice.propose(&home, &place, "notes", "ledger", "alice v2");
    let b2 = bob.propose(&home, &place, "tasks", "board", "bob v2");

    // Both slots stand, newest standing version first, each once with its newest version.
    assert_eq!(
        alice.slots(&home, &place, None, None),
        json!({
            "slots": [
                {"pack": "tasks", "view": "board", "version": b2},
                {"pack": "notes", "view": "ledger", "version": a2},
            ],
            "more": false,
        })
    );

    // Withdrawing only the newest version of Bob's slot leaves it standing with its older version.
    owner.withdraw(&home, &place, &b2);
    assert_eq!(
        alice.slots(&home, &place, None, None),
        json!({
            "slots": [
                {"pack": "notes", "view": "ledger", "version": a2},
                {"pack": "tasks", "view": "board", "version": b1},
            ],
            "more": false,
        })
    );

    // Withdrawing every remaining version of Bob's slot removes it; Alice's slot stands with its newest version.
    owner.withdraw(&home, &place, &b1);
    let expected = json!({
        "slots": [
            {"pack": "notes", "view": "ledger", "version": a2},
        ],
        "more": false,
    });
    assert_eq!(alice.slots(&home, &place, None, None), expected);
    assert_eq!(bob.slots(&home, &place, None, None), expected);
}

#[test]
fn a_slot_at_another_place_is_not_listed_and_a_caller_who_may_not_list_is_refused_by_lens_lists_word()
 {
    let home = served_with_lens();
    let place = home.place.clone();
    let elsewhere = world();

    let owner = home.owner_key("owner");
    let outsider = home.person("outsider");
    let narrow = home.person("narrow");
    // `outsider` is a member only at `elsewhere`; `narrow` holds `lens.render` and `memory.read`
    // at `place` (not `lens.list`).
    home.member_at(&outsider, &elsewhere);
    home.give(narrow.holder(), &["lens.render", "memory.read"]);
    home.machine.later(MINUTE);

    let mut owner = Client::open(&home, owner);
    let mut outsider = Client::open(&home, outsider);
    let mut narrow = Client::open(&home, narrow);

    let v_here = owner.propose(&home, &place, "notes", "secret-ledger", "in place");
    let v_there = owner.propose(
        &home,
        &elsewhere,
        "tasks",
        "other-board",
        "at another place",
    );

    // Each place lists only its own slot, never a slot proposed at another place.
    assert_eq!(
        owner.slots(&home, &place, None, None),
        json!({
            "slots": [{"pack": "notes", "view": "secret-ledger", "version": v_here}],
            "more": false,
        })
    );
    assert_eq!(
        owner.slots(&home, &elsewhere, None, None),
        json!({
            "slots": [{"pack": "tasks", "view": "other-board", "version": v_there}],
            "more": false,
        })
    );
    // `outsider` may read at `elsewhere` and sees only `elsewhere`'s slot.
    assert_eq!(
        outsider.slots(&home, &elsewhere, None, None),
        json!({
            "slots": [{"pack": "tasks", "view": "other-board", "version": v_there}],
            "more": false,
        })
    );

    // Neither `outsider` nor `narrow` may call `lens.list` at `place`; both are refused on
    // `lens.slots` with the exact word `lens.list` refuses with, disclosing no slot name.
    let list_args =
        json!({"slot": {"pack": "notes", "view": "secret-ledger"}, "after": null, "count": null});
    for caller in [&mut outsider, &mut narrow] {
        let list_reply = caller.call_reply(&home, &place, verbs::LIST, list_args.clone());
        let slots_reply = caller.call_reply(
            &home,
            &place,
            verbs::SLOTS,
            json!({"after": null, "count": null}),
        );
        let list_word = word(&list_reply);
        let slots_word = word(&slots_reply);
        assert_eq!(list_word, "grant.missing_power", "{list_reply}");
        assert_eq!(slots_word, list_word, "{slots_reply}");
        assert!(
            !slots_reply.to_string().contains("secret-ledger"),
            "{slots_reply}"
        );
    }
}

#[test]
fn a_count_of_one_over_two_slots_says_more_and_the_read_on_hands_the_second() {
    let home = served_with_lens();
    let place = home.place.clone();
    let owner = home.owner_key("owner");
    let alice = home.person("alice");
    home.member(&alice);
    home.machine.later(MINUTE);

    let mut owner = Client::open(&home, owner);
    let mut alice = Client::open(&home, alice);

    let v1 = alice.propose(&home, &place, "notes", "older", "first slot");
    let v2 = owner.propose(&home, &place, "tasks", "newer", "second slot");

    let page1 = alice.slots(&home, &place, None, Some(1));
    assert_eq!(
        page1,
        json!({
            "slots": [{"pack": "tasks", "view": "newer", "version": v2}],
            "more": true,
        })
    );

    let page2 = alice.slots(&home, &place, Some(&v2), Some(1));
    assert_eq!(
        page2,
        json!({
            "slots": [{"pack": "notes", "view": "older", "version": v1}],
            "more": false,
        })
    );

    let past = alice.slots(&home, &place, Some(&v1), Some(1));
    assert_eq!(past, json!({"slots": [], "more": false}));
}

#[test]
fn the_slots_read_writes_nothing() {
    let mut home = served_with_lens();
    let place = home.place.clone();
    let empty_place = world();
    let owner_seat = home.owner_key("owner");
    let alice_seat = home.person("alice");
    home.member(&alice_seat);
    home.machine.later(MINUTE);

    let mut owner = Client::open(&home, owner_seat.clone());
    let mut alice = Client::open(&home, alice_seat.clone());

    let v1 = alice.propose(&home, &place, "notes", "ledger", "first");
    let v2 = owner.propose(&home, &place, "tasks", "board", "second");

    // Let the tick acknowledge both proposals before measuring commits from reads.
    drop(owner);
    drop(alice);
    let host = home.stop();
    loop {
        let report = host.tick(core_gate::tick::TickBudget::default());
        if !report.more && !host.gate().owes_work() {
            break;
        }
    }
    home.serve();
    let mut owner = Client::open(&home, owner_seat);
    let mut alice = Client::open(&home, alice_seat);

    let verbs_list = home.owner("pack.list_verbs", Value::Null);
    let slots_verb = verbs_list
        .as_array()
        .expect("verb list")
        .iter()
        .find(|v| v["name"] == verbs::SLOTS.as_str())
        .expect("lens.slots listed");
    assert_eq!(slots_verb["writes"], false);
    assert_eq!(slots_verb["power"], verbs::LIST.as_str());

    let commit_before = home.ask("status", json!({}))["result"]["commit"].clone();
    let list_notes_before = owner.call(
        &home,
        &place,
        verbs::LIST,
        json!({"slot": {"pack": "notes", "view": "ledger"}, "after": null, "count": null}),
    );
    let list_tasks_before = owner.call(
        &home,
        &place,
        verbs::LIST,
        json!({"slot": {"pack": "tasks", "view": "board"}, "after": null, "count": null}),
    );
    let render_before = owner.call(
        &home,
        &place,
        verbs::RENDER,
        json!({"what": {"Slot": {"pack": "notes", "view": "ledger"}}, "surface": ""}),
    );

    // Read across full page, paged cursor, empty place, and both Owner and Member callers.
    assert_eq!(
        owner.slots(&home, &place, None, None)["slots"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    assert_eq!(owner.slots(&home, &place, None, Some(1))["more"], true);
    assert_eq!(
        owner.slots(&home, &place, Some(&v2), Some(1))["slots"][0]["version"],
        v1
    );
    assert_eq!(
        owner.slots(&home, &empty_place, None, None),
        json!({"slots": [], "more": false})
    );
    assert_eq!(
        alice.slots(&home, &place, None, None)["slots"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );

    let commit_after = home.ask("status", json!({}))["result"]["commit"].clone();
    assert_eq!(
        commit_after, commit_before,
        "lens.slots leaves no row and advances no commit"
    );
    assert_eq!(
        owner.call(
            &home,
            &place,
            verbs::LIST,
            json!({"slot": {"pack": "notes", "view": "ledger"}, "after": null, "count": null}),
        ),
        list_notes_before
    );
    assert_eq!(
        owner.call(
            &home,
            &place,
            verbs::LIST,
            json!({"slot": {"pack": "tasks", "view": "board"}, "after": null, "count": null}),
        ),
        list_tasks_before
    );
    assert_eq!(
        owner.call(
            &home,
            &place,
            verbs::RENDER,
            json!({"what": {"Slot": {"pack": "notes", "view": "ledger"}}, "surface": ""}),
        ),
        render_before
    );
}
