use crate::project::{entity_key, row};
use core_memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use proofs_host::kit::artifact;
use proofs_host::program::{output, read, word};
use proofs_host::projects::Projects;
use serde_json::{Value, json};

#[track_caller]
fn display(entry: &Value, symbol: &Value, face: &Value) {
    assert_eq!(entry.get("symbol"), Some(symbol), "{entry}");
    assert_eq!(entry.get("face"), Some(face), "{entry}");
}

#[test]
fn a_lead_sets_a_symbol_and_a_number_face_and_the_parent_reads_both() {
    let home = Projects::with(&[]);
    let lead = home.stand_in("finch");
    let parent = home.starts("orchard", "grow pears", &home.device, &[&home.root()]);
    let p = home.starts("nursery", "grow saplings", &lead, &[&parent.id]);
    home.member_at(&lead, &p.place);
    let seen = |symbol: &Value, face: &Value| {
        let kids = home.owner_at(&parent.place, "project.read_children", parent.id.clone());
        assert_eq!(kids[0]["project"], p.id);
        let direct = home.owner_at(&p.place, "project.read", p.id.clone());
        for entry in [&kids[0], &direct] {
            assert_eq!(entry["name"], "nursery");
            assert_eq!(entry["status"], "active");
            display(entry, symbol, face);
        }
        kids[0].clone()
    };
    let set = |key: &str, value: &Value| {
        let args = json!({"project":p.id,(key):value});
        let verb = format!("project.set_{key}");
        assert_eq!(output(home.call_as(&lead, &p.place, &verb, args)), p.id);
    };
    let both = |symbol: &Value, face: &Value| {
        set("symbol", symbol);
        set("face", face);
        seen(symbol, face)
    };
    seen(&Value::Null, &Value::Null);
    let first = both(&json!("  🌱 "), &json!(0));
    both(&json!("second"), &json!(37));
    both(&first["symbol"], &first["face"]);
    set("symbol", &Value::Null);
    seen(&Value::Null, &json!(0));
    set("face", &Value::Null);
    seen(&Value::Null, &Value::Null);
}

#[test]
fn a_picture_face_is_taken_by_the_persons_rule_and_its_file_erases() {
    let home = Projects::with(&["artifacts"]);
    let lead = home.person("kite");
    home.give(
        lead.holder(),
        &["memory.read", "memory.write", "people.set_own_face"],
    );
    let p = home.starts("tiles", "paint tiles", &lead, &[&home.root()]);
    let upload = home.owner(
        "artifacts.upload",
        json!({"file": null, "name": "blue.png", "media_type": "image/png",
               "bytes": b"invented blue tile", "fork_from": null, "made_from": null}),
    );
    let picture = json!({"file": upload["file"], "version": upload["version"]});

    let set = || {
        let args = json!({"project":p.id,"face":picture});
        home.call_as(&lead, &p.place, "project.set_face", args)
    };
    let person = home.call_as(
        &lead,
        &home.place,
        "people.set_own_face",
        json!({"face":picture}),
    );
    assert_eq!(word(&person), "memory.no_such_row");
    let before = row(&home, &p);
    assert_eq!(word(&set()), word(&person));
    assert_eq!(row(&home, &p), before);

    let grant = home.give(lead.holder(), &["artifacts.read"]);
    assert_eq!(output(set()), p.id);
    let seen = || home.by(&lead, "project.read", p.id.clone());
    let face = &seen()["face"];
    assert_eq!(face["file"], picture["file"]);
    assert_eq!(face["version"], picture["version"]);
    assert_eq!(face["place"], home.place);
    home.take_back(&grant);
    let hidden = seen();
    display(&hidden, &Value::Null, &Value::Null);
    let key = artifact(&picture["file"]);
    let bytes = json!({"artifact": key, "version": picture["version"], "from": 0, "len": null});
    let denied = home.call_as(&lead, &home.place, "artifacts.read", bytes);
    assert_eq!(word(&denied), "grant.missing_power");

    let children = || home.owner("project.read_children", home.root());
    assert_eq!(children()[0]["face"], *face);
    home.owner("memory.erase", key.clone());
    assert!(home.owner("memory.read_row", key).is_null());
    let after_erase = children();
    display(&after_erase[0], &Value::Null, &Value::Null);
}

