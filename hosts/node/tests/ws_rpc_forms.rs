//! Typed call bindings projected from the verb table and the walked forms.

use core_base::register::Name;
use core_gate::words::NO_SUCH_VERB;
use core_gate_bodies::core_body::part_a::scope::{Nothing, READ_ROOMS, ScopeRoom};
use core_pack_api::forms::FormWalker;
use core_pack_api::{BodyForm, Declaration, VerbDecl, Version};
use host_node::forms::{Forms, WalkForms};
use host_node::{Host, Opening};
use proofs_host::{Machine, owner_answer_on_host, refused};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const ALPHA: Name = Name::new("fixws.alpha");
const ZETA: Name = Name::new("fixws.zeta");
const RAW: Name = Name::new("fixws.raw");
const PING: Name = Name::new("linkws.ping");
const ASK: Name = Name::new("fixws.ask");
const NOTE: Name = Name::new("fixws.note");
const BYTES: Name = Name::new("fixws.bytes");
const LINK_NOTE: Name = Name::new("linkws.note");
const SENTINEL: &str = "sentinel-9f3c-kept-secret";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Ask {
    count: u32,
    label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Note {
    text: String,
}

fn walk_fixture(forms: &mut Forms) {
    forms.form::<Ask>(ASK);
    forms.form::<Note>(NOTE);
    forms.bytes(BYTES);
}

fn walk_link(forms: &mut Forms) {
    forms.form::<Note>(LINK_NOTE);
}

fn fixture(alpha: Name) -> Declaration {
    let mut decl = Declaration::new(Name::new("fixws"), Version::new(1, 0, 0));
    decl.verbs = vec![
        VerbDecl::read(alpha, ASK, ASK),
        VerbDecl::read(ZETA, NOTE, NOTE),
        VerbDecl::read(RAW, BYTES, NOTE),
    ];
    decl
}

fn link_decl() -> Declaration {
    let mut decl = Declaration::new(Name::new("linkws"), Version::new(1, 0, 0));
    decl.body = BodyForm::Compiled;
    decl.verbs = vec![VerbDecl::read(PING, LINK_NOTE, LINK_NOTE)];
    decl
}

fn forms_of(fixture: &Declaration) -> Forms {
    let core = core_gate::tables::core_decl().expect("the core's declaration");
    let walks: &[WalkForms] = &[walk_fixture, walk_link];
    Forms::of(&core, &[fixture.clone(), link_decl()], walks)
}

fn ask_value() -> Value {
    json!({"count": 3, "label": "alpha"})
}

fn note_value() -> Value {
    json!({"text": "the plum tree"})
}

fn round_trip(forms: &Forms, verb: &Name, value: &Value) {
    let text = serde_json::to_string(value).expect("json");
    let bytes = forms
        .rpc_request_bytes(verb, value.clone())
        .expect("the verb projects")
        .expect("the request converts");
    let door = forms
        .args(verb, &text, None)
        .expect("a form line")
        .expect("the door converts");
    assert_eq!(
        bytes, door,
        "request bytes of {verb} match the door's input step"
    );
    let back = forms
        .rpc_result_value(verb, &bytes)
        .expect("the result converts");
    assert_eq!(back, *value, "result of {verb} is the same json");
    assert_eq!(forms.output(verb, &bytes), Some(value.clone()));
}

fn absent(forms: &Forms, verb: &Name) {
    assert!(forms.rpc_binding(verb).is_none(), "{verb} projects");
    assert!(
        forms.rpc_request_bytes(verb, json!({})).is_none(),
        "{verb} request"
    );
    assert!(
        forms.rpc_result_value(verb, b"no").is_none(),
        "{verb} result"
    );
}

/// A fixture verb projects in ascending name order, with both schemas of the walked forms.
#[test]
fn a_fixture_verb_projects_in_name_order_with_the_walked_schemas() {
    let forms = forms_of(&fixture(ALPHA));
    let bindings = forms.rpc_bindings();
    let names: Vec<Name> = bindings.iter().map(|b| b.verb.clone()).collect();
    let mut sorted = names.clone();
    sorted.sort();
    assert_eq!(
        names, sorted,
        "bindings are not in ascending name order: {names:?}"
    );
    let alpha_at = names
        .iter()
        .position(|n| n == &ALPHA)
        .expect("alpha projects");
    let zeta_at = names
        .iter()
        .position(|n| n == &ZETA)
        .expect("zeta projects");
    assert!(
        alpha_at < zeta_at,
        "fixture verbs are not in ascending order"
    );
    for verb in [ALPHA, ZETA, PING] {
        let binding = bindings.iter().find(|b| b.verb == verb).expect("projects");
        assert_eq!(
            binding.input_schema,
            forms.schema(&binding.input).expect("input schema")
        );
        assert_eq!(
            binding.output_schema,
            forms.schema(&binding.output).expect("output schema")
        );
        assert_eq!(forms.rpc_binding(&verb), Some(binding.clone()));
    }
    assert!(!names.iter().any(|n| n == &RAW));
}

/// A valid request and result round-trip for a fixture verb, a core verb and a linked pack verb.
#[test]
fn a_request_and_a_result_round_trip() {
    let forms = forms_of(&fixture(ALPHA));
    round_trip(&forms, &ALPHA, &ask_value());
    round_trip(&forms, &ZETA, &note_value());
    round_trip(&forms, &PING, &note_value());

    let input = serde_json::to_value(Nothing).expect("nothing");
    let text = serde_json::to_string(&input).expect("json");
    let bytes = forms
        .rpc_request_bytes(&READ_ROOMS, input)
        .expect("the core verb projects")
        .expect("the request converts");
    let door = forms
        .args(&READ_ROOMS, &text, None)
        .expect("a form line")
        .expect("converts");
    assert_eq!(bytes, door);
    assert_eq!(bytes, postcard::to_allocvec(&Nothing).expect("postcard"));

    let rooms: Vec<ScopeRoom> = Vec::new();
    let out = postcard::to_allocvec(&rooms).expect("postcard");
    let json = serde_json::to_value(&rooms).expect("json");
    assert_eq!(
        forms.rpc_result_value(&READ_ROOMS, &out),
        Some(json.clone())
    );
    assert_eq!(forms.output(&READ_ROOMS, &out), Some(json));
}

/// Renaming a fixture verb in its declaration changes the projection with no edit to forms.rs.
#[test]
fn renaming_the_fixture_verb_projects_the_new_name_alone() {
    let renamed = Name::new("fixws.renamed");
    let mut decl = fixture(ALPHA);
    for verb in &mut decl.verbs {
        if verb.name == ALPHA {
            verb.name = renamed.clone();
        }
    }
    let forms = forms_of(&decl);
    absent(&forms, &ALPHA);
    round_trip(&forms, &renamed, &ask_value());
    assert!(
        forms.rpc_binding(&ZETA).is_some(),
        "a verb that was not renamed still projects"
    );
}

/// An unknown verb, and a verb whose input is a bytes form, project nothing.
#[test]
fn an_unknown_verb_and_a_bytes_form_project_nothing() {
    let forms = forms_of(&fixture(ALPHA));
    absent(&forms, &Name::new("fixws.missing"));
    absent(&forms, &RAW);
    absent(&forms, &Name::new("pack.install"));
}

/// Bad typed input does not echo a supplied value. A stray field is refused by its name.
#[test]
fn a_bad_field_and_a_stray_field_are_refused_without_the_supplied_value() {
    let forms = forms_of(&fixture(ALPHA));
    let bad = json!({"count": SENTINEL, "label": "ok"});
    let err = forms
        .rpc_request_bytes(&ALPHA, bad.clone())
        .expect("projects")
        .expect_err("refused");
    let text = serde_json::to_string(&bad).expect("json");
    let door = forms
        .args(&ALPHA, &text, None)
        .expect("a form line")
        .expect_err("refused");
    assert_eq!(err.verb, ALPHA);
    assert_eq!(err.form, ASK);
    assert_eq!(err.verb, door.verb);
    assert_eq!(err.form, door.form);
    assert_eq!(err.why, door.why);
    assert_eq!(err.wants, door.wants);
    assert!(err.wants.is_some());
    assert!(
        !err.why.contains(SENTINEL),
        "why echoes the value: {}",
        err.why
    );
    assert!(
        err.why.contains("count"),
        "why does not name the field: {}",
        err.why
    );
    assert!(
        err.why.contains("expected"),
        "why does not name the kind: {}",
        err.why
    );

    let stray = json!({"count": 1, "label": "ok", "not_a_field": SENTINEL});
    let err = forms
        .rpc_request_bytes(&ALPHA, stray.clone())
        .expect("projects")
        .expect_err("refused");
    let text = serde_json::to_string(&stray).expect("json");
    let door = forms
        .args(&ALPHA, &text, None)
        .expect("a form line")
        .expect_err("refused");
    assert_eq!(err.verb, ALPHA);
    assert_eq!(err.form, ASK);
    assert_eq!(err.why, door.why);
    assert_eq!(err.wants, door.wants);
    assert!(err.why.contains("unknown field"), "{}", err.why);
    assert!(err.why.contains("not_a_field"), "{}", err.why);
    assert!(
        !err.why.contains(SENTINEL),
        "why echoes the stray value: {}",
        err.why
    );
}

/// A linked pack verb projects, and a vault that never installed that pack refuses the call.
#[test]
fn a_linked_pack_projects_and_an_uninstalled_vault_refuses_the_call() {
    let forms = forms_of(&fixture(ALPHA));
    assert!(
        forms.rpc_binding(&PING).is_some(),
        "a linked pack verb projects from Forms::of"
    );
    let machine = Machine::new();
    let mut host = Host::open(Opening {
        compiled: vec![link_decl()],
        ..machine.opening()
    })
    .unwrap_or_else(|refusal| panic!("the vault opens: {refusal}"));
    let answer = owner_answer_on_host(&mut host, "uninstalled", "linkws.ping", &());
    let refusal = refused(answer);
    assert_eq!(
        refusal.word, NO_SUCH_VERB,
        "install nothing, and the call is still refused: {refusal}"
    );
}
