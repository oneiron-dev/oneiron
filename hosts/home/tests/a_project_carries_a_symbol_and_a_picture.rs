//! Project display facts at the same door as a rename.
use core_memory::TABLE_ENTITY;
use core_pack_api::rows::store::RowKey;
use core_project::ProjectId;
use proofs_host::kit::artifact;
use proofs_host::program::{output, read, word};
use proofs_host::projects::{Project, Projects};
use serde_json::{Value, json};

fn entity_key(p: &Project) -> Value {
    let id: ProjectId = read(&p.id);
    json!(RowKey::by_id(TABLE_ENTITY, id.0))
}

#[track_caller]
fn assert_present_null(entry: &Value, field: &str) {
    let map = entry
        .as_object()
        .unwrap_or_else(|| panic!("expected JSON object, got {entry}"));
    assert_eq!(
        map.get(field),
        Some(&Value::Null),
        "field `{field}` must be present and null in {entry}"
    );
}

#[test]
fn a_lead_sets_a_symbol_and_a_number_face_and_the_parent_reads_both() {
    let home = Projects::with(&[]);
    let lead = home.stand_in("finch");
    let parent = home.starts("orchard", "grow pears", &home.device, &[&home.root()]);
    let p = home.starts("nursery", "grow saplings", &lead, &[&parent.id]);
    home.member_at(&lead, &p.place);
    let child = || {
        let list = home.owner_at(&parent.place, "project.read_children", parent.id.clone());
        assert_eq!(list[0]["project"], p.id);
        list[0].clone()
    };
    let symbol = |value: Value| {
        let args = json!({"project": p.id, "symbol": value});
        assert_eq!(
            output(home.call_as(&lead, &p.place, "project.set_symbol", args)),
            p.id
        );
    };
    let face = |value: Value| {
        let args = json!({"project": p.id, "face": value});
        assert_eq!(
            output(home.call_as(&lead, &p.place, "project.set_face", args)),
            p.id
        );
    };
    let before = child();
    assert_present_null(&before, "symbol");
    assert_present_null(&before, "face");
    let before_read = home.owner_at(&p.place, "project.read", p.id.clone());
    assert_present_null(&before_read, "symbol");
    assert_present_null(&before_read, "face");
    symbol(json!("  🌱 "));
    face(json!(0));
    let shown = child();
    assert_eq!(shown["name"], "nursery");
    assert_eq!(shown["symbol"], "  🌱 ");
    assert_eq!(shown["face"], 0);
    assert_eq!(shown["status"], "active");

    // Each inverse is the very same verb, with what the read handed before.
    symbol(json!("second"));
    face(json!(37));
    let changed = child();
    assert_eq!(changed["symbol"], "second");
    assert_eq!(changed["face"], 37);
    symbol(shown["symbol"].clone());
    face(shown["face"].clone());
    let back = child();
    assert_eq!(back["symbol"], shown["symbol"]);
    assert_eq!(back["face"], shown["face"]);
    symbol(Value::Null);
    let one = child();
    assert_present_null(&one, "symbol");
    assert_eq!(one["face"], 0);
    face(Value::Null);
    let cleared = child();
    assert_present_null(&cleared, "symbol");
    assert_present_null(&cleared, "face");
    let cleared_read = home.owner_at(&p.place, "project.read", p.id.clone());
    assert_present_null(&cleared_read, "symbol");
    assert_present_null(&cleared_read, "face");
}

#[test]
fn one_with_no_rank_is_refused_by_the_renames_own_word() {
    let home = Projects::with(&[]);
    let [lead, member] = ["tern", "wren"].map(|name| home.stand_in(name));
    let p = home.starts("canal", "move seeds", &lead, &[&home.root()]);
    output(home.revises(&home.device, &p, |rev| {
        rev.seats.members.push(read(&member.id))
    }));
    for seat in [&member, &lead] {
        home.member_at(seat, &p.place);
    }
    let row = || home.owner("memory.read_row", entity_key(&p));
    let before = row();
    let rename = home.call_as(
        &member,
        &p.place,
        "project.rename",
        json!({"project": p.id, "name": "lock"}),
    );
    assert_eq!(word(&rename), "project.rename_lead_or_board_only");
    for (verb, args) in [
        (
            "project.set_symbol",
            json!({"project": p.id, "symbol": "S"}),
        ),
        ("project.set_face", json!({"project": p.id, "face": 12})),
    ] {
        let untouched = row();
        let denied = home.call_as(&member, &p.place, verb, args.clone());
        assert_eq!(word(&denied), word(&rename));
        assert_eq!(row(), untouched);
        assert_eq!(output(home.call_as(&lead, &p.place, verb, args)), p.id);
    }
    assert_ne!(row(), before);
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
        home.call_as(
            &lead,
            &p.place,
            "project.set_face",
            json!({"project": p.id, "face": picture}),
        )
    };
    let person = home.call_as(
        &lead,
        &home.place,
        "people.set_own_face",
        json!({"face": picture}),
    );
    assert_eq!(word(&person), "memory.no_such_row");
    let before = home.owner("memory.read_row", entity_key(&p));
    assert_eq!(word(&set()), word(&person));
    assert_eq!(home.owner("memory.read_row", entity_key(&p)), before);

    let grant = home.give(lead.holder(), &["artifacts.read"]);
    assert_eq!(output(set()), p.id);
    let seen = || home.by(&lead, "project.read", p.id.clone());
    let face = &seen()["face"];
    assert_eq!(face["file"], picture["file"]);
    assert_eq!(face["version"], picture["version"]);
    assert_eq!(face["place"], home.place);
    home.take_back(&grant);
    let hidden = seen();
    assert_present_null(&hidden, "symbol");
    assert_present_null(&hidden, "face");
    let key = artifact(&picture["file"]);
    let bytes = json!({"artifact": key, "version": picture["version"], "from": 0, "len": null});
    let denied = home.call_as(&lead, &home.place, "artifacts.read", bytes);
    assert_eq!(word(&denied), "grant.missing_power");

    let children = || home.owner("project.read_children", home.root());
    assert_eq!(children()[0]["face"], *face);
    home.owner("memory.erase", key.clone());
    assert!(home.owner("memory.read_row", key).is_null());
    let after_erase = children();
    assert_present_null(&after_erase[0], "symbol");
    assert_present_null(&after_erase[0], "face");
}

#[test]
fn a_symbol_over_the_setting_is_refused_and_taken_when_raised() {
    let home = Projects::with(&[]);
    let p = home.starts("dock", "store boats", &home.device, &[&home.root()]);
    let key = "project.symbol_max_bytes";
    assert_eq!(home.setting(key), 64);
    let full = "⚓".repeat(21) + "!";
    let set = |s: &str| {
        home.call_as(
            &home.device,
            &p.place,
            "project.set_symbol",
            json!({"project": p.id, "symbol": s}),
        )
    };
    output(set(&full));
    let before = home.owner("memory.read_row", entity_key(&p));
    let longer = full + "?";
    assert_eq!(word(&set(&longer)), "project.symbol_too_long");
    assert_eq!(home.owner("memory.read_row", entity_key(&p)), before);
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
    let version = || home.owner("memory.read_row", entity_key(&p))["version"].clone();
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
