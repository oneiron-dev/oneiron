use core_pack_api::base::{Id, register::Name};
use host_home::linked::{STOCK_PACKS, linked};
use host_node::door::ask;
use host_node::forms::{Forms, RpcFormBinding};
use pack_tasks::forms::names::ANSWER_ARGS;
use proofs_host::program::{Home, said};
use serde_json::{Value, json};

pub(crate) fn assert_tool(name: &Name, schema: &Value) {
    let args = json!({"type":"object","properties":{"args":schema}});
    let tool = json!({"name":name,"inputSchema":args});
    assert_eq!(host_mcp::Server::tool_schema_fault(&tool), None, "{name}");
}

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
    let home = linked();
    let packs: Vec<_> = home
        .compiled
        .iter()
        .map(|pack| pack.name.as_str())
        .collect();
    let optional = packs
        .strip_prefix(STOCK_PACKS)
        .expect("stock packs in install order");
    assert_eq!(optional[0], "documents");
    for name in ["recall_physics", "recall_graph"] {
        assert!(
            !STOCK_PACKS.contains(&name) && optional.contains(&name),
            "{name}"
        );
    }
    assert_eq!(home.compiled.len(), home.bodies.len());
    for (pack, body) in home.compiled.iter().zip(&home.bodies) {
        assert_eq!(pack.pin(), body.pin(), "{}", pack.name);
    }

    let core = core_gate::tables::core_decl().unwrap();
    let forms = Forms::of(&core, &home.compiled, &home.forms);
    crate::form_unit_notes::check_descriptions(&forms);
    check_paging(&forms, std::iter::once(&core).chain(&home.compiled));

    let mut rpc_verbs = 0;
    let mut walked_tag = false;
    for pack in &home.compiled {
        for verb in &pack.verbs {
            rpc_verbs += usize::from(forms.rpc_binding(&verb.name).is_some());
            for form in [&verb.input, &verb.output] {
                let schema = forms
                    .schema(form)
                    .unwrap_or_else(|| panic!("{}: no schema for {form}", verb.name));
                assert_tool(&verb.name, &schema);
                walked_tag |=
                    pack.name == pack_tagging::PACK && form.as_str().starts_with("tag.form.");
            }
        }
    }
    assert!(rpc_verbs > 300, "{rpc_verbs} RPC bindings");
    assert!(walked_tag, "tag must supply walked forms");
    let read_args_form = pack_tagging::forms::names::READ_ARGS;
    let walked_read_args = forms.schema(&read_args_form).unwrap();
    assert!(walked_read_args.is_object());

    let home = Home::with(&[]);
    let shown: Value =
        serde_json::from_str(&said(home.run(["form-schema", read_args_form.as_str()]))).unwrap();
    assert_eq!(shown["schema"], walked_read_args);
    let installed = home.run(["install", "tag"]);
    for stream in [&installed.stdout, &installed.stderr] {
        assert!(
            !String::from_utf8_lossy(stream).contains("pack.unknown_reference"),
            "{installed:?}"
        );
    }
    said(installed);
    let verbs = home.owner("pack.list_verbs", Value::Null);
    for name in ["tag.read", "tag.status"] {
        assert!(
            verbs
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["name"] == name),
            "{name}: {verbs}"
        );
    }
    assert_eq!(
        home.owner("tag.status", json!({"turns":[]}))["armed"],
        json!([])
    );
}

/// SDK paths cross tuple indices, nullable fields and tagged enum payloads.
fn field<'a>(schema: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(schema, |at, name| {
        let within = |form: &'a Value| match name.parse::<usize>() {
            Ok(index) => form["prefixItems"].get(index).or(form.get("items")),
            Err(_) => form["properties"].get(name),
        };
        let variants = |key: &str| at[key].as_array()?.iter().find_map(within);
        within(at)
            .or_else(|| variants("anyOf"))
            .or_else(|| variants("oneOf"))
    })
}

fn check_page(forms: &Forms, form: &RpcFormBinding, row: &Value) {
    let name = form.verb.as_str();
    let (input, output) = (&form.input_schema, &form.output_schema);
    let kind = row["kind"].as_str().expect("SDK page kind");
    // Two verbs intentionally carry arbitrary JSON in one direction.
    if name != "talk.read.session" {
        let key = row["listKey"].as_str();
        let items = key
            .map_or(Some(output), |key| field(output, key))
            .unwrap_or_else(|| panic!("{name}: missing {key:?}"));
        let piece = key.is_some_and(|s| s.ends_with("bytes") || s.ends_with("text"));
        assert!(piece || items["type"] == "array", "{name}: {key:?}");
        if let Some(cursor) = row["outKey"].as_str() {
            let from = if kind == "last" {
                &items["items"]
            } else {
                output
            };
            assert!(field(from, cursor).is_some(), "{name}: no output {cursor}");
        }
    }
    let no_args = row.get("first").is_some_and(Value::is_null);
    assert_eq!(no_args, input["type"] == "null", "{name}");
    let Some(cursor) = row["inKey"].as_str() else {
        assert_eq!(kind, "once", "{name}: no input cursor");
        return;
    };
    let takes_cursor = name == "program.read" || field(input, cursor).is_some();
    assert!(takes_cursor, "{name}: no input {cursor}");
    // The schema probe can mark a defaulted cursor after an ID as required.
    // Both wake readers accept a real agent ID, but only one defaults its cursor.
    if field(input, "agent").is_some() && field(output, "wakes").is_some() {
        assert_eq!(cursor, "cursor", "{name}");
        let mut args = row["first"].clone();
        args["agent"] = json!(Id::default());
        forms.rpc_request_bytes(&form.verb, args).unwrap().unwrap();
        return;
    }
    let required = input["required"].as_array().into_iter().flatten();
    for key in required.filter_map(Value::as_str) {
        if [cursor, "count", "len", "limit", "size"].contains(&key) {
            assert!(
                row["first"].get(key).is_some(),
                "{name}: first page lacks {key}"
            );
        }
    }
}

