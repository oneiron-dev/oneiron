//! Typed forms for every verb and port operation of `pack-artifacts`:
//! every form the declaration names is walked once as a typed form, the
//! declaration pin is unchanged, and the door accepts JSON arguments and
//! answers with typed JSON through that walk.

use core_gate::tick::TickBudget;
use core_gate::types::CallId;
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::forms::{FormNames, Walked};
use core_pack_api::rows::scope::Place;
use core_pack_api::{Access, ActInput, Declaration};
use host_node::door::ask;
use host_node::{Host, Opening};
use pack_artifacts::forms::{FileSeen, Uploaded, names};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const PIN_LINE: &str = "0.1.0 818b48880fd285851b0b7559847be099ec06c2d37849ca77db74ac5850bd6d39";

const TEST_PLACE: Purpose = Purpose::new("artifacts.forms.door");

/// Every form name referenced by `decl`: each verb's input and output,
/// and each offered port's input, output, and operation request/answer.
fn declared_form_names(decl: &Declaration) -> BTreeSet<Name> {
    let verbs = decl
        .verbs
        .iter()
        .flat_map(|verb| [verb.input.clone(), verb.output.clone()]);
    let ports = decl.ports_offered.iter().flat_map(|port| {
        let port_forms = [port.input.clone(), port.output.clone()];
        let op_forms = port
            .operations
            .iter()
            .flat_map(|op| [op.request.clone(), op.answer.clone()]);
        port_forms.into_iter().chain(op_forms)
    });
    verbs.chain(ports).collect()
}

/// Every verb and port operation form declared by `pack-artifacts` is
/// walked once as a typed form (never raw bytes), matching `against`.
#[test]
fn every_declared_form_is_walked_once_as_a_typed_form() {
    let declaration = pack_artifacts::declaration();
    let expected = declared_form_names(&declaration);
    assert_eq!(expected, core_pack_api::named_by(&declaration));

    let mut walked = FormNames::default();
    pack_artifacts::forms(&mut walked);

    for form in &expected {
        let matches: Vec<_> = walked.0.iter().filter(|(name, _)| name == form).collect();
        assert_eq!(matches.len(), 1, "form {form} must be walked once");
        assert!(
            matches!(matches[0].1, Walked::Form(_)),
            "form {form} must be walked as a typed form, not bytes"
        );
    }

    let count = walked
        .against(&declaration)
        .unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(count, expected.len());
    assert_eq!(walked.names(), expected);
    assert!(walked.twice().is_empty(), "a form was walked twice");
}

/// The declaration itself is unchanged by this row: its pin still matches.
#[test]
fn the_declaration_pin_is_unchanged() {
    let declaration = pack_artifacts::declaration();
    let pin = declaration.pin();
    assert_eq!(pin.name, pack_artifacts::PACK);
    assert_eq!(pin.version, pack_artifacts::VERSION);
    assert_eq!(pin.hash, declaration.content_hash());
    let line = format!(
        "{} {}",
        pin.version,
        core_pack_api::base::hex::encode(&pin.hash.0)
    );
    assert_eq!(line, PIN_LINE);
}

fn install_pack(host: &mut Host, machine: &proofs_host::Machine, declaration: &Declaration) {
    let input = ActInput {
        args: declaration.encode(),
        ..ActInput::default()
    };
    let installed = host
        .call_with_this_machines_key(
            CallId::of(&[b"install artifacts forms"]),
            core_pack::verbs::INSTALL,
            input.encode(),
            core_vault::log::log_place(),
        )
        .expect("this machine keeps the Owner's key");
    proofs_host::done(installed, &core_pack::verbs::INSTALL);
    machine.later(100);
    let report = host.tick(TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);
}

