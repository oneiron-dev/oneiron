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

#[test]
fn every_linked_pack_verb_has_walked_forms_and_valid_tool_schema() {
    let home = host_home::linked::linked();
    let core = core_gate::tables::core_decl().unwrap();
    let forms = Forms::of(&core, &home.compiled, &home.forms);

    for verb in home.compiled.iter().flat_map(|pack| &pack.verbs) {
        for form in [&verb.input, &verb.output] {
            let schema = forms
                .schema(form)
                .unwrap_or_else(|| panic!("{}: no schema for {form}", verb.name));
            let args = json!({"type": "object", "properties": {"args": schema}});
            let tool = json!({"name": verb.name, "inputSchema": args});
            assert_eq!(host_mcp::Server::tool_schema_fault(&tool), None, "{form}");
        }
    }
}

#[test]
fn pack_tagging_is_linked_installs_and_walks_door_form_schemas() {
    let linked = host_home::linked::linked();
    let tag = linked
        .compiled
        .iter()
        .find(|decl| decl.name == pack_tagging::PACK)
        .expect("pack-tagging is linked in host-home");
    assert!(!tag.verbs.is_empty());

    let core = core_gate::tables::core_decl().unwrap();
    let forms = Forms::of(&core, &linked.compiled, &linked.forms);
    let mut checked = 0usize;
    for verb in &tag.verbs {
        for form in [&verb.input, &verb.output] {
            if !form.as_str().starts_with("tag.form.") {
                continue;
            }
            let schema = forms
                .schema(form)
                .unwrap_or_else(|| panic!("{}: no schema for {form}", verb.name));
            let args = json!({"type": "object", "properties": {"args": schema}});
            let tool = json!({"name": verb.name, "inputSchema": args});
            assert_eq!(host_mcp::Server::tool_schema_fault(&tool), None, "{form}");
            checked += 1;
        }
    }
    assert!(checked > 0);

    let read_args_form = pack_tagging::forms::names::READ_ARGS;
    let walked_read_args = forms
        .schema(&read_args_form)
        .expect("tag.form.read_args walked schema");
    assert!(walked_read_args.is_object());

    let home = Home::with(&[]);
    let shown: Value =
        serde_json::from_str(&said(home.run(["form-schema", read_args_form.as_str()]))).unwrap();
    assert!(shown["schema"].is_object());
    assert_eq!(shown["schema"], walked_read_args);

    let installed = home.run(["install", "tag"]);
    let stdout = String::from_utf8_lossy(&installed.stdout);
    let stderr = String::from_utf8_lossy(&installed.stderr);
    assert!(
        installed.status.success(),
        "oneiron install tag failed: stdout={stdout} stderr={stderr}"
    );
    assert!(
        !stdout.contains("pack.unknown_reference") && !stderr.contains("pack.unknown_reference"),
        "unexpected pack.unknown_reference: stdout={stdout} stderr={stderr}"
    );

    let verbs = home.owner("pack.list_verbs", Value::Null);
    let names: Vec<&str> = verbs
        .as_array()
        .expect("pack.list_verbs returns an array")
        .iter()
        .filter_map(|entry| entry["name"].as_str())
        .collect();
    assert!(names.contains(&"tag.read"), "tag.read missing: {names:?}");
    assert!(
        names.contains(&"tag.status"),
        "tag.status missing: {names:?}"
    );
    assert_eq!(
        home.owner("tag.status", json!({ "turns": [] }))["armed"],
        json!([])
    );
}
