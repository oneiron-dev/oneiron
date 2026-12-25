//! The lens pack's typed forms, walked for every verb: every form
//! the declaration names is walked once with its Rust type, and a
//! verb called through the door with JSON arguments answers with
//! its output form as JSON.

use core_pack_api::FormNames;
use host_node::Host;
use std::collections::BTreeSet;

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
        "0.3.0 ae3e748a299c5d8f0c166fd541e81959e641f20db6a0551a4f3c16dd491386db"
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
