//! Negotiating kit and app catalogs through their published descriptors.
use crate::set_up::{component, file, home, propose, render_version, text, vault};
use GeneratedUiCatalog as Catalog;
use GeneratedUiCatalogVersion as Version;
use GeneratedUiPrimitive as Primitive;
use GeneratedUiSurfaceCapabilities as Surface;
use pack_lens::wire::atom::{GENERATED_LENS_ATOM_KINDS, LensAtom};
use pack_lens::wire::bounds::{WireBounds, check_wire_bounds};
use pack_lens::wire::generated_ui::*;
use pack_lens::{forms::Rendered, verbs};
use serde_json::{Value, json};

#[test]
fn kit_catalog_and_primitives_match_the_wire() {
    let builtin = Catalog::parse("lens_atom_kit").unwrap();
    assert_eq!(builtin, Catalog::LensAtomKit);
    let kit = Surface::all_atom_kit();
    let stock = GeneratedUiCatalogDescriptor::lens_atom_kit();
    let names: Vec<_> = stock.components.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        ["Chart", "Drawing", "Motion", "architecture_diagram"]
    );
    assert_eq!(kit.catalog_version.as_str(), LENS_ATOM_KIT_CATALOG_VERSION);
    let wire =
        json!({"catalog":"lens_atom_kit","catalogVersion":"3.0.0","components":kit.components});
    assert_eq!(serde_json::to_value(stock).unwrap(), wire);
    assert_eq!(Primitive::ALL.len() + 1, GENERATED_LENS_ATOM_KINDS.len());
    for (&atom, &kind) in Primitive::ALL.iter().zip(GENERATED_LENS_ATOM_KINDS) {
        assert_eq!(atom.as_str(), kind);
        assert_eq!(serde_json::to_value(atom).unwrap(), kind);
        assert!(kit.supports(atom));
    }
    assert!(!kit.supports(Primitive::Component));
    assert_eq!(Primitive::ResultSet.minimum_catalog_version(), 3);
    assert_eq!(Primitive::Media.minimum_catalog_version(), 2);
    let old = Surface::new(builtin.clone(), 2, Primitive::ALL.to_vec());
    assert!(!old.supports(Primitive::ResultSet));
    assert!(old.supports(Primitive::Media));
    for plain in [Surface::text_only(), Surface::new(builtin, 0, vec![])] {
        assert!(plain.supports(Primitive::TextBlock));
        assert!(!plain.supports(Primitive::Sheet));
    }
}

#[test]
fn catalog_names_are_bounded_tokens_and_versions_follow_semver() {
    let long = format!("1.2.3-{}", "a".repeat(4096));
    for version in [
        "0.0.0",
        "1.2.3",
        "1.0.0-alpha.1+build.5",
        "3.0.0-rc-1",
        "1.2.3+001",
        &long,
    ] {
        assert_eq!(Version::new(version).unwrap().as_str(), version);
    }
    for version in [
        "01.2.3",
        "1.2",
        "1.2.3.4",
        "1.2.3-01",
        "1.2.3-",
        "1.2.3+",
        "1.2.3-a..b",
        "v1.2.3",
    ] {
        let error = Version::new(version).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("must be a semver MAJOR.MINOR.PATCH"),
            "{version}"
        );
    }
    let catalog = "app_catalog_over_limit";
    let app: Surface =
        serde_json::from_value(json!({"catalog":catalog,"catalogVersion":"1.0.0"})).unwrap();
    assert_eq!(serde_json::to_value(&app.catalog).unwrap(), catalog);
    assert_eq!(
        serde_json::to_value(Catalog::LensAtomKit).unwrap(),
        "lens_atom_kit"
    );
    let check = |surface: &Surface, token_max| {
        check_wire_bounds(
            surface,
            &WireBounds {
                token_max,
                ..WireBounds::TODAY
            },
        )
    };
    let error = check(&app, catalog.len() - 1).unwrap_err();
    assert!(error.to_string().contains("lens.token_max"), "{error}");
    check(&app, catalog.len()).unwrap();
    check(&Surface::text_only(), LENS_ATOM_KIT_CATALOG_VERSION.len()).unwrap();
}

