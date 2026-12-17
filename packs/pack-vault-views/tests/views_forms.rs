//! Typed forms at the door: every form the declaration names is
//! walked once, and a read verb called with JSON at the door
//! answers as its output form.

use core_gate::CallAnswer;
use core_gate::tick::TickBudget;
use core_gate::types::CallId;
use core_pack_api::Access;
use core_pack_api::FormNames;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::forms::Walked;
use core_pack_api::rows::scope::Place;
use pack_vault_views::forms::{ActivityArgs, ViewPage};
use serde_json::json;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

const TEST: Purpose = Purpose::new("views.forms_test");

fn home() -> Place {
    Place::whole_world(Id::of(TEST, &[b"home world"]))
}

#[test]
fn every_declared_form_is_walked_once_as_a_typed_form() {
    let declaration = pack_vault_views::declaration();
    let mut walked = FormNames::default();
    pack_vault_views::forms(&mut walked);
    let count = walked
        .against(&declaration)
        .unwrap_or_else(|why| panic!("{why}"));
    let named: std::collections::BTreeSet<_> = declaration
        .verbs
        .iter()
        .flat_map(|verb| [verb.input.clone(), verb.output.clone()])
        .collect();
    assert_eq!(count, named.len());
    assert_eq!(walked.names(), named);
    assert!(walked.twice().is_empty());
    assert!(
        walked
            .0
            .iter()
            .all(|(_, how)| matches!(how, Walked::Form(_))),
        "every walked form is typed: {:?}",
        walked.0
    );
}

#[test]
fn the_declaration_pin_is_unchanged() {
    let pin = pack_vault_views::declaration().pin();
    let hex = core_pack_api::base::hex::encode(&pin.hash.0);
    let line = format!("{} {hex}", pin.version);
    let pinned =
        "0.1.0 f44a55eb509fbdde342b33e358328abf0af14e49a001".to_string() + "ecd910ba1f85c61f5b03";
    assert_eq!(line, pinned);
    assert_eq!(pin.name, pack_vault_views::PACK);
}

#[test]
fn a_read_verb_takes_json_at_the_door_and_answers_as_a_view_page() {
    let declaration = pack_vault_views::declaration();
    let verb = declaration
        .verbs
        .iter()
        .find(|verb| {
            verb.name == pack_vault_views::verbs::ACTIVITY && matches!(verb.access, Access::Read)
        })
        .expect("the declaration names the activity read");
    let verb_name = verb.name.as_str().to_string();
    let machine = proofs_host::Machine::new();
    let opening = host_node::Opening {
        compiled: vec![declaration.clone()],
        bodies: vec![Arc::new(pack_vault_views::body())],
        forms: vec![pack_vault_views::forms::<host_node::forms::Forms>],
        ..machine.opening()
    };
    let mut host =
        host_node::Host::open(opening).unwrap_or_else(|why| panic!("the vault opens: {why}"));
    let installed = host
        .call_with_this_machines_key(
            CallId::of(&[b"install views forms"]),
            core_pack::verbs::INSTALL,
            proofs_host::frame(declaration.encode()),
            core_vault::log::log_place(),
        )
        .expect("this machine keeps the Owner's key");
    assert!(
        matches!(installed, CallAnswer::Done { .. }),
        "the pack installs: {installed:?}"
    );
    machine.later(100);
    let report = host.tick(TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
    let door = host_node::door::door_in(&machine.keys());
    let serving_door = door.clone();
    let serving = std::thread::spawn(move || {
        let served = host.serve(&serving_door);
        host.close();
        served
    });
    let start = Instant::now();
    while UnixStream::connect(&door).is_err() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the door answers within 30 s"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let args = serde_json::to_value(ActivityArgs::default()).expect("the args are plain data");
    let place = serde_json::to_value(home()).expect("a place is plain data");
    let params = json!({
        "verb": verb_name,
        "args": args,
        "place": place,
        "call": "views-forms-activity",
    });
    let answer = host_node::door::ask(&door, "call", &params).expect("the door answers");
    let stopped = host_node::door::ask(&door, "stop", &json!({})).expect("the door stops");
    assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
    let served = serving.join().expect("the host thread ends");
    served.expect("the host serves");
    let result = answer
        .get("result")
        .unwrap_or_else(|| panic!("the door call is done: {answer}"));
    assert_eq!(result["answer"], "done", "{answer}");
    let page: ViewPage =
        serde_json::from_value(result["output"].clone()).expect("the output reads as a ViewPage");
    assert_eq!(page, ViewPage::default());
}
