use super::Forms;
use core_base::register::Name;
use core_gate::core_body::part_a::setting::{MOVE_MARK, MarkMove, READ, SET, SlotValue};
use core_pack_api::decls::setting::{SetBy, Value};
use core_pack_api::forms::FormWalker;
use core_setting::SettingPlace;
use serde_json::{Value as Json, json};

const PUBLIC: Name = Name::new("models.responses_store");
const DECLARED: Name = Name::new("wire_responses.store_at_provider");

fn check(forms: &Forms, verb: Name, args: Json, expected: &impl serde::Serialize) {
    let bytes = postcard::to_allocvec(expected).unwrap();
    let typed = forms.args(&verb, &args.to_string(), None).unwrap().unwrap();
    assert_eq!(typed, bytes);
    assert_eq!(
        forms.rpc_request_bytes(&verb, args).unwrap().unwrap(),
        bytes
    );
}

#[test]
fn one_spelling() {
    let core = core_gate::tables::core_decl().unwrap();
    let mut forms = Forms::of(&core, &[], &[]);
    let similar = Name::new("models.responses_store_extra");
    for (key, expected) in [
        (PUBLIC, DECLARED),
        (DECLARED, DECLARED),
        (similar.clone(), similar),
    ] {
        check(&forms, READ, json!(key), &expected);
        for value in [
            Value::Bool(true),
            Value::Name(PUBLIC),
            Value::Text(PUBLIC.to_string()),
        ] {
            let args = json!({"key": key, "place": "Vault", "value": value});
            let slot = SlotValue {
                key: expected.clone(),
                place: SettingPlace::Vault,
                value,
            };
            check(&forms, SET, args, &slot);
        }
    }

    let movement = MarkMove {
        key: PUBLIC,
        to: SetBy::Normal,
    };
    check(&forms, MOVE_MARK, json!(movement), &movement);

    // A byte form bypasses typed input even under the same verb name.
    let bytes = postcard::to_allocvec(&PUBLIC).unwrap();
    forms.bytes(forms.of_verb(&READ).unwrap().0.clone());
    let raw = json!(core_base::hex::encode(&bytes));
    assert_eq!(
        forms.args(&READ, &raw.to_string(), None).unwrap().unwrap(),
        bytes
    );
    assert!(forms.rpc_request_bytes(&READ, raw).is_none());
}
