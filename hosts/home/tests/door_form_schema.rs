//! The door gives the form of a verb's words at either side, from the packs the program links, without a look at the
//! vault.
use host_node::door::ask;
use host_node::forms::Forms;
use pack_tasks::forms::names::ANSWER_ARGS;
use proofs_host::program::{Home, said};
use serde_json::{Value, json};

#[test]
fn both_sides_return_walked_schemas_without_store_access() {
    let home = Home::with(&[]);
    let schema = Forms::walked(&[pack_tasks::forms])
        .schema(&ANSWER_ARGS)
        .unwrap();
    assert!(schema["properties"]["ask"].is_object());
    for door in [&home.door, &home.seats] {
        let asked = |method: &str, params: Value| ask(door, method, &params).unwrap();
        let read = asked("rows_read", json!({}))["result"].take();
        for (form, schema) in [
            (ANSWER_ARGS.as_str(), &schema),
            ("tasks.form.no_such_form", &Value::Null),
            ("no form's name", &Value::Null),
        ] {
            let expected = json!({"form": form, "schema": schema});
            assert_eq!(
                asked("form_schema", json!({ "form": form }))["result"],
                expected
            );
        }
        assert_eq!(asked("form_schema", json!({}))["error"]["code"], -32602);
        assert_eq!(asked("rows_read", json!({}))["result"], read);
    }
    let shown: Value =
        serde_json::from_str(&said(home.run(["form-schema", ANSWER_ARGS.as_str()]))).unwrap();
    assert_eq!(shown["schema"], schema);
}
