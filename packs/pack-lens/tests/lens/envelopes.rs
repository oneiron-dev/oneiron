//! Compatibility at the public JSON boundaries for nodes, lenses, cards and renders.
use crate::set_up::words;
use pack_lens::wire::atom::{LENS_ATOM_KIT_VERSION, LensNode};
use pack_lens::wire::generated_ui::*;
use serde_json::{Value, json};

fn text_node(id: &str) -> Value {
    serde_json::to_value(words(id, "hi")).unwrap()
}

fn results() -> Value {
    json!({
        "id":"rs","fallbackText":"rows",
        "bindings":[{"name":"h","role":"query_result"}],
        "atom":{"kind":"result_set","props":{
            "rows":[{"id":"row-1","label":"Row","target_handle":"h"}],
            "select_all":{"mode":"disabled"}
        }}
    })
}

#[test]
fn versions_precede_the_root_and_cover_its_atoms() {
    let decode = |wire: &str| serde_json::from_str::<GeneratedLens>(wire);
    let root = text_node("root");
    let lens = GeneratedLens::new(serde_json::from_value(root.clone()).unwrap()).unwrap();
    assert_eq!(lens.version_stamp(), LensVersionStamp::current());
    assert_eq!(
        decode(&serde_json::to_string(&lens).unwrap()).unwrap(),
        lens
    );
    let tuple = json!([LENS_ATOM_KIT_VERSION, LENS_APPS_CONTRACT_VERSION, root]);
    assert_eq!(decode(&tuple.to_string()).unwrap(), lens);
    assert!(decode("[2,1]").is_err());
    assert!(decode(&format!("[2,1,{root},0]")).is_err());
    let app = r#""apps_contract_version":1"#;
    let kit = r#""kit_version":2"#;
    decode(&format!(r#"{{{app},{kit},"root":{root}}}"#)).unwrap();
    let rows = results();
    decode(&format!(r#"{{"kit_version":3,{app},"root":{rows}}}"#)).unwrap();
    for (fields, why) in [
        (
            format!(r#"{kit},"root":{root},{app}"#),
            "generated lens version fields must precede root",
        ),
        (
            format!(r#""root":{root},{app}"#),
            "missing field `kit_version`",
        ),
        (format!("{kit},{app}"), "missing field `root`"),
        (
            format!(r#"{kit},{kit},{app},"root":{root}"#),
            "duplicate field `kit_version`",
        ),
        (
            format!(r#"{kit},{app},"root":{rows}"#),
            "generated lens atom kit version 2 must be at least 3 for its atoms",
        ),
    ] {
        let err = decode(&format!("{{{fields}}}")).unwrap_err();
        assert!(err.to_string().contains(why), "{fields}: {err}");
    }
}

#[test]
fn button_properties_are_closed_at_each_level() {
    let lens = json!({
        "kit_version": LENS_ATOM_KIT_VERSION, "apps_contract_version": LENS_APPS_CONTRACT_VERSION,
        "root":{"id":"root","fallbackText":"refresh","atom":{"kind":"self_ui","props":{
            "control":"button","props":{"id":"refresh","label":"Refresh","action":{"command":"refresh_lens"}}
        }}}
    });
    serde_json::from_value::<GeneratedLens>(lens.clone()).unwrap();
    for name in [
        "on_click", "script", "src", "href", "fetch", "storage", "eval",
    ] {
        for path in ["/root/atom", "/root/atom/props", "/root/atom/props/props"] {
            let mut attempted = lens.clone();
            attempted.pointer_mut(path).unwrap()[name] = json!("javascript:alert(1)");
            assert!(
                serde_json::from_value::<GeneratedLens>(attempted).is_err(),
                "{path}/{name}"
            );
        }
    }
}

#[test]
fn nodes_accept_wide_and_deep_trees_but_require_unique_fields_and_a_fallback() {
    let mut wide = text_node("root");
    wide["children"] = Value::Array(
        (0..5000)
            .map(|i| text_node(&format!("child-{i}")))
            .collect(),
    );
    let decode = serde_json::from_value::<LensNode>;
    assert_eq!(decode(wide).unwrap().children.len(), 5000);
    let mut deep = text_node("leaf");
    for depth in 0..40 {
        let mut parent = text_node(&format!("level-{depth}"));
        parent["children"] = json!([deep]);
        deep = parent;
    }
    GeneratedLens::new(decode(deep).unwrap()).unwrap();
    let mut blank = text_node("n");
    blank["fallbackText"] = json!("   ");
    let err = decode(blank).unwrap_err();
    assert!(
        err.to_string()
            .contains("lens node fallbackText must not be empty")
    );
    let twice = text_node("a").to_string().replacen('{', r#"{"id":"b","#, 1);
    let err = serde_json::from_str::<LensNode>(&twice).unwrap_err();
    assert!(err.to_string().contains("duplicate field `id`"));
}

proptest::proptest! {
    #[test]
    fn every_decodable_mutation_can_be_mounted(
        position in 0usize..4096, byte in proptest::prelude::any::<u8>(), operation in 0u8..4,
    ) {
        let mut rows = results();
        rows["atom"]["props"]["action_bar"] = json!(["act.archive"]);
        let mut root = text_node("root");
        root["children"] = json!([rows,text_node("leaf")]);
        let mut bytes = serde_json::to_vec(&root).unwrap();
        let at = position % bytes.len();
        match operation {
            0 => bytes[at] ^= 1 << (byte % 8),
            1 => {bytes.remove(at);}
            2 => bytes.insert(at,byte),
            _ => bytes.truncate(at),
        }
        if let Ok(node) = serde_json::from_slice::<LensNode>(&bytes) {
            proptest::prop_assert!(GeneratedLens::new(node).is_ok());
        }
    }
}

#[test]
fn unknown_versions_use_only_the_first_top_level_fallback() {
    let decode = GeneratedUiCard::decode_json;
    for (wire, version, label) in [
        (
            r#"{"root":{"deep":[[{"protocolVersion":7}]]},"protocolVersion":9,
            "fallbackText":"plain","protocolVersion":10,"fallbackText":3}"#,
            9,
            "plain",
        ),
        (
            r#"{"protocolVersion":999,"fallbackText":"an older card","root":{"anything":[1]}}"#,
            999,
            "an older card",
        ),
    ] {
        let GeneratedUiDecoded::Fallback(f) = decode(wire).unwrap() else {
            panic!("{wire}")
        };
        assert_eq!(f.protocol_version, version);
        assert_eq!(f.fallback_text.as_str(), label);
    }
    let unsupported = decode(r#"{"protocolVersion":999}"#).unwrap_err();
    assert!(unsupported.to_string().contains(
        "generated-ui card of unsupported wire version 999 must carry its whole-card fallbackText"
    ));
    assert!(
        GeneratedUiRender::decode_json(r#"{"protocolVersion":999,"fallbackText":" "}"#).is_err()
    );
    let current = json!({"protocolVersion":GENERATED_UI_WIRE_VERSION}).to_string();
    for wire in [
        "[1,2]",
        "null",
        "true",
        "-1",
        "1.5",
        r#""card""#,
        r#"{"protocolVersion":-3}"#,
        "{}",
        &current,
    ] {
        let error = decode(wire).unwrap_err();
        assert!(
            error.to_string().starts_with("generated-ui card:"),
            "{wire}: {error}"
        );
    }
}