#[test]
fn a_symbol_over_the_setting_is_refused_and_taken_when_raised() {
    let home = Projects::with(&[]);
    let p = home.starts("dock", "store boats", &home.device, &[&home.root()]);
    let key = "project.symbol_max_bytes";
    assert_eq!(home.setting(key), 64);
    let full = "⚓".repeat(21) + "!";

    let set = |symbol: &str| {
        let args = json!({"project":p.id,"symbol":symbol});
        home.call_as(&home.device, &p.place, "project.set_symbol", args)
    };
    output(set(&full));
    let before = row(&home, &p);
    let longer = full + "?";
    assert_eq!(word(&set(&longer)), "project.symbol_too_long");
    assert_eq!(row(&home, &p), before);
    home.set(key, json!({"Int": 65}));
    output(set(&longer));
    assert_eq!(home.owner("project.read", p.id.clone())["symbol"], longer);
}

#[test]
fn a_rename_after_a_set_keeps_both() {
    let home = Projects::with(&[]);
    let p = home.starts("sails", "mend sails", &home.device, &[&home.root()]);
    home.owner("project.archive", p.id.clone());
    home.owner(
        "project.set_symbol",
        json!({"project": p.id, "symbol": "moonreed"}),
    );
    home.owner("project.set_face", json!({"project": p.id, "face": 9}));
    home.owner(
        "project.rename",
        json!({"project": p.id, "name": "slipway"}),
    );
    let seen = home.owner("project.read", p.id.clone());
    assert_eq!(seen["name"], "slipway");
    assert_eq!(seen["symbol"], "moonreed");
    assert_eq!(seen["face"], 9);
    assert_eq!(seen["status"], "archived");
    let found = |words: &str| {
        let query = json!({"words": words, "vector": null, "tables": [TABLE_ENTITY], "limit": 32});
        let hits = home.owner("memory.search", query);
        hits.as_array()
            .unwrap()
            .iter()
            .any(|hit| hit["key"] == entity_key(&p))
    };
    assert!(found("slipway"));
    assert!(!found("moonreed"));
}

#[test]
fn b10_goal_spec_revision_change_moves_project_entity_version_and_closes_experiment_campaign() {
    let home = Projects::with(&["experiment", "skills"]);
    let lead = home.stand_in("tern");
    let p = home.starts("orchard", "sort fruit", &lead, &[&home.root()]);
    home.member_at(&lead, &p.place);
    let set = |target: &str, expected: Option<u64>| {
        json!({
            "project": p.id, "expected_revision": expected,
            "spec": {
                "summary": "Identify ripe pears", "why": null,
                "axes": [{"name": "accuracy", "kind": "primary", "unit": "%", "target": target}],
                "preferences": []
            }
        })
    };
    let first = home.owner_at(&p.place, "project.set_goal_spec", set(">= 90", None));
    assert_eq!(first["revision"], 1);
    let version = || row(&home, &p)["version"].clone();
    let pinned = version();
    assert!(!pinned.is_null());
    let update = set(">= 95", Some(1));
    let denied = home.call_as(&lead, &p.place, "project.set_goal_spec", update.clone());
    assert_eq!(word(&denied), "project.goal_spec_board_only");
    assert_eq!(version(), pinned);

    let file = "---\nname: fruit\ndescription: Sort pears by ripeness.\n---\nLook at the colour.\n";
    let save = json!({"file": file, "files": [], "protected": false, "shipped_by": null});
    let skill = home.owner_at(&p.place, "skills.save", save);
    let thing = RowKey::by_id(TABLE_ENTITY, read(&skill["skill"]));
    let axis = &first["axes"][0];
    let open = json!({
        "target": {"filler": "skills", "thing": thing},
        "goal": entity_key(&p), "goal_revision": first["revision"],
        "axes": [{"name": axis["name"], "kind": axis["kind"], "from": "Cases"}],
        "incumbent": core_pack_api::ContentHash::of(file.as_bytes()).0,
        "scorer": "Digest", "axis_filler": null, "replaces": null
    });
    let opened = home.owner_at(&p.place, "experiment.open", open);
    let select = || {
        let campaign = json!({"campaign": opened["campaign"]});
        home.owner_at(&p.place, "experiment.select", campaign)
    };
    let running = select();
    assert_eq!(running["campaign"]["state"], "Running");
    assert_eq!(running["goal"], entity_key(&p));
    assert_eq!(running["goal_revision"], 1);

    let second = home.owner_at(&p.place, "project.set_goal_spec", update);
    assert_eq!(second["revision"], 2);
    assert_ne!(version(), pinned);
    assert_eq!(
        home.owner_at(&p.place, "project.read_goal_spec", p.id.clone()),
        second
    );
    home.owner_at(&p.place, "experiment.advance", json!({}));
    assert_eq!(select()["campaign"]["state"], "Closed");
}
