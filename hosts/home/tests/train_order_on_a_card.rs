//! A training order and its machine's cards, from the lead's cut to the run it reads: the card a run's request names is
//! the one its unit gets, a request that names none gets none, and the run says what it ran on. The machine has two
//! cards by a stand-in of their driver's tool, and the unit's stand-in runs the staged program on this machine's own CPU.
//! A run on a real card is `train_order_on_a_card.sh`, beside this file.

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
use serde_json::{Value, json};
use std::path::PathBuf;

fn lab() -> Trainer {
    Trainer::of(
        Company::with_cards(linked),
        DECISION_SKILL,
        DECISION_PROGRAM,
    )
}

/// The claim of one card: the second of the machine, by its id.
fn the_second_card() -> Value {
    let features = [CARDS[1].to_lowercase()];
    json!([{"kind": "gpu", "count": 1, "memory_mib": 0, "features": features, "sharing": "Exclusive"}])
}

/// The device each unit of the machine was given, in the order they were launched.
fn given(lab: &Trainer) -> Vec<Option<String>> {
    let launches = lab.c.unit.launches().into_iter();
    launches.map(|plan| plan.request.bounds.device).collect()
}

#[test]
fn a_training_order_whose_request_names_a_card_runs_in_a_unit_given_that_card() {
    let lab = lab();
    lab.runs("on the second card", json!({"devices": the_second_card()}));
    assert_eq!(given(&lab), [Some("nvidia1".to_string())]);
}

#[test]
fn a_training_order_whose_request_names_no_card_runs_in_a_unit_given_none() {
    let lab = lab();
    lab.runs("on no card", json!({}));
    assert_eq!(given(&lab), [None]);
}

#[test]
fn the_runs_report_names_the_card_and_the_software_versions() {
    let lab = lab();
    let tools = json!([{"name": "python3", "version": "3.13.1"}]);
    let asks = json!({"devices": the_second_card(), "tools": tools});
    let seen: RunSeen = read(&lab.taken(&lab.runs("a report", asks)));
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

    // Where Settings are shown (`setting.set` input schema): names the key and warns that every
    // unit of every orderer on this machine reads the named paths read-only.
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

    // End-to-end through the local scope: unset hands nothing; a non-Owner (even with ordinary
    // `setting.set`) is refused; the Owner's paths reach both card and plain units; clearing
    // restores empty.
    let lab = lab();
    assert!(lab.c.unit.owner_readable().is_empty());

    // Even with Vault-wide ordinary `setting.set`, a non-Owner cannot change this risky Setting.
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
            "value": {"List": [{"Text": "/opt/owner-shared"}]},
        }),
    );
    assert_eq!(word(&refused), "setting.risky_needs_owner");

    // Unset: `setting.read` reports Settled from Default with [] and Risky mark; plain unit launches with nothing extra.
    let unset_read = lab.c.owner("setting.read", json!(key.as_str()));
    assert_eq!(unset_read["standing"], json!("Settled"));
    assert_eq!(unset_read["source"], json!("Default"));
    assert_eq!(unset_read["value"], json!({"List": []}));
    assert_eq!(unset_read["mark"], json!("Risky"));
    lab.runs("unset plain", json!({}));
    assert_eq!(
        lab.c.unit.launch_owner_readable(),
        vec![Vec::<PathBuf>::new()]
    );

    // Owner names a path: `setting.read` reports Settled; both a card unit and a plain unit receive it.
    lab.c.set_machine(
        key.as_str(),
        json!({"List": [{"Text": "/opt/owner-shared"}]}),
    );
    let set_read = lab.c.owner("setting.read", json!(key.as_str()));
    assert_eq!(set_read["standing"], json!("Settled"));
    assert_eq!(
        set_read["value"],
        json!({"List": [{"Text": "/opt/owner-shared"}]})
    );
    assert_eq!(set_read["mark"], json!("Risky"));
    lab.runs("owner path on card", json!({"devices": the_second_card()}));
    lab.runs("owner path plain", json!({}));
    assert_eq!(
        lab.c.unit.launch_owner_readable(),
        vec![
            Vec::<PathBuf>::new(),
            vec![PathBuf::from("/opt/owner-shared")],
            vec![PathBuf::from("/opt/owner-shared")],
        ]
    );

    // Owner clears the Setting: next launch returns to empty (row 1's view).
    lab.c.owner_at(
        &Value::Null,
        "setting.clear",
        json!({"key": key.as_str(), "place": {"Machine": lab.c.status["machine"]}}),
    );
    lab.runs("cleared plain", json!({}));
    assert_eq!(
        lab.c.unit.launch_owner_readable().last(),
        Some(&Vec::<PathBuf>::new())
    );
}
