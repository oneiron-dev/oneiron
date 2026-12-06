//! Snapshot of build-time policy metadata. Reads only declarations, not a vault or an environment setting.
#[path = "../src/linked.rs"] mod linked;
use serde_json::json;
#[test]
fn linked_policy_defaults() {
    let mut ds = vec![core_gate::tables::core_decl().unwrap()];
    ds.extend(linked::linked().compiled);
    for d in ds {
        let meta = json!({"pack":d.name, "keys":d.keys, "values":d.values, "effects":d.effects,
                          "verbs":d.verbs, "roles":d.words.role_presets, "errors":d.words.error_words,
                          "asked":d.grant_asked, "risky_asked":d.risky_asked});
        println!("POLICY={meta}");
    }
}
