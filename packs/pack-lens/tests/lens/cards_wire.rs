//! Card manifests, state and fallback behavior on surfaces with different kits.

use crate::set_up::text;
use pack_lens::wire::atom::{LensAtom, LensNode};
use pack_lens::wire::generated_ui::*;
use pack_lens::wire::wire_ids::{LensAtomId, LensRenderId};
use serde_json::{Value, json};

fn stores(
    id: &str,
    atom: Value,
    actions: Value,
    state: Value,
) -> pack_lens::Result<GeneratedUiCard> {
    let filter = LensNode::with_fallback_text(
        LensAtomId::new(id).unwrap(),
        serde_json::from_value(atom).map_err(|e| pack_lens::Error::InvalidConfig(e.to_string()))?,
        text("component unavailable"),
    );
    let sheet =
        serde_json::from_value(json!({"kind":"sheet","props":{"title":"Stores","rows":[]}}))
            .unwrap();
    let mut root = LensNode::new(LensAtomId::new("stores").unwrap(), sheet);
    root.children.push(filter);
    GeneratedUiCard::interactive(
        LensRenderId::new("stores-card").unwrap(),
        GeneratedLens::new(root)?,
        serde_json::from_value(actions).unwrap(),
        serde_json::from_value(state).unwrap(),
    )
}

#[test]
fn quick_filter_keeps_its_action_only_on_surfaces_that_draw_it() {
    let action = json!({"command":"stores.filter"});
    let atom = json!({"kind":"quick_filter","props":{
        "id":"status", "label":"Status","action":action, "selected":["open"],
        "options":[{"value":"open","label":"Open"},{"value":"closed","label":"Closed"}]
    }});
    let filter = |selected: Value| {
        let mut props = atom["props"].clone();
        props["selected"] = selected;
        serde_json::from_value::<pack_lens::wire::atom::QuickFilterAtom>(props)
    };
    filter(json!(["open", "closed"])).unwrap();
    for (selected, why) in [
        (
            json!(["open", "open"]),
            "quick filter selected values must not contain duplicates",
        ),
        (
            json!(["other"]),
            "quick filter selected value must be present in options",
        ),
    ] {
        assert!(filter(selected).unwrap_err().to_string().contains(why));
    }
    let manifest =
        json!([{"elementId":"status","actionId":"stores.filter","tier":"local","action":action}]);
    let card = stores(
        "status",
        atom,
        manifest,
        json!({"status":{"type":"token","value":"open"}}),
    )
    .unwrap();
    let render = card.render().unwrap();
    assert_eq!(render.actions, card.actions);
    assert_eq!(render.actions[0].element_id.as_str(), "status");
    let wire = serde_json::to_vec(&render).unwrap();
    assert_eq!(
        serde_json::from_slice::<GeneratedUiRender>(&wire).unwrap(),
        render
    );

    let surface = GeneratedUiSurfaceCapabilities::text_only();
    let render = card.render_for_surface(&surface).unwrap();
    assert!(render.actions.is_empty());
    assert!(
        render
            .nodes
            .iter()
            .all(|node| matches!(node.atom, LensAtom::TextBlock(_)))
    );
    let [root, child] = &render.nodes[..] else {
        panic!("two nodes")
    };
    assert_eq!(root.child_refs, [child.id.clone()]);
    assert_eq!(root.fallback_text, card.tree.root().fallback_text);
    assert_eq!(
        child.atom.default_fallback_text().as_str(),
        "component unavailable"
    );
    let mut stream = GeneratedUiStream::new();
    for segment in card.segments_for_surface(&surface).unwrap() {
        stream.push(segment).unwrap();
    }
    assert_eq!(stream.into_render().unwrap(), render);
}

fn badge(label: Value) -> pack_lens::Result<GeneratedUiCard> {
    let state = json!({
        "count":{"type":"number","value":2}, "reading":{"type":"token","value":"units"},
        "name":{"type":"text","value":"reader"}, "picked":{"type":"bool","value":true}
    });
    let atom = json!({"kind":"component","props":{
        "catalog":"stores","name":"badge","props":{"label":label}
    }});
    stores("badge", atom, json!([]), state)
}

