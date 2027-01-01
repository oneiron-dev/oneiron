//! A rendered read uses the direct read's JSON form and preserves its original wire bytes.
use super::{PROGRAM, socket::Session};
use core_gate::core_body::part_a::memory::{KindSelection, READ_BY_KIND};
use core_grant::words::MISSING_POWER;
use core_pack_api::base::hex;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::powers;
use core_pack_api::rows::scope::{Axis, Place};
use host_node::program::Linked;
use pack_lens::forms::{LensFile, ReadDecl, ReadRole, Rendered, Slot};
use pack_lens::verbs::{PROPOSE, RENDER};
use pack_lens::wire::atom::{LensAtom, LensNode, LensText, LensTextSpan, TextBlockAtom};
use pack_lens::wire::generated_ui::GeneratedLens;
use pack_lens::wire::wire_ids::LensAtomId;
use proofs_host::decode;
use proofs_host::program::{output, program_is, read, text};
use proofs_host::seats::{Served, id};
use serde_json::{Value, json};
use std::sync::Arc;

fn records() -> KindSelection {
    KindSelection {
        kind: Name::new("memory.record"),
        limit: 0,
    }
}

fn records_read() -> ReadDecl {
    let args = postcard::to_allocvec(&records()).expect("plain data");
    a_read("records", READ_BY_KIND, args)
}

fn a_read(handle: &str, verb: Name, args: Vec<u8>) -> ReadDecl {
    ReadDecl {
        handle: handle.into(),
        role: ReadRole::EntitySet,
        verb,
        args,
        place_in_frame: false,
    }
}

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

fn drawing(version: &Value) -> Value {
    json!({"what": {"Version": version}, "surface": ""})
}

#[track_caller]
fn entry<'a>(drawn: &'a Value, handle: &str) -> &'a Value {
    let reads = drawn["reads"].as_array().expect("the reads");
    let named = reads.iter().find(|read| read["handle"] == handle);
    named.unwrap_or_else(|| panic!("the read {handle}: {drawn}"))
}

fn raw(answer: &Value) -> Vec<u8> {
    hex::decode_vec(text(&answer["result"]["output_raw"])).expect("hex")
}

// No timer forms are linked. The lens must preserve each unknown output as raw bytes.
fn linked() -> Served {
    program_is(PROGRAM);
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
    home
}

fn propose(home: &Served, place: &Value, reads: Vec<ReadDecl>) -> Value {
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
    home.owner_at(place, PROPOSE.as_str(), json!(file))["version"].take()
}

#[test]
fn a_rendered_reads_output_is_the_json_a_call_of_its_verb_answers() {
    let home = linked();
    let mut app = Session::connect(&home, &home.owner_key("app"));
    let version = propose(&home, &home.place, vec![records_read()]);

    let drawn = output(app.call(&RENDER, drawing(&version)));
    let alone = output(app.call(&READ_BY_KIND, json!(records())));

    assert!(
        alone.as_array().is_some_and(|rows| !rows.is_empty()),
        "{alone}"
    );
    assert_eq!(entry(&drawn, "records")["output"], alone);
}

#[test]
fn a_refused_read_has_no_output_its_word_and_withheld_one_as_before() {
    let home = linked();
    let world: Place = read(&home.place);
    let facet = json!(Place {
        facet: Axis::One(id("facet")),
        ..world
    });
    let version = propose(&home, &facet, vec![records_read()]);
    let ann = home.seat("ann");
    home.give(ann.holder(), &[RENDER.as_str()]);
    let reads = powers::READ;
    home.give_at(&facet, ann.holder(), &[reads.as_str()], json!("Ordinary"));
    let mut app = Session::open(&home, &ann, None);
    let drawn = output(app.call(&RENDER, drawing(&version)));
    let refused = json!({
        "handle": "records", "verb": READ_BY_KIND, "output": null, "refused": MISSING_POWER,
    });
    assert_eq!(entry(&drawn, "records"), &refused);
    assert_eq!(drawn["withheld"], 1);
}

#[test]
fn output_raw_decodes_as_before_and_a_verb_with_no_form_line_keeps_its_list() {
    let home = linked();
    let mut app = Session::connect(&home, &home.owner_key("app"));
    let catalogue = home.owner("pack.list_catalogue", Value::Null);
    let packs = catalogue["packs"].as_array().expect("the packs");
    let lens = packs
        .iter()
        .find(|pack| pack["name"] == pack_lens::PACK.as_str());
    let lens = json!({"kind": "Pack", "id": lens.expect("the lens pack")["holder_id"]});
    home.give(lens, &[pack_timers::verbs::LIST.as_str()]);
    let timers = a_read("timers", pack_timers::verbs::LIST, Vec::new());
    let version = propose(&home, &home.place, vec![records_read(), timers]);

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
