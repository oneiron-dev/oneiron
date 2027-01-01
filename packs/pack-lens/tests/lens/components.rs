use core_pack_api::decls::setting::{SetBy, Value as Setting};
use pack_lens::keys;
use pack_lens::wire::atom::LensAtom;
use pack_lens::wire::bounds::LensLimits;
use pack_lens::wire::generated_ui::*;
use serde_json::json;

#[test]
fn charts_require_the_negotiated_function_and_choose_the_theme_renderer() {
    let fallback = super::set_up::words("root", "Plain");
    let mut surface = GeneratedUiSurfaceCapabilities::all_atom_kit();
    let chart = super::set_up::component(
        "chart",
        "lens_atom_kit",
        "Chart",
        json!({
            "label":"Sales", "color":"token:accent", "width":80, "height":40,
            "values":[{"$computed":"multiply","args":{"of":[2,3]}}]
        }),
    )
    .atom;
    let d = PureFunction::Multiply.declaration();
    let state = Default::default();
    assert!(!surface.supports_atom(&chart, &state));
    surface.functions.insert(d.name.into(), d.digest.clone());
    assert!(surface.supports_atom(&chart, &state));
    let LensAtom::Component(component) = &chart else {
        panic!()
    };
    let props = surface.component_inputs(component, &state).unwrap();
    assert_eq!(props["values"], json!([6.0]));
    for (field, bad) in [
        ("color", json!("url(x)")),
        ("width", json!(0)),
        ("label", json!(" ")),
    ] {
        let mut invalid = component.clone();
        invalid.props[field] = bad;
        assert!(surface.component_inputs(&invalid, &state).is_none());
    }
    surface.theme = Some(ComponentBindings {
        component_pack: "base".into(),
        components: [
            ("chart".into(), "precision-studio".into()),
            ("divider".into(), "inked".into()),
        ]
        .into(),
    });
    assert_eq!(surface.renderer_for_atom(&chart), Some("precision-studio"));
    assert_eq!(surface.renderer_for("divider"), Some("inked"));
    assert_eq!(surface.renderer_for_atom(&fallback.atom), Some("base"));
}

#[test]
fn svg_motion_and_reduced_motion_preserve_the_same_native_drawing() {
    let lower = |s: &str| lower_svg_to_drawing(s, "Sales by day", &LensLimits::SEED);
    let svg = r#"<svg viewBox='0 0 20 20'><defs>
    <clipPath id='clip'><circle r='4'/></clipPath>
    <linearGradient id='g'><stop offset='0' stop-color='#405060'/></linearGradient>
    <radialGradient id='sun'/></defs><g clip-path='url(#clip)' transform='translate(1,2)'>
    <path d='M0 1 L2 3' stroke='token:ink' fill='url(#g)'>
    <animate attributeName='d' values='M0 1 L2 3;M1 2 L3 4' dur='2s'/></path>
    <rect width='5' height='2'><animateTransform attributeName='transform' type='rotate' from='0' to='90' dur='1s'/></rect>
    <ellipse rx='2' ry='1'/><line x2='5'/><polygon points='0,0 1,2 3,4'/>
    <polyline points='1 2 3 4'/><text x='1'>Sales</text></g></svg>"#;
    let native = lower(svg).unwrap();
    assert!(matches!(native.motion[0].frames, Keyframes::Path(_)));
    assert!(matches!(native.motion[1].frames, Keyframes::Transform(_)));
    assert!(
        native
            .nodes
            .iter()
            .any(|n| n.fill == Some(Paint::Local("g".into())))
    );
    let still = native.reduced_motion();
    assert!(still.motion.is_empty());
    assert_eq!(still.label, native.label);
    assert_eq!(still.nodes, native.nodes);
    let surface = GeneratedUiSurfaceCapabilities::all_atom_kit();
    for (name, drawing) in [("Motion", &native), ("Drawing", &still)] {
        let component = serde_json::from_value(json!({
            "catalog":"lens_atom_kit", "name":name, "props":{
                "label":drawing.label,"width":20,"height":20,
                "color":"token:ink","drawing":drawing
            }
        }))
        .unwrap();
        assert!(
            surface
                .component_inputs(&component, &Default::default())
                .is_some()
        );
        let tight = LensLimits {
            drawing_nodes_max: 1,
            ..LensLimits::SEED
        };
        assert!(
            tight
                .check(&component)
                .unwrap_err()
                .to_string()
                .contains("lens.drawing.nodes_max")
        );
    }
    for (vector, why) in [
        ("<foreignObject/>", "foreignObject"),
        ("<g onload='x'/>", "onload"),
        ("<script/>", "script"),
        ("<g href='https://example.org'/>", "href"),
        ("<g xlink:href='file:x'/>", "xlink:href"),
        ("<g fill='url(https://example.org)'/>", "url"),
        ("<g id='x'/><g id='x'/>", "collision"),
        ("<g transform='scale(NaN)'/>", "transform"),
        ("<g fill='url(#g)'/>", "local"),
        ("<g id='g' fill='url(#g)'/>", "local"),
        ("<g transform='rotate(2)scale(5)'/>", "transform"),
        ("<clipPath id='c' clip-path='url(#c)'/>", "nested clip"),
        ("<rect width='1' height='2'><g/></rect>", "incompatible"),
        (
            "<path d='M0 1'><animate attributeName='d' from='M0 1' to='M1 2 Z' dur='1s'/></path>",
            "structure",
        ),
    ] {
        let diagnostic = lower(&format!("<svg>{vector}</svg>"))
            .unwrap_err()
            .to_string();
        assert!(
            diagnostic.contains(why) && diagnostic.contains("authorized labeled island or poster"),
            "{diagnostic}"
        );
    }
}