fn badge_surface(label: &str) -> GeneratedUiSurfaceCapabilities {
    serde_json::from_value(json!({
        "catalog":"stores", "catalogVersion":"1.0.0", "primitives":["sheet","text_block"],
        "expressions":{"computed":["count"]}, "components":[{"name":"badge","schema":{
            "type":"object","required":["label"],"properties":{"label":{"const":label}}
        }}]
    }))
    .unwrap()
}

#[test]
fn predicate_algebra_controls_schema_lowering() {
    let surface = badge_surface("yes");
    let count = |op: &str, literal: f64| json!({ "$state": "/count", op: literal });
    let reading = |op: &str, literal: &str| json!({ "$state": "/reading", op: literal });
    let cases = [
        (json!(true), true),
        (json!(false), false),
        (count("eq", 2.0), true),
        (count("neq", 2.0), false),
        (count("gt", 1.0), true),
        (count("gt", 2.0), false),
        (count("gte", 2.0), true),
        (count("lt", 2.0), false),
        (count("lte", 2.0), true),
        (reading("eq", "units"), true),
        (reading("neq", "units"), false),
        (json!({ "$state": "/name", "eq": "reader" }), true),
        (json!({ "$state": "/picked", "eq": true }), true),
        (json!({ "$state": "/picked", "neq": true }), false),
        (json!([count("gt", 1.0), reading("eq", "units")]), true),
        (json!([count("gt", 1.0), reading("eq", "revenue")]), false),
        (json!({ "$and": [true, count("lt", 3.0)] }), true),
        (json!({ "$or": [false, reading("eq", "revenue")] }), false),
        (json!({ "$or": [false, reading("eq", "units")] }), true),
        (json!({ "$or": [[true, false], { "$and": [true] }] }), true),
    ];
    for (predicate, expected) in cases {
        let label = json!({"$cond":predicate,"$then":"yes","$else":"no"});
        let card = badge(label).unwrap();
        let render = card.render_for_surface(&surface).unwrap();
        let badge = &render.nodes[1];
        assert_eq!(badge.id.as_str(), "badge");
        assert_eq!(
            matches!(badge.atom, LensAtom::Component(_)),
            expected,
            "{predicate}"
        );
    }
}

#[test]
fn badge_expressions_reject_unknown_predicates_and_wrong_state_types() {
    for predicate in [
        json!({ "not": { "$state": "/picked", "eq": true } }),
        json!({ "$not": { "$state": "/picked", "eq": true } }),
        json!({ "$state": "/count", "in": [1, 2] }),
        json!({ "$state": "/count", "eq": 1, "neq": 2 }),
        json!({ "$state": "/count" }),
        json!({ "$state": "/count", "eq": null }),
        json!({ "$state": "/count", "eq": { "$state": "/count" } }),
        json!({ "$state": "/reading", "gt": "a" }),
        json!({ "$state": "count", "eq": 2 }),
        json!([]),
        json!({ "$and": [] }),
        json!({ "$or": "picked" }),
        json!({ "$and": [true], "$or": [true] }),
        json!(1),
        json!("true"),
        json!(null),
        json!({ "$state": "/missing", "eq": 1 }),
        json!({ "$state": "/count", "eq": "2" }),
        json!({ "$state": "/reading", "eq": true }),
        json!({ "$state": "/reading", "gt": 1 }),
        json!({ "$state": "/picked", "lte": 1 }),
    ] {
        let condition = json!({"$cond":predicate,"$then":"yes","$else":"no"});
        assert!(badge(condition).is_err(), "{predicate}");
    }
    for invalid in [
        json!({ "$cond": true, "$then": "yes" }),
        json!({ "$cond": true, "$else": "no" }),
        json!({ "$cond": true, "$then": "yes", "$else": "no", "$default": "maybe" }),
    ] {
        assert!(badge(invalid).is_err());
    }
    let bad_count = json!({"$computed":"count","args":{"of":[{"$state":"/count"}]}});
    assert_eq!(
        badge(bad_count).unwrap_err().to_string(),
        "generated-ui $computed Count takes bool values, not number"
    );
}