#[test]
fn architecture_diagrams_keep_their_content_or_lower_to_the_authored_fallback() {
    let stock = Surface::all_atom_kit();
    let diagram = stock
        .components
        .iter()
        .find(|c| c.name.as_str() == "architecture_diagram")
        .unwrap();
    let app: Surface = serde_json::from_value(json!({
        "catalog":"oneiron_web", "catalogVersion":"1.0.0", "components":[diagram]
    }))
    .unwrap();
    let props = json!({
        "title": "Request path", "subtitle": "界".repeat(160), "layout": "grid",
        "groups": [{
            "id": "n0", "label": "Front end", "subtitle": "Public",
            "tone": "accent", "column": 23, "row": 0
        }],
        "nodes": [
            {"id": "n0", "groupId": "n0", "label": "API", "sublabel": "Gateway",
             "badge": "Live", "metric": "5 ms", "tone": "good", "detail": "界".repeat(1024)},
            {"id": "n1", "label": "Store"}
        ],
        "edges": [
            {"from": "n0", "to": "n1", "label": "Read", "style": "solid"},
            {"from": "n0", "to": "n1", "label": "Write", "style": "dashed"},
            {"from": "n1", "to": "n1", "label": "Retry"}
        ]
    });
    let card = |surface: &Surface, props: Value| -> GeneratedUiCard {
        let mut root = component(
            "diagram",
            surface.catalog.as_str(),
            "architecture_diagram",
            props,
        );
        root.fallback_text = text("API to store");
        serde_json::from_value(json!({
            "protocolVersion":GENERATED_UI_WIRE_VERSION,
            "catalog":surface.catalog,"catalogVersion":surface.catalog_version,
            "cardId":"deployment", "tree":GeneratedLens::new(root).unwrap()
        }))
        .unwrap()
    };
    let state = GeneratedUiStateSnapshot::default();
    let lower = |card: &GeneratedUiCard, surface: &Surface| {
        let render = card.render_for_surface(surface).unwrap();
        assert_eq!(render.nodes.len(), 1);
        let fallback = &render.nodes[0].atom;
        assert!(matches!(fallback, LensAtom::TextBlock(_)));
        assert_eq!(fallback.default_fallback_text().as_str(), "API to store");
    };
    let basic =
        json!({"title":"Deployment","groups":[],"edges":[],"nodes":[{"id":"api","label":"API"}]});
    let mut v = vault();
    for surface in [&stock, &app] {
        for props in [&basic, &props] {
            let card = card(surface, props.clone());
            let atom = &card.tree.root().atom;
            let LensAtom::Component(node) = atom else {
                panic!("diagram")
            };
            assert!(surface.supports_atom(atom, &state));
            assert_eq!(surface.component_inputs(node, &state).as_ref(), Some(props));
            let render = card.render_for_surface(surface).unwrap();
            assert_eq!(render.nodes.len(), 1);
            assert_eq!(&render.nodes[0].atom, atom);
            let plain = Surface::text_only();
            lower(&card, &plain);
            let tree = serde_json::to_string(&card.tree).unwrap();
            let source = file("deployment", tree, vec![], vec![]);
            let mut args = render_version(propose(&mut v, home(), &source).version);
            for (target, expected) in [(surface, 0), (&plain, 1)] {
                args.surface = serde_json::to_string(target).unwrap();
                let drawn: Rendered = v.owner(verbs::RENDER, &args, home());
                assert_eq!(drawn.lowered, expected, "{}", target.catalog.as_str());
            }
        }
    }
    let group = &props["groups"][0];
    let nodes = &props["nodes"];
    let items = |count| {
        (0..count)
            .map(|i| json!({"id": format!("n{i}"), "label": "Service"}))
            .collect::<Vec<_>>()
    };
    for (path, bad) in [
        ("/groups", json!([group, group])),
        ("/nodes", json!([nodes[0], nodes[1], nodes[0]])),
        ("/nodes/0/groupId", json!("n1")),
        ("/edges/0/from", json!("missing")),
        ("/edges/0/to", json!("missing")),
        (
            "/nodes/1",
            json!({"id": "n1", "label": "Store", "extra": true}),
        ),
        ("/nodes/1/label", json!(" \t")),
        ("/edges/0/label", json!("界".repeat(161))),
        ("/nodes/0/detail", json!("")),
        ("/nodes/0/detail", json!("界".repeat(1025))),
        ("/groups", json!(items(25))),
        ("/nodes", json!([])),
        ("/nodes", json!(items(65))),
        (
            "/edges",
            json!(vec![json!({"from": "n0", "to": "n1"}); 129]),
        ),
        ("/layout", json!("circle")),
        ("/groups/0/tone", json!("blue")),
        ("/nodes/0/tone", json!("blue")),
        ("/edges/0/style", json!("dotted")),
    ] {
        let mut broken = props.clone();
        *broken.pointer_mut(path).unwrap() = bad;
        let invalid = card(&stock, broken);
        assert!(
            !stock.supports_atom(&invalid.tree.root().atom, &state),
            "{path}"
        );
        lower(&invalid, &stock);
    }
}
