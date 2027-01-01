#![cfg(target_os = "linux")]

use crate::native_builder_program::serves;
use proofs_host::between::{Between, Silence};
use proofs_host::native::{Clock as HouseClock, House};
use proofs_host::program::wait_for;
use proofs_host::seats::native_seat::{NativeSeat, Turn};
use serde_json::json;
use std::path::Path;

const WAKE: &str = "talk.wake.read";

const STEP: &str = "codemode.execute";

const LEASE_MS: u64 = 10_000;

const DEADLINE_S: u64 = 20;

const LINE: &str = "native: the turn did not end whole: ";

const ONEIRON: &str = env!("CARGO_BIN_EXE_oneiron");

fn stall(door: &Path, verb: &'static str) -> (Between, Silence) {
    let silence = Silence::default();
    let held = silence.clone();
    let between = Between::new(door, move |call| {
        if call["verb"] == verb {
            held.waits();
        }
        None
    });
    (between, silence)
}

fn unit_exit(mut turn: Turn) {
    assert_eq!(
        turn.did_not_end_whole(),
        format!("{LINE}the order's unit ended: exited")
    );
    let end = turn.kept_end();
    assert_eq!(end["outcome"], "unit_ended", "{end}");
    assert_eq!(end["word"], "exited", "{end}");
}

#[test]
fn a_door_silent_past_the_lease_ends_naming_the_lease() {
    let h = House::new();
    h.limits(1, 10, 60);
    h.control("resumed");
    h.plan("hold", |nonce| format!("said {nonce}"));
    let (between, silence) = stall(&h.vault.seats, WAKE);
    h.timer(1, &[]);
    let clock = HouseClock::started_by(ONEIRON, &h, &h.clocked_at(&between.door));
    wait_for("the harness at work", || h.trace("mcp").pop());
    silence.holds();
    let end = h.taken_end(1);
    silence.lets_go();
    assert_eq!(end["outcome"], "silent", "{end}");
    let since = end["since_last_word_ms"].as_u64();
    assert!(since.is_some_and(|since| since >= LEASE_MS), "{end}");
    clock.stop("-TERM");
}

#[test]
fn a_heard_pause_ends_with_its_own_word() {
    let seat = NativeSeat::by_programs(serves, &[]);
    let mut turn = seat.begins();
    turn.asked();
    turn.is_stopped_by_the_owner();
    let said = turn.did_not_end_whole();
    assert_eq!(
        said,
        format!("{LINE}a stop was heard: the order was stopped")
    );
    let end = turn.kept_end();
    assert_eq!(end["outcome"], "stopped", "{end}");
}

#[test]
fn the_deadline_ends_with_its_own_word() {
    let seat = NativeSeat::by_programs(serves, &[]);
    seat.holds_turns_to(DEADLINE_S);
    let mut turn = seat.begins();
    let said = turn.did_not_end_whole();
    assert_eq!(said, format!("{LINE}the deadline passed"));
    let end = turn.kept_end();
    assert_eq!(end["outcome"], "deadline", "{end}");
}

#[test]
fn the_units_end_ends_with_its_own_word() {
    let seat = NativeSeat::by_programs(serves, &[]);
    let mut turn = seat.begins();
    turn.asked();
    turn.unit_exits();
    unit_exit(turn);
}

#[test]
fn the_units_end_during_a_tool_step_ends_with_unit_ended() {
    let seat = NativeSeat::open(serves, "", "", &[]);
    let (between, silence) = stall(&seat.home.seats, STEP);
    let calls = || {
        let asked = between.asked();
        let steps = asked.iter().filter(|call| call["params"]["verb"] == STEP);
        steps.count()
    };
    let mut turn = seat.begins_at(&between.door);
    turn.asked();
    turn.says(&json!({"op": "claim"}).to_string());
    turn.asked();
    let before = calls();
    silence.holds();
    turn.says(&json!({"op": "plan", "text": "Change the one word."}).to_string());
    wait_for("the step's read", || (calls() > before).then_some(()));
    turn.unit_exits();
    turn.unit_is_over();
    silence.lets_go();
    unit_exit(turn);
}

#[test]
fn the_hosts_stop_ends_with_its_own_word() {
    let seat = NativeSeat::by_programs(serves, &[]);
    let mut turn = seat.begins();
    turn.asked();
    let (said, end) = turn.host_stops();
    assert_eq!(said, format!("{LINE}the host stopped"));
    assert_eq!(end["outcome"], "host_stopped", "{end}");
}
