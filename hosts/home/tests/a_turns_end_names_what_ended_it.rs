//! A turn's end names what ended it. A native turn that does not end whole says why in the clock's line ("native: the
//! turn did not end whole: ..."), and the clock's journal keeps the same cause as the end's outcome, with a member
//! beside it where it says more. A house's turn has no such line, and its end alone says it. Each test owns what ends
//! its turn, and nothing else can end it first: the door kept silent past the lease, which ends a house's turn (a
//! native one holds in that silence, and ends by a word, a stop or its deadline), a stop of the order that the turn
//! hears, the deadline, the end of the order's unit (while the model is asked, and while a tool step is at work), and
//! the host's own stop. The model answers only where a step has to come of it, and no test waits for anything but the
//! end it caused.
#![cfg(target_os = "linux")]

#[path = "../src/inference.rs"]
mod inference;
#[allow(dead_code)]
#[path = "../src/native/mod.rs"]
mod native;

use core_gate::Ports;
use host_home::linked;
use host_node::program::{Units, serve_with_units};
use proofs_host::between::{Between, Silence};
use proofs_host::native::{Clock as HouseClock, House};
use proofs_host::program::wait_for;
use proofs_host::seats::native_seat::NativeSeat;
use serde_json::json;
use std::process::ExitCode;

/// The verb of the clock's question whether the wake it won stands.
const WAKE: &str = "talk.wake.read";

/// The verb of every call that a tool step makes.
const STEP: &str = "codemode.execute";

/// How long the clock's permission outlives the last word that the wake stands, in milliseconds.
const LEASE_MS: u64 = 10_000;

/// The deadline the Owner holds a turn to, in seconds: longer than a turn takes to start on an idle machine, and far
/// shorter than its order. A turn that starts slower ends at the same deadline all the same.
const DEADLINE_S: u64 = 20;

/// What the clock says first of a turn that did not end whole.
const LINE: &str = "native: the turn did not end whole: ";

/// The program of this crate, whose clock runs a house's turn as well as a native one: cargo builds it for these tests,
/// so it is the clock of this tree.
const ONEIRON: &str = env!("CARGO_BIN_EXE_oneiron");

fn ports(ports: &mut Ports) {
    inference::configure_ports(ports);
    native::ports::configure_ports(ports);
}

/// `oneiron run`, with other units than this machine's.
fn serves(units: Units, vault: [&str; 2], flags: &[&str]) -> ExitCode {
    let quote = native::ports::quote;
    serve_with_units("oneiron", linked::linked, ports, quote, units, vault, flags)
}

/// A house's turn runs, its harness at work until it is stopped, and then the door answers nothing of the wake: the
/// clock hears no word for a whole lease and stops the turn. The end is "silent", with the time since the last word
/// beside it, at least the lease. Before, it was "stopped". A native turn holds in such a silence instead, and ends by
/// a word, a stop or its deadline, each said below with its own word.
#[test]
fn a_door_silent_past_the_lease_ends_naming_the_lease() {
    let h = House::new();
    h.limits(1, 10, 60);
    h.control("resumed");
    h.plan("hold", |nonce| format!("said {nonce}"));
    let silence = Silence::default();
    let between = Between::new(&h.vault.seats, {
        let silence = silence.clone();
        move |call| {
            if call["verb"] == WAKE {
                silence.waits();
            }
            None
        }
    });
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

/// The Owner stops the order while its model is asked: the turn hears it at its next look, and the line says that a
/// stop was heard, and which. The end is "stopped", which from now on is said of a stop that was heard alone.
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

/// The Owner holds the resident's turns to a short deadline, and nothing else ends its turn: wherever it is when the
/// deadline passes, the line says so, and the end is "deadline".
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

/// The order's unit ends while the model is asked, as one whose entry exited: the turn hears that its order runs no
/// more, and the line says that the unit ended, with the unit's own word. The end is "unit_ended", with that word
/// beside it. Before, the line said that the permission ended, and the end was "failed".
#[test]
fn the_units_end_ends_with_its_own_word() {
    let seat = NativeSeat::by_programs(serves, &[]);
    let mut turn = seat.begins();
    turn.asked();
    turn.unit_exits();
    let said = turn.did_not_end_whole();
    assert_eq!(said, format!("{LINE}the order's unit ended: exited"));
    let end = turn.kept_end();
    let kept = (&end["outcome"], &end["word"]);
    assert_eq!(kept, (&json!("unit_ended"), &json!("exited")), "{end}");
}

/// The order's unit ends while a tool step is at work: what the step reads first is held at the door until the unit is
/// over, so that the change it makes next is refused. The line and the end are those of a unit that ends while the
/// model is asked. Before, the line said that the permission ended, and the end was "failed".
#[test]
fn the_units_end_during_a_tool_step_ends_with_unit_ended() {
    let seat = NativeSeat::open(serves, "", "", &[]);
    let silence = Silence::default();
    let between = Between::new(&seat.home.seats, {
        let silence = silence.clone();
        move |call| {
            if call["verb"] == STEP {
                silence.waits();
            }
            None
        }
    });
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
    let said = turn.did_not_end_whole();
    assert_eq!(said, format!("{LINE}the order's unit ended: exited"));
    let end = turn.kept_end();
    let kept = (&end["outcome"], &end["word"]);
    assert_eq!(kept, (&json!("unit_ended"), &json!("exited")), "{end}");
}

/// The clock's host is stopped while the model is asked, as a service manager stops it: the line says that the host
/// stopped, and the end is "host_stopped".
#[test]
fn the_hosts_stop_ends_with_its_own_word() {
    let seat = NativeSeat::by_programs(serves, &[]);
    let mut turn = seat.begins();
    turn.asked();
    let (said, end) = turn.host_stops();
    assert_eq!(said, format!("{LINE}the host stopped"));
    assert_eq!(end["outcome"], "host_stopped", "{end}");
}
