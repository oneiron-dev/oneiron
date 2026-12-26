//! Typed calls over the socket: a verb is bound when both of its forms are typed, and a refusal names the field and never
//! the value.

use core_base::register::Name;
use core_pack_api::forms::FormWalker;
use core_pack_api::{Declaration, VerbDecl, Version};
use host_node::forms::Forms;
use serde::{Deserialize, Serialize};
use serde_json::json;

const ASK: Name = Name::new("fixws.ask");
const BYTES_IN: Name = Name::new("fixws.bytes_in");
const BYTES_OUT: Name = Name::new("fixws.bytes_out");
const NOTE: Name = Name::new("fixws.note");
const BYTES: Name = Name::new("fixws.bytes");

#[derive(Serialize, Deserialize)]
struct Note {
    count: u32,
    label: String,
}

fn forms() -> Forms {
    let mut decl = Declaration::new(Name::new("fixws"), Version::new(1, 0, 0));
    decl.verbs = vec![
        VerbDecl::read(ASK, NOTE, NOTE),
        VerbDecl::read(BYTES_IN, BYTES, NOTE),
        VerbDecl::read(BYTES_OUT, NOTE, BYTES),
    ];
    let core = core_gate::tables::core_decl().unwrap();
    Forms::of(
        &core,
        &[decl],
        &[|forms: &mut Forms| {
            forms.form::<Note>(NOTE);
            forms.bytes(BYTES);
        }],
    )
}

/// The refusal is the same at the door and over the socket.
#[test]
fn a_bad_field_and_a_stray_field_are_refused_without_the_supplied_value() {
    let (forms, kept) = (forms(), "a value nobody may quote");
    for (call, says) in [
        (json!({"count": kept, "label": "ok"}), ["count", "expected"]),
        (
            json!({"count": 1, "label": "ok", "stray": kept}),
            ["stray", "unknown field"],
        ),
    ] {
        let refused = forms
            .rpc_request_bytes(&ASK, call.clone())
            .unwrap()
            .unwrap_err();
        assert_eq!(
            refused,
            forms
                .args(&ASK, &call.to_string(), None)
                .unwrap()
                .unwrap_err()
        );
        assert!((refused.verb, refused.form) == (ASK, NOTE) && refused.wants.is_some());
        assert!(
            says.iter().all(|word| refused.why.contains(word)) && !refused.why.contains(kept),
            "{}",
            refused.why
        );
    }
    // The same for a value that goes into custody.
    let put = json!({"bindings": [], "placement": "BearerHeader", "paid": false, "value": kept});
    if let Err(refused) = forms
        .args(&Name::new("secret.put"), &put.to_string(), None)
        .unwrap()
    {
        assert!(!refused.to_string().contains(kept));
    }
}

#[test]
fn a_bytes_input_excludes_even_a_valid_typed_result() {
    let forms = forms();
    let note = json!({"count": 1, "label": "the plum tree"});
    let bytes = forms
        .rpc_request_bytes(&ASK, note.clone())
        .unwrap()
        .unwrap();
    assert_eq!(forms.rpc_result_value(&ASK, &bytes), Some(note.clone()));
    assert!(forms.rpc_binding(&ASK).is_some());
    for verb in [BYTES_IN, BYTES_OUT, Name::new("fixws.no_such")] {
        assert!(
            forms.rpc_binding(&verb).is_none() && forms.rpc_result_value(&verb, &bytes).is_none()
        );
        assert!(forms.rpc_request_bytes(&verb, note.clone()).is_none());
    }
}
