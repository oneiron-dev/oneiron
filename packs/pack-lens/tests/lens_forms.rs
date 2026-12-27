//! The lens pack's typed forms, walked for every verb: every form
//! the declaration names is walked once with its Rust type, and a
//! verb called through the door with JSON arguments answers with
//! its output form as JSON.

use core_pack_api::FormNames;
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
        "0.4.0 05b7c0b33dbad5908987d3ba131ac9b05675c842fbc8370014a833e93ce5d489"
    );
}
