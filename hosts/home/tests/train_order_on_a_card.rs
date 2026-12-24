//! A training order and its machine's cards, from the lead's cut to the run it reads: the card a run's request names is
//! the one its unit gets, a request that names none gets none, and the run says what it ran on. The machine has two
//! cards by a stand-in of their driver's tool, and the unit's stand-in runs the staged program on this machine's own CPU.
//! A run on a real card is `train_order_on_a_card.sh`, beside this file.

use host_home::linked::linked;
use pack_model_training::forms::RunSeen;
use pack_model_training::forms::gpu::{GivenCard, MachineText, RanOn};
use pack_model_training::{DECISION_PROGRAM, DECISION_SKILL};
use proofs_host::cards::CARDS;
use proofs_host::program::read;
use proofs_host::seats::Company;
use proofs_host::seats::trainer::Trainer;
use serde_json::{Value, json};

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
