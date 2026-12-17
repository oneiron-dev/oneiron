//! The lens pack's typed forms, walked for every verb: every form
//! the declaration names is walked once with its Rust type, and a
//! verb called through the door with JSON arguments answers with
//! its output form as JSON.

use core_pack_api::FormNames;
use host_node::{Host, Opening};
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::Arc;

/// Every form named by the declaration (each verb's input and
/// output, and each offered port's request and answer forms) is
/// walked once by `pack_lens::forms`, and the declaration's pin
/// is the one already pinned in the pack's own tests.
#[test]
fn every_form_the_declaration_names_is_walked_once() {
    let declaration = pack_lens::declaration();
    let mut expected = BTreeSet::new();
    for verb in &declaration.verbs {
        expected.insert(verb.input.clone());
        expected.insert(verb.output.clone());
    }
    for port in &declaration.ports_offered {
        expected.insert(port.input.clone());
        expected.insert(port.output.clone());
        for operation in &port.operations {
            expected.insert(operation.request.clone());
            expected.insert(operation.answer.clone());
        }
    }
    assert_eq!(expected, core_pack_api::named_by(&declaration));
    let mut walked = FormNames::default();
    pack_lens::forms(&mut walked);
    let count = walked
        .against(&declaration)
        .unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(count, expected.len());
    assert_eq!(walked.names(), expected);
    assert!(walked.twice().is_empty());
    let pin = declaration.pin();
    assert_eq!(pin.name, declaration.name);
    assert_eq!(pin.version, declaration.version);
    assert_eq!(pin.hash, declaration.content_hash());
    let line = format!(
        "{} {}",
        declaration.version,
        core_pack_api::base::hex::encode(&declaration.content_hash().0)
    );
    assert_eq!(
        line,
        "0.1.0 c0c5fcd3d5f6f6521bbbffcf4bf8c4e0bcfb52ed3e0242f3861a839798fb3c15"
    );
}

/// Installs `pack-lens` in the vault `host` holds, as the Owner,
/// and ticks until the install has come into force.
fn install(host: &mut Host, machine: &proofs_host::Machine) {
    let declaration = pack_lens::declaration();
    let frame = core_pack_api::ActInput {
        args: declaration.encode(),
        ..core_pack_api::ActInput::default()
    }
    .encode();
    let answer = host
        .call_with_this_machines_key(
            core_gate::types::CallId::of(&[b"install lens forms"]),
            core_pack::verbs::INSTALL,
            frame,
            core_vault::log::log_place(),
        )
        .expect("this machine keeps the Owner's key");
    proofs_host::done(answer, &core_pack::verbs::INSTALL);
    for _ in 0..100 {
        machine.later(1_000);
        let report = host.tick(core_gate::tick::TickBudget::default());
        assert!(report.refused.is_empty(), "{report:?}");
        let quiet = report.receipts.is_empty()
            && report.drained == 0
            && !report.more
            && !host.gate().owes_work();
        if quiet {
            break;
        }
    }
}

/// `lens.list` called through the door with JSON arguments is
/// done, and its answer is the output form's JSON.
#[test]
fn lens_list_answers_through_the_door_with_typed_json() {
    let machine = proofs_host::Machine::new();
    let mut host = Host::open(Opening {
        compiled: vec![pack_lens::declaration()],
        bodies: vec![Arc::new(pack_lens::body())],
        forms: vec![pack_lens::forms::<host_node::forms::Forms>],
        ..machine.opening()
    })
    .unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"));
    install(&mut host, &machine);
    let door = host_node::door::door_in(&machine.keys());
    let client = std::thread::spawn({
        let door = door.clone();
        move || {
            let start = std::time::Instant::now();
            while std::os::unix::net::UnixStream::connect(&door).is_err() {
                let waited = start.elapsed() < std::time::Duration::from_secs(30);
                assert!(waited, "the door answers within 30 s");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let args = json!({
                "slot": {"pack": "lens", "view": "about"},
                "after": null,
                "count": null
            });
            let params = json!({
                "verb": "lens.list",
                "args": args,
                "call": "lens forms list"
            });
            let answer =
                host_node::door::ask(&door, "call", &params).expect("the door answers the call");
            let stopped =
                host_node::door::ask(&door, "stop", &json!({})).expect("the door answers the stop");
            (answer, stopped)
        }
    });
    host.serve(&door).expect("the door serves until the stop");
    let (answer, stopped) = client.join().expect("the client of the door");
    assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
    assert_eq!(answer["result"]["answer"], "done", "{answer}");
    let listed: pack_lens::forms::Listed =
        serde_json::from_value(answer["result"]["output"].clone())
            .unwrap_or_else(|why| panic!("the output is the listed form: {why}"));
    assert_eq!(
        listed,
        pack_lens::forms::Listed {
            versions: Vec::new(),
            more: false
        }
    );
    assert_eq!(
        answer["result"]["output"],
        json!({"versions": [], "more": false})
    );
    host.close();
}
