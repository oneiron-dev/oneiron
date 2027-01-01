//! macOS refuses the installed clock before any native or boxed turn takes a wake.
#![cfg(target_os = "macos")]

use proofs_host::seats::native_lead::{LEAD_READS, NativeLead};
use serde_json::json;

#[test]
fn a_native_lead_cannot_take_a_wake() {
    let lead = NativeLead::open(&[LEAD_READS, "notes.find"]);
    let question = lead.is_asked_of_the_tide();
    let room = lead.home.turns(&lead.team.room, 64);
    assert!(
        room["turns"]
            .as_array()
            .unwrap()
            .iter()
            .any(|turn| turn["turn"] == question["asked"])
    );
    let before = lead.turns();
    let profile = lead.profile_at(&lead.home.seats, json!({}));
    host_node::clock::read_profile(&profile).unwrap();
    crate::home::house_clock_refused(&lead.home, &lead.team, &profile);
    assert_eq!(lead.turns(), before);
    assert_eq!(lead.open_marks(), 0);
}

#[test]
fn a_boxed_turn_cannot_run_its_harness() {
    let company = proofs_host::kit::Company::new();
    company.wakes("resumed");
    let team = proofs_host::seats::Team {
        lead: company.lead.clone(),
        carrier: company.carrier.clone(),
        room: company.room.clone(),
        grant: String::new(),
    };
    let message = company.post(
        &team.room,
        "Check the ledger",
        json!([{"Person": team.lead.id}]),
    );
    company.owner("talk.turn.post", message);
    let profile = company.profile(&team, "touch ran", &[]);
    company.boxed_kit("unknown");
    let mut boxed: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&profile).unwrap()).unwrap();
    boxed["harness_protocol"] = json!("antigravity");
    boxed["entries"] =
        json!([{"name":"usual", "when":"ordinary work", "args":["--model", "unknown"]}]);
    company.private("profile", &boxed.to_string());
    host_node::clock::read_profile(&profile).unwrap();
    crate::home::house_clock_refused(&company, &team, &profile);
    assert!(!company.file("new/ran").exists());

    boxed["harness_protocol"] = json!("gemini");
    let other = company.private("other", &boxed.to_string());
    assert!(matches!(
        host_node::clock::read_profile(&other),
        Err(host_node::clock::ClockError::InvalidProfile)
    ));
}
