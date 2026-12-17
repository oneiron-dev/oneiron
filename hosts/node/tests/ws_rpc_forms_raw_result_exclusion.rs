//! RPC result decoding requires a binding, even when the output alone is a valid typed form.

use core_base::register::Name;
use core_pack_api::forms::FormWalker;
use core_pack_api::{Declaration, VerbDecl, Version};
use host_node::forms::Forms;
use serde::{Deserialize, Serialize};

const ZETA: Name = Name::new("fixws.zeta");
const RAW: Name = Name::new("fixws.raw");
const RAW_OUT: Name = Name::new("fixws.raw_out");
const NOTE: Name = Name::new("fixws.note");
const BYTES: Name = Name::new("fixws.bytes");

#[derive(Serialize, Deserialize)]
struct Note {
    text: String,
}

fn walk_fixture(forms: &mut Forms) {
    forms.form::<Note>(NOTE);
    forms.bytes(BYTES);
}

#[test]
fn a_bytes_input_excludes_even_a_valid_typed_result() {
    let core = core_gate::tables::core_decl().expect("the core's declaration");
    let mut decl = Declaration::new(Name::new("fixws"), Version::new(1, 0, 0));
    decl.verbs = vec![
        VerbDecl::read(ZETA, NOTE, NOTE),
        VerbDecl::read(RAW, BYTES, NOTE),
        VerbDecl::read(RAW_OUT, NOTE, BYTES),
    ];
    let forms = Forms::of(&core, &[decl], &[walk_fixture]);

    let note = Note {
        text: "the plum tree".into(),
    };
    let valid_note_bytes = postcard::to_allocvec(&note).expect("postcard note");
    let expected_json = serde_json::to_value(&note).expect("JSON note");

    assert!(forms.rpc_binding(&ZETA).is_some());
    assert!(forms.rpc_binding(&RAW).is_none());
    assert!(
        forms
            .rpc_request_bytes(&RAW, expected_json.clone())
            .is_none()
    );

    // ZETA and RAW declare the same output, so only the input distinguishes them.
    assert_eq!(
        forms.rpc_result_value(&ZETA, &valid_note_bytes),
        Some(expected_json)
    );
    assert!(forms.rpc_result_value(&RAW, &valid_note_bytes).is_none());

    assert!(forms.rpc_binding(&RAW_OUT).is_none());
    assert!(
        forms
            .rpc_result_value(&RAW_OUT, &valid_note_bytes)
            .is_none()
    );
    assert!(
        forms
            .rpc_result_value(&Name::new("fixws.no_such"), &valid_note_bytes)
            .is_none()
    );
}
