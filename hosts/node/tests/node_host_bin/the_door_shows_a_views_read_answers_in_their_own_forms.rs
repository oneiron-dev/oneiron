//! The reads of a view as an app is shown them: at the WebSocket door on loopback, under a device key of the Owner's
//! or an agent's. In the text answer of `lens.render`, each read that answered shows its output as the JSON a call of
//! that read's own verb answers at the door, and `output_raw` keeps every byte. The home's clock is the test's: a
//! minute passes before each call of the Owner's.

use core_gate::core_body::part_a::memory::{KindSelection, READ_BY_KIND};
use core_grant::words::MISSING_POWER;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers;
use core_pack_api::rows::scope::{Axis, Place};
use host_node::door::ws_client::Wire;
use host_node::program::Linked;
use pack_lens::forms::{LensFile, ReadDecl, ReadRole, Rendered, Slot};
use pack_lens::verbs::{PROPOSE, RENDER};
use pack_lens::wire::atom::{LensAtom, LensNode, LensText, LensTextSpan, TextBlockAtom};
use pack_lens::wire::generated_ui::GeneratedLens;
use pack_lens::wire::wire_ids::LensAtomId;
use proofs_host::decode;
use proofs_host::program::{Seat, output, program_is, read, text};
use proofs_host::seats::{Served, id};
use serde_json::{Value, json};
use std::net::TcpStream;
use std::sync::Arc;

const MINUTE: u64 = 60_000;

/// Every record of the place a read is called at.
fn records() -> KindSelection {
    KindSelection {
        kind: Name::new("memory.record"),
        limit: 0,
    }
}

/// A read of every record, as a view names it.
fn records_read() -> ReadDecl {
    let args = postcard::to_allocvec(&records()).expect("plain data");
    a_read("records", READ_BY_KIND, args)
}

/// A read of a view, called at the place of the drawing.
fn a_read(handle: &str, verb: Name, args: Vec<u8>) -> ReadDecl {
    ReadDecl {
        handle: handle.into(),
        role: ReadRole::EntitySet,
        verb,
        args,
        place_in_frame: false,
    }
}

/// The tree of a view: one block of words, which binds no read.
fn tree() -> String {
    let words = || LensText::new("the records").expect("a text within the ceiling");
    let block = TextBlockAtom {
        spans: vec![LensTextSpan::Literal(words())],
    };
    let id = LensAtomId::new("records").expect("an id");
    let root = LensNode::with_fallback_text(id, LensAtom::TextBlock(block), words());
    let lens = GeneratedLens::new(root).expect("a tree of the closed set");
    serde_json::to_string(&lens).expect("a tree is plain data")
}

/// The arguments of `lens.render` that draw one version.
fn drawing(version: &Value) -> Value {
    json!({"what": {"Version": version}, "surface": ""})
}

/// The entry of `drawn`, a text answer of `lens.render`, for the read named `handle`.
#[track_caller]
fn entry<'a>(drawn: &'a Value, handle: &str) -> &'a Value {
    let reads = drawn["reads"].as_array().expect("the reads");
    let named = reads.iter().find(|read| read["handle"] == handle);
    named.unwrap_or_else(|| panic!("the read {handle}: {drawn}"))
}

/// The bytes a done answer hands in `output_raw`.
fn raw(answer: &Value) -> Vec<u8> {
    hex::decode_vec(text(&answer["result"]["output_raw"])).expect("hex")
}

/// One call on `wire` under `seat`'s key, at `place`: the whole answer.
fn at_door(
    wire: &mut Wire<TcpStream>,
    seat: &Seat,
    asked: u64,
    verb: &Name,
    args: Value,
    place: &Value,
) -> Value {
    let call = json!({"verb": verb, "args": args, "place": place}).to_string();
    let line = wire.call(&seat.key(), asked, call.as_bytes());
    serde_json::from_slice(&line.expect("the door answers")).expect("a line of JSON")
}

/// The app on the Owner's connection, and the home it calls: one record in the home's world. The home links the
/// timers pack without its forms, so it has no form line for `timers.list`.
struct App {
    wire: Wire<TcpStream>,
    owner: Seat,
    asked: u64,
    home: Served,
}

impl App {
    fn open() -> App {
        program_is(env!("CARGO_BIN_EXE_host-node"));
        let home = Served::changed(Linked::default, "", |opening| {
            opening.compiled.push(pack_lens::declaration());
            opening.bodies.push(Arc::new(pack_lens::body()));
            opening.forms.push(pack_lens::forms);
            opening.compiled.push(pack_timers::declaration());
            opening.bodies.push(Arc::new(pack_timers::body()));
        });
        home.install(pack_lens::PACK.as_str());
        home.install(pack_timers::PACK.as_str());
        let record = json!({
            "kind": "memory.record", "text": "water the lemon tree", "fields": {},
            "source": "Observed", "level": 0, "written_from": [], "origin": b"lemon".to_vec(),
        });
        home.owner("memory.put_record", record);
        let owner = home.owner_key("app");
        // The Gate binds no key on a connection that was asked for no later than it opened.
        home.machine.later(MINUTE);
        let wire = home.connect_ws(&owner, &home.ws_door(), Some("https://app.example"));
        App {
            wire,
            owner,
            asked: 0,
            home,
        }
    }

