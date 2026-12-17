//! Typed forms for every verb of the work-planning pack: the walk the
//! declaration names, and one read verb called with JSON through the
//! door of a real test vault opened with this pack's forms.

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::forms::Walked;
use core_pack_api::rows::scope::Place;
use core_pack_api::{ActInput, FormNames};

/// Every verb's input and output form is walked once, as a typed form,
/// read from the declaration itself.
#[test]
fn every_verbs_input_and_output_form_is_walked_once() {
    let declaration = pack_work_planning::declaration();
    let mut walked = FormNames::default();
    pack_work_planning::forms(&mut walked);
    for verb in &declaration.verbs {
        for form in [&verb.input, &verb.output] {
            let seen: Vec<_> = walked.0.iter().filter(|(name, _)| name == form).collect();
            assert_eq!(seen.len(), 1, "{} form {} is walked once", verb.name, form);
            assert!(
                matches!(seen[0].1, Walked::Form(_)),
                "{} is walked as a typed form",
                form
            );
        }
    }
    let count = walked
        .against(&declaration)
        .unwrap_or_else(|why| panic!("{why}"));
    assert_eq!(count, core_pack_api::named_by(&declaration).len());
}

/// The declaration did not change under this row: its pin stands.
#[test]
fn the_declaration_pin_is_unchanged() {
    let pin = pack_work_planning::declaration().pin();
    assert_eq!(pin.version, pack_work_planning::VERSION);
    assert_eq!(
        core_pack_api::base::hex::encode(&pin.hash.0),
        "da916dd9a7800ab2152540f5bd3ef888ee63d1bc721ede1fd056e4782ab9d814"
    );
}

/// A real vault through `host_node::Host::open` with this pack's forms,
/// the pack installed, and `plan.shape` called with JSON arguments
/// through the host's door: the answer is typed JSON of `Shapes`.
#[test]
fn plan_shape_with_json_through_the_door_answers_shapes() {
    let machine = proofs_host::Machine::new();
    let declaration = pack_work_planning::declaration();
    let body: std::sync::Arc<dyn core_pack_api::CompiledBody + Send + Sync> =
        std::sync::Arc::new(pack_work_planning::body());
    let opening = host_node::Opening {
        compiled: vec![declaration.clone()],
        bodies: vec![body],
        forms: vec![pack_work_planning::forms::<host_node::forms::Forms>],
        ..machine.opening()
    };
    let mut host = host_node::Host::open(opening)
        .unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"));

    let install = ActInput {
        args: declaration.encode(),
        ..ActInput::default()
    };
    let installed = host
        .call_with_this_machines_key(
            core_gate::types::CallId::of(&[b"install plan forms"]),
            core_pack::verbs::INSTALL,
            install.encode(),
            core_vault::log::log_place(),
        )
        .expect("this machine keeps a key it signs with");
    proofs_host::done(installed, &core_pack::verbs::INSTALL);
    machine.later(100);
    let report = host.tick(core_gate::tick::TickBudget::default());
    assert!(report.refused.is_empty(), "{:?}", report.refused);

    let verb = declaration
        .verbs
        .iter()
        .find(|verb| {
            verb.input == pack_work_planning::forms::names::SHAPE_ARGS
                && verb.output == pack_work_planning::forms::names::SHAPES
        })
        .expect("the verb whose forms are ShapeArgs and Shapes")
        .name
        .clone();
    let place = Place::whole_world(Id::of(Purpose::new("plan.forms.tests"), &[b"project"]));
    let door = host_node::door::door_in(&machine.keys());
    let client = std::thread::spawn({
        let door = door.clone();
        move || {
            let start = std::time::Instant::now();
            while std::os::unix::net::UnixStream::connect(&door).is_err() {
                assert!(
                    start.elapsed() < std::time::Duration::from_secs(30),
                    "the door answers within 30 s"
                );
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let params = serde_json::json!({
                "call": "plan shape through the door",
                "verb": verb.as_str(),
                "place": serde_json::to_value(place)
                    .expect("the place as JSON"),
                "args": {
                    "need": "name the new variety",
                    "type_node": "judge",
                    "models": ["stand-in-model"],
                    "count": 0
                }
            });
            let answer =
                host_node::door::ask(&door, "call", &params).expect("the door answers the call");
            let stopped = host_node::door::ask(&door, "stop", &serde_json::json!({}))
                .expect("the door answers stop");
            (answer, stopped)
        }
    });
    host.serve(&door).expect("the door serves until the stop");
    let (answer, stopped) = client.join().expect("the client of the door");
    assert_eq!(stopped["result"]["stopping"], true, "{stopped}");
    assert_eq!(answer["result"]["answer"], "done", "{answer}");
    let shapes: pack_work_planning::forms::Shapes =
        serde_json::from_value(answer["result"]["output"].clone())
            .expect("the output reads as Shapes");
    assert_eq!(
        shapes.shapes.first().map(|shape| shape.shape.as_str()),
        Some("solo"),
        "solo is ranked first: {shapes:?}"
    );
    host.close();
}
