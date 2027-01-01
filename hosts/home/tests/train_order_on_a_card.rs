//! The fake two-card driver chooses a device. The staged training program runs on CPU.
//! See train_order_on_a_card.sh for the run on a real card.
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::{CompareRule, PlaceKind, SetBy, Sync, Value as SettingValue};
use host_home::linked::linked;
use host_node::forms::Forms;
use pack_model_training::forms::RunSeen;
use pack_model_training::forms::gpu::{GivenCard, MachineText, RanOn};
use pack_model_training::{DECISION_PROGRAM, DECISION_SKILL};
use proofs_host::cards::CARDS;
use proofs_host::program::{read, word};
use proofs_host::seats::Company;
use proofs_host::seats::trainer::Trainer;
use proofs_host::shows;
use serde_json::{Value, json};
use std::path::PathBuf;

fn lab() -> Trainer {
    Trainer::of(
        Company::with_cards(linked),
        DECISION_SKILL,
        DECISION_PROGRAM,
    )
}

fn the_second_card() -> Value {
    let features = [CARDS[1].to_lowercase()];
    json!([{"kind": "gpu", "count": 1, "memory_mib": 0, "features": features, "sharing": "Exclusive"}])
}

#[test]
fn the_runs_report_names_the_card_and_the_software_versions() {
    let lab = lab();
    let tools = json!([{"name": "python3", "version": "3.13.1"}]);
    let asks = json!({"devices": the_second_card(), "tools": tools});
    let seen: RunSeen = read(&lab.taken(&lab.runs("a report", asks)));
    let launched = lab.c.unit.launches();
    assert_eq!(launched.len(), 1);
    assert_eq!(
        launched[0].request.bounds.device.as_deref(),
        Some("nvidia1")
    );
    let told = |text: &str| MachineText::Read(text.into());
    let report = RanOn {
        card: Some(GivenCard {
            id: CARDS[1].into(),
            name: told("NVIDIA GeForce RTX 4090"),
            driver: told("580.95.05"),
        }),
        kernel: told("6.8.0-90-generic"),
        tools: vec![("python3".into(), told("3.13.1"))],
    };
    assert_eq!(seen.row.receipt.unwrap().take.ran_on, Some(report));
}

#[test]
fn the_setting_says_every_unit_of_every_orderer_on_this_machine_reads_these() {
    let decl = core_gate::tables::core_decl().unwrap();
    let key = Name::new("machine.unit_readable_paths");
    let key_decl = decl
        .keys
        .iter()
        .find(|k| k.name == key)
        .expect("machine.unit_readable_paths is declared in core tables");
    assert_eq!(key_decl.places, vec![PlaceKind::Machine]);
    assert_eq!(key_decl.sync, Sync::Install);
    assert_eq!(key_decl.set_by, SetBy::Risky);
    assert_eq!(key_decl.rule, CompareRule::NotComparable);
    assert_eq!(key_decl.default, SettingValue::List(Vec::new()));
    assert_eq!(key_decl.strictest, SettingValue::List(Vec::new()));

    let forms = Forms::of(&decl, &[], &[]);
    let schema = forms.schema(&Name::new("setting.slot_value")).unwrap();
    let says = schema["description"].as_str().unwrap();
    let (_, of_key) = says
        .split_once(key.as_str())
        .expect("setting.set schema names machine.unit_readable_paths");
    for phrase in [
        "every unit of every orderer on this machine reads these",
        "read-only",
        "risky",
        "empty by default",
    ] {
        assert!(of_key.contains(phrase), "missing {phrase:?} in: {says}");
    }

    let lab = lab();
    assert!(lab.c.unit.owner_readable().is_empty());

    let shared = "/opt/owner-shared";
    let paths = json!({"List": [{"Text": shared}]});
    lab.c.owner(
        "grant.give",
        json!({
            "holder": lab.c.team.lead.holder(),
            "role": null,
            "powers": ["setting.set"],
            "reach": "Vault",
            "kind": "Ordinary",
            "line_maxima": {},
            "widens": null,
        }),
    );
    let refused = lab.c.call_as(
        &lab.c.team.lead,
        &Value::Null,
        "setting.set",
        json!({
            "key": key.as_str(),
            "place": {"Machine": lab.c.status["machine"]},
            "value": paths,
        }),
    );
    assert_eq!(word(&refused), "setting.risky_needs_owner");

    let read = || lab.c.owner("setting.read", json!(key.as_str()));
    shows!(read(), {"standing":"Settled","source":"Default","mark":"Risky","value":{"List":[]}});
    lab.runs("unset plain", json!({}));
    lab.c.set_machine(key.as_str(), paths.clone());
    shows!(read(), {"standing":"Settled","mark":"Risky","value":paths});
    lab.runs("owner path on card", json!({"devices": the_second_card()}));
    lab.runs("owner path plain", json!({}));
    lab.c.owner_at(
        &Value::Null,
        "setting.clear",
        json!({"key": key.as_str(), "place": {"Machine": lab.c.status["machine"]}}),
    );
    lab.runs("cleared plain", json!({}));
    let launches = lab.c.unit.launches();
    let devices: Vec<_> = launches
        .iter()
        .map(|plan| plan.request.bounds.device.as_deref())
        .collect();
    assert_eq!(devices, [None, Some("nvidia1"), None, None]);
    let granted = vec![PathBuf::from(shared)];
    assert_eq!(
        lab.c.unit.launch_owner_readable(),
        [vec![], granted.clone(), granted, vec![]]
    );
}