#[test]
fn a_template_reads_at_most_one_declared_key() {
    for (template, label) in [
        ("Hello, ${/name}!", "Hello, reader!"),
        ("${/count} of 3 in", "2 of 3 in"),
        ("reading ${/reading}", "reading units"),
        ("no read at all", "no read at all"),
    ] {
        let card = badge(json!({"$template": template})).unwrap();
        let rendered = card.render_for_surface(&badge_surface(label)).unwrap();
        assert!(
            matches!(rendered.nodes[1].atom, LensAtom::Component(_)),
            "{template}"
        );
    }
    for template in [
        json!({ "$template": "${/name} reads ${/reading}" }),
        json!({ "$template": "${/picked}" }),
        json!({ "$template": "${name}" }),
        json!({ "$template": "${/missing}" }),
        json!({ "$template": "${/name" }),
        json!({ "$template": 3 }),
        json!({ "$template": "x", "fallback": "y" }),
    ] {
        assert!(badge(template).is_err());
    }
}

#[test]
fn interpolation_requires_declared_text_number_or_token_state() {
    let atom = json!({"kind":"text_block","props":{"spans":[
        {"type":"interpolation","value":{"key":"picked","fallback":"12"}}
    ]}});
    let span = &atom["props"]["spans"][0];
    let mut blank = span.clone();
    blank["value"]["fallback"] = json!(" ");
    for (spans, why) in [
        (json!([]), "text block must contain at least one span"),
        (
            json!([span, span]),
            "text block must contain at most one escaped interpolation",
        ),
        (
            json!([blank]),
            "text block interpolation fallback must not be empty",
        ),
    ] {
        let props = json!({"spans":spans});
        let err =
            serde_json::from_value::<pack_lens::wire::atom::TextBlockAtom>(props).unwrap_err();
        assert!(err.to_string().contains(why), "{err}");
    }
    let card = |state| stores("foot", atom.clone(), json!([]), state);
    for value in [
        json!({"type":"number","value":12.0}),
        json!({"type":"text","value":"twelve"}),
        json!({"type":"token","value":"reading-b"}),
    ] {
        card(json!({"picked":value})).unwrap();
    }
    for state in [json!({}), json!({"total":{"type":"number","value":14.0}})] {
        let error = card(state).unwrap_err();
        assert_eq!(
            error.to_string(),
            "generated-ui interpolation must read a declared $state key"
        );
    }
    let boolean = card(json!({"picked":{"type":"bool","value":true}})).unwrap_err();
    assert_eq!(
        boolean.to_string(),
        "generated-ui interpolation must not read a bool $state value"
    );
}

#[test]
fn state_patches_preserve_the_schema_and_the_bare_pointer() {
    let number = json!({"type":"number","value":13.0});
    let boolean = json!({"type":"bool","value":false});
    let declared = serde_json::from_value(json!({"picked":number})).unwrap();
    let path = "/$state/picked";
    let read = |wire: Value| {
        let op: GeneratedUiStatePatch = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(&op).unwrap(), wire);
        op
    };
    let add = |path| read(json!({"op":"add","path":path,"value":number}));
    let replace = |path, value: &Value| read(json!({"op":"replace","path":path,"value":value}));
    let remove = || read(json!({"op":"remove","path":path}));
    let empty = GeneratedUiStateSnapshot::default();
    let extra = serde_json::from_value(json!({"extra":number})).unwrap();
    let changed = serde_json::from_value(json!({"picked":boolean})).unwrap();
    for (current, patch, why) in [
        (
            &declared,
            add("/$state/other"),
            "state patch must address a declared $state key",
        ),
        (
            &declared,
            replace(path, &boolean),
            "state patch must not change number to bool",
        ),
        (
            &empty,
            replace(path, &number),
            "state patch must address a present $state key",
        ),
        (
            &declared,
            replace("/values/picked", &number),
            "state patch path must be an exact /$state/<key> pointer",
        ),
        (
            &extra,
            remove(),
            "card state must not contain undeclared $state keys",
        ),
        (
            &changed,
            remove(),
            "card state must not change a declared $state type",
        ),
    ] {
        let err = apply_generated_ui_state_patch(&declared, current, &[patch]).unwrap_err();
        assert_eq!(err.to_string(), format!("generated-ui {why}"));
    }
    let filled = apply_generated_ui_state_patch(&declared, &empty, &[add(path)]).unwrap();
    assert_eq!(filled, declared);
    read(json!({"op":"remove","path":format!("/$state/{}","a".repeat(4097))}));
    let invalid = json!({"op":"remove","path":path,"value":1});
    assert!(serde_json::from_value::<GeneratedUiStatePatch>(invalid).is_err());
}