fn wait_for_door(door: &Path) {
    let start = Instant::now();
    while UnixStream::connect(door).is_err() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the door answers within 30 s"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn decode_output_raw<T: serde::de::DeserializeOwned>(answer: &Value) -> T {
    let raw = answer["result"]["output_raw"]
        .as_str()
        .expect("output_raw hex");
    let bytes = core_pack_api::base::hex::decode_vec_any_case(raw).expect("valid hex");
    postcard::from_bytes(&bytes).expect("postcard bytes match the declared output form")
}

/// Opening a real test vault with `pack_artifacts::forms`, installing the
/// pack, and calling `artifacts.upload` then `artifacts.list` (a read verb)
/// with JSON arguments through the door produces valid typed JSON outputs.
#[test]
fn read_verb_accepts_json_through_the_door_and_answers_typed_json() {
    let declaration = pack_artifacts::declaration();
    let list_verb = declaration
        .verbs
        .iter()
        .find(|verb| {
            matches!(verb.access, Access::Read)
                && verb.input == names::LIST_ASKED
                && verb.output == names::FILES
        })
        .expect("the declaration names the list read verb")
        .name
        .as_str()
        .to_string();

    let machine = proofs_host::Machine::new();
    let mut host = Host::open(Opening {
        compiled: vec![declaration.clone()],
        bodies: vec![Arc::new(pack_artifacts::body())],
        forms: vec![pack_artifacts::forms::<host_node::forms::Forms>],
        ..machine.opening()
    })
    .unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"));
    install_pack(&mut host, &machine, &declaration);

    let place = Place::whole_world(Id::of(TEST_PLACE, &[b"home"]));
    let place_json = serde_json::to_value(place).expect("place serializes as JSON");
    let door = host_node::door::door_in(&machine.keys());

    let client = std::thread::spawn({
        let door = door.clone();
        move || {
            wait_for_door(&door);
            let upload_params = json!({
                "verb": pack_artifacts::verbs::UPLOAD.as_str(),
                "place": place_json,
                "call": "upload one artifact via door",
                "args": {
                    "file": null,
                    "name": "notes.txt",
                    "media_type": "text/plain",
                    "bytes": [104, 101, 108, 108, 111],
                    "fork_from": null,
                    "made_from": null
                }
            });
            let uploaded = ask(&door, "call", &upload_params);
            let list_params = json!({
                "verb": list_verb,
                "place": place_json,
                "call": "list artifacts via door",
                "args": {
                    "after": null,
                    "count": 10
                }
            });
            let listed = ask(&door, "call", &list_params);
            let stopped = ask(&door, "stop", &json!({}));
            (uploaded, listed, stopped)
        }
    });

    host.serve(&door).expect("the door serves until stop");
    let (uploaded_res, listed_res, stopped_res) = client.join().expect("door client ends");
    host.close();

    let stopped = stopped_res.expect("the door answers stop");
    assert_eq!(stopped["result"]["stopping"], true, "{stopped}");

    let upload_answer = uploaded_res.expect("the door answers upload");
    assert_eq!(upload_answer["result"]["answer"], "done", "{upload_answer}");
    let uploaded: Uploaded = serde_json::from_value(upload_answer["result"]["output"].clone())
        .unwrap_or_else(|err| panic!("upload output is not Uploaded: {err}: {upload_answer}"));
    assert!(uploaded.new_version);
    assert_eq!(uploaded.version, 1);
    assert_eq!(uploaded.bytes, 5);
    assert_eq!(decode_output_raw::<Uploaded>(&upload_answer), uploaded);

    let list_answer = listed_res.expect("the door answers list");
    assert_eq!(list_answer["result"]["answer"], "done", "{list_answer}");
    let files: Vec<FileSeen> = serde_json::from_value(list_answer["result"]["output"].clone())
        .unwrap_or_else(|err| panic!("list output is not Vec<FileSeen>: {err}: {list_answer}"));
    assert_eq!(
        files,
        vec![FileSeen {
            file: uploaded.file,
            name: "notes.txt".to_string(),
            head: Some(1),
        }]
    );
    assert_eq!(decode_output_raw::<Vec<FileSeen>>(&list_answer), files);
}