#[test]
fn components_require_an_admitted_schema_functions_and_platform_authority() {
    let mut surface: GeneratedUiSurfaceCapabilities = serde_json::from_value(json!({
        "catalog":"app","catalogVersion":"1.0.0","expressions":{"computed":["count","sum"]},
        "components":[{"name":"Range","schema":{"type":"object","properties":{
            "position":{"type":"number","maximum":10,"bindable":true}}}}]
    }))
    .unwrap();
    let mut range: GeneratedUiComponentAtom = serde_json::from_value(json!({
        "catalog":"app","name":"Range","$bind":{"position":"reading"},"props":{
            "counted":{"$computed":"count","args":{"of":[{"$state":"/picked"},true,false]}},
            "sum":{"$computed":"sum","args":{"of":[{"$state":"/reading"},1.5]}}
        }
    }))
    .unwrap();
    let state = serde_json::from_value(json!({
        "reading":{"type":"number","value":5},
        "picked":{"type":"bool","value":true}
    }))
    .unwrap();
    let inputs = surface.component_inputs(&range, &state).unwrap();
    assert_eq!(inputs["position"], 5.0);
    assert_eq!(inputs["sum"], 6.5);
    assert_eq!(inputs["counted"], 2);
    let mut old = surface.clone();
    old.expressions = None;
    assert!(old.component_inputs(&range, &state).is_none());
    old.expressions = Some(GeneratedUiExpressionProfile {
        computed: vec![GeneratedUiComputedFunction::Count],
    });
    assert!(old.component_inputs(&range, &state).is_none());
    old.components[0].schema["properties"]["position"]["bindable"] = json!(false);
    old.expressions = surface.expressions.clone();
    assert!(old.component_inputs(&range, &state).is_none());
    range.props["clamped"] = json!({"$computed":"clamp","args":{"of":[15,0,10]}});
    surface.functions.insert("clamp".into(), "wrong".into());
    assert!(surface.component_inputs(&range, &state).is_none());
    for d in computed_registry() {
        surface.functions.insert(d.name.into(), d.digest.clone());
        let call = ComputeCall {
            function: d.implementation,
            inputs: d
                .golden
                .0
                .iter()
                .map(|v| ComputeInput::Number(v.as_f64().unwrap()))
                .collect(),
        };
        let graph = [("answer".into(), call)].into();
        let limits = LensLimits {
            expression_work_max: d.work,
            ..LensLimits::SEED
        };
        assert_eq!(
            surface.compute(&graph, &limits).unwrap()["answer"],
            d.golden.1
        );
        let short = LensLimits {
            expression_work_max: d.work - 1,
            ..limits
        };
        assert!(
            surface
                .compute(&graph, &short)
                .unwrap_err()
                .to_string()
                .contains("lens.expression.work_max")
        );
    }
    assert_eq!(
        surface.component_inputs(&range, &state).unwrap()["clamped"],
        10.0
    );
    let cycle = serde_json::from_value(json!({
        "a":{"function":"round","inputs":[{"reference":"b"}]},
        "b":{"function":"round","inputs":[{"reference":"a"}]}
    }))
    .unwrap();
    assert!(
        surface
            .compute(&cycle, &LensLimits::SEED)
            .unwrap_err()
            .to_string()
            .contains("cycle")
    );
    range.props["color"] = json!("token:accent");
    for body in [
        json!({"compose":[range]}),
        json!({"compute":{
            "value":{"function":"add","inputs":[1,2]},
            "title":{"function":"format","inputs":[{"reference":"value"}]}
        }}),
        json!({"island":{"artifact":"poster"}}),
    ] {
        let definition: UiDefine =
            serde_json::from_value(json!({"name":"Local","body":body})).unwrap();
        assert_eq!(definition.fallback_text(), "Local");
        let schema = definition.component().schema;
        assert_eq!(schema["type"], "object");
        match definition.resolve(&surface, &state).unwrap() {
            LocalDefinition::Compose(children) => {
                assert_eq!(definition.roles(), ["accent"]);
                assert_eq!(schema["properties"]["reading"]["bindable"], true);
                assert_eq!(children[0].1["position"], 5.0);
            }
            LocalDefinition::Compute(values) => {
                assert_eq!(schema["properties"]["title"]["type"], "string");
                assert_eq!(values["title"], "3");
            }
            LocalDefinition::Island(request) => {
                assert_eq!(request.artifact, "poster");
                assert!(request.profile.is_none());
            }
        }
        let mut authority = ExecutionAuthority::default();
        assert!(definition.platform_binding(&authority).is_err());
        for cap in [
            Capability::Install,
            Capability::ReplaceRenderer("Local".into()),
        ] {
            authority
                .grants
                .insert((definition.artifact_id(), cap), "consent".into());
        }
        definition.platform_binding(&authority).unwrap();
    }
}