fn check_unpaged(forms: &Forms, form: &RpcFormBinding) {
    let name = form.verb.as_str();
    let (input, output) = (&form.input_schema, &form.output_schema);
    let bare_list = input["type"] == "null" && output["type"] == "array";
    assert!(!bare_list, "missing {name}");
    let cursors = [
        "after",
        "from",
        "page",
        "offset",
        "cursor",
        "handle",
        "resume_cursor",
        "after_seq",
    ];
    let has = |key| field(input, key).is_some();
    for key in cursors.into_iter().filter(|&key| has(key)) {
        assert!(field(output, "next").is_none(), "missing {name}");
        assert!(field(output, "next_after").is_none(), "missing {name}");
        // Bounds, page sizes, addresses and a shared input form are not continuations.
        let args = match key {
            "after" if matches!(name, "talk.read.span" | "talk.read.threads") => continue,
            "page" if matches!(name, "skills.find" | "talk.wake.read" | "tasks.get") => continue,
            // A conditional whole-file read may omit both range bounds.
            "from" if has("if_none_match") && has("len") => {
                assert_eq!(output["properties"]["bytes"]["type"], "array", "{name}");
                assert_eq!(output["properties"]["total"]["type"], "integer", "{name}");
                json!({"file": Id::default()})
            }
            // Storage policy previews take a batch supplied by the caller.
            "page" if has("page.things") && has("page.spaces") => {
                json!({"page":{"things":[], "spaces":[]}})
            }
            _ => panic!("missing {name} with cursor {key}"),
        };
        forms.rpc_request_bytes(&form.verb, args).unwrap().unwrap();
    }
}

fn check_paging<'a>(forms: &Forms, packs: impl Iterator<Item = &'a core_pack_api::Declaration>) {
    use core_pack_api::{Access, runner::GuestStep};
    use std::collections::BTreeMap;

    let mut guest = proofs_host::javascript::guest("finish(__PAGED_VERBS);");
    let mut rows: BTreeMap<String, Value> = match guest.step(None, &mut 0) {
        GuestStep::Done { output } => serde_json::from_slice(&output).unwrap(),
        step => panic!("SDK page catalogue: {step:?} {:?}", guest.trap_text()),
    };
    // A removed verb and its removed SDK row would otherwise agree.
    for name in [
        "app.row.query",
        "app.stream.read",
        "artifacts.list",
        "artifacts.read",
        "artifacts.serve",
        "artifacts.tree.read",
        "codemode.calls.read",
        "codemode.result.read",
        "consolidate.conflict.page",
        "consolidate.strength.page",
        "dispatch.inbox",
        "extract.owed.page",
        "fold.output.read",
        "loop.steps",
        "program.read",
        "rented.gce.account.list",
        "seatattach.wakes.take",
        "talk.read.session",
    ] {
        assert!(rows.contains_key(name), "missing {name}");
    }
    for verb in packs.flat_map(|pack| &pack.verbs) {
        let name = verb.name.as_str();
        let row = rows.remove(name);
        if verb.access != Access::Read || verb.fills.is_some() {
            assert!(row.is_none(), "{name} is not a public read");
            continue;
        }
        let Some(form) = forms.rpc_binding(&verb.name) else {
            assert!(row.is_none(), "{name} has no RPC binding");
            continue;
        };
        let Some(row) = row else {
            check_unpaged(forms, &form);
            continue;
        };
        let (input, output) = (&form.input_schema, &form.output_schema);
        for (schema, raw) in [(input, "program.read"), (output, "talk.read.session")] {
            let any = ["type", "anyOf", "oneOf"]
                .iter()
                .all(|&key| schema.get(key).is_none());
            assert_eq!(any, name == raw, "{name}: {schema}");
        }
        check_page(forms, &form, &row);
        for change in row["with"].as_object().into_iter().flat_map(|m| m.values()) {
            let variant = proofs_host::program::with(&row, change.clone());
            check_page(forms, &form, &variant);
        }
    }
    assert!(rows.is_empty(), "page rows without verbs: {rows:?}");
}

#[test]
fn job_end_args_has_typed_object_schema() {
    let forms = Forms::walked(&[pack_talk::forms]);
    let form = pack_talk::forms::names::JOB_END_ARGS;
    let schema = forms.schema(&form).expect("talk.form.job_end_args schema");
    assert_eq!(schema["type"], "object", "{schema}");
    assert_eq!(schema["required"], json!([]), "{schema}");
    let props = schema["properties"].as_object().expect("properties object");
    for field in [
        "placing", "parts", "end", "level", "post", "order", "request", "result", "report",
    ] {
        assert!(props.contains_key(field), "missing {field}: {schema}");
    }
    assert_tool(&pack_talk::verbs::TURN_JOB_END, &schema);
}