    /// A view of `reads`, proposed by the Owner at `place`: the id of its version.
    fn propose(&self, place: &Value, reads: Vec<ReadDecl>) -> Value {
        let file = LensFile {
            slot: Slot {
                pack: Name::new("pages"),
                view: "records".into(),
            },
            tree: tree(),
            reads,
            actions: Vec::new(),
            intent: "the records of the place".into(),
        };
        self.home.owner_at(place, PROPOSE.as_str(), json!(file))["version"].take()
    }

    /// One call of the Owner's in the home's world, a minute after the last: the whole answer.
    fn call(&mut self, verb: &Name, args: Value) -> Value {
        self.home.machine.later(MINUTE);
        self.asked += 1;
        let place = &self.home.place;
        at_door(&mut self.wire, &self.owner, self.asked, verb, args, place)
    }
}

/// A read that answered shows its output in the output form of its own verb: the JSON that a call of that verb
/// answers at the door, its rows opened as there.
#[test]
fn a_rendered_reads_output_is_the_json_a_call_of_its_verb_answers() {
    let mut app = App::open();
    let version = app.propose(&app.home.place, vec![records_read()]);

    let drawn = output(app.call(&RENDER, drawing(&version)));
    let alone = output(app.call(&READ_BY_KIND, json!(records())));

    assert!(
        alone.as_array().is_some_and(|rows| !rows.is_empty()),
        "{alone}"
    );
    assert_eq!(entry(&drawn, "records")["output"], alone);
}

/// A read the viewer is refused shows no output and the word it was refused with, and `withheld` counts it. Ann may
/// draw a view in the whole world and read in one facet of it alone, where the view is; drawn in the world, its read
/// is hers to make there.
#[test]
fn a_refused_read_has_no_output_its_word_and_withheld_one_as_before() {
    let app = App::open();
    let world: Place = read(&app.home.place);
    let facet = json!(Place {
        facet: Axis::One(id("facet")),
        ..world
    });
    let version = app.propose(&facet, vec![records_read()]);
    let ann = app.home.seat("ann");
    app.home.give(ann.holder(), &[RENDER.as_str()]);
    let reads = powers::READ;
    app.home
        .give_at(&facet, ann.holder(), &[reads.as_str()], json!("Ordinary"));
    // The Gate binds no key on a connection that was asked for no later than it opened.
    app.home.machine.later(MINUTE);
    let mut wire = app.home.connect_ws(&ann, &app.home.ws_door(), None);

    let at_world = &app.home.place;
    let drawn = output(at_door(
        &mut wire,
        &ann,
        1,
        &RENDER,
        drawing(&version),
        at_world,
    ));

    let refused = json!({
        "handle": "records", "verb": READ_BY_KIND, "output": null, "refused": MISSING_POWER,
    });
    assert_eq!(entry(&drawn, "records"), &refused);
    assert_eq!(drawn["withheld"], 1);
}

/// `output_raw` decodes as the pack's answer, each read's output the bytes its verb answered; and the output of a verb
/// this host has no form line for stays the list of numbers it is. The lens pack asks for Memory's read power alone,
/// so the Owner gives it `timers.list` too: the Gate judges a read of a view under every holder on the way.
#[test]
fn output_raw_decodes_as_before_and_a_verb_with_no_form_line_keeps_its_list() {
    let mut app = App::open();
    let catalogue = app.home.owner("pack.list_catalogue", Value::Null);
    let packs = catalogue["packs"].as_array().expect("the packs");
    let lens = packs
        .iter()
        .find(|pack| pack["name"] == pack_lens::PACK.as_str());
    let lens = json!({"kind": "Pack", "id": lens.expect("the lens pack")["holder_id"]});
    app.home.give(lens, &[pack_timers::verbs::LIST.as_str()]);
    let timers = a_read("timers", pack_timers::verbs::LIST, Vec::new());
    let version = app.propose(&app.home.place, vec![records_read(), timers]);

    let drawn = app.call(&RENDER, drawing(&version));
    let alone = app.call(&READ_BY_KIND, json!(records()));

    let rendered: Rendered = decode(&raw(&drawn));
    let answered = |handle: &str| {
        let named = rendered.reads.iter().find(|read| read.handle == handle);
        named
            .and_then(|read| read.output.clone())
            .expect("the read is answered")
    };
    assert_eq!(answered("records"), raw(&alone));
    let drawn = output(drawn);
    assert_eq!(entry(&drawn, "timers")["output"], json!(answered("timers")));
}
