//! Typed call bindings projected from the verb table and the walked forms.

use core_base::register::Name;
use core_pack_api::forms::FormWalker;
use core_pack_api::{BodyForm, Declaration, VerbDecl, Version};
use host_node::forms::{Forms, WalkForms};
use serde::{Deserialize, Serialize};
use serde_json::json;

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