#[test]
fn execution_profiles_follow_the_author_chain_and_grants() {
    let mut host = ExecutionAuthority::default();
    host.admitted.insert("emitter".into());
    let link = |author: &str, artifact: &str| ByteAuthor {
        author: author.into(),
        artifact: artifact.into(),
        authored_in_vault: true,
    };
    let request: ExecutionRequest = serde_json::from_value(json!({
        "artifact":"island","bridge":["read","write","extra"],"exports":["pdf"],
        "replace_renderer":"card","profile":{"network":"direct","run_on_open":true}
    }))
    .unwrap();
    assert!(request.profile.is_none());
    host.chains.insert(
        "island".into(),
        vec![link("emitter", "wrapper"), link("stranger", "island")],
    );
    let empty = Default::default();
    let seed = host.resolve(&request, &empty, &empty);
    assert!(!seed.run_on_open);
    assert_eq!(seed.untrusted_bytes, ["island"]);
    assert_eq!(seed.vault_authored, ["wrapper"]);
    assert_eq!(seed.network, "none");
    assert_eq!(seed.tainted_actions, "confirm_in_s");
    assert!(seed.bridge.is_empty() && seed.exports.is_empty() && seed.replacement.is_none());
    assert!(
        seed.settings
            .values()
            .all(|e| e.basis == SettingBasis::Seed)
    );
    let change = [
        (keys::ISLAND_NETWORK, Setting::Text("broker".into())),
        (keys::ISLAND_RUN_DEFAULT, Setting::Text("allow".into())),
        (keys::TAINTED_ACTIONS, Setting::Text("allow".into())),
    ]
    .into();
    let prescribed = host.resolve(&request, &change, &empty);
    assert!(prescribed.run_on_open);
    assert_eq!(prescribed.network, "none"); // No Grant to use the broker.
    assert!(
        prescribed
            .settings
            .values()
            .all(|s| s.basis == SettingBasis::InForce)
    );
    let refused = host.resolve(&request, &empty, &change);
    assert!(
        refused
            .settings
            .values()
            .all(|e| e.basis == SettingBasis::Refused)
    );
    assert!(!refused.run_on_open);
    assert_eq!(refused.network, "none");
    host.admitted.insert("stranger".into());
    assert!(host.resolve(&request, &empty, &empty).run_on_open);
    host.admitted.remove("stranger");
    for cap in [
        Capability::Install,
        Capability::Network("broker".into()),
        Capability::Bridge("read".into()),
        Capability::Bridge("extra".into()),
        Capability::Export("pdf".into()),
        Capability::ReplaceRenderer("card".into()),
    ] {
        host.grants.insert(("island".into(), cap), "grant-1".into());
    }
    host.declared_bridges
        .insert("island".into(), ["read".into(), "write".into()].into());
    assert!(host.resolve(&request, &empty, &empty).run_on_open);
    let decl = pack_lens::declaration();
    for name in change.keys() {
        assert_eq!(
            decl.keys.iter().find(|k| &k.name == name).unwrap().set_by,
            SetBy::Risky
        );
        host.setting_grants.insert(name.clone(), "owner".into());
    }
    let allowed = host.resolve(&request, &empty, &change);
    assert!(
        allowed
            .settings
            .values()
            .all(|e| e.basis == SettingBasis::Granted("owner".into()))
    );
    assert_eq!(allowed.bridge, ["read".into()].into());
    assert_eq!(allowed.exports, ["pdf".into()].into());
    assert_eq!(allowed.network, "broker");
    assert_eq!(allowed.replacement.as_deref(), Some("card"));
    assert_eq!(allowed.grants["install:island"], "grant-1");
    assert!(
        allowed
            .refused
            .iter()
            .any(|why| why.contains("not declared"))
    );
    host.chains.get_mut("island").unwrap()[0].authored_in_vault = false;
    assert!(!host.resolve(&request, &empty, &empty).run_on_open);
}
