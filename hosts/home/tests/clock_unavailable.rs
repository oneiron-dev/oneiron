//! macOS refuses the installed clock before any native turn takes a wake.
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
