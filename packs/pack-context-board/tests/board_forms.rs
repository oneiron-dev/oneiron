//! The FormWalker seam of the context board. Every form the declaration names is walked
//! once, as a typed form, and the door reads one verb's JSON through that walk.

use core_gate::types::CallId;
use core_pack_api::ActInput;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::forms::{FormNames, Walked};
use core_pack_api::rows::scope::Place;
use host_node::door::ask;
use host_node::{Host, Opening};
use pack_context_board::forms::{LayoutStaged, names};
use pack_context_board::verbs;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The pin line `declaration_pin` holds. A change of the declaration moves it.
const PIN_LINE: &str = "0.4.0 bb89f186c4c5323e2bba81179f8916aff4aa761e591295837e707f3a1a34a434";

const PLACE: Purpose = Purpose::new("board.forms.door");

fn pin_line(decl: &core_pack_api::Declaration) -> String {
    let digest = core_pack_api::base::hex::encode(&decl.content_hash().0);
    format!("{} {}", decl.version, digest)
}

/// Names the declaration lists: each verb's input and output, and each offered
/// port's input, output, request and answer. No verb name is written here.
fn named_by_declaration(decl: &core_pack_api::Declaration) -> std::collections::BTreeSet<Name> {
    let verbs = decl
        .verbs
        .iter()
        .flat_map(|verb| [verb.input.clone(), verb.output.clone()]);
    let ports = decl.ports_offered.iter().flat_map(|port| {
        let offered = [port.input.clone(), port.output.clone()];
        let ops = port
            .operations
            .iter()
            .flat_map(|op| [op.request.clone(), op.answer.clone()]);
        offered.into_iter().chain(ops)
    });
    verbs.chain(ports).collect()
}

#[test]
fn every_declared_form_is_walked_once_and_the_pin_is_unchanged() {
    let declaration = pack_context_board::declaration();
    assert_eq!(
        pin_line(&declaration),
        PIN_LINE,
        "declaration().pin() is unchanged"
    );
    let mut walked = FormNames::default();
    pack_context_board::forms(&mut walked);
    let count = walked
        .against(&declaration)
        .expect("every named form is walked once");
    assert_eq!(walked.names(), named_by_declaration(&declaration));
    assert!(walked.twice().is_empty(), "a form is walked twice");
    let typed = walked
        .0
        .iter()
        .all(|(_, how)| matches!(how, Walked::Form(_)));
    assert!(typed, "each walk is a typed form, not bytes");
    assert!(count > 0);
    println!("forms walked: {count}");
}

fn wait_for_the_door(door: &Path) {
    let start = Instant::now();
    while std::os::unix::net::UnixStream::connect(door).is_err() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the door answers within 30 s"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// One call at the door, then `stop`, so serve returns even when the call is refused.
fn call_then_stop(door: &Path, verb: &str, args: &Value, place: &Value) -> Value {
    wait_for_the_door(door);
    let params = json!({
        "verb": verb,
        "args": args,
        "place": place,
        "call": "stage a share",
    });
    let answered = ask(door, "call", &params);
    let _ = ask(door, "stop", &json!({}));
    answered.expect("the door answers the call")
}

#[test]
fn the_door_reads_a_layout_edit_as_json_and_answers_the_staged_count() {
    let machine = proofs_host::Machine::new();
    let declaration = pack_context_board::declaration();
    let set = declaration
        .verbs
        .iter()
        .find(|verb| verb.name == verbs::LAYOUT_SET)
        .expect("the declaration names the verb");
    assert_eq!(set.output, names::LAYOUT_STAGED);
    let mut host = Host::open(Opening {
        compiled: vec![declaration.clone()],
        bodies: vec![Arc::new(pack_context_board::body())],
        forms: vec![pack_context_board::forms::<host_node::forms::Forms>],
        ..machine.opening()
    })
    .unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"));
    machine.later(10);
    let input = ActInput {
        args: declaration.encode(),
        ..ActInput::default()
    };
    let installed = host
        .call_with_this_machines_key(
            CallId::of(&[b"install the board"]),
            core_pack::verbs::INSTALL,
            input.encode(),
            core_vault::log::log_place(),
        )
        .expect("this machine keeps the Owner's key");
    proofs_host::done(installed, &core_pack::verbs::INSTALL);
    machine.later(100);
    let report = host.tick(core_gate::tick::TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);

    let place = Place::whole_world(Id::of(PLACE, &[b"home"]));
    let place_json = serde_json::to_value(&place).expect("a place is plain data");
    let args = json!({"edits": [{"Share": {"section": "tasks", "percent": 10}}]});
    let door = host_node::door::door_in(&machine.keys());
    let client = std::thread::spawn({
        let door = door.clone();
        move || call_then_stop(&door, verbs::LAYOUT_SET.as_str(), &args, &place_json)
    });
    host.serve(&door).expect("the door serves until the stop");
    let answer = client.join().expect("the client of the door ends");
    assert_eq!(answer["result"]["answer"], "done", "{answer}");
    let output = answer["result"]["output"].clone();
    let staged: LayoutStaged = serde_json::from_value(output.clone())
        .unwrap_or_else(|error| panic!("not the output form: {error}: {output}"));
    assert_eq!(staged.staged, 1, "{output}");
    let raw = answer["result"]["output_raw"].as_str().expect("output_raw");
    let bytes = core_pack_api::base::hex::decode_vec_any_case(raw).expect("hex");
    let from_bytes: LayoutStaged = postcard::from_bytes(&bytes).expect("the form's bytes");
    assert_eq!(from_bytes, staged);
}
