use super::socket::Session;
use core_pack_api::base::register::Name;
use host_node::program::Linked;
use pack_lens::forms::{LensFile, Slot};
use pack_lens::verbs;
use pack_lens::wire::atom::{
    LensAtom, LensNode, LensText, LensTextSpan, SectionAtom, TextBlockAtom,
};
use pack_lens::wire::generated_ui::GeneratedLens;
use pack_lens::wire::wire_ids::LensAtomId;
use proofs_host::program::{output, program_is, word, world};
use proofs_host::seats::Served;
use serde_json::{Value, json};
use std::sync::Arc;

impl Session<'_> {
    fn reply(&mut self, place: &Value, verb: Name, args: Value) -> Value {
        self.ask(&json!({"place":place,"verb":verb,"args":args})).1
    }

    fn propose(&mut self, place: &Value, pack: &str, view: &str, words: &str) -> Value {
        let file = lens_file(pack, view, words);
        let version = output(self.reply(place, verbs::PROPOSE, file))["version"].take();
        assert!(!version.is_null());
        json!({"pack":pack,"view":view,"version":version})
    }

    #[track_caller]
    fn slots(
        &mut self,
        place: &Value,
        after: Option<&Value>,
        count: Option<u32>,
        slots: &[&Value],
        more: bool,
    ) {
        let args = json!({"after":after,"count":count});
        let page = output(self.reply(place, verbs::SLOTS, args));
        assert_eq!(page, json!({"slots":slots,"more":more}));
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
    let place = &home.place;
    let mut owner = Session::connect(&home, &home.owner_key("owner"));
    let [mut alice, mut bob] = ["alice", "bob"].map(|name| {
        let seat = home.person(name);
        home.member(&seat);
        Session::connect(&home, &seat)
    });

    let _a1 = alice.propose(place, "notes", "ledger", "alice v1");
    let b1 = bob.propose(place, "tasks", "board", "bob v1");
    let a2 = alice.propose(place, "notes", "ledger", "alice v2");
    let b2 = bob.propose(place, "tasks", "board", "bob v2");
    alice.slots(place, None, None, &[&b2, &a2], false);
    let mut withdraw = |entry: &Value| {
        output(owner.reply(place, verbs::WITHDRAW, json!({"version":entry["version"]})));
    };
    withdraw(&b2);
    alice.slots(place, None, None, &[&a2, &b1], false);
    withdraw(&b1);
    alice.slots(place, None, None, &[&a2], false);
    bob.slots(place, None, None, &[&a2], false);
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

    let mut owner = Session::connect(&home, &owner);
    let mut outsider = Session::connect(&home, &outsider);
    let mut narrow = Session::connect(&home, &narrow);
    let here = owner.propose(&place, "notes", "secret-ledger", "in place");
    let there = owner.propose(&elsewhere, "tasks", "other-board", "at another place");
    owner.slots(&place, None, None, &[&here], false);
    owner.slots(&elsewhere, None, None, &[&there], false);
    outsider.slots(&elsewhere, None, None, &[&there], false);

    let args = json!({"slot":{"pack":"notes","view":"secret-ledger"},"after":null,"count":null});
    for caller in [&mut outsider, &mut narrow] {
        let list = caller.reply(&place, verbs::LIST, args.clone());
        let slots = caller.reply(&place, verbs::SLOTS, json!({"after":null,"count":null}));
        assert_eq!(word(&list), "grant.missing_power", "{list}");
        assert_eq!(word(&slots), word(&list), "{slots}");
        assert!(!slots.to_string().contains("secret-ledger"), "{slots}");
    }
}

#[test]
fn a_count_of_one_over_two_slots_says_more_and_the_read_on_hands_the_second() {
    let home = served_with_lens();
    let place = &home.place;
    let seat = home.person("alice");
    home.member(&seat);
    let mut owner = Session::connect(&home, &home.owner_key("owner"));
    let mut alice = Session::connect(&home, &seat);
    let first = alice.propose(place, "notes", "older", "first slot");
    let last = owner.propose(place, "tasks", "newer", "second slot");
    alice.slots(place, None, Some(1), &[&last], true);
    alice.slots(place, Some(&last["version"]), Some(1), &[&first], false);
    alice.slots(place, Some(&first["version"]), Some(1), &[], false);
}

#[test]
fn the_slots_read_writes_nothing() {
    let mut home = served_with_lens();
    let owner = home.owner_key("owner");
    let alice = home.person("alice");
    home.member(&alice);
    let first = Session::connect(&home, &alice).propose(&home.place, "notes", "ledger", "first");
    let last = Session::connect(&home, &owner).propose(&home.place, "tasks", "board", "second");

    // Let the tick acknowledge both proposals before measuring commits from reads.
    let host = home.stop();
    let deadline = std::time::Instant::now() + proofs_host::program::PATIENCE;
    loop {
        let report = host.tick(core_gate::tick::TickBudget::default());
        if !report.more && !host.gate().owes_work() {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "proposals did not settle"
        );
    }
    home.serve();
    let mut owner = Session::connect(&home, &owner);
    let mut alice = Session::connect(&home, &alice);
    let place = &home.place;
    let verbs_list = home.owner("pack.list_verbs", Value::Null);
    let slots_verb = verbs_list
        .as_array()
        .expect("verb list")
        .iter()
        .find(|v| v["name"] == verbs::SLOTS.as_str())
        .expect("lens.slots listed");
    assert_eq!(slots_verb["writes"], false);
    assert_eq!(slots_verb["power"], verbs::LIST.as_str());

    let observed = |owner: &mut Session<'_>| {
        let commit = home.ask("status", json!({}))["result"]["commit"].take();
        assert!(!commit.is_null());
        let notes = json!({"pack":"notes","view":"ledger"});
        let tasks = json!({"pack":"tasks","view":"board"});
        let lists = [&notes, &tasks].map(|slot| {
            let args = json!({"slot":slot,"after":null,"count":null});
            output(owner.reply(place, verbs::LIST, args))
        });
        let args = json!({"what":{"Slot":notes},"surface":""});
        (
            commit,
            lists,
            output(owner.reply(place, verbs::RENDER, args)),
        )
    };
    let before = observed(&mut owner);
    owner.slots(place, None, None, &[&last, &first], false);
    owner.slots(place, None, Some(1), &[&last], true);
    owner.slots(place, Some(&last["version"]), Some(1), &[&first], false);
    owner.slots(&world(), None, None, &[], false);
    alice.slots(place, None, None, &[&last, &first], false);
    assert_eq!(observed(&mut owner), before);
}
